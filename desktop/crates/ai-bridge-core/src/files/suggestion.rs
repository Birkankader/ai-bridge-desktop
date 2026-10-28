//! The Claude Code `fileSuggestion` setting.
//!
//! Ports `backend/src/core/features/fileSuggestion.ts` and its tests. A user can override how the
//! `@` file-path index is built in the Claude settings:
//!
//! ```json
//! "fileSuggestion": { "type": "command", "command": "<shell command>" }
//! ```
//!
//! The command receives `{"query":"<text>"}` as JSON on stdin and prints newline-separated
//! project-relative file paths. This is the official CLI contract, so a setting that works in
//! `claude` works here (CLI equivalence, CLAUDE.md). The CLI caps the output at 15 results.
//!
//! The command is a free-form shell string, so it goes to a shell instead of being spawned as
//! argv, and to bash in particular, as in the CLI: `/bin/bash` (else `/bin/sh`) on POSIX, Git
//! Bash on Windows. With no Git Bash on Windows there is no shell to run it, and the caller falls
//! back to the built-in index.
//!
//! This is the one place a process here is started with a piped stdin, which
//! [`crate::cli::command::Command`] does not offer, so it uses `tokio::process` directly: the same
//! 5 s timeout and the same kill of the shell that Node's `spawn(..., { timeout })` had.

use crate::cli::augmented_path::augmented_env;
use crate::cli::command::Command as CliCommand;
use crate::cli::Env;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The CLI caps `fileSuggestion` output at 15 results.
pub const FILE_SUGGESTION_RESULT_CAP: usize = 15;

/// How long to wait for the command before giving up.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

/// `{ type: 'command', command }`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSuggestionConfig {
    pub command: String,
}

/// `parseFileSuggestion`: the usable command config of merged Claude settings, or `None` when
/// it is absent or malformed (the caller then uses the built-in index).
pub fn parse_file_suggestion(settings: &Map<String, Value>) -> Option<FileSuggestionConfig> {
    let config = settings.get("fileSuggestion")?.as_object()?;
    if config.get("type").and_then(Value::as_str) != Some("command") {
        return None;
    }
    let command = config.get("command")?.as_str()?;
    if command.trim().is_empty() {
        return None;
    }
    Some(FileSuggestionConfig {
        command: command.to_owned(),
    })
}

/// The shell to run the command with and its leading arguments.
struct SuggestionShell {
    program: PathBuf,
    args: Vec<String>,
}

/// `resolveSuggestionShell`
async fn resolve_suggestion_shell() -> Option<SuggestionShell> {
    if cfg!(windows) {
        let bash = find_git_bash_on_windows().await?;
        return Some(SuggestionShell {
            program: bash,
            args: vec!["-c".into()],
        });
    }
    let program = if Path::new("/bin/bash").exists() {
        "/bin/bash"
    } else {
        "/bin/sh"
    };
    Some(SuggestionShell {
        program: PathBuf::from(program),
        args: vec!["-c".into()],
    })
}

/// Git Bash from the resolved `git` (the Git for Windows layout:
/// `<root>\cmd\git.exe` gives `<root>\bin\bash.exe`).
async fn find_git_bash_on_windows() -> Option<PathBuf> {
    let output = CliCommand::new("where", vec!["git".into()])
        .exec()
        .await
        .ok()?;
    let git_exe = output
        .stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .to_owned();
    let git_root = Path::new(&git_exe).parent()?.parent()?.to_path_buf();
    [
        git_root.join("bin").join("bash.exe"),
        git_root.join("usr").join("bin").join("bash.exe"),
    ]
    .into_iter()
    .find(|candidate| candidate.exists())
}

/// What the command printed as paths: trimmed, blank lines dropped, at most `limit`.
pub fn parse_command_output(stdout: &str, limit: usize) -> Vec<String> {
    stdout
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(limit)
        .map(str::to_owned)
        .collect()
}

/// `runFileSuggestionCommand`: run `command` for `query` in `working_dir` and return the
/// project-relative paths it prints, at most `limit`. Fails when no shell is available, the
/// command exits non-zero, or it exceeds the timeout.
pub async fn run_file_suggestion_command(
    command: &str,
    query: &str,
    working_dir: &str,
    limit: usize,
) -> Result<Vec<String>, String> {
    let shell = resolve_suggestion_shell()
        .await
        .ok_or_else(|| "No shell available to run fileSuggestion command".to_owned())?;

    // The same environment the CLI hands its hooks, project root included, on top of ours.
    let env: Env = augmented_env(Some(&Env::new().with("CLAUDE_PROJECT_DIR", working_dir)));

    let mut child = tokio::process::Command::new(&shell.program);
    child
        .args(&shell.args)
        .arg(command)
        .current_dir(working_dir)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (name, value) in env.iter() {
        child.env(name, value);
    }
    #[cfg(windows)]
    child.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let mut child = child.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let payload = serde_json::json!({ "query": query }).to_string();
    let run = async {
        // A command that never reads stdin and exits makes this write fail with a broken pipe;
        // the exit status decides success or failure, not the write.
        let feed = async {
            if let Some(mut pipe) = stdin.take() {
                let _ = pipe.write_all(payload.as_bytes()).await;
                let _ = pipe.shutdown().await;
            }
        };
        let read_out = async {
            let mut bytes = Vec::new();
            if let Some(pipe) = stdout.as_mut() {
                let _ = pipe.read_to_end(&mut bytes).await;
            }
            bytes
        };
        let read_err = async {
            let mut bytes = Vec::new();
            if let Some(pipe) = stderr.as_mut() {
                let _ = pipe.read_to_end(&mut bytes).await;
            }
            bytes
        };
        let (_, out, err) = tokio::join!(feed, read_out, read_err);
        let status = child.wait().await;
        (status, out, err)
    };

    match tokio::time::timeout(COMMAND_TIMEOUT, run).await {
        Err(_) => {
            // Dropping the future dropped the child; make sure it is gone.
            let _ = child.start_kill();
            Err("fileSuggestion command timed out".to_owned())
        }
        Ok((Err(error), _, _)) => Err(error.to_string()),
        Ok((Ok(status), out, err)) => {
            if status.success() {
                let text = String::from_utf8_lossy(&out);
                Ok(parse_command_output(&text, limit))
            } else {
                let code = status
                    .code()
                    .map_or_else(|| "null".to_owned(), |c| c.to_string());
                Err(format!(
                    "fileSuggestion command exited with code {code}: {}",
                    String::from_utf8_lossy(&err).trim()
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn returns_the_command_config_for_a_valid_type_command_object() {
        let cfg = parse_file_suggestion(&settings(
            json!({ "fileSuggestion": { "type": "command", "command": "git ls-files" } }),
        ));
        assert_eq!(
            cfg,
            Some(FileSuggestionConfig {
                command: "git ls-files".into()
            })
        );
    }

    #[test]
    fn returns_none_when_file_suggestion_is_absent() {
        assert_eq!(parse_file_suggestion(&settings(json!({}))), None);
    }

    #[test]
    fn returns_none_when_the_type_is_not_command() {
        let cfg = parse_file_suggestion(&settings(
            json!({ "fileSuggestion": { "type": "other", "command": "x" } }),
        ));
        assert_eq!(cfg, None);
    }

    #[test]
    fn returns_none_when_the_command_is_missing_or_blank() {
        assert_eq!(
            parse_file_suggestion(&settings(
                json!({ "fileSuggestion": { "type": "command" } })
            )),
            None
        );
        assert_eq!(
            parse_file_suggestion(&settings(
                json!({ "fileSuggestion": { "type": "command", "command": "   " } })
            )),
            None
        );
        assert_eq!(
            parse_file_suggestion(&settings(
                json!({ "fileSuggestion": { "type": "command", "command": 7 } })
            )),
            None
        );
    }

    #[test]
    fn returns_none_when_file_suggestion_is_not_an_object() {
        assert_eq!(
            parse_file_suggestion(&settings(json!({ "fileSuggestion": "git ls-files" }))),
            None
        );
        assert_eq!(
            parse_file_suggestion(&settings(json!({ "fileSuggestion": ["a"] }))),
            None
        );
    }

    #[test]
    fn output_is_trimmed_blank_lines_are_dropped_and_the_limit_applies() {
        assert_eq!(parse_command_output("a\n\n  b  \n", 20), vec!["a", "b"]);
        assert_eq!(parse_command_output("a\r\nb\r\n", 20), vec!["a", "b"]);
        assert_eq!(
            parse_command_output("a\nb\nc\nd\ne\n", 3),
            vec!["a", "b", "c"]
        );
        assert!(parse_command_output("", 3).is_empty());
    }

    // The command runs under a real shell: bash on POSIX, Git Bash on Windows. On Windows these
    // only run where Git for Windows is installed (the developer machine), as in the Node suite
    // that skipped them there.
    async fn shell_available() -> bool {
        resolve_suggestion_shell().await.is_some()
    }

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("temp dir")
    }

    #[tokio::test]
    async fn parses_newline_separated_file_paths_from_stdout() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        let out = run_file_suggestion_command(
            "printf 'src/a.ts\\nsrc/b.ts\\n'",
            "a",
            dir.path().to_str().unwrap(),
            20,
        )
        .await
        .unwrap();
        assert_eq!(out, vec!["src/a.ts", "src/b.ts"]);
    }

    #[tokio::test]
    async fn passes_the_query_to_the_command_as_json_on_stdin() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        // `cat` echoes stdin back, so the parsed output is the JSON payload itself.
        let out = run_file_suggestion_command("cat", "hello", dir.path().to_str().unwrap(), 20)
            .await
            .unwrap();
        assert_eq!(out, vec![r#"{"query":"hello"}"#]);
    }

    #[tokio::test]
    async fn caps_the_result_at_the_given_limit() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        let out = run_file_suggestion_command(
            "printf 'a\\nb\\nc\\nd\\ne\\n'",
            "",
            dir.path().to_str().unwrap(),
            3,
        )
        .await
        .unwrap();
        assert_eq!(out, vec!["a", "b", "c"]);
    }

    #[tokio::test]
    async fn injects_claude_project_dir_set_to_the_working_dir() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        let wd = dir.path().to_str().unwrap().to_owned();
        let out =
            run_file_suggestion_command("printf '%s\\n' \"$CLAUDE_PROJECT_DIR\"", "", &wd, 20)
                .await
                .unwrap();
        assert_eq!(out, vec![wd]);
    }

    #[tokio::test]
    async fn drops_blank_lines_and_trims_whitespace() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        let out = run_file_suggestion_command(
            "printf 'a\\n\\n  b  \\n'",
            "",
            dir.path().to_str().unwrap(),
            20,
        )
        .await
        .unwrap();
        assert_eq!(out, vec!["a", "b"]);
    }

    #[tokio::test]
    async fn fails_when_the_command_exits_non_zero() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        let error = run_file_suggestion_command("exit 3", "", dir.path().to_str().unwrap(), 20)
            .await
            .unwrap_err();
        assert!(error.contains("exited with code 3"), "{error}");
    }

    #[tokio::test]
    async fn a_command_that_never_reads_stdin_still_succeeds() {
        if !shell_available().await {
            return;
        }
        let dir = temp_dir();
        let out = run_file_suggestion_command(
            "printf 'x.ts\\n'",
            &"q".repeat(200_000),
            dir.path().to_str().unwrap(),
            20,
        )
        .await
        .unwrap();
        assert_eq!(out, vec!["x.ts"]);
    }
}
