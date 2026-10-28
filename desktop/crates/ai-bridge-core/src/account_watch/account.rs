//! Which account the Claude CLI is signed in with, as its global config file says.
//!
//! Ports `readSignedInAccount` of `backend/src/core/features/cliAccountWatch.ts` and
//! `globalConfigFilePath` of `backend/src/core/features/live-credentials.ts`, the only part of the
//! latter the GUI needs.
//!
//! # Read only
//!
//! `live-credentials.ts` also wrote the file (`writeLiveOauthAccount` / `removeLiveOauthAccount`
//! for the account manager, which rewrote `.claude.json` after a lenient read: a file it could not
//! parse became `{}` and was saved back holding one key). That is the bug ARCHITECTURE section 5
//! rule 3 names, and the account manager is gone with the `ai-bridge account` launcher command, so
//! none of it is ported. Nothing in this module writes. If the app ever has to change that file it
//! uses [`crate::settings::atomic_json`], which refuses a file it could not parse.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// `globalConfigFilePath()`: the CLI's global config file `.claude.json`, which holds
/// `oauthAccount`. It sits at the home directory root by default, or inside `CLAUDE_CONFIG_DIR` when
/// that is set (NOT inside the `~/.claude` directory).
pub fn global_config_file(config_dir: Option<&Path>, home: &Path) -> PathBuf {
    config_dir.unwrap_or(home).join(".claude.json")
}

/// What one read of the config file concluded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignedIn {
    /// Nothing can be concluded: the file could not be read (caught mid-write, locked) or did not
    /// parse. (`undefined` in Node.)
    Unknown,
    /// Nobody is signed in: no file, or no `oauthAccount` entry. (`null`.)
    Nobody,
    /// The account the file names, as a string that is equal for equal accounts. (A string.)
    Account(String),
}

/// The CLI rewrites its config file far more often than the account changes, and refreshes the
/// profile details stored next to the account in place. Only the fields that name the account and
/// its organisation make it another account.
fn identify(account: &Map<String, Value>) -> String {
    let named = ["accountUuid", "emailAddress", "organizationUuid"]
        .map(|key| account.get(key).cloned().unwrap_or(Value::Null));
    // `JSON.stringify([a, b, c])` of the named fields when any of them is a string, else of the
    // whole entry.
    if named.iter().any(Value::is_string) {
        Value::Array(named.to_vec()).to_string()
    } else {
        Value::Object(account.clone()).to_string()
    }
}

/// [`read_signed_in_account`] for text already read.
pub fn signed_in_from_text(text: &str) -> SignedIn {
    let Ok(root) = serde_json::from_str::<Value>(text) else {
        return SignedIn::Unknown;
    };
    match root.get("oauthAccount") {
        Some(Value::Object(account)) => SignedIn::Account(identify(account)),
        // Absent, null, an array or any other type: nobody.
        _ => SignedIn::Nobody,
    }
}

/// Which account the config file names.
pub async fn read_signed_in_account(config_file: &Path) -> SignedIn {
    match tokio::fs::read(config_file).await {
        // `readFile(file, 'utf8')` decodes lossily.
        Ok(bytes) => signed_in_from_text(&String::from_utf8_lossy(&bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => SignedIn::Nobody,
        Err(_) => SignedIn::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn signed_in(uuid: &str, extra: Value) -> String {
        let mut account = json!({
            "accountUuid": uuid,
            "emailAddress": format!("{uuid}@example.com"),
            "organizationUuid": "org-1",
            "displayName": "Ada"
        });
        for (key, value) in extra.as_object().unwrap() {
            account[key] = value.clone();
        }
        json!({ "numStartups": 3, "oauthAccount": account }).to_string()
    }

    #[test]
    fn the_config_file_is_at_the_home_root_unless_the_config_dir_is_set() {
        assert_eq!(
            global_config_file(None, Path::new("/home/me")),
            Path::new("/home/me/.claude.json")
        );
        // Inside CLAUDE_CONFIG_DIR, not inside ~/.claude.
        assert_eq!(
            global_config_file(Some(Path::new("/cfg")), Path::new("/home/me")),
            Path::new("/cfg/.claude.json")
        );
    }

    #[test]
    fn rewrites_that_keep_the_same_account_are_the_same_account() {
        let first = signed_in_from_text(&signed_in("a", json!({})));
        let refreshed = signed_in_from_text(
            &signed_in("a", json!({ "displayName": "Ada L.", "billingType": "x" }))
                .replace("\"numStartups\":3", "\"numStartups\":4"),
        );
        assert!(matches!(first, SignedIn::Account(_)));
        assert_eq!(first, refreshed);
        assert_ne!(first, signed_in_from_text(&signed_in("b", json!({}))));
    }

    #[test]
    fn the_named_fields_decide_and_a_missing_one_counts_as_null() {
        let by_org = |org: &str| {
            signed_in_from_text(
                &json!({ "oauthAccount": { "accountUuid": "a", "organizationUuid": org } })
                    .to_string(),
            )
        };
        assert_ne!(by_org("o1"), by_org("o2"));
        assert_eq!(
            signed_in_from_text(&json!({ "oauthAccount": { "accountUuid": "a" } }).to_string()),
            SignedIn::Account(r#"["a",null,null]"#.into())
        );
    }

    // No field names the account, so the whole entry does.
    #[test]
    fn an_entry_that_names_nobody_is_compared_as_a_whole() {
        let a = signed_in_from_text(&json!({ "oauthAccount": { "x": 1 } }).to_string());
        let b = signed_in_from_text(&json!({ "oauthAccount": { "x": 2 } }).to_string());
        assert_eq!(a, SignedIn::Account(r#"{"x":1}"#.into()));
        assert_ne!(a, b);
    }

    #[test]
    fn no_account_entry_of_any_other_shape_is_nobody() {
        for text in [
            r#"{"numStartups":3}"#,
            r#"{"oauthAccount":null}"#,
            r#"{"oauthAccount":"a@b"}"#,
            r#"{"oauthAccount":[1]}"#,
            "null",
            "[]",
            "3",
        ] {
            assert_eq!(signed_in_from_text(text), SignedIn::Nobody, "{text}");
        }
    }

    #[test]
    fn a_file_caught_mid_write_concludes_nothing() {
        assert_eq!(
            signed_in_from_text(r#"{"numStartups": 3, "oauthAcc"#),
            SignedIn::Unknown
        );
        assert_eq!(signed_in_from_text(""), SignedIn::Unknown);
        // A byte order mark is not JSON.
        assert_eq!(
            signed_in_from_text("\u{feff}{\"numStartups\":3}"),
            SignedIn::Unknown
        );
    }

    #[tokio::test]
    async fn reads_a_file_a_missing_file_and_a_path_that_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".claude.json");
        assert_eq!(read_signed_in_account(&file).await, SignedIn::Nobody);

        std::fs::write(&file, signed_in("a", json!({}))).unwrap();
        assert!(matches!(
            read_signed_in_account(&file).await,
            SignedIn::Account(_)
        ));

        // A directory where the file should be cannot be read as one.
        let blocked = dir.path().join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        assert_eq!(read_signed_in_account(&blocked).await, SignedIn::Unknown);
    }

    #[test]
    fn this_module_never_writes() {
        let source = include_str!("account.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        for writer in [
            "fs::write",
            "fs::rename",
            "File::create",
            "OpenOptions",
            "remove_file",
        ] {
            assert!(!production.contains(writer), "{writer}");
        }
    }
}
