//! Where a session's transcript lives: Claude's projects directory, or the ACP bridge's record of a
//! conversation that ran on a third-party harness.
//!
//! Ports `getProjectSessionsPath.ts` (through [`crate::projects::project_sessions_path`], which R0
//! already has) and the read side of `backend/src/core/features/harness-sessions.ts`:
//! `getHarnessSessionsPath`, `isHarnessSessionsPath`, `parseHarnessMeta`, `readHarnessOfTranscript`
//! and `resolveSessionFile`. The ACP harnesses themselves (spawning them, writing their
//! transcripts) are R3; what the session list, the history and the delete/rename handlers need is
//! to find and read a transcript whichever runtime wrote it, so that is all that is here.
//!
//! The harness tree is `~/.ai-bridge/harness-sessions/<normalized working dir>/<id>.jsonl`. It is
//! ours, never inside `CLAUDE_CONFIG_DIR`: nothing of Claude's is edited or imitated in its own
//! directory. A request chooses the Claude directory from the working directory's settings
//! (`AppSettings::claude_config_dir(Some(working_dir))`), so a [`SessionLocations`] is per request.

use crate::paths::Paths;
use crate::projects::{normalize_project_path, project_sessions_path};
use crate::services::Services;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// `claude` is the Claude Code CLI itself; the others speak ACP (`shared/harness.ts`).
pub const HARNESS_IDS: [&str; 3] = ["claude", "opencode", "deepseek"];

/// A harness whose transcript has no meta entry counts as OpenCode (`resolveSessionFile`).
const DEFAULT_ACP_HARNESS: &str = "opencode";

/// The entry type that opens every harness transcript.
pub const HARNESS_META_TYPE: &str = "harness-session";

/// How much of a transcript's head is read for its harness; the meta entry is its first line.
const META_HEAD_BYTES: usize = 16 * 1024;

fn is_acp_harness(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|id| id != "claude" && HARNESS_IDS.contains(&id))
}

/// The last meta entry in a transcript's text, or `None` when it has none. A torn last line is
/// expected while the bridge is writing; it is skipped.
pub fn parse_harness_meta(text: &str) -> Option<Map<String, Value>> {
    let mut meta = None;
    for line in text.split('\n') {
        if !line.contains(HARNESS_META_TYPE) {
            continue;
        }
        let Ok(Value::Object(entry)) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry.get("type").and_then(Value::as_str) == Some(HARNESS_META_TYPE)
            && entry.get("harness").is_some_and(is_acp_harness)
        {
            meta = Some(entry);
        }
    }
    meta
}

fn harness_of_meta(meta: Option<&Map<String, Value>>) -> String {
    meta.and_then(|m| m.get("harness"))
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_ACP_HARNESS)
        .to_owned()
}

/// A session's transcript, wherever it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSessionFile {
    /// Directory holding the transcript (also where per-directory side files live).
    pub dir: PathBuf,
    pub file: PathBuf,
    /// `claude`, `opencode` or `deepseek`.
    pub harness: String,
    pub exists: bool,
}

#[derive(Debug, Clone)]
pub struct SessionLocations {
    claude_config_dir: PathBuf,
    harness_root: PathBuf,
}

impl SessionLocations {
    pub fn new(claude_config_dir: impl Into<PathBuf>, paths: &Paths) -> Self {
        Self {
            claude_config_dir: claude_config_dir.into(),
            harness_root: paths.data_dir().join("harness-sessions"),
        }
    }

    /// The locations a request about `working_dir` reads: the Claude config directory that
    /// project's settings select (project over global over the inherited value over `~/.claude`).
    pub async fn for_request(services: &Services, working_dir: Option<&str>) -> Self {
        Self::new(
            services.settings.claude_config_dir(working_dir).await,
            &services.paths,
        )
    }

    pub fn claude_config_dir(&self) -> &Path {
        &self.claude_config_dir
    }

    /// `~/.ai-bridge/harness-sessions`
    pub fn harness_root(&self) -> &Path {
        &self.harness_root
    }

    /// `<claude config dir>/projects/<normalized working dir>`
    pub fn claude_sessions_path(&self, working_dir: &str) -> PathBuf {
        project_sessions_path(&self.claude_config_dir, working_dir)
    }

    /// The per-project harness directory, named exactly as the Claude projects directory is.
    pub fn harness_sessions_path(&self, working_dir: &str) -> PathBuf {
        self.harness_root.join(normalize_project_path(working_dir))
    }

    /// True for a sessions directory inside the harness tree rather than Claude's.
    pub fn is_harness_sessions_path(&self, sessions_path: &Path) -> bool {
        sessions_path.starts_with(&self.harness_root)
    }

    /// The harness a transcript in the harness tree was recorded on, read from its head only, so
    /// listing a page of sessions does not read whole transcripts.
    pub async fn read_harness_of_transcript(&self, file: &Path) -> String {
        let file = file.to_owned();
        let head = tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let mut buffer = Vec::with_capacity(META_HEAD_BYTES);
            std::fs::File::open(&file)
                .and_then(|f| f.take(META_HEAD_BYTES as u64).read_to_end(&mut buffer))
                .map(|_| buffer)
        })
        .await;
        match head {
            Ok(Ok(bytes)) => {
                harness_of_meta(parse_harness_meta(&String::from_utf8_lossy(&bytes)).as_ref())
            }
            _ => DEFAULT_ACP_HARNESS.to_owned(),
        }
    }

    /// Find a session's transcript, whichever runtime wrote it.
    ///
    /// Claude's directory is checked first, because that is where nearly every session lives and
    /// its CLI owns those ids. A session found in neither place is reported at the Claude path,
    /// which keeps every caller's "not found" behaviour what it was before harnesses existed.
    pub async fn resolve_session_file(
        &self,
        working_dir: &str,
        session_id: &str,
    ) -> ResolvedSessionFile {
        let claude_dir = self.claude_sessions_path(working_dir);
        let claude_file = claude_dir.join(format!("{session_id}.jsonl"));
        if tokio::fs::try_exists(&claude_file).await.unwrap_or(false) {
            return ResolvedSessionFile {
                dir: claude_dir,
                file: claude_file,
                harness: "claude".into(),
                exists: true,
            };
        }

        let harness_dir = self.harness_sessions_path(working_dir);
        let harness_file = harness_dir.join(format!("{session_id}.jsonl"));
        if tokio::fs::try_exists(&harness_file).await.unwrap_or(false) {
            let meta = tokio::fs::read_to_string(&harness_file)
                .await
                .ok()
                .and_then(|text| parse_harness_meta(&text));
            return ResolvedSessionFile {
                dir: harness_dir,
                file: harness_file,
                harness: harness_of_meta(meta.as_ref()),
                exists: true,
            };
        }
        ResolvedSessionFile {
            dir: claude_dir,
            file: claude_file,
            harness: "claude".into(),
            exists: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn locations(dir: &tempfile::TempDir) -> SessionLocations {
        SessionLocations::new(
            dir.path().join("claude"),
            &Paths::new(dir.path().join("home")),
        )
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn both_trees_name_a_project_the_same_way() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        assert_eq!(
            locations
                .claude_sessions_path("C:\\Users\\me\\app")
                .file_name()
                .unwrap(),
            "C--Users-me-app"
        );
        assert_eq!(
            locations
                .harness_sessions_path("C:\\Users\\me\\app")
                .file_name()
                .unwrap(),
            "C--Users-me-app"
        );
        assert!(locations
            .harness_sessions_path("/a")
            .starts_with(dir.path().join("home/.ai-bridge/harness-sessions")));
    }

    #[test]
    fn a_directory_in_the_harness_tree_is_recognised_and_claudes_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        assert!(locations.is_harness_sessions_path(&locations.harness_sessions_path("/a")));
        assert!(locations.is_harness_sessions_path(locations.harness_root()));
        assert!(!locations.is_harness_sessions_path(&locations.claude_sessions_path("/a")));
    }

    #[test]
    fn the_last_valid_meta_entry_wins_and_claude_is_never_a_harness() {
        let text = [
            json!({ "type": "harness-session", "harness": "opencode", "sessionId": "s" }),
            json!({ "type": "user", "text": "harness-session" }),
            json!({ "type": "harness-session", "harness": "claude" }),
            json!({ "type": "harness-session", "harness": "deepseek", "agentSessionId": "a-2" }),
        ]
        .map(|v| v.to_string())
        .join("\n");
        let meta = parse_harness_meta(&format!("{text}\n{{\"type\":\"harness-sess")).unwrap();
        assert_eq!(meta["harness"], "deepseek");
        assert_eq!(meta["agentSessionId"], "a-2");
        assert!(parse_harness_meta("{\"type\":\"user\"}").is_none());
    }

    #[tokio::test]
    async fn a_claude_transcript_resolves_to_the_claude_directory() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        let file = locations.claude_sessions_path("/w").join("s1.jsonl");
        write(&file, "{}\n");
        let resolved = locations.resolve_session_file("/w", "s1").await;
        assert_eq!(
            resolved,
            ResolvedSessionFile {
                dir: locations.claude_sessions_path("/w"),
                file,
                harness: "claude".into(),
                exists: true
            }
        );
    }

    #[tokio::test]
    async fn claude_is_checked_first_when_both_trees_hold_the_id() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        write(
            &locations.claude_sessions_path("/w").join("s1.jsonl"),
            "{}\n",
        );
        write(
            &locations.harness_sessions_path("/w").join("s1.jsonl"),
            "{}\n",
        );
        assert_eq!(
            locations.resolve_session_file("/w", "s1").await.harness,
            "claude"
        );
    }

    #[tokio::test]
    async fn a_harness_transcript_resolves_with_the_harness_that_recorded_it() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        let file = locations.harness_sessions_path("/w").join("h1.jsonl");
        write(
            &file,
            &format!(
                "{}\n",
                json!({ "type": "harness-session", "harness": "deepseek", "sessionId": "h1" })
            ),
        );
        let resolved = locations.resolve_session_file("/w", "h1").await;
        assert!(resolved.exists);
        assert_eq!(resolved.harness, "deepseek");
        assert_eq!(resolved.dir, locations.harness_sessions_path("/w"));
        assert_eq!(
            locations.read_harness_of_transcript(&file).await,
            "deepseek"
        );
    }

    #[tokio::test]
    async fn a_harness_transcript_without_a_meta_entry_counts_as_opencode() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        let file = locations.harness_sessions_path("/w").join("h2.jsonl");
        write(&file, "{\"type\":\"user\"}\n");
        assert_eq!(
            locations.resolve_session_file("/w", "h2").await.harness,
            "opencode"
        );
        assert_eq!(
            locations.read_harness_of_transcript(&file).await,
            "opencode"
        );
        assert_eq!(
            locations
                .read_harness_of_transcript(&dir.path().join("missing.jsonl"))
                .await,
            "opencode"
        );
    }

    #[tokio::test]
    async fn a_session_found_nowhere_is_reported_at_the_claude_path() {
        let dir = tempfile::tempdir().unwrap();
        let locations = locations(&dir);
        let resolved = locations.resolve_session_file("/w", "nope").await;
        assert!(!resolved.exists);
        assert_eq!(resolved.harness, "claude");
        assert_eq!(
            resolved.file,
            locations.claude_sessions_path("/w").join("nope.jsonl")
        );
    }
}
