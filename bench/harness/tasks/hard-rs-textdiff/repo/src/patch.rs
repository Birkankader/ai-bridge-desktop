//! Reading a unified diff, and applying its hunks to a text.

use std::fmt;

use crate::hunk::{Hunk, HunkLine, Kind, Range};
use crate::lines::{join_lines, split_lines, Line};

/// Why a patch could not be applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchError {
    /// Line `line` of the patch (counting from 1) is not valid where it is.
    Malformed { line: usize, reason: String },
    /// Hunk `hunk` (counting from 1) starts before the previous hunk ends, or ends past the end
    /// of the old text.
    OutOfPlace { hunk: usize },
    /// The context and removed lines of hunk `hunk` (counting from 1) are not in the old text
    /// where its header says.
    Mismatch { hunk: usize },
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatchError::Malformed { line, reason } => write!(f, "line {line} of the patch: {reason}"),
            PatchError::OutOfPlace { hunk } => write!(f, "hunk {hunk} is out of place"),
            PatchError::Mismatch { hunk } => write!(f, "hunk {hunk} does not match the text"),
        }
    }
}

impl std::error::Error for PatchError {}

/// Reads a patch one line at a time.
struct Reader<'a> {
    text: &'a str,
    /// The byte offset of the next line.
    pos: usize,
    /// The number of the line read last, counting from 1.
    number: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Reader<'a> {
        Reader { text, pos: 0, number: 0 }
    }

    /// The next line, without its `\n`, and without reading it.
    fn peek_line(&self) -> Option<&'a str> {
        let rest = self.text.get(self.pos..)?;
        if rest.is_empty() {
            return None;
        }
        Some(rest.split('\n').next().unwrap_or(rest))
    }

    /// Reads the next line and returns it without its `\n`.
    fn next_line(&mut self) -> Option<&'a str> {
        let line = self.peek_line()?;
        // Step over the line and the `\n` after it.
        self.pos += line.chars().count() + 1;
        self.number += 1;
        Some(line)
    }
}

fn malformed(line: usize, reason: &str) -> PatchError {
    PatchError::Malformed { line, reason: reason.to_string() }
}

/// `@@ -l,s +l,s @@`, with anything after the second `@@`.
fn parse_header(line: &str) -> Option<(Range, Range)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    Some((Range::parse(old)?, Range::parse(new)?))
}

/// The hunks of the unified diff `patch`. Lines before the first hunk header are skipped.
pub fn parse(patch: &str) -> Result<Vec<Hunk<'_>>, PatchError> {
    let mut reader = Reader::new(patch);
    while let Some(line) = reader.peek_line() {
        if line.starts_with("@@") {
            break;
        }
        reader.next_line();
    }

    let mut hunks = Vec::new();
    while let Some(header) = reader.next_line() {
        let (old, new) = parse_header(header).ok_or_else(|| malformed(reader.number, "expected a hunk header"))?;
        let mut lines = Vec::new();
        let (mut old_seen, mut new_seen) = (0, 0);
        while old_seen < old.len || new_seen < new.len {
            let Some(text) = reader.next_line() else {
                return Err(malformed(reader.number + 1, "the hunk has fewer lines than its header says"));
            };
            let (kind, body) = if let Some(body) = text.strip_prefix(' ') {
                (Kind::Context, body)
            } else if let Some(body) = text.strip_prefix('-') {
                (Kind::Removed, body)
            } else if let Some(body) = text.strip_prefix('+') {
                (Kind::Added, body)
            } else {
                return Err(malformed(reader.number, "expected a line starting with ' ', '-' or '+'"));
            };
            if kind != Kind::Added {
                old_seen += 1;
            }
            if kind != Kind::Removed {
                new_seen += 1;
            }
            if old_seen > old.len || new_seen > new.len {
                return Err(malformed(reader.number, "the hunk has more lines than its header says"));
            }
            // "\ No newline at end of file" belongs to the line just before it.
            let newline = !reader.peek_line().is_some_and(|next| next.starts_with('\\'));
            if !newline {
                reader.next_line();
            }
            lines.push(HunkLine { kind, line: Line { text: body, newline } });
        }
        hunks.push(Hunk { old, new, lines });
    }
    Ok(hunks)
}

/// `old` with `hunks` applied.
pub fn apply<'a>(old: &'a str, hunks: &[Hunk<'a>]) -> Result<String, PatchError> {
    let old_lines = split_lines(old);
    let mut out: Vec<Line<'a>> = Vec::with_capacity(old_lines.len());
    let mut cursor = 0;
    for (number, hunk) in (1..).zip(hunks) {
        let at = hunk.old.index();
        let end = at + hunk.old.len;
        if at < cursor || end > old_lines.len() {
            return Err(PatchError::OutOfPlace { hunk: number });
        }
        if !hunk.old_lines().eq(old_lines[at..end].iter().copied()) {
            return Err(PatchError::Mismatch { hunk: number });
        }
        out.extend_from_slice(&old_lines[cursor..at]);
        out.extend(hunk.new_lines());
        cursor = end;
    }
    out.extend_from_slice(&old_lines[cursor..]);
    Ok(join_lines(&out))
}
