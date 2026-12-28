//! `backup-upload <archive>...`: the archives are deleted here once the store has them.

use backup_upload::transport::{Store, StoreError};
use backup_upload::upload::upload;
use std::io::Read;
use std::path::PathBuf;

struct Http;

impl Store for Http {
    fn put(&self, name: &str, body: &mut dyn Read, length: u64) -> Result<(), StoreError> {
        let _ = (name, body, length);
        Err(StoreError::Network("this build has no HTTP client".into()))
    }
}

fn main() {
    let mut failed = false;
    for path in std::env::args_os().skip(1).map(PathBuf::from) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match upload(&Http, &path, &name) {
            Ok(()) => {
                if let Err(error) = std::fs::remove_file(&path) {
                    eprintln!("{}: uploaded, but not deleted: {error}", path.display());
                }
            }
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                failed = true;
            }
        }
    }
    std::process::exit(i32::from(failed));
}
