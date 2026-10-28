//! The Windows registry, read through the Win32 API.
//!
//! Replaces the `reg query` child processes of `resolveWindows.ts`. Node shelled out to avoid a
//! native module; a Rust program can call `advapi32` directly, which is cheaper by three orders of
//! magnitude. The JetBrains version-combination probe alone is about 180 keys per product, 16
//! products, on every `GET_AVAILABLE_EDITORS`.
//!
//! Keys are addressed the way `reg query` spells them, `HKCU\SOFTWARE\...` or `HKLM\SOFTWARE\...`,
//! so the detection logic and its tests read like the original. Only string values are read
//! (`REG_SZ`, `REG_EXPAND_SZ` as stored, unexpanded, as `reg query` prints them), and only the
//! four an uninstall entry is identified by. Off Windows the registry is simply empty.

use std::collections::HashMap;

/// The values of an uninstall entry the detection looks at.
pub const UNINSTALL_VALUE_NAMES: [&str; 4] =
    ["DisplayName", "Publisher", "InstallLocation", "DisplayIcon"];

/// The string values of the key `full_key` named in [`UNINSTALL_VALUE_NAMES`], or `None` when the
/// key does not exist (or cannot be read).
pub fn read_values(full_key: &str) -> Option<HashMap<String, String>> {
    imp::read_values(full_key)
}

/// The full paths of the immediate subkeys of `full_key` (empty when it does not exist).
pub fn enum_subkeys(full_key: &str) -> Vec<String> {
    imp::enum_subkeys(full_key)
}

#[cfg(windows)]
mod imp {
    use super::UNINSTALL_VALUE_NAMES;
    use std::collections::HashMap;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    const ERROR_SUCCESS: u32 = 0;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|&u| u == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    /// An open key, closed on drop.
    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by RegOpenKeyExW and is closed exactly once.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn open(full_key: &str) -> Option<Key> {
        let (hive, sub_key) = full_key.split_once('\\')?;
        let root = match hive {
            "HKCU" => HKEY_CURRENT_USER,
            "HKLM" => HKEY_LOCAL_MACHINE,
            _ => return None,
        };
        let sub_key = wide(sub_key);
        let mut handle: HKEY = null_mut();
        // SAFETY: `sub_key` is NUL-terminated and outlives the call; `handle` is a valid out
        // pointer.
        let status = unsafe { RegOpenKeyExW(root, sub_key.as_ptr(), 0, KEY_READ, &mut handle) };
        (status == ERROR_SUCCESS).then_some(Key(handle))
    }

    fn read_string(key: &Key, name: &str) -> Option<String> {
        let name = wide(name);
        let mut kind: REG_VALUE_TYPE = 0;
        let mut bytes: u32 = 0;
        // SAFETY: a size query: no data pointer, `bytes` receives the size in bytes.
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                null(),
                &mut kind,
                null_mut(),
                &mut bytes,
            )
        };
        if status != ERROR_SUCCESS || !(kind == REG_SZ || kind == REG_EXPAND_SZ) {
            return None;
        }
        // One unit of slack so a value stored without its terminating NUL still ends in one.
        let mut buffer = vec![0u16; bytes as usize / 2 + 1];
        let mut capacity = (buffer.len() * 2) as u32;
        // SAFETY: `buffer` holds `capacity` bytes.
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                null(),
                &mut kind,
                buffer.as_mut_ptr().cast::<u8>(),
                &mut capacity,
            )
        };
        (status == ERROR_SUCCESS).then(|| from_wide(&buffer))
    }

    pub fn read_values(full_key: &str) -> Option<HashMap<String, String>> {
        let key = open(full_key)?;
        Some(
            UNINSTALL_VALUE_NAMES
                .iter()
                .filter_map(|name| Some(((*name).to_owned(), read_string(&key, name)?)))
                .collect(),
        )
    }

    pub fn enum_subkeys(full_key: &str) -> Vec<String> {
        let Some(key) = open(full_key) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for index in 0u32.. {
            // A key name is at most 255 characters.
            let mut buffer = [0u16; 256];
            let mut length = buffer.len() as u32;
            // SAFETY: `buffer` holds `length` units; the optional out parameters are null.
            let status = unsafe {
                RegEnumKeyExW(
                    key.0,
                    index,
                    buffer.as_mut_ptr(),
                    &mut length,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break; // ERROR_NO_MORE_ITEMS, or a key we cannot read
            }
            names.push(format!(
                "{full_key}\\{}",
                from_wide(&buffer[..length as usize])
            ));
        }
        names
    }
}

#[cfg(not(windows))]
mod imp {
    use std::collections::HashMap;

    pub fn read_values(_full_key: &str) -> Option<HashMap<String, String>> {
        None
    }

    pub fn enum_subkeys(_full_key: &str) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reads_a_value_that_every_windows_has() {
        // The uninstall list of the machine always has subkeys; the Windows version key always
        // has `ProductName`... which is not one of ours, so check the enumeration and the open.
        let parent = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
        let children = enum_subkeys(parent);
        assert!(children
            .iter()
            .all(|c| c.starts_with(&format!("{parent}\\"))));
        for child in children.iter().take(5) {
            let values = read_values(child).expect("a listed key opens");
            assert!(values
                .keys()
                .all(|k| UNINSTALL_VALUE_NAMES.contains(&k.as_str())));
        }
    }

    #[test]
    fn a_missing_key_reads_as_none_and_enumerates_as_empty() {
        let missing = "HKCU\\SOFTWARE\\AiBridgeTests\\definitely-not-there";
        assert_eq!(read_values(missing), None);
        assert!(enum_subkeys(missing).is_empty());
        assert_eq!(read_values("HKXX\\whatever"), None);
        assert_eq!(read_values("no-backslash"), None);
    }
}
