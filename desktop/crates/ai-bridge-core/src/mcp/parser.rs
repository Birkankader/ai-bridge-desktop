//! The text the official `claude mcp list` and `claude mcp get` commands print.
//!
//! Ports `backend/src/core/features/mcp-parser.ts` and its tests (every fixture). This is the
//! guaranteed route of the MCP screens (CLAUDE.md "CLI Equivalence"): it works with nothing but
//! the official commands, whatever the control protocol does.

use super::types::{object, JsonObject, McpServerScope, McpServerStatus};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

/// One line of `claude mcp list`: the server's name and the status the CLI printed for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedServer {
    pub name: String,
    pub status: McpServerStatus,
}

/// Parse the stdout of `claude mcp list` into a lightweight list of names and statuses.
///
/// Each line the command prints is
///
/// ```text
/// <name>: <command> <args...> - <status>
/// <name>: <url> (<transport>) - <status>
/// ```
///
/// (the transport tag is ` (SSE)` / ` (HTTP)` / ` (WS)`, and only remote targets have one).
///
/// The split between the name and the target cannot be taken from the first `: `: nothing in the
/// config format stops a name from holding one, and `plugin: toolsmith: npx ...` would then be
/// read as a server called `plugin`. The line is therefore anchored on its END, which does have a
/// known structure: the status follows the last ` - `, and a remote target is the whole
/// `<url> (<transport>)` after the `: ` that introduces it. A stdio target has no marker of its
/// own, so the last `: ` is taken there, which is the one that starts `<command> <args...>` when
/// the name itself holds `: `. (The cost is a stdio argument that literally contains `: `; config
/// args are paths, flags and package names, and a wrong name breaks the server for every request,
/// so this side of the trade is the safer one.)
pub fn parse_mcp_list(output: &str) -> Vec<ListedServer> {
    output
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Checking MCP"))
        .filter_map(|line| {
            let status_at = line.rfind(" - ")?;
            let status_part = line[status_at + 3..].trim();
            let name = split_list_name(&line[..status_at])?;
            Some(ListedServer {
                name,
                status: parse_status_text(status_part),
            })
        })
        .collect()
}

/// `<name>: <url> (<transport>)`: a remote target is the whole URL plus its tag.
fn remote_list_target() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^(.+): (\S+:\/\/\S+(?: \([A-Za-z][A-Za-z0-9-]*\))?)$")
            .expect("a valid pattern")
    })
}

/// The server name of one `<name>: <target>` part of a `claude mcp list` line. Greedy on the name,
/// so the LAST `: ` wins: the separator that introduces the target when the name itself holds
/// `: `.
fn split_list_name(line: &str) -> Option<String> {
    if let Some(remote) = remote_list_target().captures(line) {
        return Some(remote[1].trim().to_owned());
    }
    let colon_at = line.rfind(": ")?;
    Some(line[..colon_at].trim().to_owned())
}

/// Parse the stdout of `claude mcp get <name>` into a server object.
///
/// ```text
/// playwright:
///   Scope: User config (available in all your projects)
///   Status: ✔ Connected
///   Type: stdio
///   Command: npx
///   Args: @executeautomation/playwright-mcp-server
///   Environment:
///
/// To remove this server, run: claude mcp remove "playwright" -s user
/// ```
///
/// Returns `None` when the output cannot be parsed (empty, malformed, an error message). The
/// object has no `tools` key: `claude mcp get` reports no tool list at all, and an empty array
/// would claim the server was asked and answered none.
pub fn parse_mcp_get(output: &str) -> Option<JsonObject> {
    let lines: Vec<&str> = output.split('\n').map(str::trim_end).collect();
    let name_line = lines.first()?.trim();
    let name = name_line.strip_suffix(':')?.trim();

    // Key: value pairs from the indented lines. Handles both "Key: Value" and "Key:" (empty value).
    let mut fields: HashMap<String, String> = HashMap::new();
    for line in &lines[1..] {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with("To remove") {
            break;
        }
        let Some(colon_at) = trimmed.find(':') else {
            continue;
        };
        fields.insert(
            trimmed[..colon_at].trim().to_lowercase(),
            trimmed[colon_at + 1..].trim().to_owned(),
        );
    }

    let status_raw = fields.get("status").map(String::as_str).unwrap_or("");
    let status = parse_status_text(status_raw);
    let scope = parse_scope_text(fields.get("scope").map(String::as_str).unwrap_or(""));
    let config = build_config(&fields);

    // The CLI does not provide a separate error field: the status text is the error message when
    // the server is in a failed or auth-required state.
    let status_text = strip_status_icon(status_raw);
    let error = if matches!(status, McpServerStatus::Failed | McpServerStatus::NeedsAuth)
        && !status_text.is_empty()
    {
        Value::String(status_text.to_owned())
    } else {
        Value::Null
    };

    Some(object([
        ("name", Value::String(name.to_owned())),
        ("status", Value::String(status.as_str().to_owned())),
        ("scope", Value::String(scope)),
        ("config", config.map_or(Value::Null, Value::Object)),
        // No `tools` key: see above.
        ("error", error),
    ]))
}

// --- internals ----------------------------------------------------------------------------------

/// Drop the decorative icon the CLI prints in front of a status word.
///
/// The icon is not a fixed character. `claude mcp list` prints U+2714 and U+2718 on a UTF-8
/// terminal, but a Windows console running a legacy code page substitutes them with whatever its
/// own character set offers: U+221A and U+00D7 have both been observed (issue #319). Matching
/// against a list of known icons therefore breaks again on every new substitution, so this does
/// the opposite: it keeps nothing but the status wording itself.
///
/// Every status the CLI reports is ASCII wording ("Connected", "Failed to connect", "needs-auth",
/// ...), so everything before the first ASCII letter is decoration and is dropped. When the text
/// carries no ASCII letter at all it is returned trimmed but otherwise intact, leaving the caller
/// to treat it as an unknown status rather than silently emptying it.
fn strip_status_icon(text: &str) -> &str {
    match text.find(|c: char| c.is_ascii_alphabetic()) {
        Some(at) => text[at..].trim(),
        None => text.trim(),
    }
}

fn parse_status_text(text: &str) -> McpServerStatus {
    let lower = strip_status_icon(text).to_lowercase();
    if lower.starts_with("connected") {
        McpServerStatus::Connected
    } else if lower.starts_with("failed") {
        McpServerStatus::Failed
    } else if lower.starts_with("needs-auth") || lower.starts_with("needs auth") {
        McpServerStatus::NeedsAuth
    } else if lower.starts_with("pending") || lower.starts_with("connecting") {
        McpServerStatus::Pending
    } else if lower.starts_with("disabled") {
        McpServerStatus::Disabled
    } else {
        // Unknown status text: treat it as failed so the UI does not silently show a connected
        // badge.
        McpServerStatus::Failed
    }
}

/// The scope word, or the raw text when it is not one of ours, so the caller can still group by it.
fn parse_scope_text(text: &str) -> String {
    let lower = text.to_lowercase();
    let scope = if lower.starts_with("user") {
        Some(McpServerScope::User)
    } else if lower.starts_with("claude.ai") {
        Some(McpServerScope::ClaudeAi)
    } else if lower.starts_with("project") {
        Some(McpServerScope::Project)
    } else if lower.starts_with("local") {
        Some(McpServerScope::Local)
    } else if lower.starts_with("managed") {
        Some(McpServerScope::Managed)
    } else if lower.starts_with("enterprise") {
        Some(McpServerScope::Enterprise)
    } else {
        None
    };
    scope.map_or_else(|| text.to_owned(), |scope| scope.as_str().to_owned())
}

fn non_empty(fields: &HashMap<String, String>, key: &str) -> Option<Value> {
    fields
        .get(key)
        .filter(|value| !value.is_empty())
        .map(|value| Value::String(value.clone()))
}

fn build_config(fields: &HashMap<String, String>) -> Option<JsonObject> {
    let kind = fields.get("type").map(|t| t.to_lowercase())?;
    if kind.is_empty() {
        // Some servers (claude.ai connectors, servers added through external tooling) do not
        // expose transport details in `claude mcp get` output.
        return None;
    }
    let mut config = JsonObject::new();
    match kind.as_str() {
        "stdio" => {
            config.insert("type".into(), Value::String("stdio".into()));
            if let Some(command) = non_empty(fields, "command") {
                config.insert("command".into(), command);
            }
            let args: Vec<Value> = fields
                .get("args")
                .map(|args| {
                    args.split_whitespace()
                        .map(|arg| Value::String(arg.to_owned()))
                        .collect()
                })
                .unwrap_or_default();
            if !args.is_empty() {
                config.insert("args".into(), Value::Array(args));
            }
            if let Some(env) = parse_env_line(fields.get("environment").map(String::as_str)) {
                if !env.is_empty() {
                    config.insert("env".into(), Value::Object(env));
                }
            }
        }
        "http" | "sse" | "ws" => {
            config.insert("type".into(), Value::String(kind.clone()));
            if let Some(url) = non_empty(fields, "url") {
                config.insert("url".into(), url);
            }
        }
        _ => return None,
    }
    Some(config)
}

/// Parse the `Environment:` line of `claude mcp get`. The format is not yet observed in the wild;
/// kept for future robustness. `None` for an empty or absent field.
fn parse_env_line(text: Option<&str>) -> Option<JsonObject> {
    let text = text?;
    if text.trim().is_empty() {
        return None;
    }
    let mut result = JsonObject::new();
    for part in text.split(',') {
        let Some(eq_at) = part.find('=') else {
            continue;
        };
        result.insert(
            part[..eq_at].trim().to_owned(),
            Value::String(part[eq_at + 1..].trim().to_owned()),
        );
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // --- parse_mcp_list ---------------------------------------------------------------------------

    const FIXTURE_LIST: &str = "Checking MCP server health…

claude.ai Claude Code Remote: https://api.anthropic.com/v1/code/mcp/meta - ✔ Connected
playwright: npx @executeautomation/playwright-mcp-server - ✔ Connected
vibe_kanban: npx -y vibe-kanban@latest --mcp - ✘ Failed to connect
jetbrains: http://localhost:64342/sse (SSE) - ✘ Failed to connect
slack: npx -y @modelcontextprotocol/server-slack - ✔ Connected
taskmaster-ai: npx -y task-master-ai - ✔ Connected
workspace-mcp: http://localhost:8000/mcp (HTTP) - ✔ Connected";

    fn status_of(list: &[ListedServer], name: &str) -> Option<McpServerStatus> {
        list.iter().find(|s| s.name == name).map(|s| s.status)
    }

    fn only(line: &str) -> ListedServer {
        parse_mcp_list(line).into_iter().next().expect("one server")
    }

    #[test]
    fn extracts_all_server_names() {
        let names: Vec<String> = parse_mcp_list(FIXTURE_LIST)
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(
            names,
            [
                "claude.ai Claude Code Remote",
                "playwright",
                "vibe_kanban",
                "jetbrains",
                "slack",
                "taskmaster-ai",
                "workspace-mcp"
            ]
        );
    }

    #[test]
    fn maps_connected_to_connected() {
        let list = parse_mcp_list(FIXTURE_LIST);
        assert_eq!(
            status_of(&list, "playwright"),
            Some(McpServerStatus::Connected)
        );
    }

    #[test]
    fn maps_failed_to_connect_to_failed() {
        let list = parse_mcp_list(FIXTURE_LIST);
        assert_eq!(
            status_of(&list, "vibe_kanban"),
            Some(McpServerStatus::Failed)
        );
        assert_eq!(status_of(&list, "jetbrains"), Some(McpServerStatus::Failed));
    }

    #[test]
    fn handles_server_names_containing_dots() {
        let list = parse_mcp_list(FIXTURE_LIST);
        assert_eq!(
            status_of(&list, "claude.ai Claude Code Remote"),
            Some(McpServerStatus::Connected)
        );
    }

    #[test]
    fn handles_args_with_hyphens_without_confusing_the_status_separator() {
        let list = parse_mcp_list(FIXTURE_LIST);
        assert_eq!(
            status_of(&list, "vibe_kanban"),
            Some(McpServerStatus::Failed)
        );
    }

    #[test]
    fn skips_the_checking_header_line() {
        let list = parse_mcp_list(FIXTURE_LIST);
        assert!(!list.iter().any(|s| s.name.starts_with("Checking")));
    }

    #[test]
    fn returns_an_empty_list_for_empty_output() {
        assert!(parse_mcp_list("").is_empty());
    }

    #[test]
    fn returns_an_empty_list_when_only_the_header_is_present() {
        assert!(parse_mcp_list("Checking MCP server health…\n").is_empty());
    }

    // Issue #319: a Windows console on a legacy code page substitutes the CLI's check and cross
    // marks with characters from its own set. The reporter's screenshot showed U+221A, which the
    // old parser could not strip, so a connected server was reported as Failed. The status word
    // decides the status; whatever icon precedes it must not.
    #[test]
    fn reads_connected_through_every_icon_substitution() {
        for (label, icon) in [
            ("U+2714 (UTF-8 terminal)", "✔"),
            ("U+221A (Windows code page, reported in #319)", "√"),
            ("U+2713", "✓"),
            ("U+2705", "✅"),
            ("no icon at all", ""),
        ] {
            let space = if icon.is_empty() { "" } else { " " };
            let line = format!("playwright: npx some-pkg - {icon}{space}Connected");
            assert_eq!(only(&line).status, McpServerStatus::Connected, "{label}");
        }
    }

    #[test]
    fn reads_failed_to_connect_through_every_icon_substitution() {
        for (label, icon) in [
            ("U+2718 (UTF-8 terminal)", "✘"),
            ("U+00D7 (Windows code page)", "×"),
            ("U+2717", "✗"),
            ("U+274C", "❌"),
            ("no icon at all", ""),
        ] {
            let space = if icon.is_empty() { "" } else { " " };
            let line = format!(
                "jetbrains: http://localhost:64342/sse (SSE) - {icon}{space}Failed to connect"
            );
            assert_eq!(only(&line).status, McpServerStatus::Failed, "{label}");
        }
    }

    #[test]
    fn does_not_depend_on_a_space_between_the_icon_and_the_status_word() {
        assert_eq!(
            only("playwright: npx some-pkg - √Connected").status,
            McpServerStatus::Connected
        );
    }

    #[test]
    fn still_reports_failed_for_status_wording_it_does_not_recognise() {
        assert_eq!(
            only("playwright: npx some-pkg - √ Exploded").status,
            McpServerStatus::Failed
        );
    }

    // A server name may contain `: `: nothing in the config format forbids it (a claude.ai
    // connector or a plugin-provided server can carry one). Splitting at the first `: ` read
    // `plugin: toolsmith: npx ...` as a server called `plugin`, so the line is anchored on its
    // status/transport suffix instead.
    fn named(name: &str, status: McpServerStatus) -> Vec<ListedServer> {
        vec![ListedServer {
            name: name.to_owned(),
            status,
        }]
    }

    #[test]
    fn keeps_a_stdio_name_whole() {
        assert_eq!(
            parse_mcp_list("plugin: toolsmith: npx @toolsmith/server - ✔ Connected"),
            named("plugin: toolsmith", McpServerStatus::Connected)
        );
    }

    #[test]
    fn keeps_a_remote_name_whole_with_a_transport_tag() {
        assert_eq!(
            parse_mcp_list(
                "claude.ai: Remote: https://api.anthropic.com/v1/code/mcp/meta (HTTP) - ✔ Connected"
            ),
            named("claude.ai: Remote", McpServerStatus::Connected)
        );
    }

    #[test]
    fn keeps_a_remote_name_whole_with_an_sse_tag() {
        assert_eq!(
            parse_mcp_list(
                "jetbrains: local: http://localhost:64342/sse (SSE) - ✘ Failed to connect"
            ),
            named("jetbrains: local", McpServerStatus::Failed)
        );
    }

    #[test]
    fn keeps_a_remote_name_whole_when_the_cli_prints_the_bare_url_without_a_tag() {
        assert_eq!(
            parse_mcp_list("remote: prod: https://mcp.example.test/sse - ✔ Connected"),
            named("remote: prod", McpServerStatus::Connected)
        );
    }

    #[test]
    fn keeps_a_name_containing_a_dash_separator_whole() {
        assert_eq!(
            parse_mcp_list("my - server: npx some-pkg - ✔ Connected"),
            named("my - server", McpServerStatus::Connected)
        );
    }

    // The anchor must not mistake a URL in a stdio argument for the target: there is no `: `
    // right before it, so this stays an ordinary `name: command ...` line.
    #[test]
    fn leaves_a_url_inside_a_stdio_argument_alone() {
        assert_eq!(
            parse_mcp_list(
                "atlassian: npx -y mcp-remote https://mcp.atlassian.com/v1/sse - ✔ Connected"
            ),
            named("atlassian", McpServerStatus::Connected)
        );
    }

    #[test]
    fn stays_empty_for_a_line_without_a_status_suffix() {
        assert!(parse_mcp_list("plugin: toolsmith: npx some-pkg").is_empty());
    }

    #[test]
    fn reads_windows_line_endings() {
        let list = parse_mcp_list(
            "playwright: npx some-pkg - ✔ Connected\r\nslack: npx s - ✘ Failed to connect\r\n",
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].status, McpServerStatus::Failed);
    }

    // --- parse_mcp_get ----------------------------------------------------------------------------

    fn get(output: &str) -> Option<Value> {
        parse_mcp_get(output).map(Value::Object)
    }

    const PLAYWRIGHT: &str = "playwright:
  Scope: User config (available in all your projects)
  Status: ✔ Connected
  Type: stdio
  Command: npx
  Args: @executeautomation/playwright-mcp-server
  Environment:

To remove this server, run: claude mcp remove \"playwright\" -s user";

    #[test]
    fn parses_the_stdio_server_name_status_scope_and_config() {
        let server = get(PLAYWRIGHT).unwrap();
        assert_eq!(server["name"], "playwright");
        assert_eq!(server["status"], "connected");
        assert_eq!(server["scope"], "user");
        assert_eq!(
            server["config"],
            json!({ "type": "stdio", "command": "npx", "args": ["@executeautomation/playwright-mcp-server"] })
        );
        // An empty Environment line is no env at all.
        assert!(server["config"].get("env").is_none());
    }

    #[test]
    fn the_server_object_has_exactly_the_keys_and_order_the_node_parser_gave_it() {
        let server = parse_mcp_get(PLAYWRIGHT).unwrap();
        let keys: Vec<&str> = server.keys().map(String::as_str).collect();
        assert_eq!(keys, ["name", "status", "scope", "config", "error"]);
    }

    #[test]
    fn splits_args_by_whitespace() {
        let fixture = "taskmaster-ai:
  Scope: User config (available in all your projects)
  Status: ✔ Connected
  Type: stdio
  Command: npx
  Args: -y task-master-ai
  Environment:

To remove this server, run: claude mcp remove \"taskmaster-ai\" -s user";
        assert_eq!(
            get(fixture).unwrap()["config"]["args"],
            json!(["-y", "task-master-ai"])
        );
    }

    #[test]
    fn parses_an_http_config_with_its_url() {
        let fixture = "workspace-mcp:
  Scope: User config (available in all your projects)
  Status: ✔ Connected
  Type: http
  URL: http://localhost:8000/mcp

To remove this server, run: claude mcp remove \"workspace-mcp\" -s user";
        assert_eq!(
            get(fixture).unwrap()["config"],
            json!({ "type": "http", "url": "http://localhost:8000/mcp" })
        );
    }

    #[test]
    fn parses_an_sse_config_and_a_failed_status() {
        let fixture = "jetbrains:
  Scope: User config (available in all your projects)
  Status: ✘ Failed to connect
  Type: sse
  URL: http://localhost:64342/sse

To remove this server, run: claude mcp remove \"jetbrains\" -s user";
        let server = get(fixture).unwrap();
        assert_eq!(
            server["config"],
            json!({ "type": "sse", "url": "http://localhost:64342/sse" })
        );
        assert_eq!(server["status"], "failed");
        assert_eq!(server["error"], "Failed to connect");
    }

    #[test]
    fn parses_a_claude_ai_connector_without_transport_details() {
        let fixture = "claude.ai Claude Code Remote:
  Scope: claude.ai config
  Status: ✔ Connected

To remove this server, run: claude mcp remove \"claude.ai Claude Code Remote\" -s claudeai";
        let server = get(fixture).unwrap();
        // The name contains dots.
        assert_eq!(server["name"], "claude.ai Claude Code Remote");
        assert_eq!(server["scope"], "claudeai");
        assert_eq!(server["config"], Value::Null);
        assert_eq!(server["status"], "connected");
    }

    #[test]
    fn a_server_with_no_type_has_a_null_config() {
        let fixture = "slack:
  Scope: User config (available in all your projects)
  Status: ✔ Connected

To remove this server, run: claude mcp remove \"slack\" -s user";
        assert_eq!(get(fixture).unwrap()["config"], Value::Null);
    }

    #[test]
    fn parses_a_needs_auth_status() {
        let fixture = "my-server:
  Scope: User config (available in all your projects)
  Status: needs-auth
  Type: sse
  URL: https://example.com/sse

To remove this server, run: claude mcp remove \"my-server\" -s user";
        assert_eq!(get(fixture).unwrap()["status"], "needs-auth");
    }

    #[test]
    fn parses_a_disabled_status() {
        let fixture = "my-server:
  Scope: User config (available in all your projects)
  Status: disabled
  Type: stdio
  Command: npx
  Args: some-package

To remove this server, run: claude mcp remove \"my-server\" -s user";
        assert_eq!(get(fixture).unwrap()["status"], "disabled");
    }

    // Issue #319: the reporter's screenshot showed the error banner reading "√ Connected", the
    // CLI's own success sentence, icon included, presented as the failure reason. Both the status
    // verdict and the error text come from the same Status line, so both are asserted.
    fn with_status(status_line: &str) -> String {
        format!(
            "plugin:toolsmith:toolsmith:
  Scope: User config (available in all your projects)
  Status: {status_line}
  Type: stdio
  Command: npx
  Args: some-pkg

To remove this server, run: claude mcp remove \"plugin:toolsmith:toolsmith\" -s user"
        )
    }

    #[test]
    fn reads_connected_through_a_substituted_icon_and_reports_no_error() {
        for status_line in ["✔ Connected", "√ Connected", "✓ Connected", "Connected"] {
            let server = get(&with_status(status_line)).unwrap();
            assert_eq!(server["status"], "connected", "{status_line}");
            assert_eq!(server["error"], Value::Null, "{status_line}");
        }
    }

    #[test]
    fn reads_failed_through_a_substituted_icon_and_strips_it_out_of_the_error() {
        for status_line in [
            "✘ Failed to connect",
            "× Failed to connect",
            "Failed to connect",
        ] {
            let server = get(&with_status(status_line)).unwrap();
            assert_eq!(server["status"], "failed", "{status_line}");
            assert_eq!(server["error"], "Failed to connect", "{status_line}");
        }
    }

    #[test]
    fn reads_needs_auth_pending_and_disabled_through_a_substituted_icon() {
        let needs_auth = get(&with_status("√ needs-auth")).unwrap();
        assert_eq!(needs_auth["status"], "needs-auth");
        assert_eq!(needs_auth["error"], "needs-auth");
        assert_eq!(
            get(&with_status("√ Connecting…")).unwrap()["status"],
            "pending"
        );
        assert_eq!(
            get(&with_status("√ disabled")).unwrap()["status"],
            "disabled"
        );
    }

    #[test]
    fn returns_none_for_an_empty_string() {
        assert!(parse_mcp_get("").is_none());
    }

    #[test]
    fn returns_none_when_the_first_line_has_no_trailing_colon() {
        assert!(parse_mcp_get("not a server name\n  Scope: User").is_none());
    }

    #[test]
    fn leaves_tools_absent_because_claude_mcp_get_never_reports_any() {
        let fixture = "playwright:
  Scope: User config (available in all your projects)
  Status: ✔ Connected
  Type: stdio
  Command: npx
  Args: some-pkg";
        // Absent, not empty: an empty array would claim the server was asked what it exposes and
        // answered "none". This command does not ask at all, and the detail view uses that
        // difference to decide whether to go and ask.
        let server = parse_mcp_get(fixture).unwrap();
        assert!(!server.contains_key("tools"));
        assert_eq!(server["error"], Value::Null);
    }

    #[test]
    fn keeps_an_unknown_scope_text_so_the_list_can_still_group_by_it() {
        let fixture = "x:
  Scope: Dynamic config
  Status: ✔ Connected";
        assert_eq!(get(fixture).unwrap()["scope"], "Dynamic config");
    }

    #[test]
    fn reads_an_environment_line() {
        let fixture = "x:
  Scope: Project config (shared via .mcp.json)
  Status: ✔ Connected
  Type: stdio
  Command: node
  Environment: A=1, B = two, bad";
        assert_eq!(
            get(fixture).unwrap()["config"]["env"],
            json!({ "A": "1", "B": "two" })
        );
    }

    #[test]
    fn reads_windows_line_endings_in_a_get() {
        let fixture = PLAYWRIGHT.replace('\n', "\r\n");
        let server = get(&fixture).unwrap();
        assert_eq!(server["name"], "playwright");
        assert_eq!(
            server["config"]["args"],
            json!(["@executeautomation/playwright-mcp-server"])
        );
    }
}
