//! The project list: derived from `<claude config dir>/projects`, which belongs to the CLI, and
//! joined by [`merge_projects`] with the built-in agent's projects and the folders the user added.
//!
//! Ports `backend/src/core/features/getProjectsList.ts` and `getProjectsList.test.ts`, and
//! `getProjectSessionsPath.ts` (the folder name of a project under `projects/`).
//!
//! A folder under `projects/` is named after one working directory whose non-alphanumeric
//! characters were all flattened to `-`, so the name cannot be decoded back into a path; the
//! `cwd` field inside a transcript is the only answer. Resolving a project therefore costs one
//! transcript (the newest), not the whole folder (#392).

use super::working_dir::{is_same_working_dir, working_dir_name};
use crate::settings::atomic_json::read_text_lossy;
use crate::time::{iso_from_millis, millis_from_iso, now_millis};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tokio::io::{AsyncBufReadExt, BufReader};

/// One row of the picker, in the key order the Node backend produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectEntry {
    /// Folder name (project name).
    pub name: String,
    /// Full path (working directory), exactly as the CLI recorded it.
    pub path: String,
    #[serde(rename = "sessionCount")]
    pub session_count: usize,
    /// Most recent activity - the newest session's last write. Drives "recent" order.
    #[serde(rename = "lastModified")]
    pub last_modified: String,
    /// Earliest known session for this project. Drives "created" order (#392).
    #[serde(rename = "createdAt")]
    pub created_at: String,
}

/// The list a user sees: [entries] with one row per folder (however its path is spelled), without
/// the [hidden] folders, newest activity first. A folder found in several places keeps the spelling
/// and name of its first row, adds up its sessions, and spans all of its dates.
pub fn merge_projects(entries: Vec<ProjectEntry>, hidden: &[String]) -> Vec<ProjectEntry> {
    let millis = |iso: &str| millis_from_iso(iso).unwrap_or(0);
    let mut merged: Vec<ProjectEntry> = Vec::new();
    for entry in entries {
        if hidden
            .iter()
            .any(|path| is_same_working_dir(path, &entry.path))
        {
            continue;
        }
        let known = merged
            .iter_mut()
            .find(|row| is_same_working_dir(&row.path, &entry.path));
        let Some(row) = known else {
            merged.push(entry);
            continue;
        };
        row.session_count += entry.session_count;
        if millis(&entry.last_modified) > millis(&row.last_modified) {
            row.last_modified = entry.last_modified;
        }
        if millis(&entry.created_at) < millis(&row.created_at) {
            row.created_at = entry.created_at;
        }
    }
    merged.sort_by_key(|row| std::cmp::Reverse(millis(&row.last_modified)));
    merged
}

/// OS-neutral path normalization: every non-alphanumeric character becomes `-`.
pub fn normalize_project_path(working_dir: &str) -> String {
    working_dir
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// `<claude config dir>/projects/<normalized working dir>`.
///
/// (The Linux-only conversion of `//wsl.localhost/...` UNC paths in the Node version served a
/// backend running inside WSL; the desktop app runs on the machine that owns the paths.)
pub fn project_sessions_path(claude_config_dir: &Path, working_dir: &str) -> PathBuf {
    claude_config_dir
        .join("projects")
        .join(normalize_project_path(working_dir))
}

/// The working directory recorded in a session transcript, or `None` when the file holds none.
///
/// Reads until it finds a `cwd`, with no line budget: over 470 real transcripts the first `cwd`
/// sits at a median byte offset of ~3.28 MB, because the third line of a transcript is routinely a
/// single JSON object several megabytes long. Capping the scan only makes it likelier to come back
/// empty; the cost is dominated by reading and parsing that one huge line either way.
pub(crate) async fn read_cwd_from_jsonl(file: &Path) -> std::io::Result<Option<String>> {
    let reader = BufReader::new(tokio::fs::File::open(file).await?);
    let mut lines = reader.split(b'\n');
    while let Some(line) = lines.next_segment().await? {
        // Parsing a multi-megabyte line is the expensive part, so skip lines that cannot carry the
        // field at all.
        if !contains_subslice(&line, b"\"cwd\"") {
            continue;
        }
        let Ok(Value::Object(entry)) = serde_json::from_slice::<Value>(&line) else {
            continue; // malformed line, skip
        };
        if let Some(cwd) = entry
            .get("cwd")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
        {
            return Ok(Some(cwd.to_owned()));
        }
    }
    Ok(None)
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn millis_of(time: SystemTime) -> i64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(|e| -(e.duration().as_millis() as i64))
}

/// The project entry for a transcript folder that has no usable `sessions-index.json`, resolved
/// without opening every transcript in it.
///
/// The newest transcript is tried first, and the next one only if that one holds no `cwd` at all
/// (of 471 transcripts measured, 4 had none, all tiny files from a session that ended before
/// anything was recorded). The count comes from the number of `.jsonl` files and the timestamps
/// from their metadata. A folder that holds more than one `cwd` (a renamed or moved project)
/// resolves to the newest one only.
async fn build_entries_from_jsonl(folder: &Path) -> Vec<ProjectEntry> {
    let Ok(mut dir) = tokio::fs::read_dir(folder).await else {
        return Vec::new();
    };
    struct Transcript {
        file: PathBuf,
        mtime_ms: i64,
        birth_ms: i64,
    }
    let mut transcripts: Vec<Transcript> = Vec::new();
    while let Ok(Some(entry)) = dir.next_entry().await {
        let name = entry.file_name();
        if !name.to_string_lossy().ends_with(".jsonl") {
            continue;
        }
        // birthtime rides along on the same stat call; some filesystems do not report it, and a
        // missing creation time is a worse answer than an approximate one, so mtime stands in.
        let Ok(meta) = entry.metadata().await else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let mtime_ms = millis_of(modified);
        let birth_ms = meta
            .created()
            .ok()
            .map(millis_of)
            .filter(|ms| *ms != 0)
            .unwrap_or(mtime_ms);
        transcripts.push(Transcript {
            file: entry.path(),
            mtime_ms,
            birth_ms,
        });
    }
    if transcripts.is_empty() {
        return Vec::new();
    }
    // Newest first; equal times keep a stable, name-based order.
    transcripts.sort_by(|a, b| a.file.cmp(&b.file));
    transcripts.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms));
    let created_at_ms = transcripts.iter().map(|t| t.birth_ms).min().unwrap_or(0);

    let mut project_path = None;
    for transcript in &transcripts {
        if let Ok(Some(cwd)) = read_cwd_from_jsonl(&transcript.file).await {
            project_path = Some(cwd);
            break; // an unreadable transcript just tries the next one
        }
    }
    let Some(project_path) = project_path else {
        return Vec::new();
    };
    vec![ProjectEntry {
        name: working_dir_name(&project_path),
        path: project_path,
        session_count: transcripts.len(),
        last_modified: iso_from_millis(transcripts[0].mtime_ms),
        created_at: iso_from_millis(created_at_ms),
    }]
}

/// The projects Claude Code has sessions for, newest activity first.
pub async fn get_projects_list(claude_config_dir: &Path) -> Vec<ProjectEntry> {
    let projects_dir = claude_config_dir.join("projects");
    let mut dir = match tokio::fs::read_dir(&projects_dir).await {
        Ok(dir) => dir,
        Err(e) => {
            if e.kind() != ErrorKind::NotFound {
                tracing::error!(error = %e, "error reading the projects list");
            }
            return Vec::new();
        }
    };
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    while let Ok(Some(entry)) = dir.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.file_type().await.is_ok_and(|t| t.is_dir()) {
            continue;
        }
        folders.push((name, entry.path()));
    }
    folders.sort_by(|a, b| a.0.cmp(&b.0));

    let mut projects: Vec<ProjectEntry> = Vec::new();
    for (_, folder) in folders {
        let index = read_text_lossy(&folder.join("sessions-index.json"))
            .await
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let Some(index) = index else {
            // No sessions-index.json -> JSONL fallback; no actual sessions -> skip.
            projects.extend(build_entries_from_jsonl(&folder).await);
            continue;
        };

        let entries: Vec<&Value> = index
            .get("entries")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter(|e| !is_truthy(e.get("isSidechain")))
                    .collect()
            })
            .unwrap_or_default();
        if entries.is_empty() {
            projects.extend(build_entries_from_jsonl(&folder).await);
            continue;
        }

        // Aggregate projectPath -> { count, lastModified, createdAt }. `modified` and `created`
        // answer different questions: "recent" order needs the max modified, "created" order the
        // min created. An entry missing one of them uses the value it does have.
        struct Group {
            count: usize,
            last_modified: i64,
            created_at: i64,
        }
        let mut order: Vec<String> = Vec::new();
        let mut grouped: HashMap<String, Group> = HashMap::new();
        for entry in entries {
            let Some(project_path) = entry
                .get("projectPath")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty())
            else {
                continue;
            };
            let date = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .and_then(millis_from_iso)
            };
            let modified = date("modified")
                .or_else(|| date("created"))
                .unwrap_or_else(now_millis);
            let created = date("created").unwrap_or(modified);
            match grouped.get_mut(project_path) {
                Some(group) => {
                    group.count += 1;
                    group.last_modified = group.last_modified.max(modified);
                    group.created_at = group.created_at.min(created);
                }
                None => {
                    order.push(project_path.to_owned());
                    grouped.insert(
                        project_path.to_owned(),
                        Group {
                            count: 1,
                            last_modified: modified,
                            created_at: created,
                        },
                    );
                }
            }
        }
        if grouped.is_empty() {
            // Only entries without a projectPath -> JSONL fallback.
            projects.extend(build_entries_from_jsonl(&folder).await);
            continue;
        }
        for project_path in order {
            let group = &grouped[&project_path];
            projects.push(ProjectEntry {
                name: working_dir_name(&project_path),
                session_count: group.count,
                last_modified: iso_from_millis(group.last_modified),
                created_at: iso_from_millis(group.created_at),
                path: project_path,
            });
        }
    }

    // Sort by lastModified, descending. ISO strings of equal precision sort like their instants,
    // and the sort is stable, so ties keep folder order.
    projects.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));
    projects
}

/// JavaScript truthiness of an optional JSON value (`!e.isSidechain`).
fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn row(path: &str, count: usize, last: &str, created: &str) -> ProjectEntry {
        ProjectEntry {
            name: working_dir_name(path),
            path: path.to_owned(),
            session_count: count,
            last_modified: last.to_owned(),
            created_at: created.to_owned(),
        }
    }

    #[test]
    fn merge_projects_keeps_one_row_per_folder_newest_first_without_the_hidden_ones() {
        let merged = merge_projects(
            vec![
                row(
                    "/a",
                    2,
                    "2026-01-02T00:00:00.000Z",
                    "2026-01-01T00:00:00.000Z",
                ),
                row(
                    "/b",
                    1,
                    "2026-01-03T00:00:00.000Z",
                    "2026-01-03T00:00:00.000Z",
                ),
                row(
                    "/hidden",
                    9,
                    "2026-01-09T00:00:00.000Z",
                    "2026-01-09T00:00:00.000Z",
                ),
                row(
                    "/a",
                    3,
                    "2026-01-05T00:00:00.000Z",
                    "2025-12-01T00:00:00.000Z",
                ),
            ],
            &["/hidden".to_owned()],
        );
        assert_eq!(
            merged,
            vec![
                row(
                    "/a",
                    5,
                    "2026-01-05T00:00:00.000Z",
                    "2025-12-01T00:00:00.000Z"
                ),
                row(
                    "/b",
                    1,
                    "2026-01-03T00:00:00.000Z",
                    "2026-01-03T00:00:00.000Z"
                ),
            ]
        );
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        config: PathBuf,
        projects: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().to_path_buf();
        let projects = config.join("projects");
        std::fs::create_dir_all(&projects).unwrap();
        Fixture {
            _dir: dir,
            config,
            projects,
        }
    }

    /// Write a transcript and pin its mtime, since selection is by mtime.
    fn write_transcript(
        f: &Fixture,
        folder: &str,
        name: &str,
        lines: &[Value],
        mtime_secs: u64,
    ) -> PathBuf {
        let folder_path = f.projects.join(folder);
        std::fs::create_dir_all(&folder_path).unwrap();
        let file = folder_path.join(name);
        let text = lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&file, text).unwrap();
        set_mtime(&file, mtime_secs);
        file
    }

    fn set_mtime(file: &Path, secs: u64) {
        let handle = std::fs::OpenOptions::new().write(true).open(file).unwrap();
        handle
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn the_folder_name_flattens_every_non_alphanumeric_character() {
        assert_eq!(normalize_project_path("/Users/me/app"), "-Users-me-app");
        assert_eq!(
            normalize_project_path("C:\\Users\\me\\my_app.v2"),
            "C--Users-me-my-app-v2"
        );
        assert_eq!(
            project_sessions_path(Path::new("/c"), "/a/b"),
            Path::new("/c").join("projects").join("-a-b")
        );
    }

    #[tokio::test]
    async fn finds_a_cwd_that_sits_far_past_the_first_ten_lines() {
        let f = fixture();
        let mut lines: Vec<Value> = (0..40)
            .map(|i| json!({ "type": "meta", "seq": i }))
            .collect();
        lines.push(json!({ "type": "user", "cwd": "/home/user/deep-project" }));
        write_transcript(
            &f,
            "-home-user-deep-project",
            "a.jsonl",
            &lines,
            1_700_000_000,
        );

        let projects = get_projects_list(&f.config).await;

        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].path, "/home/user/deep-project");
        assert_eq!(projects[0].name, "deep-project");
    }

    #[tokio::test]
    async fn ignores_an_escaped_field_name_in_conversation_text() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-real",
            "a.jsonl",
            &[
                json!({ "type": "assistant", "text": "the entry carries \"cwd\": \"/quoted/from/chat\" as a field" }),
                json!({ "type": "user", "cwd": "/home/user/real" }),
            ],
            1_700_000_000,
        );
        let projects = get_projects_list(&f.config).await;
        assert_eq!(projects[0].path, "/home/user/real");
    }

    #[tokio::test]
    async fn takes_the_entrys_own_cwd_when_a_nested_object_carries_one_too() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-real",
            "a.jsonl",
            &[json!({
                "type": "user",
                "toolUse": { "name": "Bash", "input": { "command": "ls", "cwd": "/tmp/tool-scratch" } },
                "cwd": "/home/user/real"
            })],
            1_700_000_000,
        );
        assert_eq!(
            get_projects_list(&f.config).await[0].path,
            "/home/user/real"
        );
    }

    #[tokio::test]
    async fn keeps_looking_past_nested_or_null_cwd_lines() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-real",
            "a.jsonl",
            &[
                json!({ "type": "assistant", "toolUse": { "input": { "cwd": "/tmp/tool-scratch" } } }),
                json!({ "type": "meta", "note": "cwd is recorded per entry", "cwd": null }),
                json!({ "type": "user", "cwd": "/home/user/real" }),
            ],
            1_700_000_000,
        );
        assert_eq!(
            get_projects_list(&f.config).await[0].path,
            "/home/user/real"
        );
    }

    #[tokio::test]
    async fn reads_a_path_whose_characters_need_escaping() {
        let f = fixture();
        let weird = "/home/user/a \"quoted\" \\ dir";
        write_transcript(
            &f,
            "-home-user-weird",
            "a.jsonl",
            &[json!({ "type": "user", "cwd": weird })],
            1_700_000_000,
        );
        assert_eq!(get_projects_list(&f.config).await[0].path, weird);
    }

    #[tokio::test]
    async fn reads_only_the_newest_transcript_leaving_the_rest_unopened() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-app",
            "old.jsonl",
            &[json!({ "cwd": "/home/user/OLD" })],
            1_600_000_000,
        );
        write_transcript(
            &f,
            "-home-user-app",
            "new.jsonl",
            &[json!({ "cwd": "/home/user/app" })],
            1_700_000_000,
        );
        let projects = get_projects_list(&f.config).await;
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].path, "/home/user/app");
    }

    #[tokio::test]
    async fn falls_through_to_the_next_transcript_when_the_newest_holds_no_cwd() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-app",
            "empty.jsonl",
            &[json!({ "type": "summary" })],
            1_700_000_000,
        );
        write_transcript(
            &f,
            "-home-user-app",
            "older.jsonl",
            &[json!({ "cwd": "/home/user/app" })],
            1_600_000_000,
        );
        assert_eq!(get_projects_list(&f.config).await[0].path, "/home/user/app");
    }

    #[tokio::test]
    async fn counts_sessions_by_transcript_file_including_ones_with_no_cwd() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-app",
            "a.jsonl",
            &[json!({ "cwd": "/home/user/app" })],
            1_700_000_000,
        );
        write_transcript(
            &f,
            "-home-user-app",
            "b.jsonl",
            &[json!({ "type": "summary" })],
            1_600_000_000,
        );
        write_transcript(
            &f,
            "-home-user-app",
            "c.jsonl",
            &[json!({ "type": "summary" })],
            1_500_000_000,
        );
        std::fs::write(
            f.projects.join("-home-user-app/notes.txt"),
            "not a transcript",
        )
        .unwrap();
        assert_eq!(get_projects_list(&f.config).await[0].session_count, 3);
    }

    #[tokio::test]
    async fn takes_last_modified_from_the_newest_transcript_mtime() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-app",
            "a.jsonl",
            &[json!({ "cwd": "/home/user/app" })],
            1_600_000_000,
        );
        write_transcript(
            &f,
            "-home-user-app",
            "b.jsonl",
            &[json!({ "cwd": "/home/user/app" })],
            1_700_000_000,
        );
        assert_eq!(
            get_projects_list(&f.config).await[0].last_modified,
            "2023-11-14T22:13:20.000Z"
        );
    }

    #[tokio::test]
    async fn skips_a_folder_whose_transcripts_hold_no_cwd_at_all() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-ghost",
            "a.jsonl",
            &[json!({ "type": "summary" })],
            1_700_000_000,
        );
        std::fs::create_dir_all(f.projects.join("-home-user-empty")).unwrap();
        std::fs::create_dir_all(f.projects.join(".hidden")).unwrap();
        assert!(get_projects_list(&f.config).await.is_empty());
    }

    #[tokio::test]
    async fn sorts_projects_by_last_modified_newest_first() {
        let f = fixture();
        write_transcript(
            &f,
            "-a",
            "a.jsonl",
            &[json!({ "cwd": "/p/a" })],
            1_600_000_000,
        );
        write_transcript(
            &f,
            "-b",
            "b.jsonl",
            &[json!({ "cwd": "/p/b" })],
            1_700_000_000,
        );
        write_transcript(
            &f,
            "-c",
            "c.jsonl",
            &[json!({ "cwd": "/p/c" })],
            1_650_000_000,
        );
        let names: Vec<_> = get_projects_list(&f.config)
            .await
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, vec!["b", "c", "a"]);
    }

    #[tokio::test]
    async fn a_missing_projects_directory_is_an_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        assert!(get_projects_list(dir.path()).await.is_empty());
    }

    #[tokio::test]
    async fn still_prefers_sessions_index_json_when_the_folder_has_one() {
        let f = fixture();
        write_transcript(
            &f,
            "-home-user-app",
            "a.jsonl",
            &[json!({ "cwd": "/from/transcript" })],
            1_700_000_000,
        );
        std::fs::write(
            f.projects.join("-home-user-app/sessions-index.json"),
            json!({
                "entries": [
                    { "projectPath": "/home/user/app", "modified": "2024-01-02T00:00:00.000Z", "created": "2024-01-01T00:00:00.000Z" },
                    { "projectPath": "/home/user/app", "modified": "2024-03-02T00:00:00.000Z", "created": "2024-02-01T00:00:00.000Z" },
                    { "projectPath": "/home/user/side", "isSidechain": true, "modified": "2024-05-01T00:00:00.000Z" }
                ]
            })
            .to_string(),
        )
        .unwrap();
        let projects = get_projects_list(&f.config).await;
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].path, "/home/user/app");
        assert_eq!(projects[0].session_count, 2);
        // the minimum created and the maximum modified across entries
        assert_eq!(projects[0].created_at, "2024-01-01T00:00:00.000Z");
        assert_eq!(projects[0].last_modified, "2024-03-02T00:00:00.000Z");
    }

    // `readFile(..., 'utf-8')` replaces bad bytes, so an index with one stray byte in a title is still
    // an index (strict decoding would have thrown it away for the transcript scan).
    #[tokio::test]
    async fn an_index_with_bytes_that_are_not_utf8_is_still_used() {
        let f = fixture();
        std::fs::create_dir_all(f.projects.join("-p")).unwrap();
        let mut bytes = br#"{"entries":[{"projectPath":"/p/index","firstPrompt":""#.to_vec();
        bytes.extend_from_slice(&[0xFC, 0xFE]);
        bytes.extend_from_slice(br#"","modified":"2024-02-01T00:00:00.000Z"}]}"#);
        std::fs::write(f.projects.join("-p/sessions-index.json"), bytes).unwrap();
        let projects = get_projects_list(&f.config).await;
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].path, "/p/index");
        assert_eq!(projects[0].last_modified, "2024-02-01T00:00:00.000Z");
    }

    #[tokio::test]
    async fn an_index_entry_missing_one_date_uses_the_other() {
        let f = fixture();
        std::fs::create_dir_all(f.projects.join("-p")).unwrap();
        std::fs::write(
            f.projects.join("-p/sessions-index.json"),
            json!({ "entries": [
                { "projectPath": "/p/only-created", "created": "2024-01-01T00:00:00.000Z" },
                { "projectPath": "/p/only-modified", "modified": "2024-02-01T00:00:00.000Z" }
            ] })
            .to_string(),
        )
        .unwrap();
        let projects = get_projects_list(&f.config).await;
        let by_name = |name: &str| projects.iter().find(|p| p.name == name).unwrap();
        assert_eq!(
            by_name("only-created").last_modified,
            "2024-01-01T00:00:00.000Z"
        );
        assert_eq!(
            by_name("only-created").created_at,
            "2024-01-01T00:00:00.000Z"
        );
        assert_eq!(
            by_name("only-modified").created_at,
            "2024-02-01T00:00:00.000Z"
        );
    }

    #[tokio::test]
    async fn a_folder_with_an_index_of_only_sidechains_falls_back_to_the_transcripts() {
        let f = fixture();
        write_transcript(
            &f,
            "-p",
            "a.jsonl",
            &[json!({ "cwd": "/from/transcript" })],
            1_700_000_000,
        );
        std::fs::write(
            f.projects.join("-p/sessions-index.json"),
            json!({ "entries": [{ "projectPath": "/x", "isSidechain": true }] }).to_string(),
        )
        .unwrap();
        assert_eq!(
            get_projects_list(&f.config).await[0].path,
            "/from/transcript"
        );
    }

    #[tokio::test]
    async fn a_windows_working_directory_takes_its_name_from_the_last_segment() {
        let f = fixture();
        write_transcript(
            &f,
            "C--Users-me-my-app",
            "a.jsonl",
            &[json!({ "cwd": "C:\\Users\\me\\my-app" })],
            1_700_000_000,
        );
        let projects = get_projects_list(&f.config).await;
        assert_eq!(projects[0].name, "my-app");
        assert_eq!(projects[0].path, "C:\\Users\\me\\my-app");
    }

    #[tokio::test]
    async fn created_at_takes_the_earliest_transcript_birth_and_may_differ_from_last_modified() {
        let f = fixture();
        write_transcript(
            &f,
            "-p",
            "a.jsonl",
            &[json!({ "cwd": "/p" })],
            1_600_000_000,
        );
        write_transcript(
            &f,
            "-p",
            "b.jsonl",
            &[json!({ "cwd": "/p" })],
            1_700_000_000,
        );
        let project = &get_projects_list(&f.config).await[0];
        // Files were just created, so their birth times are "now" (or the mtime where the file
        // system reports none); either way createdAt is a valid ISO instant and never after now.
        assert!(millis_from_iso(&project.created_at).is_some());
        assert!(millis_from_iso(&project.created_at).unwrap() <= now_millis() + 1_000);
        assert_eq!(project.last_modified, "2023-11-14T22:13:20.000Z");
    }

    #[test]
    fn the_serialized_row_has_the_node_key_order() {
        let row = ProjectEntry {
            name: "n".into(),
            path: "/n".into(),
            session_count: 2,
            last_modified: "L".into(),
            created_at: "C".into(),
        };
        assert_eq!(
            serde_json::to_string(&row).unwrap(),
            r#"{"name":"n","path":"/n","sessionCount":2,"lastModified":"L","createdAt":"C"}"#
        );
    }
}
