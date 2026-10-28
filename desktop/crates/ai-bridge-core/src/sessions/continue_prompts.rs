//! The prompts that resume an interrupted turn.
//!
//! Ports `AUTO_CONTINUE_PROMPT`, `OUTPUT_CONTINUE_PROMPT`, `AUTO_CONTINUE_PROMPTS` and
//! `isAutoContinuePrompt` of `backend/src/shared/api-failure.ts` - only the part the history needs;
//! the failure classification and the recovery policy of that file belong to the session driver
//! (R1a2), which should re-export these rather than define them again.
//!
//! The prompt is sent automatically by API recovery or from the error banner's retry action. Its
//! exact text is also how the webview recognizes the message after a reload and how the prompt
//! history knows the user did not type it, so changing it orphans every message already in a
//! transcript: keep the old text in [`AUTO_CONTINUE_PROMPTS`] when it changes.

use super::js::js_trim;

/// The prompt sent to resume an interrupted turn. It tells the model why the reply stopped, so it
/// continues instead of starting over.
pub const AUTO_CONTINUE_PROMPT: &str = "Continue from where you left off. (The previous response was interrupted by a temporary connection or API error.)";

/// The prompt that resumes a reply cut off by the output token limit. Splitting the remaining work
/// is what lets the next reply fit, so it says so.
pub const OUTPUT_CONTINUE_PROMPT: &str = "Continue from where you left off. (The previous response was cut off because it exceeded the output token limit. Work in smaller steps: split large files and long edits across several tool calls.)";

/// Every text ever sent to resume an interrupted turn.
pub const AUTO_CONTINUE_PROMPTS: [&str; 2] = [AUTO_CONTINUE_PROMPT, OUTPUT_CONTINUE_PROMPT];

/// `isAutoContinuePrompt(text)`
pub fn is_auto_continue_prompt(text: &str) -> bool {
    AUTO_CONTINUE_PROMPTS.contains(&js_trim(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_both_resume_prompts_with_surrounding_whitespace() {
        assert!(is_auto_continue_prompt(AUTO_CONTINUE_PROMPT));
        assert!(is_auto_continue_prompt(&format!(
            "{OUTPUT_CONTINUE_PROMPT}\n"
        )));
        assert!(!is_auto_continue_prompt("continue"));
    }
}
