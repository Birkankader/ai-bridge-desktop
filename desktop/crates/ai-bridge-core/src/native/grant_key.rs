//! The key that signs the user's grants.
//!
//! A grant (the hooks file the user enabled, a plugin they turned on, an MCP server they allowed to
//! launch) used to be a plain SHA-256 of what was approved, so anything that could write the grant
//! file could also write a grant that matched. Each grant now also carries an HMAC-SHA256 under a key
//! kept apart from the grant files: in Windows Credential Manager (`ai-bridge/grant-key`) where the
//! host has it, otherwise in `~/.ai-bridge/grant-key` (mode 0600 on Unix). A grant without a valid
//! signature grants nothing, an older release's included: the user enables it once more.
//!
//! What this is not: a command that runs outside the sandbox as the user can read Credential Manager
//! as it can read any file of the user. The key stops a write that only reaches the data folder (a
//! file tool, a synced or copied folder, a hand edit); the sandbox and the file tools' refusal of the
//! data folder stay the boundary for a command.

use crate::credential_store::{CredentialStore, CredentialStoreKind};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use subtle::ConstantTimeEq;

/// The Credential Manager target of the key.
pub const CREDENTIAL: &str = "ai-bridge/grant-key";
/// `~/.ai-bridge/<KEY_FILE>` on a host with no secret store.
pub const KEY_FILE: &str = "grant-key";
const NO_KEY: &str = "The key that signs your grants could not be read.";

type Stores = HashMap<PathBuf, Arc<dyn CredentialStore>>;
/// Each data folder's secret store, as its host answered. One process has one in the app; a test has
/// one per temporary home, so a test that makes its fake store fail touches no other test.
static STORES: LazyLock<Mutex<Stores>> = LazyLock::new(Mutex::default);
static KEYS: LazyLock<Mutex<HashMap<PathBuf, [u8; 32]>>> = LazyLock::new(Mutex::default);

/// Where the key of `data_dir` lives: the host's answer, given once when the services start.
pub fn set_credential_store(data_dir: &Path, store: Arc<dyn CredentialStore>) {
    let mut stores = STORES.lock().unwrap_or_else(|p| p.into_inner());
    stores.insert(data_dir.to_path_buf(), store);
    KEYS.lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(data_dir);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = [0u8; 32];
    for (at, pair) in text.as_bytes().chunks(2).enumerate() {
        key[at] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

/// Three version 4 UUIDs, 366 bits from the operating system's generator, folded into 32 bytes.
fn fresh() -> [u8; 32] {
    let mut hasher = Sha256::new();
    for _ in 0..3 {
        hasher.update(uuid::Uuid::new_v4().as_bytes());
    }
    hasher.finalize().into()
}

fn from_store(store: &dyn CredentialStore) -> Result<[u8; 32], String> {
    if let Some(text) = store.get(CREDENTIAL)? {
        return parse(&text).ok_or_else(|| NO_KEY.to_owned());
    }
    store.set(CREDENTIAL, &hex(&fresh()))?;
    // Read back: when two processes make one at once, both use the one that stayed.
    store
        .get(CREDENTIAL)?
        .and_then(|text| parse(&text))
        .ok_or_else(|| NO_KEY.to_owned())
}

/// A key file is made whole beside its place and linked there, which fails when one exists: a process
/// that dies while writing leaves no half key, and two processes that make one at once use one.
fn from_file(path: &Path) -> Result<[u8; 32], String> {
    match std::fs::read_to_string(path) {
        Ok(text) => return parse(&text).ok_or_else(|| NO_KEY.to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(NO_KEY.into()),
    }
    let parent = path.parent().ok_or(NO_KEY)?;
    std::fs::create_dir_all(parent).map_err(|_| NO_KEY)?;
    let temp = parent.join(format!(".{KEY_FILE}-{}.tmp", uuid::Uuid::new_v4()));
    let made = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(hex(&fresh()).as_bytes())?;
        file.sync_all()?;
        match std::fs::hard_link(&temp, path) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(error),
            _ => Ok(()),
        }
    })();
    let _ = std::fs::remove_file(&temp);
    made.map_err(|_| NO_KEY)?;
    let text = std::fs::read_to_string(path).map_err(|_| NO_KEY)?;
    parse(&text).ok_or_else(|| NO_KEY.to_owned())
}

/// The key of `data_dir`, made the first time it is asked for.
fn key(data_dir: &Path) -> Result<[u8; 32], String> {
    if let Some(key) = KEYS.lock().unwrap_or_else(|p| p.into_inner()).get(data_dir) {
        return Ok(*key);
    }
    let store = STORES
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(data_dir)
        .cloned()
        .filter(|store| store.kind() == CredentialStoreKind::WindowsCredentialManager);
    let key = match store {
        Some(store) => from_store(store.as_ref())?,
        None => from_file(&data_dir.join(KEY_FILE))?,
    };
    KEYS.lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(data_dir.to_path_buf(), key);
    Ok(key)
}

/// HMAC-SHA256 (RFC 2104) with a key of at most one block.
fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    block[..key.len()].copy_from_slice(key);
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn mac(key: &[u8; 32], purpose: &str, message: &str) -> String {
    hex(&hmac(key, format!("{purpose}\n{message}").as_bytes()))
}

/// The signature of one grant. `purpose` keeps a hooks grant from passing for a plugin's.
pub fn sign(data_dir: &Path, purpose: &str, message: &str) -> Result<String, String> {
    Ok(mac(&key(data_dir)?, purpose, message))
}

/// Whether `signature` is this install's signature of the grant. No key means no grant holds.
pub fn verify(data_dir: &Path, purpose: &str, message: &str, signature: Option<&str>) -> bool {
    let (Some(signature), Ok(key)) = (signature, key(data_dir)) else {
        return false;
    };
    mac(&key, purpose, message)
        .as_bytes()
        .ct_eq(signature.as_bytes())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credential_store::FakeCredentialStore;

    #[test]
    fn the_signature_is_hmac_sha256() {
        // RFC 4231, test case 2.
        assert_eq!(
            hex(&hmac(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn a_grant_holds_only_with_this_installs_key_and_its_own_purpose() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path();
        let signature = sign(data, "native-hooks", "abc").unwrap();
        assert!(verify(data, "native-hooks", "abc", Some(&signature)));
        assert!(!verify(data, "native-plugin", "abc", Some(&signature)));
        assert!(!verify(data, "native-hooks", "abd", Some(&signature)));
        assert!(!verify(data, "native-hooks", "abc", None));
        // The key is a file of its own, never in a grant, and the same after the process forgets it.
        let file = std::fs::read_to_string(data.join(KEY_FILE)).unwrap();
        assert_eq!(file.len(), 64);
        KEYS.lock().unwrap().remove(data);
        assert!(verify(data, "native-hooks", "abc", Some(&signature)));
        // Another install's key signs differently.
        let other = tempfile::tempdir().unwrap();
        assert_ne!(
            sign(other.path(), "native-hooks", "abc").unwrap(),
            signature
        );
        // A key file that is not a key signs nothing and is not replaced.
        let broken = tempfile::tempdir().unwrap();
        std::fs::write(broken.path().join(KEY_FILE), "short").unwrap();
        assert!(sign(broken.path(), "native-hooks", "abc").is_err());
        assert_eq!(
            std::fs::read_to_string(broken.path().join(KEY_FILE)).unwrap(),
            "short"
        );
    }

    #[test]
    fn with_a_secret_store_the_key_lives_there_and_not_in_the_data_folder() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path();
        let store = Arc::new(FakeCredentialStore::default());
        set_credential_store(data, store.clone());
        let signature = sign(data, "native-mcp", "id\nhash").unwrap();
        assert!(!data.join(KEY_FILE).exists());
        assert_eq!(store.stored(CREDENTIAL).unwrap().len(), 64);
        KEYS.lock().unwrap().remove(data);
        assert!(verify(data, "native-mcp", "id\nhash", Some(&signature)));
        // A store that cannot be read grants nothing and makes no key elsewhere.
        KEYS.lock().unwrap().remove(data);
        store.fail("locked");
        assert!(!verify(data, "native-mcp", "id\nhash", Some(&signature)));
        assert!(!data.join(KEY_FILE).exists());
    }
}
