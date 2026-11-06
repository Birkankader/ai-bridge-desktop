//! `RESTART_BACKEND`: the handler of `restartBackend.ts` answers first, and what Node's exit and
//! relaunch did - every CLI ended, every timer and queued turn forgotten - happens inside the app,
//! which stays. The CLIs are `src/bin/fake-claude.rs`.

mod chat_support;

use ai_bridge_core::time::{iso_from_millis, now_millis};
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::json;
use std::time::Duration;

fn session_cli(rig: &Rig, name: &str) -> Project {
    // A start with --session-id and a start with --resume play the same turn.
    rig.project(
        name,
        &[
            init(),
            expect_user(),
            assistant("hello"),
            result("hello"),
            sleeping(),
        ],
    )
}

/// RESTART_BACKEND is answered before anything is torn down.
#[tokio::test]
async fn answers_first_then_ends_every_cli_and_forgets_what_was_waiting() {
    let rig = Rig::new();
    let idle = session_cli(&rig, "idle");
    // A turn that never ends: the CLI is waiting for input it will not get.
    let busy = rig.project("busy", &[init(), expect_user(), sleeping()]);

    // One session finished its turn; the other is in the middle of one, and has a message behind
    // it in the queue.
    rig.send_message("w1", &idle, "sess-idle", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    rig.send_message("w1", &busy, "sess-busy", "first", json!({}))
        .await;
    rig.send_message("w1", &busy, "sess-busy", "second", json!({}))
        .await;
    busy.wait_for_stdin(1).await;
    let (idle_pid, busy_pid) = (idle.pid(0), busy.pid(0));
    assert!(is_alive(idle_pid) && is_alive(busy_pid));
    assert!(
        rig.services
            .sessions
            .get_session("sess-busy")
            .unwrap()
            .streaming
    );

    // A "send later" timer that has not fired yet.
    let due = iso_from_millis(now_millis() + 900);
    let scheduled = rig
        .request(
            "w1",
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-idle", "sendAt": due, "message": "later", "kind": "USER_SCHEDULED" }),
        )
        .await;
    assert_eq!(scheduled.kind(), "ACK");

    let answer = rig
        .request("w1", MessageType::RESTART_BACKEND, json!({}))
        .await;
    assert_eq!(answer.kind(), "ACK");
    assert!(
        is_alive(idle_pid) && is_alive(busy_pid),
        "the answer comes before anything is ended"
    );

    // A moment later every CLI is gone and the queue is empty.
    wait_until_gone_async(idle_pid).await;
    wait_until_gone_async(busy_pid).await;
    rig.wait_for_idle_queue().await;
    assert!(rig.services.sessions.get_process("sess-idle").is_none());
    assert!(rig.services.sessions.get_process("sess-busy").is_none());
    // The window is told the stream that was running is over.
    assert!(rig.recorder.count("w1", MessageType::STREAM_END) >= 1);
    assert!(
        !rig.services
            .sessions
            .get_session("sess-busy")
            .unwrap()
            .streaming
    );
    // A restart is not a failure of the turn: no error banner.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);

    // The timer is gone, though its reservation is still in the file ...
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let is_later =
        |e: &Entry| e.kind() == "USER_MESSAGE_BROADCAST" && e.payload()["content"] == "later";
    assert!(!rig.recorder.entries().iter().any(is_later));
    assert_eq!(rig.services.scheduled.armed_count(), 0);

    // ... and the core still works: the next message starts a new CLI that resumes the session,
    // and with it the reservation is armed again (it is due now).
    rig.send_message("w1", &idle, "sess-idle", "again", json!({}))
        .await;
    rig.wait_for_starts(&idle, 2).await;
    let argv = idle.argv(1);
    let resumed = argv.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(argv[resumed + 1], "sess-idle");
    let sent = rig
        .recorder
        .wait_for("the reservation, armed again and sent", is_later)
        .await
        .payload();
    assert_eq!(sent["sessionId"], "sess-idle");
}

#[tokio::test]
async fn a_restart_during_a_retry_backoff_cancels_the_retry_and_releases_the_turn() {
    let rig = Rig::new();
    let project = rig.project(
        "backoff",
        &[
            init(),
            expect_user(),
            json!({ "emit": { "type": "assistant", "session_id": "$session", "is_api_error_message": true,
                "message": { "role": "assistant", "content": [{ "type": "text",
                    "text": "API Error:500 internal server error" }] } } }),
            json!({ "emit": { "type": "result", "subtype": "error_during_execution",
                "is_error": true, "session_id": "$session" } }),
            expect_user(),
            assistant("never asked"),
            result("never asked"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &project, "sess-backoff", "work", json!({}))
        .await;
    rig.recorder
        .wait_for("the retry to be waiting", |e| {
            e.kind() == "API_RECOVERY_STATUS" && e.payload()["phase"] == "waiting"
        })
        .await;

    rig.services.restart_core().await;

    rig.wait_for_idle_queue().await;
    let last = rig
        .recorder
        .payloads("w1", MessageType::API_RECOVERY_STATUS)
        .pop()
        .unwrap();
    assert_eq!(last["phase"], "idle");
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(60)).await;
    for _ in 0..32 {
        tokio::task::yield_now().await;
    }
    tokio::time::resume();
    assert_eq!(project.stdin_log().len(), 1, "no retry was sent");
}

#[tokio::test]
async fn restarting_a_core_with_nothing_running_is_harmless() {
    let rig = Rig::new();
    rig.services.restart_core().await;
    let answer = rig
        .request("w1", MessageType::RESTART_BACKEND, json!({}))
        .await;
    assert_eq!(answer.kind(), "ACK");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
}
