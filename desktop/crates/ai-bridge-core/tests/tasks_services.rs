//! The task queue and the workflow tracking as the session driver (R1a2) and the windows meet them:
//! through the public API of the crate and the router, nothing crate-private.
//!
//! Each test builds real [`Services`] over a temporary home. The driver's pieces that do not exist
//! yet (the CLI process, `ensureClaudeProcess`) are played by small fakes that make the same calls
//! `claude-process.ts` and `sendMessage.ts` make.

use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::sessions::LiveProcess;
use ai_bridge_core::tasks::{
    Outcome, PendingMessage, QueuedPrompt, RuntimeTaskState, Steering, TurnRequest, UserTurn, Work,
};
use ai_bridge_core::{AppInfo, Envelope, Paths, Router, Services};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A host that does nothing: none of these handlers reaches for the window.
struct NullHost;

#[async_trait]
impl Host for NullHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        Ok(())
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn close_diff_window(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn watch_file(&self, _: PathBuf, _: FileChanged) -> HostResult<WatchHandle> {
        Ok(WatchHandle::inert())
    }
    async fn open_new_window(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_session(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn set_window_title(&self, _: &str, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_settings(&self, _: Option<&str>, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_terminal(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_devtools(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_url(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        Ok(vec![])
    }
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        Ok(None)
    }
    async fn show_notification(&self, _: &str, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
}

/// Everything pushed: `(window, envelope)` for sends, the envelope alone for broadcasts.
#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<(String, Envelope)>>,
    broadcasts: Mutex<Vec<Envelope>>,
}

impl Sink for Recorder {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.sent
            .lock()
            .unwrap()
            .push((connection.to_owned(), envelope));
        Ok(())
    }
    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.broadcasts.lock().unwrap().push(envelope);
        Ok(())
    }
}

/// A CLI that the driver would own: it knows which workflows it runs.
#[derive(Default)]
struct FakeCli {
    running_workflows: Mutex<HashSet<String>>,
    interrupts: AtomicUsize,
}

#[async_trait]
impl LiveProcess for FakeCli {
    fn pid(&self) -> Option<u32> {
        Some(4242)
    }
    fn is_writable(&self) -> bool {
        true
    }
    async fn terminate(&self) {}
    fn is_workflow_running(&self, tool_use_id: &str) -> bool {
        self.running_workflows.lock().unwrap().contains(tool_use_id)
    }
    fn interrupt(&self) -> bool {
        self.interrupts.fetch_add(1, Ordering::SeqCst);
        true
    }
}

struct Rig {
    _home: tempfile::TempDir,
    paths: Paths,
    services: Arc<Services>,
    sink: Arc<Recorder>,
    router: Arc<Router>,
}

impl Rig {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::new(home.path().join("home"));
        std::fs::create_dir_all(paths.home()).unwrap();
        let sink = Arc::new(Recorder::default());
        let services = Services::new(
            paths.clone(),
            Arc::new(NullHost),
            sink.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
        );
        let mut router = Router::new(services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        Self {
            _home: home,
            paths,
            services,
            sink,
            router: Arc::new(router),
        }
    }

    /// What a window got from one request, greeting excluded.
    async fn ask(&self, kind: &str, payload: Value) -> Vec<Envelope> {
        let window = |rig: &Rig| -> Vec<Envelope> {
            rig.sink
                .sent
                .lock()
                .unwrap()
                .iter()
                .filter(|(to, e)| to == "main" && e.kind != "BRIDGE_READY")
                .map(|(_, e)| e.clone())
                .collect()
        };
        let before = window(self).len();
        let message =
            Envelope::from_value(json!({ "type": kind, "requestId": "r1", "payload": payload }))
                .unwrap();
        self.router.handle("main", message).await;
        window(self).split_off(before)
    }

    fn pushed_to_queue_listeners(&self) -> Vec<Value> {
        self.sink
            .broadcasts
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind == "TASK_QUEUE_CHANGED")
            .map(|e| e.payload.clone().unwrap())
            .collect()
    }
}

async fn flush() {
    for _ in 0..24 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn a_user_turn_goes_through_the_queue_the_way_the_driver_drives_it() {
    let rig = Rig::new();
    let tasks = &rig.services.tasks;
    tasks.ready().await;
    tasks.limiter().set_limit(1).unwrap();

    // sendMessage.ts: a pending message, a steering hook, the work that writes the prompt.
    let written: Arc<Mutex<Vec<String>>> = Arc::default();
    let queued = |content: &str, written: &Arc<Mutex<Vec<String>>>| {
        let pending = PendingMessage::new(
            QueuedPrompt {
                content: content.into(),
                ..Default::default()
            },
            || {},
        );
        let (prompt, log) = (Arc::clone(&pending.prompt), Arc::clone(written));
        let work = Work::new(move |is_cancelled| async move {
            if is_cancelled() {
                return Ok(false);
            }
            log.lock()
                .unwrap()
                .push(prompt.lock().unwrap().content.clone());
            Ok(true)
        });
        tasks
            .limiter()
            .enqueue_user(
                TurnRequest::new("s1", "/project", work, |_| {}),
                UserTurn {
                    user_message_id: format!("id-{content}"),
                    steering: Some(Steering::new(|| Ok(()), |_| async { Ok(true) }, || {})),
                    message: Some(pending),
                },
            )
            .unwrap()
    };

    let first = queued("first", &written);
    let second = queued("second", &written);
    // The driver reads `task.state` to decide whether to announce "queued".
    assert_eq!(first.state, RuntimeTaskState::Starting);
    assert_eq!(second.state, RuntimeTaskState::Queued);
    flush().await;
    assert_eq!(*written.lock().unwrap(), ["first"]);

    // ensureClaudeProcess: the CLI exists, the turn is bound to it.
    tasks.limiter().set_process("s1", Some(4242));
    assert_eq!(
        tasks.limiter().task_for_process("s1", Some(4242)),
        Some(first.id.clone())
    );

    // The CLI's `result`: nothing is steered, so the slot is released and the next turn starts.
    assert!(!tasks.limiter().hold_for_steering("s1"));
    let finished = tasks.limiter().task_for_process("s1", Some(4242)).unwrap();
    tasks
        .limiter()
        .release("s1", Outcome::Completed, Some(&finished));
    flush().await;
    assert_eq!(*written.lock().unwrap(), ["first", "second"]);

    // GET_RUNTIME_TASKS shows the same queue the broadcasts told the windows about.
    let answer = rig
        .ask("GET_RUNTIME_TASKS", json!({ "sessionId": "s1" }))
        .await;
    assert_eq!(answer.len(), 1);
    let body = answer[0].payload.clone().unwrap();
    assert_eq!(body["limit"], 1);
    assert_eq!(body["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(body["tasks"][0]["id"], json!(second.id));
    assert_eq!(body["tasks"][0]["state"], "running");
    let pushes = rig.pushed_to_queue_listeners();
    assert_eq!(pushes.last().unwrap()["tasks"], body["tasks"]);
    let states: Vec<(&str, &str)> = pushes
        .iter()
        .filter_map(|p| {
            Some((
                p["changedTask"]["userMessageId"].as_str()?,
                p["changedTask"]["state"].as_str()?,
            ))
        })
        .collect();
    assert_eq!(
        states,
        [
            ("id-first", "queued"),
            ("id-first", "starting"),
            ("id-second", "queued"),
            ("id-first", "running"),
            ("id-first", "completed"),
            ("id-second", "starting"),
            ("id-second", "running"),
        ]
    );
}

#[tokio::test]
async fn the_stop_of_a_task_row_reaches_the_live_process() {
    let rig = Rig::new();
    let cli = Arc::new(FakeCli::default());
    rig.services
        .sessions
        .get_or_create_session("s1", Some("/project"));
    rig.services.sessions.set_process("s1", Some(cli.clone()));
    let task = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "s1",
            "/project",
            Work::new(|_| async { Ok(true) }),
            |_| {},
        ))
        .unwrap();
    flush().await;
    let answer = rig
        .ask("STOP_RUNTIME_TASK", json!({ "taskId": task.id }))
        .await;
    assert_eq!(answer[0].kind, "ACK");
    assert_eq!(cli.interrupts.load(Ordering::SeqCst), 1);
    assert_eq!(
        rig.services.tasks.limiter().get(&task.id).unwrap().state,
        RuntimeTaskState::Stopping
    );
}

#[tokio::test]
async fn shutting_the_services_down_closes_the_queue() {
    let rig = Rig::new();
    let limiter = rig.services.tasks.limiter().clone();
    limiter.set_limit(1).unwrap();
    let work = || Work::new(|_| async { Ok(true) });
    let running = limiter
        .enqueue(TurnRequest::new("a", "/p", work(), |_| {}))
        .unwrap();
    let waiting = limiter
        .enqueue(TurnRequest::new("b", "/p", work(), |_| {}))
        .unwrap();
    flush().await;
    assert_eq!(
        limiter.get(&running.id).unwrap().state,
        RuntimeTaskState::Running
    );
    assert_eq!(
        limiter.get(&waiting.id).unwrap().state,
        RuntimeTaskState::Queued
    );

    rig.services.shutdown();

    assert!(
        limiter.get(&waiting.id).is_none(),
        "waiting work is cancelled"
    );
    // The turn that was already running keeps its slot until its CLI closes - and when it does,
    // nothing else starts.
    assert!(limiter.get(&running.id).is_some());
    limiter.release("a", Outcome::Failed, None);
    flush().await;
    assert!(limiter.snapshot().tasks.is_empty());
    let refused = limiter
        .enqueue(TurnRequest::new("c", "/p", work(), |_| {}))
        .unwrap_err();
    assert!(refused.0.contains("shutting down"));
}

#[tokio::test]
async fn workflow_events_reach_the_windows_watching_the_session() {
    let rig = Rig::new();
    rig.services.connections.add("w1");
    rig.services.connections.add("w2");
    rig.services.connections.add("elsewhere");
    rig.services.sessions.subscribe("w1", "s1", Some("/p"));
    rig.services.sessions.subscribe("w2", "s1", Some("/p"));
    rig.services
        .sessions
        .subscribe("elsewhere", "s2", Some("/p"));

    let started = json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_1", "task_id": "w1", "workflow_name": "demo-flow", "task_type": "local_workflow" });
    rig.services.workflows.handle_event("s1", &started);
    rig.services.workflows.handle_event(
        "s1",
        &json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1", "workflow_progress": [{ "index": 0, "agentId": "a1", "label": "Scout", "state": "running", "tokens": 5, "toolCalls": 1, "durationMs": 20 }] }),
    );
    assert!(rig.services.workflows.is_running("s1", "toolu_1"));
    assert!(rig.services.workflows.has_running("s1"));

    let sent = rig.sink.sent.lock().unwrap().clone();
    let progress: Vec<&(String, Envelope)> = sent
        .iter()
        .filter(|(_, e)| e.kind == "WORKFLOW_PROGRESS")
        .collect();
    assert_eq!(progress.len(), 4, "two updates for each of the two windows");
    assert!(progress.iter().all(|(to, e)| to != "elsewhere"
        && e.session_id.as_deref() == Some("s1")
        && e.request_id.is_none()));
    let last = progress.last().unwrap().1.payload.clone().unwrap();
    assert_eq!(last["toolUseId"], "toolu_1");
    assert_eq!(last["name"], "demo-flow");
    assert_eq!(last["taskType"], "local_workflow");
    assert_eq!(last["status"], "running");
    assert_eq!(last["agents"][0]["label"], "Scout");
    assert_eq!(last["agents"][0]["tokens"], 5);

    // The process closed: settled and pushed as stopped, and forgotten.
    rig.services.workflows.stop_session("s1");
    assert!(!rig.services.workflows.is_running("s1", "toolu_1"));
    let sent = rig.sink.sent.lock().unwrap().clone();
    let stopped = sent
        .iter()
        .rev()
        .find(|(_, e)| e.kind == "WORKFLOW_PROGRESS")
        .unwrap();
    assert_eq!(stopped.1.payload.as_ref().unwrap()["status"], "stopped");
}

/// A session transcript with two workflows, neither of which has a terminal notification.
fn write_transcript(rig: &Rig, project: &str, runtime: &std::path::Path) {
    let dir = rig
        .paths
        .home()
        .join(".claude")
        .join("projects")
        .join(ai_bridge_core::projects::normalize_project_path(project));
    std::fs::create_dir_all(&dir).unwrap();
    let workflows = runtime.join("subagents").join("workflows").join("wf_live1");
    std::fs::create_dir_all(&workflows).unwrap();
    std::fs::write(
        workflows.join("journal.jsonl"),
        json!({ "type": "started", "agentId": "a1" }).to_string(),
    )
    .unwrap();
    let launched = |id: &str| {
        format!(
            "Workflow launched in background. Task ID: {id}\nTranscript dir: {}",
            workflows.display()
        )
    };
    let entries = [
        json!({ "uuid": "u1", "parentUuid": null, "type": "user", "timestamp": "2025-01-01T00:00:00Z", "message": { "role": "user", "content": [{ "type": "text", "text": "go" }] } }),
        json!({ "uuid": "a1", "parentUuid": "u1", "type": "assistant", "timestamp": "2025-01-01T00:00:01Z", "message": { "role": "assistant", "content": [
            { "type": "tool_use", "id": "toolu_live", "name": "Workflow", "input": { "description": "still going" } },
            { "type": "tool_use", "id": "toolu_dead", "name": "Workflow", "input": { "description": "was interrupted" } },
        ] } }),
        json!({ "uuid": "u2", "parentUuid": "a1", "type": "user", "timestamp": "2025-01-01T00:00:02Z", "message": { "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": "toolu_live", "content": launched("wl") },
            { "type": "tool_result", "tool_use_id": "toolu_dead", "content": launched("wd") },
        ] } }),
    ];
    let text: Vec<String> = entries.iter().map(Value::to_string).collect();
    std::fs::write(dir.join("s1.jsonl"), text.join("\n")).unwrap();
}

#[tokio::test]
async fn load_session_sends_the_reconstructed_workflows_between_the_session_and_its_ack() {
    let rig = Rig::new();
    let runtime = tempfile::tempdir().unwrap();
    let project = rig.paths.home().join("project").display().to_string();
    write_transcript(&rig, &project, runtime.path());
    // The tracker saw one of the two start, so it says that one is still running (as Node's
    // `isWorkflowRunning` did). The CLI of the session is alive too, and claims the OTHER one runs:
    // it is not who is asked.
    rig.services.workflows.handle_event(
        "s1",
        &json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_live", "task_id": "wl", "workflow_name": "still going" }),
    );
    let cli = Arc::new(FakeCli::default());
    cli.running_workflows
        .lock()
        .unwrap()
        .insert("toolu_dead".into());
    rig.services
        .sessions
        .get_or_create_session("s1", Some(&project));
    rig.services.sessions.set_process("s1", Some(cli));

    let answered = rig
        .ask(
            "LOAD_SESSION",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;
    let kinds: Vec<&str> = answered.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "SESSION_LOADED",
            "WORKFLOW_PROGRESS",
            "WORKFLOW_PROGRESS",
            "ACK"
        ]
    );
    let by_name = |name: &str| {
        answered
            .iter()
            .filter(|e| e.kind == "WORKFLOW_PROGRESS")
            .map(|e| e.payload.clone().unwrap())
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("no workflow named {name}"))
    };
    let live = by_name("still going");
    assert_eq!(live["status"], "running");
    assert_eq!(live["toolUseId"], "toolu_live");
    assert_eq!(live["taskId"], "wl");
    assert_eq!(live["workflowId"], "wf_live1");
    assert_eq!(live["agents"][0]["agentId"], "a1");
    assert_eq!(live["agents"][0]["status"], "running");
    let dead = by_name("was interrupted");
    assert_eq!(dead["status"], "stopped");
    assert_eq!(dead["agents"][0]["status"], "stopped");
    // WORKFLOW_PROGRESS goes to the window that loaded, not to the session's subscribers.
    assert!(answered
        .iter()
        .filter(|e| e.kind == "WORKFLOW_PROGRESS")
        .all(|e| e.session_id.is_none() && e.request_id.is_none()));
}

#[tokio::test]
async fn load_session_without_a_cli_settles_every_workflow_without_a_notification() {
    let rig = Rig::new();
    let runtime = tempfile::tempdir().unwrap();
    let project = rig.paths.home().join("project").display().to_string();
    write_transcript(&rig, &project, runtime.path());
    let answered = rig
        .ask(
            "LOAD_SESSION",
            json!({ "workingDir": project, "sessionId": "s1" }),
        )
        .await;
    let statuses: Vec<String> = answered
        .iter()
        .filter(|e| e.kind == "WORKFLOW_PROGRESS")
        .map(|e| {
            e.payload.as_ref().unwrap()["status"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(statuses, ["stopped", "stopped"]);
}

#[tokio::test]
async fn older_pages_do_not_reconstruct_workflows_again() {
    let rig = Rig::new();
    let runtime = tempfile::tempdir().unwrap();
    let project = rig.paths.home().join("project").display().to_string();
    write_transcript(&rig, &project, runtime.path());
    let answered = rig
        .ask(
            "LOAD_OLDER_MESSAGES",
            json!({ "workingDir": project, "sessionId": "s1", "beforeUuid": "a1" }),
        )
        .await;
    assert!(answered.iter().all(|e| e.kind != "WORKFLOW_PROGRESS"));
}
