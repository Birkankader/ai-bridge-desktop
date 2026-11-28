//! Decode one hook process outcome, following Claude Code's exit-code and structured-stdout
//! contract. This is a codec only: nothing here decides what a decision means.
use serde_json::Value;

/// The exit code that blocks, with the hook's stderr as the reason.
pub const BLOCKING_EXIT: i32 = 2;

/// One hook's permission decision. `Block` (the legacy top-level `decision`) and `Deny` are the
/// same rank; they are kept apart only so the journal can say what the hook actually wrote.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Decision {
    #[default]
    None,
    Allow,
    Ask,
    Deny,
    Block,
}

impl Decision {
    /// `deny` > `ask` > `allow`; a decision with no rank loses to every other.
    pub fn rank(self) -> u8 {
        match self {
            Self::Deny | Self::Block => 3,
            Self::Ask => 2,
            Self::Allow => 1,
            Self::None => 0,
        }
    }

    /// The word the journal and Settings use.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "pass",
            Self::Allow => "allow",
            Self::Ask => "ask",
            Self::Deny => "deny",
            Self::Block => "block",
        }
    }
}

/// Everything one hook run told us. Text fields are already trimmed.
#[derive(Clone, Default)]
pub struct HookOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub decision: Decision,
    pub reason: Option<String>,
    /// `continue: false` asks to halt the run. Recorded, never honoured.
    pub cont: Option<bool>,
    pub stop_reason: Option<String>,
    pub system_message: Option<String>,
    pub additional_context: Option<String>,
    /// `updatedInput` was present and is ignored; arguments are never rewritten.
    pub updated_input: bool,
    /// A `PostToolUse` hook's `updatedToolOutput` (or `updatedMCPToolOutput`): what the model reads
    /// in place of the result. The journal keeps the result itself.
    pub updated_output: Option<Value>,
    pub hook_event_name: Option<String>,
}

fn string(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn boolean(object: &serde_json::Map<String, Value>, key: &str) -> Option<bool> {
    object.get(key).and_then(Value::as_bool)
}

fn object(value: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// The legacy top-level `decision` is only `approve`/`block` in either reference schema;
/// `allow`/`deny`/`ask` there are invalid and are ignored rather than becoming a real decision.
fn top_level(value: Option<String>) -> Decision {
    match value.as_deref() {
        Some("approve") => Decision::Allow,
        Some("block") => Decision::Block,
        _ => Decision::None,
    }
}

/// A `hookSpecificOutput.permissionDecision` is `allow`/`deny`/`ask` only.
fn permission(value: Option<String>) -> Decision {
    match value.as_deref() {
        Some("allow") => Decision::Allow,
        Some("deny") => Decision::Deny,
        Some("ask") => Decision::Ask,
        _ => Decision::None,
    }
}

/// Decode one process outcome. Total: malformed JSON on a clean exit is plain stdout.
///
/// `expected` is the event that fired. A `hookSpecificOutput` block that names a different event
/// (or names none) has its event-scoped fields discarded; its `hookEventName` is still recorded.
pub fn parse(exit_code: Option<i32>, stdout: &str, stderr: &str, expected: &str) -> HookOutput {
    let mut output = HookOutput {
        exit_code,
        stdout: stdout.trim().to_owned(),
        stderr: stderr.trim().to_owned(),
        ..HookOutput::default()
    };
    if exit_code == Some(BLOCKING_EXIT) {
        output.decision = Decision::Block;
        if !output.stderr.is_empty() {
            output.reason = Some(output.stderr.clone());
        }
    }
    if exit_code == Some(0) && output.stdout.starts_with('{') {
        if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(&output.stdout) {
            apply(&mut output, &parsed, expected);
        }
    }
    output
}

fn apply(output: &mut HookOutput, parsed: &serde_json::Map<String, Value>, expected: &str) {
    output.cont = boolean(parsed, "continue");
    output.stop_reason = string(parsed, "stopReason");
    output.system_message = string(parsed, "systemMessage");
    let top = top_level(string(parsed, "decision"));
    if top != Decision::None {
        output.decision = top;
    }
    if let Some(reason) = string(parsed, "reason") {
        output.reason = Some(reason);
    }
    let Some(specific) = object(parsed.get("hookSpecificOutput")) else {
        return;
    };
    let name = string(specific, "hookEventName");
    if let Some(name) = &name {
        output.hook_event_name = Some(name.clone());
    }
    // A missing or mismatched discriminator cannot affect the event that is firing.
    if name.as_deref() != Some(expected) {
        return;
    }
    let decided = permission(string(specific, "permissionDecision"));
    if decided != Decision::None {
        output.decision = decided;
    }
    if let Some(reason) = string(specific, "permissionDecisionReason") {
        output.reason = Some(reason);
    }
    output.additional_context = string(specific, "additionalContext");
    output.updated_input = object(specific.get("updatedInput")).is_some();
    if expected == "PostToolUse" {
        output.updated_output = specific
            .get("updatedToolOutput")
            .or_else(|| specific.get("updatedMCPToolOutput"))
            .filter(|value| !value.is_null())
            .cloned();
    }
}
