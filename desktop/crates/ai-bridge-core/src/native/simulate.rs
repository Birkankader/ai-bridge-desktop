//! A scripted provider, for `ai-bridge-agent-tools run --simulate` and the tests. It answers the same
//! request path a gateway answers, frame by frame, so everything above the socket runs for real: the
//! parser, the retries, the recovery, compaction, the journal.
//!
//! Nothing in the app can reach it. It is set on [`super::config::ProviderConfig`] in memory only, no
//! message type or setting names it, and its endpoint is a scheme `validate_profile` refuses, so a
//! profile on disk cannot point here and a simulation never touches a profile on disk.
//!
//! Every wait of a provider request or its recovery goes through [`Simulation::wait`], which only moves a
//! counter, so days of outages take no time. A script may ask for real waits with `realTime`.
use super::config::Profile;
use bytes::Bytes;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

/// The endpoint a simulated chat records. Not a URL any profile may hold.
pub const ENDPOINT: &str = "simulate://script";
const MAX_SCRIPT: u64 = 16 * 1024 * 1024;
const MAX_STEPS: usize = 100_000;
const RAN_OUT: &str = "The simulation script has no step left for this request.";
const OVERFLOW_BODY: &str =
    r#"{"error":{"message":"This model's maximum context length is exceeded."}}"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScriptFile {
    /// Start again from the first step when the steps run out.
    #[serde(default)]
    repeat: bool,
    /// Really wait where the script or a retry says to wait.
    #[serde(default)]
    real_time: bool,
    context_window: Option<u64>,
    steps: Vec<RawStep>,
}

/// One step. Exactly one of the kinds below; `times`, `purpose`, `usage`, `delayMs`, `retryAfter`, `body`
/// and `done` qualify it.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawStep {
    reply: Option<String>,
    tool_call: Option<RawCall>,
    cut: Option<String>,
    ended: Option<String>,
    status: Option<u16>,
    connection_failure: Option<bool>,
    overflow: Option<bool>,
    overflow_stop: Option<bool>,
    slow: Option<Vec<String>>,
    sensitive: Option<String>,
    length: Option<String>,
    malformed: Option<bool>,
    frames: Option<Vec<Value>>,
    usage: Option<Value>,
    delay_ms: Option<u64>,
    retry_after: Option<u64>,
    body: Option<String>,
    done: Option<bool>,
    times: Option<usize>,
    purpose: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct RawCall {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Clone)]
enum Step {
    Reply {
        text: String,
        usage: Option<Value>,
    },
    ToolCall(RawCall),
    /// Text, then the connection breaks.
    Cut(String),
    /// Text, then the stream ends cleanly with no finish reason.
    Ended(String),
    Status {
        status: u16,
        retry_after: Option<u64>,
        body: String,
    },
    ConnectionFailure,
    Overflow,
    OverflowStop,
    Slow {
        chunks: Vec<String>,
        delay: Duration,
    },
    Sensitive(String),
    Length(String),
    Malformed,
    Frames {
        frames: Vec<Value>,
        done: bool,
    },
}

impl Step {
    /// The name a report counts this kind under. A plain reply and a tool call are not faults.
    fn fault(&self) -> Option<&'static str> {
        match self {
            Self::Reply { .. } | Self::ToolCall(_) | Self::Frames { .. } => None,
            Self::Cut(_) => Some("cut"),
            Self::Ended(_) => Some("ended"),
            Self::Status { .. } => Some("status"),
            Self::ConnectionFailure => Some("connectionFailure"),
            Self::Overflow | Self::OverflowStop => Some("overflow"),
            Self::Slow { .. } => Some("slow"),
            Self::Sensitive(_) => Some("sensitive"),
            Self::Length(_) => Some("length"),
            Self::Malformed => Some("malformed"),
        }
    }
}

fn compile(raw: RawStep, index: usize) -> Result<Step, String> {
    let mut kinds = Vec::new();
    if let Some(text) = raw.reply {
        kinds.push(Step::Reply {
            text,
            usage: raw.usage,
        });
    }
    if let Some(call) = raw.tool_call {
        kinds.push(Step::ToolCall(call));
    }
    if let Some(text) = raw.cut {
        kinds.push(Step::Cut(text));
    }
    if let Some(text) = raw.ended {
        kinds.push(Step::Ended(text));
    }
    if let Some(status) = raw.status {
        kinds.push(Step::Status {
            status,
            retry_after: raw.retry_after,
            body: raw.body.unwrap_or_default(),
        });
    }
    if raw.connection_failure == Some(true) {
        kinds.push(Step::ConnectionFailure);
    }
    if raw.overflow == Some(true) {
        kinds.push(Step::Overflow);
    }
    if raw.overflow_stop == Some(true) {
        kinds.push(Step::OverflowStop);
    }
    if let Some(chunks) = raw.slow {
        kinds.push(Step::Slow {
            chunks,
            delay: Duration::from_millis(raw.delay_ms.unwrap_or(1000)),
        });
    }
    if let Some(text) = raw.sensitive {
        kinds.push(Step::Sensitive(text));
    }
    if let Some(text) = raw.length {
        kinds.push(Step::Length(text));
    }
    if raw.malformed == Some(true) {
        kinds.push(Step::Malformed);
    }
    if let Some(frames) = raw.frames {
        kinds.push(Step::Frames {
            frames,
            done: raw.done.unwrap_or(true),
        });
    }
    match (kinds.pop(), kinds.is_empty()) {
        (Some(step), true) => Ok(step),
        _ => Err(format!(
            "Step {} of the simulation script needs exactly one kind.",
            index + 1
        )),
    }
}

fn frame(value: &Value) -> Bytes {
    Bytes::from(format!("data: {value}\n\n"))
}
fn text_frame(text: &str) -> Bytes {
    frame(&json!({"choices":[{"index":0,"delta":{"content":text}}]}))
}
fn finish_frame(reason: &str) -> Bytes {
    frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]}))
}
fn done_frame() -> Bytes {
    Bytes::from_static(b"data: [DONE]\n\n")
}

enum Chunk {
    Data(Bytes),
    Wait(Duration),
    /// The connection breaks here.
    Cut,
}

/// One scripted answer to one request, read like a response from the network.
pub struct Exchange {
    pub status: u16,
    pub retry_after: Option<u64>,
    chunks: VecDeque<Chunk>,
    simulation: Arc<Simulation>,
}

impl Exchange {
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, ()> {
        loop {
            match self.chunks.pop_front() {
                None => return Ok(None),
                Some(Chunk::Data(data)) => return Ok(Some(data)),
                Some(Chunk::Wait(delay)) => self.simulation.wait(delay).await,
                Some(Chunk::Cut) => return Err(()),
            }
        }
    }
}

#[derive(Default)]
struct Counters {
    /// The next step, per queue.
    cursors: HashMap<String, usize>,
    requests: BTreeMap<String, u64>,
    faults: BTreeMap<String, u64>,
}

pub struct Simulation {
    /// The steps of each purpose. `chat` is the conversation; the others are side requests.
    queues: HashMap<String, Vec<Step>>,
    repeat: bool,
    real_time: bool,
    context_window: Option<u64>,
    counters: Mutex<Counters>,
    waited: AtomicU64,
}

impl Simulation {
    /// A script from its JSON text. What is wrong with it is said here, before any turn runs.
    pub fn parse(text: &str) -> Result<Arc<Self>, String> {
        let file: ScriptFile = serde_json::from_str(text)
            .map_err(|error| format!("The simulation script is not valid: {error}"))?;
        let mut queues: HashMap<String, Vec<Step>> = HashMap::new();
        let mut total = 0usize;
        for (index, mut raw) in file.steps.into_iter().enumerate() {
            let times = raw.times.take().unwrap_or(1);
            total = total.saturating_add(times);
            if total > MAX_STEPS {
                return Err(format!(
                    "A simulation script may hold at most {MAX_STEPS} steps."
                ));
            }
            let purpose = raw.purpose.take().unwrap_or_else(|| "chat".to_owned());
            let step = compile(raw, index)?;
            let queue = queues.entry(purpose).or_default();
            queue.extend(std::iter::repeat_n(step, times));
        }
        if file.repeat && queues.get("chat").is_none_or(Vec::is_empty) {
            return Err("A repeating simulation script needs at least one chat step.".into());
        }
        Ok(Arc::new(Self {
            queues,
            repeat: file.repeat,
            real_time: file.real_time,
            context_window: file.context_window,
            counters: Mutex::default(),
            waited: AtomicU64::new(0),
        }))
    }

    pub fn load(path: &Path) -> Result<Arc<Self>, String> {
        let unreadable = || format!("The simulation script {} cannot be read.", path.display());
        let size = std::fs::metadata(path).map_err(|_| unreadable())?.len();
        if size > MAX_SCRIPT {
            return Err("The simulation script is larger than 16 MiB.".into());
        }
        Self::parse(&std::fs::read_to_string(path).map_err(|_| unreadable())?)
    }

    /// The profile every request of a simulated runtime uses, whatever a chat chose.
    pub fn profile(self: &Arc<Self>) -> Profile {
        let mut public = json!({
            "id": "simulation",
            "name": "Simulation",
            "protocol": "openai_chat_completions",
            "endpoint": ENDPOINT,
            "model": "simulated",
            "credentialSource": "stored",
            "requestBudget": 100,
            "imageInput": true,
            "commandEnv": [],
        });
        if let Some(window) = self.context_window {
            public["contextWindow"] = json!(window);
            public["effectiveContextWindow"] = json!(window);
        }
        Profile {
            id: "simulation".into(),
            public,
            api_key: String::new(),
            simulation: Some(self.clone()),
            oauth: None,
        }
    }

    /// A wait of the provider path. The clock moves and, unless the script asked otherwise, nothing else.
    pub async fn wait(&self, delay: Duration) {
        self.waited
            .fetch_add(delay.as_millis() as u64, Ordering::SeqCst);
        if self.real_time {
            tokio::time::sleep(delay).await;
        } else {
            tokio::task::yield_now().await;
        }
    }

    fn next_step(&self, purpose: &str) -> Result<Option<Step>, ()> {
        let mut counters = self.counters.lock().unwrap_or_else(|p| p.into_inner());
        *counters.requests.entry(purpose.to_owned()).or_default() += 1;
        let Some(queue) = self.queues.get(purpose).filter(|queue| !queue.is_empty()) else {
            return if purpose == "chat" { Err(()) } else { Ok(None) };
        };
        let cursor = counters.cursors.entry(purpose.to_owned()).or_default();
        if *cursor >= queue.len() {
            if purpose != "chat" {
                return Ok(None);
            }
            if !self.repeat {
                return Err(());
            }
            *cursor = 0;
        }
        let step = queue[*cursor].clone();
        *cursor += 1;
        if let Some(fault) = step.fault() {
            *counters.faults.entry(fault.to_owned()).or_default() += 1;
        }
        Ok(Some(step))
    }

    /// The answer to one request. `Err` is a connection that could not be made.
    pub async fn exchange(self: &Arc<Self>, purpose: &str) -> Result<Exchange, ()> {
        let step = match self.next_step(purpose) {
            Ok(step) => step,
            Err(()) => {
                return Ok(self.answer(
                    400,
                    None,
                    VecDeque::from([Chunk::Data(Bytes::from_static(RAN_OUT.as_bytes()))]),
                ))
            }
        };
        // A side request nobody scripted gets what such a request needs: one clean short answer.
        let step = step.unwrap_or_else(|| Step::Reply {
            text: "Simulated summary of the earlier conversation.".into(),
            usage: None,
        });
        let ok = |chunks: VecDeque<Chunk>| Ok(self.answer(200, None, chunks));
        let with_text = |text: &str, end: Vec<Chunk>| {
            let mut chunks = VecDeque::from([Chunk::Data(text_frame(text))]);
            chunks.extend(end);
            chunks
        };
        let finished =
            |reason: &str| vec![Chunk::Data(finish_frame(reason)), Chunk::Data(done_frame())];
        match step {
            Step::Reply { text, usage } => {
                let usage =
                    usage.unwrap_or_else(|| json!({"prompt_tokens":100,"completion_tokens":10}));
                let mut chunks = with_text(&text, finished("stop"));
                chunks.insert(2, Chunk::Data(frame(&json!({"choices":[],"usage":usage}))));
                ok(chunks)
            }
            Step::ToolCall(call) => {
                let id = format!("call_{}", uuid::Uuid::new_v4().simple());
                let arguments = if call.arguments.is_null() {
                    json!({})
                } else {
                    call.arguments
                };
                let mut chunks = VecDeque::from([Chunk::Data(frame(
                    &json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":id,"type":"function","function":{"name":call.name,"arguments":arguments.to_string()}}]}}]}),
                ))]);
                chunks.extend(finished("tool_calls"));
                ok(chunks)
            }
            Step::Cut(text) => ok(with_text(&text, vec![Chunk::Cut])),
            Step::Ended(text) => ok(with_text(&text, vec![])),
            Step::Status {
                status,
                retry_after,
                body,
            } => Ok(self.answer(
                status,
                retry_after,
                VecDeque::from([Chunk::Data(Bytes::from(body))]),
            )),
            Step::ConnectionFailure => Err(()),
            Step::Overflow => Ok(self.answer(
                400,
                None,
                VecDeque::from([Chunk::Data(Bytes::from_static(OVERFLOW_BODY.as_bytes()))]),
            )),
            Step::OverflowStop => ok(VecDeque::from(finished("model_context_window_exceeded"))),
            Step::Slow { chunks, delay } => {
                let mut scripted = VecDeque::new();
                for text in &chunks {
                    scripted.push_back(Chunk::Wait(delay));
                    scripted.push_back(Chunk::Data(text_frame(text)));
                }
                scripted.extend(finished("stop"));
                ok(scripted)
            }
            Step::Sensitive(text) => ok(with_text(&text, finished("sensitive"))),
            Step::Length(text) => ok(with_text(&text, finished("length"))),
            Step::Malformed => {
                let mut chunks =
                    VecDeque::from([Chunk::Data(Bytes::from_static(b"data: {not json\n\n"))]);
                chunks.push_back(Chunk::Data(text_frame(
                    "Answer after a frame that was lost.",
                )));
                chunks.extend(finished("stop"));
                ok(chunks)
            }
            Step::Frames { frames, done } => {
                let mut chunks: VecDeque<Chunk> = frames
                    .iter()
                    .map(|value| Chunk::Data(frame(value)))
                    .collect();
                if done {
                    chunks.push_back(Chunk::Data(done_frame()));
                }
                ok(chunks)
            }
        }
    }

    fn answer(
        self: &Arc<Self>,
        status: u16,
        retry_after: Option<u64>,
        chunks: VecDeque<Chunk>,
    ) -> Exchange {
        Exchange {
            status,
            retry_after,
            chunks,
            simulation: self.clone(),
        }
    }

    /// What the script did so far.
    pub fn report(&self) -> Value {
        let counters = self.counters.lock().unwrap_or_else(|p| p.into_inner());
        json!({
            "requests": counters.requests,
            "faults": counters.faults,
            "simulatedMillis": self.waited.load(Ordering::SeqCst),
        })
    }
}

/// What a journal says after a simulated run. `Store::read` refuses a journal that does not validate, so
/// getting here at all says it is valid.
pub fn journal_summary(records: &[Value]) -> Value {
    let count = |kind: &str| {
        records
            .iter()
            .filter(|record| record["event"]["type"] == kind)
            .count()
    };
    let ended = |status: &str| {
        records
            .iter()
            .filter(|record| {
                record["event"]["type"] == "turn_ended" && record["event"]["status"] == status
            })
            .count()
    };
    json!({
        "records": records.len(),
        "turns": count("turn_started"),
        "turnsCompleted": ended("completed"),
        "turnsFailed": ended("failed"),
        "recoveries": count("provider_recovery"),
        "providerRetries": count("provider_retry"),
        "compactions": count("compaction_committed"),
        "autoContinues": count("auto_continue"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_exactly_one_kind_and_a_bad_script_says_where() {
        assert!(
            Simulation::parse(r#"{"steps":[{"reply":"a"},{"times":2}]}"#)
                .err()
                .unwrap()
                .contains("Step 2")
        );
        assert!(Simulation::parse(r#"{"steps":[{"reply":"a","cut":"b"}]}"#).is_err());
        assert!(Simulation::parse(r#"{"steps":[{"nonsense":1}]}"#).is_err());
        assert!(Simulation::parse(r#"{"repeat":true,"steps":[]}"#).is_err());
        assert!(Simulation::parse(r#"{"steps":[{"reply":"a","times":100001}]}"#).is_err());
    }

    #[tokio::test]
    async fn the_clock_moves_without_waiting_and_the_steps_repeat_only_when_asked() {
        let once =
            Simulation::parse(r#"{"steps":[{"slow":["a","b"],"delayMs":86400000}]}"#).unwrap();
        let started = std::time::Instant::now();
        let mut reply = once.exchange("chat").await.unwrap();
        while reply.chunk().await.unwrap().is_some() {}
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(once.report()["simulatedMillis"], 172_800_000);
        assert_eq!(once.report()["faults"]["slow"], 1);
        // Out of steps is a refusal, never a wait: an outage would be waited out for ever.
        assert_eq!(once.exchange("chat").await.unwrap().status, 400);

        let looping = Simulation::parse(r#"{"repeat":true,"steps":[{"reply":"a"}]}"#).unwrap();
        for _ in 0..3 {
            assert_eq!(looping.exchange("chat").await.unwrap().status, 200);
        }
        assert_eq!(looping.report()["requests"]["chat"], 3);
    }

    #[tokio::test]
    async fn a_side_request_nobody_scripted_gets_a_clean_answer_and_takes_no_chat_step() {
        let simulation = Simulation::parse(
            r#"{"steps":[{"status":503},{"purpose":"compaction","overflow":true}]}"#,
        )
        .unwrap();
        assert_eq!(simulation.exchange("title").await.unwrap().status, 200);
        assert_eq!(simulation.exchange("compaction").await.unwrap().status, 400);
        assert_eq!(simulation.exchange("compaction").await.unwrap().status, 200);
        assert_eq!(simulation.exchange("chat").await.unwrap().status, 503);
    }

    #[test]
    fn the_profile_of_a_simulation_is_not_one_a_file_could_hold() {
        let simulation = Simulation::parse(r#"{"steps":[]}"#).unwrap();
        let profile = simulation.profile();
        assert_eq!(profile.public["endpoint"], ENDPOINT);
        assert!(super::super::config::validate(&profile.public).is_err());
    }
}
