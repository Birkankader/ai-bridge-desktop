//! The MCP handlers end to end: the router, real services over a temporary home, and the fake CLI
//! as `claude` (and, for the tool list, as the MCP server itself). No test here needs a real
//! `claude`, a network beyond the loopback, or Node.
//!
//! Ports the contract half of `mcpActionsHandler.test.ts`, `getMcpServerToolsHandler.test.ts` and
//! `mcp-manager.test.ts` that the unit tests of `src/mcp` cannot show: what the ACKs look like on the
//! wire, what the CLI is asked, and that the live-CLI route starts nothing.
//!
//! The sign-in half (the pseudo-terminal) is `mcp_login_pty.rs`.

mod mcp_support;

use ai_bridge_core::MessageType;
use mcp_support::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

const WINDOW: &str = "main";

fn payload(entry: &Entry) -> Value {
    entry.payload()
}

async fn ask(rig: &Rig, kind: MessageType, body: Value) -> Value {
    payload(&rig.request(WINDOW, kind, body).await)
}

// --- the list through the official commands ----------------------------------------------------------

fn listing_scenario(refused_url: &str) -> Vec<Value> {
    [
        section(
            &["mcp", "list"],
            lines(&[
                "Checking MCP server health…",
                "",
                "alpha: npx -y alpha-mcp - ✔ Connected",
                &format!("beta: {refused_url} (HTTP) - ✘ Failed to connect"),
            ]),
        ),
        section(
            &["mcp", "get", "alpha"],
            lines(&[
                "alpha:",
                "  Scope: User config (available in all your projects)",
                "  Status: ✔ Connected",
                "  Type: stdio",
                "  Command: npx",
                "  Args: -y alpha-mcp",
                "  Environment:",
                "",
                "To remove this server, run: claude mcp remove \"alpha\" -s user",
            ]),
        ),
        section(
            &["mcp", "get", "beta"],
            lines(&[
                "beta:",
                "  Scope: Project config (shared via .mcp.json)",
                "  Status: ✘ Failed to connect",
                "  Type: http",
                &format!("  URL: {refused_url}"),
                "",
                "To remove this server, run: claude mcp remove \"beta\" -s project",
            ]),
        ),
    ]
    .concat()
}

/// A port nothing listens on.
fn refused_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}/mcp", listener.local_addr().unwrap())
}

#[tokio::test]
async fn the_list_is_built_from_the_official_commands_when_no_cli_is_running() {
    let rig = rig().await;
    let url = refused_url();
    let project = rig.project("official", &listing_scenario(&url));
    std::fs::write(
        project.path_in(".mcp.json"),
        json!({ "mcpServers": { "beta": { "type": "http", "url": url, "headers": { "X-Key": "k" } } } }).to_string(),
    )
    .unwrap();

    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVERS,
        json!({ "workingDir": project.path() }),
    )
    .await;

    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["requestId"], "req-1");
    let servers = answer["servers"].as_array().unwrap();
    // project before user, the way the list groups them
    assert_eq!(servers[0]["name"], "beta");
    assert_eq!(servers[0]["scope"], "project");
    assert_eq!(servers[1]["name"], "alpha");
    assert_eq!(servers[1]["scope"], "user");
    assert_eq!(servers[1]["status"], "connected");
    // `claude mcp get` drops the headers; the file is the source of truth.
    assert_eq!(servers[0]["config"]["headers"], json!({ "X-Key": "k" }));
    // The reason the probe found replaces the bare "Failed to connect".
    assert!(
        servers[0]["error"]
            .as_str()
            .unwrap()
            .starts_with("Unable to connect: connection refused"),
        "{}",
        servers[0]["error"]
    );
    assert_eq!(servers[0]["missingVars"], json!([]));
    assert!(answer["configPath"]
        .as_str()
        .unwrap()
        .ends_with(".claude.json"));

    // Exactly the official commands ran: one list, one get per name, all in the workspace.
    let commands = mcp_commands(&project);
    assert_eq!(commands.len(), 3, "{commands:?}");
    assert_eq!(commands[0], ["mcp", "list"]);
    let mut gets: Vec<&Vec<String>> = commands[1..].iter().collect();
    gets.sort();
    assert_eq!(gets, [&["mcp", "get", "alpha"], &["mcp", "get", "beta"]]);
    for record in project.records() {
        assert_eq!(
            std::fs::canonicalize(record["cwd"].as_str().unwrap()).unwrap(),
            std::fs::canonicalize(&project.dir).unwrap()
        );
    }
}

#[tokio::test]
async fn a_cli_that_prints_nothing_gives_an_empty_list_and_not_an_error() {
    let rig = rig().await;
    let project = rig.project("silent", &[json!({ "exit": 1 })]);
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVERS,
        json!({ "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["servers"], json!([]));
    assert_eq!(mcp_commands(&project).len(), 1, "no per-server commands");
}

#[tokio::test]
async fn disabled_servers_come_back_disabled_and_the_file_is_not_rewritten_by_a_read() {
    let rig = rig().await;
    let url = refused_url();
    let project = rig.project("disabled", &listing_scenario(&url));
    let claude_json = rig.claude_json();
    let before = json!({ "disabledMcpServers": ["alpha"], "keepMe": { "deep": true } }).to_string();
    std::fs::write(&claude_json, &before).unwrap();

    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVERS,
        json!({ "workingDir": project.path() }),
    )
    .await;

    let alpha = answer["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "alpha")
        .unwrap()
        .clone();
    assert_eq!(alpha["status"], "disabled");
    assert_eq!(alpha["error"], Value::Null);
    assert_eq!(std::fs::read_to_string(&claude_json).unwrap(), before);
}

// --- the live CLI: the fast path of the recorded exception ----------------------------------------------

fn live_status(entries: Value) -> Vec<Value> {
    vec![
        json!({ "section": { "argv_prefix": ["mcp"] } }),
        json!({ "exit": 9 }),
        json!({ "section": {} }),
        init(),
        expect_user(),
        assistant("hello"),
        result("hello"),
        json!({ "expect": { "type": "control_request", "request": { "subtype": "mcp_status" } } }),
        json!({ "emit": { "type": "control_response", "response": {
            "subtype": "success", "request_id": "$stdin.request_id", "response": { "mcpServers": entries } } } }),
        json!({ "expect": { "type": "control_request", "request": { "subtype": "mcp_status" } } }),
        json!({ "emit": { "type": "control_response", "response": {
            "subtype": "success", "request_id": "$stdin.request_id", "response": { "mcpServers": entries } } } }),
        sleeping(),
    ]
}

async fn live_chat(rig: &Rig, project: &Project) {
    rig.connect(WINDOW);
    rig.send_message(WINDOW, project, "sess-live", "hi", json!({}))
        .await;
    rig.recorder.wait_for_cli_event(WINDOW, "result").await;
}

#[tokio::test]
async fn a_running_cli_answers_the_list_and_no_command_is_started() {
    let rig = rig().await;
    let project = rig.project(
        "live",
        &live_status(json!([
            { "name": "zeta", "status": "connected", "scope": "user", "tools": [{ "name": "t1", "annotations": { "readOnly": true } }],
              "config": { "type": "stdio", "command": "npx" }, "serverInfo": { "name": "zeta-mcp", "version": "2" } },
            { "name": "alpha", "status": "needs-auth", "scope": "claudeai" }
        ])),
    );
    live_chat(&rig, &project).await;
    assert_eq!(project.records().len(), 1);

    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVERS,
        json!({ "workingDir": project.path() }),
    )
    .await;

    assert_eq!(answer["status"], "ok");
    let servers = answer["servers"].as_array().unwrap();
    assert_eq!(
        servers
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["zeta", "alpha"]
    );
    assert_eq!(
        servers[0]["tools"],
        json!([{ "name": "t1", "annotations": { "readOnly": true } }])
    );
    assert_eq!(
        servers[0]["serverInfo"],
        json!({ "name": "zeta-mcp", "version": "2" })
    );
    assert_eq!(servers[1]["status"], "needs-auth");
    assert_eq!(servers[1]["tools"], json!([]));
    // The point of the fast path (#363): the CLI that was already running was asked, nothing was
    // started to answer.
    assert_eq!(
        project.records().len(),
        1,
        "no `claude mcp list` was started"
    );
    assert!(mcp_commands(&project).is_empty());
}

#[tokio::test]
async fn the_tools_of_a_server_come_from_the_running_cli_without_connecting_to_it() {
    let rig = rig().await;
    let project = rig.project(
        "live-tools",
        &live_status(json!([
            { "name": "github", "status": "connected", "scope": "user", "tools": [{ "name": "search_issues" }] },
            { "name": "quiet", "status": "connected", "scope": "user", "tools": [] },
            { "name": "pending", "status": "pending", "scope": "user" }
        ])),
    );
    live_chat(&rig, &project).await;

    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "github", "workingDir": project.path(),
                "config": { "type": "http", "url": "http://127.0.0.1:9/never-contacted" } }),
    )
    .await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-2", "status": "ok", "tools": [{ "name": "search_issues" }] })
    );
    assert_eq!(project.records().len(), 1);
}

#[tokio::test]
async fn a_cli_that_does_not_understand_mcp_status_sends_the_list_back_to_the_official_commands() {
    // The condition of the recorded exception: if the control channel stops recognising the
    // subtype, the official commands answer, and the screen still works.
    let rig = rig().await;
    let mut scenario = [
        section(
            &["mcp", "list"],
            lines(&["alpha: npx -y alpha-mcp - ✔ Connected"]),
        ),
        section(
            &["mcp", "get", "alpha"],
            lines(&[
                "alpha:",
                "  Scope: User config (available in all your projects)",
                "  Status: ✔ Connected",
                "  Type: stdio",
                "  Command: npx",
            ]),
        ),
    ]
    .concat();
    scenario.extend([
        json!({ "section": {} }),
        init(),
        expect_user(),
        result("hello"),
        json!({ "expect": { "type": "control_request", "request": { "subtype": "mcp_status" } } }),
        json!({ "emit": { "type": "control_response", "response": {
            "subtype": "error", "request_id": "$stdin.request_id", "error": "Unsupported control request subtype: mcp_status" } } }),
        sleeping(),
    ]);
    let project = rig.project("fallback", &scenario);
    live_chat(&rig, &project).await;

    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVERS,
        json!({ "workingDir": project.path() }),
    )
    .await;

    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["servers"][0]["name"], "alpha");
    assert_eq!(answer["servers"][0]["status"], "connected");
    // The official commands ran, besides the chat's own CLI.
    assert_eq!(mcp_commands(&project)[0], ["mcp", "list"]);
}

// --- ACK contract --------------------------------------------------------------------------------------

#[tokio::test]
async fn every_action_answers_a_missing_name_with_an_error_ack_not_an_error_message() {
    let rig = rig().await;
    let project = rig.project("names", &[]);
    for kind in [
        MessageType::RECONNECT_MCP_SERVER,
        MessageType::AUTHENTICATE_MCP_SERVER,
        MessageType::CANCEL_MCP_SERVER_AUTHENTICATION,
        MessageType::CLEAR_MCP_SERVER_AUTH,
        MessageType::SET_MCP_SERVER_ENABLED,
        MessageType::SUBMIT_MCP_OAUTH_CALLBACK_URL,
        MessageType::ADD_MCP_SERVER,
        MessageType::REMOVE_MCP_SERVER,
    ] {
        for body in [
            json!({ "workingDir": project.path() }),
            json!({ "name": "  ", "workingDir": project.path() }),
        ] {
            let entry = rig.request(WINDOW, kind, body).await;
            assert_eq!(entry.kind(), "ACK", "{kind}");
            assert_eq!(entry.payload()["status"], "error", "{kind}");
            assert_eq!(entry.payload()["error"], "Missing name", "{kind}");
        }
    }
    assert!(
        project.records().is_empty(),
        "nothing was started for a request without a name"
    );
}

#[tokio::test]
async fn set_enabled_checks_the_flag_after_the_name() {
    let rig = rig().await;
    let answer = ask(
        &rig,
        MessageType::SET_MCP_SERVER_ENABLED,
        json!({ "name": "x", "enabled": "yes" }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert_eq!(
        answer["error"],
        "Missing or invalid enabled (must be boolean)"
    );
    let answer = ask(
        &rig,
        MessageType::SET_MCP_SERVER_ENABLED,
        json!({ "name": "x" }),
    )
    .await;
    assert_eq!(
        answer["error"],
        "Missing or invalid enabled (must be boolean)"
    );
}

#[tokio::test]
async fn set_enabled_edits_the_disabled_list_of_the_claude_config_and_keeps_the_rest() {
    let rig = rig().await;
    let claude_json = rig.claude_json();
    std::fs::write(
        &claude_json,
        json!({ "numStartups": 7, "projects": { "/p": { "x": 1 } } }).to_string(),
    )
    .unwrap();

    let off = ask(
        &rig,
        MessageType::SET_MCP_SERVER_ENABLED,
        json!({ "name": " srv ", "enabled": false }),
    )
    .await;
    assert_eq!(
        off,
        json!({ "requestId": "req-1", "status": "ok", "name": "srv", "enabled": false })
    );
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(saved["disabledMcpServers"], json!(["srv"]));
    assert_eq!(saved["numStartups"], 7);
    assert_eq!(saved["projects"], json!({ "/p": { "x": 1 } }));

    let on = ask(
        &rig,
        MessageType::SET_MCP_SERVER_ENABLED,
        json!({ "name": "srv", "enabled": true }),
    )
    .await;
    assert_eq!(on["enabled"], true);
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(saved["disabledMcpServers"], json!([]));
}

#[tokio::test]
async fn set_enabled_never_overwrites_a_claude_config_it_cannot_read() {
    let rig = rig().await;
    let claude_json = rig.claude_json();
    std::fs::write(&claude_json, "{ not json").unwrap();
    let answer = ask(
        &rig,
        MessageType::SET_MCP_SERVER_ENABLED,
        json!({ "name": "srv", "enabled": false }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert!(answer["error"]
        .as_str()
        .unwrap()
        .contains("refusing to overwrite"));
    assert_eq!(std::fs::read_to_string(&claude_json).unwrap(), "{ not json");
}

#[tokio::test]
async fn the_claude_config_dir_of_the_project_decides_where_the_disabled_list_lives() {
    let rig = rig().await;
    let project = rig.project("own-config", &[]);
    let config_dir = project.path_in("own-claude-config");
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(
        project.dir.join(".ai-bridge").join("settings.json"),
        json!({ "env": { "CLAUDE_CONFIG_DIR": config_dir.to_string_lossy() } }).to_string(),
    )
    .unwrap();
    // The rig's own data directory must stay untouched; the project's (also a folder of the rig)
    // is the one the request is confined to.
    let rigs_json = rig.claude_json();
    rig.expect_config_dir(&config_dir);

    ask(
        &rig,
        MessageType::SET_MCP_SERVER_ENABLED,
        json!({ "name": "srv", "enabled": false, "workingDir": project.path() }),
    )
    .await;

    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(config_dir.join(".claude.json")).unwrap())
            .unwrap();
    assert_eq!(saved["disabledMcpServers"], json!(["srv"]));
    assert!(!rigs_json.exists());
}

// --- add, remove, logout ------------------------------------------------------------------------------------

#[tokio::test]
async fn add_runs_add_json_in_the_workspace_with_the_config_and_scope() {
    let rig = rig().await;
    let project = rig.project(
        "add",
        &lines(&["Added stdio MCP server srv to project config"]),
    );

    let answer = ask(
        &rig,
        MessageType::ADD_MCP_SERVER,
        json!({ "name": " srv ", "scope": "project", "workingDir": project.path(),
                "config": { "type": "stdio", "command": "npx", "env": { "K": "a & b | c \"quoted\"" } } }),
    )
    .await;

    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "ok", "name": "srv" })
    );
    let commands = mcp_commands(&project);
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0][..3], ["mcp", "add-json", "srv"]);
    // The JSON reaches the CLI as ONE argument, untouched by any shell.
    let config: Value = serde_json::from_str(&commands[0][3]).unwrap();
    assert_eq!(config["env"]["K"], "a & b | c \"quoted\"");
    assert_eq!(commands[0][4..], ["-s", "project"]);
}

#[tokio::test]
async fn add_defaults_the_scope_to_user_and_needs_a_config_object() {
    let rig = rig().await;
    let project = rig.project("add-defaults", &lines(&["Added"]));
    ask(
        &rig,
        MessageType::ADD_MCP_SERVER,
        json!({ "name": "srv", "config": { "command": "x" }, "workingDir": project.path() }),
    )
    .await;
    assert_eq!(mcp_commands(&project)[0][4..], ["-s", "user"]);

    for config in [json!(null), json!("text"), json!(5), Value::Null] {
        let mut body = json!({ "name": "srv", "workingDir": project.path() });
        if !config.is_null() {
            body["config"] = config;
        }
        let answer = ask(&rig, MessageType::ADD_MCP_SERVER, body).await;
        assert_eq!(answer["status"], "error");
        assert_eq!(answer["error"], "Missing or invalid config");
    }
    assert_eq!(mcp_commands(&project).len(), 1);
}

#[tokio::test]
async fn add_reports_what_the_cli_printed_when_it_refused() {
    let rig = rig().await;
    let project = rig.project(
        "add-fails",
        &[
            json!({ "stderr": "Error: Invalid configuration" }),
            json!({ "exit": 1 }),
        ],
    );
    let answer = ask(
        &rig,
        MessageType::ADD_MCP_SERVER,
        json!({ "name": "srv", "config": {}, "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert!(
        answer["error"]
            .as_str()
            .unwrap()
            .contains("Invalid configuration"),
        "{}",
        answer["error"]
    );
}

#[tokio::test]
async fn remove_runs_remove_with_the_scope() {
    let rig = rig().await;
    let project = rig.project(
        "remove",
        &lines(&["Removed MCP server srv from local config"]),
    );
    let answer = ask(
        &rig,
        MessageType::REMOVE_MCP_SERVER,
        json!({ "name": "srv", "scope": "local", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "ok", "name": "srv" })
    );
    assert_eq!(
        mcp_commands(&project),
        [["mcp", "remove", "srv", "-s", "local"]]
    );
}

#[tokio::test]
async fn remove_of_a_claude_ai_connector_passes_no_scope_flag() {
    let rig = rig().await;
    let project = rig.project("remove-connector", &lines(&["ok"]));
    ask(
        &rig,
        MessageType::REMOVE_MCP_SERVER,
        json!({ "name": "claude.ai Drive", "scope": "claudeai", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(
        mcp_commands(&project),
        [["mcp", "remove", "claude.ai Drive"]]
    );
}

#[tokio::test]
async fn remove_reports_an_error_the_cli_printed_on_stderr() {
    let rig = rig().await;
    let project = rig.project(
        "remove-fails",
        &[json!({ "stderr": "Error: No MCP server found with name: srv" })],
    );
    let answer = ask(
        &rig,
        MessageType::REMOVE_MCP_SERVER,
        json!({ "name": "srv", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert!(answer["error"]
        .as_str()
        .unwrap()
        .starts_with("claude mcp remove failed:"));
}

#[tokio::test]
async fn logout_answers_with_the_cli_message_and_passes_the_name_as_one_argument() {
    let rig = rig().await;
    let project = rig.project("logout", &lines(&["Removed OAuth tokens for aib spaced"]));
    let answer = ask(
        &rig,
        MessageType::CLEAR_MCP_SERVER_AUTH,
        json!({ "name": "aib spaced", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "ok", "name": "aib spaced", "output": "Removed OAuth tokens for aib spaced" })
    );
    assert_eq!(mcp_commands(&project), [["mcp", "logout", "aib spaced"]]);
}

#[tokio::test]
async fn logout_prefers_the_cli_stderr_then_stdout_then_the_failure_in_an_error_ack() {
    let rig = rig().await;
    let both = rig.project(
        "logout-both",
        &[
            json!({ "emit_raw": "stdout text" }),
            json!({ "stderr": "  No stored authentication for \"x\".  " }),
            json!({ "exit": 1 }),
        ],
    );
    let answer = ask(
        &rig,
        MessageType::CLEAR_MCP_SERVER_AUTH,
        json!({ "name": "x", "workingDir": both.path() }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert_eq!(answer["error"], "No stored authentication for \"x\".");

    let only_stdout = rig.project(
        "logout-stdout",
        &[json!({ "emit_raw": "only stdout" }), json!({ "exit": 1 })],
    );
    let answer = ask(
        &rig,
        MessageType::CLEAR_MCP_SERVER_AUTH,
        json!({ "name": "x", "workingDir": only_stdout.path() }),
    )
    .await;
    assert_eq!(answer["error"], "only stdout");

    // No program at all: still an error ACK, with the reason.
    let nothing = rig.project("logout-no-cli", &[]);
    use_cli(
        &rig,
        &rig.dir
            .path()
            .join("no-such-claude")
            .join("claude.exe")
            .to_string_lossy(),
    )
    .await;
    let answer = ask(
        &rig,
        MessageType::CLEAR_MCP_SERVER_AUTH,
        json!({ "name": "x", "workingDir": nothing.path() }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert!(!answer["error"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn reconnect_answers_the_server_the_cli_printed_or_null() {
    let rig = rig().await;
    let project = rig.project(
        "reconnect",
        &lines(&[
            "aib spaced:",
            "  Scope: User config (available in all your projects)",
            "  Status: ✔ Connected",
            "  Type: http",
            "  URL: http://127.0.0.1:19900/mcp",
        ]),
    );
    let answer = ask(
        &rig,
        MessageType::RECONNECT_MCP_SERVER,
        json!({ "name": "aib spaced", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["server"]["name"], "aib spaced");
    assert_eq!(answer["server"]["status"], "connected");
    assert_eq!(mcp_commands(&project), [["mcp", "get", "aib spaced"]]);

    let broken = rig.project("reconnect-broken", &[json!({ "exit": 1 })]);
    let answer = ask(
        &rig,
        MessageType::RECONNECT_MCP_SERVER,
        json!({ "name": "x", "workingDir": broken.path() }),
    )
    .await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-2", "status": "ok", "server": null })
    );
}

// --- the registry search ------------------------------------------------------------------------------------------

/// A one-shot HTTP server on the loopback: serves `body` to every connection.
fn serve_once(status_line: &'static str, body: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let reply = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nX-Request-Line: {}\r\n\r\n{body}",
                body.len(),
                first.trim()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    base
}

#[tokio::test]
async fn a_registry_search_answers_the_normalised_servers_and_the_cursor() {
    let rig = rig().await;
    let base = serve_once(
        "200 OK",
        json!({
            "servers": [{ "server": { "name": "io.github.acme/widget", "description": "d", "version": "1.0.0",
                "packages": [{ "registryType": "npm", "identifier": "widget-mcp", "runtimeArguments": [{ "type": "positional", "value": "-y" }] }] } }],
            "metadata": { "nextCursor": "page-2" }
        })
        .to_string(),
    );
    rig.services
        .mcp
        .set_registry_base(&format!("{base}/v0/servers"));

    let answer = ask(
        &rig,
        MessageType::SEARCH_MCP_REGISTRY,
        json!({ "query": "widget" }),
    )
    .await;

    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["nextCursor"], "page-2");
    assert_eq!(answer["servers"][0]["name"], "io.github.acme/widget");
    assert_eq!(
        answer["servers"][0]["config"],
        json!({ "type": "stdio", "command": "npx", "args": ["-y", "widget-mcp"] })
    );
}

#[tokio::test]
async fn a_registry_that_answers_an_error_status_is_an_error_ack() {
    let rig = rig().await;
    let base = serve_once("503 Service Unavailable", "busy".into());
    rig.services
        .mcp
        .set_registry_base(&format!("{base}/v0/servers"));
    let answer = ask(
        &rig,
        MessageType::SEARCH_MCP_REGISTRY,
        json!({ "query": "x" }),
    )
    .await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "error", "error": "MCP registry returned HTTP 503 Service Unavailable" })
    );
}

// --- the tool list by connecting to the server ------------------------------------------------------------------------------

/// A scenario that makes the fake CLI an MCP server with two tools.
fn mcp_server_scenario() -> Vec<Value> {
    vec![
        json!({ "expect": { "method": "initialize" } }),
        json!({ "emit": { "jsonrpc": "2.0", "id": "$stdin.id", "result": {
            "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "fake", "version": "1" } } } }),
        json!({ "expect": { "method": "tools/list" } }),
        json!({ "emit": { "jsonrpc": "2.0", "id": "$stdin.id", "result": { "tools": [
            { "name": "echo", "description": "x", "annotations": { "readOnlyHint": true } },
            { "name": "rm", "annotations": { "destructiveHint": true } }
        ] } } }),
        json!({ "wait_stdin_eof": true }),
    ]
}

#[tokio::test]
async fn the_tools_are_listed_by_connecting_to_a_stdio_server_with_its_placeholders_resolved() {
    let rig = rig().await;
    let project = rig.project("tools-stdio", &[]);
    let scenario = project.path_in("server.jsonl");
    let text: Vec<String> = mcp_server_scenario().iter().map(Value::to_string).collect();
    std::fs::write(&scenario, text.join("\n")).unwrap();
    let record = project.path_in("server-record.jsonl");
    // #364: the value lives in the PROJECT's settings, which the CLI would not even look at.
    std::fs::create_dir_all(project.path_in(".claude")).unwrap();
    std::fs::write(
        project.path_in(".claude").join("settings.json"),
        json!({ "env": { "AIB_PROJECT_VALUE": "from-the-project" } }).to_string(),
    )
    .unwrap();

    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({
            "name": "fake", "workingDir": project.path(),
            "config": { "type": "stdio", "command": FAKE_CLAUDE,
                "args": ["--value=${AIB_PROJECT_VALUE}", "--fallback=${AIB_UNSET:-fb}"],
                "env": { "FAKE_CLAUDE_SCENARIO": scenario.to_string_lossy(), "FAKE_CLAUDE_RECORD": record.to_string_lossy() } }
        }),
    )
    .await;

    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "ok", "tools": [
            { "name": "echo", "annotations": { "readOnly": true } },
            { "name": "rm", "annotations": { "destructive": true } }
        ] })
    );
    let started = read_jsonl(&record);
    assert_eq!(started.len(), 1);
    assert_eq!(
        argv_of(&started[0]),
        ["--value=from-the-project", "--fallback=fb"]
    );
}

#[tokio::test]
async fn a_server_that_cannot_start_is_an_error_ack_with_the_reason() {
    let rig = rig().await;
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "ghost", "config": { "type": "stdio", "command": "aib-no-such-command-anywhere" } }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert!(!answer["error"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn a_server_that_hangs_up_is_a_connection_closed_error() {
    let rig = rig().await;
    let project = rig.project("tools-hangup", &[]);
    let scenario = project.path_in("server.jsonl");
    std::fs::write(&scenario, json!({ "exit": 0 }).to_string()).unwrap();
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "fake", "workingDir": project.path(),
                "config": { "command": FAKE_CLAUDE, "env": { "FAKE_CLAUDE_SCENARIO": scenario.to_string_lossy() } } }),
    )
    .await;
    assert_eq!(answer["status"], "error");
    assert_eq!(answer["error"], "MCP error -32000: Connection closed");
}

#[tokio::test]
async fn an_oauth_protected_server_is_named_instead_of_reported_as_a_load_failure() {
    let rig = rig().await;
    let base = serve_once("401 Unauthorized", "Unauthorized".into());
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "notion", "config": { "type": "http", "url": format!("{base}/mcp") } }),
    )
    .await;
    // `needs-auth` is what lets the detail view explain that the sign-in lives with the CLI;
    // `error` would keep the old, wrong "Couldn't load tools".
    assert_eq!(answer["status"], "needs-auth");
    assert!(answer["error"].as_str().unwrap().contains("Unauthorized"));
}

#[tokio::test]
async fn a_forbidden_server_stays_an_ordinary_error() {
    let rig = rig().await;
    let base = serve_once("403 Forbidden", "Forbidden".into());
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "x", "config": { "type": "http", "url": format!("{base}/mcp") } }),
    )
    .await;
    assert_eq!(answer["status"], "error");
}

#[tokio::test]
async fn a_connector_with_no_config_has_no_tools_to_list() {
    let rig = rig().await;
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "claude.ai Drive", "config": null }),
    )
    .await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "ok", "tools": [] })
    );
    let answer = ask(
        &rig,
        MessageType::GET_MCP_SERVER_TOOLS,
        json!({ "name": "x", "config": { "type": "claudeai-proxy", "url": "https://example" } }),
    )
    .await;
    assert_eq!(answer["tools"], json!([]));
}

// --- a window that goes away -----------------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_requests_of_a_window_that_closed_start_no_more_commands() {
    // GET_MCP_SERVERS asks `claude mcp list`, which takes long here; the window closes meanwhile.
    let rig = rig().await;
    let project = rig.project(
        "closing",
        &[
            json!({ "emit_raw": "alpha: npx a - ✔ Connected" }),
            json!({ "sleep_ms": 1500 }),
        ],
    );
    rig.connect(WINDOW);
    let router = std::sync::Arc::clone(&rig.router);
    let workspace = project.path();
    let request = tokio::spawn(async move {
        let message = json!({ "type": "GET_MCP_SERVERS", "requestId": "r1", "payload": { "workingDir": workspace } });
        router
            .handle(
                WINDOW,
                ai_bridge_core::Envelope::from_value(message).unwrap(),
            )
            .await;
    });
    rig.wait_for_starts(&project, 1).await;
    rig.close_window(WINDOW);
    request.await.unwrap();

    // No per-server `mcp get` was started for the window that was gone.
    let commands = mcp_commands(&project);
    assert_eq!(commands, [["mcp", "list"]]);
}

// --- the guard itself ------------------------------------------------------------------------------------

#[tokio::test]
#[should_panic(expected = "REFUSING TO RUN")]
async fn the_rig_refuses_a_request_that_would_start_a_program_it_did_not_choose() {
    let rig = rig().await;
    let project = rig.project("unguarded", &[]);
    // No global `cliPath` any more: the CLI would be `claude` from the PATH, a real one.
    std::fs::write(rig.paths.settings_file(), "export default {};\n").unwrap();
    rig.request(
        WINDOW,
        MessageType::REMOVE_MCP_SERVER,
        json!({ "name": "srv", "workingDir": project.path() }),
    )
    .await;
}

#[tokio::test]
#[should_panic(expected = "REFUSING TO RUN")]
async fn the_rig_refuses_a_cli_that_is_not_confined_to_its_own_data_directory() {
    let rig = rig().await;
    let project = rig.project("unconfined", &[]);
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {} }};\n",
            serde_json::to_string(FAKE_CLAUDE).unwrap()
        ),
    )
    .unwrap();
    rig.send_message(WINDOW, &project, "s", "hi", json!({}))
        .await;
}
