//! The config file of relay: its format, its settings, and the errors it reports.
//!
//! ```
//! let config = relay_config::parse("[server]\nport = 9000\n").unwrap();
//! assert_eq!(config.server.port, 9000);
//! assert_eq!(config.delivery.timeout_ms, 2000); // the default
//! ```
//!
//! The format, the settings and the error messages are described in the crate's README.

mod error;
mod parse;
mod schema;

use std::collections::BTreeMap;

pub use error::{ConfigError, ErrorKind};
pub use parse::parse;
pub use schema::{find, Kind, Problem, Setting, Value, SETTINGS};

/// The `[server]` section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
}

/// The `[delivery]` section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// The pause before the first retry, in milliseconds.
    pub backoff_ms: u64,
    /// Whether a message given twice is sent once.
    pub dedupe: bool,
    /// How many times a message is tried again after a transient failure.
    pub retry_limit: u32,
    /// How long one attempt may take, in milliseconds.
    pub timeout_ms: u64,
}

/// Where the value of a setting came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Nothing set it.
    Default,
    /// The config file, on this line.
    File { line: usize },
    /// This command-line flag.
    Flag(String),
}

/// Every setting, with where each value came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub server: Server,
    pub delivery: Delivery,
    /// By setting name; a setting that is not here has its default.
    origins: BTreeMap<String, Origin>,
}

impl Default for Config {
    /// Every setting at its default.
    fn default() -> Config {
        let mut config = Config {
            server: Server { host: String::new(), port: 0 },
            delivery: Delivery { backoff_ms: 0, dedupe: false, retry_limit: 0, timeout_ms: 0 },
            origins: BTreeMap::new(),
        };
        for setting in SETTINGS {
            config.store(setting, setting.default_value(), Origin::Default);
        }
        config
    }
}

impl Config {
    /// The value of the setting `name` (`section.key`), or `None` if there is no such setting.
    pub fn get(&self, name: &str) -> Option<Value> {
        Some(match name {
            "server.host" => Value::Str(self.server.host.clone()),
            "server.port" => Value::Int(self.server.port.into()),
            "delivery.backoff_ms" => Value::Int(self.delivery.backoff_ms as i64),
            "delivery.dedupe" => Value::Bool(self.delivery.dedupe),
            "delivery.retry_limit" => Value::Int(self.delivery.retry_limit.into()),
            "delivery.timeout_ms" => Value::Int(self.delivery.timeout_ms as i64),
            _ => return None,
        })
    }

    /// Where the value of the setting `name` came from.
    pub fn origin(&self, name: &str) -> Origin {
        self.origins.get(name).cloned().unwrap_or(Origin::Default)
    }

    /// Sets the setting `name` from the command-line flag `flag`, whose value is `arg`.
    ///
    /// # Panics
    ///
    /// If there is no setting `name`; the flags of `relay-cli` name only settings that exist.
    pub fn set_from_flag(&mut self, name: &str, arg: &str, flag: &str) -> Result<(), Problem> {
        let setting = find(name).unwrap_or_else(|| panic!("no setting {name}"));
        let value = setting.read_arg(arg)?;
        self.store(setting, value, Origin::Flag(flag.to_string()));
        Ok(())
    }

    /// Puts a value that `setting` allows into its field.
    pub(crate) fn store(&mut self, setting: &Setting, value: Value, origin: Origin) {
        let name = setting.name();
        match (name.as_str(), value) {
            ("server.host", Value::Str(host)) => self.server.host = host,
            ("server.port", Value::Int(n)) => self.server.port = n as u16,
            ("delivery.backoff_ms", Value::Int(n)) => self.delivery.backoff_ms = n as u64,
            ("delivery.dedupe", Value::Bool(b)) => self.delivery.dedupe = b,
            ("delivery.retry_limit", Value::Int(n)) => self.delivery.retry_limit = n as u32,
            ("delivery.timeout_ms", Value::Int(n)) => self.delivery.timeout_ms = n as u64,
            (name, value) => unreachable!("{name} cannot hold {value:?}"),
        }
        self.origins.insert(name, origin);
    }
}
