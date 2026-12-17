//! App-owned native child worktrees and retained, byte-exact review evidence.
//! No operation here applies a child's changes to the source checkout.

mod retention;
mod snapshot;
#[cfg(test)]
mod tests;
use crate::{
    paths::Paths,
    vcs::safe_git::{Limits, SafeGit},
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use snapshot::{FileRecord, Repo, Snapshot};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

// A child's worktree is a copy of the whole project, however large: there is no cap on the
// number of paths, the size of one file or the bytes in all. Files are streamed, never held in
// memory whole, and the task's own deadline and Stop are what end a copy that takes too long.
/// Git's listing of a large project (every path, its status) may be long and slow; its output is
/// kept whole, and only a command that hangs for this long is stopped.
const GIT_LIMIT: Limits = Limits {
    timeout: Duration::from_secs(10 * 60),
    max_buffer: usize::MAX,
};

#[derive(Clone)]
pub struct Worktrees {
    root: PathBuf,
    git: SafeGit,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeIntent {
    pub schema_version: u8,
    pub worktree_id: String,
    pub source_cwd: String,
    pub intended_path: String,
}
#[derive(Clone, Debug)]
pub struct PreflightScope {
    pub effect_roots: Vec<PathBuf>,
    pub common_dir: PathBuf,
    pub common_identity: String,
}
impl WorktreeIntent {
    pub fn metadata_json(&self) -> Value {
        json!(self)
    }
    pub fn workspace_json(&self) -> Value {
        json!({"kind":"worktree","schemaVersion":1,"worktreeId":self.worktree_id,"state":"preparing","sourceCwd":self.source_cwd,"path":self.intended_path})
    }
    pub fn tree(&self) -> PathBuf {
        PathBuf::from(&self.intended_path)
    }
}

pub struct PreparedWorktree {
    /// Where the child works: the worktree, or the source's folder inside it (see `scope`).
    pub tree: PathBuf,
    /// The source folder relative to its checkout's top, `/` between names; empty for the top.
    pub scope: String,
    pub source_head: String,
    pub baseline_sha256: String,
    pub workspace: Value,
    pub receipt: Value,
    pub effect_roots: Vec<PathBuf>,
}
pub struct CapturedChanges {
    pub changes: Value,
    pub receipt: Value,
}

/// One saved child change for the explicit apply preview.
pub struct SavedChange {
    pub path: String,
    pub change: String,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
    pub error: Option<String>,
}

/// Apply is limited to the same text size native edits can hold, and to a bounded result set.
const MAX_APPLY_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_APPLY_TOTAL_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Owner {
    schema_version: u8,
    task_id: String,
    worktree_id: String,
    source_cwd: String,
    intended_path: String,
    source_roots: Vec<String>,
    root_session_id: String,
    root_run_id: String,
    child_session_id: String,
    child_run_id: String,
    launch_tool_call_id: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Baseline {
    schema_version: u8,
    owner: Owner,
    source_head: String,
    source_git_dir: String,
    child_git_dir: String,
    source_identity: String,
    source_git_identity: String,
    common_identity: String,
    child_git_identity: String,
    tree_identity: String,
    git_pointer_sha256: String,
    common_dir: String,
    /// The source folder relative to its checkout's top, `/` between names, when the chat's folder
    /// is inside a larger repository: the child's tree is a worktree of the whole repository, it
    /// works in this folder of it, and `files` are relative to that folder. Absent for the top.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    scope: String,
    index_sha256: String,
    captured_at: String,
    files: Vec<FileRecord>,
    file_count: usize,
    total_bytes: u64,
    inherited_dirty_path_count: usize,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeFile {
    file_id: String,
    path: String,
    change: String,
    before: Option<FileRecord>,
    after: Option<FileRecord>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultManifest {
    schema_version: u8,
    worktree_id: String,
    baseline_sha256: String,
    captured_at: String,
    files: Vec<ChangeFile>,
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// The text of a saved side in its recorded encoding (a UTF-8 BOM dropped); none for binary.
fn saved_text(bytes: &[u8], encoding: &str) -> Option<String> {
    let units = |little: bool| {
        bytes.chunks_exact(2).map(move |pair| {
            if little {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
    };
    match encoding {
        "utf8" => String::from_utf8(bytes.to_vec()).ok(),
        "utf8_bom" => String::from_utf8(
            bytes
                .strip_prefix(b"\xEF\xBB\xBF")
                .unwrap_or(bytes)
                .to_vec(),
        )
        .ok(),
        "utf16_le" | "utf16_be" if bytes.len() % 2 == 0 => {
            char::decode_utf16(units(encoding == "utf16_le"))
                .collect::<Result<String, _>>()
                .ok()
        }
        _ => None,
    }
}
fn validate_hash(hash: &str) -> Result<(), String> {
    if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("Invalid saved blob hash".into())
    }
}
fn valid_encoding(value: &str) -> bool {
    matches!(
        value,
        "utf8" | "utf8_bom" | "utf16_le" | "utf16_be" | "binary"
    )
}
fn read_limited(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > max as u64 {
        return Err(format!("Unsupported or oversized file: {}", path.display()));
    }
    let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    std::io::Read::by_ref(&mut f)
        .take((max as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > max {
        return Err(format!("Oversized file: {}", path.display()));
    }
    Ok(buf)
}
/// A manifest of the package (owner, baseline, result, receipt). The baseline and the result list
/// every path of the project, so they grow with it and are read whole.
fn read_manifest(path: &Path) -> Result<Vec<u8>, String> {
    read_limited(path, usize::MAX)
}
fn json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|e| e.to_string())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| format!("Could not flush {}: {e}", path.display()))
}
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    write_new(&temp, bytes)?;
    fs::rename(&temp, path).map_err(|e| e.to_string())
}
fn check(cancel: &AtomicBool, deadline: Instant) -> Result<(), String> {
    if cancel.load(Ordering::SeqCst) {
        Err("Native worktree operation cancelled".into())
    } else if Instant::now() >= deadline {
        Err("Native worktree operation deadline exceeded".into())
    } else {
        Ok(())
    }
}
fn reject_link(path: &Path) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if m.file_type().is_symlink() {
        return Err(format!(
            "Symbolic link in worktree path: {}",
            path.display()
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(format!(
                "Reparse point in worktree path: {}",
                path.display()
            ));
        }
    }
    Ok(())
}
fn validate_ancestors(path: &Path) -> Result<(), String> {
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    for p in ancestors {
        if p.exists() {
            reject_link(p)?;
        }
    }
    Ok(())
}
/// The canonical `source` relative to the canonical top of its checkout, `/` between names: empty
/// when the chat's folder is the top, else the folder of a larger repository the chat was opened
/// on, which the child works in.
fn scope_in(top: &Path, source: &Path) -> Result<String, String> {
    let inside = source
        .strip_prefix(top)
        .map_err(|_| "The project folder is not inside its Git checkout")?;
    let names = inside
        .components()
        .map(|part| match part {
            std::path::Component::Normal(name) => name
                .to_str()
                .map(str::to_owned)
                .ok_or("The project folder's path inside its repository is not UTF-8"),
            _ => Err("The project folder's path inside its repository is invalid"),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let scope = names.join("/");
    if !scope.is_empty() {
        snapshot::validate_path(&scope)?;
    }
    Ok(scope)
}
/// `tree` with `scope`'s names under it; `tree` itself for an empty scope (never with a trailing
/// separator, which would make it another path to compare).
fn under(tree: &Path, scope: &str) -> PathBuf {
    scope
        .split('/')
        .filter(|name| !name.is_empty())
        .fold(tree.to_path_buf(), |path, name| path.join(name))
}
/// Where a child works in `tree`: the tree, or the scope's folder in it, which must be a real one.
fn execution_in(tree: &Path, scope: &str) -> Result<PathBuf, String> {
    let root = under(tree, scope);
    if !scope.is_empty() {
        validate_ancestors(&root)?;
        if !root.is_dir() {
            return Err(format!(
                "The task's folder {scope} is missing from its worktree"
            ));
        }
    }
    Ok(root)
}
fn canonical_intended(path: &Path) -> Result<PathBuf, String> {
    let mut missing = Vec::new();
    let mut cursor = path;
    loop {
        match fs::symlink_metadata(cursor) {
            Ok(_) => {
                reject_link(cursor)?;
                let mut resolved = fs::canonicalize(cursor).map_err(|e| e.to_string())?;
                for name in missing.into_iter().rev() {
                    resolved.push(name);
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.push(
                    cursor
                        .file_name()
                        .ok_or("Missing storage ancestor name")?
                        .to_os_string(),
                );
                cursor = cursor.parent().ok_or("Missing storage ancestor")?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}
static PREPARATION_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();
async fn common_dir_lease(
    common: &Path,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
    let lock = {
        let registry = PREPARATION_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut registry = registry.lock().unwrap_or_else(|e| e.into_inner());
        registry
            .entry(common.to_path_buf())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    };
    loop {
        check(cancel, deadline)?;
        tokio::select! {
            guard=lock.clone().lock_owned()=>return Ok(guard),
            _=tokio::time::sleep(Duration::from_millis(50))=>{},
        }
    }
}
fn private_dir(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}
fn create_private_dir(path: &Path, recursive: bool) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path).map_err(|e| e.to_string())?;
    private_dir(path)
}
#[cfg(unix)]
fn tree_identity(path: &Path) -> Result<String, String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("Worktree root is not an ordinary directory".into());
    }
    Ok(format!("{}:{}", meta.dev(), meta.ino()))
}
#[cfg(windows)]
fn tree_identity(path: &Path) -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, OPEN_EXISTING,
        },
    };
    reject_link(path)?;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: wide is NUL terminated, the handle is checked and closed after the query.
    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        let ok = GetFileInformationByHandle(handle, &mut info);
        let error = std::io::Error::last_os_error();
        CloseHandle(handle);
        if ok == 0 {
            return Err(error.to_string());
        }
        Ok(format!(
            "{}:{}",
            info.dwVolumeSerialNumber,
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)
        ))
    }
}
impl Worktrees {
    pub fn new(paths: &Paths) -> Self {
        Self {
            root: paths.data_dir().join("native-worktrees"),
            git: SafeGit::new(),
        }
    }
    pub fn intent_from_metadata(
        &self,
        metadata: &Value,
        task_id: &str,
    ) -> Result<WorktreeIntent, String> {
        let intent: WorktreeIntent =
            serde_json::from_value(metadata.clone()).map_err(|_| "Invalid worktree metadata")?;
        if intent.schema_version != 1 || intent.worktree_id != task_id {
            return Err("Worktree task identity mismatch".into());
        }
        self.owner(&intent)?;
        Ok(intent)
    }
    pub fn verify_owner_bindings(
        &self,
        intent: &WorktreeIntent,
        root_session: &str,
        root_run: &str,
        child_session: &str,
        child_run: &str,
        call: &str,
    ) -> Result<(), String> {
        let owner = self.owner(intent)?;
        if owner.root_session_id != root_session
            || owner.root_run_id != root_run
            || owner.child_session_id != child_session
            || owner.child_run_id != child_run
            || owner.launch_tool_call_id != call
        {
            return Err("Worktree owner identifiers do not match the accepted task".into());
        }
        Ok(())
    }
    fn package(&self, intent: &WorktreeIntent) -> Result<PathBuf, String> {
        uuid::Uuid::parse_str(&intent.worktree_id).map_err(|_| "Invalid worktree ID")?;
        let package = self.root.join(&intent.worktree_id);
        let expected = package.join("tree");
        if intent.intended_path != expected.to_str().ok_or("Worktree path is not UTF-8")? {
            return Err("Worktree path does not match its ID".into());
        }
        validate_ancestors(&package)?;
        Ok(package)
    }
    fn owner(&self, intent: &WorktreeIntent) -> Result<Owner, String> {
        let bytes = read_manifest(&self.package(intent)?.join("owner.json"))?;
        let owner: Owner = serde_json::from_slice(&bytes).map_err(|_| "Invalid worktree owner")?;
        if owner.schema_version != 1
            || owner.worktree_id != intent.worktree_id
            || owner.source_cwd != intent.source_cwd
            || owner.intended_path != intent.intended_path
            || owner.task_id != intent.worktree_id
        {
            return Err("Worktree ownership mismatch".into());
        }
        Ok(owner)
    }
    // All identifiers are bound together in the immutable owner before Git mutation.
    #[allow(clippy::too_many_arguments)]
    pub fn create_intent(
        &self,
        task_id: &str,
        source_cwd: &str,
        source_roots: &[PathBuf],
        root_session_id: &str,
        root_run_id: &str,
        child_session_id: &str,
        child_run_id: &str,
        launch_tool_call_id: &str,
    ) -> Result<WorktreeIntent, String> {
        uuid::Uuid::parse_str(task_id).map_err(|_| "Task ID is not a UUID")?;
        self.root.to_str().ok_or("App data path is not UTF-8")?;
        let root_names: Vec<String> = source_roots
            .iter()
            .map(|p| {
                p.to_str()
                    .map(str::to_owned)
                    .ok_or("Source root path is not UTF-8")
            })
            .collect::<Result<_, _>>()?;
        validate_ancestors(&self.root)?;
        if let Ok(source) = fs::canonicalize(source_cwd) {
            let data = canonical_intended(&self.root)?;
            if data.starts_with(&source) || source.starts_with(&data) {
                return Err("App data would overlap the source checkout".into());
            }
        }
        create_private_dir(&self.root, true)
            .map_err(|e| format!("Could not create retained worktree store: {e}"))?;
        validate_ancestors(&self.root)?;
        let package = self.root.join(task_id);
        create_private_dir(&package, false)
            .map_err(|e| format!("Could not reserve retained worktree: {e}"))?;
        let intended_path = package
            .join("tree")
            .to_str()
            .ok_or("Worktree path is not UTF-8")?
            .to_owned();
        let intent = WorktreeIntent {
            schema_version: 1,
            worktree_id: task_id.into(),
            source_cwd: source_cwd.into(),
            intended_path,
        };
        let owner = Owner {
            schema_version: 1,
            task_id: task_id.into(),
            worktree_id: task_id.into(),
            source_cwd: source_cwd.into(),
            intended_path: intent.intended_path.clone(),
            source_roots: root_names,
            root_session_id: root_session_id.into(),
            root_run_id: root_run_id.into(),
            child_session_id: child_session_id.into(),
            child_run_id: child_run_id.into(),
            launch_tool_call_id: launch_tool_call_id.into(),
        };
        write_new(&package.join("owner.json"), &json_bytes(&owner)?)?;
        Ok(intent)
    }
    fn baseline(&self, intent: &WorktreeIntent) -> Result<(Baseline, String), String> {
        let p = self.package(intent)?.join("baseline.json");
        let bytes = read_manifest(&p)?;
        let hash = sha(&bytes);
        let baseline: Baseline =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid baseline manifest")?;
        if baseline.schema_version != 1
            || baseline.owner.worktree_id != intent.worktree_id
            || baseline.owner.source_cwd != intent.source_cwd
            || baseline.owner.intended_path != intent.intended_path
        {
            return Err("Baseline ownership mismatch".into());
        }
        let owner = self.owner(intent)?;
        if json_bytes(&owner)? != json_bytes(&baseline.owner)? {
            return Err("Baseline owner differs from package owner".into());
        }
        if baseline.file_count != baseline.files.iter().filter(|f| f.sha256.is_some()).count() {
            return Err("Baseline counts are invalid".into());
        }
        if !baseline.scope.is_empty() {
            snapshot::validate_path(&baseline.scope)?;
        }
        let mut names = BTreeSet::new();
        let mut total = 0u64;
        for f in &baseline.files {
            snapshot::validate_path(&f.path)?;
            if !names.insert(&f.path) {
                return Err("Duplicate baseline path".into());
            }
            match &f.sha256 {
                Some(hash) => {
                    validate_hash(hash)?;
                    if !matches!(f.mode.as_str(), "100644" | "100755")
                        || !valid_encoding(&f.encoding)
                    {
                        return Err("Invalid baseline file mode or encoding".into());
                    }
                }
                None => {
                    if f.bytes != 0 || !f.mode.is_empty() || !f.encoding.is_empty() {
                        return Err("Invalid absent baseline file".into());
                    }
                }
            }
            total = total.checked_add(f.bytes).ok_or("Baseline size overflow")?;
        }
        if total != baseline.total_bytes {
            return Err("Baseline byte count mismatch".into());
        }
        Ok((baseline, hash))
    }
    pub async fn prepare(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<PreparedWorktree, String> {
        let preflight = self
            .preflight_effect_roots(intent, cancel.clone(), deadline)
            .await;
        match preflight {
            Ok(preflight) => {
                self.prepare_with_preflight(intent, cancel, deadline, &preflight)
                    .await
            }
            Err(error) => {
                self.record_prepare_failure(intent, &cancel, &error);
                Err(error)
            }
        }
    }
    pub async fn preflight_effect_roots(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<PreflightScope, String> {
        check(&cancel, deadline)?;
        let owner = self.owner(intent)?;
        if owner.source_roots.len() != 1 {
            return Err("Delegation requires one source root".into());
        }
        let source = fs::canonicalize(&intent.source_cwd).map_err(|e| e.to_string())?;
        if source != fs::canonicalize(&owner.source_roots[0]).map_err(|e| e.to_string())? {
            return Err("Source root differs from immutable worktree owner".into());
        }
        let repo = Repo::inspect(&self.git, &source, GIT_LIMIT).await?;
        // A chat opened on a folder inside a larger repository delegates that folder: the child
        // gets a worktree of the whole repository and works in the same folder of it.
        scope_in(&repo.top, &source)?;
        let data = fs::canonicalize(&self.root).map_err(|e| e.to_string())?;
        if data.starts_with(&repo.top)
            || repo.top.starts_with(&data)
            || source.starts_with(&data)
            || data.starts_with(&repo.common_dir)
            || repo.common_dir.starts_with(&data)
        {
            return Err(format!(
                "AI Bridge's task worktrees ({}) and the Git repository {} overlap, so a task cannot get a worktree of it",
                data.display(),
                repo.top.display()
            ));
        }
        let common_identity = tree_identity(&repo.common_dir)?;
        check(&cancel, deadline)?;
        Ok(PreflightScope {
            effect_roots: super::tools::paths::canonical_roots(&[source, repo.common_dir.clone()])?,
            common_dir: repo.common_dir,
            common_identity,
        })
    }
    pub async fn prepare_with_preflight(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
        preflight: &PreflightScope,
    ) -> Result<PreparedWorktree, String> {
        let result = self
            .prepare_inner(intent, cancel.clone(), deadline, preflight)
            .await;
        if let Err(error) = &result {
            self.record_prepare_failure(intent, &cancel, error);
        }
        result
    }
    fn record_prepare_failure(&self, intent: &WorktreeIntent, cancel: &AtomicBool, error: &str) {
        if let Ok(package) = self.package(intent) {
            if let Ok(bytes) = json_bytes(
                &json!({"schemaVersion":1,"state":if cancel.load(Ordering::SeqCst){"interrupted"}else{"failed"},"error":error}),
            ) {
                let _ = write_atomic(&package.join("preparation.json"), &bytes);
            }
        }
    }
    async fn prepare_inner(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
        preflight: &PreflightScope,
    ) -> Result<PreparedWorktree, String> {
        check(&cancel, deadline)?;
        let owner = self.owner(intent)?;
        let source = PathBuf::from(&intent.source_cwd);
        if owner.source_roots.len() != 1
            || fs::canonicalize(&source).map_err(|e| e.to_string())?
                != fs::canonicalize(&owner.source_roots[0]).map_err(|e| e.to_string())?
        {
            return Err("Delegation requires one source root, the task's owner's".into());
        }
        let data_root = fs::canonicalize(&self.root).map_err(|e| e.to_string())?;
        let source_root = fs::canonicalize(&source).map_err(|e| e.to_string())?;
        if data_root.starts_with(&source_root) || source_root.starts_with(&data_root) {
            return Err("App data and source checkout overlap".into());
        }
        let repo = Repo::inspect(&self.git, &source, GIT_LIMIT)
            .await
            .map_err(|e| format!("Source Git inspection: {e}"))?;
        if repo.common_dir != preflight.common_dir
            || tree_identity(&repo.common_dir)? != preflight.common_identity
            || preflight.effect_roots
                != super::tools::paths::canonical_roots(&[
                    source_root.clone(),
                    repo.common_dir.clone(),
                ])?
        {
            return Err("Git common directory changed after effect preflight".into());
        }
        let _common_dir_lease = common_dir_lease(&repo.common_dir, &cancel, deadline).await?;
        if tree_identity(&repo.common_dir)? != preflight.common_identity {
            return Err("Git common directory changed while waiting for preparation".into());
        }
        let scope = scope_in(&repo.top, &source_root)?;
        if data_root.starts_with(&repo.top) || repo.top.starts_with(&data_root) {
            return Err("App data and the source's Git checkout overlap".into());
        }
        if data_root.starts_with(&repo.common_dir) || repo.common_dir.starts_with(&data_root) {
            return Err("Retained package overlaps Git metadata".into());
        }
        let evidence = Snapshot::enumerate(
            &self.git,
            &repo,
            &source_root,
            GIT_LIMIT,
            cancel.clone(),
            deadline,
        )
        .await
        .map_err(|e| format!("Source enumeration: {e}"))?;
        let package = self.package(intent)?;
        let blob_dir = package.join("blobs");
        create_private_dir(&blob_dir, false)?;
        let root_for_worker = source_root.clone();
        let evidence_for_worker = evidence.clone();
        let blob_for_worker = blob_dir.clone();
        let cancel_for_worker = cancel.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            Snapshot::capture(
                &root_for_worker,
                &evidence_for_worker,
                &blob_for_worker,
                &cancel_for_worker,
                deadline,
            )
        })
        .await
        .map_err(|e| format!("Snapshot worker did not join: {e}"))?
        .map_err(|e| format!("Source capture: {e}"))?;
        check(&cancel, deadline)?;
        // The final source re-enumeration below runs after materialization and before the
        // prepared receipt. It checks both Git state and exact bytes while the source lease holds.
        let mut baseline = Baseline {
            schema_version: 1,
            owner,
            source_head: repo.head.clone(),
            source_git_dir: repo
                .git_dir
                .to_str()
                .ok_or("Source Git directory is not UTF-8")?
                .to_owned(),
            child_git_dir: String::new(),
            // The chat's own folder, which is the checkout's top unless a scope is set.
            source_identity: tree_identity(&source_root)?,
            source_git_identity: tree_identity(&repo.git_dir)?,
            common_identity: tree_identity(&repo.common_dir)?,
            child_git_identity: String::new(),
            tree_identity: String::new(),
            git_pointer_sha256: String::new(),
            common_dir: repo
                .common_dir
                .to_str()
                .ok_or("Git common directory is not UTF-8")?
                .to_owned(),
            scope: scope.clone(),
            index_sha256: evidence.index_sha256.clone(),
            captured_at: crate::time::iso_now(),
            files: snapshot.files.clone(),
            file_count: snapshot.files.iter().filter(|f| f.sha256.is_some()).count(),
            total_bytes: snapshot.total_bytes,
            inherited_dirty_path_count: evidence.dirty_path_count,
        };
        let source_str = source.to_str().ok_or("Source path is not UTF-8")?;
        let args = [
            "worktree",
            "add",
            "--detach",
            "--no-checkout",
            intent.intended_path.as_str(),
            repo.head.as_str(),
        ];
        check(&cancel, deadline)?;
        if tree_identity(&source_root)? != baseline.source_identity
            || tree_identity(&repo.git_dir)? != baseline.source_git_identity
            || tree_identity(&repo.common_dir)? != preflight.common_identity
        {
            return Err("Source Git identity changed before worktree registration".into());
        }
        self.git
            .exec(source_str, &[], &args, GIT_LIMIT)
            .await
            .map_err(|e| format!("Git could not register child worktree: {e}"))?;
        check(&cancel, deadline)?;
        let child = Repo::inspect(&self.git, &intent.tree(), GIT_LIMIT)
            .await
            .map_err(|e| format!("Child Git inspection: {e}"))?;
        if child.head != repo.head
            || child.common_dir != repo.common_dir
            || child.top != fs::canonicalize(intent.tree()).map_err(|e| e.to_string())?
            || child.git_dir == repo.git_dir
        {
            return Err("Created worktree registration is invalid".into());
        }
        baseline.child_git_dir = child
            .git_dir
            .to_str()
            .ok_or("Child Git directory is not UTF-8")?
            .to_owned();
        baseline.child_git_identity = tree_identity(&child.git_dir)?;
        baseline.tree_identity = tree_identity(&intent.tree())?;
        baseline.git_pointer_sha256 = sha(&read_limited(&intent.tree().join(".git"), 4096)?);
        let baseline_bytes = json_bytes(&baseline)?;
        let baseline_sha256 = sha(&baseline_bytes);
        let child_index = child.git_dir.join("index");
        let tree_str = intent.intended_path.as_str();
        self.git
            .exec(tree_str, &[], &["read-tree", repo.head.as_str()], GIT_LIMIT)
            .await
            .map_err(|e| format!("Could not initialize child index: {e}"))?;
        if !child_index.exists() {
            return Err("Child index was not initialized in its own Git directory".into());
        }
        if !scope.is_empty() {
            self.check_out_beside(tree_str, &scope).await?;
        }
        // The snapshot's paths are relative to the source folder, so they go into the same folder
        // of the tree, which exists even when the folder held nothing to copy.
        let execution = under(&intent.tree(), &scope);
        if !scope.is_empty() {
            fs::create_dir_all(&execution)
                .map_err(|e| format!("Could not make the task's folder in its worktree: {e}"))?;
        }
        let execution = execution_in(&intent.tree(), &scope)?;
        let snapshot_for_copy = snapshot.clone();
        let tree_for_copy = execution.clone();
        let blob_for_copy = blob_dir.clone();
        let cancel_for_copy = cancel.clone();
        tokio::task::spawn_blocking(move || {
            snapshot_for_copy.materialize(
                &blob_for_copy,
                &tree_for_copy,
                &cancel_for_copy,
                deadline,
            )
        })
        .await
        .map_err(|e| format!("Copy worker did not join: {e}"))??;
        check(&cancel, deadline)?;
        let snapshot_for_verify = snapshot.clone();
        let tree_for_verify = execution.clone();
        let blob_for_verify = blob_dir.clone();
        let cancel_for_verify = cancel.clone();
        tokio::task::spawn_blocking(move || {
            snapshot_for_verify.verify_at(
                &tree_for_verify,
                &blob_for_verify,
                &cancel_for_verify,
                deadline,
            )
        })
        .await
        .map_err(|e| format!("Materialization worker did not join: {e}"))??;
        self.verify_registration(intent, &baseline, true)
            .await
            .map_err(|e| format!("Child registration: {e}"))?;
        let listed = self
            .git
            .exec_raw(
                source_str,
                &[],
                &["worktree", "list", "--porcelain", "-z"],
                GIT_LIMIT,
            )
            .await
            .map_err(|e| format!("Could not list registered worktrees: {e}"))?
            .stdout;
        if !listed_worktree(&listed, &intent.tree(), &repo.head)? {
            return Err("Git did not list the detached child worktree".into());
        }
        let source_after = Repo::inspect(&self.git, &source, GIT_LIMIT).await?;
        let evidence_after = Snapshot::enumerate(
            &self.git,
            &source_after,
            &source_root,
            GIT_LIMIT,
            cancel.clone(),
            deadline,
        )
        .await?;
        if source_after != repo
            || evidence_after != evidence
            || tree_identity(&source_root)? != baseline.source_identity
            || tree_identity(&repo.git_dir)? != baseline.source_git_identity
            || tree_identity(&repo.common_dir)? != baseline.common_identity
        {
            return Err("Source changed while preparing child worktree; start a fresh task".into());
        }
        let snapshot_after = snapshot.clone();
        let blobs_after = blob_dir.clone();
        let cancel_after = cancel.clone();
        tokio::task::spawn_blocking(move || {
            snapshot_after.verify_source(&blobs_after, &cancel_after, deadline)
        })
        .await
        .map_err(|e| format!("Final source verification worker did not join: {e}"))??;
        write_new(&package.join("baseline.json"), &baseline_bytes)?;
        let workspace = json!({"kind":"worktree","schemaVersion":1,"worktreeId":intent.worktree_id,"state":"ready","sourceCwd":intent.source_cwd,"path":intent.intended_path,"sourceHead":repo.head,"baselineSha256":baseline_sha256,"preparedAt":baseline.captured_at,"fileCount":baseline.file_count,"totalBytes":baseline.total_bytes,"inheritedDirtyPathCount":baseline.inherited_dirty_path_count});
        write_atomic(&package.join("preparation.json"), &json_bytes(&workspace)?)?;
        let execution_cwd = execution
            .to_str()
            .ok_or("Worktree path is not UTF-8")?
            .to_owned();
        let receipt = json!({"schemaVersion":1,"worktreeId":intent.worktree_id,"baselineSha256":baseline_sha256,"sourceHead":repo.head,"sourceCwd":intent.source_cwd,"executionCwd":execution_cwd,"preparedAt":baseline.captured_at});
        Ok(PreparedWorktree {
            tree: execution,
            scope,
            source_head: repo.head,
            baseline_sha256,
            workspace,
            receipt,
            effect_roots: super::tools::paths::canonical_roots(&[
                source,
                intent.tree(),
                repo.common_dir,
            ])?,
        })
    }
    /// The child of a folder inside a larger repository gets the rest of the repository as HEAD has
    /// it, so what it builds or reads beside its folder is there: Git writes each entry of the
    /// child's index outside `scope`, with the repository's filter drivers blanked, as for every
    /// other Git command here. The folder's own files are copied from the source's disk after this,
    /// and only they are the task's: nothing outside the folder is captured.
    async fn check_out_beside(&self, tree: &str, scope: &str) -> Result<(), String> {
        let listed = self
            .git
            .exec_raw(tree, &[], &["ls-files", "-z"], GIT_LIMIT)
            .await
            .map_err(|e| format!("Could not list the child index: {e}"))?
            .stdout;
        // Case is ignored, so nothing of the folder is written by Git on a file system that ignores
        // it either; a sibling differing only in case stays out, which costs it nothing it owns.
        let folder = scope.to_lowercase();
        let inside = format!("{folder}/");
        let mut beside = Vec::new();
        for path in listed.split(|b| *b == 0).filter(|path| !path.is_empty()) {
            let name = String::from_utf8_lossy(path).to_lowercase();
            if name == folder || name.starts_with(&inside) {
                continue;
            }
            beside.extend_from_slice(path);
            beside.push(0);
        }
        if beside.is_empty() {
            return Ok(());
        }
        let filters = self
            .git
            .blanked_filters(tree)
            .await
            .map_err(|e| format!("Could not check out the rest of the repository: {e}"))?;
        let mut command = self
            .git
            .command(
                tree,
                &filters,
                &["checkout-index", "--stdin", "-z", "-u"],
                GIT_LIMIT,
            )
            .map_err(|e| format!("Could not check out the rest of the repository: {e}"))?;
        command.options.input = Some(beside);
        command
            .exec_raw()
            .await
            .map_err(|e| format!("Git could not check out the rest of the repository: {e}"))?;
        Ok(())
    }
    async fn verify_registration(
        &self,
        intent: &WorktreeIntent,
        baseline: &Baseline,
        require_initial_head: bool,
    ) -> Result<(), String> {
        let tree = intent.tree();
        validate_ancestors(&tree)?;
        reject_link(&tree)?;
        if tree_identity(&tree)? != baseline.tree_identity {
            return Err("Worktree directory identity changed".into());
        }
        self.verify_git_directories(baseline)?;
        let pointer = tree.join(".git");
        reject_link(&pointer)?;
        let pointer_bytes = read_limited(&pointer, 4096)?;
        if sha(&pointer_bytes) != baseline.git_pointer_sha256 {
            return Err("Child Git pointer bytes changed".into());
        }
        let pointer_text =
            String::from_utf8(pointer_bytes).map_err(|_| "Invalid Git pointer encoding")?;
        if !pointer_text.starts_with("gitdir: ") {
            return Err("Child Git pointer is invalid".into());
        }
        let repo = Repo::inspect(&self.git, &tree, GIT_LIMIT).await?;
        if (require_initial_head && repo.head != baseline.source_head)
            || repo.common_dir != PathBuf::from(&baseline.common_dir)
            || repo.git_dir != PathBuf::from(&baseline.child_git_dir)
            || repo.top != fs::canonicalize(&tree).map_err(|e| e.to_string())?
        {
            return Err("Worktree registration changed".into());
        }
        let pointer_path = PathBuf::from(pointer_text.trim_start_matches("gitdir: ").trim());
        let resolved = if pointer_path.is_absolute() {
            pointer_path
        } else {
            tree.join(pointer_path)
        };
        if fs::canonicalize(resolved).map_err(|e| e.to_string())? != repo.git_dir {
            return Err("Child Git pointer changed".into());
        }
        let backlink = String::from_utf8(read_limited(&repo.git_dir.join("gitdir"), 4096)?)
            .map_err(|_| "Invalid Git backlink")?;
        let back = PathBuf::from(backlink.trim());
        let back = if back.is_absolute() {
            back
        } else {
            repo.git_dir.join(back)
        };
        if fs::canonicalize(back).map_err(|e| e.to_string())?
            != fs::canonicalize(&pointer).map_err(|e| e.to_string())?
        {
            return Err("Child Git backlink changed".into());
        }
        Ok(())
    }
    pub fn verify_live(&self, intent: &WorktreeIntent) -> Result<PathBuf, String> {
        let (baseline, _) = self.baseline(intent)?;
        let tree = intent.tree();
        validate_ancestors(&tree)?;
        if tree_identity(&tree)? != baseline.tree_identity {
            return Err("Worktree directory identity changed".into());
        }
        self.verify_git_directories(&baseline)?;
        let pointer_bytes = read_limited(&tree.join(".git"), 4096)?;
        if sha(&pointer_bytes) != baseline.git_pointer_sha256 {
            return Err("Worktree Git pointer bytes changed".into());
        }
        let pointer = String::from_utf8(pointer_bytes).map_err(|_| "Invalid Git pointer")?;
        if !pointer.starts_with("gitdir: ") {
            return Err("Worktree Git pointer is missing or invalid".into());
        }
        let git_dir = PathBuf::from(pointer.trim_start_matches("gitdir: ").trim());
        let resolved = if git_dir.is_absolute() {
            git_dir
        } else {
            tree.join(git_dir)
        };
        let common = PathBuf::from(&baseline.common_dir);
        if fs::canonicalize(&resolved).map_err(|e| e.to_string())?
            != fs::canonicalize(&baseline.child_git_dir).map_err(|e| e.to_string())?
            || !fs::canonicalize(&resolved)
                .map_err(|e| e.to_string())?
                .starts_with(fs::canonicalize(&common).map_err(|e| e.to_string())?)
        {
            return Err("Worktree Git pointer changed".into());
        }
        validate_ancestors(&resolved)?;
        let common_text = String::from_utf8(read_limited(&resolved.join("commondir"), 4096)?)
            .map_err(|_| "Invalid Git common-dir pointer")?;
        let common_pointer = PathBuf::from(common_text.trim());
        let common_pointer = if common_pointer.is_absolute() {
            common_pointer
        } else {
            resolved.join(common_pointer)
        };
        if fs::canonicalize(common_pointer).map_err(|e| e.to_string())?
            != fs::canonicalize(&common).map_err(|e| e.to_string())?
        {
            return Err("Worktree common-dir changed".into());
        }
        let head = String::from_utf8(read_limited(&resolved.join("HEAD"), 4096)?)
            .map_err(|_| "Invalid child HEAD")?;
        let head = head.trim();
        if !(head.len() == 40 || head.len() == 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Worktree is no longer detached at a valid commit".into());
        }
        let backlink = String::from_utf8(read_limited(&resolved.join("gitdir"), 4096)?)
            .map_err(|_| "Invalid Git backlink")?;
        let back = PathBuf::from(backlink.trim());
        let back = if back.is_absolute() {
            back
        } else {
            resolved.join(back)
        };
        if fs::canonicalize(back).map_err(|e| e.to_string())?
            != fs::canonicalize(tree.join(".git")).map_err(|e| e.to_string())?
        {
            return Err("Worktree Git backlink changed".into());
        }
        Ok(tree)
    }
    fn verify_git_directories(&self, baseline: &Baseline) -> Result<(), String> {
        for (path, expected, label) in [
            (
                baseline.owner.source_cwd.as_str(),
                baseline.source_identity.as_str(),
                "source checkout",
            ),
            (
                baseline.source_git_dir.as_str(),
                baseline.source_git_identity.as_str(),
                "source Git directory",
            ),
            (
                baseline.common_dir.as_str(),
                baseline.common_identity.as_str(),
                "Git common directory",
            ),
            (
                baseline.child_git_dir.as_str(),
                baseline.child_git_identity.as_str(),
                "child Git directory",
            ),
        ] {
            if tree_identity(Path::new(path))? != expected {
                return Err(format!("{label} identity changed"));
            }
        }
        Ok(())
    }
    pub fn verify_live_prepared(
        &self,
        intent: &WorktreeIntent,
        expected_baseline_sha256: &str,
    ) -> Result<PathBuf, String> {
        let (baseline, actual) = self.baseline(intent)?;
        if actual != expected_baseline_sha256 {
            return Err("Worktree baseline differs from prepared receipt".into());
        }
        let tree = self.verify_live(intent)?;
        execution_in(&tree, &baseline.scope)
    }
    /// Where the prepared child works, from its baseline: the tree, or the source's folder in it.
    /// Nothing live is checked; [`Self::verify_live_prepared`] does that.
    pub fn execution_root(&self, intent: &WorktreeIntent) -> Result<PathBuf, String> {
        let (baseline, _) = self.baseline(intent)?;
        Ok(under(&intent.tree(), &baseline.scope))
    }
    pub async fn capture(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
        checkpoint_paths: &[PathBuf],
    ) -> Result<CapturedChanges, String> {
        let result = self
            .capture_inner(intent, cancel, deadline, checkpoint_paths)
            .await;
        if let Err(error) = &result {
            let _ = write_atomic(
                &self.package(intent)?.join("capture-error.json"),
                &json_bytes(&json!({"schemaVersion":1,"state":"incomplete","error":error}))?,
            );
        }
        result
    }
    /// Capture a merge worktree again, after the lead worked in it: the earlier result goes and a
    /// new one is saved the same way. The blobs stay, since they are named by their content.
    pub async fn recapture(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
        checkpoint_paths: &[PathBuf],
    ) -> Result<CapturedChanges, String> {
        let package = self.package(intent)?;
        for name in ["result.json", "capture-error.json"] {
            match fs::remove_file(package.join(name)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("The earlier capture could not be removed: {error}"))
                }
                _ => {}
            }
        }
        self.capture(intent, cancel, deadline, checkpoint_paths)
            .await
    }
    /// A private folder in the package, outside the tree, for a merge's three-way inputs.
    pub fn scratch_dir(&self, intent: &WorktreeIntent) -> Result<PathBuf, String> {
        let scratch = self.package(intent)?.join("merge-scratch");
        let _ = fs::remove_dir_all(&scratch);
        create_private_dir(&scratch, false)?;
        Ok(scratch)
    }
    async fn capture_inner(
        &self,
        intent: &WorktreeIntent,
        cancel: Arc<AtomicBool>,
        deadline: Instant,
        checkpoint_paths: &[PathBuf],
    ) -> Result<CapturedChanges, String> {
        check(&cancel, deadline)?;
        let tree = self.verify_live(intent)?;
        let (baseline, baseline_hash) = self.baseline(intent)?;
        self.verify_registration(intent, &baseline, false).await?;
        // The task's files are those of its folder: the tree, or the source's folder in it.
        let root = execution_in(&tree, &baseline.scope)?;
        let canonical_root = fs::canonicalize(&root).map_err(|e| e.to_string())?;
        let repo = Repo::inspect(&self.git, &tree, GIT_LIMIT).await?;
        let mut evidence = Snapshot::enumerate(
            &self.git,
            &repo,
            &canonical_root,
            GIT_LIMIT,
            cancel.clone(),
            deadline,
        )
        .await?;
        for p in checkpoint_paths {
            let rel = p
                .strip_prefix(&root)
                .map_err(|_| "Checkpoint path outside child worktree")?;
            let name = rel
                .to_str()
                .ok_or("Checkpoint path is not UTF-8")?
                .replace('\\', "/");
            snapshot::validate_path(&name)?;
            evidence.paths.insert(name);
        }
        for file in &baseline.files {
            evidence.paths.insert(file.path.clone());
        }
        let package = self.package(intent)?;
        let blob_dir = package.join("blobs");
        let root_for_worker = canonical_root.clone();
        let evidence_for_worker = evidence.clone();
        let blob_for_worker = blob_dir.clone();
        let cancel_for_worker = cancel.clone();
        let current = tokio::task::spawn_blocking(move || {
            Snapshot::capture(
                &root_for_worker,
                &evidence_for_worker,
                &blob_for_worker,
                &cancel_for_worker,
                deadline,
            )
        })
        .await
        .map_err(|e| format!("Result worker did not join: {e}"))??;
        let again = Repo::inspect(&self.git, &tree, GIT_LIMIT).await?;
        let mut again_evidence = Snapshot::enumerate(
            &self.git,
            &again,
            &canonical_root,
            GIT_LIMIT,
            cancel.clone(),
            deadline,
        )
        .await?;
        for p in checkpoint_paths {
            let rel = p
                .strip_prefix(&root)
                .map_err(|_| "Checkpoint path outside child worktree")?;
            again_evidence.paths.insert(
                rel.to_str()
                    .ok_or("Checkpoint path is not UTF-8")?
                    .replace('\\', "/"),
            );
        }
        for file in &baseline.files {
            again_evidence.paths.insert(file.path.clone());
        }
        if repo != again || evidence != again_evidence {
            return Err("Worktree changed during result capture".into());
        }
        let current_again = current.clone();
        let blob_again = blob_dir.clone();
        let cancel_again = cancel.clone();
        tokio::task::spawn_blocking(move || {
            current_again.verify_source(&blob_again, &cancel_again, deadline)
        })
        .await
        .map_err(|e| format!("Result verification worker did not join: {e}"))??;
        self.verify_registration(intent, &baseline, false).await?;
        let before: BTreeMap<_, _> = baseline
            .files
            .iter()
            .map(|f| (f.path.clone(), f.clone()))
            .collect();
        let after: BTreeMap<_, _> = current
            .files
            .iter()
            .map(|f| (f.path.clone(), f.clone()))
            .collect();
        let paths: BTreeSet<_> = before.keys().chain(after.keys()).cloned().collect();
        let mut files = Vec::new();
        for path in paths {
            let b = before.get(&path).filter(|f| f.sha256.is_some()).cloned();
            let a = after.get(&path).filter(|f| f.sha256.is_some()).cloned();
            let change = match (&b, &a) {
                (None, None) => continue,
                (None, Some(_)) => "added",
                (Some(_), None) => "deleted",
                (Some(b), Some(a)) if b.sha256 != a.sha256 => "modified",
                (Some(b), Some(a)) if b.mode != a.mode => "mode_changed",
                _ => continue,
            };
            let file_id = sha(format!("{}\0{}", intent.worktree_id, path).as_bytes());
            files.push(ChangeFile {
                file_id,
                path,
                change: change.into(),
                before: b,
                after: a,
            });
        }
        let manifest = ResultManifest {
            schema_version: 1,
            worktree_id: intent.worktree_id.clone(),
            baseline_sha256: baseline_hash.clone(),
            captured_at: crate::time::iso_now(),
            files,
        };
        let bytes = json_bytes(&manifest)?;
        let hash = sha(&bytes);
        write_new(&package.join("result.json"), &bytes)?;
        let changes = json!({"schemaVersion":1,"state":"ready","manifestSha256":hash,"baselineSha256":baseline_hash,"capturedAt":manifest.captured_at,"changedFiles":manifest.files.len(),"appliedToSource":false});
        let receipt = json!({"schemaVersion":1,"worktreeId":intent.worktree_id,"manifestSha256":hash,"baselineSha256":baseline_hash,"changedFiles":manifest.files.len(),"capturedAt":manifest.captured_at,"appliedToSource":false});
        Ok(CapturedChanges { changes, receipt })
    }
    fn result_structure(
        &self,
        intent: &WorktreeIntent,
    ) -> Result<(ResultManifest, String), String> {
        let (baseline, baseline_hash) = self.baseline(intent)?;
        let bytes = read_manifest(&self.package(intent)?.join("result.json"))?;
        let hash = sha(&bytes);
        let result: ResultManifest =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid saved result")?;
        if result.schema_version != 1
            || result.worktree_id != intent.worktree_id
            || result.baseline_sha256 != baseline_hash
        {
            return Err("Saved result identity mismatch".into());
        }
        let before: BTreeMap<_, _> = baseline
            .files
            .iter()
            .map(|f| (f.path.clone(), f.clone()))
            .collect();
        let mut names = BTreeSet::new();
        for f in &result.files {
            snapshot::validate_path(&f.path)?;
            if !names.insert(&f.path)
                || f.file_id != sha(format!("{}\0{}", intent.worktree_id, f.path).as_bytes())
            {
                return Err("Saved result file ID or path mismatch".into());
            }
            if f.before.as_ref() != before.get(&f.path).filter(|b| b.sha256.is_some()) {
                return Err("Saved before version differs from baseline".into());
            }
            for version in [&f.before, &f.after].into_iter().flatten() {
                if version.path != f.path
                    || !matches!(version.mode.as_str(), "100644" | "100755")
                    || !valid_encoding(&version.encoding)
                {
                    return Err("Invalid saved file version".into());
                }
                let hash = version
                    .sha256
                    .as_ref()
                    .ok_or("Saved file hash is missing")?;
                validate_hash(hash)?;
            }
            let expected = match (&f.before, &f.after) {
                (None, Some(_)) => "added",
                (Some(_), None) => "deleted",
                (Some(b), Some(a)) if b.sha256 != a.sha256 => "modified",
                (Some(b), Some(a)) if b.mode != a.mode => "mode_changed",
                _ => return Err("Unchanged file in saved result".into()),
            };
            if f.change != expected {
                return Err("Saved change classification is invalid".into());
            }
        }
        Ok((result, hash))
    }
    fn result(&self, intent: &WorktreeIntent) -> Result<(ResultManifest, String), String> {
        let (result, hash) = self.result_structure(intent)?;
        let mut verified = BTreeMap::<String, u64>::new();
        for version in result
            .files
            .iter()
            .flat_map(|f| [&f.before, &f.after].into_iter().flatten())
        {
            let blob_hash = version
                .sha256
                .as_deref()
                .ok_or("Saved file hash is missing")?;
            if let Some(bytes) = verified.insert(blob_hash.to_owned(), version.bytes) {
                if bytes != version.bytes {
                    return Err("Saved blob length conflicts across files".into());
                }
            }
        }
        for (blob_hash, bytes) in verified {
            self.verify_blob(intent, &blob_hash, bytes)?;
        }
        Ok((result, hash))
    }
    pub fn verify_saved_result(
        &self,
        intent: &WorktreeIntent,
        expected_baseline: &str,
        expected_manifest: &str,
    ) -> Result<(), String> {
        let workspace = self.workspace_saved(intent)?;
        if workspace["baselineSha256"] != expected_baseline {
            return Err("Prepared baseline hash differs from receipt".into());
        }
        let (result, actual_manifest) = self.result(intent)?;
        if result.baseline_sha256 != expected_baseline || actual_manifest != expected_manifest {
            return Err("Saved result hash differs from terminal receipt".into());
        }
        Ok(())
    }
    fn verify_blob(
        &self,
        intent: &WorktreeIntent,
        hash: &str,
        expected_bytes: u64,
    ) -> Result<(), String> {
        self.read_verified_blob(intent, hash, expected_bytes, 0, 0)?;
        Ok(())
    }
    fn read_verified_blob(
        &self,
        intent: &WorktreeIntent,
        hash: &str,
        expected_bytes: u64,
        start: u64,
        end: u64,
    ) -> Result<Vec<u8>, String> {
        validate_hash(hash)?;
        if start > end || end > expected_bytes {
            return Err("Saved blob range is invalid".into());
        }
        let path = self
            .package(intent)?
            .join("blobs")
            .join(format!("{hash}.bin"));
        validate_ancestors(&path)?;
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() != expected_bytes {
            return Err("Saved blob type or length mismatch".into());
        }
        let mut file = fs::File::open(&path).map_err(|e| e.to_string())?;
        let mut digest = Sha256::new();
        let mut position = 0u64;
        let mut page = Vec::with_capacity((end - start) as usize);
        let mut chunk = [0u8; 32 * 1024];
        loop {
            let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            let next = position
                .checked_add(n as u64)
                .ok_or("Saved blob length overflow")?;
            if next > expected_bytes {
                return Err("Saved blob grew during read".into());
            }
            digest.update(&chunk[..n]);
            let from = start.max(position);
            let to = end.min(next);
            if from < to {
                page.extend_from_slice(
                    &chunk[(from - position) as usize..(to - position) as usize],
                );
            }
            position = next;
        }
        if position != expected_bytes || format!("{:x}", digest.finalize()) != hash {
            return Err("Saved blob hash or length mismatch".into());
        }
        Ok(page)
    }
    /// Added and removed lines of one saved change, reading at most [budget] bytes across a page,
    /// so a long list stays cheap. None for a binary, oversized or unverifiable side.
    fn line_counts(
        &self,
        intent: &WorktreeIntent,
        file: &ChangeFile,
        budget: &mut usize,
    ) -> Option<(usize, usize)> {
        let mut text = |version: Option<&FileRecord>| -> Option<String> {
            let Some(version) = version else {
                return Some(String::new());
            };
            if version.bytes > MAX_APPLY_FILE_BYTES {
                return None;
            }
            *budget = budget.checked_sub(version.bytes as usize)?;
            let hash = version.sha256.as_deref()?;
            let bytes = self
                .read_verified_blob(intent, hash, version.bytes, 0, version.bytes)
                .ok()?;
            saved_text(&bytes, &version.encoding)
        };
        let before = text(file.before.as_ref())?;
        let after = text(file.after.as_ref())?;
        Some(crate::native::revert::line_counts(&before, &after))
    }
    pub fn changes_page(&self, intent: &WorktreeIntent, offset: u64) -> Result<Value, String> {
        self.owner(intent)?;
        let workspace = self.workspace_saved(intent)?;
        let (result, hash) = self.result_structure(intent)?;
        let start = usize::try_from(offset).map_err(|_| "Offset out of range")?;
        if start > result.files.len() {
            return Err("Offset out of range".into());
        }
        let end = (start + 100).min(result.files.len());
        let mut budget = MAX_APPLY_TOTAL_BYTES;
        let files:Vec<Value>=result.files[start..end].iter().map(|f|{
            let mut row=json!({"fileId":f.file_id,"path":f.path,"change":f.change,"before":f.before.as_ref().map(FileRecord::version),"after":f.after.as_ref().map(FileRecord::version)});
            if let Some((added,removed))=self.line_counts(intent,f,&mut budget) { row["lines"]=json!({"added":added,"removed":removed}); }
            row
        }).collect();
        let changes = json!({"schemaVersion":1,"state":"ready","manifestSha256":hash,"baselineSha256":result.baseline_sha256,"capturedAt":result.captured_at,"changedFiles":result.files.len(),"appliedToSource":false});
        Ok(
            json!({"workspace":workspace,"changes":changes,"files":files,"nextOffset":if end<result.files.len(){Some(end)}else{None}}),
        )
    }
    /// Every saved child change with its exact bytes, for an explicit apply to the source
    /// workspace. A file whose side is missing is an addition or a deletion. Oversized, binary or
    /// unreadable sides are reported per file instead of aborting the whole preview.
    pub fn saved_changes(&self, intent: &WorktreeIntent) -> Result<Vec<SavedChange>, String> {
        self.owner(intent)?;
        let (result, _) = self.result_structure(intent)?;
        let mut changes = Vec::with_capacity(result.files.len());
        let mut total = 0usize;
        for file in &result.files {
            let mut error = None;
            let mut read = |version: Option<&FileRecord>| -> Option<Vec<u8>> {
                let version = version?;
                let hash = version.sha256.as_deref()?;
                if version.bytes > MAX_APPLY_FILE_BYTES {
                    error = Some("This file exceeds the 2 MiB apply limit".to_string());
                    return None;
                }
                total = total.saturating_add(version.bytes as usize);
                if total > MAX_APPLY_TOTAL_BYTES {
                    error = Some("This result exceeds the 8 MiB apply limit".to_string());
                    return None;
                }
                match self.read_verified_blob(intent, hash, version.bytes, 0, version.bytes) {
                    Ok(bytes) => Some(bytes),
                    Err(_) => {
                        error = Some("The saved bytes could not be verified".to_string());
                        None
                    }
                }
            };
            let before = read(file.before.as_ref());
            let after = read(file.after.as_ref());
            changes.push(SavedChange {
                path: file.path.clone(),
                change: file.change.clone(),
                before,
                after,
                error,
            });
        }
        Ok(changes)
    }
    pub fn file_page(
        &self,
        intent: &WorktreeIntent,
        file_id: &str,
        side: &str,
        offset: u64,
    ) -> Result<Value, String> {
        if side != "before" && side != "after" {
            return Err("Invalid file side".into());
        }
        let (result, _) = self.result_structure(intent)?;
        let file = result
            .files
            .iter()
            .find(|f| f.file_id == file_id)
            .ok_or("Unknown file ID")?;
        let version = if side == "before" {
            file.before.as_ref()
        } else {
            file.after.as_ref()
        }
        .ok_or("That file side does not exist")?;
        let hash = version.sha256.as_ref().ok_or("Missing saved file hash")?;
        if offset > version.bytes {
            return Err("Offset out of range".into());
        }
        let end = offset.saturating_add(32 * 1024).min(version.bytes);
        let page = self.read_verified_blob(intent, hash, version.bytes, offset, end)?;
        Ok(
            json!({"fileId":file_id,"side":side,"path":file.path,"dataBase64":base64::engine::general_purpose::STANDARD.encode(page),"offset":offset,"totalBytes":version.bytes,"sha256":hash,"encoding":version.encoding,"nextOffset":if end<version.bytes{Some(end)}else{None}}),
        )
    }
    fn workspace_saved(&self, intent: &WorktreeIntent) -> Result<Value, String> {
        let bytes = read_manifest(&self.package(intent)?.join("preparation.json"))?;
        let workspace: Value =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid preparation receipt")?;
        let (baseline, baseline_hash) = self.baseline(intent)?;
        if workspace["state"] != "ready"
            || workspace["baselineSha256"] != baseline_hash
            || workspace["worktreeId"] != intent.worktree_id
            || workspace["path"] != intent.intended_path
            || workspace["sourceCwd"] != intent.source_cwd
            || workspace["sourceHead"] != baseline.source_head
            || workspace["preparedAt"] != baseline.captured_at
            || workspace["fileCount"] != json!(baseline.file_count)
            || workspace["totalBytes"] != json!(baseline.total_bytes)
            || workspace["inheritedDirtyPathCount"] != json!(baseline.inherited_dirty_path_count)
        {
            return Err("Preparation receipt does not match baseline".into());
        }
        Ok(workspace)
    }
    pub fn availability(&self, intent: &WorktreeIntent) -> Value {
        let live = self.verify_live(intent);
        let saved = self.result(intent);
        json!({"worktreeAvailable":live.is_ok(),"savedChangesAvailable":saved.is_ok(),"worktreeError":live.err(),"savedChangesError":saved.err()})
    }
    pub fn open_path(&self, intent: &WorktreeIntent, target: &str) -> Result<PathBuf, String> {
        match target {
            "worktree" => self.verify_live(intent),
            "saved_changes" => {
                self.result(intent)?;
                Ok(self.package(intent)?)
            }
            _ => Err("Unknown folder target".into()),
        }
    }
}
fn listed_worktree(bytes: &[u8], tree: &Path, head: &str) -> Result<bool, String> {
    if bytes.last() != Some(&0) {
        return Err("Git worktree list is not NUL terminated".into());
    }
    let expected = fs::canonicalize(tree).map_err(|e| e.to_string())?;
    let mut matching = false;
    let mut has_head = false;
    let mut detached = false;
    for record in bytes[..bytes.len() - 1].split(|b| *b == 0) {
        if record.starts_with(b"worktree ") {
            if matching && has_head && detached {
                return Ok(true);
            }
            let path =
                std::str::from_utf8(&record[9..]).map_err(|_| "Worktree list path is not UTF-8")?;
            matching = fs::canonicalize(path).is_ok_and(|p| p == expected);
            has_head = false;
            detached = false;
        } else if matching && record.starts_with(b"HEAD ") {
            has_head = &record[5..] == head.as_bytes();
        } else if matching && record == b"detached" {
            detached = true;
        }
    }
    Ok(matching && has_head && detached)
}
