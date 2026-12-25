//! `~/.ai-bridge/voice-control.json` (the user's choices, what they asked it to remember and their
//! routines) and `voice-control-history.json` (the latest commands). Global only, never read from a
//! project.

use super::grammar::fold;
use super::grammar::sites::{self, kept};
use super::speech;
use crate::settings::atomic_json::atomic_write_bytes;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const FILE_NAME: &str = "voice-control.json";
pub const HISTORY_FILE_NAME: &str = "voice-control-history.json";
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+J";
/// The choice that leaves it to the app.
pub const AUTO: &str = "auto";
/// Since 2 every install has Turkish, read on this computer ([`Config::brought_up`]).
const SCHEMA: u32 = 2;
const MAX_MEMORIES: usize = 200;
const MAX_MEMORY: usize = 500;
const MAX_ROUTINES: usize = 100;
const MAX_ROUTINE_COMMANDS: usize = 40;
const MAX_ROUTINE_COMMAND: usize = 1_000;
const MAX_HISTORY: usize = 200;
const MAX_TEXT: usize = 4_000;
const MAX_MONEY: f64 = 1_000_000.0;
const NOTICE: &str = "voice-control.json could not be read, so voice control uses its defaults. The file is left as it is until you change something here, which first keeps it as voice-control.json.bad.";

/// One thing the user asked to be remembered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub id: String,
    pub text: String,
    /// The program it is about, by its process name: told to the model only while that is in front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    pub created_at: String,
}

/// Something the user does often, under a name: words said again, or steps the user showed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default)]
    pub steps: Vec<Value>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub schema_version: u32,
    /// `act`, `confirm` (ask before every step), `show` (point, never touch) or `dry` (say what it
    /// would do).
    pub mode: String,
    /// The provider profile and model that work out what the app does not understand by itself;
    /// `None` is the active profile and its own model.
    pub profile_id: Option<String>,
    pub model: Option<String>,
    /// The model that hears the user and sees the screen itself, over one live line; empty is none.
    /// `None` is the profile above.
    pub live_profile_id: Option<String>,
    pub live_model: String,
    /// `app` (the computer's region's language or that of the app's pages), `auto` (worked out from the speech, which takes
    /// longer), or an ISO 639-1 code.
    pub language: String,
    /// `auto` (the profile's speech-to-text model when it has one, else this computer), `provider`
    /// or `local`.
    pub speech: String,
    /// The local speech model: `auto` (the one that suits the language the user speaks), or one of
    /// [`speech::NAMES`].
    pub local_model: String,
    /// The keys that open and close it anywhere; empty is none.
    pub shortcut: String,
    /// Say the answers aloud.
    pub speak: bool,
    /// Speech counts only after this word; empty is none.
    pub wake_word: String,
    pub instructions: String,
    /// Go on by itself after the user took the mouse or keyboard.
    pub resume_after_user: bool,
    /// `fast`, or `calm`: a short stop between the steps, to follow along.
    pub pace: String,
    /// Take a spoken yes for a question; off means only a click.
    pub confirm_by_voice: bool,
    /// Three claps end what runs.
    pub clap_stop: bool,
    /// The bar's look: `app` (the theme's), `dark`, `light` or `colour`.
    pub skin: String,
    /// Where the bar opens ([`Place`]).
    pub place: String,
    /// The size (`small`, `normal`, `large`) and the colour (`orange`, `blue`, `green`, `pink`) of
    /// what is drawn over the screen.
    pub mark_size: String,
    pub mark_colour: String,
    /// The microphone's name; empty is the system's own choice.
    pub microphone: String,
    /// How little of the user's own mouse movement takes the computer back: `low`, `normal` or
    /// `high`.
    pub mouse_sensitivity: String,
    /// The screen to look at, counted from 1; 0 is the one the window in front is on.
    pub display: u32,
    /// How many tokens the model may use while the bar is open; 0 is no limit.
    pub token_limit: u64,
    /// What a million tokens cost, read and written, as the user typed it in the currency of their
    /// provider; 0 is not known.
    pub price_read: f64,
    pub price_written: f64,
    /// How much the model may cost while the bar is open, in the same currency; 0 is no limit.
    pub cost_limit: f64,
    pub memories: Vec<Memory>,
    pub routines: Vec<Routine>,
    /// Fields a newer version wrote.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA,
            mode: "act".into(),
            profile_id: None,
            model: None,
            live_profile_id: None,
            live_model: String::new(),
            language: "tr".into(),
            speech: if speech::HERE { "local" } else { "auto" }.into(),
            local_model: AUTO.into(),
            shortcut: DEFAULT_SHORTCUT.into(),
            speak: false,
            wake_word: String::new(),
            instructions: String::new(),
            resume_after_user: true,
            pace: "fast".into(),
            confirm_by_voice: true,
            clap_stop: true,
            skin: "app".into(),
            place: "top".into(),
            mark_size: "normal".into(),
            mark_colour: "orange".into(),
            microphone: String::new(),
            mouse_sensitivity: "normal".into(),
            display: 0,
            token_limit: 0,
            price_read: 0.0,
            price_written: 0.0,
            cost_limit: 0.0,
            memories: Vec::new(),
            routines: Vec::new(),
            rest: Map::new(),
        }
    }
}

impl Config {
    /// The sites the user gave a name, each with its address.
    pub fn named_sites(&self) -> Vec<(String, String)> {
        let kept = self.memories.iter().filter_map(|m| kept(&m.text));
        kept.map(|(name, url)| (name.to_owned(), url.to_owned()))
            .collect()
    }

    /// A file of an older release gets the language and the speech model every install has since,
    /// whatever was chosen in it. What the user chooses after that stays.
    fn brought_up(mut self) -> Self {
        if self.schema_version < SCHEMA {
            let now = Self::default();
            self.schema_version = SCHEMA;
            self.language = now.language;
            self.speech = now.speech;
            self.local_model = now.local_model;
        }
        self
    }

    fn check(&self) -> Result<(), String> {
        let one_of = |value: &str, known: &[&str], what: &str| {
            known
                .contains(&value)
                .then_some(())
                .ok_or(format!("{what} must be one of {}.", known.join(", ")))
        };
        one_of(&self.mode, &["act", "confirm", "show", "dry"], "mode")?;
        one_of(&self.speech, &["auto", "provider", "local"], "speech")?;
        if self.local_model != AUTO {
            one_of(&self.local_model, &speech::NAMES, "localModel")?;
        }
        one_of(&self.pace, &["fast", "calm"], "pace")?;
        one_of(&self.skin, &["app", "dark", "light", "colour"], "skin")?;
        one_of(&self.place, &PLACES.map(|(name, _)| name), "place")?;
        one_of(&self.mark_size, &["small", "normal", "large"], "markSize")?;
        let colours = ["orange", "blue", "green", "pink"];
        one_of(&self.mark_colour, &colours, "markColour")?;
        let levels = ["low", "normal", "high"];
        one_of(&self.mouse_sensitivity, &levels, "mouseSensitivity")?;
        let code = &self.language;
        if code != "app"
            && code != "auto"
            && !((2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase()))
        {
            return Err("language must be app, auto or a language code such as tr.".into());
        }
        for (what, text) in [
            ("instructions", &self.instructions),
            ("wakeWord", &self.wake_word),
            ("microphone", &self.microphone),
            ("liveModel", &self.live_model),
        ] {
            if text.chars().count() > MAX_TEXT {
                return Err(format!("{what} is too long."));
            }
        }
        if self.display > 9 {
            return Err("display must be 0 to 9.".into());
        }
        for (amount, what) in [
            (self.price_read, "priceRead"),
            (self.price_written, "priceWritten"),
            (self.cost_limit, "costLimit"),
        ] {
            if !(0.0..=MAX_MONEY).contains(&amount) {
                return Err(format!("{what} must be 0 to {MAX_MONEY}."));
            }
        }
        if self.cost_limit > 0.0 && !self.priced() {
            return Err("A limit in money needs the price of the tokens.".into());
        }
        if !self.shortcut.is_empty() {
            parse_shortcut(&self.shortcut)?;
        }
        if self.memories.len() > MAX_MEMORIES || self.routines.len() > MAX_ROUTINES {
            return Err("There are too many saved things. Delete some first.".into());
        }
        for routine in &self.routines {
            routine.check()?;
        }
        Ok(())
    }

    /// Whether the user said what the tokens cost.
    pub fn priced(&self) -> bool {
        self.price_read > 0.0 || self.price_written > 0.0
    }

    /// What the helper needs to know of the choices.
    pub fn for_helper(&self) -> Value {
        json!({
            "markSize": self.mark_size,
            "markColour": self.mark_colour,
            "mouseSensitivity": self.mouse_sensitivity,
            "display": self.display,
        })
    }
}

/// A place of the bar on its screen: at the left (-1), in the middle (0) or at the right (1), and
/// whether at the foot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub across: i8,
    pub bottom: bool,
}

const PLACES: [(&str, (i8, bool)); 6] = [
    ("top-left", (-1, false)),
    ("top", (0, false)),
    ("top-right", (1, false)),
    ("bottom-left", (-1, true)),
    ("bottom", (0, true)),
    ("bottom-right", (1, true)),
];

impl Place {
    /// The place of that name; the top middle when there is none.
    pub fn named(name: &str) -> Self {
        PLACES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|&(_, (across, bottom))| Self { across, bottom })
            .unwrap_or_default()
    }
}

/// Where the first `{…}` of a routine's command begins and ends.
fn blank(command: &str) -> Option<(usize, usize)> {
    let from = command.find('{')?;
    let to = from + command[from..].find('}')?;
    Some((from, to + 1))
}

impl Routine {
    fn check(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 60 {
            return Err("A routine's name has 1 to 60 characters.".into());
        }
        let fits = |command: &String| {
            !command.trim().is_empty() && command.chars().count() <= MAX_ROUTINE_COMMAND
        };
        if self.commands.len() > MAX_ROUTINE_COMMANDS || !self.commands.iter().all(fits) {
            return Err(format!("A routine has at most {MAX_ROUTINE_COMMANDS} commands of at most {MAX_ROUTINE_COMMAND} characters."));
        }
        Ok(())
    }

    /// Whether a command has a `{…}` for the words said after the routine's name.
    pub fn takes_words(&self) -> bool {
        self.commands.iter().any(|c| blank(c).is_some())
    }

    /// The commands with `words` in their blanks.
    pub fn filled(&self, words: &str) -> Vec<String> {
        let fill = |command: &String| {
            let (mut done, mut rest) = (String::new(), command.as_str());
            while let Some((from, to)) = blank(rest) {
                done.push_str(&rest[..from]);
                done.push_str(words);
                rest = &rest[to..];
            }
            done + rest
        };
        self.commands.iter().map(fill).collect()
    }
}

/// A global shortcut: modifiers and one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// The Windows virtual key.
    pub key: u16,
}

/// `Ctrl+Alt+J`: at least one of Ctrl, Alt and Win, and a letter, digit, F key or Space.
pub fn parse_shortcut(text: &str) -> Result<Shortcut, String> {
    let mut found = Shortcut {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        key: 0,
    };
    for part in text.split('+').map(|part| part.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => found.ctrl = true,
            "alt" => found.alt = true,
            "shift" => found.shift = true,
            "win" | "meta" | "super" => found.win = true,
            "space" if found.key == 0 => found.key = 0x20,
            key if found.key == 0 => {
                let bytes = key.as_bytes();
                found.key = match bytes {
                    [c @ (b'a'..=b'z' | b'0'..=b'9')] => c.to_ascii_uppercase() as u16,
                    [b'f', ..] => key[1..]
                        .parse::<u16>()
                        .ok()
                        .filter(|n| (1..=24).contains(n))
                        .map(|n| 0x6F + n)
                        .ok_or("The shortcut's key is not known.")?,
                    _ => return Err("The shortcut's key is not known.".into()),
                };
            }
            _ => return Err("A shortcut has one key besides Ctrl, Alt, Shift and Win.".into()),
        }
    }
    if found.key == 0 || !(found.ctrl || found.alt || found.win) {
        return Err("A shortcut needs Ctrl, Alt or Win and one more key.".into());
    }
    Ok(found)
}

struct State {
    config: Config,
    notice: Option<&'static str>,
}

pub struct Store {
    file: PathBuf,
    history_file: PathBuf,
    state: Mutex<State>,
    history: Mutex<Vec<Value>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn read(file: &Path) -> State {
    let unreadable = || State {
        config: Config::default(),
        notice: Some(NOTICE),
    };
    match std::fs::read(file) {
        Ok(bytes) => match serde_json::from_slice(&bytes).map(Config::brought_up) {
            Ok(config) if config.check().is_ok() => State {
                config,
                notice: None,
            },
            _ => unreadable(),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => State {
            config: Config::default(),
            notice: None,
        },
        Err(_) => unreadable(),
    }
}

impl Store {
    pub fn new(data_dir: &Path) -> Self {
        let file = data_dir.join(FILE_NAME);
        let history_file = data_dir.join(HISTORY_FILE_NAME);
        let history = std::fs::read(&history_file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|value| value["commands"].as_array().cloned())
            .unwrap_or_default();
        Self {
            state: Mutex::new(read(&file)),
            file,
            history: Mutex::new(history),
            history_file,
        }
    }

    pub fn config(&self) -> Config {
        lock(&self.state).config.clone()
    }

    pub fn view(&self) -> Value {
        let state = lock(&self.state);
        json!({ "config": state.config, "notice": state.notice })
    }

    /// Changes the choices with `change` and writes them. Bytes that could not be read are kept
    /// beside the file first.
    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut Config) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = lock(&self.state);
        let mut config = state.config.clone();
        let done = change(&mut config)?;
        config.check()?;
        if state.notice.is_some() {
            let bad = self.file.with_file_name(format!("{FILE_NAME}.bad"));
            std::fs::copy(&self.file, bad)
                .map_err(|e| format!("The old file could not be kept: {e}"))?;
        }
        let bytes = serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?;
        atomic_write_bytes(&self.file, &bytes, true)
            .map_err(|e| format!("{FILE_NAME} could not be saved: {e}"))?;
        *state = State {
            config,
            notice: None,
        };
        Ok(done)
    }

    /// Takes a patch from Settings: the fields it names, each checked.
    pub fn patch(&self, patch: &Map<String, Value>) -> Result<(), String> {
        self.update(|config| {
            let mut value = serde_json::to_value(&*config).map_err(|e| e.to_string())?;
            let map = value.as_object_mut().ok_or("not an object")?;
            for (key, new) in patch {
                if key == "schemaVersion" || !map.contains_key(key) {
                    return Err(format!("{key} is not a choice of voice control."));
                }
                map.insert(key.clone(), new.clone());
            }
            *config = serde_json::from_value(value).map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    /// Keeps something, for the program `app` alone when there is one.
    pub fn remember(&self, text: &str, app: Option<&str>) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_MEMORY {
            return Err("A thing to remember has 1 to 500 characters.".into());
        }
        // A name leads to one site: the newest address takes the place of the one before.
        let site = kept(text).filter(|_| app.is_none());
        let site = site.map(|(name, _)| fold(name));
        self.update(|config| {
            if let Some(site) = site {
                config.memories.retain(|m| {
                    m.text == text || kept(&m.text).is_none_or(|(name, _)| fold(name) != site)
                });
            }
            if !config
                .memories
                .iter()
                .any(|m| m.text == text && m.app.as_deref() == app)
            {
                config.memories.push(Memory {
                    id: uuid::Uuid::new_v4().to_string(),
                    text: text.to_owned(),
                    app: app.map(str::to_owned),
                    created_at: crate::time::iso_now(),
                });
            }
            Ok(())
        })
    }

    /// Keeps the address of a site under a name. One with a password in it is not kept.
    pub fn name_site(&self, name: &str, url: &str) -> Result<(), String> {
        let text = format!("{}: {url}", name.trim());
        let signs_in = sites::host(url).contains('@');
        if signs_in || kept(&text).is_none() || text.chars().count() > MAX_MEMORY {
            return Err("This address is too long to be kept, or it is not a web address.".into());
        }
        self.remember(&text, None)
    }

    /// Forgets the memories that hold `text`; says how many.
    pub fn forget(&self, text: &str) -> Result<usize, String> {
        let wanted = words_in(text);
        if wanted.is_empty() {
            return Ok(0);
        }
        self.update(|config| {
            let before = config.memories.len();
            config.memories.retain(|memory| {
                let kept = words_in(&memory.text);
                !wanted
                    .iter()
                    .all(|word| kept.iter().any(|other| one_stem(word, other)))
            });
            Ok(before - config.memories.len())
        })
    }

    /// Saves a routine, over one of the same name.
    pub fn save_routine(
        &self,
        name: &str,
        commands: Vec<String>,
        steps: Vec<Value>,
    ) -> Result<(), String> {
        let name = name.trim();
        self.update(|config| {
            let folded = super::grammar::fold(name);
            config
                .routines
                .retain(|r| super::grammar::fold(&r.name) != folded);
            config.routines.push(Routine {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.to_owned(),
                commands,
                steps,
                created_at: crate::time::iso_now(),
            });
            Ok(())
        })
    }

    pub fn history(&self) -> Vec<Value> {
        lock(&self.history).clone()
    }

    pub fn note_command(&self, text: &str, outcome: &str, answer: &str) {
        let mut history = lock(&self.history);
        history.push(json!({
            "at": crate::time::iso_now(),
            "text": text.chars().take(1_000).collect::<String>(),
            "outcome": outcome,
            "answer": answer.chars().take(1_000).collect::<String>(),
        }));
        let extra = history.len().saturating_sub(MAX_HISTORY);
        history.drain(..extra);
        self.write_history(&history);
    }

    pub fn clear_history(&self) {
        let mut history = lock(&self.history);
        history.clear();
        self.write_history(&history);
    }

    fn write_history(&self, history: &[Value]) {
        let bytes = json!({ "schemaVersion": 1, "commands": history }).to_string();
        if let Err(error) = atomic_write_bytes(&self.history_file, bytes.as_bytes(), true) {
            tracing::warn!(%error, "the voice control history could not be saved");
        }
    }
}

/// The words of a text, folded, without the ones too short to say anything.
fn words_in(text: &str) -> Vec<String> {
    super::grammar::fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() > 1)
        .map(str::to_owned)
        .collect()
}

/// `raporlarım` and `raporlarımı`, `browser` and `browsers`: one word with another ending.
fn one_stem(a: &str, b: &str) -> bool {
    let shared = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let (a, b) = (a.chars().count(), b.chars().count());
    let (short, long) = (a.min(b), a.max(b));
    (short == long && shared == long) || (shared >= 4 && shared + 1 >= short && shared + 4 >= long)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_checked_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert_eq!(store.config(), Config::default());
        assert!(!dir.path().join(FILE_NAME).exists());
        let patch = |value: Value| store.patch(value.as_object().unwrap());
        patch(json!({"mode":"confirm","wakeWord":"bilgisayar"})).unwrap();
        for bad in [
            json!({"mode":"wild"}),
            json!({"shortcut":"J"}),
            json!({"unknown":1}),
            json!({"language":"turkish"}),
            json!({"priceRead":-1}),
            // A limit nothing could be measured against.
            json!({"costLimit":2}),
        ] {
            assert!(patch(bad).is_err());
        }
        patch(json!({"priceRead":0.5,"priceWritten":2,"costLimit":1.5})).unwrap();
        store.remember("tarayıcım Edge", None).unwrap();
        store.remember("tarayıcım Edge", None).unwrap();
        store
            .save_routine("Sabah", vec!["takvimi aç".into()], vec![])
            .unwrap();
        store
            .save_routine("SABAH", vec!["postayı aç".into()], vec![])
            .unwrap();
        let again = Store::new(dir.path()).config();
        assert_eq!(again.mode, "confirm");
        assert_eq!((again.price_written, again.cost_limit), (2.0, 1.5));
        assert_eq!(again.memories.len(), 1);
        assert_eq!(again.routines.len(), 1);
        assert_eq!(store.forget("EDGE").unwrap(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_and_a_newer_field_stays() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        std::fs::write(&file, "{oops").unwrap();
        let store = Store::new(dir.path());
        assert!(store.view()["notice"].is_string());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{oops");
        store.remember("x", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("voice-control.json.bad")).unwrap(),
            "{oops"
        );
        std::fs::write(&file, r#"{"schemaVersion":1,"newer":{"a":1}}"#).unwrap();
        let store = Store::new(dir.path());
        store.remember("y", None).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains("newer"));
    }

    #[test]
    fn an_older_file_gets_turkish_on_this_computer_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        let older = r#"{"schemaVersion":1,"language":"en","speech":"provider","localModel":"turbo","speak":true}"#;
        std::fs::write(&file, older).unwrap();
        let store = Store::new(dir.path());
        let config = store.config();
        assert_eq!(config.language, "tr");
        assert_eq!(config.speech, Config::default().speech);
        assert_eq!(config.local_model, AUTO);
        assert!(config.speak);
        // What is chosen from then on stays.
        let chosen = json!({ "language": "en", "speech": "provider" });
        store.patch(chosen.as_object().unwrap()).unwrap();
        let config = Store::new(dir.path()).config();
        assert_eq!((&*config.language, &*config.speech), ("en", "provider"));
    }

    #[test]
    fn shortcuts() {
        let keys = parse_shortcut("Ctrl+Alt+J").unwrap();
        assert!(keys.ctrl && keys.alt && !keys.win && keys.key == 0x4A);
        assert_eq!(parse_shortcut("win+f9").unwrap().key, 0x78);
        for bad in ["", "J", "Shift+J", "Ctrl+J+K", "Ctrl+é"] {
            assert!(parse_shortcut(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_look_a_place_and_a_written_routine_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let patch = |value: Value| store.patch(value.as_object().unwrap());
        patch(json!({ "skin": "dark", "place": "bottom-right", "markSize": "large", "clapStop": false })).unwrap();
        assert_eq!(store.config().for_helper()["markSize"], "large");
        assert!(patch(json!({ "place": "middle" })).is_err());
        assert!(patch(json!({ "markColour": "black" })).is_err());
        let routine = |name: &str, commands: Value| json!({ "routines": [{ "id": "1", "name": name, "commands": commands, "createdAt": "" }] });
        assert!(patch(routine(" ", json!(["aç"]))).is_err());
        assert!(patch(routine("a", json!(["  "]))).is_err());
        patch(routine("a", json!(["{x} yaz", "bitti"]))).unwrap();
        let saved = &store.config().routines[0];
        assert!(saved.takes_words());
        assert_eq!(saved.filled("süt"), ["süt yaz", "bitti"]);
        // The page reads both lists, the empty one too.
        let told = serde_json::to_value(saved).unwrap();
        assert_eq!(told["steps"], json!([]));
    }

    #[test]
    fn what_was_remembered_is_forgotten_by_any_ending_of_its_words() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        store.remember("Raporlarım D sürücüsünde", None).unwrap();
        store.remember("Tarayıcım Edge", None).unwrap();
        assert_eq!(store.forget("takvimi"), Ok(0));
        assert_eq!(store.forget("raporlarımı"), Ok(1));
        assert_eq!(store.forget("Edge'i"), Ok(1));
        assert!(store.config().memories.is_empty());
    }
}
