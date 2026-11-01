//! A pseudo-terminal, as the sign-in needs one.
//!
//! The Node backend loaded the native addon `@lydell/node-pty` lazily (`PtyModule`, `PtyProcess` of
//! `mcp-login.ts`). `portable-pty` replaces it (ADR section 6): ConPTY on Windows, a pty pair
//! elsewhere. The traits are the Node interfaces, so [`super::login`] is written (and tested)
//! against a fake terminal, and only [`PortablePtyModule`] touches a real one.
//!
//! Listeners are callbacks that may run on any thread: the real terminal reads on a thread of its
//! own, exactly as node-pty called back from its worker. Whatever the terminal produced before a
//! listener was attached is kept and delivered at attachment (node-pty could not lose data that
//! way, since its events were delivered on a later turn of the event loop).

use super::text::Utf8Decoder;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// How the terminal program is told its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyArgs {
    pub list: Vec<String>,
    /// Windows: the LAST argument is a command line for `cmd.exe` that is already quoted for it
    /// (`/s` strips exactly its outer quotes) and must reach it as it is. node-pty accepted the
    /// whole line as a string; see [`PortablePtyModule`] for how it is passed here.
    pub verbatim_last: bool,
}

impl PtyArgs {
    pub fn list(list: Vec<String>) -> Self {
        Self {
            list,
            verbatim_last: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtySpawnOptions {
    pub cols: u16,
    pub rows: u16,
    pub cwd: Option<String>,
    /// The complete environment of the program (nothing is inherited).
    pub env: Vec<(String, String)>,
    /// Whether this layer answers the console's cursor-position query (`ESC[6n`) itself.
    ///
    /// The sign-in terminal has no emulator, and since Windows 11 24H2 ConPTY holds the program
    /// back until the query is answered, so it must answer. A terminal panel's emulator answers
    /// truthfully with the real position; a second, constant reply from here is read by the console
    /// as the key **F3**, and PSReadLine's F3 (CharacterSearch) then swallows the next keystroke —
    /// the first character of the first command. So the panel turns this off.
    pub answer_cursor_queries: bool,
}

/// A registered callback; [`Listener::dispose`] removes it.
pub struct Listener(Option<Box<dyn FnOnce() + Send>>);

impl Listener {
    pub fn new(dispose: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(dispose)))
    }

    pub fn dispose(mut self) {
        if let Some(dispose) = self.0.take() {
            dispose();
        }
    }
}

pub type DataCallback = Arc<dyn Fn(String) + Send + Sync>;
pub type ExitCallback = Arc<dyn Fn(i32) + Send + Sync>;

/// One program running in a terminal (`PtyProcess`).
pub trait PtyProcess: Send + Sync {
    fn pid(&self) -> u32;
    /// Everything the program prints, as text, in order.
    fn on_data(&self, callback: DataCallback) -> Listener;
    /// The program ended (after everything it printed was delivered).
    fn on_exit(&self, callback: ExitCallback) -> Listener;
    /// Type into the terminal.
    fn write(&self, data: &str) -> Result<(), String>;
    /// Tell the program the terminal's new size. A terminal that cannot resize
    /// says so; the sign-in terminal never needs it.
    fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        let _ = (cols, rows);
        Ok(())
    }
    /// End the program. Best effort, never fails.
    fn kill(&self);
}

/// The terminal facility (`PtyModule`).
pub trait PtyModule: Send + Sync {
    fn spawn(
        &self,
        file: &str,
        args: PtyArgs,
        options: PtySpawnOptions,
    ) -> Result<Arc<dyn PtyProcess>, String>;
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

// --- the real terminal --------------------------------------------------------------------------------

/// `portable-pty` behind [`PtyModule`].
#[derive(Debug, Default, Clone, Copy)]
pub struct PortablePtyModule;

/// The variable that carries a verbatim `cmd.exe` command line (Windows). `cmd /c %NAME%` expands
/// it when it parses the line, so the line reaches cmd exactly as built, quotes and all, while
/// `portable-pty` (which quotes every argument it is given) only ever sees `%NAME%`.
const VERBATIM_VARIABLE: &str = "AIB_PTY_VERBATIM_ARG";

/// The value of [`VERBATIM_VARIABLE`] for a line that was built to follow `cmd /s /c`.
///
/// `/s` strips exactly one outer pair of quotes from the text after `/c`, and it does so BEFORE
/// percent expansion: the text here is `%NAME%`, which has no quotes to strip, so the expanded line
/// would keep its outer pair and run as `""C:\x y\claude.cmd" ...""`. (Measured: "'""C:\Users\...
/// is not recognized as an internal or external command".) The pair `/s` would have stripped is
/// therefore taken off the value, and what is left is the command exactly as `/s` would have
/// delivered it.
fn verbatim_value(line: &str) -> &str {
    line.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(line)
}

impl PtyModule for PortablePtyModule {
    fn spawn(
        &self,
        file: &str,
        args: PtyArgs,
        options: PtySpawnOptions,
    ) -> Result<Arc<dyn PtyProcess>, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: options.rows,
                cols: options.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())?;

        let mut command = CommandBuilder::new(file);
        // `CommandBuilder` starts from this process's environment; the child gets exactly the one
        // it was given.
        command.env_clear();
        for (name, value) in &options.env {
            command.env(name, value);
        }
        if !cfg!(windows) && !options.env.iter().any(|(name, _)| name == "TERM") {
            command.env("TERM", "xterm-256color");
        }
        let last = args.list.len().saturating_sub(1);
        for (index, arg) in args.list.iter().enumerate() {
            if args.verbatim_last && index == last {
                command.env(VERBATIM_VARIABLE, verbatim_value(arg));
                command.arg(format!("%{VERBATIM_VARIABLE}%"));
            } else {
                command.arg(arg);
            }
        }
        if let Some(cwd) = &options.cwd {
            command.cwd(cwd);
        }

        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| error.to_string())?;
        // The slave end must not stay open here, or the master would never see the program leave.
        drop(pair.slave);
        let pid = child.process_id().unwrap_or(0);
        let killer = child.clone_killer();
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let writer: Arc<Mutex<Option<Box<dyn Write + Send>>>> = Arc::new(Mutex::new(Some(
            pair.master
                .take_writer()
                .map_err(|error| error.to_string())?,
        )));

        let dispatcher = Arc::new(Dispatcher::default());
        let master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>> =
            Arc::new(Mutex::new(Some(pair.master)));
        let (reader_done_tx, reader_done_rx) = mpsc::channel::<()>();
        let answer_cursor_queries = options.answer_cursor_queries;

        {
            let dispatcher = Arc::clone(&dispatcher);
            let writer = Arc::clone(&writer);
            std::thread::Builder::new()
                .name("mcp-login-pty-reader".into())
                .spawn(move || {
                    let mut reader = reader;
                    let mut decoder = Utf8Decoder::new();
                    let mut queries = CursorQueries::default();
                    let mut buffer = [0u8; 4096];
                    loop {
                        match reader.read(&mut buffer) {
                            Ok(0) | Err(_) => break,
                            Ok(read) => {
                                let text = decoder.push(&buffer[..read]);
                                // Only a terminal with no emulator answers here. A panel's emulator
                                // gets the query through `dispatcher.data` below and answers with the
                                // real position; a second, constant answer would arrive as F3.
                                if answer_cursor_queries {
                                    for _ in 0..queries.count(&text) {
                                        // The terminal's side of the conversation: where is the cursor?
                                        if let Some(writer) = lock(&writer).as_mut() {
                                            let _ = writer
                                                .write_all(CURSOR_POSITION_REPLY.as_bytes())
                                                .and_then(|()| writer.flush());
                                        }
                                    }
                                }
                                if !text.is_empty() {
                                    dispatcher.data(text);
                                }
                            }
                        }
                    }
                    let rest = decoder.finish();
                    if !rest.is_empty() {
                        dispatcher.data(rest);
                    }
                    let _ = reader_done_tx.send(());
                })
                .map_err(|error| error.to_string())?;
        }
        {
            let dispatcher = Arc::clone(&dispatcher);
            let master = Arc::clone(&master);
            std::thread::Builder::new()
                .name("mcp-login-pty-waiter".into())
                .spawn(move || {
                    let code = match child.wait() {
                        Ok(status) => status.exit_code() as i32,
                        Err(_) => -1,
                    };
                    // Closing our end of the terminal is what lets the reader reach the end on
                    // Windows (ConPTY keeps the pipe open until then), and it flushes whatever the
                    // program printed last.
                    drop(lock(&master).take());
                    let _ = reader_done_rx.recv_timeout(Duration::from_millis(1500));
                    dispatcher.exit(code);
                })
                .map_err(|error| error.to_string())?;
        }

        Ok(Arc::new(PortablePty {
            pid,
            writer,
            killer: Mutex::new(killer),
            dispatcher,
            master,
        }))
    }
}

struct PortablePty {
    pid: u32,
    writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    dispatcher: Arc<Dispatcher>,
    /// The terminal itself, for resizing; the waiter closes it when the program ends.
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
}

impl PtyProcess for PortablePty {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn on_data(&self, callback: DataCallback) -> Listener {
        self.dispatcher.listen_data(callback)
    }

    fn on_exit(&self, callback: ExitCallback) -> Listener {
        self.dispatcher.listen_exit(callback)
    }

    fn write(&self, data: &str) -> Result<(), String> {
        let mut writer = lock(&self.writer);
        let writer = writer.as_mut().ok_or("the terminal is closed")?;
        writer
            .write_all(data.as_bytes())
            .and_then(|()| writer.flush())
            .map_err(|error| error.to_string())
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        let master = lock(&self.master);
        let master = master.as_ref().ok_or("the terminal is closed")?;
        master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())
    }

    fn kill(&self) {
        // Only the program is ended here. The terminal itself is closed by the waiter once the
        // program is gone: closing ConPTY waits for its output to be read, and the caller of
        // `kill` may be holding the very lock the reader needs to read it.
        let _ = lock(&self.killer).kill();
    }
}

// --- the terminal's half of the conversation -----------------------------------------------------------

/// `ESC [ 6 n`: "report the cursor position". Since Windows 11 24H2 the pseudo console asks this
/// first thing and holds the program back until the terminal answers; every terminal emulator
/// answers it. [`PortablePtyModule`] answers only when [`PtySpawnOptions::answer_cursor_queries`]
/// says this layer is the terminal (the sign-in terminal has no emulator). A panel's emulator sees
/// the query in its input and answers truthfully; a constant reply from here as well is read as the
/// key F3, and PSReadLine's CharacterSearch then swallows the next keystroke.
const CURSOR_POSITION_QUERY: &str = "\x1b[6n";
/// `ESC [ <row> ; <column> R`: the cursor is at the top left.
const CURSOR_POSITION_REPLY: &str = "\x1b[1;1R";

/// Counts the cursor position queries in a stream read in chunks, including one split between two.
#[derive(Debug, Default)]
struct CursorQueries {
    /// The last characters of what was read, which may be the start of a query.
    tail: String,
}

impl CursorQueries {
    fn count(&mut self, chunk: &str) -> usize {
        let window = format!("{}{chunk}", self.tail);
        let found = window.matches(CURSOR_POSITION_QUERY).count();
        // One character short of a whole query can be kept: a whole one was counted just now.
        let keep = CURSOR_POSITION_QUERY.len() - 1;
        let start = window
            .char_indices()
            .map(|(at, _)| at)
            .find(|at| window.len() - at <= keep)
            .unwrap_or(window.len());
        self.tail = window[start..].to_owned();
        found
    }
}

// --- delivering events --------------------------------------------------------------------------------

#[derive(Default)]
struct Dispatcher {
    state: Mutex<DispatchState>,
}

#[derive(Default)]
struct DispatchState {
    next_id: u64,
    data: HashMap<u64, DataCallback>,
    exit: HashMap<u64, ExitCallback>,
    /// Output produced before anyone listened.
    backlog: Vec<String>,
    /// The listener that is being given the backlog, and the output that came meanwhile. That
    /// output is for it alone, after the backlog and in order: the others hear it as it comes.
    replaying: Option<u64>,
    replay_queue: Vec<String>,
    backlog_exit: Option<i32>,
    /// The program ended: a listener that arrives later still hears it.
    exited: Option<i32>,
}

impl Dispatcher {
    fn data(&self, text: String) {
        let listeners: Vec<DataCallback> = {
            let mut state = lock(&self.state);
            if state.data.is_empty() {
                state.backlog.push(text);
                return;
            }
            let replaying = state.replaying;
            if replaying.is_some() {
                state.replay_queue.push(text.clone());
            }
            state
                .data
                .iter()
                .filter(|(id, _)| Some(**id) != replaying)
                .map(|(_, listener)| Arc::clone(listener))
                .collect()
        };
        for listener in listeners {
            listener(text.clone());
        }
    }

    fn exit(&self, code: i32) {
        let listeners: Vec<ExitCallback> = {
            let mut state = lock(&self.state);
            state.exited = Some(code);
            if state.exit.is_empty() {
                state.backlog_exit = Some(code);
                return;
            }
            state.exit.values().cloned().collect()
        };
        for listener in listeners {
            listener(code);
        }
    }

    fn listen_data(self: &Arc<Self>, callback: DataCallback) -> Listener {
        let (id, mut backlog) = {
            let mut state = lock(&self.state);
            state.next_id += 1;
            let id = state.next_id;
            state.data.insert(id, Arc::clone(&callback));
            let backlog = std::mem::take(&mut state.backlog);
            if !backlog.is_empty() {
                state.replaying = Some(id);
            }
            (id, backlog)
        };
        // Output that comes while the backlog is being given is queued behind it (`data`), and
        // given in the same order: the callback runs outside the lock, and a producer on another
        // thread would otherwise reach the listener ahead of the older output.
        while !backlog.is_empty() {
            for text in backlog {
                callback(text);
            }
            let mut state = lock(&self.state);
            backlog = std::mem::take(&mut state.replay_queue);
            if backlog.is_empty() {
                state.replaying = None;
            }
        }
        let this = Arc::clone(self);
        Listener::new(move || {
            lock(&this.state).data.remove(&id);
        })
    }

    fn listen_exit(self: &Arc<Self>, callback: ExitCallback) -> Listener {
        let (id, pending) = {
            let mut state = lock(&self.state);
            state.next_id += 1;
            let id = state.next_id;
            state.exit.insert(id, Arc::clone(&callback));
            (id, state.backlog_exit.take())
        };
        if let Some(code) = pending {
            callback(code);
        }
        let this = Arc::clone(self);
        Listener::new(move || {
            lock(&this.state).exit.remove(&id);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collecting() -> (DataCallback, Arc<Mutex<Vec<String>>>) {
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = Arc::clone(&seen);
        (Arc::new(move |text| sink.lock().unwrap().push(text)), seen)
    }

    #[test]
    fn output_produced_before_a_listener_is_delivered_when_it_arrives() {
        let dispatcher = Arc::new(Dispatcher::default());
        dispatcher.data("one".into());
        dispatcher.data("two".into());
        let (callback, seen) = collecting();
        let _listener = dispatcher.listen_data(callback);
        dispatcher.data("three".into());
        assert_eq!(*seen.lock().unwrap(), ["one", "two", "three"]);
    }

    // The backlog is given with the lock released, and a producer on another thread can speak in
    // that gap. Here the producer speaks from inside the callback of the first chunk, which is the
    // same moment, deterministically: the new output must come after the older, not between.
    #[test]
    fn output_that_comes_while_the_backlog_is_given_keeps_its_place_behind_it() {
        let dispatcher = Arc::new(Dispatcher::default());
        dispatcher.data("one".into());
        dispatcher.data("two".into());
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let producer = Arc::clone(&dispatcher);
        let sink = Arc::clone(&seen);
        let callback: DataCallback = Arc::new(move |text| {
            if text == "one" {
                producer.data("three".into());
            }
            sink.lock().unwrap().push(text);
        });
        let _listener = dispatcher.listen_data(callback);
        assert_eq!(*seen.lock().unwrap(), ["one", "two", "three"]);
        // And the listener hears the output that comes afterwards directly.
        dispatcher.data("four".into());
        assert_eq!(*seen.lock().unwrap(), ["one", "two", "three", "four"]);
    }

    #[test]
    fn another_listener_hears_output_as_it_comes_while_a_new_one_is_given_the_backlog() {
        let dispatcher = Arc::new(Dispatcher::default());
        let (first, heard_first) = collecting();
        let _first = dispatcher.listen_data(first);
        let (second, heard_second) = collecting();
        dispatcher.data("kept".into());
        assert_eq!(*heard_first.lock().unwrap(), ["kept"]);
        // `kept` went to the first listener: the second has no backlog, and hears what follows.
        let _second = dispatcher.listen_data(second);
        dispatcher.data("next".into());
        assert_eq!(*heard_first.lock().unwrap(), ["kept", "next"]);
        assert_eq!(*heard_second.lock().unwrap(), ["next"]);
    }

    #[test]
    fn a_disposed_listener_hears_nothing_more() {
        let dispatcher = Arc::new(Dispatcher::default());
        let (callback, seen) = collecting();
        let listener = dispatcher.listen_data(callback);
        dispatcher.data("before".into());
        listener.dispose();
        dispatcher.data("after".into());
        assert_eq!(*seen.lock().unwrap(), ["before"]);
    }

    #[test]
    fn an_exit_before_any_listener_is_still_heard_once() {
        let dispatcher = Arc::new(Dispatcher::default());
        dispatcher.exit(3);
        let codes: Arc<Mutex<Vec<i32>>> = Arc::default();
        let sink = Arc::clone(&codes);
        let _listener =
            dispatcher.listen_exit(Arc::new(move |code| sink.lock().unwrap().push(code)));
        let sink = Arc::clone(&codes);
        let _second =
            dispatcher.listen_exit(Arc::new(move |code| sink.lock().unwrap().push(code + 100)));
        assert_eq!(*codes.lock().unwrap(), [3]);
    }

    #[test]
    fn a_cursor_position_query_is_found_whole_and_split_across_chunks() {
        let mut queries = CursorQueries::default();
        assert_eq!(queries.count("\x1b[6n"), 1);
        assert_eq!(queries.count("text\x1b[6nmore\x1b[6n"), 2);
        // Split at every point of the sequence: counted once, never twice.
        let whole = "ab\x1b[6ncd";
        for cut in 1..whole.len() {
            let mut queries = CursorQueries::default();
            let counted = queries.count(&whole[..cut]) + queries.count(&whole[cut..]);
            assert_eq!(counted, 1, "cut at {cut}");
        }
        // Other sequences are not queries.
        let mut queries = CursorQueries::default();
        assert_eq!(queries.count("\x1b[6;1H\x1b[?25l\x1b[1C\x1b[6"), 0);
        // ...and the half of one that ended the chunk is not a query when the next chunk goes on
        // differently.
        assert_eq!(queries.count("xyz"), 0);
    }

    #[test]
    fn the_outer_quotes_that_s_would_strip_are_not_in_the_verbatim_value() {
        assert_eq!(
            verbatim_value("\"\"C:\\npm dir\\claude.cmd\" mcp login \"a b\"\""),
            "\"C:\\npm dir\\claude.cmd\" mcp login \"a b\""
        );
        // A line that was not wrapped is left alone.
        assert_eq!(verbatim_value("claude mcp login"), "claude mcp login");
        assert_eq!(verbatim_value("\"half"), "\"half");
    }

    #[test]
    fn every_listener_hears_every_event() {
        let dispatcher = Arc::new(Dispatcher::default());
        let (first, first_seen) = collecting();
        let (second, second_seen) = collecting();
        let _a = dispatcher.listen_data(first);
        let _b = dispatcher.listen_data(second);
        dispatcher.data("x".into());
        assert_eq!(*first_seen.lock().unwrap(), ["x"]);
        assert_eq!(*second_seen.lock().unwrap(), ["x"]);
    }
}
