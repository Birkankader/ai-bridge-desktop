//! The errors of a config file. The messages are listed in the crate's README.

use std::fmt;

use crate::schema::Problem;

/// The first error in a config file, and the line it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    /// The line, counting from 1.
    pub line: usize,
    pub kind: ErrorKind,
}

/// What is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A line that is not a comment, a section header or `key = value`.
    Syntax,
    /// A section header naming a section relay does not have.
    UnknownSection(String),
    /// A key the current section does not have.
    UnknownKey { section: String, key: String },
    /// A setting before the first section header.
    OutsideSection(String),
    /// A setting that was already set on `first_line`.
    Duplicate { key: String, first_line: usize },
    /// A value the setting does not allow.
    Invalid { key: String, problem: Problem },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: ", self.line)?;
        match &self.kind {
            ErrorKind::Syntax => write!(f, "expected `[section]` or `key = value`"),
            ErrorKind::UnknownSection(name) => write!(f, "unknown section `[{name}]`"),
            ErrorKind::UnknownKey { section, key } => {
                write!(f, "unknown key `{key}` in `[{section}]`")
            }
            ErrorKind::OutsideSection(key) => write!(f, "`{key}` is not in a section"),
            ErrorKind::Duplicate { key, first_line } => {
                write!(f, "`{key}` is set twice (first on line {first_line})")
            }
            ErrorKind::Invalid { key, problem } => write!(f, "`{key}` {problem}"),
        }
    }
}

impl std::error::Error for ConfigError {}
