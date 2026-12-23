//! A model that hears the user and sees their screen itself, over one open line, and answers aloud:
//! a [`Mind`] like the other, so the steps, the questions, the limits and the ways to stop are the
//! same code. The protocols are in [`super::wire`].
//!
//! * One line per spoken command, opened as the user begins to speak: what it takes to open it passes
//!   while they talk, and no line stands open while nobody does.
//! * Only speech is sent: the bar decides where it begins and ends.
//! * The key goes to the host of the profile's own endpoint, in a header, and nowhere else.

use super::mind::{self, Mind, Reply, StepSender, Used};
use super::steps::StepStream;
use super::wire::{Heard, Piece, Said, Setup, Wire};
use crate::native::config::{gateway_words, Profile};
use crate::native::transcription::model_of;
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

const CONNECT_WITHIN: Duration = Duration::from_secs(12);
/// How long a line may be silent while an answer is waited for.
const SILENT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 45 });
/// How long an answer that was told to stop may take to do so.
const STOPS_WITHIN: Duration = Duration::from_millis(2_000);
const ENDED: &str = "The line to the live model ended.";
const MAX_ERROR_BODY: usize = 8 * 1024;

/// The key in a conversation's message that holds the user's voice, base64.
pub const VOICE: &str = "voice";
/// Marks an answer the server gave itself, so it is not told to it.
const OWN: &str = "live";

/// What the bar is to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// The next of the voice: 16-bit samples, 24,000 a second, base64.
    Play(String),
    /// Be silent now.
    Hush,
}

pub type Speaker = Arc<dyn Fn(Sound) + Send + Sync>;

/// What a line needs to be opened, and opened again.
struct Line {
    wire: Wire,
    url: reqwest::Url,
    model: String,
    api_key: String,
    oauth: Option<Arc<crate::native::provider_oauth::ProfileOAuth>>,
    headers: Vec<(String, String)>,
    setup: String,
}

enum Event {
    Said(Value),
    Ended(String),
}

/// What the answers on this line build on.
struct Talk {
    events: UnboundedReceiver<Event>,
    /// How many messages of the conversation the server has.
    told: usize,
    /// The line ended, or its state is not known any more.
    over: bool,
    /// The server said something on this line, so it was a good one.
    good: bool,
    /// The latest answer ended before its turn did, so an end with no answer may still be on its way.
    trailing: bool,
}

impl Talk {
    fn new(events: UnboundedReceiver<Event>) -> Self {
        Self {
            events,
            told: 0,
            over: false,
            good: false,
            trailing: false,
        }
    }
}

pub struct LiveMind {
    line: Arc<Line>,
    sees: bool,
    speaker: Option<Speaker>,
    orders: Mutex<UnboundedSender<String>>,
    said: Mutex<Said>,
    /// The user's voice is on this line, not in the conversation alone.
    streamed: AtomicBool,
    talk: tokio::sync::Mutex<Talk>,
    used: Mutex<Used>,
    heard: Mutex<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a profile can have a live model at all: why not, if it cannot.
pub fn possible(profile: &Profile, model: &str) -> Result<(), String> {
    if profile.simulation.is_some() {
        return Err("A simulated provider has no live model.".into());
    }
    let endpoint = profile.public["endpoint"].as_str().unwrap_or_default();
    Wire::beside(endpoint, model)
        .map(|_| ())
        .ok_or_else(|| "This provider's endpoint has no live address beside it.".into())
}

impl LiveMind {
    /// Opens a line to `model` at the profile's provider. It answers aloud when there is a
    /// `speaker`. What fails is told by the first reply.
    pub fn open(
        profile: &Profile,
        model: &str,
        instructions: &str,
        speaker: Option<Speaker>,
    ) -> Result<Arc<Self>, String> {
        possible(profile, model)?;
        let endpoint = profile.public["endpoint"].as_str().unwrap_or_default();
        let (wire, url) = Wire::beside(endpoint, model)
            .ok_or("This provider's endpoint has no live address beside it.")?;
        let setup = wire.setup(&Setup {
            model,
            instructions,
            tools: &mind::tools(),
            speaks: speaker.is_some(),
            transcriber: model_of(profile),
        });
        let line = Arc::new(Line {
            wire,
            url,
            model: model.to_owned(),
            api_key: profile.api_key.clone(),
            oauth: profile.oauth.clone(),
            headers: profile.public["headers"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect(),
            setup: setup.to_string(),
        });
        let (orders, events) = start(&line);
        Ok(Arc::new(Self {
            line,
            sees: profile.public["imageInput"] != false,
            speaker,
            orders: Mutex::new(orders),
            said: Mutex::default(),
            streamed: AtomicBool::new(false),
            talk: tokio::sync::Mutex::new(Talk::new(events)),
            used: Mutex::default(),
            heard: Mutex::default(),
        }))
    }

    fn send(&self, frames: Vec<Value>) {
        let orders = lock(&self.orders);
        for frame in frames {
            // A line that ended says so where its answer is waited for.
            let _ = orders.send(frame.to_string());
        }
    }

    fn play(&self, sound: Sound) {
        if let Some(speaker) = &self.speaker {
            speaker(sound);
        }
    }

    /// A new line in place of one that ended. The server knows nothing on it.
    fn reopen(&self, talk: &mut Talk) {
        let (orders, events) = start(&self.line);
        *lock(&self.orders) = orders;
        *lock(&self.said) = Said::default();
        self.streamed.store(false, Ordering::Release);
        *talk = Talk::new(events);
    }

    /// What of the conversation the server does not have yet.
    fn news(&self, talk: &Talk, messages: &[Value]) -> Vec<Piece> {
        // What came before this command is in the setup. The command begins with the user's voice; a
        // line opened again is told all of it.
        let new_line = talk.told == 0;
        let from = match new_line {
            true => messages
                .iter()
                .position(|message| message[VOICE].is_string())
                .unwrap_or(1),
            false => talk.told,
        };
        let mut pieces = Vec::new();
        let last = messages.len().saturating_sub(1);
        for (at, message) in messages.iter().enumerate().skip(from) {
            let (text, picture) = content(message);
            match message["role"].as_str().unwrap_or_default() {
                "assistant" if new_line => {
                    if !text.is_empty() {
                        pieces.push(note(format!("(You said: {text})")));
                    }
                }
                "assistant" if message[OWN] == true => {}
                "assistant" => pieces.push(note(text)),
                "tool" if new_line => {
                    pieces.push(note(format!("(What your steps came to: {text})")))
                }
                "tool" => {
                    let id = message["tool_call_id"].as_str().unwrap_or_default();
                    pieces.push(Piece::Result {
                        id: id.to_owned(),
                        name: called(messages, id),
                        text,
                    });
                }
                _ => {
                    if let Some(voice) = message[VOICE].as_str() {
                        let there = self.streamed.swap(false, Ordering::AcqRel);
                        pieces.push(Piece::Voice((!there).then(|| voice.to_owned())));
                    }
                    pieces.push(Piece::Say {
                        look: picture.is_some() || at == last,
                        text,
                        picture,
                    });
                }
            }
        }
        pieces
    }

    /// Tells the model to stop and waits until it did, so its next answer is the next.
    async fn interrupt(&self, talk: &mut Talk) {
        self.play(Sound::Hush);
        let frames = self.line.wire.interrupt(&mut lock(&self.said));
        self.send(frames);
        let until = Instant::now() + STOPS_WITHIN;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let event = tokio::time::timeout(left, talk.events.recv()).await;
            let Ok(Some(Event::Said(event))) = event else {
                // It never said so, or the line ended: a new one is sure to be silent.
                talk.over = true;
                return;
            };
            for heard in self.line.wire.read(&event) {
                match heard {
                    Heard::Used(used) => lock(&self.used).add(used),
                    Heard::Done | Heard::Interrupted | Heard::Failed(_) => {
                        talk.trailing = true;
                        return;
                    }
                    _ => {}
                }
            }
        }
    }

    /// The model's next answer; `None` when the line ended before it said anything, so the same can
    /// be said on a new one.
    async fn answer(
        &self,
        talk: &mut Talk,
        steps: &StepSender,
        cancel: &AtomicBool,
    ) -> Option<Result<Reply, String>> {
        let mut coming = Coming::default();
        let mut used: Option<Used> = None;
        let mut trailing = std::mem::replace(&mut talk.trailing, false);
        let mut latest = Instant::now();
        let ended = loop {
            if cancel.load(Ordering::Acquire) {
                self.interrupt(talk).await;
                break Err("The reply was stopped.".to_owned());
            }
            if latest.elapsed() > SILENT {
                talk.over = true;
                break Err(format!(
                    "The live model {} did not answer.",
                    self.line.model
                ));
            }
            let event = tokio::time::timeout(Duration::from_millis(40), talk.events.recv());
            let event = match event.await {
                Err(_) => continue,
                Ok(Some(Event::Said(event))) => event,
                Ok(ended) => {
                    talk.over = true;
                    if talk.good && coming.is_empty() {
                        return None;
                    }
                    break Err(match ended {
                        Some(Event::Ended(reason)) => reason,
                        _ => ENDED.into(),
                    });
                }
            };
            latest = Instant::now();
            talk.good = true;
            let mut end = None;
            for heard in self.line.wire.read(&event) {
                match heard {
                    Heard::Text(text) => coming.text.push_str(&text),
                    Heard::Sound(sound) => {
                        coming.sounded = self.speaker.is_some();
                        self.play(Sound::Play(sound));
                    }
                    Heard::User(words) => {
                        let mut heard = lock(&self.heard);
                        // Gemini gives pieces with their own spaces, the others whole sentences.
                        if self.line.wire != Wire::Gemini && !heard.is_empty() {
                            heard.push(' ');
                        }
                        heard.push_str(&words);
                    }
                    // Each report of one answer holds all of it so far.
                    Heard::Used(now) => used = Some(now),
                    Heard::Done | Heard::Interrupted if coming.is_empty() && trailing => {
                        trailing = false;
                    }
                    Heard::Done => end = Some(Ok(())),
                    Heard::Interrupted => end = Some(Err("The reply was cut off.".to_owned())),
                    Heard::Failed(reason) => {
                        // What the server still says about it must not meet the next answer.
                        talk.over = true;
                        end = Some(Err(self.told(&reason)));
                    }
                    call => coming.call(call, steps),
                }
            }
            if let Some(end) = end {
                break end;
            }
        };
        if let Some(used) = used {
            lock(&self.used).add(used);
        }
        talk.trailing |= !coming.calls.is_empty();
        Some(ended.map(|()| coming.reply()))
    }

    fn told(&self, reason: &str) -> String {
        let reason = gateway_words(reason.as_bytes(), &self.line.api_key)
            .unwrap_or_else(|| reason.chars().take(300).collect());
        format!("The live model {}: {reason}", self.line.model)
    }
}

/// The name of the call with that id.
fn called(messages: &[Value], id: &str) -> String {
    let calls = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten();
    let mut named = calls.filter(|call| call["id"] == id);
    named
        .next()
        .and_then(|call| call["function"]["name"].as_str())
        .unwrap_or_default()
        .to_owned()
}

fn note(text: String) -> Piece {
    Piece::Say {
        text,
        picture: None,
        look: false,
    }
}

fn content(message: &Value) -> (String, Option<String>) {
    match &message["content"] {
        Value::Array(parts) => {
            let text = parts.iter().find_map(|part| part["text"].as_str());
            let picture = parts
                .iter()
                .find_map(|part| part["image_url"]["url"].as_str());
            (
                text.unwrap_or_default().to_owned(),
                picture.map(str::to_owned),
            )
        }
        other => (other.as_str().unwrap_or_default().to_owned(), None),
    }
}

/// An answer as it arrives.
#[derive(Default)]
struct Coming {
    text: String,
    sounded: bool,
    calls: Vec<Call>,
    whole: HashSet<String>,
}

struct Call {
    at: u64,
    id: String,
    name: String,
    arguments: String,
    /// The number of this `act` call and the steps read out of it so far.
    act: Option<(usize, StepStream)>,
}

impl Coming {
    fn is_empty(&self) -> bool {
        self.text.is_empty() && !self.sounded && self.calls.is_empty()
    }

    fn call(&mut self, heard: Heard, steps: &StepSender) {
        match heard {
            Heard::CallBegins { at, id, name } => self.begin(at, id, name),
            Heard::CallGoesOn { at, piece } => {
                if let Some(call) = self.calls.iter_mut().rev().find(|call| call.at == at) {
                    call.take(&piece, steps);
                }
            }
            Heard::Call {
                at,
                id,
                name,
                arguments,
            } => {
                if !self.whole.insert(id.clone()) {
                    return;
                }
                if !self.calls.iter().any(|call| call.id == id) {
                    self.begin(at, id.clone(), name);
                }
                if let Some(call) = self.calls.iter_mut().find(|call| call.id == id) {
                    // Only what has not come in pieces already.
                    match arguments.strip_prefix(call.arguments.as_str()) {
                        Some(rest) => call.take(rest, steps),
                        None => call.arguments = arguments,
                    }
                }
            }
            _ => {}
        }
    }

    fn begin(&mut self, at: u64, id: String, name: String) {
        let acts = self.calls.iter().filter(|call| call.act.is_some()).count();
        self.calls.push(Call {
            at,
            id,
            act: (name == mind::ACT).then(|| (acts, StepStream::default())),
            name,
            arguments: String::new(),
        });
    }

    fn reply(self) -> Reply {
        let calls: Vec<Value> = self
            .calls
            .iter()
            .map(|call| {
                json!({ "id": call.id, "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments } })
            })
            .collect();
        let mut reply = mind::read_reply(json!({
            "role": "assistant", "content": self.text, "tool_calls": calls, OWN: true,
        }));
        reply.spoken = self.sounded;
        reply
    }
}

impl Call {
    /// Takes more of the arguments and gives the steps they complete to the hands.
    fn take(&mut self, piece: &str, steps: &StepSender) {
        self.arguments.push_str(piece);
        if let Some((act, stream)) = &mut self.act {
            for step in stream.push(piece) {
                let _ = steps.send((*act, step));
            }
        }
    }
}

#[async_trait]
impl Mind for LiveMind {
    fn sees(&self) -> bool {
        self.sees
    }

    async fn reply(
        &self,
        _session: &str,
        messages: Vec<Value>,
        steps: StepSender,
        cancel: Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        let mut talk = self.talk.lock().await;
        let before = self.used();
        let mut answer = None;
        // A line that ended while nobody spoke on it is worth one more.
        for _ in 0..2 {
            if talk.over {
                self.reopen(&mut talk);
            }
            let pieces = self.news(&talk, &messages);
            let frames = self.line.wire.turn(&mut lock(&self.said), &pieces);
            talk.told = messages.len();
            self.send(frames);
            answer = self.answer(&mut talk, &steps, &cancel).await;
            if answer.is_some() {
                break;
            }
        }
        let answer = answer.unwrap_or_else(|| Err(ENDED.into()));
        if let (Ok(reply), true) = (&answer, self.used() == before) {
            // The server does not say; a limit must hold all the same.
            lock(&self.used).add(Used {
                read: mind::guess(&messages),
                written: mind::guess_written(&reply.message),
            });
        }
        answer
    }

    async fn say(
        &self,
        _session: &str,
        _messages: Vec<Value>,
        _cancel: Arc<AtomicBool>,
    ) -> Result<String, String> {
        Err("A live model is not asked in writing.".into())
    }

    fn name(&self) -> String {
        self.line.model.clone()
    }

    fn used(&self) -> Used {
        *lock(&self.used)
    }

    fn hears(&self) -> bool {
        true
    }

    fn hear(&self, pcm: &[u8]) {
        self.streamed.store(true, Ordering::Release);
        let frames = self.line.wire.voice(&mut lock(&self.said), pcm);
        self.send(frames);
    }

    fn watch(&self, text: &str, picture: Option<&str>) {
        let frames = self.line.wire.glance(&mut lock(&self.said), text, picture);
        self.send(frames);
    }

    fn heard(&self) -> Option<String> {
        let heard = lock(&self.heard).trim().to_owned();
        (!heard.is_empty()).then_some(heard)
    }
}

// --- the line itself -----------------------------------------------------------------------------

fn start(line: &Arc<Line>) -> (UnboundedSender<String>, UnboundedReceiver<Event>) {
    let (orders, taken) = unbounded_channel();
    let (tell, events) = unbounded_channel();
    let line = Arc::clone(line);
    tokio::spawn(async move {
        let reason = run(&line, taken, &tell).await;
        let _ = tell.send(Event::Ended(reason));
    });
    (orders, events)
}

/// Carries frames both ways until either side ends, and says why it did.
async fn run(
    line: &Line,
    mut orders: UnboundedReceiver<String>,
    tell: &UnboundedSender<Event>,
) -> String {
    let opened = tokio::time::timeout(CONNECT_WITHIN, connect(line)).await;
    let mut socket = match opened {
        Ok(Ok(socket)) => socket,
        Ok(Err(reason)) => return reason,
        Err(_) => return format!("The live model {} did not take the call.", line.model),
    };
    if socket
        .send(Message::text(line.setup.clone()))
        .await
        .is_err()
    {
        return ENDED.into();
    }
    let mut ready = !line.wire.waits();
    loop {
        tokio::select! {
            order = orders.recv(), if ready => {
                let Some(order) = order else {
                    // Nobody needs it any more.
                    let _ = socket.close(None).await;
                    return String::new();
                };
                if socket.send(Message::text(order)).await.is_err() {
                    return ENDED.into();
                }
            }
            message = socket.next() => {
                let text = match message {
                    Some(Ok(Message::Text(text))) => text.to_string(),
                    // Google sends its JSON as bytes.
                    Some(Ok(Message::Binary(bytes))) => String::from_utf8_lossy(&bytes).into_owned(),
                    Some(Ok(Message::Close(frame))) => {
                        let why = frame.map(|frame| frame.reason.to_string()).unwrap_or_default();
                        let why = gateway_words(why.as_bytes(), &line.api_key).unwrap_or_default();
                        return match why.is_empty() {
                            true => "The live model ended the line.".into(),
                            false => format!("The live model ended the line: {why}"),
                        };
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => return ENDED.into(),
                };
                let Ok(event) = serde_json::from_str::<Value>(&text) else { continue };
                ready |= line.wire.ready(&event);
                if tell.send(Event::Said(event)).is_err() {
                    return String::new();
                }
            }
        }
    }
}

/// Opens the socket with the app's own HTTP client, so the certificates, the proxy and the addresses
/// are the ones every other request of the profile uses.
async fn connect(line: &Line) -> Result<WebSocketStream<reqwest::Upgraded>, String> {
    let failed = || format!("The live model {} could not be reached.", line.model);
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .http1_only()
        .build()
        .map_err(|_| failed())?;
    let api_key = match &line.oauth {
        Some(oauth) => oauth
            .bearer(None)
            .await
            .map_err(|problem| problem.message())?,
        None => line.api_key.clone(),
    };
    let key = generate_key();
    let mut request = client
        .get(line.url.clone())
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", &key);
    if !api_key.is_empty() {
        let (name, value) = line.wire.credential(&api_key);
        request = request.header(name, value);
    }
    for (name, value) in &line.headers {
        request = request.header(name, value);
    }
    let mut response = request.send().await.map_err(|_| failed())?;
    let status = response.status().as_u16();
    if status != 101 {
        let mut body = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            body.extend_from_slice(&chunk);
            if body.len() >= MAX_ERROR_BODY {
                body.truncate(MAX_ERROR_BODY);
                break;
            }
        }
        let words = gateway_words(&body, &api_key).unwrap_or_default();
        return Err(format!(
            "The live model {} was refused with HTTP {status}. {words}",
            line.model
        )
        .trim_end()
        .to_owned());
    }
    let accepted = response
        .headers()
        .get("sec-websocket-accept")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == derive_accept_key(key.as_bytes()));
    if !accepted {
        return Err(failed());
    }
    let socket = response.upgrade().await.map_err(|_| failed())?;
    Ok(WebSocketStream::from_raw_socket(socket, Role::Client, None).await)
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
