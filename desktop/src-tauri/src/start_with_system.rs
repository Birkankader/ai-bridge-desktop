//! Starting with Windows: an entry of the user's own `Run` key, which Settings' switch writes and
//! takes away. Its name is the product's, which the uninstaller also removes. An entry the user turned
//! off in the Task Manager counts as off.

use ai_bridge_core::host::{HostError, HostResult};
use std::path::Path;

/// The start came from Windows and not from the user: the windows open minimized.
pub const QUIET: &str = "--minimized";

pub fn is_quiet() -> bool {
    std::env::args().any(|argument| argument == QUIET)
}

fn command(program: &Path) -> String {
    format!("\"{}\" {QUIET}", program.display())
}

#[cfg(windows)]
mod entry {
    use super::*;
    use std::io;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::{RegKey, RegValue};

    const NAME: &str = "AI Bridge";
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// What the Task Manager keeps: an odd first byte is an entry the user turned off.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn failed(error: io::Error) -> HostError {
        HostError::Failed(error.to_string())
    }

    /// The value, or none when it or its key is not there.
    fn found<T>(read: io::Result<T>) -> HostResult<Option<T>> {
        match read {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    pub fn is_on(program: &Path) -> HostResult<bool> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let run = found(
            user.open_subkey_with_flags(RUN, KEY_READ)
                .and_then(|key| key.get_value::<String, _>(NAME)),
        )?;
        let approved: Option<RegValue> = found(
            user.open_subkey_with_flags(APPROVED, KEY_READ)
                .and_then(|key| key.get_raw_value(NAME)),
        )?;
        let turned_off = approved.is_some_and(|v| v.bytes.first().is_some_and(|b| b % 2 == 1));
        Ok(run.is_some_and(|run| run == command(program)) && !turned_off)
    }

    pub fn set(program: &Path, on: bool) -> HostResult<()> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (run, _) = user
            .create_subkey_with_flags(RUN, KEY_WRITE)
            .map_err(failed)?;
        if on {
            run.set_value(NAME, &command(program)).map_err(failed)?;
        } else {
            found(run.delete_value(NAME))?;
        }
        // The switch was used last, so it counts and not the Task Manager's.
        found(
            user.open_subkey_with_flags(APPROVED, KEY_WRITE)
                .and_then(|key| key.delete_value(NAME)),
        )?;
        Ok(())
    }
}

#[cfg(windows)]
pub fn state() -> HostResult<Option<bool>> {
    entry::is_on(&program()?).map(Some)
}

#[cfg(windows)]
pub fn set(on: bool) -> HostResult<()> {
    entry::set(&program()?, on)
}

#[cfg(windows)]
fn program() -> HostResult<std::path::PathBuf> {
    std::env::current_exe().map_err(|error| HostError::Failed(error.to_string()))
}

#[cfg(not(windows))]
pub fn state() -> HostResult<Option<bool>> {
    Ok(None)
}

#[cfg(not(windows))]
pub fn set(_on: bool) -> HostResult<()> {
    Err(HostError::Rejected(
        "Starting with the computer needs the Windows build.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_the_app_minimized_whatever_its_folder_is_called() {
        let program = Path::new(r"C:\Users\a b\AI Bridge\ai-bridge-desktop.exe");
        assert_eq!(
            command(program),
            r#""C:\Users\a b\AI Bridge\ai-bridge-desktop.exe" --minimized"#
        );
        // The uninstaller takes away the entry with the product's name.
        let config = include_str!("../tauri.conf.json");
        assert!(config.contains(r#""productName": "AI Bridge""#));
    }
}
