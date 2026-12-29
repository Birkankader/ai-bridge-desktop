//! Access from another device: what is allowed, who is paired, and which address is listened on.
//!
//! The listener itself is the host's (`Host::start_remote_listener`); it is off until the user turns
//! it on in Settings, and with it off there is no socket at all. Everything that decides something
//! is here so that it is written once: the settings, the one-time pairing code, the devices (only a
//! hash of each key is kept), the Host header rule and the messages a paired device may not send.
//!
//! `~/.ai-bridge/remote-access.json` is global and never read from a project. A missing file means
//! off. A file that cannot be read means off with one notice, and it is not rewritten until the user
//! changes something here.

use crate::host::Host;
use crate::paths::Paths;
use crate::protocol::{now_ms, Envelope, MessageType};
use crate::router::Sink;
use crate::services::Services;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use subtle::ConstantTimeEq;

/// Every connection of a paired device starts with this; a window's label never does.
pub const CONNECTION_PREFIX: &str = "remote-";
/// The marker beside the key in `Sec-WebSocket-Protocol`, the one header a browser can set on a
/// WebSocket. The key is never in a URL.
pub const AUTH_SUBPROTOCOL: &str = "ai-bridge-auth";
/// The header of a plain HTTP request that carries the key.
pub const TOKEN_HEADER: &str = "x-ai-bridge-token";

pub const DEFAULT_ADDRESS: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 47830;

const FILE_NAME: &str = "remote-access.json";
const NOTICE: &str = "remote-access.json cannot be read. Access from another device is off until you change it here.";
/// How long a code can be typed. Long enough to pick up a phone, and it works once.
const CODE_LIFETIME_MS: u64 = 5 * 60 * 1000;
/// Wrong guesses a code survives. Eight characters of 32 is 40 bits, and five tries at it are nothing.
const CODE_ATTEMPTS: u32 = 5;
const FIRST_BACKOFF_MS: u64 = 1000;
/// 32 symbols, so a random byte maps to one without bias; no I, O, 0 or 1 to misread.
const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 8;
const DEVICE_NAME_LIMIT: usize = 60;
const HOST_NAME_LIMIT: usize = 253;

/// What the user chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteConfig {
    pub enabled: bool,
    pub address: String,
    pub port: u16,
    /// A name this machine is also reached by (a Tailscale or `.local` name), accepted as `Host`.
    pub host_name: Option<String>,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            address: DEFAULT_ADDRESS.into(),
            port: DEFAULT_PORT,
            host_name: None,
        }
    }
}

/// The fields of `UPDATE_REMOTE_ACCESS`; what is absent stays.
#[derive(Clone, Debug, Default)]
pub struct RemoteUpdate {
    pub enabled: Option<bool>,
    pub address: Option<String>,
    pub port: Option<u16>,
    /// `Some(None)` removes the name.
    pub host_name: Option<Option<String>>,
}

/// Why a code was not accepted. The words are the wire values of `POST /remote/pair`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingRefusal {
    /// No code is waiting (never made, used, or used up).
    NoCode,
    Expired,
    Wrong {
        attempts_left: u32,
        retry_after_ms: u64,
    },
    /// That was the last attempt: the code is gone and a new one has to be made on the computer.
    UsedUp,
    /// Too soon after a wrong guess. The attempt is not looked at, the right code included.
    Wait {
        retry_after_ms: u64,
    },
    /// The key could not be written down, so a device would lose it at the next start.
    Unsaved(String),
}

/// A device as the settings list shows it. The hash stays here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    hash: String,
    created_at: u64,
    #[serde(default)]
    last_used_at: Option<u64>,
    /// This device sees names and states and not what is in the files ([`crate::remote_content`]).
    /// Chosen on the computer with the code; to change it the device is removed and paired again. A
    /// device paired before there was a choice sees everything, as it did.
    #[serde(default)]
    content_hidden: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredFile {
    #[serde(default)]
    enabled: bool,
    #[serde(default = "default_address")]
    address: String,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default)]
    host_name: Option<String>,
    #[serde(default)]
    devices: Vec<Device>,
}

fn default_address() -> String {
    DEFAULT_ADDRESS.into()
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

struct Pairing {
    /// Of the code, so a comparison always looks at the same number of bytes.
    hash: [u8; 32],
    expires_at: u64,
    attempts: u32,
    not_before: u64,
    content_hidden: bool,
}

#[derive(Default)]
struct State {
    config: RemoteConfig,
    devices: Vec<Device>,
    pairing: Option<Pairing>,
    listening: Option<SocketAddr>,
    notice: Option<String>,
}

pub struct RemoteAccess {
    path: PathBuf,
    sink: Arc<dyn Sink>,
    state: Mutex<State>,
    /// One change of the listener at a time: a stop and a start must not interleave with another.
    applying: tokio::sync::Mutex<()>,
    /// Moves when a device is removed, so that its open sockets look again.
    revoked: tokio::sync::watch::Sender<u64>,
    #[cfg(test)]
    test_now: Mutex<Option<u64>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

/// 256 bits from the operating system's generator, through `uuid` as the rest of the core does. The
/// hash is there because a v4 UUID has six fixed bits.
fn random_bytes() -> [u8; 32] {
    let mut hasher = Sha256::new();
    for _ in 0..3 {
        hasher.update(uuid::Uuid::new_v4().as_bytes());
    }
    hasher.finalize().into()
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_token(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

/// What the user types: any case, with or without the dash and spaces.
fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn hash_code(code: &str) -> [u8; 32] {
    Sha256::digest(normalize_code(code).as_bytes()).into()
}

fn new_code() -> String {
    let bytes = random_bytes();
    let code: String = bytes[..CODE_LENGTH]
        .iter()
        .map(|b| CODE_ALPHABET[usize::from(b & 31)] as char)
        .collect();
    format!("{}-{}", &code[..4], &code[4..])
}

/// A name from another device: no control characters, and short enough for a row.
fn clean_device_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(DEVICE_NAME_LIMIT)
        .collect();
    let clean = clean.trim();
    if clean.is_empty() {
        "Device".into()
    } else {
        clean.to_owned()
    }
}

/// A specific address only. "Every address" is what a user must never get by accident, so it cannot
/// be asked for at all.
fn parse_address(address: &str) -> Result<IpAddr, String> {
    let ip: IpAddr = address
        .trim()
        .parse()
        .map_err(|_| format!("{address} is not an IP address of this computer"))?;
    if ip.is_unspecified() {
        return Err(
            "Pick one address. Listening on every address of this computer is not offered.".into(),
        );
    }
    if ip.is_multicast() {
        return Err(format!("{address} is not an address of this computer"));
    }
    Ok(ip)
}

fn check_port(port: u16) -> Result<(), String> {
    // Zero asks the system for a free port.
    if port != 0 && port < 1024 {
        return Err("Use a port from 1024 up.".into());
    }
    Ok(())
}

fn clean_host_name(name: &str) -> Result<Option<String>, String> {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    if name.is_empty() {
        return Ok(None);
    }
    let valid = name.len() <= HOST_NAME_LIMIT
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    if !valid {
        return Err(format!("{name} is not a host name"));
    }
    Ok(Some(name))
}

/// `host` and `host:port` of a `Host` header, with the brackets of an IPv6 address kept.
fn split_host(header: &str) -> (&str, Option<&str>) {
    if let Some(rest) = header.strip_prefix('[') {
        return match rest.split_once(']') {
            Some((inner, tail)) => (&header[..inner.len() + 2], tail.strip_prefix(':')),
            None => (header, None),
        };
    }
    match header.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (header, None),
    }
}

/// How an address is described beside the warning.
fn address_kind(ip: IpAddr) -> &'static str {
    match ip {
        ip if ip.is_loopback() => "loopback",
        // Tailscale hands out 100.64.0.0/10.
        IpAddr::V4(v4) if v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64 => "private",
        _ => "network",
    }
}

/// The local address the system would use towards `target`. Connecting a UDP socket sends nothing.
fn route_towards(target: &str) -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(target).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

/// What to offer: this computer alone, the private network when there is one, and the ordinary one.
fn offered_addresses() -> Vec<Value> {
    let mut found = vec![IpAddr::from([127, 0, 0, 1])];
    // Tailscale's own resolver answers only inside a tailnet, so a route to it names that address.
    for target in ["100.100.100.100:53", "192.0.2.1:53"] {
        if let Some(ip) = route_towards(target) {
            if !found.contains(&ip) {
                found.push(ip);
            }
        }
    }
    found
        .into_iter()
        .map(|ip| json!({ "address": ip.to_string(), "kind": address_kind(ip) }))
        .collect()
}

/// A new file beside the old one, then a rename, readable by the user alone on Unix. The rename is
/// tried again while Windows has the old file open (an antivirus or the indexer reading it).
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::settings::atomic_json::atomic_write_bytes(path, bytes, true)
}

impl RemoteAccess {
    pub fn new(paths: &Paths, sink: Arc<dyn Sink>) -> Arc<Self> {
        let path = paths.data_dir().join(FILE_NAME);
        let state = read_state(&path);
        Arc::new(Self {
            path,
            sink,
            state: Mutex::new(state),
            applying: tokio::sync::Mutex::new(()),
            revoked: tokio::sync::watch::channel(0).0,
            #[cfg(test)]
            test_now: Mutex::new(None),
        })
    }

    fn now(&self) -> u64 {
        #[cfg(test)]
        if let Some(now) = *self.test_now.lock().unwrap() {
            return now;
        }
        now_ms()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn save(&self, state: &State) -> std::io::Result<()> {
        let file = StoredFile {
            enabled: state.config.enabled,
            address: state.config.address.clone(),
            port: state.config.port,
            host_name: state.config.host_name.clone(),
            devices: state.devices.clone(),
        };
        let text = serde_json::to_string_pretty(&file)?;
        write_private(&self.path, text.as_bytes())
    }

    /// The windows' Settings read again. No payload: the code and the hashes never travel here.
    fn announce(&self) {
        let envelope = Envelope::broadcast(MessageType::REMOTE_ACCESS_CHANGED, Map::new());
        if let Err(error) = self.sink.broadcast(envelope) {
            tracing::warn!(%error, "could not announce the remote access change");
        }
    }

    pub fn config(&self) -> RemoteConfig {
        self.state().config.clone()
    }

    /// Where the listener is, while it is.
    pub fn listening(&self) -> Option<SocketAddr> {
        self.state().listening
    }

    /// The answer of `GET_REMOTE_ACCESS`: nothing secret.
    pub fn view(&self) -> Map<String, Value> {
        let addresses = offered_addresses();
        let now = self.now();
        let state = self.state();
        let devices: Vec<Value> = state
            .devices
            .iter()
            .map(|device| {
                json!({
                    "id": device.id,
                    "name": device.name,
                    "createdAt": device.created_at,
                    "lastUsedAt": device.last_used_at,
                    "contentHidden": device.content_hidden,
                })
            })
            .collect();
        let mut view = Map::new();
        view.insert("enabled".into(), state.config.enabled.into());
        view.insert("address".into(), state.config.address.clone().into());
        view.insert("port".into(), state.config.port.into());
        view.insert("hostName".into(), json!(state.config.host_name));
        view.insert(
            "listening".into(),
            json!(state.listening.map(|address| address.to_string())),
        );
        view.insert("addresses".into(), Value::Array(addresses));
        view.insert("devices".into(), Value::Array(devices));
        view.insert(
            "pairingExpiresAt".into(),
            json!(state
                .pairing
                .as_ref()
                .filter(|pairing| pairing.expires_at > now)
                .map(|pairing| pairing.expires_at)),
        );
        view.insert("notice".into(), json!(state.notice));
        view
    }

    /// Apply what the user changed: the new settings are written down, the old listener goes and the
    /// new one starts. A listener that cannot start leaves the access off and says why.
    pub async fn update(&self, host: &dyn Host, update: RemoteUpdate) -> Result<(), String> {
        let _applying = self.applying.lock().await;
        let mut next = self.config();
        if let Some(enabled) = update.enabled {
            next.enabled = enabled;
        }
        if let Some(address) = update.address {
            parse_address(&address)?;
            next.address = address.trim().to_owned();
        }
        if let Some(port) = update.port {
            check_port(port)?;
            next.port = port;
        }
        if let Some(name) = update.host_name {
            next.host_name = match name {
                Some(name) => clean_host_name(&name)?,
                None => None,
            };
        }
        let unchanged = {
            let state = self.state();
            state.config == next && state.listening.is_some() == next.enabled
        };
        if unchanged {
            return Ok(());
        }
        host.stop_remote_listener()
            .await
            .map_err(|error| error.to_string())?;
        {
            let mut state = self.state();
            state.listening = None;
            state.pairing = None;
        }
        let started = if next.enabled {
            let ip = parse_address(&next.address)?;
            host.start_remote_listener(SocketAddr::new(ip, next.port))
                .await
                .map(Some)
                .map_err(|error| format!("Could not listen on {}: {error}", next.address))
        } else {
            Ok(None)
        };
        let saved = {
            let mut state = self.state();
            if started.is_err() {
                next.enabled = false;
            }
            state.config = next;
            state.listening = started.as_ref().ok().copied().flatten();
            state.notice = None;
            self.save(&state)
        };
        self.announce();
        started?;
        saved.map_err(|error| format!("Could not save remote-access.json: {error}"))
    }

    /// At start: bring the listener back when the user left it on. A failure (the address is gone, the
    /// port is taken) leaves it off for this run with a notice; the choice on disk stays.
    pub async fn restore(&self, host: &dyn Host) {
        let _applying = self.applying.lock().await;
        let config = self.config();
        if !config.enabled {
            return;
        }
        let started = match parse_address(&config.address) {
            Ok(ip) => host
                .start_remote_listener(SocketAddr::new(ip, config.port))
                .await
                .map_err(|error| error.to_string()),
            Err(reason) => Err(reason),
        };
        let mut state = self.state();
        match started {
            Ok(address) => state.listening = Some(address),
            Err(reason) => {
                tracing::warn!(%reason, "could not listen for other devices");
                state.notice = Some(format!("Could not listen on {}: {reason}", config.address));
            }
        }
    }

    /// A new one-time code in place of any earlier one, which also forgets the earlier one's wrong
    /// guesses: the user is at the computer. Only here does the code exist in clear.
    /// `content_hidden` is what the device that uses it may see: the page that types the code has no say.
    pub fn create_pairing_code(&self, content_hidden: bool) -> Result<(String, u64), String> {
        let now = self.now();
        let mut state = self.state();
        if state.listening.is_none() {
            return Err("Turn on access from another device first.".into());
        }
        let code = new_code();
        let expires_at = now + CODE_LIFETIME_MS;
        state.pairing = Some(Pairing {
            hash: hash_code(&code),
            expires_at,
            attempts: 0,
            not_before: 0,
            content_hidden,
        });
        Ok((code, expires_at))
    }

    /// Exchange a code for a new device's key. The key is returned once and only its hash is kept.
    pub fn redeem(&self, code: &str, device_name: &str) -> Result<String, PairingRefusal> {
        let now = self.now();
        let token = {
            let mut state = self.state();
            let Some(pairing) = state.pairing.as_mut() else {
                return Err(PairingRefusal::NoCode);
            };
            if now >= pairing.expires_at {
                state.pairing = None;
                return Err(PairingRefusal::Expired);
            }
            if now < pairing.not_before {
                return Err(PairingRefusal::Wait {
                    retry_after_ms: pairing.not_before - now,
                });
            }
            if !bool::from(pairing.hash.ct_eq(&hash_code(code))) {
                pairing.attempts += 1;
                if pairing.attempts >= CODE_ATTEMPTS {
                    state.pairing = None;
                    return Err(PairingRefusal::UsedUp);
                }
                let retry_after_ms = FIRST_BACKOFF_MS << (pairing.attempts - 1);
                pairing.not_before = now + retry_after_ms;
                return Err(PairingRefusal::Wrong {
                    attempts_left: CODE_ATTEMPTS - pairing.attempts,
                    retry_after_ms,
                });
            }
            // Used only once it is saved: a disk that refuses the device leaves the code to try again.
            let used = state.pairing.take();
            let content_hidden = used.as_ref().is_some_and(|pairing| pairing.content_hidden);
            let token = to_hex(&random_bytes());
            state.devices.push(Device {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name: clean_device_name(device_name),
                hash: hash_token(&token),
                created_at: now,
                last_used_at: Some(now),
                content_hidden,
            });
            if let Err(error) = self.save(&state) {
                state.devices.pop();
                state.pairing = used;
                return Err(PairingRefusal::Unsaved(error.to_string()));
            }
            token
        };
        self.announce();
        Ok(token)
    }

    /// The device this key belongs to. Every stored hash is compared in constant time, and the loop
    /// does not stop at a match.
    pub fn authenticate(&self, token: &str) -> Option<String> {
        if token.is_empty() {
            return None;
        }
        let candidate = hash_token(token);
        let state = self.state();
        let mut found = None;
        for device in &state.devices {
            if bool::from(device.hash.as_bytes().ct_eq(candidate.as_bytes())) {
                found = Some(device.id.clone());
            }
        }
        found
    }

    /// A connection opened: the settings list says when a device was last here. Best effort.
    pub fn touch_device(&self, id: &str) {
        let now = self.now();
        let mut state = self.state();
        let Some(device) = state.devices.iter_mut().find(|device| device.id == id) else {
            return;
        };
        device.last_used_at = Some(now);
        if let Err(error) = self.save(&state) {
            tracing::warn!(%error, "could not save when a device was last used");
        }
    }

    /// Whether contents are hidden from this device. One that is not known sees nothing.
    pub fn content_hidden(&self, id: &str) -> bool {
        self.state()
            .devices
            .iter()
            .find(|device| device.id == id)
            .is_none_or(|device| device.content_hidden)
    }

    pub fn device_exists(&self, id: &str) -> bool {
        self.state().devices.iter().any(|device| device.id == id)
    }

    /// Forget a device. Its key stops working at once, and its open sockets are told to look again.
    /// The file is written first: a device the disk still lists stays listed and keeps its key, so
    /// the list never says it is gone while its socket works on and a restart brings it back.
    pub fn delete_device(&self, id: &str) -> Result<bool, String> {
        let removed = {
            let mut state = self.state();
            let before = state.devices.clone();
            state.devices.retain(|device| device.id != id);
            let removed = state.devices.len() != before.len();
            if removed {
                if let Err(error) = self.save(&state) {
                    state.devices = before;
                    return Err(format!("Could not save remote-access.json: {error}"));
                }
            }
            removed
        };
        if removed {
            self.revoked.send_modify(|generation| *generation += 1);
            self.announce();
        }
        Ok(removed)
    }

    /// Moves whenever a device was removed.
    pub fn watch_revoked(&self) -> tokio::sync::watch::Receiver<u64> {
        self.revoked.subscribe()
    }

    /// The `Host` header check, against DNS rebinding: the address listened on with its port,
    /// `localhost` when that address is this computer alone, and the name the user gave, with or
    /// without the port (a proxy such as `tailscale serve` is reached without one).
    pub fn allows_host(&self, header: &str) -> bool {
        let state = self.state();
        let Some(listening) = state.listening else {
            return false;
        };
        let header = header.trim().to_ascii_lowercase();
        let (name, port) = split_host(&header);
        let same_port = port.and_then(|port| port.parse::<u16>().ok()) == Some(listening.port());
        if same_port {
            let literal = match listening.ip() {
                IpAddr::V4(ip) => ip.to_string(),
                IpAddr::V6(ip) => format!("[{ip}]"),
            };
            if name == literal || (listening.ip().is_loopback() && name == "localhost") {
                return true;
            }
        }
        match &state.config.host_name {
            Some(allowed) => name == allowed && (port.is_none() || same_port),
            None => false,
        }
    }

    #[cfg(test)]
    fn set_now(&self, now: u64) {
        *self.test_now.lock().unwrap() = Some(now);
    }
}

fn read_state(path: &Path) -> State {
    let text = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return State::default(),
        Err(_) => return unreadable(),
    };
    let Ok(file) = serde_json::from_slice::<StoredFile>(&text) else {
        return unreadable();
    };
    if parse_address(&file.address).is_err() || check_port(file.port).is_err() {
        return unreadable();
    }
    let Ok(host_name) = file.host_name.as_deref().map_or(Ok(None), clean_host_name) else {
        return unreadable();
    };
    State {
        config: RemoteConfig {
            enabled: file.enabled,
            address: file.address,
            port: file.port,
            host_name,
        },
        devices: file.devices,
        ..State::default()
    }
}

fn unreadable() -> State {
    State {
        notice: Some(NOTICE.into()),
        ..State::default()
    }
}

/// Whether a connection whose socket is gone still has a turn behind it: then it stays subscribed,
/// because the last subscriber leaving ends a session after a short grace. The phone going to sleep
/// must never be the reason a turn stops.
pub fn connection_is_busy(services: &Services, connection: &str) -> bool {
    let Some(session) = services.sessions.subscribed_session(connection) else {
        return false;
    };
    services.native.active(&session)
        || services
            .sessions
            .get_session(&session)
            .is_some_and(|record| record.streaming)
}

/// Why a paired device may not send this, and the word its page translates. What a window asks of
/// the computer it sits on would happen out of sight here: nothing may open on the desktop unseen.
/// `MANAGE` keeps a paired device from making new codes, which would outlive its own removal.
pub fn refusal(kind: &str) -> Option<(&'static str, &'static str)> {
    let kind = kind.parse::<MessageType>().ok()?;
    REFUSED
        .iter()
        .find(|(kinds, _, _)| kinds.contains(&kind))
        .map(|(_, code, reason)| (*code, *reason))
}

const REFUSED: &[(&[MessageType], &str, &str)] = &[
    (
        &[
            MessageType::GET_WINDOW_CHROME,
            MessageType::WINDOW_MINIMIZE,
            MessageType::WINDOW_TOGGLE_MAXIMIZE,
            MessageType::WINDOW_CLOSE,
            MessageType::WINDOW_START_DRAGGING,
            MessageType::WINDOW_READY,
            MessageType::SET_WINDOW_THEME,
            MessageType::SET_TASKBAR_STATE,
            MessageType::OPEN_DEV_TOOLS,
        ],
        "window",
        "A paired device has no window of AI Bridge to control.",
    ),
    (
        &[
            MessageType::OPEN_FOLDER_DIALOG,
            MessageType::PICK_FILES,
            MessageType::EXPORT_CHAT,
            MessageType::EXPORT_NATIVE_CHAT,
            MessageType::EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS,
            MessageType::EXPORT_EXPLANATION,
            MessageType::IMPORT_NATIVE_CHAT,
            MessageType::INSTALL_NATIVE_PLUGIN,
            MessageType::IMPORT_NATIVE_AGENT,
            MessageType::IMPORT_NATIVE_SKILL,
            MessageType::ADD_NATIVE_SKILL_FILES,
        ],
        "dialog",
        "This opens a dialog on the computer running AI Bridge, so it is refused from a paired device.",
    ),
    (
        &[
            MessageType::OPEN_NEW_TAB,
            MessageType::OPEN_SESSION,
            MessageType::OPEN_SETTINGS,
            MessageType::OPEN_TERMINAL,
            MessageType::OPEN_DIFF_TAB,
            MessageType::CLOSE_DIFF_TAB,
            MessageType::OPEN_URL,
            MessageType::OPEN_FILE,
            MessageType::OPEN_PREVIEW,
            MessageType::CLOSE_PREVIEW,
            MessageType::SET_PREVIEW_PICKING,
            MessageType::SET_PREVIEW_BOUNDS,
            MessageType::REVEAL_PATH,
            MessageType::OPEN_CANVAS_IN_BROWSER,
            MessageType::GET_BROWSER_BRIDGE_SETUP,
            MessageType::OPEN_BROWSER_BRIDGE_SETUP,
            MessageType::TYPE_DICTATED_TEXT,
            MessageType::OPEN_VOICE_CONTROL,
            MessageType::CLOSE_VOICE_CONTROL,
            MessageType::RESIZE_VOICE_CONTROL,
            MessageType::FOCUS_VOICE_CONTROL,
            MessageType::RESIZE_VOICE_CARD,
            MessageType::START_VOICE_CONTROL,
            MessageType::SEND_VOICE_COMMAND,
            MessageType::SEND_VOICE_AUDIO,
            MessageType::CONTROL_VOICE,
            MessageType::SAVE_VOICE_CONTROL,
            MessageType::INSTALL_SPEECH_ENGINE,
            MessageType::REMOVE_SPEECH_ENGINE,
            MessageType::SHOW_NOTIFICATION,
            MessageType::OPEN_NATIVE_TASK_FOLDER,
            MessageType::OPEN_NATIVE_COMMANDS_FOLDER,
            MessageType::OPEN_NATIVE_HOOKS_FOLDER,
            MessageType::OPEN_NATIVE_PLUGINS_FOLDER,
            MessageType::AUTHENTICATE_NATIVE_MCP_SERVER,
            MessageType::SIGN_IN_NATIVE_PROVIDER,
            // Outlook sends the report, and it can stop to ask on the desktop (its account
            // setup, its prompt about a program sending mail); without an address for reports the
            // computer's browser opens.
            MessageType::SEND_BUG_REPORT,
            // Outlook shows the mail in a window of its own.
            MessageType::OPEN_MAIL,
            // A reply leaves in the user's name from the Outlook on this computer.
            MessageType::SEND_MAIL_REPLY,
        ],
        "desktop",
        "This opens something on the computer running AI Bridge, so it is refused from a paired device.",
    ),
    (
        &[MessageType::INSTALL_UPDATE],
        "update",
        "An update is installed from the computer running AI Bridge.",
    ),
    (
        &[
            MessageType::GET_REMOTE_ACCESS,
            MessageType::UPDATE_REMOTE_ACCESS,
            MessageType::CREATE_REMOTE_PAIRING_CODE,
            MessageType::DELETE_REMOTE_DEVICE,
        ],
        "manage",
        "Access from other devices is managed on the computer running AI Bridge.",
    ),
    (
        &[
            MessageType::GET_START_WITH_SYSTEM,
            MessageType::SET_START_WITH_SYSTEM,
        ],
        "command",
        "Whether AI Bridge starts with the computer is chosen on that computer.",
    ),
    (
        &[
            MessageType::GET_AIB_COMMAND,
            MessageType::INSTALL_AIB_COMMAND,
            MessageType::UNINSTALL_AIB_COMMAND,
        ],
        "command",
        "The aib command is installed from the computer running AI Bridge.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{HostCall, TestRig};

    fn enable_for_test(rig: &TestRig) {
        rig.services.remote.state().listening = Some("127.0.0.1:47830".parse().unwrap());
    }

    fn paired(rig: &TestRig) -> String {
        enable_for_test(rig);
        let (code, _) = rig.services.remote.create_pairing_code(false).unwrap();
        rig.services.remote.redeem(&code, "phone").unwrap()
    }

    #[tokio::test]
    async fn the_key_is_kept_only_as_a_hash() {
        let rig = TestRig::new();
        let token = paired(&rig);
        let file = rig.services.paths.data_dir().join(FILE_NAME);
        let text = std::fs::read_to_string(file).unwrap();
        assert!(!text.contains(&token), "{text}");
        assert!(text.contains(&hash_token(&token)), "{text}");
        assert!(rig.services.remote.authenticate(&token).is_some());
        assert!(rig.services.remote.authenticate("nope").is_none());
        assert!(rig.services.remote.authenticate("").is_none());
        // Nor does the view carry it, or the hash.
        let view = serde_json::to_string(&rig.services.remote.view()).unwrap();
        assert!(!view.contains(&hash_token(&token)), "{view}");
    }

    #[tokio::test]
    async fn what_a_device_may_see_is_chosen_with_the_code_and_kept() {
        let rig = TestRig::new();
        enable_for_test(&rig);
        let remote = &rig.services.remote;
        let mut ids = Vec::new();
        for hidden in [true, false] {
            let (code, _) = remote.create_pairing_code(hidden).unwrap();
            let token = remote.redeem(&code, "phone").unwrap();
            ids.push(remote.authenticate(&token).unwrap());
        }
        assert!(remote.content_hidden(&ids[0]) && !remote.content_hidden(&ids[1]));
        assert_eq!(remote.view()["devices"][0]["contentHidden"], true);
        // One that is not known sees nothing.
        assert!(remote.content_hidden("nobody"));
        let kept = read_state(&rig.services.paths.data_dir().join(FILE_NAME));
        assert!(kept.devices[0].content_hidden && !kept.devices[1].content_hidden);
        // A file from before there was a choice.
        let old: Device = serde_json::from_value(json!({
            "id": "a", "name": "old", "hash": "h", "createdAt": 1
        }))
        .unwrap();
        assert!(!old.content_hidden);
    }

    #[tokio::test]
    async fn a_code_works_once() {
        let rig = TestRig::new();
        enable_for_test(&rig);
        let (code, _) = rig.services.remote.create_pairing_code(false).unwrap();
        assert!(rig.services.remote.redeem(&code, "a").is_ok());
        assert_eq!(
            rig.services.remote.redeem(&code, "b"),
            Err(PairingRefusal::NoCode)
        );
    }

    #[tokio::test]
    async fn a_code_can_be_typed_loosely() {
        let rig = TestRig::new();
        enable_for_test(&rig);
        let (code, _) = rig.services.remote.create_pairing_code(false).unwrap();
        let typed = format!(" {} ", code.replace('-', " ").to_lowercase());
        assert!(rig.services.remote.redeem(&typed, "a").is_ok());
    }

    #[tokio::test]
    async fn an_expired_code_is_refused_even_when_it_is_right() {
        let rig = TestRig::new();
        enable_for_test(&rig);
        let remote = &rig.services.remote;
        remote.set_now(1_000);
        let (code, expires_at) = remote.create_pairing_code(false).unwrap();
        assert_eq!(expires_at, 1_000 + CODE_LIFETIME_MS);
        remote.set_now(expires_at);
        assert_eq!(remote.redeem(&code, "a"), Err(PairingRefusal::Expired));
        assert_eq!(remote.redeem(&code, "a"), Err(PairingRefusal::NoCode));
    }

    #[tokio::test]
    async fn wrong_guesses_back_off_and_the_last_one_burns_the_code() {
        let rig = TestRig::new();
        enable_for_test(&rig);
        let remote = &rig.services.remote;
        let mut now = 1_000;
        remote.set_now(now);
        let (code, _) = remote.create_pairing_code(false).unwrap();
        for attempt in 1..CODE_ATTEMPTS {
            let wait = FIRST_BACKOFF_MS << (attempt - 1);
            assert_eq!(
                remote.redeem("WRONG-CODE", "a"),
                Err(PairingRefusal::Wrong {
                    attempts_left: CODE_ATTEMPTS - attempt,
                    retry_after_ms: wait,
                })
            );
            // Inside the wait not even the right code is looked at, and that costs no attempt.
            assert_eq!(
                remote.redeem(&code, "a"),
                Err(PairingRefusal::Wait {
                    retry_after_ms: wait
                })
            );
            now += wait;
            remote.set_now(now);
        }
        assert_eq!(
            remote.redeem("WRONG-CODE", "a"),
            Err(PairingRefusal::UsedUp)
        );
        assert_eq!(remote.redeem(&code, "a"), Err(PairingRefusal::NoCode));
        // A new code from the computer starts over.
        let (code, _) = remote.create_pairing_code(false).unwrap();
        assert!(remote.redeem(&code, "a").is_ok());
    }

    #[tokio::test]
    async fn no_code_is_made_while_nothing_listens() {
        let rig = TestRig::new();
        assert!(rig.services.remote.create_pairing_code(false).is_err());
    }

    #[tokio::test]
    async fn a_removed_device_stops_authenticating_and_its_sockets_are_told() {
        let rig = TestRig::new();
        let token = paired(&rig);
        let remote = &rig.services.remote;
        let id = remote.authenticate(&token).unwrap();
        let mut watch = remote.watch_revoked();
        assert!(remote.delete_device(&id).unwrap());
        assert!(remote.authenticate(&token).is_none());
        assert!(!remote.device_exists(&id));
        assert!(watch.has_changed().unwrap());
        watch.mark_unchanged();
        assert!(!remote.delete_device(&id).unwrap());
        assert!(!watch.has_changed().unwrap());
    }

    /// B11: a removal the disk refused took the device off the list while its socket worked on, and
    /// a restart brought its key back. A pairing the disk refused used up the code.
    #[tokio::test]
    async fn a_change_the_disk_refuses_leaves_the_devices_as_they_were() {
        let rig = TestRig::new();
        let token = paired(&rig);
        let remote = &rig.services.remote;
        let id = remote.authenticate(&token).unwrap();
        let file = rig.services.paths.data_dir().join(FILE_NAME);
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let watch = remote.watch_revoked();
        assert!(remote.delete_device(&id).is_err());
        assert!(remote.device_exists(&id));
        assert_eq!(remote.authenticate(&token), Some(id.clone()));
        assert!(!watch.has_changed().unwrap());
        let (code, _) = remote.create_pairing_code(false).unwrap();
        assert!(matches!(
            remote.redeem(&code, "tablet"),
            Err(PairingRefusal::Unsaved(_))
        ));
        std::fs::remove_dir(&file).unwrap();
        // The disk works again: the same code pairs, and the removal goes through.
        assert!(remote.redeem(&code, "tablet").is_ok());
        assert!(remote.delete_device(&id).unwrap());
        assert!(watch.has_changed().unwrap());
        assert!(!std::fs::read_to_string(&file)
            .unwrap()
            .contains(&hash_token(&token)));
    }

    #[tokio::test]
    async fn off_is_the_start_and_nothing_is_asked_of_the_host() {
        let rig = TestRig::new();
        rig.services
            .remote
            .restore(rig.services.host.as_ref())
            .await;
        assert!(rig.host.calls().is_empty());
        assert_eq!(rig.services.remote.listening(), None);
        assert!(!rig.services.remote.config().enabled);
        assert_eq!(rig.services.remote.config().address, "127.0.0.1");
    }

    #[tokio::test]
    async fn turning_on_listens_on_the_loopback_address_unless_another_is_picked() {
        let rig = TestRig::new();
        let remote = &rig.services.remote;
        remote
            .update(
                rig.services.host.as_ref(),
                RemoteUpdate {
                    enabled: Some(true),
                    ..RemoteUpdate::default()
                },
            )
            .await
            .unwrap();
        assert!(rig.host.calls().contains(&HostCall::StartRemoteListener(
            format!("127.0.0.1:{DEFAULT_PORT}").parse().unwrap()
        )));
        assert!(remote.listening().is_some());
    }

    #[tokio::test]
    async fn every_address_cannot_be_asked_for() {
        let rig = TestRig::new();
        let remote = &rig.services.remote;
        for address in ["0.0.0.0", "::", "not an address", "224.0.0.1"] {
            let error = remote
                .update(
                    rig.services.host.as_ref(),
                    RemoteUpdate {
                        enabled: Some(true),
                        address: Some(address.into()),
                        ..RemoteUpdate::default()
                    },
                )
                .await;
            assert!(error.is_err(), "{address}");
        }
        assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
        assert_eq!(remote.config().address, "127.0.0.1");
    }

    #[tokio::test]
    async fn a_listener_that_cannot_start_leaves_it_off_and_says_why() {
        let rig = TestRig::new();
        rig.host
            .fail_with(crate::host::HostError::Failed("the port is taken".into()));
        let remote = &rig.services.remote;
        let error = remote
            .update(
                rig.services.host.as_ref(),
                RemoteUpdate {
                    enabled: Some(true),
                    ..RemoteUpdate::default()
                },
            )
            .await
            .unwrap_err();
        assert!(error.contains("the port is taken"), "{error}");
        assert!(!remote.config().enabled);
        assert_eq!(remote.listening(), None);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_means_off_with_a_notice_and_stays_until_a_change() {
        let rig = TestRig::new();
        let file = rig.services.paths.data_dir().join(FILE_NAME);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for text in ["{ not json", r#"{"enabled":true,"address":"0.0.0.0"}"#] {
            std::fs::write(&file, text).unwrap();
            let remote = RemoteAccess::new(&rig.services.paths, rig.services.sink.clone());
            assert!(!remote.config().enabled, "{text}");
            assert_eq!(remote.view()["notice"], NOTICE);
            remote.restore(rig.services.host.as_ref()).await;
            assert!(rig.host.calls().is_empty());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }

    #[tokio::test]
    async fn the_host_header_must_be_the_address_listened_on() {
        let rig = TestRig::new();
        let remote = &rig.services.remote;
        assert!(!remote.allows_host("127.0.0.1:47830"), "nothing listens");
        enable_for_test(&rig);
        assert!(remote.allows_host("127.0.0.1:47830"));
        assert!(remote.allows_host("LOCALHOST:47830"));
        for bad in [
            "evil.example:47830",
            "evil.example",
            "127.0.0.1",
            "127.0.0.1:1",
            "127.0.0.1.evil.example:47830",
            "",
        ] {
            assert!(!remote.allows_host(bad), "{bad}");
        }
        {
            let mut state = remote.state();
            state.listening = Some("192.168.1.5:47830".parse().unwrap());
            state.config.host_name = Some("pc.tail1234.ts.net".into());
        }
        assert!(remote.allows_host("192.168.1.5:47830"));
        assert!(!remote.allows_host("localhost:47830"), "not on loopback");
        assert!(remote.allows_host("pc.tail1234.ts.net:47830"));
        assert!(remote.allows_host("pc.tail1234.ts.net"), "through a proxy");
        assert!(!remote.allows_host("pc.tail1234.ts.net:1"));
        remote.state().listening = Some("[::1]:47830".parse().unwrap());
        assert!(remote.allows_host("[::1]:47830"));
        assert!(!remote.allows_host("[::2]:47830"));
    }

    #[test]
    fn the_approval_messages_are_not_refused() {
        for kind in [
            MessageType::ANSWER_NATIVE_TASK_PERMISSION,
            MessageType::TOOL_RESPONSE,
            MessageType::STOP_SESSION,
            MessageType::CANCEL_NATIVE_TASK,
            MessageType::STEER_NATIVE_TASK,
            MessageType::CANCEL_NATIVE_TASK_STEER,
            MessageType::GET_VERSION,
        ] {
            assert!(refusal(kind.as_str()).is_none(), "{kind}");
        }
        assert_eq!(refusal("WINDOW_CLOSE").unwrap().0, "window");
        assert_eq!(refusal("PICK_FILES").unwrap().0, "dialog");
        assert_eq!(
            refusal("EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS").unwrap().0,
            "dialog",
            "the PDF export opens the computer's save dialog"
        );
        assert_eq!(refusal("OPEN_SESSION").unwrap().0, "desktop");
        assert_eq!(refusal("UPDATE_REMOTE_ACCESS").unwrap().0, "manage");
        assert!(refusal("NOT_A_TYPE").is_none());
    }

    /// The agent and skill editors write without a dialog, so a paired device may use them; the
    /// three that open the computer's file dialog are refused.
    #[test]
    fn the_editors_work_from_a_device_except_their_file_dialogs() {
        for kind in [
            MessageType::IMPORT_NATIVE_AGENT,
            MessageType::IMPORT_NATIVE_SKILL,
            MessageType::ADD_NATIVE_SKILL_FILES,
        ] {
            assert_eq!(
                refusal(kind.as_str()).map(|(code, _)| code),
                Some("dialog"),
                "{kind}"
            );
        }
        for kind in [
            MessageType::GET_NATIVE_AGENT,
            MessageType::CREATE_NATIVE_AGENT,
            MessageType::UPDATE_NATIVE_AGENT,
            MessageType::DELETE_NATIVE_AGENT,
            MessageType::GET_NATIVE_TOOLS,
            MessageType::GET_NATIVE_SKILL,
            MessageType::CREATE_NATIVE_SKILL,
            MessageType::UPDATE_NATIVE_SKILL,
            MessageType::DELETE_NATIVE_SKILL,
            MessageType::GET_NATIVE_SKILL_FILE,
            MessageType::UPDATE_NATIVE_SKILL_FILE,
            MessageType::DELETE_NATIVE_SKILL_FILE,
        ] {
            assert!(refusal(kind.as_str()).is_none(), "{kind}");
        }
    }

    /// A handler that reaches the host from a message would open something on the desktop unseen
    /// when a paired device sends it, so each one must be on the refused list, or be named here with
    /// the reason it is fine.
    #[test]
    fn every_handler_that_reaches_the_host_is_refused_or_named() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/handlers");
        let registrations = std::fs::read_to_string(folder.join("mod.rs"))
            .unwrap()
            .replace(['\n', '\r', ' '], "");
        let mut unguarded = Vec::new();
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let module = path.file_stem().unwrap().to_string_lossy().into_owned();
            if module == "mod" || module == "remote" {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let production = source.split("#[cfg(test)]").next().unwrap().to_owned();
            for chunk in production.split("pub(super) async fn ").skip(1) {
                let name = chunk.split('(').next().unwrap();
                let body = chunk.replace(['\n', '\r', ' '], "");
                if !body.contains("services.host.") && !body.contains("&ctx.services.host") {
                    continue;
                }
                let at = [")", ",)"]
                    .iter()
                    .find_map(|end| registrations.find(&format!(",{module}::{name}{end}")));
                let Some(at) = at else {
                    continue;
                };
                let kind = registrations[..at].rsplit("MessageType::").next().unwrap();
                if refusal(kind).is_none() {
                    unguarded.push(format!("{kind} ({module}::{name})"));
                }
            }
        }
        assert!(unguarded.is_empty(), "{unguarded:?}");
    }
}
