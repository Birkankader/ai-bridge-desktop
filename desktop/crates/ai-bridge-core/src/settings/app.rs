//! The app settings: `~/.ai-bridge/settings.js` and `<project>/.ai-bridge/settings.json`.
//!
//! Ports `backend/src/core/features/settings.ts` (and its tests). The file formats are unchanged
//! so a user's data carries over: `settings.js` is `export default { ... };` with a `// comment`
//! and a `key: <JSON>,` per known key, then every key this build does not know under
//! `// Not used by this version of AI Bridge; kept as they were`.
//!
//! Rules kept from the Node module:
//!
//! * A file that exists but cannot be read or parsed is never overwritten (`SettingsFileProblem`
//!   records why so the UI can warn).
//! * Global writes are serialized (one read-modify-write finishes before the next begins).
//! * At project scope, `null` removes the key (issue #344) and the file goes through the strict
//!   atomic JSON update (issue #386).
//! * `env` is the one nested key merged per variable (global, then project over it).

use super::atomic_json::{atomic_write_file, read_text_lossy, update_json_file, JsonUpdate};
use super::defaults::{
    apply_legacy_harness, comment_for, default_settings, is_global_only_key, is_known_key,
    is_launch_key,
};
use super::legacy_data::adopt_legacy_project_settings;
use crate::paths::{Paths, DATA_DIR_NAME};
use serde_json::{Map, Value};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// ─── The settings.js text ──────────────────────────────────────────────────────────────────

/// The text of settings.js: every known key in declaration order, then any key this build does not
/// know, as it was found. A key a removed feature left behind (or a newer build wrote) is the
/// user's data; rewriting the file for an unrelated save must not drop it.
pub fn generate_settings_content(settings: &Map<String, Value>) -> String {
    let defaults = default_settings();
    let mut lines: Vec<String> = vec!["export default {".to_owned()];
    let line = |key: &str, value: &Value| {
        let bare = {
            let mut chars = key.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        };
        let name = if bare {
            key.to_owned()
        } else {
            serde_json::to_string(key).unwrap_or_default()
        };
        format!(
            "  {name}: {},",
            serde_json::to_string(value).unwrap_or_else(|_| "null".into())
        )
    };
    for (key, default) in &defaults {
        if let Some(comment) = comment_for(key) {
            lines.push(format!("  // {comment}"));
        }
        lines.push(line(key, settings.get(key).unwrap_or(default)));
    }
    let unknown: Vec<&String> = settings
        .keys()
        .filter(|key| !defaults.contains_key(*key))
        .collect();
    if !unknown.is_empty() {
        lines.push("  // Not used by this version of AI Bridge; kept as they were".to_owned());
        for key in unknown {
            lines.push(line(key, &settings[key]));
        }
    }
    lines.push("};".to_owned());
    lines.join("\n") + "\n"
}

/// Strip `//` line comments and block comments from the settings JS source, but NEVER when the
/// marker sits inside a string literal. A value such as "//wsl.localhost/..." (a WSL UNC path a user
/// may enter for cliPath) must survive intact (regression #7).
fn strip_js_comments(src: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(src.len());
    let mut in_string = false;
    let mut quote = '"';
    let mut i = 0;
    while i < src.len() {
        let ch = src[i];
        if in_string {
            out.push(ch);
            if ch == '\\' {
                // preserve the escaped character verbatim
                i += 1;
                if let Some(escaped) = src.get(i) {
                    out.push(*escaped);
                }
            } else if ch == quote {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_string = true;
            quote = ch;
            out.push(ch);
            i += 1;
            continue;
        }
        let next = src.get(i + 1).copied();
        if ch == '/' && next == Some('/') {
            // line comment: drop to end of line, keep the newline
            while i < src.len() && src[i] != '\n' {
                i += 1;
            }
            if i < src.len() {
                out.push('\n');
            }
            i += 1;
            continue;
        }
        if ch == '/' && next == Some('*') {
            // block comment: drop through the closing marker
            i += 2;
            while i < src.len() && !(src[i] == '*' && src.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Turn the object literal into JSON: quote bare keys and drop trailing commas, both only OUTSIDE
/// string literals. (The Node version did this with two regular expressions over the whole text,
/// which also rewrote a `, word:` inside a string value.)
fn jsonify_object_literal(src: &[char]) -> String {
    let mut out = String::with_capacity(src.len() + 16);
    let mut i = 0;
    let mut last_significant: Option<char> = None;
    let skip_ws = |mut at: usize| {
        while at < src.len() && src[at].is_whitespace() {
            at += 1;
        }
        at
    };
    while i < src.len() {
        let ch = src[i];
        if ch == '"' || ch == '\'' {
            // copy the string verbatim
            let quote = ch;
            out.push(ch);
            i += 1;
            while i < src.len() {
                out.push(src[i]);
                if src[i] == '\\' {
                    i += 1;
                    if let Some(escaped) = src.get(i) {
                        out.push(*escaped);
                    }
                } else if src[i] == quote {
                    break;
                }
                i += 1;
            }
            i += 1;
            last_significant = Some(quote);
            continue;
        }
        if (ch.is_ascii_alphabetic() || ch == '_' || ch == '$')
            && matches!(last_significant, Some('{') | Some(','))
        {
            let mut end = i;
            while end < src.len()
                && (src[end].is_ascii_alphanumeric() || src[end] == '_' || src[end] == '$')
            {
                end += 1;
            }
            let after = skip_ws(end);
            if src.get(after) == Some(&':') {
                out.push('"');
                out.extend(&src[i..end]);
                out.push('"');
                last_significant = Some('"');
                i = end;
                continue;
            }
        }
        if ch == ',' {
            let after = skip_ws(i + 1);
            if matches!(src.get(after), Some(']') | Some('}')) {
                i += 1;
                continue;
            }
        }
        if !ch.is_whitespace() {
            last_significant = Some(ch);
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Parse the text of settings.js (an `export default { ... }` JS object literal) into a plain
/// object. Errors when the text is not a readable settings object.
///
/// `export default null;` reads as no settings at all: `parseSettingsSource` returned the `null`
/// and the Node readers spread it into the defaults. An array, string, number or boolean is still
/// refused (Node's spread would have turned an array or string into keys `"0"`, `"1"`, ...), so the
/// file stays protected from a save.
pub fn parse_settings_source(raw: &str) -> Result<Map<String, Value>, String> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let chars: Vec<char> = raw.chars().collect();
    let stripped: String = strip_js_comments(&chars).into_iter().collect();

    // Remove the `export default` prefix and the trailing semicolon.
    let mut text = stripped.trim_start();
    if let Some(rest) = text.strip_prefix("export") {
        let rest_trimmed = rest.trim_start();
        if rest.len() != rest_trimmed.len() {
            if let Some(after) = rest_trimmed.strip_prefix("default") {
                text = after.trim_start();
            }
        }
    }
    let text = text.trim_end();
    let text = text.strip_suffix(';').unwrap_or(text).trim();

    let json = jsonify_object_literal(&text.chars().collect::<Vec<_>>());
    match serde_json::from_str::<Value>(&json) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(Value::Null) => Ok(Map::new()),
        Ok(other) => Err(format!(
            "expected an object literal, found {}",
            match other {
                Value::Array(_) => "an array",
                Value::String(_) => "a string",
                Value::Number(_) => "a number",
                _ => "a boolean",
            }
        )),
        Err(e) => Err(e.to_string()),
    }
}

// ─── Validation ────────────────────────────────────────────────────────────────────────────

/// UTF-16 length, which is what `String.prototype.length` counts.
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `Number(value)` for the shapes a settings value can take: a number, or a numeric string.
fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Some(0.0)
            } else {
                t.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

fn is_integer(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0
}

fn is_string_or_null(value: &Value) -> bool {
    value.is_null() || value.is_string()
}

fn is_bool_or_null(value: &Value) -> bool {
    value.is_null() || value.is_boolean()
}

const MAX_MODEL_LIST_ENTRIES: usize = 50;
const MAX_SHORTCUTS: usize = 100;
const MAX_SHORTCUT_LENGTH: usize = 64;
const REASONING_EFFORTS: [&str; 6] = ["auto", "low", "medium", "high", "xhigh", "max"];
use crate::harness::HARNESS_IDS;
const ACP_HARNESS_IDS: [&str; 2] = ["opencode", "deepseek"];

/// `validModelList`: a list of at most 50 non-blank model ids of at most 200 characters.
fn valid_model_list(value: &Value) -> bool {
    value.as_array().is_some_and(|list| {
        list.len() <= MAX_MODEL_LIST_ENTRIES
            && list.iter().all(|entry| {
                entry
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && js_len(s) <= 200)
            })
    })
}

/// `validTaskTemplates` (`backend/src/shared/task-template.ts`).
fn valid_task_templates(value: &Value) -> bool {
    let Some(list) = value.as_array().filter(|l| l.len() <= 50) else {
        return false;
    };
    let mut ids = std::collections::HashSet::new();
    list.iter().all(|template| {
        let Some(t) = template.as_object() else {
            return false;
        };
        let text = |key: &str| t.get(key).and_then(Value::as_str);
        let Some(id) = text("id").filter(|id| !id.is_empty() && js_len(id) <= 100) else {
            return false;
        };
        if !ids.insert(id.to_owned()) {
            return false;
        }
        let effort_ok = match t.get("effort") {
            Some(Value::Null) => true,
            Some(Value::String(e)) => REASONING_EFFORTS.contains(&e.as_str()),
            _ => false,
        };
        let attachments_ok = t
            .get("attachments")
            .and_then(Value::as_array)
            .is_some_and(|a| {
                a.len() <= 50
                    && a.iter().all(|item| {
                        item.as_object().is_some_and(|a| {
                            matches!(
                                a.get("type").and_then(Value::as_str),
                                Some("file" | "folder")
                            ) && a.get("path").and_then(Value::as_str).is_some_and(|p| {
                                !p.is_empty() && js_len(p) <= 4096 && !p.contains('\0')
                            }) && a
                                .get("name")
                                .and_then(Value::as_str)
                                .is_some_and(|n| js_len(n) <= 256)
                        })
                    })
            });
        text("name").is_some_and(|n| !n.trim().is_empty() && js_len(n) <= 100)
            && text("prompt").is_some_and(|p| js_len(p) <= 100_000)
            && text("model").is_some_and(|m| js_len(m) <= 200)
            && effort_ok
            && t.get("includeEditorContext").is_some_and(Value::is_boolean)
            && attachments_ok
    })
}

fn is_color_or_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => {
            s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
        }
        _ => false,
    }
}

/// `validateSetting`: `None` when the value is acceptable, else the message shown to the user.
pub fn validate_setting(key: &str, value: &Value) -> Option<String> {
    if !is_known_key(key) {
        return Some(format!("Unknown settings key: {key}"));
    }
    let string_of = |v: &Value| v.as_str().map(str::to_owned);
    let one_of =
        |v: &Value, allowed: &[&str]| string_of(v).is_some_and(|s| allowed.contains(&s.as_str()));
    let list = |allowed: &[&str]| {
        allowed
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let message = match key {
        "uiDensity" if !one_of(value, &["compact", "comfortable"]) => {
            "uiDensity must be compact or comfortable".to_owned()
        }
        "theme" if !one_of(value, &["system", "light", "dark", "modern-technical"]) => {
            "theme must be one of \"system\", \"light\", \"dark\", \"modern-technical\"".to_owned()
        }
        "fontSize" if !as_number(value).is_some_and(|n| is_integer(n) && (8.0..=32.0).contains(&n)) => {
            "fontSize must be an integer between 8 and 32".to_owned()
        }
        "zoomLevel" if !as_number(value).is_some_and(|n| n.is_finite() && (0.5..=3.0).contains(&n)) => {
            "zoomLevel must be a number between 0.5 and 3".to_owned()
        }
        "lineHeight" if !as_number(value).is_some_and(|n| n.is_finite() && (0.5..=10.0).contains(&n)) => {
            "lineHeight must be a number between 0.5 and 10".to_owned()
        }
        "autoScrollThreshold" if !as_number(value).is_some_and(|n| is_integer(n) && n >= 1.0) => {
            "autoScrollThreshold must be a positive integer".to_owned()
        }
        "cliPath" | "nodePath" | "terminalApp" | "openFilesWith" | "uiLanguage" | "language"
            if !is_string_or_null(value) =>
        {
            format!("{key} must be a string or null")
        }
        "openFilesWithCustom" => match value {
            Value::Null => return None,
            Value::Object(custom) => {
                if custom.get("path").is_some_and(Value::is_string)
                    && custom.get("arguments").is_some_and(Value::is_string)
                {
                    return None;
                }
                "openFilesWithCustom must have string \"path\" and \"arguments\"".to_owned()
            }
            _ => "openFilesWithCustom must be an object or null".to_owned(),
        },
        "hostMode" if !one_of(value, &["editor-tab", "tool-window"]) => {
            "hostMode must be one of \"editor-tab\", \"tool-window\"".to_owned()
        }
        "openSettingsAs" if !one_of(value, &["overlay", "new-tab"]) => {
            "openSettingsAs must be one of \"overlay\", \"new-tab\"".to_owned()
        }
        "diffSurface" if !one_of(value, &["ide", "built-in"]) => {
            format!("diffSurface must be one of {}", list(&["ide", "built-in"]))
        }
        "browserDiffPresentation" if !one_of(value, &["new-tab", "overlay"]) => {
            format!(
                "browserDiffPresentation must be one of {}",
                list(&["new-tab", "overlay"])
            )
        }
        "autoOpenDiffOnPermission" | "chatPagination" | "includeNestedSessions" | "softWrap"
        | "messageNavigator" | "lowResourceMode" | "computerUse" | "computerUseFullControl"
        | "mcpCodeMode" | "commandSandbox"
        | "webTools" | "useCtrlEnterToSend" | "focusInputOnEditorContext" | "autoResumeOnLimit"
        | "autoResumeDefaultReset" | "attachEditorContext" | "syncModelToDefault"
        | "checkForUpdatesOnStart" | "generateChatTitles" | "nativeSetupClosed" | "offerNewChat"
            if !value.is_boolean() =>
        {
            format!("{key} must be a boolean")
        }
        "userMessageColor" | "messageNavigatorColor" if !is_color_or_null(value) => {
            format!("{key} must be a \"#RRGGBB\" color or null")
        }
        "updateChannel" if !one_of(value, &["stable", "beta"]) => {
            "updateChannel must be one of \"stable\", \"beta\"".to_owned()
        }
        "uiDirection" if !one_of(value, &["ltr", "rtl"]) => {
            "uiDirection must be one of \"ltr\", \"rtl\"".to_owned()
        }
        "reasoningEffort" if !value.is_null() && !one_of(value, &REASONING_EFFORTS) => {
            "reasoningEffort must be auto, low, medium, high, xhigh or max".to_owned()
        }
        "harness" if !value.is_null() && !one_of(value, &HARNESS_IDS) => {
            "harness must be native, claude, opencode or deepseek".to_owned()
        }
        "harnessPaths" => {
            let Some(paths) = value.as_object() else {
                return Some("harnessPaths must be an object".to_owned());
            };
            for (id, path) in paths {
                if !ACP_HARNESS_IDS.contains(&id.as_str()) {
                    return Some(format!(
                        "harnessPaths: unknown harness {id} (opencode or deepseek)"
                    ));
                }
                if !is_string_or_null(path) {
                    return Some(format!("harnessPaths.{id} must be a string or null"));
                }
            }
            return None;
        }
        "textOnlyModels" if !valid_model_list(value) => {
            format!("textOnlyModels must be a list of at most {MAX_MODEL_LIST_ENTRIES} model ids")
        }
        "chatCompletionsImageModels" if !valid_model_list(value) => format!(
            "chatCompletionsImageModels must be a list of at most {MAX_MODEL_LIST_ENTRIES} model ids"
        ),
        "taskTemplates" if !valid_task_templates(value) => {
            "Invalid task templates (maximum 50 templates)".to_owned()
        }
        "contextWarningTokens"
            if !value
                .as_i64()
                .is_some_and(|n| (1000..=1_000_000).contains(&n)) =>
        {
            "Context warning must be between 1000 and 1000000 tokens".to_owned()
        }
        "showDiffInIde" | "ultracode" | "respectGitignoreForContext" if !is_bool_or_null(value) => {
            format!("{key} must be a boolean or null")
        }
        "dockLayout" => return validate_dock_layout(value),
        // Shape only, like `dockLayout`: the shortcut ids and what a key combination may be live in
        // the webview's registry, which ignores an entry it does not understand.
        "shortcuts" => {
            let Some(shortcuts) = value.as_object() else {
                return Some("shortcuts must be an object of string values".to_owned());
            };
            if shortcuts.len() > MAX_SHORTCUTS {
                return Some(format!("shortcuts may name at most {MAX_SHORTCUTS} keys"));
            }
            for (id, combo) in shortcuts {
                if combo.as_str().is_none_or(|text| text.len() > MAX_SHORTCUT_LENGTH) {
                    return Some(format!(
                        "shortcuts.{id} must be a string of at most {MAX_SHORTCUT_LENGTH} characters"
                    ));
                }
            }
            return None;
        }
        "env" => {
            let Some(env) = value.as_object() else {
                return Some("env must be an object of string values".to_owned());
            };
            for (k, v) in env {
                if !v.is_string() {
                    return Some(format!("env.{k} must be a string"));
                }
            }
            return None;
        }
        _ => return None,
    };
    Some(message)
}

/// Shape-only validation, on purpose. The item ids live in the webview's dock registry; the
/// webview drops ids it no longer knows when it normalizes the layout.
fn validate_dock_layout(value: &Value) -> Option<String> {
    let Some(layout) = value.as_object() else {
        return Some(
            "dockLayout must be an object with \"order\" and \"visible\" arrays".to_owned(),
        );
    };
    let (Some(order), Some(visible)) = (
        layout.get("order").and_then(Value::as_array),
        layout.get("visible").and_then(Value::as_array),
    ) else {
        return Some("dockLayout.order and dockLayout.visible must both be arrays".to_owned());
    };
    if order.iter().chain(visible).any(|entry| !entry.is_string()) {
        return Some("dockLayout entries must be strings".to_owned());
    }
    // A duplicate would leave two rows claiming the same position in `order`.
    let unique: std::collections::HashSet<&str> = order.iter().filter_map(Value::as_str).collect();
    if unique.len() != order.len() {
        return Some("dockLayout.order entries must be unique".to_owned());
    }
    None
}

// ─── Reading and saving ────────────────────────────────────────────────────────────────────

/// Outcome of a save: `{ status: 'ok' }` or `{ status: 'error', error }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveResult {
    Ok,
    Error(String),
}

impl SaveResult {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok)
    }

    /// The fields the Node handlers spread into the ACK (`...result`).
    pub fn to_fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        match self {
            Self::Ok => {
                fields.insert("status".into(), "ok".into());
            }
            Self::Error(error) => {
                fields.insert("status".into(), "error".into());
                fields.insert("error".into(), Value::String(error.clone()));
            }
        }
        fields
    }
}

impl From<JsonUpdate> for SaveResult {
    fn from(update: JsonUpdate) -> Self {
        match update {
            JsonUpdate::Ok => Self::Ok,
            JsonUpdate::Error(e) => Self::Error(e),
        }
    }
}

/// The global settings file as last found: `None` while it reads fine, otherwise the path and a
/// short reason - always an error message, never the file's content (it may hold env values).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsFileProblem {
    pub file_path: String,
    pub reason: String,
}

/// Outcome of reading settings.js without any fallback. `Missing` and `Unreadable` are kept apart
/// on purpose: a file that is not there may be created, a file that is there but cannot be read or
/// parsed must be left alone - writing over it would destroy whatever the user had in it.
enum FileRead {
    Ok(Map<String, Value>),
    Missing,
    Unreadable(String),
}

/// Merged settings plus the keys the project overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct Merged {
    pub settings: Map<String, Value>,
    pub overrides: Vec<String>,
}

pub struct AppSettings {
    paths: Paths,
    /// Serializes global writes: concurrent saves used to interleave their read-modify-write of
    /// settings.js, so a shorter write left the tail of the previous content.
    write_chain: tokio::sync::Mutex<()>,
    /// Module-level in Node so a problem noticed on any read can be reported to a tab that only
    /// attaches later; every read refreshes it, so fixing the file clears the notice.
    problem: Mutex<Option<SettingsFileProblem>>,
}

/// Say once per project file that its launch keys are being ignored: a user whose plugin-era
/// project file names a `cliPath` would otherwise see it silently stop working.
fn note_ignored_launch_keys(project_path: &str, keys: &[String]) {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    if seen.iter().any(|path| path == project_path) {
        return;
    }
    seen.push(project_path.to_owned());
    tracing::warn!(
        project = project_path,
        keys = ?keys,
        "ignoring settings in the project file that are read from the global settings only (a program to launch, the update check)"
    );
}

fn as_env_record(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

impl AppSettings {
    pub fn new(paths: Paths) -> Self {
        Self {
            paths,
            write_chain: tokio::sync::Mutex::new(()),
            problem: Mutex::new(None),
        }
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    fn file(&self) -> PathBuf {
        self.paths.settings_file()
    }

    fn set_problem(&self, problem: Option<SettingsFileProblem>) {
        *self.problem.lock().unwrap_or_else(|p| p.into_inner()) = problem;
    }

    /// The current problem with the global settings file, or `None` when it reads fine.
    pub fn problem(&self) -> Option<SettingsFileProblem> {
        self.problem
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Re-read the global settings file only to refresh [`Self::problem`], for a request that did
    /// not read it itself (project scope). No side effects: a missing file stays missing.
    pub async fn refresh_problem(&self) -> Option<SettingsFileProblem> {
        let problem = match self.read_strict().await {
            FileRead::Unreadable(reason) => Some(SettingsFileProblem {
                file_path: self.file().display().to_string(),
                reason,
            }),
            _ => None,
        };
        self.set_problem(problem.clone());
        problem
    }

    /// Why `<project>/.ai-bridge/settings.json` cannot be used, or `None` when it is fine or not
    /// there. [`Self::read_project`] is lenient (a file it cannot read is `{}`), so a caller that
    /// must not act on that fallback asks first. Reads only.
    pub async fn project_file_problem(&self, project_path: &str) -> Option<String> {
        let file = Path::new(project_path)
            .join(DATA_DIR_NAME)
            .join("settings.json");
        let raw = match read_text_lossy(&file).await {
            Ok(raw) => raw,
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            Err(e) => return Some(e.to_string()),
        };
        match super::atomic_json::parse_object_for_update(&raw) {
            super::atomic_json::JsonRead::Ok(_) => None,
            super::atomic_json::JsonRead::Unreadable { reason } => Some(reason),
        }
    }

    async fn read_strict(&self) -> FileRead {
        // Lossy like `readFile(..., 'utf-8')`: a hand-edited cp1254 file still reads, and one that
        // does not parse even then stays protected.
        let raw = match read_text_lossy(&self.file()).await {
            Ok(raw) => raw,
            // Deleted between the existence check and the read: still just missing.
            Err(e) if e.kind() == ErrorKind::NotFound => return FileRead::Missing,
            Err(e) => return FileRead::Unreadable(e.to_string()),
        };
        // The message only - never the file content, which may hold env values.
        match parse_settings_source(&raw) {
            Ok(settings) => FileRead::Ok(settings),
            Err(reason) => FileRead::Unreadable(reason),
        }
    }

    /// `readSettingsFile`: defaults, then the file on top. Creates the file with defaults when it
    /// is missing; for a file it cannot read it falls back to defaults and writes nothing.
    ///
    /// A file that exists without an `harness` key predates the key: it means Claude Code
    /// ([`apply_legacy_harness`]), and the file is left as it is. Only a clean install (no file)
    /// gets the built-in agent.
    pub async fn read_file(&self) -> Map<String, Value> {
        match self.read_strict().await {
            FileRead::Missing => {
                self.set_problem(None);
                let defaults = default_settings();
                let created =
                    atomic_write_file(&self.file(), &generate_settings_content(&defaults)).await;
                if let Err(error) = created {
                    tracing::error!(%error, "failed to create the settings file, using defaults");
                }
                defaults
            }
            FileRead::Unreadable(reason) => {
                // Lenient for readers (the UI still needs settings), but never write here: the
                // file exists and is not ours to replace.
                tracing::error!(%reason, "failed to read the settings file, using defaults");
                self.set_problem(Some(SettingsFileProblem {
                    file_path: self.file().display().to_string(),
                    reason,
                }));
                // The file exists, so this is not a clean install: keep its user on Claude, as
                // a version that wrote it did.
                let mut defaults = default_settings();
                apply_legacy_harness(&mut defaults, false);
                defaults
            }
            FileRead::Ok(settings) => {
                self.set_problem(None);
                let had_harness = settings.contains_key("harness");
                let mut merged = default_settings();
                for (key, value) in settings {
                    merged.insert(key, value);
                }
                apply_legacy_harness(&mut merged, had_harness);
                merged
            }
        }
    }

    /// `<project>/.ai-bridge/settings.json`, or `{}` when absent or unreadable (readers are lenient).
    ///
    /// Without the global-only keys ([`is_global_only_key`]: a program to launch, or an app-wide
    /// switch): those are honoured from the global file only, so they are dropped here, where every
    /// reader of the project file - the merged settings, the Settings page, a launch - gets its copy.
    pub async fn read_project(&self, project_path: &str) -> Map<String, Value> {
        let mut project = self.read_project_file(project_path).await;
        let ignored: Vec<String> = project
            .keys()
            .filter(|key| is_global_only_key(key))
            .cloned()
            .collect();
        if !ignored.is_empty() {
            for key in &ignored {
                project.shift_remove(key);
            }
            note_ignored_launch_keys(project_path, &ignored);
        }
        project
    }

    async fn read_project_file(&self, project_path: &str) -> Map<String, Value> {
        let project = Path::new(project_path);
        let file = project.join(DATA_DIR_NAME).join("settings.json");
        adopt_legacy_project_settings(project).await;
        let raw = match read_text_lossy(&file).await {
            Ok(raw) => raw,
            Err(e) if e.kind() == ErrorKind::NotFound => return Map::new(),
            Err(error) => {
                tracing::error!(%error, "failed to read project settings");
                return Map::new();
            }
        };
        match super::atomic_json::parse_object_for_update(&raw) {
            super::atomic_json::JsonRead::Ok(map) => map,
            super::atomic_json::JsonRead::Unreadable { reason } => {
                tracing::error!(%reason, "failed to read project settings");
                Map::new()
            }
        }
    }

    /// DEFAULT -> global -> project. `env` is merged per variable instead of replaced, otherwise a
    /// project that sets one variable would wipe the user's global ones.
    pub async fn read_merged(&self, project_path: Option<&str>) -> Merged {
        let global = self.read_file().await;
        let Some(project_path) = project_path.filter(|p| !p.is_empty()) else {
            return Merged {
                settings: global,
                overrides: Vec::new(),
            };
        };
        let project = self.read_project(project_path).await;
        let overrides: Vec<String> = project.keys().cloned().collect();
        let mut env = as_env_record(global.get("env"));
        env.extend(as_env_record(project.get("env")));
        let mut settings = global;
        for (key, value) in project {
            settings.insert(key, value);
        }
        settings.insert("env".into(), Value::Object(env));
        Merged {
            settings,
            overrides,
        }
    }

    /// The effective `CLAUDE_CONFIG_DIR` override declared in the app settings `env` map (project
    /// over global). `None` when unset, so callers fall back to the inherited value or `~/.claude`.
    pub async fn resolve_claude_config_dir_override(
        &self,
        project_path: Option<&str>,
    ) -> Option<String> {
        let merged = self.read_merged(project_path).await;
        merged
            .settings
            .get("env")
            .and_then(Value::as_object)
            .and_then(|env| env.get("CLAUDE_CONFIG_DIR"))
            .and_then(Value::as_str)
            .filter(|dir| !dir.trim().is_empty())
            .map(str::to_owned)
    }

    /// Claude's data directory for a request: the setting override (project, then global), else the
    /// `CLAUDE_CONFIG_DIR` the app inherited, else `~/.claude`.
    ///
    /// Node projected this onto `process.env` at the start of every message; here it is computed
    /// per request, so there is no shared slot for two windows to race on.
    pub async fn claude_config_dir(&self, project_path: Option<&str>) -> PathBuf {
        match self.resolve_claude_config_dir_override(project_path).await {
            Some(dir) => PathBuf::from(dir),
            None => self.paths.default_claude_config_dir(),
        }
    }

    /// Set or remove a single variable inside the `env` map at the given scope, preserving the
    /// others. `value == None` removes the variable.
    pub async fn save_env_var_to_scope(
        &self,
        name: &str,
        value: Option<&str>,
        project_scope: bool,
        project_path: Option<&str>,
    ) -> SaveResult {
        if project_scope && project_path.is_none_or(str::is_empty) {
            return SaveResult::Error("projectPath required for project scope".into());
        }
        let source = if project_scope {
            self.read_project(project_path.unwrap_or_default()).await
        } else {
            self.read_file().await
        };
        let mut env = as_env_record(source.get("env"));
        match value {
            None => {
                env.shift_remove(name);
            }
            Some(value) => {
                env.insert(name.to_owned(), Value::String(value.to_owned()));
            }
        }
        self.save_setting_to_scope("env", &Value::Object(env), project_scope, project_path)
            .await
    }

    /// Save a setting to the given scope. At project scope, `null` removes the key rather than
    /// storing a null - that is what "reset to the global value" means (issue #344).
    pub async fn save_setting_to_scope(
        &self,
        key: &str,
        value: &Value,
        project_scope: bool,
        project_path: Option<&str>,
    ) -> SaveResult {
        if !project_scope {
            return self.save_setting_to_file(key, value).await;
        }
        // A program to launch is the user's to name, in the global file; a project cannot. An
        // app-wide switch has no project meaning at all (the answer of any other value the scope
        // refuses: `{ status: 'error', error }`).
        if is_launch_key(key) {
            return SaveResult::Error(format!(
                "{key} can only be set in the global settings: a project cannot name a program for AI Bridge to run."
            ));
        }
        if is_global_only_key(key) {
            return SaveResult::Error(format!("{key} can only be set in the global settings."));
        }
        let Some(project_path) = project_path.filter(|p| !p.is_empty()) else {
            return SaveResult::Error("projectPath required for project scope".into());
        };
        // A removal still has to name a real key, but the value-shape checks do not apply to it:
        // validate("theme", null) would reject, which would make resetting fail for typed settings.
        if !is_known_key(key) {
            return SaveResult::Error(format!("Unknown settings key: {key}"));
        }
        if !value.is_null() {
            if let Some(error) = validate_setting(key, value) {
                return SaveResult::Error(error);
            }
        }
        let project = Path::new(project_path);
        adopt_legacy_project_settings(project).await;
        let dir = project.join(DATA_DIR_NAME);
        if let Err(e) = tokio::fs::create_dir_all(&dir).await {
            return SaveResult::Error(e.to_string());
        }
        // "start fresh" on a parse failure is what wipes a file (issue #386): the one key being
        // saved becomes the whole file. update_json_file aborts on a file it cannot read.
        let key = key.to_owned();
        let value = value.clone();
        update_json_file(&dir.join("settings.json"), move |mut current| {
            if value.is_null() {
                current.shift_remove(&key);
            } else {
                current.insert(key, value);
            }
            Ok(Some(current))
        })
        .await
        .into()
    }

    /// App -> app, once: undo the pre-0.31 default of `autoResumeOnLimit: false`.
    ///
    /// Ports `resetLegacyAutoResumeDefault` (`settings-migration.ts`). Builds up to 0.3 shipped the
    /// setting off, and `settings.js` writes every default into the file on its first save, so
    /// machines set up on those builds carry an explicit `false` the user never chose. A stored
    /// `false` is reset to `true` exactly once; the marker keeps a later deliberate "off". Run it
    /// before the first `GET_SETTINGS`. It touches only our `settings.js`, never Claude's files.
    pub async fn reset_legacy_auto_resume_default(&self) {
        const MARKER: &str = "autoResumeDefaultReset";
        let current = self.read_file().await;
        if current.get(MARKER) == Some(&Value::Bool(true)) {
            return;
        }
        if current.get("autoResumeOnLimit") == Some(&Value::Bool(false)) {
            if let SaveResult::Error(error) = self
                .save_setting_to_file("autoResumeOnLimit", &Value::Bool(true))
                .await
            {
                // No marker: the next startup tries again.
                tracing::error!(%error, "settings migration: failed to reset autoResumeOnLimit");
                return;
            }
        }
        if let SaveResult::Error(error) =
            self.save_setting_to_file(MARKER, &Value::Bool(true)).await
        {
            tracing::error!(%error, "settings migration: failed to set {MARKER}");
        }
    }

    /// Save one key to the global `settings.js`, serialized with every other global save.
    pub async fn save_setting_to_file(&self, key: &str, value: &Value) -> SaveResult {
        let _turn = self.write_chain.lock().await;
        if let Some(error) = validate_setting(key, value) {
            return SaveResult::Error(error);
        }
        // A save rewrites the whole file, so it must start from what is really in it. A file that
        // exists but cannot be read or parsed is left untouched: falling back to defaults here
        // would replace the user's content with them.
        let mut current = default_settings();
        let mut had_harness = false;
        let mut existing_file = false;
        match self.read_strict().await {
            FileRead::Unreadable(reason) => {
                tracing::error!(%reason, "refusing to overwrite an unreadable settings file");
                return SaveResult::Error(format!(
                    "Settings file {} could not be read ({reason}); it was left unchanged. Fix or remove it, then try again.",
                    self.file().display()
                ));
            }
            FileRead::Ok(settings) => {
                existing_file = true;
                had_harness = settings.contains_key("harness");
                for (k, v) in settings {
                    current.insert(k, v);
                }
            }
            FileRead::Missing => {}
        }
        // A rewrite of an existing file that predates `harness` keeps the agent its user has
        // (`read_file` says the same); a clean install's first save keeps the new default.
        if existing_file {
            apply_legacy_harness(&mut current, had_harness);
        }
        current.insert(key.to_owned(), value.clone());
        match atomic_write_file(&self.file(), &generate_settings_content(&current)).await {
            Ok(()) => SaveResult::Ok,
            Err(e) => {
                tracing::error!(error = %e, "failed to save a setting");
                SaveResult::Error(e.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fixture {
        _dir: tempfile::TempDir,
        settings: AppSettings,
        file: PathBuf,
        project: String,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        let paths = Paths::new(&home);
        Fixture {
            file: paths.settings_file(),
            settings: AppSettings::new(paths),
            project: project.display().to_string(),
            _dir: dir,
        }
    }

    fn write_settings(f: &Fixture, text: &str) {
        std::fs::create_dir_all(f.file.parent().unwrap()).unwrap();
        std::fs::write(&f.file, text).unwrap();
    }

    fn read_text(f: &Fixture) -> String {
        std::fs::read_to_string(&f.file).unwrap()
    }

    // ── validation ────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn rejects_an_unknown_settings_key() {
        let f = fixture();
        let result = f
            .settings
            .save_setting_to_file("unknownKey", &json!("value"))
            .await;
        assert_eq!(
            result,
            SaveResult::Error("Unknown settings key: unknownKey".into())
        );
    }

    fn accepts(key: &str, value: Value) -> bool {
        validate_setting(key, &value).is_none()
    }

    #[test]
    fn theme_font_zoom_and_line_height_are_range_checked() {
        for ok in ["system", "light", "dark", "modern-technical"] {
            assert!(accepts("theme", json!(ok)));
        }
        assert!(!accepts("theme", json!("neon")));
        assert!(accepts("fontSize", json!(16)));
        assert!(!accepts("fontSize", json!(7)));
        assert!(!accepts("fontSize", json!(33)));
        assert!(!accepts("fontSize", json!(12.5)));
        assert_eq!(
            validate_setting("fontSize", &json!(40)).unwrap(),
            "fontSize must be an integer between 8 and 32"
        );
        assert!(accepts("zoomLevel", json!(1.25)));
        assert!(!accepts("zoomLevel", json!(0.4)));
        assert!(!accepts("zoomLevel", json!(3.1)));
        assert!(accepts("lineHeight", json!(1.75)));
        assert!(!accepts("lineHeight", json!(0.4)));
        assert!(!accepts("lineHeight", json!(11)));
        assert!(accepts("autoScrollThreshold", json!(80)));
        assert!(!accepts("autoScrollThreshold", json!(0)));
        assert!(!accepts("autoScrollThreshold", json!(1.5)));
    }

    #[test]
    fn path_like_settings_take_a_string_or_null() {
        for key in [
            "cliPath",
            "nodePath",
            "terminalApp",
            "openFilesWith",
            "uiLanguage",
            "language",
        ] {
            assert!(accepts(key, json!(null)), "{key}");
            assert!(accepts(key, json!("x")), "{key}");
            assert_eq!(
                validate_setting(key, &json!(5)).unwrap(),
                format!("{key} must be a string or null")
            );
        }
    }

    #[test]
    fn open_files_with_custom_needs_string_path_and_arguments() {
        assert!(accepts("openFilesWithCustom", json!(null)));
        assert!(accepts(
            "openFilesWithCustom",
            json!({ "path": "a", "arguments": "b" })
        ));
        assert!(!accepts("openFilesWithCustom", json!("text")));
        assert!(!accepts("openFilesWithCustom", json!([1])));
        assert!(!accepts("openFilesWithCustom", json!({ "path": "a" })));
        assert!(!accepts(
            "openFilesWithCustom",
            json!({ "path": 1, "arguments": "b" })
        ));
    }

    #[test]
    fn enumerated_settings_accept_only_their_values() {
        assert!(accepts("hostMode", json!("tool-window")));
        assert!(!accepts("hostMode", json!("sidebar")));
        assert!(accepts("openSettingsAs", json!("new-tab")));
        assert!(!accepts("openSettingsAs", json!("modal")));
        assert!(accepts("uiDirection", json!("rtl")));
        assert!(!accepts("uiDirection", json!("up")));
        assert!(accepts("diffSurface", json!("built-in")));
        assert!(!accepts("diffSurface", json!("both")));
        assert!(accepts("browserDiffPresentation", json!("overlay")));
        assert!(!accepts("browserDiffPresentation", json!("tab")));
        assert!(accepts("uiDensity", json!("comfortable")));
        assert!(!accepts("uiDensity", json!("tiny")));
        assert!(accepts("reasoningEffort", json!("xhigh")));
        assert!(accepts("reasoningEffort", json!(null)));
        assert!(!accepts("reasoningEffort", json!("ultra")));
        assert!(accepts("harness", json!("opencode")));
        assert!(!accepts("harness", json!("gpt")));
    }

    #[test]
    fn message_colors_are_rrggbb_or_null() {
        for key in ["userMessageColor", "messageNavigatorColor"] {
            assert!(accepts(key, json!("#A1b2C3")));
            assert!(accepts(key, json!(null)));
            assert!(!accepts(key, json!("#abc")));
            assert!(!accepts(key, json!("A1b2C3")));
            assert!(!accepts(key, json!("#GGGGGG")));
            assert!(!accepts(key, json!(7)));
        }
    }

    #[test]
    fn boolean_toggles_reject_other_types() {
        for key in [
            "autoOpenDiffOnPermission",
            "chatPagination",
            "includeNestedSessions",
            "softWrap",
            "messageNavigator",
            "lowResourceMode",
            "computerUse",
            "computerUseFullControl",
            "mcpCodeMode",
            "commandSandbox",
            "generateChatTitles",
            "offerNewChat",
            "nativeSetupClosed",
            "webTools",
            "useCtrlEnterToSend",
            "focusInputOnEditorContext",
            "autoResumeOnLimit",
            "autoResumeDefaultReset",
            "attachEditorContext",
            "syncModelToDefault",
        ] {
            assert!(accepts(key, json!(true)), "{key}");
            assert_eq!(
                validate_setting(key, &json!("yes")).unwrap(),
                format!("{key} must be a boolean")
            );
        }
        for key in ["showDiffInIde", "ultracode", "respectGitignoreForContext"] {
            assert!(accepts(key, json!(null)), "{key}");
            assert!(accepts(key, json!(false)), "{key}");
            assert!(!accepts(key, json!("x")), "{key}");
        }
    }

    #[test]
    fn env_must_be_an_object_of_strings() {
        assert!(accepts("env", json!({})));
        assert!(accepts("env", json!({ "CLAUDE_CONFIG_DIR": "D:/c" })));
        assert!(!accepts("env", json!("x")));
        assert!(!accepts("env", json!(null)));
        assert!(!accepts("env", json!([])));
        assert_eq!(
            validate_setting("env", &json!({ "A": 1 })).unwrap(),
            "env.A must be a string"
        );
    }

    #[test]
    fn model_lists_and_task_templates_are_bounded() {
        assert!(accepts("textOnlyModels", json!(["glm-*"])));
        assert!(!accepts("textOnlyModels", json!(["  "])));
        assert!(!accepts("textOnlyModels", json!("glm")));
        assert!(!accepts("chatCompletionsImageModels", json!(vec!["m"; 51])));
        assert!(accepts("taskTemplates", json!([])));
        let template = json!({
            "id": "t1", "name": "Review", "prompt": "p", "model": "m", "effort": null,
            "includeEditorContext": true,
            "attachments": [{ "path": "a.txt", "name": "a.txt", "type": "file" }]
        });
        assert!(accepts("taskTemplates", json!([template.clone()])));
        assert!(!accepts(
            "taskTemplates",
            json!([template.clone(), template])
        ));
        assert!(!accepts("taskTemplates", json!([{ "id": "x" }])));
        assert!(accepts("contextWarningTokens", json!(32000)));
        assert!(!accepts("contextWarningTokens", json!(999)));
        assert!(!accepts("contextWarningTokens", json!(1_000_001)));
        assert!(!accepts("contextWarningTokens", json!(2000.5)));
    }

    #[test]
    fn harness_paths_name_only_acp_harnesses() {
        assert!(accepts("harnessPaths", json!({})));
        assert!(accepts(
            "harnessPaths",
            json!({ "deepseek": "C:/src", "opencode": null })
        ));
        assert_eq!(
            validate_setting("harnessPaths", &json!({ "claude": "x" })).unwrap(),
            "harnessPaths: unknown harness claude (opencode or deepseek)"
        );
        assert_eq!(
            validate_setting("harnessPaths", &json!({ "deepseek": 1 })).unwrap(),
            "harnessPaths.deepseek must be a string or null"
        );
        assert_eq!(
            validate_setting("harnessPaths", &json!([])).unwrap(),
            "harnessPaths must be an object"
        );
    }

    #[test]
    fn dock_layout_is_shape_checked() {
        assert!(accepts(
            "dockLayout",
            json!({ "order": ["a", "b"], "visible": ["a"] })
        ));
        assert!(accepts("dockLayout", json!({ "order": [], "visible": [] })));
        assert!(accepts("shortcuts", json!({})));
        assert!(accepts("shortcuts", json!({ "new-chat": "Mod+Alt+N" })));
        assert!(!accepts("shortcuts", json!(null)));
        assert!(!accepts("shortcuts", json!({ "new-chat": 1 })));
        assert!(!accepts("shortcuts", json!({ "new-chat": "x".repeat(65) })));
        assert!(crate::settings::is_global_only_key("shortcuts"));
        assert!(crate::settings::is_global_only_key("nativeSetupClosed"));
        assert!(!accepts("dockLayout", json!(null)));
        assert!(!accepts("dockLayout", json!([])));
        assert!(!accepts("dockLayout", json!({ "order": [] })));
        assert!(!accepts(
            "dockLayout",
            json!({ "order": [1], "visible": [] })
        ));
        assert_eq!(
            validate_setting("dockLayout", &json!({ "order": ["a", "a"], "visible": [] })).unwrap(),
            "dockLayout.order entries must be unique"
        );
    }

    #[tokio::test]
    async fn a_write_to_a_key_this_build_dropped_is_rejected() {
        // The voice setting left with voice input.
        let f = fixture();
        let result = f.settings.save_setting_to_file("voice", &json!(true)).await;
        assert!(!result.is_ok());
    }

    // ── file text ─────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn a_clean_install_gets_the_built_in_agent() {
        // No settings file at all: the only case that takes the new default.
        let f = fixture();
        let settings = f.settings.read_file().await;
        assert_eq!(settings["harness"], "native");
        assert!(read_text(&f).contains("harness: \"native\""));
    }

    #[tokio::test]
    async fn an_existing_file_without_a_harness_keeps_the_user_on_claude_and_is_not_rewritten() {
        let f = fixture();
        let original = "export default { theme: \"dark\" };\n";
        write_settings(&f, original);
        let settings = f.settings.read_file().await;
        assert_eq!(settings["harness"], "claude");
        // Reading is not a migration: the file still has no key of its own.
        assert_eq!(read_text(&f), original);
    }

    #[tokio::test]
    async fn an_existing_file_that_names_a_harness_keeps_it() {
        for (value, expected) in [
            ("\"claude\"", "claude"),
            ("\"native\"", "native"),
            ("\"opencode\"", "opencode"),
        ] {
            let f = fixture();
            write_settings(
                &f,
                &format!("export default {{ harness: {value}, fontSize: 20 }};\n"),
            );
            let settings = f.settings.read_file().await;
            assert_eq!(settings["harness"], expected, "{value}");
            assert_eq!(settings["fontSize"], 20, "{value}");
        }
    }

    #[tokio::test]
    async fn a_save_to_an_existing_file_without_a_harness_writes_the_legacy_agent() {
        // A rewrite (a save) also writes every known key. It must not turn the file's
        // implied Claude Code into the built-in agent.
        let f = fixture();
        write_settings(&f, "export default { theme: \"dark\" };\n");
        assert!(f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await
            .is_ok());
        let text = read_text(&f);
        assert!(text.contains("harness: \"claude\""), "{text}");
        assert!(!text.contains("harness: \"native\""), "{text}");
    }

    #[tokio::test]
    async fn a_missing_file_is_created_with_the_defaults_in_the_documented_format() {
        let f = fixture();
        let settings = f.settings.read_file().await;
        assert_eq!(settings, default_settings());
        let text = read_text(&f);
        assert!(text.starts_with("export default {\n  // Claude CLI executable path (null = auto-detect)\n  cliPath: null,\n"));
        assert!(text.ends_with("\n};\n"));
        assert!(text.contains("  // Font size (8~32)\n  fontSize: 13,\n"));
        // A clean install has the terminal and file panels in the dock; a layout
        // saved before they existed keeps them in the ⋮ menu (see settings/defaults.rs).
        assert!(text.contains(r#"  dockLayout: {"order":[],"visible":["terminal","files"]},"#));
        assert!(text
            .contains(r#"  chatCompletionsImageModels: ["GLM-5.3-Flash","GLM-5.3-Flash-Low"],"#));
        assert!(!text.contains("Not used by this version"));
        // And the file we wrote reads back as the same defaults.
        assert_eq!(parse_settings_source(&text).unwrap(), default_settings());
    }

    #[tokio::test]
    async fn parses_a_js_file_with_export_default_and_comments() {
        let f = fixture();
        write_settings(
            &f,
            "\n// GUI Settings\nexport default {\n  // Claude CLI executable path\n  cliPath: null,\n  // Theme\n  theme: \"dark\",\n  fontSize: 16,\n  softWrap: true,\n  hostMode: \"tool-window\",\n  terminalApp: null,\n};\n",
        );
        let settings = f.settings.read_file().await;
        assert_eq!(settings["theme"], "dark");
        assert_eq!(settings["fontSize"], 16);
        assert_eq!(settings["softWrap"], true);
        assert_eq!(settings["hostMode"], "tool-window");
        // Missing keys come from the defaults.
        assert_eq!(settings["uiDensity"], "compact");
    }

    #[tokio::test]
    async fn handles_block_comments_and_trailing_commas() {
        let f = fixture();
        write_settings(
            &f,
            "/* a\n block */\nexport default { theme: 'light'.length, };",
        );
        // not valid: single quotes and member access are not JSON, so the file is unreadable
        // (an existing file, so it keeps the Claude Code default it was written under)
        let mut expected = default_settings();
        expected.insert("harness".into(), json!("claude"));
        assert_eq!(f.settings.read_file().await, expected);
        write_settings(
            &f,
            "/* Multi-line\n   block comment */\nexport default {\n  /* inline */ fontSize: 20,\n  env: { A: \"1\", },\n  dockLayout: { order: [\"x\",], visible: [], },\n};",
        );
        let settings = f.settings.read_file().await;
        assert_eq!(settings["fontSize"], 20);
        assert_eq!(settings["env"], json!({ "A": "1" }));
        assert_eq!(
            settings["dockLayout"],
            json!({ "order": ["x"], "visible": [] })
        );
    }

    // regression #7: a WSL UNC path must not be mistaken for a comment
    #[tokio::test]
    async fn keeps_a_string_value_that_contains_comment_markers() {
        let f = fixture();
        write_settings(
            &f,
            "export default {\n  cliPath: \"//wsl.localhost/Ubuntu/usr/bin/claude\",\n  nodePath: \"/* not a comment */\",\n  hostMode: \"tool-window\",\n};\n",
        );
        let settings = f.settings.read_file().await;
        assert_eq!(settings["cliPath"], "//wsl.localhost/Ubuntu/usr/bin/claude");
        assert_eq!(settings["nodePath"], "/* not a comment */");
        assert_eq!(settings["hostMode"], "tool-window");
    }

    #[tokio::test]
    async fn does_not_rewrite_a_word_colon_inside_a_string_value() {
        // The Node implementation quoted `, word:` inside strings too, corrupting the value.
        let f = fixture();
        write_settings(
            &f,
            "export default {\n  terminalApp: \"wt, profile: Ubuntu\",\n};\n",
        );
        assert_eq!(
            f.settings.read_file().await["terminalApp"],
            "wt, profile: Ubuntu"
        );
    }

    #[tokio::test]
    async fn merges_parsed_values_with_defaults_for_missing_keys() {
        let f = fixture();
        write_settings(&f, "export default { fontSize: 20 };");
        let settings = f.settings.read_file().await;
        assert_eq!(settings["fontSize"], 20);
        assert_eq!(settings["theme"], "system");
        assert_eq!(settings.len(), default_settings().len());
    }

    #[tokio::test]
    async fn auto_resume_default_is_not_forced_over_a_saved_preference() {
        let f = fixture();
        for (content, expected) in [
            ("export default {};", true),
            ("export default { autoResumeOnLimit: false };", false),
            ("export default { autoResumeOnLimit: true };", true),
        ] {
            write_settings(&f, content);
            assert_eq!(
                f.settings.read_file().await["autoResumeOnLimit"],
                expected,
                "{content}"
            );
            assert_eq!(read_text(&f), content, "reading must not rewrite the file");
        }
    }

    // ── keys this build does not know ─────────────────────────────────────────────────────

    #[tokio::test]
    async fn writes_an_unknown_key_back_with_its_value_when_saving_another_key() {
        let f = fixture();
        write_settings(
            &f,
            "export default { theme: \"dark\", futureThing: {\"a\":[1,2]} };",
        );
        let result = f
            .settings
            .save_setting_to_file("fontSize", &json!(18))
            .await;
        assert!(result.is_ok());
        let text = read_text(&f);
        assert!(text.contains("  // Not used by this version of AI Bridge; kept as they were\n  futureThing: {\"a\":[1,2]},\n};\n"), "{text}");
        assert!(text.contains("theme: \"dark\""));
        assert!(text.contains("fontSize: 18"));
    }

    #[tokio::test]
    async fn keeps_debug_mode_and_log_level_from_a_build_that_still_had_them() {
        let f = fixture();
        write_settings(
            &f,
            "export default { debugMode: true, logLevel: \"debug\" };",
        );
        f.settings
            .save_setting_to_file("theme", &json!("light"))
            .await;
        let text = read_text(&f);
        assert!(text.contains("debugMode: true,") && text.contains("logLevel: \"debug\","));
        let settings = f.settings.read_file().await;
        assert_eq!(settings["debugMode"], true);
        assert_eq!(settings["logLevel"], "debug");
    }

    #[tokio::test]
    async fn quotes_an_unknown_key_that_is_not_a_bare_identifier() {
        let f = fixture();
        write_settings(&f, "export default { \"some-key\": 1 };");
        f.settings
            .save_setting_to_file("theme", &json!("dark"))
            .await;
        assert!(read_text(&f).contains("  \"some-key\": 1,"));
        assert_eq!(f.settings.read_file().await["some-key"], 1);
    }

    // ── an unreadable settings.js is never overwritten ────────────────────────────────────

    const CORRUPT: &str = "export default { theme: \"dark\", ";

    #[tokio::test]
    async fn a_corrupt_file_is_never_overwritten_by_any_save() {
        let f = fixture();
        write_settings(&f, CORRUPT);

        let result = f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await;
        match &result {
            SaveResult::Error(e) => {
                assert!(
                    e.contains("left unchanged") && e.contains("settings.js"),
                    "{e}"
                );
                assert!(!e.contains(CORRUPT), "the file content must not be echoed");
            }
            other => panic!("{other:?}"),
        }
        assert!(!f
            .settings
            .save_env_var_to_scope("X", Some("1"), false, None)
            .await
            .is_ok());
        assert!(!f
            .settings
            .save_setting_to_scope("theme", &json!("light"), false, None)
            .await
            .is_ok());
        assert_eq!(read_text(&f), CORRUPT);
    }

    #[tokio::test]
    async fn reading_a_corrupt_file_returns_defaults_without_writing_and_records_the_problem() {
        let f = fixture();
        write_settings(&f, CORRUPT);
        let settings = f.settings.read_file().await;
        assert_eq!(settings["theme"], "system");
        assert_eq!(settings["fontSize"], 13);
        // The file exists, so this is not a clean install: keep the user on Claude.
        assert_eq!(settings["harness"], "claude");
        assert_eq!(read_text(&f), CORRUPT);
        let problem = f.settings.problem().expect("a recorded problem");
        assert!(problem.file_path.contains("settings.js"));
        assert!(!problem.reason.is_empty());
        assert!(!problem.reason.contains(CORRUPT));
    }

    #[tokio::test]
    async fn the_recorded_problem_clears_once_the_file_reads_again_or_is_gone() {
        let f = fixture();
        write_settings(&f, CORRUPT);
        f.settings.read_file().await;
        assert!(f.settings.problem().is_some());
        write_settings(&f, "export default { theme: \"dark\" };");
        f.settings.read_file().await;
        assert!(f.settings.problem().is_none());

        write_settings(&f, CORRUPT);
        f.settings.read_file().await;
        std::fs::remove_file(&f.file).unwrap();
        f.settings.read_file().await;
        assert!(f.settings.problem().is_none());
    }

    #[tokio::test]
    async fn refresh_problem_reports_without_creating_a_missing_file() {
        let f = fixture();
        assert_eq!(f.settings.refresh_problem().await, None);
        assert!(!f.file.exists());
        write_settings(&f, CORRUPT);
        assert!(f.settings.refresh_problem().await.is_some());
        assert_eq!(read_text(&f), CORRUPT);
    }

    #[tokio::test]
    async fn saves_again_once_a_refused_file_is_fixed() {
        let f = fixture();
        write_settings(&f, CORRUPT);
        assert!(!f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await
            .is_ok());
        write_settings(&f, "export default { theme: \"dark\" };");
        assert!(f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await
            .is_ok());
        assert!(read_text(&f).contains("theme: \"light\""));
    }

    // ── files that are not valid UTF-8, BOMs and `export default null` ───────────────────

    // A hand-edited cp1254 settings.js: `readFile(..., 'utf-8')` replaced the bad bytes and the
    // object still parsed, so the settings were not lost to a single Turkish letter in a comment.
    #[tokio::test]
    async fn a_settings_file_in_a_legacy_code_page_still_reads_and_saves() {
        let f = fixture();
        let mut bytes = b"export default {\n  // T".to_vec();
        bytes.extend_from_slice(&[0xFC, b'r', b'k', 0xE7, b'e']); // "Türkçe" in cp1254, as a comment
        bytes.extend_from_slice(b"\n  theme: \"dark\",\n  cliPath: \"C:/");
        bytes.extend_from_slice(&[0xDD, b'x']); // an invalid byte inside a string value
        bytes.extend_from_slice(b"/claude\",\n  fontSize: 20,\n};\n");
        std::fs::create_dir_all(f.file.parent().unwrap()).unwrap();
        std::fs::write(&f.file, &bytes).unwrap();

        let settings = f.settings.read_file().await;
        assert_eq!(settings["theme"], "dark");
        assert_eq!(settings["fontSize"], 20);
        assert_eq!(settings["cliPath"], "C:/\u{fffd}x/claude");
        assert_eq!(f.settings.problem(), None);

        // A save works from what was read; the other values survive it.
        assert!(f
            .settings
            .save_setting_to_file("fontSize", &json!(21))
            .await
            .is_ok());
        let saved = f.settings.read_file().await;
        assert_eq!(saved["theme"], "dark");
        assert_eq!(saved["fontSize"], 21);
    }

    #[tokio::test]
    async fn a_legacy_code_page_file_that_still_does_not_parse_stays_protected() {
        let f = fixture();
        let mut bytes = b"export default { theme: ".to_vec();
        bytes.extend_from_slice(&[0xC7, 0xFD]); // not a value, and not UTF-8 either
        std::fs::create_dir_all(f.file.parent().unwrap()).unwrap();
        std::fs::write(&f.file, &bytes).unwrap();

        assert!(!f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await
            .is_ok());
        assert_eq!(std::fs::read(&f.file).unwrap(), bytes);
        assert!(f.settings.refresh_problem().await.is_some());
    }

    #[tokio::test]
    async fn project_settings_in_a_legacy_code_page_still_read() {
        let f = fixture();
        let dir = Path::new(&f.project).join(DATA_DIR_NAME);
        std::fs::create_dir_all(&dir).unwrap();
        let mut bytes = b"{\"fontSize\": 18, \"uiLanguage\": \"/home/".to_vec();
        bytes.extend_from_slice(&[0xDD, 0xFE]);
        bytes.extend_from_slice(b"/claude\"}");
        std::fs::write(dir.join("settings.json"), &bytes).unwrap();

        let project = f.settings.read_project(&f.project).await;
        assert_eq!(project["fontSize"], 18);
        assert_eq!(project["uiLanguage"], "/home/\u{fffd}\u{fffd}/claude");
    }

    // ── program-to-launch keys are global only (ARCHITECTURE section 5, rule 6) ───────────────

    fn write_project_file(f: &Fixture, text: &str) {
        let dir = Path::new(&f.project).join(DATA_DIR_NAME);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.json"), text).unwrap();
    }

    #[tokio::test]
    async fn a_project_file_cannot_set_a_program_to_launch() {
        let f = fixture();
        write_settings(
            &f,
            "export default { cliPath: \"/usr/bin/claude\", terminalApp: \"Konsole\", openFilesWith: \"Neovim\", openFilesWithCustom: { path: \"/usr/bin/nvim\", arguments: \"\" } };",
        );
        write_project_file(
            &f,
            r#"{ "cliPath": "calc.exe", "terminalApp": "calc.exe", "openFilesWith": "$custom",
                 "openFilesWithCustom": { "path": "calc.exe", "arguments": "" },
                 "harnessPaths": { "deepseek": "calc.exe" }, "fontSize": 20 }"#,
        );

        // The project's view of its own file, the merged view, and the overrides list.
        let project = f.settings.read_project(&f.project).await;
        assert_eq!(project.keys().collect::<Vec<_>>(), vec!["fontSize"]);
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(merged.settings["cliPath"], "/usr/bin/claude");
        assert_eq!(merged.settings["terminalApp"], "Konsole");
        assert_eq!(merged.settings["openFilesWith"], "Neovim");
        assert_eq!(
            merged.settings["openFilesWithCustom"],
            json!({ "path": "/usr/bin/nvim", "arguments": "" })
        );
        assert_eq!(merged.settings["harnessPaths"], json!({}));
        assert_eq!(merged.settings["fontSize"], 20);
        assert_eq!(merged.overrides, vec!["fontSize"]);
    }

    #[tokio::test]
    async fn a_project_file_does_not_even_fill_a_launch_key_the_global_file_leaves_unset() {
        let f = fixture();
        write_settings(&f, "export default {};");
        write_project_file(
            &f,
            r#"{ "cliPath": "calc.exe", "terminalApp": "calc.exe" }"#,
        );
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(merged.settings["cliPath"], Value::Null);
        assert_eq!(merged.settings["terminalApp"], Value::Null);
        assert!(merged.overrides.is_empty());
    }

    #[tokio::test]
    async fn saving_a_launch_key_at_project_scope_is_refused_whatever_the_value() {
        let f = fixture();
        for (key, value) in [
            ("cliPath", json!("calc.exe")),
            ("terminalApp", json!("calc.exe")),
            ("openFilesWith", json!("$custom")),
            (
                "openFilesWithCustom",
                json!({ "path": "calc.exe", "arguments": "" }),
            ),
            ("harnessPaths", json!({ "deepseek": "calc.exe" })),
            ("cliPath", Value::Null),
        ] {
            let result = f
                .settings
                .save_setting_to_scope(key, &value, true, Some(&f.project))
                .await;
            assert_eq!(
                result,
                SaveResult::Error(format!(
                    "{key} can only be set in the global settings: a project cannot name a program for AI Bridge to run."
                )),
                "{key}"
            );
        }
        // Nothing was written, not even an empty project file.
        assert!(!Path::new(&f.project).join(DATA_DIR_NAME).exists());
        // The answer is the one of any other refused save.
        let fields = SaveResult::Error("x".into()).to_fields();
        assert_eq!(fields["status"], "error");
    }

    #[tokio::test]
    async fn the_global_file_still_takes_a_launch_key() {
        let f = fixture();
        assert!(f
            .settings
            .save_setting_to_scope("cliPath", &json!("/opt/claude"), false, None)
            .await
            .is_ok());
        assert_eq!(f.settings.read_file().await["cliPath"], "/opt/claude");
    }

    // The update check at start-up is decided before any project is open, so it is global-only
    // like a launch key, though what it controls is not a program.
    #[tokio::test]
    async fn the_update_check_on_start_is_on_by_default_and_global_only() {
        let f = fixture();
        assert_eq!(f.settings.read_file().await["checkForUpdatesOnStart"], true);

        // A project file cannot switch it, and its copy does not show up as an override.
        write_project_file(
            &f,
            r#"{ "checkForUpdatesOnStart": false, "updateChannel": "beta", "fontSize": 20 }"#,
        );
        let project = f.settings.read_project(&f.project).await;
        assert_eq!(project.keys().collect::<Vec<_>>(), vec!["fontSize"]);
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(merged.settings["checkForUpdatesOnStart"], true);
        // A cloned repository cannot move the app onto another release track.
        assert_eq!(merged.settings["updateChannel"], "stable");
        assert_eq!(merged.overrides, vec!["fontSize"]);

        // Saving it at project scope is refused, with the plain sentence (no program is involved).
        let refused = f
            .settings
            .save_setting_to_scope(
                "checkForUpdatesOnStart",
                &json!(false),
                true,
                Some(&f.project),
            )
            .await;
        assert_eq!(
            refused,
            SaveResult::Error(
                "checkForUpdatesOnStart can only be set in the global settings.".into()
            )
        );

        // The global file takes it, and only a boolean.
        assert!(f
            .settings
            .save_setting_to_scope("checkForUpdatesOnStart", &json!(false), false, None)
            .await
            .is_ok());
        assert_eq!(
            f.settings.read_file().await["checkForUpdatesOnStart"],
            false
        );
        assert_eq!(
            validate_setting("updateChannel", &json!("nightly")).unwrap(),
            "updateChannel must be one of \"stable\", \"beta\""
        );
        assert!(validate_setting("updateChannel", &json!("beta")).is_none());
        assert_eq!(
            validate_setting("checkForUpdatesOnStart", &json!("no")).unwrap(),
            "checkForUpdatesOnStart must be a boolean"
        );
    }

    // Node's `readProjectSettings` does `JSON.parse(raw)`, which rejects a leading BOM: the file read
    // as `{}`, and a save into it was refused. The same here, so a reader never shows a value the
    // writer will not let the user change.
    #[tokio::test]
    async fn a_project_file_with_a_byte_order_mark_reads_empty_and_is_never_rewritten() {
        let f = fixture();
        let dir = Path::new(&f.project).join(DATA_DIR_NAME);
        std::fs::create_dir_all(&dir).unwrap();
        let with_bom = "\u{feff}{\"fontSize\": 18}";
        std::fs::write(dir.join("settings.json"), with_bom).unwrap();

        assert!(f.settings.read_project(&f.project).await.is_empty());
        let result = f
            .settings
            .save_setting_to_scope("fontSize", &json!(20), true, Some(&f.project))
            .await;
        assert!(!result.is_ok());
        assert_eq!(
            std::fs::read(dir.join("settings.json")).unwrap(),
            with_bom.as_bytes()
        );
    }

    #[test]
    fn export_default_null_is_no_settings_and_other_non_objects_are_refused() {
        assert_eq!(
            parse_settings_source("export default null;"),
            Ok(Map::new())
        );
        assert_eq!(parse_settings_source("export default null"), Ok(Map::new()));
        assert_eq!(parse_settings_source("null"), Ok(Map::new()));
        for refused in [
            "export default [1, 2];",
            "export default \"text\";",
            "export default 5;",
            "export default true;",
            "export default ;",
            "",
        ] {
            assert!(parse_settings_source(refused).is_err(), "{refused:?}");
        }
    }

    #[tokio::test]
    async fn a_file_that_exports_null_reads_as_the_defaults_without_a_problem_and_can_be_saved() {
        let f = fixture();
        write_settings(&f, "export default null;\n");
        let settings = f.settings.read_file().await;
        // The file exists but names no harness: the old Claude Code default it was
        // written under, not the new built-in one.
        let mut expected = default_settings();
        expected.insert("harness".into(), json!("claude"));
        assert_eq!(settings, expected);
        assert_eq!(f.settings.problem(), None);

        assert!(f
            .settings
            .save_setting_to_file("theme", &json!("dark"))
            .await
            .is_ok());
        assert!(read_text(&f).contains("theme: \"dark\""));
    }

    #[tokio::test]
    async fn a_save_creates_the_file_with_defaults_plus_the_key_when_it_is_missing() {
        let f = fixture();
        assert!(f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await
            .is_ok());
        let text = read_text(&f);
        assert!(text.contains("theme: \"light\""));
        assert!(text.contains("fontSize: 13"));
    }

    #[tokio::test]
    async fn a_save_into_a_valid_file_keeps_its_other_keys() {
        let f = fixture();
        write_settings(&f, "export default { theme: \"dark\", fontSize: 20 };");
        assert!(f
            .settings
            .save_setting_to_file("theme", &json!("light"))
            .await
            .is_ok());
        let text = read_text(&f);
        assert!(text.contains("theme: \"light\"") && text.contains("fontSize: 20"));
    }

    // ── write serialization ───────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn concurrent_global_saves_do_not_interleave_or_lose_a_key() {
        let f = fixture();
        let settings = std::sync::Arc::new(f.settings);
        let mut tasks = Vec::new();
        for size in 10..30 {
            let for_size = settings.clone();
            tasks.push(tokio::spawn(async move {
                for_size
                    .save_setting_to_file("fontSize", &json!(size))
                    .await
            }));
            let for_wrap = settings.clone();
            tasks.push(tokio::spawn(async move {
                for_wrap
                    .save_setting_to_file("softWrap", &json!(size % 2 == 0))
                    .await
            }));
        }
        for task in tasks {
            assert!(task.await.unwrap().is_ok());
        }
        let read = settings.read_file().await;
        assert_eq!(read.len(), default_settings().len());
        assert!(read["fontSize"].is_number() && read["softWrap"].is_boolean());
        assert!(settings.problem().is_none(), "the file must still parse");
    }

    // ── project scope ─────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn project_null_removes_the_key_instead_of_storing_it() {
        let f = fixture();
        let project = Path::new(&f.project).join(".ai-bridge");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            project.join("settings.json"),
            r#"{"theme":"dark","fontSize":15}"#,
        )
        .unwrap();
        let result = f
            .settings
            .save_setting_to_scope("theme", &Value::Null, true, Some(&f.project))
            .await;
        assert!(result.is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(project.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(saved, json!({ "fontSize": 15 }));
    }

    #[tokio::test]
    async fn removing_a_key_the_project_does_not_have_leaves_the_file_unchanged() {
        let f = fixture();
        let project = Path::new(&f.project).join(".ai-bridge");
        std::fs::create_dir_all(&project).unwrap();
        let original = "{\"fontSize\":15}";
        std::fs::write(project.join("settings.json"), original).unwrap();
        let result = f
            .settings
            .save_setting_to_scope("theme", &Value::Null, true, Some(&f.project))
            .await;
        assert!(result.is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(project.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(saved, json!({ "fontSize": 15 }));
    }

    #[tokio::test]
    async fn removing_works_for_a_typed_setting_whose_validator_would_reject_null() {
        let f = fixture();
        assert!(f
            .settings
            .save_setting_to_scope("fontSize", &json!(15), true, Some(&f.project))
            .await
            .is_ok());
        assert!(f
            .settings
            .save_setting_to_scope("fontSize", &Value::Null, true, Some(&f.project))
            .await
            .is_ok());
        assert_eq!(f.settings.read_project(&f.project).await, Map::new());
    }

    #[tokio::test]
    async fn removing_still_rejects_an_unknown_key_and_a_missing_project() {
        let f = fixture();
        assert_eq!(
            f.settings
                .save_setting_to_scope("nope", &Value::Null, true, Some(&f.project))
                .await,
            SaveResult::Error("Unknown settings key: nope".into())
        );
        assert_eq!(
            f.settings
                .save_setting_to_scope("theme", &json!("dark"), true, None)
                .await,
            SaveResult::Error("projectPath required for project scope".into())
        );
    }

    #[tokio::test]
    async fn a_corrupt_project_file_is_not_overwritten() {
        let f = fixture();
        let project = Path::new(&f.project).join(".ai-bridge");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("settings.json"), "{\"a\":1}\n{\"a\":1}").unwrap();
        let result = f
            .settings
            .save_setting_to_scope("fontSize", &json!(15), true, Some(&f.project))
            .await;
        assert!(!result.is_ok());
        assert_eq!(
            std::fs::read_to_string(project.join("settings.json")).unwrap(),
            "{\"a\":1}\n{\"a\":1}"
        );
    }

    #[tokio::test]
    async fn a_project_adopts_the_previous_installations_settings_first() {
        let f = fixture();
        let legacy = Path::new(&f.project).join(".claude-code-for-acme");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(
            legacy.join("settings.json"),
            r#"{"reasoningEffort":"high"}"#,
        )
        .unwrap();
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(merged.settings["reasoningEffort"], "high");
        assert_eq!(merged.overrides, vec!["reasoningEffort"]);
    }

    // ── merged ────────────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn a_project_setting_overrides_the_global_one_and_is_reported() {
        let f = fixture();
        write_settings(&f, "export default { theme: \"dark\", fontSize: 14 };");
        f.settings
            .save_setting_to_scope("theme", &json!("light"), true, Some(&f.project))
            .await;
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(merged.settings["theme"], "light");
        assert_eq!(merged.settings["fontSize"], 14);
        assert_eq!(merged.overrides, vec!["theme"]);
        let global_only = f.settings.read_merged(None).await;
        assert_eq!(global_only.settings["theme"], "dark");
        assert!(global_only.overrides.is_empty());
    }

    #[tokio::test]
    async fn a_project_opt_out_wins_over_the_enabled_auto_resume_default() {
        let f = fixture();
        write_settings(&f, "export default {};");
        f.settings
            .save_setting_to_scope("autoResumeOnLimit", &json!(false), true, Some(&f.project))
            .await;
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(merged.settings["autoResumeOnLimit"], false);
        assert!(merged.overrides.contains(&"autoResumeOnLimit".to_owned()));
    }

    #[tokio::test]
    async fn env_is_merged_per_variable_with_the_project_winning() {
        let f = fixture();
        write_settings(
            &f,
            "export default { env: { A: \"global\", B: \"global\" } };",
        );
        f.settings
            .save_setting_to_scope(
                "env",
                &json!({ "B": "project", "C": "project" }),
                true,
                Some(&f.project),
            )
            .await;
        let merged = f.settings.read_merged(Some(&f.project)).await;
        assert_eq!(
            merged.settings["env"],
            json!({ "A": "global", "B": "project", "C": "project" })
        );
    }

    #[tokio::test]
    async fn the_claude_config_dir_override_prefers_project_then_global_then_none() {
        let f = fixture();
        assert_eq!(
            f.settings
                .resolve_claude_config_dir_override(Some(&f.project))
                .await,
            None
        );
        f.settings
            .save_env_var_to_scope("CLAUDE_CONFIG_DIR", Some("D:/global"), false, None)
            .await;
        assert_eq!(
            f.settings
                .resolve_claude_config_dir_override(Some(&f.project))
                .await
                .as_deref(),
            Some("D:/global")
        );
        f.settings
            .save_env_var_to_scope(
                "CLAUDE_CONFIG_DIR",
                Some("D:/project"),
                true,
                Some(&f.project),
            )
            .await;
        assert_eq!(
            f.settings
                .resolve_claude_config_dir_override(Some(&f.project))
                .await
                .as_deref(),
            Some("D:/project")
        );
        assert_eq!(
            f.settings
                .resolve_claude_config_dir_override(None)
                .await
                .as_deref(),
            Some("D:/global")
        );
    }

    #[tokio::test]
    async fn the_claude_config_dir_falls_back_to_the_inherited_value_then_dot_claude() {
        let f = fixture();
        let home = f.settings.paths().home().to_path_buf();
        assert_eq!(
            f.settings.claude_config_dir(None).await,
            home.join(".claude")
        );
        let inherited = AppSettings::new(
            Paths::new(&home).with_inherited_claude_config_dir(Some("E:/inherited".into())),
        );
        assert_eq!(
            inherited.claude_config_dir(None).await,
            PathBuf::from("E:/inherited")
        );
    }

    // ── env variables ─────────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn writes_an_env_var_into_global_settings_and_removes_it_when_none() {
        let f = fixture();
        write_settings(&f, "export default { env: { KEEP: \"1\" } };");
        assert!(f
            .settings
            .save_env_var_to_scope("CLAUDE_CONFIG_DIR", Some("D:/c"), false, None)
            .await
            .is_ok());
        assert_eq!(
            f.settings.read_file().await["env"],
            json!({ "KEEP": "1", "CLAUDE_CONFIG_DIR": "D:/c" })
        );
        assert!(f
            .settings
            .save_env_var_to_scope("CLAUDE_CONFIG_DIR", None, false, None)
            .await
            .is_ok());
        assert_eq!(f.settings.read_file().await["env"], json!({ "KEEP": "1" }));
    }

    // ── autoResumeOnLimit: pre-0.31 default reset ─────────────────────────────────────────

    #[tokio::test]
    async fn turns_a_stored_false_back_on_once_and_marks_it_done() {
        let f = fixture();
        write_settings(
            &f,
            "export default { autoResumeOnLimit: false, autoResumeDefaultReset: false };",
        );
        f.settings.reset_legacy_auto_resume_default().await;
        let read = f.settings.read_file().await;
        assert_eq!(read["autoResumeOnLimit"], true);
        assert_eq!(read["autoResumeDefaultReset"], true);
    }

    #[tokio::test]
    async fn keeps_a_deliberate_false_once_the_reset_has_run() {
        let f = fixture();
        write_settings(
            &f,
            "export default { autoResumeOnLimit: false, autoResumeDefaultReset: true };",
        );
        f.settings.reset_legacy_auto_resume_default().await;
        let read = f.settings.read_file().await;
        assert_eq!(read["autoResumeOnLimit"], false);
        assert_eq!(
            read_text(&f),
            "export default { autoResumeOnLimit: false, autoResumeDefaultReset: true };"
        );
    }

    #[tokio::test]
    async fn only_sets_the_marker_when_the_setting_is_already_on() {
        let f = fixture();
        write_settings(
            &f,
            "export default { autoResumeOnLimit: true, autoResumeDefaultReset: false };",
        );
        f.settings.reset_legacy_auto_resume_default().await;
        let read = f.settings.read_file().await;
        assert_eq!(read["autoResumeOnLimit"], true);
        assert_eq!(read["autoResumeDefaultReset"], true);
    }

    #[tokio::test]
    async fn a_fresh_install_gets_the_defaults_and_the_marker() {
        let f = fixture();
        f.settings.reset_legacy_auto_resume_default().await;
        let read = f.settings.read_file().await;
        assert_eq!(read["autoResumeOnLimit"], true);
        assert_eq!(read["autoResumeDefaultReset"], true);
    }

    #[tokio::test]
    async fn the_reset_never_touches_an_unreadable_file() {
        let f = fixture();
        write_settings(&f, CORRUPT);
        f.settings.reset_legacy_auto_resume_default().await;
        assert_eq!(read_text(&f), CORRUPT);
    }

    #[tokio::test]
    async fn the_save_result_fields_are_the_ones_the_ack_spreads() {
        assert_eq!(
            SaveResult::Ok.to_fields(),
            json!({ "status": "ok" }).as_object().unwrap().clone()
        );
        assert_eq!(
            SaveResult::Error("bad".into()).to_fields(),
            json!({ "status": "error", "error": "bad" })
                .as_object()
                .unwrap()
                .clone()
        );
    }
}
