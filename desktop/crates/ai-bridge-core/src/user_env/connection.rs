//! The connection test of the Connection page (`TEST_CONNECTION`).
//!
//! Ports `backend/src/core/features/test-connection.ts` and its tests
//! (`features/__tests__/test-connection.test.ts`).
//!
//! One Messages request with a one-token answer, sent to the gateway the user configured, with the
//! token they configured - the same request Claude makes, so the verdict is the CLI's:
//!
//! * the endpoint is the base URL with `/v1/messages` appended, keeping any gateway path prefix. A
//!   pasted `/v1` or endpoint is NOT silently rewritten (`https://x/v1` tests `https://x/v1/v1/messages`);
//! * a base URL with credentials, a query or a fragment is refused: it would put a secret in a URL;
//! * redirects are not followed - the answer is `redirect` - so the token never leaves for a host
//!   the user did not name;
//! * a generic 200 / HTML login page is not proof of an Anthropic connection: the body must be an
//!   assistant `message`. It is read bounded, and server-controlled text is never returned (it may
//!   echo the authorization header).
//!
//! The HTTP exchange itself is behind [`ConnectionTransport`] so the classification is tested without
//! a network; [`super::http::HttpTransport`] is the real one.

use super::store::ConnectionEnv;
use async_trait::async_trait;
use std::time::Duration;
use url::Url;

/// `setTimeout(() => controller.abort(), 12_000)`: the whole exchange, body included.
pub const TEST_TIMEOUT: Duration = Duration::from_secs(12);

/// The body is read up to this many bytes (`bytes > 64_000`).
pub const BODY_LIMIT: usize = 64_000;

/// Whether `text` is empty after JavaScript's `trim()` (which also strips U+FEFF and keeps U+0085).
fn is_js_blank(text: &str) -> bool {
    js_trim(text).is_empty()
}

fn js_trim(text: &str) -> &str {
    let space = |c: char| {
        matches!(
            c,
            '\u{9}'..='\u{d}'
                | ' '
                | '\u{a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    };
    text.trim_matches(space)
}

/// The URL the connection is tested against, or `None` when the base URL cannot be used.
pub fn connection_endpoint(base_url: &str) -> Option<Url> {
    let mut url = Url::parse(js_trim(base_url)).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some_and(|password| !password.is_empty())
        // `url.search` / `url.hash` are empty for a bare `?` / `#`.
        || url.query().is_some_and(|query| !query.is_empty())
        || url.fragment().is_some_and(|fragment| !fragment.is_empty())
    {
        return None;
    }
    // Same base-URL contract as Claude: /v1/messages is appended, preserving gateway path prefixes.
    let path = format!("{}/v1/messages", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Some(url)
}

/// What the test calls the gateway with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportRequest {
    pub url: Url,
    /// Sent as `Authorization: Bearer <token>`.
    pub bearer_token: String,
    /// The JSON body, sent with `content-type: application/json` and `anthropic-version`.
    pub body: String,
    /// The PEM file `NODE_EXTRA_CA_CERTS` names for the CLI this test stands for, whose
    /// certificates are trusted besides the system's. The caller decides where the CLI would get it
    /// (its settings or its environment); the transport reads no environment of its own.
    pub extra_ca_certs: Option<std::ffi::OsString>,
}

/// What came back: the status, and the start of the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportResponse {
    pub status: u16,
    /// At most [`BODY_LIMIT`] + 1 bytes: one more than the limit is how a body that is too large is
    /// told from one that just fits. May be left empty when the status alone decides the verdict.
    pub body: Vec<u8>,
}

/// Why no response came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    /// The server's certificate or the TLS handshake was refused.
    Tls,
    /// Anything else: DNS, refused, reset, malformed answer.
    Unreachable,
}

#[async_trait]
pub trait ConnectionTransport: Send + Sync {
    /// POST. Redirects are NOT followed (a 3xx is returned as it is).
    async fn post(&self, request: &TransportRequest) -> Result<TransportResponse, TransportError>;
}

/// `ConnectionTestResult`: `{ code, httpStatus? }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionTestResult {
    pub code: &'static str,
    pub http_status: Option<u16>,
}

impl ConnectionTestResult {
    fn code(code: &'static str) -> Self {
        Self {
            code,
            http_status: None,
        }
    }

    fn with_status(code: &'static str, status: u16) -> Self {
        Self {
            code,
            http_status: Some(status),
        }
    }
}

/// The verdict for a status that is not a success, `None` for a 2xx.
fn status_code(status: u16) -> Option<&'static str> {
    Some(match status {
        300..=399 => "redirect",
        401 => "unauthorized",
        403 => "forbidden",
        404 => "notFound",
        400 | 422 => "modelError",
        429 => "rateLimited",
        500.. => "serverError",
        200..=299 => return None,
        _ => "unexpectedResponse",
    })
}

/// A successful answer is an assistant `message` object: `type === 'message'`, `role ===
/// 'assistant'` and a `content` array.
fn is_assistant_message(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    // A TextDecoder drops a leading byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let Ok(message) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    message.get("type").and_then(|v| v.as_str()) == Some("message")
        && message.get("role").and_then(|v| v.as_str()) == Some("assistant")
        && message.get("content").is_some_and(|v| v.is_array())
}

/// The request body Claude's first call would carry, at its smallest.
fn request_body(model: &str) -> String {
    serde_json::json!({
        "model": model,
        "max_tokens": 1,
        "messages": [{ "role": "user", "content": "." }],
    })
    .to_string()
}

/// [`test_connection_trusting`] with the system's roots alone.
pub async fn test_connection(
    values: &ConnectionEnv,
    transport: &dyn ConnectionTransport,
) -> ConnectionTestResult {
    test_connection_trusting(values, None, transport).await
}

/// Test `values` against the gateway they describe, trusting the certificates of the PEM file
/// `extra_ca_certs` besides the system's (the CLI's `NODE_EXTRA_CA_CERTS`). Validates before
/// touching the network.
pub async fn test_connection_trusting(
    values: &ConnectionEnv,
    extra_ca_certs: Option<std::ffi::OsString>,
    transport: &dyn ConnectionTransport,
) -> ConnectionTestResult {
    let Some(url) = connection_endpoint(&values.base_url) else {
        return ConnectionTestResult::code("invalidUrl");
    };
    if is_js_blank(&values.auth_token) || values.auth_token.contains(['\r', '\n', '\0']) {
        return ConnectionTestResult::code("missingToken");
    }
    if is_js_blank(&values.model) {
        return ConnectionTestResult::code("missingModel");
    }

    let request = TransportRequest {
        url,
        bearer_token: values.auth_token.clone(),
        body: request_body(&values.model),
        extra_ca_certs,
    };
    let response = match tokio::time::timeout(TEST_TIMEOUT, transport.post(&request)).await {
        Err(_elapsed) => return ConnectionTestResult::code("timeout"),
        Ok(Err(TransportError::Tls)) => return ConnectionTestResult::code("tlsError"),
        Ok(Err(TransportError::Unreachable)) => return ConnectionTestResult::code("unreachable"),
        Ok(Ok(response)) => response,
    };

    let status = response.status;
    if let Some(code) = status_code(status) {
        return ConnectionTestResult::with_status(code, status);
    }
    // A generic 200 / HTML landing page is not proof of an Anthropic connection. Bound the body and
    // never return server-controlled text (it may echo auth).
    if response.body.len() > BODY_LIMIT || !is_assistant_message(&response.body) {
        return ConnectionTestResult::with_status("unexpectedResponse", status);
    }
    ConnectionTestResult::with_status("connected", status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn env(base_url: &str) -> ConnectionEnv {
        ConnectionEnv {
            auth_token: "fixture-only-token".into(),
            base_url: base_url.into(),
            model: "office-model".into(),
        }
    }

    /// A gateway that answers as scripted and remembers what it was asked.
    struct Scripted {
        answer: Mutex<Option<Result<TransportResponse, TransportError>>>,
        seen: Mutex<Vec<TransportRequest>>,
    }

    impl Scripted {
        fn answering(status: u16, body: &str) -> Self {
            Self::from(Ok(TransportResponse {
                status,
                body: body.as_bytes().to_vec(),
            }))
        }

        fn from(answer: Result<TransportResponse, TransportError>) -> Self {
            Self {
                answer: Mutex::new(Some(answer)),
                seen: Mutex::default(),
            }
        }
    }

    #[async_trait]
    impl ConnectionTransport for Scripted {
        async fn post(
            &self,
            request: &TransportRequest,
        ) -> Result<TransportResponse, TransportError> {
            self.seen.lock().unwrap().push(request.clone());
            self.answer.lock().unwrap().take().expect("one request")
        }
    }

    fn message() -> String {
        r#"{"type":"message","role":"assistant","content":[{"type":"text","text":"Hi"}]}"#.into()
    }

    #[tokio::test]
    async fn uses_the_exact_gateway_prefix_bearer_token_and_model_with_a_one_token_request() {
        let gateway = Scripted::answering(200, &message());
        let result = test_connection(&env("https://gw.example/gateway/"), &gateway).await;
        assert_eq!(
            result,
            ConnectionTestResult {
                code: "connected",
                http_status: Some(200)
            }
        );
        let seen = gateway.seen.lock().unwrap();
        assert_eq!(
            seen[0].url.as_str(),
            "https://gw.example/gateway/v1/messages"
        );
        assert_eq!(seen[0].bearer_token, "fixture-only-token");
        let body: serde_json::Value = serde_json::from_str(&seen[0].body).unwrap();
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
    async fn classifies_each_http_status_without_returning_server_text() {
        for (status, code) in [
            (401, "unauthorized"),
            (403, "forbidden"),
            (404, "notFound"),
            (400, "modelError"),
            (422, "modelError"),
            (429, "rateLimited"),
            (503, "serverError"),
            (302, "redirect"),
            (402, "unexpectedResponse"),
            (418, "unexpectedResponse"),
        ] {
            // The body echoes the token, as a gateway that logs its input might.
            let gateway = Scripted::answering(status, "fixture-only-token");
            let result = test_connection(&env("https://gw.example"), &gateway).await;
            assert_eq!(
                result,
                ConnectionTestResult {
                    code,
                    http_status: Some(status)
                },
                "HTTP {status}"
            );
        }
    }

    #[tokio::test]
    async fn rejects_successful_non_api_and_oversized_responses() {
        let too_big = "x".repeat(65_000);
        for body in [
            "<html>Login</html>",
            "{}",
            r#"{"type":"message","role":"user","content":[]}"#,
            r#"{"type":"message","role":"assistant","content":"text"}"#,
            "",
            too_big.as_str(),
        ] {
            let gateway = Scripted::answering(200, body);
            let result = test_connection(&env("https://gw.example"), &gateway).await;
            assert_eq!(result.code, "unexpectedResponse", "{body:.40}");
            assert_eq!(result.http_status, Some(200));
        }
    }

    #[tokio::test]
    async fn a_body_of_exactly_the_limit_is_still_read() {
        // A valid message padded to 64_000 bytes with trailing whitespace.
        let mut body = message();
        body.push_str(&" ".repeat(BODY_LIMIT - body.len()));
        assert_eq!(body.len(), BODY_LIMIT);
        let gateway = Scripted::answering(200, &body);
        let result = test_connection(&env("https://gw.example"), &gateway).await;
        assert_eq!(result.code, "connected");

        body.push(' ');
        let gateway = Scripted::answering(200, &body);
        let result = test_connection(&env("https://gw.example"), &gateway).await;
        assert_eq!(result.code, "unexpectedResponse");
    }

    #[tokio::test]
    async fn a_byte_order_mark_before_the_message_is_dropped_like_a_text_decoder_does() {
        let mut body = vec![0xEF, 0xBB, 0xBF];
        body.extend_from_slice(message().as_bytes());
        let gateway = Scripted::from(Ok(TransportResponse { status: 200, body }));
        let result = test_connection(&env("https://gw.example"), &gateway).await;
        assert_eq!(result.code, "connected");
    }

    #[test]
    fn rejects_an_invalid_base_url() {
        for url in [
            "file:///private/file",
            "https://user:password@example.com",
            "https://user@example.com",
            "https://example.com/?token=secret",
            "https://example.com/#x",
            "not a url",
            "",
            "ftp://example.com",
        ] {
            assert!(connection_endpoint(url).is_none(), "{url}");
        }
    }

    // `url.search` and `url.hash` are empty strings for a bare `?` / `#`, which are falsy.
    #[test]
    fn a_bare_question_mark_or_hash_is_no_query_and_no_fragment() {
        assert!(connection_endpoint("https://example.com/?").is_some());
        assert!(connection_endpoint("https://example.com/#").is_some());
        assert!(connection_endpoint("https://:@example.com").is_some());
    }

    #[test]
    fn does_not_silently_correct_v1_and_tests_the_same_endpoint_claude_would_use() {
        assert_eq!(
            connection_endpoint("https://example.com/v1")
                .unwrap()
                .path(),
            "/v1/v1/messages"
        );
        assert_eq!(
            connection_endpoint("  https://example.com  ")
                .unwrap()
                .as_str(),
            "https://example.com/v1/messages"
        );
        // Trailing slashes, however many, are dropped before the endpoint is appended.
        assert_eq!(
            connection_endpoint("https://example.com/a//")
                .unwrap()
                .path(),
            "/a/v1/messages"
        );
        assert_eq!(
            connection_endpoint("http://127.0.0.1:8080/gateway")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:8080/gateway/v1/messages"
        );
    }

    #[tokio::test]
    async fn validates_missing_credentials_and_model_before_calling_the_network() {
        struct Forbidden;
        #[async_trait]
        impl ConnectionTransport for Forbidden {
            async fn post(
                &self,
                _: &TransportRequest,
            ) -> Result<TransportResponse, TransportError> {
                panic!("the network must not be called");
            }
        }

        let mut values = env("https://example.com");
        values.auth_token.clear();
        assert_eq!(
            test_connection(&values, &Forbidden).await.code,
            "missingToken"
        );
        values.auth_token = " \u{feff}\t".into();
        assert_eq!(
            test_connection(&values, &Forbidden).await.code,
            "missingToken"
        );
        values.auth_token = "tok\nen".into();
        assert_eq!(
            test_connection(&values, &Forbidden).await.code,
            "missingToken"
        );
        values.auth_token = "tok\0en".into();
        assert_eq!(
            test_connection(&values, &Forbidden).await.code,
            "missingToken"
        );

        let mut values = env("https://example.com");
        values.model = "  ".into();
        assert_eq!(
            test_connection(&values, &Forbidden).await.code,
            "missingModel"
        );

        assert_eq!(
            test_connection(&env("not a url"), &Forbidden).await.code,
            "invalidUrl"
        );
        // The order of the checks: the URL first.
        let mut values = env("not a url");
        values.auth_token.clear();
        values.model.clear();
        assert_eq!(
            test_connection(&values, &Forbidden).await.code,
            "invalidUrl"
        );
    }

    #[tokio::test]
    async fn the_result_has_no_status_when_nothing_answered() {
        let gateway = Scripted::from(Err(TransportError::Unreachable));
        let result = test_connection(&env("https://gw.example"), &gateway).await;
        assert_eq!(result, ConnectionTestResult::code("unreachable"));
        let gateway = Scripted::from(Err(TransportError::Tls));
        let result = test_connection(&env("https://gw.example"), &gateway).await;
        assert_eq!(result, ConnectionTestResult::code("tlsError"));
    }

    // 12 seconds for the whole exchange; paused time makes the wait instant.
    #[tokio::test(start_paused = true)]
    async fn bounds_a_hanging_connection() {
        struct Hangs;
        #[async_trait]
        impl ConnectionTransport for Hangs {
            async fn post(
                &self,
                _: &TransportRequest,
            ) -> Result<TransportResponse, TransportError> {
                std::future::pending().await
            }
        }
        let result = test_connection(&env("https://gw.example"), &Hangs).await;
        assert_eq!(result, ConnectionTestResult::code("timeout"));
    }
}
