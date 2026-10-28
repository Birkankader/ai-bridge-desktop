//! MCP server management: the list, the reconnect probe, enable/disable, add, remove, logout.
//!
//! Ports `backend/src/core/features/mcp-manager.ts` and its tests (`mcp-manager.test.ts`,
//! `mcp-manager.concurrency.test.ts`).
//!
//! # Where the list comes from
//!
//! Two sources, in order:
//!
//! 1. `mcp_status` asked of a CLI that is already running for this workspace. Preferred because it
//!    reports the state of the process the user's chat is actually talking to, carries status,
//!    scope and tools in one reply, and starts nothing (see [`super::status`], and #363 for what
//!    the starting cost was).
//! 2. `claude mcp list` + `claude mcp get <name>`. The official commands, and the guaranteed route:
//!    they need no live CLI, so this is what answers before a chat has sent its first message, and
//!    what answers if the control channel ever stops recognising `mcp_status`.
//!
//! Everything after the source is shared: config is re-read from the settings files, failures get
//! a probe reason, `disabledMcpServers` is applied, `${VAR}` gaps are reported, and the list is
//! sorted by scope and then name.

use super::cancel::CancelSignal;
use super::config_files::{
    extract_project_entry, extract_server_config, read_project_mcp_json, ClaudeConfig,
};
use super::env_expansion::expand_mcp_server_config;
use super::http::{HttpFailure, HttpGet};
use super::parser::{parse_mcp_get, parse_mcp_list};
use super::status::{bare_server, fetch_mcp_status, to_mcp_servers, LiveCli};
use super::types::{JsonObject, McpServerScope, McpServerStatus};
use crate::cli::command::{CommandError, CommandErrorKind, CommandResult};
use crate::cli::Env;
use crate::settings::atomic_json::JsonUpdate;
use async_trait::async_trait;
use futures_util::future::join_all;
use serde_json::Value;
use std::cmp::Ordering;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// `new Error('MCP request cancelled.')`
pub const CANCELLED: &str = "MCP request cancelled.";

/// Each `mcp get` boots a complete CLI. Two slots are shared across all windows and projects so one
/// long server list cannot launch dozens of processes at once.
const DETAIL_CONCURRENCY: usize = 2;
/// How long the probe of a failing server's URL may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// One run of the CLI.
#[derive(Debug, Clone)]
pub struct ExecCall {
    pub timeout: Duration,
    /// The workspace root. CRITICAL for `project` / `local` scope: those write `.mcp.json` / project
    /// config relative to the CLI's working directory, so this MUST be the user's workspace root.
    pub cwd: Option<String>,
    /// `shell: false` of `Claude.exec`: an unresolved launcher fails closed on Windows instead of
    /// reaching the `cmd /c <name>` shape. Every command that carries a server name or a JSON
    /// payload asks for it.
    pub strict: bool,
}

/// What went wrong with a command, in the pieces the handlers pick from: the text of the failure,
/// and what the CLI printed before it (`error.stdout` / `error.stderr` of `Claude.exec`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliFailure {
    pub message: String,
    pub stdout: String,
    pub stderr: String,
}

impl CliFailure {
    pub fn plain(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    /// The failure of `claude <args>` in the words `child_process` gave it.
    pub fn from_command(args: &[String], error: CommandError) -> Self {
        let message = match &error.kind {
            CommandErrorKind::Refused(refused) => refused.0.clone(),
            CommandErrorKind::Spawn(io) if io.kind() == std::io::ErrorKind::NotFound => {
                "spawn claude ENOENT".to_owned()
            }
            CommandErrorKind::Spawn(io) => io.to_string(),
            _ => format!(
                "Command failed: claude {}\n{}",
                args.join(" "),
                error.stderr
            ),
        };
        Self {
            message,
            stdout: error.stdout,
            stderr: error.stderr,
        }
    }
}

impl std::fmt::Display for CliFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Runs `claude <args>` once. `Claude.exec` of the Node code; the tests script it.
#[async_trait]
pub trait CliExec: Send + Sync {
    async fn exec(&self, args: &[String], call: &ExecCall) -> Result<CommandResult, CommandError>;
}

/// The map `${VAR}` placeholders resolve against (`buildMcpEnvSource(cwd)`).
#[async_trait]
pub trait EnvSourceProvider: Send + Sync {
    async fn build(&self, project: Option<&str>) -> Env;
}

/// Everything one request needs from outside: where the Claude config lives, how to run the CLI,
/// which live CLI to ask, and where `${VAR}` comes from.
pub struct McpContext<'a> {
    pub files: ClaudeConfig,
    pub exec: &'a dyn CliExec,
    /// Absent for the requests that never ask a running CLI.
    pub live: Option<&'a dyn LiveCli>,
    pub env_source: &'a dyn EnvSourceProvider,
}

/// `McpServersResult`
#[derive(Debug, Clone, PartialEq)]
pub struct McpServersResult {
    pub servers: Vec<JsonObject>,
    /// Display path of the global config file that backs the user/local scopes.
    pub config_path: String,
}

pub struct McpManager {
    /// The slots of `mcp get`; a waiting probe takes the next free one in arrival order.
    detail_slots: Semaphore,
    probe: Arc<dyn HttpGet>,
    probe_timeout: Duration,
}

impl McpManager {
    pub fn new(probe: Arc<dyn HttpGet>) -> Self {
        Self {
            detail_slots: Semaphore::new(DETAIL_CONCURRENCY),
            probe,
            probe_timeout: PROBE_TIMEOUT,
        }
    }

    /// The URL probe with another timeout (tests shorten it).
    pub fn with_probe_timeout(mut self, timeout: Duration) -> Self {
        self.probe_timeout = timeout;
        self
    }

    // --- the list ---------------------------------------------------------------------------------

    /// `getMcpServers(cwd, connections, signal)`: all MCP servers with status, scope, config, and
    /// disabled state.
    pub async fn get_mcp_servers(
        &self,
        cx: &McpContext<'_>,
        cwd: Option<&str>,
        signal: Option<&CancelSignal>,
    ) -> Result<McpServersResult, String> {
        assert_active(signal)?;
        let disabled = read_disabled_servers(&cx.files).await;
        let live_entries = match cx.live {
            Some(live) => fetch_mcp_status(live, cwd).await,
            None => None,
        };
        assert_active(signal)?;

        let live = live_entries.is_some();
        let mut servers: Vec<JsonObject> = match &live_entries {
            Some(entries) => to_mcp_servers(entries),
            None => self.list_servers_via_cli(cx, cwd, signal).await?,
        };
        assert_active(signal)?;

        if servers.is_empty() && disabled.is_empty() {
            return Ok(McpServersResult {
                servers: Vec::new(),
                config_path: cx.files.claude_json_display_path(),
            });
        }

        // `claude mcp get` is an unreliable source for config: it omits transport details for
        // non-connected servers, and even when present it drops headers/env (and its text format is
        // brittle). For user/project servers the settings file IS the source of truth, so
        // overwrite with the file's verbatim config (full env/headers preserved): this is what
        // makes Failed/Pending servers show their config and become editable.
        let user_data = Value::Object(cx.files.read_claude_json().await);
        let project_data = match cwd.filter(|cwd| !cwd.is_empty()) {
            Some(cwd) => read_project_mcp_json(cwd).await,
            None => None,
        };
        // Local scope lives under projects[cwd] in ~/.claude.json (same mcpServers shape).
        let local_data = cwd
            .filter(|cwd| !cwd.is_empty())
            .and_then(|cwd| extract_project_entry(&user_data, cwd));
        for server in &mut servers {
            let from_file = match server.get("scope").and_then(Value::as_str) {
                Some("user") => extract_server_config(&user_data, &name_of(server)),
                Some("project") => project_data
                    .as_ref()
                    .and_then(|data| extract_server_config(data, &name_of(server))),
                Some("local") => {
                    local_data.and_then(|data| extract_server_config(data, &name_of(server)))
                }
                _ => None,
            };
            if let Some(config) = from_file {
                server.insert("config".into(), Value::Object(config.clone()));
            }
        }

        // Replace a bare failure with the reason for URL-backed servers (connection refused, HTTP
        // 4xx/5xx, unknown host). Applied to the whole list here rather than inside either source,
        // so a server reports the same way no matter which source produced it. It runs after the
        // config overwrite because the URL it probes is the one the settings file holds.
        let mut servers = join_all(
            servers
                .into_iter()
                .map(|server| self.enrich_with_probe_error(server)),
        )
        .await;

        // Apply disabled state. Neither source honours `disabledMcpServers` on its own: both still
        // report those servers with a live status (usually FAILED, since a disabled server isn't
        // running), so a disabled server would otherwise render as "Failed" and offer no way back.
        // Config-only ones are added here too. Only the CLI path can build an entry for a disabled
        // server the source did not report, and only by spawning another CLI. On the live path
        // that spawn is exactly what this change exists to avoid, so the entry is synthesised from
        // the name alone instead.
        merge_disabled_servers(&mut servers, &disabled, |name: &str| {
            let name = name.to_owned();
            async move {
                if live {
                    None
                } else {
                    self.fetch_server_details(cx, &name, cwd, signal).await
                }
            }
        })
        .await;

        // Report `${VAR}` placeholders nothing defines, the same way the CLI does in its `claude
        // mcp list` diagnostics. This runs on the list rather than when a server's tools are
        // fetched because a server broken by a missing variable often does not connect at all, and
        // the tool fetch only happens for connected servers: exactly the case where the user most
        // needs to be told why (#364). One env map is built for the whole list.
        let env_source = cx.env_source.build(cwd).await;
        for server in &mut servers {
            let missing = match server.get("config") {
                Some(Value::Object(config)) => expand_mcp_server_config(config, &env_source)
                    .missing_vars
                    .into_iter()
                    .map(Value::String)
                    .collect(),
                _ => Vec::new(),
            };
            server.insert("missingVars".into(), Value::Array(missing));
        }

        servers.sort_by(|a, b| {
            scope_rank(a)
                .cmp(&scope_rank(b))
                .then_with(|| locale_compare(&name_of(a), &name_of(b)))
        });

        Ok(McpServersResult {
            servers,
            config_path: cx.files.claude_json_display_path(),
        })
    }

    /// The official-command source: `claude mcp list` for the names, then `claude mcp get <name>`
    /// for each one's scope and transport details.
    ///
    /// Two commands rather than one because `mcp list` reports no scope and the panel groups by
    /// it. Both health-check every server they know about, and each spawns a CLI to do it, which
    /// is why this is the fallback rather than the first choice (#363). Returns an empty list when
    /// the CLI reports nothing, without spawning the per-server commands.
    async fn list_servers_via_cli(
        &self,
        cx: &McpContext<'_>,
        cwd: Option<&str>,
        signal: Option<&CancelSignal>,
    ) -> Result<Vec<JsonObject>, String> {
        let output = self.run_mcp_list(cx, cwd, signal).await;
        let names: Vec<String> = parse_mcp_list(&output)
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_active(signal)?;
        if names.is_empty() {
            return Ok(Vec::new());
        }
        // `Promise.allSettled`: a probe that was called off or failed is simply not in the list.
        let settled = join_all(
            names
                .iter()
                .map(|name| self.fetch_server_details(cx, name, cwd, signal)),
        )
        .await;
        Ok(settled.into_iter().flatten().collect())
    }

    async fn run_mcp_list(
        &self,
        cx: &McpContext<'_>,
        cwd: Option<&str>,
        signal: Option<&CancelSignal>,
    ) -> String {
        if is_cancelled(signal) {
            return String::new();
        }
        let call = ExecCall {
            timeout: Duration::from_secs(20),
            cwd: cwd.map(str::to_owned),
            strict: false,
        };
        match run_cancellable(cx.exec, &["mcp", "list"], &call, signal).await {
            Some(Ok(result)) => result.stdout,
            _ => String::new(),
        }
    }

    /// One server's details through `claude mcp get <name>`. `None` when the command fails, prints
    /// something that is not a server, or the request was called off.
    async fn fetch_server_details(
        &self,
        cx: &McpContext<'_>,
        name: &str,
        cwd: Option<&str>,
        signal: Option<&CancelSignal>,
    ) -> Option<JsonObject> {
        if is_cancelled(signal) {
            return None;
        }
        // A queued probe takes the next free slot in arrival order, and finds out whether anyone
        // still wants it only once it has one.
        let _slot = self.detail_slots.acquire().await.ok()?;
        if is_cancelled(signal) {
            return None;
        }
        // strict: the name is data (it may hold a space, or a `&` from a hand-edited config), and
        // the default Windows shell would let cmd.exe tokenize it.
        let call = ExecCall {
            timeout: Duration::from_secs(12),
            cwd: cwd.map(str::to_owned),
            strict: true,
        };
        match run_cancellable(cx.exec, &["mcp", "get", name], &call, signal).await {
            Some(Ok(result)) => parse_mcp_get(&result.stdout),
            _ => None,
        }
    }

    /// `reconnectMcpServer(name, cwd)`: re-fetch a single server's details (used as a "reconnect"
    /// health-check). `claude mcp get` tries to connect when invoked, so re-running it is the
    /// CLI-equivalent of a reconnect probe.
    pub async fn reconnect_mcp_server(
        &self,
        cx: &McpContext<'_>,
        name: &str,
        cwd: Option<&str>,
    ) -> Option<JsonObject> {
        let server = self.fetch_server_details(cx, name, cwd, None).await?;
        Some(self.enrich_with_probe_error(server).await)
    }

    // --- the probe --------------------------------------------------------------------------------

    /// For SSE/HTTP servers in a failed or auth-required state, probe the URL directly to surface a
    /// richer error message (connection refused, HTTP 4xx/5xx). The CLI only reports "Failed to
    /// connect"; this gives the actual cause.
    async fn enrich_with_probe_error(&self, mut server: JsonObject) -> JsonObject {
        let failing = matches!(
            server.get("status").and_then(Value::as_str),
            Some("failed") | Some("needs-auth")
        );
        let url = server
            .get("config")
            .and_then(|config| config.get("url"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let (true, Some(url)) = (failing, url) {
            if let Some(reason) = self.probe_url(&url).await {
                server.insert("error".into(), Value::String(reason));
            }
        }
        server
    }

    /// Why `url` does not answer, in the words the panel shows; `None` when it does.
    pub async fn probe_url(&self, url: &str) -> Option<String> {
        let reply = self
            .probe
            .get(
                url,
                "text/event-stream, application/json, */*",
                false,
                self.probe_timeout,
            )
            .await;
        match reply {
            Ok(reply) if reply.is_ok() => None,
            Ok(reply) => Some(format!("HTTP {} {}", reply.status, reply.status_text)),
            Err(HttpFailure::TimedOut) => Some(format!(
                "Connection timed out. Is the server running at {url}?"
            )),
            Err(HttpFailure::ConnectionRefused) => Some(format!(
                "Unable to connect: connection refused. Is the server running at {url}?"
            )),
            Err(HttpFailure::HostNotFound) => Some(format!(
                "Unable to connect: hostname not found. Is the URL correct? ({url})"
            )),
            Err(HttpFailure::Other(detail)) if detail.is_empty() => {
                Some("Connection failed".into())
            }
            Err(HttpFailure::Other(detail)) => Some(detail),
        }
    }
}

// --- enable, add, remove, logout ---------------------------------------------------------------------

/// `setMcpServerEnabled(name, enabled)`: toggle the enabled/disabled state of a named MCP server by
/// editing the `disabledMcpServers` array in `~/.claude.json`. (No CLI command exists for this: CLI
/// users also edit the file directly.)
pub async fn set_mcp_server_enabled(
    files: &ClaudeConfig,
    name: &str,
    enabled: bool,
) -> Result<(), String> {
    // ~/.claude.json holds far more than this one array (every project the user has opened, their
    // history and their MCP config) and it is theirs, not ours. So the update is atomic and it
    // refuses to write over a file it could not read, rather than replacing it with a one-key file
    // (issue #386).
    let result = files
        .update_claude_json(|mut data| {
            let current: Vec<Value> = match data.get("disabledMcpServers") {
                Some(Value::Array(list)) => list.clone(),
                _ => Vec::new(),
            };
            let named = Value::String(name.to_owned());
            let next: Vec<Value> = if enabled {
                current
                    .into_iter()
                    .filter(|entry| *entry != named)
                    .collect()
            } else if current.contains(&named) {
                current
            } else {
                let mut list = current;
                list.push(named);
                list
            };
            data.insert("disabledMcpServers".into(), Value::Array(next));
            Ok(Some(data))
        })
        .await;
    match result {
        JsonUpdate::Ok => Ok(()),
        JsonUpdate::Error(error) => Err(format!(
            "Failed to {} MCP server \"{name}\": {error}",
            if enabled { "enable" } else { "disable" }
        )),
    }
}

/// `addMcpServer(name, config, scope, cwd)`: add a new MCP server via `claude mcp add-json`.
/// `scope` is one of user | project | local.
pub async fn add_mcp_server(
    exec: &dyn CliExec,
    name: &str,
    config: &Value,
    scope: &str,
    cwd: Option<&str>,
) -> Result<(), CliFailure> {
    let mut args: Vec<String> = ["mcp", "add-json", name]
        .into_iter()
        .map(str::to_owned)
        .collect();
    args.push(serde_json::to_string(config).unwrap_or_else(|_| "{}".to_owned()));
    if let Some(flag) = scope_cli_flag(scope) {
        args.push("-s".into());
        args.push(flag.into());
    }
    // strict is REQUIRED here: this is the exec caller that passes arbitrary JSON as a positional
    // argument. A shell would tokenize the JSON's quotes/`&`/`%`/`|`/spaces, corrupting the config
    // and exposing a command-injection surface. NOTE: a `%` in the JSON cannot be made safe on
    // Windows this way (cmd.exe expands it even inside quotes), so the launch is refused rather
    // than writing a corrupted config; that error is surfaced to the user.
    let call = ExecCall {
        timeout: Duration::from_secs(15),
        cwd: cwd.map(str::to_owned),
        strict: true,
    };
    let result = exec
        .exec(&args, &call)
        .await
        .map_err(|error| CliFailure::from_command(&args, error))?;
    let combined = format!("{}\n{}", result.stdout, result.stderr).to_lowercase();
    if combined.contains("error") && !combined.contains("already exists") {
        let shown = if result.stderr.is_empty() {
            &result.stdout
        } else {
            &result.stderr
        };
        return Err(CliFailure::plain(format!(
            "claude mcp add-json failed: {shown}"
        )));
    }
    Ok(())
}

/// `removeMcpServer(name, scope, cwd)`: remove a named MCP server via `claude mcp remove`.
pub async fn remove_mcp_server(
    exec: &dyn CliExec,
    name: &str,
    scope: &str,
    cwd: Option<&str>,
) -> Result<(), CliFailure> {
    let mut args: Vec<String> = ["mcp", "remove", name]
        .into_iter()
        .map(str::to_owned)
        .collect();
    if let Some(flag) = scope_cli_flag(scope) {
        args.push("-s".into());
        args.push(flag.into());
    }
    let call = ExecCall {
        timeout: Duration::from_secs(10),
        cwd: cwd.map(str::to_owned),
        strict: true,
    };
    let result = exec
        .exec(&args, &call)
        .await
        .map_err(|error| CliFailure::from_command(&args, error))?;
    if result.stderr.to_lowercase().contains("error") {
        return Err(CliFailure::plain(format!(
            "claude mcp remove failed: {}",
            result.stderr
        )));
    }
    Ok(())
}

/// `logoutMcpServer(name, cwd)`: `claude mcp logout <name>` clears the saved OAuth credentials the
/// way a terminal user would. The CLI's own message; a non-zero exit fails with the CLI's output
/// attached (the caller words it).
pub async fn logout_mcp_server(
    exec: &dyn CliExec,
    name: &str,
    cwd: Option<&str>,
) -> Result<String, CliFailure> {
    let args: Vec<String> = ["mcp", "logout", name]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let call = ExecCall {
        timeout: Duration::from_secs(15),
        cwd: cwd.map(str::to_owned),
        strict: true,
    };
    let result = exec
        .exec(&args, &call)
        .await
        .map_err(|error| CliFailure::from_command(&args, error))?;
    let output = if result.stdout.is_empty() {
        &result.stderr
    } else {
        &result.stdout
    };
    Ok(output.trim().to_owned())
}

/// Map our scope string to the `-s` flag value the CLI accepts.
fn scope_cli_flag(scope: &str) -> Option<&'static str> {
    match scope {
        "user" => Some("user"),
        "project" => Some("project"),
        "local" => Some("local"),
        _ => None,
    }
}

// --- merging the disabled list ------------------------------------------------------------------------

/// Override the status of servers in the `disabledMcpServers` list to DISABLED.
///
/// Neither source honours `disabledMcpServers`: both still report those servers with their live
/// status (usually FAILED, since a disabled server isn't running), so a disabled server would
/// otherwise render as "Failed" and offer no way back. For servers the source didn't report at all
/// (config-only), `fetch_details` supplies an entry when it can.
pub async fn merge_disabled_servers<F, Fut>(
    servers: &mut Vec<JsonObject>,
    disabled: &[String],
    mut fetch_details: F,
) where
    F: FnMut(&str) -> Fut,
    Fut: Future<Output = Option<JsonObject>>,
{
    for disabled_name in disabled {
        let existing = servers
            .iter_mut()
            .find(|server| server.get("name").and_then(Value::as_str) == Some(disabled_name));
        if let Some(existing) = existing {
            existing.insert(
                "status".into(),
                Value::String(McpServerStatus::Disabled.as_str().into()),
            );
            existing.insert("error".into(), Value::Null);
            continue;
        }
        // `tools` is deliberately absent rather than empty: nothing asked this server what it
        // exposes, and empty would claim it was asked.
        let mut entry = fetch_details(disabled_name)
            .await
            .unwrap_or_else(|| bare_server(disabled_name, McpServerScope::User));
        entry.insert(
            "status".into(),
            Value::String(McpServerStatus::Disabled.as_str().into()),
        );
        entry.insert("error".into(), Value::Null);
        servers.push(entry);
    }
}

// --- small helpers --------------------------------------------------------------------------------------

/// `readDisabledServers()`
async fn read_disabled_servers(files: &ClaudeConfig) -> Vec<String> {
    match files.read_claude_json().await.get("disabledMcpServers") {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn name_of(server: &JsonObject) -> String {
    server
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn is_cancelled(signal: Option<&CancelSignal>) -> bool {
    signal.is_some_and(CancelSignal::is_cancelled)
}

fn assert_active(signal: Option<&CancelSignal>) -> Result<(), String> {
    if is_cancelled(signal) {
        Err(CANCELLED.to_owned())
    } else {
        Ok(())
    }
}

/// Run a command, giving up on it the moment the request is called off (the child is ended with
/// the dropped future). `None` when it was called off; the command's own result otherwise.
async fn run_cancellable(
    exec: &dyn CliExec,
    args: &[&str],
    call: &ExecCall,
    signal: Option<&CancelSignal>,
) -> Option<Result<CommandResult, CommandError>> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    match signal {
        None => Some(exec.exec(&args, call).await),
        Some(signal) => {
            tokio::select! {
                result = exec.exec(&args, call) => Some(result),
                _ = signal.cancelled() => None,
            }
        }
    }
}

/// The order of the scope groups in the list.
fn scope_rank(server: &JsonObject) -> usize {
    const ORDER: [&str; 6] = [
        "project",
        "local",
        "user",
        "claudeai",
        "managed",
        "enterprise",
    ];
    let scope = server.get("scope").and_then(Value::as_str).unwrap_or("");
    ORDER.iter().position(|known| *known == scope).unwrap_or(99)
}

/// `a.localeCompare(b)` for server names: the order a person expects. Case does not decide it
/// (`Beta` after `alpha`), punctuation sorts before digits and digits before letters, and between
/// two names that differ only in case the lower-case one comes first. (The ICU collation the Node
/// code got from the engine, reduced to what names are made of.)
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    fn weight(c: char) -> (u8, u32) {
        const PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
        if c.is_whitespace() {
            (0, 0)
        } else if let Some(at) = PUNCTUATION.find(c) {
            (1, at as u32)
        } else if c.is_ascii_digit() {
            (2, c as u32)
        } else {
            (3, c.to_lowercase().next().map_or(c as u32, |l| l as u32))
        }
    }
    let primary = a.chars().map(weight).cmp(b.chars().map(weight));
    primary.then_with(|| {
        // Tertiary: lower case before upper case, left to right.
        a.chars()
            .zip(b.chars())
            .map(|(x, y)| match (x.is_uppercase(), y.is_uppercase()) {
                (false, true) => Ordering::Less,
                (true, false) => Ordering::Greater,
                _ => Ordering::Equal,
            })
            .find(|order| *order != Ordering::Equal)
            .unwrap_or(Ordering::Equal)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::http::HttpReply;
    use serde_json::json;
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::sync::Mutex;

    // --- scripted collaborators -------------------------------------------------------------------

    type Handler =
        dyn Fn(&[String], &ExecCall) -> Result<CommandResult, CommandError> + Send + Sync;

    /// A CLI that answers from a closure and remembers every call.
    struct ScriptedExec {
        handler: Box<Handler>,
        calls: Mutex<Vec<(Vec<String>, ExecCall)>>,
    }

    impl ScriptedExec {
        fn new(
            handler: impl Fn(&[String], &ExecCall) -> Result<CommandResult, CommandError>
                + Send
                + Sync
                + 'static,
        ) -> Self {
            Self {
                handler: Box::new(handler),
                calls: Mutex::default(),
            }
        }

        fn ok(stdout: &str, stderr: &str) -> Self {
            let (stdout, stderr) = (stdout.to_owned(), stderr.to_owned());
            Self::new(move |_, _| {
                Ok(CommandResult {
                    stdout: stdout.clone(),
                    stderr: stderr.clone(),
                })
            })
        }

        fn calls(&self) -> Vec<(Vec<String>, ExecCall)> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl CliExec for ScriptedExec {
        async fn exec(
            &self,
            args: &[String],
            call: &ExecCall,
        ) -> Result<CommandResult, CommandError> {
            self.calls
                .lock()
                .unwrap()
                .push((args.to_vec(), call.clone()));
            (self.handler)(args, call)
        }
    }

    struct FixedEnv(Env);

    #[async_trait]
    impl EnvSourceProvider for FixedEnv {
        async fn build(&self, _project: Option<&str>) -> Env {
            self.0.clone()
        }
    }

    struct NoNetwork;

    #[async_trait]
    impl HttpGet for NoNetwork {
        async fn get(
            &self,
            _: &str,
            _: &str,
            _: bool,
            _: Duration,
        ) -> Result<HttpReply, HttpFailure> {
            Err(HttpFailure::Other("the test has no network".into()))
        }
    }

    /// A rig: a config directory and a workspace on disk, a manager that probes with `probe`.
    struct Rig {
        _dir: tempfile::TempDir,
        config_dir: std::path::PathBuf,
        workspace: String,
        files: ClaudeConfig,
        manager: McpManager,
        env: FixedEnv,
    }

    impl Rig {
        fn new() -> Self {
            Self::with_probe(Arc::new(NoNetwork))
        }

        fn with_probe(probe: Arc<dyn HttpGet>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let config_dir = dir.path().join("cfg");
            let workspace = dir.path().join("ws");
            std::fs::create_dir_all(&config_dir).unwrap();
            std::fs::create_dir_all(workspace.join(".claude")).unwrap();
            let files = ClaudeConfig::new(Some(&config_dir), &dir.path().join("home"));
            Self {
                config_dir,
                workspace: workspace.to_string_lossy().into_owned(),
                files,
                manager: McpManager::new(probe),
                env: FixedEnv(Env::new()),
                _dir: dir,
            }
        }

        fn cx<'a>(&'a self, exec: &'a dyn CliExec) -> McpContext<'a> {
            McpContext {
                files: self.files.clone(),
                exec,
                live: None,
                env_source: &self.env,
            }
        }

        fn write_claude_json(&self, data: Value) {
            std::fs::write(self.config_dir.join(".claude.json"), data.to_string()).unwrap();
        }

        fn read_claude_json(&self) -> Value {
            serde_json::from_str(
                &std::fs::read_to_string(self.config_dir.join(".claude.json")).unwrap(),
            )
            .unwrap()
        }
    }

    fn server(name: &str, overrides: Value) -> JsonObject {
        let mut base = json!({
            "name": name,
            "status": "failed",
            "scope": "user",
            "config": { "type": "sse", "url": "http://localhost:64342/sse" },
            "tools": [],
            "error": "Unable to connect: connection refused."
        })
        .as_object()
        .cloned()
        .unwrap();
        for (key, value) in overrides.as_object().unwrap() {
            base.insert(key.clone(), value.clone());
        }
        base
    }

    fn command_error(stdout: &str, stderr: &str) -> CommandError {
        CommandError {
            kind: CommandErrorKind::Exited(Some(1)),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    // --- merge_disabled_servers -------------------------------------------------------------------

    // Regression: `claude mcp list` still reports disabled servers (it ignores disabledMcpServers),
    // so a server present in the list AND in the disabled set must be overridden to DISABLED, not
    // left as its live FAILED status.
    #[tokio::test]
    async fn overrides_a_disabled_server_that_still_appears_in_the_list() {
        let mut servers = vec![
            server("jetbrains", json!({})),
            server(
                "playwright",
                json!({ "status": "connected", "error": null }),
            ),
        ];
        let fetched = AtomicUsize::new(0);
        merge_disabled_servers(&mut servers, &strings(&["jetbrains"]), |_| {
            fetched.fetch_add(1, AtomicOrdering::SeqCst);
            async { None }
        })
        .await;
        assert_eq!(servers[0]["status"], "disabled");
        assert_eq!(servers[0]["error"], Value::Null);
        // The non-disabled server is untouched.
        assert_eq!(servers[1]["status"], "connected");
        // No synthetic fetch is needed since it was already in the list.
        assert_eq!(fetched.load(AtomicOrdering::SeqCst), 0);
    }

    #[tokio::test]
    async fn adds_a_synthetic_disabled_entry_for_a_config_only_server_forcing_disabled_even_if_details_report_failed(
    ) {
        let mut servers: Vec<JsonObject> = Vec::new();
        let asked = Mutex::new(Vec::<String>::new());
        merge_disabled_servers(&mut servers, &strings(&["config-only"]), |name| {
            asked.lock().unwrap().push(name.to_owned());
            async { Some(server("config-only", json!({ "status": "failed" }))) }
        })
        .await;
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0]["name"], "config-only");
        assert_eq!(servers[0]["status"], "disabled");
        assert_eq!(servers[0]["error"], Value::Null);
        // Config details (transport/url) are preserved from the fetch.
        assert_eq!(servers[0]["config"]["url"], "http://localhost:64342/sse");
        assert_eq!(*asked.lock().unwrap(), ["config-only"]);
    }

    #[tokio::test]
    async fn falls_back_to_a_minimal_user_scope_entry_when_details_are_unavailable() {
        let mut servers: Vec<JsonObject> = Vec::new();
        merge_disabled_servers(&mut servers, &strings(&["ghost"]), |_| async { None }).await;
        assert_eq!(
            Value::Object(servers[0].clone()),
            json!({ "name": "ghost", "scope": "user", "config": null, "status": "disabled", "error": null })
        );
        // Nothing asked this server for its tools, so the entry must not carry a tool list at all:
        // an empty one would read as "asked, exposes none".
        assert!(!servers[0].contains_key("tools"));
    }

    #[tokio::test]
    async fn merging_an_empty_disabled_list_changes_nothing() {
        let mut servers = vec![server(
            "jetbrains",
            json!({ "status": "connected", "error": null }),
        )];
        merge_disabled_servers(&mut servers, &[], |_| async { None }).await;
        assert_eq!(servers[0]["status"], "connected");
    }

    // --- the commands run in the workspace and carry the name as one argument -----------------------

    // Regression: project/local scope writes `.mcp.json` relative to the CLI's cwd. Without
    // forwarding the workspace root, the file landed in the backend's own directory instead of the
    // user's project. Every MCP command must run with cwd === workspace root.
    #[tokio::test]
    async fn add_json_runs_in_the_workspace_so_project_scope_writes_at_its_root() {
        let exec = ScriptedExec::ok("Added", "");
        add_mcp_server(
            &exec,
            "srv",
            &json!({ "command": "npx" }),
            "project",
            Some("/ws/root"),
        )
        .await
        .unwrap();
        let (args, call) = &exec.calls()[0];
        assert_eq!(
            *args,
            [
                "mcp",
                "add-json",
                "srv",
                "{\"command\":\"npx\"}",
                "-s",
                "project"
            ]
        );
        assert_eq!(call.cwd.as_deref(), Some("/ws/root"));
    }

    // add-json passes arbitrary JSON as a positional arg, so it must opt out of the default
    // Windows shell to keep cmd.exe from tokenizing the JSON's metacharacters.
    #[tokio::test]
    async fn add_json_asks_for_the_strict_launcher() {
        let exec = ScriptedExec::ok("Added", "");
        add_mcp_server(
            &exec,
            "srv",
            &json!({ "command": "npx", "env": { "K": "a & b | c" } }),
            "user",
            None,
        )
        .await
        .unwrap();
        assert!(exec.calls()[0].1.strict);
        assert_eq!(exec.calls()[0].1.timeout, Duration::from_secs(15));
    }

    #[tokio::test]
    async fn an_unknown_scope_adds_no_scope_flag() {
        let exec = ScriptedExec::ok("Added", "");
        add_mcp_server(&exec, "srv", &json!({}), "claudeai", None)
            .await
            .unwrap();
        assert!(!exec.calls()[0].0.contains(&"-s".to_owned()));
    }

    #[tokio::test]
    async fn add_json_reports_an_error_the_cli_printed_but_not_an_already_exists_one() {
        let failing = ScriptedExec::ok("", "Error: bad config");
        let error = add_mcp_server(&failing, "srv", &json!({}), "user", None)
            .await
            .unwrap_err();
        assert_eq!(
            error.message,
            "claude mcp add-json failed: Error: bad config"
        );
        let stdout_only = ScriptedExec::ok("error: it broke", "");
        assert_eq!(
            add_mcp_server(&stdout_only, "srv", &json!({}), "user", None)
                .await
                .unwrap_err()
                .message,
            "claude mcp add-json failed: error: it broke"
        );
        let exists = ScriptedExec::ok("", "Error: MCP server srv already exists in user config");
        assert!(add_mcp_server(&exists, "srv", &json!({}), "user", None)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn a_failed_command_carries_what_the_cli_printed_in_the_message() {
        let exec = ScriptedExec::new(|_, _| Err(command_error("", "no such scope")));
        let error = add_mcp_server(&exec, "srv", &json!({}), "user", None)
            .await
            .unwrap_err();
        assert!(
            error
                .message
                .starts_with("Command failed: claude mcp add-json srv"),
            "{}",
            error.message
        );
        assert!(error.message.ends_with("no such scope"));
        assert_eq!(error.stderr, "no such scope");
    }

    #[tokio::test]
    async fn remove_runs_in_the_workspace_with_the_scope_flag() {
        let exec = ScriptedExec::ok("Removed", "");
        remove_mcp_server(&exec, "srv", "project", Some("/ws/root"))
            .await
            .unwrap();
        let (args, call) = &exec.calls()[0];
        assert_eq!(*args, ["mcp", "remove", "srv", "-s", "project"]);
        assert_eq!(call.cwd.as_deref(), Some("/ws/root"));
        assert!(call.strict);
    }

    #[tokio::test]
    async fn remove_reports_an_error_on_stderr() {
        let exec = ScriptedExec::ok("", "Error: no such server");
        let error = remove_mcp_server(&exec, "srv", "user", None)
            .await
            .unwrap_err();
        assert_eq!(
            error.message,
            "claude mcp remove failed: Error: no such server"
        );
    }

    #[tokio::test]
    async fn logout_resolves_the_cli_message_trimmed_with_the_untouched_name() {
        let exec = ScriptedExec::ok("  Removed OAuth tokens for aib spaced\n", "");
        let output = logout_mcp_server(&exec, "aib spaced", Some("/w"))
            .await
            .unwrap();
        assert_eq!(output, "Removed OAuth tokens for aib spaced");
        let (args, call) = &exec.calls()[0];
        assert_eq!(*args, ["mcp", "logout", "aib spaced"]);
        assert!(call.strict);
        assert_eq!(call.cwd.as_deref(), Some("/w"));
    }

    #[tokio::test]
    async fn logout_falls_back_to_stderr_when_the_cli_prints_nothing_on_stdout() {
        let exec = ScriptedExec::ok("", "No OAuth tokens stored for x\n");
        assert_eq!(
            logout_mcp_server(&exec, "x", None).await.unwrap(),
            "No OAuth tokens stored for x"
        );
    }

    #[tokio::test]
    async fn logout_passes_a_hostile_name_through_as_one_argument() {
        let exec = ScriptedExec::ok("ok", "");
        logout_mcp_server(&exec, "a & echo INJECTED", None)
            .await
            .unwrap();
        assert_eq!(exec.calls()[0].0, ["mcp", "logout", "a & echo INJECTED"]);
    }

    #[tokio::test]
    async fn logout_fails_with_the_cli_output_attached_when_the_command_fails() {
        let exec = ScriptedExec::new(|_, _| Err(command_error("", "unknown server x")));
        let error = logout_mcp_server(&exec, "x", None).await.unwrap_err();
        assert_eq!(error.stderr, "unknown server x");
    }

    #[tokio::test]
    async fn a_launcher_the_platform_refused_is_worded_by_the_refusal() {
        use crate::cli::win_exec::LaunchRefused;
        let exec = ScriptedExec::new(|_, _| {
            Err(CommandError {
                kind: CommandErrorKind::Refused(LaunchRefused(
                    "Cannot run this command on Windows: argument #4 contains a '%' character"
                        .into(),
                )),
                stdout: String::new(),
                stderr: String::new(),
            })
        });
        let error = add_mcp_server(&exec, "a%b", &json!({}), "user", None)
            .await
            .unwrap_err();
        assert!(error.message.contains("'%'"));
    }

    #[test]
    fn a_missing_program_is_worded_like_a_spawn_error() {
        let failure = CliFailure::from_command(
            &strings(&["mcp", "list"]),
            CommandError {
                kind: CommandErrorKind::Spawn(std::io::ErrorKind::NotFound.into()),
                stdout: String::new(),
                stderr: String::new(),
            },
        );
        assert_eq!(failure.message, "spawn claude ENOENT");
    }

    // --- reconnect: `mcp get` with the name as data ---------------------------------------------------

    const GET_OUTPUT: &str = "aib spaced:
  Scope: User config (available in all your projects)
  Status: ✔ Connected
  Type: http
  URL: http://127.0.0.1:19900/mcp
";

    #[tokio::test]
    async fn the_reconnect_probe_calls_mcp_get_strictly_with_the_untouched_name() {
        let rig = Rig::new();
        let exec = ScriptedExec::ok(GET_OUTPUT, "");
        let server = rig
            .manager
            .reconnect_mcp_server(&rig.cx(&exec), "aib spaced", Some("/ws/root"))
            .await
            .unwrap();
        assert_eq!(server["name"], "aib spaced");
        let (args, call) = &exec.calls()[0];
        assert_eq!(*args, ["mcp", "get", "aib spaced"]);
        assert!(call.strict);
        assert_eq!(call.cwd.as_deref(), Some("/ws/root"));
        assert_eq!(call.timeout, Duration::from_secs(12));
    }

    #[tokio::test]
    async fn reconnect_gives_none_when_the_cli_fails_or_prints_no_server() {
        let rig = Rig::new();
        let failing = ScriptedExec::new(|_, _| Err(command_error("", "boom")));
        assert!(rig
            .manager
            .reconnect_mcp_server(&rig.cx(&failing), "x", None)
            .await
            .is_none());
        let nonsense = ScriptedExec::ok("not a server\n", "");
        assert!(rig
            .manager
            .reconnect_mcp_server(&rig.cx(&nonsense), "x", None)
            .await
            .is_none());
    }

    // --- the list through the official commands ------------------------------------------------------

    #[tokio::test]
    async fn mcp_get_during_a_cli_sourced_list_is_strict_too() {
        let rig = Rig::new();
        let exec = ScriptedExec::new(|args, _| {
            if args[1] == "list" {
                return Ok(CommandResult {
                    stdout: "aib spaced: http://127.0.0.1:19900/mcp (HTTP) - ✔ Connected".into(),
                    stderr: String::new(),
                });
            }
            Ok(CommandResult {
                stdout: GET_OUTPUT.into(),
                stderr: String::new(),
            })
        });
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), Some("/ws/none"), None)
            .await
            .unwrap();
        assert_eq!(result.servers.len(), 1);
        let gets: Vec<_> = exec
            .calls()
            .into_iter()
            .filter(|(args, _)| args[1] == "get")
            .collect();
        assert!(!gets.is_empty());
        for (args, call) in gets {
            assert_eq!(args, ["mcp", "get", "aib spaced"]);
            assert!(call.strict);
        }
        // `mcp list` is the one that is not.
        assert!(
            !exec
                .calls()
                .iter()
                .find(|(args, _)| args[1] == "list")
                .unwrap()
                .1
                .strict
        );
    }

    #[tokio::test]
    async fn a_list_that_prints_nothing_spawns_no_per_server_commands() {
        let rig = Rig::new();
        let exec = ScriptedExec::ok("Checking MCP server health…\n", "");
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, None)
            .await
            .unwrap();
        assert!(result.servers.is_empty());
        assert_eq!(exec.calls().len(), 1);
        assert_eq!(result.config_path, rig.files.claude_json_display_path());
    }

    #[tokio::test]
    async fn a_failing_list_command_is_an_empty_list_not_an_error() {
        let rig = Rig::new();
        let exec = ScriptedExec::new(|_, _| Err(command_error("", "no claude")));
        assert!(rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, None)
            .await
            .unwrap()
            .servers
            .is_empty());
    }

    #[tokio::test]
    async fn the_settings_file_config_replaces_what_mcp_get_reported_verbatim() {
        // `claude mcp get` drops headers and omits config for non-connected servers.
        let rig = Rig::new();
        rig.write_claude_json(json!({ "mcpServers": { "api": { "type": "http", "url": "http://127.0.0.1:1/mcp", "headers": { "X-Key": "secret" } } } }));
        let exec = ScriptedExec::new(|args, _| {
            if args[1] == "list" {
                return Ok(CommandResult {
                    stdout: "api: http://127.0.0.1:1/mcp (HTTP) - ✘ Failed to connect".into(),
                    stderr: String::new(),
                });
            }
            Ok(CommandResult {
                stdout: "api:\n  Scope: User config (available in all your projects)\n  Status: ✘ Failed to connect\n  Type: http\n  URL: http://127.0.0.1:1/mcp\n".into(),
                stderr: String::new(),
            })
        });
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, None)
            .await
            .unwrap();
        assert_eq!(
            result.servers[0]["config"],
            json!({ "type": "http", "url": "http://127.0.0.1:1/mcp", "headers": { "X-Key": "secret" } })
        );
    }

    #[tokio::test]
    async fn project_and_local_servers_take_their_config_from_their_own_files() {
        let rig = Rig::new();
        std::fs::write(
            Path::new(&rig.workspace).join(".mcp.json"),
            json!({ "mcpServers": { "proj": { "command": "p", "env": { "A": "1" } } } })
                .to_string(),
        )
        .unwrap();
        rig.write_claude_json(json!({ "projects": { rig.workspace.clone(): { "mcpServers": { "loc": { "command": "l" } } } } }));
        let exec = ScriptedExec::new(|args, _| {
            if args[1] == "list" {
                return Ok(CommandResult {
                    stdout: "proj: p - ✔ Connected\nloc: l - ✔ Connected".into(),
                    stderr: String::new(),
                });
            }
            let (name, scope) = if args[2] == "proj" {
                ("proj", "Project config (shared via .mcp.json)")
            } else {
                ("loc", "Local config (private to you in this project)")
            };
            Ok(CommandResult {
                stdout: format!("{name}:\n  Scope: {scope}\n  Status: ✔ Connected\n"),
                stderr: String::new(),
            })
        });
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), Some(&rig.workspace), None)
            .await
            .unwrap();
        let by_name: HashMap<&str, &JsonObject> = result
            .servers
            .iter()
            .map(|s| (s["name"].as_str().unwrap(), s))
            .collect();
        assert_eq!(
            by_name["proj"]["config"],
            json!({ "command": "p", "env": { "A": "1" } })
        );
        assert_eq!(by_name["loc"]["config"], json!({ "command": "l" }));
        // project before local, as the list groups them
        assert_eq!(result.servers[0]["name"], "proj");
        assert_eq!(result.servers[1]["name"], "loc");
    }

    #[tokio::test]
    async fn disabled_servers_are_applied_and_config_only_ones_are_added() {
        let rig = Rig::new();
        rig.write_claude_json(json!({ "disabledMcpServers": ["alpha", "config-only", 7] }));
        let exec = ScriptedExec::new(|args, _| {
            match (args[1].as_str(), args.get(2).map(String::as_str)) {
                ("list", _) => Ok(CommandResult {
                    stdout: "alpha: npx a - ✘ Failed to connect\nbeta: npx b - ✔ Connected".into(),
                    stderr: String::new(),
                }),
                ("get", Some(name)) => {
                    let status = if name == "beta" {
                        "✔ Connected"
                    } else {
                        "✘ Failed to connect"
                    };
                    Ok(CommandResult {
                        stdout: format!("{name}:\n  Scope: User config (available in all your projects)\n  Status: {status}\n  Type: stdio\n  Command: npx\n  Args: x\n"),
                        stderr: String::new(),
                    })
                }
                _ => unreachable!(),
            }
        });
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, None)
            .await
            .unwrap();
        let states: Vec<(&str, &str)> = result
            .servers
            .iter()
            .map(|s| (s["name"].as_str().unwrap(), s["status"].as_str().unwrap()))
            .collect();
        assert_eq!(
            states,
            [
                ("alpha", "disabled"),
                ("beta", "connected"),
                ("config-only", "disabled")
            ]
        );
        assert_eq!(result.servers[0]["error"], Value::Null);
    }

    #[tokio::test]
    async fn a_disabled_server_alone_is_a_list_even_when_the_cli_reports_nothing() {
        let rig = Rig::new();
        rig.write_claude_json(json!({ "disabledMcpServers": ["only"] }));
        let exec = ScriptedExec::new(|args, _| {
            if args[1] == "list" {
                return Ok(CommandResult {
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            Err(command_error("", "no such server"))
        });
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, None)
            .await
            .unwrap();
        assert_eq!(result.servers.len(), 1);
        assert_eq!(result.servers[0]["scope"], "user");
        assert_eq!(result.servers[0]["status"], "disabled");
    }

    // A placeholder nothing defines is left in the config verbatim rather than blanked, so the
    // server starts with the literal text as a setting and fails in whatever way that causes,
    // silently, in the case #364 was filed for. The list carries the unresolved names so the panel
    // can say which ones they are.
    fn probe_listing() -> ScriptedExec {
        ScriptedExec::new(|args, _| {
            if args[1] == "list" {
                return Ok(CommandResult {
                    stdout: "Checking MCP server health…\n\nprobe: /bin/sh -c true - ✔ Connected"
                        .into(),
                    stderr: String::new(),
                });
            }
            Ok(CommandResult {
                stdout: "probe:\n  Scope: Project config (shared via .mcp.json)\n  Status: ✔ Connected\n  Type: stdio\n  Command: /bin/sh\n  Args: -c true\n  Environment:\n\nTo remove this server, run: claude mcp remove \"probe\" -s project".into(),
                stderr: String::new(),
            })
        })
    }

    fn write_probe_project(rig: &Rig) {
        std::fs::write(
            Path::new(&rig.workspace).join(".mcp.json"),
            json!({ "mcpServers": { "probe": { "command": "/bin/sh", "args": ["-c", "true"], "env": { "SECRET": "${NEEDED_VAR}" } } } }).to_string(),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn names_the_variable_when_no_layer_defines_it() {
        let rig = Rig::new();
        write_probe_project(&rig);
        let exec = probe_listing();
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), Some(&rig.workspace), None)
            .await
            .unwrap();
        assert_eq!(result.servers.len(), 1);
        assert_eq!(result.servers[0]["missingVars"], json!(["NEEDED_VAR"]));
    }

    #[tokio::test]
    async fn reports_nothing_once_a_layer_defines_the_value() {
        let mut rig = Rig::new();
        write_probe_project(&rig);
        rig.env = FixedEnv(Env::new().with("NEEDED_VAR", "resolved"));
        let exec = probe_listing();
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), Some(&rig.workspace), None)
            .await
            .unwrap();
        assert_eq!(result.servers[0]["missingVars"], json!([]));
    }

    #[tokio::test]
    async fn a_server_with_no_config_has_no_missing_vars() {
        let rig = Rig::new();
        let exec = ScriptedExec::new(|args, _| {
            if args[1] == "list" {
                return Ok(CommandResult {
                    stdout: "claude.ai Drive: https://x.example - ✔ Connected".into(),
                    stderr: String::new(),
                });
            }
            Ok(CommandResult {
                stdout: "claude.ai Drive:\n  Scope: claude.ai config\n  Status: ✔ Connected\n"
                    .into(),
                stderr: String::new(),
            })
        });
        let result = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, None)
            .await
            .unwrap();
        assert_eq!(result.servers[0]["missingVars"], json!([]));
    }

    // --- the list from a live CLI ---------------------------------------------------------------------

    #[tokio::test]
    async fn a_live_cli_answers_the_list_and_no_command_is_run() {
        use crate::cli::ControlResponseWaiters;
        struct Live(ControlResponseWaiters);
        #[async_trait]
        impl LiveCli for Live {
            fn find_live_session(&self, _: &str) -> Option<String> {
                Some("s".into())
            }
            fn control(&self) -> &ControlResponseWaiters {
                &self.0
            }
            async fn send_control_request(&self, _: &str, request_id: &str, _: &Value) -> bool {
                self.0.settle(&json!({ "type": "control_response", "response": {
                    "subtype": "success", "request_id": request_id,
                    "response": { "mcpServers": [
                        { "name": "zeta", "status": "connected", "scope": "user", "tools": [{ "name": "t" }] },
                        { "name": "Alpha", "status": "needs-auth", "scope": "claudeai" }
                    ] }
                } }));
                true
            }
        }
        let rig = Rig::new();
        rig.write_claude_json(json!({ "disabledMcpServers": ["ghost"] }));
        let exec = ScriptedExec::new(|_, _| panic!("a live list must not run the CLI"));
        let live = Live(ControlResponseWaiters::new());
        let cx = McpContext {
            files: rig.files.clone(),
            exec: &exec,
            live: Some(&live),
            env_source: &rig.env,
        };
        let result = rig
            .manager
            .get_mcp_servers(&cx, Some("/work"), None)
            .await
            .unwrap();
        let names: Vec<&str> = result
            .servers
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        // user before claudeai; the config-only disabled server is synthesised without spawning.
        assert_eq!(names, ["ghost", "zeta", "Alpha"]);
        assert_eq!(result.servers[0]["status"], "disabled");
        assert_eq!(result.servers[1]["tools"], json!([{ "name": "t" }]));
        assert!(exec.calls().is_empty());
    }

    // --- the probe of a failing URL -------------------------------------------------------------------

    struct Probe(Mutex<HashMap<String, Result<HttpReply, HttpFailure>>>);

    #[async_trait]
    impl HttpGet for Probe {
        async fn get(
            &self,
            url: &str,
            accept: &str,
            read_body: bool,
            _: Duration,
        ) -> Result<HttpReply, HttpFailure> {
            assert!(!read_body && accept.contains("text/event-stream"));
            self.0
                .lock()
                .unwrap()
                .get(url)
                .cloned()
                .unwrap_or(Err(HttpFailure::Other(String::new())))
        }
    }

    #[tokio::test]
    async fn a_failing_url_server_gets_the_reason_the_probe_found() {
        let reply = |status: u16, text: &str| {
            Ok(HttpReply {
                status,
                status_text: text.into(),
                body: String::new(),
            })
        };
        let probe = Probe(Mutex::new(HashMap::from([
            ("http://a/".to_owned(), reply(500, "Internal Server Error")),
            ("http://b/".to_owned(), Err(HttpFailure::ConnectionRefused)),
            ("http://c/".to_owned(), Err(HttpFailure::HostNotFound)),
            ("http://d/".to_owned(), Err(HttpFailure::TimedOut)),
            ("http://e/".to_owned(), reply(200, "OK")),
            ("http://f/".to_owned(), reply(503, "")),
        ])));
        let manager = McpManager::new(Arc::new(probe));
        let probe_url = |url: &'static str| {
            let manager = &manager;
            async move { manager.probe_url(url).await }
        };
        assert_eq!(
            probe_url("http://a/").await.as_deref(),
            Some("HTTP 500 Internal Server Error")
        );
        assert_eq!(
            probe_url("http://b/").await.as_deref(),
            Some("Unable to connect: connection refused. Is the server running at http://b/?")
        );
        assert_eq!(
            probe_url("http://c/").await.as_deref(),
            Some("Unable to connect: hostname not found. Is the URL correct? (http://c/)")
        );
        assert_eq!(
            probe_url("http://d/").await.as_deref(),
            Some("Connection timed out. Is the server running at http://d/?")
        );
        assert_eq!(probe_url("http://e/").await, None);
        // A reply with no reason phrase keeps Node's trailing space.
        assert_eq!(probe_url("http://f/").await.as_deref(), Some("HTTP 503 "));
        assert_eq!(
            probe_url("http://g/").await.as_deref(),
            Some("Connection failed")
        );
    }

    #[tokio::test]
    async fn only_failed_and_needs_auth_servers_with_a_url_are_probed() {
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        struct Recording(Arc<Mutex<Vec<String>>>);
        #[async_trait]
        impl HttpGet for Recording {
            async fn get(
                &self,
                url: &str,
                _: &str,
                _: bool,
                _: Duration,
            ) -> Result<HttpReply, HttpFailure> {
                self.0.lock().unwrap().push(url.to_owned());
                Err(HttpFailure::ConnectionRefused)
            }
        }
        let manager = McpManager::new(Arc::new(Recording(Arc::clone(&asked))));
        let with = |status: &str, config: Value| {
            server(
                "s",
                json!({ "status": status, "config": config, "error": null }),
            )
        };
        for case in [
            with("connected", json!({ "url": "http://connected/" })),
            with("pending", json!({ "url": "http://pending/" })),
            with("failed", json!({ "command": "npx" })),
            with("failed", Value::Null),
            with("failed", json!({ "url": 7 })),
        ] {
            let enriched = manager.enrich_with_probe_error(case.clone()).await;
            assert_eq!(enriched, case);
        }
        assert!(asked.lock().unwrap().is_empty());
        let failed = manager
            .enrich_with_probe_error(with("failed", json!({ "url": "http://failed/" })))
            .await;
        let auth = manager
            .enrich_with_probe_error(with("needs-auth", json!({ "url": "http://auth/" })))
            .await;
        assert!(failed["error"]
            .as_str()
            .unwrap()
            .starts_with("Unable to connect: connection refused"));
        assert!(auth["error"].as_str().unwrap().contains("http://auth/"));
        assert_eq!(*asked.lock().unwrap(), ["http://failed/", "http://auth/"]);
    }

    // --- enable / disable ------------------------------------------------------------------------------

    #[tokio::test]
    async fn disabling_adds_the_name_once_and_enabling_takes_it_out() {
        let rig = Rig::new();
        rig.write_claude_json(json!({ "keepMe": { "deep": 1 }, "disabledMcpServers": ["a", 3] }));
        set_mcp_server_enabled(&rig.files, "b", false)
            .await
            .unwrap();
        set_mcp_server_enabled(&rig.files, "b", false)
            .await
            .unwrap();
        assert_eq!(
            rig.read_claude_json()["disabledMcpServers"],
            json!(["a", 3, "b"])
        );
        set_mcp_server_enabled(&rig.files, "a", true).await.unwrap();
        let saved = rig.read_claude_json();
        assert_eq!(saved["disabledMcpServers"], json!([3, "b"]));
        // Every other key is as the user left it.
        assert_eq!(saved["keepMe"], json!({ "deep": 1 }));
    }

    #[tokio::test]
    async fn disabling_creates_the_list_when_the_file_has_none_or_does_not_exist() {
        let rig = Rig::new();
        set_mcp_server_enabled(&rig.files, "x", false)
            .await
            .unwrap();
        assert_eq!(rig.read_claude_json()["disabledMcpServers"], json!(["x"]));
        rig.write_claude_json(json!({ "disabledMcpServers": "not-a-list" }));
        set_mcp_server_enabled(&rig.files, "y", false)
            .await
            .unwrap();
        assert_eq!(rig.read_claude_json()["disabledMcpServers"], json!(["y"]));
    }

    #[tokio::test]
    async fn a_claude_json_that_cannot_be_read_is_never_overwritten() {
        // Issue #386: a one-key file must not replace the user's.
        let rig = Rig::new();
        std::fs::write(rig.config_dir.join(".claude.json"), "{ not json").unwrap();
        let error = set_mcp_server_enabled(&rig.files, "x", false)
            .await
            .unwrap_err();
        assert!(
            error.starts_with("Failed to disable MCP server \"x\": refusing to overwrite"),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(rig.config_dir.join(".claude.json")).unwrap(),
            "{ not json"
        );
        let error = set_mcp_server_enabled(&rig.files, "x", true)
            .await
            .unwrap_err();
        assert!(error.starts_with("Failed to enable MCP server \"x\":"));
    }

    // --- ordering --------------------------------------------------------------------------------------

    #[test]
    fn names_sort_the_way_a_person_expects() {
        let mut names = vec![
            "server-10",
            "Zed",
            "alpha",
            "Beta",
            "server-02",
            "_under",
            "server 1",
            "beta",
            "7zip",
        ];
        names.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(
            names,
            [
                "_under",
                "7zip",
                "alpha",
                "beta",
                "Beta",
                "server 1",
                "server-02",
                "server-10",
                "Zed"
            ]
        );
    }

    #[test]
    fn scopes_rank_project_local_user_claudeai_managed_enterprise_then_the_rest() {
        let rank = |scope: &str| scope_rank(&server("s", json!({ "scope": scope })));
        let ranks: Vec<usize> = [
            "project",
            "local",
            "user",
            "claudeai",
            "managed",
            "enterprise",
            "dynamic",
        ]
        .iter()
        .map(|s| rank(s))
        .collect();
        assert_eq!(ranks, [0, 1, 2, 3, 4, 5, 99]);
    }

    // --- cancellation and the concurrency cap ---------------------------------------------------------

    const NAMES: usize = 20;

    fn names() -> Vec<String> {
        (0..NAMES).map(|i| format!("server-{i:02}")).collect()
    }

    /// A CLI whose `mcp get` calls stay open until the test completes them, one by one.
    #[derive(Default)]
    struct Controlled {
        state: Mutex<ControlledState>,
    }

    #[derive(Default)]
    struct ControlledState {
        pending: Vec<(
            String,
            tokio::sync::oneshot::Sender<Result<CommandResult, CommandError>>,
        )>,
        active: usize,
        peak: usize,
        started: Vec<String>,
    }

    struct ActiveGuard<'a>(&'a Controlled);

    impl Drop for ActiveGuard<'_> {
        fn drop(&mut self) {
            self.0.state.lock().unwrap().active -= 1;
        }
    }

    #[async_trait]
    impl CliExec for Controlled {
        async fn exec(
            &self,
            args: &[String],
            call: &ExecCall,
        ) -> Result<CommandResult, CommandError> {
            if args[1] == "list" {
                let stdout = names()
                    .iter()
                    .rev()
                    .map(|name| format!("{name}: fixture-command - ✔ Connected"))
                    .collect::<Vec<_>>()
                    .join("\n");
                return Ok(CommandResult {
                    stdout,
                    stderr: String::new(),
                });
            }
            assert_eq!(args[..2], ["mcp", "get"]);
            let name = args[2].clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            {
                let mut state = self.state.lock().unwrap();
                state
                    .started
                    .push(format!("{}/{name}", call.cwd.as_deref().unwrap_or("")));
                state.active += 1;
                state.peak = state.peak.max(state.active);
                state.pending.push((name, tx));
            }
            let _active = ActiveGuard(self);
            rx.await
                .unwrap_or_else(|_| Err(command_error("", "dropped")))
        }
    }

    impl Controlled {
        fn pending(&self) -> usize {
            self.state.lock().unwrap().pending.len()
        }

        /// Finish the NEWEST admitted call, to exercise out-of-order work.
        fn finish_newest(&self, fail: bool) -> bool {
            let Some((name, tx)) = self.state.lock().unwrap().pending.pop() else {
                return false;
            };
            let reply = if fail {
                Err(command_error("", "controlled CLI failure"))
            } else {
                let n: usize = name[name.len() - 2..].parse().unwrap();
                Ok(CommandResult {
                    stdout: format!(
                        "{name}:\n  Scope: User config (available in all your projects)\n  Status: {}\n  Type: stdio\n  Command: fixture-command\n  Args: --name {name}\n",
                        if n % 4 == 0 { "✘ Failed to connect" } else { "✔ Connected" }
                    ),
                    stderr: String::new(),
                })
            };
            let _ = tx.send(reply);
            true
        }
    }

    /// Wait for real (file reads run on other threads) until `ready` holds.
    async fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !ready() {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {what}"
            );
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    /// Drive `total` completions, checking before each that at most two are in flight and that the
    /// two slots are both busy while enough work waits.
    async fn drain(controlled: &Controlled, total: usize, failing: &[&str]) {
        for done in 0..total {
            let expected = (total - done).min(2);
            wait_until("the next probes to be admitted", || {
                controlled.pending() == expected
            })
            .await;
            let newest = controlled
                .state
                .lock()
                .unwrap()
                .pending
                .last()
                .map(|(name, _)| name.clone())
                .unwrap();
            controlled.finish_newest(failing.contains(&newest.as_str()));
        }
        wait_until("every probe to end", || {
            controlled.state.lock().unwrap().active == 0
        })
        .await;
    }

    fn user_config_for_all(rig: &Rig) {
        let servers: serde_json::Map<String, Value> = names()
            .into_iter()
            .map(|name| (name.clone(), json!({ "command": "fixture-command", "args": ["--name", name.clone()], "env": { "USER_VALUE": format!("value-{name}") } })))
            .collect();
        rig.write_claude_json(json!({ "mcpServers": servers }));
    }

    #[tokio::test]
    async fn visits_all_20_servers_with_at_most_two_children_and_preserves_statuses_config_and_order(
    ) {
        let rig = Rig::new();
        user_config_for_all(&rig);
        let controlled = Controlled::default();
        let cx = rig.cx(&controlled);
        let (result, ()) = tokio::join!(
            rig.manager
                .get_mcp_servers(&cx, Some("/fixture/project"), None),
            drain(&controlled, NAMES, &[])
        );
        let servers = result.unwrap().servers;
        let state = controlled.state.lock().unwrap();
        assert_eq!(state.peak, 2);
        assert_eq!(state.started.len(), NAMES);
        let got: Vec<String> = servers
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(got, names());
        let config_file: Value = rig.read_claude_json();
        for server in &servers {
            let name = server["name"].as_str().unwrap();
            assert_eq!(server["config"], config_file["mcpServers"][name]);
            let failed = name[name.len() - 2..].parse::<usize>().unwrap() % 4 == 0;
            assert_eq!(
                server["status"],
                if failed { "failed" } else { "connected" },
                "{name}"
            );
            assert_eq!(
                server["error"],
                if failed {
                    json!("Failed to connect")
                } else {
                    Value::Null
                }
            );
            assert!(!server.contains_key("tools"));
        }
    }

    #[tokio::test]
    async fn releases_failed_slots_keeps_the_failure_policy_and_shares_the_cap_between_simultaneous_panels(
    ) {
        let rig = Rig::new();
        user_config_for_all(&rig);
        let controlled = Controlled::default();
        let cx = rig.cx(&controlled);
        let failures = ["server-02", "server-09", "server-17"];
        let (first, second, ()) = tokio::join!(
            rig.manager.get_mcp_servers(&cx, Some("/fixture/a"), None),
            rig.manager.get_mcp_servers(&cx, Some("/fixture/b"), None),
            drain(&controlled, NAMES * 2, &failures)
        );
        assert_eq!(controlled.state.lock().unwrap().peak, 2);
        assert_eq!(controlled.state.lock().unwrap().started.len(), NAMES * 2);
        let expected: Vec<String> = names()
            .into_iter()
            .filter(|n| !failures.contains(&n.as_str()))
            .collect();
        for result in [first.unwrap(), second.unwrap()] {
            let got: Vec<String> = result
                .servers
                .iter()
                .map(|s| s["name"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(got, expected);
        }
    }

    #[tokio::test]
    async fn does_not_start_queued_probes_after_the_requester_goes_away() {
        let rig = Rig::new();
        user_config_for_all(&rig);
        let controlled = Controlled::default();
        let cx = rig.cx(&controlled);
        let signal = CancelSignal::new();
        let request = rig
            .manager
            .get_mcp_servers(&cx, Some("/fixture/closing"), Some(&signal));
        let driver = async {
            wait_until("two probes", || {
                controlled.state.lock().unwrap().started.len() == 2
            })
            .await;
            signal.cancel();
            // The two admitted probes end; nothing queued behind them may start.
            wait_until("the admitted probes to end", || {
                controlled.state.lock().unwrap().active == 0
            })
            .await;
            while controlled.finish_newest(false) {}
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(controlled.state.lock().unwrap().started.len(), 2);
        };
        let (result, ()) = tokio::join!(request, driver);
        assert_eq!(result.unwrap_err(), CANCELLED);
        assert_eq!(controlled.state.lock().unwrap().started.len(), 2);
    }

    #[tokio::test]
    async fn a_request_that_was_already_called_off_starts_nothing() {
        let rig = Rig::new();
        let exec = ScriptedExec::ok("", "");
        let signal = CancelSignal::new();
        signal.cancel();
        let error = rig
            .manager
            .get_mcp_servers(&rig.cx(&exec), None, Some(&signal))
            .await
            .unwrap_err();
        assert_eq!(error, CANCELLED);
        assert!(exec.calls().is_empty());
    }
}
