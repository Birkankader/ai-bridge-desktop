//! Steps read out of a tool call while the model is still writing it, so the first one runs long
//! before the reply has ended.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// How often a card that is still being written is given again.
const CARD_EVERY: Duration = Duration::from_millis(120);

/// The `steps` array of one call's arguments, as they arrive.
#[derive(Debug, Default)]
pub struct StepStream {
    text: String,
    /// Where reading goes on: past the steps already given.
    at: usize,
    inside: bool,
    ended: bool,
    /// When the card that is being written was last given.
    shown: Option<Instant>,
}

impl StepStream {
    /// Takes the next piece of the arguments and gives the steps it completed. A `card` comes earlier
    /// too, as far as it is written and marked `writing`, so the user reads along.
    pub fn push(&mut self, piece: &str) -> Vec<Value> {
        self.text.push_str(piece);
        let mut steps = Vec::new();
        if !self.inside && !self.ended {
            self.inside = self.enter();
        }
        while self.inside {
            let Some(step) = self.next() else { break };
            steps.push(step);
        }
        if self.shown.is_none_or(|at| at.elapsed() >= CARD_EVERY) {
            if let Some(card) = self.card_so_far() {
                self.shown = Some(Instant::now());
                steps.push(card);
            }
        }
        steps
    }

    /// The step that is being written, when it is a card with words in it.
    fn card_so_far(&self) -> Option<Value> {
        if !self.inside {
            return None;
        }
        let rest = self.text[self.at..].trim_start_matches([' ', '\n', '\r', '\t', ',']);
        if !rest.starts_with('{') {
            return None;
        }
        let (mut quoted, mut escaped) = (false, false);
        for byte in rest.bytes() {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = quoted,
                b'"' => quoted = !quoted,
                _ => {}
            }
        }
        // Cut inside an escape or between two fields it is no JSON: the next piece will do.
        if escaped {
            return None;
        }
        let end = if quoted { "\"}" } else { "}" };
        let mut card: Value = serde_json::from_str(&format!("{rest}{end}")).ok()?;
        let written = card["text"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty());
        if card["do"] != "card" || !written {
            return None;
        }
        card["writing"] = json!(true);
        Some(card)
    }

    /// Finds the `[` after the top-level key `"steps"`.
    fn enter(&mut self) -> bool {
        let bytes = self.text.as_bytes();
        let (mut depth, mut at) = (0usize, 0usize);
        while at < bytes.len() {
            match bytes[at] {
                b'"' => {
                    let Some(end) = string_end(bytes, at) else {
                        return false;
                    };
                    if depth == 1 && &self.text[at + 1..end] == "steps" {
                        let rest = &self.text[end + 1..];
                        let after = rest.trim_start_matches([' ', '\n', '\r', '\t', ':']);
                        if after.starts_with('[') {
                            self.at = self.text.len() - after.len() + 1;
                            return true;
                        }
                        // The value has not arrived; the word as a value is not the key.
                        if after.is_empty() {
                            return false;
                        }
                    }
                    at = end;
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
            at += 1;
        }
        false
    }

    /// The next whole object of the array.
    fn next(&mut self) -> Option<Value> {
        let bytes = self.text.as_bytes();
        let mut start = self.at;
        while start < bytes.len() && matches!(bytes[start], b' ' | b'\n' | b'\r' | b'\t' | b',') {
            start += 1;
        }
        match bytes.get(start)? {
            b'{' => {}
            _ => {
                self.inside = false;
                self.ended = true;
                return None;
            }
        }
        let (mut depth, mut at) = (0usize, start);
        while at < bytes.len() {
            match bytes[at] {
                b'"' => at = string_end(bytes, at)?,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        self.at = at + 1;
                        return serde_json::from_str(&self.text[start..=at]).ok();
                    }
                }
                _ => {}
            }
            at += 1;
        }
        None
    }
}

/// The index of the quote that ends the string starting at `at`.
fn string_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'"' => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &str = r#"{"say":"the \"steps\" [","steps": [ {"do":"click","element":3}, {"do":"type","text":"a } ] \" ğ{"},{"do":"keys","keys":"enter"} ], "finish":"x {\"do\":1}"}"#;

    #[test]
    fn a_card_comes_while_it_is_written_and_then_whole() {
        let mut stream = StepStream::default();
        let mut push = |piece: &str| {
            // As if the time between two of them had passed.
            stream.shown = None;
            stream.push(piece)
        };
        assert!(push(r#"{"steps":[{"do":"card","title":"Öz"#).is_empty());
        let card = |text: &str| json!({"do":"card","title":"Özet","text":text,"writing":true});
        assert_eq!(push(r#"et","text":"Ali \"ya"#), [card("Ali \"ya")]);
        assert!(push(r"zar\").is_empty(), "cut inside an escape");
        assert_eq!(push(r"nve"), [card("Ali \"yazar\nve")]);
        let whole = json!({"do":"card","title":"Özet","text":"Ali \"yazar\nve"});
        assert_eq!(push(r#""},{"do":"type","text":"b"#), [whole]);
    }

    #[test]
    fn every_split_gives_the_same_steps_and_each_as_soon_as_it_is_whole() {
        for size in [1, 2, 3, 7, 1000] {
            let mut stream = StepStream::default();
            let mut steps = Vec::new();
            let mut seen = String::new();
            let letters: Vec<char> = CALL.chars().collect();
            for piece in letters.chunks(size) {
                let piece: String = piece.iter().collect();
                seen.push_str(&piece);
                steps.extend(stream.push(&piece));
                if size == 1 && seen.ends_with("\"element\":3}") {
                    assert_eq!(steps.len(), 1);
                }
            }
            assert_eq!(steps.len(), 3, "{size}");
            assert_eq!(steps[1]["text"], "a } ] \" ğ{");
        }
    }

    #[test]
    fn a_call_without_steps_gives_none() {
        let mut stream = StepStream::default();
        assert!(stream
            .push(r#"{"a":{"steps":[{"do":"x"}]},"b":"steps"}"#)
            .is_empty());
        let mut empty = StepStream::default();
        assert!(empty.push(r#"{"steps":[]}"#).is_empty());
    }
}
