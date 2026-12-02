//! Per-turn snapshots of a Git work tree, so a restore can also undo what commands changed.
//!
//! Before and after every root turn each workspace root that is a Git work tree is written as one
//! tree object into an object store private to the chat (`checkpoints/workspace/<root>/objects`,
//! with the repository's objects as an alternate) through a throwaway private index. The user's
//! index, refs, stash and hooks are never written: the only thing read from them is the list of files
//! (`git ls-files`), and every process goes through [`SafeGit`]. Bytes are hashed with `--no-filters`,
//! so a restore puts back what the file held on disk, line endings included, and no filter of the
//! repository runs.
//!
//! The record is `checkpoints/snapshots/<id>.json`: per root the tree, or why there is none (not a
//! Git work tree, out of time, failed), and which files it does not hold and why. A snapshot that
//! cannot be taken costs its turn nothing. It leaves that record, and a restore says so.
//!
//! Files a command changed are the ones that differ across a turn's two snapshots. A restore shows
//! them in the preview and puts back the bytes of the selected turn's first snapshot. It never
//! touches a file that differs from the last snapshot, or that changed between turns: those are
//! conflicts, as in the ledger. It only deletes a file the snapshots saw appear during a turn.
//!
//! What this cannot see is stated in the preview: ignored files, untracked files over 2 MiB, tracked
//! files over 64 MiB, links, nested repositories, effects outside the folders, processes, databases.
//! The user's global ignore file is not read, for the same reason [`SafeGit`] gives.
use super::*;
use crate::cli::command::{CommandError, CommandErrorKind, RawCommandResult};
use crate::vcs::safe_git::{GitError, Limits, SafeGit};
use std::collections::{BTreeSet, HashSet};

/// The most a tracked file may hold to be captured (and so the most a restore reads back).
pub(crate) const MAX_CAPTURED: usize = 64 * 1024 * 1024;
const MAX_UNTRACKED: u64 = 2 * 1024 * 1024;
/// A folder with more files than this is not a folder a turn should wait for.
const MAX_PATHS: usize = 300_000;
/// How long one root may hold up its turn. Whatever was hashed is kept, so the next try goes further.
const TIME_BOUND: Duration = Duration::from_secs(10);
/// After this many snapshots in a row that ran out of time, this chat stops trying for that root.
const SLOW_AFTER: usize = 3;
/// How long a preview may spend on all roots.
const PLAN_BOUND: Duration = Duration::from_secs(30);
/// Files the same age as their hash may change again within the clock's resolution.
const RACY_MILLIS: u64 = 2000;
/// Skipped files named per snapshot. Past this only the count is kept.
const MAX_NAMED_SKIPS: usize = 2000;
const MAX_CHANGED_NAMES: usize = 500;
/// Rows of one preview.
const MAX_ROWS: usize = 2000;
const MAX_TEXT_FILE: u64 = 256 * 1024;
const MAX_TEXT_TOTAL: u64 = 2 * 1024 * 1024;
/// How much of a store is read back from Git in one process.
const READ_CHUNK: u64 = 32 * 1024 * 1024;
/// Turns one chat keeps snapshots of, and the count that sets off pruning back to it.
const MAX_TURNS: usize = 32;
const PRUNE_AT: usize = 40;
const MAX_STORE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Phase {
    Before,
    After,
    Restored,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Skipped {
    path: String,
    reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RootSnapshot {
    root: PathBuf,
    /// `captured`, `not_git`, `timed_out`, `too_slow` or `failed`.
    status: String,
    tree: Option<String>,
    note: Option<String>,
    skipped: Vec<Skipped>,
    skipped_count: usize,
    /// Of an `after` snapshot: what differs from its turn's `before`.
    #[serde(default)]
    changed_count: usize,
    #[serde(default)]
    changed_paths: Vec<String>,
}
impl RootSnapshot {
    fn without_tree(root: &Path, status: &str, note: impl Into<String>) -> Self {
        Self {
            root: root.to_path_buf(),
            status: status.into(),
            tree: None,
            note: Some(note.into()),
            skipped: vec![],
            skipped_count: 0,
            changed_count: 0,
            changed_paths: vec![],
        }
    }
    fn captured(&self) -> bool {
        self.status == "captured" && self.tree.is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    schema_version: u8,
    snapshot_id: String,
    session_id: String,
    run_id: String,
    seq: u64,
    phase: Phase,
    created_at: u64,
    roots: Vec<RootSnapshot>,
}
impl Snapshot {
    fn root(&self, root: &Path) -> Option<&RootSnapshot> {
        self.roots.iter().find(|entry| entry.root == root)
    }
}

/// Every readable record, oldest first. A record that cannot be read is no record: it costs that
/// turn its coverage and never the conversation's checkpoints.
pub(crate) fn read_snapshots(dir: &Path) -> Vec<Snapshot> {
    read_snapshot_records(dir).0
}

/// A record [`read_snapshots`] left out. `corrupt` when its bytes were read and are not a record,
/// which no later read changes; otherwise it could not be read this time.
struct Unreadable {
    path: PathBuf,
    corrupt: bool,
}

/// Every readable record, oldest first, and the ones that could not be read. Pruning needs the
/// second list: a tree only an unread record names is still a kept snapshot's.
fn read_snapshot_records(dir: &Path) -> (Vec<Snapshot>, Vec<Unreadable>) {
    let folder = dir.join("checkpoints/snapshots");
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (vec![], vec![]),
        Err(_) => {
            let unread = Unreadable {
                path: folder,
                corrupt: false,
            };
            return (vec![], vec![unread]);
        }
    };
    let mut snapshots = vec![];
    let mut unreadable = vec![];
    for entry in entries {
        let Ok(entry) = entry else {
            unreadable.push(Unreadable {
                path: folder.clone(),
                corrupt: false,
            });
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        // A link is not a record this app wrote; a file whose kind cannot be told is unread.
        if std::fs::symlink_metadata(&path).is_ok() && paths::reject_link(&path).is_err() {
            continue;
        }
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(snapshot) => snapshots.push(snapshot),
                Err(_) => unreadable.push(Unreadable {
                    path,
                    corrupt: true,
                }),
            },
            // Removed since the folder was listed: no record, not an unread one.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => unreadable.push(Unreadable {
                path,
                corrupt: false,
            }),
        }
    }
    snapshots.sort_by_key(|snapshot: &Snapshot| (snapshot.seq, snapshot.phase));
    (snapshots, unreadable)
}

/// The folders this chat's snapshots were taken of, newest turns included.
pub(super) fn recorded_roots(dir: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = read_snapshots(dir)
        .into_iter()
        .flat_map(|snapshot| snapshot.roots.into_iter().map(|entry| entry.root))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

fn store_folder(dir: &Path, root: &Path) -> PathBuf {
    let name = files::hash(root.to_string_lossy().as_bytes());
    dir.join("checkpoints/workspace").join(&name[..16])
}

/// Why a capture stopped.
enum Stop {
    NotGit,
    TimedOut,
    Failed(String),
}

fn left(deadline: Instant) -> Result<Duration, Stop> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or(Stop::TimedOut)
}

fn git_stop(error: GitError) -> Stop {
    match error {
        GitError::Failed(error) if error.timed_out() => Stop::TimedOut,
        GitError::Failed(error) if !error.stderr.trim().is_empty() => {
            Stop::Failed(error.stderr.trim().chars().take(400).collect())
        }
        other => Stop::Failed(other.to_string()),
    }
}

/// One root's private object store and the repository it borrows objects from.
#[derive(Debug)]
pub(crate) struct Objects {
    git: SafeGit,
    working_dir: String,
    folder: PathBuf,
    alternates: String,
}
impl Objects {
    async fn open(dir: &Path, root: &Path, deadline: Instant) -> Result<Self, Stop> {
        let git = SafeGit::new();
        let working_dir = root.to_string_lossy().into_owned();
        // In English whatever the user's locale, because the answer is read from the text.
        let found = git
            .exec_with(
                &working_dir,
                &[("LC_ALL", "C".to_owned())],
                &[
                    "rev-parse",
                    "--is-inside-work-tree",
                    "--git-path",
                    "objects",
                ],
                Limits {
                    timeout: left(deadline)?,
                    max_buffer: 64 * 1024,
                },
                None,
            )
            .await;
        let found = match found {
            Ok(found) => found,
            Err(GitError::Failed(error)) if error.stderr.contains("not a git repository") => {
                return Err(Stop::NotGit)
            }
            Err(error) => return Err(git_stop(error)),
        };
        let found = String::from_utf8(found.stdout)
            .map_err(|_| Stop::Failed("The repository's path is not UTF-8".into()))?;
        let mut lines = found.lines();
        if lines.next() != Some("true") {
            return Err(Stop::NotGit);
        }
        let objects = root.join(lines.next().unwrap_or_default());
        let objects = std::fs::canonicalize(&objects)
            .map(crate::native::sandbox::plain_canonical)
            .map_err(|e| Stop::Failed(format!("The repository's objects: {e}")))?;
        let folder = store_folder(dir, root);
        std::fs::create_dir_all(folder.join("objects")).map_err(|e| Stop::Failed(e.to_string()))?;
        Ok(Self {
            git,
            working_dir,
            folder,
            alternates: alternates_value(&objects),
        })
    }
    fn variables(&self) -> Vec<(&'static str, String)> {
        vec![
            (
                "GIT_OBJECT_DIRECTORY",
                self.folder.join("objects").to_string_lossy().into_owned(),
            ),
            ("GIT_ALTERNATE_OBJECT_DIRECTORIES", self.alternates.clone()),
        ]
    }
    async fn run(
        &self,
        args: &[&str],
        extra: Option<(&'static str, String)>,
        input: Option<Vec<u8>>,
        limits: Limits,
    ) -> Result<RawCommandResult, GitError> {
        let mut variables = self.variables();
        variables.extend(extra);
        self.git
            .exec_with(&self.working_dir, &variables, args, limits, input)
            .await
    }
    /// What differs between two trees. Paths are relative to the root, as the trees are.
    async fn diff(&self, a: &str, b: &str, deadline: Instant) -> Result<Vec<String>, Stop> {
        let done = self
            .run(
                &[
                    "diff-tree",
                    "-r",
                    "-z",
                    "--no-renames",
                    "--no-relative",
                    "--name-only",
                    a,
                    b,
                ],
                None,
                None,
                Limits {
                    timeout: left(deadline)?,
                    max_buffer: 64 * 1024 * 1024,
                },
            )
            .await
            .map_err(git_stop)?;
        Ok(nul_strings(&done.stdout))
    }
    async fn list_tree(
        &self,
        tree: &str,
        deadline: Instant,
    ) -> Result<HashMap<String, Blob>, Stop> {
        let done = self
            .run(
                &["ls-tree", "-r", "-l", "-z", "--full-tree", tree],
                None,
                None,
                Limits {
                    timeout: left(deadline)?,
                    max_buffer: 256 * 1024 * 1024,
                },
            )
            .await
            .map_err(git_stop)?;
        let mut listed = HashMap::new();
        for row in nul_strings(&done.stdout) {
            // <mode> SP <type> SP <object> SP+ <size> TAB <path>
            let Some((head, path)) = row.split_once('\t') else {
                continue;
            };
            let parts: Vec<&str> = head.split_whitespace().collect();
            if let [mode, "blob", oid, size] = parts[..] {
                listed.insert(
                    path.to_owned(),
                    Blob {
                        oid: oid.to_owned(),
                        size: size.parse().unwrap_or(0),
                        exec: mode == "100755",
                    },
                );
            }
        }
        Ok(listed)
    }
    /// The object each path would have, in order; `None` for one that could not be read. With
    /// `write` the bytes are stored. The second value says the time ran out before the end.
    async fn hash(
        &self,
        paths: &[String],
        write: bool,
        deadline: Instant,
    ) -> Result<(Vec<Option<String>>, bool), Stop> {
        let mut oids = vec![None; paths.len()];
        let mut next = 0;
        let args: &[&str] = if write {
            &["hash-object", "-w", "--no-filters", "--stdin-paths"]
        } else {
            &["hash-object", "--no-filters", "--stdin-paths"]
        };
        while next < paths.len() {
            let Ok(timeout) = left(deadline) else {
                return Ok((oids, true));
            };
            // Whole paths: git reads these from the top of the repository, which a root need not be.
            let folder = Path::new(&self.working_dir);
            let mut input = paths[next..]
                .iter()
                .map(|path| folder.join(path).to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n")
                .into_bytes();
            input.push(b'\n');
            let done = self
                .run(
                    args,
                    None,
                    Some(input),
                    Limits {
                        timeout,
                        max_buffer: 64 * 1024 * 1024,
                    },
                )
                .await;
            let (printed, failure) = match done {
                Ok(done) => (String::from_utf8_lossy(&done.stdout).into_owned(), None),
                Err(GitError::Failed(error)) => (error.stdout.clone(), Some(error)),
                Err(error) => return Err(git_stop(error)),
            };
            for line in printed.split_inclusive('\n') {
                let line = line.trim_end();
                if !matches!(line.len(), 40 | 64) || next >= paths.len() {
                    break;
                }
                oids[next] = Some(line.to_owned());
                next += 1;
            }
            match failure {
                None => break,
                Some(error) if error.timed_out() => return Ok((oids, true)),
                Some(CommandError {
                    kind: CommandErrorKind::Exited(_),
                    ..
                }) => next += 1, // git stops at the file it could not read
                Some(error) => return Err(Stop::Failed(error.to_string())),
            }
        }
        Ok((oids, false))
    }
    /// Which of these objects the store can still read (a repository's gc can take borrowed ones).
    async fn present(&self, oids: &[&str], deadline: Instant) -> Result<HashSet<String>, Stop> {
        if oids.is_empty() {
            return Ok(HashSet::new());
        }
        let mut input = oids.join("\n").into_bytes();
        input.push(b'\n');
        let done = self
            .run(
                &["cat-file", "--batch-check"],
                None,
                Some(input),
                Limits {
                    timeout: left(deadline)?,
                    max_buffer: 16 * 1024 * 1024,
                },
            )
            .await
            .map_err(git_stop)?;
        Ok(String::from_utf8_lossy(&done.stdout)
            .lines()
            .filter(|line| !line.ends_with("missing"))
            .filter_map(|line| line.split(' ').next())
            .map(str::to_owned)
            .collect())
    }
    /// The bytes of these objects, read in one process: keep the sum small.
    async fn read(
        &self,
        blobs: &[&Blob],
        timeout: Duration,
    ) -> Result<HashMap<String, Vec<u8>>, String> {
        if blobs.is_empty() {
            return Ok(HashMap::new());
        }
        let mut input = blobs
            .iter()
            .map(|blob| blob.oid.as_str())
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes();
        input.push(b'\n');
        let total: u64 = blobs.iter().map(|blob| blob.size + 128).sum();
        let done = self
            .run(
                &["cat-file", "--batch"],
                None,
                Some(input),
                Limits {
                    timeout,
                    max_buffer: total as usize + 1024,
                },
            )
            .await
            .map_err(|e| format!("The snapshot could not be read: {e}"))?;
        parse_batch(&done.stdout)
    }
}

/// A path list for `GIT_ALTERNATE_OBJECT_DIRECTORIES`, which is split at the platform's separator
/// unless the entry is quoted.
fn alternates_value(objects: &Path) -> String {
    let text = objects.to_string_lossy().replace('\\', "/");
    let separator = if cfg!(windows) { ';' } else { ':' };
    if text.contains(separator) || text.starts_with('"') {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        text
    }
}

/// A tree's `a/b` under a root, spelled as the ledger and the file tools spell it.
fn under(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(relative.split('/'));
    path
}

fn nul_strings(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .filter_map(|part| std::str::from_utf8(part).ok())
        .map(str::to_owned)
        .collect()
}

fn parse_batch(mut bytes: &[u8]) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut found = HashMap::new();
    while !bytes.is_empty() {
        let end = bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or("The snapshot could not be read")?;
        let header = String::from_utf8_lossy(&bytes[..end]).into_owned();
        let parts: Vec<&str> = header.split(' ').collect();
        let [oid, _, size] = parts[..] else {
            return Err("The snapshot no longer holds a file it recorded".into());
        };
        let size: usize = size.parse().map_err(|_| "The snapshot could not be read")?;
        let body = bytes
            .get(end + 1..end + 1 + size)
            .ok_or("The snapshot could not be read")?;
        found.insert(oid.to_owned(), body.to_vec());
        bytes = bytes.get(end + 2 + size..).unwrap_or_default();
    }
    Ok(found)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Stat {
    size: u64,
    modified: (i64, u32),
    extra: u64,
    exec: bool,
    oid: String,
    hashed_at: u64,
}
impl Stat {
    fn same_file(&self, other: &Self) -> bool {
        self.size == other.size
            && self.modified == other.modified
            && self.extra == other.extra
            && self.exec == other.exec
    }
    /// Hashed long enough after its last write that another write would have moved the clock.
    fn settled(&self) -> bool {
        self.hashed_at
            .saturating_sub(self.modified.0.max(0) as u64 * 1000)
            >= RACY_MILLIS
    }
}
fn stat_of(meta: &std::fs::Metadata) -> Stat {
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|time| (time.as_secs() as i64, time.subsec_nanos()))
        .unwrap_or((0, 0));
    #[cfg(unix)]
    let (extra, exec) = {
        use std::os::unix::fs::MetadataExt;
        (
            meta.ino() ^ (meta.ctime() as u64) ^ ((meta.ctime_nsec() as u64) << 32),
            meta.mode() & 0o111 != 0,
        )
    };
    #[cfg(windows)]
    let (extra, exec) = {
        use std::os::windows::fs::MetadataExt;
        (meta.creation_time(), false)
    };
    #[cfg(not(any(unix, windows)))]
    let (extra, exec) = (0, false);
    Stat {
        size: meta.len(),
        modified,
        extra,
        exec,
        oid: String::new(),
        hashed_at: 0,
    }
}
type StatCache = HashMap<String, Stat>;
/// What a path holds on disk: its hash, whether it is executable and its mode; nothing when absent.
type DiskEntry = Result<Option<(String, bool, Option<u32>)>, String>;
/// A snapshot's own files: replaced whole, and none of the ledger's durability or failure injection.
fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing parent")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = parent.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let written = std::fs::write(&temp, bytes).and_then(|_| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written.map_err(|e| e.to_string())
}
fn read_stats(folder: &Path) -> StatCache {
    std::fs::read(folder.join("stat.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
fn write_stats(folder: &Path, stats: &StatCache) {
    let written = serde_json::to_vec(stats)
        .map_err(|e| e.to_string())
        .and_then(|bytes| write_file(&folder.join("stat.json"), &bytes));
    if let Err(error) = written {
        tracing::debug!("workspace snapshot: stat cache not saved: {error}");
    }
}

struct Listed {
    path: String,
    tracked: bool,
}
/// What Git calls this root's files: everything it tracks and everything untracked and not ignored.
fn parse_listing(stdout: &[u8]) -> Vec<Listed> {
    let mut rows: BTreeMap<String, bool> = BTreeMap::new();
    for row in nul_strings(stdout) {
        let Some((tag, path)) = row.split_once(' ') else {
            continue;
        };
        *rows.entry(path.to_owned()).or_default() |= tag != "?";
    }
    rows.into_iter()
        .map(|(path, tracked)| Listed { path, tracked })
        .collect()
}

#[derive(Default)]
struct Sorted {
    ready: Vec<(String, Stat)>,
    hash: Vec<(String, Stat)>,
    skipped: Vec<Skipped>,
    skipped_count: usize,
}
impl Sorted {
    fn skip(&mut self, path: String, reason: &str) {
        self.skipped_count += 1;
        if self.skipped.len() < MAX_NAMED_SKIPS {
            self.skipped.push(Skipped {
                path,
                reason: reason.into(),
            });
        }
    }
}
/// Reads no file, only what each one is. Runs off the async threads: a large root takes a while.
fn sort_files(
    root: &Path,
    listed: Vec<Listed>,
    stats: &StatCache,
    data_dir: Option<&Path>,
    deadline: Instant,
) -> Result<Sorted, Stop> {
    let mut sorted = Sorted::default();
    for (index, item) in listed.into_iter().enumerate() {
        if index % 512 == 0 {
            left(deadline)?;
        }
        let path = item.path;
        if path.ends_with('/') {
            sorted.skip(path, "nested_repository");
            continue;
        }
        if path.starts_with('"') || path.contains('\n') {
            sorted.skip(path, "unsupported_name");
            continue;
        }
        let full = root.join(&path);
        if data_dir.is_some_and(|data| full.starts_with(data)) {
            continue;
        }
        let meta = match std::fs::symlink_metadata(&full) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            // A parent that is no folder any more: the file is gone too.
            Err(_) if !full.parent().is_some_and(Path::is_dir) => continue,
            Err(_) => {
                sorted.skip(path, "unreadable");
                continue;
            }
        };
        if meta.is_dir() {
            sorted.skip(path, "nested_repository");
            continue;
        }
        if !meta.is_file() || paths::reject_link(&full).is_err() {
            sorted.skip(path, "link");
            continue;
        }
        let limit = if item.tracked {
            MAX_CAPTURED as u64
        } else {
            MAX_UNTRACKED
        };
        if meta.len() > limit {
            sorted.skip(path, "too_large");
            continue;
        }
        let stat = stat_of(&meta);
        match stats.get(&path) {
            Some(known) if known.same_file(&stat) && known.settled() => {
                let known = known.clone();
                sorted.ready.push((path, known));
            }
            _ => sorted.hash.push((path, stat)),
        }
    }
    Ok(sorted)
}

async fn capture(dir: &Path, root: &Path, deadline: Instant) -> Result<RootSnapshot, Stop> {
    let objects = Objects::open(dir, root, deadline).await?;
    // Against the user's own index, read only.
    let listing = objects
        .git
        .exec_raw(
            &objects.working_dir,
            &[],
            &[
                "ls-files",
                "-z",
                "-t",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
            Limits {
                timeout: left(deadline)?,
                max_buffer: 256 * 1024 * 1024,
            },
        )
        .await
        .map_err(git_stop)?;
    let listed = parse_listing(&listing.stdout);
    if listed.len() > MAX_PATHS {
        return Err(Stop::TimedOut);
    }
    let mut stats = read_stats(&objects.folder);
    let data_dir = dir.ancestors().nth(3).map(Path::to_path_buf);
    let root_owned = root.to_path_buf();
    let known = std::mem::take(&mut stats);
    let (sorted, known) = tokio::task::spawn_blocking(move || {
        let sorted = sort_files(&root_owned, listed, &known, data_dir.as_deref(), deadline);
        (sorted, known)
    })
    .await
    .map_err(|e| Stop::Failed(e.to_string()))?;
    stats = known;
    let mut sorted = sorted?;

    let names: Vec<String> = sorted.hash.iter().map(|(path, _)| path.clone()).collect();
    let (oids, timed_out) = objects.hash(&names, true, deadline).await?;
    let now = crate::time::now_millis() as u64;
    let mut ready = std::mem::take(&mut sorted.ready);
    let hashed = std::mem::take(&mut sorted.hash);
    for ((path, mut stat), oid) in hashed.into_iter().zip(oids) {
        match oid {
            Some(oid) => {
                stat.oid = oid;
                stat.hashed_at = now;
                ready.push((path, stat));
            }
            None if timed_out => {}
            None => {
                // A file that vanished in the meantime is simply not there.
                if root.join(&path).exists() {
                    sorted.skip(path, "unreadable");
                }
            }
        }
    }
    // Progress survives a timeout, so a large first snapshot converges over a few turns.
    let mut fresh = StatCache::with_capacity(ready.len());
    for (path, stat) in &ready {
        fresh.insert(path.clone(), stat.clone());
    }
    if timed_out {
        for (path, stat) in stats {
            fresh.entry(path).or_insert(stat);
        }
        write_stats(&objects.folder, &fresh);
        return Err(Stop::TimedOut);
    }

    crate::native::remove_leftovers(&objects.folder, crate::native::LEFTOVER_AGE, |name| {
        name.starts_with("index-")
    });
    let index = objects
        .folder
        .join(format!("index-{}", uuid::Uuid::new_v4().simple()));
    let tree = write_tree(&objects, &index, &ready, deadline).await;
    let _ = std::fs::remove_file(&index);
    let _ = std::fs::remove_file(index.with_extension("lock"));
    let tree = match tree {
        Ok(tree) => tree,
        Err(stop) => {
            // A stat row that names an object no store has any more would fail every later try.
            let _ = std::fs::remove_file(objects.folder.join("stat.json"));
            return Err(stop);
        }
    };
    write_stats(&objects.folder, &fresh);
    Ok(RootSnapshot {
        root: root.to_path_buf(),
        status: "captured".into(),
        tree: Some(tree),
        note: None,
        skipped: sorted.skipped,
        skipped_count: sorted.skipped_count,
        changed_count: 0,
        changed_paths: vec![],
    })
}

async fn write_tree(
    objects: &Objects,
    index: &Path,
    files: &[(String, Stat)],
    deadline: Instant,
) -> Result<String, Stop> {
    let mut input = Vec::with_capacity(files.len() * 80);
    for (path, stat) in files {
        let mode = if stat.exec { "100755" } else { "100644" };
        input.extend_from_slice(format!("{mode} {}\t{path}\0", stat.oid).as_bytes());
    }
    let private_index = || Some(("GIT_INDEX_FILE", index.to_string_lossy().into_owned()));
    objects
        .run(
            &["update-index", "-z", "--index-info"],
            private_index(),
            Some(input),
            Limits {
                timeout: left(deadline)?,
                max_buffer: 1024 * 1024,
            },
        )
        .await
        .map_err(git_stop)?;
    let written = objects
        .run(
            &["write-tree"],
            private_index(),
            None,
            Limits {
                timeout: left(deadline)?,
                max_buffer: 1024,
            },
        )
        .await
        .map_err(git_stop)?;
    let tree = String::from_utf8_lossy(&written.stdout).trim().to_owned();
    if !matches!(tree.len(), 40 | 64) {
        return Err(Stop::Failed("git write-tree gave no tree".into()));
    }
    Ok(tree)
}

async fn capture_root(dir: &Path, root: &Path, bound: Duration) -> RootSnapshot {
    let deadline = Instant::now() + bound;
    match capture(dir, root, deadline).await {
        Ok(captured) => captured,
        Err(Stop::NotGit) => RootSnapshot::without_tree(root, "not_git", "Not a Git work tree"),
        Err(Stop::TimedOut) => RootSnapshot::without_tree(
            root,
            "timed_out",
            format!("Gave up after {} seconds", bound.as_secs()),
        ),
        Err(Stop::Failed(note)) => RootSnapshot::without_tree(root, "failed", note),
    }
}

/// Whether the last snapshots of this root all ran out of time.
fn too_slow(earlier: &[Snapshot], root: &Path) -> bool {
    let recent: Vec<&RootSnapshot> = earlier
        .iter()
        .rev()
        .filter_map(|snapshot| snapshot.root(root))
        .take(SLOW_AFTER)
        .collect();
    recent.len() == SLOW_AFTER
        && recent
            .iter()
            .all(|entry| matches!(entry.status.as_str(), "timed_out" | "too_slow"))
}

/// Take one snapshot of every root. Nothing here can fail a turn: a root that cannot be captured
/// has a record that says why, and a record that cannot be written costs that turn its coverage.
/// Returns what pruning removed, for the journal.
pub(crate) async fn take(
    dir: &Path,
    session: &str,
    run: &str,
    seq: u64,
    phase: Phase,
    roots: &[PathBuf],
) -> Option<Value> {
    use futures_util::FutureExt;
    let taken = take_within(dir, session, run, seq, phase, roots, TIME_BOUND);
    std::panic::AssertUnwindSafe(taken)
        .catch_unwind()
        .await
        .unwrap_or(None)
}

/// The tools that leave the folders as they are. A turn runs these while its opening snapshot is
/// still being taken; any other tool waits for it first, an MCP tool and a delegated task included,
/// because what they change is what the snapshot is for.
const LEAVES_FILES: [&str; 24] = [
    "search_chats",
    "list_files",
    "read_file",
    "search_files",
    "search_code",
    "list_symbols",
    "find_definitions",
    "find_references",
    "map_project",
    "git_status",
    "git_diff",
    "git_log",
    "update_plan",
    "read_plan",
    "read_skill",
    "ask_user",
    "offer_new_chat",
    "web_fetch",
    "web_search",
    // The canvas and the notes are the chat's and the user's files, never the project's.
    "canvas_write",
    "canvas_edit",
    "canvas_read",
    "add_note",
    "read_notes",
];

/// Whether a tool has to wait for the turn's opening snapshot.
pub(crate) fn changes_files(tool: &str) -> bool {
    !LEAVES_FILES.contains(&tool)
}

/// A turn's opening snapshot, taken beside the turn instead of in front of it. A folder that takes
/// seconds to list held up the first model request by that long at every turn, while a turn's
/// first replies only read. The snapshot is waited for before the first tool that may change a
/// file ([`changes_files`]) and at the end of a turn that ran none, so every turn that was not
/// stopped still has it before its closing snapshot is taken.
#[derive(Default)]
pub(crate) struct Opening(std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>);

impl Opening {
    fn handle(&self) -> Option<tokio::task::JoinHandle<()>> {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }

    /// Starts taking the snapshot. Nothing waits for it yet.
    pub(crate) fn start(
        &self,
        dir: PathBuf,
        session: String,
        run: String,
        seq: u64,
        roots: Vec<PathBuf>,
    ) {
        let task = tokio::spawn(async move {
            take(&dir, &session, &run, seq, Phase::Before, &roots).await;
        });
        let earlier = self
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .replace(task);
        if let Some(earlier) = earlier {
            earlier.abort();
        }
    }

    /// Returns once the snapshot is there, or has been given up as [`take`] gives one up. A Stop
    /// does not wait: the snapshot is dropped with the processes it started, and a turn stopped
    /// before it was taken changed nothing, so it has no snapshot to close either.
    pub(crate) async fn taken(&self, cancel: &std::sync::atomic::AtomicBool) -> Result<(), String> {
        let Some(mut task) = self.handle() else {
            return Ok(());
        };
        tokio::select! {
            biased;
            _ = crate::native::provider::cancelled(cancel) => {
                task.abort();
                let _ = task.await;
                Err("Cancelled".into())
            }
            _ = &mut task => Ok(()),
        }
    }

    /// The end of the turn: a stopped turn drops a snapshot nothing waited for, any other turn has
    /// it before its closing snapshot.
    pub(crate) async fn close(&self, stopped: bool) {
        let Some(task) = self.handle() else {
            return;
        };
        if stopped {
            task.abort();
        }
        let _ = task.await;
    }
}

async fn take_within(
    dir: &Path,
    session: &str,
    run: &str,
    seq: u64,
    phase: Phase,
    roots: &[PathBuf],
    bound: Duration,
) -> Option<Value> {
    let earlier = read_snapshots(dir);
    let opening = earlier
        .iter()
        .find(|snapshot| snapshot.run_id == run && snapshot.phase == Phase::Before);
    // A turn with no opening snapshot (plan mode) has nothing to close.
    if phase == Phase::After && opening.is_none() {
        return None;
    }
    let mut entries = Vec::with_capacity(roots.len());
    for root in roots {
        let mut entry = if too_slow(&earlier, root) {
            RootSnapshot::without_tree(
                root,
                "too_slow",
                "This folder took too long to snapshot, so this chat stopped trying",
            )
        } else {
            capture_root(dir, root, bound).await
        };
        if let (Phase::After, Some(tree), Some(start)) = (
            phase,
            entry.tree.clone(),
            opening
                .and_then(|snapshot| snapshot.root(root))
                .and_then(|entry| entry.tree.clone()),
        ) {
            if tree != start {
                let deadline = Instant::now() + Duration::from_secs(5);
                if let Ok(objects) = Objects::open(dir, root, deadline).await {
                    if let Ok(mut changed) = objects.diff(&start, &tree, deadline).await {
                        entry.changed_count = changed.len();
                        changed.truncate(MAX_CHANGED_NAMES);
                        entry.changed_paths = changed;
                    }
                }
            }
        }
        entries.push(entry);
    }
    let snapshot = Snapshot {
        schema_version: 1,
        snapshot_id: uuid::Uuid::new_v4().to_string(),
        session_id: session.into(),
        run_id: run.into(),
        seq,
        phase,
        created_at: crate::time::now_millis() as u64,
        roots: entries,
    };
    let path = dir
        .join("checkpoints/snapshots")
        .join(format!("{}.json", snapshot.snapshot_id));
    let written = serde_json::to_vec(&snapshot)
        .map_err(|e| e.to_string())
        .and_then(|bytes| write_file(&path, &bytes));
    if let Err(error) = written {
        tracing::warn!("workspace snapshot: the record was not saved: {error}");
    }
    if phase != Phase::After {
        return None;
    }
    prune(dir, roots, PRUNE_AT, MAX_TURNS, MAX_STORE_BYTES).await
}

/// After a restore or a recovery: what the files are now, so the restore's own writes are not taken
/// for somebody's changes between turns. A chat without snapshots stays without.
pub(super) async fn after_restore(
    runtime: &NativeRuntime,
    cwd: &str,
    session: &str,
    dir: &Path,
    restore: &str,
    roots: &[PathBuf],
) {
    if read_snapshots(dir).is_empty() {
        return;
    }
    let Ok(records) = runtime.store.read(cwd, session) else {
        return;
    };
    let seq = journal_seq(&records);
    take(dir, session, restore, seq, Phase::Restored, roots).await;
}

fn folder_bytes(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => folder_bytes(&entry.path()),
            _ => entry.metadata().map(|meta| meta.len()).unwrap_or(0),
        })
        .sum()
}

#[cfg(test)]
pub(super) async fn take_for_test(
    dir: &Path,
    session: &str,
    run: &str,
    seq: u64,
    phase: Phase,
    roots: &[PathBuf],
    bound: Duration,
) {
    take_within(dir, session, run, seq, phase, roots, bound).await;
}

#[cfg(test)]
pub(super) async fn prune_for_test(
    dir: &Path,
    roots: &[PathBuf],
    prune_at: usize,
    keep: usize,
) -> Option<Value> {
    prune(dir, roots, prune_at, keep, MAX_STORE_BYTES).await
}

/// Keep the newest turns and what they need. The oldest go first, and the journal says which.
async fn prune(
    dir: &Path,
    roots: &[PathBuf],
    prune_at: usize,
    keep: usize,
    max_bytes: u64,
) -> Option<Value> {
    let (snapshots, unreadable) = read_snapshot_records(dir);
    if !unreadable.is_empty() {
        // A record that was not read may be a kept turn's, and the objects only its tree reaches
        // would look unused: this pass removes nothing. One that can be read again counts at the
        // next pass. One whose bytes are no record never will, so it is set aside with its bytes
        // kept, and the next pass goes on without it instead of letting the store grow for days.
        for unread in &unreadable {
            tracing::warn!(path = %unread.path.display(), corrupt = unread.corrupt, "workspace snapshot: a record could not be read, so nothing is pruned this time");
            if unread.corrupt {
                let mut aside = unread.path.clone().into_os_string();
                aside.push(".bad");
                if let Err(error) = std::fs::rename(&unread.path, &aside) {
                    tracing::warn!(%error, "workspace snapshot: a corrupt record was not set aside");
                }
            }
        }
        return None;
    }
    let mut runs: Vec<&str> = vec![];
    for snapshot in &snapshots {
        if !runs.contains(&snapshot.run_id.as_str()) {
            runs.push(&snapshot.run_id);
        }
    }
    let oversized = folder_bytes(&dir.join("checkpoints/workspace")) > max_bytes;
    let overcounted = runs.len() > prune_at;
    if !(overcounted || oversized && runs.len() > 1) {
        return None;
    }
    // Half at a time on size: the next turn takes more when that was not enough.
    let keep = if oversized {
        keep.min((runs.len() / 2).max(1))
    } else {
        keep
    };
    let (gone, kept) = runs.split_at(runs.len().saturating_sub(keep));
    let gone: Vec<String> = gone.iter().map(|run| (*run).to_owned()).collect();
    let kept: HashSet<&str> = kept.iter().copied().collect();
    for snapshot in &snapshots {
        if !kept.contains(snapshot.run_id.as_str()) {
            let _ = std::fs::remove_file(
                dir.join("checkpoints/snapshots")
                    .join(format!("{}.json", snapshot.snapshot_id)),
            );
        }
    }
    let deadline = Instant::now() + TIME_BOUND;
    for root in roots {
        let trees: Vec<&str> = snapshots
            .iter()
            .filter(|snapshot| kept.contains(snapshot.run_id.as_str()))
            .filter_map(|snapshot| snapshot.root(root))
            .filter_map(|entry| entry.tree.as_deref())
            .collect();
        drop_unreachable(dir, root, &trees, deadline).await;
    }
    Some(json!({
        "type": "workspace_snapshot_pruned",
        "runs": gone,
        "reason": if oversized { "size" } else { "turns" },
    }))
}

/// Remove the store's objects no kept tree reaches. One that cannot be worked out stays until a
/// later try: losing disk space for a while beats losing a kept snapshot.
async fn drop_unreachable(dir: &Path, root: &Path, trees: &[&str], deadline: Instant) {
    let folder = store_folder(dir, root);
    if !folder.is_dir() {
        return;
    }
    let Ok(objects) = Objects::open(dir, root, deadline).await else {
        return;
    };
    let mut live: HashSet<String> = trees.iter().map(|tree| (*tree).to_owned()).collect();
    let mut unique: Vec<&str> = trees.to_vec();
    unique.sort_unstable();
    unique.dedup();
    for tree in unique {
        let Ok(timeout) = left(deadline) else {
            return;
        };
        let Ok(listed) = objects
            .run(
                &["ls-tree", "-r", "-t", "-z", "--full-tree", tree],
                None,
                None,
                Limits {
                    timeout,
                    max_buffer: 256 * 1024 * 1024,
                },
            )
            .await
        else {
            return;
        };
        for row in nul_strings(&listed.stdout) {
            // <mode> SP <type> SP <object> TAB <path>
            if let Some(oid) = row.split(['\t', ' ']).nth(2) {
                live.insert(oid.to_owned());
            }
        }
    }
    let Ok(fans) = std::fs::read_dir(folder.join("objects")) else {
        return;
    };
    for fan in fans.flatten() {
        let name = fan.file_name().to_string_lossy().into_owned();
        if name.len() != 2 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(fan.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let oid = format!("{name}{}", entry.file_name().to_string_lossy());
            if !live.contains(&oid) {
                // Git writes its objects read-only, and Windows refuses to remove those.
                if let Ok(meta) = entry.metadata() {
                    let mut permissions = meta.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    permissions.set_readonly(false);
                    let _ = std::fs::set_permissions(entry.path(), permissions);
                }
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let _ = std::fs::remove_dir(fan.path());
    }
    let mut stats = read_stats(&folder);
    stats.retain(|_, stat| live.contains(&stat.oid));
    write_stats(&folder, &stats);
}

/// A tool whose effects the ledger cannot see.
fn outside_ledger(name: &str) -> bool {
    matches!(name, "run_command" | "start_process") || name.starts_with("mcp_")
}
fn ran_outside_ledger(records: &[Value], run: &str) -> bool {
    records.iter().any(|record| {
        record["runId"] == run
            && record["event"]["type"] == "tool_intent"
            && record["event"]["name"].as_str().is_some_and(outside_ledger)
    })
}

/// How many files a turn's commands changed, beside the ones the agent edited with its file tools.
pub(super) fn command_files(
    snapshots: &[Snapshot],
    records: &[Value],
    run: &str,
    edited: &BTreeSet<PathBuf>,
) -> usize {
    let closing = snapshots
        .iter()
        .find(|snapshot| snapshot.run_id == run && snapshot.phase == Phase::After);
    let Some(closing) = closing.filter(|_| ran_outside_ledger(records, run)) else {
        return 0;
    };
    closing
        .roots
        .iter()
        .map(|entry| {
            let named = entry
                .changed_paths
                .iter()
                .filter(|path| edited.contains(&entry.root.join(path)))
                .count();
            entry.changed_count.saturating_sub(named)
        })
        .sum()
}

#[derive(Clone, Debug)]
pub(crate) struct Blob {
    oid: String,
    size: u64,
    exec: bool,
}

/// Where a planned file's target bytes are.
#[derive(Clone, Debug)]
pub(crate) struct Source {
    objects: Arc<Objects>,
    target: Option<Blob>,
    /// The mode to restore. Off unix a file has none.
    mode: Option<u32>,
}

/// One file of a preview that the snapshots answer for.
pub(crate) struct Row {
    pub path: PathBuf,
    relative: String,
    pub conflict: Option<String>,
    pub original: Option<FileState>,
    pub source: Option<Source>,
    pub display: Value,
}

/// What the snapshots have to say about restoring one turn.
#[derive(Default)]
pub(crate) struct Plan {
    pub rows: Vec<Row>,
    /// Conflicts of no one file.
    pub conflicts: Vec<Value>,
    /// Per root what is covered and what is not, for the preview to state.
    pub coverage: Value,
    pub covered: bool,
    /// Files a command changed that are already as they were.
    at_target: BTreeSet<PathBuf>,
}
impl Plan {
    /// Whether the snapshots can answer for a file whose ledger chain broke.
    pub(super) fn takes_over(&self, path: &Path) -> bool {
        self.at_target.contains(path)
            || self
                .rows
                .iter()
                .any(|row| row.path == path && row.conflict.is_none())
    }
    /// The ledger answers for this file.
    pub(super) fn remove(&mut self, path: &Path) {
        self.rows.retain(|row| row.path != path);
        self.at_target.remove(path);
        let Some(roots) = self.coverage["roots"].as_array_mut() else {
            return;
        };
        for row in roots {
            let root = PathBuf::from(row["root"].as_str().unwrap_or_default());
            if let Some(left) = row["left"].as_array_mut() {
                left.retain(|file| under(&root, file["path"].as_str().unwrap_or_default()) != path);
            }
        }
    }
}

/// Never fails: what could not be worked out is a coverage row saying so.
pub(super) async fn plan(
    dir: &Path,
    records: &[Value],
    checkpoint: &str,
    roots: &[PathBuf],
) -> Plan {
    let snapshots = read_snapshots(dir);
    let deadline = Instant::now() + PLAN_BOUND;
    let mut plan = Plan::default();
    let mut coverage = vec![];
    for root in roots {
        let row = match plan_root(
            dir, records, &snapshots, checkpoint, root, deadline, &mut plan,
        )
        .await
        {
            Ok(row) => row,
            Err(stop) => {
                let (status, note) = match stop {
                    Stop::NotGit => ("not_git".to_owned(), None),
                    Stop::TimedOut => ("timed_out".to_owned(), None),
                    Stop::Failed(note) => ("failed".to_owned(), Some(note)),
                };
                // Files already planned for this root would be half an answer.
                plan.rows.retain(|row| !row.path.starts_with(root));
                json!({"root":root,"status":status,"note":note,"partial":false,"skipped":[],"skippedCount":0,"left":[]})
            }
        };
        coverage.push(row);
    }
    plan.covered = coverage.iter().any(|row| row["status"] == "captured");
    plan.coverage = json!({ "roots": coverage });
    if plan.rows.len() > MAX_ROWS {
        plan.conflicts.push(json!({"path":"","reason":format!("Commands changed more than {MAX_ROWS} files since this turn; restore them with Git instead.")}));
        plan.rows.clear();
    }
    plan
}

/// The diff of every pair of neighbouring snapshots, sorted by what it says about a file.
#[derive(Default)]
struct Walk {
    /// Changed during a turn that ran something the ledger cannot see.
    changed: BTreeSet<String>,
    /// Changed when no turn was running, or in a turn that ran nothing of the kind.
    between: BTreeSet<String>,
}

async fn walk_chain(
    objects: &Objects,
    records: &[Value],
    chain: &[(&Snapshot, &RootSnapshot)],
    deadline: Instant,
) -> Result<Walk, Stop> {
    let mut walk = Walk::default();
    for pair in chain.windows(2) {
        let ((first, a), (second, b)) = (pair[0], pair[1]);
        // A restore's own writes are nobody's change.
        if second.phase == Phase::Restored || a.tree == b.tree {
            continue;
        }
        let (Some(a), Some(b)) = (a.tree.as_deref(), b.tree.as_deref()) else {
            continue;
        };
        let diff = objects.diff(a, b, deadline).await?;
        let in_turn = first.run_id == second.run_id
            && first.phase == Phase::Before
            && second.phase == Phase::After
            && ran_outside_ledger(records, &first.run_id);
        if in_turn {
            walk.changed.extend(diff);
        } else {
            walk.between.extend(diff);
        }
    }
    Ok(walk)
}

/// A later turn that ran something the ledger cannot see, with no pair of snapshots to show what.
fn has_uncovered_turn(
    records: &[Value],
    chain: &[(&Snapshot, &RootSnapshot)],
    checkpoint: &str,
) -> bool {
    let mut later = false;
    for record in records {
        if record["event"]["type"] != "turn_started" {
            continue;
        }
        let Some(run) = record["runId"].as_str() else {
            continue;
        };
        later = later || run == checkpoint;
        if !later || !ran_outside_ledger(records, run) {
            continue;
        }
        let phases = chain
            .iter()
            .filter(|(snapshot, _)| snapshot.run_id == run)
            .count();
        if phases < 2 {
            return true;
        }
    }
    false
}

fn unix_mode(exec: bool, current: Option<u32>) -> Option<u32> {
    if !cfg!(unix) {
        return None;
    }
    // The bits Git does not record stay what they are.
    match current {
        Some(mode) if (mode & 0o111 != 0) == exec => Some(mode),
        _ => Some(if exec { 0o100755 } else { 0o100644 }),
    }
}

#[allow(clippy::too_many_arguments)]
async fn plan_root(
    dir: &Path,
    records: &[Value],
    snapshots: &[Snapshot],
    checkpoint: &str,
    root: &Path,
    deadline: Instant,
    plan: &mut Plan,
) -> Result<Value, Stop> {
    let start = snapshots
        .iter()
        .position(|snapshot| snapshot.run_id == checkpoint && snapshot.phase == Phase::Before);
    let opening = start.and_then(|start| snapshots[start].root(root));
    let Some((start, opening)) = start.zip(opening) else {
        return Ok(
            json!({"root":root,"status":"none","note":null,"partial":false,"skipped":[],"skippedCount":0,"left":[]}),
        );
    };
    if !opening.captured() {
        return Ok(
            json!({"root":root,"status":opening.status,"note":opening.note,"partial":false,"skipped":[],"skippedCount":0,"left":[]}),
        );
    }
    let chain: Vec<(&Snapshot, &RootSnapshot)> = snapshots[start..]
        .iter()
        .filter_map(|snapshot| snapshot.root(root).map(|entry| (snapshot, entry)))
        .filter(|(_, entry)| entry.captured())
        .collect();
    let (first, last) = (chain[0], chain[chain.len() - 1]);
    let objects = Arc::new(Objects::open(dir, root, deadline).await?);
    let walk = walk_chain(&objects, records, &chain, deadline).await?;

    let mut skipped: BTreeMap<String, String> = BTreeMap::new();
    let mut skipped_count = 0;
    let mut named_all = true;
    for (_, entry) in &chain {
        skipped_count = skipped_count.max(entry.skipped_count);
        named_all = named_all && entry.skipped.len() == entry.skipped_count;
        for skip in &entry.skipped {
            skipped
                .entry(skip.path.clone())
                .or_insert_with(|| skip.reason.clone());
        }
    }
    let rules_changed = walk
        .changed
        .iter()
        .chain(&walk.between)
        .any(|path| path.rsplit('/').next() == Some(".gitignore"));
    let partial = has_uncovered_turn(records, &chain, checkpoint);

    let candidates: Vec<&String> = walk
        .changed
        .iter()
        .filter(|path| !skipped.contains_key(*path))
        .collect();
    let mut left_alone: Vec<Value> = vec![];
    if candidates.is_empty() {
        return Ok(coverage_row(
            root,
            partial,
            &skipped,
            skipped_count,
            left_alone,
        ));
    }
    let (Some(first_tree), Some(last_tree)) = (first.1.tree.as_deref(), last.1.tree.as_deref())
    else {
        return Err(Stop::Failed("A snapshot has no tree".into()));
    };
    let target_files = objects.list_tree(first_tree, deadline).await?;
    let last_files = objects.list_tree(last_tree, deadline).await?;

    // What each candidate holds on disk now.
    let mut on_disk: HashMap<&str, DiskEntry> = HashMap::new();
    let mut to_hash: Vec<String> = vec![];
    for path in &candidates {
        let full = under(root, path);
        match std::fs::symlink_metadata(&full) {
            Err(_) if !full.exists() => {
                on_disk.insert(path.as_str(), Ok(None));
            }
            Ok(meta) if meta.is_file() && paths::reject_link(&full).is_ok() => {
                to_hash.push((*path).clone());
            }
            _ => {
                on_disk.insert(
                    path.as_str(),
                    Err("It is no longer a regular file".to_owned()),
                );
            }
        }
    }
    let (oids, timed_out) = objects.hash(&to_hash, false, deadline).await?;
    if timed_out {
        return Err(Stop::TimedOut);
    }
    let names: BTreeMap<&str, Option<String>> =
        to_hash.iter().map(String::as_str).zip(oids).collect();
    for path in &candidates {
        let Some(oid) = names.get(path.as_str()) else {
            continue;
        };
        let meta = std::fs::metadata(under(root, path)).ok();
        let stat = meta.as_ref().map(stat_of);
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            meta.as_ref().map(|meta| meta.permissions().mode())
        };
        #[cfg(not(unix))]
        let mode = None;
        on_disk.insert(
            path.as_str(),
            match (oid, stat) {
                (Some(oid), Some(stat)) => Ok(Some((oid.clone(), stat.exec, mode))),
                _ => Err("It could not be read".to_owned()),
            },
        );
    }

    let target_oids: Vec<&str> = candidates
        .iter()
        .filter_map(|path| target_files.get(path.as_str()))
        .map(|blob| blob.oid.as_str())
        .collect();
    let present = objects.present(&target_oids, deadline).await?;
    let opened_at = first.0.created_at;

    let mut rows: Vec<Row> = vec![];
    let mut text_budget = MAX_TEXT_TOTAL;
    let mut shown_targets: Vec<&Blob> = vec![];
    for path in &candidates {
        let target = target_files.get(path.as_str());
        let last_blob = last_files.get(path.as_str());
        let full = under(root, path);
        let held = |current: &Option<(String, bool, Option<u32>)>, blob: Option<&Blob>| match (
            current, blob,
        ) {
            (None, None) => true,
            (Some((oid, exec, _)), Some(blob)) => oid == &blob.oid && *exec == blob.exec,
            _ => false,
        };
        let state = on_disk
            .remove(path.as_str())
            .unwrap_or_else(|| Err("It could not be read".to_owned()));
        let mut conflict = None;
        let mut current_mode = None;
        match &state {
            Err(reason) => conflict = Some(reason.clone()),
            Ok(current) => {
                current_mode = current.as_ref().and_then(|row| row.2);
                if held(current, target) {
                    plan.at_target.insert(full);
                    continue;
                }
                if !held(current, last_blob) {
                    conflict = Some("It changed after the last turn ended".to_owned());
                } else if walk.between.contains(*path) {
                    conflict = Some("It changed between turns, outside this checkpoint".to_owned());
                } else if target.is_some_and(|blob| !present.contains(&blob.oid)) {
                    conflict = Some("The snapshot no longer holds this file".to_owned());
                }
            }
        }
        // Deleting is the one write that cannot be looked at afterwards: only a file the snapshots
        // can show the turn created goes, and anything in doubt stays and is named.
        if target.is_none() && conflict.is_none() {
            let reason = if rules_changed {
                Some("ignore_rules_changed")
            } else if !named_all {
                Some("not_all_skips_named")
            } else if modified_before(&full, opened_at) {
                Some("older_than_turn")
            } else {
                None
            };
            if let Some(reason) = reason {
                left_alone.push(json!({"path":path,"reason":reason}));
                continue;
            }
        }
        let scope = [root.to_path_buf()];
        let original = match FileState::observe_raw(&full) {
            Ok(original) if !original.readonly => {
                // The same check the restore makes, so a path it would refuse shows here.
                match original.matches(&scope, &full, true) {
                    Ok(true) => {}
                    Ok(false) => {
                        conflict
                            .get_or_insert_with(|| "It changed while it was checked".to_owned());
                    }
                    Err(error) => {
                        conflict.get_or_insert(error);
                    }
                }
                Some(original)
            }
            Ok(_) => {
                conflict.get_or_insert_with(|| "File is read-only".to_owned());
                None
            }
            Err(error) => {
                conflict.get_or_insert(error);
                None
            }
        };
        let current_oid = state
            .as_ref()
            .ok()
            .and_then(|current| current.as_ref())
            .map(|row| row.0.clone());
        let mode = target.and_then(|blob| unix_mode(blob.exec, current_mode));
        if let Some(blob) = target {
            if blob.size <= MAX_TEXT_FILE && blob.size <= text_budget {
                text_budget -= blob.size;
                shown_targets.push(blob);
            }
        }
        rows.push(Row {
            relative: (*path).clone(),
            source: conflict.is_none().then(|| Source {
                objects: objects.clone(),
                target: target.cloned(),
                mode,
            }),
            display: json!({
                "path": full,
                "action": if target.is_some() { "modify" } else { "delete" },
                "source": "command",
                "beforeHash": original.as_ref().and_then(|state| state.sha256.clone()).or(current_oid),
                "afterHash": target.map(|blob| blob.oid.clone()),
                "conflict": conflict,
            }),
            path: full,
            conflict,
            original,
        });
    }

    // Text for the rows, within a budget: a preview has to stay a preview.
    let shown: HashMap<String, Vec<u8>> = if shown_targets.is_empty() {
        HashMap::new()
    } else {
        let present: Vec<&Blob> = shown_targets
            .into_iter()
            .filter(|blob| present.contains(&blob.oid))
            .collect();
        let timeout = left(deadline)?;
        objects.read(&present, timeout).await.unwrap_or_default()
    };
    for row in &mut rows {
        fill_text(row, &shown, &target_files, &mut text_budget);
    }
    plan.rows.append(&mut rows);
    Ok(coverage_row(
        root,
        partial,
        &skipped,
        skipped_count,
        left_alone,
    ))
}

fn coverage_row(
    root: &Path,
    partial: bool,
    skipped: &BTreeMap<String, String>,
    skipped_count: usize,
    left_alone: Vec<Value>,
) -> Value {
    let named: Vec<Value> = skipped
        .iter()
        .map(|(path, reason)| json!({"path":path,"reason":reason}))
        .collect();
    json!({"root":root,"status":"captured","note":null,"partial":partial,"skipped":named,"skippedCount":skipped_count.max(skipped.len()),"left":left_alone})
}

fn modified_before(path: &Path, millis: u64) -> bool {
    let modified = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
    modified.is_some_and(|time| (time.as_millis() as u64).saturating_add(RACY_MILLIS) < millis)
}

fn fill_text(
    row: &mut Row,
    shown: &HashMap<String, Vec<u8>>,
    target_files: &HashMap<String, Blob>,
    budget: &mut u64,
) {
    let target = target_files.get(&row.relative);
    let after: Option<Option<&[u8]>> = match target {
        None => Some(None),
        Some(blob) => shown.get(&blob.oid).map(|bytes| Some(bytes.as_slice())),
    };
    let current_size = row.original.as_ref().and_then(|state| state.byte_length);
    let before = if !row.path.exists() {
        Some(vec![])
    } else if current_size.is_some_and(|size| size <= MAX_TEXT_FILE && size <= *budget) {
        *budget -= current_size.unwrap_or(0);
        files::read_limited(&row.path, MAX_TEXT_FILE as usize).ok()
    } else {
        None
    };
    let display = &mut row.display;
    let (Some(after), Some(before)) = (after, before) else {
        display["beforeText"] = json!("");
        display["afterText"] = json!("");
        display["encoding"] = json!("utf-8");
        display["textOmitted"] = json!(true);
        return;
    };
    match (
        files::decode(&before),
        files::decode(after.unwrap_or_default()),
    ) {
        (Ok((before_text, encoding)), Ok((after_text, after_encoding))) => {
            display["beforeText"] = json!(before_text);
            display["afterText"] = json!(after_text);
            let shown = if before.is_empty() {
                after_encoding
            } else {
                encoding
            };
            display["encoding"] = json!(encoding_name(shown));
        }
        _ => {
            display["beforeText"] = json!("");
            display["afterText"] = json!("");
            display["encoding"] = json!("utf-8");
            display["binary"] = json!(true);
        }
    }
}

/// Before the first write of a restore: keep the bytes of every file it will write and of every file
/// it will replace, so nothing of it depends on the snapshot any more.
pub(super) async fn materialize(dir: &Path, planned: &mut [PlannedFile]) -> Result<(), String> {
    let mut start = 0;
    while start < planned.len() {
        // One process at a time, one store at a time, a bounded amount at a time.
        let mut end = start;
        let mut total = 0;
        let mut store = None;
        let mut blobs: Vec<Blob> = vec![];
        while end < planned.len() {
            let Some(source) = &planned[end].snapshot else {
                end += 1;
                continue;
            };
            if store.is_some_and(|store: &Arc<Objects>| !Arc::ptr_eq(store, &source.objects)) {
                break;
            }
            let size = source.target.as_ref().map_or(0, |blob| blob.size);
            if total > 0 && total + size > READ_CHUNK {
                break;
            }
            total += size;
            store = Some(&source.objects);
            blobs.extend(source.target.clone());
            end += 1;
        }
        let bytes = match store.filter(|_| !blobs.is_empty()) {
            Some(store) => {
                let refs: Vec<&Blob> = blobs.iter().collect();
                store.read(&refs, Duration::from_secs(120)).await?
            }
            None => HashMap::new(),
        };
        for file in &mut planned[start..end] {
            let Some(source) = &file.snapshot else {
                continue;
            };
            let target = match &source.target {
                Some(blob) => Some(
                    bytes
                        .get(&blob.oid)
                        .ok_or("The snapshot no longer holds a file it recorded")?
                        .as_slice(),
                ),
                None => None,
            };
            file.target = FileState::raw_target(dir, target, source.mode)?;
            file.original.keep_raw(dir, &file.path)?;
        }
        start = end;
    }
    Ok(())
}
