//! The queue files of the built-in chats: what is written, what a restart holds, and what the
//! shutdown and a restart of the core leave on disk.

use super::*;
use crate::services::{AppInfo, Services};
use crate::tasks::{PendingMessage, RuntimeTask, TurnRequest, UserTurn, Work};
use crate::testing::TestRig;

const SESSION: &str = "chat-1";

fn queue_path(rig: &TestRig, cwd: &str, session: &str) -> PathBuf {
    rig.services
        .native
        .store
        .directory(cwd, session)
        .unwrap()
        .join(QUEUE_FILE)
}

fn chat(rig: &TestRig, name: &str) -> String {
    let cwd = rig.project_dir(name);
    rig.services
        .native
        .store
        .ensure_root(&cwd, SESSION)
        .unwrap();
    cwd
}

/// A send the way `admit_native` makes one: tracked, then queued. The first one of a chat starts
/// (and holds the slot until it is released); the rest wait.
fn send(
    rig: &TestRig,
    cwd: &str,
    id: &str,
    prompt: QueuedPrompt,
    goal: Option<&str>,
) -> RuntimeTask {
    rig.services.native_queue.track(cwd, SESSION, id, goal);
    rig.services
        .tasks
        .limiter()
        .enqueue_user(
            TurnRequest::new(SESSION, cwd, Work::new(|_| async { Ok(true) }), |_| {}),
            UserTurn {
                user_message_id: id.into(),
                steering: None,
                message: Some(PendingMessage::new(prompt, || {})),
            },
        )
        .unwrap()
}

fn text(content: &str) -> QueuedPrompt {
    QueuedPrompt {
        content: content.into(),
        ..Default::default()
    }
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["userMessageId"].as_str().unwrap().to_owned())
        .collect()
}

/// Services over the rig's home, the way the next run builds them.
fn next_run(rig: &TestRig) -> Arc<Services> {
    Services::with_user_env(
        rig.paths.clone(),
        rig.host.clone(),
        rig.sink.clone(),
        AppInfo {
            version: "0.0.0-test".into(),
            client_info: "AI Bridge Desktop (test)".into(),
        },
        crate::chat::ChatConfig::default(),
        Arc::new(crate::user_env::UserEnv::unsupported()),
    )
}

async fn queue_three(rig: &TestRig, cwd: &str) {
    let attachment = json!({ "type": "file", "fileName": "B.ts", "extra": { "kept": [1, 2] } });
    let first = send(rig, cwd, "a", text("A"), None);
    send(
        rig,
        cwd,
        "b",
        QueuedPrompt {
            content: "B".into(),
            attachments: Some(vec![attachment]),
            input_mode: Some("acceptEdits".into()),
            model: Some("m".into()),
        },
        None,
    );
    send(rig, cwd, "c", text("C"), Some("tests pass"));
    rig.services.native_queue.ready().await;
    // A starting message still belongs in the queue file until its work actually runs.
    let limiter = rig.services.tasks.limiter();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if limiter.snapshot().tasks.iter().any(|task| {
                task.id == first.id && task.state == crate::tasks::RuntimeTaskState::Running
            }) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the first turn started");
}

#[tokio::test]
async fn the_waiting_list_is_written_as_the_queue_changes_and_removed_when_it_is_empty() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();

    let document = read(&path);
    assert_eq!(document["version"], 1);
    assert_eq!(ids(&document["waiting"]), ["b", "c"]);
    assert!(document["held"].as_array().unwrap().is_empty());
    // The prompt is what the window sent, attachments untouched; the goal rides along.
    assert_eq!(
        document["waiting"][0]["prompt"]["attachments"][0]["extra"]["kept"],
        json!([1, 2])
    );
    assert_eq!(document["waiting"][0]["prompt"]["inputMode"], "acceptEdits");
    assert_eq!(document["waiting"][0]["prompt"]["model"], "m");
    assert!(document["waiting"][0].get("goal").is_none());
    assert_eq!(document["waiting"][1]["goal"], "tests pass");
    assert!(document["waiting"][1]["queuedAt"].as_str().is_some());

    // An edit is what is kept.
    let b = rig.services.tasks.limiter().queued_messages(SESSION)[0].clone();
    assert_eq!(b.user_message_id, "b");
    let task = rig
        .services
        .tasks
        .limiter()
        .snapshot()
        .tasks
        .into_iter()
        .find(|t| t.user_message_id.as_deref() == Some("b"))
        .unwrap();
    rig.services
        .tasks
        .limiter()
        .update_queued(&task.id, "B edited".into())
        .unwrap();
    rig.services.native_queue.flush();
    assert_eq!(read(&path)["waiting"][0]["prompt"]["content"], "B edited");

    // A message that is starting stays in the file: its journal record does not exist yet.
    rig.services
        .tasks
        .limiter()
        .release(SESSION, crate::tasks::Outcome::Completed, None);
    rig.services.native_queue.flush();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
    // Its turn being named is not enough: the journal does not hold it yet.
    rig.services
        .tasks
        .limiter()
        .set_native(
            SESSION,
            &task.id,
            crate::tasks::types::NativeTaskRelationship {
                runtime_id: "native".into(),
                root_session_id: SESSION.into(),
                root_run_id: "run".into(),
                native_task_id: None,
                pending_permission_count: Some(0),
            },
            None,
        )
        .unwrap();
    rig.services.native_queue.flush();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
    // It leaves once its `turn_started` record is on disk.
    rig.services
        .tasks
        .limiter()
        .message_journaled(SESSION, &task.id);
    rig.services.native_queue.flush();
    assert_eq!(ids(&read(&path)["waiting"]), ["c"]);

    // Nothing waits any more: the file is gone.
    let c = rig
        .services
        .tasks
        .limiter()
        .snapshot()
        .tasks
        .into_iter()
        .find(|t| t.user_message_id.as_deref() == Some("c"))
        .unwrap();
    assert!(rig.services.tasks.limiter().cancel_queued(&c.id));
    rig.services.native_queue.flush();
    assert!(!path.exists());
}

#[tokio::test]
async fn an_unchanged_queue_is_not_written_again() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    assert!(path.exists());
    // Taken away behind the keeper's back, it is not written back while nothing changed.
    std::fs::remove_file(&path).unwrap();
    rig.services.native_queue.flush();
    rig.services.native_queue.flush();
    assert!(!path.exists());
    // A change is.
    send(&rig, &cwd, "d", text("D"), None);
    rig.services.native_queue.flush();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c", "d"]);
}

#[tokio::test]
async fn the_writer_follows_the_queue_without_being_asked() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !path.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the writer wrote the file");
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
}

#[tokio::test]
async fn a_restart_holds_what_waited_and_keeps_every_attachment_as_sent() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    let before = read(&path);
    // The first run is over: the next one reads the file.
    let next = next_run(&rig);
    next.native_queue.ready().await;
    let held = next.native_queue.held_messages(SESSION);
    assert_eq!(
        held.iter()
            .map(|m| m["userMessageId"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["b", "c"]
    );
    assert_eq!(held[0]["content"], "B");
    assert_eq!(held[0]["sessionId"], SESSION);
    assert_eq!(
        held[0]["attachments"],
        before["waiting"][0]["prompt"]["attachments"]
    );
    assert_eq!(held[1]["goal"], "tests pass");
    assert!(held[1]["heldAt"].as_str().is_some());
    assert!(held[1]["queuedAt"].as_str().is_some());
    // Nothing waits in the new run's queue: nothing is sent by itself.
    assert!(next.tasks.limiter().queued_messages(SESSION).is_empty());
    let after = read(&path);
    assert!(after["waiting"].as_array().unwrap().is_empty());
    assert_eq!(ids(&after["held"]), ["b", "c"]);
    assert_eq!(after["held"][0]["prompt"], before["waiting"][0]["prompt"]);

    // A second restart keeps them, the old ones first.
    let again = next_run(&rig);
    again.native_queue.ready().await;
    assert_eq!(again.native_queue.held_messages(SESSION).len(), 2);
}

#[tokio::test]
async fn held_messages_are_released_one_by_one_and_the_views_are_told() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    let next = next_run(&rig);
    next.native_queue.ready().await;
    next.connections.add("window");
    next.sessions.subscribe("window", SESSION, Some(&cwd));
    assert!(!next.native_queue.release_held(SESSION, "nope"));
    assert!(next.native_queue.release_held(SESSION, "b"));
    assert_eq!(ids(&read(&path)["held"]), ["c"]);
    let pushed: Vec<_> = rig
        .sink
        .sent_to("window")
        .into_iter()
        .filter(|e| e.kind == "NATIVE_HELD_MESSAGES")
        .collect();
    assert_eq!(pushed.len(), 1);
    let payload = pushed[0].payload.clone().unwrap();
    assert_eq!(payload["sessionId"], SESSION);
    assert_eq!(payload["heldMessages"].as_array().unwrap().len(), 1);
    assert!(next.native_queue.release_held(SESSION, "c"));
    assert!(!path.exists());
    assert!(next.native_queue.held_messages(SESSION).is_empty());
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_kept_as_bad_and_the_chat_has_no_held_messages() {
    for (name, bytes) in [
        ("garbage", b"{ not json".to_vec()),
        (
            "newer version",
            br#"{"version":2,"waiting":[],"held":[]}"#.to_vec(),
        ),
        (
            "an entry without a prompt",
            br#"{"version":1,"waiting":[{"userMessageId":"x"}],"held":[]}"#.to_vec(),
        ),
    ] {
        let rig = TestRig::new();
        let cwd = chat(&rig, "p");
        let path = queue_path(&rig, &cwd, SESSION);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        // An older set-aside file is replaced.
        std::fs::write(path.with_file_name(BAD_FILE), b"older").unwrap();
        let next = next_run(&rig);
        next.native_queue.ready().await;
        assert!(
            next.native_queue.held_messages(SESSION).is_empty(),
            "{name}"
        );
        assert!(!path.exists(), "{name}");
        assert_eq!(
            std::fs::read(path.with_file_name(BAD_FILE)).unwrap(),
            bytes,
            "{name}"
        );
    }
}

#[test]
fn one_message_over_the_entry_cap_and_everything_over_the_file_cap_is_left_out() {
    let entry = |id: &str, size: usize| json!({ "userMessageId": id, "prompt": { "content": "x".repeat(size) } });
    let kept = |bytes: Vec<u8>| -> Vec<String> {
        let document: Value = serde_json::from_slice(&bytes).unwrap();
        ids(&document["waiting"])
    };
    let mib = 1024 * 1024;
    // An entry of more than 32 MiB is not kept; the small one beside it is.
    let waiting = [entry("huge", 33 * mib), entry("small", 10)];
    assert_eq!(kept(serialize("s", &waiting, &[]).unwrap()), ["small"]);
    // Nothing to keep: no file.
    assert!(serialize("s", &[entry("huge", 33 * mib)], &[]).is_none());
    assert!(serialize("s", &[], &[]).is_none());
    // The file stops taking messages at 64 MiB: two of 30 MiB fit, the third and later do not.
    let waiting = [
        entry("1", 30 * mib),
        entry("2", 30 * mib),
        entry("3", 30 * mib),
        entry("4", 10),
    ];
    assert_eq!(kept(serialize("s", &waiting, &[]).unwrap()), ["1", "2"]);
}

#[tokio::test]
async fn the_shutdown_writes_the_waiting_list_before_the_queue_is_cancelled() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    // Not written yet: only the shutdown's own flush puts it down.
    rig.services.native_queue.flush_and_close();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
    // The cancellations of the shutdown erase nothing.
    rig.services.tasks.limiter().shutdown();
    rig.services.native_queue.flush();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
    // And the next run holds them.
    let next = next_run(&rig);
    next.native_queue.ready().await;
    assert_eq!(next.native_queue.held_messages(SESSION).len(), 2);
}

#[tokio::test]
async fn services_shutdown_flushes_the_queue_first() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.shutdown();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
}

#[tokio::test]
async fn a_restart_of_the_core_holds_what_waited_before_the_queues_are_cancelled() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    rig.services.native_queue.hold_all();
    rig.services.tasks.limiter().cancel_all_sessions();
    rig.services.native_queue.flush();
    let document = read(&path);
    assert!(document["waiting"].as_array().unwrap().is_empty());
    assert_eq!(ids(&document["held"]), ["b", "c"]);
    let held = rig.services.native_queue.held_messages(SESSION);
    assert_eq!(held.len(), 2);
    assert!(held[0]["heldAt"].as_str().is_some());
    // The same run sends one of them again: it leaves the file.
    assert!(rig.services.native_queue.release_held(SESSION, "b"));
    assert_eq!(ids(&read(&path)["held"]), ["c"]);
}

#[tokio::test]
async fn a_deleted_chat_is_forgotten() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    let next = next_run(&rig);
    next.native_queue.ready().await;
    assert_eq!(next.native_queue.held_messages(SESSION).len(), 2);
    next.native_queue.forget(SESSION);
    assert!(next.native_queue.held_messages(SESSION).is_empty());
}

#[tokio::test]
async fn a_forgotten_chat_is_not_written_back_after_its_folder_is_gone() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    let next = next_run(&rig);
    next.native_queue.ready().await;
    assert_eq!(next.native_queue.held_messages(SESSION).len(), 2);
    let path = queue_path(&rig, &cwd, SESSION);
    // A delete forgets the chat before it removes the folder, and no later pass recreates it.
    next.native_queue.forget(SESSION);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    next.native_queue.flush();
    assert!(!path.parent().unwrap().exists());
}

fn started_line(seq: u64, id: &str) -> String {
    format!(
        "{}\n",
        json!({"schemaVersion":1,"runtimeId":"native","sessionId":SESSION,"runId":"r","seq":seq,
               "timestamp":"2026-11-06T10:00:00.000Z",
               "event":{"type":"turn_started","messageId":id,"content":"x","attachments":[]}})
    )
}

#[tokio::test]
async fn a_message_the_journal_already_holds_is_not_held_again_after_a_crash() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    assert_eq!(ids(&read(&path)["waiting"]), ["b", "c"]);
    // The process died after `b`'s turn wrote `turn_started` and before the queue let go of it;
    // `c`'s record is among those a closing journal set aside. A line that does not parse is
    // passed over.
    std::fs::write(
        path.with_file_name("journal.jsonl"),
        format!("{}not a record {{\n", started_line(1, "b")),
    )
    .unwrap();
    std::fs::write(
        path.with_file_name("journal.held.jsonl"),
        started_line(2, "c"),
    )
    .unwrap();
    let next = next_run(&rig);
    next.native_queue.ready().await;
    assert!(next.native_queue.held_messages(SESSION).is_empty());
    assert!(!path.exists());
}

#[tokio::test]
async fn a_message_whose_turn_never_reached_the_disk_is_held_exactly_once() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    queue_three(&rig, &cwd).await;
    rig.services.native_queue.flush();
    std::fs::write(path.with_file_name("journal.jsonl"), started_line(1, "b")).unwrap();
    let next = next_run(&rig);
    next.native_queue.ready().await;
    let held = next.native_queue.held_messages(SESSION);
    assert_eq!(
        held.iter()
            .map(|m| m["userMessageId"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["c"]
    );
    assert_eq!(ids(&read(&path)["held"]), ["c"]);
    // A second start holds it once still.
    let again = next_run(&rig);
    again.native_queue.ready().await;
    assert_eq!(again.native_queue.held_messages(SESSION).len(), 1);
}

#[tokio::test]
async fn a_queue_file_the_disk_refuses_refuses_the_send() {
    let rig = TestRig::new();
    let cwd = chat(&rig, "p");
    let path = queue_path(&rig, &cwd, SESSION);
    rig.services.native_queue.ready().await;
    // A folder where the file goes: the write cannot replace it.
    std::fs::create_dir_all(&path).unwrap();
    rig.services.native_queue.track(&cwd, SESSION, "a", None);
    rig.services
        .tasks
        .limiter()
        .enqueue_user(
            TurnRequest::new(
                SESSION,
                &cwd,
                Work::new(|_| std::future::pending::<Result<bool, crate::tasks::WorkError>>()),
                |_| {},
            ),
            UserTurn {
                user_message_id: "a".into(),
                steering: None,
                message: Some(PendingMessage::new(text("A"), || {})),
            },
        )
        .unwrap();
    let error = rig
        .services
        .native_queue
        .save_admitted(SESSION)
        .unwrap_err();
    assert!(
        error.starts_with("The message could not be saved"),
        "{error}"
    );
    std::fs::remove_dir(&path).unwrap();
    rig.services.native_queue.save_admitted(SESSION).unwrap();
    assert_eq!(ids(&read(&path)["waiting"]), ["a"]);
}
