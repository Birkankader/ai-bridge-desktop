//! Jira and Bitbucket Data Center: the connection to each server, kept for the board.
//!
//! There is no official CLI for Bitbucket Data Center, and Atlassian's `acli` serves Jira Cloud
//! only, so the reference interface is each product's documented REST API (Jira `/rest/api/2`,
//! Bitbucket `/rest/api/1.0`) with a personal access token sent as `Authorization: Bearer`. What a
//! server answers goes to the webview as it came (the original-data rule); this module adds only
//! words for the failures.
//!
//! `~/.ai-bridge/atlassian.json` holds each server's address and, on a host with no secret store,
//! its token (mode 0600 on Unix). On Windows the tokens are in Credential Manager under
//! `ai-bridge/atlassian/<product>`. The file is global only: a project is never read.

pub mod agent_tools;
pub mod bitbucket;
pub mod client;
pub mod jira;
pub mod remote;
pub mod reviews;
pub mod work;

#[cfg(test)]
mod tests;

use crate::credential_store::{check_blob, CredentialStore, CredentialStoreKind};
use crate::paths::Paths;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const FILE_NAME: &str = "atlassian.json";
/// The secret-store target of one product's token: app-owned, never a path.
const CREDENTIAL_PREFIX: &str = "ai-bridge/atlassian/";
const NOTICE: &str = "atlassian.json is unreadable. Jira and Bitbucket stay disconnected until you save an address again.";
const MAX_URL: usize = 2048;

/// The two servers the board talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Product {
    Jira,
    Bitbucket,
}

impl Product {
    pub const ALL: [Product; 2] = [Product::Jira, Product::Bitbucket];

    pub fn id(self) -> &'static str {
        match self {
            Product::Jira => "jira",
            Product::Bitbucket => "bitbucket",
        }
    }

    /// Brand names, as an error sentence names them.
    pub fn name(self) -> &'static str {
        match self {
            Product::Jira => "Jira",
            Product::Bitbucket => "Bitbucket",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|product| product.id() == id)
    }
}

/// One server as the requests need it: where it is and the token, when there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub product: Product,
    /// The address without a trailing slash, with its context path (`https://host/jira`).
    pub base: String,
    pub token: Option<String>,
}

/// The address as the file keeps it: http(s), a host, no user name or password, no query or
/// fragment, no trailing slash. A context path (`/jira`) is kept: a Data Center server often has one.
pub fn server_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAX_URL {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}

/// The board's saved choices. `jql: None` means [`jira::DEFAULT_JQL`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardView {
    pub jql: Option<String>,
    pub board_id: Option<u64>,
}

pub struct Atlassian {
    path: PathBuf,
    store: Mutex<Option<Arc<dyn CredentialStore>>>,
    /// One writer at a time, so two settings actions cannot interleave their read and write.
    gate: Mutex<()>,
}

impl Atlassian {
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

    /// The host decides where a token can live; the core never guesses a platform.
    pub fn set_credential_store(&self, store: Arc<dyn CredentialStore>) {
        *lock(&self.store) = Some(store);
    }

    fn store(&self) -> Option<Arc<dyn CredentialStore>> {
        lock(&self.store).clone()
    }

    /// Only a real secret store is used. A file-only host keeps the token in this file instead.
    fn store_has_secrets(&self) -> bool {
        self.store()
            .is_some_and(|store| store.kind() == CredentialStoreKind::WindowsCredentialManager)
    }

    fn target(product: Product) -> String {
        format!("{CREDENTIAL_PREFIX}{}", product.id())
    }

    /// The file as this version reads it. A missing file is "nothing connected"; anything else
    /// that cannot be read is the notice and never becomes an address.
    fn read(&self) -> Result<Value, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(value) if value.is_object() => Ok(value),
                _ => Err(NOTICE.to_string()),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
            Err(_) => Err(NOTICE.to_string()),
        }
    }

    /// The saved address of one product, when the file names a valid one.
    fn url_in(value: &Value, product: Product) -> Option<String> {
        value[product.id()]["url"].as_str().and_then(server_url)
    }

    fn token(&self, product: Product) -> Result<Option<String>, String> {
        if self.store_has_secrets() {
            let store = self.store().ok_or("This host has no secret store")?;
            return store
                .get(&Self::target(product))
                .map(|token| token.filter(|token| !token.is_empty()));
        }
        let value = self.read()?;
        Ok(value["tokens"][product.id()]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_owned))
    }

    fn location(&self) -> &'static str {
        if self.store_has_secrets() {
            "windows_credential_manager"
        } else {
            "file_private"
        }
    }

    /// The settings view: each server's address, whether it holds a token and where tokens live.
    /// Never a token.
    pub fn view(&self) -> Value {
        let file = self.read();
        let notice = file.as_ref().err().cloned();
        let file = file.unwrap_or_else(|_| json!({}));
        let mut readable = true;
        let mut view = Map::new();
        for product in Product::ALL {
            let has_token = match self.token(product) {
                Ok(token) => token.is_some(),
                Err(_) => {
                    readable = false;
                    false
                }
            };
            let mut entry = json!({"url":Self::url_in(&file, product),"hasToken":has_token});
            if product == Product::Jira {
                let board = Self::board_view(&file);
                entry["jql"] = json!(board.jql);
                entry["boardId"] = json!(board.board_id);
            } else {
                entry["autoReview"] = json!(Self::auto_review_in(&file));
            }
            view.insert(product.id().into(), entry);
        }
        view.insert(
            "tokenLocation".into(),
            json!(if readable { self.location() } else { "unknown" }),
        );
        view.insert("notice".into(), json!(notice));
        Value::Object(view)
    }

    /// The board's saved question and board, as the file states them. A value this version cannot
    /// use is left out (the default question, no board), never guessed at.
    fn board_view(file: &Value) -> BoardView {
        let jira = &file["jira"];
        BoardView {
            jql: jira["jql"]
                .as_str()
                .map(str::trim)
                .filter(|jql| !jql.is_empty())
                .map(str::to_owned),
            board_id: jira["boardId"].as_u64().filter(|id| *id > 0),
        }
    }

    /// What the board asks now: the saved question or the default, and the saved board.
    pub fn board(&self) -> Result<BoardView, String> {
        Ok(Self::board_view(&self.read()?))
    }

    /// Save the board's question (`jql`: a string, or null for the default) and its board
    /// (`boardId`: a number, or null for none). Either may be left out; the other stays.
    pub fn update_board(&self, changes: &Value) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let changes = changes
            .as_object()
            .ok_or("The board settings must be an object.")?;
        let mut body = self.writable();
        if !body["jira"].is_object() {
            return Err("Add the Jira address in Settings › Integrations first.".into());
        }
        if let Some(value) = changes.get("jql") {
            match value {
                Value::Null => {
                    body["jira"].as_object_mut().unwrap().remove("jql");
                }
                Value::String(text) if text.trim().is_empty() => {
                    body["jira"].as_object_mut().unwrap().remove("jql");
                }
                Value::String(text) => {
                    let jql = jira::jql_or_default(Some(text))?;
                    body["jira"]["jql"] = json!(jql);
                }
                _ => return Err("jql must be a string or null.".into()),
            }
        }
        if let Some(value) = changes.get("boardId") {
            match value {
                Value::Null => {
                    body["jira"].as_object_mut().unwrap().remove("boardId");
                }
                value => {
                    let id = value
                        .as_u64()
                        .filter(|id| *id > 0)
                        .ok_or("boardId must be a board number or null.")?;
                    body["jira"]["boardId"] = json!(id);
                }
            }
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// Whether the app reviews the user's open pull requests by itself. On unless the user turned
    /// it off: only `false` in the file means off.
    fn auto_review_in(file: &Value) -> bool {
        file["bitbucket"]["autoReview"] != false
    }

    /// See [`Self::auto_review_in`]. A file that cannot be read reviews nothing by itself.
    pub fn auto_review(&self) -> bool {
        self.read().is_ok_and(|file| Self::auto_review_in(&file))
    }

    /// Turn the automatic review of pull requests on or off. Only "off" is written.
    pub fn set_auto_review(&self, enabled: bool) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let mut body = self.writable();
        let Some(bitbucket) = body["bitbucket"].as_object_mut() else {
            return Err("Add the Bitbucket address in Settings › Integrations first.".into());
        };
        if enabled {
            bitbucket.remove("autoReview");
        } else {
            bitbucket.insert("autoReview".into(), json!(false));
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// What a request to one product needs right now, or why there is nothing to ask.
    pub fn server(&self, product: Product) -> Result<Server, String> {
        let file = self.read()?;
        let base = Self::url_in(&file, product).ok_or_else(|| {
            format!(
                "{} is not connected: add its address in Settings › Integrations.",
                product.name()
            )
        })?;
        Ok(Server {
            product,
            base,
            token: self.token(product)?,
        })
    }

    /// Save one product's address (`url`, null or empty to forget it). This is the only thing
    /// that rewrites a broken file, which then starts empty.
    pub fn update(&self, product: Product, url: Option<&str>) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let mut body = self.writable();
        match url.map(str::trim).filter(|url| !url.is_empty()) {
            Some(url) => {
                let url = server_url(url).ok_or(
                    "The address must be an http or https address with no user name, query or fragment.",
                )?;
                // The board's saved question and board stay with a new address.
                if !body[product.id()].is_object() {
                    body[product.id()] = json!({});
                }
                body[product.id()]["url"] = json!(url);
            }
            None => {
                body.as_object_mut().unwrap().remove(product.id());
            }
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// Save or clear one product's token. A store failure is an error and never falls back to
    /// writing the token to the file.
    pub fn set_token(&self, product: Product, secret: Option<&str>) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        match secret {
            Some(secret) => {
                let secret = secret.trim();
                if secret.is_empty() {
                    return Err("The token is empty.".into());
                }
                check_blob(secret)?;
                if self.store_has_secrets() {
                    let store = self.store().ok_or("This host has no secret store")?;
                    store.set(&Self::target(product), secret)?;
                } else {
                    let mut body = self.writable();
                    if !body["tokens"].is_object() {
                        body["tokens"] = json!({});
                    }
                    body["tokens"][product.id()] = json!(secret);
                    self.write(&body)?;
                }
            }
            None => {
                if self.store_has_secrets() {
                    let store = self.store().ok_or("This host has no secret store")?;
                    store.delete(&Self::target(product))?;
                } else {
                    let mut body = self.writable();
                    if let Some(tokens) = body["tokens"].as_object_mut() {
                        tokens.remove(product.id());
                        if tokens.is_empty() {
                            body.as_object_mut().unwrap().remove("tokens");
                        }
                    }
                    self.write(&body)?;
                }
            }
        }
        Ok(self.view())
    }

    /// The file as a write may replace it: everything this version read is kept (fields it does
    /// not know included); a file it could not read is the fresh start the user's action asked for.
    fn writable(&self) -> Value {
        self.read().unwrap_or_else(|_| json!({}))
    }

    /// Atomic write: a private temporary file then a rename.
    fn write(&self, value: &Value) -> Result<(), String> {
        const FAILED: &str = "Could not save the Jira and Bitbucket settings.";
        std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))
            .map_err(|_| FAILED)?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let body = serde_json::to_string_pretty(value).map_err(|_| FAILED)?;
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
            return Err(FAILED.into());
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
