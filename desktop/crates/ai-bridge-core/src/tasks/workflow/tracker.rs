//! Live progress of background tasks: workflows, background Bash commands and backgrounded Agents.
//!
//! Ports `WorkflowProgressTracker` of `backend/src/core/features/workflow-tracker.ts` and the
//! tracker halves of `workflow-tracker.test.ts`.
//!
//! The CLI's stdout stream carries rich `{type:"system", subtype:"task_*"}` events:
//! `task_started` (id, name, script), `task_progress` / `task_updated` (a `workflow_progress`
//! array of per-agent deltas) and `task_notification` (final status, output file, usage). They are
//! not persisted, so they are translated here straight into a [`WorkflowTask`] and pushed as
//! `WORKFLOW_PROGRESS` to the windows watching the session. After a reload
//! [`super::reconstruct_workflow_tasks`] rebuilds what the transcript can tell.
//!
//! Feed it every event the CLI writes ([`WorkflowProgressTracker::handle_event`]); it only reads
//! them - the raw event is still forwarded to the UI unchanged by the caller.
//!
//! The broadcast callback runs with the tracker's lock held, so pushes leave in the order the
//! changes happened; it must not call back into the tracker.

use super::parse::{
    content_blocks, immediate_agent_result, immediate_bash_result, immediate_result, meta_name,
    meta_phases, task_not_found_id, tool_result_text,
};
use super::reconstruct::{nonzero, num, settle_agents};
use super::types::{
    AgentStatus, BackgroundTaskType, WorkflowAgent, WorkflowStatus, WorkflowTask, WorkflowUsage,
};
use crate::sessions::js::is_truthy;
use crate::sessions::LiveSessions;
use crate::time::now_millis;
use serde_json::{Map, Number, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

/// Live agent `state` values that count as finished.
const AGENT_DONE_STATES: [&str; 3] = ["done", "completed", "success"];

/// Where a task's progress goes: `(session id, WORKFLOW_PROGRESS payload)`.
pub type Broadcast = Arc<dyn Fn(&str, Map<String, Value>) + Send + Sync>;

/// One agent slot. `task_progress` events are deltas (only the changed agent), and `agentId` is
/// the runtime instance - it changes when a slot is retried or rerun - so agents are keyed by the
/// stable global `index`, their fields merged, and the task's list rebuilt in slot order.
struct Slot {
    key: String,
    /// The CLI's `index`, as the number it sent (`order: index` in Node).
    order: f64,
    agent: WorkflowAgent,
}

struct WatchEntry {
    /// `${sessionId}::${toolUseId}`
    key: String,
    session_id: String,
    task: WorkflowTask,
    slots: Vec<Slot>,
    last_serialized: Option<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn zero() -> Number {
    Number::from(0)
}

/// `str(v)`: a non-empty string.
fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn field<'a>(event: &'a Value, key: &str) -> Option<&'a Value> {
    event.get(key)
}

pub struct WorkflowProgressTracker {
    broadcast: Broadcast,
    /// In the order the entries appeared (a `Map` in Node, iterated in that order).
    entries: Mutex<Vec<WatchEntry>>,
}

impl WorkflowProgressTracker {
    pub fn new(broadcast: Broadcast) -> Self {
        Self {
            broadcast,
            entries: Mutex::new(Vec::new()),
        }
    }

    /// A tracker that pushes to the windows subscribed to the task's session.
    pub fn for_sessions(sessions: Arc<LiveSessions>) -> Self {
        Self::new(Arc::new(move |session_id, payload| {
            sessions.broadcast_to_session(
                session_id,
                crate::MessageType::WORKFLOW_PROGRESS,
                payload,
                None,
            );
        }))
    }

    /// Feed every CLI stream event here (side effects only; never fails the caller).
    pub fn handle_event(&self, session_id: &str, event: &Value) {
        let handled = catch_unwind(AssertUnwindSafe(|| {
            match event.get("type").and_then(Value::as_str) {
                Some("system") => match event.get("subtype").and_then(Value::as_str) {
                    Some("task_started") => self.on_started(session_id, event),
                    Some("task_progress" | "task_updated") => self.on_progress(session_id, event),
                    Some("task_notification") => self.on_notification(session_id, event),
                    _ => {}
                },
                Some("user") => {
                    self.on_immediate_result(session_id, event);
                    self.on_task_not_found(session_id, event);
                }
                _ => {}
            }
        }));
        if handled.is_err() {
            tracing::error!("workflow-tracker handle_event failed");
        }
    }

    fn key(session_id: &str, tool_use_id: &str) -> String {
        format!("{session_id}::{tool_use_id}")
    }

    fn ensure_entry<'a>(
        entries: &'a mut Vec<WatchEntry>,
        session_id: &str,
        tool_use_id: &str,
    ) -> &'a mut WatchEntry {
        let key = Self::key(session_id, tool_use_id);
        let index = match entries.iter().position(|entry| entry.key == key) {
            Some(index) => index,
            None => {
                entries.push(WatchEntry {
                    key,
                    session_id: session_id.to_owned(),
                    task: WorkflowTask::new(tool_use_id, now_millis()),
                    slots: Vec::new(),
                    last_serialized: None,
                });
                entries.len() - 1
            }
        };
        &mut entries[index]
    }

    fn on_started(&self, session_id: &str, event: &Value) {
        let Some(tool_use_id) = event.get("tool_use_id").and_then(Value::as_str) else {
            return;
        };
        let mut entries = lock(&self.entries);
        let entry = Self::ensure_entry(&mut entries, session_id, tool_use_id);
        let task = &mut entry.task;
        let prompt = event.get("prompt").and_then(Value::as_str);
        if let Some(task_id) = event.get("task_id").and_then(Value::as_str) {
            task.task_id = Some(task_id.to_owned());
        }
        if let Some(kind) = event
            .get("task_type")
            .and_then(Value::as_str)
            .and_then(BackgroundTaskType::from_text)
        {
            task.task_type = Some(kind);
        }
        let description = event.get("description").and_then(Value::as_str);
        if let Some(description) = description.filter(|d| !d.is_empty()) {
            task.description = Some(description.to_owned());
        }
        let workflow_name = event
            .get("workflow_name")
            .and_then(Value::as_str)
            .unwrap_or("");
        // A plain background Bash command has no workflow_name or meta script to name itself
        // with - fall back to its description rather than leaving the placeholder 'workflow'
        // (#347: that placeholder is what made the panel mislabel bash tasks as "workflow", with a
        // transcript modal that had nothing to show).
        let name = [
            Some(workflow_name.to_owned()),
            meta_name(prompt),
            description.map(str::to_owned),
        ]
        .into_iter()
        .flatten()
        .find(|name| !name.is_empty());
        if let Some(name) = name {
            task.name = name;
        }
        if task.phases.is_empty() {
            task.phases = meta_phases(prompt);
        }
        task.started_at = now_millis();
        Self::publish(&self.broadcast, entry);
    }

    fn on_progress(&self, session_id: &str, event: &Value) {
        let Some(tool_use_id) = event.get("tool_use_id").and_then(Value::as_str) else {
            return;
        };
        let mut entries = lock(&self.entries);
        let entry = Self::ensure_entry(&mut entries, session_id, tool_use_id);
        if let Some(task_id) = event.get("task_id").and_then(Value::as_str) {
            entry.task.task_id = Some(task_id.to_owned());
        }

        if let Some(deltas) = event.get("workflow_progress").and_then(Value::as_array) {
            // Merge each delta into its slot, keyed by the agent's global `index` (stable across
            // retries and reruns, where `agentId` changes and `phaseIndex` may be absent on early
            // "queued" deltas). Later deltas carry more complete state; an empty field falls back
            // to the previously seen value.
            for raw in deltas.iter().filter(|raw| raw.is_object()) {
                let agent_id = text(raw.get("agentId"));
                let label = text(raw.get("label"));
                // A pure placeholder delta with no identity yet (no id and no label).
                if agent_id.is_none() && label.is_none() {
                    continue;
                }
                let index = num(raw.get("index"));
                let key = index.to_string(); // `String(index)`
                let order = index.as_f64().unwrap_or(0.0);
                let previous = entry
                    .slots
                    .iter()
                    .find(|s| s.key == key)
                    .map(|s| s.agent.clone());
                let state = text(raw.get("state"));
                let agent_id = agent_id
                    .map(str::to_owned)
                    .or_else(|| previous.as_ref().map(|p| p.agent_id.clone()))
                    .unwrap_or_else(|| key.clone());
                let given = |name: &str| raw.get(name).filter(|value| !value.is_null());
                let agent = WorkflowAgent {
                    label: label
                        .map(str::to_owned)
                        .or_else(|| previous.as_ref().map(|p| p.label.clone()))
                        .unwrap_or_else(|| agent_id.chars().take(8).collect()),
                    status: match state {
                        Some(state) if AGENT_DONE_STATES.contains(&state) => AgentStatus::Done,
                        Some(_) => AgentStatus::Running,
                        None => previous.as_ref().map_or(AgentStatus::Running, |p| p.status),
                    },
                    tokens: given("tokens").map_or_else(
                        || previous.as_ref().map_or_else(zero, |p| p.tokens.clone()),
                        |v| num(Some(v)),
                    ),
                    tools: given("toolCalls").map_or_else(
                        || previous.as_ref().map_or_else(zero, |p| p.tools.clone()),
                        |v| num(Some(v)),
                    ),
                    duration_ms: given("durationMs").map_or_else(
                        || {
                            previous
                                .as_ref()
                                .map_or_else(zero, |p| p.duration_ms.clone())
                        },
                        |v| num(Some(v)),
                    ),
                    agent_id,
                };
                match entry.slots.iter_mut().find(|s| s.key == key) {
                    Some(slot) => {
                        slot.order = order;
                        slot.agent = agent;
                    }
                    None => entry.slots.push(Slot { key, order, agent }),
                }
            }
            let mut ordered: Vec<&Slot> = entry.slots.iter().collect();
            // `sort((x, y) => x.order - y.order)`: stable, by the number itself.
            ordered.sort_by(|a, b| a.order.total_cmp(&b.order));
            entry.task.agents = ordered.into_iter().map(|slot| slot.agent.clone()).collect();
        }

        // Live workflow-level usage. durationMs is left out while running so the inline card's
        // client-side timer keeps ticking; it is set when the task is finalized.
        let usage = field(event, "usage");
        if is_truthy(usage) {
            let usage = usage.unwrap_or(&Value::Null);
            entry.task.usage = Some(WorkflowUsage {
                agent_count: nonzero(Number::from(entry.task.agents.len())),
                subagent_tokens: nonzero(num(usage.get("total_tokens"))),
                tool_uses: nonzero(num(usage.get("tool_uses"))),
                duration_ms: None,
            });
        }
        Self::publish(&self.broadcast, entry);
    }

    fn on_notification(&self, session_id: &str, event: &Value) {
        let Some(tool_use_id) = event.get("tool_use_id").and_then(Value::as_str) else {
            return;
        };
        let mut entries = lock(&self.entries);
        let key = Self::key(session_id, tool_use_id);
        let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) else {
            return;
        };
        let task = &mut entry.task;

        task.status = event
            .get("status")
            .and_then(Value::as_str)
            .map_or(WorkflowStatus::Completed, WorkflowStatus::from_text);
        // Settle stragglers whose final delta we missed: a completed workflow finished them
        // (green); a stopped or failed one cut them off (grey).
        let status = task.status.clone();
        settle_agents(&mut task.agents, &status);
        if let Some(summary) = event.get("summary").and_then(Value::as_str) {
            task.summary = Some(summary.to_owned());
        }
        if let Some(task_id) = event.get("task_id").and_then(Value::as_str) {
            task.task_id = Some(task_id.to_owned());
        }

        if let Some(output_file) = event
            .get("output_file")
            .and_then(Value::as_str)
            .filter(|file| !file.is_empty())
        {
            task.output_file = Some(output_file.to_owned());
            // Only a dynamic workflow's output file is the JSON envelope read_output_file
            // expects ({summary, result}). A plain background Bash task's output file is its raw
            // stdout/stderr log (#347), and a backgrounded Agent's is its own JSONL transcript
            // (#383) - neither is that envelope. Both already got summary and status from this
            // event, and their "result" is the file itself, read on demand by
            // GET_BACKGROUND_TASK_OUTPUT.
            if task.task_type == Some(BackgroundTaskType::LocalWorkflow) {
                let parsed = read_output_file(Path::new(output_file));
                if let Some(summary) = parsed.summary.filter(|s| !s.is_empty()) {
                    if !is_truthy(event.get("summary")) {
                        task.summary = Some(summary);
                    }
                }
                if parsed.result.is_some() {
                    task.result = parsed.result;
                }
            }
        }

        let usage = event.get("usage").unwrap_or(&Value::Null);
        task.usage = Some(WorkflowUsage {
            agent_count: nonzero(Number::from(task.agents.len()))
                .or_else(|| nonzero(num(usage.get("agent_count")))),
            subagent_tokens: nonzero(num(usage.get("total_tokens"))),
            tool_uses: nonzero(num(usage.get("tool_uses"))),
            duration_ms: nonzero(num(usage.get("duration_ms"))),
        });
        task.ended_at = Some(now_millis());
        Self::publish(&self.broadcast, entry);
    }

    /// The Workflow tool's immediate tool_result (not a `task_*` system event - an ordinary
    /// `type:"user"` message) carries `transcriptDir` in its text ("Transcript dir: ..."). The
    /// `task_progress` events never repeat it, so without this the live task would not learn its
    /// transcriptDir until a reload ran the reconstruction, leaving the agent-transcript modal
    /// unable to fetch anything for a workflow that is still running (#347).
    fn on_immediate_result(&self, session_id: &str, event: &Value) {
        let mut entries = lock(&self.entries);
        for block in content_blocks(event) {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let Some(tool_use_id) = block.get("tool_use_id").and_then(Value::as_str) else {
                continue;
            };
            let key = Self::key(session_id, tool_use_id);
            let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) else {
                continue;
            };
            let result_text = tool_result_text(block, event);
            let task = &mut entry.task;
            let has = |value: &Option<String>| value.as_deref().is_some_and(|v| !v.is_empty());

            match task.task_type {
                Some(BackgroundTaskType::LocalBash) => {
                    // A plain background Bash task has no transcriptDir or agents - its output
                    // log path is available at once, as a workflow's transcriptDir is, well
                    // before the terminal notification (#347).
                    if has(&task.output_file) {
                        continue;
                    }
                    let (task_id, output_file) = immediate_bash_result(&result_text);
                    let Some(output_file) = output_file.filter(|file| !file.is_empty()) else {
                        continue;
                    };
                    task.task_id = task_id.or_else(|| task.task_id.take());
                    task.output_file = Some(output_file);
                }
                Some(BackgroundTaskType::LocalAgent) => {
                    // A backgrounded Agent/Task call has no transcriptDir or agents either - it is
                    // one agent, not a workflow of many. Its taskId already arrived on
                    // task_started; only the output file (its own JSONL transcript) is new (#383).
                    if has(&task.output_file) {
                        continue;
                    }
                    let Some(output_file) =
                        immediate_agent_result(&result_text).filter(|file| !file.is_empty())
                    else {
                        continue;
                    };
                    task.output_file = Some(output_file);
                }
                _ => {
                    if has(&task.transcript_dir) {
                        continue;
                    }
                    let (task_id, transcript_dir) = immediate_result(&result_text);
                    let Some(dir) = transcript_dir.filter(|dir| !dir.is_empty()) else {
                        continue;
                    };
                    task.task_id = task_id.or_else(|| task.task_id.take());
                    task.workflow_id = dir.rsplit(['/', '\\']).next().map(str::to_owned);
                    task.transcript_dir = Some(dir);
                }
            }
            Self::publish(&self.broadcast, entry);
        }
    }

    /// Settle any tracked task whose task id the CLI just declared unknown
    /// ([`task_not_found_id`]) - for example a cancel click that resolved into the TaskStop
    /// reminder fallback, which then found nothing to stop. Without this such a task stays
    /// `running` for ever: no terminal notification is coming for a task the CLI itself already
    /// forgot, and the panel keeps ticking its token and duration counters on a corpse.
    fn on_task_not_found(&self, session_id: &str, event: &Value) {
        let mut entries = lock(&self.entries);
        for block in content_blocks(event) {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let Some(dead) = task_not_found_id(&tool_result_text(block, event)) else {
                continue;
            };
            for entry in entries.iter_mut() {
                if entry.session_id == session_id
                    && entry.task.task_id.as_deref() == Some(dead.as_str())
                {
                    Self::settle_stopped(&self.broadcast, entry);
                }
            }
        }
    }

    /// Push the task if anything about it changed since the last push.
    fn publish(broadcast: &Broadcast, entry: &mut WatchEntry) {
        let Ok(serialized) = serde_json::to_string(&entry.task) else {
            return;
        };
        if entry.last_serialized.as_deref() == Some(serialized.as_str()) {
            return;
        }
        entry.last_serialized = Some(serialized);
        if let Ok(Value::Object(payload)) = serde_json::to_value(&entry.task) {
            broadcast(&entry.session_id, payload);
        }
    }

    /// Settle a still-running task as `stopped` and push a final update. No-op once the task has
    /// reached a terminal status (completed, failed, stopped), so a normal notification finish is
    /// never overwritten.
    fn settle_stopped(broadcast: &Broadcast, entry: &mut WatchEntry) {
        if !entry.task.status.is_running() {
            return;
        }
        let task = &mut entry.task;
        task.status = WorkflowStatus::Stopped;
        let ended_at = now_millis();
        task.ended_at = Some(ended_at);
        let status = task.status.clone();
        settle_agents(&mut task.agents, &status);
        let mut usage = task.usage.clone().unwrap_or_default();
        usage.duration_ms = Some(
            usage
                .duration_ms
                .unwrap_or_else(|| Number::from(ended_at - task.started_at)),
        );
        task.usage = Some(usage);
        Self::publish(broadcast, entry);
    }

    /// Whether a workflow is still actually running in this process - a live entry exists and has
    /// not reached a terminal status. Reconstruction uses it to tell a genuinely running workflow
    /// apart from a stopped one that lacks a terminal `<task-notification>` in the transcript.
    pub fn is_running(&self, session_id: &str, tool_use_id: &str) -> bool {
        let key = Self::key(session_id, tool_use_id);
        lock(&self.entries)
            .iter()
            .find(|entry| entry.key == key)
            .is_some_and(|entry| entry.task.status.is_running())
    }

    /// Whether any task of the session is still running (a session with one is not idle).
    pub fn has_running(&self, session_id: &str) -> bool {
        lock(&self.entries)
            .iter()
            .any(|entry| entry.session_id == session_id && entry.task.status.is_running())
    }

    /// How many tasks are still running, in every session: what installing an update would end
    /// (the CLIs go with the app). A session whose CLI closed has no entries left.
    pub fn running_count(&self) -> usize {
        lock(&self.entries)
            .iter()
            .filter(|entry| entry.task.status.is_running())
            .count()
    }

    /// Settle every still-running task of a session as `stopped`. The entries are kept: the CLI
    /// process is still alive, so the panel keeps showing them under "Finished" rather than
    /// dropping them.
    ///
    /// An interrupt does **not** call this (#330): it ends the turn but leaves background tasks
    /// running, and a single Escape must not wipe the Background tasks panel.
    pub fn stop_running(&self, session_id: &str) {
        for entry in lock(&self.entries).iter_mut() {
            if entry.session_id == session_id {
                Self::settle_stopped(&self.broadcast, entry);
            }
        }
    }

    /// Forget all tasks of a session (the CLI process closed). The process is gone, so a task
    /// still running can never reach a terminal notification: it is settled and pushed as
    /// `stopped` before its entry is dropped, otherwise the window would show it as running for
    /// ever.
    pub fn stop_session(&self, session_id: &str) {
        let mut entries = lock(&self.entries);
        let mut index = 0;
        while index < entries.len() {
            if entries[index].session_id != session_id {
                index += 1;
                continue;
            }
            Self::settle_stopped(&self.broadcast, &mut entries[index]);
            entries.remove(index);
        }
    }
}

/// A workflow task's `.output` JSON file: its summary and result (best-effort).
struct OutputFile {
    summary: Option<String>,
    result: Option<String>,
}

fn read_output_file(path: &Path) -> OutputFile {
    let none = OutputFile {
        summary: None,
        result: None,
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return none;
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return none;
    };
    let summary = parsed
        .get("summary")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let result = parsed.get("result").map(|result| match result {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    });
    OutputFile { summary, result }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::workflow::reconstruct_workflow_tasks;
    use serde_json::json;

    type Pushed = Arc<Mutex<Vec<(String, WorkflowTask)>>>;

    /// A tracker whose pushes are captured, as the tests of `workflow-tracker.test.ts` did.
    fn make() -> (WorkflowProgressTracker, Pushed) {
        let pushed: Pushed = Arc::default();
        let sink = Arc::clone(&pushed);
        let tracker = WorkflowProgressTracker::new(Arc::new(move |session, payload| {
            let task: WorkflowTask = serde_json::from_value(Value::Object(payload)).unwrap();
            lock(&sink).push((session.to_owned(), task));
        }));
        (tracker, pushed)
    }

    fn last(pushed: &Pushed) -> WorkflowTask {
        lock(pushed).last().expect("something was pushed").1.clone()
    }

    fn count(pushed: &Pushed) -> usize {
        lock(pushed).len()
    }

    fn started() -> Value {
        json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_1", "task_id": "w1", "workflow_name": "demo-flow" })
    }

    fn tool_result(tool_use_id: &str, content: &str) -> Value {
        json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": tool_use_id, "content": content }] } })
    }

    // --- stop handling ------------------------------------------------------------------------

    #[test]
    fn settles_a_running_workflow_as_stopped_on_stop_running_and_pushes_it() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        assert_eq!(last(&pushed).status, WorkflowStatus::Running);

        tracker.stop_running("s1");
        let task = last(&pushed);
        assert_eq!(task.status, WorkflowStatus::Stopped);
        assert!(task.ended_at.unwrap() > 0);
        assert!(task.usage.unwrap().duration_ms.unwrap().as_f64().unwrap() >= 0.0);
    }

    #[test]
    fn does_not_overwrite_a_completed_workflow_when_stopped_afterwards() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed" }),
        );
        assert_eq!(last(&pushed).status, WorkflowStatus::Completed);
        let before = count(&pushed);

        tracker.stop_running("s1");
        assert_eq!(last(&pushed).status, WorkflowStatus::Completed);
        assert_eq!(count(&pushed), before);
    }

    #[test]
    fn only_touches_workflows_of_the_targeted_session() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        let mut other = started();
        other["tool_use_id"] = "toolu_2".into();
        tracker.handle_event("s2", &other);

        tracker.stop_running("s1");
        let s2: Vec<_> = lock(&pushed)
            .iter()
            .filter(|(_, task)| task.tool_use_id == "toolu_2")
            .map(|(_, task)| task.status.clone())
            .collect();
        assert!(s2.iter().all(|status| *status == WorkflowStatus::Running));
        assert!(tracker.is_running("s2", "toolu_2"));
        assert!(tracker.has_running("s2"));
        assert!(!tracker.has_running("s1"));
    }

    #[test]
    fn settles_still_running_workflows_on_process_close_and_forgets_them() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        tracker.stop_session("s1");
        assert_eq!(last(&pushed).status, WorkflowStatus::Stopped);
        assert_eq!(lock(&pushed).last().unwrap().0, "s1");
        // The entry is gone: a late notification for it is ignored, and nothing is running.
        let before = count(&pushed);
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed" }),
        );
        assert_eq!(count(&pushed), before);
        assert!(!tracker.has_running("s1"));
    }

    #[test]
    fn stop_running_keeps_the_entries_unlike_stop_session() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        tracker.stop_running("s1");
        let before = count(&pushed);
        // Still tracked: its events keep updating the (stopped) entry.
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed", "summary": "late" }),
        );
        assert_eq!(count(&pushed), before + 1);
        assert_eq!(last(&pushed).summary.as_deref(), Some("late"));
    }

    #[test]
    fn is_running_reflects_live_state_and_flips_off_once_stopped() {
        let (tracker, _) = make();
        assert!(!tracker.is_running("s1", "toolu_1")); // unknown
        tracker.handle_event("s1", &started());
        assert!(tracker.is_running("s1", "toolu_1"));
        assert!(!tracker.is_running("s2", "toolu_1")); // wrong session
        tracker.stop_running("s1");
        assert!(!tracker.is_running("s1", "toolu_1"));
    }

    #[test]
    fn picks_up_the_transcript_dir_from_the_workflow_tool_result_while_the_workflow_is_live() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        assert_eq!(last(&pushed).transcript_dir, None);

        let launched = "Workflow launched in background. Task ID: w1\nTranscript dir: /home/user/.claude/projects/p/s/subagents/workflows/wf_live123";
        tracker.handle_event("s1", &tool_result("toolu_1", launched));

        let task = last(&pushed);
        assert_eq!(
            task.transcript_dir.as_deref(),
            Some("/home/user/.claude/projects/p/s/subagents/workflows/wf_live123")
        );
        assert_eq!(task.workflow_id.as_deref(), Some("wf_live123"));
        assert_eq!(task.task_id.as_deref(), Some("w1"));
    }

    #[test]
    fn ignores_a_user_tool_result_for_an_unknown_tool_use_id() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &tool_result("toolu_unknown", "Transcript dir: /x"));
        assert_eq!(count(&pushed), 0);
    }

    #[test]
    fn does_not_overwrite_the_transcript_dir_once_set() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        tracker.handle_event(
            "s1",
            &tool_result(
                "toolu_1",
                "Workflow launched in background. Task ID: w1\nTranscript dir: /first",
            ),
        );
        assert_eq!(last(&pushed).transcript_dir.as_deref(), Some("/first"));
        let before = count(&pushed);
        tracker.handle_event(
            "s1",
            &tool_result(
                "toolu_1",
                "Workflow launched in background. Task ID: w1\nTranscript dir: /second",
            ),
        );
        assert_eq!(last(&pushed).transcript_dir.as_deref(), Some("/first"));
        assert_eq!(count(&pushed), before);
    }

    // --- local_bash background tasks (#347) ---------------------------------------------------

    fn bash_started() -> Value {
        json!({
            "type": "system", "subtype": "task_started", "tool_use_id": "toolu_bash1", "task_id": "b1vd4nw2o",
            "description": "60s background job printing a count every second", "task_type": "local_bash",
        })
    }

    #[test]
    fn tags_the_task_type_and_names_the_task_from_its_description_not_the_workflow_placeholder() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &bash_started());
        let task = last(&pushed);
        assert_eq!(task.task_type, Some(BackgroundTaskType::LocalBash));
        assert_eq!(
            task.name,
            "60s background job printing a count every second"
        );
        assert!(task.agents.is_empty());
    }

    #[test]
    fn does_not_parse_a_local_bash_output_file_as_a_workflow_envelope() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("b1vd4nw2o.output");
        // Even a log that happens to be valid JSON is not the envelope of a bash task.
        std::fs::write(&log, "{\"summary\":\"from file\",\"result\":\"from file\"}").unwrap();
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &bash_started());
        tracker.handle_event(
            "s1",
            &json!({
                "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_bash1", "task_id": "b1vd4nw2o",
                "status": "completed", "output_file": log.to_str().unwrap(),
                "summary": "Background command \"60s background job printing a count every second\" completed (exit code 0)",
            }),
        );
        let task = last(&pushed);
        assert_eq!(task.status, WorkflowStatus::Completed);
        assert_eq!(task.output_file.as_deref(), Some(log.to_str().unwrap()));
        // The log is read on demand by GET_BACKGROUND_TASK_OUTPUT, not here; the event's own
        // summary survives.
        assert_eq!(task.result, None);
        assert_eq!(
            task.summary.as_deref(),
            Some("Background command \"60s background job printing a count every second\" completed (exit code 0)")
        );
    }

    #[test]
    fn a_workflow_output_file_supplies_the_result_and_a_missing_summary() {
        let dir = tempfile::tempdir().unwrap();
        let envelope = dir.path().join("w1.output");
        std::fs::write(
            &envelope,
            "{\"summary\":\"from file\",\"result\":{\"ok\":true}}",
        )
        .unwrap();
        let (tracker, pushed) = make();
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_1", "task_id": "w1", "workflow_name": "demo", "task_type": "local_workflow" }),
        );
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed", "output_file": envelope.to_str().unwrap() }),
        );
        let task = last(&pushed);
        assert_eq!(task.summary.as_deref(), Some("from file"));
        assert_eq!(task.result.as_deref(), Some("{\n  \"ok\": true\n}"));

        // The event's own summary wins over the file's, and an unreadable file changes nothing.
        let (tracker, pushed) = make();
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_1", "workflow_name": "demo", "task_type": "local_workflow" }),
        );
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed", "summary": "event", "output_file": envelope.to_str().unwrap() }),
        );
        assert_eq!(last(&pushed).summary.as_deref(), Some("event"));
        assert_eq!(
            last(&pushed).result.as_deref(),
            Some("{\n  \"ok\": true\n}")
        );
        let (tracker, pushed) = make();
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_1", "workflow_name": "demo", "task_type": "local_workflow" }),
        );
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "failed", "output_file": dir.path().join("none.output").to_str().unwrap() }),
        );
        assert_eq!(last(&pushed).result, None);
        assert_eq!(last(&pushed).status, WorkflowStatus::Failed);
    }

    #[test]
    fn leaves_the_task_type_of_an_ordinary_workflow_event_as_the_cli_said() {
        let (tracker, pushed) = make();
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_wf1", "task_id": "w1", "workflow_name": "demo-flow", "task_type": "local_workflow" }),
        );
        assert_eq!(
            last(&pushed).task_type,
            Some(BackgroundTaskType::LocalWorkflow)
        );
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        assert_eq!(last(&pushed).task_type, None);
        let (tracker, pushed) = make();
        let mut unknown = started();
        unknown["task_type"] = "something_new".into();
        tracker.handle_event("s1", &unknown);
        assert_eq!(last(&pushed).task_type, None);
    }

    #[test]
    fn picks_up_the_output_file_from_a_local_bash_tool_result_before_the_notification() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &bash_started());
        assert_eq!(last(&pushed).output_file, None);

        let result = "Command running in background with ID: b0i10sn6r. Output is being written to: /private/tmp/claude-501/-private-tmp-ccg-demo/bf89560d/tasks/b0i10sn6r.output. You will be notified when it completes. To check interim output, use Read on that file path.";
        tracker.handle_event("s1", &tool_result("toolu_bash1", result));

        let task = last(&pushed);
        assert_eq!(
            task.output_file.as_deref(),
            Some("/private/tmp/claude-501/-private-tmp-ccg-demo/bf89560d/tasks/b0i10sn6r.output")
        );
        assert_eq!(task.task_id.as_deref(), Some("b0i10sn6r"));
        // A bash task's result is never mistaken for a Workflow's "Transcript dir:" result.
        assert_eq!(task.transcript_dir, None);
        assert_eq!(task.workflow_id, None);
    }

    #[test]
    fn does_not_overwrite_the_output_file_once_set_from_the_immediate_tool_result() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &bash_started());
        tracker.handle_event(
            "s1",
            &tool_result("toolu_bash1", "Command running in background with ID: b0i10sn6r. Output is being written to: /first.output. more text."),
        );
        assert_eq!(last(&pushed).output_file.as_deref(), Some("/first.output"));
        tracker.handle_event(
            "s1",
            &tool_result("toolu_bash1", "Command running in background with ID: b0i10sn6r. Output is being written to: /second.output. more text."),
        );
        assert_eq!(last(&pushed).output_file.as_deref(), Some("/first.output"));
    }

    #[test]
    fn picks_up_the_output_file_of_a_backgrounded_agent_from_its_tool_result() {
        let (tracker, pushed) = make();
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_agent1", "task_id": "ac1", "description": "Investigate", "task_type": "local_agent" }),
        );
        tracker.handle_event(
            "s1",
            &tool_result("toolu_agent1", "Async agent launched successfully.\nagentId: ac1\noutput_file: /tmp/agent-ac1.jsonl\nThe agent is working."),
        );
        let task = last(&pushed);
        assert_eq!(task.output_file.as_deref(), Some("/tmp/agent-ac1.jsonl"));
        assert_eq!(task.task_id.as_deref(), Some("ac1"));
        assert_eq!(task.transcript_dir, None);
    }

    // --- "No task found" settling (#383) ------------------------------------------------------

    fn agent_started() -> Value {
        json!({ "type": "system", "subtype": "task_started", "tool_use_id": "toolu_agent1", "task_id": "ac1d41ea660ea28e4", "description": "Investigate the repo", "task_type": "local_agent" })
    }

    fn task_stop_error(task_id: &str) -> Value {
        tool_result(
            "toolu_taskstop1",
            &format!("<tool_use_error>No task found with ID: {task_id}</tool_use_error>"),
        )
    }

    #[test]
    fn settles_a_running_task_to_stopped_when_the_cli_reports_it_unknown() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &agent_started());
        assert_eq!(last(&pushed).status, WorkflowStatus::Running);

        tracker.handle_event("s1", &task_stop_error("ac1d41ea660ea28e4"));

        let task = last(&pushed);
        assert_eq!(task.status, WorkflowStatus::Stopped);
        assert!(task.ended_at.unwrap() > 0);
    }

    #[test]
    fn does_not_settle_a_task_in_a_different_session() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &agent_started());
        tracker.handle_event("s2", &task_stop_error("ac1d41ea660ea28e4"));
        assert!(lock(&pushed)
            .iter()
            .filter(|(_, task)| task.tool_use_id == "toolu_agent1")
            .all(|(_, task)| task.status == WorkflowStatus::Running));
    }

    #[test]
    fn does_not_overwrite_an_already_completed_task() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &agent_started());
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_agent1", "task_id": "ac1d41ea660ea28e4", "status": "completed" }),
        );
        assert_eq!(last(&pushed).status, WorkflowStatus::Completed);
        tracker.handle_event("s1", &task_stop_error("ac1d41ea660ea28e4"));
        assert_eq!(last(&pushed).status, WorkflowStatus::Completed);
    }

    #[test]
    fn ignores_a_no_task_found_for_a_task_id_nothing_is_tracking() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &agent_started());
        let before = count(&pushed);
        tracker.handle_event("s1", &task_stop_error("some-other-id"));
        assert_eq!(count(&pushed), before);
    }

    // --- live progress ------------------------------------------------------------------------

    #[test]
    fn names_the_task_from_the_workflow_name_then_the_script_meta_then_the_description() {
        let named = |event: Value| {
            let (tracker, pushed) = make();
            tracker.handle_event("s1", &event);
            last(&pushed)
        };
        let base = json!({ "type": "system", "subtype": "task_started", "tool_use_id": "t" });
        let mut event = base.clone();
        event["workflow_name"] = "from-name".into();
        event["prompt"] = "export const meta = { name: 'from-meta' }".into();
        assert_eq!(named(event).name, "from-name");
        let mut event = base.clone();
        event["prompt"] = "export const meta = { name: 'from-meta', phases: [{ title: 'One', detail: 'first' }] }".into();
        event["description"] = "described".into();
        let task = named(event);
        assert_eq!(task.name, "from-meta");
        assert_eq!(task.phases.len(), 1);
        assert_eq!(task.phases[0].detail.as_deref(), Some("first"));
        assert_eq!(task.description.as_deref(), Some("described"));
        let mut event = base.clone();
        event["description"] = "described".into();
        assert_eq!(named(event).name, "described");
        assert_eq!(named(base).name, "workflow");
    }

    #[test]
    fn merges_agent_deltas_by_slot_orders_them_by_index_and_keeps_what_a_delta_leaves_out() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        // A pure placeholder (no id, no label) is skipped.
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1", "workflow_progress": [{ "index": 5 }, { "index": 1, "agentId": "agent-b-long-id", "label": "Beta", "state": "running", "tokens": 10, "toolCalls": 1, "durationMs": 100 }] }),
        );
        assert_eq!(last(&pushed).agents.len(), 1);
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_updated", "tool_use_id": "toolu_1", "workflow_progress": [
                { "index": 0, "agentId": "agent-a", "state": "queued" },
                { "index": 1, "agentId": "agent-b-long-id", "tokens": 50, "state": "done" },
            ] }),
        );
        let agents = last(&pushed).agents;
        assert_eq!(
            agents
                .iter()
                .map(|a| a.agent_id.as_str())
                .collect::<Vec<_>>(),
            ["agent-a", "agent-b-long-id"]
        );
        assert_eq!(agents[0].label, "agent-a"); // no label yet: the id's first 8 characters
        assert_eq!(agents[0].status, AgentStatus::Running);
        let beta = &agents[1];
        assert_eq!(beta.label, "Beta"); // kept from the earlier delta
        assert_eq!(beta.status, AgentStatus::Done);
        assert_eq!(
            (&beta.tokens, &beta.tools, &beta.duration_ms),
            (&Number::from(50), &Number::from(1), &Number::from(100))
        );
        // A retry changes the agent id of the slot; the slot keeps its place.
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1", "workflow_progress": [{ "index": 1, "agentId": "agent-b-retry", "state": "running" }] }),
        );
        let agents = last(&pushed).agents;
        assert_eq!(agents[1].agent_id, "agent-b-retry");
        assert_eq!(agents[1].label, "Beta");
        assert_eq!(agents[1].tokens, Number::from(50));
    }

    #[test]
    fn the_numbers_of_the_cli_reach_the_ui_with_their_fractions() {
        // Node kept whatever `typeof v === 'number'` accepted; a half token or a fractional index
        // was never rounded on the way to the UI.
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1",
                "workflow_progress": [
                    { "index": 1.5, "agentId": "second", "label": "B", "tokens": 10.5, "toolCalls": 2.25, "durationMs": 100.75 },
                    { "index": 0.5, "agentId": "first", "label": "A", "tokens": 3.0 },
                ],
                "usage": { "total_tokens": 99.5, "tool_uses": 0.5 } }),
        );
        let task = last(&pushed);
        assert_eq!(
            task.agents
                .iter()
                .map(|a| a.agent_id.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"],
            "ordered by the fractional index, not by a truncated one"
        );
        assert_eq!(task.agents[0].tokens, Number::from(3));
        assert_eq!(task.agents[1].tokens.as_f64(), Some(10.5));
        assert_eq!(task.agents[1].tools.as_f64(), Some(2.25));
        assert_eq!(task.agents[1].duration_ms.as_f64(), Some(100.75));
        let usage = task.usage.unwrap();
        assert_eq!(usage.subagent_tokens.unwrap().as_f64(), Some(99.5));
        assert_eq!(usage.tool_uses.unwrap().as_f64(), Some(0.5));

        // And on the wire, which is what the UI reads.
        let wire = serde_json::to_value(last(&pushed)).unwrap();
        assert_eq!(wire["agents"][1]["tokens"], json!(10.5));
        assert_eq!(wire["agents"][1]["durationMs"], json!(100.75));
        assert_eq!(wire["usage"]["subagentTokens"], json!(99.5));

        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed",
                "usage": { "total_tokens": 2000.5, "tool_uses": 3.5, "duration_ms": 5000.25 } }),
        );
        let usage = last(&pushed).usage.unwrap();
        assert_eq!(usage.subagent_tokens.unwrap().as_f64(), Some(2000.5));
        assert_eq!(usage.tool_uses.unwrap().as_f64(), Some(3.5));
        assert_eq!(usage.duration_ms.unwrap().as_f64(), Some(5000.25));
    }

    #[test]
    fn live_usage_leaves_the_duration_out_until_the_task_ends() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1",
                "workflow_progress": [{ "index": 0, "agentId": "a", "label": "A" }],
                "usage": { "total_tokens": 1234, "tool_uses": 0, "duration_ms": 999 } }),
        );
        assert_eq!(
            last(&pushed).usage,
            Some(WorkflowUsage {
                agent_count: Some(1.into()),
                subagent_tokens: Some(1234.into()),
                tool_uses: None,
                duration_ms: None,
            })
        );
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": "completed",
                "usage": { "agent_count": 9, "total_tokens": 2000, "tool_uses": 3, "duration_ms": 5000 } }),
        );
        let task = last(&pushed);
        assert_eq!(
            task.usage,
            Some(WorkflowUsage {
                agent_count: Some(1.into()), // the agents we know win over the event's count
                subagent_tokens: Some(2000.into()),
                tool_uses: Some(3.into()),
                duration_ms: Some(5000.into()),
            })
        );
        // The agent whose final delta was missed is settled with the workflow.
        assert_eq!(task.agents[0].status, AgentStatus::Done);
    }

    #[test]
    fn a_stopped_notification_settles_agents_grey_and_an_unknown_status_is_kept_as_it_came() {
        let progress = json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1", "workflow_progress": [{ "index": 0, "agentId": "a", "label": "A" }] });
        let notify = |status: &str| {
            let (tracker, pushed) = make();
            tracker.handle_event("s1", &started());
            tracker.handle_event("s1", &progress);
            tracker.handle_event(
                "s1",
                &json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "toolu_1", "status": status }),
            );
            last(&pushed)
        };
        let stopped = notify("stopped");
        assert_eq!(stopped.status, WorkflowStatus::Stopped);
        assert_eq!(stopped.agents[0].status, AgentStatus::Stopped);
        let killed = notify("killed");
        assert_eq!(killed.status, WorkflowStatus::Other("killed".into()));
        assert_eq!(killed.agents[0].status, AgentStatus::Stopped);
        assert_eq!(serde_json::to_value(&killed).unwrap()["status"], "killed");
        assert!(!killed.status.is_running());
    }

    #[test]
    fn does_not_push_an_update_that_changes_nothing() {
        let (tracker, pushed) = make();
        tracker.handle_event("s1", &started());
        let before = count(&pushed);
        tracker.handle_event(
            "s1",
            &json!({ "type": "system", "subtype": "task_progress", "tool_use_id": "toolu_1" }),
        );
        assert_eq!(count(&pushed), before);
    }

    #[test]
    fn ignores_events_that_are_not_about_tasks() {
        let (tracker, pushed) = make();
        for event in [
            json!({ "type": "assistant", "message": { "content": [] } }),
            json!({ "type": "system", "subtype": "init" }),
            json!({ "type": "system", "subtype": "task_started" }),
            json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "unknown" }),
            json!({ "type": "result" }),
            json!("not an object"),
            json!(null),
        ] {
            tracker.handle_event("s1", &event);
        }
        assert_eq!(count(&pushed), 0);
    }

    #[test]
    fn pushes_the_payload_of_the_node_shape_to_the_session() {
        let (tracker, pushed) = make();
        tracker.handle_event("s7", &started());
        assert_eq!(lock(&pushed)[0].0, "s7");
        let payload = serde_json::to_value(&lock(&pushed)[0].1).unwrap();
        assert_eq!(payload["toolUseId"], "toolu_1");
        assert_eq!(payload["taskId"], "w1");
        assert_eq!(payload["name"], "demo-flow");
        assert_eq!(payload["status"], "running");
        assert_eq!(payload["phases"], json!([]));
        assert_eq!(payload["agents"], json!([]));
        assert!(payload["startedAt"].as_i64().unwrap() > 0);
        // What was `undefined` is absent.
        for key in [
            "taskType",
            "description",
            "transcriptDir",
            "outputFile",
            "endedAt",
            "summary",
            "result",
            "usage",
            "workflowId",
        ] {
            assert!(payload.get(key).is_none(), "{key}");
        }
    }

    #[tokio::test]
    async fn live_tracking_and_reconstruction_agree_on_what_is_running() {
        let (tracker, _) = make();
        let tracker = Arc::new(tracker);
        tracker.handle_event("s1", &started());
        let messages = [
            json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "toolu_1", "name": "Workflow", "input": { "description": "demo" } }] } }),
        ];
        let live = Arc::clone(&tracker);
        let asked = move |id: &str| live.is_running("s1", id);
        let tasks = reconstruct_workflow_tasks(&messages, Some(&asked)).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Running);
        tracker.stop_session("s1");
        let tasks = reconstruct_workflow_tasks(&messages, Some(&asked)).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Stopped);
    }
}
