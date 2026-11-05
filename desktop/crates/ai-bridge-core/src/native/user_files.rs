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

#[cfg(test)]
mod tests {
    use super::*;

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
