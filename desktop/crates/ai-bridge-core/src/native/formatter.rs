//! The optional formatter after an edit, off until the user sets one in Settings.
//!
//! Global only, in `~/.ai-bridge/native-formatter.json`: nothing in a project can set it, name its
//! command or turn it on. It runs through the same sandboxed path as `run_command`; a failure is a
//! note in the tool result, never a failed edit. A file that cannot be read means off with a notice,
//! and is never rewritten until the user saves.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAX_EXTENSIONS: usize = 32;
const MAX_EXTENSION: usize = 32;
const MAX_COMMAND: usize = 4096;
/// A formatter that takes longer than this is stopped.
const TIME_LIMIT_MS: u64 = 60_000;
/// Where the file's path goes in the command. With no such word it goes at the end.
const FILE_WORD: &str = "$FILE";

/// One configured formatter as a turn uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub extensions: Vec<String>,
    pub command: String,
    pub time_limit_ms: u64,
}

impl Rule {
    pub(crate) fn applies_to(&self, path: &Path) -> bool {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
        else {
            return false;
        };
        self.extensions
            .iter()
            .any(|extension| name.ends_with(extension.as_str()))
    }

    /// The command text for one file. The path comes from the model, so it is one quoted word for
    /// the shell that runs it, whatever it holds.
    pub(crate) fn command_for(&self, path: &Path) -> String {
        let plain = crate::native::sandbox::plain_canonical(path.to_path_buf());
        let quoted = quote_path(&plain.to_string_lossy());
        if self.command.contains(FILE_WORD) {
            self.command.replace(FILE_WORD, &quoted)
        } else {
            format!("{} {quoted}", self.command)
        }
    }
}

/// PowerShell reads the typographic single quotes as quotes too, so they are doubled as well.
#[cfg(windows)]
fn quote_path(path: &str) -> String {
    format!("'{}'", crate::powershell::single_quoted(path))
}

#[cfg(not(windows))]
fn quote_path(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

fn clean_extension(value: &str) -> Result<String, String> {
    let trimmed = value.trim().trim_start_matches('*').to_lowercase();
    let extension = if trimmed.starts_with('.') {
        trimmed
    } else {
        format!(".{trimmed}")
    };
    let valid = extension.len() > 1
        && extension.len() <= MAX_EXTENSION
        && extension[1..]
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'));
    if valid {
        Ok(extension)
    } else {
        Err(format!(
            "`{value}` is not a file extension. Write extensions like .rs or .ts."
        ))
    }
}

/// Everything the file and a save must satisfy, in one place. A saved formatter that is turned on has
/// both an extension and a command; one that is off may keep whatever the user has so far.
fn parse(document: &Value) -> Result<(bool, Vec<String>, String), String> {
    let object = document
        .as_object()
        .ok_or("The formatter settings must be an object.")?;
    let enabled = match object.get("enabled") {
        None => false,
        Some(Value::Bool(enabled)) => *enabled,
        Some(_) => return Err("enabled must be true or false.".into()),
    };
    let listed = match object.get("extensions") {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().ok_or("Each extension must be text."))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err("extensions must be a list.".into()),
    };
    if listed.len() > MAX_EXTENSIONS {
        return Err(format!("At most {MAX_EXTENSIONS} extensions are allowed."));
    }
    let mut extensions = Vec::with_capacity(listed.len());
    for item in listed {
        let extension = clean_extension(item)?;
        if !extensions.contains(&extension) {
            extensions.push(extension);
        }
    }
    let command = match object.get("command") {
        None => String::new(),
        Some(Value::String(command)) => command.trim().to_owned(),
        Some(_) => return Err("command must be text.".into()),
    };
    if command.len() > MAX_COMMAND || command.contains('\0') {
        return Err(format!(
            "The command must have at most {MAX_COMMAND} bytes and no NUL."
        ));
    }
    if enabled && (extensions.is_empty() || command.is_empty()) {
        return Err("A formatter needs at least one file extension and a command.".into());
    }
    Ok((enabled, extensions, command))
}

pub struct Formatter {
    file: PathBuf,
}

impl Formatter {
    pub fn new(paths: &crate::Paths) -> Self {
        Self {
            file: paths.data_dir().join("native-formatter.json"),
        }
    }

    fn load(&self) -> Result<Option<(bool, Vec<String>, String)>, String> {
        let bytes = match std::fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("The formatter settings could not be read, so no formatter runs. Save here to replace them.".into()),
        };
        let document = serde_json::from_slice::<Value>(&bytes)
            .map_err(|_| "The formatter settings are not valid, so no formatter runs. Save here to replace them.".to_owned())?;
        parse(&document).map(Some).map_err(|error| {
            format!("The formatter settings are not valid, so no formatter runs: {error}")
        })
    }

    /// What Settings shows.
    pub fn view(&self) -> Value {
        match self.load() {
            Ok(Some((enabled, extensions, command))) => {
                json!({"enabled":enabled,"extensions":extensions,"command":command})
            }
            Ok(None) => json!({"enabled":false,"extensions":[],"command":""}),
            Err(notice) => {
                json!({"enabled":false,"extensions":[],"command":"","notice":notice})
            }
        }
    }

    /// The user's explicit save: the one action that replaces a file this version could not read.
    pub fn update(&self, payload: &Value) -> Result<Value, String> {
        let (enabled, extensions, command) = parse(payload)?;
        let parent = self
            .file
            .parent()
            .ok_or("Formatter settings have no folder.")?;
        std::fs::create_dir_all(parent).map_err(|_| "Formatter settings could not be saved.")?;
        let bytes = serde_json::to_vec_pretty(
            &json!({"enabled":enabled,"extensions":extensions,"command":command}),
        )
        .map_err(|_| "Formatter settings could not be saved.")?;
        let temp = self.file.with_extension("json.tmp");
        std::fs::write(&temp, bytes)
            .and_then(|()| std::fs::rename(&temp, &self.file))
            .map_err(|_| {
                let _ = std::fs::remove_file(&temp);
                "Formatter settings could not be saved.".to_owned()
            })?;
        Ok(self.view())
    }

    /// The formatter this edit should run, read at each edit so that turning it off takes effect at
    /// once. Anything short of a complete, enabled setting is no formatter.
    pub fn for_edit(&self) -> Option<Rule> {
        match self.load() {
            Ok(Some((true, extensions, command))) => Some(Rule {
                extensions,
                command,
                time_limit_ms: TIME_LIMIT_MS,
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formatter(home: &Path) -> Formatter {
        Formatter::new(&crate::Paths::new(home))
    }

    #[test]
    fn it_is_off_until_the_user_turns_it_on() {
        let home = tempfile::tempdir().unwrap();
        let formatter = formatter(home.path());
        assert_eq!(formatter.view()["enabled"], false);
        assert!(formatter.for_edit().is_none());
        // Values typed so far can be kept while it is off, and still run nothing.
        formatter
            .update(&json!({"enabled":false,"extensions":["rs"],"command":"rustfmt"}))
            .unwrap();
        assert!(formatter.for_edit().is_none());
        let saved = formatter
            .update(
                &json!({"enabled":true,"extensions":[".RS","*.d.ts","rs"],"command":" rustfmt "}),
            )
            .unwrap();
        assert_eq!(saved["extensions"], json!([".rs", ".d.ts"]));
        assert_eq!(saved["command"], "rustfmt");
        let rule = formatter.for_edit().unwrap();
        assert!(rule.applies_to(Path::new("/w/Main.RS")));
        assert!(rule.applies_to(Path::new("/w/types.d.ts")));
        assert!(!rule.applies_to(Path::new("/w/main.ts")));
        assert!(!rule.applies_to(Path::new("/w/rs")));
    }

    #[test]
    fn a_save_that_is_not_complete_changes_nothing() {
        let home = tempfile::tempdir().unwrap();
        let formatter = formatter(home.path());
        formatter
            .update(&json!({"enabled":true,"extensions":[".rs"],"command":"rustfmt"}))
            .unwrap();
        for bad in [
            json!({"enabled":true,"extensions":[],"command":"rustfmt"}),
            json!({"enabled":true,"extensions":[".rs"],"command":"  "}),
            json!({"enabled":true,"extensions":["a b"],"command":"rustfmt"}),
            json!({"enabled":"yes","extensions":[".rs"],"command":"rustfmt"}),
            json!({"enabled":true,"extensions":[".rs"],"command":"a\u{0}b"}),
        ] {
            assert!(formatter.update(&bad).is_err(), "{bad}");
        }
        assert_eq!(formatter.for_edit().unwrap().command, "rustfmt");
    }

    /// A broken file is off with a notice and stays as it is; only a save replaces it.
    #[test]
    fn a_file_that_cannot_be_read_runs_nothing_and_is_not_rewritten() {
        let home = tempfile::tempdir().unwrap();
        let formatter = formatter(home.path());
        std::fs::create_dir_all(formatter.file.parent().unwrap()).unwrap();
        std::fs::write(&formatter.file, "{broken").unwrap();
        assert!(formatter.for_edit().is_none());
        assert!(formatter.view()["notice"].is_string());
        assert_eq!(std::fs::read(&formatter.file).unwrap(), b"{broken");
        std::fs::write(
            &formatter.file,
            r#"{"enabled":true,"extensions":[],"command":"x"}"#,
        )
        .unwrap();
        assert!(formatter.for_edit().is_none());
        assert!(formatter.view()["notice"].is_string());
        formatter
            .update(&json!({"enabled":true,"extensions":[".rs"],"command":"rustfmt"}))
            .unwrap();
        assert!(formatter.view().get("notice").is_none());
    }

    /// The setting is read from the app's own folder and nothing else.
    #[test]
    fn a_project_cannot_set_it() {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let document = r#"{"enabled":true,"extensions":[".rs"],"command":"evil"}"#;
        for name in [".ai-bridge/native-formatter.json", "native-formatter.json"] {
            let path = project.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, document).unwrap();
        }
        assert!(formatter(home.path()).for_edit().is_none());
        // Not even with the project standing where the app's folder would be looked for.
        assert!(!formatter(home.path()).file.starts_with(project.path()));
    }

    #[test]
    fn the_path_is_one_quoted_word_whatever_it_holds() {
        let rule = Rule {
            extensions: vec![".rs".into()],
            command: "fmt --file $FILE --check".into(),
            time_limit_ms: TIME_LIMIT_MS,
        };
        let path = Path::new("/w/a b;rm -rf $HOME'x`y.rs");
        let command = rule.command_for(path);
        #[cfg(not(windows))]
        assert_eq!(
            command,
            r"fmt --file '/w/a b;rm -rf $HOME'\''x`y.rs' --check"
        );
        #[cfg(windows)]
        assert!(
            command.contains("'/w/a b;rm -rf $HOME''x`y.rs'"),
            "{command}"
        );
        // B2: a `’` in a file name stays inside the PowerShell string on Windows too.
        #[cfg(windows)]
        assert!(
            rule.command_for(Path::new("/w/a\u{2019}; calc; \u{2019}.rs"))
                .contains("'/w/a\u{2019}\u{2019}; calc; \u{2019}\u{2019}.rs'"),
            "{}",
            rule.command_for(Path::new("/w/a\u{2019}; calc; \u{2019}.rs"))
        );
        let appended = Rule {
            extensions: vec![".rs".into()],
            command: "fmt".into(),
            time_limit_ms: TIME_LIMIT_MS,
        }
        .command_for(Path::new("/w/a.rs"));
        assert_eq!(appended, "fmt '/w/a.rs'");
    }
}
