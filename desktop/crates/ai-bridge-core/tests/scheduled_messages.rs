//! Scheduled messages end to end: the handlers of `scheduleMessage.ts` through the router, the
//! timers, the file they keep in `~/.ai-bridge`, and the re-arming when a session's CLI starts.
//! The timer arithmetic itself is tested on a paused clock in `scheduled::tests`.

mod chat_support;

use ai_bridge_core::sessions::SessionLocations;
use ai_bridge_core::time::{iso_from_millis, now_millis};
use ai_bridge_core::{Envelope, MessageType};
use chat_support::*;
use serde_json::{json, Value};
use std::path::PathBuf;

fn store_path(rig: &Rig) -> PathBuf {
    rig.paths.data_dir().join("scheduled-messages.json")
}

fn stored(rig: &Rig) -> Value {
    serde_json::from_str(&std::fs::read_to_string(store_path(rig)).unwrap()).unwrap()
}

/// A window that is on a session, as the chat of that session is.
fn watch(rig: &Rig, window: &str, session: &str) {
    rig.connect(window);
    rig.services.sessions.subscribe(window, session, None);
}

/// The date `ms` from now.
fn in_ms(ms: i64) -> String {
    iso_from_millis(now_millis() + ms)
}

async fn schedule(
    rig: &Rig,
    window: &str,
    session: &str,
    send_at: &str,
    kind: Option<&str>,
) -> Value {
    let mut payload = json!({ "sessionId": session, "sendAt": send_at, "message": "continue" });
    if let Some(kind) = kind {
        payload["kind"] = kind.into();
    }
    let answer = rig
        .request(window, MessageType::SCHEDULE_MESSAGE, payload)
        .await;
    assert_eq!(answer.kind(), "ACK", "{:?}", answer.payload());
    answer.payload()["scheduledMessage"].clone()
}

/// `SCHEDULED_MESSAGE_DELIVERED` has no reply: the window sends it and goes on.
async fn answer_delivery(rig: &Rig, window: &str, payload: Value) {
    let message = json!({ "type": "SCHEDULED_MESSAGE_DELIVERED", "payload": payload });
    rig.router
        .handle(window, Envelope::from_value(message).unwrap())
        .await;
}

async fn wait_for_delivery(rig: &Rig, window: &str) -> Value {
    let window = window.to_owned();
    rig.recorder
        .wait_for("a scheduled delivery", move |e| {
            e.kind() == "DELIVER_SCHEDULED_MESSAGE" && e.window.as_deref() == Some(window.as_str())
        })
        .await
        .payload()
}

fn deliveries(rig: &Rig, window: &str) -> usize {
    rig.recorder
        .payloads(window, MessageType::DELIVER_SCHEDULED_MESSAGE)
        .len()
}

#[tokio::test]
async fn scheduling_persists_a_reservation_answers_with_it_and_tells_the_session() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");

    let reservation = schedule(
        &rig,
        "w1",
        "sess-a",
        "2099-01-01T00:00:00.000Z",
        Some("USER_SCHEDULED"),
    )
    .await;

    // The reservation, with the window that made it.
    assert_eq!(reservation["sessionId"], "sess-a");
    assert_eq!(reservation["sendAt"], "2099-01-01T00:00:00.000Z");
    assert_eq!(reservation["message"], "continue");
    assert_eq!(reservation["kind"], "USER_SCHEDULED");
    assert_eq!(reservation["panelId"], "w1");
    assert_eq!(reservation["id"].as_str().unwrap().len(), 36);
    assert!(reservation["createdAt"].as_str().unwrap().ends_with('Z'));
    // In the plugin's file, which the plugin would read as it is.
    assert_eq!(stored(&rig), json!({ "sess-a": [reservation.clone()] }));
    // Every window on the session is told the list.
    assert_eq!(
        rig.recorder
            .payloads("w1", MessageType::SCHEDULED_MESSAGE_UPDATED),
        [json!({ "sessionId": "sess-a", "schedules": [reservation.clone()] })]
    );

    let listed = rig
        .request(
            "w1",
            MessageType::GET_SCHEDULED_MESSAGES,
            json!({ "sessionId": "sess-a" }),
        )
        .await;
    assert_eq!(listed.payload()["schedules"], json!([reservation]));
    let none = rig
        .request(
            "w1",
            MessageType::GET_SCHEDULED_MESSAGES,
            json!({ "sessionId": "sess-b" }),
        )
        .await;
    assert_eq!(none.payload()["schedules"], json!([]));
}

#[tokio::test]
async fn a_reservation_without_a_kind_is_an_auto_resume() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule(&rig, "w1", "sess-a", "2099-01-01T00:00:00.000Z", None).await;
    assert_eq!(reservation["kind"], "AUTO_RESUME");
}

#[tokio::test]
async fn a_due_reservation_is_delivered_to_the_window_and_kept_until_it_answers() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule(&rig, "w1", "sess-a", &in_ms(250), Some("USER_SCHEDULED")).await;

    let delivery = wait_for_delivery(&rig, "w1").await;
    assert_eq!(
        delivery,
        json!({ "id": reservation["id"], "sessionId": "sess-a", "message": "continue",
            "needsSessionSwitch": false })
    );
    // Kept: a window that dies before it sends would have it delivered again.
    assert_eq!(stored(&rig)["sess-a"].as_array().unwrap().len(), 1);

    answer_delivery(
        &rig,
        "w1",
        json!({ "sessionId": "sess-a", "id": reservation["id"] }),
    )
    .await;

    assert_eq!(stored(&rig), json!({}));
    let updates = rig
        .recorder
        .payloads("w1", MessageType::SCHEDULED_MESSAGE_UPDATED);
    assert_eq!(
        updates.last().unwrap(),
        &json!({ "sessionId": "sess-a", "schedules": [] })
    );
}

#[tokio::test]
async fn a_rejected_admission_keeps_the_reservation_and_an_auto_resume_hears_that_it_failed() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule(&rig, "w1", "sess-a", &in_ms(150), Some("AUTO_RESUME")).await;
    wait_for_delivery(&rig, "w1").await;
    assert_eq!(
        rig.recorder.payloads("w1", MessageType::AUTO_RESUME_STATUS),
        [
            json!({ "sessionId": "sess-a", "scheduleId": reservation["id"],
            "phase": "PROCEEDING", "attempt": 1 })
        ]
    );

    answer_delivery(
        &rig,
        "w1",
        json!({ "sessionId": "sess-a", "id": reservation["id"], "delivered": false }),
    )
    .await;

    assert_eq!(stored(&rig)["sess-a"].as_array().unwrap().len(), 1);
    let statuses = rig.recorder.payloads("w1", MessageType::AUTO_RESUME_STATUS);
    assert_eq!(
        statuses.last().unwrap(),
        &json!({ "sessionId": "sess-a", "scheduleId": reservation["id"], "phase": "FAILED",
            "attempt": 1, "error": "The scheduled message could not be sent.",
            "errorKind": "unknown" })
    );
}

#[tokio::test]
async fn a_rejected_user_scheduled_message_is_not_reported_as_an_auto_resume() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule(&rig, "w1", "sess-a", &in_ms(100), Some("USER_SCHEDULED")).await;
    wait_for_delivery(&rig, "w1").await;

    answer_delivery(
        &rig,
        "w1",
        json!({ "sessionId": "sess-a", "id": reservation["id"], "delivered": false }),
    )
    .await;

    assert_eq!(stored(&rig)["sess-a"].as_array().unwrap().len(), 1);
    assert_eq!(rig.recorder.count("w1", MessageType::AUTO_RESUME_STATUS), 0);
}

#[tokio::test]
async fn only_the_window_a_delivery_went_to_can_answer_it() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    rig.connect("w2");
    let reservation = schedule(&rig, "w1", "sess-a", &in_ms(100), Some("USER_SCHEDULED")).await;
    wait_for_delivery(&rig, "w1").await;

    answer_delivery(
        &rig,
        "w2",
        json!({ "sessionId": "sess-a", "id": reservation["id"] }),
    )
    .await;

    assert_eq!(stored(&rig)["sess-a"].as_array().unwrap().len(), 1);
    assert_eq!(deliveries(&rig, "w2"), 0);
}

#[tokio::test]
async fn an_answer_without_a_session_or_an_id_is_ignored() {
    let rig = Rig::new();
    answer_delivery(&rig, "w1", json!({ "id": "r1" })).await;
    answer_delivery(&rig, "w1", json!({ "sessionId": "sess-a" })).await;
    assert!(rig.recorder.entries().is_empty());
}

#[tokio::test]
async fn reservations_that_outlived_the_app_are_armed_again_when_the_sessions_cli_starts() {
    let rig = Rig::new();
    let project = rig.project(
        "restore",
        &[
            init(),
            expect_user(),
            assistant("hi"),
            result("hi"),
            sleeping(),
        ],
    );
    // What the plugin (or an earlier run of the app) left behind: a reservation that came due while
    // nothing was running.
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    let left = json!({ "id": "left-over", "sessionId": "sess-b", "sendAt": in_ms(-60_000),
        "message": "continue", "kind": "USER_SCHEDULED", "createdAt": in_ms(-120_000) });
    std::fs::write(store_path(&rig), json!({ "sess-b": [left] }).to_string()).unwrap();

    // Nothing runs it by itself.
    rig.connect("w1");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(deliveries(&rig, "w1"), 0);

    // The session's CLI starts: the reservation is armed and, being due, delivered.
    rig.send_message("w1", &project, "sess-b", "hi", json!({}))
        .await;
    let delivery = wait_for_delivery(&rig, "w1").await;
    assert_eq!(
        delivery,
        json!({ "id": "left-over", "sessionId": "sess-b", "message": "continue",
            "needsSessionSwitch": false })
    );
}

#[tokio::test]
async fn updating_a_reservation_edits_the_file_and_moves_its_timer() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule(
        &rig,
        "w1",
        "sess-a",
        &in_ms(600_000),
        Some("USER_SCHEDULED"),
    )
    .await;

    let answer = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": reservation["id"], "message": "edited",
                "sendAt": in_ms(150) }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    assert_eq!(stored(&rig)["sess-a"][0]["message"], "edited");
    // Everything else of the entry stayed.
    assert_eq!(stored(&rig)["sess-a"][0]["id"], reservation["id"]);
    assert_eq!(stored(&rig)["sess-a"][0]["kind"], "USER_SCHEDULED");
    assert_eq!(stored(&rig)["sess-a"][0]["panelId"], "w1");

    let delivery = wait_for_delivery(&rig, "w1").await;
    assert_eq!(delivery["message"], "edited");

    // A reservation that is not there is not an error: the list may have changed under the editor.
    let unknown = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": "nope", "message": "x" }),
        )
        .await;
    assert_eq!(unknown.kind(), "ACK");
}

#[tokio::test]
async fn cancelling_a_reservation_removes_it_and_its_timer() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule(&rig, "w1", "sess-a", &in_ms(250), Some("USER_SCHEDULED")).await;

    let answer = rig
        .request(
            "w1",
            MessageType::CANCEL_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": reservation["id"] }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    assert_eq!(stored(&rig), json!({}));
    assert_eq!(
        rig.recorder
            .payloads("w1", MessageType::SCHEDULED_MESSAGE_UPDATED)
            .last()
            .unwrap(),
        &json!({ "sessionId": "sess-a", "schedules": [] })
    );

    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        deliveries(&rig, "w1"),
        0,
        "a cancelled reservation never fires"
    );
}

#[tokio::test]
async fn a_request_that_is_missing_what_it_needs_is_an_error_naming_it() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let cases = [
        (
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-a", "message": "continue" }),
            "sessionId, sendAt and message are required",
        ),
        (
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-a", "sendAt": "2099-01-01T00:00:00Z", "message": "" }),
            "sessionId, sendAt and message are required",
        ),
        (
            MessageType::CANCEL_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a" }),
            "sessionId and id are required",
        ),
        (
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "message": "edited" }),
            "sessionId and id are required",
        ),
        (
            MessageType::GET_SCHEDULED_MESSAGES,
            json!({}),
            "sessionId is required",
        ),
    ];
    for (kind, payload, error) in cases {
        let answer = rig.request("w1", kind, payload).await;
        assert_eq!(answer.kind(), "ERROR", "{kind}");
        assert_eq!(answer.payload()["error"], error, "{kind}");
    }
    assert!(!store_path(&rig).exists(), "nothing was written");
}

#[tokio::test]
async fn a_store_file_that_cannot_be_read_is_refused_not_overwritten() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    std::fs::write(store_path(&rig), "{not json").unwrap();

    let answer = rig
        .request(
            "w1",
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-a", "sendAt": "2099-01-01T00:00:00Z", "message": "continue" }),
        )
        .await;

    assert_eq!(answer.kind(), "ERROR");
    assert!(answer.payload()["error"]
        .as_str()
        .unwrap()
        .contains("refusing to overwrite"));
    assert_eq!(
        std::fs::read_to_string(store_path(&rig)).unwrap(),
        "{not json"
    );
    // Reading what cannot be read is an empty list, not a failure.
    let listed = rig
        .request(
            "w1",
            MessageType::GET_SCHEDULED_MESSAGES,
            json!({ "sessionId": "sess-a" }),
        )
        .await;
    assert_eq!(listed.payload()["schedules"], json!([]));
}

#[tokio::test]
async fn deleting_a_session_drops_its_reservations_so_none_fires_into_a_conversation_that_is_gone()
{
    let rig = Rig::new();
    watch(&rig, "w1", "sess-gone");
    let project = rig.project("gone", &[]);
    let working_dir = project.path();
    // The conversation is on disk (a CLI wrote it).
    let locations = SessionLocations::new(rig.home.join(".claude"), &rig.paths);
    let sessions_dir = locations.claude_sessions_path(&working_dir);
    std::fs::create_dir_all(&sessions_dir).unwrap();
    std::fs::write(sessions_dir.join("sess-gone.jsonl"), "{}\n").unwrap();
    // Long enough that the delete below comes first on a slow machine.
    schedule(
        &rig,
        "w1",
        "sess-gone",
        &in_ms(3_000),
        Some("USER_SCHEDULED"),
    )
    .await;
    let other = schedule(
        &rig,
        "w1",
        "sess-kept",
        &in_ms(600_000),
        Some("USER_SCHEDULED"),
    )
    .await;

    let answer = rig
        .request(
            "w1",
            MessageType::DELETE_SESSION,
            json!({ "sessionId": "sess-gone", "workingDir": working_dir }),
        )
        .await;
    assert_eq!(answer.payload()["status"], "ok");

    assert_eq!(stored(&rig), json!({ "sess-kept": [other] }));
    tokio::time::sleep(std::time::Duration::from_millis(3_500)).await;
    assert_eq!(deliveries(&rig, "w1"), 0);
}
