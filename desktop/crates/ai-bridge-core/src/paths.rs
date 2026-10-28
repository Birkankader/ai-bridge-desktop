//! Where the user's data lives.
//!
//! `~/.ai-bridge` is the user's data directory (CLAUDE.md "User Data Directory"): it is never
//! renamed or moved. [`Paths`] is the one place that knows the home directory, so tests point it
//! at a temporary folder instead of the real one.

use std::path::{Path, PathBuf};

/// Name of the data directory under the home directory.
pub const DATA_DIR_NAME: &str = ".ai-bridge";

#[derive(Debug, Clone)]
pub struct Paths {
    home: PathBuf,
    /// `CLAUDE_CONFIG_DIR` as the app inherited it at startup (`None` = unset).
    inherited_claude_config_dir: Option<PathBuf>,
}

impl Paths {
    /// A home directory with no inherited `CLAUDE_CONFIG_DIR`.
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            inherited_claude_config_dir: None,
        }
    }

    /// The real environment: `USERPROFILE` / `HOME` first (as Node's `os.homedir()` does, so a
    /// sandboxed `HOME` works), then the platform's own answer; `CLAUDE_CONFIG_DIR` as inherited.
    pub fn from_env() -> Option<Self> {
        let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let home = std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(dirs::home_dir)?;
        let inherited = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty());
        Some(Self {
            home,
            inherited_claude_config_dir: inherited,
        })
    }

    /// Same home, a different inherited `CLAUDE_CONFIG_DIR`.
    pub fn with_inherited_claude_config_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.inherited_claude_config_dir = dir;
        self
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// `~/.ai-bridge`
    pub fn data_dir(&self) -> PathBuf {
        self.home.join(DATA_DIR_NAME)
    }

    /// `~/.ai-bridge/settings.js`
    pub fn settings_file(&self) -> PathBuf {
        self.data_dir().join("settings.js")
    }

    /// `~/.ai-bridge/projects.json`
    pub fn projects_file(&self) -> PathBuf {
        self.data_dir().join("projects.json")
    }

    /// `~/.ai-bridge/desktop-state.json`: the windows that were open when the app last quit.
    pub fn desktop_state_file(&self) -> PathBuf {
        self.data_dir().join(crate::desktop_state::FILE_NAME)
    }

    /// `~/.ai-bridge/logs`
    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir().join("logs")
    }

    /// `~/.claude-code-for-acme`, where releases up to 0.39 kept their data.
    pub fn legacy_data_dir(&self) -> PathBuf {
        self.home
            .join(crate::settings::legacy_data::LEGACY_DATA_DIR_NAME)
    }

    /// The value of `CLAUDE_CONFIG_DIR` the app started with, if any.
    pub fn inherited_claude_config_dir(&self) -> Option<&Path> {
        self.inherited_claude_config_dir.as_deref()
    }

    /// The Claude data directory when no setting overrides it: the inherited
    /// `CLAUDE_CONFIG_DIR`, else `~/.claude` (the CLI's own rule).
    pub fn default_claude_config_dir(&self) -> PathBuf {
        self.inherited_claude_config_dir
            .clone()
            .unwrap_or_else(|| self.home.join(".claude"))
    }
}
