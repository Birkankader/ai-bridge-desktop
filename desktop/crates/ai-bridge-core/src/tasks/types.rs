//! The payload types of the task queue and the resource panel.
//!
//! Ports `backend/src/shared/runtime-resources.ts`. These are the shapes `TASK_QUEUE_CHANGED`,
//! `GET_RUNTIME_TASKS` and `GET_RUNTIME_RESOURCES` carry, with the same field names and the same
//! rule `JSON.stringify` applied: a field that was `undefined` is absent from the JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `RuntimeTaskState`. A finished task (`completed`, `cancelled`, `failed`) is announced once and
/// then leaves the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeTaskState {
    Queued,
    Starting,
    Running,
    Waiting,
    Resuming,
    Stopping,
    Completed,
    Cancelled,
    Failed,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// `RuntimeTask`: one turn waiting for, or holding, a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeTask {
    pub id: String,
    pub session_id: String,
    pub working_dir: String,
    pub state: RuntimeTaskState,
    /// `Date.now()` when the task was admitted.
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// Written to the CLI, awaiting its consumption acknowledgement. Only ever set, never
    /// cleared: a steered message ends its life right after.
    #[serde(default, skip_serializing_if = "is_false")]
    pub steering: bool,
    /// The task a merged message went into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_held: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<NativeTaskRelationship>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskRelationship {
    pub runtime_id: String,
    pub root_session_id: String,
    pub root_run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_permission_count: Option<u32>,
}

/// `RuntimeTaskSnapshot`: the whole queue, plus the one task whose change caused the push.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeTaskSnapshot {
    pub limit: u32,
    pub tasks: Vec<RuntimeTask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_task: Option<RuntimeTask>,
}

/// `QueuedPrompt`: what a user send is, kept by the backend until the turn is admitted and shared
/// only with that session's views.
///
/// `attachments` stay JSON exactly as the window sent them (image, file or folder entries): they
/// are only ever concatenated here, and the driver is the one that reads them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedPrompt {
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// `QueuedMessage`: a queued prompt as `GET_RUNTIME_TASKS { sessionId }` returns it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedMessage {
    #[serde(flatten)]
    pub prompt: QueuedPrompt,
    pub session_id: String,
    pub user_message_id: String,
}

/// `RuntimeProcessUsage`: what one process (or process tree) costs. A figure that could not be
/// measured is `null`, never zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProcessUsage {
    pub pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    pub cpu_percent: Option<f64>,
    pub rss_bytes: Option<u64>,
    pub process_count: usize,
}

/// `RuntimeResources`: the answer of `GET_RUNTIME_RESOURCES` (the queue snapshot plus the
/// measurements).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeResources {
    pub limit: u32,
    pub tasks: Vec<RuntimeTask>,
    pub sampled_at: i64,
    pub connected_views: usize,
    pub backend: RuntimeProcessUsage,
    pub cli: Vec<RuntimeProcessUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measurement_error: Option<String>,
}
