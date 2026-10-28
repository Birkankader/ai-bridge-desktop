//! Chat titles the user typed, kept next to Claude's transcripts.
//!
//! Ports `backend/src/core/features/sessionTitleOverrides.ts` and its test. The file is
//! `<Claude project dir>/.ai-bridge-session-titles.json`, one object `{ <sessionId>: <title> }` for
//! the whole project, so renaming one session must not be able to take the others with it: the
//! save is atomic, and a file that exists but cannot be parsed aborts the save instead of being
//! replaced by a file holding only the title just entered (issue #386).
//!
//! The titles saved by the previous installation (`.claude-code-for-acme-session-titles.json`)
//! are copied over the first time a directory is touched; the old file is left where it is.
//!
//! One difference from the TypeScript: its writers dropped the result of `updateJsonFile`, so a
//! refused or failed save still looked successful to the caller. Here a failed save is an error,
//! which is what the handler's error ACK and its test always expected.

use super::js::js_trim;
use crate::settings::atomic_json::{read_text_lossy, update_json_file};
use crate::settings::legacy_data::adopt_legacy_session_titles;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const OVERRIDES_FILE: &str = ".ai-bridge-session-titles.json";

/// Session id -> the title the user typed.
pub type TitleOverrides = HashMap<String, String>;

/// The overrides file, after taking over titles saved by the previous installation.
async fn overrides_file(sessions_path: &Path) -> PathBuf {
    let file = sessions_path.join(OVERRIDES_FILE);
    adopt_legacy_session_titles(sessions_path, &file).await;
    file
}

/// Every title typed for the sessions in `sessions_path`. A missing or unreadable file, or one that
/// is not an object, holds none; entries whose value is not text, or is blank, are ignored.
pub async fn read_session_title_overrides(sessions_path: &Path) -> TitleOverrides {
    let file = overrides_file(sessions_path).await;
    // Lossy, as `readFile(file, 'utf-8')` is: a stray byte (a title cut in half by an editor, a
    // file saved in a legacy code page) becomes U+FFFD inside its string and every other title
    // still reads, instead of the whole file counting as unreadable.
    let Ok(raw) = read_text_lossy(&file).await else {
        return TitleOverrides::new();
    };
    let Ok(Value::Object(entries)) = serde_json::from_str::<Value>(&raw) else {
        return TitleOverrides::new();
    };
    entries
        .into_iter()
        .filter_map(|(id, title)| match title {
            Value::String(title) if !js_trim(&title).is_empty() => Some((id, title)),
            _ => None,
        })
        .collect()
}

/// Remember `title` for `session_id`, creating the directory if it is missing.
pub async fn write_session_title_override(
    sessions_path: &Path,
    session_id: &str,
    title: &str,
) -> Result<(), String> {
    tokio::fs::create_dir_all(sessions_path)
        .await
        .map_err(|e| e.to_string())?;
    let file = overrides_file(sessions_path).await;
    let outcome = update_json_file(&file, |mut current| {
        current.insert(session_id.to_owned(), Value::String(title.to_owned()));
        Ok(Some(current))
    })
    .await;
    match outcome {
        crate::settings::atomic_json::JsonUpdate::Ok => Ok(()),
        crate::settings::atomic_json::JsonUpdate::Error(error) => Err(error),
    }
}

/// Forget the title typed for `session_id`. Nothing to do (and nothing written) when it has none.
pub async fn remove_session_title_override(
    sessions_path: &Path,
    session_id: &str,
) -> Result<(), String> {
    let file = overrides_file(sessions_path).await;
    let outcome = update_json_file(&file, |mut current| {
        Ok(current.remove(session_id).map(|_| current))
    })
    .await;
    match outcome {
        crate::settings::atomic_json::JsonUpdate::Ok => Ok(()),
        crate::settings::atomic_json::JsonUpdate::Error(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The previous installation's file name (private in settings::legacy_data), spelled out so the
    // test fails if it ever drifts.
    const LEGACY_SESSION_TITLES_FILE: &str = ".claude-code-for-acme-session-titles.json";
    use serde_json::json;

    fn map(pairs: &[(&str, &str)]) -> TitleOverrides {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[tokio::test]
    async fn reads_an_empty_object_when_the_overrides_file_does_not_exist() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_session_title_overrides(dir.path()).await.is_empty());
    }

    #[tokio::test]
    async fn reads_an_empty_object_when_the_file_contains_invalid_json_or_an_array() {
        let dir = tempfile::tempdir().unwrap();
        for content in ["not json", r#"["a","b"]"#] {
            std::fs::write(dir.path().join(OVERRIDES_FILE), content).unwrap();
            assert!(read_session_title_overrides(dir.path()).await.is_empty());
        }
    }

    #[tokio::test]
    async fn reads_the_titles_around_a_byte_that_is_not_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = br#"{ "a": "Title A", "b": "caf"#.to_vec();
        bytes.push(0xE9); // Latin-1 "e acute": not valid UTF-8
        bytes.extend_from_slice(br#"", "c": "Title C" }"#);
        std::fs::write(dir.path().join(OVERRIDES_FILE), bytes).unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("a", "Title A"), ("b", "caf\u{FFFD}"), ("c", "Title C")])
        );
    }

    #[tokio::test]
    async fn filters_out_non_string_and_blank_values() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(OVERRIDES_FILE),
            json!({ "a": "Title A", "b": 42, "c": "   ", "d": "Title D" }).to_string(),
        )
        .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("a", "Title A"), ("d", "Title D")])
        );
    }

    #[tokio::test]
    async fn persists_a_title_and_reads_it_back() {
        let dir = tempfile::tempdir().unwrap();
        write_session_title_override(dir.path(), "session-1", "My Title")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("session-1", "My Title")])
        );
    }

    #[tokio::test]
    async fn merges_with_existing_overrides_without_dropping_others() {
        let dir = tempfile::tempdir().unwrap();
        write_session_title_override(dir.path(), "session-1", "First")
            .await
            .unwrap();
        write_session_title_override(dir.path(), "session-2", "Second")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("session-1", "First"), ("session-2", "Second")])
        );
    }

    #[tokio::test]
    async fn overwrites_the_title_for_an_existing_session() {
        let dir = tempfile::tempdir().unwrap();
        write_session_title_override(dir.path(), "session-1", "Old")
            .await
            .unwrap();
        write_session_title_override(dir.path(), "session-1", "New")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("session-1", "New")])
        );
    }

    #[tokio::test]
    async fn creates_the_sessions_directory_if_it_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("does").join("not").join("exist");
        write_session_title_override(&nested, "session-1", "Nested")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(&nested).await,
            map(&[("session-1", "Nested")])
        );
    }

    #[tokio::test]
    async fn removes_an_existing_override() {
        let dir = tempfile::tempdir().unwrap();
        write_session_title_override(dir.path(), "session-1", "First")
            .await
            .unwrap();
        write_session_title_override(dir.path(), "session-2", "Second")
            .await
            .unwrap();
        remove_session_title_override(dir.path(), "session-1")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("session-2", "Second")])
        );
    }

    #[tokio::test]
    async fn removing_an_unknown_session_is_a_no_op_and_does_not_need_the_file() {
        let dir = tempfile::tempdir().unwrap();
        remove_session_title_override(dir.path(), "whatever")
            .await
            .unwrap();
        assert!(
            !dir.path().join(OVERRIDES_FILE).exists(),
            "nothing is written when there is nothing to change"
        );
        write_session_title_override(dir.path(), "session-1", "First")
            .await
            .unwrap();
        remove_session_title_override(dir.path(), "unknown")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("session-1", "First")])
        );
    }

    // Issue #386: a file we could not parse is the user's, not ours to replace.
    #[tokio::test]
    async fn a_file_that_exists_but_cannot_be_parsed_refuses_the_save_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(OVERRIDES_FILE);
        std::fs::write(&file, "{broken").unwrap();
        let error = write_session_title_override(dir.path(), "session-1", "Title")
            .await
            .unwrap_err();
        assert!(error.contains("refusing to overwrite"), "{error}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
    }

    #[tokio::test]
    async fn keys_the_previous_installation_wrote_are_kept_when_a_new_title_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(OVERRIDES_FILE),
            json!({ "keep": "Kept", "other": 7 }).to_string(),
        )
        .unwrap();
        write_session_title_override(dir.path(), "new", "New")
            .await
            .unwrap();
        let saved: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join(OVERRIDES_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(saved, json!({ "keep": "Kept", "other": 7, "new": "New" }));
    }

    #[tokio::test]
    async fn titles_typed_in_the_previous_installation_are_adopted_and_the_old_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join(LEGACY_SESSION_TITLES_FILE);
        std::fs::write(&legacy, json!({ "s1": "Old title" }).to_string()).unwrap();

        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("s1", "Old title")])
        );
        assert!(dir.path().join(OVERRIDES_FILE).exists());
        assert!(
            legacy.exists(),
            "the previous installation's file is not touched"
        );

        // Once adopted, the new file wins: a title typed now is not overwritten by the old file.
        write_session_title_override(dir.path(), "s1", "New title")
            .await
            .unwrap();
        assert_eq!(
            read_session_title_overrides(dir.path()).await,
            map(&[("s1", "New title")])
        );
    }
}
