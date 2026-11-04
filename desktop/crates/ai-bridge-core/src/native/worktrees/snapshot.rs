use super::{
    check, read_limited, reject_link, sha, write_new, Limits, SafeGit, MAX_FILES, MAX_FILE_BYTES,
    MAX_TOTAL_BYTES,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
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
    if paths.len() >= MAX_FILES && !paths.contains(&path) {
        return Err("Worktree snapshot has more than 20,000 paths".into());
    }
    paths.insert(path);
    Ok(())
}
impl Snapshot {
    pub async fn enumerate(
        git: &SafeGit,
        repo: &Repo,
        limits: Limits,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<Evidence, String> {
        let root = repo.top.clone();
        tokio::task::spawn_blocking(move || scan_nested_git(&root, &cancel, deadline))
            .await
            .map_err(|e| format!("Nested repository scan worker did not join: {e}"))??;
        let cwd = repo.top.to_str().ok_or("Repository path is not UTF-8")?;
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
        let status = git_raw(
            git,
            cwd,
            &config,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=all",
            ],
            limits,
        )
        .await?;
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
        let index = if repo.index.exists() {
            read_limited(&repo.index, 32 * 1024 * 1024)?
        } else {
            Vec::new()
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
            index_sha256: sha(&index),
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
    let mut visited = 0usize;
    while let Some(dir) = pending.pop() {
        check(cancel, deadline)?;
        visited += 1;
        if visited > MAX_FILES {
            return Err("Repository has too many directories for nested Git validation".into());
        }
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
fn encoding(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) && std::str::from_utf8(&bytes[3..]).is_ok() {
        "utf8_bom".into()
    } else if bytes.starts_with(&[0xff, 0xfe]) && utf16_valid(&bytes[2..], true) {
        "utf16_le".into()
    } else if bytes.starts_with(&[0xfe, 0xff]) && utf16_valid(&bytes[2..], false) {
        "utf16_be".into()
    } else if std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0) {
        "utf8".into()
    } else {
        "binary".into()
    }
}
fn utf16_valid(bytes: &[u8], little: bool) -> bool {
    if bytes.len() % 2 != 0 {
        return false;
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|chunk| {
            if little {
                u16::from_le_bytes([chunk[0], chunk[1]])
            } else {
                u16::from_be_bytes([chunk[0], chunk[1]])
            }
        })
        .collect();
    String::from_utf16(&units).is_ok()
}
fn save_blob(blob_dir: &Path, hash: &str, bytes: &[u8]) -> Result<(), String> {
    let target = blob_dir.join(format!("{hash}.bin"));
    // The name says what it holds, so other bytes are a write a crash cut short: written again whole.
    if target.exists()
        && read_limited(&target, MAX_FILE_BYTES as usize)
            .is_ok_and(|prior| sha(&prior) == hash && prior == bytes)
    {
        return Ok(());
    }
    super::write_atomic(&target, bytes)
}
impl Snapshot {
    pub fn capture(
        repo: &Repo,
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
            let path = repo.top.join(rel);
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
            if before.len() > MAX_FILE_BYTES {
                return Err(format!("Snapshot file exceeds 32 MiB: {rel}"));
            }
            total = total
                .checked_add(before.len())
                .ok_or("Snapshot size overflow")?;
            if total > MAX_TOTAL_BYTES {
                return Err("Snapshot exceeds 256 MiB".into());
            }
            let mut f = fs::File::open(&path).map_err(|e| format!("Cannot open {rel}: {e}"))?;
            let handle_before = f
                .metadata()
                .map_err(|e| format!("Cannot inspect open {rel}: {e}"))?;
            if !same_stamp(&before, &handle_before) {
                return Err(format!("Source changed while opening {rel}"));
            }
            let mut bytes = Vec::with_capacity(before.len() as usize);
            f.by_ref()
                .take(MAX_FILE_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| format!("Cannot read {rel}: {e}"))?;
            if bytes.len() as u64 != before.len() || bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(format!("Source changed while reading {rel}"));
            }
            let handle_after = f.metadata().map_err(|e| e.to_string())?;
            let after = fs::metadata(&path).map_err(|e| e.to_string())?;
            if !same_stamp(&before, &handle_after)
                || !same_stamp(&before, &after)
                || mode(&before)? != mode(&after)?
            {
                return Err(format!("Source changed while reading {rel}"));
            }
            let hash = sha(&bytes);
            save_blob(blob_dir, &hash, &bytes)?;
            files.push(FileRecord {
                path: rel.clone(),
                sha256: Some(hash),
                bytes: bytes.len() as u64,
                mode: mode(&before)?,
                encoding: encoding(&bytes),
            });
        }
        if files.len() > MAX_FILES {
            return Err("Too many snapshot files".into());
        }
        Ok(Self {
            root: repo.top.clone(),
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
                    let bytes = read_limited(&path, MAX_FILE_BYTES as usize)?;
                    if sha(&bytes) != *hash {
                        return Err(format!("File changed during snapshot: {}", f.path));
                    }
                    let saved = read_limited(
                        &blob_dir.join(format!("{hash}.bin")),
                        MAX_FILE_BYTES as usize,
                    )?;
                    if saved != bytes {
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
            let bytes = read_limited(
                &blob_dir.join(format!("{hash}.bin")),
                MAX_FILE_BYTES as usize,
            )?;
            if sha(&bytes) != *hash {
                return Err("Snapshot blob corrupt".into());
            }
            write_new(&target, &bytes)?;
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
