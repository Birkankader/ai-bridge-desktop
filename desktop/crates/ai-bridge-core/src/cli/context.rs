//! Which `claude` to run and with what environment, for one request.
//!
//! This replaces the process-wide slots of the `Claude` class (`backend/src/core/claude.ts`):
//! `Claude.cliPath` and `process.env.CLAUDE_CONFIG_DIR` were projected from the settings onto the
//! Node process at the start of every message (`applyConfigDir`), so two windows could race on
//! them. Here a [`CliContext`] is computed per request from the merged settings of the request's
//! working directory and is passed to whatever starts a CLI.
//!
//! * `cliPath` (project over global, `AppSettings`), else `claude`: [`CliContext::command`];
//! * `CLAUDE_CONFIG_DIR`: the settings' `env` override (project over global), else the one the app
//!   inherited, else unset ([`CliContext::config_dir`]). Unset is not `~/.claude`: the CLI keeps its
//!   global config in `~/.claude.json` only while it is unset, so it is never set "to the default";
//! * the environment: the app's own with the augmented PATH ([`super::augmented_path`]) and that
//!   `CLAUDE_CONFIG_DIR` ([`CliContext::env`]);
//! * the OAuth tokens to strip ([`CliContext::spawn_spec`]): a token inherited from a parent such as
//!   Claude Desktop is used as it is by the CLI and never refreshed, so every call returns 401 once
//!   it expires. Stripping them lets the CLI fall back to its refreshable keychain auth. A key the
//!   user pinned in their Claude settings `env` is an intentional override and is kept, and
//!   `ANTHROPIC_API_KEY` is never stripped (it does not expire and has no refresh flow; the CLI
//!   honours the variable directly, so the app must too). Port of `getStrippableAuthEnvKeys` and
//!   `Claude.spawnAuthed`.
//!
//! The Node `Claude.exec` / `Claude.which` / `Claude.resolveLauncher` live here as methods.

use super::command::{run_plan, CommandError, CommandErrorKind, CommandResult, DEFAULT_MAX_BUFFER};
use super::env::{Env, Platform};
use super::locator::{cli_command, resolve_launcher, which};
use super::spawn::plan_launch;
use super::SpawnSpec;
use crate::settings::claude::read_merged_claude_settings;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `STRIPPABLE_AUTH_ENV_KEYS`
const STRIPPABLE_AUTH_ENV_KEYS: [&str; 2] = [
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
];

/// The auth variables to remove from the environment handed to a CLI child: the OAuth tokens the
/// user did not pin in their Claude settings `env`.
pub fn strippable_auth_env_keys(claude_settings: &Map<String, Value>) -> Vec<String> {
    let explicit: Vec<&String> = claude_settings
        .get("env")
        .and_then(Value::as_object)
        .map(|env| env.keys().collect())
        .unwrap_or_default();
    STRIPPABLE_AUTH_ENV_KEYS
        .iter()
        .filter(|key| !explicit.iter().any(|e| e.as_str() == **key))
        .map(|key| (*key).to_owned())
        .collect()
}

/// Options of [`CliContext::exec`].
#[derive(Debug, Clone, Default)]
pub struct ExecOptions {
    pub cwd: Option<PathBuf>,
    /// Default 10 s, as `Claude.exec`.
    pub timeout: Option<Duration>,
    /// Extra environment, layered over the context's.
    pub env: Option<Env>,
    /// Windows: refuse to run unless the launcher resolved to an `.exe`/`.cmd`/`.bat` path.
    /// Every caller that hands the CLI values from user or project config (MCP server names, JSON
    /// payloads) sets this so an unresolved `claude` fails closed instead of reaching the legacy
    /// `cmd /c <name>` shape. The `shell: false` of `Claude.exec`.
    pub strict_launcher: bool,
}

/// Everything a request needs to start the right `claude`.
#[derive(Debug, Clone)]
pub struct CliContext {
    /// The working directory the request is about; `None` for the project picker.
    pub working_dir: Option<String>,
    /// The merged app settings (global, then project) the context was built from.
    pub settings: Map<String, Value>,
    /// `cliPath` or `claude` (`Claude.command`).
    pub command: String,
    /// The `CLAUDE_CONFIG_DIR` the CLI gets; `None` = unset.
    pub config_dir: Option<PathBuf>,
    /// The CLI's environment: process environment, augmented PATH, `CLAUDE_CONFIG_DIR`.
    pub env: Env,
    /// OAuth variables removed from the environment of an authenticated start.
    pub strip_env: Vec<String>,
}

impl CliContext {
    /// A context for a given command and environment, without reading any settings (tests, and
    /// callers that already hold them).
    pub fn from_parts(command: impl Into<String>, env: Env) -> Self {
        let config_dir = env.get_non_empty("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        Self {
            working_dir: None,
            settings: Map::new(),
            command: command.into(),
            config_dir,
            env,
            strip_env: Vec::new(),
        }
    }

    /// Build the context for `working_dir` from the merged settings. `base_env` is the app's
    /// environment with the augmented PATH; `inherited_config_dir` the `CLAUDE_CONFIG_DIR` the app
    /// started with.
    pub(super) async fn build(
        settings: &crate::settings::AppSettings,
        working_dir: Option<&str>,
        base_env: Env,
        inherited_config_dir: Option<&Path>,
    ) -> Self {
        let working_dir = working_dir.filter(|d| !d.is_empty());
        let merged = settings.read_merged(working_dir).await;
        let cli_path = merged
            .settings
            .get("cliPath")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let config_dir = settings
            .resolve_claude_config_dir_override(working_dir)
            .await
            .map(PathBuf::from)
            .or_else(|| inherited_config_dir.map(Path::to_path_buf));

        // Claude's own settings decide which inherited tokens may stay.
        let claude_config_dir = settings.claude_config_dir(working_dir).await;
        let (claude_settings, _) =
            read_merged_claude_settings(&claude_config_dir, working_dir).await;

        let mut env = base_env;
        match &config_dir {
            Some(dir) => env.set("CLAUDE_CONFIG_DIR", dir.to_string_lossy().into_owned()),
            None => {
                env.remove("CLAUDE_CONFIG_DIR");
            }
        }
        Self {
            working_dir: working_dir.map(str::to_owned),
            settings: merged.settings,
            command: cli_command(cli_path.as_deref()),
            config_dir,
            env,
            strip_env: strippable_auth_env_keys(&claude_settings),
        }
    }

    /// `Claude.which()`: the file that would run, or `None` when the lookup finds nothing.
    pub fn which(&self) -> Option<PathBuf> {
        which(&self.command, &self.env, Platform::current())
    }

    /// `Claude.resolveLauncher()`: [`CliContext::which`], else the command as configured.
    pub fn launcher(&self) -> String {
        resolve_launcher(&self.command, &self.env, Platform::current())
    }

    /// The environment of an authenticated start: [`CliContext::env`] without the strippable
    /// OAuth variables.
    pub fn authed_env(&self) -> Env {
        let mut env = self.env.clone();
        for key in &self.strip_env {
            if env.remove(key).is_some() {
                tracing::info!(key = %key, "Stripping inherited auth env from CLI");
            }
        }
        env
    }

    /// `Claude.spawnAuthed(args, workingDir, ...)`, without the spawn: the spec of a start of the
    /// CLI itself with this context's launcher, authenticated environment, `CLAUDE_CONFIG_DIR`
    /// and working directory (`cwd`, else the context's). Add `.env(..)` layers with
    /// [`SpawnSpec::env`] after merging them into [`CliContext::authed_env`].
    pub fn spawn_spec(&self, args: Vec<String>, cwd: Option<&Path>) -> SpawnSpec {
        let mut spec = SpawnSpec::new(self.launcher(), args)
            .env(self.authed_env())
            .claude_config_dir(self.config_dir.as_deref());
        if let Some(cwd) = cwd
            .map(Path::to_path_buf)
            .or_else(|| self.working_dir.clone().map(PathBuf::from))
        {
            spec = spec.cwd(cwd);
        }
        spec
    }

    /// `Claude.exec(args)`: run `claude args...` once and capture its output.
    pub async fn exec(
        &self,
        args: &[String],
        options: ExecOptions,
    ) -> Result<CommandResult, CommandError> {
        let mut env = self.env.clone();
        if let Some(extra) = &options.env {
            env.extend(extra);
        }
        let launcher = self.launcher();
        if options.strict_launcher && cfg!(windows) {
            super::win_exec::assert_resolved_windows_launcher(&launcher).map_err(|refused| {
                CommandError {
                    kind: CommandErrorKind::Refused(refused),
                    stdout: String::new(),
                    stderr: String::new(),
                }
            })?;
        }
        let plan = plan_launch(&launcher, args, &env).map_err(|refused| CommandError {
            kind: CommandErrorKind::Refused(refused),
            stdout: String::new(),
            stderr: String::new(),
        })?;
        run_plan(
            &plan,
            &env,
            options
                .cwd
                .as_deref()
                .or_else(|| self.working_dir.as_deref().map(Path::new)),
            options.timeout.unwrap_or(Duration::from_secs(10)),
            DEFAULT_MAX_BUFFER,
        )
        .await
    }

    /// What decides whether two requests may share a probe or a cached answer: the command, the
    /// PATH it is looked up on and the config dir it runs under.
    pub fn identity_key(&self) -> String {
        serde_json::json!([
            self.command,
            self.env.get("PATH").unwrap_or(""),
            self.config_dir
                .as_ref()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ])
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn oauth_tokens_are_stripped_unless_the_user_pinned_them() {
        let none = Map::new();
        assert_eq!(
            strippable_auth_env_keys(&none),
            [
                "CLAUDE_CODE_OAUTH_TOKEN",
                "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR"
            ]
        );
        let pinned = json!({ "env": { "CLAUDE_CODE_OAUTH_TOKEN": "x" } });
        assert_eq!(
            strippable_auth_env_keys(pinned.as_object().unwrap()),
            ["CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR"]
        );
        // ANTHROPIC_API_KEY is never a candidate, pinned or not.
        let api_key = json!({ "env": { "ANTHROPIC_API_KEY": "k" } });
        assert_eq!(
            strippable_auth_env_keys(api_key.as_object().unwrap()).len(),
            2
        );
        // A non-object env pins nothing.
        let odd = json!({ "env": ["CLAUDE_CODE_OAUTH_TOKEN"] });
        assert_eq!(strippable_auth_env_keys(odd.as_object().unwrap()).len(), 2);
    }

    #[test]
    fn the_authenticated_environment_loses_the_tokens_and_keeps_the_api_key() {
        let mut context = CliContext::from_parts(
            "claude",
            Env::new()
                .with("CLAUDE_CODE_OAUTH_TOKEN", "secret")
                .with("ANTHROPIC_API_KEY", "key")
                .with("PATH", "/bin"),
        );
        context.strip_env = strippable_auth_env_keys(&Map::new());
        let authed = context.authed_env();
        assert_eq!(authed.get("CLAUDE_CODE_OAUTH_TOKEN"), None);
        assert_eq!(authed.get("ANTHROPIC_API_KEY"), Some("key"));
        // The plain environment (`auth status`-less callers such as --version) is untouched.
        assert_eq!(context.env.get("CLAUDE_CODE_OAUTH_TOKEN"), Some("secret"));
    }

    #[test]
    fn the_spawn_spec_carries_launcher_environment_config_dir_and_cwd() {
        let mut context = CliContext::from_parts(
            "definitely-not-installed-claude",
            Env::new()
                .with("CLAUDE_CONFIG_DIR", "/cfg")
                .with("PATH", ""),
        );
        context.working_dir = Some("/work".into());
        let spec = context.spawn_spec(vec!["-p".into()], None);
        // Not found anywhere: the command as configured.
        assert_eq!(spec.command, "definitely-not-installed-claude");
        assert_eq!(spec.args, ["-p"]);
        assert_eq!(spec.env.get("CLAUDE_CONFIG_DIR"), Some("/cfg"));
        assert_eq!(spec.cwd.as_deref(), Some(Path::new("/work")));

        context.config_dir = None;
        let spec = context.spawn_spec(vec![], Some(Path::new("/elsewhere")));
        assert_eq!(spec.env.get("CLAUDE_CONFIG_DIR"), None);
        assert_eq!(spec.cwd.as_deref(), Some(Path::new("/elsewhere")));
    }

    #[test]
    fn the_identity_key_follows_command_path_and_config_dir() {
        let base = CliContext::from_parts("claude", Env::new().with("PATH", "/a"));
        let key = base.identity_key();
        let mut other = base.clone();
        other.command = "other".into();
        assert_ne!(other.identity_key(), key);
        let mut other = base.clone();
        other.env.set("PATH", "/b");
        assert_ne!(other.identity_key(), key);
        let mut other = base.clone();
        other.config_dir = Some(PathBuf::from("/cfg"));
        assert_ne!(other.identity_key(), key);
        assert_eq!(base.clone().identity_key(), key);
    }
}
