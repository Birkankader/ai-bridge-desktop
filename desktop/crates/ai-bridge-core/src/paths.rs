//! Where the user's data lives.
//!
//! `~/.ai-bridge` is the user's data directory (CLAUDE.md "User Data Directory"): it is never
//! renamed or moved. [`Paths`] is the one place that knows the home directory, so tests point it
//! at a temporary folder instead of the real one.

use std::ffi::{OsStr, OsString};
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

    /// The operating-system login name, which the sidebar's user menu shows: `USERNAME` on Windows,
    /// `USER` then `LOGNAME` elsewhere, else the name of the home folder, else `""`. It is only a
    /// label, so a machine that tells us nothing yields an empty string, not an error.
    pub fn user_name(&self) -> String {
        user_name_from(|name| std::env::var_os(name), &self.home, cfg!(windows))
    }

    /// `~/.ai-bridge`
    pub fn data_dir(&self) -> PathBuf {
        self.home.join(DATA_DIR_NAME)
    }

    /// The shared working directory for chats opened without selecting a project.
    pub fn chat_dir(&self) -> PathBuf {
        self.home.join("AI Bridge Chats")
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

    /// `~/.ai-bridge/native-permission-rules.json`: global-only command prefix rules.
    pub fn native_permission_rules_file(&self) -> PathBuf {
        self.data_dir().join("native-permission-rules.json")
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

/// [`Paths::user_name`] with the environment passed in, so the rule is tested without touching the
/// real one. The first variable that holds more than whitespace wins, trimmed; Windows reads only
/// `USERNAME` (a `USER` there belongs to a POSIX shell, not to the login).
fn user_name_from(lookup: impl Fn(&str) -> Option<OsString>, home: &Path, windows: bool) -> String {
    let variables: &[&str] = if windows {
        &["USERNAME"]
    } else {
        &["USER", "LOGNAME"]
    };
    let trimmed = |text: &OsStr| text.to_string_lossy().trim().to_owned();
    variables
        .iter()
        .filter_map(|variable| lookup(variable))
        .map(|value| trimmed(&value))
        .find(|name| !name.is_empty())
        .or_else(|| {
            home.file_name()
                .map(trimmed)
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An environment that holds exactly `pairs`.
    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(variable, _)| *variable == name)
                .map(|(_, value)| OsString::from(*value))
        }
    }

    fn name(pairs: &[(&str, &str)], windows: bool) -> String {
        user_name_from(env(pairs), Path::new("/home/ada"), windows)
    }

    #[test]
    fn windows_reads_username_and_ignores_the_posix_variables() {
        assert_eq!(
            name(&[("USERNAME", "Birkan"), ("USER", "posix")], true),
            "Birkan"
        );
        // A POSIX shell's USER is not the login: only the home folder is left.
        assert_eq!(
            name(&[("USER", "posix"), ("LOGNAME", "posix")], true),
            "ada"
        );
    }

    #[test]
    fn posix_prefers_user_then_logname_and_ignores_username() {
        assert_eq!(name(&[("USER", "ada"), ("LOGNAME", "other")], false), "ada");
        assert_eq!(name(&[("LOGNAME", "grace")], false), "grace");
        assert_eq!(
            name(&[("USERNAME", "windows"), ("LOGNAME", "grace")], false),
            "grace"
        );
        assert_eq!(
            user_name_from(
                env(&[("USERNAME", "windows")]),
                Path::new("/home/linus"),
                false
            ),
            "linus"
        );
    }

    #[test]
    fn blank_values_are_skipped_and_the_name_is_trimmed() {
        assert_eq!(
            name(&[("USER", ""), ("LOGNAME", " grace ")], false),
            "grace"
        );
        assert_eq!(
            name(&[("USER", "  \t"), ("LOGNAME", "grace")], false),
            "grace"
        );
        assert_eq!(name(&[("USERNAME", "  Birkan\n")], true), "Birkan");
    }

    #[test]
    fn the_home_folder_name_is_the_last_resort() {
        assert_eq!(name(&[], false), "ada");
        assert_eq!(name(&[("USER", " "), ("LOGNAME", "")], false), "ada");
        assert_eq!(name(&[("USERNAME", " ")], true), "ada");
        assert_eq!(
            user_name_from(env(&[]), Path::new("/home/ada/"), false),
            "ada",
            "a trailing separator does not hide it"
        );
    }

    #[test]
    fn nothing_known_is_an_empty_string() {
        assert_eq!(user_name_from(env(&[]), Path::new("/"), false), "");
        assert_eq!(user_name_from(env(&[]), Path::new(""), true), "");
    }
}
