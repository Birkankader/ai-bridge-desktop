//! Fuzzy ranking of the `@` mention candidates.
//!
//! Ports `rankFiles`, `scoreItem` and `subsequenceScore` of
//! `backend/src/core/handlers/listProjectFiles.ts` and the `rankFiles` cases of its tests: a
//! subsequence match with word-boundary (CamelHump) bonuses, in the style of fzf and IntelliJ.
//!
//! # UTF-16
//!
//! The JavaScript scorer indexes strings by UTF-16 code unit, and the `matchIndices` it returns
//! are used by the webview to highlight characters of `relativePath` by that same index. The port
//! therefore works on UTF-16 code units too, so a file name with a character outside the Basic
//! Multilingual Plane highlights exactly where it did before, and the tie-break on path length
//! counts the same units.

use serde_json::{Map, Value};

/// `file` or `directory`, as the `FileEntry.type` of the protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
}

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EntryKind::File => "file",
            EntryKind::Directory => "directory",
        }
    }
}

/// One candidate of the `@` dropdown. `match_indices` is `None` for an empty query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub relative_path: String,
    pub kind: EntryKind,
    pub match_indices: Option<Vec<usize>>,
}

impl FileEntry {
    pub fn file(relative_path: impl Into<String>) -> Self {
        Self {
            relative_path: relative_path.into(),
            kind: EntryKind::File,
            match_indices: None,
        }
    }

    /// `{ relativePath, type, matchIndices? }`
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert(
            "relativePath".into(),
            Value::String(self.relative_path.clone()),
        );
        map.insert("type".into(), Value::String(self.kind.as_str().into()));
        if let Some(indices) = &self.match_indices {
            map.insert(
                "matchIndices".into(),
                Value::Array(indices.iter().map(|i| Value::from(*i as u64)).collect()),
            );
        }
        Value::Object(map)
    }
}

/// JavaScript's `/[/_\-. ]/` on a single code unit.
fn is_boundary(unit: u16) -> bool {
    matches!(unit, 0x2F | 0x5F | 0x2D | 0x2E | 0x20)
}

/// `unit.toLowerCase()` of one UTF-16 code unit, as code units. A surrogate half has no case.
fn lower_unit(unit: u16) -> Vec<u16> {
    match char::from_u32(u32::from(unit)) {
        Some(ch) => ch
            .to_lowercase()
            .collect::<String>()
            .encode_utf16()
            .collect(),
        None => vec![unit],
    }
}

/// `subsequenceScore`: the score of `query` as a subsequence of `target`, with the target
/// indices of the matched characters; `None` when `query` is not a subsequence.
fn subsequence_score(target: &[u16], query_lower: &[u16]) -> Option<(i64, Vec<usize>)> {
    let mut ti = 0usize;
    let mut score = 0i64;
    let mut prev: Option<usize> = None;
    let mut started = false;
    let mut indices = Vec::with_capacity(query_lower.len());
    for &wanted in query_lower {
        let found = (ti..target.len()).find(|&k| lower_unit(target[k]) == [wanted])?;
        indices.push(found);
        if !started {
            score += 16; // bonus for match start
            started = true;
        }
        let is_upper = (0x41..=0x5A).contains(&target[found]);
        let before = if found > 0 { target[found - 1] } else { 0x2F };
        if is_upper || is_boundary(before) {
            score += 8; // word-boundary (camelCase) bonus
        }
        if prev.is_some_and(|p| found == p + 1) {
            score += 8; // consecutive match bonus
        }
        if let Some(p) = prev {
            score -= (found - p - 1) as i64; // gap penalty
        }
        prev = Some(found);
        ti = found + 1;
    }
    Some((score, indices))
}

/// `scoreItem`: the basename first (with a +20 bonus), the whole path as the alternative.
fn score_item(
    relative: &[u16],
    basename: &[u16],
    query_lower: &[u16],
) -> Option<(i64, Vec<usize>)> {
    let by_name = subsequence_score(basename, query_lower).map(|(s, i)| (s + 20, i));
    let by_path = subsequence_score(relative, query_lower);
    match (by_name, by_path) {
        (None, None) => None,
        (Some((name_score, name_indices)), path) => {
            if path
                .as_ref()
                .is_none_or(|(path_score, _)| name_score >= *path_score)
            {
                // The basename wins (or is the only match): offset into the relative path.
                let offset = relative.len() - basename.len();
                Some((
                    name_score,
                    name_indices.into_iter().map(|i| i + offset).collect(),
                ))
            } else {
                path
            }
        }
        (None, path) => path,
    }
}

/// `String.prototype.trim` (white space and the BOM).
fn is_blank(text: &str) -> bool {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .is_empty()
}

/// `rankFiles`: files and directories against `query`, best first, at most `limit`. An empty
/// query lists the project's top level — every directory and the files that sit beside them —
/// because that is what `@` at the root is asking to see; a nested file needs a query.
pub fn rank_files(files: &[String], dirs: &[String], query: &str, limit: usize) -> Vec<FileEntry> {
    if is_blank(query) {
        let top_files = files
            .iter()
            .filter(|file| !file.replace('\\', "/").contains('/'));
        return dirs
            .iter()
            .map(|d| FileEntry {
                relative_path: d.clone(),
                kind: EntryKind::Directory,
                match_indices: None,
            })
            .chain(top_files.map(|f| FileEntry {
                relative_path: f.clone(),
                kind: EntryKind::File,
                match_indices: None,
            }))
            .take(limit)
            .collect();
    }

    let query_lower: Vec<u16> = query.to_lowercase().encode_utf16().collect();
    let candidates = dirs
        .iter()
        .map(|d| (d, EntryKind::Directory))
        .chain(files.iter().map(|f| (f, EntryKind::File)));

    struct Scored {
        entry: FileEntry,
        score: i64,
        length: usize,
    }
    let mut scored: Vec<Scored> = candidates
        .filter_map(|(path, kind)| {
            let relative: Vec<u16> = path.encode_utf16().collect();
            let name = path.rsplit('/').next().unwrap_or(path);
            let basename: Vec<u16> = name.encode_utf16().collect();
            let (score, indices) = score_item(&relative, &basename, &query_lower)?;
            Some(Scored {
                entry: FileEntry {
                    relative_path: path.clone(),
                    kind,
                    match_indices: Some(indices),
                },
                score,
                length: relative.len(),
            })
        })
        .collect();

    // Stable, like `Array.prototype.sort`: equal score and length keep their input order.
    scored.sort_by(|a, b| b.score.cmp(&a.score).then(a.length.cmp(&b.length)));
    scored.into_iter().take(limit).map(|s| s.entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn fixture() -> (Vec<String>, Vec<String>) {
        (
            strings(&[
                "webview/src/adapters/BrowserAdapter.ts",
                "build.gradle.kts",
                "webview/src/adapters/JetBrainsAdapter.ts",
                "gradle/wrapper/gradle-wrapper.jar",
            ]),
            strings(&["webview/src/adapters", "gradle/wrapper", "gradle"]),
        )
    }

    fn paths(entries: &[FileEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.relative_path.as_str()).collect()
    }

    #[test]
    fn ranks_browser_adapter_first_for_brad() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "brad", 20);
        assert!(!result.is_empty());
        assert_eq!(
            result[0].relative_path,
            "webview/src/adapters/BrowserAdapter.ts"
        );
        assert_eq!(result[0].kind, EntryKind::File);
    }

    #[test]
    fn matches_browser_adapter_build_gradle_and_jetbrains_adapter_for_brad() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "brad", 20);
        let found = paths(&result);
        assert!(found.contains(&"webview/src/adapters/BrowserAdapter.ts"));
        assert!(found.contains(&"build.gradle.kts"));
        assert!(found.contains(&"webview/src/adapters/JetBrainsAdapter.ts"));
    }

    #[test]
    fn excludes_the_gradle_directory_from_brad_noise_removal_regression() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "brad", 20);
        assert!(!paths(&result).contains(&"gradle"));
    }

    #[test]
    fn matches_jetbrains_adapter_for_jbadapter() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "jbadapter", 20);
        assert!(paths(&result).contains(&"webview/src/adapters/JetBrainsAdapter.ts"));
    }

    #[test]
    fn ranks_word_boundary_matches_above_scattered_matches() {
        let files = strings(&["src/AdapterBase.ts", "src/zazbz.ts"]);
        let result = rank_files(&files, &[], "ab", 20);
        assert_eq!(result[0].relative_path, "src/AdapterBase.ts");
    }

    #[test]
    fn ranks_basename_matches_above_path_only_matches() {
        let files = strings(&["x/foobar.ts", "foobar/y.ts"]);
        let result = rank_files(&files, &[], "foobar", 20);
        assert_eq!(result[0].relative_path, "x/foobar.ts");
    }

    #[test]
    fn an_empty_query_lists_top_level_directories_and_files() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "", 20);
        // The root file is offered next to the directories; nested files are not.
        let found = paths(&result);
        assert!(found.contains(&"build.gradle.kts"), "{found:?}");
        assert!(!found.contains(&"webview/src/adapters/BrowserAdapter.ts"));
        assert!(
            result
                .iter()
                .filter(|r| r.kind == EntryKind::Directory)
                .count()
                == dirs.len()
        );
        // A blank query is an empty one.
        assert_eq!(rank_files(&files, &dirs, "  \t ", 20), result);
    }

    #[test]
    fn an_empty_query_keeps_the_limit_over_directories_and_files() {
        let files = strings(&["a.ts", "b.ts", "src/c.ts"]);
        let dirs = strings(&["src"]);
        assert_eq!(
            paths(&rank_files(&files, &dirs, "", 2)),
            vec!["src", "a.ts"]
        );
    }

    #[test]
    fn respects_the_limit() {
        let many: Vec<String> = (0..50).map(|i| format!("file-brad-{i}.ts")).collect();
        assert_eq!(rank_files(&many, &[], "brad", 5).len(), 5);
        assert_eq!(rank_files(&[], &many, "", 3).len(), 3);
    }

    #[test]
    fn returns_nothing_for_a_query_that_matches_nothing() {
        let (files, dirs) = fixture();
        assert!(rank_files(&files, &dirs, "zzzznomatch", 20).is_empty());
    }

    #[test]
    fn breaks_ties_by_the_shorter_relative_path() {
        let files = strings(&["a/verylongdirectoryname/test.ts", "test.ts"]);
        let result = rank_files(&files, &[], "test", 20);
        assert_eq!(result[0].relative_path, "test.ts");
    }

    #[test]
    fn match_indices_point_at_the_matched_characters_ascending() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "brad", 20);
        let entry = result
            .iter()
            .find(|r| r.relative_path == "webview/src/adapters/BrowserAdapter.ts")
            .expect("BrowserAdapter.ts is a match");
        let indices = entry.match_indices.as_ref().expect("indices");
        assert_eq!(indices.len(), 4);
        assert!(indices.windows(2).all(|w| w[1] > w[0]));
        let chars: Vec<char> = entry.relative_path.chars().collect();
        for (index, wanted) in indices.iter().zip("brad".chars()) {
            assert_eq!(chars[*index].to_ascii_lowercase(), wanted);
        }
    }

    #[test]
    fn an_exact_substring_has_contiguous_match_indices() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "Adapter", 20);
        let entry = result
            .iter()
            .find(|r| r.relative_path == "webview/src/adapters/BrowserAdapter.ts")
            .expect("match");
        let indices = entry.match_indices.as_ref().unwrap();
        assert_eq!(indices.len(), "Adapter".len());
        assert!(indices.windows(2).all(|w| w[1] == w[0] + 1));
        let text: String = indices
            .iter()
            .map(|i| entry.relative_path.as_bytes()[*i] as char)
            .collect();
        assert_eq!(text.to_lowercase(), "adapter");
    }

    #[test]
    fn an_empty_query_has_no_match_indices() {
        let (files, dirs) = fixture();
        for entry in rank_files(&files, &dirs, "", 20) {
            assert!(entry.match_indices.is_none());
            assert!(entry.to_json().get("matchIndices").is_none());
        }
    }

    #[test]
    fn the_json_shape_is_the_protocols_file_entry() {
        let (files, dirs) = fixture();
        let result = rank_files(&files, &dirs, "gradle", 20);
        let json = result[0].to_json();
        assert!(json["relativePath"].is_string());
        assert!(json["type"] == "file" || json["type"] == "directory");
        assert!(json["matchIndices"].is_array());
    }

    #[test]
    fn indices_count_utf16_units_like_the_webview_does() {
        // U+1F600 is one char in Rust, two code units in JavaScript: the highlight of `ab`
        // in `😀ab.ts` therefore starts at index 2.
        let files = strings(&["\u{1F600}ab.ts"]);
        let result = rank_files(&files, &[], "ab", 20);
        assert_eq!(result[0].match_indices, Some(vec![2, 3]));
    }

    #[test]
    fn a_match_is_case_insensitive_and_unicode_aware() {
        let files = strings(&["src/Über.ts"]);
        let result = rank_files(&files, &[], "über", 20);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].match_indices, Some(vec![4, 5, 6, 7]));
    }
}
