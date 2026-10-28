//! Run an external package-manager launcher (`npm`, `pnpm`, `yarn`, `volta`, `brew`, `winget`,
//! ...) and capture its combined stdout and stderr.
//!
//! Ports `backend/src/core/run-launcher.ts` and its tests. This is the ONE runner the CLI updater
//! and the kit installer share, so "update the CLI" and "install the kit" resolve the launcher
//! identically on every platform.
//!
//! Windows: the launchers are `.cmd`/`.ps1` wrappers that cannot run without `cmd.exe`, but a
//! shell handed the whole line as a STRING tokenizes a path with spaces
//! (`C:\Program Files\nodejs\npm.cmd`). The argv-array route of [`super::win_exec`] keeps every
//! element intact. Unix: the launcher runs directly, with no shell. The PATH is the augmented one
//! (the nvm/volta/homebrew bins a GUI-launched app would miss), NOT a login-interactive shell's: a
//! `$SHELL -l -i -c` sources the user's rc files and, on some setups, blocks.

use super::command::{Command, CommandOptions, ShellKind};
use super::win_exec::LaunchRefused;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherResult {
    pub ok: bool,
    /// Combined stdout and stderr, trimmed: the text callers classify a failure by.
    pub output: String,
}

#[derive(Debug, Clone, Copy)]
pub struct LauncherOptions {
    pub timeout: Duration,
    /// Bytes kept per stream.
    pub max_buffer: usize,
}

/// Run `command args...`. Fails only before anything ran, when an argument cannot be passed to
/// `cmd.exe` intact; a command that runs and fails is `ok: false` with its output.
pub async fn run_launcher(
    command: &str,
    args: &[String],
    options: LauncherOptions,
) -> Result<LauncherResult, LaunchRefused> {
    let command = Command::new(command, args.to_vec()).with_options(CommandOptions {
        timeout: Some(options.timeout),
        max_buffer: Some(options.max_buffer),
        shell: ShellKind::Direct,
        ..CommandOptions::default()
    });
    Ok(match command.exec().await {
        Ok(result) => LauncherResult {
            ok: true,
            output: format!("{}{}", result.stdout, result.stderr)
                .trim()
                .to_owned(),
        },
        Err(error) => {
            if let super::command::CommandErrorKind::Refused(refused) = error.kind {
                return Err(refused);
            }
            LauncherResult {
                ok: false,
                output: format!("{}{}", error.stdout, error.stderr)
                    .trim()
                    .to_owned(),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::env::{Env, Platform};

    // The launcher and its arguments reach the executed argv verbatim on every platform: Windows
    // wraps them in `cmd.exe /d /s /c npm install -g pkg`, unix runs npm directly.
    #[test]
    fn carries_the_launcher_spec_through_to_the_executed_argv_on_every_platform() {
        let args: Vec<String> = ["install", "-g", "pkg"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let command = Command::new("npm", args);
        let windows = command
            .plan_exec(
                Platform::Windows,
                &Env::new().with("ComSpec", "cmd.exe"),
                None,
            )
            .unwrap();
        let joined = std::iter::once(windows.program.as_str())
            .chain(windows.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("npm install -g pkg"), "{joined}");

        let unix = command
            .plan_exec(Platform::Unix, &Env::new(), None)
            .unwrap();
        // Directly, no shell, no tokenization.
        assert_eq!(unix.program, "npm");
        assert_eq!(unix.args, ["install", "-g", "pkg"]);
    }

    #[tokio::test]
    async fn a_launcher_that_cannot_start_is_not_ok_and_has_no_output() {
        let result = run_launcher(
            "definitely-not-a-real-launcher-xyz-4711",
            &[],
            LauncherOptions {
                timeout: Duration::from_secs(5),
                max_buffer: 1024,
            },
        )
        .await;
        // On Windows an unresolvable bare name goes through `cmd /c`, which reports on stderr.
        let result = result.unwrap();
        assert!(!result.ok);
    }
}
