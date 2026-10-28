//! "Is this still the same file?" for the caches that must notice appends, rewrites and atomic
//! replacement without polling.
//!
//! Ports the version string of `extractSessionInfo.ts` (`tailVersion`) and the stat parts of
//! `loadSessionMessages.ts` (`readHistoryFingerprint`): Node compared `dev:ino:size:mtime:ctime`.
//!
//! Unix has all five. On Windows `std` offers the size, the last write and the creation time but
//! not the file index or the change time, so a file replaced by one of the same size and the same
//! last-write time (which only a deliberate `utime` produces) goes unnoticed there; appends, and
//! every rewrite that changes the size or the write time, are caught as on Unix.

use std::fs::Metadata;

/// The identity and state of a file at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileVersion([i128; 5]);

impl FileVersion {
    pub fn of(meta: &Metadata) -> Self {
        Self(parts(meta))
    }

    /// Text form, for the fingerprint strings the caches compare.
    pub fn text(&self) -> String {
        self.0.map(|part| part.to_string()).join(":")
    }
}

#[cfg(unix)]
fn parts(meta: &Metadata) -> [i128; 5] {
    use std::os::unix::fs::MetadataExt;
    let nanos = |secs: i64, nsec: i64| i128::from(secs) * 1_000_000_000 + i128::from(nsec);
    [
        i128::from(meta.dev()),
        i128::from(meta.ino()),
        i128::from(meta.size()),
        nanos(meta.mtime(), meta.mtime_nsec()),
        nanos(meta.ctime(), meta.ctime_nsec()),
    ]
}

#[cfg(windows)]
fn parts(meta: &Metadata) -> [i128; 5] {
    use std::os::windows::fs::MetadataExt;
    [
        0,
        0,
        i128::from(meta.file_size()),
        i128::from(meta.last_write_time()),
        i128::from(meta.creation_time()),
    ]
}

#[cfg(not(any(unix, windows)))]
fn parts(meta: &Metadata) -> [i128; 5] {
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i128);
    [0, 0, i128::from(meta.len()), modified, 0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn an_append_changes_the_version_and_a_second_look_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        std::fs::write(&path, "one\n").unwrap();
        let first = FileVersion::of(&std::fs::metadata(&path).unwrap());
        assert_eq!(first, FileVersion::of(&std::fs::metadata(&path).unwrap()));
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"two\n")
            .unwrap();
        let second = FileVersion::of(&std::fs::metadata(&path).unwrap());
        assert_ne!(first, second);
        assert_ne!(first.text(), second.text());
    }
}
