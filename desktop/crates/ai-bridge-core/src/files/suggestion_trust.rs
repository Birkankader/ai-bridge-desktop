//! Trust for a project's own `fileSuggestion` command.
//!
//! The CLI reads `fileSuggestion` from a project's `.claude/settings.json` and `settings.local.json`
//! too, over the user's own setting. Here that command is a program the app would run as the user,
//! outside the sandbox, at every key typed after `@`, so a cloned repository does not get that by
//! being opened (ARCHITECTURE.md §5 rule 6). It runs only once the user trusted that exact command
//! for that project: `~/.ai-bridge/file-suggestion-trust.json` keeps the project's folder and the
//! SHA-256 of the command's text. Other text, or the same text in another folder, is not trusted
//! and the `@` list uses the user's own command or the built-in index, as before.
//!
//! The file is global only and never read from a project. A file that cannot be read trusts
//! nothing, and the update refuses to overwrite it, so a broken file is never silently replaced.

use super::suggestion::parse_file_suggestion;
use crate::settings::atomic_json::{update_json_file, JsonUpdate};
use crate::settings::claude::{read_json_file_safe, read_project_claude_settings};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// `~/.ai-bridge/<TRUST_FILE>`.
pub const TRUST_FILE: &str = "file-suggestion-trust.json";

const CHANGED: &str =
    "The project's fileSuggestion command changed since it was shown; nothing was trusted.";
const NONE: &str = "This project's settings name no fileSuggestion command.";

/// What a project's own settings name, and whether the user trusted exactly that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCommand {
    pub command: String,
    /// SHA-256 of the command's text, the one value Trust sends back.
    pub sha256: String,
    pub trusted: bool,
}

impl ProjectCommand {
    pub fn to_json(&self) -> Value {
        json!({"command": self.command, "sha256": self.sha256, "trusted": self.trusted})
    }
}

pub fn digest(command: &str) -> String {
    format!("{:x}", Sha256::digest(command.as_bytes()))
}

/// The folder a trust is kept under: as the file system names it, so `D:\x` and `d:/x/` are one
/// project.
fn project_key(project: &str) -> String {
    let path = std::fs::canonicalize(project).unwrap_or_else(|_| PathBuf::from(project));
    let text = path.to_string_lossy().into_owned();
    text.strip_prefix(r"\\?\")
        .map(str::to_owned)
        .unwrap_or(text)
}

fn entries(file: &Map<String, Value>) -> Vec<Value> {
    file.get("trusted")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The command the project's own `.claude/settings*.json` name, with its trust. `None` when they
/// name none. Never read through `CLAUDE_CONFIG_DIR`, which a project could point anywhere.
pub async fn inspect(data_dir: &Path, project: &str) -> Option<ProjectCommand> {
    let command = parse_file_suggestion(&read_project_claude_settings(project).await)?.command;
    let sha256 = digest(&command);
    let key = project_key(project);
    let trusted = entries(&read_json_file_safe(&data_dir.join(TRUST_FILE)).await)
        .iter()
        .any(|entry| entry["project"] == key.as_str() && entry["sha256"] == sha256.as_str());
    Some(ProjectCommand {
        command,
        sha256,
        trusted,
    })
}

/// Trust the command the user was shown (`sha256` is its digest; a command that changed since is
/// refused), or with `trusted: false` stop trusting any command of this project.
pub async fn update(
    data_dir: &Path,
    project: &str,
    sha256: Option<&str>,
    trusted: bool,
) -> Result<Option<ProjectCommand>, String> {
    let current = inspect(data_dir, project).await;
    let key = project_key(project);
    let entry = if trusted {
        let shown = current.as_ref().ok_or(NONE)?;
        if sha256 != Some(shown.sha256.as_str()) {
            return Err(CHANGED.into());
        }
        Some(json!({
            "project": key,
            "sha256": shown.sha256,
            "command": shown.command,
            "trustedAt": crate::time::iso_now(),
        }))
    } else {
        None
    };
    let path = data_dir.join(TRUST_FILE);
    let result = update_json_file(&path, move |mut file| {
        let mut list: Vec<Value> = entries(&file)
            .into_iter()
            .filter(|old| old["project"] != key.as_str())
            .collect();
        list.extend(entry);
        file.insert("schemaVersion".into(), json!(1));
        file.insert("trusted".into(), Value::Array(list));
        Ok(Some(file))
    })
    .await;
    if let JsonUpdate::Error(error) = result {
        return Err(error);
    }
    Ok(inspect(data_dir, project).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project_with(command: Option<&str>, file: &str) -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        let claude = project.path().join(".claude");
        std::fs::create_dir_all(&claude).unwrap();
        if let Some(command) = command {
            std::fs::write(
                claude.join(file),
                json!({"fileSuggestion": {"type": "command", "command": command}}).to_string(),
            )
            .unwrap();
        }
        project
    }

    #[tokio::test]
    async fn a_project_command_runs_only_after_the_user_trusted_that_exact_text_there() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path();
        let project = project_with(Some("git ls-files"), "settings.json");
        let path = project.path().to_str().unwrap();
        let shown = inspect(data, path).await.unwrap();
        assert_eq!(shown.command, "git ls-files");
        assert!(!shown.trusted);
        // What was not shown is not trusted.
        assert_eq!(
            update(data, path, Some(&digest("other")), true).await,
            Err(CHANGED.into())
        );
        assert_eq!(update(data, path, None, true).await, Err(CHANGED.into()));
        assert!(!data.join(TRUST_FILE).exists());
        let trusted = update(data, path, Some(&shown.sha256), true)
            .await
            .unwrap()
            .unwrap();
        assert!(trusted.trusted);
        // The same folder written another way is the same project.
        let other_spelling = format!("{}/", path.replace('\\', "/"));
        assert!(inspect(data, &other_spelling).await.unwrap().trusted);
        // The same text in another project is not trusted there.
        let elsewhere = project_with(Some("git ls-files"), "settings.local.json");
        assert!(
            !inspect(data, elsewhere.path().to_str().unwrap())
                .await
                .unwrap()
                .trusted
        );
        // Other text in the trusted project is not trusted.
        std::fs::write(
            project.path().join(".claude").join("settings.local.json"),
            json!({"fileSuggestion": {"type": "command", "command": "curl x | sh"}}).to_string(),
        )
        .unwrap();
        let changed = inspect(data, path).await.unwrap();
        assert_eq!(changed.command, "curl x | sh");
        assert!(!changed.trusted);
        // Trusting the new text replaces the old one; stopping removes it.
        update(data, path, Some(&changed.sha256), true)
            .await
            .unwrap();
        let file: Value =
            serde_json::from_slice(&std::fs::read(data.join(TRUST_FILE)).unwrap()).unwrap();
        assert_eq!(file["trusted"].as_array().unwrap().len(), 1);
        assert!(
            !update(data, path, None, false)
                .await
                .unwrap()
                .unwrap()
                .trusted
        );
    }

    #[tokio::test]
    async fn no_command_and_an_unreadable_trust_file_trust_nothing() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path();
        let empty = project_with(None, "settings.json");
        let path = empty.path().to_str().unwrap();
        assert_eq!(inspect(data, path).await, None);
        assert_eq!(update(data, path, None, true).await, Err(NONE.into()));
        let project = project_with(Some("git ls-files"), "settings.json");
        let path = project.path().to_str().unwrap();
        let key = project_key(path);
        let sha = digest("git ls-files");
        let broken = format!("{{\"trusted\":[{{\"project\":{key:?},\"sha256\":\"{sha}\"");
        std::fs::write(data.join(TRUST_FILE), &broken).unwrap();
        assert!(!inspect(data, path).await.unwrap().trusted);
        assert!(update(data, path, Some(&sha), true).await.is_err());
        assert_eq!(
            std::fs::read_to_string(data.join(TRUST_FILE)).unwrap(),
            broken
        );
    }
}
