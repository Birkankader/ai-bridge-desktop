//! The real collaborators of the MCP code: the app's CLI runtime, its live sessions and its
//! settings, behind the small traits the manager and the status probe are written against.

use super::config_files::ClaudeConfig;
use super::login::{load_default_pty, LoginHost};
use super::manager::{CliExec, EnvSourceProvider, ExecCall};
use super::pty::PtyModule;
use super::reclaimer::McpContainerReclaimer;
use super::status::LiveCli;
use crate::chat::ChatDriver;
use crate::cli::command::{CommandError, CommandResult};
use crate::cli::env_sources::{build_mcp_env_source, EnvSourceContext};
use crate::cli::{CliContext, ControlResponseWaiters, Env, ExecOptions, Platform};
use async_trait::async_trait;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// `Claude.exec` of one request: `claude <args>` with the request's launcher, environment and
/// `CLAUDE_CONFIG_DIR`.
///
/// Every CLI the backend starts is followed by the container reclaimer, because measurement found
/// `claude auth status` and the slash-command probe starting MCP servers too, neither of which reads
/// like an MCP command. `claude mcp add-json` is the exception: it only writes a file.
pub struct ContextExec {
    pub context: CliContext,
    pub files: ClaudeConfig,
    pub reclaimer: Arc<McpContainerReclaimer>,
}

fn reclaims(args: &[String]) -> bool {
    !(args.first().map(String::as_str) == Some("mcp")
        && args.get(1).map(String::as_str) == Some("add-json"))
}

#[async_trait]
impl CliExec for ContextExec {
    async fn exec(&self, args: &[String], call: &ExecCall) -> Result<CommandResult, CommandError> {
        let options = ExecOptions {
            cwd: call.cwd.as_deref().map(PathBuf::from),
            timeout: Some(call.timeout),
            env: None,
            strict_launcher: call.strict,
        };
        let run = self.context.exec(args, options);
        if reclaims(args) {
            self.reclaimer
                .around(self.files.clone(), call.cwd.as_deref(), run)
                .await
        } else {
            run.await
        }
    }
}

/// The running CLIs of the app: the session registry finds one, the chat driver writes to it, and
/// the CLI runtime collects the answer.
pub struct AppLiveCli {
    pub chat: Arc<ChatDriver>,
}

#[async_trait]
impl LiveCli for AppLiveCli {
    fn find_live_session(&self, working_dir: &str) -> Option<String> {
        self.chat
            .deps()
            .sessions
            .find_live_session_for_working_dir(working_dir)
            .map(|session| session.session_id)
    }

    fn control(&self) -> &ControlResponseWaiters {
        self.chat.deps().cli.control()
    }

    async fn send_control_request(
        &self,
        session_id: &str,
        request_id: &str,
        request: &Value,
    ) -> bool {
        self.chat
            .send_control_request_to_process(session_id, request_id, request)
            .await
    }
}

/// `buildMcpEnvSource(cwd)` for one request. The lowest layer is the environment the CLI itself
/// would get (the app's, with the augmented PATH and the request's `CLAUDE_CONFIG_DIR`), which is
/// also what a stdio server is started with: `npx` has to resolve for it the way it does under the
/// CLI.
pub struct ContextEnvSource {
    pub env: Env,
    pub config_dir: Option<PathBuf>,
    pub home: PathBuf,
}

impl ContextEnvSource {
    pub fn new(context: &CliContext, home: &Path) -> Self {
        Self {
            env: context.env.clone(),
            config_dir: context.config_dir.clone(),
            home: home.to_path_buf(),
        }
    }
}

#[async_trait]
impl EnvSourceProvider for ContextEnvSource {
    async fn build(&self, project: Option<&str>) -> Env {
        build_mcp_env_source(
            &EnvSourceContext {
                process_env: &self.env,
                claude_config_dir: self.config_dir.as_deref(),
                home: &self.home,
            },
            project,
        )
        .await
    }
}

/// One request's side of a sign-in run: the launcher and the environment the CLI would get, and the
/// terminal facility (unless `AI_BRIDGE_DISABLE_PTY=1`).
pub struct ContextLoginHost {
    pub context: CliContext,
}

#[async_trait]
impl LoginHost for ContextLoginHost {
    async fn load_pty(&self) -> Result<Arc<dyn PtyModule>, String> {
        load_default_pty(std::env::var("AI_BRIDGE_DISABLE_PTY").ok().as_deref())
    }

    async fn resolve_launcher(&self) -> String {
        self.context.launcher()
    }

    fn base_env(&self) -> Env {
        self.context.env.clone()
    }

    fn platform(&self) -> Platform {
        Platform::current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn every_command_is_followed_by_the_reclaimer_except_add_json() {
        assert!(reclaims(&words(&["mcp", "list"])));
        assert!(reclaims(&words(&["mcp", "get", "x"])));
        assert!(reclaims(&words(&["auth", "status"])));
        assert!(reclaims(&words(&[])));
        assert!(!reclaims(&words(&["mcp", "add-json", "x", "{}"])));
    }
}
