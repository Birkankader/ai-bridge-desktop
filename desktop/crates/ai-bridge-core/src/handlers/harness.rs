//! `GET_HARNESS_STATUS` (`getHarnessStatus.ts`) and `INSTALL_HARNESS` (`installHarness.ts`), and the
//! `HARNESS_INSTALL_STATUS` push.
//!
//! * `GET_HARNESS_STATUS { workingDir? }` answers `ACK { requestId, status: 'ok', harnesses }`: one
//!   row per harness (Claude Code included), each `{ harness, installed, source?, location?,
//!   version?, error?, installable }`. A failure is `ACK { status: 'error', error }`, not `ERROR`,
//!   as in Node. Without a `workingDir` the process's current directory is used, as `process.cwd()`
//!   was.
//! * `INSTALL_HARNESS { harness }` answers at once (`ACK { status: 'ok' }`, or `ACK { status:
//!   'error', error: 'Unknown harness: <x>' }`), because npm can take minutes, past the request
//!   timeout. The outcome follows as a `HARNESS_INSTALL_STATUS` broadcast to every window:
//!   `{ harness, status: 'installed' }` or `{ harness, status: 'failed', error }`.

use super::fields;
use crate::harness::{is_acp_harness, status::harness_statuses};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;

/// `String(value)` of a JSON value: what the Node handler put in its error text.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
        Some(other) => other.to_string(),
    }
}

pub(super) async fn get_harness_status(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = match request.payload_non_empty_str("workingDir") {
        Some(dir) => Ok(dir.to_owned()),
        None => std::env::current_dir().map(|dir| dir.to_string_lossy().into_owned()),
    };
    let working_dir = match working_dir {
        Ok(dir) => dir,
        Err(error) => {
            ctx.ack(
                &request,
                fields([
                    ("status", "error".into()),
                    ("error", error.to_string().into()),
                ]),
            );
            return Ok(());
        }
    };
    let statuses = harness_statuses(&ctx.services.cli, &ctx.services.paths, &working_dir).await;
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            (
                "harnesses",
                Value::Array(statuses.iter().map(|status| status.to_json()).collect()),
            ),
        ]),
    );
    Ok(())
}

pub(super) async fn install_harness(ctx: Ctx, request: Envelope) -> HandlerResult {
    let requested = request.payload_value("harness");
    let harness = match requested.and_then(Value::as_str) {
        Some(id) if is_acp_harness(id) => id.to_owned(),
        _ => {
            ctx.ack(
                &request,
                fields([
                    ("status", "error".into()),
                    (
                        "error",
                        format!("Unknown harness: {}", js_string(requested)).into(),
                    ),
                ]),
            );
            return Ok(());
        }
    };
    // An update of the app is being installed: `npm install` would be cut off midway.
    if ctx.services.install_gate.is_up() {
        ctx.ack(&request, crate::app_update::refusal_fields());
        return Ok(());
    }
    ctx.ack(&request, fields([("status", "ok".into())]));

    let installer = &ctx.services.harness_installer;
    let env = match installer.env_override() {
        Some(env) => env,
        None => ctx.services.cli.context(None).await.env,
    };
    let outcome = ctx
        .services
        .harness_installer
        .install(&ctx.services.paths, &harness, &env)
        .await;
    match outcome {
        Ok(()) => ctx.broadcast(
            MessageType::HARNESS_INSTALL_STATUS,
            fields([
                ("harness", harness.as_str().into()),
                ("status", "installed".into()),
            ]),
        ),
        Err(error) => {
            tracing::error!("Installing {harness} failed: {error}");
            ctx.broadcast(
                MessageType::HARNESS_INSTALL_STATUS,
                fields([
                    ("harness", harness.as_str().into()),
                    ("status", "failed".into()),
                    ("error", error.into()),
                ]),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, TestRig};
    use serde_json::json;
    use std::path::{Path, PathBuf};

    #[cfg(windows)]
    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let file = dir.join(format!("{name}.cmd"));
        std::fs::write(&file, format!("@echo off\r\n{body}\r\n")).unwrap();
        file
    }

    #[cfg(unix)]
    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let file = dir.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// The global settings: a `cliPath` and the places the ACP harnesses run from (Codex from
    /// `deepseek`'s). Settings win over PATH, so these tests never run a harness of the machine they
    /// happen to run on.
    fn write_settings(rig: &TestRig, cli: &Path, opencode: &Path, deepseek: &Path) {
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            rig.paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, harnessPaths: {{ opencode: {}, deepseek: {}, codex: {} }} }};\n",
                json!(cli.to_string_lossy()),
                json!(opencode.to_string_lossy()),
                json!(deepseek.to_string_lossy()),
                json!(deepseek.to_string_lossy()),
            ),
        )
        .unwrap();
    }

    async fn request(rig: &TestRig, kind: &str, payload: Value) -> Vec<Envelope> {
        let router = rig.router();
        router
            .handle("main", envelope(kind, Some("r1"), payload))
            .await;
        rig.sink.sent_to("main")
    }

    #[tokio::test]
    async fn lists_every_harness_with_where_it_runs_from_and_its_version() {
        let rig = TestRig::new();
        let project = rig.project_dir("p");
        let bin = Path::new(&project).join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let version = if cfg!(windows) {
            "echo 2.1.5 (Claude Code)"
        } else {
            "echo '2.1.5 (Claude Code)'"
        };
        let claude = write_script(&bin, "fake-claude", version);
        let opencode = write_script(&bin, "fake-opencode", "echo 1.4.2");
        let missing = Path::new(&project).join("nowhere");
        write_settings(&rig, &claude, &opencode, &missing);

        let sent = request(&rig, "GET_HARNESS_STATUS", json!({ "workingDir": project })).await;

        let ack = sent.iter().find(|e| e.kind == "ACK").expect("an ACK");
        let payload = ack.payload.clone().unwrap();
        assert_eq!(payload["requestId"], "r1");
        assert_eq!(payload["status"], "ok");
        let rows = payload["harnesses"].as_array().unwrap();
        let ids: Vec<&str> = rows
            .iter()
            .map(|r| r["harness"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["claude", "opencode", "deepseek", "codex", "native"]);

        assert_eq!(rows[0]["installed"], true);
        assert_eq!(rows[0]["source"], "setting");
        assert_eq!(rows[0]["installable"], false);
        assert_eq!(rows[0]["version"], "2.1.5");

        assert_eq!(rows[1]["installed"], true);
        assert_eq!(rows[1]["source"], "setting");
        assert_eq!(rows[1]["location"], opencode.to_string_lossy().as_ref());
        assert_eq!(rows[1]["version"], "1.4.2");
        assert_eq!(rows[1]["installable"], true);
        assert!(rows[1].get("error").is_none());

        // The location entered in Settings could not be used: the row says why, in both cases.
        for row in [&rows[2], &rows[3]] {
            assert_eq!(
                row["error"].as_str().unwrap().lines().next().unwrap(),
                format!("{} does not exist.", missing.display())
            );
            assert_eq!(row["installable"], true);
        }
    }

    #[tokio::test]
    async fn an_unknown_harness_is_an_error_ack_and_installs_nothing() {
        let rig = TestRig::new();
        for (harness, shown) in [
            (json!("claude"), "claude"),
            (json!("bogus"), "bogus"),
            (json!(3), "3"),
            (Value::Null, "null"),
        ] {
            let sent = request(&rig, "INSTALL_HARNESS", json!({ "harness": harness })).await;
            let ack = sent
                .iter()
                .rev()
                .find(|e| e.kind == "ACK")
                .unwrap()
                .payload
                .clone()
                .unwrap();
            assert_eq!(ack["status"], "error");
            assert_eq!(ack["error"], format!("Unknown harness: {shown}"));
        }
        let sent = request(&rig, "INSTALL_HARNESS", json!({})).await;
        let ack = sent.last().unwrap().payload.clone().unwrap();
        assert_eq!(ack["error"], "Unknown harness: undefined");
        assert!(rig.sink.broadcasts().is_empty());
    }

    /// A PATH that holds only a fake `npm`. It lays an opencode package out under `--prefix` when
    /// `installs`, and fails otherwise. (The rig's own PATH has the machine's real npm.)
    fn fake_npm(dir: &Path, installs: bool) -> crate::cli::Env {
        let bin = dir.join("fake-npm-bin");
        std::fs::create_dir_all(&bin).unwrap();
        let body = match (cfg!(windows), installs) {
            (true, true) => {
                "set \"DIR=%~4\"\r\nmkdir \"%DIR%\\node_modules\\@opencode\\cli\\bin\"\r\n\
                 > \"%DIR%\\node_modules\\@opencode\\cli\\package.json\" echo {\"name\":\"@opencode/cli\",\"bin\":{\"opencode\":\"bin/opencode.js\"}}\r\n\
                 > \"%DIR%\\node_modules\\@opencode\\cli\\bin\\opencode.js\" echo //"
            }
            (true, false) => "echo registry unreachable 1>&2\r\nexit /b 1",
            (false, true) => {
                "DIR=\"$4\"\n/bin/mkdir -p \"$DIR/node_modules/@opencode/cli/bin\"\n\
                 echo '{\"name\":\"@opencode/cli\",\"bin\":{\"opencode\":\"bin/opencode.js\"}}' > \"$DIR/node_modules/@opencode/cli/package.json\"\n\
                 echo '//' > \"$DIR/node_modules/@opencode/cli/bin/opencode.js\""
            }
            (false, false) => "echo registry unreachable >&2\nexit 1",
        };
        write_script(&bin, "npm", body);
        crate::cli::Env::new().with("PATH", bin.to_string_lossy())
    }

    #[tokio::test]
    async fn an_install_is_acknowledged_at_once_and_its_outcome_is_broadcast() {
        for installs in [true, false] {
            let rig = TestRig::new();
            rig.services
                .harness_installer
                .use_env(Some(fake_npm(&rig.paths.home().join("t"), installs)));

            let sent = request(&rig, "INSTALL_HARNESS", json!({ "harness": "opencode" })).await;

            let ack = sent.iter().find(|e| e.kind == "ACK").unwrap();
            assert_eq!(
                ack.payload.clone().unwrap(),
                json!({ "requestId": "r1", "status": "ok" })
            );
            let broadcasts = rig.sink.broadcasts();
            assert_eq!(broadcasts.len(), 1);
            assert_eq!(broadcasts[0].kind, "HARNESS_INSTALL_STATUS");
            let payload = broadcasts[0].payload.clone().unwrap();
            assert_eq!(payload["harness"], "opencode");
            if installs {
                assert_eq!(
                    payload,
                    json!({ "harness": "opencode", "status": "installed" })
                );
            } else {
                assert_eq!(payload["status"], "failed");
                assert!(
                    payload["error"]
                        .as_str()
                        .unwrap()
                        .starts_with("npm install @opencode/cli@latest failed: "),
                    "{payload}"
                );
            }
        }
    }

    // `npm install` writes into the app's own folders; the installer of an app update would end it.
    #[tokio::test]
    async fn an_app_update_is_busy_while_a_harness_installs_and_only_then() {
        let rig = TestRig::new();
        let env = fake_npm(&rig.paths.home().join("t"), true);
        assert!(!crate::app_update::is_busy(&rig.services));

        let installer = rig.services.harness_installer.clone();
        let install = installer.install(&rig.paths, "opencode", &env);
        tokio::pin!(install);
        // One poll starts the install: it registers itself before it first waits for npm.
        tokio::select! {
            biased;
            _ = &mut install => panic!("npm cannot have finished yet"),
            () = std::future::ready(()) => {}
        }
        assert!(crate::app_update::is_busy(&rig.services));
        // It is named, and "Install anyway" does not cover it.
        for allow in [false, true] {
            assert_eq!(
                crate::app_update::busy_reason(&rig.services, allow),
                Some(crate::app_update::BusyReason::HarnessInstall)
            );
        }

        install.await.unwrap();
        assert!(!crate::app_update::is_busy(&rig.services));
    }

    #[test]
    fn the_unknown_harness_text_is_what_string_made_of_it() {
        assert_eq!(js_string(Some(&json!(["a", null, 2]))), "a,,2");
        assert_eq!(js_string(Some(&json!({ "a": 1 }))), "[object Object]");
        assert_eq!(js_string(Some(&json!(true))), "true");
    }
}
