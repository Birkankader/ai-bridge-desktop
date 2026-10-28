//! What the session list shows about one transcript: a title, two timestamps, whether it is a
//! sidechain.
//!
//! Ports `backend/src/core/features/extractSessionInfo.ts` and its three test files
//! (`extractSessionInfo.test.ts`, `.cache.test.ts`, `.live-cache.test.ts`).
//!
//! Every value except `lastTimestamp` is decided by the entries at the START of the file, so the
//! forward scan stops as soon as the title is settled instead of parsing megabytes it would only
//! discard. `lastTimestamp` then comes from a small window at the END of the file (sessions are
//! ordered by it). The file is read line by line, never loaded whole (issue #19).
//!
//! The scans are plain blocking file reads; the async entry points run them on the blocking pool.
//! The tests that Node wrote against a mocked `fs/promises` (counting content reads, a read that
//! fails or races a writer) run here against real files and a read counter on the cache.

use super::file_version::FileVersion;
use super::js::{is_js_whitespace, is_truthy, js_len, js_trim};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// Window sizes tried, smallest first, when reading the end of the file for `lastTimestamp`.
///
/// A window starts mid-entry, so its first fragment fails to parse and is skipped; every later
/// line is complete. Across the 497 session files larger than 64KB the Node version was measured
/// on, the smallest window always held at least 3 complete entries, so it is the size that runs in
/// practice. The larger sizes exist because a single entry CAN exceed a window - a session whose
/// final entry is huge would otherwise fall back to a timestamp from the top of the file and sort
/// as though it were old. Widening is rare enough that its cost does not show up, and being wrong
/// here is silent, which is worse than being slow.
const TAIL_WINDOW_SIZES: [usize; 3] = [64 * 1024, 1024 * 1024, 8 * 1024 * 1024];

/// Session menus request the same tails repeatedly, including a second read while resolving the
/// visible page. Only the small derived metadata is retained.
const MAX_TAIL_CACHE_ENTRIES: usize = 1024;
const MAX_CACHED_TEXT_CHARS: usize = 4096;

/// Counted toward messageCount + lastTimestamp + (potentially) hasUserOrAssistant.
const COUNTED_TYPES: [&str; 5] = ["user", "assistant", "attachment", "system", "progress"];

/// First entry of these types decides isSidechain for the whole session (Cursor performRefresh
/// semantics).
const SIDECHAIN_GATE_TYPES: [&str; 4] = ["user", "assistant", "attachment", "system"];

/// The row of the list for one session. Field names and order are the wire contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionInfo {
    pub title: String,
    #[serde(rename = "lastTimestamp")]
    pub last_timestamp: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    /// How many entries the session holds, or `None` when the file was not read to the end.
    /// Counting entries means parsing every line, which is the single thing the forward scan stops
    /// early to avoid, so a session whose title was settled before the end reports `None` rather
    /// than a count that would be wrong. No caller renders this value today; it stays on the wire
    /// so a later change can fill it in without altering the shape.
    #[serde(rename = "messageCount")]
    pub message_count: Option<u64>,
    #[serde(rename = "isSidechain")]
    pub is_sidechain: bool,
}

/// What the end of a file says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TailScan {
    pub last_timestamp: Option<String>,
    pub summary: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Titles
// ---------------------------------------------------------------------------------------------

/// `(\s+)` -> one space, then trimmed: the whitespace clean-up that ends the tag removal.
fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars() {
        if is_js_whitespace(c) {
            if !in_run {
                out.push(' ');
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    js_trim(&out).to_owned()
}

/// End (exclusive) of `[^>]+>` starting at `from`: one or more non-`>` bytes, then `>`.
fn tag_end(bytes: &[u8], from: usize) -> Option<usize> {
    let close = bytes[from.min(bytes.len())..]
        .iter()
        .position(|b| *b == b'>')?
        + from;
    (close > from).then_some(close + 1)
}

/// Where a match of `<[^>]+>` (a tag) or `<[^>]+>[^<]*</[^>]+>` (a tag pair with its content)
/// that starts at `start` ends. Each part has exactly one way to match, so there is nothing to
/// backtrack over.
fn match_tag(bytes: &[u8], start: usize, with_content: bool) -> Option<usize> {
    let open_end = tag_end(bytes, start + 1)?;
    if !with_content {
        return Some(open_end);
    }
    let close = bytes[open_end..].iter().position(|b| *b == b'<')? + open_end;
    if bytes.get(close + 1) != Some(&b'/') {
        return None;
    }
    tag_end(bytes, close + 2)
}

/// `text.replace(/<[^>]+>[^<]*<\/[^>]+>/g, '')` (`with_content`) or `text.replace(/<[^>]+>/g, '')`.
fn strip_tags(text: &str, with_content: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut copied_to, mut i) = (0, 0);
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = match_tag(bytes, i, with_content) {
                out.push_str(&text[copied_to..i]);
                (copied_to, i) = (end, end);
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[copied_to..]);
    out
}

/// XML-style tags and the text inside them removed, whitespace collapsed. May leave nothing: a
/// slash command is recorded as `<command-name>/init</command-name>`, and text that is nothing but
/// system tags has no meaningful content, so the caller falls through to the next title candidate
/// instead of leaking the raw tags.
fn remove_system_tags(text: &str) -> String {
    collapse_whitespace(&strip_tags(&strip_tags(text, true), false))
}

/// The text of `<command-name>...</command-name>`, when the text holds one.
fn command_name(text: &str) -> Option<&str> {
    const OPEN: &str = "<command-name>";
    const CLOSE: &str = "</command-name>";
    let start = text.find(OPEN)? + OPEN.len();
    let end = text[start..].find(CLOSE)? + start;
    Some(&text[start..end])
}

/// Derive a title from a user message's text. A slash command is recorded as
/// `<command-name>/init</command-name>`, so we surface `/init` - mirroring the command chip the chat
/// renders rather than leaking raw tags or the expanded command prompt. Otherwise the text is
/// returned with system tags stripped, or `None` when nothing meaningful remains so the caller can
/// fall through to the next candidate.
fn derive_title_from_user_text(text: &str) -> Option<String> {
    if let Some(name) = command_name(text) {
        let name = js_trim(name).trim_start_matches('/');
        if !name.is_empty() {
            return Some(format!("/{name}"));
        }
    }
    let cleaned = remove_system_tags(js_trim(&text.replace('\n', " ")));
    (!cleaned.is_empty()).then_some(cleaned)
}

/// The text a message's `content` carries: the last `text` block of a block list, or the string.
fn extract_text_from_content(content: Option<&Value>) -> Option<String> {
    match content {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .rfind(|block| block.get("type").and_then(Value::as_str) == Some("text"))
            .and_then(|block| block.get("text"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// The forward scan
// ---------------------------------------------------------------------------------------------

struct HeadScan {
    created_at: String,
    last_timestamp: Option<String>,
    title: Option<String>,
    summary: Option<String>,
    message_count: u64,
    has_user_or_assistant: bool,
    is_sidechain: bool,
    /// The sidechain gate tripped, so the session is not shown at all.
    skip_session: bool,
    /// The scan consumed the whole file. This single fact answers two questions: messageCount is
    /// trustworthy, and the tail window holds nothing the scan has not already seen.
    read_to_end: bool,
}

fn non_empty_str<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// Read forward from the start of the file, stopping once the title is settled.
///
/// Reaching the end without stopping is the ordinary outcome for a short session, and it is what
/// makes messageCount trustworthy for those files.
fn scan_head(file: &Path) -> io::Result<HeadScan> {
    let mut reader = BufReader::with_capacity(64 * 1024, File::open(file)?);
    let mut scan = HeadScan {
        created_at: String::new(),
        last_timestamp: None,
        title: None,
        summary: None,
        message_count: 0,
        has_user_or_assistant: false,
        is_sidechain: false,
        skip_session: false,
        read_to_end: true,
    };
    let mut first_timestamp: Option<String> = None;
    let mut sidechain_gate_seen = false;
    let mut line = Vec::new();

    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let Some(entry) = super::read_jsonl::parse_line(&line).filter(Value::is_object) else {
            continue; // blank, malformed or not an entry
        };
        let kind = non_empty_str(&entry, "type");
        let timestamp = non_empty_str(&entry, "timestamp");

        if first_timestamp.is_none() {
            first_timestamp = timestamp.map(str::to_owned);
        }

        // A summary outranks the first prompt as a title, but finding one is NOT a reason to
        // stop: a summary carries no user or assistant entry, so stopping here would leave "does
        // this session hold a conversation at all" unanswered and mislabel the session Empty. The
        // scan records the summary and reads on until a prompt settles the title.
        if kind == Some("summary") {
            if scan.summary.is_none() {
                scan.summary = non_empty_str(&entry, "summary").map(str::to_owned);
            }
            continue;
        }

        let Some(kind) = kind.filter(|kind| COUNTED_TYPES.contains(kind)) else {
            continue;
        };

        scan.message_count += 1;
        if let Some(timestamp) = timestamp {
            scan.last_timestamp = Some(timestamp.to_owned());
        }

        if SIDECHAIN_GATE_TYPES.contains(&kind) && !sidechain_gate_seen {
            sidechain_gate_seen = true;
            scan.is_sidechain = is_truthy(entry.get("isSidechain"));
            if scan.is_sidechain {
                scan.skip_session = true;
                scan.read_to_end = false;
                break;
            }
        }

        if kind == "user" || kind == "assistant" {
            scan.has_user_or_assistant = true;
        }

        // Capture the first meaningful prompt from a real (non-meta) user message. A slash
        // command surfaces as its name ("/init"); a normal message uses its text with system tags
        // stripped. Entries that reduce to nothing (a bare system tag, an empty tool_result) are
        // skipped so the scan continues to the next real prompt.
        if kind == "user" && !is_truthy(entry.get("isMeta")) && scan.title.is_none() {
            let content = entry.get("message").and_then(|m| m.get("content"));
            let candidate = extract_text_from_content(content)
                .filter(|text| !text.is_empty())
                .and_then(|text| derive_title_from_user_text(&text));
            if let Some(candidate) = candidate {
                // The title is settled. Everything still missing (lastTimestamp, and a summary
                // should the file carry one) is recoverable from the tail.
                scan.title = Some(candidate);
                scan.read_to_end = false;
                break;
            }
        }
    }
    scan.created_at = first_timestamp.unwrap_or_default();
    Ok(scan)
}

// ---------------------------------------------------------------------------------------------
// The tail scan and its cache
// ---------------------------------------------------------------------------------------------

/// Walk a tail window backwards for the newest counted timestamp and a summary.
fn read_window(bytes: &[u8]) -> TailScan {
    let text = String::from_utf8_lossy(bytes);
    let mut scan = TailScan::default();
    for line in text.split('\n').rev() {
        let line = js_trim(line);
        if line.is_empty() {
            continue;
        }
        // Either the window cut this line in half, or the file holds a malformed one. Both are
        // skipped exactly as the forward scan does.
        let Some(entry) = serde_json::from_str::<Value>(line)
            .ok()
            .filter(Value::is_object)
        else {
            continue;
        };
        let kind = non_empty_str(&entry, "type");

        if kind == Some("summary") && scan.summary.is_none() {
            scan.summary = non_empty_str(&entry, "summary").map(str::to_owned);
            continue;
        }

        // Same rule as the forward scan: only a counted entry moves the clock.
        if scan.last_timestamp.is_none() && kind.is_some_and(|k| COUNTED_TYPES.contains(&k)) {
            scan.last_timestamp = non_empty_str(&entry, "timestamp").map(str::to_owned);
        }
    }
    scan
}

fn read_tail(file: &mut File, size: u64) -> io::Result<TailScan> {
    if size == 0 {
        return Ok(TailScan::default());
    }
    let mut result = TailScan::default();
    for window in TAIL_WINDOW_SIZES {
        let length = (window as u64).min(size);
        file.seek(SeekFrom::Start(size - length))?;
        let mut buffer = vec![0u8; length as usize];
        let mut filled = 0;
        while filled < buffer.len() {
            let read = file.read(&mut buffer[filled..])?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        result = read_window(&buffer[..filled]);

        // Widen only if the current window missed the newest counted entry.
        if result.last_timestamp.is_some() || length >= size {
            break;
        }
    }
    Ok(result)
}

struct CachedTail {
    version: FileVersion,
    result: TailScan,
}

type Slot = Arc<Mutex<Option<CachedTail>>>;

#[derive(Default)]
struct CacheState {
    tick: u64,
    /// path -> (last use, the file's slot). The slot is locked for the duration of a read, so
    /// callers asking for the same file at the same moment share that one read.
    slots: HashMap<PathBuf, (u64, Slot)>,
}

/// The tails of recently listed transcripts, valid for exactly the file version they were read
/// from: every request compares the open file's version, so an append, a rewrite or an atomic
/// replacement invalidates at once and nothing polls.
pub struct TailCache {
    max_entries: usize,
    state: Mutex<CacheState>,
    content_reads: AtomicUsize,
    /// Test hook: runs between reading a window and validating the version, where a writer can
    /// race the read.
    #[cfg(test)]
    after_read: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Default for TailCache {
    fn default() -> Self {
        Self::with_capacity(MAX_TAIL_CACHE_ENTRIES)
    }
}

impl TailCache {
    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            max_entries,
            state: Mutex::new(CacheState::default()),
            content_reads: AtomicUsize::new(0),
            #[cfg(test)]
            after_read: Mutex::new(None),
        }
    }

    /// How many times a file's content was read (not served from the cache).
    pub fn content_reads(&self) -> usize {
        self.content_reads.load(Ordering::SeqCst)
    }

    fn slot(&self, path: &Path) -> Slot {
        let mut state = lock(&self.state);
        state.tick += 1;
        let tick = state.tick;
        let used = state.slots.entry(path.to_owned()).or_default();
        used.0 = tick;
        let slot = Arc::clone(&used.1);
        if state.slots.len() > self.max_entries {
            // Least recently used out.
            if let Some(oldest) = state
                .slots
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(path, _)| path.clone())
            {
                state.slots.remove(&oldest);
            }
        }
        slot
    }

    /// The tail of `path`: the newest counted timestamp and a summary, if the window holds one.
    pub fn scan(&self, path: &Path) -> io::Result<TailScan> {
        let mut file = File::open(path)?;
        let meta = file.metadata()?;
        let version = FileVersion::of(&meta);

        let slot = self.slot(path);
        let mut cached = lock(&slot);
        if let Some(hit) = cached.as_ref().filter(|hit| hit.version == version) {
            return Ok(hit.result.clone());
        }
        *cached = None;

        self.content_reads.fetch_add(1, Ordering::SeqCst);
        let result = read_tail(&mut file, meta.len())?;
        #[cfg(test)]
        if let Some(hook) = lock(&self.after_read).as_ref() {
            hook();
        }

        // A writer may have appended/truncated while the read was in flight. Do not retain a
        // mixed snapshot under the original version.
        let unchanged = std::fs::metadata(path).is_ok_and(|now| FileVersion::of(&now) == version);
        let small = result.summary.as_deref().map_or(0, js_len)
            + result.last_timestamp.as_deref().map_or(0, js_len)
            <= MAX_CACHED_TEXT_CHARS;
        if unchanged && small {
            *cached = Some(CachedTail {
                version,
                result: result.clone(),
            });
        }
        Ok(result)
    }
}

fn global_tail_cache() -> &'static TailCache {
    static CACHE: OnceLock<TailCache> = OnceLock::new();
    CACHE.get_or_init(TailCache::default)
}

/// Read the last window of the file for the values the forward scan skipped.
///
/// A summary is looked for here as well as in the head: it is the higher-ranked title and the CLI
/// appends it, so stopping the forward scan early must not be able to lose one that sits at the
/// end of the file.
pub async fn scan_tail(file: &Path) -> io::Result<TailScan> {
    let file = file.to_owned();
    tokio::task::spawn_blocking(move || global_tail_cache().scan(&file))
        .await
        .map_err(io::Error::other)?
}

// ---------------------------------------------------------------------------------------------
// Putting it together
// ---------------------------------------------------------------------------------------------

/// [`extract_session_info`] against a given tail cache.
pub fn extract_session_info_with(cache: &TailCache, file: &Path) -> io::Result<SessionInfo> {
    let head = scan_head(file)?;

    if head.skip_session {
        return Ok(SessionInfo {
            title: "Sidechain Session".into(),
            last_timestamp: None,
            created_at: head.created_at,
            message_count: head.read_to_end.then_some(head.message_count),
            is_sidechain: true,
        });
    }

    // Reading to the end already produced every value, so opening the file a second time would
    // only re-read bytes the scan has seen.
    let tail = if head.read_to_end {
        TailScan::default()
    } else {
        cache.scan(file)?
    };

    // The scan stops early only once a real user prompt has settled the title, so any session that
    // stopped early demonstrably holds a conversation. That is what lets this check stand on
    // has_user_or_assistant alone: reaching here with the flag false means the scan saw the whole
    // file and found no conversation, and message_count is therefore a complete count.
    if !head.has_user_or_assistant {
        return Ok(SessionInfo {
            title: "Empty Session".into(),
            last_timestamp: None,
            created_at: head.created_at,
            message_count: Some(head.message_count),
            is_sidechain: true,
        });
    }

    let title = head
        .summary
        .or(tail.summary)
        .or(head.title)
        .unwrap_or_else(|| "No title".into());
    let last_timestamp = if head.read_to_end {
        head.last_timestamp
    } else {
        tail.last_timestamp.or(head.last_timestamp)
    };
    Ok(SessionInfo {
        title,
        last_timestamp,
        created_at: head.created_at,
        message_count: head.read_to_end.then_some(head.message_count),
        is_sidechain: head.is_sidechain,
    })
}

/// [`extract_session_info_with`] on the process-wide tail cache.
pub fn extract_session_info_blocking(file: &Path) -> io::Result<SessionInfo> {
    extract_session_info_with(global_tail_cache(), file)
}

/// The list row for one transcript. Rejects when the file cannot be read.
pub async fn extract_session_info(file: &Path) -> io::Result<SessionInfo> {
    let file = file.to_owned();
    tokio::task::spawn_blocking(move || extract_session_info_blocking(&file))
        .await
        .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    struct Fixture {
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
            }
        }

        fn jsonl(&self, lines: &[String]) -> PathBuf {
            self.jsonl_named("session.jsonl", lines)
        }

        fn jsonl_named(&self, name: &str, lines: &[String]) -> PathBuf {
            let path = self.dir.path().join(name);
            std::fs::write(&path, lines.join("\n")).unwrap();
            path
        }

        fn info(&self, lines: &[String]) -> SessionInfo {
            extract_session_info_with(&TailCache::default(), &self.jsonl(lines)).unwrap()
        }
    }

    fn line(value: Value) -> String {
        value.to_string()
    }

    fn user(uuid: &str, parent: Option<&str>, ts: &str, content: Value) -> String {
        line(json!({
            "uuid": uuid, "parentUuid": parent, "type": "user",
            "timestamp": ts, "message": { "content": content },
        }))
    }

    fn assistant(uuid: &str, parent: Option<&str>, ts: &str, text: &str) -> String {
        line(json!({
            "uuid": uuid, "parentUuid": parent, "type": "assistant",
            "timestamp": ts, "message": { "content": [{ "type": "text", "text": text }] },
        }))
    }

    fn text(text: &str) -> Value {
        json!([{ "type": "text", "text": text }])
    }

    // --- extractSessionInfo.test.ts ----------------------------------------------------------

    #[test]
    fn extracts_the_title_from_a_summary_entry() {
        let info = Fixture::new().info(&[
            user("u1", None, "2025-01-01T00:00:00Z", text("Hello world")),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Hi there"),
            line(
                json!({ "type": "summary", "leafUuid": "u2", "summary": "Greeting conversation" }),
            ),
        ]);
        assert_eq!(info.title, "Greeting conversation");
        // The first prompt settles the title on line 1, so the scan stops there and never counts
        // the rest. The summary is still found, from the tail.
        assert_eq!(info.message_count, None);
        assert!(!info.is_sidechain);
        assert_eq!(info.created_at, "2025-01-01T00:00:00Z");
    }

    #[test]
    fn uses_the_first_user_prompt_as_title_when_no_summary_exists() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                text("Build me a React app"),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Sure!"),
        ]);
        assert_eq!(info.title, "Build me a React app");
    }

    #[test]
    fn returns_no_title_when_no_summary_or_user_prompt_exists() {
        let info = Fixture::new().info(&[assistant("u1", None, "2025-01-01T00:00:00Z", "Hello")]);
        assert_eq!(info.title, "No title");
    }

    #[test]
    fn detects_a_sidechain_session_from_the_first_message() {
        let info = Fixture::new().info(&[line(json!({
            "uuid": "u1", "parentUuid": null, "type": "user", "timestamp": "2025-01-01T00:00:00Z",
            "isSidechain": true, "message": { "content": "test" },
        }))]);
        assert!(info.is_sidechain);
        assert_eq!(info.title, "Sidechain Session");
    }

    #[test]
    fn returns_empty_session_when_no_user_or_assistant_messages_exist() {
        let info = Fixture::new().info(&[line(json!({
            "uuid": "u1", "parentUuid": null, "type": "system",
            "timestamp": "2025-01-01T00:00:00Z", "message": { "content": "init" },
        }))]);
        assert_eq!(info.title, "Empty Session");
        assert!(info.is_sidechain);
    }

    #[test]
    fn extracts_last_timestamp_from_the_latest_message() {
        let info = Fixture::new().info(&[
            user("u1", None, "2025-01-01T00:00:00Z", text("Hi")),
            assistant("u2", Some("u1"), "2025-01-01T12:00:00Z", "Hello"),
            user("u3", Some("u2"), "2025-01-02T00:00:00Z", text("Bye")),
        ]);
        assert_eq!(info.last_timestamp.as_deref(), Some("2025-01-02T00:00:00Z"));
        assert_eq!(info.created_at, "2025-01-01T00:00:00Z");
    }

    #[test]
    fn skips_malformed_json_lines_gracefully() {
        let info = Fixture::new().info(&[
            "not valid json".into(),
            user("u1", None, "2025-01-01T00:00:00Z", text("Hello")),
            "{\"broken".into(),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Hi"),
        ]);
        assert_eq!(info.title, "Hello");
        // Stopped at the prompt, so nothing was counted past it.
        assert_eq!(info.message_count, None);
    }

    #[test]
    fn handles_string_content_in_messages() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!("Plain string content"),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Response"),
        ]);
        assert_eq!(info.title, "Plain string content");
    }

    #[test]
    fn removes_system_tags_from_the_user_prompt_title() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                text("<system-tag>hidden</system-tag>Build a web app"),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Sure"),
        ]);
        assert_eq!(info.title, "Build a web app");
    }

    #[test]
    fn skips_is_meta_user_messages_for_title_extraction() {
        let info = Fixture::new().info(&[
            line(json!({
                "uuid": "u1", "parentUuid": null, "type": "user", "isMeta": true,
                "timestamp": "2025-01-01T00:00:00Z", "message": { "content": text("Meta message") },
            })),
            user(
                "u2",
                Some("u1"),
                "2025-01-01T00:01:00Z",
                text("Real user message"),
            ),
            assistant("u3", Some("u2"), "2025-01-01T00:02:00Z", "Response"),
        ]);
        assert_eq!(info.title, "Real user message");
    }

    #[test]
    fn uses_the_slash_command_name_as_the_title_for_slash_command_sessions() {
        // The /init shape: the first user entry is the command tags. The title mirrors what the
        // chat renders as a command chip: "/init".
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!("<command-message>init</command-message>\n<command-name>/init</command-name>"),
            ),
            line(json!({
                "uuid": "u2", "parentUuid": "u1", "type": "user", "isMeta": true,
                "timestamp": "2025-01-01T00:01:00Z",
                "message": { "content": text("Please analyze this codebase and create a CLAUDE.md file") },
            })),
            assistant("u3", Some("u2"), "2025-01-01T00:02:00Z", "Done"),
        ]);
        assert_eq!(info.title, "/init");
    }

    #[test]
    fn normalizes_the_slash_prefix_when_extracting_the_command_name() {
        // command-name may arrive with or without a leading slash; the title is always "/name".
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!("<command-name>compact</command-name>"),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "ok"),
        ]);
        assert_eq!(info.title, "/compact");
    }

    #[test]
    fn never_leaks_raw_command_tags_as_the_title() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!("<command-message>compact</command-message>\n<command-name>/compact</command-name>"),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "ok"),
        ]);
        assert!(!info.title.contains('<'));
    }

    #[test]
    fn skips_a_non_command_tag_only_prompt_and_uses_the_next_meaningful_prompt() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!("<system-reminder>be careful</system-reminder>"),
            ),
            user(
                "u2",
                Some("u1"),
                "2025-01-01T00:01:00Z",
                text("What does this function do?"),
            ),
        ]);
        assert_eq!(info.title, "What does this function do?");
    }

    #[test]
    fn returns_no_title_when_only_non_command_tags_and_no_real_text_exist() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!("<system-reminder>nothing meaningful</system-reminder>"),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "ok"),
        ]);
        assert_eq!(info.title, "No title");
    }

    #[test]
    fn handles_empty_lines() {
        let info = Fixture::new().info(&[
            "".into(),
            user("u1", None, "2025-01-01T00:00:00Z", text("Hi")),
            "".into(),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Hello"),
        ]);
        assert_eq!(info.title, "Hi");
        assert_eq!(info.message_count, None);
    }

    #[test]
    fn uses_the_last_text_block_from_the_content_array_for_the_title() {
        let info = Fixture::new().info(&[
            user(
                "u1",
                None,
                "2025-01-01T00:00:00Z",
                json!([
                    { "type": "image", "data": "base64data" },
                    { "type": "text", "text": "First text" },
                    { "type": "text", "text": "Second text" },
                ]),
            ),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Response"),
        ]);
        assert_eq!(info.title, "Second text");
    }

    // Regression test for issue #19: large JSONL must not stall or exhaust memory.
    #[test]
    fn handles_multi_megabyte_jsonl_without_loading_the_whole_file() {
        let bulk = "A".repeat(1000);
        let mut lines = vec![user("u0", None, "2025-01-01T00:00:00Z", text("Start"))];
        for i in 1..=10_000 {
            let timestamp = format!("2025-01-{:02}T00:00:00Z", (i % 28) + 1);
            let kind = if i % 2 == 0 { "user" } else { "assistant" };
            lines.push(line(json!({
                "uuid": format!("u{i}"), "parentUuid": format!("u{}", i - 1), "type": kind,
                "timestamp": timestamp, "message": { "content": text(&bulk) },
            })));
        }
        lines.push(assistant(
            "uLast",
            Some("u10000"),
            "2025-12-31T23:59:59Z",
            "End",
        ));

        let info = Fixture::new().info(&lines);
        assert_eq!(info.title, "Start");
        // Counting would mean parsing all ~10MB, which is exactly what the early stop exists to
        // avoid, so a session this size reports no count at all rather than a wrong number.
        assert_eq!(info.message_count, None);
        assert_eq!(info.created_at, "2025-01-01T00:00:00Z");
        // Comes from the tail window, not the forward scan: the scan stopped on line 1.
        assert_eq!(info.last_timestamp.as_deref(), Some("2025-12-31T23:59:59Z"));
        assert!(!info.is_sidechain);
    }

    // Regression test for issue #19: sidechain detection should short-circuit.
    #[test]
    fn stops_reading_at_the_first_sidechain_entry_without_scanning_the_rest() {
        let mut lines = vec![line(json!({
            "uuid": "u1", "parentUuid": null, "type": "user", "timestamp": "2025-01-01T00:00:00Z",
            "isSidechain": true, "message": { "content": text("sidechain start") },
        }))];
        lines.extend(std::iter::repeat_n(
            "{\"broken json that should never be read".to_owned(),
            5000,
        ));
        let info = Fixture::new().info(&lines);
        assert_eq!(info.title, "Sidechain Session");
        assert!(info.is_sidechain);
    }

    #[test]
    fn counts_every_entry_when_the_file_is_read_to_the_end() {
        // No real user prompt means nothing settles the title early, so the scan runs to the end
        // and the count it produces covers the whole file.
        let info = Fixture::new().info(&[
            assistant("u1", None, "2025-01-01T00:00:00Z", "One"),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Two"),
        ]);
        assert_eq!(info.title, "No title");
        assert_eq!(info.message_count, Some(2));
        assert_eq!(info.last_timestamp.as_deref(), Some("2025-01-01T00:01:00Z"));
    }

    #[test]
    fn takes_a_summary_parked_at_the_end_of_a_large_file_as_the_title() {
        // The forward scan stops on line 1, far from the summary. Losing the summary would
        // silently downgrade the title to the raw first prompt.
        let bulk = "B".repeat(2000);
        let mut lines = vec![user(
            "u0",
            None,
            "2025-01-01T00:00:00Z",
            text("Raw first prompt"),
        )];
        for i in 1..=200 {
            lines.push(assistant(
                &format!("u{i}"),
                Some(&format!("u{}", i - 1)),
                "2025-02-01T00:00:00Z",
                &bulk,
            ));
        }
        lines.push(line(
            json!({ "type": "summary", "leafUuid": "u200", "summary": "Summarised topic" }),
        ));
        assert_eq!(Fixture::new().info(&lines).title, "Summarised topic");
    }

    #[test]
    fn widens_the_tail_window_when_the_final_entries_exceed_the_smallest_one() {
        // Both trailing entries are larger than the first window, so that window holds no
        // complete entry at all. Without widening, lastTimestamp would fall back to the top of
        // the file and the session would sort as old.
        let huge = "C".repeat(200_000);
        let info = Fixture::new().info(&[
            user("u1", None, "2025-01-01T00:00:00Z", text("Start")),
            assistant("u2", Some("u1"), "2025-06-01T00:00:00Z", &huge),
            assistant("u3", Some("u2"), "2025-12-31T23:59:59Z", &huge),
        ]);
        assert_eq!(info.title, "Start");
        assert_eq!(info.last_timestamp.as_deref(), Some("2025-12-31T23:59:59Z"));
    }

    #[test]
    fn ignores_a_non_counted_trailing_entry_when_deciding_last_timestamp() {
        // The forward scan only lets a counted entry move the clock; the tail window has to apply
        // the same rule or the two disagree.
        let info = Fixture::new().info(&[
            user("u1", None, "2025-01-01T00:00:00Z", text("Start")),
            assistant("u2", Some("u1"), "2025-06-01T00:00:00Z", "Reply"),
            line(json!({ "type": "file-history-snapshot", "timestamp": "2025-12-31T23:59:59Z" })),
        ]);
        assert_eq!(info.last_timestamp.as_deref(), Some("2025-06-01T00:00:00Z"));
    }

    #[test]
    fn a_missing_transcript_is_an_error() {
        let fixture = Fixture::new();
        let error =
            extract_session_info_blocking(&fixture.dir.path().join("nope.jsonl")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    // --- the title rules, on their own ---------------------------------------------------------

    #[test]
    fn tag_removal_follows_the_regular_expressions_it_replaces() {
        assert_eq!(remove_system_tags("<a>x</a>y"), "y");
        assert_eq!(remove_system_tags("keep <b>and drop</b> this"), "keep this");
        // A tag without a matching close tag goes, its text stays.
        assert_eq!(remove_system_tags("<br> line"), "line");
        // A lone '<' is text; so is an unclosed tag.
        assert_eq!(remove_system_tags("a < b"), "a < b");
        assert_eq!(remove_system_tags("x <unclosed"), "x <unclosed");
        // `[^>]+` takes a '<' along: "<<a>" is one tag.
        assert_eq!(remove_system_tags("<<a>rest"), "rest");
        // "<>" has nothing between the brackets, so it is not a tag.
        assert_eq!(remove_system_tags("a<>b"), "a<>b");
        // Whitespace collapses, including the characters JavaScript's \s counts.
        assert_eq!(remove_system_tags("a \n\t\u{a0}\u{feff} b"), "a b");
        assert_eq!(remove_system_tags("<x>only tags</x>"), "");
    }

    #[test]
    fn the_command_name_is_the_text_between_the_first_pair_of_tags() {
        assert_eq!(
            command_name("<command-name> /init </command-name>"),
            Some(" /init ")
        );
        assert_eq!(command_name("<command-name>open"), None);
        assert_eq!(command_name("no tags"), None);
        assert_eq!(
            derive_title_from_user_text("<command-name>//compact</command-name>").as_deref(),
            Some("/compact")
        );
        // An empty name falls through to the text rules, which leave nothing.
        assert_eq!(
            derive_title_from_user_text("<command-name> / </command-name>"),
            None
        );
    }

    #[test]
    fn newlines_become_spaces_in_a_title() {
        assert_eq!(
            derive_title_from_user_text("first line\nsecond line").as_deref(),
            Some("first line second line")
        );
    }

    // --- extractSessionInfo.cache.test.ts / extractSessionInfo.live-cache.test.ts ---------------

    const BEFORE: &str = "2026-09-08T12:00:00Z";
    const AFTER: &str = "2026-09-08T13:00:00Z";

    fn entry(timestamp: &str) -> String {
        format!("{}\n", json!({ "type": "user", "timestamp": timestamp }))
    }

    fn tail_fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("one.jsonl");
        std::fs::write(&file, entry(BEFORE)).unwrap();
        (dir, file)
    }

    fn append(file: &Path, text: &str) {
        std::fs::OpenOptions::new()
            .append(true)
            .open(file)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }

    #[test]
    fn does_no_content_reads_for_100_repeated_listings_of_an_unchanged_session() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        let first = cache.scan(&file).unwrap();
        for _ in 0..100 {
            assert_eq!(cache.scan(&file).unwrap(), first);
        }
        assert_eq!(cache.content_reads(), 1);
        assert_eq!(first.last_timestamp.as_deref(), Some(BEFORE));
    }

    #[test]
    fn invalidates_immediately_when_the_size_changes() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        cache.scan(&file).unwrap();
        append(&file, &entry(AFTER));
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(AFTER)
        );
        assert_eq!(cache.content_reads(), 2);
    }

    #[test]
    fn invalidates_immediately_when_only_the_modification_time_changes() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        cache.scan(&file).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(later)
            .unwrap();
        cache.scan(&file).unwrap();
        assert_eq!(cache.content_reads(), 2);
    }

    #[test]
    fn shares_one_content_read_for_concurrent_requests_of_the_same_version() {
        let (_dir, file) = tail_fixture();
        let cache = Arc::new(TailCache::default());
        let handles: Vec<_> = (0..10)
            .map(|_| {
                let (cache, file) = (Arc::clone(&cache), file.clone());
                std::thread::spawn(move || cache.scan(&file).unwrap())
            })
            .collect();
        for handle in handles {
            assert_eq!(
                handle.join().unwrap().last_timestamp.as_deref(),
                Some(BEFORE)
            );
        }
        assert_eq!(cache.content_reads(), 1);
    }

    #[test]
    fn does_not_cache_a_read_failure() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("late.jsonl");
        let cache = TailCache::default();
        assert_eq!(
            cache.scan(&file).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        std::fs::write(&file, entry(BEFORE)).unwrap();
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(BEFORE)
        );
        assert_eq!(cache.content_reads(), 1, "the failed open read no content");
    }

    #[test]
    fn does_not_cache_a_file_that_changes_while_being_read() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        let once = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let racing_file = file.clone();
        *lock(&cache.after_read) = Some(Box::new(move || {
            if once.swap(false, Ordering::SeqCst) {
                append(&racing_file, &entry(AFTER));
            }
        }));
        cache.scan(&file).unwrap();
        // The writer raced the first read, so its result was not retained under the old version.
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(AFTER)
        );
        assert_eq!(cache.content_reads(), 2);
        cache.scan(&file).unwrap();
        assert_eq!(cache.content_reads(), 2, "the settled version is cached");
    }

    #[test]
    fn evicts_old_files_so_opening_projects_does_not_grow_the_cache_indefinitely() {
        let dir = tempfile::tempdir().unwrap();
        let cache = TailCache::with_capacity(3);
        let files: Vec<PathBuf> = (0..4)
            .map(|i| {
                let file = dir.path().join(format!("{i}.jsonl"));
                std::fs::write(&file, entry(BEFORE)).unwrap();
                file
            })
            .collect();
        for file in &files {
            cache.scan(file).unwrap();
        }
        assert_eq!(cache.content_reads(), 4);
        cache.scan(&files[3]).unwrap();
        assert_eq!(cache.content_reads(), 4, "the newest is still cached");
        cache.scan(&files[0]).unwrap();
        assert_eq!(cache.content_reads(), 5, "the oldest was evicted");
    }

    #[test]
    fn shows_an_appended_message_and_summary_immediately() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(BEFORE)
        );
        append(
            &file,
            &format!(
                "{}{}\n",
                entry(AFTER),
                json!({ "type": "summary", "summary": "New title" })
            ),
        );
        assert_eq!(
            cache.scan(&file).unwrap(),
            TailScan {
                last_timestamp: Some(AFTER.into()),
                summary: Some("New title".into()),
            }
        );
    }

    // Replacement by a file of the same size and the same modification time can only be told
    // apart by the file's identity, which `std` exposes on Unix only (see `file_version`).
    #[cfg(unix)]
    #[test]
    fn detects_atomic_replacement_even_with_the_same_length_and_modification_time() {
        let (dir, file) = tail_fixture();
        let cache = TailCache::default();
        let stamp =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_767_225_600);
        let set_modified = |path: &Path| {
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(stamp)
                .unwrap();
        };
        set_modified(&file);
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(BEFORE)
        );

        let replacement = dir.path().join("replacement.jsonl");
        std::fs::write(&replacement, entry(AFTER)).unwrap();
        set_modified(&replacement);
        std::fs::rename(&replacement, &file).unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().len(),
            entry(BEFORE).len() as u64
        );
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(AFTER)
        );
    }

    #[test]
    fn invalidates_a_truncated_transcript_and_does_not_retain_its_previous_summary() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        append(
            &file,
            &format!("{}\n", json!({ "type": "summary", "summary": "Old title" })),
        );
        assert_eq!(
            cache.scan(&file).unwrap().summary.as_deref(),
            Some("Old title")
        );
        std::fs::write(&file, "").unwrap();
        assert_eq!(cache.scan(&file).unwrap(), TailScan::default());
    }

    #[test]
    fn tail_values_are_independent_copies() {
        let (_dir, file) = tail_fixture();
        let cache = TailCache::default();
        let mut first = cache.scan(&file).unwrap();
        first.last_timestamp = Some("mutated".into());
        assert_eq!(
            cache.scan(&file).unwrap().last_timestamp.as_deref(),
            Some(BEFORE)
        );
    }

    #[tokio::test]
    async fn the_async_entry_points_agree_with_the_blocking_ones() {
        let fixture = Fixture::new();
        let file = fixture.jsonl(&[
            user("u1", None, "2025-01-01T00:00:00Z", text("Hello")),
            assistant("u2", Some("u1"), "2025-01-01T00:01:00Z", "Hi"),
        ]);
        let info = extract_session_info(&file).await.unwrap();
        assert_eq!(info.title, "Hello");
        assert_eq!(
            scan_tail(&file).await.unwrap().last_timestamp.as_deref(),
            Some("2025-01-01T00:01:00Z")
        );
    }

    #[test]
    fn the_wire_shape_is_title_last_timestamp_created_at_message_count_is_sidechain() {
        let info = Fixture::new().info(&[user("u1", None, "2025-01-01T00:00:00Z", text("Hi"))]);
        assert_eq!(
            serde_json::to_string(&info).unwrap(),
            r#"{"title":"Hi","lastTimestamp":"2025-01-01T00:00:00Z","createdAt":"2025-01-01T00:00:00Z","messageCount":null,"isSidechain":false}"#
        );
    }
}
