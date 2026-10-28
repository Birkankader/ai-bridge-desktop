//! The life of a session's CLI process: sharing a start, restarting on a changed fingerprint,
//! prewarming, the 30 second cleanup, reclaiming, and ending every tree on exit.
//!
//! Ports `claude-process.start-concurrency.test.ts` and `claude-process.prewarm.test.ts`, and the
//! lifecycle half of `claude-process.task-lifecycle.test.ts`, against the fake CLI.

mod chat_support;

use ai_bridge_core::chat::{ChatConfig, EnsureParams};
use ai_bridge_core::tasks::{TurnRequest, Work};
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// A CLI that starts and waits for one message, then ends its turn.
fn one_turn() -> Vec<Value> {
    vec![init(), expect_user(), result("ok"), sleeping()]
}

async fn ensure(
    rig: &Rig,
    project: &Project,
    session: &str,
    mode: Option<&str>,
) -> Result<bool, String> {
    rig.assert_fake_cli(Some(&project.path())).await;
    let (chat, wd, session, mode) = (
        Arc::clone(&rig.services.chat),
        project.path(),
        session.to_owned(),
        mode.map(str::to_owned),
    );
    chat.ensure_claude_process(
        EnsureParams::new(&wd, &session)
            .connection("w1")
            .input_mode(mode.as_deref()),
    )
    .await
    .map_err(|e| e.0)
}

// --- the guard -------------------------------------------------------------------------------------
// Only the guard is called in these, never a request: were the guard broken, these would be the
// tests that start a real CLI.

#[tokio::test]
#[should_panic(expected = "REFUSING TO RUN: a chat in")]
async fn the_guard_refuses_a_rig_whose_chat_would_start_the_real_cli() {
    let rig = Rig::new();
    let project = rig.project("guarded", &[]);
    // The global settings no longer name the fake: a chat would start `claude` from the PATH.
    std::fs::write(rig.paths.settings_file(), "export default {};\n").unwrap();
    rig.assert_fake_cli(Some(&project.path())).await;
}

#[tokio::test]
#[should_panic(expected = "of the parent")]
async fn the_guard_refuses_a_cli_that_would_inherit_the_users_data_directory() {
    let rig = Rig::new();
    let project = rig.project("guarded-config", &[]);
    // A data directory outside the rig: the real `~/.claude` of whoever runs the tests.
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, env: {{ CLAUDE_CONFIG_DIR: {} }} }};\n",
            serde_json::to_string(FAKE_CLAUDE).unwrap(),
            serde_json::to_string(
                &std::env::current_dir()
                    .unwrap()
                    .join(".claude")
                    .to_string_lossy()
            )
            .unwrap()
        ),
    )
    .unwrap();
    rig.assert_fake_cli(Some(&project.path())).await;
}

#[tokio::test]
async fn the_guard_passes_the_rig_as_it_is_built() {
    let rig = Rig::new();
    let project = rig.project("guard-ok", &[]);
    rig.assert_fake_cli(Some(&project.path())).await;
    rig.assert_fake_cli(None).await;
}

fn has_pair(argv: &[String], flag: &str, value: &str) -> bool {
    argv.iter()
        .position(|a| a == flag)
        .is_some_and(|i| argv.get(i + 1).map(String::as_str) == Some(value))
}

// --- sharing a start ---------------------------------------------------------------------------

#[tokio::test]
async fn eight_simultaneous_warm_and_send_paths_start_one_cli() {
    let rig = Rig::new();
    let project = rig.project("eight", &[init(), sleeping()]);
    let mut handles = Vec::new();
    for _ in 0..8 {
        let (chat, wd) = (Arc::clone(&rig.services.chat), project.path());
        handles.push(tokio::spawn(async move {
            chat.ensure_claude_process(EnsureParams::new(&wd, "sess-eight"))
                .await
        }));
    }
    for handle in handles {
        assert_eq!(handle.await.unwrap(), Ok(true));
    }
    rig.wait_for_starts(&project, 1).await;
    assert_eq!(rig.services.chat.processes_started(), 1);
    assert_eq!(project.records().len(), 1);
    assert!(rig.services.chat.session_process("sess-eight").is_some());
}

#[tokio::test]
async fn a_different_requested_mode_is_rechecked_after_the_first_start_and_claims_the_id_again() {
    let rig = Rig::new();
    let project = rig.project("modes", &[init(), sleeping()]);
    // Which request starts the CLI and which one rechecks must not be left to chance. The helper
    // `ensure` awaits the fake-CLI guard BEFORE it asks for the start, and two helpers racing
    // through that file read reach the start in either order: when `bypass` got there first,
    // `plan` was the request that rechecked and the session ended up in `plan`.
    rig.assert_fake_cli(Some(&project.path())).await;
    let chat = Arc::clone(&rig.services.chat);
    let wd = project.path();
    let first = tokio::spawn({
        let (chat, wd) = (Arc::clone(&chat), wd.clone());
        async move {
            chat.ensure_claude_process(
                EnsureParams::new(&wd, "sess-modes")
                    .connection("w1")
                    .input_mode(Some("plan")),
            )
            .await
            .map_err(|e| e.0)
        }
    });
    // The second request is made while the first one's start is under way: it waits for that
    // start and then checks its own mode against the CLI that came out of it.
    let deadline = std::time::Instant::now() + PATIENCE;
    while !chat.is_start_pending("sess-modes") && chat.processes_started() == 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the first start never began"
        );
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let second = chat
        .ensure_claude_process(
            EnsureParams::new(&wd, "sess-modes")
                .connection("w1")
                .input_mode(Some("bypass")),
        )
        .await
        .map_err(|e| e.0);
    let (a, b) = (first.await.unwrap(), second);
    assert_eq!((a, b), (Ok(true), Ok(true)));
    // Two launches: the second request found the first's CLI under another mode. (The first CLI
    // may be ended before it writes a record of its own.)
    assert_eq!(rig.services.chat.processes_started(), 2);
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig.services.cli.live().len() != 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "the first CLI was never ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let survivor = rig.services.chat.session_process("sess-modes").unwrap();
    assert_eq!(
        rig.services
            .sessions
            .get_input_mode("sess-modes")
            .as_deref(),
        Some("bypass")
    );
    // No message reached the first CLI, so it left no transcript to resume: the replacement
    // claims the id again (`--resume` would exit "No conversation found").
    //
    // The record the survivor wrote, not the last one written so far: the CLI writes its record as it
    // starts, so on a busy machine the survivor's may come after `wait_for_starts(1)` has been
    // satisfied by the first CLI's (the run that failed with `left: 27644, right: 55080`).
    let survivor_pid = survivor.child_pid();
    let deadline = std::time::Instant::now() + PATIENCE;
    let last = loop {
        let found = project
            .records()
            .into_iter()
            .find(|record| record["pid"].as_u64() == Some(u64::from(survivor_pid)));
        if let Some(record) = found {
            break record;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the surviving CLI wrote no record"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let argv: Vec<String> = last["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect();
    assert!(has_pair(&argv, "--session-id", "sess-modes"));
    assert!(has_pair(&argv, "--permission-mode", "bypassPermissions"));
    assert!(!argv.contains(&"--resume".to_owned()));
}

#[tokio::test]
async fn a_changed_reasoning_effort_applies_at_the_admitted_send_not_at_a_warm_up() {
    let rig = Rig::new();
    let project = rig.project("effort", &[init(), sleeping()]);
    let settings = |effort: &str| {
        std::fs::write(
            project.path_in(".ai-bridge").join("settings.json"),
            json!({ "reasoningEffort": effort }).to_string(),
        )
        .unwrap();
    };
    settings("low");
    ensure(&rig, &project, "sess-effort", None).await.unwrap();
    rig.wait_for_starts(&project, 1).await;
    assert!(has_pair(&project.argv(0), "--effort", "low"));

    settings("high");
    // A warm-up never restarts.
    ensure(&rig, &project, "sess-effort", None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(project.records().len(), 1);
    // The admitted send does.
    let chat = Arc::clone(&rig.services.chat);
    let wd = project.path();
    chat.ensure_claude_process(EnsureParams::new(&wd, "sess-effort").apply_reasoning_change(true))
        .await
        .unwrap();
    rig.wait_for_starts(&project, 2).await;
    assert!(has_pair(&project.argv(1), "--effort", "high"));
    assert!(has_pair(&project.argv(1), "--session-id", "sess-effort"));
    wait_until_gone_async(project.pid(0)).await;
}

#[tokio::test]
async fn a_restart_after_a_message_resumes_the_session() {
    let rig = Rig::new();
    let project = rig.project("resume", &[init(), expect_user(), sleeping()]);
    ensure(&rig, &project, "sess-resume", Some("plan"))
        .await
        .unwrap();
    rig.wait_for_starts(&project, 1).await;
    assert!(has_pair(&project.argv(0), "--session-id", "sess-resume"));
    assert_eq!(
        rig.services
            .chat
            .send_message_to_process("sess-resume", "first message", None, false, None)
            .await,
        Ok(true)
    );
    ensure(&rig, &project, "sess-resume", Some("bypass"))
        .await
        .unwrap();
    rig.wait_for_starts(&project, 2).await;
    let argv = project.argv(1);
    assert!(has_pair(&argv, "--resume", "sess-resume"));
    assert!(has_pair(&argv, "--permission-mode", "bypassPermissions"));
}

#[tokio::test]
async fn a_failed_start_is_shared_by_its_waiters_and_cleared_for_a_later_retry() {
    let rig = Rig::new();
    let project = rig.project_without_cli("fails");
    rig.assert_fake_cli(Some(&project.path())).await;
    let mut handles = Vec::new();
    for _ in 0..3 {
        let (chat, wd) = (Arc::clone(&rig.services.chat), project.path());
        handles.push(tokio::spawn(async move {
            chat.ensure_claude_process(EnsureParams::new(&wd, "sess-fails").connection("w1"))
                .await
        }));
    }
    for handle in handles {
        let error = handle.await.unwrap().unwrap_err();
        assert!(error.0.contains("ENOENT"), "{error}");
    }
    // One start, one report (nobody subscribed, so the report is only counted in the log).
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert!(!rig.services.chat.is_start_pending("sess-fails"));

    // The user fixes the path and retries.
    rig.set_cli_path(FAKE_CLAUDE);
    project.set_scenario(&[init(), sleeping()]);
    ensure(&rig, &project, "sess-fails", None).await.unwrap();
    rig.wait_for_starts(&project, 1).await;
}

#[tokio::test]
async fn changing_the_mode_restarts_the_cli_with_resume_and_hides_the_swap_from_the_window() {
    let rig = Rig::new();
    let project = rig.project("swap", &one_turn());
    rig.send_message(
        "w1",
        &project,
        "sess-swap",
        "one",
        json!({ "inputMode": "ask_before_edit" }),
    )
    .await;
    rig.recorder
        .wait_for_count("w1", MessageType::CLI_EVENT, 2)
        .await;
    rig.wait_for_idle_queue().await;
    assert!(has_pair(&project.argv(0), "--permission-mode", "default"));
    assert!(has_pair(&project.argv(0), "--session-id", "sess-swap"));

    rig.send_message(
        "w1",
        &project,
        "sess-swap",
        "two",
        json!({ "inputMode": "plan" }),
    )
    .await;
    rig.wait_for_starts(&project, 2).await;
    let results = |rig: &Rig| {
        rig.recorder
            .cli_events("w1")
            .iter()
            .filter(|e| e.contains(r#""type":"result""#))
            .count()
    };
    let deadline = std::time::Instant::now() + PATIENCE;
    while results(&rig) < 2 {
        assert!(
            std::time::Instant::now() < deadline,
            "the second turn never ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    rig.wait_for_idle_queue().await;

    let argv = project.argv(1);
    assert!(has_pair(&argv, "--resume", "sess-swap"));
    assert!(has_pair(&argv, "--permission-mode", "plan"));
    wait_until_gone_async(project.pid(0)).await;
    // The exit was ours: no error and no end of stream flashed between the two CLIs.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);
    // And the second prompt reached the second CLI only.
    assert_eq!(project.stdin_log().len(), 2);
}

// --- prewarming --------------------------------------------------------------------------------

#[tokio::test]
async fn a_prewarmed_cli_is_started_under_the_sessions_own_id_and_the_send_reuses_it() {
    let rig = Rig::new();
    rig.connect("w1");
    let project = rig.project("prewarm", &one_turn());
    let ack = rig
        .request(
            "w1",
            MessageType::PREWARM_SESSION,
            json!({ "sessionId": "sess-warm", "workingDir": project.path(), "inputMode": "plan" }),
        )
        .await;
    assert_eq!(ack.kind(), "ACK");
    rig.wait_for_starts(&project, 1).await;
    let argv = project.argv(0);
    assert!(has_pair(&argv, "--session-id", "sess-warm"));
    assert!(has_pair(&argv, "--permission-mode", "plan"));
    // The view that asked keeps the session alive.
    assert_eq!(rig.services.sessions.subscribers("sess-warm"), ["w1"]);

    // The send that follows finds a ready CLI.
    rig.send_message(
        "w1",
        &project,
        "sess-warm",
        "hello",
        json!({ "inputMode": "plan" }),
    )
    .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    assert_eq!(project.records().len(), 1);
    assert_eq!(project.stdin_log().len(), 1);
}

#[tokio::test]
async fn a_prewarm_does_nothing_when_a_cli_is_alive_or_starting_or_a_task_will_start_one() {
    let rig = Rig::new();
    rig.connect("w1");
    let project = rig.project("noop", &[init(), sleeping()]);
    let chat = Arc::clone(&rig.services.chat);
    let wd = project.path();
    assert_eq!(
        chat.prewarm_claude_process("w1", &wd, "warm", None, None)
            .await,
        Ok(true)
    );
    assert_eq!(
        chat.prewarm_claude_process("w1", &wd, "warm", None, None)
            .await,
        Ok(false)
    );

    // A start under way.
    let starting = {
        let (chat, wd) = (Arc::clone(&chat), wd.clone());
        tokio::spawn(async move {
            chat.ensure_claude_process(EnsureParams::new(&wd, "starting"))
                .await
        })
    };
    tokio::task::yield_now().await;
    let during = chat
        .prewarm_claude_process("w1", &wd, "starting", None, None)
        .await;
    starting.await.unwrap().unwrap();
    assert_eq!(during, Ok(false));

    // A queued task of the session will start the CLI itself.
    rig.services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "queued",
            &wd,
            Work::new(|_| async { std::future::pending::<Result<bool, _>>().await }),
            |_| {},
        ))
        .unwrap();
    assert_eq!(
        chat.prewarm_claude_process("w1", &wd, "queued", None, None)
            .await,
        Ok(false)
    );
    rig.wait_for_starts(&project, 2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(project.records().len(), 2, "warm and starting only");
}

#[tokio::test]
async fn a_prewarm_that_cannot_start_the_cli_says_nothing_and_the_send_reports_it() {
    let rig = Rig::new();
    let project = rig.project_without_cli("quiet-fail");
    let ack = rig
        .request(
            "w1",
            MessageType::PREWARM_SESSION,
            json!({ "sessionId": "sess-quiet", "workingDir": project.path() }),
        )
        .await;
    assert_eq!(ack.kind(), "ACK");
    assert_eq!(ack.payload().as_object().unwrap().len(), 1);
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);

    // The send that follows starts the CLI itself and reports what goes wrong.
    let error = ensure(&rig, &project, "sess-quiet", None)
        .await
        .unwrap_err();
    assert!(error.contains("ENOENT"));
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 1);
}

#[tokio::test]
async fn an_idle_prewarmed_cli_may_exit_silently_but_one_that_had_a_message_is_reported() {
    let rig = Rig::new();
    rig.connect("w1");
    let project = rig.project(
        "silent",
        &[
            init(),
            json!({ "stderr": "Error: settings are invalid" }),
            json!({ "exit": 1 }),
        ],
    );
    let chat = Arc::clone(&rig.services.chat);
    let wd = project.path();
    chat.prewarm_claude_process("w1", &wd, "warm-1", None, None)
        .await
        .unwrap();
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig.services.sessions.get_process("warm-1").is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "the CLI never went away"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);

    // The same exit, after a message reached the CLI, is the user's turn failing.
    project.set_scenario(&[
        init(),
        expect_user(),
        json!({ "stderr": "Error: settings are invalid" }),
        json!({ "exit": 1 }),
    ]);
    chat.prewarm_claude_process("w1", &wd, "warm-2", None, None)
        .await
        .unwrap();
    assert_eq!(
        chat.send_message_to_process("warm-2", "hello", None, false, None)
            .await,
        Ok(true)
    );
    let error = rig
        .recorder
        .wait_for("the exit error", |e| e.kind() == "SERVICE_ERROR")
        .await
        .payload();
    assert_eq!(error["type"], "CLI_EXIT_ERROR");
}

#[tokio::test]
async fn a_prewarmed_cli_that_never_receives_a_message_is_closed_and_one_that_did_is_kept() {
    let rig = Rig::with_config(ChatConfig {
        prewarm_idle_timeout: Duration::from_millis(400),
        ..ChatConfig::default()
    });
    let project = rig.project("reaper", &one_turn());
    rig.connect("w1");
    let chat = Arc::clone(&rig.services.chat);
    let wd = project.path();

    chat.prewarm_claude_process("w1", &wd, "idle", None, None)
        .await
        .unwrap();
    rig.wait_for_starts(&project, 1).await;
    let pid = project.pid(0);
    wait_until_gone_async(pid).await;
    let deadline = std::time::Instant::now() + PATIENCE;
    while rig.services.sessions.get_process("idle").is_some() {
        assert!(std::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    chat.prewarm_claude_process("w1", &wd, "used", None, None)
        .await
        .unwrap();
    assert_eq!(
        chat.send_message_to_process("used", "hello", None, false, None)
            .await,
        Ok(true)
    );
    rig.wait_for_starts(&project, 2).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(
        is_alive(project.pid(1)),
        "a CLI with a message is not an idle prewarm"
    );
    assert!(rig.services.sessions.get_process("used").is_some());
}

// --- the end of a session's CLI ---------------------------------------------------------------

#[tokio::test]
async fn the_cli_is_killed_when_no_window_has_watched_the_session_for_thirty_seconds() {
    let rig = Rig::new();
    let project = rig.project("cleanup", &one_turn());
    rig.send_message("w1", &project, "sess-clean", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    let pid = project.pid(0);
    assert!(is_alive(pid));

    // The window goes away; the CLI is kept for the grace period (a reload, or a user flipping
    // between sessions, comes back to a running CLI) and then ended.
    tokio::time::pause();
    rig.close_window("w1");
    // Let the cleanup timer register its sleep before the clock moves.
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_secs(29)).await;
    assert!(is_alive(pid), "still within the grace period");
    assert!(rig.services.sessions.get_process("sess-clean").is_some());
    tokio::time::advance(Duration::from_secs(2)).await;
    // Let the timer's task run: it ends the CLI before it first waits.
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
    wait_until_gone(pid);
    tokio::time::resume();
    assert!(rig.services.sessions.get_session("sess-clean").is_none());
}

#[tokio::test]
async fn a_window_back_within_the_grace_period_keeps_the_cli() {
    let rig = Rig::new();
    let project = rig.project("kept", &one_turn());
    rig.send_message("w1", &project, "sess-kept", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    let pid = project.pid(0);

    tokio::time::pause();
    rig.close_window("w1");
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_secs(20)).await;
    rig.request(
        "w2",
        MessageType::LOAD_SESSION,
        json!({ "workingDir": project.path(), "sessionId": "sess-kept" }),
    )
    .await;
    tokio::time::advance(Duration::from_secs(60)).await;
    tokio::time::resume();
    assert!(is_alive(pid));
    assert!(rig.services.chat.session_process("sess-kept").is_some());
}

#[tokio::test]
async fn reclaiming_a_session_ends_its_cli_and_the_next_start_resumes_it() {
    let rig = Rig::new();
    let project = rig.project("reclaim", &one_turn());
    rig.send_message("w1", &project, "sess-reclaim", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    let pid = project.pid(0);

    let answer = rig
        .request(
            "w1",
            MessageType::RECLAIM_SESSION,
            json!({ "sessionId": "sess-reclaim", "workingDir": project.path() }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    wait_until_gone_async(pid).await;
    assert!(rig.services.sessions.get_process("sess-reclaim").is_none());
    assert_eq!(
        rig.recorder
            .payloads("w1", MessageType::SESSION_LOADED)
            .len(),
        1
    );

    // Reclaiming marks the session as spawned: its next CLI resumes.
    project.set_scenario(&[init(), sleeping()]);
    ensure(&rig, &project, "sess-reclaim", None).await.unwrap();
    rig.wait_for_starts(&project, 2).await;
    assert!(has_pair(&project.argv(1), "--resume", "sess-reclaim"));

    // The two ways to ask wrongly.
    let nothing = rig
        .request("w1", MessageType::RECLAIM_SESSION, json!({}))
        .await;
    assert_eq!(nothing.kind(), "ACK");
    let no_dir = rig
        .request(
            "w1",
            MessageType::RECLAIM_SESSION,
            json!({ "sessionId": "x" }),
        )
        .await;
    assert_eq!(no_dir.kind(), "ERROR");
    assert_eq!(no_dir.payload()["error"], "workingDir is required");
}

#[tokio::test]
async fn creating_a_session_leaves_the_one_the_window_was_on_without_ending_its_cli() {
    let rig = Rig::new();
    let project = rig.project("create", &one_turn());
    rig.send_message("w1", &project, "sess-old", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    assert_eq!(
        rig.services.sessions.subscribed_session("w1").as_deref(),
        Some("sess-old")
    );
    let answer = rig
        .request(
            "w1",
            MessageType::CREATE_SESSION,
            json!({ "workingDir": project.path() }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    assert_eq!(rig.services.sessions.subscribed_session("w1"), None);
    assert!(
        is_alive(project.pid(0)),
        "the old CLI waits out its grace period"
    );
}

#[tokio::test]
async fn stopping_a_session_with_no_cli_is_only_acknowledged() {
    let rig = Rig::new();
    let answer = rig
        .request(
            "w1",
            MessageType::STOP_SESSION,
            json!({ "sessionId": "nobody" }),
        )
        .await;
    assert_eq!(answer.kind(), "ACK");
    let answer = rig
        .request("w1", MessageType::STOP_SESSION, json!({}))
        .await;
    assert_eq!(answer.kind(), "ACK");
}

#[tokio::test]
async fn shutting_down_ends_every_cli_and_everything_each_of_them_started() {
    let rig = Rig::new();
    let mut trees = Vec::new();
    let mut projects = Vec::new();
    for name in ["tree-a", "tree-b"] {
        let dir = rig.dir.path().join(name);
        let child = dir.join("child.pid");
        let grandchild = dir.join("grandchild.pid");
        std::fs::create_dir_all(&dir).unwrap();
        let project = rig.project(
            name,
            &[
                init(),
                expect_user(),
                json!({ "spawn_child": { "sleep_ms": 600_000,
                    "pid_file": child.to_string_lossy(),
                    "grandchild_pid_file": grandchild.to_string_lossy() } }),
                sleeping(),
            ],
        );
        rig.send_message("w1", &project, &format!("sess-{name}"), "start", json!({}))
            .await;
        trees.push((child, grandchild));
        projects.push(project);
    }
    let mut pids = Vec::new();
    for (project, (child, grandchild)) in projects.iter().zip(&trees) {
        rig.wait_for_starts(project, 1).await;
        pids.push(project.pid(0));
        pids.push(wait_for_pid_file(child).await);
        pids.push(wait_for_pid_file(grandchild).await);
    }
    assert_eq!(pids.len(), 6);
    assert!(pids.iter().all(|pid| is_alive(*pid)));

    rig.services.shutdown_all().await;

    for pid in &pids {
        wait_until_gone_async(*pid).await;
    }
    // Nothing is left in the registry of sessions, and nothing new can start.
    assert_eq!(rig.services.sessions.get_session_count(), 0);
    assert!(rig.services.sessions.is_shutting_down());
    let late = ensure(&rig, &projects[0], "sess-late", None).await;
    assert!(late.is_err());
}
