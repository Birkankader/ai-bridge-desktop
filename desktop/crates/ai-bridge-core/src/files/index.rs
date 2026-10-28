//! The file index behind the `@` mention dropdown.
//!
//! Ports `fetchFilesAndDirs` and its helpers of `backend/src/core/handlers/listProjectFiles.ts`
//! and the `fetchFilesAndDirs` cases of its tests.
//!
//! * In a git work tree the index is `git ls-files`, so `.gitignore` is honoured by git itself and
//!   there is no ignore engine to keep in step with it. Two calls are merged: the tracked files
//!   recursing into submodules (`--cached --recurse-submodules`), and the untracked but not
//!   ignored ones (`--others --exclude-standard`); git rejects combining `--recurse-submodules`
//!   with `--others` (issue #201). Directories are derived from the file paths.
//! * Elsewhere the tree is walked: depth 5 at most (the root's children are depth 1), `.git` and
//!   `node_modules` skipped at any level, symbolic links (and junctions) skipped entirely so a
//!   loop cannot trap the walk. Paths are relative to the root with forward slashes on every
//!   platform.
//! * A failure is an empty index, never an error: the picker must not break the chat. The result
//!   is cached per working directory for five minutes, failures included, as before.
//!
//! Two small differences from Node, both invisible in the happy path: git is run with
//! `core.quotepath=false` so a non-ASCII file name arrives as its name and not as a quoted octal
//! escape, and each directory is walked in name order so equal-ranked results come out in the same
//! order on every file system.
//!
//! Every git process here is started by [`SafeGit`] (ARCHITECTURE section 5, rule 7): only the
//! repository's own config is read, and none of the programs that config could name is run (a
//! `core.fsmonitor` command, a hook). Two costs follow, accepted in section 9.4: a repository that
//! needs the user's global `safe.directory` is not recognised as one (the directory walk indexes
//! it instead), and the user's global ignore file does not hide files from the `@` menu.
//!
//! [`SafeGit`]: crate::vcs::safe_git::SafeGit

use crate::vcs::safe_git::{Limits, SafeGit};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an index is reused.
pub const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
/// `MAX_DEPTH`: directories below this are not walked outside git.
pub const MAX_DEPTH: usize = 5;
/// Directory names skipped at any level of the walk.
const EXCLUDED_DIRS: [&str; 2] = ["node_modules", ".git"];
/// `maxBuffer` of the git calls (10 MiB).
const GIT_MAX_BUFFER: usize = 10 * 1024 * 1024;
/// Node had no timeout on these calls; a bound keeps a hung git from hanging the picker.
const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Every file and every directory of a project, relative to its root.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesAndDirs {
    pub files: Vec<String>,
    pub dirs: Vec<String>,
}

struct CacheEntry {
    index: FilesAndDirs,
    stored: Instant,
}

/// The per-working-directory cache of the index (`fileCache` of the Node handler).
pub struct FileIndex {
    cache: Mutex<HashMap<String, CacheEntry>>,
    ttl: Duration,
}

impl Default for FileIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl FileIndex {
    pub fn new() -> Self {
        Self::with_ttl(CACHE_TTL)
    }

    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            ttl,
        }
    }

    /// `fetchFilesAndDirs`: the cached index when it is fresh, else a new one (which is cached).
    pub async fn fetch(&self, working_dir: &str) -> FilesAndDirs {
        if let Some(index) = self.cached(working_dir) {
            return index;
        }
        let index = build_index(working_dir).await;
        self.cache.lock().unwrap_or_else(|p| p.into_inner()).insert(
            working_dir.to_owned(),
            CacheEntry {
                index: index.clone(),
                stored: Instant::now(),
            },
        );
        index
    }

    fn cached(&self, working_dir: &str) -> Option<FilesAndDirs> {
        let cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        let entry = cache.get(working_dir)?;
        (entry.stored.elapsed() < self.ttl).then(|| entry.index.clone())
    }

    /// Forget every cached index.
    pub fn clear(&self) {
        self.cache.lock().unwrap_or_else(|p| p.into_inner()).clear();
    }
}

/// An uncached index of `working_dir`.
pub async fn build_index(working_dir: &str) -> FilesAndDirs {
    build_index_with(&SafeGit::new(), working_dir).await
}

/// [`build_index`] with the git to run named.
async fn build_index_with(git: &SafeGit, working_dir: &str) -> FilesAndDirs {
    if is_git_repo(git, working_dir).await {
        git_index(git, working_dir).await.unwrap_or_default()
    } else {
        let root = PathBuf::from(working_dir);
        tokio::task::spawn_blocking(move || walk_index(&root))
            .await
            .unwrap_or_default()
    }
}

/// What every git call of the index is bounded by.
const GIT_LIMITS: Limits = Limits {
    timeout: GIT_TIMEOUT,
    max_buffer: GIT_MAX_BUFFER,
};

/// `core.quotepath=false`: a non-ASCII file name arrives as its name.
fn quotepath() -> Vec<String> {
    vec!["core.quotepath=false".to_owned()]
}

/// `isGitRepo`. A failed call is "not a repository", whatever the reason (no git, an owner git does
/// not trust without the user's `safe.directory`): the directory walk indexes the folder then.
async fn is_git_repo(git: &SafeGit, working_dir: &str) -> bool {
    git.exec(
        working_dir,
        &quotepath(),
        &["rev-parse", "--is-inside-work-tree"],
        GIT_LIMITS,
    )
    .await
    .is_ok()
}

/// The index of a git work tree, or `None` when either call failed.
async fn git_index(git: &SafeGit, working_dir: &str) -> Option<FilesAndDirs> {
    let config = quotepath();
    let tracked = git.exec(
        working_dir,
        &config,
        &["ls-files", "--cached", "--recurse-submodules"],
        GIT_LIMITS,
    );
    let untracked = git.exec(
        working_dir,
        &config,
        &["ls-files", "--others", "--exclude-standard"],
        GIT_LIMITS,
    );
    let (tracked, untracked) = tokio::join!(tracked, untracked);
    let (tracked, untracked) = (tracked.ok()?, untracked.ok()?);

    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for stdout in [&tracked.stdout, &untracked.stdout] {
        for line in stdout.split('\n') {
            // `split('\n')` leaves a `\r` on the end of a CRLF line.
            let line = line.strip_suffix('\r').unwrap_or(line);
            if !line.is_empty() && seen.insert(line.to_owned()) {
                files.push(line.to_owned());
            }
        }
    }
    let dirs = derive_dirs(&files);
    Some(FilesAndDirs { files, dirs })
}

/// The unique parent directories of `files`, each with all of its own parents, in first-seen
/// order.
pub fn derive_dirs(files: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut dirs = Vec::new();
    for file in files {
        let parts: Vec<&str> = file.split('/').collect();
        for i in 1..parts.len() {
            let dir = parts[..i].join("/");
            if seen.insert(dir.clone()) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// The index of a plain directory tree (`walkDir`). Unreadable directories are skipped.
pub fn walk_index(root: &Path) -> FilesAndDirs {
    let mut index = FilesAndDirs::default();
    walk(root, root, 1, &mut index);
    index
}

fn walk(root: &Path, current: &Path, depth: usize, index: &mut FilesAndDirs) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(read) = std::fs::read_dir(current) else {
        return;
    };
    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            // Skipped entirely to avoid infinite loops.
            continue;
        }
        let path = entry.path();
        let Some(relative) = relative_slash_path(root, &path) else {
            continue;
        };
        if kind.is_dir() {
            if EXCLUDED_DIRS.contains(&entry.file_name().to_string_lossy().as_ref()) {
                continue;
            }
            index.dirs.push(relative);
            walk(root, &path, depth + 1, index);
        } else if kind.is_file() {
            index.files.push(relative);
        }
    }
}

/// `path` relative to `root` with `/` separators.
fn relative_slash_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;

    /// The distinct values, sorted (for set comparisons).
    fn sorted(items: &[String]) -> Vec<String> {
        items
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    fn touch(root: &Path, relative: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }

    /// The tree of the Node tests:
    ///
    /// ```text
    /// file-root.txt
    /// subdir/file-sub.ts
    /// subdir/deeper/file-deep.js
    ///   level3/file-l3.txt
    ///     level4/file-l4.txt            <- depth 5, the last one walked
    ///       level5/file-l5.txt          <- depth 6, excluded
    ///         level6/file-l6.txt
    /// node_modules/some-pkg/index.js    <- excluded
    /// .git/HEAD                         <- excluded
    /// empty-dir/
    /// ```
    fn build_file_tree(root: &Path) {
        touch(root, "file-root.txt");
        touch(root, "subdir/file-sub.ts");
        touch(root, "subdir/deeper/file-deep.js");
        touch(root, "subdir/deeper/level3/file-l3.txt");
        touch(root, "subdir/deeper/level3/level4/file-l4.txt");
        touch(root, "subdir/deeper/level3/level4/level5/file-l5.txt");
        touch(
            root,
            "subdir/deeper/level3/level4/level5/level6/file-l6.txt",
        );
        touch(root, "node_modules/some-pkg/index.js");
        touch(root, ".git/HEAD");
        fs::create_dir_all(root.join("empty-dir")).unwrap();
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        build_file_tree(dir.path());
        dir
    }

    fn contains(items: &[String], wanted: &str) -> bool {
        items.iter().any(|i| i == wanted)
    }

    #[tokio::test]
    async fn collects_files_and_dirs_up_to_depth_5() {
        let dir = tree();
        let index = build_index(dir.path().to_str().unwrap()).await;
        for wanted in [
            "file-root.txt",                           // depth 1
            "subdir/file-sub.ts",                      // depth 2
            "subdir/deeper/file-deep.js",              // depth 3
            "subdir/deeper/level3/file-l3.txt",        // depth 4
            "subdir/deeper/level3/level4/file-l4.txt", // depth 5, included
        ] {
            assert!(
                contains(&index.files, wanted),
                "{wanted} in {:?}",
                index.files
            );
        }
        // Depth 6 and beyond are not there.
        assert!(!contains(
            &index.files,
            "subdir/deeper/level3/level4/level5/file-l5.txt"
        ));
        assert!(!contains(
            &index.files,
            "subdir/deeper/level3/level4/level5/level6/file-l6.txt"
        ));
    }

    #[tokio::test]
    async fn excludes_node_modules_and_dot_git_with_their_contents() {
        let dir = tree();
        let index = build_index(dir.path().to_str().unwrap()).await;
        for list in [&index.files, &index.dirs] {
            assert!(!list
                .iter()
                .any(|p| p == "node_modules" || p.starts_with("node_modules/")));
            assert!(!list.iter().any(|p| p == ".git" || p.starts_with(".git/")));
        }
    }

    #[tokio::test]
    async fn paths_are_relative_with_forward_slashes_and_no_dot_prefix() {
        let dir = tree();
        let index = build_index(dir.path().to_str().unwrap()).await;
        for path in index.files.iter().chain(index.dirs.iter()) {
            assert!(!path.contains('\\'), "{path}");
            assert!(!path.starts_with("./"), "{path}");
            assert!(!path.starts_with('/'), "{path}");
        }
    }

    #[tokio::test]
    async fn the_directory_list_holds_the_traversed_subdirectories() {
        let dir = tree();
        let index = build_index(dir.path().to_str().unwrap()).await;
        assert!(contains(&index.dirs, "subdir"));
        assert!(contains(&index.dirs, "subdir/deeper"));
        assert!(contains(&index.dirs, "empty-dir"));
    }

    #[tokio::test]
    async fn an_empty_directory_has_an_empty_index() {
        let dir = tempfile::tempdir().unwrap();
        let index = build_index(dir.path().to_str().unwrap()).await;
        assert!(index.files.is_empty());
        assert!(index.dirs.is_empty());
    }

    #[tokio::test]
    async fn a_missing_working_directory_falls_back_to_empty() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("this-path-does-not-exist-listpf-test");
        let index = build_index(missing.to_str().unwrap()).await;
        assert_eq!(index, FilesAndDirs::default());
    }

    #[test]
    fn the_walk_is_deterministic_name_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.txt", "a.txt", "c/z.txt", "c/y.txt"] {
            touch(dir.path(), name);
        }
        let index = walk_index(dir.path());
        assert_eq!(index.files, vec!["a.txt", "b.txt", "c/y.txt", "c/z.txt"]);
        assert_eq!(index.dirs, vec!["c"]);
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_skipped_entirely() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "real/file.txt");
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("loop")).unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("real/file.txt"),
            dir.path().join("link.txt"),
        )
        .unwrap();
        let index = walk_index(dir.path());
        assert_eq!(index.files, vec!["real/file.txt"]);
        assert_eq!(index.dirs, vec!["real"]);
    }

    #[test]
    fn directories_are_derived_from_file_paths_with_their_parents() {
        let files = vec![
            "a/b/c.txt".to_owned(),
            "a/d.txt".to_owned(),
            "top.txt".to_owned(),
        ];
        assert_eq!(derive_dirs(&files), vec!["a", "a/b"]);
    }

    #[tokio::test]
    async fn the_index_is_cached_until_it_expires() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "first.txt");
        let wd = dir.path().to_str().unwrap();
        let cache = FileIndex::with_ttl(Duration::from_millis(400));

        let first = cache.fetch(wd).await;
        assert_eq!(first.files, vec!["first.txt"]);

        touch(dir.path(), "second.txt");
        let cached = cache.fetch(wd).await;
        assert_eq!(cached.files, vec!["first.txt"], "served from the cache");

        tokio::time::sleep(Duration::from_millis(450)).await;
        let fresh = cache.fetch(wd).await;
        assert_eq!(sorted(&fresh.files), vec!["first.txt", "second.txt"]);
    }

    #[tokio::test]
    async fn clearing_forgets_every_index() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "one.txt");
        let wd = dir.path().to_str().unwrap();
        let cache = FileIndex::new();
        assert_eq!(cache.fetch(wd).await.files, vec!["one.txt"]);
        touch(dir.path(), "two.txt");
        cache.clear();
        assert_eq!(cache.fetch(wd).await.files.len(), 2);
    }

    // -- git ------------------------------------------------------------------------------

    fn have_git() -> bool {
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn git(cwd: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn init_repo(root: &Path) {
        git(root, &["init", "-q"]);
        git(root, &["config", "user.email", "test@example.com"]);
        git(root, &["config", "user.name", "test"]);
        git(root, &["config", "commit.gpgsign", "false"]);
    }

    /// A parent repo that vendors a submodule at `Assets/GameFramework`, plus an untracked and a
    /// gitignored file at the top level (issue #201).
    fn repo_with_submodule() -> (tempfile::TempDir, tempfile::TempDir) {
        let sub = tempfile::tempdir().unwrap();
        init_repo(sub.path());
        touch(sub.path(), "Editor/Framework.Editor.asmdef");
        touch(sub.path(), "tracked-in-sub.txt");
        git(sub.path(), &["add", "-A"]);
        git(sub.path(), &["commit", "-q", "-m", "init"]);

        let root = tempfile::tempdir().unwrap();
        init_repo(root.path());
        touch(root.path(), "root.txt");
        fs::create_dir_all(root.path().join("Assets")).unwrap();
        git(
            root.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                sub.path().to_str().unwrap(),
                "Assets/GameFramework",
            ],
        );
        touch(root.path(), "Assets/top.txt");
        git(root.path(), &["add", "root.txt", "Assets/top.txt"]);
        git(root.path(), &["commit", "-q", "-m", "add submodule"]);
        touch(root.path(), "untracked-root.txt");
        fs::write(root.path().join(".gitignore"), "ignored-*.txt\n").unwrap();
        touch(root.path(), "ignored-secret.txt");
        (root, sub)
    }

    #[tokio::test]
    async fn includes_files_tracked_inside_a_git_submodule() {
        if !have_git() {
            return;
        }
        let (root, _sub) = repo_with_submodule();
        let index = build_index(root.path().to_str().unwrap()).await;
        assert!(contains(
            &index.files,
            "Assets/GameFramework/Editor/Framework.Editor.asmdef"
        ));
        assert!(contains(
            &index.files,
            "Assets/GameFramework/tracked-in-sub.txt"
        ));
    }

    #[tokio::test]
    async fn lists_untracked_and_tracked_top_level_files_and_respects_gitignore() {
        if !have_git() {
            return;
        }
        let (root, _sub) = repo_with_submodule();
        let index = build_index(root.path().to_str().unwrap()).await;
        assert!(contains(&index.files, "untracked-root.txt"));
        assert!(contains(&index.files, "root.txt"));
        assert!(contains(&index.files, "Assets/top.txt"));
        assert!(!contains(&index.files, "ignored-secret.txt"));
    }

    #[tokio::test]
    async fn derives_the_directories_inside_the_submodule() {
        if !have_git() {
            return;
        }
        let (root, _sub) = repo_with_submodule();
        let index = build_index(root.path().to_str().unwrap()).await;
        assert!(contains(&index.dirs, "Assets/GameFramework"));
        assert!(contains(&index.dirs, "Assets/GameFramework/Editor"));
    }

    #[tokio::test]
    async fn a_git_repo_is_not_depth_limited_and_does_not_list_dot_git() {
        if !have_git() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        init_repo(root.path());
        touch(root.path(), "a/b/c/d/e/f/g/deep.txt");
        let index = build_index(root.path().to_str().unwrap()).await;
        assert!(contains(&index.files, "a/b/c/d/e/f/g/deep.txt"));
        assert!(!index.files.iter().any(|f| f.starts_with(".git/")));
    }

    #[tokio::test]
    async fn non_ascii_file_names_come_through_unquoted() {
        if !have_git() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        init_repo(root.path());
        touch(root.path(), "docs/çalışma notları.md");
        let index = build_index(root.path().to_str().unwrap()).await;
        assert!(
            contains(&index.files, "docs/çalışma notları.md"),
            "{:?}",
            index.files
        );
    }
}
