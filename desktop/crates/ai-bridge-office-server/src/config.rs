//! The command line and environment of the server (docs/desktop/OFFICE.md, "The server"). A flag
//! wins over its environment variable, which wins over the default.

use std::fmt;
use std::path::PathBuf;

use crate::catalog::{MAX_PRICE_PERCENT, MIN_PRICE_PERCENT};

pub const DEFAULT_LISTEN: &str = "0.0.0.0:7420";
pub const DEFAULT_DATA: &str = "./office-data";
pub const ENV_LISTEN: &str = "AI_BRIDGE_OFFICE_LISTEN";
pub const ENV_DATA: &str = "AI_BRIDGE_OFFICE_DATA";
pub const ENV_ADMIN_PASSWORD: &str = "AI_BRIDGE_OFFICE_ADMIN_PASSWORD";
pub const ENV_PRICE_PERCENT: &str = "AI_BRIDGE_OFFICE_PRICE_PERCENT";
pub const DEFAULT_PRICE_PERCENT: u32 = 100;

pub const USAGE: &str = "\
ai-bridge-office-server: who is at their desk, the daily token leaderboard and the desk shop of
AI Bridge.

Usage: ai-bridge-office-server [options]

Options:
  --listen <addr>                 Address and port to listen on (default 0.0.0.0:7420)
                                  [env AI_BRIDGE_OFFICE_LISTEN]
  --data <dir>                    Folder of office.json (default ./office-data)
                                  [env AI_BRIDGE_OFFICE_DATA]
  --admin-password-file <file>    File holding the admin page's password; without one the admin
                                  page opens only from this machine
                                  [env AI_BRIDGE_OFFICE_ADMIN_PASSWORD holds the password itself]
  --price-percent <n>             Every shop price at n percent of the built-in one, 1 to 10000
                                  (default 100) [env AI_BRIDGE_OFFICE_PRICE_PERCENT]
  --version                       Print the version and exit
  --help                          Print this help and exit

The log level follows RUST_LOG (default info).
";

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Run(Config),
    Version,
    Help,
}

/// How the server runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Where to listen, as given; a host name is resolved when binding.
    pub listen: String,
    pub data: PathBuf,
    pub admin: AdminPassword,
    /// Every shop price at this percent of the built-in one.
    pub price_percent: u32,
}

/// Where the admin password comes from.
#[derive(Clone, PartialEq, Eq)]
pub enum AdminPassword {
    None,
    File(PathBuf),
    Value(String),
}

/// Never prints the password itself, so a config in a log or a panic does not give it away.
impl fmt::Debug for AdminPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdminPassword::None => f.write_str("None"),
            AdminPassword::File(path) => f.debug_tuple("File").field(path).finish(),
            AdminPassword::Value(_) => f.write_str("Value(<hidden>)"),
        }
    }
}

impl AdminPassword {
    /// The password, read from its file when it has one. Only the line ending at the end of the file
    /// (and a byte order mark Notepad writes) is taken off; an empty password is refused, since it
    /// would look set and keep nobody out.
    pub fn resolve(&self) -> Result<Option<String>, String> {
        match self {
            AdminPassword::None => Ok(None),
            AdminPassword::Value(value) => Ok(Some(value.clone())),
            AdminPassword::File(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    format!(
                        "cannot read the admin password file {}: {e}",
                        path.display()
                    )
                })?;
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                let password = text.trim_end_matches(['\r', '\n']);
                if password.is_empty() {
                    return Err(format!(
                        "the admin password file {} is empty",
                        path.display()
                    ));
                }
                Ok(Some(password.to_string()))
            }
        }
    }
}

/// Reads the arguments (without the program name) and the environment through `env`.
pub fn parse<I, F>(args: I, env: F) -> Result<Command, String>
where
    I: IntoIterator<Item = String>,
    F: Fn(&str) -> Option<String>,
{
    let mut listen = None;
    let mut data = None;
    let mut password_file = None;
    let mut price_percent = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_string(), Some(value.to_string()))
            }
            _ => (arg, None),
        };
        let slot = match flag.as_str() {
            "--version" | "-V" => return Ok(Command::Version),
            "--help" | "-h" => return Ok(Command::Help),
            "--listen" => &mut listen,
            "--data" => &mut data,
            "--admin-password-file" => &mut password_file,
            "--price-percent" => &mut price_percent,
            other => return Err(format!("unknown argument: {other}")),
        };
        let value = match inline {
            Some(value) => value,
            None => args.next().ok_or_else(|| format!("{flag} needs a value"))?,
        };
        if value.is_empty() {
            return Err(format!("{flag} needs a value"));
        }
        *slot = Some(value);
    }
    let from_env = |name: &str| env(name).filter(|value| !value.is_empty());
    let admin = match (password_file, from_env(ENV_ADMIN_PASSWORD)) {
        (Some(file), _) => AdminPassword::File(PathBuf::from(file)),
        (None, Some(value)) => AdminPassword::Value(value),
        (None, None) => AdminPassword::None,
    };
    let price_percent = match price_percent.or_else(|| from_env(ENV_PRICE_PERCENT)) {
        None => DEFAULT_PRICE_PERCENT,
        Some(text) => text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| (MIN_PRICE_PERCENT..=MAX_PRICE_PERCENT).contains(n))
            .ok_or_else(|| {
                format!(
                    "--price-percent must be a whole number from {MIN_PRICE_PERCENT} to {MAX_PRICE_PERCENT}, not {text}"
                )
            })?,
    };
    Ok(Command::Run(Config {
        listen: listen
            .or_else(|| from_env(ENV_LISTEN))
            .unwrap_or_else(|| DEFAULT_LISTEN.to_string()),
        data: PathBuf::from(
            data.or_else(|| from_env(ENV_DATA))
                .unwrap_or_else(|| DEFAULT_DATA.to_string()),
        ),
        admin,
        price_percent,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn run(args: &[&str], env: &[(&str, &str)]) -> Result<Command, String> {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        parse(args.iter().map(|a| a.to_string()), |name| {
            env.get(name).cloned()
        })
    }

    fn config(args: &[&str], env: &[(&str, &str)]) -> Config {
        match run(args, env).unwrap() {
            Command::Run(config) => config,
            other => panic!("not a run: {other:?}"),
        }
    }

    #[test]
    fn defaults() {
        let config = config(&[], &[]);
        assert_eq!(config.listen, "0.0.0.0:7420");
        assert_eq!(config.data, PathBuf::from("./office-data"));
        assert_eq!(config.admin, AdminPassword::None);
        assert_eq!(config.price_percent, 100);
    }

    #[test]
    fn the_price_percent_is_a_whole_number_in_range() {
        assert_eq!(config(&["--price-percent", "25"], &[]).price_percent, 25);
        assert_eq!(
            config(&[], &[(ENV_PRICE_PERCENT, "300")]).price_percent,
            300
        );
        assert_eq!(
            config(&["--price-percent=50"], &[(ENV_PRICE_PERCENT, "300")]).price_percent,
            50
        );
        for bad in ["0", "10001", "-5", "1.5", "lots"] {
            assert!(
                run(&["--price-percent", bad], &[])
                    .unwrap_err()
                    .contains("--price-percent"),
                "{bad} was taken"
            );
        }
    }

    #[test]
    fn flags_win_over_the_environment() {
        let env = [
            (ENV_LISTEN, "127.0.0.1:1"),
            (ENV_DATA, "/env/data"),
            (ENV_ADMIN_PASSWORD, "from-env"),
        ];
        let from_env = config(&[], &env);
        assert_eq!(from_env.listen, "127.0.0.1:1");
        assert_eq!(from_env.data, PathBuf::from("/env/data"));
        assert_eq!(from_env.admin, AdminPassword::Value("from-env".into()));

        let flags = config(
            &[
                "--listen",
                "127.0.0.1:2",
                "--data=/flag/data",
                "--admin-password-file",
                "pw.txt",
            ],
            &env,
        );
        assert_eq!(flags.listen, "127.0.0.1:2");
        assert_eq!(flags.data, PathBuf::from("/flag/data"));
        assert_eq!(flags.admin, AdminPassword::File("pw.txt".into()));
    }

    #[test]
    fn an_empty_environment_variable_counts_as_unset() {
        let config = config(&[], &[(ENV_LISTEN, ""), (ENV_ADMIN_PASSWORD, "")]);
        assert_eq!(config.listen, DEFAULT_LISTEN);
        assert_eq!(config.admin, AdminPassword::None);
    }

    #[test]
    fn version_help_and_mistakes() {
        assert_eq!(run(&["--version"], &[]), Ok(Command::Version));
        assert_eq!(run(&["--data", "x", "-h"], &[]), Ok(Command::Help));
        assert!(run(&["--port", "1"], &[]).unwrap_err().contains("--port"));
        assert!(run(&["--listen"], &[])
            .unwrap_err()
            .contains("needs a value"));
        assert!(run(&["--data="], &[])
            .unwrap_err()
            .contains("needs a value"));
    }

    #[test]
    fn the_password_is_read_from_its_file_without_the_line_ending() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pw");
        std::fs::write(&path, "\u{feff}s3cret pass\r\n").unwrap();
        let read = AdminPassword::File(path.clone()).resolve().unwrap();
        assert_eq!(read.as_deref(), Some("s3cret pass"));
        std::fs::write(&path, "\n").unwrap();
        assert!(AdminPassword::File(path)
            .resolve()
            .unwrap_err()
            .contains("empty"));
        let missing = AdminPassword::File(dir.path().join("none")).resolve();
        assert!(missing.unwrap_err().contains("cannot read"));
        assert_eq!(AdminPassword::None.resolve(), Ok(None));
    }

    #[test]
    fn debug_hides_the_password() {
        let shown = format!("{:?}", AdminPassword::Value("hunter2".into()));
        assert!(!shown.contains("hunter2"));
    }
}
