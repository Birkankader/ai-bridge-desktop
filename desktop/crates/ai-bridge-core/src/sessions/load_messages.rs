//! A session's messages, paged: what `LOAD_SESSION` and `LOAD_OLDER_MESSAGES` answer with.
//!
//! Ports `backend/src/core/features/loadSessionMessages.ts` and `loadSessionMessages.test.ts`.
//!
//! Building the paged view is O(entire session): read + parse the whole JSONL, read every subagent
//! progress file, then run the active-chain filter over the full history. Doing that on *every*
//! "load older" page would turn scrolling up through a huge session into repeated full-file work
//! just to return a ~50-message slice (issue #8). So [`SessionHistory`] keeps the fully parsed,
//! subagent-injected, active-chain-filtered array per session file in a
//! [`SessionHistoryCache`], valid for as long as the file versions it was built from are
//! unchanged; a page is then a slice of that one array.
//!
//! Every entry reaches the caller as the CLI wrote it (CLAUDE.md "Original Data Preservation").
//! Paging is the one narrowing allowed: the remaining range is always reachable through
//! `beforeUuid`, and `hasMore` says whether there is more.
//!
//! What is *not* ported here: the wrapper that read the working directory's Claude config dir
//! (`getProjectSessionsPath`) - the caller passes [`SessionLocations`], built for the request.

use super::active_chain::filter_active_chain;
use super::file_version::FileVersion;
use super::history_cache::{History, LoadError, Loaded, SessionHistoryCache};
use super::input_mode::input_mode_for_cli_flag;
use super::js::{is_js_whitespace, str_field};
use super::locations::SessionLocations;
use super::read_jsonl::read_jsonl_entries;
use async_trait::async_trait;
use serde_json::{Map, Value};
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

/// How many messages a page carries when the request does not say.
pub const DEFAULT_PAGE_SIZE: usize = 50;

/// One page of a session's active chain.
#[derive(Debug, Clone)]
pub struct PaginatedSessionMessages {
    /// Missing on disk, not merely outside a paged session listing.
    pub not_found: bool,
    pub has_more: bool,
    pub oldest_uuid: Option<String>,
    pub total: usize,
    /// The complete active chain (not just the returned page). Kept backend-side for
    /// whole-transcript work like workflow reconstruction, which must see tool_use / tool_result
    /// entries older than the page. Never forwarded to the webview.
    pub active_chain: History,
    /// The permission mode the CLI was last known to be running under, found within the returned
    /// (newest) page only - or `None` if the page carries none. Only set when this is the newest
    /// page (no `beforeUuid`): an older page says nothing about the session's CURRENT mode. See
    /// [`find_last_reported_mode_in_page`] for why the search is bounded to one page rather than
    /// the whole session.
    pub last_reported_mode: Option<String>,
    /// Where the page sits in `active_chain`.
    page: Range<usize>,
}

impl PaginatedSessionMessages {
    /// The page, entries exactly as in the transcript.
    pub fn messages(&self) -> &[Value] {
        &self.active_chain[self.page.clone()]
    }

    fn not_found() -> Self {
        Self {
            not_found: true,
            has_more: false,
            oldest_uuid: None,
            total: 0,
            active_chain: Arc::new(Vec::new()),
            last_reported_mode: None,
            page: 0..0,
        }
    }
}

/// How transcripts are read. The filesystem in the app; a double in the tests that count reads or
/// make them fail.
#[async_trait]
pub trait EntryReader: Send + Sync {
    async fn read_entries(&self, path: &Path) -> io::Result<Vec<Value>>;
}

/// [`read_jsonl_entries`] on the real filesystem.
pub struct FsEntryReader;

#[async_trait]
impl EntryReader for FsEntryReader {
    async fn read_entries(&self, path: &Path) -> io::Result<Vec<Value>> {
        read_jsonl_entries(path).await
    }
}

fn is_task_tool_use(block: &Value) -> bool {
    block.get("type").and_then(Value::as_str) == Some("tool_use")
        && matches!(
            block.get("name").and_then(Value::as_str),
            Some("Task" | "Agent")
        )
}

fn content_blocks(message: &Value) -> Option<&Vec<Value>> {
    message.get("message")?.get("content")?.as_array()
}

/// `/agentId:\s*([a-f0-9]+)/`, first match.
fn find_agent_id(text: &str) -> Option<&str> {
    const MARKER: &str = "agentId:";
    let mut rest = text;
    while let Some(at) = rest.find(MARKER) {
        let after = &rest[at + MARKER.len()..];
        let digits = after.trim_start_matches(is_js_whitespace);
        let end = digits
            .bytes()
            .take_while(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            .count();
        if end > 0 {
            return Some(&digits[..end]);
        }
        rest = after;
    }
    None
}

/// The text of a `tool_result` block's content: a string as is, or its text items joined.
fn tool_result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect(),
        _ => String::new(),
    }
}

/// Task tool_use id -> agentId, from the main session's messages, in the order they were found.
fn extract_task_agent_mappings(messages: &[Value]) -> Vec<(String, String)> {
    // First pass: collect all Task tool_use ids from assistant messages.
    let mut task_ids: Vec<&str> = Vec::new();
    for message in messages {
        if str_field(message, "type") != Some("assistant") {
            continue;
        }
        for block in content_blocks(message).into_iter().flatten() {
            if let Some(id) = is_task_tool_use(block)
                .then(|| str_field(block, "id"))
                .flatten()
            {
                task_ids.push(id);
            }
        }
    }

    // Second pass: find tool_result blocks for those ids and extract the agentId.
    let mut mappings: Vec<(String, String)> = Vec::new();
    for message in messages {
        if str_field(message, "type") != Some("user") {
            continue;
        }
        for block in content_blocks(message).into_iter().flatten() {
            if str_field(block, "type") != Some("tool_result") {
                continue;
            }
            let Some(tool_use_id) =
                str_field(block, "tool_use_id").filter(|id| task_ids.contains(id))
            else {
                continue;
            };
            let text = tool_result_text(block.get("content"));
            let Some(agent_id) = find_agent_id(&text) else {
                continue;
            };
            match mappings.iter_mut().find(|(id, _)| id == tool_use_id) {
                Some(existing) => existing.1 = agent_id.to_owned(),
                None => mappings.push((tool_use_id.to_owned(), agent_id.to_owned())),
            }
        }
    }
    mappings
}

fn put_if_present(into: &mut Map<String, Value>, key: &str, from: &Value) {
    if let Some(value) = from.get(key) {
        into.insert(key.to_owned(), value.clone());
    }
}

/// A subagent's entries as the synthetic `progress` entries the webview renders under the Task call
/// that started it.
fn subagent_progress_entries(
    entries: &[Value],
    task_tool_use_id: &str,
    agent_id: &str,
) -> Vec<Value> {
    entries
        .iter()
        .filter_map(|entry| {
            let kind = str_field(entry, "type").filter(|k| matches!(*k, "assistant" | "user"))?;
            let mut message = Map::new();
            message.insert("type".into(), kind.into());
            put_if_present(&mut message, "message", entry);
            put_if_present(&mut message, "uuid", entry);
            put_if_present(&mut message, "timestamp", entry);

            let mut data = Map::new();
            data.insert("type".into(), "agent_progress".into());
            data.insert("agentId".into(), agent_id.into());
            data.insert("message".into(), Value::Object(message));

            let mut synthetic = Map::new();
            synthetic.insert("type".into(), "progress".into());
            synthetic.insert("parentToolUseID".into(), task_tool_use_id.into());
            put_if_present(&mut synthetic, "uuid", entry);
            put_if_present(&mut synthetic, "parentUuid", entry);
            put_if_present(&mut synthetic, "timestamp", entry);
            synthetic.insert("data".into(), Value::Object(data));
            Some(Value::Object(synthetic))
        })
        .collect()
}

/// Move a page-start index toward older entries until it lands on a uuid-bearing message (or index
/// 0). Leading progress/summary entries (which have no uuid) belong to this page, not the next
/// older one: keeping them here makes the paging cursor - the first entry's uuid - the exact page
/// boundary, so the following "load older" page starts right before it with no overlap. Otherwise
/// those uuid-less entries get re-sent on the next page and duplicate in the UI, since the client
/// can only dedupe by uuid.
fn snap_start_to_uuid(chain: &[Value], start: usize) -> usize {
    let mut i = start;
    while i > 0
        && chain
            .get(i)
            .and_then(|m| m.get("uuid"))
            .and_then(Value::as_str)
            .is_none()
    {
        i -= 1;
    }
    i
}

/// The permission mode the CLI was last running under, read from the newest page of messages only
/// - never by scanning further back into the session.
///
/// Every `user` entry the CLI actually processed as a prompt carries the mode it was applied under
/// (`permissionMode`, in the CLI's own flag vocabulary - see [`input_mode_for_cli_flag`]). A
/// `user`-typed entry WITHOUT that field is a tool result being fed back to the CLI, not a prompt -
/// it never had a mode and is skipped, not treated as "unknown". The most recent entry that does
/// carry the field is the session's current mode as of reload.
///
/// Bounded to one page on purpose: walking further back to find a mode would mean reading and
/// parsing session history the reload does not otherwise need, and that cost grows with session
/// age with no upper bound. If nothing in the newest page carries the field at all, that is
/// treated as "too far back to look" and the caller falls back to the configured default rather
/// than paying for a deeper scan.
///
/// The most recent entry that DOES carry the field decides the answer outright - if its flag is
/// unrecognized, this returns `None` rather than falling through to an OLDER, recognized flag.
/// Skipping past it would risk reporting a mode the session has since moved away from as if it were
/// current; "unknown" must not silently resolve to a stale guess.
pub fn find_last_reported_mode_in_page(page: &[Value]) -> Option<String> {
    for entry in page.iter().rev() {
        if str_field(entry, "type") != Some("user") {
            continue;
        }
        let Some(flag) = entry.get("permissionMode") else {
            continue; // tool-result entry, not a prompt - no mode to read
        };
        return flag
            .as_str()
            .and_then(input_mode_for_cli_flag)
            .map(str::to_owned);
    }
    None
}

/// What `stat`ing a session's files says about the history built from them.
struct Fingerprint {
    text: String,
    has_subagents: bool,
    /// False when the set of files could not be listed or read completely, so a snapshot built from
    /// them could not be trusted to match the text.
    cacheable: bool,
}

/// The parsed histories of recent sessions, and the reader that fills them.
pub struct SessionHistory {
    cache: SessionHistoryCache,
    reader: Arc<dyn EntryReader>,
}

impl Default for SessionHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionHistory {
    pub fn new() -> Self {
        Self::with_parts(Arc::new(FsEntryReader), SessionHistoryCache::default())
    }

    pub fn with_parts(reader: Arc<dyn EntryReader>, cache: SessionHistoryCache) -> Self {
        Self { cache, reader }
    }

    pub fn cache(&self) -> &SessionHistoryCache {
        &self.cache
    }

    /// The main file's version and every subagent file's. A directory mtime alone misses appends
    /// to existing files, so each file is looked at.
    async fn read_fingerprint(
        &self,
        session_file: &Path,
        subagents_dir: &Path,
    ) -> io::Result<Fingerprint> {
        let main = tokio::fs::metadata(session_file).await?;
        let mut parts = vec![FileVersion::of(&main).text()];
        let mut names = Vec::new();
        match tokio::fs::read_dir(subagents_dir).await {
            Err(error) => {
                let missing = error.kind() == io::ErrorKind::NotFound;
                return Ok(Fingerprint {
                    text: parts.join(";"),
                    has_subagents: !missing,
                    cacheable: missing,
                });
            }
            Ok(mut dir) => {
                while let Some(entry) = dir.next_entry().await.ok().flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with("agent-") && name.ends_with(".jsonl") {
                        names.push(name);
                    }
                }
            }
        }
        names.sort();
        // Sequential metadata reads avoid an unbounded fan-out for large agent trees.
        for name in &names {
            match tokio::fs::metadata(subagents_dir.join(name)).await {
                Ok(meta) => parts.push(format!("{name}|{}", FileVersion::of(&meta).text())),
                // Preserve the main history even if an agent file disappears mid-scan.
                Err(_) => {
                    return Ok(Fingerprint {
                        text: parts.join(";"),
                        has_subagents: true,
                        cacheable: false,
                    })
                }
            }
        }
        Ok(Fingerprint {
            text: parts.join(";"),
            has_subagents: !names.is_empty(),
            cacheable: true,
        })
    }

    /// Read the main JSONL, inject subagent progress entries, and apply active-chain filtering.
    /// This is the expensive path the cache exists to avoid repeating. The flag says whether every
    /// subagent file that was needed could be read.
    async fn compute_active_chain(
        &self,
        session_file: &Path,
        subagents_dir: &Path,
        has_subagents: bool,
    ) -> io::Result<(Vec<Value>, bool)> {
        let mut all = self.reader.read_entries(session_file).await?;
        let mut cacheable = true;

        if has_subagents {
            let mappings = extract_task_agent_mappings(&all);
            if !mappings.is_empty() {
                // tool_use id -> index of the assistant message holding that Task tool_use.
                let mut assistant_index: std::collections::HashMap<&str, usize> =
                    std::collections::HashMap::new();
                for (index, message) in all.iter().enumerate() {
                    if str_field(message, "type") != Some("assistant") {
                        continue;
                    }
                    for block in content_blocks(message).into_iter().flatten() {
                        let id = is_task_tool_use(block)
                            .then(|| str_field(block, "id"))
                            .flatten();
                        if let Some(id) =
                            id.filter(|id| mappings.iter().any(|(mapped, _)| mapped == id))
                        {
                            assistant_index.insert(id, index);
                        }
                    }
                }

                // Collect (insert after, entries), then splice in reverse order so earlier
                // insertions do not shift later indices.
                let mut insertions: Vec<(usize, Vec<Value>)> = Vec::new();
                for (tool_use_id, agent_id) in &mappings {
                    let Some(&after) = assistant_index.get(tool_use_id.as_str()) else {
                        continue;
                    };
                    let file = subagents_dir.join(format!("agent-{agent_id}.jsonl"));
                    match self.reader.read_entries(&file).await {
                        Ok(entries) => {
                            let synthetic =
                                subagent_progress_entries(&entries, tool_use_id, agent_id);
                            if !synthetic.is_empty() {
                                insertions.push((after, synthetic));
                            }
                        }
                        // Subagent file missing or unreadable - skip gracefully.
                        Err(_) => cacheable = false,
                    }
                }
                insertions.sort_by(|a, b| b.0.cmp(&a.0));
                for (after, entries) in insertions {
                    all.splice(after + 1..after + 1, entries);
                }
            }
        }

        // Apply active chain filtering on the complete history.
        Ok((filter_active_chain(all), cacheable))
    }

    /// The active-chain snapshot for a session: from the cache when the on-disk fingerprint is
    /// unchanged, otherwise recomputed and re-cached.
    async fn active_chain_of(
        &self,
        session_file: &Path,
        sessions_path: &Path,
        session_id: &str,
    ) -> Result<History, LoadError> {
        let key = session_file.to_string_lossy().into_owned();
        let subagents_dir = sessions_path.join(session_id).join("subagents");
        let version = match self.read_fingerprint(session_file, &subagents_dir).await {
            Ok(version) => version,
            Err(error) => {
                self.cache.invalidate(&key);
                return Err(Arc::new(error));
            }
        };
        if !version.cacheable {
            self.cache.invalidate(&key);
        }
        self.cache
            .get_or_load(&key, &version.text, || async {
                let (chain, loaded_whole) = self
                    .compute_active_chain(session_file, &subagents_dir, version.has_subagents)
                    .await?;
                // Appends/replacements during the read must not be stored under an older
                // fingerprint. The data is returned intact; the next request re-reads it.
                let cacheable = loaded_whole
                    && version.cacheable
                    && self
                        .read_fingerprint(session_file, &subagents_dir)
                        .await
                        .is_ok_and(|after| after.cacheable && after.text == version.text);
                Ok(Loaded {
                    value: chain,
                    cacheable,
                })
            })
            .await
    }

    /// A session's complete active chain, served from the same fingerprinted cache the paged loader
    /// uses.
    ///
    /// For callers that need the whole transcript rather than a page - the prompt history is the
    /// first - so they reuse the parse + subagent-injection + active-chain work
    /// [`Self::load_session_messages`] has already done for this session file instead of repeating
    /// it. Empty when the session file cannot be read (prompt history is best-effort;
    /// `load_session_messages` fails instead).
    pub async fn load_active_chain(
        &self,
        locations: &SessionLocations,
        working_dir: &str,
        session_id: &str,
    ) -> History {
        // Claude's transcript, or the ACP bridge's record of a harness conversation.
        let resolved = locations
            .resolve_session_file(working_dir, session_id)
            .await;
        match self
            .active_chain_of(&resolved.file, &resolved.dir, session_id)
            .await
        {
            Ok(chain) => chain,
            Err(error) => {
                tracing::error!(%error, "error loading active chain");
                Arc::new(Vec::new())
            }
        }
    }

    /// One page of a session's messages: the newest, or the one before `before_uuid`.
    ///
    /// `Err` is any failure to read the transcript other than it not being there. Reporting such a
    /// failure as an empty history would show the user a blank conversation that looks real, and a
    /// later save could build on that; "the transcript is not there" is an answer (`not_found`).
    pub async fn load_session_messages(
        &self,
        locations: &SessionLocations,
        working_dir: &str,
        session_id: &str,
        before_uuid: Option<&str>,
        limit: Option<usize>,
    ) -> Result<PaginatedSessionMessages, LoadError> {
        // Claude's transcript, or the ACP bridge's record of a harness conversation.
        let resolved = locations
            .resolve_session_file(working_dir, session_id)
            .await;
        let chain = match self
            .active_chain_of(&resolved.file, &resolved.dir, session_id)
            .await
        {
            Ok(chain) => chain,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(PaginatedSessionMessages::not_found())
            }
            Err(error) => {
                tracing::error!(%error, "error loading session");
                return Err(error);
            }
        };

        let total = chain.len();
        let page_size = limit.unwrap_or(DEFAULT_PAGE_SIZE);
        // The latest (newest) page - shared by the no-cursor case and the cursor-miss fallback.
        let latest_start = snap_start_to_uuid(&chain, total.saturating_sub(page_size));

        let cursor = before_uuid.filter(|uuid| !uuid.is_empty());
        let (page, has_more) = match cursor {
            Some(cursor) => {
                match chain
                    .iter()
                    .position(|m| str_field(m, "uuid") == Some(cursor))
                {
                    // Older messages: the indices before the cursor.
                    Some(index) => {
                        let start = snap_start_to_uuid(&chain, index.saturating_sub(page_size));
                        (start..index, start > 0)
                    }
                    // Issue #6: the cursor uuid is not in the active chain. This can happen if the
                    // chain was recomputed and the client's cursor now points at a filtered or
                    // non-existent entry. Returning an empty page with has_more=false would
                    // permanently strand ALL older history. Instead, fall back to the latest page:
                    // its oldest uuid is a real chain uuid, so the client's next "load older"
                    // locates the cursor and paging self-heals. The client dedupes by uuid, so any
                    // overlap with what it already has is harmless.
                    None => {
                        tracing::warn!(
                            before_uuid = cursor,
                            "cursor uuid not found in active chain; returning latest page to avoid stranding history"
                        );
                        (latest_start..total, latest_start > 0)
                    }
                }
            }
            None => (latest_start..total, latest_start > 0),
        };

        // The paging cursor must be a real message uuid. The first sliced entry can be a
        // progress/summary record without a uuid - using it would yield no cursor, which stalls
        // "load older" (the client guards on a falsy cursor). Pick the oldest entry that actually
        // has a uuid.
        let oldest_uuid = chain[page.clone()]
            .iter()
            .find_map(|m| str_field(m, "uuid"))
            .map(str::to_owned);

        // Only the newest page (no cursor) describes the session's CURRENT mode - an older "load
        // older" page is history, not "what mode is this session in now".
        let last_reported_mode = if cursor.is_some() {
            None
        } else {
            find_last_reported_mode_in_page(&chain[page.clone()])
        };

        Ok(PaginatedSessionMessages {
            not_found: false,
            has_more,
            oldest_uuid,
            total,
            active_chain: chain,
            last_reported_mode,
            page,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use tokio::sync::Notify;

    /// The real reader, plus a count of reads and the means to fail or hold the next one.
    #[derive(Default)]
    struct TestReader {
        reads: Mutex<Vec<PathBuf>>,
        held: Mutex<VecDeque<Arc<Notify>>>,
        failures: Mutex<VecDeque<io::Error>>,
    }

    impl TestReader {
        fn count(&self) -> usize {
            self.reads.lock().unwrap().len()
        }

        fn clear(&self) {
            self.reads.lock().unwrap().clear();
        }

        fn files_read(&self) -> Vec<PathBuf> {
            self.reads.lock().unwrap().clone()
        }

        /// The next read waits for the returned gate.
        fn hold_next(&self) -> Arc<Notify> {
            let gate = Arc::new(Notify::new());
            self.held.lock().unwrap().push_back(Arc::clone(&gate));
            gate
        }

        fn fail_next(&self, error: io::Error) {
            self.failures.lock().unwrap().push_back(error);
        }
    }

    #[async_trait]
    impl EntryReader for TestReader {
        async fn read_entries(&self, path: &Path) -> io::Result<Vec<Value>> {
            self.reads.lock().unwrap().push(path.to_owned());
            let gate = self.held.lock().unwrap().pop_front();
            if let Some(gate) = gate {
                gate.notified().await;
            }
            let failure = self.failures.lock().unwrap().pop_front();
            if let Some(failure) = failure {
                return Err(failure);
            }
            read_jsonl_entries(path).await
        }
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        locations: SessionLocations,
        reader: Arc<TestReader>,
        history: Arc<SessionHistory>,
        sessions: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let locations = SessionLocations::new(
                dir.path().join("claude"),
                &crate::paths::Paths::new(dir.path().join("home")),
            );
            let reader = Arc::new(TestReader::default());
            let history = Arc::new(SessionHistory::with_parts(
                reader.clone(),
                SessionHistoryCache::default(),
            ));
            let sessions = locations.claude_sessions_path("/work");
            std::fs::create_dir_all(&sessions).unwrap();
            Self {
                _dir: dir,
                locations,
                reader,
                history,
                sessions,
            }
        }

        fn write(&self, session_id: &str, lines: &[Value]) {
            let text: Vec<String> = lines.iter().map(Value::to_string).collect();
            self.write_raw(session_id, &text);
        }

        fn write_raw(&self, session_id: &str, lines: &[String]) {
            std::fs::write(
                self.sessions.join(format!("{session_id}.jsonl")),
                lines.join("\n"),
            )
            .unwrap();
        }

        async fn load(
            &self,
            session_id: &str,
            before: Option<&str>,
            limit: Option<usize>,
        ) -> Result<PaginatedSessionMessages, LoadError> {
            self.history
                .load_session_messages(&self.locations, "/work", session_id, before, limit)
                .await
        }

        async fn page(
            &self,
            session_id: &str,
            before: Option<&str>,
            limit: Option<usize>,
        ) -> PaginatedSessionMessages {
            self.load(session_id, before, limit).await.unwrap()
        }

        /// The work runs on the blocking pool, so this waits in real time: until the first read has
        /// started (and is held), then long enough for the other requests to reach the cache and
        /// wait on that one read.
        async fn first_read_started_and_others_joined(&self) {
            for _ in 0..400 {
                if self.reader.count() > 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }

        async fn chain(&self, session_id: &str) -> History {
            self.history
                .load_active_chain(&self.locations, "/work", session_id)
                .await
        }
    }

    fn uuids(messages: &[Value]) -> Vec<&str> {
        messages
            .iter()
            .map(|m| str_field(m, "uuid").or(str_field(m, "type")).unwrap_or("?"))
            .collect()
    }

    fn four_turns() -> Vec<Value> {
        vec![
            json!({ "type": "user", "uuid": "u1" }),
            json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
            json!({ "type": "user", "uuid": "u2", "parentUuid": "a1" }),
            json!({ "type": "assistant", "uuid": "a2", "parentUuid": "u2" }),
        ]
    }

    #[tokio::test]
    async fn loads_and_parses_jsonl_messages() {
        let fixture = Fixture::new();
        fixture.write(
            "sess-1",
            &[
                json!({ "type": "user", "uuid": "u1", "message": { "content": "Hello" } }),
                json!({ "type": "assistant", "uuid": "u2", "message": { "content": "Hi" } }),
            ],
        );
        let result = fixture.page("sess-1", None, None).await;
        assert_eq!(result.messages().len(), 2);
        assert_eq!(result.messages()[0]["type"], "user");
        assert_eq!(result.messages()[1]["type"], "assistant");
        assert!(!result.not_found);
    }

    #[tokio::test]
    async fn skips_invalid_json_lines() {
        let fixture = Fixture::new();
        fixture.write_raw(
            "sess-1",
            &[
                "invalid json".into(),
                json!({ "type": "user", "uuid": "u1" }).to_string(),
                "{broken".into(),
            ],
        );
        assert_eq!(fixture.page("sess-1", None, None).await.messages().len(), 1);
    }

    #[tokio::test]
    async fn reports_not_found_with_an_empty_page_when_the_session_file_does_not_exist() {
        let fixture = Fixture::new();
        let result = fixture.page("nonexistent", None, None).await;
        assert!(result.messages().is_empty());
        assert!(result.not_found);
        assert!(!result.has_more);
        assert_eq!(result.total, 0);
        assert_eq!(result.oldest_uuid, None);
        assert_eq!(result.last_reported_mode, None);
    }

    #[tokio::test]
    async fn fails_with_the_read_error_when_the_transcript_cannot_be_read() {
        let fixture = Fixture::new();
        fixture.write("sess-denied", &[json!({ "type": "user", "uuid": "u1" })]);
        fixture.reader.fail_next(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "permission denied",
        ));
        let error = fixture.load("sess-denied", None, None).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(error.to_string(), "permission denied");
    }

    #[tokio::test]
    async fn a_transcript_that_is_a_directory_is_a_failure_not_an_empty_history() {
        let fixture = Fixture::new();
        std::fs::create_dir_all(fixture.sessions.join("sess-dir.jsonl")).unwrap();
        let error = fixture.load("sess-dir", None, None).await.unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::NotFound);
    }

    #[tokio::test]
    async fn keeps_load_active_chain_lenient_an_unreadable_transcript_is_an_empty_chain() {
        let fixture = Fixture::new();
        fixture.write(
            "sess-denied-chain",
            &[json!({ "type": "user", "uuid": "u1" })],
        );
        fixture.reader.fail_next(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "permission denied",
        ));
        assert!(fixture.chain("sess-denied-chain").await.is_empty());
    }

    #[tokio::test]
    async fn passes_through_all_jsonl_entry_types_without_filtering() {
        let fixture = Fixture::new();
        fixture.write(
            "sess-1",
            &[
                json!({ "type": "user", "uuid": "u1" }),
                json!({ "type": "assistant", "uuid": "u2" }),
                json!({ "type": "summary", "leafUuid": "u2", "summary": "test" }),
                json!({ "type": "system", "uuid": "u3" }),
                json!({ "type": "progress", "uuid": "u4" }),
            ],
        );
        assert_eq!(fixture.page("sess-1", None, None).await.messages().len(), 5);
    }

    #[tokio::test]
    async fn skips_empty_lines() {
        let fixture = Fixture::new();
        fixture.write_raw(
            "sess-1",
            &[
                "".into(),
                json!({ "type": "user", "uuid": "u1" }).to_string(),
                "".into(),
                "".into(),
            ],
        );
        assert_eq!(fixture.page("sess-1", None, None).await.messages().len(), 1);
    }

    // Regression test for issue #19: large session files must stream, not block.
    #[tokio::test]
    async fn handles_multi_megabyte_session_files() {
        let fixture = Fixture::new();
        let bulk = "A".repeat(1000);
        let lines: Vec<Value> = (0..10_000)
            .map(|i| {
                json!({
                    "type": if i % 2 == 0 { "user" } else { "assistant" },
                    "uuid": format!("u{i}"),
                    "message": { "content": [{ "type": "text", "text": bulk }] },
                })
            })
            .collect();
        fixture.write("sess-big", &lines);
        let result = fixture.page("sess-big", None, Some(15_000)).await;
        assert_eq!(result.messages().len(), 10_000);
        assert_eq!(result.messages()[0]["type"], "user");
        assert_eq!(result.messages()[9_999]["type"], "assistant");
    }

    #[tokio::test]
    async fn does_not_resend_uuid_less_entries_across_a_page_boundary() {
        // A single active chain (linked by parentUuid) with a uuid-less summary entry sitting
        // where the default page boundary would fall.
        let fixture = Fixture::new();
        fixture.write(
            "sess-pg",
            &[
                json!({ "type": "user", "uuid": "u1" }),
                json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
                json!({ "type": "user", "uuid": "u2", "parentUuid": "a1" }),
                json!({ "type": "assistant", "uuid": "a2", "parentUuid": "u2" }),
                json!({ "type": "summary" }), // no uuid - always kept by the active-chain filter
                json!({ "type": "user", "uuid": "u3", "parentUuid": "a2" }),
                json!({ "type": "assistant", "uuid": "a3", "parentUuid": "u3" }),
            ],
        );

        // The latest page (size 3) snaps its start back to a2 so it begins on a uuid, pulling the
        // summary into this page rather than leaving it at the boundary.
        let first = fixture.page("sess-pg", None, Some(3)).await;
        assert_eq!(uuids(first.messages()), vec!["a2", "summary", "u3", "a3"]);
        assert_eq!(first.oldest_uuid.as_deref(), Some("a2"));
        assert!(first.has_more);

        // The older page starts exactly before the cursor - the summary is NOT repeated.
        let older = fixture.page("sess-pg", Some("a2"), Some(3)).await;
        assert_eq!(uuids(older.messages()), vec!["u1", "a1", "u2"]);
        assert!(older.messages().iter().all(|m| m["type"] != "summary"));
        assert!(!older.has_more);
    }

    // Issue #8: paging must not re-read the whole file on every page.
    #[tokio::test]
    async fn serves_a_second_page_from_cache_without_re_reading_the_unchanged_file() {
        let fixture = Fixture::new();
        fixture.write("sess-cache", &four_turns());

        // The first load populates the cache and reads the main file exactly once.
        let first = fixture.page("sess-cache", None, Some(2)).await;
        assert_eq!(uuids(first.messages()), vec!["u2", "a2"]);
        assert_eq!(fixture.reader.count(), 1);

        // A page request against the same (unchanged) file is served from the cached snapshot.
        fixture.reader.clear();
        let older = fixture.page("sess-cache", Some("u2"), Some(2)).await;
        assert_eq!(uuids(older.messages()), vec!["u1", "a1"]);
        assert_eq!(fixture.reader.count(), 0);
    }

    #[tokio::test]
    async fn shares_one_transcript_read_between_simultaneous_whole_history_and_page_loads() {
        let fixture = Fixture::new();
        fixture.write("sess-concurrent", &four_turns());
        let gate = fixture.reader.hold_next();

        let spawn_load = |before: Option<&'static str>| {
            let (history, locations) = (fixture.history.clone(), fixture.locations.clone());
            tokio::spawn(async move {
                history
                    .load_session_messages(&locations, "/work", "sess-concurrent", before, Some(2))
                    .await
                    .unwrap()
            })
        };
        let chain = {
            let (history, locations) = (fixture.history.clone(), fixture.locations.clone());
            tokio::spawn(async move {
                history
                    .load_active_chain(&locations, "/work", "sess-concurrent")
                    .await
            })
        };
        let newest = spawn_load(None);
        let older = spawn_load(Some("u2"));
        fixture.first_read_started_and_others_joined().await;
        assert_eq!(
            fixture.reader.count(),
            1,
            "one read, held, shared by all three"
        );
        gate.notify_one();

        let (chain, newest, older) = (
            chain.await.unwrap(),
            newest.await.unwrap(),
            older.await.unwrap(),
        );
        assert_eq!(fixture.reader.count(), 1);
        assert_eq!(uuids(&chain), vec!["u1", "a1", "u2", "a2"]);
        assert_eq!(uuids(newest.messages()), vec!["u2", "a2"]);
        assert_eq!(uuids(older.messages()), vec!["u1", "a1"]);
        assert!(Arc::ptr_eq(&newest.active_chain, &chain));
        assert!(Arc::ptr_eq(&older.active_chain, &chain));
    }

    #[tokio::test]
    async fn retries_a_shared_failed_transcript_load_instead_of_retaining_its_failure() {
        let fixture = Fixture::new();
        fixture.write(
            "sess-retry",
            &[json!({ "type": "user", "uuid": "u1", "message": { "content": "Kept on disk" } })],
        );
        let gate = fixture.reader.hold_next();
        fixture
            .reader
            .fail_next(io::Error::other("Temporary transcript read failure"));

        let paged = {
            let (history, locations) = (fixture.history.clone(), fixture.locations.clone());
            tokio::spawn(async move {
                history
                    .load_session_messages(&locations, "/work", "sess-retry", None, None)
                    .await
            })
        };
        let whole = {
            let (history, locations) = (fixture.history.clone(), fixture.locations.clone());
            tokio::spawn(async move {
                history
                    .load_active_chain(&locations, "/work", "sess-retry")
                    .await
            })
        };
        fixture.first_read_started_and_others_joined().await;
        assert_eq!(fixture.reader.count(), 1);
        gate.notify_one();

        // The paged loader reports the failure to its caller; the best-effort prompt-history
        // reader swallows the same failure into an empty chain.
        let failed = paged.await.unwrap().unwrap_err();
        assert_eq!(failed.to_string(), "Temporary transcript read failure");
        assert!(whole.await.unwrap().is_empty());
        assert_eq!(fixture.reader.count(), 1);

        let retried = fixture.chain("sess-retry").await;
        assert_eq!(uuids(&retried), vec!["u1"]);
        assert_eq!(fixture.reader.count(), 2);

        fixture.page("sess-retry", None, None).await;
        assert_eq!(fixture.reader.count(), 2, "now served from the cache");
    }

    #[tokio::test]
    async fn invalidates_an_appended_subagent_file_even_when_its_directory_mtime_stays_unchanged() {
        let fixture = Fixture::new();
        let session_id = "sess-subagent-append";
        fixture.write(
            session_id,
            &[
                json!({ "type": "user", "uuid": "u1" }),
                json!({
                    "type": "assistant", "uuid": "a1", "parentUuid": "u1",
                    "message": { "content": [{ "type": "tool_use", "name": "Task", "id": "task-1", "input": {} }] },
                }),
                json!({
                    "type": "user", "uuid": "u2", "parentUuid": "a1",
                    "message": { "content": [{ "type": "tool_result", "tool_use_id": "task-1", "content": "agentId: abc123" }] },
                }),
            ],
        );
        let subagents = fixture.sessions.join(session_id).join("subagents");
        std::fs::create_dir_all(&subagents).unwrap();
        let subagent_file = subagents.join("agent-abc123.jsonl");
        std::fs::write(
            &subagent_file,
            format!(
                "{}\n",
                json!({ "type": "assistant", "uuid": "sub1", "message": { "content": "First progress" } })
            ),
        )
        .unwrap();

        let progress = |result: &PaginatedSessionMessages| -> Vec<String> {
            result
                .messages()
                .iter()
                .filter(|m| m["type"] == "progress")
                .map(|m| m["uuid"].as_str().unwrap().to_owned())
                .collect()
        };
        let first = fixture.page(session_id, None, None).await;
        assert_eq!(progress(&first), vec!["sub1"]);

        // Appending to the file leaves the directory alone; only the file's own version moves.
        {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(&subagent_file)
                .unwrap();
            writeln!(
                file,
                "{}",
                json!({ "type": "user", "uuid": "sub2", "parentUuid": "sub1", "message": { "content": "New progress" } })
            )
            .unwrap();
        }
        fixture.reader.clear();

        let second = fixture.page(session_id, None, None).await;
        assert_eq!(progress(&second), vec!["sub1", "sub2"]);
        assert_eq!(fixture.reader.count(), 2);
        assert!(fixture.reader.files_read().contains(&subagent_file));
    }

    #[tokio::test]
    async fn injects_subagent_progress_after_the_task_call_with_the_entry_shape_the_ui_reads() {
        let fixture = Fixture::new();
        let session_id = "sess-shape";
        fixture.write(
            session_id,
            &[
                json!({
                    "type": "assistant", "uuid": "a1",
                    "message": { "content": [{ "type": "tool_use", "name": "Agent", "id": "task-9", "input": {} }] },
                }),
                json!({
                    "type": "user", "uuid": "u2", "parentUuid": "a1",
                    "message": { "content": [{ "type": "tool_result", "tool_use_id": "task-9",
                                                "content": [{ "type": "text", "text": "done\nagentId:   0f9e (more)" }] }] },
                }),
            ],
        );
        let subagents = fixture.sessions.join(session_id).join("subagents");
        std::fs::create_dir_all(&subagents).unwrap();
        std::fs::write(
            subagents.join("agent-0f9e.jsonl"),
            [
                json!({ "type": "assistant", "uuid": "s1", "parentUuid": null, "timestamp": "2026-01-01T00:00:00Z", "message": { "content": "hi" } }),
                json!({ "type": "system", "uuid": "ignored" }),
            ]
            .map(|e| e.to_string())
            .join("\n"),
        )
        .unwrap();

        let result = fixture.page(session_id, None, None).await;
        assert_eq!(uuids(result.messages()), vec!["a1", "s1", "u2"]);
        assert_eq!(
            result.messages()[1],
            json!({
                "type": "progress",
                "parentToolUseID": "task-9",
                "uuid": "s1",
                "parentUuid": null,
                "timestamp": "2026-01-01T00:00:00Z",
                "data": {
                    "type": "agent_progress",
                    "agentId": "0f9e",
                    "message": {
                        "type": "assistant",
                        "message": { "content": "hi" },
                        "uuid": "s1",
                        "timestamp": "2026-01-01T00:00:00Z",
                    },
                },
            })
        );
        let keys: Vec<_> = result.messages()[1].as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            vec![
                "type",
                "parentToolUseID",
                "uuid",
                "parentUuid",
                "timestamp",
                "data"
            ],
            "key order is the TypeScript object literal's"
        );
    }

    #[tokio::test]
    async fn a_missing_subagent_file_is_skipped_and_the_snapshot_is_not_retained() {
        let fixture = Fixture::new();
        let session_id = "sess-missing-agent";
        fixture.write(
            session_id,
            &[
                json!({
                    "type": "assistant", "uuid": "a1",
                    "message": { "content": [{ "type": "tool_use", "name": "Task", "id": "t", "input": {} }] },
                }),
                json!({
                    "type": "user", "uuid": "u2", "parentUuid": "a1",
                    "message": { "content": [{ "type": "tool_result", "tool_use_id": "t", "content": "agentId: dead" }] },
                }),
            ],
        );
        // A subagents directory exists but holds no file for that agent.
        std::fs::create_dir_all(fixture.sessions.join(session_id).join("subagents")).unwrap();
        std::fs::write(
            fixture
                .sessions
                .join(session_id)
                .join("subagents")
                .join("agent-other.jsonl"),
            "",
        )
        .unwrap();

        let first = fixture.page(session_id, None, None).await;
        assert_eq!(uuids(first.messages()), vec!["a1", "u2"]);
        fixture.reader.clear();
        fixture.page(session_id, None, None).await;
        assert!(
            fixture.reader.count() > 0,
            "a partial snapshot is not served from the cache"
        );
    }

    // Issue #8: a real content change (different mtime/size) must invalidate the cache.
    #[tokio::test]
    async fn recomputes_the_snapshot_after_the_session_file_changes() {
        let fixture = Fixture::new();
        fixture.write(
            "sess-inv",
            &[
                json!({ "type": "user", "uuid": "u1" }),
                json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
            ],
        );
        let first = fixture.page("sess-inv", None, None).await;
        assert_eq!(uuids(first.messages()), vec!["u1", "a1"]);

        // Append a new turn: the size (and mtime) change, so the fingerprint no longer matches.
        fixture.write("sess-inv", &four_turns());

        fixture.reader.clear();
        let second = fixture.page("sess-inv", None, None).await;
        assert_eq!(uuids(second.messages()), vec!["u1", "a1", "u2", "a2"]);
        assert_eq!(fixture.reader.count(), 1);
    }

    // Issue #6: a cursor that isn't in the active chain must not strand older history.
    #[tokio::test]
    async fn does_not_strand_history_when_before_uuid_is_not_found() {
        let fixture = Fixture::new();
        fixture.write("sess-miss", &four_turns());
        let result = fixture
            .page("sess-miss", Some("does-not-exist"), Some(2))
            .await;
        assert!(!result.messages().is_empty());
        // oldestUuid must be an actual message in the chain (so the next page locates it).
        assert!(["u1", "u2", "a1", "a2"].contains(&result.oldest_uuid.as_deref().unwrap()));
        // has_more stays honest: there is older history before this fallback page.
        assert!(result.has_more);
    }

    #[tokio::test]
    async fn an_empty_cursor_is_no_cursor() {
        let fixture = Fixture::new();
        fixture.write("sess-1", &four_turns());
        let result = fixture.page("sess-1", Some(""), Some(2)).await;
        assert_eq!(uuids(result.messages()), vec!["u2", "a2"]);
    }

    #[tokio::test]
    async fn a_zero_limit_does_not_panic_and_still_reports_more() {
        let fixture = Fixture::new();
        fixture.write("sess-1", &four_turns());
        let result = fixture.page("sess-1", None, Some(0)).await;
        assert!(result.has_more);
        assert_eq!(result.total, 4);
    }

    #[tokio::test]
    async fn a_session_that_lives_in_the_harness_tree_is_loaded_the_same_way() {
        let fixture = Fixture::new();
        let harness_dir = fixture.locations.harness_sessions_path("/work");
        std::fs::create_dir_all(&harness_dir).unwrap();
        std::fs::write(
            harness_dir.join("h1.jsonl"),
            [
                json!({ "type": "harness-session", "harness": "opencode", "sessionId": "h1" }),
                json!({ "type": "user", "uuid": "u1", "message": { "content": "hi" } }),
            ]
            .map(|e| e.to_string())
            .join("\n"),
        )
        .unwrap();
        let result = fixture.page("h1", None, None).await;
        assert_eq!(result.messages().len(), 2);
    }

    // On reload, the composer should restore the session's actual mode rather than falling back to
    // the configured default - that fallback is what looked like the mode "resetting itself".
    mod last_reported_mode {
        use super::*;

        async fn mode_of(lines: &[Value], before: Option<&str>) -> Option<String> {
            let fixture = Fixture::new();
            fixture.write("s", lines);
            fixture.page("s", before, Some(10)).await.last_reported_mode
        }

        #[tokio::test]
        async fn finds_the_most_recent_permission_mode_within_the_newest_page() {
            let mode = mode_of(
                &[
                    json!({ "type": "user", "uuid": "u1", "permissionMode": "plan" }),
                    json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
                    json!({ "type": "user", "uuid": "u2", "parentUuid": "a1", "permissionMode": "default" }),
                    json!({ "type": "assistant", "uuid": "a2", "parentUuid": "u2" }),
                ],
                None,
            )
            .await;
            assert_eq!(mode.as_deref(), Some("ask_before_edit"));
        }

        #[tokio::test]
        async fn translates_every_cli_flag_into_the_webview_vocabulary() {
            let mode = mode_of(
                &[json!({ "type": "user", "uuid": "u1", "permissionMode": "bypassPermissions" })],
                None,
            )
            .await;
            assert_eq!(mode.as_deref(), Some("bypass"));
        }

        #[tokio::test]
        async fn is_none_when_the_newest_page_carries_no_permission_mode_at_all() {
            let mode = mode_of(
                &[
                    json!({ "type": "user", "uuid": "u1" }),
                    json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
                ],
                None,
            )
            .await;
            assert_eq!(mode, None);
        }

        // The whole point of bounding the search to one page: an older page must not pay for (or
        // claim to know) the session's current mode.
        #[tokio::test]
        async fn is_none_on_an_older_load_older_page_even_if_that_page_has_a_mode() {
            let mode = mode_of(
                &[
                    json!({ "type": "user", "uuid": "u1", "permissionMode": "plan" }),
                    json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
                    json!({ "type": "user", "uuid": "u2", "parentUuid": "a1" }),
                    json!({ "type": "assistant", "uuid": "a2", "parentUuid": "u2" }),
                ],
                Some("u2"),
            )
            .await;
            assert_eq!(mode, None);
        }

        // A tool_result is JSONL type "user" but carries no permissionMode - it is not a prompt the
        // CLI processed under any mode. A real session's last entries are usually exactly this
        // (assistant calls a tool, the result comes back as "user"), so treating it as "unknown"
        // would blank out the mode on nearly every reload.
        #[tokio::test]
        async fn skips_user_entries_that_are_tool_results_not_prompts() {
            let mode = mode_of(
                &[
                    json!({ "type": "user", "uuid": "u1", "permissionMode": "plan" }),
                    json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1" }),
                    json!({
                        "type": "user", "uuid": "u2", "parentUuid": "a1",
                        "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "x" }] },
                    }),
                ],
                None,
            )
            .await;
            assert_eq!(mode.as_deref(), Some("plan"));
        }

        #[tokio::test]
        async fn does_not_fall_through_to_an_unrecognized_flag_as_a_guess() {
            // The newest entry's flag is unrecognized - this must not silently report the older
            // recognized one either (issue #6 taught the same lesson about guessing).
            let mode = mode_of(
                &[
                    json!({ "type": "user", "uuid": "u1", "permissionMode": "plan" }),
                    json!({ "type": "user", "uuid": "u2", "parentUuid": "u1", "permissionMode": "somethingNew" }),
                ],
                None,
            )
            .await;
            assert_eq!(mode, None);
        }

        #[test]
        fn a_flag_that_is_not_text_is_unknown_too() {
            assert_eq!(
                find_last_reported_mode_in_page(&[
                    json!({ "type": "user", "permissionMode": "plan" }),
                    json!({ "type": "user", "permissionMode": null }),
                ]),
                None
            );
        }
    }

    #[test]
    fn the_agent_id_is_the_first_hex_run_after_the_marker() {
        assert_eq!(find_agent_id("agentId: abc123"), Some("abc123"));
        assert_eq!(find_agent_id("agentId:\n\tdeadbeef rest"), Some("deadbeef"));
        // A marker with no hex after it is skipped for the next one.
        assert_eq!(find_agent_id("agentId: zzz ... agentId:ff"), Some("ff"));
        assert_eq!(find_agent_id("no marker"), None);
        assert_eq!(find_agent_id("agentId: ABC"), None, "lower-case hex only");
    }
}
