//! The embeddings endpoint of a provider profile: texts in, one vector per text out.
//!
//! The request is the documented OpenAI one (`POST <base>/embeddings` with `model` and `input`),
//! sent to the same host as the profile's chat endpoint with the same credential and the profile's
//! own headers, and to nothing else. A vector is kept as at most [`MAX_DIMS`] numbers of one byte
//! each: the models this is meant for (Qwen3-Embedding, EmbeddingGemma) are trained so that the
//! first numbers of a vector carry most of its meaning, and a project's index stays small.
use crate::native::config::{gateway_words, Profile};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

/// The numbers of a vector that are kept.
pub(crate) const MAX_DIMS: usize = 1024;
/// Changes when the text sent for a query or a piece of a file changes, so an index made with the
/// old text is made again.
const TEXT_VERSION: u32 = 1;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// One request holds a few thousand lines at most; a large model on a busy server still needs time.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_BODY: usize = 64 * 1024 * 1024;
const MAX_ERROR_BODY: usize = 8 * 1024;
/// A request the server could not take right now is sent again this many times.
const RETRIES: u32 = 3;
const RETRY_BASE: Duration = Duration::from_secs(2);

/// What a model wants written before a question and before a piece of a file. Known by the model's
/// family, read from its name: an unknown model gets the text alone, which every model accepts.
fn prefixes(model: &str, purpose: Purpose) -> (&'static str, &'static str) {
    let name = model.to_ascii_lowercase();
    match purpose {
        Purpose::Code if name.contains("qwen") => (
            "Instruct: Given a question about a codebase, retrieve the code that answers it\nQuery: ",
            "",
        ),
        Purpose::Code if name.contains("gemma") => {
            ("task: code retrieval | query: ", "title: none | text: ")
        }
        Purpose::Notes if name.contains("qwen") => (
            "Instruct: Given a developer's message to a coding agent, retrieve the notes and earlier conversations about the same topic\nQuery: ",
            "",
        ),
        Purpose::Notes if name.contains("gemma") => {
            ("task: search result | query: ", "title: none | text: ")
        }
        _ => ("", ""),
    }
}

/// What the texts are for. A model is told differently what to find for a question about code and
/// for a message whose earlier notes or chats are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Code,
    /// Notes of memory and turns of earlier chats, found by a user's message.
    Notes,
}

/// Changes when the text sent for a note, a turn or a message changes.
const NOTES_TEXT_VERSION: u32 = 1;

/// `<base>/embeddings` of a chat endpoint this app knows the shape of.
pub(crate) fn embeddings_url(endpoint: &str) -> Option<String> {
    let base = endpoint
        .strip_suffix("/chat/completions")
        .or_else(|| endpoint.strip_suffix("/messages"))?;
    Some(format!("{base}/embeddings"))
}

/// A vector as the index keeps it: `values[i] * scale` is the number, of a vector of length one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Packed {
    pub(crate) scale: f32,
    pub(crate) values: Vec<i8>,
}

/// The first [`MAX_DIMS`] numbers of a vector, made length one. `None` for a vector that says
/// nothing (empty, all zero, or not a number).
pub(crate) fn unit(vector: &[f32]) -> Option<Vec<f32>> {
    let kept = &vector[..vector.len().min(MAX_DIMS)];
    let length = kept
        .iter()
        .map(|value| f64::from(*value) * f64::from(*value))
        .sum::<f64>()
        .sqrt();
    if kept.is_empty() || !length.is_finite() || length <= 0.0 {
        return None;
    }
    Some(
        kept.iter()
            .map(|value| (f64::from(*value) / length) as f32)
            .collect(),
    )
}

/// One byte a number, scaled by the largest of them so the small ones keep their share of the range.
pub(crate) fn pack(unit: &[f32]) -> Packed {
    let largest = unit
        .iter()
        .fold(0f32, |largest, value| largest.max(value.abs()));
    if largest <= 0.0 {
        return Packed {
            scale: 0.0,
            values: vec![0; unit.len()],
        };
    }
    Packed {
        scale: largest / 127.0,
        values: unit
            .iter()
            .map(|value| (value / largest * 127.0).round().clamp(-127.0, 127.0) as i8)
            .collect(),
    }
}

/// How alike a question and a kept vector are: the cosine, as far as one byte a number tells it.
pub(crate) fn likeness(question: &[f32], scale: f32, values: &[i8]) -> f32 {
    question
        .iter()
        .zip(values)
        .map(|(question, value)| question * f32::from(*value))
        .sum::<f32>()
        * scale
}

pub struct Embedder {
    url: String,
    model: String,
    api_key: String,
    oauth: Option<Arc<crate::native::provider_oauth::ProfileOAuth>>,
    headers: Vec<(String, String)>,
    client: reqwest::Client,
    retry_base: Duration,
}

impl Embedder {
    /// The embedder of a profile that names an embedding model and whose endpoint has an embeddings
    /// URL beside it. A profile without one has no search by meaning, and neither has a simulated one.
    pub fn for_profile(profile: &Profile) -> Option<Self> {
        if profile.simulation.is_some() {
            return None;
        }
        let model = profile.public["embeddingModel"]
            .as_str()
            .map(str::trim)
            .filter(|model| !model.is_empty())?;
        let url = embeddings_url(profile.public["endpoint"].as_str()?)?;
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .ok()?;
        Some(Self {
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
            client,
            retry_base: RETRY_BASE,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(url: &str, model: &str) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self {
            url: url.to_owned(),
            model: model.to_owned(),
            api_key: "test-key".into(),
            oauth: None,
            headers: Vec::new(),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap(),
            retry_base: Duration::from_millis(5),
        }
    }

    pub(crate) fn model(&self) -> &str {
        &self.model
    }

    /// What an index was made with: another URL, model or text shape is another index.
    pub(crate) fn source(&self) -> String {
        format!("{}|{}|{TEXT_VERSION}", self.url, self.model)
    }

    /// The same for the vectors of notes, turns and messages, which are made with other words.
    pub(crate) fn notes_source(&self) -> String {
        format!("{}|{}|notes{NOTES_TEXT_VERSION}", self.url, self.model)
    }

    /// The vectors of pieces of files, in the order given.
    pub(crate) async fn documents(
        &self,
        texts: &[String],
        cancel: &AtomicBool,
    ) -> Result<Vec<Option<Packed>>, String> {
        self.documents_for(texts, Purpose::Code, cancel).await
    }

    /// The vectors of texts of one purpose, in the order given.
    pub(crate) async fn documents_for(
        &self,
        texts: &[String],
        purpose: Purpose,
        cancel: &AtomicBool,
    ) -> Result<Vec<Option<Packed>>, String> {
        let prefix = prefixes(&self.model, purpose).1;
        let input = texts
            .iter()
            .map(|text| format!("{prefix}{text}"))
            .collect::<Vec<_>>();
        Ok(self
            .request(&input, cancel)
            .await?
            .iter()
            .map(|vector| unit(vector).map(|unit| pack(&unit)))
            .collect())
    }

    /// The vector of a question, length one.
    pub(crate) async fn question(
        &self,
        text: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        self.question_for(text, Purpose::Code, cancel).await
    }

    /// The vector of a question of one purpose, length one.
    pub(crate) async fn question_for(
        &self,
        text: &str,
        purpose: Purpose,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        let input = vec![format!("{}{text}", prefixes(&self.model, purpose).0)];
        self.request(&input, cancel)
            .await?
            .first()
            .and_then(|vector| unit(vector))
            .ok_or_else(|| {
                format!(
                    "The embedding model {} answered a vector that says nothing.",
                    self.model
                )
            })
    }

    async fn request(
        &self,
        input: &[String],
        cancel: &AtomicBool,
    ) -> Result<Vec<Vec<f32>>, String> {
        let mut attempt = 0;
        loop {
            let outcome = tokio::select! {
                _ = crate::native::provider::cancelled(cancel) => return Err("Tool cancelled".into()),
                outcome = self.once(input) => outcome,
            };
            match outcome {
                Ok(vectors) => return Ok(vectors),
                Err((_, true)) if attempt < RETRIES => {
                    attempt += 1;
                    tokio::select! {
                        _ = crate::native::provider::cancelled(cancel) => return Err("Tool cancelled".into()),
                        _ = tokio::time::sleep(self.retry_base * 3u32.pow(attempt - 1)) => {}
                    }
                }
                Err((error, _)) => return Err(error),
            }
        }
    }

    /// One request. The flag says whether sending it again may help.
    async fn once(&self, input: &[String]) -> Result<Vec<Vec<f32>>, (String, bool)> {
        let api_key = match &self.oauth {
            Some(oauth) => oauth
                .bearer(None)
                .await
                .map_err(|problem| (problem.message(), false))?,
            None => self.api_key.clone(),
        };
        let mut request = self
            .client
            .post(&self.url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .bearer_auth(&api_key);
        for (name, value) in &self.headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let body = json!({"model": self.model, "input": input}).to_string();
        let mut response = request.body(body).send().await.map_err(|error| {
            let words = if error.is_timeout() {
                "The embedding request timed out."
            } else if error.is_connect() {
                "The embedding request could not reach the provider."
            } else {
                "The embedding request failed."
            };
            (words.to_owned(), true)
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
                "The embedding request for model {} returned HTTP {status}.",
                self.model
            );
            let again = matches!(status, 408 | 425 | 429) || status >= 500;
            return Err((
                match gateway_words(&body, &api_key) {
                    Some(words) => format!("{error} {words}"),
                    None => error,
                },
                again,
            ));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ("The embedding response was interrupted.".to_owned(), true))?
        {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BODY {
                return Err((
                    "The embedding response exceeded the size limit.".to_owned(),
                    false,
                ));
            }
        }
        let parsed: Value = serde_json::from_slice(&body)
            .map_err(|_| ("The embedding response was not JSON.".to_owned(), false))?;
        let Some(entries) = parsed["data"].as_array() else {
            let error = "The embedding response has no data list.";
            return Err((
                match gateway_words(&body, &api_key) {
                    Some(words) if parsed.get("error").is_some() => format!("{error} {words}"),
                    _ => error.to_owned(),
                },
                false,
            ));
        };
        let mut vectors: Vec<Option<Vec<f32>>> = vec![None; input.len()];
        for (position, entry) in entries.iter().enumerate() {
            let index = entry["index"]
                .as_u64()
                .map_or(position, |index| index as usize);
            let Some(numbers) = entry["embedding"].as_array() else {
                continue;
            };
            if let Some(slot) = vectors.get_mut(index) {
                *slot = Some(
                    numbers
                        .iter()
                        .map(|number| number.as_f64().unwrap_or(f64::NAN) as f32)
                        .collect(),
                );
            }
        }
        vectors
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                (
                    format!(
                        "The embedding response holds fewer vectors than the {} texts sent.",
                        input.len()
                    ),
                    false,
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embeddings_url_sits_beside_the_chat_endpoint() {
        assert_eq!(
            embeddings_url("https://gateway.example/v1/chat/completions").unwrap(),
            "https://gateway.example/v1/embeddings"
        );
        assert_eq!(
            embeddings_url("https://gateway.example/v1/messages").unwrap(),
            "https://gateway.example/v1/embeddings"
        );
        assert!(embeddings_url("https://gateway.example/custom").is_none());
    }

    #[test]
    fn a_vector_is_cut_made_length_one_and_kept_a_byte_a_number() {
        let long = (0..2000)
            .map(|index| (index % 7) as f32 - 3.0)
            .collect::<Vec<_>>();
        let unit = unit(&long).unwrap();
        assert_eq!(unit.len(), MAX_DIMS);
        let length = unit.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((length - 1.0).abs() < 1e-4, "{length}");
        let packed = pack(&unit);
        assert_eq!(packed.values.len(), MAX_DIMS);
        assert_eq!(
            packed.values.iter().map(|value| value.abs()).max(),
            Some(127)
        );
        // A vector is as like itself as anything can be, also after it lost most of its bits.
        let own = likeness(&unit, packed.scale, &packed.values);
        assert!((own - 1.0).abs() < 0.01, "{own}");
        let other = super::unit(&long.iter().rev().copied().collect::<Vec<_>>()).unwrap();
        let exact = unit.iter().zip(&other).map(|(a, b)| a * b).sum::<f32>();
        let kept = likeness(&other, packed.scale, &packed.values);
        assert!((exact - kept).abs() < 0.01, "{exact} {kept}");
        assert!(super::unit(&[]).is_none());
        assert!(super::unit(&[0.0, 0.0]).is_none());
        assert!(super::unit(&[f32::NAN, 1.0]).is_none());
    }

    #[test]
    fn a_models_family_decides_what_is_written_before_the_text() {
        let code = |model| prefixes(model, Purpose::Code);
        assert!(code("Qwen3-Embedding-8B").0.starts_with("Instruct: "));
        assert_eq!(code("Qwen3-Embedding-8B").1, "");
        assert_eq!(code("EmbeddingGemma-2").0, "task: code retrieval | query: ");
        assert_eq!(code("EmbeddingGemma-2").1, "title: none | text: ");
        assert_eq!(code("text-embedding-3-small"), ("", ""));
        // Notes and chats are found by a message, not by a question about code.
        let notes = |model| prefixes(model, Purpose::Notes);
        assert!(notes("Qwen3-Embedding-8B").0.contains("notes"));
        assert_eq!(notes("EmbeddingGemma-2").0, "task: search result | query: ");
        assert_eq!(notes("EmbeddingGemma-2").1, "title: none | text: ");
        assert_eq!(notes("text-embedding-3-small"), ("", ""));
    }

    #[test]
    fn notes_vectors_have_a_source_of_their_own() {
        let embedder = Embedder::for_test("http://127.0.0.1:9/v1/embeddings", "EmbeddingGemma-2");
        assert_ne!(embedder.source(), embedder.notes_source());
        assert!(embedder.notes_source().ends_with("|notes1"));
    }
}
