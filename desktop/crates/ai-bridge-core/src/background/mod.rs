//! Background tasks: the output files of Bash tasks and the transcripts of agents they started.
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | [`output`] | `features/loadBackgroundTaskOutput.ts` |
//! | [`reader`] | `features/background-output-reader.ts` |
//! | [`watcher`] | `features/backgroundTaskOutputWatcher.ts` |
//! | [`transcript`] | `features/loadWorkflowAgentTranscript.ts` |
//! | [`find`] | `handlers/findBackgroundTaskOutputPath.ts` |
//!
//! Every path here is issued by the app but comes back from a window, so each is checked again
//! against the two places a task's output can legitimately be: under the tmp root (a plain Bash
//! task's log, and the link a backgrounded agent advertises) and under the Claude config
//! directory's `projects` folder (where that link leads). [`BackgroundRoots`] names both.

pub mod find;
pub mod output;
pub mod reader;
pub mod transcript;
pub mod watcher;

use crate::connections::Connections;
use crate::router::Sink;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use watcher::BackgroundOutputWatchers;

/// `getTmpBase()`: where the CLI keeps task output. `CLAUDE_CODE_TMPDIR` when set, else the
/// operating system's temp folder as Node saw it (`TEMP` on Windows, `/tmp` elsewhere).
pub fn tmp_base() -> PathBuf {
    tmp_base_from(|name| std::env::var(name).ok(), cfg!(windows))
}

pub(crate) fn tmp_base_from(env: impl Fn(&str) -> Option<String>, windows: bool) -> PathBuf {
    if let Some(dir) = env("CLAUDE_CODE_TMPDIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    if windows {
        return PathBuf::from(env("TEMP").unwrap_or_else(|| "C:\\Temp".to_owned()));
    }
    PathBuf::from("/tmp")
}

/// The two roots a task's output may lie under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundRoots {
    pub tmp_base: PathBuf,
    pub claude_config_dir: PathBuf,
}

impl BackgroundRoots {
    pub fn new(tmp_base: impl Into<PathBuf>, claude_config_dir: impl Into<PathBuf>) -> Self {
        Self {
            tmp_base: tmp_base.into(),
            claude_config_dir: claude_config_dir.into(),
        }
    }

    /// `<claude config dir>/projects`
    pub fn projects_dir(&self) -> PathBuf {
        self.claude_config_dir.join("projects")
    }
}

/// What [`crate::Services`] holds for background tasks: the output watchers, and the tmp root the
/// app resolves paths against.
pub struct BackgroundTasks {
    pub watchers: BackgroundOutputWatchers,
    tmp_base: Mutex<Option<PathBuf>>,
}

impl BackgroundTasks {
    /// Must be called inside a Tokio runtime. A window that goes away stops watching.
    pub fn new(sink: Arc<dyn Sink>, connections: &Connections) -> Arc<Self> {
        let tasks = Arc::new(Self {
            watchers: BackgroundOutputWatchers::new(sink),
            tmp_base: Mutex::new(None),
        });
        let weak = Arc::downgrade(&tasks);
        connections.on_disconnect(move |connection| {
            if let Some(tasks) = weak.upgrade() {
                tasks.watchers.unwatch_all_for_connection(connection);
            }
        });
        tasks
    }

    /// The tmp root requests resolve against: the one pinned with [`BackgroundTasks::set_tmp_base`],
    /// else the environment's.
    pub fn tmp_base(&self) -> PathBuf {
        let pinned = self
            .tmp_base
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        pinned.unwrap_or_else(tmp_base)
    }

    /// The roots for a request that reads under `claude_config_dir`.
    pub fn roots(&self, claude_config_dir: impl Into<PathBuf>) -> BackgroundRoots {
        BackgroundRoots::new(self.tmp_base(), claude_config_dir)
    }

    /// Resolve against `base` instead of the environment's tmp root (`None` goes back to it).
    pub fn set_tmp_base(&self, base: Option<&Path>) {
        *self.tmp_base.lock().unwrap_or_else(|p| p.into_inner()) = base.map(Path::to_path_buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_tmp_root_follows_the_cli_environment_then_the_platform() {
        assert_eq!(
            tmp_base_from(env(&[("CLAUDE_CODE_TMPDIR", "/scratch")]), false),
            PathBuf::from("/scratch")
        );
        assert_eq!(
            tmp_base_from(env(&[("CLAUDE_CODE_TMPDIR", "/scratch")]), true),
            PathBuf::from("/scratch")
        );
        // An empty value does not count.
        assert_eq!(
            tmp_base_from(env(&[("CLAUDE_CODE_TMPDIR", "")]), false),
            PathBuf::from("/tmp")
        );
        assert_eq!(tmp_base_from(env(&[]), false), PathBuf::from("/tmp"));
        assert_eq!(
            tmp_base_from(env(&[("TEMP", "D:\\Tmp")]), true),
            PathBuf::from("D:\\Tmp")
        );
        assert_eq!(tmp_base_from(env(&[]), true), PathBuf::from("C:\\Temp"));
    }

    #[test]
    fn the_projects_folder_is_under_the_config_directory() {
        let roots = BackgroundRoots::new("/tmp", "/home/me/.claude");
        assert_eq!(
            roots.projects_dir(),
            PathBuf::from("/home/me/.claude/projects")
        );
    }
}
