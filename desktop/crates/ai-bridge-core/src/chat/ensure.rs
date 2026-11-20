//! Starting, reusing, restarting and prewarming a session's CLI.
//!
//! Ports `ensureClaudeProcess`, `restartClaudeSessionProcess` and `prewarmClaudeProcess` of
//! `backend/src/core/claude-process.ts` with `claude-process.start-concurrency.test.ts` and
//! `claude-process.prewarm.test.ts` (their cases are in `tests/chat_process.rs`, driven by the
//! fake CLI).
//!
//! One CLI per session, kept alive between turns and restarted when its fingerprint changes
//! (permission mode, reasoning effort, auto-compaction environment, runtime, launch extras).
//! `--session-id` claims a new session's id; `--resume` continues one whose transcript exists, and
//! the registry's spawned set (a message reached a CLI, a session was loaded) decides which.

use super::argv::{build_checkpointing_env, build_claude_args, needs_restart_for_mode};
use super::context_budget::ContextBudget;
use super::process::{LaunchFingerprints, SessionProcess};
use super::text_only::{is_text_only_model, valid_text_only_models};
use super::win_bash_env;
use super::wsl_cwd::resolve_wsl_cwd;
use super::{
    json_array, lock, object, wait_for_start, ChatDriver, ChatError, SessionState, StartSlot,
};
use crate::cli::launch_settings::{commit_attribution, response_language};
use crate::cli::reasoning_effort::reasoning_launch;
use crate::cli::{Env, LaunchSettingsFile, SpawnError, SpawnSpec};
use crate::harness::is_acp_harness;
use crate::harness::launch::{
    agent_mcp_args, agent_mcp_bridge_env, agent_tools_program, harness_launch, missing_helper,
    AgentMcpChoice, HarnessLaunch,
};
use crate::harness::locator::harness_command_env;
use crate::harness::sessions::resolve_session_harness;
use crate::image_proxy::{chat_completions_image_env, ImageProxy};
use crate::native::skills::Skills;
use crate::protocol::MessageType;
use crate::sessions::wsl_path::is_wsl_unc_path;
use crate::sessions::SessionLocations;
use crate::settings::claude::read_merged_claude_settings;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// What a Windows host says about a WSL project (issue #57): the CLI cannot be started on the UNC
/// path. The Node version told the user to run the `ai-bridge` launcher from a WSL shell; the
/// launcher is gone, so this names the ways out that remain.
const WSL_HOST_MISMATCH_MESSAGE: &str = "This project is inside WSL. The Windows app cannot run Claude there: it would be started on the Windows UNC path, without bash and a Linux working directory. Open the project from a Windows drive, or use Claude Code in your WSL shell.";

/// How long a CLI that has exited gets to finish closing its output before a new start gives up.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
/// A safety bound on the close handler during a restart; it only handles a finished output, so it
/// never comes close.
const DRAIN_WAIT: Duration = Duration::from_secs(30);

/// Process-start preferences that do not affect the CLI itself (`EnsureProcessOptions`).
#[derive(Debug, Clone, Default)]
pub struct EnsureOptions {
    /// Started ahead of a send (see [`ChatDriver::prewarm_claude_process`]): failures are logged,
    /// never shown, because the user has not asked for anything yet. The send that follows
    /// retries the start and reports what goes wrong then.
    pub quiet: bool,
    /// Extra argv after the launch settings and the reasoning effort. (A workspace's linked
    /// projects are not passed here: `ensure` reads them from the session's stored mapping, so
    /// every start of the session - a send, a recovery's resend, a restart - gets the same list.)
    pub extra_args: Vec<String>,
}

/// The arguments of [`ChatDriver::ensure_claude_process`].
#[derive(Debug, Clone)]
pub struct EnsureParams<'a> {
    /// The window that asked. API recovery's resends (R3) go out on its behalf.
    pub connection_id: &'a str,
    pub working_dir: &'a str,
    pub session_id: &'a str,
    /// The permission mode the UI is showing, or `None` when nothing has established one yet and
    /// the CLI should read its own `permissions.defaultMode`.
    pub input_mode: Option<&'a str>,
    pub model: Option<&'a str>,
    /// Only actual message admission applies a changed launch preference (reasoning effort,
    /// compaction environment, launch extras) to an existing process; a warm-up never restarts.
    pub apply_reasoning_change: bool,
    /// The workspace the window says this chat is in. Only used for a session that has no stored
    /// mapping yet (it has not sent), so a warm-up starts the CLI with the linked projects the
    /// first send will map; a mapped session's stored workspace decides, not this.
    pub workspace_id: Option<&'a str>,
    pub options: EnsureOptions,
}

impl<'a> EnsureParams<'a> {
    pub fn new(working_dir: &'a str, session_id: &'a str) -> Self {
        Self {
            connection_id: "",
            working_dir,
            session_id,
            input_mode: None,
            model: None,
            apply_reasoning_change: false,
            workspace_id: None,
            options: EnsureOptions::default(),
        }
    }

    pub fn connection(mut self, connection_id: &'a str) -> Self {
        self.connection_id = connection_id;
        self
    }

    pub fn input_mode(mut self, input_mode: Option<&'a str>) -> Self {
        self.input_mode = input_mode;
        self
    }

    pub fn model(mut self, model: Option<&'a str>) -> Self {
        self.model = model;
        self
    }

    pub fn apply_reasoning_change(mut self, apply: bool) -> Self {
        self.apply_reasoning_change = apply;
        self
    }

    pub fn workspace(mut self, workspace_id: Option<&'a str>) -> Self {
        self.workspace_id = workspace_id;
        self
    }

    pub fn quiet(mut self) -> Self {
        self.options.quiet = true;
        self
    }

    pub fn extra_args(mut self, args: Vec<String>) -> Self {
        self.options.extra_args = args;
        self
    }
}

/// What Node's `spawn` error said: `spawn claude ENOENT` for a missing binary.
/// What a start that a restart of the core cut short says.
const RESTARTED_MESSAGE: &str = "The backend was restarted. Send the message again.";

fn spawn_error_message(command: &str, error: &SpawnError) -> String {
    if error.is_not_found() {
        format!("spawn {command} ENOENT")
    } else {
        format!("spawn {command} failed: {error}")
    }
}

impl ChatDriver {
    /// Spawn a `claude -p` process for the session if it has none. Does nothing when a live
    /// process exists, except that a requested permission mode different from the live process's
    /// mode (or a changed launch preference) restarts it, because those are spawn-time settings.
    ///
    /// Resolves `Ok(true)` once the session has its CLI, and `Ok(false)` when it declined to start
    /// one (a WSL project opened from Windows, a session another live app is writing) after
    /// telling the session why; a quiet start tells no one. `Err` when the CLI could not be
    /// started; the session was told (unless quiet).
    ///
    /// Simultaneous callers for one session share the start: the second waits for the first and
    /// then checks its own preferences against the process that came out of it. A failure is
    /// shared too.
    pub async fn ensure_claude_process(
        self: &Arc<Self>,
        params: EnsureParams<'_>,
    ) -> Result<bool, ChatError> {
        loop {
            match self.begin_start(params.session_id) {
                StartSlot::Wait(receiver) => {
                    // Recheck the caller's preferences against the now-ready process. Merely
                    // sharing the result would silently discard a different mode or effort.
                    wait_for_start(receiver).await?;
                }
                StartSlot::Mine(token) => {
                    let outcome = self.ensure_internal(&params).await;
                    token.finish(outcome.clone());
                    return outcome;
                }
            }
        }
    }

    async fn ensure_internal(self: &Arc<Self>, p: &EnsureParams<'_>) -> Result<bool, ChatError> {
        let (session_id, working_dir) = (p.session_id, p.working_dir);
        let quiet = p.options.quiet;
        // A restart of the core while this start is under way (RESTART_BACKEND) ends it: it would
        // otherwise spawn the CLI the restart was asked to get rid of.
        let epoch = self.restart_epoch();

        // A Windows app cannot reach a WSL project's tooling: cmd.exe rejects the UNC cwd and the
        // CLI would use PowerShell instead of bash. Guide the user to start the app from inside
        // their WSL shell. Issue #57.
        if cfg!(windows) && is_wsl_unc_path(working_dir) {
            tracing::error!("{WSL_HOST_MISMATCH_MESSAGE}");
            if quiet {
                return Ok(false);
            }
            self.fail_stream(
                session_id,
                object([
                    ("type", MessageType::WSL_HOST_MISMATCH.as_str().into()),
                    ("reason", WSL_HOST_MISMATCH_MESSAGE.into()),
                    ("error", WSL_HOST_MISMATCH_MESSAGE.into()),
                ]),
            );
            return Ok(false);
        }

        // The record the session's directory is read from (per-project settings depend on it).
        self.deps
            .sessions
            .get_or_create_session(session_id, Some(working_dir));

        // Resolve against this project's provider directory before reading either preference.
        // Saving never restarts a process; only actual message admission opts into applying a
        // changed launch preference to an existing session.
        let context = self.deps.cli.context(Some(working_dir)).await;
        let claude_dir = self
            .deps
            .settings
            .claude_config_dir(Some(working_dir))
            .await;
        let (claude_settings, _) =
            read_merged_claude_settings(&claude_dir, Some(working_dir)).await;
        let app_settings = &context.settings;
        let reasoning = reasoning_launch(
            app_settings.get("reasoningEffort").unwrap_or(&Value::Null),
            &claude_settings,
            &context.env,
        );
        // The runtime this session runs on: the one that recorded it, else the setting (a
        // third-party harness behind the ACP bridge, or Claude).
        let locations = SessionLocations::new(&claude_dir, &self.deps.paths);
        let harness = resolve_session_harness(
            &locations,
            working_dir,
            session_id,
            app_settings.get("harness").unwrap_or(&Value::Null),
        )
        .await;
        if harness == "native" {
            return Err(super::ChatError(
                "Built-in AI Bridge sessions must start through the engine runtime.".into(),
            ));
        }
        let acp = is_acp_harness(&harness);
        let computer_use = app_settings.get("computerUse") == Some(&Value::Bool(true));
        let web_tools = app_settings.get("webTools") == Some(&Value::Bool(true));

        let sessions_dir = locations.claude_sessions_path(working_dir);
        let budget = self
            .prepare_session_state(
                session_id,
                p.model,
                &claude_settings,
                &context.env,
                app_settings,
                &sessions_dir,
            )
            .await;
        // The first start of a session is who its recovery's resends go out for.
        self.remember_recovery_target(session_id, p.connection_id, working_dir, p.input_mode);

        // A model that does not read images gets them as text: the images of each message
        // (send_message_to_process) and the screenshots and shader drawings of AI Bridge's MCP
        // servers, which are started in their text mode.
        let model_names = budget.model_names();
        let name_refs: Vec<&str> = model_names.iter().map(String::as_str).collect();
        let text_only = is_text_only_model(
            app_settings.get("textOnlyModels").unwrap_or(&Value::Null),
            &name_refs,
        );
        // The ACP bridge gets the list too (`AI_BRIDGE_TEXT_ONLY_MODELS`): before the first turn the
        // harness's model may be unknown here, and the bridge describes what this side could not.
        let text_only_list = app_settings
            .get("textOnlyModels")
            .filter(|list| valid_text_only_models(list))
            .filter(|list| list.as_array().is_some_and(|items| !items.is_empty()))
            .cloned();
        // A model whose gateway reads images only on /v1/chat/completions: the CLI talks to the
        // local proxy, which sends its image requests there. Its `ANTHROPIC_BASE_URL` joins the
        // launch settings, the spawn env and the extras fingerprint below.
        let mut image_route_env: Vec<(String, String)> = Vec::new();
        if !acp {
            let mut gateway_env = Map::new();
            for (name, value) in context.env.iter() {
                gateway_env.insert(name.to_owned(), Value::String(value.to_owned()));
            }
            if let Some(Value::Object(from_claude)) = claude_settings.get("env") {
                gateway_env.extend(from_claude.clone());
            }
            match chat_completions_image_env(
                ImageProxy::global(),
                app_settings
                    .get("chatCompletionsImageModels")
                    .unwrap_or(&Value::Null),
                &gateway_env,
            ) {
                Ok(env) => image_route_env = env.unwrap_or_default(),
                Err(error) => tracing::error!(
                    %error,
                    "Image proxy could not start; the CLI talks to the gateway directly"
                ),
            }
        }
        let mut extras = vec![json!(computer_use), json!(web_tools)];
        if (computer_use || web_tools) && text_only {
            extras.push(json!("text-only"));
        }
        if let (true, Some(list)) = (acp, &text_only_list) {
            extras.push(list.clone());
        }
        if let Some((_, base_url)) = image_route_env
            .iter()
            .find(|(name, _)| name == "ANTHROPIC_BASE_URL")
        {
            extras.push(json!(base_url));
        }
        // The workspace the session belongs to (R5): its linked projects and the CLAUDE.md switch
        // are part of how this CLI was launched, so a list changed by LINK_PROJECT or
        // UPDATE_WORKSPACE (or a workspace deleted) makes the next message restart the CLI with
        // `--resume`, the way a changed permission mode does. A session with no workspace adds
        // nothing, so its fingerprint is what it always was.
        let workspace = self
            .deps
            .workspaces
            .launch_for(session_id, working_dir, p.workspace_id)
            .await;
        if let Some(workspace) = &workspace {
            extras.push(workspace.fingerprint());
        }
        let extras_fingerprint = json_array(extras);
        let context_env = budget.launch_env();
        let context_env_map: Map<String, Value> = context_env
            .iter()
            .map(|(name, value)| (name.clone(), Value::String(value.clone())))
            .collect();
        let context_fingerprint = Value::Object(context_env_map.clone()).to_string();
        // What the settings file carries: the context's env, and the image proxy's over it.
        let mut launch_env_map = context_env_map.clone();
        for (name, value) in &image_route_env {
            launch_env_map.insert(name.clone(), Value::String(value.clone()));
        }

        let mut existing = self.session_process(session_id);
        if let Some(previous) = existing.clone() {
            if previous.is_closed() || previous.is_exited() {
                // exit can precede close while Windows descendants still hold output pipes.
                // Never send into that dead stdin, or mix its final output with a new CLI.
                if previous.wait_closed(CLOSE_WAIT).await.is_none() {
                    return Err(ChatError(
                        "The previous Claude process has exited but its output is still closing. Please retry after it closes."
                            .into(),
                    ));
                }
                previous.wait_drained().await;
                existing = self.session_process(session_id);
            } else if !previous.writable() {
                self.restart_claude_session_process(session_id, &previous)
                    .await?;
                existing = self.session_process(session_id);
            }
        }
        if let Some(live) = existing {
            // `--permission-mode` is a spawn-time flag: a live CLI keeps whatever mode it
            // started with, and no official CLI command changes it in place. So when the user
            // picks a different mode mid-chat, honoring it means restarting the process under the
            // new flag - otherwise the choice is silently dropped and the CLI's next
            // `system/init` pushes the old mode back onto the webview, which looks like the mode
            // flipping itself off (#172). Same mode: reuse.
            let live_mode = self.deps.sessions.get_input_mode(session_id);
            let launch = live.launch();
            let reasoning_changed =
                p.apply_reasoning_change && launch.reasoning != reasoning.fingerprint;
            let context_changed = p.apply_reasoning_change && launch.context != context_fingerprint;
            let harness_changed = launch.harness != harness;
            let extras_changed = p.apply_reasoning_change && launch.extras != extras_fingerprint;
            let mode_changed = needs_restart_for_mode(live_mode.as_deref(), p.input_mode);
            if !mode_changed
                && !reasoning_changed
                && !context_changed
                && !harness_changed
                && !extras_changed
            {
                tracing::info!(
                    session_id,
                    pid = live.child_pid(),
                    "Reusing existing process for session"
                );
                return Ok(true);
            }
            tracing::info!(
                session_id,
                live_mode = ?live_mode,
                requested_mode = ?p.input_mode,
                reasoning_changed,
                harness_changed,
                pid = live.child_pid(),
                "Launch preferences changed for session; restarting CLI"
            );
            self.restart_claude_session_process(session_id, &live)
                .await?;
        }

        // Liveness guard before spawning: a live, identity-checked CLI may already be writing this
        // session's JSONL - an orphan left by a hard-killed app, or a session legitimately open
        // under another live app. Spawning a second CLI would mean two writers on one JSONL
        // (branched history, false task verdicts, interleaved GUI) - so kill the orphan / refuse
        // the takeover.
        if let Some(conflict) = self
            .deps
            .cli
            .registry()
            .find_live_cli_for_session(session_id)
            .await
        {
            if conflict.owner_alive {
                let reason = format!(
                    "Session {session_id} is already active under another backend (CLI PID {}, backend PID {}). Refusing to start a second writer on the same session.",
                    conflict.entry.pid, conflict.entry.owner.pid
                );
                tracing::error!("{reason}");
                if quiet {
                    return Ok(false);
                }
                self.fail_stream(
                    session_id,
                    object([
                        ("type", MessageType::SPAWN_ERROR.as_str().into()),
                        ("reason", reason.clone().into()),
                        ("error", reason.into()),
                    ]),
                );
                return Ok(false);
            }
            tracing::warn!(
                pid = conflict.entry.pid,
                session_id,
                "Killing orphaned CLI before respawning session"
            );
            self.deps
                .cli
                .registry()
                .kill_registered_cli(&conflict.entry, Duration::from_secs(3))
                .await
                .map_err(ChatError)?;
            // The orphan proves this session already ran - resume it instead of passing
            // --session-id, which would fail with "already in use".
            self.deps.sessions.mark_session_as_spawned(session_id);
        }

        if self.deps.sessions.is_shutting_down() {
            return Err(ChatError("The backend is shutting down.".into()));
        }
        if self.restarted_since(epoch) {
            return Err(ChatError(RESTARTED_MESSAGE.into()));
        }

        let session_flag = if self.deps.sessions.was_spawned(session_id) {
            "--resume"
        } else {
            "--session-id"
        };
        tracing::info!(
            session_id,
            working_dir,
            session_flag,
            "Starting Claude CLI process (-p interactive)"
        );

        let resolved_model: Option<String> = match p.model {
            Some(model) => Some(model.to_owned()),
            None => (budget.model != "default").then(|| budget.model.clone()),
        };

        // The launch settings go in a private file; only its path is on the command line. The
        // image proxy's ANTHROPIC_BASE_URL (R3) goes in --settings too: there it ranks above an
        // ANTHROPIC_BASE_URL in the user's or the project's settings.json.
        let mut launch_settings = Map::new();
        launch_settings.insert("env".into(), Value::Object(launch_env_map));
        launch_settings.extend(commit_attribution(&claude_settings));
        launch_settings.extend(response_language(&claude_settings));
        let settings_file = LaunchSettingsFile::create(&launch_settings).map_err(|error| {
            ChatError(format!("could not write the CLI launch settings: {error}"))
        })?;

        let mut args = build_claude_args(
            session_flag,
            session_id,
            p.input_mode,
            resolved_model.as_deref(),
        );
        args.extend(settings_file.args());
        args.extend(reasoning.args.iter().cloned());
        args.extend(p.options.extra_args.iter().cloned());
        // `claude --add-dir A --add-dir B`, in the workspace's order. A harness behind the ACP
        // bridge is handed the same argv (it ignores the flags it has no use for).
        if let Some(workspace) = &workspace {
            args.extend(workspace.args());
        }
        let agent_mcp = AgentMcpChoice {
            computer_use,
            web_tools,
            text_only,
        };
        let agent_tools = agent_tools_program(&context.env);
        // The tools the user switched on, and the bridge of a harness, are programs next to the
        // app. Starting without them would lose them without a word.
        if let Some(reason) =
            missing_helper(&agent_tools, acp.then_some(harness.as_str()), agent_mcp)
        {
            tracing::error!("{reason}");
            if !quiet {
                self.fail_stream(
                    session_id,
                    object([
                        ("type", MessageType::SPAWN_ERROR.as_str().into()),
                        ("reason", reason.clone().into()),
                        ("error", reason.clone().into()),
                    ]),
                );
            }
            return Err(ChatError(reason));
        }

        // Claude.holdLaunchesUntil / windows-user-env.refreshWindowsUserEnv: every CLI launch waits
        // for the re-read of the Windows user environment (ANTHROPIC_* connection values) that
        // startup began. Done in `CliRuntime::context` (above, where this launch's environment is
        // snapshotted), which is where the wait has to be to matter; see `user_env::gate`.
        let cwd = PathBuf::from(resolve_wsl_cwd(working_dir));
        let (mut spec, program) = if acp {
            // A third-party harness runs behind the ACP bridge, which takes the CLI's own flags
            // and speaks its stream-json, so everything after the spawn stays as it is.
            let HarnessLaunch {
                command,
                args,
                env: launch_env,
            } = harness_launch(&harness, &args, &agent_tools);
            tracing::info!("Command ({harness}): {command} {}", args.join(" "));
            let mut spec = SpawnSpec::new(command.clone(), args)
                .env(context.authed_env())
                .claude_config_dir(context.config_dir.as_deref())
                .cwd(&cwd);
            for (name, value) in launch_env {
                spec.env.set(name, value);
            }
            // The bridge records the conversation under the home directory the app uses
            // (`~/.ai-bridge/harness-sessions`), and finds it by the environment: say which, so the
            // two cannot disagree. It is the variable the app itself started from (`Paths`).
            spec.env.set(
                if cfg!(windows) { "USERPROFILE" } else { "HOME" },
                self.deps.paths.home().to_string_lossy().into_owned(),
            );
            // The harness program found for this project (setting, the app's copy, PATH).
            for (name, value) in
                harness_command_env(&self.deps.paths, &harness, &context.settings, &context.env)
            {
                spec.env.set(name, value);
            }
            for (name, value) in agent_mcp_bridge_env(agent_mcp, &agent_tools) {
                spec.env.set(name, value);
            }
            if let Some(list) = &text_only_list {
                spec.env.set("AI_BRIDGE_TEXT_ONLY_MODELS", list.to_string());
            }
            (spec, command)
        } else {
            args.extend(agent_mcp_args(&self.deps.paths, agent_mcp, &agent_tools).await);
            if let Some(plugin) = Skills::new(&self.deps.paths).claude_plugin_dir() {
                args.push("--plugin-dir".to_owned());
                args.push(plugin.to_string_lossy().into_owned());
            }
            tracing::info!("Command: {} {}", context.command, args.join(" "));
            let mut spec = context.spawn_spec(args, Some(&cwd));
            spec.env.set("TERM", "dumb");
            spec.env.set("CI", "true");
            // A CLI started from inside Claude Code would believe it is nested.
            spec.env.remove("CLAUDECODE");
            for (name, value) in build_checkpointing_env(&claude_settings) {
                spec.env.set(name, value);
            }
            for (name, value) in &reasoning.env {
                spec.env.set(name.clone(), value.clone());
            }
            for (name, value) in &context_env {
                spec.env.set(name.clone(), value.clone());
            }
            for (name, value) in &image_route_env {
                spec.env.set(name.clone(), value.clone());
            }
            (spec, context.command.clone())
        };
        if let Some(workspace) = &workspace {
            for (name, value) in workspace.env() {
                spec.env.set(name, value);
            }
        }
        if cfg!(windows) {
            // The CLI's Bash tool decodes its subprocess output as UTF-8; see win_bash_env.
            let script = win_bash_env::ensure_script(&self.deps.paths.data_dir());
            let overrides = win_bash_env::utf8_bash_env(&spec.env, script.as_deref());
            win_bash_env::apply(&mut spec.env, overrides);
        }
        // Held until the process has exited (the CLI can read its settings after spawn and reload
        // them during a session) and registered on disk while it runs, so a later run of the app
        // can find it if this one dies hard.
        let spec =
            spec.hold(settings_file)
                .registered(self.deps.cli.registry(), session_id, working_dir);

        let child = match self.deps.cli.spawn(spec) {
            Ok(child) => child,
            Err(error) => {
                let message = if acp && error.is_not_found() {
                    format!(
                        "The helper program that runs {} ({program}) was not found next to AI Bridge.",
                        crate::harness::harness_label(&harness)
                    )
                } else {
                    spawn_error_message(&program, &error)
                };
                tracing::error!("Failed to start Claude CLI: {message}");
                // Not reported twice: this error reaches the handler boundary, which reports it.
                if !quiet {
                    self.fail_stream(
                        session_id,
                        object([
                            ("type", MessageType::SPAWN_ERROR.as_str().into()),
                            ("reason", message.clone().into()),
                            ("error", message.clone().into()),
                        ]),
                    );
                }
                return Err(ChatError(message));
            }
        };
        tracing::info!(pid = child.pid(), "Claude CLI spawned");

        let serial = self
            .next_serial
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (process, stdout) = SessionProcess::new(
            serial,
            session_id.to_owned(),
            working_dir.to_owned(),
            child,
            LaunchFingerprints {
                reasoning: reasoning.fingerprint.clone(),
                context: context_fingerprint,
                harness: harness.clone(),
                extras: extras_fingerprint,
            },
            quiet,
            Arc::downgrade(self),
        );
        let process = Arc::new(process);
        let Some(stdout) = stdout else {
            process.kill_tree_force();
            return Err(ChatError("The CLI gave no output pipe.".into()));
        };

        if self.deps.sessions.is_shutting_down() {
            process.kill_tree_force();
            return Err(ChatError("The backend is shutting down.".into()));
        }
        if self.restarted_since(epoch) {
            process.kill_tree_force();
            return Err(ChatError(RESTARTED_MESSAGE.into()));
        }
        self.run_spawn_gap_hook();

        // No `mark_session_as_spawned` here: the CLI writes a new session's transcript only when
        // its first message arrives, so `--resume` works only after one was written
        // (send_message_to_process). Measured: a `--session-id` CLI closed without a message
        // leaves no file, and `--resume` on that id exits with "No conversation found". A respawn
        // before the first message claims the id again.
        if quiet {
            self.arm_prewarm_timer(&process);
        }

        // Store the process on the session's record. The recorded mode must follow it: clearing
        // the process also clears the mode. Spawning without a requested mode leaves it unknown:
        // the CLI picked the mode from its own settings, and reports that choice on
        // `system/init`, which is what fills the record in.
        self.register_process(&process);
        self.deps.sessions.set_input_mode(session_id, p.input_mode);
        // A restart that landed since the check above did not find this CLI (it was in no slot
        // yet), so it did not end it and will not. Registered, it is found by every restart from
        // here on, and a restart that already ran is seen here: the CLI that has just started
        // ends, and the start fails the way one that began before the restart does.
        if self.restarted_since(epoch) {
            if self.is_current(&process) {
                self.deps.sessions.take_process(session_id);
            }
            self.forget_process(&process);
            process.kill_tree_force();
            return Err(ChatError(RESTARTED_MESSAGE.into()));
        }

        // The process of the session is alive, so the "send later" reservations that outlived an
        // app restart are re-armed here (`restoreSchedulesForSession`). Timers live in memory only,
        // so a restart drops them; restoring here, the single convergence point where a session's
        // process spawns, rebuilds them, so a due reservation can deliver to this fresh process.
        // Idempotent (already-armed timers are skipped) and fire-and-forget, so it never blocks the
        // stream start.
        {
            let scheduled = Arc::clone(&self.deps.scheduled);
            let session_id = session_id.to_owned();
            self.runtime.spawn(async move {
                scheduled.restore_schedules_for_session(&session_id).await;
            });
        }

        // Tell every subscriber the stream started.
        self.broadcast(session_id, MessageType::STREAM_START, Map::new());

        self.spawn_stream(process, stdout);
        Ok(true)
    }

    /// The close timer of a prewarmed CLI that receives no message.
    fn arm_prewarm_timer(self: &Arc<Self>, process: &Arc<SessionProcess>) {
        let timeout = self.config.prewarm_idle_timeout;
        let (driver, process_weak) = (Arc::downgrade(self), Arc::downgrade(process));
        let timer = self.runtime.spawn(async move {
            tokio::time::sleep(timeout).await;
            let (Some(driver), Some(process)) = (driver.upgrade(), process_weak.upgrade()) else {
                return;
            };
            if process.is_prewarmed_idle() && driver.is_current(&process) {
                tracing::info!(
                    session_id = process.session_id(),
                    "Closing prewarmed CLI: no message arrived"
                );
                process.kill_tree();
            }
        });
        process.set_prewarm_timer(timer);
    }

    /// The permission-mode-independent half of the per-session state: the context budget (built
    /// from this launch's settings, restored from the cache and the transcript the first time),
    /// the model it follows and the text-only list. Returns the budget as it stands.
    #[allow(clippy::too_many_arguments)]
    async fn prepare_session_state(
        self: &Arc<Self>,
        session_id: &str,
        model: Option<&str>,
        claude_settings: &Map<String, Value>,
        env: &Env,
        app_settings: &Map<String, Value>,
        sessions_dir: &Path,
    ) -> ContextBudget {
        let data_dir = self.deps.paths.data_dir();
        let configured = ContextBudget::new(claude_settings, env, model, &data_dir);
        let existing_key =
            self.with_state(session_id, |state| state.budget.configuration_key.clone());
        match existing_key {
            None => {
                let mut budget = configured.clone();
                budget.load(Some((session_id, sessions_dir))).await;
                lock(&self.state).session_states.insert(
                    session_id.to_owned(),
                    SessionState::new(budget, model.map(str::to_owned)),
                );
                // `SessionRecord.cancelRecovery`: a disposed session cancels its recovery timers.
                let weak = Arc::downgrade(self);
                let id = session_id.to_owned();
                self.deps.sessions.set_cancel_recovery(
                    session_id,
                    Some(Arc::new(move || {
                        if let Some(driver) = weak.upgrade() {
                            driver.cancel_api_recovery(&id);
                        }
                    })),
                );
            }
            Some(key) if key != configured.configuration_key => {
                // A gateway/config-dir change must never reuse another provider's limits.
                let mut budget = configured.clone();
                budget.load(Some((session_id, sessions_dir))).await;
                self.with_state(session_id, |state| state.budget = budget);
            }
            Some(_) => {}
        }
        if let Some(model) = model {
            self.with_state(session_id, |state| {
                if state.requested_model.as_deref() != Some(model) {
                    state.budget.set_model(if model == "default" {
                        &configured.model
                    } else {
                        model
                    });
                    state.requested_model = Some(model.to_owned());
                }
            });
        }
        let listed = app_settings
            .get("textOnlyModels")
            .cloned()
            .unwrap_or(Value::Null);
        self.with_state(session_id, |state| state.text_only_models = listed);
        self.with_state(session_id, |state| state.budget.clone())
            .unwrap_or(configured)
    }

    /// End a session's live CLI so the next message respawns it with current spawn-time settings
    /// and credentials, and wait until it is really gone.
    ///
    /// Waiting matters: the respawn uses `--resume` on the same session, and two CLIs writing one
    /// JSONL branches the history. The CLI's close handler does the teardown (process reference,
    /// registry entry); this only has to kill and wait for that to run. The timeout is a liveness
    /// guard - a CLI ignoring the polite kill gets the hard one rather than hanging the user's
    /// message forever.
    pub async fn restart_claude_session_process(
        &self,
        session_id: &str,
        process: &Arc<SessionProcess>,
    ) -> Result<(), ChatError> {
        lock(&self.state)
            .sessions_restarting
            .insert(session_id.to_owned());

        process.kill_tree();
        let limit = self.config.restart_kill_timeout;
        let mut closed = process.wait_closed(limit).await.is_some();
        if !closed {
            tracing::error!(
                session_id,
                "CLI did not exit on a polite kill; escalating to a hard kill"
            );
            process.kill_tree_force();
            // After the escalation the close handler may still be pending; give it the same
            // bounded wait so the respawn never races the teardown it depends on.
            closed = process.wait_closed(limit).await.is_some();
        }

        // Close may arrive while the final output is being handled. Keep the restart marker until
        // that output has been processed.
        if closed
            && tokio::time::timeout(DRAIN_WAIT, process.wait_drained())
                .await
                .is_err()
        {
            tracing::warn!(session_id, "the CLI's final output was still being handled");
        }
        lock(&self.state).sessions_restarting.remove(session_id);
        if !closed {
            return Err(ChatError(
                "Claude did not stop; refusing to start a second process for this session.".into(),
            ));
        }

        // The close handler normally clears this. Do not reuse a dead reference.
        self.deps.sessions.set_process(session_id, None);
        self.forget_process(process);
        // The turn-in-flight flag is normally cleared by the CLI `result` event, with STREAM_END
        // as the process-death safety net - and this restart deliberately suppresses that
        // STREAM_END. A previous turn that died without a `result` would leave the flag stuck on
        // forever, so clear it here explicitly. The replacement process sets it again when the
        // pending message reaches stdin.
        self.deps.sessions.set_streaming(session_id, false);
        Ok(())
    }

    /// Start a session's CLI while the user is still typing, so the send that follows writes to a
    /// process that has already booted.
    ///
    /// Starting a CLI is the slowest local step of a first send: the process boots and runs the
    /// SessionStart hooks. Best effort by design. It does nothing when a process is alive or
    /// starting, or when a task for the session will start one anyway; it reports no errors; the
    /// send path still starts the CLI itself if this did not. An idle prewarmed CLI is closed
    /// after [`super::PREWARM_IDLE_TIMEOUT`]. Returns whether the session has a CLI afterwards.
    pub async fn prewarm_claude_process(
        self: &Arc<Self>,
        connection_id: &str,
        working_dir: &str,
        session_id: &str,
        input_mode: Option<&str>,
        model: Option<&str>,
    ) -> Result<bool, ChatError> {
        self.prewarm_claude_process_in(
            connection_id,
            working_dir,
            session_id,
            input_mode,
            model,
            None,
        )
        .await
    }

    /// [`ChatDriver::prewarm_claude_process`] for a chat in a workspace: the warm CLI is started
    /// with the workspace's linked projects, so the first send reuses it instead of restarting it.
    /// `workspace_id` is only what the window says; a session already mapped keeps its own.
    pub async fn prewarm_claude_process_in(
        self: &Arc<Self>,
        connection_id: &str,
        working_dir: &str,
        session_id: &str,
        input_mode: Option<&str>,
        model: Option<&str>,
        workspace_id: Option<&str>,
    ) -> Result<bool, ChatError> {
        if self.deps.sessions.is_shutting_down() {
            return Ok(false);
        }
        if self
            .session_process(session_id)
            .is_some_and(|live| !live.is_exited())
        {
            return Ok(false);
        }
        if self.is_start_pending(session_id) {
            return Ok(false);
        }
        self.deps.tasks.ready().await;
        if self.deps.tasks.limiter().has_task(session_id) {
            return Ok(false);
        }
        // Keep the session record alive exactly as long as this view holds it, the way a send
        // does: a view that moves on releases the prewarmed CLI with it.
        self.deps
            .sessions
            .subscribe(connection_id, session_id, Some(working_dir));
        self.ensure_claude_process(
            EnsureParams::new(working_dir, session_id)
                .connection(connection_id)
                .input_mode(input_mode)
                .model(model)
                .workspace(workspace_id)
                .quiet(),
        )
        .await?;
        Ok(self.deps.sessions.get_process(session_id).is_some())
    }
}
