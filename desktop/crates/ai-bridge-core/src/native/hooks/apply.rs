//! Firing hooks at the four moments of a turn, and the journal rows they leave.
//!
//! Hooks can only tighten: `allow` never skips an approval, `ask` forces one where a card can be
//! shown, and everything a hook cannot do here is recorded as ignored.
use super::codec::Decision;
use super::merge::{self, bounded, Merged, MergedDecision, MAX_CONTEXT};
use super::runner::{self, RunEnv};
use super::TurnHooks;
use crate::native::{lock, store, NativeRuntime, Run};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A journal summary never carries the full output of a hook.
const MAX_SUMMARY: usize = 500;
/// A command is stored in full up to this many characters; the run itself uses all of it.
const MAX_COMMAND: usize = 4000;
/// Consecutive `Stop` blocks after which the turn ends with a visible notice.
pub const MAX_STOP_BLOCKS: u8 = 8;
/// A hook's replacement of a tool result reaches the model no larger than a tool's own result.
const MAX_REPLACEMENT: usize = 64 * 1024;

/// What one hook needs from the chat and turn it runs in.
pub(crate) struct HookContext<'a> {
    pub journal: &'a Arc<Mutex<store::Journal>>,
    pub run: &'a Arc<Run>,
    pub hooks: &'a TurnHooks,
    pub session_id: &'a str,
    pub workspace: &'a Path,
    pub credential_env: Option<&'a str>,
    pub command_env: &'a [String],
    pub permission_mode: &'a str,
}

/// What a `PreToolUse` hook says about one tool call.
pub(crate) enum PreVerdict {
    Pass,
    /// `permissionDecision: "ask"`: force the approval card.
    Ask,
    Deny(String),
}

/// The reason a tool call is refused, or `None` when it may run. `can_ask` says whether this path
/// can show an approval card; a hook's `ask` on a path that cannot fails closed as a denial.
pub(crate) fn refusal(verdict: PreVerdict, can_ask: bool) -> Option<String> {
    match verdict {
        PreVerdict::Pass => None,
        PreVerdict::Deny(reason) => Some(reason),
        PreVerdict::Ask if can_ask => None,
        PreVerdict::Ask => Some(
            "A hook asked for approval of this tool, which cannot show an approval card. The call was refused."
                .into(),
        ),
    }
}

fn transcript(journal: &Arc<Mutex<store::Journal>>) -> std::path::PathBuf {
    lock(journal).dir.join("journal.jsonl")
}

impl NativeRuntime {
    /// Run every hook of `event` that matched, serially and in file order, and fold the results.
    pub(crate) async fn fire_hooks(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        event: &str,
        subject: Option<&str>,
        extra: Value,
    ) -> Merged {
        let groups = context
            .hooks
            .groups_for(event, subject, &extra["tool_input"]);
        if groups.is_empty() {
            return merge::merge(&[]);
        }
        let run = context.run;
        let mut base = json!({
            "session_id": context.session_id,
            "transcript_path": transcript(context.journal),
            "cwd": context.workspace,
            "hook_event_name": event,
            "permission_mode": context.permission_mode,
        });
        if let (Some(object), Some(more)) = (base.as_object_mut(), extra.as_object()) {
            for (key, value) in more {
                object.insert(key.clone(), value.clone());
            }
        }
        // The same call as Claude Code shows it, for the hooks written for Claude Code.
        let claude = groups.iter().any(|group| group.claude_shape).then(|| {
            let mut shaped = base.clone();
            if let Some(name) = subject.filter(|_| extra.get("tool_name").is_some()) {
                let arguments = &extra["tool_input"];
                shaped["tool_name"] = json!(super::claude::tool_name(name, arguments));
                shaped["tool_input"] =
                    super::claude::tool_input(name, arguments, context.workspace);
                if let Some(response) = extra.get("tool_response") {
                    shaped["tool_response"] = super::claude::tool_response(name, response);
                }
            }
            shaped
        });
        // The hooks that open a chat may read what the ones nobody waits for recorded, as the state
        // a plugin gives back after a summary.
        if event == "SessionStart"
            && groups
                .iter()
                .any(|group| group.hooks.iter().any(|entry| !entry.hook.background))
        {
            self.background_hooks.settled(context.session_id).await;
        }
        let mut outputs = Vec::new();
        for group in groups {
            let payload = match (&claude, group.claude_shape) {
                (Some(shaped), true) => shaped,
                _ => &base,
            };
            for entry in &group.hooks {
                // A cancelled turn runs no further hook.
                if run.cancel.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                if entry.hook.background {
                    self.start_background_hook(context, event, entry, payload, &extra);
                    continue;
                }
                let outcome = runner::run(
                    event,
                    &entry.hook,
                    payload,
                    &RunEnv {
                        cwd: context.workspace,
                        project_dir: context.workspace,
                        credential_env: context.credential_env,
                        command_env: context.command_env,
                        cancel: &run.cancel,
                    },
                )
                .await;
                let mut output = outcome.output;
                // Plain stdout is context for the two events that can add it, and ignored
                // elsewhere (Claude Code's contract).
                if output.exit_code == Some(0)
                    && matches!(event, "SessionStart" | "UserPromptSubmit")
                    && output.additional_context.is_none()
                    && !output.stdout.is_empty()
                    && !output.stdout.starts_with('{')
                {
                    output.additional_context = Some(output.stdout.clone());
                }
                let mut warning = Vec::new();
                // A stopped turn's hook cannot decide anything: the user ended it, so nothing it
                // half-wrote is a verdict, a failure, or something to report underneath.
                if outcome.cancelled {
                    output.decision = Decision::None;
                    output.reason = None;
                } else if let Some(error) = &outcome.error {
                    warning.push(error.clone());
                    if !output.stderr.is_empty() {
                        warning.push(bounded(&output.stderr, MAX_SUMMARY));
                    }
                }
                // `SessionStart` cannot stop anything: a block is recorded and has no effect.
                let blocked_session = event == "SessionStart"
                    && matches!(
                        output.decision,
                        Decision::Deny | Decision::Ask | Decision::Block
                    );
                if blocked_session {
                    warning
                        .push("A SessionStart hook cannot block; its result was ignored.".into());
                }
                if output.updated_input || output.cont == Some(false) {
                    warning.push(merge::ignored(&output).join(" "));
                }
                let decision = if outcome.cancelled {
                    // The user pressed Stop: nothing the hook did is a failure or a decision.
                    "cancelled"
                } else if outcome.error.is_some() {
                    "error"
                } else {
                    output.decision.label()
                };
                let mut record = json!({
                    "type": "hook_run",
                    "hookEvent": event,
                    "command": bounded(&entry.hook.display(), MAX_COMMAND),
                    "matcher": entry.matcher,
                    "decision": decision,
                    "reason": output.reason.as_deref().map(|text| bounded(text, MAX_SUMMARY)),
                    "exitCode": output.exit_code,
                    "durationMs": outcome.duration_ms,
                    "timedOut": outcome.timed_out,
                    "stderrSummary": bounded(&output.stderr, MAX_SUMMARY),
                    "stdoutSummary": bounded(&output.stdout, MAX_SUMMARY),
                    "systemMessage": output.system_message.as_deref().map(|text| bounded(text, MAX_SUMMARY)),
                    "context": output.additional_context.as_deref().is_some_and(|text| !text.is_empty()),
                    "toolCallId": extra["tool_use_id"].as_str(),
                });
                if !warning.is_empty() {
                    record["warning"] = json!(bounded(&warning.join(" "), MAX_SUMMARY));
                }
                if let Err(error) = self.emit(context.journal, &run.id, record, None) {
                    tracing::warn!(%error, "a hook run could not be journaled");
                }
                if blocked_session {
                    output.decision = Decision::None;
                    output.additional_context = None;
                }
                outputs.push(output);
            }
        }
        let merged = merge::merge(&outputs);
        for text in &merged.contexts {
            if let Err(error) = self.emit_hook_context(context, event, text) {
                tracing::warn!(%error, "hook context could not be journaled");
            }
        }
        merged
    }

    /// Start a hook the turn does not wait for, and journal that it started. Its end is not in the
    /// journal, which the turn may have closed by then; a failure is in the app's log.
    fn start_background_hook(
        &self,
        context: &HookContext<'_>,
        event: &str,
        entry: &super::config::Entry,
        payload: &Value,
        extra: &Value,
    ) {
        let record = json!({
            "type": "hook_run",
            "hookEvent": event,
            "command": bounded(&entry.hook.display(), MAX_COMMAND),
            "matcher": entry.matcher,
            "decision": Decision::None.label(),
            "background": true,
            "durationMs": 0,
            "timedOut": false,
            "context": false,
            "toolCallId": extra["tool_use_id"].as_str(),
        });
        if let Err(error) = self.emit(context.journal, &context.run.id, record, None) {
            tracing::warn!(%error, "a hook run could not be journaled");
        }
        let hook = entry.hook.clone();
        let payload = payload.clone();
        let event = event.to_owned();
        let workspace = context.workspace.to_path_buf();
        let credential_env = context.credential_env.map(str::to_owned);
        let command_env = context.command_env.to_vec();
        self.background_hooks.queue(context.session_id, async move {
            let outcome = runner::run(
                &event,
                &hook,
                &payload,
                &RunEnv {
                    cwd: &workspace,
                    project_dir: &workspace,
                    credential_env: credential_env.as_deref(),
                    command_env: &command_env,
                    cancel: &Arc::default(),
                },
            )
            .await;
            if let Some(error) = outcome.error {
                tracing::warn!(%event, hook = %hook.display(), %error, "a background hook failed");
            }
        });
    }

    /// Context a hook adds, as one journal event the provider view projects. It is labelled as
    /// hook text so it can never read as the user's own words or the provider's.
    pub(crate) fn emit_hook_context(
        &self,
        context: &HookContext<'_>,
        event: &str,
        text: &str,
    ) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }
        let truncated = text.len() > MAX_CONTEXT;
        let mut text = bounded(text, MAX_CONTEXT);
        if truncated {
            text.push('…');
        }
        self.emit(
            context.journal,
            &context.run.id,
            json!({"type":"hook_context","hookEvent":event,"text":text}),
            None,
        )
    }

    /// `SessionStart`: the first turn of a chat in this app run. Context only.
    pub(crate) async fn hook_session_start(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        source: &str,
    ) {
        self.fire_hooks(
            context,
            "SessionStart",
            Some(source),
            json!({"source": source}),
        )
        .await;
    }

    /// `UserPromptSubmit`: before the turn's first model request. `Some` blocks the turn with the
    /// reason shown to the user, and no model request is made.
    pub(crate) async fn hook_user_prompt(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        prompt: &str,
    ) -> Option<String> {
        let merged = self
            .fire_hooks(context, "UserPromptSubmit", None, json!({"prompt": prompt}))
            .await;
        matches!(
            merged.decision,
            Some(MergedDecision::Deny | MergedDecision::Ask)
        )
        .then(|| {
            merged
                .reason
                .unwrap_or_else(|| "A hook blocked this message.".into())
        })
    }

    /// `PreToolUse`: after the call's arguments are known, before anything executes.
    pub(crate) async fn hook_pre_tool(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        name: &str,
        arguments: &Value,
        tool_call_id: &str,
    ) -> PreVerdict {
        // The app's own hooks first: they cost no process, and a call they refuse runs no command
        // of the user's either.
        let app = self.app_hook_pre_tool(context, name, arguments, tool_call_id);
        if matches!(app, PreVerdict::Deny(_)) {
            return app;
        }
        let merged = self
            .fire_hooks(
                context,
                "PreToolUse",
                Some(name),
                json!({"tool_name": name, "tool_input": arguments, "tool_use_id": tool_call_id}),
            )
            .await;
        match merged.decision {
            Some(MergedDecision::Deny) => PreVerdict::Deny(
                merged
                    .reason
                    .unwrap_or_else(|| "A hook denied this tool call.".into()),
            ),
            Some(MergedDecision::Ask) => PreVerdict::Ask,
            // What the user's hooks let pass, one of the app's may still want asked.
            _ => app,
        }
    }

    /// The app's own `PreToolUse` hooks for one call. A finding leaves the same `hook_run` row a
    /// command hook leaves, named `ai-bridge:<id>`; a call nobody objects to leaves nothing, so
    /// these checks add no record to an ordinary turn.
    fn app_hook_pre_tool(
        &self,
        context: &HookContext<'_>,
        name: &str,
        arguments: &Value,
        tool_call_id: &str,
    ) -> PreVerdict {
        let Some((hook, finding)) =
            super::builtin::check(&context.hooks.app, "PreToolUse", name, arguments)
        else {
            return PreVerdict::Pass;
        };
        let record = json!({
            "type": "hook_run",
            "hookEvent": "PreToolUse",
            "command": format!("ai-bridge:{}", hook.id),
            "appHook": hook.id,
            "matcher": hook.tools.join("|"),
            "decision": finding.decision.label(),
            "reason": bounded(&finding.reason, MAX_SUMMARY),
            "exitCode": null,
            "durationMs": 0,
            "timedOut": false,
            "stderrSummary": "",
            "stdoutSummary": "",
            "systemMessage": null,
            "context": false,
            "toolCallId": tool_call_id,
        });
        if let Err(error) = self.emit(context.journal, &context.run.id, record, None) {
            tracing::warn!(%error, "a hook run could not be journaled");
        }
        match finding.decision {
            Decision::Ask => PreVerdict::Ask,
            _ => PreVerdict::Deny(finding.reason),
        }
    }

    /// `PostToolUse`: the call already ran and its result stays intact. A block appends feedback
    /// the model reads next, never a rewritten result.
    pub(crate) async fn hook_post_tool(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        name: &str,
        arguments: &Value,
        tool_call_id: &str,
        response: &Value,
    ) {
        let merged = self
            .fire_hooks(
                context,
                "PostToolUse",
                Some(name),
                json!({"tool_name": name, "tool_input": arguments, "tool_use_id": tool_call_id, "tool_response": response}),
            )
            .await;
        // What the model reads of the result from now on: the journal keeps the result, and the
        // chat's view sends this text in its place (`compaction::stale::texts`).
        if let Some(text) = &merged.replacement {
            let truncated = text.len() > MAX_REPLACEMENT;
            let mut text = bounded(text, MAX_REPLACEMENT);
            if truncated {
                text.push('…');
            }
            let record = json!({
                "type": "tool_output_replaced",
                "toolCallId": tool_call_id,
                "name": name,
                "hookEvent": "PostToolUse",
                "text": text,
            });
            if let Err(error) = self.emit(context.journal, &context.run.id, record, None) {
                tracing::warn!(%error, "a replaced tool output could not be journaled");
            }
        }
        if matches!(
            merged.decision,
            Some(MergedDecision::Deny | MergedDecision::Ask)
        ) {
            let reason = merged
                .reason
                .unwrap_or_else(|| "A hook blocked this tool result.".into());
            let text = format!("Feedback from a PostToolUse hook: {reason}");
            if let Err(error) = self.emit_hook_context(context, "PostToolUse", &text) {
                tracing::warn!(%error, "hook feedback could not be journaled");
            }
        }
    }

    /// `PostToolUse` for an MCP call, whose result the MCP path journals itself.
    pub(crate) async fn hook_after_mcp(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        name: &str,
        arguments: &Value,
        tool_call_id: &str,
    ) {
        if !context.hooks.enabled {
            return;
        }
        let response = lock(context.journal)
            .records
            .iter()
            .rev()
            .find(|record| {
                record["event"]["type"] == "tool_result"
                    && record["event"]["toolCallId"] == tool_call_id
            })
            .map(|record| record["event"]["content"].clone())
            .unwrap_or(Value::Null);
        self.hook_post_tool(context, name, arguments, tool_call_id, &response)
            .await;
    }

    /// `Stop` (a root turn) or `SubagentStop` (a delegated task's turn): the turn is about to end.
    /// `Some` is the reason the model takes one more step.
    pub(crate) async fn hook_stop(
        self: &Arc<Self>,
        context: &HookContext<'_>,
        event: &str,
        active: bool,
    ) -> Option<String> {
        let merged = self
            .fire_hooks(context, event, None, json!({"stop_hook_active": active}))
            .await;
        matches!(
            merged.decision,
            Some(MergedDecision::Deny | MergedDecision::Ask)
        )
        .then(|| {
            merged
                .reason
                .unwrap_or_else(|| format!("A {event} hook asked for one more step."))
        })
    }
}
