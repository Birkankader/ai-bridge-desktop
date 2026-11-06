//! The scheduler cases of `scheduled-messages.test.ts`, on a paused Tokio clock with the wall clock
//! following it ([`ElapsedClock`]). The store is the real file store in a temporary folder; the
//! chat is a [`RecordingSender`], which records every message the engine hands it.

use super::*;
use crate::connections::Connections;
use crate::recovery::auto_resume::register_auto_resume_hook;
use crate::testing::RecordingSink;
use crate::time::iso_from_millis;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use tokio::sync::oneshot;

/// The wall-clock date every test starts at.
const START: i64 = 1_800_000_000_000;

/// The folder of the chats of the tests.
const FOLDER: &str = "/projects/app";

/// The chat side of the engine: records the sends and answers as the test says.
#[derive(Default)]
struct RecordingSender {
    sent: Mutex<Vec<ScheduledSend>>,
    /// The chat refuses every send with this reason.
    refuse: Mutex<Option<String>>,
    /// Every send waits for [`RecordingSender::answer`].
    blocking: AtomicBool,
    waiting: Mutex<Vec<oneshot::Sender<Result<(), String>>>>,
    /// What the chat has, by message id (absent: nothing).
    found: Mutex<HashMap<String, Found>>,
    /// The folders the chats know of themselves.
    folders: Mutex<HashMap<String, String>>,
    /// The mode of a running CLI.
    live_mode: Mutex<Option<String>>,
}

impl RecordingSender {
    fn sent(&self) -> Vec<ScheduledSend> {
        lock(&self.sent).clone()
    }

    fn refuse(&self, reason: Option<&str>) {
        *lock(&self.refuse) = reason.map(str::to_owned);
    }

    fn block(&self) {
        self.blocking.store(true, Ordering::SeqCst);
    }

    /// The chat answers the oldest send that waits.
    fn answer(&self, result: Result<(), String>) {
        let waiting = lock(&self.waiting).remove(0);
        let _ = waiting.send(result);
    }

    fn has(&self, user_message_id: &str, found: Found) {
        lock(&self.found).insert(user_message_id.into(), found);
    }

    fn knows_folder(&self, session_id: &str, folder: &str) {
        lock(&self.folders).insert(session_id.into(), folder.into());
    }
}

impl ChatSender for RecordingSender {
    fn send(&self, send: ScheduledSend) -> SendFuture {
        lock(&self.sent).push(send);
        if self.blocking.load(Ordering::SeqCst) {
            let (answer, answered) = oneshot::channel();
            lock(&self.waiting).push(answer);
            return Box::pin(async move {
                answered
                    .await
                    .unwrap_or_else(|_| Err("never answered".into()))
            });
        }
        let answer = match lock(&self.refuse).clone() {
            Some(reason) => Err(reason),
            None => Ok(()),
        };
        Box::pin(async move { answer })
    }

    fn find(&self, _session_id: &str, _working_dir: &str, user_message_id: &str) -> FindFuture {
        let found = lock(&self.found)
            .get(user_message_id)
            .copied()
            .unwrap_or(Found::No);
        Box::pin(async move { found })
    }

    fn working_dir(&self, session_id: &str) -> Option<String> {
        lock(&self.folders).get(session_id).cloned()
    }

    fn live_input_mode(&self, _session_id: &str) -> Option<String> {
        lock(&self.live_mode).clone()
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    scheduler: Arc<Scheduler>,
    sender: Arc<RecordingSender>,
    sink: Arc<RecordingSink>,
    connections: Arc<Connections>,
    sessions: Arc<LiveSessions>,
    clock: Arc<ElapsedClock>,
}

/// A scheduler whose first window, `conn-1`, is on `sess-a` (so it sees the list's updates).
fn rig() -> Rig {
    let rig = bare_rig();
    rig.connections.add("conn-1");
    rig.sessions.subscribe("conn-1", "sess-a", None);
    rig
}

/// A scheduler with no window at all.
fn bare_rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::default());
    let connections = Arc::new(Connections::new());
    let sessions = LiveSessions::new(sink.clone(), connections.clone());
    let clock = Arc::new(ElapsedClock::new(START));
    let scheduler = Scheduler::with_clock(dir.path(), sessions.clone(), clock.clone());
    let sender = Arc::new(RecordingSender::default());
    scheduler.set_sender(sender.clone());
    Rig {
        _dir: dir,
        scheduler,
        sender,
        sink,
        connections,
        sessions,
        clock,
    }
}

fn message_for(session_id: &str, id: &str, send_at_offset_ms: i64) -> ScheduledMessage {
    ScheduledMessage {
        id: id.into(),
        session_id: session_id.into(),
        send_at: iso_from_millis(START + send_at_offset_ms),
        message: "continue".into(),
        kind: kind::AUTO_RESUME.into(),
        created_at: iso_from_millis(START),
        panel_id: None,
        working_dir: Some(FOLDER.into()),
        ..Default::default()
    }
}

fn message(id: &str, send_at_offset_ms: i64) -> ScheduledMessage {
    message_for("sess-a", id, send_at_offset_ms)
}

impl Rig {
    /// What was pushed to one window, of one type.
    fn pushes(&self, connection: &str, kind: MessageType) -> Vec<Value> {
        self.sink
            .sent_to(connection)
            .into_iter()
            .filter(|envelope| envelope.kind == kind.as_str())
            .map(|envelope| envelope.payload.unwrap_or(Value::Null))
            .collect()
    }

    fn sent(&self) -> Vec<ScheduledSend> {
        self.sender.sent()
    }

    async fn stored_ids(&self, session_id: &str) -> Vec<String> {
        self.scheduler
            .store()
            .read_for_session(session_id)
            .await
            .into_iter()
            .map(|m| m.id)
            .collect()
    }

    async fn schedule(&self, message: ScheduledMessage) {
        self.scheduler.schedule_message(message).await.unwrap();
    }

    /// Run now, in a task of its own (its send may wait for the chat's answer).
    fn run_now(&self, id: &str) -> tokio::task::JoinHandle<Result<(), StoreError>> {
        let scheduler = Arc::clone(&self.scheduler);
        let id = id.to_owned();
        tokio::spawn(async move { scheduler.run_scheduled_message("sess-a", &id).await })
    }
}

/// Let what is ready run, and give the file operations time to finish.
async fn settle() {
    for _ in 0..40 {
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// `vi.advanceTimersByTimeAsync(ms)`
async fn advance(ms: i64) {
    tokio::time::advance(Duration::from_millis(ms as u64)).await;
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn fires_at_send_at_sends_the_message_to_its_chat_and_removes_a_one_off_reservation() {
    let rig = rig();
    rig.schedule(message("r1", 60_000)).await;

    // Not yet due.
    advance(59_000).await;
    assert!(rig.sent().is_empty());

    // Cross the deadline.
    advance(1_000).await;
    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0],
        ScheduledSend {
            session_id: "sess-a".into(),
            working_dir: FOLDER.into(),
            message: "continue".into(),
            user_message_id: sent[0].user_message_id.clone(),
            input_mode: None,
            held: false,
        }
    );
    assert!(!sent[0].user_message_id.is_empty());
    // The chat took it: a one-off reservation is done.
    assert!(rig.stored_ids("sess-a").await.is_empty());
    assert_eq!(rig.scheduler.armed_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_due_message_is_sent_to_its_chat_while_the_only_window_is_on_settings() {
    let rig = bare_rig();
    // A window is open, on no chat at all (Settings).
    rig.connections.add("conn-1");
    rig.schedule(ScheduledMessage {
        kind: kind::USER_SCHEDULED.into(),
        message: "run the report".into(),
        ..message("r1", 1_000)
    })
    .await;

    advance(1_000).await;

    let sent = rig.sent();
    assert_eq!(sent.len(), 1, "one turn");
    assert_eq!(sent[0].session_id, "sess-a", "in the right chat");
    assert_eq!(sent[0].working_dir, FOLDER);
    assert_eq!(sent[0].message, "run the report");
    assert!(rig.stored_ids("sess-a").await.is_empty());
    // Nothing more comes later.
    advance(60_000).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_reservation_is_broadcast_to_the_session_when_it_is_created() {
    let rig = rig();
    let msg = message("r1", 60_000);
    rig.schedule(msg.clone()).await;
    assert_eq!(
        rig.pushes("conn-1", MessageType::SCHEDULED_MESSAGE_UPDATED),
        [json!({ "sessionId": "sess-a", "schedules": [to_json(&msg)] })]
    );
}

#[tokio::test(start_paused = true)]
async fn the_message_goes_in_the_mode_it_was_scheduled_with_unless_the_chats_cli_runs_in_another() {
    let rig = rig();
    rig.schedule(ScheduledMessage {
        input_mode: Some("plan".into()),
        ..message("r1", 1_000)
    })
    .await;
    advance(1_000).await;
    assert_eq!(rig.sent()[0].input_mode.as_deref(), Some("plan"));

    *lock(&rig.sender.live_mode) = Some("acceptEdits".into());
    rig.schedule(ScheduledMessage {
        input_mode: Some("plan".into()),
        ..message("r2", 1_000)
    })
    .await;
    advance(1_000).await;
    assert_eq!(rig.sent()[1].input_mode.as_deref(), Some("acceptEdits"));
}

#[tokio::test(start_paused = true)]
async fn does_not_send_and_keeps_the_reservation_when_the_hook_says_not_yet() {
    let rig = rig();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    rig.scheduler.register_hook(
        kind::AUTO_RESUME,
        Arc::new(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { HookResult::waiting() })
        }),
    );
    rig.schedule(message("r1", 1_000)).await;

    advance(1_000).await;

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(rig.sent().is_empty());
    // Still persisted: the hook owns the retry.
    assert_eq!(rig.stored_ids("sess-a").await, ["r1"]);
}

#[tokio::test(start_paused = true)]
async fn removes_and_broadcasts_without_sending_when_the_hook_gives_up() {
    let rig = rig();
    rig.scheduler.register_hook(
        kind::AUTO_RESUME,
        Arc::new(|_| Box::pin(async { HookResult::give_up(None) })),
    );
    rig.schedule(message("r1", 1_000)).await;
    let before = rig
        .pushes("conn-1", MessageType::SCHEDULED_MESSAGE_UPDATED)
        .len();

    advance(1_000).await;

    assert!(rig.sent().is_empty());
    assert!(rig.stored_ids("sess-a").await.is_empty());
    let updates = rig.pushes("conn-1", MessageType::SCHEDULED_MESSAGE_UPDATED);
    assert_eq!(updates.len(), before + 1);
    assert_eq!(
        updates.last().unwrap(),
        &json!({ "sessionId": "sess-a", "schedules": [] })
    );
}

#[tokio::test(start_paused = true)]
async fn fires_at_once_when_send_at_is_already_in_the_past() {
    let rig = rig();
    rig.schedule(message("r1", -5_000)).await;

    advance(0).await;

    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_send_at_that_is_not_a_date_reaches_its_hook_at_once() {
    let rig = rig();
    let msg = ScheduledMessage {
        send_at: "invalid".into(),
        kind: kind::USER_SCHEDULED.into(),
        ..message("r1", 0)
    };
    rig.schedule(msg).await;

    advance(0).await;

    // Nothing registered for this kind: it proceeds, as an unparseable date did in Node.
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn cancel_schedule_clears_the_timer_so_it_never_fires_and_removes_from_the_store() {
    let rig = rig();
    rig.schedule(message("r1", 10_000)).await;

    rig.scheduler.cancel_schedule("sess-a", "r1").await.unwrap();

    advance(20_000).await;
    assert!(rig.sent().is_empty());
    assert!(rig.stored_ids("sess-a").await.is_empty());
    assert_eq!(rig.scheduler.armed_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn cancel_schedules_for_session_drops_every_reservation_of_a_deleted_session() {
    let rig = rig();
    rig.schedule(message("r1", 10_000)).await;
    rig.schedule(message("r2", 20_000)).await;
    // A reservation on a DIFFERENT session must survive. It is due last so the assertions below
    // can tell "deleted session stayed silent" apart from "nothing fired yet".
    rig.schedule(message_for("sess-b", "r3", 30_000)).await;

    rig.scheduler
        .cancel_schedules_for_session("sess-a")
        .await
        .unwrap();

    // Past both of the deleted session's deadlines: neither may fire.
    advance(25_000).await;
    assert!(rig.sent().is_empty());
    assert!(rig.stored_ids("sess-a").await.is_empty());

    // The other session is untouched and still fires at its own deadline.
    advance(10_000).await;
    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].session_id, "sess-b");
}

#[tokio::test(start_paused = true)]
async fn cancel_schedules_for_session_is_a_no_op_for_a_session_with_no_reservations() {
    let rig = rig();
    rig.scheduler
        .cancel_schedules_for_session("sess-none")
        .await
        .unwrap();
    assert!(rig.sink.broadcasts().is_empty());
}

#[tokio::test(start_paused = true)]
async fn edit_updates_the_message_and_re_arms_to_the_new_send_at() {
    let rig = rig();
    rig.schedule(message("r1", 10_000)).await; // fires in 10s originally

    // Push the send out to 60s and change the message and the mode.
    let patch = Patch {
        message: Some("edited".into()),
        send_at: Some(iso_from_millis(START + 60_000)),
        input_mode: Some("plan".into()),
        ..Default::default()
    };
    assert!(rig
        .scheduler
        .edit_scheduled_message("sess-a", "r1", &patch)
        .await
        .unwrap());

    // The old 10s deadline must NOT fire anymore.
    advance(10_000).await;
    assert!(rig.sent().is_empty());

    // It fires at the new 60s deadline, with the edited message.
    advance(50_000).await;
    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].message, "edited");
    assert_eq!(sent[0].input_mode.as_deref(), Some("plan"));
}

#[tokio::test(start_paused = true)]
async fn edit_returns_false_for_an_unknown_reservation_id() {
    let rig = rig();
    let patch = Patch {
        message: Some("x".into()),
        send_at: None,
        ..Default::default()
    };
    assert!(!rig
        .scheduler
        .edit_scheduled_message("sess-a", "nope", &patch)
        .await
        .unwrap());
}

#[tokio::test(start_paused = true)]
async fn restore_re_registers_timers_from_the_store() {
    let rig = rig();
    // Persist directly: a reservation that survived an app restart.
    rig.scheduler
        .store()
        .add(&message("r1", 5_000))
        .await
        .unwrap();

    rig.scheduler.restore_schedules_for_session("sess-a").await;

    advance(5_000).await;
    assert_eq!(rig.sent().len(), 1);
    assert!(rig.stored_ids("sess-a").await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_start_of_the_app_arms_every_chats_reservations() {
    let rig = rig();
    let store = rig.scheduler.store();
    store.add(&message("r1", 5_000)).await.unwrap();
    store
        .add(&message_for("sess-b", "r2", 5_000))
        .await
        .unwrap();

    rig.scheduler.restore_all_schedules().await;

    assert_eq!(rig.scheduler.armed_count(), 2);
}

#[tokio::test(start_paused = true)]
async fn restore_does_not_double_register_an_already_registered_timer() {
    let rig = rig();
    rig.schedule(message("r1", 5_000)).await;

    // A second restore pass must not create a duplicate timer.
    rig.scheduler.restore_schedules_for_session("sess-a").await;
    assert_eq!(rig.scheduler.armed_count(), 1);

    advance(5_000).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn restore_skips_an_entry_it_cannot_read_and_keeps_it_in_the_file() {
    let rig = rig();
    std::fs::write(
        rig.scheduler.store().path(),
        r#"{"sess-a":[{"nonsense":true},{"id":"r1","sessionId":"sess-a","sendAt":"2030-01-01T00:00:00.000Z","message":"m","kind":"USER_SCHEDULED","createdAt":""}]}"#,
    )
    .unwrap();

    rig.scheduler.restore_schedules_for_session("sess-a").await;

    assert_eq!(rig.scheduler.armed_count(), 1);
    assert_eq!(
        rig.scheduler
            .store()
            .read_raw_for_session("sess-a")
            .await
            .len(),
        2
    );
}

// --- the chat's folder ----------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn a_reservation_that_names_no_folder_is_sent_to_the_folder_the_chat_knows() {
    let rig = rig();
    rig.sender.knows_folder("sess-a", "/elsewhere");
    rig.schedule(ScheduledMessage {
        working_dir: None,
        ..repeating("r1")
    })
    .await;

    advance(HOUR).await;

    assert_eq!(rig.sent()[0].working_dir, "/elsewhere");
    assert_eq!(rig.entry("r1").await["workingDir"], "/elsewhere");
}

#[tokio::test(start_paused = true)]
async fn a_one_off_message_whose_folder_is_not_known_waits_for_the_next_restore() {
    let rig = bare_rig();
    rig.schedule(ScheduledMessage {
        working_dir: None,
        ..message("r1", 1_000)
    })
    .await;

    advance(1_000).await;
    assert!(rig.sent().is_empty());
    assert_eq!(rig.stored_ids("sess-a").await, ["r1"]);
    assert_eq!(
        rig.scheduler.armed_count(),
        0,
        "nothing is waiting on a timer"
    );

    // The chat becomes known (a window opens it): the reservation goes out.
    rig.sender.knows_folder("sess-a", FOLDER);
    rig.scheduler.restore_schedules_for_session("sess-a").await;
    advance(0).await;
    assert_eq!(rig.sent().len(), 1);
    assert!(rig.stored_ids("sess-a").await.is_empty());
}

// --- once per run ---------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn the_run_is_recorded_before_the_send_and_its_record_goes_when_it_is_settled() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(repeating("r1")).await;

    advance(HOUR).await;
    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        rig.entry("r1").await["delivery"],
        json!({ "occurrence": iso_from_millis(START + HOUR),
            "userMessageId": sent[0].user_message_id })
    );

    rig.sender.answer(Ok(()));
    advance(0).await;
    let entry = rig.entry("r1").await;
    assert!(entry.get("delivery").is_none());
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR + DAY));
}

#[tokio::test(start_paused = true)]
async fn closing_and_reopening_the_window_while_the_chat_takes_the_message_gives_one_turn() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(one_off("r1", 1_000)).await;
    advance(1_000).await;
    assert_eq!(rig.sent().len(), 1, "queued in the chat, not answered yet");

    // The window closes and a new one opens the chat, which asks for its list (a restore).
    rig.connections.remove("conn-1");
    rig.connections.add("conn-2");
    rig.sessions.subscribe("conn-2", "sess-a", None);
    rig.scheduler.restore_schedules_for_session("sess-a").await;
    advance(0).await;
    assert_eq!(rig.sent().len(), 1, "not sent again");

    rig.sender.answer(Ok(()));
    advance(60_000).await;
    rig.scheduler.restore_schedules_for_session("sess-a").await;
    advance(60_000).await;
    assert_eq!(rig.sent().len(), 1, "one turn in total");
    assert!(rig.stored_ids("sess-a").await.is_empty());
}

/// A reservation as the file holds it when the app stopped after the chat took its run and
/// before the run was settled.
fn with_record(message: ScheduledMessage, user_message_id: &str) -> ScheduledMessage {
    let occurrence = message.send_at.clone();
    ScheduledMessage {
        delivery: Some(Delivery {
            occurrence,
            user_message_id: user_message_id.into(),
        }),
        ..message
    }
}

#[tokio::test(start_paused = true)]
async fn a_run_the_chat_took_before_a_restart_is_settled_without_a_second_send() {
    let rig = rig();
    rig.sender.has("m-1", Found::Admitted);
    rig.sender.has("m-2", Found::Admitted);
    let store = rig.scheduler.store();
    store
        .add(&with_record(one_off("o1", -1_000), "m-1"))
        .await
        .unwrap();
    store
        .add(&with_record(repeating_at("r1", -60_000), "m-2"))
        .await
        .unwrap();

    rig.scheduler.restore_all_schedules().await;
    advance(0).await;

    assert!(rig.sent().is_empty(), "no second turn");
    assert_eq!(rig.stored_ids("sess-a").await, ["r1"]);
    let entry = rig.entry("r1").await;
    assert!(entry.get("delivery").is_none());
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR));

    // Its next due time starts one new turn.
    advance(HOUR).await;
    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_ne!(sent[0].user_message_id, "m-2");
}

#[tokio::test(start_paused = true)]
async fn a_run_the_chat_never_got_is_sent_again_under_its_own_id() {
    let rig = rig();
    rig.scheduler
        .store()
        .add(&with_record(one_off("o1", -1_000), "m-1"))
        .await
        .unwrap();

    rig.scheduler.restore_all_schedules().await;
    advance(0).await;

    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].user_message_id, "m-1");
    assert!(!sent[0].held);
    assert!(rig.stored_ids("sess-a").await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_copy_a_built_in_chat_holds_from_before_a_restart_is_sent_as_that_copy() {
    let rig = rig();
    rig.sender.has("m-1", Found::Held);
    rig.scheduler
        .store()
        .add(&with_record(one_off("o1", -1_000), "m-1"))
        .await
        .unwrap();

    rig.scheduler.restore_all_schedules().await;
    advance(0).await;

    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].user_message_id, "m-1");
    assert!(sent[0].held, "the held copy is taken out, not doubled");
}

#[tokio::test(start_paused = true)]
async fn the_record_of_a_run_now_that_never_reached_the_chat_does_not_hold_up_the_due_run() {
    let rig = rig();
    let mut message = repeating("r1");
    message.delivery = Some(Delivery {
        occurrence: "now:x".into(),
        user_message_id: "m-x".into(),
    });
    rig.scheduler.store().add(&message).await.unwrap();
    rig.scheduler.restore_all_schedules().await;

    advance(HOUR).await;

    let sent = rig.sent();
    assert_eq!(sent.len(), 1);
    assert_ne!(sent[0].user_message_id, "m-x");
    assert_eq!(rig.entry("r1").await["lastStatus"], "sent");
}

#[tokio::test(start_paused = true)]
async fn a_refused_one_off_message_stays_and_is_not_retried_by_itself() {
    let rig = rig();
    rig.sender.refuse(Some("busy"));
    rig.schedule(one_off("r1", 0)).await;
    advance(0).await;
    assert_eq!(rig.sent().len(), 1);
    assert_eq!(rig.stored_ids("sess-a").await, ["r1"]);
    assert!(rig.entry("r1").await.get("delivery").is_none());

    // No automatic retry loop ...
    advance(60_000).await;
    assert_eq!(rig.sent().len(), 1);
    // ... but the next restore sends it again.
    rig.sender.refuse(None);
    rig.scheduler.restore_schedules_for_session("sess-a").await;
    advance(0).await;
    assert_eq!(rig.sent().len(), 2);
    assert!(rig.stored_ids("sess-a").await.is_empty());
}

// --- auto-resume ----------------------------------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn auto_resume_sends_once_at_the_reported_reset_time_and_never_consults_a_usage_service() {
    let rig = rig();
    register_auto_resume_hook(&rig.scheduler, &rig.sessions);
    let msg = message("auto", 60_000);
    rig.schedule(msg.clone()).await;
    rig.scheduler
        .restore_schedules_for_session(&msg.session_id)
        .await;

    advance(59_999).await;
    assert!(rig.sent().is_empty());
    advance(1).await;
    assert_eq!(rig.sent().len(), 1);
    assert_eq!(
        rig.pushes("conn-1", MessageType::AUTO_RESUME_STATUS),
        [
            json!({ "sessionId": "sess-a", "scheduleId": "auto", "phase": "PROCEEDING", "attempt": 1 })
        ]
    );
    assert!(rig.stored_ids("sess-a").await.is_empty());

    // A later restore stays idle.
    rig.connections.add("conn-2");
    rig.sessions.subscribe("conn-2", "sess-a", None);
    rig.scheduler
        .restore_schedules_for_session(&msg.session_id)
        .await;
    advance(60_000).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_auto_resume_the_chat_refuses_says_why() {
    let rig = rig();
    register_auto_resume_hook(&rig.scheduler, &rig.sessions);
    rig.sender.refuse(Some("Claude is busy."));
    rig.schedule(message("auto", 0)).await;

    advance(0).await;

    assert_eq!(rig.sent().len(), 1);
    let statuses = rig.pushes("conn-1", MessageType::AUTO_RESUME_STATUS);
    assert_eq!(
        statuses.last().unwrap(),
        &json!({ "sessionId": "sess-a", "scheduleId": "auto", "phase": "FAILED", "attempt": 1,
            "error": "Claude is busy.", "errorKind": "unknown" })
    );
}

#[tokio::test(start_paused = true)]
async fn an_auto_resume_with_a_date_that_is_not_one_fails_instead_of_sending() {
    let rig = rig();
    register_auto_resume_hook(&rig.scheduler, &rig.sessions);
    let msg = ScheduledMessage {
        send_at: "invalid".into(),
        ..message("auto", 0)
    };
    rig.schedule(msg).await;

    advance(0).await;

    assert!(rig.sent().is_empty());
    assert!(rig.stored_ids("sess-a").await.is_empty());
    assert_eq!(
        rig.pushes("conn-1", MessageType::AUTO_RESUME_STATUS),
        [
            json!({ "sessionId": "sess-a", "scheduleId": "auto", "phase": "FAILED", "attempt": 1,
            "error": "Invalid automatic resume time", "errorKind": "unknown" })
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn auto_resume_re_arms_after_a_backwards_wall_clock_change_instead_of_sending_early() {
    let rig = rig();
    register_auto_resume_hook(&rig.scheduler, &rig.sessions);
    rig.schedule(message("auto", 1_000)).await;

    // The date is set back two seconds just before the timer ends.
    rig.clock.skew(-2_000);
    advance(1_000).await;
    assert!(rig.sent().is_empty());

    advance(2_000).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn does_not_overflow_a_long_scheduled_delay_into_an_immediate_send() {
    let rig = rig();
    register_auto_resume_hook(&rig.scheduler, &rig.sessions);
    rig.schedule(message("auto", (1 << 31) + 10_000)).await;

    advance((1 << 31) - 1).await;
    assert!(rig.sent().is_empty());

    advance(10_001).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_auto_resume_never_sends_after_its_reported_reset() {
    let rig = rig();
    register_auto_resume_hook(&rig.scheduler, &rig.sessions);
    let msg = message("auto", 1_000);
    rig.schedule(msg.clone()).await;
    rig.scheduler
        .cancel_schedule(&msg.session_id, &msg.id)
        .await
        .unwrap();

    advance(2_000).await;

    assert!(rig.sent().is_empty());
}

/// The three ways a pending hook is invalidated while it is still deciding.
#[derive(Debug, Clone, Copy)]
enum Invalidate {
    Cancel,
    Edit,
    Shutdown,
}

#[tokio::test(start_paused = true)]
async fn invalidates_a_pending_hook_on_cancel_edit_and_shutdown() {
    for action in [Invalidate::Cancel, Invalidate::Edit, Invalidate::Shutdown] {
        let rig = rig();
        let (finish, finished) = oneshot::channel::<()>();
        let finished = Arc::new(Mutex::new(Some(finished)));
        let calls = Arc::new(AtomicUsize::new(0));
        let (counter, waiting) = (Arc::clone(&calls), Arc::clone(&finished));
        rig.scheduler.register_hook(
            kind::AUTO_RESUME,
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                let waiting = lock(&waiting).take();
                Box::pin(async move {
                    if let Some(waiting) = waiting {
                        let _ = waiting.await;
                    }
                    HookResult::proceed()
                })
            }),
        );
        let msg = message("auto", 1_000);
        rig.schedule(msg.clone()).await;
        advance(1_000).await;
        rig.scheduler
            .restore_schedules_for_session(&msg.session_id)
            .await;
        advance(0).await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "{action:?}: the hook is pending once"
        );

        match action {
            Invalidate::Cancel => rig
                .scheduler
                .cancel_schedule(&msg.session_id, &msg.id)
                .await
                .unwrap(),
            Invalidate::Edit => {
                let patch = Patch {
                    message: None,
                    send_at: Some(iso_from_millis(START + 1_000 + 60_000)),
                    ..Default::default()
                };
                rig.scheduler
                    .edit_scheduled_message(&msg.session_id, &msg.id, &patch)
                    .await
                    .unwrap();
            }
            Invalidate::Shutdown => rig.scheduler.clear_all_timers(),
        }
        let _ = finish.send(());
        advance(0).await;

        assert!(
            rig.sent().is_empty(),
            "{action:?}: the late answer of the hook sends nothing"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn register_timer_honors_an_explicitly_passed_hook_over_the_registry_default() {
    let rig = rig();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let explicit: ScheduleHook = {
        let seen = Arc::clone(&seen);
        Arc::new(move |message| {
            lock(&seen).push(message.id.clone());
            Box::pin(async { HookResult::give_up(None) })
        })
    };
    let msg = message("r1", 1_000);
    rig.scheduler.store().add(&msg).await.unwrap();

    rig.scheduler.register_timer(msg, explicit);
    advance(1_000).await;

    assert_eq!(*lock(&seen), ["r1"]);
    assert!(rig.sent().is_empty());
}

// --- an update of the app is being installed ------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_while_an_update_is_installed_and_it_goes_out_when_that_is_given_up() {
    let rig = rig();
    let gate = InstallGate::default();
    rig.scheduler.set_install_gate(&gate);
    gate.raise();
    rig.schedule(message("r1", 1_000)).await;

    // Due, but not handed to the chat; the timer stays, and so does the reservation.
    advance(1_000).await;
    assert!(rig.sent().is_empty());
    assert_eq!(rig.scheduler.armed_count(), 1);
    advance(INSTALL_RETRY.as_millis() as i64 * 3).await;
    assert!(rig.sent().is_empty());
    assert_eq!(rig.stored_ids("sess-a").await, ["r1"]);

    // The install does not go ahead: the next look sends it, once.
    gate.lower();
    advance(INSTALL_RETRY.as_millis() as i64).await;
    assert_eq!(rig.sent().len(), 1);
    advance(INSTALL_RETRY.as_millis() as i64 * 3).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_reservation_cancelled_or_edited_while_it_waits_for_an_install_is_not_sent_as_it_was() {
    let rig = rig();
    let gate = InstallGate::default();
    rig.scheduler.set_install_gate(&gate);
    gate.raise();
    rig.schedule(message("r1", 0)).await;
    rig.schedule(message("r2", 0)).await;
    advance(0).await;
    assert_eq!(rig.scheduler.armed_count(), 2);

    rig.scheduler.cancel_schedule("sess-a", "r1").await.unwrap();
    // An edit moves the send time out: the waiting timer is replaced, not kept.
    let patch = Patch {
        message: None,
        send_at: Some(iso_from_millis(START + 600_000)),
        ..Default::default()
    };
    assert!(rig
        .scheduler
        .edit_scheduled_message("sess-a", "r2", &patch)
        .await
        .unwrap());

    gate.lower();
    advance(INSTALL_RETRY.as_millis() as i64 * 2).await;
    assert!(rig.sent().is_empty(), "r1 is gone and r2 is not due");
    assert_eq!(rig.stored_ids("sess-a").await, ["r2"]);
}

// --- repeating messages ---------------------------------------------------------------------------

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// Every day at 09:00 UTC. The tests start at 08:00 UTC, so the first run is an hour away.
fn daily_at_nine() -> Repeat {
    Repeat {
        frequency: recurrence::Frequency::Daily,
        minute: None,
        time: Some("09:00".into()),
        weekday: None,
        time_zone: "UTC".into(),
        extra: Map::new(),
    }
}

/// A repeating message whose next run is `send_at_offset_ms` from the start.
fn repeating_at(id: &str, send_at_offset_ms: i64) -> ScheduledMessage {
    ScheduledMessage {
        kind: kind::USER_SCHEDULED.into(),
        repeat: Some(daily_at_nine()),
        ..message(id, send_at_offset_ms)
    }
}

fn repeating(id: &str) -> ScheduledMessage {
    repeating_at(id, HOUR)
}

fn one_off(id: &str, send_at_offset_ms: i64) -> ScheduledMessage {
    ScheduledMessage {
        kind: kind::USER_SCHEDULED.into(),
        ..message(id, send_at_offset_ms)
    }
}

impl Rig {
    /// A reservation of `sess-a` as the file holds it.
    async fn entry(&self, id: &str) -> Value {
        self.scheduler
            .store()
            .read_raw_for_session("sess-a")
            .await
            .into_iter()
            .find(|entry| entry["id"] == id)
            .unwrap_or(Value::Null)
    }
}

#[tokio::test(start_paused = true)]
async fn a_repeating_message_is_sent_at_each_run_and_moves_to_the_next_run() {
    let rig = rig();
    rig.schedule(repeating("r1")).await;

    advance(HOUR).await;
    assert_eq!(rig.sent().len(), 1);

    let entry = rig.entry("r1").await;
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR + DAY));
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["lastRunAt"], iso_from_millis(START + HOUR));
    assert_eq!(entry["consecutiveFailures"], 0);
    assert!(entry.get("delivery").is_none());
    assert_eq!(rig.scheduler.armed_count(), 1, "armed for the next run");
    let updates = rig.pushes("conn-1", MessageType::SCHEDULED_MESSAGE_UPDATED);
    assert_eq!(updates.last().unwrap()["schedules"], json!([entry]));

    // The next day's due time starts one new turn, as a run of its own.
    advance(DAY).await;
    let sent = rig.sent();
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0].user_message_id, sent[1].user_message_id);
    assert_eq!(
        rig.entry("r1").await["sendAt"],
        iso_from_millis(START + HOUR + 2 * DAY)
    );
}

#[tokio::test(start_paused = true)]
async fn three_sends_that_fail_in_a_row_pause_it_and_resuming_arms_it_again() {
    let rig = rig();
    rig.sender.refuse(Some("busy"));
    rig.schedule(repeating("r1")).await;

    advance(HOUR).await;
    for run in 1..=3_u64 {
        assert_eq!(rig.sent().len(), run as usize);
        let entry = rig.entry("r1").await;
        assert_eq!(entry["lastStatus"], "notSent");
        assert_eq!(entry["consecutiveFailures"], run);
        if run < 3 {
            assert!(entry.get("paused").is_none());
            advance(DAY).await;
        }
    }
    let entry = rig.entry("r1").await;
    assert_eq!(entry["paused"], true);
    assert_eq!(entry["pausedReason"], "failures");
    assert_eq!(
        rig.scheduler.armed_count(),
        0,
        "a paused message has no timer"
    );
    advance(3 * DAY).await;
    assert_eq!(rig.sent().len(), 3);

    // Resume: the next matching time after now, and the count starts again.
    let patch = Patch {
        paused: Some(false),
        ..Patch::default()
    };
    assert!(rig
        .scheduler
        .edit_scheduled_message("sess-a", "r1", &patch)
        .await
        .unwrap());
    let entry = rig.entry("r1").await;
    assert!(entry.get("paused").is_none());
    assert!(entry.get("pausedReason").is_none());
    assert!(entry.get("consecutiveFailures").is_none());
    let now = iso_from_millis(rig.clock.now_ms());
    assert!(entry["sendAt"].as_str().unwrap() > now.as_str());
    assert_eq!(rig.scheduler.armed_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn pausing_stops_the_timer_and_survives_a_restore() {
    let rig = rig();
    rig.schedule(repeating("r1")).await;
    let patch = Patch {
        paused: Some(true),
        ..Patch::default()
    };
    rig.scheduler
        .edit_scheduled_message("sess-a", "r1", &patch)
        .await
        .unwrap();
    let entry = rig.entry("r1").await;
    assert_eq!(entry["paused"], true);
    assert!(entry.get("pausedReason").is_none(), "the user paused it");

    advance(HOUR).await;
    rig.scheduler.restore_all_schedules().await;
    advance(DAY).await;
    assert!(rig.sent().is_empty());
    assert_eq!(rig.scheduler.armed_count(), 0);

    // A one-off message cannot be paused.
    rig.schedule(one_off("r2", 10 * DAY)).await;
    let error = rig
        .scheduler
        .edit_scheduled_message("sess-a", "r2", &patch)
        .await
        .unwrap_err();
    assert_eq!(error.0, "Only a repeating message can be paused.");
}

#[tokio::test(start_paused = true)]
async fn a_run_that_is_late_by_more_than_its_grace_is_missed_not_sent() {
    let rig = rig();
    // Due 3 hours ago, with 2 hours of grace (a daily message), as after a night asleep.
    rig.scheduler
        .store()
        .add(&repeating_at("late", -3 * HOUR))
        .await
        .unwrap();
    // Due 10 minutes ago: the computer woke up a little after the time.
    rig.scheduler
        .store()
        .add(&repeating_at("just-late", -10 * 60_000))
        .await
        .unwrap();

    rig.scheduler.restore_schedules_for_session("sess-a").await;
    advance(0).await;

    assert_eq!(
        rig.sent().len(),
        1,
        "at most the one that is within its grace"
    );
    assert_eq!(rig.entry("just-late").await["lastStatus"], "sent");

    let late = rig.entry("late").await;
    assert_eq!(late["lastStatus"], "missed");
    assert_eq!(
        late["lastRunAt"],
        iso_from_millis(START - 3 * HOUR),
        "shown at its due time"
    );
    assert_eq!(
        late["sendAt"],
        iso_from_millis(START + HOUR),
        "the next 09:00"
    );
    assert!(
        late.get("consecutiveFailures").is_none(),
        "a miss is not a failure"
    );
    let updates = rig.pushes("conn-1", MessageType::SCHEDULED_MESSAGE_UPDATED);
    assert!(!updates.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_repeating_message_whose_folder_is_not_known_waits_for_it_and_gives_up_when_its_grace_is_over(
) {
    let rig = bare_rig();
    rig.schedule(ScheduledMessage {
        working_dir: None,
        ..repeating("r1")
    })
    .await;

    advance(HOUR).await;
    // Due, folder unknown: still on time, so it is not moved on.
    let entry = rig.entry("r1").await;
    assert!(entry.get("lastStatus").is_none());
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR));
    assert_eq!(rig.scheduler.armed_count(), 1);

    // The grace of a daily message is two hours; the last look finds no folder.
    advance(2 * HOUR - 3_000).await;
    let entry = rig.entry("r1").await;
    assert_eq!(entry["lastStatus"], "noWindow");
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR + DAY));
    assert_eq!(rig.scheduler.armed_count(), 1);

    // A folder known afterwards does not bring back the run that was given up.
    rig.sender.knows_folder("sess-a", FOLDER);
    advance(10_000).await;
    assert!(rig.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_run_a_little_late_at_the_start_of_the_app_is_sent_once_its_folder_is_known() {
    // The app is started 10 minutes after 09:00, for a reservation an older release made.
    let rig = bare_rig();
    rig.scheduler
        .store()
        .add(&ScheduledMessage {
            working_dir: None,
            ..repeating_at("r1", -10 * 60_000)
        })
        .await
        .unwrap();
    rig.scheduler.restore_all_schedules().await;
    advance(0).await;

    let entry = rig.entry("r1").await;
    assert!(entry.get("lastStatus").is_none(), "the run is not lost");
    assert_eq!(entry["sendAt"], iso_from_millis(START - 10 * 60_000));

    rig.sender.knows_folder("sess-a", FOLDER);
    advance(NO_WINDOW_RETRY.as_millis() as i64).await;

    assert_eq!(rig.sent().len(), 1);
    let entry = rig.entry("r1").await;
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["workingDir"], FOLDER);
}

#[tokio::test(start_paused = true)]
async fn editing_the_text_of_a_repeating_message_while_its_run_is_out_does_not_send_it_twice() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(repeating("r1")).await;
    advance(HOUR).await;
    assert_eq!(rig.sent().len(), 1);

    // The text changes (the popover sends the repeat again, and no time).
    let patch = Patch {
        message: Some("edited".into()),
        repeat: Some(Some(serde_json::to_value(daily_at_nine()).unwrap())),
        ..Default::default()
    };
    assert!(rig
        .scheduler
        .edit_scheduled_message("sess-a", "r1", &patch)
        .await
        .unwrap());
    advance(10_000).await;
    assert_eq!(rig.sent().len(), 1, "the run is not sent again");

    // The chat's answer still settles that run, and the message is on its next run.
    rig.sender.answer(Ok(()));
    advance(0).await;
    let entry = rig.entry("r1").await;
    assert_eq!(entry["message"], "edited");
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR + DAY));
    assert_eq!(rig.scheduler.armed_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_repeating_run_out_while_the_window_reloads_is_sent_once_and_the_next_run_once() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(repeating("r1")).await;
    advance(HOUR).await;
    assert_eq!(rig.sent().len(), 1);

    // The page reloads before the chat answers; the new one asks for the list, which restores.
    rig.connections.remove("conn-1");
    rig.connections.add("conn-2");
    rig.sessions.subscribe("conn-2", "sess-a", None);
    rig.scheduler.restore_schedules_for_session("sess-a").await;
    advance(0).await;
    assert_eq!(rig.sent().len(), 1);

    rig.sender.answer(Ok(()));
    advance(0).await;
    assert_eq!(
        rig.entry("r1").await["sendAt"],
        iso_from_millis(START + HOUR + DAY)
    );

    advance(DAY).await;
    assert_eq!(rig.sent().len(), 2, "the next run starts one new turn");
}

#[tokio::test(start_paused = true)]
async fn a_repeating_message_whose_next_run_cannot_be_worked_out_is_paused_with_a_reason() {
    let rig = rig();
    let mut message = repeating("r1");
    if let Some(repeat) = &mut message.repeat {
        repeat.time_zone = "Nowhere/Land".into();
    }
    rig.scheduler.store().add(&message).await.unwrap();
    rig.scheduler.restore_all_schedules().await;
    advance(HOUR).await;
    assert_eq!(rig.sent().len(), 1);

    let entry = rig.entry("r1").await;
    assert_eq!(entry["paused"], true);
    assert_eq!(entry["pausedReason"], PAUSED_NO_NEXT_RUN);
    assert_eq!(rig.scheduler.armed_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn run_now_that_lands_while_the_hook_decides_is_not_sent_with_the_due_run() {
    let rig = rig();
    let (finish, finished) = oneshot::channel::<()>();
    let finished = Arc::new(Mutex::new(Some(finished)));
    rig.scheduler.register_hook(
        kind::USER_SCHEDULED,
        Arc::new(move |_| {
            let waiting = lock(&finished).take();
            Box::pin(async move {
                if let Some(waiting) = waiting {
                    let _ = waiting.await;
                }
                HookResult::proceed()
            })
        }),
    );
    rig.schedule(one_off("o1", HOUR)).await;
    advance(HOUR).await;
    rig.scheduler
        .run_scheduled_message("sess-a", "o1")
        .await
        .unwrap();
    assert_eq!(rig.sent().len(), 1);

    let _ = finish.send(());
    advance(10_000).await;
    assert_eq!(rig.sent().len(), 1, "only the manual run went out");
}

#[tokio::test(start_paused = true)]
async fn run_now_sends_a_repeating_message_without_moving_its_next_run() {
    let rig = rig();
    rig.schedule(repeating("r1")).await;
    advance(10 * 60_000).await;

    rig.scheduler
        .run_scheduled_message("sess-a", "r1")
        .await
        .unwrap();

    assert_eq!(rig.sent().len(), 1);
    let entry = rig.entry("r1").await;
    assert_eq!(
        entry["sendAt"],
        iso_from_millis(START + HOUR),
        "the next run stays"
    );
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(entry["lastRunAt"], iso_from_millis(START + 10 * 60_000));
    assert!(entry.get("delivery").is_none());
    assert_eq!(rig.scheduler.armed_count(), 1);

    // And the next run still comes.
    advance(50 * 60_000).await;
    assert_eq!(rig.sent().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn run_now_is_not_sent_twice_at_once() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(repeating("r1")).await;
    let first = rig.run_now("r1");
    advance(0).await;
    assert_eq!(rig.sent().len(), 1);
    let occurrence = rig.entry("r1").await["delivery"]["occurrence"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(occurrence.starts_with("now:"), "{occurrence}");

    let error = rig
        .scheduler
        .run_scheduled_message("sess-a", "r1")
        .await
        .unwrap_err();
    assert_eq!(error.0, "This message is being sent now.");

    rig.sender.answer(Ok(()));
    first.await.unwrap().unwrap();
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_comes_due_while_run_now_is_out_is_skipped_not_sent_twice() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(repeating("r1")).await;
    let manual = rig.run_now("r1");
    advance(0).await;
    assert_eq!(rig.sent().len(), 1);

    advance(HOUR).await;

    assert_eq!(rig.sent().len(), 1, "the due run is not sent");
    let entry = rig.entry("r1").await;
    assert_eq!(
        entry["sendAt"],
        iso_from_millis(START + HOUR + DAY),
        "moved on"
    );
    assert!(
        entry.get("lastStatus").is_none(),
        "the skip is not recorded"
    );

    // The manual run settles itself and arms the next run.
    rig.sender.answer(Ok(()));
    manual.await.unwrap().unwrap();
    let entry = rig.entry("r1").await;
    assert_eq!(entry["sendAt"], iso_from_millis(START + HOUR + DAY));
    assert_eq!(entry["lastStatus"], "sent");
    assert_eq!(rig.scheduler.armed_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn run_now_on_a_one_off_message_removes_it_when_it_was_sent() {
    let rig = rig();
    rig.schedule(one_off("r1", DAY)).await;

    rig.scheduler
        .run_scheduled_message("sess-a", "r1")
        .await
        .unwrap();

    assert!(rig.stored_ids("sess-a").await.is_empty());
    assert_eq!(rig.scheduler.armed_count(), 0);
    advance(2 * DAY).await;
    assert_eq!(rig.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_run_now_that_was_refused_leaves_a_one_off_message_waiting_for_its_time() {
    let rig = rig();
    rig.schedule(one_off("r1", DAY)).await;
    rig.sender.refuse(Some("busy"));

    let error = rig
        .scheduler
        .run_scheduled_message("sess-a", "r1")
        .await
        .unwrap_err();
    assert_eq!(error.0, "busy");

    assert_eq!(rig.stored_ids("sess-a").await, ["r1"]);
    assert!(rig.entry("r1").await.get("delivery").is_none());
    assert_eq!(rig.scheduler.armed_count(), 1);
    rig.sender.refuse(None);
    advance(DAY).await;
    assert_eq!(rig.sent().len(), 2, "and it is sent at its time");
    assert!(rig.stored_ids("sess-a").await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn run_now_says_why_it_could_not_send() {
    let rig = rig();
    rig.schedule(message("auto", DAY)).await;
    rig.schedule(ScheduledMessage {
        working_dir: None,
        ..one_off("r1", DAY)
    })
    .await;
    let error = |result: Result<(), StoreError>| result.unwrap_err().0;

    assert_eq!(
        error(rig.scheduler.run_scheduled_message("sess-a", "nope").await),
        "No such scheduled message."
    );
    assert_eq!(
        error(rig.scheduler.run_scheduled_message("sess-a", "auto").await),
        "Auto-resume runs on its own."
    );
    assert_eq!(
        error(rig.scheduler.run_scheduled_message("sess-a", "r1").await),
        "The chat's folder is not known yet. Open the chat, then try again."
    );
    assert!(rig.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_start_of_the_app_does_not_arm_a_paused_message() {
    let rig = rig();
    let paused = ScheduledMessage {
        paused: Some(true),
        paused_reason: Some(PAUSED_AFTER_FAILURES.into()),
        ..repeating("r1")
    };
    rig.scheduler.store().add(&paused).await.unwrap();
    rig.scheduler.store().add(&repeating("r2")).await.unwrap();

    rig.scheduler.restore_all_schedules().await;

    assert_eq!(rig.scheduler.armed_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_repeat_this_build_cannot_read_is_skipped_and_kept_in_the_file() {
    let rig = rig();
    std::fs::write(
        rig.scheduler.store().path(),
        r#"{"sess-a":[{"id":"r1","sessionId":"sess-a","sendAt":"2030-01-01T00:00:00.000Z","message":"m","kind":"USER_SCHEDULED","createdAt":"","repeat":{"frequency":"cron","expression":"* * * * *","timeZone":"UTC"}}]}"#,
    )
    .unwrap();

    rig.scheduler.restore_all_schedules().await;

    assert_eq!(rig.scheduler.armed_count(), 0);
    let raw = rig.scheduler.store().read_raw_for_session("sess-a").await;
    assert_eq!(raw.len(), 1);
    assert_eq!(raw[0]["repeat"]["frequency"], "cron");
}

#[tokio::test(start_paused = true)]
async fn editing_the_repeat_works_out_the_next_run_and_a_one_off_message_needs_its_time() {
    let rig = rig();
    rig.schedule(repeating("r1")).await;

    // A new repeat: the first matching time after now, whatever the window sent.
    let patch = Patch {
        send_at: Some("1999-01-01T00:00:00.000Z".into()),
        repeat: Some(Some(
            json!({ "frequency": "hourly", "minute": 30, "timeZone": "UTC" }),
        )),
        ..Patch::default()
    };
    rig.scheduler
        .edit_scheduled_message("sess-a", "r1", &patch)
        .await
        .unwrap();
    assert_eq!(
        rig.entry("r1").await["sendAt"],
        iso_from_millis(START + HOUR / 2)
    );
    assert_eq!(rig.entry("r1").await["repeat"]["frequency"], "hourly");

    // Back to a one-off message: its time is needed, and the repeat's bookkeeping goes.
    let no_time = Patch {
        repeat: Some(None),
        ..Patch::default()
    };
    assert!(rig
        .scheduler
        .edit_scheduled_message("sess-a", "r1", &no_time)
        .await
        .is_err());
    let to_one_off = Patch {
        send_at: Some(iso_from_millis(START + DAY)),
        repeat: Some(None),
        ..Patch::default()
    };
    rig.scheduler
        .edit_scheduled_message("sess-a", "r1", &to_one_off)
        .await
        .unwrap();
    let entry = rig.entry("r1").await;
    assert!(entry.get("repeat").is_none());
    assert_eq!(entry["sendAt"], iso_from_millis(START + DAY));

    // An auto-resume cannot be made to repeat.
    rig.schedule(message("auto", DAY)).await;
    let repeat = Patch {
        repeat: Some(Some(
            json!({ "frequency": "daily", "time": "09:00", "timeZone": "UTC" }),
        )),
        ..Patch::default()
    };
    let error = rig
        .scheduler
        .edit_scheduled_message("sess-a", "auto", &repeat)
        .await
        .unwrap_err();
    assert_eq!(error.0, "Only a message you schedule can repeat.");
}

#[tokio::test(start_paused = true)]
async fn editing_only_the_text_of_a_repeating_message_keeps_its_next_run() {
    let rig = rig();
    let mut message = repeating("r1");
    // Not what `next_after(now)` would say, as when an earlier run moved it on.
    message.send_at = iso_from_millis(START + DAY + HOUR);
    rig.schedule(message).await;

    let patch = Patch {
        message: Some("a new text".into()),
        repeat: Some(Some(
            json!({ "frequency": "daily", "time": "09:00", "timeZone": "UTC" }),
        )),
        ..Patch::default()
    };
    rig.scheduler
        .edit_scheduled_message("sess-a", "r1", &patch)
        .await
        .unwrap();

    let entry = rig.entry("r1").await;
    assert_eq!(entry["message"], "a new text");
    assert_eq!(entry["sendAt"], iso_from_millis(START + DAY + HOUR));
}

#[tokio::test(start_paused = true)]
async fn a_clock_moved_back_and_forth_neither_sends_a_repeating_run_early_nor_twice() {
    let rig = rig();
    rig.schedule(repeating("r1")).await;

    // The date is set back half an hour just before the run: it is not sent early.
    rig.clock.skew(-30 * 60_000);
    advance(HOUR).await;
    assert!(rig.sent().is_empty());

    // And it is sent once when its time comes by the clock.
    advance(30 * 60_000).await;
    assert_eq!(rig.sent().len(), 1);
    assert_eq!(
        rig.entry("r1").await["sendAt"],
        iso_from_millis(START + HOUR + DAY)
    );

    // The date is set forward by two days: the run is long past its grace, so it is missed, not
    // sent; and nothing was sent a second time.
    rig.clock.skew(2 * DAY);
    advance(DAY).await;
    assert_eq!(rig.sent().len(), 1);
    assert_eq!(rig.entry("r1").await["lastStatus"], "missed");
    assert_eq!(rig.scheduler.armed_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_one_off_message_whose_time_comes_while_run_now_is_out_is_not_sent_twice() {
    let rig = rig();
    rig.sender.block();
    rig.schedule(one_off("o1", HOUR)).await;
    let manual = rig.run_now("o1");
    advance(0).await;
    assert_eq!(rig.sent().len(), 1);

    advance(HOUR).await;

    assert_eq!(rig.sent().len(), 1, "the timer sends nothing as well");
    assert_eq!(rig.scheduler.armed_count(), 0, "and it is dropped");
    assert_eq!(rig.stored_ids("sess-a").await, ["o1"]);

    // The manual run settles it.
    rig.sender.answer(Ok(()));
    manual.await.unwrap().unwrap();
    assert!(rig.stored_ids("sess-a").await.is_empty());
}
