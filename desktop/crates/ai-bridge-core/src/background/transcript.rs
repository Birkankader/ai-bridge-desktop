//! One workflow agent's transcript, for the Background tasks detail view.
//!
//! Ports `backend/src/core/features/loadWorkflowAgentTranscript.ts` and its test (issue #347).
//!
//! The directory comes from the app but round-trips through the window, so it is revalidated:
//! it must resolve under the Claude config directory's `projects` folder, and the agent id must be
//! a plain name, so neither can reach a file elsewhere. The entries are the CLI's own lines,
//! unedited ([`crate::sessions::read_jsonl`] reads them).

use crate::search::fs::{at_or_inside, real_path, resolve};
use crate::sessions::read_jsonl::read_jsonl_entries;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A runaway or huge agent transcript must not blow up the IPC payload or the window's memory.
/// Real transcripts are tens of KB; this is a generous ceiling, not a paging scheme.
pub const MAX_ENTRIES: usize = 2000;

/// `WorkflowAgentTranscript`
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowAgentTranscript {
    pub entries: Vec<Value>,
    pub truncated: bool,
}

impl WorkflowAgentTranscript {
    fn empty() -> Self {
        Self {
            entries: Vec::new(),
            truncated: false,
        }
    }
}

/// `^[a-zA-Z0-9_-]+$`
fn is_safe_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `transcript_dir` resolved, when it lies under the projects root. A directory that does not
/// exist yet (the workflow just started) is judged by its resolved spelling.
fn resolve_transcript_dir(claude_config_dir: &Path, transcript_dir: &str) -> Option<PathBuf> {
    let projects_root = real_path(&claude_config_dir.join("projects")).ok()?;
    let resolved = resolve(Path::new(transcript_dir));
    let real = real_path(&resolved).unwrap_or(resolved);
    at_or_inside(&projects_root, &real).then_some(real)
}

/// Load `agent-<agent_id>.jsonl` from `transcript_dir`, keeping the last [`MAX_ENTRIES`] entries.
/// Anything that is not there, or not allowed, is an empty transcript.
pub async fn load_workflow_agent_transcript(
    claude_config_dir: &Path,
    transcript_dir: &str,
    agent_id: &str,
) -> WorkflowAgentTranscript {
    if transcript_dir.is_empty() || agent_id.is_empty() || !is_safe_agent_id(agent_id) {
        return WorkflowAgentTranscript::empty();
    }
    let Some(dir) = resolve_transcript_dir(claude_config_dir, transcript_dir) else {
        return WorkflowAgentTranscript::empty();
    };
    // Not present yet (a running agent that has not written its first line) is nothing to show.
    let Ok(mut entries) = read_jsonl_entries(&dir.join(format!("agent-{agent_id}.jsonl"))).await
    else {
        return WorkflowAgentTranscript::empty();
    };
    let truncated = entries.len() > MAX_ENTRIES;
    if truncated {
        entries.drain(..entries.len() - MAX_ENTRIES);
    }
    WorkflowAgentTranscript { entries, truncated }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fixture {
        _dir: tempfile::TempDir,
        config: PathBuf,
        transcript_dir: PathBuf,
    }

    /// The transcripts the Node test wrote: a finished agent, and one still writing its last line.
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let config = real_path(dir.path()).unwrap();
        let transcript_dir = config.join("projects/proj-slug/sess-1/subagents/workflows/wf_abc123");
        std::fs::create_dir_all(&transcript_dir).unwrap();
        let a1 = [
            json!({ "type": "user", "uuid": "u1", "timestamp": "2026-01-01T00:00:00.000Z",
                    "message": { "role": "user", "content": "go" } }),
            json!({ "type": "assistant", "uuid": "u2", "parentUuid": "u1",
                    "timestamp": "2026-01-01T00:00:01.000Z",
                    "message": { "role": "assistant", "content": [{ "type": "text", "text": "done" }] } }),
        ]
        .map(|entry| entry.to_string())
        .join("\n");
        std::fs::write(transcript_dir.join("agent-a1.jsonl"), a1).unwrap();
        // The trailing malformed line is a running agent's partly written last line.
        std::fs::write(
            transcript_dir.join("agent-a2.jsonl"),
            format!(
                "{}\n{{\"incomple",
                json!({ "type": "user", "uuid": "u3", "message": { "role": "user", "content": "go" } })
            ),
        )
        .unwrap();
        Fixture {
            _dir: dir,
            config,
            transcript_dir,
        }
    }

    impl Fixture {
        async fn load(&self, dir: &Path, agent: &str) -> WorkflowAgentTranscript {
            load_workflow_agent_transcript(&self.config, &dir.to_string_lossy(), agent).await
        }
    }

    #[tokio::test]
    async fn loads_a_completed_agent_transcript() {
        let f = fixture();
        let result = f.load(&f.transcript_dir, "a1").await;
        assert!(!result.truncated);
        assert_eq!(result.entries.len(), 2);
        assert_eq!(result.entries[0]["type"], "user");
        assert_eq!(result.entries[0]["uuid"], "u1");
        assert_eq!(result.entries[1]["type"], "assistant");
        assert_eq!(result.entries[1]["uuid"], "u2");
        // Entries are the CLI's, unedited.
        assert_eq!(
            result.entries[1]["message"]["content"],
            json!([{ "type": "text", "text": "done" }])
        );
    }

    #[tokio::test]
    async fn skips_a_malformed_trailing_line_while_the_agent_is_still_writing() {
        let f = fixture();
        let result = f.load(&f.transcript_dir, "a2").await;
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.entries[0]["uuid"], "u3");
    }

    #[tokio::test]
    async fn returns_empty_not_an_error_when_the_agent_file_does_not_exist_yet() {
        let f = fixture();
        let result = f.load(&f.transcript_dir, "not-started-yet").await;
        assert_eq!(result, WorkflowAgentTranscript::empty());
    }

    // `agent-<agentId>.jsonl` with `../../../../../../secret` resolves to
    // `.../projects/proj-slug/secret.jsonl`: a sibling file still under the projects root, so the
    // directory check alone would allow it. Only the agent id check rejects it.
    #[tokio::test]
    async fn rejects_an_agent_id_whose_traversal_still_lands_inside_the_projects_root() {
        let f = fixture();
        let secret = f.config.join("projects/proj-slug/secret.jsonl");
        std::fs::write(
            &secret,
            json!({ "type": "user", "message": { "role": "user", "content": "top secret" } })
                .to_string(),
        )
        .unwrap();
        let result = f.load(&f.transcript_dir, "../../../../../../secret").await;
        assert!(result.entries.is_empty());
    }

    #[tokio::test]
    async fn rejects_an_agent_id_that_escapes_the_config_dir_entirely() {
        let f = fixture();
        let result = f.load(&f.transcript_dir, "../../etc/passwd").await;
        assert!(result.entries.is_empty());
        assert!(!result.truncated);
    }

    #[tokio::test]
    async fn rejects_a_transcript_dir_outside_the_projects_root() {
        let f = fixture();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(
            outside.path().join("agent-a1.jsonl"),
            json!({ "type": "user", "message": { "role": "user", "content": "x" } }).to_string(),
        )
        .unwrap();
        let result = f.load(outside.path(), "a1").await;
        assert!(result.entries.is_empty());
    }

    #[tokio::test]
    async fn rejects_a_transcript_dir_that_climbs_out_of_the_projects_root() {
        let f = fixture();
        std::fs::write(
            f.config.join("agent-a1.jsonl"),
            json!({ "type": "user", "uuid": "outside" }).to_string(),
        )
        .unwrap();
        // Six levels up from the workflow folder is the config directory, one above `projects`.
        let mut climb = f.transcript_dir.clone();
        for _ in 0..6 {
            climb.push("..");
        }
        assert!(f.load(&climb, "a1").await.entries.is_empty());
    }

    #[tokio::test]
    async fn an_empty_directory_or_agent_id_is_an_empty_transcript() {
        let f = fixture();
        assert!(f.load(Path::new(""), "a1").await.entries.is_empty());
        assert!(f.load(&f.transcript_dir, "").await.entries.is_empty());
    }

    #[tokio::test]
    async fn a_projects_folder_that_does_not_exist_is_an_empty_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let result = load_workflow_agent_transcript(dir.path(), "/anywhere", "a1").await;
        assert_eq!(result, WorkflowAgentTranscript::empty());
    }

    #[tokio::test]
    async fn truncates_and_flags_truncated_when_entries_exceed_the_cap_keeping_the_tail() {
        let f = fixture();
        let big_dir = f
            .config
            .join("projects/proj-slug/sess-2/subagents/workflows/wf_big");
        std::fs::create_dir_all(&big_dir).unwrap();
        let lines: Vec<String> = (0..2005)
            .map(|i| {
                json!({ "type": "user", "uuid": format!("u{i}"),
                        "message": { "role": "user", "content": i.to_string() } })
                .to_string()
            })
            .collect();
        std::fs::write(big_dir.join("agent-big.jsonl"), lines.join("\n")).unwrap();

        let result = f.load(&big_dir, "big").await;
        assert!(result.truncated);
        assert_eq!(result.entries.len(), 2000);
        // The most recent entries are kept, not the oldest.
        assert_eq!(result.entries[0]["uuid"], "u5");
        assert_eq!(result.entries[1999]["uuid"], "u2004");
    }

    #[tokio::test]
    async fn a_directory_that_does_not_exist_yet_under_the_root_is_just_empty() {
        let f = fixture();
        let future = f
            .config
            .join("projects/proj-slug/sess-9/subagents/workflows/wf_new");
        assert!(f.load(&future, "a1").await.entries.is_empty());
    }
}
