//! The handlers that call the [`crate::Host`]: `openUrl.ts`, `openNewTab.ts`, `openSession.ts`,
//! `openSettings.ts`, `openTerminal.ts`, `openDevTools.ts`, `openDiffTab.ts`,
//! `openFolderDialog.ts`, `pickFiles.ts`, plus the desktop's own `CLOSE_DIFF_TAB` and
//! `SHOW_NOTIFICATION` (`RESTART_BACKEND` is `restart.rs`).
//!
//! They keep the Node error behaviour request for request: the open-something family logs a host
//! failure and still ACKs (the webview treats them as fire-and-forget actions); the dialogs answer
//! the failure, because their callers wait for a path.
//!
//! One deliberate difference: a capability this build does not have yet
//! ([`HostError::NotImplemented`]) is answered as an `ERROR`. An ACK would claim the action
//! happened, and the click would silently do nothing.

use super::fields;
use crate::host::{HostError, HostResult, PickMode};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;

fn log_failure(action: &str, error: &dyn std::fmt::Display) {
    tracing::error!("host {action} failed: {error}");
}

/// A capability that is simply not there yet is a warning, not an error: it will happen on every
/// click until its milestone lands.
fn log_not_implemented(action: &str, error: &dyn std::fmt::Display) {
    tracing::warn!("host {action} failed: {error}");
}

/// Finish a request whose work was one host call: ACK on success, ACK after logging on an ordinary
/// failure (as Node did), `ERROR` when the capability is not implemented yet.
pub(super) fn finish(ctx: &Ctx, request: &Envelope, action: &str, result: HostResult<()>) {
    match result {
        Err(error @ HostError::NotImplemented { .. }) => {
            log_not_implemented(action, &error);
            if request.request_id.is_some() {
                ctx.error(request, error);
            }
        }
        Err(error) => {
            log_failure(action, &error);
            ctx.ack(request, Default::default());
        }
        Ok(()) => ctx.ack(request, Default::default()),
    }
}

/// The same for a fire-and-forget message: log, answer only when someone is waiting.
pub(super) fn finish_quietly(ctx: &Ctx, request: &Envelope, action: &str, result: HostResult<()>) {
    if request.request_id.is_some() {
        finish(ctx, request, action, result);
    } else if let Err(error) = result {
        match error {
            HostError::NotImplemented { .. } => log_not_implemented(action, &error),
            _ => log_failure(action, &error),
        }
    }
}

pub(super) async fn get_browser_bridge_setup(ctx: Ctx, request: Envelope) -> HandlerResult {
    match ctx.services.host.browser_bridge_setup().await {
        Ok(state) => ctx.ack(
            &request,
            fields([
                ("browsers", serde_json::json!(state.browsers)),
                ("folder", serde_json::json!(state.folder)),
            ]),
        ),
        Err(error) => ctx.error(&request, error),
    }
    Ok(())
}

pub(super) async fn open_browser_bridge_setup(ctx: Ctx, request: Envelope) -> HandlerResult {
    use crate::host::BridgeBrowser;
    let browser = match request.payload_non_empty_str("browser") {
        Some("chrome") => BridgeBrowser::Chrome,
        Some("edge") => BridgeBrowser::Edge,
        _ => {
            ctx.error(&request, "Choose Chrome or Edge.");
            return Ok(());
        }
    };
    let result = ctx.services.host.open_browser_bridge_setup(browser).await;
    finish(&ctx, &request, "open_browser_bridge_setup", result);
    Ok(())
}

/// The longest text one `TYPE_DICTATED_TEXT` types: a phrase is at most 25 seconds of speech.
const MAX_DICTATED_CHARS: usize = 4000;

/// `TYPE_DICTATED_TEXT`: type the words of one phrase into the program that has the keyboard focus.
pub(super) async fn type_dictated_text(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(text) = request.payload_non_empty_str("text") else {
        ctx.error(&request, "There are no words to type.");
        return Ok(());
    };
    if text.chars().count() > MAX_DICTATED_CHARS {
        ctx.error(&request, "The words are longer than one phrase can be.");
        return Ok(());
    }
    // Unlike the other host actions, a failure is the user's to see: the words did not arrive.
    match ctx.services.host.type_text(text).await {
        Ok(()) => ctx.ack(&request, Default::default()),
        Err(error) => {
            tracing::warn!(%error, "dictated words could not be typed");
            ctx.error(&request, error);
        }
    }
    Ok(())
}

/// `OPEN_URL`: open a URL in the OS browser.
pub(super) async fn open_url(ctx: Ctx, request: Envelope) -> HandlerResult {
    if let Some(url) = request.payload_non_empty_str("url") {
        if let Err(error) = ctx.services.host.open_url(url).await {
            // The URL may carry an OAuth `state`/`code_challenge`: keep it out of the log.
            tracing::error!(
                "host open_url failed: {}",
                error.to_string().replace(url, "[url]")
            );
        }
    }
    ctx.ack(&request, Default::default());
    Ok(())
}

/// `OPEN_NEW_TAB`: a new window on a new chat.
pub(super) async fn open_new_tab(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request.payload_non_empty_str("workingDir");
    let result = ctx.services.host.open_new_window(working_dir).await;
    finish(&ctx, &request, "open_new_window", result);
    Ok(())
}

/// `OPEN_SESSION`: show a session in a window (the one that has it open, else a new one).
pub(super) async fn open_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    match request.payload_non_empty_str("sessionId") {
        Some(session_id) => {
            let working_dir = request.payload_non_empty_str("workingDir");
            let result = ctx
                .services
                .host
                .open_session(session_id, working_dir)
                .await;
            finish(&ctx, &request, "open_session", result);
        }
        None => ctx.ack(&request, Default::default()),
    }
    Ok(())
}

/// `OPEN_SETTINGS`: land on a settings page.
pub(super) async fn open_settings(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request.payload_non_empty_str("workingDir");
    let path = request.payload_non_empty_str("path");
    let result = ctx.services.host.open_settings(working_dir, path).await;
    finish(&ctx, &request, "open_settings", result);
    Ok(())
}

/// `OPEN_TERMINAL`: a terminal at the working directory.
pub(super) async fn open_terminal(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        ctx.error(&request, "workingDir is required");
        return Ok(());
    };
    let result = ctx.services.host.open_terminal(working_dir).await;
    finish(&ctx, &request, "open_terminal", result);
    Ok(())
}

/// `OPEN_DEV_TOOLS`: DevTools for the window that asked. A plain action with no payload.
pub(super) async fn open_dev_tools(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx.services.host.open_devtools(Some(&ctx.connection)).await;
    finish(&ctx, &request, "open_devtools", result);
    Ok(())
}

/// `OPEN_DIFF_TAB`: the review window for a pending permission request (`/diff/<toolUseId>`).
///
/// Only the id travels and nothing else needs to: the page fetches the change itself with
/// `GET_DIFF_PREVIEW`. The stored preview is still looked at (and left where it is: the question
/// is open, and the eventual answer needs it), so a click that lost the race with the decision
/// opens nothing instead of a window that reports there is nothing to review. That is not an
/// error: the request is acknowledged `ok`.
pub(super) async fn open_diff_tab(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(tool_use_id) = request.payload_non_empty_str("toolUseId") else {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "OPEN_DIFF_TAB requires a toolUseId".into()),
            ]),
        );
        return Ok(());
    };
    if ctx
        .services
        .chat
        .reviews()
        .peek_preview(tool_use_id)
        .is_none()
    {
        ctx.ack(&request, fields([("status", "ok".into())]));
        return Ok(());
    }
    let working_dir = request.payload_non_empty_str("workingDir");
    match ctx
        .services
        .host
        .open_diff_window(tool_use_id, working_dir)
        .await
    {
        Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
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

/// `CLOSE_DIFF_TAB`: close the review window once its request is answered. Fire-and-forget.
pub(super) async fn close_diff_tab(ctx: Ctx, request: Envelope) -> HandlerResult {
    if let Some(tool_use_id) = request.payload_non_empty_str("toolUseId") {
        let result = ctx.services.host.close_diff_window(tool_use_id).await;
        finish_quietly(&ctx, &request, "close_diff_window", result);
    }
    Ok(())
}

/// `SHOW_NOTIFICATION { title, body, sessionId? }`: an OS notification. Fire-and-forget.
pub(super) async fn show_notification(ctx: Ctx, request: Envelope) -> HandlerResult {
    let title = request.payload_str("title").unwrap_or("");
    let body = request.payload_str("body").unwrap_or("");
    let session_id = request.payload_non_empty_str("sessionId");
    let result = ctx
        .services
        .host
        .show_notification(title, body, session_id)
        .await;
    finish_quietly(&ctx, &request, "show_notification", result);
    Ok(())
}

/// `OPEN_FOLDER_DIALOG`: pick one folder and answer `{ path }`, `null` when cancelled.
pub(super) async fn open_folder_dialog(ctx: Ctx, request: Envelope) -> HandlerResult {
    match ctx.services.host.pick_files(PickMode::Folders, false).await {
        Ok(paths) => ctx.ack(
            &request,
            fields([(
                "path",
                paths.into_iter().next().map_or(Value::Null, Value::String),
            )]),
        ),
        Err(error) => ctx.error(&request, error),
    }
    Ok(())
}

/// `EXPORT_CHAT`: the OS save dialog, then the text at the path the user chose. The webview says
/// what the file holds, because the view of a chat it was drawn from is only assembled there.
pub(super) async fn export_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    let failed = |error: String| fields([("status", "error".into()), ("error", error.into())]);
    let Some(text) = request.payload_non_empty_str("text").map(str::to_owned) else {
        ctx.error(&request, "text is required");
        return Ok(());
    };
    let file_name = request
        .payload_non_empty_str("fileName")
        .unwrap_or("chat.md");
    let answer = match ctx.services.host.pick_save_path(file_name).await {
        Ok(None) => fields([("status", "cancelled".into())]),
        Ok(Some(path)) => match tokio::fs::write(&path, text).await {
            Ok(()) => fields([("status", "saved".into()), ("path", path.into())]),
            Err(error) => failed(error.to_string()),
        },
        Err(error) => failed(error.to_string()),
    };
    ctx.ack(&request, answer);
    Ok(())
}

/// `PICK_FILES`: files and/or folders; answers `{ paths }`, or `{ status: 'error', error }`.
pub(super) async fn pick_files(ctx: Ctx, request: Envelope) -> HandlerResult {
    let mode = request
        .payload_non_empty_str("mode")
        .map_or(PickMode::Files, PickMode::parse);
    let multiple = request.payload_bool("multiple").unwrap_or(true);
    match ctx.services.host.pick_files(mode, multiple).await {
        Ok(paths) => ctx.ack(
            &request,
            fields([(
                "paths",
                Value::Array(paths.into_iter().map(Value::String).collect()),
            )]),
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

#[cfg(test)]
mod tests {
    use crate::host::{HostError, PickMode};
    use crate::testing::{envelope, HostCall, TestRig};
    use serde_json::{json, Value};

    fn answer(rig: &TestRig, request_id: &str) -> crate::Envelope {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.request_id.as_deref() == Some(request_id))
            .unwrap_or_else(|| panic!("no answer for {request_id}"))
    }

    fn ack(rig: &TestRig, request_id: &str) -> Value {
        answer(rig, request_id).payload.unwrap()
    }

    #[tokio::test]
    async fn the_open_family_calls_the_host_and_always_acks() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "OPEN_URL",
                    Some("1"),
                    json!({ "url": "https://example.com" }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("OPEN_NEW_TAB", Some("2"), json!({ "workingDir": "/p" })),
            )
            .await;
        router
            .handle(
                "main",
                envelope(
                    "OPEN_SESSION",
                    Some("3"),
                    json!({ "sessionId": "s1", "workingDir": "/p" }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope(
                    "OPEN_SETTINGS",
                    Some("5"),
                    json!({ "path": "/settings/model" }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("OPEN_TERMINAL", Some("6"), json!({ "workingDir": "/p" })),
            )
            .await;
        router
            .handle("main", envelope("OPEN_DEV_TOOLS", Some("7"), json!({})))
            .await;
        router
            .handle("main", envelope("RESTART_BACKEND", Some("8"), json!({})))
            .await;

        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::OpenUrl("https://example.com".into()),
                HostCall::OpenNewWindow(Some("/p".into())),
                HostCall::OpenSession("s1".into(), Some("/p".into())),
                HostCall::OpenSettings(None, Some("/settings/model".into())),
                HostCall::OpenTerminal("/p".into()),
                HostCall::OpenDevtools(Some("main".into())),
            ]
        );
        for id in ["1", "2", "3", "5", "6", "7", "8"] {
            assert_eq!(ack(&rig, id), json!({ "requestId": id }));
            assert_eq!(answer(&rig, id).kind, "ACK");
        }
    }

    /// A review waiting for its answer, as the permission prompt leaves it.
    fn pending_review(rig: &TestRig, tool_use_id: &str) {
        rig.services.chat.reviews().store().remember(
            tool_use_id,
            crate::review::StoredPreview {
                file_path: "/p/cart.js".into(),
                old_content: "before\n".into(),
                new_content: "after\n".into(),
                hunks: vec![],
                input: serde_json::Map::new(),
                tool_name: "Write".into(),
                session_id: Some("sess-1".into()),
                control_request_id: Some("ctrl-1".into()),
            },
        );
    }

    #[tokio::test]
    async fn the_diff_window_opens_at_the_tool_use_and_closes_without_an_answer() {
        let rig = TestRig::new();
        pending_review(&rig, "toolu_1");
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "OPEN_DIFF_TAB",
                    Some("1"),
                    json!({ "toolUseId": "toolu_1", "workingDir": "/p" }),
                ),
            )
            .await;
        router
            .handle("main", envelope("OPEN_DIFF_TAB", Some("2"), json!({})))
            .await;
        router
            .handle(
                "main",
                envelope("CLOSE_DIFF_TAB", None, json!({ "toolUseId": "toolu_1" })),
            )
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::OpenDiffWindow("toolu_1".into(), Some("/p".into())),
                HostCall::CloseDiffWindow("toolu_1".into()),
            ]
        );
        assert_eq!(ack(&rig, "1"), json!({ "requestId": "1", "status": "ok" }));
        assert_eq!(
            ack(&rig, "2"),
            json!({ "requestId": "2", "status": "error", "error": "OPEN_DIFF_TAB requires a toolUseId" })
        );
        // Fire-and-forget: nothing but the two answers went out.
        assert_eq!(rig.sink.sent_to("main").len(), 2);
    }

    // The click lost the race with the decision: the preview is gone, so there is no review to put
    // in a window, and saying so would be reporting a failure that did not happen.
    #[tokio::test]
    async fn a_request_that_is_already_answered_opens_no_window() {
        let rig = TestRig::new();
        pending_review(&rig, "toolu_1");
        rig.services.chat.reviews().take_preview("toolu_1");
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "OPEN_DIFF_TAB",
                    Some("1"),
                    json!({ "toolUseId": "toolu_1", "workingDir": "/p" }),
                ),
            )
            .await;
        // And one that was never stored at all.
        router
            .handle(
                "main",
                envelope(
                    "OPEN_DIFF_TAB",
                    Some("2"),
                    json!({ "toolUseId": "toolu_never" }),
                ),
            )
            .await;

        assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
        assert_eq!(ack(&rig, "1"), json!({ "requestId": "1", "status": "ok" }));
        assert_eq!(ack(&rig, "2"), json!({ "requestId": "2", "status": "ok" }));
    }

    #[tokio::test]
    async fn opening_the_window_leaves_the_review_in_place_for_its_answer() {
        let rig = TestRig::new();
        pending_review(&rig, "toolu_1");
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "OPEN_DIFF_TAB",
                    Some("1"),
                    json!({ "toolUseId": "toolu_1" }),
                ),
            )
            .await;

        assert_eq!(
            rig.host.calls(),
            vec![HostCall::OpenDiffWindow("toolu_1".into(), None)]
        );
        assert!(rig
            .services
            .chat
            .reviews()
            .take_preview("toolu_1")
            .is_some());
    }

    #[tokio::test]
    async fn a_notification_goes_to_the_host_without_an_answer() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SHOW_NOTIFICATION",
                    None,
                    json!({ "title": "Done", "body": "All set", "sessionId": "s1" }),
                ),
            )
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::ShowNotification(
                "Done".into(),
                "All set".into(),
                Some("s1".into())
            )]
        );
        assert!(rig.sink.sent_to("main").is_empty(), "nothing is sent back");
    }

    #[tokio::test]
    async fn a_host_failure_is_logged_and_the_request_is_still_acked() {
        let rig = TestRig::new();
        rig.host.fail_with(HostError::Failed("no browser".into()));
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "OPEN_URL",
                    Some("1"),
                    json!({ "url": "https://example.com" }),
                ),
            )
            .await;
        router
            .handle("main", envelope("OPEN_DEV_TOOLS", Some("2"), json!({})))
            .await;
        assert_eq!(ack(&rig, "1"), json!({ "requestId": "1" }));
        assert_eq!(ack(&rig, "2"), json!({ "requestId": "2" }));
    }

    #[tokio::test]
    async fn a_capability_that_is_not_implemented_yet_answers_an_error_not_an_ack() {
        let rig = TestRig::new();
        rig.host
            .fail_with(HostError::not_implemented("open_terminal", "R2"));
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("OPEN_TERMINAL", Some("1"), json!({ "workingDir": "/p" })),
            )
            .await;
        let answer = answer(&rig, "1");
        assert_eq!(answer.kind, "ERROR");
        assert_eq!(
            answer.payload.unwrap()["error"],
            "open_terminal is not implemented yet (R2)"
        );
    }

    #[tokio::test]
    async fn open_terminal_needs_a_working_directory() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("OPEN_TERMINAL", Some("1"), json!({})))
            .await;
        let answer = answer(&rig, "1");
        assert_eq!(answer.kind, "ERROR");
        assert_eq!(
            answer.payload,
            Some(json!({ "requestId": "1", "error": "workingDir is required" }))
        );
    }

    #[tokio::test]
    async fn the_folder_dialog_answers_the_chosen_path_or_null() {
        let rig = TestRig::new();
        let router = rig.router();
        rig.host.set_picked(vec!["C:\\work\\app".into()]);
        router
            .handle("main", envelope("OPEN_FOLDER_DIALOG", Some("1"), json!({})))
            .await;
        assert_eq!(
            ack(&rig, "1"),
            json!({ "requestId": "1", "path": "C:\\work\\app" })
        );
        assert_eq!(
            rig.host.calls().last(),
            Some(&HostCall::PickFiles(PickMode::Folders, false))
        );

        rig.host.set_picked(vec![]);
        router
            .handle("main", envelope("OPEN_FOLDER_DIALOG", Some("2"), json!({})))
            .await;
        assert_eq!(ack(&rig, "2"), json!({ "requestId": "2", "path": null }));
    }

    #[tokio::test]
    async fn a_failed_folder_dialog_is_an_error_but_a_failed_file_dialog_is_an_error_ack() {
        let rig = TestRig::new();
        rig.host
            .fail_with(HostError::not_implemented("pick_files", "R2"));
        let router = rig.router();
        router
            .handle("main", envelope("OPEN_FOLDER_DIALOG", Some("1"), json!({})))
            .await;
        let first = answer(&rig, "1");
        assert_eq!(first.kind, "ERROR");
        assert_eq!(
            first.payload.unwrap()["error"],
            "pick_files is not implemented yet (R2)"
        );

        router
            .handle(
                "main",
                envelope(
                    "PICK_FILES",
                    Some("2"),
                    json!({ "mode": "folders", "multiple": false }),
                ),
            )
            .await;
        let second = answer(&rig, "2");
        assert_eq!(second.kind, "ACK");
        assert_eq!(second.payload.unwrap()["status"], "error");
        assert_eq!(
            rig.host.calls().last(),
            Some(&HostCall::PickFiles(PickMode::Folders, false))
        );
    }

    fn export_request() -> Value {
        json!({ "fileName": "My chat.md", "text": "# My chat\n" })
    }

    #[tokio::test]
    async fn exporting_a_chat_writes_it_where_the_user_chose() {
        let rig = TestRig::new();
        let folder = rig.paths.home().join("exports");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("chosen.md").to_string_lossy().into_owned();
        rig.host.set_picked(vec![path.clone()]);
        rig.router()
            .handle("main", envelope("EXPORT_CHAT", Some("1"), export_request()))
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::PickSavePath("My chat.md".into())]
        );
        assert_eq!(
            ack(&rig, "1"),
            json!({ "requestId": "1", "status": "saved", "path": path })
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# My chat\n");
    }

    #[tokio::test]
    async fn cancelling_the_save_dialog_writes_nothing() {
        let rig = TestRig::new();
        rig.host.set_picked(vec![]);
        rig.router()
            .handle("main", envelope("EXPORT_CHAT", Some("1"), export_request()))
            .await;
        assert_eq!(
            ack(&rig, "1"),
            json!({ "requestId": "1", "status": "cancelled" })
        );
    }

    #[tokio::test]
    async fn a_failed_export_says_why() {
        let rig = TestRig::new();
        let missing = rig.paths.home().join("no/such/folder/chat.md");
        rig.host
            .set_picked(vec![missing.to_string_lossy().into_owned()]);
        rig.router()
            .handle("main", envelope("EXPORT_CHAT", Some("1"), export_request()))
            .await;
        let answer = ack(&rig, "1");
        assert_eq!(answer["status"], "error");
        assert!(answer["error"]
            .as_str()
            .is_some_and(|text| !text.is_empty()));

        rig.host
            .fail_with(HostError::not_implemented("pick_save_path", "R2"));
        rig.router()
            .handle("main", envelope("EXPORT_CHAT", Some("2"), export_request()))
            .await;
        assert_eq!(ack(&rig, "2")["status"], "error");
    }

    #[tokio::test]
    async fn pick_files_defaults_to_files_and_multiple() {
        let rig = TestRig::new();
        rig.host.set_picked(vec!["a.txt".into(), "b.txt".into()]);
        let router = rig.router();
        router
            .handle("main", envelope("PICK_FILES", Some("1"), json!({})))
            .await;
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::PickFiles(PickMode::Files, true)]
        );
        assert_eq!(
            ack(&rig, "1"),
            json!({ "requestId": "1", "paths": ["a.txt", "b.txt"] })
        );
    }
}
