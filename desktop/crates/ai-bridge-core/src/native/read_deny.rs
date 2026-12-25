//! The files the user does not let the built-in agent read (`nativeReadDeny` in the global
//! `settings.js`, Settings › Permissions).
//!
//! Each entry is a pattern in the shape of a `.gitignore` line:
//!
//! - with no `/`, it is a file or folder name anywhere in a workspace folder (`.env`, `*.pem`,
//!   `secrets`);
//! - with a `/` inside, it is a path from the top of a workspace folder (`config/prod/*.json`,
//!   `secrets/**`); a leading `/` changes nothing;
//! - starting with `~/` it is under the home folder (`~/.ssh`), and starting with `//` or a
//!   drive (`C:/`) it is that absolute path, as Claude Code spells its read rules.
//!
//! A folder that matches takes everything under it. Case does not count on Windows. The file
//! tools refuse a matching path (to read, list, search, outline, index or edit), the walkers skip
//! it, and `search_code` never embeds it. A command is not covered: what it reads is the
//! command's, and the approval card shows it.
//!
//! The list is read from the app's own data directory at each tool call, never from a project. A
//! file that cannot be read or parsed means no entry is known, as with no list at all.

use globset::{Glob, GlobBuilder, GlobSet, GlobSetBuilder};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The global setting that lists the patterns.
pub const SETTING: &str = "nativeReadDeny";
/// How many patterns are read at most, and how long one may be.
const MAX_PATTERNS: usize = 200;
const MAX_PATTERN: usize = 500;

/// The patterns of one tool call, ready to match.
#[derive(Default)]
pub struct ReadDeny {
    /// Names, matched against each component of a path inside a workspace folder.
    names: Option<GlobSet>,
    /// Paths from the top of a workspace folder.
    relative: Option<GlobSet>,
    /// Absolute paths.
    absolute: Option<GlobSet>,
}

fn glob(pattern: &str) -> Option<Glob> {
    GlobBuilder::new(pattern)
        .case_insensitive(cfg!(windows))
        .literal_separator(true)
        .backslash_escape(false)
        .build()
        .ok()
}

fn build(globs: Vec<Glob>) -> Option<GlobSet> {
    if globs.is_empty() {
        return None;
    }
    let mut set = GlobSetBuilder::new();
    for glob in globs {
        set.add(glob);
    }
    set.build().ok()
}

/// A path's `/` spelling, as the patterns are written.
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

impl ReadDeny {
    /// The patterns, `home` for `~/`. An entry that is not a usable pattern is left out.
    pub fn from_patterns(patterns: &[String], home: Option<&Path>) -> ReadDeny {
        let (mut names, mut relative, mut absolute) = (Vec::new(), Vec::new(), Vec::new());
        for raw in patterns.iter().take(MAX_PATTERNS) {
            let pattern = raw.trim().replace('\\', "/");
            let pattern = pattern.trim_end_matches('/');
            if pattern.is_empty() || pattern.len() > MAX_PATTERN || pattern.starts_with('!') {
                continue;
            }
            if let Some(rest) = pattern.strip_prefix("~/") {
                let Some(home) = home else { continue };
                let base = slashed(home);
                let full = format!("{}/{}", base.trim_end_matches('/'), rest);
                absolute.extend(glob(&full));
                absolute.extend(glob(&format!("{full}/**")));
            } else if let Some(full) = absolute_of(pattern) {
                absolute.extend(glob(&full));
                absolute.extend(glob(&format!("{full}/**")));
            } else if let Some(rest) = pattern.strip_prefix('/').filter(|rest| !rest.is_empty()) {
                relative.extend(glob(rest));
                relative.extend(glob(&format!("{rest}/**")));
            } else if pattern.contains('/') {
                relative.extend(glob(pattern));
                relative.extend(glob(&format!("{pattern}/**")));
            } else {
                names.extend(glob(pattern));
            }
        }
        ReadDeny {
            names: build(names),
            relative: build(relative),
            absolute: build(absolute),
        }
    }

    /// The patterns of the user's global settings file text.
    pub fn from_settings(source: Option<&str>, home: Option<&Path>) -> ReadDeny {
        let Some(source) = source else {
            return ReadDeny::default();
        };
        let Ok(settings) = crate::settings::app::parse_settings_source(source) else {
            return ReadDeny::default();
        };
        let patterns: Vec<String> = match settings.get(SETTING) {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        ReadDeny::from_patterns(&patterns, home)
    }

    /// The patterns of the app's data directory, `None` (a unit test) meaning none. `~/` is the
    /// folder that holds it: `Paths::data_dir` is always the home's `.ai-bridge`.
    pub fn load(data_dir: Option<&Path>) -> ReadDeny {
        let Some(data_dir) = data_dir else {
            return ReadDeny::default();
        };
        let source = std::fs::read(data_dir.join("settings.js"))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        ReadDeny::from_settings(source.as_deref(), data_dir.parent())
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_none() && self.relative.is_none() && self.absolute.is_none()
    }

    /// Whether the user keeps this path from the agent. `roots` are the workspace folders the path
    /// was resolved in; a path in none of them is matched by its absolute patterns only.
    pub fn denies(&self, roots: &[PathBuf], path: &Path) -> bool {
        if self.is_empty() {
            return false;
        }
        if let Some(absolute) = &self.absolute {
            if absolute.is_match(slashed(path)) {
                return true;
            }
        }
        let Some(inside) = roots
            .iter()
            .filter_map(|root| path.strip_prefix(root).ok())
            .min_by_key(|inside| inside.components().count())
        else {
            return false;
        };
        if let Some(names) = &self.names {
            if inside
                .components()
                .any(|part| names.is_match(part.as_os_str().to_string_lossy().as_ref()))
            {
                return true;
            }
        }
        self.relative
            .as_ref()
            .is_some_and(|relative| relative.is_match(slashed(inside)))
    }

    /// The refusal a tool answers with for a denied path.
    pub fn refusal(shown: &str) -> String {
        format!("{shown} is one of the files the user keeps from the agent (Settings › Permissions › Files closed to the file tools): file tools do not read, list, search or change it. Do not try to reach it another way; ask the user if you need what it holds.")
    }
}

/// The absolute path a pattern names: `//etc/ssl` is `/etc/ssl`, and `C:/keys` is itself.
fn absolute_of(pattern: &str) -> Option<String> {
    let bytes = pattern.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
        return Some(pattern.to_owned());
    }
    let rest = pattern.strip_prefix("//")?.trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    // `//C:/keys` on Windows, `//etc` elsewhere.
    Some(if cfg!(windows) && rest.as_bytes().get(1) == Some(&b':') {
        rest.to_owned()
    } else {
        format!("/{rest}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deny(patterns: &[&str]) -> ReadDeny {
        let patterns: Vec<String> = patterns.iter().map(|each| each.to_string()).collect();
        ReadDeny::from_patterns(&patterns, Some(Path::new("/home/me")))
    }

    fn root() -> Vec<PathBuf> {
        vec![PathBuf::from(if cfg!(windows) {
            "C:/work/app"
        } else {
            "/work/app"
        })]
    }

    fn at(relative: &str) -> PathBuf {
        root()[0].join(relative)
    }

    #[test]
    fn a_name_matches_anywhere_and_a_folder_takes_what_is_under_it() {
        let rules = deny(&[".env", "*.pem", "secrets"]);
        assert!(rules.denies(&root(), &at(".env")));
        assert!(rules.denies(&root(), &at("services/api/.env")));
        assert!(rules.denies(&root(), &at("certs/server.pem")));
        assert!(rules.denies(&root(), &at("secrets/prod/key.txt")));
        assert!(!rules.denies(&root(), &at(".env.example")));
        assert!(!rules.denies(&root(), &at("src/environment.rs")));
        assert!(!rules.denies(&root(), &at("src/secrets.rs")));
    }

    #[test]
    fn a_path_with_a_slash_starts_at_the_top_of_the_workspace() {
        let rules = deny(&["config/prod/*.json", "/private", "keys/**"]);
        assert!(rules.denies(&root(), &at("config/prod/db.json")));
        assert!(!rules.denies(&root(), &at("other/config/prod/db.json")));
        assert!(rules.denies(&root(), &at("private/notes.md")));
        assert!(!rules.denies(&root(), &at("docs/private/notes.md")));
        assert!(rules.denies(&root(), &at("keys/a/b.txt")));
    }

    #[test]
    fn a_home_or_double_slash_pattern_is_an_absolute_path_and_odd_entries_are_left_out() {
        let rules = deny(&[
            "~/.ssh",
            "//srv/keys",
            "C:/vault",
            "",
            "   ",
            "!keep.txt",
            "//",
        ]);
        let home_root = vec![PathBuf::from("/home/me")];
        assert!(rules.denies(&home_root, Path::new("/home/me/.ssh/id_ed25519")));
        assert!(!rules.denies(&home_root, Path::new("/home/me/.sshx")));
        assert!(rules.denies(&[], Path::new("/srv/keys/a.pem")));
        assert!(rules.denies(&[], Path::new("C:/vault/x")));
        assert!(!rules.denies(&[], Path::new("/srv/other")));
        assert!(!rules.denies(&root(), &at("keep.txt")));
        assert!(ReadDeny::from_patterns(&[], None).is_empty());
    }

    #[test]
    fn case_does_not_count_on_windows() {
        let rules = deny(&["Secrets.TXT"]);
        assert_eq!(rules.denies(&root(), &at("secrets.txt")), cfg!(windows));
        assert!(rules.denies(&root(), &at("Secrets.TXT")));
    }

    #[test]
    fn the_list_comes_from_the_settings_file_and_a_broken_one_means_none() {
        let good = format!(r#"{{"{SETTING}": [".env", 3, "*.key"]}}"#);
        let rules = ReadDeny::from_settings(Some(&good), None);
        assert!(rules.denies(&root(), &at("a/.env")));
        assert!(rules.denies(&root(), &at("b.key")));
        assert!(ReadDeny::from_settings(Some("{ not json"), None).is_empty());
        assert!(
            ReadDeny::from_settings(Some(&format!(r#"{{"{SETTING}": ".env"}}"#)), None).is_empty()
        );
        assert!(ReadDeny::from_settings(None, None).is_empty());
    }

    #[test]
    fn the_home_of_a_pattern_is_the_folder_that_holds_the_data_directory() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join(".ai-bridge");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("settings.js"),
            format!(r#"export default {{"{SETTING}": ["~/.ssh"]}};"#),
        )
        .unwrap();
        let rules = ReadDeny::load(Some(&data));
        assert!(rules.denies(&[], &home.path().join(".ssh").join("id_rsa")));
        assert!(!rules.denies(&[], &home.path().join("work")));
        assert!(ReadDeny::load(None).is_empty());
        assert!(ReadDeny::load(Some(&home.path().join("missing"))).is_empty());
    }
}
