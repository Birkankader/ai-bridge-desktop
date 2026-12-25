//! The user's own command hooks for the built-in agent.
//!
//! The file is Claude Code's shape, global only: `~/.ai-bridge/native-hooks.json`. A project is
//! never read and `~/.claude` is never read, so repository text can never become a command that
//! runs. A hook runs only under a grant — the SHA-256 of the exact bytes the user enabled — because
//! the agent can reach the user's files in some configurations, and a file it rewrote must not run
//! on its own. This is the rule `native-mcp-grants.json` already follows.
//!
//! The app also ships a few hooks of its own (`builtin`). They are checks compiled into the app,
//! not commands, so they need no grant; each is on until the user turns it off.
use crate::Paths;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

pub(crate) mod apply;
pub(crate) mod background;
pub(crate) mod builtin;
pub(crate) mod claude;
pub mod codec;
pub(crate) mod config;
mod merge;
mod runner;
#[cfg(test)]
mod tests;

pub use config::{CommandHook, EVENTS};
pub use merge::{Merged, MergedDecision};

use config::{Group, Parsed};

/// Shown in the chat when hooks exist but were never enabled.
const NOT_ENABLED: &str =
    "Your hooks file is not enabled, so no hook runs. Enable it in Settings › Plugins & hooks.";
/// Shown in the chat when the file no longer matches the bytes the user enabled.
const CHANGED: &str =
    "Your hooks file changed, so no hook runs until you enable it again in Settings › Plugins & hooks.";
/// Shown in the chat when the grant carries no signature of this install: an older release wrote it,
/// or something other than Settings did.
const UNSIGNED: &str =
    "Your hooks were enabled by an older version of AI Bridge or outside Settings, and this version cannot confirm that, so no hook runs until you enable them again in Settings › Plugins & hooks.";
/// What a hooks grant's signature covers, so it can never pass for another kind of grant.
const PURPOSE: &str = "native-hooks";
/// Enable refused: the file is not the one the page showed.
const CHANGED_AFTER_LOOK: &str =
    "The hooks file changed since this page showed it. Look at it again before you enable it.";

/// One parsed file, shared by every hook of one turn.
pub struct TurnHooks {
    parsed: Parsed,
    /// One visible notice when the file cannot be used; never a failed chat.
    pub notice: Option<String>,
    /// Whether the file's digest matched the grant. `false` means no hook runs.
    pub enabled: bool,
    /// Whether one of these hooks is the user's: in their file, or of a plugin they installed. Such a
    /// command may change the project, so it waits for the turn's opening snapshot and runs before the
    /// turn's servers start. The hooks of the app's own plugins write only those plugins' data.
    pub(crate) users: bool,
    /// The app's own hooks the user left on (`builtin`). They are checked in this process and are
    /// not part of `enabled`: they start no command and change no file.
    pub(crate) app: Vec<&'static builtin::AppHook>,
}

impl TurnHooks {
    /// The groups of one event that apply to `subject`. `None` means the event has no matcher
    /// subject, so every group of that event applies.
    pub(crate) fn groups<'a>(&'a self, event: &str, subject: Option<&str>) -> Vec<&'a Group> {
        self.groups_for(event, subject, &Value::Null)
    }

    /// [`Self::groups`] for a call with these arguments: a group written for Claude Code is
    /// matched by the name Claude Code gives the tool, which can depend on them (`Bash` or
    /// `PowerShell` for one `run_command`).
    pub(crate) fn groups_for<'a>(
        &'a self,
        event: &str,
        subject: Option<&str>,
        arguments: &Value,
    ) -> Vec<&'a Group> {
        if !self.enabled {
            return Vec::new();
        }
        let claude = subject.map(|name| claude::tool_name(name, arguments));
        self.parsed
            .event(event)
            .into_iter()
            .filter(|group| group.matches(subject, claude.as_deref()))
            .collect()
    }
}

/// An empty set: what every turn uses when no grant matches, or the file cannot be used.
pub fn none() -> TurnHooks {
    TurnHooks {
        parsed: Parsed {
            groups: Vec::new(),
            unsupported: Vec::new(),
        },
        notice: None,
        enabled: false,
        users: false,
        app: Vec::new(),
    }
}

pub struct Hooks {
    path: PathBuf,
    grant: PathBuf,
    folder: PathBuf,
    gate: Mutex<()>,
}

fn digest(bytes: &[u8]) -> String {
    crate::native::mcp::digest(bytes)
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() <= config::MAX_FILE => Ok(Some(bytes)),
        Ok(_) => Err("The hooks file is larger than 1 MiB.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("The hooks file could not be read.".into()),
    }
}

/// The digest the user enabled, when the grant file holds a well-formed one, and whether this install
/// signed it (`native/grant_key.rs`). The data folder is the grant file's own.
fn read_grant(path: &Path) -> Option<(String, bool)> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let granted = value["sha256"]
        .as_str()
        .filter(|text| text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let signed = path.parent().is_some_and(|folder| {
        crate::native::grant_key::verify(folder, PURPOSE, granted, value["hmac"].as_str())
    });
    Some((granted.to_owned(), signed))
}

/// What the grant says about the file on disk now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// Nothing was ever enabled (or the grant file cannot be read).
    Missing,
    Matches,
    /// A grant exists for different bytes.
    Changed,
    /// A grant for these bytes that this install did not sign.
    Unsigned,
}

fn atomic(path: &Path, bytes: &[u8], secret: bool) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(path.parent().ok_or("Invalid hooks path")?)
        .map_err(|_| "Could not create the data folder.".to_owned())?;
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        if secret {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let _ = secret;
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
        return Err("The hooks file could not be saved atomically.".into());
    }
    Ok(())
}

/// The parsed file plus what the grant says about its bytes. `Err` is the reason no hook can run;
/// an empty reason means the file is simply not there.
fn inspect(path: &Path, grant: &Path) -> Result<(Vec<u8>, Parsed, Grant), String> {
    let Some(bytes) = read_file(path)? else {
        return Err(String::new());
    };
    let parsed = config::parse(&bytes)?;
    let state = match read_grant(grant) {
        None => Grant::Missing,
        Some((granted, true)) if granted == digest(&bytes) => Grant::Matches,
        Some((granted, false)) if granted == digest(&bytes) => Grant::Unsigned,
        Some(_) => Grant::Changed,
    };
    Ok((bytes, parsed, state))
}

impl Hooks {
    pub fn new(paths: &Paths) -> Self {
        let folder = paths.data_dir().to_path_buf();
        Self {
            path: folder.join("native-hooks.json"),
            grant: folder.join("native-hooks-grant.json"),
            folder,
            gate: Mutex::new(()),
        }
    }

    /// The folder the file lives in; the panel's "Open folder" shows it.
    pub fn folder(&self) -> PathBuf {
        self.folder.clone()
    }

    pub fn file(&self) -> PathBuf {
        self.path.clone()
    }

    /// What one turn uses. Read once, digested once, from the same bytes. The notice is returned
    /// on every turn: the chat itself keeps one row per distinct notice, so a second chat of the
    /// same broken file still says why nothing runs.
    pub fn for_turn(&self) -> TurnHooks {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let mut turn = none();
        turn.app = builtin::AppHooks::at(&self.folder).enabled();
        match inspect(&self.path, &self.grant) {
            Err(reason) if reason.is_empty() => {}
            Err(reason) => turn.notice = Some(reason),
            Ok((_, parsed, grant)) => {
                // A file with no hooks has nothing to refuse and nothing to warn about.
                if !parsed.groups.is_empty() {
                    match grant {
                        Grant::Matches => {
                            turn.parsed = parsed;
                            turn.enabled = true;
                            turn.users = true;
                        }
                        Grant::Missing => turn.notice = Some(NOT_ENABLED.into()),
                        Grant::Changed => turn.notice = Some(CHANGED.into()),
                        Grant::Unsigned => turn.notice = Some(UNSIGNED.into()),
                    }
                }
            }
        }
        // Each plugin's hooks hold a grant of their own, so one file not enabled leaves them alone.
        for plugin in crate::native::plugins::Plugins::at(&self.folder).hooks() {
            if !plugin.parsed.groups.is_empty() {
                turn.parsed.groups.extend(plugin.parsed.groups);
                turn.enabled = true;
                turn.users |= !plugin.app;
            }
        }
        turn
    }

    /// Settings' view: the state, the hooks with their exact command, and what is skipped.
    pub fn view(&self) -> Value {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        self.view_locked()
    }

    fn view_locked(&self) -> Value {
        // Not `ToolExecutor::definitions()` alone: the root run adds delegation and the MCP
        // catalogues add the two resource tools, and a matcher can name all five. Take the
        // names from those same texts rather than keeping a second list here. Memory's two are
        // offered to a root run while memory is on, and a matcher can name them.
        let sources = [
            crate::native::tools::ToolExecutor::definitions(),
            crate::native::delegation::definitions(),
            crate::native::mcp::resource_definitions(),
            crate::native::memory::definitions(),
        ];
        let tools = sources
            .iter()
            .flatten()
            .filter_map(|definition| definition["function"]["name"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        let outcome = inspect(&self.path, &self.grant);
        // The bytes this view shows: Enable sends it back and grants only these.
        let sha256 = outcome.as_ref().ok().map(|(bytes, _, _)| digest(bytes));
        // `notEnabled` is "pasted in but never enabled"; `changed` is "a grant exists for other
        // bytes". The two ask the user for different things.
        let (state, notice, parsed) = match outcome {
            Err(reason) if reason.is_empty() => ("empty", Value::Null, None),
            Err(reason) => ("broken", json!(reason), None),
            Ok((_, parsed, _)) if parsed.groups.is_empty() => ("empty", Value::Null, Some(parsed)),
            Ok((_, parsed, Grant::Matches)) => ("enabled", Value::Null, Some(parsed)),
            Ok((_, parsed, Grant::Missing)) => ("notEnabled", Value::Null, Some(parsed)),
            // Nothing this install approved: the user reviews it and enables it, as for a new file.
            Ok((_, parsed, Grant::Unsigned)) => ("notEnabled", Value::Null, Some(parsed)),
            Ok((_, parsed, Grant::Changed)) => ("changed", Value::Null, Some(parsed)),
        };
        let hooks = parsed
            .as_ref()
            .map(|parsed| {
                parsed
                    .groups
                    .iter()
                    .flat_map(|(_, group)| group.hooks.iter())
                    .map(|entry| {
                        json!({
                            "id": entry.id,
                            "event": entry.id.split(':').next().unwrap_or(""),
                            "matcher": entry.matcher,
                            "command": entry.hook.command,
                            "timeout": entry.hook.timeout_secs,
                            "shell": entry.hook.shell,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let unsupported = parsed
            .as_ref()
            .map(|parsed| {
                parsed
                    .unsupported
                    .iter()
                    .map(|entry| json!({"event": entry.event, "type": entry.kind}))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let (app_hooks, app_notice) = builtin::AppHooks::at(&self.folder).view();
        json!({
            "folder": self.folder,
            "path": self.path,
            "state": state,
            "sha256": sha256,
            "notice": notice,
            "hooks": hooks,
            "appHooks": app_hooks,
            "appHooksNotice": app_notice,
            "unsupported": unsupported,
            "toolNames": tools,
            "defaultTimeout": config::DEFAULT_TIMEOUT_SECS,
            "defaultShell": config::default_shell(),
        })
    }

    /// Grant the exact bytes on disk. The one action that enables hooks, and the same one that
    /// accepts an outside edit after the user has read it.
    ///
    /// `sha256` is the digest of the view the user looked at. Bytes that changed after it was
    /// drawn are refused, so Enable never grants commands nobody saw.
    pub fn enable(&self, sha256: Option<&str>) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let Some(bytes) = read_file(&self.path)? else {
            return Err("There is no hooks file to enable.".into());
        };
        if sha256 != Some(digest(&bytes).as_str()) {
            return Err(CHANGED_AFTER_LOOK.into());
        }
        // Nothing is granted that this runtime cannot read: a broken file never becomes authority.
        config::parse(&bytes)?;
        self.write_grant(&bytes)?;
        Ok(self.view_locked())
    }

    /// The user's switch on one of the app's own hooks. Nothing of the user's hooks file or its
    /// grant is touched.
    pub fn set_app_hook_enabled(&self, id: &str, enabled: bool) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        builtin::AppHooks::at(&self.folder).set_enabled(id, enabled)?;
        Ok(self.view_locked())
    }

    /// [`Self::enable`] for the bytes the view shows now: the click of a test.
    #[cfg(test)]
    pub fn enable_as_shown(&self) -> Result<Value, String> {
        let shown = self.view()["sha256"].as_str().map(str::to_owned);
        self.enable(shown.as_deref())
    }

    fn write_grant(&self, bytes: &[u8]) -> Result<(), String> {
        let sha256 = digest(bytes);
        let hmac = crate::native::grant_key::sign(&self.folder, PURPOSE, &sha256)?;
        let grant = json!({"sha256": sha256, "hmac": hmac}).to_string();
        atomic(&self.grant, grant.as_bytes(), true)
    }

    /// Add one hook, keeping every other entry in the file as a value tree.
    pub fn add(&self, payload: &Value) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let event = payload["event"]
            .as_str()
            .filter(|name| EVENTS.contains(name))
            .ok_or("Choose one of the hook events.")?;
        let command = payload["command"]
            .as_str()
            .filter(|text| {
                !text.trim().is_empty() && text.len() <= 64 * 1024 && !text.contains('\0')
            })
            .ok_or("The command must contain 1–65536 bytes and no NUL.")?;
        let matcher = payload["matcher"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        // A pattern that is neither a word list nor a valid regex would refuse the whole file.
        if let Some(pattern) = matcher {
            config::valid_matcher(pattern)?;
        }
        let timeout = match payload.get("timeout") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .filter(|seconds| (1..=config::MAX_TIMEOUT_SECS).contains(seconds))
                    .ok_or(format!(
                        "The timeout must be between 1 and {} seconds.",
                        config::MAX_TIMEOUT_SECS
                    ))?,
            ),
        };
        let shell = payload["shell"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let (before, mut document) = self.document()?;
        let hooks = document["hooks"]
            .as_object_mut()
            .ok_or("The hooks file is not an object.")?;
        let groups = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or(format!("{event} is not an array of matcher groups."))?;
        let mut handler = json!({"type":"command","command":command});
        if let Some(seconds) = timeout {
            handler["timeout"] = json!(seconds);
        }
        if let Some(shell) = shell {
            handler["shell"] = json!(shell);
        }
        let mut group = json!({"hooks":[handler]});
        if let Some(pattern) = matcher {
            group["matcher"] = json!(pattern);
        }
        groups.push(group);
        self.save(&before, &document)
    }

    /// Delete exactly one hook by the id Settings showed.
    pub fn delete(&self, payload: &Value) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let id = payload["id"].as_str().ok_or("id is required")?;
        let mut parts = id.split(':');
        let event = parts.next().unwrap_or("");
        let group_index = parts
            .next()
            .and_then(|text| text.parse::<usize>().ok())
            .ok_or("Invalid hook id")?;
        let hook_index = parts
            .next()
            .and_then(|text| text.parse::<usize>().ok())
            .ok_or("Invalid hook id")?;
        let (before, mut document) = self.document()?;
        let groups = document["hooks"]
            .as_object_mut()
            .and_then(|hooks| hooks.get_mut(event))
            .and_then(Value::as_array_mut)
            .ok_or("Unknown hook")?;
        let group = groups
            .get_mut(group_index)
            .and_then(Value::as_object_mut)
            .ok_or("Unknown hook")?;
        let handlers = group
            .get_mut("hooks")
            .and_then(Value::as_array_mut)
            .ok_or("Unknown hook")?;
        if hook_index >= handlers.len() {
            return Err("Unknown hook".into());
        }
        handlers.remove(hook_index);
        if handlers.is_empty() {
            groups.remove(group_index);
        }
        if groups.is_empty() {
            document["hooks"]
                .as_object_mut()
                .ok_or("The hooks file is not an object.")?
                .remove(event);
        }
        self.save(&before, &document)
    }

    /// The file as a value tree. A missing file is an empty event map; a broken one is refused,
    /// because writing over it would destroy work this app did not write.
    fn document(&self) -> Result<(Option<Vec<u8>>, Value), String> {
        let Some(bytes) = read_file(&self.path)? else {
            return Ok((None, json!({"hooks":{}})));
        };
        let document: Value = serde_json::from_slice(&bytes).map_err(|_| {
            "The hooks file is not valid JSON; fix or replace it before editing here.".to_owned()
        })?;
        if !document.is_object() {
            return Err("The hooks file must hold a JSON object.".into());
        }
        let mut document = document;
        // The same rule `config::parse` uses: a document without a `hooks` key is the event map
        // itself, so an inner block pasted from a Claude Code file can also be edited here.
        if document.get("hooks").is_none() {
            document = json!({"hooks": document});
        }
        if !document["hooks"].is_object() {
            return Err("The hooks file needs a `hooks` object.".into());
        }
        Ok((Some(bytes), document))
    }

    /// Write the file, then move the grant to the new digest **only if it matched before** — or
    /// when there was no file at all, since then the result holds nothing but what this click
    /// wrote and nothing outside could be laundered.
    fn save(&self, before: &Option<Vec<u8>>, document: &Value) -> Result<Value, String> {
        let created = before.is_none();
        let matched = before
            .as_ref()
            .zip(read_grant(&self.grant))
            .is_some_and(|(bytes, (granted, signed))| signed && digest(bytes) == granted);
        let mut bytes = serde_json::to_string_pretty(document)
            .map_err(|_| "The hooks file could not be written.".to_owned())?;
        bytes.push('\n');
        atomic(&self.path, bytes.as_bytes(), false)?;
        // An unapproved outside edit must never be laundered by a later click here: a grant that
        // did not match the file before the edit stays unmatched.
        if matched || created {
            self.write_grant(bytes.as_bytes())?;
        }
        Ok(self.view_locked())
    }
}
