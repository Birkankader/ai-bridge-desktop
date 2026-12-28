//! What an upload needs of a store.

use std::fmt;
use std::io::Read;

#[derive(Debug)]
pub enum StoreError {
    /// The store answered with this HTTP status.
    Status(u16),
    /// The store could not be reached, or the connection broke halfway.
    Network(String),
    /// The archive could not be read.
    Local(std::io::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(f, "the store answered {status}"),
            Self::Network(reason) => write!(f, "the store could not be reached: {reason}"),
            Self::Local(error) => write!(f, "the archive could not be read: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

pub trait Store {
    /// Puts `length` bytes read from `body` under `name`, replacing what is there. `body` is read
    /// from where it stands.
    fn put(&self, name: &str, body: &mut dyn Read, length: u64) -> Result<(), StoreError>;
}
