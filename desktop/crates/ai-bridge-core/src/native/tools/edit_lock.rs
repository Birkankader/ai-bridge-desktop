//! The final check of an edit and the replacement of its file, made one step between AI Bridge
//! processes. `files::lock` puts the writers of one path in this process in a line, but the app and a
//! console run (`aib`, `ai-bridge-agent-tools run`) are two processes that can both be editing one
//! file for two chats. Each prepares its edit from the version it read and checks that version is
//! still there before it replaces the file; without a lock both checks could pass before either
//! replacement, and the second would silently drop the first. Under this lock the second one finds
//! the first one's bytes and says its edit was prepared from an old version.
//!
//! The lock is an operating system lock on one of 256 empty files in `<data dir>/edit-locks/`
//! (`00.lock` … `ff.lock`), picked by the hash of the file's path, so the folder never grows and is
//! never cleaned. Two paths that fall into one file only wait for each other for the moment a check
//! and a rename take. The system lets go when the process ends, so a crash never leaves a file
//! locked and the lock files' presence means nothing. It is held only around the check and the
//! replacement, never across an await or an approval.
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::Path;
use std::time::{Duration, Instant};

/// The folder in the app's data directory.
pub(crate) const FOLDER: &str = "edit-locks";
/// How long a lock that another process holds is waited for. It is held for a check and a rename, so
/// this is only ever reached when something is badly wrong; the edit is then not made.
const WAIT: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_millis(5);

const BUSY: &str = "Another AI Bridge process kept this file locked for its own edit; this edit was not made. Read the file again before you try again.";

/// While this exists, no other AI Bridge process checks and replaces a file that falls into the same
/// lock file.
#[derive(Debug)]
pub(crate) struct EditLock {
    _file: File,
}

impl EditLock {
    /// Waits for the lock of `path` (a resolved path). `data_dir` is the app's data folder, the one
    /// place every AI Bridge process of the user shares; `None` only in a unit test, which uses the
    /// system's temporary folder instead.
    pub(crate) fn acquire(data_dir: Option<&Path>, path: &Path) -> Result<Self, String> {
        let folder = match data_dir {
            Some(data_dir) => data_dir.join(FOLDER),
            None => std::env::temp_dir().join("ai-bridge-edit-locks"),
        };
        std::fs::create_dir_all(&folder).map_err(|error| {
            format!("The edit lock could not be made ({error}); this edit was not made.")
        })?;
        let file = folder.join(bucket(path));
        let deadline = Instant::now() + WAIT;
        loop {
            match try_lock(&file) {
                Ok(Some(file)) => return Ok(Self { _file: file }),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(RETRY),
                Ok(None) => return Err(BUSY.into()),
                Err(error) => {
                    return Err(format!(
                        "The edit lock could not be opened ({error}); this edit was not made."
                    ))
                }
            }
        }
    }
}

/// The lock file of a path: the first byte of the hash of its text, compared without case on Windows
/// as the file system compares there.
fn bucket(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    };
    format!("{:02x}.lock", Sha256::digest(text.as_bytes())[0])
}

/// `Ok(None)` while another handle holds it. On Windows a handle that shares nothing is the lock: a
/// second open, from any process, fails with a sharing violation until it is closed.
#[cfg(windows)]
pub(crate) fn try_lock(path: &Path) -> std::io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// `Ok(None)` while another open file description holds it, in this process or another.
#[cfg(unix)]
pub(crate) fn try_lock(path: &Path) -> std::io::Result<Option<File>> {
    use std::os::fd::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // SAFETY: `flock` only reads the descriptor, which `file` keeps open for the call.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// Another handle stands in for the other process: on both systems the lock is on the open file,
    /// not on the process, so a second handle of this process waits as another process would.
    #[test]
    fn a_held_lock_keeps_every_other_handle_out_until_it_is_let_go() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("work").join("file.txt");
        let held = EditLock::acquire(Some(data.path()), &path).unwrap();
        let file = data.path().join(FOLDER).join(bucket(&path));
        assert!(try_lock(&file).unwrap().is_none());
        let taken = Arc::new(AtomicBool::new(false));
        let waiter = {
            let (data, path, taken) = (data.path().to_path_buf(), path.clone(), taken.clone());
            std::thread::spawn(move || {
                let lock = EditLock::acquire(Some(&data), &path).unwrap();
                taken.store(true, Ordering::SeqCst);
                drop(lock);
            })
        };
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            !taken.load(Ordering::SeqCst),
            "the lock was taken while held"
        );
        drop(held);
        waiter.join().unwrap();
        assert!(taken.load(Ordering::SeqCst));
        // Let go, it is free again, and the lock file stays.
        drop(try_lock(&file).unwrap().unwrap());
        assert!(file.exists());
    }

    #[test]
    fn one_path_always_falls_into_one_of_256_lock_files() {
        let path = Path::new("work").join("file.txt");
        assert_eq!(bucket(&path), bucket(&path));
        let name = bucket(&path);
        assert_eq!(name.len(), "00.lock".len());
        assert!(u8::from_str_radix(&name[..2], 16).is_ok());
        if cfg!(windows) {
            assert_eq!(
                bucket(Path::new("C:\\Work\\File.txt")),
                bucket(Path::new("c:\\work\\file.txt"))
            );
        }
    }
}
