//! How a chat starts its runtime: a third-party harness behind the ACP bridge in place of `claude`,
//! the MCP servers of the agent tools, and the image proxy's gateway.
//!
//! The helper program (`ai-bridge-agent-tools`) is not built in this package, so these tests name the
//! fake CLI as that program (`AI_BRIDGE_AGENT_TOOLS`): it records the arguments and the environment it
//! was started with, which is what is asserted. The real bridge is run, against a fake ACP agent,
//! by `ai-bridge-agent-tools/tests/harness_chat.rs`. No real `claude`, no real harness, no npm.

mod chat_support;

use ai_bridge_core::chat::EnsureParams;
use ai_bridge_core::harness::launch::AGENT_TOOLS_ENV;
use ai_bridge_core::harness::locator::parse_command_override;
use ai_bridge_core::image_proxy::ImageProxy;
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

/// A rig whose global settings hold `body` (the inside of the settings object) after a `cliPath`
/// that names the fake CLI, and whose helper program is the fake CLI too.
fn rig(body: &str) -> Rig {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var(AGENT_TOOLS_ENV, FAKE_CLAUDE));
    let rig = Rig::new();
    // These are tests of the Claude adapter or of a named harness; a body that
    // names its own runtime keeps it (a later key wins in the object literal).
    let harness = if body.contains("harness:") {
        ""
    } else {
        ", harness: \"claude\""
    };
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, harnessPaths: {{ opencode: {}, deepseek: {} }}{harness}{body} }};\n",
            json!(FAKE_CLAUDE),
            json!(FAKE_CLAUDE),
            json!(FAKE_CLAUDE),
        ),
    )
    .unwrap();
    rig
}

async fn ensure(rig: &Rig, project: &Project, session: &str, model: Option<&str>) {
    rig.assert_fake_cli(Some(&project.path())).await;
    let (chat, wd, session, model) = (
        Arc::clone(&rig.services.chat),
        project.path(),
        session.to_owned(),
        model.map(str::to_owned),
    );
    let started = chat
        .ensure_claude_process(
            EnsureParams::new(&wd, &session)
                .connection("w1")
                .input_mode(Some("plan"))
                .model(model.as_deref()),
        )
        .await;
    assert_eq!(started, Ok(true));
    rig.wait_for_starts(project, 1).await;
}

fn pair_value(argv: &[String], flag: &str) -> Option<String> {
    let at = argv.iter().position(|a| a == flag)?;
    argv.get(at + 1).cloned()
}

#[tokio::test]
async fn a_harness_chat_starts_the_bridge_in_place_of_claude_with_the_flags_of_the_cli() {
    let rig = rig(", harness: \"opencode\", computerUse: true, textOnlyModels: [\"*\"]");
    let project = rig.project("bridge", &[init(), sleeping()]);

    ensure(&rig, &project, "sess-h1", Some(r#"["provider","model"]"#)).await;

    let argv = project.argv(0);
    assert_eq!(argv[..3], ["acp-bridge", "--harness", "opencode"]);
    // The CLI's own flags follow, so the bridge reads the vocabulary the CLI does.
    assert_eq!(
        &argv[3..9],
        [
            "-p",
            "--output-format",
            "stream-json",
            "--input-format",
            "stream-json",
            "--verbose"
        ]
    );
    assert_eq!(
        pair_value(&argv, "--session-id").as_deref(),
        Some("sess-h1")
    );
    assert_eq!(
        pair_value(&argv, "--permission-mode").as_deref(),
        Some("plan")
    );
    assert!(argv.contains(&"--settings".to_owned()));
    // The model is JSON, which a Windows command line would mangle: it travels in the environment.
    assert!(!argv.contains(&"--model".to_owned()), "{argv:?}");
    assert_eq!(
        project.env(0, "AI_BRIDGE_HARNESS_MODEL").as_deref(),
        Some(r#"["provider","model"]"#)
    );
    // Where the harness is: the located command, as the bridge reads it.
    let command =
        parse_command_override(&project.env(0, "AI_BRIDGE_HARNESS_COMMAND").unwrap()).unwrap();
    assert_eq!(command.len(), 2);
    assert_eq!(command[1], "acp");
    assert_eq!(
        Path::new(&command[0]).file_name(),
        Path::new(FAKE_CLAUDE).file_name()
    );
    // The agent tools the harness session is given, and the models whose images become text.
    let servers: Value =
        serde_json::from_str(&project.env(0, "AI_BRIDGE_MCP_SERVERS").unwrap()).unwrap();
    assert_eq!(servers[0]["name"], "ai-bridge-computer-use");
    assert_eq!(servers[0]["command"], FAKE_CLAUDE);
    assert_eq!(
        servers[0]["args"],
        json!(["computer-use-mcp", "--text-screenshots"])
    );
    assert_eq!(
        project.env(0, "AI_BRIDGE_TEXT_ONLY_MODELS").as_deref(),
        Some(r#"["*"]"#)
    );
    // The bridge records the conversation under the home the app uses.
    let home_variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    assert_eq!(
        project.env(0, home_variable).map(std::path::PathBuf::from),
        Some(rig.home.clone())
    );
    // A harness chat is not given the CLI's own MCP config.
    assert!(!argv.contains(&"--mcp-config".to_owned()));
}

#[tokio::test]
async fn a_conversation_recorded_on_a_harness_keeps_its_runtime_whatever_the_setting_says() {
    let rig = rig(", harness: \"claude\"");
    let project = rig.project("keeps", &[init(), sleeping()]);
    let transcripts = rig.paths.data_dir().join("harness-sessions").join(
        ai_bridge_core::projects::normalize_project_path(&project.path()),
    );
    std::fs::create_dir_all(&transcripts).unwrap();
    std::fs::write(
        transcripts.join("sess-dsh.jsonl"),
        format!(
            "{}\n",
            json!({ "type": "harness-session", "harness": "deepseek", "agentSessionId": "a-1", "sessionId": "sess-dsh" })
        ),
    )
    .unwrap();

    ensure(&rig, &project, "sess-dsh", None).await;

    let argv = project.argv(0);
    assert_eq!(argv[..3], ["acp-bridge", "--harness", "deepseek"]);
    // It resumes, as the CLI would: the record exists.
    let command =
        parse_command_override(&project.env(0, "AI_BRIDGE_HARNESS_COMMAND").unwrap()).unwrap();
    assert_eq!(command[1..], ["--profile", "acp"]);
}

#[tokio::test]
async fn a_new_chat_on_claude_stays_on_claude_and_gets_the_agent_tools_through_mcp_config() {
    let rig = rig(", harness: \"claude\", computerUse: true, webTools: true");
    let project = rig.project("claude", &[init(), sleeping()]);

    ensure(&rig, &project, "sess-c1", None).await;

    let argv = project.argv(0);
    assert_eq!(argv[0], "-p", "the CLI itself, not the bridge: {argv:?}");
    assert_eq!(
        pair_value(&argv, "--session-id").as_deref(),
        Some("sess-c1")
    );
    let config_file = pair_value(&argv, "--mcp-config").expect("the MCP config of the agent tools");
    assert_eq!(
        Path::new(&config_file),
        rig.paths
            .data_dir()
            .join("mcp")
            .join("computer-use+web.json")
    );
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(&config_file).unwrap()).unwrap();
    assert_eq!(
        config["mcpServers"]["ai-bridge-computer-use"]["type"],
        "stdio"
    );
    assert_eq!(
        config["mcpServers"]["ai-bridge-computer-use"]["command"],
        FAKE_CLAUDE
    );
    assert_eq!(
        config["mcpServers"]["ai-bridge-web"]["args"],
        json!(["web-mcp"])
    );
    // None of the bridge's variables reach the CLI.
    assert_eq!(project.env(0, "AI_BRIDGE_MCP_SERVERS"), None);
    assert_eq!(project.env(0, "AI_BRIDGE_HARNESS_COMMAND"), None);
}

#[tokio::test]
async fn a_changed_runtime_restarts_the_process_of_the_session() {
    let rig = rig(", harness: \"claude\"");
    let project = rig.project("switch", &[init(), sleeping(), init(), sleeping()]);
    ensure(&rig, &project, "sess-sw", None).await;
    assert_eq!(project.argv(0)[0], "-p");

    // The setting moves new chats to a harness; this session has no record on one, so it follows
    // the setting at its next launch check.
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, harnessPaths: {{ opencode: {} }}, harness: \"opencode\" }};\n",
            json!(FAKE_CLAUDE),
            json!(FAKE_CLAUDE)
        ),
    )
    .unwrap();
    rig.assert_fake_cli(Some(&project.path())).await;
    let chat = Arc::clone(&rig.services.chat);
    let wd = project.path();
    let started = chat
        .ensure_claude_process(
            EnsureParams::new(&wd, "sess-sw")
                .connection("w1")
                .input_mode(Some("plan")),
        )
        .await;
    assert_eq!(started, Ok(true));
    rig.wait_for_starts(&project, 2).await;
    assert_eq!(
        project.argv(1)[..3],
        ["acp-bridge", "--harness", "opencode"]
    );
}

#[tokio::test]
async fn a_chat_on_a_gateway_that_needs_the_proxy_talks_to_it_through_the_local_one() {
    let rig = rig(", chatCompletionsImageModels: [\"glm-*\"]");
    let project = rig.project("proxy", &[init(), sleeping()]);
    let claude_dir = rig.paths.home().join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    // A gateway nobody listens at: the proxy only has to be asked for.
    std::fs::write(
        claude_dir.join("settings.json"),
        json!({ "env": { "ANTHROPIC_BASE_URL": "http://127.0.0.1:9/gateway" } }).to_string(),
    )
    .unwrap();

    ensure(&rig, &project, "sess-px", None).await;

    let base = project
        .env(0, "ANTHROPIC_BASE_URL")
        .expect("the proxy's address");
    let port = ImageProxy::global().port().expect("the proxy is running");
    assert!(
        base.starts_with(&format!("http://127.0.0.1:{port}/")),
        "{base}"
    );
    assert_eq!(base.len(), format!("http://127.0.0.1:{port}/").len() + 32);
    // It ranks above the user's own: the launch settings carry it as well.
    let argv = project.argv(0);
    let settings_file = pair_value(&argv, "--settings").expect("the launch settings");
    let launch: Value =
        serde_json::from_str(&std::fs::read_to_string(settings_file).unwrap()).unwrap();
    assert_eq!(launch["env"]["ANTHROPIC_BASE_URL"], base.as_str());
}

#[tokio::test]
async fn without_a_listed_model_or_a_gateway_the_cli_talks_to_its_gateway_as_before() {
    // Both rigs live until the end of the test. A rig dropped inside the loop has its CLI ended and
    // its folder removed while this test goes on, and the exit of that CLI (handled meanwhile) reads
    // the settings to diagnose its error, which makes the settings file again in a folder that is gone.
    let mut rigs = Vec::new();
    for body in [
        ", chatCompletionsImageModels: []",
        ", chatCompletionsImageModels: [\"glm-*\"]",
    ] {
        let rig = rig(body);
        let project = rig.project("direct", &[init(), sleeping()]);
        // No gateway in the Claude settings in the second case: nothing to proxy.
        if body.contains("[]") {
            let claude_dir = rig.paths.home().join(".claude");
            std::fs::create_dir_all(&claude_dir).unwrap();
            std::fs::write(
                claude_dir.join("settings.json"),
                json!({ "env": { "ANTHROPIC_BASE_URL": "http://127.0.0.1:9/gateway" } })
                    .to_string(),
            )
            .unwrap();
        }
        ensure(&rig, &project, "sess-direct", None).await;
        assert_eq!(project.env(0, "ANTHROPIC_BASE_URL"), None, "{body}");
        rigs.push(rig);
    }
}

#[tokio::test]
async fn the_catalogue_of_a_harness_is_asked_of_its_bridge_with_the_probe_flags() {
    let rig = rig(", harness: \"opencode\"");
    let answer = json!({ "type": "control_response", "response": { "subtype": "success",
        "request_id": "$stdin.request_id", "response": { "models": [{ "value": "default" }], "harness": "opencode" } } });
    let project = rig.project(
        "catalogue",
        &[
            json!({ "expect": { "type": "control_request", "request": { "subtype": "initialize" } } }),
            json!({ "emit": answer }),
            sleeping(),
        ],
    );

    let ack = rig
        .request(
            "w1",
            MessageType::GET_CLI_CONFIG,
            json!({ "workingDir": project.path() }),
        )
        .await;

    assert_eq!(ack.payload()["status"], "ok");
    assert_eq!(
        ack.payload()["controlResponse"]["response"]["response"]["harness"],
        "opencode"
    );
    let argv = project.argv(0);
    assert_eq!(argv[..3], ["acp-bridge", "--harness", "opencode"]);
    assert!(argv.contains(&"--no-session-persistence".to_owned()));
    assert_eq!(
        pair_value(&argv, "--permission-mode").as_deref(),
        Some("default")
    );
    assert_eq!(project.env(0, "TERM").as_deref(), Some("dumb"));
    let command =
        parse_command_override(&project.env(0, "AI_BRIDGE_HARNESS_COMMAND").unwrap()).unwrap();
    assert_eq!(command[1], "acp");
}
