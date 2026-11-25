//! `search_code`: finding code by what it does.
//!
//! The source files of a project folder are cut into pieces (`chunk`), each piece is turned into a
//! vector by the embedding model of the chat's provider profile (`embed`), and the vectors are kept
//! under the app's data folder (`store`). A search turns the question into a vector the same way
//! and lists the pieces most like it, with the pieces whose text holds the question's words (BM25
//! over the words kept per piece) and whose path and definition names hold them mixed in.
//!
//! The index is brought up to date by a pass: it walks the folder, reads only the files whose
//! length or modification time changed, embeds only the pieces whose text is new, and writes as it
//! goes, so a pass that is cut off loses a few seconds of work. A pass starts when a turn starts
//! and when a search is made, and runs beside them: a search waits a bounded time for it and then
//! answers from what the index holds, saying so. One process adds to an index at a time; another
//! one reads what is there.
//!
//! Only a profile that names an embedding model has this tool. Nothing here asks for approval: the
//! files go to the same provider the chat's own requests go to, and only the ones the file tools
//! would read (`.gitignore` honoured, secret files and links left out).

mod chunk;
pub(crate) mod embed;
mod store;

pub use embed::Embedder;

use super::{
    edit_lock, files, outline, paths, project_symbols, result_text, search_files, ToolContext,
};
use crate::native::read_deny::ReadDeny;
use globset::GlobMatcher;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use store::{Bag, FileEntry, Hash, Manifest, PieceRef, Terms, Vectors};
use tokio::sync::watch;

/// Files cut between two looks at the stop flag and two writes of progress.
const FILE_BATCH: usize = 32;
/// The pieces and characters one embedding request holds, and the requests sent at once.
const REQUEST_TEXTS: usize = 16;
const REQUEST_CHARS: usize = 48_000;
const AT_ONCE: usize = 2;
/// A larger source file is generated more often than written, and is not read.
const MAX_FILE_BYTES: usize = 512 * 1024;
/// The pieces one folder's index holds.
const MAX_PIECES: usize = 200_000;
/// How long a search waits for the index to be brought up to date before it answers from what
/// there is, counted from when the pass began; and the least it waits for a pass that has already
/// run longer than that, so the searches made while a large project is first read stay quick.
const WAIT: Duration = Duration::from_secs(20);
const SHORT_WAIT: Duration = Duration::from_secs(1);
/// A turn's start does not look at the folder again this soon after a pass.
const WARM_GAP: Duration = Duration::from_secs(60);
/// A pass that failed is not tried again sooner than this.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// The manifest is written this often while a long pass runs.
const SAVE_EVERY: Duration = Duration::from_secs(30);
/// The pieces a search lists, by default and at most.
const DEFAULT_RESULTS: usize = 8;
const MAX_RESULTS: usize = 30;
/// The lines of source one result shows in all, and the characters of one line.
const SOURCE_LINES: usize = 240;
const MAX_SOURCE_LINE: usize = 400;
const MAX_QUESTION: usize = 1000;
/// The projects whose vectors stay in memory.
const KEEP_LOADED: usize = 3;
/// What a ranking by names counts for beside the ranking by meaning, and the constant of
/// reciprocal rank fusion.
const NAME_WEIGHT: f32 = 0.5;
/// The weight of the ranking by the words a piece's text holds. Not measured.
const WORDS_WEIGHT: f32 = 1.0;
const FUSION: f32 = 60.0;
/// BM25's constants, as search engines use them.
const BM25_K1: f32 = 1.2;
const BM25_B: f32 = 0.75;
/// Words of a question that name nothing.
const STOP_WORDS: &[&str] = &[
    "the", "an", "of", "in", "on", "to", "is", "are", "be", "and", "or", "for", "that", "which",
    "where", "what", "how", "does", "do", "it", "its", "this", "with", "from", "by", "as", "at",
    "when", "code", "function", "method", "class", "file", "we", "get", "set",
];

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a tool call needs to search: the index, the profile's embedder, and for a delegated child
/// the folder its work tree was copied from, whose vectors it reads.
#[derive(Clone)]
pub struct Search {
    pub index: Arc<CodeIndex>,
    pub embedder: Arc<Embedder>,
    pub source: Option<PathBuf>,
}

/// Where a pass is.
#[derive(Clone, Debug, Default)]
struct Status {
    running: bool,
    /// When the pass that runs began.
    started: Option<Instant>,
    finished: Option<Instant>,
    error: Option<String>,
    /// Source files in the folder, and how many of them the manifest holds.
    files: usize,
    read: usize,
    pieces: usize,
    limited: bool,
    walk_limited: bool,
    /// Another process holds the write lock, so this one only reads.
    read_only: bool,
}

struct Root {
    path: PathBuf,
    /// Whether this folder's manifest is written to disk. A child's work tree is gone after its
    /// task, so its manifest lives in memory only.
    persist: bool,
    manifest: RwLock<Arc<Manifest>>,
    status: watch::Sender<Status>,
}

struct Project {
    dir: PathBuf,
    name: String,
    /// The embedding source the vectors are for, and its model's name.
    source: String,
    model: String,
    vectors: RwLock<Vectors>,
    /// The words of each piece, for the ranking by words.
    terms: RwLock<Terms>,
    roots: Mutex<HashMap<PathBuf, Arc<Root>>>,
    /// Set when the index is deleted or replaced: its passes end.
    stop: AtomicBool,
    used: Mutex<Instant>,
}

/// Every project's index of this process.
pub struct CodeIndex {
    dir: PathBuf,
    projects: Mutex<HashMap<String, Arc<Project>>>,
    wait: Duration,
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

impl CodeIndex {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(store::FOLDER),
            projects: Mutex::new(HashMap::new()),
            wait: WAIT,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_wait(data_dir: &Path, wait: Duration) -> Self {
        Self {
            wait,
            ..Self::new(data_dir)
        }
    }

    /// Waits until no pass of this process runs.
    #[cfg(test)]
    pub(crate) async fn settled(&self) {
        let roots = lock(&self.projects)
            .values()
            .flat_map(|project| lock(&project.roots).values().cloned().collect::<Vec<_>>())
            .collect::<Vec<_>>();
        for root in roots {
            let mut status = root.status.subscribe();
            while status.borrow_and_update().running {
                if status.changed().await.is_err() {
                    break;
                }
            }
        }
    }

    /// The index of the project `identity` is a folder of, opened for `embedder`. An index made
    /// with another model or endpoint is emptied first. Reads the vectors from disk, so this is
    /// called on a blocking thread.
    fn project(&self, identity: &Path, embedder: &Embedder) -> Result<Arc<Project>, String> {
        let folder = crate::native::memory::folder::of(identity);
        let id = folder.write_id().to_owned();
        let source = embedder.source();
        {
            let mut projects = lock(&self.projects);
            if let Some(project) = projects.get(&id) {
                if project.source == source && !project.stop.load(Ordering::SeqCst) {
                    *lock(&project.used) = Instant::now();
                    return Ok(project.clone());
                }
                project.stop.store(true, Ordering::SeqCst);
                projects.remove(&id);
            }
        }
        let dir = self.dir.join(&id);
        std::fs::create_dir_all(&dir)
            .map_err(|error| format!("The code index could not be made ({error})."))?;
        if store::source(&dir).as_deref() != Some(source.as_str()) {
            // Only the holder of the write lock may empty an index.
            let Some(_held) = edit_lock::try_lock(&dir.join(store::LOCK)).ok().flatten() else {
                return Err(
                    "Another AI Bridge process is building this project's index with another embedding model; search again when it has finished."
                        .into(),
                );
            };
            store::clear(&dir);
            store::save_meta(&dir, &source, embedder.model(), &folder.name, identity)?;
        }
        let project = Arc::new(Project {
            vectors: RwLock::new(Vectors::load(&dir)),
            terms: RwLock::new(Terms::load(&dir)),
            dir,
            name: folder.name,
            source,
            model: embedder.model().to_owned(),
            roots: Mutex::new(HashMap::new()),
            stop: AtomicBool::new(false),
            used: Mutex::new(Instant::now()),
        });
        let mut projects = lock(&self.projects);
        if let Some(existing) = projects.get(&id) {
            if existing.source == project.source && !existing.stop.load(Ordering::SeqCst) {
                return Ok(existing.clone());
            }
        }
        projects.insert(id.clone(), project.clone());
        while projects.len() > KEEP_LOADED {
            let oldest = projects
                .iter()
                .filter(|(other, _)| **other != id)
                .min_by_key(|(_, project)| *lock(&project.used))
                .map(|(other, _)| other.clone());
            match oldest {
                // A pass of it that still runs keeps it alive and ends on its own.
                Some(other) => projects.remove(&other),
                None => break,
            };
        }
        Ok(project)
    }

    /// Brings the index of a turn's folders up to date beside the turn. Never waits and never fails:
    /// a search says what is wrong.
    pub fn warm(self: &Arc<Self>, search: &Search, roots: &[PathBuf]) {
        let Ok(roots) = paths::canonical_roots(roots) else {
            return;
        };
        let search = search.clone();
        tokio::spawn(async move {
            for (position, root) in roots.into_iter().enumerate() {
                let identity = match (&search.source, position) {
                    (Some(source), 0) => source.clone(),
                    _ => root.clone(),
                };
                if let Ok((project, state)) = search.opened(&root, &identity).await {
                    start(&project, &state, &search.embedder, WARM_GAP);
                }
            }
        });
    }

    /// `GET_CODE_INDEXES`: the indexes on disk, for Settings.
    pub fn list(&self) -> Value {
        let mut indexes = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| store::described(&entry.path()))
            .collect::<Vec<_>>();
        indexes.sort_by(|a, b| {
            a["name"]
                .as_str()
                .unwrap_or("")
                .cmp(b["name"].as_str().unwrap_or(""))
        });
        let bytes = indexes
            .iter()
            .map(|index| index["bytes"].as_u64().unwrap_or(0))
            .sum::<u64>();
        json!({"indexes": indexes, "bytes": bytes})
    }

    /// `DELETE_CODE_INDEXES`: removes every index. They are made again from the projects when a
    /// chat next searches. A blocking call: a pass that runs is told to stop and is waited for.
    pub fn delete_all(&self) -> Result<(), String> {
        for (_, project) in lock(&self.projects).drain() {
            project.stop.store(true, Ordering::SeqCst);
        }
        let mut error = None;
        for _ in 0..40 {
            match std::fs::remove_dir_all(&self.dir) {
                Ok(()) => return Ok(()),
                Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(failure) => error = Some(failure),
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err(format!(
            "The code indexes could not be removed ({}).",
            error.map_or_else(String::new, |error| error.to_string())
        ))
    }
}

impl Project {
    fn root(&self, path: &Path, persist: bool) -> Arc<Root> {
        let mut roots = lock(&self.roots);
        if let Some(root) = roots.get(path) {
            return root.clone();
        }
        let manifest = if persist {
            store::load_manifest(&self.dir, path)
        } else {
            Manifest::new()
        };
        let root = Arc::new(Root {
            path: path.to_path_buf(),
            persist,
            manifest: RwLock::new(Arc::new(manifest)),
            status: watch::channel(Status::default()).0,
        });
        roots.insert(path.to_path_buf(), root.clone());
        root
    }
}

impl Search {
    /// The project and folder state of one root, read from disk when this process has not yet.
    async fn opened(
        &self,
        root: &Path,
        identity: &Path,
    ) -> Result<(Arc<Project>, Arc<Root>), String> {
        let (index, embedder) = (self.index.clone(), self.embedder.clone());
        let (root, identity) = (root.to_path_buf(), identity.to_path_buf());
        tokio::task::spawn_blocking(move || {
            let project = index.project(&identity, &embedder)?;
            let state = project.root(&root, identity == root);
            Ok((project, state))
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

/// Starts a pass over a folder unless one runs, or one ended less than `gap` ago.
fn start(project: &Arc<Project>, root: &Arc<Root>, embedder: &Arc<Embedder>, gap: Duration) {
    let started = root.status.send_if_modified(|status| {
        if status.running {
            return false;
        }
        if let Some(finished) = status.finished {
            let gap = if status.error.is_some() {
                gap.max(RETRY_AFTER)
            } else {
                gap
            };
            if finished.elapsed() < gap {
                return false;
            }
        }
        status.running = true;
        status.started = Some(Instant::now());
        true
    });
    if started {
        let (project, root, embedder) = (project.clone(), root.clone(), embedder.clone());
        tokio::spawn(async move {
            let error = pass(&project, &root, &embedder).await.err();
            root.status.send_modify(|status| {
                status.running = false;
                status.finished = Some(Instant::now());
                status.error = error;
            });
        });
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// A file's length and modification time, as the manifest keeps them.
fn stamp(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos() as u64);
    metadata.is_file().then_some((metadata.len(), modified))
}

/// What a walk of a folder found.
struct Listing {
    /// The files that did not change, with the pieces they had.
    kept: Manifest,
    changed: Vec<PathBuf>,
    files: usize,
    /// A file the manifest held is gone from the folder.
    forgotten: bool,
    walk_limited: bool,
}

fn list(project: &Project, root: &Root, writer: bool) -> Result<Listing, String> {
    let roots = vec![root.path.clone()];
    let (entries, walk_limited) = search_files::walk_until(
        &project.stop,
        &roots,
        &root.path,
        None,
        search_files::threads(),
        // The index is `<data dir>/code-index/<id>`. A file the user keeps from the agent is never
        // cut or embedded, and one already in the manifest leaves it.
        ReadDeny::load(project.dir.parent().and_then(Path::parent)),
    )?;
    let old = read(&root.manifest).clone();
    let vectors = read(&project.vectors);
    let terms = read(&project.terms);
    let mut seen = 0;
    let mut listing = Listing {
        kept: Manifest::new(),
        changed: Vec::new(),
        files: 0,
        forgotten: false,
        walk_limited,
    };
    for path in entries {
        if chunk::kind(&path).is_none() || paths::is_secret_file(&path) {
            continue;
        }
        let Some((len, modified)) = stamp(&path) else {
            continue;
        };
        listing.files += 1;
        let name = relative(&root.path, &path);
        seen += usize::from(old.contains_key(&name));
        match old.get(&name) {
            // A process that only reads has no way to make a missing vector, so it does not look
            // for one on every pass. A piece without its words (an index made before they were
            // kept) has its file read and cut again, and nothing embedded again.
            Some(entry)
                if entry.len == len
                    && entry.modified == modified
                    && (!writer
                        || entry
                            .pieces
                            .iter()
                            .all(|piece| vectors.has(&piece.hash) && terms.has(&piece.hash))) =>
            {
                listing.kept.insert(name, entry.clone());
            }
            _ => listing.changed.push(path),
        }
    }
    listing.forgotten = seen < old.len();
    Ok(listing)
}

/// One file cut into its pieces: what the manifest keeps, and the text and words of each piece by
/// its hash.
type Cut = (String, FileEntry, Vec<(Hash, String, Bag)>);

/// The text of a file the index reads: inside the folder, not too large, text, and written by hand.
fn text_of(root: &Path, path: &Path, len: u64) -> Option<String> {
    if len > MAX_FILE_BYTES as u64 || paths::revalidate(&[root.to_path_buf()], path, false).is_err()
    {
        return None;
    }
    let bytes = files::read_limited(path, MAX_FILE_BYTES).ok()?;
    let (text, _) = search_files::decode_text(bytes)?;
    chunk::readable(&text).then_some(text)
}

fn cut(root: &Path, path: &Path, stop: &AtomicBool) -> Option<Cut> {
    let (len, modified) = stamp(path)?;
    let name = relative(root, path);
    let grammar = chunk::kind(path)?;
    let pieces = text_of(root, path, len).map_or_else(Vec::new, |text| {
        let symbols = grammar.and_then(|grammar| outline::read(grammar, &text, false, stop).ok());
        chunk::pieces(&name, &text, symbols.as_ref())
    });
    let texts = pieces
        .iter()
        .map(|piece| (piece.hash(), piece.text.clone(), Bag::of(&piece.text)))
        .collect();
    let entry = FileEntry {
        len,
        modified,
        pieces: pieces
            .into_iter()
            .map(|piece| PieceRef {
                start: piece.start as u32,
                end: piece.end as u32,
                hash: piece.hash(),
                inside: piece.inside,
                names: piece.names,
            })
            .collect(),
    };
    Some((name, entry, texts))
}

/// The vectors of `texts`, a few requests at once.
async fn embed_pieces(
    embedder: &Embedder,
    texts: Vec<(Hash, String)>,
    dims: usize,
    stop: &AtomicBool,
) -> Result<Vec<(Hash, embed::Packed)>, String> {
    let mut requests: Vec<(Vec<Hash>, Vec<String>)> = Vec::new();
    let mut characters = 0;
    for (hash, text) in texts {
        let full = requests.last().is_none_or(|(hashes, _)| {
            hashes.len() >= REQUEST_TEXTS || characters + text.len() > REQUEST_CHARS
        });
        if full {
            requests.push((Vec::new(), Vec::new()));
            characters = 0;
        }
        characters += text.len();
        let (hashes, inputs) = requests.last_mut().expect("just pushed");
        hashes.push(hash);
        inputs.push(text);
    }
    let mut added = Vec::new();
    let mut dims = dims;
    for group in requests.chunks(AT_ONCE) {
        let answers = futures_util::future::join_all(
            group
                .iter()
                .map(|(_, inputs)| embedder.documents(inputs, stop)),
        )
        .await;
        for ((hashes, _), answer) in group.iter().zip(answers) {
            let vectors = answer?;
            if dims == 0 {
                dims = vectors
                    .iter()
                    .flatten()
                    .map(|packed| packed.values.len())
                    .next()
                    .unwrap_or(0);
            }
            for (hash, vector) in hashes.iter().zip(vectors) {
                // A piece the model said nothing about still gets a vector, one that is like
                // nothing, so the file is not read again on every pass.
                let vector = vector.or_else(|| {
                    (dims > 0).then(|| embed::Packed {
                        scale: 0.0,
                        values: vec![0; dims],
                    })
                });
                if let Some(vector) = vector {
                    added.push((*hash, vector));
                }
            }
        }
    }
    Ok(added)
}

fn publish(root: &Root, manifest: &Manifest, files: usize, limited: bool) {
    *write(&root.manifest) = Arc::new(manifest.clone());
    let pieces = manifest.values().map(|file| file.pieces.len()).sum();
    root.status.send_modify(|status| {
        status.files = files;
        status.read = manifest.len();
        status.pieces = pieces;
        status.limited = limited;
    });
}

/// One pass over a folder.
async fn pass(
    project: &Arc<Project>,
    root: &Arc<Root>,
    embedder: &Arc<Embedder>,
) -> Result<(), String> {
    let blocking = |error: tokio::task::JoinError| error.to_string();
    let held = {
        let path = project.dir.join(store::LOCK);
        tokio::task::spawn_blocking(move || edit_lock::try_lock(&path).ok().flatten())
            .await
            .map_err(blocking)?
    };
    let writer = held.is_some();
    root.status.send_modify(|status| status.read_only = !writer);
    let listing = {
        let (project, root) = (project.clone(), root.clone());
        tokio::task::spawn_blocking(move || {
            if !writer {
                // What the process that holds the lock has written since.
                let loaded = Vectors::load(&project.dir);
                if loaded.len() > read(&project.vectors).len() {
                    *write(&project.vectors) = loaded;
                }
                let loaded = Terms::load(&project.dir);
                if loaded.len() > read(&project.terms).len() {
                    *write(&project.terms) = loaded;
                }
            }
            list(&project, &root, writer)
        })
        .await
        .map_err(blocking)??
    };
    let files = listing.files;
    let mut manifest = listing.kept;
    let mut pieces = manifest
        .values()
        .map(|file| file.pieces.len())
        .sum::<usize>();
    let mut limited = false;
    root.status
        .send_modify(|status| status.walk_limited = listing.walk_limited);
    publish(root, &manifest, files, limited);
    let mut saved = Instant::now();
    // A file that is gone leaves the manifest too, which only a save tells the disk.
    let mut dirty = listing.forgotten;
    // A request that failed ends the pass, after what the earlier batches did is written.
    let mut failure = None;
    for batch in listing.changed.chunks(FILE_BATCH) {
        if project.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        if pieces >= MAX_PIECES {
            limited = true;
            break;
        }
        let cuts = {
            let (project, root, batch) = (project.clone(), root.clone(), batch.to_vec());
            tokio::task::spawn_blocking(move || {
                search_files::in_order(&batch, search_files::threads(), |path| {
                    cut(&root.path, path, &project.stop)
                })
            })
            .await
            .map_err(blocking)?
        };
        let mut missing = Vec::new();
        let mut bags = Vec::new();
        let mut entries = Vec::new();
        {
            let vectors = read(&project.vectors);
            let terms = read(&project.terms);
            let (mut seen, mut counted) = (HashSet::new(), HashSet::new());
            for (name, entry, texts) in cuts.into_iter().flatten().flatten() {
                for (hash, text, bag) in texts {
                    if !terms.has(&hash) && counted.insert(hash) {
                        bags.push((hash, bag));
                    }
                    if !vectors.has(&hash) && seen.insert(hash) {
                        missing.push((hash, text));
                    }
                }
                entries.push((name, entry));
            }
        }
        if writer && (!missing.is_empty() || !bags.is_empty()) {
            let added = if missing.is_empty() {
                Vec::new()
            } else {
                let dims = read(&project.vectors).dims();
                match embed_pieces(embedder, missing, dims, &project.stop).await {
                    Ok(added) => added,
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            };
            let project = project.clone();
            let written = tokio::task::spawn_blocking(move || {
                let dir = project.dir.clone();
                write(&project.vectors).append(&dir, &added)?;
                write(&project.terms).append(&dir, &bags)
            })
            .await
            .map_err(blocking)?;
            if let Err(error) = written {
                failure = Some(error);
                break;
            }
        }
        for (name, entry) in entries {
            pieces += entry.pieces.len();
            manifest.insert(name, Arc::new(entry));
        }
        dirty = true;
        publish(root, &manifest, files, limited);
        if writer && root.persist && saved.elapsed() >= SAVE_EVERY {
            save(project, root, &manifest).await?;
            saved = Instant::now();
            dirty = false;
        }
    }
    publish(root, &manifest, files, limited);
    if project.stop.load(Ordering::SeqCst) || !writer {
        return Ok(());
    }
    if root.persist && dirty {
        save(project, root, &manifest).await?;
    }
    // Vectors no manifest names any more are dropped once they outnumber the rest, but only after a
    // pass that read every file: a pass that stopped early does not know what is still in use.
    let complete = failure.is_none() && !limited;
    let (project, root) = (project.clone(), root.clone());
    tokio::task::spawn_blocking(move || {
        if complete {
            let live = store::live_hashes(&project.dir, &root.path, &manifest);
            let mut vectors = write(&project.vectors);
            let orphans = vectors.len().saturating_sub(live.len());
            if orphans > 1000 && orphans > live.len() {
                vectors.keep_only(&project.dir, &live)?;
            }
            drop(vectors);
            let mut terms = write(&project.terms);
            let orphans = terms.len().saturating_sub(live.len());
            if orphans > 1000 && orphans > live.len() {
                terms.keep_only(&project.dir, &live)?;
            }
        }
        store::save_meta(
            &project.dir,
            &project.source,
            &project.model,
            &project.name,
            &root.path,
        )
    })
    .await
    .map_err(blocking)??;
    drop(held);
    failure.map_or(Ok(()), Err)
}

async fn save(project: &Arc<Project>, root: &Arc<Root>, manifest: &Manifest) -> Result<(), String> {
    let (project, root, manifest) = (project.clone(), root.clone(), manifest.clone());
    tokio::task::spawn_blocking(move || store::save_manifest(&project.dir, &root.path, &manifest))
        .await
        .map_err(|error| error.to_string())?
}

/// One piece a search found.
struct Hit {
    file: String,
    start: usize,
    end: usize,
    inside: String,
    names: Vec<String>,
}

/// What a ranking found, and what it could not look at.
struct Ranked {
    hits: Vec<Hit>,
    /// Pieces in the scope, and how many of them have no vector.
    pieces: usize,
    unembedded: usize,
}

fn question_words(question: &str) -> Vec<String> {
    project_symbols::words(question)
        .into_iter()
        .filter(|word| !STOP_WORDS.contains(&word.as_str()))
        .collect()
}

/// Where a search looks: the path below the folder, with `/`, and the files a glob keeps.
struct Scope<'a> {
    below: &'a str,
    whole_file: bool,
    glob: Option<&'a GlobMatcher>,
}

impl Scope<'_> {
    fn holds(&self, name: &str) -> bool {
        if self.whole_file {
            return name == self.below;
        }
        let rest = if self.below.is_empty() {
            name
        } else {
            match name
                .strip_prefix(self.below)
                .and_then(|rest| rest.strip_prefix('/'))
            {
                Some(rest) => rest,
                None => return false,
            }
        };
        self.glob.is_none_or(|glob| glob.is_match(rest))
    }
}

/// Which of the question's words a text holds, one bit a word.
fn named(text: &str, words: &[String]) -> u32 {
    let mut bits = 0;
    for word in project_symbols::words(text) {
        if let Some(at) = words.iter().position(|asked| *asked == word) {
            bits |= 1 << at;
        }
    }
    bits
}

/// One piece's kept words as [`Terms::get`] gives them: hashes, counts, and its words in all.
type Words<'a> = Option<(&'a [u32], &'a [u8], u16)>;

/// BM25 of each piece that has its words kept: (score, the piece's place in `bags`), best first.
fn by_words(bags: &[Words], words: &[String]) -> Vec<(f32, usize)> {
    let mut asked: Vec<u32> = Vec::new();
    for word in words {
        let hash = store::term(word);
        if !asked.contains(&hash) {
            asked.push(hash);
        }
    }
    let held = bags.iter().flatten().count() as f32;
    if asked.is_empty() || held == 0.0 {
        return Vec::new();
    }
    let average = (bags
        .iter()
        .flatten()
        .map(|(_, _, total)| f32::from(*total))
        .sum::<f32>()
        / held)
        .max(1.0);
    let weights = asked
        .iter()
        .map(|hash| {
            let with = bags
                .iter()
                .flatten()
                .filter(|(hashes, _, _)| hashes.binary_search(hash).is_ok())
                .count() as f32;
            ((held - with + 0.5) / (with + 0.5) + 1.0).ln()
        })
        .collect::<Vec<_>>();
    let mut scored = Vec::new();
    for (index, bag) in bags.iter().enumerate() {
        let Some((hashes, counts, total)) = bag else {
            continue;
        };
        let length = 1.0 - BM25_B + BM25_B * f32::from(*total) / average;
        let score = asked
            .iter()
            .zip(&weights)
            .filter_map(|(hash, weight)| {
                let count = f32::from(counts[hashes.binary_search(hash).ok()?]);
                Some(weight * count * (BM25_K1 + 1.0) / (count + BM25_K1 * length))
            })
            .sum::<f32>();
        if score > 0.0 {
            scored.push((score, index));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored
}

/// The pieces of a folder most like a question, the ones whose text and names hold its words mixed
/// in.
fn rank(
    manifest: &Manifest,
    vectors: &Vectors,
    terms: &Terms,
    scope: &Scope,
    question: &[f32],
    words: &[String],
    limit: usize,
) -> Result<Ranked, String> {
    if vectors.len() > 0 && vectors.dims() != question.len() {
        return Err(format!(
            "The embedding model answered a vector of {} numbers where the index holds {}; delete the code indexes in Settings so they are made again.",
            question.len(),
            vectors.dims()
        ));
    }
    let words = &words[..words.len().min(32)];
    // Each piece in the scope, with the words of the question its path and names hold.
    let mut candidates: Vec<(&str, &PieceRef, u32)> = Vec::new();
    for (name, file) in manifest {
        if !scope.holds(name) {
            continue;
        }
        let in_path = named(name, words);
        for piece in &file.pieces {
            let mut bits = in_path;
            if !words.is_empty() {
                bits |= named(&piece.inside, words);
                for defined in &piece.names {
                    bits |= named(defined, words);
                }
            }
            candidates.push((name.as_str(), piece, bits));
        }
    }
    let mut by_meaning = Vec::new();
    let mut unembedded = 0;
    for (index, (_, piece, _)) in candidates.iter().enumerate() {
        match vectors.get(&piece.hash) {
            Some((scale, values)) => {
                by_meaning.push((embed::likeness(question, scale, values), index));
            }
            None => unembedded += 1,
        }
    }
    by_meaning.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    // A word that names few pieces says more than one that names many.
    let total = candidates.len().max(1) as f32;
    let weights = (0..words.len())
        .map(|at| {
            let holders = candidates
                .iter()
                .filter(|(_, _, bits)| bits & (1 << at) != 0)
                .count();
            if holders == 0 {
                0.0
            } else {
                (1.0 + total / holders as f32).ln()
            }
        })
        .collect::<Vec<_>>();
    let mut by_name = candidates
        .iter()
        .enumerate()
        .filter(|(_, (_, _, bits))| *bits != 0)
        .map(|(index, (_, _, bits))| {
            let score = weights
                .iter()
                .enumerate()
                .filter(|(at, _)| bits & (1 << at) != 0)
                .map(|(_, weight)| weight)
                .sum::<f32>();
            (score, index)
        })
        .collect::<Vec<_>>();
    by_name.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let bags = candidates
        .iter()
        .map(|(_, piece, _)| terms.get(&piece.hash))
        .collect::<Vec<_>>();
    let by_words = by_words(&bags, words);
    let mut fused: HashMap<usize, f32> = HashMap::new();
    for (place, (_, index)) in by_meaning.iter().enumerate() {
        *fused.entry(*index).or_default() += 1.0 / (FUSION + place as f32 + 1.0);
    }
    for (place, (_, index)) in by_name.iter().enumerate() {
        *fused.entry(*index).or_default() += NAME_WEIGHT / (FUSION + place as f32 + 1.0);
    }
    for (place, (_, index)) in by_words.iter().enumerate() {
        *fused.entry(*index).or_default() += WORDS_WEIGHT / (FUSION + place as f32 + 1.0);
    }
    let mut order = fused.into_iter().collect::<Vec<_>>();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut hits: Vec<Hit> = Vec::new();
    for (index, _) in order {
        if hits.len() >= limit {
            break;
        }
        let (name, piece, _) = &candidates[index];
        let (start, end) = (piece.start as usize, piece.end as usize);
        // Two pieces of one long definition share lines; the better one stands for both.
        if hits
            .iter()
            .any(|hit| hit.file == *name && hit.start <= end && start <= hit.end)
        {
            continue;
        }
        hits.push(Hit {
            file: (*name).to_owned(),
            start,
            end,
            inside: piece.inside.clone(),
            names: piece.names.clone(),
        });
    }
    Ok(Ranked {
        hits,
        pieces: candidates.len(),
        unembedded,
    })
}

/// The lines of a hit as `read_file` shows lines. `None` when the file can no longer be read.
fn source_lines(path: &Path, start: usize, end: usize) -> Option<Vec<String>> {
    let bytes = files::read_limited(path, MAX_FILE_BYTES).ok()?;
    let (text, _) = search_files::decode_text(bytes)?;
    Some(
        text.lines()
            .enumerate()
            .skip(start.saturating_sub(1))
            .take(end.saturating_sub(start) + 1)
            .map(|(index, line)| {
                let line = match line.char_indices().nth(MAX_SOURCE_LINE) {
                    Some((at, _)) => format!("{}…", &line[..at]),
                    None => line.to_owned(),
                };
                format!("{}: {line}", index + 1)
            })
            .collect(),
    )
}

fn count_arg(args: &Value, key: &str, default: usize, max: usize) -> Result<usize, String> {
    match args.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .filter(|count| (1..=max as u64).contains(count))
            .map(|count| count as usize)
            .ok_or_else(|| format!("{key} must be between 1 and {max}")),
    }
}

/// `search_code`.
pub(super) async fn run(
    context: &ToolContext,
    search: &Search,
    roots: &[PathBuf],
    args: &Value,
) -> Result<Value, String> {
    let question = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|question| !question.is_empty())
        .ok_or("query must say what the code does, in words")?;
    if question.chars().count() > MAX_QUESTION {
        return Err(format!("query may hold at most {MAX_QUESTION} characters"));
    }
    let limit = count_arg(args, "limit", DEFAULT_RESULTS, MAX_RESULTS)?;
    let glob = files::glob_matcher(args.get("glob"))?;
    let input = match args.get("path") {
        None => ".",
        Some(value) => value.as_str().ok_or("path must be a string")?,
    };
    let base = paths::resolve(roots, input, false)
        .map_err(|error| paths::missing_hint(roots, input).unwrap_or(error))?;
    paths::record_touched(context, roots, &base);
    let deny = ReadDeny::load(context.data_dir.as_deref());
    if deny.denies(roots, &base) {
        return Err(ReadDeny::refusal(input));
    }
    let (position, root) = roots
        .iter()
        .enumerate()
        .filter(|(_, root)| base.starts_with(root))
        .max_by_key(|(_, root)| root.as_os_str().len())
        .ok_or("path is outside the project's folders")?;
    let identity = match (&search.source, position) {
        (Some(source), 0) => source.clone(),
        _ => root.clone(),
    };
    let (project, state) = search.opened(root, &identity).await?;
    start(&project, &state, &search.embedder, Duration::ZERO);
    let up_to_date = async {
        let mut status = state.status.subscribe();
        let ran = status
            .borrow()
            .started
            .map_or(Duration::ZERO, |started| started.elapsed());
        let wait = search
            .index
            .wait
            .saturating_sub(ran)
            .max(SHORT_WAIT.min(search.index.wait));
        let _ = tokio::time::timeout(wait, async {
            while status.borrow_and_update().running {
                if status.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
        Ok::<(), String>(())
    };
    // A question the provider refuses is the answer at once: the pass is not waited for then.
    let (asked, ()) = tokio::select! {
        _ = crate::native::provider::cancelled(&context.cancelled) => return Err("Tool cancelled".into()),
        both = async { tokio::try_join!(search.embedder.question(question, &context.cancelled), up_to_date) } => both?,
    };
    let status = state.status.borrow().clone();
    let below = relative(root, &base);
    let whole_file = base.is_file();
    let words = question_words(question);
    let ranked = {
        let (project, state) = (project.clone(), state.clone());
        tokio::task::spawn_blocking(move || {
            let manifest = read(&state.manifest).clone();
            let vectors = read(&project.vectors);
            let terms = read(&project.terms);
            let scope = Scope {
                below: &below,
                whole_file,
                glob: glob.as_ref(),
            };
            rank(&manifest, &vectors, &terms, &scope, &asked, &words, limit)
        })
        .await
        .map_err(|error| error.to_string())??
    };
    context.check_cancelled()?;
    let mut text = String::new();
    let mut shown = 0;
    let mut unshown = 0;
    let hits = ranked
        .hits
        .iter()
        .map(|hit| {
            let path = hit
                .file
                .split('/')
                .fold(root.clone(), |path, part| path.join(part));
            (hit, path)
        })
        // A file put on the user's list after the last pass of the index.
        .filter(|(_, path)| !deny.denies(roots, path));
    for (place, (hit, path)) in hits.enumerate() {
        let mut about = Vec::new();
        if !hit.inside.is_empty() {
            about.push(format!("in {}", hit.inside));
        }
        if !hit.names.is_empty() {
            about.push(format!("defines {}", hit.names.join(", ")));
        }
        text.push_str(&format!(
            "{}. {} lines {}-{}{}\n",
            place + 1,
            path.display(),
            hit.start,
            hit.end,
            if about.is_empty() {
                String::new()
            } else {
                format!(" ({})", about.join("; "))
            }
        ));
        let lines = hit.end + 1 - hit.start;
        if shown + lines <= SOURCE_LINES {
            if let Some(source) = source_lines(&path, hit.start, hit.end) {
                shown += source.len();
                text.push_str(&source.join("\n"));
                text.push_str("\n\n");
                continue;
            }
        }
        unshown += 1;
    }
    let mut notes = Vec::new();
    if ranked.hits.is_empty() {
        notes.push(if ranked.pieces == 0 && !status.running {
            "No source file under this path and glob is one search_code reads; search_files searches any text.".to_owned()
        } else {
            "Nothing in the index matches under this path yet.".to_owned()
        });
    }
    if unshown > 0 {
        notes.push(format!(
            "The source of {unshown} of these is not shown: one result shows at most {SOURCE_LINES} lines of source. Read one with read_file (offset its first line, limit its line count)."
        ));
    }
    if status.running {
        notes.push(format!(
            "The index of this folder is still being built: {} of {} source files are in it, so a match may be missing. It goes on in the background; search again later, and use find_definitions or search_files meanwhile.",
            status.read, status.files
        ));
    } else if let Some(error) = &status.error {
        notes.push(format!(
            "The index could not be brought up to date, so a match may be missing or old: {error}"
        ));
    }
    if status.read_only {
        notes.push(
            "Another chat or AI Bridge process is adding to this project's index; this search read what it has written so far."
                .to_owned(),
        );
    }
    if ranked.unembedded > 0 && !status.running {
        notes.push(format!(
            "{} of {} pieces here have no vector yet and were matched by their words and names alone.",
            ranked.unembedded, ranked.pieces
        ));
    }
    if status.limited {
        notes.push(format!(
            "The index stopped at {MAX_PIECES} pieces; the files after that are not in it."
        ));
    }
    if status.walk_limited {
        notes.push(
            "The file walk stopped at its entry limit, so later files are not in the index."
                .to_owned(),
        );
    }
    if !ranked.hits.is_empty() {
        notes.push(
            "These are the pieces most like the question, not proof that they answer it; a piece's lines are as they were when the index last read the file."
                .to_owned(),
        );
    }
    let content = format!("{}{}", text, notes.join("\n"));
    let mut result = result_text(context, content.trim_end())?;
    result["resultCount"] = json!(ranked.hits.len());
    result["indexedFiles"] = json!(status.read);
    result["sourceFiles"] = json!(status.files);
    result["indexing"] = json!(status.running);
    Ok(result)
}

#[cfg(test)]
mod tests;
