//! App-owned journals. Every provider record stays intact; no Claude-shaped conversion occurs.
use super::compaction::context::Digested;
use crate::atlassian::review_repos;
use crate::{time, Paths};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

mod pages;
mod writer;
pub use pages::JournalPage;
pub use writer::WriterHold;

/// Each chat's live handle in this process, by its folder. See [`Store::shared`].
type Slot = Arc<Mutex<Weak<Mutex<Journal>>>>;
static LIVE: LazyLock<Mutex<HashMap<PathBuf, Slot>>> = LazyLock::new(Mutex::default);
const ALREADY_OPEN: &str = "This chat's journal is already open in this process.";
/// A compaction starts from the record before it. When anything was written since its plan was made,
/// the start would claim a head that is not the one before it, and the journal would not open again.
const MOVED_ON: &str =
    "The conversation moved on while compaction was prepared; nothing was changed.";

const INDEX_TAIL: usize = 256;
fn tail_hash(bytes: &[u8]) -> String {
    let start = bytes.len().saturating_sub(INDEX_TAIL);
    format!("{:x}", Sha256::digest(&bytes[start..]))
}
const UNREADABLE: &str = "Native journal has an unreadable record the conversation depends on; it was preserved. Start a new chat or repair a copy before resuming.";
/// Where the complete lines end: a process that dies mid-write leaves part of its last record behind.
fn complete_lines(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1)
}
/// The records of the complete lines, and how many lines could not be read.
fn parse_lines(bytes: &[u8]) -> (Vec<Value>, usize) {
    let mut skipped = 0usize;
    let records: Vec<Value> = bytes[..complete_lines(bytes)]
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .filter_map(|line| match serde_json::from_slice(line) {
            Ok(record) => Some(record),
            Err(_) => {
                skipped += 1;
                None
            }
        })
        .collect();
    (records, skipped)
}
/// The journal's records. One crash or one bad sector must not cost a conversation that ran for days,
/// so a line that cannot be read is left out, the same way a half-written last line is, as long as the
/// rest still makes a valid conversation. The file itself keeps every byte.
fn parse_records(bytes: &[u8], id: &str) -> Result<Vec<Value>, String> {
    parse_journal(bytes, id).map(|parsed| parsed.records)
}
/// A journal's records, and the lines left out because they reused a `seq`.
struct Parsed {
    records: Vec<Value>,
    /// Byte spans of the lines [`reused_seq`] left out; empty for a journal that was valid as it is.
    reused: Vec<std::ops::Range<usize>>,
}
fn parse_journal(bytes: &[u8], id: &str) -> Result<Parsed, String> {
    let (records, skipped) = parse_lines(bytes);
    if skipped > 0 && records.is_empty() {
        return Err(UNREADABLE.into());
    }
    let error = match super::compaction::context::validate(&records, Some(id)) {
        Ok(_) => {
            if skipped > 0 {
                tracing::warn!(
                    session = id,
                    skipped,
                    "native journal lines could not be read"
                );
            }
            return Ok(Parsed {
                records,
                reused: Vec::new(),
            });
        }
        Err(error) => error,
    };
    if let Some((records, reused)) = reused_seq(bytes) {
        if super::compaction::context::validate(&records, Some(id)).is_ok() {
            tracing::warn!(
                session = id,
                left_out = reused.len(),
                "native journal records reused a seq; they are left out"
            );
            return Ok(Parsed { records, reused });
        }
    }
    Err(if skipped > 0 {
        UNREADABLE.into()
    } else {
        error
    })
}
/// What releases up to 0.21.0 could leave in a journal. A background process that outlived its turn,
/// a child's notice or a restore wrote through a second handle, which counted `seq` on its own and
/// wrote numbers the journal already had, and the chat then never opened again. Such a record comes
/// after one with the same or a higher `seq`. Leaving those out gives back the one chain the chat was
/// written as: each handle kept its own records in memory, so a compaction's digest never covered a
/// record of the other. `None` when no record reused a `seq`.
fn reused_seq(bytes: &[u8]) -> Option<(Vec<Value>, Vec<std::ops::Range<usize>>)> {
    let mut records = Vec::new();
    let mut reused = Vec::new();
    let (mut head, mut start) = (0u64, 0usize);
    for line in bytes[..complete_lines(bytes)].split_inclusive(|b| *b == b'\n') {
        let span = start..start + line.len();
        start = span.end;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        // A line that cannot be read stays out the way `parse_lines` leaves it out, and stays in the file.
        let Ok(record) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        match record["seq"].as_u64() {
            Some(seq) if seq <= head => reused.push(span),
            Some(seq) => {
                head = seq;
                records.push(record);
            }
            None => records.push(record),
        }
    }
    (!reused.is_empty()).then_some((records, reused))
}
/// The repair of a journal [`reused_seq`] read: the file as it was is kept next to it once, under a name
/// that says which bytes it holds, and the journal is written again without the lines left out. Returns
/// the new bytes and the copy's name. The caller holds the [`WriterHold`].
fn leave_out_reused(
    dir: &Path,
    journal: &Path,
    bytes: &[u8],
    reused: &[std::ops::Range<usize>],
) -> std::io::Result<(Vec<u8>, String)> {
    let digest = format!("{:x}", Sha256::digest(bytes));
    let kept_as = format!("journal.before-repair-{}.jsonl", &digest[..16]);
    let copy = dir.join(&kept_as);
    // The journal changes only once a complete copy of it is on disk. The copy is written under a
    // temporary name, synced and only then given its name. A copy already under that name is compared
    // with the journal first: an earlier repair that stopped half way (a full disk, a crash, a release
    // that wrote the copy in place) may have left part of one there, and it is written again.
    let complete = match std::fs::read(&copy) {
        Ok(existing) => existing == bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if !complete {
        #[cfg(test)]
        if dir.join(".fail-repair-copy").exists() {
            return Err(std::io::Error::other("Injected repair copy failure"));
        }
        crate::settings::atomic_json::atomic_write_bytes(&copy, bytes, false)?;
    }
    let mut repaired = Vec::with_capacity(bytes.len());
    let mut at = 0;
    for span in reused {
        repaired.extend_from_slice(&bytes[at..span.start]);
        at = span.end;
    }
    // A half-written last line goes with the rest; the caller sets it aside as for any journal.
    repaired.extend_from_slice(&bytes[at..]);
    crate::settings::atomic_json::atomic_write_bytes(journal, &repaired, false)?;
    // Its byte spans named lines that moved.
    pages::forget(dir);
    Ok((repaired, kept_as))
}
/// Streaming records: a provider's frames and the text they carried, which the next durable event makes
/// durable with them. A crash loses at most the reply it was reading, and that reply is asked for again.
fn streamed(event: &Value) -> bool {
    matches!(
        event["type"].as_str(),
        Some(
            "provider_frame"
                | "text_delta"
                | "reasoning_delta"
                | "tool_output_delta"
                | "usage"
                | "provider_retry"
                | "provider_anomaly"
        )
    )
}
/// `metadata.json` whole or not at all: a crash or a full disk while it was written in place left a file
/// that refused every later send and delete of the chat.
fn write_metadata(path: &Path, meta: &Value) -> std::io::Result<()> {
    crate::settings::atomic_json::atomic_write_bytes(path, meta.to_string().as_bytes(), false)
}
/// What a running chat keeps in memory of a streaming record. Nothing reads those back, so a run of
/// them shrinks to the newest one, which still says how far the journal has come, and no frame is kept.
/// A chat that runs for days would otherwise hold every frame it ever received. The file stays complete,
/// and `Store::read` serves it.
fn keep_in_memory(records: &mut Vec<Value>, kinds: &mut Kinds, mut record: Value) {
    if streamed(&record["event"]) && record["event"]["type"] != "usage" {
        if let Some(object) = record.as_object_mut() {
            object.remove("provider");
        }
        if let Some(last) = records.last_mut() {
            if streamed(&last["event"]) && last["event"]["type"] != "usage" {
                *last = record;
                return;
            }
        }
    }
    kinds.note(records.len(), &record);
    records.push(record);
}

/// Where the records of each kind are in a journal's records, by event type, so that what a turn asks
/// of a long chat ("its last `turn_started`", "a notice said before", "the goal") reads those records
/// and not all of them. A streaming record that the next one replaces in memory has no place here;
/// every other record keeps its place for good.
#[derive(Clone, Default)]
struct Kinds(HashMap<String, Vec<usize>>);
impl Kinds {
    fn note(&mut self, at: usize, record: &Value) {
        let event = &record["event"];
        if streamed(event) && event["type"] != "usage" {
            return;
        }
        if let Some(kind) = event["type"].as_str() {
            self.0.entry(kind.to_owned()).or_default().push(at);
        }
    }
    fn at(&self, kind: &str) -> &[usize] {
        self.0.get(kind).map_or(&[], Vec::as_slice)
    }
}

/// Next to the journal of a chat whose goal is being worked on, holding the mode of its last turn. What
/// lets the app find those chats when it starts without reading every journal; the journal decides.
const GOAL_WORKING: &str = "goal-working.json";
/// What a journal handle could not save before it went away, next to the journal. `Store::open` takes
/// back the records that continue the journal and goes on from them.
const SET_ASIDE: &str = "journal.held.jsonl";
/// Past this many bytes waiting for the disk, a turn starts no new model request or tool until the
/// journal has room again. One reply and its tools are far smaller, so this is the bound on memory.
pub const HOLD_LIMIT: usize = 64 * 1024 * 1024;
/// One write while catching up: a nearly full disk still takes records a few at a time.
const HOLD_BATCH: usize = 1024 * 1024;
const FIRST_RETRY: Duration = Duration::from_millis(100);
const LAST_RETRY: Duration = Duration::from_secs(30);

/// How many closed chats keep their records in memory for their next turn.
const KEPT_CHATS: usize = 4;
/// Hears where a record went: see [`Journal::when_saved`].
pub(crate) type SavedWaiter = Box<dyn FnOnce(bool) + Send>;

/// What a closed handle had in memory, for the next `Store::open` of the same chat in this process. A
/// chat that ran for days has a journal far too long to read and parse again for every turn. It is
/// taken only while the file is still the one the handle left, by its length and times, with nothing
/// set aside next to it; otherwise the journal is read as before. Only the file's attributes are
/// looked at: opening a file that was just written to for reading waits while a virus scanner reads
/// all of it again, and that wait grows with the chat.
struct Kept {
    dir: PathBuf,
    file: FileState,
    tail: Vec<u8>,
    seq: u64,
    records: Vec<Value>,
    kinds: Kinds,
    digested: Digested,
    index: Index,
}
type KeptChats = std::sync::Arc<std::sync::Mutex<VecDeque<Kept>>>;
/// A file's length and times, read without opening it for reading.
#[derive(PartialEq)]
struct FileState {
    length: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
}
impl FileState {
    fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
        })
    }
}

/// Records in the journal's order that the disk refused so far. They are in `Journal::records` and
/// have their sequence numbers; only the file is behind.
#[derive(Default)]
struct Held {
    lines: VecDeque<Vec<u8>>,
    bytes: usize,
    error: Option<String>,
    delay: Duration,
    next_try: Option<Instant>,
    /// The list index waits for the journal to catch up: it must describe bytes on disk.
    index_behind: bool,
}
impl Held {
    fn push(&mut self, line: Vec<u8>) {
        self.bytes += line.len();
        self.lines.push_back(line);
    }
    fn failed(&mut self, error: String) {
        if self.error.as_deref() != Some(error.as_str()) {
            tracing::warn!(%error, records = self.lines.len(), "native journal is holding records");
        }
        self.error = Some(error);
        self.delay = (self.delay * 2).clamp(FIRST_RETRY, LAST_RETRY);
        self.next_try = Some(Instant::now() + self.delay);
    }
}
/// What the status line of a chat shows while its journal is behind.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HeldStatus {
    pub records: usize,
    pub bytes: usize,
    pub error: Option<String>,
}
/// What a set-aside file holds for a journal whose records are `records`.
struct SetAside {
    /// The records that carry on from the journal's head, in order, as (line, record).
    lines: Vec<(Vec<u8>, Value)>,
    /// The file's bytes, `None` when they could not be read.
    bytes: Option<Vec<u8>>,
    /// Every line of the file is one of `lines` or a record the journal already has, byte for byte
    /// the same record. Only then may the file go once `lines` are on disk.
    accounted: bool,
}
/// The set-aside file next to the journal, `None` when there is none. A read the disk refuses is tried
/// again a few times, since a scanner or a backup may hold the file for a moment. A line that cannot be
/// read, a record that does not follow on and everything after it are not taken; they make the file
/// one that is kept rather than removed.
fn set_aside(dir: &Path, records: &[Value]) -> Option<SetAside> {
    let path = dir.join(SET_ASIDE);
    let read = |path: &Path| {
        #[cfg(test)]
        if path.with_file_name(".fail-held-read").exists() {
            return Err(std::io::Error::other("Injected set-aside read failure"));
        }
        std::fs::read(path)
    };
    let mut tries = 0;
    let bytes = loop {
        match read(&path) {
            Ok(bytes) => break bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) if tries < 3 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50 * tries));
            }
            Err(error) => {
                tracing::warn!(%error, "records set aside by an earlier run could not be read");
                return Some(SetAside {
                    lines: Vec::new(),
                    bytes: None,
                    accounted: false,
                });
            }
        }
    };
    let head = records.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0);
    // The journal's records are in `seq` order.
    let in_journal = |record: &Value| {
        records
            .binary_search_by_key(&record["seq"].as_u64(), |r| r["seq"].as_u64())
            .is_ok_and(|at| records[at] == *record)
    };
    let (mut next, mut going_on, mut accounted) = (head + 1, true, true);
    let mut lines = Vec::new();
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        // A line without its end was cut off; what it holds cannot be trusted to be whole.
        let record = line
            .ends_with(b"\n")
            .then(|| serde_json::from_slice::<Value>(line).ok())
            .flatten();
        match record {
            Some(record) if going_on && record["seq"].as_u64() == Some(next) => {
                next += 1;
                lines.push((line.to_vec(), record));
            }
            Some(record) if record["seq"].as_u64().is_some_and(|seq| seq <= head) => {
                if !in_journal(&record) {
                    (going_on, accounted) = (false, false);
                }
            }
            _ => (going_on, accounted) = (false, false),
        }
    }
    Some(SetAside {
        lines,
        bytes: Some(bytes),
        accounted,
    })
}
/// A set-aside file this open could not take back whole is moved to a name of its own, which nothing
/// reads, replaces or removes, so every byte of it stays for the user. The records taken from it are
/// set aside again under the usual name until they are in the journal, so a crash before that loses
/// none of them either. Returns the name the file is kept under.
fn keep_set_aside(
    dir: &Path,
    bytes: Option<&[u8]>,
    taken: &[(Vec<u8>, Value)],
) -> std::io::Result<String> {
    let kept_as = match bytes {
        Some(bytes) => {
            let digest = format!("{:x}", Sha256::digest(bytes));
            format!("journal.held.kept-{}.jsonl", &digest[..16])
        }
        None => format!("journal.held.kept-unread-{}.jsonl", time::now_millis()),
    };
    // A rename: it needs no room on a disk that may be full, and the bytes are never copied.
    std::fs::rename(dir.join(SET_ASIDE), dir.join(&kept_as))?;
    if !taken.is_empty() {
        let lines = taken
            .iter()
            .flat_map(|(line, _)| line.iter().copied())
            .collect::<Vec<u8>>();
        if let Err(error) =
            crate::settings::atomic_json::atomic_write_bytes(&dir.join(SET_ASIDE), &lines, false)
        {
            // They are still in the kept file, and in memory until the journal takes them.
            tracing::warn!(%error, "records taken back could not be set aside again");
        }
    }
    Ok(kept_as)
}

/// Cache of the session-list fields. The append-only journal stays authoritative; this is accepted only when
/// [`Index::read`] finds the exact length and tail bytes it was built from.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    schema_version: u8,
    session_id: String,
    journal_bytes: u64,
    tail_sha256: String,
    title: String,
    created_at: Value,
    last_timestamp: Value,
    message_count: u64,
}
impl Index {
    fn from_bytes(session: &str, records: &[Value], bytes: &[u8], metadata_created: Value) -> Self {
        let title = records
            .iter()
            .find(|r| r["event"]["type"] == "turn_started")
            .and_then(|r| r["event"]["content"].as_str())
            .unwrap_or("New chat")
            .chars()
            .take(100)
            .collect();
        Self {
            schema_version: 1,
            session_id: session.into(),
            journal_bytes: bytes.len() as u64,
            tail_sha256: tail_hash(bytes),
            title,
            created_at: records
                .first()
                .map(|r| r["timestamp"].clone())
                .unwrap_or(metadata_created.clone()),
            last_timestamp: records
                .last()
                .map(|r| r["timestamp"].clone())
                .unwrap_or(metadata_created),
            message_count: records
                .iter()
                .filter(|r| {
                    matches!(
                        r["event"]["type"].as_str(),
                        Some("turn_started" | "assistant_message")
                    )
                })
                .count() as u64,
        }
    }
    fn write(&self, dir: &Path) {
        // The chat's writer and every list that brings the row up to date write it, at the same
        // time too: each from a file of its own, so a rename never moves another's half.
        static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let Ok(bytes) = serde_json::to_vec(self) else {
            return;
        };
        let temp = dir.join(format!(
            ".index.json.{}-{}.tmp",
            std::process::id(),
            WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        if std::fs::write(&temp, bytes).is_err()
            || std::fs::rename(&temp, dir.join("index.json")).is_err()
        {
            let _ = std::fs::remove_file(&temp);
        }
    }
    /// The cached row of the journal bytes currently on disk, or `None` when only the whole journal
    /// can say. A row the journal has grown past since it was written is brought up to it from the
    /// lines added since, as long as the bytes it was built from are still the start of the file, and
    /// written back. The writer leaves the row behind on every record the list does not show (a
    /// background process that ends, the stream of a turn that was cut off), and reading a journal of
    /// hundreds of MB whole for one row of the list held the list up for half a minute.
    fn read(dir: &Path, session: &str, journal: &Path) -> Option<Self> {
        let mut file = std::fs::File::open(journal).ok()?;
        let len = file.metadata().ok()?.len();
        let mut index: Self =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).ok()?).ok()?;
        if index.schema_version != 1
            || index.session_id != session
            || index.journal_bytes > len
            // The row of an empty journal has no first record to date the chat from.
            || (index.journal_bytes == 0 && len > 0)
        {
            return None;
        }
        let start = index.journal_bytes;
        file.seek(SeekFrom::Start(start.saturating_sub(INDEX_TAIL as u64)))
            .ok()?;
        let mut tail = vec![0; start.min(INDEX_TAIL as u64) as usize];
        file.read_exact(&mut tail).ok()?;
        if tail_hash(&tail) != index.tail_sha256 {
            return None;
        }
        if start == len {
            return Some(index);
        }
        index.catch_up(&file, len, tail)?;
        index.write(dir);
        Some(index)
    }
    /// Count the complete lines from `journal_bytes` up to `len` into the row, reading each without
    /// keeping it. `file` is at `journal_bytes`, and `tail` holds the bytes that end there. A
    /// half-written last line waits until it is complete; a line that cannot be read is `None`, and
    /// the whole journal decides what it means.
    fn catch_up(&mut self, file: &std::fs::File, len: u64, mut tail: Vec<u8>) -> Option<()> {
        use std::io::BufRead;
        #[derive(serde::Deserialize)]
        struct Line {
            #[serde(default)]
            timestamp: Value,
            event: LineEvent,
        }
        #[derive(serde::Deserialize)]
        struct LineEvent {
            #[serde(rename = "type")]
            kind: String,
            #[serde(default)]
            content: Value,
        }
        let mut reader =
            std::io::BufReader::with_capacity(1 << 20, file.take(len - self.journal_bytes));
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line).ok()?;
            if read == 0 || line.last() != Some(&b'\n') {
                break;
            }
            if !line.iter().all(u8::is_ascii_whitespace) {
                let record: Line = serde_json::from_slice(&line).ok()?;
                if matches!(
                    record.event.kind.as_str(),
                    "turn_started" | "assistant_message"
                ) {
                    // A row that counted nothing yet has not seen the turn its title comes from.
                    if self.message_count == 0 && record.event.kind == "turn_started" {
                        if let Some(content) = record.event.content.as_str() {
                            self.title = content.chars().take(100).collect();
                        }
                    }
                    self.message_count += 1;
                }
                self.last_timestamp = record.timestamp;
            }
            tail.extend_from_slice(&line);
            if tail.len() > INDEX_TAIL {
                let drain = tail.len() - INDEX_TAIL;
                tail.drain(..drain);
            }
            self.journal_bytes += read as u64;
        }
        self.tail_sha256 = tail_hash(&tail);
        Some(())
    }
    fn row(&self, id: &str, cwd: &str, title: String) -> Value {
        json!({"sessionId":id,"sessionDir":cwd,"cwd":cwd,"title":title,"createdAt":self.created_at,"lastTimestamp":self.last_timestamp,"messageCount":self.message_count,"isSidechain":false,"harness":"native","runtimeId":"native"})
    }
}

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
    /// A simulated run keeps no promise about a power cut, so it does not pay for one per record.
    relaxed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    kept: KeptChats,
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn identity(cwd: &str) -> Result<(String, String), String> {
    let path =
        std::fs::canonicalize(cwd).map_err(|_| "The native workspace directory is unavailable.")?;
    let original = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    let normalized = original.to_lowercase();
    #[cfg(not(windows))]
    let normalized = original.clone();
    Ok((
        format!("{:x}", Sha256::digest(normalized.as_bytes())),
        original,
    ))
}
/// One folder's native conversations, as the project list counts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeProject {
    pub cwd: String,
    pub session_count: usize,
    pub last_ms: i64,
    pub created_ms: i64,
}
impl Store {
    pub fn new(paths: &Paths) -> Self {
        Self {
            root: paths.data_dir().join("native-sessions"),
            relaxed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            kept: KeptChats::default(),
        }
    }
    pub(super) fn relax_sync(&self) {
        self.relaxed
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    pub fn directory(&self, cwd: &str, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err("Invalid native session ID.".into());
        }
        Ok(self.root.join(identity(cwd)?.0).join(id))
    }
    pub fn exists(&self, cwd: &str, id: &str) -> bool {
        self.directory(cwd, id)
            .is_ok_and(|d| d.join("journal.jsonl").is_file())
    }
    /// The folder holding every native conversation of one project.
    pub(crate) fn project_directory(&self, cwd: &str) -> Result<PathBuf, String> {
        Ok(self.root.join(identity(cwd)?.0))
    }
    /// Every project folder that holds native conversations, sorted for a stable search cursor.
    pub(crate) fn project_directories(&self) -> Result<Vec<PathBuf>, String> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err("Could not list native conversations.".into()),
        };
        let mut folders = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        folders.sort();
        Ok(folders)
    }
    /// Every folder that has a native conversation of its own. A delegated task's record and a
    /// chat that has only saved a model choice are not conversations. An unreadable entry is left
    /// out: the list is a convenience, and the folder can still be opened.
    pub fn projects(&self) -> Vec<NativeProject> {
        let mut projects = Vec::new();
        for folder in self.project_directories().unwrap_or_default() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut found: Option<NativeProject> = None;
            for entry in entries.flatten() {
                let dir = entry.path();
                let Ok(modified) = dir
                    .join("journal.jsonl")
                    .metadata()
                    .and_then(|m| m.modified())
                else {
                    continue;
                };
                let metadata: Value = std::fs::read(dir.join("metadata.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or(Value::Null);
                if metadata.get("delegation").is_some() {
                    continue;
                }
                let Some(cwd) = metadata["cwd"].as_str().filter(|cwd| !cwd.is_empty()) else {
                    continue;
                };
                // The reviewing agent's chats in a pull request's checkout are the app's own.
                if review_repos::is_checkout(cwd) {
                    continue;
                }
                let last_ms = modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_millis() as i64);
                let created_ms = metadata["createdAt"]
                    .as_str()
                    .and_then(time::millis_from_iso)
                    .unwrap_or(last_ms);
                let project = found.get_or_insert_with(|| NativeProject {
                    cwd: cwd.to_owned(),
                    session_count: 0,
                    last_ms,
                    created_ms,
                });
                project.session_count += 1;
                project.last_ms = project.last_ms.max(last_ms);
                project.created_ms = project.created_ms.min(created_ms);
            }
            projects.extend(found);
        }
        projects
    }
    /// Removes the chats the reviewing agent left in pull requests' checkouts that are gone. A
    /// review deletes its reviewers' chats when it ends, but not one whose id a failed turn never
    /// printed, nor any of a review the app's end cut short. Every chat of a project folder has
    /// the same folder, so the folder goes whole, and only once that checkout no longer exists:
    /// a review still reading its checkout keeps its chats. Answers how many folders went.
    pub fn delete_left_review_chats(&self) -> usize {
        let mut removed = 0;
        for folder in self.project_directories().unwrap_or_default() {
            if !super::search::is_plain(&folder) {
                continue;
            }
            let Some(cwd) = super::search::project_cwd(&folder) else {
                continue;
            };
            if !review_repos::is_checkout(&cwd) || Path::new(&cwd).exists() {
                continue;
            }
            self.kept
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .retain(|kept| !kept.dir.starts_with(&folder));
            if std::fs::remove_dir_all(&folder).is_err() {
                continue;
            }
            removed += 1;
            // The vectors `search_chats` kept of these chats go with them.
            if let (Some(data), Some(project)) = (self.root.parent(), folder.file_name()) {
                let _ =
                    std::fs::remove_dir_all(data.join(super::chat_search::INDEX_DIR).join(project));
            }
        }
        removed
    }
    /// Chats a goal may be working on, as (project, chat, mode of the last turn).
    pub fn goals_working(&self) -> Vec<(String, String, Option<String>)> {
        let mut found = Vec::new();
        for folder in self.project_directories().unwrap_or_default() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let dir = entry.path();
                let Ok(marker) = std::fs::read(dir.join(GOAL_WORKING)) else {
                    continue;
                };
                let id = entry.file_name().to_string_lossy().into_owned();
                let metadata: Value = std::fs::read(dir.join("metadata.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or(Value::Null);
                let Some(cwd) = metadata["cwd"].as_str().filter(|_| valid_id(&id)) else {
                    continue;
                };
                let mode = serde_json::from_slice::<Value>(&marker)
                    .ok()
                    .and_then(|marker| marker["mode"].as_str().map(str::to_owned));
                found.push((cwd.to_owned(), id, mode));
            }
        }
        found
    }
    pub fn read(&self, cwd: &str, id: &str) -> Result<Vec<Value>, String> {
        let path = self.directory(cwd, id)?.join("journal.jsonl");
        let bytes = std::fs::read(path).map_err(|_| "Native conversation could not be read.")?;
        parse_records(&bytes, id)
    }
    /// The one handle this process writes the chat through. A run, a background process that outlives
    /// it, a child's notice and a restore all get the same handle while any of them holds it, so every
    /// record takes the next `seq` of the one journal. Two handles would each count on their own: a
    /// second one writes a `seq` the first already used, and the chat never opens again.
    pub fn shared(&self, cwd: &str, id: &str) -> Result<Arc<Mutex<Journal>>, String> {
        let dir = self.directory(cwd, id)?;
        let slot = {
            let mut live = LIVE.lock().unwrap_or_else(|p| p.into_inner());
            live.retain(|_, slot| {
                Arc::strong_count(slot) > 1
                    || slot
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .strong_count()
                        > 0
            });
            Arc::clone(live.entry(dir).or_default())
        };
        // Per chat, so opening one long journal holds up no other chat.
        let mut slot = slot.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(journal) = slot.upgrade() {
            return Ok(journal);
        }
        let journal = Arc::new(Mutex::new(self.open_new(cwd, id)?));
        *slot = Arc::downgrade(&journal);
        Ok(journal)
    }
    /// A handle of its own, for a caller that knows nothing else in this process writes the chat.
    /// Refused while [`Store::shared`] has one: that is the second writer that breaks a journal.
    pub fn open(&self, cwd: &str, id: &str) -> Result<Journal, String> {
        let dir = self.directory(cwd, id)?;
        let slot = LIVE
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&dir)
            .cloned();
        if slot.is_some_and(|slot| {
            slot.lock()
                .unwrap_or_else(|p| p.into_inner())
                .strong_count()
                > 0
        }) {
            return Err(ALREADY_OPEN.into());
        }
        self.open_new(cwd, id)
    }
    fn open_new(&self, cwd: &str, id: &str) -> Result<Journal, String> {
        let dir = self.directory(cwd, id)?;
        std::fs::create_dir_all(&dir).map_err(|_| "Could not create native conversation.")?;
        // Before the first read: repairing a torn last line is a write too.
        let writer = WriterHold::acquire(&dir)?;
        let journal_path = dir.join("journal.jsonl");
        if let Some(kept) = self.take_kept(&dir, &journal_path, id) {
            let file = std::fs::OpenOptions::new()
                .append(true)
                .open(&journal_path)
                .map_err(|_| "Could not open native journal.")?;
            return Ok(Journal {
                relaxed: self.relaxed.load(std::sync::atomic::Ordering::SeqCst),
                file,
                seq: kept.seq,
                session_id: id.into(),
                records: kept.records,
                kinds: kept.kinds,
                digested: std::sync::Mutex::new(kept.digested),
                dir,
                index: kept.index,
                tail: kept.tail,
                forbidden: Vec::new(),
                held: Held::default(),
                saved: Vec::new(),
                kept: self.kept.clone(),
                _writer: writer,
            });
        }
        let bytes = match std::fs::read(&journal_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err("Native conversation could not be read.".into()),
        };
        let Parsed {
            mut records,
            reused,
        } = parse_journal(&bytes, id)?;
        // Records an older release wrote with a `seq` already used: the chain without them is the
        // conversation, so the file becomes that chain and keeps the old bytes beside it. A repair the
        // disk refuses changes nothing: the next open reads the same chain from the same file.
        let mut repaired = None;
        let bytes = if reused.is_empty() {
            bytes
        } else {
            match leave_out_reused(&dir, &journal_path, &bytes, &reused) {
                Ok((written, kept_as)) => {
                    repaired = Some((reused.len(), kept_as));
                    written
                }
                Err(error) => {
                    tracing::warn!(session = id, %error, "native journal could not be repaired");
                    bytes
                }
            }
        };
        // A half-written last line is set aside so the next record starts on a line of its own.
        let complete = complete_lines(&bytes);
        if complete < bytes.len() {
            std::fs::write(
                dir.join(format!("journal.incomplete-{}.bin", bytes.len())),
                &bytes[complete..],
            )
            .and_then(|_| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&journal_path)?
                    .set_len(complete as u64)
            })
            .map_err(|_| "Could not repair the native journal; it was preserved.")?;
        }
        let bytes = &bytes[..complete];
        // What a closed handle could not save continues this journal, or it stays out. The file goes
        // only when every record in it is in the journal: now, when the journal already has them all,
        // or once the records taken from it are written (`Journal::flush`). Anything else in it is kept
        // under a name of its own, and the chat says so.
        let mut held = Held::default();
        let mut kept_held = None;
        if let Some(found) = set_aside(&dir, &records) {
            let mut accounted = found.accounted;
            let mut taken = Vec::new();
            if !found.lines.is_empty() {
                let mut all = records.clone();
                all.extend(found.lines.iter().map(|(_, record)| record.clone()));
                if super::compaction::context::validate(&all, Some(id)).is_ok() {
                    records = all;
                    taken = found.lines;
                } else {
                    tracing::warn!(
                        session = id,
                        "records set aside by an earlier run do not fit"
                    );
                    accounted = false;
                }
            }
            if !accounted {
                let kept_as = keep_set_aside(&dir, found.bytes.as_deref(), &taken).map_err(|_| {
                    "Records an earlier run set aside could not be kept; they were left as they are."
                })?;
                tracing::warn!(
                    session = id,
                    taken_back = taken.len(),
                    %kept_as,
                    "records set aside by an earlier run were kept beside the journal"
                );
                kept_held = Some((taken.len(), kept_as));
            } else if taken.is_empty() {
                let _ = std::fs::remove_file(dir.join(SET_ASIDE));
            }
            for (line, _) in taken {
                held.push(line);
            }
        }
        let seq = records.last().and_then(|r| r["seq"].as_u64()).unwrap_or(0);
        let meta = dir.join("metadata.json");
        if !meta.exists() {
            write_metadata(&meta, &json!({"schemaVersion":1,"sessionId":id,"cwd":identity(cwd)?.1,"createdAt":time::iso_now()}))
                .map_err(|_| "Could not save native metadata.")?;
        }
        let metadata = self.metadata(cwd, id).ok().flatten().unwrap_or(Value::Null);
        let index = Index::from_bytes(id, &records, bytes, metadata["createdAt"].clone());
        let mut kinds = Kinds::default();
        let records = records.into_iter().fold(Vec::new(), |mut kept, record| {
            keep_in_memory(&mut kept, &mut kinds, record);
            kept
        });
        let tail = bytes[bytes.len().saturating_sub(INDEX_TAIL)..].to_vec();
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&journal_path)
            .map_err(|_| "Could not open native journal.")?;
        let mut journal = Journal {
            relaxed: self.relaxed.load(std::sync::atomic::Ordering::SeqCst),
            file,
            seq,
            session_id: id.into(),
            records,
            kinds,
            digested: Default::default(),
            dir,
            index,
            tail,
            forbidden: Vec::new(),
            held,
            saved: Vec::new(),
            kept: self.kept.clone(),
            _writer: writer,
        };
        if let Some((left_out, kept_as)) = repaired {
            // Said in the chat, so the user knows why a record may be missing and where the old file is.
            let run = format!("repair-{}", uuid::Uuid::new_v4());
            let event = json!({"type":"journal_repaired","leftOut":left_out,"keptAs":kept_as});
            if let Err(error) = journal.append(&run, event, None) {
                tracing::warn!(session = id, %error, "the journal repair could not be noted");
            }
        }
        if let Some((taken_back, kept_as)) = kept_held {
            // Said in the chat, after what was taken back, so the user knows a record may be missing
            // and which file in the chat's folder still holds it.
            let run = format!("held-{}", uuid::Uuid::new_v4());
            let event = json!({"type":"held_records_kept","takenBack":taken_back,"keptAs":kept_as});
            if let Err(error) = journal.append(&run, event, None) {
                tracing::warn!(session = id, %error, "the kept records could not be noted");
            }
        }
        if journal.holding() {
            journal.flush();
        }
        Ok(journal)
    }
    /// What the last handle of this chat left in memory, when the file is still the one it left.
    fn take_kept(&self, dir: &Path, journal: &Path, id: &str) -> Option<Kept> {
        let mut kept = {
            let mut all = self.kept.lock().unwrap_or_else(|p| p.into_inner());
            let at = all.iter().position(|kept| kept.dir == dir)?;
            all.remove(at)?
        };
        if dir.join(SET_ASIDE).exists() || FileState::of(journal)? != kept.file {
            return None;
        }
        super::compaction::context::validate_digested(&kept.records, Some(id), &mut kept.digested)
            .ok()?;
        Some(kept)
    }
    /// The delegation records of a chat whose last handle left them in memory, when the file is still
    /// the one it left: what the start of every turn asks, without reading the file.
    pub(super) fn kept_delegation(&self, dir: &Path) -> Option<Vec<Value>> {
        let all = self.kept.lock().unwrap_or_else(|p| p.into_inner());
        let kept = all.iter().find(|kept| kept.dir == dir)?;
        if dir.join(SET_ASIDE).exists() || FileState::of(&dir.join("journal.jsonl"))? != kept.file {
            return None;
        }
        let mut at: Vec<usize> = kept
            .kinds
            .0
            .iter()
            .filter(|(kind, _)| kind.starts_with("delegation_"))
            .flat_map(|(_, at)| at.iter().copied())
            .collect();
        at.sort_unstable();
        Some(at.into_iter().map(|at| kept.records[at].clone()).collect())
    }
    /// Keep this chat from being run by any other process while the result lives. `open` takes the same
    /// lock for as long as its journal lives, so this is for a caller that must hold the chat across
    /// more than one open: a headless run from its first check to its end.
    pub fn hold(&self, cwd: &str, id: &str) -> Result<WriterHold, String> {
        let dir = self.directory(cwd, id)?;
        std::fs::create_dir_all(&dir).map_err(|_| "Could not create native conversation.")?;
        WriterHold::acquire(&dir)
    }
    pub fn list(&self, cwd: &str) -> Result<Vec<Value>, String> {
        let mut rows = Vec::new();
        let Ok((hash, _)) = identity(cwd) else {
            return Ok(rows);
        };
        let entries = match std::fs::read_dir(self.root.join(hash)) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(rows),
            Err(_) => return Err("Could not list native conversations.".into()),
        };
        let mut children = std::collections::HashMap::<String, u64>::new();
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !valid_id(&id) {
                continue;
            }
            let dir = entry.path();
            let metadata: Value = std::fs::read(dir.join("metadata.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or(Value::Null);
            if let Some(delegation) = metadata.get("delegation") {
                // A child is no row of its own; its parent's row says how many it has.
                if let Some(root) = delegation["rootSessionId"].as_str() {
                    *children.entry(root.to_owned()).or_default() += 1;
                }
                continue;
            }
            let title_override = std::fs::read_to_string(dir.join("title.txt")).ok();
            let journal = dir.join("journal.jsonl");
            // A directory without a journal is a chat's saved model choice, not a conversation.
            if !journal.is_file() {
                continue;
            }
            if let Some(index) = Index::read(&dir, &id, &journal) {
                let title = title_override.unwrap_or_else(|| index.title.clone());
                rows.push(index.row(&id, cwd, title));
                continue;
            }
            let parsed = std::fs::read(&journal)
                .map_err(|_| "Native conversation could not be read.".to_string())
                .and_then(|bytes| parse_records(&bytes, &id).map(|records| (bytes, records)));
            match parsed {
                Ok((bytes, records)) => {
                    let index =
                        Index::from_bytes(&id, &records, &bytes, metadata["createdAt"].clone());
                    index.write(&dir);
                    let title = title_override.unwrap_or_else(|| index.title.clone());
                    rows.push(index.row(&id, cwd, title));
                }
                Err(error) => {
                    tracing::warn!(session_id=%id,"native history is unreadable; listing preserved metadata");
                    let title =
                        title_override.unwrap_or_else(|| "Interrupted native conversation".into());
                    let mut row = json!({"sessionId":id,"sessionDir":cwd,"cwd":cwd,"title":title,"createdAt":metadata["createdAt"],"lastTimestamp":metadata["createdAt"],"messageCount":0,"isSidechain":false,"harness":"native","runtimeId":"native"});
                    row["historyError"] = json!(error);
                    rows.push(row);
                }
            }
        }
        for row in &mut rows {
            if let Some(count) = row["sessionId"].as_str().and_then(|id| children.get(id)) {
                row["childCount"] = json!(count);
            }
        }
        Ok(rows)
    }
    /// The chat's `metadata.json`, or `None` before it has one. A file a crash or a full disk left
    /// unreadable is put together again from the journals ([`Store::rebuild_metadata`]) instead of
    /// refusing every send, rename and delete of the chat, and the unreadable file is kept beside it.
    fn metadata(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Native metadata cannot be read".into()),
        };
        if let Some(meta) = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .filter(Value::is_object)
        {
            return Ok(Some(meta));
        }
        let rebuilt = self.rebuild_metadata(cwd, id)?;
        let kept = path.with_file_name(format!("metadata.unreadable-{}.json", time::now_millis()));
        let _ = std::fs::rename(&path, kept);
        write_metadata(&path, &rebuilt).map_err(|_| "Native metadata cannot be saved")?;
        tracing::warn!(
            session = id,
            "native metadata could not be read; rebuilt from the journals"
        );
        Ok(Some(rebuilt))
    }
    /// What `metadata.json` held, from the records that said it: when the chat started from its first
    /// record, and whose task it is from the accepted tasks of the chats of this project, the first one
    /// as `delegation` and the later ones as `followUps`. Only the chat's own model choice is lost; it
    /// uses the active profile again.
    fn rebuild_metadata(&self, cwd: &str, id: &str) -> Result<Value, String> {
        use std::io::BufRead;
        let dir = self.directory(cwd, id)?;
        let created = std::fs::File::open(dir.join("journal.jsonl"))
            .ok()
            .and_then(|file| {
                let mut line = String::new();
                std::io::BufReader::new(file).read_line(&mut line).ok()?;
                serde_json::from_str::<Value>(&line).ok()
            })
            .map(|record| record["timestamp"].clone())
            .filter(Value::is_string)
            .unwrap_or_else(|| json!(time::iso_now()));
        let mut meta =
            json!({"schemaVersion":1,"sessionId":id,"cwd":identity(cwd)?.1,"createdAt":created});
        let mut owned = Vec::new();
        for entry in std::fs::read_dir(self.project_directory(cwd)?)
            .into_iter()
            .flatten()
            .flatten()
        {
            let Some(parent) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if parent == id || !valid_id(&parent) || !entry.path().join("journal.jsonl").is_file() {
                continue;
            }
            let Ok(records) = self.read_delegation(cwd, &parent) else {
                continue;
            };
            owned.extend(
                records
                    .into_iter()
                    .filter(|r| {
                        r["event"]["type"] == "delegation_task_accepted"
                            && r["event"]["task"]["childSessionId"] == id
                    })
                    .map(|r| r["event"]["delegation"].clone()),
            );
        }
        let mut owned = owned.into_iter();
        if let Some(first) = owned.next() {
            meta["delegation"] = first;
            let later = owned.collect::<Vec<_>>();
            if !later.is_empty() {
                meta["followUps"] = json!(later);
            }
        }
        Ok(meta)
    }
    pub fn delegation(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        Ok(self
            .metadata(cwd, id)?
            .and_then(|meta| meta.get("delegation").cloned()))
    }
    fn follow_ups(&self, cwd: &str, id: &str) -> Result<Vec<Value>, String> {
        Ok(self
            .metadata(cwd, id)?
            .and_then(|meta| meta["followUps"].as_array().cloned())
            .unwrap_or_default())
    }
    /// The ownership record of one task of a child. `delegation` is the first task's and never
    /// changes; each follow-up adds its own under `followUps`.
    pub fn task_delegation(
        &self,
        cwd: &str,
        id: &str,
        task: &str,
    ) -> Result<Option<Value>, String> {
        let first = self.delegation(cwd, id)?;
        if first.as_ref().is_none_or(|first| first["taskId"] == task) {
            return Ok(first);
        }
        let later = self.follow_ups(cwd, id)?;
        Ok(later.into_iter().find(|entry| entry["taskId"] == task))
    }
    /// The ownership record of the child's most recent task.
    pub fn latest_delegation(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        match self.follow_ups(cwd, id)?.pop() {
            Some(latest) => Ok(Some(latest)),
            None => self.delegation(cwd, id),
        }
    }
    pub fn has_follow_ups(&self, cwd: &str, id: &str) -> Result<bool, String> {
        Ok(!self.follow_ups(cwd, id)?.is_empty())
    }
    pub fn add_follow_up(&self, cwd: &str, id: &str, delegation: &Value) -> Result<(), String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        let mut meta = self
            .metadata(cwd, id)?
            .ok_or("Native metadata cannot be read")?;
        if meta.get("delegation").is_none() {
            return Err("Only an owned task can be followed up".into());
        }
        match meta["followUps"].as_array_mut() {
            Some(entries) => entries.push(delegation.clone()),
            None => meta["followUps"] = json!([delegation]),
        }
        write_metadata(&path, &meta).map_err(|_| "Native task metadata cannot be saved".to_owned())
    }
    /// The model this chat chose (`{profileId, model}`), else `None` for the active profile.
    pub fn model_choice(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        Ok(self
            .metadata(cwd, id)?
            .and_then(|meta| meta.get("model").filter(|model| model.is_object()).cloned()))
    }
    /// Store this chat's own model choice. A chat that has not started yet gets its metadata; no
    /// journal is created, so nothing appears in the session list before its first message. A file
    /// that cannot be parsed is first put together again from the journals.
    pub fn set_model_choice(&self, cwd: &str, id: &str, choice: &Value) -> Result<(), String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        let mut meta = match self.metadata(cwd, id)? {
            Some(meta) => meta,
            None => {
                json!({"schemaVersion":1,"sessionId":id,"cwd":identity(cwd).map(|(_, path)| path).unwrap_or_default(),"createdAt":time::iso_now()})
            }
        };
        match choice {
            Value::Null => {
                meta.as_object_mut().unwrap().remove("model");
            }
            choice => meta["model"] = choice.clone(),
        }
        write_metadata(&path, &meta).map_err(|_| "Native model choice cannot be saved".to_owned())
    }
    pub fn ensure_root(&self, cwd: &str, id: &str) -> Result<(), String> {
        if self.delegation(cwd, id)?.is_some() {
            return Err("Owned native tasks cannot be sent to, renamed or deleted independently. Open the parent task detail.".into());
        }
        if self.directory(cwd, id)?.join("deletion.json").exists() {
            return Err("This chat was not deleted completely. Delete it again to finish.".into());
        }
        Ok(())
    }
    pub fn set_delegation(&self, cwd: &str, id: &str, delegation: &Value) -> Result<(), String> {
        let path = self.directory(cwd, id)?.join("metadata.json");
        let mut meta = self
            .metadata(cwd, id)?
            .ok_or("Native metadata cannot be read")?;
        if meta.get("delegation").is_some() {
            return Err("Native task ownership is immutable".into());
        }
        meta["delegation"] = delegation.clone();
        write_metadata(&path, &meta).map_err(|_| "Native task metadata cannot be saved".into())
    }
    pub fn rename(&self, cwd: &str, id: &str, title: &str) -> Result<(), String> {
        self.ensure_root(cwd, id)?;
        if !self.exists(cwd, id) {
            return Err("Session not found".into());
        }
        std::fs::write(self.directory(cwd, id)?.join("title.txt"), title)
            .map_err(|_| "Could not rename native conversation.".into())
    }
    /// Whether this chat has a title of its own, typed by the user or generated.
    pub(crate) fn has_title(&self, cwd: &str, id: &str) -> bool {
        self.directory(cwd, id)
            .is_ok_and(|dir| dir.join("title.txt").exists())
    }
    /// A title the app generated. The file is only ever created here, so a title the user typed
    /// meanwhile stays; `false` says so. A generated title is replaced by `rename` like any other.
    pub(crate) fn set_title_if_absent(
        &self,
        cwd: &str,
        id: &str,
        title: &str,
    ) -> Result<bool, String> {
        self.ensure_root(cwd, id)?;
        if !self.exists(cwd, id) {
            return Err("Session not found".into());
        }
        let opened = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.directory(cwd, id)?.join("title.txt"));
        match opened {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(title.as_bytes())
                    .map_err(|_| "Could not save the chat title.".to_owned())?;
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(_) => Err("Could not save the chat title.".into()),
        }
    }
    pub fn delete(&self, cwd: &str, id: &str) -> Result<(), String> {
        let dir = self.validated_delete_directory(cwd, id)?;
        self.kept
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|kept| kept.dir != dir);
        std::fs::remove_dir_all(&dir).map_err(|_| "Could not delete native conversation.")?;
        // The vectors `search_chats` kept of this chat's turns go with it.
        if let (Some(data), Some(project)) =
            (self.root.parent(), dir.parent().and_then(Path::file_name))
        {
            let _ = std::fs::remove_file(
                data.join(super::chat_search::INDEX_DIR)
                    .join(project)
                    .join(format!("{id}.json")),
            );
        }
        Ok(())
    }
    /// A deletion path is checked as a real directory chain, never just a lexical prefix.
    pub fn validated_delete_directory(&self, cwd: &str, id: &str) -> Result<PathBuf, String> {
        let dir = self.directory(cwd, id)?;
        let project = dir.parent().ok_or("Invalid native session parent")?;
        for path in dir.ancestors().filter(|path| path.is_absolute()) {
            let metadata = std::fs::symlink_metadata(path)
                .map_err(|_| "Native deletion ancestor is missing")?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("Native deletion target contains a link or non-directory".into());
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return Err("Native deletion target contains a reparse point".into());
                }
            }
        }
        let root =
            std::fs::canonicalize(&self.root).map_err(|_| "Native session root is unavailable")?;
        let canonical_project =
            std::fs::canonicalize(project).map_err(|_| "Native session project is unavailable")?;
        let canonical_dir =
            std::fs::canonicalize(&dir).map_err(|_| "Native deletion target is unavailable")?;
        if canonical_project.parent() != Some(root.as_path())
            || canonical_dir.parent() != Some(canonical_project.as_path())
        {
            return Err("Native deletion target escapes session storage".into());
        }
        Ok(dir)
    }
}
pub struct Journal {
    file: std::fs::File,
    seq: u64,
    pub session_id: String,
    pub records: Vec<Value>,
    /// Where each kind of record is in `records`.
    kinds: Kinds,
    /// What validating `records` has read so far, so the next request's check reads only what is new.
    digested: std::sync::Mutex<Digested>,
    pub dir: PathBuf,
    index: Index,
    tail: Vec<u8>,
    /// Literal text no record of this handle may hold: the values of this run's `request_secret`
    /// answers. Memory only; the handle ends with the run.
    forbidden: Vec<String>,
    held: Held,
    /// Who waits to hear that a record is on disk, by its sequence number ([`Journal::when_saved`]).
    saved: Vec<(u64, SavedWaiter)>,
    relaxed: bool,
    kept: KeptChats,
    /// No other process writes this journal while this handle exists.
    _writer: WriterHold,
}
impl Drop for Journal {
    /// The last chance for what the disk refused: one more try, then a file of its own, which the next
    /// `Store::open` takes back. Only when neither can be written is it gone, and the log says so.
    fn drop(&mut self) {
        if self.holding() {
            self.flush();
        }
        if !self.holding() {
            self.keep();
            return;
        }
        let bytes = self
            .held
            .lines
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<u8>>();
        // Whole or not at all, and synced before it takes the name: the file it replaces may hold
        // records of an earlier run that are among these.
        let save = || {
            #[cfg(test)]
            if self.dir.join(".fail-held-save").exists() {
                return Err(std::io::Error::other("Injected set-aside save failure"));
            }
            crate::settings::atomic_json::atomic_write_bytes(
                &self.dir.join(SET_ASIDE),
                &bytes,
                false,
            )
        };
        let saved = save();
        let on_disk = saved.is_ok();
        if let Err(error) = saved {
            tracing::error!(
                session = %self.session_id,
                records = self.held.lines.len(),
                %error,
                "native journal records could not be saved and are lost"
            );
        }
        for (_, waiter) in std::mem::take(&mut self.saved) {
            waiter(on_disk);
        }
    }
}
impl Journal {
    /// Hands what this handle has in memory to the next open of the chat, see [`Kept`]. Not when
    /// another handle has written to the file since this one was opened.
    fn keep(&mut self) {
        let Some(file) = FileState::of(&self.dir.join("journal.jsonl")) else {
            return;
        };
        if file.length != self.index.journal_bytes {
            return;
        }
        let kept = Kept {
            dir: self.dir.clone(),
            file,
            tail: std::mem::take(&mut self.tail),
            seq: self.seq,
            records: std::mem::take(&mut self.records),
            kinds: std::mem::take(&mut self.kinds),
            digested: std::mem::take(
                self.digested
                    .get_mut()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            ),
            index: self.index.clone(),
        };
        let mut all = self.kept.lock().unwrap_or_else(|p| p.into_inner());
        all.retain(|other| other.dir != kept.dir);
        all.push_back(kept);
        while all.len() > KEPT_CHATS {
            all.pop_front();
        }
    }
    /// From now on no record of this run can contain this value, whatever produced the record.
    pub(crate) fn forbid(&mut self, value: &str) {
        self.forbidden
            .extend(super::secrets::journal_needles(value));
        // Longest first, so a value inside a longer one does not leave the rest of it behind.
        self.forbidden
            .sort_by_key(|needle| std::cmp::Reverse(needle.len()));
    }
    /// Write complete lines. What a failed try left behind is cut off again, so that a later try never
    /// joins two records on one line or writes one twice. If it cannot be cut now, the next try cuts it
    /// first, and a crash before that leaves a torn or complete last line, which `Store::open` handles.
    fn write(&mut self, lines: &[u8], durable: bool) -> Result<(), String> {
        #[cfg(test)]
        if let Ok(marker) = std::fs::read(self.dir.join(".fail-journal-write")) {
            if marker == b"partial" {
                let _ = self.file.write_all(&lines[..lines.len() / 2]);
            }
            let _ = self.cut();
            return Err("Injected journal write failure".into());
        }
        let written = self.file.write_all(lines).and_then(|_| {
            if durable && !self.relaxed {
                self.file.sync_data()
            } else {
                Ok(())
            }
        });
        written.map_err(|error| {
            let _ = self.cut();
            error.to_string()
        })
    }
    /// Back to what is known to be on disk. A file shorter than that is not this journal any more:
    /// nothing is added to it, and growing it would fill the gap with zeros.
    fn cut(&self) -> Result<(), String> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(self.dir.join("journal.jsonl"))
            .map_err(|error| error.to_string())?;
        let length = file.metadata().map_err(|error| error.to_string())?.len();
        if length < self.index.journal_bytes {
            return Err("The journal file is shorter than what was written to it.".into());
        }
        if length > self.index.journal_bytes {
            file.set_len(self.index.journal_bytes)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
    /// Lines are on disk now: from here on a retry leaves them alone.
    fn written(&mut self, lines: &[u8]) {
        self.tail.extend_from_slice(lines);
        if self.tail.len() > INDEX_TAIL {
            let drain = self.tail.len() - INDEX_TAIL;
            self.tail.drain(..drain);
        }
        self.index.journal_bytes = self.index.journal_bytes.saturating_add(lines.len() as u64);
        self.index.tail_sha256 = tail_hash(&self.tail);
    }
    /// Try to catch up with the held records, in order. The handle is opened again, since the old one
    /// may be what went bad. Each batch is synced before it counts.
    fn flush(&mut self) {
        let result = (|| -> Result<(), String> {
            self.cut()?;
            self.file = std::fs::OpenOptions::new()
                .append(true)
                .open(self.dir.join("journal.jsonl"))
                .map_err(|error| error.to_string())?;
            while !self.held.lines.is_empty() {
                let mut size = 0;
                let count = self
                    .held
                    .lines
                    .iter()
                    .take_while(|line| {
                        let fits = size == 0 || size + line.len() <= HOLD_BATCH;
                        size += line.len();
                        fits
                    })
                    .count();
                let batch = self
                    .held
                    .lines
                    .iter()
                    .take(count)
                    .flatten()
                    .copied()
                    .collect::<Vec<u8>>();
                self.write(&batch, true)?;
                self.written(&batch);
                self.held.lines.drain(..count);
                self.held.bytes -= batch.len();
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                tracing::info!(session = %self.session_id, "native journal caught up");
                let index_behind = self.held.index_behind;
                self.held = Held::default();
                if index_behind {
                    self.index.write(&self.dir);
                }
                // Every record of a set-aside file this handle found is in the journal now: `open`
                // took the file back whole or kept it under a name of its own.
                let _ = std::fs::remove_file(self.dir.join(SET_ASIDE));
            }
            Err(error) => self.held.failed(error),
        }
        self.tell_saved();
    }
    /// Whether records wait for the disk.
    pub fn holding(&self) -> bool {
        !self.held.lines.is_empty()
    }
    /// Whether so much waits for the disk that a turn should start nothing new.
    pub(crate) fn over_limit(&self) -> bool {
        self.held.bytes > HOLD_LIMIT
    }
    /// One more try once the backoff allows it. `true` when nothing waits for the disk.
    pub fn retry(&mut self) -> bool {
        if self.holding() && self.held.next_try.is_none_or(|next| Instant::now() >= next) {
            self.flush();
        }
        !self.holding()
    }
    pub fn held_status(&self) -> Option<HeldStatus> {
        self.holding().then(|| HeldStatus {
            records: self.held.lines.len(),
            bytes: self.held.bytes,
            error: self.held.error.clone(),
        })
    }
    /// The sequence number of the last record on disk: what the disk refused is always the newest
    /// records, in order.
    fn saved_through(&self) -> u64 {
        self.seq.saturating_sub(self.held.lines.len() as u64)
    }
    /// Calls `waiter` once record `seq` is on disk: with `true` when it is in the journal, or in the file
    /// a closing handle sets what the disk refused aside in, which the next open takes back; with
    /// `false` when neither took it and it is gone. At once when it is on disk already. The call comes
    /// with this journal locked, so a waiter must not lock a journal.
    pub(crate) fn when_saved(&mut self, seq: u64, waiter: SavedWaiter) {
        if seq <= self.saved_through() {
            waiter(true);
        } else {
            self.saved.push((seq, waiter));
        }
    }
    /// Tells the waiters whose records reached the disk.
    fn tell_saved(&mut self) {
        let through = self.saved_through();
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.saved)
            .into_iter()
            .partition(|(seq, _)| *seq <= through);
        self.saved = later;
        for (_, waiter) in now {
            waiter(true);
        }
    }
    /// The records of one kind, oldest first. Every kind is there but the streaming frames and deltas
    /// that replace each other in memory (`usage` is there).
    pub fn of_kind<'a>(&'a self, kind: &str) -> impl DoubleEndedIterator<Item = &'a Value> + 'a {
        self.kinds.at(kind).iter().map(|at| &self.records[*at])
    }
    /// The records of these kinds, in the journal's order.
    pub fn of_kinds(&self, kinds: &[&str]) -> Vec<&Value> {
        let mut at: Vec<usize> = kinds
            .iter()
            .flat_map(|kind| self.kinds.at(kind).iter().copied())
            .collect();
        at.sort_unstable();
        at.into_iter().map(|at| &self.records[at]).collect()
    }
    /// The last record of a kind and where it is in `records`.
    pub fn last_of(&self, kind: &str) -> Option<(usize, &Value)> {
        self.kinds
            .at(kind)
            .last()
            .map(|at| (*at, &self.records[*at]))
    }
    /// Save a line now, or hold it behind the ones that already wait.
    fn save(&mut self, line: Vec<u8>, durable: bool) {
        if self.holding() {
            self.held.push(line);
            self.retry();
            return;
        }
        match self.write(&line, durable) {
            Ok(()) => self.written(&line),
            Err(error) => {
                self.held.push(line);
                self.held.failed(error);
            }
        }
    }
    /// Record the mode the goal now works in, whole or not at all, because the next start goes on in
    /// the mode this file names. When the write fails, a marker left from before is removed (it may
    /// name an earlier mode) and the error is returned: the caller then stops the goal from going on
    /// by itself, since a crash would otherwise start a turn with permissions the user took back.
    pub fn mark_goal_working(&self, mode: &str) -> Result<(), String> {
        let path = self.dir.join(GOAL_WORKING);
        // A disk that refuses both the write and the removal of the old marker.
        #[cfg(test)]
        if self.dir.join(".fail-goal-working").exists() {
            return Err("The goal's permission mode could not be saved: injected failure".into());
        }
        crate::settings::atomic_json::atomic_write_bytes(
            &path,
            json!({"mode":mode}).to_string().as_bytes(),
            false,
        )
        .map_err(|error| {
            let _ = std::fs::remove_file(&path);
            format!("The goal's permission mode could not be saved: {error}")
        })
    }
    pub fn append(
        &mut self,
        run: &str,
        event: Value,
        provider: Option<Value>,
    ) -> Result<Value, String> {
        #[cfg(test)]
        if event["type"]
            .as_str()
            .is_some_and(|name| self.dir.join(format!(".fail-event-{name}")).exists())
        {
            return Err("Injected native event persistence failure".into());
        }
        if event["type"] == "compaction_started"
            && event["sourceHeadSeq"].as_u64() != Some(self.seq)
        {
            return Err(MOVED_ON.into());
        }
        let (mut event, mut provider) = (event, provider);
        if !self.forbidden.is_empty() {
            super::secrets::scrub_value(&mut event, &self.forbidden);
            if let Some(provider) = &mut provider {
                super::secrets::scrub_value(provider, &self.forbidden);
            }
        }
        self.seq += 1;
        let mut record = json!({"schemaVersion":1,"runtimeId":"native","sessionId":self.session_id,"runId":run,"seq":self.seq,"timestamp":time::iso_now(),"event":event});
        if let Some(p) = provider {
            record["provider"] = p;
        }
        let line = format!("{record}\n");
        // A write the disk refuses does not fail the record: it waits in order and the chat goes on.
        self.save(line.into_bytes(), !streamed(&record["event"]));
        let first = self.records.is_empty();
        keep_in_memory(&mut self.records, &mut self.kinds, record.clone());
        // The sidecar is best-effort cache data; the journal above is the durable record.
        self.index.last_timestamp = record["timestamp"].clone();
        if first {
            self.index.created_at = record["timestamp"].clone();
        }
        match record["event"]["type"].as_str() {
            Some("turn_started") => {
                let earlier = self.kinds.at("turn_started").len() > 1;
                if !earlier {
                    if let Some(content) = record["event"]["content"].as_str() {
                        self.index.title = content.chars().take(100).collect();
                    }
                }
                self.index.message_count = self.index.message_count.saturating_add(1);
            }
            Some("assistant_message") => {
                self.index.message_count = self.index.message_count.saturating_add(1);
            }
            Some("goal_updated")
                if !matches!(
                    record["event"]["status"].as_str(),
                    Some("active" | "waiting")
                ) =>
            {
                let _ = std::fs::remove_file(self.dir.join(GOAL_WORKING));
            }
            _ => {}
        }
        // Only list-visible changes rewrite the sidecar. Streaming deltas stay in the
        // authoritative journal; a stale index fails its byte/tail check and is rebuilt.
        if first
            || matches!(
                record["event"]["type"].as_str(),
                Some("turn_started" | "assistant_message" | "turn_ended")
            )
        {
            if self.holding() {
                self.held.index_behind = true;
            } else {
                self.index.write(&self.dir);
            }
        }
        Ok(record)
    }
}

/// Validated context, shared by ordinary chat and manual compaction.
pub fn messages(records: &[Value]) -> Result<Vec<Value>, String> {
    super::compaction::context::messages(records)
}
/// The provider view for a chat turn, including image attachments from this journal's folder.
pub fn messages_in(journal: &Journal) -> Result<Vec<Value>, String> {
    super::compaction::context::messages_in(&journal.records, &journal.dir)
}
/// The same view with the profile's image capability applied; text-file content is always read.
pub fn messages_for_turn(
    journal: &Journal,
    image_input: bool,
    style: super::compaction::context::TurnStyle,
) -> Result<Vec<Value>, String> {
    use super::compaction::context;
    context::messages_for_turn(
        &journal.records,
        &context::ViewKinds::of(journal.of_kinds(context::VIEW_KINDS)),
        &mut journal
            .digested
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
        &journal.dir,
        image_input,
        style,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shared_turn(journal: &Mutex<Journal>, run: &str) {
        let mut journal = journal.lock().unwrap();
        journal
            .append(
                run,
                json!({"type":"turn_started","messageId":run,"content":run}),
                None,
            )
            .unwrap();
        journal
            .append(run, json!({"type":"turn_ended","status":"completed"}), None)
            .unwrap();
    }
    /// The reviewing agent's chats in a pull request's checkout are never on the list of folders,
    /// and once the checkout is gone they are removed; the user's own chats stay.
    #[test]
    fn review_chats_are_not_listed_and_go_once_their_checkout_is_gone() {
        let home = tempfile::tempdir().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let own = temp.path().join("my-project");
        let review = temp
            .path()
            .join(format!("ai-bridge-review-{}", uuid::Uuid::new_v4()));
        for (folder, chat) in [(&own, "mine"), (&review, "reviewer")] {
            std::fs::create_dir(folder).unwrap();
            let journal = store.shared(folder.to_str().unwrap(), chat).unwrap();
            shared_turn(&journal, "one");
        }
        let listed = || {
            store
                .projects()
                .into_iter()
                .map(|project| PathBuf::from(project.cwd))
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(), vec![std::fs::canonicalize(&own).unwrap()]);
        let review_folder = store.project_directory(review.to_str().unwrap()).unwrap();
        // A review still reading its checkout keeps its chats.
        assert_eq!(store.delete_left_review_chats(), 0);
        assert!(review_folder.is_dir());
        std::fs::remove_dir_all(&review).unwrap();
        assert_eq!(store.delete_left_review_chats(), 1);
        assert!(!review_folder.exists());
        assert!(store.exists(own.to_str().unwrap(), "mine"));
        assert_eq!(listed(), vec![std::fs::canonicalize(&own).unwrap()]);
    }
    /// A1: a background process keeps the handle of the turn that started it and writes its end long
    /// after later turns wrote theirs. Every writer gets the one handle, so no `seq` is used twice and
    /// the chat opens again.
    #[test]
    fn a_writer_that_outlives_its_turn_shares_the_one_handle_and_the_chat_opens_again() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let first = store.shared(cwd, "chat").unwrap();
        shared_turn(&first, "one");
        // What the background process of the first turn holds on to.
        let process = Arc::clone(&first);
        drop(first);
        let second = store.shared(cwd, "chat").unwrap();
        assert!(Arc::ptr_eq(&second, &process));
        shared_turn(&second, "two");
        // A second handle of its own is the writer that broke the journal: refused.
        assert_eq!(store.open(cwd, "chat").err().as_deref(), Some(ALREADY_OPEN));
        process
            .lock()
            .unwrap()
            .append(
                "one",
                json!({"type":"process_ended","processId":"p","command":"watch","exitCode":0,"stopped":true,"bytes":0}),
                None,
            )
            .unwrap();
        drop((second, process));
        let records = store.read(cwd, "chat").unwrap();
        let seqs = records
            .iter()
            .map(|r| r["seq"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(seqs, (1..=5).collect::<Vec<_>>());
        let reopened = store.shared(cwd, "chat").unwrap();
        shared_turn(&reopened, "three");
        drop(reopened);
        assert_eq!(store.read(cwd, "chat").unwrap().len(), 7);
    }
    /// A1, the journals an older release broke: the record that reused a `seq` is left out, the file
    /// becomes the chain without it and keeps its old bytes beside it, and the chat goes on.
    #[test]
    fn a_journal_an_older_release_wrote_a_seq_twice_into_opens_again_and_keeps_its_old_bytes() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let journal = store.shared(cwd, "broken").unwrap();
        shared_turn(&journal, "one");
        shared_turn(&journal, "two");
        let dir = journal.lock().unwrap().dir.clone();
        drop(journal);
        let file = dir.join("journal.jsonl");
        let record = |run: &str, seq: u64, event: Value| json!({"schemaVersion":1,"runtimeId":"native","sessionId":"broken","runId":run,"seq":seq,"timestamp":time::iso_now(),"event":event});
        // The first turn's own handle wrote its background process's end with the `seq` after its own
        // last record, which the second turn had used; the next turn went on from the file's head.
        let stray = record(
            "one",
            3,
            json!({"type":"process_ended","processId":"p","command":"watch","exitCode":0,"stopped":true,"bytes":0}),
        );
        let started = record(
            "three",
            5,
            json!({"type":"turn_started","messageId":"three","content":"three"}),
        );
        let ended = record(
            "three",
            6,
            json!({"type":"turn_ended","status":"completed"}),
        );
        let mut broken = std::fs::read(&file).unwrap();
        broken.extend_from_slice(format!("{stray}\n{started}\n{ended}\n").as_bytes());
        std::fs::write(&file, &broken).unwrap();
        let seqs = |records: &[Value]| {
            records
                .iter()
                .map(|r| r["seq"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        // Reading shows the chain and leaves the file alone.
        assert_eq!(
            seqs(&store.read(cwd, "broken").unwrap()),
            (1..=6).collect::<Vec<_>>()
        );
        assert_eq!(std::fs::read(&file).unwrap(), broken);
        assert!(store.list(cwd).unwrap()[0]["historyError"].is_null());
        // Opening it to write repairs it once and says so in the chat.
        let journal = store.shared(cwd, "broken").unwrap();
        shared_turn(&journal, "four");
        drop(journal);
        let digest = format!("{:x}", Sha256::digest(&broken));
        let kept = format!("journal.before-repair-{}.jsonl", &digest[..16]);
        assert_eq!(std::fs::read(dir.join(&kept)).unwrap(), broken);
        assert!(!std::fs::read_to_string(&file)
            .unwrap()
            .contains("process_ended"));
        let records = store.read(cwd, "broken").unwrap();
        assert_eq!(seqs(&records), (1..=9).collect::<Vec<_>>());
        assert_eq!(
            records[6]["event"],
            json!({"type":"journal_repaired","leftOut":1,"keptAs":kept})
        );
        // The file is a valid journal again on its own, with nothing left out.
        let (all, skipped) = parse_lines(&std::fs::read(&file).unwrap());
        assert_eq!((all.len(), skipped), (9, 0));
        assert!(super::super::compaction::context::validate(&all, Some("broken")).is_ok());
        // A journal whose chain is still invalid without those records stays refused and untouched.
        let other = store.shared(cwd, "other").unwrap();
        shared_turn(&other, "one");
        drop(other);
        let other_file = store.directory(cwd, "other").unwrap().join("journal.jsonl");
        let mut bad = std::fs::read(&other_file).unwrap();
        let stray = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"other","runId":"one","seq":1,"timestamp":time::iso_now(),"event":{"type":"hook_notice","message":"m"}});
        let foreign = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"someone-else","runId":"x","seq":3,"timestamp":time::iso_now(),"event":{"type":"hook_notice","message":"m"}});
        bad.extend_from_slice(format!("{stray}\n{foreign}\n").as_bytes());
        std::fs::write(&other_file, &bad).unwrap();
        assert!(store.shared(cwd, "other").is_err());
        assert_eq!(std::fs::read(&other_file).unwrap(), bad);
    }
    /// A compaction whose plan was made before another record arrived would claim the wrong head and
    /// make the journal invalid. It is refused and nothing is written.
    #[test]
    fn a_compaction_start_that_is_not_right_after_its_head_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let journal = store.shared(cwd, "chat").unwrap();
        shared_turn(&journal, "one");
        let start = |head: u64| json!({"type":"compaction_started","compactionId":"c","sourceHeadSeq":head,"coveredThroughSeq":head,"beforeContextJsonBytes":1});
        assert_eq!(
            journal
                .lock()
                .unwrap()
                .append("c", start(1), None)
                .err()
                .as_deref(),
            Some(MOVED_ON)
        );
        journal.lock().unwrap().append("c", start(2), None).unwrap();
        drop(journal);
        assert_eq!(store.read(cwd, "chat").unwrap().len(), 3);
    }
    #[test]
    fn native_session_delete_rejects_a_retargeted_project_ancestor() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let cwd = project.path().to_str().unwrap();
        let dir = store.open(cwd, "root").unwrap().dir.clone();
        let project_dir = dir.parent().unwrap().to_path_buf();
        let moved = home.path().join("moved-session-project");
        std::fs::rename(&project_dir, &moved).unwrap();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&moved, &project_dir);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&moved, &project_dir);
        if linked.is_err() {
            return;
        }
        assert!(store.validated_delete_directory(cwd, "root").is_err());
        assert!(moved.join("root").is_dir());
    }
    #[test]
    fn journal_reload_preserves_provider_fields_sequence_and_uncertain_intent() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "crashed").unwrap();
        journal
            .append(
                "old",
                json!({"type":"turn_started","messageId":"u","content":"fix"}),
                None,
            )
            .unwrap();
        journal.append("old",json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":"edit","type":"function","function":{"name":"write_file","arguments":"{}"}}]}}),Some(json!({"raw":{"unknown":{"nested":[1,2,3]}}}))).unwrap();
        journal
            .append(
                "old",
                json!({"type":"tool_intent","toolCallId":"edit","name":"write_file"}),
                None,
            )
            .unwrap();
        // Model a crash after application but before recording its result. Opening the journal
        // only reads data; it neither executes nor retries the persisted intent.
        std::fs::write(project.path().join("changed.txt"), "already changed").unwrap();
        drop(journal);
        let mut reopened = store.open(cwd, "crashed").unwrap();
        let records = store.read(cwd, "crashed").unwrap();
        assert_eq!(
            records[1]["provider"]["raw"]["unknown"]["nested"],
            json!([1, 2, 3])
        );
        let context = messages(&records).unwrap();
        assert!(!context.iter().any(|m| m.get("tool_calls").is_some()));
        assert!(context.iter().any(|m| m["content"]
            .as_str()
            .is_some_and(|s| s.contains("interrupted"))));
        let event = reopened
            .append(
                "new",
                json!({"type":"turn_started","content":"inspect"}),
                None,
            )
            .unwrap();
        assert_eq!(event["seq"], 4);
        assert_eq!(
            std::fs::read_to_string(project.path().join("changed.txt")).unwrap(),
            "already changed"
        );
    }
    #[test]
    fn invalid_ids_and_unreadable_journals_are_never_reopened_for_writing() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        for id in ["../escape", "a:b", "CON.", "a/b", ""] {
            assert!(store.directory(cwd, id).is_err());
        }
        let dir = store.directory(cwd, "torn").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("journal.jsonl");
        std::fs::write(&file, "{incomplete\n").unwrap();
        assert!(store.open(cwd, "torn").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "{incomplete\n");
        let file = dir.join("journal.jsonl");
        std::fs::write(&file, "{\"seq\":1}\n").unwrap();
        assert!(store.open(cwd, "torn").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "{\"seq\":1}\n");
    }
    #[test]
    fn a_half_written_last_line_is_set_aside_and_the_chat_goes_on() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "crash").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","content":"Hello"}),
                None,
            )
            .unwrap();
        let file = journal.dir.join("journal.jsonl");
        let dir = journal.dir.clone();
        drop(journal);
        let complete = std::fs::read(&file).unwrap();
        let mut torn = complete.clone();
        torn.extend_from_slice(b"{\"schemaVersion\":1,\"seq\":2,\"ev");
        std::fs::write(&file, &torn).unwrap();
        // Reading never changes the file.
        assert_eq!(store.read(cwd, "crash").unwrap().len(), 1);
        assert_eq!(std::fs::read(&file).unwrap(), torn);
        assert!(store.list(cwd).unwrap()[0]["historyError"].is_null());
        let mut journal = store.open(cwd, "crash").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), complete);
        assert_eq!(
            std::fs::read(dir.join(format!("journal.incomplete-{}.bin", torn.len()))).unwrap(),
            &torn[complete.len()..]
        );
        journal
            .append(
                "run",
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
        drop(journal);
        let records = store.read(cwd, "crash").unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[1]["seq"], 2);
    }
    #[test]
    fn one_unreadable_line_in_the_middle_does_not_cost_the_chat() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "bad-sector").unwrap();
        for text in ["one", "two", "three"] {
            journal
                .append("run", json!({"type":"text_delta","text":text}), None)
                .unwrap();
        }
        let file = journal.dir.join("journal.jsonl");
        drop(journal);
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        std::fs::write(&file, format!("{}\n{{bad\n{}\n", lines[0], lines[2])).unwrap();
        assert_eq!(store.read(cwd, "bad-sector").unwrap().len(), 2);
        assert!(store.open(cwd, "bad-sector").is_ok());
    }
    #[test]
    fn a_running_chat_keeps_no_frames_in_memory_and_the_file_keeps_them_all() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "long").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","content":"Hello"}),
                None,
            )
            .unwrap();
        for index in 0..100 {
            journal
                .append(
                    "run",
                    json!({"type":"provider_frame"}),
                    Some(json!({"raw":{"frame":index}})),
                )
                .unwrap();
            journal
                .append("run", json!({"type":"text_delta","text":"x"}), None)
                .unwrap();
        }
        // The newest one stays, so the journal's head is still known.
        assert_eq!(journal.records.len(), 2);
        assert_eq!(journal.records[1]["seq"], 201);
        assert!(journal.records[1].get("provider").is_none());
        journal
            .append("run", json!({"type":"assistant_message","text":"Hi"}), None)
            .unwrap();
        assert_eq!(journal.records.len(), 3);
        // The context is still read from the shortened records.
        assert!(messages_in(&journal).is_ok());
        drop(journal);
        let records = store.read(cwd, "long").unwrap();
        assert_eq!(records.len(), 202);
        assert_eq!(records[1]["provider"]["raw"]["frame"], 0);
        assert_eq!(store.open(cwd, "long").unwrap().records.len(), 3);
    }
    #[test]
    fn torn_history_does_not_hide_healthy_siblings_and_stays_visible() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut good = store.open(cwd, "good").unwrap();
        good.append(
            "run",
            json!({"type":"turn_started","content":"Healthy conversation"}),
            None,
        )
        .unwrap();
        drop(good);
        let broken = store.open(cwd, "broken").unwrap();
        let file = broken.dir.join("journal.jsonl");
        drop(broken);
        std::fs::write(&file, "{torn\n").unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .any(|r| r["sessionId"] == "good" && r["title"] == "Healthy conversation"));
        assert!(rows
            .iter()
            .any(|r| r["sessionId"] == "broken" && r["historyError"].is_string()));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "{torn\n");
        assert!(store.read(cwd, "broken").is_err());
    }

    #[test]
    fn indexed_listing_matches_the_journal_and_refreshes_on_append() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Indexed chat"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"a","text":"answer"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
        drop(journal);
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["title"], "Indexed chat");
        assert_eq!(rows[0]["messageCount"], 2);
        let dir = store.directory(cwd, "indexed").unwrap();
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["schemaVersion"], 1);
        assert_eq!(index["sessionId"], "indexed");
        assert_eq!(index["messageCount"], 2);
        assert!(index["tailSha256"].as_str().unwrap().len() == 64);

        // The sidecar is used while its length and tail still describe the journal.
        let mut sentinel = index.clone();
        sentinel["messageCount"] = json!(999);
        std::fs::write(dir.join("index.json"), sentinel.to_string()).unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["messageCount"], 999);

        // An append rewrites the sidecar from the journal's own state.
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"b","text":"again"}),
                None,
            )
            .unwrap();
        drop(journal);
        assert_eq!(store.list(cwd).unwrap()[0]["messageCount"], 3);
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["messageCount"], 3);
    }

    #[test]
    fn streaming_deltas_do_not_rewrite_the_rebuildable_index() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "streamed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Streamed chat"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"a","text":"answer"}),
                None,
            )
            .unwrap();
        let dir = store.directory(cwd, "streamed").unwrap();
        let written = std::fs::read(dir.join("index.json")).unwrap();
        for index in 0..20 {
            journal
                .append("run", json!({"type":"text_delta","text":index}), None)
                .unwrap();
        }
        assert_eq!(
            std::fs::read(dir.join("index.json")).unwrap(),
            written,
            "a streaming delta must not rewrite the list index"
        );
        journal
            .append(
                "run",
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index["journalBytes"],
            std::fs::metadata(dir.join("journal.jsonl")).unwrap().len()
        );
    }

    #[test]
    fn corrupt_or_stale_indexes_fall_back_to_the_journal_and_repair_themselves() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Repair me"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"assistant_message","messageId":"a","text":"answer"}),
                None,
            )
            .unwrap();
        drop(journal);
        store.list(cwd).unwrap();
        let dir = store.directory(cwd, "indexed").unwrap();

        std::fs::write(dir.join("index.json"), b"{broken").unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows[0]["messageCount"], 2);
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index["messageCount"], 2);

        // A journal append without the sidecar write (crash window) is detected and repaired.
        let journal_path = dir.join("journal.jsonl");
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&journal_path)
            .unwrap();
        let seq = store.read(cwd, "indexed").unwrap().last().unwrap()["seq"]
            .as_u64()
            .unwrap()
            + 1;
        let record = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"indexed","runId":"run","seq":seq,"timestamp":time::iso_now(),"event":{"type":"assistant_message","messageId":"c","text":"external"}});
        writeln!(file, "{record}").unwrap();
        drop(file);
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows[0]["messageCount"], 3);

        // A torn tail costs only the record it was writing.
        let bytes = std::fs::read(&journal_path).unwrap();
        std::fs::write(&journal_path, &bytes[..bytes.len() - 5]).unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["sessionId"], "indexed");
        assert!(rows[0]["historyError"].is_null());
        assert_eq!(rows[0]["messageCount"], 2);
        assert!(!rows[0]["title"].as_str().unwrap().is_empty());
    }

    fn turn(journal: &mut Journal, text: &str) -> Value {
        journal
            .append(
                text,
                json!({"type":"turn_started","messageId":text,"content":text}),
                None,
            )
            .unwrap()
    }

    /// A record the writer does not rewrite the list's row for (here a background process that ended
    /// as the app quit, the last record of a journal of 398 MB that then held the list up for 26 s)
    /// leaves the row behind. The list reads only the lines after it, and keeps the row it brought up
    /// to date: what came before is not read again.
    #[test]
    fn the_list_counts_only_the_lines_its_row_has_not_seen() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "grown").unwrap();
        turn(&mut journal, "first");
        // Enough after the first turn that its line is not in the tail the row checks.
        turn(&mut journal, &"later ".repeat(60));
        let dir = journal.dir.clone();
        let file = dir.join("journal.jsonl");
        let row_bytes = std::fs::metadata(&file).unwrap().len();
        journal
            .append(
                "run",
                json!({"type":"text_delta","messageId":"a","text":"partial"}),
                None,
            )
            .unwrap();
        journal
            .append(
                "run",
                json!({"type":"process_ended","processId":"p","command":"keep awake","exitCode":1,"stopped":true,"bytes":0,"cleanupErrors":[]}),
                None,
            )
            .unwrap();
        drop(journal);
        let index: Index =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index.journal_bytes, row_bytes,
            "the writer left the row behind"
        );

        // The old bytes are not read again: a title changed in them (the same length, outside the
        // tail the row checks) is not seen, as it would be by reading the whole journal.
        let mut bytes = std::fs::read(&file).unwrap();
        let at = bytes
            .windows(b"\"content\":\"first\"".len())
            .position(|window| window == b"\"content\":\"first\"")
            .unwrap();
        assert!(at + 20 < row_bytes as usize - INDEX_TAIL);
        bytes[at + 11..at + 16].copy_from_slice(b"FIRST");
        std::fs::write(&file, &bytes).unwrap();

        let rows = store.list(cwd).unwrap();
        assert_eq!(rows[0]["title"], "first");
        assert_eq!(rows[0]["messageCount"], 2);
        let last = parse_records(&bytes, "grown").unwrap().pop().unwrap();
        assert_eq!(rows[0]["lastTimestamp"], last["timestamp"]);
        let index: Index =
            serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(index.journal_bytes, bytes.len() as u64);
        assert_eq!(index.tail_sha256, tail_hash(&bytes));
        assert!(Index::read(&dir, "grown", &file).is_some());

        // A half-written line waits for its end, and a new turn is counted when it has one.
        let mut more = bytes.clone();
        more.extend_from_slice(br#"{"schemaVersion":1,"runtimeId":"native","sessionId":"grown","runId":"r","seq":4,"timestamp":"2030-01-01T00:00:00.000Z","event":{"type":"turn_started","messageId":"x","content":"second"}}"#);
        std::fs::write(&file, &more).unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["messageCount"], 2);
        more.push(b'\n');
        std::fs::write(&file, &more).unwrap();
        let rows = store.list(cwd).unwrap();
        assert_eq!(rows[0]["messageCount"], 3);
        assert_eq!(rows[0]["title"], "first");
        assert_eq!(rows[0]["lastTimestamp"], "2030-01-01T00:00:00.000Z");

        // Bytes that are no longer the start of the file mean the whole journal again.
        let mut changed = more.clone();
        let near_end = changed.len() - 10;
        changed[near_end] = b'_';
        std::fs::write(&file, &changed).unwrap();
        assert!(Index::read(&dir, "grown", &file).is_none());
    }

    /// The disk refuses for a while: nothing fails, nothing is lost or written twice, and the journal
    /// that comes out is the one an uninterrupted run would have written.
    #[test]
    fn a_refused_write_is_held_in_order_and_saved_when_the_disk_works_again() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "held").unwrap();
        turn(&mut journal, "one");
        let marker = journal.dir.join(".fail-journal-write");
        std::fs::write(&marker, "partial").unwrap();
        let file = journal.dir.join("journal.jsonl");
        let on_disk = std::fs::read(&file).unwrap();
        assert_eq!(turn(&mut journal, "two")["seq"], 2);
        assert!(journal.holding());
        for index in 0..5 {
            let record = journal
                .append("two", json!({"type":"text_delta","text":index}), None)
                .unwrap();
            assert_eq!(record["seq"], 3 + index);
        }
        assert_eq!(turn(&mut journal, "three")["seq"], 8);
        // A half-written line never stays behind, and the running chat already sees every record.
        assert_eq!(std::fs::read(&file).unwrap(), on_disk);
        assert_eq!(journal.records.last().unwrap()["seq"], 8);
        let status = journal.held_status().unwrap();
        assert_eq!(status.records, 7);
        assert_eq!(
            status.error.as_deref(),
            Some("Injected journal write failure")
        );
        assert!(messages_in(&journal).is_ok());

        std::fs::remove_file(&marker).unwrap();
        journal.held.next_try = None;
        assert!(journal.retry());
        assert!(journal.held_status().is_none());
        turn(&mut journal, "four");
        drop(journal);
        let records = store.read(cwd, "held").unwrap();
        assert_eq!(
            records
                .iter()
                .map(|r| r["seq"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            (1..=9).collect::<Vec<u64>>()
        );
        assert_eq!(records[7]["event"]["content"], "three");
        // The list index describes the bytes on disk again, so it is used and not rebuilt.
        let dir = store.directory(cwd, "held").unwrap();
        assert!(Index::read(&dir, "held", &file).is_some());
        assert_eq!(store.list(cwd).unwrap()[0]["messageCount"], 4);
    }

    #[test]
    fn a_retry_waits_for_its_backoff_and_the_wait_grows() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store
            .open(project.path().to_str().unwrap(), "backoff")
            .unwrap();
        std::fs::write(journal.dir.join(".fail-journal-write"), "").unwrap();
        turn(&mut journal, "one");
        let first = journal.held.delay;
        assert_eq!(first, FIRST_RETRY);
        // Before its time a retry does not touch the disk, so the wait does not grow.
        assert!(!journal.retry());
        assert_eq!(journal.held.delay, first);
        journal.held.next_try = None;
        assert!(!journal.retry());
        assert_eq!(journal.held.delay, first * 2);
        for _ in 0..12 {
            journal.held.next_try = None;
            journal.retry();
        }
        assert_eq!(journal.held.delay, LAST_RETRY);
    }

    /// A batch that does not fit leaves the rest waiting; a nearly full disk still makes progress.
    #[test]
    fn held_records_are_written_in_batches_and_counted_once() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "big").unwrap();
        let marker = journal.dir.join(".fail-journal-write");
        std::fs::write(&marker, "").unwrap();
        let text = "x".repeat(HOLD_BATCH / 2);
        for _ in 0..5 {
            journal
                .append("run", json!({"type":"text_delta","text":text}), None)
                .unwrap();
        }
        assert!(!journal.over_limit());
        std::fs::remove_file(&marker).unwrap();
        journal.held.next_try = None;
        assert!(journal.retry());
        drop(journal);
        assert_eq!(store.read(cwd, "big").unwrap().len(), 5);
    }

    /// The app closes while the disk still refuses. What it could not save comes back with the next
    /// run, where it belongs, and the sequence goes on from there.
    #[test]
    fn records_held_when_the_handle_closes_come_back_at_the_next_open() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "quit").unwrap();
        turn(&mut journal, "one");
        let dir = journal.dir.clone();
        std::fs::write(dir.join(".fail-journal-write"), "").unwrap();
        turn(&mut journal, "two");
        turn(&mut journal, "three");
        drop(journal);
        assert!(dir.join(SET_ASIDE).exists());
        assert_eq!(store.read(cwd, "quit").unwrap().len(), 1);
        // Still refused: the running chat has them, and they stay set aside until they are saved.
        let mut journal = store.open(cwd, "quit").unwrap();
        assert_eq!(journal.records.len(), 3);
        assert!(journal.holding());
        assert_eq!(turn(&mut journal, "four")["seq"], 4);
        drop(journal);
        std::fs::remove_file(dir.join(".fail-journal-write")).unwrap();
        let mut journal = store.open(cwd, "quit").unwrap();
        assert!(!journal.holding());
        assert!(!dir.join(SET_ASIDE).exists());
        assert_eq!(turn(&mut journal, "five")["seq"], 5);
        drop(journal);
        let contents = store
            .read(cwd, "quit")
            .unwrap()
            .iter()
            .map(|r| r["event"]["content"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(contents, ["one", "two", "three", "four", "five"]);
    }

    /// Item 12, closing on a full disk: when the set-aside file cannot be written either, what was held
    /// is lost and only the log says so. The journal itself stays as it was on disk and opens again.
    #[test]
    fn records_held_when_neither_the_journal_nor_the_set_aside_file_takes_them_are_lost() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "full").unwrap();
        turn(&mut journal, "one");
        let dir = journal.dir.clone();
        std::fs::write(dir.join(".fail-journal-write"), "").unwrap();
        std::fs::write(dir.join(".fail-held-save"), "").unwrap();
        turn(&mut journal, "two");
        drop(journal);
        assert!(!dir.join(SET_ASIDE).exists());
        std::fs::remove_file(dir.join(".fail-journal-write")).unwrap();
        let mut journal = store.open(cwd, "full").unwrap();
        assert_eq!(turn(&mut journal, "three")["seq"], 2);
        drop(journal);
        assert_eq!(turn_ids(&store, cwd, "full"), ["one", "three"]);
    }

    /// What waits for a record to reach the disk hears where it went: at once when it is there, when a
    /// retry catches up, when a closing handle sets it aside (`true`), and when nothing took it
    /// (`false`). A retry that fails tells nobody.
    #[test]
    fn a_waiter_hears_where_a_held_record_went() {
        type Heard = std::sync::Arc<std::sync::Mutex<Vec<(&'static str, bool)>>>;
        fn tell(heard: &Heard, name: &'static str) -> SavedWaiter {
            let heard = std::sync::Arc::clone(heard);
            Box::new(move |on_disk| heard.lock().unwrap().push((name, on_disk)))
        }
        fn seq(record: Value) -> u64 {
            record["seq"].as_u64().unwrap()
        }
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let heard = Heard::default();

        let mut journal = store.open(cwd, "caught-up").unwrap();
        let first = seq(turn(&mut journal, "one"));
        journal.when_saved(first, tell(&heard, "on disk"));
        assert_eq!(*heard.lock().unwrap(), [("on disk", true)]);
        let marker = journal.dir.join(".fail-journal-write");
        std::fs::write(&marker, "").unwrap();
        let second = seq(turn(&mut journal, "two"));
        let third = seq(turn(&mut journal, "three"));
        journal.when_saved(third, tell(&heard, "third"));
        journal.when_saved(second, tell(&heard, "second"));
        journal.held.next_try = None;
        assert!(!journal.retry());
        assert_eq!(heard.lock().unwrap().len(), 1);
        std::fs::remove_file(&marker).unwrap();
        journal.held.next_try = None;
        assert!(journal.retry());
        assert_eq!(
            *heard.lock().unwrap(),
            [("on disk", true), ("third", true), ("second", true)]
        );
        drop(journal);

        heard.lock().unwrap().clear();
        let mut journal = store.open(cwd, "set-aside").unwrap();
        turn(&mut journal, "one");
        let dir = journal.dir.clone();
        std::fs::write(dir.join(".fail-journal-write"), "").unwrap();
        let held = seq(turn(&mut journal, "two"));
        journal.when_saved(held, tell(&heard, "set aside"));
        drop(journal);
        assert!(dir.join(SET_ASIDE).exists());
        assert_eq!(*heard.lock().unwrap(), [("set aside", true)]);

        heard.lock().unwrap().clear();
        let mut journal = store.open(cwd, "lost").unwrap();
        turn(&mut journal, "one");
        let dir = journal.dir.clone();
        std::fs::write(dir.join(".fail-journal-write"), "").unwrap();
        std::fs::write(dir.join(".fail-held-save"), "").unwrap();
        let held = seq(turn(&mut journal, "two"));
        journal.when_saved(held, tell(&heard, "lost"));
        drop(journal);
        assert_eq!(*heard.lock().unwrap(), [("lost", false)]);
    }

    /// The records of a kind are found by kind, in order, the same in the handle that wrote them, in the
    /// next handle that takes them over and in one that reads the journal from disk. A streaming record
    /// that the next one replaces in memory has no place; `usage` keeps its own.
    #[test]
    fn records_are_found_by_kind_after_a_reopen_as_when_written() {
        fn found(journal: &Journal) -> (Vec<Value>, Vec<Value>, Option<Value>, usize) {
            (
                journal
                    .of_kind("turn_started")
                    .map(|record| record["seq"].clone())
                    .collect(),
                journal
                    .of_kinds(&["hook_notice", "usage"])
                    .into_iter()
                    .map(|record| record["seq"].clone())
                    .collect(),
                journal
                    .last_of("turn_started")
                    .map(|(at, record)| json!([at, record["event"]["messageId"]])),
                journal.of_kind("text_delta").count(),
            )
        }
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "kinds").unwrap();
        turn(&mut journal, "one");
        for index in 0..3 {
            journal
                .append("one", json!({"type":"text_delta","text":index}), None)
                .unwrap();
        }
        journal
            .append(
                "one",
                json!({"type":"usage","usage":{"prompt_tokens":1}}),
                None,
            )
            .unwrap();
        journal
            .append("one", json!({"type":"hook_notice","message":"said"}), None)
            .unwrap();
        turn(&mut journal, "two");
        let written = found(&journal);
        // The three deltas are one record in memory: `two` is the fifth.
        assert_eq!(
            written,
            (
                vec![json!(1), json!(7)],
                vec![json!(5), json!(6)],
                Some(json!([4, "two"])),
                0
            )
        );
        drop(journal);
        let journal = store.open(cwd, "kinds").unwrap();
        assert_eq!(found(&journal), written);
        drop(journal);
        let journal = Store::new(&Paths::new(home.path()))
            .open(cwd, "kinds")
            .unwrap();
        assert_eq!(found(&journal), written);
    }

    /// A turn's view read through the journal's index by kind is the view read from every record:
    /// the plan, a blocked prompt, a withdrawn turn and a safety notice included.
    #[test]
    fn a_turn_view_from_the_index_by_kind_is_the_view_from_every_record() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "view").unwrap();
        for (run, event) in [
            (
                "one",
                json!({"type":"turn_started","messageId":"one","content":"FIRST-PROMPT"}),
            ),
            (
                "one",
                json!({"type":"plan_updated","steps":[{"step":"look","status":"done"}]}),
            ),
            (
                "one",
                json!({"type":"provider_message","message":{"role":"assistant","content":"FIRST-ANSWER"}}),
            ),
            ("one", json!({"type":"turn_ended","status":"completed"})),
            (
                "two",
                json!({"type":"turn_started","messageId":"two","content":"BLOCKED-PROMPT"}),
            ),
            ("two", json!({"type":"prompt_blocked","reason":"a hook"})),
            ("two", json!({"type":"turn_ended","status":"cancelled"})),
            (
                "three",
                json!({"type":"turn_started","messageId":"three","content":"TAKEN-BACK"}),
            ),
            (
                "three",
                json!({"type":"provider_message","message":{"role":"assistant","content":"TAKEN-BACK-ANSWER"}}),
            ),
            ("three", json!({"type":"turn_ended","status":"completed"})),
            (
                "withdraw",
                json!({"type":"turn_withdrawn","withdrawnRunId":"three"}),
            ),
            (
                "four",
                json!({"type":"turn_started","messageId":"four","content":"LAST-PROMPT"}),
            ),
            (
                "four",
                json!({"type":"checkpoint_restore_finished","restoreId":"r","message":"INSPECT-NOTICE"}),
            ),
        ] {
            journal.append(run, event, None).unwrap();
        }
        let from_index = messages_for_turn(&journal, true, Default::default()).unwrap();
        assert_eq!(from_index, messages_in(&journal).unwrap());
        let text = Value::from(from_index).to_string();
        for kept in [
            "FIRST-PROMPT",
            "FIRST-ANSWER",
            "LAST-PROMPT",
            "INSPECT-NOTICE",
        ] {
            assert!(text.contains(kept), "{kept}");
        }
        for left_out in ["BLOCKED-PROMPT", "TAKEN-BACK"] {
            assert!(!text.contains(left_out), "{left_out}");
        }
    }

    /// The next turn of a chat takes what the last handle had in memory instead of reading the whole
    /// journal again, and only while the file is still the one that handle left.
    #[test]
    fn a_reopened_chat_takes_what_its_last_handle_left_until_the_file_changes() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "kept").unwrap();
        turn(&mut journal, "one");
        let task =
            json!({"type":"delegation_effect_uncertain","toolCallId":"call","message":"kept"});
        journal.append("one", task, None).unwrap();
        turn(&mut journal, "two");
        let file = journal.dir.join("journal.jsonl");
        drop(journal);
        // Same length and times: the file is not opened again, so a change that keeps them is not seen,
        // not by the next turn and not by what asks only for the chat's tasks.
        let original = std::fs::read(&file).unwrap();
        let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
        let mut changed = original.clone();
        changed[2] = b'X';
        std::fs::write(&file, &changed).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let tasks = store.read_delegation(cwd, "kept").unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0]["event"]["message"], "kept");
        let journal = store.open(cwd, "kept").unwrap();
        assert_eq!(journal.records.len(), 3);
        drop(journal);
        std::fs::write(&file, &original).unwrap();

        // Another process went on with the chat: the next open reads what it wrote.
        let line = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"kept","runId":"three","seq":4,"timestamp":time::iso_now(),"event":{"type":"turn_started","messageId":"three","content":"three"}});
        std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
        let mut journal = store.open(cwd, "kept").unwrap();
        assert_eq!(journal.records.len(), 4);
        assert_eq!(turn(&mut journal, "four")["seq"], 5);
        drop(journal);

        // A deleted chat leaves nothing behind for a new one of the same name.
        store.delete(cwd, "kept").unwrap();
        let journal = store.open(cwd, "kept").unwrap();
        assert!(journal.records.is_empty());
    }

    /// A set-aside file that does not continue the journal is not taken: it never reorders or doubles
    /// what is already there. One the journal already has whole goes; one with a record the journal
    /// does not have is kept under a name of its own, and the chat says so.
    #[test]
    fn a_set_aside_file_that_does_not_continue_the_journal_is_left_out() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "gap").unwrap();
        turn(&mut journal, "one");
        turn(&mut journal, "two");
        let dir = journal.dir.clone();
        drop(journal);
        let doubled = std::fs::read(dir.join("journal.jsonl")).unwrap();
        std::fs::write(dir.join(SET_ASIDE), &doubled).unwrap();
        let journal = store.open(cwd, "gap").unwrap();
        assert_eq!(journal.records.len(), 2);
        assert!(!journal.holding());
        assert!(!dir.join(SET_ASIDE).exists());
        drop(journal);
        let gap = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"gap","runId":"run","seq":9,"timestamp":time::iso_now(),"event":{"type":"text_delta","text":"late"}});
        let late = format!("{gap}\n");
        std::fs::write(dir.join(SET_ASIDE), &late).unwrap();
        let records = store.open(cwd, "gap").unwrap().records.clone();
        assert_eq!(records.len(), 3);
        let kept_as = format!(
            "journal.held.kept-{}.jsonl",
            &format!("{:x}", Sha256::digest(late.as_bytes()))[..16]
        );
        assert_eq!(
            records[2]["event"],
            json!({"type":"held_records_kept","takenBack":0,"keptAs":kept_as})
        );
        assert_eq!(std::fs::read(dir.join(&kept_as)).unwrap(), late.as_bytes());
        assert!(!dir.join(SET_ASIDE).exists());
        assert_eq!(store.read(cwd, "gap").unwrap().len(), 3);
        // A record under a `seq` the journal has, but not the same record, is not the journal's.
        let mut other = store.read(cwd, "gap").unwrap()[0].clone();
        other["event"]["content"] = json!("changed");
        std::fs::write(dir.join(SET_ASIDE), format!("{other}\n")).unwrap();
        let records = store.open(cwd, "gap").unwrap().records.clone();
        assert_eq!(records.len(), 4);
        assert_eq!(records[3]["event"]["type"], "held_records_kept");
    }

    /// The turn ids of a chat's `turn_started` records, in order.
    fn turn_ids(store: &Store, cwd: &str, id: &str) -> Vec<String> {
        store
            .read(cwd, id)
            .unwrap()
            .iter()
            .filter(|r| r["event"]["type"] == "turn_started")
            .map(|r| r["event"]["messageId"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Item 3: a set-aside file with a line that cannot be read in the middle. The record before it is
    /// taken back, the file is never removed with the record after it inside, a second open doubles
    /// nothing, and the chat says which file holds what was not taken.
    #[test]
    fn a_partly_readable_set_aside_file_is_kept_and_nothing_is_taken_twice() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "partly").unwrap();
        turn(&mut journal, "one");
        let dir = journal.dir.clone();
        let marker = dir.join(".fail-journal-write");
        std::fs::write(&marker, "").unwrap();
        turn(&mut journal, "two");
        turn(&mut journal, "three");
        turn(&mut journal, "four");
        drop(journal);
        let set_aside = std::fs::read_to_string(dir.join(SET_ASIDE)).unwrap();
        let lines = set_aside.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 3);
        // Good, then a line a bad sector broke, then good.
        let original = format!("{}\n{{\"seq\":3,\"ev\u{0}\u{0}\n{}\n", lines[0], lines[2]);
        std::fs::write(dir.join(SET_ASIDE), &original).unwrap();
        let kept_as = format!(
            "journal.held.kept-{}.jsonl",
            &format!("{:x}", Sha256::digest(original.as_bytes()))[..16]
        );

        // The disk still refuses: what was taken waits in memory and set aside again, the file as it
        // was is kept under its own name, and the notice waits behind them.
        let journal = store.open(cwd, "partly").unwrap();
        assert_eq!(journal.records.len(), 3);
        assert!(journal.holding());
        assert_eq!(
            journal.records[2]["event"],
            json!({"type":"held_records_kept","takenBack":1,"keptAs":kept_as})
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(&kept_as)).unwrap(),
            original
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(SET_ASIDE)).unwrap(),
            format!("{}\n", lines[0])
        );
        drop(journal);

        // The disk works again: what was taken goes in once, the kept file stays as it was.
        std::fs::remove_file(&marker).unwrap();
        let journal = store.open(cwd, "partly").unwrap();
        assert!(!journal.holding());
        drop(journal);
        assert!(!dir.join(SET_ASIDE).exists());
        assert_eq!(
            std::fs::read_to_string(dir.join(&kept_as)).unwrap(),
            original
        );
        assert!(std::fs::read_to_string(dir.join(&kept_as))
            .unwrap()
            .contains(lines[2]));
        let journal = store.open(cwd, "partly").unwrap();
        assert_eq!(journal.records.len(), 3);
        drop(journal);
        assert_eq!(turn_ids(&store, cwd, "partly"), ["one", "two"]);
        let records = store.read(cwd, "partly").unwrap();
        assert_eq!(
            records
                .iter()
                .map(|r| r["seq"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(
            records
                .iter()
                .filter(|r| r["event"]["type"] == "held_records_kept")
                .count(),
            1
        );
    }

    /// Item 3: a set-aside file the disk will not let us read is never removed. It is kept under a
    /// name of its own, byte for byte, and a second open takes nothing twice.
    #[test]
    fn a_set_aside_file_that_cannot_be_read_is_kept_and_never_removed() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "unread").unwrap();
        turn(&mut journal, "one");
        let dir = journal.dir.clone();
        std::fs::write(dir.join(".fail-journal-write"), "").unwrap();
        turn(&mut journal, "two");
        turn(&mut journal, "three");
        drop(journal);
        std::fs::remove_file(dir.join(".fail-journal-write")).unwrap();
        let original = std::fs::read(dir.join(SET_ASIDE)).unwrap();
        std::fs::write(dir.join(".fail-held-read"), "").unwrap();
        let journal = store.open(cwd, "unread").unwrap();
        std::fs::remove_file(dir.join(".fail-held-read")).unwrap();
        assert_eq!(journal.records.len(), 2);
        let notice = journal.records[1]["event"].clone();
        drop(journal);
        assert_eq!(notice["type"], "held_records_kept");
        assert_eq!(notice["takenBack"], 0);
        let kept_as = notice["keptAs"].as_str().unwrap();
        assert!(kept_as.starts_with("journal.held.kept-unread-"));
        assert_eq!(std::fs::read(dir.join(kept_as)).unwrap(), original);
        assert!(!dir.join(SET_ASIDE).exists());
        let journal = store.open(cwd, "unread").unwrap();
        assert_eq!(journal.records.len(), 2);
        drop(journal);
        assert_eq!(turn_ids(&store, cwd, "unread"), ["one"]);
    }

    /// Item 4: the repair rewrites the journal only after a complete copy of it is on disk. A copy cut
    /// off half way, whether by this release or one that wrote it in place, is never taken for one.
    #[test]
    fn a_repair_starts_only_from_a_complete_copy_of_the_journal() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let paths = Paths::new(home.path());
        let journal = Store::new(&paths).shared(cwd, "copy").unwrap();
        shared_turn(&journal, "one");
        shared_turn(&journal, "two");
        let dir = journal.lock().unwrap().dir.clone();
        drop(journal);
        let file = dir.join("journal.jsonl");
        let stray = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"copy","runId":"one","seq":3,"timestamp":time::iso_now(),"event":{"type":"hook_notice","message":"stray"}});
        let mut broken = std::fs::read(&file).unwrap();
        broken.extend_from_slice(format!("{stray}\n").as_bytes());
        std::fs::write(&file, &broken).unwrap();
        let digest = format!("{:x}", Sha256::digest(&broken));
        let kept = dir.join(format!("journal.before-repair-{}.jsonl", &digest[..16]));
        // What a copy cut off by a full disk leaves under the name, and the disk still refuses.
        let partial = broken[..broken.len() / 2].to_vec();
        std::fs::write(&kept, &partial).unwrap();
        std::fs::write(dir.join(".fail-repair-copy"), "").unwrap();
        let journal = Store::new(&paths).open(cwd, "copy").unwrap();
        assert_eq!(journal.records.len(), 4);
        drop(journal);
        assert_eq!(std::fs::read(&file).unwrap(), broken);
        assert_eq!(std::fs::read(&kept).unwrap(), partial);
        // Room again: the copy is completed first, then the journal changes.
        std::fs::remove_file(dir.join(".fail-repair-copy")).unwrap();
        let journal = Store::new(&paths).open(cwd, "copy").unwrap();
        assert_eq!(
            journal.records.last().unwrap()["event"]["type"],
            "journal_repaired"
        );
        drop(journal);
        assert_eq!(std::fs::read(&kept).unwrap(), broken);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("stray"));
        // No temporary copy is left behind.
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp-"))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn the_live_title_file_wins_over_the_cached_title() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(cwd, "indexed").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"u","content":"Cached title"}),
                None,
            )
            .unwrap();
        drop(journal);
        assert_eq!(store.list(cwd).unwrap()[0]["title"], "Cached title");
        let dir = store.directory(cwd, "indexed").unwrap();
        std::fs::write(dir.join("title.txt"), "Renamed on disk").unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["title"], "Renamed on disk");
        store.rename(cwd, "indexed", "Renamed in app").unwrap();
        assert_eq!(store.list(cwd).unwrap()[0]["title"], "Renamed in app");
    }
    /// A10: a `metadata.json` a crash left half written refused every send and delete of the chat. It
    /// is put together again from the journals, ownership included, and the unreadable file is kept.
    #[test]
    fn unreadable_metadata_is_rebuilt_from_the_journals() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_str().unwrap();
        let store = Store::new(&Paths::new(home.path()));
        let root = store.shared(cwd, "root").unwrap();
        shared_turn(&root, "one");
        let first = json!({"schemaVersion":1,"taskId":"task-1","rootSessionId":"root","rootRunId":"one","depth":1});
        let later = json!({"schemaVersion":1,"taskId":"task-2","rootSessionId":"root","rootRunId":"one","depth":1});
        for owned in [&first, &later] {
            root.lock()
                .unwrap()
                .append(
                    "one",
                    json!({"type":"delegation_task_accepted","task":{"taskId":owned["taskId"],"childSessionId":"child"},"delegation":owned}),
                    None,
                )
                .unwrap();
        }
        drop(root);
        for id in ["child", "plain"] {
            let journal = store.shared(cwd, id).unwrap();
            shared_turn(&journal, "first");
            drop(journal);
            std::fs::write(
                store.directory(cwd, id).unwrap().join("metadata.json"),
                b"{\"schemaVer",
            )
            .unwrap();
        }
        assert_eq!(store.delegation(cwd, "child").unwrap(), Some(first));
        assert_eq!(store.latest_delegation(cwd, "child").unwrap(), Some(later));
        assert!(store.ensure_root(cwd, "child").is_err());
        assert!(store.ensure_root(cwd, "plain").is_ok());
        let choice = json!({"profileId":"p","model":"m"});
        store.set_model_choice(cwd, "plain", &choice).unwrap();
        assert_eq!(store.model_choice(cwd, "plain").unwrap(), Some(choice));
        let kept = std::fs::read_dir(store.directory(cwd, "child").unwrap())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("metadata.unreadable-")
            })
            .count();
        assert_eq!(kept, 1);
        // The chat opens again and takes its next turn.
        let child = store.shared(cwd, "child").unwrap();
        shared_turn(&child, "second");
        drop(child);
        assert_eq!(store.read(cwd, "child").unwrap().len(), 4);
    }
}
