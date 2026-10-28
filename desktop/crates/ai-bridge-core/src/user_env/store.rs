//! The seams of the Windows user environment: where the variables are stored, and where they are
//! applied.
//!
//! The Node backend had one program answer the request two ways - the native helper
//! (`ai-bridge-job.exe --user-env`) and, as its fallback, a PowerShell script - and mutated its own
//! `process.env`. Here the store is the registry itself, read and written natively
//! ([`super::registry`]), and "the environment the next CLI inherits" is the process environment of
//! the app ([`ProcessEnv`]). Both are traits so the logic above them is tested with neither a
//! registry nor an environment that is not the test's own.

use serde_json::{Map, Value};

/// The three variables the Connection page manages, in the order of `CONNECTION_ENV_KEYS`
/// (`shared/connection-settings.ts`).
pub const CONNECTION_ENV_KEYS: [&str; 3] = [
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_MODEL",
];

/// A value, or `None` when the variable is not set, for each of [`CONNECTION_ENV_KEYS`] in order.
pub type Values = [Option<String>; 3];

/// What one read of the registry found: the user environment (`HKCU\Environment`) and the machine
/// environment (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment`), as
/// `[Environment]::GetEnvironmentVariable` gives them - `REG_EXPAND_SZ` expanded, a value of
/// another type as `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub values: Values,
    pub machine: Values,
}

/// The operation failed. Native diagnostics are never carried: whatever went wrong may have had a
/// value (a token) in its hands, so the text is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Windows user environment operation failed.")]
pub struct UserEnvError;

/// Where the user environment lives.
///
/// The methods are blocking (the registry is): [`super::UserEnv`] calls them on a blocking thread.
pub trait UserEnvStore: Send + Sync {
    /// Both locations, for every key.
    fn read(&self) -> Result<Snapshot, UserEnvError>;

    /// `[Environment]::SetEnvironmentVariable(key, value, 'User')`: the value goes to the user
    /// environment as a string, or the variable is deleted when `value` is empty (deleting what is
    /// not there is no error, as in .NET).
    fn write(&self, key: &str, value: &str) -> Result<(), UserEnvError>;

    /// Tell the running programs (Explorer and every other window) to reload their environment, so
    /// the next terminal opened from them sees a change just written: `WM_SETTINGCHANGE` with
    /// `"Environment"`, as .NET does. Best effort, so it cannot fail.
    fn broadcast_change(&self);
}

/// Where the values end up for the CLIs the app starts afterwards: the environment of this process
/// (`process.env[key] = ...`, which every `Env::from_process()` of a CLI start reads).
pub trait EnvApplier: Send + Sync {
    /// Set `key`, or remove it when `value` is `None`.
    fn set(&self, key: &str, value: Option<&str>);
}

/// The environment of this process.
pub struct ProcessEnv;

impl EnvApplier for ProcessEnv {
    fn set(&self, key: &str, value: Option<&str>) {
        match value {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
    }
}

/// The store of a platform that has no Windows user environment.
pub struct UnsupportedStore;

impl UserEnvStore for UnsupportedStore {
    fn read(&self) -> Result<Snapshot, UserEnvError> {
        Err(UserEnvError)
    }

    fn write(&self, _key: &str, _value: &str) -> Result<(), UserEnvError> {
        Err(UserEnvError)
    }

    fn broadcast_change(&self) {}
}

/// The three values of the Connection page (`ConnectionEnv`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionEnv {
    pub auth_token: String,
    pub base_url: String,
    pub model: String,
}

/// JavaScript's `string.length`: UTF-16 code units.
pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The longest value a variable may hold, in UTF-16 code units (`value.length > 32760`).
pub const MAX_VALUE_UNITS: usize = 32760;

impl ConnectionEnv {
    /// A value per key of [`CONNECTION_ENV_KEYS`], empty where the variable is not set.
    pub fn from_values(values: &Values) -> Self {
        let text = |index: usize| values[index].clone().unwrap_or_default();
        Self {
            auth_token: text(0),
            base_url: text(1),
            model: text(2),
        }
    }

    /// `values` of a `TEST_CONNECTION` request: an object with all three keys as strings of at
    /// most [`MAX_VALUE_UNITS`] units. Anything else is `None`.
    pub fn from_request(values: &Value) -> Option<Self> {
        let object = values.as_object()?;
        let text = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_str)
                .filter(|value| utf16_len(value) <= MAX_VALUE_UNITS)
                .map(str::to_owned)
        };
        Some(Self {
            auth_token: text(CONNECTION_ENV_KEYS[0])?,
            base_url: text(CONNECTION_ENV_KEYS[1])?,
            model: text(CONNECTION_ENV_KEYS[2])?,
        })
    }

    /// `{ ANTHROPIC_AUTH_TOKEN, ANTHROPIC_BASE_URL, ANTHROPIC_MODEL }`
    pub fn to_json(&self) -> Map<String, Value> {
        let mut object = Map::new();
        for (key, value) in
            CONNECTION_ENV_KEYS
                .iter()
                .zip([&self.auth_token, &self.base_url, &self.model])
        {
            object.insert((*key).to_owned(), Value::String(value.clone()));
        }
        object
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_request_values_need_all_three_keys_as_bounded_strings() {
        let ok = json!({
            "ANTHROPIC_AUTH_TOKEN": "t", "ANTHROPIC_BASE_URL": "https://gw", "ANTHROPIC_MODEL": "m"
        });
        let parsed = ConnectionEnv::from_request(&ok).unwrap();
        assert_eq!(parsed.auth_token, "t");
        assert_eq!(parsed.base_url, "https://gw");
        assert_eq!(parsed.model, "m");

        assert!(ConnectionEnv::from_request(&json!(null)).is_none());
        assert!(ConnectionEnv::from_request(&json!("text")).is_none());
        assert!(ConnectionEnv::from_request(&json!([1, 2, 3])).is_none());
        assert!(ConnectionEnv::from_request(&json!({ "ANTHROPIC_AUTH_TOKEN": "t" })).is_none());
        assert!(ConnectionEnv::from_request(&json!({
            "ANTHROPIC_AUTH_TOKEN": "t", "ANTHROPIC_BASE_URL": 5, "ANTHROPIC_MODEL": "m"
        }))
        .is_none());
    }

    // `values[key].length <= 32760` counts UTF-16 units, so an emoji weighs two.
    #[test]
    fn the_bound_counts_utf16_units_like_javascript() {
        let exactly = "a".repeat(MAX_VALUE_UNITS);
        let over = format!("{}😀", "a".repeat(MAX_VALUE_UNITS - 1));
        let request = |token: &str| {
            json!({
                "ANTHROPIC_AUTH_TOKEN": token, "ANTHROPIC_BASE_URL": "", "ANTHROPIC_MODEL": ""
            })
        };
        assert!(ConnectionEnv::from_request(&request(&exactly)).is_some());
        assert!(ConnectionEnv::from_request(&request(&over)).is_none());
        assert_eq!(utf16_len("😀"), 2);
    }

    #[test]
    fn the_json_keeps_the_key_order_and_unset_values_are_empty() {
        let env = ConnectionEnv::from_values(&[Some("t".into()), None, Some("m".into())]);
        assert_eq!(env.base_url, "");
        let json = env.to_json();
        assert_eq!(
            json.keys().collect::<Vec<_>>(),
            [
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_BASE_URL",
                "ANTHROPIC_MODEL"
            ]
        );
        assert_eq!(json["ANTHROPIC_AUTH_TOKEN"], "t");
        assert_eq!(json["ANTHROPIC_BASE_URL"], "");
    }

    #[test]
    fn the_error_text_is_fixed() {
        assert_eq!(
            UserEnvError.to_string(),
            "Windows user environment operation failed."
        );
    }
}
