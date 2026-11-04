//! One-time carry-over of data written under the app's previous identity.
//!
//! Ports `backend/src/core/features/legacy-data.ts` and `legacy-data.test.ts`.
//!
//! Releases up to 0.39 were published under another plugin ID and stored their data under the
//! names below. AI Bridge is a new application, so without this the user's settings, saved
//! accounts, harness conversations and chat titles would stay behind. Nothing is moved or deleted:
//! the old files stay where they are.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const LEGACY_DATA_DIR_NAME: &str = ".claude-code-for-acme";
const LEGACY_SESSION_TITLES_FILE: &str = ".claude-code-for-acme-session-titles.json";

/// Written into the new data dir once the import ran, so it never runs again.
pub const LEGACY_IMPORT_MARKER: &str = ".legacy-data-imported";

/// Not carried over: logs, process registries and caches belong to the old installation's own
/// processes (copying the CLI registry would make this app reclaim the other plugin's children),
/// `mcp/` holds configs pointing at the old plugin's extracted files, and the auth secret is per
/// installation.
const NOT_CARRIED: &[&str] = &[
    "logs",
    "cli-registry",
    "win-job-cache",
    "runtimes",
    "bin",
    "mcp",
    "auth-secret",
];

/// Copies every legacy entry the new data dir does not have yet. Must run before anything writes
/// into `~/.ai-bridge` (the logger creates it). Never fails: a failed import only means starting
/// with defaults. An entry that cannot be copied is left out with a log line and the rest still
/// come; the marker is written once the old folder was read, so the next start does not copy again
/// what the user has deleted since. Only a folder that could not be read at all is tried again.
pub fn import_legacy_data_dir(home: &Path) {
    let legacy = home.join(LEGACY_DATA_DIR_NAME);
    let target = home.join(crate::paths::DATA_DIR_NAME);
    let marker = target.join(LEGACY_IMPORT_MARKER);
    if !legacy.exists() || marker.exists() {
        return;
    }
    let result = (|| -> io::Result<()> {
        fs::create_dir_all(&target)?;
        for entry in fs::read_dir(&legacy)? {
            let entry = entry?;
            let name = entry.file_name();
            let name_text = name.to_string_lossy();
            if NOT_CARRIED.contains(&name_text.as_ref()) || target.join(&name).exists() {
                continue;
            }
            copy_recursive(&entry.path(), &target.join(&name));
        }
        fs::write(&marker, format!("{}\n", crate::time::iso_now()))
    })();
    if let Err(error) = result {
        tracing::error!(%error, "could not import data from the previous installation");
    }
}

/// Copies what it can. A link is copied as the file it names; a link to a folder is left out, so a
/// link back into its own folder cannot make the copy go on until the stack runs out.
fn copy_recursive(from: &Path, to: &Path) {
    let result = (|| -> io::Result<()> {
        let kind = fs::symlink_metadata(from)?.file_type();
        if kind.is_symlink() {
            if fs::metadata(from)?.is_dir() {
                tracing::warn!(path = %from.display(), "left a link to a folder out of the import");
                return Ok(());
            }
            return fs::copy(from, to).map(|_| ());
        }
        if !kind.is_dir() {
            return fs::copy(from, to).map(|_| ());
        }
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let destination = to.join(entry.file_name());
            // force: false - never overwrite what the new installation already has.
            if destination.exists() {
                continue;
            }
            copy_recursive(&entry.path(), &destination);
        }
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!(
            path = %from.display(),
            %error,
            "could not import a file of the previous installation"
        );
    }
}

/// Copies `legacy` to `target` unless `target` exists or there is nothing to copy.
async fn adopt_file(legacy: PathBuf, target: PathBuf) {
    if target.exists() || !legacy.exists() {
        return;
    }
    let result = async {
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::copy(&legacy, &target).await.map(|_| ())
    }
    .await;
    if let Err(error) = result {
        tracing::error!(legacy = %legacy.display(), %error, "could not adopt the previous installation's file");
    }
}

/// Project settings saved by the previous installation become this project's settings.
pub async fn adopt_legacy_project_settings(project_path: &Path) {
    adopt_file(
        project_path
            .join(LEGACY_DATA_DIR_NAME)
            .join("settings.json"),
        project_path
            .join(crate::paths::DATA_DIR_NAME)
            .join("settings.json"),
    )
    .await;
}

/// Chat titles typed in the previous installation, kept next to Claude's transcripts.
pub async fn adopt_legacy_session_titles(sessions_path: &Path, target: &Path) {
    adopt_file(
        sessions_path.join(LEGACY_SESSION_TITLES_FILE),
        target.to_path_buf(),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _dir: tempfile::TempDir,
        home: PathBuf,
        legacy: PathBuf,
        target: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_path_buf();
        let legacy = home.join(LEGACY_DATA_DIR_NAME);
        let target = home.join(".ai-bridge");
        for sub in ["accounts", "harness-sessions", "cli-registry", "logs"] {
            fs::create_dir_all(legacy.join(sub)).unwrap();
        }
        fs::write(
            legacy.join("settings.js"),
            "module.exports = { fontSize: 15 };\n",
        )
        .unwrap();
        fs::write(legacy.join("accounts.json"), r#"{"current":null}"#).unwrap();
        fs::write(legacy.join("accounts/acc-1.json"), r#"{"credentials":"x"}"#).unwrap();
        fs::write(legacy.join("harness-sessions/h.jsonl"), "{}\n").unwrap();
        fs::write(legacy.join("cli-registry/123.json"), "{}").unwrap();
        fs::write(legacy.join("logs/backend.log"), "old").unwrap();
        fs::write(legacy.join("auth-secret"), "old-secret").unwrap();
        Fixture {
            _dir: dir,
            home,
            legacy,
            target,
        }
    }

    #[test]
    fn copies_settings_accounts_and_conversations_but_not_process_state_caches_or_the_auth_secret()
    {
        let f = fixture();
        import_legacy_data_dir(&f.home);

        assert!(fs::read_to_string(f.target.join("settings.js"))
            .unwrap()
            .contains("fontSize: 15"));
        assert_eq!(
            fs::read_to_string(f.target.join("accounts/acc-1.json")).unwrap(),
            r#"{"credentials":"x"}"#
        );
        assert!(f.target.join("harness-sessions/h.jsonl").exists());
        assert!(!f.target.join("cli-registry").exists());
        assert!(!f.target.join("logs").exists());
        assert!(!f.target.join("auth-secret").exists());
        assert!(f.target.join(LEGACY_IMPORT_MARKER).exists());
        // The previous installation keeps its own files.
        assert!(fs::read_to_string(f.legacy.join("settings.js"))
            .unwrap()
            .contains("fontSize: 15"));
    }

    #[test]
    fn keeps_entries_the_new_installation_already_wrote() {
        let f = fixture();
        fs::create_dir_all(&f.target).unwrap();
        fs::write(
            f.target.join("settings.js"),
            "module.exports = { fontSize: 20 };\n",
        )
        .unwrap();

        import_legacy_data_dir(&f.home);

        assert!(fs::read_to_string(f.target.join("settings.js"))
            .unwrap()
            .contains("fontSize: 20"));
        assert!(f.target.join("accounts.json").exists());
    }

    #[test]
    fn runs_once_entries_removed_afterwards_are_not_brought_back() {
        let f = fixture();
        import_legacy_data_dir(&f.home);
        fs::remove_file(f.target.join("accounts.json")).unwrap();

        import_legacy_data_dir(&f.home);

        assert!(!f.target.join("accounts.json").exists());
    }

    /// D12: one file that could not be copied kept the marker unwritten, so every start copied again
    /// what the user had deleted since.
    #[test]
    fn a_file_that_cannot_be_copied_does_not_bring_deleted_ones_back() {
        let f = fixture();
        let locked = f.legacy.join("accounts").join("locked.json");
        fs::write(&locked, "{}").unwrap();
        let _held = hold_unreadable(&locked);

        import_legacy_data_dir(&f.home);
        assert!(f.target.join(LEGACY_IMPORT_MARKER).exists());
        assert!(f.target.join("accounts/acc-1.json").exists());
        assert!(f.target.join("settings.js").exists());
        fs::remove_file(f.target.join("settings.js")).unwrap();

        import_legacy_data_dir(&f.home);
        assert!(!f.target.join("settings.js").exists());
    }

    /// A file no one else can open while the returned value lives.
    #[cfg(windows)]
    fn hold_unreadable(path: &Path) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap()
    }

    #[cfg(unix)]
    fn hold_unreadable(path: &Path) -> impl Drop {
        use std::os::unix::fs::PermissionsExt;
        struct Held(PathBuf);
        impl Drop for Held {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o600));
            }
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        Held(path.to_path_buf())
    }

    /// D12: a link back into its own folder made the copy recurse until the stack ran out.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_is_left_out_and_a_link_to_a_file_is_copied() {
        let f = fixture();
        std::os::unix::fs::symlink(&f.legacy, f.legacy.join("accounts").join("loop")).unwrap();
        std::os::unix::fs::symlink(
            f.legacy.join("accounts.json"),
            f.legacy.join("accounts").join("current.json"),
        )
        .unwrap();

        import_legacy_data_dir(&f.home);
        assert!(!f.target.join("accounts/loop").exists());
        assert_eq!(
            fs::read_to_string(f.target.join("accounts/current.json")).unwrap(),
            r#"{"current":null}"#
        );
        assert!(f.target.join(LEGACY_IMPORT_MARKER).exists());
    }

    #[test]
    fn does_nothing_without_a_previous_installation() {
        let f = fixture();
        fs::remove_dir_all(&f.legacy).unwrap();

        import_legacy_data_dir(&f.home);

        assert!(!f.target.exists());
    }

    #[test]
    fn the_marker_holds_an_iso_timestamp() {
        let f = fixture();
        import_legacy_data_dir(&f.home);
        let marker = fs::read_to_string(f.target.join(LEGACY_IMPORT_MARKER)).unwrap();
        let marker = marker.trim();
        assert_eq!(marker.len(), 24, "{marker}");
        assert!(marker.starts_with("20") && marker.ends_with('Z') && marker.contains('T'));
    }

    #[tokio::test]
    async fn adopts_project_settings_and_chat_titles_only_when_the_new_file_is_missing() {
        let f = fixture();
        let project = f.home.join("project");
        fs::create_dir_all(project.join(LEGACY_DATA_DIR_NAME)).unwrap();
        fs::write(
            project.join(LEGACY_DATA_DIR_NAME).join("settings.json"),
            r#"{"reasoningEffort":"high"}"#,
        )
        .unwrap();
        adopt_legacy_project_settings(&project).await;
        let adopted = project.join(".ai-bridge/settings.json");
        assert_eq!(
            fs::read_to_string(&adopted).unwrap(),
            r#"{"reasoningEffort":"high"}"#
        );

        fs::write(
            project.join(LEGACY_DATA_DIR_NAME).join("settings.json"),
            r#"{"reasoningEffort":"low"}"#,
        )
        .unwrap();
        adopt_legacy_project_settings(&project).await;
        assert_eq!(
            fs::read_to_string(&adopted).unwrap(),
            r#"{"reasoningEffort":"high"}"#
        );

        let sessions = f.home.join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(
            sessions.join(format!("{LEGACY_DATA_DIR_NAME}-session-titles.json")),
            r#"{"s1":"Title"}"#,
        )
        .unwrap();
        let titles = sessions.join(".ai-bridge-session-titles.json");
        adopt_legacy_session_titles(&sessions, &titles).await;
        assert_eq!(fs::read_to_string(&titles).unwrap(), r#"{"s1":"Title"}"#);
    }
}
