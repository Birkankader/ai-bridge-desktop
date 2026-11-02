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
const FIELDS: [&str; 11] = [
    "name",
    "protocol",
    "endpoint",
    "model",
    "credentialSource",
    "environmentVariable",
    "apiKey",
    "requestBudget",
    "contextWindow",
    "imageInput",
    "commandEnv",
];

pub struct ProviderConfig {
    path: PathBuf,
    gate: Mutex<()>,
    /// The host's secret store, when it has one. Absent means every key lives in the provider file.
    credential_store: Mutex<Option<Arc<dyn CredentialStore>>>,
    /// Discovered model IDs per profile, valid only for the exact endpoint and protocol they were
    /// listed from. Never written to disk and never read from a project.
    models: Mutex<HashMap<String, (String, Vec<String>)>>,
}

pub struct Profile {
    pub id: String,
    pub public: Value,
    pub api_key: String,
}

fn empty_profile(id: &str, name: &str) -> Value {
    json!({"id":id,"name":name,"protocol":"openai_chat_completions","endpoint":"","model":"","credentialSource":"stored","requestBudget":100,"imageInput":true,"commandEnv":[]})
}

/// Written next to `imageInput` when the user saves that switch. Earlier releases wrote
/// `imageInput:false` into every new profile, so only a saved choice can turn images off.
const IMAGE_INPUT_CHOSEN: &str = "imageInputChosen";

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
    if let Some(image_input) = profile.get("imageInput") {
        if !image_input.is_boolean() {
            return Err("Image input must be a boolean.".into());
        }
    }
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
        _ => return Err("Unknown credential source.".into()),
    }
    Ok(())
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
        }
    }
    /// The host decides where a key can live; the core never guesses a platform.
    pub fn set_credential_store(&self, store: Arc<dyn CredentialStore>) {
        *lock(&self.credential_store) = Some(store);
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
        let uses_store = profile["credentialSource"] != "environment";
        let stored = if uses_store && !id.is_empty() {
            self.stored_secret(id)
        } else {
            Ok(None)
        };
        let store_error = stored.is_err();
        let stored = stored.ok().flatten();
        let (location, has) = credential_location(profile, stored.as_deref(), store_error);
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
            "requestBudget": profile.get("requestBudget").and_then(Value::as_u64).unwrap_or(100),
            "imageInput": image_input(profile),
            "commandEnv": profile.get("commandEnv").and_then(Value::as_array).cloned().unwrap_or_default(),
        });
        if let Some(variable) = profile.get("environmentVariable") {
            public["environmentVariable"] = variable.clone();
        }
        if let Some(window) = profile.get("contextWindow") {
            public["contextWindow"] = window.clone();
        }
        public
    }

    /// The credential one request uses: the store first, then the old field in the file, so a key
    /// that was already there keeps working without any migration — even when the store cannot be
    /// read. Only when neither holds a key is the store's error the answer.
    fn credential(&self, profile: &Value) -> Result<String, String> {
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
        self.forget_models(&target);
        Ok(self.public(value))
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
        self.forget_models(id);
        Ok(self.public(value))
    }
    fn forget_models(&self, id: &str) {
        lock(&self.models).remove(id);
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
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let (id, profile) = self.stored(id)?;
        validate(&profile)?;
        let api_key = self.credential(&profile)?;
        Ok(Profile {
            id,
            public: self.public_profile(&profile),
            api_key,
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
        if let Some((cached_key, models)) = lock(&self.models).get(&id) {
            if *cached_key == key {
                return Ok(models.clone());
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
        let api_key = self.credential(&profile)?;
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(DISCOVERY_TIMEOUT)
            .build()
            .map_err(|_| "Could not initialize the model-list request.")?;
        let mut request = client.get(&url).header("Accept", "application/json");
        request = if profile["protocol"] == "anthropic_messages" {
            request
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
        } else {
            request.bearer_auth(api_key)
        };
        let mut response = request
            .send()
            .await
            .map_err(|_| "The model list request failed.".to_owned())?;
        if !response.status().is_success() {
            return Err(format!(
                "The model list request returned HTTP {}.",
                response.status().as_u16()
            ));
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
        let mut models: Vec<String> = Vec::new();
        for entry in parsed["data"]
            .as_array()
            .ok_or("The model list response has no data list.")?
        {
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
            }
        }
        if models.is_empty() {
            return Err("The provider listed no models.".into());
        }
        lock(&self.models).insert(id, (key, models.clone()));
        Ok(models)
    }
    /// The chat's saved model choice, else the active profile. A choice whose profile was deleted
    /// fails closed instead of silently sending the conversation to another company.
    pub fn resolve(&self, choice: Option<&Value>) -> Result<Profile, String> {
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
            id,
            public: self.public_profile(&profile),
            api_key,
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(public["requestBudget"], 100);
        assert_eq!(public["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(public["activeProfileId"], LEGACY_ID);
        assert_eq!(public["hasApiKey"], false);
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
