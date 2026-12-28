//! Jira, Bitbucket and Confluence Data Center: the connection to each server, kept for the board.
//!
//! There is no official CLI for Bitbucket Data Center, and Atlassian's `acli` serves Jira Cloud
//! only, so the reference interface is each product's documented REST API (Jira `/rest/api/2`,
//! Bitbucket `/rest/api/1.0`, Confluence `/rest/api`) with a personal access token sent as
//! `Authorization: Bearer`. What a server answers goes to the webview as it came (the original-data rule); this module adds only
//! words for the failures.
//!
//! `~/.ai-bridge/atlassian.json` holds each server's address and, on a host with no secret store,
//! its token (mode 0600 on Unix). An address the file does not name is the server of the
//! organization the build is made for, when it is made for one ([`Product::default_url`]); one the
//! user cleared is kept as `"url": null` and stays cleared.
//! On Windows the tokens are in Credential Manager under `ai-bridge/atlassian/<product>`. The file
//! is global only: a project is never read.
//!
//! Its `jira` object also keeps the board's saved view: `jql` (absent means the default
//! question), `boardId` (a Jira Software board), `issueSource` (`board` when the issues are the
//! board's own, absent for the search), `sprintId` (the sprint picked among the board's active
//! ones, absent for the first) and `queries` (the saved questions: `id`, `name`, `jql`).

pub mod agent_changes;
pub mod agent_tools;
pub mod attachments;
pub mod bitbucket;
pub mod client;
pub mod confluence;
pub mod explanation_parts;
pub mod explanations;
pub mod jira;
pub mod remote;
pub mod review_repos;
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
const NOTICE: &str = "atlassian.json is unreadable. Jira, Bitbucket and Confluence stay disconnected until you save an address again.";
const MAX_URL: usize = 2048;

/// The servers the board talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Product {
    Jira,
    Bitbucket,
    /// Where the changelog goes ([`confluence`]).
    Confluence,
}

impl Product {
    pub const ALL: [Product; 3] = [Product::Jira, Product::Bitbucket, Product::Confluence];

    pub fn id(self) -> &'static str {
        match self {
            Product::Jira => "jira",
            Product::Bitbucket => "bitbucket",
            Product::Confluence => "confluence",
        }
    }

    /// Brand names, as an error sentence names them.
    pub fn name(self) -> &'static str {
        match self {
            Product::Jira => "Jira",
            Product::Bitbucket => "Bitbucket",
            Product::Confluence => "Confluence",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|product| product.id() == id)
    }

    /// The address used while the user has neither saved nor cleared one, and whether the office
    /// server gave it: the servers of the organization ([`crate::organization::server_of`]), so a new
    /// install there needs only the tokens. Empty without one, which reads as no address.
    pub fn default_url(self) -> (String, bool) {
        crate::organization::server_of(self)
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

/// Where the board's issues come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IssueSource {
    /// The saved question, searched across Jira.
    #[default]
    Query,
    /// The chosen board's own issues: its active sprint's, or the board's when it has no sprint.
    Board,
}

impl IssueSource {
    pub fn id(self) -> &'static str {
        match self {
            IssueSource::Query => "query",
            IssueSource::Board => "board",
        }
    }
}

/// The board's saved choices. `jql: None` means [`jira::DEFAULT_JQL`] for a search and no
/// narrowing for a board's own issues.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardView {
    pub jql: Option<String>,
    pub board_id: Option<u64>,
    /// As it will be used: `Board` only while a board is saved.
    pub source: IssueSource,
    /// The sprint the user picked among a board's active sprints. `None` means the first.
    pub sprint_id: Option<u64>,
    /// Only the issues assigned to the user, of the board's own issues. Kept across a change of
    /// board, and used only while the board is the source: the search's question is the user's.
    pub only_mine: bool,
}

/// The most saved queries the file keeps.
pub const MAX_QUERIES: usize = 50;
/// The longest name of a saved query, in characters.
pub const MAX_QUERY_NAME: usize = 80;
const NO_JIRA: &str = "Add the Jira address in Settings › Jira, Bitbucket & Office first.";
const NO_BOARD: &str = "Choose a board first.";

pub struct Atlassian {
    path: PathBuf,
    store: Mutex<Option<Arc<dyn CredentialStore>>>,
    /// One writer at a time, so two settings actions cannot interleave their read and write.
    gate: Mutex<()>,
    /// In a unit test, whose build is an organization's, the Jira address an office server gave.
    #[cfg(test)]
    given_jira: Mutex<Option<String>>,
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
            #[cfg(test)]
            given_jira: Mutex::new(None),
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

    /// The address of one product: the one the file names, none when the user cleared it (`null`,
    /// or a value that is not a valid address), else the default. A file that cannot be read never
    /// reaches here, so it never turns into the default either.
    fn url_in(&self, value: &Value, product: Product) -> Option<String> {
        self.address_in(value, product).map(|(url, _)| url)
    }

    /// [`Self::url_in`], and whether the office server gave the address: nobody at this computer
    /// typed it.
    fn address_in(&self, value: &Value, product: Product) -> Option<(String, bool)> {
        match value[product.id()].get("url") {
            None => {
                let (url, given) = self.default_url(product);
                Some((server_url(&url)?, given))
            }
            Some(url) => Some((url.as_str().and_then(server_url)?, false)),
        }
    }

    fn default_url(&self, product: Product) -> (String, bool) {
        #[cfg(test)]
        if let Some(url) = lock(&self.given_jira).clone() {
            if product == Product::Jira {
                return (url, true);
            }
        }
        product.default_url()
    }

    /// The file for a save that needs a connected product. A file that cannot be read connects
    /// nothing, the default addresses included, so such a save is refused and the file is kept:
    /// only a saved address replaces it.
    fn connected_file(&self, missing: &str) -> Result<Value, String> {
        self.read().map_err(|_| missing.to_owned())
    }

    /// One product's object in the file, made when the product has an address but no object yet
    /// (the default address writes nothing until the user saves something for it).
    fn connected_entry<'a>(
        &self,
        body: &'a mut Value,
        product: Product,
        missing: &str,
    ) -> Result<&'a mut Map<String, Value>, String> {
        if self.url_in(body, product).is_none() {
            return Err(missing.to_owned());
        }
        if !body[product.id()].is_object() {
            body[product.id()] = json!({});
        }
        Ok(body[product.id()].as_object_mut().unwrap())
    }

    /// The token for a request to the product's address. One saved for another server is never sent
    /// to an address the office server gave: that address can change with nobody at this computer
    /// having looked at it.
    fn token(&self, product: Product) -> Result<Option<String>, String> {
        let token = self.stored_token(product)?;
        Ok(token.filter(|_| {
            self.read()
                .is_ok_and(|file| !self.token_is_for_another(&file, product))
        }))
    }

    /// Whether the address is the office server's and the token was saved for another server (or for
    /// nobody knows which, until [`Self::bind_tokens`]).
    fn token_is_for_another(&self, file: &Value, product: Product) -> bool {
        match self.address_in(file, product) {
            Some((url, true)) => {
                let origin = origin(&url);
                origin.is_none() || file["tokenFor"][product.id()].as_str() != origin.as_deref()
            }
            _ => false,
        }
    }

    /// The office server just gave addresses. A token this computer saved before tokens knew their
    /// server (an organization build of 0.105 or older, whose address was the organization's too)
    /// belongs to the address that is there now; any other token keeps the server it has.
    pub fn bind_tokens(&self) -> Result<(), String> {
        let _guard = lock(&self.gate);
        let mut file = self.read()?;
        let mut bound = false;
        for product in Product::ALL {
            let unbound = file["tokenFor"][product.id()].is_null();
            if unbound && matches!(self.stored_token(product), Ok(Some(_))) {
                bound |= self.note_server_of_token(&mut file, product);
            }
        }
        if bound {
            self.write(&file)?;
        }
        Ok(())
    }

    /// Writes into `file` which server the product's token is for: the one of its address now, or none
    /// without an address. Whether that changed anything.
    fn note_server_of_token(&self, file: &mut Value, product: Product) -> bool {
        let origin = self.url_in(file, product).as_deref().and_then(origin);
        if file["tokenFor"][product.id()].as_str() == origin.as_deref() {
            return false;
        }
        match origin {
            Some(origin) => {
                if !file["tokenFor"].is_object() {
                    file["tokenFor"] = json!({});
                }
                file["tokenFor"][product.id()] = json!(origin);
            }
            None => Self::forget_server_of_token(file, product),
        }
        true
    }

    fn forget_server_of_token(file: &mut Value, product: Product) {
        if let Some(servers) = file["tokenFor"].as_object_mut() {
            servers.remove(product.id());
            if servers.is_empty() {
                file.as_object_mut().unwrap().remove("tokenFor");
            }
        }
    }

    fn stored_token(&self, product: Product) -> Result<Option<String>, String> {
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
            // A file that cannot be read names no address, the default included: the notice says
            // the servers stay disconnected until the user saves one.
            let url = notice
                .is_none()
                .then(|| self.url_in(&file, product))
                .flatten();
            let mut entry = json!({"url":url,"hasToken":has_token});
            // There is a token, and it stays where it is: the address the office server gives now is
            // another server's.
            if !has_token
                && self.token_is_for_another(&file, product)
                && matches!(self.stored_token(product), Ok(Some(_)))
            {
                entry["tokenForAnotherServer"] = json!(true);
            }
            match product {
                Product::Jira => {
                    let board = Self::board_view(&file);
                    entry["jql"] = json!(board.jql);
                    entry["boardId"] = json!(board.board_id);
                    entry["issueSource"] = json!(board.source.id());
                    entry["sprintId"] = json!(board.sprint_id);
                    entry["onlyMine"] = json!(board.only_mine);
                    entry["queries"] = Value::Array(Self::queries_in(&file));
                }
                Product::Bitbucket => {
                    entry["autoReview"] = json!(Self::auto_review_in(&file));
                }
                Product::Confluence => {}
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
        let board_id = jira["boardId"].as_u64().filter(|id| *id > 0);
        // The source and the sprint belong to the board: without one there is nothing they name.
        let of_board = board_id.is_some();
        BoardView {
            jql: jira["jql"]
                .as_str()
                .map(str::trim)
                .filter(|jql| !jql.is_empty())
                .map(str::to_owned),
            board_id,
            source: if of_board && jira["issueSource"] == IssueSource::Board.id() {
                IssueSource::Board
            } else {
                IssueSource::Query
            },
            sprint_id: jira["sprintId"].as_u64().filter(|id| of_board && *id > 0),
            only_mine: jira["onlyMine"] == true,
        }
    }

    /// What the board asks now: the saved question or the default, the saved board, and whether
    /// the issues are the board's own.
    pub fn board(&self) -> Result<BoardView, String> {
        Ok(Self::board_view(&self.read()?))
    }

    /// Save the board's question (`jql`: a string, or null for the default), its board
    /// (`boardId`: a number, or null for none), where its issues come from (`issueSource`:
    /// `query` or `board`) and the sprint picked on the board (`sprintId`: a number, or null for
    /// the first active one), and whether a board's issues are only the user's own (`onlyMine`: a
    /// boolean). Any may be left out; what is left out stays, except that another board forgets
    /// the sprint and no board forgets the sprint and the source. `onlyMine` stays with every board.
    pub fn update_board(&self, changes: &Value) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let changes = changes
            .as_object()
            .ok_or("The board settings must be an object.")?;
        let mut body = self.connected_file(NO_JIRA)?;
        let jira = self.connected_entry(&mut body, Product::Jira, NO_JIRA)?;
        if let Some(value) = changes.get("jql") {
            match value {
                Value::Null => {
                    jira.remove("jql");
                }
                Value::String(text) if text.trim().is_empty() => {
                    jira.remove("jql");
                }
                Value::String(text) => {
                    let jql = jira::jql_or_default(Some(text))?;
                    jira.insert("jql".into(), json!(jql));
                }
                _ => return Err("jql must be a string or null.".into()),
            }
        }
        if let Some(value) = changes.get("boardId") {
            match value {
                Value::Null => {
                    jira.remove("boardId");
                    jira.remove("issueSource");
                    jira.remove("sprintId");
                }
                value => {
                    let id = value
                        .as_u64()
                        .filter(|id| *id > 0)
                        .ok_or("boardId must be a board number or null.")?;
                    // A sprint is one board's: it means nothing on another.
                    if jira.get("boardId").and_then(Value::as_u64) != Some(id) {
                        jira.remove("sprintId");
                    }
                    jira.insert("boardId".into(), json!(id));
                }
            }
        }
        let has_board = jira
            .get("boardId")
            .and_then(Value::as_u64)
            .is_some_and(|id| id > 0);
        if let Some(value) = changes.get("issueSource") {
            match value.as_str() {
                // Absent is the search, so only the board is written.
                Some("query") => {
                    jira.remove("issueSource");
                }
                Some("board") if has_board => {
                    jira.insert("issueSource".into(), json!(IssueSource::Board.id()));
                }
                Some("board") => return Err(NO_BOARD.into()),
                _ => return Err("issueSource must be query or board.".into()),
            }
        }
        if let Some(value) = changes.get("sprintId") {
            match value {
                Value::Null => {
                    jira.remove("sprintId");
                }
                value => {
                    let id = value
                        .as_u64()
                        .filter(|id| *id > 0)
                        .ok_or("sprintId must be a sprint number or null.")?;
                    if !has_board {
                        return Err(NO_BOARD.into());
                    }
                    jira.insert("sprintId".into(), json!(id));
                }
            }
        }
        if let Some(value) = changes.get("onlyMine") {
            match value {
                // Absent is every issue of the board, so only `true` is written.
                Value::Bool(true) => {
                    jira.insert("onlyMine".into(), json!(true));
                }
                Value::Bool(false) => {
                    jira.remove("onlyMine");
                }
                _ => return Err("onlyMine must be true or false.".into()),
            }
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// The saved queries as the file keeps them, in the order they were saved. An entry this
    /// version cannot use (no id, name or JQL) is left out of the list and stays in the file.
    fn queries_in(file: &Value) -> Vec<Value> {
        file["jira"]["queries"]
            .as_array()
            .map(|queries| {
                queries
                    .iter()
                    .filter(|query| Self::is_query(query))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn is_query(query: &Value) -> bool {
        ["id", "name", "jql"]
            .into_iter()
            .all(|key| query[key].as_str().is_some_and(|text| !text.is_empty()))
    }

    /// Save a question under a name. A name that exists (compared without case) gets the new
    /// JQL and keeps its id and its place; a new name goes to the end.
    pub fn create_query(&self, name: &str, jql: &str) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the query a name.".into());
        }
        if name.chars().count() > MAX_QUERY_NAME {
            return Err(format!(
                "The name of a query is at most {MAX_QUERY_NAME} characters."
            ));
        }
        if jql.trim().is_empty() {
            return Err("A saved query needs a JQL.".into());
        }
        let jql = jira::jql_or_default(Some(jql))?;
        let mut body = self.connected_file(NO_JIRA)?;
        let jira = self.connected_entry(&mut body, Product::Jira, NO_JIRA)?;
        let queries = jira.entry("queries").or_insert_with(|| json!([]));
        if !queries.is_array() {
            *queries = json!([]);
        }
        let queries = queries.as_array_mut().unwrap();
        let wanted = name.to_lowercase();
        let existing = queries.iter_mut().find(|query| {
            Self::is_query(query)
                && query["name"]
                    .as_str()
                    .is_some_and(|saved| saved.trim().to_lowercase() == wanted)
        });
        match existing {
            Some(query) => query["jql"] = json!(jql),
            None => {
                let saved = queries.iter().filter(|query| Self::is_query(query)).count();
                if saved >= MAX_QUERIES {
                    return Err(format!(
                        "At most {MAX_QUERIES} queries can be saved. Delete one first."
                    ));
                }
                queries.push(json!({
                    "id": uuid::Uuid::new_v4().to_string(),
                    "name": name,
                    "jql": jql,
                }));
            }
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// Forget one saved query. An id that is not there changes nothing and is not an error, and
    /// then nothing is written (so a file that could not be read is not replaced either).
    pub fn delete_query(&self, id: &str) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let mut body = self.writable();
        let Some(jira) = body["jira"].as_object_mut() else {
            return Ok(self.view());
        };
        let Some(queries) = jira.get_mut("queries").and_then(Value::as_array_mut) else {
            return Ok(self.view());
        };
        let before = queries.len();
        queries.retain(|query| query["id"].as_str() != Some(id));
        if queries.len() == before {
            return Ok(self.view());
        }
        if queries.is_empty() {
            jira.remove("queries");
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
        const NO_BITBUCKET: &str =
            "Add the Bitbucket address in Settings › Jira, Bitbucket & Office first.";
        let mut body = self.connected_file(NO_BITBUCKET)?;
        let bitbucket = self.connected_entry(&mut body, Product::Bitbucket, NO_BITBUCKET)?;
        if enabled {
            bitbucket.remove("autoReview");
        } else {
            bitbucket.insert("autoReview".into(), json!(false));
        }
        self.write(&body)?;
        Ok(self.view())
    }

    /// The address of one product's server, when it is connected. Its token is not looked up.
    pub fn address(&self, product: Product) -> Option<String> {
        self.url_in(&self.read().ok()?, product)
    }

    /// What a request to one product needs right now, or why there is nothing to ask.
    pub fn server(&self, product: Product) -> Result<Server, String> {
        let file = self.read()?;
        let base = self.url_in(&file, product).ok_or_else(|| {
            format!(
                "{} is not connected: add its address in Settings › Jira, Bitbucket & Office.",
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
    /// that rewrites a broken file, which then starts empty. A forgotten address is written as
    /// `"url": null`, so it does not fall back to the default; the rest of the product's object
    /// (the board's view, the saved queries, the review switch) stays, as it does when the address
    /// changes, and is used again only once there is an address.
    pub fn update(&self, product: Product, url: Option<&str>) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let mut body = self.writable();
        match url.map(str::trim).filter(|url| !url.is_empty()) {
            Some(url) => {
                let url = server_url(url).ok_or(
                    "The address must be an http or https address with no user name, query or fragment.",
                )?;
                // The board's saved question, board and queries stay with a new address.
                if !body[product.id()].is_object() {
                    body[product.id()] = json!({});
                }
                body[product.id()]["url"] = json!(url);
            }
            None => {
                if !body[product.id()].is_object() {
                    body[product.id()] = json!({});
                }
                body[product.id()]["url"] = Value::Null;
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
                    // A file that cannot be read stays as it is: only an address replaces it.
                    if let Ok(mut body) = self.read() {
                        if self.note_server_of_token(&mut body, product) {
                            self.write(&body)?;
                        }
                    }
                } else {
                    let mut body = self.writable();
                    if !body["tokens"].is_object() {
                        body["tokens"] = json!({});
                    }
                    body["tokens"][product.id()] = json!(secret);
                    self.note_server_of_token(&mut body, product);
                    self.write(&body)?;
                }
            }
            None => {
                if self.store_has_secrets() {
                    let store = self.store().ok_or("This host has no secret store")?;
                    store.delete(&Self::target(product))?;
                    if let Ok(mut body) = self.read() {
                        if !body["tokenFor"][product.id()].is_null() {
                            Self::forget_server_of_token(&mut body, product);
                            self.write(&body)?;
                        }
                    }
                } else {
                    let mut body = self.writable();
                    Self::forget_server_of_token(&mut body, product);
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
        const FAILED: &str = "Could not save the Jira, Bitbucket and Confluence settings.";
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

/// The server of an address: its scheme, host and port.
fn origin(url: &str) -> Option<String> {
    let origin = url::Url::parse(url).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
