//! One process writes one journal. A run appends through one handle and `Store::open` may cut a torn
//! last line, so a second process on the same chat would write conflicting sequence numbers or cut a
//! line that is still being written. The app and a headless run (`ai-bridge-agent-tools run`) can both
//! reach `~/.ai-bridge`, so the rule has to hold between processes.
//!
//! `journal.lock` next to the journal is held open with an operating system lock for as long as a
//! writer exists. The system lets go of it when the process dies, so a crash never leaves a chat locked
//! and the file's presence means nothing. Inside one process `Store::shared` gives every writer of a
//! chat the same journal handle; the holds share the one lock, so a `Store::hold` that a headless run
//! keeps across its opens counts with the handle.
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub(super) const BUSY: &str = "Another AI Bridge process is running this chat. Wait for it to finish or stop it, then try again.";

static HELD: LazyLock<Mutex<HashMap<PathBuf, (File, usize)>>> = LazyLock::new(Mutex::default);

/// While this exists, this process is the only one that may write the chat's journal.
#[derive(Debug)]
pub struct WriterHold {
    path: PathBuf,
}

/// How long a lock that looks held is tried again before the chat counts as busy. A lock this process
/// just let go of can still look held for a moment: on Unix a child that another thread is starting
/// carries a copy of the descriptor until it runs its program, and on Windows a scanner may have the
/// file open. A real other process holds it for as long as it runs, so a short wait changes nothing
/// for it.
const BUSY_WAIT: Duration = Duration::from_secs(2);
const BUSY_RETRY: Duration = Duration::from_millis(10);

impl WriterHold {
    pub(super) fn acquire(dir: &Path) -> Result<Self, String> {
        let path = dir.join("journal.lock");
        let deadline = Instant::now() + BUSY_WAIT;
        loop {
            // The file is opened and closed under this lock, so a handle going away can never be taken
            // for another process holding it.
            let mut held = HELD.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((_, count)) = held.get_mut(&path) {
                *count += 1;
                return Ok(Self { path });
            }
            match open_exclusive(&path) {
                Ok(file) => {
                    held.insert(path.clone(), (file, 1));
                    return Ok(Self { path });
                }
                Err(error) if error == BUSY && Instant::now() < deadline => {
                    drop(held);
                    std::thread::sleep(BUSY_RETRY);
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for WriterHold {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, count)) = held.get_mut(&self.path) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.path);
            }
        }
    }
}

/// Deleting stays possible, as it does for the journal: a chat's folder is removed whole, and the
/// delete path asks for the lock first.
#[cfg(windows)]
fn open_exclusive(path: &Path) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(FILE_SHARE_DELETE)
        .open(path)
        .map_err(|error| match error.raw_os_error() {
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => BUSY.to_owned(),
            _ => "Could not open native journal.".to_owned(),
        })
}

#[cfg(unix)]
fn open_exclusive(path: &Path) -> Result<File, String> {
    use std::os::fd::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| "Could not open native journal.".to_owned())?;
    // SAFETY: `flock` only reads the descriptor, which `file` keeps open for the call.
    let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if locked == 0 {
        return Ok(file);
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::WouldBlock {
        Err(BUSY.to_owned())
    } else {
        Err("Could not open native journal.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second file handle stands in for the other process: the lock is on the file, not the handle.
    #[test]
    fn a_held_chat_is_refused_to_anyone_else_and_free_when_the_last_hold_ends() {
        let dir = tempfile::tempdir().unwrap();
        let first = WriterHold::acquire(dir.path()).unwrap();
        let second = WriterHold::acquire(dir.path()).unwrap();
        assert_eq!(
            open_exclusive(&dir.path().join("journal.lock")).unwrap_err(),
            BUSY
        );
        drop(first);
        assert_eq!(
            open_exclusive(&dir.path().join("journal.lock")).unwrap_err(),
            BUSY
        );
        drop(second);
        drop(open_exclusive(&dir.path().join("journal.lock")).unwrap());
    }

    /// A lock that looks held only for a moment, as one a starting child still carries, is waited for.
    #[test]
    fn a_lock_let_go_of_in_a_moment_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let other = open_exclusive(&dir.path().join("journal.lock")).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(other);
        });
        let hold = WriterHold::acquire(dir.path()).unwrap();
        release.join().unwrap();
        drop(hold);
    }

    #[test]
    fn the_folder_of_a_held_chat_can_still_be_removed() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("chat");
        std::fs::create_dir(&dir).unwrap();
        let hold = WriterHold::acquire(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!dir.exists());
        drop(hold);
    }
}
