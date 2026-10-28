//! Reading what a background task's output file gained since the last look.
//!
//! Ports `backend/src/core/features/background-output-reader.ts` and its test.
//!
//! Offsets are positions in the file, not in decoded text. A multibyte character cut by the end of
//! a read is held back by the decoder until its remaining bytes arrive, so a log that grows one
//! byte at a time still reads as the text it spells.

use super::output::resolve_background_task_output;
use super::BackgroundRoots;
use crate::search::fs::stamp_file;
use serde::Serialize;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// How much of a file's end a snapshot or a reset reads.
const SNAPSHOT_BYTES: u64 = 600_000;
/// How much an append read takes at a time.
const APPEND_BYTES: u64 = 64 * 1024;
/// How many trailing bytes identify the position the last read stopped at.
const ANCHOR_BYTES: usize = 64;

/// What an update means for the viewer's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateKind {
    /// The text to start from.
    Snapshot,
    /// More text after what the viewer already has.
    Append,
    /// The file was truncated or replaced: start over from this text.
    Reset,
}

impl UpdateKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
            Self::Append => "append",
            Self::Reset => "reset",
        }
    }
}

/// `OutputUpdate`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputUpdate {
    pub kind: UpdateKind,
    pub offset: u64,
    pub end_offset: u64,
    pub text: String,
    pub truncated: bool,
}

/// `StringDecoder('utf8')`: bytes in, text out, an incomplete character at the end kept for the
/// next write, and a byte sequence that is not UTF-8 replaced by U+FFFD.
#[derive(Debug, Default)]
pub(crate) struct Utf8Decoder {
    pending: Vec<u8>,
}

impl Utf8Decoder {
    pub(crate) fn write(&mut self, bytes: &[u8]) -> String {
        let mut data = std::mem::take(&mut self.pending);
        data.extend_from_slice(bytes);
        let mut text = String::new();
        let mut rest = data.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    text.push_str(valid);
                    return text;
                }
                Err(error) => {
                    let (valid, after) = rest.split_at(error.valid_up_to());
                    text.push_str(&String::from_utf8_lossy(valid));
                    match error.error_len() {
                        Some(invalid) => {
                            text.push('\u{FFFD}');
                            rest = &after[invalid..];
                        }
                        None => {
                            self.pending = after.to_vec();
                            return text;
                        }
                    }
                }
            }
        }
    }
}

/// One viewer-independent read position in one file.
#[derive(Debug, Default)]
pub struct BackgroundOutputReader {
    identity: Option<String>,
    offset: u64,
    anchor: Vec<u8>,
    decoder: Utf8Decoder,
    initialized: bool,
    /// More of the file is waiting: read again without waiting for a change.
    pub more: bool,
}

impl BackgroundOutputReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// What `output_file` gained since the last call: `None` when nothing changed. The first call
    /// is a snapshot of the file's last 600,000 bytes; later ones are appends in chunks of at most
    /// 64 KB, or a reset when the file shrank, was replaced, or no longer continues where the last
    /// read stopped.
    pub fn read(
        &mut self,
        roots: &BackgroundRoots,
        output_file: &Path,
    ) -> io::Result<Option<OutputUpdate>> {
        let Some(real) = resolve_background_task_output(roots, output_file) else {
            if self.initialized && self.identity.is_none() {
                return Ok(None);
            }
            let kind = if self.initialized {
                UpdateKind::Reset
            } else {
                UpdateKind::Snapshot
            };
            self.initialized = true;
            self.identity = None;
            self.offset = 0;
            self.anchor.clear();
            self.decoder = Utf8Decoder::default();
            self.more = false;
            return Ok(Some(OutputUpdate {
                kind,
                offset: 0,
                end_offset: 0,
                text: String::new(),
                truncated: false,
            }));
        };

        let mut file = File::open(&real)?;
        let stamp = stamp_file(&file)?;
        let size = stamp.size;
        let identity = format!("{}:{}", real.display(), stamp.identity);
        let mut reset = self.identity.as_deref() != Some(identity.as_str()) || size < self.offset;
        if !reset && !self.anchor.is_empty() {
            // The bytes just before the position must still be the ones the last read ended with.
            let mut check = vec![0u8; self.anchor.len()];
            let matched = file
                .seek(SeekFrom::Start(self.offset - check.len() as u64))
                .and_then(|_| file.read_exact(&mut check))
                .is_ok();
            reset = !matched || check != self.anchor;
        }
        if !reset && size == self.offset {
            self.more = false;
            return Ok(None);
        }

        let kind = if !self.initialized {
            UpdateKind::Snapshot
        } else if reset {
            UpdateKind::Reset
        } else {
            UpdateKind::Append
        };
        if reset {
            self.offset = size.saturating_sub(SNAPSHOT_BYTES);
            self.decoder = Utf8Decoder::default();
            self.anchor.clear();
        }
        let start = self.offset;
        let wanted = (size - start).min(if reset { SNAPSHOT_BYTES } else { APPEND_BYTES });
        let mut buffer = vec![0u8; wanted as usize];
        file.seek(SeekFrom::Start(start))?;
        let mut length = 0;
        while length < buffer.len() {
            let read = file.read(&mut buffer[length..])?;
            if read == 0 {
                break;
            }
            length += read;
        }
        self.offset += length as u64;
        self.identity = Some(identity);
        self.initialized = true;
        self.more = self.offset < size && length > 0;
        // A snapshot that starts inside a character begins at the next whole one.
        let mut skip = 0;
        if reset && start > 0 {
            while skip < length && (buffer[skip] & 0xC0) == 0x80 {
                skip += 1;
            }
        }
        let text = self.decoder.write(&buffer[skip..length]);
        self.anchor = buffer[length.saturating_sub(ANCHOR_BYTES)..length].to_vec();
        Ok(Some(OutputUpdate {
            kind,
            offset: start,
            end_offset: self.offset,
            text,
            truncated: reset && start > 0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::fs::real_path;
    use std::io::Write;
    use std::path::PathBuf;

    struct Fixture {
        _dir: tempfile::TempDir,
        file: PathBuf,
        roots: BackgroundRoots,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = real_path(dir.path()).unwrap();
        let roots = BackgroundRoots::new(&root, root.join("config"));
        Fixture {
            file: root.join("task.output"),
            roots,
            _dir: dir,
        }
    }

    fn append(path: &Path, bytes: &[u8]) {
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    }

    #[test]
    fn reads_only_append_ranges_and_preserves_split_utf8_characters() {
        let f = fixture();
        let mut reader = BackgroundOutputReader::new();
        std::fs::write(&f.file, "first\n").unwrap();
        let first = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!(first.kind, UpdateKind::Snapshot);
        assert_eq!(first.text, "first\n");
        assert_eq!(first.end_offset, 6);

        let mut outputs = Vec::new();
        for byte in "çığ 🧭".as_bytes() {
            append(&f.file, &[*byte]);
            outputs.push(reader.read(&f.roots, &f.file).unwrap());
        }
        let text: String = outputs
            .iter()
            .map(|o| o.as_ref().map_or("", |o| o.text.as_str()))
            .collect();
        assert_eq!(text, "çığ 🧭");
        assert!(outputs
            .iter()
            .all(|o| o.as_ref().is_some_and(|o| o.kind == UpdateKind::Append)));
        assert_eq!(reader.read(&f.roots, &f.file).unwrap(), None);
    }

    #[test]
    fn emits_reset_after_truncation_regrowth_and_replacement_even_at_the_same_size() {
        let f = fixture();
        let mut reader = BackgroundOutputReader::new();
        std::fs::write(&f.file, "original").unwrap();
        reader.read(&f.roots, &f.file).unwrap();

        std::fs::write(&f.file, "replacement grew").unwrap();
        let grown = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!(grown.kind, UpdateKind::Reset);
        assert_eq!(grown.text, "replacement grew");

        // Moved aside, and a new file of the same size put in its place.
        let old = f.file.with_extension("output.old");
        std::fs::rename(&f.file, &old).unwrap();
        std::fs::write(&f.file, "replacement next").unwrap();
        let replaced = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!(replaced.kind, UpdateKind::Reset);
        assert_eq!(replaced.text, "replacement next");
    }

    #[test]
    fn keeps_initial_snapshots_bounded_but_delivers_all_appended_bytes_in_bounded_chunks() {
        let f = fixture();
        let mut reader = BackgroundOutputReader::new();
        std::fs::write(&f.file, "x".repeat(900_000)).unwrap();
        let first = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!(first.text.len(), 600_000);
        assert!(first.truncated);
        assert_eq!(first.offset, 300_000);
        assert_eq!(first.end_offset, 900_000);

        append(&f.file, "y".repeat(150_000).as_bytes());
        let mut text = String::new();
        loop {
            let update = reader.read(&f.roots, &f.file).unwrap().unwrap();
            assert!(update.text.len() <= 64 * 1024);
            text.push_str(&update.text);
            if !reader.more {
                break;
            }
        }
        assert_eq!(text, "y".repeat(150_000));
    }

    #[test]
    fn a_file_that_is_not_there_is_an_empty_snapshot_once_and_then_silence() {
        let f = fixture();
        let mut reader = BackgroundOutputReader::new();
        let first = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!(first.kind, UpdateKind::Snapshot);
        assert_eq!(
            (first.text.as_str(), first.offset, first.end_offset),
            ("", 0, 0)
        );
        assert_eq!(reader.read(&f.roots, &f.file).unwrap(), None);

        std::fs::write(&f.file, "now here").unwrap();
        let created = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!(created.kind, UpdateKind::Reset);
        assert_eq!(created.text, "now here");

        // Deleted again: the viewer is told to start over, once.
        std::fs::remove_file(&f.file).unwrap();
        let gone = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert_eq!((gone.kind, gone.text.as_str()), (UpdateKind::Reset, ""));
        assert_eq!(reader.read(&f.roots, &f.file).unwrap(), None);
    }

    #[test]
    fn a_snapshot_that_starts_inside_a_character_begins_at_the_next_whole_one() {
        let f = fixture();
        let mut reader = BackgroundOutputReader::new();
        // 600,000 bytes back from the end is the middle of a two-byte character.
        let content = format!("{}{}", "ş".repeat(300_001), "!");
        std::fs::write(&f.file, &content).unwrap();
        let first = reader.read(&f.roots, &f.file).unwrap().unwrap();
        assert!(first.truncated);
        assert!(!first.text.contains('\u{FFFD}'));
        assert!(first.text.ends_with("ş!"));
    }

    #[test]
    fn the_decoder_holds_back_a_cut_character_and_replaces_bad_bytes() {
        let mut decoder = Utf8Decoder::default();
        assert_eq!(decoder.write(&[0xF0, 0x9F]), "");
        assert_eq!(decoder.write(&[0xA7]), "");
        assert_eq!(decoder.write(&[0xAD, b'a']), "🧭a");
        assert_eq!(decoder.write(&[0xFF, b'b']), "\u{FFFD}b");
        // A sequence that never completes is replaced when the next byte shows it.
        assert_eq!(decoder.write(&[0xE2, 0x82]), "");
        assert_eq!(decoder.write(b"x"), "\u{FFFD}x");
    }

    #[test]
    fn the_update_kinds_have_their_wire_names() {
        assert_eq!(UpdateKind::Snapshot.as_str(), "snapshot");
        assert_eq!(UpdateKind::Append.as_str(), "append");
        assert_eq!(UpdateKind::Reset.as_str(), "reset");
    }
}
