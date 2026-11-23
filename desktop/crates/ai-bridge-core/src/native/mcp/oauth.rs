//! OAuth 2.1 authorization-code + PKCE for HTTP/SSE MCP servers. Never reads Claude credentials.
//!
//! On Windows the tokens and the client secret live in Credential Manager and the file holds only
//! where to find them. A login an older release left in the file keeps working and moves at the next
//! save. Elsewhere there is no store this app can reach, so they stay in the file (mode 0600 on Unix).
use super::config::{Resolved, Server};
use super::lock;
use crate::{
    credential_store::{CredentialStore, CredentialStoreKind, MAX_CREDENTIAL_BLOB},
    Paths,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_BODY: usize = 256 * 1024;
const CREDENTIAL_PREFIX: &str = "ai-bridge/native-mcp-oauth/";
const B64: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::URL_SAFE_NO_PAD;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    pub revision: String,
    pub resource: String,
    pub authorization_server: String,
    pub token_endpoint: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    /// Empty in the file while `secrets` says where the token is.
    #[serde(default)]
    pub access_token: String,
    pub token_type: String,
    pub expires_at: Option<i64>,
    pub refresh_token: Option<String>,
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secrets: Option<SecretParts>,
}
/// Where one token's secrets are in the credential store. A token is usually longer than one
/// credential may be, so it takes several, and every save writes a new set before it drops the old.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct SecretParts {
    generation: String,
    parts: usize,
}
impl SecretParts {
    fn name(&self, prefix: &str, server: &str, part: usize) -> String {
        format!("{prefix}{server}/{}/{part}", self.generation)
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    version: u8,
    servers: BTreeMap<String, Token>,
}
pub struct Start {
    pub url: String,
    pub cancel: Arc<AtomicBool>,
    pub result: tokio::sync::oneshot::Receiver<Result<(), String>>,
}
/// What the store says about one login.
pub(crate) enum Lookup {
    Missing,
    /// The record is there and the credential store cannot give its secrets right now.
    Unavailable,
    Found(Box<Token>),
}
/// How a refresh ended, when the authorization server answered at all.
pub(crate) enum Refreshed {
    Token(Box<Token>),
    /// Only signing in again helps.
    Refused,
}
#[derive(Clone)]
pub struct OAuth {
    path: PathBuf,
    /// Where this store's secrets are named in the credential store.
    prefix: &'static str,
    credential_store: Arc<Mutex<Option<Arc<dyn CredentialStore>>>>,
    /// One read-change-write of the file at a time, so a refresh cannot lose another server's login.
    gate: Arc<Mutex<()>>,
}
/// Cuts `text` into pieces of at most `limit` bytes, never inside a character: a store hands back
/// each piece as text.
fn split_at_chars(text: &str, limit: usize) -> Vec<&str> {
    let mut pieces = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(limit);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (piece, tail) = rest.split_at(end);
        pieces.push(piece);
        rest = tail;
    }
    pieces
}
fn delete_parts(store: &dyn CredentialStore, prefix: &str, server: &str, secrets: &SecretParts) {
    for part in 0..secrets.parts {
        let _ = store.delete(&secrets.name(prefix, server, part));
    }
}
fn random_b64(bytes: usize) -> String {
    let mut buffer = Vec::with_capacity(bytes);
    while buffer.len() < bytes {
        buffer.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    B64.encode(&buffer[..bytes])
}
fn pkce(verifier: &str) -> String {
    B64.encode(Sha256::digest(verifier.as_bytes()))
}
pub(crate) fn client() -> Result<reqwest::Client, String> {
    // reqwest's `rustls-no-provider` leaves the crypto to the process, and a sign-in can be the first.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "Could not initialize the OAuth transport.".to_string())
}
pub(crate) fn safe_url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| "OAuth metadata contains an invalid URL".to_string())?;
    let loopback = url
        .host_str()
        .is_some_and(|host| matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]"));
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return Err("OAuth endpoints must use HTTPS (loopback HTTP is allowed)".into());
    }
    Ok(url)
}
async fn bounded_body(response: reqwest::Response) -> Result<Vec<u8>, String> {
    let mut response = response;
    let mut body = Vec::new();
    while body.len() < MAX_BODY {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| "OAuth endpoint response could not be read".to_string())?;
        let Some(chunk) = chunk else {
            break;
        };
        let take = chunk.len().min(MAX_BODY - body.len());
        body.extend_from_slice(&chunk[..take]);
    }
    if body.len() >= MAX_BODY {
        return Err("OAuth endpoint response exceeded its limit".into());
    }
    Ok(body)
}
async fn get_json(http: &reqwest::Client, url: &Url) -> Result<serde_json::Value, String> {
    let response = http
        .get(url.clone())
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| "OAuth metadata request failed".to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "OAuth metadata endpoint returned HTTP {}",
            response.status().as_u16()
        ));
    }
    let body = bounded_body(response).await?;
    serde_json::from_slice(&body).map_err(|_| "OAuth metadata is not JSON".into())
}
async fn post_form(
    http: &reqwest::Client,
    url: &Url,
    pairs: &[(String, String)],
) -> Result<serde_json::Value, String> {
    let (status, value) = post_form_answer(http, url, pairs).await?;
    if !(200..300).contains(&status) {
        return Err(format!("OAuth token endpoint returned HTTP {status}"));
    }
    value.ok_or_else(|| "OAuth token response is not JSON".to_string())
}
/// The status and, when it is JSON, the body: a device flow's polling is told what to do in a refusal.
pub(crate) async fn post_form_answer(
    http: &reqwest::Client,
    url: &Url,
    pairs: &[(String, String)],
) -> Result<(u16, Option<serde_json::Value>), String> {
    let body = pairs
        .iter()
        .fold(
            url::form_urlencoded::Serializer::new(String::new()),
            |mut serializer, (key, value)| {
                serializer.append_pair(key, value);
                serializer
            },
        )
        .finish();
    let response = http
        .post(url.clone())
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|_| "OAuth token endpoint request failed".to_string())?;
    let status = response.status().as_u16();
    let body = match bounded_body(response).await {
        Ok(body) => body,
        Err(_) if !(200..300).contains(&status) => vec![],
        Err(error) => return Err(error),
    };
    Ok((status, serde_json::from_slice(&body).ok()))
}
pub(crate) type TokenFields = (String, String, Option<i64>, Option<String>, Option<String>);
pub(crate) fn token_from(value: &serde_json::Value) -> Result<TokenFields, String> {
    let access = value["access_token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .ok_or("OAuth token response has no access_token")?;
    let kind = value["token_type"].as_str().unwrap_or("Bearer");
    let expires = value["expires_in"]
        .as_u64()
        .map(|seconds| (crate::time::now_millis() / 1000).saturating_add(seconds as i64));
    let refresh = value["refresh_token"].as_str().map(str::to_owned);
    let scope = value["scope"].as_str().map(str::to_owned);
    Ok((access.into(), kind.into(), expires, refresh, scope))
}
fn metadata_candidates(issuer: &Url) -> Vec<Url> {
    let mut out = vec![];
    if let Ok(url) = Url::parse(&format!(
        "{}/.well-known/oauth-authorization-server",
        issuer.origin().ascii_serialization()
    )) {
        out.push(url);
    }
    if issuer.path() != "/" && !issuer.path().is_empty() {
        if let Ok(url) = Url::parse(&format!(
            "{}/.well-known/oauth-authorization-server{}",
            issuer.origin().ascii_serialization(),
            issuer.path()
        )) {
            out.push(url);
        }
        if let Ok(url) = issuer.join("/.well-known/oauth-authorization-server") {
            out.push(url);
        }
    }
    out
}
fn resource_metadata(header: &str) -> Option<String> {
    let start = header.find("resource_metadata=")? + "resource_metadata=".len();
    let rest = &header[start..];
    let rest = rest.strip_prefix('"')?;
    Some(rest.split('"').next()?.to_owned())
}
/// Whether the protected-resource metadata is for this MCP server (RFC 9728 §3.3): `resource` has
/// the server's scheme, host and port, and its path is the server's path or a folder above it, as
/// the MCP SDKs accept (`https://mcp.example` covers `https://mcp.example/mcp`). One trailing `/`
/// is not a difference.
fn resource_matches(metadata: &serde_json::Value, server: &Url) -> bool {
    let Some(resource) = metadata["resource"]
        .as_str()
        .and_then(|resource| Url::parse(resource).ok())
    else {
        return false;
    };
    let path = resource.path().trim_end_matches('/');
    let server_path = server.path().trim_end_matches('/');
    resource.scheme() == server.scheme()
        && resource.host_str() == server.host_str()
        && resource.port_or_known_default() == server.port_or_known_default()
        && (server_path == path
            || server_path
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('/')))
}
/// Whether the authorization-server metadata names the issuer it was looked up from (RFC 8414
/// §3.3), compared the same way.
fn issuer_matches(metadata: &serde_json::Value, issuer: &Url) -> bool {
    metadata["issuer"]
        .as_str()
        .and_then(|named| Url::parse(named).ok())
        .is_some_and(|named| same_url(&named, issuer))
}
/// Two URLs of the same document: scheme, host, port and query alike, and the path with one trailing
/// `/` ignored.
fn same_url(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
        && a.path().trim_end_matches('/') == b.path().trim_end_matches('/')
        && a.query() == b.query()
}
/// Asks for a new access token. `Err` says nothing about the login: a network that is down, a server
/// having a bad moment or an answer that makes no sense.
pub(crate) async fn refresh(token: &Token, send_resource: bool) -> Result<Refreshed, String> {
    let Some(refresh) = token.refresh_token.clone() else {
        return Ok(Refreshed::Refused);
    };
    let http = client()?;
    let mut pairs = vec![
        ("grant_type".to_string(), "refresh_token".to_string()),
        ("refresh_token".to_string(), refresh.clone()),
        ("client_id".to_string(), token.client_id.clone()),
    ];
    if send_resource {
        pairs.push(("resource".to_string(), token.resource.clone()));
    }
    if let Some(secret) = &token.client_secret {
        pairs.push(("client_secret".to_string(), secret.clone()));
    }
    let value = match post_form(&http, &safe_url(&token.token_endpoint)?, &pairs).await {
        Ok(value) => value,
        // The authorization server refused this login: only signing in again helps.
        Err(error) if error.ends_with("HTTP 400") || error.ends_with("HTTP 401") => {
            return Ok(Refreshed::Refused);
        }
        Err(error) => return Err(error),
    };
    let (access, kind, expires, next_refresh, scope) = token_from(&value)?;
    Ok(Refreshed::Token(Box::new(Token {
        access_token: access,
        token_type: kind,
        expires_at: expires,
        refresh_token: next_refresh.or(Some(refresh)),
        scope,
        ..token.clone()
    })))
}
/// A listener for the authorization server's redirect, and the address it answers on.
pub(crate) async fn bind_callback() -> Result<(TcpListener, String), String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| "OAuth callback listener could not be bound".to_string())?;
    let port = listener
        .local_addr()
        .map_err(|_| "OAuth callback listener is unavailable")?
        .port();
    Ok((listener, format!("http://127.0.0.1:{port}/callback")))
}
/// The page to open for an authorization-code flow with PKCE (S256), its verifier and its state.
pub(crate) fn authorization_url(
    endpoint: &Url,
    client_id: &str,
    redirect_uri: &str,
    scope: Option<&str>,
    resource: Option<&str>,
) -> (Url, String, String) {
    let verifier = random_b64(32);
    let state = random_b64(16);
    let mut authorize = endpoint.clone();
    {
        let mut query = authorize.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("code_challenge", &pkce(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        if let Some(scope) = scope {
            query.append_pair("scope", scope);
        }
        if let Some(resource) = resource {
            query.append_pair("resource", resource);
        }
    }
    (authorize, verifier, state)
}
impl Token {
    /// A new login of a public client, as a token endpoint answered it.
    pub(crate) fn signed_in(
        revision: String,
        resource: String,
        authorization_server: String,
        token_endpoint: String,
        client_id: String,
        fields: TokenFields,
    ) -> Self {
        Self {
            revision,
            resource,
            authorization_server,
            token_endpoint,
            client_id,
            client_secret: None,
            access_token: fields.0,
            token_type: fields.1,
            expires_at: fields.2,
            refresh_token: fields.3,
            scope: fields.4,
            secrets: None,
        }
    }
}
impl OAuth {
    pub fn new(paths: &Paths) -> Self {
        Self::at(
            paths.data_dir().join("native-mcp-oauth.json"),
            CREDENTIAL_PREFIX,
        )
    }
    pub(crate) fn at(path: PathBuf, prefix: &'static str) -> Self {
        Self {
            path,
            prefix,
            credential_store: Arc::new(Mutex::new(None)),
            gate: Arc::new(Mutex::new(())),
        }
    }
    /// The host decides where a secret can live; the core never guesses a platform.
    pub fn set_credential_store(&self, store: Arc<dyn CredentialStore>) {
        *lock(&self.credential_store) = Some(store);
    }
    /// Only a real store is used: a host without one keeps the secrets in the file.
    fn secret_store(&self) -> Option<Arc<dyn CredentialStore>> {
        lock(&self.credential_store)
            .clone()
            .filter(|store| store.kind() == CredentialStoreKind::WindowsCredentialManager)
    }
    fn read(&self) -> Store {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|store: &Store| store.version == 1)
            .unwrap_or_default()
    }
    /// Moves the secrets of one token to the store and blanks them in the token. Each part is read
    /// back before the file stops holding them. On failure what this call wrote is removed again.
    fn seal(
        store: &dyn CredentialStore,
        prefix: &str,
        server: &str,
        token: &mut Token,
    ) -> Result<(), String> {
        let body = serde_json::json!({
            "accessToken": token.access_token,
            "refreshToken": token.refresh_token,
            "clientSecret": token.client_secret,
        })
        .to_string();
        let pieces = split_at_chars(&body, MAX_CREDENTIAL_BLOB);
        let secrets = SecretParts {
            generation: uuid::Uuid::new_v4().to_string(),
            parts: pieces.len(),
        };
        for (part, piece) in pieces.iter().enumerate() {
            let name = secrets.name(prefix, server, part);
            let saved = store
                .set(&name, piece)
                .and_then(|()| match store.get(&name)? {
                    Some(read) if read == *piece => Ok(()),
                    _ => Err("The credential store did not keep the OAuth token.".to_owned()),
                });
            if let Err(error) = saved {
                delete_parts(store, prefix, server, &secrets);
                return Err(error);
            }
        }
        token.access_token = String::new();
        token.refresh_token = None;
        token.client_secret = None;
        token.secrets = Some(secrets);
        Ok(())
    }
    /// The token with its secrets back in it, or `None` while the store cannot give them. That says
    /// nothing about the login, so nothing is wiped.
    fn unseal(&self, server: &str, mut token: Token) -> Option<Token> {
        let Some(secrets) = token.secrets.take() else {
            return Some(token);
        };
        let store = self.secret_store()?;
        let mut body = String::new();
        for part in 0..secrets.parts {
            body.push_str(&store.get(&secrets.name(self.prefix, server, part)).ok()??);
        }
        let values: serde_json::Value = serde_json::from_str(&body).ok()?;
        token.access_token = values["accessToken"].as_str()?.to_owned();
        token.refresh_token = values["refreshToken"].as_str().map(str::to_owned);
        token.client_secret = values["clientSecret"].as_str().map(str::to_owned);
        Some(token)
    }
    /// Secrets go to the store first and the file names them after; parts no record names any more
    /// go last, so a failure at any point leaves a login that still works.
    fn write(&self, store: &Store) -> Result<(), String> {
        let Some(secret_store) = self.secret_store() else {
            return self.write_file(store);
        };
        let secret_store = secret_store.as_ref();
        let before = self.read();
        let mut sealed = Store {
            version: store.version,
            servers: store.servers.clone(),
        };
        let mut written: Vec<(String, SecretParts)> = vec![];
        for (server, token) in &mut sealed.servers {
            if token.access_token.is_empty() {
                continue;
            }
            if let Err(error) = Self::seal(secret_store, self.prefix, server, token) {
                for (server, secrets) in &written {
                    delete_parts(secret_store, self.prefix, server, secrets);
                }
                return Err(error);
            }
            if let Some(secrets) = &token.secrets {
                written.push((server.clone(), secrets.clone()));
            }
        }
        if let Err(error) = self.write_file(&sealed) {
            for (server, secrets) in &written {
                delete_parts(secret_store, self.prefix, server, secrets);
            }
            return Err(error);
        }
        for (server, token) in &before.servers {
            let Some(secrets) = &token.secrets else {
                continue;
            };
            let kept = sealed
                .servers
                .get(server)
                .is_some_and(|token| token.secrets.as_ref() == Some(secrets));
            if !kept {
                delete_parts(secret_store, self.prefix, server, secrets);
            }
        }
        Ok(())
    }
    fn update(&self, change: impl FnOnce(&mut Store)) -> Result<(), String> {
        let _gate = lock(&self.gate);
        let mut store = self.read();
        store.version = 1;
        change(&mut store);
        self.write(&store)
    }
    fn write_file(&self, store: &Store) -> Result<(), String> {
        let Some(parent) = self.path.parent() else {
            return Err("OAuth token store has no directory".into());
        };
        std::fs::create_dir_all(parent).map_err(|_| "OAuth token store is unavailable")?;
        let temp = self.path.with_extension("json.tmp");
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temp)
            .map_err(|_| "OAuth token store is unavailable")?;
        file.write_all(&serde_json::to_vec(store).map_err(|_| "OAuth token store is invalid")?)
            .and_then(|_| file.sync_all())
            .map_err(|_| "OAuth token store could not be written")?;
        std::fs::rename(&temp, &self.path)
            .map_err(|_| "OAuth token store could not be written".into())
    }
    pub fn clear(&self, server: &str) {
        let _gate = lock(&self.gate);
        let mut store = self.read();
        if store.servers.remove(server).is_some() {
            let _ = self.write(&store);
        }
    }
    /// The login of `id`, only for this revision: a token never outlives what it was given for.
    pub(crate) fn lookup(&self, id: &str, revision: &str) -> Lookup {
        let Some(token) = self
            .read()
            .servers
            .remove(id)
            .filter(|token| token.revision == revision)
        else {
            return Lookup::Missing;
        };
        match self.unseal(id, token) {
            Some(token) => Lookup::Found(Box::new(token)),
            None => Lookup::Unavailable,
        }
    }
    /// Whether a login is on record, without asking the credential store for it.
    pub(crate) fn holds(&self, id: &str, revision: &str) -> bool {
        self.read()
            .servers
            .get(id)
            .is_some_and(|token| token.revision == revision)
    }
    pub(crate) fn save(&self, id: &str, token: Token) -> Result<(), String> {
        self.update(|store| {
            store.servers.insert(id.to_owned(), token);
        })
    }
    fn matching(&self, server: &Server, resource: &Url) -> Option<Token> {
        self.read()
            .servers
            .remove(&server.id)
            .filter(|token| {
                token.revision == server.revision && token.resource == resource.as_str()
            })
            .and_then(|token| self.unseal(&server.id, token))
    }
    /// The `Authorization` header value for this server, refreshing an expired token when possible.
    pub async fn bearer(
        &self,
        server: &Server,
        resolved: &Resolved,
    ) -> Result<Option<String>, String> {
        let Resolved::Http { url, .. } = resolved else {
            return Ok(None);
        };
        let Some(token) = self.matching(server, url) else {
            return Ok(None);
        };
        let now = crate::time::now_millis() / 1000;
        if token.expires_at.is_some_and(|expiry| expiry <= now + 30) {
            // Anything but a refusal says nothing about the login: this server sits the turn out and
            // the next one tries again.
            let next = match refresh(&token, true).await? {
                Refreshed::Token(next) => *next,
                Refreshed::Refused => {
                    // Another chat may have renewed this login with the same refresh token a moment
                    // ago, and the provider refused the second use: the login it saved is the one in
                    // force, not one to end.
                    if let Some(current) = self
                        .matching(server, url)
                        .filter(|current| current.access_token != token.access_token)
                    {
                        return Ok(Some(format!(
                            "{} {}",
                            current.token_type, current.access_token
                        )));
                    }
                    self.clear(&server.id);
                    return Ok(None);
                }
            };
            let header = format!("{} {}", next.token_type, next.access_token);
            // This token works whether or not it could be saved, so a store that is shut for a
            // moment does not cost the server this turn.
            if let Err(error) = self.save(&server.id, next) {
                tracing::warn!("Refreshed MCP OAuth token could not be saved: {error}");
            }
            return Ok(Some(header));
        }
        Ok(Some(format!("{} {}", token.token_type, token.access_token)))
    }
    /// Begin an authorization-code flow; the caller opens `url` and waits for the result.
    pub async fn begin(&self, server: &Server, resolved: &Resolved) -> Result<Start, String> {
        let Resolved::Http { url, .. } = resolved else {
            return Err("OAuth applies only to HTTP/SSE MCP servers".into());
        };
        let http = client()?;
        let probe = http
            .post(url.clone())
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(
                serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"ai-bridge","version":"1.0.0"}}})
                    .to_string(),
            )
            .send()
            .await
            .map_err(|_| "The MCP server could not be reached for OAuth discovery".to_string())?;
        if probe.status().as_u16() != 401 {
            return Err(format!(
                "The MCP server did not ask for OAuth (HTTP {})",
                probe.status().as_u16()
            ));
        }
        let authenticate = probe
            .headers()
            .get("www-authenticate")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let origin = url.origin().ascii_serialization();
        let prm_candidates = resource_metadata(&authenticate)
            .into_iter()
            .chain(std::iter::once(format!(
                "{origin}/.well-known/oauth-protected-resource"
            )))
            .chain(std::iter::once(format!(
                "{origin}/.well-known/oauth-protected-resource{}",
                url.path()
            )));
        let mut protected: Option<serde_json::Value> = None;
        for candidate in prm_candidates {
            let Ok(metadata_url) = safe_url(&candidate) else {
                continue;
            };
            if let Ok(value) = get_json(&http, &metadata_url).await {
                protected = Some(value);
                break;
            }
        }
        let protected = protected.ok_or("OAuth protected-resource metadata was not found")?;
        // What the document says it is for has to be this server, or the sign-in would be for
        // something else (RFC 9728 §3.3).
        if !resource_matches(&protected, url) {
            let named = protected["resource"].as_str().unwrap_or("no resource");
            return Err(format!(
                "The MCP server's OAuth metadata names a different resource ({named})"
            ));
        }
        let issuer = protected["authorization_servers"]
            .as_array()
            .and_then(|list| list.first())
            .and_then(|value| value.as_str())
            .ok_or("OAuth protected-resource metadata has no authorization server")?;
        let issuer = safe_url(issuer)?;
        let mut authorization: Option<serde_json::Value> = None;
        for candidate in metadata_candidates(&issuer) {
            if let Ok(value) = get_json(&http, &candidate).await {
                authorization = Some(value);
                break;
            }
        }
        let authorization =
            authorization.ok_or("OAuth authorization-server metadata was not found")?;
        // The document has to be the one its own address said it was (RFC 8414 §3.3), or a server
        // reached through an issuer could hand over another server's endpoints.
        if !issuer_matches(&authorization, &issuer) {
            let named = authorization["issuer"].as_str().unwrap_or("no issuer");
            return Err(format!(
                "The OAuth authorization server's metadata names a different issuer ({named})"
            ));
        }
        let methods = authorization["code_challenge_methods_supported"]
            .as_array()
            .ok_or("OAuth authorization server does not declare PKCE methods")?;
        if !methods.iter().any(|method| method == "S256") {
            return Err("OAuth authorization server does not support S256 PKCE".into());
        }
        let auth_endpoint = safe_url(
            authorization["authorization_endpoint"]
                .as_str()
                .ok_or("OAuth metadata has no authorization endpoint")?,
        )?;
        let token_endpoint = safe_url(
            authorization["token_endpoint"]
                .as_str()
                .ok_or("OAuth metadata has no token endpoint")?,
        )?;
        let registration_endpoint = safe_url(
            authorization["registration_endpoint"]
                .as_str()
                .ok_or("OAuth authorization server has no dynamic registration endpoint")?,
        )?;
        let (listener, redirect_uri) = bind_callback().await?;
        let registration = post_json(
            &http,
            &registration_endpoint,
            serde_json::json!({
                "client_name":"AI Bridge",
                "redirect_uris":[redirect_uri.clone()],
                "grant_types":["authorization_code","refresh_token"],
                "response_types":["code"],
                "token_endpoint_auth_method":"none"
            }),
        )
        .await?;
        let client_id = registration["client_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("OAuth registration returned no client_id")?
            .to_owned();
        let client_secret = registration["client_secret"].as_str().map(str::to_owned);
        let (authorize, verifier, state) = authorization_url(
            &auth_endpoint,
            &client_id,
            &redirect_uri,
            None,
            Some(url.as_str()),
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let task = self.clone();
        let cancel_task = cancel.clone();
        let revision = server.revision.clone();
        let server_id = server.id.clone();
        let resource = url.to_string();
        let issuer_string = issuer.to_string();
        let token_endpoint_string = token_endpoint.to_string();
        tokio::spawn(async move {
            let outcome = serve_callback(
                listener,
                &state,
                cancel_task,
                &http,
                &token_endpoint_string,
                &client_id,
                client_secret.as_deref(),
                &redirect_uri,
                &verifier,
                Some(&resource),
            )
            .await;
            match outcome {
                Ok(value) => {
                    let token = Token {
                        revision,
                        resource,
                        authorization_server: issuer_string,
                        token_endpoint: token_endpoint_string,
                        client_id,
                        client_secret,
                        access_token: value.0,
                        token_type: value.1,
                        expires_at: value.2,
                        refresh_token: value.3,
                        scope: value.4,
                        secrets: None,
                    };
                    let result = task
                        .update(|store| {
                            store.servers.insert(server_id, token);
                        })
                        .map_err(|error| format!("OAuth token could not be stored: {error}"));
                    let _ = sender.send(result);
                }
                Err(error) => {
                    let _ = sender.send(Err(error));
                }
            }
        });
        Ok(Start {
            url: authorize.to_string(),
            cancel,
            result: receiver,
        })
    }
}
async fn post_json(
    http: &reqwest::Client,
    url: &Url,
    body: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let response = http
        .post(url.clone())
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|_| "OAuth registration request failed".to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "OAuth registration returned HTTP {}",
            response.status().as_u16()
        ));
    }
    let body = bounded_body(response).await?;
    serde_json::from_slice(&body).map_err(|_| "OAuth registration response is not JSON".into())
}
#[allow(clippy::too_many_arguments)]
pub(crate) async fn serve_callback(
    listener: TcpListener,
    state: &str,
    cancel: Arc<AtomicBool>,
    http: &reqwest::Client,
    token_endpoint: &str,
    client_id: &str,
    client_secret: Option<&str>,
    redirect_uri: &str,
    verifier: &str,
    resource: Option<&str>,
) -> Result<TokenFields, String> {
    let deadline = tokio::time::Instant::now() + CALLBACK_TIMEOUT;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("OAuth sign-in was cancelled".into());
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("OAuth sign-in timed out".into());
        }
        let accepted = tokio::select! {
            accepted = listener.accept() => Ok(accepted),
            _ = tokio::time::sleep(Duration::from_millis(100)) => Err(()),
        };
        let Ok(Ok((mut socket, _))) = accepted else {
            continue;
        };
        let mut request = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let read = tokio::time::timeout(Duration::from_secs(10), socket.read(&mut chunk))
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..read]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") || request.len() > 64 * 1024 {
                break;
            }
        }
        let request_line = String::from_utf8_lossy(&request);
        let path = request_line
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("/");
        let Ok(callback) = Url::parse(&format!("http://127.0.0.1{path}")) else {
            continue;
        };
        if callback.path() != "/callback" {
            let _ = respond(&mut socket, 404, "Not found").await;
            continue;
        }
        let params: BTreeMap<String, String> = callback.query_pairs().into_owned().collect();
        // A request without this sign-in's state is not its answer: any program on this computer
        // can reach the port, so it is turned away and the sign-in goes on waiting for the real one.
        if params.get("state").map(String::as_str) != Some(state) {
            let _ = respond(&mut socket, 400, "Sign-in state did not match.").await;
            continue;
        }
        if let Some(error) = params.get("error") {
            let description = params
                .get("error_description")
                .map(String::as_str)
                .unwrap_or("");
            let _ = respond(&mut socket, 400, "Sign-in was refused.").await;
            // Cut by characters: a byte count can fall inside one and panic.
            return Err(format!(
                "OAuth sign-in was refused: {} {}",
                error.chars().take(200).collect::<String>(),
                description.chars().take(500).collect::<String>()
            ));
        }
        let Some(code) = params.get("code").filter(|code| !code.is_empty()) else {
            let _ = respond(&mut socket, 400, "Sign-in code is missing.").await;
            return Err("OAuth callback has no code".into());
        };
        let mut pairs = vec![
            ("grant_type".to_string(), "authorization_code".to_string()),
            ("code".to_string(), code.clone()),
            ("redirect_uri".to_string(), redirect_uri.to_string()),
            ("client_id".to_string(), client_id.to_string()),
            ("code_verifier".to_string(), verifier.to_string()),
        ];
        if let Some(resource) = resource {
            pairs.push(("resource".to_string(), resource.to_string()));
        }
        if let Some(secret) = client_secret {
            pairs.push(("client_secret".to_string(), secret.to_string()));
        }
        let token = post_form(http, &safe_url(token_endpoint)?, &pairs).await?;
        let _ = respond(
            &mut socket,
            200,
            "Sign-in complete. You can close this window.",
        )
        .await;
        return token_from(&token);
    }
}
async fn respond(
    socket: &mut tokio::net::TcpStream,
    status: u16,
    message: &str,
) -> std::io::Result<()> {
    let body = format!("<!doctype html><meta charset=\"utf-8\"><p>{message}</p>");
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::credential_store::FakeCredentialStore;

    /// B13: one request with another state ended the whole sign-in, and a refusal whose text has a
    /// character across byte 200 panicked.
    #[tokio::test]
    async fn a_stray_callback_is_turned_away_and_a_long_refusal_is_cut_by_characters() {
        let (listener, redirect) = bind_callback().await.unwrap();
        let address = listener.local_addr().unwrap();
        let waiting = tokio::spawn(async move {
            serve_callback(
                listener,
                "the-state",
                Arc::new(AtomicBool::new(false)),
                &client().unwrap(),
                "http://127.0.0.1:9/token",
                "client",
                None,
                &redirect,
                "verifier",
                None,
            )
            .await
        });
        let ask = |path: String| async move {
            let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
            socket
                .write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut answer = Vec::new();
            socket.read_to_end(&mut answer).await.unwrap();
            String::from_utf8_lossy(&answer).into_owned()
        };
        let stray = ask("/callback?state=other&error=access_denied".into()).await;
        assert!(stray.starts_with("HTTP/1.1 400"), "{stray}");
        assert!(!waiting.is_finished());
        let error = format!("a{}", "%C4%B1".repeat(300));
        ask(format!("/callback?state=the-state&error={error}")).await;
        let refused = waiting.await.unwrap().unwrap_err();
        assert!(
            refused.starts_with("OAuth sign-in was refused: a\u{131}"),
            "{refused}"
        );
        assert_eq!(refused.matches('\u{131}').count(), 199);
    }

    const RESOURCE: &str = "http://127.0.0.1:9/mcp";

    fn token(access: &str, refresh: Option<&str>) -> Token {
        Token {
            revision: "r1".into(),
            resource: RESOURCE.into(),
            authorization_server: "https://as.invalid".into(),
            token_endpoint: "https://as.invalid/token".into(),
            client_id: "c".into(),
            client_secret: Some("client-secret".into()),
            access_token: access.into(),
            token_type: "Bearer".into(),
            expires_at: None,
            refresh_token: refresh.map(str::to_owned),
            scope: None,
            secrets: None,
        }
    }
    fn plain_file(oauth: &OAuth, token: Token) {
        let mut servers = BTreeMap::new();
        servers.insert("s".to_owned(), token);
        oauth
            .write_file(&Store {
                version: 1,
                servers,
            })
            .unwrap();
    }
    fn server() -> Server {
        Server {
            id: "s".into(),
            name: "S".into(),
            revision: "r1".into(),
            enabled_revision: None,
            config: super::super::config::Config::Http {
                url: RESOURCE.into(),
                headers: Default::default(),
            },
        }
    }
    fn resolved() -> Resolved {
        Resolved::Http {
            url: Url::parse(RESOURCE).unwrap(),
            headers: vec![],
            sse: false,
        }
    }
    fn with_store(home: &std::path::Path) -> (OAuth, Arc<FakeCredentialStore>) {
        let oauth = OAuth::new(&Paths::new(home));
        let store = Arc::new(FakeCredentialStore::default());
        oauth.set_credential_store(store.clone());
        (oauth, store)
    }
    fn file_text(oauth: &OAuth) -> String {
        String::from_utf8(std::fs::read(&oauth.path).unwrap()).unwrap()
    }
    async fn bearer(oauth: &OAuth) -> Result<Option<String>, String> {
        oauth.bearer(&server(), &resolved()).await
    }

    #[tokio::test]
    async fn on_windows_the_file_names_the_secrets_and_a_long_token_fits_the_store() {
        let home = tempfile::tempdir().unwrap();
        let (oauth, store) = with_store(home.path());
        // A JWT with claims is well over one credential's 2560 bytes.
        let access = format!("{}ş", "a".repeat(MAX_CREDENTIAL_BLOB * 2));
        oauth
            .update(|s| {
                s.servers
                    .insert("s".into(), token(&access, Some("refresh-secret")));
            })
            .unwrap();
        let text = file_text(&oauth);
        assert!(!text.contains("aaaa"), "{text}");
        assert!(!text.contains("refresh-secret"));
        assert!(!text.contains("client-secret"));
        let saved = oauth.read().servers.remove("s").unwrap();
        let secrets = saved.secrets.clone().unwrap();
        assert!(secrets.parts >= 3);
        for part in 0..secrets.parts {
            let piece = store
                .stored(&secrets.name(CREDENTIAL_PREFIX, "s", part))
                .unwrap();
            assert!(piece.len() <= MAX_CREDENTIAL_BLOB);
        }
        assert_eq!(
            bearer(&oauth).await.unwrap(),
            Some(format!("Bearer {access}"))
        );
        let whole = oauth
            .matching(&server(), &Url::parse(RESOURCE).unwrap())
            .unwrap();
        assert_eq!(whole.refresh_token.as_deref(), Some("refresh-secret"));
        assert_eq!(whole.client_secret.as_deref(), Some("client-secret"));
    }

    #[tokio::test]
    async fn an_older_login_in_the_file_keeps_working_and_moves_at_the_next_save() {
        let home = tempfile::tempdir().unwrap();
        let (oauth, store) = with_store(home.path());
        plain_file(&oauth, token("old-access", Some("old-refresh")));
        assert_eq!(
            bearer(&oauth).await.unwrap().as_deref(),
            Some("Bearer old-access")
        );
        assert!(
            file_text(&oauth).contains("old-access"),
            "reading moves nothing"
        );
        // Any save moves it, including another server's.
        oauth
            .update(|s| {
                s.servers
                    .insert("other".into(), token("other-access", None));
            })
            .unwrap();
        let text = file_text(&oauth);
        assert!(!text.contains("old-access") && !text.contains("old-refresh"));
        assert!(!text.contains("other-access"));
        assert_eq!(
            bearer(&oauth).await.unwrap().as_deref(),
            Some("Bearer old-access")
        );
        let secrets = oauth.read().servers["s"].secrets.clone().unwrap();
        assert!(store
            .stored(&secrets.name(CREDENTIAL_PREFIX, "s", 0))
            .is_some());
    }

    #[tokio::test]
    async fn a_new_save_and_a_clear_leave_nothing_behind_in_the_store() {
        let home = tempfile::tempdir().unwrap();
        let (oauth, store) = with_store(home.path());
        oauth
            .update(|s| {
                s.servers.insert("s".into(), token("first", None));
            })
            .unwrap();
        let first = oauth.read().servers["s"].secrets.clone().unwrap();
        oauth
            .update(|s| {
                s.servers.insert("s".into(), token("second", None));
            })
            .unwrap();
        let second = oauth.read().servers["s"].secrets.clone().unwrap();
        assert!(first != second);
        assert_eq!(store.stored(&first.name(CREDENTIAL_PREFIX, "s", 0)), None);
        assert_eq!(
            bearer(&oauth).await.unwrap().as_deref(),
            Some("Bearer second")
        );
        oauth.clear("s");
        assert_eq!(store.stored(&second.name(CREDENTIAL_PREFIX, "s", 0)), None);
        assert_eq!(bearer(&oauth).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_store_that_cannot_answer_costs_no_login() {
        let home = tempfile::tempdir().unwrap();
        let (oauth, store) = with_store(home.path());
        oauth
            .update(|s| {
                s.servers.insert("s".into(), token("access", None));
            })
            .unwrap();
        let before = file_text(&oauth);
        store.fail("the store is closed");
        assert_eq!(bearer(&oauth).await.unwrap(), None);
        assert_eq!(file_text(&oauth), before, "nothing is wiped");
    }

    #[test]
    fn a_store_that_cannot_save_leaves_the_file_as_it_was() {
        let home = tempfile::tempdir().unwrap();
        let (oauth, store) = with_store(home.path());
        plain_file(&oauth, token("old-access", None));
        let before = file_text(&oauth);
        store.fail("the store is closed");
        assert!(oauth
            .update(|s| {
                s.servers.insert("s".into(), token("new-access", None));
            })
            .is_err());
        assert_eq!(file_text(&oauth), before);
    }

    #[tokio::test]
    async fn a_host_without_a_store_keeps_the_token_in_the_file() {
        let home = tempfile::tempdir().unwrap();
        let oauth = OAuth::new(&Paths::new(home.path()));
        oauth.set_credential_store(Arc::new(FakeCredentialStore::new(
            CredentialStoreKind::File,
        )));
        oauth
            .update(|s| {
                s.servers.insert("s".into(), token("access", None));
            })
            .unwrap();
        assert!(file_text(&oauth).contains("\"accessToken\":\"access\""));
        assert_eq!(
            bearer(&oauth).await.unwrap().as_deref(),
            Some("Bearer access")
        );
    }

    /// A token endpoint that answers every request with this status.
    async fn endpoint(status: u16) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buffer = [0u8; 4096];
                let _ = socket.read(&mut buffer).await;
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        format!("http://127.0.0.1:{port}/token")
    }
    fn expired(endpoint: &str) -> Token {
        Token {
            token_endpoint: endpoint.into(),
            expires_at: Some(1),
            ..token("expired", Some("refresh"))
        }
    }

    #[tokio::test]
    async fn only_a_refusal_ends_a_login_when_its_refresh_fails() {
        let home = tempfile::tempdir().unwrap();
        let oauth = OAuth::new(&Paths::new(home.path()));
        // Nothing listens on port 9 here; a server error is no verdict on the login either.
        for down in ["http://127.0.0.1:9/token".to_owned(), endpoint(503).await] {
            plain_file(&oauth, expired(&down));
            assert!(bearer(&oauth).await.is_err());
            assert!(oauth.read().servers.contains_key("s"), "{down}");
        }
        plain_file(&oauth, expired(&endpoint(400).await));
        assert_eq!(bearer(&oauth).await.unwrap(), None);
        assert!(!oauth.read().servers.contains_key("s"));
    }

    /// D4: two chats renewed the same login at once; the provider refused the second use of the
    /// refresh token, and that chat's clear removed the login the first had just saved.
    #[tokio::test]
    async fn a_refused_refresh_keeps_the_login_another_chat_just_renewed() {
        let home = tempfile::tempdir().unwrap();
        let oauth = OAuth::new(&Paths::new(home.path()));
        let other = OAuth::new(&Paths::new(home.path()));
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 4096];
            let _ = socket.read(&mut buffer).await;
            // The other chat's renewal lands while this one's request is out.
            plain_file(&other, token("renewed", Some("rotated")));
            let _ = socket
                .write_all(b"HTTP/1.1 400 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        });
        plain_file(&oauth, expired(&format!("http://127.0.0.1:{port}/token")));
        assert_eq!(
            bearer(&oauth).await.unwrap().as_deref(),
            Some("Bearer renewed")
        );
        assert!(oauth.read().servers.contains_key("s"));
    }

    #[test]
    fn pieces_never_cut_a_character_and_rejoin_whole() {
        let text = "aş".repeat(10);
        let pieces = split_at_chars(&text, 4);
        assert!(pieces.iter().all(|piece| piece.len() <= 4));
        assert_eq!(pieces.concat(), text);
        assert!(split_at_chars("", 4).is_empty());
    }

    /// The two documents that drive a sign-in have to name what they were looked up for (RFC 9728
    /// §3.3, RFC 8414 §3.3). One trailing slash of the path is not a difference.
    #[test]
    fn the_metadata_has_to_name_the_server_and_the_issuer_it_came_from() {
        let server = Url::parse("https://mcp.example/mcp").unwrap();
        for value in [
            r#"{"resource":"https://mcp.example/mcp"}"#,
            r#"{"resource":"https://mcp.example/mcp/"}"#,
            // A folder above the server's path, as the MCP SDKs accept.
            r#"{"resource":"https://mcp.example"}"#,
        ] {
            let metadata: serde_json::Value = serde_json::from_str(value).unwrap();
            assert!(resource_matches(&metadata, &server), "{value}");
        }
        for value in [
            r#"{"resource":"https://other.example/mcp"}"#,
            r#"{"resource":"https://mcp.example/other"}"#,
            r#"{"resource":"https://mcp.example/mc"}"#,
            r#"{"resource":"https://mcp.example/mcp/deeper"}"#,
            r#"{"resource":"http://mcp.example/mcp"}"#,
            r#"{"resource":"https://mcp.example:8443/mcp"}"#,
            r#"{"issuer":"https://mcp.example/mcp"}"#,
        ] {
            let metadata: serde_json::Value = serde_json::from_str(value).unwrap();
            assert!(!resource_matches(&metadata, &server), "{value}");
        }

        let issuer = Url::parse("https://as.example").unwrap();
        for value in [
            r#"{"issuer":"https://as.example"}"#,
            r#"{"issuer":"https://as.example/"}"#,
            r#"{"issuer":"HTTPS://AS.EXAMPLE"}"#,
        ] {
            let metadata: serde_json::Value = serde_json::from_str(value).unwrap();
            assert!(issuer_matches(&metadata, &issuer), "{value}");
        }
        for value in [
            r#"{"issuer":"https://other.example"}"#,
            r#"{"issuer":"https://as.example/auth"}"#,
            r#"{"authorization_endpoint":"https://as.example/auth"}"#,
        ] {
            let metadata: serde_json::Value = serde_json::from_str(value).unwrap();
            assert!(!issuer_matches(&metadata, &issuer), "{value}");
        }
    }

    #[test]
    fn pkce_and_state_are_bounded_and_unique() {
        let verifier = random_b64(32);
        assert_eq!(verifier.len(), 43);
        assert_ne!(verifier, random_b64(32));
        let challenge = pkce(&verifier);
        assert_eq!(challenge.len(), 43);
        assert!(B64.decode(verifier.as_bytes()).is_ok());
        assert_eq!(
            resource_metadata("Bearer resource_metadata=\"https://a/b\""),
            Some("https://a/b".into())
        );
        assert!(safe_url("http://127.0.0.1:9/x").is_ok());
        assert!(safe_url("http://example.com/x").is_err());
    }
    #[test]
    fn token_store_rejects_wrong_revision_or_resource() {
        let home = tempfile::tempdir().unwrap();
        let oauth = OAuth::new(&Paths::new(home.path()));
        let mut servers = BTreeMap::new();
        servers.insert(
            "s".into(),
            Token {
                revision: "r1".into(),
                resource: "http://127.0.0.1:9/mcp".into(),
                authorization_server: "https://as.invalid".into(),
                token_endpoint: "https://as.invalid/token".into(),
                client_id: "c".into(),
                client_secret: None,
                access_token: "secret".into(),
                token_type: "Bearer".into(),
                expires_at: None,
                refresh_token: None,
                scope: None,
                secrets: None,
            },
        );
        let store = Store {
            version: 1,
            servers,
        };
        oauth.write(&store).unwrap();
        let resource = Url::parse("http://127.0.0.1:9/mcp").unwrap();
        let server = |revision: &str| Server {
            id: "s".into(),
            name: "S".into(),
            revision: revision.into(),
            enabled_revision: None,
            config: super::super::config::Config::Http {
                url: "http://127.0.0.1:9/mcp".into(),
                headers: Default::default(),
            },
        };
        let resolved = Resolved::Http {
            url: resource.clone(),
            headers: vec![],
            sse: false,
        };
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            assert_eq!(
                oauth.bearer(&server("r1"), &resolved).await.unwrap(),
                Some("Bearer secret".into())
            );
            assert_eq!(oauth.bearer(&server("r2"), &resolved).await.unwrap(), None);
        });
    }
}
