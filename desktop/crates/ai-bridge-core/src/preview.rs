//! The browser preview: one per chat window on a URL the user typed, drawn inside that window where
//! its panel says ([`Previews::set_bounds`]), and picking an element in it for the composer.
//!
//! The web view is the host's ([`Host::open_preview`]) and gets no IPC at all: the page is the user's
//! dev server or anything else they typed, so it is never trusted. What it says comes back through
//! the host as one string ([`PreviewEvent::Picked`]), and this module decides what becomes of it:
//!
//! * a pick counts only while the user has picking on, and turns it off: a page cannot put text in
//!   the composer by itself;
//! * every field is bounded, and characters a person cannot see (zero-width, bidirectional, tags,
//!   controls) are removed, because the point of the composer is that the user reads what they send;
//! * nothing is sent to a model from here. The text lands in the composer and the user sends it.

use crate::host::{Host, HostError, PreviewBounds, PreviewEvent, PreviewEvents};
use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::runtime::Handle;
use url::Url;

/// What a preview opens when the user types nothing but a port, and what the panel starts on.
pub const DEFAULT_HOST: &str = "localhost";
/// Each field of a pick, in characters. The page's own script stops earlier; this holds for a page
/// that sends more.
const MAX_SELECTOR: usize = 512;
const MAX_TEXT: usize = 500;
const MAX_HTML: usize = 1000;
const MAX_URL: usize = 2048;
/// The string a pick arrives in. Anything longer is not what the script sends.
const MAX_PICK_BYTES: usize = 64 * 1024;
/// How many ports the panel offers.
const MAX_PORTS: usize = 8;

/// The app's own origins. A page loaded there would share the app's storage.
const APP_HOSTS: [&str; 3] = ["tauri.localhost", "ipc.localhost", "asset.localhost"];

/// What the user typed, as the URL a preview may open: `3000` and `localhost:3000` are local, a bare
/// name gets `http://`. Only `http` and `https`, no user name or password in the address, and never
/// one of the app's own origins.
pub fn normalize_url(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Type an address to preview.".into());
    }
    let text = if input.chars().all(|c| c.is_ascii_digit()) {
        format!("http://{DEFAULT_HOST}:{input}")
    } else if input.contains("://") || has_other_scheme(input) {
        input.to_owned()
    } else {
        format!("http://{input}")
    };
    let url = Url::parse(&text).map_err(|error| format!("Not an address: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "A preview opens http and https addresses, not {}.",
            url.scheme()
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("A preview address cannot carry a user name or password.".into());
    }
    let host = url.host_str().unwrap_or_default();
    if host.is_empty() {
        return Err("Not an address: it names no host.".into());
    }
    if APP_HOSTS.contains(&host) {
        return Err("A preview cannot open the app's own pages.".into());
    }
    Ok(url.to_string())
}

/// `javascript:alert(1)`, `file:/x`, `data:text/html,x`: a scheme with no `//`. `localhost:3000` is
/// a host and a port, so what follows the colon decides.
fn has_other_scheme(input: &str) -> bool {
    let Some((scheme, rest)) = input.split_once(':') else {
        return false;
    };
    let port_follows = rest
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|port| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()));
    !port_follows
        && !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The characters a person cannot see but a model reads.
fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{00AD}'
        | '\u{034F}'
        | '\u{061C}'
        | '\u{115F}'..='\u{1160}'
        | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}'
        | '\u{3164}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{FEFF}'
        | '\u{FFA0}'
        | '\u{FFF0}'..='\u{FFFB}'
        | '\u{E0000}'..='\u{E0FFF}'
    ) || (c.is_control() && !matches!(c, '\n' | '\t'))
}

/// `text` with what cannot be seen removed, cut to `limit` characters. Whether it was cut is the
/// second value.
fn visible(text: &str, limit: usize) -> (String, bool) {
    let mut kept = text.trim().chars().filter(|c| !is_hidden(*c));
    let out = kept.by_ref().take(limit).collect();
    (out, kept.next().is_some())
}

/// A pick as the composer may show it, or `None` for something that is not one. `fallback_url` is
/// the address the preview was opened on, for a page that sends none or sends something else.
pub fn parse_pick(raw: &str, fallback_url: &str) -> Option<Map<String, Value>> {
    if raw.len() > MAX_PICK_BYTES {
        return None;
    }
    let pick: Value = serde_json::from_str(raw).ok()?;
    let field = |name: &str| pick.get(name).and_then(Value::as_str).unwrap_or_default();
    let (selector, _) = visible(&field("selector").replace(['\n', '\t'], " "), MAX_SELECTOR);
    if selector.is_empty() {
        return None;
    }
    let (text, text_cut) = visible(field("text"), MAX_TEXT);
    let (html, html_cut) = visible(field("html"), MAX_HTML);
    let (page, _) = visible(field("url"), MAX_URL);
    let url = Url::parse(&page)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map_or_else(|| fallback_url.to_owned(), |url| url.to_string());
    let mut fields = Map::new();
    fields.insert("url".into(), url.into());
    fields.insert("selector".into(), selector.into());
    fields.insert("text".into(), text.into());
    fields.insert("html".into(), html.into());
    fields.insert("truncated".into(), (text_cut || html_cut).into());
    Some(fields)
}

/// What a panel's viewport can measure at most, in logical pixels either way. More is not a window.
const MAX_BOUND: f64 = 32_768.0;

/// What `SET_PREVIEW_BOUNDS` carries, as the host may use it: `Ok(None)` to hide the preview
/// (`hidden: true`, or a viewport with no area), else four finite numbers that are not negative.
/// Anything else is refused, so a page of the app that miscounts never moves a web view off into
/// nonsense.
pub fn parse_bounds(payload: Option<&Map<String, Value>>) -> Result<Option<PreviewBounds>, String> {
    let payload = payload.ok_or("The preview's place is missing.")?;
    if payload.get("hidden") == Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let number = |name: &str| -> Result<f64, String> {
        payload
            .get(name)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && (0.0..=MAX_BOUND).contains(value))
            .ok_or_else(|| format!("The preview's {name} is not a size on a screen."))
    };
    let bounds = PreviewBounds {
        x: number("x")?,
        y: number("y")?,
        width: number("width")?,
        height: number("height")?,
    };
    Ok((bounds.width >= 1.0 && bounds.height >= 1.0).then_some(bounds))
}

/// The local ports `text` names, as a dev server prints them. The caller has removed terminal
/// escapes first: Vite prints the port in bold.
pub fn ports_in(text: &str) -> BTreeSet<u16> {
    static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        regex::Regex::new(
            r"(?i)(?:^|[^\w.-])(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})\b",
        )
        .expect("a valid pattern")
    });
    pattern
        .captures_iter(text)
        .filter_map(|found| found[1].parse::<u16>().ok())
        .filter(|port| *port > 0)
        .collect()
}

/// The ports the background processes of one chat have printed.
pub fn ports_of_processes(native: &crate::native::NativeRuntime, session: &str) -> Vec<u16> {
    let mut ports = BTreeSet::new();
    for process in native.processes.list(session) {
        let Some(id) = process["processId"].as_str() else {
            continue;
        };
        // The first chunk: a server says where it listens when it starts.
        if let Ok(read) = native.processes.read(session, id, 0) {
            let text = crate::native::processes::clean_output(read["data"].as_str().unwrap_or(""));
            ports.extend(ports_in(&text));
        }
    }
    ports.into_iter().take(MAX_PORTS).collect()
}

#[derive(Debug, Clone)]
struct Open {
    url: String,
    picking: bool,
}

pub struct Previews {
    host: Arc<dyn Host>,
    sink: Arc<dyn Sink>,
    /// The preview of each chat window, by the window's connection.
    open: Mutex<HashMap<String, Open>>,
    runtime: Handle,
}

impl Previews {
    /// Build inside the runtime: a window that goes away closes its preview from a thread that has
    /// none (the disconnect hook).
    pub fn new(host: Arc<dyn Host>, sink: Arc<dyn Sink>) -> Arc<Self> {
        Arc::new(Self {
            host,
            sink,
            open: Mutex::default(),
            runtime: Handle::current(),
        })
    }

    fn open_map(&self) -> MutexGuard<'_, HashMap<String, Open>> {
        self.open.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What the panel of `connection` shows, as `PREVIEW_STATE` carries it.
    pub fn state(&self, connection: &str) -> Map<String, Value> {
        let open = self.open_map().get(connection).cloned();
        let mut fields = Map::new();
        fields.insert("open".into(), open.is_some().into());
        fields.insert(
            "picking".into(),
            open.as_ref().is_some_and(|o| o.picking).into(),
        );
        if let Some(open) = open {
            fields.insert("url".into(), open.url.into());
        }
        fields
    }

    fn push_state(&self, connection: &str) {
        self.push(
            connection,
            MessageType::PREVIEW_STATE,
            self.state(connection),
        );
    }

    fn push(&self, connection: &str, kind: MessageType, payload: Map<String, Value>) {
        if let Err(error) = self
            .sink
            .send_to(connection, Envelope::broadcast(kind, payload))
        {
            tracing::debug!(%error, "a preview message did not reach its window");
        }
    }

    /// Open the preview of `connection` on what the user typed, or take it there and bring it
    /// forward. The answer is the address it went to.
    pub async fn open(self: &Arc<Self>, connection: &str, input: &str) -> Result<String, String> {
        let url = normalize_url(input)?;
        let previews = Arc::clone(self);
        let owner = connection.to_owned();
        let events: PreviewEvents = Arc::new(move |event| previews.on_event(&owner, event));
        self.host
            .open_preview(connection, &url, events)
            .await
            .map_err(|error| error.to_string())?;
        self.open_map().insert(
            connection.to_owned(),
            Open {
                url: url.clone(),
                picking: false,
            },
        );
        self.push_state(connection);
        Ok(url)
    }

    /// Turn picking on or off for the preview of `connection`.
    pub async fn set_picking(&self, connection: &str, on: bool) -> Result<(), String> {
        if !self.open_map().contains_key(connection) {
            return Err("No preview is open.".into());
        }
        self.host
            .set_preview_picking(connection, on)
            .await
            .map_err(|error| error.to_string())?;
        if let Some(open) = self.open_map().get_mut(connection) {
            open.picking = on;
        }
        self.push_state(connection);
        Ok(())
    }

    pub async fn close(&self, connection: &str) -> Result<(), HostError> {
        self.host.close_preview(connection).await?;
        self.forget(connection);
        Ok(())
    }

    /// Where the panel of `connection` wants its preview drawn, or `None` to hide it. The host
    /// keeps it for a preview that is not open yet.
    pub async fn set_bounds(
        &self,
        connection: &str,
        bounds: Option<PreviewBounds>,
    ) -> Result<(), String> {
        self.host
            .set_preview_bounds(connection, bounds)
            .await
            .map_err(|error| error.to_string())
    }

    fn forget(&self, connection: &str) {
        if self.open_map().remove(connection).is_some() {
            self.push_state(connection);
        }
    }

    /// The chat window went away, and its preview goes with it (it would hold the app open, with
    /// nowhere for a pick to go).
    pub fn connection_gone(self: &Arc<Self>, connection: &str) {
        if self.open_map().remove(connection).is_none() {
            return;
        }
        let previews = Arc::clone(self);
        let connection = connection.to_owned();
        self.runtime.spawn(async move {
            if let Err(error) = previews.host.close_preview(&connection).await {
                tracing::debug!(%error, "the preview of a closed window was not closed");
            }
        });
    }

    /// What the host saw in the window. Everything but [`PreviewEvent::Closed`] came from the page.
    fn on_event(&self, connection: &str, event: PreviewEvent) {
        match event {
            PreviewEvent::Picked(raw) => self.on_pick(connection, &raw),
            PreviewEvent::PickCancelled => self.stop_picking(connection),
            PreviewEvent::Navigated(url) => {
                let changed = match self.open_map().get_mut(connection) {
                    Some(open) => {
                        open.url = url;
                        // A new document has no highlight and no click handler armed.
                        open.picking = false;
                        true
                    }
                    None => false,
                };
                if changed {
                    self.push_state(connection);
                }
            }
            PreviewEvent::Closed => self.forget(connection),
        }
    }

    fn on_pick(&self, connection: &str, raw: &str) {
        let fallback = {
            let mut open = self.open_map();
            match open.get_mut(connection) {
                // Not asked for: the page is talking by itself.
                Some(open) if open.picking => {
                    open.picking = false;
                    open.url.clone()
                }
                _ => {
                    tracing::debug!("a preview page sent a pick nobody asked for");
                    return;
                }
            }
        };
        match parse_pick(raw, &fallback) {
            Some(pick) => self.push(connection, MessageType::PREVIEW_ELEMENT_PICKED, pick),
            None => tracing::debug!("a preview page sent something that is not a pick"),
        }
        self.push_state(connection);
    }

    fn stop_picking(&self, connection: &str) {
        let was_on = self
            .open_map()
            .get_mut(connection)
            .is_some_and(|open| std::mem::take(&mut open.picking));
        if was_on {
            self.push_state(connection);
        }
    }
}

/// The answer of `GET_PREVIEW_STATE`: the window's preview, and the ports its chat has seen.
pub fn state_answer(previews: &Previews, connection: &str, ports: &[u16]) -> Map<String, Value> {
    let mut fields = previews.state(connection);
    fields.insert("status".into(), "ok".into());
    fields.insert("ports".into(), json!(ports));
    fields.insert("defaultHost".into(), DEFAULT_HOST.into());
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_types_becomes_an_address() {
        for (typed, url) in [
            ("3000", "http://localhost:3000/"),
            ("  5173 ", "http://localhost:5173/"),
            ("localhost:3000", "http://localhost:3000/"),
            ("localhost:3000/a?b=1", "http://localhost:3000/a?b=1"),
            ("127.0.0.1:8080", "http://127.0.0.1:8080/"),
            ("[::1]:8080", "http://[::1]:8080/"),
            ("example.test", "http://example.test/"),
            ("https://example.test/x", "https://example.test/x"),
        ] {
            assert_eq!(normalize_url(typed).as_deref(), Ok(url), "{typed}");
        }
    }

    #[test]
    fn an_address_that_could_reach_the_app_or_the_disk_is_refused() {
        for typed in [
            "",
            "   ",
            "file:///C:/Windows/win.ini",
            "file:/etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<h1>x</h1>",
            "about:blank",
            "ftp://example.test/",
            "tauri://localhost/",
            "ai-bridge-preview://pick?d=x",
            "http://tauri.localhost/sessions/new",
            "https://tauri.localhost/",
            "http://ipc.localhost/",
            "http://user:secret@example.test/",
            "http://user@example.test/",
            "99999",
        ] {
            assert!(normalize_url(typed).is_err(), "{typed}");
        }
        // The refusal never repeats a password back.
        let refused = normalize_url("http://user:secret@example.test/").unwrap_err();
        assert!(!refused.contains("secret"), "{refused}");
    }

    #[test]
    fn a_pick_is_bounded_and_nothing_in_it_is_hidden() {
        let raw = json!({
            "url": "http://localhost:3000/page",
            "selector": "main >\n button.save",
            "text": "Save\u{200B}\u{202E} now\u{E0041}\u{0007}",
            "html": "<button>Save</button>",
        })
        .to_string();
        let pick = parse_pick(&raw, "http://localhost:3000/").unwrap();
        assert_eq!(pick["url"], "http://localhost:3000/page");
        assert_eq!(pick["selector"], "main >  button.save");
        assert_eq!(pick["text"], "Save now");
        assert_eq!(pick["html"], "<button>Save</button>");
        assert_eq!(pick["truncated"], false);

        let long = json!({"selector": "a".repeat(9000), "text": "é".repeat(9000), "html": "b".repeat(9000)});
        let pick = parse_pick(&long.to_string(), "http://localhost:3000/").unwrap();
        assert_eq!(
            pick["selector"].as_str().unwrap().chars().count(),
            MAX_SELECTOR
        );
        assert_eq!(pick["text"].as_str().unwrap().chars().count(), MAX_TEXT);
        assert_eq!(pick["html"].as_str().unwrap().chars().count(), MAX_HTML);
        assert_eq!(pick["truncated"], true);
    }

    #[test]
    fn what_is_not_a_pick_stays_out() {
        let fallback = "http://localhost:3000/";
        assert!(parse_pick("not json", fallback).is_none());
        assert!(parse_pick("[1,2]", fallback).is_none());
        assert!(parse_pick(r#"{"text":"no selector"}"#, fallback).is_none());
        assert!(parse_pick(r#"{"selector":"\u200b\u200b"}"#, fallback).is_none());
        let huge = format!(
            r#"{{"selector":"a","text":"{}"}}"#,
            "x".repeat(MAX_PICK_BYTES)
        );
        assert!(parse_pick(&huge, fallback).is_none());
        // A page cannot make its pick claim a scheme it is not on.
        let lying = json!({"selector": "a", "url": "file:///C:/secret"}).to_string();
        assert_eq!(parse_pick(&lying, fallback).unwrap()["url"], fallback);
    }

    #[test]
    fn ports_come_from_what_a_server_prints() {
        let printed = ports_in(
            "  Local:   http://localhost:5173/\n  Network: http://192.168.1.4:5173/\n\
             Listening on 0.0.0.0:8080 and 127.0.0.1:9000, [::1]:7000\n\
             not.localhost:1234 and mylocalhost:4321 and localhost:99999 and localhost:1\n",
        );
        assert_eq!(
            printed.into_iter().collect::<Vec<_>>(),
            vec![5173, 7000, 8080, 9000]
        );
    }
}
