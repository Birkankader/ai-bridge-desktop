//! One open voice control: what was said, what is being done, and every way to end or steer it.
//!
//! * One command runs at a time. Words said meanwhile answer the open question, end the work
//!   (`dur`), wait for its end (`sonra …`) or change it: the model gets them before its next step.
//! * The user's own mouse and keyboard always win. A step waits until they are still, and the model
//!   looks again before it goes on.
//! * What cannot be taken back asks first ([`super::policy`]). No answer is a no.

use super::grammar::{self, fold, sites, Command, Local, Moment};
use super::hands::{Hands, Seen};
use super::lexicon;
use super::live::VOICE;
use super::mind::{self, Mind, Reply, Used};
use super::policy::{self, Judged, Risk};
use super::programs;
use super::speech::{Fit, Reader};
use super::store::{parse_shortcut, Config, Routine, Store};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio::task::JoinHandle;

mod card;
mod fields;
mod voice;

use card::{Card, NO_CARD};
use voice::{next_of, Utterance, Words};

/// The most replies one command may take, and how long it may last.
const MAX_ROUNDS: usize = 40;
const TOKEN_LIMIT: &str = "The model used up the limit you set. The built-in commands still work; the limit is in Settings › Voice control.";
/// How a reason starts when no model can be asked. What follows is why.
pub(super) const NO_MODEL: &str = "No model is ready for this, so only the built-in commands work.";
const MAX_TIME: Duration = Duration::from_secs(30 * 60);
/// How long a question waits for its answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// How still the user must be before the work goes on: after a click or a key, and after a move.
const STILL_AFTER_INPUT: Duration = Duration::from_millis(1_500);
const STILL_AFTER_MOVE: Duration = Duration::from_millis(600);
/// How old a look taken when the user began to speak may be.
const LOOK_AHEAD: Duration = Duration::from_secs(8);
/// How long after an answer speech still counts without the wake word.
const STILL_TALKING: Duration = Duration::from_secs(12);
/// Speech that begins this soon after the last one may be the rest of its sentence.
const GOES_ON: Duration = Duration::from_millis(2_500);
const MAX_LOG: usize = 40;
const MAX_PAST: usize = 12;
const MAX_NUMBERS: usize = 99;
/// How often the lookout looks: at first, and after many times of nothing.
const LOOK_OUT_EVERY: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 3_000 });
const LOOK_OUT_SELDOM: Duration = Duration::from_secs(10);
/// A screen that did not change is asked about again after this long: the time of day may count.
const LOOK_OUT_AGAIN: Duration = Duration::from_secs(60);
const LOOK_OUT_FOR: Duration = Duration::from_secs(2 * 60 * 60);

/// Everything a session needs from the app around it.
#[async_trait]
pub trait Outside: Send + Sync {
    fn mind(&self) -> Result<Arc<dyn Mind>, String>;
    /// Whether the model of the moment reads pictures, without making one ready to answer.
    fn sees(&self) -> bool;
    fn changed(&self, view: Value);
    async fn hand_off(&self, task: &str) -> Result<(), String>;
    fn recording_file(&self) -> Result<PathBuf, String>;
    /// What turns speech into words, when it is ready; else what is missing.
    fn hearing(&self) -> Result<String, String>;
    /// Tells the user something while they look elsewhere.
    fn notify(&self, text: &str);
    /// The user asked to close voice control.
    fn close(&self);
    /// Whether speech goes to a model that hears it.
    fn live(&self) -> bool {
        false
    }
    /// Opens a line to that model.
    fn open_line(&self, _instructions: &str) -> Result<Arc<dyn Mind>, String> {
        Err("There is no live model.".into())
    }
    /// Ends what the app says aloud.
    fn hush(&self) {}
    /// The card was opened or taken away ([`Session::has_card`]).
    fn card_changed(&self) {}
    /// The servers the app knows the user works with, each by its name with its address.
    fn sites(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

struct Question {
    id: u64,
    view: Value,
    click_only: bool,
    asked: Instant,
    answer: oneshot::Sender<bool>,
}

/// Something the user wants to be told about when it is on the screen.
struct Lookout {
    what: String,
    cancel: Arc<AtomicBool>,
}

/// What one look of the lookout came to.
enum Glance {
    Same,
    NotYet,
    Seen(String),
}

struct Running {
    cancel: Arc<AtomicBool>,
    /// Ends only the request the model is answering.
    request: Arc<AtomicBool>,
    /// The model that works on it hears the user.
    hears: bool,
}

#[derive(Default)]
struct State {
    phase: &'static str,
    command: String,
    step: Value,
    answer: String,
    log: VecDeque<Value>,
    log_id: u64,
    question: Option<Question>,
    queue: VecDeque<Words>,
    running: Option<Running>,
    /// Said while a command runs, for the model to read next.
    said: Vec<Words>,
    /// The latest speech, when it was no command and nothing was done for it yet, and when it ended:
    /// the start of a text whose `yaz` comes after a pause.
    loose: Option<(String, Instant)>,
    /// What the user says now, for a model that hears.
    utterance: Option<Utterance>,
    /// The latest speech's line in the log.
    voice_entry: u64,
    /// The answer was heard already, in the model's own voice.
    spoke: bool,
    held: bool,
    user_at: Option<Instant>,
    /// The latest input was more than a move.
    user_pressed: bool,
    /// The user did something since the latest look.
    user_took: bool,
    past: Vec<(String, String)>,
    /// The latest finished command, for `tekrar` and for saving it as a routine.
    last: Option<String>,
    dictating: bool,
    learning: Option<(String, Vec<Value>)>,
    /// The elements numbered on the screen, in the order of their numbers from 1.
    numbers: Vec<Value>,
    look: Value,
    ahead: Option<(Instant, JoinHandle<Result<Seen, String>>)>,
    heard_at: Option<Instant>,
    lookout: Option<Lookout>,
    /// The title of the only window that may be used.
    one_window: Option<String>,
    card: Option<Card>,
    /// How many cards there were.
    cards: u64,
    /// The user closed the card while it was written: the rest of it opens no other.
    card_shut: bool,
    /// The tokens the model used since the bar opened.
    used: Used,
}

pub struct Session {
    id: String,
    hands: Arc<dyn Hands>,
    outside: Arc<dyn Outside>,
    store: Arc<Store>,
    state: Mutex<State>,
    /// The programs of this computer the ears are told of.
    programs: Mutex<Vec<String>>,
    wake: Notify,
}

const NO_ANSWER: &str = "There is no answer yet.";

/// Why a step does not run now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Halt {
    Stopped,
    Spoken,
    User,
}

/// How a command ended.
#[derive(Debug, PartialEq)]
enum End {
    Done(String),
    Stopped,
    Failed(String),
    /// Nothing was said to us.
    Ignored,
}

/// How one local step ended.
enum LocalEnd {
    Done,
    Stopped,
    Denied,
    /// Not understood here after all: the model's, with the reason.
    Model(String),
    Failed(String),
}

/// Words that were not said to the app.
struct NotForUs;

/// Which of two readings of the same sound to take.
#[async_trait]
impl Reader for Session {
    fn commands(&self) -> bool {
        !self.dictating()
    }

    fn names(&self) -> Vec<String> {
        self.names_here()
    }

    fn spell(&self, words: String) -> String {
        match self.dictating() {
            true => words,
            false => lexicon::spell(&words, &self.names_here()),
        }
    }

    async fn fit(&self, words: &str) -> Fit {
        let whole = self.whole(words).filter(Command::holds_no_text);
        let fit = if whole.is_some() {
            Fit::Command
        } else {
            Fit::Open
        };
        let command = match whole.map_or_else(|| self.command_in(words), |whole| Ok(Some(whole))) {
            Ok(Some(command)) => command,
            Ok(None) if programs::named(words, &self.names_here()) => return Fit::Named,
            Ok(None) => return Fit::Text,
            Err(NotForUs) => return Fit::Stranger,
        };
        // Also one that holds text: `Metirmost'u aç ve merhaba yaz` names a program that is not here.
        let sites = self.sites(&self.store.config());
        for names in command.programs() {
            if sites::own(names, &sites).is_some() {
                continue;
            }
            let look = self.hands.call("has_app", json!({ "name": names })).await;
            if look.is_ok_and(|seen| seen.data.get("found") == Some(&Value::Null)) {
                return Fit::Stranger;
            }
        }
        fit
    }
}

impl Session {
    pub fn new(hands: Arc<dyn Hands>, outside: Arc<dyn Outside>, store: Arc<Store>) -> Arc<Self> {
        Arc::new(Self {
            id: format!("voice-control-{}", uuid::Uuid::new_v4()),
            hands,
            outside,
            store,
            state: Mutex::new(State {
                phase: "idle",
                ..State::default()
            }),
            programs: Mutex::default(),
            wake: Notify::new(),
        })
    }

    fn programs(&self) -> MutexGuard<'_, Vec<String>> {
        self.programs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The names a user may say: the programs that are here and the user's own sites.
    fn names_here(&self) -> Vec<String> {
        let sites = self.sites(&self.store.config());
        let mut names = self.programs().clone();
        names.extend(sites.into_iter().map(|(name, _)| name));
        names
    }

    fn name_site(&self, name: &str, url: &str) -> Result<(), String> {
        self.store.name_site(name, url)?;
        // With the server, so that a wrong page is noticed.
        let text = format!("{name}: {}", sites::host(url));
        self.log(json!({ "kind": "note", "code": "site_named", "text": text }));
        Ok(())
    }

    /// The model names a site. It reads pages, so a name that leads somewhere already is only the
    /// user's to give away.
    fn name_new_site(&self, name: &str, url: &str) -> Result<(), String> {
        let before = sites::own(&[fold(name)], &self.sites(&self.store.config()));
        match before {
            Some(before) if before != url => Err(format!(
                "{name} is {before} already. Only the user can change that, by saying: the address of {name} is …"
            )),
            Some(_) => Ok(()),
            None => self.name_site(name, url),
        }
    }

    /// The user's own sites: the ones they gave a name, before the servers the app knows.
    fn sites(&self, config: &Config) -> Vec<(String, String)> {
        let mut all = config.named_sites();
        all.extend(self.outside.sites());
        all
    }

    /// Asks the helper which programs are here, for the ears.
    pub async fn learn_programs(&self) {
        let Ok(seen) = self.hands.call("app_names", json!({})).await else {
            return;
        };
        let names = seen.data["names"].as_array().into_iter().flatten();
        let names: Vec<String> = names
            .filter_map(|name| name.as_str().map(str::to_owned))
            .collect();
        *self.programs() = programs::to_tell(&names);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn view(&self) -> Value {
        let config = self.store.config();
        let state = self.state();
        let cost = config
            .priced()
            .then(|| state.used.cost(config.price_read, config.price_written));
        json!({
            "phase": state.phase,
            "command": state.command,
            "step": state.step,
            "answer": state.answer,
            "log": state.log,
            "question": state.question.as_ref().map(|q| q.view.clone()),
            "queue": state.queue.iter().map(|words| &words.text).collect::<Vec<_>>(),
            "held": state.held,
            "dictating": state.dictating,
            "learning": state.learning.as_ref().map(|(name, steps)| json!({ "name": name, "steps": steps.len() })),
            "numbered": !state.numbers.is_empty(),
            "watching": state.lookout.as_ref().map(|lookout| lookout.what.clone()),
            "oneWindow": state.one_window,
            "card": state.card.as_ref().map(Card::view),
            "tokens": state.used.total(),
            // In the user's currency; `null` while they gave no price.
            "cost": cost,
        })
    }

    fn push(&self) {
        self.outside.changed(self.view());
    }

    fn set_phase(&self, phase: &'static str) {
        let mut state = self.state();
        if state.phase != phase {
            state.phase = phase;
            drop(state);
            self.push();
        }
    }

    /// Adds a line to the log: `you`, `did`, `said`, `error`, or a `note` the window translates.
    /// Gives its number.
    fn log(&self, entry: Value) -> u64 {
        let id = {
            let mut state = self.state();
            state.log_id += 1;
            let mut entry = entry;
            entry["id"] = json!(state.log_id);
            state.log.push_back(entry);
            while state.log.len() > MAX_LOG {
                state.log.pop_front();
            }
            state.log_id
        };
        self.push();
        id
    }

    /// An answer; `spoken` when the user heard it already.
    fn say(&self, text: &str, spoken: bool) {
        let mut entry = json!({ "kind": "said", "text": text });
        if spoken {
            entry["spoken"] = json!(true);
        }
        self.log(entry);
    }

    /// Tells that the helper ended by itself and this session took over.
    pub fn restarted(&self) {
        self.note("restarted");
    }

    fn note(&self, code: &str) {
        self.log(json!({ "kind": "note", "code": code }));
    }

    /// What went wrong. The ones a user meets in everyday use have a code, for the app's languages.
    fn trouble(&self, reason: &str) {
        let mut entry = json!({ "kind": "error", "text": reason });
        if reason == TOKEN_LIMIT {
            entry["code"] = json!("token_limit");
        } else if reason.starts_with(NO_MODEL) {
            entry["code"] = json!("no_model");
        }
        self.log(entry);
    }

    /// What the grammar needs to know now.
    fn moment(&self, config: &Config) -> Moment {
        let sites = self.sites(config);
        let state = self.state();
        let names = |all: &[Routine], open: bool| {
            all.iter()
                .filter(|r| !open || r.takes_words())
                .map(|r| r.name.clone())
                .collect()
        };
        Moment {
            routines: names(&config.routines, false),
            open_routines: names(&config.routines, true),
            sites,
            dictating: state.dictating,
            learning: state.learning.is_some(),
            numbered: !state.numbers.is_empty(),
        }
    }

    fn running(&self) -> bool {
        self.state().running.is_some()
    }

    /// Whether what the user says is typed.
    pub fn dictating(&self) -> bool {
        self.state().dictating
    }

    // --- what the user says and does ---------------------------------------------------------------

    /// The user began to speak: look at the screen now, so the look is there when the words are.
    pub fn listening(self: &Arc<Self>) {
        let sees = self.outside.sees();
        let mut state = self.state();
        if state.running.is_some() || !state.numbers.is_empty() || state.ahead.is_some() {
            return;
        }
        let hands = self.hands.clone();
        state.user_took = false;
        state.user_pressed = false;
        state.ahead = Some((
            Instant::now(),
            tokio::spawn(async move {
                hands
                    .call("look", json!({ "picture": sees, "fresh": true }))
                    .await
            }),
        ));
    }

    /// Words of the user. `began` is when they began to speak, for an answer to a question that was
    /// not there yet, and `ended` when they were silent again. `false` when the words were not taken
    /// (no wake word).
    pub fn hear(
        self: &Arc<Self>,
        text: &str,
        spoken: bool,
        began: Instant,
        ended: Instant,
    ) -> bool {
        let config = self.store.config();
        let Some(text) = self.addressed(text.trim(), spoken, &config) else {
            return false;
        };
        if text.is_empty() {
            return true;
        }
        {
            let mut state = self.state();
            state.heard_at = Some(Instant::now());
            if spoken {
                // These are its words.
                state.utterance = None;
            }
        }
        let moment = self.moment(&config);
        let command = grammar::read(&text, &moment);
        if !matches!(command, Some(Command::Stop)) {
            self.log(json!({ "kind": "you", "text": text }));
        }
        let (asking, loose) = {
            let mut state = self.state();
            (state.question.is_some(), state.loose.take())
        };
        let before = loose
            .filter(|(_, ended)| {
                spoken && !asking && !moment.dictating && began <= *ended + GOES_ON
            })
            .map(|(before, _)| before);
        match command {
            Some(Command::Stop) => self.stop(),
            Some(Command::Yes) if asking => self.answer_by_voice(true, spoken, began, &config),
            Some(Command::Resume) if asking => self.answer_by_voice(true, spoken, began, &config),
            Some(Command::No) if asking => {
                self.answer(None, false);
            }
            Some(Command::Pause) if self.running() => self.hold(true),
            Some(Command::Resume) if self.running() => self.hold(false),
            Some(Command::Close) => self.outside.close(),
            Some(Command::NewConversation) => self.forget_conversation(),
            Some(Command::Dictate) => {
                self.state().dictating = true;
                self.note("dictation_on");
            }
            Some(Command::StopDictation) => {
                self.state().dictating = false;
                self.note("dictation_off");
            }
            Some(Command::Learned) => self.learned(),
            // Also while something runs: it is not about that.
            Some(Command::Do(steps)) if steps == [Local::StopWatching] => self.stop_watching(),
            Some(Command::Later(later)) => {
                if self.running() {
                    self.state().queue.push_back(later.into());
                    self.push();
                } else {
                    let steps = match grammar::read(&later, &moment) {
                        Some(Command::Do(steps)) => Some(steps),
                        _ => None,
                    };
                    self.begin(later.into(), steps);
                }
            }
            _ if moment.dictating => {
                let typed = json!({ "do": "type", "text": format!("{text} ") });
                self.begin(text.into(), Some(vec![Local::Act(typed)]));
            }
            Some(Command::Do(_)) if before.is_some() && grammar::ends_in_type(&text) => {
                // The user paused inside the text: all of it is what they want typed.
                self.instead(&before.unwrap_or_default(), &text, &moment);
            }
            command => {
                if asking {
                    self.answer(None, false);
                }
                let running = self.running();
                if spoken && command.is_none() && (!running || before.is_some()) {
                    let whole = before.map_or_else(|| text.clone(), |b| format!("{b} {text}"));
                    self.state().loose = Some((whole, ended));
                }
                if running {
                    self.steer(text.into());
                } else {
                    let steps = match command {
                        Some(Command::Do(steps)) => Some(steps),
                        _ => None,
                    };
                    self.begin(text.into(), steps);
                }
            }
        }
        true
    }

    /// Runs the command that `before` and `text` are together, in place of what `before` alone began.
    fn instead(self: &Arc<Self>, before: &str, text: &str, moment: &Moment) {
        let whole = format!("{before} {text}");
        let running = {
            let mut state = self.state();
            if state
                .past
                .last()
                .is_some_and(|(said, _)| before.starts_with(said.as_str()))
            {
                state.past.pop();
            }
            match &state.running {
                Some(running) => {
                    running.cancel.store(true, Ordering::Release);
                    running.request.store(true, Ordering::Release);
                    state.said.clear();
                    state.queue.push_front(whole.clone().into());
                    true
                }
                None => false,
            }
        };
        if running {
            self.wake.notify_waiters();
            return;
        }
        let steps = match grammar::read(&whole, moment) {
            Some(Command::Do(steps)) => Some(steps),
            _ => None,
        };
        self.begin(whole.into(), steps);
    }

    /// Whether these words are a whole command by themselves, so nobody has to wait for more. Text
    /// to be typed may always go on.
    pub fn complete(&self, text: &str) -> bool {
        self.whole(text).is_some()
    }

    fn whole(&self, text: &str) -> Option<Command> {
        let config = self.store.config();
        if self.state().dictating {
            let moment = Moment {
                dictating: true,
                ..Moment::default()
            };
            return grammar::read(text, &moment)
                .filter(|c| matches!(c, Command::StopDictation | Command::Stop));
        }
        let text = self.addressed(text.trim(), true, &config)?;
        let moment = self.moment(&config);
        grammar::read(&text, &moment).filter(|command| match command {
            Command::Later(_) => false,
            Command::Do(steps) => match steps.last() {
                Some(Local::Act(step)) => step["do"] != "type",
                Some(Local::Watch(_)) => false,
                // More words may belong in its blanks.
                Some(Local::RunRoutine(name, _)) => !moment.open_routines.contains(name),
                _ => true,
            },
            _ => true,
        })
    }

    /// What the grammar makes of these words.
    fn command_in(&self, text: &str) -> Result<Option<Command>, NotForUs> {
        let config = self.store.config();
        if self.state().dictating {
            return Ok(None);
        }
        let text = self.addressed(text.trim(), true, &config).ok_or(NotForUs)?;
        Ok(grammar::read(&text, &self.moment(&config)))
    }

    /// The words without the wake word; `None` when one is set and was not said.
    fn addressed(&self, text: &str, spoken: bool, config: &Config) -> Option<String> {
        let wake = fold(config.wake_word.trim());
        if wake.is_empty() {
            return Some(text.to_owned());
        }
        let folded = fold(text);
        if let Some(rest) = folded.trim_start().strip_prefix(&wake) {
            if !rest.starts_with(|c: char| c.is_alphanumeric()) {
                let words = wake.split_whitespace().count();
                let rest: Vec<&str> = text.split_whitespace().skip(words).collect();
                return Some(rest.join(" "));
            }
        }
        let state = self.state();
        let talking = state.running.is_some()
            || state.dictating
            || state.learning.is_some()
            || state
                .heard_at
                .is_some_and(|at| at.elapsed() < STILL_TALKING);
        (!spoken || talking).then(|| text.to_owned())
    }

    fn answer_by_voice(&self, yes: bool, spoken: bool, began: Instant, config: &Config) {
        if spoken {
            let (asked, click_only) = match &self.state().question {
                Some(q) => (q.asked, q.click_only),
                None => return,
            };
            // Speech that began before the question was there does not answer it.
            if began < asked {
                return;
            }
            if click_only || !config.confirm_by_voice {
                self.note("needs_click");
                return;
            }
        }
        self.answer(None, yes);
    }

    /// Answers the open question; `id` when a button did, so an old one answers nothing.
    pub fn answer(&self, id: Option<u64>, yes: bool) -> bool {
        let question = {
            let mut state = self.state();
            if id.is_some_and(|id| state.question.as_ref().is_none_or(|q| q.id != id)) {
                return false;
            }
            state.question.take()
        };
        let Some(question) = question else {
            return false;
        };
        let _ = question.answer.send(yes);
        self.push();
        true
    }

    /// Ends everything: what runs, what waits, dictation, learning, drawings and held keys.
    pub fn stop(&self) {
        let was = {
            let mut state = self.state();
            state.queue.clear();
            state.said.clear();
            state.loose = None;
            state.utterance = None;
            state.held = false;
            state.question = None;
            state.dictating = false;
            state.learning = None;
            state.numbers.clear();
            if let Some((_, look)) = state.ahead.take() {
                look.abort();
            }
            match &state.running {
                Some(running) => {
                    running.cancel.store(true, Ordering::Release);
                    running.request.store(true, Ordering::Release);
                    true
                }
                None => false,
            }
        };
        self.hands.release();
        self.outside.hush();
        self.wake.notify_waiters();
        let hands = self.hands.clone();
        tokio::spawn(async move {
            let _ = hands.call("learn", json!({ "on": false })).await;
            let _ = hands.call("clear", json!({})).await;
        });
        if was {
            self.note("stopped");
        } else if self.state().lookout.is_some() {
            self.stop_watching();
        } else {
            self.push();
        }
    }

    /// Voice control closes.
    pub fn end(&self) {
        if let Some(lookout) = self.state().lookout.take() {
            lookout.cancel.store(true, Ordering::Release);
        }
        self.stop();
        self.close_card();
    }

    pub fn stop_watching(&self) {
        match self.state().lookout.take() {
            Some(lookout) => lookout.cancel.store(true, Ordering::Release),
            None => return self.push(),
        }
        self.note("watching_off");
    }

    pub fn hold(&self, on: bool) {
        {
            let mut state = self.state();
            state.held = on;
            if !on {
                state.user_at = None;
            }
        }
        self.wake.notify_waiters();
        self.push();
    }

    pub fn forget_conversation(&self) {
        {
            let mut state = self.state();
            state.past.clear();
            state.log.clear();
            state.answer.clear();
            state.command.clear();
        }
        self.push();
    }

    fn steer(&self, words: Words) {
        {
            let mut state = self.state();
            state.said.push(words);
            if let Some(running) = &state.running {
                running.request.store(true, Ordering::Release);
            }
        }
        self.wake.notify_waiters();
    }

    /// Something the user did with the mouse or keyboard, from the helper.
    pub fn user_did(&self, event: &Value) {
        let kind = event["kind"].as_str().unwrap_or_default();
        if kind == "escape_twice" {
            if self.running() || self.state().dictating || self.state().learning.is_some() {
                self.stop();
            }
            return;
        }
        let shortcut = parse_shortcut(&self.store.config().shortcut).ok();
        if kind == "key" && shortcut.is_some_and(|s| event["vk"].as_u64() == Some(s.key as u64)) {
            let held = |name: &str| {
                event["modifiers"]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|m| m == name))
            };
            if held("ctrl") || held("alt") || held("meta") {
                return;
            }
        }
        let mut state = self.state();
        if let Some((_, steps)) = &mut state.learning {
            learn(steps, event);
            drop(state);
            self.push();
            return;
        }
        state.user_at = Some(Instant::now());
        state.user_pressed |= kind != "move";
        state.user_took = true;
    }

    fn learned(&self) {
        let Some((name, steps)) = self.state().learning.take() else {
            return;
        };
        let hands = self.hands.clone();
        tokio::spawn(async move {
            let _ = hands.call("learn", json!({ "on": false })).await;
        });
        self.set_phase("idle");
        if steps.is_empty() {
            self.note("nothing_learned");
            return;
        }
        match self.store.save_routine(&name, Vec::new(), steps) {
            Ok(()) => {
                self.log(json!({ "kind": "note", "code": "learned", "text": name }));
            }
            Err(error) => self.trouble(&error),
        }
    }

    // --- one command -----------------------------------------------------------------------------

    fn begin(self: &Arc<Self>, words: Words, steps: Option<Vec<Local>>) {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut state = self.state();
            state.running = Some(Running {
                cancel: cancel.clone(),
                request: Arc::default(),
                hears: false,
            });
            state.phase = "acting";
            state.command = words.text.clone();
            state.answer.clear();
            state.step = Value::Null;
            state.held = false;
            state.said.clear();
        }
        let session = Arc::clone(self);
        tokio::spawn(async move { session.work(words, steps, cancel).await });
    }

    async fn work(
        self: Arc<Self>,
        mut words: Words,
        mut steps: Option<Vec<Local>>,
        mut cancel: Arc<AtomicBool>,
    ) {
        loop {
            let started = Instant::now();
            let cards = self.state().cards;
            let end = self.command(&words, steps.take(), &cancel, 0).await;
            let text = self.words_of(&words);
            let spoke = std::mem::take(&mut self.state().spoke);
            tracing::info!(
                ms = started.elapsed().as_millis() as u64,
                ok = matches!(end, End::Done(_)),
                "a voice command ended"
            );
            let (outcome, answer) = match &end {
                End::Done(answer) => ("done", answer.clone()),
                End::Stopped => ("stopped", String::new()),
                End::Failed(reason) => ("failed", reason.clone()),
                End::Ignored => ("ignored", String::new()),
            };
            match &end {
                End::Done(answer) if !answer.is_empty() => self.say(answer, spoke),
                End::Failed(reason) => self.trouble(reason),
                End::Ignored => self.note("not_for_me"),
                _ => {}
            }
            if !matches!(end, End::Ignored) {
                self.store.note_command(&text, outcome, &answer);
            }
            let next = {
                let mut state = self.state();
                if !answer.is_empty() {
                    Self::answered_since(&mut state, cards);
                }
                state.answer = answer.clone();
                state.step = Value::Null;
                state.question = None;
                if matches!(end, End::Done(_) | End::Failed(_)) {
                    state.last = Some(text.clone());
                    state.past.push((text.clone(), answer));
                    let extra = state.past.len().saturating_sub(MAX_PAST);
                    state.past.drain(..extra);
                }
                state.heard_at = Some(Instant::now());
                // Words that came as the work ended are a command of their own.
                let said = std::mem::take(&mut state.said);
                let next = next_of(said, &mut state.queue);
                match &next {
                    Some(next) => {
                        cancel = Arc::new(AtomicBool::new(false));
                        state.running = Some(Running {
                            cancel: cancel.clone(),
                            request: Arc::default(),
                            hears: false,
                        });
                        state.command = next.text.clone();
                    }
                    None => {
                        state.running = None;
                        state.phase = if state.learning.is_some() {
                            "learning"
                        } else {
                            "idle"
                        };
                    }
                }
                next
            };
            self.push();
            let Some(next) = next else { return };
            steps = self.understood(&next.text);
            words = next;
        }
    }

    fn understood(&self, text: &str) -> Option<Vec<Local>> {
        let moment = Moment {
            dictating: false,
            learning: false,
            numbered: false,
            ..self.moment(&self.store.config())
        };
        match grammar::read(text, &moment) {
            Some(Command::Do(steps)) => Some(steps),
            _ => None,
        }
    }

    /// Runs one command here when it was understood, else with the model.
    async fn command(
        self: &Arc<Self>,
        words: &Words,
        steps: Option<Vec<Local>>,
        cancel: &Arc<AtomicBool>,
        depth: usize,
    ) -> End {
        let mut told = String::new();
        if let Some(steps) = steps {
            let mut done = Vec::new();
            for step in &steps {
                let end = self.local(step, cancel, depth).await;
                match end {
                    LocalEnd::Done => done.push(format!("{step:?}")),
                    LocalEnd::Stopped => return End::Stopped,
                    LocalEnd::Denied => return End::Done(String::new()),
                    LocalEnd::Failed(reason) => return End::Failed(reason),
                    LocalEnd::Model(reason) => {
                        told = format!("(The app tried this by itself: {reason}");
                        if !done.is_empty() {
                            told.push_str(&format!(
                                " Already done, do not repeat: {}.",
                                done.join("; ")
                            ));
                        }
                        told.push(')');
                        break;
                    }
                }
            }
            if told.is_empty() {
                return End::Done(String::new());
            }
        }
        self.think(words, &told, cancel).await
    }

    fn cancelled(cancel: &AtomicBool) -> bool {
        cancel.load(Ordering::Acquire)
    }

    /// Waits until a step may run.
    async fn clear_to_go(&self, cancel: &AtomicBool) -> Result<(), Halt> {
        let mut waited_for_user = false;
        loop {
            if Self::cancelled(cancel) {
                return Err(Halt::Stopped);
            }
            let wait = {
                let mut state = self.state();
                if !state.said.is_empty() {
                    return Err(Halt::Spoken);
                }
                if state.held {
                    Some("paused")
                } else if state.user_took {
                    let still = if state.user_pressed {
                        STILL_AFTER_INPUT
                    } else {
                        STILL_AFTER_MOVE
                    };
                    if state.user_at.is_none_or(|at| at.elapsed() >= still) {
                        state.user_took = false;
                        // A moved pointer changes nothing the look showed.
                        waited_for_user = std::mem::take(&mut state.user_pressed);
                        None
                    } else if self.store.config().resume_after_user {
                        Some("yielding")
                    } else {
                        state.held = true;
                        Some("paused")
                    }
                } else {
                    None
                }
            };
            match wait {
                Some(phase) => {
                    self.set_phase(phase);
                    tokio::select! {
                        () = self.wake.notified() => {}
                        () = tokio::time::sleep(Duration::from_millis(100)) => {}
                    }
                }
                None if waited_for_user => return Err(Halt::User),
                None => return Ok(()),
            }
        }
    }

    async fn look(&self, picture: bool) -> Result<Seen, String> {
        // One taken as the user began to speak, unless they changed something since.
        let ahead = self.state().ahead.take();
        if let Some((at, look)) = ahead {
            let fits = at.elapsed() < LOOK_AHEAD && !self.state().user_took;
            if fits {
                if let Ok(Ok(seen)) = look.await {
                    if !picture || seen.picture.is_some() {
                        self.state().look = seen.data.clone();
                        return Ok(seen);
                    }
                }
            } else {
                look.abort();
            }
        }
        {
            let mut state = self.state();
            state.user_took = false;
            state.user_pressed = false;
            state.numbers.clear();
        }
        let seen = self
            .hands
            .call("look", json!({ "picture": picture, "fresh": true }))
            .await?;
        self.state().look = seen.data.clone();
        Ok(seen)
    }

    /// Asks the user. No answer in time is a no.
    async fn ask(&self, judged: Judged, step: &Value, cancel: &AtomicBool) -> bool {
        let (answer, mut answered) = oneshot::channel();
        {
            let mut state = self.state();
            state.log_id += 1;
            let id = state.log_id;
            let click_only = judged.risk == Risk::Click;
            state.question = Some(Question {
                id,
                view: json!({ "id": id, "effect": judged.effect, "step": step, "clickOnly": click_only, "window": state.look["window"]["title"] }),
                click_only,
                asked: Instant::now(),
                answer,
            });
        }
        self.set_phase("asking");
        self.push();
        let deadline = Instant::now() + ANSWER_WITHIN;
        let yes = loop {
            tokio::select! {
                answer = &mut answered => break answer.unwrap_or(false),
                () = tokio::time::sleep(Duration::from_millis(150)) => {
                    if Self::cancelled(cancel) || Instant::now() > deadline {
                        break false;
                    }
                }
            }
        };
        {
            let mut state = self.state();
            state.question = None;
            // The answer itself may have been a click or a key.
            state.user_took = false;
            state.user_pressed = false;
        }
        self.set_phase("acting");
        yes
    }

    /// Whether a step may run, after the mode, the policy and the user had their say. `asked` is
    /// true when the user themself named exactly this step, so only what cannot be undone asks. The
    /// mode that asks first asks for those too: the words may have been heard wrong.
    async fn allowed(
        &self,
        step: &Value,
        look: &Value,
        pointed: Option<&Value>,
        asked: bool,
        cancel: &AtomicBool,
    ) -> bool {
        let mut judged = policy::judge(step, look, pointed);
        if asked && judged.risk == Risk::Ask {
            judged.risk = Risk::None;
        }
        if self.store.config().mode == "confirm" && judged.risk == Risk::None {
            judged.risk = Risk::Ask;
        }
        judged.risk == Risk::None || self.ask(judged, &describe(step, look), cancel).await
    }

    fn record(&self, step: Value) {
        self.state().step = step.clone();
        self.log(json!({ "kind": "did", "step": step }));
    }

    // --- without the model ---------------------------------------------------------------------------

    async fn local(
        self: &Arc<Self>,
        step: &Local,
        cancel: &Arc<AtomicBool>,
        depth: usize,
    ) -> LocalEnd {
        // The user's own hand on the mouse says nothing against a step they just asked for.
        match self.clear_to_go(cancel).await {
            Ok(()) | Err(Halt::User) => {}
            Err(_) => return LocalEnd::Stopped,
        }
        self.set_phase("acting");
        let ended = |result: Result<Seen, String>| match result {
            Ok(_) => LocalEnd::Done,
            Err(reason) => LocalEnd::Failed(reason),
        };
        match step {
            Local::Fill { .. }
            | Local::Turn { .. }
            | Local::Pick { .. }
            | Local::Drag { .. }
            | Local::ScrollTo(_)
            | Local::WaitFor(_) => self.by_name(step, cancel).await,
            Local::Act(step) => self.local_act(step.clone(), cancel).await,
            Local::Open { names, url } => {
                let step = json!({ "do": "open_app", "name": names, "url": url });
                match self.local_act(step, cancel).await {
                    LocalEnd::Failed(reason) => LocalEnd::Model(reason),
                    end => end,
                }
            }
            Local::Site(url) => {
                let step = json!({ "do": "open_url", "url": url });
                self.local_act(step, cancel).await
            }
            Local::NameSite { name, url } => {
                let url = match url {
                    Some(url) => Some(url.clone()),
                    None => match self.hands.call("page", json!({})).await {
                        Ok(seen) => seen.data["url"].as_str().map(str::to_owned),
                        Err(reason) => return LocalEnd::Failed(reason),
                    },
                };
                let Some(url) = url else {
                    self.note("no_page");
                    return LocalEnd::Done;
                };
                match self.name_site(name, &url) {
                    Ok(()) => LocalEnd::Done,
                    Err(reason) => LocalEnd::Failed(reason),
                }
            }
            Local::Switch(names) => {
                let step = json!({ "do": "switch_window", "window": names });
                match self.local_act(step, cancel).await {
                    // Not open yet: open it.
                    LocalEnd::Failed(_) => {
                        let url = sites::own(names, &self.sites(&self.store.config()))
                            .or_else(|| sites::known(names));
                        let step = json!({ "do": "open_app", "name": names, "url": url });
                        match self.local_act(step, cancel).await {
                            LocalEnd::Failed(reason) => LocalEnd::Model(reason),
                            end => end,
                        }
                    }
                    end => end,
                }
            }
            Local::Click { names, click } => {
                let look = match self.look(false).await {
                    Ok(seen) => seen.data,
                    Err(reason) => return LocalEnd::Failed(reason),
                };
                match named(&look, names).as_slice() {
                    [] => LocalEnd::Model(format!("no control is named {:?}.", names[0])),
                    [one] => {
                        let step = json!({ "do": click, "element": one["id"] });
                        self.local_act(step, cancel).await
                    }
                    several => {
                        let several: Vec<Value> = several.iter().map(|e| (*e).clone()).collect();
                        self.number(several, "choose_number").await
                    }
                }
            }
            Local::Number(n, click) => {
                let element = self.state().numbers.get(n.wrapping_sub(1)).cloned();
                match element {
                    Some(element) => {
                        self.state().numbers.clear();
                        let step = json!({ "do": click, "element": element["id"] });
                        let end = self.local_act(step, cancel).await;
                        let _ = self.hands.call("clear", json!({})).await;
                        end
                    }
                    None => LocalEnd::Model(format!("no number {n} is on the screen.")),
                }
            }
            Local::ShowNumbers => {
                let look = match self.look(false).await {
                    Ok(seen) => seen.data,
                    Err(reason) => return LocalEnd::Failed(reason),
                };
                let controls: Vec<Value> = look["elements"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|e| e["kind"] == "control" && e["disabled"] != true)
                    .take(MAX_NUMBERS)
                    .cloned()
                    .collect();
                if controls.is_empty() {
                    return LocalEnd::Failed("This window lists no controls to number.".into());
                }
                self.number(controls, "numbered").await
            }
            Local::ClearMarks => {
                self.state().numbers.clear();
                ended(self.hands.call("clear", json!({})).await)
            }
            Local::PointAt(names) => {
                let look = match self.look(false).await {
                    Ok(seen) => seen.data,
                    Err(reason) => return LocalEnd::Failed(reason),
                };
                let found = named(&look, names);
                if found.is_empty() || found.len() > 5 {
                    return LocalEnd::Model(format!("no control is named {:?}.", names[0]));
                }
                let marks: Vec<Value> = found
                    .iter()
                    .map(|e| json!({ "shape": "circle", "element": e["id"], "text": e["name"] }))
                    .collect();
                ended(
                    self.hands
                        .call("show", json!({ "marks": marks, "clear": true }))
                        .await,
                )
            }
            Local::CopyScreen => {
                let end = self.hands.call("copy", json!({})).await;
                if end.is_ok() {
                    self.note("copied");
                }
                ended(end)
            }
            Local::Record(seconds) => match self.film(*seconds, false).await {
                Ok(_) => LocalEnd::Done,
                Err(reason) => LocalEnd::Failed(reason),
            },
            Local::Remember(text) => match self.store.remember(text, None) {
                Ok(()) => {
                    self.note("remembered");
                    LocalEnd::Done
                }
                Err(reason) => LocalEnd::Failed(reason),
            },
            Local::RememberHere(text) => {
                let kept = match self.look(false).await {
                    Ok(_) => self.remember_here(text),
                    Err(reason) => Err(reason),
                };
                kept.map_or_else(LocalEnd::Failed, |()| LocalEnd::Done)
            }
            Local::Screen(number) => {
                self.look_at_screen(*number)
                    .await
                    .map_or_else(LocalEnd::Failed, |there| {
                        if there {
                            LocalEnd::Done
                        } else {
                            LocalEnd::Denied
                        }
                    })
            }
            Local::Forget(text) => match self.store.forget(text) {
                Ok(0) => {
                    self.note("nothing_to_forget");
                    LocalEnd::Done
                }
                Ok(_) => {
                    self.note("forgotten");
                    LocalEnd::Done
                }
                Err(reason) => LocalEnd::Failed(reason),
            },
            Local::SaveRoutine(name) => {
                let Some(last) = self.state().last.clone() else {
                    return LocalEnd::Failed("There is no earlier command to save.".into());
                };
                match self.store.save_routine(name, vec![last], Vec::new()) {
                    Ok(()) => {
                        self.log(json!({ "kind": "note", "code": "routine_saved", "text": name }));
                        LocalEnd::Done
                    }
                    Err(reason) => LocalEnd::Failed(reason),
                }
            }
            Local::Learn(name) => {
                if let Err(reason) = self.hands.call("learn", json!({ "on": true })).await {
                    return LocalEnd::Failed(reason);
                }
                self.state().learning = Some((name.clone(), Vec::new()));
                self.log(json!({ "kind": "note", "code": "learning", "text": name }));
                LocalEnd::Done
            }
            Local::RunRoutine(name, words) => self.routine(name, words, cancel, depth).await,
            Local::Watch(what) => {
                self.look_out_for(what);
                LocalEnd::Done
            }
            Local::StopWatching => {
                self.stop_watching();
                LocalEnd::Done
            }
            Local::OneWindow(on) => match self.one_window(*on).await {
                Ok(()) => LocalEnd::Done,
                Err(reason) => LocalEnd::Failed(reason),
            },
            Local::OwnBrowser(url) => {
                self.local_act(json!({ "do": "open_own_browser", "url": url }), cancel)
                    .await
            }
            Local::Check => {
                self.check(cancel).await;
                LocalEnd::Done
            }
            Local::CopyAnswer => match self.copy_answer().await {
                Ok(()) => LocalEnd::Done,
                Err(reason) => LocalEnd::Failed(reason),
            },
            Local::CopyCard => match self.copy_card().await {
                Ok(()) => LocalEnd::Done,
                Err(reason) => LocalEnd::Failed(reason),
            },
            Local::CloseCard if self.close_card() => LocalEnd::Done,
            Local::CloseCard => LocalEnd::Failed(NO_CARD.into()),
            Local::TypeAnswer => match self.latest_answer() {
                Some(text) => {
                    self.local_act(json!({ "do": "type", "text": text }), cancel)
                        .await
                }
                None => LocalEnd::Failed(NO_ANSWER.into()),
            },
            Local::Repeat => {
                let Some(last) = self.state().last.clone() else {
                    return LocalEnd::Failed("There is nothing to repeat yet.".into());
                };
                if depth > 2 {
                    return LocalEnd::Failed("There is nothing to repeat yet.".into());
                }
                self.again(&last, cancel, depth).await
            }
        }
    }

    /// Keeps to the window in front, or to none.
    pub async fn one_window(&self, on: bool) -> Result<(), String> {
        let seen = self.hands.call("one_window", json!({ "on": on })).await?;
        let title = seen.data["window"].as_str().map(str::to_owned);
        self.state().one_window = title.clone();
        let code = if on { "one_window" } else { "all_windows" };
        self.log(json!({ "kind": "note", "code": code, "text": title }));
        Ok(())
    }

    /// Keeps something for the program of the last look.
    fn remember_here(&self, text: &str) -> Result<(), String> {
        let app = self.state().look["window"]["process"]
            .as_str()
            .filter(|app| !app.is_empty())
            .map(str::to_owned)
            .ok_or("There is no program in front to remember this for.")?;
        self.store.remember(text, Some(&app))?;
        self.log(json!({ "kind": "note", "code": "remembered_here", "text": app }));
        Ok(())
    }

    /// Looks at this screen from now on, counted from 1; 0 is the one the window in front is on.
    /// `false` when the computer has no such screen, which it then says.
    async fn look_at_screen(&self, number: u32) -> Result<bool, String> {
        let seen = self.look(false).await?;
        let there = seen.data["displays"].as_u64().unwrap_or(1);
        if u64::from(number) > there {
            self.log(
                json!({ "kind": "note", "code": "screen_missing", "text": there.to_string() }),
            );
            return Ok(false);
        }
        let patch = json!({ "display": number });
        self.store.patch(patch.as_object().expect("an object"))?;
        self.hands
            .call("setup", self.store.config().for_helper())
            .await?;
        let code = if number > 0 { "screen" } else { "screen_free" };
        self.log(json!({ "kind": "note", "code": code, "text": number.to_string() }));
        Ok(true)
    }

    /// The model, unless it used up what the user lets it use while the bar is open.
    fn mind(&self) -> Result<Arc<dyn Mind>, String> {
        self.within_limit()?;
        self.outside.mind()
    }

    fn within_limit(&self) -> Result<(), String> {
        let config = self.store.config();
        let used = self.state().used;
        let cost = used.cost(config.price_read, config.price_written);
        if config.token_limit > 0 && used.total() >= config.token_limit
            || config.cost_limit > 0.0 && cost >= config.cost_limit
        {
            return Err(TOKEN_LIMIT.into());
        }
        Ok(())
    }

    /// Adds what `mind` used since it was last `counted`.
    fn count(&self, mind: &dyn Mind, counted: &mut Used) {
        let used = mind.used();
        self.state().used.add(used.since(*counted));
        *counted = used;
        self.push();
    }

    fn latest_answer(&self) -> Option<String> {
        if let Some(card) = self.card_text(true) {
            return Some(card);
        }
        let state = self.state();
        let answers = state.past.iter().rev().map(|(_, answer)| answer);
        answers.clone().find(|answer| !answer.is_empty()).cloned()
    }

    /// Puts the latest answer on the clipboard.
    pub async fn copy_answer(&self) -> Result<(), String> {
        let text = self.latest_answer().ok_or(NO_ANSWER)?;
        self.copy(&text).await
    }

    async fn copy(&self, text: &str) -> Result<(), String> {
        self.hands
            .call("copy_text", json!({ "text": text }))
            .await?;
        self.note("answer_copied");
        Ok(())
    }

    /// Tries every part once and logs what each came to; the window adds its microphone.
    async fn check(&self, cancel: &Arc<AtomicBool>) {
        let ms = |since: Instant| since.elapsed().as_millis() as u64;
        let line = |part: &str, result: Result<String, String>, ms: u64| {
            let ok = result.is_ok();
            let detail = result.unwrap_or_else(|reason| reason);
            json!({ "part": part, "ok": ok, "detail": detail, "ms": ms })
        };
        let at = Instant::now();
        let seen = self
            .hands
            .call("look", json!({ "picture": true, "fresh": true }))
            .await;
        let shown = seen.map(|seen| {
            let title = seen.data["window"]["title"].as_str().unwrap_or_default();
            title.chars().take(60).collect()
        });
        let hands = line("hands", shown, ms(at));
        let hearing = line("hearing", self.outside.hearing(), 0);
        self.set_phase("thinking");
        let at = Instant::now();
        let model = match self.mind() {
            Ok(mind) => {
                let ask = json!({ "role": "user", "content": "Answer with the one word OK." });
                let answer = mind.say(&self.id, vec![ask], cancel.clone()).await;
                self.count(mind.as_ref(), &mut Used::default());
                answer.map(|_| mind.name())
            }
            Err(reason) => Err(reason),
        };
        let mut parts = vec![hands, hearing, line("model", model, ms(at))];
        if self.outside.live() {
            let at = Instant::now();
            parts.push(line("live", self.check_live(cancel).await, ms(at)));
        }
        self.log(json!({ "kind": "check", "parts": parts }));
    }

    /// Opens a line and has the live model answer on it.
    async fn check_live(&self, cancel: &Arc<AtomicBool>) -> Result<String, String> {
        self.within_limit()?;
        let mind = self.outside.open_line("You are being tested.")?;
        let ask = json!({ "role": "user", "content": "Answer with the one word OK." });
        let messages = vec![json!({ "role": "system", "content": "" }), ask];
        let (steps, _none) = tokio::sync::mpsc::unbounded_channel();
        let answer = mind.reply(&self.id, messages, steps, cancel.clone()).await;
        self.count(mind.as_ref(), &mut Used::default());
        answer.map(|_| mind.name())
    }

    // --- looking out -----------------------------------------------------------------------------------

    /// Looks at the screen from time to time until the model sees `what`, and tells the user then.
    /// The user works on meanwhile; one thing is looked out for at a time.
    fn look_out_for(self: &Arc<Self>, what: &str) {
        let cancel = Arc::new(AtomicBool::new(false));
        let lookout = Lookout {
            what: what.to_owned(),
            cancel: cancel.clone(),
        };
        if let Some(before) = self.state().lookout.replace(lookout) {
            before.cancel.store(true, Ordering::Release);
        }
        self.log(json!({ "kind": "note", "code": "watching", "text": what }));
        let (session, what) = (Arc::clone(self), what.to_owned());
        tokio::spawn(async move { session.look_out(what, cancel).await });
    }

    async fn look_out(&self, what: String, cancel: Arc<AtomicBool>) {
        let began = Instant::now();
        let mut every = LOOK_OUT_EVERY;
        let (mut window, mut asked, mut failed) = (Value::Null, None, 0);
        let end = loop {
            // A command has the screen for itself; this waits.
            if !self.running() {
                match self.glance(&what, &mut window, &mut asked, &cancel).await {
                    _ if Self::cancelled(&cancel) => return,
                    Ok(Glance::Same) => {}
                    Ok(Glance::NotYet) => {
                        failed = 0;
                        every = (every * 5 / 4).min(LOOK_OUT_SELDOM);
                    }
                    Ok(Glance::Seen(text)) => break Ok(Some(text)),
                    Err(reason) => {
                        failed += 1;
                        if failed >= 3 {
                            break Err(reason);
                        }
                    }
                }
            }
            if began.elapsed() > LOOK_OUT_FOR {
                break Ok(None);
            }
            tokio::time::sleep(every).await;
            if Self::cancelled(&cancel) {
                return;
            }
        };
        {
            let mut state = self.state();
            let mine = |lookout: &Lookout| Arc::ptr_eq(&lookout.cancel, &cancel);
            if !state.lookout.as_ref().is_some_and(mine) {
                return;
            }
            state.lookout = None;
        }
        match end {
            Ok(Some(text)) => {
                let text = if text.is_empty() { what.clone() } else { text };
                self.outside.notify(&text);
                {
                    let mut state = self.state();
                    if state.running.is_none() {
                        state.command = what.clone();
                        state.answer = text.clone();
                    }
                    state
                        .past
                        .push((format!("(Tell me when: {what})"), text.clone()));
                }
                self.log(json!({ "kind": "said", "text": text }));
            }
            Ok(None) => self.note("watching_over"),
            Err(reason) => self.trouble(&reason),
        }
    }

    /// One look and, when something is different, one question to the model. `window` is the one
    /// that was in front at the start: its controls are read also while the user works in another.
    async fn glance(
        &self,
        what: &str,
        window: &mut Value,
        asked: &mut Option<Instant>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Glance, String> {
        let mind = self.mind()?;
        let again = asked.is_none_or(|at: Instant| at.elapsed() > LOOK_OUT_AGAIN);
        let look = json!({ "picture": mind.sees(), "fresh": again, "window": window });
        let seen = self.hands.call("glance", look).await?;
        if seen.data["locked"] == true || seen.data["unchanged"] == true && !again {
            return Ok(Glance::Same);
        }
        *window = seen.data["handle"].clone();
        *asked = Some(Instant::now());
        let config = self.store.config();
        let messages = vec![
            json!({ "role": "system", "content": mind::lookout_prompt(what, &config.language) }),
            mind::user_message(mind::tell(&seen.data), seen.picture.as_deref()),
        ];
        let answer = mind.say(&self.id, messages, cancel.clone()).await;
        self.count(mind.as_ref(), &mut Used::default());
        let answer = answer?;
        Ok(match mind::seen_by_lookout(&answer) {
            Some(text) => Glance::Seen(text),
            None => Glance::NotYet,
        })
    }

    /// Runs other words as part of this command.
    async fn again(
        self: &Arc<Self>,
        text: &str,
        cancel: &Arc<AtomicBool>,
        depth: usize,
    ) -> LocalEnd {
        let steps = self
            .understood(text)
            .filter(|steps| !steps.contains(&Local::Repeat));
        let words = text.to_owned().into();
        match Box::pin(self.command(&words, steps, cancel, depth + 1)).await {
            End::Done(answer) => {
                if !answer.is_empty() {
                    self.say(&answer, false);
                }
                LocalEnd::Done
            }
            End::Stopped => LocalEnd::Stopped,
            End::Failed(reason) => LocalEnd::Failed(reason),
            End::Ignored => LocalEnd::Done,
        }
    }

    async fn local_act(&self, step: Value, cancel: &AtomicBool) -> LocalEnd {
        let kind = step["do"].as_str().unwrap_or_default();
        if kind == "wait" {
            self.wait(&step, cancel).await;
            return if Self::cancelled(cancel) {
                LocalEnd::Stopped
            } else {
                LocalEnd::Done
            };
        }
        let places = kind.ends_with("click");
        let enters = kind == "keys" && step["keys"].as_str().is_some_and(|k| k.contains("enter"));
        let mut look = self.state().look.clone();
        let mut pointed = None;
        if places && step["element"].is_null() {
            pointed = self
                .hands
                .call("pointed", json!({}))
                .await
                .ok()
                .map(|seen| seen.data["element"].clone())
                .filter(|e| e.is_object());
        } else if enters {
            look = match self.look(false).await {
                Ok(seen) => seen.data,
                Err(reason) => return LocalEnd::Failed(reason),
            };
        }
        let mut told = describe(&step, &look);
        if let (Some(pointed), true) = (&pointed, told["target"].is_null()) {
            told["target"] = pointed["name"].clone();
        }
        match self.store.config().mode.as_str() {
            "dry" => {
                self.record(told);
                return LocalEnd::Done;
            }
            "show" if !step["element"].is_null() => {
                self.point_out(&step, None).await;
                self.record(told);
                return LocalEnd::Done;
            }
            _ => {}
        }
        if !self
            .allowed(&step, &look, pointed.as_ref(), true, cancel)
            .await
        {
            self.note("not_done");
            return LocalEnd::Denied;
        }
        if Self::cancelled(cancel) {
            return LocalEnd::Stopped;
        }
        match self.hands.call("act", step).await {
            Ok(_) => {
                self.record(told);
                LocalEnd::Done
            }
            Err(_) if Self::cancelled(cancel) => LocalEnd::Stopped,
            Err(reason) => LocalEnd::Failed(reason),
        }
    }

    /// Puts numbers on `elements` and keeps them for the number the user says next.
    async fn number(&self, elements: Vec<Value>, code: &str) -> LocalEnd {
        let marks: Vec<Value> = elements
            .iter()
            .enumerate()
            .map(|(at, e)| json!({ "shape": "number", "element": e["id"], "number": at + 1, "seconds": 0 }))
            .collect();
        if let Err(reason) = self
            .hands
            .call("show", json!({ "marks": marks, "clear": true }))
            .await
        {
            return LocalEnd::Failed(reason);
        }
        self.state().numbers = elements;
        self.note(code);
        LocalEnd::Done
    }

    /// Records the screen and says where the file is.
    async fn film(&self, seconds: f64, window: bool) -> Result<String, String> {
        let file = self
            .outside
            .recording_file()?
            .to_string_lossy()
            .into_owned();
        self.set_phase("recording");
        self.hands
            .call(
                "record",
                json!({ "seconds": seconds, "file": file, "window": window }),
            )
            .await?;
        self.log(json!({ "kind": "note", "code": "recorded", "text": file }));
        Ok(file)
    }

    /// Runs a routine: words again, or the steps the user showed. Where a shown step no longer fits
    /// the screen, the model goes on from there.
    async fn routine(
        self: &Arc<Self>,
        name: &str,
        words: &str,
        cancel: &Arc<AtomicBool>,
        depth: usize,
    ) -> LocalEnd {
        let found = self
            .store
            .config()
            .routines
            .into_iter()
            .find(|r| fold(&r.name) == fold(name));
        let Some(routine) = found else {
            return LocalEnd::Model(format!("there is no routine {name:?}."));
        };
        if depth > 2 {
            return LocalEnd::Failed("A routine cannot run itself.".into());
        }
        if words.is_empty() && routine.takes_words() {
            self.log(json!({ "kind": "note", "code": "words_missing", "text": routine.name }));
            return LocalEnd::Done;
        }
        for command in &routine.filled(words) {
            match self.again(command, cancel, depth).await {
                LocalEnd::Done => {}
                end => return end,
            }
        }
        for (at, step) in routine.steps.iter().enumerate() {
            match self.clear_to_go(cancel).await {
                Ok(()) | Err(Halt::User) => {}
                Err(_) => return LocalEnd::Stopped,
            }
            let mut step = step.clone();
            let failed = if step["target"].is_string() {
                let names = [fold(step["target"].as_str().unwrap_or_default())];
                let look = match self.look(false).await {
                    Ok(seen) => seen.data,
                    Err(reason) => return LocalEnd::Failed(reason),
                };
                let found = named(&look, &names);
                match found.as_slice() {
                    [one] => {
                        step["element"] = one["id"].clone();
                        None
                    }
                    _ => Some("the control is not on the screen".to_owned()),
                }
            } else {
                None
            };
            let failed = match failed {
                Some(failed) => Some(failed),
                None => match self.local_act(step, cancel).await {
                    LocalEnd::Done => {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        None
                    }
                    LocalEnd::Failed(reason) => Some(reason),
                    end => return end,
                },
            };
            if let Some(reason) = failed {
                return LocalEnd::Model(format!(
                    "this is the user's routine {name:?}, whose steps they once showed: {}. Steps before {} are done; step {} failed ({reason}). Do the rest.",
                    Value::from(routine.steps.clone()),
                    at + 1,
                    at + 1,
                ));
            }
        }
        LocalEnd::Done
    }

    /// A ring where a step would go.
    async fn point_out(&self, step: &Value, text: Option<&str>) {
        let mut mark = json!({ "shape": "circle", "seconds": 12 });
        if step["element"].is_null() {
            mark["shape"] = json!("point");
            mark["x"] = step["x"].clone();
            mark["y"] = step["y"].clone();
        } else {
            mark["element"] = step["element"].clone();
        }
        if let Some(text) = text {
            mark["text"] = json!(text);
        }
        let _ = self
            .hands
            .call("show", json!({ "marks": [mark], "clear": true }))
            .await;
    }

    // --- with the model ------------------------------------------------------------------------------

    fn instructions(&self, config: &Config) -> String {
        let routines: Vec<String> = config.routines.iter().map(|r| r.name.clone()).collect();
        let now = jiff::Zoned::now().strftime("%A %Y-%m-%d %H:%M").to_string();
        // The ones the user gave a name are among what it remembers.
        let named = config.named_sites();
        let mut servers = self.outside.sites();
        servers.retain(|(name, _)| sites::own(&[fold(name)], &named).is_none());
        mind::prompt(config, &routines, &servers, &now)
    }

    /// The model for these words: the one that heard them, or could hear them, else the one asked in
    /// writing, which needs to know the words.
    fn mind_for(&self, words: &Words) -> Result<Arc<dyn Mind>, String> {
        let Some(voice) = &words.voice else {
            return self.mind();
        };
        let opened = match &voice.mind {
            Some(mind) => Ok(mind.clone()),
            None => self.open_line(),
        };
        match opened {
            Err(reason) if self.words_of(words).is_empty() => Err(reason),
            Err(_) => self.mind(),
            mind => mind,
        }
    }

    async fn think(self: &Arc<Self>, words: &Words, told: &str, cancel: &Arc<AtomicBool>) -> End {
        self.set_phase("thinking");
        let mut mind = match self.mind_for(words) {
            Ok(mind) => mind,
            Err(reason) => return End::Failed(reason),
        };
        let mut counted = Used::default();
        let config = self.store.config();
        let mut messages = vec![json!({
            "role": "system", "content": self.instructions(&config),
        })];
        for (said, answered) in self.state().past.clone() {
            messages.push(json!({ "role": "user", "content": said }));
            let answered = if answered.is_empty() {
                "(Done.)".to_owned()
            } else {
                answered
            };
            messages.push(json!({ "role": "assistant", "content": answered }));
        }
        let seen = match self.look(mind.sees()).await {
            Ok(seen) => seen,
            Err(reason) => return End::Failed(reason),
        };
        let mut look = seen.data.clone();
        let card = self.card_note();
        let ask = |text: &str| {
            mind::user_message(
                format!("{text}\n{told}{card}\n{}", mind::show(&seen.data, &config)),
                seen.picture.as_deref(),
            )
        };
        messages.push(match words.voice.as_ref().filter(|_| mind.hears()) {
            Some(voice) => {
                let mut message = ask(&mind::in_sound(&self.words_of(words)));
                message[VOICE] = json!(voice.sound);
                message
            }
            None => ask(&self.words_of(words)),
        });
        let first = messages.len();
        let started = Instant::now();
        let (mut cuts, mut same, mut last) = (0, 0, String::new());
        for _ in 0..MAX_ROUNDS {
            if started.elapsed() > MAX_TIME {
                return End::Failed("This took too long, so it was stopped.".into());
            }
            if let Err(reason) = self.within_limit() {
                return End::Failed(reason);
            }
            let request = {
                let mut state = self.state();
                let said = std::mem::take(&mut state.said);
                let mut written = Vec::new();
                for words in said {
                    match words.voice.filter(|_| mind.hears()) {
                        Some(voice) => messages.push(json!({ "role": "user", "content": mind::in_sound(&words.text), VOICE: voice.sound })),
                        None => written.push(words.text),
                    }
                }
                if !written.is_empty() {
                    messages.push(json!({ "role": "user", "content": format!("The user says now: {}", written.join(". ")) }));
                }
                let request: Arc<AtomicBool> = Arc::default();
                match &mut state.running {
                    Some(running) => {
                        running.request = request.clone();
                        running.hears = mind.hears();
                    }
                    None => return End::Stopped,
                }
                request
            };
            if Self::cancelled(cancel) {
                return End::Stopped;
            }
            self.set_phase("thinking");
            let (steps, coming) = mpsc::unbounded_channel();
            let (reply, ran) = tokio::join!(
                mind.reply(&self.id, messages.clone(), steps, request),
                self.execute(coming, &look, &config, cancel),
            );
            self.settle_card();
            self.count(mind.as_ref(), &mut counted);
            if let (Some(heard), Some(voice)) = (mind.heard(), &words.voice) {
                self.write_down(voice.entry, &heard);
            }
            if Self::cancelled(cancel) || ran.halt == Some(Halt::Stopped) {
                return End::Stopped;
            }
            let reply = match reply {
                Ok(reply) => reply,
                Err(error) => {
                    let steered = !self.state().said.is_empty();
                    let known = self.words_of(words);
                    let nothing_yet = messages.len() == first && ran.lines.is_empty();
                    if !steered && mind.hears() && nothing_yet && !known.is_empty() {
                        // The other model can read what this one did not hear.
                        mind = match self.mind() {
                            Ok(mind) => mind,
                            Err(_) => return End::Failed(error),
                        };
                        self.log(json!({ "kind": "note", "code": "live_failed", "text": error }));
                        counted = Used::default();
                        messages.truncate(first - 1);
                        messages.push(ask(&known));
                        continue;
                    }
                    if !steered {
                        cuts += 1;
                        if cuts > 2 || ran.lines.is_empty() {
                            return End::Failed(error);
                        }
                    }
                    messages.push(json!({ "role": "assistant", "content": format!("(My reply was cut off. Steps that ran before that: {})", ran.told(None)) }));
                    match self.next_look(&mut messages, mind.sees(), "").await {
                        Ok(seen) => look = seen,
                        Err(reason) => return End::Failed(reason),
                    }
                    continue;
                }
            };
            let ended = match self.settle_calls(&mut messages, &reply, &ran).await {
                Some(End::Done(answer)) if !reply.spoken => {
                    Some(End::Done(self.shortened(&answer, &self.words_of(words))))
                }
                ended => ended,
            };
            match ended {
                Some(End::Done(answer)) if !self.state().said.is_empty() => {
                    // Words arrived as it ended: they go on in the same task.
                    let spoke = std::mem::take(&mut self.state().spoke);
                    if !answer.is_empty() {
                        self.say(&answer, spoke);
                    }
                }
                Some(end) => return end,
                None => {}
            }
            let steps: String = reply
                .calls
                .iter()
                .map(|(_, _, arguments)| arguments["steps"].to_string())
                .collect();
            let note = match (steps == last, same) {
                (true, 3..) => {
                    return End::Failed(
                        "The same steps kept having no effect, so it was stopped.".into(),
                    )
                }
                (true, _) => {
                    same += 1;
                    "\nThese are the steps you gave before. If the screen has not changed, try another way or tell the user what stops you."
                }
                _ => {
                    same = 0;
                    ""
                }
            };
            last = steps;
            match self.next_look(&mut messages, mind.sees(), note).await {
                Ok(seen) => look = seen,
                Err(reason) => return End::Failed(reason),
            }
        }
        End::Failed("This took too many steps, so it was stopped.".into())
    }

    async fn next_look(
        &self,
        messages: &mut Vec<Value>,
        picture: bool,
        note: &str,
    ) -> Result<Value, String> {
        let seen = self.look(picture).await?;
        mind::drop_old_looks(messages);
        let same = if seen.data["unchanged"] == true {
            " It looks the same as before."
        } else {
            ""
        };
        messages.push(mind::user_message(
            format!(
                "The screen now.{same}{note}\n{}",
                mind::show(&seen.data, &self.store.config())
            ),
            seen.picture.as_deref(),
        ));
        Ok(seen.data)
    }

    /// Answers the calls of a reply, and says how the task ended when it did.
    async fn settle_calls(
        self: &Arc<Self>,
        messages: &mut Vec<Value>,
        reply: &Reply,
        ran: &Ran,
    ) -> Option<End> {
        if reply.calls.is_empty() {
            messages.push(reply.message.clone());
            self.state().spoke = reply.spoken;
            return Some(End::Done(reply.text.clone()));
        }
        if reply.calls.iter().all(|(_, name, _)| name == mind::IGNORE) {
            return Some(End::Ignored);
        }
        // Steps before it have run by now; when one of them did not, there is something left to say.
        let closes = reply.calls.iter().any(|(_, name, _)| name == mind::CLOSE);
        if closes && !ran.failed && ran.halt.is_none() {
            self.outside.close();
            return Some(End::Done(String::new()));
        }
        messages.push(reply.message.clone());
        let (mut acts, mut finish) = (0, None);
        for (id, name, arguments) in &reply.calls {
            let result = match name.as_str() {
                mind::ACT => {
                    acts += 1;
                    finish = arguments["finish"].as_str().map(str::to_owned);
                    ran.told(Some(acts - 1))
                }
                mind::REMEMBER => {
                    let text = arguments["text"].as_str().unwrap_or_default();
                    let kept = if arguments["this_app"] == true {
                        self.remember_here(text)
                    } else if let Some((name, url)) = sites::kept(text.trim()) {
                        self.name_new_site(name, url)
                    } else {
                        self.store
                            .remember(text, None)
                            .inspect(|()| self.note("remembered"))
                    };
                    kept.map_or_else(|error| error, |()| "Remembered.".into())
                }
                mind::HAND_OFF => {
                    match self
                        .outside
                        .hand_off(arguments["task"].as_str().unwrap_or_default())
                        .await
                    {
                        Ok(()) => {
                            self.note("handed_off");
                            "The chat works on it now, in AI Bridge. Tell the user in one sentence and end.".into()
                        }
                        Err(error) => error,
                    }
                }
                mind::WATCH => {
                    let what = arguments["what"].as_str().unwrap_or_default().trim();
                    if what.is_empty() {
                        "`what` must say what to look out for.".into()
                    } else {
                        self.look_out_for(what);
                        "The app looks out for it from now on and tells the user. End with one sentence that says so.".into()
                    }
                }
                mind::CLOSE => "Not closed: a step before it did not run.".into(),
                other => format!("There is no tool {other}."),
            };
            messages.push(json!({ "role": "tool", "tool_call_id": id, "content": result }));
        }
        // Only a voice may leave it empty: what the user heard is the answer then. From any other an
        // empty one is a field that was filled in for nothing, and the task goes on.
        let spoken = reply.spoken && !reply.text.is_empty();
        let finish = finish
            .filter(|text| spoken || !text.trim().is_empty())
            .filter(|_| ran.halt.is_none() && !ran.failed && acts > 0);
        let Some(finish) = finish else {
            // What it said aloud on the way is written down too.
            if spoken {
                self.say(&reply.text, true);
            }
            return None;
        };
        // What the user heard is the answer; saying the same again in other words is not.
        self.state().spoke = spoken;
        Some(End::Done(match spoken {
            true => reply.text.clone(),
            false => finish.trim().to_owned(),
        }))
    }

    /// Runs steps as they arrive. After one that failed or was refused the rest are left out.
    async fn execute(
        &self,
        mut coming: mpsc::UnboundedReceiver<(usize, Value)>,
        look: &Value,
        config: &Config,
        cancel: &AtomicBool,
    ) -> Ran {
        let mut ran = Ran::default();
        // The window the elements were read in may not be the one in front any more.
        let mut stale = false;
        while let Some((act, step)) = coming.recv().await {
            let kind = step["do"].as_str().unwrap_or_default().to_owned();
            if step["writing"] == true {
                if !ran.failed && ran.halt.is_none() && !Self::cancelled(cancel) {
                    let _ = self.write_card(&step, true);
                }
                continue;
            }
            if ran.failed || ran.halt.is_some() {
                ran.lines.push((act, format!("{}: not run.", step["do"])));
                continue;
            }
            // A card touches nothing the user works in, and neither does reading.
            let apart = matches!(kind.as_str(), "card" | "read_window");
            let clear = match apart && !Self::cancelled(cancel) {
                true => Ok(()),
                false => self.clear_to_go(cancel).await,
            };
            if let Err(halt) = clear {
                ran.halt = Some(halt);
                ran.lines.push((
                    act,
                    match halt {
                        Halt::User => format!("{}: not run, the user used the mouse or keyboard. Look at the screen again.", step["do"]),
                        Halt::Spoken => format!("{}: not run, the user said something new.", step["do"]),
                        Halt::Stopped => "stopped".into(),
                    },
                ));
                continue;
            }
            let placed = !step["element"].is_null() || !step["x"].is_null();
            if stale && placed && step["do"] != "show" {
                ran.failed = true;
                ran.lines.push((
                    act,
                    format!(
                        "{}: not run, because the window changed after your look. Look first.",
                        step["do"]
                    ),
                ));
                continue;
            }
            stale |= matches!(
                kind.as_str(),
                "open_app"
                    | "open_url"
                    | "open_own_browser"
                    | "switch_window"
                    | "window"
                    | "wait_for"
            );
            // Something is done for the latest words, so they were a command.
            self.state().loose = None;
            match self.one(&step, look, config, cancel).await {
                Ok(said) => ran.lines.push((act, format!("{kind}: {said}"))),
                Err(reason) => {
                    ran.failed = true;
                    ran.lines.push((act, format!("{kind} failed: {reason}")));
                }
            }
            let between = match (config.pace.as_str(), kind.as_str()) {
                (_, "wait" | "wait_for" | "show" | "clear_marks" | "card" | "read_window") => {
                    Duration::ZERO
                }
                ("calm", _) => Duration::from_millis(700),
                (_, "click" | "keys" | "double_click" | "right_click") => {
                    Duration::from_millis(120)
                }
                _ => Duration::from_millis(30),
            };
            tokio::time::sleep(between).await;
        }
        ran
    }

    /// One step of the model.
    async fn one(
        &self,
        step: &Value,
        look: &Value,
        config: &Config,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let kind = step["do"].as_str().unwrap_or_default();
        let told = describe(step, look);
        self.set_phase("acting");
        match kind {
            "show" => {
                let marks = json!({ "marks": step["marks"], "clear": step["clear"] });
                self.hands.call("show", marks).await?;
                self.record(told);
                return Ok("drawn".into());
            }
            "clear_marks" => {
                self.hands.call("clear", json!({})).await?;
                return Ok("cleared".into());
            }
            "card" => {
                let said = self.write_card(step, false)?;
                self.record(json!({ "do": "card", "target": step["title"] }));
                return Ok(said);
            }
            "read_window" => {
                let target = &look["window"]["title"];
                self.record(json!({ "do": "read_window", "target": target }));
                let seen = self.hands.call("read", json!({})).await?;
                let text = seen.data["text"].as_str().unwrap_or_default();
                return Ok(mind::read_note(text, seen.data["more"] == true));
            }
            "wait" => {
                let seconds = self.wait(step, cancel).await;
                return Ok(format!("waited {seconds} s"));
            }
            "wait_for" => return self.wait_for(step, cancel).await,
            _ => {}
        }
        match config.mode.as_str() {
            "dry" => {
                self.record(told);
                return Ok("dry run, not done; go on as if it were".into());
            }
            "show" if !matches!(kind, "scroll" | "switch_window" | "move") => {
                if !step["element"].is_null() || !step["x"].is_null() {
                    self.point_out(step, step["text"].as_str()).await;
                }
                self.record(told);
                return Ok(
                    "not done: you only show. It is marked on the screen for the user to do."
                        .into(),
                );
            }
            _ => {}
        }
        match kind {
            "copy_screen" => {
                self.hands
                    .call("copy", json!({ "window": step["window"].is_string() }))
                    .await?;
                self.note("copied");
                return Ok("the picture is on the clipboard".into());
            }
            "record_screen" => {
                let seconds = step["seconds"].as_f64().unwrap_or(15.0).clamp(1.0, 60.0);
                return self
                    .film(seconds, false)
                    .await
                    .map(|file| format!("recorded to {file}"));
            }
            _ => {}
        }
        if !self.allowed(step, look, None, false, cancel).await {
            self.note("not_done");
            return Err("the user said no. Do not try it another way.".into());
        }
        if Self::cancelled(cancel) {
            return Err("stopped".into());
        }
        let mut sent = step.clone();
        if let Some(sent) = sent.as_object_mut() {
            sent.remove("effect");
        }
        let seen = self.hands.call("act", sent).await?;
        self.record(told);
        Ok(seen.data["said"].as_str().unwrap_or("done").to_owned())
    }

    /// Sleeps, unless the user stops or says something.
    /// Lets time pass, as long as the step says; nothing is touched, so every mode does it.
    async fn wait(&self, step: &Value, cancel: &AtomicBool) -> f64 {
        let seconds = step["seconds"].as_f64().unwrap_or(1.0).clamp(0.1, 300.0);
        self.set_phase("waiting");
        self.nap(Duration::from_secs_f64(seconds), cancel).await;
        seconds
    }

    async fn nap(&self, time: Duration, cancel: &AtomicBool) {
        let until = Instant::now() + time;
        while Instant::now() < until && !Self::cancelled(cancel) && self.state().said.is_empty() {
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(Duration::from_millis(100).min(until - Instant::now())) => {}
            }
        }
    }

    /// Looks until the words are on the screen. The user may work meanwhile.
    async fn wait_for(&self, step: &Value, cancel: &AtomicBool) -> Result<String, String> {
        let wanted = fold(step["text"].as_str().unwrap_or_default().trim());
        if wanted.is_empty() {
            return Err("wait_for needs a text".into());
        }
        let seconds = step["seconds"].as_f64().unwrap_or(60.0).clamp(1.0, 900.0);
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        self.set_phase("waiting");
        self.record(json!({ "do": "wait_for", "text": step["text"] }));
        loop {
            let seen = self.hands.call("look", json!({ "picture": false })).await?;
            let there = fold(seen.data["window"]["title"].as_str().unwrap_or_default())
                .contains(&wanted)
                || seen.data["elements"].as_array().is_some_and(|all| {
                    all.iter().any(|e| {
                        ["name", "value"]
                            .iter()
                            .any(|key| fold(e[*key].as_str().unwrap_or_default()).contains(&wanted))
                    })
                });
            if there {
                return Ok("it is there now".into());
            }
            if Instant::now() >= until {
                return Err(format!("it did not appear within {seconds} s"));
            }
            self.nap(Duration::from_millis(1_200), cancel).await;
            if Self::cancelled(cancel) || !self.state().said.is_empty() {
                return Err("ended by the user".into());
            }
        }
    }
}

/// What the steps of one reply came to.
#[derive(Debug, Default)]
struct Ran {
    lines: Vec<(usize, String)>,
    failed: bool,
    halt: Option<Halt>,
}

impl Ran {
    /// The lines of one `act` call, or of all.
    fn told(&self, act: Option<usize>) -> String {
        let lines: Vec<String> = self
            .lines
            .iter()
            .filter(|(of, _)| act.is_none_or(|act| act == *of))
            .enumerate()
            .map(|(at, (_, line))| format!("{}. {line}", at + 1))
            .collect();
        if lines.is_empty() {
            "No step could be read.".into()
        } else {
            lines.join("\n")
        }
    }
}

/// A step as the window shows it: what it does, and to what by name.
fn describe(step: &Value, look: &Value) -> Value {
    let mut told = json!({ "do": step["do"] });
    for key in ["keys", "direction", "url", "command", "seconds"] {
        if !step[key].is_null() {
            told[key] = step[key].clone();
        }
    }
    for key in ["name", "window"] {
        if let Some(name) = step[key]
            .as_str()
            .or_else(|| step[key].as_array()?.first()?.as_str())
        {
            told["target"] = json!(name);
        }
    }
    // A spoken name keeps its ending ("hesap makinesini"); the guess without it reads better.
    if let Some([said, guess, ..]) = step["name"].as_array().map(Vec::as_slice) {
        if said.as_str().is_some_and(|name| name.ends_with(['i', 'u'])) {
            told["target"] = guess.clone();
        }
    }
    if let Some(text) = step["text"].as_str() {
        told["text"] = json!(text.chars().take(200).collect::<String>());
    }
    if step["do"] == "show" {
        told["text"] = step["marks"]
            .as_array()
            .and_then(|marks| marks.iter().find_map(|m| m["text"].as_str()))
            .map_or(Value::Null, |text| json!(text));
    }
    if let Some(element) = policy::element_of(step, look) {
        let name = element["name"].as_str().unwrap_or_default().trim();
        if !name.is_empty() {
            told["target"] = json!(name.chars().take(80).collect::<String>());
        }
    }
    told
}

/// The controls with one of these names: the first name that fits any wins, whole names before
/// beginnings before parts.
fn named<'a>(look: &'a Value, names: &[String]) -> Vec<&'a Value> {
    let controls: Vec<(&Value, String)> = look["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "control" && e["disabled"] != true)
        .map(|e| (e, fold(e["name"].as_str().unwrap_or_default().trim())))
        .filter(|(_, name)| !name.is_empty())
        .collect();
    let tests: [fn(&str, &str) -> bool; 3] = [
        |name, wanted| name == wanted,
        |name, wanted| {
            name.strip_prefix(wanted)
                .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric()))
        },
        |name, wanted| wanted.len() >= 4 && name.contains(wanted),
    ];
    for test in tests {
        for wanted in names.iter().filter(|wanted| !wanted.is_empty()) {
            let found: Vec<&Value> = controls
                .iter()
                .filter(|(_, name)| test(name, wanted))
                .map(|(e, _)| *e)
                .collect();
            if !found.is_empty() {
                return found;
            }
        }
    }
    Vec::new()
}

/// Adds what the user did to a routine being shown: letters become one text, other keys a press.
fn learn(steps: &mut Vec<Value>, event: &Value) {
    let element = &event["element"];
    match event["kind"].as_str().unwrap_or_default() {
        "click" => {
            let name = element["name"].as_str().unwrap_or_default().trim();
            let step = match event["button"].as_str() {
                Some("right") => "right_click",
                Some("middle") => "middle_click",
                _ => "click",
            };
            // A click on nothing with a name (an empty canvas) cannot be found again.
            if !name.is_empty() {
                steps.push(json!({ "do": step, "target": name, "in": element["window"] }));
            }
        }
        // What is typed into a password field is never kept, not even as keys.
        "key"
            if element["password"] == true
                && !matches!(event["vk"].as_u64(), Some(0x09 | 0x0D)) => {}
        "key" => {
            let modifiers: Vec<&str> = event["modifiers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            // Ctrl and Alt together are AltGr, which writes: @ on a Turkish keyboard.
            let alt_gr = modifiers.contains(&"ctrl") && modifiers.contains(&"alt");
            let plain = alt_gr || modifiers.iter().all(|m| *m == "shift");
            if let Some(text) = event["text"]
                .as_str()
                .filter(|t| plain && !t.is_empty() && !t.chars().any(char::is_control))
            {
                if let Some(last) = steps.last_mut().filter(|s| s["do"] == "type") {
                    let typed = format!("{}{text}", last["text"].as_str().unwrap_or_default());
                    last["text"] = json!(typed);
                } else {
                    steps.push(json!({ "do": "type", "text": text }));
                }
                return;
            }
            let Some(key) = event["vk"].as_u64().and_then(key_name) else {
                return;
            };
            if key == "backspace" && modifiers.is_empty() {
                if let Some(last) = steps.last_mut().filter(|s| s["do"] == "type") {
                    let mut typed = last["text"].as_str().unwrap_or_default().to_owned();
                    typed.pop();
                    last["text"] = json!(typed);
                    return;
                }
            }
            let keys = modifiers
                .iter()
                .copied()
                .chain([key.as_str()])
                .collect::<Vec<_>>()
                .join("+");
            steps.push(json!({ "do": "keys", "keys": keys }));
        }
        _ => {}
    }
}

/// The name of a key the helper presses, for one that writes nothing.
fn key_name(vk: u64) -> Option<String> {
    Some(match vk {
        0x08 => "backspace".into(),
        0x09 => "tab".into(),
        0x0D => "enter".into(),
        0x1B => "escape".into(),
        0x20 => "space".into(),
        0x21 => "pageup".into(),
        0x22 => "pagedown".into(),
        0x23 => "end".into(),
        0x24 => "home".into(),
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0x2E => "delete".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_ascii_lowercase().to_string(),
        0x70..=0x87 => format!("f{}", vk - 0x6F),
        _ => return None,
    })
}
