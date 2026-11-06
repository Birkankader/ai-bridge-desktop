//! Small failures that must not end a built-in agent's turn: a disk that refuses the journal, an
//! approval that went stale behind its card, a command whose output or end cannot be read. Also the
//! plan document and the reminder behind a request's history.
use super::*;

fn journal_pushes(rig: &TestRig) -> Vec<Value> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|sent| sent.kind == MessageType::NATIVE_JOURNAL_STATUS.as_str())
        .filter_map(|sent| sent.payload)
        .collect()
}

async fn wait_holding(rig: &TestRig) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !journal_pushes(rig)
            .iter()
            .any(|push| push["holding"] == true)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the windows were told that the journal waits for the disk");
}

fn event_seqs_run_without_a_gap(records: &[Value]) {
    for (index, record) in records.iter().enumerate() {
        assert_eq!(record["seq"], json!(index as u64 + 1), "{records:?}");
    }
}

fn tool_result<'a>(records: &'a [Value], id: &str) -> &'a Value {
    let found = records
        .iter()
        .filter(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == id
        })
        .collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "{records:?}");
    &found[0]["event"]
}

fn tool_message(request: &Value, id: &str) -> String {
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == id)
        .unwrap_or_else(|| panic!("no result for {id}: {request}"))["content"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn a_disk_that_refuses_the_journal_holds_the_action_and_the_turn_goes_on_when_it_works() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "write",
            "write_file",
            json!({"path":"made.txt","content":"new"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("journal-refused");
    let session = "journal-refused";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "write it");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let marker = rig
        .services
        .native
        .store
        .directory(&cwd, session)
        .unwrap()
        .join(".fail-journal-write");
    // The first refused write leaves half a line behind, as a full disk does.
    std::fs::write(&marker, "partial").unwrap();
    answer(&rig.services.native, &permission, true).unwrap();
    wait_holding(&rig).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let made = std::path::Path::new(&cwd).join("made.txt");
    assert!(
        !made.exists(),
        "an action runs only once its intent is on disk"
    );
    assert!(rig.services.native.active(session));
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);

    std::fs::remove_file(&marker).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read_to_string(&made).unwrap(), "new");
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);

    // Nothing lost and nothing written twice, and the file reads back as one valid journal.
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    event_seqs_run_without_a_gap(&records);
    assert_eq!(tool_result(&records, "write")["isError"], false);
    let ended = records
        .iter()
        .filter(|record| record["event"]["type"] == "turn_ended")
        .collect::<Vec<_>>();
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0]["event"]["status"], "completed");
    assert_eq!(
        journal_pushes(&rig).last().unwrap()["holding"],
        false,
        "the notice goes away"
    );
    let reopened = rig.services.native.store.open(&cwd, session).unwrap();
    assert!(!reopened.holding());
    assert_eq!(
        reopened.records.last().unwrap()["seq"],
        records.last().unwrap()["seq"]
    );
}

#[tokio::test]
async fn a_turn_does_not_say_it_ended_while_what_it_said_waits_for_the_disk() {
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("journal-end");
    let session = "journal-end";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .store
        .ensure_root(&cwd, session)
        .unwrap();
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join(".fail-journal-write");
    std::fs::write(&marker, "").unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "say done");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    tokio::time::timeout(Duration::from_secs(30), async {
        while gateway.requests.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    wait_holding(&rig).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !events(&rig)
            .iter()
            .any(|event| event["event"]["type"] == "turn_ended"),
        "the end is not said while the reply is only in memory"
    );
    assert!(rig.services.native.active(session));
    std::fs::remove_file(&marker).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    event_seqs_run_without_a_gap(&records);
    assert_eq!(
        records
            .iter()
            .filter(|record| record["event"]["type"] == "turn_ended")
            .count(),
        1
    );
    assert_eq!(journal_pushes(&rig).last().unwrap()["holding"], false);
}

#[tokio::test]
async fn stop_while_the_disk_refuses_runs_nothing_and_the_records_come_back_at_the_next_open() {
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "write",
        "write_file",
        json!({"path":"made.txt","content":"new"}),
    )])])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("journal-stop");
    let session = "journal-stop";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "write it");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    let marker = dir.join(".fail-journal-write");
    std::fs::write(&marker, "").unwrap();
    answer(&rig.services.native, &permission, true).unwrap();
    wait_holding(&rig).await;
    assert!(rig.services.native.stop(session));
    let result = tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap();
    assert!(result.is_err());
    assert!(!std::path::Path::new(&cwd).join("made.txt").exists());
    // The line does not go away as if everything were saved: it says what the stop left held.
    let last = journal_pushes(&rig).last().cloned().unwrap();
    assert_eq!(last["holding"], true, "{last}");
    assert_eq!(last["stopped"], true, "{last}");
    assert!(last["records"].as_u64().unwrap() >= 1);

    tokio::time::timeout(Duration::from_secs(10), async {
        while !dir.join("journal.held.jsonl").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("what was held went to its own file when the journal closed");
    let on_disk = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!on_disk
        .iter()
        .any(|record| record["event"]["type"] == "turn_ended"));

    std::fs::remove_file(&marker).unwrap();
    let reopened = rig.services.native.store.open(&cwd, session).unwrap();
    assert!(!reopened.holding());
    drop(reopened);
    assert!(!dir.join("journal.held.jsonl").exists());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    event_seqs_run_without_a_gap(&records);
    assert_eq!(tool_result(&records, "write")["outcome"], "not_started");
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "turn_ended"
            && record["event"]["status"] == "cancelled"));
}

#[tokio::test]
async fn an_approval_made_stale_by_plan_mode_comes_back_to_the_model() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "write",
            "write_file",
            json!({"path":"made.txt","content":"new"}),
        )]),
        Reply::final_text("I will stay read-only"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("stale-plan");
    let session = "stale-plan";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "write it");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    assert!(rig.services.native.set_mode(session, "plan"));
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!std::path::Path::new(&cwd).join("made.txt").exists());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = tool_result(&records, "write");
    assert_eq!(result["outcome"], "not_started");
    assert_eq!(result["isError"], true);
    assert_eq!(result["content"]["mode"], "plan");
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "tool_intent"));
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(tool_message(&requests[1], "write").contains("moved to plan mode"));
}

#[tokio::test]
async fn an_approval_made_stale_by_a_moved_folder_comes_back_to_the_model() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "write",
            "write_file",
            json!({"path":"made.txt","content":"new"}),
        )]),
        Reply::final_text("the folder is gone"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("stale-root");
    let session = "stale-root";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "write it");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let moved = format!("{cwd}-moved");
    std::fs::rename(&cwd, &moved).unwrap();
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!std::path::Path::new(&moved).join("made.txt").exists());
    std::fs::rename(&moved, &cwd).unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = tool_result(&records, "write");
    assert_eq!(result["outcome"], "not_started");
    assert!(result["content"]["approvedRoots"].is_array());
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_command_whose_output_cannot_be_read_keeps_what_arrived_and_the_turn() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "cmd",
            "run_command",
            json!({"command":"echo before-the-failure"}),
        )]),
        Reply::final_text("inspected"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("pipe-failure");
    let session = "pipe-failure";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "run");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    let output = rig
        .services
        .native
        .store
        .directory(&cwd, session)
        .unwrap()
        .join("output");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join(".fail-command-capture"), "").unwrap();
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = tool_result(&records, "cmd");
    assert_eq!(result["content"]["outputIncomplete"], true, "{result}");
    assert!(
        result["content"]["stdout"]
            .as_str()
            .unwrap()
            .contains("before-the-failure"),
        "{result}"
    );
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let told = tool_message(&requests[1], "cmd");
    assert!(
        told.contains("Reading this command's output failed"),
        "{told}"
    );
    assert!(told.contains("before-the-failure"), "{told}");
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "turn_ended" && record["event"]["status"] == "completed"
    }));
}

fn plan_turn(session: &str, cwd: &str, text: &str) -> Turn {
    Turn {
        mode: Some("plan".into()),
        ..turn(session, cwd, text)
    }
}

fn tool_names(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned))
        .collect()
}

fn reminders(request: &Value) -> Vec<(usize, String)> {
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(index, message)| {
            let text = message["content"].as_str()?;
            text.starts_with("Reminder from the app")
                .then(|| (index, text.to_owned()))
        })
        .collect()
}

/// The part of a request a provider caches: what comes before the first turn of the history.
fn prefix(request: &Value) -> Vec<Value> {
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .take_while(|message| message["role"] == "system")
        .cloned()
        .collect()
}

#[tokio::test]
async fn a_plan_written_in_plan_mode_is_kept_and_read_back_after_a_restart() {
    let text = "# The plan\n\nFirst this, then that.\n";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("save", "write_plan", json!({"content":text}))]),
        Reply::tools(vec![(
            "steps",
            "update_plan",
            json!({"steps":[{"step":"First this","status":"in_progress"},{"step":"Then that","status":"pending"},{"step":"Old","status":"done"}]}),
        )]),
        Reply::final_text("planned"),
        Reply::tools(vec![("read", "read_plan", json!({}))]),
        Reply::final_text("read back"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("plan-file");
    let session = "plan-file";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(plan_turn(session, &cwd, "plan it"), "task")
        .await
        .unwrap();
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("plan.md")).unwrap(), text);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "permission_requested"));
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "plan_saved"));
    {
        let requests = gateway.requests.lock().unwrap();
        let names = tool_names(&requests[0]);
        for name in ["write_plan", "read_plan", "update_plan"] {
            assert!(names.iter().any(|tool| tool == name), "{names:?}");
        }
        assert!(!names.iter().any(|tool| tool == "write_file"), "{names:?}");

        // The reminder is in the tail of the request and the cached part of it does not move.
        assert!(reminders(&requests[0]).is_empty());
        let shown = reminders(&requests[2]);
        assert_eq!(shown.len(), 1, "{:?}", requests[2]);
        assert!(shown[0].1.contains("[~] First this"), "{}", shown[0].1);
        assert!(shown[0].1.contains("[ ] Then that"), "{}", shown[0].1);
        assert!(!shown[0].1.contains("Old"), "{}", shown[0].1);
        let last_history = requests[2]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .rposition(|message| message["role"] != "system")
            .unwrap();
        assert!(shown[0].0 > last_history);
        assert_eq!(prefix(&requests[0]), prefix(&requests[2]));
    }

    // A new runtime on the same files, as after a restart.
    let restarted = reload(&rig);
    restarted
        .execute(turn(session, &cwd, "what was the plan?"), "task-2")
        .await
        .unwrap();
    let records = restarted.store.read(&cwd, session).unwrap();
    assert_eq!(tool_result(&records, "read")["content"]["content"], text);
    let requests = gateway.requests.lock().unwrap();
    assert!(tool_message(requests.last().unwrap(), "read").contains("First this, then that."));
}

#[tokio::test]
async fn a_summary_does_not_lose_the_plan_and_the_reminder_names_it() {
    let text = "# Long plan\n";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("save", "write_plan", json!({"content":text}))]),
        Reply::final_text("saved"),
        Reply::error(400, OVERFLOW_BODY),
        Reply::final_text("Goal: SUMMARY TEXT"),
        Reply::final_text("after the summary"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("plan-summary");
    let session = "plan-summary";
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    let native = rig.services.native.clone();
    native
        .execute(turn(session, &cwd, "save a plan"), "task")
        .await
        .unwrap();
    native
        .execute(turn(session, &cwd, "go on"), "task-2")
        .await
        .unwrap();
    let dir = native.store.directory(&cwd, session).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("plan.md")).unwrap(), text);
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 5, "{requests:?}");
    assert!(reminders(&requests[1]).is_empty());
    let shown = reminders(&requests[4]);
    assert_eq!(shown.len(), 1, "{:?}", requests[4]);
    assert!(shown[0].1.contains("read_plan"), "{}", shown[0].1);
}

#[tokio::test]
async fn a_chat_with_a_queued_message_is_reminded_of_it() {
    use crate::tasks::limiter::{PendingMessage, TurnRequest, UserTurn, Work};
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("queued-reminder");
    let session = "queued-reminder";
    configure(&rig, &gateway, session, &cwd);
    let limiter = rig.services.tasks.limiter().clone();
    limiter.set_limit(1).unwrap();
    // Something else holds the one slot, so the message stays queued.
    let (release, hold) = tokio::sync::oneshot::channel::<()>();
    limiter
        .enqueue(TurnRequest::new(
            "other",
            cwd.clone(),
            Work::new(move |_| async move {
                let _ = hold.await;
                Ok(true)
            }),
            |_| {},
        ))
        .unwrap();
    limiter
        .enqueue_user(
            TurnRequest::new(
                session,
                cwd.clone(),
                Work::new(|_| async { Ok(true) }),
                |_| {},
            ),
            UserTurn {
                user_message_id: "queued".into(),
                steering: None,
                message: Some(PendingMessage::new(
                    crate::tasks::types::QueuedPrompt {
                        content: "and one more thing".into(),
                        ..Default::default()
                    },
                    || {},
                )),
            },
        )
        .unwrap();
    assert_eq!(limiter.queued_messages(session).len(), 1);
    rig.services
        .native
        .execute(turn(session, &cwd, "work"), "task")
        .await
        .unwrap();
    let _ = release.send(());
    let requests = gateway.requests.lock().unwrap();
    let shown = reminders(&requests[0]);
    assert_eq!(shown.len(), 1, "{:?}", requests[0]);
    assert!(shown[0].1.contains("1 message(s)"), "{}", shown[0].1);
    // The count is what it says; the text of the message stays where the user can still edit it.
    assert!(!shown[0].1.contains("and one more thing"), "{}", shown[0].1);
}
