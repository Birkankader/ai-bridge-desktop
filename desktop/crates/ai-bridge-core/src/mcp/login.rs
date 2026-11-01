//! GUI sign-in for an MCP server: runs the official `claude mcp login --no-browser <name>` inside a
//! pseudo-terminal and turns what it prints into progress updates.
//!
//! Ports `backend/src/core/features/mcp-login.ts` and its tests (`mcp-login.test.ts`; the real
//! terminal smoke test, `mcp-login.pty.test.ts`, is `tests/mcp_login_pty.rs`).
//!
//! # Why a PTY
//!
//! `claude mcp login` is an interactive terminal program. It prints an authorization URL, then
//! waits on two things at once: a loopback listener that the browser's redirect reaches when the
//! browser runs on this machine, and a "paste the redirect URL here" prompt for when it does not.
//! Both only exist when stdin and stdout are a terminal, so plain pipes do not work. A terminal user
//! runs the same command; this is that command with the URL and the paste field moved into the UI
//! (CLI equivalence). `--no-browser` makes the CLI leave opening the URL to the caller, because the
//! UI knows which machine the browser is on.
//!
//! # The terminal is optional
//!
//! If a pseudo-terminal cannot be had (unsupported platform, `AI_BRIDGE_DISABLE_PTY=1`) or a spawn
//! fails for a platform reason, the verdict is remembered and the answer becomes `terminal-required`
//! with the command to run by hand. The app never depends on the terminal to start.
//!
//! # Reading a terminal
//!
//! ConPTY (Windows) redraws the screen: spaces come as `ESC[nC`, line breaks as absolute cursor
//! moves, and a chunk may end inside an escape sequence. So the accumulated buffer is re-parsed on
//! every chunk and markers are matched on text normalized from it, never on a chunk. The URL is
//! taken from the OSC 8 hyperlink the CLI emits around it where there is one (exact bytes, no layout
//! involved), and from the visible text otherwise.
//!
//! # What is never logged
//!
//! The authorization URL and the pasted redirect URL carry `code`/`state`. Neither appears in a log
//! line or in a failure message (URLs are redacted from the CLI's last lines before they are
//! reported).
//!
//! # What changed from the single-threaded original
//!
//! node-pty called back on the event loop, so every handler ran to completion. Here the terminal's
//! callbacks come from threads of their own, so each run keeps its state under one lock, and the
//! progress callback is invoked while that lock is held: updates of a run reach the window in the
//! order they happened. The callback must not call back into the same run.

use super::pty::{Listener, PtyArgs, PtyModule, PtyProcess, PtySpawnOptions};
use super::types::{object, JsonObject, McpAuthenticationState};
use crate::app_update::{GateSlot, InstallGate, INSTALLING};
use crate::chat::wsl_cwd::resolve_wsl_cwd;
use crate::cli::win_exec::{
    assert_resolved_windows_launcher, cwd_search_guard, plan_windows_launch,
};
use crate::cli::{Env, Platform};
use async_trait::async_trait;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub const MCP_LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const CANCEL_GRACE: Duration = Duration::from_millis(1_500);
const MAX_CALLBACK_URL_LENGTH: usize = 8_192;
/// Wide enough that the CLI never wraps the authorization URL across rows.
const PTY_COLS: u16 = 1_000;
const PTY_ROWS: u16 = 40;
const MAX_BUFFER_CHARS: usize = 256 * 1024;
const MAX_FAILURE_CHARS: usize = 500;
const MAX_REJECTION_CHARS: usize = 300;

/// What a run reports (`McpServerAuthenticationStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthStatus {
    pub name: String,
    pub state: McpAuthenticationState,
    pub working_dir: Option<String>,
    /// The authorization URL the CLI printed; present from AWAITING_CALLBACK on.
    pub url: Option<String>,
    /// The CLI's own words: why a pasted redirect URL was refused, or why the run failed.
    pub error: Option<String>,
    pub exit_code: Option<i32>,
}

impl AuthStatus {
    /// The payload of `MCP_SERVER_AUTHENTICATION_STATUS`, keys in the order the Node code built
    /// them; an absent field is not there at all.
    pub fn to_payload(&self) -> JsonObject {
        let mut payload = object([
            ("name", Value::String(self.name.clone())),
            ("state", Value::String(self.state.as_str().to_owned())),
        ]);
        if let Some(dir) = &self.working_dir {
            payload.insert("workingDir".into(), Value::String(dir.clone()));
        }
        if let Some(url) = &self.url {
            payload.insert("url".into(), Value::String(url.clone()));
        }
        if let Some(error) = &self.error {
            payload.insert("error".into(), Value::String(error.clone()));
        }
        if let Some(code) = self.exit_code {
            payload.insert("exitCode".into(), Value::from(code));
        }
        payload
    }
}

/// `McpAuthenticateResponse`: what `AUTHENTICATE_MCP_SERVER` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticateResponse {
    Started,
    /// No terminal is available here: the command to run by hand.
    TerminalRequired {
        command: String,
        reason: String,
    },
    Error(String),
}

impl AuthenticateResponse {
    pub fn to_payload(&self) -> JsonObject {
        match self {
            Self::Started => object([("status", "started".into())]),
            Self::TerminalRequired { command, reason } => object([
                ("status", "terminal-required".into()),
                ("command", Value::String(command.clone())),
                ("reason", Value::String(reason.clone())),
            ]),
            Self::Error(error) => object([
                ("status", "error".into()),
                ("error", Value::String(error.clone())),
            ]),
        }
    }
}

/// The verdict on a pasted redirect URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitOutcome {
    Ok,
    Error(String),
}

impl SubmitOutcome {
    pub fn to_payload(&self) -> JsonObject {
        match self {
            Self::Ok => object([("status", "ok".into())]),
            Self::Error(error) => object([
                ("status", "error".into()),
                ("error", Value::String(error.clone())),
            ]),
        }
    }
}

/// What one request supplies to a run: the environment it is on and where the CLI and a terminal
/// come from (`McpLoginDeps`, the parts that differ per request).
#[async_trait]
pub trait LoginHost: Send + Sync {
    /// The terminal facility, or why there is none (`loadPty`).
    async fn load_pty(&self) -> Result<Arc<dyn PtyModule>, String>;
    /// The `claude` to run, resolved to an absolute path where the lookup finds one: a terminal
    /// looks a bare name up in the app's own PATH, which lacks what the augmented PATH adds. On
    /// Windows an unresolved launcher is refused rather than guessed at.
    async fn resolve_launcher(&self) -> String;
    /// The environment of the CLI (`Claude.env`). Read before the first await of a start.
    fn base_env(&self) -> Env;
    fn platform(&self) -> Platform;
}

/// `loadNodePty`: the real terminal, unless `AI_BRIDGE_DISABLE_PTY=1`.
pub fn load_default_pty(disabled_by: Option<&str>) -> Result<Arc<dyn PtyModule>, String> {
    if disabled_by == Some("1") {
        return Err("PTY disabled by AI_BRIDGE_DISABLE_PTY".to_owned());
    }
    Ok(Arc::new(super::pty::PortablePtyModule))
}

pub type UpdateCallback = Arc<dyn Fn(AuthStatus) + Send + Sync>;

pub struct StartOptions {
    pub connection_id: String,
    pub name: String,
    pub working_dir: Option<String>,
    pub on_update: UpdateCallback,
    pub host: Arc<dyn LoginHost>,
}

/// The two timings tests shorten.
#[derive(Debug, Clone, Copy)]
pub struct LoginTimings {
    /// How long a run may wait for the person before it is ended.
    pub timeout: Duration,
    /// After Ctrl+C, how long the CLI gets to leave before it is killed.
    pub cancel_grace: Duration,
}

impl Default for LoginTimings {
    fn default() -> Self {
        Self {
            timeout: MCP_LOGIN_TIMEOUT,
            cancel_grace: CANCEL_GRACE,
        }
    }
}

// --- a run -------------------------------------------------------------------------------------------

struct Session {
    key: String,
    connection_id: String,
    name: String,
    working_dir: Option<String>,
    pty: Arc<dyn PtyProcess>,
    state: Mutex<SessionState>,
}

struct SessionState {
    state: McpAuthenticationState,
    /// Everything the CLI wrote, tail-capped. Escape sequences intact.
    raw: String,
    /// `raw` normalized to plain text.
    text: String,
    /// Raw output since the last paste, to tell the answer to that paste from older output.
    raw_since_submit: String,
    url: Option<String>,
    /// The CLI's reason for refusing the last paste, shown again if the state is re-reported.
    last_error: Option<String>,
    on_update: UpdateCallback,
    timeout_timer: Option<JoinHandle<()>>,
    grace_timer: Option<JoinHandle<()>>,
    listeners: Vec<Listener>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Session {
    fn state(&self) -> MutexGuard<'_, SessionState> {
        lock(&self.state)
    }

    /// `emit(session, extra)`: report the run's state. A listener that fails (the window may have
    /// closed) is not the run's to break.
    fn emit(&self, state: &SessionState, error: Option<String>, exit_code: Option<i32>) {
        let update = AuthStatus {
            name: self.name.clone(),
            state: state.state,
            working_dir: self.working_dir.clone(),
            url: state.url.clone(),
            error,
            exit_code,
        };
        let callback = Arc::clone(&state.on_update);
        if catch_unwind(AssertUnwindSafe(|| callback(update))).is_err() {
            tracing::warn!(
                "mcp login \"{}\": could not report progress: the listener failed",
                self.name
            );
        }
    }

    /// The report of a run that is still going: its state, with the CLI's last refusal when it is
    /// waiting for a paste again.
    fn emit_current(&self, state: &SessionState) {
        let error = (state.state == McpAuthenticationState::AwaitingCallback)
            .then(|| state.last_error.clone())
            .flatten();
        self.emit(state, error, None);
    }
}

// --- the registry ------------------------------------------------------------------------------------

#[derive(Default)]
struct Registry {
    sessions: HashMap<String, Arc<Session>>,
    /// Launches between the call and the registered session, so a double click spawns once.
    launching: HashMap<String, (u64, watch::Receiver<Option<AuthenticateResponse>>)>,
    /// Keys of launches called off (their connection closed, or the user cancelled) while still
    /// between the call and the spawn. There is no session to kill yet, so the launch itself
    /// checks this right before it would spawn. Only keys that are launching get in, and the
    /// launch's end removes them, so nothing outlives the run it was set for.
    cancelled_launches: HashSet<String>,
    /// Why a terminal cannot be used on this machine, once found out. Lives as long as the app.
    pty_unavailable: Option<String>,
}

struct Inner {
    registry: Mutex<Registry>,
    timings: LoginTimings,
    runtime: tokio::runtime::Handle,
    launch_counter: AtomicU64,
}

/// The sign-in runs of the app. One per [`crate::Services`].
pub struct McpLogin {
    inner: Arc<Inner>,
    /// The installing gate: no new run starts while an update is being installed.
    gate: GateSlot,
}

impl McpLogin {
    /// Must be called inside a Tokio runtime: the timers run on it.
    pub fn new() -> Self {
        Self::with_timings(LoginTimings::default())
    }

    pub fn with_timings(timings: LoginTimings) -> Self {
        Self {
            inner: Arc::new(Inner {
                registry: Mutex::default(),
                timings,
                runtime: tokio::runtime::Handle::current(),
                launch_counter: AtomicU64::new(0),
            }),
            gate: GateSlot::default(),
        }
    }

    /// Share the installing gate (see [`crate::app_update::InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.gate.set(gate);
    }

    /// `startMcpLogin(options)`: start `claude mcp login --no-browser <name>` for one connection and
    /// report its progress through `on_update`. Resolves as soon as the process is running (or
    /// cannot be): a sign-in lasts minutes, so the outcome is a stream of updates, not this answer.
    ///
    /// One run per connection and server: starting again while it is active reports its current
    /// state and spawns nothing.
    pub async fn start(&self, options: StartOptions) -> AuthenticateResponse {
        let key = session_key(&options.connection_id, &options.name);
        let inner = &self.inner;

        enum Next {
            Rejoin(Arc<Session>),
            Wait(watch::Receiver<Option<AuthenticateResponse>>),
            Launch(u64, watch::Sender<Option<AuthenticateResponse>>),
            Refused,
        }
        let next = {
            let mut registry = lock(&inner.registry);
            let live = registry
                .sessions
                .get(&key)
                .filter(|session| !session.state().state.is_finished())
                .cloned();
            if let Some(live) = live {
                Next::Rejoin(live)
            } else if let Some((_, rx)) = registry.launching.get(&key) {
                Next::Wait(rx.clone())
            } else if self.gate.is_up() {
                // Looked at under the registry lock that `in_flight` reads: a launch either is in
                // the registry before the gate goes up, and the install waits for it, or it is
                // refused here.
                Next::Refused
            } else {
                let (id, tx) = self.begin_launch(&mut registry, &key);
                Next::Launch(id, tx)
            }
        };

        match next {
            Next::Refused => AuthenticateResponse::Error(INSTALLING.to_owned()),
            Next::Rejoin(live) => {
                let mut state = live.state();
                state.on_update = options.on_update;
                live.emit_current(&state);
                AuthenticateResponse::Started
            }
            Next::Wait(mut rx) => {
                let answer = match rx.wait_for(|answer| answer.is_some()).await {
                    Ok(answer) => answer.clone().expect("waited for an answer"),
                    Err(_) => AuthenticateResponse::Error("The sign-in did not start.".into()),
                };
                if answer == AuthenticateResponse::Started {
                    let session = lock(&inner.registry).sessions.get(&key).cloned();
                    if let Some(session) = session {
                        let mut state = session.state();
                        state.on_update = options.on_update;
                        session.emit_current(&state);
                    }
                }
                answer
            }
            Next::Launch(id, tx) => {
                // Read before any await: the environment of THIS request.
                let env = options.host.base_env();
                let answer = self.launch(options, &key, env).await;
                {
                    let mut registry = lock(&inner.registry);
                    if registry.launching.get(&key).map(|(current, _)| *current) == Some(id) {
                        registry.launching.remove(&key);
                        registry.cancelled_launches.remove(&key);
                    }
                }
                let _ = tx.send(Some(answer.clone()));
                answer
            }
        }
    }

    /// Mark `key` as launching; the sender is how the launch tells those who joined it.
    fn begin_launch(
        &self,
        registry: &mut Registry,
        key: &str,
    ) -> (u64, watch::Sender<Option<AuthenticateResponse>>) {
        let id = self.inner.launch_counter.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = watch::channel(None);
        registry.launching.insert(key.to_owned(), (id, rx));
        (id, tx)
    }

    /// `submitMcpLoginCallbackUrl(connectionId, name, callbackUrl)`: type the pasted redirect URL
    /// into the running CLI's prompt. The URL is checked here (one line, http(s), a sane length, no
    /// control character) so that nothing else can be typed into the terminal through this entry
    /// point.
    pub fn submit_callback_url(
        &self,
        connection_id: &str,
        name: &str,
        callback_url: &str,
    ) -> SubmitOutcome {
        let session = lock(&self.inner.registry)
            .sessions
            .get(&session_key(connection_id, name))
            .cloned();
        let Some(session) = session else {
            return SubmitOutcome::Error("No sign-in is running for this server.".into());
        };
        let mut state = session.state();
        if state.state.is_finished() {
            return SubmitOutcome::Error("No sign-in is running for this server.".into());
        }
        if state.state != McpAuthenticationState::AwaitingCallback {
            return SubmitOutcome::Error("The sign-in is not waiting for a redirect URL.".into());
        }
        let url = callback_url.trim();
        if !is_pastable_url(url) {
            return SubmitOutcome::Error(
                "Paste the full redirect address (http://… or https://…).".into(),
            );
        }
        if let Err(error) = session.pty.write(&format!("{url}\r")) {
            tracing::error!(
                "mcp login \"{}\": could not write to the terminal: {error}",
                session.name
            );
            return SubmitOutcome::Error("The sign-in could not receive the address.".into());
        }
        state.state = McpAuthenticationState::Verifying;
        state.raw_since_submit.clear();
        state.last_error = None;
        session.emit(&state, None, None);
        SubmitOutcome::Ok
    }

    /// `cancelMcpLogin(connectionId, name)`: cancel this connection's run for `name`: Ctrl+C, then a
    /// kill if the CLI does not leave. A run still launching has no process to stop yet: it is
    /// called off before it spawns, its start answers with an error, and this returns false (there
    /// was no run to report on).
    pub fn cancel(&self, connection_id: &str, name: &str) -> bool {
        let key = session_key(connection_id, name);
        let session = {
            let mut registry = lock(&self.inner.registry);
            match registry.sessions.get(&key).cloned() {
                Some(session) if !session.state().state.is_finished() => session,
                _ => {
                    if registry.launching.contains_key(&key) {
                        registry.cancelled_launches.insert(key);
                    }
                    return false;
                }
            }
        };
        let mut state = session.state();
        state.state = McpAuthenticationState::Cancelled;
        if let Some(timer) = state.timeout_timer.take() {
            timer.abort();
        }
        session.emit(&state, None, None);
        tracing::info!("mcp login \"{}\": cancelled", session.name);
        // The kill below covers a terminal that is already gone.
        let _ = session.pty.write("\x03");
        let inner = Arc::clone(&self.inner);
        let target = Arc::clone(&session);
        let deadline = tokio::time::Instant::now() + inner.timings.cancel_grace;
        state.grace_timer = Some(self.inner.runtime.spawn(async move {
            tokio::time::sleep_until(deadline).await;
            kill_quietly(&target);
            inner.forget(&target);
        }));
        true
    }

    /// `cancelAllMcpLogins(connectionId)`: the connection is gone: end all its runs, without
    /// reporting to anyone. That includes the ones still launching (they have no session yet; see
    /// `cancelled_launches`).
    pub fn cancel_all(&self, connection_id: &str) {
        let sessions: Vec<Arc<Session>> = lock(&self.inner.registry)
            .sessions
            .values()
            .filter(|session| session.connection_id == connection_id)
            .cloned()
            .collect();
        for session in sessions {
            kill_quietly(&session);
            self.inner.forget(&session);
        }
        let mut registry = lock(&self.inner.registry);
        let prefix = format!("{connection_id}\0");
        let launching: Vec<String> = registry
            .launching
            .keys()
            .filter(|key| key.starts_with(&prefix))
            .cloned()
            .collect();
        registry.cancelled_launches.extend(launching);
    }

    /// `killAllMcpLogins()`: the app is going away; a terminal child is not tied to this process the
    /// way a pipe child is, so do not leave it behind.
    pub fn kill_all(&self) {
        let sessions: Vec<Arc<Session>> = lock(&self.inner.registry)
            .sessions
            .values()
            .cloned()
            .collect();
        for session in sessions {
            kill_quietly(&session);
            self.inner.forget(&session);
        }
    }

    /// How many runs are registered (tests).
    pub fn running(&self) -> usize {
        lock(&self.inner.registry).sessions.len()
    }

    /// How many runs exist or are being started: what an update of the app would cut off. A run
    /// that is still launching is not in the registry of sessions yet.
    pub fn in_flight(&self) -> usize {
        let registry = lock(&self.inner.registry);
        registry.sessions.len() + registry.launching.len()
    }

    // --- launching -------------------------------------------------------------------------------

    async fn launch(&self, options: StartOptions, key: &str, env: Env) -> AuthenticateResponse {
        let inner = &self.inner;
        let StartOptions {
            connection_id,
            name,
            working_dir,
            on_update,
            host,
        } = options;
        let platform = host.platform();

        if let Some(reason) = lock(&inner.registry).pty_unavailable.clone() {
            return terminal_required(&name, &reason, platform);
        }
        let module = match host.load_pty().await {
            Ok(module) => module,
            Err(reason) => return self.fall_back_to_terminal(&name, reason, platform),
        };

        let cli_args: Vec<String> = ["mcp", "login", "--no-browser", &name]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let launcher = host.resolve_launcher().await;
        let (file, args) = if platform == Platform::Windows {
            // The same rule `execViaCmd` applies: a bare `claude` (where failed) or an
            // extension-less path would be run as a batch command, and a native claude.exe would
            // then receive an extra caret level in a name holding a space or `&`. Refuse instead
            // of guessing which file PATHEXT would have found.
            let planned = assert_resolved_windows_launcher(&launcher).and_then(|()| {
                // A .cmd shim must go through cmd.exe as ONE pre-quoted command line (a name such
                // as `a & b` must stay one argument).
                plan_windows_launch(&launcher, &cli_args, env.get_non_empty("ComSpec"))
            });
            match planned {
                Ok(plan) => (
                    plan.file,
                    PtyArgs {
                        list: plan.args,
                        verbatim_last: plan.verbatim_arguments,
                    },
                ),
                // Not a terminal problem (a '%' in the name, a launcher we cannot find): do not
                // cache it.
                Err(refused) => return AuthenticateResponse::Error(refused.to_string()),
            }
        } else {
            (launcher, PtyArgs::list(cli_args))
        };
        // This spawn does not go through `cli::spawn::start`, so it asks for the same thing: a
        // `cmd.exe` that runs a `.cmd` launcher, in the project, must not look in the project for
        // the `node` the launcher starts.
        let mut env = env;
        if platform == Platform::Windows {
            if let Some((name, value)) = cwd_search_guard(&file, &env) {
                env.set(name, value);
            }
        }

        // The last await is behind us: everything up to the spawn is synchronous. A connection that
        // closed (or a user who cancelled) while the terminal or the launcher was being looked up
        // has nobody left to hear from this run, and no session yet to be killed through, so it
        // must not start at all.
        if lock(&inner.registry).cancelled_launches.contains(key) {
            tracing::info!("mcp login \"{name}\": cancelled before it started");
            return AuthenticateResponse::Error(
                "The sign-in was cancelled before it started.".into(),
            );
        }

        let cwd = working_dir
            .as_deref()
            .filter(|dir| !dir.is_empty())
            .map(resolve_wsl_cwd);
        if let Some(cwd) = &cwd {
            if !is_existing_directory(cwd) {
                // Checked here so a bad project path is not mistaken, by the spawn error, for a
                // terminal that cannot work on this machine.
                return AuthenticateResponse::Error(format!(
                    "The working directory does not exist: {cwd}"
                ));
            }
        }

        let pty = match module.spawn(
            &file,
            args,
            PtySpawnOptions {
                cols: PTY_COLS,
                rows: PTY_ROWS,
                cwd: cwd.clone(),
                env: env
                    .iter()
                    .map(|(name, value)| (name.to_owned(), value.to_owned()))
                    .collect(),
                // The sign-in terminal is read as text, with no emulator behind it: this layer must
                // answer the console's cursor query itself or the program would never start.
                answer_cursor_queries: true,
            },
        ) {
            Ok(pty) => pty,
            Err(reason) => return self.fall_back_to_terminal(&name, reason, platform),
        };

        let session = Arc::new(Session {
            key: key.to_owned(),
            connection_id,
            name: name.clone(),
            working_dir,
            pty: Arc::clone(&pty),
            state: Mutex::new(SessionState {
                state: McpAuthenticationState::Starting,
                raw: String::new(),
                text: String::new(),
                raw_since_submit: String::new(),
                url: None,
                last_error: None,
                on_update,
                timeout_timer: None,
                grace_timer: None,
                listeners: Vec::new(),
            }),
        });
        lock(&inner.registry)
            .sessions
            .insert(key.to_owned(), Arc::clone(&session));
        tracing::info!(
            "mcp login \"{name}\": started (cwd={})",
            cwd.as_deref().unwrap_or("-")
        );
        // The first report goes out before the terminal's own listeners are attached, so no output
        // can be reported ahead of it (output that arrives meanwhile is kept for them).
        {
            let state = session.state();
            session.emit(&state, None, None);
        }
        // Attached without the run's lock held: output the terminal already has is delivered to a
        // new listener at once, and handling it takes that lock.
        let on_data = {
            let (inner, session) = (Arc::clone(inner), Arc::clone(&session));
            pty.on_data(Arc::new(move |chunk: String| {
                inner.handle_data(&session, &chunk)
            }))
        };
        let on_exit = {
            let (inner, session) = (Arc::clone(inner), Arc::clone(&session));
            pty.on_exit(Arc::new(move |code: i32| inner.handle_exit(&session, code)))
        };
        let timer = {
            let (inner, session) = (Arc::clone(inner), Arc::clone(&session));
            // Counted from now, not from the first time the timer's task gets to run.
            let deadline = tokio::time::Instant::now() + inner.timings.timeout;
            inner.runtime.clone().spawn(async move {
                tokio::time::sleep_until(deadline).await;
                inner.handle_timeout(&session);
            })
        };
        {
            let mut state = session.state();
            if state.state.is_finished() {
                // It ended while the listeners were being attached: nothing is left to listen to.
                drop(state);
                on_data.dispose();
                on_exit.dispose();
                timer.abort();
            } else {
                state.listeners = vec![on_data, on_exit];
                state.timeout_timer = Some(timer);
            }
        }
        AuthenticateResponse::Started
    }

    fn fall_back_to_terminal(
        &self,
        name: &str,
        reason: String,
        platform: Platform,
    ) -> AuthenticateResponse {
        lock(&self.inner.registry).pty_unavailable = Some(reason.clone());
        tracing::warn!(%reason, "MCP sign-in terminal unavailable, falling back to the terminal command");
        terminal_required(name, &reason, platform)
    }
}

impl Default for McpLogin {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for McpLogin {
    fn drop(&mut self) {
        // A terminal child is not tied to this process; do not leave one behind.
        self.kill_all();
    }
}

fn terminal_required(name: &str, reason: &str, platform: Platform) -> AuthenticateResponse {
    match terminal_login_command(name, platform) {
        // Never echo the name: it is the thing that cannot be quoted.
        None => AuthenticateResponse::Error(
            "this server's name cannot be put into a terminal command safely, and the app cannot run the sign-in itself here. \
             Run \"claude mcp login\" for it yourself in a terminal, with its name quoted for your shell."
                .into(),
        ),
        Some(command) => AuthenticateResponse::TerminalRequired {
            command,
            reason: reason.to_owned(),
        },
    }
}

impl Inner {
    // --- reading the terminal --------------------------------------------------------------------

    fn handle_data(&self, session: &Arc<Session>, chunk: &str) {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut state = session.state();
            // After a cancel or a timeout the CLI's last words are not news.
            if state.state.is_finished() {
                return;
            }
            state.raw = tail(&format!("{}{chunk}", state.raw), MAX_BUFFER_CHARS);
            state.text = normalize_pty_text(&state.raw);
            match state.state {
                McpAuthenticationState::Starting => detect_authorization_url(session, &mut state),
                McpAuthenticationState::Verifying => {
                    state.raw_since_submit = tail(
                        &format!("{}{chunk}", state.raw_since_submit),
                        MAX_BUFFER_CHARS,
                    );
                    detect_refused_paste(session, &mut state);
                }
                _ => {}
            }
        }));
        if outcome.is_err() {
            // A parsing slip must not take the app down; the timeout still bounds the run.
            tracing::error!(
                "mcp login \"{}\": could not read the CLI output",
                session.name
            );
        }
    }

    // --- ending ----------------------------------------------------------------------------------

    fn handle_exit(&self, session: &Arc<Session>, exit_code: i32) {
        {
            let mut state = session.state();
            // Cancelled or timed out: the user was told then, the exit adds nothing.
            if !state.state.is_finished() {
                let succeeded = exit_code == 0;
                state.state = if succeeded {
                    McpAuthenticationState::Succeeded
                } else {
                    McpAuthenticationState::Failed
                };
                let error = if succeeded {
                    None
                } else {
                    failure_text(&state.text)
                };
                session.emit(&state, error, Some(exit_code));
                tracing::info!(
                    "mcp login \"{}\": {}",
                    session.name,
                    if succeeded {
                        "succeeded".to_owned()
                    } else {
                        format!("failed (exit {exit_code})")
                    }
                );
            }
        }
        self.forget(session);
    }

    fn handle_timeout(self: &Arc<Self>, session: &Arc<Session>) {
        let mut state = session.state();
        if state.state.is_finished() {
            return;
        }
        state.state = McpAuthenticationState::TimedOut;
        session.emit(&state, None, None);
        tracing::info!("mcp login \"{}\": timed out", session.name);
        kill_quietly(session);
        // The exit event normally ends the session; this only guards against one that never
        // comes.
        let (inner, target) = (Arc::clone(self), Arc::clone(session));
        let deadline = tokio::time::Instant::now() + inner.timings.cancel_grace;
        state.grace_timer = Some(self.runtime.spawn(async move {
            tokio::time::sleep_until(deadline).await;
            inner.forget(&target);
        }));
    }

    /// Drop a session: stop its timers and listeners and free its key.
    fn forget(&self, session: &Arc<Session>) {
        let (timers, listeners) = {
            let mut state = session.state();
            let timers = [state.timeout_timer.take(), state.grace_timer.take()];
            (timers, std::mem::take(&mut state.listeners))
        };
        // The grace timer may be the very task that is running this: aborting it is harmless, the
        // task is on its way out.
        for timer in timers.into_iter().flatten() {
            timer.abort();
        }
        for listener in listeners {
            listener.dispose();
        }
        let mut registry = lock(&self.registry);
        if registry
            .sessions
            .get(&session.key)
            .is_some_and(|current| Arc::ptr_eq(current, session))
        {
            registry.sessions.remove(&session.key);
        }
    }
}

fn kill_quietly(session: &Session) {
    session.pty.kill();
}

fn session_key(connection_id: &str, name: &str) -> String {
    format!("{connection_id}\0{name}")
}

// --- reading the terminal text -----------------------------------------------------------------------

/// An OSC 8 hyperlink opener: `ESC ] 8 ; <params> ; <target> (BEL | ESC \)`.
fn osc8_target() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"\x1b\]8;[^;\x07\x1b]*;(https?://[^\x07\x1b]+)(?:\x07|\x1b\\)")
            .expect("a valid pattern")
    })
}

fn refused_paste() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| Regex::new(r"(?i)doesn['’]tlooklikearedirectURL").expect("a valid pattern"))
}

fn refused_paste_line() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)doesn['’]t look like a redirect URL").expect("a valid pattern")
    })
}

fn detect_authorization_url(session: &Session, state: &mut SessionState) {
    let hyperlink = osc8_target()
        .captures(&state.raw)
        .map(|caps| caps[1].to_owned());
    for candidate in [hyperlink, visible_url(&state.text)].into_iter().flatten() {
        if !is_http_url(&candidate) {
            continue;
        }
        state.url = Some(candidate);
        state.state = McpAuthenticationState::AwaitingCallback;
        session.emit(state, None, None);
        return;
    }
}

/// The first URL after the CLI's "Visit this URL" line. Only a URL that is already followed by
/// whitespace counts: the end of the chunk may be the middle of the URL.
fn visible_url(text: &str) -> Option<String> {
    static MARKER: OnceLock<Regex> = OnceLock::new();
    static URL: OnceLock<Regex> = OnceLock::new();
    let marker = MARKER.get_or_init(|| Regex::new(r"(?i)Visit this URL").expect("a valid pattern"));
    let url = URL.get_or_init(|| Regex::new(r"https?://\S+").expect("a valid pattern"));
    let after = &text[marker.find(text)?.start()..];
    let found = url.find(after)?;
    // `\S+(?=\s)`: a match that runs to the end of the text may be cut short.
    (found.end() < after.len()).then(|| found.as_str().to_owned())
}

/// The CLI answers a paste it does not accept with a sentence and asks again, and keeps running.
/// Spaces are dropped before matching because ConPTY may have drawn them as cursor moves.
fn detect_refused_paste(session: &Session, state: &mut SessionState) {
    let since_submit = normalize_pty_text(&state.raw_since_submit);
    let squeezed: String = since_submit
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if !refused_paste().is_match(&squeezed) {
        return;
    }
    let sentence = since_submit
        .split('\n')
        .filter(|line| refused_paste_line().is_match(line))
        .next_back()
        .map(|line| {
            line.trim()
                .chars()
                .take(MAX_REJECTION_CHARS)
                .collect::<String>()
        })
        .filter(|sentence| !sentence.is_empty());
    let error = sentence
        .unwrap_or_else(|| "That doesn't look like a redirect URL for this sign-in.".to_owned());
    state.raw_since_submit.clear();
    state.state = McpAuthenticationState::AwaitingCallback;
    state.last_error = Some(error.clone());
    session.emit(state, Some(error), None);
}

/// Terminal output as plain text: hyperlink and title sequences dropped, `ESC[nC` turned into
/// spaces, cursor positioning into line breaks, every other escape sequence removed. An escape
/// sequence still being received at the end is dropped too.
pub fn normalize_pty_text(raw: &str) -> String {
    struct Patterns {
        osc: Regex,
        incomplete: Regex,
        forward: Regex,
        positioning: Regex,
        csi: Regex,
        short: Regex,
        newline: Regex,
    }
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    let p = PATTERNS.get_or_init(|| Patterns {
        osc: Regex::new(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)").expect("a valid pattern"),
        incomplete: Regex::new(r"\x1b(?:\][^\x07]*|\[[0-9;?]*[ -/]*)?$").expect("a valid pattern"),
        forward: Regex::new(r"\x1b\[([0-9]*)C").expect("a valid pattern"),
        positioning: Regex::new(r"\x1b\[[0-9;]*[HfEFd]").expect("a valid pattern"),
        csi: Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").expect("a valid pattern"),
        short: Regex::new(r"\x1b[()#][0-9A-Za-z]|\x1b[@-Z\\^_=>78]").expect("a valid pattern"),
        newline: Regex::new(r"\r\n?").expect("a valid pattern"),
    });
    let text = p.osc.replace_all(raw, "");
    let text = p.incomplete.replace(&text, "");
    let text = p.forward.replace_all(&text, |caps: &regex::Captures| {
        let count = caps[1]
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .unwrap_or(1);
        " ".repeat(count.min(1_000))
    });
    let text = p.positioning.replace_all(&text, "\n");
    let text = p.csi.replace_all(&text, "");
    let text = p.short.replace_all(&text, "");
    p.newline.replace_all(&text, "\n").into_owned()
}

/// The last lines the CLI printed, with every URL redacted: they may be an echoed paste.
fn failure_text(text: &str) -> Option<String> {
    static URL: OnceLock<Regex> = OnceLock::new();
    let url = URL.get_or_init(|| Regex::new(r"https?://\S+").expect("a valid pattern"));
    let lines: Vec<&str> = text
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let last = &lines[lines.len().saturating_sub(3)..];
    let redacted = url.replace_all(&last.join("\n"), "[url]").into_owned();
    Some(tail(&redacted, MAX_FAILURE_CHARS)).filter(|text| !text.is_empty())
}

// --- small helpers -----------------------------------------------------------------------------------

fn is_http_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

/// `[\x00-\x1f\x7f-\x9f]`
fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// One line of http(s) URL of a size the prompt can take, with no control character: the raw text
/// is what gets typed (parsing would percent-encode one, so it cannot be left to the parse), and a
/// terminal acts on a Ctrl+C, an escape sequence or a line kill.
fn is_pastable_url(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_CALLBACK_URL_LENGTH
        && !value.chars().any(char::is_whitespace)
        && !value.chars().any(is_control)
        && is_http_url(value)
}

fn tail(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        value.to_owned()
    } else {
        value.chars().skip(count - max).collect()
    }
}

fn is_existing_directory(path: &str) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_dir(),
        // Only a path that is certainly not there; anything else (permissions...) is left to the
        // spawn.
        Err(error) => !matches!(
            error.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        ),
    }
}

/// What to type in a terminal when the GUI cannot run the sign-in itself, or `None` when the name
/// cannot be put into a command line safely.
///
/// The command is offered with a Copy button, so a hostile name (config comes from the user's files
/// and from cloned projects, where nothing restricts it to the letters `claude mcp add` takes) must
/// not be able to end its quoting. An ordinary name keeps the plain double-quoted form. Any other
/// name is single-quoted for macOS and Linux, where sh, bash, zsh, fish and pwsh all take the inside
/// of `'...'` literally as long as it holds none of the characters that can end or escape it: `'`
/// everywhere, `\` in fish, and the typographic single quotes PowerShell treats as `'`. No quoting
/// works for both cmd.exe and PowerShell, and a control character cannot be pasted on one line, so
/// those get `None`.
pub fn terminal_login_command(name: &str, platform: Platform) -> Option<String> {
    let portable = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'));
    if portable {
        return Some(format!("claude mcp login \"{name}\""));
    }
    let breaks_single_quotes =
        |c: char| c == '\'' || c == '\\' || ('\u{2018}'..='\u{201b}').contains(&c);
    if platform == Platform::Windows
        || name.chars().any(is_control)
        || name.chars().any(breaks_single_quotes)
    {
        return None;
    }
    Some(format!("claude mcp login '{name}'"))
}

#[cfg(test)]
mod tests;
