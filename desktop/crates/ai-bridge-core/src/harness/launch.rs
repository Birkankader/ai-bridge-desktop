//! How a chat starts the helper programs of `ai-bridge-agent-tools`: the ACP bridge that stands in
//! for `claude` when the chat runs on a third-party harness, and the MCP servers (computer use, web
//! tools) a chat is given.
//!
//! Ports `backend/src/core/harness-launch.ts` and `backend/src/core/features/agent-mcp-launch.ts`
//! with their tests.
//!
//! The Node backend started `node agent-tools.mjs <tool>`. The app has one native helper program,
//! `ai-bridge-agent-tools`, which sits next to the app executable ([`agent_tools_program`]); the
//! tool is its first argument. In the installed app it is the Tauri sidecar (`bundle.externalBin` in
//! `desktop/src-tauri/tauri.bundle.conf.json`).
//!
//! # Differences from the Node module
//!
//! * The program is a path, not `node` plus a bundle: the MCP config lists
//!   `{ command: <agent-tools program>, args: ["computer-use-mcp", ...] }`.
//! * Nothing is quoted for `cmd.exe` here (`winQuote` in Node): the launch is planned by
//!   [`crate::cli::spawn::plan_launch`], which quotes each argument for the route it takes, so a
//!   program or config path with spaces arrives intact and an already-quoted value would break.
//!
//! # The installed app
//!
//! [`agent_tools_program`] looks next to the running executable. In `desktop-dev` the script builds
//! the helper into the app's folder (`target/debug`). The installer carries it as a Tauri sidecar:
//! `desktop-build` runs `cargo build --release -p ai-bridge-agent-tools`, copies the result to
//! `src-tauri/binaries/ai-bridge-agent-tools-<target-triple>[.exe]` and runs `tauri build` with
//! `src-tauri/tauri.bundle.conf.json` (`bundle.externalBin: ["binaries/ai-bridge-agent-tools"]`).
//! Tauri installs the sidecar in the app's folder without the triple, which is where the program is
//! looked for; nothing in the core changes.
//!
//! The sidecar is listed only in that bundle config, never in `tauri.conf.json`: `tauri_build` fails
//! every build of the app crate (also `cargo test` and `clippy` of the workspace) while a listed
//! sidecar file is missing, and it copies the sidecar to `target/<profile>/ai-bridge-agent-tools[.exe]`,
//! the very path Cargo writes the helper's own binary to, so a placeholder there would overwrite the
//! real helper the integration tests run.

use crate::cli::Env;
use crate::paths::Paths;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Names the agent-tools program to run instead of the one next to the app executable. For tests
/// (which run the fake CLI or a build of the helper from elsewhere) and for development.
pub const AGENT_TOOLS_ENV: &str = "AI_BRIDGE_AGENT_TOOLS";

/// File name of the helper program.
pub const AGENT_TOOLS_FILE: &str = if cfg!(windows) {
    "ai-bridge-agent-tools.exe"
} else {
    "ai-bridge-agent-tools"
};

/// Where the helper program is: [`AGENT_TOOLS_ENV`] when it is set, else the folder of the running
/// executable (the app's own folder; Tauri puts a sidecar there).
pub fn agent_tools_program(env: &Env) -> PathBuf {
    if let Some(program) = env.get_non_empty(AGENT_TOOLS_ENV) {
        return PathBuf::from(program);
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(AGENT_TOOLS_FILE)))
        .unwrap_or_else(|| PathBuf::from(AGENT_TOOLS_FILE))
}

/// Why a chat that needs the helper program cannot start, or `None` when it has what it needs.
///
/// The helper is a file next to the app. Without it the harness bridge cannot start, and the MCP
/// servers the chat was given (`--mcp-config` naming a program that is not there) fail inside the
/// CLI without a word to the user: computer use is switched on in Settings and the model simply
/// has no screen. So the chat does not start, and says what is missing and what to do. `harness` is
/// the third-party runtime the chat runs on, if it does.
pub fn missing_helper(
    program: &Path,
    harness: Option<&str>,
    choice: AgentMcpChoice,
) -> Option<String> {
    if program.is_file() {
        return None;
    }
    if let Some(harness) = harness {
        return Some(format!(
            "The helper program that runs {} ({}) was not found next to AI Bridge. Reinstall AI Bridge.",
            super::harness_label(harness),
            program.display()
        ));
    }
    let tools: Vec<&str> = [
        (choice.computer_use, "Computer use"),
        (choice.web_tools, "Web tools"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    if tools.is_empty() {
        return None;
    }
    let (verb, pronoun) = if tools.len() == 1 {
        ("is", "it")
    } else {
        ("are", "them")
    };
    Some(format!(
        "{} {verb} turned on, but the helper program that provides {pronoun} ({}) was not found next to AI Bridge. Turn {pronoun} off in Settings, or reinstall AI Bridge.",
        tools.join(" and "),
        program.display(),
    ))
}

/// The environment variable that carries the model to an ACP bridge.
pub const HARNESS_MODEL_ENV: &str = "AI_BRIDGE_HARNESS_MODEL";

/// A command that starts the bridge (`HarnessLaunch`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessLaunch {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// The ACP bridge command standing in for `claude <claude_args>`.
///
/// Every Claude flag is passed through unchanged, so the bridge reads the same vocabulary the CLI
/// does. The one exception is `--model`: harness model ids can be JSON (`["provider","model"]`),
/// which a Windows command line would mangle on the way to the bridge, so the model travels in the
/// environment instead (`harnessLaunch`).
pub fn harness_launch(harness: &str, claude_args: &[String], program: &Path) -> HarnessLaunch {
    let mut args = vec![
        "acp-bridge".to_owned(),
        "--harness".to_owned(),
        harness.to_owned(),
    ];
    let mut env = Vec::new();
    let mut index = 0;
    while index < claude_args.len() {
        if claude_args[index] == "--model" && index + 1 < claude_args.len() {
            env.push((HARNESS_MODEL_ENV.to_owned(), claude_args[index + 1].clone()));
            index += 2;
            continue;
        }
        args.push(claude_args[index].clone());
        index += 1;
    }
    HarnessLaunch {
        command: program.to_string_lossy().into_owned(),
        args,
        env,
    }
}

// --- the MCP servers of a chat ---------------------------------------------------------------------

/// The names the tools appear under (`mcp__ai-bridge-computer-use__screenshot`,
/// `mcp__ai-bridge-web__open_page`).
pub const COMPUTER_USE_MCP_NAME: &str = "ai-bridge-computer-use";
pub const WEB_MCP_NAME: &str = "ai-bridge-web";

/// The environment variable that tells the ACP bridge which MCP servers to hand the harness.
pub const MCP_SERVERS_ENV: &str = "AI_BRIDGE_MCP_SERVERS";

/// Which of the app's own MCP servers a chat gets: computer use (screen, mouse, keyboard) and the
/// web page and shader tools. `text_only` is for a model that does not read images
/// (`textOnlyModels`): their screenshots and drawings come back as a text description
/// (`AgentMcpChoice`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentMcpChoice {
    pub computer_use: bool,
    pub web_tools: bool,
    pub text_only: bool,
}

/// One stdio MCP server to start (`{ name, command, args }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

impl McpServer {
    fn to_json(&self) -> Value {
        json!({ "name": self.name, "command": self.command, "args": self.args })
    }
}

/// The servers a chat gets (`agentMcpServers`).
pub fn agent_mcp_servers(choice: AgentMcpChoice, program: &Path) -> Vec<McpServer> {
    let command = program.to_string_lossy().into_owned();
    let text = || -> Vec<String> {
        if choice.text_only {
            vec!["--text-screenshots".to_owned()]
        } else {
            Vec::new()
        }
    };
    let mut servers = Vec::new();
    if choice.computer_use {
        servers.push(McpServer {
            name: COMPUTER_USE_MCP_NAME.to_owned(),
            command: command.clone(),
            args: [vec!["computer-use-mcp".to_owned()], text()].concat(),
        });
    }
    if choice.web_tools {
        servers.push(McpServer {
            name: WEB_MCP_NAME.to_owned(),
            command,
            args: [vec!["web-mcp".to_owned()], text()].concat(),
        });
    }
    servers
}

/// The flags that add the chosen servers to a Claude CLI launch, none when no server is chosen
/// (`agentMcpArgs`).
///
/// `--mcp-config` is the CLI's documented way to load extra MCP servers for one run, on top of the
/// user's own; nothing is written into their configuration. The config goes in a file because JSON
/// does not survive the Windows command line, and the file is only rewritten when its content
/// changes. Each choice has its own file, so chats on different models never rewrite each other's.
pub async fn agent_mcp_args(paths: &Paths, choice: AgentMcpChoice, program: &Path) -> Vec<String> {
    let servers = agent_mcp_servers(choice, program);
    if servers.is_empty() {
        return Vec::new();
    }
    let dir = paths.data_dir().join("mcp");
    let mut parts = Vec::new();
    if choice.computer_use {
        parts.push("computer-use");
    }
    if choice.web_tools {
        parts.push("web");
    }
    let file = dir.join(format!(
        "{}{}.json",
        parts.join("+"),
        if choice.text_only { "-text" } else { "" }
    ));
    let mut mcp_servers = Map::new();
    for server in &servers {
        mcp_servers.insert(
            server.name.clone(),
            json!({ "type": "stdio", "command": server.command, "args": server.args }),
        );
    }
    let content =
        serde_json::to_string_pretty(&json!({ "mcpServers": Value::Object(mcp_servers) }))
            .unwrap_or_default();
    let current = tokio::fs::read_to_string(&file).await.ok();
    if current.as_deref() != Some(content.as_str()) {
        let written = async {
            tokio::fs::create_dir_all(&dir).await?;
            tokio::fs::write(&file, &content).await
        }
        .await;
        if let Err(error) = written {
            // The chat starts without the servers rather than not at all.
            tracing::error!(%error, "could not write the MCP config of the agent tools");
            return Vec::new();
        }
    }
    vec![
        "--mcp-config".to_owned(),
        file.to_string_lossy().into_owned(),
    ]
}

/// The env that tells the ACP bridge to hand the same servers to a harness session
/// (`agentMcpBridgeEnv`).
pub fn agent_mcp_bridge_env(choice: AgentMcpChoice, program: &Path) -> Vec<(String, String)> {
    let servers = agent_mcp_servers(choice, program);
    if servers.is_empty() {
        return Vec::new();
    }
    let list = Value::Array(servers.iter().map(McpServer::to_json).collect());
    vec![(MCP_SERVERS_ENV.to_owned(), list.to_string())]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> PathBuf {
        PathBuf::from("/app/ai-bridge-agent-tools")
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn the_bridge_takes_the_claude_flags_and_gets_the_model_in_the_environment() {
        let launch = harness_launch(
            "deepseek",
            &args(&[
                "-p",
                "--model",
                r#"["provider","model"]"#,
                "--resume",
                "abc",
                "--effort",
                "high",
            ]),
            &tools(),
        );
        assert_eq!(launch.command, tools().to_string_lossy());
        assert_eq!(
            launch.args,
            args(&[
                "acp-bridge",
                "--harness",
                "deepseek",
                "-p",
                "--resume",
                "abc",
                "--effort",
                "high"
            ])
        );
        assert_eq!(
            launch.env,
            [(
                "AI_BRIDGE_HARNESS_MODEL".to_owned(),
                r#"["provider","model"]"#.to_owned()
            )]
        );
        // A trailing --model with no value is an ordinary argument.
        let launch = harness_launch("opencode", &args(&["--model"]), &tools());
        assert_eq!(
            launch.args,
            args(&["acp-bridge", "--harness", "opencode", "--model"])
        );
        assert!(launch.env.is_empty());
    }

    fn choice(computer_use: bool, web_tools: bool) -> AgentMcpChoice {
        AgentMcpChoice {
            computer_use,
            web_tools,
            text_only: false,
        }
    }

    // `--mcp-config` naming a program that is not there fails inside the CLI, unseen.
    #[test]
    fn a_missing_helper_is_said_when_the_chat_needs_it_and_only_then() {
        let absent = std::env::temp_dir()
            .join("ai-bridge-no-such-helper")
            .join(AGENT_TOOLS_FILE);
        let said = missing_helper(&absent, None, choice(true, false)).unwrap();
        assert!(
            said.starts_with("Computer use is turned on, but the helper program"),
            "{said}"
        );
        assert!(said.contains(&absent.display().to_string()), "{said}");
        assert!(
            said.ends_with("Turn it off in Settings, or reinstall AI Bridge."),
            "{said}"
        );
        let both = missing_helper(&absent, None, choice(true, true)).unwrap();
        assert!(
            both.starts_with("Computer use and Web tools are turned on"),
            "{both}"
        );
        let web = missing_helper(&absent, None, choice(false, true)).unwrap();
        assert!(web.starts_with("Web tools is turned on"), "{web}");
        // The harness bridge is the helper itself.
        let harness = missing_helper(&absent, Some("opencode"), choice(false, false)).unwrap();
        assert!(
            harness.starts_with("The helper program that runs OpenCode ("),
            "{harness}"
        );
        // Nothing asked of it, nothing said.
        assert_eq!(missing_helper(&absent, None, choice(false, false)), None);
        // And the helper being there is the end of it.
        let here = std::env::current_exe().unwrap();
        assert_eq!(missing_helper(&here, None, choice(true, true)), None);
        assert_eq!(
            missing_helper(&here, Some("opencode"), choice(true, true)),
            None
        );
    }

    #[test]
    fn the_helper_is_next_to_the_app_unless_the_environment_names_one() {
        let env = Env::new().with(AGENT_TOOLS_ENV, "C:/dev/agent-tools.exe");
        assert_eq!(
            agent_tools_program(&env),
            PathBuf::from("C:/dev/agent-tools.exe")
        );
        let own = agent_tools_program(&Env::new());
        assert_eq!(own.file_name().unwrap(), AGENT_TOOLS_FILE);
        assert_eq!(own.parent(), std::env::current_exe().unwrap().parent());
        // An empty value names nothing.
        assert_eq!(
            agent_tools_program(&Env::new().with(AGENT_TOOLS_ENV, "")),
            own
        );
    }

    #[test]
    fn gives_each_chosen_server_in_text_mode_for_a_text_only_model() {
        let both = agent_mcp_servers(
            AgentMcpChoice {
                computer_use: true,
                web_tools: true,
                text_only: true,
            },
            &tools(),
        );
        assert_eq!(
            both.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["ai-bridge-computer-use", "ai-bridge-web"]
        );
        assert_eq!(
            both[0].args,
            args(&["computer-use-mcp", "--text-screenshots"])
        );
        assert_eq!(both[1].args, args(&["web-mcp", "--text-screenshots"]));
        assert_eq!(both[0].command, tools().to_string_lossy());
        let web = agent_mcp_servers(
            AgentMcpChoice {
                computer_use: false,
                web_tools: true,
                text_only: false,
            },
            &tools(),
        );
        assert_eq!(web[0].args, args(&["web-mcp"]));
    }

    #[tokio::test]
    async fn gives_no_flags_or_env_when_none_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let none = AgentMcpChoice {
            computer_use: false,
            web_tools: false,
            text_only: true,
        };
        assert!(agent_mcp_servers(none, &tools()).is_empty());
        assert!(agent_mcp_args(&Paths::new(dir.path()), none, &tools())
            .await
            .is_empty());
        assert!(agent_mcp_bridge_env(none, &tools()).is_empty());
        assert!(!dir.path().join(".ai-bridge").exists());
    }

    #[tokio::test]
    async fn writes_one_mcp_config_file_per_choice() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let choice = AgentMcpChoice {
            computer_use: true,
            web_tools: true,
            text_only: false,
        };

        let flags = agent_mcp_args(&paths, choice, &tools()).await;

        assert_eq!(flags[0], "--mcp-config");
        let file = dir.path().join(".ai-bridge/mcp/computer-use+web.json");
        assert_eq!(Path::new(&flags[1]), file);
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let names: Vec<&String> = config["mcpServers"].as_object().unwrap().keys().collect();
        assert_eq!(names, ["ai-bridge-computer-use", "ai-bridge-web"]);
        assert_eq!(config["mcpServers"]["ai-bridge-web"]["type"], "stdio");
        assert_eq!(config["mcpServers"]["ai-bridge-web"]["args"][0], "web-mcp");
        // The computer-use file keeps the name it had before the web tools came.
        let text = agent_mcp_args(
            &paths,
            AgentMcpChoice {
                computer_use: true,
                web_tools: false,
                text_only: true,
            },
            &tools(),
        )
        .await;
        assert_eq!(
            Path::new(&text[1]),
            dir.path().join(".ai-bridge/mcp/computer-use-text.json")
        );
    }

    #[tokio::test]
    async fn rewrites_a_config_file_only_when_its_content_changes() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let choice = AgentMcpChoice {
            computer_use: false,
            web_tools: true,
            text_only: false,
        };
        let flags = agent_mcp_args(&paths, choice, &tools()).await;
        let file = PathBuf::from(&flags[1]);
        let first = std::fs::metadata(&file).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        agent_mcp_args(&paths, choice, &tools()).await;
        assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), first);
        // The helper moved (the app was updated): the file follows.
        agent_mcp_args(&paths, choice, Path::new("/elsewhere/helper")).await;
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("elsewhere"));
    }

    #[test]
    fn hands_the_acp_bridge_the_same_servers() {
        let env = agent_mcp_bridge_env(
            AgentMcpChoice {
                computer_use: false,
                web_tools: true,
                text_only: false,
            },
            &tools(),
        );
        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "AI_BRIDGE_MCP_SERVERS");
        let servers: Value = serde_json::from_str(&env[0].1).unwrap();
        assert_eq!(servers[0]["name"], "ai-bridge-web");
        assert_eq!(servers[0]["args"], json!(["web-mcp"]));
        // The shape the bridge reads: name, command, args, in this order.
        assert!(env[0]
            .1
            .starts_with(r#"[{"name":"ai-bridge-web","command":"#));
    }
}
