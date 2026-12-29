//! The office: this user at their desk in a room shared with the office's other AI Bridge users,
//! and the daily token leaderboard (docs/desktop/OFFICE.md).
//!
//! The app only connects out, to the office server. Every few seconds it says who this user is,
//! whether an agent of theirs is working, and this install's token totals per local day; the server
//! answers with the room and the leaderboard, masked for this user. Nothing else is sent: no chat
//! text, no file or project names, no models. The one text that goes is what the user types into the
//! office's own chat ([`chat`]), which the server keeps in memory for half an hour at most.
//!
//! The server also keeps a shop: the tokens counted become a wallet, and what the user buys with
//! it stands on their desk in the room. The app only passes the user's choice on (`buy`, `equip`)
//! and keeps the server's answer as it came. The same goes for the look the user chose for their
//! figure (`update_look`): the server keeps it and shows it to everyone, for where the user put
//! the things on their desk (`arrange`), and for the things the user buys for the office's lounge and
//! where they stand there (`room`): everyone sees them, and only their buyer moves them. A gift the
//! user sends someone at their desk (`gift`) is paid from the wallet too, and the gifts under way are
//! kept as the server sent them; so is a coin of the office's music box (`buy_coin`), which plays one
//! song for everyone (`play_song`). The server only says which song plays from when; the page plays it.
//! The same coin plays a game at the office's foosball table ([`foosball`]).
//! While the room is dressed for the New Year the user builds snowmen
//! with everyone (`snowman`); the server keeps them in memory, and the app keeps its list as it came.
//! Who walks about the office freely and where, the page and the server tell each other through
//! [`roam`] several times a second; nothing of it is kept here. A note on a whiteboard goes through
//! [`board`]; the server keeps the notes and the rules against abuse.
//!
//! While the user lets it (`shareStatus`, absent means on), a presence also says whether they are away
//! from the computer and what their calendar holds now, as [`desk`] reads them from Windows and
//! classic Outlook: how long ago the computer was last used, and the kind and end of a meeting or
//! time out of office, never what it is.
//!
//! On unless the user turned it off. `~/.ai-bridge/office.json` holds the user's choices (`enabled`,
//! absent means on; `url`, absent means [`BUILT_IN_URL`]; `shareStatus`, absent means on; the
//! install's random id; `informedAt`, when the user was told about it). A file that cannot be read means off with a notice, and it is not
//! rewritten until the user changes something. Turning the office off, or moving to another server,
//! sends `leave`, and the server forgets this install.

pub mod board;
pub mod chat;
pub mod desk;
pub mod foosball;
pub mod identity;
pub mod roam;
pub mod usage;

use crate::organization::received;
use crate::paths::Paths;
use crate::protocol::{now_ms, MessageType};
use crate::services::Services;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// The office server every install talks to unless the user set another: the organization's
/// ([`crate::organization::OFFICE_URL`]), so a new computer finds the office by itself. Empty in a
/// build that names none: then nothing is sent and the page says there is no server.
pub const BUILT_IN_URL: &str = crate::organization::OFFICE_URL;

/// When a version of the organization's settings that could not be taken is asked for again.
const ORGANIZATION_RETRY: Duration = Duration::from_secs(5 * 60);

pub const FILE_NAME: &str = "office.json";
const NOTICE: &str = "office.json cannot be read. The office is off until you change it here.";
const PROTOCOL: u64 = 1;
/// Seconds between presences until the server says otherwise.
const DEFAULT_EVERY: u64 = 15;
/// How often a turned-off or server-less office looks again (the usage file is still kept).
const QUIET_EVERY: Duration = Duration::from_secs(60);
/// The longest wait after the server could not be reached.
const MAX_BACKOFF: Duration = Duration::from_secs(120);
/// One request: the server is on the office network.
const TIMEOUT: Duration = Duration::from_secs(10);
/// The most of an answer that is read. A room of a few hundred people is far smaller.
const MAX_BODY: usize = 4 * 1024 * 1024;
/// A `leave` the server never took is given up after this many tries.
const LEAVE_TRIES: u32 = 10;
/// A flip of the working state waits this long, so a turn that ends as the next starts is one change.
const SETTLE: Duration = Duration::from_millis(1500);
/// The least between two rounds the room itself asked for: when many people do something at once, each
/// app asks the server for the room twice a second at most, not once for each of them.
const ROOM_EVERY: Duration = Duration::from_millis(500);
const BAD_URL: &str =
    "The office server's address must be a full address such as http://office.example:7420.";
const NOT_CONNECTED: &str = "The office is not connected, so nothing can be bought now.";
/// The code of a refusal from a server older than gifts (it answers 404 with no code).
pub const NO_GIFTS: &str = "noGifts";
const NO_GIFTS_REASON: &str = "This office server is older than gifts, so none can be sent.";
/// The code of a refusal from a server older than the music box (it answers 404 with no code).
pub const NO_MUSIC: &str = "noMusic";
const NO_MUSIC_REASON: &str =
    "This office server is older than the music box, so it plays nothing.";
/// The code of a refusal from a server older than snowmen (it answers 404 with no code).
pub const NO_SNOWMEN: &str = "noSnowmen";
const NO_SNOWMEN_REASON: &str = "This office server is older than snowmen, so none can be built.";
const WRONG_ANSWER: &str = "The office server sent an answer this app does not understand.";

/// What the user chose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Config {
    enabled: Option<bool>,
    url: Option<String>,
    /// `Some(false)` when the user keeps away and the calendar to themselves.
    share_status: Option<bool>,
    install: Option<String>,
    informed_at: Option<u64>,
}

impl Config {
    fn on(&self) -> bool {
        self.enabled != Some(false)
    }

    fn shares_status(&self) -> bool {
        self.share_status != Some(false)
    }

    fn effective_url(&self) -> String {
        self.url.clone().unwrap_or_else(|| BUILT_IN_URL.to_owned())
    }

    fn to_json(&self) -> Value {
        let mut out = Map::new();
        if let Some(enabled) = self.enabled {
            out.insert("enabled".into(), enabled.into());
        }
        if let Some(url) = &self.url {
            out.insert("url".into(), url.clone().into());
        }
        if let Some(share) = self.share_status {
            out.insert("shareStatus".into(), share.into());
        }
        if let Some(install) = &self.install {
            out.insert("install".into(), install.clone().into());
        }
        if let Some(at) = self.informed_at {
            out.insert("informedAt".into(), at.into());
        }
        Value::Object(out)
    }
}

fn parse_config(bytes: &[u8]) -> Option<Config> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    let field = |key: &str| object.get(key).filter(|v| !v.is_null());
    let enabled = match field("enabled") {
        Some(v) => Some(v.as_bool()?),
        None => None,
    };
    let url = match field("url") {
        Some(v) => normalize_url(v.as_str()?).ok()?,
        None => None,
    };
    let share_status = match field("shareStatus") {
        Some(v) => Some(v.as_bool()?),
        None => None,
    };
    let install = match field("install") {
        Some(v) => Some(v.as_str().filter(|s| install_ok(s))?.to_owned()),
        None => None,
    };
    let informed_at = match field("informedAt") {
        Some(v) => Some(v.as_u64()?),
        None => None,
    };
    Some(Config {
        enabled,
        url,
        share_status,
        install,
        informed_at,
    })
}

/// An address the user typed: empty means none, else a plain `http` or `https` address with a host
/// and no user, query or fragment, kept without its trailing slash.
fn normalize_url(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let url = url::Url::parse(text).map_err(|_| BAD_URL.to_owned())?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| !host.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    if !plain {
        return Err(BAD_URL.to_owned());
    }
    Ok(Some(text.trim_end_matches('/').to_owned()))
}

fn install_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Where the office stands, as the page shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The user turned it off, or its file cannot be read.
    Off,
    /// No address: the built-in one is empty and the user set none.
    NoServer,
    /// On, and the first answer has not come yet.
    Connecting,
    Connected,
    Unreachable,
    /// The office's admin closed the office to this user: the server answers and says so.
    Banned,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Off => "off",
            Phase::NoServer => "noServer",
            Phase::Connecting => "connecting",
            Phase::Connected => "connected",
            Phase::Unreachable => "unreachable",
            Phase::Banned => "banned",
        }
    }
}

struct Inner {
    /// The user's choices, or why the file could not be read.
    config: Result<Config, String>,
    name: String,
    working: bool,
    phase: Phase,
    error: Option<String>,
    at: u64,
    /// The server's answer, as it sent it: `people`, `leaderboard`, `shop`, `now`.
    people: Value,
    leaderboard: Value,
    /// Null until a server with a shop answers.
    shop: Value,
    /// The user's own look as the server keeps it; null until a server that keeps looks answers.
    look: Value,
    /// Where the user put the things on their desk, as the server keeps it; null until a server that
    /// keeps arrangements answers.
    arrangement: Value,
    /// The things in the office as the server sent them (every placed one, and the user's own put
    /// away); null until a server that sells things for the office answers.
    room_items: Value,
    /// The office's theme today (`"newyear"`) as the server sent it; null when it has none or is a
    /// server from before themes.
    theme: Value,
    /// Who visits the office now (`{ name, since, until }`) as the server sent it; null when nobody.
    visitor: Value,
    /// The gifts under way (`[{ id, item, from, to, start, lasts }]`) as the server sent them; null
    /// when it sends none: a server from before gifts, or one whose admin turned them off.
    gifts: Value,
    /// The music box (`{ coinPrice, coins, songs, plays }`) as the server sent it; null from a server
    /// from before it, or one whose admin turned it off.
    music: Value,
    /// The foosball table (`{ coinPrice, coins, keeper?, share?, matches, wins }`) as the server sent it;
    /// null from a server from before it, or one whose admin closed it.
    foosball: Value,
    /// The snowmen in the office (`[{ id, x, z, balls, parts, by, at }]`) as the server sent them;
    /// null when it sends none: a server from before snowmen, or a room not dressed for the New Year.
    snowmen: Value,
    /// The bowls of the office's cats (`[{ id, lasts, at, by }]`) as the server sent them; null from a
    /// server before them.
    bowls: Value,
    /// The notes on the whiteboards (`{ maxChars, maxNotes, maxEach, days, notes }`) as the server sent
    /// them; null from a server without them, or one whose admin turned writing off.
    board: Value,
    /// Who walks about freely and whether everyone may carry the office's things (`{ roamers, carry }`)
    /// as the server's last presence answer had it; null from a server from before it.
    roam: Value,
    server_now: Option<u64>,
    /// How far the server's clock is ahead of this computer's, in milliseconds, as the last answer
    /// measured it (its `now` against the middle of the request). The room runs on the server's
    /// clock, so every computer shows the same walk at the same moment.
    clock_offset: Option<i64>,
    every: u64,
    failures: u32,
    /// A server this install has to leave, and how often that was tried.
    leaving: Option<(String, u32)>,
    /// Whether the office lets what the agent spends at a computer nobody is at count, as its
    /// server last said (`shop.fairPlay.countsUnattended`). `false` until a server says so, and it
    /// stays what the last answer said while the office is off or cannot be reached.
    counts_unattended: bool,
    /// The last view sent to the windows, without its clock fields.
    pushed: Option<Value>,
    /// The version of the organization's settings the server's last answer named, until
    /// [`Office::take_organization`] looked at it: `Some("")` when it has none, `None` from a server
    /// that knows of none.
    organization_told: Option<String>,
    /// The version of the settings this computer keeps and when they came.
    organization: Option<(String, u64)>,
    /// A version that could not be taken, and when to ask for it again.
    organization_retry: Option<(String, Instant)>,
    /// The number the host shows on the app's icon now ([`Host::show_badge`](crate::host::Host::show_badge)).
    badge: u64,
}

/// What the user asked of the office's shop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopRequest {
    /// Buy `item`. With `slot` (its own, or a copy slot such as `lamp.2`) a desk's thing owned
    /// already is bought once more, as a copy; `place` (`{ x, z, turn }` on the desk, only with a
    /// slot) is where it stands. Both go to the server only when given, and as they came: the server
    /// checks them.
    Buy {
        item: String,
        slot: Option<String>,
        place: Option<Value>,
    },
    /// `item` `None` takes the slot's item off; `place` (only with an item) is where it stands.
    Equip {
        slot: String,
        item: Option<String>,
        place: Option<Value>,
    },
}

/// What the user asked of the things in the office. The place is passed on as it came, a `floor`
/// in it included; the server checks it.
#[derive(Debug, Clone, PartialEq)]
pub enum RoomRequest {
    /// Buy `item` for the office and stand it at `place` (`{ x, z, turn }` in the lounge).
    Buy { item: String, place: Value },
    /// Stand the thing `id` at `place`, or with null put the user's own away.
    Place { id: u64, place: Value },
    /// Turn the lamp or fireplace `id` on or off for everyone.
    Switch { id: u64, on: bool },
}

/// The office server said no to a shop request: its `code` for the page, its reason in English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub code: String,
    pub reason: String,
}

/// What the presence answer holds for the page.
struct PresenceAnswer {
    people: Value,
    leaderboard: Value,
    shop: Value,
    look: Value,
    arrangement: Value,
    room_items: Value,
    theme: Value,
    visitor: Value,
    gifts: Value,
    music: Value,
    foosball: Value,
    snowmen: Value,
    bowls: Value,
    board: Value,
    roam: Value,
    organization: Option<String>,
    now: Option<u64>,
    every: u64,
}

/// What the user changed in Settings or on the notice.
#[derive(Debug, Default, Clone)]
pub struct OfficeUpdate {
    pub enabled: Option<bool>,
    /// `Some("")` clears the user's own address.
    pub url: Option<String>,
    /// Whether a presence says the user is away and what their calendar holds.
    pub share_status: Option<bool>,
    /// The user saw the notice.
    pub informed: bool,
}

pub struct Office {
    data_dir: PathBuf,
    id: String,
    version: String,
    inner: Mutex<Inner>,
    book: Mutex<usage::Book>,
    wake: Notify,
    /// The display name is looked up once, off the async threads.
    named: OnceLock<()>,
    /// The chat's leases, what the server said about chat and the lines heard; in memory only.
    chat: chat::Chat,
    /// Where away and the calendar are read from.
    sensor: Arc<dyn desk::Sensor>,
    /// The calendar's items of the last read, and when to read it next; in memory only.
    calendar: Mutex<Calendar>,
    /// A read of the calendar is out.
    reading: AtomicBool,
    /// The last invitation to foosball the user was told of; in memory only.
    foosball_told: AtomicU64,
}

/// The calendar as the last read found it.
#[derive(Default)]
struct Calendar {
    spans: Vec<desk::Span>,
    /// `None`: read at the next chance.
    next: Option<Instant>,
    /// The last read failed, and that was logged.
    failed: bool,
}

impl Office {
    pub fn new(paths: &Paths, version: &str) -> Self {
        // Tests never ask this computer or its Outlook; the ones about it put in a sensor of their own.
        #[cfg(not(test))]
        let sensor: Arc<dyn desk::Sensor> = Arc::new(desk::SystemSensor);
        #[cfg(test)]
        let sensor: Arc<dyn desk::Sensor> = Arc::new(desk::NoSensor);
        Self::with_sensor(paths, version, sensor)
    }

    pub fn with_sensor(paths: &Paths, version: &str, sensor: Arc<dyn desk::Sensor>) -> Self {
        let data_dir = paths.data_dir();
        let config = read_config(&data_dir.join(FILE_NAME));
        let login = paths.user_name();
        let id = identity::person_id(&login);
        let name = identity::clean_name(&login);
        let phase = initial_phase(&config);
        let organization = received::read(&data_dir).map(|kept| (kept.version, kept.at));
        Self {
            book: Mutex::new(usage::Book::open(&data_dir)),
            data_dir,
            id,
            version: version.to_owned(),
            inner: Mutex::new(Inner {
                config,
                name: if name.is_empty() { "?".into() } else { name },
                working: false,
                phase,
                error: None,
                at: now_ms(),
                people: Value::Array(Vec::new()),
                leaderboard: Value::Null,
                shop: Value::Null,
                look: Value::Null,
                arrangement: Value::Null,
                room_items: Value::Null,
                theme: Value::Null,
                visitor: Value::Null,
                gifts: Value::Null,
                music: Value::Null,
                foosball: Value::Null,
                snowmen: Value::Null,
                bowls: Value::Null,
                board: Value::Null,
                roam: Value::Null,
                server_now: None,
                clock_offset: None,
                every: DEFAULT_EVERY,
                failures: 0,
                leaving: None,
                counts_unattended: false,
                pushed: None,
                organization_told: None,
                organization,
                organization_retry: None,
                badge: 0,
            }),
            wake: Notify::new(),
            named: OnceLock::new(),
            chat: chat::Chat::default(),
            sensor,
            calendar: Mutex::new(Calendar::default()),
            reading: AtomicBool::new(false),
            foosball_told: AtomicU64::new(0),
        }
    }

    fn calendar(&self) -> MutexGuard<'_, Calendar> {
        self.calendar.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Whether the office is on, has an address and may say away and the calendar.
    fn shares_status(&self) -> bool {
        matches!(&self.lock().config, Ok(c) if c.on() && c.shares_status() && !c.effective_url().is_empty())
    }

    /// Starts a read of the calendar when one is due and none is out; the next presence after it
    /// ends carries what it found.
    pub fn read_calendar_if_due(self: &Arc<Self>) {
        if !self.shares_status() {
            return;
        }
        if self
            .calendar()
            .next
            .is_some_and(|next| Instant::now() < next)
        {
            return;
        }
        if self.reading.swap(true, Ordering::AcqRel) {
            return;
        }
        let office = Arc::clone(self);
        tokio::spawn(async move {
            let read = office.sensor.calendar().await;
            office.took_calendar(read);
            office.reading.store(false, Ordering::Release);
        });
    }

    fn took_calendar(&self, read: Result<desk::Read, String>) {
        // Turned off while the read was out: what it found is not kept.
        if !self.shares_status() {
            return;
        }
        let mut calendar = self.calendar();
        match read {
            Ok(read) => {
                calendar.spans = match read {
                    desk::Read::Items(spans) => spans,
                    desk::Read::NoOutlook => Vec::new(),
                };
                calendar.next = Some(Instant::now() + desk::CALENDAR_EVERY);
                calendar.failed = false;
            }
            Err(error) => {
                // What was read before still holds its times; the next try comes sooner.
                if !calendar.failed {
                    tracing::info!(%error, "Outlook's calendar could not be read for the office");
                }
                calendar.next = Some(Instant::now() + desk::CALENDAR_RETRY);
                calendar.failed = true;
            }
        }
    }

    /// What a presence adds when the user shares it: `awaySeconds` while they are away from the
    /// computer, and `calendar` while it holds something now.
    fn status_fields(&self, now: u64) -> Map<String, Value> {
        let mut fields = Map::new();
        let idle = self.sensor.idle();
        if desk::active(idle) {
            fields.insert("active".into(), true.into());
        }
        if let Some(seconds) = desk::away_seconds(idle) {
            fields.insert("awaySeconds".into(), seconds.into());
        }
        if let Some((busy, end)) = desk::busy_at(&self.calendar().spans, now) {
            fields.insert(
                "calendar".into(),
                json!({ "busy": busy.name(), "endsInSeconds": (end - now).div_ceil(1000) }),
            );
        }
        fields
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn book(&self) -> MutexGuard<'_, usage::Book> {
        self.book.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn path(&self) -> PathBuf {
        self.data_dir.join(FILE_NAME)
    }

    /// Wakes the loop: a choice changed.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// What `GET_OFFICE` answers and `OFFICE_CHANGED` carries.
    pub fn view(&self) -> Map<String, Value> {
        let inner = self.lock();
        let today = usage::today();
        let tokens = self.book().on(&today);
        let (enabled, url, custom, share, informed, notice) = match &inner.config {
            Ok(config) => (
                config.on(),
                config.effective_url(),
                config.url.clone(),
                config.shares_status(),
                config.informed_at.is_some(),
                None,
            ),
            Err(reason) => (false, String::new(), None, true, true, Some(reason.clone())),
        };
        let mut view = Map::new();
        view.insert("enabled".into(), enabled.into());
        view.insert("url".into(), url.into());
        view.insert("customUrl".into(), custom.map_or(Value::Null, Value::from));
        view.insert("shareStatus".into(), share.into());
        view.insert("builtInUrl".into(), BUILT_IN_URL.into());
        view.insert("informed".into(), informed.into());
        view.insert("notice".into(), notice.map_or(Value::Null, Value::from));
        view.insert(
            "me".into(),
            json!({
                "id": self.id,
                "name": inner.name,
                "state": if inner.working { "working" } else { "idle" },
            }),
        );
        view.insert(
            "status".into(),
            json!({ "phase": inner.phase.name(), "error": inner.error, "at": inner.at }),
        );
        view.insert("people".into(), inner.people.clone());
        view.insert("leaderboard".into(), inner.leaderboard.clone());
        view.insert("shop".into(), inner.shop.clone());
        view.insert("look".into(), inner.look.clone());
        view.insert("arrangement".into(), inner.arrangement.clone());
        view.insert("roomItems".into(), inner.room_items.clone());
        view.insert("theme".into(), inner.theme.clone());
        view.insert("visitor".into(), inner.visitor.clone());
        view.insert("gifts".into(), inner.gifts.clone());
        view.insert("music".into(), inner.music.clone());
        view.insert("foosball".into(), inner.foosball.clone());
        view.insert("snowmen".into(), inner.snowmen.clone());
        view.insert("bowls".into(), inner.bowls.clone());
        view.insert("board".into(), inner.board.clone());
        view.insert("roam".into(), inner.roam.clone());
        // When this server's settings of the organization came; null while there are none.
        view.insert(
            "organizationAt".into(),
            inner
                .organization
                .as_ref()
                .map_or(Value::Null, |(_, at)| (*at).into()),
        );
        view.insert(
            "serverNow".into(),
            inner.server_now.map_or(Value::Null, Value::from),
        );
        view.insert(
            "clockOffset".into(),
            inner.clock_offset.map_or(Value::Null, Value::from),
        );
        view.insert("every".into(), inner.every.into());
        view.insert("chat".into(), self.chat_view(&inner).into());
        view.insert("chatUnread".into(), self.chat_unread(&inner).into());
        view.insert("chatMentions".into(), self.chat_mentions(&inner).into());
        view.insert(
            "today".into(),
            json!({ "date": today, "input": tokens.input, "output": tokens.output }),
        );
        view
    }

    /// The user changed something. The file is written (an unreadable one first kept as
    /// `office.json.bad`), and a server this install leaves is queued for `leave`.
    pub fn update(&self, update: OfficeUpdate) -> Result<(), String> {
        let url = match &update.url {
            Some(text) => Some(normalize_url(text)?),
            None => None,
        };
        let mut inner = self.lock();
        let unreadable = inner.config.is_err();
        let before = inner.config.clone().unwrap_or_default();
        let mut config = before.clone();
        if let Some(enabled) = update.enabled {
            // Absent means on: a user who turns it on again gets the default back.
            config.enabled = (!enabled).then_some(false);
        }
        if let Some(url) = url {
            config.url = url;
        }
        if let Some(share) = update.share_status {
            // Absent means on, as for `enabled`.
            config.share_status = (!share).then_some(false);
        }
        if update.informed && config.informed_at.is_none() {
            config.informed_at = Some(now_ms());
        }
        if !unreadable && config == before {
            return Ok(());
        }
        if unreadable {
            let bad = self.data_dir.join(format!("{FILE_NAME}.bad"));
            if let Err(error) = std::fs::copy(self.path(), &bad) {
                tracing::warn!(%error, "could not keep the unreadable office file aside");
            }
        }
        write_config(&self.path(), &config)
            .map_err(|error| format!("Could not save the office's settings: {error}"))?;
        // Leave the server this install was on when it is turned off or moved.
        let was = (!unreadable && before.on()).then(|| before.effective_url());
        let now = config.on().then(|| config.effective_url());
        if let Some(old) = was.filter(|old| !old.is_empty() && Some(old) != now.as_ref()) {
            inner.leaving = Some((old, 0));
            inner.people = Value::Array(Vec::new());
            inner.leaderboard = Value::Null;
            inner.shop = Value::Null;
            inner.look = Value::Null;
            inner.arrangement = Value::Null;
            inner.room_items = Value::Null;
            inner.theme = Value::Null;
            inner.visitor = Value::Null;
            inner.gifts = Value::Null;
            inner.music = Value::Null;
            inner.foosball = Value::Null;
            inner.snowmen = Value::Null;
            inner.bowls = Value::Null;
            inner.board = Value::Null;
            inner.roam = Value::Null;
            inner.server_now = None;
            inner.clock_offset = None;
        }
        let shared = !unreadable && before.shares_status();
        let shares = config.shares_status();
        inner.config = Ok(config);
        if shared != shares {
            // Turned off: what was read is forgotten. Turned on: read at the next round.
            *self.calendar() = Calendar::default();
        }
        inner.phase = initial_phase(&inner.config);
        inner.error = None;
        inner.failures = 0;
        inner.at = now_ms();
        Ok(())
    }

    /// Sends the view to every window when it changed since the last time, apart from its clocks, and
    /// has the host show how many unread lines named the user on the app's icon.
    pub fn push_if_changed(&self, services: &Services) {
        let view = self.view();
        let mut fingerprint = Value::Object(view.clone());
        fingerprint["status"]["at"] = Value::Null;
        fingerprint["serverNow"] = Value::Null;
        // It moves by a few milliseconds at every presence; the next push carries the newest.
        fingerprint["clockOffset"] = Value::Null;
        let mentions = view["chatMentions"].as_u64().unwrap_or_default();
        let badge_changed = {
            let mut inner = self.lock();
            if inner.pushed.as_ref() == Some(&fingerprint) {
                return;
            }
            inner.pushed = Some(fingerprint);
            std::mem::replace(&mut inner.badge, mentions) != mentions
        };
        if badge_changed {
            services.host.show_badge(mentions);
        }
        services.broadcast(MessageType::OFFICE_CHANGED, view);
    }

    /// Whether what the agent spends now is spent at a computer nobody is at, and so does not count:
    /// nobody has used the computer for [`usage::UNATTENDED_AFTER`], and the office's admin has not
    /// let those tokens count.
    fn unattended(&self) -> bool {
        !self.lock().counts_unattended && desk::unattended(self.sensor.idle())
    }

    /// One round: the token book is written, a pending `leave` is sent, then this user's presence.
    /// Answers how long to wait before the next round.
    pub async fn beat(&self, working: bool) -> Duration {
        // What the agent spends while nobody has used the computer for half an hour is not counted
        // from here to the next round. Read here, never sent, and so whatever the user shares.
        usage::set_unattended(self.unattended());
        self.book().flush();
        self.lock().working = working;
        self.leave_if_asked().await;
        let status = if self.shares_status() {
            self.status_fields(now_ms())
        } else {
            Map::new()
        };
        let (url, body) = {
            let mut inner = self.lock();
            let config = match &inner.config {
                Ok(config) if config.on() => config.clone(),
                _ => {
                    set_quiet(&mut inner, Phase::Off);
                    return QUIET_EVERY;
                }
            };
            let url = config.effective_url();
            if url.is_empty() {
                set_quiet(&mut inner, Phase::NoServer);
                return QUIET_EVERY;
            }
            if self.id.is_empty() {
                set_quiet(&mut inner, Phase::Off);
                inner.error = Some("This computer did not say who is signed in.".into());
                return QUIET_EVERY;
            }
            let install = self.install(&mut inner, config);
            let mut body = json!({
                "protocol": PROTOCOL,
                "user": self.id,
                "name": inner.name,
                "install": install,
                "state": if working { "working" } else { "idle" },
                "app": self.version,
                "usage": self.book().days_json(usage::SENT_DAYS),
            });
            if let Some(body) = body.as_object_mut() {
                body.extend(status);
            }
            (url, body)
        };
        let sent = now_ms();
        let answer = send(&url, "/v1/presence", &body).await;
        let received = now_ms();
        let mut inner = self.lock();
        // The user may have turned it off or moved it while the request was out.
        let still = matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url);
        if !still {
            return Duration::ZERO;
        }
        inner.at = now_ms();
        let answer = match answer {
            // The office's admin closed the office to this user. Nothing of the room is shown, and
            // the app asks again now and then, so it opens by itself when the admin opens it.
            Ok((403, said)) if said["code"] == "banned" => {
                if inner.phase != Phase::Banned {
                    tracing::info!("the office's admin has closed the office to this user");
                }
                set_quiet(&mut inner, Phase::Banned);
                inner.failures = 0;
                return MAX_BACKOFF;
            }
            Ok((status, said)) if !(200..300).contains(&status) => Err(refusal_text(status, &said)),
            Ok((_, said)) => Ok(said),
            Err(error) => Err(error),
        };
        match answer.and_then(read_presence_answer) {
            Ok(answer) => {
                inner.phase = Phase::Connected;
                inner.error = None;
                inner.failures = 0;
                inner.people = answer.people;
                inner.leaderboard = answer.leaderboard;
                inner.shop = answer.shop;
                // The office's admin decides whether what is spent with nobody there counts. When
                // it does, it does from this answer on; when it no longer does, from the next round.
                inner.counts_unattended = inner.shop["fairPlay"]["countsUnattended"] == true;
                if inner.counts_unattended {
                    usage::set_unattended(false);
                }
                inner.look = answer.look;
                inner.arrangement = answer.arrangement;
                inner.room_items = answer.room_items;
                inner.theme = answer.theme;
                inner.visitor = answer.visitor;
                inner.gifts = answer.gifts;
                inner.music = answer.music;
                inner.foosball = answer.foosball;
                inner.snowmen = answer.snowmen;
                inner.bowls = answer.bowls;
                inner.board = answer.board;
                inner.roam = answer.roam;
                inner.organization_told = answer.organization;
                inner.server_now = answer.now;
                inner.clock_offset = answer.now.map(|now| clock_offset(now, sent, received));
                inner.every = answer.every;
                Duration::from_secs(answer.every)
            }
            Err(error) => {
                if inner.phase != Phase::Unreachable {
                    tracing::info!(%error, "the office server could not be reached");
                }
                inner.phase = Phase::Unreachable;
                inner.error = Some(error);
                inner.failures = inner.failures.saturating_add(1);
                let wait =
                    Duration::from_secs(DEFAULT_EVERY).saturating_mul(1 << inner.failures.min(4));
                wait.min(MAX_BACKOFF)
            }
        }
    }

    /// Takes the organization's settings the server has and this computer does not, or drops them when
    /// it has none any more (`organization::received`). Whether anything changed; then every page
    /// asks again for what it shows of them.
    pub async fn take_organization(&self, services: &Services) -> bool {
        let told = {
            let mut inner = self.lock();
            let Some(told) = inner.organization_told.take() else {
                return false;
            };
            let kept = inner.organization.as_ref().map(|(version, _)| version);
            let waits = matches!(&inner.organization_retry,
                Some((version, until)) if *version == told && Instant::now() < *until);
            if kept.map_or("", String::as_str) == told || waits {
                return false;
            }
            told
        };
        let before = received::read(&self.data_dir);
        let taken = if told.is_empty() {
            received::forget(&self.data_dir).map(|()| None)
        } else {
            self.organization_of_server().await.map(Some)
        };
        let taken = match taken {
            Ok(taken) => taken,
            Err(error) => {
                tracing::warn!(%error, "the organization's settings could not be taken from the office server");
                self.lock().organization_retry = Some((told, Instant::now() + ORGANIZATION_RETRY));
                return false;
            }
        };
        tracing::info!(
            version = told,
            "the organization's settings came from the office server"
        );
        {
            let mut inner = self.lock();
            inner.organization_retry = None;
            inner.organization = taken.as_ref().map(|new| (new.version.clone(), new.at));
        }
        if let Err(error) = services.atlassian.bind_tokens() {
            tracing::warn!(%error, "the saved tokens could not be tied to their servers");
        }
        if let Err(error) = services.native.config.fill_from_organization() {
            tracing::warn!(%error, "the organization's gateway could not be put into the profile");
        }
        // The settings file holds a list of its own from the first start on, so an empty one, or the
        // one the server gave before, takes the new one.
        let models = |given: &Option<received::Received>| match given {
            Some(given) => crate::organization::listed(&given.image_models),
            None => json!([]),
        };
        let (old, new) = (models(&before), models(&taken));
        let key = "chatCompletionsImageModels";
        let set = services.settings.read_file().await.get(key).cloned();
        if old != new && set.is_none_or(|set| set == json!([]) || set == old) {
            services.settings.save_setting_to_file(key, &new).await;
        }
        services.broadcast(MessageType::ORGANIZATION_CHANGED, Map::new());
        services.atlassian_reviews.look_now();
        true
    }

    async fn organization_of_server(&self) -> Result<received::Received, String> {
        let (url, answer) = self
            .ask("/v1/organization", json!({}))
            .await?
            .map_err(|refused| refused.reason)?;
        let version = answer["version"].as_str().unwrap_or_default();
        let organization = answer.get("organization").filter(|given| given.is_object());
        match organization {
            Some(given) if !version.is_empty() => {
                received::keep(&self.data_dir, &url, version, now_ms(), given)
            }
            _ => Err(WRONG_ANSWER.to_owned()),
        }
    }

    /// Buys an item or puts one on the desk, on the server this install is connected to. `Ok(None)`
    /// when the server did it (its new shop is kept), `Ok(Some(_))` when it said no, an error when it
    /// could not be asked.
    pub async fn shop(&self, request: ShopRequest) -> Result<Option<Refused>, String> {
        let (path, mut fields, place) = match request {
            ShopRequest::Buy { item, slot, place } => {
                let mut fields = json!({ "item": item });
                if let Some(slot) = slot {
                    fields["slot"] = Value::String(slot);
                }
                ("/v1/shop/buy", fields, place)
            }
            ShopRequest::Equip { slot, item, place } => (
                "/v1/shop/equip",
                json!({ "slot": slot, "item": item }),
                place,
            ),
        };
        // Only when given: a request without them is the one an app before copies sent.
        if let Some(place) = place {
            fields["place"] = place;
        }
        let (url, answer) = match self.ask(path, fields).await? {
            Ok(done) => done,
            Err(refused) => return Ok(Some(refused)),
        };
        let shop = answer
            .get("shop")
            .filter(|shop| shop.is_object())
            .cloned()
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let mut inner = self.lock();
        // The user may have turned it off or moved it while the request was out.
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.shop = shop;
        }
        Ok(None)
    }

    /// Keeps `look` as the user's look on the server this install is connected to; an empty object
    /// goes back to the look the app gives everyone who chose none. Answers as [`Self::shop`].
    pub async fn update_look(&self, look: Value) -> Result<Option<Refused>, String> {
        let (url, answer) = match self.ask("/v1/look", json!({ "look": look })).await? {
            Ok(done) => done,
            Err(refused) => return Ok(Some(refused)),
        };
        let look = answer
            .get("look")
            .filter(|look| look.is_object())
            .cloned()
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.look = look;
        }
        Ok(None)
    }

    /// Keeps `arrangement` (per slot, where its thing stands on the user's desk) on the server this
    /// install is connected to; an empty object puts everything back in its standard place. Answers as
    /// [`Self::shop`]; the arrangement the server says it kept is kept as it sent it.
    pub async fn arrange(&self, arrangement: Value) -> Result<Option<Refused>, String> {
        let fields = json!({ "arrangement": arrangement });
        let (url, answer) = match self.ask("/v1/desk/arrange", fields).await? {
            Ok(done) => done,
            Err(refused) => return Ok(Some(refused)),
        };
        let arrangement = answer
            .get("arrangement")
            .filter(|arrangement| arrangement.is_object())
            .cloned()
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.arrangement = arrangement;
        }
        Ok(None)
    }

    /// Buys a thing for the office, moves one or turns one on or off, on the server this install is
    /// connected to. `Ok(Ok(bought))` when the server did it (its new shop and things are kept;
    /// `bought` is the new thing's id after a purchase), `Ok(Err(_))` when it said no, an error when it
    /// could not be asked.
    pub async fn room(&self, request: RoomRequest) -> Result<Result<Option<u64>, Refused>, String> {
        let (path, fields) = match request {
            RoomRequest::Buy { item, place } => {
                ("/v1/room/buy", json!({ "item": item, "place": place }))
            }
            RoomRequest::Place { id, place } => {
                ("/v1/room/place", json!({ "id": id, "place": place }))
            }
            RoomRequest::Switch { id, on } => ("/v1/room/switch", json!({ "id": id, "on": on })),
        };
        let (url, body) = self.request(fields)?;
        let (status, answer) = send(&url, path, &body).await?;
        if status == 404 && path == "/v1/room/switch" && answer["code"].as_str().is_none() {
            return Ok(Err(roam::too_old()));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        let shop = answer
            .get("shop")
            .filter(|shop| shop.is_object())
            .cloned()
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let room_items = answer
            .get("roomItems")
            .filter(|things| things.is_array())
            .cloned()
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.shop = shop;
            inner.room_items = room_items;
        }
        Ok(Ok(answer["bought"].as_u64()))
    }

    /// Sends `item` as a gift to `to`, both already checked by the caller, on the server this install
    /// is connected to. `Ok(Ok(gift))` with the gift as the server sent it when it did it (its new shop
    /// and the gifts under way are kept), `Ok(Err(_))` when it said no (`noGifts` when it is older than
    /// gifts), an error when it could not be asked.
    pub async fn gift(&self, to: &str, item: &str) -> Result<Result<Value, Refused>, String> {
        let (url, body) = self.request(json!({ "to": to, "item": item }))?;
        let (status, answer) = send(&url, "/v1/gift", &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(Refused {
                code: NO_GIFTS.to_owned(),
                reason: NO_GIFTS_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        let wrong = || WRONG_ANSWER.to_owned();
        let shop = answer
            .get("shop")
            .filter(|shop| shop.is_object())
            .ok_or_else(wrong)?;
        let gifts = answer
            .get("gifts")
            .filter(|gifts| gifts.is_array())
            .ok_or_else(wrong)?;
        let gift = answer
            .get("gift")
            .filter(|gift| gift.is_object())
            .ok_or_else(wrong)?;
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.shop = shop.clone();
            inner.gifts = gifts.clone();
        }
        Ok(Ok(gift.clone()))
    }

    /// Buys one coin, for the office's music box or its foosball table, for the user's tokens. Answers as [`Office::play_song`].
    pub async fn buy_coin(&self) -> Result<Result<(), Refused>, String> {
        self.music("/v1/music/coin", json!({})).await
    }

    /// Puts `song`, checked by the caller, on for everyone in the office, for one of the user's coins.
    /// `Ok(Ok(()))` when the server did it (its new shop and music box are kept), `Ok(Err(_))` when it
    /// said no (`noMusic` when it is older than the music box), an error when it could not be asked.
    pub async fn play_song(&self, song: &str) -> Result<Result<(), Refused>, String> {
        self.music("/v1/music/play", json!({ "song": song })).await
    }

    async fn music(&self, path: &str, fields: Value) -> Result<Result<(), Refused>, String> {
        let (url, body) = self.request(fields)?;
        let (status, answer) = send(&url, path, &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(Refused {
                code: NO_MUSIC.to_owned(),
                reason: NO_MUSIC_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        let kept = |field: &str| foosball::object(&answer, field);
        // One of the two may be absent: what the office's admin turned off, or a server from before
        // foosball.
        let (shop, music, table) = (kept("shop"), kept("music"), kept("foosball"));
        if shop.is_null() || (music.is_null() && table.is_null()) {
            return Err(WRONG_ANSWER.to_owned());
        }
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.shop = shop;
            inner.music = music;
            inner.foosball = table;
        }
        Ok(Ok(()))
    }

    /// Builds a snowman with everyone on the server this install is connected to: `fields` (an
    /// `action` and what it names, checked by the caller) go to `POST /v1/snowman` as they came.
    /// `Ok(Ok(()))` when the server did it (its list of snowmen is kept), `Ok(Err(_))` when it said no
    /// (`noSnowmen` when it is older than snowmen), an error when it could not be asked.
    pub async fn snowman(&self, fields: Value) -> Result<Result<(), Refused>, String> {
        let (url, body) = self.request(fields)?;
        let (status, answer) = send(&url, "/v1/snowman", &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(Refused {
                code: NO_SNOWMEN.to_owned(),
                reason: NO_SNOWMEN_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        let snowmen = answer
            .get("snowmen")
            .filter(|snowmen| snowmen.is_array())
            .ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.snowmen = snowmen.clone();
        }
        Ok(Ok(()))
    }

    /// Posts one of the user's choices, `fields` beside who is asking, to the server this install is
    /// connected to. `Ok(Ok(_))` with the server's address and answer when it did it, `Ok(Err(_))`
    /// when it said no, an error when it could not be asked.
    async fn ask(
        &self,
        path: &str,
        fields: Value,
    ) -> Result<Result<(String, Value), Refused>, String> {
        let (url, body) = self.request(fields)?;
        let (status, answer) = send(&url, path, &body).await?;
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        Ok(Ok((url, answer)))
    }

    /// The address of the server this install is connected to and the body of a request to it:
    /// `fields` beside who is asking. An error while the office is not connected.
    fn request(&self, fields: Value) -> Result<(String, Value), String> {
        let inner = self.lock();
        let config = match &inner.config {
            Ok(config) if config.on() && inner.phase == Phase::Connected => config,
            _ => return Err(NOT_CONNECTED.to_owned()),
        };
        let url = config.effective_url();
        let Some(install) = config.install.clone().filter(|_| !url.is_empty()) else {
            return Err(NOT_CONNECTED.to_owned());
        };
        let mut body = json!({ "protocol": PROTOCOL, "user": self.id, "install": install });
        if let (Some(body), Value::Object(fields)) = (body.as_object_mut(), fields) {
            body.extend(fields);
        }
        Ok((url, body))
    }

    /// This install's random id, made and saved the first time it is needed.
    fn install(&self, inner: &mut Inner, mut config: Config) -> String {
        if let Some(install) = config.install.clone() {
            return install;
        }
        let install = uuid::Uuid::new_v4().to_string();
        config.install = Some(install.clone());
        if let Err(error) = write_config(&self.path(), &config) {
            tracing::warn!(%error, "could not save the office's install id");
        }
        inner.config = Ok(config);
        install
    }

    async fn leave_if_asked(&self) {
        let (url, install) = {
            let inner = self.lock();
            let Some((url, _)) = inner.leaving.clone() else {
                return;
            };
            let install = inner.config.as_ref().ok().and_then(|c| c.install.clone());
            (url, install)
        };
        let Some(install) = install else {
            // Never sent a presence: nothing to forget.
            self.lock().leaving = None;
            return;
        };
        let body = json!({ "protocol": PROTOCOL, "user": self.id, "install": install });
        let sent = post(&url, "/v1/leave", &body).await;
        let mut inner = self.lock();
        match (sent, inner.leaving.as_mut()) {
            (Ok(_), Some((leaving, _))) if *leaving == url => inner.leaving = None,
            (Err(error), Some((leaving, tries))) if *leaving == url => {
                *tries += 1;
                if *tries >= LEAVE_TRIES {
                    tracing::warn!(%error, "the office server never took this install's leave");
                    inner.leaving = None;
                }
            }
            _ => {}
        }
    }

    /// The account's display name, once a run.
    async fn learn_name(&self) {
        if self.named.set(()).is_err() {
            return;
        }
        if let Ok(Some(name)) = tokio::task::spawn_blocking(identity::display_name).await {
            self.lock().name = name;
        }
    }
}

fn set_quiet(inner: &mut Inner, phase: Phase) {
    inner.phase = phase;
    inner.error = None;
    inner.people = Value::Array(Vec::new());
    inner.leaderboard = Value::Null;
    inner.shop = Value::Null;
    inner.look = Value::Null;
    inner.arrangement = Value::Null;
    inner.room_items = Value::Null;
    inner.theme = Value::Null;
    inner.visitor = Value::Null;
    inner.gifts = Value::Null;
    inner.music = Value::Null;
    inner.foosball = Value::Null;
    inner.snowmen = Value::Null;
    inner.bowls = Value::Null;
    inner.board = Value::Null;
    inner.roam = Value::Null;
    inner.server_now = None;
    inner.clock_offset = None;
    inner.at = now_ms();
}

/// How far a server whose clock said `server` is ahead of this computer, which sent the request at
/// `sent` and had the answer at `received` (milliseconds): the server read its clock about halfway.
fn clock_offset(server: u64, sent: u64, received: u64) -> i64 {
    let middle = sent / 2 + received / 2 + (sent % 2 + received % 2) / 2;
    let ahead = i128::from(server) - i128::from(middle);
    i64::try_from(ahead).unwrap_or(if ahead < 0 { i64::MIN } else { i64::MAX })
}

fn initial_phase(config: &Result<Config, String>) -> Phase {
    match config {
        Ok(config) if config.on() && !config.effective_url().is_empty() => Phase::Connecting,
        Ok(config) if config.on() => Phase::NoServer,
        _ => Phase::Off,
    }
}

fn read_config(path: &std::path::Path) -> Result<Config, String> {
    match std::fs::read(path) {
        Ok(bytes) => parse_config(&bytes).ok_or_else(|| {
            tracing::warn!(file = %path.display(), "the office's settings cannot be read; it is off");
            NOTICE.to_owned()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(error) => {
            tracing::warn!(%error, "the office's settings cannot be read; it is off");
            Err(NOTICE.to_owned())
        }
    }
}

fn write_config(path: &std::path::Path, config: &Config) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(&config.to_json()).unwrap_or_default();
    crate::settings::atomic_json::atomic_write_bytes(path, text.as_bytes(), true)
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
        // The office server is on the office network: straight there, not through a proxy.
        reqwest::Client::builder()
            .no_proxy()
            .timeout(TIMEOUT)
            .build()
            .expect("an HTTP client with a timeout")
    })
}

/// A JSON request to the office server, and its JSON answer; an answer that is not 2xx is an error
/// with the server's reason.
async fn post(base: &str, path: &str, body: &Value) -> Result<Value, String> {
    let (status, value) = send(base, path, body).await?;
    if !(200..300).contains(&status) {
        return Err(refusal_text(status, &value));
    }
    Ok(value)
}

/// An answer that is not 2xx: the server's refusal when it gives a `code`, else an error with its
/// reason.
fn refused(status: u16, answer: &Value) -> Result<Refused, String> {
    match answer["code"].as_str() {
        Some(code) => Ok(Refused {
            code: code.to_owned(),
            reason: answer["error"].as_str().unwrap_or_default().to_owned(),
        }),
        None => Err(refusal_text(status, answer)),
    }
}

fn refusal_text(status: u16, answer: &Value) -> String {
    let said = answer["error"].as_str().unwrap_or("no reason given");
    format!("The office server answered {status}: {said}")
}

/// A JSON request to the office server: the status and the JSON answer (null when it is not JSON).
async fn send(base: &str, path: &str, body: &Value) -> Result<(u16, Value), String> {
    let url = format!("{}{path}", base.trim_end_matches('/'));
    let mut response = client()
        .post(&url)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|error| reach_failure(base, &error))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| reach_failure(base, &error))?
    {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err("The office server's answer was too large.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Ok((status, value))
}

fn reach_failure(base: &str, error: &reqwest::Error) -> String {
    let host = url::Url::parse(base)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| base.to_owned());
    if error.is_timeout() {
        format!(
            "The office server at {host} did not answer within {} seconds.",
            TIMEOUT.as_secs()
        )
    } else {
        format!("The office server at {host} could not be reached.")
    }
}

/// The parts of a presence answer the page uses, each kept as the server sent it. A server from
/// before the shop sends none, and the page says so; one from before looks sends no `look`.
fn read_presence_answer(answer: Value) -> Result<PresenceAnswer, String> {
    let wrong = || WRONG_ANSWER.to_owned();
    if answer["protocol"].as_u64() != Some(PROTOCOL) {
        return Err(wrong());
    }
    let people = answer
        .get("people")
        .filter(|v| v.is_array())
        .ok_or_else(wrong)?;
    let leaderboard = match answer.get("leaderboard") {
        None | Some(Value::Null) => Value::Null,
        Some(board @ Value::Object(_)) => board.clone(),
        Some(_) => return Err(wrong()),
    };
    let shop = match answer.get("shop") {
        Some(shop @ Value::Object(_)) => shop.clone(),
        _ => Value::Null,
    };
    let look = match answer.get("look") {
        Some(look @ Value::Object(_)) => look.clone(),
        _ => Value::Null,
    };
    // A server from before arranging desks sends no `arrangement`.
    let arrangement = match answer.get("arrangement") {
        Some(arrangement @ Value::Object(_)) => arrangement.clone(),
        _ => Value::Null,
    };
    // A server from before the office's things sends no `roomItems`.
    let room_items = match answer.get("roomItems") {
        Some(things @ Value::Array(_)) => things.clone(),
        _ => Value::Null,
    };
    // A server from before themes and visitors sends neither, and one sends none while the office
    // has no theme or nobody visits.
    let theme = match answer.get("theme") {
        Some(theme @ Value::String(_)) => theme.clone(),
        _ => Value::Null,
    };
    let visitor = match answer.get("visitor") {
        Some(visitor @ Value::Object(_)) => visitor.clone(),
        _ => Value::Null,
    };
    // A server from before gifts sends no `gifts`, and one sends none while its admin turned them
    // off.
    let gifts = match answer.get("gifts") {
        Some(gifts @ Value::Array(_)) => gifts.clone(),
        _ => Value::Null,
    };
    // A server from before the music box sends no `music`, and one sends none while its admin turned it
    // off.
    let music = match answer.get("music") {
        Some(music @ Value::Object(_)) => music.clone(),
        _ => Value::Null,
    };
    // The same for the foosball table.
    let foosball = foosball::object(&answer, "foosball");
    // A server from before snowmen sends no `snowmen`, and one sends none while the room is not
    // dressed for the New Year.
    let snowmen = match answer.get("snowmen") {
        Some(snowmen @ Value::Array(_)) => snowmen.clone(),
        _ => Value::Null,
    };
    // A server from before the office's cats sends no `bowls`.
    let bowls = match answer.get("bowls") {
        Some(bowls @ Value::Array(_)) => bowls.clone(),
        _ => Value::Null,
    };
    // One without notes, or whose admin turned writing off, sends no `board`.
    let board = foosball::object(&answer, "board");
    // A server from before walking about sends no `roam`.
    let roam = foosball::object(&answer, "roam");
    let every = answer["every"]
        .as_u64()
        .unwrap_or(DEFAULT_EVERY)
        .clamp(5, 300);
    Ok(PresenceAnswer {
        people: people.clone(),
        leaderboard,
        shop,
        look,
        arrangement,
        room_items,
        theme,
        visitor,
        gifts,
        music,
        foosball,
        snowmen,
        bowls,
        board,
        roam,
        // A server from before the organization's settings says nothing of them, and what this computer
        // has stays.
        organization: answer["organization"].as_str().map(str::to_owned),
        now: answer["now"].as_u64(),
        every,
    })
}

/// The office's loop for the life of the app: a presence every few seconds while on, sooner when the
/// user's agents start or stop working, and a look every minute while off.
pub async fn run(services: Arc<Services>) {
    let office = Arc::clone(&services.office);
    // The chat is listened to while the office is on, whether or not a window shows it.
    office.start_chat(&services);
    office.learn_name().await;
    let mut working = services.tasks.keep_awake().watch_working();
    let mut watching = true;
    loop {
        let now_working = *working.borrow_and_update();
        office.read_calendar_if_due();
        let began = tokio::time::Instant::now();
        let delay = office.beat(now_working).await;
        office.take_organization(&services).await;
        office.push_if_changed(&services);
        office.tell_of_foosball(&services).await;
        if watching {
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = office.wake.notified() => tokio::time::sleep_until(began + ROOM_EVERY).await,
                changed = working.changed() => match changed {
                    Ok(()) => tokio::time::sleep(SETTLE).await,
                    // The owner of the signal is gone; the app is closing.
                    Err(_) => watching = false,
                },
            }
        } else {
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = office.wake.notified() => tokio::time::sleep_until(began + ROOM_EVERY).await,
            }
        }
    }
}

#[cfg(test)]
mod tests;
