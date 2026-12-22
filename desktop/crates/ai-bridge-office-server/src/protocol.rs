//! The requests of protocol `/v1` (docs/desktop/OFFICE.md, "Protocol /v1") and the checks a request
//! must pass before anything in it reaches the state.
//!
//! A request is read as a `serde_json::Value` and checked field by field rather than derived into a
//! struct, so a client's author gets the exact field and rule that failed in the 400 answer. Fields
//! this version does not know are ignored, so a newer client that adds one still talks to this server.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The protocol this server speaks. A request with a higher one is answered 400.
pub const PROTOCOL: u64 = 1;
/// The largest body the server reads; a larger one is answered 413.
pub const MAX_BODY: usize = 64 * 1024;
/// The most days one presence may carry.
pub const MAX_USAGE_DAYS: usize = 40;
/// The largest token count of one field of one day (10^13).
pub const MAX_TOKENS: u64 = 10_000_000_000_000;

const MAX_USER_CHARS: usize = 64;
const MAX_NAME_CHARS: usize = 80;
const MAX_INSTALL_CHARS: usize = 64;
const MAX_APP_CHARS: usize = 32;
const MAX_SHOP_ID_CHARS: usize = 48;
/// The most choices one look may hold.
pub const MAX_LOOK_ENTRIES: usize = 16;
const MAX_LOOK_CHARS: usize = 24;

/// How a person chose to look in the room: choice names and their values, such as `body: woman`,
/// `hair: bun` or `shirt: #4c7be8`. The server keeps it as sent and knows none of the names, so a
/// newer app can add a choice without a newer server; an app draws what it does not know its own way.
pub type Look = BTreeMap<String, String>;

/// What one install says it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallState {
    Working,
    Idle,
}

/// The input and output tokens of one day, as the client reported them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
}

impl Usage {
    /// What the leaderboard counts: input plus output.
    pub fn tokens(self) -> u64 {
        self.input.saturating_add(self.output)
    }
}

/// The longest `awaySeconds` the server takes; a longer one is read as this.
pub const MAX_AWAY_SECONDS: u64 = 400 * 24 * 3600;
/// The furthest ahead a calendar's end is taken; a later one is read as this.
pub const MAX_CALENDAR_SECONDS: u64 = 400 * 24 * 3600;

/// What a person's calendar holds now. Ordered so the out of office wins over a meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Busy {
    /// A meeting the calendar shows as busy.
    Meeting,
    /// Time the calendar shows as out of office.
    OutOfOffice,
}

/// The calendar a presence carries: what it holds now and for how many seconds more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calendar {
    pub busy: Busy,
    pub ends_in_seconds: u64,
}

/// A checked `POST /v1/presence`.
#[derive(Debug, Clone, PartialEq)]
pub struct Presence {
    /// The login name, lower case.
    pub user: String,
    /// The display name, trimmed.
    pub name: String,
    pub install: String,
    pub state: InstallState,
    /// The app's version; `None` when absent, null or empty.
    pub app: Option<String>,
    pub usage: BTreeMap<Date, Usage>,
    /// While the app says its user is away from the computer (nobody used it for a while, or the
    /// screen is locked): how many seconds ago it was last used. `None` while they are at it, or
    /// from an app that does not say.
    pub away_seconds: Option<u64>,
    /// What the user's calendar holds now; `None` when nothing, or from an app that does not say.
    pub calendar: Option<Calendar>,
    /// While the app says its user used the computer in the last minutes (and its screen is not
    /// locked). `false` when it says nothing.
    pub active: bool,
}

/// A checked `POST /v1/leave`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leave {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
}

/// A checked `POST /v1/shop/buy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buy {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub item: String,
    /// The slot to put it in. `None` is the item's own slot, and then an item owned already is
    /// refused, as it was before copies; with a slot a desk's thing owned already is bought once more.
    pub slot: Option<String>,
    /// Where it stands on the desk, kept as the place of `slot` in the buyer's arrangement. Only
    /// with a `slot`.
    pub place: Option<Place>,
}

/// A checked `POST /v1/shop/equip`: put an owned item in its slot, or with `item` `None` take the
/// slot's item off so the desk shows what it had before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Equip {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub slot: String,
    pub item: Option<String>,
    /// Where the item stands on the desk, kept as the place of `slot` in the caller's arrangement.
    /// Only with an `item`.
    pub place: Option<Place>,
}

/// A checked `POST /v1/look`: the caller's new look, or with an empty one the look the app gives
/// everyone who chose none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateLook {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub look: Look,
}

/// How far from the middle of a person's desk top the middle of a thing may stand: half of the
/// seat's width (1.7) along the desk, `x`, and half of its depth (0.8) toward the person, `z`.
pub const MAX_PLACE_X: f64 = 0.85;
pub const MAX_PLACE_Z: f64 = 0.4;
/// The most slots one arrangement may name: the catalog has ten desk slots, and each of them eight
/// copy slots for more of the same kind.
pub const MAX_ARRANGEMENT_ENTRIES: usize = 64;

/// Where the thing of one slot stands on its owner's desk top, in the seat's own frame: `x` along the
/// desk from its middle, `z` toward the person, `turn` in radians about the vertical. The app draws
/// it; the server only keeps it.
///
/// A thing for the office uses the same shape for where it stands in the room: in the lounge, or with
/// `floor` `office` on the desks' floor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: f64,
    pub z: f64,
    pub turn: f64,
    /// Which floor a thing for the office stands on; absent for the lounge, and always absent on a
    /// desk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<Floor>,
}

/// A floor of the room other than the lounge that a thing for the office may stand on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Floor {
    /// The desks' floor: between and beside the desks, where the app keeps it off desks and walkways.
    Office,
}

/// Only finite numbers are ever kept (`parse_arrange`; JSON has no others), so a place equals itself.
impl Eq for Place {}

/// How a person arranged their desk: per slot, where its thing stands. A slot it does not name stands
/// in the app's standard place, so an empty one is the standard desk.
pub type Arrangement = BTreeMap<String, Place>;

/// A checked `POST /v1/desk/arrange`: the caller's new arrangement, or with an empty one the standard
/// places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrange {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub arrangement: Arrangement,
}

/// How far into the office's lounge the middle of a thing may stand: `x` from the lounge's left edge
/// (where the desks' floor ends) toward the right wall, `z` from the back wall toward the front. The
/// app draws the lounge this size; the server only keeps the place.
pub const MAX_ROOM_X: f64 = 6.0;
pub const MAX_ROOM_Z: f64 = 6.4;
/// How far onto the desks' floor (`"floor": "office"`) the middle of a thing may stand: `x` from the
/// floor's left wall toward the lounge, `z` from the back wall toward the front. The app keeps things
/// off desks and walkways and draws the floor as long as the seats need; the server only keeps the
/// place, inside these bounds.
pub const MAX_OFFICE_X: f64 = 40.0;
pub const MAX_OFFICE_Z: f64 = 240.0;

/// A checked `POST /v1/room/buy`: a thing for the office, and where in the lounge it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomBuy {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub item: String,
    pub place: Place,
}

/// A checked `POST /v1/room/place`: where one of the caller's things in the office stands now, or
/// with `place` `None` put away (still theirs, drawn nowhere).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomPlace {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    /// The thing's own id, which the server gave it when it was bought.
    pub id: u64,
    pub place: Option<Place>,
}

/// A checked `POST /v1/gift`: a gift of the shop for someone else in the office, paid with the
/// caller's tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendGift {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    /// Who it is for: the person id the room uses (`id` of a row of the presence answer's `people`),
    /// lower case as every login is.
    pub to: String,
    pub item: String,
}

/// A checked `POST /v1/music/coin`: one coin of the music box and the foosball table, paid with the caller's tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicCoin {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
}

/// A checked `POST /v1/music/play`: a song of the music box, paid with one of the caller's coins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicPlay {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub song: String,
}

/// The most characters of an interaction's kind.
const MAX_KIND_CHARS: usize = 24;

/// A checked `POST /v1/interact`: the caller's figure goes to something in the room and does
/// something there. The server knows none of the kinds or targets; the app draws them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interact {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    /// What the figure does, such as `watch`, `drink` or `water`.
    pub kind: String,
    /// Where, such as `window.2`, `cooler` or `item.17`.
    pub target: String,
}

/// Reads and checks the body of `POST /v1/presence`. The error is the reason for the 400 answer.
pub fn parse_presence(body: &[u8]) -> Result<Presence, String> {
    let map = object(body)?;
    Ok(Presence {
        user: user(map.get("user"))?,
        name: name(map.get("name"))?,
        install: install(map.get("install"))?,
        state: state(map.get("state"))?,
        app: app(map.get("app"))?,
        usage: usage(map.get("usage"))?,
        away_seconds: away_seconds(map.get("awaySeconds"))?,
        calendar: calendar(map.get("calendar"))?,
        active: active(map.get("active"))?,
    })
}

/// Reads and checks the body of `POST /v1/leave`.
pub fn parse_leave(body: &[u8]) -> Result<Leave, String> {
    let map = object(body)?;
    Ok(Leave {
        user: user(map.get("user"))?,
        install: install(map.get("install"))?,
    })
}

/// Reads and checks the body of `POST /v1/shop/buy`.
pub fn parse_buy(body: &[u8]) -> Result<Buy, String> {
    let map = object(body)?;
    let user = user(map.get("user"))?;
    let install = install(map.get("install"))?;
    let item = shop_id("item", map.get("item"))?;
    let slot = match map.get("slot") {
        None | Some(Value::Null) => None,
        value => Some(shop_id("slot", value)?),
    };
    let place = optional_desk_place(map.get("place"))?;
    if place.is_some() && slot.is_none() {
        return Err("place: only with a slot, the one the item stands in".to_string());
    }
    Ok(Buy {
        user,
        install,
        item,
        slot,
        place,
    })
}

/// Reads and checks the body of `POST /v1/shop/equip`.
pub fn parse_equip(body: &[u8]) -> Result<Equip, String> {
    let map = object(body)?;
    let item = match map.get("item") {
        None | Some(Value::Null) => None,
        value => Some(shop_id("item", value)?),
    };
    let user = user(map.get("user"))?;
    let install = install(map.get("install"))?;
    let slot = shop_id("slot", map.get("slot"))?;
    let place = optional_desk_place(map.get("place"))?;
    if place.is_some() && item.is_none() {
        return Err("place: only with an item, the one put in the slot".to_string());
    }
    Ok(Equip {
        user,
        install,
        slot,
        item,
        place,
    })
}

/// A desk's place in the field `place` of a shop request: absent or null is none.
fn optional_desk_place(value: Option<&Value>) -> Result<Option<Place>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(place) => desk_place("place", place).map(Some),
    }
}

/// Reads and checks the body of `POST /v1/look`.
pub fn parse_look(body: &[u8]) -> Result<UpdateLook, String> {
    let map = object(body)?;
    Ok(UpdateLook {
        user: user(map.get("user"))?,
        install: install(map.get("install"))?,
        look: look(map.get("look"))?,
    })
}

/// Reads and checks the body of `POST /v1/desk/arrange`.
pub fn parse_arrange(body: &[u8]) -> Result<Arrange, String> {
    let map = object(body)?;
    let user = user(map.get("user"))?;
    let install = install(map.get("install"))?;
    let arrangement = arrangement(map.get("arrangement"))?;
    if let Some(slot) = repeated_slot(body) {
        return Err(format!("arrangement: \"{slot}\" is named twice"));
    }
    Ok(Arrange {
        user,
        install,
        arrangement,
    })
}

/// Reads and checks the body of `POST /v1/room/buy`.
pub fn parse_room_buy(body: &[u8]) -> Result<RoomBuy, String> {
    let map = object(body)?;
    let user = user(map.get("user"))?;
    let install = install(map.get("install"))?;
    let item = shop_id("item", map.get("item"))?;
    let place = room_place(map.get("place"))?.ok_or_else(|| "place: missing".to_string())?;
    Ok(RoomBuy {
        user,
        install,
        item,
        place,
    })
}

/// Reads and checks the body of `POST /v1/room/place`.
pub fn parse_room_place(body: &[u8]) -> Result<RoomPlace, String> {
    let map = object(body)?;
    let user = user(map.get("user"))?;
    let install = install(map.get("install"))?;
    let id = map
        .get("id")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| "id: must be a positive integer".to_string())?;
    Ok(RoomPlace {
        user,
        install,
        id,
        place: room_place(map.get("place"))?,
    })
}

/// Reads and checks the body of `POST /v1/interact`.
pub fn parse_interact(body: &[u8]) -> Result<Interact, String> {
    let map = object(body)?;
    let user = user(map.get("user"))?;
    let install = install(map.get("install"))?;
    let kind = string("kind", map.get("kind"))?;
    let named = kind.len() <= MAX_KIND_CHARS
        && kind.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && kind
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !named {
        return Err(format!(
            "kind: must be 1 to {MAX_KIND_CHARS} lower-case letters and digits, starting with a letter"
        ));
    }
    Ok(Interact {
        user,
        install,
        kind: kind.to_string(),
        target: shop_id("target", map.get("target"))?,
    })
}

/// Reads and checks the body of `POST /v1/music/coin`.
pub fn parse_music_coin(body: &[u8]) -> Result<MusicCoin, String> {
    let map = object(body)?;
    Ok(MusicCoin {
        user: user(map.get("user"))?,
        install: install(map.get("install"))?,
    })
}

/// Reads and checks the body of `POST /v1/music/play`.
pub fn parse_music_play(body: &[u8]) -> Result<MusicPlay, String> {
    let map = object(body)?;
    Ok(MusicPlay {
        user: user(map.get("user"))?,
        install: install(map.get("install"))?,
        song: shop_id("song", map.get("song"))?,
    })
}

/// Reads and checks the body of `POST /v1/gift`.
pub fn parse_gift(body: &[u8]) -> Result<SendGift, String> {
    let map = object(body)?;
    Ok(SendGift {
        user: user(map.get("user"))?,
        install: install(map.get("install"))?,
        to: login("to", map.get("to"))?,
        item: shop_id("item", map.get("item"))?,
    })
}

/// A place in the room: finite numbers inside the lounge, or with `"floor": "office"` inside the
/// desks' floor. Null is no place (put away); absent is an error, so a misspelt field never puts a
/// thing away.
fn room_place(value: Option<&Value>) -> Result<Option<Place>, String> {
    let fields = match value {
        None => return Err("place: missing".to_string()),
        Some(Value::Null) => return Ok(None),
        Some(Value::Object(fields)) => fields,
        Some(_) => return Err("place: must be an object with x, z and turn, or null".to_string()),
    };
    let floor = match fields.get("floor") {
        None | Some(Value::Null) => None,
        Some(Value::String(floor)) if floor == "office" => Some(Floor::Office),
        Some(_) => return Err("place.floor: must be \"office\" or absent".to_string()),
    };
    let (max_x, max_z) = match floor {
        None => (MAX_ROOM_X, MAX_ROOM_Z),
        Some(Floor::Office) => (MAX_OFFICE_X, MAX_OFFICE_Z),
    };
    let number = |field: &str, low: f64, high: f64| -> Result<f64, String> {
        fields
            .get(field)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= low && *n <= high)
            .ok_or_else(|| format!("place.{field}: must be a number from {low} to {high}"))
    };
    let pi = std::f64::consts::PI;
    Ok(Some(Place {
        x: number("x", 0.0, max_x)?,
        z: number("z", 0.0, max_z)?,
        turn: number("turn", -pi, pi)?,
        floor,
    }))
}

/// The canonical `YYYY-MM-DD` of a day, the key days are stored under. Written by hand rather than
/// with `Display` so the stored form never depends on how a library prints a date: with four-digit
/// years these keys sort in calendar order, which the leaderboard windows rely on.
pub fn day_key(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// Reads a strict `YYYY-MM-DD` that names a real day. A library parser is not used because it would
/// also take other ISO 8601 shapes (a time after the date, for one), which the protocol does not allow.
pub fn parse_day(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i32> {
        let part = &bytes[range];
        if !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        part.iter()
            .try_fold(0i32, |acc, digit| Some(acc * 10 + i32::from(digit - b'0')))
    };
    let year = i16::try_from(digits(0..4)?).ok()?;
    let month = i8::try_from(digits(5..7)?).ok()?;
    let day = i8::try_from(digits(8..10)?).ok()?;
    Date::new(year, month, day).ok()
}

pub(crate) fn object(body: &[u8]) -> Result<Map<String, Value>, String> {
    let value: Value =
        serde_json::from_slice(body).map_err(|e| format!("the body is not valid JSON: {e}"))?;
    let Value::Object(map) = value else {
        return Err("the body must be a JSON object".to_string());
    };
    protocol(map.get("protocol"))?;
    Ok(map)
}

fn protocol(value: Option<&Value>) -> Result<(), String> {
    let Some(value) = value else {
        return Err("protocol: missing".to_string());
    };
    match value.as_u64() {
        Some(PROTOCOL) => Ok(()),
        Some(newer) if newer > PROTOCOL => Err(format!(
            "protocol {newer} is newer than this server's {PROTOCOL}"
        )),
        _ => Err("protocol: must be a positive integer".to_string()),
    }
}

fn string<'a>(field: &str, value: Option<&'a Value>) -> Result<&'a str, String> {
    match value {
        None | Some(Value::Null) => Err(format!("{field}: missing")),
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(format!("{field}: must be a string")),
    }
}

/// The login name. Letters and digits are any script's, since a login is whatever the operating
/// system allows and the office is Turkish; it is compared in lower case.
pub(crate) fn user(value: Option<&Value>) -> Result<String, String> {
    login("user", value)
}

/// A login named in `field`, by the rule of `user`: the caller's own, or another person's.
pub(crate) fn login(field: &str, value: Option<&Value>) -> Result<String, String> {
    let text = string(field, value)?;
    let count = text.chars().count();
    let allowed = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | '\\');
    if count == 0 || count > MAX_USER_CHARS || !text.chars().all(allowed) {
        return Err(format!(
            "{field}: must be 1 to {MAX_USER_CHARS} characters of letters, digits, '.', '-', '_', '@' and '\\'"
        ));
    }
    Ok(text.to_lowercase())
}

fn name(value: Option<&Value>) -> Result<String, String> {
    let text = string("name", value)?.trim();
    let count = text.chars().count();
    if count == 0 || count > MAX_NAME_CHARS {
        return Err(format!(
            "name: must be 1 to {MAX_NAME_CHARS} characters after trimming"
        ));
    }
    if text.chars().any(char::is_control) {
        return Err("name: control characters are not allowed".to_string());
    }
    Ok(text.to_string())
}

pub(crate) fn install(value: Option<&Value>) -> Result<String, String> {
    let text = string("install", value)?;
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if text.is_empty() || text.len() > MAX_INSTALL_CHARS || !text.chars().all(allowed) {
        return Err(format!(
            "install: must be 1 to {MAX_INSTALL_CHARS} characters of letters, digits and '-'"
        ));
    }
    Ok(text.to_string())
}

/// An item or slot of the catalog: lower-case ASCII letters, digits and dots.
fn shop_id(field: &str, value: Option<&Value>) -> Result<String, String> {
    let text = string(field, value)?;
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.';
    if text.is_empty() || text.len() > MAX_SHOP_ID_CHARS || !text.chars().all(allowed) {
        return Err(format!(
            "{field}: must be 1 to {MAX_SHOP_ID_CHARS} characters of lower-case letters, digits and '.'"
        ));
    }
    Ok(text.to_string())
}

/// A look: at most `MAX_LOOK_ENTRIES` choices, each name ASCII letters and digits starting with a
/// letter, each value ASCII letters, digits, '#', '.' and '-'. Absent, null or empty is no look.
fn look(value: Option<&Value>) -> Result<Look, String> {
    let entries = match value {
        None | Some(Value::Null) => return Ok(Look::new()),
        Some(Value::Object(entries)) => entries,
        Some(_) => return Err("look: must be an object of choices".to_string()),
    };
    if entries.len() > MAX_LOOK_ENTRIES {
        return Err(format!("look: at most {MAX_LOOK_ENTRIES} choices"));
    }
    let mut look = Look::new();
    for (key, choice) in entries {
        let named = key.len() <= MAX_LOOK_CHARS
            && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && key.chars().all(|c| c.is_ascii_alphanumeric());
        if !named {
            return Err(format!(
                "look: \"{key}\" must be 1 to {MAX_LOOK_CHARS} ASCII letters and digits, starting with a letter"
            ));
        }
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '#' | '.' | '-');
        match choice {
            Value::String(text)
                if !text.is_empty() && text.len() <= MAX_LOOK_CHARS && text.chars().all(allowed) =>
            {
                look.insert(key.clone(), text.clone());
            }
            _ => {
                return Err(format!(
                    "look.{key}: must be 1 to {MAX_LOOK_CHARS} characters of ASCII letters, digits, '#', '.' and '-'"
                ))
            }
        }
    }
    Ok(look)
}

/// An arrangement: at most `MAX_ARRANGEMENT_ENTRIES` slots, each named as an item's slot is (a copy
/// slot such as `lamp.2` included), each a place of finite numbers inside the desk top. Null or empty
/// is the standard places; absent is an error, so a misspelt field never resets a desk.
fn arrangement(value: Option<&Value>) -> Result<Arrangement, String> {
    let entries = match value {
        None => return Err("arrangement: missing".to_string()),
        Some(Value::Null) => return Ok(Arrangement::new()),
        Some(Value::Object(entries)) => entries,
        Some(_) => return Err("arrangement: must be an object of places by slot".to_string()),
    };
    if entries.len() > MAX_ARRANGEMENT_ENTRIES {
        return Err(format!(
            "arrangement: at most {MAX_ARRANGEMENT_ENTRIES} slots"
        ));
    }
    let mut arrangement = Arrangement::new();
    for (slot, place) in entries {
        let slot = shop_id("arrangement", Some(&Value::String(slot.clone())))?;
        let place = desk_place(&format!("arrangement.{slot}"), place)?;
        arrangement.insert(slot, place);
    }
    Ok(arrangement)
}

/// One place on a desk top, named `field` in what an error says: an object of finite numbers `x`
/// from -0.85 to 0.85, `z` from -0.4 to 0.4 and `turn` from -π to π. Its other fields are not kept.
fn desk_place(field: &str, value: &Value) -> Result<Place, String> {
    let Value::Object(fields) = value else {
        return Err(format!("{field}: must be an object with x, z and turn"));
    };
    let number = |name: &str, limit: f64| -> Result<f64, String> {
        fields
            .get(name)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && n.abs() <= limit)
            .ok_or_else(|| format!("{field}.{name}: must be a number from -{limit} to {limit}"))
    };
    Ok(Place {
        x: number("x", MAX_PLACE_X)?,
        z: number("z", MAX_PLACE_Z)?,
        turn: number("turn", std::f64::consts::PI)?,
        // A desk has one floor; a `floor` sent with a desk's place is not kept.
        floor: None,
    })
}

/// A slot `arrangement` names twice. `serde_json::Value` keeps only the last of a repeated key, so the
/// body is read once more, keeping every key; a body that cannot be read so has no repeat.
fn repeated_slot(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Body {
        #[serde(default)]
        arrangement: Option<Keys>,
    }
    /// Every key of an object, in order, repeats included.
    struct Keys(Vec<String>);
    impl<'de> Deserialize<'de> for Keys {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Visit;
            impl<'de> serde::de::Visitor<'de> for Visit {
                type Value = Keys;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("an object")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut map: A,
                ) -> Result<Keys, A::Error> {
                    let mut keys = Vec::new();
                    while let Some(key) = map.next_key::<String>()? {
                        map.next_value::<serde::de::IgnoredAny>()?;
                        keys.push(key);
                    }
                    Ok(Keys(keys))
                }
            }
            deserializer.deserialize_map(Visit)
        }
    }
    let keys = serde_json::from_slice::<Body>(body).ok()?.arrangement?.0;
    let mut seen = std::collections::BTreeSet::new();
    keys.into_iter().find(|key| !seen.insert(key.clone()))
}

fn state(value: Option<&Value>) -> Result<InstallState, String> {
    match string("state", value)? {
        "working" => Ok(InstallState::Working),
        "idle" => Ok(InstallState::Idle),
        _ => Err("state: must be \"working\" or \"idle\"".to_string()),
    }
}

fn app(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.chars().count() <= MAX_APP_CHARS => {
            Ok((!text.is_empty()).then(|| text.clone()))
        }
        Some(Value::String(_)) => Err(format!("app: at most {MAX_APP_CHARS} characters")),
        Some(_) => Err("app: must be a string".to_string()),
    }
}

fn away_seconds(value: Option<&Value>) -> Result<Option<u64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(|seconds| Some(seconds.min(MAX_AWAY_SECONDS)))
            .ok_or_else(|| "awaySeconds: must be a whole number of seconds".to_string()),
    }
}

fn active(value: Option<&Value>) -> Result<bool, String> {
    match value {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(active)) => Ok(*active),
        Some(_) => Err("active: must be true or false".to_string()),
    }
}

/// A kind of `busy` this server does not know (a newer app's) is read as no calendar, so that app
/// still talks to this server.
fn calendar(value: Option<&Value>) -> Result<Option<Calendar>, String> {
    let fields = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(fields)) => fields,
        Some(_) => {
            return Err("calendar: must be an object with busy and endsInSeconds".to_string())
        }
    };
    let busy = match fields.get("busy") {
        Some(Value::String(busy)) if busy == "meeting" => Busy::Meeting,
        Some(Value::String(busy)) if busy == "outOfOffice" => Busy::OutOfOffice,
        Some(Value::String(_)) => return Ok(None),
        _ => return Err("calendar.busy: must be a string".to_string()),
    };
    let ends_in_seconds = fields
        .get("endsInSeconds")
        .and_then(Value::as_u64)
        .ok_or_else(|| "calendar.endsInSeconds: must be a whole number of seconds".to_string())?
        .min(MAX_CALENDAR_SECONDS);
    Ok(Some(Calendar {
        busy,
        ends_in_seconds,
    }))
}

fn usage(value: Option<&Value>) -> Result<BTreeMap<Date, Usage>, String> {
    let entries = match value {
        None | Some(Value::Null) => return Ok(BTreeMap::new()),
        Some(Value::Object(entries)) => entries,
        Some(_) => return Err("usage: must be an object of days".to_string()),
    };
    if entries.len() > MAX_USAGE_DAYS {
        return Err(format!("usage: at most {MAX_USAGE_DAYS} days"));
    }
    let mut days = BTreeMap::new();
    for (key, day) in entries {
        let date =
            parse_day(key).ok_or_else(|| format!("usage: \"{key}\" is not a date YYYY-MM-DD"))?;
        let Value::Object(fields) = day else {
            return Err(format!(
                "usage.{key}: must be an object with input and output"
            ));
        };
        let count = |field: &str| -> Result<u64, String> {
            fields
                .get(field)
                .and_then(Value::as_u64)
                .filter(|n| *n <= MAX_TOKENS)
                .ok_or_else(|| {
                    format!("usage.{key}.{field}: must be an integer from 0 to {MAX_TOKENS}")
                })
        };
        days.insert(
            date,
            Usage {
                input: count("input")?,
                output: count("output")?,
            },
        );
    }
    Ok(days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn presence_body() -> Value {
        json!({
            "protocol": 1,
            "user": "BKader",
            "name": "  Birkan Kader  ",
            "install": "0b6f0d8e-2a7c-4b38-a0a6-7f9c0e6d1f52",
            "state": "working",
            "app": "0.67.0",
            "usage": { "2026-12-08": { "input": 120345, "output": 8812 } }
        })
    }

    fn presence_with(change: impl FnOnce(&mut Map<String, Value>)) -> Result<Presence, String> {
        let mut body = presence_body();
        change(body.as_object_mut().unwrap());
        parse_presence(body.to_string().as_bytes())
    }

    #[test]
    fn a_good_presence_is_read_and_normalized() {
        let presence = parse_presence(presence_body().to_string().as_bytes()).unwrap();
        assert_eq!(presence.user, "bkader");
        assert_eq!(presence.name, "Birkan Kader");
        assert_eq!(presence.install, "0b6f0d8e-2a7c-4b38-a0a6-7f9c0e6d1f52");
        assert_eq!(presence.state, InstallState::Working);
        assert_eq!(presence.app.as_deref(), Some("0.67.0"));
        let day = Date::new(2026, 12, 8).unwrap();
        assert_eq!(
            presence.usage.get(&day),
            Some(&Usage {
                input: 120345,
                output: 8812
            })
        );
    }

    #[test]
    fn the_body_must_be_a_json_object_with_protocol_one() {
        assert!(parse_presence(b"not json")
            .unwrap_err()
            .contains("not valid JSON"));
        assert!(parse_presence(b"[1]").unwrap_err().contains("JSON object"));
        let missing = presence_with(|m| {
            m.remove("protocol");
        });
        assert_eq!(missing.unwrap_err(), "protocol: missing");
        let newer = presence_with(|m| {
            m.insert("protocol".into(), json!(2));
        });
        assert!(newer.unwrap_err().contains("newer"));
        for bad in [json!(0), json!(-1), json!(1.5), json!("1")] {
            let error = presence_with(|m| {
                m.insert("protocol".into(), bad.clone());
            });
            assert!(error.is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn user_rules() {
        for good in [
            "a",
            "dom\\user",
            "first.last-2_x@corp",
            "çağrı",
            &"u".repeat(64),
        ] {
            let read = presence_with(|m| {
                m.insert("user".into(), json!(good));
            });
            assert!(read.is_ok(), "{good:?} was refused");
        }
        let upper = presence_with(|m| {
            m.insert("user".into(), json!("AYilmaz"));
        });
        assert_eq!(upper.unwrap().user, "ayilmaz");
        for bad in [
            json!(""),
            json!("u".repeat(65)),
            json!("has space"),
            json!("a/b"),
            json!("a\u{0}"),
            json!(5),
            Value::Null,
        ] {
            let read = presence_with(|m| {
                m.insert("user".into(), bad.clone());
            });
            assert!(read.unwrap_err().starts_with("user:"), "{bad} was accepted");
        }
        let missing = presence_with(|m| {
            m.remove("user");
        });
        assert_eq!(missing.unwrap_err(), "user: missing");
    }

    #[test]
    fn name_rules() {
        let eighty = "ş".repeat(80);
        let read = presence_with(|m| {
            m.insert("name".into(), json!(eighty));
        });
        assert_eq!(read.unwrap().name, eighty);
        for bad in [
            json!(""),
            json!("   "),
            json!("x".repeat(81)),
            json!("bell\u{7}"),
            json!("new\nline"),
            json!(["a"]),
        ] {
            let read = presence_with(|m| {
                m.insert("name".into(), bad.clone());
            });
            assert!(read.unwrap_err().starts_with("name:"), "{bad} was accepted");
        }
    }

    #[test]
    fn install_rules() {
        let read = presence_with(|m| {
            m.insert("install".into(), json!("A-1".repeat(21) + "z"));
        });
        assert!(read.is_ok());
        for bad in [
            json!(""),
            json!("a".repeat(65)),
            json!("under_score"),
            json!("ş"),
            json!(1),
        ] {
            let read = presence_with(|m| {
                m.insert("install".into(), bad.clone());
            });
            assert!(
                read.unwrap_err().starts_with("install:"),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn state_rules() {
        let idle = presence_with(|m| {
            m.insert("state".into(), json!("idle"));
        });
        assert_eq!(idle.unwrap().state, InstallState::Idle);
        for bad in [json!("busy"), json!("Working"), json!(true)] {
            let read = presence_with(|m| {
                m.insert("state".into(), bad.clone());
            });
            assert!(
                read.unwrap_err().starts_with("state:"),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn app_is_optional_and_short() {
        for absent in [None, Some(Value::Null), Some(json!(""))] {
            let read = presence_with(|m| match &absent {
                None => {
                    m.remove("app");
                }
                Some(value) => {
                    m.insert("app".into(), value.clone());
                }
            });
            assert_eq!(read.unwrap().app, None);
        }
        let longest = presence_with(|m| {
            m.insert("app".into(), json!("9".repeat(32)));
        });
        assert!(longest.is_ok());
        for bad in [json!("9".repeat(33)), json!(1)] {
            let read = presence_with(|m| {
                m.insert("app".into(), bad.clone());
            });
            assert!(read.unwrap_err().starts_with("app:"), "{bad} was accepted");
        }
    }

    #[test]
    fn away_is_optional_and_a_long_one_is_cut_to_the_longest() {
        let plain = presence_with(|_| {}).unwrap();
        assert_eq!(
            (plain.away_seconds, plain.calendar, plain.active),
            (None, None, false)
        );
        let null = presence_with(|m| {
            m.insert("awaySeconds".into(), Value::Null);
        });
        assert_eq!(null.unwrap().away_seconds, None);
        let away = presence_with(|m| {
            m.insert("awaySeconds".into(), json!(312));
        });
        assert_eq!(away.unwrap().away_seconds, Some(312));
        let long = presence_with(|m| {
            m.insert("awaySeconds".into(), json!(u64::MAX));
        });
        assert_eq!(long.unwrap().away_seconds, Some(MAX_AWAY_SECONDS));
        for bad in [json!(-1), json!(1.5), json!("312"), json!(true)] {
            let read = presence_with(|m| {
                m.insert("awaySeconds".into(), bad.clone());
            });
            assert!(
                read.unwrap_err().starts_with("awaySeconds:"),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn a_calendar_says_what_it_holds_and_for_how_long() {
        let meeting = presence_with(|m| {
            m.insert(
                "calendar".into(),
                json!({ "busy": "meeting", "endsInSeconds": 1800 }),
            );
        });
        assert_eq!(
            meeting.unwrap().calendar,
            Some(Calendar {
                busy: Busy::Meeting,
                ends_in_seconds: 1800
            })
        );
        let away = presence_with(|m| {
            m.insert(
                "calendar".into(),
                json!({ "busy": "outOfOffice", "endsInSeconds": u64::MAX }),
            );
        });
        assert_eq!(
            away.unwrap().calendar,
            Some(Calendar {
                busy: Busy::OutOfOffice,
                ends_in_seconds: MAX_CALENDAR_SECONDS
            })
        );
        // A kind a newer app knows and this server does not is no calendar, not a refused presence.
        let newer = presence_with(|m| {
            m.insert(
                "calendar".into(),
                json!({ "busy": "travelling", "endsInSeconds": 60 }),
            );
        });
        assert_eq!(newer.unwrap().calendar, None);
        for bad in [
            json!("meeting"),
            json!({ "endsInSeconds": 60 }),
            json!({ "busy": 1, "endsInSeconds": 60 }),
            json!({ "busy": "meeting" }),
            json!({ "busy": "meeting", "endsInSeconds": -5 }),
        ] {
            let read = presence_with(|m| {
                m.insert("calendar".into(), bad.clone());
            });
            assert!(
                read.unwrap_err().starts_with("calendar"),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn active_is_true_or_false_and_absent_is_false() {
        for (value, active) in [
            (json!(true), true),
            (json!(false), false),
            (Value::Null, false),
        ] {
            let read = presence_with(|m| {
                m.insert("active".into(), value.clone());
            });
            assert_eq!(read.unwrap().active, active, "{value}");
        }
        for bad in [json!("yes"), json!(1)] {
            let read = presence_with(|m| {
                m.insert("active".into(), bad.clone());
            });
            assert!(read.unwrap_err().starts_with("active:"), "{bad}");
        }
    }

    #[test]
    fn usage_rules() {
        let absent = presence_with(|m| {
            m.remove("usage");
        });
        assert!(absent.unwrap().usage.is_empty());

        let mut forty = Map::new();
        let first = Date::new(2026, 1, 1).unwrap();
        for offset in 0..41 {
            let day = first.checked_add(jiff::Span::new().days(offset)).unwrap();
            forty.insert(day_key(day), json!({ "input": 1, "output": 0 }));
        }
        let mut too_many = forty.clone();
        forty.remove(&day_key(first));
        let read = presence_with(|m| {
            m.insert("usage".into(), Value::Object(forty));
        });
        assert_eq!(read.unwrap().usage.len(), 40);
        let read = presence_with(|m| {
            m.insert("usage".into(), Value::Object(std::mem::take(&mut too_many)));
        });
        assert!(read.unwrap_err().contains("at most 40"));

        let top = presence_with(|m| {
            m.insert(
                "usage".into(),
                json!({ "2026-12-08": { "input": MAX_TOKENS, "output": 0 } }),
            );
        });
        assert!(top.is_ok());

        for bad in [
            json!([]),
            json!({ "2026-2-08": { "input": 1, "output": 1 } }),
            json!({ "2026-02-30": { "input": 1, "output": 1 } }),
            json!({ "2026-12-08T00:00": { "input": 1, "output": 1 } }),
            json!({ "20261208": { "input": 1, "output": 1 } }),
            json!({ "2026-12-08": 5 }),
            json!({ "2026-12-08": { "input": 1 } }),
            json!({ "2026-12-08": { "input": 1.5, "output": 1 } }),
            json!({ "2026-12-08": { "input": -1, "output": 1 } }),
            json!({ "2026-12-08": { "input": "1", "output": 1 } }),
            json!({ "2026-12-08": { "input": MAX_TOKENS + 1, "output": 1 } }),
        ] {
            let read = presence_with(|m| {
                m.insert("usage".into(), bad.clone());
            });
            assert!(read.unwrap_err().starts_with("usage"), "{bad} was accepted");
        }
    }

    #[test]
    fn days_are_strict_and_real() {
        assert_eq!(parse_day("2024-02-29"), Date::new(2024, 2, 29).ok());
        assert_eq!(
            parse_day("2026-12-08").map(day_key).as_deref(),
            Some("2026-12-08")
        );
        for bad in [
            "2025-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-12-32",
            "2026-1-01",
            "+2026-12-08",
            "2026/12/08",
            "2026-12-0a",
            "",
        ] {
            assert_eq!(parse_day(bad), None, "{bad} was read as a day");
        }
    }

    #[test]
    fn leave_needs_user_and_install() {
        let leave = parse_leave(br#"{"protocol":1,"user":"BKADER","install":"abc-1"}"#).unwrap();
        assert_eq!(
            leave,
            Leave {
                user: "bkader".into(),
                install: "abc-1".into()
            }
        );
        assert!(parse_leave(br#"{"protocol":1,"user":"a"}"#)
            .unwrap_err()
            .starts_with("install:"));
        assert!(parse_leave(br#"{"protocol":3,"user":"a","install":"b"}"#)
            .unwrap_err()
            .contains("newer"));
    }

    #[test]
    fn buy_needs_user_install_and_an_item() {
        let buy =
            parse_buy(br#"{"protocol":1,"user":"BKader","install":"abc-1","item":"monitor.dual"}"#)
                .unwrap();
        assert_eq!(
            buy,
            Buy {
                user: "bkader".into(),
                install: "abc-1".into(),
                item: "monitor.dual".into(),
                slot: None,
                place: None,
            }
        );
        for bad in [
            r#"{"protocol":1,"user":"a","install":"b"}"#,
            r#"{"protocol":1,"user":"a","install":"b","item":""}"#,
            r#"{"protocol":1,"user":"a","install":"b","item":"Monitor.Dual"}"#,
            r#"{"protocol":1,"user":"a","install":"b","item":"monitor/dual"}"#,
            r#"{"protocol":1,"user":"a","install":"b","item":7}"#,
        ] {
            assert!(
                parse_buy(bad.as_bytes()).unwrap_err().starts_with("item:"),
                "{bad} was taken"
            );
        }
        let long = format!(
            r#"{{"protocol":1,"user":"a","install":"b","item":"{}"}}"#,
            "a".repeat(49)
        );
        assert!(parse_buy(long.as_bytes()).is_err());
    }

    fn buy_with(fields: Value) -> Result<Buy, String> {
        let mut body = json!({ "protocol": 1, "user": "a", "install": "b", "item": "lamp.lava" });
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        parse_buy(body.to_string().as_bytes())
    }

    #[test]
    fn a_buy_may_name_a_slot_and_a_place_on_the_desk() {
        let read = buy_with(json!({
            "slot": "lamp.2",
            "place": { "x": -0.6, "z": 0.1, "turn": 1.5, "floor": "office", "later": true },
        }))
        .unwrap();
        assert_eq!(read.slot.as_deref(), Some("lamp.2"));
        assert_eq!(
            read.place,
            Some(Place {
                x: -0.6,
                z: 0.1,
                turn: 1.5,
                floor: None,
            }),
            "only x, z and turn of a desk's place are kept"
        );
        let plain = buy_with(json!({ "slot": null, "place": null })).unwrap();
        assert_eq!((plain.slot, plain.place), (None, None));
        let slot_only = buy_with(json!({ "slot": "lamp" })).unwrap();
        assert_eq!(slot_only.slot.as_deref(), Some("lamp"));
        assert_eq!(slot_only.place, None);
        for bad in [
            json!({ "slot": "Lamp" }),
            json!({ "slot": "" }),
            json!({ "slot": 2 }),
            json!({ "slot": "a".repeat(49) }),
        ] {
            assert!(
                buy_with(bad.clone()).unwrap_err().starts_with("slot:"),
                "{bad} was taken"
            );
        }
        for bad in [
            json!({ "place": { "x": 0, "z": 0, "turn": 0 } }),
            json!({ "slot": "lamp.2", "place": [0, 0, 0] }),
            json!({ "slot": "lamp.2", "place": "left" }),
            json!({ "slot": "lamp.2", "place": { "x": 0.9, "z": 0, "turn": 0 } }),
            json!({ "slot": "lamp.2", "place": { "x": 0, "z": -0.41, "turn": 0 } }),
            json!({ "slot": "lamp.2", "place": { "x": 0, "z": 0, "turn": 3.2 } }),
            json!({ "slot": "lamp.2", "place": { "x": 0, "z": 0 } }),
            json!({ "slot": "lamp.2", "place": { "x": "0", "z": 0, "turn": 0 } }),
        ] {
            assert!(
                buy_with(bad.clone()).unwrap_err().starts_with("place"),
                "{bad} was taken"
            );
        }
    }

    #[test]
    fn a_look_is_a_small_object_of_named_choices() {
        let read = parse_look(
            br##"{"protocol":1,"user":"A","install":"b","look":{"body":"woman","shirt":"#4c7be8","hair":"bun"}}"##,
        )
        .unwrap();
        assert_eq!(read.user, "a");
        assert_eq!(read.look["body"], "woman");
        assert_eq!(read.look["shirt"], "#4c7be8");
        for empty in [
            r#"{"protocol":1,"user":"a","install":"b"}"#,
            r#"{"protocol":1,"user":"a","install":"b","look":null}"#,
            r#"{"protocol":1,"user":"a","install":"b","look":{}}"#,
        ] {
            assert!(
                parse_look(empty.as_bytes()).unwrap().look.is_empty(),
                "{empty}"
            );
        }
        let many: Map<String, Value> = (0..17).map(|i| (format!("k{i}"), json!("v"))).collect();
        let body = json!({ "protocol": 1, "user": "a", "install": "b", "look": many });
        assert!(parse_look(body.to_string().as_bytes())
            .unwrap_err()
            .contains("at most 16"));
        for bad in [
            json!([]),
            json!("woman"),
            json!({ "": "x" }),
            json!({ "1body": "x" }),
            json!({ "bo dy": "x" }),
            json!({ "b".repeat(25): "x" }),
            json!({ "body": "" }),
            json!({ "body": "x".repeat(25) }),
            json!({ "body": "wo man" }),
            json!({ "body": "<b>" }),
            json!({ "body": 1 }),
            json!({ "body": null }),
        ] {
            let body = json!({ "protocol": 1, "user": "a", "install": "b", "look": bad });
            assert!(
                parse_look(body.to_string().as_bytes())
                    .unwrap_err()
                    .starts_with("look"),
                "{bad} was taken"
            );
        }
    }

    #[test]
    fn equip_takes_an_item_or_null_for_a_slot() {
        let on = parse_equip(
            br#"{"protocol":1,"user":"a","install":"b","slot":"lamp","item":"lamp.arm"}"#,
        )
        .unwrap();
        assert_eq!(on.slot, "lamp");
        assert_eq!(on.item.as_deref(), Some("lamp.arm"));
        let off =
            parse_equip(br#"{"protocol":1,"user":"a","install":"b","slot":"lamp","item":null}"#)
                .unwrap();
        assert_eq!(off.item, None);
        let absent =
            parse_equip(br#"{"protocol":1,"user":"a","install":"b","slot":"lamp"}"#).unwrap();
        assert_eq!(absent.item, None);
        assert!(
            parse_equip(br#"{"protocol":1,"user":"a","install":"b","item":"lamp.arm"}"#)
                .unwrap_err()
                .starts_with("slot:")
        );
        assert_eq!(on.place, None);
        // A copy slot is named as any slot is, and an item may come with its place on the desk.
        let placed = parse_equip(
            br#"{"protocol":1,"user":"a","install":"b","slot":"lamp.3","item":"lamp.arm","place":{"x":0.2,"z":-0.1,"turn":0}}"#,
        )
        .unwrap();
        assert_eq!(placed.slot, "lamp.3");
        assert_eq!(
            placed.place,
            Some(Place {
                x: 0.2,
                z: -0.1,
                turn: 0.0,
                floor: None,
            })
        );
        for bad in [
            r#"{"protocol":1,"user":"a","install":"b","slot":"lamp.3","item":null,"place":{"x":0,"z":0,"turn":0}}"#,
            r#"{"protocol":1,"user":"a","install":"b","slot":"lamp.3","place":{"x":0,"z":0,"turn":0}}"#,
            r#"{"protocol":1,"user":"a","install":"b","slot":"lamp.3","item":"lamp.arm","place":{"x":1,"z":0,"turn":0}}"#,
            r#"{"protocol":1,"user":"a","install":"b","slot":"lamp.3","item":"lamp.arm","place":true}"#,
        ] {
            assert!(
                parse_equip(bad.as_bytes())
                    .unwrap_err()
                    .starts_with("place"),
                "{bad} was taken"
            );
        }
    }

    fn arrange_with(arrangement: Value) -> Result<Arrange, String> {
        let body =
            json!({ "protocol": 1, "user": "A", "install": "b", "arrangement": arrangement });
        parse_arrange(body.to_string().as_bytes())
    }

    #[test]
    fn an_arrangement_is_a_place_inside_the_desk_top_per_slot() {
        let read = arrange_with(json!({
            "mouse": { "x": -0.3, "z": 0.16, "turn": 0.5 },
            "lamp": { "x": 0.85, "z": -0.4, "turn": -std::f64::consts::PI, "later": true },
        }))
        .unwrap();
        assert_eq!(read.user, "a");
        assert_eq!(
            read.arrangement["mouse"],
            Place {
                x: -0.3,
                z: 0.16,
                turn: 0.5,
                floor: None,
            }
        );
        assert_eq!(read.arrangement["lamp"].turn, -std::f64::consts::PI);
        // A desk has one floor: a `floor` sent with it is not kept, and none is written back.
        let floored = arrange_with(json!({
            "mouse": { "x": 0, "z": 0, "turn": 0, "floor": "office" },
        }))
        .unwrap();
        assert_eq!(floored.arrangement["mouse"].floor, None);
        assert_eq!(
            serde_json::to_value(floored.arrangement["mouse"]).unwrap(),
            json!({ "x": 0.0, "z": 0.0, "turn": 0.0 })
        );
        assert_eq!(read.arrangement.len(), 2);
        for empty in [json!(null), json!({})] {
            assert!(
                arrange_with(empty.clone()).unwrap().arrangement.is_empty(),
                "{empty}"
            );
        }
        let absent = parse_arrange(br#"{"protocol":1,"user":"a","install":"b"}"#);
        assert_eq!(absent.unwrap_err(), "arrangement: missing");
    }

    #[test]
    fn an_arrangement_refuses_what_is_off_the_desk_or_not_a_place() {
        for bad in [
            json!([]),
            json!("left"),
            json!({ "Mouse": { "x": 0, "z": 0, "turn": 0 } }),
            json!({ "mo use": { "x": 0, "z": 0, "turn": 0 } }),
            json!({ "": { "x": 0, "z": 0, "turn": 0 } }),
            json!({ "mouse": [0, 0, 0] }),
            json!({ "mouse": { "x": 0, "z": 0 } }),
            json!({ "mouse": { "x": "0", "z": 0, "turn": 0 } }),
            json!({ "mouse": { "x": 0.851, "z": 0, "turn": 0 } }),
            json!({ "mouse": { "x": -0.86, "z": 0, "turn": 0 } }),
            json!({ "mouse": { "x": 0, "z": 0.41, "turn": 0 } }),
            json!({ "mouse": { "x": 0, "z": 0, "turn": 3.2 } }),
            json!({ "mouse": { "x": 0, "z": 0, "turn": null } }),
        ] {
            assert!(
                arrange_with(bad.clone())
                    .unwrap_err()
                    .starts_with("arrangement"),
                "{bad} was taken"
            );
        }
        let places = |count: usize| -> Value {
            Value::Object(
                (0..count)
                    .map(|i| (format!("s{i}"), json!({ "x": 0, "z": 0, "turn": 0 })))
                    .collect(),
            )
        };
        assert_eq!(
            arrange_with(places(64)).unwrap().arrangement.len(),
            64,
            "a desk of many copies"
        );
        assert!(arrange_with(places(65)).unwrap_err().contains("at most 64"));
        // A number too large for a double is not JSON this server reads.
        assert!(parse_arrange(
            br#"{"protocol":1,"user":"a","install":"b","arrangement":{"mouse":{"x":1e999,"z":0,"turn":0}}}"#
        )
        .is_err());
    }

    #[test]
    fn an_arrangement_names_each_slot_once() {
        let twice = br#"{"protocol":1,"user":"a","install":"b","arrangement":{"mouse":{"x":0,"z":0,"turn":0},"lamp":{"x":0,"z":0,"turn":0},"mouse":{"x":0.1,"z":0,"turn":0}}}"#;
        assert_eq!(
            parse_arrange(twice).unwrap_err(),
            "arrangement: \"mouse\" is named twice"
        );
        let once = br#"{"protocol":1,"user":"a","install":"b","arrangement":{"mouse":{"x":0,"z":0,"turn":0},"mice":{"x":0,"z":0,"turn":0}}}"#;
        assert_eq!(parse_arrange(once).unwrap().arrangement.len(), 2);
    }

    fn room_body(fields: Value) -> Vec<u8> {
        let mut body = json!({ "protocol": 1, "user": "Ayse", "install": "i-1" });
        if let (Value::Object(body), Value::Object(fields)) = (&mut body, fields) {
            body.extend(fields);
        }
        body.to_string().into_bytes()
    }

    #[test]
    fn a_thing_for_the_office_is_bought_with_a_place_inside_the_lounge() {
        let place = json!({ "x": 2.5, "z": 1.25, "turn": -1.5 });
        let buy = parse_room_buy(&room_body(
            json!({ "item": "seating.sofa", "place": place }),
        ))
        .unwrap();
        assert_eq!(
            buy,
            RoomBuy {
                user: "ayse".into(),
                install: "i-1".into(),
                item: "seating.sofa".into(),
                place: Place {
                    x: 2.5,
                    z: 1.25,
                    turn: -1.5,
                    floor: None,
                },
            }
        );
        // The lounge's corners are inside it.
        for corner in [
            json!({ "x": 0, "z": 0, "turn": 0 }),
            json!({ "x": MAX_ROOM_X, "z": MAX_ROOM_Z, "turn": std::f64::consts::PI }),
        ] {
            assert!(
                parse_room_buy(&room_body(json!({ "item": "fun.arcade", "place": corner })))
                    .is_ok()
            );
        }
        for bad in [
            json!({ "item": "fun.arcade" }),
            json!({ "item": "fun.arcade", "place": null }),
            json!({ "item": "fun.arcade", "place": { "x": -0.01, "z": 0, "turn": 0 } }),
            json!({ "item": "fun.arcade", "place": { "x": 6.01, "z": 0, "turn": 0 } }),
            json!({ "item": "fun.arcade", "place": { "x": 0, "z": 6.5, "turn": 0 } }),
            json!({ "item": "fun.arcade", "place": { "x": 0, "z": 0, "turn": 3.2 } }),
            json!({ "item": "fun.arcade", "place": { "x": 0, "z": 0 } }),
            json!({ "item": "fun.arcade", "place": [1, 2, 3] }),
        ] {
            assert!(
                parse_room_buy(&room_body(bad.clone()))
                    .unwrap_err()
                    .starts_with("place"),
                "{bad} was taken"
            );
        }
        assert!(
            parse_room_buy(&room_body(json!({ "item": "Fun Arcade", "place": place })))
                .unwrap_err()
                .starts_with("item:")
        );
    }

    #[test]
    fn a_thing_for_the_office_may_stand_on_the_desks_floor() {
        let on_floor = |place: Value| {
            parse_room_buy(&room_body(json!({ "item": "fun.arcade", "place": place })))
        };
        let buy = on_floor(json!({ "x": 31.5, "z": 120, "turn": 1, "floor": "office" })).unwrap();
        assert_eq!(
            buy.place,
            Place {
                x: 31.5,
                z: 120.0,
                turn: 1.0,
                floor: Some(Floor::Office),
            }
        );
        assert_eq!(
            serde_json::to_value(buy.place).unwrap(),
            json!({ "x": 31.5, "z": 120.0, "turn": 1.0, "floor": "office" })
        );
        // The desks' floor reaches further than the lounge does.
        for corner in [
            json!({ "x": 0, "z": 0, "turn": 0, "floor": "office" }),
            json!({ "x": MAX_OFFICE_X, "z": MAX_OFFICE_Z, "turn": -std::f64::consts::PI, "floor": "office" }),
        ] {
            assert!(on_floor(corner.clone()).is_ok(), "{corner}");
        }
        for bad in [
            json!({ "x": 40.01, "z": 0, "turn": 0, "floor": "office" }),
            json!({ "x": -0.5, "z": 0, "turn": 0, "floor": "office" }),
            json!({ "x": 0, "z": 240.5, "turn": 0, "floor": "office" }),
            json!({ "x": 0, "z": 0, "turn": 3.2, "floor": "office" }),
        ] {
            assert!(
                on_floor(bad.clone()).unwrap_err().starts_with("place."),
                "{bad} was taken"
            );
        }
        // Absent or null is the lounge, with the lounge's bounds.
        for lounge in [
            json!({ "x": 6, "z": 6.4, "turn": 0 }),
            json!({ "x": 6, "z": 6.4, "turn": 0, "floor": null }),
        ] {
            assert_eq!(
                on_floor(lounge.clone()).unwrap().place.floor,
                None,
                "{lounge}"
            );
        }
        assert_eq!(
            on_floor(json!({ "x": 7, "z": 1, "turn": 0, "floor": null })).unwrap_err(),
            "place.x: must be a number from 0 to 6"
        );
        assert_eq!(
            serde_json::to_value(
                on_floor(json!({ "x": 1, "z": 1, "turn": 0 }))
                    .unwrap()
                    .place
            )
            .unwrap(),
            json!({ "x": 1.0, "z": 1.0, "turn": 0.0 }),
            "a place in the lounge says no floor"
        );
        for bad in [
            json!("lounge"),
            json!("Office"),
            json!(1),
            json!({}),
            json!(true),
        ] {
            assert_eq!(
                on_floor(json!({ "x": 1, "z": 1, "turn": 0, "floor": bad.clone() })).unwrap_err(),
                "place.floor: must be \"office\" or absent",
                "{bad} was taken"
            );
        }
        // Moving a thing takes the same places.
        let moved = parse_room_place(&room_body(
            json!({ "id": 7, "place": { "x": 12, "z": 80, "turn": 0, "floor": "office" } }),
        ))
        .unwrap();
        assert_eq!(moved.place.unwrap().floor, Some(Floor::Office));
        assert!(parse_room_place(&room_body(
            json!({ "id": 7, "place": { "x": 1, "z": 1, "turn": 0, "floor": "roof" } }),
        ))
        .unwrap_err()
        .starts_with("place.floor"));
    }

    #[test]
    fn a_thing_in_the_office_is_moved_by_its_id_or_put_away_with_null() {
        let moved = parse_room_place(&room_body(
            json!({ "id": 7, "place": { "x": 1, "z": 2, "turn": 0.5 } }),
        ))
        .unwrap();
        assert_eq!(moved.id, 7);
        assert_eq!(
            moved.place,
            Some(Place {
                x: 1.0,
                z: 2.0,
                turn: 0.5,
                floor: None,
            })
        );
        let away = parse_room_place(&room_body(json!({ "id": 7, "place": null }))).unwrap();
        assert_eq!(away.place, None);
        // Absent is not null: a misspelt field never puts a thing away.
        assert_eq!(
            parse_room_place(&room_body(json!({ "id": 7 }))).unwrap_err(),
            "place: missing"
        );
        for bad in [json!(0), json!(-1), json!(1.5), json!("7"), Value::Null] {
            assert!(
                parse_room_place(&room_body(json!({ "id": bad.clone(), "place": null })))
                    .unwrap_err()
                    .starts_with("id:"),
                "{bad} was taken"
            );
        }
    }

    #[test]
    fn an_interaction_names_a_kind_and_a_target() {
        let interact =
            parse_interact(&room_body(json!({ "kind": "watch", "target": "window.2" }))).unwrap();
        assert_eq!(
            interact,
            Interact {
                user: "ayse".into(),
                install: "i-1".into(),
                kind: "watch".into(),
                target: "window.2".into(),
            }
        );
        for bad in [
            json!(""),
            json!("Watch"),
            json!("2watch"),
            json!("watch.out"),
            json!("w".repeat(25)),
            json!(1),
        ] {
            assert!(
                parse_interact(&room_body(
                    json!({ "kind": bad.clone(), "target": "cooler" })
                ))
                .unwrap_err()
                .starts_with("kind:"),
                "{bad} was taken"
            );
        }
        for bad in [
            json!(""),
            json!("Window 2"),
            json!("x".repeat(49)),
            Value::Null,
        ] {
            assert!(
                parse_interact(&room_body(
                    json!({ "kind": "drink", "target": bad.clone() })
                ))
                .unwrap_err()
                .starts_with("target:"),
                "{bad} was taken"
            );
        }
    }

    #[test]
    fn a_gift_names_someone_by_the_rule_of_a_login_and_an_item() {
        let gift = parse_gift(&room_body(json!({ "to": "Mehmet.Y", "item": "gift.tea" }))).unwrap();
        assert_eq!(
            gift,
            SendGift {
                user: "ayse".into(),
                install: "i-1".into(),
                to: "mehmet.y".into(),
                item: "gift.tea".into(),
            }
        );
        assert_eq!(
            parse_gift(&room_body(json!({ "to": "çağrı", "item": "gift.simit" })))
                .unwrap()
                .to,
            "çağrı"
        );
        for bad in [
            json!(""),
            json!("has space"),
            json!("a/b"),
            json!("u".repeat(65)),
            json!(7),
            Value::Null,
        ] {
            assert!(
                parse_gift(&room_body(json!({ "to": bad.clone(), "item": "gift.tea" })))
                    .unwrap_err()
                    .starts_with("to:"),
                "{bad} was taken"
            );
        }
        assert_eq!(
            parse_gift(&room_body(json!({ "item": "gift.tea" }))).unwrap_err(),
            "to: missing"
        );
        for bad in [json!(""), json!("Gift.Tea"), json!("gift tea"), Value::Null] {
            assert!(
                parse_gift(&room_body(json!({ "to": "mehmet", "item": bad.clone() })))
                    .unwrap_err()
                    .starts_with("item:"),
                "{bad} was taken"
            );
        }
        assert!(
            parse_gift(br#"{"protocol":1,"install":"i-1","to":"a","item":"gift.tea"}"#)
                .unwrap_err()
                .starts_with("user:")
        );
        assert!(parse_gift(
            br#"{"protocol":2,"user":"a","install":"i-1","to":"b","item":"gift.tea"}"#
        )
        .unwrap_err()
        .contains("newer"));
    }
}
