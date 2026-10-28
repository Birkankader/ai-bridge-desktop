//! UTF-8 line framing for a CLI's stdout.
//!
//! Ports `backend/src/core/cli-jsonl-reader.ts` and its tests. Process-local framing: each chunk is
//! scanned once and only complete lines are assembled. A line is a run of bytes up to `\n`; a `\r`
//! in front of it is part of the line (the consumer's JSON parse treats it as whitespace), exactly
//! as the TypeScript reader kept it.
//!
//! Framing works on bytes and decodes a line once it is complete, so a multi-byte character split
//! across two chunks (a compass emoji cut at any of its four bytes) is never damaged, and a huge
//! line costs one decode, not one per chunk.

#[derive(Debug, Default)]
pub struct JsonlReader {
    /// The bytes of the current, not yet terminated, line.
    partial: Vec<u8>,
}

impl JsonlReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one chunk; returns the lines it completed, in order. Empty lines are kept.
    pub fn write(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        let mut start = 0;
        while let Some(offset) = chunk[start..].iter().position(|b| *b == b'\n') {
            let end = start + offset;
            if self.partial.is_empty() {
                lines.push(String::from_utf8_lossy(&chunk[start..end]).into_owned());
            } else {
                self.partial.extend_from_slice(&chunk[start..end]);
                lines.push(String::from_utf8_lossy(&self.partial).into_owned());
                self.partial.clear();
            }
            start = end + 1;
        }
        // Keep the pieces until their newline arrives: re-splitting the previous partial line for
        // every chunk makes large tool outputs quadratic.
        self.partial.extend_from_slice(&chunk[start..]);
        lines
    }

    /// The input ended: the unterminated last line, if any. Calling it again returns nothing.
    pub fn end(&mut self) -> Vec<String> {
        if self.partial.is_empty() {
            return Vec::new();
        }
        let line = String::from_utf8_lossy(&self.partial).into_owned();
        self.partial = Vec::new();
        vec![line]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(reader: &mut JsonlReader, chunks: &[&[u8]]) -> Vec<String> {
        let mut lines = Vec::new();
        for chunk in chunks {
            lines.extend(reader.write(chunk));
        }
        lines.extend(reader.end());
        lines
    }

    #[test]
    fn preserves_turkish_text_and_emoji_at_every_byte_boundary() {
        let line = serde_json::json!({
            "text": "Üçüncü yanıt 🧭",
            "extra": { "value": "ıİşğçöü" }
        })
        .to_string();
        let mut bytes = line.clone().into_bytes();
        bytes.push(b'\n');
        for split in 0..=bytes.len() {
            let mut reader = JsonlReader::new();
            let lines = collect(&mut reader, &[&bytes[..split], &bytes[split..]]);
            assert_eq!(lines, vec![line.clone()], "split at {split}");
        }
    }

    #[test]
    fn keeps_empty_lines_crlf_and_the_final_unterminated_line_in_their_original_order() {
        let mut reader = JsonlReader::new();
        assert_eq!(reader.write(b"one\r\n\ntw"), vec!["one\r", ""]);
        assert_eq!(reader.write(b"o\nthree"), vec!["two"]);
        assert_eq!(reader.end(), vec!["three"]);
        assert!(reader.end().is_empty());
    }

    #[test]
    fn delivers_a_large_fragmented_event_without_dropping_or_duplicating_bytes() {
        let line =
            serde_json::json!({ "text": "ç🧭".repeat(100_000), "extra": "retained" }).to_string();
        let bytes = line.as_bytes();
        let mut reader = JsonlReader::new();
        let mut output = Vec::new();
        for chunk in bytes.chunks(1023) {
            output.extend(reader.write(chunk));
        }
        assert!(output.is_empty());
        assert_eq!(
            reader.write(b"\n{\"type\":\"result\"}\n"),
            vec![line, "{\"type\":\"result\"}".to_owned()]
        );
        assert!(reader.end().is_empty());
    }

    #[test]
    fn isolates_partial_lines_and_utf8_decoding_between_simultaneous_processes() {
        let mut first = JsonlReader::new();
        let mut second = JsonlReader::new();
        let compass = "🧭".as_bytes();
        assert!(first.write(&compass[..2]).is_empty());
        assert!(second.write(b"second").is_empty());
        assert!(first.write(&compass[2..]).is_empty());
        assert_eq!(second.end(), vec!["second"]);
        assert_eq!(first.end(), vec!["🧭"]);
    }

    #[test]
    fn a_character_cut_off_by_the_end_of_input_becomes_a_replacement_character() {
        let mut reader = JsonlReader::new();
        assert!(reader.write(&"🧭".as_bytes()[..2]).is_empty());
        assert_eq!(reader.end(), vec!["\u{FFFD}"]);
    }
}
