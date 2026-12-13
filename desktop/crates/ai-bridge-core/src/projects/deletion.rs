//! What deleting a project removes: the chat records that name its folder, and nothing else.
//!
//! A project's records live in two folders named after its working directory flattened by
//! [`normalize_project_path`]: Claude's `<claude config dir>/projects/<name>` and the app's
//! `~/.ai-bridge/harness-sessions/<name>`. Flattening is not one-to-one (`D:\p\a-b` and `D:\p\a_b`
//! are both `D--p-a-b`), so one folder can hold the chats of two projects. The folder name alone
//! never decides: every record says which directory it was made in (a Claude transcript's `cwd`, a
//! harness transcript's meta entry), and only a record that names this project is deleted. A record
//! that names another folder, or names none that can be read, is kept: these are the user's files.
//!
//! When every record of a folder is this project's, the folder goes whole, as it always did (its
//! side folders and files with it). Otherwise only this project's transcripts and their side folder
//! (`<id>/`, where Claude keeps a chat's subagents and tool results) go, and the folder stays.

use super::list::{normalize_project_path, project_sessions_path, read_cwd_from_jsonl};
use super::working_dir::is_same_working_dir;
use crate::sessions::locations::parse_harness_meta;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The agent of a Claude Code transcript.
pub const CLAUDE_AGENT: &str = "claude";

/// What a delete of one project would remove, worked out from the records as they are now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectDeletion {
    folders: Vec<RecordFolder>,
}

/// How many chats of one agent a delete removes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentChats {
    /// `claude`, `opencode`, `deepseek` or `codex`.
    pub agent: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct RecordFolder {
    dir: PathBuf,
    /// This project's chats in the folder: id and agent.
    owned: Vec<(String, String)>,
    /// Transcripts that name another folder, or none that could be read.
    kept: usize,
}

impl ProjectDeletion {
    /// Read the records of `working_dir` in Claude's folder under `claude_config_dir` and in the
    /// harness folder under `harness_root`. Only reads.
    pub async fn plan(claude_config_dir: &Path, harness_root: &Path, working_dir: &str) -> Self {
        let claude = project_sessions_path(claude_config_dir, working_dir);
        let harness = harness_root.join(normalize_project_path(working_dir));
        Self {
            folders: vec![
                read_folder(&claude, working_dir, Kind::Claude).await,
                read_folder(&harness, working_dir, Kind::Harness).await,
            ],
        }
    }

    /// The chats that go, per agent, in a stable order (Claude first, then by name).
    pub fn chats(&self) -> Vec<AgentChats> {
        let mut counted: Vec<AgentChats> = Vec::new();
        for (_, agent) in self.folders.iter().flat_map(|folder| &folder.owned) {
            match counted.iter_mut().find(|row| &row.agent == agent) {
                Some(row) => row.count += 1,
                None => counted.push(AgentChats {
                    agent: agent.clone(),
                    count: 1,
                }),
            }
        }
        counted.sort_by(|a, b| {
            (a.agent != CLAUDE_AGENT, &a.agent).cmp(&(b.agent != CLAUDE_AGENT, &b.agent))
        });
        counted
    }

    /// The records in the same folders that stay because they are not shown to be this project's.
    pub fn kept(&self) -> usize {
        self.folders.iter().map(|folder| folder.kept).sum()
    }

    /// The ids of the chats that go.
    pub fn session_ids(&self) -> Vec<String> {
        self.folders
            .iter()
            .flat_map(|folder| folder.owned.iter().map(|(id, _)| id.clone()))
            .collect()
    }

    /// Remove what [`Self::plan`] found. A folder that is gone already is not an error.
    pub async fn apply(&self) -> std::io::Result<()> {
        for folder in &self.folders {
            if folder.kept == 0 {
                remove_dir_if_present(&folder.dir).await?;
                continue;
            }
            for (id, _) in &folder.owned {
                remove_file_if_present(&folder.dir.join(format!("{id}.jsonl"))).await?;
                remove_dir_if_present(&folder.dir.join(id)).await?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Claude,
    Harness,
}

async fn read_folder(dir: &Path, working_dir: &str, kind: Kind) -> RecordFolder {
    let mut folder = RecordFolder {
        dir: dir.to_owned(),
        ..RecordFolder::default()
    };
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return folder;
    };
    let mut transcripts = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".jsonl").filter(|id| !id.is_empty()) {
            transcripts.push((id.to_owned(), entry.path()));
        }
    }
    transcripts.sort();
    for (id, file) in transcripts {
        let owner = match kind {
            Kind::Claude => read_cwd_from_jsonl(&file)
                .await
                .ok()
                .flatten()
                .map(|cwd| (cwd, CLAUDE_AGENT.to_owned())),
            Kind::Harness => read_harness_owner(&file).await,
        };
        match owner {
            Some((cwd, agent)) if is_same_working_dir(&cwd, working_dir) => {
                folder.owned.push((id, agent));
            }
            _ => folder.kept += 1,
        }
    }
    folder
}

/// The working directory and the agent a harness transcript's meta entry names.
async fn read_harness_owner(file: &Path) -> Option<(String, String)> {
    let text = tokio::fs::read(file).await.ok()?;
    let meta = parse_harness_meta(&String::from_utf8_lossy(&text))?;
    let cwd = meta.get("cwd")?.as_str().filter(|cwd| !cwd.is_empty())?;
    let agent = meta.get("harness")?.as_str()?;
    Some((cwd.to_owned(), agent.to_owned()))
}

async fn remove_dir_if_present(dir: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_dir_all(dir).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

async fn remove_file_if_present(file: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_file(file).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: &Path, lines: &[serde_json::Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(path, text).unwrap();
    }

    #[tokio::test]
    async fn two_folders_with_one_storage_name_keep_each_others_chats_and_an_unknown_one() {
        let dir = tempfile::tempdir().unwrap();
        let (config, harness) = (dir.path().join("claude"), dir.path().join("harness"));
        let (first, second) = (r"D:\p\a-b", r"D:\p\a_b");
        assert_eq!(
            normalize_project_path(first),
            normalize_project_path(second)
        );
        let claude = project_sessions_path(&config, first);
        write(
            &claude.join("one.jsonl"),
            &[json!({ "type": "user", "cwd": first })],
        );
        std::fs::create_dir_all(claude.join("one/subagents")).unwrap();
        write(
            &claude.join("two.jsonl"),
            &[json!({ "type": "user", "cwd": second })],
        );
        write(&claude.join("three.jsonl"), &[json!({ "type": "summary" })]);

        let plan = ProjectDeletion::plan(&config, &harness, first).await;
        assert_eq!(
            plan.chats(),
            [AgentChats {
                agent: "claude".into(),
                count: 1
            }]
        );
        assert_eq!(plan.kept(), 2);
        assert_eq!(plan.session_ids(), ["one"]);
        plan.apply().await.unwrap();

        assert!(!claude.join("one.jsonl").exists());
        assert!(!claude.join("one").exists(), "its side folder goes with it");
        assert!(
            claude.join("two.jsonl").exists(),
            "the other project's chat"
        );
        assert!(
            claude.join("three.jsonl").exists(),
            "a chat of no known folder"
        );
    }

    #[tokio::test]
    async fn a_folder_of_only_this_projects_chats_goes_whole_and_the_agents_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let (config, harness) = (dir.path().join("claude"), dir.path().join("harness"));
        let project = "/work/app";
        let claude = project_sessions_path(&config, project);
        write(&claude.join("c1.jsonl"), &[json!({ "cwd": project })]);
        write(&claude.join("c2.jsonl"), &[json!({ "cwd": "/work/app/" })]);
        std::fs::create_dir_all(claude.join("memory")).unwrap();
        let harness_dir = harness.join(normalize_project_path(project));
        let meta = |agent: &str, cwd: &str| json!({ "type": "harness-session", "harness": agent, "sessionId": "x", "cwd": cwd });
        write(&harness_dir.join("h1.jsonl"), &[meta("opencode", project)]);
        write(&harness_dir.join("h2.jsonl"), &[meta("deepseek", project)]);
        write(&harness_dir.join("h3.jsonl"), &[meta("opencode", project)]);

        let plan = ProjectDeletion::plan(&config, &harness, project).await;
        let chats = plan.chats();
        assert_eq!(
            chats
                .iter()
                .map(|row| (row.agent.as_str(), row.count))
                .collect::<Vec<_>>(),
            [("claude", 2), ("deepseek", 1), ("opencode", 2)]
        );
        assert_eq!(plan.kept(), 0);
        plan.apply().await.unwrap();
        assert!(!claude.exists() && !harness_dir.exists());
    }

    #[tokio::test]
    async fn a_harness_record_with_no_meta_entry_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (config, harness) = (dir.path().join("claude"), dir.path().join("harness"));
        let harness_dir = harness.join(normalize_project_path("/w"));
        write(&harness_dir.join("h.jsonl"), &[json!({ "type": "user" })]);
        let plan = ProjectDeletion::plan(&config, &harness, "/w").await;
        assert!(plan.chats().is_empty());
        assert_eq!(plan.kept(), 1);
        plan.apply().await.unwrap();
        assert!(harness_dir.join("h.jsonl").exists());
    }

    #[tokio::test]
    async fn nothing_on_disk_is_nothing_to_delete() {
        let dir = tempfile::tempdir().unwrap();
        let plan = ProjectDeletion::plan(dir.path(), dir.path(), "/gone").await;
        assert!(plan.chats().is_empty());
        assert_eq!(plan.kept(), 0);
        plan.apply().await.unwrap();
    }
}
