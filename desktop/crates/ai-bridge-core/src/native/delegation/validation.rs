use super::{terminal, types::*, *};
/// A root run has no limit on its requests, so this is only the largest number the journal can carry.
const MAX_PARENT_REQUESTS: u64 = MAX_SAFE_USAGE;
fn invalid() -> String {
    "Native delegation ownership/receipt metadata is invalid; history was preserved".into()
}
fn valid_usage(value: &NativeTaskUsage, requests: u64) -> bool {
    value.requests <= requests
        && value.known_prompt_tokens <= MAX_SAFE_USAGE
        && value.known_completion_tokens <= MAX_SAFE_USAGE
        && value.unknown_prompt_requests <= value.requests
        && value.unknown_completion_requests <= value.requests
}
fn task(value: &Value, root: &str, run: &str) -> Result<NativeTask, String> {
    let t: NativeTask = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
    if t.root_session_id != root
        || t.root_run_id != run
        || t.parent_session_id != root
        || t.depth != 1
        || t.task_id.is_empty()
        || !store::valid_id(&t.child_session_id)
        || t.child_run_id.is_empty()
        || t.title.chars().count() > 120
        || t.limits.max_requests > MAX_CHILD_REQUESTS
        || t.limits.max_tool_calls > MAX_CHILD_TOOL_CALLS
        || t.consumed.requests > t.limits.max_requests
        || t.consumed.tool_calls > t.limits.max_tool_calls
        || !valid_usage(&t.usage, MAX_CHILD_REQUESTS)
        || t.limits.max_context_json_bytes != CHILD_CONTEXT as u64
    {
        return Err(invalid());
    }
    if let Some(result) = &t.result {
        if result.receipt_id.is_empty()
            || result.text.len() > 16 * 1024
            || result.sha256.len() != 64
            || result.source_journal_sha256.len() != 64
            || result.text.len() as u64 > result.total_bytes
        {
            return Err(invalid());
        }
        if let Some(changes) = &result.changes {
            if changes["schemaVersion"] != 1
                || changes["appliedToSource"] != false
                || !matches!(
                    changes["state"].as_str(),
                    Some("ready" | "incomplete" | "unavailable")
                )
            {
                return Err(invalid());
            }
        }
    }
    if let Some(workspace) = &t.workspace {
        if workspace["kind"] != "worktree"
            || workspace["schemaVersion"] != 1
            || workspace["worktreeId"] != t.task_id
            || !matches!(
                workspace["state"].as_str(),
                Some("preparing" | "ready" | "failed" | "interrupted")
            )
        {
            return Err(invalid());
        }
    }
    Ok(t)
}
pub fn validate(records: &[Value]) -> Result<(), String> {
    let mut check = Check::default();
    records.iter().try_for_each(|r| check.feed(r))
}
/// What [`validate`] has read of a journal so far, so that its records can be checked as they come
/// rather than all of them again each time.
#[derive(Default)]
pub struct Check {
    accepted: HashMap<(String, String), Value>,
    terminal_ids: HashSet<(String, String)>,
    delivery_ids: HashSet<String>,
    receipt_ids: HashSet<String>,
    counts: HashMap<String, usize>,
}
impl Check {
    pub fn feed(&mut self, r: &Value) -> Result<(), String> {
        let e = &r["event"];
        let root = r["sessionId"].as_str().ok_or_else(invalid)?;
        let run = r["runId"].as_str().ok_or_else(invalid)?;
        match e["type"].as_str() {
            Some("delegation_started" | "delegation_group_updated" | "delegation_finished") => {
                let group: NativeTaskGroup =
                    serde_json::from_value(e["group"].clone()).map_err(|_| invalid())?;
                if group.root_session_id != root
                    || group.root_run_id != run
                    || group.schema_version != 1
                    || group.revision != r["seq"].as_u64().unwrap_or(0)
                    || group.tasks.len() > MAX_CHILDREN
                    || !valid_usage(&group.parent_usage, MAX_PARENT_REQUESTS)
                    || !valid_usage(&group.child_usage, MAX_GROUP_REQUESTS)
                    || group.total_usage.as_ref().is_some_and(|usage| {
                        !valid_usage(usage, MAX_PARENT_REQUESTS + MAX_GROUP_REQUESTS)
                    })
                    // A history written before the ceilings rose carries lower limits.
                    || group.limits.max_children > MAX_CHILDREN as u64
                    // Two before the setting, then what the run read from it.
                    || !super::concurrency::valid(group.limits.max_concurrent_children)
                    || group.limits.max_child_requests > MAX_GROUP_REQUESTS
                    || group.limits.max_child_tool_calls > MAX_GROUP_TOOL_CALLS
                    || group.consumed.child_requests > MAX_GROUP_REQUESTS
                    || group.consumed.child_tool_calls > MAX_GROUP_TOOL_CALLS
                    || group.consumed.child_context_json_bytes > GROUP_CONTEXT as u64
                    || !matches!(
                        group.status.as_str(),
                        "running"
                            | "waiting"
                            | "stopping"
                            | "completed"
                            | "failed"
                            | "cancelled"
                            | "interrupted"
                    )
                {
                    return Err(invalid());
                }
                for t in e["group"]["tasks"].as_array().ok_or_else(invalid)? {
                    task(t, root, run)?;
                }
            }
            Some("delegation_task_accepted") => {
                let t = task(&e["task"], root, run)?;
                let metadata: DelegationMetadata =
                    serde_json::from_value(e["delegation"].clone()).map_err(|_| invalid())?;
                if metadata.schema_version != 1
                    || metadata.task_id != t.task_id
                    || metadata.root_session_id != root
                    || metadata.root_run_id != run
                    || metadata.parent_session_id != root
                    || metadata.parent_run_id != run
                    || metadata.depth != 1
                    || metadata.launch_tool_call_id != t.launch_tool_call_id
                    || e["prompt"]
                        .as_str()
                        .is_none_or(|s| s.is_empty() || s.len() > 16 * 1024)
                    || e["context"].as_str().is_none_or(|s| s.len() > 48 * 1024)
                    || !e["provider"].is_object()
                {
                    return Err(invalid());
                }
                if let Some(worktree) = &metadata.worktree {
                    if worktree.schema_version != 1
                        || worktree.worktree_id != t.task_id
                        || t.workspace.as_ref().is_none_or(|workspace| {
                            workspace["worktreeId"] != worktree.worktree_id
                                || workspace["sourceCwd"] != worktree.source_cwd
                                || workspace["path"] != worktree.intended_path
                        })
                    {
                        return Err(invalid());
                    }
                } else if t.workspace.is_some() {
                    return Err(invalid());
                }
                if self
                    .accepted
                    .insert((run.into(), t.task_id.clone()), e["task"].clone())
                    .is_some()
                {
                    return Err(invalid());
                }
                let count = self.counts.entry(run.into()).or_default();
                *count += 1;
                if *count > MAX_CHILDREN {
                    return Err(invalid());
                }
            }
            Some("delegation_task_updated") => {
                let t = task(&e["task"], root, run)?;
                let original = self
                    .accepted
                    .get(&(run.into(), t.task_id.clone()))
                    .ok_or_else(invalid)?;
                for key in [
                    "taskId",
                    "rootSessionId",
                    "rootRunId",
                    "childSessionId",
                    "childRunId",
                    "parentSessionId",
                    "launchToolCallId",
                    "depth",
                    "title",
                    "createdAt",
                    "deadlineAt",
                    "limits",
                    "readOnly",
                ] {
                    if e["task"][key] != original[key] {
                        return Err(invalid());
                    }
                }
                if original["workspace"].is_object() {
                    let workspace = &e["task"]["workspace"];
                    for key in ["kind", "schemaVersion", "worktreeId", "sourceCwd", "path"] {
                        if workspace[key] != original["workspace"][key] {
                            return Err(invalid());
                        }
                    }
                } else if !e["task"]["workspace"].is_null() {
                    return Err(invalid());
                }
                if terminal(e["task"]["status"].as_str().unwrap_or("")) {
                    if !self.terminal_ids.insert((run.to_owned(), t.task_id)) || t.result.is_none()
                    {
                        return Err(invalid());
                    }
                    self.receipt_ids.insert(t.result.unwrap().receipt_id);
                }
            }
            Some("delegation_worktree_prepared" | "delegation_worktree_result") => {
                let worktree = e["worktreeId"].as_str().ok_or_else(invalid)?;
                if e["receipt"]["schemaVersion"] != 1
                    || e["receipt"]["worktreeId"] != worktree
                    || e["receipt"]["baselineSha256"]
                        .as_str()
                        .is_none_or(|h| h.len() != 64)
                {
                    return Err(invalid());
                }
                if e["type"] == "delegation_worktree_result"
                    && (e["receipt"]["manifestSha256"]
                        .as_str()
                        .is_none_or(|h| h.len() != 64)
                        || e["receipt"]["appliedToSource"] != false)
                {
                    return Err(invalid());
                }
                if let Some(task_id) = e["taskId"].as_str() {
                    let original = self
                        .accepted
                        .get(&(run.into(), task_id.into()))
                        .ok_or_else(invalid)?;
                    if original["workspace"]["worktreeId"] != worktree
                        || e["childSessionId"] != original["childSessionId"]
                        || e["childRunId"] != original["childRunId"]
                    {
                        return Err(invalid());
                    }
                }
            }
            Some("delegation_recovered_results") => {
                let source = e["sourceRootRunId"].as_str().ok_or_else(invalid)?;
                let ids = e["receiptIds"].as_array().ok_or_else(invalid)?;
                let results = e["results"].as_array().ok_or_else(invalid)?;
                if source == run || results.len() > MAX_CHILDREN || results.len() != ids.len() {
                    return Err(invalid());
                }
                for value in results {
                    let t = task(value, root, source)?;
                    let result = t.result.ok_or_else(invalid)?;
                    if result.inspection_required
                        || !ids.iter().any(|id| id == &result.receipt_id)
                        || !self.receipt_ids.contains(&result.receipt_id)
                    {
                        return Err(invalid());
                    }
                }
            }
            Some("delegation_results") => {
                let delivery = e["deliveryId"].as_str().ok_or_else(invalid)?;
                if !self.delivery_ids.insert(delivery.to_owned())
                    || !matches!(e["mode"].as_str(), Some("tool" | "automatic"))
                {
                    return Err(invalid());
                }
                let results = e["results"].as_array().ok_or_else(invalid)?;
                if results.len() > MAX_CHILDREN {
                    return Err(invalid());
                }
                for result in results {
                    let t = task(result, root, run)?;
                    if !self
                        .receipt_ids
                        .contains(&t.result.ok_or_else(invalid)?.receipt_id)
                    {
                        return Err(invalid());
                    }
                }
            }
            Some(
                "delegation_uncertain" | "delegation_effect_uncertain" | "delegation_child_notice",
            ) => {
                if !e["message"].is_string() {
                    return Err(invalid());
                }
            }
            _ => {}
        }
        Ok(())
    }
}
