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
