//! One archive to the store.

use crate::transport::{Store, StoreError};
use std::fs::File;
use std::path::Path;

/// Uploads the archive at `path` as `name`. `Ok` means the store has all of it.
pub fn upload(store: &dyn Store, path: &Path, name: &str) -> Result<(), StoreError> {
    let mut file = File::open(path).map_err(StoreError::Local)?;
    let length = file.metadata().map_err(StoreError::Local)?.len();
    store.put(name, &mut file, length)
}
