//! Regenerating or editing the last message over the loopback gateway: the real `SEND_MESSAGE` handler
//! takes the last turn back with one `turn_withdrawn` record and starts an ordinary new turn.
use super::*;

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

async fn rig_with(replies: Vec<Reply>, name: &str) -> (Gateway, TestRig, String) {
    let gateway = Gateway::new(replies).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir(name);
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("native"))
        .await;
    // A save writes every default into the file, and a title request or a suggested next message
    // would take a reply of the gateway's script.
    rig.services
        .settings
        .save_setting_to_file("generateChatTitles", &json!(false))
        .await;
    rig.services
        .settings
        .save_setting_to_file("promptSuggestionEnabled", &json!(false))
        .await;
    rig.services
        .native
        .config
        .update(
            &json!({"endpoint":gateway.endpoint,"model":"fixture","apiKey":"mock-native-secret","embeddingModel":null}),
        )
        .unwrap();
    rig.services.connections.add("native-window");
    (gateway, rig, cwd)
}

/// The answer to one `SEND_MESSAGE` as the window gets it.
async fn send(
    rig: &TestRig,
    cwd: &str,
    session: &str,
    content: &str,
    id: &str,
    extra: Value,
) -> Value {
    let mut payload =
        json!({"workingDir":cwd,"sessionId":session,"content":content,"userMessageId":id});
    for (key, value) in extra.as_object().into_iter().flatten() {
        payload[key] = value.clone();
    }
    let request = format!("request-{id}");
    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope("SEND_MESSAGE", Some(&request), payload),
        )
        .await;
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .rev()
        .find(|e| {
            e.kind == "ACK"
                && e.payload
                    .as_ref()
                    .is_some_and(|payload| payload["requestId"] == json!(request))
        })
        .and_then(|e| e.payload)
        .expect("the send is answered")
}

async fn idle(rig: &TestRig, session: &str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while rig.services.native.active(session) || rig.services.tasks.limiter().has_task(session)
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the chat never went idle");
}

async fn turns_done(rig: &TestRig, cwd: &str, session: &str, count: usize) {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let ended = rig
                .services
                .native
                .store
                .read(cwd, session)
                .map(|records| {
                    records
                        .iter()
                        .filter(|r| r["event"]["type"] == "turn_ended")
                        .count()
                })
                .unwrap_or(0);
            if ended >= count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the turns never ended");
    idle(rig, session).await;
}

fn journal(rig: &TestRig, cwd: &str, session: &str) -> Vec<Value> {
    rig.services.native.store.read(cwd, session).unwrap()
}
fn of_type<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|r| r["event"]["type"] == kind)
        .collect()
}

#[tokio::test]
async fn regenerate_withdraws_the_last_turn_and_sends_the_message_as_a_new_turn() {
    let (gateway, rig, cwd) = rig_with(
        vec![
            Reply::final_text("reply to the first"),
            Reply::final_text("a bad reply to the second"),
            Reply::final_text("a better reply"),
        ],
        "withdraw-regenerate",
    )
    .await;
    let session = "withdraw-regenerate";
    let first = send(&rig, &cwd, session, "first question", "send-1", json!({})).await;
    assert_ne!(first["status"], "error", "{first}");
    turns_done(&rig, &cwd, session, 1).await;
    send(&rig, &cwd, session, "second question", "send-2", json!({})).await;
    turns_done(&rig, &cwd, session, 2).await;

    let ack = send(
        &rig,
        &cwd,
        session,
        "second question",
        "send-3",
        json!({"withdrawMessageId":"send-2"}),
    )
    .await;
    assert_ne!(ack["status"], "error", "{ack}");
    turns_done(&rig, &cwd, session, 3).await;

    let records = journal(&rig, &cwd, session);
    let starts = of_type(&records, "turn_started");
    assert_eq!(starts.len(), 3);
    let second = starts[1];
    let again = starts[2];
    // One run, one message: the new turn is a new run with a new message id, and nothing was edited.
    assert_eq!(again["event"]["messageId"], "send-3");
    assert_eq!(again["event"]["content"], "second question");
    assert_ne!(again["runId"], second["runId"]);
    let withdrawn = of_type(&records, "turn_withdrawn");
    assert_eq!(withdrawn.len(), 1);
    assert_eq!(withdrawn[0]["event"]["messageId"], "send-2");
    assert_eq!(withdrawn[0]["event"]["withdrawnRunId"], second["runId"]);
    assert_eq!(withdrawn[0]["event"]["reason"], "regenerate");
    // Written after the withdrawn turn ended and before the new turn began.
    let at = |record: &Value| record["seq"].as_u64().unwrap();
    let ended = records
        .iter()
        .find(|r| r["event"]["type"] == "turn_ended" && r["runId"] == second["runId"])
        .unwrap();
    assert!(at(ended) < at(withdrawn[0]) && at(withdrawn[0]) < at(again));
    // The withdrawn turn's own records are all still there.
    assert!(records
        .iter()
        .any(|r| r["runId"] == second["runId"] && r["event"]["type"] == "provider_message"));

    // The third request holds the first exchange and the message once, never the bad reply.
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let body = requests[2].to_string();
    assert!(body.contains("reply to the first"), "{body}");
    assert!(!body.contains("a bad reply to the second"), "{body}");
    assert_eq!(body.matches("second question").count(), 1, "{body}");
}

#[tokio::test]
async fn an_edited_message_is_recorded_as_an_edit() {
    let (_gateway, rig, cwd) = rig_with(
        vec![Reply::final_text("one"), Reply::final_text("two")],
        "withdraw-edit",
    )
    .await;
    let session = "withdraw-edit";
    send(&rig, &cwd, session, "typo", "send-1", json!({})).await;
    turns_done(&rig, &cwd, session, 1).await;
    send(
        &rig,
        &cwd,
        session,
        "fixed",
        "send-2",
        json!({"withdrawMessageId":"send-1"}),
    )
    .await;
    turns_done(&rig, &cwd, session, 2).await;
    let records = journal(&rig, &cwd, session);
    assert_eq!(
        of_type(&records, "turn_withdrawn")[0]["event"]["reason"],
        "edit"
    );
    assert_eq!(
        of_type(&records, "turn_started")[1]["event"]["content"],
        "fixed"
    );
}

#[tokio::test]
async fn the_original_attachments_go_out_again_with_the_same_hashes() {
    let (gateway, rig, cwd) = rig_with(
        vec![Reply::final_text("seen"), Reply::final_text("seen again")],
        "withdraw-attachments",
    )
    .await;
    let session = "withdraw-attachments";
    let file = std::path::Path::new(&cwd).join("notes.txt");
    std::fs::write(&file, "the notes a user attached").unwrap();
    send(
        &rig,
        &cwd,
        session,
        "look at this",
        "send-1",
        json!({"attachments":[{"type":"file","fileName":"notes.txt","absolutePath":file.display().to_string()}]}),
    )
    .await;
    turns_done(&rig, &cwd, session, 1).await;
    // The file on disk changes and goes away: the stored copy is what is sent again.
    std::fs::remove_file(&file).unwrap();
    let ack = send(
        &rig,
        &cwd,
        session,
        "look at this",
        "send-2",
        json!({"withdrawMessageId":"send-1"}),
    )
    .await;
    assert_ne!(ack["status"], "error", "{ack}");
    turns_done(&rig, &cwd, session, 2).await;
    let records = journal(&rig, &cwd, session);
    let starts = of_type(&records, "turn_started");
    assert_eq!(
        starts[0]["event"]["attachments"][0]["sha256"],
        starts[1]["event"]["attachments"][0]["sha256"]
    );
    // The model is told the path the file was attached from, not the chat's stored copy.
    assert_eq!(
        starts[1]["event"]["attachments"][0]["sourcePath"],
        file.display().to_string()
    );
    assert_eq!(
        starts[0]["event"]["attachments"][0]["sourcePath"],
        starts[1]["event"]["attachments"][0]["sourcePath"]
    );
    assert!(gateway.requests.lock().unwrap()[1]
        .to_string()
        .contains("the notes a user attached"));
}

#[tokio::test]
async fn a_refused_regeneration_writes_nothing() {
    let (_gateway, rig, cwd) = rig_with(
        vec![Reply::final_text("one"), Reply::final_text("two")],
        "withdraw-refused",
    )
    .await;
    let session = "withdraw-refused";
    send(&rig, &cwd, session, "first", "send-1", json!({})).await;
    turns_done(&rig, &cwd, session, 1).await;
    send(&rig, &cwd, session, "second", "send-2", json!({})).await;
    turns_done(&rig, &cwd, session, 2).await;
    let before = journal(&rig, &cwd, session).len();

    // Attachments or a goal with the withdrawal, and a turn that is not the last.
    let attached = send(
        &rig,
        &cwd,
        session,
        "second",
        "send-3",
        json!({"withdrawMessageId":"send-2","attachments":[{"type":"file","fileName":"a.txt","absolutePath":"a.txt"}]}),
    )
    .await;
    assert_eq!(
        attached["error"],
        "A regenerated message reuses its original attachments."
    );
    let goal = send(
        &rig,
        &cwd,
        session,
        "second",
        "send-4",
        json!({"withdrawMessageId":"send-2","goal":"ship it"}),
    )
    .await;
    assert_eq!(goal["error"], "A regenerated message cannot set a goal.");
    let old = send(
        &rig,
        &cwd,
        session,
        "first",
        "send-5",
        json!({"withdrawMessageId":"send-1"}),
    )
    .await;
    assert_eq!(old["error"], "Only the last reply can be regenerated.");
    assert_eq!(journal(&rig, &cwd, session).len(), before);
}

#[tokio::test]
async fn a_running_turn_and_a_cli_chat_refuse_and_write_nothing() {
    let (_gateway, rig, cwd) = rig_with(
        vec![Reply {
            body: String::new(),
            hold: true,
            status: 200,
            content_type: "text/event-stream",
        }],
        "withdraw-running",
    )
    .await;
    let session = "withdraw-running";
    send(&rig, &cwd, session, "first", "send-1", json!({})).await;
    wait_event(&rig, "turn_started").await;
    let busy = send(
        &rig,
        &cwd,
        session,
        "first",
        "send-2",
        json!({"withdrawMessageId":"send-1"}),
    )
    .await;
    assert_eq!(busy["error"], "The reply is still running.");
    assert!(of_type(&journal(&rig, &cwd, session), "turn_withdrawn").is_empty());
    rig.services.engine.stop_session(session).await;

    // A chat that is not the built-in agent's has no such record.
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("claude"))
        .await;
    let cli = send(
        &rig,
        &cwd,
        "withdraw-cli",
        "hello",
        "cli-1",
        json!({"withdrawMessageId":"somewhere"}),
    )
    .await;
    assert_eq!(
        cli["error"],
        "Regenerating a reply is available on the built-in agent only."
    );
}

#[tokio::test]
async fn a_forked_chat_after_a_withdrawal_validates_and_keeps_the_record() {
    let (_gateway, rig, cwd) = rig_with(
        vec![
            Reply::final_text("one"),
            Reply::final_text("two"),
            Reply::final_text("three"),
            Reply::final_text("four"),
        ],
        "withdraw-fork",
    )
    .await;
    let session = "withdraw-fork";
    send(&rig, &cwd, session, "first", "send-1", json!({})).await;
    turns_done(&rig, &cwd, session, 1).await;
    send(&rig, &cwd, session, "second", "send-2", json!({})).await;
    turns_done(&rig, &cwd, session, 2).await;
    send(
        &rig,
        &cwd,
        session,
        "second",
        "send-3",
        json!({"withdrawMessageId":"send-2"}),
    )
    .await;
    turns_done(&rig, &cwd, session, 3).await;
    send(&rig, &cwd, session, "third", "send-4", json!({})).await;
    turns_done(&rig, &cwd, session, 4).await;

    let roots = vec![std::path::PathBuf::from(&cwd)];
    let branch = rig
        .services
        .native
        .fork_session(&cwd, session, "send-4", &roots)
        .unwrap();
    let records = journal(&rig, &cwd, &branch);
    assert_eq!(of_type(&records, "turn_withdrawn").len(), 1);
    assert_eq!(of_type(&records, "turn_started").len(), 3);
    crate::native::compaction::context::validate(&records, Some(&branch)).unwrap();
}

#[tokio::test]
async fn a_message_with_only_images_can_be_regenerated() {
    let (gateway, rig, cwd) = rig_with(
        vec![Reply::final_text("a dot"), Reply::final_text("still a dot")],
        "withdraw-images-only",
    )
    .await;
    rig.services
        .native
        .config
        .update(&json!({"imageInput":true}))
        .unwrap();
    let session = "withdraw-images-only";
    let image = json!({"type":"image","fileName":"dot.png","mimeType":"image/png","base64":PNG});
    let first = send(
        &rig,
        &cwd,
        session,
        "",
        "send-1",
        json!({"attachments":[image]}),
    )
    .await;
    assert_ne!(first["status"], "error", "{first}");
    turns_done(&rig, &cwd, session, 1).await;
    // The window sends no text and no attachments of its own: the core rebuilds the original ones.
    let ack = send(
        &rig,
        &cwd,
        session,
        "",
        "send-2",
        json!({"withdrawMessageId":"send-1"}),
    )
    .await;
    assert_ne!(ack["status"], "error", "{ack}");
    assert!(ack["taskId"].is_string(), "{ack}");
    turns_done(&rig, &cwd, session, 2).await;
    let records = journal(&rig, &cwd, session);
    assert_eq!(of_type(&records, "turn_withdrawn").len(), 1);
    let starts = of_type(&records, "turn_started");
    assert_eq!(starts.len(), 2);
    assert_eq!(
        starts[0]["event"]["attachments"][0]["sha256"],
        starts[1]["event"]["attachments"][0]["sha256"]
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_chat_with_a_queued_message_refuses_and_writes_nothing() {
    let (_gateway, rig, cwd) = rig_with(vec![Reply::final_text("one")], "withdraw-queued").await;
    let session = "withdraw-queued";
    send(&rig, &cwd, session, "first", "send-1", json!({})).await;
    turns_done(&rig, &cwd, session, 1).await;
    // A message of this chat that has not run yet: the last turn is over, but one is already waiting.
    let waiting = rig
        .services
        .tasks
        .limiter()
        .enqueue(crate::tasks::TurnRequest::new(
            session,
            cwd.clone(),
            crate::tasks::Work::new(|_| async { std::future::pending().await }),
            |_| {},
        ))
        .unwrap();
    let before = journal(&rig, &cwd, session).len();
    let busy = send(
        &rig,
        &cwd,
        session,
        "first",
        "send-2",
        json!({"withdrawMessageId":"send-1"}),
    )
    .await;
    assert_eq!(
        busy["error"],
        "This chat is busy; wait for its current turn to finish."
    );
    let records = journal(&rig, &cwd, session);
    assert_eq!(records.len(), before);
    assert!(of_type(&records, "turn_withdrawn").is_empty());
    rig.services.tasks.limiter().cancel_queued(&waiting.id);
}
