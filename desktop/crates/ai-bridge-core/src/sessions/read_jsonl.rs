//! Reading a transcript: one JSON value per line, nothing edited.
//!
//! Ports `backend/src/core/features/readJsonlEntries.ts` and `readJsonlEntries.test.ts`. The file
//! is read line by line rather than loaded whole, so a multi-megabyte session log never needs a
//! second copy as one string (issue #19). Malformed and blank lines are skipped silently, like the
//! legacy Cursor parser did. Every entry stays a [`serde_json::Value`]: the original-data
//! principle forbids re-modelling a transcript entry into a struct that drops fields.

use super::js::js_trim;
use serde_json::Value;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

/// The parsed entries of a JSONL file, in file order. Rejects when the file cannot be opened or
/// read; a line that does not parse is skipped.
pub fn read_jsonl_entries_blocking(path: &Path) -> io::Result<Vec<Value>> {
    let mut reader = BufReader::with_capacity(64 * 1024, File::open(path)?);
    let mut line = Vec::new();
    let mut entries = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(entries);
        }
        if let Some(entry) = parse_line(&line) {
            entries.push(entry);
        }
    }
}

/// [`read_jsonl_entries_blocking`] on the blocking pool, so a large transcript does not stall the
/// runtime.
pub async fn read_jsonl_entries(path: &Path) -> io::Result<Vec<Value>> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || read_jsonl_entries_blocking(&path))
        .await
        .map_err(io::Error::other)?
}

/// One line of a transcript. Invalid UTF-8 becomes U+FFFD, as Node's decoder did, so a stray byte
/// costs one character rather than the whole entry.
pub(crate) fn parse_line(raw: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(raw);
    if js_trim(&text).is_empty() {
        return None;
    }
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(dir: &tempfile::TempDir, content: &str) -> std::path::PathBuf {
        let path = dir.path().join("entries.jsonl");
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn parses_each_line_into_an_object_preserving_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            &dir,
            &[
                json!({ "uuid": "a", "type": "user" }).to_string(),
                json!({ "uuid": "b", "type": "assistant" }).to_string(),
                json!({ "uuid": "c", "type": "user" }).to_string(),
            ]
            .join("\n"),
        );
        let entries = read_jsonl_entries_blocking(&path).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], json!({ "uuid": "a", "type": "user" }));
        assert_eq!(entries[2], json!({ "uuid": "c", "type": "user" }));
    }

    #[test]
    fn skips_blank_and_malformed_lines_without_failing() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            &dir,
            &[
                "",
                "   ",
                "not valid json",
                &json!({ "uuid": "a" }).to_string(),
                "{\"broken",
                &json!({ "uuid": "b" }).to_string(),
                "",
            ]
            .join("\n"),
        );
        assert_eq!(
            read_jsonl_entries_blocking(&path).unwrap(),
            vec![json!({ "uuid": "a" }), json!({ "uuid": "b" })]
        );
    }

    #[test]
    fn an_empty_file_has_no_entries() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_jsonl_entries_blocking(&write(&dir, ""))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_missing_file_is_an_error_and_says_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let error = read_jsonl_entries_blocking(&dir.path().join("nope.jsonl")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn windows_line_endings_do_not_break_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "{\"uuid\":\"a\"}\r\n{\"uuid\":\"b\"}\r\n");
        assert_eq!(read_jsonl_entries_blocking(&path).unwrap().len(), 2);
    }

    #[test]
    fn a_stray_invalid_byte_costs_one_character_not_the_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.jsonl");
        let mut bytes = b"{\"text\":\"a".to_vec();
        bytes.push(0xFF);
        bytes.extend_from_slice(b"b\"}\n");
        std::fs::write(&path, bytes).unwrap();
        let entries = read_jsonl_entries_blocking(&path).unwrap();
        assert_eq!(entries, vec![json!({ "text": "a\u{FFFD}b" })]);
    }

    // Regression coverage for issue #19: clicking a large session should not require building a
    // giant intermediate string + split array.
    #[test]
    fn handles_a_multi_megabyte_file() {
        let dir = tempfile::tempdir().unwrap();
        let filler = "A".repeat(1000);
        let lines: Vec<String> = (0..10_000)
            .map(|i| {
                json!({ "uuid": format!("u{i}"), "type": "assistant", "text": filler }).to_string()
            })
            .collect();
        let path = write(&dir, &lines.join("\n"));
        let entries = read_jsonl_entries_blocking(&path).unwrap();
        assert_eq!(entries.len(), 10_000);
        assert_eq!(entries[0]["uuid"], "u0");
        assert_eq!(entries[9_999]["uuid"], "u9999");
    }

    #[tokio::test]
    async fn the_async_wrapper_reads_the_same_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "{\"a\":1}\n");
        assert_eq!(
            read_jsonl_entries(&path).await.unwrap(),
            vec![json!({ "a": 1 })]
        );
    }
}
