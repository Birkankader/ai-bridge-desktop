//! The organization's settings as the office server gave them (`POST /v1/organization`): the office's
//! admin uploads them once, and an app of a public release, which carries no organization, takes them
//! by itself when it connects to that office. Kept in `~/.ai-bridge/organization.json` as the server
//! sent them, so they hold while the office is off or cannot be reached, until the server says that
//! it has others or none.
//!
//! They only stand where nobody set anything: a value compiled into the build comes first
//! ([`super::first`]), and what the user typed always wins over both. There is no key or token among
//! them, and an address that came this way never gets a token saved for another server
//! (`atlassian`: `tokenFor`). Everything is read again here with the app's own limits, because the
//! office's server is reached over plain HTTP.

use crate::atlassian::server_url;
use crate::paths::Paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

pub const FILE_NAME: &str = "organization.json";
const MAX_AGENTS: usize = 32;
const MAX_AGENT_BYTES: usize = 32 * 1024;
const MAX_ENTRIES: usize = 64;
const MAX_TEXT: usize = 256;

/// The settings the app uses now; none until a server gave some.
static RECEIVED: RwLock<Option<Arc<Received>>> = RwLock::new(None);

/// What an office server gave. What is empty was not given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// The server's word for these settings: another one means other settings.
    pub version: String,
    /// When they came, in milliseconds.
    pub at: u64,
    pub gateway: String,
    pub model: String,
    pub side_model: String,
    pub model_window: String,
    /// Lists as [`super`] reads them: separated by commas.
    pub image_models: String,
    pub jira_url: String,
    pub bitbucket_url: String,
    pub confluence_url: String,
    pub bug_report_to: String,
    pub agent_projects: String,
    pub agent_markers: String,
    pub agents: Vec<(String, String)>,
}

impl Received {
    /// Reads the `organization` a server sent. A value that cannot be used is left out, never
    /// guessed at.
    fn of(version: &str, at: u64, value: &Value) -> Received {
        let text = |key: &str| {
            value[key]
                .as_str()
                .map(str::trim)
                .filter(|text| text.len() <= MAX_TEXT && !text.chars().any(char::is_control))
                .unwrap_or_default()
                .to_owned()
        };
        let address = |key: &str| value[key].as_str().and_then(server_url).unwrap_or_default();
        let list = |key: &str| {
            value[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|text| {
                    text.len() <= MAX_TEXT
                        && !text.contains(',')
                        && !text.chars().any(char::is_control)
                })
                .take(MAX_ENTRIES)
                .collect::<Vec<_>>()
                .join(",")
        };
        let mail = text("bugReportTo");
        let mut agents = value["agents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|agent| Some((agent["name"].as_str()?, agent["text"].as_str()?)))
            .filter(|(name, text)| {
                !name.is_empty()
                    && name.len() <= 64
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                    && text.len() <= MAX_AGENT_BYTES
            })
            .map(|(name, text)| (name.to_owned(), text.to_owned()))
            .take(MAX_AGENTS)
            .collect::<Vec<_>>();
        agents.sort();
        agents.dedup_by(|a, b| a.0 == b.0);
        Received {
            version: version.to_owned(),
            at,
            gateway: address("gateway"),
            model: text("model"),
            side_model: text("sideModel"),
            model_window: value["modelWindow"]
                .as_u64()
                .filter(|window| *window > 0)
                .map(|window| window.to_string())
                .unwrap_or_default(),
            image_models: list("chatCompletionsImageModels"),
            jira_url: address("jiraUrl"),
            bitbucket_url: address("bitbucketUrl"),
            confluence_url: address("confluenceUrl"),
            bug_report_to: if mail_ok(&mail) { mail } else { String::new() },
            agent_projects: list("agentProjects"),
            agent_markers: list("agentMarkers"),
            agents,
        }
    }
}

/// One mail address and nothing that could name a second one.
fn mail_ok(text: &str) -> bool {
    text.split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && host.contains('.') && !host.contains('@'))
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '-' | '_' | '+'))
}

pub fn received() -> Option<Arc<Received>> {
    RECEIVED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn put(new: Option<Received>) {
    *RECEIVED.write().unwrap_or_else(PoisonError::into_inner) = new.map(Arc::new);
}

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// The settings this computer keeps. A file that is missing or cannot be read gives none; the next
/// answer of the office's server writes it anew.
pub fn read(data_dir: &Path) -> Option<Received> {
    let bytes = match std::fs::read(file(data_dir)) {
        Ok(bytes) => bytes,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(%error, "organization.json cannot be read");
            }
            return None;
        }
    };
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let version = value["version"].as_str().filter(|text| !text.is_empty())?;
    if value["schemaVersion"] != 1 || !value["organization"].is_object() {
        tracing::warn!("organization.json is not one this version reads");
        return None;
    }
    Some(Received::of(
        version,
        value["receivedAt"].as_u64().unwrap_or_default(),
        &value["organization"],
    ))
}

/// Uses what this computer keeps, at the start of a program.
pub fn load(paths: &Paths) {
    if let Some(kept) = read(&paths.data_dir()) {
        put(Some(kept));
    }
}

/// Keeps what the server `from` sent, as it sent it, and uses it from now on.
pub fn keep(
    data_dir: &Path,
    from: &str,
    version: &str,
    at: u64,
    organization: &Value,
) -> Result<Received, String> {
    let body = json!({
        "schemaVersion": 1,
        "from": from,
        "version": version,
        "receivedAt": at,
        "organization": organization,
    });
    let text = serde_json::to_string_pretty(&body).unwrap_or_default();
    crate::settings::atomic_json::atomic_write_bytes(&file(data_dir), text.as_bytes(), true)
        .map_err(|error| format!("organization.json could not be saved: {error}"))?;
    let new = Received::of(version, at, organization);
    put(Some(new.clone()));
    Ok(new)
}

/// The office's server has no settings any more.
pub fn forget(data_dir: &Path) -> Result<(), String> {
    match std::fs::remove_file(file(data_dir)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("organization.json could not be removed: {error}"))
        }
        _ => {
            put(None);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_gives_is_kept_as_it_came_and_read_with_the_apps_limits() {
        let home = tempfile::tempdir().unwrap();
        let sent = json!({
            "gateway": "https://gateway.example.com/v1/",
            "model": "Acme-Large",
            "modelWindow": 200_000,
            "chatCompletionsImageModels": ["Acme-Large", "a,b"],
            "jiraUrl": "https://user:secret@jira.example.com",
            "bitbucketUrl": "file:///etc/passwd",
            "confluenceUrl": "https://wiki.example.com/confluence",
            "bugReportTo": "a@example.com;b@example.com",
            "agentProjects": ["acme-app"],
            "agents": [
                { "name": "acme-expert", "text": "---\ndescription: d\n---\nText" },
                { "name": "../evil", "text": "x" },
                { "name": "big", "text": "x".repeat(MAX_AGENT_BYTES + 1) }
            ],
            "later": { "a": 1 }
        });
        assert_eq!(read(home.path()), None);
        let kept = keep(home.path(), "http://office.example.com", "v1", 7, &sent).unwrap();
        assert_eq!(read(home.path()), Some(kept.clone()));
        assert_eq!(kept.gateway, "https://gateway.example.com/v1");
        assert_eq!(kept.model_window, "200000");
        assert_eq!(kept.image_models, "Acme-Large");
        // What the app would not take from its user it does not take from a server.
        assert_eq!(
            (kept.jira_url.as_str(), kept.bitbucket_url.as_str()),
            ("", "")
        );
        assert_eq!(kept.confluence_url, "https://wiki.example.com/confluence");
        assert_eq!(kept.bug_report_to, "");
        assert_eq!(kept.agents.len(), 1);
        let file: Value =
            serde_json::from_slice(&std::fs::read(home.path().join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(file["organization"], sent);

        forget(home.path()).unwrap();
        forget(home.path()).unwrap();
        assert_eq!(read(home.path()), None);
        std::fs::write(home.path().join(FILE_NAME), "{").unwrap();
        assert_eq!(read(home.path()), None);
    }
}
