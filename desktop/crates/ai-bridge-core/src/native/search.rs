//! Text search inside native conversation journals.
//!
//! Session search used to read only Claude transcripts, so a built-in-agent chat was findable by
//! title and by nothing else. This page scans the app-owned journals for user text, assistant text,
//! tool names and the paths those tools named. It reads the journals; it never writes, repairs or
//! reindexes them. No index is kept: a page is a bounded scan with a byte-offset cursor, so deleting
//! anything here would lose nothing, and there is nothing to rebuild.
//!
//! Inside a project the chats used last are read first, since the rail shows the first ones found;
//! of several projects, the one that last gained or lost a chat. Bounds: one page reads at most
//! 8 MiB and runs for about 120 ms, stops between lines, and is cancellable through the search's own
//! token. A journal that shrank under the cursor ends the search ("start again") instead of mixing
//! two versions of the text.
use super::store::{self, Store};
use crate::atlassian::review_repos;
use crate::search::fold::{fold, unfolded};
use crate::search::{CancelToken, SearchResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Reverse;
use std::fs::Metadata;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CURSOR_PREFIX: &str = "ns2:";
const MAX_PAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RESULTS: usize = 200;
const MAX_SESSIONS: usize = 20_000;
const PAGE_BUDGET: Duration = Duration::from_millis(120);
const MAX_SNIPPET: usize = 300;
/// One journal line larger than this is skipped rather than held in memory. Tool arguments and
/// provider frames can be large; only the fields this search reads matter.
const MAX_LINE: usize = 1024 * 1024;

/// Where the next page goes on. It names the folders it stands in instead of counting them: a chat
/// at work moves in an order by the last change.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Cursor {
    /// When the search began, in milliseconds: the order is the one of that moment.
    since: u64,
    project: Option<Place>,
    session: Option<Place>,
    /// Byte offset of the next unread line in that session's journal.
    offset: u64,
}

/// A folder's place in the order: the one changed last first. One that changed after the search
/// began goes behind all the others and is read there, for the second time when it was read before,
/// so nothing is passed over.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Place {
    changed: bool,
    modified: Reverse<u64>,
    name: String,
}

impl Place {
    fn new(name: String, metadata: &Metadata, since: u64) -> Self {
        let modified = metadata.modified().map_or(0, milliseconds);
        let changed = modified > since;
        Self {
            changed,
            modified: Reverse(if changed { 0 } else { modified }),
            name,
        }
    }
}

fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.as_millis() as u64)
}

/// The folders from the cursor on, in order. The one it stands in keeps the place it had.
fn from_cursor<T>(mut folders: Vec<(Place, T)>, cursor: Option<&Place>) -> Vec<(Place, T)> {
    if let Some(cursor) = cursor {
        if let Some((place, _)) = folders
            .iter_mut()
            .find(|(place, _)| place.name == cursor.name)
        {
            *place = cursor.clone();
        }
        folders.retain(|(place, _)| place >= cursor);
    }
    folders.sort_by(|(a, _), (b, _)| a.cmp(b));
    folders
}

pub(crate) struct Page {
    pub results: Vec<SearchResult>,
    pub cursor: Option<String>,
    pub scanned_files: usize,
}

/// The native half of a conversation-search page. `working_dir` limits the scan to that project;
/// `all_projects` reads every project folder. The Claude half of the same page is unchanged.
pub(crate) fn search(
    store: &Store,
    query: &str,
    working_dir: &str,
    all_projects: bool,
    cursor: Option<&str>,
    remaining: usize,
    signal: Option<&CancelToken>,
) -> Result<Page, String> {
    let query = fold(query.trim());
    if query.chars().count() < 2 {
        return Ok(Page {
            results: Vec::new(),
            cursor: None,
            scanned_files: 0,
        });
    }
    let folder = if all_projects {
        None
    } else {
        store
            .project_directory(working_dir)
            .ok()
            .filter(|folder| is_plain(folder) && folder.is_dir())
    };
    if !all_projects && folder.is_none() {
        return Ok(Page {
            results: Vec::new(),
            cursor: None,
            scanned_files: 0,
        });
    }
    let mut state = cursor
        .and_then(|cursor| cursor.strip_prefix(CURSOR_PREFIX))
        .map(serde_json::from_str::<Cursor>)
        .transpose()
        .map_err(|_| "Search expired; start again".to_string())?
        .unwrap_or_else(|| Cursor {
            since: milliseconds(SystemTime::now()),
            project: None,
            session: None,
            offset: 0,
        });
    let projects = match folder {
        Some(folder) => vec![folder],
        None => store
            .project_directories()?
            .into_iter()
            .filter(|project| is_plain(project))
            // The reviewing agent's chats in a pull request's checkout are the app's own.
            .filter(|project| {
                !project_cwd(project).is_some_and(|cwd| review_repos::is_checkout(&cwd))
            })
            .collect(),
    };
    let projects = projects
        .into_iter()
        .filter_map(|project| {
            let name = project.file_name()?.to_string_lossy().into_owned();
            let metadata = plain_metadata(&project)?;
            Some((Place::new(name, &metadata, state.since), project))
        })
        .collect();
    let mut projects = from_cursor(projects, state.project.as_ref())
        .into_iter()
        .peekable();
    // A page's time is for reading: it runs from the first list of chats on, however long that took.
    let mut deadline = None;
    let mut results = Vec::new();
    let mut read_bytes = 0u64;
    let mut scanned_files = 0usize;
    let mut more = false;
    while let Some((place, project)) = projects.next() {
        if cancelled(signal) {
            return Err("Search cancelled".into());
        }
        if state.project.as_ref() != Some(&place) {
            state.project = Some(place);
            state.session = None;
        }
        let sessions = journals_in(&project)
            .into_iter()
            .map(|(id, journal, metadata)| (Place::new(id, &metadata, state.since), journal))
            .collect();
        let mut sessions = from_cursor(sessions, state.session.as_ref())
            .into_iter()
            .peekable();
        let cwd = project_cwd(&project).unwrap_or_else(|| working_dir.to_owned());
        let deadline = *deadline.get_or_insert_with(|| Instant::now() + PAGE_BUDGET);
        while let Some((place, journal)) = sessions.next() {
            if state.session.as_ref() != Some(&place) {
                state.session = Some(place.clone());
                state.offset = 0;
            }
            let scan = scan_journal(
                &journal,
                &place.name,
                &cwd,
                &title_of(&project, &place.name),
                &query,
                &mut state.offset,
                &mut results,
                &mut read_bytes,
                &mut scanned_files,
                deadline,
                remaining,
                signal,
            )?;
            let unread = matches!(scan, Scan::Budget);
            if unread || results.len() >= remaining.clamp(1, MAX_RESULTS) {
                more = unread || sessions.peek().is_some() || projects.peek().is_some();
                break;
            }
        }
        if more || results.len() >= remaining.clamp(1, MAX_RESULTS) {
            break;
        }
    }
    Ok(Page {
        results,
        cursor: more.then(|| format!("{CURSOR_PREFIX}{}", serde_json::to_string(&state).unwrap())),
        scanned_files,
    })
}

fn cancelled(signal: Option<&CancelToken>) -> bool {
    signal.is_some_and(CancelToken::is_cancelled)
}

/// A real directory or file, never a symbolic link or a Windows reparse point. The session folder
/// is app-owned, but a link planted there must not turn a search into a read of anything else.
pub(super) fn is_plain(path: &Path) -> bool {
    plain_metadata(path).is_some()
}

fn plain_metadata(path: &Path) -> Option<Metadata> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    Some(metadata)
}

pub(super) fn sessions_in(project: &Path) -> Vec<(String, PathBuf)> {
    let mut sessions = journals_in(project)
        .into_iter()
        .map(|(id, journal, _)| (id, journal))
        .collect::<Vec<_>>();
    sessions.sort();
    sessions
}

/// The journals of a project folder with what the file system says of each, in no order.
fn journals_in(project: &Path) -> Vec<(String, PathBuf, Metadata)> {
    let Ok(entries) = std::fs::read_dir(project) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !store::valid_id(&id) || !plain_metadata(&entry.path())?.is_dir() {
                return None;
            }
            let journal = entry.path().join("journal.jsonl");
            let metadata = plain_metadata(&journal)?;
            metadata.is_file().then_some((id, journal, metadata))
        })
        .take(MAX_SESSIONS)
        .collect()
}

pub(super) fn project_cwd(project: &Path) -> Option<String> {
    let entries = std::fs::read_dir(project).ok()?;
    for entry in entries.flatten().take(64) {
        let metadata_path = entry.path().join("metadata.json");
        if !is_plain(&metadata_path) {
            continue;
        }
        let Ok(metadata) = std::fs::read(&metadata_path) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&metadata) else {
            continue;
        };
        if let Some(cwd) = value["cwd"].as_str().filter(|cwd| !cwd.is_empty()) {
            return Some(cwd.to_owned());
        }
    }
    None
}

fn plain_text(path: &Path) -> Option<String> {
    if !is_plain(path) {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn plain_bytes(path: &Path) -> Option<Vec<u8>> {
    if !is_plain(path) {
        return None;
    }
    std::fs::read(path).ok()
}

pub(super) fn title_of(project: &Path, session: &str) -> String {
    let title_path = project.join(session).join("title.txt");
    if let Some(title) = plain_text(&title_path) {
        let title = title.trim();
        if !title.is_empty() {
            return title.chars().take(200).collect();
        }
    }
    let index_path = project.join(session).join("index.json");
    let title = plain_bytes(&index_path)
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|index| {
            index["title"]
                .as_str()
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
        });
    if let Some(title) = title {
        return title.chars().take(200).collect();
    }
    session.to_owned()
}

enum Scan {
    Done,
    Budget,
}

#[allow(clippy::too_many_arguments)]
fn scan_journal(
    journal: &Path,
    session: &str,
    cwd: &str,
    title: &str,
    query: &str,
    offset: &mut u64,
    results: &mut Vec<SearchResult>,
    read_bytes: &mut u64,
    scanned_files: &mut usize,
    deadline: Instant,
    remaining: usize,
    signal: Option<&CancelToken>,
) -> Result<Scan, String> {
    if !is_plain(journal) {
        return Ok(Scan::Done);
    }
    let mut file =
        std::fs::File::open(journal).map_err(|_| "Search expired; start again".to_string())?;
    let length = file
        .metadata()
        .map_err(|_| "Search expired; start again")?
        .len();
    if *offset > length {
        return Err("Search expired; start again".into());
    }
    if *offset == 0 {
        *scanned_files += 1;
    }
    file.seek(SeekFrom::Start(*offset))
        .map_err(|_| "Search expired; start again")?;
    let mut reader = BufReader::new(file);
    loop {
        if cancelled(signal) {
            return Err("Search cancelled".into());
        }
        if Instant::now() >= deadline || results.len() >= remaining.clamp(1, MAX_RESULTS) {
            return Ok(if *offset < length {
                Scan::Budget
            } else {
                Scan::Done
            });
        }
        let mut line = String::new();
        let start = *offset;
        let read = match next_line(&mut reader, &mut line)? {
            Some(read) => read,
            None => return Ok(Scan::Done),
        };
        *offset = start + read as u64;
        *read_bytes = read_bytes.saturating_add(read as u64);
        if *read_bytes > MAX_PAGE_BYTES {
            // The line itself is consumed; the cursor stays exact.
            return Ok(Scan::Budget);
        }
        let Ok(record) = serde_json::from_str::<Value>(line.trim_end()) else {
            continue;
        };
        if let Some(result) = match_record(&record, session, cwd, title, query) {
            results.push(result);
        }
    }
}

/// One line, consuming the whole line even when it is larger than `MAX_LINE` (the excess is
/// discarded so the cursor still points at the next line and memory stays bounded).
pub(super) fn next_line(
    reader: &mut impl BufRead,
    out: &mut String,
) -> Result<Option<usize>, String> {
    out.clear();
    let mut consumed = 0usize;
    loop {
        let buffer = reader
            .fill_buf()
            .map_err(|_| "Search expired; start again".to_string())?;
        if buffer.is_empty() {
            return Ok((consumed > 0).then_some(consumed));
        }
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(buffer.len(), |index| index + 1);
        let room = MAX_LINE.saturating_sub(out.len());
        if room > 0 {
            let kept = take.min(room);
            out.push_str(&String::from_utf8_lossy(&buffer[..kept]));
        }
        consumed += take;
        reader.consume(take);
        if newline.is_some() {
            return Ok(Some(consumed));
        }
    }
}

fn match_record(
    record: &Value,
    session: &str,
    cwd: &str,
    title: &str,
    query: &str,
) -> Option<SearchResult> {
    let event = record.get("event")?;
    let timestamp = record["timestamp"].as_str().map(str::to_owned);
    let mut candidates: Vec<(String, &str, String)> = Vec::new();
    match event["type"].as_str()? {
        "turn_started" => {
            if let Some(text) = event["content"].as_str() {
                candidates.push(("user".into(), "messageId", text.to_owned()));
            }
        }
        "assistant_message" => {
            if let Some(text) = event["text"].as_str() {
                candidates.push(("assistant".into(), "messageId", text.to_owned()));
            }
        }
        "tool_call" => {
            if let Some(name) = event["name"].as_str() {
                candidates.push(("tool".into(), "toolCallId", name.to_owned()));
            }
            for key in ["path", "cwd", "command", "query", "url"] {
                if let Some(value) = event["arguments"][key].as_str() {
                    candidates.push(("tool".into(), "toolCallId", value.to_owned()));
                }
            }
        }
        _ => return None,
    }
    for (role, id_key, text) in candidates {
        let Some(at) = fold(&text).find(query) else {
            continue;
        };
        let at = unfolded(&text, at);
        let start = at.saturating_sub(75);
        let finish = (at + query.len() + 150).min(text.len());
        let start = floor_char_boundary(&text, start);
        let finish = ceil_char_boundary(&text, finish);
        let snippet = format!(
            "{}{}{}",
            if start > 0 { "…" } else { "" },
            text[start..finish].replace('\n', " "),
            if finish < text.len() { "…" } else { "" }
        );
        let snippet = snippet.chars().take(MAX_SNIPPET).collect::<String>();
        let message_uuid = event[id_key]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(|id| {
                if role == "tool" {
                    format!("native-tool:{id}")
                } else {
                    id.to_owned()
                }
            })
            .unwrap_or_else(|| format!("native-{}-{}", record["seq"], role));
        return Some(SearchResult {
            working_dir: cwd.to_owned(),
            session_id: session.to_owned(),
            message_uuid: message_uuid.clone(),
            source_message_uuid: message_uuid,
            role,
            title: title.to_owned(),
            timestamp,
            snippet,
        });
    }
    None
}

fn floor_char_boundary(text: &str, mut at: usize) -> usize {
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil_char_boundary(text: &str, mut at: usize) -> usize {
    while at < text.len() && !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;

    #[test]
    fn a_large_journal_is_read_in_bounded_pages_and_resumes_without_writing() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(&cwd, "large").unwrap();
        for index in 0..6_000 {
            journal
                .append(
                    "run",
                    serde_json::json!({
                        "type":"tool_call",
                        "toolCallId":format!("t{index}"),
                        "name":"search_files",
                        "arguments":{"query":format!("needle {index} {}", "x".repeat(900))},
                    }),
                    None,
                )
                .unwrap();
        }
        let journal_path = journal.dir.join("journal.jsonl");
        drop(journal);
        let before = std::fs::read(&journal_path).unwrap();
        assert!(before.len() > 4 * 1024 * 1024);

        let first = search(&store, "needle", &cwd, false, None, 30, None).unwrap();
        assert!(!first.results.is_empty());
        assert!(first.results.len() <= 30, "{}", first.results.len());
        let cursor = first.cursor.expect("a large journal needs another page");
        let second = search(&store, "needle", &cwd, false, Some(&cursor), 30, None).unwrap();
        assert!(!second.results.is_empty());
        assert_ne!(
            first.results[0].message_uuid, second.results[0].message_uuid,
            "a resumed page must not repeat the first page"
        );
        assert_eq!(std::fs::read(&journal_path).unwrap(), before);
    }

    #[test]
    fn user_text_tool_names_and_paths_are_searchable() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(&cwd, "texts").unwrap();
        for event in [
            serde_json::json!({"type":"turn_started","messageId":"u1","content":"Fix the parser in src/parser.rs"}),
            serde_json::json!({"type":"assistant_message","messageId":"a1","text":"The tokenizer needed a guard"}),
            serde_json::json!({"type":"tool_call","toolCallId":"t1","name":"read_file","arguments":{"path":"src/tokenizer.rs"}}),
        ] {
            journal.append("run", event, None).unwrap();
        }
        drop(journal);
        let find = |query: &str| {
            search(&store, query, &cwd, false, None, 30, None)
                .unwrap()
                .results
        };
        assert_eq!(find("parser").len(), 1);
        assert_eq!(find("tokenizer").len(), 2);
        assert_eq!(find("guard")[0].role, "assistant");
        assert!(find("read_file")[0].title.contains("Fix the parser"));
        // The card of the call, as the window names it.
        assert_eq!(find("read_file")[0].message_uuid, "native-tool:t1");
    }

    #[test]
    fn the_turkish_letters_i_are_one_and_the_line_shown_is_the_one_that_says_it() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(&cwd, "turkish").unwrap();
        // Two hundred letters that take fewer bytes once they are folded stand before the words.
        let text = format!("{} İzin HATASI burada", "İ".repeat(200));
        let turn = serde_json::json!({"type":"turn_started","messageId":"u1","content":text});
        journal.append("run", turn, None).unwrap();
        drop(journal);
        for typed in ["izin", "İZİN", "hatası", "hatasi bu"] {
            let page = search(&store, typed, &cwd, false, None, 30, None).unwrap();
            assert!(
                page.results[0].snippet.ends_with("İzin HATASI burada"),
                "{typed}"
            );
        }
    }

    /// A chat that says "needle" once, last written `age` minutes ago.
    fn chat(store: &Store, cwd: &str, id: &str, age: u64) -> PathBuf {
        let mut journal = store.open(cwd, id).unwrap();
        journal
            .append(
                "run",
                serde_json::json!({"type":"turn_started","messageId":format!("{id}-1"),"content":"needle here"}),
                None,
            )
            .unwrap();
        let path = journal.dir.join("journal.jsonl");
        drop(journal);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age * 60))
            .unwrap();
        path
    }

    /// One result a page, from `cursor` to the end: the chats in the order they were found.
    fn rest(store: &Store, cwd: &str, all: bool, mut cursor: Option<String>) -> Vec<String> {
        let mut found = Vec::new();
        loop {
            let page = search(store, "needle", cwd, all, cursor.as_deref(), 1, None).unwrap();
            found.extend(page.results.into_iter().map(|result| result.session_id));
            cursor = page.cursor;
            if cursor.is_none() {
                return found;
            }
        }
    }

    #[test]
    fn the_chats_used_last_are_read_first_and_the_end_is_known() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        for (id, age) in [("a", 30), ("b", 10), ("c", 20)] {
            chat(&store, &cwd, id, age);
        }
        assert_eq!(rest(&store, &cwd, false, None), ["b", "c", "a"]);
        // A page that is full with the last of them does not offer another one.
        let page = search(&store, "needle", &cwd, false, None, 3, None).unwrap();
        assert_eq!(page.results.len(), 3);
        assert!(page.cursor.is_none());
    }

    #[test]
    fn a_chat_written_to_or_deleted_during_the_search_takes_no_other_with_it() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        let paths = [("a", 10), ("b", 20), ("c", 30), ("d", 40)]
            .map(|(id, age)| chat(&store, &cwd, id, age));
        let first = search(&store, "needle", &cwd, false, None, 1, None).unwrap();
        assert_eq!(first.results[0].session_id, "a");
        // The last in the order becomes the newest, and the next one goes.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::File::options()
            .write(true)
            .open(&paths[3])
            .unwrap()
            .set_modified(SystemTime::now())
            .unwrap();
        std::fs::remove_dir_all(paths[1].parent().unwrap()).unwrap();
        assert_eq!(rest(&store, &cwd, false, first.cursor), ["c", "d"]);

        // The one the cursor stands in goes too.
        let first = search(&store, "needle", &cwd, false, None, 1, None).unwrap();
        assert_eq!(first.results[0].session_id, "d");
        std::fs::remove_dir_all(paths[3].parent().unwrap()).unwrap();
        assert_eq!(rest(&store, &cwd, false, first.cursor), ["a", "c"]);
    }

    #[test]
    fn every_project_is_read_once() {
        let home = tempfile::tempdir().unwrap();
        let folders = [
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        ];
        let store = Store::new(&Paths::new(home.path()));
        for (at, folder) in folders.iter().enumerate() {
            let cwd = folder.path().to_string_lossy().into_owned();
            chat(&store, &cwd, &format!("p{at}-old"), 30);
            chat(&store, &cwd, &format!("p{at}-new"), 5);
        }
        let cwd = folders[0].path().to_string_lossy().into_owned();
        let found = rest(&store, &cwd, true, None);
        assert_eq!(found.len(), 6, "{found:?}");
        for pair in found.chunks(2) {
            let project = pair[0].strip_suffix("-new").expect("the newer chat first");
            assert_eq!(pair[1], format!("{project}-old"));
        }
        let mut each = found.clone();
        each.sort();
        each.dedup();
        assert_eq!(each.len(), 6);
    }

    #[test]
    fn an_expired_cursor_is_refused_instead_of_mixing_two_versions() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let store = Store::new(&Paths::new(home.path()));
        let mut journal = store.open(&cwd, "short").unwrap();
        journal
            .append(
                "run",
                serde_json::json!({"type":"turn_started","messageId":"u1","content":"needle here"}),
                None,
            )
            .unwrap();
        drop(journal);
        let cursor = format!("{CURSOR_PREFIX}999");
        assert!(search(&store, "needle", &cwd, false, Some(&cursor), 30, None).is_err());
    }
}
