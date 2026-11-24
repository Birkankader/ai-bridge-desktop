//! `search_files`: find text in the workspace's files for the built-in agent.
//!
//! The walk is the `.gitignore`-aware `ignore` walker `list_files` uses, on several threads, and the
//! files are then searched on several threads in ordered batches, so the result is the one a single
//! thread gives, in path order. A file is read no further than it has to be: a name only binary
//! formats use (`.dll`, `.jar`, `.png`, ...) is never opened, a file over the size limit is read only
//! far enough to tell text from binary, and a file is searched once as a whole, line by line only
//! where that whole search found something.
//!
//! The query is a regular expression unless the model says otherwise. When it does not say, a line
//! holding the query as exact text matches too, so `arr[0]` or `$x` still find themselves while
//! `a|b` finds either: models write `|` alternations whether or not they set the flag, and a search
//! that silently finds nothing costs them a turn and a guess.

use super::{bounded, files, paths, result_text, string, ToolContext};
use crate::native::read_deny::ReadDeny;
use globset::GlobMatcher;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Entries the walk visits before it stops; folders count.
const MAX_ENTRIES: usize = 100_000;
/// The text one result holds before the page is full.
const MAX_SEARCH_BYTES: usize = 8 * 1024 * 1024;
/// The file bytes one search reads before it stops.
const MAX_SCANNED_BYTES: usize = 128 * 1024 * 1024;
/// The matches, or files, one page shows when `limit` does not say, and at most.
const MAX_LIMIT: usize = 500;
const MAX_CONTEXT_LINES: usize = 10;
const MAX_LINE_BYTES: usize = 8192;
/// How much of a file over the size limit is read: a NUL byte there marks it binary.
const SNIFF_BYTES: usize = 8 * 1024;
const MAX_NAMED_SKIPS: usize = 5;
const MAX_THREADS: usize = 8;
/// Files searched at once between two merges, which bounds the work done past a full page.
const BATCH: usize = 128;

/// Extensions only binary formats use: programs, libraries and objects; archives and disk images;
/// images, sound, video and fonts; documents and databases; GIS rasters, vectors and elevation. A
/// file with one is counted as binary without being opened: on Windows, opening every `.dll` and
/// `.jar` of a bundled JDK cost more than the search itself.
const BINARY_EXTENSIONS: &[&str] = &[
    "exe", "dll", "so", "dylib", "a", "lib", "o", "obj", "pdb", "class", "jar", "war", "ear",
    "jmod", "pyc", "pyo", "wasm", "node", "sys", "msi", "apk", "aab", "ipa", "deb", "rpm", "nupkg",
    "whl", "zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst", "tar", "iso", "dmg", "cab", "png",
    "jpg", "jpeg", "gif", "bmp", "ico", "webp", "tif", "tiff", "psd", "mp3", "mp4", "wav", "ogg",
    "flac", "avi", "mov", "mkv", "webm", "woff", "woff2", "ttf", "otf", "eot", "pdf", "doc",
    "docx", "xls", "xlsx", "ppt", "pptx", "sqlite", "db", "shp", "shx", "dbf", "gpkg", "mbtiles",
    "ecw", "jp2", "sid", "las", "laz", "dt0", "dt1", "dt2",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Content,
    Files,
    Count,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Content => "content",
            Mode::Files => "files_with_matches",
            Mode::Count => "count",
        }
    }
}

struct Query {
    /// Matched against one line at a time, without its line ending.
    line: regex::Regex,
    /// The same expression over a whole file, `^` and `$` at every line: one pass rejects a file
    /// with no match and finds the lines worth checking in one that has. `None` when the query
    /// anchors on the file itself (`\A`, `\z`) or turns line anchors off, where the two differ.
    whole: Option<regex::Regex>,
    /// Whether the query was read as a regular expression at all.
    regex: bool,
    /// The `regex` argument as the model sent it.
    asked: Option<bool>,
}

struct Options {
    mode: Mode,
    limit: usize,
    offset: usize,
    context_lines: usize,
}

fn optional_bool(args: &Value, key: &str) -> Result<Option<bool>, String> {
    args.get(key)
        .map(|value| value.as_bool().ok_or(format!("{key} must be boolean")))
        .transpose()
}

fn optional_count(args: &Value, key: &str) -> Result<Option<u64>, String> {
    args.get(key)
        .map(|value| {
            value
                .as_u64()
                .ok_or(format!("{key} must be a whole number of 0 or more"))
        })
        .transpose()
}

fn query(args: &Value, notes: &mut Vec<String>) -> Result<Query, String> {
    let query = string(args, "query")?;
    if query.is_empty() || query.len() > 4096 {
        return Err("query must contain 1–4096 bytes".into());
    }
    let asked = optional_bool(args, "regex")?;
    let case_insensitive = optional_bool(args, "case_insensitive")?.unwrap_or(false);
    let literal = regex::escape(query);
    let (pattern, regex) = match asked {
        Some(true) => (query.to_owned(), true),
        Some(false) => (literal, false),
        None if regex::Regex::new(query).is_err() => {
            notes.push(
                "query is not a valid regular expression, so it was searched as exact text.".into(),
            );
            (literal, false)
        }
        None if literal == query => (literal, true),
        None => (format!("(?:{query})|(?:{literal})"), true),
    };
    let build = |lines: bool| {
        regex::RegexBuilder::new(&pattern)
            .case_insensitive(case_insensitive)
            .multi_line(lines)
            .crlf(lines)
            .build()
    };
    let line = build(false).map_err(|_| "query is not a valid regular expression".to_string())?;
    let whole = if pattern.contains("\\A") || pattern.contains("\\z") || turns_off_lines(&pattern) {
        None
    } else {
        build(true).ok()
    };
    Ok(Query {
        line,
        whole,
        regex,
        asked,
    })
}

/// Whether an inline flag group such as `(?-m)`, `(?s-m:...)` or `(?-R)` turns line anchors or their
/// `\r\n` reading off, where `^` and `$` would no longer mean the same over a whole file as over one
/// line.
fn turns_off_lines(pattern: &str) -> bool {
    let bytes = pattern.as_bytes();
    (0..bytes.len().saturating_sub(1)).any(|at| {
        let escaped = bytes[..at]
            .iter()
            .rev()
            .take_while(|byte| **byte == b'\\')
            .count()
            % 2
            == 1;
        if escaped || bytes[at] != b'(' || bytes[at + 1] != b'?' {
            return false;
        }
        let flags = bytes[at + 2..]
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic() || **byte == b'-')
            .copied()
            .collect::<Vec<_>>();
        flags
            .iter()
            .position(|byte| *byte == b'-')
            .is_some_and(|minus| {
                flags[minus..]
                    .iter()
                    .any(|flag| matches!(flag, b'm' | b'R'))
            })
    })
}

fn options(args: &Value, notes: &mut Vec<String>) -> Result<Options, String> {
    let mode = match args.get("output_mode") {
        None => Mode::Content,
        Some(value) => match value.as_str() {
            Some("content") => Mode::Content,
            Some("files_with_matches") => Mode::Files,
            Some("count") => Mode::Count,
            _ => return Err("output_mode must be content, files_with_matches or count".into()),
        },
    };
    let limit = match optional_count(args, "limit")? {
        None => MAX_LIMIT,
        Some(0) => return Err("limit must be between 1 and 500".into()),
        Some(limit) if limit > MAX_LIMIT as u64 => {
            notes.push(format!(
                "limit is at most {MAX_LIMIT}, so this page shows {MAX_LIMIT}."
            ));
            MAX_LIMIT
        }
        Some(limit) => limit as usize,
    };
    let offset = optional_count(args, "offset")?
        .unwrap_or(0)
        .min(usize::MAX as u64) as usize;
    let context_lines = match optional_count(args, "context_lines")? {
        None => 0,
        Some(lines) if lines > MAX_CONTEXT_LINES as u64 => {
            notes.push(format!(
                "context_lines is at most {MAX_CONTEXT_LINES}, so {MAX_CONTEXT_LINES} lines are shown around each match."
            ));
            MAX_CONTEXT_LINES
        }
        Some(lines) => lines as usize,
    };
    Ok(Options {
        mode,
        limit,
        offset,
        context_lines,
    })
}

/// The search of one file.
enum Outcome {
    Secret,
    Binary,
    Unreadable,
    TooLarge,
    Cancelled,
    Text {
        bytes: usize,
        lossy: bool,
        hits: Hits,
    },
}

#[derive(Default)]
struct Hits {
    /// Zero-based numbers of the matching lines, in order: at most `keep` in content mode, the
    /// first one in files mode, none in count mode.
    lines: Vec<usize>,
    /// The matching lines counted: all of them in count mode.
    count: u64,
    /// More lines matched than content mode kept.
    more: bool,
    /// The text of every line a kept match shows, its own and its context, cut at 8 KiB.
    text: BTreeMap<usize, String>,
    /// The file's number of lines, where context stops.
    total: usize,
}

/// What one file's search keeps.
#[derive(Clone, Copy)]
struct Keep {
    mode: Mode,
    /// Matches kept in content mode: enough for whatever the page can still take from this file.
    matches: usize,
    context_lines: usize,
}

fn binary_name(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            BINARY_EXTENSIONS
                .iter()
                .any(|binary| binary.eq_ignore_ascii_case(extension))
        })
}

fn utf16(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff])
}

/// Whether the start of a file over the size limit says it is binary.
fn starts_binary(path: &Path) -> bool {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    match std::fs::File::open(path) {
        Ok(file) => {
            if file
                .take(SNIFF_BYTES as u64)
                .read_to_end(&mut head)
                .is_err()
            {
                return false;
            }
        }
        Err(_) => return false,
    }
    !utf16(&head) && head.contains(&0)
}

/// The text of a file, and whether bytes that are not UTF-8 were replaced to get it. `None` is a
/// file that is not text. The symbol tools read files the same way.
pub(super) fn decode_text(mut bytes: Vec<u8>) -> Option<(String, bool)> {
    if utf16(&bytes) {
        return files::decode(&bytes).ok().map(|(text, _)| (text, false));
    }
    if bytes.contains(&0) {
        return None;
    }
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        bytes.drain(..3);
    }
    let (text, lossy) = match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(error) => (String::from_utf8_lossy(error.as_bytes()).into_owned(), true),
    };
    (!files::binary(&text)).then_some((text, lossy))
}

fn text_of(bytes: Vec<u8>) -> Result<(String, bool), Outcome> {
    decode_text(bytes).ok_or(Outcome::Binary)
}

fn search_file(
    path: &Path,
    roots: &[PathBuf],
    query: &Query,
    keep: Keep,
    cancelled: &AtomicBool,
) -> Outcome {
    if cancelled.load(Ordering::SeqCst) {
        return Outcome::Cancelled;
    }
    // Search returns a file's lines with no approval, so it does not open a secret file.
    if paths::is_secret_file(path) {
        return Outcome::Secret;
    }
    if binary_name(path) {
        return Outcome::Binary;
    }
    if paths::revalidate(roots, path, false).is_err() {
        return Outcome::Unreadable;
    }
    let Ok(metadata) = std::fs::metadata(path) else {
        return Outcome::Unreadable;
    };
    if metadata.len() > files::MAX_FILE as u64 {
        return if starts_binary(path) {
            Outcome::Binary
        } else {
            Outcome::TooLarge
        };
    }
    let Ok(bytes) = files::read_limited(path, files::MAX_FILE) else {
        return Outcome::Unreadable;
    };
    let size = bytes.len();
    match text_of(bytes) {
        Ok((text, lossy)) => Outcome::Text {
            bytes: size,
            lossy,
            hits: find(&text, query, keep),
        },
        Err(outcome) => outcome,
    }
}

/// Whether a `\r` stands inside a line rather than before its `\n`. A line keeps such a character,
/// where `.` matches it, while the whole-text expression reads it as the end of a line.
fn lone_carriage_return(text: &str) -> bool {
    text.match_indices('\r')
        .any(|(at, _)| text.as_bytes().get(at + 1) != Some(&b'\n'))
}

fn find(text: &str, query: &Query, keep: Keep) -> Hits {
    let mut hits = Hits::default();
    let whole = query.whole.as_ref().filter(|_| !lone_carriage_return(text));
    if whole.is_some_and(|whole| !whole.is_match(text)) {
        return hits;
    }
    let lines = text.lines().collect::<Vec<_>>();
    hits.total = lines.len();
    // Whether the search of this file is over.
    let record = |index: usize, hits: &mut Hits| match keep.mode {
        Mode::Files => {
            hits.count = 1;
            hits.lines.push(index);
            true
        }
        Mode::Count => {
            hits.count += 1;
            false
        }
        Mode::Content if hits.lines.len() < keep.matches => {
            hits.count += 1;
            hits.lines.push(index);
            false
        }
        Mode::Content => {
            hits.more = true;
            true
        }
    };
    match whole {
        Some(whole) => {
            let starts = lines
                .iter()
                .map(|line| line.as_ptr() as usize - text.as_ptr() as usize)
                .collect::<Vec<_>>();
            let mut at = 0;
            // Every line with a match holds the start of a match of the whole text, so only those
            // lines are checked, each once, in order.
            while let Some(found) = whole.find_at(text, at) {
                let index = starts
                    .partition_point(|start| *start <= found.start())
                    .saturating_sub(1);
                let Some(line) = lines.get(index) else {
                    break;
                };
                if query.line.is_match(line) && record(index, &mut hits) {
                    break;
                }
                match starts.get(index + 1) {
                    Some(next) => at = *next,
                    None => break,
                }
            }
        }
        None => {
            for (index, line) in lines.iter().enumerate() {
                if query.line.is_match(line) && record(index, &mut hits) {
                    break;
                }
            }
        }
    }
    if keep.mode == Mode::Content {
        for &index in &hits.lines {
            let first = index.saturating_sub(keep.context_lines);
            let end = (index + keep.context_lines + 1).min(lines.len());
            for (shown, line) in lines.iter().enumerate().take(end).skip(first) {
                hits.text
                    .entry(shown)
                    .or_insert_with(|| bounded(line, MAX_LINE_BYTES).to_owned());
            }
        }
    }
    hits
}

/// The files under `base` in path order, and whether the walk stopped at its entry limit.
pub(super) fn walk(
    context: &ToolContext,
    roots: &[PathBuf],
    base: &Path,
    glob: Option<&GlobMatcher>,
    threads: usize,
) -> Result<(Vec<PathBuf>, bool), String> {
    let deny = ReadDeny::load(context.data_dir.as_deref());
    walk_until(&context.cancelled, roots, base, glob, threads, deny)
}

/// [`walk`] for work that belongs to no tool call: it ends when `cancelled` is set. A file or folder
/// `deny` names is left out, with everything under it.
pub(super) fn walk_until(
    cancelled: &AtomicBool,
    roots: &[PathBuf],
    base: &Path,
    glob: Option<&GlobMatcher>,
    threads: usize,
    deny: ReadDeny,
) -> Result<(Vec<PathBuf>, bool), String> {
    let check_cancelled = || {
        if cancelled.load(Ordering::SeqCst) {
            Err("Tool cancelled".to_string())
        } else {
            Ok(())
        }
    };
    check_cancelled()?;
    paths::revalidate(roots, base, false)?;
    let mut builder = ignore::WalkBuilder::new(base);
    builder
        .hidden(false)
        .follow_links(false)
        .parents(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .require_git(false)
        .threads(threads)
        .max_depth(Some(64));
    let kept_roots = roots.to_vec();
    builder.filter_entry(move |entry| {
        !entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
            && paths::reject_link(entry.path()).is_ok()
            && !deny.denies(&kept_roots, entry.path())
    });
    let visited = AtomicUsize::new(0);
    let limited = AtomicBool::new(false);
    let found = Mutex::new(Vec::new());
    builder.build_parallel().run(|| {
        Box::new(|item| {
            use ignore::WalkState;
            if cancelled.load(Ordering::SeqCst) {
                return WalkState::Quit;
            }
            let Ok(entry) = item else {
                return WalkState::Continue;
            };
            if entry.depth() == 0 {
                return WalkState::Continue;
            }
            if visited.fetch_add(1, Ordering::SeqCst) >= MAX_ENTRIES {
                limited.store(true, Ordering::SeqCst);
                return WalkState::Quit;
            }
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                return WalkState::Continue;
            }
            if let Some(glob) = glob {
                let relative = entry
                    .path()
                    .strip_prefix(base)
                    .unwrap_or(entry.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                if !glob.is_match(&relative) {
                    return WalkState::Continue;
                }
            }
            found
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(entry.into_path());
            WalkState::Continue
        })
    });
    check_cancelled()?;
    let mut found = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    found.sort();
    Ok((found, limited.load(Ordering::SeqCst)))
}

/// The threads a walk and its file work use.
pub(super) fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |threads| threads.get())
        .clamp(1, MAX_THREADS)
}

/// `job` run over `batch` on `threads` threads; the results come back in the batch's order, `None`
/// where a job panicked. The symbol tools parse files the same way.
pub(super) fn in_order<T, F>(batch: &[PathBuf], threads: usize, job: F) -> Vec<Option<T>>
where
    T: Send,
    F: Fn(&Path) -> T + Sync,
{
    if threads <= 1 || batch.len() <= 1 {
        return batch.iter().map(|path| Some(job(path))).collect();
    }
    let next = AtomicUsize::new(0);
    let slots = batch
        .iter()
        .map(|_| Mutex::new(None))
        .collect::<Vec<Mutex<Option<T>>>>();
    std::thread::scope(|scope| {
        for _ in 0..threads.min(batch.len()) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = batch.get(index) else {
                    break;
                };
                let result = job(path);
                *slots[index].lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| slot.into_inner().unwrap_or_else(PoisonError::into_inner))
        .collect()
}

/// One batch searched on `threads` threads; the outcomes come back in the batch's order.
fn search_batch<F>(batch: &[PathBuf], threads: usize, job: F) -> Vec<Outcome>
where
    F: Fn(&Path) -> Outcome + Sync,
{
    in_order(batch, threads, job)
        .into_iter()
        .map(|outcome| outcome.unwrap_or(Outcome::Unreadable))
        .collect()
}

/// The page being written, in path order.
struct Page {
    mode: Mode,
    limit: usize,
    context_lines: usize,
    /// Results still to skip for `offset`.
    skip: usize,
    /// Matches shown (content), files shown (files) or files counted (count).
    shown: usize,
    /// Matching lines the page shows, or counts in count mode.
    matches: u64,
    files: usize,
    output: String,
    full: bool,
}

impl Page {
    /// What a file searched now keeps in content mode: enough for this page however many of the
    /// batch's earlier files are skipped or shown.
    fn keep(&self) -> usize {
        self.skip
            .saturating_add(self.limit - self.shown)
            .saturating_add(1)
    }

    fn add(&mut self, path: &Path, hits: Hits) {
        match self.mode {
            Mode::Content => self.add_lines(path, hits),
            Mode::Files | Mode::Count => {
                if hits.count == 0 {
                    return;
                }
                if self.skip > 0 {
                    self.skip -= 1;
                    return;
                }
                if self.mode == Mode::Files {
                    self.output.push_str(&format!("{}\n", path.display()));
                } else {
                    self.output
                        .push_str(&format!("{}:{}\n", path.display(), hits.count));
                }
                self.shown += 1;
                self.files += 1;
                self.matches += hits.count;
                self.full = self.shown == self.limit || self.output.len() >= MAX_SEARCH_BYTES;
            }
        }
    }

    fn add_lines(&mut self, path: &Path, hits: Hits) {
        let skipped = self.skip.min(hits.lines.len());
        self.skip -= skipped;
        let available = &hits.lines[skipped..];
        let take = available.len().min(self.limit - self.shown);
        // A file keeps one match more than the page can take, so a file that kept that many and
        // more fills the page here.
        if take < available.len() || hits.more {
            self.full = true;
        }
        let selected = &available[..take];
        if selected.is_empty() {
            return;
        }
        if !self.output.is_empty() {
            self.output.push('\n');
        }
        self.output.push_str(&format!("{}\n", path.display()));
        self.files += 1;
        let match_set = selected.iter().copied().collect::<HashSet<_>>();
        let mut last = 0usize;
        for (group, &index) in selected.iter().enumerate() {
            let first = index.saturating_sub(self.context_lines).max(last);
            let end = (index + self.context_lines + 1).min(hits.total);
            if first > last && group > 0 {
                self.output.push_str("--\n");
            }
            for shown in first..end {
                let separator = if match_set.contains(&shown) { ':' } else { '-' };
                let text = hits.text.get(&shown).map_or("", String::as_str);
                self.output
                    .push_str(&format!("{}{separator}{text}\n", shown + 1));
            }
            last = end;
            self.shown += 1;
            self.matches += 1;
            if self.output.len() >= MAX_SEARCH_BYTES {
                self.full = true;
                break;
            }
        }
        if self.shown == self.limit {
            self.full = true;
        }
    }
}

pub(super) fn run(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    args: &Value,
) -> Result<Value, String> {
    let mut notes = Vec::new();
    let query = query(args, &mut notes)?;
    let options = options(args, &mut notes)?;
    let glob = files::glob_matcher(args.get("glob"))?;
    let threads = threads();
    let (entries, entry_limit) = if path.is_file() {
        (vec![path.to_path_buf()], false)
    } else {
        walk(context, roots, path, glob.as_ref(), threads)?
    };
    let mut page = Page {
        mode: options.mode,
        limit: options.limit,
        context_lines: options.context_lines,
        skip: options.offset,
        shown: 0,
        matches: 0,
        files: 0,
        output: String::new(),
        full: false,
    };
    let mut scanned = 0usize;
    let mut not_searched = 0usize;
    let mut too_large = Vec::new();
    let mut secret = 0usize;
    let mut unreadable = 0usize;
    let mut lossy = 0usize;
    let mut position = 0;
    'batches: while position < entries.len() {
        context.check_cancelled()?;
        let batch = &entries[position..(position + BATCH).min(entries.len())];
        let keep = Keep {
            mode: options.mode,
            matches: page.keep(),
            context_lines: options.context_lines,
        };
        let outcomes = search_batch(batch, threads, |file| {
            search_file(file, roots, &query, keep, &context.cancelled)
        });
        for (index, outcome) in outcomes.into_iter().enumerate() {
            let at = position + index;
            match outcome {
                Outcome::Cancelled => return Err("Tool cancelled".into()),
                Outcome::Secret => secret += 1,
                Outcome::Binary | Outcome::Unreadable => unreadable += 1,
                Outcome::TooLarge => too_large.push(&entries[at]),
                Outcome::Text {
                    bytes,
                    lossy: replaced,
                    hits,
                } => {
                    scanned += bytes;
                    if scanned > MAX_SCANNED_BYTES {
                        not_searched = entries.len() - at;
                        break 'batches;
                    }
                    lossy += usize::from(replaced);
                    page.add(&entries[at], hits);
                    if page.full {
                        break 'batches;
                    }
                }
            }
        }
        position += batch.len();
    }
    let mut lead = Vec::new();
    if entry_limit {
        lead.push(format!(
            "The file walk stopped at {MAX_ENTRIES} entries, so later files were not searched; narrow it with path or glob."
        ));
    }
    if not_searched > 0 {
        lead.push(format!(
            "The search stopped after scanning {} MiB, so {not_searched} files were not searched; narrow it with path or glob.",
            MAX_SCANNED_BYTES / (1024 * 1024)
        ));
    }
    let next_offset = options.offset.saturating_add(page.shown);
    if page.full {
        let unit = if options.mode == Mode::Content {
            "matches"
        } else {
            "files"
        };
        lead.push(format!(
            "This page is full at {} {unit}; more may follow: call search_files again with offset {next_offset}.",
            page.shown
        ));
    }
    if !too_large.is_empty() {
        let names = too_large
            .iter()
            .take(MAX_NAMED_SKIPS)
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let more = too_large.len().saturating_sub(MAX_NAMED_SKIPS);
        let others = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        lead.push(format!(
            "{} files over {} MiB were skipped ({names}{others}); read those with read_file.",
            too_large.len(),
            files::MAX_FILE / (1024 * 1024)
        ));
    }
    if secret > 0 {
        lead.push(format!(
            "{secret} files whose names mark them as secret were skipped; read_file can read one after an approval, except AI Bridge's own credential files, which it never reads."
        ));
    }
    if unreadable > 0 {
        lead.push(format!(
            "{unreadable} binary or unreadable files were skipped."
        ));
    }
    if lossy > 0 {
        lead.push(format!(
            "{lossy} files are not UTF-8 text; they were searched with the characters that are not UTF-8 shown as \u{fffd}."
        ));
    }
    if page.shown == 0 && not_searched == 0 {
        if options.offset > 0 {
            lead.push(format!(
                "There are no results after the first {}.",
                options.offset
            ));
        } else if query.asked == Some(false) && string(args, "query")?.contains('|') {
            lead.push(
                "No line holds this exact text. `|` separates alternatives only in a regular expression: leave regex unset or set it to true."
                    .into(),
            );
        }
    }
    lead.append(&mut notes);
    let mut result = result_text(context, &page.output)?;
    result["searchLimitReached"] = json!(entry_limit || not_searched > 0 || page.full);
    result["skippedFiles"] = json!(too_large.len() + secret + unreadable);
    result["skippedTooLarge"] = json!(too_large.len());
    result["skippedSecret"] = json!(secret);
    result["notSearchedFiles"] = json!(not_searched);
    result["matchCount"] = json!(page.matches);
    result["fileCount"] = json!(page.files);
    result["outputMode"] = json!(options.mode.name());
    result["regex"] = json!(query.regex);
    if page.full {
        result["nextOffset"] = json!(next_offset);
    }
    if !lead.is_empty() {
        result["notice"] = json!(lead.join(" "));
    }
    Ok(result)
}
