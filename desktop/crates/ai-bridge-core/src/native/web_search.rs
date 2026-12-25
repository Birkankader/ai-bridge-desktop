//! Where `web_search` sends its query, how it reads the result pages and how it ranks what it read,
//! with the optional keys each service needs.
//!
//! The choice is global and lives in `native-web-search.json`; it is never read from a project. A
//! missing file means Automatic with the built-in page reader and the local ranker, so search works
//! on a clean install without a key. A file that cannot be read or names anything this version does
//! not know means off and one notice, never a guess, and it is not rewritten until the user chooses.
//!
//! Automatic asks the services that answer without a key ([`FREE`]) one after another until one has
//! results. Each of them limits what one address may ask, so one that failed is asked last for a
//! while ([`Resting`]). A provider the user picked is the only one asked, with the fallback they
//! picked; only Serper with no key, which can do nothing by itself, leaves its place to the free ones.
//!
//! The file holds `provider` (`auto`, `serper`, `exa`, `parallel`, `tinyfish`, `firecrawl`,
//! `tavily`, `searxng` or `off`), an optional `fallback` provider tried when the first one fails or
//! finds nothing, `scraper` (`builtin`, `firecrawl`, `tavily`, `serper` or `off`; absent means
//! `builtin`), `reranker` (`local`, `jina`, `cohere` or `off`; absent means `local`) and
//! `searxngUrl`, the user's own SearXNG address. An older file with only `provider` reads exactly
//! as it did.
//!
//! A key belongs to one service. It is written to the host's secret store when there is one, under
//! `ai-bridge/web-search/<service>`, and otherwise to the `keys` object of the same file (mode 0600
//! on Unix). Neither the public view nor the tool approval ever carries a key itself.

use crate::credential_store::{check_blob, CredentialStore, CredentialStoreKind};
use crate::Paths;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A closed list. The one user-supplied address is SearXNG's, which is the user's own instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Provider {
    Serper,
    Exa,
    Parallel,
    Tinyfish,
    Firecrawl,
    Tavily,
    Searxng,
}

/// The services that answer a search without a key, in the order Automatic asks them: the quick
/// ones first.
pub const FREE: [Provider; 5] = [
    Provider::Parallel,
    Provider::Exa,
    Provider::Tinyfish,
    Provider::Firecrawl,
    Provider::Tavily,
];

/// What the file and the settings view call Automatic.
const AUTO: &str = "auto";

impl Provider {
    pub const ALL: [Provider; 7] = [
        Self::Serper,
        Self::Exa,
        Self::Parallel,
        Self::Tinyfish,
        Self::Firecrawl,
        Self::Tavily,
        Self::Searxng,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Serper => "serper",
            Self::Exa => "exa",
            Self::Parallel => "parallel",
            Self::Tinyfish => "tinyfish",
            Self::Firecrawl => "firecrawl",
            Self::Tavily => "tavily",
            Self::Searxng => "searxng",
        }
    }

    /// The name the approval card says; a brand name is not translated.
    pub fn name(self) -> &'static str {
        match self {
            Self::Serper => "Serper",
            Self::Exa => "Exa",
            Self::Parallel => "Parallel",
            Self::Tinyfish => "TinyFish",
            Self::Firecrawl => "Firecrawl",
            Self::Tavily => "Tavily",
            Self::Searxng => "SearXNG",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.id() == value)
    }

    pub fn service(self) -> Service {
        match self {
            Self::Serper => Service::Serper,
            Self::Exa => Service::Exa,
            Self::Parallel => Service::Parallel,
            Self::Tinyfish => Service::Tinyfish,
            Self::Firecrawl => Service::Firecrawl,
            Self::Tavily => Service::Tavily,
            Self::Searxng => Service::Searxng,
        }
    }
}

/// How the result pages are read. `Builtin` fetches each page directly from this computer with the
/// same checks as `web_fetch`; the others send the page address to that service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scraper {
    Builtin,
    Firecrawl,
    Tavily,
    Serper,
    Off,
}

impl Scraper {
    pub const ALL: [Scraper; 5] = [
        Self::Builtin,
        Self::Firecrawl,
        Self::Tavily,
        Self::Serper,
        Self::Off,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Firecrawl => "firecrawl",
            Self::Tavily => "tavily",
            Self::Serper => "serper",
            Self::Off => "off",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scraper| scraper.id() == value)
    }

    /// The service whose key this reader needs; the built-in reader and off need none.
    pub fn service(self) -> Option<Service> {
        match self {
            Self::Firecrawl => Some(Service::Firecrawl),
            Self::Tavily => Some(Service::Tavily),
            Self::Serper => Some(Service::Serper),
            Self::Builtin | Self::Off => None,
        }
    }
}

/// How the read pages are cut down to the passages that answer the query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reranker {
    Local,
    Jina,
    Cohere,
    Off,
}

impl Reranker {
    pub const ALL: [Reranker; 4] = [Self::Local, Self::Jina, Self::Cohere, Self::Off];

    pub fn id(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Jina => "jina",
            Self::Cohere => "cohere",
            Self::Off => "off",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|reranker| reranker.id() == value)
    }

    pub fn service(self) -> Option<Service> {
        match self {
            Self::Jina => Some(Service::Jina),
            Self::Cohere => Some(Service::Cohere),
            Self::Local | Self::Off => None,
        }
    }
}

/// Everything that can hold a key. One key per service, whichever role uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Service {
    Serper,
    Exa,
    Parallel,
    Tinyfish,
    Tavily,
    Searxng,
    Firecrawl,
    Jina,
    Cohere,
}

impl Service {
    pub const ALL: [Service; 9] = [
        Self::Serper,
        Self::Exa,
        Self::Parallel,
        Self::Tinyfish,
        Self::Tavily,
        Self::Searxng,
        Self::Firecrawl,
        Self::Jina,
        Self::Cohere,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Serper => "serper",
            Self::Exa => "exa",
            Self::Parallel => "parallel",
            Self::Tinyfish => "tinyfish",
            Self::Tavily => "tavily",
            Self::Searxng => "searxng",
            Self::Firecrawl => "firecrawl",
            Self::Jina => "jina",
            Self::Cohere => "cohere",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Serper => "Serper",
            Self::Exa => "Exa",
            Self::Parallel => "Parallel",
            Self::Tinyfish => "TinyFish",
            Self::Tavily => "Tavily",
            Self::Searxng => "SearXNG",
            Self::Firecrawl => "Firecrawl",
            Self::Jina => "Jina",
            Self::Cohere => "Cohere",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|service| service.id() == value)
    }
}

/// The fixed endpoints. The tool takes them from its context so a test can point them at a local
/// listener; production always uses the literal https addresses below.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub exa_mcp: String,
    pub exa_search: String,
    pub parallel_mcp: String,
    pub tinyfish_mcp: String,
    pub tinyfish_search: String,
    pub firecrawl_mcp: String,
    pub tavily_search: String,
    pub tavily_extract: String,
    pub serper_search: String,
    pub serper_news: String,
    pub serper_scrape: String,
    pub firecrawl_scrape: String,
    pub jina_rerank: String,
    pub cohere_rerank: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            exa_mcp: "https://mcp.exa.ai/mcp".into(),
            exa_search: "https://api.exa.ai/search".into(),
            parallel_mcp: "https://search.parallel.ai/mcp".into(),
            tinyfish_mcp: "https://agent.tinyfish.ai/mcp".into(),
            tinyfish_search: "https://api.search.tinyfish.ai/".into(),
            firecrawl_mcp: "https://mcp.firecrawl.dev/v2/mcp".into(),
            tavily_search: "https://api.tavily.com/search".into(),
            tavily_extract: "https://api.tavily.com/extract".into(),
            serper_search: "https://google.serper.dev/search".into(),
            serper_news: "https://google.serper.dev/news".into(),
            serper_scrape: "https://scrape.serper.dev".into(),
            firecrawl_scrape: "https://api.firecrawl.dev/v2/scrape".into(),
            jina_rerank: "https://api.jina.ai/v1/rerank".into(),
            cohere_rerank: "https://api.cohere.com/v2/rerank".into(),
        }
    }
}

/// The free services that failed a moment ago, for as long as the app runs. A service that has
/// reached its limit, or that this network cannot reach, is asked after the others for a while, so
/// it does not hold up every search; it is still asked when nothing else answered.
#[derive(Debug, Default)]
pub struct Resting(Mutex<BTreeMap<Provider, Instant>>);

impl Resting {
    const TIME: Duration = Duration::from_secs(15 * 60);

    pub fn failed(&self, provider: Provider) {
        lock(&self.0).insert(provider, Instant::now());
    }

    pub fn answered(&self, provider: Provider) {
        lock(&self.0).remove(&provider);
    }

    /// The same providers in the same order, with the resting ones after the rest.
    pub fn last(&self, mut providers: Vec<Provider>) -> Vec<Provider> {
        let resting = lock(&self.0);
        providers.sort_by_key(|provider| {
            resting
                .get(provider)
                .is_some_and(|since| since.elapsed() < Self::TIME)
        });
        providers
    }
}

/// Everything one tool call uses: the providers in order, the page reader, the ranker, the keys of
/// exactly those services and where each request goes.
#[derive(Clone, Debug)]
pub struct Search {
    /// The provider the user picked; none is Automatic.
    pub provider: Option<Provider>,
    pub fallback: Option<Provider>,
    pub scraper: Scraper,
    pub reranker: Reranker,
    pub searxng_url: Option<String>,
    pub keys: BTreeMap<Service, String>,
    pub endpoints: Endpoints,
    pub resting: Arc<Resting>,
}

impl Search {
    pub fn key(&self, service: Service) -> Option<&str> {
        self.keys.get(&service).map(String::as_str)
    }

    /// Why a provider cannot run with the current settings, if it cannot. Serper has no keyless
    /// mode and SearXNG has no address of its own.
    pub fn unusable(&self, provider: Provider) -> Option<String> {
        match provider {
            Provider::Serper if self.key(Service::Serper).is_none() => Some(
                "Serper needs an API key in Settings › Tools & MCP servers › Web search.".into(),
            ),
            Provider::Searxng if self.searxng_url.is_none() => Some(
                "SearXNG needs its address in Settings › Tools & MCP servers › Web search.".into(),
            ),
            _ => None,
        }
    }

    /// Whether the free services do this search: on Automatic, and in the place of Serper when it
    /// has no key and no fallback of the user's can run, which would otherwise be no search at all.
    pub fn free(&self) -> bool {
        match self.provider {
            None => true,
            Some(Provider::Serper) => {
                self.unusable(Provider::Serper).is_some()
                    && self
                        .fallback
                        .is_none_or(|fallback| self.unusable(fallback).is_some())
            }
            Some(_) => false,
        }
    }

    /// Whether the user's choice is one free service without a key and nothing after it: its limit
    /// then ends every search, which Automatic would not.
    pub fn limited_to_one_free_service(&self) -> bool {
        self.providers().len() == 1
            && self.provider.is_some_and(|provider| {
                FREE.contains(&provider) && self.key(provider.service()).is_none()
            })
    }

    /// The providers this call may use, in order: the chosen one or the free ones, then the
    /// fallback.
    pub fn providers(&self) -> Vec<Provider> {
        let mut providers = if self.free() {
            FREE.to_vec()
        } else {
            self.provider.into_iter().collect()
        };
        providers.extend(
            self.fallback
                .filter(|fallback| !providers.contains(fallback)),
        );
        providers.retain(|provider| self.unusable(*provider).is_none());
        providers
    }

    /// The same providers in the order a search asks them now: a free one that failed a moment ago
    /// comes last.
    pub fn in_turn(&self) -> Vec<Provider> {
        let providers = self.providers();
        if self.free() {
            self.resting.last(providers)
        } else {
            providers
        }
    }

    /// The page reader that actually runs: a service without its key reads nothing remotely, so the
    /// built-in reader takes its place.
    pub fn effective_scraper(&self) -> Scraper {
        match self.scraper.service() {
            Some(service) if self.key(service).is_none() => Scraper::Builtin,
            _ => self.scraper,
        }
    }

    /// The ranker that actually runs: a service without its key falls back to the local ranker.
    pub fn effective_reranker(&self) -> Reranker {
        match self.reranker.service() {
            Some(service) if self.key(service).is_none() => Reranker::Local,
            _ => self.reranker,
        }
    }

    /// The services this call may contact besides the result pages, in the order they are used,
    /// each with whether a key goes with it. This is what the approval card names.
    pub fn services(&self) -> Vec<(Service, bool)> {
        let mut services: Vec<Service> = self
            .providers()
            .into_iter()
            .map(Provider::service)
            .collect();
        services.extend(self.effective_scraper().service());
        services.extend(self.effective_reranker().service());
        let mut seen = Vec::new();
        services.retain(|service| {
            let fresh = !seen.contains(service);
            seen.push(*service);
            fresh
        });
        services
            .into_iter()
            .map(|service| (service, self.key(service).is_some()))
            .collect()
    }

    /// What a "for this chat" approval covers: the providers in order, the reader and the ranker,
    /// and which of them send a key. Any change is a new approval.
    pub fn grant_key(&self) -> String {
        let providers = self
            .providers()
            .iter()
            .map(|provider| provider.id())
            .collect::<Vec<_>>()
            .join(">");
        let keys = self
            .services()
            .iter()
            .filter(|(_, keyed)| *keyed)
            .map(|(service, _)| service.id())
            .collect::<Vec<_>>()
            .join(",");
        let searxng = if self.providers().contains(&Provider::Searxng) {
            self.searxng_url.as_deref().unwrap_or("")
        } else {
            ""
        };
        format!(
            "{providers}|{}|{}|{keys}|{searxng}",
            self.effective_scraper().id(),
            self.effective_reranker().id()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Off,
    Auto,
    On(Provider),
}

impl Choice {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            AUTO => Some(Self::Auto),
            other => Provider::parse(other).map(Self::On),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => AUTO,
            Self::On(provider) => provider.id(),
        }
    }
}

/// The settings as the file states them, after every value was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Settings {
    choice: Choice,
    fallback: Option<Provider>,
    scraper: Scraper,
    reranker: Reranker,
    searxng_url: Option<String>,
}

const NOTICE: &str = "native-web-search.json is unreadable or names an unknown provider. Web search is off until you choose a provider.";
const FILE_NAME: &str = "native-web-search.json";
/// The secret-store target of one service's key: app-owned, never a path.
const CREDENTIAL_PREFIX: &str = "ai-bridge/web-search/";
const MAX_URL: usize = 2048;

/// The user's SearXNG address as the file keeps it: http(s), a host, no user name or password, no
/// query or fragment. A private or local address is allowed; it is the user's own instance.
pub fn searxng_url(raw: &str) -> Option<String> {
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
    Some(url.to_string())
}

pub struct WebSearch {
    path: PathBuf,
    store: Mutex<Option<Arc<dyn CredentialStore>>>,
    /// One writer at a time, so two settings actions cannot interleave their read and write.
    gate: Mutex<()>,
    /// Shared by every search of this process.
    resting: Arc<Resting>,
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
            resting: Arc::default(),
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

    fn target(service: Service) -> String {
        format!("{CREDENTIAL_PREFIX}{}", service.id())
    }

    /// The file as this version reads it. A missing file is the documented default; anything else
    /// that cannot be read is an error and never becomes a provider choice.
    fn read(&self) -> Result<Value, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| NOTICE.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(json!({"provider":AUTO}))
            }
            Err(_) => Err(NOTICE.to_string()),
        }
    }

    /// Every field checked: an unknown value anywhere means off with the notice, never a guess.
    fn settings(&self) -> Result<Settings, String> {
        parse_settings(&self.read()?)
    }

    fn choose(&self) -> Result<Choice, String> {
        self.settings().map(|settings| settings.choice)
    }

    /// The stored key of one service, when there is one.
    fn key(&self, service: Service) -> Result<Option<String>, String> {
        if self.store_has_secrets() {
            let store = self.store().ok_or("This host has no secret store")?;
            return store
                .get(&Self::target(service))
                .map(|key| key.filter(|key| !key.is_empty()));
        }
        let value = self.read()?;
        Ok(value["keys"][service.id()]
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

    /// The settings view: the choices, which services hold a key and where keys live. Never a key.
    pub fn view(&self) -> Value {
        let settings = self.settings();
        let notice = settings.as_ref().err().cloned();
        let settings = settings.unwrap_or(Settings {
            choice: Choice::Off,
            fallback: None,
            scraper: Scraper::Builtin,
            reranker: Reranker::Local,
            searxng_url: None,
        });
        let mut keys = Map::new();
        let mut readable = true;
        for service in Service::ALL {
            match self.key(service) {
                Ok(key) => {
                    keys.insert(service.id().into(), json!(key.is_some()));
                }
                Err(_) => {
                    readable = false;
                    keys.insert(service.id().into(), json!(false));
                }
            }
        }
        let has_key = match settings.choice {
            Choice::Off | Choice::Auto => false,
            Choice::On(provider) => keys[provider.service().id()] == true,
        };
        json!({
            "provider":settings.choice.id(),
            "fallback":settings.fallback.map(Provider::id),
            "scraper":settings.scraper.id(),
            "reranker":settings.reranker.id(),
            "searxngUrl":settings.searxng_url,
            "keys":keys,
            "hasKey":has_key,
            "keyLocation":if readable { self.location() } else { "unknown" },
            "notice":notice,
        })
    }

    /// What one tool call uses right now. `None` is off; a store that cannot be read leaves that
    /// service keyless instead of inventing a key.
    pub fn search(&self) -> Option<Search> {
        let settings = self.settings().ok()?;
        let provider = match settings.choice {
            Choice::Off => return None,
            Choice::Auto => None,
            Choice::On(provider) => Some(provider),
        };
        let fallback = settings
            .fallback
            .filter(|fallback| Some(*fallback) != provider);
        // Only the services the user's choices name are read from the store: these are the ones
        // whose key the settings page shows. A free service Automatic asks gets a key only when it
        // is also the page reader.
        let mut used: Vec<Service> = provider.map(Provider::service).into_iter().collect();
        used.extend(fallback.map(Provider::service));
        used.extend(settings.scraper.service());
        used.extend(settings.reranker.service());
        let keys = used
            .into_iter()
            .filter_map(|service| self.key(service).ok().flatten().map(|key| (service, key)))
            .collect();
        Some(Search {
            provider,
            fallback,
            scraper: settings.scraper,
            reranker: settings.reranker,
            searxng_url: settings.searxng_url,
            keys,
            endpoints: Endpoints::default(),
            resting: Arc::clone(&self.resting),
        })
    }

    /// Save the user's choices. Any of `provider`, `fallback`, `scraper`, `reranker` and
    /// `searxngUrl` may be given; the rest stay as they are. This is the only thing that rewrites
    /// a broken file, which then starts from off.
    pub fn update(&self, changes: &Value) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let changes = changes
            .as_object()
            .ok_or("The web search settings must be an object.")?;
        let mut settings = self.settings().unwrap_or(Settings {
            choice: Choice::Off,
            fallback: None,
            scraper: Scraper::Builtin,
            reranker: Reranker::Local,
            searxng_url: None,
        });
        if let Some(value) = changes.get("provider") {
            let value = value.as_str().ok_or("provider must be a string.")?;
            settings.choice = Choice::parse(value).ok_or("Unknown web search provider.")?;
        }
        if let Some(value) = changes.get("fallback") {
            settings.fallback = match value {
                Value::Null => None,
                Value::String(text) if text == "off" || text.is_empty() => None,
                Value::String(text) => {
                    Some(Provider::parse(text).ok_or("Unknown web search fallback provider.")?)
                }
                _ => return Err("fallback must be a string or null.".into()),
            };
        }
        if let Some(value) = changes.get("scraper") {
            settings.scraper = value
                .as_str()
                .and_then(Scraper::parse)
                .ok_or("Unknown web search page reader.")?;
        }
        if let Some(value) = changes.get("reranker") {
            settings.reranker = value
                .as_str()
                .and_then(Reranker::parse)
                .ok_or("Unknown web search ranker.")?;
        }
        if let Some(value) = changes.get("searxngUrl") {
            settings.searxng_url = match value {
                Value::Null => None,
                Value::String(text) if text.trim().is_empty() => None,
                Value::String(text) => Some(searxng_url(text).ok_or(
                    "The SearXNG address must be an http or https address with no user name, query or fragment.",
                )?),
                _ => return Err("searxngUrl must be a string or null.".into()),
            };
        }
        // A fallback that is asked already would only repeat the same request.
        settings.fallback = settings.fallback.filter(|fallback| match settings.choice {
            Choice::Off => true,
            Choice::Auto => !FREE.contains(fallback),
            Choice::On(provider) => *fallback != provider,
        });
        let mut body = json!({"provider":settings.choice.id()});
        if let Some(fallback) = settings.fallback {
            body["fallback"] = json!(fallback.id());
        }
        if settings.scraper != Scraper::Builtin {
            body["scraper"] = json!(settings.scraper.id());
        }
        if settings.reranker != Reranker::Local {
            body["reranker"] = json!(settings.reranker.id());
        }
        if let Some(url) = &settings.searxng_url {
            body["searxngUrl"] = json!(url);
        }
        // Keys an earlier host kept in the file stay where they are; this action changes choices.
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

    /// Save or clear one service's key; with no service named, the chosen provider's. A store
    /// failure is an error and never falls back to writing the key to the file.
    pub fn set_key(&self, service: Option<&str>, secret: Option<&str>) -> Result<Value, String> {
        let _guard = lock(&self.gate);
        let service = match service {
            Some(id) => Service::parse(id).ok_or("Unknown web search service.")?,
            None => {
                let Choice::On(provider) = self
                    .choose()
                    .map_err(|_| "Choose a web search provider before saving a key.".to_string())?
                else {
                    return Err("Choose a web search provider before saving a key.".into());
                };
                provider.service()
            }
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
                    store.set(&Self::target(service), secret)?;
                } else {
                    let mut body = self.writable();
                    if !body["keys"].is_object() {
                        body["keys"] = json!({});
                    }
                    body["keys"][service.id()] = json!(secret);
                    self.write(&body)?;
                }
            }
            None => {
                if self.store_has_secrets() {
                    let store = self.store().ok_or("This host has no secret store")?;
                    store.delete(&Self::target(service))?;
                } else {
                    let mut body = self.writable();
                    if let Some(keys) = body["keys"].as_object_mut() {
                        keys.remove(service.id());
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
            Ok(value) if value.is_object() && parse_settings(&value).is_ok() => value,
            Ok(value) if value.is_object() => {
                let mut fresh = json!({"provider":AUTO});
                if value["keys"].is_object() {
                    fresh["keys"] = value["keys"].clone();
                }
                fresh
            }
            _ => json!({"provider":AUTO}),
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

/// One file's choices. Absent optional fields take their documented defaults; a field that is
/// present with a value this version does not know is the notice.
fn parse_settings(value: &Value) -> Result<Settings, String> {
    let object = value.as_object().ok_or_else(|| NOTICE.to_string())?;
    let choice = object
        .get("provider")
        .and_then(Value::as_str)
        .and_then(Choice::parse)
        .ok_or_else(|| NOTICE.to_string())?;
    let fallback = match object.get("fallback") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text == "off" => None,
        Some(Value::String(text)) => Some(Provider::parse(text).ok_or_else(|| NOTICE.to_string())?),
        Some(_) => return Err(NOTICE.into()),
    };
    let scraper = match object.get("scraper") {
        None | Some(Value::Null) => Scraper::Builtin,
        Some(value) => value
            .as_str()
            .and_then(Scraper::parse)
            .ok_or_else(|| NOTICE.to_string())?,
    };
    let reranker = match object.get("reranker") {
        None | Some(Value::Null) => Reranker::Local,
        Some(value) => value
            .as_str()
            .and_then(Reranker::parse)
            .ok_or_else(|| NOTICE.to_string())?,
    };
    // An address that is not usable is simply no address: SearXNG then says it needs one.
    let searxng_url = object
        .get("searxngUrl")
        .and_then(Value::as_str)
        .and_then(searxng_url);
    Ok(Settings {
        choice,
        fallback,
        scraper,
        reranker,
        searxng_url,
    })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credential_store::FakeCredentialStore;

    fn update(search: &WebSearch, provider: &str) -> Value {
        search.update(&json!({"provider":provider})).unwrap()
    }

    #[test]
    fn a_missing_file_means_automatic_and_a_known_choice_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let search = WebSearch::at(&dir.path().join(FILE_NAME));
        assert_eq!(search.choose().unwrap(), Choice::Auto);
        assert_eq!(search.view()["provider"], "auto");
        let config = search.search().unwrap();
        assert_eq!(config.providers(), FREE);
        assert!(config.services().iter().all(|(_, keyed)| !keyed));
        assert_eq!(config.scraper, Scraper::Builtin);
        assert_eq!(config.reranker, Reranker::Local);
        assert_eq!(config.fallback, None);
        let view = update(&search, "tavily");
        assert_eq!(view["provider"], "tavily");
        assert_eq!(view["keyLocation"], "file_private");
        assert_eq!(view["scraper"], "builtin");
        assert_eq!(view["reranker"], "local");
        assert_eq!(search.search().unwrap().provider, Some(Provider::Tavily));
        update(&search, "auto");
        assert_eq!(search.search().unwrap().provider, None);
        update(&search, "off");
        assert_eq!(search.choose().unwrap(), Choice::Off);
        assert!(search.search().is_none());
    }

    #[test]
    fn an_older_file_with_only_a_provider_reads_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, r#"{"provider":"tavily","keys":{"tavily":"t"}}"#).unwrap();
        let config = WebSearch::at(&path).search().unwrap();
        assert_eq!(config.provider, Some(Provider::Tavily));
        assert_eq!(config.fallback, None);
        assert_eq!(config.scraper, Scraper::Builtin);
        assert_eq!(config.reranker, Reranker::Local);
        assert_eq!(config.key(Service::Tavily), Some("t"));
    }

    #[test]
    fn a_broken_or_unknown_file_is_off_with_a_notice_and_is_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        for body in [
            "not json",
            "{\"provider\":\"bing\"}",
            "{}",
            "[]",
            "{\"provider\":\"exa\",\"fallback\":\"bing\"}",
            "{\"provider\":\"exa\",\"scraper\":\"curl\"}",
            "{\"provider\":\"exa\",\"reranker\":\"magic\"}",
            "{\"provider\":\"exa\",\"fallback\":7}",
        ] {
            std::fs::write(&path, body).unwrap();
            let search = WebSearch::at(&path);
            assert_eq!(search.choose().unwrap_err(), NOTICE, "{body}");
            let view = search.view();
            assert_eq!(view["provider"], "off");
            assert_eq!(view["notice"], NOTICE);
            assert!(search.search().is_none());
            // Reading never rewrites: the user's file is exactly as it was.
            assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
        }
        // Only the explicit choice replaces it.
        update(&WebSearch::at(&path), "exa");
        assert_eq!(
            serde_json::from_str::<Value>(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            json!({"provider":"exa"})
        );
    }

    #[test]
    fn every_choice_round_trips_and_defaults_are_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let search = WebSearch::at(&path);
        let view = search
            .update(&json!({
                "provider":"serper",
                "fallback":"exa",
                "scraper":"firecrawl",
                "reranker":"jina",
                "searxngUrl":"http://127.0.0.1:8888/"
            }))
            .unwrap();
        assert_eq!(view["provider"], "serper");
        assert_eq!(view["fallback"], "exa");
        assert_eq!(view["scraper"], "firecrawl");
        assert_eq!(view["reranker"], "jina");
        assert_eq!(view["searxngUrl"], "http://127.0.0.1:8888/");
        // One field at a time leaves the others.
        search.update(&json!({"scraper":"builtin"})).unwrap();
        search.update(&json!({"reranker":"local"})).unwrap();
        search.update(&json!({"searxngUrl":null})).unwrap();
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(stored, json!({"provider":"serper","fallback":"exa"}));
        // A fallback equal to the provider is dropped.
        search.update(&json!({"provider":"exa"})).unwrap();
        assert_eq!(search.view()["fallback"], Value::Null);
        // So is one Automatic asks anyway; one it does not ask stays, after the free services.
        search
            .update(&json!({"provider":"auto","fallback":"tavily"}))
            .unwrap();
        assert_eq!(search.view()["fallback"], Value::Null);
        search.update(&json!({"fallback":"serper"})).unwrap();
        assert_eq!(search.view()["fallback"], "serper");
        search.set_key(Some("serper"), Some("s")).unwrap();
        let providers = search.search().unwrap().providers();
        assert_eq!(providers[..FREE.len()], FREE);
        assert_eq!(providers[FREE.len()..], [Provider::Serper]);
        // Unknown values are refused and change nothing.
        for bad in [
            json!({"provider":"bing"}),
            json!({"fallback":"bing"}),
            json!({"scraper":"curl"}),
            json!({"reranker":"magic"}),
            json!({"searxngUrl":"ftp://example.com"}),
            json!({"searxngUrl":"https://user:pass@example.com"}),
            json!({"searxngUrl":"https://example.com/search?q=x"}),
        ] {
            let before = std::fs::read_to_string(&path).unwrap();
            assert!(search.update(&bad).is_err(), "{bad}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        }
    }

    #[test]
    fn a_file_only_host_writes_the_key_under_keys_and_the_view_never_carries_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let search = WebSearch::at(&path);
        search.set_credential_store(Arc::new(FakeCredentialStore::new(
            CredentialStoreKind::File,
        )));
        update(&search, "exa");
        let view = search.set_key(None, Some("exa-secret")).unwrap();
        assert_eq!(view["hasKey"], json!(true));
        assert_eq!(view["keys"]["exa"], json!(true));
        assert!(!view.to_string().contains("exa-secret"));
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(stored["keys"]["exa"], "exa-secret");
        assert_eq!(
            search.search().unwrap().key(Service::Exa),
            Some("exa-secret")
        );
        // A named service gets its own key.
        let view = search
            .set_key(Some("firecrawl"), Some("fc-secret"))
            .unwrap();
        assert_eq!(view["keys"]["firecrawl"], json!(true));
        assert!(search.set_key(Some("bing"), Some("x")).is_err());
        // Clearing removes the key and leaves the choice.
        search.set_key(Some("firecrawl"), None).unwrap();
        let view = search.set_key(None, None).unwrap();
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
        update(&search, "tavily");
        let view = search.set_key(None, Some("tavily-secret")).unwrap();
        assert_eq!(view["hasKey"], json!(true));
        assert_eq!(view["keyLocation"], "windows_credential_manager");
        assert_eq!(
            store.stored("ai-bridge/web-search/tavily").as_deref(),
            Some("tavily-secret")
        );
        search
            .set_key(Some("serper"), Some("serper-secret"))
            .unwrap();
        assert_eq!(
            store.stored("ai-bridge/web-search/serper").as_deref(),
            Some("serper-secret")
        );
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("tavily-secret"));

        // A refusing store is an error, and the file keeps exactly what it had.
        let before = std::fs::read_to_string(&path).unwrap();
        store.fail("the store is closed");
        assert!(search.set_key(None, Some("second-secret")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(search.set_key(None, None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn one_key_never_reaches_another_service() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let search = WebSearch::at(&path);
        update(&search, "exa");
        search.set_key(None, Some("exa-secret")).unwrap();
        update(&search, "tavily");
        assert_eq!(search.view()["hasKey"], json!(false));
        let config = search.search().unwrap();
        assert!(config.key(Service::Tavily).is_none());
        // A key of a service this call does not use is not even read.
        assert!(config.key(Service::Exa).is_none());
    }

    #[test]
    fn the_free_services_get_no_stored_key_unless_the_settings_name_them() {
        let dir = tempfile::tempdir().unwrap();
        let search = WebSearch::at(&dir.path().join(FILE_NAME));
        for provider in FREE {
            search
                .set_key(Some(provider.id()), Some("stored-secret"))
                .unwrap();
        }
        // On Automatic, and when the free services stand in for Serper, the page shows no key.
        for choice in ["auto", "serper"] {
            update(&search, choice);
            let config = search.search().unwrap();
            assert!(config.free());
            assert_eq!(config.services(), FREE.map(|free| (free.service(), false)));
        }
        // The page reader is one of them: its key is on the page, and goes along.
        update(&search, "auto");
        search.update(&json!({"scraper":"firecrawl"})).unwrap();
        let config = search.search().unwrap();
        assert_eq!(config.effective_scraper(), Scraper::Firecrawl);
        assert_eq!(
            config.keys.keys().collect::<Vec<_>>(),
            [&Service::Firecrawl]
        );
    }

    #[test]
    fn providers_readers_and_rankers_need_what_they_need() {
        let base = Search {
            provider: Some(Provider::Serper),
            fallback: Some(Provider::Exa),
            scraper: Scraper::Firecrawl,
            reranker: Reranker::Cohere,
            searxng_url: None,
            keys: BTreeMap::new(),
            endpoints: Endpoints::default(),
            resting: Arc::default(),
        };
        // Serper without a key is skipped; Exa runs keyless; the reader and ranker fall back.
        assert_eq!(base.providers(), vec![Provider::Exa]);
        assert_eq!(base.effective_scraper(), Scraper::Builtin);
        assert_eq!(base.effective_reranker(), Reranker::Local);
        assert_eq!(base.services(), vec![(Service::Exa, false)]);
        assert_eq!(base.grant_key(), "exa|builtin|local||");

        let mut keyed = base.clone();
        keyed.keys.insert(Service::Serper, "s".into());
        keyed.keys.insert(Service::Firecrawl, "f".into());
        keyed.keys.insert(Service::Cohere, "c".into());
        assert_eq!(keyed.providers(), vec![Provider::Serper, Provider::Exa]);
        assert_eq!(keyed.effective_scraper(), Scraper::Firecrawl);
        assert_eq!(keyed.effective_reranker(), Reranker::Cohere);
        assert_eq!(
            keyed.services(),
            vec![
                (Service::Serper, true),
                (Service::Exa, false),
                (Service::Firecrawl, true),
                (Service::Cohere, true)
            ]
        );
        assert_eq!(
            keyed.grant_key(),
            "serper>exa|firecrawl|cohere|serper,firecrawl,cohere|"
        );

        // SearXNG needs its address, and the address is part of the grant.
        let mut searx = base.clone();
        searx.provider = Some(Provider::Searxng);
        searx.fallback = None;
        assert!(searx.providers().is_empty());
        searx.searxng_url = Some("http://127.0.0.1:8888/".into());
        assert_eq!(searx.providers(), vec![Provider::Searxng]);
        assert!(searx.grant_key().ends_with("|http://127.0.0.1:8888/"));
    }

    #[test]
    fn serper_without_a_key_leaves_its_place_to_the_free_services() {
        let dir = tempfile::tempdir().unwrap();
        let search = WebSearch::at(&dir.path().join(FILE_NAME));
        update(&search, "serper");
        let config = search.search().unwrap();
        assert!(config.free());
        assert_eq!(config.providers(), FREE);
        assert_eq!(
            config.grant_key(),
            "parallel>exa>tinyfish>firecrawl>tavily|builtin|local||"
        );
        // With its key, only Serper is asked.
        search.set_key(Some("serper"), Some("s")).unwrap();
        let config = search.search().unwrap();
        assert!(!config.free());
        assert_eq!(config.providers(), [Provider::Serper]);
        // A free service the user picked is the only one asked too, key or no key.
        for provider in FREE {
            update(&search, provider.id());
            assert_eq!(search.search().unwrap().providers(), [provider]);
        }
    }

    #[test]
    fn a_free_service_that_failed_is_asked_last_until_it_answers() {
        let resting = Resting::default();
        assert_eq!(resting.last(FREE.to_vec()), FREE);
        resting.failed(Provider::Parallel);
        assert_eq!(
            resting.last(FREE.to_vec()),
            [
                Provider::Exa,
                Provider::Tinyfish,
                Provider::Firecrawl,
                Provider::Tavily,
                Provider::Parallel
            ]
        );
        resting.answered(Provider::Parallel);
        assert_eq!(resting.last(FREE.to_vec()), FREE);
        // The settings hand every search the same memory.
        let dir = tempfile::tempdir().unwrap();
        let search = WebSearch::at(&dir.path().join(FILE_NAME));
        let first = search.search().unwrap();
        assert_eq!(first.in_turn(), FREE);
        first.resting.failed(Provider::Parallel);
        let next = search.search().unwrap();
        assert_eq!(next.in_turn().last(), Some(&Provider::Parallel));
        // The approval stays the same: these are the same services, asked in another order.
        assert_eq!(next.grant_key(), first.grant_key());
        // A fallback is asked before it: it may well answer, and the other failed a moment ago.
        search
            .update(&json!({"fallback":"searxng","searxngUrl":"https://search.example.com/"}))
            .unwrap();
        assert_eq!(
            search.search().unwrap().in_turn(),
            [
                Provider::Exa,
                Provider::Tinyfish,
                Provider::Firecrawl,
                Provider::Tavily,
                Provider::Searxng,
                Provider::Parallel
            ]
        );
        // A provider the user picked is asked first, however it did a moment ago.
        update(&search, "parallel");
        search.update(&json!({"fallback":"exa"})).unwrap();
        assert_eq!(
            search.search().unwrap().in_turn(),
            [Provider::Parallel, Provider::Exa]
        );
    }

    #[test]
    fn a_searxng_address_is_http_with_a_host_and_nothing_secret() {
        assert_eq!(
            searxng_url(" https://search.example.com ").as_deref(),
            Some("https://search.example.com/")
        );
        assert_eq!(
            searxng_url("http://localhost:8080/searx").as_deref(),
            Some("http://localhost:8080/searx")
        );
        for bad in [
            "",
            "search.example.com",
            "file:///etc/passwd",
            "https://a:b@example.com",
            "https://example.com/?format=json",
            "https://example.com/#x",
        ] {
            assert!(searxng_url(bad).is_none(), "{bad}");
        }
    }
}
