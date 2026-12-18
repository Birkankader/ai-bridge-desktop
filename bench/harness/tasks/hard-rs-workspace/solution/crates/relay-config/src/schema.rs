//! Every setting a config file can have: its section, key, type, default and limits.

use std::fmt;

/// The type of a setting, with the values it allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An integer from `min` to `max`, both included.
    Int { min: i64, max: i64 },
    /// A string that is not empty.
    Str,
    /// `true` or `false`.
    Bool,
}

/// The value of a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Int(i64),
    Str(String),
    Bool(bool),
}

impl fmt::Display for Value {
    /// The value as it is written in a config file.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::Str(s) => write!(f, "\"{s}\""),
            Value::Bool(b) => write!(f, "{b}"),
        }
    }
}

/// What is wrong with a value, wherever it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Not a value of the setting's type; `expected` names the type ("an integer").
    WrongType { expected: &'static str },
    /// An integer outside the setting's limits.
    OutOfRange { min: i64, max: i64, got: i64 },
    /// An empty string.
    Empty,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::WrongType { expected } => write!(f, "must be {expected}"),
            Problem::OutOfRange { min, max, got } => {
                write!(f, "must be between {min} and {max}, got {got}")
            }
            Problem::Empty => write!(f, "must not be empty"),
        }
    }
}

/// One setting of the config file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub section: &'static str,
    pub key: &'static str,
    pub kind: Kind,
    /// The default, written as in a config file.
    pub default: &'static str,
}

/// Every setting, by section, and alphabetically by key within a section. Parsing, defaults,
/// `relay-cli`'s flags and `--print-config` all follow this table, in this order.
pub const SETTINGS: &[Setting] = &[
    Setting { section: "server", key: "host", kind: Kind::Str, default: "\"localhost\"" },
    Setting { section: "server", key: "port", kind: Kind::Int { min: 1, max: 65_535 }, default: "7070" },
    Setting {
        section: "delivery",
        key: "backoff_ms",
        kind: Kind::Int { min: 0, max: 10_000 },
        default: "250",
    },
    Setting { section: "delivery", key: "dedupe", kind: Kind::Bool, default: "false" },
    Setting { section: "delivery", key: "retry_limit", kind: Kind::Int { min: 0, max: 10 }, default: "3" },
    Setting {
        section: "delivery",
        key: "timeout_ms",
        kind: Kind::Int { min: 100, max: 60_000 },
        default: "2000",
    },
];

/// The setting called `name` (`section.key`).
pub fn find(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.name() == name)
}

impl Setting {
    /// `section.key`: how the rest of relay names the setting.
    pub fn name(&self) -> String {
        format!("{}.{}", self.section, self.key)
    }

    /// The setting's default value.
    pub fn default_value(&self) -> Value {
        self.read(self.default).expect("every default is a valid value")
    }

    /// Reads a value as it is written in a config file: strings are in double quotes.
    pub fn read(&self, text: &str) -> Result<Value, Problem> {
        match self.kind {
            Kind::Str => {
                let inner = text
                    .strip_prefix('"')
                    .and_then(|rest| rest.strip_suffix('"'))
                    .filter(|inner| !inner.contains('"'))
                    .ok_or(Problem::WrongType { expected: "a string" })?;
                self.check(Value::Str(inner.to_string()))
            }
            _ => self.read_arg(text),
        }
    }

    /// Reads a value as it is given on the command line: like [`Setting::read`], except that a
    /// string has no quotes.
    pub fn read_arg(&self, text: &str) -> Result<Value, Problem> {
        let value = match self.kind {
            Kind::Int { .. } => {
                let n = text.parse().map_err(|_| Problem::WrongType { expected: "an integer" })?;
                Value::Int(n)
            }
            Kind::Str => Value::Str(text.to_string()),
            Kind::Bool => match text {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => return Err(Problem::WrongType { expected: "true or false" }),
            },
        };
        self.check(value)
    }

    /// The value, if it is within the setting's limits.
    fn check(&self, value: Value) -> Result<Value, Problem> {
        match (&self.kind, &value) {
            (Kind::Int { min, max }, Value::Int(n)) if n < min || n > max => {
                Err(Problem::OutOfRange { min: *min, max: *max, got: *n })
            }
            (Kind::Str, Value::Str(s)) if s.is_empty() => Err(Problem::Empty),
            _ => Ok(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        for setting in SETTINGS {
            setting.default_value();
        }
    }

    #[test]
    fn read_values() {
        let port = find("server.port").unwrap();
        assert_eq!(port.read("80"), Ok(Value::Int(80)));
        assert_eq!(port.read("0"), Err(Problem::OutOfRange { min: 1, max: 65_535, got: 0 }));
        assert_eq!(port.read("\"80\""), Err(Problem::WrongType { expected: "an integer" }));
        let host = find("server.host").unwrap();
        assert_eq!(host.read("\"a.example\""), Ok(Value::Str("a.example".into())));
        assert_eq!(host.read("a.example"), Err(Problem::WrongType { expected: "a string" }));
        assert_eq!(host.read_arg("a.example"), Ok(Value::Str("a.example".into())));
        assert_eq!(host.read("\"\""), Err(Problem::Empty));
    }
}
