//! Opening and closing voice control, and what the windows see of it.

use super::hands::{Hands, HelperHands};
use super::live::{self, LiveMind, Sound, Speaker};
use super::mind::{Mind, ProfileMind};
use super::session::{Outside, Session};
use super::speech::{Dictation, Reader, Speech, TURKISH};
use super::store::{Store, AUTO};
use crate::atlassian::{Atlassian, Product};
use crate::cli::console_encoding::system_locale;
use crate::cli::Env;
use crate::harness::launch::{agent_tools_program, missing_helper, AgentMcpChoice};
use crate::host::Host;
use crate::native::config::Profile;
use crate::native::NativeRuntime;
use crate::paths::Paths;
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use crate::scheduled::{ScheduledMessage, Scheduler};
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A helper that ends by itself is started again, but not one that ends as soon as it starts.
const RESTART_AFTER: Duration = Duration::from_secs(15);
/// The speech models are downloaded this long after the start, out of the way of what a start needs,
/// and again after a while when that failed.
const SPEECH_AFTER: Duration = Duration::from_secs(20);
const SPEECH_AGAIN: Duration = Duration::from_secs(30 * 60);

struct Open {
    session: Arc<Session>,
    hands: Arc<HelperHands>,
    since: Instant,
}

pub struct VoiceControl {
    pub store: Arc<Store>,
    pub speech: Arc<Speech>,
    paths: Paths,
    host: Arc<dyn Host>,
    sink: Arc<dyn Sink>,
    native: Arc<NativeRuntime>,
    scheduled: Arc<Scheduler>,
    sees: AtomicBool,
    open: Mutex<Option<Open>>,
    /// The bar's window, which plays what a live model says.
    bar: Mutex<String>,
}

/// The languages the user may speak when they chose none, their own first: the one of the computer's
/// region, the one the app's pages are in and the ones of the keyboard. Many use a computer in English
/// and speak their own language, so English is their own only when nothing names another.
fn spoken_languages(locale: &str, page: Option<&str>, keyboard: &[String]) -> Vec<String> {
    let named = [locale].into_iter().chain(page);
    let mut all: Vec<String> = Vec::new();
    for name in named.chain(keyboard.iter().map(String::as_str)) {
        let code = name.split(['-', '_']).next().unwrap_or_default();
        let code = code.to_lowercase();
        if (2..=3).contains(&code.len()) && !all.contains(&code) {
            all.push(code);
        }
    }
    all.sort_by_key(|language| language == "en");
    all
}

/// The locale names of the user's keyboard: of the language they type in, and of the layout of its
/// keys, which stays Turkish on a computer that was set up in English.
fn keyboard_locales() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::LCIDToLocaleName;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
        // SAFETY: 0 is the calling thread, which has the user's own layout.
        let layout = unsafe { GetKeyboardLayout(0) } as usize as u32;
        [layout & 0xffff, layout >> 16]
            .into_iter()
            // From 0xe000 it is the number of a layout and names no language.
            .filter(|language| (1..0xe000).contains(language))
            .filter_map(|language| {
                let mut name = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
                                           // SAFETY: the buffer is writable for the stated length.
                let written =
                    unsafe { LCIDToLocaleName(language, name.as_mut_ptr(), name.len() as i32, 0) };
                (written > 1).then(|| String::from_utf16_lossy(&name[..written as usize - 1]))
            })
            .collect()
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// The language a provider's model is told, which takes one and says nothing of how sure it is. One
/// that is told none takes a few words for English, so they are in the user's own; longer speech it
/// can tell apart, and a profile that names a language has decided.
fn told<'a>(spoken: &'a [String], profile: Option<&str>, audio: &[u8]) -> Option<&'a str> {
    let own = spoken.first()?;
    let named = spoken.len() == 1 || (profile.is_none() && super::speech::brief(audio));
    named.then_some(own.as_str())
}

impl VoiceControl {
    pub fn new(
        paths: &Paths,
        host: Arc<dyn Host>,
        sink: Arc<dyn Sink>,
        native: Arc<NativeRuntime>,
        scheduled: Arc<Scheduler>,
    ) -> Arc<Self> {
        Arc::new(Self {
            store: Arc::new(Store::new(&paths.data_dir())),
            speech: Speech::new(&paths.data_dir(), Arc::clone(&sink)),
            paths: paths.clone(),
            host,
            sink,
            native,
            scheduled,
            sees: AtomicBool::new(true),
            open: Mutex::new(None),
            bar: Mutex::default(),
        })
    }

    fn slot(&self) -> MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn session(&self) -> Option<Arc<Session>> {
        self.slot()
            .as_ref()
            .filter(|open| open.hands.alive())
            .map(|open| Arc::clone(&open.session))
    }

    /// Whether speech is turned into words here rather than by a provider, by the user's choice.
    pub fn speech_is_local(&self) -> bool {
        let config = self.store.config();
        match config.speech.as_str() {
            "local" => true,
            "provider" => false,
            _ => !self.provider_hears(),
        }
    }

    /// The languages the user may speak, their own first; none when any. `page` is the language of the
    /// app's pages.
    fn spoken(&self, page: Option<&str>) -> Vec<String> {
        match self.store.config().language.as_str() {
            "app" => spoken_languages(&system_locale(), page, &keyboard_locales()),
            "auto" => Vec::new(),
            code => vec![code.to_owned()],
        }
    }

    /// The model that reads speech on this computer: the user's choice, else the one that suits them.
    pub fn local_model(&self) -> String {
        let chosen = self.store.config().local_model;
        if chosen != AUTO {
            return chosen;
        }
        let turkish = self.spoken(None).first().is_some_and(|own| own == "tr");
        self.speech.suited(turkish).to_owned()
    }

    /// The words of a recording, read on this computer.
    pub async fn read_here(
        &self,
        audio: &[u8],
        page: Option<&str>,
        reader: &dyn Reader,
    ) -> Result<String, String> {
        let (model, spoken) = (self.local_model(), self.spoken(page));
        self.speech.transcribe(&model, audio, &spoken, reader).await
    }

    fn profile(&self) -> Result<Profile, String> {
        let id = self.store.config().profile_id;
        self.native.config.load_profile(id.as_deref())
    }

    /// The model that hears the user itself and its profile, when the user chose one.
    fn live(&self) -> Option<(Profile, String)> {
        let config = self.store.config();
        let model = config.live_model.trim().to_owned();
        if model.is_empty() {
            return None;
        }
        let id = config.live_profile_id.or(config.profile_id);
        let profile = self.native.config.load_profile(id.as_deref()).ok()?;
        live::possible(&profile, &model).ok()?;
        Some((profile, model))
    }

    /// The bar is this window.
    pub fn attend(&self, connection: &str) {
        *self.bar.lock().unwrap_or_else(|e| e.into_inner()) = connection.to_owned();
    }

    fn play(&self, sound: Sound) {
        let payload = match sound {
            Sound::Play(audio) => json!({ "audio": audio }),
            Sound::Hush => json!({ "stop": true }),
        };
        let bar = self.bar.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let payload = payload.as_object().cloned().unwrap_or_default();
        let sound = Envelope::to_connection(MessageType::PLAY_VOICE_AUDIO, payload, None);
        let _ = self.sink.send_to(&bar, sound);
    }

    fn provider_hears(&self) -> bool {
        self.profile().is_ok_and(|profile| {
            crate::native::transcription::Transcriber::for_profile(&profile).is_ok()
        })
    }

    /// The words of a recording, by whichever engine the user's choice comes to.
    pub async fn transcribe(
        &self,
        audio: &[u8],
        mime: &str,
        language: Option<&str>,
    ) -> Result<String, String> {
        if self.speech_is_local() {
            let session = self.session();
            let reader = session.as_deref().map(|session| session as &dyn Reader);
            return self
                .read_here(audio, language, reader.unwrap_or(&Dictation))
                .await;
        }
        let profile = self.profile()?;
        let transcriber = crate::native::transcription::Transcriber::for_profile(&profile)?;
        let spoken = self.spoken(language);
        let language = told(&spoken, transcriber.language(), audio);
        let text = transcriber.transcribe(audio, mime, language).await?;
        let text = super::speech::clean(&text);
        let turkish = spoken.first().is_some_and(|own| own == "tr");
        Ok(match self.session().filter(|_| turkish) {
            Some(session) => session.spell(text),
            None => text,
        })
    }

    pub fn view(&self) -> Value {
        let session = self.session();
        let local = self.speech_is_local();
        let model = self.local_model();
        json!({
            "open": session.is_some(),
            "session": session.map(|session| session.view()),
            "speechReady": if local { self.speech.installed(&model) } else { self.provider_hears() },
            "speechLocal": local,
            "speechModel": model,
            "live": self.live().is_some(),
        })
    }

    fn push(&self) {
        let payload = self.view().as_object().cloned().unwrap_or_else(Map::new);
        let _ = self.sink.broadcast(Envelope::broadcast(
            MessageType::VOICE_CONTROL_EVENT,
            payload,
        ));
    }

    /// Downloads the speech models every computer has, a little after the start, and tries again
    /// until they are here.
    pub fn keep_speech(self: &Arc<Self>) {
        if !super::speech::HERE {
            return;
        }
        let control = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(SPEECH_AFTER).await;
            while let Some(control) = control.upgrade() {
                match control.speech.install_kept().await {
                    Ok(()) => return control.push(),
                    Err(error) => tracing::warn!(%error, "the speech models are not here yet"),
                }
                drop(control);
                tokio::time::sleep(SPEECH_AGAIN).await;
            }
        });
    }

    /// Starts the helper and a session, or gives the open one.
    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        if self.session().is_some() {
            return Ok(());
        }
        let program = agent_tools_program(&Env::from_process());
        let choice = AgentMcpChoice {
            computer_use: true,
            web_tools: false,
            text_only: false,
        };
        if let Some(reason) = missing_helper(&program, None, choice) {
            return Err(reason);
        }
        let (hands, mut inputs) = HelperHands::start(&program)?;
        let hands = Arc::new(hands);
        let outside = Arc::new(Around {
            control: Arc::downgrade(self),
        });
        let session = Session::new(hands.clone(), outside, Arc::clone(&self.store));
        if let Ok(profile) = self.profile() {
            self.sees
                .store(profile.public["imageInput"] == true, Ordering::Relaxed);
        }
        *self.slot() = Some(Open {
            session: Arc::clone(&session),
            hands: hands.clone(),
            since: Instant::now(),
        });
        let control = Arc::downgrade(self);
        let choices = self.store.config().for_helper();
        tokio::spawn(async move {
            let _ = hands.call("setup", choices).await;
            let _ = hands.call("watch", json!({})).await;
            drop(hands);
            // It takes a second, and the bar can be used meanwhile.
            let learning = Arc::clone(&session);
            tokio::spawn(async move { learning.learn_programs().await });
            while let Some(input) = inputs.recv().await {
                session.user_did(&input);
            }
            // The helper ended: by `close`, or by itself.
            session.end();
            if let Some(control) = control.upgrade() {
                control.ended(&session);
            }
        });
        if self.speech_is_local() {
            let (speech, model) = (Arc::clone(&self.speech), self.local_model());
            tokio::spawn(async move {
                let _ = speech.warm(&model).await;
            });
        }
        self.push();
        Ok(())
    }

    /// The helper of [session] is gone. Closed on purpose, that was that; otherwise it starts again.
    fn ended(self: &Arc<Self>, session: &Arc<Session>) {
        let ran = self
            .slot()
            .as_ref()
            .filter(|open| Arc::ptr_eq(&open.session, session))
            .map(|open| open.since.elapsed());
        if let Some(ran) = ran {
            tracing::warn!(
                ran = ran.as_secs(),
                "the voice control helper ended by itself"
            );
            if ran >= RESTART_AFTER && self.start().is_ok() {
                if let Some(session) = self.session() {
                    session.restarted();
                }
                return;
            }
        }
        self.push();
    }

    /// Gives the open helper the choices as they are now.
    pub fn set_up(&self) {
        let hands = self.slot().as_ref().map(|open| open.hands.clone());
        if let Some(hands) = hands {
            let choices = self.store.config().for_helper();
            tokio::spawn(async move {
                let _ = hands.call("setup", choices).await;
            });
        }
    }

    /// Ends the session and its helper.
    pub fn close(&self) {
        let open = self.slot().take();
        if let Some(open) = open {
            open.session.end();
            open.hands.close();
            self.push();
        }
    }

    pub fn hear(
        &self,
        text: &str,
        spoken: bool,
        began: Instant,
        ended: Instant,
    ) -> Result<bool, String> {
        let session = self
            .session()
            .ok_or("Voice control is not open any more. Open it again.")?;
        Ok(session.hear(text, spoken, began, ended))
    }
}

/// The app, as a session sees it.
struct Around {
    control: std::sync::Weak<VoiceControl>,
}

impl Around {
    fn control(&self) -> Result<Arc<VoiceControl>, String> {
        self.control
            .upgrade()
            .ok_or_else(|| "The app is closing.".into())
    }
}

#[async_trait]
impl Outside for Around {
    fn mind(&self) -> Result<Arc<dyn Mind>, String> {
        let control = self.control()?;
        let profile = control
            .profile()
            .map_err(|reason| format!("{} {reason}", super::session::NO_MODEL))?;
        let mind = ProfileMind::new(profile, control.store.config().model.as_deref());
        control.sees.store(mind.sees(), Ordering::Relaxed);
        Ok(Arc::new(mind))
    }

    fn sees(&self) -> bool {
        self.control()
            .is_ok_and(|control| control.sees.load(Ordering::Relaxed))
    }

    fn live(&self) -> bool {
        self.control().is_ok_and(|control| control.live().is_some())
    }

    fn open_line(&self, instructions: &str) -> Result<Arc<dyn Mind>, String> {
        let control = self.control()?;
        let (profile, model) = control
            .live()
            .ok_or_else(|| format!("{} There is no live model.", super::session::NO_MODEL))?;
        let speaker = control.store.config().speak.then(|| {
            let control = self.control.clone();
            Arc::new(move |sound| {
                if let Some(control) = control.upgrade() {
                    control.play(sound);
                }
            }) as Speaker
        });
        Ok(LiveMind::open(&profile, &model, instructions, speaker)?)
    }

    fn hush(&self) {
        if let Ok(control) = self.control() {
            control.play(Sound::Hush);
        }
    }

    /// Asks for what is wanted when it runs, so a card closed and opened at once ends up open.
    fn card_changed(&self) {
        let Ok(control) = self.control() else { return };
        tokio::spawn(async move {
            let result = match control.session().is_some_and(|session| session.has_card()) {
                true => control.host.open_voice_card().await,
                false => control.host.close_voice_card().await,
            };
            if let Err(error) = result {
                tracing::warn!(%error, "the voice control card could not be shown or closed");
            }
        });
    }

    fn sites(&self) -> Vec<(String, String)> {
        let Ok(control) = self.control() else {
            return Vec::new();
        };
        let connected = Atlassian::new(&control.paths);
        Product::ALL
            .into_iter()
            .filter_map(|product| Some((product.name().to_owned(), connected.address(product)?)))
            .collect()
    }

    fn changed(&self, _view: Value) {
        if let Ok(control) = self.control() {
            control.push();
        }
    }

    /// A chat of its own that starts now, as a task of the Scheduled tasks page does.
    async fn hand_off(&self, task: &str) -> Result<(), String> {
        let task = task.trim();
        if task.is_empty() {
            return Err("There is no task to hand over.".into());
        }
        let control = self.control()?;
        let folder = control.paths.chat_dir();
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let mut message = ScheduledMessage {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: uuid::Uuid::new_v4().to_string(),
            send_at: crate::time::iso_now(),
            message: task.to_owned(),
            kind: crate::scheduled::kind::USER_SCHEDULED.to_owned(),
            created_at: crate::time::iso_now(),
            working_dir: Some(folder.to_string_lossy().into_owned()),
            ..ScheduledMessage::default()
        };
        let title: String = task.chars().take(80).collect();
        message.extra.insert("title".into(), json!(title));
        control
            .scheduled
            .schedule_message(message)
            .await
            .map_err(|error| error.to_string())
    }

    fn recording_file(&self) -> Result<PathBuf, String> {
        super::recording_file()
    }

    fn hearing(&self) -> Result<String, String> {
        let control = self.control()?;
        if control.speech_is_local() {
            let model = control.local_model();
            return match control.speech.installed(&model) {
                true if model == TURKISH => Ok("ufakzeka-kulak".into()),
                true => Ok(format!("whisper {model}")),
                false => Err("The speech engine is not downloaded yet.".into()),
            };
        }
        let profile = control.profile()?;
        crate::native::transcription::Transcriber::for_profile(&profile)?;
        Ok(profile.public["transcriptionModel"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }

    fn notify(&self, text: &str) {
        if let Ok(control) = self.control() {
            let (host, text) = (Arc::clone(&control.host), text.to_owned());
            tokio::spawn(async move {
                let _ = host.show_notification("AI Bridge", &text, None).await;
            });
        }
    }

    fn close(&self) {
        if let Ok(control) = self.control() {
            let host = Arc::clone(&control.host);
            control.close();
            tokio::spawn(async move {
                let _ = host.close_voice_control().await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{spoken_languages, told};

    #[test]
    fn the_regions_language_and_the_pages_language_are_both_listened_for() {
        assert_eq!(spoken_languages("tr-TR", Some("en"), &[]), ["tr", "en"]);
        assert_eq!(spoken_languages("en-US", Some("en"), &[]), ["en"]);
        assert_eq!(spoken_languages("de_DE", None, &[]), ["de"]);
        assert_eq!(spoken_languages("", Some("tr"), &[]), ["tr"]);
    }

    #[test]
    fn a_turkish_keyboard_on_a_computer_in_english_is_a_user_who_speaks_turkish() {
        let keyboard = ["en-US".to_owned(), "tr-TR".to_owned()];
        assert_eq!(
            spoken_languages("en-US", Some("en"), &keyboard),
            ["tr", "en"]
        );
        assert_eq!(spoken_languages("tr-TR", None, &keyboard), ["tr", "en"]);
        assert_eq!(
            spoken_languages("en-US", Some("en"), &keyboard[..1]),
            ["en"]
        );
        #[cfg(windows)]
        assert!(super::keyboard_locales()
            .iter()
            .all(|name| name.len() >= 2 && !name.contains('\0')));
    }

    #[test]
    fn a_provider_is_told_the_users_own_language_for_a_few_words() {
        let both = ["tr".to_owned(), "en".to_owned()];
        let (few, many) = (vec![0; 2 * 32_000], vec![0; 6 * 32_000]);
        assert_eq!(told(&both, None, &few), Some("tr"));
        assert_eq!(told(&both, None, &many), None);
        // The profile's own language is used when none is given.
        assert_eq!(told(&both, Some("de"), &few), None);
        assert_eq!(told(&both[1..], Some("tr"), &many), Some("en"));
        assert_eq!(told(&[], None, &few), None);
    }
}
