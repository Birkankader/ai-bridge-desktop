//! The MCP handlers: `GET_MCP_SERVERS`, `RECONNECT_MCP_SERVER`, `AUTHENTICATE_MCP_SERVER`,
//! `CANCEL_MCP_SERVER_AUTHENTICATION`, `CLEAR_MCP_SERVER_AUTH`, `SET_MCP_SERVER_ENABLED`,
//! `SUBMIT_MCP_OAUTH_CALLBACK_URL`, `ADD_MCP_SERVER`, `REMOVE_MCP_SERVER`, `SEARCH_MCP_REGISTRY` and
//! `GET_MCP_SERVER_TOOLS`, and the push `MCP_SERVER_AUTHENTICATION_STATUS` of a sign-in run.
//!
//! Ports `getMcpServersHandler.ts`, `mcpActionsHandler.ts` and `getMcpServerToolsHandler.ts` and
//! their tests. The contract is Node's, exactly: every one of these handlers answers with
//! `ACK { requestId, status: 'ok' | 'error', ... }` and never with `ERROR`, because the UI reads the
//! `status`. (`GET_MCP_SERVER_TOOLS` adds a third status, `needs-auth`.)
//!
//! `SUBMIT_MCP_OAUTH_CALLBACK_URL` and `CANCEL_MCP_SERVER_AUTHENTICATION` skip the router's queue
//! (see its control-message list): they answer a handler that is still running, the sign-in.
//!
//! Where Node's dispatcher projected the request's `CLAUDE_CONFIG_DIR` onto the process before any
//! handler ran (from `payload.workingDir`), each handler here builds the request's CLI context from
//! the same payload field, so the Claude config directory is the same one.
//!
//! `ADD_MCP_SERVER`, `REMOVE_MCP_SERVER` and `CLEAR_MCP_SERVER_AUTH` run `claude mcp add-json`,
//! `remove` and `logout`, which write the CLI's configuration. An update of the app ends the process
//! and the CLI with it, so each registers in [`crate::mcp::McpServices::config_writes`] for as long as
//! its CLI runs: the install waits for it (`busy` with the reason `mcpConfig`), and while the install
//! is going ahead the request is refused with the `updateInstalling` ACK and writes nothing. The
//! read-only probes (`GET_MCP_SERVERS`' `mcp list`, `cli_version`, the `initialize` of
//! `GET_CLI_CONFIG`) are not counted.

use super::fields;
use crate::app_update::{refusal_fields, GatedRun};
use crate::cli::CliContext;
use crate::mcp::adapters::{AppLiveCli, ContextEnvSource, ContextExec, ContextLoginHost};
use crate::mcp::config_files::ClaudeConfig;
use crate::mcp::login::StartOptions;
use crate::mcp::manager::{
    add_mcp_server, logout_mcp_server, remove_mcp_server, set_mcp_server_enabled, McpContext,
};
use crate::mcp::registry::search_mcp_registry;
use crate::mcp::status::fetch_mcp_status;
use crate::mcp::tools::is_mcp_auth_error;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use serde_json::{Map, Value};
use std::sync::Arc;

// --- helpers -------------------------------------------------------------------------------------------

/// `getStringPayload(message, key)`: the string, trimmed, when it has something other than
/// whitespace in it.
fn string_payload(request: &Envelope, key: &str) -> Option<String> {
    request
        .payload_str(key)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// `ack(connectionId, message, connections, { status: 'error', error })`
fn ack_error(ctx: &Ctx, request: &Envelope, error: impl Into<String>) {
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("error", Value::String(error.into())),
        ]),
    );
}

fn missing_name(ctx: &Ctx, request: &Envelope) {
    ack_error(ctx, request, "Missing name");
}

/// Register a write to the CLI's configuration that is about to start its CLI, or answer the
/// request with the `updateInstalling` refusal (and `None`) because an update is being installed.
/// The registration lasts as long as the returned run is held: the caller keeps it until the CLI has
/// ended. The check and the registration are one critical section (see [`GatedRuns::begin`]), which
/// is what the install's busy check relies on.
///
/// [`GatedRuns::begin`]: crate::app_update::GatedRuns::begin
fn begin_config_write<'a>(ctx: &'a Ctx, request: &Envelope) -> Option<GatedRun<'a>> {
    match ctx.services.mcp.config_writes.begin() {
        Ok(run) => Some(run),
        Err(_installing) => {
            ctx.ack(request, refusal_fields());
            None
        }
    }
}

/// Everything one request needs, built from its `workingDir`.
struct Prepared {
    context: CliContext,
    files: ClaudeConfig,
    exec: ContextExec,
    env_source: ContextEnvSource,
    live: AppLiveCli,
}

impl Prepared {
    async fn new(ctx: &Ctx, working_dir: Option<&str>) -> Self {
        let services = &ctx.services;
        let context = services.cli.context(working_dir).await;
        let files = ClaudeConfig::new(context.config_dir.as_deref(), services.paths.home());
        Self {
            exec: ContextExec {
                context: context.clone(),
                files: files.clone(),
                reclaimer: Arc::clone(services.cli.mcp_reclaimer()),
            },
            env_source: ContextEnvSource::new(&context, services.paths.home()),
            live: AppLiveCli {
                chat: Arc::clone(&services.chat),
            },
            context,
            files,
        }
    }

    /// With `live`, the list may be answered by a running CLI (`mcp_status`).
    fn cx(&self, live: bool) -> McpContext<'_> {
        McpContext {
            files: self.files.clone(),
            exec: &self.exec,
            live: live.then_some(&self.live as &dyn crate::mcp::status::LiveCli),
            env_source: &self.env_source,
        }
    }
}

/// `firstNonEmpty(...values)`: the first value that is a string with something other than
/// whitespace in it, trimmed.
fn first_non_empty(values: [&str; 2]) -> Option<String> {
    values
        .into_iter()
        .map(str::trim)
        .find(|value| !value.is_empty())
        .map(str::to_owned)
}

// --- GET_MCP_SERVERS -------------------------------------------------------------------------------------

/// `GET_MCP_SERVERS`: list all MCP servers with status, scope, config and tools.
///
/// Data sources, in order:
///
/// 1. `mcp_status` asked of a CLI already running for this workspace;
/// 2. `claude mcp list` + `claude mcp get <name>`, the official commands, used whenever no live CLI
///    can answer;
/// 3. `disabledMcpServers` in `~/.claude.json` (disabled state), applied to both.
pub(super) async fn get_mcp_servers(ctx: Ctx, request: Envelope) -> HandlerResult {
    // Run the CLI in the user's workspace root so project-scope (.mcp.json) servers resolve from
    // the right place, matching the chat session's cwd.
    let working_dir = request.payload_non_empty_str("workingDir");
    let prepared = Prepared::new(&ctx, working_dir).await;
    let signal = ctx.services.mcp.signal_for(&ctx.connection);
    let result = ctx
        .services
        .mcp
        .manager
        .get_mcp_servers(&prepared.cx(true), working_dir, Some(&signal))
        .await;
    match result {
        Ok(result) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                (
                    "servers",
                    Value::Array(result.servers.into_iter().map(Value::Object).collect()),
                ),
                ("configPath", Value::String(result.config_path)),
            ]),
        ),
        Err(error) => ack_error(&ctx, &request, error),
    }
    Ok(())
}

// --- RECONNECT_MCP_SERVER ----------------------------------------------------------------------------------

/// `RECONNECT_MCP_SERVER`: re-fetch a server via `claude mcp get <name>`. The CLI health-checks the
/// connection when invoked, so re-running it serves as a CLI-first reconnect probe.
pub(super) async fn reconnect_mcp_server(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(name) = string_payload(&request, "name") else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    let working_dir = string_payload(&request, "workingDir");
    let prepared = Prepared::new(&ctx, working_dir.as_deref()).await;
    let server = ctx
        .services
        .mcp
        .manager
        .reconnect_mcp_server(&prepared.cx(false), &name, working_dir.as_deref())
        .await;
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("server", server.map_or(Value::Null, Value::Object)),
        ]),
    );
    Ok(())
}

// --- AUTHENTICATE_MCP_SERVER ---------------------------------------------------------------------------------

/// `AUTHENTICATE_MCP_SERVER { name, workingDir? }`: sign in to an MCP server by running the official
/// `claude mcp login --no-browser <name>` in a pseudo-terminal.
///
/// ACKs at once with `McpAuthenticateResponse`: `started`, or `terminal-required` with the command to
/// run by hand when no terminal is available here. A sign-in takes minutes, so its progress is not
/// this ACK: it arrives as `MCP_SERVER_AUTHENTICATION_STATUS` pushes to this window.
pub(super) async fn authenticate_mcp_server(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(name) = string_payload(&request, "name") else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    // An update of the app is being installed: the sign-in's terminal would be cut off. The login
    // checks again where it adds its run, which is the check that cannot be raced.
    if ctx.services.install_gate.is_up() {
        ctx.ack(&request, refusal_fields());
        return Ok(());
    }
    let working_dir = string_payload(&request, "workingDir");
    let prepared = Prepared::new(&ctx, working_dir.as_deref()).await;
    let answer = ctx
        .services
        .mcp
        .login
        .start(StartOptions {
            connection_id: ctx.connection.clone(),
            name,
            working_dir,
            // Progress is best effort: the window may be gone by the time the CLI says something.
            on_update: {
                let ctx = ctx.clone();
                Arc::new(move |update| {
                    ctx.send(
                        MessageType::MCP_SERVER_AUTHENTICATION_STATUS,
                        update.to_payload(),
                    );
                })
            },
            host: Arc::new(ContextLoginHost {
                context: prepared.context,
            }),
        })
        .await;
    ctx.ack(&request, answer.to_payload());
    Ok(())
}

// --- CANCEL_MCP_SERVER_AUTHENTICATION --------------------------------------------------------------------------

/// `CANCEL_MCP_SERVER_AUTHENTICATION { name }`: cancel this window's running `claude mcp login` for a
/// server. ACK `{ status: 'ok', cancelled: boolean }`.
pub(super) async fn cancel_mcp_server_authentication(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(name) = string_payload(&request, "name") else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    let cancelled = ctx.services.mcp.login.cancel(&ctx.connection, &name);
    ctx.ack(
        &request,
        fields([("status", "ok".into()), ("cancelled", cancelled.into())]),
    );
    Ok(())
}

// --- CLEAR_MCP_SERVER_AUTH ----------------------------------------------------------------------------------------

/// `CLEAR_MCP_SERVER_AUTH { name, workingDir? }`: sign out of an MCP server with the official
/// `claude mcp logout <name>`, which clears its saved OAuth credentials exactly as it does for a
/// terminal user.
///
/// ACK `{ status: 'ok', name, output }` with the CLI's own message, or `{ status: 'error', error }`
/// with what the CLI said (stderr, then stdout).
pub(super) async fn clear_mcp_server_auth(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(name) = string_payload(&request, "name") else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    let working_dir = string_payload(&request, "workingDir");
    let prepared = Prepared::new(&ctx, working_dir.as_deref()).await;
    // The logout edits the CLI's credentials; held until the CLI has ended.
    let Some(_writing) = begin_config_write(&ctx, &request) else {
        return Ok(());
    };
    match logout_mcp_server(&prepared.exec, &name, working_dir.as_deref()).await {
        Ok(output) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("name", Value::String(name)),
                ("output", Value::String(output)),
            ]),
        ),
        Err(failure) => {
            let error =
                first_non_empty([&failure.stderr, &failure.stdout]).unwrap_or(failure.message);
            ack_error(&ctx, &request, error);
        }
    }
    Ok(())
}

// --- SET_MCP_SERVER_ENABLED ---------------------------------------------------------------------------------------

/// `SET_MCP_SERVER_ENABLED { name, enabled }`: enable or disable a named MCP server by editing
/// `disabledMcpServers` in `~/.claude.json`. No CLI command exists for this: CLI users also edit the
/// file directly.
pub(super) async fn set_mcp_server_enabled_handler(ctx: Ctx, request: Envelope) -> HandlerResult {
    let name = string_payload(&request, "name");
    let enabled = request.payload_bool("enabled");
    let Some(name) = name else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    let Some(enabled) = enabled else {
        ack_error(
            &ctx,
            &request,
            "Missing or invalid enabled (must be boolean)",
        );
        return Ok(());
    };
    let working_dir = string_payload(&request, "workingDir");
    let prepared = Prepared::new(&ctx, working_dir.as_deref()).await;
    match set_mcp_server_enabled(&prepared.files, &name, enabled).await {
        Ok(()) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("name", Value::String(name)),
                ("enabled", enabled.into()),
            ]),
        ),
        Err(error) => ack_error(&ctx, &request, error),
    }
    Ok(())
}

// --- SUBMIT_MCP_OAUTH_CALLBACK_URL ------------------------------------------------------------------------------------

/// `SUBMIT_MCP_OAUTH_CALLBACK_URL { name, callbackUrl }`: paste the redirect URL into the running
/// `claude mcp login` for a server, for when the browser could not reach the CLI's own loopback
/// listener.
///
/// `callbackUrl` is read as sent and validated by the login module, which is the one place that
/// decides what may be typed into the terminal. ACK `{ status: 'ok' }` or `{ status: 'error', error
/// }`. What the CLI makes of the URL follows as `MCP_SERVER_AUTHENTICATION_STATUS`.
pub(super) async fn submit_mcp_oauth_callback_url(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(name) = string_payload(&request, "name") else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    let callback_url = request.payload_non_empty_str("callbackUrl");
    let Some(callback_url) = callback_url else {
        ack_error(&ctx, &request, "Missing callbackUrl");
        return Ok(());
    };
    let outcome = ctx
        .services
        .mcp
        .login
        .submit_callback_url(&ctx.connection, &name, callback_url);
    ctx.ack(&request, outcome.to_payload());
    Ok(())
}

// --- ADD_MCP_SERVER ----------------------------------------------------------------------------------------------------

/// `ADD_MCP_SERVER { name, config, scope }`: add a new MCP server via `claude mcp add-json`. `scope` is
/// `user` (the default), `project` or `local`.
pub(super) async fn add_mcp_server_handler(ctx: Ctx, request: Envelope) -> HandlerResult {
    let name = request
        .payload_str("name")
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let config = request.payload_value("config");
    let scope = request.payload_str("scope").unwrap_or("user").to_owned();
    if name.is_empty() {
        missing_name(&ctx, &request);
        return Ok(());
    }
    // `!config || typeof config !== 'object'`
    let Some(config) = config.filter(|config| config.is_object() || config.is_array()) else {
        ack_error(&ctx, &request, "Missing or invalid config");
        return Ok(());
    };
    let working_dir = string_payload(&request, "workingDir");
    let prepared = Prepared::new(&ctx, working_dir.as_deref()).await;
    // The CLI writes the server into its configuration; held until the CLI has ended.
    let Some(_writing) = begin_config_write(&ctx, &request) else {
        return Ok(());
    };
    match add_mcp_server(
        &prepared.exec,
        &name,
        config,
        &scope,
        working_dir.as_deref(),
    )
    .await
    {
        Ok(()) => ctx.ack(
            &request,
            fields([("status", "ok".into()), ("name", Value::String(name))]),
        ),
        Err(failure) => ack_error(&ctx, &request, failure.message),
    }
    Ok(())
}

// --- SEARCH_MCP_REGISTRY -------------------------------------------------------------------------------------------------

/// `SEARCH_MCP_REGISTRY { query, cursor? }`: search the official MCP registry for installable servers.
///
/// CLI-equivalence note: `claude mcp` has no `search` subcommand, so this is a GUI-only capability
/// backed by the registry's PUBLIC REST API (not the Claude SDK). Installation still goes through
/// `claude mcp add-json` (`ADD_MCP_SERVER`).
pub(super) async fn search_mcp_registry_handler(ctx: Ctx, request: Envelope) -> HandlerResult {
    let query = request.payload_str("query").unwrap_or("");
    let cursor = request.payload_str("cursor");
    let mcp = &ctx.services.mcp;
    match search_mcp_registry(mcp.http.as_ref(), &mcp.registry_base(), query, cursor).await {
        Ok(result) => {
            let mut answer: Map<String, Value> = fields([("status", "ok".into())]);
            answer.extend(result);
            ctx.ack(&request, answer);
        }
        Err(error) => ack_error(&ctx, &request, error),
    }
    Ok(())
}

// --- REMOVE_MCP_SERVER ---------------------------------------------------------------------------------------------------------

/// `REMOVE_MCP_SERVER { name, scope }`: remove a named MCP server via `claude mcp remove`. `scope` is
/// `user` (the default), `project`, `local` or `claudeai`.
pub(super) async fn remove_mcp_server_handler(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(name) = string_payload(&request, "name") else {
        missing_name(&ctx, &request);
        return Ok(());
    };
    let scope = request.payload_str("scope").unwrap_or("user").to_owned();
    let working_dir = string_payload(&request, "workingDir");
    let prepared = Prepared::new(&ctx, working_dir.as_deref()).await;
    // The CLI takes the server out of its configuration; held until the CLI has ended.
    let Some(_writing) = begin_config_write(&ctx, &request) else {
        return Ok(());
    };
    match remove_mcp_server(&prepared.exec, &name, &scope, working_dir.as_deref()).await {
        Ok(()) => ctx.ack(
            &request,
            fields([("status", "ok".into()), ("name", Value::String(name))]),
        ),
        Err(failure) => ack_error(&ctx, &request, failure.message),
    }
    Ok(())
}

// --- GET_MCP_SERVER_TOOLS -------------------------------------------------------------------------------------------------------------

/// `GET_MCP_SERVER_TOOLS { name, config, workingDir }`: the tool list of one MCP server, for the
/// detail view.
///
/// Two sources, in this order:
///
/// 1. A LIVE CLI for the same workspace. Its `mcp_status` reply already carries each server's
///    `tools`, so asking it is both the cheapest answer and the only one that is authenticated: the
///    CLI holds the OAuth token it stored at `claude mcp login` and refreshes it itself. This sits
///    inside the recorded `mcp_status` exception (#363): it asks a CLI that is already running and
///    nothing is spawned on this path.
/// 2. Otherwise, our own MCP connection (`tools/list`), which is the CLI-equivalent for a server
///    nobody has a running CLI for. `config` comes along because the WebView already holds it from
///    the list, so there is no need to re-run `claude mcp get`.
///
/// The second source cannot sign in. It sends only `config.headers`, so an OAuth-protected server
/// answers 401 and the detail view used to report that as the generic "Couldn't load tools", a real
/// failure message for a state that is not a failure. We do not read the CLI's credential store to
/// fix that (that would mean depending on an undocumented format, and reimplementing refresh), so the
/// ACK names the situation instead: `status: 'needs-auth'` tells the WebView to explain that the
/// sign-in belongs to the Claude CLI and the tools appear once a chat is open. Every other error
/// keeps `status: 'error'` and its message.
///
/// `workingDir` decides which project-scope config files define the environment the server is
/// spawned with, which values its `${VAR}` placeholders resolve to, and which running CLI holds the
/// matching session.
pub(super) async fn get_mcp_server_tools(ctx: Ctx, request: Envelope) -> HandlerResult {
    let config = request
        .payload_value("config")
        .filter(|config| !config.is_null());
    let name = request.payload_non_empty_str("name");
    let working_dir = request.payload_non_empty_str("workingDir");
    let prepared = Prepared::new(&ctx, working_dir).await;

    if let Some(name) = name {
        if let Some(tools) = tools_from_live_cli(&prepared, working_dir, name).await {
            ctx.ack(
                &request,
                fields([("status", "ok".into()), ("tools", Value::Array(tools))]),
            );
            return Ok(());
        }
    }

    let result = ctx
        .services
        .mcp
        .fetch_server_tools(
            prepared.files.clone(),
            &prepared.env_source,
            ctx.services.cli.live(),
            config,
            working_dir,
        )
        .await;
    match result {
        Ok(tools) => ctx.ack(
            &request,
            fields([("status", "ok".into()), ("tools", Value::Array(tools))]),
        ),
        Err(error) => {
            // Not an error the user can retry away: the sign-in lives with the CLI.
            let status = if is_mcp_auth_error(error.code, &error.message) {
                "needs-auth"
            } else {
                "error"
            };
            ctx.ack(
                &request,
                fields([
                    ("status", status.into()),
                    ("error", Value::String(error.message)),
                ]),
            );
        }
    }
    Ok(())
}

/// The tools a running CLI already reported for `name`, or `None` when there is no live CLI, it did
/// not answer, or it does not know a tool list for this server.
///
/// An empty list is a real answer ("asked, this server exposes none") and is returned as such; only
/// a missing list means "ask the server yourself". `None` is also what every failure yields, so the
/// direct connection stays the guaranteed route.
async fn tools_from_live_cli(
    prepared: &Prepared,
    working_dir: Option<&str>,
    name: &str,
) -> Option<Vec<Value>> {
    let entries = fetch_mcp_status(&prepared.live, working_dir).await?;
    let entry = entries
        .iter()
        .find(|candidate| candidate.get("name").and_then(Value::as_str) == Some(name))?;
    entry.get("tools").and_then(Value::as_array).cloned()
}
