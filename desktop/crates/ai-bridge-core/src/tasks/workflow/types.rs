//! The payload of `WORKFLOW_PROGRESS`: one background task (a dynamic workflow, a background Bash
//! command, or a backgrounded Agent call).
//!
//! Ports `backend/src/shared/workflow.ts`. Field names are the UI's; a field that was `undefined`
//! in TypeScript is absent from the JSON.

use serde::de::{self, Deserializer};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use serde_json::Number;

/// `WorkflowStatus`. The type says four values, but the status of a finished task is whatever
/// text the CLI put in its notification, so any other text is kept as it came ([`Self::Other`]) and
/// counts as finished-but-not-completed, as it did in Node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowStatus {
    Running,
    Completed,
    Failed,
    Stopped,
    Other(String),
}

impl WorkflowStatus {
    pub fn from_text(text: &str) -> Self {
        match text {
            "running" => Self::Running,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "stopped" => Self::Stopped,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Other(text) => text,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

impl Serialize for WorkflowStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WorkflowStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer).map_err(de::Error::custom)?;
        Ok(Self::from_text(&text))
    }
}

/// `WorkflowAgent.status`: `done` finished successfully; `stopped` was cut off when the workflow
/// was interrupted (an unfinished agent is never settled to `done`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentStatus {
    Running,
    Done,
    Stopped,
}

/// `BackgroundTaskType`: the CLI's `task_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundTaskType {
    /// A dynamic Workflow-tool run: has agents, phases and a transcript dir.
    LocalWorkflow,
    /// A plain background Bash command: only an output log, no agents.
    LocalBash,
    /// A single backgrounded Agent/Task call: its output file is its own JSONL transcript.
    LocalAgent,
}

impl BackgroundTaskType {
    pub fn from_text(text: &str) -> Option<Self> {
        match text {
            "local_workflow" => Some(Self::LocalWorkflow),
            "local_bash" => Some(Self::LocalBash),
            "local_agent" => Some(Self::LocalAgent),
            _ => None,
        }
    }
}

/// A declared phase from the workflow script's `meta.phases`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowPhase {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One subagent of a workflow. Stats are computed from the agent transcript files (or taken from
/// the live progress events); `label` is best-effort on reload, as the runtime does not persist
/// the script-supplied label.
///
/// The stats are JSON [`Number`]s, not integers: they are the CLI's own numbers (`typeof v ===
/// 'number'` in Node), and a fraction the CLI sends must reach the UI as it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowAgent {
    pub agent_id: String,
    pub label: String,
    pub status: AgentStatus,
    pub tokens: Number,
    pub tools: Number,
    pub duration_ms: Number,
}

/// Aggregate usage, populated from the final `<task-notification>` `<usage>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowUsage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_count: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_tokens: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_uses: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<Number>,
}

/// Live and final state of a single background task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTask {
    /// The Workflow tool_use id: the stable key correlating card, panel and events.
    pub tool_use_id: String,
    /// The background task id (for example `w94mspihl`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// The CLI's `task_type`; absent for tasks reconstructed from a transcript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_type: Option<BackgroundTaskType>,
    /// The workflow run id (for example `wf_ce882bfa-ddf`), the transcript dir's basename.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Absolute path of `.../subagents/workflows/wf_<id>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_dir: Option<String>,
    /// Absolute path of the task output file (from the notification).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
    pub status: WorkflowStatus,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    pub phases: Vec<WorkflowPhase>,
    pub agents: Vec<WorkflowAgent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The workflow's return value (the raw `<result>` text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<WorkflowUsage>,
}

impl WorkflowTask {
    /// A task as the live tracker creates it before any event says more.
    pub fn new(tool_use_id: &str, started_at: i64) -> Self {
        Self {
            tool_use_id: tool_use_id.to_owned(),
            task_id: None,
            task_type: None,
            workflow_id: None,
            name: "workflow".into(),
            description: None,
            transcript_dir: None,
            output_file: None,
            status: WorkflowStatus::Running,
            started_at,
            ended_at: None,
            phases: Vec::new(),
            agents: Vec::new(),
            summary: None,
            result: None,
            usage: None,
        }
    }
}
