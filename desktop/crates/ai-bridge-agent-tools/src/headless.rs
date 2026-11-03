//! `run`: one built-in agent turn from a console. The turn itself is the core's
//! ([`Services::run_headless`]); here are the command line, a [`Host`] with no windows, and the printing.
//!
//! Exit codes: 0 the turn completed, 1 it did not (an error, a stop, a chat another process holds), 2 the
//! command line was wrong.

use ai_bridge_core::credential_store::{platform_store, CredentialStore, FileOnly};
use ai_bridge_core::host::{FileChanged, Host, HostError, HostResult, PickMode, WatchHandle};
use ai_bridge_core::native::headless::{HeadlessError, HeadlessTurn};
use ai_bridge_core::native::simulate::{journal_summary, Simulation};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::settings::legacy_data::import_legacy_data_dir;
use ai_bridge_core::{AppInfo, Envelope, MessageType, Paths, Services};
use async_trait::async_trait;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const USAGE: &str = "usage: ai-bridge-agent-tools run --cwd <dir> [--session <id>] [--json] [--mode ask_before_edit|plan|bypass] [--simulate <script> [--turns <n>] [--simulate-home <dir>]] <prompt>";
const CONNECTION: &str = "headless";
const NO_WINDOWS: &str = "this host has no windows";
/// How long a turn that was asked to stop is given to record that it stopped.
const STOP_PATIENCE: Duration = Duration::from_secs(15);

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub cwd: String,
    pub session: Option<String>,
    pub json: bool,
    pub mode: Option<String>,
    pub prompt: String,
    /// A script of frames and faults that answers every request instead of a provider.
    pub simulate: Option<String>,
    /// How many turns a simulated run sends.
    pub turns: usize,
    /// Where a simulated run keeps its chats. A new folder under the temporary folder otherwise.
    pub simulate_home: Option<String>,
}

/// The command line after `run`.
pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut cwd = None;
    let mut session = None;
    let mut json = false;
    let mut mode = None;
    let mut prompt: Option<String> = None;
    let mut simulate = None;
    let mut turns = None;
    let mut simulate_home = None;
    let mut args = args.iter();
    let mut only_prompt = false;
    while let Some(arg) = args.next() {
        let mut value = |flag: &str| {
            args.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value."))
        };
        match arg.as_str() {
            "--" if !only_prompt => only_prompt = true,
            "--cwd" if !only_prompt => cwd = Some(value("--cwd")?),
            "--session" if !only_prompt => session = Some(value("--session")?),
            "--mode" if !only_prompt => {
                let chosen = value("--mode")?;
                if !matches!(chosen.as_str(), "ask_before_edit" | "plan" | "bypass") {
                    return Err(format!("Unknown mode {chosen}."));
                }
                mode = Some(chosen);
            }
            "--json" if !only_prompt => json = true,
            "--simulate" if !only_prompt => simulate = Some(value("--simulate")?),
            "--simulate-home" if !only_prompt => simulate_home = Some(value("--simulate-home")?),
            "--turns" if !only_prompt => {
                let chosen = value("--turns")?;
                turns = Some(
                    chosen
                        .parse::<usize>()
                        .ok()
                        .filter(|turns| *turns > 0)
                        .ok_or_else(|| format!("--turns needs a positive number, not {chosen}."))?,
                );
            }
            flag if !only_prompt && flag.starts_with("--") => {
                return Err(format!("Unknown option {flag}."));
            }
            text => {
                if prompt.is_some() {
                    return Err("Give the prompt as one argument, in quotes.".into());
                }
                prompt = Some(text.to_owned());
            }
        }
    }
    let cwd = cwd.ok_or("--cwd is required.")?;
    if !std::path::Path::new(&cwd).is_dir() {
        return Err(format!("{cwd} is not a folder."));
    }
    let prompt = prompt
        .filter(|prompt| !prompt.trim().is_empty())
        .ok_or("The prompt is required.")?;
    if simulate.is_none() && (turns.is_some() || simulate_home.is_some()) {
        return Err("--turns and --simulate-home go with --simulate.".into());
    }
    Ok(Options {
        cwd,
        session,
        json,
        mode,
        prompt,
        simulate,
        turns: turns.unwrap_or(1),
        simulate_home,
    })
}

/// The environment of a run with nobody at the screen. What needs a window answers
/// `this host has no windows`. A notification goes to stderr. No file is ever watched, because the watch
/// serves the review window. Keep-awake stays the trait's no-op: the desktop's lives in the app crate,
/// and a machine that sleeps costs a wait, because the turn's recovery goes on after it wakes.
pub struct HeadlessHost {
    store: Arc<dyn CredentialStore>,
}

impl HeadlessHost {
    pub fn new(store: Arc<dyn CredentialStore>) -> Self {
        Self { store }
    }
}

fn no_windows<T>() -> HostResult<T> {
    Err(HostError::Rejected(NO_WINDOWS.into()))
}

#[async_trait]
impl Host for HeadlessHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        no_windows()
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        no_windows()
    }
    async fn close_diff_window(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn watch_file(&self, _: PathBuf, _: FileChanged) -> HostResult<WatchHandle> {
        Ok(WatchHandle::inert())
    }
    async fn open_new_window(&self, _: Option<&str>) -> HostResult<()> {
        no_windows()
    }
    async fn open_session(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        no_windows()
    }
    async fn set_window_title(&self, _: &str, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_settings(&self, _: Option<&str>, _: Option<&str>) -> HostResult<()> {
        no_windows()
    }
    async fn open_terminal(&self, _: &str) -> HostResult<()> {
        no_windows()
    }
    async fn open_devtools(&self, _: Option<&str>) -> HostResult<()> {
        no_windows()
    }
    async fn open_url(&self, _: &str) -> HostResult<()> {
        no_windows()
    }
    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        no_windows()
    }
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        no_windows()
    }
    async fn show_notification(&self, title: &str, body: &str, _: Option<&str>) -> HostResult<()> {
        eprintln!("[notification] {title}: {body}");
        Ok(())
    }
    fn credential_store(&self) -> Arc<dyn CredentialStore> {
        self.store.clone()
    }
}

/// Where the run prints. The real ones are stdout and stderr; tests read theirs back.
pub struct Streams {
    pub out: Box<dyn Write + Send>,
    pub err: Box<dyn Write + Send>,
}

struct Printer {
    json: bool,
    streams: Streams,
    /// The text since the last tool call, which is the turn's answer when it ends.
    answer: String,
}

impl Printer {
    fn engine_event(&mut self, record: &Value) {
        if self.json {
            let _ = writeln!(self.streams.out, "{record}");
            let _ = self.streams.out.flush();
        }
        let event = &record["event"];
        match event["type"].as_str() {
            Some("assistant_message") => {
                self.answer
                    .push_str(event["text"].as_str().unwrap_or_default());
            }
            Some("tool_call") => self.answer.clear(),
            Some("provider_sign_in_needed") => {
                let _ = writeln!(
                    self.streams.err,
                    "waiting: {}",
                    event["message"]
                        .as_str()
                        .unwrap_or("sign in to this provider")
                );
            }
            Some("unattended_decline") => {
                let _ = writeln!(
                    self.streams.err,
                    "declined, nobody here to approve: {} {}",
                    event["name"].as_str().unwrap_or("tool"),
                    event["target"].as_str().unwrap_or_default()
                );
            }
            Some("error") => {
                let _ = writeln!(
                    self.streams.err,
                    "error: {}",
                    event["message"].as_str().unwrap_or("unknown")
                );
            }
            _ => {}
        }
    }
}

struct PrintSink(Arc<Mutex<Printer>>);

impl Sink for PrintSink {
    fn send_to(&self, _: &str, envelope: Envelope) -> Result<(), SinkError> {
        if envelope.kind == MessageType::ENGINE_EVENT.as_str() {
            if let Some(record) = &envelope.payload {
                self.0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .engine_event(record);
            }
        }
        Ok(())
    }
    fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
}

/// [`Options`] run against `paths`, with the credentials of `store`.
pub async fn run_with(
    options: Options,
    paths: Paths,
    store: Arc<dyn CredentialStore>,
    streams: Streams,
) -> i32 {
    let printer = Arc::new(Mutex::new(Printer {
        json: options.json,
        streams,
        answer: String::new(),
    }));
    let say_error = |printer: &Mutex<Printer>, error: &str| {
        let mut printer = printer.lock().unwrap_or_else(|p| p.into_inner());
        let _ = writeln!(printer.streams.err, "{error}");
    };
    let services = Services::new(
        paths,
        Arc::new(HeadlessHost::new(store)),
        Arc::new(PrintSink(printer.clone())),
        AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            client_info: "AI Bridge headless run".into(),
        },
    );
    let simulation = match options
        .simulate
        .as_deref()
        .map(|script| Simulation::load(Path::new(script)))
    {
        Some(Ok(simulation)) => {
            services.native.simulate(simulation.clone());
            Some(simulation)
        }
        Some(Err(error)) => {
            say_error(&printer, &error);
            return 2;
        }
        None => None,
    };
    let resume = options.session.is_some();
    let session = options
        .session
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    {
        let mut printer = printer.lock().unwrap_or_else(|p| p.into_inner());
        let _ = writeln!(printer.streams.err, "session: {session}");
    }
    let mut result = Err(HeadlessError::Failed("No turn ran.".into()));
    for index in 0..options.turns {
        let turn = HeadlessTurn {
            cwd: options.cwd.clone(),
            session: session.clone(),
            resume: resume || index > 0,
            mode: options.mode.clone(),
            prompt: options.prompt.clone(),
        };
        let run = services.run_headless(CONNECTION, turn);
        tokio::pin!(run);
        let (ended, stopped) = tokio::select! {
            result = &mut run => (result, false),
            () = crate::stop::stop_requested() => {
                services.native.stop(&session);
                let ended = tokio::time::timeout(STOP_PATIENCE, &mut run)
                    .await
                    .unwrap_or_else(|_| Err(HeadlessError::Failed("The turn did not stop in time.".into())));
                (ended, true)
            }
        };
        result = ended;
        if stopped {
            break;
        }
        // A simulated turn that fails is part of what is being tried, and the next one goes on.
        if simulation.is_none() || matches!(result, Err(HeadlessError::Usage(_))) {
            break;
        }
    }
    if let Some(simulation) = &simulation {
        // The report only says that the last turn did not end well; the reason goes beside it.
        if let Err(HeadlessError::Usage(error) | HeadlessError::Failed(error)) = &result {
            say_error(&printer, error);
        }
        let journal = services.native.store.read(&options.cwd, &session);
        let completed = matches!(&result, Ok(status) if status == "completed");
        let valid = journal.is_ok();
        let summary = match &journal {
            Ok(records) => journal_summary(records),
            Err(error) => serde_json::json!({"error": error}),
        };
        let report = serde_json::json!({
            "journalValid": valid,
            "lastTurnCompleted": completed,
            "journal": summary,
            "simulation": simulation.report(),
        });
        {
            let mut printer = printer.lock().unwrap_or_else(|p| p.into_inner());
            let _ = writeln!(printer.streams.out, "{report}");
        }
        services.shutdown_all().await;
        if matches!(result, Err(HeadlessError::Usage(_))) {
            return 2;
        }
        return i32::from(!(valid && completed));
    }
    let code = match result {
        Ok(status) if status == "completed" => {
            let mut printer = printer.lock().unwrap_or_else(|p| p.into_inner());
            if !printer.json {
                let answer = std::mem::take(&mut printer.answer);
                let _ = writeln!(printer.streams.out, "{answer}");
            }
            0
        }
        Ok(status) => {
            say_error(&printer, &format!("The turn ended: {status}."));
            1
        }
        Err(HeadlessError::Usage(error)) => {
            say_error(&printer, &error);
            2
        }
        Err(HeadlessError::Failed(error)) => {
            say_error(&printer, &error);
            1
        }
    };
    services.shutdown_all().await;
    {
        let mut printer = printer.lock().unwrap_or_else(|p| p.into_inner());
        let _ = printer.streams.out.flush();
        let _ = printer.streams.err.flush();
    }
    code
}

/// A folder of its own for a simulated run, kept afterwards so its journal can be looked at. One that
/// already holds the user's data is refused: a simulated chat does not belong among their chats.
fn simulation_home(chosen: Option<&str>) -> Result<PathBuf, String> {
    let home = match chosen {
        Some(chosen) => PathBuf::from(chosen),
        None => std::env::temp_dir().join(format!("ai-bridge-simulation-{}", uuid::Uuid::new_v4())),
    };
    let data = Paths::new(&home).data_dir().join("native-provider.json");
    if data.exists() {
        return Err(format!(
            "{} holds real provider settings; give a simulation a folder of its own.",
            home.display()
        ));
    }
    std::fs::create_dir_all(&home)
        .map_err(|_| format!("The folder {} cannot be created.", home.display()))?;
    Ok(home)
}

/// The subcommand: the arguments after `run`.
pub async fn run(args: &[String]) -> i32 {
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return 2;
        }
    };
    let streams = Streams {
        out: Box::new(std::io::stdout()),
        err: Box::new(std::io::stderr()),
    };
    if options.simulate.is_some() {
        let home = match simulation_home(options.simulate_home.as_deref()) {
            Ok(home) => home,
            Err(error) => {
                eprintln!("{error}");
                return 2;
            }
        };
        eprintln!("simulation home: {}", home.display());
        // No credential store and no real data folder: nothing here can reach a real profile.
        return run_with(options, Paths::new(&home), Arc::new(FileOnly), streams).await;
    }
    let Some(paths) = Paths::from_env() else {
        eprintln!("The home folder could not be found.");
        return 1;
    };
    // The same first step as the app: it must come before anything writes the data folder.
    import_legacy_data_dir(paths.home());
    run_with(options, paths, platform_store(), streams).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn the_command_line_is_read_or_refused() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = folder.path().display().to_string();
        let parsed = parse(&args(&[
            "--cwd",
            &cwd,
            "--session",
            "abc",
            "--json",
            "--mode",
            "plan",
            "do it",
        ]))
        .unwrap();
        assert_eq!(
            parsed,
            Options {
                cwd: cwd.clone(),
                session: Some("abc".into()),
                json: true,
                mode: Some("plan".into()),
                prompt: "do it".into(),
                simulate: None,
                turns: 1,
                simulate_home: None,
            }
        );
        // After `--` a prompt may look like a flag.
        let dashed = parse(&args(&["--cwd", &cwd, "--", "--json"])).unwrap();
        assert_eq!(dashed.prompt, "--json");
        assert!(!dashed.json);
        for bad in [
            args(&["do it"]),
            args(&["--cwd", &cwd]),
            args(&["--cwd", &cwd, "   "]),
            args(&["--cwd", &cwd, "one", "two"]),
            args(&["--cwd", &cwd, "--mode", "auto", "x"]),
            args(&["--cwd", &cwd, "--unknown", "x"]),
            args(&["--cwd"]),
            args(&["--cwd", "definitely/not/a/folder", "x"]),
            args(&["--cwd", &cwd, "--turns", "2", "x"]),
            args(&["--cwd", &cwd, "--simulate-home", &cwd, "x"]),
            args(&["--cwd", &cwd, "--simulate", "s", "--turns", "0", "x"]),
        ] {
            assert!(parse(&bad).is_err(), "{bad:?}");
        }
    }

    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);
    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_simulated_run_goes_through_its_script_and_reports_a_valid_journal() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = folder.path().join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        let script = folder.path().join("script.json");
        std::fs::write(
            &script,
            r#"{"repeat":true,"steps":[
                {"reply":"one"},
                {"status":503,"times":7},
                {"reply":"two"},
                {"cut":"half"},
                {"reply":"three"}
            ]}"#,
        )
        .unwrap();
        let options = parse(&args(&[
            "--cwd",
            cwd.to_str().unwrap(),
            "--simulate",
            script.to_str().unwrap(),
            "--turns",
            "5",
            "hello",
        ]))
        .unwrap();
        assert_eq!(options.turns, 5);
        let out = Shared::default();
        let home = folder.path().join("home");
        let code = run_with(
            options,
            Paths::new(&home),
            Arc::new(FileOnly),
            Streams {
                out: Box::new(out.clone()),
                err: Box::new(Shared::default()),
            },
        )
        .await;
        let printed = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
        assert_eq!(code, 0, "{printed}");
        let report: Value = serde_json::from_str(printed.trim()).unwrap();
        assert_eq!(report["journalValid"], true);
        assert_eq!(report["journal"]["turnsCompleted"], 5);
        // The script goes round: the second pass reaches its 503s again in the fifth turn.
        assert_eq!(report["simulation"]["faults"]["status"], 14);
        // The provider file of the run was never written: a script is not a profile.
        assert!(!Paths::new(&home)
            .data_dir()
            .join("native-provider.json")
            .exists());
    }

    /// `--session` asks to go on with a chat; a simulation of one that is not there says so instead
    /// of printing only a report of nothing.
    #[tokio::test]
    async fn a_simulated_run_of_a_missing_chat_says_why() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = folder.path().join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        let script = folder.path().join("script.json");
        std::fs::write(&script, r#"{"steps":[{"reply":"one"}]}"#).unwrap();
        let options = parse(&args(&[
            "--cwd",
            cwd.to_str().unwrap(),
            "--session",
            "not-there",
            "--simulate",
            script.to_str().unwrap(),
            "hello",
        ]))
        .unwrap();
        let (out, err) = (Shared::default(), Shared::default());
        let code = run_with(
            options,
            Paths::new(folder.path().join("home")),
            Arc::new(FileOnly),
            Streams {
                out: Box::new(out.clone()),
                err: Box::new(err.clone()),
            },
        )
        .await;
        let said = String::from_utf8(err.0.lock().unwrap().clone()).unwrap();
        assert_eq!(code, 2, "{said}");
        assert!(
            said.lines().any(|line| !line.starts_with("session:")),
            "{said}"
        );
        let printed = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
        let report: Value = serde_json::from_str(printed.trim()).unwrap();
        assert_eq!(report["lastTurnCompleted"], false);
    }

    #[test]
    fn a_folder_with_real_settings_is_not_a_home_for_a_simulation() {
        let folder = tempfile::tempdir().unwrap();
        let data = Paths::new(folder.path()).data_dir();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("native-provider.json"), "{}").unwrap();
        assert!(simulation_home(folder.path().to_str()).is_err());
    }

    #[tokio::test]
    async fn what_needs_a_window_says_so() {
        let host = HeadlessHost::new(Arc::new(ai_bridge_core::credential_store::FileOnly));
        let error = host.open_url("https://example.invalid").await.unwrap_err();
        assert_eq!(error.to_string(), NO_WINDOWS);
        assert!(host.pick_files(PickMode::Files, false).await.is_err());
        assert!(host.open_session("s", None).await.is_err());
    }
}
