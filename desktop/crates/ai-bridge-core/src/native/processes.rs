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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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
            .ok_or("No such background process in this chat".into())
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
        let mut cursor = cursor.min(total);
        let mut data = Vec::new();
        let mut file = std::fs::File::open(&process.log).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(cursor))
            .map_err(|e| e.to_string())?;
        file.take(MAX_READ_BYTES as u64)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        cursor += data.len() as u64;
        Ok(json!({
            "processId": process.id,
            "data": String::from_utf8_lossy(&data),
            "cursor": cursor,
            "bytes": total,
            "running": process.running.load(Ordering::SeqCst),
            "exitCode": *lock(&process.exit),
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
