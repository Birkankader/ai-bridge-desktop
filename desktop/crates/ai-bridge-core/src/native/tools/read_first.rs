//! `write_file` replaces a file only once the chat has seen what is in it.
//!
//! A model that writes a whole file it never read writes what it supposes is there, and the
//! approval card is then all that stands between the user's file and a guess; in full-access mode
//! nothing does. As in Claude Code, replacing an existing file with `write_file`, or with a
//! whole-file entry of `apply_patch`, is refused until this chat has read the file with
//! `read_file` or written it itself. A new file needs nothing, and neither does `edit_file`, whose
//! `old_string` has to match the file as it is.
//!
//! What the chat has read is taken from its journal, the successful `tool_result` records, so it
//! holds across a restart and a summary, and a delegated child, whose journal is its own, starts
//! with nothing read.
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub(crate) const NOT_READ: &str = "This file exists and this chat has not read it, so it was not replaced. Read it with read_file first and then write it, or change part of it with edit_file.";

/// One spelling of a path for comparison: its components joined by the system's separator, and
/// without case where the system compares paths without it.
pub(crate) fn path_key(path: &str) -> String {
    let normal: PathBuf = Path::new(path).components().collect();
    let text = normal.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// The files a successful write result says it wrote.
pub(crate) fn written<'a>(name: &str, content: &'a Value) -> Vec<&'a str> {
    fn wrote(result: &Value) -> Option<&str> {
        result
            .get("writtenBytes")
            .and(result["path"].as_str())
            .filter(|_| result.get("error").is_none())
    }
    match name {
        "write_file" | "edit_file" => wrote(content).into_iter().collect(),
        "apply_patch" => content["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(wrote)
            .collect(),
        _ => vec![],
    }
}

/// The files one chat has read or written, from its journal's records.
#[derive(Default)]
pub struct ReadFiles {
    /// How many records have been looked at, so the next update reads only what is new.
    scanned: usize,
    keys: HashSet<String>,
}

impl ReadFiles {
    /// Takes in the records added since the last call. A journal that holds fewer records than
    /// were looked at was rewritten, and is read again from its start.
    pub fn update(&mut self, records: &[Value]) {
        if records.len() < self.scanned {
            *self = Self::default();
        }
        for record in &records[self.scanned..] {
            self.take(record);
        }
        self.scanned = records.len();
    }

    fn take(&mut self, record: &Value) {
        let event = &record["event"];
        if event["type"] != "tool_result" || event["isError"] == true {
            return;
        }
        let content = &event["content"];
        if content.get("error").is_some() {
            return;
        }
        let name = event["name"].as_str().unwrap_or_default();
        let paths = match name {
            "read_file" => content["path"].as_str().into_iter().collect(),
            _ => written(name, content),
        };
        self.keys.extend(paths.into_iter().map(path_key));
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.keys.contains(&path_key(&path.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result(name: &str, content: Value, is_error: bool) -> Value {
        json!({"seq": 1, "event": {"type": "tool_result", "toolCallId": "c", "name": name,
            "content": content, "isError": is_error}})
    }

    #[test]
    fn reads_and_writes_count_and_failures_do_not() {
        let mut files = ReadFiles::default();
        files.update(&[
            result(
                "read_file",
                json!({"path": "/w/read.rs", "content": "1: x"}),
                false,
            ),
            result(
                "read_file",
                json!({"error": "no such file", "path": "/w/missing.rs"}),
                true,
            ),
            result(
                "write_file",
                json!({"path": "/w/new.rs", "writtenBytes": 3}),
                false,
            ),
            result(
                "edit_file",
                json!({"error": "denied", "path": "/w/denied.rs"}),
                true,
            ),
            result(
                "apply_patch",
                json!({"files": [{"path": "/w/a.rs", "writtenBytes": 1},
                {"path": "/w/b.rs", "error": "stale"}]}),
                false,
            ),
            result("list_files", json!({"path": "/w/listed.rs"}), false),
        ]);
        for path in ["/w/read.rs", "/w/new.rs", "/w/a.rs"] {
            assert!(files.contains(Path::new(path)), "{path}");
        }
        for path in [
            "/w/missing.rs",
            "/w/denied.rs",
            "/w/b.rs",
            "/w/listed.rs",
            "/w/other.rs",
        ] {
            assert!(!files.contains(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn an_update_reads_only_new_records_and_a_rewritten_journal_again() {
        let read = |path: &str| result("read_file", json!({"path": path}), false);
        let mut records = vec![read("/w/a.rs")];
        let mut files = ReadFiles::default();
        files.update(&records);
        records.push(read("/w/b.rs"));
        files.update(&records);
        assert!(files.contains(Path::new("/w/a.rs")) && files.contains(Path::new("/w/b.rs")));
        assert_eq!(files.scanned, 2);
        // A journal repaired to fewer records is read again, and what it no longer holds is gone.
        files.update(&[read("/w/c.rs")]);
        assert!(files.contains(Path::new("/w/c.rs")));
        assert!(!files.contains(Path::new("/w/a.rs")));
    }

    #[test]
    fn a_path_compares_as_the_system_compares_it() {
        let mut files = ReadFiles::default();
        files.update(&[result(
            "read_file",
            json!({"path": "C:/Work/Main.rs"}),
            false,
        )]);
        assert_eq!(
            files.contains(Path::new("c:/work/main.rs")),
            cfg!(any(windows, target_os = "macos"))
        );
    }
}
