//! The parsed symbols of a project's source files, kept in memory for the project-wide symbol
//! tools (`find_definitions`, `find_references`, `map_project`).
//!
//! Nothing is written to disk, in the project or in the app's data folder. A file's symbols are kept
//! with its length and modification time and parsed again when either changed, so an edit is seen
//! by the next call. The cache holds at most `CACHE_BYTES`; past that the files used longest ago
//! go first. A call that looks for one name parses only the files whose text holds that name.

use super::{files, grammars, outline, paths, search_files, ToolContext};
use globset::GlobMatcher;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

/// The memory the cache may hold across every chat of the process.
const CACHE_BYTES: usize = 96 * 1024 * 1024;
/// Source bytes one call reads before it stops.
const MAX_READ_BYTES: usize = 256 * 1024 * 1024;
/// Source files one call reads before it stops.
pub(super) const MAX_FILES: usize = 30_000;
/// Files read at once between two checks of the limits and of a cancel.
const BATCH: usize = 256;

struct Entry {
    len: u64,
    modified: Option<SystemTime>,
    symbols: Arc<outline::Symbols>,
    cost: usize,
    used: u64,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<PathBuf, Entry>,
    bytes: usize,
    clock: u64,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// About the memory one file's symbols hold.
fn cost(symbols: &outline::Symbols) -> usize {
    let definitions = symbols
        .definitions
        .iter()
        .map(|definition| definition.name.len() + definition.signature.len() + 96)
        .sum::<usize>();
    let references = symbols
        .references
        .iter()
        .map(|reference| reference.name.len() + 64)
        .sum::<usize>();
    definitions + references + 128
}

impl Cache {
    fn get(
        &mut self,
        path: &Path,
        len: u64,
        modified: Option<SystemTime>,
    ) -> Option<Arc<outline::Symbols>> {
        self.clock += 1;
        let clock = self.clock;
        let entry = self.entries.get_mut(path)?;
        if entry.len != len || entry.modified != modified {
            return None;
        }
        entry.used = clock;
        Some(entry.symbols.clone())
    }

    fn put(
        &mut self,
        path: PathBuf,
        len: u64,
        modified: Option<SystemTime>,
        symbols: Arc<outline::Symbols>,
    ) {
        self.clock += 1;
        let cost = cost(&symbols);
        if let Some(old) = self.entries.insert(
            path,
            Entry {
                len,
                modified,
                symbols,
                cost,
                used: self.clock,
            },
        ) {
            self.bytes -= old.cost;
        }
        self.bytes += cost;
        if self.bytes <= CACHE_BYTES {
            return;
        }
        // Down to three quarters, so the next files do not evict one at a time.
        let mut order = self
            .entries
            .iter()
            .map(|(path, entry)| (entry.used, path.clone()))
            .collect::<Vec<_>>();
        order.sort();
        for (_, path) in order {
            if self.bytes <= CACHE_BYTES / 4 * 3 {
                break;
            }
            if let Some(entry) = self.entries.remove(&path) {
                self.bytes -= entry.cost;
            }
        }
    }
}

/// What reading one file gave.
enum Read {
    Symbols(Arc<outline::Symbols>),
    /// Its text does not hold the name asked for, so it was not parsed.
    Absent,
    Secret,
    TooLarge,
    Unreadable,
    /// The parser gave up on it.
    Failed,
    Cancelled,
}

/// The source files of a scope, read.
#[derive(Default)]
pub(super) struct Scan {
    /// Every file that was parsed or came from the cache, in path order.
    pub(super) files: Vec<(PathBuf, Arc<outline::Symbols>)>,
    /// Source files in the scope, in a language the tools read.
    pub(super) sources: usize,
    pub(super) walk_limited: bool,
    /// Source files not read because a limit was reached.
    pub(super) not_read: usize,
    pub(super) too_large: usize,
    pub(super) secret: usize,
    pub(super) unreadable: usize,
    pub(super) failed: usize,
}

impl Scan {
    /// The notes a result carries about what was not read.
    pub(super) fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.walk_limited {
            notes.push(
                "The file walk stopped at its entry limit, so later files were not read; narrow it with path or glob."
                    .to_string(),
            );
        }
        if self.not_read > 0 {
            notes.push(format!(
                "{} source files were not read because one call reads at most {MAX_FILES} files and {} MiB; narrow it with path or glob.",
                self.not_read,
                MAX_READ_BYTES / (1024 * 1024)
            ));
        }
        if self.too_large > 0 {
            notes.push(format!(
                "{} files over {} MiB were not read.",
                self.too_large,
                super::symbols::MAX_PARSE_BYTES / (1024 * 1024)
            ));
        }
        if self.secret > 0 {
            notes.push(format!(
                "{} files whose names mark them as secret were not read.",
                self.secret
            ));
        }
        if self.unreadable + self.failed > 0 {
            notes.push(format!(
                "{} files could not be read or parsed.",
                self.unreadable + self.failed
            ));
        }
        notes
    }
}

/// The modification time and length a cached file is checked against.
fn stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let metadata = std::fs::metadata(path).ok()?;
    metadata
        .is_file()
        .then(|| (metadata.len(), metadata.modified().ok()))
}

fn read_one(
    path: &Path,
    grammar: usize,
    roots: &[PathBuf],
    needle: Option<&regex::bytes::Regex>,
    read_bytes: &AtomicUsize,
    cancelled: &AtomicBool,
) -> Read {
    if cancelled.load(Ordering::SeqCst) {
        return Read::Cancelled;
    }
    if paths::is_secret_file(path) {
        return Read::Secret;
    }
    if paths::revalidate(roots, path, false).is_err() {
        return Read::Unreadable;
    }
    let Some((len, modified)) = stamp(path) else {
        return Read::Unreadable;
    };
    if len > super::symbols::MAX_PARSE_BYTES as u64 {
        return Read::TooLarge;
    }
    if let Some(symbols) = cache()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(path, len, modified)
    {
        return Read::Symbols(symbols);
    }
    let Ok(bytes) = files::read_limited(path, super::symbols::MAX_PARSE_BYTES) else {
        return Read::Unreadable;
    };
    read_bytes.fetch_add(bytes.len(), Ordering::Relaxed);
    if needle.is_some_and(|needle| !needle.is_match(&bytes)) {
        return Read::Absent;
    }
    let Some((text, _)) = search_files::decode_text(bytes) else {
        return Read::Unreadable;
    };
    match outline::read(grammar, &text, true, cancelled) {
        Ok(symbols) => {
            let symbols = Arc::new(symbols);
            cache().lock().unwrap_or_else(PoisonError::into_inner).put(
                path.to_path_buf(),
                len,
                modified,
                symbols.clone(),
            );
            Read::Symbols(symbols)
        }
        Err(_) if cancelled.load(Ordering::SeqCst) => Read::Cancelled,
        Err(_) => Read::Failed,
    }
}

/// The source files under `base` (or `base` itself), parsed or taken from the cache. With `name`, a
/// file whose text does not hold it, ignoring case, is not parsed: a definition or a use of a name
/// holds the name.
pub(super) fn scan(
    context: &ToolContext,
    roots: &[PathBuf],
    base: &Path,
    glob: Option<&GlobMatcher>,
    name: Option<&str>,
) -> Result<Scan, String> {
    let threads = search_files::threads();
    let mut scan = Scan::default();
    let entries = if base.is_file() {
        vec![base.to_path_buf()]
    } else {
        let (entries, limited) = search_files::walk(context, roots, base, glob, threads)?;
        scan.walk_limited = limited;
        entries
    };
    let sources = entries
        .into_iter()
        .filter_map(|path| {
            let grammar = path
                .extension()
                .and_then(|extension| extension.to_str())
                .and_then(grammars::for_extension)?;
            Some((path, grammar))
        })
        .collect::<Vec<_>>();
    scan.sources = sources.len();
    let needle = name
        .map(|name| {
            regex::bytes::RegexBuilder::new(&regex::escape(name))
                .case_insensitive(true)
                .build()
                .map_err(|error| error.to_string())
        })
        .transpose()?;
    let read_bytes = AtomicUsize::new(0);
    let mut position = 0;
    while position < sources.len() {
        context.check_cancelled()?;
        if position >= MAX_FILES || read_bytes.load(Ordering::Relaxed) > MAX_READ_BYTES {
            scan.not_read = sources.len() - position;
            break;
        }
        let end = (position + BATCH).min(sources.len()).min(MAX_FILES);
        let batch = &sources[position..end];
        let paths = batch
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        let grammar_of = batch
            .iter()
            .map(|(path, grammar)| (path.as_path(), *grammar))
            .collect::<HashMap<_, _>>();
        let results = search_files::in_order(&paths, threads, |path| {
            read_one(
                path,
                grammar_of[path],
                roots,
                needle.as_ref(),
                &read_bytes,
                &context.cancelled,
            )
        });
        for (path, result) in paths.into_iter().zip(results) {
            match result.unwrap_or(Read::Failed) {
                Read::Symbols(symbols) => scan.files.push((path, symbols)),
                Read::Absent => {}
                Read::Secret => scan.secret += 1,
                Read::TooLarge => scan.too_large += 1,
                Read::Unreadable => scan.unreadable += 1,
                Read::Failed => scan.failed += 1,
                Read::Cancelled => return Err("Tool cancelled".into()),
            }
        }
        position = end;
    }
    Ok(scan)
}
