//! Ask a LIVE Claude CLI what MCP servers it currently has.
//!
//! Ports `backend/src/core/features/mcp-status.ts` and its tests.
//!
//! # Why this exists, next to the `claude mcp list` path in [`super::manager`]
//!
//! 1. It answers the question the panel actually asks. `claude mcp list` spawns a fresh CLI that
//!    probes every server from scratch, so what the panel showed was one process's opinion while
//!    the user's chat was talking to another. A server that died after the chat connected still
//!    read "Connected", and a server the chat holds fine read "Failed" whenever the fresh probe
//!    missed. Asking the running CLI removes that disagreement by construction.
//! 2. It stops spawning. Every `claude mcp list` / `claude mcp get` boots a CLI that starts every
//!    stdio server again, and a server run as `docker run -i --rm ...` leaves its container behind
//!    when that CLI dies (#363). Asking a CLI that is already running starts nothing.
//! 3. One reply carries what three mechanisms used to gather: status (from `mcp list`), scope
//!    (from `mcp get`), and tools (from our own MCP connection).
//!
//! # The recorded principle exception
//!
//! This rides the same stdin control channel the backend already drives for `interrupt`,
//! `set_model` and the whole `can_use_tool` permission flow. The `mcp_status` subtype is not
//! documented, so using it at all is a DELIBERATE EXCEPTION to the "no dependence on unofficial
//! support" principle in CLAUDE.md, which names this very case as forbidden. The principle stands;
//! the exception, why it was granted and the conditions that withdraw it are recorded in
//! `docs/principle-exceptions/363-mcp-status-control-request.md`. Read that before widening what
//! this module relies on.
//!
//! The condition on the exception is the structure of this file: [`fetch_mcp_status`] is strictly
//! the fast path. EVERY failure in it (no workspace, no live CLI, a stdin that could not be
//! written, a timeout, an error reply, a reply of another shape) returns `None`, and `None` always
//! means "use the official `claude mcp list` / `claude mcp get` commands instead", which the
//! manager does and which needs no live CLI at all. Nothing else in the MCP screens depends on
//! this module answering.

use super::types::{object, JsonObject, McpServerScope, McpServerStatus};
use crate::cli::ControlResponseWaiters;
use async_trait::async_trait;
use serde_json::Value;
use std::time::Duration;

/// How long to wait for a running CLI to answer.
///
/// Short on purpose. The process is already up and the reply is local, so a slow answer means the
/// CLI is wedged rather than busy, and waiting longer only delays the fallback that would have
/// worked. Measured round trip on a healthy CLI with nine servers: well under a second.
pub const MCP_STATUS_TIMEOUT: Duration = Duration::from_secs(8);

/// The running CLIs of the app, as far as `mcp_status` needs them.
///
/// A trait because the pieces are the session registry, the CLI runtime's waiters and the chat
/// driver's stdin writer: the tests replace all three with one scripted CLI.
#[async_trait]
pub trait LiveCli: Send + Sync {
    /// The session whose CLI is alive and writable for `working_dir`, if any
    /// (`connections.findLiveSessionForWorkingDir`).
    fn find_live_session(&self, working_dir: &str) -> Option<String>;

    /// Where the backend's own `control_response` replies are collected.
    fn control(&self) -> &ControlResponseWaiters;

    /// Write a `control_request` to the session's CLI (`sendControlRequestToProcess`). Whether it
    /// reached a writable stdin.
    async fn send_control_request(
        &self,
        session_id: &str,
        request_id: &str,
        request: &Value,
    ) -> bool;
}

/// The MCP servers a live CLI for `working_dir` reports (the CLI's own entries, untouched), or
/// `None` when there is no live CLI to ask, or it did not answer, or it answered with something
/// this does not recognise. `None` always means "use the official CLI command instead".
pub async fn fetch_mcp_status(live: &dyn LiveCli, working_dir: Option<&str>) -> Option<Vec<Value>> {
    // No workspace means no way to tell which CLI holds the right project config, so there is
    // nothing safe to reuse.
    let working_dir = working_dir.filter(|dir| !dir.is_empty())?;
    let session_id = live.find_live_session(working_dir)?;

    let control = live.control();
    let request_id = control.next_request_id("mcp_status");
    let waiting = control.wait_for(&request_id, MCP_STATUS_TIMEOUT);
    let written = live
        .send_control_request(
            &session_id,
            &request_id,
            &serde_json::json!({ "subtype": "mcp_status" }),
        )
        .await;
    if !written {
        control.cancel(&request_id);
        // Settle the abandoned waiter here, so it neither lingers nor surfaces as an unhandled
        // result. Nothing was sent, so there is nothing to report.
        let _ = waiting.recv().await;
        return None;
    }

    match waiting.recv().await {
        Ok(response) => match response.get("mcpServers") {
            Some(Value::Array(servers)) => Some(servers.clone()),
            _ => None,
        },
        Err(error) => {
            tracing::warn!(%error, "mcp_status unavailable, falling back to `claude mcp list`");
            None
        }
    }
}

/// Map the CLI's entries onto the list shape the WebView already renders.
///
/// Pure, so the mapping is testable without a CLI. The status and scope words the CLI uses are the
/// same strings our enums are built from, so this validates membership rather than translating: an
/// unknown word is kept as-is for scope (the list still groups by it) and treated as FAILED for
/// status, the same conservative choice the text parser makes: never show a connected badge for a
/// state we did not understand.
pub fn to_mcp_servers(entries: &[Value]) -> Vec<JsonObject> {
    entries.iter().map(to_mcp_server).collect()
}

fn to_mcp_server(entry: &Value) -> JsonObject {
    let mut server = JsonObject::new();
    if let Some(name) = entry.get("name") {
        server.insert("name".into(), name.clone());
    }
    server.insert(
        "status".into(),
        Value::String(to_status(entry.get("status")).as_str().to_owned()),
    );
    server.insert("scope".into(), Value::String(to_scope(entry.get("scope"))));
    // `entry.config ?? null`
    server.insert(
        "config".into(),
        entry
            .get("config")
            .filter(|config| !config.is_null())
            .cloned()
            .unwrap_or(Value::Null),
    );
    // Present, so the detail view knows the tool list is already answered and does not open its
    // own connection to ask again. An empty array here means "asked, none", which is a different
    // fact from "not asked yet" (absent).
    server.insert(
        "tools".into(),
        entry
            .get("tools")
            .filter(|tools| !tools.is_null())
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    // The CLI reports no message alongside a failure here; the status itself is the whole of what
    // it knows. URL-backed servers get a real reason added afterwards by the probe in the manager.
    server.insert("error".into(), Value::Null);
    if let Some(info) = entry.get("serverInfo") {
        server.insert("serverInfo".into(), info.clone());
    }
    server
}

fn to_status(raw: Option<&Value>) -> McpServerStatus {
    raw.and_then(Value::as_str)
        .and_then(McpServerStatus::from_word)
        .unwrap_or(McpServerStatus::Failed)
}

fn to_scope(raw: Option<&Value>) -> String {
    match raw.and_then(Value::as_str) {
        None | Some("") => String::new(),
        Some(word) => McpServerScope::from_word(word)
            .map(|scope| scope.as_str().to_owned())
            .unwrap_or_else(|| word.to_owned()),
    }
}

/// The shape of a server entry as the manager makes one when the CLI knows nothing of it.
pub fn bare_server(name: &str, scope: McpServerScope) -> JsonObject {
    object([
        ("name", Value::String(name.to_owned())),
        ("scope", Value::String(scope.as_str().to_owned())),
        ("config", Value::Null),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    // --- to_mcp_servers ---------------------------------------------------------------------------
    //
    // Fixtures trimmed from a real `control_request{subtype:"mcp_status"}` reply (CLI 2.1.x), so
    // the field names and the exact status/scope words are the CLI's own.

    #[test]
    fn maps_a_connected_stdio_server_keeping_the_words_the_cli_used() {
        let entry = json!({
            "name": "playwright",
            "status": "connected",
            "scope": "user",
            "config": { "type": "stdio", "command": "npx", "args": ["playwright-mcp-server"] },
            "serverInfo": { "name": "playwright-mcp", "version": "1.0.11" },
            "tools": [{ "name": "start_codegen_session", "annotations": {} }]
        });
        let servers = to_mcp_servers(&[entry]);
        assert_eq!(
            Value::Object(servers[0].clone()),
            json!({
                "name": "playwright",
                "status": "connected",
                "scope": "user",
                "config": { "type": "stdio", "command": "npx", "args": ["playwright-mcp-server"] },
                "tools": [{ "name": "start_codegen_session", "annotations": {} }],
                "error": null,
                "serverInfo": { "name": "playwright-mcp", "version": "1.0.11" }
            })
        );
        // The key order is the Node object literal's.
        let keys: Vec<&str> = servers[0].keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "status",
                "scope",
                "config",
                "tools",
                "error",
                "serverInfo"
            ]
        );
    }

    #[test]
    fn carries_claudeai_scope_and_the_needs_auth_status_through_unchanged() {
        let servers = to_mcp_servers(&[json!({
            "name": "claude.ai Google Drive",
            "status": "needs-auth",
            "scope": "claudeai",
            "config": { "type": "claudeai-proxy", "url": "https://example", "id": "drive" }
        })]);
        assert_eq!(servers[0]["status"], "needs-auth");
        assert_eq!(servers[0]["scope"], "claudeai");
    }

    #[test]
    fn keeps_the_disabled_status_the_cli_reports_rather_than_recomputing_it() {
        let servers = to_mcp_servers(&[
            json!({ "name": "vibe_kanban", "status": "disabled", "scope": "user" }),
        ]);
        assert_eq!(servers[0]["status"], "disabled");
    }

    #[test]
    fn preserves_annotations_the_ui_does_not_render_yet_open_world_included() {
        let servers = to_mcp_servers(&[json!({
            "name": "notion",
            "status": "connected",
            "scope": "claudeai",
            "tools": [{ "name": "notion-search", "annotations": { "readOnly": true, "openWorld": true } }]
        })]);
        assert_eq!(
            servers[0]["tools"],
            json!([{ "name": "notion-search", "annotations": { "readOnly": true, "openWorld": true } }])
        );
    }

    #[test]
    fn reports_an_unrecognised_status_as_failed_rather_than_as_connected() {
        // Never show a connected badge for a state we did not understand.
        let servers =
            to_mcp_servers(&[json!({ "name": "x", "status": "something-new", "scope": "user" })]);
        assert_eq!(servers[0]["status"], "failed");
    }

    #[test]
    fn keeps_an_unrecognised_scope_verbatim_so_the_list_can_still_group_by_it() {
        // "dynamic" is not invented: the CLI reports it for servers supplied via `--mcp-config`,
        // observed on Windows CLI 2.1.239.
        let servers =
            to_mcp_servers(&[json!({ "name": "x", "status": "connected", "scope": "dynamic" })]);
        assert_eq!(servers[0]["scope"], "dynamic");
    }

    #[test]
    fn gives_an_entry_with_no_tool_list_an_empty_one_meaning_asked_and_none() {
        // The reply always speaks for the running CLI, so "no tools" here is an answer. That is
        // what stops the detail view from opening its own connection.
        let servers =
            to_mcp_servers(&[json!({ "name": "x", "status": "connected", "scope": "user" })]);
        assert_eq!(servers[0]["tools"], json!([]));
    }

    #[test]
    fn reports_a_missing_config_as_null_which_is_what_the_list_shape_expects() {
        let servers =
            to_mcp_servers(&[json!({ "name": "x", "status": "connected", "scope": "user" })]);
        assert_eq!(servers[0]["config"], Value::Null);
        assert!(!servers[0].contains_key("serverInfo"));
    }

    // --- fetch_mcp_status -------------------------------------------------------------------------

    /// One scripted live CLI: it knows one working directory, records what is written to it, and
    /// answers (or does not) through the waiters, like the stream handler does.
    struct ScriptedCli {
        waiters: ControlResponseWaiters,
        live_dir: Option<String>,
        writable: bool,
        /// The `control_response` payload to settle, or `None` for a CLI that never answers.
        answer: Mutex<Option<Value>>,
        error_text: Option<String>,
        written: Mutex<Vec<(String, String, Value)>>,
    }

    impl ScriptedCli {
        fn new(live_dir: Option<&str>) -> Self {
            Self {
                waiters: ControlResponseWaiters::new(),
                live_dir: live_dir.map(str::to_owned),
                writable: true,
                answer: Mutex::new(None),
                error_text: None,
                written: Mutex::default(),
            }
        }

        fn answering(self, payload: Value) -> Self {
            *self.answer.lock().unwrap() = Some(payload);
            self
        }
    }

    #[async_trait]
    impl LiveCli for ScriptedCli {
        fn find_live_session(&self, working_dir: &str) -> Option<String> {
            (self.live_dir.as_deref() == Some(working_dir)).then(|| "sess-1".to_owned())
        }

        fn control(&self) -> &ControlResponseWaiters {
            &self.waiters
        }

        async fn send_control_request(
            &self,
            session_id: &str,
            request_id: &str,
            request: &Value,
        ) -> bool {
            self.written.lock().unwrap().push((
                session_id.to_owned(),
                request_id.to_owned(),
                request.clone(),
            ));
            if !self.writable {
                return false;
            }
            if let Some(error) = &self.error_text {
                self.waiters.settle(&json!({
                    "type": "control_response",
                    "response": { "subtype": "error", "request_id": request_id, "error": error }
                }));
            } else if let Some(payload) = self.answer.lock().unwrap().clone() {
                self.waiters.settle(&json!({
                    "type": "control_response",
                    "response": { "subtype": "success", "request_id": request_id, "response": payload }
                }));
            }
            true
        }
    }

    #[tokio::test]
    async fn asks_the_live_cli_for_its_servers_and_returns_them_untouched() {
        let servers = json!([{ "name": "a", "status": "connected", "scope": "user", "extra": 1 }]);
        let cli = ScriptedCli::new(Some("/work")).answering(json!({ "mcpServers": servers }));
        let got = fetch_mcp_status(&cli, Some("/work")).await.unwrap();
        assert_eq!(Value::Array(got), servers);
        let written = cli.written.lock().unwrap();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].0, "sess-1");
        assert_eq!(written[0].2, json!({ "subtype": "mcp_status" }));
        assert!(written[0].1.starts_with("backend_mcp_status_"));
    }

    #[tokio::test]
    async fn no_workspace_means_nothing_safe_to_reuse() {
        let cli = ScriptedCli::new(Some("/work"));
        assert!(fetch_mcp_status(&cli, None).await.is_none());
        assert!(fetch_mcp_status(&cli, Some("")).await.is_none());
        assert!(cli.written.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn no_live_cli_for_the_workspace_means_none_and_writes_nothing() {
        let cli = ScriptedCli::new(Some("/elsewhere"));
        assert!(fetch_mcp_status(&cli, Some("/work")).await.is_none());
        assert!(cli.written.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_request_that_could_not_be_written_is_abandoned_without_waiting() {
        let mut cli = ScriptedCli::new(Some("/work"));
        cli.writable = false;
        // No paused clock: the abandoned wait must end at once, not after the eight seconds.
        let started = std::time::Instant::now();
        assert!(fetch_mcp_status(&cli, Some("/work")).await.is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_cli_that_never_answers_ends_in_none_after_the_timeout() {
        let cli = ScriptedCli::new(Some("/work"));
        assert!(fetch_mcp_status(&cli, Some("/work")).await.is_none());
    }

    #[tokio::test]
    async fn an_error_reply_is_none() {
        let mut cli = ScriptedCli::new(Some("/work"));
        cli.error_text = Some("Unsupported control request subtype: mcp_status".into());
        assert!(fetch_mcp_status(&cli, Some("/work")).await.is_none());
    }

    #[tokio::test]
    async fn a_reply_of_another_shape_is_none() {
        for payload in [
            json!({}),
            json!({ "mcpServers": "nope" }),
            json!({ "mcpServers": null }),
            Value::Null,
        ] {
            let cli = ScriptedCli::new(Some("/work")).answering(payload.clone());
            assert!(
                fetch_mcp_status(&cli, Some("/work")).await.is_none(),
                "{payload}"
            );
        }
    }

    #[tokio::test]
    async fn an_empty_server_list_is_an_answer() {
        let cli = ScriptedCli::new(Some("/work")).answering(json!({ "mcpServers": [] }));
        assert_eq!(fetch_mcp_status(&cli, Some("/work")).await, Some(vec![]));
    }

    #[tokio::test]
    async fn concurrent_asks_get_their_own_replies() {
        let cli = Arc::new(
            ScriptedCli::new(Some("/work")).answering(json!({ "mcpServers": [{ "name": "a" }] })),
        );
        let (first, second) = tokio::join!(
            fetch_mcp_status(cli.as_ref(), Some("/work")),
            fetch_mcp_status(cli.as_ref(), Some("/work"))
        );
        assert!(first.is_some() && second.is_some());
        let written = cli.written.lock().unwrap();
        assert_ne!(written[0].1, written[1].1, "request ids are distinct");
    }

    #[test]
    fn a_bare_server_has_the_node_fallback_shape() {
        let bare = bare_server("ghost", McpServerScope::User);
        assert_eq!(
            Value::Object(bare),
            json!({ "name": "ghost", "scope": "user", "config": null })
        );
    }
}
