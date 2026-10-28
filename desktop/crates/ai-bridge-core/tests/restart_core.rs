//! What `RESTART_BACKEND` (`Services::restart_core`) has to reach beyond the CLIs that are running:
//! the Windows user environment the next CLIs start with, the sessions that have no CLI right now,
//! the workflows and held messages a session keeps over a restart, and a CLI that ignores the
//! polite kill. The CLIs are `src/bin/fake-claude.rs`.

mod chat_support;

use ai_bridge_core::chat::ChatConfig;
use ai_bridge_core::user_env::{
    EnvApplier, LaunchGate, Snapshot, UserEnv, UserEnvError, UserEnvStore, Values,
    CONNECTION_ENV_KEYS,
};
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// --- the Windows user environment -------------------------------------------------------------

/// A registry in memory that counts its reads.
struct CountingStore {
    user: Mutex<HashMap<String, String>>,
    reads: Mutex<usize>,
}

impl UserEnvStore for CountingStore {
    fn read(&self) -> Result<Snapshot, UserEnvError> {
        *self.reads.lock().unwrap() += 1;
        let user = self.user.lock().unwrap();
        let mut values = Values::default();
        for (slot, key) in values.iter_mut().zip(CONNECTION_ENV_KEYS) {
            *slot = user.get(key).cloned();
        }
        Ok(Snapshot {
            values,
            machine: Values::default(),
        })
    }

    fn write(&self, _: &str, _: &str) -> Result<(), UserEnvError> {
        panic!("a restart reads the user environment; it does not write it");
    }

    fn broadcast_change(&self) {}
}

/// Remembers what would be applied to the environment of the process, and applies nothing.
#[derive(Default)]
struct RecordingApplier {
    applied: Mutex<Vec<(String, Option<String>)>>,
}

impl EnvApplier for RecordingApplier {
    fn set(&self, key: &str, value: Option<&str>) {
        self.applied
            .lock()
            .unwrap()
            .push((key.to_owned(), value.map(str::to_owned)));
    }
}

// Node's restart ran `refreshAtStartup` again: the user edits `ANTHROPIC_BASE_URL` in the Windows
// settings, chooses "Restart plugin", and the CLIs that start afterwards get the new value.
#[tokio::test]
async fn a_restart_reads_the_windows_user_environment_again() {
    let store = Arc::new(CountingStore {
        user: Mutex::new(HashMap::from([(
            "ANTHROPIC_BASE_URL".to_owned(),
            "https://edited.example".to_owned(),
        )])),
        reads: Mutex::new(0),
    });
    let applier = Arc::new(RecordingApplier::default());
    // A gate of its own: the test binary's other tests start CLIs behind the shared one.
    let user_env = UserEnv::new(store.clone(), applier.clone(), true).with_gate(LaunchGate::new());
    let rig = Rig::with_user_env(ChatConfig::default(), Arc::new(user_env));
    assert_eq!(*store.reads.lock().unwrap(), 0, "nothing read until asked");

    rig.services.restart_core().await;

    let deadline = Instant::now() + PATIENCE;
    while *store.reads.lock().unwrap() == 0 {
        assert!(Instant::now() < deadline, "the registry was never read");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let applied = applier.applied.lock().unwrap().clone();
    assert!(
        applied.contains(&(
            "ANTHROPIC_BASE_URL".to_owned(),
            Some("https://edited.example".to_owned())
        )),
        "{applied:?}"
    );
}

// --- sessions that have no CLI -------------------------------------------------------------------

// One turn at a time. The second session's message waits in the queue and has no CLI yet: the
// restart used to look only at sessions with a CLI, so once the first one was ended the queue
// moved on and started the waiting turn after the restart.
#[tokio::test]
async fn a_turn_queued_for_a_session_without_a_cli_does_not_run_after_a_restart() {
    let rig = Rig::new();
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let busy = rig.project("busy", &[init(), expect_user(), sleeping()]);
    let waiting = rig.project(
        "waiting",
        &[
            init(),
            expect_user(),
            assistant("late"),
            result("late"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &busy, "sess-busy", "first", json!({}))
        .await;
    busy.wait_for_stdin(1).await;
    rig.send_message("w1", &waiting, "sess-waiting", "second", json!({}))
        .await;
    assert_eq!(
        rig.services.tasks.limiter().snapshot().tasks.len(),
        2,
        "one running, one waiting"
    );
    assert!(rig.services.chat.session_process("sess-waiting").is_none());

    rig.services.restart_core().await;

    rig.wait_for_idle_queue().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        waiting.records().is_empty(),
        "the waiting turn started a CLI after the restart"
    );
    assert!(rig.services.chat.session_process("sess-waiting").is_none());
}

// --- what a session keeps over a restart -------------------------------------------------------

fn workflow_started() -> serde_json::Value {
    json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_wf1",
        "task_id": "w1", "workflow_name": "demo-flow", "task_type": "local_workflow" })
}

// A restart keeps the session's record, so the close of its CLI did not clear these: the window
// kept showing a workflow as running for a CLI that was gone, and a message held for the end of a
// turn waited for a turn that would not come, to be sent into whatever turn came next.
#[tokio::test]
async fn a_restart_ends_the_workflows_and_forgets_the_messages_held_for_a_turn() {
    let rig = Rig::new();
    let project = rig.project(
        "flows",
        &[
            init(),
            expect_user(),
            assistant("hi"),
            result("hi"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &project, "sess-flows", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;

    rig.services
        .workflows
        .handle_event("sess-flows", &workflow_started());
    assert!(rig.services.workflows.has_running("sess-flows"));
    rig.services
        .chat
        .held_messages()
        .send_after_turn("sess-flows", "held until the turn ends");

    rig.services.restart_core().await;

    assert!(
        !rig.services.workflows.has_running("sess-flows"),
        "the workflow is still running"
    );
    assert!(
        rig.services
            .chat
            .held_messages()
            .take_messages_for_finished_turn("sess-flows")
            .is_empty(),
        "a message is still held"
    );
}

// A workflow of a session whose CLI was already gone (an idle retirement) is cleared too.
#[tokio::test]
async fn a_restart_clears_a_session_that_has_no_cli_either() {
    let rig = Rig::new();
    let project = rig.project(
        "gone",
        &[
            init(),
            expect_user(),
            assistant("hi"),
            result("hi"),
            sleeping(),
        ],
    );
    rig.send_message("w1", &project, "sess-gone", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    rig.services.chat.kill_session_process("sess-gone");
    assert!(rig.services.chat.session_process("sess-gone").is_none());
    rig.services
        .workflows
        .handle_event("sess-gone", &workflow_started());

    rig.services.restart_core().await;

    assert!(!rig.services.workflows.has_running("sess-gone"));
}

// --- a CLI that ignores the polite kill -----------------------------------------------------------

// `SIGTERM` is the polite kill on POSIX. A CLI that ignores it used to be left running after the
// five seconds the restart waited; it gets `SIGKILL` now, as a restart of one session does.
#[cfg(unix)]
#[tokio::test]
async fn a_cli_that_ignores_sigterm_is_killed_for_good_by_a_restart() {
    use std::os::unix::fs::PermissionsExt;
    let config = ChatConfig {
        restart_kill_timeout: Duration::from_millis(300),
        ..ChatConfig::default()
    };
    let rig = Rig::with_user_env(config, Arc::new(UserEnv::unsupported()));
    let project = rig.project("stubborn", &[]);
    let script = rig.dir.path().join("stubborn-claude.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\ntrap '' TERM\nwhile :; do sleep 1; done\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    rig.set_cli_path(&script.to_string_lossy());
    rig.send_message("w1", &project, "sess-stubborn", "hi", json!({}))
        .await;
    let deadline = Instant::now() + PATIENCE;
    let pid = loop {
        if let Some(running) = rig.services.sessions.get_runtime_sessions().first() {
            break running.pid;
        }
        assert!(Instant::now() < deadline, "the CLI never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(is_alive(pid));

    rig.services.restart_core().await;

    assert!(!is_alive(pid), "the CLI that ignores SIGTERM survived");
}

// --- a restart that lands just after a CLI was spawned ------------------------------------------

// The start of a CLI checks for a restart after it spawned, and then registers the new CLI in its
// session's slot. A restart in between finds no CLI to end (nothing is registered yet) and the check
// has already passed, so the CLI used to live on and run the turn (N4 of the R3 re-validation). The
// code between the two does not wait, so a real restart lands there only by chance; the hook is
// that restart, made to happen every time. The CLI that has just started must end, and the start
// fails the way one that began before the restart does.
#[tokio::test]
async fn a_restart_between_the_spawn_and_the_registration_ends_the_cli_that_just_started() {
    let rig = Rig::new();
    let project = rig.project("gap", &[init(), expect_user(), sleeping()]);
    rig.assert_fake_cli(Some(&project.path())).await;
    let chat = Arc::clone(&rig.services.chat);
    rig.services
        .chat
        .set_spawn_gap_hook(move || chat.cancel_pending_starts());

    rig.send_message("w1", &project, "sess-gap", "hello", json!({}))
        .await;

    let deadline = Instant::now() + PATIENCE;
    while rig.services.chat.is_start_pending("sess-gap") {
        assert!(Instant::now() < deadline, "the start never ended");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    rig.wait_for_idle_queue().await;

    // No CLI is left in the session's slot or running.
    assert!(rig.services.chat.session_process("sess-gap").is_none());
    assert!(rig.services.sessions.get_runtime_sessions().is_empty());
    loop {
        let alive = rig
            .services
            .cli
            .registry()
            .find_live_cli_for_session("sess-gap")
            .await;
        if alive.is_none() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the CLI that was spawned across the restart is still running: {alive:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // And the window is told, so the message is sent again.
    let errors = rig.recorder.payloads("w1", MessageType::SERVICE_ERROR);
    assert!(
        errors
            .iter()
            .any(|e| e["error"].as_str().is_some_and(|m| m.contains("restarted"))),
        "{errors:?}"
    );
}

// --- the log line of a restart ------------------------------------------------------------------

/// Every event of the code under test, as `(message, fields as text)`.
#[derive(Default)]
struct Events(Mutex<Vec<(String, String)>>);

struct Text(String, String);

impl tracing::field::Visit for Text {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        } else {
            self.1.push_str(&format!(" {}={value:?}", field.name()));
        }
    }
}

struct Capture(Arc<Events>);

impl tracing::Subscriber for Capture {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut text = Text(String::new(), String::new());
        event.record(&mut text);
        self.0 .0.lock().unwrap().push((text.0, text.1));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

// A support log showed nothing of a restart (N8 of the R3 re-validation): one line says it
// happened and what it ended.
//
// The subscriber is the process's own (`set_global_default`), and the line is told from the ones the
// other tests of this binary write by the pid of the CLI this test started: a subscriber of this
// thread alone does not do, because the first test to reach a `tracing` callsite decides, for every
// thread, whether it is enabled, and does so with the subscriber of its own thread.
#[tokio::test]
async fn a_restart_writes_one_log_line_naming_what_it_ended() {
    let events = Arc::new(Events::default());
    let _ = tracing::subscriber::set_global_default(Capture(events.clone()));
    let rig = Rig::new();
    let project = rig.project("logged", &[init(), expect_user(), sleeping()]);
    rig.send_message("w1", &project, "sess-logged", "hi", json!({}))
        .await;
    let deadline = Instant::now() + PATIENCE;
    let pid = loop {
        if let Some(running) = rig.services.sessions.get_runtime_sessions().first() {
            break running.pid;
        }
        assert!(Instant::now() < deadline, "the CLI never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    rig.services.restart_core().await;

    let named = format!("cli_pids=[{pid}]");
    let lines: Vec<(String, String)> = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(message, fields)| message.starts_with("restart:") && fields.contains(&named))
        .cloned()
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let (message, fields) = &lines[0];
    assert!(message.contains("ended"), "{message}");
    assert!(fields.contains("sessions=1"), "{fields}");
}
