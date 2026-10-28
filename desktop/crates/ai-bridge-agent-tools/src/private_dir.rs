//! Folders only the user can enter.
//!
//! Node's `mkdtemp` made a temp folder readable by its owner alone. `create_dir_all` makes one
//! with the umask's mode (0755), so another account on a shared machine could read the
//! screenshots and the browser profile (cookies, local storage) kept in it.

use std::io;
use std::path::Path;

/// Create `path` and the folders above it that are missing; the folders this creates are
/// readable, writable and searchable by the owner alone (0700) where the system has modes. Like
/// `create_dir_all`, it is not an error for the folder to exist.
pub fn create_private_dir_all(path: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_the_folder_and_its_parents_and_accepts_one_that_exists() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("a").join("b");
        create_private_dir_all(&folder).unwrap();
        assert!(folder.is_dir());
        create_private_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_is_the_owners_alone() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("profile");
        create_private_dir_all(&folder).unwrap();
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{mode:o}");
    }
}
