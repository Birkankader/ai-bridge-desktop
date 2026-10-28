//! Rebuilding finished (and running) workflows from a loaded session transcript.
//!
//! Ports `reconstructWorkflowTasks` and its helpers (`computeAgentStats`, `aggregateAgents`,
//! `applyNotification`, `settleAgents`) of `backend/src/core/features/workflow-tracker.ts`, with
//! the `reconstructWorkflowTasks` and `loadAndSendSession` halves of `workflow-tracker.test.ts`.
//!
//! The live progress stream is not replayed on reload, so the Background tasks panel and the inline
//! cards are rebuilt from the persisted transcript (the Workflow `tool_use`, its immediate
//! `tool_result`, the `<task-notification>` user message) plus the runtime's own files on disk
//! (`journal.jsonl` and one `agent-<id>.jsonl` per agent). Agent labels are best-effort (derived
//! from the results) and tokens are approximate, since the structured live events are gone.

use super::parse::{
    content_blocks, event_text, immediate_result, meta_name, meta_phases, script_path_name, to_int,
    tool_result_text, xml_tag,
};
use super::types::{AgentStatus, WorkflowAgent, WorkflowStatus, WorkflowTask, WorkflowUsage};
use crate::sessions::js::js_trim;
use crate::sessions::read_jsonl::read_jsonl_entries;
use crate::time::millis_from_iso;
use serde_json::{Number, Value};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
struct AgentStats {
    tokens: Number,
    tools: Number,
    duration_ms: Number,
}

impl AgentStats {
    fn zero() -> Self {
        Self {
            tokens: Number::from(0),
            tools: Number::from(0),
            duration_ms: Number::from(0),
        }
    }
}

/// A JavaScript number as JSON prints it: a whole value is an integer (`1.0` and `1` are one number
/// there), anything else stays a fraction.
pub(super) fn number_from_f64(value: f64) -> Number {
    // 2^53: every whole value below it is exact in both an f64 and an i64.
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        return Number::from(value as i64);
    }
    Number::from_f64(value).unwrap_or_else(|| Number::from(0))
}

/// `num(v)`: the number exactly as the CLI sent it (fractions included), or 0 for anything that is
/// not one. (A whole number written `3.0` is the number 3, as JavaScript reads it.)
pub(super) fn num(value: Option<&Value>) -> Number {
    match value {
        Some(Value::Number(number)) if number.is_i64() || number.is_u64() => number.clone(),
        Some(Value::Number(number)) => number
            .as_f64()
            .map_or_else(|| Number::from(0), number_from_f64),
        _ => Number::from(0),
    }
}

/// `x || undefined` for a number: zero is absent.
pub(super) fn nonzero(value: Number) -> Option<Number> {
    (value.as_f64() != Some(0.0)).then_some(value)
}

async fn exists(path: &Path) -> bool {
    tokio::fs::try_exists(path).await.unwrap_or(false)
}

/// A subagent's stats from its transcript. Tokens are the last assistant turn's full context -
/// input + cache-creation + cache-read + output - which matches the live `task_progress` figure
/// (cache-read dominates a subagent's turn via context reuse, so it must be counted, else a reload
/// reads about 30 times low). Tools are the `tool_use` blocks; the duration is the span of the
/// timestamps. Approximate by design.
async fn compute_agent_stats(file: &Path) -> AgentStats {
    if !exists(file).await {
        return AgentStats::zero();
    }
    let Ok(entries) = read_jsonl_entries(file).await else {
        return AgentStats::zero();
    };
    let mut tools = 0_usize;
    let (mut first, mut last) = (None, None);
    let mut last_usage: Option<&Value> = None;
    for entry in &entries {
        if let Some(at) = entry
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(millis_from_iso)
        {
            first.get_or_insert(at);
            last = Some(at);
        }
        let message = entry.get("message");
        if let Some(Value::Array(content)) = message.and_then(|m| m.get("content")) {
            tools += content
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"))
                .count();
        }
        if let Some(usage) = message
            .and_then(|m| m.get("usage"))
            .filter(|usage| usage.is_object() || usage.is_array())
        {
            last_usage = Some(usage);
        }
    }
    // Summed as JavaScript does, in floating point: a fraction in one of the CLI's counts is kept.
    let tokens = last_usage.map_or_else(
        || Number::from(0),
        |usage| {
            number_from_f64(
                [
                    "input_tokens",
                    "cache_creation_input_tokens",
                    "cache_read_input_tokens",
                    "output_tokens",
                ]
                .iter()
                .map(|&key| num(usage.get(key)).as_f64().unwrap_or(0.0))
                .sum::<f64>(),
            )
        },
    );
    let duration_ms = match (first, last) {
        (Some(first), Some(last)) => last - first,
        _ => 0,
    };
    AgentStats {
        tokens,
        tools: Number::from(tools),
        duration_ms: Number::from(duration_ms),
    }
}

/// A display label from an agent's journal result (best-effort).
fn derive_label(result: Option<&Value>, agent_id: &str) -> String {
    if let Some(topic) = result
        .and_then(|result| result.get("topic"))
        .and_then(Value::as_str)
    {
        let topic = js_trim(topic);
        if !topic.is_empty() {
            return topic.to_owned();
        }
    }
    agent_id.chars().take(8).collect()
}

/// Per-agent progress of a workflow, from its journal and the agent transcripts.
async fn aggregate_agents(transcript_dir: &str) -> Vec<WorkflowAgent> {
    let dir = Path::new(transcript_dir);
    if !exists(dir).await {
        return Vec::new();
    }
    let journal_path = dir.join("journal.jsonl");
    if !exists(&journal_path).await {
        return Vec::new();
    }
    let Ok(journal) = read_jsonl_entries(&journal_path).await else {
        return Vec::new();
    };

    let mut order: Vec<String> = Vec::new();
    let mut results: Vec<(String, Value)> = Vec::new();
    for record in &journal {
        let Some(agent_id) = record.get("agentId").and_then(Value::as_str) else {
            continue;
        };
        let kind = record.get("type").and_then(Value::as_str);
        if kind == Some("started") && !order.iter().any(|id| id == agent_id) {
            order.push(agent_id.to_owned());
        }
        if kind == Some("result") {
            let result = record.get("result").cloned().unwrap_or(Value::Null);
            match results.iter_mut().find(|(id, _)| id == agent_id) {
                Some(known) => known.1 = result,
                None => results.push((agent_id.to_owned(), result)),
            }
            if !order.iter().any(|id| id == agent_id) {
                order.push(agent_id.to_owned());
            }
        }
    }

    let mut agents = Vec::with_capacity(order.len());
    for agent_id in order {
        let stats = compute_agent_stats(&dir.join(format!("agent-{agent_id}.jsonl"))).await;
        let result = results
            .iter()
            .find(|(id, _)| *id == agent_id)
            .map(|(_, r)| r);
        agents.push(WorkflowAgent {
            label: derive_label(result, &agent_id),
            status: if result.is_some() {
                AgentStatus::Done
            } else {
                AgentStatus::Running
            },
            tokens: stats.tokens,
            tools: stats.tools,
            duration_ms: stats.duration_ms,
            agent_id,
        });
    }
    agents
}

/// Apply a `<task-notification>` envelope's fields onto a task (no I/O).
fn apply_notification(task: &mut WorkflowTask, text: &str) {
    let usage_block = xml_tag(text, "usage").unwrap_or_default();
    task.status = xml_tag(text, "status").map_or(WorkflowStatus::Completed, |status| {
        WorkflowStatus::from_text(&status)
    });
    task.summary = xml_tag(text, "summary");
    task.result = xml_tag(text, "result");
    task.output_file = xml_tag(text, "output-file");
    if task.task_id.is_none() {
        task.task_id = xml_tag(text, "task-id");
    }
    // `parseInt` of the tag's text: a whole number by construction.
    let usage = |tag: &str| to_int(xml_tag(&usage_block, tag).as_deref()).map(Number::from);
    task.usage = Some(WorkflowUsage {
        agent_count: usage("agent_count"),
        subagent_tokens: usage("subagent_tokens"),
        tool_uses: usage("tool_uses"),
        duration_ms: usage("duration_ms"),
    });
}

/// Settle still-running agents to match a terminal workflow status: a `completed` workflow
/// finished them (`done`, green); a `stopped`/`failed` one cut them off (`stopped`, grey). Never
/// paint an interrupted agent as a success. No-op while the workflow is still running.
pub(super) fn settle_agents(agents: &mut [WorkflowAgent], status: &WorkflowStatus) {
    if status.is_running() {
        return;
    }
    let settled = if *status == WorkflowStatus::Completed {
        AgentStatus::Done
    } else {
        AgentStatus::Stopped
    };
    for agent in agents {
        if agent.status == AgentStatus::Running {
            agent.status = settled;
        }
    }
}

fn event_timestamp(event: &Value) -> i64 {
    event
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(millis_from_iso)
        .unwrap_or(0)
}

/// The first of these that is not empty (`a || b || c`).
fn first_non_empty(candidates: [Option<&str>; 3], fallback: &str) -> String {
    candidates
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Reconstruct finished and running workflows from a loaded session transcript, so the Background
/// tasks panel and the inline cards populate on reload. Scans for the Workflow `tool_use`, its
/// immediate `tool_result` (transcript dir) and the `<task-notification>`, then aggregates agent
/// stats from the runtime files on disk.
///
/// `is_live(tool_use_id)` reports whether the workflow is still actually running in this process
/// (its live tracker entry exists and is `running`). A workflow with no terminal
/// `<task-notification>` is otherwise indistinguishable from one that was interrupted - without
/// this check reconstruction would resurrect a stopped workflow as `running` on every reload. When
/// not live, such a workflow settles to `stopped`; the live stream still drives genuinely running
/// ones.
pub async fn reconstruct_workflow_tasks(
    messages: &[Value],
    is_live: Option<&(dyn Fn(&str) -> bool + Send + Sync)>,
) -> Vec<WorkflowTask> {
    let mut tasks: Vec<WorkflowTask> = Vec::new();

    for message in messages {
        if text_of(message, "type") != Some("assistant") {
            continue;
        }
        for block in content_blocks(message) {
            if text_of(block, "type") != Some("tool_use")
                || text_of(block, "name") != Some("Workflow")
            {
                continue;
            }
            let Some(tool_use_id) = text_of(block, "id") else {
                continue;
            };
            if tasks.iter().any(|task| task.tool_use_id == tool_use_id) {
                continue;
            }
            let input = block.get("input").unwrap_or(&Value::Null);
            let (script, script_path, description) = (
                text_of(input, "script"),
                text_of(input, "scriptPath"),
                text_of(input, "description"),
            );
            let name_from_meta = meta_name(script);
            let name_from_path = script_path_name(script_path);
            let mut task = WorkflowTask::new(tool_use_id, event_timestamp(message));
            task.name = first_non_empty(
                [
                    name_from_meta.as_deref(),
                    name_from_path.as_deref(),
                    description,
                ],
                "workflow",
            );
            task.description = description.map(str::to_owned);
            // A default only - overwritten by the notification when a terminal
            // <task-notification> exists. A workflow with no notification that is not live was
            // interrupted, so it must not come back as `running`.
            task.status = if is_live.is_some_and(|live| live(tool_use_id)) {
                WorkflowStatus::Running
            } else {
                WorkflowStatus::Stopped
            };
            task.phases = meta_phases(script);
            tasks.push(task);
        }
    }

    if tasks.is_empty() {
        return tasks;
    }

    for message in messages {
        if text_of(message, "type") != Some("user") {
            continue;
        }
        for block in content_blocks(message) {
            if text_of(block, "type") != Some("tool_result") {
                continue;
            }
            let Some(tool_use_id) = text_of(block, "tool_use_id") else {
                continue;
            };
            let Some(task) = tasks.iter_mut().find(|t| t.tool_use_id == tool_use_id) else {
                continue;
            };
            if task
                .transcript_dir
                .as_deref()
                .is_some_and(|dir| !dir.is_empty())
            {
                continue;
            }
            let (task_id, transcript_dir) = immediate_result(&tool_result_text(block, message));
            if let Some(dir) = transcript_dir.filter(|dir| !dir.is_empty()) {
                task.task_id = task_id.or_else(|| task.task_id.take());
                task.workflow_id = dir.rsplit(['/', '\\']).next().map(str::to_owned);
                task.transcript_dir = Some(dir);
            }
        }
        let text = event_text(message);
        if text.contains("<task-notification>") {
            let task = xml_tag(&text, "tool-use-id")
                .filter(|id| !id.is_empty())
                .and_then(|id| tasks.iter_mut().find(|t| t.tool_use_id == id));
            if let Some(task) = task {
                apply_notification(task, &text);
            }
        }
    }

    for task in &mut tasks {
        if let Some(dir) = task.transcript_dir.clone().filter(|dir| !dir.is_empty()) {
            task.agents = aggregate_agents(&dir).await;
        }
        // A terminal workflow has no running agents: settle any the journal left open (no
        // `result` recorded), so a finished card does not show pulsing "running" dots after a
        // reload. Interrupted agents go grey, not green.
        let status = task.status.clone();
        settle_agents(&mut task.agents, &status);
    }

    tasks
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    struct Runtime {
        dir: tempfile::TempDir,
        transcript_dir: PathBuf,
    }

    /// The runtime files of a workflow: a1 finished (with a topic), a2 still running.
    fn runtime() -> Runtime {
        let dir = tempfile::tempdir().unwrap();
        let transcript_dir = dir
            .path()
            .join("subagents")
            .join("workflows")
            .join("wf_abc123-def");
        std::fs::create_dir_all(&transcript_dir).unwrap();

        let journal = [
            json!({ "type": "started", "key": "k1", "agentId": "a1" }),
            json!({ "type": "started", "key": "k2", "agentId": "a2" }),
            json!({ "type": "result", "key": "k1", "agentId": "a1", "result": { "topic": "океан", "fact": "…" } }),
        ]
        .map(|line| line.to_string())
        .join("\n");
        std::fs::write(transcript_dir.join("journal.jsonl"), journal).unwrap();

        // One assistant turn with usage and a tool_use, spanning 7 s. cache_read dominates real
        // subagent turns (context reuse), so it must be counted.
        let a1 = [
            json!({ "type": "user", "timestamp": "2026-01-01T00:00:00.000Z", "message": { "role": "user", "content": "go" } }),
            json!({
                "type": "assistant",
                "timestamp": "2026-01-01T00:00:07.000Z",
                "message": {
                    "role": "assistant",
                    "content": [{ "type": "tool_use", "id": "t", "name": "Bash", "input": {} }],
                    "usage": { "input_tokens": 15781, "cache_creation_input_tokens": 18515, "cache_read_input_tokens": 50000, "output_tokens": 244 },
                },
            }),
        ]
        .map(|line| line.to_string())
        .join("\n");
        std::fs::write(transcript_dir.join("agent-a1.jsonl"), a1).unwrap();

        // Running, no usage yet.
        std::fs::write(
            transcript_dir.join("agent-a2.jsonl"),
            json!({ "type": "user", "timestamp": "2026-01-01T00:00:01.000Z", "message": { "role": "user", "content": "go" } })
                .to_string(),
        )
        .unwrap();
        Runtime {
            dir,
            transcript_dir,
        }
    }

    fn launched(rt: &Runtime) -> String {
        format!(
            "Workflow launched in background. Task ID: w1\nSummary: demo\nTranscript dir: {}\nScript file: {}/script.js",
            rt.transcript_dir.display(),
            rt.transcript_dir.display()
        )
    }

    fn messages(rt: &Runtime) -> Vec<Value> {
        let notification = [
            "<task-notification>".to_owned(),
            "<task-id>w1</task-id>".to_owned(),
            "<tool-use-id>toolu_1</tool-use-id>".to_owned(),
            format!("<output-file>{}/tasks/w1.output</output-file>", rt.dir.path().display()),
            "<status>completed</status>".to_owned(),
            "<summary>Dynamic workflow \"demo\" completed</summary>".to_owned(),
            "<result>{\"ok\":true}</result>".to_owned(),
            "<usage><agent_count>2</agent_count><subagent_tokens>68760</subagent_tokens><tool_uses>1</tool_uses><duration_ms>7000</duration_ms></usage>".to_owned(),
            "</task-notification>".to_owned(),
        ]
        .join("\n");
        vec![
            json!({
                "type": "assistant",
                "timestamp": "2026-01-01T00:00:00.000Z",
                "message": { "role": "assistant", "content": [{
                    "type": "tool_use", "id": "toolu_1", "name": "Workflow",
                    "input": { "description": "demo", "script": "export const meta = { name: 'demo-flow', phases: [{ title: 'Phase 1' }] }" },
                }] },
            }),
            json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "toolu_1", "content": launched(rt) }] } }),
            json!({ "type": "user", "message": { "role": "user", "content": notification } }),
        ]
    }

    fn messages_without_notification(rt: &Runtime) -> Vec<Value> {
        vec![
            json!({ "type": "assistant", "message": { "role": "assistant", "content": [{ "type": "tool_use", "id": "toolu_x", "name": "Workflow", "input": { "description": "demo" } }] } }),
            json!({ "type": "user", "message": { "role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "toolu_x",
                "content": format!("Workflow launched in background. Task ID: w1\nTranscript dir: {}", rt.transcript_dir.display()),
            }] } }),
        ]
    }

    #[tokio::test]
    async fn rebuilds_a_finished_workflow_with_agents_phases_status_and_usage() {
        let rt = runtime();
        let tasks = reconstruct_workflow_tasks(&messages(&rt), None).await;
        assert_eq!(tasks.len(), 1);
        let t = &tasks[0];

        assert_eq!(t.tool_use_id, "toolu_1");
        assert_eq!(t.name, "demo-flow");
        assert_eq!(t.task_id.as_deref(), Some("w1"));
        assert_eq!(t.workflow_id.as_deref(), Some("wf_abc123-def"));
        assert_eq!(
            t.transcript_dir.as_deref(),
            Some(rt.transcript_dir.to_str().unwrap())
        );
        assert_eq!(t.status, WorkflowStatus::Completed);
        assert!(t.summary.as_deref().unwrap().contains("completed"));
        assert_eq!(t.result.as_deref(), Some("{\"ok\":true}"));
        assert_eq!(t.phases.len(), 1);
        assert_eq!(t.phases[0].title, "Phase 1");
        assert_eq!(t.phases[0].detail, None);
        assert_eq!(t.started_at, 1_767_225_600_000);
        assert_eq!(
            t.usage,
            Some(WorkflowUsage {
                agent_count: Some(2.into()),
                subagent_tokens: Some(68_760.into()),
                tool_uses: Some(1.into()),
                duration_ms: Some(7000.into()),
            })
        );

        // Agents aggregated from the transcript files.
        assert_eq!(t.agents.len(), 2);
        let a1 = t.agents.iter().find(|a| a.agent_id == "a1").unwrap();
        assert_eq!(a1.status, AgentStatus::Done);
        assert_eq!(a1.label, "океан"); // from the journal result's topic
        assert_eq!(a1.tokens, Number::from(15_781 + 18_515 + 50_000 + 244)); // input + cache_creation + cache_read + output
        assert_eq!(a1.tools, Number::from(1));
        assert_eq!(a1.duration_ms, Number::from(7000));

        // a2 has no journal result, but the workflow is completed (terminal), so it is settled to
        // done - a finished card must not show pulsing running dots.
        let a2 = t.agents.iter().find(|a| a.agent_id == "a2").unwrap();
        assert_eq!(a2.status, AgentStatus::Done);
        assert_eq!(a2.label, "a2");
    }

    #[tokio::test]
    async fn returns_nothing_when_there_is_no_workflow_tool_use() {
        let tasks = reconstruct_workflow_tasks(
            &[json!({ "type": "assistant", "message": { "role": "assistant", "content": [{ "type": "text", "text": "hi" }] } })],
            None,
        )
        .await;
        assert!(tasks.is_empty());
        assert!(reconstruct_workflow_tasks(&[], None).await.is_empty());
    }

    #[tokio::test]
    async fn settles_a_notification_less_workflow_to_stopped_when_it_is_not_live() {
        let rt = runtime();
        let tasks =
            reconstruct_workflow_tasks(&messages_without_notification(&rt), Some(&|_| false)).await;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].status, WorkflowStatus::Stopped);
        // No agent stays running, but an interrupted one (a2, no journal result) goes grey
        // `stopped` - never green `done`. a1 finished, so it stays done.
        assert!(tasks[0]
            .agents
            .iter()
            .all(|a| a.status != AgentStatus::Running));
        assert_eq!(
            tasks[0]
                .agents
                .iter()
                .find(|a| a.agent_id == "a1")
                .unwrap()
                .status,
            AgentStatus::Done
        );
        assert_eq!(
            tasks[0]
                .agents
                .iter()
                .find(|a| a.agent_id == "a2")
                .unwrap()
                .status,
            AgentStatus::Stopped
        );
    }

    #[tokio::test]
    async fn keeps_a_live_workflows_unfinished_agents_running() {
        let rt = runtime();
        let tasks =
            reconstruct_workflow_tasks(&messages_without_notification(&rt), Some(&|_| true)).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Running);
        assert!(tasks[0]
            .agents
            .iter()
            .any(|a| a.status == AgentStatus::Running));
    }

    #[tokio::test]
    async fn keeps_a_notification_less_workflow_running_when_it_is_still_live() {
        let rt = runtime();
        let tasks = reconstruct_workflow_tasks(
            &messages_without_notification(&rt),
            Some(&|id| id == "toolu_x"),
        )
        .await;
        assert_eq!(tasks[0].status, WorkflowStatus::Running);
    }

    #[tokio::test]
    async fn defaults_a_notification_less_workflow_to_stopped_when_no_live_check_is_given() {
        let rt = runtime();
        let tasks = reconstruct_workflow_tasks(&messages_without_notification(&rt), None).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Stopped);
    }

    #[tokio::test]
    async fn names_a_workflow_from_its_script_path_or_description_or_a_placeholder() {
        let named = |input: Value| {
            vec![
                json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "t", "name": "Workflow", "input": input }] } }),
            ]
        };
        let by_path = reconstruct_workflow_tasks(
            &named(json!({ "scriptPath": "/w/audit.mjs", "description": "d" })),
            None,
        )
        .await;
        assert_eq!(by_path[0].name, "audit");
        let by_description =
            reconstruct_workflow_tasks(&named(json!({ "description": "Audit the repo" })), None)
                .await;
        assert_eq!(by_description[0].name, "Audit the repo");
        assert_eq!(
            by_description[0].description.as_deref(),
            Some("Audit the repo")
        );
        let bare = reconstruct_workflow_tasks(&named(json!({})), None).await;
        assert_eq!(bare[0].name, "workflow");
        assert_eq!(bare[0].started_at, 0);
        // An empty name falls through, as `||` does.
        let empty = reconstruct_workflow_tasks(
            &named(json!({ "scriptPath": "/w/.js", "description": "d" })),
            None,
        )
        .await;
        assert_eq!(empty[0].name, "d");
    }

    #[tokio::test]
    async fn the_first_launch_result_wins_and_a_missing_runtime_directory_means_no_agents() {
        let rt = runtime();
        let mut all = messages_without_notification(&rt);
        all.push(json!({ "type": "user", "message": { "content": [{
            "type": "tool_result", "tool_use_id": "toolu_x",
            "content": "Workflow launched in background. Task ID: w2\nTranscript dir: /elsewhere/wf_2",
        }] } }));
        let tasks = reconstruct_workflow_tasks(&all, None).await;
        assert_eq!(tasks[0].task_id.as_deref(), Some("w1"));
        assert_eq!(tasks[0].workflow_id.as_deref(), Some("wf_abc123-def"));

        let gone = vec![
            all[0].clone(),
            json!({ "type": "user", "message": { "content": [{
                "type": "tool_result", "tool_use_id": "toolu_x",
                "content": "Transcript dir: /does/not/exist/wf_9",
            }] } }),
        ];
        let tasks = reconstruct_workflow_tasks(&gone, None).await;
        assert_eq!(tasks[0].workflow_id.as_deref(), Some("wf_9"));
        assert!(tasks[0].agents.is_empty());
    }

    #[tokio::test]
    async fn a_notification_for_an_unknown_tool_use_is_ignored_and_a_missing_status_means_completed(
    ) {
        let rt = runtime();
        let mut all = messages_without_notification(&rt);
        all.push(json!({ "type": "user", "message": { "content": "<task-notification><tool-use-id>other</tool-use-id><status>failed</status></task-notification>" } }));
        let tasks = reconstruct_workflow_tasks(&all, None).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Stopped);

        all.push(json!({ "type": "user", "message": { "content": "<task-notification><tool-use-id>toolu_x</tool-use-id><summary>s</summary></task-notification>" } }));
        let tasks = reconstruct_workflow_tasks(&all, None).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Completed);
        assert_eq!(tasks[0].usage, Some(WorkflowUsage::default()));
        assert_eq!(tasks[0].result, None);
    }

    #[tokio::test]
    async fn a_failed_workflow_leaves_its_unfinished_agents_stopped() {
        let rt = runtime();
        let mut all = messages_without_notification(&rt);
        all.push(json!({ "type": "user", "message": { "content": "<task-notification><tool-use-id>toolu_x</tool-use-id><status>failed</status></task-notification>" } }));
        let tasks = reconstruct_workflow_tasks(&all, None).await;
        assert_eq!(tasks[0].status, WorkflowStatus::Failed);
        assert_eq!(
            tasks[0]
                .agents
                .iter()
                .find(|a| a.agent_id == "a2")
                .unwrap()
                .status,
            AgentStatus::Stopped
        );
    }

    #[tokio::test]
    async fn an_agent_without_a_transcript_has_zero_stats() {
        let rt = runtime();
        std::fs::remove_file(rt.transcript_dir.join("agent-a2.jsonl")).unwrap();
        let tasks =
            reconstruct_workflow_tasks(&messages_without_notification(&rt), Some(&|_| true)).await;
        let a2 = tasks[0].agents.iter().find(|a| a.agent_id == "a2").unwrap();
        assert_eq!(
            (&a2.tokens, &a2.tools, &a2.duration_ms),
            (&Number::from(0), &Number::from(0), &Number::from(0))
        );
    }

    #[test]
    fn a_number_keeps_the_fraction_the_cli_sent() {
        // `typeof v === 'number'` - a half token is a number, and `Math.trunc` is not Node's.
        assert_eq!(num(Some(&json!(2.5))).as_f64(), Some(2.5));
        assert_eq!(num(Some(&json!(-0.25))).as_f64(), Some(-0.25));
        assert_eq!(num(Some(&json!(1234))), Number::from(1234));
        // A whole value is the same number however it is written, and prints without a point.
        assert_eq!(num(Some(&json!(3.0))), Number::from(3));
        assert_eq!(num(Some(&json!(3.0))).to_string(), "3");
        // Anything that is not a number is 0.
        for other in [json!("7"), json!(null), json!(true), json!([1])] {
            assert_eq!(num(Some(&other)), Number::from(0), "{other}");
        }
        assert_eq!(num(None), Number::from(0));
        assert_eq!(nonzero(Number::from(0)), None);
        assert_eq!(nonzero(num(Some(&json!(0.0)))), None);
        assert_eq!(
            nonzero(num(Some(&json!(0.5)))),
            Some(num(Some(&json!(0.5))))
        );
    }

    #[tokio::test]
    async fn an_agents_token_total_is_summed_without_dropping_a_fraction() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agent-x.jsonl");
        let line = json!({
            "type": "assistant", "timestamp": "2026-01-01T00:00:00.000Z",
            "message": { "content": [], "usage": {
                "input_tokens": 10.5, "cache_creation_input_tokens": 0.25,
                "cache_read_input_tokens": 100, "output_tokens": 1,
            } },
        });
        std::fs::write(&file, line.to_string()).unwrap();
        let stats = compute_agent_stats(&file).await;
        assert_eq!(stats.tokens.as_f64(), Some(111.75));
        assert_eq!(stats.tools, Number::from(0));
    }
}
