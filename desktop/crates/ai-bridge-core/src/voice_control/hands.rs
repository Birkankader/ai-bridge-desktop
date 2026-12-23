//! The connection to the helper that sees and moves the desktop
//! (`ai-bridge-agent-tools voice-control`): JSON-RPC over its stdio, several calls at once, and what
//! the user does with the mouse and keyboard as it happens.

use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

/// The longest one call may take: a recording of a minute and what comes after it.
const CALL_TIMEOUT: Duration = Duration::from_secs(90);
pub const HELPER_COMMAND: &str = "voice-control";
const GONE: &str = "The helper program that controls the computer has ended.";

/// What one call answered.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub data: Value,
    /// A picture as a `data:` URL.
    pub picture: Option<String>,
}

/// The mouse, the keyboard and the eyes.
#[async_trait]
pub trait Hands: Send + Sync {
    async fn call(&self, tool: &str, arguments: Value) -> Result<Seen, String>;
    /// Ends what runs now and lets go of every key and button. Does not wait.
    fn release(&self);
    fn alive(&self) -> bool {
        true
    }
}

type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Seen, String>>>>>;

pub struct HelperHands {
    /// `None` once closed: the helper ends at the end of its input, letting go of everything.
    out: Mutex<Option<mpsc::UnboundedSender<String>>>,
    waiting: Waiting,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    _child: tokio::process::Child,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl HelperHands {
    /// Starts the helper. What the user does arrives on the second value, once `watch` was called.
    pub fn start(program: &Path) -> Result<(Self, mpsc::UnboundedReceiver<Value>), String> {
        let mut command = tokio::process::Command::new(program);
        command
            .arg(HELPER_COMMAND)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command
            .spawn()
            .map_err(|e| format!("The helper program could not be started: {e}"))?;
        let mut stdin = child.stdin.take().ok_or(GONE)?;
        let stdout = child.stdout.take().ok_or(GONE)?;
        let (out, mut lines) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(line) = lines.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        let waiting: Waiting = Default::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (told, inputs) = mpsc::unbounded_channel();
        tokio::spawn({
            let (waiting, alive) = (waiting.clone(), alive.clone());
            async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let Ok(message) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    match message["id"].as_u64() {
                        Some(id) => {
                            if let Some(sender) = lock(&waiting).remove(&id) {
                                let _ = sender.send(answer(&message));
                            }
                        }
                        None if message["method"].is_string() => {
                            let _ = told.send(message["params"].clone());
                        }
                        None => {}
                    }
                }
                alive.store(false, Ordering::Release);
                lock(&waiting).clear();
            }
        });
        let hands = Self {
            out: Mutex::new(Some(out)),
            waiting,
            next: AtomicU64::new(1),
            alive,
            _child: child,
        };
        hands.send(
            0,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"ai-bridge","version":env!("CARGO_PKG_VERSION")}}),
        );
        Ok((hands, inputs))
    }

    fn send(&self, id: u64, method: &str, params: Value) {
        let line = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        if let Some(out) = lock(&self.out).as_ref() {
            let _ = out.send(format!("{line}\n"));
        }
    }

    /// Ends the helper once it has read what was sent.
    pub fn close(&self) {
        lock(&self.out).take();
    }
}

fn answer(message: &Value) -> Result<Seen, String> {
    if let Some(error) = message["error"]["message"].as_str() {
        return Err(error.to_owned());
    }
    let result = &message["result"];
    let content = result["content"].as_array().cloned().unwrap_or_default();
    let said = content
        .iter()
        .find_map(|part| part["text"].as_str())
        .unwrap_or_default();
    if result["isError"] == true {
        return Err(said.to_owned());
    }
    let picture = content
        .iter()
        .find(|part| part["type"] == "image")
        .map(|p| {
            format!(
                "data:{};base64,{}",
                p["mimeType"].as_str().unwrap_or("image/png"),
                p["data"].as_str().unwrap_or_default()
            )
        });
    Ok(Seen {
        data: serde_json::from_str(said).unwrap_or(Value::Null),
        picture,
    })
}

#[async_trait]
impl Hands for HelperHands {
    async fn call(&self, tool: &str, arguments: Value) -> Result<Seen, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, answered) = oneshot::channel();
        lock(&self.waiting).insert(id, sender);
        if !self.alive() {
            lock(&self.waiting).remove(&id);
            return Err(GONE.into());
        }
        self.send(
            id,
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        match tokio::time::timeout(CALL_TIMEOUT, answered).await {
            Ok(Ok(seen)) => seen,
            Ok(Err(_)) => Err(GONE.into()),
            Err(_) => {
                lock(&self.waiting).remove(&id);
                Err("The computer did not answer in time.".into())
            }
        }
    }

    fn release(&self) {
        self.send(
            0,
            "tools/call",
            json!({ "name": "release", "arguments": {} }),
        );
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_data_a_picture_or_a_reason() {
        let seen = answer(&json!({"id":1,"result":{"content":[
            {"type":"text","text":"{\"a\":1}"},{"type":"image","data":"QUJD","mimeType":"image/jpeg"}]}}))
        .unwrap();
        assert_eq!(seen.data["a"], 1);
        assert_eq!(seen.picture.as_deref(), Some("data:image/jpeg;base64,QUJD"));
        assert_eq!(
            answer(&json!({"result":{"content":[{"type":"text","text":"no"}],"isError":true}}))
                .unwrap_err(),
            "no"
        );
    }

    #[tokio::test]
    async fn a_program_that_is_not_there_says_so() {
        assert!(HelperHands::start(Path::new("no-such-helper-program")).is_err());
    }
}
