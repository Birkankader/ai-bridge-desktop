//! Sessions for a working directory plus every working directory nested under it.
//!
//! Ports `backend/src/core/features/getNestedSessionsList.ts` and `getNestedSessionsList.test.ts`.
//!
//! Reading a whole subtree costs one directory scan per working directory, so the caller decides
//! when it is worth it - this is only reached with the "include nested sessions" setting on. The
//! scans run concurrently but the number of them is bounded by how many directories the user has
//! actually used, not by the size of the tree on disk.
//!
//! Ordering is settled across ALL directories before any transcript is opened, which is what lets
//! a page be the globally newest N rather than the newest N of whichever directory happened to be
//! read first.
//!
//! The Node tests mocked `collectSortKeys` and `resolvePage`; here the choice of directories and the
//! merge are plain functions with the same cases, and the whole path also runs against real files.

use super::list::{
    collect_sort_keys, resolve_page, sort_newest_first, SessionFilter, SessionListOptions,
    SessionListPage, SessionSortKey,
};
use super::locations::SessionLocations;
use crate::projects::get_projects_list;
use crate::projects::working_dir::{is_same_working_dir, normalize_working_dir_path};
use std::io;
use tokio::task::JoinSet;

/// Whether the path came from a Windows host, judged from the path itself: a drive letter or a
/// backslash does.
fn looks_like_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    drive || path.contains('\\')
}

/// `isInsideWorkingDir(child, parent)`: true when `child` sits strictly below `parent`, compared at
/// segment boundaries so a shared name prefix does not count: `/repo-worktrees` is NOT inside
/// `/repo`, even though the string starts with it. Separators are ignored and, when either side
/// looks like Windows, so is case (the same rule `is_same_working_dir` applies).
pub fn is_inside_working_dir(child: &str, parent: &str) -> bool {
    let (mut c, mut p) = (
        normalize_working_dir_path(child),
        normalize_working_dir_path(parent),
    );
    if looks_like_windows_path(child) || looks_like_windows_path(parent) {
        (c, p) = (c.to_lowercase(), p.to_lowercase());
    }
    !p.is_empty() && c != p && c.starts_with(&format!("{p}/"))
}

/// `root_dir` followed by every project path inside it, each directory once.
///
/// Deduplicated by [`is_same_working_dir`], not by string equality: the root can also appear in
/// the projects list, and on a case-insensitive file system two entries can name the same
/// directory with different spellings.
pub fn nested_working_dirs<'a>(
    root_dir: &str,
    project_paths: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut unique = vec![root_dir.to_owned()];
    for dir in project_paths
        .into_iter()
        .filter(|path| is_inside_working_dir(path, root_dir))
    {
        if !unique.iter().any(|seen| is_same_working_dir(seen, dir)) {
            unique.push(dir.to_owned());
        }
    }
    unique
}

/// Every directory's keys in one list, newest first. Merging without a re-sort would group by
/// directory and bury the newest session.
pub fn merge_sort_keys(per_dir: Vec<Vec<SessionSortKey>>) -> Vec<SessionSortKey> {
    let mut all: Vec<SessionSortKey> = per_dir.into_iter().flatten().collect();
    sort_newest_first(&mut all);
    all
}

/// One page of the sessions of `root_dir` and of every working directory nested under it. Every row
/// already states the directory it belongs to.
pub async fn get_nested_sessions_list(
    locations: &SessionLocations,
    root_dir: &str,
    options: SessionListOptions,
) -> io::Result<SessionListPage> {
    get_nested_sessions_list_where(locations, root_dir, options, &|_| true).await
}

/// [`get_nested_sessions_list`] limited to the sessions `keep` accepts, before the page is cut.
pub async fn get_nested_sessions_list_where(
    locations: &SessionLocations,
    root_dir: &str,
    options: SessionListOptions,
    keep: SessionFilter<'_>,
) -> io::Result<SessionListPage> {
    let projects = get_projects_list(locations.claude_config_dir()).await;
    let dirs = nested_working_dirs(root_dir, projects.iter().map(|p| p.path.as_str()));

    let mut scans = JoinSet::new();
    for (index, dir) in dirs.into_iter().enumerate() {
        let locations = locations.clone();
        scans.spawn(async move { (index, collect_sort_keys(&locations, &dir, &dir).await) });
    }
    let mut per_dir: Vec<(usize, Vec<SessionSortKey>)> = Vec::new();
    while let Some(joined) = scans.join_next().await {
        let (index, keys) = joined.map_err(io::Error::other)?;
        per_dir.push((index, keys?));
    }
    per_dir.sort_by_key(|(index, _)| *index);

    let mut keys = merge_sort_keys(per_dir.into_iter().map(|(_, keys)| keys).collect());
    keys.retain(|key| keep(key));
    Ok(resolve_page(locations, &keys, options).await)
}

#[cfg(test)]
mod tests {
    use super::super::list::test_support::{locations, write_session};
    use super::*;
    use std::path::PathBuf;

    const ROOT: &str = "/repo";

    fn key(session_id: &str, session_dir: &str, sorted_at: f64) -> SessionSortKey {
        SessionSortKey {
            session_id: session_id.into(),
            full_path: PathBuf::from(format!("{session_dir}/{session_id}.jsonl")),
            sessions_path: PathBuf::from(session_dir),
            session_dir: session_dir.into(),
            sorted_at,
        }
    }

    #[test]
    fn reads_the_root_and_every_working_directory_nested_under_it() {
        let dirs = nested_working_dirs(
            ROOT,
            [
                ROOT,
                "/repo/packages/battery",
                "/repo/webview",
                "/elsewhere",
            ],
        );
        assert_eq!(
            dirs,
            vec!["/repo", "/repo/packages/battery", "/repo/webview"]
        );
    }

    #[test]
    fn does_not_scan_a_sibling_that_merely_shares_the_name_prefix() {
        // `/repo-worktrees` is not inside `/repo`. A plain starts_with would pull a whole
        // unrelated worktree's sessions into the list.
        assert_eq!(
            nested_working_dirs(ROOT, [ROOT, "/repo-worktrees/issue-1"]),
            vec!["/repo"]
        );
    }

    #[test]
    fn scans_the_root_once_even_when_it_is_also_in_the_projects_list() {
        assert_eq!(nested_working_dirs(ROOT, [ROOT, ROOT]), vec!["/repo"]);
    }

    #[test]
    fn identity_is_decided_by_the_working_dir_rule_not_by_string_equality() {
        assert_eq!(
            nested_working_dirs(
                "C:\\Repo",
                ["c:/repo", "C:\\Repo\\ui", "c:\\repo\\UI", "C:\\Repo-two"]
            ),
            vec!["C:\\Repo", "C:\\Repo\\ui"]
        );
    }

    #[test]
    fn containment_works_across_separator_styles_and_ignores_case_on_windows_paths() {
        assert!(is_inside_working_dir("C:\\repo\\packages\\ui", "C:/repo"));
        assert!(is_inside_working_dir("c:/Repo/ui", "C:\\repo\\"));
        assert!(
            !is_inside_working_dir("/Repo/ui", "/repo"),
            "posix stays cased"
        );
        assert!(!is_inside_working_dir("/repo", "/repo"));
        assert!(!is_inside_working_dir("/anything", ""));
        assert!(!is_inside_working_dir("/repo-worktrees", "/repo"));
    }

    #[test]
    fn orders_sessions_across_directories_by_recency_not_by_directory() {
        // Each directory is collected separately, so merging without a re-sort would group by
        // directory and bury the newest session.
        let merged = merge_sort_keys(vec![
            vec![key("root-old", ROOT, 1.0), key("root-new", ROOT, 5.0)],
            vec![key("wv-mid", "/repo/webview", 3.0)],
        ]);
        let order: Vec<_> = merged.iter().map(|k| k.session_id.as_str()).collect();
        assert_eq!(order, vec!["root-new", "wv-mid", "root-old"]);
    }

    fn nested_fixture() -> (tempfile::TempDir, SessionLocations) {
        let root = tempfile::tempdir().unwrap();
        let locations = locations(&root);
        // The projects list is derived from transcripts: a `cwd` in one of them names a project.
        for (dir, id, last) in [
            ("/repo", "root-a", "2026-01-01T00:00:00Z"),
            ("/repo/webview", "wv-a", "2026-01-02T00:00:00Z"),
            ("/repo/webview", "wv-b", "2026-01-04T00:00:00Z"),
            ("/elsewhere", "far", "2026-01-05T00:00:00Z"),
        ] {
            let sessions = locations.claude_sessions_path(dir);
            write_session(&sessions, id, id, last);
            let transcript = sessions.join(format!("{id}.jsonl"));
            let body = std::fs::read_to_string(&transcript).unwrap();
            let cwd = serde_json::json!({ "type": "user", "cwd": dir, "uuid": "c" });
            std::fs::write(&transcript, format!("{cwd}\n{body}")).unwrap();
        }
        (root, locations)
    }

    #[tokio::test]
    async fn the_page_is_cut_from_the_merged_order() {
        let (_root, locations) = nested_fixture();
        let first = get_nested_sessions_list(
            &locations,
            ROOT,
            SessionListOptions {
                offset: None,
                limit: Some(1),
            },
        )
        .await
        .unwrap();
        // The newest of the subtree, from the nested directory - and not "/elsewhere".
        assert_eq!(first.sessions.len(), 1);
        assert_eq!(first.sessions[0].session_id, "wv-b");
        assert_eq!(first.sessions[0].session_dir, "/repo/webview");
        assert_eq!(first.total, 3);
        assert!(first.has_more);
    }

    #[tokio::test]
    async fn paging_options_pass_straight_through() {
        let (_root, locations) = nested_fixture();
        let rest = get_nested_sessions_list(
            &locations,
            ROOT,
            SessionListOptions {
                offset: Some(1),
                limit: Some(20),
            },
        )
        .await
        .unwrap();
        let ids: Vec<_> = rest
            .sessions
            .iter()
            .map(|s| s.session_id.as_str())
            .collect();
        assert_eq!(ids, vec!["wv-a", "root-a"]);
        let dirs: Vec<_> = rest
            .sessions
            .iter()
            .map(|s| s.session_dir.as_str())
            .collect();
        assert_eq!(dirs, vec!["/repo/webview", "/repo"]);
        assert!(!rest.has_more);
    }
}
