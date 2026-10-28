//! The Windows user environment and the connection test (`GET_WINDOWS_USER_ENV`,
//! `SAVE_WINDOWS_USER_ENV`, `TEST_CONNECTION`).
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | this file | `features/windows-user-env.ts` (`getWindowsUserEnv`, `saveWindowsUserEnv`, `refreshWindowsUserEnv`, the serialised `transact`) and the `Claude.holdLaunchesUntil` call that waits for it |
//! | [`store`] | the two seams ([`UserEnvStore`], [`EnvApplier`]) and the values of the Connection page |
//! | [`registry`] (Windows) | `backend/native/win-job/src/user_env.rs`, the native helper, and the PowerShell script it stood in for |
//! | [`gate`] | `Claude.holdLaunchesUntil` / `launchGate` |
//! | [`connection`], [`http`] | `features/test-connection.ts` |
//! | `handlers/connection.rs` | `handlers/connectionSettings.ts` |
//!
//! # What the page is for
//!
//! Some users reach their model through a company gateway and keep the three connection variables
//! (`ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_BASE_URL`, `ANTHROPIC_MODEL`) in the Windows user environment,
//! where every program they start sees them. The Connection page reads and edits exactly those
//! three, in `HKCU\Environment`, and tests the gateway they describe. Elsewhere it is not offered
//! (`supported: false`).
//!
//! # How it works
//!
//! * Every operation is one serialised transaction: write (when asked), tell running programs
//!   (`WM_SETTINGCHANGE`), read the user and machine environments back. Saves cannot overtake each
//!   other, so the last edit wins.
//! * What comes back is applied to the environment of this process, so a CLI started afterwards
//!   inherits it. A key is applied once this process has taken part in it: a key that was saved
//!   here, or that is set in the user environment. A variable that only this process was given
//!   (exported by whatever started the app) and that the user environment does not hold is left
//!   alone. A key the user environment holds no value for falls back to the machine value, and to
//!   unset, never to the stale value of the parent that started the app.
//! * Values travel only inside this process: never in argv, logs, errors or a temp file. A failed
//!   operation says only that it failed.
//! * The re-read at startup ([`UserEnv::refresh_at_startup`]) runs beside the rest of startup; every
//!   CLI launch waits for it at the [`gate`], so no child starts with stale connection values.
//!   Running CLIs keep the environment they were launched with.

pub mod connection;
pub mod gate;
pub mod http;
#[cfg(windows)]
pub mod registry;
pub mod store;

pub use connection::{
    connection_endpoint, test_connection, test_connection_trusting, ConnectionTestResult,
    ConnectionTransport, TransportError, TransportRequest, TransportResponse,
};
pub use gate::{launch_gate, LaunchGate, LaunchHold};
pub use store::{
    ConnectionEnv, EnvApplier, ProcessEnv, Snapshot, UnsupportedStore, UserEnvError, UserEnvStore,
    Values, CONNECTION_ENV_KEYS,
};

use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;
use store::{utf16_len, MAX_VALUE_UNITS};

/// Why a save was refused or failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    /// Not Windows.
    #[error("Windows is required.")]
    Unsupported,
    /// A key that is not one of the three, or a value that is not a string, is too long, or holds a
    /// NUL, CR or LF.
    #[error("Invalid environment variable.")]
    Invalid,
    #[error("{0}")]
    Failed(#[from] UserEnvError),
}

/// What one transaction asks of the store.
#[derive(Clone, Copy)]
enum Request<'a> {
    Read,
    Write { key: &'static str, value: &'a str },
}

pub struct UserEnv {
    store: Arc<dyn UserEnvStore>,
    applier: Arc<dyn EnvApplier>,
    transport: Arc<dyn ConnectionTransport>,
    /// Whether this platform has a user environment to manage.
    supported: bool,
    /// What the startup refresh holds shut: the gate of the process, unless a test gives its own.
    gate: LaunchGate,
    runtime: Option<tokio::runtime::Handle>,
    /// `managedKeys`: the keys this process has taken part in. Held for the whole of a transaction,
    /// which is what serialises them.
    managed: tokio::sync::Mutex<HashSet<&'static str>>,
}

impl UserEnv {
    /// The real thing: the registry on Windows, nothing elsewhere. Call inside a Tokio runtime (the
    /// startup refresh spawns onto it).
    pub fn native() -> Self {
        #[cfg(windows)]
        let (store, supported): (Arc<dyn UserEnvStore>, bool) =
            (Arc::new(registry::WindowsRegistry::system()), true);
        #[cfg(not(windows))]
        let (store, supported): (Arc<dyn UserEnvStore>, bool) = (Arc::new(UnsupportedStore), false);
        Self::new(store, Arc::new(ProcessEnv), supported)
    }

    /// No user environment, as on every system but Windows: nothing is read, written or applied.
    /// What a test uses where the real registry must not be touched.
    pub fn unsupported() -> Self {
        Self::new(Arc::new(UnsupportedStore), Arc::new(ProcessEnv), false)
    }

    /// A user environment over any store (tests).
    pub fn new(
        store: Arc<dyn UserEnvStore>,
        applier: Arc<dyn EnvApplier>,
        supported: bool,
    ) -> Self {
        Self {
            store,
            applier,
            transport: Arc::new(http::HttpTransport::new()),
            supported,
            gate: launch_gate().clone(),
            runtime: tokio::runtime::Handle::try_current().ok(),
            managed: tokio::sync::Mutex::new(HashSet::new()),
        }
    }

    /// The same, testing connections through `transport`.
    pub fn with_transport(mut self, transport: Arc<dyn ConnectionTransport>) -> Self {
        self.transport = transport;
        self
    }

    /// The same, holding `gate` instead of the gate of the process while it refreshes at startup.
    pub fn with_gate(mut self, gate: LaunchGate) -> Self {
        self.gate = gate;
        self
    }

    pub fn supported(&self) -> bool {
        self.supported
    }

    /// `transact`: one serialised round trip to the store.
    async fn transact(&self, request: Request<'_>) -> Result<ConnectionEnv, UserEnvError> {
        let mut managed = self.managed.lock().await;
        let store = Arc::clone(&self.store);
        let write = match request {
            Request::Read => None,
            Request::Write { key, value } => Some((key, value.to_owned())),
        };
        let snapshot = tokio::task::spawn_blocking(move || {
            if let Some((key, value)) = &write {
                store.write(key, value)?;
                store.broadcast_change();
            }
            store.read()
        })
        .await
        .map_err(|_| UserEnvError)??;

        if let Request::Write { key, .. } = request {
            managed.insert(key);
        }
        for (index, key) in CONNECTION_ENV_KEYS.iter().copied().enumerate() {
            if snapshot.values[index].is_some() {
                managed.insert(key);
            }
            if !managed.contains(key) {
                continue; // Preserve intentionally inherited process-only values.
            }
            let value = snapshot.values[index]
                .as_deref()
                .or(snapshot.machine[index].as_deref());
            self.applier.set(key, value);
        }
        Ok(ConnectionEnv::from_values(&snapshot.values))
    }

    /// `getWindowsUserEnv`: `None` where there is no Windows user environment, else the three
    /// values (empty where unset).
    pub async fn get(&self) -> Result<Option<ConnectionEnv>, UserEnvError> {
        if !self.supported {
            return Ok(None);
        }
        self.transact(Request::Read).await.map(Some)
    }

    /// `saveWindowsUserEnv(key, value)`. The arguments are the raw payload values: a key that is
    /// not one of the three, a value that is not a string, longer than 32760 UTF-16 units, or with
    /// a NUL, CR or LF, never reaches the store.
    pub async fn save(&self, key: &Value, value: &Value) -> Result<(), SaveError> {
        if !self.supported {
            return Err(SaveError::Unsupported);
        }
        let key = key.as_str().and_then(|key| {
            CONNECTION_ENV_KEYS
                .iter()
                .copied()
                .find(|known| *known == key)
        });
        let value = value.as_str();
        let (Some(key), Some(value)) = (key, value) else {
            return Err(SaveError::Invalid);
        };
        if utf16_len(value) > MAX_VALUE_UNITS || value.contains(['\0', '\r', '\n']) {
            return Err(SaveError::Invalid);
        }
        self.transact(Request::Write { key, value }).await?;
        Ok(())
    }

    /// `refreshWindowsUserEnv`: read the user environment again and apply it. Best effort: a
    /// failure is logged (without any value) and swallowed.
    pub async fn refresh(&self) {
        if !self.supported {
            return;
        }
        if self.transact(Request::Read).await.is_err() {
            tracing::error!("Could not refresh Windows user environment.");
        }
    }

    /// `Claude.holdLaunchesUntil(refreshWindowsUserEnv())` at startup: every CLI launch waits for
    /// the re-read, which itself runs beside the rest of startup. Returns at once.
    pub fn refresh_at_startup(self: &Arc<Self>) {
        if !self.supported {
            return;
        }
        let hold = self.gate.hold();
        let this = Arc::clone(self);
        let work = async move {
            this.refresh().await;
            drop(hold);
        };
        match &self.runtime {
            Some(runtime) => {
                runtime.spawn(work);
            }
            None => {
                tokio::spawn(work);
            }
        }
    }

    /// `TEST_CONNECTION`. `extra_ca_certs` is the `NODE_EXTRA_CA_CERTS` the CLI would get.
    pub async fn test_connection(
        &self,
        values: &ConnectionEnv,
        extra_ca_certs: Option<std::ffi::OsString>,
    ) -> ConnectionTestResult {
        test_connection_trusting(values, extra_ca_certs, self.transport.as_ref()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Duration;

    /// A registry in memory: a user environment and a machine environment, with the calls made on
    /// it recorded in order.
    #[derive(Default)]
    struct FakeStore {
        user: Mutex<HashMap<String, String>>,
        machine: Mutex<HashMap<String, String>>,
        calls: Mutex<Vec<String>>,
        fail: Mutex<bool>,
        delay: Mutex<Option<Duration>>,
    }

    impl FakeStore {
        fn with_user(pairs: &[(&str, &str)]) -> Arc<Self> {
            let store = Self::default();
            for (key, value) in pairs {
                store
                    .user
                    .lock()
                    .unwrap()
                    .insert((*key).to_owned(), (*value).to_owned());
            }
            Arc::new(store)
        }

        fn group(map: &HashMap<String, String>) -> Values {
            let mut values = Values::default();
            for (slot, key) in values.iter_mut().zip(CONNECTION_ENV_KEYS) {
                *slot = map.get(key).cloned();
            }
            values
        }
    }

    impl UserEnvStore for FakeStore {
        fn read(&self) -> Result<Snapshot, UserEnvError> {
            self.calls.lock().unwrap().push("read".into());
            if *self.fail.lock().unwrap() {
                return Err(UserEnvError);
            }
            Ok(Snapshot {
                values: Self::group(&self.user.lock().unwrap()),
                machine: Self::group(&self.machine.lock().unwrap()),
            })
        }

        fn write(&self, key: &str, value: &str) -> Result<(), UserEnvError> {
            self.calls.lock().unwrap().push(format!("write {key}"));
            if *self.fail.lock().unwrap() {
                return Err(UserEnvError);
            }
            if let Some(delay) = *self.delay.lock().unwrap() {
                std::thread::sleep(delay);
            }
            let mut user = self.user.lock().unwrap();
            if value.is_empty() {
                user.remove(key);
            } else {
                user.insert(key.to_owned(), value.to_owned());
            }
            Ok(())
        }

        fn broadcast_change(&self) {
            self.calls.lock().unwrap().push("broadcast".into());
        }
    }

    /// The process environment of the test, as a map the test owns.
    #[derive(Default)]
    struct FakeProcessEnv {
        vars: Mutex<HashMap<String, String>>,
    }

    impl FakeProcessEnv {
        fn with(pairs: &[(&str, &str)]) -> Arc<Self> {
            let env = Self::default();
            for (key, value) in pairs {
                env.vars
                    .lock()
                    .unwrap()
                    .insert((*key).to_owned(), (*value).to_owned());
            }
            Arc::new(env)
        }

        fn get(&self, key: &str) -> Option<String> {
            self.vars.lock().unwrap().get(key).cloned()
        }
    }

    impl EnvApplier for FakeProcessEnv {
        fn set(&self, key: &str, value: Option<&str>) {
            let mut vars = self.vars.lock().unwrap();
            match value {
                Some(value) => vars.insert(key.to_owned(), value.to_owned()),
                None => vars.remove(key),
            };
        }
    }

    fn registry_with_values() -> Arc<FakeStore> {
        FakeStore::with_user(&[
            ("ANTHROPIC_AUTH_TOKEN", "existing-secret"),
            ("ANTHROPIC_BASE_URL", "https://office.example"),
            ("ANTHROPIC_MODEL", "model"),
            ("OTHER_ENV", "preserve-me"),
        ])
    }

    fn user_env(store: &Arc<FakeStore>, process: &Arc<FakeProcessEnv>) -> Arc<UserEnv> {
        Arc::new(UserEnv::new(store.clone(), process.clone(), true).with_gate(LaunchGate::new()))
    }

    #[tokio::test]
    async fn reads_existing_user_values_and_updates_the_environment_inherited_by_new_cli_children()
    {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let env = user_env(&store, &process);
        let values = env.get().await.unwrap().expect("supported");
        assert_eq!(values.auth_token, "existing-secret");
        assert_eq!(values.base_url, "https://office.example");
        assert_eq!(values.model, "model");
        assert_eq!(
            process.get("ANTHROPIC_BASE_URL").as_deref(),
            Some("https://office.example")
        );
        // Only the three managed keys are ever applied.
        assert_eq!(process.get("OTHER_ENV"), None);
        assert_eq!(*store.calls.lock().unwrap(), ["read"]);
    }

    #[tokio::test]
    async fn writes_only_the_requested_key_and_preserves_unicode_quotes_percent_and_shell_syntax() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let env = user_env(&store, &process);
        let value = "fixture \u{e7} %PATH% \"quoted\" $() ` & |";
        env.save(&json!("ANTHROPIC_AUTH_TOKEN"), &json!(value))
            .await
            .unwrap();
        let user = store.user.lock().unwrap();
        assert_eq!(user["ANTHROPIC_AUTH_TOKEN"], value);
        assert_eq!(user["OTHER_ENV"], "preserve-me");
        assert_eq!(user["ANTHROPIC_BASE_URL"], "https://office.example");
        assert_eq!(process.get("ANTHROPIC_AUTH_TOKEN").as_deref(), Some(value));
    }

    // Write, then tell the running programs, then read back: the helper's order.
    #[tokio::test]
    async fn a_save_writes_broadcasts_and_then_reads_back() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let env = user_env(&store, &process);
        env.save(&json!("ANTHROPIC_MODEL"), &json!("m2"))
            .await
            .unwrap();
        assert_eq!(
            *store.calls.lock().unwrap(),
            ["write ANTHROPIC_MODEL", "broadcast", "read"]
        );
    }

    #[tokio::test]
    async fn clears_a_user_value_without_resurrecting_the_stale_parent_value_falling_back_only_to_machine(
    ) {
        let store = registry_with_values();
        let process = FakeProcessEnv::with(&[("ANTHROPIC_AUTH_TOKEN", "stale-parent")]);
        let env = user_env(&store, &process);
        env.save(&json!("ANTHROPIC_AUTH_TOKEN"), &json!(""))
            .await
            .unwrap();
        assert_eq!(process.get("ANTHROPIC_AUTH_TOKEN"), None);

        store
            .machine
            .lock()
            .unwrap()
            .insert("ANTHROPIC_MODEL".into(), "machine-model".into());
        env.save(&json!("ANTHROPIC_MODEL"), &json!(""))
            .await
            .unwrap();
        assert_eq!(
            process.get("ANTHROPIC_MODEL").as_deref(),
            Some("machine-model")
        );
        assert!(!store.user.lock().unwrap().contains_key("ANTHROPIC_MODEL"));
    }

    // A variable only this process was given (exported by whatever started the app) is not the
    // user environment's to remove, until the user environment takes part in it.
    #[tokio::test]
    async fn preserves_intentionally_inherited_process_only_values() {
        let store = FakeStore::with_user(&[]);
        let process = FakeProcessEnv::with(&[("ANTHROPIC_BASE_URL", "http://inherited")]);
        let env = user_env(&store, &process);
        env.refresh().await;
        assert_eq!(
            process.get("ANTHROPIC_BASE_URL").as_deref(),
            Some("http://inherited")
        );

        // Once the user environment holds it, it is managed from then on...
        store
            .user
            .lock()
            .unwrap()
            .insert("ANTHROPIC_BASE_URL".into(), "http://from-registry".into());
        env.refresh().await;
        assert_eq!(
            process.get("ANTHROPIC_BASE_URL").as_deref(),
            Some("http://from-registry")
        );
        // ...so deleting it there deletes it here too.
        store.user.lock().unwrap().remove("ANTHROPIC_BASE_URL");
        env.refresh().await;
        assert_eq!(process.get("ANTHROPIC_BASE_URL"), None);
    }

    #[tokio::test]
    async fn rejects_invalid_input_before_the_store_is_touched() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let env = user_env(&store, &process);
        let long = "x".repeat(32761);
        for (key, value) in [
            (json!("PATH"), json!("bad")),
            (json!("ANTHROPIC_AUTH_TOKEN"), json!("with\nnewline")),
            (json!("ANTHROPIC_AUTH_TOKEN"), json!("with\rreturn")),
            (json!("ANTHROPIC_AUTH_TOKEN"), json!("with\0nul")),
            (json!("ANTHROPIC_MODEL"), json!(long)),
            (json!("ANTHROPIC_MODEL"), json!(42)),
            (json!("ANTHROPIC_MODEL"), json!(null)),
            (json!(null), json!("v")),
            (json!(["ANTHROPIC_MODEL"]), json!("v")),
        ] {
            assert_eq!(
                env.save(&key, &value).await,
                Err(SaveError::Invalid),
                "{key} {value}"
            );
        }
        assert_eq!(
            SaveError::Invalid.to_string(),
            "Invalid environment variable."
        );
        assert!(store.calls.lock().unwrap().is_empty());
        // The longest value that is allowed.
        env.save(&json!("ANTHROPIC_MODEL"), &json!("x".repeat(32760)))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn does_not_expose_native_errors_and_keeps_accepting_saves_after_a_failure() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let env = user_env(&store, &process);
        *store.fail.lock().unwrap() = true;
        let error = env
            .save(&json!("ANTHROPIC_MODEL"), &json!("new"))
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Windows user environment operation failed."
        );
        // Nothing was applied for a failed operation.
        assert_eq!(process.get("ANTHROPIC_MODEL"), None);

        *store.fail.lock().unwrap() = false;
        env.save(&json!("ANTHROPIC_MODEL"), &json!("retry"))
            .await
            .unwrap();
        assert_eq!(store.user.lock().unwrap()["ANTHROPIC_MODEL"], "retry");
        assert_eq!(process.get("ANTHROPIC_MODEL").as_deref(), Some("retry"));
    }

    #[tokio::test]
    async fn serializes_saves_so_the_last_edit_wins() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        // The first save is slow in the store; the second must still land after it.
        *store.delay.lock().unwrap() = Some(Duration::from_millis(80));
        let env = user_env(&store, &process);
        let first = {
            let env = Arc::clone(&env);
            tokio::spawn(async move { env.save(&json!("ANTHROPIC_MODEL"), &json!("first")).await })
        };
        // Let the first one take its turn.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let last = {
            let env = Arc::clone(&env);
            tokio::spawn(async move { env.save(&json!("ANTHROPIC_MODEL"), &json!("last")).await })
        };
        first.await.unwrap().unwrap();
        last.await.unwrap().unwrap();
        assert_eq!(store.user.lock().unwrap()["ANTHROPIC_MODEL"], "last");
        assert_eq!(process.get("ANTHROPIC_MODEL").as_deref(), Some("last"));
        let writes: Vec<_> = store
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("write") || *c == "read")
            .cloned()
            .collect();
        assert_eq!(
            writes,
            [
                "write ANTHROPIC_MODEL",
                "read",
                "write ANTHROPIC_MODEL",
                "read"
            ],
            "the second transaction began only after the first finished"
        );
    }

    #[tokio::test]
    async fn does_not_read_or_mutate_a_different_env_store_on_other_platforms() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let env = UserEnv::new(store.clone(), process.clone(), false);
        assert_eq!(env.get().await, Ok(None));
        assert_eq!(
            env.save(&json!("ANTHROPIC_MODEL"), &json!("no")).await,
            Err(SaveError::Unsupported)
        );
        assert_eq!(SaveError::Unsupported.to_string(), "Windows is required.");
        env.refresh().await;
        assert!(store.calls.lock().unwrap().is_empty());
        assert_eq!(process.get("ANTHROPIC_MODEL"), None);
    }

    #[tokio::test]
    async fn a_failed_refresh_is_swallowed() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        *store.fail.lock().unwrap() = true;
        let env = user_env(&store, &process);
        env.refresh().await;
        assert_eq!(process.get("ANTHROPIC_BASE_URL"), None);
    }

    #[tokio::test]
    async fn the_startup_refresh_holds_launches_until_it_is_done() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        *store.delay.lock().unwrap() = None;
        let gate = LaunchGate::new();
        let env =
            Arc::new(UserEnv::new(store.clone(), process.clone(), true).with_gate(gate.clone()));

        env.refresh_at_startup();
        assert_eq!(gate.holds(), 1);
        tokio::time::timeout(Duration::from_secs(10), gate.wait())
            .await
            .expect("the gate opened");
        assert_eq!(gate.holds(), 0);
        assert_eq!(
            process.get("ANTHROPIC_AUTH_TOKEN").as_deref(),
            Some("existing-secret"),
            "a launch that waited sees the refreshed values"
        );
    }

    #[tokio::test]
    async fn the_startup_refresh_holds_nothing_where_there_is_nothing_to_read() {
        let (store, process) = (registry_with_values(), FakeProcessEnv::with(&[]));
        let gate = LaunchGate::new();
        let env = Arc::new(UserEnv::new(store.clone(), process, false).with_gate(gate.clone()));
        env.refresh_at_startup();
        assert_eq!(gate.holds(), 0);
        assert!(store.calls.lock().unwrap().is_empty());
    }
}
