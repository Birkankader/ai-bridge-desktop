use super::*;
use std::io::Write;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileState {
    pub exists: bool,
    pub sha256: Option<String>,
    pub byte_length: Option<u64>,
    pub stamp: Option<crate::search::fs::FileStamp>,
    pub readonly: bool,
    pub mode: Option<u32>,
    /// Bytes a workspace snapshot holds, not text a file tool wrote: any content up to
    /// [`workspace::MAX_CAPTURED`], and a target that has no file identity of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raw: bool,
}
impl FileState {
    #[cfg(test)]
    pub fn capture(dir: &Path, path: &Path) -> Result<Self, String> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => {
                paths::reject_link(path)?;
                let (bytes, stamp) = files::snapshot(path)?;
                Self::from_bytes(dir, path, Some(&bytes), Some(stamp))
            }
            Ok(_) => Err("Checkpoint target is not a regular file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Self::from_bytes(dir, path, None, None)
            }
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn from_bytes(
        dir: &Path,
        path: &Path,
        bytes: Option<&[u8]>,
        stamp: Option<crate::search::fs::FileStamp>,
    ) -> Result<Self, String> {
        Self::from_snapshot(Some(dir), path, bytes, stamp)
    }
    fn from_snapshot(
        dir: Option<&Path>,
        path: &Path,
        bytes: Option<&[u8]>,
        stamp: Option<crate::search::fs::FileStamp>,
    ) -> Result<Self, String> {
        let Some(bytes) = bytes else {
            return Ok(Self {
                exists: false,
                sha256: None,
                byte_length: None,
                stamp: None,
                readonly: false,
                mode: None,
                raw: false,
            });
        };
        let hash = if let Some(dir) = dir {
            save_blob(dir, bytes)?
        } else {
            files::hash(bytes)
        };
        let permissions = std::fs::metadata(path).ok().map(|m| m.permissions());
        #[cfg(unix)]
        let mode = permissions.as_ref().map(|p| {
            use std::os::unix::fs::PermissionsExt;
            p.mode()
        });
        #[cfg(not(unix))]
        let mode = None;
        Ok(Self {
            exists: true,
            sha256: Some(hash),
            byte_length: Some(bytes.len() as u64),
            stamp,
            readonly: permissions.is_some_and(|p| p.readonly()),
            mode,
            raw: false,
        })
    }
    /// What a file holds now, for a restore from a snapshot. Nothing is stored: a preview stays
    /// read-only, and [`Self::keep_raw`] saves the bytes when the restore starts.
    pub fn observe_raw(path: &Path) -> Result<Self, String> {
        let mut state = match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => {
                paths::reject_link(path)?;
                let (bytes, stamp) = read_raw(path)?;
                Self::from_snapshot(None, path, Some(&bytes), Some(stamp))?
            }
            Ok(_) => return Err("Not a regular file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Self::from_snapshot(None, path, None, None)?
            }
            Err(e) => return Err(e.to_string()),
        };
        state.raw = true;
        Ok(state)
    }
    /// The target of a restore from a snapshot: the bytes the snapshot holds, kept with the rest of
    /// the checkpoint data so the restore record no longer depends on the snapshot.
    pub fn raw_target(dir: &Path, bytes: Option<&[u8]>, mode: Option<u32>) -> Result<Self, String> {
        let mut state = match bytes {
            Some(bytes) => Self {
                exists: true,
                sha256: Some(store_blob(dir, bytes)?),
                byte_length: Some(bytes.len() as u64),
                stamp: None,
                readonly: false,
                mode,
                raw: true,
            },
            None => Self::from_snapshot(None, Path::new(""), None, None)?,
        };
        state.raw = true;
        Ok(state)
    }
    /// Save what the file holds now, which must still be what the preview observed.
    pub fn keep_raw(&self, dir: &Path, path: &Path) -> Result<(), String> {
        if !self.exists {
            return Ok(());
        }
        let (bytes, _) = read_raw(path)?;
        if Some(files::hash(&bytes)) != self.sha256 {
            return Err("File changed after preview; no files were restored".into());
        }
        store_blob(dir, &bytes)?;
        Ok(())
    }
    /// The check every list of the checkpoints makes of a record. A snapshot's blob can be large,
    /// so it is checked by its size; its bytes are hashed when they are used.
    pub fn check_kept(&self, dir: &Path) -> Result<(), String> {
        if !self.raw || !self.exists {
            return self.bytes(dir).map(|_| ());
        }
        let hash = self
            .sha256
            .as_deref()
            .filter(|h| valid_hash(h))
            .ok_or("Invalid checkpoint blob hash")?;
        let path = dir.join("checkpoints/blobs").join(format!("{hash}.bin"));
        paths::reject_link(&path)?;
        match std::fs::metadata(&path) {
            Ok(meta) if Some(meta.len()) == self.byte_length => Ok(()),
            _ => Err("Checkpoint blob is corrupt or oversized".into()),
        }
    }
    /// Read-only receipt observation. Intended bytes/identity/permissions remain the authority;
    /// an unrelated change between earlier checks and this read can never become a new endpoint.
    pub fn verified_observation(&self, roots: &[PathBuf], path: &Path) -> Result<Self, String> {
        paths::revalidate(roots, path, true)?;
        let observed = match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => {
                paths::reject_link(path)?;
                let (bytes, stamp) = if self.raw {
                    read_raw(path)?
                } else {
                    files::snapshot(path)?
                };
                let mut state = Self::from_snapshot(None, path, Some(&bytes), Some(stamp))?;
                state.raw = self.raw;
                if state.stamp.as_ref()
                    != Some(&crate::search::fs::stamp(path).map_err(|e| e.to_string())?)
                {
                    return Err("File changed while observing receipt permissions".into());
                }
                state
            }
            Ok(_) => return Err("Receipt target is not a regular file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut state = Self::from_snapshot(None, path, None, None)?;
                state.raw = self.raw;
                state
            }
            Err(e) => return Err(e.to_string()),
        };
        if !observed.content_eq(self)
            || observed.stamp.as_ref().map(|s| &s.identity)
                != self.stamp.as_ref().map(|s| &s.identity)
            || observed.readonly != self.readonly
            || (self.mode.is_some() && observed.mode != self.mode)
        {
            return Err("File changed before its verified checkpoint receipt".into());
        }
        Ok(observed)
    }
    pub fn bytes(&self, dir: &Path) -> Result<Option<Vec<u8>>, String> {
        if !self.exists {
            if self.sha256.is_some() || self.stamp.is_some() || self.byte_length.is_some() {
                return Err("Invalid absent checkpoint state".into());
            }
            return Ok(None);
        }
        let hash = self
            .sha256
            .as_deref()
            .filter(|h| valid_hash(h))
            .ok_or("Invalid checkpoint blob hash")?;
        let path = dir.join("checkpoints/blobs").join(format!("{hash}.bin"));
        paths::reject_link(&path)?;
        if self.raw {
            let data = files::read_limited(&path, workspace::MAX_CAPTURED)?;
            if Some(data.len() as u64) != self.byte_length || files::hash(&data) != hash {
                return Err("Checkpoint blob is corrupt or oversized".into());
            }
            return Ok(Some(data));
        }
        let data = files::read_limited(&path, 2 * 1024 * 1024)?;
        if data.len() > 2 * 1024 * 1024
            || Some(data.len() as u64) != self.byte_length
            || files::hash(&data) != hash
        {
            return Err("Checkpoint blob is corrupt or oversized".into());
        }
        files::decode(&data)?;
        if self.stamp.is_none() {
            return Err("Checkpoint identity is missing".into());
        }
        Ok(Some(data))
    }
    pub fn content_eq(&self, other: &Self) -> bool {
        self.exists == other.exists
            && self.sha256 == other.sha256
            && self.byte_length == other.byte_length
    }
    pub fn chain_eq(&self, other: &Self) -> bool {
        self.content_eq(other) && self.stamp == other.stamp
    }
    pub fn permissions(&self) -> Option<std::fs::Permissions> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            self.mode.map(std::fs::Permissions::from_mode)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }
    /// A read-only comparison does not persist new snapshots during preview/reconciliation.
    pub fn matches(&self, roots: &[PathBuf], path: &Path, exact: bool) -> Result<bool, String> {
        // A command may have removed the folders too, and an absent file has no parent to check.
        if self.raw && !self.exists && !path.parent().is_some_and(Path::exists) {
            let mut folder = path.parent();
            while let Some(missing) = folder.filter(|folder| !folder.exists()) {
                folder = missing.parent();
            }
            let folder = folder.ok_or("Path is outside workspace")?;
            return Ok(paths::revalidate(roots, folder, false)? == folder);
        }
        if paths::revalidate(roots, path, !self.exists)? != path {
            return Ok(false);
        }
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() && self.exists => {
                if meta.permissions().readonly() {
                    return Err("File is read-only".into());
                }
                let (bytes, stamp) = if self.raw {
                    read_raw(path)?
                } else {
                    files::snapshot(path)?
                };
                Ok(Some(files::hash(&bytes)) == self.sha256
                    && Some(bytes.len() as u64) == self.byte_length
                    && self.stamp.as_ref().is_some_and(|s| {
                        if exact {
                            s == &stamp
                        } else {
                            s.identity == stamp.identity
                        }
                    }))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(!self.exists),
            Ok(_) => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }
}
fn read_raw(path: &Path) -> Result<(Vec<u8>, crate::search::fs::FileStamp), String> {
    files::snapshot_up_to(
        path,
        workspace::MAX_CAPTURED,
        "File exceeds the workspace snapshot limit",
    )
}
fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn private_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}
pub(super) fn sync_parent(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::fs::File::open(path.parent().ok_or("Missing storage parent")?)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
fn save_blob(dir: &Path, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("Checkpoint exceeds native text limit".into());
    }
    store_blob(dir, bytes)
}
fn store_blob(dir: &Path, bytes: &[u8]) -> Result<String, String> {
    let hash = files::hash(bytes);
    let parent = dir.join("checkpoints/blobs");
    std::fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    let path = parent.join(format!("{hash}.bin"));
    if path.exists() {
        paths::reject_link(&path)?;
        if std::fs::read(&path).map_err(|e| e.to_string())? == bytes {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .and_then(|f| f.sync_all())
                .map_err(|e| e.to_string())?;
            return Ok(hash);
        }
        // The name says what it holds, so other bytes are a write a crash or a full disk cut short.
        // Refusing it failed every later change of the same content; it is written again whole.
        tracing::warn!(blob = %hash, "a checkpoint blob did not hold its content; written again");
    }
    // Under another name until it is complete, so the blob's own name never holds part of it.
    let temp = parent.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let written = (|| {
        let mut file = private_options().open(&temp).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        fault(dir, "blob-sync")?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        std::fs::rename(&temp, &path).map_err(|e| e.to_string())?;
        sync_parent(&path)
    })();
    let _ = std::fs::remove_file(&temp);
    written.map(|()| hash)
}
pub(super) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing manifest parent")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = parent.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = private_options().open(&temp).map_err(|e| e.to_string())?;
        file.write_all(&serde_json::to_vec(value).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        fault(
            parent
                .parent()
                .and_then(Path::parent)
                .ok_or("Invalid manifest parent")?,
            "manifest-sync",
        )?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        std::fs::rename(&temp, path).map_err(|e| e.to_string())?;
        sync_parent(path)
    })();
    let _ = std::fs::remove_file(temp);
    result
}
/// Every record of one kind, or the first that cannot be read, named by its file.
pub(super) fn read_manifests<T: serde::de::DeserializeOwned>(
    dir: &Path,
    kind: &str,
) -> Result<Vec<T>, String> {
    let (values, unreadable) = read_manifest_entries(dir, kind);
    match unreadable.into_iter().next() {
        Some(unread) => Err(unread.to_string()),
        None => Ok(values),
    }
}
/// A checkpoint record that could not be read: its file, or the folder that could not be listed.
pub(super) struct UnreadManifest {
    pub path: PathBuf,
    pub reason: String,
}
impl std::fmt::Display for UnreadManifest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.reason, self.path.display())
    }
}
/// Every readable record of one kind, and each one that could not be read, so a caller can bound
/// what an unread record holds up instead of failing for all of them.
pub(super) fn read_manifest_entries<T: serde::de::DeserializeOwned>(
    dir: &Path,
    kind: &str,
) -> (Vec<T>, Vec<UnreadManifest>) {
    let folder = dir.join("checkpoints").join(kind);
    let entries = match std::fs::read_dir(&folder) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (vec![], vec![]),
        Err(e) => {
            let unread = UnreadManifest {
                path: folder,
                reason: e.to_string(),
            };
            return (vec![], vec![unread]);
        }
    };
    let mut values = vec![];
    let mut unreadable = vec![];
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                unreadable.push(UnreadManifest {
                    path: folder.clone(),
                    reason: e.to_string(),
                });
                continue;
            }
        };
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let read = (|| {
            paths::reject_link(&path)?;
            let bytes = files::read_limited(&path, 16 * 1024 * 1024)?;
            if bytes.len() > 16 * 1024 * 1024 {
                return Err("Oversized checkpoint manifest".to_owned());
            }
            serde_json::from_slice(&bytes).map_err(|_| "Corrupt checkpoint manifest".to_owned())
        })();
        match read {
            Ok(value) => values.push(value),
            Err(reason) => unreadable.push(UnreadManifest { path, reason }),
        }
    }
    (values, unreadable)
}
#[derive(Clone)]
pub struct MutationContext {
    pub dir: PathBuf,
    pub session_id: String,
    pub run_id: String,
    pub tool_call_id: String,
    pub turn_seq: u64,
    pub intent_seq: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Mutation {
    pub schema_version: u8,
    pub mutation_id: String,
    pub session_id: String,
    pub run_id: String,
    pub tool_call_id: String,
    pub turn_seq: u64,
    pub intent_seq: u64,
    pub canonical_root: PathBuf,
    pub relative_path: PathBuf,
    pub before: FileState,
    pub after: FileState,
    pub state: String,
    /// Set when reading the ledger settled this record, so only a record that changed is written.
    #[serde(skip)]
    pub changed: bool,
}
impl Mutation {
    pub fn path(&self) -> Result<PathBuf, String> {
        paths::validate_input(&self.relative_path.to_string_lossy())?;
        if self.relative_path.is_absolute() || self.relative_path.as_os_str().is_empty() {
            return Err("Invalid checkpoint relative path".into());
        }
        Ok(self.canonical_root.join(&self.relative_path))
    }
}
pub(crate) fn prepare_mutation(
    context: &MutationContext,
    roots: &[PathBuf],
    path: &Path,
    before: Option<&[u8]>,
    stamp: Option<&crate::search::fs::FileStamp>,
    after: &[u8],
    staged: &files::Staged,
) -> Result<Mutation, String> {
    let root = roots
        .iter()
        .find(|r| path.starts_with(r))
        .ok_or("No checkpoint root")?;
    let mutation = Mutation {
        schema_version: 1,
        mutation_id: uuid::Uuid::new_v4().to_string(),
        session_id: context.session_id.clone(),
        run_id: context.run_id.clone(),
        tool_call_id: context.tool_call_id.clone(),
        turn_seq: context.turn_seq,
        intent_seq: context.intent_seq,
        canonical_root: root.clone(),
        relative_path: path.strip_prefix(root).map_err(|e| e.to_string())?.into(),
        before: FileState::from_bytes(&context.dir, path, before, stamp.cloned())?,
        after: FileState::from_bytes(
            &context.dir,
            &staged.path,
            Some(after),
            Some(staged.stamp.clone()),
        )?,
        state: "prepared".into(),
        changed: false,
    };
    write_json(
        &context
            .dir
            .join("checkpoints/mutations")
            .join(format!("{}.json", mutation.mutation_id)),
        &mutation,
    )?;
    Ok(mutation)
}

/// The same durable intent for a deletion: the target is recorded as absent, so a restore brings
/// the recorded bytes back. Nothing is staged and the caller removes the file itself.
pub(crate) fn prepare_absent_mutation(
    context: &MutationContext,
    roots: &[PathBuf],
    path: &Path,
    before: Option<&[u8]>,
    stamp: Option<&crate::search::fs::FileStamp>,
) -> Result<Mutation, String> {
    let root = roots
        .iter()
        .find(|r| path.starts_with(r))
        .ok_or("No checkpoint root")?;
    let mutation = Mutation {
        schema_version: 1,
        mutation_id: uuid::Uuid::new_v4().to_string(),
        session_id: context.session_id.clone(),
        run_id: context.run_id.clone(),
        tool_call_id: context.tool_call_id.clone(),
        turn_seq: context.turn_seq,
        intent_seq: context.intent_seq,
        canonical_root: root.clone(),
        relative_path: path.strip_prefix(root).map_err(|e| e.to_string())?.into(),
        before: FileState::from_bytes(&context.dir, path, before, stamp.cloned())?,
        after: FileState::from_bytes(&context.dir, path, None, None)?,
        state: "prepared".into(),
        changed: false,
    };
    write_json(
        &context
            .dir
            .join("checkpoints/mutations")
            .join(format!("{}.json", mutation.mutation_id)),
        &mutation,
    )?;
    Ok(mutation)
}
pub(crate) fn finish_mutation(
    context: &MutationContext,
    mutation: &mut Mutation,
    path: &Path,
) -> Result<(), String> {
    fault(&context.dir, "after-install")?;
    let actual = mutation
        .after
        .verified_observation(std::slice::from_ref(&mutation.canonical_root), path)?;
    mutation.after = actual;
    mutation.state = "applied".into();
    write_json(
        &context
            .dir
            .join("checkpoints/mutations")
            .join(format!("{}.json", mutation.mutation_id)),
        mutation,
    )?;
    fault(&context.dir, "applied-receipt")
}

/// The file changed after its edit, by the user's formatter: the ledger records it as it ends up, so
/// Restore compares against what is there and still brings back the bytes from before the edit.
pub(crate) fn amend_mutation(
    context: &MutationContext,
    mutation: &mut Mutation,
    path: &Path,
    bytes: &[u8],
    stamp: crate::search::fs::FileStamp,
) -> Result<(), String> {
    fault(&context.dir, "formatter-receipt")?;
    let mut after = FileState::from_bytes(&context.dir, path, Some(bytes), Some(stamp))?;
    after.raw = mutation.after.raw;
    mutation.after = after;
    write_json(
        &context
            .dir
            .join("checkpoints/mutations")
            .join(format!("{}.json", mutation.mutation_id)),
        mutation,
    )
}

/// Per-session deterministic I/O fault injection; absent from production builds.
pub(super) fn fault(dir: &Path, name: &str) -> Result<(), String> {
    #[cfg(test)]
    {
        let marker = dir.join("checkpoints").join(format!(".fail-{name}"));
        if marker.exists() {
            std::fs::remove_file(marker).map_err(|e| e.to_string())?;
            return Err(format!("Injected checkpoint failure: {name}"));
        }
    }
    #[cfg(not(test))]
    let _ = (dir, name);
    Ok(())
}
pub(super) fn receipt_race(dir: &Path, path: &Path, point: &str) -> Result<(), String> {
    #[cfg(test)]
    {
        let marker = dir
            .join("checkpoints")
            .join(format!(".tamper-{point}-receipt"));
        if marker.exists() {
            let bytes = std::fs::read(&marker).map_err(|e| e.to_string())?;
            std::fs::remove_file(marker).map_err(|e| e.to_string())?;
            std::fs::write(path, bytes).map_err(|e| e.to_string())?;
        }
    }
    #[cfg(not(test))]
    let _ = (dir, path, point);
    Ok(())
}
