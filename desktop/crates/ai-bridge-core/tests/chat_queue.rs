//! How the queue and the CLI's lifecycle meet: the end of a turn admits the next one, a CLI that
//! ends takes its turn with it, a write that stalls fails the turn, and a message typed during a
//! turn is steered into it.
//!
//! Ports `claude-process.task-lifecycle.test.ts`, `claude-process.three-turns.test.ts` and
//! `sendMessage.admission.test.ts` (the parts that are about the CLI and the window, against the
//! fake CLI).

mod chat_support;

use ai_bridge_core::chat::ChatConfig;
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::time::Duration;

const SESSION: &str = "sess-queue";

fn has_pair(argv: &[String], flag: &str, value: &str) -> bool {
    argv.iter()
        .position(|a| a == flag)
        .is_some_and(|i| argv.get(i + 1).map(String::as_str) == Some(value))
}

/// A CLI that ends its turn with a result that has no newline, and exits (the final fragment the
/// pipe closes on).
fn result_then_exit() -> Vec<Value> {
    vec![
        init(),
        expect_user(),
        json!({ "emit": { "type": "result", "subtype": "success", "is_error": false,
            "session_id": "$session", "result": "Bitti 🧭" }, "newline": false }),
        json!({ "exit": 0 }),
    ]
}

async fn wait_for_results(rig: &Rig, count: usize) {
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig
        .recorder
        .cli_events("w1")
        .iter()
        .filter(|e| e.contains(r#""type":"result""#))
        .count()
        < count
    {
        assert!(
            std::time::Instant::now() < deadline,
            "fewer than {count} results arrived"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_final_result_without_a_newline_is_delivered_before_the_close_and_ends_the_turn() {
    let rig = Rig::new();
    let project = rig.project("fragment", &result_then_exit());
    rig.send_message("w1", &project, SESSION, "last", json!({}))
        .await;

    let result = rig.recorder.wait_for_cli_event("w1", "result").await;
    assert_eq!(result["result"], "Bitti 🧭");
    rig.recorder
        .wait_for_count("w1", MessageType::STREAM_END, 1)
        .await;
    rig.wait_for_idle_queue().await;
    // A clean exit after a result is no failure.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    // The result is the last CLI event, and the end of the stream follows it.
    let kinds = rig.recorder.kinds("w1");
    let result_at = kinds.iter().rposition(|k| k == "CLI_EVENT").unwrap();
    let end_at = kinds.iter().position(|k| k == "STREAM_END").unwrap();
    assert!(result_at < end_at);
}

#[tokio::test]
async fn a_cli_that_exits_between_turns_is_replaced_and_the_session_resumed() {
    let rig = Rig::new();
    let project = rig.project("replaced", &result_then_exit());
    rig.send_message("w1", &project, SESSION, "one", json!({}))
        .await;
    wait_for_results(&rig, 1).await;
    rig.recorder
        .wait_for_count("w1", MessageType::STREAM_END, 1)
        .await;
    rig.wait_for_idle_queue().await;
    assert!(rig.services.sessions.get_process(SESSION).is_none());

    rig.send_message("w1", &project, SESSION, "two", json!({}))
        .await;
    wait_for_results(&rig, 2).await;
    assert_eq!(rig.services.chat.processes_started(), 2);
    rig.wait_for_starts(&project, 2).await;
    assert!(has_pair(&project.argv(1), "--resume", SESSION));
    assert_eq!(project.stdin_log().len(), 2);
}

#[tokio::test]
async fn the_next_turn_starts_only_after_the_previous_result_and_its_context_were_pushed() {
    let rig = Rig::new();
    let mut steps = vec![init()];
    steps.extend(turn("one"));
    steps.extend(turn("two"));
    steps.push(sleeping());
    let project = rig.project("ordered", &steps);
    rig.send_message(
        "w1",
        &project,
        SESSION,
        "one",
        json!({ "userMessageId": "um-1" }),
    )
    .await;
    rig.send_message(
        "w1",
        &project,
        SESSION,
        "two",
        json!({ "userMessageId": "um-2" }),
    )
    .await;
    wait_for_results(&rig, 2).await;
    rig.wait_for_idle_queue().await;

    let seen = rig.recorder.seen_by("w1");
    let first_result = seen
        .iter()
        .position(|e| e.kind() == "CLI_EVENT" && e.payload()["type"] == "result")
        .unwrap();
    let budget_after = seen
        .iter()
        .enumerate()
        .position(|(at, e)| at > first_result && e.kind() == "CONTEXT_BUDGET")
        .expect("the result's context was pushed");
    let second_sent = seen
        .iter()
        .position(|e| {
            e.kind() == "USER_MESSAGE_BROADCAST"
                && e.payload()["userMessageId"] == "um-2"
                && e.payload()["deliveryState"] == "sent"
        })
        .unwrap();
    assert!(first_result < budget_after && budget_after < second_sent);
}

#[tokio::test]
async fn a_prompt_the_cli_does_not_read_fails_after_a_bounded_wait_and_is_never_delivered_late() {
    let rig = Rig::with_config(ChatConfig {
        send_timeout: Duration::from_millis(500),
        ..ChatConfig::default()
    });
    // This CLI starts and never reads stdin.
    let project = rig.project("stalled", &[init(), sleeping()]);
    let huge = "x".repeat(8 * 1024 * 1024);
    rig.send_message("w1", &project, SESSION, &huge, json!({}))
        .await;

    let error = rig
        .recorder
        .wait_for("the stalled write's error", |e| {
            e.kind() == "SERVICE_ERROR" && e.payload().get("error").is_some()
        })
        .await
        .payload();
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("did not accept the message within 30 seconds"),
        "{error}"
    );
    rig.recorder
        .wait_for_count("w1", MessageType::STREAM_END, 1)
        .await;
    rig.wait_for_idle_queue().await;
    // The pipe was closed: what was buffered cannot arrive after the turn failed.
    let process = rig.services.chat.session_process(SESSION).unwrap();
    assert!(!process.writable());
    assert!(
        !rig.services
            .sessions
            .get_session(SESSION)
            .unwrap()
            .streaming
    );
}

#[tokio::test]
async fn a_failed_start_gives_its_slot_to_the_next_message() {
    let rig = Rig::new();
    rig.services.tasks.set_concurrency(1).await.unwrap();
    // The CLI path is the rig's (a project cannot name one), so the start that fails comes
    // first; the CLI is then repaired, and the message after it must still get the slot.
    let working = rig.project(
        "working",
        &[init(), expect_user(), result("ok"), sleeping()],
    );
    let broken = rig.project_without_cli("broken");
    rig.send_message("w1", &broken, "sess-broken", "one", json!({}))
        .await;
    rig.recorder
        .wait_for_count("w1", MessageType::SERVICE_ERROR, 1)
        .await;
    rig.wait_for_idle_queue().await;
    rig.set_cli_path(FAKE_CLAUDE);
    rig.send_message("w1", &working, "sess-working", "two", json!({}))
        .await;

    let result = rig.recorder.wait_for_cli_event("w1", "result").await;
    assert_eq!(result["result"], "ok");
    rig.wait_for_idle_queue().await;
    let errors = rig.recorder.payloads("w1", MessageType::SERVICE_ERROR);
    assert!(errors
        .iter()
        .all(|e| e["error"].as_str().unwrap().contains("ENOENT")));
}

#[tokio::test]
async fn a_message_cancelled_while_queued_never_starts_a_cli() {
    let rig = Rig::new();
    rig.services.tasks.set_concurrency(1).await.unwrap();
    let busy = rig.project("busy", &[init(), expect_user(), sleeping()]);
    let waiting = rig.project(
        "waiting",
        &[init(), expect_user(), result("never"), sleeping()],
    );
    rig.send_message("w1", &busy, "sess-busy", "first", json!({}))
        .await;
    busy.wait_for_stdin(1).await;
    let queued = rig
        .send_message("w1", &waiting, "sess-waiting", "second", json!({}))
        .await;
    let task_id = queued.payload()["taskId"].as_str().unwrap().to_owned();

    let cancelled = rig
        .request(
            "w1",
            MessageType::CANCEL_QUEUED_TASK,
            json!({ "taskId": task_id }),
        )
        .await;
    assert_eq!(cancelled.kind(), "ACK");
    // The busy session ends; the cancelled message does not take its slot.
    rig.services.chat.kill_session_process("sess-busy");
    rig.wait_for_idle_queue().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(waiting.records().is_empty());
    let states: Vec<String> = rig
        .recorder
        .entries()
        .into_iter()
        .filter(|e| e.kind() == "TASK_QUEUE_CHANGED")
        .filter_map(|e| {
            let task = e.payload()["changedTask"].clone();
            (task["id"] == task_id.as_str()).then(|| task["state"].as_str().unwrap().to_owned())
        })
        .collect();
    assert!(states.contains(&"cancelled".to_owned()), "{states:?}");
}

// --- steering ----------------------------------------------------------------------------------

fn replay_of_the_steer() -> Value {
    json!({ "emit": { "type": "user", "isReplay": true, "uuid": "$stdin.uuid", "session_id": "$session",
        "message": { "role": "user", "content": "make it blue" } } })
}

/// Start a turn, queue a second message behind it and return the second's task id.
async fn queue_a_steer(rig: &Rig, project: &Project) -> String {
    rig.send_message(
        "w1",
        project,
        SESSION,
        "original",
        json!({ "userMessageId": "um-1" }),
    )
    .await;
    project.wait_for_stdin(1).await;
    let queued = rig
        .send_message(
            "w1",
            project,
            SESSION,
            "make it blue",
            json!({ "userMessageId": "um-2" }),
        )
        .await;
    assert_eq!(queued.payload()["queued"], true);
    queued.payload()["taskId"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_steered_message_interrupts_the_response_first_and_is_accepted_when_the_cli_replays_it() {
    let rig = Rig::new();
    let project = rig.project(
        "steer",
        &[
            init(),
            expect_user(),
            json!({ "expect": { "type": "control_request", "request": { "subtype": "interrupt" } } }),
            json!({ "expect": { "type": "user" } }),
            replay_of_the_steer(),
            result("done"),
            sleeping(),
        ],
    );
    let task_id = queue_a_steer(&rig, &project).await;

    let steered = rig
        .request(
            "w1",
            MessageType::STEER_QUEUED_TASK,
            json!({ "taskId": task_id }),
        )
        .await;
    assert_eq!(steered.kind(), "ACK");

    // No tool is running, so the response is interrupted first, in the same write; the message
    // carries the task id as its uuid.
    let log = project.wait_for_stdin(3).await;
    assert_eq!(
        log[1],
        format!(
            r#"{{"type":"control_request","request_id":"steer-{task_id}","request":{{"subtype":"interrupt"}}}}"#
        )
    );
    assert_eq!(
        log[2],
        format!(
            r#"{{"type":"user","uuid":"{task_id}","message":{{"role":"user","content":"make it blue"}}}}"#
        )
    );

    // The CLI replays the message at a safe boundary: only then is it shown as sent, steering.
    let accepted = rig
        .recorder
        .wait_for("the steered echo", |e| {
            e.kind() == "USER_MESSAGE_BROADCAST" && e.payload()["steering"] == true
        })
        .await
        .payload();
    assert_eq!(accepted["userMessageId"], "um-2");
    assert_eq!(accepted["deliveryState"], "sent");
    assert_eq!(accepted["content"], "make it blue");
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    assert_eq!(
        project.records().len(),
        1,
        "steering does not restart the CLI"
    );
}

#[tokio::test]
async fn while_a_tool_runs_a_steered_message_waits_for_it_without_an_interrupt() {
    let rig = Rig::new();
    let project = rig.project(
        "steer-tool",
        &[
            init(),
            expect_user(),
            json!({ "emit": { "type": "assistant", "session_id": "$session", "message": { "role": "assistant",
                "content": [{ "type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {} }] } } }),
            json!({ "expect": { "type": "user" } }),
            replay_of_the_steer(),
            result("done"),
            sleeping(),
        ],
    );
    let task_id = queue_a_steer(&rig, &project).await;
    rig.recorder.wait_for_cli_event("w1", "assistant").await;
    assert!(rig.services.chat.has_open_tool_use(SESSION));

    rig.request(
        "w1",
        MessageType::STEER_QUEUED_TASK,
        json!({ "taskId": task_id }),
    )
    .await;
    let log = project.wait_for_stdin(2).await;
    let steer: Value = serde_json::from_str(&log[1]).unwrap();
    assert_eq!(steer["type"], "user", "no interrupt in front of it");
    assert_eq!(steer["uuid"], task_id.as_str());
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    assert_eq!(project.stdin_log().len(), 2);
    // The turn's result closed the tool.
    assert!(!rig.services.chat.has_open_tool_use(SESSION));
}

#[tokio::test]
async fn an_explicit_stop_ends_the_process_when_a_steered_message_was_not_consumed() {
    let rig = Rig::new();
    let project = rig.project(
        "steer-stop",
        &[
            init(),
            expect_user(),
            json!({ "expect": { "type": "control_request" } }),
            json!({ "expect": { "type": "user" } }),
            sleeping(),
        ],
    );
    let task_id = queue_a_steer(&rig, &project).await;
    rig.request(
        "w1",
        MessageType::STEER_QUEUED_TASK,
        json!({ "taskId": task_id }),
    )
    .await;
    project.wait_for_stdin(3).await;
    let pid = project.pid(0);

    // An interrupt cannot withdraw what the CLI already buffered, so a Stop ends the tree.
    let stopped = rig
        .request(
            "w1",
            MessageType::STOP_SESSION,
            json!({ "sessionId": SESSION }),
        )
        .await;
    assert_eq!(stopped.kind(), "ACK");
    wait_until_gone_async(pid).await;
    rig.wait_for_idle_queue().await;
    assert_eq!(
        project.stdin_log().len(),
        3,
        "no interrupt line was written"
    );
}

// --- idle processes ----------------------------------------------------------------------------

#[tokio::test]
async fn an_idle_cli_over_the_warm_budget_is_retired_quietly_and_the_session_resumes() {
    let rig = Rig::with_config(ChatConfig {
        idle_warm_count: 1,
        idle_after: Duration::from_millis(300),
        ..ChatConfig::default()
    });
    let older = rig.project(
        "older",
        &[
            init(),
            expect_user(),
            result("ok"),
            expect_user(),
            result("again"),
            sleeping(),
        ],
    );
    let newer = rig.project("newer", &[init(), expect_user(), result("ok"), sleeping()]);
    rig.send_message("w1", &older, "sess-older", "hi", json!({}))
        .await;
    wait_for_results(&rig, 1).await;
    rig.wait_for_idle_queue().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.send_message("w1", &newer, "sess-newer", "hi", json!({}))
        .await;
    wait_for_results(&rig, 2).await;
    rig.wait_for_idle_queue().await;
    let (older_pid, newer_pid) = (older.pid(0), newer.pid(0));

    // Two idle CLIs, one warm slot: the one that went idle first is let go.
    wait_until_gone_async(older_pid).await;
    assert!(is_alive(newer_pid), "the most recent idle CLI stays warm");
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig.services.sessions.get_process("sess-older").is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "the retired CLI stayed in its slot"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Retiring is ours: no error and no end of stream for a chat that did nothing wrong.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);

    // The next message resumes it in a new CLI.
    rig.send_message("w1", &older, "sess-older", "back", json!({}))
        .await;
    rig.wait_for_starts(&older, 2).await;
    assert!(has_pair(&older.argv(1), "--resume", "sess-older"));
    wait_for_results(&rig, 3).await;
}
