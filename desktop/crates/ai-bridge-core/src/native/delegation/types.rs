//! Public task contracts mirror shared/native-delegation.ts; provider originals remain JSON.
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NativeTaskStatus {
    Queued,
    Starting,
    Running,
    WaitingPermission,
    WaitingWorkspace,
    Stopping,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
    BudgetExhausted,
    Uncertain,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskUsage {
    pub requests: u64,
    pub known_prompt_tokens: u64,
    pub known_completion_tokens: u64,
    pub unknown_prompt_requests: u64,
    pub unknown_completion_requests: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskLimits {
    pub max_requests: u64,
    pub max_tool_calls: u64,
    pub max_context_json_bytes: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskConsumed {
    pub requests: u64,
    pub tool_calls: u64,
    pub context_json_bytes: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskPermission {
    pub request_id: String,
    pub tool_call_id: String,
    pub name: String,
    pub arguments: serde_json::Map<String, Value>,
    pub preview: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskResult {
    pub receipt_id: String,
    pub text: String,
    pub truncated: bool,
    pub total_bytes: u64,
    pub next_offset: Option<u64>,
    pub output_path: Option<String>,
    pub sha256: String,
    pub source_head_seq: u64,
    pub source_journal_sha256: String,
    pub inspection_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Value>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTask {
    pub task_id: String,
    pub root_session_id: String,
    pub root_run_id: String,
    pub child_session_id: String,
    pub child_run_id: String,
    pub parent_session_id: String,
    pub launch_tool_call_id: String,
    pub depth: u8,
    pub title: String,
    pub status: NativeTaskStatus,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    /// Absent unless the parent asked for a time limit.
    pub deadline_at: Option<String>,
    /// The earlier task whose saved changes this one started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continued_from: Option<String>,
    pub limits: NativeTaskLimits,
    pub consumed: NativeTaskConsumed,
    pub usage: NativeTaskUsage,
    pub read_only: bool,
    pub error: Option<String>,
    pub pending_permission: Option<NativeTaskPermission>,
    pub result: Option<NativeTaskResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<Value>,
    /// The agent file the task runs as; absent on a plain task and in older records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The model the agent file names, when the task runs on it instead of the chat's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Why the task runs on the chat's model although its agent file names another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_notice: Option<String>,
    /// The child's last note of what it does and why (`report_progress`); absent until it wrote one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Value>,
    /// How many messages the user wrote to this task while it ran (`steer_message`); absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_messages: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupLimits {
    pub max_children: u64,
    pub max_concurrent_children: u64,
    pub max_child_requests: u64,
    pub max_child_tool_calls: u64,
    pub max_child_context_json_bytes: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupConsumed {
    pub children: u64,
    pub child_requests: u64,
    pub child_tool_calls: u64,
    pub child_context_json_bytes: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTaskGroup {
    pub schema_version: u8,
    pub root_session_id: String,
    pub root_run_id: String,
    pub revision: u64,
    pub status: String,
    pub tasks: Vec<NativeTask>,
    /// Set only by histories from when a group had a time limit.
    pub deadline_at: Option<String>,
    pub limits: GroupLimits,
    pub consumed: GroupConsumed,
    pub parent_usage: NativeTaskUsage,
    pub child_usage: NativeTaskUsage,
    #[serde(default)]
    pub total_usage: Option<NativeTaskUsage>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DelegationMetadata {
    pub schema_version: u8,
    pub task_id: String,
    pub root_session_id: String,
    pub root_run_id: String,
    pub parent_session_id: String,
    pub parent_run_id: String,
    pub launch_tool_call_id: String,
    pub depth: u8,
    pub canonical_roots: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<WorktreeOwnership>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorktreeOwnership {
    pub schema_version: u8,
    pub worktree_id: String,
    pub source_cwd: String,
    pub intended_path: String,
}
