//! `run` and the `aib` command: the built-in agent from a console, with the command line of
//! `claude -p`. The turns themselves are the core's ([`Services::run_headless`], and what the flags ask
//! of them, [`HeadlessPolicy`]); here are the command line, a [`Host`] with no windows, the prompt from
//! the argument and stdin, and the printing.
//!
//! Exit codes: 0 every turn completed, 1 one did not (an error, a stop, `--max-turns`, a chat another
//! process holds), 2 the command line was wrong.

use ai_bridge_core::credential_store::{platform_store, CredentialStore, FileOnly};
use ai_bridge_core::host::{FileChanged, Host, HostError, HostResult, PickMode, WatchHandle};
use ai_bridge_core::native::headless::{
    parse_tool_list, HeadlessError, HeadlessPolicy, HeadlessTurn,
};
use ai_bridge_core::native::simulate::{journal_summary, Simulation};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::{AppInfo, Envelope, MessageType, Paths, Services};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

pub const USAGE: &str = "usage: aib [options] [prompt]
       ai-bridge-agent-tools run [options] [prompt]

AI Bridge's built-in agent from a console, with the same provider settings, chats and history as
the app. The prompt is the argument, the text piped to stdin, or both (the argument first).

  -p, --print                     Accepted for command lines written for claude -p.
  --cwd <dir>                     The project folder. Default: the current folder.
  -c, --continue                  Go on in the built-in chat of the folder written last.
  -r, --resume <id>               Go on in this chat (--session <id> is the same).
  --output-format <format>        text: the answer (default). json: one result object.
                                  stream-json: every event, then the result, one per line.
  --input-format <format>         text (default), or stream-json: one user message per line of
                                  stdin, each a turn of the same chat. Needs stream-json output.
  --permission-mode <mode>        ask_before_edit (default), plan or bypass; Claude Code's default,
                                  acceptEdits, plan and bypassPermissions too. --mode is the same.
  --dangerously-skip-permissions  The same as --permission-mode bypass.
  --allowed-tools <list>          Calls that run without approval, which is otherwise declined:
                                  read_file, Edit, run_command(git diff:*), mcp__<server>.
  --disallowed-tools <list>       Tools the model is not offered. run_command(<words>:*) refuses
                                  the commands that start with those words.
  --max-turns <n>                 At most n model requests in a turn.
  --max-wait <seconds>            A provider that asks to wait longer (a 429's Retry-After) ends
                                  the turn with its words. Default: every wait is sat out.
  --max-time <seconds>            Stop each turn after this long and print how it ended, chat id
                                  included. Default: no limit.
  --append-system-prompt <text>   Text the model reads after its system prompt.
  --no-project-rules              The project's AGENTS.md and CLAUDE.md are not instructions.
  --model <model>                 The chat's model from now on.
  --profile <id or name>          The chat's provider profile from now on.
  -h, --help                      This text.
  -v, --version                   The version.

The chat's id goes to stderr. Exit codes: 0 completed, 1 did not, 2 a wrong command line.
Development only: --simulate <script> [--turns <n>] [--simulate-home <dir>].";

const CONNECTION: &str = "headless";
const NO_WINDOWS: &str = "this host has no windows";
/// How long a turn that was asked to stop is given to record that it stopped.
const STOP_PATIENCE: Duration = Duration::from_secs(15);
/// A line of `--input-format stream-json` is one message; anything larger is not one.
const MAX_INPUT_LINE: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
    StreamJson,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    Text,
    StreamJson,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub cwd: String,
    pub session: Option<String>,
    /// `-c`: the folder's chat written last.
    pub continue_last: bool,
    pub output: OutputFormat,
    pub input: InputFormat,
    pub mode: Option<String>,
    /// The argument. Empty when the prompt comes from stdin alone.
    pub prompt: String,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub policy: HeadlessPolicy,
    /// `--max-time`: each turn is stopped after this long, as Ctrl+C stops it, so its chat and how
    /// it ended are still printed.
    pub max_time: Option<Duration>,
    /// A script of frames and faults that answers every request instead of a provider.
    pub simulate: Option<String>,
    /// How many turns a simulated run sends.
    pub turns: usize,
    /// Where a simulated run keeps its chats. A new folder under the temporary folder otherwise.
    pub simulate_home: Option<String>,
}

/// The built-in mode of a `--permission-mode` value, and whether it is Claude Code's `acceptEdits`,
/// which is `ask_before_edit` with the file tools allowed.
fn mode_of(text: &str) -> Result<(&'static str, bool), String> {
    match text {
        "ask_before_edit" | "default" => Ok(("ask_before_edit", false)),
        "acceptEdits" => Ok(("ask_before_edit", true)),
        "plan" => Ok(("plan", false)),
        "bypass" | "bypassPermissions" => Ok(("bypass", false)),
        _ => Err(format!("Unknown mode {text}.")),
    }
}

/// The command line after `run`, or all of `aib`'s. Nothing is read from stdin here: [`with_stdin`]
/// adds what was piped.
pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut cwd = None;
    let mut session = None;
    let mut continue_last = false;
    let mut output = OutputFormat::Text;
    let mut input = InputFormat::Text;
    let mut mode = None;
    let mut accept_edits = false;
    let mut prompt: Option<String> = None;
    let mut profile = None;
    let mut model = None;
    let mut policy = HeadlessPolicy::default();
    let mut max_time = None;
    let mut simulate = None;
    let mut turns = None;
    let mut simulate_home = None;
    let mut args = args.iter();
    let mut only_prompt = false;
    while let Some(arg) = args.next() {
        if only_prompt || arg == "-" || !arg.starts_with('-') {
            if prompt.is_some() {
                return Err("Give the prompt as one argument, in quotes.".into());
            }
            prompt = Some(arg.to_owned());
            continue;
        }
        // `--flag=value` is the same as `--flag value`.
        let (flag, mut inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_owned())),
            _ => (arg.as_str(), None),
        };
        let mut value = |flag: &str| {
            inline
                .take()
                .or_else(|| args.next().cloned())
                .ok_or_else(|| format!("{flag} needs a value."))
        };
        match flag {
            "--" => only_prompt = true,
            "-p" | "--print" | "--verbose" => {}
            "--cwd" => cwd = Some(value(flag)?),
            "-r" | "--resume" | "--session" => session = Some(value(flag)?),
            "-c" | "--continue" => continue_last = true,
            "--json" => output = OutputFormat::StreamJson,
            "--output-format" => {
                output = match value(flag)?.as_str() {
                    "text" => OutputFormat::Text,
                    "json" => OutputFormat::Json,
                    "stream-json" => OutputFormat::StreamJson,
                    other => return Err(format!("Unknown output format {other}.")),
                }
            }
            "--input-format" => {
                input = match value(flag)?.as_str() {
                    "text" => InputFormat::Text,
                    "stream-json" => InputFormat::StreamJson,
                    other => return Err(format!("Unknown input format {other}.")),
                }
            }
            "--mode" | "--permission-mode" => {
                let (chosen, edits) = mode_of(&value(flag)?)?;
                mode = Some(chosen.to_owned());
                accept_edits = edits;
            }
            "--dangerously-skip-permissions" => {
                mode = Some("bypass".to_owned());
                accept_edits = false;
            }
            "--allowed-tools" | "--allowedTools" => policy
                .allowed_tools
                .extend(parse_tool_list(&value(flag)?, true)?),
            "--disallowed-tools" | "--disallowedTools" => policy
                .disallowed_tools
                .extend(parse_tool_list(&value(flag)?, false)?),
            "--max-turns" => {
                let chosen = value(flag)?;
                policy.max_turns = Some(
                    chosen
                        .parse::<u64>()
                        .ok()
                        .filter(|turns| *turns > 0)
                        .ok_or_else(|| {
                            format!("--max-turns needs a positive number, not {chosen}.")
                        })?,
                );
            }
            "--max-wait" => {
                let chosen = value(flag)?;
                policy.max_wait =
                    Some(chosen.parse::<u64>().map_err(|_| {
                        format!("--max-wait needs a number of seconds, not {chosen}.")
                    })?);
            }
            "--max-time" => {
                let chosen = value(flag)?;
                max_time = Some(Duration::from_secs(
                    chosen
                        .parse::<u64>()
                        .ok()
                        .filter(|seconds| *seconds > 0)
                        .ok_or_else(|| {
                            format!("--max-time needs a positive number of seconds, not {chosen}.")
                        })?,
                ));
            }
            "--append-system-prompt" => {
                let text = value(flag)?;
                if !text.trim().is_empty() {
                    policy.append_system_prompt = Some(text);
                }
            }
            "--no-project-rules" => policy.no_project_rules = true,
            "--model" => model = Some(value(flag)?).filter(|model| !model.trim().is_empty()),
            "--profile" => {
                profile = Some(value(flag)?).filter(|profile| !profile.trim().is_empty())
            }
            "--simulate" => simulate = Some(value(flag)?),
            "--simulate-home" => simulate_home = Some(value(flag)?),
            "--turns" => {
                let chosen = value(flag)?;
                turns = Some(
                    chosen
                        .parse::<usize>()
                        .ok()
                        .filter(|turns| *turns > 0)
                        .ok_or_else(|| format!("--turns needs a positive number, not {chosen}."))?,
                );
            }
            flag => return Err(format!("Unknown option {flag}.")),
        }
        if inline.is_some() {
            return Err(format!("{flag} takes no value."));
        }
    }
    if accept_edits {
        policy
            .allowed_tools
            .extend(parse_tool_list("edit_file, write_file, apply_patch", true)?);
    }
    let cwd = match cwd {
        Some(cwd) => cwd,
        None => std::env::current_dir()
            .map_err(|_| "The current folder cannot be read; give one with --cwd.".to_owned())?
            .display()
            .to_string(),
    };
    if !Path::new(&cwd).is_dir() {
        return Err(format!("{cwd} is not a folder."));
    }
    if session.is_some() && continue_last {
        return Err("Give --continue or --resume, not both.".into());
    }
    if simulate.is_none() && (turns.is_some() || simulate_home.is_some()) {
        return Err("--turns and --simulate-home go with --simulate.".into());
    }
    let prompt = prompt.unwrap_or_default();
    if input == InputFormat::StreamJson {
        if output != OutputFormat::StreamJson {
            return Err("--input-format stream-json needs --output-format stream-json.".into());
        }
        if !prompt.is_empty() || simulate.is_some() {
            return Err(
                "With --input-format stream-json every message comes from stdin: give no prompt and no --simulate."
                    .into(),
            );
        }
    }
    Ok(Options {
        cwd,
        session,
        continue_last,
        output,
        input,
        mode,
        prompt,
        profile,
        model,
        policy,
        max_time,
        simulate,
        turns: turns.unwrap_or(1),
        simulate_home,
    })
}

/// The prompt with what was piped to stdin after it, as `cat log | claude -p "explain"` reads. A
/// prompt is required one way or the other, except when every message comes from stdin.
pub fn with_stdin(mut options: Options, piped: Option<String>) -> Result<Options, String> {
    if options.input == InputFormat::StreamJson {
        return Ok(options);
    }
    if let Some(piped) = piped.filter(|piped| !piped.trim().is_empty()) {
        options.prompt = if options.prompt.trim().is_empty() {
            piped
        } else {
            format!("{}\n\n{piped}", options.prompt)
        };
    }
    if options.prompt.trim().is_empty() {
        return Err("The prompt is required: give it as an argument or pipe it to stdin.".into());
    }
    Ok(options)
}

/// One message of `--input-format stream-json`: Claude Code's user message,
/// `{"type":"user","message":{"role":"user","content":...}}`, whose content is a text or a list of
/// text blocks. Anything else is refused, never guessed at.
pub fn input_message(line: &str) -> Result<String, String> {
    let value: Value =
        serde_json::from_str(line).map_err(|_| "A line of stdin is not JSON.".to_owned())?;
    if value["type"] != "user" || !matches!(value["message"]["role"].as_str(), None | Some("user"))
    {
        return Err(
            r#"A line of stdin must be {"type":"user","message":{"role":"user","content":...}}."#
                .into(),
        );
    }
    let text = match &value["message"]["content"] {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => {
            let mut texts = Vec::new();
            for block in blocks {
                match (block["type"].as_str(), block["text"].as_str()) {
                    (Some("text"), Some(text)) => texts.push(text),
                    _ => return Err("Only text blocks can be sent from stdin.".into()),
                }
            }
            texts.join("\n")
        }
        _ => return Err("A message from stdin has no content.".into()),
    };
    if text.trim().is_empty() {
        return Err("A message from stdin is empty.".into());
    }
    Ok(text)
}

/// The environment of a run with nobody at the screen. What needs a window answers
/// `this host has no windows`. A notification goes to stderr. No file is ever watched, because the watch
/// serves the review window. Keep-awake stays the trait's no-op: the desktop's lives in the app crate,
/// and a machine that sleeps costs a wait, because the turn's recovery goes on after it wakes. The
/// `aib` command is installed by the app's Settings, so this host answers the trait's default.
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

/// Where the run reads and prints. The real ones are stdin, stdout and stderr; tests use their own.
pub struct Streams {
    pub out: Box<dyn Write + Send>,
    pub err: Box<dyn Write + Send>,
    /// The messages of `--input-format stream-json`, one per line.
    pub input: Option<Box<dyn AsyncBufRead + Unpin + Send>>,
}

struct Printer {
    output: OutputFormat,
    out: Box<dyn Write + Send>,
    err: Box<dyn Write + Send>,
}

impl Printer {
    fn line(&mut self, value: &Value) {
        let _ = writeln!(self.out, "{value}");
        let _ = self.out.flush();
    }

    fn say(&mut self, text: &str) {
        let _ = writeln!(self.err, "{text}");
    }

    fn engine_event(&mut self, record: &Value) {
        if self.output == OutputFormat::StreamJson {
            self.line(record);
        }
        let event = &record["event"];
        let text = |key: &str, fallback: &str| event[key].as_str().unwrap_or(fallback).to_owned();
        match event["type"].as_str() {
            Some("provider_sign_in_needed") => {
                self.say(&format!(
                    "waiting: {}",
                    text("message", "sign in to this provider")
                ));
            }
            Some("unattended_decline") => {
                self.say(&format!(
                    "declined, nobody here to approve: {} {}",
                    text("name", "tool"),
                    text("target", "")
                ));
            }
            Some("hook_notice") => self.say(&format!("notice: {}", text("message", ""))),
            Some("turn_budget_exhausted") => self.say(&format!("stopped: {}", text("message", ""))),
            Some("error") => self.say(&format!("error: {}", text("message", "unknown"))),
            _ => {}
        }
    }
}

fn lock(printer: &Mutex<Printer>) -> std::sync::MutexGuard<'_, Printer> {
    printer.lock().unwrap_or_else(|p| p.into_inner())
}

struct PrintSink(Arc<Mutex<Printer>>);

impl Sink for PrintSink {
    fn send_to(&self, _: &str, envelope: Envelope) -> Result<(), SinkError> {
        if envelope.kind == MessageType::ENGINE_EVENT.as_str() {
            if let Some(record) = &envelope.payload {
                lock(&self.0).engine_event(record);
            }
        }
        Ok(())
    }
    fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
}

/// The result object of one turn: the core's summary of it, with the chat and the time it took. A
/// turn that could not run has the reason as its error.
fn result_object(session: &str, outcome: &Result<Value, HeadlessError>, started: Instant) -> Value {
    let mut result = match outcome {
        Ok(summary) => summary.clone(),
        Err(HeadlessError::Usage(error) | HeadlessError::Failed(error)) => {
            json!({"status":"error","isError":true,"result":"","error":error,"declined":[],"usage":{}})
        }
    };
    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut object = json!({"type":"result","sessionId":session});
    if let (Some(object), Some(summary)) = (object.as_object_mut(), result.as_object_mut()) {
        object.append(summary);
    }
    object["durationMs"] = json!(elapsed);
    object
}

/// How a turn ended, as an exit code: 0 completed, 1 not, 2 a usage error.
fn code_of(outcome: &Result<Value, HeadlessError>) -> i32 {
    match outcome {
        Ok(summary) if summary["status"] == "completed" => 0,
        Ok(_) | Err(HeadlessError::Failed(_)) => 1,
        Err(HeadlessError::Usage(_)) => 2,
    }
}

/// The next prompt: the argument once, or the next message on stdin. `None` when there are no more.
async fn next_prompt(
    options: &Options,
    input: &mut Option<Box<dyn AsyncBufRead + Unpin + Send>>,
    index: usize,
) -> Option<Result<String, String>> {
    if options.input == InputFormat::Text {
        return (index < options.turns).then(|| Ok(options.prompt.clone()));
    }
    let input = input.as_mut()?;
    loop {
        let mut line = String::new();
        match input.read_line(&mut line).await {
            Ok(0) => return None,
            Ok(_) if line.len() > MAX_INPUT_LINE => {
                return Some(Err("A line of stdin is too long.".into()))
            }
            Ok(_) if line.trim().is_empty() => continue,
            Ok(_) => return Some(input_message(line.trim())),
            Err(_) => return Some(Err("stdin could not be read.".into())),
        }
    }
}

/// [`Options`] run against `paths`, with the credentials of `store`.
pub async fn run_with(
    options: Options,
    paths: Paths,
    store: Arc<dyn CredentialStore>,
    streams: Streams,
) -> i32 {
    let Streams { out, err, input } = streams;
    let mut input = input;
    let printer = Arc::new(Mutex::new(Printer {
        output: options.output,
        out,
        err,
    }));
    let say = |text: &str| lock(&printer).say(text);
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
            say(&error);
            return 2;
        }
        None => None,
    };
    let (session, resume) = match (&options.session, options.continue_last) {
        (Some(session), _) => (session.clone(), true),
        (None, true) => match services.latest_native_chat(&options.cwd) {
            Ok(Some(session)) => (session, true),
            Ok(None) => {
                say("This folder has no built-in chat to continue.");
                services.shutdown_all().await;
                return 2;
            }
            Err(error) => {
                say(&error);
                services.shutdown_all().await;
                return 1;
            }
        },
        (None, false) => (uuid::Uuid::new_v4().to_string(), false),
    };
    say(&format!("session: {session}"));
    let mut outcome: Result<Value, HeadlessError> =
        Err(HeadlessError::Failed("No turn ran.".into()));
    let mut code = 0;
    let mut index = 0;
    while let Some(prompt) = next_prompt(&options, &mut input, index).await {
        let prompt = match prompt {
            Ok(prompt) => prompt,
            Err(error) => {
                outcome = Err(HeadlessError::Usage(error));
                code = 2;
                if options.output != OutputFormat::Text {
                    lock(&printer).line(&result_object(&session, &outcome, Instant::now()));
                }
                break;
            }
        };
        let started = Instant::now();
        // The model choice is the chat's from the first turn on; saying it again journals it again.
        let first = index == 0;
        let turn = HeadlessTurn {
            cwd: options.cwd.clone(),
            session: session.clone(),
            resume: resume || !first,
            mode: options.mode.clone(),
            prompt,
            profile: options.profile.clone().filter(|_| first),
            model: options.model.clone().filter(|_| first),
            policy: options.policy.clone(),
        };
        index += 1;
        let run = services.run_headless(CONNECTION, turn);
        tokio::pin!(run);
        let out_of_time = async {
            match options.max_time {
                Some(limit) => tokio::time::sleep(limit).await,
                None => std::future::pending().await,
            }
        };
        let (ended, stopped) = tokio::select! {
            result = &mut run => (result, false),
            // The turn is stopped, not the process: its chat and how it ended are printed as
            // always, and the next message from stdin still goes on.
            () = out_of_time => {
                say(&format!(
                    "The turn ran for {} seconds, the most --max-time allows, and is stopped.",
                    options.max_time.map_or(0, |limit| limit.as_secs())
                ));
                services.native.stop(&session);
                let ended = tokio::time::timeout(STOP_PATIENCE, &mut run)
                    .await
                    .unwrap_or_else(|_| Err(HeadlessError::Failed("The turn did not stop in time.".into())));
                (ended, false)
            }
            () = crate::stop::stop_requested() => {
                services.native.stop(&session);
                let ended = tokio::time::timeout(STOP_PATIENCE, &mut run)
                    .await
                    .unwrap_or_else(|_| Err(HeadlessError::Failed("The turn did not stop in time.".into())));
                (ended, true)
            }
        };
        outcome = ended;
        if simulation.is_none() {
            code = code.max(code_of(&outcome));
            if options.output == OutputFormat::StreamJson {
                lock(&printer).line(&result_object(&session, &outcome, started));
            }
            if let Err(HeadlessError::Usage(error) | HeadlessError::Failed(error)) = &outcome {
                say(error);
            } else if let Ok(summary) = &outcome {
                if summary["status"] != "completed" {
                    say(&format!(
                        "The turn ended: {}.",
                        summary["status"].as_str().unwrap_or("unknown")
                    ));
                }
            }
            if options.output == OutputFormat::Json {
                lock(&printer).line(&result_object(&session, &outcome, started));
            }
        }
        if stopped || matches!(outcome, Err(HeadlessError::Usage(_))) {
            break;
        }
        // A simulated turn that fails is part of what is being tried, and the next one goes on, as
        // the next message from stdin does. One argument is one turn and ends here.
        if simulation.is_none() && options.input == InputFormat::Text {
            break;
        }
    }
    if let Some(simulation) = &simulation {
        // The report only says that the last turn did not end well; the reason goes beside it.
        if let Err(HeadlessError::Usage(error) | HeadlessError::Failed(error)) = &outcome {
            say(error);
        }
        let journal = services.native.store.read(&options.cwd, &session);
        let completed = matches!(&outcome, Ok(summary) if summary["status"] == "completed");
        let valid = journal.is_ok();
        let summary = match &journal {
            Ok(records) => journal_summary(records),
            Err(error) => json!({"error": error}),
        };
        let report = json!({
            "journalValid": valid,
            "lastTurnCompleted": completed,
            "journal": summary,
            "simulation": simulation.report(),
        });
        lock(&printer).line(&report);
        services.shutdown_all().await;
        if matches!(outcome, Err(HeadlessError::Usage(_))) {
            return 2;
        }
        return i32::from(!(valid && completed));
    }
    if options.output == OutputFormat::Text {
        if let Ok(summary) = &outcome {
            if summary["status"] == "completed" {
                let answer = plain_text(summary["result"].as_str().unwrap_or(""));
                let mut printer = lock(&printer);
                let _ = writeln!(printer.out, "{answer}");
            }
        }
    }
    services.shutdown_all().await;
    {
        let mut printer = lock(&printer);
        let _ = printer.out.flush();
        let _ = printer.err.flush();
    }
    code
}

/// The answer as text output prints it. A web search citation (`turn7search0`, written out or as
/// the private-use character, alone or grouped) names a source only the app can show, so the console
/// drops the anchors and the other markers and keeps the words; JSON output keeps the answer as written.
fn plain_text(answer: &str) -> String {
    static MARKERS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let markers = MARKERS.get_or_init(|| {
        regex::Regex::new(
            r"(?:\\u[eE]202|\x{E202})turn\d+(?:search|image|news|video|ref|file)\d+|\\u[eE]20[0-6]|[\x{E200}-\x{E206}]",
        )
        .expect("the marker pattern is valid")
    });
    markers.replace_all(answer, "").into_owned()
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

/// What was piped to stdin, read to its end. Nothing when stdin is a terminal: then the user is there
/// to type, and the prompt is the argument. A program that starts this one with a pipe it never closes
/// must give it an empty stdin instead.
fn piped_stdin() -> Result<Option<String>, String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    stdin
        .read_to_end(&mut bytes)
        .map_err(|_| "stdin could not be read.".to_owned())?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The subcommand: the arguments after `run`, or all of `aib`'s.
pub async fn run(args: &[String]) -> i32 {
    let before_prompt = args.iter().take_while(|arg| *arg != "--");
    for arg in before_prompt {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return 0;
            }
            "-v" | "--version" => {
                println!("{} (AI Bridge)", env!("CARGO_PKG_VERSION"));
                return 0;
            }
            _ => {}
        }
    }
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return 2;
        }
    };
    let input: Option<Box<dyn AsyncBufRead + Unpin + Send>> =
        if options.input == InputFormat::StreamJson {
            Some(Box::new(tokio::io::BufReader::new(tokio::io::stdin())))
        } else {
            None
        };
    let options = if options.input == InputFormat::Text {
        match piped_stdin().and_then(|piped| with_stdin(options, piped)) {
            Ok(options) => options,
            Err(error) => {
                eprintln!("{error}\n{USAGE}");
                return 2;
            }
        }
    } else {
        options
    };
    let streams = Streams {
        out: Box::new(std::io::stdout()),
        err: Box::new(std::io::stderr()),
        input,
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
    run_with(options, paths, platform_store(), streams).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_output_drops_web_search_citation_markers() {
        let answer = "Rust 1.90 is out\\ue202turn7search0. Both\u{E200}\u{E202}turn7news1\\uE202turn7search2\u{E201} \\ue203agree\\ue204.";
        assert_eq!(plain_text(answer), "Rust 1.90 is out. Both agree.");
        assert_eq!(plain_text("C:\\users\\ex"), "C:\\users\\ex");
    }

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
                continue_last: false,
                output: OutputFormat::StreamJson,
                input: InputFormat::Text,
                mode: Some("plan".into()),
                prompt: "do it".into(),
                profile: None,
                model: None,
                policy: HeadlessPolicy::default(),
                max_time: None,
                simulate: None,
                turns: 1,
                simulate_home: None,
            }
        );
        let timed = parse(&args(&["--cwd", &cwd, "--max-time", "90", "x"])).unwrap();
        assert_eq!(timed.max_time, Some(Duration::from_secs(90)));
        // After `--` a prompt may look like a flag.
        let dashed = parse(&args(&["--cwd", &cwd, "--", "--json"])).unwrap();
        assert_eq!(dashed.prompt, "--json");
        assert_eq!(dashed.output, OutputFormat::Text);
        for bad in [
            args(&["--cwd", &cwd, "one", "two"]),
            args(&["--cwd", &cwd, "--mode", "auto", "x"]),
            args(&["--cwd", &cwd, "--unknown", "x"]),
            args(&["--cwd"]),
            args(&["--cwd", "definitely/not/a/folder", "x"]),
            args(&["--cwd", &cwd, "--turns", "2", "x"]),
            args(&["--cwd", &cwd, "--simulate-home", &cwd, "x"]),
            args(&["--cwd", &cwd, "--simulate", "s", "--turns", "0", "x"]),
            args(&["--cwd", &cwd, "-c", "-r", "abc", "x"]),
            args(&["--cwd", &cwd, "--output-format", "yaml", "x"]),
            args(&["--cwd", &cwd, "--max-turns", "0", "x"]),
            args(&["--cwd", &cwd, "--max-wait", "a minute", "x"]),
            args(&["--cwd", &cwd, "--max-wait", "-5", "x"]),
            args(&["--cwd", &cwd, "--max-time", "0", "x"]),
            args(&["--cwd", &cwd, "--max-time", "half an hour", "x"]),
            args(&["--cwd", &cwd, "--allowed-tools", "read_file(x)", "x"]),
            args(&["--cwd", &cwd, "--input-format", "stream-json"]),
            args(&[
                "--cwd",
                &cwd,
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "x",
            ]),
            args(&["--cwd", &cwd, "--continue=yes", "x"]),
        ] {
            assert!(parse(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn claude_flags_read_the_same_here() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = folder.path().display().to_string();
        let parsed = parse(&args(&[
            "-p",
            "--cwd",
            &cwd,
            "-c",
            "--output-format=json",
            "--permission-mode",
            "acceptEdits",
            "--allowedTools",
            "Bash(git diff:*) Read",
            "--disallowed-tools",
            "web_fetch",
            "--max-turns",
            "4",
            "--max-wait=60",
            "--append-system-prompt",
            "Answer in Turkish.",
            "--no-project-rules",
            "--model",
            "glm-5.3-flash",
            "--profile",
            "Work",
            "--verbose",
            "explain",
        ]))
        .unwrap();
        assert!(parsed.continue_last);
        assert_eq!(parsed.output, OutputFormat::Json);
        assert_eq!(parsed.mode.as_deref(), Some("ask_before_edit"));
        let allowed: Vec<_> = parsed
            .policy
            .allowed_tools
            .iter()
            .map(|pattern| pattern.text.as_str())
            .collect();
        assert_eq!(
            allowed,
            vec![
                "Bash(git diff:*)",
                "Read",
                "edit_file",
                "write_file",
                "apply_patch"
            ]
        );
        assert_eq!(parsed.policy.disallowed_tools[0].text, "web_fetch");
        assert_eq!(parsed.policy.max_turns, Some(4));
        assert_eq!(parsed.policy.max_wait, Some(60));
        assert!(parsed.policy.no_project_rules);
        assert_eq!(
            parsed.policy.append_system_prompt.as_deref(),
            Some("Answer in Turkish.")
        );
        assert_eq!(parsed.model.as_deref(), Some("glm-5.3-flash"));
        assert_eq!(parsed.profile.as_deref(), Some("Work"));
        assert_eq!(parsed.prompt, "explain");
        let bypass = parse(&args(&[
            "--cwd",
            &cwd,
            "--dangerously-skip-permissions",
            "x",
        ]))
        .unwrap();
        assert_eq!(bypass.mode.as_deref(), Some("bypass"));
        let claude_bypass = parse(&args(&[
            "--cwd",
            &cwd,
            "--permission-mode",
            "bypassPermissions",
            "x",
        ]))
        .unwrap();
        assert_eq!(claude_bypass.mode.as_deref(), Some("bypass"));
        // With no --cwd the folder is the current one.
        let here = parse(&args(&["x"])).unwrap();
        assert_eq!(
            here.cwd,
            std::env::current_dir().unwrap().display().to_string()
        );
    }

    #[test]
    fn the_prompt_comes_from_the_argument_stdin_or_both() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = folder.path().display().to_string();
        let both = with_stdin(
            parse(&args(&["--cwd", &cwd, "explain this"])).unwrap(),
            Some("error: x\n".into()),
        )
        .unwrap();
        assert_eq!(both.prompt, "explain this\n\nerror: x\n");
        let piped = with_stdin(
            parse(&args(&["--cwd", &cwd])).unwrap(),
            Some("only stdin".into()),
        )
        .unwrap();
        assert_eq!(piped.prompt, "only stdin");
        let argument = with_stdin(
            parse(&args(&["--cwd", &cwd, "x"])).unwrap(),
            Some("  ".into()),
        )
        .unwrap();
        assert_eq!(argument.prompt, "x");
        assert!(with_stdin(parse(&args(&["--cwd", &cwd])).unwrap(), None).is_err());
        let streamed = parse(&args(&[
            "--cwd",
            &cwd,
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
        ]))
        .unwrap();
        assert!(with_stdin(streamed, None).is_ok());
    }

    #[test]
    fn a_message_from_stdin_is_claudes_user_message_or_refused() {
        assert_eq!(
            input_message(r#"{"type":"user","message":{"role":"user","content":"hello"}}"#)
                .unwrap(),
            "hello"
        );
        assert_eq!(
            input_message(
                r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}}"#
            )
            .unwrap(),
            "a\nb"
        );
        for bad in [
            "not json",
            r#"{"type":"assistant","message":{"content":"x"}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"image"}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":"  "}}"#,
            r#"{"type":"user","message":{}}"#,
        ] {
            assert!(input_message(bad).is_err(), "{bad}");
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
                input: None,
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
                input: None,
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
