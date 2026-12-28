//! Global, write-only native provider profiles. Projects cannot override any of them.
//!
//! `native-provider.json` holds a list of named profiles and the active one. A file from an older
//! release holds one flat profile; it loads as a single profile named after its endpoint's host and
//! is only rewritten when the user saves. Fields this version does not know are kept as they are on
//! disk and are never sent to the webview.
use crate::credential_store::{CredentialStore, CredentialStoreKind};
use crate::Paths;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The protocols this app implements. A model ID never selects one.
pub const PROTOCOLS: [&str; 2] = ["openai_chat_completions", "anthropic_messages"];
/// The id the single profile of an older file keeps, so a chat's saved choice stays valid.
const LEGACY_ID: &str = "default";
const MAX_PROFILES: usize = 20;
const MAX_MODELS: usize = 500;
const MAX_MODELS_BODY: usize = 1024 * 1024;
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
/// The secret-store target of one profile's key: app-owned, never a path.
const CREDENTIAL_PREFIX: &str = "ai-bridge/native-provider/";
/// The fields a patch may set on one profile. Anything else is ignored, never deleted.
const FIELDS: [&str; 22] = [
    "name",
    "protocol",
    "endpoint",
    "model",
    "credentialSource",
    "environmentVariable",
    "apiKey",
    "requestBudget",
    "contextWindow",
    "compactAt",
    "imageInput",
    "commandEnv",
    "reasoningEffort",
    "headers",
    "extraBody",
    "sideModel",
    "summariesUseSideModel",
    "promptCacheKey",
    "embeddingModel",
    "transcriptionModel",
    "transcriptionLanguage",
    "oauth",
];
/// Fields whose null means "not set": the file simply does not hold them then.
const CLEARABLE_FIELDS: [&str; 9] = [
    "reasoningEffort",
    "headers",
    "extraBody",
    "sideModel",
    "summariesUseSideModel",
    "promptCacheKey",
    "embeddingModel",
    "transcriptionModel",
    "transcriptionLanguage",
];
/// A save that touches one of these may change what the gateway answers, so its list is asked again.
const DISCOVERY_FIELDS: [&str; 7] = [
    "protocol",
    "endpoint",
    "credentialSource",
    "environmentVariable",
    "apiKey",
    "headers",
    "oauth",
];
/// The model a new profile starts with and the list offers when the gateway cannot say is the
/// organization's ([`crate::organization::model`]), empty without one, where the user picks one; its
/// side model ([`crate::organization::side_model`]) is the cheaper sibling on the same gateway, for
/// titles, commit messages and other small requests. The gateway a new profile starts on is the
/// organization's too ([`crate::organization::gateway`]), so a new install there needs only a key;
/// without one the setup starts at the endpoint. All of them are visible in their fields and always
/// editable. These are the unit tests' values.
#[cfg(test)]
pub const DEFAULT_MODEL: &str = crate::organization::MODEL;
#[cfg(test)]
pub const DEFAULT_SIDE_MODEL: &str = crate::organization::SIDE_MODEL;
#[cfg(test)]
pub const DEFAULT_ENDPOINT: &str = crate::organization::GATEWAY;
/// The models a new profile starts with for `search_code` and for the composer's microphone, on
/// that gateway, and the language spoken into it. Each can be cleared like any other.
const DEFAULT_EMBEDDING_MODEL: &str = "EmbeddingGemma-2";
const DEFAULT_TRANSCRIPTION_MODEL: &str = "Whisper-Large-v3";
const DEFAULT_TRANSCRIPTION_LANGUAGE: &str = "tr";
/// Where the automatic summary starts at the latest when a profile names no `compactAt`. A model
/// reads a long history worse long before its window is full, and every request carries all of it,
/// so a 1M window must not mean 750k tokens a request.
pub const DEFAULT_COMPACT_AT: i64 = 200_000;
/// The working budgets a profile may name.
const COMPACT_AT_RANGE: std::ops::RangeInclusive<u64> = 16_000..=2_000_000;
/// What `reasoning_effort` may be set to; unset means the provider's own default.
const REASONING_EFFORTS: [&str; 3] = ["low", "high", "max"];
/// The bound of each of `headers` and `extraBody`, as serialized JSON.
const MAX_REQUEST_OPTION_BYTES: usize = 16 * 1024;
/// Headers the app sends itself. The key lives in the credential store, so it never gets a way into
/// the provider file through a custom header.
const REFUSED_HEADERS: [&str; 5] = [
    "authorization",
    "x-api-key",
    "cookie",
    "content-type",
    "host",
];
/// The parts of a request body that are the app's to send.
const RESERVED_BODY_KEYS: [&str; 4] = ["messages", "tools", "model", "stream"];
/// A number above this in a model list is not a token limit.
const MAX_REPORTED_TOKENS: i64 = 100_000_000;
/// How much of a gateway's failure reaches the user, and how much of its error body is read for it.
const MAX_GATEWAY_WORDS: usize = 500;
const MAX_ERROR_BODY: usize = 8 * 1024;
/// Where a model list may state a context window, across the layouts gateways use.
const WINDOW_POINTERS: [&str; 8] = [
    "/context_length",
    "/context_window",
    "/max_context_length",
    "/max_model_len",
    "/max_input_tokens",
    "/input_token_limit",
    "/top_provider/context_length",
    "/limits/context",
];
/// Where a model list may state an output limit.
const OUTPUT_POINTERS: [&str; 4] = [
    "/max_output_tokens",
    "/max_tokens",
    "/top_provider/max_completion_tokens",
    "/output_token_limit",
];
/// Where a model list may list the kinds of input a model takes.
const MODALITY_POINTERS: [&str; 3] = [
    "/modalities",
    "/input_modalities",
    "/architecture/input_modalities",
];
/// Where a model list may say outright whether a model takes images.
const VISION_POINTERS: [&str; 2] = ["/supports_vision", "/capabilities/vision"];

/// What a gateway's model list says about one model. An unknown layout says nothing; nothing here is
/// ever written to disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelCapabilities {
    pub context_window: Option<i64>,
    pub max_output: Option<i64>,
    pub image_input: Option<bool>,
    pub reasoning: Option<bool>,
}

/// The limits a turn's budget takes beyond the user's own setting, which it holds already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelLimits {
    pub context_window: Option<i64>,
    pub max_output: Option<i64>,
}

/// One answer of a gateway's model list.
struct DiscoveredModels {
    ids: Vec<String>,
    capabilities: HashMap<String, ModelCapabilities>,
}

pub struct ProviderConfig {
    path: PathBuf,
    gate: Mutex<()>,
    /// The host's secret store, when it has one. Absent means every key lives in the provider file.
    credential_store: Mutex<Option<Arc<dyn CredentialStore>>>,
    /// Discovered models per profile, valid only for the exact endpoint and protocol they were
    /// listed from. Never written to disk and never read from a project.
    models: Mutex<HashMap<String, (String, DiscoveredModels)>>,
    /// The endpoint and protocol a turn has already asked about, per profile, so a gateway without
    /// a list is asked once and not on every turn. Settings' Refresh is the user's own ask.
    asked: Mutex<HashMap<String, String>>,
    /// In memory only, set by `ai-bridge-agent-tools run --simulate` and the tests.
    simulation: Mutex<Option<Arc<super::simulate::Simulation>>>,
    /// The tokens of the profiles that sign in.
    pub sign_in: Arc<super::provider_oauth::ProviderSignIn>,
    /// The integration fixtures answer chat requests only, so a turn asks just where a test says so.
    #[cfg(test)]
    pub(crate) ask_on_turn: std::sync::atomic::AtomicBool,
}

pub struct Profile {
    pub id: String,
    pub public: Value,
    pub api_key: String,
    /// Set only by `Simulation::profile`, never from a file.
    pub simulation: Option<Arc<super::simulate::Simulation>>,
    /// A profile that signs in: each request asks here for the current token, because a turn may outlive
    /// many of them. `api_key` is empty then.
    pub oauth: Option<Arc<super::provider_oauth::ProfileOAuth>>,
}

impl Profile {
    /// The profile as a journal records it: without the custom header values, which belong to this
    /// file and to the requests alone.
    pub fn journaled(&self) -> Value {
        let mut public = self.public.clone();
        if let Some(object) = public.as_object_mut() {
            object.remove("headers");
        }
        public
    }
    fn with_model(&self, model: &Value) -> Profile {
        let mut public = self.public.clone();
        public["model"] = model.clone();
        Profile {
            id: self.id.clone(),
            public,
            api_key: self.api_key.clone(),
            simulation: self.simulation.clone(),
            oauth: self.oauth.clone(),
        }
    }
    /// The same provider with the model an agent file names, for the requests of a child that runs
    /// as that agent. Everything else, the credential included, is the chat's.
    pub fn for_agent_model(&self, model: &str) -> Profile {
        self.with_model(&json!(model))
    }
    /// The profile a small side request goes through: its side model when it has one, else itself. A
    /// chat's own choice of model does not reach this far.
    pub fn for_side_request(&self) -> Profile {
        match self.public.get("sideModel").filter(|side| side.is_string()) {
            Some(side) => self.with_model(side),
            None => self.with_model(&self.public["model"]),
        }
    }
    /// The same, for a summary: only when the user asked for that, because the chat's own model can read
    /// most of a summary request from its cache and a side model cannot.
    pub fn for_summaries(&self) -> Option<Profile> {
        let side = self
            .public
            .get("sideModel")
            .filter(|side| side.is_string())?;
        (self.public["summariesUseSideModel"] == true).then(|| self.with_model(side))
    }
    /// Whether a side request goes to another model than the chat's.
    pub fn has_side_model(&self) -> bool {
        self.public.get("sideModel").is_some_and(Value::is_string)
    }
}

/// A model the organization names, or none.
fn named(model: &str) -> Option<&str> {
    (!model.is_empty()).then_some(model)
}

/// A new profile has no `requestBudget`: a turn has had no request limit since 2026-11-02, and a
/// number in the user's provider file read as one. A value an older release stored stays where it
/// is, is still checked when it is changed, and limits nothing.
///
/// Nor does it name a `contextWindow`: that field is the user's own number (`contextWindowSource`
/// `user`) and would outrank the gateway's for every model the profile is moved to. The window of
/// the organization's model is known ([`crate::organization::window_of`]) when nothing names one.
///
/// Nor a `reasoningEffort`: a new profile asked for `high` until 0.98, and a thinking model then
/// thought for seconds before the shortest answer. The model's own default is the start now.
fn empty_profile(id: &str, name: &str) -> Value {
    let mut profile = json!({"id":id,"name":name,"protocol":"openai_chat_completions","endpoint":crate::organization::gateway(),"model":crate::organization::model(),"embeddingModel":DEFAULT_EMBEDDING_MODEL,"transcriptionModel":DEFAULT_TRANSCRIPTION_MODEL,"transcriptionLanguage":DEFAULT_TRANSCRIPTION_LANGUAGE,"credentialSource":"stored","imageInput":true,"commandEnv":[]});
    if let Some(side) = named(&crate::organization::side_model()) {
        profile["sideModel"] = json!(side);
    }
    profile
}

/// Puts a profile without an endpoint on `gateway`, and names the models it names none of.
fn start_on(profile: &mut Value, gateway: &str, model: &str, side_model: &str) -> bool {
    if gateway.is_empty() {
        return false;
    }
    profile["endpoint"] = json!(gateway);
    if profile["model"].as_str().unwrap_or("").is_empty() {
        profile["model"] = json!(model);
        if let Some(side) = named(side_model).filter(|_| profile["sideModel"].is_null()) {
            profile["sideModel"] = json!(side);
        }
    }
    true
}

/// A positive token count from a number or a numeric string, in the range a limit can be.
fn token_limit(value: &Value) -> Option<i64> {
    let number = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (number.fract() == 0.0 && number >= 1.0 && number <= MAX_REPORTED_TOKENS as f64)
        .then_some(number as i64)
}

/// Whether a listing of input kinds names images: a plain list, or one under `input`.
fn lists_images(value: &Value) -> Option<bool> {
    match value {
        Value::Array(kinds) => Some(kinds.iter().any(|kind| {
            kind.as_str()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("image"))
        })),
        Value::Object(object) => object.get("input").and_then(lists_images),
        _ => None,
    }
}

/// What one entry of a model list says about its model. Unknown layouts simply yield nothing.
fn capabilities_of(entry: &Value) -> ModelCapabilities {
    let limit = |pointers: &[&str]| {
        pointers
            .iter()
            .find_map(|pointer| entry.pointer(pointer).and_then(token_limit))
    };
    let flag = |pointers: &[&str]| {
        pointers
            .iter()
            .find_map(|pointer| entry.pointer(pointer).and_then(Value::as_bool))
    };
    ModelCapabilities {
        context_window: limit(&WINDOW_POINTERS),
        max_output: limit(&OUTPUT_POINTERS),
        image_input: MODALITY_POINTERS
            .iter()
            .find_map(|pointer| entry.pointer(pointer).and_then(lists_images))
            .or_else(|| flag(&VISION_POINTERS)),
        reasoning: flag(&["/supports_reasoning"]),
    }
}

/// The window a profile uses and where it comes from: the user, else the gateway, else the default
/// for the organization's model. Nothing at all is an unknown window.
fn effective_window(profile: &Value, known: &ModelCapabilities) -> Option<(i64, &'static str)> {
    profile["contextWindow"]
        .as_i64()
        .map(|window| (window, "user"))
        .or_else(|| known.context_window.map(|window| (window, "gateway")))
        .or_else(|| {
            crate::organization::window_of(profile["model"].as_str().unwrap_or(""))
                .map(|window| (window, "default"))
        })
}

/// The gateway's own words about a failed listing: one line, bounded, and never the key. An HTML
/// error page says nothing a user can act on.
pub(crate) fn gateway_words(body: &[u8], api_key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let parsed = serde_json::from_str::<Value>(&text).ok();
    let message = parsed
        .as_ref()
        .and_then(|body| {
            ["/error/message", "/error", "/message", "/detail", "/msg"]
                .iter()
                .find_map(|pointer| {
                    body.pointer(pointer)
                        .and_then(Value::as_str)
                        .filter(|text| !text.trim().is_empty())
                })
        })
        .unwrap_or(&text)
        .trim();
    if message.is_empty() || message.starts_with('<') {
        return None;
    }
    let mut line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if !api_key.is_empty() {
        line = line.replace(api_key, "[redacted]");
    }
    Some(line.chars().take(MAX_GATEWAY_WORDS).collect())
}

/// `reasoningEffort`, `headers`, `extraBody`, `sideModel`, `embeddingModel`, the speech-to-text fields and the switches. A hand-edited file that fails
/// here is repaired from the same fields, since a patch is applied before the profile is checked.
fn validate_request_options(profile: &Value) -> Result<(), String> {
    let set = |field: &str| profile.get(field).filter(|value| !value.is_null());
    if let Some(effort) = set("reasoningEffort") {
        if !effort
            .as_str()
            .is_some_and(|effort| REASONING_EFFORTS.contains(&effort))
        {
            return Err("Reasoning effort must be low, high or max, or unset.".into());
        }
    }
    if let Some(headers) = set("headers") {
        let names = headers
            .as_object()
            .ok_or("Request headers must be a JSON object.")?;
        if headers.to_string().len() > MAX_REQUEST_OPTION_BYTES {
            return Err("Request headers may hold at most 16 KiB.".into());
        }
        let mut seen = std::collections::HashSet::new();
        for (name, value) in names {
            let parsed = reqwest::header::HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| format!("\"{name}\" is not a valid header name."))?;
            if REFUSED_HEADERS.contains(&parsed.as_str()) {
                return Err(format!(
                    "The {} header cannot be set here: the app sends it, and the API key belongs in its own field.",
                    parsed.as_str()
                ));
            }
            if !seen.insert(parsed.as_str().to_owned()) {
                return Err(format!("The {} header is listed twice.", parsed.as_str()));
            }
            if value
                .as_str()
                .is_none_or(|value| reqwest::header::HeaderValue::from_str(value).is_err())
            {
                return Err(format!(
                    "The value of {} must be plain text on one line.",
                    parsed.as_str()
                ));
            }
        }
    }
    if let Some(extra) = set("extraBody") {
        let keys = extra
            .as_object()
            .ok_or("The extra request body must be a JSON object.")?;
        if extra.to_string().len() > MAX_REQUEST_OPTION_BYTES {
            return Err("The extra request body may hold at most 16 KiB.".into());
        }
        if let Some(key) = RESERVED_BODY_KEYS
            .iter()
            .find(|key| keys.contains_key(**key))
        {
            return Err(format!(
                "The extra request body cannot set {key}: the app sends it."
            ));
        }
    }
    if let Some(side) = set("sideModel") {
        if !side
            .as_str()
            .is_some_and(|side| !side.trim().is_empty() && side.len() <= 256)
        {
            return Err(
                "Enter the provider's exact model ID for the side model, or clear it.".into(),
            );
        }
    }
    // The model `search_code` indexes a project with. Unset means the tool is not offered.
    if let Some(embedding) = set("embeddingModel") {
        if !embedding
            .as_str()
            .is_some_and(|model| !model.trim().is_empty() && model.len() <= 256)
        {
            return Err(
                "Enter the provider's exact model ID for the embedding model, or clear it.".into(),
            );
        }
    }
    // The model the composer's microphone sends speech to. Unset means there is no microphone.
    if let Some(transcription) = set("transcriptionModel") {
        if !transcription
            .as_str()
            .is_some_and(|model| !model.trim().is_empty() && model.len() <= 256)
        {
            return Err(
                "Enter the provider's exact model ID for the speech-to-text model, or clear it."
                    .into(),
            );
        }
    }
    // The language spoken into the microphone, as an ISO 639-1 code. Unset means the model hears it.
    if let Some(language) = set("transcriptionLanguage") {
        if !language.as_str().is_some_and(|code| {
            (2..=3).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_lowercase())
        }) {
            return Err(
                "The spoken language must be a language code such as tr or en, or unset.".into(),
            );
        }
    }
    for (field, name) in [
        ("summariesUseSideModel", "Summaries by the side model"),
        ("promptCacheKey", "The per-chat cache key"),
    ] {
        if set(field).is_some_and(|value| !value.is_boolean()) {
            return Err(format!("{name} must be a boolean."));
        }
    }
    Ok(())
}

/// Written next to `imageInput` when the user saves that switch. Earlier releases wrote
/// `imageInput:false` into every new profile, so only a saved choice can turn images off.
const IMAGE_INPUT_CHOSEN: &str = "imageInputChosen";

/// The working budget of a profile: its `compactAt`, else [`DEFAULT_COMPACT_AT`]. A stored value
/// out of range is the default too, never a refusal at turn time.
pub fn working_budget(profile: &Value) -> i64 {
    profile["compactAt"]
        .as_u64()
        .filter(|value| COMPACT_AT_RANGE.contains(value))
        .map_or(DEFAULT_COMPACT_AT, |value| value as i64)
}

fn image_input(profile: &Value) -> bool {
    profile.get(IMAGE_INPUT_CHOSEN).and_then(Value::as_bool) != Some(true)
        || profile.get("imageInput").and_then(Value::as_bool) == Some(true)
}

/// A fresh install: the same defaults one profile had before profiles were named.
fn default_file() -> Value {
    json!({"schemaVersion":2,"activeProfileId":LEGACY_ID,"profiles":[empty_profile(LEGACY_ID, "Default")]})
}

/// The name an older flat profile takes: its endpoint's host, or a plain default.
fn legacy_name(profile: &Value) -> String {
    profile["endpoint"]
        .as_str()
        .and_then(|endpoint| url::Url::parse(endpoint).ok())
        .and_then(|url| url.host_str().map(str::to_owned))
        .filter(|host| !host.is_empty())
        .map(|host| host.chars().take(64).collect())
        .unwrap_or_else(|| "Default".into())
}

/// Accepts both stored shapes. A new shape is returned with one profile guaranteed to be active; a
/// flat one becomes a one-profile list whose unknown fields stay inside that profile.
fn normalise(mut value: Value) -> Result<Value, String> {
    if !value.is_object() {
        return Err("Native provider profile is not an object; it was preserved.".into());
    }
    if !value["profiles"].is_array() {
        let mut profile = value.as_object().cloned().unwrap_or_default();
        profile.insert("id".into(), json!(LEGACY_ID));
        let name = legacy_name(&Value::Object(profile.clone()));
        profile.entry("name").or_insert(json!(name));
        value = json!({"schemaVersion":2,"profiles":[Value::Object(profile)]});
    }
    let Some(profiles) = value["profiles"].as_array_mut() else {
        return Err("Native provider profiles are not a list; they were preserved.".into());
    };
    if profiles.is_empty() {
        profiles.push(empty_profile(LEGACY_ID, "Default"));
    }
    if profiles.len() > MAX_PROFILES {
        return Err(format!(
            "At most {MAX_PROFILES} provider profiles are allowed."
        ));
    }
    for (index, profile) in profiles.iter_mut().enumerate() {
        let Some(object) = profile.as_object_mut() else {
            return Err("Native provider profile is not an object; it was preserved.".into());
        };
        object
            .entry("id")
            .or_insert_with(|| json!(format!("profile-{index}")));
        object
            .entry("name")
            .or_insert_with(|| json!(format!("Profile {}", index + 1)));
    }
    // An id is the handle a chat's saved choice points at, so a broken one is an error, never a
    // crash: a non-string, an empty or a repeated id would make that choice ambiguous.
    let mut ids: Vec<String> = Vec::new();
    for profile in value["profiles"].as_array().unwrap().iter() {
        let id = profile["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("A native provider profile has no valid id; it was preserved.")?;
        if ids.iter().any(|known| known == id) {
            return Err("Two native provider profiles share an id; they were preserved.".into());
        }
        ids.push(id.to_owned());
    }
    let active = value["activeProfileId"]
        .as_str()
        .filter(|id| ids.iter().any(|candidate| candidate == id))
        .map(str::to_owned)
        .or_else(|| ids.first().cloned())
        .ok_or("Native provider profile is empty; it was preserved.")?;
    value["activeProfileId"] = json!(active);
    Ok(value)
}

pub fn validate(profile: &Value) -> Result<(), String> {
    validate_profile(profile, true)
}
/// The Messages API URL is part of what an anthropic_messages profile *is*.
fn check_messages_endpoint(profile: &Value) -> Result<(), String> {
    let endpoint = profile["endpoint"].as_str().unwrap_or("");
    if profile["protocol"] == "anthropic_messages" && !endpoint.ends_with("/messages") {
        return Err(
            "An anthropic_messages endpoint must be the Messages API URL ending in /messages."
                .into(),
        );
    }
    Ok(())
}
/// The same provider's URL for the other protocol, when the endpoint ends in a path this app
/// knows. An empty or custom URL has nothing to swap and stays as the user wrote it.
fn endpoint_for_protocol(endpoint: &str, protocol: &str) -> Option<String> {
    match protocol {
        "anthropic_messages" => endpoint
            .strip_suffix("/chat/completions")
            .map(|base| format!("{base}/messages")),
        "openai_chat_completions" => endpoint
            .strip_suffix("/messages")
            .map(|base| format!("{base}/chat/completions")),
        _ => None,
    }
}
fn validate_profile(profile: &Value, require_complete: bool) -> Result<(), String> {
    if !PROTOCOLS.contains(&profile["protocol"].as_str().unwrap_or("")) {
        return Err("Choose the openai_chat_completions or anthropic_messages protocol.".into());
    }
    if let Some(name) = profile.get("name") {
        if !name
            .as_str()
            .is_some_and(|name| !name.trim().is_empty() && name.chars().count() <= 64)
        {
            return Err("A profile name must contain 1–64 characters.".into());
        }
    }
    let endpoint = profile["endpoint"].as_str().unwrap_or("");
    if require_complete || !endpoint.is_empty() {
        let url = url::Url::parse(endpoint).map_err(|_| "Enter an exact endpoint URL.")?;
        let loopback = url.host_str().is_some_and(|h| {
            h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
        });
        if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(
                "Use HTTPS (or loopback HTTP), without URL credentials, query or fragment.".into(),
            );
        }
        if endpoint.len() > 2048 {
            return Err("The endpoint URL is too long.".into());
        }
    }
    // A draft may hold a protocol its endpoint does not name yet: the user picks the protocol
    // first and the URL second. It cannot be used until it does.
    if require_complete {
        check_messages_endpoint(profile)?;
    }
    if profile["model"]
        .as_str()
        .is_none_or(|m| (require_complete && m.trim().is_empty()) || m.len() > 256)
    {
        return Err("Enter the provider's exact model ID.".into());
    }
    if let Some(budget) = profile.get("requestBudget") {
        if !budget
            .as_u64()
            .is_some_and(|value| (1..=300).contains(&value))
        {
            return Err("The model-request budget must be between 1 and 300.".into());
        }
    }
    if let Some(window) = profile.get("contextWindow") {
        if !window.is_null()
            && !window
                .as_u64()
                .is_some_and(|value| (1..=2_000_000).contains(&value))
        {
            return Err("The context window must be between 1 and 2000000 tokens.".into());
        }
    }
    if let Some(at) = profile.get("compactAt") {
        if !at.is_null()
            && !at
                .as_u64()
                .is_some_and(|value| COMPACT_AT_RANGE.contains(&value))
        {
            return Err("The working budget must be between 16000 and 2000000 tokens.".into());
        }
    }
    if let Some(image_input) = profile.get("imageInput") {
        if !image_input.is_boolean() {
            return Err("Image input must be a boolean.".into());
        }
    }
    validate_request_options(profile)?;
    if let Some(command_env) = profile.get("commandEnv") {
        let names = command_env
            .as_array()
            .ok_or("Command environment must be a list of variable names.")?;
        if names.len() > 32 {
            return Err("At most 32 command environment variables are allowed.".into());
        }
        let mut seen = std::collections::HashSet::new();
        for name in names {
            let name = name
                .as_str()
                .filter(|name| {
                    !name.is_empty()
                        && name.len() <= 128
                        && name
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                })
                .ok_or("Command environment names must use letters, digits and underscores.")?;
            if !seen.insert(name.to_ascii_uppercase()) {
                return Err("Command environment names must be unique.".into());
            }
        }
    }
    match profile["credentialSource"].as_str() {
        Some("stored") => {}
        Some("environment") => {
            let name = profile["environmentVariable"].as_str().unwrap_or("");
            if (require_complete && name.is_empty())
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                return Err("Enter an environment variable name.".into());
            }
        }
        Some("oauth") => {}
        _ => return Err("Unknown credential source.".into()),
    }
    super::provider_oauth::validate(profile, require_complete)
}

/// Where a profile's credential really is, so the UI says the truth: a code the webview translates,
/// and whether one resolves at all. The four cases are the Windows Credential Manager, a file only
/// the user can read (0600), a file in the user's profile (the old Windows field), and an
/// environment variable; `unknown` is a store that could not be read.
fn credential_location(
    profile: &Value,
    store: Option<&str>,
    store_error: bool,
) -> (&'static str, bool) {
    if profile["credentialSource"] == "environment" {
        let has = profile["environmentVariable"]
            .as_str()
            .and_then(|name| std::env::var(name).ok())
            .is_some_and(|value| !value.is_empty());
        return ("environment", has);
    }
    if store.is_some() {
        return ("windows_credential_manager", true);
    }
    let file = profile["apiKey"]
        .as_str()
        .is_some_and(|key| !key.is_empty());
    let file_location = if cfg!(windows) {
        "file_profile"
    } else {
        "file_private"
    };
    match (file, store_error) {
        (true, _) => (file_location, true),
        (false, true) => ("unknown", false),
        (false, false) => ("none", false),
    }
}

fn models_url(endpoint: &str) -> Option<String> {
    let base = endpoint
        .strip_suffix("/chat/completions")
        .or_else(|| endpoint.strip_suffix("/messages"))?;
    Some(format!("{base}/models"))
}

impl ProviderConfig {
    pub fn new(paths: &Paths) -> Self {
        Self {
            path: paths.data_dir().join("native-provider.json"),
            gate: Mutex::new(()),
            credential_store: Mutex::new(None),
            models: Mutex::new(HashMap::new()),
            asked: Mutex::new(HashMap::new()),
            simulation: Mutex::new(None),
            sign_in: Arc::new(super::provider_oauth::ProviderSignIn::new(paths)),
            #[cfg(test)]
            ask_on_turn: std::sync::atomic::AtomicBool::new(false),
        }
    }
    /// The host decides where a key can live; the core never guesses a platform.
    pub fn set_credential_store(&self, store: Arc<dyn CredentialStore>) {
        self.sign_in.set_credential_store(store.clone());
        *lock(&self.credential_store) = Some(store);
    }
    /// From here on every request of this runtime is answered by the script. Nothing is written.
    pub fn set_simulation(&self, simulation: Arc<super::simulate::Simulation>) {
        *lock(&self.simulation) = Some(simulation);
    }
    pub fn simulation(&self) -> Option<Arc<super::simulate::Simulation>> {
        lock(&self.simulation).clone()
    }
    fn store(&self) -> Option<Arc<dyn CredentialStore>> {
        lock(&self.credential_store).clone()
    }
    fn store_is_windows(&self) -> bool {
        self.store()
            .is_some_and(|store| store.kind() == CredentialStoreKind::WindowsCredentialManager)
    }
    /// The store target of one profile. A hand-edited id can hold anything, so a name Windows
    /// would reject (or that is not a usable key) is refused here, before any store call.
    fn credential_name(id: &str) -> Result<String, String> {
        if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
            return Err(
                "This provider profile has no usable id for the credential store.".to_owned(),
            );
        }
        Ok(format!("{CREDENTIAL_PREFIX}{id}"))
    }
    /// The key in the host's secret store for one profile. Only a real store is consulted; a
    /// host without one keeps the key in the file instead.
    fn stored_secret(&self, id: &str) -> Result<Option<String>, String> {
        let name = Self::credential_name(id)?;
        match self.store().filter(|_| self.store_is_windows()) {
            Some(store) => store
                .get(&name)
                .map(|key| key.filter(|key| !key.is_empty())),
            None => Ok(None),
        }
    }
    fn delete_stored_secret(&self, id: &str) -> Result<(), String> {
        let name = Self::credential_name(id)?;
        match self.store().filter(|_| self.store_is_windows()) {
            Some(store) => store.delete(&name),
            None => Ok(()),
        }
    }
    fn read(&self) -> Result<Value, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
                    "Native provider profile is unreadable; it was preserved.".to_owned()
                })?;
                normalise(value)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(default_file()),
            Err(_) => Err("Could not read native provider profile.".into()),
        }
    }
    fn write(&self, value: &Value) -> Result<(), String> {
        std::fs::create_dir_all(self.path.parent().unwrap())
            .map_err(|_| "Could not save native provider profile.")?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            file.write_all(value.to_string().as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temp, &self.path)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(temp);
            return Err("Could not save native provider profile.".into());
        }
        Ok(())
    }
    /// One profile's public view: only the fields this app understands, and never the stored
    /// credential — where it lives and whether one resolves, but not the key. A field a newer
    /// version wrote stays on disk and is never rendered, journaled or sent to the webview.
    fn public_profile(&self, profile: &Value) -> Value {
        let id = profile["id"].as_str().unwrap_or("");
        let uses_store = !matches!(
            profile["credentialSource"].as_str(),
            Some("environment" | "oauth")
        );
        let stored = if uses_store && !id.is_empty() {
            self.stored_secret(id)
        } else {
            Ok(None)
        };
        let store_error = stored.is_err();
        let stored = stored.ok().flatten();
        let (location, has) = if profile["credentialSource"] == "oauth" {
            ("oauth", self.sign_in.signed_in(id, profile))
        } else {
            credential_location(profile, stored.as_deref(), store_error)
        };
        let mut public = json!({
            "id": profile["id"],
            "name": profile["name"],
            "protocol": profile["protocol"],
            "endpoint": profile["endpoint"],
            "model": profile["model"],
            "credentialSource": profile["credentialSource"],
            "hasApiKey": has,
            "credentialLocation": location,
            "canMoveKeyToStore": uses_store
                && self.store_is_windows()
                && stored.is_none()
                && profile["apiKey"].as_str().is_some_and(|key| !key.is_empty()),
            // What the file holds, or null: no number is made up for a limit that does not exist.
            "requestBudget": profile.get("requestBudget").and_then(Value::as_u64),
            "imageInput": image_input(profile),
            "commandEnv": profile.get("commandEnv").and_then(Value::as_array).cloned().unwrap_or_default(),
        });
        if let Some(variable) = profile.get("environmentVariable") {
            public["environmentVariable"] = variable.clone();
        }
        if let Some(window) = profile.get("contextWindow") {
            public["contextWindow"] = window.clone();
        }
        if let Some(at) = profile.get("compactAt") {
            public["compactAt"] = at.clone();
        }
        public["effectiveCompactAt"] = json!(working_budget(profile));
        // The issuer's public details. The tokens are in the sign-in store and never come here.
        if let Some(oauth) = profile.get("oauth").filter(|oauth| oauth.is_object()) {
            public["oauth"] = oauth.clone();
        }
        for field in CLEARABLE_FIELDS {
            if let Some(value) = profile.get(field).filter(|value| !value.is_null()) {
                public[field] = value.clone();
            }
        }
        let known = self.known_capabilities(id, profile);
        if let Some((window, source)) = effective_window(profile, &known) {
            public["effectiveContextWindow"] = json!(window);
            public["contextWindowSource"] = json!(source);
        }
        if known != ModelCapabilities::default() {
            public["modelCapabilities"] = json!({
                "contextWindow": known.context_window,
                "maxOutputTokens": known.max_output,
                "imageInput": known.image_input,
                "reasoning": known.reasoning,
            });
        }
        public
    }

    /// The credential one request uses: the store first, then the old field in the file, so a key
    /// that was already there keeps working without any migration — even when the store cannot be
    /// read. Only when neither holds a key is the store's error the answer.
    fn credential(&self, profile: &Value) -> Result<String, String> {
        // Asked for at each request, through `Profile::oauth`.
        if profile["credentialSource"] == "oauth" {
            return Ok(String::new());
        }
        let key = if profile["credentialSource"] == "environment" {
            let name = profile["environmentVariable"]
                .as_str()
                .ok_or("Enter an environment variable name.")?;
            std::env::var(name).unwrap_or_default()
        } else {
            let file_key = profile["apiKey"]
                .as_str()
                .filter(|key| !key.is_empty())
                .map(str::to_owned);
            match self.stored_secret(profile["id"].as_str().unwrap_or("")) {
                Ok(Some(key)) => key,
                Ok(None) => file_key.unwrap_or_default(),
                Err(error) => file_key.ok_or(error)?,
            }
        };
        if key.is_empty() {
            return Err("Configure a native provider API key in Settings.".into());
        }
        if key.len() > 16384 || key.contains(['\r', '\n']) {
            return Err("Invalid native provider credential.".into());
        }
        Ok(key)
    }
    fn public(&self, value: Value) -> Value {
        // Built from the keys this version knows: a field a newer version wrote stays on disk and
        // is never rendered, journaled or sent to the webview. The credential is never among them.
        let active = value["activeProfileId"].as_str().unwrap_or("").to_owned();
        let profiles = value["profiles"]
            .as_array()
            .map(|profiles| {
                profiles
                    .iter()
                    .map(|profile| self.public_profile(profile))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let selected = profiles
            .iter()
            .find(|profile| profile["id"] == json!(active))
            .cloned()
            // An empty file answers as one shaped profile, so the mirror below never carries a
            // half-populated view (missing `hasApiKey`, location or move flag).
            .unwrap_or_else(|| self.public_profile(&empty_profile("", "")));
        let schema_version = value
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .unwrap_or(2);
        let mut public = json!({
            "schemaVersion": schema_version,
            "activeProfileId": active,
            "profiles": profiles,
            // The endpoint a new profile starts on, so the first-run setup can tell that address,
            // which nobody typed, from a setup the user began.
            "defaultEndpoint": crate::organization::gateway(),
        });
        // The active profile is also mirrored at the top level: it is the selection a new chat
        // starts from, and older callers read it there. The values are the selected entry of
        // `profiles` itself, so the two can never disagree.
        for field in FIELDS {
            if let Some(field_value) = selected.get(field) {
                public[field] = field_value.clone();
            }
        }
        public["id"] = selected["id"].clone();
        public["hasApiKey"] = selected["hasApiKey"].clone();
        public["credentialLocation"] = selected["credentialLocation"].clone();
        public["canMoveKeyToStore"] = selected["canMoveKeyToStore"].clone();
        for field in [
            "effectiveContextWindow",
            "contextWindowSource",
            "modelCapabilities",
            "effectiveCompactAt",
        ] {
            if let Some(field_value) = selected.get(field) {
                public[field] = field_value.clone();
            }
        }
        public
    }
    pub fn get(&self) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        self.read().map(|value| self.public(value))
    }
    /// Applies one patch to one profile (`profileId`, else the active one). Only [`FIELDS`] move;
    /// everything else in the file, including fields this version does not know, stays as it was.
    pub fn update(&self, patch: &Value) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if patch
            .get("apiKey")
            .is_some_and(|key| !key.is_null() && !key.is_string())
        {
            return Err("API key must be text or null.".into());
        }
        let mut value = self.read()?;
        let target = patch["profileId"]
            .as_str()
            .or_else(|| patch["activeProfileId"].as_str())
            .map(str::to_owned)
            .or_else(|| value["activeProfileId"].as_str().map(str::to_owned))
            .unwrap();
        let profiles = value["profiles"].as_array_mut().unwrap();
        let profile = profiles
            .iter_mut()
            .find(|profile| profile["id"] == json!(target))
            .ok_or("Unknown provider profile.")?;
        let protocol_changes = patch
            .get("protocol")
            .is_some_and(|protocol| *protocol != profile["protocol"]);
        for field in FIELDS {
            if field == "apiKey" {
                // The credential is handled once, below: to the store when the host has one, else
                // into the file. It never takes this generic path.
                continue;
            }
            if let Some(field_value) = patch.get(field) {
                profile[field] = field_value.clone();
            }
        }
        for field in CLEARABLE_FIELDS {
            if patch.get(field).is_some_and(Value::is_null) {
                profile.as_object_mut().unwrap().remove(field);
            }
        }
        if patch.get("imageInput").is_some() {
            profile[IMAGE_INPUT_CHOSEN] = json!(true);
        }
        // Changing the protocol alone is never refused for the URL it leaves behind: a URL with a
        // known path follows the protocol, anything else waits for the user. A URL the user does
        // type has to name the API at once.
        let endpoint = profile["endpoint"].as_str().unwrap_or("");
        if patch.get("endpoint").is_some() {
            if !endpoint.is_empty() {
                check_messages_endpoint(profile)?;
            }
        } else if protocol_changes {
            let protocol = profile["protocol"].as_str().unwrap_or("");
            if let Some(next) = endpoint_for_protocol(endpoint, protocol) {
                profile["endpoint"] = json!(next);
            }
        }
        validate_profile(profile, false)?;
        let mut key_in_store = false;
        if let Some(key) = patch.get("apiKey") {
            match key.as_str() {
                Some(key) => {
                    if key.len() > 16384 || key.contains(['\r', '\n']) {
                        return Err("Invalid API key.".into());
                    }
                    match self.store().filter(|_| self.store_is_windows()) {
                        // A store failure is reported, never papered over with the file.
                        Some(store) => {
                            let name = Self::credential_name(&target)?;
                            store
                                .set(&name, key)
                                .map_err(|error| format!("The key was not saved: {error}"))?;
                            // Replacing a key is the user's own act: the secret it replaces does
                            // not stay behind in a plain file. The same atomic rewrite drops it.
                            profile.as_object_mut().unwrap().remove("apiKey");
                            key_in_store = true;
                        }
                        None => profile["apiKey"] = json!(key),
                    }
                }
                None => {
                    self.delete_stored_secret(&target)
                        .map_err(|error| format!("The key was not cleared: {error}."))?;
                    profile.as_object_mut().unwrap().remove("apiKey");
                }
            }
        }
        // A key a hand-edited file already carries is bounded too, even when this patch only
        // changes another field.
        if profile["apiKey"]
            .as_str()
            .is_some_and(|key| key.len() > 16384 || key.contains(['\r', '\n']))
        {
            return Err("Invalid API key.".into());
        }
        if let Some(active) = patch["activeProfileId"].as_str() {
            if !value["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .any(|profile| profile["id"] == json!(active))
            {
                return Err("Unknown provider profile.".into());
            }
            value["activeProfileId"] = json!(active);
        }
        if let Err(error) = self.write(&value) {
            // The key already works from the store; only the rest of the file was not saved.
            return Err(if key_in_store {
                "The key was saved to the credential store, but the rest of the provider profile could not be saved.".to_owned()
            } else {
                error
            });
        }
        // What the list answered stays true when only the model or a budget moved.
        if DISCOVERY_FIELDS
            .iter()
            .any(|field| patch.get(field).is_some())
        {
            self.forget_models(&target);
        }
        Ok(self.public(value))
    }
    /// The office server gave the organization's gateway: a profile that has no endpoint and no key yet
    /// starts on it, with the organization's models where it names none. One that has an endpoint keeps
    /// it. Whether anything changed.
    pub fn fill_from_organization(&self) -> Result<bool, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        // Without a file every answer is made from the organization's values already.
        if !self.path.is_file() {
            return Ok(true);
        }
        let mut value = self.read()?;
        let mut changed = false;
        for profile in value["profiles"].as_array_mut().into_iter().flatten() {
            let untouched = profile["endpoint"].as_str() == Some("")
                && profile["protocol"] == "openai_chat_completions"
                && self.public_profile(profile)["hasApiKey"] == false;
            changed |= untouched
                && start_on(
                    profile,
                    &crate::organization::gateway(),
                    &crate::organization::model(),
                    &crate::organization::side_model(),
                );
        }
        if changed {
            self.write(&value)?;
        }
        Ok(changed)
    }
    /// Move a key that is already in the file into Windows Credential Manager, which is the one
    /// action that ever removes it from the file: write, read back, compare, and only then rewrite
    /// the file without the field. On any failure the file is untouched.
    pub fn move_key_to_store(&self, profile_id: Option<&str>) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let mut value = self.read()?;
        let target = profile_id
            .map(str::to_owned)
            .or_else(|| value["activeProfileId"].as_str().map(str::to_owned))
            .ok_or("Unknown provider profile.")?;
        let store = self
            .store()
            .filter(|_| self.store_is_windows())
            .ok_or("This host has no Windows Credential Manager.")?;
        let profiles = value["profiles"].as_array_mut().unwrap();
        let profile = profiles
            .iter_mut()
            .find(|profile| profile["id"] == json!(target))
            .ok_or("Unknown provider profile.")?;
        let key = profile["apiKey"]
            .as_str()
            .filter(|key| !key.is_empty())
            .ok_or("This profile has no key in the file to move.")?
            .to_owned();
        let name = Self::credential_name(&target)?;
        // Never overwrite a key the store already holds: the button is only offered when there is
        // none, and this is the same rule enforced at the seam.
        if store
            .get(&name)
            .map_err(|error| format!("The key was not moved: {error}."))?
            .is_some_and(|stored| !stored.is_empty())
        {
            return Err(
                "The key was not moved: Windows Credential Manager already holds one for this profile."
                    .into(),
            );
        }
        store
            .set(&name, &key)
            .map_err(|error| format!("The key was not moved: {error}."))?;
        let read_back = store.get(&name).ok().flatten();
        if read_back.as_deref() != Some(key.as_str()) {
            let _ = store.delete(&name);
            return Err(
                "The key was not moved: Windows Credential Manager did not return it unchanged."
                    .into(),
            );
        }
        profile.as_object_mut().unwrap().remove("apiKey");
        self.write(&value)?;
        self.forget_models(&target);
        Ok(self.public(value))
    }
    /// Add a profile. `fromProfileId` copies its non-secret configuration only: a stored credential
    /// is never duplicated, exported or rendered.
    pub fn create(&self, name: &str, from: Option<&str>) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err("A profile name must contain 1–64 characters.".into());
        }
        let mut value = self.read()?;
        let profiles = value["profiles"].as_array_mut().unwrap();
        if profiles.len() >= MAX_PROFILES {
            return Err(format!(
                "At most {MAX_PROFILES} provider profiles are allowed."
            ));
        }
        let source = from
            .map(|id| {
                profiles
                    .iter()
                    .find(|profile| profile["id"] == json!(id))
                    .cloned()
                    .ok_or("Unknown provider profile.")
            })
            .transpose()?;
        let id = uuid::Uuid::new_v4().to_string();
        // Only the fields this version knows, and never the stored key: a field a newer version
        // wrote stays with the profile that owns it.
        let mut profile = empty_profile("", name);
        if let Some(source) = source {
            // A copy has what its source has: a side model or effort cleared there stays cleared.
            for field in CLEARABLE_FIELDS {
                profile.as_object_mut().unwrap().remove(field);
            }
            for field in FIELDS {
                if field == "apiKey" {
                    continue;
                }
                if let Some(field_value) = source.get(field) {
                    profile[field] = field_value.clone();
                }
            }
            if let Some(chosen) = source.get(IMAGE_INPUT_CHOSEN) {
                profile[IMAGE_INPUT_CHOSEN] = chosen.clone();
            }
        }
        profile["id"] = json!(id);
        profile["name"] = json!(name);
        profiles.push(profile);
        self.write(&value)?;
        Ok(self.public(value))
    }
    /// Delete one profile. The last remaining profile is kept: a chat always needs a target.
    pub fn delete(&self, id: &str) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let mut value = self.read()?;
        let next_active = {
            let profiles = value["profiles"].as_array_mut().unwrap();
            if profiles.len() <= 1 {
                return Err("Keep at least one provider profile.".into());
            }
            let before = profiles.len();
            profiles.retain(|profile| profile["id"] != json!(id));
            if profiles.len() == before {
                return Err("Unknown provider profile.".into());
            }
            profiles
                .first()
                .and_then(|profile| profile["id"].as_str())
                .map(str::to_owned)
        };
        if value["activeProfileId"] == json!(id) {
            value["activeProfileId"] = json!(next_active.unwrap_or_default());
        }
        self.write(&value)?;
        // The profile's own key goes with it; a store that refuses leaves the profile deleted.
        let _ = self.delete_stored_secret(id);
        self.sign_in.clear(id);
        self.forget_models(id);
        Ok(self.public(value))
    }
    fn forget_models(&self, id: &str) {
        lock(&self.models).remove(id);
        lock(&self.asked).remove(id);
    }
    /// What the cached list says about this profile's model. An exact id first, then the same id
    /// in another case; a list from another endpoint or protocol says nothing.
    fn known_capabilities(&self, id: &str, profile: &Value) -> ModelCapabilities {
        let key = Self::fingerprint(profile);
        let model = profile["model"].as_str().unwrap_or("");
        let cached = lock(&self.models);
        let Some((_, discovered)) = cached.get(id).filter(|(known, _)| *known == key) else {
            return ModelCapabilities::default();
        };
        discovered
            .capabilities
            .get(model)
            .or_else(|| {
                discovered
                    .capabilities
                    .iter()
                    .find(|(known, _)| known.eq_ignore_ascii_case(model))
                    .map(|(_, capabilities)| capabilities)
            })
            .cloned()
            .unwrap_or_default()
    }
    /// The limits a turn's budget may use beyond the user's setting: what the gateway said for this
    /// model, else the default for the organization's model. Never asks anything.
    pub fn model_limits(&self, profile: &Profile) -> ModelLimits {
        let known = self.known_capabilities(&profile.id, &profile.public);
        ModelLimits {
            context_window: known.context_window.or_else(|| {
                crate::organization::window_of(profile.public["model"].as_str().unwrap_or(""))
            }),
            max_output: known.max_output,
        }
    }
    /// Whether a turn should ask the gateway about this profile: once for an endpoint and protocol,
    /// and not at all when a list is already known. The caller asks beside the turn, so a slow or
    /// failing gateway costs it nothing.
    pub fn claim_discovery(&self, profile: &Profile) -> bool {
        if profile.simulation.is_some() {
            return false;
        }
        #[cfg(test)]
        if !self.ask_on_turn.load(std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        let key = Self::fingerprint(&profile.public);
        if lock(&self.models)
            .get(&profile.id)
            .is_some_and(|(known, _)| *known == key)
        {
            return false;
        }
        lock(&self.asked)
            .insert(profile.id.clone(), key.clone())
            .as_ref()
            != Some(&key)
    }
    fn stored(&self, id: Option<&str>) -> Result<(String, Value), String> {
        let value = self.read()?;
        let id = id
            .map(str::to_owned)
            .or_else(|| value["activeProfileId"].as_str().map(str::to_owned))
            .unwrap();
        let profile = value["profiles"]
            .as_array()
            .and_then(|profiles| profiles.iter().find(|profile| profile["id"] == json!(id)))
            .cloned()
            .ok_or("Unknown provider profile.")?;
        Ok((id, profile))
    }
    pub fn load(&self) -> Result<Profile, String> {
        self.load_profile(None)
    }
    /// One stored profile with its credential. `None` is the active profile.
    pub fn load_profile(&self, id: Option<&str>) -> Result<Profile, String> {
        if let Some(simulation) = self.simulation() {
            return Ok(simulation.profile());
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let (id, profile) = self.stored(id)?;
        validate(&profile)?;
        let api_key = self.credential(&profile)?;
        Ok(Profile {
            oauth: self.sign_in.for_profile(&id, &profile),
            id,
            public: self.public_profile(&profile),
            api_key,
            simulation: None,
        })
    }
    /// The exact endpoint and protocol a cached model list belongs to.
    fn fingerprint(profile: &Value) -> String {
        format!(
            "{}|{}",
            profile["protocol"].as_str().unwrap_or(""),
            profile["endpoint"].as_str().unwrap_or("")
        )
    }
    /// Models from the provider's documented list endpoint, cached in memory per profile for the
    /// exact endpoint and protocol. The credential is sent only to that one derived URL.
    /// `refresh` drops the cached list first, which is what the Refresh button asks for.
    pub async fn models(&self, id: Option<&str>, refresh: bool) -> Result<Vec<String>, String> {
        let (id, profile) = self.stored(id)?;
        validate_profile(&profile, false)?;
        if refresh {
            self.forget_models(&id);
        }
        let key = Self::fingerprint(&profile);
        if let Some((cached_key, discovered)) = lock(&self.models).get(&id) {
            if *cached_key == key {
                return Ok(discovered.ids.clone());
            }
        }
        let endpoint = profile["endpoint"]
            .as_str()
            .filter(|endpoint| !endpoint.is_empty())
            .ok_or("Save the provider endpoint before listing models.")?;
        let url = models_url(endpoint).ok_or(
            "This provider has no documented model-list endpoint here; type the model ID instead.",
        )?;
        // The Messages API pages its list and answers 20 entries by default; ask for all of them
        // in one page (the 500-ID cap below still applies).
        let url = if profile["protocol"] == "anthropic_messages" {
            format!("{url}?limit=1000")
        } else {
            url
        };
        let signed_in = self.sign_in.for_profile(&id, &profile);
        let api_key = match &signed_in {
            Some(oauth) => oauth
                .bearer(None)
                .await
                .map_err(|problem| problem.message())?,
            None => self.credential(&profile)?,
        };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(DISCOVERY_TIMEOUT)
            .build()
            .map_err(|_| "Could not initialize the model-list request.")?;
        let mut request = client.get(&url).header("Accept", "application/json");
        request = if profile["protocol"] == "anthropic_messages" && signed_in.is_none() {
            request
                .header("x-api-key", api_key.as_str())
                .header("anthropic-version", "2023-06-01")
        } else {
            request.bearer_auth(&api_key)
        };
        for (name, value) in profile["headers"].as_object().into_iter().flatten() {
            if let Some(value) = value.as_str() {
                request = request.header(name.as_str(), value);
            }
        }
        let mut response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                "The model list request timed out.".to_owned()
            } else if error.is_connect() {
                "The model list request could not reach the gateway.".to_owned()
            } else {
                "The model list request failed.".to_owned()
            }
        })?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let mut body = Vec::new();
            while let Ok(Some(chunk)) = response.chunk().await {
                body.extend_from_slice(&chunk);
                if body.len() >= MAX_ERROR_BODY {
                    body.truncate(MAX_ERROR_BODY);
                    break;
                }
            }
            let error = format!("The model list request returned HTTP {status}.");
            return Err(match gateway_words(&body, &api_key) {
                Some(words) => format!("{error} {words}"),
                None => error,
            });
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "The model list response was interrupted.".to_owned())?
        {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_MODELS_BODY {
                return Err("The model list response exceeded the size limit.".into());
            }
        }
        let parsed: Value = serde_json::from_slice(&body)
            .map_err(|_| "The model list response was not JSON.".to_owned())?;
        let Some(entries) = parsed["data"].as_array() else {
            // A gateway may answer a refusal with a 200 and its reason in the body.
            let error = "The model list response has no data list.";
            return Err(match gateway_words(&body, &api_key) {
                Some(words) if parsed.get("error").is_some() => format!("{error} {words}"),
                _ => error.to_owned(),
            });
        };
        let mut models: Vec<String> = Vec::new();
        let mut capabilities = HashMap::new();
        for entry in entries {
            let Some(id) = entry["id"]
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= 256 && !id.contains(['\r', '\n']))
            else {
                continue;
            };
            if models.len() >= MAX_MODELS {
                break;
            }
            if !models.iter().any(|known| known == id) {
                models.push(id.to_owned());
                capabilities.insert(id.to_owned(), capabilities_of(entry));
            }
        }
        if models.is_empty() {
            return Err("The provider listed no models.".into());
        }
        let discovered = DiscoveredModels {
            ids: models.clone(),
            capabilities,
        };
        lock(&self.models).insert(id, (key, discovered));
        Ok(models)
    }
    /// Whether the gateway's own list names `model`, from the list already in memory for this
    /// profile's endpoint and protocol. `None` when no list is known (never asked, the gateway has
    /// none, or the endpoint changed since): nothing is asked here, so a launch never waits for it.
    pub fn lists_model(&self, profile: &Profile, model: &str) -> Option<bool> {
        let models = lock(&self.models);
        let (key, discovered) = models.get(&profile.id)?;
        (*key == Self::fingerprint(&profile.public))
            .then(|| discovered.ids.iter().any(|id| id == model))
    }
    /// A gateway list as a turn would have left it in memory, for tests whose gateway answers chat
    /// requests only.
    #[cfg(test)]
    pub(crate) fn remember_models(&self, profile: &Profile, ids: &[&str]) {
        lock(&self.models).insert(
            profile.id.clone(),
            (
                Self::fingerprint(&profile.public),
                DiscoveredModels {
                    ids: ids.iter().map(|id| (*id).to_owned()).collect(),
                    capabilities: HashMap::new(),
                },
            ),
        );
    }
    /// Starts a sign-in with the issuer details the profile holds. `SIGN_IN_NATIVE_PROVIDER`.
    pub async fn begin_sign_in(
        &self,
        id: &str,
        flow: &str,
    ) -> Result<super::provider_oauth::SignInStart, String> {
        let (id, profile) = self.stored(Some(id))?;
        validate_profile(&profile, false)?;
        super::provider_oauth::validate(&profile, true)?;
        self.sign_in.begin(&id, &profile, flow).await
    }
    /// `GET_NATIVE_MODELS`: the list as the pickers show it. When the gateway cannot give one, the
    /// list holds the organization's model, or nothing without one, and `error` says why, in the
    /// gateway's words where it gave any.
    /// The model field stays free text either way. Only an unknown profile is an error.
    pub async fn model_list(&self, id: Option<&str>, refresh: bool) -> Result<Value, String> {
        self.stored(id)?;
        Ok(match self.models(id, refresh).await {
            Ok(models) => json!({"models":models,"source":"gateway"}),
            Err(error) => {
                let model = crate::organization::model();
                let models = named(&model).into_iter().collect::<Vec<_>>();
                json!({"models":models,"source":"default","error":error})
            }
        })
    }
    /// The chat's saved model choice, else the active profile. A choice whose profile was deleted
    /// fails closed instead of silently sending the conversation to another company.
    pub fn resolve(&self, choice: Option<&Value>) -> Result<Profile, String> {
        if let Some(simulation) = self.simulation() {
            return Ok(simulation.profile());
        }
        let Some(choice) = choice else {
            return self.load();
        };
        let id = choice["profileId"]
            .as_str()
            .ok_or("This chat's saved model is invalid; choose a model again.")?;
        let model = choice["model"]
            .as_str()
            .filter(|model| !model.trim().is_empty() && model.len() <= 256)
            .ok_or("This chat's saved model is invalid; choose a model again.")?;
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let (id, mut profile) = self.stored(Some(id)).map_err(|_| {
            "This chat's saved provider profile no longer exists. Choose a model for this chat before sending again.".to_owned()
        })?;
        validate_profile(&profile, false)?;
        let api_key = self.credential(&profile)?;
        // The chat's own model completes the profile: a profile without a default model is usable.
        profile["model"] = json!(model);
        validate_profile(&profile, true)?;
        Ok(Profile {
            oauth: self.sign_in.for_profile(&id, &profile),
            id,
            public: self.public_profile(&profile),
            api_key,
            simulation: None,
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_side_model_and_the_cache_switches_are_saved_copied_and_cleared() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        // A new profile names the default model's cheaper sibling.
        assert_eq!(c.get().unwrap()["sideModel"], DEFAULT_SIDE_MODEL);
        let saved = c
            .update(
                &json!({"sideModel":"cheap","summariesUseSideModel":true,"promptCacheKey":false}),
            )
            .unwrap();
        assert_eq!(saved["sideModel"], "cheap");
        assert_eq!(saved["profiles"][0]["summariesUseSideModel"], true);
        assert_eq!(saved["promptCacheKey"], false);
        let copied = c.create("Copy", Some(LEGACY_ID)).unwrap();
        let copy = copied["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "Copy")
            .unwrap();
        assert_eq!(copy["sideModel"], "cheap");
        for refused in [
            json!({"sideModel":"  "}),
            json!({"sideModel":3}),
            json!({"sideModel":"x".repeat(257)}),
            json!({"summariesUseSideModel":"yes"}),
            json!({"promptCacheKey":1}),
        ] {
            assert!(c.update(&refused).is_err(), "{refused}");
        }
        let cleared = c
            .update(&json!({"sideModel":null,"summariesUseSideModel":null,"promptCacheKey":null}))
            .unwrap();
        for field in ["sideModel", "summariesUseSideModel", "promptCacheKey"] {
            assert!(cleared.get(field).is_none(), "{field}");
        }
        // A copy of a profile whose side model was cleared has none either.
        let copied = c.create("Plain copy", Some(LEGACY_ID)).unwrap();
        let copy = copied["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "Plain copy")
            .unwrap();
        assert!(copy.get("sideModel").is_none(), "{copy}");
        // The switches that are always on now are no longer the profile's to set: a stored or sent
        // value is kept in the file and never shown or used.
        let ignored = c
            .update(&json!({"cacheMarkers":"on","replayReasoning":"yes"}))
            .unwrap();
        assert!(ignored.get("cacheMarkers").is_none());
        assert!(ignored.get("replayReasoning").is_none());
    }

    #[test]
    fn an_embedding_model_is_saved_copied_and_cleared_and_a_new_profile_starts_with_the_default() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        assert_eq!(c.get().unwrap()["embeddingModel"], DEFAULT_EMBEDDING_MODEL);
        let saved = c
            .update(&json!({"embeddingModel":"Qwen3-Embedding-8B"}))
            .unwrap();
        assert_eq!(saved["embeddingModel"], "Qwen3-Embedding-8B");
        assert_eq!(saved["profiles"][0]["embeddingModel"], "Qwen3-Embedding-8B");
        let copied = c.create("Copy", Some(LEGACY_ID)).unwrap();
        let copy = copied["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == "Copy")
            .unwrap();
        assert_eq!(copy["embeddingModel"], "Qwen3-Embedding-8B");
        for refused in [
            json!({"embeddingModel":"  "}),
            json!({"embeddingModel":3}),
            json!({"embeddingModel":"x".repeat(257)}),
        ] {
            assert!(c.update(&refused).is_err(), "{refused}");
        }
        let cleared = c.update(&json!({"embeddingModel":null})).unwrap();
        assert!(cleared.get("embeddingModel").is_none());
        assert!(cleared["profiles"][0].get("embeddingModel").is_none());
        // A cleared model stays cleared: the default is only where a profile starts.
        assert!(c.get().unwrap().get("embeddingModel").is_none());
        // A new profile that copies nothing starts with the default again.
        let fresh = c.create("Fresh", None).unwrap();
        assert_eq!(
            fresh["profiles"][2]["embeddingModel"],
            DEFAULT_EMBEDDING_MODEL
        );
    }

    #[test]
    fn a_speech_to_text_model_and_language_are_saved_refused_and_cleared() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        let fresh = c.get().unwrap();
        assert_eq!(fresh["transcriptionModel"], DEFAULT_TRANSCRIPTION_MODEL);
        assert_eq!(
            fresh["transcriptionLanguage"],
            DEFAULT_TRANSCRIPTION_LANGUAGE
        );
        let saved = c
            .update(&json!({"transcriptionModel":"whisper-large-v3","transcriptionLanguage":"tr"}))
            .unwrap();
        assert_eq!(saved["transcriptionModel"], "whisper-large-v3");
        assert_eq!(saved["transcriptionLanguage"], "tr");
        for refused in [
            json!({"transcriptionModel":" "}),
            json!({"transcriptionModel":7}),
            json!({"transcriptionLanguage":"Turkish"}),
            json!({"transcriptionLanguage":"TR"}),
            json!({"transcriptionLanguage":""}),
        ] {
            assert!(c.update(&refused).is_err(), "{refused}");
        }
        let cleared = c
            .update(&json!({"transcriptionModel":null,"transcriptionLanguage":null}))
            .unwrap();
        assert!(cleared.get("transcriptionModel").is_none());
        assert!(cleared.get("transcriptionLanguage").is_none());
        let again = c.get().unwrap();
        assert!(again.get("transcriptionModel").is_none());
        assert!(again.get("transcriptionLanguage").is_none());
    }

    #[test]
    fn only_a_profile_with_a_side_model_sends_a_side_request_elsewhere() {
        let profile = |public| Profile {
            id: "p".into(),
            public,
            api_key: "k".into(),
            simulation: None,
            oauth: None,
        };
        let plain = profile(json!({"model":"main"}));
        assert!(!plain.has_side_model());
        assert_eq!(plain.for_side_request().public["model"], "main");
        assert!(plain.for_summaries().is_none());
        let side = profile(json!({"model":"main","sideModel":"cheap"}));
        assert!(side.has_side_model());
        assert_eq!(side.for_side_request().public["model"], "cheap");
        assert!(side.for_summaries().is_none());
        let summaries =
            profile(json!({"model":"main","sideModel":"cheap","summariesUseSideModel":true}));
        assert_eq!(summaries.for_summaries().unwrap().public["model"], "cheap");
        assert_eq!(summaries.public["model"], "main");
        // The switch means nothing with no model to send to.
        let nothing = profile(json!({"model":"main","summariesUseSideModel":true}));
        assert!(nothing.for_summaries().is_none());
    }

    /// A config whose data directory exists, so a test can write the provider file by hand.
    fn config_with_dir(d: &tempfile::TempDir) -> ProviderConfig {
        let c = ProviderConfig::new(&Paths::new(d.path()));
        std::fs::create_dir_all(c.path.parent().unwrap()).unwrap();
        c
    }
    #[test]
    fn profile_drafts_save_one_field_at_a_time_but_cannot_execute() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"endpoint":"https://gateway.example/v1/chat/completions"}))
            .unwrap();
        assert!(c.load().is_err());
        c.update(&json!({"model":"exact-model"})).unwrap();
        c.update(&json!({"apiKey":"mock"})).unwrap();
        assert!(c.load().is_ok());
    }
    #[test]
    fn command_environment_names_are_bounded_unique_and_value_free() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"commandEnv":["CARGO_HOME","JAVA_HOME"]}))
            .unwrap();
        let public = c.get().unwrap();
        assert_eq!(public["commandEnv"], json!(["CARGO_HOME", "JAVA_HOME"]));
        assert!(c
            .update(&json!({"commandEnv":["CARGO_HOME","cargo_home"]}))
            .is_err());
        assert!(c.update(&json!({"commandEnv":["BAD-NAME"]})).is_err());
        assert!(c.update(&json!({"commandEnv":["A=B"]})).is_err());
        assert!(c.update(&json!({"commandEnv":"CARGO_HOME"})).is_err());
        let stored: Value = serde_json::from_slice(&std::fs::read(&c.path).unwrap()).unwrap();
        assert_eq!(
            stored["profiles"][0]["commandEnv"],
            json!(["CARGO_HOME", "JAVA_HOME"])
        );
    }

    #[test]
    fn profile_is_write_only_and_rejects_redirect_targets() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        let p = c.update(&json!({"endpoint":"http://127.0.0.1:1234/v1/chat/completions","model":"arbitrary","apiKey":"mock-secret"})).unwrap();
        assert_eq!(p["hasApiKey"], true);
        assert!(p.get("apiKey").is_none());
        assert_eq!(c.load().unwrap().api_key, "mock-secret");
        assert!(c
            .update(&json!({"endpoint":"https://evil.test/?token=x"}))
            .is_err());
        c.update(&json!({"apiKey":null})).unwrap();
        assert!(c.load().is_err());
    }

    #[test]
    fn an_old_flat_profile_loads_as_one_named_profile_without_rewriting_it() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        let path = c.path.clone();
        // A file the old app wrote: it always carried its protocol and credential source.
        let old = json!({"protocol":"openai_chat_completions","endpoint":"https://gateway.example/v1/chat/completions","model":"m","credentialSource":"stored","apiKey":"stored-secret","requestBudget":40,"futureField":{"kept":[1,2]}});
        std::fs::write(&path, old.to_string()).unwrap();
        let public = c.get().unwrap();
        assert_eq!(public["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(public["profiles"][0]["name"], "gateway.example");
        assert_eq!(public["activeProfileId"], LEGACY_ID);
        assert_eq!(public["model"], "m");
        assert_eq!(public["requestBudget"], 40);
        assert!(public["profiles"][0].get("apiKey").is_none());
        // Loading never rewrites the old shape.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old.to_string());
        // The first save writes the new shape and keeps the unknown field.
        c.update(&json!({"requestBudget":41})).unwrap();
        let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(stored["profiles"].is_array());
        assert_eq!(stored["profiles"][0]["futureField"], json!({"kept":[1,2]}));
        assert_eq!(stored["profiles"][0]["apiKey"], "stored-secret");
        assert_eq!(stored["profiles"][0]["requestBudget"], 41);
    }

    /// A hand-edited file without a protocol or credential source still loads (as the old code
    /// did), but saving it fails until it names both: the old code never filled them in either.
    #[test]
    fn a_flat_file_without_a_protocol_loads_but_does_not_save() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        let old = json!({"endpoint":"https://gateway.example/v1/chat/completions","model":"m"});
        std::fs::write(&c.path, old.to_string()).unwrap();
        assert_eq!(c.get().unwrap()["model"], "m");
        assert!(c.update(&json!({"model":"other"})).is_err());
        assert_eq!(
            std::fs::read_to_string(&c.path).unwrap(),
            old.to_string(),
            "a refused save leaves the file as it was"
        );
        // The same for a file with a protocol but no credential source.
        let old = json!({"protocol":"openai_chat_completions","endpoint":"https://gateway.example/v1/chat/completions","model":"m"});
        std::fs::write(&c.path, old.to_string()).unwrap();
        assert_eq!(c.get().unwrap()["model"], "m");
        let error = c.update(&json!({"model":"other"})).unwrap_err();
        assert!(error.contains("credential"), "{error}");
        assert_eq!(std::fs::read_to_string(&c.path).unwrap(), old.to_string());
    }

    /// A malformed id must be an error that keeps the file, not a panic under the profile gate.
    #[test]
    fn a_malformed_profile_id_or_a_duplicate_is_refused_and_preserved() {
        for broken in [
            json!({"profiles":[{"id":1}]}),
            json!({"profiles":[{"id":""}]}),
            json!({"profiles":[{"name":"no id","id":null}]}),
            json!({"profiles":[{"id":"same"},{"id":"same"}]}),
        ] {
            let d = tempfile::tempdir().unwrap();
            let c = config_with_dir(&d);
            let text = broken.to_string();
            std::fs::write(&c.path, &text).unwrap();
            let error = c.get().unwrap_err();
            assert!(error.contains("preserved"), "{error}");
            assert!(c.update(&json!({"requestBudget":10})).is_err());
            assert_eq!(std::fs::read_to_string(&c.path).unwrap(), text);
        }
        // A missing id is still filled in for a profile that carries none at all.
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        std::fs::write(&c.path, json!({"profiles":[{"name":"One"}]}).to_string()).unwrap();
        let public = c.get().unwrap();
        assert_eq!(public["profiles"][0]["id"], "profile-0");
        assert_eq!(public["activeProfileId"], "profile-0");
    }

    /// A fresh install keeps the defaults the single profile had: a first save needs no protocol.
    #[test]
    fn a_missing_file_is_the_default_profile() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        let public = c.get().unwrap();
        assert_eq!(public["protocol"], "openai_chat_completions");
        assert_eq!(public["credentialSource"], "stored");
        // No request limit exists, so a new profile names none.
        assert_eq!(public["requestBudget"], Value::Null);
        assert_eq!(public["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(public["activeProfileId"], LEGACY_ID);
        // The company gateway is filled in, but no key: the user still has to give one, and
        // until then the profile cannot be used.
        assert_eq!(public["endpoint"], DEFAULT_ENDPOINT);
        assert_eq!(public["defaultEndpoint"], DEFAULT_ENDPOINT);
        assert_eq!(public["hasApiKey"], false);
        assert!(c.load().is_err());
        c.update(&json!({"endpoint":"https://gateway.example/v1/chat/completions"}))
            .unwrap();
    }

    #[test]
    fn named_profiles_set_known_fields_only_and_never_duplicate_a_credential() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"endpoint":"http://127.0.0.1:1234/v1/chat/completions","model":"one","apiKey":"first-secret"})).unwrap();
        let created = c.create("Second", Some(LEGACY_ID)).unwrap();
        assert_eq!(created["profiles"].as_array().unwrap().len(), 2);
        let second = created["profiles"][1]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["profiles"][1]["name"], "Second");
        assert_eq!(created["profiles"][1]["model"], "one");
        assert_eq!(created["profiles"][1]["hasApiKey"], false);
        assert!(!created.to_string().contains("first-secret"));
        // A patch sets known fields only: a field this version does not know is ignored, never
        // stored, and a patch on the second profile does not touch the first one.
        let updated = c
            .update(&json!({"profileId":second,"model":"two","futureField":7}))
            .unwrap();
        assert_eq!(updated["profiles"][0]["model"], "one");
        assert_eq!(updated["profiles"][1]["model"], "two");
        assert!(updated["profiles"][1].get("futureField").is_none());
        let stored: Value = serde_json::from_slice(&std::fs::read(&c.path).unwrap()).unwrap();
        assert!(stored["profiles"][1].get("futureField").is_none());
        // Switching the active profile is a save, not an edit of either profile.
        let active = c.update(&json!({"activeProfileId":second})).unwrap();
        assert_eq!(active["activeProfileId"], second);
        assert_eq!(active["id"], second);
        assert_eq!(active["model"], "two");
        // Deleting the active profile keeps the other one active.
        let deleted = c.delete(&second).unwrap();
        assert_eq!(deleted["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(deleted["activeProfileId"], LEGACY_ID);
        assert!(c.delete(LEGACY_ID).is_err());
    }

    #[test]
    fn validation_is_protocol_specific() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        assert!(c.update(&json!({"protocol":"whatever"})).is_err());
        c.update(&json!({"protocol":"anthropic_messages","endpoint":"http://127.0.0.1:1/exact/messages","model":"claude-x","apiKey":"mock"})).unwrap();
        let loaded = c.load().unwrap();
        assert_eq!(loaded.public["protocol"], "anthropic_messages");
        assert!(c
            .update(&json!({"endpoint":"http://127.0.0.1:1/exact/chat/completions"}))
            .is_err());
        c.update(&json!({"protocol":"openai_chat_completions","endpoint":"http://127.0.0.1:1/exact/chat/completions"})).unwrap();
        assert!(c.load().is_ok());
    }

    /// The user picks the protocol before the URL exists, so an empty draft takes either one. It
    /// is the use of the profile that needs the Messages API URL.
    #[test]
    fn a_protocol_can_be_chosen_before_the_endpoint() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        // The default endpoint has a known path, so it follows the protocol like any other.
        let followed = c.update(&json!({"protocol":"anthropic_messages"})).unwrap();
        assert_eq!(
            followed["endpoint"],
            "https://gateway.example.com/api/v1/messages"
        );
        c.update(&json!({"protocol":"openai_chat_completions","endpoint":""}))
            .unwrap();
        let drafted = c.update(&json!({"protocol":"anthropic_messages"})).unwrap();
        assert_eq!(drafted["protocol"], "anthropic_messages");
        assert_eq!(drafted["endpoint"], "");
        c.update(
            &json!({"endpoint":"https://gateway.test/custom","protocol":"openai_chat_completions"}),
        )
        .unwrap();
        // A custom path has nothing to swap: the protocol still changes and the use is refused.
        let custom = c
            .update(&json!({"protocol":"anthropic_messages","model":"m","apiKey":"mock"}))
            .unwrap();
        assert_eq!(custom["protocol"], "anthropic_messages");
        assert_eq!(custom["endpoint"], "https://gateway.test/custom");
        assert!(c.load().is_err());
    }

    #[test]
    fn a_known_endpoint_path_follows_the_protocol() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"endpoint":"https://gateway.test/v1/chat/completions","model":"m","apiKey":"mock"})).unwrap();
        let anthropic = c.update(&json!({"protocol":"anthropic_messages"})).unwrap();
        assert_eq!(anthropic["endpoint"], "https://gateway.test/v1/messages");
        assert!(c.load().is_ok());
        let openai = c
            .update(&json!({"protocol":"openai_chat_completions"}))
            .unwrap();
        assert_eq!(
            openai["endpoint"],
            "https://gateway.test/v1/chat/completions"
        );
        // Saving the same protocol again, or naming a URL with it, moves nothing.
        let same = c.update(&json!({"protocol":"openai_chat_completions","endpoint":"https://gateway.test/custom"})).unwrap();
        assert_eq!(same["endpoint"], "https://gateway.test/custom");
        let stated = c.update(&json!({"protocol":"anthropic_messages","endpoint":"https://other.test/v1/messages"})).unwrap();
        assert_eq!(stated["endpoint"], "https://other.test/v1/messages");
    }

    #[test]
    fn a_new_shape_file_keeps_unknown_fields_on_disk_and_out_of_the_public_view() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        let path = c.path.clone();
        let stored_shape = json!({"schemaVersion":3,"futureTop":{"x":[1]},"activeProfileId":"a",
            "profiles":[{"id":"a","name":"A","protocol":"openai_chat_completions","endpoint":"https://a.test/v1/chat/completions","model":"m","credentialSource":"stored","apiKey":"secret","futureToken":"newer-version"}]});
        std::fs::write(&path, stored_shape.to_string()).unwrap();
        // The public view is built from known keys only: a newer version's fields stay on disk
        // and are never rendered, journaled or sent to the webview.
        let public = c.get().unwrap();
        assert!(public.get("futureTop").is_none());
        assert!(public["profiles"][0].get("futureToken").is_none());
        assert_eq!(public["schemaVersion"], 3);
        assert_eq!(public["profiles"][0]["name"], "A");
        c.update(&json!({"requestBudget":42})).unwrap();
        let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["schemaVersion"], 3);
        assert_eq!(stored["futureTop"], json!({"x":[1]}));
        assert_eq!(stored["profiles"][0]["futureToken"], "newer-version");
        assert_eq!(stored["profiles"][0]["requestBudget"], 42);
        assert_eq!(stored["profiles"][0]["apiKey"], "secret");
    }

    #[test]
    fn images_are_on_until_the_user_saves_the_switch_off() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        assert_eq!(c.get().unwrap()["imageInput"], true);
        // Every profile of an earlier release has this stored without the user ever choosing it.
        std::fs::write(&c.path, json!({"schemaVersion":2,"activeProfileId":"a",
            "profiles":[{"id":"a","name":"A","protocol":"openai_chat_completions","endpoint":"","model":"","credentialSource":"stored","imageInput":false}]}).to_string()).unwrap();
        assert_eq!(c.get().unwrap()["imageInput"], true);
        assert_eq!(c.get().unwrap()["profiles"][0]["imageInput"], true);
        c.update(&json!({"imageInput":false})).unwrap();
        let reopened = config_with_dir(&d);
        assert_eq!(reopened.get().unwrap()["imageInput"], false);
        let created = reopened.create("Copy", Some("a")).unwrap();
        assert_eq!(created["profiles"][1]["imageInput"], false);
        let created = reopened.create("Fresh", None).unwrap();
        assert_eq!(created["profiles"][2]["imageInput"], true);
        reopened.update(&json!({"imageInput":true})).unwrap();
        assert_eq!(config_with_dir(&d).get().unwrap()["imageInput"], true);
        // The marker is the file's own: it never reaches the webview.
        assert!(!reopened
            .get()
            .unwrap()
            .to_string()
            .contains(IMAGE_INPUT_CHOSEN));
    }

    /// A duplicate carries the known configuration only: never the stored key, never a field a
    /// newer version wrote into the source profile.
    #[test]
    fn a_duplicate_copies_known_non_secret_fields_only() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"protocol":"anthropic_messages","endpoint":"https://api.anthropic.com/v1/messages","model":"claude-x","apiKey":"source-secret","imageInput":true,"requestBudget":40}))
            .unwrap();
        let stored: Value = serde_json::from_slice(&std::fs::read(&c.path).unwrap()).unwrap();
        let mut future = stored.clone();
        future["profiles"][0]["futureToken"] = json!("newer-version");
        std::fs::write(&c.path, future.to_string()).unwrap();
        let created = c.create("Copy", Some(LEGACY_ID)).unwrap();
        let copy = &created["profiles"][1];
        assert_eq!(copy["model"], "claude-x");
        assert_eq!(copy["protocol"], "anthropic_messages");
        assert_eq!(copy["endpoint"], "https://api.anthropic.com/v1/messages");
        assert_eq!(copy["requestBudget"], 40);
        assert_eq!(copy["imageInput"], true);
        assert_eq!(copy["hasApiKey"], false);
        assert!(copy.get("apiKey").is_none());
        assert!(copy.get("futureToken").is_none());
        assert!(!created.to_string().contains("source-secret"));
        let stored: Value = serde_json::from_slice(&std::fs::read(&c.path).unwrap()).unwrap();
        assert!(stored["profiles"][1].get("futureToken").is_none());
        assert_eq!(stored["profiles"][0]["apiKey"], "source-secret");
        assert_eq!(stored["profiles"][0]["futureToken"], "newer-version");
    }

    #[test]
    fn a_deleted_profile_or_bad_choice_fails_closed() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"endpoint":"http://127.0.0.1:1/v1/chat/completions","model":"active","apiKey":"mock"})).unwrap();
        assert_eq!(c.resolve(None).unwrap().public["model"], "active");
        let chosen = c
            .resolve(Some(&json!({"profileId":LEGACY_ID,"model":"chosen"})))
            .unwrap();
        assert_eq!(chosen.public["model"], "chosen");
        assert!(c
            .resolve(Some(&json!({"profileId":"missing","model":"chosen"})))
            .is_err());
        assert!(c.resolve(Some(&json!({"profileId":LEGACY_ID}))).is_err());
    }

    #[test]
    fn the_model_list_url_follows_the_documented_endpoints_only() {
        assert_eq!(
            models_url("https://gateway.example/v1/chat/completions").unwrap(),
            "https://gateway.example/v1/models"
        );
        assert_eq!(
            models_url("https://api.anthropic.com/v1/messages").unwrap(),
            "https://api.anthropic.com/v1/models"
        );
        assert!(models_url("https://gateway.example/custom").is_none());
    }

    #[test]
    fn reasoning_effort_takes_the_documented_levels_and_null_clears_it() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        // A new profile names none, so the model thinks as much as its provider means it to.
        assert!(c.get().unwrap().get("reasoningEffort").is_none());
        for effort in ["low", "high", "max"] {
            let public = c.update(&json!({"reasoningEffort":effort})).unwrap();
            assert_eq!(public["reasoningEffort"], effort);
            assert_eq!(public["profiles"][0]["reasoningEffort"], effort);
        }
        for refused in [json!("medium"), json!(""), json!("MAX"), json!(3)] {
            let error = c.update(&json!({"reasoningEffort":refused})).unwrap_err();
            assert!(error.contains("low, high or max"), "{error}");
        }
        assert_eq!(c.get().unwrap()["reasoningEffort"], "max");
        let cleared = c.update(&json!({"reasoningEffort":null})).unwrap();
        assert!(cleared.get("reasoningEffort").is_none());
        let stored: Value = serde_json::from_slice(&std::fs::read(&c.path).unwrap()).unwrap();
        assert!(stored["profiles"][0].get("reasoningEffort").is_none());
    }

    #[test]
    fn custom_headers_are_tokens_and_never_carry_the_credential() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        let saved = c
            .update(&json!({"headers":{"X-Team":"core","x-trace":"on"}}))
            .unwrap();
        assert_eq!(saved["headers"]["X-Team"], "core");
        for name in [
            "Authorization",
            "authorization",
            "X-API-KEY",
            "Cookie",
            "content-type",
            "HOST",
        ] {
            let error = c
                .update(&json!({ "headers": { name: "secret-value" } }))
                .unwrap_err();
            assert!(error.contains("cannot be set here"), "{name}: {error}");
        }
        for refused in [
            json!({"bad name":"x"}),
            json!({"":"x"}),
            json!({"x-a":"line\r\nbreak"}),
            json!({"x-a":7}),
            json!({"x-a":"1","X-A":"2"}),
            json!(["x-a"]),
            json!("x-a: 1"),
            json!({"x-long":"v".repeat(16 * 1024)}),
        ] {
            assert!(c.update(&json!({"headers":refused})).is_err(), "{refused}");
        }
        // A refused save changes nothing, and the secret never reached the file.
        let text = std::fs::read_to_string(&c.path).unwrap();
        assert!(!text.contains("secret-value"), "{text}");
        assert_eq!(c.get().unwrap()["headers"]["x-trace"], "on");
        assert!(c
            .update(&json!({"headers":null}))
            .unwrap()
            .get("headers")
            .is_none());
    }

    #[test]
    fn the_extra_body_is_an_object_that_leaves_the_conversation_alone() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        let body = json!({"tool_stream":true,"thinking":{"clear_thinking":false}});
        assert_eq!(
            c.update(&json!({"extraBody":body})).unwrap()["extraBody"],
            body
        );
        for key in ["messages", "tools", "model", "stream"] {
            let error = c.update(&json!({ "extraBody": { key: 1 } })).unwrap_err();
            assert!(error.contains(key), "{error}");
        }
        for refused in [json!([1]), json!("x"), json!({"big":"v".repeat(16 * 1024)})] {
            assert!(c.update(&json!({"extraBody":refused})).is_err());
        }
        assert_eq!(c.get().unwrap()["extraBody"], body);
        assert!(c
            .update(&json!({"extraBody":null}))
            .unwrap()
            .get("extraBody")
            .is_none());
    }

    #[test]
    fn a_copy_keeps_the_request_options() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"reasoningEffort":"low","headers":{"x-a":"1"},"extraBody":{"tool_stream":true}}))
            .unwrap();
        let copy = &c.create("Copy", Some(LEGACY_ID)).unwrap()["profiles"][1];
        assert_eq!(copy["reasoningEffort"], "low");
        assert_eq!(copy["headers"]["x-a"], "1");
        assert_eq!(copy["extraBody"]["tool_stream"], true);
    }

    /// A file edited by hand is refused at use, and the same patch that a user would send repairs it.
    #[test]
    fn a_hand_edited_header_is_refused_at_use_and_repaired_by_a_patch() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        std::fs::write(&c.path, json!({"schemaVersion":2,"activeProfileId":"a","profiles":[{"id":"a","name":"A","protocol":"openai_chat_completions","endpoint":"https://a.test/v1/chat/completions","model":"m","credentialSource":"stored","apiKey":"k","headers":{"Authorization":"Bearer leaked"}}]}).to_string()).unwrap();
        assert!(c
            .load()
            .err()
            .is_some_and(|error| error.contains("cannot be set here")));
        c.update(&json!({"headers":null})).unwrap();
        assert!(c.load().is_ok());
    }

    #[test]
    fn a_journal_gets_the_profile_without_the_custom_header_values() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        c.update(&json!({"endpoint":"https://a.test/v1/chat/completions","apiKey":"k","headers":{"x-tenant":"private-tenant"}}))
            .unwrap();
        let profile = c.load().unwrap();
        // The request needs them, so the in-memory view holds them.
        assert_eq!(profile.public["headers"]["x-tenant"], "private-tenant");
        let journaled = profile.journaled();
        assert!(!journaled.to_string().contains("private-tenant"));
        assert_eq!(journaled["endpoint"], profile.public["endpoint"]);
    }

    #[test]
    fn a_new_profile_starts_on_the_default_model_and_a_saved_one_keeps_what_it_has() {
        let d = tempfile::tempdir().unwrap();
        let c = config_with_dir(&d);
        assert_eq!(c.get().unwrap()["model"], DEFAULT_MODEL);
        let created = c.create("Second", None).unwrap();
        assert_eq!(created["profiles"][1]["model"], DEFAULT_MODEL);
        assert_eq!(created["profiles"][1]["endpoint"], DEFAULT_ENDPOINT);
        assert_eq!(created["profiles"][1]["hasApiKey"], false);
        // No window of the user's own: the default model's window is the default's.
        assert!(created["profiles"][1].get("contextWindow").is_none());
        assert_eq!(created["profiles"][1]["effectiveContextWindow"], 1_000_000);
        // The user's input always wins, an empty draft included.
        assert_eq!(c.update(&json!({"model":"mine"})).unwrap()["model"], "mine");
        assert_eq!(c.update(&json!({"model":""})).unwrap()["model"], "");
        // A saved profile without the field, or with another model, stays as it is.
        std::fs::write(&c.path, json!({"schemaVersion":2,"activeProfileId":"a","profiles":[{"id":"a","name":"A","protocol":"openai_chat_completions","endpoint":"","model":"older-model","credentialSource":"stored"}]}).to_string()).unwrap();
        let saved = c.get().unwrap();
        assert_eq!(saved["model"], "older-model");
        // Nor does it take the gateway or the models a new profile starts with.
        assert_eq!(saved["endpoint"], "");
        for field in [
            "embeddingModel",
            "transcriptionModel",
            "transcriptionLanguage",
        ] {
            assert!(saved.get(field).is_none(), "{field}");
        }
    }

    #[test]
    fn capabilities_come_from_every_documented_layout_and_unknown_ones_say_nothing() {
        for (entry, window) in [
            (json!({"context_length":1000}), 1000),
            (json!({"context_window":1001}), 1001),
            (json!({"max_context_length":1002}), 1002),
            (json!({"max_model_len":1003}), 1003),
            (json!({"max_input_tokens":1004}), 1004),
            (json!({"input_token_limit":1005}), 1005),
            (json!({"top_provider":{"context_length":1006}}), 1006),
            (json!({"limits":{"context":1007}}), 1007),
            (json!({"context_length":"1008"}), 1008),
        ] {
            assert_eq!(
                capabilities_of(&entry).context_window,
                Some(window),
                "{entry}"
            );
        }
        for (entry, output) in [
            (json!({"max_output_tokens":2000}), 2000),
            (json!({"max_tokens":2001}), 2001),
            (json!({"top_provider":{"max_completion_tokens":2002}}), 2002),
            (json!({"output_token_limit":2003}), 2003),
        ] {
            assert_eq!(capabilities_of(&entry).max_output, Some(output), "{entry}");
        }
        for (entry, image) in [
            (json!({"modalities":["text","image"]}), true),
            (json!({"modalities":["text"]}), false),
            (
                json!({"modalities":{"input":["IMAGE"],"output":["text"]}}),
                true,
            ),
            (json!({"input_modalities":["text","image"]}), true),
            (json!({"architecture":{"input_modalities":["text"]}}), false),
            (json!({"supports_vision":true}), true),
            (json!({"capabilities":{"vision":false}}), false),
        ] {
            assert_eq!(capabilities_of(&entry).image_input, Some(image), "{entry}");
        }
        assert_eq!(
            capabilities_of(&json!({"supports_reasoning":true})).reasoning,
            Some(true)
        );
        for unknown in [
            json!({"id":"m"}),
            json!({"context_length":null,"max_tokens":0,"modalities":"text","supports_vision":"yes"}),
            json!({"context_length":-1,"max_tokens":1.5,"limits":"none","capabilities":[]}),
            json!({"context_window":1_000_000_000_000_i64}),
        ] {
            assert_eq!(
                capabilities_of(&unknown),
                ModelCapabilities::default(),
                "{unknown}"
            );
        }
    }

    #[test]
    fn the_window_is_the_users_else_the_gateways_else_the_default_models() {
        let known = ModelCapabilities {
            context_window: Some(500),
            ..Default::default()
        };
        let none = ModelCapabilities::default();
        assert_eq!(
            effective_window(&json!({"model":DEFAULT_MODEL,"contextWindow":7}), &known),
            Some((7, "user"))
        );
        assert_eq!(
            effective_window(&json!({"model":DEFAULT_MODEL,"contextWindow":null}), &known),
            Some((500, "gateway"))
        );
        for model in [
            DEFAULT_MODEL.to_owned(),
            DEFAULT_MODEL.to_lowercase(),
            format!(" {} ", DEFAULT_MODEL.to_uppercase()),
        ] {
            assert_eq!(
                effective_window(&json!({"model":model}), &none),
                Some((1_000_000, "default")),
                "{model}"
            );
        }
        assert_eq!(effective_window(&json!({"model":"other"}), &none), None);
    }

    #[test]
    fn a_build_without_a_model_names_none() {
        assert_eq!(named(""), None);
        assert_eq!(named(DEFAULT_MODEL), Some(DEFAULT_MODEL));
    }

    #[test]
    fn the_view_says_where_the_window_comes_from() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        let public = c.get().unwrap();
        assert_eq!(public["effectiveContextWindow"], 1_000_000);
        assert_eq!(public["contextWindowSource"], "default");
        assert!(public.get("contextWindow").is_none());
        let other = c.update(&json!({"model":"other"})).unwrap();
        assert!(other.get("effectiveContextWindow").is_none());
        assert!(other.get("contextWindowSource").is_none());
        let mine = c.update(&json!({"contextWindow":4000})).unwrap();
        assert_eq!(mine["effectiveContextWindow"], 4000);
        assert_eq!(mine["contextWindowSource"], "user");
        assert_eq!(mine["profiles"][0]["contextWindowSource"], "user");
        let cleared = c
            .update(&json!({"contextWindow":null,"model":DEFAULT_MODEL}))
            .unwrap();
        assert_eq!(cleared["contextWindowSource"], "default");
    }

    #[test]
    fn a_working_budget_is_the_default_until_the_user_names_one_in_range() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        let public = c.get().unwrap();
        assert_eq!(public["effectiveCompactAt"], DEFAULT_COMPACT_AT);
        assert!(public.get("compactAt").is_none());
        let mine = c.update(&json!({"compactAt":150_000})).unwrap();
        assert_eq!(mine["compactAt"], 150_000);
        assert_eq!(mine["effectiveCompactAt"], 150_000);
        assert_eq!(mine["profiles"][0]["effectiveCompactAt"], 150_000);
        for wrong in [json!(1000), json!(3_000_000), json!("big"), json!(-5)] {
            let error = c.update(&json!({ "compactAt": wrong })).unwrap_err();
            assert!(error.contains("working budget"), "{error}");
        }
        let cleared = c.update(&json!({"compactAt":null})).unwrap();
        assert_eq!(cleared["effectiveCompactAt"], DEFAULT_COMPACT_AT);
        // A value written by hand out of range is the default, never a failed turn.
        assert_eq!(working_budget(&json!({"compactAt":5})), DEFAULT_COMPACT_AT);
    }

    #[test]
    fn a_gateways_words_are_one_bounded_line_without_the_key() {
        let words = gateway_words(
            br#"{"error":{"message":"bad   key sk-secret\nfor you"}}"#,
            "sk-secret",
        )
        .unwrap();
        assert_eq!(words, "bad key [redacted] for you");
        assert_eq!(
            gateway_words(br#"{"error":"plain"}"#, "k").unwrap(),
            "plain"
        );
        assert_eq!(gateway_words(br#"{"msg":"m"}"#, "k").unwrap(), "m");
        assert_eq!(gateway_words(b"not json", "k").unwrap(), "not json");
        assert!(gateway_words(b"<html>502</html>", "k").is_none());
        assert!(gateway_words(b"  ", "k").is_none());
        let long = "x".repeat(5000);
        assert_eq!(
            gateway_words(long.as_bytes(), "k").unwrap().chars().count(),
            MAX_GATEWAY_WORDS
        );
    }

    use crate::credential_store::{CredentialStoreKind, FakeCredentialStore};
    use std::sync::Arc;

    fn with_store(
        dir: &tempfile::TempDir,
        kind: CredentialStoreKind,
    ) -> (ProviderConfig, Arc<FakeCredentialStore>) {
        let config = ProviderConfig::new(&Paths::new(dir.path()));
        let store = Arc::new(FakeCredentialStore::new(kind));
        config.set_credential_store(store.clone());
        (config, store)
    }

    fn ready(config: &ProviderConfig) {
        config
            .update(&json!({"endpoint":"https://gateway.example/v1/chat/completions","model":"m"}))
            .unwrap();
    }

    #[test]
    fn a_new_key_goes_to_the_store_and_never_into_the_file() {
        let d = tempfile::tempdir().unwrap();
        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        ready(&c);
        let public = c.update(&json!({"apiKey":"store-secret"})).unwrap();
        assert_eq!(public["hasApiKey"], true);
        assert_eq!(public["credentialLocation"], "windows_credential_manager");
        // Once the store holds the key, there is nothing to move, so the action is not offered.
        assert_eq!(public["canMoveKeyToStore"], false);
        assert_eq!(
            store.stored(&format!("{CREDENTIAL_PREFIX}{LEGACY_ID}")),
            Some("store-secret".to_owned())
        );
        assert!(!std::fs::read_to_string(&c.path)
            .unwrap()
            .contains("store-secret"));
        assert!(!public.to_string().contains("store-secret"));
        assert_eq!(c.load().unwrap().api_key, "store-secret");
        // Clearing is an explicit delete from the store, and only the store has it.
        let cleared = c.update(&json!({"apiKey":null})).unwrap();
        assert_eq!(cleared["hasApiKey"], false);
        assert_eq!(
            store
                .get(&format!("{CREDENTIAL_PREFIX}{LEGACY_ID}"))
                .unwrap(),
            None
        );
        assert!(c.load().is_err());
    }

    #[test]
    fn an_old_file_key_keeps_working_and_says_where_it_is() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        ready(&c);
        let public = c.update(&json!({"apiKey":"file-secret"})).unwrap();
        let expected = if cfg!(windows) {
            "file_profile"
        } else {
            "file_private"
        };
        assert_eq!(public["credentialLocation"], expected);
        assert_eq!(public["hasApiKey"], true);
        assert_eq!(public["canMoveKeyToStore"], false);
        assert_eq!(c.load().unwrap().api_key, "file-secret");
        // The file itself is still the only place it lives.
        assert!(std::fs::read_to_string(&c.path)
            .unwrap()
            .contains("file-secret"));
        // A host with a store still reads the old field until the user moves it.
        let (c, _store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        assert_eq!(c.load().unwrap().api_key, "file-secret");
        assert_eq!(c.get().unwrap()["canMoveKeyToStore"], true);
    }

    #[test]
    fn a_store_failure_is_reported_and_never_falls_back_to_the_file() {
        let d = tempfile::tempdir().unwrap();
        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        ready(&c);
        store.fail("the store is closed");
        let error = c.update(&json!({"apiKey":"lost-secret"})).unwrap_err();
        // The prefix is ours; the words inside are the store's own.
        assert!(error.starts_with("The key was not saved:"), "{error}");
        assert!(error.contains("the store is closed"), "{error}");
        assert_eq!(c.get().unwrap()["hasApiKey"], false);
        assert!(!std::fs::read_to_string(&c.path)
            .unwrap()
            .contains("lost-secret"));
        assert!(c.load().is_err());
    }

    #[test]
    fn moving_a_file_key_writes_reads_back_and_only_then_removes_it() {
        let d = tempfile::tempdir().unwrap();
        let c = ProviderConfig::new(&Paths::new(d.path()));
        ready(&c);
        c.update(&json!({"apiKey":"old-file-secret"})).unwrap();
        // A host with no Credential Manager refuses instead of pretending.
        assert!(c.move_key_to_store(None).is_err());

        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        let moved = c.move_key_to_store(None).unwrap();
        assert_eq!(moved["credentialLocation"], "windows_credential_manager");
        assert_eq!(
            store.stored(&format!("{CREDENTIAL_PREFIX}{LEGACY_ID}")),
            Some("old-file-secret".to_owned())
        );
        let stored: Value = serde_json::from_slice(&std::fs::read(&c.path).unwrap()).unwrap();
        assert!(stored["profiles"][0].get("apiKey").is_none());
        assert_eq!(c.load().unwrap().api_key, "old-file-secret");

        // A store that refuses to give the key back leaves the file exactly as it was.
        c.set_credential_store(Arc::new(crate::credential_store::FileOnly));
        c.update(&json!({"apiKey":"still-in-file"})).unwrap();
        let with_key = std::fs::read_to_string(&c.path).unwrap();
        assert!(with_key.contains("still-in-file"));
        let store = FakeCredentialStore::new(CredentialStoreKind::WindowsCredentialManager);
        store.fail("the store is closed");
        c.set_credential_store(Arc::new(store));
        assert!(c.move_key_to_store(None).is_err());
        assert_eq!(std::fs::read_to_string(&c.path).unwrap(), with_key);
    }

    #[test]
    fn a_credential_never_reaches_a_public_view_or_a_journal_event() {
        // The public view is the only shape the webview, the journal and the logs ever see.
        let d = tempfile::tempdir().unwrap();
        let (c, _store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        ready(&c);
        let public = c.update(&json!({"apiKey":"never-shown-secret"})).unwrap();
        let loaded = c.load().unwrap();
        let text = format!("{public}{}", loaded.public);
        assert!(!text.contains("never-shown-secret"), "{text}");
        assert!(text.contains("windows_credential_manager"));
    }

    #[test]
    fn replacing_a_key_removes_the_old_one_from_the_file() {
        let d = tempfile::tempdir().unwrap();
        let file = ProviderConfig::new(&Paths::new(d.path()));
        ready(&file);
        file.update(&json!({"apiKey":"old-file-secret"})).unwrap();
        assert!(std::fs::read_to_string(&file.path)
            .unwrap()
            .contains("old-file-secret"));

        // The same file, now on a host with a store: the user types a new key.
        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        let public = c.update(&json!({"apiKey":"new-store-secret"})).unwrap();
        assert_eq!(public["credentialLocation"], "windows_credential_manager");
        assert_eq!(
            store.stored(&format!("{CREDENTIAL_PREFIX}{LEGACY_ID}")),
            Some("new-store-secret".to_owned())
        );
        let text = std::fs::read_to_string(&c.path).unwrap();
        assert!(!text.contains("apiKey"), "{text}");
        assert!(!text.contains("old-file-secret"), "{text}");
        assert!(!text.contains("new-store-secret"), "{text}");
        // Requests use the new key, from the store.
        assert_eq!(c.load().unwrap().api_key, "new-store-secret");
    }

    #[test]
    fn a_store_that_cannot_be_read_still_uses_the_key_in_the_file() {
        let d = tempfile::tempdir().unwrap();
        let file = ProviderConfig::new(&Paths::new(d.path()));
        ready(&file);
        file.update(&json!({"apiKey":"file-secret"})).unwrap();
        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        store.fail("the store is closed");
        // The key that was already in the file keeps working, and the public view says so.
        assert_eq!(c.load().unwrap().api_key, "file-secret");
        let public = c.get().unwrap();
        assert_eq!(public["hasApiKey"], true);
        assert_eq!(
            public["credentialLocation"],
            if cfg!(windows) {
                "file_profile"
            } else {
                "file_private"
            }
        );

        // With no key in the file either, the store's own error is the answer.
        let d = tempfile::tempdir().unwrap();
        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        ready(&c);
        store.fail("the store is closed");
        let error = c.load().err().expect("the store's error is the answer");
        assert!(error.contains("store is closed"), "{error}");
        assert_eq!(c.get().unwrap()["credentialLocation"], json!("unknown"));
    }

    #[test]
    fn a_refused_replacement_leaves_the_key_out_of_the_file() {
        let d = tempfile::tempdir().unwrap();
        let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
        ready(&c);
        // What the real store answers for a key over CRED_MAX_CREDENTIAL_BLOB_SIZE.
        store.fail("This key is longer than Windows Credential Manager allows (2560 bytes).");
        let error = c.update(&json!({"apiKey": "k".repeat(3000)})).unwrap_err();
        assert!(error.contains("2560"), "{error}");
        let text = std::fs::read_to_string(&c.path).unwrap();
        assert!(!text.contains("apiKey"), "{text}");
        assert!(!text.contains(&"k".repeat(64)), "{text}");
        assert!(c.load().is_err());
    }

    #[test]
    fn a_profile_id_windows_could_not_name_never_reaches_the_store() {
        for id in ["bad\nid".to_owned(), "i".repeat(201)] {
            let d = tempfile::tempdir().unwrap();
            let (c, store) = with_store(&d, CredentialStoreKind::WindowsCredentialManager);
            std::fs::create_dir_all(c.path.parent().unwrap()).unwrap();
            std::fs::write(
                &c.path,
                json!({"activeProfileId":id,"profiles":[{"id":id,"name":"Odd","protocol":"openai_chat_completions","endpoint":"https://gateway.example/v1/chat/completions","model":"m","credentialSource":"stored","apiKey":"file-secret"}]})
                    .to_string(),
            )
            .unwrap();
            let error = c.update(&json!({"apiKey":"new-secret"})).unwrap_err();
            assert!(error.contains("usable id"), "{error}");
            assert_eq!(store.stored(&format!("{CREDENTIAL_PREFIX}{id}")), None);
            // The file is untouched, so the old key still works.
            assert!(std::fs::read_to_string(&c.path)
                .unwrap()
                .contains("file-secret"));
            assert_eq!(c.load().unwrap().api_key, "file-secret");

            // The same guard covers the move.
            let error = c.move_key_to_store(None).unwrap_err();
            assert!(error.contains("usable id"), "{error}");
            assert_eq!(store.stored(&format!("{CREDENTIAL_PREFIX}{id}")), None);
        }
    }
}
