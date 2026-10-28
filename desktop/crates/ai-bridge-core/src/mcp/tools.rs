//! Fetch the tool list of a single MCP server by connecting to it directly and calling the
//! standard `tools/list` request.
//!
//! Ports `backend/src/core/features/mcp-tools.ts` and its tests. Why not the CLI? `claude mcp
//! get/list` report status and transport only: they never expose a server's tools, and there is no
//! official `claude` command for it (verified against CLI 2.1.x). So the CLI-equivalent of "what
//! tools does this server expose?" is to speak the open MCP protocol ourselves ([`super::client`]),
//! which stays within the "no Claude SDK / no undocumented protocol" rule of CLAUDE.md.

use super::client::{
    McpClient, McpError, McpTransport, SseTransport, StdioTransport, StreamableHttpTransport,
};
use super::env_expansion::expand_mcp_server_config;
use super::types::{object, transport, JsonObject};
use crate::cli::locator::resolve_launcher;
use crate::cli::{Env, LiveChildren, Platform};
use regex::Regex;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

/// Hard ceiling for a connect, and again for the list round-trip, so a hung server cannot wedge the
/// UI.
pub const TOOLS_TIMEOUT: Duration = Duration::from_secs(15);

/// Map a raw tool of the protocol to our wire shape. Only carries the annotation flags the UI
/// renders; omits the `annotations` object entirely when neither hint is present so the WebView's
/// `tool.annotations?.readOnly` checks stay falsy. Pure.
pub fn map_mcp_tool(tool: &Value) -> Value {
    let name = tool.get("name").cloned().unwrap_or(Value::Null);
    let hints = tool.get("annotations");
    let read_only = hints.and_then(|h| h.get("readOnlyHint"));
    let destructive = hints.and_then(|h| h.get("destructiveHint"));
    if read_only.is_none() && destructive.is_none() {
        return Value::Object(object([("name", name)]));
    }
    let mut annotations = JsonObject::new();
    if let Some(read_only) = read_only {
        annotations.insert("readOnly".into(), read_only.clone());
    }
    if let Some(destructive) = destructive {
        annotations.insert("destructive".into(), destructive.clone());
    }
    Value::Object(object([
        ("name", name),
        ("annotations", Value::Object(annotations)),
    ]))
}

fn auth_vocabulary() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(
            r"(?i)\b401\b|unauthoriz|unauthenticated|invalid_token|invalid_grant|needs-auth|authentication required|www-authenticate",
        )
        .expect("a valid pattern")
    })
}

/// Does this failure mean "the server wants a bearer token we do not have"?
///
/// An OAuth-protected HTTP/SSE server answers 401 to a `tools/list` sent without the token the
/// Claude CLI stored at `claude mcp login`. Nothing here reads or forwards a credential; the caller
/// only uses this to tell "we are not signed in on this path" apart from a genuine connection
/// failure, so it can explain the first instead of claiming the second.
///
/// Deliberately narrow: 401 and the vocabulary of an auth challenge, not 403. A 403 is routinely a
/// permission or policy answer that signing in again would not fix, and calling it "sign-in is
/// managed by the CLI" would be a new wrong explanation in place of the old one.
pub fn is_mcp_auth_error(code: Option<i64>, message: &str) -> bool {
    code == Some(401) || auth_vocabulary().is_match(message)
}

/// A server reached through one of the three transports, with everything `${VAR}` resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerTransport {
    Stdio {
        command: String,
        args: Vec<String>,
        /// The complete environment of the server.
        env: Env,
    },
    Http {
        url: url::Url,
        headers: Vec<(String, String)>,
    },
    Sse {
        url: url::Url,
        headers: Vec<(String, String)>,
    },
}

/// The transport for a server config, or `None` when it cannot be probed directly (claudeai-proxy
/// needs OAuth; ws is rare; a missing url or command). `Err` for a URL that does not parse.
///
/// `env_source` is both what `${VAR}` resolves against and what a stdio server is spawned with, so
/// the value a placeholder expands to is the same value the server sees under that name. It is
/// passed in rather than read here so the resolution order stays one decision, made in one place.
pub fn build_transport(
    raw_config: &JsonObject,
    env_source: &Env,
) -> Result<Option<ServerTransport>, McpError> {
    // Resolve ${VAR} placeholders first, exactly as the CLI does before it spawns a server.
    // Without this the server is handed the literal "${VAR}" text and, for servers that tolerate
    // a malformed value, starts up unusable with nothing on screen pointing at the cause (#364).
    let config = expand_mcp_server_config(raw_config, env_source).config;
    let text = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    };
    let kind = match config.get("type") {
        // `type` is optional for a stdio server and routinely omitted: the docs' own .mcp.json
        // examples list only command/args/env, and so does the report in #364. The CLI treats the
        // missing case as stdio; falling through to `default` here would return no transport at
        // all, and the panel would show a connected server with no tools and no error.
        None => transport::STDIO,
        Some(Value::String(kind)) => kind.as_str(),
        Some(_) => return Ok(None),
    };
    match kind {
        transport::STDIO => {
            let Some(command) = text("command") else {
                return Ok(None);
            };
            let args = config
                .get("args")
                .and_then(Value::as_array)
                .map(|args| {
                    args.iter()
                        .map(|arg| arg.as_str().map_or_else(|| arg.to_string(), str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            // stdio transports do NOT inherit env (the SDK's security choice); the merged env
            // is passed so `npx`/`node` resolve via PATH, and the server's own env overrides go on
            // top. The overrides arrive already expanded, so what lands here is the resolved
            // value and not the `${VAR}` text the user wrote.
            let mut env = env_source.clone();
            if let Some(Value::Object(overrides)) = config.get("env") {
                for (key, value) in overrides {
                    env.set(
                        key,
                        value
                            .as_str()
                            .map_or_else(|| value.to_string(), str::to_owned),
                    );
                }
            }
            Ok(Some(ServerTransport::Stdio {
                command: command.to_owned(),
                args,
                env,
            }))
        }
        transport::HTTP | transport::SSE => {
            let Some(url) = text("url") else {
                return Ok(None);
            };
            let url = url::Url::parse(url).map_err(|_| McpError::new("Invalid URL"))?;
            let headers = config
                .get("headers")
                .and_then(Value::as_object)
                .map(|headers| {
                    headers
                        .iter()
                        .map(|(k, v)| {
                            (
                                k.clone(),
                                v.as_str().map_or_else(|| v.to_string(), str::to_owned),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(Some(if kind == transport::HTTP {
                ServerTransport::Http { url, headers }
            } else {
                ServerTransport::Sse { url, headers }
            }))
        }
        _ => Ok(None),
    }
}

/// What `connectAndListTools` needs from its surroundings.
pub struct ToolsOptions<'a> {
    /// The map `${VAR}` resolves against and a stdio server is spawned with
    /// (`buildMcpEnvSource(workingDir)`).
    pub env_source: &'a Env,
    /// The working directory of the workspace the server belongs to. A stdio server starts there,
    /// as it does under the CLI (the Node code left it in the backend's own directory).
    pub working_dir: Option<&'a str>,
    /// Where a spawned server is tracked, so exiting the app ends it.
    pub live: &'a LiveChildren,
    pub timeout: Duration,
}

/// Connect to a single MCP server (by its config) and return its tools, mapped to the wire shape.
/// An empty list for a config that cannot be probed directly (claude.ai connectors, a stdio config
/// without a command). Fails on a connection or protocol failure, so the caller can surface the
/// reason.
pub async fn connect_and_list_tools(
    config: &JsonObject,
    options: ToolsOptions<'_>,
) -> Result<Vec<Value>, McpError> {
    let Some(server) = build_transport(config, options.env_source)? else {
        return Ok(Vec::new());
    };
    let transport: Box<dyn McpTransport> = match server {
        ServerTransport::Stdio { command, args, env } => {
            let launcher = resolve_launcher(&command, &env, Platform::current());
            let cwd = options
                .working_dir
                .map(PathBuf::from)
                .filter(|dir| dir.is_dir());
            Box::new(StdioTransport::new(launcher, args, env, cwd, options.live))
        }
        ServerTransport::Http { url, headers } => {
            Box::new(StreamableHttpTransport::new(url, headers))
        }
        ServerTransport::Sse { url, headers } => Box::new(SseTransport::new(url, headers)),
    };
    let mut client = McpClient::new(transport);
    let outcome = async {
        within(options.timeout, "MCP connect", client.connect()).await?;
        let tools = within(options.timeout, "MCP tools/list", client.list_tools()).await?;
        Ok(tools.iter().map(map_mcp_tool).collect())
    }
    .await;
    client.close().await;
    outcome
}

async fn within<T>(
    limit: Duration,
    label: &str,
    work: impl std::future::Future<Output = Result<T, McpError>>,
) -> Result<T, McpError> {
    match tokio::time::timeout(limit, work).await {
        Ok(result) => result,
        Err(_) => Err(McpError::new(format!(
            "{label} timed out after {}ms",
            limit.as_millis()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // --- map_mcp_tool -----------------------------------------------------------------------------

    #[test]
    fn keeps_only_the_name_when_no_annotations_are_present() {
        assert_eq!(
            map_mcp_tool(&json!({ "name": "playwright_navigate" })),
            json!({ "name": "playwright_navigate" })
        );
    }

    #[test]
    fn omits_the_annotations_object_when_annotations_is_empty() {
        assert_eq!(
            map_mcp_tool(&json!({ "name": "t", "annotations": {} })),
            json!({ "name": "t" })
        );
    }

    #[test]
    fn maps_read_only_hint_to_read_only() {
        assert_eq!(
            map_mcp_tool(&json!({ "name": "t", "annotations": { "readOnlyHint": true } })),
            json!({ "name": "t", "annotations": { "readOnly": true } })
        );
    }

    #[test]
    fn maps_destructive_hint_to_destructive() {
        assert_eq!(
            map_mcp_tool(&json!({ "name": "t", "annotations": { "destructiveHint": true } })),
            json!({ "name": "t", "annotations": { "destructive": true } })
        );
    }

    #[test]
    fn maps_both_hints_together() {
        assert_eq!(
            map_mcp_tool(
                &json!({ "name": "t", "annotations": { "readOnlyHint": false, "destructiveHint": true } })
            ),
            json!({ "name": "t", "annotations": { "readOnly": false, "destructive": true } })
        );
    }

    #[test]
    fn drops_the_fields_the_ui_does_not_render() {
        assert_eq!(
            map_mcp_tool(
                &json!({ "name": "t", "description": "d", "inputSchema": {}, "annotations": { "title": "T", "openWorldHint": true } })
            ),
            json!({ "name": "t" })
        );
    }

    // --- build_transport --------------------------------------------------------------------------

    fn config(value: Value) -> JsonObject {
        value.as_object().cloned().expect("an object")
    }

    fn built(value: Value) -> Option<ServerTransport> {
        build_transport(&config(value), &Env::new()).expect("a transport decision")
    }

    #[test]
    fn returns_a_transport_for_a_stdio_server_with_a_command() {
        let transport = built(
            json!({ "type": "stdio", "command": "npx", "args": ["@executeautomation/playwright-mcp-server"] }),
        );
        assert!(
            matches!(transport, Some(ServerTransport::Stdio { ref command, .. }) if command == "npx")
        );
    }

    #[test]
    fn returns_none_for_a_stdio_server_without_a_command() {
        assert_eq!(built(json!({ "type": "stdio" })), None);
    }

    // `type` is optional for a stdio server in .mcp.json and routinely omitted: the docs' examples
    // and the report in #364 both list only command/args/env. Falling through to `default`
    // returned no transport, so the panel showed a connected server with an empty tool list and
    // no error to explain why.
    #[test]
    fn treats_a_server_with_no_explicit_type_as_stdio_when_it_has_a_command() {
        assert!(matches!(
            built(json!({ "command": "npx", "args": ["some-mcp-server"] })),
            Some(ServerTransport::Stdio { .. })
        ));
    }

    #[test]
    fn still_returns_none_when_there_is_neither_a_type_nor_a_command() {
        assert_eq!(built(json!({})), None);
    }

    #[test]
    fn returns_a_transport_for_an_http_server_with_a_url() {
        assert!(matches!(
            built(json!({ "type": "http", "url": "http://localhost:8000/mcp" })),
            Some(ServerTransport::Http { .. })
        ));
    }

    #[test]
    fn returns_a_transport_for_an_sse_server_with_a_url() {
        assert!(matches!(
            built(json!({ "type": "sse", "url": "http://localhost:64342/sse" })),
            Some(ServerTransport::Sse { .. })
        ));
    }

    #[test]
    fn returns_none_for_http_and_sse_without_a_url() {
        assert_eq!(built(json!({ "type": "http" })), None);
        assert_eq!(built(json!({ "type": "sse" })), None);
    }

    #[test]
    fn returns_none_for_claudeai_proxy_ws_and_a_type_that_is_not_text() {
        assert_eq!(
            built(json!({ "type": "claudeai-proxy", "url": "https://example" })),
            None
        );
        assert_eq!(built(json!({ "type": "ws", "url": "ws://example" })), None);
        assert_eq!(built(json!({ "type": null, "command": "npx" })), None);
    }

    #[test]
    fn a_url_that_does_not_parse_is_an_error_not_a_silent_empty_list() {
        let error = build_transport(
            &config(json!({ "type": "http", "url": "not a url" })),
            &Env::new(),
        )
        .unwrap_err();
        assert_eq!(error.message, "Invalid URL");
    }

    #[test]
    fn placeholders_resolve_before_the_transport_is_built_and_the_env_layers_over_the_source() {
        // #364: a docker-run server whose secret lives in a placeholder.
        let source = Env::new()
            .with("PATH", "/bin")
            .with("URI", "postgresql://u:p@h/db")
            .with("KEEP", "kept");
        let transport = build_transport(
            &config(json!({
                "command": "docker",
                "args": ["run", "--uri=${URI}"],
                "env": { "DATABASE_URI": "${URI}", "KEEP": "overridden" }
            })),
            &source,
        )
        .unwrap();
        let Some(ServerTransport::Stdio { args, env, .. }) = transport else {
            panic!("a stdio transport");
        };
        assert_eq!(args, ["run", "--uri=postgresql://u:p@h/db"]);
        // The server sees the source (so `npx` resolves through PATH) and its own overrides.
        assert_eq!(env.get("PATH"), Some("/bin"));
        assert_eq!(env.get("DATABASE_URI"), Some("postgresql://u:p@h/db"));
        assert_eq!(env.get("KEEP"), Some("overridden"));
    }

    #[test]
    fn remote_headers_and_url_resolve_placeholders_too() {
        let source = Env::new().with("TOKEN", "t0ken");
        let transport = build_transport(
            &config(json!({ "type": "http", "url": "https://api.example.com/${TOKEN}/mcp", "headers": { "Authorization": "Bearer ${TOKEN}" } })),
            &source,
        )
        .unwrap();
        let Some(ServerTransport::Http { url, headers }) = transport else {
            panic!("an http transport");
        };
        assert_eq!(url.as_str(), "https://api.example.com/t0ken/mcp");
        assert_eq!(
            headers,
            [("Authorization".to_owned(), "Bearer t0ken".to_owned())]
        );
    }

    // --- is_mcp_auth_error ------------------------------------------------------------------------
    //
    // The distinction the detail view needs: an OAuth server answering 401 must not be reported as
    // a plain connection failure, because the user cannot retry it away at this layer. Sign-in
    // belongs to the CLI.

    #[test]
    fn recognises_the_401_the_http_transport_reports() {
        assert!(is_mcp_auth_error(
            None,
            "Error POSTing to endpoint (HTTP 401): Unauthorized"
        ));
        assert!(is_mcp_auth_error(
            None,
            "Streamable HTTP error: Error POSTing to endpoint: Unauthorized"
        ));
    }

    #[test]
    fn recognises_a_bare_401_on_an_error_code() {
        assert!(is_mcp_auth_error(Some(401), "bad status"));
    }

    #[test]
    fn recognises_the_oauth_vocabulary_without_a_status_code() {
        for message in [
            "Unauthorized",
            "unauthenticated: token expired",
            "invalid_token",
            "invalid_grant",
            "server needs-auth",
            "authentication required",
            "401",
        ] {
            assert!(is_mcp_auth_error(None, message), "{message}");
        }
    }

    #[test]
    fn does_not_treat_a_403_as_a_sign_in_problem() {
        // A 403 is a permission/policy answer; telling the user to sign in again would be a fresh
        // wrong explanation in place of the old generic one.
        assert!(!is_mcp_auth_error(
            Some(403),
            "Error POSTing to endpoint (HTTP 403): Forbidden"
        ));
    }

    #[test]
    fn leaves_ordinary_failures_alone() {
        for message in [
            "MCP connect timed out after 15000ms",
            "connect ECONNREFUSED 127.0.0.1:8080",
            "ENOENT",
            "",
        ] {
            assert!(!is_mcp_auth_error(None, message), "{message}");
        }
    }

    // --- connect_and_list_tools -------------------------------------------------------------------

    #[tokio::test]
    async fn a_config_that_cannot_be_probed_lists_no_tools() {
        let live = LiveChildren::new();
        let env = Env::new();
        let tools = connect_and_list_tools(
            &config(json!({ "type": "claudeai-proxy", "url": "https://example" })),
            ToolsOptions {
                env_source: &env,
                working_dir: None,
                live: &live,
                timeout: TOOLS_TIMEOUT,
            },
        )
        .await
        .unwrap();
        assert!(tools.is_empty());
    }

    #[tokio::test]
    async fn the_tools_come_back_mapped_to_the_wire_shape() {
        use crate::mcp::http::testing::{serve, Answer};
        use std::sync::Arc;
        let server = serve(Arc::new(|request| {
            let message: Value = serde_json::from_str(&request.body).unwrap_or(Value::Null);
            let id = message.get("id").cloned();
            match message.get("method").and_then(Value::as_str) {
                Some("initialize") => Answer::json(200, "OK", &json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": "2025-06-18" } }).to_string()),
                Some("tools/list") => Answer::json(200, "OK", &json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": [
                    { "name": "search", "description": "x", "annotations": { "readOnlyHint": true } },
                    { "name": "drop", "annotations": { "destructiveHint": true, "readOnlyHint": false } },
                    { "name": "plain" }
                ] } }).to_string()),
                _ => Answer { status: 202, reason: "Accepted", headers: vec![], body: String::new(), delay_ms: 0 },
            }
        }));
        let live = LiveChildren::new();
        let env = Env::new();
        let tools = connect_and_list_tools(
            &config(json!({ "type": "http", "url": format!("{}/mcp", server.base) })),
            ToolsOptions {
                env_source: &env,
                working_dir: None,
                live: &live,
                timeout: TOOLS_TIMEOUT,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            tools,
            vec![
                json!({ "name": "search", "annotations": { "readOnly": true } }),
                json!({ "name": "drop", "annotations": { "readOnly": false, "destructive": true } }),
                json!({ "name": "plain" }),
            ]
        );
    }

    #[tokio::test]
    async fn a_server_that_never_answers_ends_with_the_timeout_message() {
        use crate::mcp::http::testing::{serve, Answer};
        use std::sync::Arc;
        let server = serve(Arc::new(|_| Answer {
            delay_ms: 3_000,
            ..Answer::text(200, "OK", "late")
        }));
        let live = LiveChildren::new();
        let env = Env::new();
        let error = connect_and_list_tools(
            &config(json!({ "type": "http", "url": server.base })),
            ToolsOptions {
                env_source: &env,
                working_dir: None,
                live: &live,
                timeout: Duration::from_millis(300),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.message, "MCP connect timed out after 300ms");
    }

    #[tokio::test]
    async fn a_refused_connection_names_the_cause() {
        let port = crate::mcp::http::testing::closed_port();
        let live = LiveChildren::new();
        let env = Env::new();
        let error = connect_and_list_tools(
            &config(json!({ "type": "http", "url": format!("http://127.0.0.1:{port}/mcp") })),
            ToolsOptions {
                env_source: &env,
                working_dir: None,
                live: &live,
                timeout: TOOLS_TIMEOUT,
            },
        )
        .await
        .unwrap_err();
        assert!(!error.message.is_empty());
        assert!(!is_mcp_auth_error(error.code, &error.message), "{error}");
    }
}
