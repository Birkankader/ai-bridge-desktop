//! Where a native provider credential really lives.
//!
//! Windows has a secret store the operating system protects per user and per process, so a key
//! belongs there; Linux and macOS have nothing this app can reach without another crate, so the key
//! stays in the provider file (mode 0600 on Unix) and the app says exactly that. The host is the
//! only thing that knows which of the two it can offer, so it answers with one of these stores and
//! the core never guesses.

/// What a store can honestly tell the user about the key it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialStoreKind {
    WindowsCredentialManager,
    /// The provider file itself; `0600` on Unix, the user's profile on Windows.
    File,
}

/// One secret store. `name` is an app-owned target name, never a path the model chose.
pub trait CredentialStore: Send + Sync {
    fn kind(&self) -> CredentialStoreKind;
    /// `Ok(None)` when nothing is stored under that name.
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// The answer of a host with no secret store: every key stays in the provider file.
pub struct FileOnly;

/// `CRED_MAX_CREDENTIAL_BLOB_SIZE`. Windows refuses a longer blob with "The parameter is
/// incorrect", which tells a user nothing, so the length is answered in words before the call.
pub const MAX_CREDENTIAL_BLOB: usize = 5 * 512;

/// The one check that has to happen before Windows sees the key. Also the answer for a store that
/// would have said nothing useful.
pub fn check_blob(secret: &str) -> Result<(), String> {
    if secret.len() > MAX_CREDENTIAL_BLOB {
        return Err(format!(
            "This key is longer than Windows Credential Manager allows ({MAX_CREDENTIAL_BLOB} bytes)."
        ));
    }
    Ok(())
}

impl CredentialStore for FileOnly {
    fn kind(&self) -> CredentialStoreKind {
        CredentialStoreKind::File
    }
    fn get(&self, _name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set(&self, _name: &str, _secret: &str) -> Result<(), String> {
        Err("This host has no secret store".into())
    }
    fn delete(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }
}

/// The store every desktop host offers: Credential Manager on Windows, the provider file elsewhere.
pub fn platform_store() -> std::sync::Arc<dyn CredentialStore> {
    #[cfg(windows)]
    {
        std::sync::Arc::new(windows_store::WindowsCredentialManager)
    }
    #[cfg(not(windows))]
    {
        std::sync::Arc::new(FileOnly)
    }
}

#[cfg(windows)]
mod windows_store {
    use super::{check_blob, CredentialStore, CredentialStoreKind};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    /// One generic credential per app-owned target name.
    pub struct WindowsCredentialManager;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read(name: &str) -> Result<Option<String>, String> {
        let target = wide(name);
        let mut found: *mut CREDENTIALW = null_mut();
        // SAFETY: the target outlives the call, and a success hands back one owned credential
        // that CredFree releases below.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                return Ok(None);
            }
            return Err(format!(
                "Windows Credential Manager could not read the key: {error}"
            ));
        }
        // SAFETY: `found` is a valid CREDENTIALW for as long as it is not freed. A null blob with
        // size 0 is a credential Windows can return; slicing a null pointer is undefined even at
        // length 0, so that case is answered as "no key" before a slice is made.
        let bytes = unsafe {
            let credential = &*found;
            let size = credential.CredentialBlobSize as usize;
            if credential.CredentialBlob.is_null() || size == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(credential.CredentialBlob, size).to_vec()
            }
        };
        // SAFETY: `found` came from CredReadW and is freed exactly once.
        unsafe { CredFree(found as *const std::ffi::c_void) };
        if bytes.is_empty() {
            return Ok(None);
        }
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "Windows Credential Manager holds an unreadable key".to_owned())
    }

    impl CredentialStore for WindowsCredentialManager {
        fn kind(&self) -> CredentialStoreKind {
            CredentialStoreKind::WindowsCredentialManager
        }

        fn get(&self, name: &str) -> Result<Option<String>, String> {
            read(name)
        }

        fn set(&self, name: &str, secret: &str) -> Result<(), String> {
            check_blob(secret)?;
            let target = wide(name);
            let user = wide("ai-bridge");
            let mut bytes = secret.as_bytes().to_vec();
            let credential = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_ptr() as *mut u16,
                UserName: user.as_ptr() as *mut u16,
                CredentialBlobSize: bytes.len() as u32,
                CredentialBlob: bytes.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            // SAFETY: every pointer in `credential` stays valid for the whole call.
            let ok = unsafe { CredWriteW(&credential, 0) };
            if ok == 0 {
                let error = std::io::Error::last_os_error();
                return Err(format!(
                    "Windows Credential Manager could not save the key: {error}"
                ));
            }
            Ok(())
        }

        fn delete(&self, name: &str) -> Result<(), String> {
            let target = wide(name);
            // SAFETY: the target is a valid NUL-terminated string for the call.
            let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
            if ok == 0 {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                    return Ok(());
                }
                return Err(format!(
                    "Windows Credential Manager could not delete the key: {error}"
                ));
            }
            Ok(())
        }
    }
}

/// An in-memory store for tests: the real store and a real credential are never touched.
#[cfg(test)]
pub(crate) struct FakeCredentialStore {
    kind: CredentialStoreKind,
    entries: std::sync::Mutex<std::collections::HashMap<String, String>>,
    fail: std::sync::Mutex<Option<String>>,
}

#[cfg(test)]
impl FakeCredentialStore {
    pub(crate) fn new(kind: CredentialStoreKind) -> Self {
        Self {
            kind,
            entries: Default::default(),
            fail: Default::default(),
        }
    }
    /// Every later call answers this error.
    pub(crate) fn fail(&self, error: &str) {
        *self.fail.lock().unwrap() = Some(error.to_owned());
    }
    pub(crate) fn stored(&self, name: &str) -> Option<String> {
        self.entries.lock().unwrap().get(name).cloned()
    }
}

/// A recording host's store: the real Windows one, without Windows.
#[cfg(test)]
impl Default for FakeCredentialStore {
    fn default() -> Self {
        Self::new(CredentialStoreKind::WindowsCredentialManager)
    }
}

#[cfg(test)]
impl CredentialStore for FakeCredentialStore {
    fn kind(&self) -> CredentialStoreKind {
        self.kind
    }
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        if let Some(error) = self.fail.lock().unwrap().clone() {
            return Err(error);
        }
        Ok(self.entries.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        if let Some(error) = self.fail.lock().unwrap().clone() {
            return Err(error);
        }
        self.entries
            .lock()
            .unwrap()
            .insert(name.to_owned(), secret.to_owned());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        if let Some(error) = self.fail.lock().unwrap().clone() {
            return Err(error);
        }
        self.entries.lock().unwrap().remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_only_host_keeps_every_key_in_the_provider_file() {
        let store = FileOnly;
        assert_eq!(store.kind(), CredentialStoreKind::File);
        assert_eq!(store.get("any").unwrap(), None);
        assert!(store.set("any", "secret").is_err());
        assert!(store.delete("any").is_ok());
    }

    #[test]
    fn a_key_over_windows_blob_limit_is_refused_in_words_before_any_call() {
        // The limit is Windows' own; the check is pure, so it runs on every platform.
        check_blob(&"k".repeat(MAX_CREDENTIAL_BLOB)).unwrap();
        let error = check_blob(&"k".repeat(MAX_CREDENTIAL_BLOB + 1)).unwrap_err();
        assert_eq!(
            error,
            "This key is longer than Windows Credential Manager allows (2560 bytes)."
        );
    }

    #[test]
    fn the_fake_store_answers_like_a_store_and_can_fail() {
        let store = FakeCredentialStore::new(CredentialStoreKind::WindowsCredentialManager);
        store.set("name", "secret").unwrap();
        assert_eq!(store.get("name").unwrap().as_deref(), Some("secret"));
        assert_eq!(store.get("other").unwrap(), None);
        store.delete("name").unwrap();
        assert_eq!(store.get("name").unwrap(), None);
        store.fail("the store is closed");
        assert!(store.get("name").is_err());
        assert!(store.set("name", "secret").is_err());
        assert!(store.delete("name").is_err());
    }
}
