//! The app's one task limiter, its persisted limit, and the `TASK_QUEUE_CHANGED` push.
//!
//! Ports `backend/src/core/features/runtime-tasks.ts` and `runtime-tasks.test.ts`.
//!
//! Node made one limiter per backend, and a backend belonged to one project, so the persisted limit
//! was keyed by the hash of that project (`task-limits/<sha256 of AI_BRIDGE_RUNTIME_SCOPE or cwd>.json`).
//! The desktop app is one process for every project, so it keeps one file:
//! `~/.ai-bridge/task-limits/desktop.json`, `{ "limit": 2 }`, the same shape as before.
//!
//! **The plugin's files carry over.** A user of the plugin has one `<sha256 of the project root>.json`
//! per project in the same folder (`AI_BRIDGE_RUNTIME_SCOPE`, which the Kotlin launcher set to the
//! project root, else the backend's cwd). The first time the app starts with no `desktop.json`, it
//! takes the limit from the most recently modified of those files that holds a valid one - the
//! number the user last chose - and saves it as `desktop.json`, so the import happens once. The
//! plugin's files are only ever read: they are the user's data, and a plugin still installed beside
//! the app keeps using them.

use super::keep_awake::KeepAwake;
use super::limiter::{limit_from_json, OnChanged, TaskError, TaskLimiter, DEFAULT_LIMIT};
use crate::settings::atomic_json::{read_text_lossy, update_json_file, JsonUpdate};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::OnceCell;

/// Where the limit is kept, under the data directory.
pub fn settings_file(data_dir: &Path) -> PathBuf {
    data_dir.join("task-limits").join("desktop.json")
}

/// The limit a settings file holds: `readFile(file, 'utf8')` and `JSON.parse`, then the 1 to 16
/// check. A byte order mark, a half-written file or a number out of range simply mean "no saved
/// limit".
async fn limit_in_file(file: &Path) -> Option<u32> {
    let raw = read_text_lossy(file).await.ok()?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    limit_from_json(parsed.get("limit")).ok()
}

/// `<64 hex digits>.json`: the name the plugin gave a project's file (`createHash('sha256')
/// .digest('hex')`). Nothing else in the folder is the plugin's.
fn is_plugin_file_name(name: &str) -> bool {
    name.strip_suffix(".json").is_some_and(|stem| {
        stem.len() == 64 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// The limit of the most recently modified plugin file in `dir` that holds a valid one, and which
/// file that was. Ties go to the larger file name, so the answer does not depend on the order the
/// folder is listed in.
async fn latest_plugin_limit(dir: &Path) -> Option<(u32, PathBuf)> {
    let mut entries = tokio::fs::read_dir(dir).await.ok()?;
    let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        if !is_plugin_file_name(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let Ok(metadata) = entry.metadata().await else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        candidates.push((modified, entry.path()));
    }
    candidates.sort_by(|a, b| b.cmp(a));
    for (_, path) in candidates {
        if let Some(limit) = limit_in_file(&path).await {
            return Some((limit, path));
        }
    }
    None
}

pub struct RuntimeTasks {
    limiter: TaskLimiter,
    keep_awake: Arc<KeepAwake>,
    settings_file: PathBuf,
    ready: OnceCell<()>,
}

impl RuntimeTasks {
    /// Must be called inside a Tokio runtime: it starts reading the persisted limit at once, like
    /// `runtimeTasks()` did. `changed` is told about every change of the queue (the app turns it
    /// into the `TASK_QUEUE_CHANGED` broadcast, see [`Self::broadcasting`]), after
    /// [`Self::keep_awake`] has been.
    pub fn new(settings_file: PathBuf, changed: OnChanged) -> Arc<Self> {
        let keep_awake = Arc::new(KeepAwake::default());
        let changed: OnChanged = {
            let keep_awake = Arc::clone(&keep_awake);
            Arc::new(move |snapshot| {
                keep_awake.tasks_changed(snapshot);
                changed(snapshot);
            })
        };
        let limiter =
            TaskLimiter::new(DEFAULT_LIMIT, changed).expect("the default limit is within 1 to 16");
        let tasks = Arc::new(Self {
            limiter,
            keep_awake,
            settings_file,
            ready: OnceCell::new(),
        });
        let loading = Arc::clone(&tasks);
        tokio::spawn(async move { loading.ready().await });
        tasks
    }

    /// The `changed` callback of the app: every change is pushed to every window as
    /// `TASK_QUEUE_CHANGED { ...snapshot }`.
    pub fn broadcasting(sink: Arc<dyn crate::router::Sink>) -> OnChanged {
        Arc::new(move |snapshot| {
            let Ok(Value::Object(payload)) = serde_json::to_value(snapshot) else {
                return;
            };
            let envelope =
                crate::Envelope::broadcast(crate::MessageType::TASK_QUEUE_CHANGED, payload);
            if let Err(error) = sink.broadcast(envelope) {
                tracing::warn!(%error, "could not broadcast a task queue change");
            }
        })
    }

    pub fn limiter(&self) -> &TaskLimiter {
        &self.limiter
    }

    /// Whether the machine is kept awake: it hears every change of this queue.
    pub fn keep_awake(&self) -> &Arc<KeepAwake> {
        &self.keep_awake
    }

    pub fn settings_file(&self) -> &Path {
        &self.settings_file
    }

    /// Resolves once the persisted limit has been read and applied (best effort: a missing or
    /// unreadable file leaves the default). Every handler waits for this before it answers.
    pub async fn ready(&self) {
        self.ready
            .get_or_init(|| async {
                if let Some(limit) = self.persisted_limit().await {
                    // In range by construction.
                    let _ = self.limiter.set_limit(limit);
                }
            })
            .await;
    }

    async fn persisted_limit(&self) -> Option<u32> {
        match tokio::fs::metadata(&self.settings_file).await {
            Ok(_) => limit_in_file(&self.settings_file).await,
            // No file of the app's own yet: the first run after the plugin. Anything else (the file
            // is there but cannot be read) is "no saved limit", not a reason to go and look
            // elsewhere.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.import_plugin_limit().await
            }
            Err(_) => None,
        }
    }

    /// The limit the plugin last saved, saved again as the app's own. `None` (and nothing written)
    /// when the plugin left no usable file.
    async fn import_plugin_limit(&self) -> Option<u32> {
        let (limit, from) = latest_plugin_limit(self.settings_file.parent()?).await?;
        tracing::info!(limit, from = %from.display(), "took the task limit over from the plugin");
        // Best effort: the limit applies for this run either way, and the next run tries again.
        let saved = update_json_file(&self.settings_file, |mut current| {
            current.insert("limit".into(), json!(limit));
            Ok(Some(current))
        })
        .await;
        if let JsonUpdate::Error(error) = saved {
            tracing::warn!(%error, "could not save the task limit taken over from the plugin");
        }
        Some(limit)
    }

    /// `setTaskConcurrency`: save the limit, then apply it. A file that cannot be written (or that
    /// exists and cannot be read) leaves the limit as it was.
    pub async fn set_concurrency(&self, limit: u32) -> Result<(), TaskError> {
        limit_from_json(Some(&json!(limit)))?;
        self.ready().await;
        let saved = update_json_file(&self.settings_file, |mut current| {
            current.insert("limit".into(), json!(limit));
            Ok(Some(current))
        })
        .await;
        if let JsonUpdate::Error(error) = saved {
            return Err(TaskError(error));
        }
        self.limiter.set_limit(limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::types::RuntimeTaskSnapshot;
    use std::sync::Mutex;

    fn quiet() -> OnChanged {
        Arc::new(|_| {})
    }

    #[tokio::test]
    async fn restores_the_limit_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());

        let first = RuntimeTasks::new(file.clone(), quiet());
        first.ready().await;
        assert_eq!(first.limiter().snapshot().limit, 2);
        first.set_concurrency(4).await.unwrap();
        assert_eq!(first.limiter().snapshot().limit, 4);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved, json!({ "limit": 4 }));

        let restarted = RuntimeTasks::new(file, quiet());
        restarted.ready().await;
        assert_eq!(restarted.limiter().snapshot().limit, 4);
    }

    /// The file name the plugin gave a project: `sha256(project root)` as hex.
    fn plugin_file_name(project_root: &str) -> String {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(project_root.as_bytes());
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{hex}.json")
    }

    /// A plugin file for `project_root` holding `contents`, last modified `age_secs` ago.
    fn plugin_file(dir: &Path, project_root: &str, contents: &str, age_secs: u64) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(plugin_file_name(project_root));
        std::fs::write(&path, contents).unwrap();
        let modified = SystemTime::now() - std::time::Duration::from_secs(age_secs);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        path
    }

    #[test]
    fn only_a_sha256_hex_name_is_a_plugin_file() {
        assert!(is_plugin_file_name(&plugin_file_name("C:\\proj")));
        assert!(!is_plugin_file_name("desktop.json"));
        assert!(!is_plugin_file_name(&"a".repeat(64)));
        assert!(!is_plugin_file_name(&format!("{}.json", "A".repeat(64))));
        assert!(!is_plugin_file_name(&format!("{}.json", "a".repeat(63))));
        assert!(!is_plugin_file_name(&format!(
            "{}.json.bak",
            "a".repeat(64)
        )));
    }

    #[tokio::test]
    async fn the_first_run_takes_the_limit_the_plugin_saved_last() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        let folder = file.parent().unwrap();
        let oldest = plugin_file(folder, "C:\\proj\\a", "{\"limit\":3}", 900);
        let newest = plugin_file(folder, "C:\\proj\\b", "{\"limit\":5}", 10);
        let middle = plugin_file(folder, "C:\\proj\\c", "{\"limit\":7}", 300);

        let tasks = RuntimeTasks::new(file.clone(), quiet());
        tasks.ready().await;

        assert_eq!(tasks.limiter().snapshot().limit, 5);
        // Saved as the app's own, in the shape it always had, so this happens once.
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved, json!({ "limit": 5 }));
        // The plugin's files are left exactly as they were.
        assert_eq!(std::fs::read_to_string(oldest).unwrap(), "{\"limit\":3}");
        assert_eq!(std::fs::read_to_string(newest).unwrap(), "{\"limit\":5}");
        assert_eq!(std::fs::read_to_string(middle).unwrap(), "{\"limit\":7}");
    }

    #[tokio::test]
    async fn the_import_happens_once_and_the_plugin_is_not_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        let folder = file.parent().unwrap();
        let plugin = plugin_file(folder, "C:\\proj\\a", "{\"limit\":6}", 100);

        let first = RuntimeTasks::new(file.clone(), quiet());
        first.ready().await;
        assert_eq!(first.limiter().snapshot().limit, 6);

        // The user changes the limit in the app, and the plugin (still installed) later saves another.
        first.set_concurrency(2).await.unwrap();
        plugin_file(folder, "C:\\proj\\a", "{\"limit\":12}", 0);

        let restarted = RuntimeTasks::new(file, quiet());
        restarted.ready().await;
        assert_eq!(restarted.limiter().snapshot().limit, 2);
        assert!(plugin.exists());
    }

    #[tokio::test]
    async fn an_unusable_plugin_file_is_skipped_for_an_older_good_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        let folder = file.parent().unwrap();
        plugin_file(folder, "C:\\proj\\good", "{\"limit\":4}", 500);
        plugin_file(folder, "C:\\proj\\broken", "{ not json", 50);
        plugin_file(folder, "C:\\proj\\range", "{\"limit\":99}", 20);
        plugin_file(folder, "C:\\proj\\bom", "\u{FEFF}{\"limit\":9}", 10);
        // Not the plugin's: whatever its name says, it is not a project file.
        std::fs::write(folder.join("notes.json"), "{\"limit\":16}").unwrap();

        let tasks = RuntimeTasks::new(file, quiet());
        tasks.ready().await;
        assert_eq!(tasks.limiter().snapshot().limit, 4);
    }

    #[tokio::test]
    async fn no_usable_plugin_file_leaves_the_default_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        plugin_file(file.parent().unwrap(), "C:\\proj\\a", "{\"limit\":0}", 10);

        let tasks = RuntimeTasks::new(file.clone(), quiet());
        tasks.ready().await;
        assert_eq!(tasks.limiter().snapshot().limit, 2);
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn the_apps_own_file_wins_over_the_plugins_even_when_it_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        let folder = file.parent().unwrap();
        plugin_file(folder, "C:\\proj\\a", "{\"limit\":8}", 10);

        std::fs::write(&file, "{ broken").unwrap();
        let tasks = RuntimeTasks::new(file.clone(), quiet());
        tasks.ready().await;
        assert_eq!(tasks.limiter().snapshot().limit, 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");

        std::fs::write(&file, "{\"limit\":3}").unwrap();
        let tasks = RuntimeTasks::new(file, quiet());
        tasks.ready().await;
        assert_eq!(tasks.limiter().snapshot().limit, 3);
    }

    #[tokio::test]
    async fn two_apps_with_their_own_files_stay_independent() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (
            RuntimeTasks::new(dir.path().join("a").join("limit.json"), quiet()),
            RuntimeTasks::new(dir.path().join("b").join("limit.json"), quiet()),
        );
        let (first, second) = tokio::join!(a.set_concurrency(1), b.set_concurrency(4));
        first.unwrap();
        second.unwrap();
        assert_eq!(a.limiter().snapshot().limit, 1);
        assert_eq!(b.limiter().snapshot().limit, 4);
        assert_ne!(a.settings_file(), b.settings_file());
    }

    #[tokio::test]
    async fn an_unusable_saved_limit_leaves_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for saved in [
            "not json",
            "{\"limit\":0}",
            "{\"limit\":17}",
            "{\"limit\":2.5}",
            "{\"limit\":\"3\"}",
            "{}",
            "\u{FEFF}{\"limit\":3}",
        ] {
            std::fs::write(&file, saved).unwrap();
            let tasks = RuntimeTasks::new(file.clone(), quiet());
            tasks.ready().await;
            assert_eq!(tasks.limiter().snapshot().limit, 2, "{saved:?}");
        }
    }

    #[tokio::test]
    async fn a_whole_number_written_as_a_float_is_still_a_limit() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{\"limit\":3.0}").unwrap();
        let tasks = RuntimeTasks::new(file, quiet());
        tasks.ready().await;
        assert_eq!(tasks.limiter().snapshot().limit, 3);
    }

    #[tokio::test]
    async fn rejects_a_limit_outside_1_to_16_before_touching_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        let tasks = RuntimeTasks::new(file.clone(), quiet());
        for limit in [0, 17] {
            let error = tasks.set_concurrency(limit).await.unwrap_err();
            assert_eq!(error.0, "Concurrent tasks must be between 1 and 16.");
        }
        assert!(!file.exists());
        assert_eq!(tasks.limiter().snapshot().limit, 2);
    }

    #[tokio::test]
    async fn keeps_other_keys_of_the_file_and_leaves_the_limit_when_it_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = settings_file(dir.path());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{\"limit\":2,\"note\":\"mine\"}").unwrap();
        let tasks = RuntimeTasks::new(file.clone(), quiet());
        tasks.set_concurrency(5).await.unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved, json!({ "limit": 5, "note": "mine" }));

        // A file that exists but is not JSON is not overwritten, and the limit stays.
        std::fs::write(&file, "{ broken").unwrap();
        let again = RuntimeTasks::new(file.clone(), quiet());
        let error = again.set_concurrency(3).await.unwrap_err();
        assert!(error.0.contains("refusing to overwrite"), "{error}");
        assert_eq!(again.limiter().snapshot().limit, 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    }

    #[tokio::test]
    async fn a_new_limit_is_pushed_as_a_queue_change() {
        let dir = tempfile::tempdir().unwrap();
        let seen: Arc<Mutex<Vec<RuntimeTaskSnapshot>>> = Arc::default();
        let sink = Arc::clone(&seen);
        let tasks = RuntimeTasks::new(
            settings_file(dir.path()),
            Arc::new(move |snapshot| sink.lock().unwrap().push(snapshot.clone())),
        );
        tasks.set_concurrency(6).await.unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.last().unwrap().limit, 6);
        assert!(seen.last().unwrap().changed_task.is_none());
    }

    #[tokio::test]
    async fn broadcasts_the_snapshot_to_every_window() {
        use crate::testing::RecordingSink;
        let dir = tempfile::tempdir().unwrap();
        let sink = Arc::new(RecordingSink::default());
        let tasks = RuntimeTasks::new(
            settings_file(dir.path()),
            RuntimeTasks::broadcasting(sink.clone()),
        );
        tasks.set_concurrency(3).await.unwrap();
        let sent = sink.broadcasts();
        let last = sent.last().unwrap();
        assert_eq!(last.kind, "TASK_QUEUE_CHANGED");
        assert_eq!(last.payload.as_ref().unwrap()["limit"], 3);
        assert_eq!(last.payload.as_ref().unwrap()["tasks"], json!([]));
        assert!(last.request_id.is_none());
    }
}
