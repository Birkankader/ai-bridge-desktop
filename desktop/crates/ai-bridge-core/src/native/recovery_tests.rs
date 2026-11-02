//! A native turn going on after provider failures, over the loopback gateway.
use super::*;
use crate::sessions::continue_prompts::OUTPUT_CONTINUE_PROMPT;

/// A stream that delivers some text and then ends without a finish reason.
fn broken_stream(text: &str) -> Reply {
    let mut reply = Reply::frames(vec![]);
    reply.body = format!(
        "data: {}\r\n\r\n",
        json!({"choices":[{"index":0,"delta":{"content":text}}]})
    );
    reply
}

fn cut_off(text: &str) -> Reply {
    Reply::frames(vec![
        json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":"length"}]}),
    ])
}

fn recovery_phases(rig: &TestRig) -> Vec<String> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|e| e.kind == MessageType::API_RECOVERY_STATUS.as_str())
        .filter_map(|e| e.payload)
        .map(|payload| payload["phase"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_stream_that_breaks_off_is_sent_again_and_its_partial_text_is_dropped() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-stream");
    let session = "native-recovery-stream";
    let gateway = Gateway::new(vec![
        broken_stream("half an answer"),
        Reply::final_text("the whole answer"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "stream")
        .await
        .unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["messages"], requests[1]["messages"]);
        assert!(!requests[1].to_string().contains("half an answer"));
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let recovery = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_recovery")
        .unwrap();
    assert_eq!(recovery["event"]["phase"], "waiting");
    assert_eq!(recovery["event"]["kind"], "network");
    assert_eq!(recovery["event"]["attempt"], 1);
    let answer = records
        .iter()
        .find(|record| record["event"]["type"] == "assistant_message")
        .unwrap();
    assert_eq!(answer["event"]["text"], "the whole answer");
    // The window drops the partial row by this id, and the retry's text starts a new one.
    assert_eq!(recovery["event"]["messageId"], answer["event"]["messageId"]);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    assert_eq!(recovery_phases(&rig), ["waiting", "continuing", "idle"]);
}

#[tokio::test]
async fn a_turn_keeps_trying_through_any_number_of_failures_until_the_provider_answers() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-no-limit");
    let session = "native-recovery-no-limit";
    let mut replies: Vec<Reply> = (0..40).map(|_| broken_stream("partial")).collect();
    replies.push(Reply::error(503, "busy"));
    replies.push(Reply::error(429, "slow down"));
    replies.push(Reply::final_text("the answer"));
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "no-limit")
        .await
        .unwrap();
    assert!(gateway.requests.lock().unwrap().len() >= 43);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .all(|record| record["event"]["phase"] != "stopped"));
    assert!(records
        .iter()
        .filter(|record| record["event"]["type"] == "provider_recovery")
        .all(|record| record["event"].get("maxAttempts").is_none()));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    assert!(rig
        .sink
        .sent_to("native-window")
        .into_iter()
        .all(|e| e.kind != MessageType::SERVICE_ERROR.as_str()));
    assert_eq!(recovery_phases(&rig).last().unwrap(), "idle");
}

#[tokio::test]
async fn stop_ends_a_wait_that_nothing_else_would_end() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-stop");
    let session = "native-recovery-stop";
    let gateway = Gateway::new((0..2000).map(|_| broken_stream("partial")).collect()).await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "hello");
    let running = tokio::spawn(async move { native.execute(request, "stop").await });
    for _ in 0..500 {
        if gateway.requests.lock().unwrap().len() > 10 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(gateway.requests.lock().unwrap().len() > 10);
    assert!(rig.services.native.stop(session));
    tokio::time::timeout(Duration::from_secs(10), running)
        .await
        .expect("Stop ends the wait")
        .unwrap()
        .unwrap_err();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records.last().unwrap()["event"]["status"], "cancelled");
}

#[tokio::test]
async fn a_completed_response_gives_the_next_failure_all_its_attempts_back() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-reset");
    let session = "native-recovery-reset";
    let mut replies = vec![];
    for index in 0..3 {
        // More failures in a turn than the limit of one kind, none of them consecutive past it.
        replies.extend((0..4).map(|_| broken_stream("partial")));
        replies.push(Reply::tools(vec![(
            ["first", "second", "third"][index],
            "list_files",
            json!({}),
        )]));
    }
    replies.push(Reply::final_text("done"));
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "reset")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    assert_eq!(
        records
            .iter()
            .filter(|record| record["event"]["type"] == "provider_recovery")
            .count(),
        12
    );
}

#[tokio::test]
async fn a_refusal_is_never_retried() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-refusal");
    let session = "native-recovery-refusal";
    let gateway = Gateway::new(vec![Reply::error(401, "bad key")]).await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "refusal")
        .await
        .unwrap_err();
    assert_eq!(error, "Provider returned HTTP 401.");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .all(|record| record["event"]["type"] != "provider_recovery"));
    assert!(recovery_phases(&rig).is_empty());
}

#[tokio::test]
async fn a_summary_that_breaks_off_is_tried_again_and_the_turn_goes_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-compaction");
    let session = "native-recovery-compaction";
    let gateway = Gateway::new(vec![
        Reply::error(400, OVERFLOW_BODY),
        broken_stream("half a summary"),
        Reply::final_text("SUMMARY TEXT"),
        Reply::final_text("ANSWER AFTER COMPACTION"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    earlier_turns(&rig, &cwd, session, 3);
    rig.services
        .native
        .execute(turn(session, &cwd, "go on"), "compaction")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let recovery = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_recovery")
        .unwrap();
    assert_eq!(recovery["event"]["purpose"], "compaction");
    assert!(recovery["event"]["messageId"].is_null());
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "compaction_committed"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_reply_cut_off_by_the_output_limit_goes_on_by_itself() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-output");
    let session = "native-recovery-output";
    let gateway = Gateway::new(vec![cut_off("partial"), Reply::final_text(" and the rest")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write"), "output")
        .await
        .unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        let messages = requests[1]["messages"].as_array().unwrap();
        let last = messages.last().unwrap();
        assert_eq!(last["role"], "user");
        assert_eq!(last["content"], OUTPUT_CONTINUE_PROMPT);
        assert_eq!(messages[messages.len() - 2]["content"], "partial");
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let continued = records
        .iter()
        .find(|record| record["event"]["type"] == "auto_continue")
        .unwrap();
    assert_eq!(continued["event"]["attempt"], 1);
    assert!(records
        .iter()
        .all(|record| record["event"]["type"] != "response_truncated"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_reply_keeps_going_past_any_number_of_cut_offs_and_an_old_request_budget() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-output-budget");
    let session = "native-recovery-output-budget";
    let mut replies: Vec<Reply> = (0..12).map(|_| cut_off("partial")).collect();
    replies.push(Reply::final_text(" and the rest"));
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .config
        .update(&json!({"requestBudget":1}))
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "write"), "output-budget")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 13);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .all(|record| record["event"]["type"] != "response_truncated"));
    assert_eq!(
        records
            .iter()
            .filter(|record| record["event"]["type"] == "auto_continue")
            .count(),
        12
    );
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}
