//! Speech to words on this computer: whisper.cpp's own server and one model, or the Turkish model
//! ([`super::turkish`]) with a Whisper model beside it, which the app downloads by itself, and other
//! models when the user asks for them; kept in `~/.ai-bridge/speech/`.
//!
//! * Every file is pinned by address, size and SHA-256; one that differs is never kept. It is asked
//!   for at the app's own releases first, and where it was published only when that fails.
//! * The server listens on `127.0.0.1` only, on a free port, under a random path that every request
//!   must name. It ends after some minutes without speech, and with the app.
//! * The recording goes to that server in memory and is written nowhere.

use super::turkish::{self, Ear, Heard};
use crate::cli::Env;
use crate::harness::launch::agent_tools_program;
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use async_trait::async_trait;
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
const MISSING: &str =
    "The speech model is not on this computer. Download it in Settings › Voice control.";

/// The releases that hold a copy of every pinned file under its own name, in the repository the app's
/// updates come from: a company's network that lets the app update lets these through too, while many
/// close Hugging Face. Installed apps point here, so what one holds never changes: another engine or
/// model goes into a new one (`speech-3`).
const OURS: &str = "https://github.com/Birkankader/ai-bridge-releases/releases/download/";

/// One pinned download.
#[derive(Debug, Clone, Copy)]
struct Pinned {
    /// Which of the app's own releases has it.
    release: &'static str,
    /// Where it was published.
    url: &'static str,
    /// Its name here; of an archive, the folder it is unpacked into.
    file: &'static str,
    size: u64,
    sha256: &'static str,
    /// What an archive must hold; nothing for a plain file.
    holds: &'static [&'static str],
}

impl Pinned {
    /// Where to ask for it, in this order. The size and the hash decide what is kept, not the place.
    fn sources(&self) -> [String; 2] {
        let name = self.url.rsplit('/').next().unwrap_or_default();
        [
            format!("{OURS}{}/{name}", self.release),
            self.url.to_owned(),
        ]
    }

    /// Whether it is in `dir`, whole.
    fn is_in(&self, dir: &Path) -> bool {
        let here = dir.join(self.file);
        if self.holds.is_empty() {
            // Whole files only have this name; the size catches one the user cut short.
            return std::fs::metadata(here).is_ok_and(|file| file.len() == self.size);
        }
        self.holds.iter().all(|name| here.join(name).is_file())
    }
}

/// The engine of the Whisper models for this computer, when there is one.
const ENGINE: Option<Pinned> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some(Pinned {
        release: "speech-1",
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
        file: "engine-b5907",
        size: 9_168_428,
        sha256: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
        holds: &[SERVER],
    })
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some(Pinned {
        release: "speech-1",
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cpu-arm64.zip",
        file: "engine-b5907",
        size: 4_379_517,
        sha256: "4e522946827dcbc517d3cd7ee8d6cfe760e8143076924ac8513622694aa3ccfd",
        holds: &[SERVER],
    })
} else {
    None
};

/// The engine of the Turkish model: sherpa-onnx's libraries, out of its Python package, which is a zip.
const TURKISH_ENGINE: Option<Pinned> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some(Pinned {
        release: "speech-2",
        url: "https://files.pythonhosted.org/packages/94/38/64356ad97f68fffcf01fe7545407ad18a2ea86c1ffae5b0950f7fac73638/sherpa_onnx_core-1.13.8-py3-none-win_amd64.whl",
        file: "engine-sherpa-1.13.8",
        size: 16_903_581,
        sha256: "5579e80196d516e6dae23c8f629292ce3142ab8869925d32b94612fd86f93733",
        holds: SHERPA,
    })
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some(Pinned {
        release: "speech-2",
        url: "https://files.pythonhosted.org/packages/e4/e0/236bde7b6b9909d2f7f4282b9e18f5fa8d64b841e63265b508a86c3687a8/sherpa_onnx_core-1.13.8-py3-none-win_arm64.whl",
        file: "engine-sherpa-1.13.8",
        size: 16_067_491,
        sha256: "85e9b12e9e985d73ad9165a1122c396e2c9384256a4023cd7cf9c91bc8d32073",
        holds: SHERPA,
    })
} else {
    None
};
const SHERPA: &[&str] = &["onnxruntime.dll", "sherpa-onnx-c-api.dll"];

/// The model that knows only Turkish ([`super::turkish`]).
pub const TURKISH: &str = "turkish";
const TURKISH_FOLDER: &str = "ufakzeka-kulak";
const TURKISH_FILES: [Pinned; 4] = [
    Pinned {
        release: "speech-2",
        url: "https://huggingface.co/ufakai/ufakzeka-kulak/resolve/886194bb06f71460169cd741e1fd8ed515fd9d1c/sherpa-onnx-tdt/encoder.int8.onnx",
        file: "ufakzeka-kulak/encoder.int8.onnx",
        size: 37_776_818,
        sha256: "8b19aa33674fc55ef6a37f01569be19e1b7fed5057ec1bea483c19d3ef07e4ea",
        holds: &[],
    },
    Pinned {
        release: "speech-2",
        url: "https://huggingface.co/ufakai/ufakzeka-kulak/resolve/886194bb06f71460169cd741e1fd8ed515fd9d1c/sherpa-onnx-tdt/decoder.int8.onnx",
        file: "ufakzeka-kulak/decoder.int8.onnx",
        size: 3_955_864,
        sha256: "ef9ae1cc76112970f959da1351b702436ace8a3c94e7631952ba54cb4c806919",
        holds: &[],
    },
    Pinned {
        release: "speech-2",
        url: "https://huggingface.co/ufakai/ufakzeka-kulak/resolve/886194bb06f71460169cd741e1fd8ed515fd9d1c/sherpa-onnx-tdt/joiner.int8.onnx",
        file: "ufakzeka-kulak/joiner.int8.onnx",
        size: 1_247_562,
        sha256: "526499204410eb962dac609aed2140dbeff8d5f7e98037c187d735031ef80664",
        holds: &[],
    },
    Pinned {
        release: "speech-2",
        url: "https://huggingface.co/ufakai/ufakzeka-kulak/resolve/886194bb06f71460169cd741e1fd8ed515fd9d1c/sherpa-onnx-tdt/tokens.txt",
        file: "ufakzeka-kulak/tokens.txt",
        size: 10_138,
        sha256: "af3092629f214e420ee9a4b563663227cd1998cdd23e1a08a41d489142499c03",
        holds: &[],
    },
];

/// The Whisper models, which know every language.
const MODELS: [(&str, Pinned); 3] = [
    ("base", Pinned {
        release: "speech-1",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin",
        file: "ggml-base-q5_1.bin",
        size: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        holds: &[],
    }),
    ("small", Pinned {
        release: "speech-1",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin",
        file: "ggml-small-q5_1.bin",
        size: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        holds: &[],
    }),
    ("turbo", Pinned {
        release: "speech-1",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        holds: &[],
    }),
];
/// The Whisper models, the best company for the Turkish one first: it is asked only now and then, and
/// then somebody waits.
const COMPANY: [&str; 3] = ["small", "turbo", "base"];

/// Whether there are engines for this computer.
pub const HERE: bool = ENGINE.is_some() && TURKISH_ENGINE.is_some();
/// The models every computer gets without being asked: the Turkish one, and the one beside it.
const KEPT: [&str; 2] = [TURKISH, COMPANY[0]];

/// The model names a choice may have.
pub const NAMES: [&str; 4] = [TURKISH, "base", "small", "turbo"];

fn model(name: &str) -> Result<Pinned, String> {
    MODELS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, pinned)| *pinned)
        .ok_or_else(|| format!("There is no speech model {name:?}."))
}

/// How well some words fit what the user may say to the app, the worst first: that decides between two
/// readings of the same sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// A command for a program that is not here, or words that were not said to the app.
    Stranger,
    /// Any words.
    Text,
    /// Words that name a program that is here.
    Named,
    /// A command that holds words of the user: they may be misheard, or go on.
    Open,
    /// A whole command for something that is here, the same in whichever language it was said.
    Command,
}

/// Who the words are for.
#[async_trait]
pub trait Reader: Send + Sync {
    /// Whether commands are expected rather than any text.
    fn commands(&self) -> bool {
        false
    }
    /// The names that may be said.
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    /// Turkish words with the English ones among them spelled right.
    fn spell(&self, words: String) -> String {
        words
    }
    async fn fit(&self, _words: &str) -> Fit {
        Fit::Text
    }
}

/// What is dictated: any text.
pub struct Dictation;

impl Reader for Dictation {}

/// Whether the Turkish model's reading is taken without asking another model. It knows no foreign
/// names and writes something else for them, sure of it; so where `commands` are expected, words that
/// are none are not enough.
fn enough(sure: bool, fit: Fit, commands: bool) -> bool {
    let least = if commands { Fit::Named } else { Fit::Text };
    fit == Fit::Command || (sure && fit >= least)
}

/// Whether the other model's reading of the same Turkish sound is the better one.
fn better(own: Fit, sure: bool, other: Fit) -> bool {
    other > own || (own == Fit::Stranger && other == own && !sure)
}

/// What a Whisper model made of a recording.
struct Reading {
    words: String,
    /// `None` when it was not told which language to expect, and does not say.
    language: Option<String>,
}

impl Reading {
    fn is_turkish(&self) -> bool {
        self.language.as_deref() == Some("tr")
    }

    fn spelled(self, reader: &dyn Reader) -> String {
        match self.is_turkish() {
            true => reader.spell(self.words),
            false => self.words,
        }
    }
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
pub(super) fn held_by_this_app(child: &tokio::process::Child) -> Option<crate::cli::win_job::Job> {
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
    ear: Arc<tokio::sync::Mutex<Option<Ear>>>,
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
            ear: Arc::default(),
            progress: Mutex::default(),
            spoken: Mutex::default(),
        })
    }

    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn engine(&self) -> Option<PathBuf> {
        let engine = ENGINE.filter(|engine| engine.is_in(&self.dir))?;
        Some(self.dir.join(engine.file).join(SERVER))
    }

    fn model_file(&self, name: &str) -> Option<PathBuf> {
        let pinned = model(name).ok()?;
        pinned.is_in(&self.dir).then(|| self.dir.join(pinned.file))
    }

    /// The files `name` works with, here or not. The Turkish model brings a Whisper model for what it
    /// does not know when there is none.
    fn parts(&self, name: &str) -> Result<Vec<Pinned>, String> {
        const NONE: &str = "There is no local speech engine for this computer.";
        if name == TURKISH {
            let mut parts = vec![TURKISH_ENGINE.ok_or(NONE)?];
            parts.extend(TURKISH_FILES);
            if self.company().is_none() {
                parts.extend(self.parts(COMPANY[0])?);
            }
            return Ok(parts);
        }
        Ok(vec![ENGINE.ok_or(NONE)?, model(name)?])
    }

    /// The Whisper model that is here to be asked beside the Turkish one.
    fn company(&self) -> Option<&'static str> {
        COMPANY.into_iter().find(|name| self.installed(name))
    }

    /// The model for a user who chose none: the Turkish one for somebody who speaks it, unless only
    /// others are here.
    pub fn suited(&self, turkish: bool) -> &'static str {
        let own = turkish.then_some(TURKISH);
        own.filter(|own| self.installed(own))
            .or_else(|| self.company())
            .or(own)
            .unwrap_or(COMPANY[0])
    }

    pub fn installed(&self, name: &str) -> bool {
        if name == TURKISH {
            return TURKISH_ENGINE.is_some_and(|engine| engine.is_in(&self.dir))
                && TURKISH_FILES.iter().all(|file| file.is_in(&self.dir));
        }
        self.engine().is_some() && self.model_file(name).is_some()
    }

    pub fn view(&self) -> Value {
        let size = |name| -> u64 {
            let parts = self.parts(name).unwrap_or_default();
            parts.iter().map(|part| part.size).sum()
        };
        let progress = self.progress();
        json!({
            "available": ENGINE.is_some(),
            "models": NAMES.map(|name| json!({
                "name": name,
                "size": size(name),
                "installed": self.installed(name),
                "kept": KEPT.contains(&name),
            })),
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

    /// Downloads what is missing of the models every computer has.
    pub async fn install_kept(&self) -> Result<(), String> {
        for name in KEPT {
            if !self.installed(name) {
                self.install(name).await?;
            }
        }
        Ok(())
    }

    /// Downloads what is missing for `name`. One at a time.
    pub async fn install(&self, name: &str) -> Result<(), String> {
        let mut missing = self.parts(name)?;
        missing.retain(|part| !part.is_in(&self.dir));
        {
            let mut progress = self.progress();
            if progress.model.is_some() {
                return Err("A speech model is being downloaded already.".into());
            }
            *progress = Progress {
                model: Some(name.to_owned()),
                total: missing.iter().map(|part| part.size).sum(),
                ..Progress::default()
            };
        }
        self.push();
        let result = async {
            for part in missing {
                if part.holds.is_empty() {
                    self.download(part, part.file, &part.sources()).await?;
                    continue;
                }
                let archive = self.download(part, "engine.zip", &part.sources()).await?;
                let folder = self.dir.join(part.file);
                tokio::task::spawn_blocking(move || unpack(&archive, &folder, part.holds))
                    .await
                    .map_err(|e| e.to_string())??;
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
        let part = self.dir.join(format!("{name}.part"));
        if let Some(folder) = part.parent() {
            tokio::fs::create_dir_all(folder)
                .await
                .map_err(|e| failed(&e))?;
        }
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
            Some(TURKISH) => {
                let engine = TURKISH_ENGINE.map(|engine| self.dir.join(engine.file));
                let mut result = Ok(());
                for folder in engine.into_iter().chain([self.dir.join(TURKISH_FOLDER)]) {
                    result = result.and(removed(tokio::fs::remove_dir_all(folder).await));
                }
                result
            }
            Some(name) => tokio::fs::remove_file(self.dir.join(model(name)?.file)).await,
            None => tokio::fs::remove_dir_all(&self.dir).await,
        };
        self.push();
        removed(result).map_err(|error| format!("The files could not be deleted: {error}"))
    }

    pub async fn stop(&self) {
        if let Some(mut server) = self.server.lock().await.take() {
            let _ = server._child.kill().await;
        }
        if let Some(ear) = self.ear.lock().await.take() {
            ear.stop().await;
        }
    }

    /// Has the engine ready before the first words come.
    pub async fn warm(self: &Arc<Self>, name: &str) -> Result<(), String> {
        if name != TURKISH {
            return self.address(name).await.map(|_| ());
        }
        if let Some(company) = self.company() {
            let _ = self.address(company).await;
        }
        self.ready(&mut *self.ear.lock().await).await.map(|_| ())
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
            return Err(MISSING.into());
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
        end_when_idle(&self.server, |server| server.used);
        Ok(url)
    }

    /// The Turkish model, started when it is not running.
    async fn ready<'a>(&self, slot: &'a mut Option<Ear>) -> Result<&'a mut Ear, String> {
        if !slot.as_mut().is_some_and(Ear::runs) {
            *slot = None;
            let engine = TURKISH_ENGINE.filter(|_| self.installed(TURKISH));
            let engine = self.dir.join(engine.ok_or(MISSING)?.file);
            let program = agent_tools_program(&Env::from_process());
            let model = self.dir.join(TURKISH_FOLDER);
            *slot = Some(Ear::start(&program, &engine, &model).await?);
            end_when_idle(&self.ear, |ear| ear.used);
        }
        slot.as_mut().ok_or_else(|| MISSING.into())
    }

    /// What the Turkish model hears. One that fails is ended, and the next recording starts another.
    async fn hear_turkish(&self, samples: &[u8]) -> Result<Heard, String> {
        let mut slot = self.ear.lock().await;
        self.ready(&mut slot).await?;
        // Out of its place while it works: half an answer must not be there for the next recording.
        let mut ear = slot.take().ok_or(MISSING)?;
        let heard = ear.hear(samples).await?;
        *slot = Some(ear);
        Ok(heard)
    }

    /// The words of a 16 kHz mono WAV recording, in one of the `languages`, or in whichever it is
    /// when there are none, by the model `name`.
    ///
    /// The Turkish model reads first and is believed when it is sure, or when its words, with the
    /// English ones among them spelled right, are a whole command for something that is here. Otherwise a Whisper model reads the same sound: its words
    /// are taken when the speech was in another language, or when they fit better.
    pub async fn transcribe(
        self: &Arc<Self>,
        name: &str,
        audio: &[u8],
        languages: &[String],
        reader: &dyn Reader,
    ) -> Result<String, String> {
        if name != TURKISH {
            let read = self.whisper(name, audio, languages, reader).await?;
            return Ok(read.spelled(reader));
        }
        let company = self.company();
        let may_be_turkish = languages.is_empty() || languages.iter().any(|l| l == "tr");
        let Some(samples) = turkish::samples(audio).filter(|_| may_be_turkish) else {
            let name = company.ok_or(MISSING)?;
            let read = self.whisper(name, audio, languages, reader).await?;
            return Ok(read.spelled(reader));
        };
        let mut own = self.hear_turkish(samples).await?;
        own.words = reader.spell(own.words);
        if own.words.is_empty() {
            return Ok(own.words);
        }
        let fit = reader.fit(&own.words).await;
        if enough(own.sure, fit, reader.commands()) {
            *self.spoken.lock().unwrap() = Some("tr".into());
            return Ok(own.words);
        }
        let Some(company) = company else {
            return Ok(own.words);
        };
        let Ok(other) = self.whisper(company, audio, languages, reader).await else {
            return Ok(own.words);
        };
        let turkish = other.is_turkish();
        let words = other.spelled(reader);
        let taken =
            !words.is_empty() && (!turkish || better(fit, own.sure, reader.fit(&words).await));
        Ok(if taken { words } else { own.words })
    }

    /// The words by a Whisper model. One told the wrong language does not mishear, it translates; so
    /// with two or more the likeliest is tried and the words are read again when it was another.
    /// Telling the language takes as long as the reading, so a whole command is taken as it is.
    async fn whisper(
        self: &Arc<Self>,
        name: &str,
        audio: &[u8],
        languages: &[String],
        reader: &dyn Reader,
    ) -> Result<Reading, String> {
        let url = self.address(name).await?;
        let commands = reader.commands();
        let expect = |language: Option<&String>| {
            let examples = language
                .filter(|_| commands)
                .and_then(|own| examples(own))?;
            Some(expected(&reader.names(), examples))
        };
        if languages.len() < 2 {
            let language = languages.first().cloned();
            let expected = expect(language.as_ref());
            let answer = self
                .read(&url, audio, language.as_ref(), false, expected)
                .await?;
            let words = words_of(&answer, commands)?;
            return Ok(Reading { words, language });
        }
        let last = self.spoken.lock().unwrap().clone();
        let first = languages
            .iter()
            .find(|language| Some(*language) == last.as_ref())
            .unwrap_or(&languages[0]);
        let mut read = Reading {
            words: words_of(
                &self
                    .read(&url, audio, Some(first), false, expect(Some(first)))
                    .await?,
                commands,
            )?,
            language: Some(first.clone()),
        };
        if read.words.is_empty() || reader.fit(&read.words).await == Fit::Command {
            return Ok(read);
        }
        // Without the names: most are English words, whatever language they are said in.
        let hint = examples(first).filter(|_| commands).map(str::to_owned);
        let likely = self
            .read(&url, &opening(audio), Some(first), true, hint)
            .await?;
        let language = language_of(&likely, languages);
        if language != first {
            read = Reading {
                words: words_of(
                    &self
                        .read(&url, audio, Some(language), false, expect(Some(language)))
                        .await?,
                    commands,
                )?,
                language: Some(language.clone()),
            };
        }
        if !read.words.is_empty() {
            *self.spoken.lock().unwrap() = Some(language.clone());
        }
        Ok(read)
    }

    /// One reading, after the words `expected`; with `detect` only for how likely each language is.
    async fn read(
        &self,
        url: &str,
        audio: &[u8],
        language: Option<&String>,
        detect: bool,
        expected: Option<String>,
    ) -> Result<Value, String> {
        let boundary = format!("aib-{}", uuid::Uuid::new_v4().simple());
        let language = language.map(String::as_str);
        let body = form(&boundary, audio, language, detect, expected.as_deref());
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

/// Ends what runs in `slot` once nothing was read for a while.
fn end_when_idle<T: Send + 'static>(
    slot: &Arc<tokio::sync::Mutex<Option<T>>>,
    used: fn(&T) -> Instant,
) {
    let slot = Arc::downgrade(slot);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let Some(slot) = slot.upgrade() else {
                return;
            };
            let mut slot = slot.lock().await;
            match slot.as_ref() {
                Some(running) if used(running).elapsed() < IDLE => {}
                Some(_) => {
                    *slot = None;
                    return;
                }
                None => return,
            }
        }
    });
}

/// What is not there needs no deleting.
fn removed(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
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

/// What the model reads before the recording: the names that may be said, then commands.
fn expected(names: &[String], examples: &str) -> String {
    if names.is_empty() {
        return examples.to_owned();
    }
    format!("{}. {examples}", names.join(", "))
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

/// Unpacks what an engine must hold and the server's libraries, by their file names alone.
fn unpack(archive: &Path, folder: &Path, holds: &[&str]) -> Result<(), String> {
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
        let wanted = holds.contains(&name.as_str())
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
    if !holds.iter().all(|name| part.join(name).is_file()) {
        return Err(failed("it does not hold the engine".into()));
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
    fn the_programs_names_come_before_the_commands() {
        let names = ["Outlook".to_owned(), "Teams".to_owned()];
        assert_eq!(expected(&names, "Dur."), "Outlook, Teams. Dur.");
        assert_eq!(expected(&[], "Dur."), "Dur.");
    }

    #[test]
    fn every_file_is_asked_for_at_the_apps_own_releases_first() {
        let mut names = std::collections::HashSet::new();
        let whisper = MODELS.iter().map(|(_, pinned)| *pinned).chain(ENGINE);
        let turkish = TURKISH_FILES.into_iter().chain(TURKISH_ENGINE);
        let all = whisper.map(|pinned| ("speech-1", pinned));
        for (release, pinned) in all.chain(turkish.map(|pinned| ("speech-2", pinned))) {
            let [ours, origin] = pinned.sources();
            let name = origin.rsplit('/').next().unwrap();
            // Installed apps ask for exactly these.
            assert_eq!(
                ours,
                format!("https://github.com/Birkankader/ai-bridge-releases/releases/download/{release}/{name}")
            );
            assert_eq!(origin, pinned.url);
            assert!(names.insert(name.to_owned()), "{name} is there twice");
        }
    }

    /// Puts a file of the right size where each of these belongs.
    fn lay(speech: &Speech, parts: &[Pinned]) {
        for part in parts {
            let here = speech.dir.join(part.file);
            for name in part.holds {
                std::fs::create_dir_all(&here).unwrap();
                std::fs::write(here.join(name), b"x").unwrap();
            }
            if part.holds.is_empty() {
                std::fs::create_dir_all(here.parent().unwrap()).unwrap();
                let file = std::fs::File::create(here).unwrap();
                file.set_len(part.size).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn the_turkish_model_brings_a_whisper_model_and_goes_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let sink = Arc::new(crate::testing::RecordingSink::default());
        let speech = Speech::new(dir.path(), sink);
        // Nothing is here: whoever speaks Turkish is offered it, with everything it works with.
        assert_eq!(
            (speech.suited(true), speech.suited(false)),
            (TURKISH, "small")
        );
        let (Some(engine), Some(own)) = (ENGINE, TURKISH_ENGINE) else {
            return assert!(speech.parts(TURKISH).is_err());
        };
        let small = model("small").unwrap();
        let files: u64 = TURKISH_FILES.iter().map(|file| file.size).sum();
        let size = |speech: &Speech| speech.view()["models"][0]["size"].as_u64().unwrap();
        assert_eq!(size(&speech), own.size + files + engine.size + small.size);

        // One who has a Whisper model keeps it until they get the Turkish one, which is then small.
        lay(&speech, &speech.parts("turbo").unwrap());
        assert_eq!(
            (speech.suited(true), speech.suited(false)),
            ("turbo", "turbo")
        );
        assert_eq!(size(&speech), own.size + files);
        lay(&speech, &speech.parts(TURKISH).unwrap());
        assert!(speech.installed(TURKISH));
        assert_eq!(
            (speech.suited(true), speech.suited(false)),
            (TURKISH, "turbo")
        );

        // Deleting it leaves the other.
        speech.remove(Some(TURKISH)).await.unwrap();
        assert!(!speech.installed(TURKISH) && speech.installed("turbo"));
        assert!(!speech.dir.join(own.file).exists() && !speech.dir.join(TURKISH_FOLDER).exists());
        speech.remove(Some(TURKISH)).await.unwrap();
    }

    #[test]
    fn another_model_is_asked_when_the_first_is_unsure_and_believed_when_it_fits_better() {
        use Fit::*;
        for commands in [true, false] {
            let enough = |sure, fit| enough(sure, fit, commands);
            // A whole command for something that is here needs no second opinion, nor does a sure one.
            assert!(enough(false, Command) && enough(true, Command));
            assert!(enough(true, Open) && enough(true, Named));
            assert!(!enough(false, Text) && !enough(false, Named) && !enough(false, Open));
            // A program that is not here may be a misheard name, however sure it was.
            assert!(!enough(true, Stranger));
        }
        // So may words that are no command, unless any words may be said.
        assert!(!enough(true, Text, true) && enough(true, Text, false));

        assert!(better(Stranger, true, Command) && better(Text, false, Open));
        assert!(better(Text, true, Named) && !better(Open, false, Named));
        // The Turkish model hears Turkish better, so words that fit as well stay.
        assert!(!better(Text, false, Text) && !better(Open, false, Open));
        assert!(!better(Open, false, Text) && !better(Stranger, true, Stranger));
        assert!(better(Stranger, false, Stranger));
    }

    #[test]
    fn only_turkish_words_are_spelled_again() {
        struct Loud;
        #[async_trait]
        impl Reader for Loud {
            fn spell(&self, words: String) -> String {
                words.to_uppercase()
            }
        }
        for (language, words) in [(Some("tr"), "KROM"), (Some("en"), "krom"), (None, "krom")] {
            let read = Reading {
                words: "krom".into(),
                language: language.map(str::to_owned),
            };
            assert_eq!(read.spelled(&Loud), words);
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
            release: "speech-0",
            url: "https://example.com/model.bin",
            file: "model.bin",
            size: 9,
            sha256: "36cc7e3d6f6200756c81e18470827e9dac1c602fcd87761cbb0b8f015611c098",
            holds: &[],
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
        unpack(&archive, &folder, &[SERVER]).unwrap();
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
