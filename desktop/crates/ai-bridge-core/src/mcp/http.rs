//! The HTTP the MCP screens need: one shared client, and a small `GET` seam.
//!
//! The Node code used the global `fetch` for the registry search and for the URL probe of a failing
//! server, and the MCP SDK's own transports for `tools/list`. Here one `reqwest` client (rustls on
//! the `ring` provider, the platform's certificate store) serves all of them.
//!
//! [`HttpGet`] is the seam the registry search and the probe are written against, so their tests
//! need no network (and the real implementation is tested against a local socket).

use async_trait::async_trait;
use std::sync::OnceLock;
use std::time::Duration;

/// The process-wide client. Built on first use: installing the crypto provider and loading the
/// platform's certificates costs something, and most sessions never open an MCP screen.
pub fn client() -> &'static reqwest::Client {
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

/// What a `GET` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    /// `res.statusText`: the reason phrase ("Not Found"), empty when the status has none.
    pub status_text: String,
    /// The body as text; empty when the caller asked not to read it.
    pub body: String,
}

impl HttpReply {
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Why a `GET` produced no reply, in the terms the probe words them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpFailure {
    /// The time allowed ran out (Node's `AbortError`).
    TimedOut,
    /// Nothing listens at the address (`ECONNREFUSED`).
    ConnectionRefused,
    /// The host name does not resolve (`ENOTFOUND` / `getaddrinfo`).
    HostNotFound,
    /// Anything else, with the most specific message the stack gave.
    Other(String),
}

#[async_trait]
pub trait HttpGet: Send + Sync {
    /// `GET url` with an `Accept` header, following redirects, within `timeout` (headers and, when
    /// `read_body`, the whole body). A body that is not read is left unread: an event stream would
    /// never end.
    async fn get(
        &self,
        url: &str,
        accept: &str,
        read_body: bool,
        timeout: Duration,
    ) -> Result<HttpReply, HttpFailure>;
}

/// [`HttpGet`] over the shared client.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReqwestGet;

#[async_trait]
impl HttpGet for ReqwestGet {
    async fn get(
        &self,
        url: &str,
        accept: &str,
        read_body: bool,
        timeout: Duration,
    ) -> Result<HttpReply, HttpFailure> {
        let parsed = url::Url::parse(url).map_err(|_| HttpFailure::Other("Invalid URL".into()))?;
        let attempt = async {
            let response = client()
                .get(parsed)
                .header(reqwest::header::ACCEPT, accept)
                .send()
                .await
                .map_err(|error| classify(&error))?;
            let status = response.status();
            let body = if read_body {
                let bytes = response.bytes().await.map_err(|error| classify(&error))?;
                String::from_utf8_lossy(&bytes).into_owned()
            } else {
                String::new()
            };
            Ok(HttpReply {
                status: status.as_u16(),
                status_text: status.canonical_reason().unwrap_or("").to_owned(),
                body,
            })
        };
        match tokio::time::timeout(timeout, attempt).await {
            Ok(result) => result,
            Err(_) => Err(HttpFailure::TimedOut),
        }
    }
}

/// Read a transport error the way the probe's messages need it: refused, unknown host, timeout, or
/// the deepest message of the chain.
pub fn classify(error: &reqwest::Error) -> HttpFailure {
    let mut messages: Vec<String> = Vec::new();
    let mut refused = false;
    let mut current: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(link) = current {
        if let Some(io) = link.downcast_ref::<std::io::Error>() {
            refused |= io.kind() == std::io::ErrorKind::ConnectionRefused;
        }
        messages.push(link.to_string());
        current = link.source();
    }
    classify_chain(error.is_timeout(), refused, &messages)
}

/// [`classify`] on what it found: whether the stack called it a timeout, whether an I/O error of
/// the chain was a refused connection, and the messages of the chain from the outermost in.
pub fn classify_chain(timed_out: bool, refused: bool, messages: &[String]) -> HttpFailure {
    if timed_out {
        return HttpFailure::TimedOut;
    }
    if refused {
        return HttpFailure::ConnectionRefused;
    }
    let joined = messages.join(" | ").to_lowercase();
    const UNKNOWN_HOST: [&str; 6] = [
        "dns error",
        "failed to lookup",
        "no such host",
        "name or service not known",
        "nodename nor servname",
        "no address associated",
    ];
    if UNKNOWN_HOST.iter().any(|needle| joined.contains(needle)) {
        return HttpFailure::HostNotFound;
    }
    HttpFailure::Other(
        messages
            .last()
            .cloned()
            .unwrap_or_else(|| "Connection failed".to_owned()),
    )
}

#[cfg(test)]
pub(crate) mod testing {
    //! A tiny HTTP/1.1 server for tests: one thread, one connection at a time, no dependencies.

    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// What the server saw.
    #[derive(Debug, Clone, Default)]
    pub struct SeenRequest {
        pub method: String,
        pub path: String,
        pub headers: Vec<(String, String)>,
        pub body: String,
    }

    impl SeenRequest {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }
    }

    /// The answer to one request: a status line, headers and a body. A `delay` keeps the client
    /// waiting before the first byte.
    pub struct Answer {
        pub status: u16,
        pub reason: &'static str,
        pub headers: Vec<(String, String)>,
        pub body: String,
        pub delay_ms: u64,
    }

    impl Answer {
        pub fn json(status: u16, reason: &'static str, body: &str) -> Self {
            Self {
                status,
                reason,
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: body.to_owned(),
                delay_ms: 0,
            }
        }

        pub fn text(status: u16, reason: &'static str, body: &str) -> Self {
            Self {
                status,
                reason,
                headers: vec![("Content-Type".into(), "text/plain".into())],
                body: body.to_owned(),
                delay_ms: 0,
            }
        }

        pub fn event_stream(body: &str) -> Self {
            Self {
                status: 200,
                reason: "OK",
                headers: vec![("Content-Type".into(), "text/event-stream".into())],
                body: body.to_owned(),
                delay_ms: 0,
            }
        }
    }

    pub type Responder = dyn Fn(&SeenRequest) -> Answer + Send + Sync;

    pub struct TestServer {
        pub base: String,
        pub requests: Arc<Mutex<Vec<SeenRequest>>>,
    }

    impl TestServer {
        pub fn requests(&self) -> Vec<SeenRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    /// Serve on a free local port until the test process ends.
    pub fn serve(responder: Arc<Responder>) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests: Arc<Mutex<Vec<SeenRequest>>> = Arc::default();
        let seen = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let responder = Arc::clone(&responder);
                let seen = Arc::clone(&seen);
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                        return;
                    }
                    let mut parts = request_line.split_whitespace();
                    let method = parts.next().unwrap_or("").to_owned();
                    let path = parts.next().unwrap_or("").to_owned();
                    let mut headers = Vec::new();
                    let mut length = 0usize;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            break;
                        }
                        let line = line.trim_end();
                        if line.is_empty() {
                            break;
                        }
                        if let Some((name, value)) = line.split_once(':') {
                            if name.eq_ignore_ascii_case("content-length") {
                                length = value.trim().parse().unwrap_or(0);
                            }
                            headers.push((name.trim().to_owned(), value.trim().to_owned()));
                        }
                    }
                    let mut body = vec![0u8; length];
                    let _ = reader.read_exact(&mut body);
                    let request = SeenRequest {
                        method,
                        path,
                        headers,
                        body: String::from_utf8_lossy(&body).into_owned(),
                    };
                    seen.lock().unwrap().push(request.clone());
                    let answer = responder(&request);
                    if answer.delay_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(answer.delay_ms));
                    }
                    let mut head = format!("HTTP/1.1 {} {}\r\n", answer.status, answer.reason);
                    for (name, value) in &answer.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str(&format!(
                        "Content-Length: {}\r\nConnection: close\r\n\r\n",
                        answer.body.len()
                    ));
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(answer.body.as_bytes());
                    let _ = stream.flush();
                });
            }
        });
        TestServer { base, requests }
    }

    /// A port nothing listens on.
    pub fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::sync::Arc;

    const SECOND: Duration = Duration::from_secs(1);

    #[tokio::test]
    async fn a_reply_carries_the_status_the_reason_and_the_body() {
        let server = serve(Arc::new(|_| Answer::text(404, "Not Found", "nope")));
        let reply = ReqwestGet
            .get(
                &format!("{}/x", server.base),
                "application/json",
                true,
                5 * SECOND,
            )
            .await
            .unwrap();
        assert_eq!(reply.status, 404);
        assert_eq!(reply.status_text, "Not Found");
        assert_eq!(reply.body, "nope");
        assert!(!reply.is_ok());
        let seen = &server.requests()[0];
        assert_eq!(seen.method, "GET");
        assert_eq!(seen.path, "/x");
        assert_eq!(seen.header("accept"), Some("application/json"));
    }

    #[tokio::test]
    async fn an_unread_body_is_left_alone() {
        let server = serve(Arc::new(|_| Answer::event_stream("data: 1\n\n")));
        let reply = ReqwestGet
            .get(&server.base, "text/event-stream", false, 5 * SECOND)
            .await
            .unwrap();
        assert!(reply.is_ok());
        assert_eq!(reply.body, "");
    }

    #[tokio::test]
    async fn a_closed_port_is_a_refused_connection() {
        let port = closed_port();
        let failure = ReqwestGet
            .get(
                &format!("http://127.0.0.1:{port}/"),
                "*/*",
                false,
                5 * SECOND,
            )
            .await
            .unwrap_err();
        assert_eq!(failure, HttpFailure::ConnectionRefused);
    }

    #[test]
    fn the_messages_of_the_stack_are_read_as_the_causes_the_probe_names() {
        let chain =
            |messages: &[&str]| messages.iter().map(|m| (*m).to_owned()).collect::<Vec<_>>();
        // What hyper/reqwest print on each platform when the name does not resolve.
        for text in [
            "dns error: failed to lookup address information: No such host is known. (os error 11001)",
            "dns error: failed to lookup address information: Name or service not known",
            "dns error: failed to lookup address information: nodename nor servname provided, or not known",
        ] {
            assert_eq!(
                classify_chain(false, false, &chain(&["error sending request for url (http://x/)", "client error (Connect)", text])),
                HttpFailure::HostNotFound,
                "{text}"
            );
        }
        assert_eq!(
            classify_chain(
                false,
                true,
                &chain(&["error sending request", "tcp connect error: refused"])
            ),
            HttpFailure::ConnectionRefused
        );
        assert_eq!(
            classify_chain(true, false, &chain(&["operation timed out"])),
            HttpFailure::TimedOut
        );
        assert_eq!(
            classify_chain(
                false,
                false,
                &chain(&["error sending request", "connection reset by peer"])
            ),
            HttpFailure::Other("connection reset by peer".into())
        );
        assert_eq!(
            classify_chain(false, false, &[]),
            HttpFailure::Other("Connection failed".into())
        );
    }

    #[tokio::test]
    async fn a_server_that_does_not_answer_in_time_is_a_timeout() {
        let server = serve(Arc::new(|_| Answer {
            delay_ms: 1_500,
            ..Answer::text(200, "OK", "late")
        }));
        let failure = ReqwestGet
            .get(&server.base, "*/*", true, Duration::from_millis(200))
            .await
            .unwrap_err();
        assert_eq!(failure, HttpFailure::TimedOut);
    }

    #[tokio::test]
    async fn text_that_is_not_a_url_is_reported_as_an_invalid_url() {
        let failure = ReqwestGet
            .get("not a url", "*/*", false, SECOND)
            .await
            .unwrap_err();
        assert_eq!(failure, HttpFailure::Other("Invalid URL".into()));
    }
}
