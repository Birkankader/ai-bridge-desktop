use super::*;
use crate::mcp::pty::{Listener, PtyArgs, PtyModule, PtyProcess, PtySpawnOptions};
use std::sync::atomic::AtomicBool;

#[derive(Default)]
struct RecordingSink {
    messages: Mutex<Vec<(String, Envelope)>>,
}

impl Sink for RecordingSink {
    fn send_to(
        &self,
        connection: &str,
        envelope: Envelope,
    ) -> Result<(), crate::router::SinkError> {
        lock(&self.messages).push((connection.to_owned(), envelope));
        Ok(())
    }
    fn broadcast(&self, _envelope: Envelope) -> Result<(), crate::router::SinkError> {
        Ok(())
    }
}

#[derive(Default)]
struct FakePty {
    data: Mutex<Option<crate::mcp::pty::DataCallback>>,
    written: Mutex<Vec<String>>,
    resized: Mutex<Vec<(u16, u16)>>,
    killed: AtomicBool,
}

impl PtyProcess for FakePty {
    fn pid(&self) -> u32 {
        7
    }
    fn on_data(&self, callback: crate::mcp::pty::DataCallback) -> Listener {
        *lock(&self.data) = Some(callback);
        Listener::new(|| {})
    }
    fn on_exit(&self, _callback: crate::mcp::pty::ExitCallback) -> Listener {
        Listener::new(|| {})
    }
    fn write(&self, data: &str) -> Result<(), String> {
        lock(&self.written).push(data.to_owned());
        Ok(())
    }
    fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        lock(&self.resized).push((cols, rows));
        Ok(())
    }
    fn kill(&self) {
        self.killed.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeModule {
    last: Mutex<Option<Arc<FakePty>>>,
    spawns: Mutex<usize>,
    /// The working directory handed to the last spawn, as the shell would receive it.
    cwd: Mutex<Option<String>>,
}

impl PtyModule for FakeModule {
    fn spawn(
        &self,
        file: &str,
        _args: PtyArgs,
        options: PtySpawnOptions,
    ) -> Result<Arc<dyn PtyProcess>, String> {
        assert!(options.cwd.is_some(), "{file} starts in the project folder");
        // The panel has an emulator: this layer must not answer the console's cursor query.
        assert!(!options.answer_cursor_queries);
        *lock(&self.cwd) = options.cwd.clone();
        let pty = Arc::new(FakePty::default());
        *lock(&self.last) = Some(Arc::clone(&pty));
        *lock(&self.spawns) += 1;
        Ok(pty)
    }
}

fn fixture() -> (Arc<RecordingSink>, Arc<FakeModule>, Terminals) {
    let sink = Arc::new(RecordingSink::default());
    let module = Arc::new(FakeModule::default());
    let terminals = Terminals::with_module(sink.clone(), module.clone());
    (sink, module, terminals)
}

/// Everything the sink has received for one terminal, as one string.
#[cfg(windows)]
fn output_text(sink: &RecordingSink, id: &str) -> String {
    lock(&sink.messages)
        .iter()
        .filter(|(_, envelope)| envelope.kind == MessageType::TERMINAL_OUTPUT.as_str())
        .filter_map(|(_, envelope)| envelope.payload.as_ref())
        .filter(|payload| payload["terminalId"] == id)
        .filter_map(|payload| payload["data"].as_str())
        .collect()
}

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// The flusher runs on its own thread with a 16 ms tick; wait for it, never sleep a fixed
/// time and hope.
fn wait_for_output(sink: &RecordingSink, id: &str) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let seen: Vec<String> = lock(&sink.messages)
            .iter()
            .filter(|(_, envelope)| envelope.kind == MessageType::TERMINAL_OUTPUT.as_str())
            .filter_map(|(_, envelope)| envelope.payload.as_ref())
            .filter(|payload| payload["terminalId"] == id)
            .filter_map(|payload| payload["data"].as_str().map(str::to_owned))
            .collect();
        if !seen.is_empty() || std::time::Instant::now() > deadline {
            return seen;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn output_is_batched_to_the_window_that_owns_the_terminal() {
    let (sink, module, terminals) = fixture();
    let dir = project();
    let opened = terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
        .unwrap();
    let id = opened["id"].as_str().unwrap().to_owned();
    let pty = lock(&module.last).clone().unwrap();
    let send = lock(&pty.data).clone().unwrap();
    send("hello ".into());
    send("world".into());
    let seen = wait_for_output(&sink, &id);
    assert_eq!(seen.concat(), "hello world");
    // Every push went to the window that opened the terminal, and nowhere else.
    assert!(lock(&sink.messages)
        .iter()
        .all(|(connection, _)| connection == "w1"));
}

#[test]
fn a_window_closing_kills_the_shells_it_owned() {
    let (_sink, module, terminals) = fixture();
    let dir = project();
    let opened = terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
        .unwrap();
    let id = opened["id"].as_str().unwrap().to_owned();
    let pty = lock(&module.last).clone().unwrap();
    terminals.close_connection("w1");
    assert!(pty.killed.load(Ordering::SeqCst));
    // Its record is gone too: nothing can write into it any more.
    assert!(terminals.write("w1", &id, "ls\r").is_err());
}

#[test]
fn another_window_cannot_type_into_or_close_this_terminal() {
    let (_sink, module, terminals) = fixture();
    let dir = project();
    let opened = terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
        .unwrap();
    let id = opened["id"].as_str().unwrap().to_owned();
    let pty = lock(&module.last).clone().unwrap();
    assert!(terminals.write("w2", &id, "rm -rf /\r").is_err());
    assert!(terminals.resize("w2", &id, 100, 40).is_err());
    assert!(!terminals.close("w2", &id));
    assert!(lock(&pty.written).is_empty());
    assert!(!pty.killed.load(Ordering::SeqCst));
    assert!(terminals.write("w1", &id, "echo hi\r").is_ok());
    assert_eq!(*lock(&pty.written), vec!["echo hi\r"]);
}

#[test]
fn a_resize_reaches_the_shell() {
    let (_sink, module, terminals) = fixture();
    let dir = project();
    let opened = terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
        .unwrap();
    let id = opened["id"].as_str().unwrap().to_owned();
    let pty = lock(&module.last).clone().unwrap();
    terminals.resize("w1", &id, 132, 43).unwrap();
    assert_eq!(*lock(&pty.resized), vec![(132, 43)]);
}

#[test]
fn a_configured_shell_must_be_an_installed_absolute_program() {
    let (_sink, _module, terminals) = fixture();
    let dir = project();
    let working = dir.path().to_str().unwrap();
    // A bare name or a missing program cannot become the shell of a real terminal.
    for configured in ["definitely-not-a-shell", "powershell"] {
        let error = terminals
            .open("w1", working, Some(configured), None, 80, 24)
            .expect_err("an uninstalled shell must be refused");
        assert!(error.contains("terminalShell"), "{error}");
    }
    // No terminal was left behind by the refusals, and the platform default still works.
    assert!(terminals.open("w1", working, None, None, 80, 24).is_ok());
}

#[test]
fn the_shell_starts_in_a_path_it_can_print() {
    let (_sink, module, terminals) = fixture();
    let dir = project();
    terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
        .unwrap();
    let cwd = lock(&module.cwd)
        .clone()
        .expect("the shell's working directory");
    // Canonicalize returns `\\?\C:\...` on Windows; the shell must not see that prefix.
    assert!(
        !cwd.starts_with(r"\\?\"),
        "the shell received a verbatim path: {cwd}"
    );
    let expected =
        crate::native::sandbox::plain_canonical(std::fs::canonicalize(dir.path()).unwrap());
    assert_eq!(std::path::PathBuf::from(&cwd), expected);
}

#[test]
fn a_window_may_keep_a_bounded_number_of_terminals() {
    let (_sink, _module, terminals) = fixture();
    let dir = project();
    for _ in 0..MAX_PER_WINDOW {
        terminals
            .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
            .unwrap();
    }
    assert!(terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 80, 24)
        .is_err());
    // Another window is a different budget.
    assert!(terminals
        .open("w2", dir.path().to_str().unwrap(), None, None, 80, 24)
        .is_ok());
}

/// The whole path against a real shell: the console asks where the cursor is, the emulator answers
/// with the real position, and the first command keeps its first character. Before the flag existed
/// this layer answered too, the second reply arrived as F3, and PSReadLine's CharacterSearch ate the
/// first key — `echo ...` ran as `cho ...`.
#[cfg(windows)]
#[test]
fn the_first_command_of_a_real_shell_keeps_its_first_character() {
    let sink = Arc::new(RecordingSink::default());
    let terminals = Arc::new(Terminals::new(Arc::clone(&sink) as Arc<dyn Sink>));
    let dir = project();
    let opened = terminals
        .open("w1", dir.path().to_str().unwrap(), None, None, 120, 30)
        .unwrap();
    let id = opened["id"].as_str().unwrap().to_owned();

    // The emulator's side: answer every ESC[6n with the cursor at the top left.
    let stop = Arc::new(AtomicBool::new(false));
    let emulator = {
        let sink = Arc::clone(&sink);
        let terminals = Arc::clone(&terminals);
        let id = id.clone();
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            let mut answered = 0_usize;
            while !stop.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                let queries = output_text(&sink, &id).matches("\x1b[6n").count();
                while answered < queries {
                    if terminals.write("w1", &id, "\x1b[1;1R").is_err() {
                        break;
                    }
                    answered += 1;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };

    // The prompt can only arrive after the query was answered.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while output_text(&sink, &id).is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        !output_text(&sink, &id).is_empty(),
        "the real shell printed nothing; it never started"
    );

    // Rename the result after redirection closes it. Closing the PTY as soon as the
    // output file appears can kill PowerShell before it writes the echoed word.
    terminals
        .write(
            "w1",
            &id,
            "echo first-word-ok > first.tmp; Move-Item first.tmp first.txt\r",
        )
        .unwrap();
    let file = dir.path().join("first.txt");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !file.is_file() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    stop.store(true, Ordering::SeqCst);
    let _ = emulator.join();
    terminals.close("w1", &id);
    assert!(
        file.is_file(),
        "the first command did not run: {:?}",
        output_text(&sink, &id)
    );
    let bytes = std::fs::read(&file).unwrap();
    let utf16: Vec<u8> = "first-word-ok"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let holds = bytes
        .windows(utf16.len())
        .any(|window| window == utf16.as_slice())
        || bytes
            .windows("first-word-ok".len())
            .any(|window| window == b"first-word-ok");
    assert!(
        holds,
        "the file holds the echoed word: {:?}",
        String::from_utf8_lossy(&bytes)
    );
}

#[test]
fn each_shell_is_given_a_command_line_its_own_way() {
    assert_eq!(
        run_args(ShellKind::Cmd, "npm run test").list,
        ["/d", "/s", "/c", "npm run test"]
    );
    let quoted = run_args(ShellKind::Cmd, r#"echo "a b""#);
    assert!(quoted.verbatim_last);
    assert_eq!(quoted.list.last().unwrap(), r#""echo "a b"""#);
    assert!(run_args(ShellKind::PowerShell, "npm test")
        .list
        .last()
        .unwrap()
        .ends_with("\nexit $LASTEXITCODE"));
    assert_eq!(run_args(ShellKind::Posix, "make").list, ["-c", "make"]);
    assert_eq!(shell_kind("/usr/bin/zsh"), Some(ShellKind::Posix));
    assert_eq!(shell_kind("/usr/bin/nu"), None);
}

/// What an automatic update waits for: a command counts while it runs, a shell at its prompt does not.
#[test]
fn a_running_command_counts_and_a_shell_does_not() {
    let (_sink, _module, terminals) = fixture();
    let dir = project();
    let path = dir.path().to_str().unwrap();
    terminals.open("w1", path, None, None, 80, 24).unwrap();
    assert!(!terminals.runs_command());
    let opened = terminals
        .open("w1", path, None, Some("npm test"), 80, 24)
        .unwrap();
    assert!(terminals.runs_command());
    assert!(terminals.close("w1", opened["id"].as_str().unwrap()));
    assert!(!terminals.runs_command());
}

/// The real thing: the line runs in the project's folder and its exit code comes back.
#[test]
fn a_command_ends_with_its_own_exit_code() {
    let dir = project();
    std::fs::write(dir.path().join("here.txt"), "x").unwrap();
    let (look, fail) = if cfg!(windows) {
        (
            "if exist here.txt (exit 0) else (exit 9)",
            "echo \"a b\" && exit 3",
        )
    } else {
        ("test -f here.txt", "echo \"a b\" && exit 3")
    };
    for (command, expected) in [(look, 0), (fail, 3)] {
        let sink = Arc::new(RecordingSink::default());
        let terminals = Terminals::new(sink.clone());
        let opened = terminals
            .open(
                "w1",
                dir.path().to_str().unwrap(),
                None,
                Some(command),
                80,
                24,
            )
            .unwrap();
        let id = opened["id"].as_str().unwrap().to_owned();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut answered = false;
        let code = loop {
            let (code, asked) = {
                let messages = lock(&sink.messages);
                let payloads = || messages.iter().filter_map(|(_, m)| m.payload.as_ref());
                (
                    payloads().find_map(|p| p["exitCode"].as_i64()),
                    payloads().any(|p| p["data"].as_str().is_some_and(|d| d.contains("\x1b[6n"))),
                )
            };
            // The console holds the program back until its emulator says where the cursor is.
            if asked && !answered {
                answered = true;
                let _ = terminals.write("w1", &id, "\x1b[1;1R");
            }
            if code.is_some() || std::time::Instant::now() > deadline {
                break code;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(code, Some(expected), "{command}");
        assert!(!terminals.runs_command(), "it ended");
    }
}
