//! The window's own frame, its theme, the taskbar and the file manager: the
//! handlers behind `GET_WINDOW_CHROME`, `WINDOW_*`, `SET_WINDOW_THEME`,
//! `SET_TASKBAR_STATE` and `REVEAL_PATH`.
//!
//! Every one of them names the window that asked (`ctx.connection`, its
//! `panelId`) and does the work through [`crate::Host`]. The webview never calls
//! a Tauri window API: it sends one of these messages.
//!
//! `REVEAL_PATH` is the one that needs a rule of its own. Showing a file in
//! Explorer is harmless, but the path comes from the page, so it is checked
//! here: a network share or a device is refused, a relative path is joined to
//! the project the request names and must land inside it, and an absolute path
//! is allowed as it is (it is a path the transcript already shows). No shell is
//! involved either way: the host passes the path as one argument
//! ([`crate::apps::open::reveal_launch`]).

use super::fields;
use super::host_actions::{finish, finish_quietly};
use crate::host::{TaskbarState, WindowTheme};
use crate::projects::working_dir::is_same_working_dir;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::sessions::nested::is_inside_working_dir;
use std::path::Path;

/// The platform, in the words the webview uses for its menus.
pub fn platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// `GET_WINDOW_CHROME`: whether this window draws its own title bar, whether it
/// is maximized, and which file manager its menus name.
pub(super) async fn get_window_chrome(ctx: Ctx, request: Envelope) -> HandlerResult {
    match ctx.services.host.window_chrome(&ctx.connection).await {
        Ok(chrome) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("decorated", chrome.decorated.into()),
                ("maximized", chrome.maximized.into()),
                ("platform", platform_name().into()),
            ]),
        ),
        Err(error) => ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", error.to_string().into()),
            ]),
        ),
    }
    Ok(())
}

/// `WINDOW_MINIMIZE`: minimize the window that asked.
pub(super) async fn window_minimize(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx.services.host.window_minimize(&ctx.connection).await;
    finish(&ctx, &request, "window_minimize", result);
    Ok(())
}

/// `WINDOW_TOGGLE_MAXIMIZE`: maximize the window that asked, or restore it.
pub(super) async fn window_toggle_maximize(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .host
        .window_toggle_maximize(&ctx.connection)
        .await;
    finish(&ctx, &request, "window_toggle_maximize", result);
    Ok(())
}

/// `WINDOW_CLOSE`: close the window that asked, through the OS close path.
pub(super) async fn window_close(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx.services.host.window_close(&ctx.connection).await;
    finish(&ctx, &request, "window_close", result);
    Ok(())
}

/// `WINDOW_START_DRAGGING`: drag the window from its title bar. Fire-and-forget.
pub(super) async fn window_start_dragging(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .host
        .window_start_dragging(&ctx.connection)
        .await;
    finish_quietly(&ctx, &request, "window_start_dragging", result);
    Ok(())
}

/// `WINDOW_READY`: the page has painted; show the window it was opened hidden for.
pub(super) async fn window_ready(ctx: Ctx, request: Envelope) -> HandlerResult {
    // A page that loads anew — a reload, or WebView2's own recovery — arrives on the same window
    // label with a fresh view. The shells the previous page opened have no view any more, so they
    // end here; otherwise they would keep running until the window closes, invisible.
    ctx.services.terminals.close_connection(&ctx.connection);
    let result = ctx.services.host.window_ready(&ctx.connection).await;
    finish_quietly(&ctx, &request, "window_ready", result);
    Ok(())
}

/// `SET_WINDOW_THEME { theme }`: the native frame and background follow the UI.
pub(super) async fn set_window_theme(ctx: Ctx, request: Envelope) -> HandlerResult {
    let theme = if request.payload_str("theme") == Some("dark") {
        WindowTheme::Dark
    } else {
        WindowTheme::Light
    };
    let result = ctx
        .services
        .host
        .set_window_theme(&ctx.connection, theme)
        .await;
    finish_quietly(&ctx, &request, "set_window_theme", result);
    Ok(())
}

/// `SET_TASKBAR_STATE { running, attention }`: progress while a turn runs, attention
/// when a window that is not in front starts waiting or finishes.
pub(super) async fn set_taskbar_state(ctx: Ctx, request: Envelope) -> HandlerResult {
    let state = TaskbarState {
        running: request.payload_bool("running").unwrap_or(false),
        attention: request.payload_bool("attention").unwrap_or(false),
    };
    let result = ctx
        .services
        .host
        .set_taskbar_state(&ctx.connection, state)
        .await;
    finish_quietly(&ctx, &request, "set_taskbar_state", result);
    Ok(())
}

/// Whether `path` is rooted: a drive or UNC path, or one that starts at `/` or
/// `\`. The webview and the host are the same machine, and a POSIX-style path
/// reaching a Windows host is still a path from its root.
fn is_absolute_path(path: &str) -> bool {
    Path::new(path).is_absolute() || path.starts_with('/') || path.starts_with('\\')
}

/// The path a `REVEAL_PATH` may show, or why it may not be shown.
///
/// A relative path is joined to the project and must stay inside it. An absolute
/// path is allowed: it is a path the transcript shows, and showing it in the file
/// manager reads nothing. An empty path, or one with a control character, is
/// refused.
pub fn reveal_target(path: &str, working_dir: Option<&str>) -> Result<String, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("path is required".to_owned());
    }
    // A share or a device can reach another machine, so it is not shown at all.
    if crate::files::is_network_or_device_path(path) {
        return Err("the path cannot be shown".to_owned());
    }
    if path.chars().any(char::is_control) {
        return Err("the path cannot be shown".to_owned());
    }
    if is_absolute_path(path) {
        return Ok(path.to_owned());
    }
    let Some(dir) = working_dir.filter(|dir| !dir.is_empty()) else {
        return Err("a relative path needs a project".to_owned());
    };
    // A relative path is one the transcript shows inside the project; `..` is
    // the one way it could climb out, whatever the separators.
    if path.split(['/', '\\']).any(|segment| segment == "..") {
        return Err("the path is outside the project".to_owned());
    }
    let joined = Path::new(dir).join(path);
    let joined = joined.to_string_lossy().into_owned();
    if is_same_working_dir(&joined, dir) || is_inside_working_dir(&joined, dir) {
        Ok(joined)
    } else {
        Err("the path is outside the project".to_owned())
    }
}

/// `REVEAL_PATH { path, workingDir? }`: show a file in the OS file manager, selected.
pub(super) async fn reveal_path(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(path) = request.payload_non_empty_str("path") else {
        ctx.error(&request, "path is required");
        return Ok(());
    };
    let working_dir = request.payload_non_empty_str("workingDir");
    let target = match reveal_target(path, working_dir) {
        Ok(target) => target,
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    let result = ctx.services.host.reveal_path(&target).await;
    finish(&ctx, &request, "reveal_path", result);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::WindowChrome;
    use crate::testing::{envelope, HostCall, TestRig};
    use serde_json::json;

    fn answer(rig: &TestRig, request_id: &str) -> crate::Envelope {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.request_id.as_deref() == Some(request_id))
            .unwrap_or_else(|| panic!("no answer for {request_id}"))
    }

    #[tokio::test]
    async fn the_window_controls_go_to_the_window_that_asked() {
        let rig = TestRig::new();
        let router = rig.router();
        for (kind, id) in [
            ("WINDOW_MINIMIZE", "1"),
            ("WINDOW_TOGGLE_MAXIMIZE", "2"),
            ("WINDOW_CLOSE", "3"),
        ] {
            router
                .handle("main", envelope(kind, Some(id), json!({})))
                .await;
        }
        router
            .handle("main", envelope("WINDOW_START_DRAGGING", None, json!({})))
            .await;
        router
            .handle("main", envelope("WINDOW_READY", None, json!({})))
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::WindowMinimize("main".into()),
                HostCall::WindowToggleMaximize("main".into()),
                HostCall::WindowClose("main".into()),
                HostCall::WindowStartDragging("main".into()),
                HostCall::WindowReady("main".into()),
            ]
        );
        assert_eq!(answer(&rig, "1").kind, "ACK");
        assert_eq!(answer(&rig, "2").kind, "ACK");
        assert_eq!(answer(&rig, "3").kind, "ACK");
    }

    #[tokio::test]
    async fn the_chrome_answer_carries_what_the_host_says_and_the_platform() {
        let rig = TestRig::new();
        rig.host.set_chrome(WindowChrome {
            decorated: false,
            maximized: true,
        });
        let router = rig.router();
        router
            .handle("main", envelope("GET_WINDOW_CHROME", Some("1"), json!({})))
            .await;
        let payload = answer(&rig, "1").payload.unwrap();
        assert_eq!(payload["decorated"], false);
        assert_eq!(payload["maximized"], true);
        assert_eq!(payload["platform"], platform_name());
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::WindowChrome("main".into())]
        );
    }

    #[tokio::test]
    async fn the_theme_narrows_to_light_or_dark_and_reaches_the_host() {
        let rig = TestRig::new();
        let router = rig.router();
        for theme in ["dark", "light", "sepia"] {
            router
                .handle(
                    "main",
                    envelope("SET_WINDOW_THEME", None, json!({ "theme": theme })),
                )
                .await;
        }
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::SetWindowTheme("main".into(), WindowTheme::Dark),
                HostCall::SetWindowTheme("main".into(), WindowTheme::Light),
                HostCall::SetWindowTheme("main".into(), WindowTheme::Light),
            ]
        );
    }

    #[tokio::test]
    async fn the_taskbar_state_carries_progress_and_attention_to_the_host() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SET_TASKBAR_STATE",
                    None,
                    json!({ "running": true, "attention": false }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope(
                    "SET_TASKBAR_STATE",
                    None,
                    json!({ "running": false, "attention": true }),
                ),
            )
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::SetTaskbarState(
                    "main".into(),
                    TaskbarState {
                        running: true,
                        attention: false,
                    }
                ),
                HostCall::SetTaskbarState(
                    "main".into(),
                    TaskbarState {
                        running: false,
                        attention: true,
                    }
                ),
            ]
        );
    }

    #[tokio::test]
    async fn reveal_shows_the_file_and_refuses_a_path_outside_the_project() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "REVEAL_PATH",
                    Some("1"),
                    json!({ "path": "/work/app/src/a.ts", "workingDir": "/work/app" }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope(
                    "REVEAL_PATH",
                    Some("2"),
                    json!({ "path": "../secret.txt", "workingDir": "/work/app" }),
                ),
            )
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::RevealPath("/work/app/src/a.ts".into())]
        );
        assert_eq!(answer(&rig, "1").kind, "ACK");
        assert_eq!(answer(&rig, "2").kind, "ERROR");
    }

    #[test]
    fn a_relative_path_stays_in_the_project_and_an_absolute_one_is_shown_as_it_is() {
        let joined = reveal_target("src/a.ts", Some("/work/app")).unwrap();
        assert!(
            joined.ends_with("src/a.ts") || joined.ends_with("src\\a.ts"),
            "{joined}"
        );
        assert_eq!(
            reveal_target("/elsewhere/a.ts", Some("/work/app")).unwrap(),
            "/elsewhere/a.ts"
        );
        assert!(reveal_target("../x", Some("/work/app")).is_err());
        assert!(reveal_target("a.txt", None).is_err());
        assert!(reveal_target(" ", Some("/work/app")).is_err());
        assert!(reveal_target("a\u{0}b", Some("/work/app")).is_err());
        // A share or a device reaches another machine, so it is never shown.
        for path in [r"\\host\share\a.md", "//host/share/a.md", r"\\.\pipe\a"] {
            assert_eq!(
                reveal_target(path, Some("/work/app")).unwrap_err(),
                "the path cannot be shown",
                "{path}"
            );
        }
    }
}
