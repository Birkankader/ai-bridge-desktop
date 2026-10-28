//! Reading a transcript in resumable slices.
//!
//! Ports the `lines` generator of `conversation-search.ts`. A search page reads at most a byte
//! budget from a transcript and stops wherever that lands, even in the middle of a line or of a
//! UTF-8 sequence. The bytes of the unfinished line are kept in the scan state, so the next page
//! continues exactly there: no match is lost to a slice boundary and no truncated JSON is parsed.
//!
//! A line longer than [`MAX_LINE_BYTES`] is never held. It is skipped once, however many pages it
//! takes to get past it.

use super::index::ScanState;
use super::SearchError;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The longest line a search retains and parses.
pub(super) const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// The size of one read (`highWaterMark` of the Node stream).
const CHUNK_BYTES: usize = 64 * 1024;

/// The bytes of the line a page stopped in.
#[derive(Debug, Default)]
pub(super) struct LineBuffer {
    parts: Vec<u8>,
    length: usize,
    oversized: bool,
}

impl LineBuffer {
    pub(super) fn clear(&mut self) {
        self.parts.clear();
        self.parts.shrink_to_fit();
        self.length = 0;
        self.oversized = false;
    }

    fn take_line(&mut self) -> Line {
        let line = if self.oversized {
            Line::Oversized
        } else {
            Line::Text(String::from_utf8_lossy(&self.parts).into_owned())
        };
        self.parts.clear();
        self.length = 0;
        self.oversized = false;
        line
    }
}

/// What reading produced.
#[derive(Debug)]
pub(super) enum Line {
    /// A whole line (with its newline, if it had one).
    Text(String),
    /// A line over [`MAX_LINE_BYTES`]: counted, not kept.
    Oversized,
    /// A chunk ended inside a line. Nothing to parse; the read position moved.
    Progress,
}

#[derive(Debug)]
pub(super) struct LineEvent {
    pub line: Line,
    /// File offset just past what has been consumed.
    pub end: u64,
    /// Bytes consumed since the previous event.
    pub bytes: u64,
}

/// What the consumer wants after an event.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Flow {
    Continue,
    /// Leave the whole scan (the page is full).
    BreakScan,
    /// Leave this file and carry on with the scan (it moved to the next file itself).
    ContinueScan,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LinesOutcome {
    /// The slice was read to its end.
    Finished,
    BreakScan,
    ContinueScan,
}

fn io_error(error: std::io::Error) -> SearchError {
    SearchError::new(error.to_string())
}

/// Read the next slice of `path` from `state.offset`, at most `byte_budget` bytes, handing each
/// line (and each chunk that ended inside one) to `on_line`.
///
/// `state.offset` is the file position just past the last event delivered, so a consumer that
/// stops early leaves the next page exactly where it left off.
pub(super) fn read_lines(
    path: &Path,
    state: &mut ScanState,
    size: u64,
    byte_budget: u64,
    active: &dyn Fn() -> Result<(), SearchError>,
    mut on_line: impl FnMut(&mut ScanState, LineEvent) -> Flow,
) -> Result<LinesOutcome, SearchError> {
    let start = state.offset;
    let end = size.min(start.saturating_add(byte_budget));
    if start >= end {
        return Ok(LinesOutcome::Finished);
    }
    let mut file = File::open(path).map_err(io_error)?;
    file.seek(SeekFrom::Start(start)).map_err(io_error)?;

    let mut consumed = start;
    let mut checkpoint = start;
    let mut chunk = vec![0u8; CHUNK_BYTES];
    let deliver = |state: &mut ScanState,
                   on_line: &mut dyn FnMut(&mut ScanState, LineEvent) -> Flow,
                   line: Line,
                   consumed: u64,
                   checkpoint: &mut u64|
     -> Option<LinesOutcome> {
        let bytes = consumed - *checkpoint;
        *checkpoint = consumed;
        match on_line(
            state,
            LineEvent {
                line,
                end: consumed,
                bytes,
            },
        ) {
            Flow::Continue => None,
            Flow::BreakScan => Some(LinesOutcome::BreakScan),
            Flow::ContinueScan => Some(LinesOutcome::ContinueScan),
        }
    };

    while consumed < end {
        active()?;
        let want = CHUNK_BYTES.min((end - consumed) as usize);
        let read = file.read(&mut chunk[..want]).map_err(io_error)?;
        if read == 0 {
            break; // the file shrank under us; the next page notices the changed signature
        }
        let buffer = &chunk[..read];
        let mut from = 0;
        while from < buffer.len() {
            let newline = buffer[from..].iter().position(|&b| b == b'\n');
            let to = newline.map_or(buffer.len(), |index| from + index + 1);
            let part = &buffer[from..to];
            consumed += part.len() as u64;
            state.offset = consumed;
            state.line.length += part.len();
            if state.line.length > MAX_LINE_BYTES {
                state.line.parts = Vec::new();
                state.line.oversized = true;
            } else if !state.line.oversized {
                state.line.parts.extend_from_slice(part);
            }
            if newline.is_some() {
                let line = state.line.take_line();
                if let Some(outcome) = deliver(state, &mut on_line, line, consumed, &mut checkpoint)
                {
                    return Ok(outcome);
                }
            }
            from = to;
        }
        // Progress checkpoints also cover a giant line without any newline. The next page
        // resumes its bytes and its UTF-8 sequence, not a truncated JSON.
        if consumed > checkpoint && consumed < size {
            if let Some(outcome) = deliver(
                state,
                &mut on_line,
                Line::Progress,
                consumed,
                &mut checkpoint,
            ) {
                return Ok(outcome);
            }
        }
    }
    if consumed == size && state.line.length > 0 {
        let line = state.line.take_line();
        if let Some(outcome) = deliver(state, &mut on_line, line, consumed, &mut checkpoint) {
            return Ok(outcome);
        }
    }
    Ok(LinesOutcome::Finished)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Everything one slice delivered.
    #[derive(Debug, Default)]
    struct Slice {
        texts: Vec<String>,
        oversized: usize,
        progress: usize,
        bytes: u64,
    }

    fn read_slice(
        path: &Path,
        state: &mut ScanState,
        size: u64,
        budget: u64,
    ) -> (Slice, LinesOutcome) {
        let mut slice = Slice::default();
        let outcome = read_lines(path, state, size, budget, &|| Ok(()), |_, event| {
            slice.bytes += event.bytes;
            match event.line {
                Line::Text(text) => slice.texts.push(text),
                Line::Oversized => slice.oversized += 1,
                Line::Progress => slice.progress += 1,
            }
            Flow::Continue
        })
        .unwrap();
        (slice, outcome)
    }

    fn file(content: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        std::fs::write(&path, content).unwrap();
        (dir, path)
    }

    #[test]
    fn delivers_every_line_with_its_newline_and_counts_every_byte() {
        let (_dir, path) = file(b"one\ntwo\nthree\n");
        let mut state = ScanState::for_test("/w");
        let (slice, outcome) = read_slice(&path, &mut state, 14, u64::MAX);
        assert_eq!(outcome, LinesOutcome::Finished);
        assert_eq!(slice.texts, ["one\n", "two\n", "three\n"]);
        assert_eq!(slice.bytes, 14);
        assert_eq!(state.offset, 14);
    }

    #[test]
    fn the_last_line_without_a_newline_arrives_at_the_end_of_the_file() {
        let (_dir, path) = file(b"one\ntail");
        let mut state = ScanState::for_test("/w");
        let (slice, _) = read_slice(&path, &mut state, 8, u64::MAX);
        assert_eq!(slice.texts, ["one\n", "tail"]);
        assert_eq!(slice.bytes, 8);
    }

    #[test]
    fn a_line_longer_than_a_chunk_arrives_whole() {
        let line = format!("{}\n", "a".repeat(200_000));
        let (_dir, path) = file(line.as_bytes());
        let mut state = ScanState::for_test("/w");
        let (slice, _) = read_slice(&path, &mut state, line.len() as u64, u64::MAX);
        assert_eq!(slice.texts, [line]);
        // The chunks that ended inside it were progress checkpoints.
        assert_eq!(slice.progress, 3);
    }

    #[test]
    fn a_slice_that_ends_inside_a_line_hands_the_rest_to_the_next_slice() {
        let content = "alpha\nbeta gamma\ndelta\n";
        let (_dir, path) = file(content.as_bytes());
        let size = content.len() as u64;
        let mut state = ScanState::for_test("/w");
        let mut texts = Vec::new();
        let mut slices = 0;
        while state.offset < size {
            // Seven bytes at a time cuts "beta gamma" in two.
            let (slice, _) = read_slice(&path, &mut state, size, 7);
            texts.extend(slice.texts);
            slices += 1;
            assert!(slices < 20);
        }
        assert_eq!(texts, ["alpha\n", "beta gamma\n", "delta\n"]);
    }

    #[test]
    fn a_character_cut_by_a_slice_is_decoded_whole() {
        let content = "ışık needle\n".as_bytes();
        let (_dir, path) = file(content);
        let size = content.len() as u64;
        let mut state = ScanState::for_test("/w");
        let mut texts = Vec::new();
        while state.offset < size {
            // One byte at a time cuts every two-byte character in half.
            texts.extend(read_slice(&path, &mut state, size, 1).0.texts);
        }
        assert_eq!(texts, ["ışık needle\n"]);
    }

    #[test]
    fn an_oversized_line_is_reported_once_however_many_slices_it_takes() {
        let mut content = vec![b'x'; MAX_LINE_BYTES + 1000];
        content.extend_from_slice(b"\nafter\n");
        let (_dir, path) = file(&content);
        let size = content.len() as u64;
        let mut state = ScanState::for_test("/w");
        let (mut oversized, mut texts, mut slices) = (0, Vec::new(), 0);
        while state.offset < size {
            let (slice, _) = read_slice(&path, &mut state, size, 1024 * 1024);
            oversized += slice.oversized;
            texts.extend(slice.texts);
            slices += 1;
            assert!(slices < 30);
        }
        assert_eq!(oversized, 1);
        assert_eq!(texts, ["after\n"]);
    }

    #[test]
    fn a_consumer_that_stops_leaves_the_position_just_past_the_line_it_took() {
        let (_dir, path) = file(b"one\ntwo\nthree\n");
        let mut state = ScanState::for_test("/w");
        let outcome = read_lines(&path, &mut state, 14, u64::MAX, &|| Ok(()), |_, event| {
            if event.end == 8 {
                Flow::BreakScan
            } else {
                Flow::Continue
            }
        })
        .unwrap();
        assert_eq!(outcome, LinesOutcome::BreakScan);
        assert_eq!(state.offset, 8);
        let (slice, _) = read_slice(&path, &mut state, 14, u64::MAX);
        assert_eq!(slice.texts, ["three\n"]);
    }

    #[test]
    fn cancelling_between_chunks_stops_the_read_where_it_got_to() {
        let line = format!("{}\n", "a".repeat(99));
        let (_dir, path) = file(line.repeat(5000).as_bytes());
        let size = 100 * 5000;
        let mut state = ScanState::for_test("/w");
        let checks = Cell::new(0);
        let result = read_lines(
            &path,
            &mut state,
            size,
            u64::MAX,
            &|| {
                checks.set(checks.get() + 1);
                if checks.get() > 2 {
                    Err(SearchError::cancelled())
                } else {
                    Ok(())
                }
            },
            |_, _| Flow::Continue,
        );
        assert_eq!(result.unwrap_err(), SearchError::cancelled());
        // Two chunks were read before the third check refused.
        assert_eq!(state.offset, 2 * CHUNK_BYTES as u64);
    }

    #[test]
    fn nothing_is_read_when_the_budget_or_the_file_is_used_up() {
        let (_dir, path) = file(b"one\n");
        let mut state = ScanState::for_test("/w");
        let (slice, outcome) = read_slice(&path, &mut state, 4, 0);
        assert_eq!((slice.texts.len(), outcome), (0, LinesOutcome::Finished));
        state.offset = 4;
        let (slice, _) = read_slice(&path, &mut state, 4, u64::MAX);
        assert!(slice.texts.is_empty());
    }
}
