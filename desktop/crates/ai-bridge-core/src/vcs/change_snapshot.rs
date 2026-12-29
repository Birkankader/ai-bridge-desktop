//! A change of a work tree as one thing that no longer moves: everything between the commit a
//! branch left another one at and the files as they are now, what is staged, not staged and new
//! included. An explanation takes minutes and the user goes on working meanwhile, so it reads this
//! and not the work tree.
//!
//! Nothing is written into the repository. The snapshot is a tree object in an object store of its
//! own in the temp folder, which borrows the repository's objects (`GIT_ALTERNATE_OBJECT_DIRECTORIES`),
//! made from a copy of the user's index in which the changed files are what they are on disk. The
//! user's index, their staging and their stash are not touched. The store goes with the value.
//!
//! The tree's id says whether the change is still the same: two snapshots of the same files have
//! the same one, whatever was committed or staged in between.
//!
//! Files that are kept from the agent (`KeepOut`: names that say they hold secrets, the files the
//! user closed to it) are not read from disk, and [`Snapshot::check_out`] writes none of them.

use super::safe_git::{GitError, Limits, SafeGit};
use crate::cli::command::{CommandErrorKind, RawCommandResult};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const LOCAL: Limits = Limits {
    timeout: Duration::from_secs(120),
    max_buffer: 64 * 1024 * 1024,
};
/// Past this the diff is said to be cut.
const DIFF: Limits = Limits {
    timeout: Duration::from_secs(60),
    max_buffer: 8 * 1024 * 1024,
};
/// More changed files than anybody wrote: a folder of build output that is not ignored.
const MAX_FILES: usize = 5_000;
/// A changed file larger than this is not read; the snapshot has it as it was committed.
const MAX_FILE: u64 = 8 * 1024 * 1024;

/// Whether a path of the repository, written with `/`, is kept from the agent.
pub type KeepOut = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error("{0}")]
    Git(#[from] GitError),
    #[error("The change could not be copied: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} files are changed or new, which is more than can be explained at once. Commit them or add them to .gitignore first.")]
    TooMany(usize),
}

/// See the module comment.
pub struct Snapshot {
    git: SafeGit,
    root: String,
    /// The settings every command here runs with.
    settings: Vec<String>,
    store: PathBuf,
    variables: Vec<(&'static str, String)>,
    /// What the change is compared with: a commit, or the empty tree before the first one.
    pub base: String,
    /// The files with the change.
    pub tree: String,
    /// Changed files that were not read because they are kept from the agent.
    pub withheld: Vec<String>,
    /// Changed files that were not read because of their size.
    pub too_large: Vec<String>,
}

/// A new folder only this account can open.
fn private_folder(path: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut folder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        folder.mode(0o700);
    }
    folder.create(path)
}

/// A path for one of git's variables, which are split at the platform's separator unless quoted.
fn listed(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let separator = if cfg!(windows) { ';' } else { ':' };
    if text.contains(separator) || text.starts_with('"') {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        text
    }
}

fn with_ends(paths: impl IntoIterator<Item = String>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend(path.as_bytes());
        bytes.push(0);
    }
    bytes
}

fn text_of(done: &RawCommandResult) -> String {
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.store);
    }
}

impl Snapshot {
    /// The change of the work tree at `root` against `base`. `changed` is every path git's status
    /// names, new files included.
    pub async fn take(
        git: SafeGit,
        root: &str,
        base: String,
        changed: Vec<String>,
        keep_out: KeepOut,
    ) -> Result<Self, SnapshotError> {
        if changed.len() > MAX_FILES {
            return Err(SnapshotError::TooMany(changed.len()));
        }
        let mut settings = git.for_work_tree(root).await.map_err(GitError::from)?;
        settings.extend(
            [
                "core.quotepath=false",
                "core.longpaths=true",
                "core.safecrlf=false",
            ]
            .map(str::to_owned),
        );
        let places = git
            .exec(
                root,
                &[],
                &["rev-parse", "--git-path", "index", "--git-path", "objects"],
                LOCAL,
            )
            .await?
            .stdout;
        let mut places = places
            .lines()
            .map(|place| Path::new(root).join(place.trim()));
        let (index, objects) = (
            places.next().unwrap_or_default(),
            places.next().unwrap_or_default(),
        );
        let store = std::env::temp_dir().join(format!("ai-bridge-change-{}", uuid::Uuid::new_v4()));
        private_folder(&store)?;
        let mut snapshot = Self {
            git,
            root: root.to_owned(),
            settings,
            variables: vec![
                (
                    "GIT_INDEX_FILE",
                    store.join("index").to_string_lossy().into_owned(),
                ),
                (
                    "GIT_OBJECT_DIRECTORY",
                    store.join("objects").to_string_lossy().into_owned(),
                ),
                ("GIT_ALTERNATE_OBJECT_DIRECTORIES", listed(&objects)),
            ],
            store,
            base,
            tree: String::new(),
            withheld: Vec::new(),
            too_large: Vec::new(),
        };
        let (from, to, top) = (index, snapshot.store.clone(), PathBuf::from(root));
        let (read, withheld, too_large) =
            tokio::task::spawn_blocking(move || -> std::io::Result<_> {
                std::fs::create_dir(to.join("objects"))?;
                match std::fs::copy(&from, to.join("index")) {
                    Ok(_) => {}
                    // Nothing was ever added here.
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                let (mut read, mut withheld, mut too_large) = (Vec::new(), Vec::new(), Vec::new());
                for path in changed {
                    // A repository inside this one is not a file of it.
                    if path.ends_with('/') {
                        continue;
                    }
                    if keep_out(&path) {
                        withheld.push(path);
                    } else if std::fs::symlink_metadata(top.join(&path))
                        .is_ok_and(|meta| meta.is_file() && meta.len() > MAX_FILE)
                    {
                        too_large.push(path);
                    } else {
                        read.push(path);
                    }
                }
                Ok((read, withheld, too_large))
            })
            .await
            .map_err(std::io::Error::other)??;
        (snapshot.withheld, snapshot.too_large) = (withheld, too_large);
        if !read.is_empty() {
            let args = [
                "update-index",
                "--add",
                "--remove",
                "--replace",
                "-z",
                "--stdin",
            ];
            snapshot.run(&args, LOCAL, Some(with_ends(read))).await?;
        }
        // A file that could not be merged and was not read above has no single version in the index.
        let unmerged = snapshot
            .run(&["ls-files", "-z", "--unmerged"], LOCAL, None)
            .await?;
        let unmerged: BTreeSet<String> = String::from_utf8_lossy(&unmerged.stdout)
            .split('\0')
            .filter_map(|entry| Some(entry.split_once('\t')?.1.to_owned()))
            .collect();
        snapshot.leave_out(unmerged.into_iter().collect()).await?;
        // The objects of a partial clone may still be on the server; the tree only names them.
        let tree = snapshot
            .run(&["write-tree", "--missing-ok"], LOCAL, None)
            .await?;
        snapshot.tree = text_of(&tree);
        Ok(snapshot)
    }

    async fn run(
        &self,
        args: &[&str],
        limits: Limits,
        input: Option<Vec<u8>>,
    ) -> Result<RawCommandResult, GitError> {
        let mut all: Vec<&str> = Vec::with_capacity(self.settings.len() * 2 + args.len());
        for setting in &self.settings {
            all.extend(["-c", setting]);
        }
        all.extend(args);
        self.git
            .exec_with(&self.root, &self.variables, &all, limits, input)
            .await
    }

    /// Take `paths` out of the snapshot's index.
    async fn leave_out(&self, paths: Vec<String>) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let args = ["update-index", "--force-remove", "-z", "--stdin"];
        self.run(&args, LOCAL, Some(with_ends(paths))).await?;
        Ok(())
    }

    /// The change as a unified diff, and whether it was longer than is read.
    pub async fn diff(&self) -> Result<(String, bool), GitError> {
        let args = [
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "-U3",
            &self.base,
            &self.tree,
        ];
        match self.run(&args, DIFF, None).await {
            Ok(done) => Ok((String::from_utf8_lossy(&done.stdout).into_owned(), false)),
            Err(GitError::Failed(error))
                if matches!(error.kind, CommandErrorKind::OutputTooLarge) =>
            {
                Ok((error.stdout, true))
            }
            Err(error) => Err(error),
        }
    }

    /// Write the files of the snapshot into the new folder `to`, without the ones that are kept
    /// from the agent. A symbolic link becomes a text file that holds its target, and no filter
    /// program runs.
    pub async fn check_out(&self, keep_out: KeepOut, to: &Path) -> Result<(), SnapshotError> {
        let every = self.run(&["ls-files", "-z"], LOCAL, None).await?;
        let kept: Vec<String> = String::from_utf8_lossy(&every.stdout)
            .split('\0')
            .filter(|path| !path.is_empty() && keep_out(path))
            .map(str::to_owned)
            .collect();
        self.leave_out(kept).await?;
        private_folder(to)?;
        let prefix = format!("--prefix={}/", to.to_string_lossy().replace('\\', "/"));
        let args = [
            "-c",
            "core.symlinks=false",
            "-c",
            "core.autocrlf=false",
            "checkout-index",
            "--all",
            "--force",
            "--quiet",
            &prefix,
        ];
        self.run(&args, LOCAL, None).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::command::{Command, CommandOptions};

    async fn git(folder: &Path, args: &[&str]) -> String {
        let mut all: Vec<String> = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ]
        .map(str::to_owned)
        .to_vec();
        all.extend(args.iter().map(|arg| (*arg).to_owned()));
        Command::new("git", all)
            .with_options(CommandOptions {
                cwd: Some(folder.to_owned()),
                ..CommandOptions::default()
            })
            .exec()
            .await
            .unwrap_or_else(|error| panic!("git {args:?}: {error}"))
            .stdout
    }

    fn secrets() -> KeepOut {
        Arc::new(|path: &str| path.ends_with(".env"))
    }

    /// Every file under `folder` with its bytes, but not those of `skip`.
    fn files(folder: &Path, skip: &str) -> Vec<(String, Vec<u8>)> {
        let mut found = Vec::new();
        let mut open = vec![folder.to_owned()];
        while let Some(at) = open.pop() {
            for entry in std::fs::read_dir(at).unwrap().flatten() {
                let path = entry.path();
                let name = path.strip_prefix(folder).unwrap().to_string_lossy();
                let name = name.replace('\\', "/");
                if name == skip {
                    continue;
                }
                if path.is_dir() {
                    open.push(path);
                } else {
                    found.push((name, std::fs::read(&path).unwrap()));
                }
            }
        }
        found.sort();
        found
    }

    async fn repository() -> (tempfile::TempDir, String) {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        git(at, &["init", "-q", "-b", "main"]).await;
        std::fs::write(at.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(at.join("gone.txt"), "gone\n").unwrap();
        std::fs::write(at.join(".env"), "KEY=committed\n").unwrap();
        git(at, &["add", "."]).await;
        git(at, &["commit", "-q", "-m", "first"]).await;
        let base = git(at, &["rev-parse", "HEAD"]).await.trim().to_owned();
        (folder, base)
    }

    fn names(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    async fn take(folder: &Path, base: &str, changed: &[&str]) -> Snapshot {
        Snapshot::take(
            SafeGit::new(),
            folder.to_str().unwrap(),
            base.to_owned(),
            names(changed),
            secrets(),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn it_holds_what_is_committed_staged_changed_and_new_and_leaves_the_repository_alone() {
        let (folder, base) = repository().await;
        let at = folder.path();
        git(at, &["switch", "-q", "-c", "work"]).await;
        std::fs::write(at.join("committed.txt"), "c\n").unwrap();
        git(at, &["add", "committed.txt"]).await;
        git(at, &["commit", "-q", "-m", "second"]).await;
        std::fs::write(at.join("staged.txt"), "s\n").unwrap();
        git(at, &["add", "staged.txt"]).await;
        std::fs::write(at.join("a.txt"), "one\n2\n").unwrap();
        std::fs::remove_file(at.join("gone.txt")).unwrap();
        std::fs::create_dir(at.join("new")).unwrap();
        std::fs::write(at.join("new/yeni dosya ş.txt"), "n\n").unwrap();
        std::fs::write(at.join(".env"), "KEY=changed\n").unwrap();
        let before = files(at, "");

        let changed = [
            "staged.txt",
            "a.txt",
            "gone.txt",
            "new/yeni dosya ş.txt",
            ".env",
        ];
        let snapshot = take(at, &base, &changed).await;
        assert_eq!(snapshot.withheld, [".env"]);
        let (diff, cut) = snapshot.diff().await.unwrap();
        assert!(!cut);
        for line in ["+c", "+s", "-two", "+2", "-gone", "+n"] {
            assert!(diff.lines().any(|each| each == line), "{line} in\n{diff}");
        }
        assert!(diff.contains("new/yeni dosya ş.txt"));
        assert!(!diff.contains("KEY="));

        let to = at.with_extension("copy");
        snapshot.check_out(secrets(), &to).await.unwrap();
        let there = files(&to, "");
        std::fs::remove_dir_all(&to).unwrap();
        let paths: Vec<&str> = there.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "a.txt",
                "committed.txt",
                "new/yeni dosya ş.txt",
                "staged.txt"
            ]
        );
        assert_eq!(there[0].1, b"one\n2\n");

        // Nothing in the repository is another than before, and the store goes with the snapshot.
        assert_eq!(files(at, ""), before);
        let store = snapshot.store.clone();
        assert!(store.is_dir());
        drop(snapshot);
        assert!(!store.exists());
    }

    #[tokio::test]
    async fn the_tree_is_the_same_while_the_files_are_whatever_is_committed() {
        let (folder, base) = repository().await;
        let at = folder.path();
        std::fs::write(at.join("a.txt"), "one\n2\n").unwrap();
        let first = take(at, &base, &["a.txt"]).await.tree.clone();
        git(at, &["add", "a.txt"]).await;
        assert_eq!(take(at, &base, &["a.txt"]).await.tree, first);
        git(at, &["commit", "-q", "-m", "second"]).await;
        assert_eq!(take(at, &base, &[]).await.tree, first);
        std::fs::write(at.join("a.txt"), "one\n3\n").unwrap();
        assert_ne!(take(at, &base, &["a.txt"]).await.tree, first);
    }

    #[tokio::test]
    async fn a_file_with_a_conflict_is_read_as_it_is_on_disk() {
        let (folder, base) = repository().await;
        let at = folder.path();
        git(at, &["switch", "-q", "-c", "work"]).await;
        std::fs::write(at.join("a.txt"), "one\nmine\n").unwrap();
        git(at, &["commit", "-q", "-am", "mine"]).await;
        git(at, &["switch", "-q", "main"]).await;
        std::fs::write(at.join("a.txt"), "one\ntheirs\n").unwrap();
        git(at, &["commit", "-q", "-am", "theirs"]).await;
        let merge = Command::new("git", names(&["merge", "-q", "work"]))
            .with_options(CommandOptions {
                cwd: Some(at.to_owned()),
                ..CommandOptions::default()
            })
            .exec()
            .await;
        assert!(merge.is_err());
        let snapshot = take(at, &base, &["a.txt"]).await;
        assert!(snapshot.diff().await.unwrap().0.contains("+<<<<<<< "));
        // One nobody read is left out, and the rest is still there.
        let snapshot = take(at, &base, &[]).await;
        assert!(!snapshot.tree.is_empty());
    }

    #[tokio::test]
    async fn a_repository_without_a_commit_is_compared_with_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        git(at, &["init", "-q", "-b", "main"]).await;
        std::fs::write(at.join("a.txt"), "one\n").unwrap();
        let empty = git(at, &["hash-object", "-t", "tree", "--stdin"]).await;
        let snapshot = take(at, empty.trim(), &["a.txt"]).await;
        assert!(snapshot.diff().await.unwrap().0.contains("+one"));
    }

    #[tokio::test]
    async fn thousands_of_new_files_are_refused_with_what_to_do() {
        let (folder, base) = repository().await;
        let many = (0..=MAX_FILES).map(|n| format!("out/{n}")).collect();
        let root = folder.path().to_str().unwrap();
        let refused = Snapshot::take(SafeGit::new(), root, base, many, secrets()).await;
        let told = refused.err().unwrap().to_string();
        assert!(told.contains(".gitignore"), "{told}");
    }
}
