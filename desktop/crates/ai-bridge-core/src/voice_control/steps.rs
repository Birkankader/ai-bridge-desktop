//! Steps read out of a tool call while the model is still writing it, so the first one runs long
//! before the reply has ended.

use serde_json::Value;

/// The `steps` array of one call's arguments, as they arrive.
#[derive(Debug, Default)]
pub struct StepStream {
    text: String,
    /// Where reading goes on: past the steps already given.
    at: usize,
    inside: bool,
    ended: bool,
}

impl StepStream {
    /// Takes the next piece of the arguments and gives the steps it completed.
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
        steps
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
