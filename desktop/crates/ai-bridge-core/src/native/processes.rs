//! The agent's supervised background processes: at most four per chat.
//!
//! A process starts through `start_process`, which is approved and sandboxed
//! exactly like `run_command` but has no timeout: it keeps running after the turn
//! that started it ends. Its output is written to the chat's own saved-output
//! folder under a size cap and read back by a byte cursor. It ends when the user
//! stops it, when the chat is stopped or deleted, or when the app quits —
//! survival over a restart is not promised, and the journal records the end.
//!
//! Windows AppContainer caveat (stated in the tool description and the approval
//! preview too): a sandboxed server cannot be reached from a normal browser,
//! because AppContainer loopback needs an administrator exemption and the app
//! does not add one. Watchers and test runners are the intended outcome.

use crate::cli::process_tree::KillHandle;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The most supervised processes one chat may run at once.
pub const MAX_PER_CHAT: usize = 4;
/// The most bytes of one process's output that are kept.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
/// The most bytes one `read_process_output` call returns.
pub const MAX_READ_BYTES: usize = 32 * 1024;
/// The most ended processes one note names, and how much of each command it repeats. A chat runs at
/// most four at once, so more than this waiting at one time means a very long wait.
const NOTED_PROCESSES: usize = 8;
const NOTED_COMMAND_CHARS: usize = 200;

const NO_SUCH_PROCESS: &str = "No such background process in this chat";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Where a chunk of terminal output stands inside an escape sequence.
#[derive(Default, Clone, Copy)]
enum AnsiState {
    #[default]
    Text,
    Escape,
    Intermediate,
    Csi,
    /// OSC, DCS and the other string sequences, which run to a terminator.
    String,
    StringEscape,
}

/// Removes terminal escape sequences and the other control characters from text, keeping tabs and
/// line breaks. The state is kept between calls, so a sequence cut in two by a read still goes away.
/// A sequence that never ends gives up at the end of its line instead of eating the output.
#[derive(Default)]
pub(crate) struct AnsiStripper {
    state: AnsiState,
}

impl AnsiStripper {
    pub(crate) fn push(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            self.state = match self.state {
                AnsiState::Text => match c {
                    '\u{1b}' => AnsiState::Escape,
                    '\u{9b}' => AnsiState::Csi,
                    '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => AnsiState::String,
                    '\n' | '\t' | '\r' => {
                        out.push(c);
                        AnsiState::Text
                    }
                    c if c.is_control() => AnsiState::Text,
                    c => {
                        out.push(c);
                        AnsiState::Text
                    }
                },
                AnsiState::Escape => match c {
                    '[' => AnsiState::Csi,
                    ']' | 'P' | 'X' | '^' | '_' => AnsiState::String,
                    '\u{20}'..='\u{2f}' => AnsiState::Intermediate,
                    '\u{30}'..='\u{7e}' => AnsiState::Text,
                    '\u{1b}' => AnsiState::Escape,
                    c => {
                        out.push(c);
                        AnsiState::Text
                    }
                },
                AnsiState::Intermediate => match c {
                    '\u{20}'..='\u{2f}' => AnsiState::Intermediate,
                    '\u{30}'..='\u{7e}' => AnsiState::Text,
                    '\u{1b}' => AnsiState::Escape,
                    c => {
                        out.push(c);
                        AnsiState::Text
                    }
                },
                AnsiState::Csi => match c {
                    '\u{20}'..='\u{3f}' => AnsiState::Csi,
                    '\u{40}'..='\u{7e}' => AnsiState::Text,
                    '\u{1b}' => AnsiState::Escape,
                    c => {
                        out.push(c);
                        AnsiState::Text
                    }
                },
                AnsiState::String => match c {
                    '\u{7}' | '\u{9c}' => AnsiState::Text,
                    '\u{1b}' => AnsiState::StringEscape,
                    '\n' => {
                        out.push('\n');
                        AnsiState::Text
                    }
                    _ => AnsiState::String,
                },
                AnsiState::StringEscape => match c {
                    '\\' => AnsiState::Text,
                    '\u{1b}' => AnsiState::StringEscape,
                    '\n' => {
                        out.push('\n');
                        AnsiState::Text
                    }
                    _ => AnsiState::String,
                },
            };
        }
        out
    }
}

/// Program output as the model reads it: no escape codes, and a line a progress bar rewrote with `\r`
/// shows only what the terminal would have left there. Saved files keep the original bytes.
pub(crate) fn clean_output(text: &str) -> String {
    let text = AnsiStripper::default().push(text);
    if !text.contains('\r') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let line = line.trim_end_matches('\r');
        out.push_str(line.rsplit('\r').next().unwrap_or(line));
        if lines.peek().is_some() {
            out.push('\n');
        }
    }
    out
}

/// How much of `bytes` ends on a whole UTF-8 character. A read can stop inside one; the rest of it
/// comes with the next read. Bytes that are simply not UTF-8 count as whole.
pub(crate) fn complete_utf8_len(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(3) {
        let byte = bytes[bytes.len() - back];
        if byte & 0xC0 == 0x80 {
            continue;
        }
        let needed = match byte {
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        return if needed > back {
            bytes.len() - back
        } else {
            bytes.len()
        };
    }
    bytes.len()
}

/// One chunk of a saved output from a byte cursor, as the model and the user read it, with the cursor
/// the next read starts from. The cursor counts the file's own bytes.
fn read_chunk(log: &Path, cursor: u64, total: u64) -> Result<(String, u64), String> {
    let mut cursor = cursor.min(total);
    let mut data = Vec::new();
    let mut file = std::fs::File::open(log).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(cursor))
        .map_err(|e| e.to_string())?;
    file.take(MAX_READ_BYTES as u64)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    let whole = complete_utf8_len(&data);
    if whole > 0 {
        data.truncate(whole);
    }
    cursor += data.len() as u64;
    Ok((clean_output(&decode_output(&data)), cursor))
}

/// A command's bytes as text: UTF-8, else (on Windows) the machine's OEM and ANSI pages, in which
/// console programs print their own messages. The saved file keeps the original bytes.
pub(crate) fn decode_output(bytes: &[u8]) -> String {
    crate::cli::console_encoding::decode_console_output(bytes)
}

/// The background processes that ended since what the model last answered was sent. An ended process
/// counts as told only once a request that carried it got an answer: a request that fails or a reply
/// that breaks off told nobody. `viewThroughSeq` says how far the journal had come when that request's
/// messages were built, because a retry after a long wait sends the messages it already has.
fn ended_untold(records: &[Value]) -> Vec<&Value> {
    let mut answered = false;
    let mut told_through = 0;
    for record in records.iter().rev() {
        let event = &record["event"];
        match event["type"].as_str() {
            Some("provider_message") => answered = true,
            Some("provider_request") if answered && event["purpose"] == "chat" => {
                told_through = event["viewThroughSeq"]
                    .as_u64()
                    .or_else(|| record["seq"].as_u64())
                    .unwrap_or(0);
                break;
            }
            _ => {}
        }
    }
    let mut ended: Vec<&Value> = records
        .iter()
        .rev()
        .take_while(|record| record["seq"].as_u64().unwrap_or(0) > told_through)
        .filter(|record| record["event"]["type"] == "process_ended")
        .collect();
    ended.reverse();
    ended
}

fn ended_note(ended: &[&Value]) -> String {
    let mut note = String::from(
        "[AI Bridge notice, not from the user: background processes of this chat ended since your last reply.",
    );
    let shown = ended.len().saturating_sub(NOTED_PROCESSES);
    if shown > 0 {
        note.push_str(&format!("\n- {shown} earlier ones are left out here."));
    }
    for record in &ended[shown..] {
        let event = &record["event"];
        let how = if event["reason"] == "app_restart" {
            "ended when the app closed; its exit code is unknown".to_owned()
        } else if event["stopped"] == true {
            "was stopped".to_owned()
        } else if let Some(code) = event["exitCode"].as_i64() {
            format!("exited with code {code}")
        } else {
            "ended; its exit code is unknown".to_owned()
        };
        let command: String = event["command"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(NOTED_COMMAND_CHARS)
            .collect();
        note.push_str(&format!(
            "\n- {} `{command}` {how}.",
            event["processId"].as_str().unwrap_or("")
        ));
    }
    note.push_str(
        "\nread_process_output reads what each one wrote. Nothing is required of you unless it matters to the task.]",
    );
    note
}

/// Tell the model, in the request about to go out, which background processes ended. The note goes on
/// the end of the last message and is not written anywhere: the history before it keeps its exact bytes
/// for the provider's cache, the journal keeps `process_ended`, and no gateway has to accept a system
/// message in the middle of a conversation. Returns how far these messages have seen the journal, which
/// `provider_request` records as `viewThroughSeq`.
pub fn deliver_ended(records: &[Value], messages: &mut [Value]) -> u64 {
    let ended = ended_untold(records);
    if !ended.is_empty() {
        let note = ended_note(&ended);
        if let Some(last) = messages.last_mut() {
            match last.get_mut("content") {
                Some(Value::String(text)) => {
                    text.push_str("\n\n");
                    text.push_str(&note);
                }
                Some(Value::Array(blocks)) => {
                    blocks.push(json!({"type":"text","text":note}));
                }
                _ => last["content"] = json!(note),
            }
        }
    }
    records
        .last()
        .and_then(|record| record["seq"].as_u64())
        .unwrap_or(0)
}

/// One supervised process and its saved output.
pub struct Process {
    pub id: String,
    pub session_id: String,
    pub command: String,
    pub cwd: String,
    pub shell: String,
    pub started_at: String,
    pub log: PathBuf,
    pub bytes: AtomicU64,
    pub running: AtomicBool,
    /// Set when the user (or a chat stop) ended it rather than the program itself.
    pub stopped: AtomicBool,
    pub exit: Mutex<Option<i32>>,
    /// Serializes the two output pipes' appends, so the cap is exact and a chunk
    /// from one pipe is not cut by the other.
    write_lock: Mutex<()>,
    kill: Mutex<Option<KillHandle>>,
}

impl Process {
    pub fn new(
        id: String,
        session_id: String,
        command: String,
        cwd: String,
        shell: String,
        log: PathBuf,
    ) -> Self {
        Self {
            id,
            session_id,
            command,
            cwd,
            shell,
            started_at: crate::time::iso_now(),
            log,
            bytes: AtomicU64::new(0),
            running: AtomicBool::new(true),
            stopped: AtomicBool::new(false),
            exit: Mutex::new(None),
            write_lock: Mutex::new(()),
            kill: Mutex::new(None),
        }
    }

    pub fn set_kill(&self, kill: KillHandle) {
        *lock(&self.kill) = Some(kill);
    }

    pub fn public(&self) -> Value {
        json!({
            "processId": self.id,
            "command": self.command,
            "cwd": self.cwd,
            "shell": self.shell,
            "startedAt": self.started_at,
            "running": self.running.load(Ordering::SeqCst),
            "stopped": self.stopped.load(Ordering::SeqCst),
            "exitCode": *lock(&self.exit),
            "bytes": self.bytes.load(Ordering::SeqCst),
            "outputCap": MAX_LOG_BYTES,
        })
    }
}

#[derive(Default)]
pub struct Processes {
    state: Mutex<HashMap<String, Arc<Process>>>,
}

impl Processes {
    pub fn new() -> Self {
        Self::default()
    }

    /// Running processes of one chat.
    pub fn running(&self, session_id: &str) -> usize {
        lock(&self.state)
            .values()
            .filter(|process| {
                process.session_id == session_id && process.running.load(Ordering::SeqCst)
            })
            .count()
    }

    /// Running processes of every chat (an update's install would end them).
    pub fn running_total(&self) -> usize {
        lock(&self.state)
            .values()
            .filter(|process| process.running.load(Ordering::SeqCst))
            .count()
    }

    /// Register a started process. Refuses past [`MAX_PER_CHAT`]; finished entries
    /// are dropped first so a chat that starts many short-lived watchers keeps no
    /// unbounded map (their journal records and saved output remain).
    pub fn register(&self, process: Arc<Process>) -> Result<(), String> {
        let mut state = lock(&self.state);
        state.retain(|_, existing| {
            existing.session_id != process.session_id || existing.running.load(Ordering::SeqCst)
        });
        let running = state
            .values()
            .filter(|existing| {
                existing.session_id == process.session_id && existing.running.load(Ordering::SeqCst)
            })
            .count();
        if running >= MAX_PER_CHAT {
            return Err(format!(
                "At most {MAX_PER_CHAT} background processes may run in one chat. Stop one first."
            ));
        }
        if state.contains_key(&process.id) {
            return Err("Duplicate process id".into());
        }
        state.insert(process.id.clone(), process);
        Ok(())
    }

    /// Whether this app run still holds a record for `id` (running or finished).
    pub fn contains(&self, id: &str) -> bool {
        lock(&self.state).contains_key(id)
    }

    fn owned(&self, session_id: &str, id: &str) -> Result<Arc<Process>, String> {
        lock(&self.state)
            .get(id)
            .filter(|process| process.session_id == session_id)
            .cloned()
            .ok_or(NO_SUCH_PROCESS.into())
    }

    /// This chat's processes, newest first.
    pub fn list(&self, session_id: &str) -> Vec<Value> {
        let mut processes: Vec<Arc<Process>> = lock(&self.state)
            .values()
            .filter(|process| process.session_id == session_id)
            .cloned()
            .collect();
        processes.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        processes.iter().map(|process| process.public()).collect()
    }

    /// Every chat's processes this app run knows of, each naming its chat, the running ones first.
    pub fn all(&self) -> Vec<Value> {
        let mut processes: Vec<Arc<Process>> = lock(&self.state).values().cloned().collect();
        processes.sort_by(|a, b| {
            let running = |process: &Process| process.running.load(Ordering::SeqCst);
            running(b)
                .cmp(&running(a))
                .then_with(|| b.started_at.cmp(&a.started_at))
        });
        processes
            .iter()
            .map(|process| {
                let mut public = process.public();
                public["sessionId"] = json!(process.session_id);
                public
            })
            .collect()
    }

    /// The public list with the chat it belongs to, for the UI push.
    pub fn payload(&self, session_id: &str) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert("sessionId".into(), json!(session_id));
        payload.insert("processes".into(), json!(self.list(session_id)));
        payload
    }

    /// Read saved output from a byte cursor.
    pub fn read(&self, session_id: &str, id: &str, cursor: u64) -> Result<Value, String> {
        let process = self.owned(session_id, id)?;
        let total = process.bytes.load(Ordering::SeqCst);
        let (data, cursor) = read_chunk(&process.log, cursor, total)?;
        Ok(json!({
            "processId": process.id,
            "data": data,
            "cursor": cursor,
            "bytes": total,
            "running": process.running.load(Ordering::SeqCst),
            "exitCode": *lock(&process.exit),
            "hasMore": cursor < total,
        }))
    }

    /// The same read for a process this app run may no longer hold: a finished one gives its place to
    /// the next one started, and none survives a restart, but the output stays in the chat's own
    /// folder. Only a whole process id can name a file, so an id cannot point anywhere else.
    pub fn read_or_saved(
        &self,
        session_id: &str,
        output_dir: Option<&Path>,
        id: &str,
        cursor: u64,
    ) -> Result<Value, String> {
        if self.owned(session_id, id).is_ok() {
            return self.read(session_id, id, cursor);
        }
        let output_dir = output_dir.ok_or(NO_SUCH_PROCESS)?;
        let is_process_id = uuid::Uuid::parse_str(id)
            .is_ok_and(|parsed| parsed.hyphenated().to_string() == id.to_ascii_lowercase());
        if !is_process_id {
            return Err(NO_SUCH_PROCESS.into());
        }
        let log = output_dir.join(format!("process-{id}.log"));
        let total = std::fs::metadata(&log)
            .map_err(|_| NO_SUCH_PROCESS.to_owned())?
            .len();
        let (data, cursor) = read_chunk(&log, cursor, total)?;
        Ok(json!({
            "processId": id,
            "data": data,
            "cursor": cursor,
            "bytes": total,
            "running": false,
            "exitCode": null,
            "hasMore": cursor < total,
        }))
    }

    /// End one process. Best effort: the kill is issued and the entry is marked
    /// stopped at once; the monitor task records the exit and cleans the sandbox.
    pub fn stop(&self, session_id: &str, id: &str) -> Result<Value, String> {
        let process = self.owned(session_id, id)?;
        process.stopped.store(true, Ordering::SeqCst);
        if let Some(kill) = lock(&process.kill).take() {
            kill.kill_tree_force();
        }
        process.running.store(false, Ordering::SeqCst);
        Ok(process.public())
    }

    /// A chat is stopped or deleted: every process it started ends.
    pub fn stop_session(&self, session_id: &str) -> Vec<String> {
        let mut ids = Vec::new();
        for process in lock(&self.state).values() {
            if process.session_id != session_id || !process.running.load(Ordering::SeqCst) {
                continue;
            }
            process.stopped.store(true, Ordering::SeqCst);
            if let Some(kill) = lock(&process.kill).take() {
                kill.kill_tree_force();
            }
            process.running.store(false, Ordering::SeqCst);
            ids.push(process.id.clone());
        }
        ids
    }

    /// The app is quitting.
    pub fn stop_all(&self) {
        for process in lock(&self.state).values() {
            if !process.running.load(Ordering::SeqCst) {
                continue;
            }
            process.stopped.store(true, Ordering::SeqCst);
            if let Some(kill) = lock(&process.kill).take() {
                kill.kill_tree_force();
            }
            process.running.store(false, Ordering::SeqCst);
        }
    }
}

/// Append one chunk to a process's log, honouring the cap. Bytes past the cap are
/// dropped (the pipe keeps draining, so the program is never blocked by us) and
/// the count in the process is what the log really holds.
pub fn append(process: &Process, chunk: &[u8]) -> Result<usize, String> {
    let _guard = lock(&process.write_lock);
    let written = process.bytes.load(Ordering::SeqCst);
    let room = MAX_LOG_BYTES.saturating_sub(written) as usize;
    let take = room.min(chunk.len());
    if take > 0 {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&process.log)
            .map_err(|e| e.to_string())?;
        file.write_all(&chunk[..take]).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
        process.bytes.fetch_add(take as u64, Ordering::SeqCst);
    }
    Ok(take)
}

/// The log file of one new process, created empty in the chat's output folder.
pub fn log_file(output_dir: &Path, id: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let path = output_dir.join(format!("process-{id}.log"));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests;
