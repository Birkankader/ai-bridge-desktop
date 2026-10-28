//! What a CLI said on stderr, bounded.
//!
//! Ports `backend/src/core/cli-diagnostics.ts` and its tests. Diagnostic output must not grow with
//! a noisy CLI or compete with its stream: the retained tail is capped, the log previews are rate
//! limited, and the "session is already in use" signal survives the eviction of its own text.
//!
//! Lengths are counted in characters (the TypeScript counted UTF-16 units; the difference only
//! shows for characters outside the BMP).

use std::sync::OnceLock;
use std::time::Instant;

const MAX_TAIL_CHARS: usize = 16 * 1024;
const PREVIEW_CHARS: usize = 600;
const LOG_INTERVAL_MS: f64 = 1000.0;
/// Enough of the previous tail to recognize a message split across two stderr chunks.
const CONFLICT_OVERLAP_CHARS: usize = 32;
const CONFLICT_TEXT: &str = "already in use";

/// Milliseconds since this process first asked (`performance.now()`).
pub fn now_ms() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn last_chars(text: &str, count: usize) -> &str {
    if count == 0 {
        return "";
    }
    // Walk back from the end: O(count), not O(len), which matters for a 16 KiB tail per chunk.
    match text.char_indices().rev().nth(count - 1) {
        Some((start, _)) => &text[start..],
        None => text,
    }
}

fn first_chars(text: &str, count: usize) -> &str {
    match text.char_indices().nth(count) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

#[derive(Debug)]
pub struct CliDiagnostics {
    tail: String,
    last_preview_at: f64,
    suppressed: usize,
    conflict: bool,
}

impl Default for CliDiagnostics {
    fn default() -> Self {
        Self::new()
    }
}

impl CliDiagnostics {
    pub fn new() -> Self {
        Self {
            tail: String::new(),
            last_preview_at: f64::NEG_INFINITY,
            suppressed: 0,
            conflict: false,
        }
    }

    /// The most recent stderr text, at most 16 KiB of characters.
    pub fn stderr(&self) -> &str {
        &self.tail
    }

    /// True once the CLI said its session is already in use, even after later noise evicted the
    /// text of that message.
    pub fn session_already_in_use(&self) -> bool {
        self.conflict
    }

    /// Take one stderr chunk (`now` in milliseconds, see [`now_ms`]). Returns a log preview when
    /// one is due.
    pub fn stderr_chunk(&mut self, text: &str, now: f64) -> Option<String> {
        // Keep the conflict signal even if later noise evicts its error text; the overlap also
        // recognizes a message split across two stderr pipe chunks.
        if !self.conflict {
            let joined = format!("{}{}", last_chars(&self.tail, CONFLICT_OVERLAP_CHARS), text);
            self.conflict = joined.contains(CONFLICT_TEXT);
        }
        let appended = format!("{}{}", self.tail, last_chars(text, MAX_TAIL_CHARS));
        self.tail = last_chars(&appended, MAX_TAIL_CHARS).to_owned();
        self.preview(text, now)
    }

    /// A rate-limited log line for `text`: at most one per second, counting what it left out.
    pub fn preview(&mut self, text: &str, now: f64) -> Option<String> {
        if now - self.last_preview_at < LOG_INTERVAL_MS {
            self.suppressed += 1;
            return None;
        }
        self.last_preview_at = now;
        let skipped = if self.suppressed > 0 {
            format!(" [{} diagnostic chunks suppressed]", self.suppressed)
        } else {
            String::new()
        };
        self.suppressed = 0;
        let truncated = if text.chars().count() > PREVIEW_CHARS {
            " [truncated]"
        } else {
            ""
        };
        Some(format!(
            "{}{truncated}{skipped}",
            first_chars(text, PREVIEW_CHARS)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_retained_error_output_and_log_volume_during_a_sustained_burst() {
        let mut diagnostics = CliDiagnostics::new();
        let mut emitted: Vec<String> = Vec::new();
        let chunk = "error ".repeat(2000);
        for i in 0..10_000 {
            if let Some(preview) = diagnostics.stderr_chunk(&chunk, f64::from(i) / 10.0) {
                emitted.push(preview);
            }
        }
        assert!(diagnostics.stderr().chars().count() <= 16 * 1024);
        assert_eq!(emitted.len(), 1);
        assert!(emitted.concat().chars().count() < 700);
        assert!(diagnostics
            .stderr_chunk("latest error", 1000.0)
            .unwrap()
            .contains("9999 diagnostic chunks suppressed"));
        assert!(diagnostics.stderr().contains("latest error"));
    }

    #[test]
    fn preserves_a_split_session_conflict_signal_after_subsequent_output_is_evicted() {
        let mut diagnostics = CliDiagnostics::new();
        diagnostics.stderr_chunk("session is already in", 0.0);
        diagnostics.stderr_chunk(" use", 0.0);
        diagnostics.stderr_chunk(&"noise".repeat(10_000), 0.0);
        assert!(diagnostics.session_already_in_use());
        assert!(!diagnostics.stderr().contains("already in use"));
    }

    #[test]
    fn keeps_the_useful_end_of_a_failed_process_and_separates_instances() {
        let mut first = CliDiagnostics::new();
        let mut second = CliDiagnostics::new();
        first.stderr_chunk(&format!("{}\nactual failure", "noise".repeat(10_000)), 0.0);
        assert!(first.stderr().ends_with("actual failure"));
        assert_eq!(second.stderr(), "");
        assert_eq!(
            second.stderr_chunk("other error", 0.0).as_deref(),
            Some("other error")
        );
        assert!(!second.session_already_in_use());
    }

    #[test]
    fn truncates_a_long_preview_on_a_character_boundary() {
        let mut diagnostics = CliDiagnostics::new();
        let text = "ü".repeat(PREVIEW_CHARS + 10);
        let preview = diagnostics.preview(&text, 0.0).unwrap();
        assert_eq!(
            preview,
            format!("{} [truncated]", "ü".repeat(PREVIEW_CHARS))
        );
    }
}
