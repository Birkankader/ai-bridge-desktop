//! A process environment as a value.
//!
//! Node code reads `process.env` anywhere and mutates it (`Claude.applyConfigDir` projects
//! `CLAUDE_CONFIG_DIR` onto it). The Rust core has no shared slot like that: the environment a
//! child gets is built per spawn from an [`Env`], so two windows can never race on it and a test
//! can pass any environment it likes.
//!
//! Names are case-insensitive on Windows (`Path` and `PATH` are one variable, as in
//! `process.env`), case-sensitive elsewhere. The first spelling a name was set with is kept.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// folded name -> (name as written, value)
    vars: BTreeMap<String, (String, String)>,
}

fn fold(name: &str) -> String {
    if cfg!(windows) {
        name.to_uppercase()
    } else {
        name.to_owned()
    }
}

impl Env {
    pub fn new() -> Self {
        Self::default()
    }

    /// The environment of this process (`process.env`). Non-UTF-8 values are converted lossily.
    pub fn from_process() -> Self {
        std::env::vars_os()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars.get(&fold(name)).map(|(_, value)| value.as_str())
    }

    /// `env.NAME` when it is set and not empty (`env.NAME || fallback` in JavaScript).
    pub fn get_non_empty(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|v| !v.is_empty())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.vars.contains_key(&fold(name))
    }

    /// Set a variable, keeping the spelling of its name if it was already set.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        match self.vars.get_mut(&fold(&name)) {
            Some(existing) => existing.1 = value,
            None => {
                self.vars.insert(fold(&name), (name, value));
            }
        }
    }

    /// `set` for a builder chain.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.set(name, value);
        self
    }

    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.vars.remove(&fold(name)).map(|(_, value)| value)
    }

    /// Layer `other` over this environment: its variables win.
    pub fn extend(&mut self, other: &Env) {
        for (name, value) in other.iter() {
            self.set(name, value);
        }
    }

    /// `(name, value)` pairs, ordered by folded name.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.vars.values().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn len(&self) -> usize {
        self.vars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for Env {
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self {
        let mut env = Env::new();
        for (name, value) in iter {
            env.set(name, value);
        }
        env
    }
}

/// The OS the platform-dependent pure functions are written for. Passed explicitly so both
/// branches are testable on one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Unix,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Unix
        }
    }

    /// The `PATH` separator.
    pub const fn path_delimiter(self) -> char {
        match self {
            Platform::Windows => ';',
            Platform::Unix => ':',
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_set_replaces_the_value_and_keeps_the_first_spelling() {
        let mut env = Env::new();
        env.set("Path", "a");
        env.set("Path", "b");
        assert_eq!(env.get("Path"), Some("b"));
        assert_eq!(env.len(), 1);
    }

    #[test]
    fn names_fold_on_windows_only() {
        let env = Env::new().with("Path", "x");
        assert_eq!(env.get("PATH").is_some(), cfg!(windows));
        assert_eq!(env.get("Path"), Some("x"));
    }

    #[test]
    fn extend_lets_the_other_environment_win() {
        let mut base = Env::new().with("A", "1").with("B", "1");
        base.extend(&Env::new().with("B", "2").with("C", "2"));
        let pairs: Vec<_> = base.iter().collect();
        assert_eq!(pairs, vec![("A", "1"), ("B", "2"), ("C", "2")]);
    }

    #[test]
    fn get_non_empty_treats_an_empty_value_as_unset() {
        let env = Env::new().with("A", "");
        assert_eq!(env.get("A"), Some(""));
        assert_eq!(env.get_non_empty("A"), None);
    }

    #[test]
    fn remove_returns_the_value() {
        let mut env = Env::new().with("A", "1");
        assert_eq!(env.remove("A").as_deref(), Some("1"));
        assert!(!env.contains("A"));
    }
}
