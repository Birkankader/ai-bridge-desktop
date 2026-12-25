//! What the user started from a Jira issue: the folder and the branch the work is on, and the pull
//! request opened for it; and the worklogs a chat proposed that wait for the user's yes.
//! `~/.ai-bridge/atlassian-work.json`, global only.
//!
//! ```json
//! { "schemaVersion": 1,
//!   "issues": { "PRJ-12": { "workingDir": "D:/code/app", "branch": "feature/PRJ-12-login",
//!                            "workspace": "…", "folders": [ "D:/code/api" ],
//!                            "startedAt": "2026-11-11T09:00:00Z",
//!                            "pullRequest": { "projectKey": "PRJ", "slug": "app", "id": 7, "url": "…" } } },
//!   "worklogs": [ { "id": "…", "key": "PRJ-12", "timeSpent": "2h", "date": "2026-11-10",
//!                   "comment": "…", "sessionId": "…", "proposedAt": "…" } ] }
//! ```
//!
//! `workspace` is the environment of several folders the work was started in (absent for a folder on
//! its own; `workingDir` is then its main folder), and `folders` the other folders of it that were
//! put on the branch too.
//!
//! A missing file means nothing was started and nothing waits. A file that cannot be read means
//! the same with a notice, and it is never rewritten until something is saved, which first keeps
//! the old bytes as `atlassian-work.json.bad`.

use crate::paths::Paths;
use crate::settings::atomic_json::atomic_write_bytes;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const FILE_NAME: &str = "atlassian-work.json";
const NOTICE: &str = "atlassian-work.json could not be read, so the board shows no started work. The file is left as it is until you start a chat from an issue.";
/// Proposed worklogs that may wait at once; a chat that proposes more is told to stop.
const MAX_WORKLOG_DRAFTS: usize = 100;

pub struct Work {
    path: PathBuf,
    gate: Mutex<()>,
}

/// The file as read, and whether the file was there but unreadable.
struct Read {
    issues: Map<String, Value>,
    worklogs: Vec<Value>,
    unreadable: bool,
}

impl Read {
    fn nothing(unreadable: bool) -> Self {
        Self {
            issues: Map::new(),
            worklogs: Vec::new(),
            unreadable,
        }
    }
}

impl Work {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join(FILE_NAME))
    }

    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            gate: Mutex::new(()),
        }
    }

    fn read(&self) -> Read {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Read::nothing(false)
            }
            Err(_) => return Read::nothing(true),
        };
        let Ok(Value::Object(mut body)) = serde_json::from_slice::<Value>(&bytes) else {
            return Read::nothing(true);
        };
        let issues = match body.remove("issues") {
            Some(Value::Object(issues)) => issues,
            None => Map::new(),
            Some(_) => return Read::nothing(true),
        };
        let worklogs = match body.remove("worklogs") {
            Some(Value::Array(worklogs)) => worklogs,
            None => Vec::new(),
            Some(_) => return Read::nothing(true),
        };
        Read {
            issues,
            worklogs,
            unreadable: false,
        }
    }

    /// Every started issue by key, and the notice when the file could not be read.
    pub fn view(&self) -> Value {
        let read = self.read();
        json!({
            "issues": read.issues,
            "notice": read.unreadable.then_some(NOTICE),
        })
    }

    /// The work started on one issue.
    pub fn of(&self, key: &str) -> Option<Value> {
        self.read().issues.remove(key)
    }

    fn write(&self, read: Read) -> Result<(), String> {
        if read.unreadable {
            // The old bytes are the user's: kept beside the file before it is replaced.
            let mut bad = self.path.clone().into_os_string();
            bad.push(".bad");
            let _ = std::fs::copy(&self.path, PathBuf::from(bad));
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut body = json!({"schemaVersion": 1, "issues": read.issues});
        if !read.worklogs.is_empty() {
            body["worklogs"] = Value::Array(read.worklogs);
        }
        let bytes = serde_json::to_vec_pretty(&body).map_err(|error| error.to_string())?;
        atomic_write_bytes(&self.path, &bytes, true).map_err(|error| error.to_string())
    }

    fn hold(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The user started work on an issue: the folder and, when one was made, the branch. A pull
    /// request recorded for the same branch stays; another branch starts afresh.
    pub fn start(
        &self,
        key: &str,
        working_dir: &str,
        branch: Option<&str>,
        now: &str,
    ) -> Result<Value, String> {
        self.start_in(key, working_dir, branch, None, now)
    }

    /// [`Work::start`] in an environment of several folders: its id, and the other folders of it
    /// that were put on the branch too.
    pub fn start_in(
        &self,
        key: &str,
        working_dir: &str,
        branch: Option<&str>,
        workspace: Option<(&str, &[String])>,
        now: &str,
    ) -> Result<Value, String> {
        let _gate = self.hold();
        let mut read = self.read();
        let mut entry = json!({"workingDir": working_dir, "startedAt": now});
        if let Some(branch) = branch {
            entry["branch"] = json!(branch);
        }
        if let Some((id, folders)) = workspace {
            entry["workspace"] = json!(id);
            if !folders.is_empty() {
                entry["folders"] = json!(folders);
            }
        }
        if let Some(old) = read.issues.get(key) {
            let same = old["workingDir"] == entry["workingDir"] && old["branch"] == entry["branch"];
            if same && !old["pullRequest"].is_null() {
                entry["pullRequest"] = old["pullRequest"].clone();
            }
        }
        read.issues.insert(key.to_owned(), entry.clone());
        self.write(read)?;
        Ok(entry)
    }

    /// A pull request was opened for an issue's branch.
    pub fn set_pull_request(&self, key: &str, pull_request: Value) -> Result<(), String> {
        let _gate = self.hold();
        let mut read = self.read();
        let Some(Value::Object(entry)) = read.issues.get_mut(key) else {
            return Ok(());
        };
        entry.insert("pullRequest".into(), pull_request);
        self.write(read)
    }

    /// The user took an issue's started work off the board. Nothing in the folder changes.
    pub fn forget(&self, key: &str) -> Result<(), String> {
        let _gate = self.hold();
        let mut read = self.read();
        if read.issues.remove(key).is_none() {
            return Ok(());
        }
        self.write(read)
    }

    /// The worklogs chats proposed, oldest first. None of them is in Jira.
    pub fn worklog_drafts(&self) -> Vec<Value> {
        self.read().worklogs
    }

    /// A chat proposes one worklog. It waits here until the user adds or discards it.
    pub fn propose_worklog(
        &self,
        key: &str,
        time_spent: &str,
        date: &str,
        comment: &str,
        session_id: &str,
        now: &str,
    ) -> Result<Value, String> {
        let _gate = self.hold();
        let mut read = self.read();
        if read.worklogs.len() >= MAX_WORKLOG_DRAFTS {
            return Err(
                "Too many proposed worklogs are waiting. The user confirms or discards them on the Jira & PRs page first."
                    .into(),
            );
        }
        let mut draft = json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "key": key,
            "timeSpent": time_spent,
            "date": date,
            "sessionId": session_id,
            "proposedAt": now,
        });
        if !comment.is_empty() {
            draft["comment"] = json!(comment);
        }
        read.worklogs.push(draft.clone());
        self.write(read)?;
        Ok(draft)
    }

    /// One proposed worklog by id.
    pub fn worklog_draft(&self, id: &str) -> Option<Value> {
        self.read()
            .worklogs
            .into_iter()
            .find(|draft| draft["id"] == id)
    }

    /// Take a proposal off the list: it was added to Jira, or the user discarded it.
    pub fn remove_worklog_draft(&self, id: &str) -> Result<(), String> {
        let _gate = self.hold();
        let mut read = self.read();
        let before = read.worklogs.len();
        read.worklogs.retain(|draft| draft["id"] != id);
        if read.worklogs.len() == before {
            return Ok(());
        }
        self.write(read)
    }
}
