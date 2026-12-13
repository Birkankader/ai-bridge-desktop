//! The built-in agent's system prompt as the user edited it. It replaces the compiled-in policy
//! on every chat request and lives in `native-system-prompt.md`; it is global and never read from
//! a project, so repository text cannot become it. A missing file means the compiled-in policy, and
//! a file that cannot be used means the same with a notice; only the user's save replaces it.
//! Approvals and the sandbox are enforced by the harness, so an edit here widens no authority.
use super::prompt::BASE;
use crate::Paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The same bound as the project rules that follow this prompt.
pub const MAX_BYTES: usize = 64 * 1024;
const FILE_NAME: &str = "native-system-prompt.md";
const NOTICE: &str = "native-system-prompt.md is unreadable, empty or too large. The default system prompt is in use until you save a new one.";

pub struct SystemPrompt {
    path: PathBuf,
    /// One writer at a time, so a save and a restore cannot interleave.
    gate: Mutex<()>,
}

/// The working tree may hold the compiled-in file with CRLF; a text box always gives LF.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
}

impl SystemPrompt {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join(FILE_NAME))
    }

    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            gate: Mutex::new(()),
        }
    }

    /// `Ok(None)` is the documented default; anything else that cannot be used is an error.
    fn read(&self) -> Result<Option<String>, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) if bytes.len() > MAX_BYTES => Err(NOTICE.to_string()),
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) if !text.trim().is_empty() => Ok(Some(text)),
                _ => Err(NOTICE.to_string()),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(NOTICE.to_string()),
        }
    }

    /// The text that replaces the compiled-in policy on the next request, when there is one.
    pub fn custom(&self) -> Option<String> {
        self.read().ok().flatten()
    }

    /// The settings view: the text in use, the default it can return to, and any notice.
    pub fn view(&self) -> Value {
        let read = self.read();
        let notice = read.as_ref().err().cloned();
        let custom = read.ok().flatten();
        json!({
            "text":normalized(custom.as_deref().unwrap_or(BASE)),
            "defaultText":normalized(BASE),
            "custom":custom.is_some(),
            "notice":notice,
        })
    }

    /// Save the user's text. The default's own text removes the file, so a later release's default
    /// still reaches a user who has no edit of their own.
    pub fn update(&self, text: &str) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        if text.trim().is_empty() {
            return Err("The system prompt is empty.".into());
        }
        if text.len() > MAX_BYTES {
            return Err(format!(
                "The system prompt is over the {} KiB limit.",
                MAX_BYTES / 1024
            ));
        }
        if normalized(text) == normalized(BASE) {
            self.remove()?;
        } else {
            self.write(text)?;
        }
        Ok(self.view())
    }

    /// Return to the compiled-in policy.
    pub fn delete(&self) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        self.remove()?;
        Ok(self.view())
    }

    fn remove(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("Could not restore the default system prompt.".into()),
        }
    }

    /// Atomic write in the style of `native-web-search.json`: a temporary file then a rename.
    fn write(&self, text: &str) -> Result<(), String> {
        std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))
            .map_err(|_| "Could not save the system prompt.".to_owned())?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temp, &self.path)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&temp);
            return Err("Could not save the system prompt.".into());
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> (tempfile::TempDir, SystemPrompt, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let prompt = SystemPrompt::at(&path);
        (dir, prompt, path)
    }

    #[test]
    fn the_default_introduces_the_harness() {
        let first = BASE.lines().next().unwrap();
        assert!(first.starts_with("You are AI Bridge, a coding agent harness. "));
    }

    #[test]
    fn a_missing_file_is_the_default_with_no_notice() {
        let (_dir, prompt, _path) = rig();
        assert_eq!(prompt.custom(), None);
        let view = prompt.view();
        assert_eq!(view["custom"], false);
        assert_eq!(view["text"], view["defaultText"]);
        assert_eq!(view["notice"], Value::Null);
    }

    #[test]
    fn a_save_is_used_and_a_delete_returns_to_the_default() {
        let (_dir, prompt, path) = rig();
        let view = prompt.update("Only GIS work.").unwrap();
        assert_eq!(view["text"], "Only GIS work.");
        assert_eq!(view["custom"], true);
        assert_eq!(prompt.custom().as_deref(), Some("Only GIS work."));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "Only GIS work.");

        let view = prompt.delete().unwrap();
        assert_eq!(view["custom"], false);
        assert!(!path.exists());
        // Deleting again is not a failure.
        prompt.delete().unwrap();
    }

    #[test]
    fn saving_the_default_text_keeps_no_file_whatever_its_line_endings() {
        let (_dir, prompt, path) = rig();
        prompt.update("edited").unwrap();
        let view = prompt
            .update(&normalized(BASE).replace('\n', "\r\n"))
            .unwrap();
        assert_eq!(view["custom"], false);
        assert!(!path.exists());
    }

    #[test]
    fn an_empty_or_oversized_save_is_refused_and_changes_nothing() {
        let (_dir, prompt, _path) = rig();
        prompt.update("kept").unwrap();
        assert!(prompt.update("  \n ").is_err());
        assert!(prompt.update(&"x".repeat(MAX_BYTES + 1)).is_err());
        assert_eq!(prompt.custom().as_deref(), Some("kept"));
    }

    #[test]
    fn an_unusable_file_means_the_default_with_a_notice_and_is_not_rewritten() {
        for bytes in [
            vec![0xff, 0xfe, 0x00],
            b"  \n".to_vec(),
            vec![b'x'; MAX_BYTES + 1],
        ] {
            let (_dir, prompt, path) = rig();
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(prompt.custom(), None);
            let view = prompt.view();
            assert_eq!(view["custom"], false);
            assert_eq!(view["text"], view["defaultText"]);
            assert_eq!(view["notice"], NOTICE);
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }
}
