//! `GET_NATIVE_MONITOR`: what the built-in agent is doing, for the monitor page in Settings.
//!
//! Nothing is collected for it. The live part is what the runtime already holds (its runs, MCP
//! servers, background processes, the queue); the history is the journals, which are the record and
//! are only read. Nothing leaves the machine and nothing is written.
//!
//! The page asks every few seconds and a journal can be very large, so each journal is read once:
//! a chat keeps its place, and a poll reads only what was appended since. The places live in memory
//! and are dropped for a chat that left the list. A first read that runs out of the poll's time goes
//! on at the next one, and the answer says so (`scanning`).
use super::usage_report::{next_line, Request, Totals, CLOCK_EVERY_LINES, READ_BUFFER};
use super::{lock, search, NativeRuntime};
use crate::tasks::RuntimeTaskState;
use crate::time;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// How long one poll may spend reading journals.
const BUDGET: Duration = Duration::from_millis(400);
/// Chats listed besides the running ones.
const MAX_RECENT: usize = 8;
const MAX_ERRORS: usize = 10;
const MAX_ERROR_CHARS: usize = 500;
/// A line is parsed only when it holds one of these. A journal is mostly streamed text.
const NEEDLES: [&[u8]; 5] = [
    b"\"turn_",
    b"\"provider_",
    b"\"usage\"",
    b"\"error\"",
    b"\"goal_",
];

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    event: Event,
}

/// Only what the monitor shows: the rest of an event (a turn's text, say) is skipped unread.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    #[serde(rename = "type")]
    event_type: Option<String>,
    request_id: Option<String>,
    usage: Option<Value>,
    status: Option<Value>,
    message: Option<Value>,
    purpose: Option<Value>,
    kind: Option<Value>,
    attempt: Option<Value>,
    retry_at: Option<i64>,
    goal_id: Option<String>,
    turns_used: Option<u64>,
}

#[derive(Default)]
struct Scan {
    offset: u64,
    turns: u64,
    last_turn_status: Option<Value>,
    retries: u64,
    recoveries: u64,
    /// The wait of the turn in progress; a turn that ended is waiting for nothing.
    wait: Option<Value>,
    retry_at: Option<i64>,
    requests: HashMap<String, Request>,
    unnamed_requests: Totals,
    goal: Option<Goal>,
    last_error: Option<(String, Option<String>)>,
    unreadable: bool,
}

struct Goal {
    id: String,
    status: String,
    turns_used: u64,
}

impl Scan {
    fn observe(&mut self, line: &[u8]) {
        let Ok(record) = serde_json::from_slice::<Line>(line) else {
            return;
        };
        let event = record.event;
        match event.event_type.as_deref() {
            Some("turn_started") => self.turns += 1,
            Some("turn_ended") => {
                self.last_turn_status = event.status;
                self.wait = None;
                self.retry_at = None;
            }
            Some("provider_retry") => self.retries += 1,
            Some("provider_recovery") => {
                self.recoveries += 1;
                self.retry_at = event.retry_at;
                self.wait = Some(json!({
                    "purpose": event.purpose,
                    "kind": event.kind,
                    "attempt": event.attempt,
                    "retryAt": event.retry_at,
                    "message": event.message.as_ref().and_then(Value::as_str).map(short),
                }));
            }
            Some("usage") => {
                let Some(usage) = event.usage else {
                    return;
                };
                match event.request_id {
                    // One request can report in several frames; the last value of each field wins.
                    Some(id) => self.requests.entry(id).or_default().observe(&usage, None),
                    None => {
                        let mut request = Request::default();
                        request.observe(&usage, None);
                        self.unnamed_requests.add(&request);
                    }
                }
            }
            Some("error") => {
                if let Some(message) = event.message.as_ref().and_then(Value::as_str) {
                    self.last_error = Some((short(message), record.timestamp));
                }
            }
            Some("goal_set") => {
                self.goal = event.goal_id.map(|id| Goal {
                    id,
                    status: "active".into(),
                    turns_used: 0,
                });
            }
            Some("goal_updated") => {
                if let Some(goal) = self
                    .goal
                    .as_mut()
                    .filter(|goal| event.goal_id.as_deref() == Some(goal.id.as_str()))
                {
                    if let Some(status) = event.status.as_ref().and_then(Value::as_str) {
                        status.clone_into(&mut goal.status);
                    }
                    goal.turns_used = event.turns_used.unwrap_or(goal.turns_used);
                }
                if self
                    .goal
                    .as_ref()
                    .is_some_and(|goal| goal.status == "cleared")
                {
                    self.goal = None;
                }
            }
            _ => {}
        }
    }

    fn totals(&self) -> Totals {
        let mut totals = self.unnamed_requests;
        for request in self.requests.values() {
            totals.add(request);
        }
        totals
    }
}

fn short(message: &str) -> String {
    message.chars().take(MAX_ERROR_CHARS).collect()
}

fn may_matter(line: &[u8]) -> bool {
    NEEDLES
        .iter()
        .any(|needle| line.windows(needle.len()).any(|window| window == *needle))
}

/// Read what was appended since the last poll. `false` when the time ran out first.
fn advance(scan: &mut Scan, journal: &Path, length: u64, deadline: Instant) -> bool {
    // Shorter than what was read: it is not the same file any more.
    if length < scan.offset {
        *scan = Scan::default();
    }
    if length == scan.offset {
        return true;
    }
    let opened = std::fs::File::open(journal).and_then(|mut file| {
        file.seek(SeekFrom::Start(scan.offset))?;
        Ok(file)
    });
    let Ok(file) = opened else {
        scan.unreadable = true;
        return true;
    };
    scan.unreadable = false;
    let mut reader = BufReader::with_capacity(READ_BUFFER, file);
    let mut line = Vec::new();
    let mut until_clock = CLOCK_EVERY_LINES;
    loop {
        until_clock -= 1;
        if until_clock == 0 {
            until_clock = CLOCK_EVERY_LINES;
            if Instant::now() >= deadline {
                return false;
            }
        }
        match next_line(&mut reader, &mut line) {
            Ok(Some((consumed, oversized))) => {
                // A line still being written is read when it has its end.
                if !oversized && line.last() != Some(&b'\n') {
                    return true;
                }
                scan.offset += consumed as u64;
                if !oversized && may_matter(&line) {
                    scan.observe(&line);
                }
            }
            Ok(None) => return true,
            Err(_) => {
                scan.unreadable = true;
                return true;
            }
        }
    }
}

struct Chat {
    id: String,
    project: PathBuf,
    journal: PathBuf,
    length: u64,
    modified: Option<SystemTime>,
}

/// The places in each journal, by journal.
#[derive(Default)]
pub(super) struct Monitor {
    scans: Mutex<HashMap<PathBuf, Scan>>,
}

impl NativeRuntime {
    /// Every chat's journal is looked at, and the running ones and the latest few are listed.
    pub(crate) fn monitor(&self) -> Result<Value, String> {
        self.monitor_within(BUDGET)
    }

    fn monitor_within(&self, budget: Duration) -> Result<Value, String> {
        let deadline = Instant::now() + budget;
        let now_ms = time::now_millis();
        let running = lock(&self.runs).clone();
        let mut chats = Vec::new();
        for project in self.store.project_directories()? {
            if !search::is_plain(&project) {
                continue;
            }
            for (id, journal) in search::sessions_in(&project) {
                let Ok(metadata) = std::fs::metadata(&journal) else {
                    continue;
                };
                chats.push(Chat {
                    id,
                    project: project.clone(),
                    journal,
                    length: metadata.len(),
                    modified: metadata.modified().ok(),
                });
            }
        }
        let chat_count = chats.len();
        chats.sort_by(|a, b| {
            running
                .contains_key(&b.id)
                .cmp(&running.contains_key(&a.id))
                .then_with(|| b.modified.cmp(&a.modified))
                .then_with(|| a.id.cmp(&b.id))
        });
        let listed = running.len().saturating_add(MAX_RECENT);
        chats.truncate(listed);

        let mut scans = lock(&self.monitor.scans);
        scans.retain(|journal, _| chats.iter().any(|chat| &chat.journal == journal));
        let mut rows = Vec::with_capacity(chats.len());
        let mut errors = Vec::new();
        let mut scanning = false;
        for chat in &chats {
            let scan = scans.entry(chat.journal.clone()).or_default();
            let finished = advance(scan, &chat.journal, chat.length, deadline);
            scanning |= !finished;
            let metadata: Value = std::fs::read(chat.project.join(&chat.id).join("metadata.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or(Value::Null);
            let title = search::title_of(&chat.project, &chat.id);
            let run = running.get(&chat.id);
            let waiting = run.is_some() && scan.retry_at.is_some_and(|at| at > now_ms);
            let totals = scan.totals();
            let mut row = json!({
                "sessionId": chat.id,
                "cwd": metadata["cwd"],
                "title": title,
                "parentSessionId": metadata["delegation"]["rootSessionId"],
                "running": run.is_some(),
                "mode": run.map(|run| lock(&run.mode).clone()),
                "turns": scan.turns,
                "lastTurnStatus": scan.last_turn_status,
                "retries": scan.retries,
                "recoveries": scan.recoveries,
                "waiting": waiting,
                "wait": if waiting { scan.wait.clone() } else { None },
                "goal": scan.goal.as_ref().map(|goal| json!({
                    "status": goal.status,
                    "turnsUsed": goal.turns_used,
                    "outageAttempts": self.goal_outage_attempts(&chat.id),
                })),
                "lastError": scan.last_error.as_ref().map(|(message, at)| json!({
                    "message": message,
                    "at": at,
                })),
                "journal": {
                    "bytes": chat.length,
                    "modifiedAt": chat.modified.and_then(modified_ms).map(time::iso_from_millis),
                    "scanning": !finished,
                    "unreadable": scan.unreadable,
                },
            });
            totals.write(&mut row);
            if let Some((message, at)) = &scan.last_error {
                errors.push(json!({
                    "sessionId": chat.id,
                    "title": title,
                    "message": message,
                    "at": at,
                }));
            }
            rows.push(row);
        }
        drop(scans);
        errors.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
        errors.truncate(MAX_ERRORS);

        let tasks = self.tasks.limiter().snapshot();
        let holding = tasks
            .tasks
            .iter()
            .filter(|task| !matches!(task.state, RuntimeTaskState::Queued))
            .count();
        Ok(json!({
            "status": "ok",
            "at": time::iso_from_millis(now_ms),
            "running": running.len(),
            "chats": rows,
            "chatCount": chat_count,
            "scanning": scanning,
            "errors": errors,
            "queue": {
                "limit": tasks.limit,
                "active": holding,
                "queued": tasks.tasks.len() - holding,
            },
            "mcp": self.monitor_mcp(),
            "processes": self.processes.all(),
        }))
    }

    /// Name and state of each server: never its `config`, which can hold an environment's secrets.
    fn monitor_mcp(&self) -> Value {
        match self.mcp.get() {
            Ok(view) => {
                let servers = view["servers"]
                    .as_array()
                    .map(|servers| {
                        servers
                            .iter()
                            .map(|server| {
                                json!({
                                    "id": server["id"],
                                    "name": server["name"],
                                    "enabled": server["enabled"],
                                    "status": server["status"],
                                    "tools": server["tools"].as_array().map(Vec::len),
                                    "error": server["error"].as_str().map(short),
                                })
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                json!({ "servers": servers })
            }
            Err(error) => json!({ "servers": [], "error": error }),
        }
    }
}

fn modified_ms(modified: SystemTime) -> Option<i64> {
    let since = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestRig;
    use std::io::Write;

    const CHAT: &str = "chat-1";

    fn journal_of(rig: &TestRig, cwd: &str, id: &str) -> PathBuf {
        let dir = rig.services.native.store.directory(cwd, id).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("metadata.json"), json!({ "cwd": cwd }).to_string()).unwrap();
        dir.join("journal.jsonl")
    }

    fn line(event: Value) -> String {
        format!(
            "{}\n",
            json!({ "timestamp": "2026-11-03T10:00:00.000Z", "runId": "r", "event": event })
        )
    }

    fn append(journal: &Path, text: &str) {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(journal)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }

    fn snapshot(rig: &TestRig) -> Value {
        rig.services
            .native
            .monitor_within(Duration::from_secs(30))
            .unwrap()
    }

    fn the_chat(view: &Value) -> Value {
        view["chats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|chat| chat["sessionId"] == CHAT)
            .expect("the chat is listed")
            .clone()
    }

    #[tokio::test]
    async fn turns_retries_cache_and_errors_come_from_the_journal() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        let body: String = [
            json!({"type":"turn_started","content":"the \"error\" word in a message"}),
            json!({"type":"provider_retry","requestId":"a","purpose":"turn","attempt":1,"delaySeconds":2,"status":503,"reason":"http"}),
            json!({"type":"usage","requestId":"a","usage":{"prompt_tokens":100}}),
            // The same request again: the last value of each field, once.
            json!({"type":"usage","requestId":"a","usage":{"prompt_tokens":1000,"prompt_tokens_details":{"cached_tokens":250}}}),
            json!({"type":"error","message":"Provider said no"}),
            json!({"type":"turn_ended","status":"failed"}),
        ]
        .into_iter()
        .map(line)
        .collect();
        append(&journal, &body);

        let chat = the_chat(&snapshot(&rig));
        assert_eq!(chat["turns"], 1);
        assert_eq!(chat["lastTurnStatus"], "failed");
        assert_eq!(chat["retries"], 1);
        assert_eq!(chat["requests"], 1);
        assert_eq!(chat["promptTokens"], 1000);
        assert_eq!(chat["cachedPromptTokens"], 250);
        assert_eq!(chat["cacheReported"], 1);
        assert_eq!(chat["lastError"]["message"], "Provider said no");
        assert_eq!(chat["running"], false);
        assert_eq!(chat["journal"]["bytes"], body.len() as u64);
    }

    /// Zero is a cache that was never hit; `cacheReported: 0` is a provider that did not say.
    #[tokio::test]
    async fn a_provider_that_says_nothing_about_its_cache_is_not_a_zero() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        append(
            &journal,
            &line(json!({"type":"usage","requestId":"a","usage":{"prompt_tokens":10}})),
        );
        let chat = the_chat(&snapshot(&rig));
        assert_eq!(chat["cacheReported"], 0);
        assert_eq!(chat["promptTokens"], 10);
    }

    #[tokio::test]
    async fn what_is_appended_is_counted_once_and_half_a_line_waits() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        append(&journal, &line(json!({"type":"turn_started"})));
        assert_eq!(the_chat(&snapshot(&rig))["turns"], 1);
        assert_eq!(the_chat(&snapshot(&rig))["turns"], 1);

        let next = line(json!({"type":"turn_started"}));
        let (head, tail) = next.split_at(10);
        append(&journal, head);
        assert_eq!(the_chat(&snapshot(&rig))["turns"], 1);
        append(&journal, tail);
        assert_eq!(the_chat(&snapshot(&rig))["turns"], 2);
    }

    #[tokio::test]
    async fn a_journal_that_got_shorter_is_read_again() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        let turn = line(json!({"type":"turn_started"}));
        append(&journal, &turn.repeat(3));
        assert_eq!(the_chat(&snapshot(&rig))["turns"], 3);
        std::fs::write(&journal, &turn).unwrap();
        assert_eq!(the_chat(&snapshot(&rig))["turns"], 1);
    }

    #[tokio::test]
    async fn out_of_time_the_first_read_goes_on_at_the_next_poll() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        // More lines than pass between two looks at the clock.
        append(
            &journal,
            &line(json!({"type":"turn_started"})).repeat(CLOCK_EVERY_LINES as usize * 3),
        );
        let first = rig.services.native.monitor_within(Duration::ZERO).unwrap();
        assert_eq!(first["scanning"], true);
        let chat = the_chat(&first);
        assert_eq!(chat["journal"]["scanning"], true);
        assert!(chat["turns"].as_u64().unwrap() < CLOCK_EVERY_LINES as u64 * 3);

        let second = snapshot(&rig);
        assert_eq!(second["scanning"], false);
        assert_eq!(the_chat(&second)["turns"], CLOCK_EVERY_LINES as u64 * 3);
    }

    #[tokio::test]
    async fn an_ended_chat_waits_for_nothing_and_a_cleared_goal_is_gone() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        let later = time::now_millis() + 60_000;
        append(
            &journal,
            &[
                json!({"type":"goal_set","goalId":"g","objective":"secret plan","status":"active","turnsUsed":0}),
                json!({"type":"goal_updated","goalId":"g","status":"paused","turnsUsed":3}),
                json!({"type":"provider_recovery","phase":"waiting","purpose":"turn","kind":"rate","attempt":1,"delaySeconds":60,"retryAt":later,"message":"busy"}),
            ]
            .into_iter()
            .map(line)
            .collect::<String>(),
        );
        let chat = the_chat(&snapshot(&rig));
        assert_eq!(chat["recoveries"], 1);
        assert_eq!(chat["goal"]["status"], "paused");
        assert_eq!(chat["goal"]["turnsUsed"], 3);
        // A record of a wait with no run behind it is not a wait.
        assert_eq!(chat["waiting"], false);
        assert_eq!(chat["wait"], Value::Null);

        append(
            &journal,
            &line(json!({"type":"goal_updated","goalId":"g","status":"cleared","turnsUsed":3})),
        );
        assert_eq!(the_chat(&snapshot(&rig))["goal"], Value::Null);
    }

    #[tokio::test]
    async fn only_the_latest_chats_are_listed_and_the_rest_are_counted() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        for n in 0..MAX_RECENT + 3 {
            let journal = journal_of(&rig, &cwd, &format!("chat-{n}"));
            append(&journal, &line(json!({"type":"turn_started"})));
        }
        let view = snapshot(&rig);
        assert_eq!(view["chatCount"], MAX_RECENT + 3);
        assert_eq!(view["chats"].as_array().unwrap().len(), MAX_RECENT);
    }

    #[tokio::test]
    async fn an_error_is_short_and_the_newest_comes_first() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let old = journal_of(&rig, &cwd, "chat-old");
        let new = journal_of(&rig, &cwd, "chat-new");
        append(
            &old,
            "{\"timestamp\":\"2026-11-01T00:00:00.000Z\",\"event\":{\"type\":\"error\",\"message\":\"old\"}}\n",
        );
        append(
            &new,
            &format!(
                "{{\"timestamp\":\"2026-11-02T00:00:00.000Z\",\"event\":{{\"type\":\"error\",\"message\":\"{}\"}}}}\n",
                "x".repeat(MAX_ERROR_CHARS * 2)
            ),
        );
        let view = snapshot(&rig);
        let errors = view["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0]["sessionId"], "chat-new");
        assert_eq!(
            errors[0]["message"].as_str().unwrap().chars().count(),
            MAX_ERROR_CHARS
        );
    }

    /// What can hold a key is on disk and in the MCP config; none of it may reach the page.
    #[tokio::test]
    async fn no_secret_reaches_the_answer_and_no_file_is_written() {
        let rig = TestRig::new();
        let cwd = rig.project_dir("p");
        let journal = journal_of(&rig, &cwd, CHAT);
        append(
            &journal,
            &line(json!({"type":"turn_started","content":"sk-test-in-a-message"})),
        );
        rig.services
            .native
            .mcp
            .mutate(
                "create",
                &json!({
                    "name": "server",
                    "config": {
                        "type": "stdio",
                        "command": std::env::current_exe().unwrap(),
                        "args": ["--token=sk-test-in-the-config"],
                        "cwd": cwd,
                        "env": {},
                    },
                }),
            )
            .unwrap();
        let before = std::fs::metadata(&journal).unwrap().len();
        let view = snapshot(&rig);
        assert_eq!(view["mcp"]["servers"][0]["name"], "server");
        let text = view.to_string();
        assert!(!text.contains("sk-test"), "{text}");
        assert_eq!(std::fs::metadata(&journal).unwrap().len(), before);
    }
}
