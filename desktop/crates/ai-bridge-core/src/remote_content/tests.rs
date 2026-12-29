//! What a device that does not see contents gets, and what it may send back.

use super::*;
use serde_json::json;

const SECRET: &str = "launch codes 4711";

fn push(kind: MessageType, payload: Value) -> Envelope {
    let Value::Object(payload) = payload else {
        panic!("an object")
    };
    Envelope::to_session("s1", kind, payload)
}

fn shown(filter: &mut ContentFilter, envelope: &Envelope) -> Value {
    filter.outgoing(envelope).unwrap().payload.unwrap()
}

fn sent(kind: &str, id: &str, payload: Value) -> Envelope {
    Envelope::from_value(json!({ "type": kind, "requestId": id, "payload": payload })).unwrap()
}

/// The answer to a request of this kind.
fn answer(kind: &str, mut payload: Value) -> Value {
    let mut filter = ContentFilter::default();
    assert_eq!(
        filter.incoming(&mut sent(kind, "r1", json!({}))),
        Verdict::Pass
    );
    payload["requestId"] = "r1".into();
    let Value::Object(payload) = payload else {
        unreachable!()
    };
    shown(
        &mut filter,
        &Envelope::to_connection(MessageType::ACK, payload, None),
    )
}

fn record(seq: u64, event: Value) -> Value {
    json!({
        "schemaVersion": 1, "runtimeId": "native", "sessionId": "s1", "runId": "run", "seq": seq,
        "timestamp": "2026-12-29T10:00:00.000Z", "event": event,
        "provider": { "protocol": "openai_chat_completions", "raw": { "text": SECRET } },
    })
}

fn engine(filter: &mut ContentFilter, seq: u64, event: Value) -> Value {
    shown(filter, &push(MessageType::ENGINE_EVENT, record(seq, event)))["event"].clone()
}

#[test]
fn a_mark_has_one_length_and_is_the_same_for_the_same_line() {
    let text = "short\n\na much longer line of the file\r\nshort";
    let hidden = hide(text);
    let lines: Vec<&str> = hidden.split('\n').collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], lines[3]);
    assert_ne!(lines[0], lines[2].trim_end());
    assert_eq!(lines[1], "");
    assert!(lines[2].ends_with('\r'));
    assert_eq!(
        lines[0].chars().count(),
        lines[2].trim_end().chars().count()
    );
    assert!(holds_mark(lines[0]) && !hidden.contains("short"));
    assert!(!holds_mark("plain text") && !holds_mark("▒▒") && !holds_mark("████████"));
}

#[test]
fn a_file_shows_its_name_and_how_many_lines_it_has() {
    let file = answer(
        "READ_PROJECT_FILE",
        json!({ "path": "src/keys.rs", "content": format!("a\n{SECRET}\nb"), "size": 21 }),
    );
    assert_eq!(file["path"], "src/keys.rs");
    assert_eq!(file["size"], 21);
    let content = file["content"].as_str().unwrap();
    assert_eq!(content.lines().count(), 3);
    assert!(!content.contains("4711"));
}

#[test]
fn a_diff_keeps_its_files_and_counts_and_nothing_a_line_says() {
    let diff = "diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,3 @@ fn secret_name() {\n same\n--- looks like a header\n+++ and so does this\n tail\n\\ No newline at end of file\n";
    let hidden = hide_diff(diff);
    assert!(hidden.starts_with(
        "diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,3 @@\n"
    ));
    for word in ["secret_name", "same", "looks like", "so does", "tail"] {
        assert!(!hidden.contains(word), "{word}: {hidden}");
    }
    let signs: String = hidden
        .lines()
        .skip(5)
        .filter_map(|l| l.chars().next())
        .collect();
    assert_eq!(signs, " -+ \\");
    // The same text under its message.
    let status = answer("GET_GIT_DIFF", json!({ "diff": diff }));
    assert_eq!(status["diff"], hidden);
}

#[test]
fn the_list_of_changed_files_stays() {
    let payload = json!({
        "branch": "feature/login", "ahead": 2, "root": "D:\\Projects\\app",
        "files": [{ "path": "src/a.rs", "status": "modified", "added": 3, "removed": 1 },
            { "path": "b.rs", "index": ".", "worktree": "M", "kind": "changed" }],
        "untracked": ["new file.txt"],
    });
    let mut status = answer("GET_GIT_STATUS", payload.clone());
    status.as_object_mut().unwrap().remove("requestId");
    assert_eq!(status, payload);
}

#[test]
fn what_nobody_listed_is_hidden() {
    let made_up = answer(
        "GET_GIT_STATUS",
        json!({ "somethingNew": SECRET, "running": true }),
    );
    assert!(!made_up.to_string().contains("4711"), "{made_up}");
    assert_eq!(made_up["running"], true);
    // An answer to a request that is not known here is judged the same way.
    let mut filter = ContentFilter::default();
    let stray = Envelope::to_connection(
        MessageType::ACK,
        json!({ "requestId": "nobody", "content": SECRET })
            .as_object()
            .unwrap()
            .clone(),
        None,
    );
    assert!(!shown(&mut filter, &stray).to_string().contains("4711"));
    // And so is a kind this version does not have.
    let mut unknown = stray;
    unknown.kind = "NOT_A_KIND".into();
    assert!(!shown(&mut filter, &unknown).to_string().contains("4711"));
}

/// Whatever is added to the protocol: text under a key that says it is text never leaves, but for the
/// kinds that are listed as holding none, or as being the conversation.
#[test]
fn no_kind_lets_a_text_through_that_is_not_listed_for_it() {
    for kind in MessageType::ALL {
        if matches!(
            policy(*kind),
            Policy::Open | Policy::Conversation | Policy::Withheld
        ) || matches!(kind, MessageType::ACK | MessageType::ERROR)
        {
            continue;
        }
        let mut filter = ContentFilter::default();
        let out = shown(
            &mut filter,
            &push(
                *kind,
                json!({ "content": SECRET, "text": SECRET, "body": [SECRET], "deep": { "text": SECRET } }),
            ),
        );
        assert!(
            !out.to_string().contains("4711"),
            "{}: {out}",
            kind.as_ref()
        );
    }
}

#[test]
fn the_conversation_is_read_and_its_code_blocks_are_not() {
    let mut filter = ContentFilter::default();
    let asked = engine(
        &mut filter,
        1,
        json!({ "type": "turn_started", "messageId": "u", "content": "Fix the login" }),
    );
    assert_eq!(asked["content"], "Fix the login");
    let said = engine(
        &mut filter,
        2,
        json!({ "type": "assistant_message", "messageId": "m", "text": format!("Changed it:\n\n1. ```rust\n{SECRET}\n   ```\n\nDone.") }),
    );
    let text = said["text"].as_str().unwrap();
    assert!(text.starts_with("Changed it:\n\n1. ```rust\n") && text.ends_with("   ```\n\nDone."));
    assert!(!text.contains("4711"));
}

#[test]
fn a_block_is_hidden_while_it_streams_whatever_the_pieces() {
    let whole = format!("Here `x` is:\n```js\nlet a = '{SECRET}';\n\n```\nand that is all of it");
    for size in 1..12 {
        let mut filter = ContentFilter::default();
        engine(
            &mut filter,
            1,
            json!({ "type": "turn_started", "content": "go" }),
        );
        let letters: Vec<char> = whole.chars().collect();
        let mut out = String::new();
        for (index, piece) in letters.chunks(size).enumerate() {
            let delta = engine(
                &mut filter,
                2 + index as u64,
                json!({ "type": "text_delta", "messageId": "m", "text": piece.iter().collect::<String>() }),
            );
            out.push_str(delta["text"].as_str().unwrap());
        }
        assert!(
            !out.contains("4711") && !out.contains("let"),
            "{size}: {out}"
        );
        assert!(out.starts_with("Here `x` is:\n```js\n"), "{size}: {out}");
        assert!(
            out.ends_with("\n\n```\nand that is all of "),
            "{size}: {out}"
        );
    }
}

#[test]
fn a_page_that_joins_inside_a_block_does_not_see_the_rest_of_it() {
    // Nothing of this chat went by before: the piece may be code.
    let mut filter = ContentFilter::default();
    let piece = json!({ "type": "text_delta", "messageId": "m", "text": format!("{SECRET}\n") });
    let out = engine(&mut filter, 9, piece.clone());
    assert!(!out["text"].as_str().unwrap().contains("4711"));

    // One that loaded the chat first knows where it is.
    let mut filter = ContentFilter::default();
    filter.incoming(&mut sent("LOAD_SESSION", "r1", json!({})));
    let history = json!({ "requestId": "r1", "engineEvents": [
        record(1, json!({ "type": "turn_started", "messageId": "u", "content": "go" })),
        record(2, json!({ "type": "text_delta", "messageId": "m", "text": "Look:\n```\n" })),
    ]});
    let loaded = shown(
        &mut filter,
        &Envelope::to_connection(MessageType::ACK, history.as_object().unwrap().clone(), None),
    );
    assert_eq!(loaded["engineEvents"][1]["event"]["text"], "Look:\n```\n");
    let out = engine(&mut filter, 3, piece);
    assert!(!out["text"].as_str().unwrap().contains("4711"));
    let after = engine(
        &mut filter,
        4,
        json!({ "type": "text_delta", "messageId": "m", "text": "```\nplain words here\n" }),
    );
    assert_eq!(after["text"], "```\nplain words here\n");
}

#[test]
fn provider_frames_never_leave() {
    let mut filter = ContentFilter::default();
    let out = shown(
        &mut filter,
        &push(
            MessageType::ENGINE_EVENT,
            record(
                1,
                json!({ "type": "provider_message", "message": { "role": "tool", "pin": 4711, "content": SECRET } }),
            ),
        ),
    );
    assert!(out.get("provider").is_none());
    assert!(!out.to_string().contains("4711"), "{out}");
    assert_eq!(out["seq"], 1);
}

#[test]
fn an_edit_is_approved_by_its_file_and_its_counts() {
    let mut filter = ContentFilter::default();
    let card = engine(
        &mut filter,
        1,
        json!({ "type": "permission_requested", "requestId": "q", "toolCallId": "c", "name": "edit_file",
            "arguments": { "path": "/w/a.txt", "old_string": "one", "new_string": SECRET },
            "preview": { "tool": "edit_file", "path": "/w/a.txt", "before": "one\ntwo\n", "after": format!("{SECRET}\ntwo\n"), "createsFile": false } }),
    );
    assert_eq!(card["name"], "edit_file");
    assert_eq!(card["requestId"], "q");
    assert_eq!(card["preview"]["path"], "/w/a.txt");
    assert_eq!(card["preview"]["tool"], "edit_file");
    let lines = |key: &str| -> Vec<String> {
        card["preview"][key]
            .as_str()
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    let (before, after) = (lines("before"), lines("after"));
    assert_eq!((before.len(), after.len()), (2, 2));
    assert_ne!(before[0], after[0]);
    assert_eq!(before[1], after[1]);
    assert!(!card.to_string().contains("4711") && !card.to_string().contains("two"));
}

#[test]
fn a_command_is_shown_without_its_secrets_and_the_text_it_writes() {
    let mut filter = ContentFilter::default();
    let command = format!(
        "npm test -- --token=abcd1234efgh\ncat > .env <<'EOF'\nPASSWORD={SECRET}\nEOF\necho done"
    );
    let card = engine(
        &mut filter,
        1,
        json!({ "type": "permission_requested", "requestId": "q", "toolCallId": "c", "name": "run_command",
            "arguments": { "command": command }, "preview": { "command": command, "cwd": "/w", "sandbox": { "mode": "off" } } }),
    );
    let shown = card["preview"]["command"].as_str().unwrap();
    assert!(shown.starts_with("npm test -- --token="), "{shown}");
    assert!(shown.contains("cat > .env <<'EOF'\n") && shown.ends_with("\nEOF\necho done"));
    assert!(
        !shown.contains("abcd1234") && !shown.contains("4711"),
        "{shown}"
    );
    assert_eq!(card["preview"]["cwd"], "/w");
    assert_eq!(card["preview"]["sandbox"]["mode"], "off");
    let powershell = show_command("Set-Content a.txt @'\nhidden words\n'@\nGet-Date");
    assert!(!powershell.contains("hidden words") && powershell.ends_with("'@\nGet-Date"));
}

#[test]
fn what_a_tool_answers_is_hidden_and_how_it_went_is_not() {
    let mut filter = ContentFilter::default();
    let result = engine(
        &mut filter,
        1,
        json!({ "type": "tool_result", "toolCallId": "c", "name": "run_command", "isError": false, "outcome": "completed",
            "content": { "exitCode": 1, "success": false, "stdout": SECRET, "stderr": SECRET, "stdoutPath": "/o/out",
                "structuredContent": { "pin": 4711 } } }),
    );
    assert_eq!(result["content"]["exitCode"], 1);
    assert_eq!(result["content"]["success"], false);
    assert_eq!(result["content"]["stdoutPath"], "/o/out");
    assert_eq!(result["outcome"], "completed");
    assert!(!result.to_string().contains("4711"), "{result}");
    let output = engine(
        &mut filter,
        2,
        json!({ "type": "tool_output_delta", "toolCallId": "c", "stream": "stdout", "text": SECRET }),
    );
    assert!(!output.to_string().contains("4711"));
    assert_eq!(output["stream"], "stdout");
}

#[test]
fn a_question_is_read_so_that_it_can_be_answered() {
    let mut filter = ContentFilter::default();
    let arguments = json!({ "questions": [{ "question": "Which database?", "header": "Store",
        "options": [{ "label": "SQLite", "description": "One file, no server." }] }] });
    let card = engine(
        &mut filter,
        1,
        json!({ "type": "permission_requested", "requestId": "q", "toolCallId": "c", "name": "ask_user",
            "arguments": arguments, "preview": arguments }),
    );
    assert_eq!(card["arguments"], arguments);
    assert_eq!(card["preview"], arguments);
}

#[test]
fn claude_code_entries_are_looked_at_by_their_parts() {
    let mut filter = ContentFilter::default();
    let mut cli = |entry: Value| shown(&mut filter, &push(MessageType::CLI_EVENT, entry));
    let said = cli(
        json!({ "type": "assistant", "uuid": "u1", "message": { "role": "assistant", "content": [
            { "type": "text", "text": "I will change the file." },
            { "type": "tool_use", "id": "t1", "name": "Edit", "input": { "file_path": "/w/a", "old_string": "x", "new_string": SECRET } },
        ]}}),
    );
    assert_eq!(
        said["message"]["content"][0]["text"],
        "I will change the file."
    );
    assert_eq!(said["message"]["content"][1]["name"], "Edit");
    assert_eq!(said["message"]["content"][1]["input"]["file_path"], "/w/a");
    assert!(!said.to_string().contains("4711"), "{said}");

    let result = cli(
        json!({ "type": "user", "uuid": "u2", "message": { "role": "user", "content": [
        { "type": "tool_result", "tool_use_id": "t1", "content": SECRET } ] },
        "toolUseResult": { "filePath": "/w/a", "originalFile": SECRET,
            "structuredPatch": [{ "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1, "lines": ["-x", format!("+{SECRET}")] }] } }),
    );
    assert_eq!(result["message"]["content"][0]["tool_use_id"], "t1");
    let lines = &result["toolUseResult"]["structuredPatch"][0]["lines"];
    assert!(
        lines[0].as_str().unwrap().starts_with('-') && lines[1].as_str().unwrap().starts_with('+')
    );
    assert!(!result.to_string().contains("4711"), "{result}");

    let declined = crate::chat::tool_decision::USER_DECLINED_PREFIX;
    let refused = cli(
        json!({ "type": "user", "message": { "role": "user", "content": [
        { "type": "tool_result", "tool_use_id": "t1", "content": declined } ] } }),
    );
    assert_eq!(refused["message"]["content"][0]["content"], declined);

    let summary = cli(
        json!({ "type": "user", "isCompactSummary": true, "message": { "role": "user", "content": SECRET } }),
    );
    assert!(!summary.to_string().contains("4711"));

    let ask = cli(
        json!({ "type": "control_request", "request_id": "q1", "request": { "subtype": "can_use_tool",
        "tool_name": "Bash", "input": { "command": "ls -la" }, "permission_suggestions": [{ "type": "addRules", "behavior": "allow",
            "rules": [{ "toolName": "Bash", "ruleContent": "ls:*" }] }] } }),
    );
    assert_eq!(ask["request"]["tool_name"], "Bash");
    assert_eq!(ask["request"]["subtype"], "can_use_tool");
    assert_eq!(ask["request"]["input"]["command"], "ls -la");
    assert_eq!(
        ask["request"]["permission_suggestions"][0]["rules"][0]["ruleContent"],
        "ls:*"
    );
}

#[test]
fn claude_code_streams_the_same_way() {
    let mut filter = ContentFilter::default();
    let mut cli = |event: Value| {
        shown(
            &mut filter,
            &push(
                MessageType::CLI_EVENT,
                json!({ "type": "stream_event", "session_id": "s1", "event": event }),
            ),
        )["event"]
            .clone()
    };
    let text = |text: &str| json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } });
    assert!(
        !cli(text(SECRET)).to_string().contains("4711"),
        "joined inside a block"
    );
    cli(
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
    );
    assert_eq!(cli(text("See:\n``"))["delta"]["text"], "See:\n");
    assert_eq!(cli(text("`\n"))["delta"]["text"], "```\n");
    assert!(!cli(text(&format!("{SECRET}\n")))
        .to_string()
        .contains("4711"));
    let input = cli(
        json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "input_json_delta", "partial_json": SECRET } }),
    );
    assert_eq!(input["delta"]["partial_json"], "");
}

#[test]
fn keys_in_a_sentence_are_hidden() {
    for (text, secret) in [
        ("the key is sk-abcdefghijklmnop1234 now", "abcdefgh"),
        ("password: hunter2024 works", "hunter2024"),
        ("şifre = gizli1234", "gizli1234"),
        ("clone https://me:pa55word@example.com/x.git", "pa55word"),
        ("send Bearer abcdefghijklmnop", "abcdefghijkl"),
    ] {
        let out = prose(text);
        assert!(!out.contains(secret), "{out}");
        assert!(holds_mark(&out), "{out}");
    }
    assert_eq!(
        prose("The token count is fine."),
        "The token count is fine."
    );
}

#[test]
fn settings_work_without_showing_what_they_hold() {
    let settings = answer(
        "GET_SETTINGS",
        json!({ "settings": { "theme": "dark", "cliPath": "C:\\claude.exe", "env": { "API": SECRET }, "apiToken": SECRET } }),
    );
    assert_eq!(settings["settings"]["theme"], "dark");
    assert_eq!(settings["settings"]["cliPath"], "C:\\claude.exe");
    assert!(!settings.to_string().contains("4711"), "{settings}");
}

#[test]
fn mail_shows_only_that_there_is_some() {
    let mail = answer(
        "GET_MAIL",
        json!({ "enabled": true, "mails": [{ "id": "A1", "subject": SECRET, "from": "Ada", "summary": SECRET, "needsReply": true }] }),
    );
    assert_eq!(mail["mails"][0]["needsReply"], true);
    assert!(!mail.to_string().contains("4711") && !mail.to_string().contains("Ada"));
}

#[test]
fn an_issue_has_its_title_and_not_its_text() {
    let issue = answer(
        "GET_JIRA_ISSUE",
        json!({ "issue": { "key": "ABC-1", "summary": "Fix the login page", "description": SECRET } }),
    );
    assert_eq!(issue["issue"]["key"], "ABC-1");
    assert_eq!(issue["issue"]["summary"], "Fix the login page");
    assert!(!issue.to_string().contains("4711"));
}

#[test]
fn the_terminal_and_the_search_inside_files_are_not_there() {
    let mut filter = ContentFilter::default();
    for kind in [
        "TERMINAL_OPEN",
        "TERMINAL_WRITE",
        "SEARCH_PROJECT_CONTENT",
        "GET_NATIVE_IMAGE",
        "GET_WINDOWS_USER_ENV",
    ] {
        let asked = filter.incoming(&mut sent(kind, "r", json!({})));
        assert!(matches!(asked, Verdict::Refuse(..)), "{kind}");
    }
    let output = push(MessageType::TERMINAL_OUTPUT, json!({ "data": SECRET }));
    assert!(filter.outgoing(&output).is_none());
}

#[test]
fn hidden_text_never_comes_back_as_the_users_own() {
    let mut filter = ContentFilter::default();
    let mut save = sent(
        "SAVE_NOTE",
        "r1",
        json!({ "id": "n", "text": format!("x {}", mark("line")) }),
    );
    assert!(matches!(
        filter.incoming(&mut save),
        Verdict::Refuse(_, true)
    ));
    let mut plain = sent("SAVE_NOTE", "r2", json!({ "text": "a new note" }));
    assert_eq!(filter.incoming(&mut plain), Verdict::Pass);

    // An approval goes through; what the card was shown stays behind, so the original is used.
    let mut allow = sent(
        "TOOL_RESPONSE",
        "r3",
        json!({ "approved": true, "updatedInput": { "file_path": "/w/a", "content": hide("whole file") } }),
    );
    assert_eq!(filter.incoming(&mut allow), Verdict::Pass);
    assert_eq!(allow.payload, Some(json!({ "approved": true })));
}

#[test]
fn a_command_of_the_user_runs_from_the_device_with_its_hidden_lines() {
    let mut filter = ContentFilter::default();
    filter.incoming(&mut sent("GET_NATIVE_COMMANDS", "r1", json!({})));
    let body =
        format!("Look at this:\n\n```\n    {SECRET}\nmore\n```\n\n## The task\n\n$ARGUMENTS");
    let list = json!({ "requestId": "r1", "commands": [], "skills": [{ "name": "tidy", "description": "Tidy up", "body": body }] });
    let list = shown(
        &mut filter,
        &Envelope::to_connection(MessageType::ACK, list.as_object().unwrap().clone(), None),
    );
    let given = list["skills"][0]["body"].as_str().unwrap();
    assert!(given.starts_with("Look at this:") && given.ends_with("$ARGUMENTS"));
    assert!(!given.contains("4711") && holds_mark(given));

    // The page puts the argument in and sends the text as the user's message.
    let send = |text: &str| sent("SEND_MESSAGE", "r2", json!({ "content": text }));
    let mut message = send(&given.replace("$ARGUMENTS", "the login"));
    assert_eq!(filter.incoming(&mut message), Verdict::Pass);
    let got = message.payload.unwrap();
    assert_eq!(got["content"], body.replace("$ARGUMENTS", "the login"));

    // Hidden text from anywhere else is still refused.
    let mut other = send(&format!("Write {}", mark("another line")));
    assert!(matches!(filter.incoming(&mut other), Verdict::Refuse(..)));
}
