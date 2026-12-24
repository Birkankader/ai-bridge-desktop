//! Speech to words on this computer: whisper.cpp's own server and one model, downloaded when the user
//! asks for them and kept in `~/.ai-bridge/speech/`.
//!
//! * Every file is pinned by address, size and SHA-256; one that differs is never kept. It is asked
//!   for at the app's own releases first, and where it was published only when that fails.
//! * The server listens on `127.0.0.1` only, on a free port, under a random path that every request
//!   must name. It ends after some minutes without speech, and with the app.
//! * The recording goes to that server in memory and is written nowhere.

use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

const FOLDER: &str = "speech";
const SERVER: &str = "whisper-server.exe";
const IDLE: Duration = Duration::from_secs(10 * 60);
const START_WITHIN: Duration = Duration::from_secs(40);
const ANSWER_WITHIN: Duration = Duration::from_secs(60);

/// The release that holds a copy of every pinned file under its own name, in the repository the app's
/// updates come from: a company's network that lets the app update lets these through too, while many
/// close Hugging Face. Installed apps point here, so what it holds never changes: another engine or
/// model goes into a new release (`speech-2`).
const OURS: &str = "https://github.com/Birkankader/ai-bridge-releases/releases/download/speech-1/";

/// One pinned download.
#[derive(Debug, Clone, Copy)]
struct Pinned {
    /// Where it was published.
    url: &'static str,
    file: &'static str,
    size: u64,
    sha256: &'static str,
}

impl Pinned {
    /// Where to ask for it, in this order. The size and the hash decide what is kept, not the place.
    fn sources(&self) -> [String; 2] {
        let name = self.url.rsplit('/').next().unwrap_or_default();
        [format!("{OURS}{name}"), self.url.to_owned()]
    }
}

/// The engine for this computer, when there is one.
const ENGINE: Option<Pinned> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some(Pinned {
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
        file: "engine-b5907",
        size: 9_168_428,
        sha256: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
    })
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some(Pinned {
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cpu-arm64.zip",
        file: "engine-b5907",
        size: 4_379_517,
        sha256: "4e522946827dcbc517d3cd7ee8d6cfe760e8143076924ac8513622694aa3ccfd",
    })
} else {
    None
};

const MODELS: [(&str, Pinned); 3] = [
    ("base", Pinned {
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin",
        file: "ggml-base-q5_1.bin",
        size: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
    }),
    ("small", Pinned {
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
        file: "ggml-small-q5_1.bin",
        size: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    }),
    ("turbo", Pinned {
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    }),
];

fn model(name: &str) -> Result<Pinned, String> {
    MODELS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, pinned)| *pinned)
        .ok_or_else(|| format!("There is no speech model {name:?}."))
}

struct Server {
    model: String,
    url: String,
    used: Instant,
    _child: tokio::process::Child,
    /// Ends the engine with the app, also when the app crashes or is ended.
    #[cfg(windows)]
    _job: Option<crate::cli::win_job::Job>,
}

/// A job that ends the engine when this app's last handle to it closes. The engine works without
/// one, so a failure is only logged.
#[cfg(windows)]
fn held_by_this_app(child: &tokio::process::Child) -> Option<crate::cli::win_job::Job> {
    use std::os::windows::io::BorrowedHandle;
    let handle = child.raw_handle()?;
    // SAFETY: the child is alive for the whole call, and so is its handle.
    let handle = unsafe { BorrowedHandle::borrow_raw(handle) };
    crate::cli::win_job::Job::create_kill_on_close()
        .and_then(|job| job.assign(handle).map(|()| job))
        .inspect_err(|error| tracing::warn!(%error, "the speech engine is not in a job"))
        .ok()
}

#[derive(Default)]
struct Progress {
    model: Option<String>,
    done: u64,
    total: u64,
    error: Option<String>,
}

pub struct Speech {
    dir: PathBuf,
    sink: Arc<dyn Sink>,
    client: reqwest::Client,
    server: Arc<tokio::sync::Mutex<Option<Server>>>,
    progress: Mutex<Progress>,
    /// The language of the last words, tried first when the user may speak two.
    spoken: Mutex<Option<String>>,
}

impl Speech {
    pub fn new(data_dir: &Path, sink: Arc<dyn Sink>) -> Arc<Self> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        Arc::new(Self {
            dir: data_dir.join(FOLDER),
            sink,
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(60))
                .https_only(true)
                .build()
                .unwrap_or_default(),
            server: Arc::default(),
            progress: Mutex::default(),
            spoken: Mutex::default(),
        })
    }

    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn engine(&self) -> Option<PathBuf> {
        let program = self.dir.join(ENGINE?.file).join(SERVER);
        program.is_file().then_some(program)
    }

    fn model_file(&self, name: &str) -> Option<PathBuf> {
        let pinned = model(name).ok()?;
        let file = self.dir.join(pinned.file);
        // Whole files only have this name; the size catches one the user cut short.
        (std::fs::metadata(&file).ok()?.len() == pinned.size).then_some(file)
    }

    pub fn installed(&self, name: &str) -> bool {
        self.engine().is_some() && self.model_file(name).is_some()
    }

    pub fn view(&self) -> Value {
        let progress = self.progress();
        json!({
            "available": ENGINE.is_some(),
            "engine": self.engine().is_some(),
            "models": MODELS.iter().map(|(name, pinned)| json!({
                "name": name,
                "size": pinned.size,
                "installed": self.model_file(name).is_some(),
            })).collect::<Vec<_>>(),
            "installing": progress.model.as_ref().map(|name| json!({
                "model": name, "done": progress.done, "total": progress.total,
            })),
            "error": progress.error,
        })
    }

    fn push(&self) {
        let payload = self.view().as_object().cloned().unwrap_or_else(Map::new);
        let _ = self.sink.broadcast(Envelope::broadcast(
            MessageType::SPEECH_ENGINE_STATUS,
            payload,
        ));
    }

    /// Downloads what is missing for `name`. One at a time.
    pub async fn install(&self, name: &str) -> Result<(), String> {
        let engine = ENGINE.ok_or("There is no local speech engine for this computer.")?;
        let wanted = model(name)?;
        {
            let mut progress = self.progress();
            if progress.model.is_some() {
                return Err("A speech model is being downloaded already.".into());
            }
            *progress = Progress {
                model: Some(name.to_owned()),
                total: wanted.size + engine.size,
                ..Progress::default()
            };
        }
        self.push();
        let result = async {
            if self.engine().is_none() {
                let archive = self
                    .download(engine, "engine.zip", &engine.sources())
                    .await?;
                let folder = self.dir.join(engine.file);
                let unpacked = tokio::task::spawn_blocking(move || unpack(&archive, &folder)).await;
                unpacked.map_err(|e| e.to_string())??;
            } else {
                self.progress().done += engine.size;
            }
            if self.model_file(name).is_none() {
                self.download(wanted, wanted.file, &wanted.sources())
                    .await?;
            }
            Ok(())
        }
        .await;
        {
            let mut progress = self.progress();
            *progress = Progress {
                error: result.as_ref().err().cloned(),
                ..Progress::default()
            };
        }
        self.push();
        result
    }

    /// Downloads one pinned file beside its final name from the first of the `sources` that has it,
    /// checks it, and moves it there. When none does, the first one's reason is told.
    async fn download(
        &self,
        pinned: Pinned,
        name: &str,
        sources: &[String],
    ) -> Result<PathBuf, String> {
        let failed =
            |e: &dyn std::fmt::Display| format!("The speech engine could not be saved: {e}");
        tokio::fs::create_dir_all(&self.dir)
            .await
            .map_err(|e| failed(&e))?;
        let part = self.dir.join(format!("{name}.part"));
        let before = self.progress().done;
        let mut reason = None;
        for source in sources {
            self.progress().done = before;
            match self.fetch(source, pinned, &part).await {
                Ok(()) => {
                    let file = self.dir.join(name);
                    tokio::fs::rename(&part, &file)
                        .await
                        .map_err(|e| failed(&e))?;
                    return Ok(file);
                }
                Err(error) => {
                    tracing::warn!(%source, %error, "a speech file did not come from here");
                    let _ = tokio::fs::remove_file(&part).await;
                    reason.get_or_insert(error);
                }
            }
        }
        Err(reason.unwrap_or_else(|| "The speech engine has no address.".into()))
    }

    /// Writes one pinned file from `source` to `part`; an error when it is not that file.
    async fn fetch(&self, source: &str, pinned: Pinned, part: &Path) -> Result<(), String> {
        let failed =
            |e: &dyn std::fmt::Display| format!("The speech engine could not be saved: {e}");
        let mut response = self
            .client
            .get(source)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| {
                format!(
                    "The speech engine could not be downloaded: {}",
                    e.without_url()
                )
            })?;
        let mut file = tokio::fs::File::create(part)
            .await
            .map_err(|e| failed(&e))?;
        let (mut hash, mut size, mut told) = (Sha256::new(), 0u64, Instant::now());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "The download was interrupted. Try again.".to_owned())?
        {
            size += chunk.len() as u64;
            if size > pinned.size {
                break;
            }
            hash.update(&chunk);
            file.write_all(&chunk).await.map_err(|e| failed(&e))?;
            self.progress().done += chunk.len() as u64;
            if told.elapsed() > Duration::from_millis(300) {
                told = Instant::now();
                self.push();
            }
        }
        file.flush().await.map_err(|e| failed(&e))?;
        file.sync_all().await.map_err(|e| failed(&e))?;
        let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if size != pinned.size || digest != pinned.sha256 {
            return Err("The download was not the expected file, so it was not kept.".to_owned());
        }
        Ok(())
    }

    /// Deletes one model, or everything.
    pub async fn remove(&self, name: Option<&str>) -> Result<(), String> {
        if self.progress().model.is_some() {
            return Err("A speech model is being downloaded. Wait for it to end.".into());
        }
        self.stop().await;
        let result = match name {
            Some(name) => tokio::fs::remove_file(self.dir.join(model(name)?.file)).await,
            None => tokio::fs::remove_dir_all(&self.dir).await,
        };
        self.push();
        match result {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("The files could not be deleted: {error}"))
            }
            _ => Ok(()),
        }
    }

    pub async fn stop(&self) {
        if let Some(mut server) = self.server.lock().await.take() {
            let _ = server._child.kill().await;
        }
    }

    /// Has the engine ready before the first words come.
    pub async fn warm(self: &Arc<Self>, name: &str) -> Result<(), String> {
        self.address(name).await.map(|_| ())
    }

    /// The address of the running server for `name`, started when it is not running.
    async fn address(self: &Arc<Self>, name: &str) -> Result<String, String> {
        let mut slot = self.server.lock().await;
        if let Some(server) = slot.as_mut() {
            if server.model == name && matches!(server._child.try_wait(), Ok(None)) {
                server.used = Instant::now();
                return Ok(server.url.clone());
            }
        }
        *slot = None;
        let (Some(program), Some(file)) = (self.engine(), self.model_file(name)) else {
            return Err(
                "The speech model is not on this computer. Download it in Settings › Voice control."
                    .into(),
            );
        };
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map_err(|e| format!("The speech engine has no port: {e}"))?
            .port();
        let path = format!("/{}", uuid::Uuid::new_v4().simple());
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8));
        let mut command = tokio::process::Command::new(&program);
        command
            .arg("-m")
            .arg(&file)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args([
                "--inference-path",
                &path,
                "-t",
                &threads.to_string(),
                "-sns",
            ])
            .current_dir(program.parent().unwrap_or(&self.dir))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command
            .spawn()
            .map_err(|e| format!("The speech engine could not be started: {e}"))?;
        #[cfg(windows)]
        let job = held_by_this_app(&child);
        let until = Instant::now() + START_WITHIN;
        while tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
        {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("The speech engine ended at its start ({status})."));
            }
            if Instant::now() > until {
                return Err("The speech engine did not start in time.".into());
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let url = format!("http://127.0.0.1:{port}{path}");
        *slot = Some(Server {
            model: name.to_owned(),
            url: url.clone(),
            used: Instant::now(),
            _child: child,
            #[cfg(windows)]
            _job: job,
        });
        let server = Arc::downgrade(&self.server);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let Some(server) = server.upgrade() else {
                    return;
                };
                let mut slot = server.lock().await;
                match slot.as_ref() {
                    Some(running) if running.used.elapsed() < IDLE => {}
                    Some(_) => {
                        *slot = None;
                        return;
                    }
                    None => return,
                }
            }
        });
        Ok(url)
    }

    /// The words of a 16 kHz mono WAV recording, in one of the `languages`, or in whichever it is
    /// when there are none. A model told the wrong language does not mishear, it translates; so with
    /// two or more the likeliest is tried and the words are read again when it was another. Telling
    /// the language takes as long as the reading, so words that `settle` it are taken as they are.
    /// `commands` when a command is expected rather than any text.
    pub async fn transcribe(
        self: &Arc<Self>,
        name: &str,
        audio: &[u8],
        languages: &[String],
        commands: bool,
        settle: &(dyn Fn(&str) -> bool + Send + Sync),
    ) -> Result<String, String> {
        let url = self.address(name).await?;
        if languages.len() < 2 {
            let answer = self
                .read(&url, audio, languages.first(), false, commands)
                .await?;
            return words_of(&answer, commands);
        }
        let last = self.spoken.lock().unwrap().clone();
        let first = languages
            .iter()
            .find(|language| Some(*language) == last.as_ref())
            .unwrap_or(&languages[0]);
        let mut words = words_of(
            &self.read(&url, audio, Some(first), false, commands).await?,
            commands,
        )?;
        if words.is_empty() || settle(&words) {
            return Ok(words);
        }
        let likely = self
            .read(&url, &opening(audio), Some(first), true, commands)
            .await?;
        let language = language_of(&likely, languages);
        if language != first {
            words = words_of(
                &self
                    .read(&url, audio, Some(language), false, commands)
                    .await?,
                commands,
            )?;
        }
        if !words.is_empty() {
            *self.spoken.lock().unwrap() = Some(language.clone());
        }
        Ok(words)
    }

    /// One reading; with `detect` only for how likely each language is.
    async fn read(
        &self,
        url: &str,
        audio: &[u8],
        language: Option<&String>,
        detect: bool,
        commands: bool,
    ) -> Result<Value, String> {
        let boundary = format!("aib-{}", uuid::Uuid::new_v4().simple());
        let language = language.map(String::as_str);
        let examples = language.filter(|_| commands).and_then(examples);
        let body = form(&boundary, audio, language, detect, examples);
        // Plain HTTP to this computer, so not the client that insists on HTTPS.
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(ANSWER_WITHIN)
            .build()
            .map_err(|e| e.to_string())?;
        let response = client
            .post(url)
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await
            .map_err(|_| "The speech engine did not answer.".to_owned())?;
        response
            .bytes()
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| "The speech engine's answer could not be read.".to_owned())
    }
}

fn words_of(answer: &Value, commands: bool) -> Result<String, String> {
    match answer["text"].as_str() {
        Some(text) if commands => Ok(once(&clean(text))),
        Some(text) => Ok(clean(text)),
        None => Err(format!(
            "The speech engine could not read the recording: {}",
            answer["error"].as_str().unwrap_or("no reason given")
        )),
    }
}

/// A command without its echoes: a model that is unsure of a few words writes them again and again,
/// the last time perhaps not to the end. One or two words said twice or three times may be meant.
fn once(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: Vec<String> = words
        .iter()
        .map(|word| {
            super::grammar::fold(word)
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_owned()
        })
        .collect();
    let last = words.len().saturating_sub(1);
    let repeats = |length: &usize| {
        words.len() >= length * if *length < 3 { 4 } else { 2 }
            && (*length..words.len()).all(|at| {
                let before = &plain[at - length];
                plain[at] == *before || (at == last && before.starts_with(&plain[at]))
            })
    };
    match (1..=words.len() / 2).find(repeats) {
        Some(length) => words[..length].join(" "),
        None => text.to_owned(),
    }
}

/// The language the recording is in: the user's own, the first of `languages`, unless it is clearly
/// another. A few words are easily taken for English, and are then written by their sound (`Not after
/// natch` for `Not defterini aç`): the models give English 0.99 and more when it is English, and up to
/// 0.96 to Turkish commands.
fn language_of<'a>(answer: &Value, languages: &'a [String]) -> &'a String {
    let likely = |language: &String| {
        answer["language_probabilities"][language.as_str()]
            .as_f64()
            .unwrap_or(0.0)
    };
    languages[1..]
        .iter()
        .max_by(|a, b| likely(a).total_cmp(&likely(b)))
        .filter(|other| likely(other) > 0.97)
        .unwrap_or(&languages[0])
}

const HEADER: usize = 44;
/// The seconds that are enough to tell the language of a recording, in its bytes.
const OPENING: usize = 4 * 32_000;

/// Whether a recording is too short for a model to tell its language by itself.
pub fn brief(audio: &[u8]) -> bool {
    audio.len() < HEADER + OPENING
}

/// The first seconds of a recording: enough to tell its language.
fn opening(audio: &[u8]) -> Vec<u8> {
    if audio.len() <= HEADER + OPENING || &audio[36..40] != b"data" {
        return audio.to_vec();
    }
    let mut opening = audio[..HEADER + OPENING].to_vec();
    opening[4..8].copy_from_slice(&((HEADER - 8 + OPENING) as u32).to_le_bytes());
    opening[40..44].copy_from_slice(&(OPENING as u32).to_le_bytes());
    opening
}

/// How much of the 30 seconds the model hears at once it has to look at: short commands are read in
/// a third of the time. 50 frames are a second.
fn audio_context(audio: &[u8]) -> u32 {
    let seconds = audio.len().saturating_sub(44) as f64 / 32_000.0;
    let frames = (seconds * 50.0).ceil() as u32 + 128;
    if frames >= 1_400 {
        0
    } else {
        frames.max(512).next_multiple_of(64)
    }
}

/// Commands the model reads before the recording. A few short words give it little to go by, and it
/// writes `Ne kadar iyi gel` for `Not defterini aç`; with these it knows what kind of words to expect.
/// It may take other speech for one of them, so none may send, delete or close anything.
fn examples(language: &str) -> Option<&'static str> {
    match language {
        "tr" => Some("Not defterini aç. Chrome'u aç. Hesap makinesini aç. Ayarları aç. Yeni sekme aç. Aşağı kaydır. Pencereyi küçült. Google'da hava durumunu ara. Sesi kıs. Dur."),
        "en" => Some("Open Notepad. Open Chrome. Open the calculator. Open settings. New tab. Scroll down. Minimize the window. Search Google for the weather. Volume down. Stop."),
        _ => None,
    }
}

fn form(
    boundary: &str,
    audio: &[u8],
    language: Option<&str>,
    detect: bool,
    examples: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(audio.len() + 1_024);
    // A shorter look tells the language as well, in half the time, though not the words.
    let context = if detect { 256 } else { audio_context(audio) };
    for (name, value) in [
        (
            "response_format",
            if detect { "verbose_json" } else { "json" },
        ),
        ("temperature", "0"),
        // A few words are not read up to five more times when the model is unsure of them.
        (
            "temperature_inc",
            if detect || examples.is_some() {
                "0"
            } else {
                "0.2"
            },
        ),
        ("language", language.unwrap_or("auto")),
        ("audio_ctx", &context.to_string()),
        ("prompt", examples.unwrap_or_default()),
    ] {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(audio);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// The words without what a speech model writes for silence and music.
pub fn clean(text: &str) -> String {
    const INVENTED: &[&str] = &[
        "altyazi m.k",
        "izlediginiz icin tesekkur ederim",
        "izlediginiz icin tesekkurler",
        "abone olmayi unutmayin",
        "abone olmayi, yorum yapmayi ve begen butonuna tiklamayi unutmayin",
        "thank you for watching",
        "thanks for watching",
        "thank you",
        "please subscribe",
        "subtitles by the amara.org community",
        "you",
    ];
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // Dots at the start are the model's sign for speech it heard from the middle.
    let text = match text.trim_start_matches(['…', '.']) {
        rest if text.starts_with("..") || text.starts_with('…') => rest.trim_start().to_owned(),
        _ => text,
    };
    let folded = super::grammar::fold(&text);
    let core = folded.trim_matches(|c: char| !c.is_alphanumeric());
    let bracketed = (text.starts_with('[') && text.ends_with(']'))
        || (text.starts_with('(') && text.ends_with(')'))
        || (text.starts_with('*') && text.ends_with('*'));
    if core.is_empty() || bracketed || INVENTED.contains(&core) {
        String::new()
    } else {
        text
    }
}

/// Unpacks the server and the libraries beside it, by their file names alone.
fn unpack(archive: &Path, folder: &Path) -> Result<(), String> {
    let failed = |e: String| format!("The speech engine could not be unpacked: {e}");
    let file = std::fs::File::open(archive).map_err(|e| failed(e.to_string()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| failed(e.to_string()))?;
    let part = folder.with_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| failed(e.to_string()))?;
    for at in 0..zip.len() {
        let entry = zip.by_index(at).map_err(|e| failed(e.to_string()))?;
        let Some(name) = entry
            .enclosed_name()
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        else {
            continue;
        };
        let wanted = name == SERVER
            || (name.ends_with(".dll")
                && ["ggml", "whisper"]
                    .iter()
                    .any(|start| name.starts_with(start)));
        if entry.is_file() && wanted {
            let mut out =
                std::fs::File::create(part.join(&name)).map_err(|e| failed(e.to_string()))?;
            std::io::copy(&mut entry.take(200 << 20), &mut out)
                .map_err(|e| failed(e.to_string()))?;
        }
    }
    if !part.join(SERVER).is_file() {
        return Err(failed("it holds no server".into()));
    }
    let _ = std::fs::remove_dir_all(folder);
    std::fs::rename(&part, folder).map_err(|e| failed(e.to_string()))?;
    let _ = std::fs::remove_file(archive);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_no_words() {
        for text in [
            " [BLANK_AUDIO]\n",
            "(müzik)",
            "Altyazı M.K.",
            "İzlediğiniz için teşekkür ederim.",
            " ... ",
        ] {
            assert_eq!(clean(text), "", "{text}");
        }
        assert_eq!(clean(" Not Defteri'ni aç.\n"), "Not Defteri'ni aç.");
        assert_eq!(clean("...yaramaz çocuklar"), "yaramaz çocuklar");
        assert_eq!(clean(".NET belgesini aç"), ".NET belgesini aç");
    }

    #[test]
    fn a_command_the_model_wrote_again_and_again_is_one() {
        for (heard, said) in [
            (
                "Open notepad. Open notepad. Open notepad. Open notepad. Open not",
                "Open notepad.",
            ),
            ("Not defteri aç. Not defteri aç.", "Not defteri aç."),
            (
                "Type hello, I am Sam. Type hello, I am Sam. Type",
                "Type hello, I am Sam.",
            ),
            // These may be meant.
            ("Aşağı kaydır. Aşağı kaydır.", "Aşağı kaydır. Aşağı kaydır."),
            ("tab tab tab", "tab tab tab"),
            (
                "Not defterini aç. Merhaba yaz.",
                "Not defterini aç. Merhaba yaz.",
            ),
            ("dur", "dur"),
            ("", ""),
        ] {
            assert_eq!(once(heard), said);
        }
    }

    #[test]
    fn short_speech_is_read_with_a_short_context_and_long_speech_whole() {
        assert_eq!(audio_context(&[0; 44 + 32_000]), 512);
        assert_eq!(audio_context(&vec![0; 44 + 32_000 * 12]), 768);
        assert_eq!(audio_context(&vec![0; 44 + 32_000 * 28]), 0);
    }

    #[test]
    fn the_language_is_told_from_the_first_seconds() {
        let mut long = vec![7; 44 + 32_000 * 9];
        long[36..40].copy_from_slice(b"data");
        let start = opening(&long);
        assert_eq!(start.len(), 44 + 32_000 * 4);
        assert_eq!(start[4..8], (36 + 32_000 * 4_u32).to_le_bytes());
        assert_eq!(start[40..44], (32_000 * 4_u32).to_le_bytes());
        let short = &long[..44 + 32_000];
        assert_eq!(opening(short), short);
        let body = |detect| {
            String::from_utf8_lossy(&form("b", short, Some("tr"), detect, None)).into_owned()
        };
        assert!(body(true).contains("verbose_json") && body(true).contains("\r\n\r\n256\r\n"));
        assert!(!body(false).contains("verbose_json") && body(false).contains("\r\n\r\n512\r\n"));
    }

    #[test]
    fn the_model_is_told_what_commands_sound_like_and_none_of_them_does_harm() {
        use super::super::grammar::{read, Command, Local, Moment};
        for language in ["tr", "en"] {
            let told = examples(language).unwrap();
            let body = form("b", b"RIFF", Some(language), false, Some(told));
            assert!(String::from_utf8(body)
                .unwrap()
                .contains(&format!("name=\"prompt\"\r\n\r\n{told}\r\n")));
            for command in told.split_terminator('.') {
                match read(command, &Moment::default()) {
                    Some(Command::Stop) => {}
                    Some(Command::Do(steps)) => assert!(
                        steps.iter().all(|step| match step {
                            Local::Open { .. } => true,
                            Local::Act(step) => match step["do"].as_str().unwrap() {
                                "keys" => ["ctrl+t", "volumedown"]
                                    .contains(&step["keys"].as_str().unwrap()),
                                "window" => step["command"] == "minimize",
                                done => ["scroll", "open_url"].contains(&done),
                            },
                            _ => false,
                        }),
                        "{command}: {steps:?}"
                    ),
                    other => panic!("{command}: {other:?}"),
                }
            }
        }
        assert_eq!(examples("de"), None);
    }

    #[test]
    fn every_file_is_asked_for_at_the_apps_own_releases_first() {
        let mut names = std::collections::HashSet::new();
        for pinned in MODELS.iter().map(|(_, pinned)| *pinned).chain(ENGINE) {
            let [ours, origin] = pinned.sources();
            let name = origin.rsplit('/').next().unwrap();
            // Installed apps ask for exactly these.
            assert_eq!(
                ours,
                format!("https://github.com/Birkankader/ai-bridge-releases/releases/download/speech-1/{name}")
            );
            assert_eq!(origin, pinned.url);
            assert!(names.insert(name.to_owned()), "{name} is there twice");
        }
    }

    /// Answers one request a connection: `/right` with the file, `/wrong` with as many other bytes,
    /// `/half` with a part of it, anything else with 404.
    async fn shelf() -> String {
        use tokio::io::AsyncReadExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut asked = vec![0; 4096];
                let read = stream.read(&mut asked).await.unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..read]).into_owned();
                let (status, body) = match asked.split(' ').nth(1) {
                    Some("/right") => ("200 OK", "the model"),
                    Some("/wrong") => ("200 OK", "THE MODEL"),
                    Some("/half") => ("200 OK", "the m"),
                    _ => ("404 Not Found", "nothing.."),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        address
    }

    #[tokio::test]
    async fn a_file_its_first_place_does_not_have_comes_from_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let sink = Arc::new(crate::testing::RecordingSink::default());
        let mut speech = Arc::into_inner(Speech::new(dir.path(), sink)).unwrap();
        speech.client = reqwest::Client::builder().no_proxy().build().unwrap();
        let shelf = shelf().await;
        let pinned = Pinned {
            url: "https://example.com/model.bin",
            file: "model.bin",
            size: 9,
            sha256: "36cc7e3d6f6200756c81e18470827e9dac1c602fcd87761cbb0b8f015611c098",
        };
        let at = |paths: &[&str]| -> Vec<String> {
            paths.iter().map(|path| format!("{shelf}/{path}")).collect()
        };
        let part = speech.dir.join("model.bin.part");
        for first in ["gone", "wrong", "half"] {
            speech.progress().done = 5;
            let file = speech
                .download(pinned, "model.bin", &at(&[first, "right"]))
                .await
                .unwrap();
            assert_eq!(std::fs::read(&file).unwrap(), b"the model", "{first}");
            // What the first place sent does not count.
            assert_eq!(speech.progress().done, 5 + 9, "{first}");
            assert!(!part.exists(), "{first}");
            std::fs::remove_file(file).unwrap();
        }
        let error = speech
            .download(pinned, "model.bin", &at(&["gone", "wrong"]))
            .await
            .unwrap_err();
        assert!(error.contains("404"), "{error}");
        assert!(!part.exists() && !speech.dir.join("model.bin").exists());
    }

    #[test]
    fn the_engine_unpacks_only_itself() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for name in [
            "Release/whisper-server.exe",
            "Release/ggml.dll",
            "Release/SDL2.dll",
            "../evil.dll",
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
        let folder = dir.path().join("engine");
        unpack(&archive, &folder).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["ggml.dll", SERVER]);
        assert!(!archive.exists());
    }

    #[test]
    fn the_users_own_language_is_left_only_when_it_is_clear() {
        let both = ["tr".to_owned(), "en".to_owned()];
        let heard = |tr: f64, en: f64| json!({"language_probabilities": {"tr": tr, "en": en}});
        let (own, page) = (&both[0], &both[1]);
        // What the models answered for Turkish commands, and for English ones.
        assert_eq!(language_of(&heard(0.001, 0.87), &both), own);
        assert_eq!(language_of(&heard(0.0, 0.96), &both), own);
        assert_eq!(language_of(&heard(0.0, 0.99), &both), page);
        assert_eq!(language_of(&heard(0.58, 0.04), &both), own);
        assert_eq!(language_of(&json!({}), &both), own);
    }
}
