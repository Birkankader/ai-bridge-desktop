//! Command hooks through the real loop: temporary home/workspace, real shell commands.
use super::{answer, configure, events, turn, wait_event, Gateway, Reply};
use crate::tasks::{TurnRequest, Work};
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::time::Duration;

/// Wait for the card of one exact tool call, so a card from an earlier turn cannot satisfy it.
async fn wait_tool_card(rig: &TestRig, call: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(event) = events(rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested"
                    && event["event"]["toolCallId"] == json!(call)
            }) {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no approval card for {call}"))
}

/// Write the global hooks file and grant exactly those bytes, as the user's Enable click does.
fn install(rig: &TestRig, document: Value) {
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("native-hooks.json"), document.to_string()).unwrap();
    rig.services.native.hooks.enable_as_shown().unwrap();
}

/// A command that exits 2 with `reason` on stderr.
fn block(reason: &str) -> String {
    if cfg!(windows) {
        format!("[Console]::Error.WriteLine('{reason}'); exit 2")
    } else {
        format!("printf '%s\\n' '{reason}' >&2; exit 2")
    }
}

/// A command that prints one JSON object and exits 0.
fn speak(json_text: &str) -> String {
    if cfg!(windows) {
        format!("Write-Output '{json_text}'")
    } else {
        format!("printf '%s\\n' '{json_text}'")
    }
}

fn quiet() -> &'static str {
    "exit 0"
}

/// The root delegates one read-only task (no worktree, so no Git) and then answers with text; the
/// child's request is held until `release` gets a permit. Children run beside the root under their
/// own limit, so this is what makes the root wait for one.
async fn held_child_gateway() -> (Gateway, std::sync::Arc<tokio::sync::Semaphore>) {
    use tokio::io::AsyncWriteExt;
    let listener = super::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let release = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let (seen, gate) = (requests.clone(), release.clone());
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (seen, gate) = (seen.clone(), gate.clone());
            tokio::spawn(async move {
                let (_, body) = super::request(&mut socket).await;
                seen.lock().unwrap().push(body.clone());
                let messages = body["messages"].as_array().unwrap();
                let child = messages
                    .iter()
                    .find(|message| message["role"] == "user")
                    .and_then(|message| message["content"].as_str())
                    .is_some_and(|seed| seed.contains("independent child coding task"));
                let reply = if child {
                    gate.acquire().await.unwrap().forget();
                    Reply::final_text("What changed\nNothing\nWhy this approach\nAsked\nHow it was verified\nRead\nRisks and open questions\nNone")
                } else if messages.iter().any(|message| message["role"] == "tool") {
                    Reply::final_text("synthesis")
                } else {
                    Reply::tools(vec![(
                        "d1",
                        "delegate_task",
                        json!({"title":"Alpha","prompt":"CHILD_ALPHA","read_only":true}),
                    )])
                };
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            reply.body.len(),
                            reply.body
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    (
        Gateway {
            endpoint,
            requests,
            task,
        },
        release,
    )
}

fn records(rig: &TestRig, cwd: &str, session: &str) -> Vec<Value> {
    rig.services.native.store.read(cwd, session).unwrap()
}

fn hook_rows<'a>(records: &'a [Value], event: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|record| {
            record["event"]["type"] == "hook_run" && record["event"]["hookEvent"] == json!(event)
        })
        .collect()
}

#[tokio::test]
async fn plain_stdout_is_context_only_for_the_two_events_that_add_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-plain-stdout");
    let session = "hook-plain-stdout";
    let note = if cfg!(windows) {
        "Write-Output 'PLAIN HOOK NOTE'"
    } else {
        "printf '%s\\n' 'PLAIN HOOK NOTE'"
    };
    install(
        &rig,
        json!({"hooks":{
            "SessionStart":[{"hooks":[{"type":"command","command":note}]}],
            "Stop":[{"hooks":[{"type":"command","command":note}]}]
        }}),
    );
    let gateway = Gateway::new(vec![Reply::final_text("ok")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "start"), "plain-stdout")
        .await
        .unwrap();
    assert!(gateway.requests.lock().unwrap()[0]
        .to_string()
        .contains("PLAIN HOOK NOTE"));
    let records = records(&rig, &cwd, session);
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "hook_context"
            && record["event"]["hookEvent"] == "SessionStart"
            && record["event"]["text"]
                .as_str()
                .unwrap()
                .contains("PLAIN HOOK NOTE")));
    // The same stdout on `Stop` is ignored: only a decision means anything there.
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "hook_context"
            && record["event"]["hookEvent"] == "Stop"));
    assert_eq!(
        hook_rows(&records, "SessionStart")[0]["event"]["context"],
        true
    );
    assert_eq!(hook_rows(&records, "Stop")[0]["event"]["context"], false);
}

#[tokio::test]
async fn an_ask_forces_the_card_over_a_session_grant() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-ask-grant");
    let session = "hook-ask-grant";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"first.txt","content":"one"}),
        )]),
        Reply::final_text("first done"),
        Reply::tools(vec![(
            "w2",
            "write_file",
            json!({"path":"second.txt","content":"two"}),
        )]),
        Reply::final_text("second done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    // First turn: allow edits for this chat, so the next write would normally need no card.
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let first = tokio::spawn(async move {
        native
            .execute(turn(session, &task_cwd, "first"), "grant-1")
            .await
    });
    let permission = wait_tool_card(&rig, "w1").await;
    super::answer_session(&rig.services.native, &permission, true).unwrap();
    first.await.unwrap().unwrap();
    assert!(std::path::Path::new(&cwd).join("first.txt").exists());

    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"write_file","hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask"}}"#
        )}]}]}}),
    );
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let second = tokio::spawn(async move {
        native
            .execute(turn(session, &task_cwd, "second"), "grant-2")
            .await
    });
    // The session grant would have skipped the card; the hook's `ask` forces it anyway.
    let card = wait_tool_card(&rig, "w2").await;
    // Outside full access a card needs no explanation.
    assert!(card["event"]["preview"].get("askReason").is_none());
    answer(&rig.services.native, &card, true).unwrap();
    second.await.unwrap().unwrap();
    assert!(std::path::Path::new(&cwd).join("second.txt").exists());
    let records = records(&rig, &cwd, session);
    assert_eq!(
        hook_rows(&records, "PreToolUse")[0]["event"]["decision"],
        "ask"
    );
}

#[tokio::test]
async fn an_ask_forces_the_card_in_bypass_mode_too() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-ask-bypass");
    let session = "hook-ask-bypass";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"file.txt","content":"one"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"write_file","hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask"}}"#
        )}]}]}}),
    );
    let native = rig.services.native.clone();
    let mut request = turn(session, &cwd, "write");
    request.mode = Some("bypass".into());
    let running = tokio::spawn(async move { native.execute(request, "ask-bypass").await });
    let card = wait_tool_card(&rig, "w1").await;
    // Full access turned approvals off, so the card has to say why it is here.
    assert_eq!(card["event"]["preview"]["askReason"], json!("hook"));
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert!(!std::path::Path::new(&cwd).join("file.txt").exists());
}

#[tokio::test]
async fn a_pre_tool_deny_stops_before_preparation_and_nothing_runs() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-pre-deny");
    let session = "hook-pre-deny";
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"write_file","hooks":[{"type":"command","command":block("the guard said no")}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"created.txt","content":"should not exist"}),
        )]),
        Reply::final_text("understood"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write it"), "hook-deny")
        .await
        .unwrap();

    // The tool was never prepared, so the file does not exist and no card was shown.
    assert!(!std::path::Path::new(&cwd).join("created.txt").exists());
    let records = records(&rig, &cwd, session);
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(result["event"]["outcome"], "not_started");
    assert!(result["event"]["content"]["error"]
        .as_str()
        .unwrap()
        .contains("guard said no"));
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "permission_requested"));
    let runs = hook_rows(&records, "PreToolUse");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["event"]["decision"], "block");
    assert_eq!(runs[0]["event"]["exitCode"], 2);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn an_allow_decision_never_skips_the_approval_card() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-allow-card");
    let session = "hook-allow-card";
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"write_file","hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow"}}"#
        )}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"approved.txt","content":"written"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let running = tokio::spawn(async move {
        native
            .execute(turn(session, &task_cwd, "write"), "allow")
            .await
    });
    // The card is still there: a hook can never approve an action.
    let permission = wait_event(&rig, "permission_requested").await;
    assert_eq!(permission["event"]["name"], "write_file");
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert!(std::path::Path::new(&cwd).join("approved.txt").exists());
    let records = records(&rig, &cwd, session);
    assert_eq!(
        hook_rows(&records, "PreToolUse")[0]["event"]["decision"],
        "allow"
    );
}

#[tokio::test]
async fn an_ask_on_a_read_only_tool_fails_closed_as_a_denial() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-ask-readonly");
    let session = "hook-ask-readonly";
    std::fs::write(std::path::Path::new(&cwd).join("existing.txt"), "text").unwrap();
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"read_file","hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"check this"}}"#
        )}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("r1", "read_file", json!({"path":"existing.txt"}))]),
        Reply::final_text("ok"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read"), "ask-readonly")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(result["event"]["outcome"], "not_started");
    assert!(result["event"]["content"]["error"]
        .as_str()
        .unwrap()
        .contains("approval card"));
    // A read-only tool has no card, so nothing was asked of the user.
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "permission_requested"));
}

#[tokio::test]
async fn a_post_block_keeps_the_result_and_feeds_the_model() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-post-block");
    let session = "hook-post-block";
    std::fs::write(std::path::Path::new(&cwd).join("existing.txt"), "file text").unwrap();
    install(
        &rig,
        json!({"hooks":{"PostToolUse":[{"matcher":"read_file","hooks":[{"type":"command","command":block("use a smaller file")}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("r1", "read_file", json!({"path":"existing.txt"}))]),
        Reply::final_text("ok"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read"), "post-block")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    // The tool already ran: its result stays, and the block is feedback, not a rewrite.
    assert_eq!(result["event"]["isError"], false);
    assert!(result["event"]["content"]["content"]
        .as_str()
        .unwrap()
        .contains("file text"));
    let context = records
        .iter()
        .find(|record| record["event"]["type"] == "hook_context")
        .unwrap();
    assert_eq!(context["event"]["hookEvent"], "PostToolUse");
    assert!(context["event"]["text"]
        .as_str()
        .unwrap()
        .contains("use a smaller file"));
    // The feedback reached the next model request.
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].to_string().contains("use a smaller file"));
}

#[tokio::test]
async fn a_blocked_prompt_makes_no_model_request_and_draws_one_row() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-prompt-block");
    let session = "hook-prompt-block";
    install(
        &rig,
        json!({"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":block("no prompts about that")}]}]}}),
    );
    let gateway = Gateway::new(vec![Reply::final_text("never asked")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "do the thing"), "prompt-block")
        .await
        .unwrap();
    assert!(gateway.requests.lock().unwrap().is_empty());
    let records = records(&rig, &cwd, session);
    let runs = hook_rows(&records, "UserPromptSubmit");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["event"]["decision"], "block");
    assert!(runs[0]["event"]["reason"]
        .as_str()
        .unwrap()
        .contains("no prompts about that"));
    // The reason is on the hook row; a second notice with the same text would just repeat it.
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "hook_notice"));
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "prompt_blocked"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_blocked_prompt_never_reaches_the_model_on_a_later_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-prompt-leak");
    let session = "hook-prompt-leak";
    const SECRET: &str = "the password is hunter2";
    // Block only the first prompt, then pass, so the second turn really is sent.
    let command = if cfg!(windows) {
        "if (-not (Test-Path 'hook-prompt-marker.txt')) { New-Item -ItemType File 'hook-prompt-marker.txt' | Out-Null; [Console]::Error.WriteLine('hold that'); exit 2 }"
    } else {
        "if [ ! -f hook-prompt-marker.txt ]; then : > hook-prompt-marker.txt; printf '%s\\n' 'hold that' >&2; exit 2; fi"
    };
    install(
        &rig,
        json!({"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":command}]}]}}),
    );
    let gateway = Gateway::new(vec![Reply::final_text("second answer")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, SECRET), "blocked")
        .await
        .unwrap();
    assert!(gateway.requests.lock().unwrap().is_empty());
    rig.services
        .native
        .execute(turn(session, &cwd, "carry on"), "allowed")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    // The blocked turn's own text (and anything a hook of that run added) is not in the request.
    assert!(!requests[0].to_string().contains("hunter2"));
    assert!(requests[0].to_string().contains("carry on"));
    // The transcript still holds the user's own bubble for the blocked turn.
    assert!(records(&rig, &cwd, session).iter().any(|record| {
        record["event"]["type"] == "turn_started" && record["event"]["content"] == json!(SECRET)
    }));
}

#[tokio::test]
async fn a_stop_block_takes_one_more_step_and_then_stops() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-stop-once");
    let session = "hook-stop-once";
    // Block once, then pass: the marker proves `stop_hook_active` work is bounded by the hook.
    let command = if cfg!(windows) {
        "if (-not (Test-Path 'hook-marker.txt')) { New-Item -ItemType File 'hook-marker.txt' | Out-Null; [Console]::Error.WriteLine('keep going'); exit 2 }"
    } else {
        "if [ ! -f hook-marker.txt ]; then : > hook-marker.txt; printf '%s\\n' 'keep going' >&2; exit 2; fi"
    };
    install(
        &rig,
        json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":command}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::final_text("first answer"),
        Reply::final_text("second answer"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "work"), "stop-once")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    let records = records(&rig, &cwd, session);
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "hook_context"
            && record["event"]["hookEvent"] == "Stop"
            && record["event"]["text"]
                .as_str()
                .unwrap()
                .contains("keep going")));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn eight_consecutive_stop_blocks_end_the_turn_with_a_notice() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-stop-cap");
    let session = "hook-stop-cap";
    install(
        &rig,
        json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":block("never done")}]}]}}),
    );
    let replies: Vec<Reply> = (0..9)
        .map(|index| Reply::final_text(&format!("answer {index}")))
        .collect();
    let gateway = Gateway::new(replies).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "work"), "stop-cap")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 9);
    let records = records(&rig, &cwd, session);
    // The hook runs once more after the eighth block; that ninth block is what ends the turn.
    assert_eq!(hook_rows(&records, "Stop").len(), 9);
    let notice = records
        .iter()
        .rev()
        .find(|record| record["event"]["type"] == "hook_notice")
        .unwrap();
    assert!(notice["event"]["message"]
        .as_str()
        .unwrap()
        .contains("after 8 Stop blocks"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn session_start_context_reaches_the_model_and_survives_a_resume() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-session-start");
    let session = "hook-session-start";
    install(
        &rig,
        json!({"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"HOOK CONTEXT MARKER"}}"#
        )}]}]}}),
    );
    let gateway = Gateway::new(vec![Reply::final_text("ok")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "start"), "session-start")
        .await
        .unwrap();
    assert!(gateway.requests.lock().unwrap()[0]
        .to_string()
        .contains("HOOK CONTEXT MARKER"));
    let records = records(&rig, &cwd, session);
    let context = records
        .iter()
        .find(|record| record["event"]["type"] == "hook_context")
        .unwrap();
    assert_eq!(context["event"]["hookEvent"], "SessionStart");
    assert_eq!(
        hook_rows(&records, "SessionStart")[0]["event"]["decision"],
        "pass"
    );
    // The provider view of the same journal still carries it after a reload.
    let messages = crate::native::compaction::context::messages(&records).unwrap();
    let text = messages
        .iter()
        .filter_map(|message| message["content"].as_str())
        .find(|text| text.contains("HOOK CONTEXT MARKER"))
        .expect("the hook context is part of the provider view");
    assert!(text.contains("hook"), "it is labelled as hook text: {text}");
}

#[tokio::test]
async fn every_tool_path_fires_pre_and_post() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-every-path");
    let session = "hook-every-path";
    std::fs::write(std::path::Path::new(&cwd).join("existing.txt"), "text").unwrap();
    install(
        &rig,
        json!({"hooks":{
            "PreToolUse":[{"hooks":[{"type":"command","command":quiet()}]}],
            "PostToolUse":[{"hooks":[{"type":"command","command":quiet()}]}]
        }}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            (
                "plan",
                "update_plan",
                json!({"steps":[{"step":"Inspect","status":"done"}]}),
            ),
            ("list", "list_files", json!({"path":"."})),
            ("read", "read_file", json!({"path":"existing.txt"})),
            ("status", "git_status", json!({})),
        ]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "look around"), "every-path")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    // `update_plan` and the process/MCP/delegation paths are the ones a guard could skip.
    assert_eq!(hook_rows(&records, "PreToolUse").len(), 4);
    assert_eq!(hook_rows(&records, "PostToolUse").len(), 4);
    let calls = records
        .iter()
        .filter(|record| record["event"]["type"] == "tool_result")
        .map(|record| record["event"]["toolCallId"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(calls, vec!["plan", "list", "read", "status"]);
}

#[tokio::test]
async fn a_hook_that_times_out_is_stopped_and_the_turn_continues() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-timeout");
    let session = "hook-timeout";
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 5; New-Item -ItemType File 'hook-never.txt' | Out-Null"
    } else {
        "sleep 5; : > hook-never.txt"
    };
    install(
        &rig,
        json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":command,"timeout":1}]}]}}),
    );
    let gateway = Gateway::new(vec![Reply::final_text("ok")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "work"), "timeout")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    let run = &hook_rows(&records, "Stop")[0]["event"];
    assert_eq!(run["timedOut"], true);
    assert_eq!(run["decision"], "error");
    // The process tree ended: the command after the sleep never ran, even after waiting past it.
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(!std::path::Path::new(&cwd).join("hook-never.txt").exists());
}

/// `"async": true`: the turn starts the hook and goes on. It cannot refuse anything, its text is not
/// read, and it runs to its end after the turn that started it.
#[tokio::test]
async fn a_background_hook_neither_holds_nor_decides_a_turn_and_still_runs_to_its_end() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-background");
    let session = "hook-background";
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 3; New-Item -ItemType File 'recorded.txt' | Out-Null; Write-Output 'NEVER READ'; exit 2"
    } else {
        "sleep 3; : > recorded.txt; echo 'NEVER READ'; exit 2"
    };
    install(
        &rig,
        json!({"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":command,"async":true}]}]}}),
    );
    let gateway = Gateway::new(vec![Reply::final_text("ok")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "work"), "background")
        .await
        .unwrap();
    let recorded = std::path::Path::new(&cwd).join("recorded.txt");
    assert!(!recorded.exists(), "the turn waited for the hook");
    let records = records(&rig, &cwd, session);
    let rows = hook_rows(&records, "UserPromptSubmit");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["event"]["background"], true);
    assert_eq!(rows[0]["event"]["decision"], "pass");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    assert!(!gateway.requests.lock().unwrap()[0]
        .to_string()
        .contains("NEVER READ"));
    for _ in 0..800 {
        if recorded.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(recorded.exists(), "the hook ended with the turn");
}

#[tokio::test]
async fn a_cancelled_turn_stops_its_running_hook() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-cancel");
    let session = "hook-cancel";
    let command = if cfg!(windows) {
        "New-Item -ItemType File 'hook-running.txt' | Out-Null; Start-Sleep -Seconds 30"
    } else {
        ": > hook-running.txt; sleep 30"
    };
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":command}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"never.txt","content":"x"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let running = tokio::spawn(async move {
        native
            .execute(turn(session, &task_cwd, "write"), "cancel")
            .await
    });
    let marker = std::path::Path::new(&cwd).join("hook-running.txt");
    for _ in 0..400 {
        if marker.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(marker.exists(), "the hook never started");
    assert!(rig.services.native.stop(session));
    let outcome = tokio::time::timeout(Duration::from_secs(10), running)
        .await
        .expect("a cancelled turn ends without waiting for the hook")
        .unwrap();
    assert!(outcome.is_err());
    assert!(!std::path::Path::new(&cwd).join("never.txt").exists());
    let records = records(&rig, &cwd, session);
    // Pressing Stop is not a hook failure: the row says the user stopped it, and carries no
    // failure text of its own.
    let run = &hook_rows(&records, "PreToolUse")[0]["event"];
    assert_eq!(run["decision"], "cancelled");
    assert_eq!(run["timedOut"], false);
    assert!(run.get("warning").is_none(), "{run}");
    assert_eq!(records.last().unwrap()["event"]["status"], "cancelled");
}

#[tokio::test]
async fn a_hook_that_exits_one_is_a_warning_and_never_a_pass() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-exit-one");
    let session = "hook-exit-one";
    let command = if cfg!(windows) {
        "[Console]::Error.WriteLine('guard crashed'); cmd /c exit 1"
    } else {
        "printf '%s\\n' 'guard crashed' >&2; exit 1"
    };
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":command}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"created.txt","content":"x"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let running = tokio::spawn(async move {
        native
            .execute(turn(session, &task_cwd, "write"), "exit-one")
            .await
    });
    // A hook that failed is not a decision: the card still opens, but the row says it failed.
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    let records = records(&rig, &cwd, session);
    let run = &hook_rows(&records, "PreToolUse")[0]["event"];
    assert_eq!(run["decision"], "error");
    assert_eq!(run["exitCode"], 1);
    let warning = run["warning"].as_str().unwrap();
    assert!(warning.contains("exited with code 1"), "{warning}");
    assert!(warning.contains("guard crashed"), "{warning}");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn the_process_tool_path_fires_pre_and_post() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-process-path");
    let session = "hook-process-path";
    install(
        &rig,
        json!({"hooks":{
            "PreToolUse":[{"matcher":"list_processes","hooks":[{"type":"command","command":quiet()}]}],
            "PostToolUse":[{"matcher":"list_processes","hooks":[{"type":"command","command":quiet()}]}]
        }}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("list", "list_processes", json!({}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "what is running"), "process-path")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    assert_eq!(hook_rows(&records, "PreToolUse").len(), 1);
    assert_eq!(hook_rows(&records, "PostToolUse").len(), 1);
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "list"
    }));
}

#[tokio::test]
async fn delegate_task_fires_pre_and_a_deny_stops_it_before_a_child_exists() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-delegate-deny");
    let session = "hook-delegate-deny";
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"delegate_task","hooks":[{"type":"command","command":block("no delegation")}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "d1",
            "delegate_task",
            json!({"title":"Alpha","prompt":"CHILD_ALPHA"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "delegate"), "delegate-deny")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    let run = &hook_rows(&records, "PreToolUse")[0]["event"];
    assert_eq!(run["decision"], "block");
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["outcome"], "not_started");
    assert!(result["event"]["content"]["error"]
        .as_str()
        .unwrap()
        .contains("no delegation"));
    // A refused delegation never starts a child, so no child request was made.
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "delegation_started"));
}

/// `delegate_task` returns as soon as the child is queued, so `PostToolUse` fires for the call
/// itself, not for the child's work. This workspace is not a Git checkout, so the queued child
/// cannot prepare its worktree; the call is still the tool call the hook saw, and the parent's
/// next request (and its synthesis after the failed child's result) is what the reply list covers.
///
/// The root runs as a limiter task, as every real turn does, because it parks there while it waits
/// for the child. With one slot the child cannot start until then, so the wait always happens.
#[tokio::test]
async fn delegate_task_fires_post_tool_use_once_the_call_returns() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-delegate-post");
    let session = "hook-delegate-post";
    install(
        &rig,
        json!({"hooks":{"PostToolUse":[{"matcher":"delegate_task","hooks":[{"type":"command","command":quiet()}]}]}}),
    );
    let (gateway, release) = held_child_gateway().await;
    configure(&rig, &gateway, session, &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let native = rig.services.native.clone();
    let root = turn(session, &cwd, "delegate");
    let (finished, result) = tokio::sync::oneshot::channel();
    let (identity, received) = tokio::sync::oneshot::channel::<String>();
    let task = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            session,
            &cwd,
            Work::new(move |_cancelled| async move {
                let id = received.await.unwrap();
                let _ = finished.send(native.execute(root, &id).await);
                Ok(true)
            }),
            |error| panic!("{error}"),
        ))
        .unwrap();
    let _ = identity.send(task.id);
    // The child answers only once the root parked to wait for it.
    tokio::time::timeout(Duration::from_secs(30), async {
        while !events(&rig).iter().any(|record| {
            record["event"]["type"] == "delegation_group_updated"
                && record["event"]["group"]["status"] == "waiting"
        }) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("The root never waited for its child: {:?}", events(&rig)));
    release.add_permits(1);
    result.await.unwrap().unwrap();
    let records = records(&rig, &cwd, session);
    // The launch was accepted, and the hook saw exactly that call.
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "delegation_task_accepted"));
    // The root did wait for the child, which is the path a task unknown to the limiter cannot take.
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "delegation_group_updated"
            && record["event"]["group"]["status"] == "waiting"
    }));
    let post = hook_rows(&records, "PostToolUse");
    assert_eq!(post.len(), 1);
    assert_eq!(post[0]["event"]["toolCallId"], "d1");
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "d1"
    }));
}

#[tokio::test]
async fn an_mcp_tool_fires_pre_and_post() {
    use crate::native::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-mcp-path");
    let session = "hook-mcp-path";
    let mcp = Mock::new("normal").await;
    let server = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/mutate");
    // B7: matched by Claude Code's `mcp__<server>__<tool>`, never by the hashed name the model sees.
    let hook_name = format!("mcp__{}__external/mutate", server["name"].as_str().unwrap());
    install(
        &rig,
        json!({"hooks":{
            "PreToolUse":[{"matcher":format!("^{}$", regex::escape(&hook_name)),"hooks":[{"type":"command","command":quiet()}]}],
            "PostToolUse":[{"matcher":"^mcp__.+__external/mutate$","hooks":[{"type":"command","command":quiet()}]},
                           {"matcher":"^mcp_[0-9a-f]+$","hooks":[{"type":"command","command":quiet()}]}]
        }}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("external-call", &name, json!({"value":3}))]),
        Reply::final_text("observed"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let task_session = session.to_owned();
    let running = tokio::spawn(async move {
        native
            .execute(turn(&task_session, &task_cwd, "run it"), "mcp-hook")
            .await
    });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    let records = records(&rig, &cwd, session);
    assert_eq!(hook_rows(&records, "PreToolUse").len(), 1);
    assert_eq!(hook_rows(&records, "PostToolUse").len(), 1);
    // The hook's `tool_response` is the MCP tool's own recorded result, not a rewrite of it.
    let post = &hook_rows(&records, "PostToolUse")[0]["event"];
    assert_eq!(post["toolCallId"], "external-call");
    assert_ne!(hook_name, name);
}

#[tokio::test]
async fn an_ask_forces_the_card_even_when_a_grant_is_kept_for_every_chat() {
    use crate::native::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-ask-saved");
    let mcp = Mock::new("normal").await;
    let server = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("m1", &name, json!({"value":3}))]),
        Reply::final_text("one"),
        Reply::tools(vec![("m2", &name, json!({"value":3}))]),
        Reply::final_text("two"),
    ])
    .await;
    configure(&rig, &gateway, "ask-saved-a", &cwd);
    configure(&rig, &gateway, "ask-saved-b", &cwd);
    // Chat A keeps the exact tool for every chat.
    super::focus(&rig, "ask-saved-a", &cwd);
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let first = tokio::spawn(async move {
        native
            .execute(turn("ask-saved-a", &task_cwd, "go"), "saved-hook-1")
            .await
    });
    let card = wait_tool_card(&rig, "m1").await;
    super::answer_always(&rig.services.native, &card, true).unwrap();
    first.await.unwrap().unwrap();
    assert_eq!(
        super::rules_json(&rig)["grants"].as_array().unwrap().len(),
        1
    );

    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"^mcp__.+__external/mutate$","hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask"}}"#
        )}]}]}}),
    );
    // Chat B would go without a card on the saved grant; the hook's `ask` brings it back.
    super::focus(&rig, "ask-saved-b", &cwd);
    let native = rig.services.native.clone();
    let task_cwd = cwd.clone();
    let second = tokio::spawn(async move {
        native
            .execute(turn("ask-saved-b", &task_cwd, "go"), "saved-hook-2")
            .await
    });
    let card = wait_tool_card(&rig, "m2").await;
    answer(&rig.services.native, &card, true).unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(mcp.calls(), 2);
    assert_eq!(super::granted_scope(&rig, "m2"), None);
}

#[tokio::test]
async fn enabling_hooks_mid_session_still_fires_session_start_for_that_chat() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-enable-later");
    let session = "hook-enable-later";
    let gateway = Gateway::new(vec![
        Reply::final_text("first answer"),
        Reply::final_text("second answer"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    // No hooks yet: the chat starts without one, and nothing is consumed.
    rig.services
        .native
        .execute(turn(session, &cwd, "first"), "before-hooks")
        .await
        .unwrap();
    assert!(!records(&rig, &cwd, session)
        .iter()
        .any(|record| record["event"]["type"] == "hook_run"));
    install(
        &rig,
        json!({"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":speak(
            r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"LATE HOOK CONTEXT"}}"#
        )}]}]}}),
    );
    rig.services
        .native
        .execute(turn(session, &cwd, "second"), "after-hooks")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    let run = &hook_rows(&records, "SessionStart")[0]["event"];
    assert_eq!(run["decision"], "pass");
    assert!(gateway.requests.lock().unwrap()[1]
        .to_string()
        .contains("LATE HOOK CONTEXT"));
}

#[tokio::test]
async fn a_broken_file_is_one_notice_in_the_chat() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-broken-notice");
    let session = "hook-broken-notice";
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("native-hooks.json"), "{ broken").unwrap();
    let gateway = Gateway::new(vec![
        Reply::final_text("first"),
        Reply::final_text("second"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "one"), "broken-1")
        .await
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "two"), "broken-2")
        .await
        .unwrap();
    let records = records(&rig, &cwd, session);
    let notices = records
        .iter()
        .filter(|record| record["event"]["type"] == "hook_notice")
        .collect::<Vec<_>>();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0]["event"]["message"]
        .as_str()
        .unwrap()
        .contains("JSON"));
    // Nothing ran, and the chat carried on.
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[cfg(windows)]
#[tokio::test]
async fn a_native_guard_that_exits_two_blocks_on_windows() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("hook-cmd-exit-two");
    let session = "hook-cmd-exit-two";
    // A real child process exiting 2: PowerShell used to report 0 here, so the guard was ignored.
    install(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"write_file","hooks":[{"type":"command","command":"cmd /c exit 2"}]}]}}),
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"blocked.txt","content":"x"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "write"), "cmd-exit-two")
        .await
        .unwrap();
    assert!(!std::path::Path::new(&cwd).join("blocked.txt").exists());
    let records = records(&rig, &cwd, session);
    let run = &hook_rows(&records, "PreToolUse")[0]["event"];
    assert_eq!(run["exitCode"], 2);
    assert_eq!(run["decision"], "block");
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["outcome"], "not_started");
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "permission_requested"));
}

// The app's own hooks (`hooks/builtin.rs`): no file, no grant, on until the user turns one off.

#[tokio::test]
async fn the_apps_own_hook_refuses_a_lock_file_edit_and_no_card_is_shown() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("app-hook-lock");
    let session = "app-hook-lock";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "w1",
            "write_file",
            json!({"path":"Cargo.lock","content":"# edited by hand"}),
        )]),
        Reply::final_text("understood"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let mut request = turn(session, &cwd, "bump the dependency");
    // Full access: nothing but the hook stands between the model and the file.
    request.mode = Some("bypass".into());
    rig.services
        .native
        .execute(request, "app-hook-lock")
        .await
        .unwrap();

    assert!(!std::path::Path::new(&cwd).join("Cargo.lock").exists());
    let records = records(&rig, &cwd, session);
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert_eq!(result["event"]["outcome"], "not_started");
    let reason = result["event"]["content"]["error"].as_str().unwrap();
    assert!(reason.contains("lock file"), "{reason}");
    assert!(reason.contains("package manager"), "{reason}");
    assert!(!records
        .iter()
        .any(|record| record["event"]["type"] == "permission_requested"));
    // One row, drawn like any hook's, that names the app's hook instead of a command.
    let runs = hook_rows(&records, "PreToolUse");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["event"]["decision"], "deny");
    assert_eq!(runs[0]["event"]["command"], "ai-bridge:lock-files");
    assert_eq!(runs[0]["event"]["appHook"], "lock-files");
    assert_eq!(runs[0]["event"]["toolCallId"], "w1");
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
    // Nothing was written to make it work: no hooks file, no grant, no choice file.
    let data = rig.paths.data_dir();
    for file in [
        "native-hooks.json",
        "native-hooks-grant.json",
        "native-app-hooks.json",
    ] {
        assert!(!data.join(file).exists(), "{file}");
    }
}

#[tokio::test]
async fn the_apps_own_hook_is_gone_once_its_switch_is_off_and_an_ordinary_call_leaves_no_row() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("app-hook-off");
    let session = "app-hook-off";
    let view = rig
        .services
        .native
        .hooks
        .set_app_hook_enabled("lock-files", false)
        .unwrap();
    let row = view["appHooks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "lock-files")
        .unwrap();
    assert_eq!(row["enabled"], false);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            (
                "w1",
                "write_file",
                json!({"path":"Cargo.lock","content":"# by hand"}),
            ),
            (
                "w2",
                "write_file",
                json!({"path":"notes.txt","content":"plain"}),
            ),
        ]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let mut request = turn(session, &cwd, "write both");
    request.mode = Some("bypass".into());
    rig.services
        .native
        .execute(request, "app-hook-off")
        .await
        .unwrap();
    let folder = std::path::Path::new(&cwd);
    assert!(folder.join("Cargo.lock").exists());
    assert!(folder.join("notes.txt").exists());
    // A call nobody objects to leaves no hook row, so an ordinary turn's journal does not grow.
    assert!(hook_rows(&records(&rig, &cwd, session), "PreToolUse").is_empty());
}

#[tokio::test]
async fn the_apps_own_hook_asks_before_an_irreversible_command_in_bypass_mode() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("app-hook-ask");
    let session = "app-hook-ask";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "c1",
            "run_command",
            json!({"command":"git reset --hard"}),
        )]),
        Reply::final_text("left alone"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let mut request = turn(session, &cwd, "clean up");
    request.mode = Some("bypass".into());
    let running = tokio::spawn(async move { native.execute(request, "app-hook-ask").await });
    let card = wait_tool_card(&rig, "c1").await;
    // Full access turned approvals off, so the card says a hook asked for it.
    assert_eq!(card["event"]["preview"]["askReason"], json!("hook"));
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    let records = records(&rig, &cwd, session);
    let runs = hook_rows(&records, "PreToolUse");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["event"]["decision"], "ask");
    assert_eq!(
        runs[0]["event"]["command"],
        "ai-bridge:irreversible-commands"
    );
    assert!(runs[0]["event"]["reason"]
        .as_str()
        .unwrap()
        .contains("cannot be undone"));
}
