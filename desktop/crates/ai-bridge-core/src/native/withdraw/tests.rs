use super::*;
use crate::native::tools::files;

fn push(records: &mut Vec<Value>, run: &str, event: Value) {
    records.push(json!({"schemaVersion":1,"runtimeId":"native","sessionId":"fixture","runId":run,"seq":records.len()+1,"timestamp":"2026-11-05T00:00:00Z","event":event}));
}
fn start(records: &mut Vec<Value>, run: &str, message: &str, extra: Value) {
    let mut event = json!({"type":"turn_started","messageId":message,"content":format!("text {message}"),"attachments":[]});
    for (key, value) in extra.as_object().into_iter().flatten() {
        event[key] = value.clone();
    }
    push(records, run, event);
}
fn end(records: &mut Vec<Value>, run: &str) {
    push(
        records,
        run,
        json!({"type":"provider_message","message":{"role":"assistant","content":"answer"}}),
    );
    push(
        records,
        run,
        json!({"type":"turn_ended","status":"completed"}),
    );
}
/// Two ended turns, the second the one a user could send again.
fn two() -> Vec<Value> {
    let mut records = vec![];
    start(&mut records, "run-1", "m1", json!({}));
    end(&mut records, "run-1");
    start(&mut records, "run-2", "m2", json!({}));
    end(&mut records, "run-2");
    records
}
fn refused(records: &[Value], message: &str) -> String {
    target(records, message).unwrap_err()
}

#[test]
fn the_last_ended_turn_may_be_taken_back() {
    let records = two();
    assert_eq!(target(&records, "m2").unwrap(), (3, "run-2".to_owned()));
    // A failed or cancelled turn is the main use, and ended all the same.
    let mut failed = vec![];
    start(&mut failed, "run-1", "m1", json!({}));
    push(
        &mut failed,
        "run-1",
        json!({"type":"turn_ended","status":"failed"}),
    );
    assert!(target(&failed, "m1").is_ok());
}

#[test]
fn a_turn_that_is_not_the_last_unknown_or_running_is_refused() {
    let records = two();
    assert_eq!(
        refused(&records, "m1"),
        "Only the last reply can be regenerated."
    );
    assert_eq!(
        refused(&records, "nope"),
        "That message is not in this chat."
    );
    assert_eq!(refused(&[], "m1"), "That message is not in this chat.");
    let mut running = vec![];
    start(&mut running, "run-1", "m1", json!({}));
    push(
        &mut running,
        "run-1",
        json!({"type":"provider_message","message":{"role":"assistant","content":"so far"}}),
    );
    assert_eq!(refused(&running, "m1"), "The reply is still running.");
}

#[test]
fn a_turn_already_replaced_is_refused() {
    let mut records = two();
    push(
        &mut records,
        "w-1",
        json!({"type":"turn_withdrawn","messageId":"m2","withdrawnRunId":"run-2","reason":"edit"}),
    );
    assert_eq!(refused(&records, "m2"), "That reply was already replaced.");
}

#[test]
fn only_a_message_the_user_sent_can_be_sent_again() {
    let mut records = vec![];
    start(&mut records, "run-1", "m1", json!({"origin":"goal"}));
    end(&mut records, "run-1");
    assert_eq!(
        refused(&records, "m1"),
        "Only a message you sent can be sent again."
    );
}

#[test]
fn a_turn_with_tasks_a_plan_or_a_goal_is_refused() {
    for kind in ["delegation_started", "task_plan_proposed", "goal_set"] {
        let mut records = vec![];
        start(&mut records, "run-1", "m1", json!({}));
        push(&mut records, "run-1", json!({"type":kind}));
        end(&mut records, "run-1");
        assert_eq!(
            refused(&records, "m1"),
            "This turn started tasks, a plan or a goal; use Fork conversation from here instead.",
            "{kind}"
        );
    }
}

#[test]
fn a_turn_with_an_uncertain_outside_effect_is_refused() {
    let mut records = vec![];
    start(&mut records, "run-1", "m1", json!({}));
    push(
        &mut records,
        "run-1",
        json!({"type":"mcp_uncertain","toolCallId":"call-1","serverId":"s","message":"unsure"}),
    );
    end(&mut records, "run-1");
    assert_eq!(
        refused(&records, "m1"),
        "A tool of this turn may have changed something outside the chat; use Fork conversation from here instead."
    );
}

#[test]
fn a_chat_summarized_after_the_turn_started_is_refused() {
    let mut records = vec![];
    start(&mut records, "run-1", "m1", json!({}));
    end(&mut records, "run-1");
    push(
        &mut records,
        "c-1",
        json!({"type":"compaction_started","compactionId":"c-1"}),
    );
    assert_eq!(
        refused(&records, "m1"),
        "The chat was summarized after this reply; use Fork conversation from here instead."
    );
    // A summary from before the turn does not matter.
    let mut earlier = vec![];
    push(
        &mut earlier,
        "c-1",
        json!({"type":"compaction_started","compactionId":"c-1"}),
    );
    start(&mut earlier, "run-1", "m1", json!({}));
    end(&mut earlier, "run-1");
    assert!(target(&earlier, "m1").is_ok());
}

#[test]
fn a_team_template_or_a_working_goal_is_refused() {
    let mut records = vec![];
    start(
        &mut records,
        "run-1",
        "m1",
        json!({"attachments":[{"type":"team","id":"t"}]}),
    );
    end(&mut records, "run-1");
    assert_eq!(
        refused(&records, "m1"),
        "A message with a team template cannot be sent again; use Fork conversation from here."
    );
    // A goal an earlier turn set is still working, and a turn would run beside it.
    let mut goal = vec![];
    start(&mut goal, "run-1", "m1", json!({}));
    push(
        &mut goal,
        "run-1",
        json!({"type":"goal_set","goalId":"g","objective":"ship"}),
    );
    end(&mut goal, "run-1");
    start(&mut goal, "run-2", "m2", json!({}));
    end(&mut goal, "run-2");
    assert_eq!(refused(&goal, "m2"), "Pause the goal first.");
    push(
        &mut goal,
        "run-1",
        json!({"type":"goal_updated","goalId":"g","status":"paused","turnsUsed":1}),
    );
    assert!(target(&goal, "m2").is_ok());
}

fn stored_image(dir: &Path, bytes: &[u8]) -> Value {
    let hash = crate::native::mcp::digest(bytes);
    std::fs::create_dir_all(dir.join("images")).unwrap();
    std::fs::write(dir.join("images").join(format!("{hash}.png")), bytes).unwrap();
    json!({"type":"image","fileName":"shot.png","mimeType":"image/png","path":format!("images/{hash}.png"),"sha256":hash,"bytes":bytes.len()})
}
fn stored_file(dir: &Path, text: &str) -> Value {
    let hash = files::hash(text.as_bytes());
    std::fs::create_dir_all(dir.join("files")).unwrap();
    std::fs::write(dir.join("files").join(format!("{hash}.txt")), text).unwrap();
    json!({"type":"file","fileName":"notes.txt","sourcePath":"C:\\old\\notes.txt","encoding":"utf-8","path":format!("files/{hash}.txt"),"sha256":hash,"bytes":text.len()})
}

#[test]
fn an_image_comes_back_as_the_same_bytes() {
    use base64::Engine as _;
    let dir = tempfile::tempdir().unwrap();
    let bytes = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
    let stored = stored_image(dir.path(), &bytes);
    let sent = resend_attachments(dir.path(), &[stored.clone()]).unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], "image");
    assert_eq!(sent[0]["fileName"], "shot.png");
    assert_eq!(sent[0]["mimeType"], "image/png");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(sent[0]["base64"].as_str().unwrap())
            .unwrap(),
        bytes
    );
    // What the store accepts for a typed send, it accepts here.
    crate::native::validate_attachments(&sent).unwrap();
    // A byte that changed on disk is refused, not sent.
    std::fs::write(
        dir.path().join(stored["path"].as_str().unwrap()),
        [9u8, 9, 9],
    )
    .unwrap();
    assert_eq!(
        resend_attachments(dir.path(), &[stored]).unwrap_err(),
        "A stored attachment of this message is missing or changed."
    );
}

#[test]
fn a_claimed_source_path_counts_only_for_a_file_the_chat_already_stored() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let file = elsewhere.path().join("notes.txt");
    std::fs::write(&file, "fresh").unwrap();
    // A new attachment names itself, whatever path it claims to come from.
    let fresh = json!({"type":"file","fileName":"notes.txt","absolutePath":file.to_str().unwrap(),"sourcePath":"/etc/passwd"});
    let saved = crate::native::save_attachments(dir.path(), &[fresh]).unwrap();
    assert_eq!(saved[0]["sourcePath"], file.to_str().unwrap());
    // A message sent again carries the path of its first send.
    let stored = stored_file(dir.path(), "the notes a user attached");
    let resent = resend_attachments(dir.path(), &[stored]).unwrap();
    let saved = crate::native::save_attachments(dir.path(), &resent).unwrap();
    assert_eq!(saved[0]["sourcePath"], "C:\\old\\notes.txt");
}

#[test]
fn a_text_file_comes_back_as_its_stored_copy_and_passes_the_send_checks() {
    let dir = tempfile::tempdir().unwrap();
    let stored = stored_file(dir.path(), "the notes a user attached");
    let sent = resend_attachments(dir.path(), &[stored.clone()]).unwrap();
    assert_eq!(sent[0]["type"], "file");
    assert_eq!(sent[0]["fileName"], "notes.txt");
    assert_eq!(sent[0]["sourcePath"], "C:\\old\\notes.txt");
    let path = sent[0]["absolutePath"].as_str().unwrap().to_owned();
    assert!(Path::new(&path).starts_with(dir.path().join("files")));
    // The same checks a typed send runs accept a path inside the chat's own folder.
    crate::native::validate_attachments(&sent).unwrap();
    // A missing or changed copy is refused.
    std::fs::write(&path, "changed").unwrap();
    assert!(resend_attachments(dir.path(), &[stored.clone()]).is_err());
    std::fs::remove_file(&path).unwrap();
    assert!(resend_attachments(dir.path(), &[stored]).is_err());
    // A path that is not the recorded hash is never followed.
    let mut odd = stored_file(dir.path(), "again");
    odd["path"] = json!("files/../../elsewhere.txt");
    assert!(resend_attachments(dir.path(), &[odd]).is_err());
    assert!(resend_attachments(dir.path(), &[json!({"type":"folder"})]).is_err());
}

/// A turn the user stopped while the model was still being asked: what a run holds before a reply.
fn stopped_before_a_reply(records: &mut Vec<Value>, run: &str, message: &str) {
    start(records, run, message, json!({}));
    push(
        records,
        run,
        json!({"type":"prompt_context","rules":[],"skipped":[]}),
    );
    push(
        records,
        run,
        json!({"type":"provider_request","requestId":"q1","purpose":"chat"}),
    );
    push(
        records,
        run,
        json!({"type":"provider_retry","requestId":"q1","attempt":1}),
    );
    push(
        records,
        run,
        json!({"type":"turn_ended","status":"cancelled"}),
    );
}

#[test]
fn a_turn_stopped_before_the_model_answered_goes_back() {
    let mut records = two();
    stopped_before_a_reply(&mut records, "run-3", "m3");
    assert_eq!(
        stopped_target(&records, "m3").unwrap(),
        (6, "run-3".to_owned())
    );
}

#[test]
fn a_stopped_turn_the_model_had_answered_stays() {
    for event in [
        json!({"type":"text_delta","text":"Hel"}),
        json!({"type":"reasoning_delta","text":"Let me"}),
        json!({"type":"tool_call","toolCallId":"t1","name":"read_file"}),
        json!({"type":"provider_message","message":{"role":"assistant","content":"so far"}}),
    ] {
        let mut records = vec![];
        start(&mut records, "run-1", "m1", json!({}));
        push(&mut records, "run-1", event.clone());
        push(
            &mut records,
            "run-1",
            json!({"type":"turn_ended","status":"cancelled"}),
        );
        let refused = stopped_target(&records, "m1").unwrap_err();
        assert!(
            refused.starts_with("The model had already answered"),
            "{event}: {refused}"
        );
    }
}

#[test]
fn only_the_last_stopped_turn_the_user_sent_goes_back() {
    // Not stopped: an ended reply, or one still running.
    assert_eq!(
        stopped_target(&two(), "m2").unwrap_err(),
        "The reply was not stopped."
    );
    let mut running = vec![];
    start(&mut running, "run-1", "m1", json!({}));
    assert_eq!(
        stopped_target(&running, "m1").unwrap_err(),
        "The reply is still running."
    );
    // Not the last message of the chat.
    let mut records = vec![];
    stopped_before_a_reply(&mut records, "run-1", "m1");
    start(&mut records, "run-2", "m2", json!({}));
    assert_eq!(
        stopped_target(&records, "m1").unwrap_err(),
        "That message is not the last of this chat."
    );
    // A goal's or a schedule's turn was not typed into this composer.
    let mut goal = vec![];
    start(&mut goal, "run-1", "m1", json!({"origin":{"kind":"goal"}}));
    push(
        &mut goal,
        "run-1",
        json!({"type":"turn_ended","status":"cancelled"}),
    );
    assert_eq!(
        stopped_target(&goal, "m1").unwrap_err(),
        "Only a message you sent goes back to the composer."
    );
    // Taken back once.
    let mut twice = vec![];
    stopped_before_a_reply(&mut twice, "run-1", "m1");
    push(
        &mut twice,
        "withdraw",
        json!({"type":"turn_withdrawn","messageId":"m1","withdrawnRunId":"run-1","reason":"stopped"}),
    );
    assert_eq!(
        stopped_target(&twice, "m1").unwrap_err(),
        "That reply was already taken back."
    );
}
