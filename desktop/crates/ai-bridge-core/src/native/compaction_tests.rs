//! Compaction integration tests inspect the real HTTP request and durable journal.
use super::*;
use crate::native::{provider, store};
use crate::tasks::{Outcome, TurnRequest, Work};

fn seed(rig: &TestRig, cwd: &str, session: &str, count: usize) {
    seed_from(rig, cwd, session, 0, count);
}
/// More turns after earlier ones, each with a run id of its own.
fn seed_from(rig: &TestRig, cwd: &str, session: &str, first: usize, count: usize) {
    let mut j = rig.services.native.store.open(cwd, session).unwrap();
    for n in first..first + count {
        let run = format!("historical-{n}");
        j.append(&run,json!({"type":"turn_started","content":format!("user-{n}: {}", "details ".repeat(250))}),None).unwrap();
        j.append(&run,json!({"type":"provider_message","message":{"role":"assistant","content":format!("answer-{n}"),"unknown_message_field":{"keep":true}}}),Some(json!({"raw":{"unknown_original":{"list":[1,2,3]}}}))).unwrap();
        j.append(
            &run,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        )
        .unwrap();
    }
}
fn roots(cwd: &str) -> Vec<std::path::PathBuf> {
    crate::native::tools::paths::canonical_roots(&[cwd.into()]).unwrap()
}
fn preview(rig: &TestRig, cwd: &str, session: &str) -> Value {
    rig.services
        .native
        .compaction
        .preview(&rig.services.native, cwd, session, &roots(cwd))
        .unwrap()
}
fn start(rig: &TestRig, cwd: &str, session: &str, id: &str) -> Value {
    rig.services
        .native
        .compaction
        .start(
            &rig.services.native,
            cwd,
            session,
            &roots(cwd),
            id,
            rig.services.rewinds.begin_owned().unwrap(),
        )
        .unwrap()
}
async fn terminal(rig: &TestRig, cwd: &str, session: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let state = rig
                .services
                .native
                .compaction
                .state(&rig.services.native, cwd, session, &roots(cwd))
                .unwrap();
            if !matches!(
                state["operation"]["status"].as_str(),
                Some("queued" | "running")
            ) && rig.services.rewinds.in_flight() == 0
            {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Compaction timeout: {}",
            rig.services
                .native
                .compaction
                .state(&rig.services.native, cwd, session, &roots(cwd))
                .unwrap()
        )
    })
}

#[tokio::test]
async fn native_compaction_changes_actual_next_request_preserves_raw_prefix_and_reload() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Goal: fix the code; first three outcomes completed."),
        Reply::final_text("next answer"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-roundtrip");
    let session = "compact-roundtrip";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 5);
    let mut j = rig.services.native.store.open(&cwd, session).unwrap();
    j.append("restore",json!({"type":"checkpoint_restore_finished","restoreId":"exact-notice","message":"EXACT SAFETY NOTICE: inspect workspace; do not replay writes."}),None).unwrap();
    drop(j);
    // Put the original restore notice inside the prefix that will be summarized.
    let file = rig
        .services
        .native
        .store
        .directory(&cwd, session)
        .unwrap()
        .join("journal.jsonl");
    let mut initial = rig.services.native.store.read(&cwd, session).unwrap();
    let notice = initial.pop().unwrap();
    initial.insert(3, notice);
    for (i, record) in initial.iter_mut().enumerate() {
        record["seq"] = json!(i + 1);
    }
    std::fs::write(
        &file,
        initial.iter().map(|r| format!("{r}\n")).collect::<String>(),
    )
    .unwrap();
    let original = std::fs::read(&file).unwrap();
    let p = preview(&rig, &cwd, session);
    assert_eq!(p["compactedTurnCount"], 3);
    assert_eq!(p["retainedTurnCount"], 2);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    let state = terminal(&rig, &cwd, session).await;
    assert_eq!(state["operation"]["status"], "completed");
    assert_eq!(start(&rig, &cwd, session, id)["status"], "completed");
    assert_eq!(
        rig.services
            .native
            .compaction
            .cancel(&rig.services.native, &cwd, session, id)
            .unwrap()["status"],
        "completed"
    );
    assert!(std::fs::read(&file).unwrap().starts_with(&original));
    let reloaded = super::reload(&rig);
    reloaded
        .execute(turn(session, &cwd, "new-user"), "direct-test")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    // The summary repeats the chat's own request, tools included, and allows no call.
    assert!(requests[0].get("tools").is_some());
    assert!(requests[0].get("tool_choice").is_none());
    assert!(requests[0]["messages"]
        .to_string()
        .contains("unknown_message_field"));
    let messages = requests[1]["messages"].as_array().unwrap();
    assert_eq!(
        messages
            .iter()
            .filter(|m| m["content"]
                .as_str()
                .is_some_and(|s| s.starts_with("Historical conversation summary")))
            .count(),
        1
    );
    let users: Vec<_> = messages
        .iter()
        .filter(|m| m["role"] == "user")
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(users.len(), 3);
    assert!(users[0].starts_with("user-3:"));
    assert!(users[1].starts_with("user-4:"));
    assert_eq!(users[2], "new-user");
    assert_eq!(
        messages
            .iter()
            .filter(
                |m| m["content"] == "EXACT SAFETY NOTICE: inspect workspace; do not replay writes."
            )
            .count(),
        1
    );
    let records = reloaded.store.read(&cwd, session).unwrap();
    assert_eq!(
        records[1]["provider"]["raw"]["unknown_original"]["list"],
        json!([1, 2, 3])
    );
    let request_event = records
        .iter()
        .find(|r| r["event"]["type"] == "provider_request" && r["event"]["purpose"] == "chat")
        .unwrap();
    assert_eq!(
        request_event["event"]["contextJsonBytes"],
        provider::context_bytes(
            messages,
            requests.last().unwrap()["tools"].as_array().unwrap()
        )
    );
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "provider_frame"
            && r["event"]["purpose"] == "compaction"
            && r["provider"]["raw"]["gateway_unknown"]["nested"] == json!([7, "kept"])));
    assert_eq!(
        state["accounting"]["lastProviderUsage"]["purpose"],
        "compaction"
    );
    assert_eq!(state["accounting"]["lastProviderUsage"]["promptTokens"], 12);
    assert!(state["accounting"]["contextLimitTokens"].is_null());
}

#[tokio::test]
async fn native_compaction_successor_uses_one_prior_summary_and_only_newly_eligible_turns() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Goal: first summary"),
        Reply::final_text("Goal: successor summary"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-successor");
    let session = "compact-successor";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 5);
    let first = preview(&rig, &cwd, session);
    let first_id = first["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, first_id);
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );
    let noop = preview(&rig, &cwd, session);
    assert!(noop["previewId"].is_null());
    let mut j = rig.services.native.store.open(&cwd, session).unwrap();
    j.append(
        "later",
        json!({"type":"turn_started","content":"latest user"}),
        None,
    )
    .unwrap();
    j.append(
        "later",
        json!({"type":"provider_message","message":{"role":"assistant","content":"latest answer"}}),
        None,
    )
    .unwrap();
    j.append(
        "later",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    )
    .unwrap();
    drop(j);
    let second = preview(&rig, &cwd, session);
    assert_eq!(second["compactedTurnCount"], 1);
    let id = second["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let source = requests[1]["messages"].to_string();
    assert!(source.contains("first summary"));
    assert!(source.contains("user-3:"));
    assert!(!source.contains("user-0:"));
    assert!(!source.contains("user-4:"));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let commits: Vec<_> = records
        .iter()
        .filter(|r| r["event"]["type"] == "compaction_committed")
        .collect();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[1]["event"]["previousCompactionId"], first_id);
    assert!(
        commits[1]["event"]["coveredThroughSeq"].as_u64()
            > commits[0]["event"]["coveredThroughSeq"].as_u64()
    );
    let next = store::messages(&records).unwrap();
    assert_eq!(
        next.iter()
            .filter(|m| m["content"]
                .as_str()
                .is_some_and(|s| s.starts_with("Historical conversation summary")))
            .count(),
        1
    );
    assert!(next[1]["content"]
        .as_str()
        .unwrap()
        .contains("successor summary"));
}

#[tokio::test]
async fn native_compaction_rejects_bad_empty_tool_truncated_large_and_nonreducing_outputs() {
    let cases = vec![
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"small summary","tool_calls":{"malformed":"must reject"}},"finish_reason":"stop"}]}),
        ]),
        Reply {
            body: format!(
                "data: {}\n\ndata: {{truncated",
                json!({"choices":[{"index":0,"delta":{"content":"small summary"},"finish_reason":"stop"}]})
            ),
            hold: false,
            status: 200,
            content_type: "text/event-stream",
        },
        Reply::final_text(""),
        Reply::tools(vec![(
            "forbidden",
            "write_file",
            json!({"path":"no","content":"no"}),
        )]),
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":"length"}]}),
        ]),
        Reply {
            body: "data: {broken}\n\n".into(),
            hold: false,
            status: 200,
            content_type: "text/event-stream",
        },
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":"unfinished"},"finish_reason":null}]}),
        ]),
        Reply::final_text(&"huge".repeat(17_000)),
        Reply::final_text(&"larger".repeat(4_000)),
    ];
    for (index, reply) in cases.into_iter().enumerate() {
        eprintln!("compaction invalid output case {index}");
        let gateway = Gateway::new(vec![reply]).await;
        let rig = TestRig::new();
        let cwd = rig.project_dir(&format!("compact-reject-{index}"));
        let session = "rejection";
        configure(&rig, &gateway, session, &cwd);
        seed(&rig, &cwd, session, 3);
        let before =
            store::messages(&rig.services.native.store.read(&cwd, session).unwrap()).unwrap();
        let p = preview(&rig, &cwd, session);
        let id = p["previewId"].as_str().unwrap();
        start(&rig, &cwd, session, id);
        let state = terminal(&rig, &cwd, session).await;
        assert_eq!(
            state["operation"]["status"], "failed",
            "case {index}: {state}"
        );
        let records = rig.services.native.store.read(&cwd, session).unwrap();
        assert_eq!(store::messages(&records).unwrap(), before);
        assert!(!records
            .iter()
            .any(|r| r["event"]["type"] == "compaction_committed"));
        assert!(!records.iter().any(|r| matches!(
            r["event"]["type"].as_str(),
            Some("text_delta" | "assistant_message" | "tool_intent")
        )));
        assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn native_compaction_never_stores_a_refusal_as_a_summary() {
    // `refusal` is a stop reason the Messages API can name; the OpenAI path never produces one,
    // and the text of a refused answer is not a summary of anything.
    let gateway = Gateway::new(vec![Reply::frames(vec![json!({
        "choices":[{
            "index":0,
            "delta":{"content":"I cannot summarize that."},
            "finish_reason":"refusal"
        }]
    })])])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-refusal");
    let session = "refusal";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    let before = store::messages(&rig.services.native.store.read(&cwd, session).unwrap()).unwrap();
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    let state = terminal(&rig, &cwd, session).await;
    assert_eq!(state["operation"]["status"], "failed", "{state}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(store::messages(&records).unwrap(), before);
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "compaction_committed"));
}

#[tokio::test]
async fn native_compaction_queued_cancel_is_idempotent_and_releases_gate_update_and_slot() {
    let gateway = Gateway::new(vec![Reply::final_text("ordinary answer")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-queue");
    let session = "compact-queue";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 4);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let blocker = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "blocker",
            &cwd,
            Work::new(|_| async { Ok(true) }),
            |_| {},
        ))
        .unwrap();
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    assert_eq!(start(&rig, &cwd, session, id)["status"], "queued");
    assert_eq!(start(&rig, &cwd, session, id)["status"], "queued");
    assert_eq!(rig.services.rewinds.in_flight(), 1);
    // Exercise the actual send handler while the compaction holds the reservation.
    rig.router().handle("native-window",crate::testing::envelope("SEND_MESSAGE",Some("blocked-send"),json!({"workingDir":cwd,"sessionId":session,"content":"refuse","userMessageId":"refused"}))).await;
    assert!(rig
        .sink
        .sent_to("native-window")
        .iter()
        .any(|e| e.request_id.as_deref() == Some("blocked-send")
            && e.payload
                .as_ref()
                .is_some_and(|p| p["status"] == "error" || p["error"].is_string())));
    assert!(rig
        .services
        .native
        .checkpoints
        .reserve_delete("other", &roots(&cwd))
        .is_err());
    rig.services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, id)
        .unwrap();
    let done = terminal(&rig, &cwd, session).await;
    assert_eq!(done["operation"]["status"], "cancelled");
    assert_eq!(rig.services.rewinds.in_flight(), 0);
    assert!(!rig.services.tasks.limiter().has_task(session));
    assert!(gateway.requests.lock().unwrap().is_empty());
    assert_eq!(start(&rig, &cwd, session, id)["status"], "cancelled");
    assert!(rig
        .services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, "wrong-id")
        .is_err());
    let _delete = rig
        .services
        .native
        .checkpoints
        .reserve_delete("other", &roots(&cwd))
        .unwrap();
    drop(_delete);
    rig.services
        .tasks
        .limiter()
        .release("blocker", Outcome::Completed, Some(&blocker.id));
    rig.services
        .native
        .execute(turn(session, &cwd, "ordinary"), "direct")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let pushes = rig.sink.sent_to("native-window");
    assert_eq!(
        pushes
            .iter()
            .filter(|e| e.kind == MessageType::STREAM_END.as_str())
            .count(),
        1
    );
}

#[tokio::test]
async fn native_compaction_cancel_during_stream_keeps_context_and_stop_does_not_end_chat() {
    let partial = json!({"choices":[{"index":0,"delta":{"content":"partial summary"},"finish_reason":null}],"unknown_failed_frame":42});
    let gateway = Gateway::new(vec![Reply {
        body: format!("data: {partial}\n\n"),
        hold: true,
        status: 200,
        content_type: "text/event-stream",
    }])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-cancel");
    let session = "compact-cancel";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    let before = store::messages(&rig.services.native.store.read(&cwd, session).unwrap()).unwrap();
    let p = preview(&rig, &cwd, session);
    start(&rig, &cwd, session, p["previewId"].as_str().unwrap());
    wait_event(&rig, "provider_frame").await;
    rig.services.engine.stop_session(session).await;
    let state = terminal(&rig, &cwd, session).await;
    assert_eq!(state["operation"]["status"], "cancelled");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(store::messages(&records).unwrap(), before);
    assert!(records
        .iter()
        .any(|r| r["provider"]["raw"]["unknown_failed_frame"] == 42));
    assert!(!rig
        .sink
        .sent_to("native-window")
        .iter()
        .any(|e| matches!(e.kind.as_str(), "STREAM_END" | "STREAM_START")));
}

#[tokio::test]
async fn native_compaction_preview_is_local_noop_stale_profile_or_journal_fails_without_http() {
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-stale");
    let session = "compact-stale";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 2);
    assert!(preview(&rig, &cwd, session)["previewId"].is_null());
    let mut j = rig.services.native.store.open(&cwd, session).unwrap();
    j.append(
        "extra",
        json!({"type":"turn_started","content":"extra"}),
        None,
    )
    .unwrap();
    j.append(
        "extra",
        json!({"type":"turn_ended","status":"completed"}),
        None,
    )
    .unwrap();
    drop(j);
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    rig.services
        .native
        .config
        .update(&json!({"model":"changed-profile"}))
        .unwrap();
    assert!(rig
        .services
        .native
        .compaction
        .start(
            &rig.services.native,
            &cwd,
            session,
            &roots(&cwd),
            id,
            rig.services.rewinds.begin_owned().unwrap()
        )
        .unwrap_err()
        .contains("stale"));
    let p = preview(&rig, &cwd, session);
    let mut j = rig.services.native.store.open(&cwd, session).unwrap();
    j.append("notice",json!({"type":"checkpoint_restore_finished","restoreId":"later","message":"inspect this newer restore"}),None).unwrap();
    drop(j);
    assert!(rig
        .services
        .native
        .compaction
        .start(
            &rig.services.native,
            &cwd,
            session,
            &roots(&cwd),
            p["previewId"].as_str().unwrap(),
            rig.services.rewinds.begin_owned().unwrap()
        )
        .unwrap_err()
        .contains("stale"));
    assert!(gateway.requests.lock().unwrap().is_empty());
    assert_eq!(rig.services.rewinds.in_flight(), 0);
}

#[tokio::test]
async fn native_compaction_cancel_at_precommit_boundary_wins_and_retains_the_prior_projection() {
    let gateway = Gateway::new(vec![Reply::final_text("Goal: candidate summary")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-precommit");
    let session = "compact-precommit";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    let before = store::messages(&rig.services.native.store.read(&cwd, session).unwrap()).unwrap();
    let (ready, seen) = tokio::sync::oneshot::channel();
    let (resume, paused) = tokio::sync::oneshot::channel();
    *rig.services.native.compaction.before_commit.lock().unwrap() = Some((ready, paused));
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    tokio::time::timeout(Duration::from_secs(5), seen)
        .await
        .unwrap()
        .unwrap();
    rig.services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, id)
        .unwrap();
    let _ = resume.send(());
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "cancelled"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(store::messages(&records).unwrap(), before);
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "compaction_committed"));
}

#[tokio::test]
async fn native_compaction_cancel_during_response_headers_is_scoped_and_durable() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/headers", listener.local_addr().unwrap());
    let (sent, seen) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        request(&mut socket).await;
        let _ = sent.send(());
        std::future::pending::<()>().await;
    });
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-headers");
    let session = "compact-headers";
    rig.services
        .native
        .config
        .update(&json!({"endpoint":endpoint,"model":"fixture","apiKey":"mock-only","embeddingModel":null}))
        .unwrap();
    seed(&rig, &cwd, session, 3);
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    tokio::time::timeout(Duration::from_secs(5), seen)
        .await
        .unwrap()
        .unwrap();
    assert!(rig
        .services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, "stale-operation")
        .is_err());
    rig.services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, id)
        .unwrap();
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "cancelled"
    );
    assert_eq!(rig.services.rewinds.in_flight(), 0);
    server.abort();
}

#[tokio::test]
async fn native_compaction_committed_metadata_corruption_fails_closed_and_interrupted_retry_never_restarts(
) {
    let gateway = Gateway::new(vec![Reply::final_text("Goal: valid summary")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-validation");
    let session = "compact-validation";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let file = rig
        .services
        .native
        .store
        .directory(&cwd, session)
        .unwrap()
        .join("journal.jsonl");
    let commit = records
        .iter()
        .position(|r| r["event"]["type"] == "compaction_committed")
        .unwrap();
    for (field, value) in [
        ("summary", json!("")),
        ("coveredThroughSeq", json!(2)),
        ("sourceHeadSeq", json!(1)),
        ("previousCompactionId", json!("fake")),
        ("sourceContextSha256", json!("altered")),
        ("afterContextJsonBytes", json!(u64::MAX)),
        ("compactedTurnCount", json!(999)),
    ] {
        let mut corrupt = records.clone();
        corrupt[commit]["event"][field] = value;
        let bytes = corrupt.iter().map(|r| format!("{r}\n")).collect::<String>();
        std::fs::write(&file, &bytes).unwrap();
        assert!(
            rig.services.native.store.open(&cwd, session).is_err(),
            "{field}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), bytes);
    }
    // A summary checked once is checked again when anything before it changed.
    assert!(store::messages(&records).is_ok());
    let mut earlier = records.clone();
    let asked = earlier[..commit]
        .iter()
        .position(|r| r["event"]["type"] == "turn_started")
        .unwrap();
    earlier[asked]["event"]["content"] = json!("something else");
    assert!(store::messages(&earlier).is_err());
    assert!(store::messages(&records).is_ok());
    // Simulate a process ending after the start and raw response but before the commit append.
    let interrupted = records[..commit]
        .iter()
        .map(|r| format!("{r}\n"))
        .collect::<String>();
    std::fs::write(&file, interrupted).unwrap();
    let reloaded = super::reload(&rig);
    let state = reloaded
        .compaction
        .state(&reloaded, &cwd, session, &roots(&cwd))
        .unwrap();
    assert_eq!(state["operation"]["status"], "interrupted");
    let old = store::messages(&reloaded.store.read(&cwd, session).unwrap()).unwrap();
    assert!(!old.iter().any(|m| m["content"]
        .as_str()
        .is_some_and(|s| s.contains("Historical conversation summary"))));
    assert_eq!(
        reloaded
            .compaction
            .start(
                &reloaded,
                &cwd,
                session,
                &roots(&cwd),
                id,
                rig.services.rewinds.begin_owned().unwrap()
            )
            .unwrap()["status"],
        "interrupted"
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn native_compaction_delete_cancels_queued_work_and_leaves_no_late_writer() {
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-delete");
    let session = "compact-delete";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let block = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "other",
            &cwd,
            Work::new(|_| async { Ok(true) }),
            |_| {},
        ))
        .unwrap();
    let p = preview(&rig, &cwd, session);
    start(&rig, &cwd, session, p["previewId"].as_str().unwrap());
    tokio::time::timeout(
        Duration::from_secs(5),
        rig.router().handle(
            "native-window",
            crate::testing::envelope(
                "DELETE_SESSION",
                Some("delete-queued-compaction"),
                json!({"workingDir":cwd,"sessionId":session}),
            ),
        ),
    )
    .await
    .unwrap();
    assert!(!rig.services.native.store.exists(&cwd, session));
    assert_eq!(rig.services.rewinds.in_flight(), 0);
    assert!(!rig.services.tasks.limiter().has_task(session));
    rig.services
        .tasks
        .limiter()
        .release("other", Outcome::Completed, Some(&block.id));
    tokio::task::yield_now().await;
    assert!(!rig.services.native.store.exists(&cwd, session));
    assert!(gateway.requests.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_compaction_queued_cancel_and_send_do_not_invert_gate_limiter_locks() {
    let gateway = Gateway::new(vec![Reply::final_text("after cancellation")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-locks");
    let session = "compact-locks";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let block = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "other",
            &cwd,
            Work::new(|_| async { Ok(true) }),
            |_| {},
        ))
        .unwrap();
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    let router = rig.router();
    let request = crate::testing::envelope(
        "SEND_MESSAGE",
        Some("racing-send"),
        json!({"workingDir":cwd,"sessionId":session,"content":"racing send","userMessageId":"racing"}),
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(router.handle("native-window", request), async {
            rig.services
                .native
                .compaction
                .cancel(&rig.services.native, &cwd, session, id)
                .unwrap();
        });
    })
    .await
    .unwrap();
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "cancelled"
    );
    rig.services.tasks.limiter().cancel_session(session);
    rig.services
        .tasks
        .limiter()
        .release("other", Outcome::Completed, Some(&block.id));
}

#[tokio::test]
async fn native_compaction_active_identity_cannot_be_read_retried_or_cancelled_from_another_workspace(
) {
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-owned");
    let other = rig.project_dir("compact-unrelated");
    let session = "same-id";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 3);
    seed(&rig, &other, session, 3);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let blocker = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "blocker",
            &cwd,
            Work::new(|_| async { Ok(true) }),
            |_| {},
        ))
        .unwrap();
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    start(&rig, &cwd, session, id);
    let state = rig
        .services
        .native
        .compaction
        .state(&rig.services.native, &other, session, &roots(&other))
        .unwrap();
    assert!(state["operation"].is_null());
    assert!(rig
        .services
        .native
        .compaction
        .start(
            &rig.services.native,
            &other,
            session,
            &roots(&other),
            id,
            rig.services.rewinds.begin_owned().unwrap()
        )
        .is_err());
    assert!(rig
        .services
        .native
        .compaction
        .cancel(&rig.services.native, &other, session, id)
        .is_err());
    assert_eq!(
        rig.services
            .native
            .compaction
            .state(&rig.services.native, &cwd, session, &roots(&cwd))
            .unwrap()["operation"]["status"],
        "queued"
    );
    let mut changed_roots = roots(&cwd);
    changed_roots.extend(roots(&other));
    assert!(rig
        .services
        .native
        .compaction
        .start(
            &rig.services.native,
            &cwd,
            session,
            &changed_roots,
            id,
            rig.services.rewinds.begin_owned().unwrap()
        )
        .is_err());
    rig.services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, id)
        .unwrap();
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "cancelled"
    );
    rig.services
        .tasks
        .limiter()
        .release("blocker", Outcome::Completed, Some(&blocker.id));
    assert!(gateway.requests.lock().unwrap().is_empty());
}

fn journal_pushes(rig: &TestRig) -> Vec<Value> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|sent| sent.kind == crate::protocol::MessageType::NATIVE_JOURNAL_STATUS.as_str())
        .filter_map(|sent| sent.payload)
        .collect()
}
fn operation_status(rig: &TestRig, cwd: &str, session: &str) -> Value {
    rig.services
        .native
        .compaction
        .state(&rig.services.native, cwd, session, &roots(cwd))
        .unwrap()["operation"]["status"]
        .clone()
}

#[tokio::test]
async fn native_compaction_sends_its_request_only_once_the_journal_is_on_disk_and_only_once() {
    let gateway = Gateway::new(vec![Reply::final_text("Goal: the summary.")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-disk-first");
    let session = "compact-disk-first";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 5);
    let marker = rig
        .services
        .native
        .store
        .directory(&cwd, session)
        .unwrap()
        .join(".fail-journal-write");
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap();
    std::fs::write(&marker, "").unwrap();
    start(&rig, &cwd, session, id);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        gateway.requests.lock().unwrap().is_empty(),
        "no summary request while `compaction_started` is only in memory"
    );
    assert_eq!(operation_status(&rig, &cwd, session), "running");
    assert!(journal_pushes(&rig)
        .iter()
        .any(|push| push["holding"] == true));
    std::fs::remove_file(&marker).unwrap();
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "compaction_committed")
            .count(),
        1
    );
    assert_eq!(journal_pushes(&rig).last().unwrap()["holding"], false);
}

#[tokio::test]
async fn native_compaction_is_not_completed_while_its_commit_waits_for_the_disk() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Goal: first summary."),
        Reply::final_text("Goal: second summary."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-disk-commit");
    let session = "compact-disk-commit";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 5);
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    let marker = dir.join(".fail-journal-write");

    // The disk refuses the commit and comes back: completed once, after it is saved.
    let (ready, seen) = tokio::sync::oneshot::channel();
    let (resume, paused) = tokio::sync::oneshot::channel();
    *rig.services.native.compaction.before_commit.lock().unwrap() = Some((ready, paused));
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap().to_owned();
    start(&rig, &cwd, session, &id);
    tokio::time::timeout(Duration::from_secs(10), seen)
        .await
        .unwrap()
        .unwrap();
    std::fs::write(&marker, "").unwrap();
    let _ = resume.send(());
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(operation_status(&rig, &cwd, session), "running");
    std::fs::remove_file(&marker).unwrap();
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );

    // Stopped while the commit waits: the summary stays, and what is held is said.
    seed_from(&rig, &cwd, session, 5, 3);
    let (ready, seen) = tokio::sync::oneshot::channel();
    let (resume, paused) = tokio::sync::oneshot::channel();
    *rig.services.native.compaction.before_commit.lock().unwrap() = Some((ready, paused));
    let p = preview(&rig, &cwd, session);
    let id = p["previewId"].as_str().unwrap().to_owned();
    start(&rig, &cwd, session, &id);
    tokio::time::timeout(Duration::from_secs(10), seen)
        .await
        .unwrap()
        .unwrap();
    std::fs::write(&marker, "").unwrap();
    let _ = resume.send(());
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(operation_status(&rig, &cwd, session), "running");
    let cancelled = rig
        .services
        .native
        .compaction
        .cancel(&rig.services.native, &cwd, session, &id)
        .unwrap();
    assert_eq!(cancelled["status"], "running");
    tokio::time::timeout(Duration::from_secs(20), async {
        while !journal_pushes(&rig)
            .last()
            .is_some_and(|push| push["stopped"] == true)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the held records stay on the journal line after the stop");
    let last = journal_pushes(&rig).last().cloned().unwrap();
    assert_eq!(last["holding"], true);
    assert!(last["records"].as_u64().unwrap() >= 1);
    tokio::time::timeout(Duration::from_secs(20), async {
        while matches!(
            operation_status(&rig, &cwd, session).as_str(),
            Some("queued" | "running")
        ) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !dir.join("journal.held.jsonl").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the held commit went to its own file when the journal closed");
    // The disk works again: the next open takes the held commit back, once.
    std::fs::remove_file(&marker).unwrap();
    drop(rig.services.native.store.open(&cwd, session).unwrap());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "compaction_committed")
            .count(),
        2
    );
    assert_eq!(operation_status(&rig, &cwd, session), "completed");
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

/// The check a turn makes of a long chat goes on from where the last one stopped. Fed a chat's records
/// one at a time the way a journal keeps them in memory (a streaming record replaced by the next), with
/// two compactions on the way, it gives the answer a check of all of them gives; a broken record fails
/// it as it fails the whole check, and the check after that reads everything again.
#[tokio::test]
async fn native_validation_going_on_from_the_last_check_agrees_with_a_check_of_everything() {
    use crate::native::compaction::context;
    let gateway = Gateway::new(vec![
        Reply::final_text("Goal: first summary"),
        Reply::final_text("Goal: successor summary"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("compact-going-on");
    let session = "compact-going-on";
    configure(&rig, &gateway, session, &cwd);
    seed(&rig, &cwd, session, 5);
    let first = preview(&rig, &cwd, session);
    start(&rig, &cwd, session, first["previewId"].as_str().unwrap());
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );
    seed_from(&rig, &cwd, session, 5, 2);
    let second = preview(&rig, &cwd, session);
    start(&rig, &cwd, session, second["previewId"].as_str().unwrap());
    assert_eq!(
        terminal(&rig, &cwd, session).await["operation"]["status"],
        "completed"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let replaces = |record: &Value| {
        matches!(
            record["event"]["type"].as_str(),
            Some(
                "provider_frame"
                    | "text_delta"
                    | "reasoning_delta"
                    | "tool_output_delta"
                    | "provider_retry"
                    | "provider_anomaly"
            )
        )
    };
    assert!(records
        .windows(2)
        .any(|pair| replaces(&pair[0]) && replaces(&pair[1])));
    assert_eq!(
        records
            .iter()
            .filter(|record| record["event"]["type"] == "compaction_committed")
            .count(),
        2
    );

    let mut memory: Vec<Value> = Vec::new();
    let mut digested = context::Digested::default();
    let mut whole = None;
    for record in records {
        if replaces(&record) && memory.last().is_some_and(replaces) {
            *memory.last_mut().unwrap() = record;
        } else {
            memory.push(record);
        }
        let all = context::validate(&memory, Some(session)).unwrap();
        let going_on = context::validate_digested(&memory, Some(session), &mut digested).unwrap();
        assert_eq!(
            (&going_on.id, going_on.cut, &going_on.text),
            (&all.id, all.cut, &all.text)
        );
        whole = Some(all);
    }
    let whole = whole.unwrap();
    assert!(whole.text.contains("successor summary"));

    let mut broken = memory.clone();
    let mut bad = broken.last().unwrap().clone();
    bad["seq"] = json!(bad["seq"].as_u64().unwrap() + 1);
    bad["runId"] = json!("never-started");
    bad["event"] = json!({"type":"turn_ended","status":"completed"});
    broken.push(bad);
    assert!(context::validate(&broken, Some(session)).is_err());
    assert!(context::validate_digested(&broken, Some(session), &mut digested).is_err());
    let again = context::validate_digested(&memory, Some(session), &mut digested).unwrap();
    assert_eq!(
        (&again.id, again.cut, &again.text),
        (&whole.id, whole.cut, &whole.text)
    );
}
