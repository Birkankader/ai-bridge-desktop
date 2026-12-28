//! One archive to the store.

use crate::transport::{Store, StoreError};
use std::fs::File;
use std::path::Path;
use std::thread;
use std::time::Duration;

const ATTEMPTS: u32 = 4;
const FIRST_PAUSE: Duration = Duration::from_millis(500);

/// Whether another try may succeed: the store was busy or could not be reached.
fn may_pass(error: &StoreError) -> bool {
    match error {
        StoreError::Status(status) => *status == 429 || *status >= 500,
        StoreError::Network(_) => true,
        StoreError::Local(_) => false,
    }
}

/// Uploads the archive at `path` as `name`, trying again after a failure that may pass. `Ok` means
/// the store has all of it.
pub fn upload(store: &dyn Store, path: &Path, name: &str) -> Result<(), StoreError> {
    let mut file = File::open(path).map_err(StoreError::Local)?;
    let length = file.metadata().map_err(StoreError::Local)?.len();
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            thread::sleep(FIRST_PAUSE * 2u32.pow(attempt - 1));
        }
        match store.put(name, &mut file, length) {
            Ok(()) => return Ok(()),
            Err(error) if may_pass(&error) => {
                eprintln!("{name}: {error}, attempt {} of {ATTEMPTS}", attempt + 1);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
