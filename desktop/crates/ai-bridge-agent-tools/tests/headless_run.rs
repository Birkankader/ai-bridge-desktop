//! `ai-bridge-agent-tools run`, end to end: a loopback gateway, a temporary home, real tools. No
//! provider and no stored credential is touched: the turns use a file store and a made-up key.

use ai_bridge_agent_tools::headless::{parse, run_with, HeadlessHost, Streams};
use ai_bridge_core::credential_store::FileOnly;
use ai_bridge_core::native::store::Store;
use ai_bridge_core::{AppInfo, Paths, Services};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const BINARY: &str = env!("CARGO_BIN_EXE_ai-bridge-agent-tools");

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);
impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

fn sse(frames: &[Value]) -> String {
    let mut body: String = frames.iter().map(|f| format!("data: {f}\n\n")).collect();
    body.push_str("data: [DONE]\n\n");
    body
}
fn answer(text: &str) -> String {
    sse(&[json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":"stop"}]})])
}
fn write_file_call() -> String {
    sse(&[
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call","type":"function","function":{"name":"write_file","arguments":"{\"path\":\"made.txt\",\"content\":\"written\"}"}}]},"finish_reason":"tool_calls"}]}),
    ])
}

async fn read_request(socket: &mut TcpStream) -> (String, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
        if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .map_or(0, |value| value.trim().parse().unwrap());
            if bytes.len() >= end + 4 + length {
                return (head, bytes[end + 4..].to_vec());
            }
        }
    }
}

/// Answers each chat request with the next body, and keeps what it was sent. Anything else is not there:
/// a build that is not a test asks for the model list too.
async fn gateway(replies: Vec<String>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = seen.clone();
    tokio::spawn(async move {
        let mut replies = replies.into_iter();
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (head, body) = read_request(&mut socket).await;
            if !head.starts_with("post /v1/chat/completions") {
                let refused = "HTTP/1.1 404 Not Found
Content-Length: 0
Connection: close

";
                socket.write_all(refused.as_bytes()).await.unwrap();
                continue;
            }
            seen.lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap());
            let reply = replies.next().expect("a request after the last reply");
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len());
            socket.write_all(head.as_bytes()).await.unwrap();
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (endpoint, requests)
}

struct Rig {
    home: tempfile::TempDir,
    project: tempfile::TempDir,
}
impl Rig {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
            project: tempfile::tempdir().unwrap(),
        }
    }
    fn paths(&self) -> Paths {
        Paths::new(self.home.path())
    }
    fn cwd(&self) -> String {
        std::fs::canonicalize(self.project.path())
            .unwrap()
            .display()
            .to_string()
    }
    /// The provider of this run, saved by a process that has ended, the way the app's Settings did it.
    async fn configure(&self, endpoint: &str) {
        // A build that is not a test also asks the provider for a chat title; these replies are scripted.
        let data = self.home.path().join(".ai-bridge");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("settings.js"),
            "export default { generateChatTitles: false };
",
        )
        .unwrap();
        let services = Services::new(
            self.paths(),
            Arc::new(HeadlessHost::new(Arc::new(FileOnly))),
            Arc::new(NoSink),
            AppInfo {
                version: "0".into(),
                client_info: "test".into(),
            },
        );
        services
            .native
            .config
            .update(
                &json!({"endpoint":endpoint,"model":"glm-5.3-flash","apiKey":"mock-headless-key"}),
            )
            .unwrap();
        services.shutdown_all().await;
    }
    async fn run(&self, extra: &[&str], prompt: &str) -> (i32, String, String) {
        let mut args: Vec<&str> = extra.to_vec();
        args.push(prompt);
        self.run_with_input(&args, None).await
    }
    /// A run whose messages come from stdin, one per line (`--input-format stream-json`).
    async fn run_streamed(&self, lines: &[Value]) -> (i32, String, String) {
        let text: String = lines
            .iter()
            .map(|line| {
                format!(
                    "{line}
"
                )
            })
            .collect();
        self.run_with_input(
            &[
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
            ],
            Some(text),
        )
        .await
    }
    async fn run_with_input(&self, extra: &[&str], input: Option<String>) -> (i32, String, String) {
        let cwd = self.cwd();
        let mut args: Vec<String> = vec!["--cwd".into(), cwd];
        args.extend(extra.iter().map(|arg| (*arg).to_owned()));
        let (out, err) = (Captured::default(), Captured::default());
        let input = input.map(|text| {
            Box::new(tokio::io::BufReader::new(std::io::Cursor::new(
                text.into_bytes(),
            ))) as Box<dyn tokio::io::AsyncBufRead + Unpin + Send>
        });
        let run = run_with(
            parse(&args).unwrap(),
            self.paths(),
            Arc::new(FileOnly),
            Streams {
                out: Box::new(out.clone()),
                err: Box::new(err.clone()),
                input,
            },
        );
        let code = tokio::time::timeout(std::time::Duration::from_secs(60), run)
            .await
            .unwrap_or_else(|_| panic!("the run did not end: {} {}", out.text(), err.text()));
        (code, out.text(), err.text())
    }
    fn records(&self, err: &str) -> Vec<Value> {
        let session = err
            .lines()
            .find_map(|line| line.strip_prefix("session: "))
            .unwrap();
        Store::new(&self.paths())
            .read(&self.cwd(), session)
            .unwrap()
    }
    fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.project.path().join(name)).ok()
    }
}

struct NoSink;
impl ai_bridge_core::Sink for NoSink {
    fn send_to(
        &self,
        _: &str,
        _: ai_bridge_core::Envelope,
    ) -> Result<(), ai_bridge_core::SinkError> {
        Ok(())
    }
    fn broadcast(&self, _: ai_bridge_core::Envelope) -> Result<(), ai_bridge_core::SinkError> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_needs_approval_is_declined_and_recorded_and_the_run_still_ends() {
    let rig = Rig::new();
    let (endpoint, requests) =
        gateway(vec![write_file_call(), answer("I could not write it.")]).await;
    rig.configure(&endpoint).await;
    let (code, out, err) = rig.run(&[], "make the file").await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "I could not write it.");
    assert!(
        err.contains("declined, nobody here to approve: write_file"),
        "{err}"
    );
    assert_eq!(rig.file("made.txt"), None);
    let told = requests.lock().unwrap()[1].to_string();
    assert!(told.contains("headless run"), "{told}");
    let records = rig.records(&err);
    let decline = records
        .iter()
        .find(|record| record["event"]["type"] == "unattended_decline")
        .unwrap();
    assert_eq!(decline["event"]["name"], "write_file");
    let started = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap();
    assert_eq!(started["event"]["origin"], "headless");
}

#[tokio::test(flavor = "multi_thread")]
async fn bypass_runs_the_tool_and_json_prints_every_event_on_its_own_line() {
    let rig = Rig::new();
    let (endpoint, _) = gateway(vec![write_file_call(), answer("Done.")]).await;
    rig.configure(&endpoint).await;
    let (code, out, err) = rig
        .run(&["--mode", "bypass", "--json"], "make the file")
        .await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(rig.file("made.txt").as_deref(), Some("written"));
    let lines: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let kinds: Vec<_> = lines
        .iter()
        .filter_map(|line| line["event"]["type"].as_str())
        .collect();
    assert!(
        kinds.contains(&"turn_started") && kinds.contains(&"tool_call"),
        "{kinds:?}"
    );
    assert_eq!(*kinds.last().unwrap(), "turn_ended");
    // The result object comes last, after every event of the turn.
    let result = lines.last().unwrap();
    assert_eq!(result["type"], "result");
    assert_eq!(result["status"], "completed");
    assert_eq!(result["result"], "Done.");
    assert!(!err.contains("declined"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_run_goes_on_in_the_same_chat_and_an_unknown_chat_is_a_usage_error() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![answer("First."), answer("Second.")]).await;
    rig.configure(&endpoint).await;
    let (code, _, err) = rig.run(&[], "one").await;
    assert_eq!(code, 0, "{err}");
    let session = err
        .lines()
        .find_map(|line| line.strip_prefix("session: "))
        .unwrap()
        .to_owned();
    let (code, out, err) = rig.run(&["--session", &session], "two").await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "Second.");
    assert!(requests.lock().unwrap()[1].to_string().contains("First."));
    let (code, _, err) = rig.run(&["--session", "not-a-chat-here"], "x").await;
    assert_eq!(code, 2, "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_provider_ends_in_an_error_and_leaves_no_empty_chat() {
    let rig = Rig::new();
    let (code, out, err) = rig.run(&[], "hello").await;
    assert_eq!(code, 1, "{err}");
    assert!(out.is_empty());
    let sessions = rig.home.path().join(".ai-bridge").join("native-sessions");
    let chats: Vec<_> = std::fs::read_dir(&sessions)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|project| {
            std::fs::read_dir(project.path())
                .into_iter()
                .flatten()
                .flatten()
        })
        .collect();
    assert!(chats.is_empty(), "{chats:?}");
}

fn binary(home: &Path) -> Command {
    let mut command = Command::new(BINARY);
    command.env("HOME", home).env("USERPROFILE", home);
    command
}

#[test]
fn a_wrong_command_line_exits_with_2() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        vec!["run"],
        vec!["run", "--cwd", "definitely/not/a/folder", "x"],
        vec!["run", "--mode", "yolo", "x"],
    ] {
        let output = binary(home.path()).args(&args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage:"));
        assert!(output.stdout.is_empty());
    }
}

/// The lock is between processes: this test process holds the chat, as the app does during a turn. No
/// key is read: the run stops at the lock, before it asks for a provider.
#[test]
fn a_chat_another_process_holds_is_refused_and_not_touched() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let cwd = std::fs::canonicalize(project.path())
        .unwrap()
        .display()
        .to_string();
    let store = Store::new(&Paths::new(home.path()));
    let directory = store.directory(&cwd, "held").unwrap();
    std::fs::create_dir_all(&directory).unwrap();
    let journal = directory.join("journal.jsonl");
    let line = json!({"schemaVersion":1,"runtimeId":"native","sessionId":"held","runId":"r","seq":1,"timestamp":"2026-11-03T00:00:00Z","event":{"type":"session_started"}});
    std::fs::write(&journal, format!("{line}\n")).unwrap();
    let before = std::fs::read(&journal).unwrap();
    let hold = store.hold(&cwd, "held").unwrap();
    let output = binary(home.path())
        .args(["run", "--cwd", &cwd, "--session", "held", "hello"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("Another AI Bridge process"), "{err}");
    assert_eq!(std::fs::read(&journal).unwrap(), before);
    drop(hold);
}

fn offered(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned))
        .collect()
}

fn told(request: &Value) -> String {
    request["messages"].to_string()
}

fn session_of(said: &str) -> String {
    said.lines()
        .find_map(|line| line.strip_prefix("session: "))
        .unwrap()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn json_prints_one_result_object_with_the_chat_and_what_it_cost() {
    let rig = Rig::new();
    let (endpoint, _) = gateway(vec![answer("All good.")]).await;
    rig.configure(&endpoint).await;
    let (code, out, err) = rig.run(&["-p", "--output-format", "json"], "hello").await;
    assert_eq!(code, 0, "{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 1, "{out}");
    let result: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(result["type"], "result");
    assert_eq!(result["status"], "completed");
    assert_eq!(result["isError"], false);
    assert_eq!(result["result"], "All good.");
    assert_eq!(result["sessionId"], session_of(&err));
    assert!(result["durationMs"].is_u64());
    assert!(result["usage"].is_object());
    assert_eq!(result["declined"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn continue_goes_on_in_the_chat_written_last() {
    let rig = Rig::new();
    let (endpoint, requests) =
        gateway(vec![answer("First."), answer("Second."), answer("Third.")]).await;
    rig.configure(&endpoint).await;
    let (code, _, first) = rig.run(&[], "one").await;
    assert_eq!(code, 0, "{first}");
    let (code, _, second) = rig.run(&[], "two").await;
    assert_eq!(code, 0, "{second}");
    let (code, out, third) = rig.run(&["-c"], "three").await;
    assert_eq!(code, 0, "{third}");
    assert_eq!(out.trim(), "Third.");
    assert_eq!(session_of(&third), session_of(&second));
    assert_ne!(session_of(&second), session_of(&first));
    let last = told(&requests.lock().unwrap()[2]);
    assert!(
        last.contains("Second.") && !last.contains("First."),
        "{last}"
    );
    // A folder with no chat has nothing to continue.
    let empty = Rig::new();
    empty.configure(&endpoint).await;
    let (code, _, err) = empty.run(&["--continue"], "x").await;
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("no built-in chat"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_allowed_tool_runs_without_a_card_and_says_why() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![write_file_call(), answer("Written.")]).await;
    rig.configure(&endpoint).await;
    let (code, out, err) = rig
        .run(&["--allowed-tools", "write_file,Read"], "make the file")
        .await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "Written.");
    assert_eq!(rig.file("made.txt").as_deref(), Some("written"));
    assert!(!err.contains("declined"), "{err}");
    // The model is told up front which calls go through.
    let first = told(&requests.lock().unwrap()[0]);
    assert!(
        first.contains("run without approval: write_file, Read"),
        "{first}"
    );
    let records = rig.records(&err);
    let granted = records
        .iter()
        .find(|record| record["event"]["type"] == "permission_granted")
        .unwrap();
    assert_eq!(granted["event"]["scope"], "commandLine");
    assert_eq!(granted["event"]["rule"], "write_file");
    let started = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap();
    assert_eq!(
        started["event"]["commandLine"],
        json!({"allowedTools":["write_file","Read"]})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_edits_allows_the_file_tools() {
    let rig = Rig::new();
    let (endpoint, _) = gateway(vec![write_file_call(), answer("Written.")]).await;
    rig.configure(&endpoint).await;
    let (code, _, err) = rig
        .run(&["--permission-mode", "acceptEdits"], "make the file")
        .await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(rig.file("made.txt").as_deref(), Some("written"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disallowed_tool_is_not_offered_and_a_wrong_name_is_said() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![answer("Fine.")]).await;
    rig.configure(&endpoint).await;
    let (code, _, err) = rig
        .run(
            &["--disallowed-tools", "Bash write_file no_such_tool"],
            "hello",
        )
        .await;
    assert_eq!(code, 0, "{err}");
    let tools = offered(&requests.lock().unwrap()[0]);
    assert!(tools.contains(&"read_file".to_owned()), "{tools:?}");
    assert!(!tools.contains(&"run_command".to_owned()), "{tools:?}");
    assert!(!tools.contains(&"write_file".to_owned()), "{tools:?}");
    assert!(
        err.contains("notice: The command line names tools this chat does not have: no_such_tool."),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn max_turns_ends_the_turn_where_it_is_and_the_exit_says_so() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![write_file_call()]).await;
    rig.configure(&endpoint).await;
    let (code, out, err) = rig
        .run(
            &[
                "--mode",
                "bypass",
                "--max-turns",
                "1",
                "--output-format",
                "json",
            ],
            "make the file",
        )
        .await;
    assert_eq!(code, 1, "{err}");
    assert_eq!(requests.lock().unwrap().len(), 1);
    // The tool of the one request ran; the second request was never made.
    assert_eq!(rig.file("made.txt").as_deref(), Some("written"));
    let result: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(result["status"], "budget_exhausted");
    assert_eq!(result["isError"], true);
    assert!(err.contains("stopped: The run's --max-turns 1"), "{err}");
}

/// A provider that takes each chat request and never answers it.
async fn silent_gateway() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (head, _) = read_request(&mut socket).await;
            if !head.starts_with("post /v1/chat/completions") {
                let refused =
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                socket.write_all(refused.as_bytes()).await.unwrap();
                continue;
            }
            held.push(socket);
        }
    });
    endpoint
}

#[tokio::test(flavor = "multi_thread")]
async fn max_time_stops_the_turn_and_prints_its_chat_which_goes_on_from_there() {
    let rig = Rig::new();
    rig.configure(&silent_gateway().await).await;
    let (code, out, err) = rig
        .run(
            &["--max-time", "1", "--output-format", "json"],
            "read it all",
        )
        .await;
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("the most --max-time allows"), "{err}");
    let result: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(result["isError"], true);
    let session = session_of(&err);
    assert_eq!(result["sessionId"], session);
    // The stopped chat takes the next turn, as a review asks a reviewer for its answer.
    let (endpoint, _) = gateway(vec![answer("Here it is.")]).await;
    rig.configure(&endpoint).await;
    let (code, out, err) = rig.run(&["--resume", &session], "answer now").await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "Here it is.");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_appended_system_prompt_reaches_every_request() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![write_file_call(), answer("Done.")]).await;
    rig.configure(&endpoint).await;
    let (code, _, err) = rig
        .run(
            &[
                "--mode",
                "bypass",
                "--append-system-prompt",
                "Always answer in Turkish.",
            ],
            "make the file",
        )
        .await;
    assert_eq!(code, 0, "{err}");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert!(told(request).contains("Always answer in Turkish."));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn model_and_profile_choose_the_chats_model() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![answer("One."), answer("Two.")]).await;
    rig.configure(&endpoint).await;
    let (code, _, err) = rig
        .run(&["--profile", "default", "--model", "glm-other"], "hello")
        .await;
    assert_eq!(code, 0, "{err}");
    assert_eq!(requests.lock().unwrap()[0]["model"], "glm-other");
    // The chat keeps it, as it keeps a choice made in the composer.
    let (code, _, again) = rig.run(&["--resume", &session_of(&err)], "again").await;
    assert_eq!(code, 0, "{again}");
    assert_eq!(requests.lock().unwrap()[1]["model"], "glm-other");
    let (code, _, err) = rig.run(&["--profile", "Nobody"], "x").await;
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("No provider profile is called Nobody"),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn every_line_of_stdin_is_a_turn_of_the_same_chat() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![answer("First."), answer("Second.")]).await;
    rig.configure(&endpoint).await;
    let message = |text: &str| json!({"type":"user","message":{"role":"user","content":text}});
    let (code, out, err) = rig.run_streamed(&[message("one"), message("two")]).await;
    assert_eq!(code, 0, "{err}");
    let results: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|line| line["type"] == "result")
        .collect();
    assert_eq!(results.len(), 2, "{out}");
    assert_eq!(results[0]["result"], "First.");
    assert_eq!(results[1]["result"], "Second.");
    assert_eq!(results[0]["sessionId"], results[1]["sessionId"]);
    assert!(told(&requests.lock().unwrap()[1]).contains("First."));
    // A line that is not a message ends the run as a wrong command line.
    let (code, out, _) = rig.run_streamed(&[json!({"type":"nonsense"})]).await;
    assert_eq!(code, 2);
    let result: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(result["isError"], true);
}

/// The real program: the prompt piped to stdin comes after the argument, as `claude -p` reads it.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_program_reads_what_is_piped_to_it() {
    let rig = Rig::new();
    let (endpoint, requests) = gateway(vec![answer("Explained.")]).await;
    rig.configure(&endpoint).await;
    let cwd = rig.cwd();
    let mut child = tokio::process::Command::new(BINARY)
        .args([
            "run",
            "--cwd",
            &cwd,
            "--output-format",
            "json",
            "explain this",
        ])
        .env("HOME", rig.home.path())
        .env("USERPROFILE", rig.home.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"error: the build failed\n").await.unwrap();
    drop(stdin);
    let output = tokio::time::timeout(std::time::Duration::from_secs(60), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    let err = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{err}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["result"], "Explained.");
    let sent = told(&requests.lock().unwrap()[0]);
    assert!(
        sent.contains(r"explain this\n\nerror: the build failed"),
        "{sent}"
    );
}

#[test]
fn help_and_version_answer_without_a_turn() {
    let home = tempfile::tempdir().unwrap();
    let help = binary(home.path())
        .args(["run", "--help"])
        .output()
        .unwrap();
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("--allowed-tools"));
    let version = binary(home.path()).args(["run", "-v"]).output().unwrap();
    assert_eq!(version.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
}

/// `aib` runs the helper beside it with `run` and the same arguments, and hands back its exit code.
#[test]
fn the_aib_launcher_runs_the_helper_beside_it() {
    let home = tempfile::tempdir().unwrap();
    let launcher = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_aib"));
        command
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env_remove("AI_BRIDGE_AGENT_TOOLS");
        command
    };
    let version = launcher().arg("--version").output().unwrap();
    assert_eq!(version.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
    let wrong = launcher()
        .args(["--output-format", "yaml", "x"])
        .output()
        .unwrap();
    assert_eq!(wrong.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("Unknown output format yaml"));
}
