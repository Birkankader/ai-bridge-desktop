//! The turn inspector: one turn of a built-in chat as an ordered list of model requests, tool calls and
//! other steps, with totals (`GET_NATIVE_TURNS`, `GET_NATIVE_TURN_TRACE`, `GET_NATIVE_TURN_RECORDS`).
//!
//! Nothing is collected and nothing is written. The journal is the record; this module reads the byte
//! range of one turn line by line (`Store::turn_range`), parses only lines that can matter into a small
//! struct that skips every other field (a provider frame's `provider.raw` is never held), and folds them
//! into a derived summary. The summary is a view: every step names the `seq` of the records it was
//! computed from, and `GET_NATIVE_TURN_RECORDS` serves those records whole and unedited, so each number
//! can be checked against its source.
//!
//! The field names read here are the ones the emitters write: `provider.rs` (`provider_request`,
//! `provider_retry`, `provider_frame`, `usage`), `turn_recovery.rs` (`provider_recovery`) and `mod.rs`
//! (`provider_message`, the `tool_*` and `permission_*` records, `turn_ended`); `NativeRuntime::emit`, which
//! every one of them goes through, says so. A test builds its journal from the same `json!` shapes: when an
//! emitter renames a field or changes its type here, a record fails to parse and its step is missing.
use super::usage_report::{Request, READ_BUFFER};
use super::{lock, NativeRuntime};
use crate::time;
use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

/// Turns the picker lists, newest first.
const MAX_TURNS: usize = 500;
/// Steps one answer lists; the rest is counted.
const MAX_STEPS: usize = 2000;
/// How much of one turn is read.
const MAX_BYTES: u64 = 512 * 1024 * 1024;
/// A line above this is passed over unread; a tool result of a few MB still fits.
const MAX_LINE: usize = 32 * 1024 * 1024;
/// Records one `GET_NATIVE_TURN_RECORDS` asks for.
pub(crate) const MAX_SEQS: usize = 64;
const PREVIEW_CHARS: usize = 80;
const LABEL_CHARS: usize = 200;
const ERROR_CHARS: usize = 300;
/// Retries and usage records one request step remembers by `seq`.
const MAX_RETRY_SEQS: usize = 20;
/// A line is parsed only when it holds one of these. A journal is mostly streamed text.
const NEEDLES: [&[u8]; 13] = [
    b"\"turn_",
    b"\"provider_",
    b"\"usage\"",
    b"\"tool_",
    b"\"permission_",
    b"\"auto_continue\"",
    b"\"context_trimmed\"",
    b"\"model_switched\"",
    b"\"delegation_",
    b"\"compaction",
    b"\"hook_context\"",
    b"\"error\"",
    b"\"prompt_blocked\"",
];

/// The bounds of one trace. Tests shrink them.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub max_steps: usize,
    pub max_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_steps: MAX_STEPS,
            max_bytes: MAX_BYTES,
        }
    }
}

#[derive(Deserialize)]
struct Line {
    seq: u64,
    #[serde(rename = "runId", default)]
    run_id: String,
    timestamp: Option<String>,
    event: Event,
}

/// Only what the inspector shows. `provider`, a tool's `arguments` and the rest of a record are skipped
/// unread, and a result's `content` is kept as the text it was written in, so its size is exact.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    #[serde(rename = "type")]
    event_type: Option<String>,
    request_id: Option<String>,
    purpose: Option<String>,
    protocol: Option<String>,
    model: Option<String>,
    message_count: Option<u64>,
    context_json_bytes: Option<u64>,
    attempt: Option<u64>,
    delay_seconds: Option<u64>,
    status: Option<Value>,
    reason: Option<Value>,
    usage: Option<Value>,
    message: Option<Value>,
    tool_call_id: Option<String>,
    name: Option<String>,
    preview: Option<Value>,
    content: Option<Box<RawValue>>,
    is_error: Option<bool>,
    outcome: Option<String>,
    approved: Option<bool>,
    cancelled: Option<bool>,
    task: Option<Task>,
    mode: Option<String>,
    early: Option<bool>,
}

#[derive(Deserialize)]
struct Task {
    title: Option<String>,
}

#[derive(Default)]
struct Retry {
    seq: u64,
    attempt: Option<u64>,
    status: Option<Value>,
    reason: Option<Value>,
    delay_seconds: Option<u64>,
}

struct Answer {
    seq: u64,
    text_chars: usize,
    reasoning_chars: usize,
    tool_calls: usize,
}

struct RequestStep {
    seq: u64,
    at: String,
    at_ms: Option<i64>,
    request_id: String,
    purpose: String,
    model: Option<String>,
    protocol: Option<String>,
    message_count: Option<u64>,
    context_bytes: Option<u64>,
    retries: Vec<Retry>,
    first_frame_ms: Option<i64>,
    last_frame_ms: Option<i64>,
    frames: u64,
    usage_seqs: Vec<u64>,
    answer: Option<Answer>,
    answer_ms: Option<i64>,
    failure: Option<(String, Option<i64>)>,
}

struct Permission {
    requested_seq: Option<u64>,
    requested_ms: Option<i64>,
    resolved_seq: Option<u64>,
    resolved_ms: Option<i64>,
    approved: Option<bool>,
    cancelled: Option<bool>,
}

#[derive(Default)]
struct ToolStep {
    seqs: Vec<u64>,
    at: String,
    at_ms: Option<i64>,
    id: String,
    name: String,
    preview: String,
    started_ms: Option<i64>,
    result_ms: Option<i64>,
    permission: Option<Permission>,
    result: Option<ToolResult>,
}

struct ToolResult {
    is_error: bool,
    outcome: Option<String>,
    bytes: usize,
    error: Option<String>,
}

struct EventStep {
    seq: u64,
    at: String,
    at_ms: Option<i64>,
    kind: String,
    label: String,
}

enum Step {
    Request(RequestStep),
    Tool(ToolStep),
    Event(EventStep),
}

#[derive(Default)]
struct Totals {
    requests: u64,
    retries: u64,
    tool_calls: u64,
    tool_errors: u64,
    not_started: u64,
    approval_wait_ms: i64,
}

/// What a run of lines folds into.
struct Fold {
    limits: Limits,
    turn_seq: u64,
    run_id: Option<String>,
    started_at: String,
    started_ms: Option<i64>,
    ended_at: Option<String>,
    ended_ms: Option<i64>,
    ended_seq: Option<u64>,
    last_ms: Option<i64>,
    status: Option<String>,
    steps: Vec<Step>,
    omitted: u64,
    requests: HashMap<String, Option<usize>>,
    tools: HashMap<String, Option<usize>>,
    usage: HashMap<String, Request>,
    /// The newest request of each purpose that no message or failure has closed yet.
    open: HashMap<String, usize>,
    totals: Totals,
    /// A later turn started inside the range: this one is over, whatever it recorded.
    next_turn: bool,
    truncated: bool,
}

fn millis(at: &Option<String>) -> Option<i64> {
    at.as_deref().and_then(time::millis_from_iso)
}

fn cut(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

fn first_line(text: &str, chars: usize) -> String {
    cut(text.lines().next().unwrap_or("").trim(), chars)
}

/// What a card shows of a tool call: the command, the path, the address.
fn preview_label(preview: &Value) -> String {
    match preview {
        Value::String(text) => first_line(text, LABEL_CHARS),
        Value::Object(map) => [
            "command", "path", "url", "query", "pattern", "host", "title",
        ]
        .iter()
        .find_map(|key| map.get(*key).and_then(Value::as_str))
        .map(|text| first_line(text, LABEL_CHARS))
        .unwrap_or_default(),
        _ => String::new(),
    }
}

fn text_chars(value: &Value) -> usize {
    value.as_str().map_or(0, |text| text.chars().count())
}

fn push_seq(seqs: &mut Vec<u64>, seq: u64, limit: usize) {
    if seqs.len() < limit && !seqs.contains(&seq) {
        seqs.push(seq);
    }
}

fn offset(at: Option<i64>, start: Option<i64>) -> Value {
    match (at, start) {
        (Some(at), Some(start)) => json!((at - start).max(0)),
        _ => Value::Null,
    }
}

fn span(from: Option<i64>, to: Option<i64>) -> Value {
    match (from, to) {
        (Some(from), Some(to)) => json!((to - from).max(0)),
        _ => Value::Null,
    }
}

impl Fold {
    fn new(turn_seq: u64, limits: Limits) -> Self {
        Self {
            limits,
            turn_seq,
            run_id: None,
            started_at: String::new(),
            started_ms: None,
            ended_at: None,
            ended_ms: None,
            ended_seq: None,
            last_ms: None,
            status: None,
            steps: Vec::new(),
            omitted: 0,
            requests: HashMap::new(),
            tools: HashMap::new(),
            usage: HashMap::new(),
            open: HashMap::new(),
            totals: Totals::default(),
            next_turn: false,
            truncated: false,
        }
    }

    /// A place for a new step, or none once the list is full, in which case it is only counted.
    fn slot(&mut self, step: Step) -> Option<usize> {
        if self.steps.len() >= self.limits.max_steps {
            self.omitted += 1;
            return None;
        }
        self.steps.push(step);
        Some(self.steps.len() - 1)
    }

    fn event_step(&mut self, line: &Line, kind: &str, label: String) {
        let at_ms = millis(&line.timestamp);
        self.slot(Step::Event(EventStep {
            seq: line.seq,
            at: line.timestamp.clone().unwrap_or_default(),
            at_ms,
            kind: kind.to_owned(),
            label,
        }));
    }

    fn request(&mut self, index: Option<usize>) -> Option<&mut RequestStep> {
        match self.steps.get_mut(index?) {
            Some(Step::Request(step)) => Some(step),
            _ => None,
        }
    }

    /// The step of a tool call, made by the first record that names it: a call is asked about before it
    /// has an intent, and a refused call may have nothing else.
    fn tool(&mut self, line: &Line, event: &Event) -> Option<&mut ToolStep> {
        let id = event.tool_call_id.clone()?;
        let at_ms = millis(&line.timestamp);
        let index = match self.tools.get(&id) {
            Some(index) => *index,
            None => {
                self.totals.tool_calls += 1;
                let index = self.slot(Step::Tool(ToolStep {
                    at: line.timestamp.clone().unwrap_or_default(),
                    at_ms,
                    id: id.clone(),
                    ..ToolStep::default()
                }));
                self.tools.insert(id, index);
                index
            }
        };
        match self.steps.get_mut(index?) {
            Some(Step::Tool(step)) => {
                push_seq(&mut step.seqs, line.seq, MAX_SEQS);
                if let Some(name) = &event.name {
                    step.name.clone_from(name);
                }
                if step.preview.is_empty() {
                    if let Some(preview) = &event.preview {
                        step.preview = preview_label(preview);
                    }
                }
                Some(step)
            }
            _ => None,
        }
    }

    /// Whether a record another run wrote belongs to this turn all the same. An automatic compaction
    /// runs inside the turn but writes under its own id, so its started and committed records, its
    /// model request and that request's frames, retries and usage have another `runId` and are still
    /// part of what the turn did. Once the turn has ended nothing of another run is taken (a manual
    /// compaction after it is not this turn's), and a record that names no compaction and no request
    /// this turn saw is left out, as the records of any other run are.
    fn takes_foreign(&self, line: &Line) -> bool {
        if self.ended_seq.is_some() {
            return false;
        }
        let event = &line.event;
        let kind = event.event_type.as_deref().unwrap_or("");
        kind.starts_with("compaction_")
            || (kind == "provider_request" && event.purpose.as_deref() == Some("compaction"))
            || (kind.starts_with("provider_") || kind == "usage")
                && event
                    .request_id
                    .as_ref()
                    .is_some_and(|id| self.requests.contains_key(id))
    }

    fn observe(&mut self, line: Line) {
        let at_ms = millis(&line.timestamp);
        if at_ms.is_some() {
            self.last_ms = at_ms;
        }
        let Some(kind) = line.event.event_type.clone() else {
            return;
        };
        let event = &line.event;
        match kind.as_str() {
            "provider_request" => {
                let id = event.request_id.clone().unwrap_or_default();
                self.totals.requests += 1;
                let purpose = event.purpose.clone().unwrap_or_default();
                let index = self.slot(Step::Request(RequestStep {
                    seq: line.seq,
                    at: line.timestamp.clone().unwrap_or_default(),
                    at_ms,
                    request_id: id.clone(),
                    purpose: purpose.clone(),
                    model: event.model.clone(),
                    protocol: event.protocol.clone(),
                    message_count: event.message_count,
                    context_bytes: event.context_json_bytes,
                    retries: Vec::new(),
                    first_frame_ms: None,
                    last_frame_ms: None,
                    frames: 0,
                    usage_seqs: Vec::new(),
                    answer: None,
                    answer_ms: None,
                    failure: None,
                }));
                if let Some(index) = index {
                    self.open.insert(purpose, index);
                }
                self.requests.insert(id, index);
            }
            "provider_retry" => {
                self.totals.retries += 1;
                let index = event
                    .request_id
                    .as_ref()
                    .and_then(|id| self.requests.get(id).copied().flatten());
                if let Some(step) = self.request(index) {
                    if step.retries.len() < MAX_RETRY_SEQS {
                        step.retries.push(Retry {
                            seq: line.seq,
                            attempt: event.attempt,
                            status: event.status.clone(),
                            reason: event.reason.clone(),
                            delay_seconds: event.delay_seconds,
                        });
                    }
                }
            }
            "provider_frame" => {
                let index = event
                    .request_id
                    .as_ref()
                    .and_then(|id| self.requests.get(id).copied().flatten());
                if let Some(step) = self.request(index) {
                    step.frames += 1;
                    if step.first_frame_ms.is_none() {
                        step.first_frame_ms = at_ms;
                    }
                    step.last_frame_ms = at_ms.or(step.last_frame_ms);
                }
            }
            "usage" => {
                let (Some(id), Some(usage)) = (&event.request_id, &event.usage) else {
                    return;
                };
                // One request can report in several frames; the last value of each field wins.
                self.usage
                    .entry(id.clone())
                    .or_default()
                    .observe(usage, None);
                let index = self.requests.get(id).copied().flatten();
                if let Some(step) = self.request(index) {
                    // The first and the newest report: a stream can report in every frame.
                    step.usage_seqs.truncate(1);
                    step.usage_seqs.push(line.seq);
                }
            }
            // Made by the app for steps that ran before their reply broke off; it answers no request.
            "provider_message" if event.early == Some(true) => {}
            "provider_message" => {
                let index = self.open.remove("chat");
                let message = event.message.as_ref();
                let answer = Answer {
                    seq: line.seq,
                    text_chars: message.map_or(0, |m| text_chars(&m["content"])),
                    reasoning_chars: message.map_or(0, |m| text_chars(&m["reasoning_content"])),
                    tool_calls: message
                        .and_then(|m| m["tool_calls"].as_array())
                        .map_or(0, Vec::len),
                };
                if let Some(step) = self.request(index) {
                    step.answer = Some(answer);
                    step.answer_ms = at_ms;
                }
            }
            "provider_recovery" => {
                let message = event
                    .message
                    .as_ref()
                    .and_then(Value::as_str)
                    .map(|text| first_line(text, ERROR_CHARS))
                    .unwrap_or_default();
                // The request of this purpose that was waiting for its answer is the one that failed.
                let purpose = event.purpose.clone().unwrap_or_default();
                let index = self.open.remove(&purpose);
                if let Some(step) = self.request(index) {
                    step.failure = Some((message.clone(), at_ms));
                }
                self.event_step(&line, "provider_recovery", message);
            }
            "turn_ended" => {
                self.ended_at = line.timestamp.clone();
                self.ended_ms = at_ms;
                self.ended_seq = Some(line.seq);
                self.status = match &event.status {
                    Some(Value::String(status)) => Some(status.clone()),
                    _ => Some("unknown".into()),
                };
            }
            "permission_requested" => {
                if let Some(step) = self.tool(&line, event) {
                    step.permission = Some(Permission {
                        requested_seq: Some(line.seq),
                        requested_ms: at_ms,
                        resolved_seq: None,
                        resolved_ms: None,
                        approved: None,
                        cancelled: None,
                    });
                }
            }
            "permission_resolved" => {
                let mut waited = 0;
                if let Some(step) = self.tool(&line, event) {
                    let permission = step.permission.get_or_insert(Permission {
                        requested_seq: None,
                        requested_ms: None,
                        resolved_seq: None,
                        resolved_ms: None,
                        approved: None,
                        cancelled: None,
                    });
                    permission.resolved_seq = Some(line.seq);
                    permission.resolved_ms = at_ms;
                    permission.approved = event.approved;
                    permission.cancelled = event.cancelled;
                    if let (Some(from), Some(to)) = (permission.requested_ms, at_ms) {
                        waited = (to - from).max(0);
                    }
                }
                self.totals.approval_wait_ms += waited;
            }
            "permission_granted" | "tool_intent" => {
                self.tool(&line, event);
            }
            "tool_started" => {
                if let Some(step) = self.tool(&line, event) {
                    step.started_ms = at_ms;
                }
            }
            "tool_result" => {
                let is_error = event.is_error.unwrap_or(false);
                let not_started = event.outcome.as_deref() == Some("not_started");
                if not_started {
                    self.totals.not_started += 1;
                } else if is_error {
                    self.totals.tool_errors += 1;
                }
                let bytes = event.content.as_ref().map_or(0, |raw| raw.get().len());
                let error = event
                    .content
                    .as_ref()
                    .filter(|_| is_error && bytes <= 4 * 1024 * 1024)
                    .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
                    .and_then(|content| match content {
                        Value::String(text) => Some(first_line(&text, LABEL_CHARS)),
                        other => other["error"]
                            .as_str()
                            .map(|text| first_line(text, LABEL_CHARS)),
                    });
                if let Some(step) = self.tool(&line, event) {
                    step.result_ms = at_ms;
                    step.result = Some(ToolResult {
                        is_error,
                        outcome: event.outcome.clone(),
                        bytes,
                        error,
                    });
                }
            }
            "error" => {
                let message = event
                    .message
                    .as_ref()
                    .and_then(Value::as_str)
                    .map(|text| first_line(text, ERROR_CHARS))
                    .unwrap_or_default();
                if let Some(index) = self.open.remove("chat") {
                    if let Some(step) = self.request(Some(index)) {
                        step.failure = Some((message.clone(), at_ms));
                    }
                }
                self.event_step(&line, "error", message);
            }
            "auto_continue" => {
                let label = event
                    .reason
                    .as_ref()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                self.event_step(&line, "auto_continue", label);
            }
            "context_trimmed"
            | "hook_context"
            | "prompt_blocked"
            | "turn_budget_exhausted"
            | "compaction_started"
            | "compaction_committed"
            | "compaction_finished" => {
                self.event_step(&line, &kind, String::new());
            }
            "compaction_threshold_failed" => {
                let label = event
                    .message
                    .as_ref()
                    .and_then(Value::as_str)
                    .map(|text| first_line(text, ERROR_CHARS))
                    .unwrap_or_default();
                self.event_step(&line, &kind, label);
            }
            "model_switched" => {
                let label = event.model.clone().unwrap_or_default();
                self.event_step(&line, "model_switched", label);
            }
            "delegation_task_accepted" => {
                let label = event
                    .task
                    .as_ref()
                    .and_then(|task| task.title.as_deref())
                    .map(|title| first_line(title, LABEL_CHARS))
                    .unwrap_or_default();
                self.event_step(&line, "delegation_task_accepted", label);
            }
            "delegation_results" => {
                let label = event.mode.clone().unwrap_or_default();
                self.event_step(&line, "delegation_results", label);
            }
            _ => {}
        }
    }

    /// The answer. `running` says the run that wrote this turn is live.
    fn finish(self, running: bool, bytes_read: u64) -> Value {
        let status = match &self.status {
            Some(status) => status.clone(),
            None if running && !self.next_turn => "running".into(),
            // The read stopped early: the end of the turn was never seen, so how it ended is not known.
            None if self.truncated => "unknown".into(),
            None => "interrupted".into(),
        };
        let running = status == "running";
        // Without an end the time stops at the last record read, which a cut-off read makes meaningless.
        let end_ms = self
            .ended_ms
            .or(if self.truncated { None } else { self.last_ms });
        let (mut prompt, mut cached, mut completion) = (0u64, 0u64, 0u64);
        let mut cache_reported = false;
        for usage in self.usage.values() {
            prompt = prompt.saturating_add(usage.prompt_tokens().unwrap_or(0));
            completion = completion.saturating_add(usage.completion_tokens().unwrap_or(0));
            if let Some(tokens) = usage.cached_tokens() {
                cached = cached.saturating_add(tokens);
                cache_reported = true;
            }
        }
        let last_request = self
            .steps
            .iter()
            .rposition(|step| matches!(step, Step::Request(_)));
        let steps: Vec<Value> = self
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| match step {
                Step::Request(step) => {
                    self.request_json(step, running, &status, Some(index) == last_request)
                }
                Step::Tool(step) => self.tool_json(step, running),
                Step::Event(step) => json!({
                    "kind": "event",
                    "seqs": [step.seq],
                    "at": step.at,
                    "offsetMs": offset(step.at_ms, self.started_ms),
                    "durationMs": null,
                    "type": step.kind,
                    "label": step.label,
                }),
            })
            .collect();
        json!({
            "turn": {
                "seq": self.turn_seq,
                "runId": self.run_id,
                "startedAt": self.started_at,
                "endedAt": self.ended_at,
                "endSeq": self.ended_seq,
                "status": status,
                "durationMs": span(self.started_ms, end_ms),
                "totals": {
                    "requests": self.totals.requests,
                    "retries": self.totals.retries,
                    "promptTokens": prompt,
                    "cachedTokens": cached,
                    "cacheReported": cache_reported,
                    "completionTokens": completion,
                    "toolCalls": self.totals.tool_calls,
                    "toolErrors": self.totals.tool_errors,
                    "notStarted": self.totals.not_started,
                    "approvalWaitMs": self.totals.approval_wait_ms,
                },
            },
            "steps": steps,
            "stepsOmitted": self.omitted,
            "truncated": self.truncated,
            "bytesRead": bytes_read,
        })
    }

    fn request_json(&self, step: &RequestStep, running: bool, status: &str, last: bool) -> Value {
        let mut seqs = vec![step.seq];
        for retry in &step.retries {
            push_seq(&mut seqs, retry.seq, MAX_SEQS);
        }
        for seq in &step.usage_seqs {
            push_seq(&mut seqs, *seq, MAX_SEQS);
        }
        if let Some(answer) = &step.answer {
            push_seq(&mut seqs, answer.seq, MAX_SEQS);
        }
        seqs.sort_unstable();
        let usage = self.usage.get(&step.request_id).map(|usage| {
            json!({
                "promptTokens": usage.prompt_tokens(),
                "cachedTokens": usage.cached_tokens(),
                "completionTokens": usage.completion_tokens(),
            })
        });
        let outcome = if step.answer.is_some() {
            "ok"
        } else if step.failure.is_some() {
            "error"
        } else if status == "cancelled" && last {
            "cancelled"
        } else if running {
            "running"
        } else if step.purpose != "chat" && step.frames > 0 {
            "ok"
        } else {
            "incomplete"
        };
        let end = step
            .answer_ms
            .or(step.last_frame_ms)
            .or(step.failure.as_ref().and_then(|(_, at)| *at));
        json!({
            "kind": "request",
            "seqs": seqs,
            "at": step.at,
            "offsetMs": offset(step.at_ms, self.started_ms),
            "durationMs": span(step.at_ms, end),
            "requestId": step.request_id,
            "purpose": step.purpose,
            "model": step.model,
            "protocol": step.protocol,
            "messageCount": step.message_count,
            "contextJsonBytes": step.context_bytes,
            "retries": step.retries.iter().map(|retry| json!({
                "seq": retry.seq,
                "attempt": retry.attempt,
                "status": retry.status,
                "reason": retry.reason,
                "delaySeconds": retry.delay_seconds,
            })).collect::<Vec<_>>(),
            "firstTokenMs": span(step.at_ms, step.first_frame_ms),
            "frames": step.frames,
            "usage": usage,
            "outcome": outcome,
            "answer": step.answer.as_ref().map(|answer| json!({
                "seq": answer.seq,
                "textChars": answer.text_chars,
                "reasoningChars": answer.reasoning_chars,
                "toolCalls": answer.tool_calls,
            })),
            "error": step.failure.as_ref().map(|(message, _)| message),
        })
    }

    fn tool_json(&self, step: &ToolStep, running: bool) -> Value {
        let mut seqs = step.seqs.clone();
        seqs.sort_unstable();
        let permission = step.permission.as_ref().map(|permission| {
            json!({
                "requestedSeq": permission.requested_seq,
                "resolvedSeq": permission.resolved_seq,
                "waitMs": span(permission.requested_ms, permission.resolved_ms),
                "approved": permission.approved,
                "cancelled": permission.cancelled,
            })
        });
        let (outcome, is_error, bytes, error) = match &step.result {
            Some(result) => (
                match result.outcome.as_deref() {
                    Some(outcome) => outcome,
                    None if result.is_error => "error",
                    None => "ok",
                },
                result.is_error,
                Some(result.bytes),
                result.error.clone(),
            ),
            None if running => ("running", false, None, None),
            None => ("no_result", false, None, None),
        };
        json!({
            "kind": "tool",
            "seqs": seqs,
            "at": step.at,
            "offsetMs": offset(step.at_ms, self.started_ms),
            "durationMs": span(step.started_ms.or(step.at_ms), step.result_ms),
            "toolCallId": step.id,
            "name": step.name,
            "preview": step.preview,
            "permission": permission,
            "outcome": outcome,
            "isError": is_error,
            "resultBytes": bytes,
            "error": error,
        })
    }
}

/// One line, reusing `line`. `None` at the end; the flag says it was longer than `max` and was not kept.
fn next_line(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    max: usize,
) -> std::io::Result<Option<(usize, bool)>> {
    line.clear();
    let mut consumed = 0usize;
    let mut oversized = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok((consumed > 0).then_some((consumed, oversized)));
        }
        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(buffer.len(), |index| index + 1);
        if !oversized {
            if line.len() + take > max {
                oversized = true;
                line.clear();
            } else {
                line.extend_from_slice(&buffer[..take]);
            }
        }
        reader.consume(take);
        consumed += take;
        if newline.is_some() {
            return Ok(Some((consumed, oversized)));
        }
    }
}

fn may_matter(line: &[u8]) -> bool {
    NEEDLES
        .iter()
        .any(|needle| line.windows(needle.len()).any(|window| window == *needle))
}

/// Fold the lines of a journal range into the answer for the turn that starts at `turn_seq`. The range may
/// hold more than the turn (a journal without a map is read whole): what comes before the turn and what
/// comes after it, and the records of another run, are left out. `live_run` is the run that is working in
/// this chat now, if any: the turn is running only when that run wrote it.
pub(super) fn trace(
    mut reader: impl BufRead,
    turn_seq: u64,
    live_run: Option<&str>,
    limits: Limits,
) -> Result<Value, String> {
    let mut fold = Fold::new(turn_seq, limits);
    let mut line = Vec::new();
    let mut bytes_read = 0u64;
    let mut found = false;
    loop {
        let Some((consumed, oversized)) = next_line(&mut reader, &mut line, MAX_LINE)
            .map_err(|_| "The turn could not be read.")?
        else {
            break;
        };
        bytes_read += consumed as u64;
        if bytes_read > limits.max_bytes && found {
            fold.truncated = true;
            break;
        }
        if oversized || !may_matter(&line) {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Line>(&line) else {
            continue;
        };
        if !found {
            if record.seq == turn_seq && record.event.event_type.as_deref() == Some("turn_started")
            {
                found = true;
                fold.run_id = Some(record.run_id.clone());
                fold.started_at = record.timestamp.clone().unwrap_or_default();
                fold.started_ms = millis(&record.timestamp);
                fold.last_ms = fold.started_ms;
            }
            continue;
        }
        if record.event.event_type.as_deref() == Some("turn_started") {
            // The next turn: this one ends here.
            fold.next_turn = true;
            break;
        }
        if fold.run_id.as_deref() != Some(record.run_id.as_str()) && !fold.takes_foreign(&record) {
            continue;
        }
        fold.observe(record);
    }
    if !found {
        return Err("This turn was not found.".into());
    }
    let running = live_run.is_some() && live_run == fold.run_id.as_deref();
    Ok(fold.finish(running, bytes_read))
}

impl NativeRuntime {
    /// The turns of a chat for the picker, newest first. `preview` is a label cut from the message; the
    /// record itself is reachable through [`NativeRuntime::turn_records`].
    pub fn turn_list(&self, cwd: &str, id: &str) -> Result<Value, String> {
        let (starts, omitted) = self.store.read_newest_turn_starts(cwd, id, MAX_TURNS)?;
        let turns: Vec<Value> = starts
            .iter()
            .rev()
            .map(|record| {
                json!({
                    "seq": record["seq"],
                    "runId": record["runId"],
                    "timestamp": record["timestamp"],
                    "preview": cut(record["event"]["content"].as_str().unwrap_or(""), PREVIEW_CHARS),
                })
            })
            .collect();
        Ok(json!({ "turns": turns, "turnsOmitted": omitted }))
    }

    /// One turn as an ordered list of steps with totals. Read-only: it holds no lock on the journal.
    pub fn turn_trace(&self, cwd: &str, id: &str, turn_seq: u64) -> Result<Value, String> {
        let Some((file, start, end)) = self.store.turn_range(cwd, id, turn_seq)? else {
            return Err("This turn was not found.".into());
        };
        let mut source = &file;
        source
            .seek(SeekFrom::Start(start))
            .map_err(|_| "The turn could not be read.")?;
        let reader = BufReader::with_capacity(READ_BUFFER, source.take(end.saturating_sub(start)));
        // The turn being written is the one the live run wrote; the length of the file is not asked,
        // because a record appended meanwhile would make the newest turn look finished.
        let live = lock(&self.runs).get(id).map(|run| run.id.clone());
        trace(reader, turn_seq, live.as_deref(), Limits::default())
    }

    /// The journal records of one step, whole and unedited.
    pub fn turn_records(
        &self,
        cwd: &str,
        id: &str,
        turn_seq: u64,
        seqs: &[u64],
    ) -> Result<Value, String> {
        if seqs.is_empty() || seqs.len() > MAX_SEQS {
            return Err(format!("seqs must hold 1 to {MAX_SEQS} records."));
        }
        let records = self.store.read_turn_records(cwd, id, turn_seq, seqs)?;
        Ok(json!({ "records": records }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const RUN: &str = "run-1";
    const T0: i64 = 1_800_000_000_000;

    struct Journal {
        text: String,
        seq: u64,
    }

    impl Journal {
        fn new() -> Self {
            Self {
                text: String::new(),
                seq: 0,
            }
        }
        /// One record `at` milliseconds after the start of the test clock, like `Journal::append`.
        fn add(&mut self, run: &str, at: i64, event: Value, provider: Option<Value>) -> u64 {
            self.seq += 1;
            let mut record = json!({
                "schemaVersion": 1, "runtimeId": "native", "sessionId": "s", "runId": run,
                "seq": self.seq, "timestamp": time::iso_from_millis(T0 + at), "event": event,
            });
            if let Some(provider) = provider {
                record["provider"] = provider;
            }
            self.text.push_str(&record.to_string());
            self.text.push('\n');
            self.seq
        }
        fn run(&self, running: bool, limits: Limits) -> Value {
            let live = running.then_some(RUN);
            trace(Cursor::new(self.text.as_bytes()), 1, live, limits).unwrap()
        }
    }

    fn started(journal: &mut Journal) -> u64 {
        journal.add(
            RUN,
            0,
            json!({"type":"turn_started","messageId":"u1","content":"go"}),
            None,
        )
    }

    fn request(journal: &mut Journal, at: i64, id: &str, purpose: &str) -> u64 {
        journal.add(
            RUN,
            at,
            json!({"type":"provider_request","requestId":id,"purpose":purpose,"protocol":"openai_chat","model":"glm","messageCount":4,"contextJsonBytes":2048,"toolsetId":"t"}),
            None,
        )
    }

    fn frame(journal: &mut Journal, at: i64, id: &str) {
        journal.add(
            RUN,
            at,
            json!({"type":"provider_frame","requestId":id,"purpose":"chat"}),
            Some(json!({"raw":{"text":"\"tool_result\" \"turn_ended\""}})),
        );
    }

    #[test]
    fn requests_fold_usage_retries_first_token_and_the_answer() {
        let mut journal = Journal::new();
        started(&mut journal);
        let first = request(&mut journal, 100, "a", "chat");
        let retry = journal.add(
            RUN,
            600,
            json!({"type":"provider_retry","requestId":"a","purpose":"chat","attempt":1,"delaySeconds":2,"status":503,"reason":"http"}),
            None,
        );
        frame(&mut journal, 1_500, "a");
        frame(&mut journal, 1_800, "a");
        let usage_first = journal.add(
            RUN,
            1_800,
            json!({"type":"usage","requestId":"a","purpose":"chat","usage":{"prompt_tokens":100,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":40}}}),
            None,
        );
        let usage_last = journal.add(
            RUN,
            1_900,
            json!({"type":"usage","requestId":"a","purpose":"chat","usage":{"completion_tokens":30}}),
            None,
        );
        let message = journal.add(
            RUN,
            2_000,
            json!({"type":"provider_message","message":{"role":"assistant","content":"hello","reasoning_content":"think","tool_calls":[{"id":"c1"},{"id":"c2"}]}}),
            None,
        );
        request(&mut journal, 3_000, "b", "chat");
        frame(&mut journal, 3_200, "b");
        journal.add(
            RUN,
            3_300,
            json!({"type":"usage","requestId":"b","purpose":"chat","usage":{"prompt_tokens":10,"completion_tokens":2}}),
            None,
        );
        journal.add(
            RUN,
            3_400,
            json!({"type":"provider_message","message":{"role":"assistant","content":"done"}}),
            None,
        );
        journal.add(
            RUN,
            3_500,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        );

        let answer = journal.run(false, Limits::default());
        let turn = &answer["turn"];
        assert_eq!(turn["status"], "completed");
        assert_eq!(turn["durationMs"], 3_500);
        assert_eq!(turn["endSeq"], journal.seq);
        assert_eq!(turn["totals"]["requests"], 2);
        assert_eq!(turn["totals"]["retries"], 1);
        assert_eq!(turn["totals"]["promptTokens"], 110);
        assert_eq!(turn["totals"]["cachedTokens"], 40);
        assert_eq!(turn["totals"]["cacheReported"], true);
        assert_eq!(turn["totals"]["completionTokens"], 32);

        let steps = answer["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 2);
        let a = &steps[0];
        assert_eq!(a["kind"], "request");
        assert_eq!(a["offsetMs"], 100);
        assert_eq!(a["firstTokenMs"], 1_400);
        assert_eq!(a["durationMs"], 1_900);
        assert_eq!(a["frames"], 2);
        assert_eq!(a["outcome"], "ok");
        assert_eq!(a["retries"][0]["status"], 503);
        assert_eq!(a["retries"][0]["delaySeconds"], 2);
        assert_eq!(a["usage"]["promptTokens"], 100);
        assert_eq!(a["usage"]["cachedTokens"], 40);
        assert_eq!(a["usage"]["completionTokens"], 30);
        assert_eq!(a["answer"]["textChars"], 5);
        assert_eq!(a["answer"]["reasoningChars"], 5);
        assert_eq!(a["answer"]["toolCalls"], 2);
        // The frames are not offered; the request, its retry, both usage reports and its message are.
        assert_eq!(
            a["seqs"],
            json!([first, retry, usage_first, usage_last, message])
        );
        assert_eq!(steps[1]["answer"]["toolCalls"], 0);
    }

    #[test]
    fn tools_fold_approval_waits_errors_and_calls_that_never_ran() {
        let mut journal = Journal::new();
        started(&mut journal);
        let requested = journal.add(
            RUN,
            1_000,
            json!({"type":"permission_requested","requestId":"p1","toolCallId":"t1","name":"run_command","arguments":{"command":"ls"},"preview":{"command":"ls -la","shell":"bash"}}),
            None,
        );
        let resolved = journal.add(
            RUN,
            4_000,
            json!({"type":"permission_resolved","requestId":"p1","toolCallId":"t1","approved":true,"network":false,"cancelled":false}),
            None,
        );
        let intent = journal.add(
            RUN,
            4_010,
            json!({"type":"tool_intent","toolCallId":"t1","name":"run_command","arguments":{"command":"ls"},"preview":{"command":"ls -la","shell":"bash"}}),
            None,
        );
        let began = journal.add(
            RUN,
            4_020,
            json!({"type":"tool_started","toolCallId":"t1","name":"run_command"}),
            None,
        );
        let result = journal.add(
            RUN,
            4_520,
            json!({"type":"tool_result","toolCallId":"t1","name":"run_command","content":{"error":"exit code 2\nsecond line"},"isError":true}),
            None,
        );
        let refused = journal.add(
            RUN,
            5_000,
            json!({"type":"tool_result","toolCallId":"t2","name":"write_file","content":{"error":"Tool arguments were not valid JSON: {"},"isError":true,"outcome":"not_started"}),
            None,
        );
        journal.add(
            RUN,
            5_100,
            json!({"type":"tool_intent","toolCallId":"t3","name":"read_file","arguments":{"path":"a.rs"},"preview":{"path":"a.rs"}}),
            None,
        );
        journal.add(
            RUN,
            5_150,
            json!({"type":"tool_result","toolCallId":"t3","name":"read_file","content":{"text":"abc"},"isError":false}),
            None,
        );
        journal.add(
            RUN,
            5_200,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        );

        let answer = journal.run(false, Limits::default());
        let totals = &answer["turn"]["totals"];
        assert_eq!(totals["toolCalls"], 3);
        assert_eq!(totals["toolErrors"], 1);
        assert_eq!(totals["notStarted"], 1);
        assert_eq!(totals["approvalWaitMs"], 3_000);

        let steps = answer["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3);
        let run = &steps[0];
        assert_eq!(run["name"], "run_command");
        assert_eq!(run["preview"], "ls -la");
        assert_eq!(run["permission"]["waitMs"], 3_000);
        assert_eq!(run["permission"]["approved"], true);
        assert_eq!(run["outcome"], "error");
        assert_eq!(run["error"], "exit code 2");
        assert_eq!(run["durationMs"], 500);
        assert_eq!(
            run["seqs"],
            json!([requested, resolved, intent, began, result])
        );
        // The size is the content as it was written, not as it was parsed.
        assert_eq!(
            run["resultBytes"],
            r#"{"error":"exit code 2\nsecond line"}"#.len()
        );
        let never = &steps[1];
        assert_eq!(never["outcome"], "not_started");
        assert_eq!(never["seqs"], json!([refused]));
        assert!(never["permission"].is_null());
        assert_eq!(never["error"], "Tool arguments were not valid JSON: {");
        assert_eq!(steps[2]["outcome"], "ok");
        assert_eq!(steps[2]["preview"], "a.rs");
    }

    #[test]
    fn a_turn_with_no_end_is_interrupted_unless_a_run_is_live_and_other_runs_are_ignored() {
        let mut journal = Journal::new();
        started(&mut journal);
        request(&mut journal, 10, "a", "chat");
        journal.add(
            "other-run",
            20,
            json!({"type":"provider_request","requestId":"x","purpose":"title","model":"glm"}),
            None,
        );
        journal.add(
            "other-run",
            30,
            json!({"type":"tool_result","toolCallId":"zz","name":"n","content":{},"isError":true}),
            None,
        );
        let ended = journal.run(false, Limits::default());
        assert_eq!(ended["turn"]["status"], "interrupted");
        assert_eq!(ended["turn"]["totals"]["requests"], 1);
        assert_eq!(ended["turn"]["totals"]["toolCalls"], 0);
        assert_eq!(ended["steps"][0]["outcome"], "incomplete");

        let live = journal.run(true, Limits::default());
        assert_eq!(live["turn"]["status"], "running");
        assert_eq!(live["steps"][0]["outcome"], "running");

        // A live run that did not write this turn does not make it running.
        let other = trace(
            Cursor::new(journal.text.as_bytes()),
            1,
            Some("run-9"),
            Limits::default(),
        )
        .unwrap();
        assert_eq!(other["turn"]["status"], "interrupted");

        // A later turn in the range ends this one, and its records are not this turn's.
        journal.add(
            "run-2",
            100,
            json!({"type":"turn_started","messageId":"u2","content":"next"}),
            None,
        );
        journal.add(
            "run-2",
            110,
            json!({"type":"provider_request","requestId":"n","purpose":"chat"}),
            None,
        );
        let over = journal.run(true, Limits::default());
        assert_eq!(over["turn"]["status"], "interrupted");
        assert_eq!(over["turn"]["totals"]["requests"], 1);
    }

    #[test]
    fn text_inside_a_provider_frame_makes_no_step() {
        let mut journal = Journal::new();
        started(&mut journal);
        request(&mut journal, 10, "a", "chat");
        frame(&mut journal, 20, "a");
        frame(&mut journal, 30, "a");
        journal.add(
            RUN,
            40,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        );
        let answer = journal.run(false, Limits::default());
        let steps = answer["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0]["kind"], "request");
        assert_eq!(steps[0]["frames"], 2);
        assert_eq!(answer["turn"]["totals"]["toolCalls"], 0);
    }

    #[test]
    fn a_failed_request_names_its_error_and_other_steps_become_event_rows() {
        let mut journal = Journal::new();
        started(&mut journal);
        request(&mut journal, 10, "a", "chat");
        journal.add(
            RUN,
            500,
            json!({"type":"provider_recovery","phase":"waiting","purpose":"chat","messageId":null,"kind":"rate_limit","attempt":1,"delaySeconds":30,"retryAt":1,"message":"Provider returned HTTP 429."}),
            None,
        );
        journal.add(
            RUN,
            600,
            json!({"type":"context_trimmed","maxToolResultBytes":4096,"reason":true}),
            None,
        );
        journal.add(
            RUN,
            700,
            json!({"type":"auto_continue","messageId":"m","content":"go on","reason":"output","attempt":1}),
            None,
        );
        journal.add(
            RUN,
            800,
            json!({"type":"delegation_task_accepted","task":{"title":"Check the tests","taskId":"t"},"agent":"x"}),
            None,
        );
        journal.add(
            RUN,
            900,
            json!({"type":"turn_ended","status":"cancelled"}),
            None,
        );
        let answer = journal.run(false, Limits::default());
        let steps = answer["steps"].as_array().unwrap();
        assert_eq!(steps[0]["outcome"], "error");
        assert_eq!(steps[0]["error"], "Provider returned HTTP 429.");
        let types: Vec<&str> = steps[1..]
            .iter()
            .map(|step| step["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            types,
            [
                "provider_recovery",
                "context_trimmed",
                "auto_continue",
                "delegation_task_accepted"
            ]
        );
        assert_eq!(steps[3]["label"], "output");
        assert_eq!(steps[4]["label"], "Check the tests");
        assert_eq!(answer["turn"]["status"], "cancelled");
    }

    #[test]
    fn an_automatic_compaction_inside_the_turn_is_part_of_it() {
        const COMPACTION: &str = "compaction-1";
        let mut journal = Journal::new();
        started(&mut journal);
        request(&mut journal, 10, "a", "chat");
        journal.add(
            RUN,
            40,
            json!({"type":"provider_message","message":{"role":"assistant","content":"x"}}),
            None,
        );
        let began = journal.add(
            COMPACTION,
            100,
            json!({"type":"compaction_started","compactionId":COMPACTION,"trigger":"auto"}),
            None,
        );
        journal.add(
            COMPACTION,
            110,
            json!({"type":"provider_request","requestId":"s","purpose":"compaction","protocol":"openai_chat","model":"glm","messageCount":9,"contextJsonBytes":4096}),
            None,
        );
        journal.add(
            COMPACTION,
            300,
            json!({"type":"usage","requestId":"s","purpose":"compaction","usage":{"prompt_tokens":70,"completion_tokens":7}}),
            None,
        );
        let made = journal.add(
            COMPACTION,
            320,
            json!({"type":"compaction_committed","compactionId":COMPACTION,"trigger":"auto"}),
            None,
        );
        // A record of an unrelated run is still left out.
        journal.add(
            "stranger",
            330,
            json!({"type":"provider_request","requestId":"z","purpose":"chat"}),
            None,
        );
        journal.add(
            RUN,
            500,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        );
        // After the turn ended, a manual compaction is not part of it.
        journal.add(
            "compaction-2",
            900,
            json!({"type":"compaction_started","compactionId":"compaction-2","trigger":"manual"}),
            None,
        );
        let answer = journal.run(false, Limits::default());
        let steps = answer["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[1]["type"], "compaction_started");
        assert_eq!(steps[1]["seqs"], json!([began]));
        assert_eq!(steps[2]["purpose"], "compaction");
        assert_eq!(steps[3]["type"], "compaction_committed");
        assert_eq!(steps[3]["seqs"], json!([made]));
        assert_eq!(answer["turn"]["totals"]["requests"], 2);
        assert_eq!(answer["turn"]["totals"]["promptTokens"], 70);
    }

    #[test]
    fn a_request_a_cancelled_turn_was_waiting_on_is_cancelled() {
        let mut journal = Journal::new();
        started(&mut journal);
        request(&mut journal, 10, "a", "chat");
        journal.add(
            RUN,
            50,
            json!({"type":"turn_ended","status":"cancelled"}),
            None,
        );
        assert_eq!(
            journal.run(false, Limits::default())["steps"][0]["outcome"],
            "cancelled"
        );
    }

    #[test]
    fn steps_past_the_cap_are_counted_but_still_add_to_the_totals() {
        let mut journal = Journal::new();
        started(&mut journal);
        for index in 0..5 {
            let id = format!("r{index}");
            let at = 10 + index * 100;
            request(&mut journal, at, &id, "chat");
            journal.add(
                RUN,
                at + 10,
                json!({"type":"usage","requestId":id,"purpose":"chat","usage":{"prompt_tokens":10,"completion_tokens":1}}),
                None,
            );
            journal.add(
                RUN,
                at + 20,
                json!({"type":"provider_message","message":{"role":"assistant","content":"x"}}),
                None,
            );
        }
        let limits = Limits {
            max_steps: 3,
            ..Limits::default()
        };
        let answer = journal.run(false, limits);
        assert_eq!(answer["steps"].as_array().unwrap().len(), 3);
        assert_eq!(answer["stepsOmitted"], 2);
        assert_eq!(answer["turn"]["totals"]["requests"], 5);
        assert_eq!(answer["turn"]["totals"]["promptTokens"], 50);
    }

    #[test]
    fn a_turn_too_large_to_read_stops_early_and_says_so() {
        let mut journal = Journal::new();
        started(&mut journal);
        for index in 0..20 {
            request(&mut journal, 10 + index, &format!("r{index}"), "chat");
        }
        let limits = Limits {
            max_bytes: journal.text.len() as u64 / 2,
            ..Limits::default()
        };
        let answer = journal.run(false, limits);
        assert_eq!(answer["truncated"], true);
        // The end of the turn was never read: its outcome and length are not known, not guessed.
        assert_eq!(answer["turn"]["status"], "unknown");
        assert!(answer["turn"]["durationMs"].is_null());
        assert!(answer["turn"]["endSeq"].is_null());
        let listed = answer["steps"].as_array().unwrap().len();
        assert!(listed > 0 && listed < 20, "{listed} steps");
    }

    #[test]
    fn a_tool_result_with_no_content_or_a_huge_one_still_counts_its_bytes() {
        let mut journal = Journal::new();
        started(&mut journal);
        journal.add(
            RUN,
            10,
            json!({"type":"tool_result","toolCallId":"n","name":"x","content":null,"isError":false}),
            None,
        );
        let big = "x".repeat(5 * 1024 * 1024);
        journal.add(
            RUN,
            20,
            json!({"type":"tool_result","toolCallId":"b","name":"x","content":big,"isError":true}),
            None,
        );
        journal.add(
            RUN,
            30,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        );
        let answer = journal.run(false, Limits::default());
        let steps = answer["steps"].as_array().unwrap();
        assert_eq!(steps[0]["resultBytes"], 0);
        assert_eq!(steps[0]["outcome"], "ok");
        // A failure text over 4 MB is counted but not parsed for its first line.
        assert_eq!(steps[1]["resultBytes"], 5 * 1024 * 1024 + 2);
        assert!(steps[1]["error"].is_null());
        assert_eq!(steps[1]["outcome"], "error");
    }

    #[test]
    fn a_line_over_the_cap_is_passed_over_and_the_next_one_is_read() {
        let mut reader = Cursor::new(
            b"short
0123456789
next
"
            .to_vec(),
        );
        let mut line = Vec::new();
        assert_eq!(
            next_line(&mut reader, &mut line, 8).unwrap(),
            Some((6, false))
        );
        assert_eq!(
            line,
            b"short
"
        );
        // The long line is consumed whole and nothing of it is kept.
        assert_eq!(
            next_line(&mut reader, &mut line, 8).unwrap(),
            Some((11, true))
        );
        assert!(line.is_empty());
        assert_eq!(
            next_line(&mut reader, &mut line, 8).unwrap(),
            Some((5, false))
        );
        assert_eq!(
            line,
            b"next
"
        );
        assert_eq!(next_line(&mut reader, &mut line, 8).unwrap(), None);
    }

    /// `chunk` repeated `times` times, without holding the copies.
    struct Cycle {
        chunk: Vec<u8>,
        at: usize,
        left: usize,
    }

    impl Read for Cycle {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            if self.left == 0 {
                return Ok(0);
            }
            let n = out.len().min(self.chunk.len() - self.at);
            out[..n].copy_from_slice(&self.chunk[self.at..self.at + n]);
            self.at += n;
            if self.at == self.chunk.len() {
                self.at = 0;
                self.left -= 1;
            }
            Ok(n)
        }
    }

    /// A turn of about 300 MB, nearly all of it streamed frames, as a long turn on a slow model is. Run by
    /// hand (`-- --ignored --nocapture turn_trace`, in a release build for the figure a user sees): it
    /// prints the time and the rate, and checks that the answer does not depend on the size.
    #[test]
    #[ignore = "a timing, not a check"]
    fn a_turn_of_three_hundred_megabytes_is_read_in_one_pass() {
        let mut journal = Journal::new();
        started(&mut journal);
        request(&mut journal, 10, "a", "chat");
        let head = journal.text.clone();
        let mut frames = Journal::new();
        let raw = "t".repeat(1500);
        for _ in 0..600 {
            frames.add(
                RUN,
                20,
                json!({"type":"provider_frame","requestId":"a","purpose":"chat"}),
                Some(json!({"raw":{"choices":[{"delta":{"content":raw}}]}})),
            );
        }
        let per_chunk = frames.text.len();
        let times = 300 * 1024 * 1024 / per_chunk;
        let mut tail = Journal::new();
        tail.add(
            RUN,
            30,
            json!({"type":"turn_ended","status":"completed"}),
            None,
        );
        let source = Cursor::new(head.into_bytes())
            .chain(Cycle {
                chunk: frames.text.into_bytes(),
                at: 0,
                left: times,
            })
            .chain(Cursor::new(tail.text.into_bytes()));
        let started_at = std::time::Instant::now();
        let answer = trace(
            BufReader::with_capacity(READ_BUFFER, source),
            1,
            None,
            Limits::default(),
        )
        .unwrap();
        let took = started_at.elapsed();
        let bytes = answer["bytesRead"].as_u64().unwrap();
        println!(
            "{} MB in {:?}: {:.0} MB/s",
            bytes >> 20,
            took,
            bytes as f64 / (1 << 20) as f64 / took.as_secs_f64()
        );
        assert_eq!(answer["truncated"], false);
        assert_eq!(answer["turn"]["status"], "completed");
        assert_eq!(answer["steps"][0]["frames"], (times * 600) as u64);
    }

    #[test]
    fn an_unknown_turn_is_an_error() {
        let mut journal = Journal::new();
        started(&mut journal);
        let error = trace(
            Cursor::new(journal.text.as_bytes()),
            9,
            None,
            Limits::default(),
        )
        .unwrap_err();
        assert_eq!(error, "This turn was not found.");
    }
}
