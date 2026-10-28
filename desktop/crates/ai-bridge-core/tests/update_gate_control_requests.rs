//! `SEND_CONTROL_REQUEST` while an update of the app is being installed, over the real CLI driver and
//! the fake CLI (`src/bin/fake-claude.rs`).
//!
//! With the installing gate up, two kinds of request are answered with the `updateInstalling` refusal
//! before they change anything: one that would **start a CLI** (a chat with no session yet) and one on a
//! live session whose subtype is **not on the allowlist** of state-only subtypes (the side question,
//! `/btw`, `reload_plugins`, `rewind_files`, `mcp_message`, and any subtype nobody has heard of). A side
//! question is not counted as a reply by the busy check - it is written to stdin outside the task queue
//! and never sets `streaming` - so the gate is what keeps it from starting during an install.
//! `/reload-plugins` can install plugins and start MCP servers, which an installer must not cut off
//! halfway. Requests that only change or read the state of a live session (`stop_task`, `interrupt`,
//! `set_model`, `set_permission_mode`, `mcp_status`, ...) are not turned away.

mod chat_support;

use ai_bridge_core::app_update::busy_reason;
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const SESSION: &str = "sess-gate-control";

fn refusal(answer: &Value) {
    assert_eq!(answer["status"], "error", "{answer}");
    assert_eq!(answer["error"], "An update is being installed.", "{answer}");
    assert_eq!(answer["reason"], "updateInstalling", "{answer}");
    assert!(answer.get("sent").is_none(), "{answer}");
}

/// The CLI waits for a control request of this subtype (other lines are read and skipped).
fn expect_control(subtype: &str) -> Value {
    json!({ "expect": { "type": "control_request", "request": { "subtype": subtype } } })
}

/// `SEND_CONTROL_REQUEST` from the window "w1", in the chat of `SESSION`.
async fn control(rig: &Rig, project: &Project, request: Value) -> Value {
    let subtype = request["subtype"].as_str().unwrap().to_owned();
    rig.request(
        "w1",
        MessageType::SEND_CONTROL_REQUEST,
        json!({
            "requestId": format!("ai-bridge-cmd-{subtype}-1"),
            "request": request,
            "sessionId": SESSION,
            "workingDir": project.path()
        }),
    )
    .await
    .payload()
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn has_line(project: &Project, text: &str) -> bool {
    project.stdin_log().iter().any(|line| line.contains(text))
}

#[tokio::test]
async fn a_control_request_that_would_start_a_cli_is_refused_while_the_gate_is_up() {
    let rig = Rig::new();
    let project = rig.project(
        "starts-a-cli",
        &[init(), expect_control("mcp_status"), sleeping()],
    );
    rig.services.install_gate.raise();

    // A subtype on the allowlist as the first act of a chat is what starts a CLI: refused for that
    // reason alone, since the allowlist would have let it through on a live session.
    let answer = control(&rig, &project, json!({ "subtype": "mcp_status" })).await;
    refusal(&answer);
    // `/reload-plugins` first thing: refused as well (it is not on the allowlist either).
    let answer = control(&rig, &project, json!({ "subtype": "reload_plugins" })).await;
    refusal(&answer);
    // `/btw` first thing: refused as well.
    let answer = control(
        &rig,
        &project,
        json!({ "subtype": "side_question", "question": "why?" }),
    )
    .await;
    refusal(&answer);

    assert!(project.records().is_empty(), "no CLI was started");
    assert_eq!(
        rig.services.sessions.subscribed_session("w1"),
        None,
        "the window was not subscribed to a session that will not start"
    );
    assert!(rig.services.sessions.get_process(SESSION).is_none());

    // The install is given up: the same request starts the CLI and reaches it.
    rig.services.install_gate.lower();
    let answer = control(&rig, &project, json!({ "subtype": "mcp_status" })).await;
    assert_eq!(answer["sent"], true, "{answer}");
    until("the CLI to read the request", || {
        has_line(&project, "mcp_status")
    })
    .await;
    assert_eq!(project.records().len(), 1);
}

#[tokio::test]
async fn on_a_live_session_the_side_question_is_refused_but_a_change_of_state_goes_through() {
    let rig = Rig::new();
    let project = rig.project(
        "live-session",
        &[
            init(),
            expect_user(),
            assistant("hello"),
            result("hello"),
            expect_control("mcp_status"),
            expect_control("stop_task"),
            expect_control("reload_plugins"),
            expect_control("side_question"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &project, SESSION, "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    rig.wait_for_starts(&project, 1).await;
    assert_eq!(busy_reason(&rig.services, false), None, "the turn is over");

    rig.services.install_gate.raise();

    // Only a change or a read of state: through, with the gate up. (The installer ends the session
    // anyway; stopping a task is no reason to turn the request away.)
    let answer = control(&rig, &project, json!({ "subtype": "mcp_status" })).await;
    assert_eq!(answer["sent"], true, "{answer}");
    let answer = control(
        &rig,
        &project,
        json!({ "subtype": "stop_task", "task_id": "bdev1" }),
    )
    .await;
    assert_eq!(answer["sent"], true, "{answer}");
    let model = rig
        .request("w1", MessageType::SET_MODEL, json!({ "model": "opus" }))
        .await
        .payload();
    assert_eq!(model["status"], "ok", "{model}");
    let mode = rig
        .request(
            "w1",
            MessageType::SET_PERMISSION_MODE,
            json!({ "inputMode": "plan" }),
        )
        .await
        .payload();
    assert_eq!(mode["status"], "ok", "{mode}");
    assert_eq!(mode["applied"], true, "{mode}");
    // The user line, the two control requests, set_model and set_permission_mode.
    let log = project.wait_for_stdin(5).await;
    assert!(log.iter().any(|line| line.contains("stop_task")));
    assert!(log.iter().any(|line| line.contains("set_permission_mode")));

    // `/reload-plugins` can install plugins and start MCP servers: refused, and nothing was written
    // to the CLI for it. (The webview then sends the command as text, which the gate refuses too.)
    let answer = control(&rig, &project, json!({ "subtype": "reload_plugins" })).await;
    refusal(&answer);
    assert!(
        !has_line(&project, "reload_plugins"),
        "reload_plugins never reached the CLI: {:?}",
        project.stdin_log()
    );

    // A model call: refused, and nothing was written to the CLI for it.
    let answer = control(
        &rig,
        &project,
        json!({ "subtype": "side_question", "question": "why?" }),
    )
    .await;
    refusal(&answer);
    assert!(
        !has_line(&project, "side_question"),
        "the side question never reached the CLI: {:?}",
        project.stdin_log()
    );

    // The install is given up: both go through. And while a side question runs nothing marks the
    // session as replying, which is why the busy check cannot be what holds the install back.
    rig.services.install_gate.lower();
    let answer = control(&rig, &project, json!({ "subtype": "reload_plugins" })).await;
    assert_eq!(answer["sent"], true, "{answer}");
    until("the CLI to read the reload", || {
        has_line(&project, "reload_plugins")
    })
    .await;
    let answer = control(
        &rig,
        &project,
        json!({ "subtype": "side_question", "question": "why?" }),
    )
    .await;
    assert_eq!(answer["sent"], true, "{answer}");
    until("the CLI to read the side question", || {
        has_line(&project, "side_question")
    })
    .await;
    assert_eq!(
        busy_reason(&rig.services, false),
        None,
        "a side question is not counted as a reply"
    );
    assert_eq!(project.records().len(), 1, "one CLI served all of it");
}

/// Every `control_request` subtype that only changes or reads the state of a session (the allowlist
/// of `handlers::chat::STATE_ONLY_SUBTYPES`).
const STATE_ONLY: [&str; 7] = [
    "interrupt",
    "stop_task",
    "set_model",
    "set_permission_mode",
    "set_max_thinking_tokens",
    "mcp_status",
    "get_context_usage",
];

/// What the gate does not know about, or knows to be more than a change of state: a model call, a
/// plugin reload (which can install plugins and start MCP servers), a rewind of files, a message for
/// an MCP server, and a subtype nobody has heard of.
const NOT_STATE_ONLY: [&str; 7] = [
    "side_question",
    "reload_plugins",
    "rewind_files",
    "mcp_message",
    "mcp_set_servers",
    "initialize",
    "a_subtype_the_cli_learns_next_year",
];

#[tokio::test]
async fn on_a_live_session_only_the_subtypes_on_the_allowlist_go_through_while_the_gate_is_up() {
    let rig = Rig::new();
    let mut scenario = vec![init(), expect_user(), assistant("hello"), result("hello")];
    scenario.extend(STATE_ONLY.iter().map(|subtype| expect_control(subtype)));
    // Read after the gate came down again, as the proof that the gate is what turned them away.
    scenario.extend(NOT_STATE_ONLY.iter().map(|subtype| expect_control(subtype)));
    scenario.push(sleeping());
    let project = rig.project("allowlist", &scenario);
    rig.send_message("w1", &project, SESSION, "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    rig.wait_for_starts(&project, 1).await;

    rig.services.install_gate.raise();

    // Each subtype on the list goes through, with the gate up.
    for subtype in STATE_ONLY {
        let answer = control(&rig, &project, json!({ "subtype": subtype })).await;
        assert_eq!(answer["sent"], true, "{subtype}: {answer}");
    }
    // The user line and one line for each.
    let log = project.wait_for_stdin(1 + STATE_ONLY.len()).await;
    for subtype in STATE_ONLY {
        assert!(
            log.iter().any(|line| line.contains(subtype)),
            "{subtype} reached the CLI: {log:?}"
        );
    }

    // Everything else is refused with the installing refusal and written nowhere.
    for subtype in NOT_STATE_ONLY {
        let answer = control(&rig, &project, json!({ "subtype": subtype })).await;
        refusal(&answer);
    }
    // A request with no subtype, or one that is not text, is not known to be a change of state.
    for request in [
        json!({}),
        json!({ "subtype": 7 }),
        json!({ "subtype": null }),
    ] {
        let answer = rig
            .request(
                "w1",
                MessageType::SEND_CONTROL_REQUEST,
                json!({
                    "requestId": "ai-bridge-cmd-odd-1",
                    "request": request,
                    "sessionId": SESSION,
                    "workingDir": project.path()
                }),
            )
            .await
            .payload();
        refusal(&answer);
    }
    for subtype in NOT_STATE_ONLY {
        assert!(
            !has_line(&project, subtype),
            "{subtype} never reached the CLI: {:?}",
            project.stdin_log()
        );
    }
    assert_eq!(project.stdin_log().len(), 1 + STATE_ONLY.len());

    // The install is given up: the same requests go through, so it was the gate that refused them.
    rig.services.install_gate.lower();
    for subtype in NOT_STATE_ONLY {
        let answer = control(&rig, &project, json!({ "subtype": subtype })).await;
        assert_eq!(answer["sent"], true, "{subtype}: {answer}");
    }
    let log = project
        .wait_for_stdin(1 + STATE_ONLY.len() + NOT_STATE_ONLY.len())
        .await;
    for subtype in NOT_STATE_ONLY {
        assert!(
            log.iter().any(|line| line.contains(subtype)),
            "{subtype} reached the CLI: {log:?}"
        );
    }
    assert_eq!(project.records().len(), 1, "one CLI served all of it");
}
