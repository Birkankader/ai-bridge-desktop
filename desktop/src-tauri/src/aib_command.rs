//! The `aib` command where a terminal finds it (`Host::aib_command`, `install_aib_command`,
//! `uninstall_aib_command`), from Settings › Computer & remote access, like an editor's "Install the
//! command in PATH".
//!
//! * Windows: the installer puts the launcher in the install folder's `bin`, which holds nothing else,
//!   so putting that folder on the user's own PATH (`HKCU\Environment\Path`, the value's type kept)
//!   adds `aib` and no other program. Every other entry stays as it was. Windows is then told the
//!   environment changed, so terminals started from now on see it; the ones already open, and AI
//!   Bridge's own terminal panel, see it after they restart.
//! * Elsewhere: the link `~/.local/bin/aib` points at the helper next to the app, which runs `run`
//!   when it is started under that name. A file there that is not AI Bridge's is never replaced or
//!   removed. Whether `~/.local/bin` is on PATH is the user's shell profile's business; the state says
//!   when it is not.

use ai_bridge_core::host::{AibCommand, HostError, HostResult};
use std::path::{Path, PathBuf};

/// The helper program the launcher runs, next to the app.
#[cfg(not(windows))]
const HELPER: &str = "ai-bridge-agent-tools";

/// The folder the app was installed in: the launcher's `bin` (Windows) and the helper are under it.
/// Without the `\\?\` prefix Tauri's resource folder has on Windows: the folder is shown to the user,
/// written into PATH and the browser's native host registration, and pasted into a folder dialog.
pub fn app_folder(app: &tauri::AppHandle) -> HostResult<PathBuf> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        app.path()
            .resource_dir()
            .map(plain_path)
            .map_err(|error| HostError::Failed(error.to_string()))
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        std::env::current_exe()
            .ok()
            .and_then(|program| program.parent().map(Path::to_path_buf))
            .ok_or_else(|| HostError::Failed("Could not find where AI Bridge is installed.".into()))
    }
}

/// `path` in the form people and older programs read: `\\?\C:\x` becomes `C:\x` and
/// `\\?\UNC\server\share` becomes `\\server\share`. Any other path, a device path among them, stays as
/// it is.
#[cfg(any(windows, test))]
pub fn plain_path(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(plain_text) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    }
}

/// The text of [plain_path], or `None` when `text` has no prefix to drop.
#[cfg(any(windows, test))]
fn plain_text(text: &str) -> Option<String> {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{rest}"));
    }
    let rest = text.strip_prefix(r"\\?\")?;
    let drive = rest.as_bytes();
    (drive.len() >= 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':')
        .then(|| rest.to_owned())
}

/// One PATH entry names `folder`: case, quotes, a trailing separator, `/` against `\` and `%VARIABLE%`s
/// do not matter, as they do not to Windows.
#[cfg(any(windows, test))]
fn same_folder(entry: &str, folder: &str) -> bool {
    fn normal(text: &str) -> String {
        let text = text.trim().trim_matches('"');
        let text = expand(text);
        let text = plain_text(&text).unwrap_or(text).replace('/', "\\");
        text.trim_end_matches('\\').to_lowercase()
    }
    !entry.trim().is_empty() && normal(entry) == normal(folder)
}

/// `%NAME%` replaced by the variable of this process, as Windows expands a PATH entry. A name that is
/// not set stays as it is.
#[cfg(any(windows, test))]
fn expand(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        match std::env::var(name).ok().filter(|_| !name.is_empty()) {
            Some(value) => out.push_str(&value),
            None => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `path` with `folder` added at its end, or `None` when an entry already names it. Nothing else in
/// it changes, except that an entry naming `folder` in the `\\?\` form an older release wrote is
/// written again as `folder`.
#[cfg(any(windows, test))]
fn path_with(path: &str, folder: &str) -> Option<String> {
    let verbatim = |entry: &str| entry.trim().trim_matches('"').starts_with(r"\\?\");
    if path.split(';').any(|entry| same_folder(entry, folder)) {
        if !path
            .split(';')
            .any(|entry| same_folder(entry, folder) && verbatim(entry))
        {
            return None;
        }
        return Some(
            path.split(';')
                .map(|entry| {
                    if same_folder(entry, folder) && verbatim(entry) {
                        folder
                    } else {
                        entry
                    }
                })
                .collect::<Vec<_>>()
                .join(";"),
        );
    }
    Some(if path.is_empty() || path.ends_with(';') {
        format!("{path}{folder}")
    } else {
        format!("{path};{folder}")
    })
}

/// `path` without the entries that name `folder`, or `None` when none does. The others stay in order,
/// empty ones included.
#[cfg(any(windows, test))]
fn path_without(path: &str, folder: &str) -> Option<String> {
    let entries: Vec<&str> = path.split(';').collect();
    let kept: Vec<&str> = entries
        .iter()
        .copied()
        .filter(|entry| !same_folder(entry, folder))
        .collect();
    (kept.len() != entries.len()).then(|| kept.join(";"))
}

#[cfg(windows)]
mod registry {
    //! The user's own PATH value in the registry. `subkey` is `Environment` in the app; the tests give
    //! a scratch key of their own, so they never touch the real one.

    use std::io;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ,
    };

    pub(super) fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn os_error(status: u32) -> io::Error {
        io::Error::from_raw_os_error(status as i32)
    }

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the handle came from RegOpenKeyExW and is closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn open(subkey: &str, access: u32) -> io::Result<Key> {
        let name = wide(subkey);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: `name` is NUL-terminated and outlives the call; `key` is written on success only.
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, name.as_ptr(), 0, access, &mut key) };
        if status != ERROR_SUCCESS {
            return Err(os_error(status));
        }
        Ok(Key(key))
    }

    /// The text of `value` and its type (`REG_SZ` or `REG_EXPAND_SZ`); `None` when it is not there.
    /// A value of another type, or text that is not valid UTF-16, is an error: it is never rewritten.
    pub(super) fn read(subkey: &str, value: &str) -> io::Result<Option<(String, u32)>> {
        let key = match open(subkey, KEY_QUERY_VALUE) {
            Ok(key) => key,
            Err(error) if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => {
                return Ok(None)
            }
            Err(error) => return Err(error),
        };
        let name = wide(value);
        let mut buffer: Vec<u16> = vec![0; 512];
        loop {
            let mut kind = 0u32;
            let mut size = (buffer.len() * 2) as u32;
            // SAFETY: `buffer` holds `size` bytes; the call writes at most that many and sets `size`.
            let status = unsafe {
                RegQueryValueExW(
                    key.0,
                    name.as_ptr(),
                    std::ptr::null(),
                    &mut kind,
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if status == ERROR_MORE_DATA {
                buffer = vec![0; (size as usize).div_ceil(2) + 1];
                continue;
            }
            if status != ERROR_SUCCESS {
                return Err(os_error(status));
            }
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                return Err(io::Error::other("the value is not text"));
            }
            let mut text = &buffer[..(size as usize / 2).min(buffer.len())];
            while let [rest @ .., 0] = text {
                text = rest;
            }
            let text = String::from_utf16(text)
                .map_err(|_| io::Error::other("the value is not valid text"))?;
            return Ok(Some((text, kind)));
        }
    }

    /// Write `text` as `value`, of type `kind`.
    pub(super) fn write(subkey: &str, value: &str, text: &str, kind: u32) -> io::Result<()> {
        let key = open(subkey, KEY_SET_VALUE)?;
        let name = wide(value);
        let data = wide(text);
        // SAFETY: `data` is NUL-terminated UTF-16 of the length given in bytes.
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                kind,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(os_error(status));
        }
        Ok(())
    }

    /// Tell the running programs (Explorer above all, which starts the next terminal) that the
    /// environment changed. A program that does not answer within the timeout is skipped.
    pub(super) fn announce_environment() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
        };
        let what = wide("Environment");
        let mut result = 0usize;
        // SAFETY: `what` is NUL-terminated and outlives the call, which writes only `result`.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                what.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                5000,
                &mut result,
            )
        };
    }
}

#[cfg(windows)]
mod platform {
    use super::*;

    /// The user's own environment, which Windows reads for every program it starts.
    const ENVIRONMENT: &str = "Environment";
    const PATH: &str = "Path";

    fn bin(app_folder: &Path) -> PathBuf {
        app_folder.join("bin")
    }

    fn unreadable(error: std::io::Error) -> HostError {
        HostError::Failed(format!(
            "Could not read your PATH ({error}). It was left as it is."
        ))
    }

    fn unwritable(error: std::io::Error) -> HostError {
        HostError::Failed(format!("Could not change your PATH ({error})."))
    }

    pub(super) fn installed_in(subkey: &str, folder: &str) -> HostResult<bool> {
        let path = registry::read(subkey, PATH).map_err(unreadable)?;
        Ok(path.is_some_and(|(path, _)| path.split(';').any(|entry| same_folder(entry, folder))))
    }

    /// Add `folder` to the PATH under `subkey`; true when it changed. A PATH that is not there yet is
    /// made as `REG_EXPAND_SZ`, the type Windows gives its own.
    pub(super) fn add_to(subkey: &str, folder: &str) -> HostResult<bool> {
        let (path, kind) = registry::read(subkey, PATH)
            .map_err(unreadable)?
            .unwrap_or((
                String::new(),
                windows_sys::Win32::System::Registry::REG_EXPAND_SZ,
            ));
        let Some(path) = path_with(&path, folder) else {
            return Ok(false);
        };
        registry::write(subkey, PATH, &path, kind).map_err(unwritable)?;
        Ok(true)
    }

    /// Take `folder` off the PATH under `subkey`; true when it changed.
    pub(super) fn remove_from(subkey: &str, folder: &str) -> HostResult<bool> {
        let Some((path, kind)) = registry::read(subkey, PATH).map_err(unreadable)? else {
            return Ok(false);
        };
        let Some(path) = path_without(&path, folder) else {
            return Ok(false);
        };
        registry::write(subkey, PATH, &path, kind).map_err(unwritable)?;
        Ok(true)
    }

    pub fn state(app_folder: &Path) -> HostResult<AibCommand> {
        let folder = bin(app_folder);
        let available = folder.join("aib.exe").is_file();
        let location = folder.display().to_string();
        Ok(AibCommand {
            available,
            installed: available && installed_in(ENVIRONMENT, &location)?,
            location: Some(location),
            folder_missing_from_path: false,
        })
    }

    pub fn install(app_folder: &Path) -> HostResult<AibCommand> {
        let folder = bin(app_folder);
        let launcher = folder.join("aib.exe");
        if !launcher.is_file() {
            return Err(HostError::Rejected(format!(
                "{} is missing, so this install of AI Bridge has no aib command. Install the app again.",
                launcher.display()
            )));
        }
        if add_to(ENVIRONMENT, &folder.display().to_string())? {
            registry::announce_environment();
        }
        state(app_folder)
    }

    pub fn uninstall(app_folder: &Path) -> HostResult<AibCommand> {
        if remove_from(ENVIRONMENT, &bin(app_folder).display().to_string())? {
            registry::announce_environment();
        }
        state(app_folder)
    }

    /// At start: a PATH entry an older release wrote as `\\?\C:\...\bin` is written again in the plain
    /// form. Nothing is added when the folder is not on PATH.
    pub fn repair(app_folder: &Path) -> HostResult<()> {
        let folder = bin(app_folder).display().to_string();
        if installed_in(ENVIRONMENT, &folder)? && add_to(ENVIRONMENT, &folder)? {
            registry::announce_environment();
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    use std::io::ErrorKind;

    fn home() -> HostResult<PathBuf> {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                HostError::Failed("HOME is not set, so there is no ~/.local/bin.".into())
            })
    }

    fn link_in(home: &Path) -> PathBuf {
        home.join(".local").join("bin").join("aib")
    }

    /// A link AI Bridge made: it points at a helper of that name, this install's or an older one's.
    fn ours(target: &Path) -> bool {
        target.file_name().is_some_and(|name| name == HELPER)
    }

    fn on_path(folder: &Path) -> bool {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|entry| entry == folder))
    }

    fn foreign(link: &Path) -> HostError {
        HostError::Rejected(format!(
            "{} is not AI Bridge's, so it was left alone. Remove or rename it first.",
            link.display()
        ))
    }

    pub(super) fn state_in(app_folder: &Path, home: &Path) -> HostResult<AibCommand> {
        let helper = app_folder.join(HELPER);
        let link = link_in(home);
        let installed = std::fs::read_link(&link).is_ok_and(|target| target == helper);
        Ok(AibCommand {
            available: helper.is_file(),
            installed,
            folder_missing_from_path: link.parent().is_some_and(|folder| !on_path(folder)),
            location: Some(link.display().to_string()),
        })
    }

    pub(super) fn install_in(app_folder: &Path, home: &Path) -> HostResult<AibCommand> {
        let helper = app_folder.join(HELPER);
        if !helper.is_file() {
            return Err(HostError::Rejected(format!(
                "{} is missing, so this install of AI Bridge has no aib command.",
                helper.display()
            )));
        }
        let link = link_in(home);
        let failed = |error: std::io::Error| {
            HostError::Failed(format!("Could not write {}: {error}", link.display()))
        };
        match std::fs::read_link(&link) {
            Ok(target) if target == helper => return state_in(app_folder, home),
            Ok(target) if ours(&target) => std::fs::remove_file(&link).map_err(failed)?,
            Ok(_) => return Err(foreign(&link)),
            Err(_) if std::fs::symlink_metadata(&link).is_ok() => return Err(foreign(&link)),
            Err(_) => {}
        }
        if let Some(folder) = link.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        std::os::unix::fs::symlink(&helper, &link).map_err(failed)?;
        state_in(app_folder, home)
    }

    pub(super) fn uninstall_in(app_folder: &Path, home: &Path) -> HostResult<AibCommand> {
        let link = link_in(home);
        match std::fs::read_link(&link) {
            Ok(target) if ours(&target) => std::fs::remove_file(&link).map_err(|error| {
                HostError::Failed(format!("Could not remove {}: {error}", link.display()))
            })?,
            Ok(_) => return Err(foreign(&link)),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) if std::fs::symlink_metadata(&link).is_ok() => return Err(foreign(&link)),
            Err(_) => {}
        }
        state_in(app_folder, home)
    }

    pub fn state(app_folder: &Path) -> HostResult<AibCommand> {
        state_in(app_folder, &home()?)
    }

    pub fn install(app_folder: &Path) -> HostResult<AibCommand> {
        install_in(app_folder, &home()?)
    }

    pub fn uninstall(app_folder: &Path) -> HostResult<AibCommand> {
        uninstall_in(app_folder, &home()?)
    }
}

#[cfg(windows)]
pub use platform::repair;
pub use platform::{install, state, uninstall};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_added_once_and_nothing_else_changes() {
        let folder = r"C:\Users\me\AppData\Local\AI Bridge\bin";
        assert_eq!(path_with("", folder).as_deref(), Some(folder));
        assert_eq!(
            path_with(r"C:\a;C:\b", folder).unwrap(),
            format!(r"C:\a;C:\b;{folder}")
        );
        assert_eq!(
            path_with(r"C:\a;", folder).unwrap(),
            format!(r"C:\a;{folder}")
        );
        // Already there, written another way.
        for written in [
            folder.to_string(),
            folder.to_uppercase(),
            format!("{folder}\\"),
            format!("\"{folder}\""),
            folder.replace('\\', "/"),
        ] {
            assert_eq!(path_with(&format!(r"C:\a;{written};C:\b"), folder), None);
        }
    }

    #[test]
    fn the_long_path_prefix_is_dropped_and_an_old_entry_is_written_again() {
        assert_eq!(
            plain_path(PathBuf::from(r"\\?\C:\Users\me\AppData\Local\AI Bridge")),
            PathBuf::from(r"C:\Users\me\AppData\Local\AI Bridge")
        );
        assert_eq!(
            plain_path(PathBuf::from(r"\\?\UNC\server\share\AI Bridge")),
            PathBuf::from(r"\\server\share\AI Bridge")
        );
        for kept in [r"C:\AI Bridge", r"\\?\Volume{x}\AI Bridge", r"\\.\pipe\x"] {
            assert_eq!(plain_path(PathBuf::from(kept)), PathBuf::from(kept));
        }
        let folder = r"C:\AI Bridge\bin";
        let old = r"C:\a;\\?\C:\AI Bridge\bin;C:\b";
        assert!(same_folder(r"\\?\C:\AI Bridge\bin", folder));
        assert_eq!(
            path_with(old, folder).as_deref(),
            Some(r"C:\a;C:\AI Bridge\bin;C:\b")
        );
        assert_eq!(path_without(old, folder).as_deref(), Some(r"C:\a;C:\b"));
    }

    #[test]
    fn a_folder_is_taken_off_and_the_rest_stays_in_order() {
        let folder = r"C:\AI Bridge\bin";
        assert_eq!(path_without(r"C:\a;C:\b", folder), None);
        assert_eq!(
            path_without(&format!(r"C:\a;;{folder};C:\b;{folder}\"), folder).as_deref(),
            Some(r"C:\a;;C:\b")
        );
        assert_eq!(path_without(folder, folder).as_deref(), Some(""));
    }

    #[test]
    fn variables_in_an_entry_are_expanded_as_windows_does() {
        if let Ok(path) = std::env::var("PATH") {
            assert_eq!(expand(r"%PATH%\x"), format!(r"{path}\x"));
        }
        assert_eq!(
            expand("a%NO_SUCH_VARIABLE_AIB%b"),
            "a%NO_SUCH_VARIABLE_AIB%b"
        );
        assert_eq!(expand("50%"), "50%");
        assert_eq!(expand("%%"), "%%");
    }

    /// The registry code on a volatile scratch key of the test's own, removed at the end: the real
    /// PATH is never read or written here.
    #[cfg(windows)]
    #[test]
    fn the_path_value_keeps_its_type_and_the_other_entries() {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, HKEY, HKEY_CURRENT_USER, KEY_ALL_ACCESS,
            REG_EXPAND_SZ, REG_OPTION_VOLATILE, REG_SZ,
        };
        struct Scratch(String);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let name = registry::wide(&self.0);
                // SAFETY: deletes only the scratch key this test created.
                unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, name.as_ptr()) };
            }
        }
        let scratch = Scratch(format!(
            r"Software\AI Bridge test\aib-{}",
            uuid::Uuid::new_v4()
        ));
        let name = registry::wide(&scratch.0);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: creates a volatile key under the test's own name.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                name.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_VOLATILE,
                KEY_ALL_ACCESS,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, 0);
        // SAFETY: the handle RegCreateKeyExW gave, closed once.
        unsafe { RegCloseKey(key) };

        let folder = r"C:\AI Bridge\bin";
        // No PATH yet: it is made, as REG_EXPAND_SZ like Windows' own.
        assert!(!platform::installed_in(&scratch.0, folder).unwrap());
        assert!(platform::add_to(&scratch.0, folder).unwrap());
        assert_eq!(
            registry::read(&scratch.0, "Path").unwrap(),
            Some((folder.to_string(), REG_EXPAND_SZ))
        );
        assert!(platform::remove_from(&scratch.0, folder).unwrap());

        // A REG_SZ PATH with other entries keeps its type and its entries, in order.
        let before = r"%USERPROFILE%\tools;C:\Program Files\Ünïcode;";
        registry::write(&scratch.0, "Path", before, REG_SZ).unwrap();
        assert!(platform::add_to(&scratch.0, folder).unwrap());
        assert!(!platform::add_to(&scratch.0, folder).unwrap());
        assert!(platform::installed_in(&scratch.0, folder).unwrap());
        assert_eq!(
            registry::read(&scratch.0, "Path").unwrap(),
            Some((format!("{before}{folder}"), REG_SZ))
        );
        assert!(platform::remove_from(&scratch.0, folder).unwrap());
        assert!(!platform::remove_from(&scratch.0, folder).unwrap());
        assert_eq!(
            registry::read(&scratch.0, "Path").unwrap(),
            Some((before.trim_end_matches(';').to_string(), REG_SZ))
        );
    }

    /// The link is made, found, left alone when it is someone else's, and removed.
    #[cfg(unix)]
    #[test]
    fn the_link_is_ours_or_left_alone() {
        use platform::{install_in, state_in, uninstall_in};
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let app = tempfile::tempdir().unwrap();
        let app = app.path();
        std::fs::write(app.join(HELPER), b"").unwrap();
        let link = home.join(".local/bin/aib");

        assert!(!state_in(app, home).unwrap().installed);
        assert!(install_in(app, home).unwrap().installed);
        assert!(install_in(app, home).unwrap().installed);
        assert_eq!(std::fs::read_link(&link).unwrap(), app.join(HELPER));
        assert!(!uninstall_in(app, home).unwrap().installed);
        assert!(std::fs::symlink_metadata(&link).is_err());
        assert!(!uninstall_in(app, home).unwrap().installed);

        // A link of an older install is replaced; a file of someone else's never is.
        std::os::unix::fs::symlink("/old/place/ai-bridge-agent-tools", &link).unwrap();
        assert!(install_in(app, home).unwrap().installed);
        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, b"#!/bin/sh\n").unwrap();
        assert!(matches!(install_in(app, home), Err(HostError::Rejected(_))));
        assert!(matches!(
            uninstall_in(app, home),
            Err(HostError::Rejected(_))
        ));
        assert_eq!(std::fs::read(&link).unwrap(), b"#!/bin/sh\n");
    }
}
