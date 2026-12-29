//! The transport for a paired device: HTTP and one WebSocket per page, in this process.
//!
//! It is `ipc.rs` for a browser on another device: the same envelopes reach the same router, and the
//! same pushes come back. What is allowed and who is paired is decided in `ai_bridge_core::remote`;
//! this file only applies it. Nothing here runs until the user turns access on in Settings: with it
//! off there is no socket, and the sink passes everything to the windows as before.
//!
//! * Every request must name this machine in `Host`, against DNS rebinding, and a request that says
//!   where it came from must come from here (`Origin`), against other sites. A WebSocket and a
//!   pairing must say.
//! * `GET /*` serves the page, which holds nothing of the user's. `POST /remote/pair` exchanges the
//!   one-time code for a key. `GET /remote/check` tells a page whether its key still works, because a
//!   browser does not let a page read why a WebSocket was refused. `GET /remote/ws` is the socket.
//! * The key travels in `Sec-WebSocket-Protocol` and in a request header, never in a URL.
//!
//! A socket that drops does not disconnect its connection: the last subscriber leaving ends a session
//! after a short grace, and a phone going to sleep must not end a turn. The connection stays
//! subscribed and parked. The same page takes it back when it returns, and it goes away only once no
//! turn runs behind it ([`RemoteHub::parked`], `reap`).

use ai_bridge_core::remote::{
    connection_is_busy, refusal, PairingRefusal, AUTH_SUBPROTOCOL, CONNECTION_PREFIX, TOKEN_HEADER,
};
use ai_bridge_core::remote_content::{ContentFilter, Verdict, REFUSED_WORD};
use ai_bridge_core::{Envelope, MessageType, Router, Sink, SinkError};
use bytes::Bytes;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch, Semaphore};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tokio_tungstenite::WebSocketStream;

#[cfg(test)]
mod tests;

/// The close codes the page acts on (`RemoteConnector.ts`).
const CLOSE_NORMAL: u16 = 1000;
const CLOSE_TURNED_OFF: u16 = 1001;
/// The device was removed: the page forgets its key and asks for a code.
const CLOSE_REVOKED: u16 = 4401;
/// The page could not keep up and has missed pushes: it reconnects and reads everything again.
const CLOSE_TOO_SLOW: u16 = 4408;
/// The same page opened again elsewhere (a duplicated tab): this one takes a connection of its own.
const CLOSE_TAKEN_OVER: u16 = 4409;

const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const PAIR_BODY_LIMIT: usize = 4096;
/// Same as a pasted image or a long journal page. A browser sends a message as one frame.
const MESSAGE_LIMIT: usize = 64 * 1024 * 1024;
/// Pushes waiting for a slow page. Past this the socket goes, and the page reads again when it returns:
/// the alternative is the app's memory, or a window waiting for a phone.
const QUEUE_LIMIT: usize = 64 * 1024 * 1024;
/// The name of the page's connection, minted by the page. Not a secret; it is bound to one device.
const CLIENT_ID_LENGTH: std::ops::RangeInclusive<usize> = 8..=64;

/// The tag that tells the page it was served here. Same origin as the page, so no other site can set it.
const PAGE_MARKER: &str = r#"<meta name="ai-bridge-remote" content="1">"#;
/// For a page Tauri gave no policy for (a development build). It is `tauri.conf.json`'s, without IPC.
const PAGE_POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; media-src 'self' data: blob:; worker-src 'self' blob:; frame-src 'self' https://www.youtube-nocookie.com";

/// How long things take. Tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// How long a parked connection with no turn behind it waits for its page.
    pub linger: Duration,
    pub reap_every: Duration,
    pub ping_every: Duration,
    /// Nothing heard for this long, a pong included, and the socket is taken for dead.
    pub silence_limit: Duration,
    /// How long a pairing request may take to send its body, so one that never does lets go.
    pub body_wait: Duration,
    /// Connections served at once. One past it is closed when it arrives; a page holds one socket and
    /// a few requests at a time.
    pub connections: usize,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            linger: Duration::from_secs(10 * 60),
            reap_every: Duration::from_secs(30),
            ping_every: Duration::from_secs(25),
            silence_limit: Duration::from_secs(70),
            body_wait: Duration::from_secs(10),
            connections: 128,
        }
    }
}

/// One file of the page.
pub struct PageFile {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub policy: Option<String>,
}

/// Where the page comes from: the files built into the app.
pub trait PageFiles: Send + Sync {
    fn get(&self, path: &str) -> Option<PageFile>;
}

pub struct TauriPageFiles {
    app: AppHandle,
}

impl TauriPageFiles {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl PageFiles for TauriPageFiles {
    fn get(&self, path: &str) -> Option<PageFile> {
        let asset = self.app.asset_resolver().get(path.to_owned())?;
        Some(PageFile {
            bytes: asset.bytes,
            mime_type: asset.mime_type,
            policy: asset.csp_header,
        })
    }
}

/// An open socket, as the hub sees it.
struct Socket {
    generation: u64,
    outgoing: mpsc::UnboundedSender<Utf8Bytes>,
    queued: Arc<AtomicUsize>,
    /// Holds the close code once the socket has to go.
    kill: watch::Sender<Option<u16>>,
}

impl Socket {
    fn push(&self, text: Utf8Bytes) {
        let size = text.len();
        if self.queued.fetch_add(size, Ordering::Relaxed) + size > QUEUE_LIMIT {
            self.queued.fetch_sub(size, Ordering::Relaxed);
            self.kill.send_replace(Some(CLOSE_TOO_SLOW));
            return;
        }
        if self.outgoing.send(text).is_err() {
            self.queued.fetch_sub(size, Ordering::Relaxed);
        }
    }
}

struct Client {
    device: String,
    /// Present on a device that does not see contents. Held while its message is filtered and queued,
    /// so that messages leave in the order they were filtered.
    filter: Option<Arc<Mutex<ContentFilter>>>,
    socket: Option<Socket>,
    parked_at: Instant,
}

/// The connections of paired devices, with their sockets while they have one.
#[derive(Default)]
pub struct RemoteHub {
    clients: Mutex<HashMap<String, Client>>,
    generations: AtomicU64,
    /// Tests hold the next socket here, after its key was checked and before its connection is
    /// active: `(reached, resume)`.
    #[cfg(test)]
    activation_gate: Mutex<Option<ActivationGate>>,
}

#[cfg(test)]
type ActivationGate = (
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
);

impl RemoteHub {
    /// Hold the next socket before its connection becomes active. The first receiver says it got
    /// there; sending on the second lets it go on.
    #[cfg(test)]
    fn pause_next_activation(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (reached, at_gate) = tokio::sync::oneshot::channel();
        let (resume, resumed) = tokio::sync::oneshot::channel();
        *self
            .activation_gate
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some((reached, resumed));
        (at_gate, resume)
    }

    #[cfg(test)]
    async fn before_activation(&self) {
        let gate = self
            .activation_gate
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some((reached, resumed)) = gate {
            let _ = reached.send(());
            let _ = resumed.await;
        }
    }

    fn clients(&self) -> MutexGuard<'_, HashMap<String, Client>> {
        self.clients.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Serialized here once, outside the lock. No socket is open most of the time, and then nothing
    /// costs anything.
    fn serialize(envelope: &Envelope) -> Result<Utf8Bytes, SinkError> {
        serde_json::to_string(envelope)
            .map(Utf8Bytes::from)
            .map_err(|error| SinkError(error.to_string()))
    }

    fn send(&self, connection: &str, envelope: &Envelope) -> Result<(), SinkError> {
        let filter = match self.clients().get(connection) {
            Some(client) => client.filter.clone(),
            None => return Ok(()),
        };
        if let Some(filter) = filter {
            return self.send_filtered(connection, &filter, envelope);
        }
        self.push(connection, Self::serialize(envelope)?);
        Ok(())
    }

    fn push(&self, connection: &str, text: Utf8Bytes) {
        if let Some(socket) = self
            .clients()
            .get(connection)
            .and_then(|client| client.socket.as_ref())
        {
            socket.push(text);
        }
    }

    /// The only way anything reaches a device that does not see contents. A connection without a
    /// socket still follows what goes by, so that the page finds the filter where the chat is.
    fn send_filtered(
        &self,
        connection: &str,
        filter: &Mutex<ContentFilter>,
        envelope: &Envelope,
    ) -> Result<(), SinkError> {
        let mut filter = filter.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(shown) = filter.outgoing(envelope) {
            self.push(connection, Self::serialize(&shown)?);
        }
        Ok(())
    }

    fn filter(&self, connection: &str) -> Option<Arc<Mutex<ContentFilter>>> {
        self.clients()
            .get(connection)
            .and_then(|client| client.filter.clone())
    }

    fn has_sockets(&self) -> bool {
        self.clients()
            .values()
            .any(|client| client.socket.is_some())
    }

    fn broadcast(&self, envelope: &Envelope) -> Result<(), SinkError> {
        if !self.has_sockets() {
            return Ok(());
        }
        let mut filtered = Vec::new();
        let mut text = None;
        for (connection, client) in self.clients().iter() {
            let Some(socket) = &client.socket else {
                continue;
            };
            if let Some(filter) = &client.filter {
                filtered.push((connection.clone(), Arc::clone(filter)));
                continue;
            }
            if text.is_none() {
                text = Some(Self::serialize(envelope)?);
            }
            if let Some(text) = &text {
                socket.push(text.clone());
            }
        }
        for (connection, filter) in filtered {
            self.send_filtered(&connection, &filter, envelope)?;
        }
        Ok(())
    }

    /// Whether this connection belongs to a device other than `device`. A page cannot take over what
    /// another device has, even when it knows the name.
    fn belongs_to_another(&self, connection: &str, device: &str) -> bool {
        self.clients()
            .get(connection)
            .is_some_and(|client| client.device != device)
    }

    /// The page is here, with a socket. One that had this connection is told to go.
    fn attach(
        &self,
        connection: &str,
        device: &str,
        content_hidden: bool,
        outgoing: mpsc::UnboundedSender<Utf8Bytes>,
        queued: Arc<AtomicUsize>,
        kill: watch::Sender<Option<u16>>,
    ) -> u64 {
        let generation = self.generations.fetch_add(1, Ordering::Relaxed);
        let socket = Socket {
            generation,
            outgoing,
            queued,
            kill,
        };
        let mut clients = self.clients();
        let client = clients
            .entry(connection.to_owned())
            .or_insert_with(|| Client {
                device: device.to_owned(),
                filter: content_hidden.then(Arc::default),
                socket: None,
                parked_at: Instant::now(),
            });
        if let Some(earlier) = client.socket.replace(socket) {
            earlier.kill.send_replace(Some(CLOSE_TAKEN_OVER));
        }
        generation
    }

    /// The socket is gone, unless a newer one has already taken its place.
    fn park(&self, connection: &str, generation: u64) {
        if let Some(client) = self.clients().get_mut(connection) {
            if client
                .socket
                .as_ref()
                .is_some_and(|socket| socket.generation == generation)
            {
                client.socket = None;
                client.parked_at = Instant::now();
            }
        }
    }

    /// `(connection, device, how long)` of those without a socket.
    fn parked(&self) -> Vec<(String, String, Duration)> {
        self.clients()
            .iter()
            .filter(|(_, client)| client.socket.is_none())
            .map(|(connection, client)| {
                (
                    connection.clone(),
                    client.device.clone(),
                    client.parked_at.elapsed(),
                )
            })
            .collect()
    }

    /// Forget a connection, when its page has still not come back.
    fn forget_parked(&self, connection: &str) -> bool {
        let mut clients = self.clients();
        if clients.get(connection).is_some_and(|c| c.socket.is_none()) {
            clients.remove(connection);
            return true;
        }
        false
    }
}

/// [`Sink`] over the windows and the paired devices. A window's label never has the prefix.
pub struct RemoteSink<S> {
    windows: S,
    hub: Arc<RemoteHub>,
}

impl<S> RemoteSink<S> {
    pub fn new(windows: S, hub: Arc<RemoteHub>) -> Self {
        Self { windows, hub }
    }
}

impl<S: Sink> Sink for RemoteSink<S> {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        if connection.starts_with(CONNECTION_PREFIX) {
            return self.hub.send(connection, &envelope);
        }
        self.windows.send_to(connection, envelope)
    }

    fn broadcast(&self, envelope: Envelope) -> Result<(), SinkError> {
        let devices = self.hub.broadcast(&envelope);
        self.windows.broadcast(envelope).and(devices)
    }
}

struct Running {
    stop: watch::Sender<bool>,
    accept: JoinHandle<()>,
}

/// What every request needs.
struct Shared {
    router: Arc<Router>,
    hub: Arc<RemoteHub>,
    files: Arc<dyn PageFiles>,
    timings: Timings,
    stop: watch::Receiver<bool>,
}

/// The listener, with what it needs before there is one.
pub struct RemoteListener {
    hub: Arc<RemoteHub>,
    files: Arc<dyn PageFiles>,
    timings: Timings,
    running: tokio::sync::Mutex<Option<Running>>,
    reaper: Mutex<Option<JoinHandle<()>>>,
}

impl RemoteListener {
    pub fn new(hub: Arc<RemoteHub>, files: Arc<dyn PageFiles>) -> Self {
        Self::with_timings(hub, files, Timings::default())
    }

    pub fn with_timings(hub: Arc<RemoteHub>, files: Arc<dyn PageFiles>, timings: Timings) -> Self {
        Self {
            hub,
            files,
            timings,
            running: tokio::sync::Mutex::new(None),
            reaper: Mutex::new(None),
        }
    }

    /// Listen on exactly `address`. The router comes in here because it is built after the host.
    pub async fn start(&self, address: SocketAddr, router: Arc<Router>) -> io::Result<SocketAddr> {
        let mut running = self.running.lock().await;
        stop_running(&mut running).await;
        let listener = TcpListener::bind(address).await?;
        let bound = listener.local_addr()?;
        let (stop, stopped) = watch::channel(false);
        let shared = Arc::new(Shared {
            router: Arc::clone(&router),
            hub: Arc::clone(&self.hub),
            files: Arc::clone(&self.files),
            timings: self.timings,
            stop: stopped,
        });
        let accept = tokio::spawn(accept_connections(listener, shared));
        *running = Some(Running { stop, accept });
        // It outlives the listener: turning access off leaves connections parked behind running turns.
        let mut reaper = self.reaper.lock().unwrap_or_else(|p| p.into_inner());
        if reaper.is_none() {
            let (hub, timings) = (Arc::clone(&self.hub), self.timings);
            *reaper = Some(tokio::spawn(async move {
                let mut tick = tokio::time::interval(timings.reap_every);
                loop {
                    tick.tick().await;
                    reap(&router, &hub, timings.linger);
                }
            }));
        }
        tracing::info!(address = %bound, "listening for other devices");
        Ok(bound)
    }

    /// Close the port and every socket. Returns when nothing listens any more.
    pub async fn stop(&self) {
        stop_running(&mut *self.running.lock().await).await;
    }
}

async fn stop_running(running: &mut Option<Running>) {
    if let Some(running) = running.take() {
        running.stop.send_replace(true);
        let _ = running.accept.await;
        tracing::info!("stopped listening for other devices");
    }
}

/// A connection parked with no turn behind it leaves after a while, a removed device's at once. One
/// with a turn stays for as long as the turn runs, whatever happened to the device.
fn reap(router: &Arc<Router>, hub: &RemoteHub, linger: Duration) {
    let services = router.services();
    for (connection, device, parked_for) in hub.parked() {
        if connection_is_busy(services, &connection) {
            continue;
        }
        let removed = !services.remote.device_exists(&device);
        if (removed || parked_for >= linger) && hub.forget_parked(&connection) {
            router.disconnect(&connection);
        }
    }
}

async fn accept_connections(listener: TcpListener, shared: Arc<Shared>) {
    let mut stop = shared.stop.clone();
    // On a network address anyone who can reach the port can open connections; they are bounded, so
    // they cannot use up the app's file handles and memory.
    let slots = Arc::new(Semaphore::new(shared.timings.connections));
    loop {
        tokio::select! {
            _ = stop.changed() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => match Arc::clone(&slots).try_acquire_owned() {
                    Ok(slot) => {
                        let shared = Arc::clone(&shared);
                        tokio::spawn(async move {
                            serve_connection(stream, shared).await;
                            drop(slot);
                        });
                    }
                    Err(_) => tracing::debug!(%peer, "too many connections; closed one"),
                },
                Err(error) => {
                    // Out of file handles, say. Waiting beats spinning, and it costs nothing else.
                    tracing::warn!(%error, "could not accept a connection");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            },
        }
    }
}

async fn serve_connection(stream: TcpStream, shared: Arc<Shared>) {
    let mut stop = shared.stop.clone();
    let service = service_fn(move |request| {
        let shared = Arc::clone(&shared);
        async move { Ok::<_, Infallible>(respond(request, shared).await) }
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_TIMEOUT)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    tokio::pin!(connection);
    tokio::select! {
        _ = &mut connection => {}
        _ = stop.changed() => {}
    }
}

type Answer = Response<Full<Bytes>>;

fn answer(status: StatusCode, body: impl Into<Bytes>) -> Answer {
    let mut response = Response::new(Full::new(body.into()));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    response
}

fn json_answer(status: StatusCode, body: Value) -> Answer {
    let mut response = answer(status, body.to_string());
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn refused(status: StatusCode, word: &str) -> Answer {
    json_answer(status, json!({ "error": word }))
}

fn header_text(request: &Request<Incoming>, name: impl header::AsHeaderName) -> Option<&str> {
    request.headers().get(name).and_then(|v| v.to_str().ok())
}

/// `Origin` is exactly this page: the scheme it can be reached by (a proxy may add TLS) and the `Host`
/// that has already been checked.
fn same_origin(origin: &str, host: &str) -> bool {
    let origin = origin.to_ascii_lowercase();
    let host = host.trim().to_ascii_lowercase();
    origin == format!("http://{host}") || origin == format!("https://{host}")
}

async fn respond(request: Request<Incoming>, shared: Arc<Shared>) -> Answer {
    let remote = &shared.router.services().remote;
    let Some(host) = header_text(&request, header::HOST).map(str::to_owned) else {
        return refused(StatusCode::FORBIDDEN, "host");
    };
    if !remote.allows_host(&host) {
        return refused(StatusCode::FORBIDDEN, "host");
    }
    let origin = header_text(&request, header::ORIGIN).map(str::to_owned);
    if origin.as_deref().is_some_and(|o| !same_origin(o, &host)) {
        return refused(StatusCode::FORBIDDEN, "origin");
    }
    match (request.method(), request.uri().path()) {
        (&Method::POST, "/remote/pair") if origin.is_some() => pair(request, &shared).await,
        (&Method::GET, "/remote/ws") if origin.is_some() => open_socket(request, shared),
        (_, "/remote/pair" | "/remote/ws") => refused(StatusCode::FORBIDDEN, "origin"),
        (&Method::GET, "/remote/check") => {
            let token = header_text(&request, TOKEN_HEADER).unwrap_or("");
            if remote.authenticate(token).is_some() {
                answer(StatusCode::NO_CONTENT, Bytes::new())
            } else {
                refused(StatusCode::UNAUTHORIZED, "token")
            }
        }
        (&Method::GET, path) => page(&shared, path, &host, false),
        (&Method::HEAD, path) => page(&shared, path, &host, true),
        _ => refused(StatusCode::METHOD_NOT_ALLOWED, "method"),
    }
}

/// The page files, with the marker that tells the page where it is and a policy that lets it reach
/// this socket and nothing else. They hold nothing of the user's, so they need no key: a device with no
/// key has to see the box to type the code into.
fn page(shared: &Shared, path: &str, host: &str, head_only: bool) -> Answer {
    if path.split('/').any(|part| part == "..") {
        return refused(StatusCode::NOT_FOUND, "file");
    }
    let Some(file) = shared.files.get(path) else {
        return refused(StatusCode::NOT_FOUND, "file");
    };
    let is_html = file.mime_type.starts_with("text/html");
    let bytes = if is_html {
        String::from_utf8_lossy(&file.bytes)
            .replacen("<head>", &format!("<head>{PAGE_MARKER}"), 1)
            .into_bytes()
    } else {
        file.bytes
    };
    let mut response = answer(StatusCode::OK, if head_only { Vec::new() } else { bytes });
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&file.mime_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    let hashed = path.starts_with("/assets/");
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if hashed {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    if is_html {
        let policy = page_policy(file.policy.as_deref().unwrap_or(PAGE_POLICY), host);
        if let Ok(value) = HeaderValue::from_str(&policy) {
            headers.insert(header::CONTENT_SECURITY_POLICY, value);
        }
    }
    response
}

/// Tauri's policy for the page (it holds the hash of the inline script), with its IPC targets taken out.
fn page_policy(policy: &str, host: &str) -> String {
    let mut rules: Vec<String> = policy
        .split(';')
        .map(str::trim)
        .filter(|rule| !rule.is_empty() && !rule.starts_with("connect-src"))
        .map(str::to_owned)
        .collect();
    rules.push(format!("connect-src 'self' ws://{host} wss://{host}"));
    rules.push("frame-ancestors 'none'".into());
    rules.join("; ")
}

/// The answer to a refused code.
fn pairing_answer(refusal: PairingRefusal) -> Answer {
    match refusal {
        PairingRefusal::NoCode => refused(StatusCode::UNAUTHORIZED, "no-code"),
        PairingRefusal::Expired => refused(StatusCode::UNAUTHORIZED, "expired"),
        PairingRefusal::UsedUp => refused(StatusCode::UNAUTHORIZED, "used-up"),
        PairingRefusal::Wrong {
            attempts_left,
            retry_after_ms,
        } => json_answer(
            StatusCode::UNAUTHORIZED,
            json!({ "error": "wrong", "attemptsLeft": attempts_left, "retryAfterMs": retry_after_ms }),
        ),
        PairingRefusal::Wait { retry_after_ms } => json_answer(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "error": "wait", "retryAfterMs": retry_after_ms }),
        ),
        PairingRefusal::Unsaved(reason) => {
            tracing::error!(%reason, "could not save a new device");
            refused(StatusCode::INTERNAL_SERVER_ERROR, "unsaved")
        }
    }
}

async fn pair(request: Request<Incoming>, shared: &Shared) -> Answer {
    let is_json = header_text(&request, header::CONTENT_TYPE)
        .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("application/json"));
    if !is_json {
        return refused(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json");
    }
    let body = Limited::new(request.into_body(), PAIR_BODY_LIMIT).collect();
    let Ok(body) = tokio::time::timeout(shared.timings.body_wait, body).await else {
        return refused(StatusCode::REQUEST_TIMEOUT, "slow");
    };
    let Ok(body) = body else {
        return refused(StatusCode::PAYLOAD_TOO_LARGE, "size");
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body.to_bytes()) else {
        return refused(StatusCode::BAD_REQUEST, "json");
    };
    let code = body.get("code").and_then(Value::as_str).unwrap_or("");
    let name = body.get("name").and_then(Value::as_str).unwrap_or("");
    match shared.router.services().remote.redeem(code, name) {
        Ok(token) => {
            tracing::info!("a device was paired");
            json_answer(StatusCode::OK, json!({ "token": token }))
        }
        Err(refusal) => {
            if !matches!(
                refusal,
                PairingRefusal::Wait { .. } | PairingRefusal::NoCode
            ) {
                tracing::warn!("a pairing code was refused");
            }
            pairing_answer(refusal)
        }
    }
}

/// The key from `Sec-WebSocket-Protocol: ai-bridge-auth, <key>`.
fn subprotocol_token(header: &str) -> Option<&str> {
    let mut parts = header.split(',').map(str::trim).filter(|p| !p.is_empty());
    if !parts.clone().any(|part| part == AUTH_SUBPROTOCOL) {
        return None;
    }
    parts.find(|part| *part != AUTH_SUBPROTOCOL)
}

fn client_id(query: Option<&str>) -> Option<&str> {
    let id = query?
        .split('&')
        .find_map(|pair| pair.strip_prefix("client="))?;
    let valid = CLIENT_ID_LENGTH.contains(&id.len())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    valid.then_some(id)
}

fn open_socket(mut request: Request<Incoming>, shared: Arc<Shared>) -> Answer {
    let services = shared.router.services();
    // Watched from before the key is checked: a device removed at any moment after the check, while
    // the socket upgrades, is seen when the connection would become active.
    let revoked = services.remote.watch_revoked();
    let token = header_text(&request, header::SEC_WEBSOCKET_PROTOCOL).and_then(subprotocol_token);
    let Some(device) = token.and_then(|token| services.remote.authenticate(token)) else {
        return refused(StatusCode::UNAUTHORIZED, "token");
    };
    let Some(client) = client_id(request.uri().query()) else {
        return refused(StatusCode::BAD_REQUEST, "client");
    };
    let connection = format!("{CONNECTION_PREFIX}{client}");
    if shared.hub.belongs_to_another(&connection, &device) {
        return refused(StatusCode::CONFLICT, "client");
    }
    let is_websocket = header_text(&request, header::UPGRADE)
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    let key = header_text(&request, header::SEC_WEBSOCKET_KEY).map(str::to_owned);
    let (true, Some(key)) = (is_websocket, key) else {
        return refused(StatusCode::BAD_REQUEST, "websocket");
    };
    let upgrade = hyper::upgrade::on(&mut request);
    let accept = derive_accept_key(key.as_bytes());
    tokio::spawn(async move {
        match upgrade.await {
            Ok(upgraded) => {
                let config = WebSocketConfig::default()
                    .max_message_size(Some(MESSAGE_LIMIT))
                    .max_frame_size(Some(MESSAGE_LIMIT));
                let socket = WebSocketStream::from_raw_socket(
                    TokioIo::new(upgraded),
                    Role::Server,
                    Some(config),
                )
                .await;
                run_socket(socket, shared, connection, device, revoked).await;
            }
            Err(error) => tracing::debug!(%error, "a socket did not open"),
        }
    });
    let mut response = answer(StatusCode::SWITCHING_PROTOCOLS, Bytes::new());
    let headers = response.headers_mut();
    headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    headers.insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static(AUTH_SUBPROTOCOL),
    );
    if let Ok(accept) = HeaderValue::from_str(&accept) {
        headers.insert(header::SEC_WEBSOCKET_ACCEPT, accept);
    }
    response
}

type Upgraded = TokioIo<hyper::upgrade::Upgraded>;

/// One message from the page. The same call `ipc_message` makes, after the one thing that differs: what
/// would happen out of sight on the desktop is answered with why not. A request gets the refusal; a
/// fire-and-forget message (a notification, a window's "I have painted") just does not happen.
fn deliver(shared: &Shared, connection: &str, text: &str) {
    let envelope = serde_json::from_str::<Value>(text)
        .map_err(|error| error.to_string())
        .and_then(|value| Envelope::from_value(value).map_err(|error| error.to_string()));
    let mut envelope = match envelope {
        Ok(envelope) => envelope,
        Err(error) => {
            tracing::debug!(connection, %error, "a device sent something that is not a message");
            return;
        }
    };
    if let Some((word, reason)) = refusal(&envelope.kind) {
        tracing::debug!(connection, kind = %envelope.kind, "refused for a device");
        refuse(shared, connection, &envelope, reason, Some(word));
        return;
    }
    if let Some(filter) = shared.hub.filter(connection) {
        let looked = filter
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .incoming(&mut envelope);
        if let Verdict::Refuse(reason, told) = looked {
            tracing::debug!(connection, kind = %envelope.kind, "refused: contents are hidden");
            let word = told.then_some(REFUSED_WORD);
            refuse(shared, connection, &envelope, reason, word);
            return;
        }
    }
    shared.router.receive(connection, envelope);
}

/// Answer a request with why not. `word` is the one the page tells the user in its own language.
fn refuse(
    shared: &Shared,
    connection: &str,
    envelope: &Envelope,
    reason: &str,
    word: Option<&str>,
) {
    let Some(id) = &envelope.request_id else {
        return;
    };
    let mut payload = Map::new();
    payload.insert("requestId".into(), id.clone().into());
    payload.insert("error".into(), reason.into());
    if let Some(word) = word {
        payload.insert("refused".into(), word.into());
    }
    let answer = Envelope::to_connection(MessageType::ERROR, payload, None);
    if let Err(error) = shared.hub.send(connection, &answer) {
        tracing::warn!(connection, %error, "could not answer a device");
    }
}

/// Read until the socket has to go, then leave the connection parked: never a disconnect from here.
async fn run_socket(
    mut socket: WebSocketStream<Upgraded>,
    shared: Arc<Shared>,
    connection: String,
    device: String,
    mut revoked: watch::Receiver<u64>,
) {
    let services = shared.router.services();
    #[cfg(test)]
    shared.hub.before_activation().await;
    // The key was good when the socket opened; the device may have been removed since. Looked at
    // again before the connection becomes active, so not even its first message reaches the core.
    // A removal from here on moves `revoked`, which every message below looks at first.
    revoked.mark_unchanged();
    if !services.remote.device_exists(&device) {
        services.terminals.close_connection(&connection);
        let frame = CloseFrame {
            code: CloseCode::from(CLOSE_REVOKED),
            reason: Utf8Bytes::default(),
        };
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
            if socket.close(Some(frame)).await.is_ok() {
                // What the page already sent is read and dropped, never delivered, until it answers
                // the close: a socket shut with unread bytes is reset, and the reset loses the close.
                while let Some(Ok(message)) = socket.next().await {
                    if message.is_close() {
                        break;
                    }
                }
            }
        })
        .await;
        return;
    }
    let (write, mut read): (
        SplitSink<WebSocketStream<Upgraded>, Message>,
        SplitStream<WebSocketStream<Upgraded>>,
    ) = socket.split();
    // A socket opens only when the page loads: one that drops makes the page load again. The shells an
    // earlier page of this connection opened have no view any more, so they end here, as a window's
    // do at `WINDOW_READY`, which a device does not send.
    services.terminals.close_connection(&connection);
    let (outgoing, messages) = mpsc::unbounded_channel();
    let queued = Arc::new(AtomicUsize::new(0));
    let (kill, mut killed) = watch::channel(None);
    let content_hidden = services.remote.content_hidden(&device);
    let generation = shared.hub.attach(
        &connection,
        &device,
        content_hidden,
        outgoing,
        Arc::clone(&queued),
        kill.clone(),
    );
    if content_hidden {
        // First on the socket, so the page knows before it draws anything that is hidden.
        let told = Envelope::to_connection(MessageType::REMOTE_CONTENT_HIDDEN, Map::new(), None);
        if let Err(error) = shared.hub.send(&connection, &told) {
            tracing::warn!(connection, %error, "could not tell a device that contents are hidden");
        }
    }
    services.remote.touch_device(&device);
    let mut writer = tokio::spawn(write_messages(
        write,
        messages,
        killed.clone(),
        queued,
        shared.timings.ping_every,
    ));
    let mut stop = shared.stop.clone();
    let mut writer_ended = false;
    let code = loop {
        tokio::select! {
            frame = tokio::time::timeout(shared.timings.silence_limit, read.next()) => match frame {
                Ok(Some(Ok(Message::Text(text)))) => {
                    // Both can be ready at once, and `select!` picks either: a removal goes first.
                    if revoked.has_changed().unwrap_or(false)
                        && !services.remote.device_exists(&device)
                    {
                        break CLOSE_REVOKED;
                    }
                    deliver(&shared, &connection, text.as_str());
                }
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) | Err(_) => break CLOSE_NORMAL,
                Ok(Some(Ok(_))) => {}
            },
            _ = revoked.changed() => {
                if !services.remote.device_exists(&device) {
                    break CLOSE_REVOKED;
                }
            }
            _ = stop.changed() => break CLOSE_TURNED_OFF,
            _ = killed.changed() => break (*killed.borrow()).unwrap_or(CLOSE_NORMAL),
            _ = &mut writer => {
                writer_ended = true;
                break CLOSE_NORMAL;
            }
        }
    };
    kill.send_replace(Some(code));
    if !writer_ended
        && tokio::time::timeout(CLOSE_TIMEOUT, &mut writer)
            .await
            .is_err()
    {
        writer.abort();
    }
    shared.hub.park(&connection, generation);
    if code == CLOSE_REVOKED {
        // The shells of a removed device go now. A turn does not: it is not this device's to end by
        // being removed, and it is what the reaper waits for.
        services.terminals.close_connection(&connection);
    }
}

/// On a task of its own, so that a page slow to read never holds up what it sends: an approval has to
/// get through while a long answer is on its way out.
async fn write_messages(
    mut write: SplitSink<WebSocketStream<Upgraded>, Message>,
    mut messages: mpsc::UnboundedReceiver<Utf8Bytes>,
    mut kill: watch::Receiver<Option<u16>>,
    queued: Arc<AtomicUsize>,
    ping_every: Duration,
) {
    let mut ping = tokio::time::interval(ping_every);
    ping.tick().await;
    loop {
        tokio::select! {
            biased;
            _ = kill.changed() => {
                let code = (*kill.borrow()).unwrap_or(CLOSE_NORMAL);
                let frame = CloseFrame { code: CloseCode::from(code), reason: Utf8Bytes::default() };
                let _ = write.send(Message::Close(Some(frame))).await;
                return;
            }
            message = messages.recv() => {
                let Some(text) = message else { return };
                queued.fetch_sub(text.len(), Ordering::Relaxed);
                if write.send(Message::Text(text)).await.is_err() {
                    return;
                }
            }
            _ = ping.tick() => {
                if write.send(Message::Ping(Bytes::new())).await.is_err() {
                    return;
                }
            }
        }
    }
}
