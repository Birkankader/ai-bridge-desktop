//! Live background-task output: one watcher and one reader per file, however many windows look.
//!
//! Ports `backend/src/core/features/backgroundTaskOutputWatcher.ts` and its two test files
//! (`backgroundTaskOutputWatcher.test.ts`, `backgroundTaskOutputWatcher.scheduling.test.ts`).
//!
//! A window that watches a file is told its content at once (`BACKGROUND_TASK_OUTPUT_CHANGED`,
//! kind `snapshot`), and then each change after that: an `append` of the new bytes, or a `reset`
//! when the file was truncated or replaced. The scheduling is the Node code's:
//!
//! * a change starts a 200 ms debounce that is **not** pushed back by further changes, so a log
//!   that never stops growing still updates five times a second;
//! * one read at a time per file: a change that arrives during a read is remembered and answered
//!   by one more read, however many came;
//! * a read that fails (the file was renamed mid-open), a watcher that stops, and a file that is
//!   not there yet are retried every 500 ms until the last window lets go;
//! * the newest 200,000 characters are kept for a window that arrives late.
//!
//! Where Node watched the file itself, the folder that holds it is watched and events are matched
//! by name, as [`crate::files::watch`] does: a file that does not exist yet can be watched, and a
//! save by rename keeps the watch. A link to a transcript is followed to where the bytes are.
//!
//! The pieces that touch the machine (reading, watching) sit behind two small traits so the
//! scheduling can be tested with fakes, as the Node tests mocked `fs.watch` and the reader.

use super::output::tail;
use super::reader::{BackgroundOutputReader, OutputUpdate, UpdateKind};
use super::BackgroundRoots;
use crate::files::watch::watched_directory;
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use crate::search::fs::{real_path, resolve};
use crate::sessions::js::js_len;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

/// How much of a log a late window gets, and what an entry keeps, in characters.
const MAX_CHARS: usize = 200_000;

/// When the watcher reacts.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// From the first change of a burst to the read that answers it.
    pub debounce: Duration,
    /// Between attempts to start a watch or a read that failed.
    pub retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(200),
            retry: Duration::from_millis(500),
        }
    }
}

/// What reads a file's news: the real [`BackgroundOutputReader`], or a fake.
pub trait OutputSource: Send {
    /// What the file gained since the last call (`None` when nothing).
    fn read(&mut self) -> io::Result<Option<OutputUpdate>>;
    /// Whether more is waiting right now (`reader.more`).
    fn more(&self) -> bool;
}

struct FileSource {
    reader: BackgroundOutputReader,
    roots: BackgroundRoots,
    path: PathBuf,
}

impl OutputSource for FileSource {
    fn read(&mut self) -> io::Result<Option<OutputUpdate>> {
        self.reader.read(&self.roots, &self.path)
    }

    fn more(&self) -> bool {
        self.reader.more
    }
}

/// Makes the source for a file.
pub trait SourceFactory: Send + Sync {
    fn open(&self, roots: &BackgroundRoots, path: &Path) -> Box<dyn OutputSource>;
}

struct FileSources;

impl SourceFactory for FileSources {
    fn open(&self, roots: &BackgroundRoots, path: &Path) -> Box<dyn OutputSource> {
        Box::new(FileSource {
            reader: BackgroundOutputReader::new(),
            roots: roots.clone(),
            path: path.to_path_buf(),
        })
    }
}

/// What a file watch reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsChange {
    /// The content moved.
    Modified,
    /// The file appeared, vanished or was renamed: the watch is started again.
    Renamed,
    /// The watch itself failed: it is started again.
    Failed,
}

/// Called from the watcher's thread for each change.
pub type ChangeCallback = Arc<dyn Fn(FsChange) + Send + Sync>;

/// Starts watching a file. Dropping the returned value stops the watch.
pub trait FsWatcher: Send + Sync {
    fn start(&self, path: &Path, changed: ChangeCallback) -> io::Result<Box<dyn Send>>;
}

/// Windows and macOS file systems are case-insensitive, and an event may spell the name another way.
const FOLD_CASE: bool = cfg!(any(windows, target_os = "macos"));

fn same_name(candidate: &OsStr, wanted: &OsStr) -> bool {
    if FOLD_CASE {
        candidate.to_string_lossy().to_lowercase() == wanted.to_string_lossy().to_lowercase()
    } else {
        candidate == wanted
    }
}

fn concerns(event: &Event, name: &OsStr) -> bool {
    event.paths.is_empty()
        || event
            .paths
            .iter()
            .any(|path| path.file_name().is_some_and(|n| same_name(n, name)))
}

/// The `notify` crate: the folder of the file, events matched by name.
struct NotifyWatcher;

impl FsWatcher for NotifyWatcher {
    fn start(&self, path: &Path, changed: ChangeCallback) -> io::Result<Box<dyn Send>> {
        // A backgrounded agent's output is a link to its transcript: the bytes (and the events)
        // are where the link leads.
        let target = real_path(path).unwrap_or_else(|_| path.to_path_buf());
        let name = target.file_name().map(OsStr::to_os_string).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "a path with no file name")
        })?;
        let directory = watched_directory(&target);
        let handler = move |result: notify::Result<Event>| match result {
            Err(_) => changed(FsChange::Failed),
            Ok(event) => {
                if matches!(event.kind, EventKind::Access(_)) || !concerns(&event, &name) {
                    return;
                }
                changed(match event.kind {
                    EventKind::Create(_)
                    | EventKind::Remove(_)
                    | EventKind::Modify(notify::event::ModifyKind::Name(_)) => FsChange::Renamed,
                    _ => FsChange::Modified,
                });
            }
        };
        let to_io = |error: notify::Error| io::Error::other(error.to_string());
        let mut watcher = notify::recommended_watcher(handler).map_err(to_io)?;
        watcher
            .watch(&directory, RecursiveMode::NonRecursive)
            .map_err(to_io)?;
        Ok(Box::new(watcher))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// One window's interest in one file.
struct Subscriber {
    connection: String,
    /// The path as that window spelled it; it is echoed back so the window can match the push.
    output_file: String,
    /// Whether the window has had its snapshot.
    initialized: AtomicBool,
}

#[derive(Default)]
struct EntryState {
    subscribers: HashMap<String, Arc<Subscriber>>,
    /// The running file watch and its number (an old watch's late event carries an old number).
    watch: Option<(u64, Box<dyn Send>)>,
    watches_started: u64,
    debounce: Option<AbortHandle>,
    retry: Option<AbortHandle>,
    reading: bool,
    pending_read: bool,
    /// The newest [`MAX_CHARS`] characters of the file, for a window that arrives late.
    text: String,
    truncated: bool,
    end_offset: u64,
}

/// What is shared by every window watching one file.
struct Entry {
    path: PathBuf,
    source: Mutex<Box<dyn OutputSource>>,
    state: Mutex<EntryState>,
    closed: AtomicBool,
}

impl Entry {
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Nobody watches this file any more: cancel what is scheduled and stop the file watch.
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let mut state = lock(&self.state);
        for task in [state.debounce.take(), state.retry.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
        state.watch = None;
    }
}

struct Inner {
    sink: Arc<dyn Sink>,
    runtime: Handle,
    timing: Timing,
    sources: Arc<dyn SourceFactory>,
    fs: Arc<dyn FsWatcher>,
    watchers: Mutex<HashMap<PathBuf, Arc<Entry>>>,
    /// The newest `watch` each window asked for, per file, until it is applied or withdrawn.
    intents: Mutex<HashMap<(String, PathBuf), u64>>,
    next_ticket: AtomicU64,
}

/// A window's request to watch a file, made before the caller finished preparing for it. The
/// request counts only if no `unwatch` (or newer request) for the same window and file came in
/// between: a window that unmounts its viewer while the watch is still being prepared must not be
/// left watching.
#[derive(Debug)]
pub struct WatchIntent {
    connection: String,
    output_file: String,
    path: PathBuf,
    ticket: u64,
}

/// The background-output watchers of the app, keyed by resolved file path.
pub struct BackgroundOutputWatchers {
    inner: Arc<Inner>,
}

impl BackgroundOutputWatchers {
    /// Watchers that push through `sink` and run their timers on the current Tokio runtime.
    pub fn new(sink: Arc<dyn Sink>) -> Self {
        Self::with_parts(
            sink,
            Handle::current(),
            Timing::default(),
            Arc::new(FileSources),
            Arc::new(NotifyWatcher),
        )
    }

    /// Watchers with the machine-facing pieces and the timing replaced (tests).
    pub fn with_parts(
        sink: Arc<dyn Sink>,
        runtime: Handle,
        timing: Timing,
        sources: Arc<dyn SourceFactory>,
        fs: Arc<dyn FsWatcher>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                sink,
                runtime,
                timing,
                sources,
                fs,
                watchers: Mutex::new(HashMap::new()),
                intents: Mutex::new(HashMap::new()),
                next_ticket: AtomicU64::new(1),
            }),
        }
    }

    /// `watchBackgroundTaskOutput`: this window now gets the file's content and its changes.
    /// Watching the same file twice from one window is a no-op.
    pub fn watch(&self, connection: &str, output_file: &str, roots: &BackgroundRoots) {
        let intent = self.intend(connection, output_file);
        self.watch_intended(intent, roots, |_| true);
    }

    /// Record, at once, that `connection` wants `output_file` watched. Hand the result to
    /// [`BackgroundOutputWatchers::watch_intended`] when the roots are known; an
    /// [`BackgroundOutputWatchers::unwatch`] in between withdraws it.
    pub fn intend(&self, connection: &str, output_file: &str) -> WatchIntent {
        let path = resolve(Path::new(output_file));
        let ticket = self.inner.next_ticket.fetch_add(1, Ordering::SeqCst);
        lock(&self.inner.intents).insert((connection.to_owned(), path.clone()), ticket);
        WatchIntent {
            connection: connection.to_owned(),
            output_file: output_file.to_owned(),
            path,
            ticket,
        }
    }

    /// Carry out a request recorded by [`BackgroundOutputWatchers::intend`], unless it was
    /// withdrawn or replaced meanwhile, or `connected` says the window is already gone. (`connected`
    /// runs under the lock the disconnect cleanup takes, so a watch is either made and then
    /// released by that cleanup, or never made.)
    pub fn watch_intended(
        &self,
        intent: WatchIntent,
        roots: &BackgroundRoots,
        connected: impl Fn(&str) -> bool,
    ) {
        self.inner.watch(intent, roots, &connected);
    }

    /// `unwatchBackgroundTaskOutput`
    pub fn unwatch(&self, connection: &str, output_file: &str) {
        let path = resolve(Path::new(output_file));
        self.inner.unwatch(connection, &path);
    }

    /// `unwatchAllForConnection`: the window is gone.
    pub fn unwatch_all_for_connection(&self, connection: &str) {
        let paths: Vec<PathBuf> = {
            let mut paths: Vec<PathBuf> = lock(&self.inner.watchers).keys().cloned().collect();
            paths.extend(
                lock(&self.inner.intents)
                    .keys()
                    .filter(|(window, _)| window == connection)
                    .map(|(_, path)| path.clone()),
            );
            paths
        };
        for path in paths {
            self.inner.unwatch(connection, &path);
        }
    }

    /// How many files are being watched.
    pub fn watched_files(&self) -> usize {
        lock(&self.inner.watchers).len()
    }
}

impl Drop for BackgroundOutputWatchers {
    fn drop(&mut self) {
        let entries: Vec<Arc<Entry>> = lock(&self.inner.watchers)
            .drain()
            .map(|(_, entry)| entry)
            .collect();
        for entry in entries {
            entry.close();
        }
    }
}

impl Inner {
    fn watch(
        self: &Arc<Self>,
        intent: WatchIntent,
        roots: &BackgroundRoots,
        connected: &dyn Fn(&str) -> bool,
    ) {
        let WatchIntent {
            connection,
            output_file,
            path,
            ticket,
        } = intent;
        let entry = {
            let mut watchers = lock(&self.watchers);
            // Under the same lock `unwatch` takes: withdrawn since the request was made?
            let current =
                lock(&self.intents).get(&(connection.clone(), path.clone())) == Some(&ticket);
            if !current {
                return;
            }
            if !connected(&connection) {
                lock(&self.intents).remove(&(connection, path));
                return;
            }
            let entry = Arc::clone(watchers.entry(path.clone()).or_insert_with(|| {
                Arc::new(Entry {
                    source: Mutex::new(self.sources.open(roots, &path)),
                    path: path.clone(),
                    state: Mutex::new(EntryState::default()),
                    closed: AtomicBool::new(false),
                })
            }));
            let mut state = lock(&entry.state);
            if state.subscribers.contains_key(&connection) {
                return;
            }
            state.subscribers.insert(
                connection.clone(),
                Arc::new(Subscriber {
                    connection,
                    output_file,
                    initialized: AtomicBool::new(false),
                }),
            );
            drop(state);
            entry
        };
        let (inner, started) = (Arc::clone(self), Arc::clone(&entry));
        self.runtime
            .spawn(async move { inner.push_output(started).await });
        self.try_start_watching(&entry);
    }

    fn unwatch(&self, connection: &str, path: &Path) {
        let mut watchers = lock(&self.watchers);
        lock(&self.intents).remove(&(connection.to_owned(), path.to_path_buf()));
        let Some(entry) = watchers.get(path) else {
            return;
        };
        let last = {
            let mut state = lock(&entry.state);
            state.subscribers.remove(connection);
            state.subscribers.is_empty()
        };
        if last {
            if let Some(entry) = watchers.remove(path) {
                entry.close();
            }
        }
    }

    /// Read the file and tell the windows (`pushOutput`).
    async fn push_output(self: Arc<Self>, entry: Arc<Entry>) {
        if entry.is_closed() {
            return;
        }
        {
            let mut state = lock(&entry.state);
            if state.reading {
                state.pending_read = true;
                return;
            }
            state.reading = true;
        }
        if self.drain(&entry).await.is_err() {
            // A rename can race open and read. Retry through the same bounded scheduler; the
            // reader publishes an explicit reset when the replacement exists.
            self.schedule_retry(&entry);
        }
    }

    /// Read until a read finds nothing more and no change arrived meanwhile. Leaves the entry not
    /// reading on every way out; the last decision ("no change arrived") and that flag change
    /// happen under one lock, so a change cannot slip in between and be forgotten.
    async fn drain(&self, entry: &Arc<Entry>) -> io::Result<()> {
        loop {
            lock(&entry.state).pending_read = false;
            let update = match self.read(entry).await {
                Ok(update) => update,
                Err(error) => {
                    lock(&entry.state).reading = false;
                    return Err(error);
                }
            };
            if entry.is_closed() {
                lock(&entry.state).reading = false;
                return Ok(());
            }
            for (subscriber, fields) in Self::fold(entry, update.as_ref()) {
                // Unwatched (or watched again) while the read was out: that window is not told.
                let current = lock(&entry.state)
                    .subscribers
                    .get(&subscriber.connection)
                    .is_some_and(|known| Arc::ptr_eq(known, &subscriber));
                if !current || entry.is_closed() {
                    continue;
                }
                let envelope = Envelope::to_connection(
                    MessageType::BACKGROUND_TASK_OUTPUT_CHANGED,
                    fields,
                    None,
                );
                if let Err(error) = self.sink.send_to(&subscriber.connection, envelope) {
                    tracing::debug!(%error, "could not push background task output");
                }
            }
            let more = lock(&entry.source).more();
            let mut state = lock(&entry.state);
            if (state.pending_read || more) && !entry.is_closed() {
                continue;
            }
            state.reading = false;
            return Ok(());
        }
    }

    async fn read(&self, entry: &Arc<Entry>) -> io::Result<Option<OutputUpdate>> {
        let entry = Arc::clone(entry);
        tokio::task::spawn_blocking(move || lock(&entry.source).read())
            .await
            .map_err(io::Error::other)?
    }

    /// Fold an update into the entry's kept text, and work out what each window is sent.
    fn fold(
        entry: &Entry,
        update: Option<&OutputUpdate>,
    ) -> Vec<(Arc<Subscriber>, Map<String, Value>)> {
        let mut state = lock(&entry.state);
        if let Some(update) = update {
            let appended = update.kind == UpdateKind::Append;
            let mut text = std::mem::take(&mut state.text);
            if appended {
                text.push_str(&update.text);
            } else {
                text = update.text.clone();
            }
            state.truncated =
                (appended && state.truncated) || update.truncated || js_len(&text) > MAX_CHARS;
            state.text = tail(&text).to_owned();
            state.end_offset = update.end_offset;
        }
        let mut deliveries = Vec::new();
        for subscriber in state.subscribers.values() {
            let initialized = subscriber.initialized.load(Ordering::SeqCst);
            if update.is_none() && initialized {
                continue;
            }
            let fields = match update {
                Some(update) if initialized => push_fields(
                    &subscriber.output_file,
                    update.kind.as_str(),
                    update.offset,
                    update.end_offset,
                    &update.text,
                    state.truncated,
                ),
                _ => push_fields(
                    &subscriber.output_file,
                    UpdateKind::Snapshot.as_str(),
                    0,
                    state.end_offset,
                    &state.text,
                    state.truncated,
                ),
            };
            subscriber.initialized.store(true, Ordering::SeqCst);
            deliveries.push((Arc::clone(subscriber), fields));
        }
        deliveries
    }

    fn schedule_retry(self: &Arc<Self>, entry: &Arc<Entry>) {
        let mut state = lock(&entry.state);
        if entry.is_closed() || state.retry.is_some() {
            return;
        }
        let (inner, shared) = (Arc::clone(self), Arc::clone(entry));
        let wait = self.timing.retry;
        let task = self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            lock(&shared.state).retry = None;
            if shared.is_closed() {
                return;
            }
            inner.try_start_watching(&shared);
            inner.push_output(shared).await;
        });
        state.retry = Some(task.abort_handle());
    }

    /// The next change is answered 200 ms after the first of a burst; further changes in that
    /// window change nothing, so continuous output still updates at 5 Hz.
    fn schedule_debounce(self: &Arc<Self>, entry: &Arc<Entry>) {
        let mut state = lock(&entry.state);
        if state.debounce.is_some() {
            return;
        }
        let (inner, shared) = (Arc::clone(self), Arc::clone(entry));
        let wait = self.timing.debounce;
        let task = self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            lock(&shared.state).debounce = None;
            inner.push_output(shared).await;
        });
        state.debounce = Some(task.abort_handle());
    }

    fn try_start_watching(self: &Arc<Self>, entry: &Arc<Entry>) {
        let mut state = lock(&entry.state);
        if state.watch.is_some() || entry.is_closed() {
            return;
        }
        state.watches_started += 1;
        let number = state.watches_started;
        let (inner, shared) = (Arc::downgrade(self), Arc::downgrade(entry));
        let callback: ChangeCallback = Arc::new(move |change| {
            let (Some(inner), Some(entry)) = (inner.upgrade(), shared.upgrade()) else {
                return;
            };
            // Off the watcher's thread: handling a change may stop that very watcher.
            let runtime = inner.runtime.clone();
            runtime.spawn(async move { inner.on_change(&entry, number, change) });
        });
        match self.fs.start(&entry.path, callback) {
            Ok(guard) => state.watch = Some((number, guard)),
            Err(error) => {
                tracing::debug!(path = %entry.path.display(), %error, "could not watch the output file yet");
                drop(state);
                self.schedule_retry(entry);
            }
        }
    }

    fn on_change(self: &Arc<Self>, entry: &Arc<Entry>, number: u64, change: FsChange) {
        if entry.is_closed() {
            return;
        }
        {
            let mut state = lock(&entry.state);
            // A late event of a watch that was already replaced must not tear down the new one.
            if state.watch.as_ref().map(|(current, _)| *current) != Some(number) {
                return;
            }
            if change != FsChange::Modified {
                state.watch = None;
            }
        }
        match change {
            FsChange::Failed => self.schedule_retry(entry),
            FsChange::Renamed => {
                self.schedule_retry(entry);
                self.schedule_debounce(entry);
            }
            FsChange::Modified => self.schedule_debounce(entry),
        }
    }
}

/// `{ outputFile, kind, offset, endOffset, text, truncated }`, in the order Node built it.
fn push_fields(
    output_file: &str,
    kind: &str,
    offset: u64,
    end_offset: u64,
    text: &str,
    truncated: bool,
) -> Map<String, Value> {
    match json!({
        "outputFile": output_file,
        "kind": kind,
        "offset": offset,
        "endOffset": end_offset,
        "text": text,
        "truncated": truncated,
    }) {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests;
