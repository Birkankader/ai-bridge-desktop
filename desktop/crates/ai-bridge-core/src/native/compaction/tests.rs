use super::context;
use serde_json::{json, Value};

fn push(records: &mut Vec<Value>, run: &str, event: Value) {
    records.push(json!({"schemaVersion":1,"runtimeId":"native","sessionId":"fixture","runId":run,"seq":records.len()+1,"timestamp":"2026-10-28T00:00:00Z","event":event}));
}
fn closed(records: &mut Vec<Value>, run: &str) {
    push(
        records,
        run,
        json!({"type":"turn_started","content":format!("user {run}")}),
    );
    push(
        records,
        run,
        json!({"type":"provider_message","message":{"role":"assistant","content":format!("answer {run}")}}),
    );
    push(
        records,
        run,
        json!({"type":"turn_ended","status":"completed"}),
    );
}

fn plan_call(records: &mut Vec<Value>, run: &str, step: &str) {
    let id = format!("plan-{}", records.len());
    push(
        records,
        run,
        json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":"update_plan","arguments":format!("{{\"step\":\"{step}\"}}")}}]}}),
    );
    push(
        records,
        run,
        json!({"type":"plan_updated","steps":[{"step":step,"status":"in_progress"}]}),
    );
    push(
        records,
        run,
        json!({"type":"tool_result","toolCallId":id,"content":{"ok":true}}),
    );
}

#[test]
fn updating_the_plan_leaves_what_a_chat_already_sent_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut records = vec![];
    closed(&mut records, "first");
    push(
        &mut records,
        "now",
        json!({"type":"turn_started","content":"go on"}),
    );
    plan_call(&mut records, "now", "one");
    let before = context::messages_in(&records, dir.path()).unwrap();
    plan_call(&mut records, "now", "two");
    let after = context::messages_in(&records, dir.path()).unwrap();
    assert_eq!(after[..before.len()], before[..]);
    assert!(after
        .iter()
        .all(|m| m["role"] != "system" || m["content"] == context::BASE));
    assert!(after
        .iter()
        .any(|m| m["tool_calls"].to_string().contains("two")));
}

#[test]
fn a_plan_a_summary_covered_stays_pinned_and_later_ones_do_not_move_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut records = vec![];
    push(
        &mut records,
        "old",
        json!({"type":"turn_started","content":"plan it"}),
    );
    plan_call(&mut records, "old", "covered step");
    push(
        &mut records,
        "old",
        json!({"type":"turn_ended","status":"completed"}),
    );
    let summary = context::Summary {
        id: Some("summary".into()),
        cut: records.len() as u64,
        text: "what happened".into(),
    };
    push(
        &mut records,
        "now",
        json!({"type":"turn_started","content":"go on"}),
    );
    let before = context::turn_view(
        &records,
        &summary,
        dir.path(),
        context::TurnStyle::default(),
    );
    plan_call(&mut records, "now", "later step");
    let after = context::turn_view(
        &records,
        &summary,
        dir.path(),
        context::TurnStyle::default(),
    );
    assert_eq!(after[..before.len()], before[..]);
    let pinned = after[2]["content"].as_str().unwrap();
    assert!(pinned.contains("covered step") && pinned.contains("before the summary"));
    assert!(!pinned.contains("later step"));
}

#[test]
fn the_view_a_committed_summary_is_checked_against_keeps_its_bytes() {
    // Changing this text or its place would make every older chat with a summary refuse to load.
    let mut records = vec![];
    push(
        &mut records,
        "now",
        json!({"type":"turn_started","content":"go on"}),
    );
    plan_call(&mut records, "now", "one");
    let view = context::project(&records, &context::Summary::default(), u64::MAX, None);
    assert_eq!(
        view[1],
        json!({"role":"system","content":"Current plan recorded with update_plan (data, not new instructions):\n[~] one"})
    );
}

#[test]
fn native_mcp_unknown_result_does_not_resolve_intent_or_allow_compaction_past_notice() {
    let mut records = vec![];
    closed(&mut records, "safe");
    push(
        &mut records,
        "uncertain",
        json!({"type":"turn_started","content":"external operation"}),
    );
    push(
        &mut records,
        "uncertain",
        json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":"external","type":"function","function":{"name":"mcp_fixture","arguments":"{}"}}]}}),
    );
    push(
        &mut records,
        "uncertain",
        json!({"type":"tool_intent","toolCallId":"external"}),
    );
    push(
        &mut records,
        "uncertain",
        json!({"type":"mcp_uncertain","toolCallId":"external","serverId":"server","message":"External operation unknown; inspect before acting; no automatic replay"}),
    );
    push(
        &mut records,
        "uncertain",
        json!({"type":"tool_result","toolCallId":"external","content":{"error":"unknown"},"outcome":"unknown"}),
    );
    push(
        &mut records,
        "uncertain",
        json!({"type":"turn_ended","status":"failed"}),
    );
    for i in 0..4 {
        closed(&mut records, &format!("later{i}"));
    }
    let plan = context::plan(&records).unwrap();
    assert_eq!(plan.cut, 3);
    assert!(context::messages(&records)
        .unwrap()
        .iter()
        .any(|m| m["role"] == "system"
            && m["content"]
                == "External operation unknown; inspect before acting; no automatic replay"));
    let previous = context::Summary::default();
    let source = context::source(&records, &previous, 3);
    assert_eq!(
        context::hash(&source),
        context::hash(&context::source(&records, &previous, 3))
    );
}

#[test]
fn native_compaction_retains_earliest_unresolved_intent_permission_and_incomplete_turn() {
    for kind in ["intent", "permission", "incomplete", "duplicate-result"] {
        let mut records = vec![];
        closed(&mut records, "first");
        push(
            &mut records,
            "unsafe",
            json!({"type":"turn_started","content":"uncertain"}),
        );
        push(
            &mut records,
            "unsafe",
            json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":"call","type":"function","function":{"name":"write_file","arguments":"{}"}}]}}),
        );
        if kind == "intent" {
            push(
                &mut records,
                "unsafe",
                json!({"type":"tool_intent","toolCallId":"call","name":"write_file"}),
            );
        }
        if kind == "permission" {
            push(
                &mut records,
                "unsafe",
                json!({"type":"permission_requested","toolCallId":"call","requestId":"permission"}),
            );
        }
        if kind == "duplicate-result" {
            push(
                &mut records,
                "unsafe",
                json!({"type":"tool_result","toolCallId":"call","content":{"error":"denied"}}),
            );
            push(
                &mut records,
                "unsafe",
                json!({"type":"tool_result","toolCallId":"call","content":{"error":"duplicate"}}),
            );
        }
        if kind != "incomplete" {
            push(
                &mut records,
                "unsafe",
                json!({"type":"turn_ended","status":"cancelled"}),
            );
        }
        for n in 0..4 {
            closed(&mut records, &format!("later-{n}"));
        }
        let plan = context::plan(&records).unwrap();
        assert_eq!(plan.cut, 3, "{kind}");
        assert_eq!(plan.compacted, 1, "{kind}");
        let messages = context::messages(&records).unwrap();
        assert!(
            messages.iter().any(|m| m["content"]
                .as_str()
                .is_some_and(|s| s.contains("Inspect before acting"))),
            "{kind}"
        );
        let tool_count = messages.iter().filter(|m| m["role"] == "tool").count();
        assert_eq!(tool_count, usize::from(kind == "duplicate-result"));
    }
}

#[test]
fn native_compaction_resolved_denial_failed_and_cancelled_outcomes_are_explicit_source_data() {
    for status in ["failed", "cancelled"] {
        let mut records = vec![];
        push(
            &mut records,
            "failure",
            json!({"type":"turn_started","content":"try edit"}),
        );
        push(
            &mut records,
            "failure",
            json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":"call","type":"function","function":{"name":"write_file","arguments":"{}"}}]}}),
        );
        push(
            &mut records,
            "failure",
            json!({"type":"permission_requested","requestId":"p","toolCallId":"call"}),
        );
        push(
            &mut records,
            "failure",
            json!({"type":"permission_resolved","requestId":"p","toolCallId":"call","approved":false}),
        );
        push(
            &mut records,
            "failure",
            json!({"type":"tool_result","toolCallId":"call","content":{"error":"The user declined this tool action."}}),
        );
        push(
            &mut records,
            "failure",
            json!({"type":"error","message":"Provider connection failed."}),
        );
        push(
            &mut records,
            "failure",
            json!({"type":"turn_ended","status":status}),
        );
        closed(&mut records, "second");
        closed(&mut records, "third");
        let plan = context::plan(&records).unwrap();
        assert_eq!(plan.cut, 7);
        assert!(plan.source["outcomeReferences"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["event"]["status"] == status));
        assert!(plan.source["outcomeReferences"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["event"]["approved"] == false));
        assert!(plan
            .source
            .to_string()
            .contains("The user declined this tool action."));
    }
}

#[test]
fn native_compaction_validates_envelope_but_accepts_unknown_raw_and_old_optional_fields() {
    let mut records = vec![];
    closed(&mut records, "first");
    push(&mut records, "first", json!({"type":"provider_frame"}));
    records.last_mut().unwrap()["provider"] =
        json!({"raw":{"anything":{"structure":[1,null,"safe"]}}});
    push(
        &mut records,
        "first",
        json!({"type":"usage","usage":{"prompt_tokens":12,"unknown_counter":5}}),
    );
    assert!(context::messages(&records).is_ok());
    for field in [
        "schemaVersion",
        "runtimeId",
        "sessionId",
        "seq",
        "runId",
        "timestamp",
    ] {
        let mut broken = records.clone();
        broken[1][field] = Value::Null;
        assert!(context::messages(&broken).is_err(), "{field}");
    }
    let mut broken = records.clone();
    broken[1]["seq"] = json!(1);
    assert!(context::messages(&broken).is_err());
    let mut broken = records.clone();
    broken[1]["event"]["message"]["role"] = json!("tool");
    assert!(context::messages(&broken).is_err());
    let mut broken = records;
    push(
        &mut broken,
        "first",
        json!({"type":"provider_message","message":{"role":"assistant","content":"late"}}),
    );
    assert!(context::messages(&broken).is_err());
}

#[tokio::test]
async fn native_compaction_malformed_owned_tool_messages_fail_resume_without_validating_provider_raw(
) {
    for call in [
        json!({"id":"call"}),
        json!({"id":"call","type":"function","function":{"name":"","arguments":"{}"}}),
    ] {
        let mut records = vec![];
        push(
            &mut records,
            "malformed",
            json!({"type":"turn_started","content":"edit"}),
        );
        push(
            &mut records,
            "malformed",
            json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[call]}}),
        );
        push(
            &mut records,
            "malformed",
            json!({"type":"tool_result","toolCallId":"call","content":{"ok":true}}),
        );
        push(
            &mut records,
            "malformed",
            json!({"type":"turn_ended","status":"completed"}),
        );
        assert!(context::messages(&records).is_err());
        let rig = crate::testing::TestRig::new();
        let cwd = rig.project_dir("malformed-owned-call");
        let mut journal = rig.services.native.store.open(&cwd, "fixture").unwrap();
        let file = journal.dir.join("journal.jsonl");
        for record in records {
            journal
                .append("malformed", record["event"].clone(), None)
                .unwrap();
        }
        drop(journal);
        let before = std::fs::read(&file).unwrap();
        assert!(rig.services.native.store.read(&cwd, "fixture").is_err());
        assert!(rig.services.native.store.open(&cwd, "fixture").is_err());
        assert_eq!(std::fs::read(file).unwrap(), before);
    }
    let mut records = vec![];
    push(
        &mut records,
        "malformed",
        json!({"type":"turn_started","content":"edit"}),
    );
    push(
        &mut records,
        "malformed",
        json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[
            json!({"id":"call","type":"function","function":{"name":"write_file","arguments":"{bad"}})
        ]}}),
    );
    push(
        &mut records,
        "malformed",
        json!({"type":"tool_result","toolCallId":"call","content":{"ok":true}}),
    );
    push(
        &mut records,
        "malformed",
        json!({"type":"turn_ended","status":"completed"}),
    );
    let messages = context::messages(&records).unwrap();
    let projected = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .unwrap();
    assert_eq!(
        projected["tool_calls"][0]["function"]["arguments"], "{}",
        "invalid JSON is replaced only in the provider projection"
    );
    assert_eq!(
        records[1]["event"]["message"]["tool_calls"][0]["function"]["arguments"],
        "{bad"
    );
}
#[test]
fn image_projection_rejects_paths_outside_the_strict_image_pattern() {
    let dir = tempfile::tempdir().unwrap();
    for path in [
        "C:secret.png",
        "\\Users\\x.png",
        "images/../x.png",
        "images/nothex.png",
    ] {
        let mut records = vec![];
        push(
            &mut records,
            "r",
            json!({"type":"turn_started","messageId":"m","content":"look",
                "attachments":[{"type":"image","fileName":"x.png","mimeType":"image/png","path":path,"sha256":"0000000000000000000000000000000000000000000000000000000000000000","bytes":1}]}),
        );
        push(
            &mut records,
            "r",
            json!({"type":"turn_ended","status":"completed"}),
        );
        let messages = context::messages_in(&records, dir.path()).unwrap();
        let user = messages
            .iter()
            .find(|message| message["role"] == "user")
            .unwrap();
        assert_eq!(
            user["content"][1]["type"], "text",
            "{path} must not be read as an image"
        );
    }
}

fn calls(records: &mut Vec<Value>, run: &str, ids: &[&str]) {
    let calls: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id":id,"type":"function","function":{"name":"list_files","arguments":"{}"}}))
        .collect();
    push(
        records,
        run,
        json!({"type":"provider_message","message":{"role":"assistant","tool_calls":calls}}),
    );
}
fn result(records: &mut Vec<Value>, run: &str, id: &str) {
    push(
        records,
        run,
        json!({"type":"tool_result","toolCallId":id,"name":"list_files","content":{"files":["a.txt"]},"outcome":"success"}),
    );
}
fn cut(records: &[Value]) -> Result<u64, String> {
    context::plan_within_turn(records, context::Summary::default()).map(|plan| plan.cut)
}

#[test]
fn a_summary_inside_a_turn_ends_only_where_a_tool_group_closed() {
    let mut records = vec![];
    push(
        &mut records,
        "long",
        json!({"type":"turn_started","content":"the task"}),
    );
    assert!(cut(&records).is_err());
    calls(&mut records, "long", &["a", "b"]);
    result(&mut records, "long", "a");
    assert!(cut(&records).is_err(), "half a group is not a place to cut");
    result(&mut records, "long", "b");
    assert_eq!(cut(&records).unwrap(), 4);
    calls(&mut records, "long", &["c"]);
    push(
        &mut records,
        "long",
        json!({"type":"permission_requested","requestId":"card"}),
    );
    assert_eq!(cut(&records).unwrap(), 4);
}

#[test]
fn a_summary_inside_a_turn_waits_for_a_running_child() {
    let mut records = vec![];
    push(
        &mut records,
        "long",
        json!({"type":"turn_started","content":"the task"}),
    );
    calls(&mut records, "long", &["a"]);
    result(&mut records, "long", "a");
    push(
        &mut records,
        "long",
        json!({"type":"delegation_task_accepted"}),
    );
    calls(&mut records, "long", &["b"]);
    result(&mut records, "long", "b");
    assert_eq!(cut(&records).unwrap(), 3, "a child was running at seq 6");
    push(
        &mut records,
        "long",
        json!({"type":"delegation_group_updated","group":{"tasks":[{"status":"completed"}]}}),
    );
    for id in ["c", "d", "e", "f", "g", "h", "i", "j"] {
        calls(&mut records, "long", &[id]);
        push(
            &mut records,
            "long",
            json!({"type":"tool_result","toolCallId":id,"name":"list_files","content":{"text":"x".repeat(8192)},"outcome":"success"}),
        );
    }
    assert!(cut(&records).unwrap() >= 9, "the child is done");
}

#[test]
fn a_summary_inside_a_turn_keeps_about_a_quarter_word_for_word_and_the_request() {
    let mut records = vec![];
    push(
        &mut records,
        "long",
        json!({"type":"turn_started","content":"the task, word for word"}),
    );
    let ids: Vec<String> = (0..40).map(|index| format!("call-{index}")).collect();
    for id in &ids {
        calls(&mut records, "long", &[id]);
        push(
            &mut records,
            "long",
            json!({"type":"tool_result","toolCallId":id,"name":"list_files","content":{"text":"x".repeat(8192)},"outcome":"success"}),
        );
    }
    let plan = context::plan_within_turn(&records, context::Summary::default()).unwrap();
    assert!(plan.within_turn);
    assert_eq!(plan.compacted, 0);
    assert_eq!(plan.retained, 1);
    let head = records.len() as u64;
    assert!(plan.cut < head, "{}", plan.cut);
    let kept = head - plan.cut;
    assert!(
        kept >= head / 5 && kept <= head / 3,
        "kept {kept} of {head}"
    );
    let summary = context::Summary {
        id: Some("summary".into()),
        cut: plan.cut,
        text: "SUMMARY".into(),
    };
    let view = context::project(&records, &summary, u64::MAX, None);
    let users: Vec<_> = view.iter().filter(|m| m["role"] == "user").collect();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0]["content"], "the task, word for word");
    let first_call = view
        .iter()
        .position(|m| m["tool_calls"].is_array())
        .unwrap();
    let request = view.iter().position(|m| m["role"] == "user").unwrap();
    assert!(request < first_call);
    assert_eq!(view[first_call + 1]["role"], "tool");
}

/// A committed summary is checked against `project`'s exact bytes every time its chat loads, so only
/// a chat turn's view reads tool results as text.
#[test]
fn a_chat_turn_reads_tool_results_as_text_and_a_summary_still_hashes_their_json() {
    let dir = tempfile::tempdir().unwrap();
    let mut records = vec![];
    push(
        &mut records,
        "run",
        json!({"type":"turn_started","content":"read it"}),
    );
    calls(&mut records, "run", &["read", "shot", "fail"]);
    let read = json!({"content":"1: a \"b\"\n2: c","path":"/w/f","offset":1,"lines":2,"nextOffset":null,"totalLines":2,"totalBytes":8,"truncated":false,"sha256":"a".repeat(64)});
    let shot = json!({"content":"{\"text\":[]}","truncated":false,"images":[{"type":"image","fileName":"s.png","mimeType":"image/png","path":"images/x.png","sha256":"b","bytes":1}]});
    let fail = json!({"error":"denied"});
    for (id, content) in [("read", &read), ("shot", &shot), ("fail", &fail)] {
        push(
            &mut records,
            "run",
            json!({"type":"tool_result","toolCallId":id,"name":"tool","content":content,"outcome":"success"}),
        );
    }
    push(
        &mut records,
        "run",
        json!({"type":"turn_ended","status":"completed"}),
    );
    let tool = |view: &[Value], id: &str| {
        view.iter().find(|m| m["tool_call_id"] == id).unwrap()["content"].clone()
    };
    let summary_view = context::project(&records, &context::Summary::default(), u64::MAX, None);
    assert_eq!(tool(&summary_view, "read"), read.to_string());
    assert_eq!(tool(&summary_view, "shot"), shot.to_string());
    assert_eq!(tool(&summary_view, "fail"), fail.to_string());
    let turn = context::messages_in(&records, dir.path()).unwrap();
    assert_eq!(tool(&turn, "read"), "1: a \"b\"\n2: c");
    assert_eq!(tool(&turn, "fail"), "Error: denied");
    let text = tool(&turn, "shot");
    assert!(
        text.as_str().unwrap().starts_with("{\"text\":[]}"),
        "{text}"
    );
    // The picture still follows its tool group in a message of its own.
    let last_tool = turn.iter().rposition(|m| m["role"] == "tool").unwrap();
    assert_eq!(turn[last_tool + 1]["role"], "user");
    assert!(turn[last_tool + 1]["content"][0]["text"]
        .as_str()
        .unwrap()
        .starts_with("Screenshots returned"));
    // Everything other than the tool results' text is the same in both views.
    assert_eq!(turn.len(), summary_view.len());
}

/// A screenshot is sent or not by how many the whole view holds. A view that stops at the cut must not
/// decide that again, or the summary request would not repeat what the chat's own request sent.
#[test]
fn the_view_up_to_a_cut_repeats_a_turns_request_screenshots_included() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("images")).unwrap();
    let mut records = vec![];
    closed(&mut records, "first");
    push(
        &mut records,
        "shots",
        json!({"type":"turn_started","content":"look"}),
    );
    let mut cut = 0;
    for index in 0..9 {
        let bytes = format!("picture {index}").into_bytes();
        let sha = crate::native::mcp::digest(&bytes);
        std::fs::write(dir.path().join(format!("images/{sha}.png")), &bytes).unwrap();
        let id = format!("shot-{index}");
        push(
            &mut records,
            "shots",
            json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":"computer","arguments":"{}"}}]}}),
        );
        push(
            &mut records,
            "shots",
            json!({"type":"tool_result","toolCallId":id,"outcome":"ok","content":{"images":[{"path":format!("images/{sha}.png"),"sha256":sha,"bytes":bytes.len(),"mimeType":"image/png"}]}}),
        );
        if index == 4 {
            cut = records.len() as u64;
        }
    }
    let style = context::TurnStyle::default();
    let whole = context::turn_view(&records, &context::Summary::default(), dir.path(), style);
    let shared = context::messages_through(
        &records,
        dir.path(),
        &context::Summary::default(),
        cut,
        true,
        style,
    );
    assert!(shared.len() < whole.len());
    assert_eq!(shared[..], whole[..shared.len()]);
    // Five of the nine are behind what the model is sent, so the first shots in this view are not sent,
    // though by themselves the five up to the cut would all have been.
    assert!(shared
        .iter()
        .any(|m| m.to_string().contains("older screenshot not sent")));
    let without = context::messages_through(
        &records,
        dir.path(),
        &context::Summary::default(),
        cut,
        false,
        style,
    );
    assert!(!json!(without).to_string().contains("image_url"));
}

#[test]
fn a_reply_reads_as_a_summary_only_under_one_of_its_headings() {
    for reply in [
        "Goal: fix it",
        "## Goal\nfix it",
        "**Next steps:**\n- one",
        "# Files changed\n- a.rs",
        "Some words first.\n\nCurrent state: fine",
        "### UNRESOLVED OR UNCERTAIN\nnothing",
    ] {
        assert!(super::reads_as_summary(reply), "{reply}");
    }
    for reply in [
        "",
        "Sure, I will go on with the next file now.",
        "Done! The tests pass.",
        "Done with the first part, moving on.",
        "Goals are nice to have.",
        "SUMMARY TEXT",
    ] {
        assert!(!super::reads_as_summary(reply), "{reply}");
    }
}

/// One ended turn of a chat: the send, the reply and the end, with the message id the webview names.
fn sent(records: &mut Vec<Value>, run: &str, message: &str, text: &str) {
    push(
        records,
        run,
        json!({"type":"turn_started","messageId":message,"content":text,"attachments":[]}),
    );
    push(
        records,
        run,
        json!({"type":"provider_message","message":{"role":"assistant","content":format!("reply to {text}")}}),
    );
    push(
        records,
        run,
        json!({"type":"turn_ended","status":"completed"}),
    );
}
fn withdraw(records: &mut Vec<Value>, run: &str) {
    push(
        records,
        "withdrawal",
        json!({"type":"turn_withdrawn","messageId":"send","withdrawnRunId":run,"reason":"edit"}),
    );
}

#[test]
fn a_withdrawn_turn_is_left_out_of_the_provider_view_and_the_rest_stays() {
    let mut records = vec![];
    sent(&mut records, "t1", "m1", "first question");
    sent(&mut records, "t2", "m2", "second question");
    push(
        &mut records,
        "restore",
        json!({"type":"checkpoint_restore_finished","restoreId":"restore","message":"Files were restored."}),
    );
    withdraw(&mut records, "t2");
    sent(&mut records, "t3", "m3", "second question, edited");
    let view = context::messages(&records).unwrap();
    let text = json!(view).to_string();
    assert!(text.contains("first question") && text.contains("reply to first question"));
    assert!(text.contains("second question, edited"));
    assert!(!text.contains("reply to second question\""), "{text}");
    assert!(!text.contains("\"second question\""), "{text}");
    // The restore notice has a run of its own, so the model still hears that files changed.
    assert!(text.contains("Files were restored."));
    assert_eq!(
        view.iter().filter(|m| m["role"] == "user").count(),
        2,
        "{text}"
    );
    // The chat turn's own view agrees.
    let dir = tempfile::tempdir().unwrap();
    let turn = context::messages_in(&records, dir.path()).unwrap();
    assert!(!json!(turn).to_string().contains("\"second question\""));
}

#[test]
fn a_withdrawn_turns_plan_does_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut records = vec![];
    sent(&mut records, "t1", "m1", "first question");
    push(
        &mut records,
        "t2",
        json!({"type":"turn_started","messageId":"m2","content":"plan it","attachments":[]}),
    );
    plan_call(&mut records, "t2", "withdrawn step");
    push(
        &mut records,
        "t2",
        json!({"type":"turn_ended","status":"completed"}),
    );
    withdraw(&mut records, "t2");
    sent(&mut records, "t3", "m3", "go on");
    let summary = context::Summary {
        id: Some("summary".into()),
        cut: 3,
        text: "first".into(),
    };
    let view = context::turn_view(&records, &summary, dir.path(), Default::default());
    assert!(!json!(view).to_string().contains("withdrawn step"));
    assert!(!json!(context::messages(&records).unwrap())
        .to_string()
        .contains("withdrawn step"));
    assert!(context::validate(&records, None).is_ok());
}

#[test]
fn a_summary_committed_before_a_withdrawn_turn_still_verifies() {
    let mut records = vec![];
    sent(&mut records, "t1", "m1", "one");
    sent(&mut records, "t2", "m2", "two");
    sent(&mut records, "t3", "m3", "three");
    let plan = context::plan(&records).unwrap();
    assert_eq!(plan.cut, 3);
    let head = records.last().unwrap()["seq"].as_u64().unwrap();
    push(
        &mut records,
        "c1",
        json!({"type":"compaction_started","compactionId":"c1","sourceHeadSeq":head,"coveredThroughSeq":plan.cut,"beforeContextJsonBytes":plan.before,"trigger":"manual"}),
    );
    push(
        &mut records,
        "c1",
        json!({"type":"compaction_committed","compactionId":"c1","sourceHeadSeq":head,"coveredThroughSeq":plan.cut,"previousCompactionId":null,"sourceContextSha256":context::hash(&plan.source),"summary":"one happened","beforeContextJsonBytes":plan.before,"afterContextJsonBytes":plan.before - 1,"compactedTurnCount":plan.compacted,"retainedTurnCount":plan.retained,"trigger":"manual"}),
    );
    assert_eq!(context::validate(&records, None).unwrap().cut, 3);
    let before = context::source(&records[..records.len()], &Default::default(), 3);
    sent(&mut records, "t4", "m4", "four");
    withdraw(&mut records, "t4");
    sent(&mut records, "t5", "m5", "four, edited");
    let summary = context::validate(&records, None).unwrap();
    assert_eq!(summary.id.as_deref(), Some("c1"));
    // The bytes a summary hashes do not change when later turns come and go.
    assert_eq!(context::source(&records, &Default::default(), 3), before);
    let text = json!(context::messages(&records).unwrap()).to_string();
    assert!(!text.contains("reply to four\"") && text.contains("four, edited"));
}

#[test]
fn a_summary_never_ends_inside_a_withdrawn_turn() {
    let build = |withdrawn: bool| {
        let mut records = vec![];
        sent(&mut records, "t1", "m1", "first question");
        push(
            &mut records,
            "t2",
            json!({"type":"turn_started","messageId":"m2","content":"plan it","attachments":[]}),
        );
        plan_call(&mut records, "t2", &"early step ".repeat(20));
        plan_call(&mut records, "t2", &"late step ".repeat(20_000));
        push(
            &mut records,
            "t2",
            json!({"type":"turn_ended","status":"completed"}),
        );
        let (first, last) = (4, records.len() as u64);
        if withdrawn {
            withdraw(&mut records, "t2");
        }
        sent(&mut records, "t3", "m3", "go on");
        (records, first, last)
    };
    // The same journal without a withdrawal may be cut between the two tool groups of t2 ...
    let (records, first, last) = build(false);
    let inside = cut(&records).unwrap();
    assert!(inside > first && inside < last, "{inside}");
    // ... and once t2 was taken back, no cut is strictly inside it.
    let (records, first, last) = build(true);
    let cut = cut(&records).unwrap();
    assert!(cut <= first || cut >= last, "{cut}");
}

fn group_copy(run: &str, tasks: usize, step: usize) -> Value {
    let tasks: Vec<Value> = (0..tasks)
        .map(|task| json!({"taskId":format!("task-{task}"),"title":format!("task {task}"),"status":"running","usage":{"requests":step}}))
        .collect();
    json!({"runId":run,"event":{"type":"delegation_group_updated","group":{"tasks":tasks,"revision":step}}})
}

#[test]
fn a_summary_request_sends_the_newest_copy_of_each_delegation_group_and_task() {
    let mut references =
        vec![json!({"runId":"root","event":{"type":"delegation_started","group":{}}})];
    for step in 0..400 {
        references.push(json!({"runId":"root","event":{"type":"delegation_task_updated","task":{"taskId":format!("task-{}", step % 20),"usage":{"requests":step}}}}));
        references.push(group_copy("root", 20, step));
    }
    references.push(group_copy("other", 2, 7));
    references
        .push(json!({"runId":"root","event":{"type":"delegation_finished","status":"completed"}}));
    let source = json!({"messages":[{"role":"user","content":"go"}],"delegationReferences":references,"coveredThroughSeq":9});
    let sent = context::sent_source(&source);
    let kept = sent["delegationReferences"].as_array().unwrap();
    // The first and last records, one copy of each task and one of each group.
    assert_eq!(kept.len(), 1 + 20 + 1 + 1 + 1, "{kept:?}");
    assert_eq!(kept[0]["event"]["type"], "delegation_started");
    assert_eq!(kept.last().unwrap()["event"]["type"], "delegation_finished");
    let groups: Vec<_> = kept
        .iter()
        .filter(|r| r["event"]["type"] == "delegation_group_updated")
        .collect();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["event"]["group"]["revision"], 399);
    assert_eq!(groups[1]["runId"], "other");
    let task = kept
        .iter()
        .find(|r| r["event"]["task"]["taskId"] == "task-3")
        .unwrap();
    assert_eq!(task["event"]["task"]["usage"]["requests"], 383);
    assert_eq!(sent["messages"], source["messages"]);
    assert!(sent.to_string().len() * 50 < source.to_string().len());
    // A source without delegation is sent as it is.
    let plain = json!({"messages":[{"role":"user","content":"go"}],"coveredThroughSeq":9});
    assert_eq!(context::sent_source(&plain), plain);
}

#[test]
fn a_source_too_big_for_one_request_keeps_its_first_and_newest_messages() {
    let mut messages = vec![json!({"role":"assistant","content":"PREVIOUS SUMMARY"})];
    for index in 0..2000 {
        messages
            .push(json!({"role":"user","content":format!("message {index} {}", "x".repeat(300))}));
    }
    let source = json!({"messages":messages,"noticeReferences":[],"outcomeReferences":[{"seq":1,"event":{"type":"turn_ended"}}],"coveredThroughSeq":4000});
    let budget = 64 * 1024;
    let sent = context::newest_source(&source, budget);
    let text = sent.to_string();
    assert!(text.len() <= budget + 1024, "{}", text.len());
    let kept = sent["messages"].as_array().unwrap();
    assert_eq!(kept[0]["content"], "PREVIOUS SUMMARY");
    assert!(kept[1]
        .as_str()
        .is_some_and(|note| note.contains("earlier entries left out")));
    assert!(kept.last().unwrap()["content"]
        .as_str()
        .unwrap()
        .starts_with("message 1999 "));
    let gone: usize = kept[1]
        .as_str()
        .unwrap()
        .trim_start_matches('[')
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(gone + kept.len() - 2, 2000);
    assert_eq!(sent["coveredThroughSeq"], 4000);
    assert_eq!(sent["outcomeReferences"], source["outcomeReferences"]);
    // What fits is sent as it is.
    assert_eq!(context::newest_source(&source, text.len() * 100), source);
}

#[test]
fn a_refusal_says_how_far_a_summary_source_narrows() {
    let refusal = "Provider rejected the request because it exceeds the model context window. This model's maximum context length is 196000 tokens. However, you requested 0 output tokens and your prompt contains at least 7306881 input tokens, for a total of at least 7306881 tokens. (parameter=input_tokens, value=7306881)";
    let sent = 20_000_000;
    let budget = super::narrower(refusal, sent).unwrap();
    // Half the window, by the bytes a token took in what was sent.
    assert_eq!(budget, sent * 98_000 / 7_306_881);
    // Without numbers it halves, and never asks for as much again.
    assert_eq!(
        super::narrower(
            "Provider rejected the request because it exceeds the model context window.",
            sent
        ),
        Some(sent / 2)
    );
    let odd = "Provider rejected the request because it exceeds the model context window. This model's maximum context length is 196000 tokens; your prompt contains at least 100000 input tokens";
    assert_eq!(super::narrower(odd, sent), Some(sent / 2));
    // Too little left to summarize anything.
    assert_eq!(super::narrower(refusal, 200_000), None);
}
