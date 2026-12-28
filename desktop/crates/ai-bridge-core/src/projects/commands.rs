//! The commands a project offers in the chat header: run the tests, build it, start it.
//!
//! Two lists, kept apart on purpose:
//!
//! * the user's own commands, stored in `~/.ai-bridge/projects.json` ([`super::ProjectsStore`]) and
//!   never read from the project;
//! * [`detect`]: what the project's own build files say it can do. They are only offered. Nothing here
//!   starts a program, and the window runs a command only when the user clicks it, with its text in
//!   sight. A script's name is all that is taken from a `package.json`, never its content, and only a
//!   name that cannot be read as anything else by a shell.

use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;

/// The most commands of the user's own one project keeps.
pub const MAX_COMMANDS: usize = 30;
/// The longest name and the longest command line, in characters.
pub const MAX_NAME: usize = 80;
pub const MAX_COMMAND: usize = 2000;
/// The most commands that are offered from the project's build files.
const MAX_FOUND: usize = 8;
/// A build file larger than this is not one a person wrote.
const MAX_BUILD_FILE: u64 = 1024 * 1024;

/// One command of the user's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectCommand {
    pub id: String,
    pub name: String,
    pub command: String,
}

impl ProjectCommand {
    /// A stored entry, or `None` when it could not be run or named.
    pub fn from_value(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str);
        let (name, command) = checked(text("name")?, text("command")?).ok()?;
        let id = text("id").filter(|id| !id.is_empty())?;
        Some(Self {
            id: id.to_owned(),
            name,
            command,
        })
    }
}

/// What the user typed as a name and a command line, trimmed, or why it cannot be kept.
pub fn checked(name: &str, command: &str) -> Result<(String, String), &'static str> {
    let (name, command) = (name.trim(), command.trim());
    if name.is_empty() || command.is_empty() {
        return Err("A command needs a name and a command line");
    }
    if name.chars().count() > MAX_NAME || command.chars().count() > MAX_COMMAND {
        return Err("The name or the command line is too long");
    }
    if name.chars().chain(command.chars()).any(char::is_control) {
        return Err("A command is one line");
    }
    Ok((name.to_owned(), command.to_owned()))
}

/// What a command found in a project does. The window names it in the user's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandKind {
    Test,
    Build,
    Start,
    Lint,
}

/// A command the project's build files suggest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundCommand {
    pub kind: CommandKind,
    pub command: String,
}

/// The commands the build files at the top of `dir` suggest, the tests first. Reads a few small
/// files and starts nothing.
pub fn detect(dir: &Path) -> Vec<FoundCommand> {
    use CommandKind::{Build, Start, Test};
    let mut found: Vec<FoundCommand> = Vec::new();
    let mut add = |kind: CommandKind, command: &str| {
        found.push(FoundCommand {
            kind,
            command: command.to_owned(),
        });
    };
    for (kind, command) in package_scripts(dir) {
        add(kind, &command);
    }
    if dir.join("Cargo.toml").is_file() {
        add(Test, "cargo test");
        add(Build, "cargo build");
        if dir.join("src/main.rs").is_file() {
            add(Start, "cargo run");
        }
    }
    if dir.join("go.mod").is_file() {
        add(Test, "go test ./...");
        add(Build, "go build ./...");
    }
    if let Some(runnable) = dotnet(dir) {
        add(Test, "dotnet test");
        add(Build, "dotnet build");
        if runnable {
            add(Start, "dotnet run");
        }
    }
    if dir.join("pom.xml").is_file() {
        let program = wrapper(dir, "mvnw", "mvnw.cmd").unwrap_or("mvn");
        add(Test, &format!("{program} test"));
        add(Build, &format!("{program} package"));
    }
    if ["build.gradle", "build.gradle.kts"]
        .iter()
        .any(|name| dir.join(name).is_file())
    {
        let program = wrapper(dir, "gradlew", "gradlew.bat").unwrap_or("gradle");
        add(Test, &format!("{program} test"));
        add(Build, &format!("{program} build"));
    }
    if uses_pytest(dir) {
        add(Test, "python -m pytest");
    }
    // The tests of every toolchain first, then what builds, starts and checks it.
    found.sort_by_key(|entry| entry.kind as u8);
    found.truncate(MAX_FOUND);
    found
}

fn read_small(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BUILD_FILE {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// A script's name goes into a command line, so it must read as one plain word in every shell.
fn is_plain_script_name(name: &str) -> bool {
    !name.starts_with('-')
        && !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-'))
}

fn package_scripts(dir: &Path) -> Vec<(CommandKind, String)> {
    let Some(package) = read_small(&dir.join("package.json"))
        .and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok())
    else {
        return Vec::new();
    };
    let empty = Map::new();
    let scripts = package
        .get("scripts")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let manager = package_manager(dir, &package);
    let wanted: [(CommandKind, &[&str]); 4] = [
        (CommandKind::Test, &["test", "test:unit"]),
        (CommandKind::Build, &["build"]),
        (CommandKind::Start, &["dev", "start", "serve"]),
        (CommandKind::Lint, &["lint"]),
    ];
    wanted
        .into_iter()
        .filter_map(|(kind, names)| {
            let name = names.iter().find(|name| {
                scripts
                    .get(**name)
                    .and_then(Value::as_str)
                    // `npm init` writes a test script that only says there is none.
                    .is_some_and(|script| !script.contains("no test specified"))
            })?;
            is_plain_script_name(name).then(|| (kind, format!("{manager} run {name}")))
        })
        .collect()
}

/// The package manager the project names, else the one whose lock file is there, else npm.
fn package_manager(dir: &Path, package: &Value) -> &'static str {
    const KNOWN: [&str; 4] = ["npm", "pnpm", "yarn", "bun"];
    let named = package
        .get("packageManager")
        .and_then(Value::as_str)
        .and_then(|value| value.split('@').next());
    if let Some(known) = KNOWN.into_iter().find(|known| Some(*known) == named) {
        return known;
    }
    [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
    ]
    .into_iter()
    .find(|(file, _)| dir.join(file).is_file())
    .map_or("npm", |(_, manager)| manager)
}

/// Whether there is a .NET solution or project here, and then whether it is one `dotnet run` starts.
fn dotnet(dir: &Path) -> Option<bool> {
    let mut any = false;
    let mut projects = 0;
    for entry in std::fs::read_dir(dir).ok()?.flatten().take(2000) {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.ends_with(".sln") || name.ends_with(".slnx") {
            any = true;
        } else if name.ends_with(".csproj") || name.ends_with(".fsproj") {
            any = true;
            projects += 1;
        }
    }
    any.then_some(projects == 1)
}

/// The build tool the project brings along, as this system's shell starts it.
fn wrapper(dir: &Path, unix: &str, windows: &str) -> Option<&'static str> {
    let name = if cfg!(windows) { windows } else { unix };
    if !dir.join(name).is_file() {
        return None;
    }
    Some(match name {
        "mvnw" => "./mvnw",
        "mvnw.cmd" => ".\\mvnw.cmd",
        "gradlew" => "./gradlew",
        _ => ".\\gradlew.bat",
    })
}

fn uses_pytest(dir: &Path) -> bool {
    dir.join("pytest.ini").is_file()
        || dir.join("conftest.py").is_file()
        || read_small(&dir.join("pyproject.toml")).is_some_and(|text| text.contains("pytest"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn lines(dir: &tempfile::TempDir) -> Vec<(CommandKind, String)> {
        detect(dir.path())
            .into_iter()
            .map(|found| (found.kind, found.command))
            .collect()
    }

    #[test]
    fn a_package_json_offers_its_usual_scripts_with_its_own_package_manager() {
        let dir = project(&[
            (
                "package.json",
                r#"{"scripts":{"test":"vitest","build":"vite build","dev":"vite","start":"node .","lint":"eslint","deploy":"rm -rf /"}}"#,
            ),
            ("pnpm-lock.yaml", ""),
        ]);
        assert_eq!(
            lines(&dir),
            [
                (CommandKind::Test, "pnpm run test".to_owned()),
                (CommandKind::Build, "pnpm run build".to_owned()),
                (CommandKind::Start, "pnpm run dev".to_owned()),
                (CommandKind::Lint, "pnpm run lint".to_owned()),
            ]
        );
    }

    #[test]
    fn the_named_package_manager_wins_over_a_lock_file_and_an_unknown_one_is_not_run() {
        let named = project(&[
            (
                "package.json",
                r#"{"packageManager":"yarn@4.1.0","scripts":{"build":"x"}}"#,
            ),
            ("pnpm-lock.yaml", ""),
        ]);
        assert_eq!(lines(&named)[0].1, "yarn run build");
        let unknown = project(&[(
            "package.json",
            r#"{"packageManager":"evil & calc@1","scripts":{"build":"x"}}"#,
        )]);
        assert_eq!(lines(&unknown)[0].1, "npm run build");
    }

    #[test]
    fn npms_placeholder_is_not_a_test_and_a_broken_file_offers_nothing() {
        let placeholder = project(&[(
            "package.json",
            r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#,
        )]);
        assert!(lines(&placeholder).is_empty());
        assert!(lines(&project(&[("package.json", "{ not json")])).is_empty());
        assert!(lines(&project(&[])).is_empty());
    }

    #[test]
    fn the_tests_of_every_toolchain_come_first() {
        let dir = project(&[
            ("package.json", r#"{"scripts":{"build":"x","test":"y"}}"#),
            ("Cargo.toml", "[package]"),
            ("src/main.rs", "fn main() {}"),
        ]);
        let found = lines(&dir);
        assert_eq!(found[0].1, "npm run test");
        assert_eq!(found[1].1, "cargo test");
        assert!(found.contains(&(CommandKind::Start, "cargo run".to_owned())));
    }

    #[test]
    fn other_toolchains_are_known_by_their_build_files() {
        assert_eq!(lines(&project(&[("go.mod", "")]))[0].1, "go test ./...");
        assert_eq!(
            lines(&project(&[("pyproject.toml", "[tool.pytest.ini_options]")]))[0].1,
            "python -m pytest"
        );
        let app = lines(&project(&[("App.csproj", "")]));
        assert!(app.contains(&(CommandKind::Start, "dotnet run".to_owned())));
        // A solution of several projects does not say which one starts.
        let solution = lines(&project(&[("App.sln", "")]));
        assert_eq!(solution.len(), 2);
        assert_eq!(lines(&project(&[("pom.xml", "")]))[0].1, "mvn test");
        let wrapped = project(&[
            ("build.gradle.kts", ""),
            ("gradlew", ""),
            ("gradlew.bat", ""),
        ]);
        let expected = if cfg!(windows) {
            ".\\gradlew.bat test"
        } else {
            "./gradlew test"
        };
        assert_eq!(lines(&wrapped)[0].1, expected);
    }

    #[test]
    fn a_command_is_one_named_line() {
        assert_eq!(
            checked(" Test ", " npm test "),
            Ok(("Test".to_owned(), "npm test".to_owned()))
        );
        assert!(checked("", "npm test").is_err());
        assert!(checked("Test", "  ").is_err());
        assert!(checked("Test", "a\nb").is_err());
        assert!(checked("Test", &"x".repeat(MAX_COMMAND + 1)).is_err());
    }
}
