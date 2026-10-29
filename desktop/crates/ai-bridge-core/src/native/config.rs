//! Global, write-only native provider credentials. Projects cannot override this profile.
use crate::Paths;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

pub struct ProviderConfig {
    path: PathBuf,
    gate: Mutex<()>,
}

pub struct Profile {
    pub public: Value,
    pub api_key: String,
}

pub fn validate(profile: &Value) -> Result<(), String> {
    validate_profile(profile, true)
}
fn validate_profile(profile: &Value, require_complete: bool) -> Result<(), String> {
    if profile["protocol"] != "openai_chat_completions" {
        return Err("Choose the openai_chat_completions protocol.".into());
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

impl ProviderConfig {
    pub fn new(paths: &Paths) -> Self {
        Self {
            path: paths.data_dir().join("native-provider.json"),
            gate: Mutex::new(()),
        }
    }
    fn read(&self) -> Result<Value, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
                    "Native provider profile is unreadable; it was preserved.".to_owned()
                })?;
                if !value.is_object() {
                    return Err(
                        "Native provider profile is not an object; it was preserved.".into(),
                    );
                }
                Ok(value)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(
                json!({"protocol":"openai_chat_completions","endpoint":"","model":"","credentialSource":"stored","requestBudget":100,"imageInput":false}),
            ),
            Err(_) => Err("Could not read native provider profile.".into()),
        }
    }
    fn public(mut value: Value) -> Value {
        let has = if value["credentialSource"] == "environment" {
            value["environmentVariable"]
                .as_str()
                .and_then(|n| std::env::var(n).ok())
                .is_some_and(|v| !v.is_empty())
        } else {
            value["apiKey"].as_str().is_some_and(|s| !s.is_empty())
        };
        value.as_object_mut().unwrap().remove("apiKey");
        value["hasApiKey"] = json!(has);
        value["requestBudget"] = json!(value
            .get("requestBudget")
            .and_then(Value::as_u64)
            .unwrap_or(100));
        value["imageInput"] = json!(value
            .get("imageInput")
            .and_then(Value::as_bool)
            .unwrap_or(false));
        value
    }
    pub fn get(&self) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        self.read().map(Self::public)
    }
    pub fn update(&self, patch: &Value) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if patch
            .get("apiKey")
            .is_some_and(|key| !key.is_null() && !key.is_string())
        {
            return Err("API key must be text or null.".into());
        }
        let mut value = self.read()?;
        for key in [
            "protocol",
            "endpoint",
            "model",
            "credentialSource",
            "environmentVariable",
            "apiKey",
            "requestBudget",
            "contextWindow",
            "imageInput",
        ] {
            if let Some(v) = patch.get(key) {
                value[key] = v.clone();
            }
        }
        validate_profile(&value, false)?;
        if value["apiKey"].is_null() {
            value.as_object_mut().unwrap().remove("apiKey");
        }
        if value["apiKey"]
            .as_str()
            .is_some_and(|s| s.len() > 16384 || s.contains(['\r', '\n']))
        {
            return Err("Invalid API key.".into());
        }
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
        Ok(Self::public(value))
    }
    pub fn load(&self) -> Result<Profile, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let value = self.read()?;
        validate(&value)?;
        let key = if value["credentialSource"] == "environment" {
            std::env::var(value["environmentVariable"].as_str().unwrap()).unwrap_or_default()
        } else {
            value["apiKey"].as_str().unwrap_or("").to_owned()
        };
        if key.is_empty() {
            return Err("Configure a native provider API key in Settings.".into());
        }
        if key.len() > 16384 || key.contains(['\r', '\n']) {
            return Err("Invalid native provider credential.".into());
        }
        Ok(Profile {
            public: Self::public(value),
            api_key: key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
