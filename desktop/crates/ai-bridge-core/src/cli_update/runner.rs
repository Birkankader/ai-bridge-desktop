//! The two things the updater runs outside the app: the registry lookup of the available versions,
//! and the update command itself. Behind a trait so the handlers are tested without npm, without a
//! network and without touching the installed CLI.
//!
//! Ports `fetchDistTags` of `backend/src/core/handlers/getCliUpdateInfo.ts` and `runUpdateSpec` of
//! `backend/src/core/handlers/updateCli.ts`.
//!
//! * The versions come from `npm view @anthropic-ai/claude-code dist-tags --json`: an official read
//!   command (CLAUDE.md: prefer the documented CLI over private protocols). Windows runs `npm`
//!   (`npm.cmd`) through the cmd.exe argv-array launcher of [`crate::cli::command`]; the others run
//!   it directly. 15 second limit; any failure is "no versions".
//! * The update command runs through [`run_launcher`] for every package manager except the native
//!   installer. Its bare `claude update` goes through [`CliContext::exec`] with `strict_launcher`
//!   (the `shell: false` of `Claude.exec`): on Windows a CLI installed under `C:\Program Files\...`
//!   is run from its resolved path, never through a shell that would tokenize the space.

use super::plan::{parse_dist_tags, DistTags, UpdateCommand, CLAUDE_NPM_PACKAGE};
use crate::cli::command::{Command, CommandOptions, ShellKind};
use crate::cli::run_launcher::{run_launcher, LauncherOptions};
use crate::cli::{CliContext, ExecOptions};
use async_trait::async_trait;
use std::time::Duration;

/// `UPDATE_TIMEOUT_MS`
pub const UPDATE_TIMEOUT: Duration = Duration::from_secs(180);
/// `UPDATE_MAX_BUFFER`
pub const UPDATE_MAX_BUFFER: usize = 10 * 1024 * 1024;
/// `timeout: 15000` of `fetchDistTags`
pub const DIST_TAGS_TIMEOUT: Duration = Duration::from_secs(15);

/// What an update command printed and whether it succeeded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateOutput {
    pub ok: bool,
    /// Combined stdout and stderr, trimmed: the text a failure is classified and reported by.
    pub output: String,
}

/// An update command that could not even be started (an argument cmd.exe cannot carry intact).
/// The text goes to the user as the update's error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct RunnerError(pub String);

#[async_trait]
pub trait UpdateRunner: Send + Sync {
    /// The npm registry's `stable` and `latest` dist-tags of the CLI. `None`s when the lookup fails
    /// for any reason (no npm, offline, bad JSON).
    async fn dist_tags(&self) -> DistTags;

    /// Run the update `command` for the CLI `context` resolves. A command that runs and fails is
    /// `ok: false` with its output; `Err` only when nothing ran.
    async fn run(
        &self,
        context: &CliContext,
        command: &UpdateCommand,
    ) -> Result<UpdateOutput, RunnerError>;
}

/// The real thing: `npm view`, the package managers, `claude update`.
pub struct SystemUpdateRunner;

/// `npm view @anthropic-ai/claude-code dist-tags --json`, with its 15 second limit.
fn dist_tags_command() -> Command {
    let args = ["view", CLAUDE_NPM_PACKAGE, "dist-tags", "--json"]
        .map(String::from)
        .to_vec();
    Command::new("npm", args).with_options(CommandOptions {
        timeout: Some(DIST_TAGS_TIMEOUT),
        shell: ShellKind::Direct,
        ..CommandOptions::default()
    })
}

#[async_trait]
impl UpdateRunner for SystemUpdateRunner {
    async fn dist_tags(&self) -> DistTags {
        match dist_tags_command().exec().await {
            Ok(output) => parse_dist_tags(&output.stdout),
            Err(_) => DistTags::default(),
        }
    }

    async fn run(
        &self,
        context: &CliContext,
        command: &UpdateCommand,
    ) -> Result<UpdateOutput, RunnerError> {
        if command.command == "claude" {
            return Ok(
                match context
                    .exec(
                        &command.args,
                        ExecOptions {
                            timeout: Some(UPDATE_TIMEOUT),
                            strict_launcher: true,
                            ..ExecOptions::default()
                        },
                    )
                    .await
                {
                    Ok(result) => UpdateOutput {
                        ok: true,
                        output: format!("{}{}", result.stdout, result.stderr)
                            .trim()
                            .to_owned(),
                    },
                    // A non-zero exit rejects; the caller still wants stdout + stderr (its
                    // permission check reads them), and the error's own text when both are empty.
                    Err(error) => {
                        let output = format!("{}{}", error.stdout, error.stderr)
                            .trim()
                            .to_owned();
                        UpdateOutput {
                            ok: false,
                            output: if output.is_empty() {
                                error.to_string()
                            } else {
                                output
                            },
                        }
                    }
                },
            );
        }
        let result = run_launcher(
            &command.command,
            &command.args,
            LauncherOptions {
                timeout: UPDATE_TIMEOUT,
                max_buffer: UPDATE_MAX_BUFFER,
            },
        )
        .await
        .map_err(|refused| RunnerError(refused.to_string()))?;
        Ok(UpdateOutput {
            ok: result.ok,
            output: result.output,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_lookup_is_the_documented_npm_view_command() {
        let command = dist_tags_command();
        assert_eq!(command.bin, "npm");
        assert_eq!(
            command.args,
            ["view", "@anthropic-ai/claude-code", "dist-tags", "--json"]
        );
        assert_eq!(command.options.timeout, Some(Duration::from_secs(15)));
        assert_eq!(command.options.shell, ShellKind::Direct);
    }

    #[test]
    fn the_update_gets_three_minutes_and_ten_megabytes() {
        assert_eq!(UPDATE_TIMEOUT, Duration::from_secs(180));
        assert_eq!(UPDATE_MAX_BUFFER, 10 * 1024 * 1024);
    }
}
