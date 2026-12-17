use super::{check, read_limited, reject_link, Limits, SafeGit};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Repo {
    pub top: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub index: PathBuf,
    pub head: String,
}

/// Said instead of Git's exit code when no folder from the source up holds `.git`.
pub(super) const NOT_A_REPOSITORY: &str = "The project is not a Git repository. A task that edits files works in a Git worktree of the project: make the project a Git repository with a first commit, or give the task read_only.";

/// Git looks for `.git` (a folder, or a file in a linked worktree) in the folder and in each one above it.
fn inside_a_repository(cwd: &Path) -> bool {
    cwd.ancestors().any(|dir| dir.join(".git").exists())
}

fn exact_utf8(bytes: Vec<u8>, context: &str) -> Result<String, String> {
    let s = String::from_utf8(bytes).map_err(|_| format!("{context} contains a non-UTF-8 path"))?;
    Ok(s.trim_end_matches(['\r', '\n']).to_string())
}
async fn git_text(
    git: &SafeGit,
    cwd: &Path,
    args: &[&str],
    limits: Limits,
) -> Result<String, String> {
    let cwd = cwd.to_str().ok_or("Git cwd is not UTF-8")?;
    let out = git
        .exec_raw(cwd, &[], args, limits)
        .await
        .map_err(|e| format!("Git {} failed: {e}", args.join(" ")))?;
    exact_utf8(out.stdout, "Git output")
}
async fn git_path(
    git: &SafeGit,
    cwd: &Path,
    args: &[&str],
    limits: Limits,
) -> Result<PathBuf, String> {
    let path = PathBuf::from(git_text(git, cwd, args, limits).await?);
    let path = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    fs::canonicalize(path).map_err(|e| format!("Git path is inaccessible: {e}"))
}
async fn git_raw(
    git: &SafeGit,
    cwd: &str,
    config: &[String],
    args: &[&str],
    limits: Limits,
) -> Result<Vec<u8>, String> {
    git.exec_raw(cwd, config, args, limits)
        .await
        .map(|r| r.stdout)
        .map_err(|e| format!("Git {} failed: {e}", args.join(" ")))
}
impl Repo {
    pub async fn inspect(git: &SafeGit, cwd: &Path, limits: Limits) -> Result<Self, String> {
        let cwd =
            fs::canonicalize(cwd).map_err(|e| format!("Source folder is inaccessible: {e}"))?;
        reject_link(&cwd)?;
        if !inside_a_repository(&cwd) {
            return Err(NOT_A_REPOSITORY.into());
        }
        if git_text(git, &cwd, &["rev-parse", "--is-bare-repository"], limits).await? != "false" {
            return Err("Bare repositories cannot host native delegated worktrees".into());
        }
        if git_text(git, &cwd, &["rev-parse", "--is-inside-work-tree"], limits).await? != "true" {
            return Err("Source is not inside a Git worktree".into());
        }
        let top = git_path(
            git,
            &cwd,
            &["rev-parse", "--path-format=absolute", "--show-toplevel"],
            limits,
        )
        .await?;
        let git_dir = git_path(
            git,
            &cwd,
            &["rev-parse", "--path-format=absolute", "--absolute-git-dir"],
            limits,
        )
        .await?;
        let common_dir = git_path(
            git,
            &cwd,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            limits,
        )
        .await?;
        let head = git_text(
            git,
            &cwd,
            &["rev-parse", "--verify", "HEAD^{commit}"],
            limits,
        )
        .await
        .map_err(|error| {
            format!("The Git repository has no commit to start a worktree from ({error}); commit once first.")
        })?;
        if head.len() != 40 && head.len() != 64 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Git HEAD is not a valid local commit".into());
        }
        let index_text = git_text(
            git,
            &cwd,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
            limits,
        )
        .await?;
        let index = PathBuf::from(index_text);
        let index = if index.is_absolute() {
            index
        } else {
            cwd.join(index)
        };
        // Git's index may not exist yet in a freshly registered --no-checkout worktree.
        let index = index
            .parent()
            .ok_or("Missing Git index parent")?
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join(index.file_name().ok_or("Missing Git index name")?);
        let dotgit = top.join(".git");
        reject_link(&dotgit)?;
        let meta = fs::symlink_metadata(&dotgit).map_err(|e| e.to_string())?;
        if meta.is_dir() {
            if fs::canonicalize(&dotgit).map_err(|e| e.to_string())? != git_dir
                || git_dir != common_dir
            {
                return Err("Source Git directory identity is inconsistent".into());
            }
        } else if meta.is_file() {
            let pointer = String::from_utf8(read_limited(&dotgit, 4096)?)
                .map_err(|_| "Invalid Git pointer encoding")?;
            let value = pointer
                .strip_prefix("gitdir: ")
                .ok_or("Invalid Git worktree pointer")?
                .trim();
            let value = PathBuf::from(value);
            let value = if value.is_absolute() {
                value
            } else {
                top.join(value)
            };
            if fs::canonicalize(value).map_err(|e| e.to_string())? != git_dir {
                return Err("Git worktree pointer does not match Git directory".into());
            }
            let backlink = String::from_utf8(read_limited(&git_dir.join("gitdir"), 4096)?)
                .map_err(|_| "Invalid Git worktree backlink")?;
            let back = PathBuf::from(backlink.trim());
            let back = if back.is_absolute() {
                back
            } else {
                git_dir.join(back)
            };
            if fs::canonicalize(back).map_err(|e| e.to_string())?
                != fs::canonicalize(&dotgit).map_err(|e| e.to_string())?
            {
                return Err("Git worktree backlink is inconsistent".into());
            }
            let common = String::from_utf8(read_limited(&git_dir.join("commondir"), 4096)?)
                .map_err(|_| "Invalid Git common-dir pointer")?;
            let value = PathBuf::from(common.trim());
            let value = if value.is_absolute() {
                value
            } else {
                git_dir.join(value)
            };
            if fs::canonicalize(value).map_err(|e| e.to_string())? != common_dir {
                return Err("Git worktree common directory is inconsistent".into());
            }
        } else {
            return Err("Git metadata path is not a regular pointer or directory".into());
        }
        Ok(Self {
            top,
            git_dir,
            common_dir,
            index,
            head,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Evidence {
    pub paths: BTreeSet<String>,
    pub index_sha256: String,
    pub dirty_path_count: usize,
}

fn nul_records<'a>(bytes: &'a [u8], label: &str) -> Result<Vec<&'a [u8]>, String> {
    if !bytes.is_empty() && bytes.last() != Some(&0) {
        return Err(format!("Git {label} output is not NUL terminated"));
    }
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    Ok(bytes[..bytes.len() - 1].split(|b| *b == 0).collect())
}
pub(super) fn validate_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 32760 || path.contains(['\0', '\\']) || path.starts_with('/')
    {
        return Err("Invalid repository path".into());
    }
    for part in path.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || part.contains(':')
            || part.eq_ignore_ascii_case(".git")
        {
            return Err(format!("Unsafe repository path: {path}"));
        }
        let base = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            base.strip_prefix(p)
                .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
        }) {
            return Err(format!("Device name in repository path: {path}"));
        }
    }
    Ok(())
}
fn decode_path(bytes: &[u8]) -> Result<String, String> {
    let path = std::str::from_utf8(bytes)
        .map_err(|_| "Repository contains a non-UTF-8 filename")?
        .to_owned();
    validate_path(&path)?;
    Ok(path)
}
fn fold_path(path: &str) -> String {
    path.to_lowercase()
}
fn insert_path(
    paths: &mut BTreeSet<String>,
    folded: &mut BTreeMap<String, String>,
    path: String,
) -> Result<(), String> {
    if let Some(existing) = folded.insert(fold_path(&path), path.clone()) {
        if existing != path {
            return Err(format!(
                "Case-colliding repository paths: {existing} and {path}"
            ));
        }
    }
    paths.insert(path);
    Ok(())
}
impl Snapshot {
    /// The paths under `root`, relative to it: the checkout's top, or a folder inside it. Git lists
    /// only that folder when it runs there, so a folder of a larger repository is read alone and
    /// nothing beside it (another project with its own `.git`, a link, a sparse entry) stops it.
    pub async fn enumerate(
        git: &SafeGit,
        repo: &Repo,
        root: &Path,
        limits: Limits,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<Evidence, String> {
        if !root.starts_with(&repo.top) {
            return Err("The snapshot folder is not inside its Git checkout".into());
        }
        let inside = root != repo.top;
        let scan_root = root.to_path_buf();
        let scan_cancel = cancel.clone();
        tokio::task::spawn_blocking(move || scan_nested_git(&scan_root, &scan_cancel, deadline))
            .await
            .map_err(|e| format!("Nested repository scan worker did not join: {e}"))??;
        let cwd = root.to_str().ok_or("Repository path is not UTF-8")?;
        let filters = git.blanked_filters(cwd).await.map_err(|e| e.to_string())?;
        if !filters.is_empty() && filters.len() > 1024 {
            return Err("Too many Git filter settings".into());
        }
        let config = filters;
        let head = git_raw(git, cwd, &config, &["ls-tree", "-r", "-z", "HEAD"], limits).await?;
        let stage = git_raw(git, cwd, &config, &["ls-files", "--stage", "-z"], limits).await?;
        let untracked = git_raw(
            git,
            cwd,
            &config,
            &["ls-files", "--others", "--exclude-standard", "-z"],
            limits,
        )
        .await?;
        let flags = git_raw(git, cwd, &config, &["ls-files", "-v", "-z"], limits).await?;
        let mut status_args = vec![
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ];
        // `status` reports the whole repository wherever it runs; its paths count only here.
        if inside {
            status_args.extend(["--", "."]);
        }
        let status = git_raw(git, cwd, &config, &status_args, limits).await?;
        let mut paths = BTreeSet::new();
        let mut folded = BTreeMap::new();
        for record in nul_records(&head, "HEAD paths")? {
            let tab = record
                .iter()
                .position(|b| *b == b'\t')
                .ok_or("Malformed Git tree entry")?;
            let header =
                std::str::from_utf8(&record[..tab]).map_err(|_| "Malformed Git tree entry")?;
            let mode = header.split(' ').next().ok_or("Malformed Git tree entry")?;
            if mode != "100644" && mode != "100755" {
                return Err("Gitlinks, symlinks and special HEAD entries are unsupported".into());
            }
            insert_path(&mut paths, &mut folded, decode_path(&record[tab + 1..])?)?;
        }
        for record in nul_records(&stage, "index paths")? {
            let tab = record
                .iter()
                .position(|b| *b == b'\t')
                .ok_or("Malformed Git index entry")?;
            let header =
                std::str::from_utf8(&record[..tab]).map_err(|_| "Malformed Git index entry")?;
            let fields: Vec<_> = header.split(' ').collect();
            if fields.len() != 3 || fields[2] != "0" {
                return Err("Unmerged Git index entries are unsupported".into());
            }
            if fields[0] != "100644" && fields[0] != "100755" {
                return Err("Gitlinks, symlinks and special index entries are unsupported".into());
            }
            insert_path(&mut paths, &mut folded, decode_path(&record[tab + 1..])?)?;
        }
        for record in nul_records(&untracked, "untracked paths")? {
            insert_path(&mut paths, &mut folded, decode_path(record)?)?;
        }
        for record in nul_records(&flags, "index flags")? {
            if record.len() < 3 || record[1] != b' ' || record[0] != b'H' {
                return Err(
                    "Skip-worktree or assume-unchanged index entries are unsupported".into(),
                );
            }
        }
        let sparse = repo.git_dir.join("info").join("sparse-checkout");
        if sparse.exists()
            || repo
                .common_dir
                .join("info")
                .join("sparse-checkout")
                .exists()
        {
            return Err("Sparse checkouts are unsupported".into());
        }
        let shared = git_raw(
            git,
            cwd,
            &config,
            &["rev-parse", "--shared-index-path"],
            limits,
        )
        .await?;
        if !String::from_utf8(shared)
            .map_err(|_| "Invalid shared index path")?
            .trim()
            .is_empty()
        {
            return Err("Split Git index is unsupported".into());
        }
        let index_sha256 = if repo.index.exists() {
            let meta = fs::symlink_metadata(&repo.index).map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err(format!(
                    "Unsupported Git index file: {}",
                    repo.index.display()
                ));
            }
            hash_file(&repo.index, &cancel, deadline)?.sha256
        } else {
            format!("{:x}", Sha256::digest([]))
        };
        let mut dirty = BTreeSet::new();
        for record in nul_records(&status, "status")? {
            if record.len() >= 4 && record[2] == b' ' {
                dirty.insert(decode_path(&record[3..])?);
            } else {
                dirty.insert(decode_path(record)?);
            }
        }
        Ok(Evidence {
            dirty_path_count: dirty.len(),
            paths,
            index_sha256,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct FileRecord {
    pub path: String,
    pub sha256: Option<String>,
    pub bytes: u64,
    pub mode: String,
    pub encoding: String,
}
impl FileRecord {
    pub fn version(&self) -> serde_json::Value {
        serde_json::json!({"sha256":self.sha256,"bytes":self.bytes,"mode":self.mode,"encoding":self.encoding})
    }
}
#[derive(Clone)]
pub(super) struct Snapshot {
    pub root: PathBuf,
    pub files: Vec<FileRecord>,
    pub total_bytes: u64,
}
fn supported_file(path: &Path) -> Result<Option<fs::Metadata>, String> {
    let mut p = PathBuf::new();
    for c in path.components() {
        p.push(c);
        if matches!(c, Component::Prefix(_)) || !p.is_absolute() {
            continue;
        }
        match fs::symlink_metadata(&p) {
            Ok(_) => reject_link(&p)
                .map_err(|e| format!("Cannot validate ancestor {}: {e}", p.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot inspect path ancestor {}: {e}", p.display())),
        }
    }
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Cannot inspect {}: {e}", path.display()))?;
    if meta.is_file() {
        Ok(Some(meta))
    } else {
        Err(format!("Unsupported file type: {}", path.display()))
    }
}
fn scan_nested_git(root: &Path, cancel: &AtomicBool, deadline: Instant) -> Result<(), String> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        check(cancel, deadline)?;
        for entry in
            fs::read_dir(&dir).map_err(|e| format!("Cannot scan repository directories: {e}"))?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(".git"))
            {
                if dir != root {
                    return Err(format!(
                        "Nested Git repository is unsupported: {}",
                        dir.display()
                    ));
                }
                continue;
            }
            let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if meta.is_dir() {
                reject_link(&entry.path())?;
                pending.push(entry.path());
            }
        }
    }
    Ok(())
}
fn mode(meta: &fs::Metadata) -> Result<String, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bits = meta.permissions().mode() & 0o7777;
        match bits {
            0o644 => Ok("100644".into()),
            0o755 => Ok("100755".into()),
            _ => Err(format!("Unsupported file permissions: {bits:o}")),
        }
    }
    #[cfg(not(unix))]
    {
        if meta.permissions().readonly() {
            Err("Read-only file permission is unsupported in exact snapshot".into())
        } else {
            Ok("100644".into())
        }
    }
}
fn same_stamp(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    if a.len() != b.len()
        || a.modified().ok() != b.modified().ok()
        || a.created().ok() != b.created().ok()
        || a.permissions().readonly() != b.permissions().readonly()
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if a.dev() != b.dev() || a.ino() != b.ino() || a.mode() != b.mode() {
            return false;
        }
    }
    true
}
/// Bytes read from a file at a time. A file of any size is streamed through this much memory.
const CHUNK: usize = 256 * 1024;

/// How a file's bytes read as text, told while they stream past: the same answer looking at the
/// whole file gives, without holding the file.
struct Encoding {
    head: Vec<u8>,
    seen: u64,
    /// UTF-8 from the first byte with no NUL in it.
    utf8: Utf8Run,
    /// UTF-8 after a three-byte BOM.
    utf8_after_bom: Utf8Run,
    utf16_le: Utf16Run,
    utf16_be: Utf16Run,
}
struct Utf8Run {
    carry: Vec<u8>,
    ok: bool,
}
impl Utf8Run {
    fn new() -> Self {
        Self {
            carry: Vec::new(),
            ok: true,
        }
    }
    fn feed(&mut self, data: &[u8]) {
        if !self.ok || data.is_empty() {
            return;
        }
        // A character cut by the end of a chunk is completed by the next one.
        let joined;
        let bytes = if self.carry.is_empty() {
            data
        } else {
            let mut carried = std::mem::take(&mut self.carry);
            carried.extend_from_slice(data);
            joined = carried;
            &joined[..]
        };
        match std::str::from_utf8(bytes) {
            Ok(_) => {}
            Err(e) if e.error_len().is_none() => self.carry = bytes[e.valid_up_to()..].to_vec(),
            Err(_) => self.ok = false,
        }
    }
    fn valid(&self) -> bool {
        self.ok && self.carry.is_empty()
    }
}
struct Utf16Run {
    little: bool,
    odd: Option<u8>,
    high: bool,
    ok: bool,
}
impl Utf16Run {
    fn new(little: bool) -> Self {
        Self {
            little,
            odd: None,
            high: false,
            ok: true,
        }
    }
    fn feed(&mut self, data: &[u8]) {
        for &byte in data {
            if !self.ok {
                return;
            }
            let Some(first) = self.odd.take() else {
                self.odd = Some(byte);
                continue;
            };
            let unit = if self.little {
                u16::from_le_bytes([first, byte])
            } else {
                u16::from_be_bytes([first, byte])
            };
            match unit {
                0xD800..=0xDBFF => {
                    self.ok = !self.high;
                    self.high = true;
                }
                0xDC00..=0xDFFF => {
                    self.ok = self.high;
                    self.high = false;
                }
                _ => self.ok = !self.high,
            }
        }
    }
    fn valid(&self) -> bool {
        self.ok && self.odd.is_none() && !self.high
    }
}
const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];
const UTF16_LE_BOM: [u8; 2] = [0xff, 0xfe];
const UTF16_BE_BOM: [u8; 2] = [0xfe, 0xff];
impl Encoding {
    fn new() -> Self {
        Self {
            head: Vec::with_capacity(3),
            seen: 0,
            utf8: Utf8Run::new(),
            utf8_after_bom: Utf8Run::new(),
            utf16_le: Utf16Run::new(true),
            utf16_be: Utf16Run::new(false),
        }
    }
    fn feed(&mut self, data: &[u8]) {
        let start = self.seen;
        self.seen = self.seen.saturating_add(data.len() as u64);
        if self.head.len() < 3 {
            let need = (3 - self.head.len()).min(data.len());
            self.head.extend_from_slice(&data[..need]);
        }
        // Once the first bytes are known, a reading their BOM rules out is not followed.
        if self.head.len() >= 2 {
            self.utf16_le.ok &= self.head.starts_with(&UTF16_LE_BOM);
            self.utf16_be.ok &= self.head.starts_with(&UTF16_BE_BOM);
        }
        if self.head.len() >= 3 {
            self.utf8_after_bom.ok &= self.head.starts_with(&UTF8_BOM);
        }
        let after = |offset: u64| &data[(offset.saturating_sub(start) as usize).min(data.len())..];
        if self.utf8.ok && data.contains(&0) {
            self.utf8.ok = false;
        }
        self.utf8.feed(data);
        self.utf8_after_bom.feed(after(3));
        self.utf16_le.feed(after(2));
        self.utf16_be.feed(after(2));
    }
    fn finish(self) -> String {
        if self.head.starts_with(&UTF8_BOM) && self.utf8_after_bom.valid() {
            "utf8_bom"
        } else if self.head.starts_with(&UTF16_LE_BOM) && self.utf16_le.valid() {
            "utf16_le"
        } else if self.head.starts_with(&UTF16_BE_BOM) && self.utf16_be.valid() {
            "utf16_be"
        } else if self.utf8.valid() {
            "utf8"
        } else {
            "binary"
        }
        .into()
    }
}
struct Streamed {
    sha256: String,
    bytes: u64,
}
/// Reads `reader` to its end a chunk at a time, hashing the bytes, telling their encoding when
/// asked and handing each chunk to `sink`. Stop and the deadline are checked between chunks.
fn stream(
    reader: &mut impl Read,
    cancel: &AtomicBool,
    deadline: Instant,
    what: &str,
    mut encoding: Option<&mut Encoding>,
    mut sink: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<Streamed, String> {
    let mut digest = Sha256::new();
    let mut bytes = 0u64;
    let mut chunk = vec![0u8; CHUNK];
    loop {
        check(cancel, deadline)?;
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Cannot read {what}: {e}")),
        };
        let data = &chunk[..n];
        digest.update(data);
        if let Some(encoding) = encoding.as_deref_mut() {
            encoding.feed(data);
        }
        sink(data)?;
        bytes = bytes
            .checked_add(n as u64)
            .ok_or_else(|| format!("Size overflow reading {what}"))?;
    }
    Ok(Streamed {
        sha256: format!("{:x}", digest.finalize()),
        bytes,
    })
}
fn hash_file(path: &Path, cancel: &AtomicBool, deadline: Instant) -> Result<Streamed, String> {
    let mut file =
        fs::File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    stream(
        &mut file,
        cancel,
        deadline,
        &path.display().to_string(),
        None,
        |_| Ok(()),
    )
}
fn blob_path(blob_dir: &Path, hash: &str) -> PathBuf {
    blob_dir.join(format!("{hash}.bin"))
}
/// Whether the saved blob holds exactly these bytes. Its name says what it holds, so other bytes
/// are a write a crash cut short.
fn blob_holds(
    path: &Path,
    hash: &str,
    bytes: u64,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() != bytes {
        return Ok(false);
    }
    let held = hash_file(path, cancel, deadline)?;
    Ok(held.sha256 == hash && held.bytes == bytes)
}
fn create_new(path: &Path) -> Result<fs::File, String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}
/// Streams `source` into a new file at `target`, which must not exist. A copy whose bytes do not
/// hash to `hash` is removed and refused with `changed`.
#[allow(clippy::too_many_arguments)]
fn copy_exact(
    source: &mut impl Read,
    target: &Path,
    hash: &str,
    bytes: u64,
    what: &str,
    changed: &str,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<(), String> {
    let copied = (|| {
        let mut out = create_new(target)?;
        let copied = stream(source, cancel, deadline, what, None, |data| {
            out.write_all(data)
                .map_err(|e| format!("Could not write {}: {e}", target.display()))
        })?;
        if copied.sha256 != hash || copied.bytes != bytes {
            return Err(changed.to_owned());
        }
        out.sync_all()
            .map_err(|e| format!("Could not flush {}: {e}", target.display()))
    })();
    if copied.is_err() {
        let _ = fs::remove_file(target);
    }
    copied
}
/// Saves the source file in the blob store under its hash, unless the store holds those bytes.
fn save_blob(
    blob_dir: &Path,
    source: &Path,
    rel: &str,
    read: &Streamed,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<(), String> {
    let target = blob_path(blob_dir, &read.sha256);
    if blob_holds(&target, &read.sha256, read.bytes, cancel, deadline)? {
        return Ok(());
    }
    let temp = target.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    let mut file = fs::File::open(source).map_err(|e| format!("Cannot open {rel}: {e}"))?;
    copy_exact(
        &mut file,
        &temp,
        &read.sha256,
        read.bytes,
        rel,
        &format!("Source changed while reading {rel}"),
        cancel,
        deadline,
    )?;
    drop(file);
    fs::rename(&temp, &target).map_err(|e| {
        let _ = fs::remove_file(&temp);
        e.to_string()
    })
}
impl Snapshot {
    /// The bytes of every path `evidence` names under `root`, the folder it was enumerated in.
    pub fn capture(
        root: &Path,
        evidence: &Evidence,
        blob_dir: &Path,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<Self, String> {
        let mut files = Vec::new();
        let mut total = 0u64;
        for rel in &evidence.paths {
            check(cancel, deadline)?;
            validate_path(rel)?;
            let path = root.join(rel);
            let Some(before) = supported_file(&path)? else {
                files.push(FileRecord {
                    path: rel.clone(),
                    sha256: None,
                    bytes: 0,
                    mode: String::new(),
                    encoding: String::new(),
                });
                continue;
            };
            total = total
                .checked_add(before.len())
                .ok_or("Snapshot size overflow")?;
            let mut f = fs::File::open(&path).map_err(|e| format!("Cannot open {rel}: {e}"))?;
            let handle_before = f
                .metadata()
                .map_err(|e| format!("Cannot inspect open {rel}: {e}"))?;
            if !same_stamp(&before, &handle_before) {
                return Err(format!("Source changed while opening {rel}"));
            }
            let mut encoding = Encoding::new();
            let read = stream(&mut f, cancel, deadline, rel, Some(&mut encoding), |_| {
                Ok(())
            })?;
            if read.bytes != before.len() {
                return Err(format!("Source changed while reading {rel}"));
            }
            let handle_after = f.metadata().map_err(|e| e.to_string())?;
            drop(f);
            let after = fs::metadata(&path).map_err(|e| e.to_string())?;
            if !same_stamp(&before, &handle_after)
                || !same_stamp(&before, &after)
                || mode(&before)? != mode(&after)?
            {
                return Err(format!("Source changed while reading {rel}"));
            }
            save_blob(blob_dir, &path, rel, &read, cancel, deadline)?;
            files.push(FileRecord {
                path: rel.clone(),
                sha256: Some(read.sha256),
                bytes: read.bytes,
                mode: mode(&before)?,
                encoding: encoding.finish(),
            });
        }
        Ok(Self {
            root: root.to_path_buf(),
            files,
            total_bytes: total,
        })
    }
    pub fn verify_source(
        &self,
        blob_dir: &Path,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<(), String> {
        self.verify_at(&self.root, blob_dir, cancel, deadline)
    }
    pub fn verify_at(
        &self,
        root: &Path,
        blob_dir: &Path,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<(), String> {
        for f in &self.files {
            check(cancel, deadline)?;
            let path = root.join(&f.path);
            let meta = supported_file(&path)?;
            match (&f.sha256, meta) {
                (None, None) => {}
                (Some(hash), Some(meta)) => {
                    if meta.len() != f.bytes || mode(&meta)? != f.mode {
                        return Err(format!("File changed during snapshot: {}", f.path));
                    }
                    let live = hash_file(&path, cancel, deadline)?;
                    if live.sha256 != *hash || live.bytes != f.bytes {
                        return Err(format!("File changed during snapshot: {}", f.path));
                    }
                    if !blob_holds(&blob_path(blob_dir, hash), hash, f.bytes, cancel, deadline)? {
                        return Err(format!("Snapshot blob differs from file: {}", f.path));
                    }
                }
                _ => return Err(format!("File changed during snapshot: {}", f.path)),
            }
        }
        Ok(())
    }
    pub fn materialize(
        &self,
        blob_dir: &Path,
        tree: &Path,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<(), String> {
        for f in &self.files {
            check(cancel, deadline)?;
            let Some(hash) = &f.sha256 else { continue };
            let target = tree.join(&f.path);
            let parent = target.parent().ok_or("Missing file parent")?;
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let source = blob_path(blob_dir, hash);
            let meta = fs::symlink_metadata(&source).map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.file_type().is_symlink() || meta.len() != f.bytes {
                return Err("Snapshot blob corrupt".into());
            }
            let mut blob = fs::File::open(&source).map_err(|e| e.to_string())?;
            copy_exact(
                &mut blob,
                &target,
                hash,
                f.bytes,
                &f.path,
                "Snapshot blob corrupt",
                cancel,
                deadline,
            )?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(
                    &target,
                    fs::Permissions::from_mode(if f.mode == "100755" { 0o755 } else { 0o644 }),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod streaming_tests {
    use super::*;

    /// The whole-file reading the streamed one must agree with.
    fn whole(bytes: &[u8]) -> &'static str {
        let utf16 = |rest: &[u8], little: bool| {
            rest.len() % 2 == 0
                && String::from_utf16(
                    &rest
                        .chunks_exact(2)
                        .map(|c| {
                            if little {
                                u16::from_le_bytes([c[0], c[1]])
                            } else {
                                u16::from_be_bytes([c[0], c[1]])
                            }
                        })
                        .collect::<Vec<_>>(),
                )
                .is_ok()
        };
        if bytes.starts_with(&UTF8_BOM) && std::str::from_utf8(&bytes[3..]).is_ok() {
            "utf8_bom"
        } else if bytes.starts_with(&UTF16_LE_BOM) && utf16(&bytes[2..], true) {
            "utf16_le"
        } else if bytes.starts_with(&UTF16_BE_BOM) && utf16(&bytes[2..], false) {
            "utf16_be"
        } else if std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0) {
            "utf8"
        } else {
            "binary"
        }
    }
    fn streamed(bytes: &[u8], chunk: usize) -> String {
        let mut encoding = Encoding::new();
        for piece in bytes.chunks(chunk.max(1)) {
            encoding.feed(piece);
        }
        encoding.finish()
    }

    #[test]
    fn streamed_encoding_matches_the_whole_file_at_every_chunk_size() {
        let le = |s: &str| {
            let mut v = UTF16_LE_BOM.to_vec();
            v.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
            v
        };
        let be = |s: &str| {
            let mut v = UTF16_BE_BOM.to_vec();
            v.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
            v
        };
        let mut bom = UTF8_BOM.to_vec();
        bom.extend("çğı 😀 text".as_bytes());
        let cases: Vec<Vec<u8>> = vec![
            Vec::new(),
            b"plain".to_vec(),
            "çok güzel 😀 ünicode".as_bytes().to_vec(),
            b"nul\0inside".to_vec(),
            vec![0xff, 0x00, 0xc3],
            vec![0xe2, 0x82],
            UTF8_BOM.to_vec(),
            bom.clone(),
            [&bom[..], &[0x00]].concat(),
            [&bom[..], &[0xff]].concat(),
            le("a 😀 b"),
            be("a 😀 b"),
            [&le("x")[..], &[0x00]].concat(),
            [&UTF16_LE_BOM[..], &[0x3d, 0xd8, 0x41, 0x00]].concat(),
            [&UTF16_BE_BOM[..], &[0xdc, 0x00]].concat(),
            vec![0xff, 0xfe],
            vec![0xfe],
            b"PK\x03\x04\x14\x00binary jar".to_vec(),
        ];
        for case in &cases {
            for chunk in [1, 2, 3, 4, 5, 7, 64] {
                assert_eq!(
                    streamed(case, chunk),
                    whole(case),
                    "{case:?} in chunks of {chunk}"
                );
            }
        }
    }

    #[test]
    fn a_file_larger_than_the_old_limits_is_saved_and_written_back_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("rt.jar");
        // Over 32 MiB, and not a whole number of chunks.
        let size = 33 * 1024 * 1024 + 123;
        let bytes: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
        fs::write(&source, &bytes).unwrap();
        let blobs = dir.path().join("blobs");
        fs::create_dir(&blobs).unwrap();
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + std::time::Duration::from_secs(120);
        let read = hash_file(&source, &cancel, deadline).unwrap();
        assert_eq!(read.bytes, size as u64);
        save_blob(&blobs, &source, "rt.jar", &read, &cancel, deadline).unwrap();
        // A second save finds the blob and keeps it.
        save_blob(&blobs, &source, "rt.jar", &read, &cancel, deadline).unwrap();
        let blob = blob_path(&blobs, &read.sha256);
        assert!(blob_holds(&blob, &read.sha256, read.bytes, &cancel, deadline).unwrap());
        assert_eq!(fs::read_dir(&blobs).unwrap().count(), 1);
        let snapshot = Snapshot {
            root: dir.path().to_path_buf(),
            files: vec![FileRecord {
                path: "rt.jar".into(),
                sha256: Some(read.sha256.clone()),
                bytes: read.bytes,
                mode: "100644".into(),
                encoding: "binary".into(),
            }],
            total_bytes: read.bytes,
        };
        snapshot
            .verify_source(&blobs, &cancel, deadline)
            .expect("the source matches its blob");
        let tree = dir.path().join("tree");
        snapshot
            .materialize(&blobs, &tree, &cancel, deadline)
            .unwrap();
        assert!(fs::read(tree.join("rt.jar")).unwrap() == bytes);
    }

    #[test]
    fn a_blob_whose_bytes_differ_from_its_name_is_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("a.txt");
        fs::write(&source, b"hello").unwrap();
        let blobs = dir.path().join("blobs");
        fs::create_dir(&blobs).unwrap();
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        let read = hash_file(&source, &cancel, deadline).unwrap();
        let blob = blob_path(&blobs, &read.sha256);
        fs::write(&blob, b"hellx").unwrap();
        save_blob(&blobs, &source, "a.txt", &read, &cancel, deadline).unwrap();
        assert_eq!(fs::read(&blob).unwrap(), b"hello");
        assert_eq!(fs::read_dir(&blobs).unwrap().count(), 1);
    }

    #[test]
    fn a_corrupt_blob_is_not_written_into_the_tree() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = dir.path().join("blobs");
        fs::create_dir(&blobs).unwrap();
        let hash = format!("{:x}", Sha256::digest(b"hello"));
        fs::write(blob_path(&blobs, &hash), b"hellx").unwrap();
        let snapshot = Snapshot {
            root: dir.path().to_path_buf(),
            files: vec![FileRecord {
                path: "a.txt".into(),
                sha256: Some(hash),
                bytes: 5,
                mode: "100644".into(),
                encoding: "utf8".into(),
            }],
            total_bytes: 5,
        };
        let tree = dir.path().join("tree");
        let cancel = AtomicBool::new(false);
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        let error = snapshot
            .materialize(&blobs, &tree, &cancel, deadline)
            .unwrap_err();
        assert_eq!(error, "Snapshot blob corrupt");
        assert!(!tree.join("a.txt").exists());
    }
}
