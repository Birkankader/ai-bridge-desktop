//! The settings file AI Bridge layers over the user's own for one chat launch
//! (`claude --settings <file>`).
//!
//! Ports `backend/src/core/features/cli-launch-settings.ts` and its tests. The JSON lives in a
//! private file (mode 0600) in a directory of its own, and only its path goes on the command line.
//!
//! One difference from the Node module, on purpose: it passed `"%AI_BRIDGE_CLI_SETTINGS_FILE%"`
//! on Windows because the chat CLI was started through `cmd /c "<line>"` as one string, which
//! consumes the quotes of inline JSON. Here the launcher is planned by [`super::win_exec`]: an
//! `.exe` is started directly and a `.cmd` gets a line whose every argument is quoted and
//! caret-escaped, so the plain path is safe on every platform, and an environment-variable
//! indirection would not even be expanded on the direct route.
//!
//! The one path that is not safe is one holding a `%`: `cmd.exe` expands `%VAR%` even inside quotes
//! and a caret does not stop it, so `win_exec` refuses a `%` on the `.cmd` route, and a user whose
//! TEMP is `C:\Users\50%\AppData\Local\Temp` could not start a chat at all (the Node module's
//! `%AI_BRIDGE_CLI_SETTINGS_FILE%` indirection did not have that problem). So on Windows a temp
//! directory with a `%` in it is not used: the file goes to `~/.ai-bridge/cli-settings/`, which is
//! the user's own private folder as TEMP is. Only when that holds a `%` too does the file stay in
//! TEMP, and the `.cmd` route then refuses it with its usual message (the `.exe` route has no
//! problem with a `%` and never needs any of this).
//!
//! The file is retained until the process exits: the CLI can read it after spawn and reload it
//! during a session. [`LaunchSettingsFile`] deletes its directory when dropped, and a spawn that
//! fails drops it too, so a failed launch releases its file.

use serde_json::{json, Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Settings layered over the user's own for one chat launch: `{ env: {...}, ...other keys }`.
pub type CliLaunchSettings = Map<String, Value>;

/// Commits made through AI Bridge carry no `Co-Authored-By` trailer. This is the CLI's own
/// `attribution` setting; a choice already written in the user's Claude settings (`attribution`,
/// or the older `includeCoAuthoredBy`) wins, in which case nothing is added.
pub fn commit_attribution(claude_settings: &Map<String, Value>) -> Map<String, Value> {
    let chosen = claude_settings.contains_key("includeCoAuthoredBy")
        || claude_settings.get("attribution") == Some(&Value::Bool(false))
        || claude_settings
            .get("attribution")
            .and_then(Value::as_object)
            .is_some_and(|a| a.contains_key("commit") || a.contains_key("commitTrailers"));
    if chosen {
        Map::new()
    } else {
        let mut added = Map::new();
        added.insert("attribution".into(), json!({ "commit": "" }));
        added
    }
}

/// Replies come in [`DEFAULT_RESPONSE_LANGUAGE`] unless the user's Claude settings (their own file or
/// the project's) name a `language`, which the CLI then reads itself: this is the CLI's own
/// `language` setting, layered here so `~/.claude` is never written. Any `language` string the user
/// wrote counts as their choice, even one the built-in agent would not take.
///
/// [`DEFAULT_RESPONSE_LANGUAGE`]: crate::settings::claude::DEFAULT_RESPONSE_LANGUAGE
pub fn response_language(claude_settings: &Map<String, Value>) -> Map<String, Value> {
    let mut added = Map::new();
    let chosen = claude_settings
        .get("language")
        .and_then(Value::as_str)
        .is_some_and(|language| !language.trim().is_empty());
    if !chosen {
        added.insert(
            "language".into(),
            json!(crate::settings::claude::DEFAULT_RESPONSE_LANGUAGE),
        );
    }
    added
}

/// A launch settings file on disk and the directory that holds it.
#[derive(Debug)]
pub struct LaunchSettingsFile {
    dir: PathBuf,
    file: PathBuf,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A directory name that no other launch can have: process id, time and a counter.
fn unique_suffix() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let random = RandomState::new().build_hasher().finish();
    format!(
        "{:x}-{:x}-{:x}-{:x}",
        std::process::id(),
        nanos,
        COUNTER.fetch_add(1, Ordering::Relaxed),
        random
    )
}

/// The folder under `~/.ai-bridge` that holds launch settings when TEMP cannot.
const RELOCATED_DIR: &str = "cli-settings";

fn has_percent(path: &Path) -> bool {
    path.to_string_lossy().contains('%')
}

/// The directory a launch settings directory is created in: `temp`, unless `percent_is_special`
/// (Windows, where `cmd.exe` expands `%VAR%` in a path it is handed) and `temp` holds a `%`; then
/// `<data_dir>/cli-settings` when that holds none.
fn settings_parent(temp: &Path, data_dir: Option<&Path>, percent_is_special: bool) -> PathBuf {
    if !percent_is_special || !has_percent(temp) {
        return temp.to_owned();
    }
    data_dir
        .map(|dir| dir.join(RELOCATED_DIR))
        .filter(|dir| !has_percent(dir))
        .unwrap_or_else(|| temp.to_owned())
}

impl LaunchSettingsFile {
    /// Write `settings` into a fresh private directory under the system temp directory, or under
    /// `~/.ai-bridge/cli-settings` when the temp path holds a `%` (see the module documentation).
    pub fn create(settings: &CliLaunchSettings) -> std::io::Result<Self> {
        let data_dir = crate::paths::Paths::from_env().map(|paths| paths.data_dir());
        Self::create_for(&std::env::temp_dir(), data_dir.as_deref(), settings)
    }

    /// [`LaunchSettingsFile::create`] for a given temp directory and data directory (tests use
    /// their own, the real ones are `std::env::temp_dir()` and `~/.ai-bridge`).
    pub fn create_for(
        temp_dir: &Path,
        data_dir: Option<&Path>,
        settings: &CliLaunchSettings,
    ) -> std::io::Result<Self> {
        let parent = settings_parent(temp_dir, data_dir, cfg!(windows));
        if parent != temp_dir {
            tracing::info!(
                parent = %parent.display(),
                "the temp directory has a '%' in its path, which cmd.exe would expand; keeping the CLI launch settings in the data directory"
            );
            fs::create_dir_all(&parent)?;
        }
        Self::create_in(&parent, settings)
    }

    /// [`LaunchSettingsFile::create`] under a given parent directory (tests use their own).
    pub fn create_in(parent: &Path, settings: &CliLaunchSettings) -> std::io::Result<Self> {
        let dir = parent.join(format!("ai-bridge-cli-settings-{}", unique_suffix()));
        create_private_dir(&dir)?;
        let guard = Self {
            file: dir.join("settings.json"),
            dir,
        };
        // On a failure the guard drops here and removes the directory.
        let text = serde_json::to_string(settings).map_err(std::io::Error::other)?;
        write_private_file(&guard.file, text.as_bytes())?;
        Ok(guard)
    }

    /// The settings file.
    pub fn path(&self) -> &Path {
        &self.file
    }

    /// `["--settings", <file>]`
    pub fn args(&self) -> Vec<String> {
        vec![
            "--settings".to_owned(),
            self.file.to_string_lossy().into_owned(),
        ]
    }

    /// Remove the file and its directory now. Dropping does the same.
    pub fn cleanup(&self) {
        if let Err(error) = fs::remove_dir_all(&self.dir) {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::error!(%error, "CLI settings cleanup failed");
            }
        }
    }
}

impl Drop for LaunchSettingsFile {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir(dir)
}

/// `writeFile(..., { mode: 0o600, flag: 'wx' })`: new file or failure.
fn write_private_file(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut handle = options.open(file)?;
    handle.write_all(bytes)?;
    handle.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> CliLaunchSettings {
        json!({ "env": {
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "8192",
            "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "126000",
            "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": "75"
        }})
        .as_object()
        .cloned()
        .unwrap()
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn writes_valid_utf8_json_and_keeps_inline_json_off_the_command_line() {
        let parent = tempfile::tempdir().unwrap();
        let settings = LaunchSettingsFile::create_in(parent.path(), &budget()).unwrap();
        assert_eq!(read_json(settings.path()), Value::Object(budget()));
        let args = settings.args();
        assert_eq!(args[0], "--settings");
        assert!(!args[1].contains('{'));
        assert_eq!(Path::new(&args[1]), settings.path());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(settings.path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn isolates_concurrent_launches_and_keeps_their_settings_until_each_is_dropped() {
        let parent = tempfile::tempdir().unwrap();
        let first = LaunchSettingsFile::create_in(parent.path(), &budget()).unwrap();
        let mut other = budget();
        other.insert(
            "env".into(),
            json!({ "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "4096" }),
        );
        let second = LaunchSettingsFile::create_in(parent.path(), &other).unwrap();
        assert_ne!(first.path(), second.path());

        let first_path = first.path().to_owned();
        assert_eq!(read_json(&first_path)["env"], budget()["env"]);
        drop(first);
        assert!(!first_path.exists());
        assert!(
            !first_path.parent().unwrap().exists(),
            "the directory goes too"
        );
        assert_eq!(
            read_json(second.path())["env"]["CLAUDE_CODE_MAX_OUTPUT_TOKENS"],
            "4096"
        );
        let second_path = second.path().to_owned();
        drop(second);
        assert!(!second_path.exists());
    }

    #[test]
    fn cleanup_twice_is_harmless() {
        let parent = tempfile::tempdir().unwrap();
        let settings = LaunchSettingsFile::create_in(parent.path(), &budget()).unwrap();
        settings.cleanup();
        settings.cleanup();
        assert!(!settings.path().exists());
    }

    #[test]
    fn a_temp_path_with_a_percent_moves_to_the_data_directory_on_windows_only() {
        let temp = Path::new("C:\\Users\\50%\\AppData\\Local\\Temp");
        let data = Path::new("C:\\Users\\me\\.ai-bridge");
        // Windows: out of TEMP, into the user's own folder.
        assert_eq!(
            settings_parent(temp, Some(data), true),
            data.join("cli-settings")
        );
        // A temp path without a '%' is used as it is, and so is any path elsewhere.
        let plain = Path::new("C:\\Users\\me\\AppData\\Local\\Temp");
        assert_eq!(settings_parent(plain, Some(data), true), plain);
        assert_eq!(settings_parent(temp, Some(data), false), temp);
        // Nowhere better to go: TEMP stays (and the cmd route will say why it cannot start).
        assert_eq!(settings_parent(temp, None, true), temp);
        let bad_home = Path::new("C:\\Users\\50%\\.ai-bridge");
        assert_eq!(settings_parent(temp, Some(bad_home), true), temp);
    }

    #[test]
    fn create_for_keeps_a_percent_free_temp_directory_and_creates_nothing_else() {
        let temp = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let settings =
            LaunchSettingsFile::create_for(temp.path(), Some(data.path()), &budget()).unwrap();
        assert!(settings.path().starts_with(temp.path()));
        assert!(!data.path().join("cli-settings").exists());
    }

    #[cfg(windows)]
    #[test]
    fn create_for_writes_under_the_data_directory_when_temp_has_a_percent() {
        let root = tempfile::tempdir().unwrap();
        let temp = root.path().join("100% temp");
        fs::create_dir_all(&temp).unwrap();
        let data = root.path().join("data");
        let settings = LaunchSettingsFile::create_for(&temp, Some(&data), &budget()).unwrap();
        assert!(settings.path().starts_with(data.join("cli-settings")));
        assert!(!settings.path().to_string_lossy().contains('%'));
        assert_eq!(read_json(settings.path()), Value::Object(budget()));
        let dir = settings.path().parent().unwrap().to_owned();
        drop(settings);
        assert!(!dir.exists(), "the per-launch directory is still removed");
        assert!(
            data.join("cli-settings").exists(),
            "the shared parent stays"
        );
    }

    #[test]
    fn a_failed_write_leaves_no_directory_behind() {
        let parent = tempfile::tempdir().unwrap();
        // A parent that is a file: the directory cannot be created.
        let blocker = parent.path().join("blocker");
        fs::write(&blocker, b"x").unwrap();
        assert!(LaunchSettingsFile::create_in(&blocker, &budget()).is_err());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
    }

    #[test]
    fn turns_the_co_authored_by_commit_trailer_off_when_the_user_has_not_chosen() {
        let none = commit_attribution(&Map::new());
        assert_eq!(
            Value::Object(none.clone()),
            json!({ "attribution": { "commit": "" } })
        );
        let other_choice = json!({ "attribution": { "pr": "Made with care" } });
        assert_eq!(
            Value::Object(commit_attribution(other_choice.as_object().unwrap())),
            json!({ "attribution": { "commit": "" } })
        );

        let parent = tempfile::tempdir().unwrap();
        let mut launch = budget();
        launch.extend(none);
        let settings = LaunchSettingsFile::create_in(parent.path(), &launch).unwrap();
        let written = read_json(settings.path());
        assert_eq!(written["attribution"], json!({ "commit": "" }));
        assert_eq!(written["env"], budget()["env"]);
    }

    #[test]
    fn replies_are_turkish_unless_the_users_claude_settings_name_a_language() {
        for unset in [
            json!({}),
            json!({ "language": "  " }),
            json!({ "language": null }),
        ] {
            assert_eq!(
                Value::Object(response_language(unset.as_object().unwrap())),
                json!({ "language": "Türkçe" }),
                "{unset}"
            );
        }
        let english = json!({ "language": "English" });
        assert!(response_language(english.as_object().unwrap()).is_empty());
    }

    #[test]
    fn leaves_a_choice_in_the_users_claude_settings_alone() {
        for claude_settings in [
            json!({ "includeCoAuthoredBy": true }),
            json!({ "includeCoAuthoredBy": false }),
            json!({ "attribution": false }),
            json!({ "attribution": { "commit": "Co-Authored-By: Me <me@example.com>" } }),
            json!({ "attribution": { "commitTrailers": true } }),
        ] {
            assert!(
                commit_attribution(claude_settings.as_object().unwrap()).is_empty(),
                "{claude_settings}"
            );
        }
    }
}
