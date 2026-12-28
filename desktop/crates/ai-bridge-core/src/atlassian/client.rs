//! Requests to a Jira, Bitbucket or Confluence Data Center server, and the connection test.
//!
//! One `reqwest` client (rustls on the `ring` provider, the platform's certificate store, so a
//! company certificate authority in the Windows store is trusted). A token goes only to the
//! server it was saved for, as `Authorization: Bearer`; reqwest drops that header on a redirect to
//! another host. No error sentence carries a token.

use super::{Product, Server};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

/// One request: long enough for a slow server behind a proxy, far from a hang.
const TIMEOUT: Duration = Duration::from_secs(20);
/// One file: a large attachment over a slow line takes longer than an answer of the API.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// The most of one answer that is read. A board's search is far smaller.
const MAX_BODY: usize = 32 * 1024 * 1024;

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        // reqwest's `rustls-no-provider` leaves the choice of crypto to the process. A provider
        // installed by someone else first is fine: the error only says so.
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder()
            .build()
            .expect("an HTTP client with the default settings")
    })
}

/// What a server answered, its body parsed as it came.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Value,
    /// Bitbucket's `X-AUSERNAME`: the user the token belongs to, when the server says.
    pub user_name: Option<String>,
}

/// Why a request went wrong, in words for the settings row or the board.
fn reach_failure(product: Product, base: &str, error: &reqwest::Error) -> String {
    let host = url::Url::parse(base)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| base.to_owned());
    let name = product.name();
    if error.is_timeout() {
        return format!(
            "{name} at {host} did not answer within {} seconds.",
            TIMEOUT.as_secs()
        );
    }
    let mut chain = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(current) = source {
        chain.push_str(&current.to_string().to_lowercase());
        chain.push(' ');
        source = current.source();
    }
    if chain.contains("certificate") || chain.contains("unknownissuer") {
        return format!(
            "{name} at {host} has a certificate Windows does not trust. If your company uses its own certificate authority, it must be in the Windows certificate store."
        );
    }
    if chain.contains("dns") || chain.contains("resolve") || chain.contains("no such host") {
        return format!("{host} could not be found. Check the {name} address, or connect to the company network or VPN.");
    }
    if chain.contains("refused") {
        return format!("{host} refused the connection. Check the {name} address and port.");
    }
    if error.is_connect() {
        return format!("Could not connect to {name} at {host}. Check the address, or connect to the company network or VPN.");
    }
    format!("The request to {name} at {host} failed.")
}

/// The server's own sentence in an error body: Jira's `errorMessages` and `errors`, Bitbucket's
/// `errors[].message`, Confluence's `message`.
pub fn server_words(body: &Value) -> Option<String> {
    let mut words: Vec<String> = Vec::new();
    if let Some(messages) = body["errorMessages"].as_array() {
        words.extend(messages.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    match &body["errors"] {
        Value::Object(fields) => {
            words.extend(
                fields.iter().filter_map(|(field, message)| {
                    message.as_str().map(|m| format!("{field}: {m}"))
                }),
            );
        }
        Value::Array(errors) => {
            words.extend(
                errors
                    .iter()
                    .filter_map(|error| error["message"].as_str())
                    .map(str::to_owned),
            );
        }
        _ => {}
    }
    if words.is_empty() {
        words.extend(body["message"].as_str().map(str::to_owned));
    }
    let words: Vec<String> = words
        .into_iter()
        .map(|word| word.trim().to_owned())
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return None;
    }
    let mut text = words.join(" ");
    if text.chars().count() > 300 {
        text = text.chars().take(300).collect::<String>() + "…";
    }
    Some(text)
}

/// The sentence for a status that is not a success.
fn status_failure(product: Product, status: u16, body: &Value) -> String {
    let name = product.name();
    let words = server_words(body)
        .map(|words| format!(" {name} said: {words}"))
        .unwrap_or_default();
    match status {
        401 => format!("{name} refused the token (401). Make a new personal access token and paste it again.{words}"),
        403 => format!("{name} refused this request (403): the token lacks the permission it needs.{words}"),
        // Confluence answers a page that is not there, or that the token may not see, in words.
        404 if product == Product::Confluence && !words.is_empty() => {
            format!("{name} did not find that page or space (404), or the token may not see it.{words}")
        }
        404 => format!("{name} has no REST API at this address (404). Check the address, including a context path such as /jira.{words}"),
        _ => format!("{name} answered {status}.{words}"),
    }
}

/// `GET <base><path>` with the token, the body parsed as JSON. A status that is not a success, a
/// body that is not JSON (a sign-in page, a proxy's page) and a failed connection are errors in
/// words.
pub async fn get(server: &Server, path: &str) -> Result<Reply, String> {
    send(server, reqwest::Method::GET, path, None).await
}

/// [`get`], where a 404 is an answer and not a failure: what was asked for is not there.
pub async fn find(server: &Server, path: &str) -> Result<Option<Reply>, String> {
    let reply = exchange(server, reqwest::Method::GET, path, None).await?;
    if reply.status == 404 {
        return Ok(None);
    }
    checked(server, reply).map(Some)
}

/// `POST <base><path>` with a JSON body; the answer is read as [`get`] reads it (204 is `Null`).
pub async fn post(server: &Server, path: &str, body: &Value) -> Result<Reply, String> {
    send(server, reqwest::Method::POST, path, Some(body)).await
}

/// `PUT <base><path>` with a JSON body.
pub async fn put(server: &Server, path: &str, body: &Value) -> Result<Reply, String> {
    send(server, reqwest::Method::PUT, path, Some(body)).await
}

/// `DELETE <base><path>`.
pub async fn delete(server: &Server, path: &str) -> Result<Reply, String> {
    send(server, reqwest::Method::DELETE, path, None).await
}

/// One request whose status must be a success.
async fn send(
    server: &Server,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Reply, String> {
    checked(server, exchange(server, method, path, body).await?)
}

fn checked(server: &Server, reply: Reply) -> Result<Reply, String> {
    if !(200..300).contains(&reply.status) {
        return Err(status_failure(server.product, reply.status, &reply.body));
    }
    Ok(reply)
}

/// One request, whatever its status. A write says `X-Atlassian-Token: no-check`, the header the
/// products document for a REST client that is not a browser form.
async fn exchange(
    server: &Server,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Reply, String> {
    let url = format!("{}{path}", server.base);
    let write = method != reqwest::Method::GET;
    let mut request = client()
        .request(method, &url)
        .timeout(TIMEOUT)
        .header(reqwest::header::ACCEPT, "application/json");
    if write {
        request = request.header("X-Atlassian-Token", "no-check");
    }
    if let Some(body) = body {
        request = request
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
    }
    if let Some(token) = &server.token {
        request = request.bearer_auth(token);
    }
    let mut response = request
        .send()
        .await
        .map_err(|error| reach_failure(server.product, &server.base, &error))?;
    let status = response.status().as_u16();
    let user_name = response
        .headers()
        .get("x-ausername")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MAX_BODY {
                    return Err(format!(
                        "{} sent an answer larger than the app reads.",
                        server.product.name()
                    ));
                }
            }
            Ok(None) => break,
            Err(error) => return Err(reach_failure(server.product, &server.base, &error)),
        }
    }
    let body = if bytes.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(body) => body,
            Err(_) if !(200..300).contains(&status) => Value::Null,
            Err(_) => {
                return Err(format!(
                    "{} answered with a web page, not the REST API. The address may lead to a sign-in page or a proxy in front of the server.",
                    server.product.name()
                ))
            }
        }
    };
    Ok(Reply {
        status,
        body,
        user_name,
    })
}

/// What a download brought: the bytes and the type the server named.
#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

/// `GET <base><path>` with the token, the body as bytes: a file the server keeps, such as an
/// issue's attachment. More than `limit` bytes is an error, and so is a web page where the
/// file was asked for (a sign-in page or a proxy's), unless the file itself is one.
pub async fn download(
    server: &Server,
    path: &str,
    limit: usize,
    html_expected: bool,
) -> Result<Download, String> {
    let url = format!("{}{path}", server.base);
    let mut request = client()
        .get(&url)
        .timeout(DOWNLOAD_TIMEOUT)
        .header(reqwest::header::ACCEPT, "*/*");
    if let Some(token) = &server.token {
        request = request.bearer_auth(token);
    }
    // `reach_failure` names the API's own time limit; a file has a longer one.
    let failure = |error: reqwest::Error| {
        if error.is_timeout() {
            format!(
                "{} did not send the file within {} seconds.",
                server.product.name(),
                DOWNLOAD_TIMEOUT.as_secs()
            )
        } else {
            reach_failure(server.product, &server.base, &error)
        }
    };
    let mut response = request.send().await.map_err(failure)?;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_owned());
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > limit {
                    return Err(format!(
                        "{} sent a file larger than the app reads.",
                        server.product.name()
                    ));
                }
            }
            Ok(None) => break,
            Err(error) => return Err(failure(error)),
        }
    }
    if !(200..300).contains(&status) {
        let body = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        return Err(status_failure(server.product, status, &body));
    }
    let html = content_type
        .as_deref()
        .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("text/html"));
    if html && !html_expected {
        return Err(format!(
            "{} answered with a web page, not the file. The address may lead to a sign-in page or a proxy in front of the server.",
            server.product.name()
        ));
    }
    Ok(Download {
        bytes,
        content_type,
    })
}

/// One percent-encoded query value.
pub fn query_value(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// The connection test the user clicked: the server's own description of itself and of the user
/// the token belongs to, both as the server sent them.
pub async fn test(server: &Server) -> Result<Value, String> {
    if server.token.is_none() {
        return Err(format!(
            "Paste a personal access token for {} first.",
            server.product.name()
        ));
    }
    match server.product {
        Product::Jira => {
            let info = get(server, "/rest/api/2/serverInfo").await?;
            let me = get(server, "/rest/api/2/myself").await?;
            Ok(json!({"product":"jira","status":"ok","server":info.body,"user":me.body}))
        }
        Product::Bitbucket => {
            let info = get(server, "/rest/api/1.0/application-properties").await?;
            // Anonymous access is refused here, so a success means the token was accepted.
            let dashboard = get(server, "/rest/api/1.0/dashboard/pull-requests?limit=1").await?;
            let mut user = Value::Null;
            if let Some(name) = &dashboard.user_name {
                let found = get(
                    server,
                    &format!("/rest/api/1.0/users?filter={}&limit=25", query_value(name)),
                )
                .await
                .ok();
                if let Some(values) = found
                    .as_ref()
                    .and_then(|reply| reply.body["values"].as_array())
                {
                    if let Some(entry) = values.iter().find(|entry| {
                        entry["name"]
                            .as_str()
                            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
                    }) {
                        user = entry.clone();
                    }
                }
            }
            Ok(json!({
                "product":"bitbucket",
                "status":"ok",
                "server":info.body,
                "user":user,
                "userName":dashboard.user_name,
            }))
        }
        Product::Confluence => {
            // Anonymous access is answered too, as a user of the type `anonymous`.
            let me = get(server, "/rest/api/user/current").await?;
            if me.body["type"] == "anonymous" {
                return Err("Confluence did not accept the token: it answered as for nobody signed in. Make a new personal access token and paste it again.".into());
            }
            Ok(json!({"product":"confluence","status":"ok","server":Value::Null,"user":me.body}))
        }
    }
}
