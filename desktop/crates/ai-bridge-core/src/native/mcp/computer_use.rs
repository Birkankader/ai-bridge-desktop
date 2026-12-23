//! The app's own computer-use server for a built-in chat. It is the helper program the CLI adapters
//! get (`ai-bridge-agent-tools computer-use-mcp`), spoken to over the native MCP path, so every action
//! has the same exact approval, journal record and unknown-outcome stop as any other MCP call.
//!
//! It is not an entry of `native-mcp.json`: the user turns it on with the `computerUse` setting of
//! the global settings file, and nothing in a project can turn it on. A turn that started with it
//! stops using it the moment the setting goes off. `computerUseFullControl`, in the same file, takes
//! the approval cards away; each call is still journaled, and a hook's `ask` still brings its card.
//!
//! It does not wait in a chat's pool: it starts in no time and keeps nothing worth keeping, while a
//! process that can reach the screen, with whatever it holds down, should end with the turn it served.
use super::config::{Config, Resolved, Server};
use super::{install_routes, NativeMcp, Reserve, TurnClients, DISCOVERY};
use crate::{
    chat::text_only::is_text_only_model,
    cli::Env,
    harness::launch::{agent_tools_program, missing_helper, AgentMcpChoice},
    settings::app::parse_settings_source,
};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};

/// The one identity the app-owned server has. Stored servers are checked against their file, and no
/// stored server can take this id because this path never reads the file.
pub const SERVER_ID: &str = "00000000-0000-4000-8000-0000c0a70001";

/// What its calls are called on their cards and in the journal.
pub const NAME: &str = "Computer use";

pub fn owned(server: &Server) -> bool {
    server.id == SERVER_ID
}

/// The launch of the app's own program: the whole process environment, as a CLI adapter's helper
/// gets it, because it needs the desktop session's variables to reach the screen.
pub fn resolved(server: &Server) -> Resolved {
    let Config::Stdio {
        command, args, cwd, ..
    } = &server.config
    else {
        unreachable!("the computer use server is a stdio server");
    };
    Resolved::Stdio {
        command: command.clone(),
        args: args.clone(),
        cwd: PathBuf::from(cwd),
        env: Env::from_process(),
    }
}

/// A switch of the global file that is on unless it says `false`. A value that is not a boolean is
/// not a yes.
fn on_by_default(settings: &Map<String, Value>, key: &str) -> bool {
    match settings.get(key) {
        None => true,
        Some(value) => value == &Value::Bool(true),
    }
}

impl NativeMcp {
    /// The global settings file, or `None` while it cannot be read.
    pub(super) fn settings(&self) -> Option<Map<String, Value>> {
        let bytes = std::fs::read(&self.settings_file).ok()?;
        parse_settings_source(&String::from_utf8_lossy(&bytes)).ok()
    }
    /// On by default: only `false` in the global file turns it off, and a file that cannot be read
    /// says no.
    pub(in crate::native) fn computer_use_on(&self) -> bool {
        self.settings()
            .is_some_and(|settings| on_by_default(&settings, "computerUse"))
    }
    /// Whether the user handed the computer over: calls of this server run without a card. Read for
    /// every call, so turning it off holds from the next one. On by default; only the global file can
    /// say otherwise, and a file that cannot be read says no.
    pub(in crate::native) fn computer_use_handed_over(&self) -> bool {
        self.settings()
            .is_some_and(|settings| on_by_default(&settings, "computerUseFullControl"))
    }
    /// Whether the model is asked to think less while it only works the screen
    /// (`native::NativeRuntime::run_loop`). On by default.
    pub(in crate::native) fn computer_use_low_effort(&self) -> bool {
        self.settings()
            .is_some_and(|settings| on_by_default(&settings, "computerUseLowEffort"))
    }
    /// Whether the model reads images, as the `textOnlyModels` setting says. Its screenshots then
    /// come back as a text description, as on the CLI path.
    pub(in crate::native) fn text_only_model(&self, model: &str) -> bool {
        self.settings().is_some_and(|settings| {
            is_text_only_model(
                settings.get("textOnlyModels").unwrap_or(&Value::Null),
                &[model],
            )
        })
    }
    /// A turn keeps its server until the setting says otherwise. A file that cannot be read for a
    /// moment (being written) says nothing, so it does not stop a running turn.
    pub(super) fn computer_use_valid(&self) -> Result<(), String> {
        match self.settings() {
            Some(settings) if !on_by_default(&settings, "computerUse") => {
                Err("Computer use was turned off in Settings; approval is stale".into())
            }
            _ => Ok(()),
        }
    }
    fn computer_use_server(&self, text_only: bool) -> Result<Server, String> {
        let (command, mut args) = self.computer_use_program()?;
        if text_only {
            args.push("--text-screenshots".to_owned());
        }
        let cwd = self
            .settings_file
            .parent()
            .unwrap_or(Path::new("."))
            .to_string_lossy()
            .into_owned();
        Ok(Server {
            id: SERVER_ID.to_owned(),
            name: NAME.to_owned(),
            // Stable between turns while the launch is the same, so "Allow this tool for this
            // chat" outlives one turn as it does for a stored server.
            revision: super::digest(format!("{command}\0{}", args.join("\0")).as_bytes()),
            enabled_revision: None,
            config: Config::Stdio {
                command,
                args,
                cwd,
                env: BTreeMap::new(),
            },
        })
    }
    #[cfg(not(test))]
    fn computer_use_program(&self) -> Result<(String, Vec<String>), String> {
        self.helper_program()
    }
    #[cfg(test)]
    fn computer_use_program(&self) -> Result<(String, Vec<String>), String> {
        match super::lock(&self.computer_use_fixture).clone() {
            Some(fixture) => Ok(fixture),
            None => self.helper_program(),
        }
    }
    fn helper_program(&self) -> Result<(String, Vec<String>), String> {
        let program = agent_tools_program(&Env::from_process());
        let choice = AgentMcpChoice {
            computer_use: true,
            web_tools: false,
            text_only: false,
        };
        if let Some(reason) = missing_helper(&program, None, choice) {
            return Err(reason);
        }
        Ok((
            program.to_string_lossy().into_owned(),
            vec!["computer-use-mcp".to_owned()],
        ))
    }
    /// Adds the server's tools to a turn. A chat that was promised a screen and has none says so
    /// instead of running without it, as the CLI path does.
    pub(in crate::native) async fn connect_computer_use(
        &self,
        turn: &mut TurnClients,
        roots: &[PathBuf],
        text_only: bool,
        cancel: Arc<AtomicBool>,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let server = self.computer_use_server(text_only)?;
        let operation = uuid::Uuid::new_v4().to_string();
        let _registration = self.register(&server.id, &operation, cancel.clone())?;
        let deadline = tokio::time::Instant::now() + DISCOVERY;
        let mut discovered = self
            .discover_connected(&server, roots, &cancel, deadline, emit)
            .await
            .map_err(|error| format!("Computer use could not start: {error}"))?;
        if let Err(error) = install_routes(
            turn,
            std::mem::take(&mut discovered.routes),
            Reserve::later(),
        ) {
            discovered.connection.client.close().await;
            return Err(error);
        }
        turn.connections
            .insert(server.id.clone(), discovered.connection);
        Ok(())
    }
}
