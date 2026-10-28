//! Turns, end to end: `SEND_MESSAGE` through the router, the queue, a real (fake) CLI process and
//! back to the window as pushes.
//!
//! Ports the scenarios of `claude-process.three-turns.test.ts`, `claude-process.task-lifecycle.test.ts`,
//! `claude-process.context-payload.test.ts` and `sendMessage.admission.test.ts` that are about what
//! reaches the CLI and what reaches the window. The CLI is `src/bin/fake-claude.rs`; see the
//! scenario format there.

mod chat_support;

use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};

/// The compact JSON a scenario step prints, with the session id the placeholder stands for.
fn printed(step: &Value, session: &str) -> String {
    // No `--permission-mode` was passed: the placeholder is null.
    step["emit"]
        .to_string()
        .replace("$session", session)
        .replace("\"$argv.--permission-mode\"", "null")
}

fn stream_partial() -> Value {
    json!({ "emit": { "type": "stream_event", "session_id": "$session",
        "unknown_future_field": { "label": "çığ 🧭" },
        "event": { "type": "content_block_delta", "index": 0,
            "delta": { "type": "text_delta", "text": "Üçüncü yanıt: Köprü 🧭" } } } })
}

#[tokio::test]
async fn a_full_turn_reaches_the_window_event_for_event_unedited() {
    let rig = Rig::new();
    let steps = vec![
        init(),
        expect_user(),
        stream_partial(),
        assistant("hello"),
        result("hello"),
        sleeping(),
    ];
    let project = rig.project("turn", &steps);
    let session = "sess-turn";

    let ack = rig
        .send_message(
            "w1",
            &project,
            session,
            "Türkçe mesaj",
            json!({ "userMessageId": "um-1" }),
        )
        .await;
    assert_eq!(ack.kind(), "ACK");
    let ack_payload = ack.payload();
    assert_eq!(ack_payload["queued"], false);
    assert!(ack_payload["taskId"].as_str().is_some());

    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;

    // Every line the CLI wrote reached the window as CLI_EVENT, exactly as written.
    let expected: Vec<String> = [&steps[0], &steps[2], &steps[3], &steps[4]]
        .iter()
        .map(|step| printed(step, session))
        .collect();
    assert_eq!(rig.recorder.cli_events("w1"), expected);

    // The prompt reached the CLI once, as the stream-json user message.
    assert_eq!(
        project.stdin_log(),
        [r#"{"type":"user","message":{"role":"user","content":"Türkçe mesaj"}}"#]
    );

    // The window saw its own message echoed as sent, before the reply.
    let echoes = rig
        .recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST);
    assert_eq!(echoes.len(), 1);
    assert_eq!(echoes[0]["deliveryState"], "sent");
    assert_eq!(echoes[0]["content"], "Türkçe mesaj");
    assert_eq!(echoes[0]["userMessageId"], "um-1");
    assert_eq!(echoes[0]["sessionId"], session);
    let seen = rig.recorder.seen_by("w1");
    let echo_at = seen
        .iter()
        .position(|e| e.kind() == "USER_MESSAGE_BROADCAST")
        .unwrap();
    let reply_at = seen
        .iter()
        .position(|e| e.kind() == "CLI_EVENT" && e.payload()["type"] == "assistant")
        .unwrap();
    assert!(echo_at < reply_at);

    // The stream started (once by the start, once after the write), and the turn is over.
    assert!(rig.recorder.count("w1", MessageType::STREAM_START) >= 1);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);
    assert!(
        !rig.services
            .sessions
            .get_session(session)
            .unwrap()
            .streaming
    );

    // Every window hears that the list of sessions changed.
    let updated: Vec<Value> = rig
        .recorder
        .entries()
        .into_iter()
        .filter(|e| e.window.is_none() && e.kind() == "SESSIONS_UPDATED")
        .map(|e| e.payload())
        .collect();
    assert_eq!(
        updated,
        [
            json!({ "action": "upsert", "session": { "sessionId": session, "sessionDir": project.path() } })
        ]
    );

    // The context budget follows the events.
    let budgets = rig.recorder.payloads("w1", MessageType::CONTEXT_BUDGET);
    assert!(!budgets.is_empty());
    let last = budgets.last().unwrap();
    assert_eq!(last["model"], "fake-model");
    assert_eq!(last["totalTokens"], 12);
}

#[tokio::test]
async fn the_cli_is_started_the_way_the_node_backend_started_it() {
    let rig = Rig::new();
    let project = rig.project("launch", &[init(), expect_user(), result("ok"), sleeping()]);
    rig.send_message(
        "w1",
        &project,
        "sess-launch",
        "hi",
        json!({ "inputMode": "plan", "model": "opus" }),
    )
    .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;

    let argv = project.argv(0);
    let pair = |flag: &str| {
        argv.iter()
            .position(|a| a == flag)
            .map(|i| argv[i + 1].clone())
    };
    assert_eq!(argv[0], "-p");
    assert_eq!(pair("--output-format").as_deref(), Some("stream-json"));
    assert_eq!(pair("--input-format").as_deref(), Some("stream-json"));
    assert_eq!(pair("--permission-prompt-tool").as_deref(), Some("stdio"));
    assert_eq!(pair("--session-id").as_deref(), Some("sess-launch"));
    assert_eq!(pair("--permission-mode").as_deref(), Some("plan"));
    assert_eq!(pair("--model").as_deref(), Some("opus"));
    assert!(argv.contains(&"--include-partial-messages".to_owned()));
    assert!(argv.contains(&"--replay-user-messages".to_owned()));
    assert!(!argv.contains(&"--resume".to_owned()));

    // The launch settings are a private file the CLI is pointed at, not inline JSON.
    let settings_path = pair("--settings").expect("--settings");
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["attribution"], json!({ "commit": "" }));
    assert_eq!(settings["env"]["CLAUDE_AUTOCOMPACT_PCT_OVERRIDE"], "75");

    // The environment: a dumb terminal, CI, file checkpointing, never a nested-Claude marker.
    assert_eq!(project.env(0, "TERM").as_deref(), Some("dumb"));
    assert_eq!(project.env(0, "CI").as_deref(), Some("true"));
    assert_eq!(
        project
            .env(0, "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING")
            .as_deref(),
        Some("true")
    );
    assert_eq!(project.env(0, "CLAUDECODE"), None);
    let cwd = project.records()[0]["cwd"].as_str().unwrap().to_owned();
    assert!(
        std::path::Path::new(&cwd).ends_with("launch"),
        "the CLI runs in the project: {cwd}"
    );
}

#[tokio::test]
async fn three_prompts_are_written_once_each_to_one_process() {
    let rig = Rig::new();
    let mut steps = vec![init()];
    for text in ["bir", "iki", "üç"] {
        steps.extend(turn(text));
    }
    steps.push(sleeping());
    let project = rig.project("three", &steps);

    for (index, content) in ["bir", "iki", "üç"].iter().enumerate() {
        rig.send_message("w1", &project, "sess-three", content, json!({}))
            .await;
        let target = index + 1;
        let deadline = std::time::Instant::now() + PATIENCE;
        while rig
            .recorder
            .cli_events("w1")
            .iter()
            .filter(|e| e.contains(r#""type":"result""#))
            .count()
            < target
        {
            assert!(std::time::Instant::now() < deadline);
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        rig.wait_for_idle_queue().await;
    }

    assert_eq!(project.records().len(), 1, "one CLI served all three turns");
    assert_eq!(
        project.stdin_log(),
        [
            r#"{"type":"user","message":{"role":"user","content":"bir"}}"#,
            r#"{"type":"user","message":{"role":"user","content":"iki"}}"#,
            r#"{"type":"user","message":{"role":"user","content":"üç"}}"#,
        ]
    );
    assert!(rig.services.sessions.was_spawned("sess-three"));
}

#[tokio::test]
async fn file_and_image_attachments_go_to_the_cli_once_and_on_their_own_send() {
    let rig = Rig::new();
    let mut steps = vec![init()];
    for text in ["a", "b"] {
        steps.extend(turn(text));
    }
    steps.push(sleeping());
    let project = rig.project("attachments", &steps);

    let image = json!({ "type": "image", "fileName": "example.png", "mimeType": "image/png", "base64": "ZmFrZQ==" });
    let files = json!([
        { "type": "file", "fileName": "large.ts", "absolutePath": "C:\\project\\large.ts" },
        { "type": "folder", "folderName": "src", "absolutePath": "C:\\project\\src\\" },
    ]);
    rig.send_message(
        "w1",
        &project,
        "sess-att",
        "selam",
        json!({ "attachments": files }),
    )
    .await;
    rig.wait_for_idle_queue().await;
    rig.send_message(
        "w1",
        &project,
        "sess-att",
        "image",
        json!({ "attachments": [image] }),
    )
    .await;
    rig.wait_for_idle_queue().await;

    let log = project.wait_for_stdin(2).await;
    let first: Value = serde_json::from_str(&log[0]).unwrap();
    let second: Value = serde_json::from_str(&log[1]).unwrap();
    assert_eq!(
        first["message"]["content"],
        "C:\\project\\large.ts\nC:\\project\\src\\\n\nselam"
    );
    assert_eq!(
        second["message"]["content"],
        json!([
            { "type": "text", "text": "image" },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "ZmFrZQ==" } }
        ])
    );
}

#[tokio::test]
async fn a_cli_that_dies_on_a_turn_is_reported_and_releases_its_slot() {
    let rig = Rig::new();
    let claude_dir = rig.home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join("settings.json"),
        json!({ "env": { "ANTHROPIC_API_KEY": "sk-test" } }).to_string(),
    )
    .unwrap();
    let project = rig.project(
        "dies",
        &[
            init(),
            expect_user(),
            json!({ "stderr": "Error: invalid api key" }),
            json!({ "exit": 1 }),
        ],
    );
    rig.send_message("w1", &project, "sess-dies", "hello", json!({}))
        .await;

    let error = rig
        .recorder
        .wait_for("the exit error", |e| e.kind() == "SERVICE_ERROR")
        .await
        .payload();
    assert_eq!(error["type"], "CLI_EXIT_ERROR");
    assert_eq!(error["reason"], "Error: invalid api key");
    assert_eq!(error["error"], "Error: invalid api key");
    assert_eq!(error["exitCode"], 1);
    rig.recorder
        .wait_for_count("w1", MessageType::STREAM_END, 1)
        .await;
    rig.wait_for_idle_queue().await;
    assert!(rig.services.sessions.get_process("sess-dies").is_none());
    assert!(
        !rig.services
            .sessions
            .get_session("sess-dies")
            .unwrap()
            .streaming
    );

    // An authentication error meets an API key in the Claude settings: the user is told which.
    rig.recorder
        .wait_for_count("w1", MessageType::AUTH_ERROR_DIAGNOSIS, 1)
        .await;
    let diagnosis = &rig
        .recorder
        .payloads("w1", MessageType::AUTH_ERROR_DIAGNOSIS)[0];
    assert_eq!(diagnosis["envApiKeys"], json!(["ANTHROPIC_API_KEY"]));

    // The next message starts a new CLI for the session: nothing was recorded, so no --resume.
    rig.send_message("w1", &project, "sess-dies", "again", json!({}))
        .await;
    rig.wait_for_starts(&project, 2).await;
}

#[tokio::test]
async fn a_cli_that_cannot_be_started_fails_the_send_and_says_why() {
    let rig = Rig::new();
    let project = rig.project_without_cli("missing");
    let ack = rig
        .send_message("w1", &project, "sess-missing", "hello", json!({}))
        .await;
    // The request was admitted; the failure comes as pushes, as in Node.
    assert_eq!(ack.kind(), "ACK");

    rig.recorder
        .wait_for_count("w1", MessageType::STREAM_END, 1)
        .await;
    let errors = rig.recorder.payloads("w1", MessageType::SERVICE_ERROR);
    assert_eq!(errors.len(), 2, "the spawn error, then the turn's error");
    assert_eq!(errors[0]["type"], "SPAWN_ERROR");
    assert!(errors[0]["reason"].as_str().unwrap().contains("ENOENT"));
    assert!(errors[1]["error"].as_str().unwrap().contains("ENOENT"));
    rig.wait_for_idle_queue().await;
    assert!(rig.services.sessions.get_process("sess-missing").is_none());
}

#[tokio::test]
async fn a_send_without_a_working_directory_is_an_error_and_an_empty_one_is_only_acknowledged() {
    let rig = Rig::new();
    let answer = rig
        .request("w1", MessageType::SEND_MESSAGE, json!({ "content": "hi" }))
        .await;
    assert_eq!(answer.kind(), "ERROR");
    assert_eq!(answer.payload()["error"], "workingDir is required");

    let project = rig.project("empty", &[]);
    let answer = rig
        .request(
            "w1",
            MessageType::SEND_MESSAGE,
            json!({ "workingDir": project.path(), "content": "", "attachments": [] }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    assert_eq!(answer.payload().as_object().unwrap().len(), 1);
    assert!(project.records().is_empty(), "nothing was started");
}

#[tokio::test]
async fn a_second_session_waits_for_a_slot_and_starts_after_the_first_result() {
    let rig = Rig::new();
    rig.services.tasks.set_concurrency(1).await.unwrap();
    // The first session's CLI never ends its turn on its own.
    let first = rig.project("first", &[init(), expect_user(), sleeping()]);
    let second = rig.project(
        "second",
        &[init(), expect_user(), result("two"), sleeping()],
    );

    let a = rig
        .send_message("w1", &first, "sess-a", "one", json!({}))
        .await;
    assert_eq!(a.payload()["queued"], false);
    first.wait_for_stdin(1).await;
    let b = rig
        .send_message(
            "w1",
            &second,
            "sess-b",
            "two",
            json!({ "userMessageId": "um-b" }),
        )
        .await;
    assert_eq!(b.payload()["queued"], true);
    assert!(b.payload()["taskId"].as_str().is_some());
    assert!(
        second.records().is_empty(),
        "nothing spawned for a queued session"
    );

    // The queued message is shown as queued, not as sent.
    let echoes = rig
        .recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST);
    let queued = echoes
        .iter()
        .find(|p| p["userMessageId"] == "um-b")
        .unwrap();
    assert_eq!(queued["deliveryState"], "queued");

    // Ending the first session's turn (its process closes) admits the second.
    rig.services.chat.kill_session_process("sess-a");
    rig.recorder.wait_for_cli_event("w1", "result").await;
    second.wait_for_stdin(1).await;
    let sent = rig
        .recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST)
        .into_iter()
        .any(|p| p["userMessageId"] == "um-b" && p["deliveryState"] == "sent");
    assert!(sent);
}

#[tokio::test]
async fn a_message_held_for_the_end_of_the_turn_is_echoed_and_written_after_the_result() {
    let rig = Rig::new();
    let steps = vec![
        init(),
        expect_user(),
        json!({ "sleep_ms": 400 }),
        result("first"),
        expect_user(),
        result("second"),
        sleeping(),
    ];
    let project = rig.project("held", &steps);
    rig.send_message("w1", &project, "sess-held", "bir", json!({}))
        .await;
    project.wait_for_stdin(1).await;

    rig.services
        .chat
        .held_messages()
        .send_after_turn("sess-held", "held notice");

    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"user","message":{"role":"user","content":"held notice"}}"#
    );
    // Told to the chat as well, the way an ordinary user message is, and before its reply.
    let held = rig
        .recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST)
        .into_iter()
        .find(|p| p["content"] == "held notice")
        .expect("the held message was echoed");
    assert_eq!(
        held,
        json!({ "content": "held notice", "sessionId": "sess-held" })
    );
    rig.wait_for_idle_queue().await;
}

#[tokio::test]
async fn the_uuid_the_cli_recorded_for_the_send_reaches_the_window() {
    let rig = Rig::new();
    let project = rig.project(
        "recorded",
        &[init(), expect_user(), result("ok"), sleeping()],
    );
    // The transcript the real CLI would have written for the send.
    let transcripts = rig.home.join(".claude").join("projects").join(
        ai_bridge_core::projects::normalize_project_path(&project.path()),
    );
    std::fs::create_dir_all(&transcripts).unwrap();
    let lines = [
        json!({ "type": "user", "uuid": "u-1", "permissionMode": "default",
            "message": { "role": "user", "content": "do it" } }),
        json!({ "type": "file-history-snapshot", "messageId": "u-1", "snapshot": {} }),
    ];
    std::fs::write(
        transcripts.join("sess-recorded.jsonl"),
        lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();

    rig.send_message("w1", &project, "sess-recorded", "do it", json!({}))
        .await;
    let recorded = rig
        .recorder
        .wait_for("SEND_RECORDED", |e| e.kind() == "SEND_RECORDED")
        .await
        .payload();
    assert_eq!(
        recorded,
        json!({ "sessionId": "sess-recorded", "uuid": "u-1", "canRewind": true, "text": "do it" })
    );
}
