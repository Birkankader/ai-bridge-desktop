//! The commands that write the CLI's MCP configuration (`claude mcp add-json`, `remove`, `logout`)
//! and an update of the app, end to end over the router and the fake CLI.
//!
//! The installer ends the process, and with it a CLI that is half way through editing its
//! configuration. So such a command is work that makes an install wait (`busy` with the reason
//! `mcpConfig`, which no "Install anyway" overrides), and none starts while an install is going
//! ahead: it is refused with the `updateInstalling` answer and runs nothing. The read-only probes
//! (the list of servers) stay as they were.

mod mcp_support;

use ai_bridge_core::app_update::{busy_reason, BusyReason};
use ai_bridge_core::MessageType;
use mcp_support::*;
use serde_json::{json, Value};

const WINDOW: &str = "main";

async fn ask(rig: &Rig, kind: MessageType, body: Value) -> Value {
    rig.request(WINDOW, kind, body).await.payload()
}

fn refusal(answer: &Value, what: &str) {
    assert_eq!(answer["status"], "error", "{what}: {answer}");
    assert_eq!(
        answer["error"], "An update is being installed.",
        "{what}: {answer}"
    );
    assert_eq!(answer["reason"], "updateInstalling", "{what}: {answer}");
}

/// The three commands that write the CLI's configuration, as requests about `project`.
fn writes(project: &Project) -> [(&'static str, MessageType, Value); 3] {
    [
        (
            "add-json",
            MessageType::ADD_MCP_SERVER,
            json!({ "name": "srv", "config": { "command": "x" }, "workingDir": project.path() }),
        ),
        (
            "remove",
            MessageType::REMOVE_MCP_SERVER,
            json!({ "name": "srv", "workingDir": project.path() }),
        ),
        (
            "logout",
            MessageType::CLEAR_MCP_SERVER_AUTH,
            json!({ "name": "srv", "workingDir": project.path() }),
        ),
    ]
}

#[tokio::test]
async fn the_commands_that_write_the_cli_configuration_are_refused_while_the_gate_is_up() {
    let rig = rig().await;
    let project = rig.project("gate-up", &lines(&["done"]));
    rig.services.install_gate.raise();

    for (what, kind, body) in writes(&project) {
        let answer = ask(&rig, kind, body).await;
        refusal(&answer, what);
        assert!(answer["requestId"].is_string(), "{what}: {answer}");
        assert!(answer.get("name").is_none(), "{what}: {answer}");
    }
    assert!(project.records().is_empty(), "no CLI was started");
    assert_eq!(rig.services.mcp.config_writes.in_flight(), 0);
    assert_eq!(busy_reason(&rig.services, false), None);

    // A request that is not valid is still answered the old way, gate or no gate.
    let answer = ask(
        &rig,
        MessageType::REMOVE_MCP_SERVER,
        json!({ "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["error"], "Missing name", "{answer}");

    // The read-only list is not turned away: it starts a CLI that writes nothing.
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVERS,
        json!({ "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["status"], "ok", "{answer}");
    assert_eq!(rig.services.mcp.config_writes.in_flight(), 0);

    // The install is given up: the same requests run, one CLI each.
    rig.services.install_gate.lower();
    let before = mcp_commands(&project).len();
    for (what, kind, body) in writes(&project) {
        let answer = ask(&rig, kind, body).await;
        assert_eq!(answer["status"], "ok", "{what}: {answer}");
    }
    let commands = mcp_commands(&project);
    let ran: Vec<&str> = commands[before..]
        .iter()
        .map(|argv| argv[1].as_str())
        .collect();
    assert_eq!(ran, ["add-json", "remove", "logout"], "{commands:?}");
    assert_eq!(rig.services.mcp.config_writes.in_flight(), 0, "all ended");
}

// A write that is running is work the install waits for: `busy` with the reason `mcpConfig`, and
// "Install anyway" does not override it.
#[tokio::test]
async fn a_running_config_write_makes_an_app_update_wait_and_install_anyway_does_not_override_it() {
    for index in 0..3 {
        let rig = rig().await;
        // The CLI takes a moment to write.
        let project = rig.project("write-busy", &[json!({ "sleep_ms": 2000 })]);
        let (what, kind, body) = writes(&project).into_iter().nth(index).unwrap();
        rig.host.offer_update("0.14.0");
        let found = rig
            .request(WINDOW, MessageType::CHECK_FOR_UPDATE, json!({}))
            .await
            .payload();
        assert_eq!(found["available"], true, "{what}: {found}");
        assert_eq!(busy_reason(&rig.services, true), None, "{what}");

        let writing = ask(&rig, kind, body);
        let watching = async {
            // The CLI is running, so the write is registered (it registers before it starts it).
            rig.wait_for_starts(&project, 1).await;
            for allow in [false, true] {
                assert_eq!(
                    busy_reason(&rig.services, allow),
                    Some(BusyReason::McpConfig),
                    "{what}, allow = {allow}"
                );
            }
            assert_eq!(rig.services.mcp.config_writes.in_flight(), 1, "{what}");
            for payload in [json!({}), json!({ "allowBackgroundTasks": true })] {
                let busy = rig
                    .request(WINDOW, MessageType::INSTALL_UPDATE, payload)
                    .await
                    .payload();
                assert_eq!(busy["status"], "busy", "{what}: {busy}");
                assert_eq!(busy["reason"], "mcpConfig", "{what}: {busy}");
                assert!(busy.get("count").is_none(), "{what}: {busy}");
            }
            assert!(rig.host.update_calls().is_empty(), "nothing was downloaded");
            assert!(!rig.services.install_gate.is_up());
        };
        let (answer, ()) = tokio::join!(writing, watching);

        assert_eq!(answer["status"], "ok", "{what}: {answer}");
        // It has ended: it no longer holds the install back.
        assert_eq!(busy_reason(&rig.services, true), None, "{what}");
        assert_eq!(rig.services.mcp.config_writes.in_flight(), 0, "{what}");
    }
}

/// A write that is refused or has failed leaves nothing counted: a CLI that cannot be found ends
/// the registration with the request.
#[tokio::test]
async fn a_config_write_that_fails_is_not_left_counted() {
    let rig = rig().await;
    let project = rig.project("write-fails", &[]);
    use_cli(
        &rig,
        &rig.dir
            .path()
            .join("no-such-claude")
            .join("claude.exe")
            .to_string_lossy(),
    )
    .await;
    for (what, kind, body) in writes(&project) {
        let answer = ask(&rig, kind, body).await;
        assert_eq!(answer["status"], "error", "{what}: {answer}");
        assert_eq!(rig.services.mcp.config_writes.in_flight(), 0, "{what}");
    }
    assert_eq!(busy_reason(&rig.services, false), None);
}
