//! Reading a file the user installed somewhere under `~/.ai-bridge`.
//!
//! These files are the user's own instructions, not project content: they are read only from the
//! app's data directory, one regular file at a time, and never through a link.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The file's text, and whether it was longer than `limit` bytes.
pub fn read_bounded(path: &Path, limit: usize) -> Result<(String, bool), String> {
    let (bytes, oversized) = read_bounded_bytes(path, limit)?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok((text, oversized)),
        Err(_) => Err("not_utf8".into()),
    }
}

/// The file's first `limit` bytes, and whether it was longer: one regular file, never a link.
pub fn read_bounded_bytes(path: &Path, limit: usize) -> Result<(Vec<u8>, bool), String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "unreadable".to_owned())?;
    if metadata.file_type().is_symlink() {
        return Err("symlink".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("symlink".into());
        }
    }
    if !metadata.is_file() {
        return Err("unreadable".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take((limit + 1) as u64).read_to_end(&mut bytes))
        .map_err(|_| "unreadable".to_owned())?;
    let oversized = bytes.len() > limit;
    if oversized {
        bytes.truncate(limit);
    }
    Ok((bytes, oversized))
}

/// A link, a junction or another reparse point: never followed, never written through.
pub fn is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

/// Replace or create `path` with `bytes` in one step: a temporary file beside it (its name starts
/// with a dot, which no agent, skill or bundled file name may, so no listing ever shows it), synced,
/// then renamed over the target. Mode 0600 on Unix, like the app's other files of the user's.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let folder = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no folder"))?;
    let temp = folder.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_atomic_write_replaces_the_file_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.md");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(write_atomic(&dir.path().join("missing").join("a.md"), b"x").is_err());
    }

    #[test]
    fn a_file_is_read_up_to_its_limit_and_links_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.md");
        std::fs::write(&path, "hello").unwrap();
        assert_eq!(
            read_bounded(&path, 64).unwrap(),
            ("hello".to_owned(), false)
        );
        assert_eq!(read_bounded(&path, 3).unwrap(), ("hel".to_owned(), true));
        assert_eq!(
            read_bounded(&dir.path().join("missing.md"), 64).unwrap_err(),
            "unreadable"
        );
        assert_eq!(read_bounded(dir.path(), 64).unwrap_err(), "unreadable");
        std::fs::write(dir.path().join("binary"), [0xff, 0xfe]).unwrap();
        assert_eq!(
            read_bounded(&dir.path().join("binary"), 64).unwrap_err(),
            "not_utf8"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&path, dir.path().join("link.md")).unwrap();
            assert_eq!(
                read_bounded(&dir.path().join("link.md"), 64).unwrap_err(),
                "symlink"
            );
        }
    }
}
