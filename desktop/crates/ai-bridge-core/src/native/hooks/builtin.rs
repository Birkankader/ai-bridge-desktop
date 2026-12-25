//! The app's own hooks: a few `PreToolUse` checks that are compiled in, so an update of the app
//! brings new ones and new versions of the old ones.
//!
//! They are code of this app, not commands: nothing is started, nothing is read from a project, and
//! a check sees only the arguments of the one tool call it is asked about. Like every hook they can
//! only tighten: a finding refuses a call or forces its approval card, and no finding ever approves
//! anything. They are a net under the model's mistakes, not a boundary: a command written to get
//! past them gets past them, and the sandbox and the approval modes stay what decides.
//!
//! Each one is on until the user turns it off in Settings › Permissions. The choice is global
//! (`~/.ai-bridge/native-app-hooks.json`, the ids turned off) and never read from a project. A file
//! that cannot be read turns nothing off, because these hooks protect: the user is told, and the
//! file is not rewritten until they flip a switch, which first keeps the old bytes as `.bad`.
use super::codec::Decision;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FILE: &str = "native-app-hooks.json";
const MAX_FILE: usize = 64 * 1024;
const UNREADABLE: &str =
    "native-app-hooks.json cannot be read, so every check of AI Bridge is on. Your choices are kept until you change one here.";

/// One hook the app ships.
pub(crate) struct AppHook {
    pub id: &'static str,
    pub event: &'static str,
    /// The tools it looks at, by their exact names.
    pub tools: &'static [&'static str],
    /// English, for a window that has no translation of this id.
    pub title: &'static str,
    pub description: &'static str,
    check: fn(&Value) -> Option<Finding>,
}

/// What a hook found in one tool call.
#[derive(Debug, PartialEq)]
pub(crate) struct Finding {
    /// [`Decision::Deny`] or [`Decision::Ask`], never an approval.
    pub decision: Decision,
    pub reason: String,
}

/// The hooks the app ships, in the order they are checked and shown.
pub(crate) static HOOKS: &[AppHook] = &[
    AppHook {
        id: "irreversible-commands",
        event: "PreToolUse",
        tools: &["run_command", "start_process"],
        title: "Ask before commands that cannot be undone",
        description: "Shows the approval card, in every mode, before a command that discards work or data: git reset --hard, a forced push, git clean, deleting a whole folder tree, formatting a disk, dropping a database or table.",
        check: irreversible_command,
    },
    AppHook {
        id: "lock-files",
        event: "PreToolUse",
        tools: &["write_file", "edit_file", "apply_patch"],
        title: "Keep lock files to the package manager",
        description: "Refuses a hand edit of a dependency lock file (package-lock.json, pnpm-lock.yaml, Cargo.lock and the like), so the agent runs the package manager instead.",
        check: lock_file_edit,
    },
    AppHook {
        id: "secrets-in-files",
        event: "PreToolUse",
        tools: &["write_file", "edit_file", "apply_patch"],
        title: "Ask before a secret is written into a file",
        description: "Shows the approval card, in every mode, when the text the agent is about to write holds a private key or an access token of a known service.",
        check: secret_in_file,
    },
];

fn settings_note(id: &str) -> String {
    format!("This is AI Bridge's own check `{id}`; the user can turn it off in Settings › Permissions › Checks that run in every mode.")
}

// ---------------------------------------------------------------------------------------------
// irreversible-commands

/// Splits a command line into its simple commands, each as words without their quotes. Good enough
/// to see what a command is, and nothing more: no expansion, no escapes.
fn simple_commands(command: &str) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut characters = command.chars().peekable();
    fn end_word(word: &mut String, words: &mut Vec<String>) {
        if !word.is_empty() {
            words.push(std::mem::take(word));
        }
    }
    while let Some(character) = characters.next() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            } else {
                word.push(character);
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            ';' | '\n' | '|' | '&' => {
                // `&&` and `||` are one separator; so is a single `|` or `&`.
                if characters.peek() == Some(&character) {
                    characters.next();
                }
                end_word(&mut word, &mut words);
                if !words.is_empty() {
                    commands.push(std::mem::take(&mut words));
                }
            }
            character if character.is_whitespace() => end_word(&mut word, &mut words),
            character => word.push(character),
        }
    }
    end_word(&mut word, &mut words);
    if !words.is_empty() {
        commands.push(words);
    }
    commands
}

/// The program's own name: no folder, no `.exe`, lower case.
fn program(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

/// The shells that are often only handed the real command (`bash -c`, `cmd /c`,
/// `powershell -Command`).
const SHELLS: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "dash",
    "cmd",
    "powershell",
    "pwsh",
    "wsl",
];

/// The program a simple command runs and its arguments, past `sudo` and `VAR=value`.
fn invocation(words: &[String]) -> Option<(String, &[String])> {
    let mut index = 0;
    while let Some(word) = words.get(index) {
        let name = program(word);
        let assignment = word.find('=').is_some_and(|at| {
            at > 0
                && word[..at]
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        });
        if assignment
            || matches!(
                name.as_str(),
                "sudo" | "command" | "time" | "nohup" | "env" | "exec" | "then" | "do" | "else"
            )
        {
            index += 1;
            continue;
        }
        return Some((name, &words[index + 1..]));
    }
    None
}

/// A short flag group such as `-rf` holds `letter`.
fn short_flag(word: &str, letter: char) -> bool {
    word.starts_with('-') && !word.starts_with("--") && word[1..].chars().any(|flag| flag == letter)
}

/// A path that names far more than one piece of work: the root, the home folder, the folder the
/// command runs in, everything in it, a drive, or the repository's own data.
fn broad_target(word: &str) -> bool {
    let lower = word.to_ascii_lowercase().replace('\\', "/");
    let trimmed = lower.trim_end_matches("/*").trim_end_matches('/');
    let drive = trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':';
    drive
        || matches!(
            trimmed,
            "" | "~"
                | "."
                | ".."
                | "*"
                | "$home"
                | "${home}"
                | "$env:userprofile"
                | "%userprofile%"
                | ".git"
                | "./.git"
        )
}

fn git(arguments: &[String]) -> Option<&'static str> {
    // Past git's own options to the subcommand.
    let mut index = 0;
    while let Some(word) = arguments.get(index) {
        match word.as_str() {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => index += 2,
            word if word.starts_with('-') => index += 1,
            _ => break,
        }
    }
    let sub = arguments.get(index)?.to_ascii_lowercase();
    let rest = &arguments[(index + 1).min(arguments.len())..];
    let has = |flag: &str| rest.iter().any(|word| word == flag);
    match sub.as_str() {
        "reset" if has("--hard") => Some("`git reset --hard` throws away every uncommitted change"),
        "clean"
            if (has("--force") || rest.iter().any(|word| short_flag(word, 'f')))
                && !has("--dry-run")
                && !rest.iter().any(|word| short_flag(word, 'n')) =>
        {
            Some("`git clean` deletes files Git does not track, and they cannot be brought back")
        }
        "push"
            if has("--force")
                || has("--mirror")
                || rest.iter().any(|word| short_flag(word, 'f'))
                || rest
                    .iter()
                    .any(|word| word.starts_with('+') && word.len() > 1) =>
        {
            Some("a forced `git push` replaces the commits on the remote, other people's included")
        }
        "checkout" | "restore"
            if rest.iter().any(|word| word == "." || word == ":/")
                && !(sub == "restore" && has("--staged") && !has("--worktree")) =>
        {
            Some("this throws away every uncommitted change in the folder")
        }
        "stash" if matches!(rest.first().map(String::as_str), Some("drop" | "clear")) => {
            Some("a dropped stash is gone")
        }
        "filter-branch" | "filter-repo" => Some("this rewrites the history of the repository"),
        "reflog" if matches!(rest.first().map(String::as_str), Some("expire" | "delete")) => {
            Some("this removes the record Git would recover lost commits from")
        }
        _ => None,
    }
}

fn sql_clients() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)\b(drop\s+(database|schema|table)|truncate\s+(table\s+)?[\w\x22\[`])")
            .expect("a fixed pattern")
    })
}

/// What one simple command destroys, when it is one of the few this hook knows.
fn destroys(words: &[String]) -> Option<&'static str> {
    let (name, arguments) = invocation(words)?;
    if SHELLS.contains(&name.as_str()) {
        // A quoted command is one word here: what follows the flag is read as a command line again.
        let handed = arguments.iter().position(|flag| {
            matches!(
                flag.to_ascii_lowercase().as_str(),
                "-c" | "-lc" | "-ic" | "/c" | "/k" | "-command"
            )
        })?;
        let inner = arguments[handed + 1..].join(" ");
        return simple_commands(&inner)
            .iter()
            .find_map(|words| destroys(words));
    }
    let lower = arguments
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>();
    let targets = || {
        arguments
            .iter()
            // Not an option, and not a `cmd` switch such as `/s`.
            .filter(|word| {
                let switch = word.starts_with('/') && word.len() <= 3;
                !word.starts_with('-') && !switch
            })
    };
    match name.as_str() {
        "git" => git(arguments),
        "rm" | "rmdir" | "rd" | "del" | "erase" | "ri" | "remove-item" => {
            // Unix `-rf`, PowerShell `-Recurse -Force`, cmd `/s`.
            let recursive = lower.iter().any(|word| {
                word == "--recursive"
                    || word == "/s"
                    || (word.len() >= 2 && "-recurse".starts_with(word.as_str()))
                    || short_flag(word, 'r')
            });
            let root_flag = lower.iter().any(|word| word == "--no-preserve-root");
            // `/` alone is the root for `rm` and never a switch.
            let broad = targets().any(|word| broad_target(word))
                || (name == "rm" && arguments.iter().any(|word| word == "/" || word == "/*"));
            ((recursive && broad) || root_flag).then_some(
                "this deletes a whole folder tree (the root, the home folder, a drive, the current folder or the repository's own data)",
            )
        }
        "format" if arguments.iter().any(|word| broad_target(word)) => Some("this formats a drive"),
        name if name.starts_with("mkfs") => Some("this formats a disk"),
        "dd" if lower.iter().any(|word| word.starts_with("of=/dev/")) => {
            Some("this overwrites a disk")
        }
        "dropdb" => Some("this drops a database"),
        "psql" | "mysql" | "mariadb" | "sqlite3" | "sqlcmd" | "duckdb" | "clickhouse-client"
            if sql_clients().is_match(&arguments.join(" ")) =>
        {
            Some("this drops or empties a database, a schema or a table")
        }
        _ => None,
    }
}

fn irreversible_command(arguments: &Value) -> Option<Finding> {
    let command = arguments["command"].as_str()?;
    let what = simple_commands(command)
        .iter()
        .find_map(|words| destroys(words))?;
    Some(Finding {
        decision: Decision::Ask,
        reason: format!(
            "This command cannot be undone: {what}. AI Bridge asks before it runs. {}",
            settings_note("irreversible-commands")
        ),
    })
}

// ---------------------------------------------------------------------------------------------
// lock-files

/// Files a package manager writes and nobody edits by hand, in lower case.
const LOCK_FILES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "cargo.lock",
    "poetry.lock",
    "uv.lock",
    "pdm.lock",
    "pipfile.lock",
    "composer.lock",
    "gemfile.lock",
    "go.sum",
    "gradle.lockfile",
    "packages.lock.json",
    "pubspec.lock",
    "mix.lock",
    "podfile.lock",
    "flake.lock",
];

/// Every path a file tool call writes: its own `path`, or the path of each entry of `apply_patch`.
fn written_paths(arguments: &Value) -> Vec<&str> {
    let mut paths = Vec::new();
    if let Some(path) = arguments["path"].as_str() {
        paths.push(path);
    }
    if let Some(edits) = arguments["edits"].as_array() {
        paths.extend(edits.iter().filter_map(|edit| edit["path"].as_str()));
    }
    paths
}

fn lock_file_edit(arguments: &Value) -> Option<Finding> {
    let path = written_paths(arguments).into_iter().find(|path| {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        LOCK_FILES.contains(&name.to_ascii_lowercase().as_str())
    })?;
    Some(Finding {
        decision: Decision::Deny,
        reason: format!(
            "{path} is a lock file that the package manager writes, and a hand edit leaves it out of step with the manifest. Change the manifest and run the package manager instead (for example `npm install`, `pnpm install`, `cargo update -p <crate>`, `poetry lock`). {}",
            settings_note("lock-files")
        ),
    })
}

// ---------------------------------------------------------------------------------------------
// secrets-in-files

fn secret_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(concat!(
            r"(?P<key>-----BEGIN [A-Z ]{0,40}PRIVATE KEY-----)",
            r"|\b(?P<aws>AKIA[0-9A-Z]{16})\b",
            r"|\b(?P<github>gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{40,})\b",
            r"|\b(?P<gitlab>glpat-[A-Za-z0-9_-]{20,})",
            r"|\b(?P<slack>xox[baprs]-[A-Za-z0-9-]{20,})",
            r"|\b(?P<stripe>sk_live_[A-Za-z0-9]{20,})\b",
            r"|\b(?P<google>AIza[0-9A-Za-z_-]{35})",
            r"|\b(?P<anthropic>sk-ant-[A-Za-z0-9_-]{20,})",
        ))
        .expect("a fixed pattern")
    })
}

/// What kind of secret `text` holds, never the secret itself. One that `before` already held is
/// not being added by this call.
fn secret_kind(text: &str, before: &str) -> Option<&'static str> {
    let pattern = secret_pattern();
    pattern.captures_iter(text).find_map(|found| {
        let whole = found.get(0)?.as_str();
        if before.contains(whole) {
            return None;
        }
        [
            ("key", "a private key"),
            ("aws", "an AWS access key"),
            ("github", "a GitHub token"),
            ("gitlab", "a GitLab token"),
            ("slack", "a Slack token"),
            ("stripe", "a live Stripe key"),
            ("google", "a Google API key"),
            ("anthropic", "an Anthropic API key"),
        ]
        .into_iter()
        .find_map(|(group, kind)| found.name(group).map(|_| kind))
    })
}

fn secret_in_file(arguments: &Value) -> Option<Finding> {
    let entry = |entry: &Value| -> Option<(String, &'static str)> {
        let before = entry["old_string"].as_str().unwrap_or("");
        let kind = ["content", "new_string"]
            .into_iter()
            .filter_map(|key| entry[key].as_str())
            .find_map(|text| secret_kind(text, before))?;
        Some((
            entry["path"].as_str().unwrap_or("the file").to_owned(),
            kind,
        ))
    };
    let (path, kind) = entry(arguments).or_else(|| {
        arguments["edits"]
            .as_array()
            .and_then(|edits| edits.iter().find_map(entry))
    })?;
    Some(Finding {
        decision: Decision::Ask,
        reason: format!(
            "The text to write into {path} looks like it holds {kind}. A secret belongs in an environment variable or a secret store, not in a file of the project; if this one is real, do not write it. AI Bridge asks before it is written. {}",
            settings_note("secrets-in-files")
        ),
    })
}

// ---------------------------------------------------------------------------------------------
// The user's choice

/// Which of the app's hooks the user turned off.
pub(crate) struct AppHooks {
    path: PathBuf,
}

impl AppHooks {
    pub fn at(folder: &Path) -> Self {
        Self {
            path: folder.join(FILE),
        }
    }

    /// The ids turned off. A missing file turns none off; `Err` is a file that cannot be used.
    fn disabled(&self) -> Result<BTreeSet<String>, String> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(BTreeSet::new())
            }
            Err(_) => return Err(UNREADABLE.into()),
        };
        if bytes.len() > MAX_FILE {
            return Err(UNREADABLE.into());
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE.to_owned())?;
        value["disabled"]
            .as_array()
            .filter(|_| value["schemaVersion"] == 1)
            .and_then(|ids| {
                ids.iter()
                    .map(|id| id.as_str().map(str::to_owned))
                    .collect::<Option<BTreeSet<_>>>()
            })
            .ok_or_else(|| UNREADABLE.to_owned())
    }

    /// The hooks a turn checks. A choice that cannot be read turns nothing off.
    pub fn enabled(&self) -> Vec<&'static AppHook> {
        let disabled = self.disabled().unwrap_or_default();
        HOOKS
            .iter()
            .filter(|hook| !disabled.contains(hook.id))
            .collect()
    }

    /// Settings' rows, and why the choice file cannot be used when it cannot.
    pub fn view(&self) -> (Vec<Value>, Option<String>) {
        let (disabled, notice) = match self.disabled() {
            Ok(disabled) => (disabled, None),
            Err(notice) => (BTreeSet::new(), Some(notice)),
        };
        let rows = HOOKS
            .iter()
            .map(|hook| {
                json!({
                    "id": hook.id,
                    "event": hook.event,
                    "tools": hook.tools,
                    "title": hook.title,
                    "description": hook.description,
                    "enabled": !disabled.contains(hook.id),
                })
            })
            .collect();
        (rows, notice)
    }

    /// The user's switch. An id the app does not ship is refused; an id an older or newer version
    /// left in the file stays there.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        if !HOOKS.iter().any(|hook| hook.id == id) {
            return Err("Unknown hook.".into());
        }
        let mut disabled = match self.disabled() {
            Ok(disabled) => disabled,
            Err(_) => {
                // The user's click replaces a file nobody can read; its bytes are kept beside it.
                let kept = self.path.with_extension("json.bad");
                std::fs::copy(&self.path, kept)
                    .map_err(|_| "The old choices could not be kept, so nothing was changed.")?;
                BTreeSet::new()
            }
        };
        if enabled {
            disabled.remove(id);
        } else {
            disabled.insert(id.to_owned());
        }
        let mut body = serde_json::to_string_pretty(&json!({
            "schemaVersion": 1,
            "disabled": disabled,
        }))
        .map_err(|_| "The choice could not be saved.".to_owned())?;
        body.push('\n');
        super::atomic(&self.path, body.as_bytes(), false)
            .map_err(|_| "The choice could not be saved.".to_owned())
    }
}

/// What the enabled hooks say about one tool call: the most restrictive finding, with the hook it
/// came from. `None` when no hook has anything to say, which is nearly every call.
pub(crate) fn check(
    hooks: &[&'static AppHook],
    event: &str,
    tool: &str,
    arguments: &Value,
) -> Option<(&'static AppHook, Finding)> {
    let mut worst: Option<(&'static AppHook, Finding)> = None;
    for hook in hooks {
        if hook.event != event || !hook.tools.contains(&tool) {
            continue;
        }
        let Some(finding) = (hook.check)(arguments) else {
            continue;
        };
        if worst
            .as_ref()
            .is_none_or(|(_, kept)| finding.decision.rank() > kept.decision.rank())
        {
            worst = Some((hook, finding));
        }
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(command: &str) -> bool {
        irreversible_command(&json!({"command": command}))
            .is_some_and(|finding| finding.decision == Decision::Ask)
    }

    #[test]
    fn commands_that_discard_work_ask_and_their_everyday_neighbours_do_not() {
        for command in [
            "git reset --hard",
            "git reset --hard HEAD~3",
            "git -C repo reset --hard origin/main",
            "cd repo && git clean -fdx",
            "git push --force",
            "git push -f origin main",
            "git push origin +main",
            "git checkout -- .",
            "git restore .",
            "git stash clear",
            "git filter-branch --tree-filter x HEAD",
            "git reflog expire --expire=now --all",
            "rm -rf /",
            "rm -rf ~",
            "rm -fr ./*",
            "sudo rm -rf --no-preserve-root /",
            "rm -rf .git",
            "bash -c \"git reset --hard\"",
            "powershell -Command \"Remove-Item -Recurse -Force C:\\\"",
            "Remove-Item -Recurse -Force $HOME",
            "rd /s /q D:\\",
            "format D:",
            "mkfs.ext4 /dev/sdb1",
            "dd if=/dev/zero of=/dev/sda",
            "dropdb production",
            "psql -c \"DROP TABLE parcels\"",
            "psql -d gis -c 'truncate table roads'",
            "if test -d .git; then git reset --hard; fi",
            "& \"C:\\Program Files\\Git\\bin\\git.exe\" reset --hard",
            "FOO=1 git clean -fd",
        ] {
            assert!(ask(command), "{command} should ask");
        }
        for command in [
            "git status",
            "git reset --soft HEAD~1",
            "git reset HEAD file.txt",
            "git clean -n",
            "git clean -fd --dry-run",
            "git push",
            "git push --force-with-lease",
            "git push origin main",
            "git checkout main",
            "git checkout -b feature",
            "git restore --staged .",
            "git restore src/main.rs",
            "git stash",
            "git stash pop",
            "git commit -m \"undo git reset --hard\"",
            "rm -rf build",
            "rm -rf ./target/debug",
            "rm file.txt",
            "Remove-Item -Recurse -Force node_modules",
            "rd /s /q build",
            "echo git reset --hard",
            "grep -r \"DROP TABLE\" src",
            "psql -c \"select 1\"",
            "psql -f migrations/001.sql",
            "truncate -s 0 app.log",
            "del /s /q *.obj",
            "Remove-Item -Recurse -Force .\\build",
            "cargo fmt",
            "cargo test",
            "",
        ] {
            assert!(!ask(command), "{command} should not ask");
        }
    }

    /// The agent repeats these names to the user, who then looks for them on the settings page.
    #[test]
    fn a_setting_the_agent_is_sent_to_has_the_name_the_page_shows() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let texts = std::fs::read_to_string(root.join("webview/src/i18n/locales/en/settings.json"))
            .expect("the English texts of the settings pages");
        let texts: Value = serde_json::from_str(&texts).unwrap();
        let place = |label: &Value| {
            let page = texts["nav"]["permissions"].as_str().unwrap();
            format!("Settings › {page} › {}", label.as_str().unwrap())
        };
        assert!(settings_note("lock-files").contains(&place(&texts["appChecks"]["title"])));
        let refusal = crate::native::read_deny::ReadDeny::refusal(".env");
        assert!(refusal.contains(&place(&texts["permissions"]["readDeny"]["label"])));
        let offline = crate::native::prompt::mode_message("bypass", false).to_string();
        let network = place(&texts["permissions"]["fullAccessNetwork"]["label"]);
        assert!(offline.contains(network.trim_end_matches(" (Windows)")));
    }

    #[test]
    fn a_lock_file_is_refused_whichever_tool_writes_it_and_its_neighbours_are_not() {
        for arguments in [
            json!({"path": "package-lock.json", "content": "{}"}),
            json!({"path": "web/pnpm-lock.yaml", "old_string": "a", "new_string": "b"}),
            json!({"path": "C:\\repo\\Cargo.lock", "content": ""}),
            json!({"edits": [{"path": "src/a.rs", "content": ""}, {"path": "yarn.lock", "content": ""}]}),
        ] {
            let finding = lock_file_edit(&arguments).unwrap();
            assert_eq!(finding.decision, Decision::Deny, "{arguments}");
            assert!(finding.reason.contains("package manager"));
            assert!(finding.reason.contains(&settings_note("lock-files")));
        }
        for arguments in [
            json!({"path": "package.json", "content": "{}"}),
            json!({"path": "Cargo.toml", "content": ""}),
            json!({"path": "docs/cargo.lock.md", "content": ""}),
            json!({"edits": [{"path": "src/lock.rs", "content": ""}]}),
            json!({}),
        ] {
            assert_eq!(lock_file_edit(&arguments), None, "{arguments}");
        }
    }

    #[test]
    fn a_secret_being_added_asks_without_repeating_it_and_one_already_there_does_not() {
        let key = format!("AKIA{}", "ABCDEFGHIJKLMNOP");
        let token = format!("ghp_{}", "a".repeat(36));
        let block = "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----";
        for (arguments, kind) in [
            (
                json!({"path": ".env", "content": format!("AWS={key}\n")}),
                "an AWS access key",
            ),
            (
                json!({"path": "a.py", "old_string": "x", "new_string": format!("t = '{token}'")}),
                "a GitHub token",
            ),
            (
                json!({"edits": [{"path": "ok.txt", "content": "hello"}, {"path": "id_rsa", "content": block}]}),
                "a private key",
            ),
        ] {
            let finding = secret_in_file(&arguments).unwrap();
            assert_eq!(finding.decision, Decision::Ask);
            assert!(finding.reason.contains(kind), "{}", finding.reason);
            assert!(!finding.reason.contains(&key) && !finding.reason.contains(&token));
        }
        for arguments in [
            json!({"path": "a.txt", "content": "AKIA is a prefix, sk_live_ too"}),
            json!({"path": "a.pem", "content": "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----"}),
            // The line already held the key: this edit does not add it.
            json!({"path": "a.py", "old_string": format!("k = '{key}'"), "new_string": format!("key = '{key}'")}),
            json!({"path": "a.txt"}),
        ] {
            assert_eq!(secret_in_file(&arguments), None, "{arguments}");
        }
    }

    #[test]
    fn every_hook_is_on_until_its_switch_and_a_broken_choice_turns_nothing_off() {
        let home = tempfile::tempdir().unwrap();
        let hooks = AppHooks::at(home.path());
        assert_eq!(hooks.enabled().len(), HOOKS.len());
        assert!(!home.path().join(FILE).exists());

        hooks.set_enabled("lock-files", false).unwrap();
        let on = hooks.enabled();
        assert!(on.iter().all(|hook| hook.id != "lock-files"));
        assert_eq!(on.len(), HOOKS.len() - 1);
        let (rows, notice) = hooks.view();
        assert_eq!(notice, None);
        let row = rows.iter().find(|row| row["id"] == "lock-files").unwrap();
        assert_eq!(row["enabled"], json!(false));
        hooks.set_enabled("lock-files", true).unwrap();
        assert_eq!(hooks.enabled().len(), HOOKS.len());
        assert_eq!(
            hooks.set_enabled("no-such-hook", false).unwrap_err(),
            "Unknown hook."
        );

        // A file nobody can read protects: everything is on, the user is told, nothing is rewritten.
        std::fs::write(home.path().join(FILE), b"not json").unwrap();
        assert_eq!(hooks.enabled().len(), HOOKS.len());
        assert_eq!(hooks.view().1.as_deref(), Some(UNREADABLE));
        assert_eq!(std::fs::read(home.path().join(FILE)).unwrap(), b"not json");
        // The user's switch replaces it, and the old bytes are kept.
        hooks.set_enabled("secrets-in-files", false).unwrap();
        assert_eq!(hooks.view().1, None);
        assert_eq!(
            std::fs::read(home.path().join("native-app-hooks.json.bad")).unwrap(),
            b"not json"
        );
    }

    #[test]
    fn a_check_runs_only_for_its_own_tools_and_the_most_restrictive_finding_wins() {
        let all = HOOKS.iter().collect::<Vec<_>>();
        let lock = json!({"path": "Cargo.lock", "content": "-----BEGIN PRIVATE KEY-----"});
        let (hook, finding) = check(&all, "PreToolUse", "write_file", &lock).unwrap();
        assert_eq!(hook.id, "lock-files");
        assert_eq!(finding.decision, Decision::Deny);
        // Another tool with the same arguments is nobody's business.
        assert!(check(&all, "PreToolUse", "read_file", &lock).is_none());
        assert!(check(&all, "PostToolUse", "write_file", &lock).is_none());
        assert!(check(&[], "PreToolUse", "write_file", &lock).is_none());
        // Ids are stable names: Settings and the choice file use them.
        let mut ids = HOOKS.iter().map(|hook| hook.id).collect::<Vec<_>>();
        ids.dedup();
        assert_eq!(
            ids,
            ["irreversible-commands", "lock-files", "secrets-in-files"]
        );
    }
}
