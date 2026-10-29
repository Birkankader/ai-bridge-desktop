//! OAuth 2.1 authorization-code + PKCE for HTTP/SSE MCP servers. Never reads Claude credentials.
use super::config::{Resolved, Server};
use crate::Paths;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_BODY: usize = 256 * 1024;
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
    pub access_token: String,
    pub token_type: String,
    pub expires_at: Option<i64>,
    pub refresh_token: Option<String>,
    pub scope: Option<String>,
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
#[derive(Clone)]
pub struct OAuth {
    path: PathBuf,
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
fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "Could not initialize the OAuth transport.".to_string())
}
fn safe_url(raw: &str) -> Result<Url, String> {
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
    if !response.status().is_success() {
        return Err(format!(
            "OAuth token endpoint returned HTTP {}",
            response.status().as_u16()
        ));
    }
    let body = bounded_body(response).await?;
    serde_json::from_slice(&body).map_err(|_| "OAuth token response is not JSON".into())
}
type TokenFields = (String, String, Option<i64>, Option<String>, Option<String>);
fn token_from(value: &serde_json::Value) -> Result<TokenFields, String> {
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
impl OAuth {
    pub fn new(paths: &Paths) -> Self {
        Self {
            path: paths.data_dir().join("native-mcp-oauth.json"),
        }
    }
    fn read(&self) -> Store {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|store: &Store| store.version == 1)
            .unwrap_or_default()
    }
    fn write(&self, store: &Store) -> Result<(), String> {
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
        let mut store = self.read();
        if store.servers.remove(server).is_some() {
            let _ = self.write(&store);
        }
    }
    fn matching(&self, server: &Server, resource: &Url) -> Option<Token> {
        self.read().servers.remove(&server.id).filter(|token| {
            token.revision == server.revision && token.resource == resource.as_str()
        })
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
            let Some(refresh) = token.refresh_token.clone() else {
                self.clear(&server.id);
                return Ok(None);
            };
            let http = client()?;
            let mut pairs = vec![
                ("grant_type".to_string(), "refresh_token".to_string()),
                ("refresh_token".to_string(), refresh.clone()),
                ("client_id".to_string(), token.client_id.clone()),
                ("resource".to_string(), token.resource.clone()),
            ];
            if let Some(secret) = &token.client_secret {
                pairs.push(("client_secret".to_string(), secret.clone()));
            }
            let Ok(value) = post_form(&http, &safe_url(&token.token_endpoint)?, &pairs).await
            else {
                self.clear(&server.id);
                return Ok(None);
            };
            let Ok((access, kind, expires, next_refresh, scope)) = token_from(&value) else {
                self.clear(&server.id);
                return Ok(None);
            };
            let next = Token {
                access_token: access.clone(),
                token_type: kind.clone(),
                expires_at: expires,
                refresh_token: next_refresh.or(Some(refresh)),
                scope,
                ..token
            };
            let mut store = self.read();
            store.servers.insert(server.id.clone(), next);
            self.write(&store)?;
            return Ok(Some(format!("{kind} {access}")));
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
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| "OAuth callback listener could not be bound".to_string())?;
        let port = listener
            .local_addr()
            .map_err(|_| "OAuth callback listener is unavailable")?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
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
        let verifier = random_b64(32);
        let challenge = pkce(&verifier);
        let state = random_b64(16);
        let mut authorize = auth_endpoint.clone();
        authorize
            .query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("resource", url.as_str());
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
                &resource,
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
                    };
                    let mut store = task.read();
                    store.version = 1;
                    store.servers.insert(server_id, token);
                    let result = task
                        .write(&store)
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
async fn serve_callback(
    listener: TcpListener,
    state: &str,
    cancel: Arc<AtomicBool>,
    http: &reqwest::Client,
    token_endpoint: &str,
    client_id: &str,
    client_secret: Option<&str>,
    redirect_uri: &str,
    verifier: &str,
    resource: &str,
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
        if let Some(error) = params.get("error") {
            let description = params
                .get("error_description")
                .map(String::as_str)
                .unwrap_or("");
            let _ = respond(&mut socket, 400, "Sign-in was refused.").await;
            return Err(format!(
                "OAuth sign-in was refused: {} {description}",
                &error[..error.len().min(200)]
            ));
        }
        if params.get("state").map(String::as_str) != Some(state) {
            let _ = respond(&mut socket, 400, "Sign-in state did not match.").await;
            return Err("OAuth callback state did not match".into());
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
            ("resource".to_string(), resource.to_string()),
        ];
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
