//! The file panel's search: the text of the project's files, one line per match.
//!
//! It walks with the same `ignore` rules as [`super::tree::list`] (`.gitignore`, `.ignore`, git's
//! excludes, no `.git`, no links) at any depth, and reads nothing above the viewer's own limit, so a
//! match can always be opened. A search is bounded by a number of matches and a running time, and
//! the answer says which bound stopped it. A newer search from the same window cancels the older
//! one between two files.
//!
//! The query is one regular expression per line, a literal one by default. The `regex` crate runs in
//! linear time, so a pattern typed by the user cannot hang the search on a pathological line.

use super::tree;
use crate::native::tools::paths;
use crate::search::CancelToken;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Matches returned by one search; the panel says when it stopped early.
pub const MAX_MATCHES: usize = 500;
/// Files above this are counted and skipped: it is the viewer's limit, so every match opens.
pub const MAX_FILE_BYTES: u64 = tree::MAX_VIEW_BYTES;
/// How long one search may run.
pub const TIME_LIMIT: Duration = Duration::from_secs(5);
/// A minified file has one enormous line; the row shows the part around the match.
const SNIPPET_CHARS: usize = 240;
const SNIPPET_LEAD_CHARS: usize = 60;
const MAX_PATTERN_BYTES: usize = 4 * 1024 * 1024;

/// The bounds of one search. Tests shrink them.
#[derive(Debug, Clone)]
pub struct Limits {
    pub max_matches: usize,
    pub max_file_bytes: u64,
    pub time_limit: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_matches: MAX_MATCHES,
            max_file_bytes: MAX_FILE_BYTES,
            time_limit: TIME_LIMIT,
        }
    }
}

/// Each window's running search, so its next query can cancel it.
#[derive(Debug, Default)]
pub struct ContentSearches {
    active: Mutex<HashMap<String, CancelToken>>,
}

impl ContentSearches {
    /// Cancel what this window has running and hand out the token of its new search.
    pub fn begin(&self, connection: &str) -> CancelToken {
        let token = CancelToken::new();
        let previous = self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(connection.to_owned(), token.clone());
        if let Some(previous) = previous {
            previous.cancel();
        }
        token
    }
}

/// The part of `line` around the match that starts at byte `start`, with the 1-based column of the
/// match counted in characters.
fn snippet(line: &str, start: usize) -> (String, usize) {
    let column = line[..start].chars().count();
    let from = column.saturating_sub(SNIPPET_LEAD_CHARS);
    let text = line
        .chars()
        .skip(from)
        .take(SNIPPET_CHARS)
        .collect::<String>();
    // Indentation says nothing in a one-line row, unless the excerpt starts inside the line.
    let text = if from == 0 {
        text.trim_start().to_owned()
    } else {
        text
    };
    (text, column + 1)
}

/// `SEARCH_PROJECT_CONTENT`: the matches of `query` in the project's text files.
pub fn search(
    working_dir: &str,
    query: &str,
    regex: bool,
    token: &CancelToken,
    limits: &Limits,
) -> Result<Value, String> {
    let pattern = if regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let matcher = regex::RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .size_limit(MAX_PATTERN_BYTES)
        .build()
        .map_err(|error| error.to_string())?;
    let root = tree::canonical_working_dir(working_dir)?;
    let mut builder = ignore::WalkBuilder::new(&root);
    builder
        .hidden(false)
        .follow_links(false)
        .parents(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .require_git(false)
        .threads(1)
        .sort_by_file_name(|a, b| a.cmp(b));
    builder.filter_entry(|entry| {
        !entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
            && paths::reject_link(entry.path()).is_ok()
    });

    let deadline = Instant::now() + limits.time_limit;
    let mut matches = Vec::new();
    let (mut truncated, mut timed_out) = (false, false);
    let (mut skipped_large, mut scanned_files) = (0u64, 0u64);
    'files: for item in builder.build() {
        if token.is_cancelled() {
            return Ok(json!({ "status": "cancelled" }));
        }
        if Instant::now() >= deadline {
            timed_out = true;
            break;
        }
        let Ok(entry) = item else {
            continue;
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        if metadata.len() > limits.max_file_bytes {
            skipped_large += 1;
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        // What the viewer calls binary is not searched either.
        let Ok((text, _encoding)) = crate::native::tools::files::decode(&bytes) else {
            continue;
        };
        scanned_files += 1;
        let relative = tree::relative_path(&root, path);
        for (index, line) in text.lines().enumerate() {
            let Some(found) = matcher.find(line) else {
                continue;
            };
            if matches.len() >= limits.max_matches {
                truncated = true;
                break 'files;
            }
            let (excerpt, column) = snippet(line, found.start());
            matches.push(json!({
                "path": relative,
                "line": index + 1,
                "column": column,
                "snippet": excerpt,
            }));
        }
    }
    Ok(json!({
        "status": "ok",
        "matches": matches,
        "truncated": truncated,
        "timedOut": timed_out,
        "skippedLarge": skipped_large,
        "scannedFiles": scanned_files,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::write(root.join(".gitignore"), "ignored.txt\nbuild/\n").unwrap();
        std::fs::create_dir_all(root.join("src/nested")).unwrap();
        std::fs::create_dir_all(root.join("build")).unwrap();
        std::fs::write(root.join("ignored.txt"), "needle\n").unwrap();
        std::fs::write(root.join("build/out.txt"), "needle\n").unwrap();
        std::fs::write(
            root.join("src/lib.rs"),
            "first\n    let needle = a.b(1);\nlast Needle\n",
        )
        .unwrap();
        std::fs::write(root.join("src/nested/deep.rs"), "// needle\r\nother\r\n").unwrap();
        std::fs::write(root.join("blob.bin"), [0u8, 159, 146, 150, 0, 110, 101]).unwrap();
        directory
    }

    fn run(root: &std::path::Path, query: &str, regex: bool, limits: &Limits) -> Value {
        search(
            root.to_str().unwrap(),
            query,
            regex,
            &CancelToken::new(),
            limits,
        )
        .unwrap()
    }

    fn rows(value: &Value) -> Vec<(String, u64)> {
        value["matches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["path"].as_str().unwrap().to_owned(),
                    row["line"].as_u64().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn a_literal_search_honours_gitignore_and_names_the_line() {
        let directory = project();
        let found = run(directory.path(), "needle", false, &Limits::default());
        assert_eq!(found["status"], "ok");
        assert_eq!(
            rows(&found),
            vec![
                ("src/lib.rs".to_owned(), 2),
                ("src/lib.rs".to_owned(), 3),
                ("src/nested/deep.rs".to_owned(), 1),
            ]
        );
        let first = &found["matches"][0];
        assert_eq!(first["column"], 9);
        assert_eq!(first["snippet"], "let needle = a.b(1);");
        assert_eq!(found["truncated"], false);
        assert_eq!(found["timedOut"], false);
    }

    #[test]
    fn a_literal_query_means_its_own_characters_and_a_regex_does_not() {
        let directory = project();
        let literal = run(directory.path(), "a.b(1)", false, &Limits::default());
        assert_eq!(rows(&literal), vec![("src/lib.rs".to_owned(), 2)]);
        assert!(rows(&run(directory.path(), "a.b$", false, &Limits::default())).is_empty());

        let pattern = run(directory.path(), r"^//\s+nee", true, &Limits::default());
        assert_eq!(rows(&pattern), vec![("src/nested/deep.rs".to_owned(), 1)]);
    }

    #[test]
    fn a_broken_regex_is_refused_with_the_reason() {
        let directory = project();
        let error = search(
            directory.path().to_str().unwrap(),
            "(",
            true,
            &CancelToken::new(),
            &Limits::default(),
        )
        .unwrap_err();
        assert!(error.contains("unclosed group"), "{error}");
    }

    #[test]
    fn the_match_limit_stops_the_search_and_says_so() {
        let directory = project();
        let limits = Limits {
            max_matches: 1,
            ..Limits::default()
        };
        let found = run(directory.path(), "needle", false, &limits);
        assert_eq!(rows(&found).len(), 1);
        assert_eq!(found["truncated"], true);
    }

    #[test]
    fn a_file_above_the_limit_is_counted_and_not_read() {
        let directory = project();
        std::fs::write(directory.path().join("big.txt"), "needle ".repeat(100)).unwrap();
        let limits = Limits {
            max_file_bytes: 100,
            ..Limits::default()
        };
        let found = run(directory.path(), "needle", false, &limits);
        assert!(!rows(&found).iter().any(|(path, _)| path == "big.txt"));
        assert_eq!(found["skippedLarge"], 1);
    }

    #[test]
    fn the_time_limit_stops_the_search_and_says_so() {
        let directory = project();
        let limits = Limits {
            time_limit: Duration::ZERO,
            ..Limits::default()
        };
        let found = run(directory.path(), "needle", false, &limits);
        assert!(rows(&found).is_empty());
        assert_eq!(found["timedOut"], true);
    }

    #[test]
    fn a_newer_search_cancels_the_older_one_of_that_window_only() {
        let directory = project();
        let searches = ContentSearches::default();
        let older = searches.begin("window");
        let other_window = searches.begin("other");
        let newer = searches.begin("window");
        assert!(older.is_cancelled());
        assert!(!newer.is_cancelled());
        assert!(!other_window.is_cancelled());
        let answer = search(
            directory.path().to_str().unwrap(),
            "needle",
            false,
            &older,
            &Limits::default(),
        )
        .unwrap();
        assert_eq!(answer["status"], "cancelled");
        assert!(answer.get("matches").is_none());
    }

    #[test]
    fn a_long_line_gives_an_excerpt_around_the_match() {
        let directory = tempfile::tempdir().unwrap();
        let line = format!("{}needleé{}", "x".repeat(5000), "y".repeat(5000));
        std::fs::write(directory.path().join("min.js"), line).unwrap();
        let found = run(directory.path(), "needle", false, &Limits::default());
        let row = &found["matches"][0];
        assert_eq!(row["column"], 5001);
        let excerpt = row["snippet"].as_str().unwrap();
        assert_eq!(excerpt.chars().count(), SNIPPET_CHARS);
        assert!(excerpt.contains("needleé"), "{excerpt}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_project_is_not_followed() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "needle").unwrap();
        let directory = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), directory.path().join("away")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            directory.path().join("away.txt"),
        )
        .unwrap();
        let found = run(directory.path(), "needle", false, &Limits::default());
        assert!(rows(&found).is_empty());
    }
}
