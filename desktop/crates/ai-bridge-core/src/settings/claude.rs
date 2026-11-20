//! Claude Code's own settings files: `<config dir>/settings.json` + `settings.local.json`, and
//! `<project>/.claude/settings.json` + `settings.local.json`.
//!
//! Ports `backend/src/core/features/claude-settings.ts` and `claude-settings.test.ts`. These files
//! belong to the user and to the CLI, not to us (their MCP servers, status line, plugin list), so
//! every write is an atomic read-modify-write that refuses a file it could not read (issue #386).
//!
//! The config directory is passed in rather than read from a process-global: the caller resolves
//! it per request with [`super::AppSettings::claude_config_dir`].

use super::atomic_json::{
    read_json_for_update, read_text_lossy, update_json_file, JsonRead, JsonUpdate,
};
use serde_json::{Map, Value};
use std::io::ErrorKind;
use std::path::Path;

/// Keys that must never be copied from a settings file (`__proto__` and friends). Rust has no
/// prototype to swap, but the keys stay out of the merge so a value written for one runtime
/// cannot reach another through this file.
const UNSAFE_MERGE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

/// Merge `override_` onto `base`, recursing into plain objects so that a single key in the
/// higher-priority file does not discard its siblings.
///
/// Two behaviours are decisions, not accidents (reviewed and kept deliberately):
///
/// * **Arrays replace; they are never concatenated.** A file that spells out `permissions.allow` is
///   stating the list it wants; only the same-named array is replaced, siblings survive.
/// * **`null` is a value, not a deletion.** `{"k": null}` sets `k` to null and keeps the key.
pub fn deep_merge_settings(
    base: &Map<String, Value>,
    override_: &Map<String, Value>,
) -> Map<String, Value> {
    let mut result = base.clone();
    for (key, over) in override_ {
        if UNSAFE_MERGE_KEYS.contains(&key.as_str()) {
            continue;
        }
        match (base.get(key), over) {
            (Some(Value::Object(base_obj)), Value::Object(over_obj)) => {
                result.insert(
                    key.clone(),
                    Value::Object(deep_merge_settings(base_obj, over_obj)),
                );
            }
            _ => {
                result.insert(key.clone(), over.clone());
            }
        }
    }
    result
}

/// Read a JSON file safely, returning `{}` if the file doesn't exist or fails to parse.
///
/// Valid JSON is not the same thing as a settings object: `null`, `[1,2,3]` and `"text"` all
/// parse, and merging them would leak index keys or fail. Anything that is not a plain object is
/// treated as an unusable file, exactly like a parse failure.
///
/// For READERS only. Collapsing "unreadable" into "empty" is what turned a torn write into a wipe
/// of the user's settings (issue #386), so the read half of a read-modify-write uses
/// [`read_json_for_update`] instead.
///
/// Decoded lossily like `readFile(..., 'utf-8')` (a file edited in a legacy code page still reads),
/// and a leading byte order mark is not skipped: `JSON.parse` rejects it, so Node read such a file
/// as `{}` and the writer (`read_json_for_update`) refuses it. A reader that showed its values
/// would offer a setting the user then cannot change.
pub async fn read_json_file_safe(path: &Path) -> Map<String, Value> {
    match read_text_lossy(path).await {
        Ok(raw) => match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Map::new(),
        Err(_) => Map::new(),
    }
}

/// `settings.json` with `settings.local.json` merged over it, deeply: a shallow merge would let a
/// single key under `env` in the local file drop every variable settings.json defines, which is
/// exactly the layering `${VAR}` expansion depends on (#364).
async fn read_pair(dir: &Path) -> Map<String, Value> {
    let base = read_json_file_safe(&dir.join("settings.json")).await;
    let local = read_json_file_safe(&dir.join("settings.local.json")).await;
    deep_merge_settings(&base, &local)
}

/// The language replies are written in while the user's Claude settings name none (`language`):
/// Turkish, for the company this build is made for. It is only ever passed to an agent, never
/// written into Claude's files.
pub const DEFAULT_RESPONSE_LANGUAGE: &str = "Türkçe";

/// The `language` the user's Claude settings name, as one short line, or `None` when they name
/// none. Free text that is not one line of at most 64 characters names none either: the value goes
/// into the built-in agent's prompt, so it stays a language name and never becomes instructions.
pub fn chosen_response_language(claude_settings: &Map<String, Value>) -> Option<&str> {
    claude_settings
        .get("language")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|language| {
            !language.is_empty()
                && language.chars().count() <= 64
                && !language.chars().any(char::is_control)
        })
}

/// The response language in effect: the user's own choice, else [`DEFAULT_RESPONSE_LANGUAGE`].
pub fn response_language(claude_settings: &Map<String, Value>) -> &str {
    chosen_response_language(claude_settings).unwrap_or(DEFAULT_RESPONSE_LANGUAGE)
}

/// `<config dir>/settings.json` + `settings.local.json`. Empty when the files don't exist.
pub async fn read_claude_settings(config_dir: &Path) -> Map<String, Value> {
    read_pair(config_dir).await
}

/// `<project>/.claude/settings.json` + `settings.local.json`, local over base.
pub async fn read_project_claude_settings(project_path: &str) -> Map<String, Value> {
    read_pair(&Path::new(project_path).join(".claude")).await
}

/// Global -> project, plus the keys the project sets.
pub async fn read_merged_claude_settings(
    config_dir: &Path,
    project_path: Option<&str>,
) -> (Map<String, Value>, Vec<String>) {
    let global = read_claude_settings(config_dir).await;
    let Some(project_path) = project_path.filter(|p| !p.is_empty()) else {
        return (global, Vec::new());
    };
    let project = read_project_claude_settings(project_path).await;
    let overrides = project.keys().cloned().collect();
    (deep_merge_settings(&global, &project), overrides)
}

/// `{ status, error? }` of the Node `saveClaudeSetting*` functions.
pub type ClaudeSaveResult = super::app::SaveResult;

fn from_update(update: JsonUpdate) -> ClaudeSaveResult {
    update.into()
}

/// Write a key-value to a JSON file, preserving other keys. A null value deletes the key.
async fn write_key_to_json_file(path: &Path, key: &str, value: &Value) -> JsonUpdate {
    let key = key.to_owned();
    let value = value.clone();
    update_json_file(path, move |mut current| {
        if value.is_null() {
            current.shift_remove(&key);
        } else {
            current.insert(key, value);
        }
        Ok(Some(current))
    })
    .await
}

/// Remove a key from a JSON file if it exists there. No-op if the file or the key is absent.
async fn remove_key_from_json_file(path: &Path, key: &str) -> JsonUpdate {
    let key = key.to_owned();
    update_json_file(path, move |mut current| {
        if !current.contains_key(&key) {
            return Ok(None);
        }
        current.shift_remove(&key);
        Ok(Some(current))
    })
    .await
}

/// Save a key into whichever of the two files (base or `.local`) already holds it, `.local` taking
/// priority; deletion removes it from both.
///
/// Which file owns the key is decided by reading `.local`, and that read has to distinguish "no such
/// key" from "could not read the file". Treating an unreadable `.local` as empty would silently
/// write the value into the base file while the stale `.local` copy kept winning the merge: the
/// setting would look saved and do nothing.
async fn save_key_into_owning_file(
    base_file: &Path,
    local_file: &Path,
    key: &str,
    value: &Value,
) -> ClaudeSaveResult {
    if value.is_null() {
        let results = [
            remove_key_from_json_file(base_file, key).await,
            remove_key_from_json_file(local_file, key).await,
        ];
        return match results.into_iter().find(|r| !r.is_ok()) {
            Some(failed) => from_update(failed),
            None => ClaudeSaveResult::Ok,
        };
    }
    let local = match read_json_for_update(local_file).await {
        JsonRead::Ok(map) => map,
        JsonRead::Unreadable { reason } => {
            return ClaudeSaveResult::Error(format!(
                "{} exists but could not be read ({reason})",
                local_file.display()
            ))
        }
    };
    let target = if local.contains_key(key) {
        local_file
    } else {
        base_file
    };
    from_update(write_key_to_json_file(target, key, value).await)
}

/// Save a global Claude setting. Writes to whichever file (settings.json or settings.local.json)
/// the key lives in. Deletion removes the key from both files.
pub async fn save_claude_setting(config_dir: &Path, key: &str, value: &Value) -> ClaudeSaveResult {
    if let Err(e) = tokio::fs::create_dir_all(config_dir).await {
        return ClaudeSaveResult::Error(e.to_string());
    }
    save_key_into_owning_file(
        &config_dir.join("settings.json"),
        &config_dir.join("settings.local.json"),
        key,
        value,
    )
    .await
}

/// Save a Claude setting to the given scope.
pub async fn save_claude_setting_to_scope(
    config_dir: &Path,
    key: &str,
    value: &Value,
    project_scope: bool,
    project_path: Option<&str>,
) -> ClaudeSaveResult {
    if !project_scope {
        return save_claude_setting(config_dir, key, value).await;
    }
    let Some(project_path) = project_path.filter(|p| !p.is_empty()) else {
        return ClaudeSaveResult::Error("projectPath required for project scope".into());
    };
    let dir = Path::new(project_path).join(".claude");
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return ClaudeSaveResult::Error(e.to_string());
    }
    save_key_into_owning_file(
        &dir.join("settings.json"),
        &dir.join("settings.local.json"),
        key,
        value,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("object")
    }

    fn merge(base: Value, over: Value) -> Value {
        Value::Object(deep_merge_settings(&object(base), &object(over)))
    }

    #[test]
    fn merges_flat_objects_with_the_override_taking_priority() {
        assert_eq!(
            merge(json!({ "a": 1, "b": 2 }), json!({ "b": 3, "c": 4 })),
            json!({ "a": 1, "b": 3, "c": 4 })
        );
    }

    #[test]
    fn merges_nested_objects_deeply() {
        assert_eq!(
            merge(
                json!({ "env": { "A": "1", "B": "2" }, "x": 1 }),
                json!({ "env": { "B": "3", "C": "4" } })
            ),
            json!({ "env": { "A": "1", "B": "3", "C": "4" }, "x": 1 })
        );
    }

    #[test]
    fn arrays_are_replaced_not_merged() {
        assert_eq!(
            merge(json!({ "list": [1, 2, 3] }), json!({ "list": [9] })),
            json!({ "list": [9] })
        );
    }

    #[test]
    fn replaces_only_the_same_named_array_leaving_siblings_alone() {
        assert_eq!(
            merge(
                json!({ "permissions": { "allow": ["a", "b"], "deny": ["x"] } }),
                json!({ "permissions": { "allow": ["c"] } })
            ),
            json!({ "permissions": { "allow": ["c"], "deny": ["x"] } })
        );
    }

    #[test]
    fn null_replaces_an_object_and_is_kept_as_a_value() {
        assert_eq!(
            merge(json!({ "a": { "b": 1 } }), json!({ "a": null })),
            json!({ "a": null })
        );
        assert_eq!(
            merge(json!({ "a": 1 }), json!({ "a": null })),
            json!({ "a": null })
        );
        assert_eq!(
            merge(json!({ "a": null }), json!({ "a": { "b": 1 } })),
            json!({ "a": { "b": 1 } })
        );
    }

    #[test]
    fn handles_empty_sides() {
        assert_eq!(merge(json!({}), json!({ "a": 1 })), json!({ "a": 1 }));
        assert_eq!(merge(json!({ "a": 1 }), json!({})), json!({ "a": 1 }));
        assert_eq!(merge(json!({}), json!({})), json!({}));
    }

    #[test]
    fn merges_multiple_levels_and_replaces_a_primitive_with_an_object() {
        assert_eq!(
            merge(
                json!({ "a": { "b": { "c": 1, "d": 2 } }, "p": 1 }),
                json!({ "a": { "b": { "c": 9 } }, "p": { "q": 1 } })
            ),
            json!({ "a": { "b": { "c": 9, "d": 2 } }, "p": { "q": 1 } })
        );
    }

    #[test]
    fn unsafe_keys_never_reach_the_merged_object() {
        let over: Value =
            serde_json::from_str(r#"{"__proto__":{"polluted":true},"constructor":1,"ok":1}"#)
                .unwrap();
        let merged = merge(json!({}), over);
        assert_eq!(merged, json!({ "ok": 1 }));
    }

    #[tokio::test]
    async fn read_json_file_safe_returns_empty_for_anything_unusable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("s.json");
        assert_eq!(read_json_file_safe(&file).await, Map::new());
        for content in ["{not json", "null", "[1,2,3]", "\"text\"", "42"] {
            std::fs::write(&file, content).unwrap();
            assert_eq!(read_json_file_safe(&file).await, Map::new(), "{content}");
        }
        std::fs::write(&file, r#"{"model":"opus"}"#).unwrap();
        assert_eq!(
            read_json_file_safe(&file).await,
            object(json!({ "model": "opus" }))
        );
    }

    #[tokio::test]
    async fn read_claude_settings_merges_env_deeply_and_survives_an_unusable_local_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"env":{"A":"1","B":"2"},"model":"opus"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("settings.local.json"),
            r#"{"env":{"B":"3"}}"#,
        )
        .unwrap();
        let merged = read_claude_settings(dir.path()).await;
        assert_eq!(merged["env"], json!({ "A": "1", "B": "3" }));
        assert_eq!(merged["model"], "opus");

        std::fs::write(dir.path().join("settings.local.json"), "{broken").unwrap();
        let merged = read_claude_settings(dir.path()).await;
        assert_eq!(merged["env"], json!({ "A": "1", "B": "2" }));
    }

    // `readJsonFileSafe` is `readFile(..., 'utf-8')` + `JSON.parse`: bad bytes become U+FFFD and the
    // JSON around them still parses.
    #[tokio::test]
    async fn a_claude_settings_file_in_a_legacy_code_page_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mut bytes = b"{\"model\":\"opus\",\"note\":\"".to_vec();
        bytes.extend_from_slice(&[0xFC, b'r', 0xFE]); // cp1254 "ürş"
        bytes.extend_from_slice(b"\"}");
        std::fs::write(&file, &bytes).unwrap();
        let read = read_json_file_safe(&file).await;
        assert_eq!(read["model"], "opus");
        assert_eq!(read["note"], "\u{fffd}r\u{fffd}");

        // ... and the writer takes the same view of it, keeping the other keys.
        assert!(save_claude_setting(dir.path(), "theme", &json!("dark"))
            .await
            .is_ok());
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved["model"], "opus");
        assert_eq!(saved["theme"], "dark");
    }

    // Node: `JSON.parse` rejects a leading BOM, so the reader gave `{}` and the writer refused.
    #[tokio::test]
    async fn a_byte_order_mark_makes_the_reader_empty_and_the_writer_refuse_as_in_node() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let with_bom = "\u{feff}{\"model\":\"opus\"}";
        std::fs::write(&file, with_bom).unwrap();
        assert!(read_json_file_safe(&file).await.is_empty());
        let result = save_claude_setting(dir.path(), "theme", &json!("dark")).await;
        assert!(!result.is_ok());
        assert_eq!(std::fs::read(&file).unwrap(), with_bom.as_bytes());
    }

    #[tokio::test]
    async fn saving_one_setting_keeps_every_other_key() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, r#"{"a":1,"b":{"c":2},"d":[1]}"#).unwrap();
        assert!(save_claude_setting(dir.path(), "model", &json!("opus"))
            .await
            .is_ok());
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({ "a": 1, "b": { "c": 2 }, "d": [1], "model": "opus" })
        );
    }

    #[tokio::test]
    async fn refuses_to_save_over_a_settings_file_it_cannot_parse() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let corrupt = "{\"a\":1}\n{\"a\":1}";
        std::fs::write(&file, corrupt).unwrap();
        let result = save_claude_setting(dir.path(), "model", &json!("opus")).await;
        assert!(!result.is_ok());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), corrupt);
    }

    #[tokio::test]
    async fn refuses_to_save_when_the_local_file_is_the_unreadable_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), r#"{"a":1}"#).unwrap();
        let local = dir.path().join("settings.local.json");
        std::fs::write(&local, "{broken").unwrap();
        let result = save_claude_setting(dir.path(), "model", &json!("opus")).await;
        assert!(!result.is_ok());
        assert_eq!(std::fs::read_to_string(&local).unwrap(), "{broken");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("settings.json")).unwrap(),
            r#"{"a":1}"#
        );
    }

    #[tokio::test]
    async fn a_key_lives_in_whichever_file_already_holds_it_and_deletion_clears_both() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("settings.json");
        let local = dir.path().join("settings.local.json");
        std::fs::write(&base, r#"{"model":"base"}"#).unwrap();
        std::fs::write(&local, r#"{"model":"local"}"#).unwrap();
        assert!(save_claude_setting(dir.path(), "model", &json!("new"))
            .await
            .is_ok());
        assert_eq!(
            std::fs::read_to_string(&base).unwrap(),
            r#"{"model":"base"}"#
        );
        assert!(std::fs::read_to_string(&local).unwrap().contains("\"new\""));
        assert!(save_claude_setting(dir.path(), "model", &Value::Null)
            .await
            .is_ok());
        let after = |p: &Path| -> Value {
            serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
        };
        assert_eq!(after(&base), json!({}));
        assert_eq!(after(&local), json!({}));
    }

    #[tokio::test]
    async fn many_settings_saved_at_once_lose_no_key() {
        let dir = tempfile::tempdir().unwrap();
        let config = std::sync::Arc::new(dir.path().to_path_buf());
        let mut tasks = Vec::new();
        for i in 0..20 {
            let config = config.clone();
            tasks.push(tokio::spawn(async move {
                save_claude_setting(&config, &format!("k{i}"), &json!(i)).await
            }));
        }
        for task in tasks {
            assert!(task.await.unwrap().is_ok());
        }
        let saved = read_claude_settings(dir.path()).await;
        assert_eq!(saved.len(), 20);
    }

    #[tokio::test]
    async fn creates_the_file_when_there_is_none_yet() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("claude-home");
        assert!(save_claude_setting(&config, "model", &json!("opus"))
            .await
            .is_ok());
        assert_eq!(
            read_claude_settings(&config).await,
            object(json!({ "model": "opus" }))
        );
    }

    #[tokio::test]
    async fn project_scope_writes_under_dot_claude_and_the_merge_reports_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("global");
        let project = dir.path().join("project");
        let project = project.display().to_string();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(
            config.join("settings.json"),
            r#"{"model":"global","permissions":{"allow":["a"],"deny":["x"]}}"#,
        )
        .unwrap();
        assert!(save_claude_setting_to_scope(
            &config,
            "permissions",
            &json!({ "allow": ["b"] }),
            true,
            Some(&project)
        )
        .await
        .is_ok());
        assert!(Path::new(&project).join(".claude/settings.json").exists());
        let (merged, overrides) = read_merged_claude_settings(&config, Some(&project)).await;
        assert_eq!(overrides, vec!["permissions"]);
        assert_eq!(merged["model"], "global");
        assert_eq!(
            merged["permissions"],
            json!({ "allow": ["b"], "deny": ["x"] })
        );
        assert_eq!(
            save_claude_setting_to_scope(&config, "model", &json!("x"), true, None).await,
            ClaudeSaveResult::Error("projectPath required for project scope".into())
        );
        let (global_only, none) = read_merged_claude_settings(&config, None).await;
        assert!(none.is_empty());
        assert_eq!(global_only["permissions"]["allow"], json!(["a"]));
    }
}
