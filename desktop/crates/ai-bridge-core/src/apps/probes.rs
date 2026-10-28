//! What the app detection asks of the machine, behind a trait so a test can answer instead.
//!
//! The Node resolvers called `execFile`, `fs.access`, `readdir` and `reg query` directly and the
//! tests replaced those modules. Here the same questions are the methods of [`AppProbes`]:
//! [`OsProbes`] answers them from the real machine, a fake answers them from a table.

use super::registry;
use crate::cli::augmented_path::augmented_env;
use crate::cli::command::Command;
use crate::cli::locator;
use crate::cli::{Env, Platform};
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[async_trait]
pub trait AppProbes: Send + Sync {
    /// The process environment (the terminal catalog reads `LOCALAPPDATA`, `PROGRAMFILES`, ...).
    fn env(&self) -> Env;

    /// The user's home directory (`~/Applications` on macOS).
    fn home_dir(&self) -> Option<PathBuf>;

    /// `fs.access(path)`: whether `path` exists.
    fn exists(&self, path: &Path) -> bool;

    /// `readdir(dir)`: the entry names, `None` when the directory cannot be read.
    fn read_dir_names(&self, dir: &Path) -> Option<Vec<String>>;

    /// macOS: the `CFBundleIdentifier` of a `.app` bundle (`defaults read <app>/Contents/Info`).
    async fn bundle_id(&self, app: &Path) -> Option<String>;

    /// Linux: the first match of `binary` on `PATH` (`which`).
    fn which(&self, binary: &str) -> Option<String>;

    /// Windows: the first line of `where <command>`.
    async fn where_first(&self, command: &str) -> Option<String>;

    /// Windows: the uninstall values of the registry key `full_key` (`HKCU\...`), `None` when the
    /// key does not exist.
    fn registry_values(&self, full_key: &str) -> Option<HashMap<String, String>>;

    /// Windows: the full paths of the subkeys of `full_key`.
    fn registry_subkeys(&self, full_key: &str) -> Vec<String>;
}

/// The real machine.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsProbes;

#[async_trait]
impl AppProbes for OsProbes {
    fn env(&self) -> Env {
        Env::from_process()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        dirs::home_dir()
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn read_dir_names(&self, dir: &Path) -> Option<Vec<String>> {
        let entries = std::fs::read_dir(dir).ok()?;
        Some(
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect(),
        )
    }

    async fn bundle_id(&self, app: &Path) -> Option<String> {
        let info = app.join("Contents").join("Info");
        let output = Command::new(
            "defaults",
            vec![
                "read".into(),
                info.to_string_lossy().into_owned(),
                "CFBundleIdentifier".into(),
            ],
        )
        .exec()
        .await
        .ok()?;
        let id = output.stdout.trim();
        (!id.is_empty()).then(|| id.to_owned())
    }

    fn which(&self, binary: &str) -> Option<String> {
        // The lookup `which` does, in process: no dependency on a `which` program being installed,
        // and on the augmented PATH an app started from the desktop needs.
        locator::which(binary, &augmented_env(None), Platform::Unix)
            .map(|p| p.to_string_lossy().into_owned())
    }

    async fn where_first(&self, command: &str) -> Option<String> {
        let output = Command::new("where", vec![command.to_owned()])
            .exec()
            .await
            .ok()?;
        output
            .stdout
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned)
    }

    fn registry_values(&self, full_key: &str) -> Option<HashMap<String, String>> {
        registry::read_values(full_key)
    }

    fn registry_subkeys(&self, full_key: &str) -> Vec<String> {
        registry::enum_subkeys(full_key)
    }
}

/// A table-driven machine for tests.
#[cfg(test)]
#[derive(Default)]
pub struct FakeProbes {
    pub env: Env,
    pub home: Option<PathBuf>,
    pub existing: std::sync::Mutex<std::collections::HashSet<PathBuf>>,
    pub dirs: HashMap<PathBuf, Vec<String>>,
    pub bundle_ids: HashMap<PathBuf, String>,
    pub binaries: HashMap<String, String>,
    pub wheres: HashMap<String, String>,
    pub registry: HashMap<String, HashMap<String, String>>,
    pub dir_reads: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
impl FakeProbes {
    pub fn with_existing(self, paths: &[&str]) -> Self {
        self.existing
            .lock()
            .unwrap()
            .extend(paths.iter().map(PathBuf::from));
        self
    }

    pub fn with_registry(mut self, key: &str, values: &[(&str, &str)]) -> Self {
        self.registry.insert(
            key.to_owned(),
            values
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        );
        self
    }

    pub fn reads(&self) -> usize {
        self.dir_reads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
#[async_trait]
impl AppProbes for FakeProbes {
    fn env(&self) -> Env {
        self.env.clone()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        self.home.clone()
    }

    fn exists(&self, path: &Path) -> bool {
        self.existing.lock().unwrap().contains(path)
    }

    fn read_dir_names(&self, dir: &Path) -> Option<Vec<String>> {
        self.dir_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.dirs.get(dir).cloned()
    }

    async fn bundle_id(&self, app: &Path) -> Option<String> {
        self.bundle_ids.get(app).cloned()
    }

    fn which(&self, binary: &str) -> Option<String> {
        self.binaries.get(binary).cloned()
    }

    async fn where_first(&self, command: &str) -> Option<String> {
        self.wheres.get(command).cloned()
    }

    fn registry_values(&self, full_key: &str) -> Option<HashMap<String, String>> {
        self.registry.get(full_key).cloned()
    }

    fn registry_subkeys(&self, full_key: &str) -> Vec<String> {
        let prefix = format!("{full_key}\\");
        let mut keys: Vec<String> = self
            .registry
            .keys()
            .filter(|k| k.starts_with(&prefix) && !k[prefix.len()..].contains('\\'))
            .cloned()
            .collect();
        keys.sort();
        keys
    }
}
