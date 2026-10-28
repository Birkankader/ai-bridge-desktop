//! The real [`ConnectionTransport`]: `fetch(url, { method: 'POST', redirect: 'manual', ... })` of
//! `test-connection.ts`, on reqwest.
//!
//! * redirects are not followed ([`reqwest::redirect::Policy::none`]); the 3xx is the answer;
//! * the certificate is checked against the operating system's trust store (the platform verifier
//!   `rustls-no-provider` brings), so a company gateway behind the company's own CA works when the
//!   machine trusts it;
//! * the proxy of the environment (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`) is honoured:
//!   reqwest reads it whatever features are on. The user's CLI does the same behind a company
//!   proxy, so a test of "can the CLI reach this gateway" has to. (The Windows and macOS system
//!   proxy settings, the `system-proxy` feature, are not read.) Node's `fetch` read none of these;
//! * the PEM file `NODE_EXTRA_CA_CERTS` names, when it is set, adds its certificates to the roots
//!   ([`extra_roots`]): the CLI is a Node program and trusts them, and a gateway behind the
//!   company's own CA is the case this page is for. The value is the one the CLI would get (its
//!   settings, then the environment it is started with), found by the handler and carried in the
//!   request; this transport reads no environment variable;
//! * the body is read in chunks, no further than [`BODY_LIMIT`] + 1 bytes, and only when the status
//!   is a success: any other status is decided by its number alone and the connection is dropped.
//!
//! The crypto provider rustls needs is installed here when none is ([`ensure_crypto_provider`]),
//! because `rustls-no-provider` panics on the first client otherwise. Installing is idempotent.

use super::connection::{
    ConnectionTransport, TransportError, TransportRequest, TransportResponse, BODY_LIMIT,
};
use async_trait::async_trait;
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use std::error::Error as _;

/// `rustls` panics on the first client when no process-wide crypto provider is installed. `ring`
/// is the provider this crate builds (see Cargo.toml). An `Err` means one is already installed,
/// which is what is wanted.
pub(crate) fn ensure_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// The certificates of the PEM file `path` names (the value of `NODE_EXTRA_CA_CERTS`), which Node
/// adds to the roots it trusts. A missing or unreadable file, or one with no certificate in it,
/// adds nothing - Node warns and goes on - and the connection is then judged by the roots the
/// system trusts.
fn extra_roots(path: Option<std::ffi::OsString>) -> Vec<reqwest::Certificate> {
    let Some(path) = path.filter(|path| !path.is_empty()) else {
        return Vec::new();
    };
    let Ok(pem) = std::fs::read(&path) else {
        return Vec::new();
    };
    reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default()
}

pub struct HttpTransport;

impl HttpTransport {
    pub fn new() -> Self {
        Self
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether anything in the error's chain is a TLS or certificate failure: a `rustls::Error`
/// (directly, or inside the `io::Error` tokio-rustls wraps it in), or the words the platform
/// verifier uses for one. `/CERT|TLS|SSL|SELF_SIGNED|UNABLE_TO_VERIFY/` of the Node code.
fn is_tls_failure(error: &reqwest::Error) -> bool {
    // The error's own text names the URL, and a URL may say "ssl" or "tls" without any TLS being
    // wrong: only the causes below it are read.
    let mut source = error.source();
    while let Some(current) = source {
        if current.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        if let Some(io) = current.downcast_ref::<std::io::Error>() {
            if io
                .get_ref()
                .is_some_and(|inner| inner.downcast_ref::<rustls::Error>().is_some())
            {
                return true;
            }
        }
        let text = current.to_string().to_lowercase();
        if [
            "certificate",
            "tls",
            "ssl",
            "handshake",
            "self-signed",
            "self signed",
        ]
        .iter()
        .any(|word| text.contains(word))
        {
            return true;
        }
        source = current.source();
    }
    false
}

fn classify(error: &reqwest::Error) -> TransportError {
    if is_tls_failure(error) {
        TransportError::Tls
    } else {
        TransportError::Unreachable
    }
}

#[async_trait]
impl ConnectionTransport for HttpTransport {
    async fn post(&self, request: &TransportRequest) -> Result<TransportResponse, TransportError> {
        ensure_crypto_provider();
        let roots = extra_roots(request.extra_ca_certs.clone());
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("ai-bridge");
        if !roots.is_empty() {
            builder = builder.tls_certs_merge(roots);
        }
        let client = builder.build().map_err(|_| TransportError::Unreachable)?;

        // A token with a character a header cannot carry is no connection to test.
        let mut authorization = HeaderValue::from_str(&format!("Bearer {}", request.bearer_token))
            .map_err(|_| TransportError::Unreachable)?;
        authorization.set_sensitive(true);

        let mut response = client
            .post(request.url.clone())
            .header(AUTHORIZATION, authorization)
            .header("anthropic-version", "2023-06-01")
            .header(CONTENT_TYPE, "application/json")
            .body(request.body.clone())
            .send()
            .await
            .map_err(|error| classify(&error))?;

        let status = response.status().as_u16();
        let mut body = Vec::new();
        if response.status().is_success() {
            while let Some(chunk) = response.chunk().await.map_err(|error| classify(&error))? {
                body.extend_from_slice(&chunk);
                if body.len() > BODY_LIMIT {
                    // One byte past the limit says "too large"; the rest is not read.
                    break;
                }
            }
        }
        Ok(TransportResponse { status, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_env::connection::test_connection;
    use crate::user_env::store::ConnectionEnv;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A gateway on the loopback interface (no network): answers every request with `response`
    /// (raw HTTP) and reports the request it read - its head and its body.
    fn gateway(response: String) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            // One request per test, but a redirect target would be a second connection: keep
            // accepting so that a followed redirect would be seen as a second request.
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut raw = Vec::new();
                let mut chunk = [0u8; 4096];
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&raw);
                    if let Some(head_end) = text.find("\r\n\r\n") {
                        let length = text[..head_end]
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if raw.len() >= head_end + 4 + length {
                            break;
                        }
                    }
                }
                let _ = sender.send(String::from_utf8_lossy(&raw).into_owned());
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{address}"), receiver)
    }

    /// A self-signed certificate made for this test (EC P-256, no key kept).
    const TEST_ROOT: &str = "-----BEGIN CERTIFICATE-----
MIIBlDCCATmgAwIBAgIUVNW/ucB0ixiSTO/DaQwH/zi3tCswCgYIKoZIzj0EAwIw
HjEcMBoGA1UEAwwTYWktYnJpZGdlLXRlc3Qtcm9vdDAgFw0yNjEwMjcxODQ4NDda
GA8yMTI2MTAwMzE4NDg0N1owHjEcMBoGA1UEAwwTYWktYnJpZGdlLXRlc3Qtcm9v
dDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABJ9S5dObrsbnB2Gq7/QWd0sg8nKN
ARKIq88xcZLGEzUU1mM+9+QlGiQSPs3qp8/bE1/hVjFAQSh31kTwu1eRRW6jUzBR
MB0GA1UdDgQWBBSeL7eyXMzIYGZp10h9d0mc9nJ+GjAfBgNVHSMEGDAWgBSeL7ey
XMzIYGZp10h9d0mc9nJ+GjAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0kA
MEYCIQDL9CXSLbtrMYrD/3Ko/hp6Cc4m0vh4ZudEbKSgEKcDhAIhAJQyyWt/qCrR
D+4kIB6jWPfST9jMO2Ec6z7Ljd4LikFk
-----END CERTIFICATE-----
";

    // The CLI is a Node program, and Node adds the certificates of NODE_EXTRA_CA_CERTS to the roots
    // it trusts: so does this test of the connection, or a gateway behind the company's CA would
    // work in the CLI and be reported here as a certificate failure.
    #[test]
    fn the_certificates_of_node_extra_ca_certs_are_extra_roots() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("roots.pem");
        // Two in one file, as company bundles are.
        std::fs::write(&bundle, format!("{TEST_ROOT}\n{TEST_ROOT}")).unwrap();
        assert_eq!(extra_roots(Some(bundle.into_os_string())).len(), 2);
    }

    #[test]
    fn a_missing_or_unreadable_extra_roots_file_adds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let garbage = dir.path().join("garbage.pem");
        std::fs::write(&garbage, "this is not a certificate").unwrap();
        assert!(extra_roots(None).is_empty());
        assert!(extra_roots(Some(std::ffi::OsString::new())).is_empty());
        assert!(extra_roots(Some(dir.path().join("absent.pem").into_os_string())).is_empty());
        assert!(extra_roots(Some(garbage.into_os_string())).is_empty());
        // A folder is not a file either.
        assert!(extra_roots(Some(dir.path().as_os_str().to_owned())).is_empty());
    }

    fn json_response(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn env(base_url: &str) -> ConnectionEnv {
        ConnectionEnv {
            auth_token: "fixture-only-token".into(),
            base_url: base_url.into(),
            model: "office-model".into(),
        }
    }

    #[tokio::test]
    async fn sends_the_gateway_prefix_bearer_token_version_and_one_token_body() {
        let message =
            r#"{"type":"message","role":"assistant","content":[{"type":"text","text":"Hi"}]}"#;
        let (base, received) = gateway(json_response("200 OK", message));
        let result =
            test_connection(&env(&format!("{base}/gateway/")), &HttpTransport::new()).await;
        assert_eq!(result.code, "connected");
        assert_eq!(result.http_status, Some(200));

        let request = received.recv_timeout(Duration::from_secs(5)).unwrap();
        let head = request.to_lowercase();
        assert!(
            head.starts_with("post /gateway/v1/messages http/1.1"),
            "{request}"
        );
        assert!(head.contains("authorization: bearer fixture-only-token"));
        assert!(head.contains("anthropic-version: 2023-06-01"));
        assert!(head.contains("content-type: application/json"));
        let body = request.split("\r\n\r\n").nth(1).unwrap();
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "model": "office-model",
                "max_tokens": 1,
                "messages": [{ "role": "user", "content": "." }]
            })
        );
    }

    #[tokio::test]
    async fn classifies_http_statuses_and_never_follows_a_redirect() {
        for (status, code) in [
            ("401 Unauthorized", "unauthorized"),
            ("403 Forbidden", "forbidden"),
            ("404 Not Found", "notFound"),
            ("400 Bad Request", "modelError"),
            ("422 Unprocessable Entity", "modelError"),
            ("429 Too Many Requests", "rateLimited"),
            ("503 Service Unavailable", "serverError"),
        ] {
            let (base, _received) = gateway(json_response(status, "fixture-only-token"));
            let result = test_connection(&env(&base), &HttpTransport::new()).await;
            assert_eq!(result.code, code, "{status}");
        }

        // The Location names a host that must never be contacted: nothing resolves there, and a
        // followed redirect would have been `unreachable` instead of `redirect`.
        let redirect = "HTTP/1.1 302 Found\r\nlocation: http://should-never-be-contacted.invalid/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        let (base, _received) = gateway(redirect.to_owned());
        let result = test_connection(&env(&base), &HttpTransport::new()).await;
        assert_eq!(result.code, "redirect");
        assert_eq!(result.http_status, Some(302));
    }

    #[tokio::test]
    async fn rejects_successful_non_api_and_oversized_responses() {
        let too_big = "x".repeat(65_000);
        for body in [
            "<html>Login</html>",
            "{}",
            r#"{"type":"message","role":"user","content":[]}"#,
            too_big.as_str(),
        ] {
            let (base, _received) = gateway(json_response("200 OK", body));
            let result = test_connection(&env(&base), &HttpTransport::new()).await;
            assert_eq!(result.code, "unexpectedResponse", "{body:.30}");
        }
    }

    #[tokio::test]
    async fn a_closed_port_is_unreachable() {
        // Bind and drop: the port is free and nothing listens on it.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let result = test_connection(
            &env(&format!("http://127.0.0.1:{port}")),
            &HttpTransport::new(),
        )
        .await;
        assert_eq!(result.code, "unreachable");
        assert_eq!(result.http_status, None);
    }

    // A server that speaks plain text where TLS is expected is a handshake failure, which the Node
    // code called `unreachable` for a reset but a TLS error for a protocol one; either way the
    // answer is one of the two and never a panic.
    #[tokio::test]
    async fn https_against_a_plain_text_server_is_a_failure_not_a_panic() {
        let (base, _received) = gateway("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".to_owned());
        let https = base.replacen("http://", "https://", 1);
        let result = test_connection(&env(&https), &HttpTransport::new()).await;
        assert!(
            matches!(result.code, "tlsError" | "unreachable"),
            "{}",
            result.code
        );
    }
}
