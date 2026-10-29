//! Native coding tools. Preparing an action never mutates a workspace or starts a process.
//! The engine journals the intent and obtains approval for this exact action before execution.

mod command;
pub(crate) mod files;
mod git;
pub(crate) mod paths;
#[cfg(test)]
mod tests;

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct ToolContext {
    pub roots: Vec<PathBuf>,
    /// Built-in file authority belongs to an isolated child tree. Its Git metadata is private.
    pub isolated_worktree: bool,
    pub session_id: String,
    pub run_id: String,
    pub tool_call_id: String,
    pub plan_mode: bool,
    pub cancelled: Arc<AtomicBool>,
    /// Private, host-selected storage. Never obtained from model tool arguments.
    pub output_dir: PathBuf,
    /// Name (never value) of the provider's environment credential source, if configured.
    pub credential_env: Option<String>,
    pub checkpoint: Option<crate::native::checkpoints::MutationContext>,
}

impl ToolContext {
    pub(super) fn check_cancelled(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::SeqCst) {
            Err("Tool cancelled".into())
        } else {
            Ok(())
        }
    }
}

pub enum PreparedTool {
    ReadOnly(Value),
    Action(Box<PreparedAction>),
}

/// Consumed once; there is no deserialization path from untrusted tool arguments.
pub struct PreparedAction {
    session_id: String,
    run_id: String,
    tool_call_id: String,
    roots: Vec<PathBuf>,
    summary: Value,
    action: Action,
}

enum Action {
    File(files::PreparedFile),
    Command(command::PreparedCommand),
}

impl PreparedAction {
    pub fn summary(&self) -> Value {
        self.summary.clone()
    }
}

pub fn uncertain_error(error: &str) -> bool {
    error.starts_with("CHECKPOINT_FATAL:") || error.starts_with("COMMAND_UNCERTAIN:")
}
#[derive(Default)]
pub struct ToolExecutor;

impl ToolExecutor {
    pub fn new() -> Self {
        Self
    }

    pub fn definitions() -> Vec<Value> {
        [
            ("list_files", "List a workspace directory. Honours .gitignore, .ignore and global excludes. Symlinks and reparse points are not traversed. glob filters with ** patterns; depth limits recursion (1–64).", json!({"path":{"type":"string"},"recursive":{"type":"boolean"},"glob":{"type":"string"},"depth":{"type":"integer","minimum":1,"maximum":64}}), vec![]),
            ("read_file", "Read workspace text or a saved tool output before editing. Use nextOffset as offset to read remaining UTF-8 bytes; limit defaults to 32768 bytes. Encoding is preserved for edits.", json!({"path":{"type":"string"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":32768}}), vec!["path"]),
            ("search_files", "Search workspace text files. Honours .gitignore, .ignore and global excludes. query is literal unless regex is true; glob filters files and context_lines adds surrounding lines (0–5).", json!({"path":{"type":"string"},"query":{"type":"string"},"glob":{"type":"string"},"regex":{"type":"boolean"},"case_insensitive":{"type":"boolean"},"context_lines":{"type":"integer","minimum":0,"maximum":5}}), vec!["query"]),
            ("edit_file", "Propose one exact, unique text replacement after reading the file. Requires approval and an unchanged base file. If the match fails, reread and prepare a new edit.", json!({"path":{"type":"string"},"old_string":{"type":"string"},"new_string":{"type":"string"}}), vec!["path","old_string","new_string"]),
            ("write_file", "Propose replacing or creating one text file. Existing encoding and newline style are preserved. Parent must exist.", json!({"path":{"type":"string"},"content":{"type":"string"}}), vec!["path","content"]),
            ("run_command", "Propose a shell command for explicit approval. Use it for tools, tests and builds, never for editing files. Commands are not filesystem sandboxed and their file effects are not covered by native checkpoints. shell is powershell or cmd on Windows, sh or bash on Unix; cwd must be in the workspace.", json!({"command":{"type":"string"},"cwd":{"type":"string"},"shell":{"type":"string"},"timeout_ms":{"type":"integer","minimum":1,"maximum":300000}}), vec!["command"]),
            ("git_status", "Read-only git status: branch and changed/untracked paths. No approval, no hooks or filters.", json!({}), vec![]),
            ("git_diff", "Read-only git diff. No approval. Use path for one file and staged for the index.", json!({"path":{"type":"string"},"staged":{"type":"boolean"}}), vec![]),
            ("git_log", "Read-only recent git commits. No approval. count is 1–100 and path limits the history to one path.", json!({"count":{"type":"integer","minimum":1,"maximum":100},"path":{"type":"string"}}), vec![]),
            ("update_plan", "Record the current multi-step plan for the user. Send the complete list each time; at most one step may be in_progress.", json!({"steps":{"type":"array","minItems":1,"maxItems":20,"items":{"type":"object","properties":{"step":{"type":"string","minLength":1,"maxLength":500},"status":{"type":"string","enum":["pending","in_progress","done"]}},"required":["step","status"],"additionalProperties":false}}}), vec!["steps"]),
        ].into_iter().map(|(name, description, properties, required)| json!({"type":"function","function":{"name":name,"description":description,"parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}})).collect()
    }

    pub async fn prepare(
        &self,
        context: &ToolContext,
        name: &str,
        args: &Value,
    ) -> Result<PreparedTool, String> {
        context.check_cancelled()?;
        let object = args.as_object().ok_or("Tool arguments must be an object")?;
        let allowed: &[&str] = match name {
            "list_files" => &["path", "recursive", "glob", "depth"],
            "read_file" => &["path", "offset", "limit"],
            "search_files" => &[
                "path",
                "query",
                "glob",
                "regex",
                "case_insensitive",
                "context_lines",
            ],
            "edit_file" => &["path", "old_string", "new_string"],
            "write_file" => &["path", "content"],
            "run_command" => &["command", "cwd", "shell", "timeout_ms"],
            "git_status" => &[],
            "git_diff" => &["path", "staged"],
            "git_log" => &["path", "count"],
            "update_plan" => &["steps"],
            _ => return Err(format!("Unknown native tool: {name}")),
        };
        if object.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err("Unknown tool argument".into());
        }
        let roots = paths::roots(context)?;
        if name == "update_plan" {
            return Ok(PreparedTool::ReadOnly(
                json!({"status":"ok","steps":args["steps"]}),
            ));
        }
        if matches!(name, "git_status" | "git_diff" | "git_log") {
            return git::read(context, &roots, name, args)
                .await
                .map(PreparedTool::ReadOnly);
        }
        if context.isolated_worktree {
            for key in ["path", "cwd"] {
                if let Some(path) = object.get(key).and_then(Value::as_str) {
                    paths::reject_git_metadata(path)?;
                }
            }
        }
        let action = match name {
            "list_files" | "read_file" | "search_files" => {
                let context = context.clone();
                let name = name.to_owned();
                let args = args.clone();
                return tokio::task::spawn_blocking(move || {
                    files::read_tool(&context, &roots, &name, &args)
                })
                .await
                .map_err(|e| e.to_string())?
                .map(PreparedTool::ReadOnly);
            }
            _ if context.plan_mode => return Err("Plan mode permits read-only tools only".into()),
            "edit_file" | "write_file" => {
                Action::File(files::prepare(context, &roots, name, args)?)
            }
            "run_command" => Action::Command(command::prepare(&roots, args)?),
            _ => unreachable!(),
        };
        let mut summary = match &action {
            Action::File(file) => file.summary(),
            Action::Command(command) => command.summary(),
        };
        summary["proposalId"] = json!(uuid::Uuid::new_v4().to_string());
        summary["sessionId"] = json!(context.session_id);
        summary["runId"] = json!(context.run_id);
        summary["toolCallId"] = json!(context.tool_call_id);
        if context.isolated_worktree {
            summary["workspace"] = json!({"kind":"worktree","cwd":roots[0],"note":"Commands can address paths outside this worktree and are not sandboxed."});
        }
        Ok(PreparedTool::Action(Box::new(PreparedAction {
            session_id: context.session_id.clone(),
            run_id: context.run_id.clone(),
            tool_call_id: context.tool_call_id.clone(),
            roots,
            summary,
            action,
        })))
    }

    pub async fn execute(
        &self,
        context: &ToolContext,
        action: PreparedAction,
    ) -> Result<Value, String> {
        context.check_cancelled()?;
        if context.plan_mode {
            return Err("Plan mode permits read-only tools only".into());
        }
        if context.session_id != action.session_id
            || context.run_id != action.run_id
            || context.tool_call_id != action.tool_call_id
            || paths::roots(context)? != action.roots
        {
            return Err(
                "Approval belongs to a different session, run, tool call or workspace".into(),
            );
        }
        match action.action {
            Action::File(file) => files::execute(context, &action.roots, file).await,
            Action::Command(command) => command::execute(context, &action.roots, command).await,
        }
    }
}

pub(super) fn string<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} must be a string"))
}

pub(super) const MODEL_OUTPUT: usize = 32 * 1024;

pub(super) fn bounded(text: &str, limit: usize) -> &str {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(super) fn output_file(
    context: &ToolContext,
    suffix: &str,
) -> Result<(std::fs::File, PathBuf), String> {
    std::fs::create_dir_all(&context.output_dir).map_err(|e| e.to_string())?;
    let path = context
        .output_dir
        .join(format!("{}-{suffix}", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path).map_err(|e| e.to_string())?;
    Ok((file, path))
}

pub(super) fn result_text(context: &ToolContext, content: &str) -> Result<Value, String> {
    use std::io::Write;
    if content.len() <= MODEL_OUTPUT {
        return Ok(json!({"content":content,"truncated":false}));
    }
    let (mut file, path) = output_file(context, "output.txt")?;
    file.write_all(content.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(
        json!({"content":bounded(content, MODEL_OUTPUT),"truncated":true,"outputPath":path,"totalBytes":content.len()}),
    )
}
