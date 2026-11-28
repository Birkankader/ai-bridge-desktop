//! Fold every hook that matched one event into the most restrictive outcome.
use super::codec::HookOutput;

/// Context a hook adds, and the reason a hook gives, reach the model no larger than this.
pub(crate) const MAX_CONTEXT: usize = 10 * 1024;

/// Cut `text` to at most `limit` bytes on a character boundary.
pub(crate) fn bounded(text: &str, limit: usize) -> String {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The single decision one hook event resolves to after merging.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MergedDecision {
    None,
    Allow,
    Ask,
    Deny,
}

/// The folded outcome of every hook that matched one event.
#[derive(Default)]
pub struct Merged {
    pub decision: Option<MergedDecision>,
    /// Reasons of the winning rank, joined with a blank line, capped like added context.
    pub reason: Option<String>,
    /// Every hook's `additionalContext`, in hook order.
    pub contexts: Vec<String>,
    /// `true` when any hook asked to halt. Recorded, never honoured.
    pub stop: bool,
    pub stop_reason: Option<String>,
    /// Every hook's `systemMessage`, in hook order.
    pub system_messages: Vec<String>,
    /// Things the hook asked for that this runtime ignores, in one line each.
    pub ignored: Vec<String>,
    /// The last `updatedToolOutput` a `PostToolUse` hook wrote, as the text the model reads.
    pub replacement: Option<String>,
}

pub fn merge(outputs: &[HookOutput]) -> Merged {
    let mut highest = 0u8;
    let mut reasons: Vec<String> = Vec::new();
    let mut merged = Merged::default();
    for output in outputs {
        let rank = output.decision.rank();
        if rank > highest {
            highest = rank;
            reasons.clear();
        }
        if rank >= 2 {
            if let Some(reason) = output.reason.as_ref().filter(|text| !text.is_empty()) {
                reasons.push(reason.clone());
            }
        }
        if output.cont == Some(false) && !merged.stop {
            merged.stop = true;
            merged.stop_reason = output.stop_reason.clone();
        }
        if let Some(context) = output.additional_context.as_ref().filter(|t| !t.is_empty()) {
            merged.contexts.push(context.clone());
        }
        if let Some(message) = output.system_message.as_ref().filter(|t| !t.is_empty()) {
            merged.system_messages.push(message.clone());
        }
        if let Some(text) = output
            .updated_output
            .as_ref()
            .and_then(super::claude::replacement_text)
        {
            merged.replacement = Some(text);
        }
        merged.ignored.extend(ignored(output));
    }
    merged.decision = match highest {
        3 => Some(MergedDecision::Deny),
        2 => Some(MergedDecision::Ask),
        1 => Some(MergedDecision::Allow),
        _ => None,
    };
    if !reasons.is_empty() {
        // A deny reason is shown to the model and the user: a guard that dumps a megabyte of
        // stderr must not become a megabyte of transcript.
        let joined = reasons.join("\n\n");
        merged.reason = Some(if joined.len() > MAX_CONTEXT {
            let mut cut = bounded(&joined, MAX_CONTEXT);
            cut.push('…');
            cut
        } else {
            joined
        });
    }
    merged
}

/// The fields a hook may write that this runtime records without acting on them.
pub(super) fn ignored(output: &HookOutput) -> Vec<String> {
    let mut lines = Vec::new();
    if output.updated_input {
        lines.push("updatedInput was ignored: tool arguments are never rewritten.".to_owned());
    }
    if output.cont == Some(false) {
        lines.push(
            "continue:false was recorded but not honoured; use a blocking decision instead."
                .to_owned(),
        );
    }
    lines
}
