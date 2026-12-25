//! A turn owns its native MCP clients while it runs and binds its authority when it starts. Between
//! turns a chat's connections wait in [`pool`], and the next turn checks them again before it takes
//! them. Each turn lists a catalogue again; only what the app plugins' servers offer every chat alike
//! is kept ([`online`]).
mod app_servers;
pub mod code_mode;
pub mod computer_use;
pub mod config;
mod execution;
pub(crate) mod oauth;
mod online;
mod pool;
mod results;
pub(super) mod sampling;
mod script;
#[cfg(test)]
pub(super) mod tests;
use super::{pack, provider, tools::ToolExecutor};
use crate::{
    app_update::GatedRuns,
    cli::LiveChildren,
    mcp::client::{
        McpClient, McpTransport, ServerRequestHandler, SseTransport, StdioTransport,
        StreamableHttpTransport, SUPPORTED_PROTOCOL_VERSIONS,
    },
    Paths,
};
use config::{ConfigStore, Resolved, Server};
pub(super) use execution::unknown_outcome;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::Duration,
};

pub const MAX_TOOLS: usize = 128;
pub const MAX_RESOURCES: usize = 1_000;
pub const MAX_RESOURCES_BYTES: usize = 256 * 1024;
pub const MAX_PROMPTS: usize = 500;
pub const MAX_PROMPTS_BYTES: usize = 256 * 1024;
pub const MAX_PROMPT_INSERT_BYTES: usize = 256 * 1024;
pub const MAX_PAGES: usize = 64;
pub const MAX_CATALOGUE: usize = 1024 * 1024;
pub const MAX_RETAINED_CACHE: usize = 32 * 1024 * 1024;
pub const MAX_DISCOVERY_ORIGINALS: usize = 32 * 1024 * 1024;
pub const ROUND_TRIP: Duration = Duration::from_secs(15);
pub const DISCOVERY: Duration = Duration::from_secs(60);
/// One discovery step of an online server that one of the app's own plugins adds. Such a server
/// answers in under a second; one that does not must not hold every message for `ROUND_TRIP`.
pub const APP_ONLINE_STEP: Duration = Duration::from_secs(5);

/// How long one discovery step may take: `APP_ONLINE_STEP` for an app plugin's server over HTTP,
/// `ROUND_TRIP` for a server the user added and for every program the app starts.
fn step_limit(http: bool, app: bool) -> Duration {
    if http && app {
        APP_ONLINE_STEP
    } else {
        ROUND_TRIP
    }
}
/// How many times one server may be started again during one turn. A turn can run for days, so this
/// is not one; it only stops a server that dies at every call from costing a discovery each time.
const MAX_RECONNECTS: u32 = 8;
/// A server's failure as the chat shows it: one line, not a report.
const MAX_SKIP_MESSAGE: usize = 400;
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn hash(v: &Value) -> String {
    digest(v.to_string().as_bytes())
}
pub fn model_name(id: &str, name: &str) -> String {
    let h = digest(format!("{id}\0{name}").as_bytes());
    format!("mcp_{}", &h[..56])
}
fn with_authorization(
    headers: &[(String, String)],
    authorization: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = headers.to_vec();
    if let Some(value) = authorization {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        {
            headers.push(("authorization".into(), value.into()));
        }
    }
    headers
}
/// Offered only on turns whose discovery exposed at least one resource.
pub fn resource_definitions() -> Vec<Value> {
    vec![
        json!({"type":"function","function":{"name":"list_mcp_resources","description":"List the resources enabled MCP servers exposed during this turn's discovery. This is retained discovery data: no server call is made. Use read_mcp_resource with the exact serverId and uri to read one after approval.","parameters":{"type":"object","properties":{},"additionalProperties":false}}}),
        json!({"type":"function","function":{"name":"read_mcp_resource","description":"Read one exact MCP resource by server and uri. Requires explicit approval; the server may return text or binary content, and binary content is not sent to the model.","parameters":{"type":"object","properties":{"serverId":{"type":"string"},"uri":{"type":"string"}},"required":["serverId","uri"],"additionalProperties":false}}}),
    ]
}

#[derive(Clone)]
pub struct Route {
    pub server: Server,
    pub original: String,
    pub schema: Value,
    pub schema_hash: String,
    pub catalogue: String,
    pub client_id: String,
    pub validator: Arc<jsonschema::Validator>,
}
impl Route {
    /// The name hooks see for this tool: Claude Code's `mcp__<server>__<tool>`. The model's own name
    /// is a hash of the server's id, which no one can write a matcher for.
    pub fn hook_name(&self) -> String {
        format!("mcp__{}__{}", self.server.name, self.original)
    }
    pub fn public(&self, model: &str) -> Value {
        json!({"modelName":model,"serverId":self.server.id,"serverName":self.server.name,"configRevision":self.server.revision,"catalogueRevision":self.catalogue,"originalName":self.original,"inputSchemaSha256":self.schema_hash})
    }
}
#[derive(Clone)]
pub struct ResourceRoute {
    pub server: Server,
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: Option<String>,
    pub catalogue: String,
    pub client_id: String,
}
impl ResourceRoute {
    pub fn public(&self) -> Value {
        json!({"serverId":self.server.id,"uri":self.uri,"name":self.name,"description":self.description,"mimeType":self.mime_type,"catalogueRevision":self.catalogue})
    }
}
/// The toolset identity includes resources only when the turn actually exposes any, so old snapshots keep their id.
fn toolset_id(definitions: &[Value], mcp: &Value, resources: &Value) -> String {
    let mut body = json!({"definitions":definitions,"mcp":mcp});
    if resources.as_array().is_some_and(|items| !items.is_empty()) {
        body["resources"] = resources.clone();
    }
    hash(&body)
}
/// What one turn's built-in tool list contains: plan mode, whether the user's setting has web
/// search on, whether the chat's provider profile names an embedding model, and whether this run is
/// a delegated child. Named fields so a caller cannot silently swap two booleans.
#[derive(Clone, Copy)]
pub struct ToolsetScope {
    pub plan: bool,
    pub web_search: bool,
    /// `search_code` is offered: the profile has an embedding model and the chat has a project.
    pub code_search: bool,
    pub delegated: bool,
    /// The global `commandSandbox` setting: the command tools' texts say what they reach.
    pub command_sandbox: bool,
}

/// The chat a turn belongs to, and whether that chat is in Code Mode.
#[derive(Clone, Copy)]
pub struct TurnChat<'a> {
    pub id: &'a str,
    pub code_mode: bool,
}

#[derive(Clone)]
pub struct ToolsetSnapshot {
    pub id: String,
    pub definitions: Vec<Value>,
    pub routes: BTreeMap<String, Route>,
    pub resources: Vec<ResourceRoute>,
    pub generation: String,
    /// Code Mode: the servers' tools by the name the model calls them, outside `definitions`.
    pub code_mode: Option<BTreeMap<String, code_mode::CodeTool>>,
    /// The Jira and Bitbucket tools, outside `definitions`: the requests carry
    /// `atlassian_tools` and `atlassian_run` in their place (`atlassian::agent_tools::surface`).
    pub hidden: Vec<Value>,
    /// The groups a root chat has not loaded yet, outside `definitions` (`native::tool_groups`).
    pub deferral: Option<crate::native::tool_groups::Deferral>,
}
impl ToolsetSnapshot {
    /// The name hooks match a call by: an MCP tool's `mcp__<server>__<tool>`, any other its own.
    pub fn hook_name(&self, model: &str) -> String {
        self.routes
            .get(model)
            .map_or_else(|| model.to_owned(), Route::hook_name)
    }
    pub fn builtins(scope: ToolsetScope) -> Self {
        let ToolsetScope {
            plan,
            web_search,
            code_search,
            delegated,
            command_sandbox,
        } = scope;
        let mut definitions = ToolExecutor::definitions_for(command_sandbox);
        if !web_search {
            definitions.retain(|d| d["function"]["name"] != "web_search");
        }
        if !code_search {
            definitions.retain(|d| d["function"]["name"] != "search_code");
        }
        // A delegated child never reads the web: its card is about the worktree it was given, and
        // the network reach belongs to the root conversation that approved it. Nor does it ask for a
        // secret: its cards are answered from the parent's task control, which carries no value. Its
        // prompt comes from the parent, not from the user, so there is nothing to move to a new chat.
        if delegated {
            definitions.retain(|d| {
                !matches!(
                    d["function"]["name"].as_str(),
                    Some(
                        "web_fetch"
                            | "web_search"
                            | "request_secret"
                            | "ask_user"
                            | "offer_new_chat"
                            | "write_plan"
                            | "read_plan"
                    )
                )
            });
        }
        if plan {
            definitions.retain(|d| {
                matches!(
                    d["function"]["name"].as_str(),
                    Some(
                        "read_file"
                            | "search_files"
                            | "list_files"
                            | "list_symbols"
                            | "find_definitions"
                            | "find_references"
                            | "map_project"
                            | "search_code"
                            | "web_fetch"
                            | "web_search"
                            | "ask_user"
                            | "offer_new_chat"
                            | "update_plan"
                            | "write_plan"
                            | "read_plan"
                    )
                )
            });
        }
        Self {
            id: toolset_id(&definitions, &json!([]), &json!([])),
            definitions,
            routes: BTreeMap::new(),
            resources: Vec::new(),
            generation: String::new(),
            code_mode: None,
            hidden: Vec::new(),
            deferral: None,
        }
    }
    pub fn event(&self) -> Value {
        let mut event = json!({"type":"toolset_snapshot","toolsetId":self.id,"definitions":self.definitions,"mcp":self.routes.iter().map(|(n,r)|r.public(n)).collect::<Vec<_>>(),"resources":self.resources.iter().map(ResourceRoute::public).collect::<Vec<_>>(),"configGeneration":self.generation});
        if self.code_mode.is_some() {
            event["codeMode"] = json!(true);
        }
        if let Some(deferred) = self.deferral.as_ref().and_then(|d| d.public()) {
            event["deferred"] = deferred;
        }
        event
    }
    pub(crate) fn seal(&mut self) {
        let e = self.event();
        let definitions = e["definitions"].as_array().cloned().unwrap_or_default();
        self.id = toolset_id(&definitions, &e["mcp"], &e["resources"]);
    }
}
/// How many records may follow a `toolset_snapshot` before a turn with the same toolset writes it
/// again. Up to that, a turn whose toolset is the one on record writes none: the snapshot is about
/// 32 KiB, and one per turn was most of a long chat's journal and of its memory. Past it the same
/// snapshot is written again, so a page of a long chat still carries one.
pub const SNAPSHOT_REPEAT_RECORDS: usize = 1000;

/// Whether `event` is exactly the newest `toolset_snapshot` among the last
/// [`SNAPSHOT_REPEAT_RECORDS`] records, so a turn need not write it again.
pub fn snapshot_on_record(records: &[Value], event: &Value) -> bool {
    let from = records.len().saturating_sub(SNAPSHOT_REPEAT_RECORDS);
    records[from..]
        .iter()
        .rev()
        .map(|record| &record["event"])
        .find(|recorded| recorded["type"] == "toolset_snapshot")
        .is_some_and(|recorded| recorded == event)
}

/// Reads only recorded definitions. Old journals keep built-in accounting; no network here.
pub type RecordedToolset = (Vec<Value>, String, &'static str, Option<String>);
pub fn recorded(records: &[Value]) -> Result<RecordedToolset, String> {
    if let Some(e) = records
        .iter()
        .rev()
        .map(|r| &r["event"])
        .find(|e| e["type"] == "toolset_snapshot")
    {
        let defs = e["definitions"]
            .as_array()
            .ok_or("Invalid recorded toolset snapshot")?
            .clone();
        let resources = e.get("resources").cloned().unwrap_or_else(|| json!([]));
        let id = toolset_id(&defs, &e["mcp"], &resources);
        if e["toolsetId"] != id
            || !e["mcp"].is_array()
            || !resources.is_array()
            || defs.len() > MAX_TOOLS
        {
            return Err("Invalid recorded toolset snapshot".into());
        }
        return Ok((
            defs,
            id,
            "last_request",
            e["configGeneration"].as_str().map(str::to_owned),
        ));
    }
    let s = ToolsetSnapshot::builtins(ToolsetScope {
        plan: false,
        web_search: false,
        code_search: false,
        delegated: false,
        command_sandbox: true,
    });
    Ok((s.definitions, s.id, "builtins", None))
}
pub struct Connection {
    server: Server,
    resolved: Resolved,
    pub client: McpClient,
    pub generation: String,
    /// What this connection discovered. A connection that replaces it must have discovered the same.
    catalogue: String,
    resource_catalogue: String,
    /// Handed to a connection that replaces this one.
    server_requests: Option<Arc<dyn ServerRequestHandler>>,
    reconnects: u32,
    /// The server said this connection is no use any more; the next call starts another.
    dead: bool,
    /// A digest of the sign-in this connection sends. Another one means another connection.
    sign_in: Option<String>,
    /// A request on it never got its answer. The turn may go on with it; the next turn does not.
    unsettled: bool,
    /// Not started yet (`online`): it is `dead` until the first call starts it, which is no reconnect.
    waiting: bool,
    /// Counts an app plugin's server as active for Settings while this connection exists.
    _running: pack::Running,
}
/// One server's connection and catalogue, not yet part of a turn.
struct Discovered {
    connection: Connection,
    /// By tool name, whatever order the server listed them in.
    routes: Vec<(String, Route, Value)>,
    /// By uri, likewise.
    resources: Vec<Value>,
    resource_catalogue: String,
}
/// Room `install_routes` leaves for what the app adds after the servers, so that a full catalogue
/// costs one server its tools and never the whole turn.
#[derive(Clone, Copy)]
struct Reserve {
    tools: usize,
    bytes: usize,
}
impl Reserve {
    fn later() -> Self {
        let later = super::delegation::definitions()
            .into_iter()
            .chain(resource_definitions())
            .chain(super::memory::definitions())
            .chain(crate::atlassian::agent_tools::every_surface())
            .collect::<Vec<_>>();
        Self {
            tools: later.len(),
            bytes: later.iter().map(|d| d.to_string().len() + 1).sum::<usize>()
                + super::agents::CHOICES_RESERVE,
        }
    }
}
pub struct TurnClients {
    pub snapshot: ToolsetSnapshot,
    connections: BTreeMap<String, Connection>,
    /// The chat whose pool gets these connections back. `None`: they end with the turn.
    chat: Option<String>,
    roots: Vec<PathBuf>,
}
impl TurnClients {
    pub async fn close(&mut self) {
        for c in self.connections.values_mut() {
            c.client.close().await;
        }
    }
}

pub struct NativeMcp {
    pub config: ConfigStore,
    pub oauth: oauth::OAuth,
    settings_file: PathBuf,
    /// `~/.ai-bridge`, where the app's plugins keep their data and their keys.
    data_dir: PathBuf,
    /// The app plugins' servers built for turns, by id.
    app: Mutex<HashMap<String, app_servers::AppMeta>>,
    /// Stands in for the helper program, which a test cannot have next to its executable.
    #[cfg(test)]
    pub(crate) computer_use_fixture: Mutex<Option<(String, Vec<String>)>>,
    live: Mutex<LiveChildren>,
    cache: Mutex<HashMap<String, Value>>,
    active: Mutex<HashMap<(String, String), Arc<AtomicBool>>>,
    pending_auth: Mutex<HashMap<String, Arc<AtomicBool>>>,
    effective: Mutex<Option<(String, String)>>,
    cache_budget: usize,
    pub operations: GatedRuns,
    pool: Arc<pool::Pool>,
    /// What the app plugins' servers that are the same for every chat offered.
    online: online::Online,
}
pub struct Registration<'a> {
    service: &'a NativeMcp,
    key: (String, String),
}
impl Drop for Registration<'_> {
    fn drop(&mut self) {
        lock(&self.service.active).remove(&self.key);
    }
}
impl NativeMcp {
    pub fn new(paths: &Paths) -> Self {
        Self {
            config: ConfigStore::new(paths),
            oauth: oauth::OAuth::new(paths),
            settings_file: paths.settings_file(),
            data_dir: paths.data_dir(),
            app: Mutex::new(HashMap::new()),
            #[cfg(test)]
            computer_use_fixture: Mutex::new(None),
            live: Mutex::new(LiveChildren::new()),
            cache: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
            pending_auth: Mutex::new(HashMap::new()),
            effective: Mutex::new(None),
            cache_budget: MAX_RETAINED_CACHE,
            operations: GatedRuns::new(),
            pool: Arc::default(),
            online: online::Online::default(),
        }
    }
    /// Opaque public generation; resolved secret values and their hashes stay in process memory.
    /// After restart an enabled catalogue needs a fresh turn, never guessed old accounting.
    pub fn generation(&self) -> Result<String, String> {
        let mut effective = vec![];
        for (s, on) in self.config.list()? {
            if on {
                let resolved = match s.config.resolve(&[]) {
                    Ok(Resolved::Stdio {
                        command,
                        args,
                        cwd,
                        env,
                    }) => {
                        json!({"command":command,"args":args,"cwd":cwd,"environment":env.iter().collect::<Vec<_>>(),"identity":s.config.identity()?})
                    }
                    Ok(Resolved::Http { url, headers, sse }) => {
                        json!({"url":url.as_str(),"headers":headers,"sse":sse})
                    }
                    Err(_) => json!({"unavailable":true}),
                };
                effective.push(json!({"server":s.id,"resolved":resolved}));
            }
        }
        let public = self.config.generation()?;
        if effective.is_empty() {
            return Ok(public);
        }
        let signature = hash(&json!({"public":public,"effective":effective}));
        let mut cache = lock(&self.effective);
        if let Some((old, token)) = &*cache {
            if old == &signature {
                return Ok(token.clone());
            }
        }
        let token = uuid::Uuid::new_v4().to_string();
        *cache = Some((signature, token.clone()));
        Ok(token)
    }
    fn cache_put(&self, id: &str, value: Value) -> Result<(), String> {
        let mut cache = lock(&self.cache);
        let total = cache
            .iter()
            .filter(|(key, _)| key.as_str() != id)
            .map(|(_, v)| v.to_string().len())
            .sum::<usize>()
            .saturating_add(value.to_string().len());
        // Leave a little room for bounded terminal status/error fields.
        if total
            > self
                .cache_budget
                .saturating_sub((self.cache_budget / 8).min(64 * 1024))
        {
            if let Some(v) = cache.get_mut(id) {
                v["originalCaptureIncomplete"] = json!(true);
            }
            return Err(
                "Native MCP retained discovery cache limit exceeded; current capture is incomplete"
                    .into(),
            );
        }
        cache.insert(id.into(), value);
        Ok(())
    }
    pub fn set_live(&self, live: &LiveChildren) {
        *lock(&self.live) = live.clone();
    }
    pub fn register(
        &self,
        server: &str,
        id: &str,
        cancel: Arc<AtomicBool>,
    ) -> Result<Registration<'_>, String> {
        let key = (server.into(), id.into());
        let mut active = lock(&self.active);
        if active.contains_key(&key) {
            return Err("This native MCP operation is already running".into());
        }
        active.insert(key.clone(), cancel);
        Ok(Registration { service: self, key })
    }
    pub fn cancel(&self, server: &str, id: &str) -> Result<Value, String> {
        if let Some(c) = lock(&self.active).get(&(server.into(), id.into())) {
            c.store(true, Ordering::SeqCst);
        }
        Ok(json!({"serverId":server,"discoveryId":id}))
    }
    pub fn stop_all(&self) {
        for c in lock(&self.active).values() {
            c.store(true, Ordering::SeqCst);
        }
        for connection in self.pool.drain() {
            pool::retire(connection);
        }
        lock(&self.live).kill_all();
    }
    pub fn mutate(&self, action: &str, p: &Value) -> Result<Value, String> {
        let _gate = self.operations.begin().map_err(str::to_owned)?;
        let before = self.config.generation();
        let result = self.config.mutate(action, p);
        if before != self.config.generation() {
            if let Some(id) = p["serverId"].as_str() {
                for ((server, _), cancel) in lock(&self.active).iter() {
                    if server == id {
                        cancel.store(true, Ordering::SeqCst);
                    }
                }
                lock(&self.cache).remove(id);
                for connection in self.pool.take_server(id) {
                    pool::retire(connection);
                }
            }
        }
        result
    }
    /// Ends what a change made outside [`Self::mutate`] left behind: the kept connections of servers
    /// that are no longer listed (a plugin turned off or deleted removes its servers through the
    /// configuration store; a hand-edited file can too), and what still runs on them. Without it
    /// their processes lived on until the chat's idle time ran out.
    pub fn retire_removed(&self) {
        let Ok(listed) = self.config.list() else {
            return;
        };
        let listed = listed
            .into_iter()
            .map(|(server, _)| server.id)
            .chain(self.app_server_ids())
            .collect::<HashSet<_>>();
        for ((server, _), cancel) in lock(&self.active).iter() {
            if !listed.contains(server) {
                cancel.store(true, Ordering::SeqCst);
            }
        }
        for server in self.pool.kept_servers() {
            if listed.contains(&server) {
                continue;
            }
            lock(&self.cache).remove(&server);
            for connection in self.pool.take_server(&server) {
                pool::retire(connection);
            }
        }
    }
    pub fn get(&self) -> Result<Value, String> {
        let older = self.config.enabled_by_an_older_release()?;
        let servers = self
            .config
            .list()?
            .into_iter()
            .map(|(s, on)| {
                let mut p = self.public(&s, on);
                if older.contains(&s.id) {
                    p["error"] = json!(config::OLDER_GRANT);
                }
                p
            })
            .collect::<Vec<_>>();
        Ok(
            json!({"servers":servers,"configPath":self.config.path,"supportedProtocolVersions":SUPPORTED_PROTOCOL_VERSIONS,"codeMode":self.code_mode_on()}),
        )
    }
    fn public(&self, s: &Server, on: bool) -> Value {
        let mut p = config::public(s, on);
        if on {
            if let Some(v) = lock(&self.cache)
                .get(&s.id)
                .filter(|v| v["revision"] == s.revision)
            {
                for (k, v) in v.as_object().unwrap() {
                    p[k] = v.clone();
                }
            }
        }
        p.as_object_mut().unwrap().remove("discoveryId");
        if let Some(((_, id), _)) = lock(&self.active)
            .iter()
            .find(|((server, _), _)| server == &s.id)
        {
            if p["status"] == "discovering" {
                p["discoveryId"] = json!(id);
            }
        }
        p
    }
    fn current(&self, id: &str) -> Result<Value, String> {
        let (s, on) = self
            .config
            .list()?
            .into_iter()
            .find(|(s, _)| s.id == id)
            .ok_or("Native MCP server was deleted during discovery")?;
        Ok(self.public(&s, on))
    }
    /// Whether a connected server may still be used: its stored entry, or the setting for the app's
    /// own server.
    pub(super) fn check(&self, s: &Server, r: &Resolved, roots: &[PathBuf]) -> Result<(), String> {
        if computer_use::owned(s) {
            return self.computer_use_valid();
        }
        if pack::is_app_server(&s.id) {
            return self.app_valid(s);
        }
        self.config.check(s, r, roots)
    }
    fn transport(&self, r: &Resolved, authorization: Option<&str>) -> Box<dyn McpTransport> {
        match r {
            Resolved::Stdio {
                command,
                args,
                cwd,
                env,
            } => {
                let transport = StdioTransport::new(
                    command.clone(),
                    args.clone(),
                    env.clone(),
                    Some(cwd.clone()),
                    &lock(&self.live),
                )
                .native()
                // A chat keeps this for days, and each screenshot of the computer use server is
                // megabytes.
                .without_total_limit();
                Box::new(transport)
            }
            Resolved::Http {
                url,
                headers,
                sse: true,
            } => {
                let headers = with_authorization(headers, authorization);
                Box::new(SseTransport::new(url.clone(), headers).native())
            }
            Resolved::Http {
                url,
                headers,
                sse: false,
            } => {
                let headers = with_authorization(headers, authorization);
                Box::new(StreamableHttpTransport::new(url.clone(), headers).native())
            }
        }
    }
    async fn await_step<T>(
        &self,
        cancel: &AtomicBool,
        limit: Duration,
        f: impl std::future::Future<Output = Result<T, crate::mcp::client::McpError>>,
    ) -> Result<T, String> {
        tokio::select! {_ = provider::cancelled(cancel)=>Err("Native MCP operation cancelled".into()),r=tokio::time::timeout(limit,f)=>r.map_err(|_|"Native MCP deadline exceeded".to_owned())?.map_err(|e|sanitize(&e))}
    }
    async fn discover_connected(
        &self,
        s: &Server,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        deadline: tokio::time::Instant,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<Discovered, String> {
        let (resolved, authorization) = self.authorize(s, roots).await?;
        let connection = self.open(s, resolved, authorization.as_deref());
        self.discover_on(connection, true, s, roots, cancel, deadline, emit)
            .await
    }
    /// What this server may be connected with now: its launch and its sign-in, both looked at again.
    async fn authorize(
        &self,
        s: &Server,
        roots: &[PathBuf],
    ) -> Result<(Resolved, Option<String>), String> {
        // The app's own program is not refused for living under a workspace, as a development
        // build does; everything a stored server's launch is checked for is about stored text.
        let resolved = if computer_use::owned(s) {
            computer_use::resolved(s)
        } else if pack::is_app_server(&s.id) {
            // An app plugin's server: the app's launch, and the key the user saved, never OAuth.
            let resolved = self.app_resolved(s)?;
            self.check(s, &resolved, roots)?;
            return Ok((resolved, None));
        } else {
            s.config.resolve(roots)?
        };
        self.check(s, &resolved, roots)?;
        let authorization = self.oauth.bearer(s, &resolved).await?;
        Ok((resolved, authorization))
    }
    fn open(&self, s: &Server, resolved: Resolved, authorization: Option<&str>) -> Connection {
        let transport = self.transport(&resolved, authorization);
        Connection {
            server: s.clone(),
            resolved,
            client: McpClient::new(transport),
            generation: uuid::Uuid::new_v4().to_string(),
            catalogue: String::new(),
            resource_catalogue: String::new(),
            server_requests: None,
            reconnects: 0,
            dead: false,
            sign_in: authorization.map(|value| digest(value.as_bytes())),
            unsettled: false,
            waiting: false,
            _running: pack::Running::new(&s.id),
        }
    }
    /// Lists one server's catalogues on a connection, after starting it when it is `fresh`. Whatever
    /// fails here closes the connection.
    #[allow(clippy::too_many_arguments)]
    async fn discover_on(
        &self,
        mut c: Connection,
        fresh: bool,
        s: &Server,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        deadline: tokio::time::Instant,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<Discovered, String> {
        let limit = step_limit(
            matches!(c.resolved, Resolved::Http { .. }),
            pack::is_app_server(&s.id),
        );
        c.client.clear_catalogue_changed();
        let result=tokio::time::timeout_at(deadline,async {
            let connected=if fresh {self.await_step(cancel,limit,c.client.connect()).await} else {Ok(())};
            let mut original=json!({"initialize":c.client.initialize_response,"list":[],"resourcesList":[],"resourceTemplatesList":[],"promptsList":[]});
            let mut original_bytes=original.to_string().len();
            if fresh {if let Some(raw)=&c.client.initialize_response {emit(response(s,None,None,"initialize",raw))?;}}
            self.cache_put(&s.id,json!({"revision":s.revision,"originalDiscovery":original}))?;
            connected?;
            self.check(s,&c.resolved,roots)?;
            let mut tools=vec![];let mut cursors=HashSet::new();let mut cursor:Option<String>=None;let mut complete=false;
            for _ in 0..MAX_PAGES {
                let raw=self.await_step(cancel,limit,c.client.list_tools_page(cursor.as_deref())).await?;
                emit(response(s,None,None,"tools/list",&raw))?;
                original_bytes=original_bytes.saturating_add(raw.to_string().len());
                if original_bytes>MAX_DISCOVERY_ORIGINALS {
                    let mut cache=lock(&self.cache);let v=cache.entry(s.id.clone()).or_insert(json!({"revision":s.revision}));v["originalCaptureIncomplete"]=json!(true);
                    return Err("Native MCP discovery originals exceeded 32 MiB; capture is incomplete".into());
                }
                original["list"].as_array_mut().unwrap().push(raw.clone());
                // Cache originals before validation so malformed schema/catalogues remain inspectable.
                self.cache_put(&s.id,json!({"revision":s.revision,"originalDiscovery":original}))?;
                if raw.get("error").is_some(){return Err("MCP tools/list returned a protocol error; inspect original discovery".into());}
                let page=raw["result"]["tools"].as_array().ok_or("MCP tools/list omitted its tools array")?;
                tools.extend(page.iter().cloned());
                let (max_tools,max_bytes)=if self.code_mode_on(){(code_mode::MAX_TOOLS,code_mode::MAX_CATALOGUE)}else{(MAX_TOOLS,MAX_CATALOGUE)};
                if tools.len()+ToolExecutor::definitions().len()>max_tools||json!(tools).to_string().len()>max_bytes{return Err("Native MCP catalogue limit exceeded".into());}
                match raw["result"].get("nextCursor") {
                    None=>{complete=true;break;}
                    Some(Value::String(v)) if !v.is_empty()&&v.len()<=4096&&cursors.insert(v.clone())=>cursor=Some(v.clone()),
                    _=>return Err("MCP pagination cursor is invalid or repeated".into()),
                }
            }
            if !complete{return Err("MCP page limit exceeded; catalogue incomplete".into());}
            // Resources are optional: a broken resource catalogue must not take the tools down with it.
            let mut resources: Vec<Value> = vec![];
            let mut resources_error: Option<String> = None;
            let resource_capable = c
                .client
                .initialize_response
                .as_ref()
                .and_then(|r| r["result"]["capabilities"]["resources"].as_object())
                .is_some();
            if resource_capable {
                let mut cursors = HashSet::new();
                let mut cursor: Option<String> = None;
                let mut complete = false;
                for _ in 0..MAX_PAGES {
                    let raw = match self
                        .await_step(cancel, limit, c.client.list_resources_page(cursor.as_deref()))
                        .await
                    {
                        Ok(raw) => raw,
                        Err(error) => {
                            if cancel.load(Ordering::SeqCst) {
                                return Err(error);
                            }
                            resources_error = Some(error);
                            break;
                        }
                    };
                    emit(response(s, None, None, "resources/list", &raw))?;
                    original_bytes = original_bytes.saturating_add(raw.to_string().len());
                    if original_bytes > MAX_DISCOVERY_ORIGINALS {
                        let mut cache = lock(&self.cache);
                        let v = cache
                            .entry(s.id.clone())
                            .or_insert(json!({"revision":s.revision}));
                        v["originalCaptureIncomplete"] = json!(true);
                        return Err("Native MCP discovery originals exceeded 32 MiB; capture is incomplete".into());
                    }
                    original["resourcesList"].as_array_mut().unwrap().push(raw.clone());
                    self.cache_put(&s.id,json!({"revision":s.revision,"originalDiscovery":original}))?;
                    if raw.get("error").is_some() {
                        resources_error = Some("MCP resources/list returned a protocol error; inspect original discovery".into());
                        break;
                    }
                    let Some(page) = raw["result"]["resources"].as_array() else {
                        resources_error = Some("MCP resources/list omitted its resources array".into());
                        break;
                    };
                    for entry in page {
                        let uri = entry["uri"]
                            .as_str()
                            .filter(|uri| !uri.is_empty() && uri.len() <= 4096);
                        let name = entry["name"]
                            .as_str()
                            .filter(|name| !name.is_empty() && name.chars().count() <= 512);
                        let (Some(uri), Some(_)) = (uri, name) else {
                            resources_error = Some("MCP resource entry has an invalid uri or name".into());
                            break;
                        };
                        if resources.iter().any(|r| r["uri"] == json!(uri)) {
                            resources_error = Some("MCP resource uri is duplicated".into());
                            break;
                        }
                        resources.push(entry.clone());
                        if resources.len() > MAX_RESOURCES
                            || json!(resources).to_string().len() > MAX_RESOURCES_BYTES
                        {
                            resources_error = Some("MCP resource catalogue limit exceeded".into());
                            break;
                        }
                    }
                    if resources_error.is_some() {
                        break;
                    }
                    match raw["result"].get("nextCursor") {
                        None => {
                            complete = true;
                            break;
                        }
                        Some(Value::String(v)) if !v.is_empty() && v.len() <= 4096 && cursors.insert(v.clone()) => {
                            cursor = Some(v.clone())
                        }
                        _ => {
                            resources_error = Some("MCP resource pagination cursor is invalid or repeated".into());
                            break;
                        }
                    }
                }
                if resources_error.is_none() && !complete {
                    resources_error = Some("MCP resource page limit exceeded; catalogue incomplete".into());
                }
                if resources_error.is_some() {
                    resources.clear();
                }
            }
            // Listed for what the server offers. A template is not a resource: reading one takes
            // an exact uri from the list above, so templates are not offered to the model.
            let mut templates: Vec<Value> = vec![];
            let mut templates_error: Option<String> = None;
            if resource_capable {
                let mut cursors = HashSet::new();
                let mut cursor: Option<String> = None;
                let mut complete = false;
                for _ in 0..MAX_PAGES {
                    let raw = match self
                        .await_step(cancel, limit, c.client.list_resource_templates_page(cursor.as_deref()))
                        .await
                    {
                        Ok(raw) => raw,
                        Err(error) => {
                            if cancel.load(Ordering::SeqCst) {
                                return Err(error);
                            }
                            templates_error = Some(error);
                            break;
                        }
                    };
                    emit(response(s, None, None, "resources/templates/list", &raw))?;
                    original_bytes = original_bytes.saturating_add(raw.to_string().len());
                    if original_bytes > MAX_DISCOVERY_ORIGINALS {
                        let mut cache = lock(&self.cache);
                        let v = cache
                            .entry(s.id.clone())
                            .or_insert(json!({"revision":s.revision}));
                        v["originalCaptureIncomplete"] = json!(true);
                        return Err("Native MCP discovery originals exceeded 32 MiB; capture is incomplete".into());
                    }
                    original["resourceTemplatesList"].as_array_mut().unwrap().push(raw.clone());
                    self.cache_put(&s.id,json!({"revision":s.revision,"originalDiscovery":original}))?;
                    if let Some(error) = raw.get("error") {
                        // The method is optional: a server without it simply has no templates.
                        if error["code"] != json!(-32601) {
                            templates_error = Some("MCP resources/templates/list returned a protocol error; inspect original discovery".into());
                        }
                        complete = true;
                        break;
                    }
                    let Some(page) = raw["result"]["resourceTemplates"].as_array() else {
                        templates_error = Some("MCP resources/templates/list omitted its resourceTemplates array".into());
                        break;
                    };
                    templates.extend(page.iter().cloned());
                    if templates.len() > MAX_RESOURCES
                        || json!(templates).to_string().len() > MAX_RESOURCES_BYTES
                    {
                        templates_error = Some("MCP resource template limit exceeded".into());
                        break;
                    }
                    match raw["result"].get("nextCursor") {
                        None => {
                            complete = true;
                            break;
                        }
                        Some(Value::String(v)) if !v.is_empty() && v.len() <= 4096 && cursors.insert(v.clone()) => {
                            cursor = Some(v.clone())
                        }
                        _ => {
                            templates_error = Some("MCP resource template pagination cursor is invalid or repeated".into());
                            break;
                        }
                    }
                }
                if templates_error.is_none() && !complete {
                    templates_error = Some("MCP resource template page limit exceeded; list incomplete".into());
                }
                if templates_error.is_some() {
                    templates.clear();
                }
            }
            // The order a server lists things in means nothing, so it changes no revision and no
            // byte of the toolset. The cache and the journal keep what the server sent.
            let mut sorted_resources = resources.clone();
            sorted_resources.sort_by(|a, b| a["uri"].as_str().cmp(&b["uri"].as_str()));
            let resource_catalogue = hash(&json!(sorted_resources));
            // Prompts are optional too: a broken prompt catalogue leaves tools and resources usable.
            let mut prompts: Vec<Value> = vec![];
            let mut prompts_error: Option<String> = None;
            let prompt_capable = c
                .client
                .initialize_response
                .as_ref()
                .and_then(|r| r["result"]["capabilities"]["prompts"].as_object())
                .is_some();
            if prompt_capable {
                let mut cursors = HashSet::new();
                let mut cursor: Option<String> = None;
                let mut complete = false;
                for _ in 0..MAX_PAGES {
                    let raw = match self
                        .await_step(cancel, limit, c.client.list_prompts_page(cursor.as_deref()))
                        .await
                    {
                        Ok(raw) => raw,
                        Err(error) => {
                            if cancel.load(Ordering::SeqCst) {
                                return Err(error);
                            }
                            prompts_error = Some(error);
                            break;
                        }
                    };
                    emit(response(s, None, None, "prompts/list", &raw))?;
                    original_bytes = original_bytes.saturating_add(raw.to_string().len());
                    if original_bytes > MAX_DISCOVERY_ORIGINALS {
                        let mut cache = lock(&self.cache);
                        let v = cache
                            .entry(s.id.clone())
                            .or_insert(json!({"revision":s.revision}));
                        v["originalCaptureIncomplete"] = json!(true);
                        return Err("Native MCP discovery originals exceeded 32 MiB; capture is incomplete".into());
                    }
                    original["promptsList"].as_array_mut().unwrap().push(raw.clone());
                    self.cache_put(&s.id,json!({"revision":s.revision,"originalDiscovery":original}))?;
                    if raw.get("error").is_some() {
                        prompts_error = Some("MCP prompts/list returned a protocol error; inspect original discovery".into());
                        break;
                    }
                    let Some(page) = raw["result"]["prompts"].as_array() else {
                        prompts_error = Some("MCP prompts/list omitted its prompts array".into());
                        break;
                    };
                    for entry in page {
                        let Some(name) = entry["name"]
                            .as_str()
                            .filter(|name| !name.is_empty() && name.chars().count() <= 512)
                        else {
                            prompts_error = Some("MCP prompt entry has an invalid name".into());
                            break;
                        };
                        if prompts.iter().any(|p| p["name"] == json!(name)) {
                            prompts_error = Some("MCP prompt name is duplicated".into());
                            break;
                        }
                        if let Some(arguments) = entry.get("arguments") {
                            let Some(arguments) = arguments.as_array() else {
                                prompts_error = Some("MCP prompt arguments are invalid".into());
                                break;
                            };
                            if arguments.iter().any(|argument| {
                                !argument.is_object()
                                    || argument["name"]
                                        .as_str()
                                        .is_none_or(|name| name.is_empty())
                            }) {
                                prompts_error = Some("MCP prompt argument is invalid".into());
                                break;
                            }
                        }
                        prompts.push(entry.clone());
                        if prompts.len() > MAX_PROMPTS
                            || json!(prompts).to_string().len() > MAX_PROMPTS_BYTES
                        {
                            prompts_error = Some("MCP prompt catalogue limit exceeded".into());
                            break;
                        }
                    }
                    if prompts_error.is_some() {
                        break;
                    }
                    match raw["result"].get("nextCursor") {
                        None => {
                            complete = true;
                            break;
                        }
                        Some(Value::String(v)) if !v.is_empty() && v.len() <= 4096 && cursors.insert(v.clone()) => {
                            cursor = Some(v.clone())
                        }
                        _ => {
                            prompts_error = Some("MCP prompt pagination cursor is invalid or repeated".into());
                            break;
                        }
                    }
                }
                if prompts_error.is_none() && !complete {
                    prompts_error = Some("MCP prompt page limit exceeded; catalogue incomplete".into());
                }
                if prompts_error.is_some() {
                    prompts.clear();
                }
            }
            let mut sorted_tools=tools.clone();
            sorted_tools.sort_by(|a,b|a["name"].as_str().cmp(&b["name"].as_str()));
            let catalogue=hash(&json!(sorted_tools));let mut names=HashSet::new();let mut routes=vec![];let mut exposed=vec![];
            for t in &tools {
                let name=t["name"].as_str().filter(|n|!n.is_empty()&&n.len()<=1024).ok_or("Invalid MCP tool name")?;
                if !t.is_object()||!names.insert(name){return Err("Duplicate or invalid MCP tool entry".into());}
                // A tool of the app's own server that the built-in agent already has is not offered.
                if self.tool_excluded(s,name){continue;}
                let model=self.tool_model_name(s,name);let schema=t["inputSchema"].clone();let schema_hash=hash(&schema);
                if t["execution"]["taskSupport"]=="required" {
                    exposed.push(json!({"modelName":model,"originalName":name,"inputSchemaSha256":schema_hash,"unavailableReason":"This tool requires MCP tasks; tasks are unsupported by native MCP"}));continue;
                }
                match compile(&schema) {
                    Ok(validator)=>{
                        let r=Route{server:s.clone(),original:name.into(),schema:schema.clone(),schema_hash:schema_hash.clone(),catalogue:catalogue.clone(),client_id:c.generation.clone(),validator:Arc::new(validator)};
                        let description=self.tool_description(s,name,t["description"].as_str().unwrap_or(""));
                        routes.push((model.clone(),r,json!({"type":"function","function":{"name":model,"description":description,"parameters":schema}})));
                        exposed.push(json!({"modelName":model,"originalName":name,"inputSchemaSha256":schema_hash}));
                    }
                    Err(reason)=>exposed.push(json!({"modelName":model,"originalName":name,"inputSchemaSha256":schema_hash,"unavailableReason":reason})),
                }
            }
            routes.sort_by(|a:&(String,Route,Value),b|a.1.original.cmp(&b.1.original));
            self.check(s,&c.resolved,roots)?;
            self.cache_put(&s.id,json!({"revision":s.revision,"status":"ready","catalogueStale":c.client.catalogue_changed(),"negotiatedProtocolVersion":c.client.protocol_version,"serverInfo":original["initialize"]["result"]["serverInfo"],"tools":tools,"exposedTools":exposed,"catalogueRevision":catalogue,"resources":resources,"resourcesError":resources_error,"resourceCatalogueRevision":resource_catalogue,"resourceTemplates":templates,"resourceTemplatesError":templates_error,"prompts":prompts,"promptsError":prompts_error,"originalDiscovery":original}))?;
            Ok((routes, sorted_resources, resource_catalogue, catalogue))
        }).await.unwrap_or_else(|_|Err("Native MCP discovery total deadline exceeded".into()));
        match result {
            Ok((routes, resources, resource_catalogue, catalogue)) => {
                pack::record_ready(&s.id);
                c.catalogue = catalogue;
                c.resource_catalogue = resource_catalogue.clone();
                let discovered = Discovered {
                    connection: c,
                    routes,
                    resources,
                    resource_catalogue,
                };
                self.remember_offer(&discovered);
                Ok(discovered)
            }
            Err(e) => {
                c.client.close().await;
                Err(e)
            }
        }
    }
    /// What Settings shows for a server whose discovery failed. Only the transport's own report of
    /// an HTTP 401 means the server wants a sign-in.
    fn mark_failed(&self, id: &str, revision: &str, error: &str) {
        let mut cache = lock(&self.cache);
        let v = cache
            .entry(id.into())
            .or_insert(json!({"revision":revision}));
        if v["revision"] != json!(revision) {
            *v = json!({"revision":revision});
        }
        v["status"] = json!(if unauthorized(error) {
            "needs-auth"
        } else {
            "failed"
        });
        if error.contains("incomplete") {
            v["originalCaptureIncomplete"] = json!(true);
        }
        v["error"] = json!(error);
        v.as_object_mut().unwrap().remove("discoveryId");
    }
    pub async fn discover(
        &self,
        id: &str,
        revision: &str,
        operation: &str,
    ) -> Result<Value, String> {
        uuid::Uuid::parse_str(operation).map_err(|_| "discoveryId must be a UUID")?;
        let _gate = self.operations.begin().map_err(str::to_owned)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let _registration = self.register(id, operation, cancel.clone())?;
        let (s, on) = self
            .config
            .list()?
            .into_iter()
            .find(|(s, _)| s.id == id)
            .ok_or("Unknown native MCP server")?;
        if !on || s.revision != revision {
            return Err("Enable this exact native MCP revision before discovery".into());
        }
        lock(&self.cache).insert(
            id.into(),
            json!({"revision":revision,"status":"discovering","discoveryId":operation}),
        );
        let result = self
            .discover_connected(
                &s,
                &[],
                &cancel,
                tokio::time::Instant::now() + DISCOVERY,
                &mut |_| Ok(()),
            )
            .await;
        match result {
            Ok(mut discovered) => {
                discovered.connection.client.close().await;
                Ok(json!({"server":self.current(id)?,"discoveryId":operation}))
            }
            Err(error) => {
                self.mark_failed(id, revision, &error);
                Ok(json!({"server":self.current(id)?,"discoveryId":operation}))
            }
        }
    }
    /// Connects the enabled servers for one turn. A server that cannot be used is left out of this
    /// turn with a notice and tried again on the next: a turn only ever narrows to what passed its
    /// checks. Only a cancellation, or a record the journal could not keep, ends the turn here.
    #[cfg(test)]
    pub async fn connect_turn(
        &self,
        roots: &[PathBuf],
        scope: ToolsetScope,
        cancel: Arc<AtomicBool>,
        sampling: Option<&sampling::Context>,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<TurnClients, String> {
        self.connect_chat(None, roots, scope, cancel, sampling, emit)
            .await
    }
    /// The same for a turn of `chat`, which takes the connections its earlier turns left in the pool
    /// and gives them back at [`NativeMcp::release`]. With no chat they end with the turn.
    pub async fn connect_chat(
        &self,
        chat: Option<TurnChat<'_>>,
        roots: &[PathBuf],
        scope: ToolsetScope,
        cancel: Arc<AtomicBool>,
        sampling: Option<&sampling::Context>,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<TurnClients, String> {
        let deadline = tokio::time::Instant::now() + DISCOVERY;
        self.connect_turn_until(chat, roots, scope, cancel, sampling, deadline, emit)
            .await
    }
    #[allow(clippy::too_many_arguments)]
    async fn connect_turn_until(
        &self,
        chat: Option<TurnChat<'_>>,
        roots: &[PathBuf],
        scope: ToolsetScope,
        cancel: Arc<AtomicBool>,
        sampling: Option<&sampling::Context>,
        deadline: tokio::time::Instant,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<TurnClients, String> {
        let mut turn = TurnClients {
            snapshot: ToolsetSnapshot::builtins(scope),
            connections: BTreeMap::new(),
            chat: chat.map(|chat| chat.id.to_owned()),
            roots: roots.to_vec(),
        };
        turn.snapshot.generation = self.generation()?;
        let code_mode = chat.is_some_and(|chat| chat.code_mode);
        if code_mode {
            turn.snapshot.code_mode = Some(BTreeMap::new());
        }
        let chat = chat.map(|chat| chat.id);
        // The app plugins' servers this turn gets, after the user's own.
        let app = if scope.plan {
            vec![]
        } else {
            self.app_servers(chat, roots)
        };
        if let Some(chat) = chat {
            let enabled = self.config.list()?;
            for server in self.pool.servers(chat) {
                if !enabled.iter().any(|(s, on)| *on && s.id == server)
                    && !app.iter().any(|s| s.id == server)
                {
                    if let Some(connection) = self.pool.take(chat, &server) {
                        pool::retire(connection);
                    }
                }
            }
        }
        if scope.plan {
            return Ok(turn);
        }
        if code_mode {
            // Always all of them, so the list does not depend on what the servers offer.
            turn.snapshot.definitions.extend(code_mode::definitions());
            turn.snapshot.definitions.extend(resource_definitions());
        }
        // A failed record is not a failed server: it is told apart from one here, and ends the turn.
        let not_recorded = AtomicBool::new(false);
        let recording = Mutex::new(|event: Value| {
            emit(event).inspect_err(|_| not_recorded.store(true, Ordering::SeqCst))
        });
        let reserve = Reserve::later();
        let servers = self
            .config
            .list()?
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(s, _)| s)
            .chain(app)
            .collect::<Vec<_>>();
        // All at the same time: the turn waits for the slowest server, not for each after the other.
        // Their tools are put in the toolset below in the servers' own order, whoever answered first.
        let connecting = servers.into_iter().map(|s| {
            let (cancel, recording) = (&cancel, &recording);
            async move {
                let connected = if tokio::time::Instant::now() >= deadline {
                    Err("Native MCP discovery total deadline exceeded".to_owned())
                } else {
                    let op = uuid::Uuid::new_v4().to_string();
                    match self.register(&s.id, &op, cancel.clone()) {
                        Ok(_registration) => {
                            let mut record = |event: Value| (*lock(recording))(event);
                            self.connect_server(chat, &s, roots, cancel, deadline, &mut record)
                                .await
                        }
                        Err(error) => Err(error),
                    }
                };
                (s, connected)
            }
        });
        let mut connected = futures_util::future::join_all(connecting).await;
        let mut recording = recording.into_inner().unwrap_or_else(|p| p.into_inner());
        if cancel.load(Ordering::SeqCst) || not_recorded.load(Ordering::SeqCst) {
            let error = connected
                .iter()
                .find_map(|(_, connected)| connected.as_ref().err().cloned())
                .unwrap_or_else(|| "Native MCP operation cancelled".to_owned());
            for (_, connected) in &mut connected {
                if let Ok(discovered) = connected {
                    discovered.connection.client.close().await;
                }
            }
            self.release(&mut turn).await;
            return Err(error);
        }
        let mut connected = connected.into_iter();
        while let Some((s, connection)) = connected.next() {
            let installed = match connection {
                Ok(mut discovered) => {
                    match install_routes(&mut turn, std::mem::take(&mut discovered.routes), reserve)
                    {
                        Ok(()) => Ok(discovered),
                        Err(error) => {
                            discovered.connection.client.close().await;
                            Err(error)
                        }
                    }
                }
                Err(error) => Err(error),
            };
            let Discovered {
                mut connection,
                resources,
                resource_catalogue,
                ..
            } = match installed {
                Ok(discovered) => discovered,
                Err(error) => {
                    if let Err(error) = self.skip_server(&s, &error, &mut recording) {
                        for (_, rest) in connected {
                            if let Ok(rest) = rest {
                                pool::retire(rest.connection);
                            }
                        }
                        self.release(&mut turn).await;
                        return Err(error);
                    }
                    continue;
                }
            };
            // Sampling is attached only after discovery, so a request during the handshake is
            // refused instead of blocking the per-step deadline on an approval wait.
            if let Some(sampling) = sampling {
                let handler = sampling.handler(&s);
                connection
                    .client
                    .set_server_request_handler(handler.clone());
                connection.server_requests = Some(handler);
            }
            let client_id = connection.generation.clone();
            turn.connections.insert(s.id.clone(), connection);
            for resource in resources {
                let Some(uri) = resource["uri"].as_str() else {
                    continue;
                };
                let Some(name) = resource["name"].as_str() else {
                    continue;
                };
                turn.snapshot.resources.push(ResourceRoute {
                    server: s.clone(),
                    uri: uri.into(),
                    name: name.into(),
                    description: resource["description"].as_str().unwrap_or("").into(),
                    mime_type: resource["mimeType"].as_str().map(str::to_owned),
                    catalogue: resource_catalogue.clone(),
                    client_id: client_id.clone(),
                });
            }
        }
        if !code_mode && !turn.snapshot.resources.is_empty() {
            // `Reserve` keeps this room, so going without them is only a guard.
            let definitions = resource_definitions();
            let mut fits = turn.snapshot.definitions.clone();
            let mut room = true;
            for definition in &definitions {
                let name = &definition["function"]["name"];
                if fits.iter().any(|d| &d["function"]["name"] == name)
                    || fits.len() >= MAX_TOOLS
                    || !catalogue_fits(&fits, definition, MAX_CATALOGUE)
                {
                    room = false;
                    break;
                }
                fits.push(definition.clone());
            }
            if room {
                turn.snapshot.definitions = fits;
            } else {
                tracing::warn!("MCP resource tools do not fit this turn's toolset; left out");
                turn.snapshot.resources.clear();
            }
        }
        turn.snapshot.seal();
        Ok(turn)
    }
    /// One server's connection for this turn: the one the chat kept, when it is still exactly what
    /// was approved and still answers; otherwise a new one. A kept connection that fails here costs
    /// one restart, so a server that died between turns is back and the turn hardly notices.
    async fn connect_server(
        &self,
        chat: Option<&str>,
        s: &Server,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        deadline: tokio::time::Instant,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<Discovered, String> {
        let kept = chat.and_then(|chat| self.pool.take(chat, &s.id));
        let (resolved, authorization) = match self.authorize(s, roots).await {
            Ok(authorized) => authorized,
            Err(error) => {
                if let Some(connection) = kept {
                    pool::retire(connection);
                }
                return Err(error);
            }
        };
        let mut kept = match self.recall(s, &resolved, kept) {
            online::Recalled::Offers(discovered) => return Ok(discovered),
            online::Recalled::Silent(error) => return Err(error),
            online::Recalled::Ask(kept) => kept,
        };
        // Another chat, or the app itself, may be asking such a server right now: its answer does.
        let mut asking = None;
        if self.shared(s, &resolved) {
            let turn = self.online.asking(&s.id).lock_owned();
            let waited = tokio::select! {
                _ = provider::cancelled(cancel) => Err("Native MCP operation cancelled"),
                turn = tokio::time::timeout_at(deadline, turn) => {
                    turn.map_err(|_| "Native MCP discovery total deadline exceeded")
                }
            };
            asking = match waited {
                Ok(turn) => Some(turn),
                Err(error) => {
                    if let Some(connection) = kept {
                        pool::retire(connection);
                    }
                    return Err(error.into());
                }
            };
            kept = match self.recall(s, &resolved, kept) {
                online::Recalled::Offers(discovered) => return Ok(discovered),
                online::Recalled::Silent(error) => return Err(error),
                online::Recalled::Ask(kept) => kept,
            };
        }
        let sign_in = authorization.as_deref().map(|v| digest(v.as_bytes()));
        let mut restarted = false;
        if let Some(mut connection) = kept {
            let bound = connection.server.revision == s.revision
                && connection.resolved == resolved
                && connection.sign_in == sign_in;
            if !bound {
                pool::retire(connection);
            } else if !connection.client.alive().await {
                restarted = true;
                pool::retire(connection);
            } else {
                match self
                    .discover_on(connection, false, s, roots, cancel, deadline, emit)
                    .await
                {
                    Ok(discovered) => return Ok(discovered),
                    Err(error) if cancel.load(Ordering::SeqCst) => return Err(error),
                    Err(_) => restarted = true,
                }
            }
        }
        let connection = self.open(s, resolved.clone(), authorization.as_deref());
        let discovered = self
            .discover_on(connection, true, s, roots, cancel, deadline, emit)
            .await
            .inspect_err(|error| {
                if !cancel.load(Ordering::SeqCst) {
                    self.remember_silence(s, &resolved, error);
                }
            })?;
        drop(asking);
        if restarted {
            emit(json!({"type":"mcp_reconnected","serverId":s.id,"serverName":s.name}))?;
        }
        Ok(discovered)
    }
    /// A turn is over. What can serve the chat's next turn waits in the pool, and the rest ends. A
    /// connection whose grant no longer matches, or with an answer still owed, is not kept. Nothing
    /// that answers the old turn stays attached: its approval channel ended with it.
    pub async fn release(&self, turn: &mut TurnClients) {
        let mut kept = vec![];
        for (_, mut connection) in std::mem::take(&mut turn.connections) {
            let keep = turn.chat.is_some()
                && !computer_use::owned(&connection.server)
                && !connection.dead
                && !connection.unsettled
                && self
                    .check(&connection.server, &connection.resolved, &turn.roots)
                    .is_ok()
                && connection.client.alive().await;
            if keep {
                connection
                    .client
                    .set_server_request_handler(Arc::new(pool::NoServerRequests));
                connection.server_requests = None;
                connection.reconnects = 0;
                kept.push(connection);
            } else {
                connection.client.close().await;
            }
        }
        if let Some(chat) = &turn.chat {
            self.pool.park(chat, kept);
        }
    }
    #[cfg(test)]
    pub(crate) fn set_pool_idle_limit(&self, limit: Duration) {
        self.pool.set_idle_limit(limit);
    }
    /// A chat is gone: what it kept ends with it.
    pub fn close_chat(&self, chat: &str) {
        for connection in self.pool.take_chat(chat) {
            pool::retire(connection);
        }
    }
    /// Records that one server sits this turn out. The error strings here are the app's own, with
    /// the transport's details already removed.
    fn skip_server(
        &self,
        s: &Server,
        error: &str,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<(), String> {
        self.mark_failed(&s.id, &s.revision, error);
        pack::record_failure(&s.id, error);
        let message = error.chars().take(MAX_SKIP_MESSAGE).collect::<String>();
        emit(
            json!({"type":"mcp_server_skipped","serverId":s.id,"serverName":s.name,"message":message}),
        )
    }
    /// Before a call goes out: starts the server again when its connection is known to be gone.
    pub(super) async fn ensure_connected(
        &self,
        turn: &mut TurnClients,
        id: &str,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let connection = turn
            .connections
            .get_mut(id)
            .ok_or("MCP client is no longer connected")?;
        if !connection.dead && connection.client.alive().await {
            return Ok(());
        }
        self.reconnect(turn, id, roots, cancel, emit).await
    }
    /// Replaces a lost connection for the rest of the turn, only with one that is what the turn was
    /// approved against: discovery checks the stored revision, its grant and the launch again, and
    /// the new connection must have the same launch, tool catalogue, resources and protocol. The
    /// snapshot does not change, so the toolset's bytes and id stay; only the routes follow the new
    /// generation. Whatever fails here leaves the old connection marked dead and sends nothing.
    pub(super) async fn reconnect(
        &self,
        turn: &mut TurnClients,
        id: &str,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let connection = turn
            .connections
            .get_mut(id)
            .ok_or("MCP client is no longer connected")?;
        // One that waited for this call is started, not started again.
        let first = std::mem::take(&mut connection.waiting);
        connection.dead = true;
        if connection.reconnects >= MAX_RECONNECTS {
            return Err("This MCP server lost its connection too many times in this turn.".into());
        }
        if !first {
            connection.reconnects += 1;
        }
        connection.client.close().await;
        let server = connection.server.clone();
        let deadline = tokio::time::Instant::now() + DISCOVERY;
        let mut discovered = match self
            .discover_connected(&server, roots, cancel, deadline, emit)
            .await
        {
            Ok(discovered) => discovered,
            Err(error) => {
                self.mark_failed(&server.id, &server.revision, &error);
                return Err(error);
            }
        };
        let fresh = &mut discovered.connection;
        if fresh.resolved != connection.resolved
            || fresh.catalogue != connection.catalogue
            || fresh.resource_catalogue != connection.resource_catalogue
            || fresh.client.protocol_version != connection.client.protocol_version
        {
            fresh.client.close().await;
            return Err(
                "This MCP server came back with a different launch or catalogue than this turn was approved against."
                    .into(),
            );
        }
        if let Some(handler) = &connection.server_requests {
            fresh.client.set_server_request_handler(handler.clone());
            fresh.server_requests = Some(handler.clone());
        }
        fresh.reconnects = connection.reconnects;
        let generation = fresh.generation.clone();
        *connection = discovered.connection;
        for route in turn.snapshot.routes.values_mut() {
            if route.server.id == id {
                route.client_id = generation.clone();
            }
        }
        for resource in &mut turn.snapshot.resources {
            if resource.server.id == id {
                resource.client_id = generation.clone();
            }
        }
        if first {
            return Ok(());
        }
        emit(json!({"type":"mcp_reconnected","serverId":server.id,"serverName":server.name}))
    }
    pub fn mark_stale(&self, id: &str) {
        if let Some(v) = lock(&self.cache).get_mut(id) {
            v["catalogueStale"] = json!(true);
        }
    }
    pub fn has_enabled(&self) -> Result<bool, String> {
        Ok(self.config.list()?.iter().any(|(_, on)| *on))
    }
    /// Start an OAuth authorization-code flow for one exact enabled HTTP/SSE server.
    pub async fn begin_auth(&self, server_id: &str) -> Result<oauth::Start, String> {
        let (s, on) = self
            .config
            .list()?
            .into_iter()
            .find(|(s, _)| s.id == server_id)
            .ok_or("Unknown native MCP server")?;
        if !on {
            return Err("Enable this exact native MCP revision before signing in".into());
        }
        let resolved = s.config.resolve(&[])?;
        self.config.check(&s, &resolved, &[])?;
        let start = {
            let _gate = self.operations.begin().map_err(str::to_owned)?;
            self.oauth.begin(&s, &resolved).await?
        };
        lock(&self.pending_auth).insert(server_id.into(), start.cancel.clone());
        Ok(start)
    }
    pub fn cancel_auth(&self, server_id: &str) {
        if let Some(cancel) = lock(&self.pending_auth).get(server_id) {
            cancel.store(true, Ordering::SeqCst);
        }
    }
    pub fn finish_auth(&self, server_id: &str) {
        lock(&self.pending_auth).remove(server_id);
    }
    /// Retained prompt catalogue of enabled servers; no connection and no server call.
    pub fn prompts(&self) -> Result<Value, String> {
        let servers = self.config.list()?;
        let cache = lock(&self.cache);
        let mut prompts = vec![];
        let mut errors = vec![];
        for (s, on) in servers {
            if !on {
                continue;
            }
            let Some(entry) = cache.get(&s.id).filter(|v| v["revision"] == s.revision) else {
                continue;
            };
            if let Some(error) = entry["promptsError"].as_str() {
                errors.push(json!({"serverId":s.id,"serverName":s.name,"error":error}));
            }
            for prompt in entry["prompts"].as_array().into_iter().flatten() {
                prompts.push(json!({"serverId":s.id,"serverName":s.name,"configRevision":s.revision,"name":prompt["name"],"title":prompt["title"],"description":prompt["description"],"arguments":prompt["arguments"]}));
            }
        }
        Ok(json!({"prompts":prompts,"errors":errors}))
    }
    /// Explicit user action: fetch one retained prompt's text from its exact enabled server revision.
    pub async fn get_prompt(
        &self,
        server_id: &str,
        name: &str,
        arguments: &Value,
    ) -> Result<Value, String> {
        let (s, on) = self
            .config
            .list()?
            .into_iter()
            .find(|(s, _)| s.id == server_id)
            .ok_or("Unknown native MCP server")?;
        if !on {
            return Err("This native MCP server is disabled".into());
        }
        let cached = lock(&self.cache)
            .get(server_id)
            .filter(|v| v["revision"] == s.revision)
            .cloned()
            .ok_or("Run Test & discover for this server before using its prompts")?;
        let prompt = cached["prompts"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["name"] == json!(name))
            .cloned()
            .ok_or("This prompt is not in the retained catalogue; run Test & discover again")?;
        let declared = prompt["arguments"].as_array().cloned().unwrap_or_default();
        let provided = arguments
            .as_object()
            .ok_or("Prompt arguments must be an object")?;
        for (key, value) in provided {
            if !declared
                .iter()
                .any(|argument| argument["name"] == json!(key))
            {
                return Err("Prompt argument is not declared by this prompt".into());
            }
            if !value.is_string() {
                return Err("Prompt argument values must be strings".into());
            }
        }
        for argument in &declared {
            if argument["required"] == true
                && provided
                    .get(argument["name"].as_str().unwrap_or(""))
                    .is_none()
            {
                return Err("A required prompt argument is missing".into());
            }
        }
        let _gate = self.operations.begin().map_err(str::to_owned)?;
        let resolved = s.config.resolve(&[])?;
        self.config.check(&s, &resolved, &[])?;
        let authorization = self.oauth.bearer(&s, &resolved).await?;
        let transport = self.transport(&resolved, authorization.as_deref());
        let mut client = McpClient::new(transport);
        let cancel = Arc::new(AtomicBool::new(false));
        let result = async {
            self.await_step(&cancel, ROUND_TRIP, client.connect())
                .await?;
            self.config.check(&s, &resolved, &[])?;
            self.await_step(&cancel, ROUND_TRIP, client.get_prompt(name, arguments))
                .await
        }
        .await;
        client.close().await;
        let raw = result?;
        if let Some(error) = raw.get("error") {
            let message = error["message"].as_str().unwrap_or("unknown error");
            return Err(format!("MCP prompt {name} returned an error: {message}"));
        }
        let result = &raw["result"];
        let messages = result["messages"]
            .as_array()
            .ok_or("MCP prompts/get omitted its messages array")?;
        let mut projected = vec![];
        let mut excluded = std::collections::BTreeMap::<String, usize>::new();
        let mut bytes = 0usize;
        for message in messages {
            let role = message["role"]
                .as_str()
                .filter(|role| matches!(*role, "user" | "assistant"))
                .ok_or("MCP prompt message has an invalid role")?;
            let content = &message["content"];
            match content["type"].as_str() {
                Some("text") => {
                    let text = content["text"]
                        .as_str()
                        .ok_or("MCP prompt text content is invalid")?;
                    bytes = bytes.saturating_add(text.len());
                    if bytes > MAX_PROMPT_INSERT_BYTES {
                        return Err("This prompt is too large to insert (over 256 KiB)".into());
                    }
                    projected.push(json!({"role":role,"text":text}));
                }
                Some(kind) => {
                    *excluded.entry(kind.to_string()).or_default() += 1;
                }
                None => return Err("MCP prompt content is invalid".into()),
            }
        }
        if projected.is_empty() {
            return Err("This prompt has no text content to insert".into());
        }
        Ok(
            json!({"serverId":s.id,"serverName":s.name,"name":name,"title":prompt["title"],"description":result["description"],"messages":projected,"excludedContent":excluded,"totalBytes":bytes}),
        )
    }
    /// Checks only the server a call goes to: another server changing never costs this call.
    pub fn valid_server(
        &self,
        turn: &TurnClients,
        server: &str,
        roots: &[PathBuf],
    ) -> Result<(), String> {
        match turn.connections.get(server) {
            Some(c) => self.check(&c.server, &c.resolved, roots),
            None => Ok(()),
        }
    }
    /// Resolves once the server a card waits for is no longer the one the card named.
    pub fn invalidated_server<'a>(
        &'a self,
        turn: &TurnClients,
        server: &str,
        roots: &[PathBuf],
    ) -> impl std::future::Future<Output = ()> + Send + 'a {
        let check = turn
            .connections
            .get(server)
            .map(|c| (c.server.clone(), c.resolved.clone()));
        let roots = roots.to_vec();
        async move {
            let Some((s, r)) = check else {
                return std::future::pending().await;
            };
            loop {
                tokio::time::sleep(Duration::from_millis(25)).await;
                if self.check(&s, &r, &roots).is_err() {
                    return;
                }
            }
        }
    }
    /// Closes the connections whose server changed since they were made (edited, turned off,
    /// removed, its program updated, its sign-in gone), so nothing more reaches them this turn and
    /// none goes back to the chat's pool. Their tools stay in the list; a call to one is answered
    /// without sending anything, and the next turn connects what is current. The turn goes on.
    pub async fn close_stale(
        &self,
        turn: &mut TurnClients,
        roots: &[PathBuf],
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let stale = turn
            .connections
            .iter()
            .filter(|(_, c)| self.check(&c.server, &c.resolved, roots).is_err())
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in stale {
            let Some(mut c) = turn.connections.remove(&id) else {
                continue;
            };
            c.client.close().await;
            emit(
                json!({"type":"mcp_server_skipped","serverId":c.server.id,"serverName":c.server.name,"message":"It changed during this turn, so nothing more is sent to it until the next turn."}),
            )?;
        }
        Ok(())
    }
}
/// Adds one server's tools to the turn's snapshot under the combined limits: all of them or, with
/// the snapshot untouched, none.
fn install_routes(
    turn: &mut TurnClients,
    routes: Vec<(String, Route, Value)>,
    reserve: Reserve,
) -> Result<(), String> {
    // Computer use stays in the tool list: its screenshots reach the model through its results. So
    // do the app plugins' tools, which their skills and hooks name directly.
    let hidden = routes.first().is_some_and(|(_, route, _)| {
        !computer_use::owned(&route.server) && !pack::is_app_server(&route.server.id)
    });
    if let (true, Some(catalogue)) = (hidden, turn.snapshot.code_mode.as_mut()) {
        let mut next = catalogue.clone();
        for (name, route, definition) in &routes {
            next.insert(
                code_mode::code_name(route),
                code_mode::CodeTool {
                    model: name.clone(),
                    description: definition["function"]["description"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    schema: route.schema.clone(),
                },
            );
        }
        let bytes = next
            .values()
            .map(|tool| tool.description.len() + tool.schema.to_string().len())
            .sum::<usize>();
        if next.len() > code_mode::MAX_TOOLS || bytes > code_mode::MAX_CATALOGUE {
            return Err("Combined native MCP catalogue limit exceeded".into());
        }
        *catalogue = next;
        for (name, route, _) in routes {
            turn.snapshot.routes.insert(name, route);
        }
        return Ok(());
    }
    let mut definitions = turn.snapshot.definitions.clone();
    for (name, _, definition) in &routes {
        if turn.snapshot.routes.contains_key(name)
            || definitions
                .iter()
                .any(|d| d["function"]["name"] == name.as_str())
            || definitions.len().saturating_add(reserve.tools) >= MAX_TOOLS
        {
            return Err("MCP tool name collision or combined tool limit exceeded".into());
        }
        if !catalogue_fits(
            &definitions,
            definition,
            MAX_CATALOGUE.saturating_sub(reserve.bytes),
        ) {
            return Err("Combined native MCP catalogue byte limit exceeded".into());
        }
        definitions.push(definition.clone());
    }
    for (name, route, _) in routes {
        turn.snapshot.routes.insert(name, route);
    }
    turn.snapshot.definitions = definitions;
    Ok(())
}
/// Whether a discovery error reports an HTTP 401, in the words this module and the OAuth client
/// give one: [`sanitize`]'s `(code 401)` and an endpoint's `HTTP 401`. The digits anywhere else in
/// an error (a port, a path, the name of a missing environment variable) say nothing about sign-in.
fn unauthorized(error: &str) -> bool {
    ["(code 401)", "HTTP 401"]
        .iter()
        .any(|form| error.contains(form))
}
fn sanitize(e: &crate::mcp::client::McpError) -> String {
    if let Some(code) = e.code {
        return format!("Native MCP transport/protocol failure (code {code}); credentials and response body redacted");
    }
    if e.message
        .starts_with("Server's protocol version is not supported:")
    {
        return "Native MCP unsupported negotiated protocol revision; 2026 modern-only servers are unsupported".into();
    }
    if e.message.contains("limit") {
        return "Native MCP response limit exceeded; original capture is incomplete".into();
    }
    "Native MCP connection/protocol failure; credentials and response body redacted".into()
}
pub fn response(
    s: &Server,
    catalogue: Option<&str>,
    call: Option<&str>,
    method: &str,
    raw: &Value,
) -> Value {
    json!({"type":"mcp_response","serverId":s.id,"configRevision":s.revision,"catalogueRevision":catalogue,"toolCallId":call,"method":method,"raw":raw})
}
fn compile(schema: &Value) -> Result<jsonschema::Validator, String> {
    fn refs(v: &Value, depth: usize) -> bool {
        if depth > 128 {
            return false;
        }
        match v {
            Value::Object(o) => o.iter().all(|(k, v)| {
                if matches!(k.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef") {
                    v.as_str().is_some_and(|s| s.starts_with('#'))
                } else if k == "$schema" {
                    v.as_str().is_some_and(|s| {
                        matches!(
                            s,
                            "http://json-schema.org/draft-04/schema#"
                                | "http://json-schema.org/draft-06/schema#"
                                | "http://json-schema.org/draft-07/schema#"
                                | "https://json-schema.org/draft/2019-09/schema"
                                | "https://json-schema.org/draft/2020-12/schema"
                        )
                    })
                } else if k == "$vocabulary" {
                    false
                } else {
                    refs(v, depth + 1)
                }
            }),
            Value::Array(a) => a.iter().all(|v| refs(v, depth + 1)),
            _ => true,
        }
    }
    if !schema.is_object() || !refs(schema, 0) {
        return Err("Unsupported schema, dialect or external reference; tool unavailable".into());
    }
    jsonschema::validator_for(schema)
        .map_err(|_| "Invalid or unsupported JSON Schema; tool unavailable".into())
}

fn catalogue_fits(definitions: &[Value], next: &Value, budget: usize) -> bool {
    let mut bytes = serde_json::to_vec(definitions).map_or(usize::MAX, |v| v.len());
    bytes = bytes
        .saturating_add(next.to_string().len())
        .saturating_add(1);
    bytes <= budget
}
