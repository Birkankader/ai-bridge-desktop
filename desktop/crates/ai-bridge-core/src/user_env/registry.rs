//! The Windows user environment, read and written in the registry through the Win32 API.
//!
//! Ports the native helper `backend/native/win-job/src/user_env.rs` (`ai-bridge-job --user-env`) and
//! the PowerShell script it stands in for (`SCRIPT` of `backend/src/core/features/windows-user-env.ts`).
//! The helper existed so that a chat launch did not wait for a PowerShell start; in the desktop app
//! the host itself is native, so the helper and its stdin/base64 protocol are gone and the same
//! operations are plain calls.
//!
//! Contract kept from the helper:
//!
//! * a write puts the value in `HKCU\Environment` as `REG_SZ`, or deletes the variable when the value
//!   is empty, as `[Environment]::SetEnvironmentVariable(key, value, 'User')` does, and then running
//!   programs are told with `WM_SETTINGCHANGE "Environment"`;
//! * a read gives each key from the user and the machine environment as `GetEnvironmentVariable`
//!   does: `REG_EXPAND_SZ` expanded, a value of another type as unset, a missing key as holding no
//!   variables;
//! * nothing that could hold a value is ever logged or put in an error.
//!
//! One deliberate difference, the helper's: the broadcast skips hung windows (`SMTO_ABORTIFHUNG`)
//! where .NET waits a second on each.

use super::store::{Snapshot, UserEnvError, UserEnvStore, Values, CONNECTION_ENV_KEYS};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

/// A registry key that holds environment variables.
#[derive(Debug, Clone)]
pub struct Location {
    /// A predefined root (`HKEY_CURRENT_USER`, ...) as the number it is, so a location can be
    /// shared between threads.
    root: usize,
    path: String,
}

impl Location {
    /// `HKCU\Environment`
    pub fn user() -> Self {
        Self {
            root: HKEY_CURRENT_USER as usize,
            path: "Environment".to_owned(),
        }
    }

    /// `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment`
    pub fn machine() -> Self {
        Self {
            root: HKEY_LOCAL_MACHINE as usize,
            path: r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment".to_owned(),
        }
    }

    /// A key under `HKCU`, for the explicit scratch-key test (see the tests).
    #[cfg(test)]
    fn current_user(path: &str) -> Self {
        Self {
            root: HKEY_CURRENT_USER as usize,
            path: path.to_owned(),
        }
    }
}

/// The registry-backed [`UserEnvStore`].
pub struct WindowsRegistry {
    user: Location,
    machine: Location,
    /// Whether a write tells the running programs. A scratch location must not.
    broadcast: bool,
}

impl WindowsRegistry {
    /// The real user and machine environments.
    pub fn system() -> Self {
        Self {
            user: Location::user(),
            machine: Location::machine(),
            broadcast: true,
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An open key, closed on drop.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a handle RegOpenKeyExW opened, closed exactly once.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

impl Key {
    /// `None` when the key does not exist: it then holds no variables.
    fn open(location: &Location, access: u32) -> Result<Option<Key>, UserEnvError> {
        let path = wide(&location.path);
        let mut key: HKEY = null_mut();
        // SAFETY: `path` is NUL-terminated and outlives the call; `key` is a valid out pointer.
        let status =
            unsafe { RegOpenKeyExW(location.root as HKEY, path.as_ptr(), 0, access, &mut key) };
        match status {
            ERROR_SUCCESS => Ok(Some(Key(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            _ => Err(UserEnvError),
        }
    }

    /// The value as `GetEnvironmentVariable` gives it, `None` when it is not a string value.
    fn read(&self, name: &str) -> Result<Option<String>, UserEnvError> {
        let name = wide(name);
        let mut buffer = vec![0u16; 256];
        loop {
            let mut kind: REG_VALUE_TYPE = 0;
            let mut size = (buffer.len() * 2) as u32;
            // SAFETY: `size` is the byte length of `buffer`, which the call fills.
            let status = unsafe {
                RegQueryValueExW(
                    self.0,
                    name.as_ptr(),
                    null(),
                    &mut kind,
                    buffer.as_mut_ptr().cast::<u8>(),
                    &mut size,
                )
            };
            match status {
                ERROR_SUCCESS => {}
                ERROR_FILE_NOT_FOUND => return Ok(None),
                // Grown since the last try, or larger than the first guess.
                ERROR_MORE_DATA => {
                    buffer.resize(size as usize / 2 + 1, 0);
                    continue;
                }
                _ => return Err(UserEnvError),
            }
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                return Ok(None);
            }
            // The stored terminator is optional, so the end is the first NUL or the size.
            let units = &buffer[..(size as usize / 2).min(buffer.len())];
            let end = units
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(units.len());
            let units = &units[..end];
            return if kind == REG_EXPAND_SZ {
                expand(units).map(Some)
            } else {
                Ok(Some(String::from_utf16_lossy(units)))
            };
        }
    }
}

/// `%VARIABLES%` replaced from this process's environment, as .NET expands them in the PowerShell
/// the Node backend started.
fn expand(units: &[u16]) -> Result<String, UserEnvError> {
    let source: Vec<u16> = units.iter().copied().chain(std::iter::once(0)).collect();
    let mut size = source.len() as u32 + 256;
    loop {
        let mut out = vec![0u16; size as usize];
        // SAFETY: `source` is NUL-terminated; `out` holds `size` units.
        let needed = unsafe { ExpandEnvironmentStringsW(source.as_ptr(), out.as_mut_ptr(), size) };
        if needed == 0 {
            return Err(UserEnvError);
        }
        if needed <= size {
            out.truncate(needed as usize - 1);
            return Ok(String::from_utf16_lossy(&out));
        }
        size = needed;
    }
}

fn write_value(location: &Location, name: &str, value: &str) -> Result<(), UserEnvError> {
    let key = Key::open(location, KEY_SET_VALUE)?.ok_or(UserEnvError)?;
    let name = wide(name);
    let status = if value.is_empty() {
        // SAFETY: `name` is NUL-terminated and outlives the call.
        match unsafe { RegDeleteValueW(key.0, name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            status => status,
        }
    } else {
        let data = wide(value);
        // SAFETY: `data` is the value with its terminator, and the size is its byte length.
        unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr().cast::<u8>(),
                (data.len() * 2) as u32,
            )
        }
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(UserEnvError)
    }
}

fn read_group(location: &Location) -> Result<Values, UserEnvError> {
    let key = Key::open(location, KEY_QUERY_VALUE)?;
    let mut values: Values = Default::default();
    if let Some(key) = key {
        for (slot, name) in values.iter_mut().zip(CONNECTION_ENV_KEYS) {
            *slot = key.read(name)?;
        }
    }
    Ok(values)
}

/// Tells Explorer and every other running program to reload the environment, so the next terminal
/// opened from them sees the change. Best effort, as in .NET.
fn broadcast_environment_change() {
    let environment = wide("Environment");
    let mut result = 0usize;
    // SAFETY: `environment` is NUL-terminated and outlives the call (the message is synchronous);
    // for WM_SETTINGCHANGE `lparam` is a pointer to that string.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            environment.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            &mut result,
        );
    }
}

impl UserEnvStore for WindowsRegistry {
    fn read(&self) -> Result<Snapshot, UserEnvError> {
        Ok(Snapshot {
            values: read_group(&self.user)?,
            machine: read_group(&self.machine)?,
        })
    }

    fn write(&self, key: &str, value: &str) -> Result<(), UserEnvError> {
        // The same refusals as the helper: only the managed names, and a value .NET would take.
        if !CONNECTION_ENV_KEYS.contains(&key)
            || value.contains('\0')
            || super::store::utf16_len(value) >= 32767
        {
            return Err(UserEnvError);
        }
        write_value(&self.user, key, value)
    }

    fn broadcast_change(&self) {
        if self.broadcast {
            broadcast_environment_change();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteTreeW, KEY_ALL_ACCESS, REG_DWORD, REG_OPTION_NON_VOLATILE,
    };

    // Only READS of the real registry run by default: values every Windows has. The test that
    // writes uses a scratch key and is `#[ignore]`d.

    #[test]
    fn reads_the_real_machine_environment() {
        let machine = Key::open(&Location::machine(), KEY_QUERY_VALUE)
            .unwrap()
            .expect("the machine environment key exists");
        assert_eq!(machine.read("OS").unwrap().as_deref(), Some("Windows_NT"));
        // REG_EXPAND_SZ: no %VARIABLE% is left in what comes back.
        let comspec = machine.read("ComSpec").unwrap().expect("ComSpec is set");
        assert!(
            comspec.to_lowercase().ends_with(r"\system32\cmd.exe") && !comspec.contains('%'),
            "{comspec}"
        );
        assert_eq!(machine.read("DefinitelyNotAVariable4711").unwrap(), None);
    }

    #[test]
    fn a_snapshot_of_the_real_environment_succeeds_and_names_no_value_here() {
        // The values are whatever this user has; only the shape is checked.
        let snapshot = WindowsRegistry::system().read().expect("a snapshot");
        assert_eq!(snapshot.values.len(), 3);
        assert_eq!(snapshot.machine.len(), 3);
    }

    #[test]
    fn a_key_that_does_not_exist_holds_no_variables() {
        let missing = Location::current_user(r"Software\ai-bridge-core-test-missing-key");
        assert_eq!(read_group(&missing).unwrap(), Values::default());
    }

    #[test]
    fn a_write_refuses_what_the_helper_refused() {
        let registry = WindowsRegistry {
            user: Location::current_user(r"Software\ai-bridge-core-test-never-created"),
            machine: Location::machine(),
            broadcast: false,
        };
        // Refused before the registry is reached, so the missing key is not what fails it.
        assert!(registry.write("PATH", "x").is_err());
        assert!(registry.write("ANTHROPIC_MODEL", "a\0b").is_err());
        assert!(registry
            .write("ANTHROPIC_MODEL", &"x".repeat(32767))
            .is_err());
    }

    /// A throwaway HKCU key standing in for HKCU\Environment, deleted with everything in it.
    struct Scratch(String);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = format!(
                r"Software\ai-bridge-core-test-{}-{name}",
                std::process::id()
            );
            let mut key: HKEY = null_mut();
            // SAFETY: plain registry calls on NUL-terminated buffers.
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(&path).as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_ALL_ACCESS,
                    null(),
                    &mut key,
                    null_mut(),
                )
            };
            assert_eq!(status, ERROR_SUCCESS, "scratch key created");
            // SAFETY: the handle was just opened.
            unsafe { RegCloseKey(key) };
            Scratch(path)
        }

        fn location(&self) -> Location {
            Location::current_user(&self.0)
        }

        fn set_raw(&self, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
            let key = Key::open(&self.location(), KEY_SET_VALUE).unwrap().unwrap();
            // SAFETY: `data` outlives the call and the size is its length.
            let status = unsafe {
                RegSetValueExW(
                    key.0,
                    wide(name).as_ptr(),
                    0,
                    kind,
                    data.as_ptr(),
                    data.len() as u32,
                )
            };
            assert_eq!(status, ERROR_SUCCESS);
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            // SAFETY: deletes the key this test created, and nothing else.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&self.0).as_ptr()) };
        }
    }

    fn utf16_bytes(value: &str) -> Vec<u8> {
        wide(value)
            .iter()
            .flat_map(|unit| unit.to_le_bytes())
            .collect()
    }

    /// WRITES to the registry: a scratch key `HKCU\Software\ai-bridge-core-test-<pid>-<name>`,
    /// removed afterwards. Never run by `desktop-test`; run it by hand with
    /// `cargo test -p ai-bridge-core --lib user_env::registry -- --ignored` to check the write path
    /// against a real registry.
    #[test]
    #[ignore = "writes a scratch key under HKCU\\Software"]
    fn scratch_key_writes_reads_and_deletes_like_set_environment_variable() {
        let scratch = Scratch::new("write");
        let registry = WindowsRegistry {
            user: scratch.location(),
            machine: scratch.location(),
            broadcast: false,
        };
        let value = "fixture \u{e7} \u{1F600} %PATH% \"quoted\" $() ` & |";
        registry.write("ANTHROPIC_MODEL", value).unwrap();
        assert_eq!(registry.read().unwrap().values[2].as_deref(), Some(value));
        // Empty deletes, and deleting what is not there is no error.
        registry.write("ANTHROPIC_MODEL", "").unwrap();
        assert_eq!(registry.read().unwrap().values[2], None);
        registry.write("ANTHROPIC_MODEL", "").unwrap();

        // Types: REG_EXPAND_SZ expands, another type reads as unset, an unterminated string ends
        // at its size, and a value longer than the first buffer is read whole.
        scratch.set_raw(
            "ANTHROPIC_BASE_URL",
            REG_EXPAND_SZ,
            &utf16_bytes(r"%SystemRoot%\x"),
        );
        scratch.set_raw("ANTHROPIC_AUTH_TOKEN", REG_DWORD, &7u32.to_le_bytes());
        let key = Key::open(&scratch.location(), KEY_QUERY_VALUE)
            .unwrap()
            .unwrap();
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            key.read("ANTHROPIC_BASE_URL").unwrap(),
            Some(format!(r"{root}\x"))
        );
        assert_eq!(key.read("ANTHROPIC_AUTH_TOKEN").unwrap(), None);
        scratch.set_raw("BARE", REG_SZ, &utf16_bytes("bare")[..8]);
        assert_eq!(key.read("BARE").unwrap().as_deref(), Some("bare"));
        let long = "x".repeat(32766);
        registry.write("ANTHROPIC_MODEL", &long).unwrap();
        assert_eq!(
            registry.read().unwrap().values[2].as_deref(),
            Some(long.as_str())
        );
    }
}
