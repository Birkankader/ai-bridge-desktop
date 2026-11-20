//! The speech-to-text endpoint of a provider profile: a recording in, its words out.
//!
//! The request is the documented OpenAI one (`POST <base>/audio/transcriptions`, a multipart form
//! with `file`, `model`, `response_format` and an optional `language`), which Whisper servers such as
//! vLLM, LocalAI, Groq and OpenAI itself all take. The model is also named in the address
//! (`?model=<id>`): a gateway that picks the backend before it reads the form refuses the request
//! without it (HTTP 400, "the audio request needs the model query parameter"), and a server that
//! reads the form ignores it. It goes to the same host as the profile's chat
//! endpoint with the same credential and the profile's own headers, and to nothing else. Nothing of
//! the recording is kept: it lives in memory for the one request.
use crate::native::config::{gateway_words, Profile};
use serde_json::Value;
use std::time::Duration;

/// The largest recording sent: OpenAI's documented limit for one file.
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A few minutes of speech on a large model behind a busy gateway.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_ERROR_BODY: usize = 8 * 1024;

/// `<base>/audio/transcriptions` of a chat endpoint this app knows the shape of.
pub(crate) fn transcriptions_url(endpoint: &str) -> Option<String> {
    let base = endpoint
        .strip_suffix("/chat/completions")
        .or_else(|| endpoint.strip_suffix("/messages"))?;
    Some(format!("{base}/audio/transcriptions"))
}

/// The file name a server reads the format from; the extension is what most of them look at.
fn file_name(mime: &str) -> &'static str {
    let essence = mime.split(';').next().unwrap_or("").trim();
    match essence {
        "audio/wav" | "audio/wave" | "audio/x-wav" => "speech.wav",
        "audio/webm" | "video/webm" => "speech.webm",
        "audio/ogg" => "speech.ogg",
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "speech.m4a",
        "audio/mpeg" | "audio/mp3" => "speech.mp3",
        "audio/flac" | "audio/x-flac" => "speech.flac",
        _ => "speech.wav",
    }
}

/// The speech-to-text model a profile names, or `None` when it names none (and the composer shows no
/// microphone).
pub fn model_of(profile: &Profile) -> Option<&str> {
    profile.public["transcriptionModel"]
        .as_str()
        .map(str::trim)
        .filter(|model| !model.is_empty())
}

pub struct Transcriber {
    url: String,
    model: String,
    language: Option<String>,
    api_key: String,
    oauth: Option<std::sync::Arc<crate::native::provider_oauth::ProfileOAuth>>,
    headers: Vec<(String, String)>,
    client: reqwest::Client,
}

impl Transcriber {
    /// The transcriber of a profile, or why it has none.
    pub fn for_profile(profile: &Profile) -> Result<Self, String> {
        if profile.simulation.is_some() {
            return Err("A simulated provider has no speech-to-text model.".into());
        }
        let model = model_of(profile).ok_or(
            "No speech-to-text model is set for this provider. Choose one in Settings › Agents & models.",
        )?;
        let url = profile.public["endpoint"]
            .as_str()
            .and_then(transcriptions_url)
            .ok_or("This provider's endpoint has no speech-to-text address beside it.")?;
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| "The speech-to-text client could not be made.".to_owned())?;
        Ok(Self {
            url,
            model: model.to_owned(),
            language: profile.public["transcriptionLanguage"]
                .as_str()
                .filter(|code| !code.is_empty())
                .map(str::to_owned),
            api_key: profile.api_key.clone(),
            oauth: profile.oauth.clone(),
            headers: profile.public["headers"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect(),
            client,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(url: &str, model: &str, language: Option<&str>) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self {
            url: url.to_owned(),
            model: model.to_owned(),
            language: language.map(str::to_owned),
            api_key: "test-key".into(),
            oauth: None,
            headers: vec![("X-Team".into(), "maps".into())],
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap(),
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// The words of one recording. `language` (an ISO 639-1 code) overrides the profile's own.
    pub async fn transcribe(
        &self,
        audio: &[u8],
        mime: &str,
        language: Option<&str>,
    ) -> Result<String, String> {
        if audio.is_empty() {
            return Err("The recording is empty.".into());
        }
        if audio.len() > MAX_AUDIO_BYTES {
            return Err(
                "The recording is longer than one speech-to-text request takes (25 MB).".into(),
            );
        }
        let api_key = match &self.oauth {
            Some(oauth) => oauth
                .bearer(None)
                .await
                .map_err(|problem| problem.message())?,
            None => self.api_key.clone(),
        };
        let boundary = format!("aib-{}", uuid::Uuid::new_v4().simple());
        let language = language.or(self.language.as_deref());
        let body = form(
            &boundary,
            &self.model,
            language,
            file_name(mime),
            mime,
            audio,
        );
        let mut url = reqwest::Url::parse(&self.url)
            .map_err(|_| "This provider's speech-to-text address is not valid.".to_owned())?;
        url.query_pairs_mut().append_pair("model", &self.model);
        let mut request = self
            .client
            .post(url)
            .header("Accept", "application/json")
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .bearer_auth(&api_key);
        for (name, value) in &self.headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let mut response = request.body(body).send().await.map_err(|error| {
            if error.is_timeout() {
                "The speech-to-text request timed out.".to_owned()
            } else if error.is_connect() {
                "The speech-to-text request could not reach the provider.".to_owned()
            } else {
                "The speech-to-text request failed.".to_owned()
            }
        })?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            let mut body = Vec::new();
            while let Ok(Some(chunk)) = response.chunk().await {
                body.extend_from_slice(&chunk);
                if body.len() >= MAX_ERROR_BODY {
                    body.truncate(MAX_ERROR_BODY);
                    break;
                }
            }
            let error = format!(
                "The speech-to-text request for model {} returned HTTP {status}.",
                self.model
            );
            return Err(match gateway_words(&body, &api_key) {
                Some(words) => format!("{error} {words}"),
                None if matches!(status, 502..=504) => format!(
                    "{error} The gateway got no answer from the model's server: check that the model ID is exactly the one the gateway lists for speech to text."
                ),
                None => error,
            });
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "The speech-to-text response was interrupted.".to_owned())?
        {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BODY {
                return Err("The speech-to-text response exceeded the size limit.".into());
            }
        }
        let parsed: Value = serde_json::from_slice(&body)
            .map_err(|_| "The speech-to-text response was not JSON.".to_owned())?;
        match parsed["text"].as_str() {
            Some(text) => Ok(text.trim().to_owned()),
            None => {
                let error = "The speech-to-text response has no text.";
                Err(match gateway_words(&body, &api_key) {
                    Some(words) if parsed.get("error").is_some() => format!("{error} {words}"),
                    _ => error.to_owned(),
                })
            }
        }
    }
}

/// The multipart form of one request.
fn form(
    boundary: &str,
    model: &str,
    language: Option<&str>,
    file_name: &str,
    mime: &str,
    audio: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(audio.len() + 1024);
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    };
    field("model", model);
    field("response_format", "json");
    if let Some(language) = language {
        field("language", language);
    }
    let essence = mime.split(';').next().unwrap_or("").trim();
    let content_type = if essence.is_empty() || essence.contains(['\r', '\n', '"']) {
        "application/octet-stream"
    } else {
        essence
    };
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(audio);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn the_address_sits_beside_the_chat_endpoint() {
        assert_eq!(
            transcriptions_url("https://gateway.example/v1/chat/completions").as_deref(),
            Some("https://gateway.example/v1/audio/transcriptions")
        );
        assert_eq!(
            transcriptions_url("https://api.anthropic.com/v1/messages").as_deref(),
            Some("https://api.anthropic.com/v1/audio/transcriptions")
        );
        assert_eq!(transcriptions_url("https://gateway.example/v1"), None);
    }

    #[test]
    fn the_file_name_follows_the_recording_format() {
        assert_eq!(file_name("audio/wav"), "speech.wav");
        assert_eq!(file_name("audio/webm;codecs=opus"), "speech.webm");
        assert_eq!(file_name("audio/ogg; codecs=opus"), "speech.ogg");
        assert_eq!(file_name("something/else"), "speech.wav");
    }

    /// One request on record: what came in, answered with `status` and `body`.
    async fn serve(status: u16, answer: &'static str) -> (String, Arc<Mutex<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/v1/audio/transcriptions",
            listener.local_addr().unwrap()
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let read = socket.read(&mut chunk).await.unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&request);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|value| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            *record.lock().unwrap() = request;
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        (url, seen)
    }

    #[tokio::test]
    async fn a_recording_goes_out_as_a_form_and_its_words_come_back() {
        let (url, seen) = serve(200, r#"{"text":"  Merhaba dünya. "}"#).await;
        let transcriber = Transcriber::for_test(&url, "openai/whisper-large-v3", Some("tr"));
        let words = transcriber
            .transcribe(b"RIFF....WAVE", "audio/wav", None)
            .await
            .unwrap();
        assert_eq!(words, "Merhaba dünya.");
        let request = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
        assert!(
            request.starts_with("POST /v1/audio/transcriptions?model=openai%2Fwhisper-large-v3 "),
            "{request}"
        );
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("authorization: bearer test-key"),
            "{request}"
        );
        assert!(lower.contains("x-team: maps"), "{request}");
        assert!(lower.contains("content-type: multipart/form-data; boundary=aib-"));
        assert!(request.contains("name=\"model\"\r\n\r\nopenai/whisper-large-v3\r\n"));
        assert!(request.contains("name=\"response_format\"\r\n\r\njson\r\n"));
        assert!(request.contains("name=\"language\"\r\n\r\ntr\r\n"));
        assert!(request.contains(
            "name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF....WAVE\r\n"
        ));
    }

    #[tokio::test]
    async fn a_language_of_the_request_wins_and_none_at_all_sends_none() {
        let (url, seen) = serve(200, r#"{"text":"hello"}"#).await;
        let transcriber = Transcriber::for_test(&url, "whisper-large-v3", Some("tr"));
        transcriber
            .transcribe(b"x", "audio/wav", Some("en"))
            .await
            .unwrap();
        let request = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
        assert!(request.contains("name=\"language\"\r\n\r\nen\r\n"));

        let (url, seen) = serve(200, r#"{"text":"hello"}"#).await;
        let transcriber = Transcriber::for_test(&url, "whisper-large-v3", None);
        transcriber
            .transcribe(b"x", "audio/wav", None)
            .await
            .unwrap();
        let request = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
        assert!(!request.contains("name=\"language\""));
    }

    #[tokio::test]
    async fn a_refusal_says_the_status_and_the_gateway_words() {
        let (url, _) = serve(404, r#"{"error":{"message":"model not found"}}"#).await;
        let transcriber = Transcriber::for_test(&url, "whisper-large-v3", None);
        let error = transcriber
            .transcribe(b"x", "audio/wav", None)
            .await
            .unwrap_err();
        assert!(error.contains("HTTP 404"), "{error}");
        assert!(error.contains("model not found"), "{error}");

        let (url, _) = serve(502, "").await;
        let transcriber = Transcriber::for_test(&url, "Whisper", None);
        let error = transcriber
            .transcribe(b"x", "audio/wav", None)
            .await
            .unwrap_err();
        assert!(error.contains("HTTP 502"), "{error}");
        assert!(error.contains("model ID"), "{error}");
    }

    #[tokio::test]
    async fn an_empty_or_oversized_recording_is_not_sent() {
        let transcriber = Transcriber::for_test("http://127.0.0.1:9/none", "m", None);
        assert!(transcriber
            .transcribe(b"", "audio/wav", None)
            .await
            .is_err());
        let big = vec![0u8; MAX_AUDIO_BYTES + 1];
        assert!(transcriber
            .transcribe(&big, "audio/wav", None)
            .await
            .is_err());
    }
}
