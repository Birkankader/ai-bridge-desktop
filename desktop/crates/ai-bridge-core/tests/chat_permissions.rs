//! Permissions and control requests, end to end: the CLI asks (`can_use_tool`), the window answers
//! (`TOOL_RESPONSE`), and the `control_response` that reaches the CLI's stdin is checked byte for
//! byte. Also interrupt, `set_model`, `set_permission_mode` and `SEND_CONTROL_REQUEST`.
//!
//! Ports `toolResponse.test.ts`, `stopSession.test.ts`, `sendControlRequest.test.ts` and the
//! live half of `setPermissionMode.test.ts`.

mod chat_support;

use ai_bridge_core::chat::tool_decision::USER_DECLINED_PREFIX;
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};

const SESSION: &str = "sess-perm";

fn permission_request() -> Value {
    json!({ "emit": { "type": "control_request", "request_id": "perm-1",
        "request": { "subtype": "can_use_tool", "tool_name": "Bash",
            "input": { "command": "echo hi" }, "tool_use_id": "toolu_1" } } })
}

/// A turn that asks one permission, waits for the answer and then finishes.
fn asking_scenario() -> Vec<Value> {
    vec![
        init(),
        expect_user(),
        permission_request(),
        json!({ "expect": { "type": "control_response" } }),
        json!({ "emit": { "type": "user", "session_id": "$session", "message": { "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": "toolu_1", "content": "hi" }] } } }),
        assistant("done"),
        result("done"),
        sleeping(),
    ]
}

/// Start a turn and wait for the permission request to reach `w1`.
async fn ask(rig: &Rig, project: &Project) {
    rig.send_message("w1", project, SESSION, "run it", json!({}))
        .await;
    let event = rig
        .recorder
        .wait_for_cli_event("w1", "control_request")
        .await;
    assert_eq!(event["request_id"], "perm-1");
}

fn answer(extra: Value) -> Value {
    let mut payload =
        json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1", "approved": true });
    payload
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().cloned().unwrap_or_default());
    payload
}

#[tokio::test]
async fn an_approval_reaches_the_cli_as_the_exact_control_response() {
    let rig = Rig::new();
    let project = rig.project("allow", &asking_scenario());
    ask(&rig, &project).await;

    // The request is held for a window that reloads.
    let pending = rig
        .services
        .sessions
        .get_session(SESSION)
        .unwrap()
        .pending_control_requests;
    assert_eq!(pending.len(), 1);

    let reply = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            answer(json!({ "updatedInput": { "command": "echo hi" } })),
        )
        .await;
    assert_eq!(reply.kind(), "ACK");
    assert_eq!(reply.payload()["status"], "resolved");

    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{"command":"echo hi"}}}}"#
    );
    // Every window of the session hears it is settled, and the request is no longer pending.
    let resolved = rig
        .recorder
        .payloads("w1", MessageType::PERMISSION_RESOLVED);
    assert_eq!(resolved, [json!({ "controlRequestId": "perm-1" })]);
    assert!(rig
        .services
        .sessions
        .get_session(SESSION)
        .unwrap()
        .pending_control_requests
        .is_empty());

    // The turn goes on, and the review window of the answered request is closed.
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig.host.closed_diffs.lock().unwrap().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the diff window was never closed"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(*rig.host.closed_diffs.lock().unwrap(), ["toolu_1"]);
}

#[tokio::test]
async fn a_denial_is_the_users_decision_and_carries_the_declined_marker() {
    let rig = Rig::new();
    let project = rig.project("deny", &asking_scenario());
    ask(&rig, &project).await;

    rig.request(
        "w1",
        MessageType::TOOL_RESPONSE,
        answer(json!({ "approved": false, "reason": "use echo instead",
            // Rules never ride along with a refusal.
            "updatedPermissions": [{ "type": "addRules", "rules": [{ "toolName": "Bash" }],
                "behavior": "allow", "destination": "session" }] })),
    )
    .await;

    let log = project.wait_for_stdin(2).await;
    let expected = format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"perm-1","response":{{"behavior":"deny","message":"{USER_DECLINED_PREFIX} Asked Claude instead: use echo instead"}}}}}}"#
    );
    assert_eq!(log[1], expected);
}

#[tokio::test]
async fn rules_for_the_session_ride_along_with_an_approval_and_never_an_empty_list() {
    let rig = Rig::new();
    let project = rig.project("rules", &asking_scenario());
    ask(&rig, &project).await;

    rig.request(
        "w1",
        MessageType::TOOL_RESPONSE,
        answer(json!({ "updatedInput": {}, "updatedPermissions": [
            { "type": "addRules", "rules": [{ "toolName": "Edit" }], "behavior": "allow", "destination": "session" }] })),
    )
    .await;
    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{},"updatedPermissions":[{"type":"addRules","rules":[{"toolName":"Edit"}],"behavior":"allow","destination":"session"}]}}}"#
    );

    // An empty list says nothing, and a plain approval has no input: `updatedInput` is `{}`.
    let rig = Rig::new();
    let project = rig.project("rules-empty", &asking_scenario());
    ask(&rig, &project).await;
    rig.request(
        "w1",
        MessageType::TOOL_RESPONSE,
        answer(json!({ "updatedPermissions": [] })),
    )
    .await;
    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{}}}}"#
    );
}

#[tokio::test]
async fn a_reloaded_window_gets_the_open_permission_prompt_back_and_can_answer_it() {
    let rig = Rig::new();
    let project = rig.project("reload", &asking_scenario());
    ask(&rig, &project).await;
    let asked = rig
        .recorder
        .payloads("w1", MessageType::CLI_EVENT)
        .pop()
        .unwrap();

    // The page reloads: the window goes away and a new one asks for the session.
    rig.close_window("w1");
    let loaded = rig
        .request(
            "w2",
            MessageType::LOAD_SESSION,
            json!({ "workingDir": project.path(), "sessionId": SESSION }),
        )
        .await;
    assert_eq!(loaded.kind(), "ACK");
    let session_loaded = rig.recorder.payloads("w2", MessageType::SESSION_LOADED);
    assert_eq!(session_loaded.len(), 1);
    assert_eq!(session_loaded[0]["pendingControlRequests"], json!([asked]));

    let reply = rig
        .request(
            "w2",
            MessageType::TOOL_RESPONSE,
            answer(json!({ "updatedInput": { "command": "echo hi" } })),
        )
        .await;
    assert_eq!(reply.payload()["status"], "resolved");
    project.wait_for_stdin(2).await;
    // The CLI never noticed the window change.
    assert_eq!(project.records().len(), 1);
    rig.recorder.wait_for_cli_event("w2", "result").await;
}

#[tokio::test]
async fn an_answer_for_another_conversation_or_a_stale_request_is_refused_and_nothing_is_sent() {
    let rig = Rig::new();
    let project = rig.project("refuse", &asking_scenario());
    ask(&rig, &project).await;

    let other = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            answer(json!({ "sessionId": "another-session" })),
        )
        .await;
    assert_eq!(other.payload()["status"], "error");
    assert_eq!(
        other.payload()["error"],
        "The conversation changed. Return to the conversation that requested permission."
    );

    let stale = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            answer(json!({ "controlRequestId": "stale" })),
        )
        .await;
    assert_eq!(stale.payload()["status"], "error");
    assert_eq!(
        stale.payload()["error"],
        "This permission request is no longer pending in this conversation."
    );

    let wrong_tool = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            answer(json!({ "toolUseId": "toolu_other" })),
        )
        .await;
    assert_eq!(wrong_tool.payload()["status"], "error");

    // No window at all: nothing to answer for.
    let nobody = rig
        .request("w3", MessageType::TOOL_RESPONSE, answer(json!({})))
        .await;
    assert_eq!(nobody.payload()["status"], "error");

    assert_eq!(
        project.stdin_log().len(),
        1,
        "only the prompt reached the CLI"
    );
    assert!(rig.host.closed_diffs.lock().unwrap().is_empty());
    assert_eq!(
        rig.services
            .sessions
            .get_session(SESSION)
            .unwrap()
            .pending_control_requests
            .len(),
        1
    );
}

#[tokio::test]
async fn a_tool_result_without_a_control_request_goes_in_a_user_message() {
    let rig = Rig::new();
    let project = rig.project(
        "legacy",
        &[
            init(),
            expect_user(),
            expect_user(),
            result("done"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &project, SESSION, "go", json!({}))
        .await;
    project.wait_for_stdin(1).await;

    let reply = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            json!({ "toolUseId": "t1", "approved": true, "result": "done" }),
        )
        .await;
    assert_eq!(reply.payload()["status"], "resolved");
    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"done","is_error":false}]}}"#
    );
}

#[tokio::test]
async fn a_stop_interrupts_the_turn_over_stdin_and_the_turn_still_ends_with_its_result() {
    let rig = Rig::new();
    let project = rig.project(
        "interrupt",
        &[
            init(),
            expect_user(),
            assistant("partial"),
            json!({ "expect": { "type": "control_request", "request": { "subtype": "interrupt" } } }),
            json!({ "emit": { "type": "control_response", "response": {
                "subtype": "success", "request_id": "$stdin.request_id" } } }),
            result("interrupted"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &project, SESSION, "long task", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "assistant").await;

    let stopped = rig
        .request(
            "w1",
            MessageType::STOP_SESSION,
            json!({ "sessionId": SESSION }),
        )
        .await;
    assert_eq!(stopped.kind(), "ACK");
    assert_eq!(stopped.payload().as_object().unwrap().len(), 1);

    let log = project.wait_for_stdin(2).await;
    let interrupt: Value = serde_json::from_str(&log[1]).unwrap();
    assert_eq!(interrupt["type"], "control_request");
    assert_eq!(interrupt["request"], json!({ "subtype": "interrupt" }));
    let request_id = interrupt["request_id"].as_str().unwrap().to_owned();
    assert_eq!(
        log[1],
        format!(
            r#"{{"type":"control_request","request_id":"{request_id}","request":{{"subtype":"interrupt"}}}}"#
        )
    );

    // The CLI's answer reaches the window as it is, and its result ends the turn.
    let answered = rig
        .recorder
        .wait_for_cli_event("w1", "control_response")
        .await;
    assert_eq!(answered["response"]["request_id"], request_id.as_str());
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    // The stop marked the running task as stopping before it ended.
    let stopping = rig
        .recorder
        .entries()
        .into_iter()
        .filter(|e| e.kind() == "TASK_QUEUE_CHANGED")
        .any(|e| e.payload()["changedTask"]["state"] == "stopping");
    assert!(stopping);
    assert_eq!(
        project.records().len(),
        1,
        "a stop does not restart the CLI"
    );
}

#[tokio::test]
async fn the_model_and_the_permission_mode_are_switched_on_the_live_cli() {
    let rig = Rig::new();
    let project = rig.project(
        "switch",
        &[
            init(),
            expect_user(),
            result("ok"),
            json!({ "expect": { "type": "control_request", "request": { "subtype": "set_model" } } }),
            json!({ "emit": { "type": "control_response", "response": {
                "subtype": "success", "request_id": "$stdin.request_id" } } }),
            json!({ "expect": { "type": "control_request", "request": { "subtype": "set_permission_mode" } } }),
            json!({ "emit": { "type": "system", "subtype": "status", "session_id": "$session",
                "permissionMode": "plan" } }),
            sleeping(),
        ],
    );
    rig.send_message(
        "w1",
        &project,
        SESSION,
        "hi",
        json!({ "inputMode": "ask_before_edit" }),
    )
    .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;

    // set_model
    let model = rig
        .request("w1", MessageType::SET_MODEL, json!({ "model": "opus" }))
        .await;
    assert_eq!(
        model.payload(),
        json!({ "requestId": model.envelope.request_id, "status": "ok" })
    );
    let log = project.wait_for_stdin(2).await;
    let line: Value = serde_json::from_str(&log[1]).unwrap();
    assert_eq!(line["type"], "control_request");
    assert!(line["request_id"]
        .as_str()
        .unwrap()
        .starts_with("set_model_"));
    assert_eq!(
        line["request"],
        json!({ "subtype": "set_model", "model": "opus" })
    );

    // set_permission_mode: the CLI takes it and announces it; the recorded mode follows.
    let mode = rig
        .request(
            "w1",
            MessageType::SET_PERMISSION_MODE,
            json!({ "inputMode": "plan" }),
        )
        .await;
    assert_eq!(mode.payload()["status"], "ok");
    assert_eq!(mode.payload()["applied"], true);
    let log = project.wait_for_stdin(3).await;
    let line: Value = serde_json::from_str(&log[2]).unwrap();
    assert!(line["request_id"]
        .as_str()
        .unwrap()
        .starts_with("set_permission_mode_"));
    assert_eq!(
        line["request"],
        json!({ "subtype": "set_permission_mode", "mode": "plan" })
    );
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig.services.sessions.get_input_mode(SESSION).as_deref() != Some("plan") {
        assert!(
            std::time::Instant::now() < deadline,
            "the announced mode was never adopted"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(project.records().len(), 1, "nothing was restarted");
}

#[tokio::test]
async fn a_mode_without_a_live_cli_is_ok_but_not_applied_and_a_bad_mode_is_an_error() {
    let rig = Rig::new();
    let project = rig.project("no-cli", &[]);
    // A window on a chat that has not started its CLI.
    rig.request(
        "w1",
        MessageType::LOAD_SESSION,
        json!({ "workingDir": project.path(), "sessionId": "sess-idle" }),
    )
    .await;
    let mode = rig
        .request(
            "w1",
            MessageType::SET_PERMISSION_MODE,
            json!({ "inputMode": "plan" }),
        )
        .await;
    assert_eq!(mode.payload()["status"], "ok");
    assert_eq!(mode.payload()["applied"], false);
    let model = rig
        .request("w1", MessageType::SET_MODEL, json!({ "model": "opus" }))
        .await;
    assert_eq!(model.payload()["status"], "error");
    assert_eq!(model.payload()["error"], "No writable process for session");
    for bad in ["yolo", "toString", "__proto__"] {
        let answer = rig
            .request(
                "w1",
                MessageType::SET_PERMISSION_MODE,
                json!({ "inputMode": bad }),
            )
            .await;
        assert_eq!(answer.payload()["status"], "error", "{bad}");
        assert_eq!(
            answer.payload()["error"],
            format!("Unknown inputMode \"{bad}\"")
        );
    }
}

#[tokio::test]
async fn a_control_request_as_the_first_action_of_a_chat_starts_the_cli_and_reaches_it() {
    let rig = Rig::new();
    let project = rig.project(
        "command",
        &[
            init(),
            json!({ "expect": { "type": "control_request", "request": { "subtype": "reload_plugins" } } }),
            json!({ "emit": { "type": "control_response", "response": {
                "subtype": "success", "request_id": "$stdin.request_id", "response": { "ok": true } } } }),
            sleeping(),
        ],
    );
    let answer = rig
        .request(
            "w1",
            MessageType::SEND_CONTROL_REQUEST,
            json!({
                "requestId": "ai-bridge-cmd-reload_plugins-1",
                "request": { "subtype": "reload_plugins" },
                "sessionId": "sess-command",
                "workingDir": project.path()
            }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    assert_eq!(answer.payload()["sent"], true);
    let log = project.wait_for_stdin(1).await;
    assert_eq!(
        log[0],
        r#"{"type":"control_request","request_id":"ai-bridge-cmd-reload_plugins-1","request":{"subtype":"reload_plugins"}}"#
    );
    // The CLI's answer is an ordinary event, matched by the window on its request id.
    let reply = rig
        .recorder
        .wait_for_cli_event("w1", "control_response")
        .await;
    assert_eq!(
        reply["response"]["request_id"],
        "ai-bridge-cmd-reload_plugins-1"
    );
    assert_eq!(reply["response"]["response"], json!({ "ok": true }));
}

#[tokio::test]
async fn a_control_request_that_cannot_be_sent_says_so_for_the_text_fallback() {
    let rig = Rig::new();
    // Incomplete payload.
    let a = rig
        .request(
            "w1",
            MessageType::SEND_CONTROL_REQUEST,
            json!({ "requestId": "x" }),
        )
        .await;
    assert_eq!(a.payload()["sent"], false);
    // No session and no working directory to start one in.
    let b = rig
        .request(
            "w1",
            MessageType::SEND_CONTROL_REQUEST,
            json!({ "requestId": "x", "request": { "subtype": "reload_plugins" } }),
        )
        .await;
    assert_eq!(b.payload()["sent"], false);
    // A session whose CLI cannot be started: the failure is reported to the session, the ACK is
    // sent:false.
    let broken = rig.project_without_cli("broken");
    let c = rig
        .request(
            "w2",
            MessageType::SEND_CONTROL_REQUEST,
            json!({ "requestId": "x", "request": { "subtype": "reload_plugins" },
                "sessionId": "sess-broken", "workingDir": broken.path() }),
        )
        .await;
    assert_eq!(c.payload()["sent"], false);
    assert_eq!(rig.recorder.count("w2", MessageType::SERVICE_ERROR), 1);
}
