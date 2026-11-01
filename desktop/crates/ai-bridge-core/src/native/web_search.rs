//! Where `web_search` sends its query, and the optional key it sends with it.
//!
//! The provider choice is global and lives in `native-web-search.json`; it is never read from a
//! project. A missing file means Exa, so search works on a clean install without a key. A file that
//! cannot be read or names anything this version does not know means off and one notice, never a
//! guess, and it is not rewritten until the user chooses.
//!
//! A key belongs to one provider. It is written to the host's secret store when there is one, and
//! otherwise to the `keys` object of the same file (mode 0600 on Unix). Neither the public view
//! nor the tool approval ever carries the key itself.

use crate::credential_store::{check_blob, CredentialStore, CredentialStoreKind};
use crate::Paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A closed list. There is no user-supplied endpoint and no provider the core does not name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Exa,
    Tavily,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Self::Exa => "exa",
            Self::Tavily => "tavily",
        }
    }

    /// The name the approval card says; a brand name is not translated.
    pub fn name(self) -> &'static str {
        match self {
            Self::Exa => "Exa",
            Self::Tavily => "Tavily",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "exa" => Some(Self::Exa),
            "tavily" => Some(Self::Tavily),
            _ => None,
        }
    }
}

/// The fixed endpoints. The tool takes them from its context so a test can point them at a local
/// listener; production always uses the literal https addresses below.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub exa_mcp: String,
    pub exa_search: String,
    pub tavily_search: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            exa_mcp: "https://mcp.exa.ai/mcp".into(),
            exa_search: "https://api.exa.ai/search".into(),
            tavily_search: "https://api.tavily.com/search".into(),
        }
    }
}

impl Endpoints {
    /// The endpoint one provider request goes to. Exa uses its MCP endpoint without a key and its
    /// REST search endpoint with one.
    pub fn for_provider(&self, provider: Provider, keyed: bool) -> &str {
        match provider {
            Provider::Exa if keyed => &self.exa_search,
            Provider::Exa => &self.exa_mcp,
            Provider::Tavily => &self.tavily_search,
        }
    }
}

/// One search the tool may run: the provider, its optional key and where it goes.
#[derive(Clone, Debug)]
pub struct Search {
    pub provider: Provider,
    pub key: Option<String>,
    pub endpoints: Endpoints,
}

impl Search {
    pub fn endpoint(&self) -> &str {
        self.endpoints
            .for_provider(self.provider, self.key.is_some())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Off,
    On(Provider),
}

const NOTICE: &str = "native-web-search.json is unreadable or names an unknown provider. Web search is off until you choose a provider.";
const FILE_NAME: &str = "native-web-search.json";
/// The secret-store target of one provider's key: app-owned, never a path.
const CREDENTIAL_PREFIX: &str = "ai-bridge/web-search/";

pub struct WebSearch {
    path: PathBuf,
    store: Mutex<Option<Arc<dyn CredentialStore>>>,
    /// One writer at a time, so two settings actions cannot interleave their read and write.
    gate: Mutex<()>,
}

impl WebSearch {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join(FILE_NAME))
    }

    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            store: Mutex::new(None),
            gate: Mutex::new(()),
        }
    }

    /// The host decides where a key can live; the core never guesses a platform.
    pub fn set_credential_store(&self, store: Arc<dyn CredentialStore>) {
        *lock(&self.store) = Some(store);
    }

    fn store(&self) -> Option<Arc<dyn CredentialStore>> {
        lock(&self.store).clone()
    }

    /// Only a real secret store is used. A file-only host keeps the key in this file instead.
    fn store_has_secrets(&self) -> bool {
        self.store()
            .is_some_and(|store| store.kind() == CredentialStoreKind::WindowsCredentialManager)
    }

    fn target(provider: Provider) -> String {
        format!("{CREDENTIAL_PREFIX}{}", provider.id())
    }

    /// The file as this version reads it. A missing file is the documented default; anything else
    /// that cannot be read is an error and never becomes a provider choice.
    fn read(&self) -> Result<Value, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| NOTICE.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(json!({"provider":"exa"}))
            }
            Err(_) => Err(NOTICE.to_string()),
        }
    }

    fn choose(&self) -> Result<Choice, String> {
        let value = self.read()?;
        let provider = value
            .as_object()
            .and_then(|object| object.get("provider"))
            .and_then(Value::as_str)
            .ok_or_else(|| NOTICE.to_string())?;
        match provider {
            "off" => Ok(Choice::Off),
            other => Provider::parse(other)
                .map(Choice::On)
                .ok_or_else(|| NOTICE.to_string()),
        }
    }

    /// The stored key of one provider, when the host's store holds one.
    fn key(&self, provider: Provider) -> Result<Option<String>, String> {
        if self.store_has_secrets() {
            let store = self.store().ok_or("This host has no secret store")?;
            return store
                .get(&Self::target(provider))
                .map(|key| key.filter(|key| !key.is_empty()));
        }
        let value = self.read()?;
        Ok(value["keys"][provider.id()]
            .as_str()
            .filter(|key| !key.is_empty())
            .map(str::to_owned))
    }

    /// The key location as the settings row states it.
    fn location(&self) -> &'static str {
        if self.store_has_secrets() {
            "windows_credential_manager"
        } else {
            "file_private"
        }
    }

    /// The settings view: the choice, whether a key resolves and where a key lives. Never a key.
    pub fn view(&self) -> Value {
        let choice = self.choose();
        let notice = choice.as_ref().err().cloned();
        match choice.unwrap_or(Choice::Off) {
            Choice::Off => json!({
                "provider":"off",
                "hasKey":false,
                "keyLocation":self.location(),
                "notice":notice,
            }),
            Choice::On(provider) => {
                let key = self.key(provider);
                let readable = key.is_ok();
                json!({
                    "provider":provider.id(),
                    "hasKey":key.ok().flatten().is_some(),
                    "keyLocation":if readable { self.location() } else { "unknown" },
                    "notice":notice,
                })
            }
        }
    }

    /// What one tool call uses right now. `None` is off; a store that cannot be read leaves the
    /// search keyless instead of inventing one.
    pub fn search(&self) -> Option<Search> {
        let Choice::On(provider) = self.choose().ok()? else {
            return None;
        };
        Some(Search {
            provider,
            key: self.key(provider).ok().flatten(),
            endpoints: Endpoints::default(),
        })
    }

    /// Save the user's provider choice. This is the only thing that rewrites a broken file.
    pub fn update(&self, provider: &str) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let chosen = match provider {
            "off" => Choice::Off,
            other => Choice::On(Provider::parse(other).ok_or("Unknown web search provider.")?),
        };
        // Keys an earlier host kept in the file stay where they are; this action only changes the
        // provider.
        let mut body = json!({
            "provider":match chosen { Choice::Off => "off", Choice::On(provider) => provider.id() }
        });
        if let Ok(existing) = self.read() {
            if existing["keys"]
                .as_object()
                .is_some_and(|keys| !keys.is_empty())
            {
                body["keys"] = existing["keys"].clone();
            }
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// Save or clear the selected provider's key. A store failure is an error and never falls back
    /// to writing the key to the file.
    pub fn set_key(&self, secret: Option<&str>) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let Choice::On(provider) = self
            .choose()
            .map_err(|_| "Choose a web search provider before saving a key.".to_string())?
        else {
            return Err("Choose a web search provider before saving a key.".into());
        };
        match secret {
            Some(secret) => {
                let secret = secret.trim();
                if secret.is_empty() {
                    return Err("The web search key is empty.".into());
                }
                check_blob(secret)?;
                if self.store_has_secrets() {
                    let store = self.store().ok_or("This host has no secret store")?;
                    store.set(&Self::target(provider), secret)?;
                } else {
                    let mut body = self.writable();
                    if !body["keys"].is_object() {
                        body["keys"] = json!({});
                    }
                    body["keys"][provider.id()] = json!(secret);
                    self.write(&body)?;
                }
            }
            None => {
                if self.store_has_secrets() {
                    let store = self.store().ok_or("This host has no secret store")?;
                    store.delete(&Self::target(provider))?;
                } else {
                    let mut body = self.writable();
                    if let Some(keys) = body["keys"].as_object_mut() {
                        keys.remove(provider.id());
                        if keys.is_empty() {
                            body.as_object_mut().unwrap().remove("keys");
                        }
                    }
                    self.write(&body)?;
                }
            }
        }
        Ok(self.view())
    }

    /// The file as a key write may replace it: a valid choice is kept, keys are kept, and a file
    /// this version could not read is discarded (the user's key action is the fresh start).
    fn writable(&self) -> Value {
        match self.read() {
            Ok(value) if value.is_object() => value,
            _ => json!({"provider":"exa"}),
        }
    }

    /// Atomic write in the style of `native-skills.json`: a private temporary file then a rename.
    fn write(&self, value: &Value) -> Result<(), String> {
        std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))
            .map_err(|_| "Could not save the web search settings.".to_owned())?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let body = value.to_string();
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
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temp, &self.path)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&temp);
            return Err("Could not save the web search settings.".into());
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credential_store::FakeCredentialStore;

    #[test]
    fn a_missing_file_means_exa_and_a_known_choice_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let search = WebSearch::at(&dir.path().join(FILE_NAME));
        assert_eq!(search.choose().unwrap(), Choice::On(Provider::Exa));
        assert!(search.search().is_some());
        let view = search.update("tavily").unwrap();
        assert_eq!(view["provider"], "tavily");
        assert_eq!(view["keyLocation"], "file_private");
        assert_eq!(search.search().unwrap().provider, Provider::Tavily);
        search.update("off").unwrap();
        assert_eq!(search.choose().unwrap(), Choice::Off);
        assert!(search.search().is_none());
    }

    #[test]
    fn a_broken_or_unknown_file_is_off_with_a_notice_and_is_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        for body in ["not json", "{\"provider\":\"bing\"}", "{}", "[]"] {
            std::fs::write(&path, body).unwrap();
            let search = WebSearch::at(&path);
            assert_eq!(search.choose().unwrap_err(), NOTICE);
            let view = search.view();
            assert_eq!(view["provider"], "off");
            assert_eq!(view["notice"], NOTICE);
            // Reading never rewrites: the user's file is exactly as it was.
            assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
        }
        // Only the explicit choice replaces it.
        WebSearch::at(&path).update("exa").unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            json!({"provider":"exa"})
        );
    }

    #[test]
    fn a_file_only_host_writes_the_key_under_keys_and_the_view_never_carries_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let search = WebSearch::at(&path);
        search.set_credential_store(Arc::new(FakeCredentialStore::new(
            CredentialStoreKind::File,
        )));
        search.update("exa").unwrap();
        let view = search.set_key(Some("exa-secret")).unwrap();
        assert_eq!(view["hasKey"], json!(true));
        assert!(!view.to_string().contains("exa-secret"));
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(stored["keys"]["exa"], "exa-secret");
        assert_eq!(search.search().unwrap().key.as_deref(), Some("exa-secret"));
        // Clearing removes the key and leaves the choice.
        let view = search.set_key(None).unwrap();
        assert_eq!(view["hasKey"], json!(false));
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(stored.get("keys").is_none());
        assert_eq!(stored["provider"], "exa");
    }

    #[test]
    fn a_secret_store_holds_the_key_and_its_failure_never_writes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let search = WebSearch::at(&path);
        let store = Arc::new(FakeCredentialStore::new(
            CredentialStoreKind::WindowsCredentialManager,
        ));
        search.set_credential_store(store.clone());
        search.update("tavily").unwrap();
        let view = search.set_key(Some("tavily-secret")).unwrap();
        assert_eq!(view["hasKey"], json!(true));
        assert_eq!(view["keyLocation"], "windows_credential_manager");
        assert_eq!(
            store.stored("ai-bridge/web-search/tavily").as_deref(),
            Some("tavily-secret")
        );
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("tavily-secret"));

        // A refusing store is an error, and the file keeps exactly what it had.
        let before = std::fs::read_to_string(&path).unwrap();
        store.fail("the store is closed");
        assert!(search.set_key(Some("second-secret")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(search.set_key(None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn one_key_never_reaches_another_provider() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let search = WebSearch::at(&path);
        search.update("exa").unwrap();
        search.set_key(Some("exa-secret")).unwrap();
        search.update("tavily").unwrap();
        assert_eq!(search.view()["hasKey"], json!(false));
        assert!(search.search().unwrap().key.is_none());
    }
}
