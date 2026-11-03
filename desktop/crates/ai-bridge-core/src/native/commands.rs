//! The user's own `/commands`: Markdown files in `~/.ai-bridge/commands/<name>.md`.
//!
//! Global only. A project is never read here, because repository text must not become a command a
//! user trusts; only a file the user put in their own data directory can. The file's body becomes
//! the message text, `$ARGUMENTS` stands for what was typed after the name, and the panel sends it
//! as an ordinary user message. A file that cannot be used is still listed, with the reason.

use super::user_files;
use crate::Paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// One command file is read up to this many bytes; a larger one is listed and never runs.
pub const MAX_COMMAND_FILE: usize = 32 * 1024;
/// A folder of hundreds of files must not turn every panel open into a directory scan.
const MAX_COMMANDS: usize = 100;
/// The generated description of a file without frontmatter.
const MAX_GENERATED_DESCRIPTION: usize = 120;

pub struct Commands {
    dir: PathBuf,
}

/// One listed command: `problem` names why it cannot run, in which case `body` is empty.
struct Listed {
    name: String,
    description: String,
    body: String,
    problem: Option<String>,
}

/// The name a command keeps, taken from its file name. A name with a space or a separator would
/// not survive the `/` panel, so such a file is listed as unusable instead of renamed.
fn command_name(path: &Path) -> Option<String> {
    let file = path.file_name()?.to_str()?;
    let stem = file.strip_suffix(".md")?;
    (!stem.is_empty()).then(|| stem.to_owned())
}

fn name_problem(name: &str) -> bool {
    name.len() > 64
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Splits an optional `---` frontmatter block off the top and reads `description` from it.
pub(super) fn split_frontmatter(text: &str) -> Result<(Option<String>, &str), ()> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return Ok((None, text));
    };
    if first.trim_end() != "---" {
        return Ok((None, text));
    }
    let start = first.len();
    let mut offset = start;
    let mut description = None;
    for line in lines {
        offset += line.len();
        let trimmed = line.trim_end();
        if trimmed == "---" {
            return Ok((description, &text[offset..]));
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("description") {
            let value = value.trim().trim_matches(['"', '\'']);
            if !value.is_empty() {
                description = Some(value.chars().take(1024).collect());
            }
        }
    }
    Err(())
}

/// The first non-empty line of the body, when no frontmatter description was given.
pub(super) fn generated_description(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .chars()
        .take(MAX_GENERATED_DESCRIPTION)
        .collect()
}

impl Commands {
    pub fn new(paths: &Paths) -> Self {
        Self {
            dir: paths.data_dir().join("commands"),
        }
    }

    pub fn folder(&self) -> PathBuf {
        self.dir.clone()
    }

    /// Every `.md` file directly in the folder, sorted by name. Reading one file never fails the
    /// list: a broken or oversized file keeps its row and carries its reason instead.
    fn listed(&self) -> Vec<Listed> {
        let mut files = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter_map(|path| command_name(&path).map(|name| (name, path)))
                .collect::<Vec<_>>(),
            Err(_) => Vec::new(),
        };
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files.truncate(MAX_COMMANDS);
        files
            .into_iter()
            .map(|(name, path)| {
                let mut listed = Listed {
                    name: name.clone(),
                    description: String::new(),
                    body: String::new(),
                    problem: None,
                };
                if name_problem(&name) {
                    listed.problem = Some("name".into());
                    return listed;
                }
                match user_files::read_bounded(&path, MAX_COMMAND_FILE) {
                    Err(reason) => listed.problem = Some(reason),
                    Ok((_, true)) => listed.problem = Some("too_large".into()),
                    Ok((text, false)) => match split_frontmatter(&text) {
                        Err(()) => listed.problem = Some("frontmatter".into()),
                        Ok((description, body)) => {
                            let body = body.trim();
                            if body.is_empty() {
                                listed.problem = Some("empty".into());
                            } else {
                                listed.description =
                                    description.unwrap_or_else(|| generated_description(body));
                                listed.body = body.to_owned();
                            }
                        }
                    },
                }
                listed
            })
            .collect()
    }

    /// What the `/` panel and Settings show: the folder and every command with its body, so the
    /// panel can send the text without a second round trip.
    pub fn list(&self) -> Value {
        let commands = self
            .listed()
            .into_iter()
            .map(|command| {
                json!({
                    "name": command.name,
                    "description": command.description,
                    "body": command.body,
                    "problem": command.problem,
                })
            })
            .collect::<Vec<_>>();
        let mut commands = commands;
        // The user's own file wins a name.
        if let Some(data_dir) = self.dir.parent() {
            for command in super::plugins::Plugins::at(data_dir).commands() {
                if !commands
                    .iter()
                    .any(|known| known["name"] == command["name"])
                {
                    commands.push(command);
                }
            }
        }
        json!({"folder": self.dir, "commands": commands})
    }

    /// Creating the folder is the user's own click on "Open folder", nothing else.
    pub fn ensure_folder(&self) -> Result<String, String> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|_| "Could not create the commands folder.".to_owned())?;
        Ok(self.dir.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(home: &Path) -> Commands {
        Commands::new(&Paths::new(home))
    }

    fn write(home: &Path, name: &str, text: &str) {
        let dir = home.join(".ai-bridge").join("commands");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
    }

    fn row(list: &Value, name: &str) -> Value {
        list["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == json!(name))
            .cloned()
            .unwrap_or_else(|| panic!("no row {name}"))
    }

    #[test]
    fn commands_come_from_the_data_directory_with_their_bodies() {
        let home = tempfile::tempdir().unwrap();
        write(
            home.path(),
            "review.md",
            "---\ndescription: Review a diff\n---\nLook at $ARGUMENTS now.",
        );
        write(home.path(), "plain.md", "Just do the thing.\n");
        let list = commands(home.path()).list();
        assert_eq!(list["folder"], json!(commands(home.path()).folder()));
        let review = row(&list, "review");
        assert_eq!(review["description"], json!("Review a diff"));
        assert_eq!(review["body"], json!("Look at $ARGUMENTS now."));
        assert_eq!(review["problem"], Value::Null);
        let plain = row(&list, "plain");
        assert_eq!(plain["description"], json!("Just do the thing."));
        assert_eq!(plain["body"], json!("Just do the thing."));
        // Sorted by name, and only `.md` files are commands.
        write(home.path(), "notes.txt", "not a command");
        let names = commands(home.path()).list()["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["plain".to_owned(), "review".to_owned()]);
    }

    #[test]
    fn a_broken_or_oversized_file_is_listed_with_its_reason_and_has_no_body() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), "closed.md", "---\ndescription: x\nbody");
        write(home.path(), "empty.md", "---\ndescription: x\n---\n \n");
        write(home.path(), "big.md", &"x".repeat(MAX_COMMAND_FILE + 1));
        write(home.path(), "bad name.md", "text");
        let list = commands(home.path()).list();
        for (name, problem) in [
            ("closed", "frontmatter"),
            ("empty", "empty"),
            ("big", "too_large"),
            ("bad name", "name"),
        ] {
            let listed = row(&list, name);
            assert_eq!(listed["problem"], json!(problem), "{name}");
            assert_eq!(listed["body"], json!(""), "{name}");
        }
        #[cfg(unix)]
        {
            let target = home.path().join("outside.md");
            std::fs::write(&target, "outside text").unwrap();
            std::os::unix::fs::symlink(&target, home.path().join(".ai-bridge/commands/link.md"))
                .unwrap();
            assert_eq!(
                row(&commands(home.path()).list(), "link")["problem"],
                json!("symlink")
            );
        }
    }

    #[test]
    fn a_missing_folder_is_an_empty_list_and_opening_it_creates_it() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(commands(home.path()).list()["commands"], json!([]));
        assert!(!commands(home.path()).folder().exists());
        let folder = commands(home.path()).ensure_folder().unwrap();
        assert_eq!(folder, commands(home.path()).folder().display().to_string());
        assert!(commands(home.path()).folder().is_dir());
    }

    #[test]
    fn frontmatter_is_optional_and_only_description_is_read() {
        assert_eq!(
            split_frontmatter("---\ntitle: x\n---\nbody").unwrap(),
            (None, "body")
        );
        assert_eq!(
            split_frontmatter("---\nDescription: \"Quoted\"\n---\nbody").unwrap(),
            (Some("Quoted".to_owned()), "body")
        );
        assert_eq!(
            split_frontmatter("no frontmatter").unwrap(),
            (None, "no frontmatter")
        );
        assert!(split_frontmatter("---\nunclosed: yes\n").is_err());
    }
}
