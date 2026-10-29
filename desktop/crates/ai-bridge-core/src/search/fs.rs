//! File-system helpers the conversation search and the background-task readers share.
//!
//! They stand in for the Node calls both ports lean on: `fs.realpath`, `path.resolve`, the
//! "stay inside this root" check, and the `dev:ino:size:mtimeMs:ctimeMs` string `stat` supplied.
//! They live next to the search because that is where they were first needed; `background` imports
//! them from here.

use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};

/// `fs.realpath`: every link and `..` resolved. On Windows the `\\?\` prefix `canonicalize` adds is
/// removed again, so a real path compares equal to the same path spelled the ordinary way.
pub(crate) fn real_path(path: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(path).map(simplify)
}

#[cfg(windows)]
fn simplify(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy().into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    path
}

#[cfg(not(windows))]
fn simplify(path: PathBuf) -> PathBuf {
    path
}

/// `path.resolve(path)`: an absolute path with `.` and `..` folded away lexically, without looking
/// at the disk (a directory that does not exist yet still resolves).
pub(crate) fn resolve(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut folded = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                folded.pop();
            }
            other => folded.push(other.as_os_str()),
        }
    }
    folded
}

/// Whether `path` is strictly below `root` (`inside` of `conversation-search.ts`). Both are
/// expected to be real paths already.
pub(crate) fn inside(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root)
        .is_ok_and(|rest| !rest.as_os_str().is_empty())
}

/// `path` is `root` or lies below it (`real === root || real.startsWith(root + sep)`).
pub(crate) fn at_or_inside(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
}

/// What `stat` said about a file at one moment.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct FileStamp {
    pub size: u64,
    /// The volume and the file on it (`dev:ino`): a file replaced by another has another identity.
    pub identity: String,
    /// `dev:ino:size:mtime:ctime`. It changes when the file is appended to, rewritten or replaced,
    /// even by a write that puts the modification time back.
    pub signature: String,
}

/// Stamp the file at `path`.
pub(crate) fn stamp(path: &Path) -> io::Result<FileStamp> {
    stamp_file(&File::open(path)?)
}

#[cfg(unix)]
pub(crate) fn stamp_file(file: &File) -> io::Result<FileStamp> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    let nanos = |secs: i64, nsec: i64| i128::from(secs) * 1_000_000_000 + i128::from(nsec);
    let identity = format!("{}:{}", meta.dev(), meta.ino());
    Ok(FileStamp {
        size: meta.size(),
        signature: format!(
            "{identity}:{}:{}:{}",
            meta.size(),
            nanos(meta.mtime(), meta.mtime_nsec()),
            nanos(meta.ctime(), meta.ctime_nsec())
        ),
        identity,
    })
}

/// On Windows `std` has neither the file index nor the change time, which is what tells a rewrite
/// that restored the modification time from the file it replaced. The handle gives both.
#[cfg(windows)]
pub(crate) fn stamp_file(file: &File) -> io::Result<FileStamp> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO,
    };

    let handle = file.as_raw_handle();
    // SAFETY: `handle` is open for as long as `file` is borrowed, and both out-structures are
    // zero-initialised plain data of the size the calls are told.
    let (info, basic) = unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(handle as _, &mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut basic: FILE_BASIC_INFO = std::mem::zeroed();
        if GetFileInformationByHandleEx(
            handle as _,
            FileBasicInfo,
            &mut basic as *mut FILE_BASIC_INFO as *mut core::ffi::c_void,
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        (info, basic)
    };
    let size = (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow);
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    let identity = format!("{}:{index}", info.dwVolumeSerialNumber);
    Ok(FileStamp {
        size,
        signature: format!(
            "{identity}:{size}:{}:{}",
            basic.LastWriteTime, basic.ChangeTime
        ),
        identity,
    })
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn stamp_file(file: &File) -> io::Result<FileStamp> {
    let meta = file.metadata()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let identity = "0:0".to_owned();
    Ok(FileStamp {
        size: meta.len(),
        signature: format!("{identity}:{}:{modified}", meta.len()),
        identity,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_folds_dots_without_touching_the_disk() {
        let base = std::env::temp_dir();
        let resolved = resolve(&base.join("a").join("..").join("b").join(".").join("c"));
        assert_eq!(resolved, resolve(&base).join("b").join("c"));
        // A directory that does not exist still resolves.
        assert!(!resolved.exists());
    }

    #[test]
    fn inside_is_strict_and_at_or_inside_is_not() {
        let root = Path::new("root");
        assert!(inside(root, Path::new("root/a")));
        assert!(!inside(root, Path::new("root")));
        assert!(!inside(root, Path::new("other/a")));
        assert!(at_or_inside(root, Path::new("root")));
        assert!(at_or_inside(root, Path::new("root/a")));
        assert!(!at_or_inside(root, Path::new("rootless")));
    }

    #[test]
    fn a_stamp_moves_when_the_file_is_appended_to_and_not_when_it_is_only_read() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "one\n").unwrap();
        let first = stamp(&path).unwrap();
        assert_eq!(first.size, 4);
        assert_eq!(first, stamp(&path).unwrap());
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"two\n")
            .unwrap();
        let second = stamp(&path).unwrap();
        assert_eq!(second.size, 8);
        assert_ne!(first.signature, second.signature);
        assert_eq!(first.identity, second.identity);
    }

    #[test]
    fn a_replacement_has_another_identity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, "original").unwrap();
        let before = stamp(&path).unwrap();
        let replacement = dir.path().join("f.txt.new");
        std::fs::write(&replacement, "replaced").unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        let after = stamp(&path).unwrap();
        assert_eq!(before.size, after.size);
        assert_ne!(before.identity, after.identity);
        assert_ne!(before.signature, after.signature);
    }
}
