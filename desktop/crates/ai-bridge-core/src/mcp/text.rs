//! Text helpers for byte streams that are read in chunks: a UTF-8 decoder that survives a chunk
//! ending inside a character, and a Server-Sent Events parser.

/// Decodes UTF-8 arriving in arbitrary chunks (a pseudo-terminal, an HTTP body). A character split
/// across two chunks is held back until its end arrives; bytes that can never be UTF-8 become
/// U+FFFD, like Node's `StringDecoder`.
#[derive(Debug, Default)]
pub struct Utf8Decoder {
    carry: Vec<u8>,
}

impl Utf8Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.carry.extend_from_slice(bytes);
        let mut out = String::new();
        let mut rest: &[u8] = &self.carry;
        loop {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    out.push_str(valid);
                    rest = &[];
                    break;
                }
                Err(error) => {
                    let (valid, after) = rest.split_at(error.valid_up_to());
                    out.push_str(std::str::from_utf8(valid).expect("validated prefix"));
                    match error.error_len() {
                        // An incomplete character at the very end: wait for the rest.
                        None => {
                            rest = after;
                            break;
                        }
                        Some(bad) => {
                            out.push(char::REPLACEMENT_CHARACTER);
                            rest = &after[bad..];
                        }
                    }
                }
            }
        }
        self.carry = rest.to_vec();
        out
    }

    /// The text of whatever incomplete bytes are left (as U+FFFD), at the end of the stream.
    pub fn finish(&mut self) -> String {
        if self.carry.is_empty() {
            return String::new();
        }
        self.carry.clear();
        char::REPLACEMENT_CHARACTER.to_string()
    }
}

/// One dispatched Server-Sent Event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// The `event:` field; `message` when the event named none.
    pub event: String,
    /// The `data:` lines joined with a newline.
    pub data: String,
}

/// Incremental parser of a `text/event-stream` body (the WHATWG rules: lines end in CRLF, LF or CR;
/// a blank line dispatches; `:` starts a comment; one leading space of a value is dropped).
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: String,
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed the next piece of the stream; the events it completed, in order.
    pub fn feed(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buffer.push_str(chunk);
        let mut events = Vec::new();
        loop {
            let Some((line_end, next)) = next_line(&self.buffer) else {
                break;
            };
            let line: String = self.buffer[..line_end].to_owned();
            self.buffer.drain(..next);
            if line.is_empty() {
                if !self.data.is_empty() || self.event.is_some() {
                    if !self.data.is_empty() {
                        events.push(SseEvent {
                            event: self.event.take().unwrap_or_else(|| "message".to_owned()),
                            data: self.data.join("\n"),
                        });
                    }
                    self.event = None;
                    self.data.clear();
                }
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
                None => (line.as_str(), ""),
            };
            match field {
                "event" => self.event = Some(value.to_owned()),
                "data" => self.data.push(value.to_owned()),
                _ => {}
            }
        }
        events
    }
}

/// The end of the first line in `text` and where the next one starts. A `\r` at the very end might
/// be the first half of a `\r\n`, so it is not a line end yet.
fn next_line(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'\n' => return Some((index, index + 1)),
            b'\r' => {
                if index + 1 == bytes.len() {
                    return None;
                }
                let next = if bytes[index + 1] == b'\n' {
                    index + 2
                } else {
                    index + 1
                };
                return Some((index, next));
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_split_across_chunks_is_held_back_and_completed() {
        let text = "naïve — ✔";
        let bytes = text.as_bytes();
        for cut in 1..bytes.len() {
            let mut decoder = Utf8Decoder::new();
            let mut got = decoder.push(&bytes[..cut]);
            got.push_str(&decoder.push(&bytes[cut..]));
            assert_eq!(got, text, "cut at {cut}");
            assert_eq!(decoder.finish(), "");
        }
    }

    #[test]
    fn bytes_that_are_not_utf8_become_replacement_characters() {
        let mut decoder = Utf8Decoder::new();
        assert_eq!(decoder.push(b"a\xffb"), "a\u{fffd}b");
        // A lone lead byte at the end of the stream is replaced too.
        assert_eq!(decoder.push(&[0xe2, 0x9c]), "");
        assert_eq!(decoder.finish(), "\u{fffd}");
    }

    fn events(chunks: &[&str]) -> Vec<(String, String)> {
        let mut parser = SseParser::new();
        chunks
            .iter()
            .flat_map(|chunk| parser.feed(chunk))
            .map(|event| (event.event, event.data))
            .collect()
    }

    #[test]
    fn an_event_is_dispatched_by_the_blank_line_and_defaults_to_message() {
        assert_eq!(
            events(&["data: {\"a\":1}\n\nevent: endpoint\ndata: /messages?s=1\n\n"]),
            [
                ("message".to_owned(), "{\"a\":1}".to_owned()),
                ("endpoint".to_owned(), "/messages?s=1".to_owned())
            ]
        );
    }

    #[test]
    fn data_lines_are_joined_and_one_leading_space_is_dropped() {
        assert_eq!(
            events(&["data:  two spaces\ndata:none\n\n"]),
            [("message".to_owned(), " two spaces\nnone".to_owned())]
        );
    }

    #[test]
    fn comments_and_unknown_fields_are_ignored() {
        assert_eq!(
            events(&[": ping\nid: 7\nretry: 100\ndata: x\n\n"]),
            [("message".to_owned(), "x".to_owned())]
        );
        assert!(events(&[": only a comment\n\n"]).is_empty());
    }

    #[test]
    fn crlf_and_cr_line_ends_work_even_when_split_between_chunks() {
        assert_eq!(
            events(&["data: a\r\n\r\ndata: b\r\r", "data: c\r", "\n\r", "\n"]),
            [
                ("message".to_owned(), "a".to_owned()),
                ("message".to_owned(), "b".to_owned()),
                ("message".to_owned(), "c".to_owned())
            ]
        );
    }

    #[test]
    fn an_event_split_anywhere_comes_out_whole() {
        let whole = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1}\n\n";
        for cut in 1..whole.len() {
            let got = events(&[&whole[..cut], &whole[cut..]]);
            assert_eq!(
                got,
                [(
                    "message".to_owned(),
                    "{\"jsonrpc\":\"2.0\",\"id\":1}".to_owned()
                )],
                "cut at {cut}"
            );
        }
    }
}
