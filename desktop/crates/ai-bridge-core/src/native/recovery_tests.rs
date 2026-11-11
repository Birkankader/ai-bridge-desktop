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
    assert_eq!(error, "Provider returned HTTP 401. bad key");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .all(|record| record["event"]["type"] != "provider_recovery"));
    assert!(recovery_phases(&rig).is_empty());
}

/// The notes the turn wrote to the model about replies that broke off.
fn cut_notes(records: &[Value]) -> Vec<&Value> {
    records
        .iter()
        .filter(|record| {
            record["event"]["type"] == "auto_continue" && record["event"]["reason"] == "cut"
        })
        .collect()
}

#[tokio::test]
async fn a_reply_that_keeps_breaking_off_is_not_sent_again_as_it_is_for_ever() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-cut-note");
    let session = "native-recovery-cut-note";
    let gateway = Gateway::new(vec![
        broken_stream("half a tool call"),
        broken_stream("half a tool call"),
        broken_stream("half a tool call"),
        Reply::final_text("in smaller steps"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "cut-note")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let notes = cut_notes(&records);
    assert_eq!(notes.len(), 1);
    let note = notes[0]["event"]["content"].as_str().unwrap();
    assert!(note.contains("broke off") && note.contains("smaller steps"));
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        // Three times the same request, then one that says what happened to its reply.
        let sent =
            |index: usize| conversation(requests[index]["messages"].as_array().unwrap()).to_vec();
        assert_eq!(sent(0), sent(1));
        assert_eq!(sent(1), sent(2));
        let last = sent(3);
        assert_eq!(last.len(), sent(2).len() + 1);
        assert_eq!(last[..last.len() - 1], sent(2)[..]);
        assert_eq!(
            last.last().unwrap(),
            &json!({"role": "user", "content": note})
        );
        assert!(!requests[3].to_string().contains("half a tool call"));
    }
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    assert_eq!(
        records
            .iter()
            .filter(|record| record["event"]["type"] == "provider_recovery")
            .count(),
        3
    );
}

#[tokio::test]
async fn a_tool_call_that_keeps_breaking_off_is_named_to_the_model() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-cut-call");
    let session = "native-recovery-cut-call";
    // A gateway that sends the call as far as its list argument and then closes the stream.
    let cut_call = || {
        let mut reply = Reply::frames(vec![]);
        reply.body = [
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call-1","type":"function","function":{"name":"propose_task_plan","arguments":"{\"goal\": \"x\", "}}]}}]}),
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"steps\": "}}]}}]}),
        ]
        .iter()
        .map(|frame| format!("data: {frame}\r\n\r\n"))
        .collect();
        reply
    };
    let gateway = Gateway::new(vec![
        cut_call(),
        cut_call(),
        cut_call(),
        Reply::final_text("a shorter plan"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "cut-call")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let waits: Vec<&Value> = records
        .iter()
        .filter(|record| record["event"]["type"] == "provider_recovery")
        .collect();
    assert_eq!(waits.len(), 3);
    for wait in waits {
        assert_eq!(
            wait["event"]["message"],
            "Provider stream ended before a completed message. It broke off in a call to propose_task_plan."
        );
        assert_eq!(wait["event"]["kind"], "network");
    }
    let notes = cut_notes(&records);
    assert_eq!(notes.len(), 1);
    let note = notes[0]["event"]["content"].as_str().unwrap();
    assert!(note.contains("a call to `propose_task_plan`"), "{note}");
    // The call that never came whole ran nothing.
    assert!(records
        .iter()
        .all(|record| record["event"]["type"] != "tool_call"));
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_long_run_of_breaks_adds_one_note_and_a_reply_starts_the_count_again() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-cut-once");
    let session = "native-recovery-cut-once";
    let mut replies: Vec<Reply> = (0..9).map(|_| broken_stream("partial")).collect();
    replies.push(Reply::tools(vec![("first", "list_files", json!({}))]));
    // Two breaks after a reply are below the count, so nothing is added for them.
    replies.extend((0..2).map(|_| broken_stream("partial")));
    replies.push(Reply::tools(vec![("second", "list_files", json!({}))]));
    replies.extend((0..3).map(|_| broken_stream("partial")));
    replies.push(Reply::final_text("done"));
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "cut-once")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(cut_notes(&records).len(), 2);
    assert_eq!(gateway.requests.lock().unwrap().len(), 17);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn an_outage_that_is_not_a_broken_reply_adds_no_note() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-no-cut-note");
    let session = "native-recovery-no-cut-note";
    // An error the gateway reports inside its stream: an outage, and no reply that broke off.
    let reported = || Reply::frames(vec![json!({"error":{"message":"busy","code":500}})]);
    let mut replies: Vec<Reply> = (0..6).map(|_| reported()).collect();
    // A break, another kind of failure and a break again are not three breaks in a row.
    replies.extend([
        broken_stream("partial"),
        broken_stream("partial"),
        reported(),
        broken_stream("partial"),
        Reply::final_text("the answer"),
    ]);
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "no-cut-note")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(cut_notes(&records).is_empty());
    assert_eq!(gateway.requests.lock().unwrap().len(), 11);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

/// A 200 answer whose body is not an event stream.
fn plain(content_type: &'static str, body: &str) -> Reply {
    Reply {
        body: body.into(),
        hold: false,
        status: 200,
        content_type,
    }
}

#[tokio::test]
async fn an_error_body_under_200_is_the_refusal_it_says_and_is_not_asked_again() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-plain-refusal");
    let session = "native-recovery-plain-refusal";
    let body = r#"{"error":{"message":"Invalid API key","type":"authentication_error"}}"#;
    let gateway = Gateway::new(vec![
        plain("application/json", body),
        plain("application/json", body),
        Reply::final_text("never asked for"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "plain-refusal")
        .await
        .unwrap_err();
    assert_eq!(error, "Provider refused the request: Invalid API key");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    assert!(recovery_phases(&rig).is_empty());
}

#[tokio::test]
async fn an_error_body_under_200_that_time_can_fix_is_waited_out_in_its_own_words() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-plain-outage");
    let session = "native-recovery-plain-outage";
    let gateway = Gateway::new(vec![
        plain(
            "application/json",
            r#"{"code":500,"message":"Upstream model is restarting"}"#,
        ),
        Reply::final_text("the answer"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "plain-outage")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let recovery = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_recovery")
        .unwrap();
    assert_eq!(recovery["event"]["kind"], "server");
    assert_eq!(
        recovery["event"]["message"],
        "Provider reported an error: Upstream model is restarting"
    );
}

#[tokio::test]
async fn a_web_page_under_200_ends_the_turn_after_a_few_tries_and_says_what_came() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-page");
    let session = "native-recovery-page";
    let gateway = Gateway::new(
        (0..40)
            .map(|_| plain("text/html", "<html><body>Sign in</body></html>"))
            .collect(),
    )
    .await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "page")
        .await
        .unwrap_err();
    assert_eq!(
        error,
        "Provider answered with a web page instead of a model reply. Check the endpoint address in the AI Bridge provider settings."
    );
    // The first try and the ten after it.
    assert_eq!(gateway.requests.lock().unwrap().len(), 11);
}

#[tokio::test]
async fn a_whole_reply_sent_without_a_stream_is_the_reply() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-unstreamed");
    let session = "native-recovery-unstreamed";
    let whole = json!({
        "id": "whole-1",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "the whole answer"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 12, "completion_tokens": 5},
    });
    let gateway = Gateway::new(vec![plain("application/json", &whole.to_string())]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "unstreamed")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let answer = records
        .iter()
        .find(|record| record["event"]["type"] == "assistant_message")
        .unwrap();
    assert_eq!(answer["event"]["text"], "the whole answer");
    // What the gateway sent stays whole beside the note about it.
    let anomaly = records
        .iter()
        .find(|record| record["event"]["kind"] == "unstreamed_reply")
        .unwrap();
    assert_eq!(anomaly["provider"]["raw"], whole);
    assert!(recovery_phases(&rig).is_empty());
}

#[tokio::test]
async fn a_gateway_that_cannot_be_reached_says_why_in_each_wait() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-refused");
    let session = "native-recovery-refused";
    // One reply, so the listener is gone for every request after the first.
    let gateway = Gateway::new(vec![broken_stream("partial")]).await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "hello");
    let running = tokio::spawn(async move { native.execute(request, "refused").await });
    let mut waits = vec![];
    // Four refused connections and the waits between them come before the second wait.
    for _ in 0..4500 {
        waits = rig
            .services
            .native
            .store
            .read(&cwd, session)
            .unwrap_or_default()
            .into_iter()
            .filter(|record| record["event"]["type"] == "provider_recovery")
            .collect();
        if waits.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(rig.services.native.stop(session));
    running.await.unwrap().unwrap_err();
    assert!(waits.len() >= 2, "{waits:?}");
    // The stream that broke off has no cause of its own; the refused connection has.
    assert_eq!(waits[0]["event"]["cause"], Value::Null);
    assert_eq!(waits[1]["event"]["cause"], "refused");
    assert_eq!(
        waits[1]["event"]["message"],
        "Provider connection failed (URL and credentials redacted): the address refused the connection."
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let retry = records
        .iter()
        .find(|record| record["event"]["type"] == "provider_retry")
        .unwrap();
    assert_eq!(retry["event"]["reason"], "connection");
    assert_eq!(retry["event"]["cause"], "refused");
}

#[tokio::test]
async fn a_summary_that_breaks_off_is_tried_again_and_the_turn_goes_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-recovery-compaction");
    let session = "native-recovery-compaction";
    let gateway = Gateway::new(vec![
        Reply::error(400, OVERFLOW_BODY),
        broken_stream("half a summary"),
        Reply::final_text("Goal: SUMMARY TEXT"),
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
        let messages = conversation(requests[1]["messages"].as_array().unwrap());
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

fn event_types(records: &[Value]) -> Vec<&str> {
    records
        .iter()
        .filter_map(|record| record["event"]["type"].as_str())
        .collect()
}

#[tokio::test]
async fn a_reply_the_filter_stops_keeps_its_text_and_the_model_is_asked_to_go_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-glm-sensitive");
    let session = "native-glm-sensitive";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"Half of it"},"finish_reason":"sensitive"}]}),
        ]),
        Reply::final_text("said another way"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "sensitive")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let messages = conversation(requests[1]["messages"].as_array().unwrap());
    assert_eq!(messages[messages.len() - 2]["content"], "Half of it");
    assert_eq!(messages[messages.len() - 1]["role"], "user");
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let again = records
        .iter()
        .find(|record| record["event"]["type"] == "auto_continue")
        .unwrap();
    assert_eq!(again["event"]["reason"], "filter");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_filter_that_keeps_stopping_ends_the_turn_and_not_the_chat() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-glm-sensitive-loop");
    let session = "native-glm-sensitive-loop";
    let stopped = || {
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"No"},"finish_reason":"content_filter"}]}),
        ])
    };
    let gateway = Gateway::new((0..8).map(|_| stopped()).collect()).await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "filter-loop")
        .await
        .unwrap_err();
    assert!(error.contains("content filter"), "{error}");
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
    assert!(rig.services.native.store.open(&cwd, session).is_ok());
}

#[tokio::test]
async fn glm_network_error_and_a_full_window_are_answered_by_what_they_mean() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-glm-finishes");
    let session = "native-glm-finishes";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":"network_error"}]}),
        ]),
        Reply::final_text("after the outage"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "network-error")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(event_types(&records).contains(&"provider_recovery"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_chat_reply_survives_what_a_gateway_gets_wrong() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-gateway-tolerance");
    let session = "native-gateway-tolerance";
    let mut sloppy = Reply::frames(vec![]);
    sloppy.body = [
        // An empty `error` on every frame, and a frame that is not JSON.
        r#"data: {"error":null,"choices":[{"index":0,"delta":{"content":"Hello"}}]}"#.to_owned(),
        "data: {not json".to_owned(),
        // Text after the boundary, a second boundary, and no `[DONE]`.
        r#"data: {"choices":[{"index":0,"delta":{"content":" world"},"finish_reason":"end_turn"}]}"#.to_owned(),
        r#"data: {"choices":[{"index":0,"delta":{"content":"!!!"}}]}"#.to_owned(),
        r#"data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#.to_owned(),
    ]
    .join("\n\n");
    let gateway = Gateway::new(vec![sloppy]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "tolerance")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let answer = records
        .iter()
        .find(|record| record["event"]["type"] == "assistant_message")
        .unwrap();
    assert_eq!(answer["event"]["text"], "Hello world");
    let kinds: Vec<&str> = records
        .iter()
        .filter(|record| record["event"]["type"] == "provider_anomaly")
        .filter_map(|record| record["event"]["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "malformed_frame",
            "content_after_completion",
            "repeated_completion"
        ]
    );
    // What could not be read is on record as it arrived.
    let malformed = records
        .iter()
        .find(|record| record["event"]["kind"] == "malformed_frame")
        .unwrap();
    assert_eq!(malformed["provider"]["raw"], "{not json");
}

#[tokio::test]
async fn tool_calls_without_an_index_id_or_arguments_still_run() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-gateway-tools");
    let session = "native-gateway-tools";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"function":{"name":"list_files","arguments":""}}]},"finish_reason":"tool_calls"}]}),
        ]),
        Reply::final_text("listed"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "tool-tolerance")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    let call = &requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .unwrap()["tool_calls"][0];
    assert!(call["id"].as_str().unwrap().starts_with("call_"));
    assert_eq!(call["function"]["arguments"], "{}");
}

#[tokio::test]
async fn parallel_calls_a_gateway_numbers_the_same_stay_two_calls() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-gateway-same-index");
    let session = "native-gateway-same-index";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"list_files","arguments":"{}"}}]}}]}),
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"b","function":{"name":"list_files","arguments":"{"}}]}}]}),
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"}"}}]},"finish_reason":"tool_calls"}]}),
        ]),
        Reply::final_text("listed"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "same-index")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    let calls = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .unwrap()["tool_calls"]
        .clone();
    assert_eq!(calls[0]["id"], "a");
    assert_eq!(calls[1]["id"], "b");
    assert_eq!(calls[1]["function"]["arguments"], "{}");
}

#[tokio::test]
async fn a_broken_reply_goes_again_a_limited_number_of_times() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-empty-replies");
    let session = "native-empty-replies";
    let empty = || {
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":""},"finish_reason":"stop"}]}),
        ])
    };
    let gateway = Gateway::new((0..30).map(|_| empty()).collect()).await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "empty")
        .await
        .unwrap_err();
    assert_eq!(error, "Provider returned an empty reply.");
    assert_eq!(gateway.requests.lock().unwrap().len(), 11);
    assert!(rig.services.native.store.open(&cwd, session).is_ok());
}

#[tokio::test]
async fn one_empty_reply_is_forgotten_when_the_next_one_answers() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-empty-reply");
    let session = "native-empty-reply";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
        ]),
        Reply::final_text("here it is"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "empty-once")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn the_gateways_own_words_reach_the_user() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-error-words");
    let session = "native-error-words";
    let gateway = Gateway::new(vec![Reply::error(
        404,
        r#"{"error":{"message":"The model GLM-9 does not exist."}}"#,
    )])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "words")
        .await
        .unwrap_err();
    assert_eq!(
        error,
        "Provider returned HTTP 404. The model GLM-9 does not exist."
    );
}

#[tokio::test]
async fn a_number_in_an_ordinary_error_is_not_learned_as_the_window() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-no-window-learned");
    let session = "native-no-window-learned";
    let refused = || {
        Reply::error(
            400,
            r#"{"error":{"message":"max_tokens must be less than 8192 tokens"}}"#,
        )
    };
    let gateway = Gateway::new(vec![refused(), refused()]).await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "no-window")
        .await
        .unwrap_err();
    assert!(error.starts_with("Provider returned HTTP 400."), "{error}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!event_types(&records).contains(&"compaction_started"));
}

/// C5: Z.ai's content filter refuses every request that carries the text it judged, so the turn ends
/// at once with what that means and what to do, and the request is not sent again without a feature.
#[tokio::test]
async fn a_content_filter_refusal_ends_the_turn_at_once_and_says_what_to_do() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-content-filter");
    let session = "native-content-filter";
    let gateway = Gateway::new(vec![Reply::error(
        400,
        r#"{"error":{"code":"1301","message":"Unsafe or sensitive content was detected in the input or generation."}}"#,
    )])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "filtered")
        .await
        .unwrap_err();
    assert!(
        error.starts_with("Provider returned HTTP 400. The provider's content filter (Z.ai 1301)"),
        "{error}"
    );
    assert!(error.ends_with("in the input or generation."), "{error}");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}

/// C5: a Z.ai parameter error inside a 200 stream would come back the same however long the turn
/// waited; it was taken for an outage and asked again without end.
#[tokio::test]
async fn a_zai_parameter_error_inside_a_stream_ends_the_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-stream-1214");
    let session = "native-stream-1214";
    let gateway = Gateway::new(vec![Reply::frames(vec![
        json!({"error":{"code":"1214","message":"Parameter tools is invalid."}}),
    ])])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let error = rig
        .services
        .native
        .execute(turn(session, &cwd, "hello"), "stream-1214")
        .await
        .unwrap_err();
    assert_eq!(
        error,
        "Provider refused the request: Parameter tools is invalid."
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_models_thinking_is_kept_shown_and_sent_back() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-reasoning");
    let session = "native-reasoning";
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"reasoning_content":"Let me think."}}]}),
            json!({"choices":[{"index":0,"delta":{"content":"The answer"},"finish_reason":"stop"}]}),
        ]),
        Reply::final_text("again"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "think")
        .await
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "more"), "think-2")
        .await
        .unwrap();
    assert!(gateway.requests.lock().unwrap()[1]
        .to_string()
        .contains("Let me think."));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let delta = records
        .iter()
        .find(|record| record["event"]["type"] == "reasoning_delta")
        .unwrap();
    let answer = records
        .iter()
        .find(|record| record["event"]["type"] == "assistant_message")
        .unwrap();
    assert_eq!(delta["event"]["text"], "Let me think.");
    assert_eq!(delta["event"]["messageId"], answer["event"]["messageId"]);
    assert_eq!(answer["event"]["reasoning"], "Let me think.");
}

#[tokio::test]
async fn the_prompts_changing_part_stays_behind_the_history_and_the_front_stays_the_same() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-stable-prefix");
    let session = "native-stable-prefix";
    let gateway = Gateway::new(vec![Reply::final_text("one"), Reply::final_text("two")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "first"), "prefix-1")
        .await
        .unwrap();
    // A rule file the first request did not have must not move anything in front of the history.
    std::fs::write(std::path::Path::new(&cwd).join("AGENTS.md"), "A new rule.").unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "second"), "prefix-2")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    let first = requests[0]["messages"].as_array().unwrap();
    let second = requests[1]["messages"].as_array().unwrap();
    let start = first
        .iter()
        .position(|message| message["content"] == "first")
        .unwrap();
    assert_eq!(first[..=start], second[..=start]);
    assert!(second[start..].iter().any(|message| message["content"]
        .as_str()
        .unwrap_or("")
        .contains("A new rule.")));
    assert!(first.last().unwrap()["content"]
        .as_str()
        .unwrap()
        .starts_with("Current mode:"));
}

#[tokio::test]
async fn a_gateway_that_refuses_a_late_system_message_gets_it_as_a_marked_user_message() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-late-system");
    let session = "native-late-system";
    let gateway = Gateway::new(vec![
        Reply::error(
            400,
            r#"{"error":{"message":"system role only allowed first"}}"#,
        ),
        Reply::final_text("fine"),
        Reply::final_text("still fine"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "late-system")
        .await
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "again"), "late-system-2")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    for request in &requests[1..] {
        let last = request["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(last["role"], "user");
        assert!(last["content"].as_str().unwrap().contains("Current mode:"));
    }
    assert_eq!(requests.len(), 3);
}

#[tokio::test]
async fn a_full_window_nothing_can_summarize_cuts_the_tool_results_and_the_turn_goes_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-trim");
    let session = "native-trim";
    std::fs::write(
        std::path::Path::new(&cwd).join("big.txt"),
        "x".repeat(200_000),
    )
    .unwrap();
    let gateway = Gateway::new(vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"read","function":{"name":"read_file","arguments":"{\"path\":\"big.txt\"}"}}]},"finish_reason":"tool_calls"}]}),
        ]),
        // The chat request, the summary in place, then the serialized summary at each of its four sizes.
        Reply::error(400, r#"{"error":{"message":"Prompt too long"}}"#),
        Reply::error(400, r#"{"error":{"message":"Prompt too long"}}"#),
        Reply::error(400, r#"{"error":{"message":"Prompt too long"}}"#),
        Reply::error(400, r#"{"error":{"message":"Prompt too long"}}"#),
        Reply::error(400, r#"{"error":{"message":"Prompt too long"}}"#),
        Reply::error(400, r#"{"error":{"message":"Prompt too long"}}"#),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read it"), "trim")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    let last = requests.last().unwrap();
    assert!(
        last.to_string().len() < 120_000,
        "{}",
        last.to_string().len()
    );
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(event_types(&records).contains(&"context_trimmed"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_long_reply_a_stream_broke_off_in_stays_and_the_model_goes_on_from_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-cut-reply");
    let session = "native-cut-reply";
    let long = "word ".repeat(1500);
    let frame = json!({"choices":[{"index":0,"delta":{"content":long}}]});
    let cut = Reply {
        body: format!("data: {frame}\n\n"),
        hold: false,
        status: 200,
        content_type: "text/event-stream",
    };
    let gateway = Gateway::new(vec![cut, Reply::final_text("The rest.")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write a lot"), "cut-reply")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].to_string().contains(long.trim()));
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "provider_anomaly"
            && record["event"]["kind"] == "stream_cut_reply_kept"
    }));
}

/// C3: the stream broke off inside its last frame, which then read as a malformed one, and the long
/// reply before it was thrown away and asked for again.
#[tokio::test]
async fn a_long_reply_cut_inside_its_last_frame_stays_too() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-cut-frame");
    let session = "native-cut-frame";
    let long = "word ".repeat(1500);
    let frame = json!({"choices":[{"index":0,"delta":{"content":long}}]});
    let cut = Reply {
        body: format!(
            "data: {frame}

data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"cont"
        ),
        hold: false,
        status: 200,
        content_type: "text/event-stream",
    };
    let gateway = Gateway::new(vec![cut, Reply::final_text("The rest.")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write a lot"), "cut-frame")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].to_string().contains(long.trim()));
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let kinds = records
        .iter()
        .filter(|record| record["event"]["type"] == "provider_anomaly")
        .map(|record| record["event"]["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["cut_last_frame", "stream_cut_reply_kept"]);
    // The cut piece is kept as it came.
    assert!(records.iter().any(|record| {
        record["event"]["kind"] == "cut_last_frame"
            && record["provider"]["raw"]
                .as_str()
                .is_some_and(|raw| raw.ends_with("\"cont"))
    }));
}

#[tokio::test]
async fn a_finished_reply_ends_on_time_however_long_the_gateway_keeps_the_stream_alive() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-after-completion");
    let session = "native-after-completion";
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let (_, body) = request(&mut socket).await;
        seen.lock().unwrap().push(body);
        let frame =
            json!({"choices":[{"index":0,"delta":{"content":"done"},"finish_reason":"stop"}]});
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 10000000\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        socket
            .write_all(format!("data: {frame}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        // A comment every fifth of a second, for far longer than a reply may wait for its usage.
        for _ in 0..300 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if socket.write_all(b": keep-alive\r\n\r\n").await.is_err() {
                break;
            }
        }
    });
    let gateway = Gateway {
        endpoint,
        requests,
        task,
    };
    configure(&rig, &gateway, session, &cwd);
    tokio::time::timeout(
        Duration::from_secs(20),
        rig.services
            .native
            .execute(turn(session, &cwd, "hello"), "after-completion"),
    )
    .await
    .expect("the keep-alives moved the deadline, so the finished reply never ended")
    .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let answer = records
        .iter()
        .find(|record| record["event"]["type"] == "assistant_message")
        .unwrap();
    assert_eq!(answer["event"]["text"], "done");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}
