//! The session list of one working directory: ordered cheaply, titled lazily, one page at a time.
//!
//! Ports `backend/src/core/features/getSessionsList.ts` and `getSessionsList.test.ts`.
//!
//! Two passes, because the two costs differ by orders of magnitude:
//!
//! 1. [`collect_sort_keys`] orders EVERY session of the directory without opening the
//!    transcripts. Ordering needs one value per session and it lives at the END of the file, so a
//!    small window there answers it: 259 files take about 47ms this way, against roughly 2.2
//!    seconds to settle every title. Ordering has to cover every session - a page is only the
//!    newest N if the newest N were found among all of them - which is why this step stays cheap.
//!    mtime would be cheaper still and is wrong: the CLI appends entries that are not
//!    conversation (file-history snapshots, queue operations), so the file moves when the
//!    conversation did not. Measured across 489 transcripts, 335 rank differently under mtime,
//!    one of them by 205 places.
//! 2. [`resolve_page`] settles titles for the requested page of the ordered list only, walking the
//!    order one batch at a time and stopping as soon as the page is full, so a screen of 20 opens
//!    20 transcripts instead of every one in the project.
//!
//! Claude's own transcripts and the conversations the ACP bridge recorded for a third-party
//! harness share one order: both use the same entry shape.

use super::extract_info::{extract_session_info, scan_tail, SessionInfo};
use super::locations::SessionLocations;
use super::title_overrides::{read_session_title_overrides, TitleOverrides};
use crate::time::millis_from_iso;
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::task::JoinSet;

/// Cap parallel reads so file descriptors and runtime slices stay bounded even when a project has
/// hundreds of session files.
pub const READ_CONCURRENCY: usize = 10;

/// One row of the list. `session_dir` is the working directory the session was recorded under: the
/// requested directory for a flat listing, and a directory below it once nested listings merge
/// several - every row carries it either way, so a caller never has to work out which request
/// produced which row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionListEntry {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    #[serde(rename = "sessionDir")]
    pub session_dir: String,
    #[serde(flatten)]
    pub info: SessionInfo,
    /// Set for a conversation that runs on a third-party harness; absent for Claude Code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
}

/// One page of sessions, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionListPage {
    pub sessions: Vec<SessionListEntry>,
    /// Counts every transcript in scope rather than the page, so a caller can say how much is left
    /// without asking for it.
    pub total: usize,
    pub has_more: bool,
    /// The `offset` that continues from this page.
    ///
    /// NOT the same as offset + sessions.len(): skipped sessions advance the walk without filling
    /// the page, so counting returned rows would ask for a range that overlaps what was already
    /// read.
    pub next_offset: usize,
}

impl SessionListPage {
    pub fn empty() -> Self {
        Self {
            sessions: Vec::new(),
            total: 0,
            has_more: false,
            next_offset: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionListOptions {
    /// How many entries to skip in the sorted order.
    pub offset: Option<usize>,
    /// How many sessions to return. `None` returns every one of them.
    pub limit: Option<usize>,
}

/// Enough about one session to place it in the order, without its title.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionSortKey {
    pub session_id: String,
    pub full_path: PathBuf,
    pub sessions_path: PathBuf,
    /// The working directory the session belongs to: the requested one for a flat listing, a
    /// nested one when directories are merged. It rides along here so a merged order can be built
    /// before any transcript is opened.
    pub session_dir: String,
    /// Milliseconds since the epoch; the sort runs on this.
    pub sorted_at: f64,
}

/// `items.map(f)` with at most `limit` calls in flight, results in the order of `items`.
pub(crate) async fn map_with_limit<T, R, F, Fut>(items: Vec<T>, limit: usize, f: F) -> Vec<R>
where
    T: Clone + Send + Sync + 'static,
    R: Send + 'static,
    F: Fn(T) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = R> + Send + 'static,
{
    let total = items.len();
    if total == 0 {
        return Vec::new();
    }
    let items = Arc::new(items);
    let next = Arc::new(AtomicUsize::new(0));
    let mut workers = JoinSet::new();
    for _ in 0..limit.clamp(1, total) {
        let (items, next, f) = (Arc::clone(&items), Arc::clone(&next), f.clone());
        workers.spawn(async move {
            let mut done = Vec::new();
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(index) else {
                    return done;
                };
                done.push((index, f(item.clone()).await));
            }
        });
    }
    let mut results: Vec<Option<R>> = (0..total).map(|_| None).collect();
    while let Some(joined) = workers.join_next().await {
        for (index, result) in joined.expect("a session listing worker panicked") {
            results[index] = Some(result);
        }
    }
    results.into_iter().flatten().collect()
}

fn millis_of(time: std::time::SystemTime) -> f64 {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64() * 1000.0,
        Err(before) => -before.duration().as_secs_f64() * 1000.0,
    }
}

/// Order a directory's sessions without opening the transcripts.
///
/// Claude's own transcripts, plus conversations the ACP bridge recorded for a third-party harness.
/// Both use the same entry shape, so one list orders them. `session_dir` is stamped on every key.
pub async fn collect_sort_keys(
    locations: &SessionLocations,
    working_dir: &str,
    session_dir: &str,
) -> io::Result<Vec<SessionSortKey>> {
    let dirs = [
        locations.claude_sessions_path(working_dir),
        locations.harness_sessions_path(working_dir),
    ];
    let mut keys = Vec::new();
    for dir in dirs {
        keys.extend(collect_sort_keys_in(&dir, session_dir).await?);
    }
    Ok(keys)
}

async fn collect_sort_keys_in(
    sessions_path: &Path,
    session_dir: &str,
) -> io::Result<Vec<SessionSortKey>> {
    tracing::debug!(path = %sessions_path.display(), "looking for sessions");
    if !tokio::fs::try_exists(sessions_path).await.unwrap_or(false) {
        tracing::debug!(path = %sessions_path.display(), "sessions dir not found");
        return Ok(Vec::new());
    }

    let mut names = Vec::new();
    let mut dir = tokio::fs::read_dir(sessions_path).await?;
    while let Some(entry) = dir.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".jsonl") {
            names.push(name);
        }
    }
    // A stable order for sessions that tie on time, whatever order the file system listed them in.
    names.sort();
    tracing::debug!(count = names.len(), "found .jsonl files");

    let sessions_path = sessions_path.to_owned();
    let session_dir = session_dir.to_owned();
    Ok(map_with_limit(names, READ_CONCURRENCY, move |name| {
        let (sessions_path, session_dir) = (sessions_path.clone(), session_dir.clone());
        async move {
            let session_id = name.strip_suffix(".jsonl").unwrap_or(&name).to_owned();
            let full_path = sessions_path.join(&name);
            let sorted_at = sorted_at(&full_path).await;
            SessionSortKey {
                session_id,
                full_path,
                sessions_path,
                session_dir,
                sorted_at,
            }
        }
    })
    .await)
}

/// The time a transcript sorts at: the last counted entry's timestamp, else the file's mtime, else
/// zero for a file that cannot be read at all.
async fn sorted_at(full_path: &Path) -> f64 {
    let Ok(tail) = scan_tail(full_path).await else {
        return 0.0;
    };
    if let Some(parsed) = tail.last_timestamp.as_deref().and_then(millis_from_iso) {
        return parsed as f64;
    }
    // No timestamped entry in the window: an empty or barely-started transcript. mtime is a poor
    // ordering signal in general but it is the only one such a file has, and it beats bunching
    // them all at zero.
    match tokio::fs::metadata(full_path)
        .await
        .and_then(|meta| meta.modified())
    {
        Ok(modified) => millis_of(modified),
        Err(_) => 0.0,
    }
}

/// Newest first. Equal times keep the order they were collected in.
pub fn sort_newest_first(keys: &mut [SessionSortKey]) {
    keys.sort_by(|a, b| b.sorted_at.total_cmp(&a.sorted_at));
}

struct Resolved {
    key: SessionSortKey,
    info: SessionInfo,
    harness: Option<String>,
}

/// Settle titles for one page of an already-ordered list.
///
/// Walks the order settling one batch at a time and stops as soon as the page is full. Sessions the
/// webview will not show (sidechains, and transcripts that never held a conversation) do not fill a
/// slot and the walk continues past them - 2.2% of transcripts in the measured set, which is why
/// skipping them needs nothing cleverer than reading one more.
pub async fn resolve_page(
    locations: &SessionLocations,
    sorted_keys: &[SessionSortKey],
    options: SessionListOptions,
) -> SessionListPage {
    let offset = options.offset.unwrap_or(0);
    let limit = options.limit;

    // One override file per directory, read once each rather than per session.
    let mut overrides_by_path: HashMap<PathBuf, TitleOverrides> = HashMap::new();

    let mut sessions: Vec<SessionListEntry> = Vec::new();
    let mut cursor = offset;

    while cursor < sorted_keys.len() {
        if limit.is_some_and(|limit| sessions.len() >= limit) {
            break;
        }

        let remaining = sorted_keys.len() - cursor;
        // Read exactly what the page still needs. Reading a fixed block instead would open
        // transcripts the page has no room for, which is the cost this whole function exists to
        // avoid. Skipped sessions leave the page short, so the loop simply comes back for however
        // many are still missing.
        let still_needed = limit.map_or(remaining, |limit| limit - sessions.len());
        let batch_size = still_needed.max(1).min(remaining);
        let batch = sorted_keys[cursor..cursor + batch_size].to_vec();
        cursor += batch.len();

        let harness_locations = locations.clone();
        let resolved = map_with_limit(batch, READ_CONCURRENCY, move |key| {
            let locations = harness_locations.clone();
            async move {
                let info = match extract_session_info(&key.full_path).await {
                    Ok(info) => info,
                    Err(error) => {
                        tracing::warn!(session = %key.session_id, %error, "failed to parse session file");
                        return None;
                    }
                };
                let harness = if locations.is_harness_sessions_path(&key.sessions_path) {
                    Some(locations.read_harness_of_transcript(&key.full_path).await)
                } else {
                    None
                };
                Some(Resolved { key, info, harness })
            }
        })
        .await;

        for Resolved {
            key,
            mut info,
            harness,
        } in resolved.into_iter().flatten()
        {
            // A sidechain (and a transcript that never held a conversation, which is reported the
            // same way) is not a row the list shows, so it must not use up a slot - a page of 20
            // that returned 19 rows would leave the caller unable to tell a short page from the end
            // of the list.
            if info.is_sidechain {
                continue;
            }
            if limit.is_some_and(|limit| sessions.len() >= limit) {
                break;
            }
            if !overrides_by_path.contains_key(&key.sessions_path) {
                let loaded = read_session_title_overrides(&key.sessions_path).await;
                overrides_by_path.insert(key.sessions_path.clone(), loaded);
            }
            if let Some(title) = overrides_by_path[&key.sessions_path].get(&key.session_id) {
                info.title.clone_from(title);
            }
            sessions.push(SessionListEntry {
                session_id: key.session_id,
                session_dir: key.session_dir,
                info,
                harness,
            });
        }
    }

    SessionListPage {
        sessions,
        total: sorted_keys.len(),
        has_more: cursor < sorted_keys.len(),
        next_offset: cursor,
    }
}

/// Which sessions a listing shows. It runs on the ordered keys, before the page is cut, so a page
/// is the newest N of what is shown and `total` counts only that (R5: a workspace's chats are
/// listed under the workspace and nowhere else). It never edits an entry.
pub type SessionFilter<'a> = &'a (dyn Fn(&SessionSortKey) -> bool + Send + Sync);

/// One page of the sessions recorded for `working_dir`, newest first. A directory that cannot be
/// read is an empty list, not a failure.
pub async fn get_sessions_list(
    locations: &SessionLocations,
    working_dir: &str,
    options: SessionListOptions,
) -> SessionListPage {
    get_sessions_list_where(locations, working_dir, options, &|_| true).await
}

/// [`get_sessions_list`] limited to the sessions `keep` accepts.
pub async fn get_sessions_list_where(
    locations: &SessionLocations,
    working_dir: &str,
    options: SessionListOptions,
    keep: SessionFilter<'_>,
) -> SessionListPage {
    tracing::debug!(working_dir, "getSessionsList");
    let mut keys = match collect_sort_keys(locations, working_dir, working_dir).await {
        Ok(keys) => keys,
        Err(error) => {
            tracing::error!(%error, "error reading sessions");
            return SessionListPage::empty();
        }
    };
    keys.retain(|key| keep(key));
    sort_newest_first(&mut keys);
    let page = resolve_page(locations, &keys, options).await;
    tracing::debug!(
        returned = page.sessions.len(),
        total = page.total,
        "returning sessions"
    );
    page
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use serde_json::json;

    /// A transcript the list can title and order: the first prompt and, `last` later, a reply.
    pub(crate) fn write_session(dir: &Path, id: &str, title: &str, last: &str) {
        let lines = [
            json!({
                "uuid": "u1", "parentUuid": null, "type": "user", "timestamp": "2025-01-01T00:00:00Z",
                "message": { "content": [{ "type": "text", "text": title }] },
            }),
            json!({
                "uuid": "a1", "parentUuid": "u1", "type": "assistant", "timestamp": last,
                "message": { "content": [{ "type": "text", "text": "reply" }] },
            }),
        ];
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(format!("{id}.jsonl")),
            lines.map(|l| l.to_string()).join("\n"),
        )
        .unwrap();
    }

    pub(crate) fn write_sidechain(dir: &Path, id: &str, last: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(format!("{id}.jsonl")),
            json!({
                "uuid": "u1", "parentUuid": null, "type": "user", "isSidechain": true,
                "timestamp": last, "message": { "content": "sidechain" },
            })
            .to_string(),
        )
        .unwrap();
    }

    pub(crate) fn locations(root: &tempfile::TempDir) -> SessionLocations {
        SessionLocations::new(
            root.path().join("claude"),
            &crate::paths::Paths::new(root.path().join("home")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;
    use crate::sessions::title_overrides::OVERRIDES_FILE;
    use serde_json::json;

    const WORKING_DIR: &str = "/test";

    struct Fixture {
        /// Keeps the temporary directory alive for the test.
        _root: tempfile::TempDir,
        locations: SessionLocations,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let locations = locations(&root);
            Self {
                _root: root,
                locations,
            }
        }

        fn claude_dir(&self) -> PathBuf {
            self.locations.claude_sessions_path(WORKING_DIR)
        }

        fn session(&self, id: &str, title: &str, last: &str) {
            write_session(&self.claude_dir(), id, title, last);
        }

        async fn list(&self, options: SessionListOptions) -> SessionListPage {
            get_sessions_list(&self.locations, WORKING_DIR, options).await
        }

        fn ids(page: &SessionListPage) -> Vec<&str> {
            page.sessions
                .iter()
                .map(|s| s.session_id.as_str())
                .collect()
        }
    }

    fn page(offset: Option<usize>, limit: Option<usize>) -> SessionListOptions {
        SessionListOptions { offset, limit }
    }

    #[tokio::test]
    async fn returns_an_empty_result_when_the_sessions_dir_does_not_exist() {
        let fixture = Fixture::new();
        assert_eq!(
            fixture.list(SessionListOptions::default()).await,
            SessionListPage::empty()
        );
    }

    #[tokio::test]
    async fn returns_sessions_sorted_by_last_timestamp_descending() {
        let fixture = Fixture::new();
        fixture.session("sess-1", "Old session", "2025-01-01T00:00:00Z");
        fixture.session("sess-2", "New session", "2025-01-02T00:00:00Z");
        let result = fixture.list(SessionListOptions::default()).await;
        assert_eq!(Fixture::ids(&result), vec!["sess-2", "sess-1"]);
        assert_eq!(result.sessions[0].info.title, "New session");
        assert_eq!(result.total, 2);
        assert!(!result.has_more);
    }

    #[tokio::test]
    async fn lists_harness_conversations_together_with_claude_ones_in_one_order() {
        let fixture = Fixture::new();
        fixture.session("cl-1", "Claude 1", "2025-01-01T00:00:00Z");
        fixture.session("cl-2", "Claude 2", "2025-01-03T00:00:00Z");
        let harness_dir = fixture.locations.harness_sessions_path(WORKING_DIR);
        write_session(
            &harness_dir,
            "oc-1",
            "OpenCode chat",
            "2025-01-02T00:00:00Z",
        );
        // The meta entry opens the transcript; the title is still the first prompt.
        let transcript = harness_dir.join("oc-1.jsonl");
        let meta = json!({ "type": "harness-session", "harness": "deepseek", "sessionId": "oc-1" });
        let body = std::fs::read_to_string(&transcript).unwrap();
        std::fs::write(&transcript, format!("{meta}\n{body}")).unwrap();

        let result = fixture.list(SessionListOptions::default()).await;
        assert_eq!(Fixture::ids(&result), vec!["cl-2", "oc-1", "cl-1"]);
        assert_eq!(result.sessions[1].info.title, "OpenCode chat");
        assert_eq!(result.sessions[1].harness.as_deref(), Some("deepseek"));
        assert_eq!(result.sessions[0].harness, None);
        let wire = serde_json::to_value(&result.sessions[0]).unwrap();
        assert!(wire.get("harness").is_none(), "absent for Claude Code");
    }

    #[tokio::test]
    async fn filters_only_jsonl_files() {
        let fixture = Fixture::new();
        fixture.session("sess-1", "Only", "2025-01-01T00:00:00Z");
        std::fs::write(fixture.claude_dir().join("readme.txt"), "x").unwrap();
        std::fs::write(fixture.claude_dir().join("data.json"), "{}").unwrap();
        let result = fixture.list(SessionListOptions::default()).await;
        assert_eq!(Fixture::ids(&result), vec!["sess-1"]);
        assert_eq!(result.total, 1);
    }

    #[tokio::test]
    async fn skips_sessions_that_fail_to_parse() {
        let fixture = Fixture::new();
        fixture.session("good", "Good", "2025-01-02T00:00:00Z");
        // A transcript that cannot be opened as a file: it is listed in the order and skipped at
        // titling.
        std::fs::create_dir_all(fixture.claude_dir().join("bad.jsonl")).unwrap();
        let result = fixture.list(SessionListOptions::default()).await;
        assert_eq!(Fixture::ids(&result), vec!["good"]);
        assert_eq!(result.sessions[0].info.title, "Good");
    }

    #[tokio::test]
    async fn overrides_the_title_with_a_stored_override_when_one_exists() {
        let fixture = Fixture::new();
        fixture.session("sess-1", "Original 1", "2025-01-02T00:00:00Z");
        fixture.session("sess-2", "Original 2", "2025-01-01T00:00:00Z");
        std::fs::write(
            fixture.claude_dir().join(OVERRIDES_FILE),
            json!({ "sess-1": "Renamed 1", "other-session": "Irrelevant" }).to_string(),
        )
        .unwrap();
        let result = fixture.list(SessionListOptions::default()).await;
        let title = |id: &str| {
            result
                .sessions
                .iter()
                .find(|s| s.session_id == id)
                .unwrap()
                .info
                .title
                .clone()
        };
        assert_eq!(title("sess-1"), "Renamed 1");
        assert_eq!(title("sess-2"), "Original 2");
    }

    #[tokio::test]
    async fn states_the_directory_each_session_belongs_to() {
        let fixture = Fixture::new();
        fixture.session("sess-1", "T", "2025-01-01T00:00:00Z");
        let result = fixture.list(SessionListOptions::default()).await;
        assert_eq!(result.sessions[0].session_dir, WORKING_DIR);
    }

    #[tokio::test]
    async fn rows_keep_the_wire_field_names_and_order() {
        let fixture = Fixture::new();
        fixture.session("sess-1", "T", "2025-01-01T00:00:00Z");
        let result = fixture.list(SessionListOptions::default()).await;
        let wire = serde_json::to_string(&result.sessions[0]).unwrap();
        assert_eq!(
            wire,
            r#"{"sessionId":"sess-1","sessionDir":"/test","title":"T","lastTimestamp":"2025-01-01T00:00:00Z","createdAt":"2025-01-01T00:00:00Z","messageCount":null,"isSidechain":false}"#
        );
    }

    mod paging {
        use super::*;

        fn five() -> Fixture {
            let fixture = Fixture::new();
            for (id, day) in [("a", 5), ("b", 4), ("c", 3), ("d", 2), ("e", 1)] {
                fixture.session(id, id, &format!("2025-01-0{day}T00:00:00Z"));
            }
            fixture
        }

        #[tokio::test]
        async fn returns_every_session_when_no_limit_is_given() {
            let result = five().list(SessionListOptions::default()).await;
            assert_eq!(Fixture::ids(&result), vec!["a", "b", "c", "d", "e"]);
            assert!(!result.has_more);
        }

        #[tokio::test]
        async fn returns_only_the_newest_page_and_reports_that_more_remain() {
            let result = five().list(page(None, Some(2))).await;
            assert_eq!(Fixture::ids(&result), vec!["a", "b"]);
            assert_eq!(result.total, 5);
            assert!(result.has_more);
        }

        #[tokio::test]
        async fn continues_from_the_offset_on_the_next_page() {
            let result = five().list(page(Some(2), Some(2))).await;
            assert_eq!(Fixture::ids(&result), vec!["c", "d"]);
            assert!(result.has_more);
        }

        #[tokio::test]
        async fn reports_no_more_remaining_once_the_last_page_is_served() {
            let result = five().list(page(Some(4), Some(2))).await;
            assert_eq!(Fixture::ids(&result), vec!["e"]);
            assert!(!result.has_more);
        }

        // A page of 20 that came back with 19 rows would be indistinguishable from the end of the
        // list, so a skipped session must not consume a slot.
        #[tokio::test]
        async fn reads_past_a_sidechain_rather_than_letting_it_use_up_a_slot() {
            let fixture = five();
            write_sidechain(&fixture.claude_dir(), "b", "2025-01-04T00:00:00Z");
            let result = fixture.list(page(None, Some(2))).await;
            assert_eq!(Fixture::ids(&result), vec!["a", "c"]);
            assert!(result.has_more);
        }

        // Counting returned rows would overlap the skipped ones, re-reading them on the next page.
        // The walk's own position is the only correct continuation.
        #[tokio::test]
        async fn continues_from_where_the_walk_stopped_not_from_the_number_of_rows_returned() {
            let fixture = five();
            write_sidechain(&fixture.claude_dir(), "b", "2025-01-04T00:00:00Z");
            let first = fixture.list(page(None, Some(2))).await;
            assert_eq!(Fixture::ids(&first), vec!["a", "c"]);
            assert_eq!(first.next_offset, 3);

            let second = fixture.list(page(Some(first.next_offset), Some(2))).await;
            assert_eq!(Fixture::ids(&second), vec!["d", "e"]);
            assert!(!second.has_more);
        }

        // The whole point of paging is that the files past the page stay closed: a page with no
        // skipped sessions walks exactly as far as it is long.
        #[tokio::test]
        async fn does_not_walk_beyond_the_requested_page() {
            let result = five().list(page(None, Some(2))).await;
            assert_eq!(result.next_offset, 2);
        }

        // Ordering has to see every session, or the "newest N" is only the newest N of whatever
        // subset happened to be examined.
        #[tokio::test]
        async fn orders_across_every_session_before_cutting_the_page() {
            let fixture = Fixture::new();
            // Written oldest-last so neither file-system order nor name order is the time order.
            for (id, day) in [("m", 3), ("z", 1), ("a", 2), ("n", 5), ("b", 4)] {
                fixture.session(id, id, &format!("2025-01-0{day}T00:00:00Z"));
            }
            let result = fixture.list(page(None, Some(1))).await;
            assert_eq!(Fixture::ids(&result), vec!["n"]);
            assert_eq!(result.total, 5);
        }

        #[tokio::test]
        async fn an_offset_past_the_end_is_an_empty_last_page() {
            let result = five().list(page(Some(9), Some(2))).await;
            assert!(result.sessions.is_empty());
            assert!(!result.has_more);
            assert_eq!(result.next_offset, 9);
        }
    }

    #[tokio::test]
    async fn a_transcript_with_no_timestamped_entry_sorts_by_its_modification_time() {
        let fixture = Fixture::new();
        fixture.session("dated", "Dated", "2025-01-01T00:00:00Z");
        // Nothing in it carries a timestamp, so only the file's mtime (now) can place it.
        std::fs::write(
            fixture.claude_dir().join("fresh.jsonl"),
            json!({ "type": "user", "uuid": "u", "message": { "content": "Fresh" } }).to_string(),
        )
        .unwrap();
        let result = fixture.list(SessionListOptions::default()).await;
        assert_eq!(Fixture::ids(&result), vec!["fresh", "dated"]);
    }

    #[tokio::test]
    async fn map_with_limit_keeps_the_order_of_its_items() {
        let items: Vec<u64> = (0..25).collect();
        let doubled = map_with_limit(items, 4, |n| async move {
            tokio::task::yield_now().await;
            n * 2
        })
        .await;
        assert_eq!(doubled, (0..25).map(|n| n * 2).collect::<Vec<_>>());
        assert!(map_with_limit(Vec::<u64>::new(), 4, |n| async move { n })
            .await
            .is_empty());
    }
}
