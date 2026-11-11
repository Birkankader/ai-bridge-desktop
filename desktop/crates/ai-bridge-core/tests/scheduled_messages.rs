//! Scheduled messages end to end: the handlers of `scheduleMessage.ts` through the router, the
//! timers, the file they keep in `~/.ai-bridge`, the re-arming when a session's CLI starts, and the
//! core's own send of a due message to its chat (the fake CLI of the project reads it). The timer
//! arithmetic itself is tested on a paused clock in `scheduled::tests`.

mod chat_support;

use ai_bridge_core::sessions::SessionLocations;
use ai_bridge_core::time::{iso_from_millis, now_millis};
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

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

/// Schedule a message for the chat of `project` (its folder goes with it, as the window sends it).
async fn schedule_in(
    rig: &Rig,
    window: &str,
    session: &str,
    project: &Project,
    send_at: &str,
    kind: &str,
) -> Value {
    let payload = json!({ "sessionId": session, "sendAt": send_at, "message": "continue",
        "kind": kind, "workingDir": project.path() });
    let answer = rig
        .request(window, MessageType::SCHEDULE_MESSAGE, payload)
        .await;
    assert_eq!(answer.kind(), "ACK", "{:?}", answer.payload());
    answer.payload()["scheduledMessage"].clone()
}

/// A project whose CLI answers every message it reads, and stays.
fn answering_cli(rig: &Rig, name: &str, turns: usize) -> Project {
    let mut steps = vec![init()];
    for _ in 0..turns {
        steps.extend(turn("done"));
    }
    steps.push(sleeping());
    rig.project(name, &steps)
}

/// Wait until the file of reservations is `expected`.
async fn wait_for_stored(rig: &Rig, expected: Value) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let now = std::fs::read_to_string(store_path(rig))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        if now.as_ref() == Some(&expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the reservations never became {expected}: {now:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The user lines the CLI of `project` read.
fn user_lines(project: &Project) -> Vec<String> {
    project
        .stdin_log()
        .into_iter()
        .filter(|line| line.contains("\"type\":\"user\""))
        .collect()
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
async fn a_due_message_starts_one_turn_in_its_chat_while_the_only_window_is_on_settings() {
    let rig = Rig::new();
    let project = answering_cli(&rig, "settings-only", 1);
    rig.assert_fake_cli(Some(&project.path())).await;
    // The only window is open on Settings: on no chat.
    rig.connect("w1");
    schedule_in(
        &rig,
        "w1",
        "sess-a",
        &project,
        &in_ms(250),
        "USER_SCHEDULED",
    )
    .await;

    let read = project.wait_for_stdin(1).await;
    assert!(read[0].contains("continue"), "{read:?}");
    // The chat took it: the one-off reservation is done.
    wait_for_stored(&rig, json!({})).await;
    rig.wait_for_idle_queue().await;

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(user_lines(&project).len(), 1, "one turn");
    assert_eq!(project.records().len(), 1, "one CLI, of that chat");
    assert_eq!(project.argv(0).iter().filter(|a| *a == "sess-a").count(), 1);
}

#[tokio::test]
async fn closing_and_reopening_the_window_around_the_send_gives_one_turn() {
    let rig = Rig::new();
    let project = answering_cli(&rig, "reopen", 2);
    rig.assert_fake_cli(Some(&project.path())).await;
    watch(&rig, "w1", "sess-a");
    let reservation = schedule_in(&rig, "w1", "sess-a", &project, &in_ms(150), "AUTO_RESUME").await;

    // The window goes away as the message is queued, and a new one opens the chat and asks for its
    // list, which arms its reservations again.
    project.wait_for_stdin(1).await;
    rig.close_window("w1");
    watch(&rig, "w2", "sess-a");
    let listed = rig
        .request(
            "w2",
            MessageType::GET_SCHEDULED_MESSAGES,
            json!({ "sessionId": "sess-a" }),
        )
        .await;
    assert_eq!(listed.kind(), "ACK");

    wait_for_stored(&rig, json!({})).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(user_lines(&project).len(), 1, "one turn in total");
    assert_eq!(
        rig.recorder.payloads("w1", MessageType::AUTO_RESUME_STATUS),
        [
            json!({ "sessionId": "sess-a", "scheduleId": reservation["id"],
            "phase": "PROCEEDING", "attempt": 1 })
        ]
    );
}

#[tokio::test]
async fn a_run_whose_message_is_already_in_the_chats_queue_is_settled_without_a_second_send() {
    let rig = Rig::new();
    // A turn that never ends: what is sent after it waits in the queue.
    let project = rig.project("queued", &[init(), expect_user(), sleeping()]);
    rig.assert_fake_cli(Some(&project.path())).await;
    rig.send_message("w1", &project, "sess-b", "first", json!({}))
        .await;
    project.wait_for_stdin(1).await;
    // The run the app sent before it stopped, still in the queue under its id.
    rig.send_message(
        "w1",
        &project,
        "sess-b",
        "continue",
        json!({ "userMessageId": "m-1" }),
    )
    .await;

    // What the file holds when the app stopped between that send and its settling.
    let send_at = in_ms(-1_000);
    let left = json!({ "id": "left", "sessionId": "sess-b", "sendAt": send_at,
        "message": "continue", "kind": "USER_SCHEDULED", "createdAt": in_ms(-60_000),
        "workingDir": project.path(),
        "delivery": { "occurrence": send_at, "userMessageId": "m-1" } });
    std::fs::write(store_path(&rig), json!({ "sess-b": [left] }).to_string()).unwrap();
    rig.services
        .scheduled
        .restore_schedules_for_session("sess-b")
        .await;

    wait_for_stored(&rig, json!({})).await;
    let waiting: Vec<_> = rig
        .services
        .tasks
        .limiter()
        .snapshot()
        .tasks
        .into_iter()
        .filter(|task| task.session_id == "sess-b")
        .collect();
    assert_eq!(waiting.len(), 2, "no second copy: {waiting:?}");
    assert!(waiting
        .iter()
        .any(|task| task.user_message_id.as_deref() == Some("m-1")));
}

#[tokio::test]
async fn reservations_that_outlived_the_app_are_armed_again_when_the_sessions_cli_starts() {
    let rig = Rig::new();
    let project = answering_cli(&rig, "restore", 2);
    // What the plugin (or an earlier run of the app) left behind: a reservation that came due while
    // nothing was running, from before reservations named their chat's folder.
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    let left = json!({ "id": "left-over", "sessionId": "sess-b", "sendAt": in_ms(-60_000),
        "message": "continue", "kind": "USER_SCHEDULED", "createdAt": in_ms(-120_000) });
    std::fs::write(store_path(&rig), json!({ "sess-b": [left] }).to_string()).unwrap();

    // Nothing runs it by itself.
    rig.connect("w1");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(project.records().is_empty());

    // The session's CLI starts: the reservation is armed, learns the chat's folder and, being due,
    // is sent to the chat after the message that started it.
    rig.send_message("w1", &project, "sess-b", "hi", json!({}))
        .await;
    wait_for_stored(&rig, json!({})).await;
    let read = project.wait_for_stdin(2).await;
    assert!(read[0].contains("hi"), "{read:?}");
    assert!(read[1].contains("continue"), "{read:?}");
}

#[tokio::test]
async fn updating_a_reservation_edits_the_file_and_moves_its_timer() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let project = answering_cli(&rig, "update", 1);
    rig.assert_fake_cli(Some(&project.path())).await;
    let reservation = schedule_in(
        &rig,
        "w1",
        "sess-a",
        &project,
        &in_ms(600_000),
        "USER_SCHEDULED",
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

    let read = project.wait_for_stdin(1).await;
    assert!(read[0].contains("edited"), "{read:?}");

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
    let project = rig.project("cancel", &[]);
    let reservation = schedule_in(
        &rig,
        "w1",
        "sess-a",
        &project,
        &in_ms(250),
        "USER_SCHEDULED",
    )
    .await;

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

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        project.records().is_empty(),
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
    schedule_in(
        &rig,
        "w1",
        "sess-gone",
        &project,
        &in_ms(3_000),
        "USER_SCHEDULED",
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
    tokio::time::sleep(Duration::from_millis(3_500)).await;
    assert!(project.records().is_empty(), "nothing was sent to it");
}

// --- repeating messages ---------------------------------------------------------------------------

fn daily(time: &str, zone: &str) -> Value {
    json!({ "frequency": "daily", "time": time, "timeZone": zone })
}

async fn schedule_repeating(rig: &Rig, window: &str, session: &str, repeat: Value) -> Value {
    let answer = rig
        .request(
            window,
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": session, "message": "check CI", "kind": "USER_SCHEDULED",
                "repeat": repeat }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK", "{:?}", answer.payload());
    answer.payload()["scheduledMessage"].clone()
}

#[tokio::test]
async fn a_repeating_message_gets_its_first_run_from_the_core_and_asks_for_no_send_at() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");

    let reservation =
        schedule_repeating(&rig, "w1", "sess-a", daily("09:00", "Europe/Istanbul")).await;

    assert_eq!(reservation["repeat"], daily("09:00", "Europe/Istanbul"));
    let send_at = reservation["sendAt"].as_str().unwrap();
    let due = ai_bridge_core::time::millis_from_iso(send_at).unwrap();
    let now = now_millis();
    assert!(
        due > now && due <= now + 24 * 3_600_000 + 1_000,
        "{send_at}"
    );
    // 09:00 in Istanbul (UTC+3, no daylight saving time) is 06:00 UTC.
    assert!(send_at.contains("T06:00:00"), "{send_at}");
    assert_eq!(stored(&rig)["sess-a"][0]["repeat"], reservation["repeat"]);
}

#[tokio::test]
async fn a_repeat_without_a_time_zone_gets_the_computers() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule_repeating(
        &rig,
        "w1",
        "sess-a",
        json!({ "frequency": "hourly", "minute": 5 }),
    )
    .await;
    let zone = reservation["repeat"]["timeZone"].as_str().unwrap_or("");
    assert!(!zone.is_empty());
}

#[tokio::test]
async fn a_repeat_that_is_not_allowed_or_not_valid_is_refused_and_nothing_is_written() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let cases = [
        (
            json!({ "sessionId": "sess-a", "message": "m", "kind": "AUTO_RESUME",
                "repeat": daily("09:00", "UTC") }),
            "Only a message you schedule can repeat.",
        ),
        (
            json!({ "sessionId": "sess-a", "message": "m", "repeat": daily("09:00", "UTC") }),
            "Only a message you schedule can repeat.",
        ),
        (
            json!({ "sessionId": "sess-a", "message": "m", "kind": "USER_SCHEDULED",
                "repeat": daily("09:00", "Nowhere/Land") }),
            "repeat: timeZone \"Nowhere/Land\" is not a known time zone.",
        ),
        (
            json!({ "sessionId": "sess-a", "message": "m", "kind": "USER_SCHEDULED",
                "repeat": { "frequency": "hourly", "minute": 60, "timeZone": "UTC" } }),
            "repeat: minute must be from 0 to 59.",
        ),
        (
            json!({ "sessionId": "sess-a", "message": "m", "kind": "USER_SCHEDULED",
                "repeat": daily("24:00", "UTC") }),
            "repeat: time must be HH:MM on a 24-hour clock.",
        ),
    ];
    for (payload, error) in cases {
        let answer = rig
            .request("w1", MessageType::SCHEDULE_MESSAGE, payload.clone())
            .await;
        assert_eq!(answer.kind(), "ERROR", "{payload}");
        assert_eq!(answer.payload()["error"], error, "{payload}");
    }
    let unknown = rig
        .request(
            "w1",
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-a", "message": "m", "kind": "USER_SCHEDULED",
                "repeat": { "frequency": "cron", "timeZone": "UTC" } }),
        )
        .await;
    assert_eq!(unknown.kind(), "ERROR");
    assert!(!store_path(&rig).exists(), "nothing was written");
}

#[tokio::test]
async fn a_chat_has_at_most_twenty_repeating_messages() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    for _ in 0..20 {
        schedule_repeating(&rig, "w1", "sess-a", daily("09:00", "UTC")).await;
    }
    let answer = rig
        .request(
            "w1",
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-a", "message": "m", "kind": "USER_SCHEDULED",
                "repeat": daily("09:00", "UTC") }),
        )
        .await;
    assert_eq!(answer.kind(), "ERROR");
    assert_eq!(
        answer.payload()["error"],
        "A chat can have 20 repeating messages at most."
    );
    // Another chat, and a one-off message, are not counted against it.
    schedule_repeating(&rig, "w1", "sess-b", daily("09:00", "UTC")).await;
    schedule(
        &rig,
        "w1",
        "sess-a",
        "2099-01-01T00:00:00.000Z",
        Some("USER_SCHEDULED"),
    )
    .await;
}

#[tokio::test]
async fn pausing_and_resuming_go_through_the_update_message() {
    let rig = Rig::new();
    watch(&rig, "w1", "sess-a");
    let reservation = schedule_repeating(&rig, "w1", "sess-a", daily("09:00", "UTC")).await;

    let paused = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": reservation["id"], "paused": true }),
        )
        .await;
    assert_eq!(paused.kind(), "ACK");
    assert_eq!(stored(&rig)["sess-a"][0]["paused"], true);

    let resumed = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": reservation["id"], "paused": false }),
        )
        .await;
    assert_eq!(resumed.kind(), "ACK");
    assert!(stored(&rig)["sess-a"][0].get("paused").is_none());

    // A repeat that is not valid is an error, and the reservation stays as it was.
    let bad = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": reservation["id"],
                "repeat": { "frequency": "weekly", "time": "09:00", "timeZone": "UTC" } }),
        )
        .await;
    assert_eq!(bad.kind(), "ERROR");
    assert_eq!(
        bad.payload()["error"],
        "repeat: weekday is required for a weekly repeat."
    );
    assert_eq!(stored(&rig)["sess-a"][0]["repeat"]["frequency"], "daily");
}

#[tokio::test]
async fn run_now_sends_the_message_to_its_chat_and_keeps_the_next_run() {
    let rig = Rig::new();
    let project = answering_cli(&rig, "run-now", 1);
    rig.assert_fake_cli(Some(&project.path())).await;
    rig.connect("w1");
    let answer = rig
        .request(
            "w1",
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "sess-a", "message": "check CI", "kind": "USER_SCHEDULED",
                "repeat": daily("09:00", "UTC"), "workingDir": project.path() }),
        )
        .await;
    let reservation = answer.payload()["scheduledMessage"].clone();
    assert_eq!(reservation["workingDir"], project.path());

    let answer = rig
        .request(
            "w1",
            MessageType::RUN_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": reservation["id"] }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK", "{:?}", answer.payload());

    // Answered once the chat took it.
    let entry = &stored(&rig)["sess-a"][0];
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["sendAt"], reservation["sendAt"], "the next run stays");
    assert!(entry.get("delivery").is_none());
    let read = project.wait_for_stdin(1).await;
    assert!(read[0].contains("check CI"), "{read:?}");
}

#[tokio::test]
async fn run_now_that_cannot_be_handed_over_is_an_error_naming_why() {
    let rig = Rig::new();
    let missing = rig
        .request(
            "w1",
            MessageType::RUN_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a" }),
        )
        .await;
    assert_eq!(missing.kind(), "ERROR");
    assert_eq!(missing.payload()["error"], "sessionId and id are required");

    watch(&rig, "w1", "sess-a");
    let unknown = rig
        .request(
            "w1",
            MessageType::RUN_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": "nope" }),
        )
        .await;
    assert_eq!(unknown.kind(), "ERROR");
    assert_eq!(unknown.payload()["error"], "No such scheduled message.");

    let auto = schedule(&rig, "w1", "sess-a", "2099-01-01T00:00:00.000Z", None).await;
    let refused = rig
        .request(
            "w1",
            MessageType::RUN_SCHEDULED_MESSAGE,
            json!({ "sessionId": "sess-a", "id": auto["id"] }),
        )
        .await;
    assert_eq!(refused.kind(), "ERROR");
    assert_eq!(refused.payload()["error"], "Auto-resume runs on its own.");
}

// --- scheduled tasks ------------------------------------------------------------------------------

#[tokio::test]
async fn a_task_is_listed_across_chats_with_its_name_and_edited_in_place() {
    let rig = Rig::new();
    let folder = rig.project("task", &[]);
    let made = rig
        .request(
            "w1",
            MessageType::SCHEDULE_MESSAGE,
            json!({ "sessionId": "task-chat", "message": "Look at my pull requests",
                "title": "  PR comments  ", "kind": "USER_SCHEDULED",
                "repeat": daily("09:00", "Europe/Istanbul"),
                "workingDir": folder.path(), "inputMode": "plan" }),
        )
        .await;
    assert_eq!(made.kind(), "ACK", "{:?}", made.payload());
    let task = made.payload()["scheduledMessage"].clone();
    assert_eq!(task["title"], "PR comments");

    // The page asks for every chat's reservations at once.
    let all = rig
        .request("w1", MessageType::GET_ALL_SCHEDULED_MESSAGES, json!({}))
        .await;
    assert_eq!(
        all.payload()["schedules"]["task-chat"][0]["title"],
        "PR comments"
    );

    // An edit changes what it names and keeps the rest: the same reservation, in the same chat.
    let edited = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "task-chat", "id": task["id"], "title": "Morning review",
                "message": "Look at my pull requests and my review queue",
                "repeat": daily("10:30", "Europe/Istanbul"), "inputMode": "ask_before_edit" }),
        )
        .await;
    assert_eq!(edited.kind(), "ACK", "{:?}", edited.payload());
    let saved = stored(&rig)["task-chat"][0].clone();
    assert_eq!(saved["id"], task["id"]);
    assert_eq!(saved["sessionId"], "task-chat");
    assert_eq!(saved["title"], "Morning review");
    assert_eq!(
        saved["message"],
        "Look at my pull requests and my review queue"
    );
    assert_eq!(saved["repeat"], daily("10:30", "Europe/Istanbul"));
    assert_eq!(saved["inputMode"], "ask_before_edit");
    assert_eq!(saved["workingDir"], task["workingDir"]);
    // The next run follows the new time: 10:30 in Istanbul is 07:30 UTC.
    assert!(
        saved["sendAt"].as_str().unwrap().contains("T07:30:00"),
        "{saved}"
    );

    // An edit that names no title leaves it; null takes it away; one that is too long is refused.
    rig.request(
        "w1",
        MessageType::UPDATE_SCHEDULED_MESSAGE,
        json!({ "sessionId": "task-chat", "id": task["id"], "message": "Shorter" }),
    )
    .await;
    assert_eq!(stored(&rig)["task-chat"][0]["title"], "Morning review");
    let refused = rig
        .request(
            "w1",
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            json!({ "sessionId": "task-chat", "id": task["id"], "title": "x".repeat(201),
                "message": "never written" }),
        )
        .await;
    assert_eq!(refused.kind(), "ERROR");
    assert_eq!(stored(&rig)["task-chat"][0]["message"], "Shorter");
    rig.request(
        "w1",
        MessageType::UPDATE_SCHEDULED_MESSAGE,
        json!({ "sessionId": "task-chat", "id": task["id"], "title": null }),
    )
    .await;
    assert!(stored(&rig)["task-chat"][0].get("title").is_none());
}
