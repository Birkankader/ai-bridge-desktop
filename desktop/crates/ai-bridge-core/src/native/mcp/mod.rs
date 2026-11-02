//! Native MCP clients are owned by one turn/discovery, never by a cached catalogue.
pub mod computer_use;
pub mod config;
mod execution;
mod oauth;
mod results;
pub(super) mod sampling;
#[cfg(test)]
pub(super) mod tests;
use super::{provider, tools::ToolExecutor};
use crate::{
    app_update::GatedRuns,
    cli::LiveChildren,
    mcp::client::{
        McpClient, McpTransport, SseTransport, StdioTransport, StreamableHttpTransport,
        SUPPORTED_PROTOCOL_VERSIONS,
    },
    Paths,
};
use config::{ConfigStore, Resolved, Server};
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
/// search on, and whether this run is a delegated child. Named fields so a caller cannot silently
/// swap two booleans.
#[derive(Clone, Copy)]
pub struct ToolsetScope {
    pub plan: bool,
    pub web_search: bool,
    pub delegated: bool,
}

#[derive(Clone)]
pub struct ToolsetSnapshot {
    pub id: String,
    pub definitions: Vec<Value>,
    pub routes: BTreeMap<String, Route>,
    pub resources: Vec<ResourceRoute>,
    pub generation: String,
}
impl ToolsetSnapshot {
    pub fn builtins(scope: ToolsetScope) -> Self {
        let ToolsetScope {
            plan,
            web_search,
            delegated,
        } = scope;
        let mut definitions = ToolExecutor::definitions();
        if !web_search {
            definitions.retain(|d| d["function"]["name"] != "web_search");
        }
        // A delegated child never reads the web: its card is about the worktree it was given, and
        // the network reach belongs to the root conversation that approved it.
        if delegated {
            definitions.retain(|d| {
                !matches!(
                    d["function"]["name"].as_str(),
                    Some("web_fetch" | "web_search")
                )
            });
        }
        if plan {
            definitions.retain(|d| {
                matches!(
                    d["function"]["name"].as_str(),
                    Some("read_file" | "search_files" | "list_files" | "web_fetch" | "web_search")
                )
            });
        }
        Self {
            id: toolset_id(&definitions, &json!([]), &json!([])),
            definitions,
            routes: BTreeMap::new(),
            resources: Vec::new(),
            generation: String::new(),
        }
    }
    pub fn event(&self) -> Value {
        json!({"type":"toolset_snapshot","toolsetId":self.id,"definitions":self.definitions,"mcp":self.routes.iter().map(|(n,r)|r.public(n)).collect::<Vec<_>>(),"resources":self.resources.iter().map(ResourceRoute::public).collect::<Vec<_>>(),"configGeneration":self.generation})
    }
    pub(crate) fn seal(&mut self) {
        let e = self.event();
        let definitions = e["definitions"].as_array().cloned().unwrap_or_default();
        self.id = toolset_id(&definitions, &e["mcp"], &e["resources"]);
    }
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
        delegated: false,
    });
    Ok((s.definitions, s.id, "builtins", None))
}
pub struct Connection {
    server: Server,
    resolved: Resolved,
    pub client: McpClient,
    pub generation: String,
}
pub struct TurnClients {
    pub snapshot: ToolsetSnapshot,
    connections: BTreeMap<String, Connection>,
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
            #[cfg(test)]
            computer_use_fixture: Mutex::new(None),
            live: Mutex::new(LiveChildren::new()),
            cache: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
            pending_auth: Mutex::new(HashMap::new()),
            effective: Mutex::new(None),
            cache_budget: MAX_RETAINED_CACHE,
            operations: GatedRuns::new(),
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
            }
        }
        result
    }
    pub fn get(&self) -> Result<Value, String> {
        let servers = self
            .config
            .list()?
            .into_iter()
            .map(|(s, on)| self.public(&s, on))
            .collect::<Vec<_>>();
        Ok(
            json!({"servers":servers,"configPath":self.config.path,"supportedProtocolVersions":SUPPORTED_PROTOCOL_VERSIONS}),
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
        self.config.check(s, r, roots)
    }
    fn transport(
        &self,
        s: &Server,
        r: &Resolved,
        authorization: Option<&str>,
    ) -> Box<dyn McpTransport> {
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
                .native();
                // Each screenshot is megabytes and a long turn takes many; one response stays
                // bounded, the connection's total does not.
                Box::new(if computer_use::owned(s) {
                    transport.without_total_limit()
                } else {
                    transport
                })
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
        f: impl std::future::Future<Output = Result<T, crate::mcp::client::McpError>>,
    ) -> Result<T, String> {
        tokio::select! {_ = provider::cancelled(cancel)=>Err("Native MCP operation cancelled".into()),r=tokio::time::timeout(ROUND_TRIP,f)=>r.map_err(|_|"Native MCP deadline exceeded".to_owned())?.map_err(|e|sanitize(&e))}
    }
    async fn discover_connected(
        &self,
        s: &Server,
        roots: &[PathBuf],
        cancel: &AtomicBool,
        deadline: tokio::time::Instant,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<(Connection, Vec<(String, Route, Value)>, Vec<Value>, String), String> {
        // The app's own program is not refused for living under a workspace, as a development
        // build does; everything a stored server's launch is checked for is about stored text.
        let resolved = if computer_use::owned(s) {
            computer_use::resolved(s)
        } else {
            s.config.resolve(roots)?
        };
        self.check(s, &resolved, roots)?;
        let authorization = self.oauth.bearer(s, &resolved).await?;
        let transport = self.transport(s, &resolved, authorization.as_deref());
        let mut c = Connection {
            server: s.clone(),
            resolved,
            client: McpClient::new(transport),
            generation: uuid::Uuid::new_v4().to_string(),
        };
        let result=tokio::time::timeout_at(deadline,async {
            let connected=self.await_step(cancel,c.client.connect()).await;
            let mut original=json!({"initialize":c.client.initialize_response,"list":[],"resourcesList":[],"promptsList":[]});
            let mut original_bytes=original.to_string().len();
            if let Some(raw)=&c.client.initialize_response {emit(response(s,None,None,"initialize",raw))?;}
            self.cache_put(&s.id,json!({"revision":s.revision,"originalDiscovery":original}))?;
            connected?;
            self.check(s,&c.resolved,roots)?;
            let mut tools=vec![];let mut cursors=HashSet::new();let mut cursor:Option<String>=None;let mut complete=false;
            for _ in 0..MAX_PAGES {
                let raw=self.await_step(cancel,c.client.list_tools_page(cursor.as_deref())).await?;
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
                if tools.len()+ToolExecutor::definitions().len()>MAX_TOOLS||json!(tools).to_string().len()>MAX_CATALOGUE{return Err("Native MCP catalogue limit exceeded".into());}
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
                        .await_step(cancel, c.client.list_resources_page(cursor.as_deref()))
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
            let resource_catalogue = hash(&json!(resources));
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
                        .await_step(cancel, c.client.list_prompts_page(cursor.as_deref()))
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
            let catalogue=hash(&json!(tools));let mut names=HashSet::new();let mut routes=vec![];let mut exposed=vec![];
            for t in &tools {
                let name=t["name"].as_str().filter(|n|!n.is_empty()&&n.len()<=1024).ok_or("Invalid MCP tool name")?;
                if !t.is_object()||!names.insert(name){return Err("Duplicate or invalid MCP tool entry".into());}
                let model=model_name(&s.id,name);let schema=t["inputSchema"].clone();let schema_hash=hash(&schema);
                if t["execution"]["taskSupport"]=="required" {
                    exposed.push(json!({"modelName":model,"originalName":name,"inputSchemaSha256":schema_hash,"unavailableReason":"This tool requires MCP tasks; tasks are unsupported by native MCP"}));continue;
                }
                match compile(&schema) {
                    Ok(validator)=>{
                        let r=Route{server:s.clone(),original:name.into(),schema:schema.clone(),schema_hash:schema_hash.clone(),catalogue:catalogue.clone(),client_id:c.generation.clone(),validator:Arc::new(validator)};
                        let description=format!("MCP server {} / {}. Untrusted server description: {}",s.name,name,t["description"].as_str().unwrap_or(""));
                        routes.push((model.clone(),r,json!({"type":"function","function":{"name":model,"description":description,"parameters":schema}})));
                        exposed.push(json!({"modelName":model,"originalName":name,"inputSchemaSha256":schema_hash}));
                    }
                    Err(reason)=>exposed.push(json!({"modelName":model,"originalName":name,"inputSchemaSha256":schema_hash,"unavailableReason":reason})),
                }
            }
            self.check(s,&c.resolved,roots)?;
            self.cache_put(&s.id,json!({"revision":s.revision,"status":"ready","catalogueStale":c.client.catalogue_changed(),"negotiatedProtocolVersion":c.client.protocol_version,"serverInfo":original["initialize"]["result"]["serverInfo"],"tools":tools,"exposedTools":exposed,"catalogueRevision":catalogue,"resources":resources,"resourcesError":resources_error,"resourceCatalogueRevision":resource_catalogue,"prompts":prompts,"promptsError":prompts_error,"originalDiscovery":original}))?;
            Ok((routes, resources, resource_catalogue))
        }).await.unwrap_or_else(|_|Err("Native MCP discovery total deadline exceeded".into()));
        match result {
            Ok((routes, resources, resource_catalogue)) => {
                Ok((c, routes, resources, resource_catalogue))
            }
            Err(e) => {
                c.client.close().await;
                Err(e)
            }
        }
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
            Ok((mut c, _, _, _)) => {
                c.client.close().await;
                Ok(json!({"server":self.current(id)?,"discoveryId":operation}))
            }
            failure => {
                let error = match failure {
                    Err(e) => e,
                    Ok(_) => unreachable!(),
                };
                let mut cache = lock(&self.cache);
                let v = cache
                    .entry(id.into())
                    .or_insert(json!({"revision":revision}));
                v["status"] = json!(if error.contains("401") {
                    "needs-auth"
                } else {
                    "failed"
                });
                if error.contains("incomplete") {
                    v["originalCaptureIncomplete"] = json!(true);
                }
                v["error"] = json!(error);
                v.as_object_mut().unwrap().remove("discoveryId");
                drop(cache);
                Ok(json!({"server":self.current(id)?,"discoveryId":operation}))
            }
        }
    }
    pub async fn connect_turn(
        &self,
        roots: &[PathBuf],
        scope: ToolsetScope,
        cancel: Arc<AtomicBool>,
        sampling: Option<&sampling::Context>,
        emit: &mut impl FnMut(Value) -> Result<(), String>,
    ) -> Result<TurnClients, String> {
        let mut turn = TurnClients {
            snapshot: ToolsetSnapshot::builtins(scope),
            connections: BTreeMap::new(),
        };
        turn.snapshot.generation = self.generation()?;
        if scope.plan {
            return Ok(turn);
        }
        let deadline = tokio::time::Instant::now() + DISCOVERY;
        for (s, on) in self.config.list()? {
            if !on {
                continue;
            }
            let op = uuid::Uuid::new_v4().to_string();
            let _registration = self.register(&s.id, &op, cancel.clone())?;
            if tokio::time::Instant::now() >= deadline {
                turn.close().await;
                return Err("Native MCP discovery total deadline exceeded".into());
            }
            let connected = self
                .discover_connected(&s, roots, &cancel, deadline, emit)
                .await;
            let (mut connection, routes, resources, resource_catalogue) = match connected {
                Ok(v) => v,
                Err(e) => {
                    turn.close().await;
                    return Err(e);
                }
            };
            // Sampling is attached only after discovery, so a request during the handshake is
            // refused instead of blocking the 15-second per-step deadline on an approval wait.
            if let Some(sampling) = sampling {
                connection
                    .client
                    .set_server_request_handler(sampling.handler(&s));
            }
            let client_id = connection.generation.clone();
            turn.connections.insert(s.id.clone(), connection);
            if let Err(error) = install_routes(&mut turn, routes) {
                turn.close().await;
                return Err(error);
            }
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
        if !turn.snapshot.resources.is_empty() {
            for definition in resource_definitions() {
                let name = definition["function"]["name"].as_str().unwrap_or("");
                if turn
                    .snapshot
                    .definitions
                    .iter()
                    .any(|d| d["function"]["name"] == name)
                    || turn.snapshot.definitions.len() >= MAX_TOOLS
                    || !catalogue_fits(&turn.snapshot.definitions, &definition, MAX_CATALOGUE)
                {
                    turn.close().await;
                    return Err("MCP resource tool collision or combined limit exceeded".into());
                }
                turn.snapshot.definitions.push(definition);
            }
        }
        turn.snapshot.seal();
        Ok(turn)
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
        let transport = self.transport(&s, &resolved, authorization.as_deref());
        let mut client = McpClient::new(transport);
        let cancel = Arc::new(AtomicBool::new(false));
        let result = async {
            self.await_step(&cancel, client.connect()).await?;
            self.config.check(&s, &resolved, &[])?;
            self.await_step(&cancel, client.get_prompt(name, arguments))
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
    pub fn valid_turn(&self, turn: &TurnClients, roots: &[PathBuf]) -> Result<(), String> {
        for c in turn.connections.values() {
            self.check(&c.server, &c.resolved, roots)?;
        }
        Ok(())
    }
    pub fn invalidated<'a>(
        &'a self,
        turn: &TurnClients,
        roots: &[PathBuf],
    ) -> impl std::future::Future<Output = ()> + Send + 'a {
        let checks = turn
            .connections
            .values()
            .map(|c| (c.server.clone(), c.resolved.clone()))
            .collect::<Vec<_>>();
        let roots = roots.to_vec();
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(25)).await;
                if checks
                    .iter()
                    .any(|(s, r)| self.check(s, r, &roots).is_err())
                {
                    return;
                }
            }
        }
    }
}
/// Adds one server's tools to the turn's snapshot under the combined limits.
fn install_routes(
    turn: &mut TurnClients,
    routes: Vec<(String, Route, Value)>,
) -> Result<(), String> {
    for (name, route, definition) in routes {
        if turn.snapshot.routes.contains_key(&name)
            || turn
                .snapshot
                .definitions
                .iter()
                .any(|d| d["function"]["name"] == name)
            || turn.snapshot.definitions.len() >= MAX_TOOLS
        {
            return Err("MCP tool name collision or combined tool limit exceeded".into());
        }
        if !catalogue_fits(&turn.snapshot.definitions, &definition, MAX_CATALOGUE) {
            return Err("Combined native MCP catalogue byte limit exceeded".into());
        }
        turn.snapshot.routes.insert(name, route);
        turn.snapshot.definitions.push(definition);
    }
    Ok(())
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
