//! Finding the output file of a background task by its id.
//!
//! Ports `backend/src/core/handlers/findBackgroundTaskOutputPath.ts` and its test.
//!
//! The CLI writes a task's output at `<tmp>/claude-<uid>/<project key>/<runtime id>/tasks/<task
//! id>.output`, where the project key is the working directory with every character outside
//! `[a-zA-Z0-9_-]` turned into `-`. A task that ran in several runtimes has one file in each; the
//! newest wins. There is no uid-keyed layout on Windows, so the lookup declines there instead of
//! guessing.

use crate::search::fs::real_path;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// `^[a-zA-Z0-9_-]+$`
fn is_safe_task_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A Unix absolute path or a Windows drive path.
fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'/' || bytes[2] == b'\\'))
}

/// The working directory as the CLI names its folders: every UTF-16 unit outside
/// `[a-zA-Z0-9_-]` becomes `-` (so one character beyond the BMP becomes two).
fn sanitize_project_key(working_dir: &str) -> String {
    let mut key = String::with_capacity(working_dir.len());
    for c in working_dir.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            key.push(c);
        } else {
            key.extend(std::iter::repeat_n('-', c.len_utf16()));
        }
    }
    key
}

/// The user id the CLI keys its tmp folder by; `None` where there is none.
#[cfg(unix)]
fn current_uid() -> Option<u32> {
    // SAFETY: `getuid` takes no arguments, cannot fail and touches no memory.
    Some(unsafe { libc::getuid() })
}

#[cfg(not(unix))]
fn current_uid() -> Option<u32> {
    None
}

/// `findBackgroundTaskOutputPath`: the newest `<task id>.output` of this task under `tmp_base`
/// (see [`super::tmp_base`]), or `None`.
pub async fn find_background_task_output_path(
    tmp_base: &Path,
    task_id: &str,
    working_dir: &str,
) -> Option<PathBuf> {
    find_in(tmp_base, cfg!(windows), current_uid(), task_id, working_dir).await
}

/// The lookup with the platform spelled out, so the POSIX behaviour is testable everywhere.
pub(crate) async fn find_in(
    tmp_base: &Path,
    windows: bool,
    uid: Option<u32>,
    task_id: &str,
    working_dir: &str,
) -> Option<PathBuf> {
    if task_id.is_empty() || working_dir.is_empty() {
        return None;
    }
    if !is_safe_task_id(task_id) || !is_absolute(working_dir) {
        return None;
    }
    // No uid-based directory on Windows.
    if windows {
        return None;
    }
    let uid = uid?;

    let tmp_root = real_path(tmp_base).unwrap_or_else(|_| tmp_base.to_path_buf());
    let base_dir = tmp_root
        .join(format!("claude-{uid}"))
        .join(sanitize_project_key(working_dir));

    let mut runtime_dirs = tokio::fs::read_dir(&base_dir).await.ok()?;
    let mut candidates: Vec<(PathBuf, SystemTime)> = Vec::new();
    while let Ok(Some(runtime)) = runtime_dirs.next_entry().await {
        let candidate = runtime
            .path()
            .join("tasks")
            .join(format!("{task_id}.output"));
        if let Ok(meta) = tokio::fs::metadata(&candidate).await {
            if meta.is_file() {
                candidates.push((candidate, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    candidates.sort_by(|a, b| b.1.cmp(&a.1));
    candidates.into_iter().next().map(|(path, _)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const UID: u32 = 1000;

    struct Fixture {
        _dir: tempfile::TempDir,
        tmp: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let tmp = real_path(dir.path()).unwrap();
        Fixture { _dir: dir, tmp }
    }

    impl Fixture {
        fn create_output_file(&self, runtime: &str, task_id: &str, project_key: &str) -> PathBuf {
            let tasks = self
                .tmp
                .join(format!("claude-{UID}"))
                .join(project_key)
                .join(runtime)
                .join("tasks");
            std::fs::create_dir_all(&tasks).unwrap();
            let path = tasks.join(format!("{task_id}.output"));
            std::fs::write(&path, "output content").unwrap();
            path
        }

        async fn find(&self, task_id: &str, working_dir: &str) -> Option<PathBuf> {
            find_in(&self.tmp, false, Some(UID), task_id, working_dir).await
        }
    }

    #[tokio::test]
    async fn returns_none_when_the_task_id_is_empty() {
        assert_eq!(fixture().find("", "/foo/bar").await, None);
    }

    #[tokio::test]
    async fn returns_none_when_the_working_dir_is_empty() {
        assert_eq!(fixture().find("task-123", "").await, None);
    }

    #[tokio::test]
    async fn returns_none_for_a_task_id_with_path_traversal_characters() {
        assert_eq!(fixture().find("../etc/passwd", "/foo/bar").await, None);
    }

    #[tokio::test]
    async fn returns_none_for_a_task_id_with_slash_characters() {
        assert_eq!(fixture().find("task/bad", "/foo/bar").await, None);
        assert_eq!(fixture().find("task\\bad", "/foo/bar").await, None);
    }

    #[tokio::test]
    async fn returns_none_for_a_relative_working_dir() {
        assert_eq!(fixture().find("task-123", "relative/path").await, None);
    }

    #[tokio::test]
    async fn returns_none_when_no_matching_file_exists() {
        assert_eq!(
            fixture()
                .find("nonexistent-task", "/Users/test/project")
                .await,
            None
        );
    }

    #[tokio::test]
    async fn returns_the_path_when_a_single_match_exists() {
        let f = fixture();
        let expected =
            f.create_output_file("runtime-uuid-001", "task-abc123", "-Users-test-project");
        assert_eq!(
            f.find("task-abc123", "/Users/test/project").await,
            Some(expected)
        );
    }

    #[tokio::test]
    async fn returns_the_most_recent_file_when_multiple_matches_exist() {
        let f = fixture();
        let older = f.create_output_file("runtime-uuid-old", "task-multi", "-Users-test-project");
        // Make the older one visibly older, whatever the file system's time resolution is.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&older)
            .unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        drop(file);
        let newer = f.create_output_file("runtime-uuid-new", "task-multi", "-Users-test-project");
        assert_eq!(
            f.find("task-multi", "/Users/test/project").await,
            Some(newer)
        );
    }

    #[tokio::test]
    async fn sanitizes_the_working_dir_with_special_characters() {
        let f = fixture();
        // '/Users/my project/test@work' -> '-Users-my-project-test-work'
        let expected = f.create_output_file(
            "runtime-uuid-sanitize",
            "task-sanitize",
            "-Users-my-project-test-work",
        );
        assert_eq!(
            f.find("task-sanitize", "/Users/my project/test@work").await,
            Some(expected)
        );
    }

    #[tokio::test]
    async fn sanitizes_non_ascii_characters_in_the_working_dir() {
        let f = fixture();
        let working_dir = "/Users/Gökçe Işık/project";
        let key = sanitize_project_key(working_dir);
        assert_eq!(key, "-Users-G-k-e-I--k-project");
        let expected = f.create_output_file("runtime-non-ascii", "task-non-ascii", &key);
        assert_eq!(f.find("task-non-ascii", working_dir).await, Some(expected));
    }

    #[tokio::test]
    async fn returns_none_when_there_is_no_user_id() {
        let f = fixture();
        f.create_output_file("runtime-uuid", "task-123", "-Users-test-project");
        assert_eq!(
            find_in(&f.tmp, false, None, "task-123", "/Users/test/project").await,
            None
        );
    }

    #[tokio::test]
    async fn returns_none_on_windows_even_when_a_matching_file_is_sitting_there() {
        // The uid-keyed directory has no Windows counterpart, so the lookup declines rather than
        // guessing. Asserted with the file present, so this stays a statement about the platform
        // and not about an empty directory.
        let f = fixture();
        f.create_output_file("runtime-uuid-win32", "task-win32", "-Users-test-project");
        assert_eq!(
            find_in(&f.tmp, true, Some(UID), "task-win32", "/Users/test/project").await,
            None
        );
    }

    #[test]
    fn a_character_beyond_the_bmp_counts_as_two_units() {
        assert_eq!(sanitize_project_key("/a😀b"), "-a--b");
    }

    #[test]
    fn absolute_means_a_unix_path_or_a_drive_path() {
        assert!(is_absolute("/home/me"));
        assert!(is_absolute("C:\\work"));
        assert!(is_absolute("d:/work"));
        assert!(!is_absolute("work/x"));
        assert!(!is_absolute("C:work"));
        assert!(!is_absolute(""));
    }
}
