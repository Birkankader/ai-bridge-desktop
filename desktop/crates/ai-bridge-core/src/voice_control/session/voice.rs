//! Speech that goes to a model that hears it ([`crate::voice_control::live`]). The bar says where it
//! begins and ends. Its line opens as the user begins to speak and the sound goes there as they do;
//! while they speak the model also sees what they point at.

use super::*;
use base64::Engine;

/// The longest speech that is kept: two minutes.
const MAX_SOUND: usize = 16_000 * 2 * 120;
/// How often the screen is looked at while the user speaks, and how many times at most.
const GLIMPSE_EVERY: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1_200 });
const MAX_GLIMPSES: usize = 25;
/// A pointer that moved less, in the picture's pixels, points at the same thing.
const POINTS_ELSEWHERE: i64 = 40;

/// What the user wants: words, or the sound of them for a model that hears.
#[derive(Clone, Default)]
pub(super) struct Words {
    pub text: String,
    pub voice: Option<Voice>,
}

#[derive(Clone)]
pub(super) struct Voice {
    /// 16-bit samples, 16,000 a second, base64.
    pub sound: String,
    /// The line it was spoken on.
    pub mind: Option<Arc<dyn Mind>>,
    /// Its line in the log, where the words are written once they are known.
    pub entry: u64,
}

impl From<String> for Words {
    fn from(text: String) -> Self {
        Self { text, voice: None }
    }
}

/// Speech that has not ended yet.
pub(super) struct Utterance {
    id: u64,
    mind: Option<Arc<dyn Mind>>,
    sound: Vec<u8>,
}

/// What was said while a command ran, as the next one. Speech stays apart; the rest waits.
pub(super) fn next_of(said: Vec<Words>, queue: &mut VecDeque<Words>) -> Option<Words> {
    if said.iter().all(|words| words.voice.is_none()) {
        let texts: Vec<String> = said.into_iter().map(|words| words.text).collect();
        return match texts.is_empty() {
            true => queue.pop_front(),
            false => Some(texts.join(". ").into()),
        };
    }
    let mut said = said.into_iter();
    let next = said.next();
    for words in said.rev() {
        queue.push_front(words);
    }
    next
}

impl Session {
    /// The user began to speak, and the bar would send the sound.
    pub fn voice_begins(self: &Arc<Self>) {
        self.listening();
        let busy = {
            let mut state = self.state();
            state.utterance = None;
            if state.question.is_some() || state.dictating || state.learning.is_some() {
                return;
            }
            state.running.is_some()
        };
        if !self.outside.live() {
            return;
        }
        // Why it could not be opened is told when there is something to answer.
        let mind = match busy {
            true => None,
            false => self.open_line().ok(),
        };
        let looks = mind.as_ref().is_some_and(|mind| mind.sees());
        let id = {
            let mut state = self.state();
            state.log_id += 1;
            let id = state.log_id;
            state.utterance = Some(Utterance {
                id,
                mind,
                sound: Vec::new(),
            });
            id
        };
        if looks {
            let session = Arc::clone(self);
            tokio::spawn(async move { session.glimpses(id).await });
        }
    }

    /// More of what they say.
    pub fn voice_goes_on(&self, pcm: &[u8]) {
        let mut state = self.state();
        if let Some(utterance) = &mut state.utterance {
            if utterance.sound.len() + pcm.len() <= MAX_SOUND {
                utterance.sound.extend_from_slice(pcm);
                if let Some(mind) = &utterance.mind {
                    mind.hear(pcm);
                }
            }
        }
    }

    /// It was no speech, or its words were a command the app knows by itself.
    pub fn voice_drops(&self) {
        self.state().utterance = None;
    }

    /// The user is done. `words` when speech-to-text was as fast. `false` when it was not for us.
    pub fn voice_ends(self: &Arc<Self>, words: Option<&str>, began: Instant) -> bool {
        let words = words.map(str::trim).filter(|words| !words.is_empty());
        let utterance = self.state().utterance.take();
        let asking = self.state().question.is_some();
        let Some(utterance) = utterance.filter(|u| !u.sound.is_empty() && !asking) else {
            return match words {
                Some(words) => self.hear(words, true, began, Instant::now()),
                None => {
                    if asking {
                        self.note("needs_click");
                    }
                    asking
                }
            };
        };
        let mut text = String::new();
        if let Some(words) = words {
            let config = self.store.config();
            let Some(said) = self.addressed(words, true, &config) else {
                return false;
            };
            if said.is_empty() || grammar::read(&said, &self.moment(&config)).is_some() {
                return self.hear(words, true, began, Instant::now());
            }
            text = said;
        }
        self.state().heard_at = Some(Instant::now());
        let entry = self.log(json!({ "kind": "you", "text": text }));
        let words = Words {
            text,
            voice: Some(Voice {
                sound: base64::engine::general_purpose::STANDARD.encode(&utterance.sound),
                mind: utterance.mind,
                entry,
            }),
        };
        let hears = {
            let mut state = self.state();
            state.voice_entry = entry;
            state.running.as_ref().map(|running| running.hears)
        };
        match hears {
            None => self.begin(words, None),
            Some(true) => self.steer(words),
            Some(false) if !words.text.is_empty() => self.steer(words.text.into()),
            // What runs cannot be told in sound: it comes next.
            Some(false) => {
                self.state().queue.push_back(words);
                self.push();
            }
        }
        true
    }

    /// The words of the latest speech, when they were known only after it had ended.
    pub fn voice_words(&self, text: &str) {
        let entry = self.state().voice_entry;
        self.write_down(entry, text);
    }

    /// Puts the words of some speech where it says that there was some.
    pub(super) fn write_down(&self, entry: u64, text: &str) {
        {
            let mut state = self.state();
            let line = state.log.iter_mut().find(|line| line["id"] == entry);
            match line {
                Some(line) if line["text"] == "" => line["text"] = json!(text.trim()),
                _ => return,
            }
        }
        self.push();
    }

    /// The words of a command, once they are known.
    pub(super) fn words_of(&self, words: &Words) -> String {
        let Some(voice) = words.voice.as_ref().filter(|_| words.text.is_empty()) else {
            return words.text.clone();
        };
        let state = self.state();
        let line = state.log.iter().find(|line| line["id"] == voice.entry);
        line.and_then(|line| line["text"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    /// Opens a line, told all it must know before the user's first word.
    pub(super) fn open_line(&self) -> Result<Arc<dyn Mind>, String> {
        self.within_limit()?;
        let config = self.store.config();
        let mut instructions = self.instructions(&config);
        instructions.push_str(&mind::live_note(&config));
        let past = self.state().past.clone();
        if !past.is_empty() {
            instructions.push_str("\n\nEarlier in this conversation");
        }
        for (said, answered) in past {
            let said = match said.is_empty() {
                true => "(something you were not told)",
                false => &said,
            };
            instructions.push_str(&format!("\nUser: {said}\nYou: {answered}"));
        }
        instructions.push_str(&self.card_note());
        self.outside.open_line(&instructions)
    }

    /// Shows the model what the user points at, or what changes, while they speak.
    async fn glimpses(&self, id: u64) {
        let mut pointer: Option<(i64, i64)> = None;
        let mut shown = false;
        for round in 0..MAX_GLIMPSES {
            if round > 0 {
                tokio::time::sleep(GLIMPSE_EVERY).await;
            }
            // The lookout compares with its own last glance.
            if !self.speaks(id) || self.state().lookout.is_some() {
                return;
            }
            let look =
                json!({ "picture": round > 0, "pointer": true, "fresh": round > 0 && !shown });
            let Ok(seen) = self.hands.call("glance", look).await else {
                return;
            };
            let at = |axis: &str| seen.data["cursor"][axis].as_i64();
            let now = at("x").zip(at("y"));
            let moved = match (now, pointer) {
                (Some(now), Some(then)) => {
                    (now.0 - then.0).abs().max((now.1 - then.1).abs()) >= POINTS_ELSEWHERE
                }
                (now, then) => now != then,
            };
            pointer = if moved { now } else { pointer };
            if round == 0 || seen.data["locked"] == true {
                continue;
            }
            if !moved && seen.data["unchanged"] == true {
                continue;
            }
            let state = self.state();
            let speaking = state.utterance.as_ref().filter(|u| u.id == id);
            let Some(mind) = speaking.and_then(|u| u.mind.clone()) else {
                return;
            };
            drop(state);
            mind.watch(&mind::glimpse(&seen.data), seen.picture.as_deref());
            shown |= seen.picture.is_some();
        }
    }

    fn speaks(&self, id: u64) -> bool {
        self.state().utterance.as_ref().is_some_and(|u| u.id == id)
    }
}
