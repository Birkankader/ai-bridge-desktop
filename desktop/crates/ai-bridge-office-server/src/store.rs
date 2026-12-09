//! `office.json` on disk: read once at start, written whole and atomically afterwards.
//!
//! A file that exists but cannot be read stops the start: starting empty would write over the
//! office's history at the first save, and the person running the server must decide what to do.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::state::State;

/// The one data file, in the data folder.
pub const FILE_NAME: &str = "office.json";

/// The path of `office.json` in `data`.
pub fn file_path(data: &Path) -> PathBuf {
    data.join(FILE_NAME)
}

/// Makes the data folder and reads `office.json` in it; a missing file is an empty office. The error
/// names the file and says why it was not used.
pub fn load(data: &Path) -> Result<State, String> {
    fs::create_dir_all(data)
        .map_err(|e| format!("cannot make the data folder {}: {e}", data.display()))?;
    let path = file_path(data);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(State::default()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    State::from_file(&bytes).map_err(|reason| {
        format!(
            "{} cannot be used ({reason}). It was left as it is; move it away to start empty.",
            path.display()
        )
    })
}

/// Writes `bytes` to `path` through a temporary file in the same folder and a rename, so a crash
/// leaves either the old file or the new one, never half of one. `rename` replaces an existing file
/// on Windows too.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    // A virus scanner can hold the old file for a moment on Windows; a few short tries ride it out.
    let mut tries = 0;
    loop {
        match fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(e) if tries < 4 && e.kind() == io::ErrorKind::PermissionDenied => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                let _ = fs::remove_file(&temp);
                return Err(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_an_empty_office_and_the_folder_is_made() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("nested").join("office-data");
        let state = load(&data).unwrap();
        assert_eq!(state.people_count(), 0);
        assert!(data.is_dir());
    }

    #[test]
    fn a_written_file_is_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::default();
        state.ensure_snapshot(jiff::civil::Date::new(2026, 12, 8).unwrap(), 5);
        write_atomically(&file_path(dir.path()), &state.to_file()).unwrap();
        // A second write replaces the first.
        write_atomically(&file_path(dir.path()), &state.to_file()).unwrap();
        let read = load(dir.path()).unwrap();
        assert_eq!(read.snapshot(), state.snapshot());
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(leftovers, [std::ffi::OsString::from(FILE_NAME)]);
    }

    #[test]
    fn a_file_that_cannot_be_read_stops_the_start_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = file_path(dir.path());
        fs::write(&path, b"{ not json").unwrap();
        let error = load(dir.path()).unwrap_err();
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert_eq!(fs::read(&path).unwrap(), b"{ not json");

        fs::write(&path, br#"{"schemaVersion":7}"#).unwrap();
        let error = load(dir.path()).unwrap_err();
        assert!(error.contains("schemaVersion 7"), "{error}");
    }
}
