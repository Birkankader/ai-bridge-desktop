//! The transport against the real router and services, over real sockets on loopback.

use super::*;
use ai_bridge_core::host::{FileChanged, Host, HostError, HostResult, PickMode, WatchHandle};
use ai_bridge_core::remote::RemoteUpdate;
use ai_bridge_core::services::{AppInfo, Services};
use ai_bridge_core::Paths;
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::http;

const QUICK: Timings = Timings {
    linger: Duration::from_millis(0),
    reap_every: Duration::from_millis(20),
    ping_every: Duration::from_secs(25),
    silence_limit: Duration::from_secs(70),
    body_wait: Duration::from_secs(10),
    connections: 128,
};

/// A host with no desktop: it writes down what it was asked, and listens for real.
struct FakeHost {
    listener: Arc<RemoteListener>,
    router: OnceLock<Arc<Router>>,
    calls: Mutex<Vec<String>>,
}

impl FakeHost {
    fn call(&self, what: &str) -> HostResult<()> {
        self.calls.lock().unwrap().push(what.to_owned());
        Ok(())
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl Host for FakeHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        self.call("open_file")
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        self.call("open_diff_window")
    }
    async fn close_diff_window(&self, _: &str) -> HostResult<()> {
        self.call("close_diff_window")
    }
    async fn watch_file(&self, _: PathBuf, _: FileChanged) -> HostResult<WatchHandle> {
        Ok(WatchHandle::inert())
    }
    async fn open_new_window(&self, _: Option<&str>) -> HostResult<()> {
        self.call("open_new_window")
    }
    async fn open_session(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        self.call("open_session")
    }
    async fn set_window_title(&self, _: &str, _: &str) -> HostResult<()> {
        self.call("set_window_title")
    }
    async fn open_settings(&self, _: Option<&str>, _: Option<&str>) -> HostResult<()> {
        self.call("open_settings")
    }
    async fn open_terminal(&self, _: &str) -> HostResult<()> {
        self.call("open_terminal")
    }
    async fn open_devtools(&self, _: Option<&str>) -> HostResult<()> {
        self.call("open_devtools")
    }
    async fn window_close(&self, _: &str) -> HostResult<()> {
        self.call("window_close")
    }
    async fn reveal_path(&self, _: &str) -> HostResult<()> {
        self.call("reveal_path")
    }
    async fn open_url(&self, _: &str) -> HostResult<()> {
        self.call("open_url")
    }
    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        self.call("pick_files")?;
        Ok(Vec::new())
    }
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        self.call("pick_save_path")?;
        Ok(None)
    }
    async fn show_notification(&self, _: &str, _: &str, _: Option<&str>) -> HostResult<()> {
        self.call("show_notification")
    }
    async fn start_remote_listener(&self, address: SocketAddr) -> HostResult<SocketAddr> {
        let router = self.router.get().expect("the router").clone();
        self.listener
            .start(address, router)
            .await
            .map_err(|error| HostError::Failed(error.to_string()))
    }
    async fn stop_remote_listener(&self) -> HostResult<()> {
        self.listener.stop().await;
        Ok(())
    }
}

/// What the windows would have received.
#[derive(Default)]
struct Windows {
    sent: Mutex<Vec<(String, Envelope)>>,
    broadcasts: Mutex<Vec<Envelope>>,
}

struct WindowSink(Arc<Windows>);

impl Sink for WindowSink {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.0
            .sent
            .lock()
            .unwrap()
            .push((connection.to_owned(), envelope));
        Ok(())
    }
    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        self.0.broadcasts.lock().unwrap().push(envelope);
        Ok(())
    }
}

struct TwoFiles;

impl PageFiles for TwoFiles {
    fn get(&self, path: &str) -> Option<PageFile> {
        match path {
            "/" | "/index.html" | "/sessions/new" => Some(PageFile {
                bytes: b"<html><head><title>x</title></head></html>".to_vec(),
                mime_type: "text/html".into(),
                policy: Some(
                    "default-src 'self'; script-src 'self' 'sha256-abc'; connect-src 'self' ipc: http://ipc.localhost"
                        .into(),
                ),
            }),
            "/assets/app.js" => Some(PageFile {
                bytes: b"console.log(1)".to_vec(),
                mime_type: "text/javascript".into(),
                policy: None,
            }),
            _ => None,
        }
    }
}

struct Rig {
    services: Arc<Services>,
    host: Arc<FakeHost>,
    hub: Arc<RemoteHub>,
    windows: Arc<Windows>,
    _home: tempfile::TempDir,
}

fn rig_with(timings: Timings) -> Rig {
    let home = tempfile::tempdir().unwrap();
    let hub = Arc::new(RemoteHub::default());
    let listener = Arc::new(RemoteListener::with_timings(
        Arc::clone(&hub),
        Arc::new(TwoFiles),
        timings,
    ));
    let host = Arc::new(FakeHost {
        listener,
        router: OnceLock::new(),
        calls: Mutex::new(Vec::new()),
    });
    let windows = Arc::new(Windows::default());
    let sink = Arc::new(RemoteSink::new(
        WindowSink(Arc::clone(&windows)),
        Arc::clone(&hub),
    ));
    let services = Services::new(
        Paths::new(home.path()),
        host.clone(),
        sink,
        AppInfo {
            version: "0.0.0-test".into(),
            client_info: "test".into(),
        },
    );
    let mut router = Router::new(Arc::clone(&services));
    ai_bridge_core::handlers::register_all(&mut router);
    assert!(host.router.set(Arc::new(router)).is_ok());
    Rig {
        services,
        host,
        hub,
        windows,
        _home: home,
    }
}

fn rig() -> Rig {
    rig_with(Timings {
        linger: Duration::from_secs(600),
        ..QUICK
    })
}

impl Rig {
    async fn turn_on(&self) -> SocketAddr {
        self.update(RemoteUpdate {
            enabled: Some(true),
            port: Some(0),
            ..RemoteUpdate::default()
        })
        .await;
        self.services.remote.listening().expect("listening")
    }

    async fn update(&self, update: RemoteUpdate) {
        self.services
            .remote
            .update(self.services.host.as_ref(), update)
            .await
            .unwrap();
    }

    fn token(&self) -> String {
        let (code, _) = self.services.remote.create_pairing_code(false).unwrap();
        self.services.remote.redeem(&code, "phone").unwrap()
    }
}

/// One plain HTTP request, with the headers exactly as given: `(status, headers, body)`.
async fn http(
    address: SocketAddr,
    request_line: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let mut text = format!("{request_line} HTTP/1.1\r\nConnection: close\r\n");
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    let status = head.split(' ').nth(1).unwrap_or("0").parse().unwrap();
    (status, head.to_owned(), body.to_owned())
}

fn host_of(address: SocketAddr) -> String {
    address.to_string()
}

fn origin_of(address: SocketAddr) -> String {
    format!("http://{address}")
}

async fn pair(address: SocketAddr, code: &str) -> (u16, Value) {
    let (host, origin) = (host_of(address), origin_of(address));
    let body = json!({ "code": code, "name": "test phone" }).to_string();
    let (status, _, text) = http(
        address,
        "POST /remote/pair",
        &[
            ("Host", &host),
            ("Origin", &origin),
            ("Content-Type", "application/json"),
        ],
        &body,
    )
    .await;
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

type Client = WebSocketStream<TcpStream>;

/// Open the socket; `Err` is the HTTP status it was refused with.
async fn socket(
    address: SocketAddr,
    client: &str,
    token: Option<&str>,
    host: &str,
    origin: Option<&str>,
) -> Result<Client, u16> {
    let stream = TcpStream::connect(address).await.unwrap();
    let mut request = http::Request::builder()
        .uri(format!("ws://{address}/remote/ws?client={client}"))
        .header("Host", host)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", generate_key());
    if let Some(origin) = origin {
        request = request.header("Origin", origin);
    }
    if let Some(token) = token {
        request = request.header(
            "Sec-WebSocket-Protocol",
            format!("{AUTH_SUBPROTOCOL}, {token}"),
        );
    }
    match tokio_tungstenite::client_async(request.body(()).unwrap(), stream).await {
        Ok((socket, _)) => Ok(socket),
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            Err(response.status().as_u16())
        }
        Err(error) => panic!("the handshake failed: {error}"),
    }
}

async fn open(address: SocketAddr, client: &str, token: &str) -> Client {
    socket(
        address,
        client,
        Some(token),
        &host_of(address),
        Some(&origin_of(address)),
    )
    .await
    .expect("the socket opens")
}

async fn say(client: &mut Client, message: Value) {
    client
        .send(Message::Text(message.to_string().into()))
        .await
        .unwrap();
}

/// The next message on the socket that matches, within five seconds.
async fn next_where(client: &mut Client, wanted: impl Fn(&Value) -> bool) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match client.next().await.expect("the socket is open").unwrap() {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(text.as_str()).unwrap();
                    if wanted(&value) {
                        return value;
                    }
                }
                Message::Close(frame) => panic!("closed: {frame:?}"),
                _ => {}
            }
        }
    })
    .await
    .expect("the message arrives")
}

async fn answer_to(client: &mut Client, request_id: &str) -> Value {
    let id = request_id.to_owned();
    next_where(client, move |value| value["requestId"] == id.as_str()).await
}

/// The code the server closes with, within five seconds.
async fn close_code(client: &mut Client) -> u16 {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match client.next().await {
                Some(Ok(Message::Close(Some(frame)))) => return u16::from(frame.code),
                Some(Ok(_)) => {}
                other => panic!("no close frame: {other:?}"),
            }
        }
    })
    .await
    .expect("the socket closes")
}

async fn wait_until(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..500 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test]
async fn off_means_the_port_is_closed() {
    let rig = rig();
    assert_eq!(rig.services.remote.listening(), None);
    rig.services
        .remote
        .restore(rig.services.host.as_ref())
        .await;
    assert_eq!(rig.services.remote.listening(), None);

    let address = rig.turn_on().await;
    assert!(TcpStream::connect(address).await.is_ok());

    rig.update(RemoteUpdate {
        enabled: Some(false),
        ..RemoteUpdate::default()
    })
    .await;
    assert_eq!(rig.services.remote.listening(), None);
    assert!(TcpStream::connect(address).await.is_err());
}

/// B12: a pairing request that never sent its body held its connection for as long as it liked, and
/// there was no bound on how many connections were served at once.
#[tokio::test]
async fn a_body_that_never_comes_and_too_many_connections_are_let_go() {
    let rig = rig_with(Timings {
        linger: Duration::from_secs(600),
        body_wait: Duration::from_millis(200),
        connections: 4,
        ..QUICK
    });
    let address = rig.turn_on().await;
    let (host, origin) = (host_of(address), origin_of(address));
    let mut answer = vec![0; 1024];

    // Four connections that send nothing hold every place; the fifth is closed at once.
    let mut idle = vec![];
    for _ in 0..4 {
        idle.push(TcpStream::connect(address).await.unwrap());
    }
    let mut extra = TcpStream::connect(address).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), extra.read(&mut answer))
        .await
        .expect("the fifth connection is closed, not kept waiting");
    assert!(matches!(closed, Ok(0) | Err(_)));

    // When they go, their places are free again.
    drop(idle);
    for attempt in 0.. {
        let mut stream = TcpStream::connect(address).await.unwrap();
        let request =
            format!("GET /remote/check HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        let mut answer = Vec::new();
        let served = stream.write_all(request.as_bytes()).await.is_ok()
            && stream.read_to_end(&mut answer).await.is_ok()
            && answer.starts_with(b"HTTP/1.1 401");
        if served {
            break;
        }
        assert!(attempt < 200, "a place never came free");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let mut stream = TcpStream::connect(address).await.unwrap();
    let head = format!(
        "POST /remote/pair HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n\
         Content-Type: application/json\r\nContent-Length: 100\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut answer))
        .await
        .expect("the server answers before the body comes")
        .unwrap();
    assert!(String::from_utf8_lossy(&answer[..read]).starts_with("HTTP/1.1 408"));
}

#[tokio::test]
async fn turning_it_off_closes_the_sockets_too() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut client = open(address, "client-off", &token).await;
    rig.update(RemoteUpdate {
        enabled: Some(false),
        ..RemoteUpdate::default()
    })
    .await;
    assert_eq!(close_code(&mut client).await, CLOSE_TURNED_OFF);
}

#[tokio::test]
async fn no_key_no_socket() {
    let rig = rig();
    let address = rig.turn_on().await;
    let (host, origin) = (host_of(address), origin_of(address));
    assert_eq!(
        socket(address, "client-1", None, &host, Some(&origin))
            .await
            .err(),
        Some(401)
    );
    assert_eq!(
        socket(
            address,
            "client-1",
            Some("0".repeat(64).as_str()),
            &host,
            Some(&origin)
        )
        .await
        .err(),
        Some(401)
    );
    let (status, _, _) = http(address, "GET /remote/check", &[("Host", &host)], "").await;
    assert_eq!(status, 401);
    let token = rig.token();
    let (status, _, _) = http(
        address,
        "GET /remote/check",
        &[("Host", &host), (TOKEN_HEADER, &token)],
        "",
    )
    .await;
    assert_eq!(status, 204);
}

#[tokio::test]
async fn the_key_comes_from_the_code_and_works_once_it_has() {
    let rig = rig();
    let address = rig.turn_on().await;
    let (code, _) = rig.services.remote.create_pairing_code(false).unwrap();
    let (status, body) = pair(address, &code).await;
    assert_eq!(status, 200, "{body}");
    let token = body["token"].as_str().unwrap().to_owned();
    assert_eq!(token.len(), 64);
    let mut client = open(address, "client-1", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    assert_eq!(answer_to(&mut client, "r1").await["type"], "ACK");
    // Used.
    assert_eq!(pair(address, &code).await.1["error"], "no-code");
}

#[tokio::test]
async fn wrong_codes_wait_then_burn_the_code() {
    let rig = rig();
    let address = rig.turn_on().await;
    let (code, _) = rig.services.remote.create_pairing_code(false).unwrap();
    for attempt in 0..4u64 {
        let (status, body) = pair(address, "AAAA-AAAA").await;
        assert_eq!(status, 401, "{body}");
        assert_eq!(body["error"], "wrong");
        assert_eq!(body["attemptsLeft"], 4 - attempt);
        // Too soon: refused without looking, the right code included.
        let (status, body) = pair(address, &code).await;
        assert_eq!(status, 429, "{body}");
        assert_eq!(body["error"], "wait");
        tokio::time::sleep(Duration::from_millis((1000 << attempt) + 50)).await;
    }
    assert_eq!(pair(address, "AAAA-AAAA").await.1["error"], "used-up");
    assert_eq!(pair(address, &code).await.1["error"], "no-code");
}

#[test]
fn an_expired_code_is_answered_as_expired() {
    // The clock is the core's to test (`an_expired_code_is_refused_even_when_it_is_right`).
    let response = pairing_answer(PairingRefusal::Expired);
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let wait = pairing_answer(PairingRefusal::Wait { retry_after_ms: 5 });
    assert_eq!(wait.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn another_origin_is_refused() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let host = host_of(address);
    for origin in [
        "http://evil.example",
        "https://evil.example",
        "null",
        "http://127.0.0.1",
        "http://127.0.0.1:1",
    ] {
        assert_eq!(
            socket(address, "client-1", Some(&token), &host, Some(origin))
                .await
                .err(),
            Some(403),
            "{origin}"
        );
        let (status, _, _) = http(
            address,
            "POST /remote/pair",
            &[
                ("Host", &host),
                ("Origin", origin),
                ("Content-Type", "application/json"),
            ],
            "{}",
        )
        .await;
        assert_eq!(status, 403, "{origin}");
    }
    // A socket and a pairing must say where they come from: a browser always does.
    assert_eq!(
        socket(address, "client-1", Some(&token), &host, None)
            .await
            .err(),
        Some(403)
    );
    let (status, _, _) = http(
        address,
        "POST /remote/pair",
        &[("Host", &host), ("Content-Type", "application/json")],
        "{}",
    )
    .await;
    assert_eq!(status, 403);
}

#[tokio::test]
async fn another_host_is_refused_on_everything() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let evil = format!("evil.example:{}", address.port());
    let origin = format!("http://{evil}");
    assert_eq!(
        socket(address, "client-1", Some(&token), &evil, Some(&origin))
            .await
            .err(),
        Some(403)
    );
    for (line, headers) in [
        ("GET /", vec![("Host", evil.as_str())]),
        ("GET /assets/app.js", vec![("Host", evil.as_str())]),
        (
            "GET /remote/check",
            vec![("Host", evil.as_str()), (TOKEN_HEADER, token.as_str())],
        ),
        (
            "POST /remote/pair",
            vec![
                ("Host", evil.as_str()),
                ("Origin", origin.as_str()),
                ("Content-Type", "application/json"),
            ],
        ),
    ] {
        let (status, _, body) = http(address, line, &headers, "").await;
        assert_eq!(status, 403, "{line}");
        assert!(!body.contains("<html"), "{line}");
    }
}

#[tokio::test]
async fn the_name_the_user_gave_is_accepted_as_the_host() {
    let rig = rig();
    let address = rig.turn_on().await;
    rig.update(RemoteUpdate {
        host_name: Some(Some("pc.tailnet.ts.net".into())),
        ..RemoteUpdate::default()
    })
    .await;
    let address = rig.services.remote.listening().unwrap_or(address);
    let (status, _, _) = http(address, "GET /", &[("Host", "pc.tailnet.ts.net")], "").await;
    assert_eq!(status, 200);
}

/// D11: a device page that loaded again kept the shells its earlier page opened, unseen, until the
/// device reached the limit of shells per window.
#[tokio::test]
async fn a_page_that_loads_again_ends_the_shells_of_the_one_before() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let connection = format!("{CONNECTION_PREFIX}client-shells");
    let client = open(address, "client-shells", &token).await;
    let folder = rig._home.path().to_string_lossy().into_owned();
    let shell = rig
        .services
        .terminals
        .open(&connection, &folder, None, None, 80, 24)
        .unwrap();
    let id = shell["id"].as_str().unwrap().to_owned();
    let alive = || rig.services.terminals.write(&connection, &id, "").is_ok();

    // A socket that drops leaves the connection, and its shells, as they were.
    drop(client);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(alive());

    let _client = open(address, "client-shells", &token).await;
    wait_until("the earlier page's shell ends", || !alive()).await;
}

#[tokio::test]
async fn a_removed_device_is_cut_off() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let id = rig.services.remote.authenticate(&token).unwrap();
    let mut client = open(address, "client-rev", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    answer_to(&mut client, "r1").await;

    assert!(rig.services.remote.delete_device(&id).unwrap());
    assert_eq!(close_code(&mut client).await, CLOSE_REVOKED);

    let (host, origin) = (host_of(address), origin_of(address));
    assert_eq!(
        socket(address, "client-rev", Some(&token), &host, Some(&origin))
            .await
            .err(),
        Some(401)
    );
    let (status, _, _) = http(
        address,
        "GET /remote/check",
        &[("Host", &host), (TOKEN_HEADER, &token)],
        "",
    )
    .await;
    assert_eq!(status, 401);
    // Nothing else is reachable with it either, and the other devices stay.
    let other = rig.token();
    let mut other = open(address, "client-other", &other).await;
    say(
        &mut other,
        json!({ "type": "GET_VERSION", "requestId": "r2", "payload": {} }),
    )
    .await;
    assert_eq!(answer_to(&mut other, "r2").await["type"], "ACK");
}

/// A device removed after its key was checked, while its socket was opening, never reaches the core:
/// not even with the message it sent first. Another paired device works on.
#[tokio::test]
async fn a_device_removed_while_its_socket_opens_never_reaches_the_core() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let id = rig.services.remote.authenticate(&token).unwrap();
    let other = rig.token();
    let (at_gate, resume) = rig.hub.pause_next_activation();
    let mut client = open(address, "client-gone", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    tokio::time::timeout(Duration::from_secs(10), at_gate)
        .await
        .expect("the socket reaches the gate")
        .unwrap();

    assert!(rig.services.remote.delete_device(&id).unwrap());
    resume.send(()).unwrap();
    // The close is the first thing it hears: no answer to its request came before it.
    let first = tokio::time::timeout(Duration::from_secs(5), client.next())
        .await
        .expect("the socket closes");
    match first {
        Some(Ok(Message::Close(Some(frame)))) => assert_eq!(u16::from(frame.code), CLOSE_REVOKED),
        other => panic!("not the close: {other:?}"),
    }
    assert!(!rig.services.connections.contains("remote-client-gone"));
    assert!(!rig.hub.clients().contains_key("remote-client-gone"));

    let mut other = open(address, "client-stays", &other).await;
    say(
        &mut other,
        json!({ "type": "GET_VERSION", "requestId": "r2", "payload": {} }),
    )
    .await;
    assert_eq!(answer_to(&mut other, "r2").await["type"], "ACK");
}

#[tokio::test]
async fn a_message_reaches_the_router_and_its_answer_and_the_pushes_come_back() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut client = open(address, "client-1", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    let answer = answer_to(&mut client, "r1").await;
    assert_eq!(answer["type"], "ACK");
    assert_eq!(answer["payload"]["pluginVersion"], "0.0.0-test");
    assert!(rig.services.connections.contains("remote-client-1"));

    // A broadcast reaches the device and the windows.
    rig.services
        .broadcast(MessageType::SETTINGS_CHANGED, Map::new());
    next_where(&mut client, |value| value["type"] == "SETTINGS_CHANGED").await;
    assert_eq!(
        rig.windows
            .broadcasts
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind == "SETTINGS_CHANGED")
            .count(),
        1
    );

    // What is meant for this device's connection goes to it alone, and what is meant for a window
    // does not reach it.
    rig.services
        .sink
        .send_to(
            "main",
            Envelope::to_connection("FOR_THE_WINDOW", Map::new(), None),
        )
        .unwrap();
    rig.services
        .sink
        .send_to(
            "remote-client-1",
            Envelope::to_connection("FOR_THE_DEVICE", Map::new(), None),
        )
        .unwrap();
    let got = next_where(&mut client, |value| {
        value["type"] == "FOR_THE_DEVICE" || value["type"] == "FOR_THE_WINDOW"
    })
    .await;
    assert_eq!(got["type"], "FOR_THE_DEVICE");
    let sent = rig.windows.sent.lock().unwrap();
    assert!(sent
        .iter()
        .any(|(to, e)| to == "main" && e.kind == "FOR_THE_WINDOW"));
    assert!(sent.iter().all(|(_, e)| e.kind != "FOR_THE_DEVICE"));
    // Its own answer never went to a window either.
    assert!(sent
        .iter()
        .all(|(to, _)| !to.starts_with(CONNECTION_PREFIX)));
}

#[tokio::test]
async fn desktop_actions_are_refused_with_a_reason_and_nothing_opens() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut client = open(address, "client-1", &token).await;
    for (kind, word) in [
        ("WINDOW_CLOSE", "window"),
        ("OPEN_DEV_TOOLS", "window"),
        ("PICK_FILES", "dialog"),
        ("OPEN_FOLDER_DIALOG", "dialog"),
        ("EXPORT_CHAT", "dialog"),
        ("OPEN_NEW_TAB", "desktop"),
        ("OPEN_SESSION", "desktop"),
        ("OPEN_URL", "desktop"),
        ("OPEN_FILE", "desktop"),
        ("REVEAL_PATH", "desktop"),
        ("INSTALL_UPDATE", "update"),
        ("CREATE_REMOTE_PAIRING_CODE", "manage"),
        ("DELETE_REMOTE_DEVICE", "manage"),
        ("UPDATE_REMOTE_ACCESS", "manage"),
    ] {
        say(
            &mut client,
            json!({
                "type": kind,
                "requestId": kind,
                "payload": { "sessionId": "s", "url": "https://example.com", "path": "/x", "filePath": "/x", "enabled": false, "id": "x" }
            }),
        )
        .await;
        let answer = answer_to(&mut client, kind).await;
        assert_eq!(answer["type"], "ERROR", "{kind}");
        assert_eq!(answer["payload"]["refused"], word, "{kind}");
        assert!(!answer["payload"]["error"].as_str().unwrap().is_empty());
    }
    // Fire and forget: it does not happen, and there is nobody to answer. The next one proves the
    // queue moved past it.
    say(
        &mut client,
        json!({ "type": "SHOW_NOTIFICATION", "payload": { "title": "t", "body": "b" } }),
    )
    .await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "after", "payload": {} }),
    )
    .await;
    answer_to(&mut client, "after").await;
    assert_eq!(rig.host.calls(), Vec::<String>::new());
    assert!(rig.services.remote.listening().is_some(), "still on");
}

#[tokio::test]
async fn an_approval_answer_gets_through_to_the_router() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut client = open(address, "client-1", &token).await;
    say(
        &mut client,
        json!({ "type": "ANSWER_NATIVE_TASK_PERMISSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    let answer = answer_to(&mut client, "r1").await;
    // No such question exists here, which the handler says: it was not stopped on the way.
    assert!(answer["payload"].get("refused").is_none(), "{answer}");
}

#[tokio::test]
async fn a_socket_that_drops_does_not_end_a_turn() {
    let rig = rig_with(QUICK);
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut client = open(address, "client-turn", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    answer_to(&mut client, "r1").await;
    let connection = "remote-client-turn";
    let sessions = &rig.services.sessions;
    sessions.get_or_create_session("the-turn", Some("/p"));
    sessions.subscribe(connection, "the-turn", Some("/p"));
    sessions.set_streaming("the-turn", true);

    drop(client);
    // Linger is zero and the reaper runs every 20 ms: long enough for it to have looked many times.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.services.connections.contains(connection));
    assert_eq!(
        sessions.subscribed_session(connection).as_deref(),
        Some("the-turn"),
        "still subscribed, so the session has no reason to end"
    );

    // The turn ends: now the connection may go.
    sessions.set_streaming("the-turn", false);
    wait_until("the reaper to let it go", || {
        !rig.services.connections.contains(connection)
    })
    .await;
    assert_eq!(sessions.subscribed_session(connection), None);
}

#[tokio::test]
async fn a_removed_device_keeps_its_turn_until_it_ends() {
    let rig = rig_with(QUICK);
    let address = rig.turn_on().await;
    let token = rig.token();
    let id = rig.services.remote.authenticate(&token).unwrap();
    let mut client = open(address, "client-gone", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    answer_to(&mut client, "r1").await;
    let connection = "remote-client-gone";
    let sessions = &rig.services.sessions;
    sessions.get_or_create_session("the-turn", Some("/p"));
    sessions.subscribe(connection, "the-turn", Some("/p"));
    sessions.set_streaming("the-turn", true);

    rig.services.remote.delete_device(&id).unwrap();
    assert_eq!(close_code(&mut client).await, CLOSE_REVOKED);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(rig.services.connections.contains(connection));

    sessions.set_streaming("the-turn", false);
    wait_until("the reaper to let it go", || {
        !rig.services.connections.contains(connection)
    })
    .await;
}

#[tokio::test]
async fn the_page_that_returns_gets_its_connection_back() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut client = open(address, "client-back", &token).await;
    say(
        &mut client,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    answer_to(&mut client, "r1").await;
    let connection = "remote-client-back";
    rig.services
        .sessions
        .subscribe(connection, "a-chat", Some("/p"));
    drop(client);
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut client = open(address, "client-back", &token).await;
    assert_eq!(
        rig.services
            .sessions
            .subscribed_session(connection)
            .as_deref(),
        Some("a-chat")
    );
    rig.services
        .sink
        .send_to(
            connection,
            Envelope::to_connection("HELLO", Map::new(), None),
        )
        .unwrap();
    next_where(&mut client, |value| value["type"] == "HELLO").await;
}

#[tokio::test]
async fn a_second_page_with_the_same_name_takes_over_and_another_device_cannot() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let mut first = open(address, "client-dup", &token).await;
    let mut second = open(address, "client-dup", &token).await;
    assert_eq!(close_code(&mut first).await, CLOSE_TAKEN_OVER);
    say(
        &mut second,
        json!({ "type": "GET_VERSION", "requestId": "r1", "payload": {} }),
    )
    .await;
    assert_eq!(answer_to(&mut second, "r1").await["type"], "ACK");

    let other = rig.token();
    let (host, origin) = (host_of(address), origin_of(address));
    assert_eq!(
        socket(address, "client-dup", Some(&other), &host, Some(&origin))
            .await
            .err(),
        Some(409)
    );
}

#[tokio::test]
async fn a_name_that_is_not_a_name_is_refused() {
    let rig = rig();
    let address = rig.turn_on().await;
    let token = rig.token();
    let (host, origin) = (host_of(address), origin_of(address));
    for client in ["short", "with%20space", "../../up"] {
        assert_eq!(
            socket(address, client, Some(&token), &host, Some(&origin))
                .await
                .err(),
            Some(400),
            "{client}"
        );
    }
}

#[tokio::test]
async fn the_page_says_where_it_is_and_may_reach_only_this_socket() {
    let rig = rig();
    let address = rig.turn_on().await;
    let host = host_of(address);
    let (status, head, body) = http(address, "GET /", &[("Host", &host)], "").await;
    assert_eq!(status, 200);
    assert!(body.contains(PAGE_MARKER), "{body}");
    let head = head.to_ascii_lowercase();
    assert!(head.contains("x-frame-options: deny"), "{head}");
    assert!(head.contains("frame-ancestors 'none'"), "{head}");
    assert!(
        head.contains(&format!("connect-src 'self' ws://{host} wss://{host}")),
        "{head}"
    );
    assert!(!head.contains("ipc:"), "{head}");
    assert!(
        head.contains("'sha256-abc'"),
        "the inline script's hash stays: {head}"
    );

    let (status, head, body) = http(address, "GET /assets/app.js", &[("Host", &host)], "").await;
    assert_eq!(status, 200);
    assert_eq!(body, "console.log(1)");
    assert!(head.contains("immutable"), "{head}");

    let (status, _, _) = http(address, "GET /../secret", &[("Host", &host)], "").await;
    assert_eq!(status, 404);
    let (status, _, _) = http(address, "GET /missing", &[("Host", &host)], "").await;
    assert_eq!(status, 404);
    let (status, _, _) = http(address, "PUT /", &[("Host", &host)], "").await;
    assert_eq!(status, 405);
}

#[test]
fn a_page_that_cannot_keep_up_loses_its_socket_not_the_apps_memory() {
    let hub = RemoteHub::default();
    let (outgoing, _messages) = mpsc::unbounded_channel();
    let queued = Arc::new(AtomicUsize::new(0));
    let (kill, killed) = watch::channel(None);
    hub.attach(
        "remote-slow",
        "device",
        false,
        outgoing,
        Arc::clone(&queued),
        kill,
    );
    let big = Envelope::to_connection(
        "BIG",
        [(
            "text".to_owned(),
            Value::String("x".repeat(QUEUE_LIMIT / 2)),
        )]
        .into_iter()
        .collect(),
        None,
    );
    hub.send("remote-slow", &big).unwrap();
    assert_eq!(*killed.borrow(), None);
    hub.send("remote-slow", &big).unwrap();
    hub.send("remote-slow", &big).unwrap();
    assert_eq!(*killed.borrow(), Some(CLOSE_TOO_SLOW));
    assert!(queued.load(Ordering::Relaxed) <= QUEUE_LIMIT);
}

#[test]
fn nothing_is_serialized_while_no_page_is_connected() {
    let hub = RemoteHub::default();
    assert!(!hub.has_sockets());
    assert!(hub.broadcast(&Envelope::broadcast("X", Map::new())).is_ok());
}

#[test]
fn the_key_is_read_from_beside_the_marker_only() {
    assert_eq!(subprotocol_token("ai-bridge-auth, abc"), Some("abc"));
    assert_eq!(subprotocol_token("abc, ai-bridge-auth"), Some("abc"));
    assert_eq!(subprotocol_token("abc"), None);
    assert_eq!(subprotocol_token("ai-bridge-auth"), None);
    assert_eq!(subprotocol_token(""), None);
}

#[test]
fn only_this_page_is_the_same_origin() {
    assert!(same_origin("http://192.168.1.5:47830", "192.168.1.5:47830"));
    assert!(same_origin("https://PC.ts.net", "pc.ts.net"));
    assert!(!same_origin("http://192.168.1.5", "192.168.1.5:47830"));
    assert!(!same_origin(
        "http://192.168.1.5:47830.evil.example",
        "192.168.1.5:47830"
    ));
    assert!(!same_origin("null", "192.168.1.5:47830"));
}

#[tokio::test]
async fn a_device_with_hidden_contents_gets_names_and_no_text() {
    let rig = rig();
    let address = rig.turn_on().await;
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("keys.txt"), "launch codes 4711\n").unwrap();
    let folder = project.path().to_string_lossy().into_owned();
    let remote = &rig.services.remote;
    let (code, _) = remote.create_pairing_code(true).unwrap();
    let hidden = remote.redeem(&code, "phone").unwrap();
    let full = rig.token();
    let mut phone = open(address, "client-1", &hidden).await;
    let mut laptop = open(address, "client-2", &full).await;

    // The page hears it before anything else.
    let first = next_where(&mut phone, |_| true).await;
    assert_eq!(first["type"], "REMOTE_CONTENT_HIDDEN");

    let ask = json!({ "type": "READ_PROJECT_FILE", "requestId": "r1",
        "payload": { "workingDir": folder, "path": "keys.txt" } });
    say(&mut phone, ask.clone()).await;
    say(&mut laptop, ask).await;
    let on_laptop = answer_to(&mut laptop, "r1").await.to_string();
    assert!(on_laptop.contains("4711"), "{on_laptop}");
    let on_phone = answer_to(&mut phone, "r1").await;
    assert_eq!(on_phone["type"], "ACK", "{on_phone}");
    assert!(!on_phone.to_string().contains("4711"), "{on_phone}");

    // A push to everybody is hidden from the one and not from the other.
    let mut pushed = Map::new();
    pushed.insert("content".into(), "launch codes 4711".into());
    rig.services.broadcast(MessageType::NOTES_CHANGED, pushed);
    let seen = next_where(&mut laptop, |value| value["type"] == "NOTES_CHANGED").await;
    assert_eq!(seen["payload"]["content"], "launch codes 4711");
    let seen = next_where(&mut phone, |value| value["type"] == "NOTES_CHANGED").await;
    assert!(!seen.to_string().contains("4711"), "{seen}");

    // No shell, with the word the page translates.
    say(
        &mut phone,
        json!({ "type": "TERMINAL_OPEN", "requestId": "r2", "payload": { "workingDir": folder } }),
    )
    .await;
    let refused = answer_to(&mut phone, "r2").await;
    assert_eq!(refused["type"], "ERROR");
    assert_eq!(refused["payload"]["refused"], "content");

    // The page that comes back on the same connection is still such a device.
    drop(phone);
    let mut phone = open(address, "client-1", &hidden).await;
    let first = next_where(&mut phone, |_| true).await;
    assert_eq!(first["type"], "REMOTE_CONTENT_HIDDEN");
}
