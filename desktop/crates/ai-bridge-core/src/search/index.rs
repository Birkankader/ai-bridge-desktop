//! The conversation search itself: an on-demand, resumable scan of Claude's transcripts.
//!
//! Ports `ConversationSearchIndex` of `backend/src/core/features/conversation-search.ts` and
//! `conversation-search.test.ts`. There are no watchers, no start-up work and no polling. A page
//! of results is a bounded slice of work (records, bytes, directory entries and time), and what it
//! did not get to is kept under a cursor the caller sends back for the next page:
//!
//! * a cursor belongs to the window that opened it, and to the exact query and scope
//!   ([`SearchError`] "Search expired; start again" otherwise);
//! * at most eight cursors are open, a new search closes its window's earlier ones, and an idle
//!   cursor is dropped after five minutes (an open directory listing is the expensive part);
//! * a transcript that changes under a running search ends it ("start again") instead of mixing
//!   two versions of the text;
//! * transcripts small enough are kept as parsed rows (8 MB, 512 files) so a repeated search does
//!   not parse them again; the stamp of the file is the cache key;
//! * only real files that sit inside the Claude projects directory are read: a link out of it is
//!   ignored, and so is a path a client made up.
//!
//! Where Node ran a page on the event loop and yielded every 64 records, a page here runs on the
//! blocking pool ([`ConversationSearchIndex::search`]); cancelling sets a flag the scan reads
//! between chunks.

use super::entry::{
    entry_bytes, index_entry, is_safe_id, result_for, IndexError, IndexedEntry, SearchResult,
};
use super::fold::fold;
use super::fs::{inside, real_path, stamp};
use super::lines::{read_lines, Flow, Line, LineBuffer, LinesOutcome};
use super::{CancelToken, SearchError};
use crate::projects::project_sessions_path;
use crate::sessions::js::{js_len, js_trim};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs::ReadDir;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const MAX_FILES: usize = 20_000;
const MAX_FILE_CACHE_BYTES: usize = 1024 * 1024;
const MAX_CACHE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CACHE_FILES: usize = 512;
const MAX_RECORDS_PER_PAGE: usize = 2_000;
const MAX_BYTES_PER_PAGE: u64 = 512 * 1024;
const MAX_DISCOVERY_ENTRIES_PER_PAGE: usize = 256;
const PAGE_BUDGET: Duration = Duration::from_millis(120);
const CURSOR_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_OPEN_CURSORS: usize = 8;

/// One page of results (`ConversationSearchPage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub results: Vec<SearchResult>,
    /// Send it back to get the next page; `None` when the search has covered everything.
    pub next_cursor: Option<String>,
    pub scanned_files: usize,
    pub total_files: usize,
    pub skipped_entries: usize,
    pub scope_truncated: bool,
}

impl SearchPage {
    fn empty() -> Self {
        Self {
            results: Vec::new(),
            next_cursor: None,
            scanned_files: 0,
            total_files: 0,
            skipped_entries: 0,
            scope_truncated: false,
        }
    }

    /// The page as ACK fields, in the key order Node built them.
    pub fn to_fields(&self) -> serde_json::Map<String, serde_json::Value> {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(fields)) => fields,
            _ => serde_json::Map::new(),
        }
    }
}

/// `ConversationSearchRequest`
#[derive(Debug, Clone)]
pub struct SearchRequest {
    /// The window; cursors are private to it.
    pub owner: String,
    pub query: String,
    /// The project to search (and, with `all_projects`, only the label of the scope's origin).
    pub working_dir: String,
    /// `<claude config dir>`: where `projects/` lives for this request.
    pub claude_config_dir: PathBuf,
    pub all_projects: bool,
    pub cursor: Option<String>,
    /// Results wanted in this page: 1 to 50, 30 when absent.
    pub limit: Option<f64>,
    /// Set from outside to stop this page.
    pub signal: Option<CancelToken>,
    /// Names this page for [`ConversationSearchIndex::cancel`].
    pub cancellation_id: Option<String>,
}

impl SearchRequest {
    pub fn new(
        owner: impl Into<String>,
        query: impl Into<String>,
        working_dir: impl Into<String>,
        claude_config_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            owner: owner.into(),
            query: query.into(),
            working_dir: working_dir.into(),
            claude_config_dir: claude_config_dir.into(),
            all_projects: false,
            cursor: None,
            limit: None,
            signal: None,
            cancellation_id: None,
        }
    }
}

/// Where the walk over the projects directory stands. The directory listings stay open between
/// pages and are closed on completion, cancellation or expiry.
#[derive(Default)]
pub(super) struct Discovery {
    all_projects: bool,
    root_dir: Option<ReadDir>,
    project_dir: Option<ReadDir>,
    project_path: Option<PathBuf>,
    initial_project: Option<PathBuf>,
    done: bool,
}

/// Everything a search remembers between its pages.
pub(super) struct ScanState {
    pub root: PathBuf,
    pub working_dir: String,
    pub files: Vec<PathBuf>,
    pub file_index: usize,
    /// Byte offset in the current file; also the progress through a cached file's rows.
    pub offset: u64,
    pub cache_index: usize,
    pub file_signature: Option<String>,
    pub title: String,
    pub cwd: String,
    pub tools: HashMap<String, String>,
    pub tool_reference_bytes: i64,
    pub candidate: Vec<IndexedEntry>,
    pub candidate_bytes: usize,
    pub skipped_entries: usize,
    pub scope_truncated: bool,
    pub discovery: Discovery,
    pub line: LineBuffer,
}

impl ScanState {
    fn new(root: PathBuf, working_dir: String, discovery: Discovery) -> Self {
        Self {
            root,
            working_dir,
            files: Vec::new(),
            file_index: 0,
            offset: 0,
            cache_index: 0,
            file_signature: None,
            title: String::new(),
            cwd: String::new(),
            tools: HashMap::new(),
            tool_reference_bytes: 0,
            candidate: Vec::new(),
            candidate_bytes: 0,
            skipped_entries: 0,
            scope_truncated: false,
            discovery,
            line: LineBuffer::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn for_test(working_dir: &str) -> Self {
        Self::new(PathBuf::new(), working_dir.to_owned(), Discovery::default())
    }

    /// `nextFile`: start the next transcript with nothing carried over from this one.
    fn next_file(&mut self) {
        self.file_index += 1;
        self.offset = 0;
        self.cache_index = 0;
        self.title.clear();
        self.cwd.clear();
        self.file_signature = None;
        self.line.clear();
        self.tools.clear();
        self.tool_reference_bytes = 0;
        self.candidate = Vec::new();
        self.candidate_bytes = 0;
    }
}

#[derive(Debug)]
struct CursorMeta {
    cancellation_id: Option<String>,
    touched_at: Instant,
    /// Moves whenever a page starts or ends, so an expiry timer armed for an older state is moot.
    generation: u64,
}

/// A search between pages.
struct Cursor {
    owner: String,
    fingerprint: String,
    cancelled: AtomicBool,
    busy: AtomicBool,
    meta: Mutex<CursorMeta>,
    state: Mutex<ScanState>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// `assertActive` for one running page: the caller's signal and the cursor's own.
struct Active<'a> {
    signal: Option<&'a CancelToken>,
    cursor: &'a Cursor,
}

impl Active<'_> {
    fn check(&self) -> Result<(), SearchError> {
        if self.cancelled() {
            Err(SearchError::cancelled())
        } else {
            Ok(())
        }
    }

    fn cancelled(&self) -> bool {
        self.signal.is_some_and(CancelToken::is_cancelled)
            || self.cursor.cancelled.load(Ordering::SeqCst)
    }
}

/// One transcript, parsed.
struct FileCache {
    signature: String,
    rows: Vec<IndexedEntry>,
    bytes: usize,
}

/// The parsed small transcripts, oldest first.
#[derive(Default)]
struct CacheStore {
    files: HashMap<PathBuf, Arc<FileCache>>,
    order: VecDeque<PathBuf>,
    bytes: usize,
}

impl CacheStore {
    fn evict_oldest(&mut self) {
        if let Some(path) = self.order.pop_front() {
            if let Some(old) = self.files.remove(&path) {
                self.bytes -= old.bytes;
            }
        }
    }
}

/// How much work one page may still do.
struct Page {
    results: Vec<SearchResult>,
    limit: usize,
    processed: usize,
    read_bytes: u64,
    discovered: usize,
    deadline: Instant,
}

impl Page {
    fn exhausted(&self) -> bool {
        self.results.len() >= self.limit
            || self.processed >= MAX_RECORDS_PER_PAGE
            || self.read_bytes >= MAX_BYTES_PER_PAGE
            || self.discovered >= MAX_DISCOVERY_ENTRIES_PER_PAGE
            || Instant::now() >= self.deadline
    }
}

/// What a page's scan hands back.
struct Scanned {
    results: Vec<SearchResult>,
    scanned_files: usize,
    total_files: usize,
    skipped_entries: usize,
    scope_truncated: bool,
    more: bool,
}

/// The search index. One lives in [`crate::Services`]; tests make their own.
pub struct ConversationSearchIndex {
    cursors: Mutex<Vec<(String, Arc<Cursor>)>>,
    cache: Mutex<CacheStore>,
    ttl: Duration,
    page_budget: Duration,
}

impl Default for ConversationSearchIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl ConversationSearchIndex {
    pub fn new() -> Self {
        Self::with_ttl(CURSOR_TTL)
    }

    /// An index whose idle cursors expire after `ttl` (tests shorten the five minutes).
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            cursors: Mutex::new(Vec::new()),
            cache: Mutex::new(CacheStore::default()),
            ttl,
            page_budget: PAGE_BUDGET,
        }
    }

    /// An index whose pages may take `budget` of time instead of 120 ms. The other limits of a
    /// page (records, bytes, directory entries, results) are unchanged; a test on a busy machine
    /// uses this so that a slow moment does not end a page early.
    pub fn with_page_budget(mut self, budget: Duration) -> Self {
        self.page_budget = budget;
        self
    }

    /// Close the searches `owner` has open: all of them, or only the one whose latest page was
    /// requested under `cancellation_id`.
    pub fn cancel(&self, owner: &str, cancellation_id: Option<&str>) {
        let doomed: Vec<String> = lock(&self.cursors)
            .iter()
            .filter(|(_, cursor)| {
                cursor.owner == owner
                    && cancellation_id
                        .is_none_or(|id| lock(&cursor.meta).cancellation_id.as_deref() == Some(id))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in doomed {
            self.forget(&id);
        }
    }

    /// Close one search: a page in flight stops at its next check, and the directory listings and
    /// partial line go when the last page lets go of the cursor.
    fn forget(&self, id: &str) {
        let removed = {
            let mut cursors = lock(&self.cursors);
            cursors
                .iter()
                .position(|(known, _)| known == id)
                .map(|at| cursors.remove(at).1)
        };
        if let Some(cursor) = removed {
            cursor.cancelled.store(true, Ordering::SeqCst);
        }
    }

    fn cursor(&self, id: &str) -> Option<Arc<Cursor>> {
        lock(&self.cursors)
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, cursor)| Arc::clone(cursor))
    }

    /// Close the cursor if nothing has touched it since `generation` (the idle timer).
    fn forget_if_idle(&self, id: &str, generation: u64) {
        if let Some(cursor) = self.cursor(id) {
            if lock(&cursor.meta).generation == generation {
                self.forget(id);
            }
        }
    }

    /// How many searches are open between pages.
    pub fn open_cursors(&self) -> usize {
        lock(&self.cursors).len()
    }

    /// How many transcripts are kept parsed.
    pub fn cached_files(&self) -> usize {
        lock(&self.cache).files.len()
    }

    #[cfg(test)]
    fn watch_cursor(&self, id: &str) -> Option<std::sync::Weak<Cursor>> {
        self.cursor(id).map(|cursor| Arc::downgrade(&cursor))
    }

    fn cached(&self, path: &Path, signature: &str) -> Option<Arc<FileCache>> {
        lock(&self.cache)
            .files
            .get(path)
            .filter(|file| file.signature == signature)
            .cloned()
    }

    /// Keep a transcript's rows, making room by dropping the oldest.
    fn remember(&self, path: PathBuf, file: FileCache) {
        let mut cache = lock(&self.cache);
        if let Some(old) = cache.files.remove(&path) {
            cache.bytes -= old.bytes;
            cache.order.retain(|known| *known != path);
        }
        while (cache.bytes + file.bytes > MAX_CACHE_BYTES || cache.files.len() >= MAX_CACHE_FILES)
            && !cache.files.is_empty()
        {
            cache.evict_oldest();
        }
        cache.bytes += file.bytes;
        cache.order.push_back(path.clone());
        cache.files.insert(path, Arc::new(file));
    }

    /// One page of a search, on the blocking pool. The first page of a search has no cursor; each
    /// later page sends the `next_cursor` it was given.
    pub async fn search(
        self: &Arc<Self>,
        request: SearchRequest,
    ) -> Result<SearchPage, SearchError> {
        let index = Arc::clone(self);
        let page = tokio::task::spawn_blocking(move || index.search_blocking(&request))
            .await
            .map_err(|error| SearchError::new(format!("The search stopped: {error}")))??;
        if let Some(cursor) = &page.next_cursor {
            self.arm_expiry(cursor);
        }
        Ok(page)
    }

    /// An idle cursor holds directory listings open, so it is closed after the TTL even when
    /// nobody searches again.
    fn arm_expiry(self: &Arc<Self>, id: &str) {
        let Some(cursor) = self.cursor(id) else {
            return;
        };
        let generation = lock(&cursor.meta).generation;
        let (index, id, ttl) = (Arc::downgrade(self), id.to_owned(), self.ttl);
        tokio::spawn(async move {
            tokio::time::sleep(ttl).await;
            if let Some(index) = index.upgrade() {
                index.forget_if_idle(&id, generation);
            }
        });
    }

    /// [`ConversationSearchIndex::search`] on the calling thread.
    pub fn search_blocking(&self, request: &SearchRequest) -> Result<SearchPage, SearchError> {
        let deadline = Instant::now() + self.page_budget;
        let query = fold(js_trim(&request.query));
        if !(2..=300).contains(&js_len(&query)) {
            return Err(SearchError::new("Search needs 2–300 characters"));
        }
        if js_len(&request.working_dir) > 4096 {
            return Err(SearchError::new("Invalid working directory"));
        }
        if request
            .signal
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
        {
            return Err(SearchError::cancelled());
        }
        let projects = request.claude_config_dir.join("projects");
        let Ok(root) = real_path(&projects) else {
            return Ok(SearchPage::empty());
        };
        let fingerprint = fingerprint(&root, &query, &request.working_dir, request.all_projects);

        // Cursors nobody came back to.
        let stale: Vec<String> = lock(&self.cursors)
            .iter()
            .filter(|(_, cursor)| lock(&cursor.meta).touched_at.elapsed() > self.ttl)
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            self.forget(&id);
        }

        let asked = request.cursor.as_deref().filter(|id| !id.is_empty());
        let (cursor_id, cursor) = match asked {
            Some(id) => match self.cursor(id) {
                Some(cursor)
                    if cursor.owner == request.owner && cursor.fingerprint == fingerprint =>
                {
                    (id.to_owned(), cursor)
                }
                _ => return Err(SearchError::new("Search expired; start again")),
            },
            None => self.open(request, root.clone(), fingerprint),
        };

        if cursor
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(SearchError::new("A search page is already loading"));
        }
        {
            let mut meta = lock(&cursor.meta);
            meta.cancellation_id = request.cancellation_id.clone();
            meta.generation += 1;
        }
        let limit = match request.limit {
            Some(limit) if limit.is_finite() => limit.floor().clamp(1.0, 50.0) as usize,
            _ => 30,
        };

        let scanned = self.scan(request, &cursor, &root, &query, limit, deadline);
        cursor.busy.store(false, Ordering::SeqCst);
        match scanned {
            Ok(scanned) => {
                {
                    let mut meta = lock(&cursor.meta);
                    meta.touched_at = Instant::now();
                    meta.generation += 1;
                }
                let next_cursor = if scanned.more {
                    Some(cursor_id)
                } else {
                    self.forget(&cursor_id);
                    None
                };
                Ok(SearchPage {
                    results: scanned.results,
                    next_cursor,
                    scanned_files: scanned.scanned_files,
                    total_files: scanned.total_files,
                    skipped_entries: scanned.skipped_entries,
                    scope_truncated: scanned.scope_truncated,
                })
            }
            Err(error) => {
                let cancelled = cursor.cancelled.load(Ordering::SeqCst)
                    || request
                        .signal
                        .as_ref()
                        .is_some_and(CancelToken::is_cancelled);
                self.forget(&cursor_id);
                Err(if cancelled {
                    SearchError::cancelled()
                } else {
                    error
                })
            }
        }
    }

    /// Start a search: close this window's earlier ones (and the oldest, over the limit) and
    /// register the new cursor.
    fn open(
        &self,
        request: &SearchRequest,
        root: PathBuf,
        fingerprint: String,
    ) -> (String, Arc<Cursor>) {
        self.cancel(&request.owner, None);
        loop {
            let oldest = {
                let cursors = lock(&self.cursors);
                if cursors.len() < MAX_OPEN_CURSORS {
                    break;
                }
                cursors[0].0.clone()
            };
            self.forget(&oldest);
        }
        let discovery = Discovery {
            all_projects: request.all_projects,
            initial_project: (!request.all_projects)
                .then(|| project_sessions_path(&request.claude_config_dir, &request.working_dir)),
            ..Discovery::default()
        };
        let working_dir = if request.all_projects {
            String::new()
        } else {
            request.working_dir.clone()
        };
        let id = uuid::Uuid::new_v4().to_string();
        let cursor = Arc::new(Cursor {
            owner: request.owner.clone(),
            fingerprint,
            cancelled: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            meta: Mutex::new(CursorMeta {
                cancellation_id: None,
                touched_at: Instant::now(),
                generation: 0,
            }),
            state: Mutex::new(ScanState::new(root, working_dir, discovery)),
        });
        lock(&self.cursors).push((id.clone(), Arc::clone(&cursor)));
        (id, cursor)
    }

    /// The work of one page.
    fn scan(
        &self,
        request: &SearchRequest,
        cursor: &Cursor,
        root: &Path,
        query: &str,
        limit: usize,
        deadline: Instant,
    ) -> Result<Scanned, SearchError> {
        let active = Active {
            signal: request.signal.as_ref(),
            cursor,
        };
        let mut guard = lock(&cursor.state);
        let state = &mut *guard;
        let mut page = Page {
            results: Vec::new(),
            limit,
            processed: 0,
            read_bytes: 0,
            discovered: 0,
            deadline,
        };

        'scan: while !page.exhausted() {
            active.check()?;
            if state.file_index >= state.files.len() {
                discover(state, &mut page, &active)?;
                if state.file_index >= state.files.len() || page.exhausted() {
                    break;
                }
            }
            let path = state.files[state.file_index].clone();
            let stamped = real_path(&path)
                .ok()
                .filter(|real| inside(root, real))
                .and_then(|_| stamp(&path).ok());
            let Some(stamped) = stamped else {
                state.skipped_entries += 1;
                state.next_file();
                continue;
            };
            if state
                .file_signature
                .as_ref()
                .is_some_and(|previous| *previous != stamped.signature)
            {
                return Err(SearchError::new(
                    "Conversation changed during search; start again",
                ));
            }
            state.file_signature = Some(stamped.signature.clone());

            if let Some(cached) = self.cached(&path, &stamped.signature) {
                while state.cache_index < cached.rows.len() {
                    let row = &cached.rows[state.cache_index];
                    if row.end <= state.offset {
                        state.cache_index += 1;
                        continue;
                    }
                    active.check()?;
                    state.offset = row.end;
                    page.processed += 1;
                    if let Some(result) = result_for(row, query) {
                        page.results.push(result);
                    }
                    state.cache_index += 1;
                    if page.exhausted() {
                        break 'scan;
                    }
                }
                state.next_file();
            } else {
                let session_id = path
                    .file_stem()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let outcome = read_lines(
                    &path,
                    state,
                    stamped.size,
                    MAX_BYTES_PER_PAGE.saturating_sub(page.read_bytes),
                    &|| active.check(),
                    |state, event| {
                        page.read_bytes += event.bytes;
                        let text = match event.line {
                            Line::Progress => {
                                return if page.exhausted() {
                                    Flow::BreakScan
                                } else {
                                    Flow::Continue
                                };
                            }
                            Line::Oversized => None,
                            Line::Text(text) => Some(text),
                        };
                        page.processed += 1;
                        let mut row = None;
                        match &text {
                            None => state.skipped_entries += 1,
                            Some(text) if !js_trim(text).is_empty() => {
                                match index_entry(text, event.end, state, &session_id) {
                                    Ok(indexed) => row = indexed,
                                    Err(error) => {
                                        state.skipped_entries += 1;
                                        if error == IndexError::ToolReferenceLimit {
                                            // Navigation stays exact within a bounded memory
                                            // budget: report the skipped remainder rather than
                                            // pointing a tool result at an evicted, hidden
                                            // message.
                                            state.scope_truncated = true;
                                            state.next_file();
                                            return Flow::ContinueScan;
                                        }
                                    }
                                }
                            }
                            Some(_) => {}
                        }
                        if let Some(row) = row {
                            state.candidate_bytes += entry_bytes(&row);
                            let result = result_for(&row, query);
                            if state.candidate_bytes <= MAX_FILE_CACHE_BYTES {
                                state.candidate.push(row);
                            } else {
                                state.candidate = Vec::new();
                            }
                            page.results.extend(result);
                        }
                        if page.exhausted() {
                            Flow::BreakScan
                        } else {
                            Flow::Continue
                        }
                    },
                )?;
                match outcome {
                    LinesOutcome::BreakScan => break 'scan,
                    LinesOutcome::ContinueScan => continue 'scan,
                    LinesOutcome::Finished => {}
                }
                if state.offset < stamped.size {
                    break;
                }
                if state.candidate_bytes <= MAX_FILE_CACHE_BYTES {
                    self.remember(
                        path,
                        FileCache {
                            signature: stamped.signature,
                            rows: std::mem::take(&mut state.candidate),
                            bytes: state.candidate_bytes,
                        },
                    );
                }
                state.next_file();
            }
            if page.exhausted() {
                break;
            }
        }
        active.check()?;
        Ok(Scanned {
            results: page.results,
            scanned_files: state.file_index,
            total_files: state.files.len(),
            skipped_entries: state.skipped_entries,
            scope_truncated: state.scope_truncated,
            more: state.file_index < state.files.len() || !state.discovery.done,
        })
    }
}

/// What makes two requests the same search: the projects directory, the query and the scope.
fn fingerprint(root: &Path, query: &str, working_dir: &str, all_projects: bool) -> String {
    let scope = serde_json::json!([root.to_string_lossy(), query, working_dir, all_projects]);
    format!("{:x}", Sha256::digest(scope.to_string().as_bytes()))
}

fn read_error(error: std::io::Error) -> SearchError {
    SearchError::new(error.to_string())
}

/// Find transcripts only as far as the next one is needed (`discover`). Open directory listings
/// resume on the next page.
fn discover(
    state: &mut ScanState,
    page: &mut Page,
    active: &Active<'_>,
) -> Result<(), SearchError> {
    while !state.discovery.done && state.file_index >= state.files.len() && !page.exhausted() {
        active.check()?;
        if let Some(project_dir) = state.discovery.project_dir.as_mut() {
            let next = project_dir.next();
            page.discovered += 1;
            active.check()?;
            let Some(item) = next else {
                state.discovery.project_dir = None;
                continue;
            };
            let Ok(entry) = item else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_transcript = entry.file_type().is_ok_and(|kind| kind.is_file())
                && name.strip_suffix(".jsonl").is_some_and(is_safe_id);
            if is_transcript {
                if state.files.len() >= MAX_FILES {
                    state.scope_truncated = true;
                    state.discovery.done = true;
                    state.discovery.project_dir = None;
                    state.discovery.root_dir = None;
                } else if let Some(project_path) = &state.discovery.project_path {
                    state.files.push(project_path.join(&name));
                }
            }
            continue;
        }

        let project_path = if state.discovery.all_projects {
            if state.discovery.root_dir.is_none() {
                state.discovery.root_dir =
                    Some(std::fs::read_dir(&state.root).map_err(read_error)?);
            }
            active.check()?;
            let next = state.discovery.root_dir.as_mut().and_then(Iterator::next);
            page.discovered += 1;
            active.check()?;
            match next {
                None => {
                    state.discovery.done = true;
                    state.discovery.project_dir = None;
                    state.discovery.root_dir = None;
                    break;
                }
                Some(Err(_)) => continue,
                Some(Ok(entry)) => {
                    let name = entry.file_name();
                    let is_project = entry.file_type().is_ok_and(|kind| kind.is_dir())
                        && !name.to_string_lossy().starts_with('.');
                    if !is_project {
                        continue;
                    }
                    state.root.join(name)
                }
            }
        } else {
            match state.discovery.initial_project.take() {
                Some(project) => project,
                None => {
                    state.discovery.done = true;
                    break;
                }
            }
        };

        // An absent or unreadable project is simply not searched.
        let inside_root = real_path(&project_path)
            .ok()
            .is_some_and(|real| inside(&state.root, &real));
        active.check()?;
        if !inside_root {
            continue;
        }
        if let Ok(listing) = std::fs::read_dir(&project_path) {
            state.discovery.project_dir = Some(listing);
            state.discovery.project_path = Some(project_path);
        }
        active.check()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
