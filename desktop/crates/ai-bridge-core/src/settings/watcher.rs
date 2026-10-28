//! Watches the settings files for changes made outside the app and tells the UI.
//!
//! Ports `backend/src/core/features/settings-watcher.ts` and `settings-watcher.test.ts`:
//!
//! * `~/.ai-bridge/settings.js`, `<claude dir>/settings.json` and `settings.local.json` are watched
//!   from startup; a project's `.ai-bridge/settings.json` and `.claude/settings*.json` from the first
//!   request that names the project (reference counted).
//! * The parent directory is watched, not the file, and events are filtered by name.
//! * Changes are debounced (300 ms); a change that arrives while a snapshot is being published
//!   only marks the watch dirty, so a burst costs one more read, not one per event.
//! * What is published is the push the Node backend broadcast: `SETTINGS_CHANGED` /
//!   `CLAUDE_SETTINGS_CHANGED` with `{ settings, overrides }` (plus `workingDir` for a project's
//!   app settings, so global updates stay unscoped for each client to refetch).

use super::app::AppSettings;
use super::claude::read_merged_claude_settings;
use crate::paths::{Paths, DATA_DIR_NAME};
use crate::protocol::MessageType;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

const DEBOUNCE: Duration = Duration::from_millis(300);

/// Delivers one push to every window; resolves when it has been handed over.
pub type Publisher = Arc<
    dyn Fn(MessageType, Map<String, Value>) -> Pin<Box<dyn Future<Output = ()> + Send>>
        + Send
        + Sync,
>;

#[derive(Clone)]
enum Action {
    Settings { project: Option<String> },
    ClaudeSettings { project: Option<String> },
}

struct Entry {
    watcher: Mutex<Option<RecommendedWatcher>>,
    debounce: Mutex<Option<JoinHandle<()>>>,
    running: AtomicBool,
    pending: AtomicBool,
    /// Set when the watch is removed: anything still in flight for it must not publish.
    closed: AtomicBool,
}

impl Entry {
    fn is_current(&self) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(timer) = self
            .debounce
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            timer.abort();
        }
        // Dropping the notify watcher stops the OS watch.
        self.watcher
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
    }
}

#[derive(Default)]
struct State {
    /// `<dir>::<file>` -> watch
    watchers: HashMap<String, Arc<Entry>>,
    project_refs: HashMap<String, usize>,
}

struct Inner {
    runtime: Handle,
    paths: Paths,
    settings: Arc<AppSettings>,
    publish: Publisher,
    state: Mutex<State>,
}

#[derive(Clone)]
pub struct SettingsWatcher {
    inner: Arc<Inner>,
}

fn names_match(a: &str, b: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

impl SettingsWatcher {
    pub fn new(runtime: Handle, settings: Arc<AppSettings>, publish: Publisher) -> Self {
        Self {
            inner: Arc::new(Inner {
                runtime,
                paths: settings.paths().clone(),
                settings,
                publish,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Start watching the global settings files. Call once on startup.
    pub async fn start_global_watchers(&self) {
        let claude_dir = self.inner.settings.claude_config_dir(None).await;
        let app_dir = self.inner.paths.data_dir();
        self.watch_dir(
            &claude_dir,
            "settings.json",
            Action::ClaudeSettings { project: None },
        );
        self.watch_dir(
            &claude_dir,
            "settings.local.json",
            Action::ClaudeSettings { project: None },
        );
        self.watch_dir(&app_dir, "settings.js", Action::Settings { project: None });
    }

    /// Start watching a project's settings files; reference counted across windows.
    pub fn register_project(&self, project_path: &str) {
        {
            let mut state = self.inner.lock();
            let refs = state
                .project_refs
                .entry(project_path.to_owned())
                .or_insert(0);
            *refs += 1;
            if *refs > 1 {
                return; // already watching
            }
        }
        let project = Path::new(project_path);
        let claude_dir = project.join(".claude");
        let app_dir = project.join(DATA_DIR_NAME);
        let action = || Some(project_path.to_owned());
        self.watch_dir(
            &claude_dir,
            "settings.json",
            Action::ClaudeSettings { project: action() },
        );
        self.watch_dir(
            &claude_dir,
            "settings.local.json",
            Action::ClaudeSettings { project: action() },
        );
        self.watch_dir(
            &app_dir,
            "settings.json",
            Action::Settings { project: action() },
        );
    }

    /// Stop watching a project once its last reference is gone.
    pub fn unregister_project(&self, project_path: &str) {
        let last = {
            let mut state = self.inner.lock();
            let refs = state.project_refs.get(project_path).copied().unwrap_or(0);
            if refs <= 1 {
                state.project_refs.remove(project_path);
                true
            } else {
                state.project_refs.insert(project_path.to_owned(), refs - 1);
                false
            }
        };
        if last {
            let project = Path::new(project_path);
            self.unwatch_dir(&project.join(".claude"));
            self.unwatch_dir(&project.join(DATA_DIR_NAME));
        }
    }

    /// Stop everything. Call on shutdown.
    pub fn stop_all(&self) {
        let entries: Vec<Arc<Entry>> = {
            let mut state = self.inner.lock();
            state.project_refs.clear();
            state.watchers.drain().map(|(_, entry)| entry).collect()
        };
        for entry in entries {
            entry.close();
        }
        tracing::debug!("all settings file watchers stopped");
    }

    /// How many directory watches are active (tests, diagnostics).
    pub fn watch_count(&self) -> usize {
        self.inner.lock().watchers.len()
    }

    fn watch_key(dir: &Path, file: &str) -> String {
        format!("{}::{file}", dir.display())
    }

    fn watch_dir(&self, dir: &Path, target_file: &str, action: Action) {
        let key = Self::watch_key(dir, target_file);
        if self.inner.lock().watchers.contains_key(&key) {
            return;
        }
        if !dir.exists() {
            tracing::debug!(dir = %dir.display(), "directory does not exist, skipping watch");
            return;
        }
        let entry = Arc::new(Entry {
            watcher: Mutex::new(None),
            debounce: Mutex::new(None),
            running: AtomicBool::new(false),
            pending: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        });

        let weak_inner: Weak<Inner> = Arc::downgrade(&self.inner);
        let weak_entry = Arc::downgrade(&entry);
        let target = target_file.to_owned();
        let handler = move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            if event.kind.is_access() {
                return;
            }
            let ours = event.paths.iter().any(|path| {
                path.file_name()
                    .is_some_and(|name| names_match(&name.to_string_lossy(), &target))
            });
            if !ours {
                return;
            }
            if let (Some(inner), Some(entry)) = (weak_inner.upgrade(), weak_entry.upgrade()) {
                inner.on_event(&entry, action.clone());
            }
        };
        match notify::recommended_watcher(handler).and_then(|mut watcher| {
            watcher.watch(dir, RecursiveMode::NonRecursive)?;
            Ok(watcher)
        }) {
            Ok(watcher) => {
                *entry.watcher.lock().unwrap_or_else(|p| p.into_inner()) = Some(watcher);
                self.inner.lock().watchers.insert(key, entry);
                tracing::debug!(file = %dir.join(target_file).display(), "watching settings file");
            }
            Err(error) => {
                tracing::error!(dir = %dir.display(), %error, "failed to watch a settings directory");
            }
        }
    }

    fn unwatch_dir(&self, dir: &Path) {
        let prefix = format!("{}::", dir.display());
        let removed: Vec<Arc<Entry>> = {
            let mut state = self.inner.lock();
            let keys: Vec<String> = state
                .watchers
                .keys()
                .filter(|key| key.starts_with(&prefix))
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|key| state.watchers.remove(&key))
                .collect()
        };
        for entry in removed {
            entry.close();
        }
    }

    /// Test seam: behave as if the OS reported a change for `dir/file`.
    #[cfg(test)]
    async fn trigger(&self, dir: &Path, file: &str, action: Action) {
        let entry = self
            .inner
            .lock()
            .watchers
            .get(&Self::watch_key(dir, file))
            .cloned();
        if let Some(entry) = entry {
            self.inner.on_event(&entry, action);
        }
        // Let the spawned debounce task start, so its timer is registered before time moves.
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
    }
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn on_event(self: &Arc<Self>, entry: &Arc<Entry>, action: Action) {
        if !entry.is_current() {
            return;
        }
        // A change during a slow publish needs only one fresh read afterwards.
        if entry.running.load(Ordering::SeqCst) {
            entry.pending.store(true, Ordering::SeqCst);
            return;
        }
        let mut timer = entry.debounce.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(previous) = timer.take() {
            previous.abort();
        }
        let inner = Arc::clone(self);
        let entry = Arc::clone(entry);
        *timer = Some(self.runtime.spawn(async move {
            tokio::time::sleep(DEBOUNCE).await;
            inner.run_change(entry, action).await;
        }));
    }

    async fn run_change(&self, entry: Arc<Entry>, action: Action) {
        if !entry.is_current() {
            return;
        }
        entry.running.store(true, Ordering::SeqCst);
        loop {
            entry.pending.store(false, Ordering::SeqCst);
            self.publish_snapshot(&entry, &action).await;
            if !(entry.pending.load(Ordering::SeqCst) && entry.is_current()) {
                break;
            }
        }
        entry.running.store(false, Ordering::SeqCst);
    }

    async fn publish_snapshot(&self, entry: &Entry, action: &Action) {
        match action {
            Action::Settings { project } => {
                let merged = self.settings.read_merged(project.as_deref()).await;
                if !entry.is_current() {
                    return;
                }
                let mut payload = Map::new();
                payload.insert("settings".into(), Value::Object(merged.settings));
                payload.insert(
                    "overrides".into(),
                    merged.overrides.into_iter().map(Value::String).collect(),
                );
                if let Some(project) = project {
                    payload.insert("workingDir".into(), Value::String(project.clone()));
                }
                tracing::debug!("broadcasting SETTINGS_CHANGED");
                (self.publish)(MessageType::SETTINGS_CHANGED, payload).await;
            }
            Action::ClaudeSettings { project } => {
                let dir: PathBuf = self.settings.claude_config_dir(project.as_deref()).await;
                let (settings, overrides) =
                    read_merged_claude_settings(&dir, project.as_deref()).await;
                if !entry.is_current() {
                    return;
                }
                let mut payload = Map::new();
                payload.insert("settings".into(), Value::Object(settings));
                payload.insert(
                    "overrides".into(),
                    overrides.into_iter().map(Value::String).collect(),
                );
                tracing::debug!("broadcasting CLAUDE_SETTINGS_CHANGED");
                (self.publish)(MessageType::CLAUDE_SETTINGS_CHANGED, payload).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::Notify;

    type Published = Arc<Mutex<Vec<(MessageType, Map<String, Value>)>>>;

    struct Rig {
        _dir: tempfile::TempDir,
        watcher: SettingsWatcher,
        published: Published,
        gate: Arc<Notify>,
        gated: Arc<AtomicBool>,
        reads: Arc<AtomicUsize>,
        home: PathBuf,
        project: String,
    }

    fn rig() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let project = dir.path().join("project-a");
        std::fs::create_dir_all(home.join(".ai-bridge")).unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::write(
            home.join(".ai-bridge/settings.js"),
            "export default { reasoningEffort: \"low\" };\n",
        )
        .unwrap();
        std::fs::write(
            project.join(".ai-bridge/settings.json"),
            r#"{"reasoningEffort":"high"}"#,
        )
        .unwrap();

        let settings = Arc::new(AppSettings::new(Paths::new(&home)));
        let published: Published = Arc::default();
        let gate = Arc::new(Notify::new());
        let gated = Arc::new(AtomicBool::new(false));
        let reads = Arc::new(AtomicUsize::new(0));
        let publish: Publisher = {
            let published = published.clone();
            let gate = gate.clone();
            let gated = gated.clone();
            let reads = reads.clone();
            Arc::new(move |kind, payload| {
                let published = published.clone();
                let gate = gate.clone();
                let gated = gated.clone();
                let reads = reads.clone();
                Box::pin(async move {
                    reads.fetch_add(1, Ordering::SeqCst);
                    published.lock().unwrap().push((kind, payload));
                    if gated.swap(false, Ordering::SeqCst) {
                        gate.notified().await; // "delivery" takes a while
                    }
                })
            })
        };
        Rig {
            watcher: SettingsWatcher::new(Handle::current(), settings, publish),
            _dir: dir,
            published,
            gate,
            gated,
            reads,
            home,
            project: project.display().to_string(),
        }
    }

    /// Let spawned work run to completion. File reads go through the blocking pool, which the
    /// paused test clock knows nothing about, so give them real time between cooperative yields.
    async fn settle() {
        for _ in 0..30 {
            tokio::task::yield_now().await;
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    async fn advance(ms: u64) {
        tokio::time::advance(Duration::from_millis(ms)).await;
        settle().await;
    }

    #[tokio::test(start_paused = true)]
    async fn tags_project_snapshots_while_global_updates_stay_unscoped() {
        let r = rig();
        r.watcher.start_global_watchers().await;
        r.watcher.register_project(&r.project);
        let project_dir = Path::new(&r.project).join(".ai-bridge");
        r.watcher
            .trigger(
                &project_dir,
                "settings.json",
                Action::Settings {
                    project: Some(r.project.clone()),
                },
            )
            .await;
        advance(300).await;
        {
            let published = r.published.lock().unwrap();
            let (kind, payload) = published.last().expect("a project snapshot");
            assert_eq!(*kind, MessageType::SETTINGS_CHANGED);
            assert_eq!(payload["workingDir"], json!(r.project));
            assert_eq!(payload["settings"]["reasoningEffort"], "high");
            assert_eq!(payload["overrides"], json!(["reasoningEffort"]));
        }
        r.watcher
            .trigger(
                &r.home.join(".ai-bridge"),
                "settings.js",
                Action::Settings { project: None },
            )
            .await;
        advance(300).await;
        let published = r.published.lock().unwrap();
        let (kind, payload) = published.last().unwrap();
        assert_eq!(*kind, MessageType::SETTINGS_CHANGED);
        assert!(payload.get("workingDir").is_none());
        assert_eq!(payload["settings"]["reasoningEffort"], "low");
        assert_eq!(payload["overrides"], json!([]));
        r.watcher.stop_all();
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_a_shared_project_watch_until_its_last_reference_closes() {
        let r = rig();
        r.watcher.register_project(&r.project);
        r.watcher.register_project(&r.project);
        assert_eq!(r.watcher.watch_count(), 3);
        r.watcher.unregister_project(&r.project);
        assert_eq!(r.watcher.watch_count(), 3);

        let project_dir = Path::new(&r.project).join(".ai-bridge");
        r.watcher
            .trigger(
                &project_dir,
                "settings.json",
                Action::Settings {
                    project: Some(r.project.clone()),
                },
            )
            .await;
        r.watcher.unregister_project(&r.project);
        advance(300).await;
        assert_eq!(r.watcher.watch_count(), 0);
        // The pending notification was cancelled with the watch.
        assert!(r.published.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_delivery_and_coalesces_changes_before_reading_again() {
        let r = rig();
        r.watcher.register_project(&r.project);
        let project_dir = Path::new(&r.project).join(".ai-bridge");
        let action = Action::Settings {
            project: Some(r.project.clone()),
        };
        r.gated.store(true, Ordering::SeqCst);

        r.watcher
            .trigger(&project_dir, "settings.json", action.clone())
            .await;
        advance(300).await;
        for _ in 0..20 {
            r.watcher
                .trigger(&project_dir, "settings.json", action.clone())
                .await;
            advance(300).await;
        }
        // The first delivery is still in flight: one read, one publish so far.
        assert_eq!(r.reads.load(Ordering::SeqCst), 1);

        r.gate.notify_one();
        advance(0).await;
        advance(10).await;
        // The twenty changes that arrived meanwhile cost exactly one more read.
        assert_eq!(r.reads.load(Ordering::SeqCst), 2);
        advance(1000).await;
        assert_eq!(r.reads.load(Ordering::SeqCst), 2);
        r.watcher.stop_all();
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_inside_the_debounce_window_publishes_once() {
        let r = rig();
        r.watcher.start_global_watchers().await;
        let dir = r.home.join(".ai-bridge");
        for _ in 0..5 {
            r.watcher
                .trigger(&dir, "settings.js", Action::Settings { project: None })
                .await;
            advance(100).await;
        }
        advance(300).await;
        assert_eq!(r.published.lock().unwrap().len(), 1);
        r.watcher.stop_all();
    }

    #[tokio::test(start_paused = true)]
    async fn cancels_a_pending_reread_when_a_busy_watch_is_unregistered() {
        let r = rig();
        r.watcher.register_project(&r.project);
        let project_dir = Path::new(&r.project).join(".ai-bridge");
        let action = Action::Settings {
            project: Some(r.project.clone()),
        };
        r.gated.store(true, Ordering::SeqCst);
        r.watcher
            .trigger(&project_dir, "settings.json", action.clone())
            .await;
        advance(300).await;
        r.watcher
            .trigger(&project_dir, "settings.json", action)
            .await;
        r.watcher.unregister_project(&r.project);
        r.gate.notify_one();
        advance(1000).await;
        assert_eq!(r.reads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_replacement_watch_publishes_on_its_own_after_the_old_one_was_removed() {
        let r = rig();
        r.watcher.register_project(&r.project);
        let project_dir = Path::new(&r.project).join(".ai-bridge");
        let action = Action::Settings {
            project: Some(r.project.clone()),
        };
        r.gated.store(true, Ordering::SeqCst);
        r.watcher
            .trigger(&project_dir, "settings.json", action.clone())
            .await;
        advance(300).await;
        r.watcher.unregister_project(&r.project);
        r.watcher.register_project(&r.project);
        r.gate.notify_one();
        r.watcher
            .trigger(&project_dir, "settings.json", action)
            .await;
        advance(300).await;
        // Only the first (gated) delivery happened; the stale entry did not publish again.
        assert_eq!(r.reads.load(Ordering::SeqCst), 2);
        r.watcher.stop_all();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_real_file_change_is_noticed_and_published() {
        let r = rig();
        r.watcher.start_global_watchers().await;
        assert_eq!(r.watcher.watch_count(), 3);
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::write(
            r.home.join(".ai-bridge/settings.js"),
            "export default { reasoningEffort: \"max\" };\n",
        )
        .unwrap();
        let mut seen = false;
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let published = r.published.lock().unwrap();
            if published.iter().any(|(kind, payload)| {
                *kind == MessageType::SETTINGS_CHANGED
                    && payload["settings"]["reasoningEffort"] == "max"
            }) {
                seen = true;
                break;
            }
        }
        r.watcher.stop_all();
        assert!(seen, "the edited settings.js was not published");
    }
}
