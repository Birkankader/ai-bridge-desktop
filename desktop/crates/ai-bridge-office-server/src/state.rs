//! Everything the server knows, and the rules of docs/desktop/OFFICE.md applied to it: who is in the
//! room and in which state, each install's token totals per day, the daily leaderboard snapshot, and
//! each person's wallet and desk in the shop, the look each person chose, the things people bought
//! for the office's lounge, and the gifts people sent each other that are not finished yet.
//!
//! No method here reads a clock. Each takes the moment (`now`, milliseconds since the Unix epoch) and
//! the server's calendar day (`today`) from its caller, so tests drive time without sleeping and one
//! request sees one moment throughout.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::Span;
use serde::{Deserialize, Serialize};

use crate::board::{BoardView, Boards};
use crate::campaigns::{self, Campaign, CampaignView};
use crate::catalog::{split_color, split_slot, Area, Catalog, Item, MAX_COPIES};
use crate::chat::Interaction;
use crate::foosball::{Foosball, FoosballView};
use crate::moderation::{self, Flag, LogEntry, Rules, Standing};
use crate::music::{MusicView, Play, Song};
use crate::organization::Organization;
use crate::pets::{BowlRow, Bowls};
use crate::protocol::{
    day_key, Busy, Buy, Equip, InstallState, Look, Presence, UpdateLook, Usage,
    MAX_ARRANGEMENT_ENTRIES, PROTOCOL,
};
use crate::protocol::{Arrange, Arrangement, Place, RoomBuy, RoomPlace, SendGift};
use crate::roam::{RoamView, Roaming};
use crate::scene::{Scene, VisitorRow};
use crate::snow::{PlowView, Snow, Snowman};
use crate::songs;

/// How long after its last presence an install still counts as in the room.
pub const ONLINE_MS: u64 = 45_000;
/// How far a new reading of when the user was last at the computer, or of when a meeting ends, may
/// stray from the one kept before it is taken: each presence measures them again, a few seconds
/// off, and the room's labels should not move by those seconds.
const DRIFT_MS: u64 = 60_000;
/// A person not seen for this long is left out of `people` (kept in the data).
pub const LISTED_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// Days of usage kept, counted back from today; older days are dropped from storage.
pub const KEEP_DAYS: i64 = 62;
/// How many days after today a usage day may be: a client a few time zones east is already on
/// tomorrow. A later day could never be ranked and would only grow the file, so it is ignored.
pub const AHEAD_DAYS: i64 = 1;
/// Days back from today whose tokens go into a wallet. A client sends its last 31 days. An older day
/// is never credited, so its credit can be forgotten after `KEEP_DAYS` without ever counting twice.
pub const CREDIT_DAYS: i64 = 31;
/// Seconds until the client's next presence (`every`).
pub const EVERY_SECONDS: u64 = 15;
/// The version of `office.json`.
pub const SCHEMA_VERSION: u32 = 1;
/// The most things the office holds, everyone's together, placed or put away.
pub const MAX_ROOM_ITEMS: usize = 60;
/// The most things one person may have in the office.
pub const MAX_ROOM_ITEMS_EACH: usize = 10;
/// Seconds from a gift's `start` until it is on the recipient's desk: the robot's trip there. The app
/// draws the trip from the same number.
pub const GIFT_LEAD_SECONDS: u64 = 30;
/// Seconds after a gift is finished until the robot has fetched the empties and gone back. The app
/// draws it from the same number.
pub const GIFT_TAIL_SECONDS: u64 = 60;
/// The most gifts one person may have under way at once, on their desk or waiting for it.
pub const GIFT_QUEUE: usize = 3;
/// How many gifts one person may send within [`GIFT_RATE_WINDOW_MS`].
pub const GIFT_RATE_COUNT: usize = 3;
pub const GIFT_RATE_WINDOW_MS: u64 = 10 * 60 * 1000;
/// How many gifts one person may send within [`GIFT_DAY_MS`].
pub const GIFTS_A_DAY: usize = 15;
/// The last 24 hours, counted back from now: how long a send counts against [`GIFTS_A_DAY`] and is
/// kept.
pub const GIFT_DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// A person's state in the room.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomState {
    Working,
    Idle,
    #[default]
    Offline,
}

/// One install of a person, as its newest presence left it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub last_seen: u64,
    pub state: InstallState,
    pub state_since: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Per day `YYYY-MM-DD`, the largest totals ever reported.
    #[serde(default)]
    pub usage: BTreeMap<String, Usage>,
    /// While the install says its user is away from the computer: when they last used it, on the
    /// server's clock. In memory only, never written to the data file.
    #[serde(skip)]
    pub away_since: Option<u64>,
    /// What the user's calendar holds now and when it ends, on the server's clock. In memory only,
    /// never written to the data file.
    #[serde(skip)]
    pub calendar: Option<(Busy, u64)>,
    /// While the install says its user used the computer in the last minutes. In memory only, never
    /// written to the data file.
    #[serde(skip)]
    pub active: bool,
}

/// `fresh` unless `kept` is within `DRIFT_MS` of it.
fn steady(kept: Option<u64>, fresh: u64) -> u64 {
    match kept {
        Some(kept) if kept.abs_diff(fresh) <= DRIFT_MS => kept,
        _ => fresh,
    }
}

/// One person (one login), with every install they use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    /// The newest display name any install sent.
    pub name: String,
    pub first_seen: u64,
    /// The state last shown and when it began. Kept so `since` stays put while the state does, also
    /// across a restart; brought up to date by `refresh` whenever the room is read.
    #[serde(default)]
    pub state: RoomState,
    #[serde(default)]
    pub since: u64,
    #[serde(default)]
    pub installs: BTreeMap<String, Install>,
}

impl Person {
    fn last_seen(&self) -> u64 {
        self.installs
            .values()
            .map(|install| install.last_seen)
            .max()
            .unwrap_or(0)
    }

    /// `working` if any install in the room is working, else `idle` if any install is in the room,
    /// else `offline`.
    pub(crate) fn current_state(&self, now: u64) -> RoomState {
        let mut state = RoomState::Offline;
        for install in self.installs.values() {
            if now.saturating_sub(install.last_seen) <= ONLINE_MS {
                match install.state {
                    InstallState::Working => return RoomState::Working,
                    InstallState::Idle => state = RoomState::Idle,
                }
            }
        }
        state
    }

    /// Brings the shown state up to `now`. A change into `working` or `idle` began now (the moment it
    /// was first seen); `offline` began at the last presence. Returns whether anything changed.
    fn refresh(&mut self, now: u64) -> bool {
        let current = self.current_state(now);
        let since = match current {
            RoomState::Offline => self.last_seen(),
            _ if current == self.state => self.since,
            _ => now,
        };
        let changed = current != self.state || since != self.since;
        self.state = current;
        self.since = since;
        changed
    }

    /// Away while every install in the room says so: since the latest of their moments, the last
    /// time the person used any of those computers. `None` while one of them is in use, or while
    /// none is in the room.
    fn away(&self, now: u64) -> Option<u64> {
        let mut since = None;
        for install in self.installs.values() {
            if now.saturating_sub(install.last_seen) > ONLINE_MS {
                continue;
            }
            let at = install.away_since?;
            since = Some(since.map_or(at, |kept: u64| kept.max(at)));
        }
        since
    }

    /// At the computer while one install in the room says its user used it in the last minutes.
    fn active(&self, now: u64) -> bool {
        self.installs
            .values()
            .any(|install| now.saturating_sub(install.last_seen) <= ONLINE_MS && install.active)
    }

    /// What the calendars of the installs in the room hold now: out of office before a meeting, and
    /// of two of a kind the one that ends later.
    fn calendar(&self, now: u64) -> Option<(Busy, u64)> {
        self.installs
            .values()
            .filter(|install| now.saturating_sub(install.last_seen) <= ONLINE_MS)
            .filter_map(|install| install.calendar)
            .filter(|(_, until)| *until > now)
            .max()
    }

    fn tokens_between(&self, from: &str, to: &str) -> u64 {
        self.installs
            .values()
            .flat_map(|install| install.usage.range(from.to_string()..=to.to_string()))
            .fold(0u64, |sum, (_, usage)| sum.saturating_add(usage.tokens()))
    }
}

/// What a person has to spend in the shop and what their desk holds. Kept apart from `people`, so a
/// person who turns the office off and on again finds their tokens and things where they left them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wallet {
    /// Every token ever credited.
    #[serde(default)]
    pub earned: u64,
    /// Every token spent in the shop.
    #[serde(default)]
    pub spent: u64,
    /// Per day `YYYY-MM-DD`, the day's tokens of every install summed when it was last credited. A
    /// day is credited only by what it grew since, so a repeat, an install that leaves and comes back
    /// or a reinstall that sends the same days again adds nothing.
    #[serde(default)]
    pub credited: BTreeMap<String, u64>,
    #[serde(default)]
    pub owned: BTreeSet<String>,
    /// Per desk's thing in `owned`, how many more of it the person owns than the first: each one
    /// for a copy slot of the thing's own (`lamp.2` to `lamp.9`), at most [`MAX_COPIES`]. Absent
    /// from the file while there are none, so a wallet without copies is written as before them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub copies: BTreeMap<String, u32>,
    /// Per slot, the owned item on the desk, with its color when it is not in its first
    /// (`mousepad.leopard.purple`). A slot without one shows the desk as it was.
    #[serde(default)]
    pub equipped: BTreeMap<String, String>,
    /// Per day, how many of the day's `credited` tokens counted: what the rules of fair play let
    /// through. `earned` and the leaderboard are made of these, never of `credited`.
    #[serde(default)]
    pub counted: BTreeMap<String, u64>,
    /// Per day, the hours of the clock (UTC) in which the day's tokens grew while the server
    /// watched, bit `h` for hour `h`. A day that grew in nearly every hour was nobody's working day.
    #[serde(default)]
    pub hours: BTreeMap<String, u32>,
    /// Days the admin struck out: nothing of them counts, whatever comes later.
    #[serde(default)]
    pub voided: BTreeSet<String>,
    /// Tokens the admin gave.
    #[serde(default)]
    pub granted: u64,
    /// Tokens the admin took.
    #[serde(default)]
    pub taken: u64,
    /// Tokens that came with gifts others sent the person (half of each gift's price) and as the
    /// share of the coins played at the foosball table. Spent like any other, never part of the
    /// leaderboard or of what counted. Absent from the file while
    /// there are none, so a wallet without them is written as before them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub received: u64,
    /// Coins of the music box and the foosball table the person bought and has not played. Absent from the file while none.
    #[serde(default, skip_serializing_if = "is_none_left")]
    pub coins: u32,
}

/// Whether a count of coins is 0, to leave it out of the data file while it is.
fn is_none_left(coins: &u32) -> bool {
    *coins == 0
}

/// Whether a number is 0, to leave a field out of the data file while it is.
fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl Wallet {
    /// What counted and what the admin gave, less what the admin took.
    pub fn earned_in_all(&self) -> u64 {
        self.earned
            .saturating_add(self.granted)
            .saturating_sub(self.taken)
    }

    /// What is left to spend: what counted, what the admin gave and what came with gifts, less what
    /// the admin took and what was spent. What the admin took is taken after the gifts are added, so
    /// a take still reaches tokens that came with gifts.
    pub fn balance(&self) -> u64 {
        self.earned
            .saturating_add(self.granted)
            .saturating_add(self.received)
            .saturating_sub(self.taken)
            .saturating_sub(self.spent)
    }

    /// The tokens of `from` to `to` (both included) that counted.
    pub fn counted_between(&self, from: &str, to: &str) -> u64 {
        self.counted
            .range(from.to_string()..=to.to_string())
            .fold(0u64, |sum, (_, tokens)| sum.saturating_add(*tokens))
    }

    /// How many of `item` the person owns: none, or the first and its copies.
    pub fn count_of(&self, item: &str) -> u32 {
        if !self.owned.contains(item) {
            return 0;
        }
        self.copies
            .get(item)
            .copied()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// How many things for the desk and the figure the person owns, each copy counted.
    pub fn things(&self) -> usize {
        self.owned
            .iter()
            .map(|item| self.count_of(item) as usize)
            .sum()
    }
}

/// One thing someone bought for the office.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomItem {
    /// Its own id, given when it was bought and never given again.
    pub id: u64,
    /// The catalog's item.
    pub item: String,
    /// Who bought it, the person id the room uses: the one person who may put it away, and move it
    /// while the admin does not let everyone carry the office's things (`Scene::carry`).
    pub owner: String,
    /// Where it stands in the lounge; null while put away.
    pub place: Option<Place>,
    /// A lamp or a fireplace someone turned off (`POST /v1/room/switch`); absent while it is lit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// A gift one person sent another. Everything about it follows from when it starts and how long it
/// lasts: the robot brings it to the desk in [`GIFT_LEAD_SECONDS`], the recipient drinks or eats it
/// for `lasts` seconds, and the robot takes the empties away in [`GIFT_TAIL_SECONDS`] more. Every
/// computer draws it from these numbers on the server's clock, so all show the same moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gift {
    /// Its own id, given when it was sent and never given again.
    pub id: u64,
    /// The catalog's gift.
    pub item: String,
    /// Who sent it and who it is for, the person ids the room uses.
    pub from: String,
    pub to: String,
    /// When the robot sets off with it, milliseconds since the Unix epoch: when it was sent, or when
    /// the recipient's gift before it ended.
    pub start: u64,
    /// Seconds it lasts on the desk, copied from the catalog when it was sent.
    pub lasts: u64,
    /// The tokens it brought its recipient: half its price when it was sent, rounded down. Absent
    /// while none, as for a free gift and one saved before gifts brought any.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tokens: u64,
}

impl Gift {
    /// When it is over, the robot back where it came from, in milliseconds since the Unix epoch.
    pub fn end(&self) -> u64 {
        let seconds = GIFT_LEAD_SECONDS
            .saturating_add(self.lasts)
            .saturating_add(GIFT_TAIL_SECONDS);
        self.start.saturating_add(seconds.saturating_mul(1000))
    }

    /// Whether it is still under way at `now`: on its way, on the desk or being fetched.
    pub fn unfinished(&self, now: u64) -> bool {
        self.end() > now
    }
}

/// Why the shop said no. Each has a code a client can show in its own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The install never sent a presence, or left: only someone in the room can shop.
    UnknownInstall,
    UnknownItem,
    UnknownSlot,
    /// The item goes in another slot than the one named.
    WrongSlot,
    /// A desk's thing bought for the office, or the office's for a desk.
    WrongArea,
    Owned,
    NotOwned,
    NotEnough,
    /// No thing in the office has this id.
    UnknownThing,
    /// The thing in the office is someone else's.
    NotYours,
    /// The office holds [`MAX_ROOM_ITEMS`] things already.
    RoomFull,
    /// The caller has [`MAX_ROOM_ITEMS_EACH`] things in the office already.
    TooMany,
    /// The caller owns [`MAX_COPIES`] copies of the desk's thing already.
    TooManyCopies,
    /// The caller's arrangement names [`MAX_ARRANGEMENT_ENTRIES`] slots already, not this one.
    TooManyPlaces,
    /// A place on the desk for something that does not stand on one: clothes. A request that cannot
    /// be, answered `400` like a body that cannot be read, without a code.
    PlaceOffDesk,
    /// The thing is an admin's own, and the caller is not one.
    AdminOnly,
    /// Nobody can buy the thing: the office's admin gives it.
    NotForSale,
    /// The admin took the caller's voice in the chat.
    Muted,
    /// The admin closed the office to the caller.
    Banned,
    /// The admin turned gifts off.
    GiftsOff,
    /// The office knows nobody of the id a gift is for.
    UnknownPerson,
    /// A gift for oneself.
    SelfGift,
    /// The one a gift is for is not at their desk now.
    NotHere,
    /// The caller's last gift to the same person is not finished yet.
    AlreadySent,
    /// The one a gift is for has [`GIFT_QUEUE`] gifts under way already.
    DeskFull,
    /// The caller sent [`GIFT_RATE_COUNT`] gifts within [`GIFT_RATE_WINDOW_MS`].
    TooFast,
    /// The caller sent [`GIFTS_A_DAY`] gifts within [`GIFT_DAY_MS`].
    GiftLimit,
    /// The office holds [`crate::snow::MAX_SNOWMEN`] snowmen already, every one of them stacked or
    /// dressed.
    SnowFull,
    /// Stacking would make a snowman of more than [`crate::snow::MAX_BALLS`] balls.
    TooTall,
    /// No snowman has this id.
    UnknownSnowman,
    /// The room is not dressed for the New Year, so there is no snow.
    NoSnow,
    /// The admin turned the music box off.
    MusicOff,
    /// The music box has no song of this id.
    UnknownSong,
    /// The caller has no coin for the music box.
    NoCoin,
    /// The song plays or waits already.
    SongWaiting,
    /// [`crate::music::MUSIC_QUEUE`] songs play or wait already.
    MusicFull,
    /// The caller has [`crate::music::MUSIC_QUEUE_EACH`] songs playing or waiting already.
    TooManySongs,
    /// The admin closed the foosball table.
    FoosballOff,
    /// No foosball table with this id stands in the office.
    NoTable,
    /// Someone plays at that table, or waits for an answer to play.
    TableBusy,
    /// The caller has a match, or an invitation to one, already.
    Playing,
    /// The one invited has a match, or an invitation to one, already.
    TheyPlay,
    /// A match against oneself.
    SelfMatch,
    /// No match, or no invitation of the caller's, has this id.
    UnknownMatch,
    /// Someone else has the thing in their hands.
    Carried,
    /// The thing is not one that is turned on and off.
    NoSwitch,
    /// The plough clears the ways now, or did a moment ago.
    PlowBusy,
    /// The admin turned writing on the whiteboard off.
    BoardOff,
    /// No whiteboard with this id stands in the office.
    NoBoard,
    /// The whiteboard holds [`crate::board::MAX_NOTES`] notes already.
    BoardFull,
    /// The caller has [`crate::board::MAX_NOTES_EACH`] notes on the whiteboard already.
    TooManyNotes,
    /// No note has this id.
    UnknownNote,
    /// The note has a word that does not go on the office's whiteboard.
    BadWords,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::UnknownInstall => "unknownInstall",
            Refusal::UnknownItem => "unknownItem",
            Refusal::UnknownSlot => "unknownSlot",
            Refusal::WrongSlot => "wrongSlot",
            Refusal::WrongArea => "wrongArea",
            Refusal::Owned => "owned",
            Refusal::NotOwned => "notOwned",
            Refusal::NotEnough => "notEnough",
            Refusal::UnknownThing => "unknownThing",
            Refusal::NotYours => "notYours",
            Refusal::RoomFull => "roomFull",
            Refusal::TooMany => "tooMany",
            Refusal::TooManyCopies => "tooManyCopies",
            Refusal::TooManyPlaces => "tooManyPlaces",
            // Never sent: the answer is a plain 400 (`server::refused`). Named for the log.
            Refusal::PlaceOffDesk => "placeOffDesk",
            Refusal::AdminOnly => "adminOnly",
            Refusal::NotForSale => "notForSale",
            Refusal::Muted => "muted",
            Refusal::Banned => "banned",
            Refusal::GiftsOff => "giftsOff",
            Refusal::UnknownPerson => "unknownPerson",
            Refusal::SelfGift => "selfGift",
            Refusal::NotHere => "notHere",
            Refusal::AlreadySent => "alreadySent",
            Refusal::DeskFull => "deskFull",
            Refusal::TooFast => "tooFast",
            Refusal::GiftLimit => "giftLimit",
            Refusal::SnowFull => "snowFull",
            Refusal::TooTall => "tooTall",
            Refusal::UnknownSnowman => "unknownSnowman",
            Refusal::NoSnow => "noSnow",
            Refusal::MusicOff => "musicOff",
            Refusal::UnknownSong => "unknownSong",
            Refusal::NoCoin => "noCoin",
            Refusal::SongWaiting => "songWaiting",
            Refusal::MusicFull => "musicFull",
            Refusal::TooManySongs => "tooManySongs",
            Refusal::FoosballOff => "foosballOff",
            Refusal::NoTable => "noTable",
            Refusal::TableBusy => "tableBusy",
            Refusal::Playing => "playing",
            Refusal::TheyPlay => "theyPlay",
            Refusal::SelfMatch => "selfMatch",
            Refusal::UnknownMatch => "unknownMatch",
            Refusal::Carried => "carried",
            Refusal::NoSwitch => "noSwitch",
            Refusal::PlowBusy => "plowBusy",
            Refusal::BoardOff => "boardOff",
            Refusal::NoBoard => "noBoard",
            Refusal::BoardFull => "boardFull",
            Refusal::TooManyNotes => "tooManyNotes",
            Refusal::UnknownNote => "unknownNote",
            Refusal::BadWords => "badWords",
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Refusal::UnknownInstall => "this install is not in the room; send a presence first",
            Refusal::UnknownItem => "no such item in this server's shop",
            Refusal::UnknownSlot => "no such slot in this server's shop",
            Refusal::WrongSlot => "the item goes in another slot",
            Refusal::WrongArea => "the item goes elsewhere: on a desk or in the office",
            Refusal::Owned => "the item is already yours",
            Refusal::NotOwned => "the item is not yours",
            Refusal::NotEnough => "not enough tokens to spend",
            Refusal::UnknownThing => "no such thing in the office",
            Refusal::NotYours => "only the one who bought it may move it",
            Refusal::RoomFull => "the office holds as many things as it can",
            Refusal::TooMany => "you have as many things in the office as one person may",
            Refusal::TooManyCopies => "you have as many of this thing as one person may",
            Refusal::TooManyPlaces => "your desk's arrangement holds as many places as it may",
            Refusal::PlaceOffDesk => "place: only a thing for a desk stands on one",
            Refusal::AdminOnly => "only the office's admin may have this",
            Refusal::NotForSale => "this is not for sale; the office's admin gives it",
            Refusal::Muted => "the office's admin has taken your voice in the chat",
            Refusal::Banned => "the office's admin has closed the office to you",
            Refusal::GiftsOff => "the office's admin has turned gifts off",
            Refusal::UnknownPerson => "nobody in this office has this id",
            Refusal::SelfGift => "a gift is for someone else",
            Refusal::NotHere => "they are not at their desk now",
            Refusal::AlreadySent => "your last gift to them is not finished yet",
            Refusal::DeskFull => "they have as many gifts under way as one desk takes",
            Refusal::TooFast => "that was a lot in a short time; wait a little",
            Refusal::GiftLimit => "at most 15 gifts in 24 hours; wait a while",
            Refusal::SnowFull => "the office holds as many snowmen as it can",
            Refusal::TooTall => "a snowman has at most 3 balls",
            Refusal::UnknownSnowman => "no such snowman in the office",
            Refusal::NoSnow => "there is snow only while the office is dressed for the New Year",
            Refusal::MusicOff => "the office's admin has turned the music box off",
            Refusal::UnknownSong => "the music box has no such song",
            Refusal::NoCoin => "a song takes a coin; buy one first",
            Refusal::SongWaiting => "the song plays or waits already",
            Refusal::MusicFull => "as many songs wait as the music box takes",
            Refusal::TooManySongs => "you have as many songs waiting as one person may",
            Refusal::FoosballOff => "the office's admin has closed the foosball table",
            Refusal::NoTable => "no such foosball table stands in the office",
            Refusal::TableBusy => "someone is playing at this table",
            Refusal::Playing => "you have a match already",
            Refusal::TheyPlay => "they have a match already",
            Refusal::SelfMatch => "a match is against someone else",
            Refusal::UnknownMatch => "no such match",
            Refusal::Carried => "someone is carrying it now",
            Refusal::NoSwitch => "there is nothing to turn on or off",
            Refusal::PlowBusy => "the plough is out, or cleared the ways within the last 5 minutes",
            Refusal::BoardOff => "the office's admin has turned writing on the whiteboard off",
            Refusal::NoBoard => "no such whiteboard stands in the office",
            Refusal::BoardFull => "the whiteboard is full",
            Refusal::TooManyNotes => "you have 3 notes on this whiteboard; wipe one off first",
            Refusal::UnknownNote => "that note is not on the whiteboard any more",
            Refusal::BadWords => "that does not go on the office's whiteboard",
        }
    }
}

/// What the rules of fair play mean for the caller, in their shop.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FairPlay {
    /// The most tokens of one day that count; absent while there is no ceiling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_cap: Option<u64>,
    /// The caller's tokens of the server's today that counted so far.
    pub today: u64,
    /// `true` while the admin has stopped the caller's tokens from counting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    /// `true` while the caller's app is older than the one the office asks for, so that its tokens
    /// do not count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_needed: Option<bool>,
    /// `true` while the office lets what an agent spends at a computer nobody has used for half an
    /// hour count; absent while the app is to leave those tokens out, as it does by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts_unattended: Option<bool>,
}

/// A wallet as its owner sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct WalletView {
    pub earned: u64,
    pub spent: u64,
    pub balance: u64,
    /// Tokens that came with gifts others sent; 0 while none.
    pub received: u64,
}

/// The shop as the caller sees it: everything for sale with this server's prices, and their own
/// wallet, things and desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopView {
    pub items: Vec<Item>,
    pub wallet: WalletView,
    pub owned: Vec<String>,
    pub equipped: BTreeMap<String, String>,
    /// Per item of `owned`, how many more of it the caller owns than the first; `{}` while none.
    pub copies: BTreeMap<String, u32>,
    /// How many days back tokens go into a wallet.
    pub credit_days: i64,
    /// `true` for an admin of the office, whose shop also lists an admin's own things.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin: Option<bool>,
    /// What counts for the caller. Its presence says this server keeps the rules of fair play.
    pub fair_play: FairPlay,
    /// The campaigns running now; absent while none is. The prices of `items` are theirs already.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub campaigns: Vec<CampaignView>,
}

/// One row of a ranking, with the person's id and name: the server's own copy, never sent to a
/// client as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ranked {
    pub rank: u32,
    pub id: String,
    pub name: String,
    pub tokens: u64,
}

/// The three periods of the leaderboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Periods<T> {
    pub day: T,
    pub week: T,
    pub month: T,
}

/// The leaderboard as made once a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// The server's date when it was made; a new one is made when the date differs.
    pub made_for: String,
    /// The last whole day it covers (the day before `made_for`).
    pub as_of: String,
    pub computed_at: u64,
    pub periods: Periods<Vec<Ranked>>,
}

/// What a presence did to the room, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joined {
    /// A person the server did not know.
    Person,
    /// A new install of a known person.
    Install,
    /// An install the server knew.
    Known,
}

/// What a leave removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    Nothing,
    Install,
    /// The person's last install, so the person too.
    Person,
}

/// One person in `people` of the presence answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoomRow {
    pub id: String,
    pub name: String,
    pub state: RoomState,
    pub since: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub you: Option<bool>,
    /// Per slot, what the person put on their desk; absent while nothing is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desk: Option<BTreeMap<String, String>>,
    /// Per slot, what the person's figure wears of the shop's clothes; absent while nothing is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wear: Option<BTreeMap<String, String>>,
    /// The look the person chose; absent while they chose none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// Where the person put the things on their desk; absent while everything stands in its
    /// standard place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<Arrangement>,
    /// The person's own seat in the room, from 0: kept for as long as they are listed, so someone
    /// coming or going never moves anyone else. No two people in `people` share one.
    pub seat: u32,
    /// The person's newest interaction of the last `chat::ACT_SHOWN_MS`; absent while there is none.
    /// Kept in memory by the chat, so the server's route adds it to the state's answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interaction: Option<Interaction>,
    /// While every computer of the person in the room says nobody has used it for a while, or its
    /// screen is locked; absent otherwise, and from apps that do not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub away: Option<AwayRow>,
    /// What the person's calendar holds now; absent while it holds nothing, and from apps that do
    /// not say. Only the kind and the end, never what the meeting is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar: Option<CalendarRow>,
    /// `true` while one of the person's computers in the room says they used it in the last
    /// minutes; absent otherwise, and from apps that do not say. Never with `away`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// `true` for an admin of the office; absent for everyone else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin: Option<bool>,
}

/// `away` of a room row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AwayRow {
    /// When the person last used one of their computers, on the server's clock.
    pub since: u64,
}

/// `calendar` of a room row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CalendarRow {
    pub busy: Busy,
    /// When it ends, on the server's clock.
    pub until: u64,
}

/// One row of the leaderboard as a caller sees it: only their own row has `you` and `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MaskedRow {
    pub rank: u32,
    pub tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub you: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The leaderboard as a caller sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedLeaderboard {
    pub as_of: String,
    pub computed_at: u64,
    pub periods: Periods<Vec<MaskedRow>>,
}

/// The answer to `POST /v1/presence`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceAnswer {
    pub protocol: u64,
    pub now: u64,
    pub every: u64,
    pub people: Vec<RoomRow>,
    pub leaderboard: Option<MaskedLeaderboard>,
    pub shop: ShopView,
    /// The caller's own look, empty while they chose none. Its presence says this server keeps looks.
    pub look: Look,
    /// The caller's own arrangement, empty while everything stands in its standard place. Its presence
    /// says this server keeps arrangements.
    pub arrangement: Arrangement,
    /// The things in the office: every placed one, and the caller's own put away. Its presence says
    /// this server sells things for the office.
    pub room_items: Vec<RoomItem>,
    /// The season's theme the room is dressed in, such as `newyear`; absent while none. Read from
    /// the server's clock, so the server's route adds it to the state's answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<&'static str>,
    /// The visitor while they are in the office; absent otherwise. Added by the server's route, as
    /// `theme` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visitor: Option<VisitorRow>,
    /// Every gift not finished yet, in the order of their ids; absent while the admin turned gifts
    /// off. Its presence says this server has gifts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gifts: Option<Vec<Gift>>,
    /// The music box with the caller's coins and the songs people put on; absent while the admin
    /// turned it off. Its presence says this server has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub music: Option<MusicView>,
    /// The foosball matches being played, with the caller's coins; absent while the admin closed the
    /// table. Its presence says this server plays foosball.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foosball: Option<FoosballView>,
    /// Every snowman in the office, in the order of their ids, while the room is dressed for the
    /// New Year (an empty list while none stands); absent otherwise. Added by the server's route, as
    /// `theme` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snowmen: Option<Vec<Snowman>>,
    /// When someone last sent the snow plough out; there with `snowmen`, and by the same route.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plow: Option<PlowView>,
    /// The notes on the office's whiteboards; absent while the admin turned writing off. Its presence
    /// says this server keeps them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<BoardView>,
    /// The version of the organization's settings, which an app then asks for at
    /// `/v1/organization`; empty while there are none. Its presence says this server gives them.
    pub organization: String,
    /// Who walks about the office freely, and whether everyone may carry its things. Its presence says
    /// this server lets people walk about.
    pub roam: RoamView,
    /// The bowls of the office's cats. Their presence says this server lets people fill them.
    pub bowls: Vec<BowlRow>,
}

/// The answer to `POST /v1/look`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LookAnswer {
    pub protocol: u64,
    pub look: Look,
}

/// The answer to `POST /v1/desk/arrange`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArrangeAnswer {
    pub protocol: u64,
    pub arrangement: Arrangement,
}

/// The answer to `POST /v1/shop/buy` and `/v1/shop/equip`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShopAnswer {
    pub protocol: u64,
    pub shop: ShopView,
}

/// The answer to `POST /v1/room/buy` and `/v1/room/place`: the caller's shop and the things in the
/// office as the presence answer has them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomAnswer {
    pub protocol: u64,
    pub shop: ShopView,
    pub room_items: Vec<RoomItem>,
    /// The thing just bought, so the client knows which one is new.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bought: Option<u64>,
}

/// The answer to `POST /v1/gift`: the caller's shop, the gift just sent, and every gift not finished
/// yet as the presence answer has them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GiftAnswer {
    pub protocol: u64,
    pub shop: ShopView,
    pub gift: Gift,
    pub gifts: Vec<Gift>,
}

/// One install on the admin page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminInstall {
    pub install: String,
    pub state: InstallState,
    pub state_since: u64,
    pub last_seen: u64,
    pub online: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

/// One person on the admin page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminPerson {
    pub id: String,
    pub name: String,
    pub state: RoomState,
    pub since: u64,
    pub first_seen: u64,
    pub last_seen: u64,
    /// Whether clients list the person (seen within 30 days).
    pub listed: bool,
    /// Today's totals so far, every install summed.
    pub today_usage: Usage,
    pub installs: Vec<AdminInstall>,
    /// Their wallet: what they can spend, what they spent and how many things they own (for their desk,
    /// each copy counted, and in the office).
    pub balance: u64,
    pub spent: u64,
    pub owned: usize,
    /// How many of today's tokens counted.
    pub today_counted: u64,
    /// What the admin gave and took.
    pub granted: u64,
    pub taken: u64,
    /// Tokens that came with gifts others sent them and as their share of the foosball table's coins.
    pub received: u64,
    /// How the admin set the person apart.
    pub standing: Standing,
    /// Whether the person is an admin of the office.
    pub admin: bool,
    /// `true` for someone who left the office or was never in it: only what is kept of them (a
    /// wallet, things, a standing) is known.
    pub left: bool,
    /// The newest day `YYYY-MM-DD` with tokens from a computer of theirs that has left the office
    /// since, when it is newer than every day the computers still here reported. `last_seen` and
    /// `installs` say nothing of that computer, so without this the person looks long gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gone_until: Option<String>,
    /// What looks off about their tokens (`Flag::code`), for the admin to look into.
    pub flags: Vec<Flag>,
}

/// The admin view: everything, with names, live.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminView {
    pub protocol: u64,
    pub now: u64,
    pub today: String,
    pub people: Vec<AdminPerson>,
    /// Today so far, ranked the way the leaderboard ranks.
    pub today_ranking: Vec<Ranked>,
    /// The snapshot clients see masked, here with every name.
    pub leaderboard: Option<Snapshot>,
    /// The rules of fair play in force.
    pub rules: Rules,
    /// The theme and the visitor as the admin set them.
    pub scene: Scene,
    /// Every campaign, with what each person spent during it and was given.
    pub campaigns: Vec<Campaign>,
    /// What the admin did, newest first.
    pub log: Vec<LogEntry>,
}

/// What `office.json` holds.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileIn {
    schema_version: u32,
    #[serde(default)]
    people: BTreeMap<String, Person>,
    #[serde(default)]
    snapshot: Option<Snapshot>,
    /// Added after the first release; a file without it has no wallets yet.
    #[serde(default)]
    wallets: BTreeMap<String, Wallet>,
    /// Added with looks; a file without it has none.
    #[serde(default)]
    looks: BTreeMap<String, Look>,
    /// Added with arranging desks; a file without it has every desk in its standard places.
    #[serde(default)]
    arrangements: BTreeMap<String, Arrangement>,
    /// Added with seats; a file without it seats everyone listed in the order of their ids.
    #[serde(default)]
    seats: BTreeMap<String, u32>,
    /// Added with the office's things; a file without it has none.
    #[serde(default)]
    room_items: Vec<RoomItem>,
    #[serde(default)]
    next_room_item: u64,
    /// Added with the rules of fair play. A file without it is from before them: every token it
    /// credited counted, and the rules start at their defaults.
    #[serde(default)]
    rules: Option<Rules>,
    #[serde(default)]
    standings: BTreeMap<String, Standing>,
    #[serde(default)]
    admins: BTreeSet<String>,
    #[serde(default)]
    log: Vec<LogEntry>,
    /// Added with the theme and the visitor; a file without it has the defaults.
    #[serde(default)]
    scene: Scene,
    /// Added with gifts; a file without them has none under way and nobody's sends to count.
    #[serde(default)]
    gifts: Vec<Gift>,
    #[serde(default)]
    next_gift: u64,
    #[serde(default)]
    gift_sends: BTreeMap<String, Vec<u64>>,
    /// Added with the music box; a file without them has nothing playing.
    #[serde(default)]
    plays: Vec<Play>,
    #[serde(default)]
    next_play: u64,
    /// The admin's own list of songs; absent while the box has the compiled-in one.
    #[serde(default)]
    songs: Option<Vec<Song>>,
    /// Added with campaigns; a file without them has none.
    #[serde(default)]
    campaigns: Vec<Campaign>,
    #[serde(default)]
    next_campaign: u64,
    /// Added with foosball; a file without it has the default rules and no wins.
    #[serde(default)]
    foosball: Foosball,
    /// Added with writing on the whiteboard; a file without it has the default rules and no notes.
    #[serde(default)]
    boards: Boards,
    /// Added with the office's cats; a file without them has both bowls empty.
    #[serde(default)]
    bowls: Bowls,
    /// Added with the organization's settings; a file without it has none.
    #[serde(default)]
    organization: Organization,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOut<'a> {
    schema_version: u32,
    people: &'a BTreeMap<String, Person>,
    snapshot: &'a Option<Snapshot>,
    wallets: &'a BTreeMap<String, Wallet>,
    looks: &'a BTreeMap<String, Look>,
    arrangements: &'a BTreeMap<String, Arrangement>,
    seats: &'a BTreeMap<String, u32>,
    room_items: &'a Vec<RoomItem>,
    next_room_item: u64,
    rules: &'a Rules,
    standings: &'a BTreeMap<String, Standing>,
    admins: &'a BTreeSet<String>,
    log: &'a Vec<LogEntry>,
    scene: &'a Scene,
    gifts: &'a Vec<Gift>,
    next_gift: u64,
    gift_sends: &'a BTreeMap<String, Vec<u64>>,
    plays: &'a Vec<Play>,
    next_play: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    songs: Option<&'a Vec<Song>>,
    campaigns: &'a Vec<Campaign>,
    next_campaign: u64,
    foosball: &'a Foosball,
    boards: &'a Boards,
    bowls: &'a Bowls,
    organization: &'a Organization,
}

/// The whole state of the office.
#[derive(Debug, Default)]
pub struct State {
    pub(crate) people: BTreeMap<String, Person>,
    pub(crate) snapshot: Option<Snapshot>,
    /// Per person, kept when they leave.
    pub(crate) wallets: BTreeMap<String, Wallet>,
    /// Per person, the look they chose; kept when they leave.
    pub(crate) looks: BTreeMap<String, Look>,
    /// Per person, where they put the things on their desk; kept when they leave.
    pub(crate) arrangements: BTreeMap<String, Arrangement>,
    /// Per person, their seat in the room. Kept when they leave or are no longer listed, so they get
    /// it back when they return, unless someone listed sits there by then.
    pub(crate) seats: BTreeMap<String, u32>,
    /// The things bought for the office, in the order of their ids; kept when their owner leaves.
    pub(crate) room_items: Vec<RoomItem>,
    /// The id the next thing bought for the office gets.
    next_room_item: u64,
    /// The rules of fair play, as the admin page set them.
    pub(crate) rules: Rules,
    /// Per person, how the admin set them apart; only people the admin set apart are in it.
    pub(crate) standings: BTreeMap<String, Standing>,
    /// The office's admins, by person id: the only ones who may have an admin's own things.
    pub(crate) admins: BTreeSet<String>,
    /// What the admin did, oldest first, the newest [`moderation::MAX_LOG`] kept.
    pub(crate) log: Vec<LogEntry>,
    /// The theme and the visitor, as the admin's settings page set them.
    pub(crate) scene: Scene,
    /// The gifts not finished yet, in the order of their ids. Saved, so a gift under way is still
    /// brought, drunk and fetched after a restart.
    pub(crate) gifts: Vec<Gift>,
    /// The id the next gift gets.
    next_gift: u64,
    /// Per sender, when they sent each gift of the last [`GIFT_DAY_MS`]: what the limits count.
    pub(crate) gift_sends: BTreeMap<String, Vec<u64>>,
    /// The songs put on in the music box and not over yet, in the order they play. Saved, so a song
    /// paid for is still heard after a restart.
    pub(crate) plays: Vec<Play>,
    /// The id the next song put on gets.
    pub(crate) next_play: u64,
    /// The admin's own list of songs for the music box; `None` while it has the compiled-in one.
    pub(crate) songs: Option<Vec<Song>>,
    /// The campaigns the admin set up, in the order of their ids.
    pub(crate) campaigns: Vec<Campaign>,
    /// The id the next campaign gets.
    pub(crate) next_campaign: u64,
    /// The foosball table: what the admin set, the week's wins, and in memory only its matches.
    pub(crate) foosball: Foosball,
    /// What people wrote on the whiteboards, and what the admin set for them.
    pub(crate) boards: Boards,
    /// When the cats' bowls were filled last.
    pub(crate) bowls: Bowls,
    /// What the apps of the office start with, as the admin uploaded it, and its version.
    pub(crate) organization: Organization,
    pub(crate) organization_version: String,
    /// The server's calendar day as the last request gave it, `YYYY-MM-DD`; empty before the first.
    pub(crate) day: String,
    /// The snowmen of the New Year's room and what their limits count; in memory only, never saved.
    pub(crate) snow: Snow,
    /// Who walks about freely; in memory only, never saved.
    pub(crate) roaming: Roaming,
    /// What the shop sells; not saved, it comes with the build and `--price-percent`.
    pub(crate) catalog: Catalog,
    /// Counts changes, so the writer knows whether there is something to save.
    pub(crate) changes: u64,
}

impl State {
    /// Reads the bytes of `office.json`. The error says why they cannot be used.
    pub fn from_file(bytes: &[u8]) -> Result<State, String> {
        let file: FileIn = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if file.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "schemaVersion {} is not {SCHEMA_VERSION}, the one this server reads",
                file.schema_version
            ));
        }
        let mut room_items = file.room_items;
        room_items.sort_by_key(|thing| thing.id);
        room_items.dedup_by_key(|thing| thing.id);
        // Past every id in the file, also when the counter was edited by hand.
        let next_room_item = room_items
            .last()
            .map_or(1, |thing| thing.id.saturating_add(1))
            .max(file.next_room_item);
        let mut wallets = file.wallets;
        if file.rules.is_none() {
            // From before the rules: what a wallet was credited is what counted.
            for wallet in wallets.values_mut() {
                if wallet.counted.is_empty() {
                    wallet.counted.clone_from(&wallet.credited);
                }
            }
        }
        let mut log = file.log;
        if log.len() > moderation::MAX_LOG {
            log.drain(..log.len() - moderation::MAX_LOG);
        }
        let mut gifts = file.gifts;
        gifts.sort_by_key(|gift| gift.id);
        gifts.dedup_by_key(|gift| gift.id);
        // Past every id in the file, as for the office's things.
        let next_gift = gifts
            .last()
            .map_or(1, |gift| gift.id.saturating_add(1))
            .max(file.next_gift);
        let mut plays = file.plays;
        plays.sort_by_key(|play| play.id);
        plays.dedup_by_key(|play| play.id);
        let next_play = plays
            .last()
            .map_or(1, |play| play.id.saturating_add(1))
            .max(file.next_play);
        let campaigns = campaigns::checked(file.campaigns);
        let next_campaign = campaigns
            .last()
            .map_or(1, |campaign| campaign.id.saturating_add(1))
            .max(file.next_campaign);
        Ok(State {
            people: file.people,
            snapshot: file.snapshot,
            wallets,
            looks: file.looks,
            arrangements: file.arrangements,
            seats: file.seats,
            room_items,
            next_room_item,
            rules: file.rules.unwrap_or_default().checked(),
            standings: file.standings,
            admins: file.admins,
            log,
            scene: file.scene.checked(),
            gifts,
            next_gift,
            gift_sends: file.gift_sends,
            plays,
            next_play,
            songs: file.songs.map(songs::checked),
            campaigns,
            next_campaign,
            foosball: file.foosball.checked(),
            boards: file.boards.checked(),
            bowls: file.bowls,
            organization_version: file.organization.version(),
            organization: file.organization,
            day: String::new(),
            snow: Snow::default(),
            roaming: Roaming::default(),
            catalog: Catalog::default(),
            changes: 0,
        })
    }

    /// Sells from `catalog` from now on. Things already bought stay bought at what they cost.
    pub fn set_catalog(&mut self, catalog: Catalog) {
        self.catalog = catalog;
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn wallet(&self, user: &str) -> Option<&Wallet> {
        self.wallets.get(user)
    }

    /// The bytes of `office.json`.
    pub fn to_file(&self) -> Vec<u8> {
        let file = FileOut {
            schema_version: SCHEMA_VERSION,
            people: &self.people,
            snapshot: &self.snapshot,
            wallets: &self.wallets,
            looks: &self.looks,
            arrangements: &self.arrangements,
            seats: &self.seats,
            room_items: &self.room_items,
            next_room_item: self.next_room_item,
            rules: &self.rules,
            standings: &self.standings,
            admins: &self.admins,
            log: &self.log,
            scene: &self.scene,
            gifts: &self.gifts,
            next_gift: self.next_gift,
            gift_sends: &self.gift_sends,
            plays: &self.plays,
            next_play: self.next_play,
            songs: self.songs.as_ref(),
            campaigns: &self.campaigns,
            next_campaign: self.next_campaign,
            foosball: &self.foosball,
            boards: &self.boards,
            bowls: &self.bowls,
            organization: &self.organization,
        };
        let mut bytes = serde_json::to_vec_pretty(&file).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }

    /// Grows with every change; equal values mean nothing changed in between.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn people_count(&self) -> usize {
        self.people.len()
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// What the others see of someone's state: what they do, whether they are away or at their
    /// computer and what their calendar holds. `None` for someone who is not in the room. A presence
    /// that changes it is told to everyone at once.
    pub fn seen(&self, user: &str, now: u64) -> Option<(RoomState, bool, bool, Option<Busy>)> {
        let person = self.people.get(user)?;
        let state = person.current_state(now);
        (state != RoomState::Offline).then(|| {
            (
                state,
                person.away(now).is_some(),
                person.active(now),
                person.calendar(now).map(|(busy, _)| busy),
            )
        })
    }

    /// Takes in one presence: the person's name, the install's state and app, and the usage merged
    /// day by day with the larger of each field, so a repeat or a reordered request changes nothing.
    /// What the person's days of the last `CREDIT_DAYS` grew by goes into their wallet.
    pub fn presence(&mut self, presence: &Presence, now: u64, today: Date) -> Joined {
        self.changes += 1;
        let mut joined = Joined::Known;
        let person = self.people.entry(presence.user.clone()).or_insert_with(|| {
            joined = Joined::Person;
            Person {
                name: presence.name.clone(),
                first_seen: now,
                state: RoomState::Offline,
                since: now,
                installs: BTreeMap::new(),
            }
        });
        person.name.clone_from(&presence.name);
        let install = person
            .installs
            .entry(presence.install.clone())
            .or_insert_with(|| {
                if joined == Joined::Known {
                    joined = Joined::Install;
                }
                Install {
                    last_seen: now,
                    state: presence.state,
                    state_since: now,
                    app: None,
                    usage: BTreeMap::new(),
                    away_since: None,
                    calendar: None,
                    active: false,
                }
            });
        if install.state != presence.state {
            install.state = presence.state;
            install.state_since = now;
        }
        install.last_seen = now;
        install.app.clone_from(&presence.app);
        install.away_since = presence.away_seconds.map(|seconds| {
            steady(
                install.away_since,
                now.saturating_sub(seconds.saturating_mul(1000)),
            )
        });
        install.active = presence.active;
        install.calendar = presence.calendar.map(|calendar| {
            let kept = install
                .calendar
                .filter(|(busy, _)| *busy == calendar.busy)
                .map(|(_, until)| until);
            let until = now.saturating_add(calendar.ends_in_seconds.saturating_mul(1000));
            (calendar.busy, steady(kept, until))
        });
        let oldest = day_key(shift(today, -KEEP_DAYS));
        let newest = day_key(shift(today, AHEAD_DAYS));
        for (date, usage) in &presence.usage {
            let key = day_key(*date);
            if key < oldest || key > newest {
                continue;
            }
            let kept = install.usage.entry(key).or_default();
            kept.input = kept.input.max(usage.input);
            kept.output = kept.output.max(usage.output);
        }
        person.refresh(now);
        let first_credited = day_key(shift(today, -CREDIT_DAYS));
        let days: Vec<(String, u64)> = presence
            .usage
            .keys()
            .map(|date| day_key(*date))
            .filter(|key| *key >= first_credited && *key <= newest)
            .map(|key| {
                let tokens = person.tokens_between(&key, &key);
                (key, tokens)
            })
            .collect();
        self.day = day_key(today);
        if days.iter().any(|(_, tokens)| *tokens > 0) {
            // What grew counts unless a rule of fair play holds it back: the admin stopped this
            // person's tokens, struck the day out, asks for a newer app than this one, or the day
            // is at its ceiling. `credited` moves either way, so what was held back once never
            // comes in later.
            let held = self
                .standings
                .get(&presence.user)
                .is_some_and(|standing| standing.frozen)
                || !self.rules.takes_app(presence.app.as_deref());
            let cap = self.rules.daily_cap;
            let watched = day_key(shift(today, -1));
            let hour = 1u32 << ((now / 3_600_000) % 24);
            let wallet = self.wallets.entry(presence.user.clone()).or_default();
            for (key, tokens) in days {
                let credited = wallet.credited.entry(key.clone()).or_insert(0);
                if tokens <= *credited {
                    continue;
                }
                let grew = tokens - *credited;
                *credited = tokens;
                if key >= watched {
                    *wallet.hours.entry(key.clone()).or_insert(0) |= hour;
                }
                if held || wallet.voided.contains(&key) {
                    continue;
                }
                let counted = wallet.counted.entry(key).or_insert(0);
                let counts = match cap {
                    Some(cap) => grew.min(cap.saturating_sub(*counted)),
                    None => grew,
                };
                *counted = counted.saturating_add(counts);
                wallet.earned = wallet.earned.saturating_add(counts);
            }
        }
        self.take_seat(&presence.user, now);
        self.give_freebies(&presence.user);
        joined
    }

    /// Whether `user` is an admin of the office.
    pub fn is_admin(&self, user: &str) -> bool {
        self.admins.contains(user)
    }

    /// How the admin set `user` apart; the default for someone they left alone.
    pub fn standing(&self, user: &str) -> Standing {
        self.standings.get(user).cloned().unwrap_or_default()
    }

    /// `look` as `user` may wear it: an admin's own choices only on an admin.
    fn look_for(&self, user: &str, look: &Look) -> Look {
        if self.is_admin(user) {
            return look.clone();
        }
        look.iter()
            .filter(|(key, _)| !moderation::ADMIN_LOOK.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    /// Whether `item` is an admin's own thing that `user` may not have.
    fn out_of_reach(&self, user: &str, item: &str) -> bool {
        !self.is_admin(user)
            && self
                .catalog
                .item(split_color(item).0)
                .is_some_and(crate::catalog::Item::admin_only)
    }

    /// Gives `user` a seat: the one they had while no one else listed sits there, else the lowest
    /// seat no one listed holds. Nobody else's seat changes, so a newcomer never moves the room.
    fn take_seat(&mut self, user: &str, now: u64) {
        let held: BTreeSet<u32> = self
            .people
            .iter()
            .filter(|(id, person)| id.as_str() != user && is_listed(person, now))
            .filter_map(|(id, _)| self.seats.get(id).copied())
            .collect();
        if self
            .seats
            .get(user)
            .is_some_and(|seat| !held.contains(seat))
        {
            return;
        }
        self.give_seat(user, lowest_free(&held), now);
    }

    /// Makes sure everyone listed at `now` has a seat no other listed person has: after a file from
    /// before seats (everyone then sits in the order of their ids, as the room drew them before) or
    /// one edited by hand (of two people on one seat, the first by id keeps it).
    pub fn seat_everyone(&mut self, now: u64) {
        let mut held = BTreeSet::new();
        let mut waiting = Vec::new();
        for (id, person) in &self.people {
            if !is_listed(person, now) {
                continue;
            }
            match self.seats.get(id) {
                Some(seat) if held.insert(*seat) => {}
                _ => waiting.push(id.clone()),
            }
        }
        for id in waiting {
            let seat = lowest_free(&held);
            held.insert(seat);
            self.give_seat(&id, seat, now);
        }
    }

    /// Seats `user` at `seat`. Someone not listed who had it before has lost it for good.
    fn give_seat(&mut self, user: &str, seat: u32, now: u64) {
        let people = &self.people;
        self.seats.retain(|id, kept| {
            *kept != seat || people.get(id).is_some_and(|person| is_listed(person, now))
        });
        self.seats.insert(user.to_owned(), seat);
        self.changes += 1;
    }

    /// The seat of `user`, if they have one.
    pub fn seat_of(&self, user: &str) -> Option<u32> {
        self.seats.get(user).copied()
    }

    /// Whether `install` of `user` is known: it sent a presence and has not left.
    pub fn knows(&self, user: &str, install: &str) -> bool {
        self.people
            .get(user)
            .is_some_and(|person| person.installs.contains_key(install))
    }

    /// Buys an item for the caller's tokens and puts it on: a desk's thing on their desk, clothes on
    /// their figure. Without a slot it goes in its own, and an item owned already is refused. With a
    /// slot (its own, or for a desk's thing one of its copy slots) a desk's thing owned already is
    /// bought once more, as a copy; it goes in that slot, replacing what was there, and with a place
    /// stands there. The item may name one of its colors: it is then put on in it.
    pub fn buy(&mut self, buy: &Buy) -> Result<(), Refusal> {
        if !self.knows(&buy.user, &buy.install) {
            return Err(Refusal::UnknownInstall);
        }
        let (id, color) = split_color(&buy.item);
        let item = self.catalog.item(id).cloned().ok_or(Refusal::UnknownItem)?;
        let put_on = item.in_color(color).ok_or(Refusal::UnknownItem)?;
        if !item.area.equips() {
            return Err(Refusal::WrongArea);
        }
        let desk = item.area == Area::Desk;
        if buy.place.is_some() && !desk {
            return Err(Refusal::PlaceOffDesk);
        }
        let slot = match &buy.slot {
            Some(slot) => {
                self.fits(&item, slot)?;
                slot.clone()
            }
            None => item.slot.clone(),
        };
        if item.admin_only() && !self.is_admin(&buy.user) {
            return Err(Refusal::AdminOnly);
        }
        if item.only_given() {
            return Err(Refusal::NotForSale);
        }
        if buy.place.is_some() && !self.has_room_for_place(&buy.user, &slot) {
            return Err(Refusal::TooManyPlaces);
        }
        let (price, _) = self.price_of(&item);
        if price == 0 {
            // Free things need no tokens, so no wallet to take them from either.
            self.wallets.entry(buy.user.clone()).or_default();
        }
        let Some(wallet) = self.wallets.get_mut(&buy.user) else {
            return Err(Refusal::NotEnough);
        };
        let owned = wallet.owned.contains(&item.id);
        if owned {
            // A copy only of a desk's thing, and only for a slot the buyer named: an app from
            // before copies buys none by mistake.
            if !desk || buy.slot.is_none() {
                return Err(Refusal::Owned);
            }
            if wallet.copies.get(&item.id).copied().unwrap_or(0) >= MAX_COPIES {
                return Err(Refusal::TooManyCopies);
            }
        }
        if wallet.balance() < price {
            return Err(Refusal::NotEnough);
        }
        wallet.spent = wallet.spent.saturating_add(price);
        if owned {
            *wallet.copies.entry(item.id.clone()).or_insert(0) += 1;
        } else {
            wallet.owned.insert(item.id.clone());
        }
        self.catalog.make_room(&mut wallet.equipped, &item);
        wallet.equipped.insert(slot.clone(), put_on);
        if let Some(place) = buy.place {
            self.put_place(&buy.user, &slot, place);
        }
        self.changes += 1;
        self.note_spent(&buy.user, price);
        Ok(())
    }

    /// Puts an owned item on the caller's desk or figure, or takes a slot's item off. A desk's thing
    /// may stand in its own slot and its copy slots, in as many of them as the caller owns of it. One
    /// that comes in colors is put on in the color the item names, so the same slot again in another
    /// color changes its color.
    pub fn equip(&mut self, equip: &Equip) -> Result<(), Refusal> {
        if !self.knows(&equip.user, &equip.install) {
            return Err(Refusal::UnknownInstall);
        }
        if !self.catalog.has_equip_slot(&equip.slot) {
            return Err(Refusal::UnknownSlot);
        }
        let (base, copy) = split_slot(&equip.slot);
        let Some(id) = &equip.item else {
            let taken_off = self
                .wallets
                .get_mut(&equip.user)
                .is_some_and(|wallet| wallet.equipped.remove(&equip.slot).is_some());
            // A copy slot's place goes with its thing; the own slot's stays, for the next one.
            let forgot = copy.is_some() && self.forget_place(&equip.user, &equip.slot);
            if taken_off || forgot {
                self.changes += 1;
            }
            return Ok(());
        };
        let (id, color) = split_color(id);
        let item = self.catalog.item(id).ok_or(Refusal::UnknownItem)?;
        let put_on = item.in_color(color).ok_or(Refusal::UnknownItem)?;
        if !item.area.equips() {
            // A gift's slot (`drink`) may share a desk slot's name; nothing is ever put on in it.
            return Err(Refusal::UnknownSlot);
        }
        if item.slot != base {
            return Err(Refusal::WrongSlot);
        }
        if equip.place.is_some() && item.area != Area::Desk {
            return Err(Refusal::PlaceOffDesk);
        }
        if item.admin_only() && !self.is_admin(&equip.user) {
            return Err(Refusal::AdminOnly);
        }
        if equip.place.is_some() && !self.has_room_for_place(&equip.user, &equip.slot) {
            return Err(Refusal::TooManyPlaces);
        }
        let wallet = self
            .wallets
            .get_mut(&equip.user)
            .filter(|wallet| wallet.owned.contains(id))
            .ok_or(Refusal::NotOwned)?;
        // The other slots that hold it already, in any color: one more than the caller owns is one not theirs.
        let elsewhere = wallet
            .equipped
            .iter()
            .filter(|(slot, held)| split_color(held).0 == id && **slot != equip.slot)
            .count();
        if elsewhere >= wallet.count_of(id) as usize {
            return Err(Refusal::NotOwned);
        }
        let mut changed = false;
        if wallet.equipped.get(&equip.slot) != Some(&put_on) {
            self.catalog.make_room(&mut wallet.equipped, item);
            wallet.equipped.insert(equip.slot.clone(), put_on);
            changed = true;
        }
        if let Some(place) = equip.place {
            changed |= self.put_place(&equip.user, &equip.slot, place);
        }
        if changed {
            self.changes += 1;
        }
        Ok(())
    }

    /// Whether `slot` is one `item` may be put in: a desk's thing in its own slot or one of its copy
    /// slots, clothes in their own slot only.
    fn fits(&self, item: &Item, slot: &str) -> Result<(), Refusal> {
        if item.area == Area::Desk {
            if !self.catalog.has_slot(slot) {
                return Err(Refusal::UnknownSlot);
            }
            if split_slot(slot).0 != item.slot {
                return Err(Refusal::WrongSlot);
            }
        } else if slot != item.slot {
            return Err(Refusal::WrongSlot);
        }
        Ok(())
    }

    /// Whether `user`'s arrangement can take a place for `slot`: it names the slot already, or
    /// fewer slots than it may.
    fn has_room_for_place(&self, user: &str, slot: &str) -> bool {
        self.arrangements.get(user).is_none_or(|arrangement| {
            arrangement.contains_key(slot) || arrangement.len() < MAX_ARRANGEMENT_ENTRIES
        })
    }

    /// Stands the thing in `user`'s `slot` at `place` in their arrangement. Whether it moved.
    fn put_place(&mut self, user: &str, slot: &str, place: Place) -> bool {
        self.arrangements
            .entry(user.to_owned())
            .or_default()
            .insert(slot.to_owned(), place)
            != Some(place)
    }

    /// Forgets where `user` stood the thing in `slot`; an arrangement left empty is the standard desk.
    /// Whether there was a place to forget.
    pub(crate) fn forget_place(&mut self, user: &str, slot: &str) -> bool {
        let Some(arrangement) = self.arrangements.get_mut(user) else {
            return false;
        };
        let forgot = arrangement.remove(slot).is_some();
        if arrangement.is_empty() {
            self.arrangements.remove(user);
        }
        forgot
    }

    /// Keeps the caller's new look, or with an empty one forgets theirs.
    pub fn update_look(&mut self, update: &UpdateLook) -> Result<(), Refusal> {
        if !self.knows(&update.user, &update.install) {
            return Err(Refusal::UnknownInstall);
        }
        // An admin's own choices are kept only for an admin; from anyone else they are left out.
        let look = self.look_for(&update.user, &update.look);
        let changed = if look.is_empty() {
            self.looks.remove(&update.user).is_some()
        } else if self.looks.get(&update.user) == Some(&look) {
            false
        } else {
            self.looks.insert(update.user.clone(), look);
            true
        };
        if changed {
            self.changes += 1;
        }
        Ok(())
    }

    /// The look `caller` chose, empty when none. Someone who is no longer an admin has an admin's
    /// own choices left out, though they stay kept.
    pub fn look_of(&self, caller: &str) -> Look {
        self.looks
            .get(caller)
            .map(|look| self.look_for(caller, look))
            .unwrap_or_default()
    }

    /// Keeps where the caller put the things on their desk, or with an empty arrangement puts them back
    /// in their standard places. Every slot must be one of a desk the shop sells for, or a copy slot of
    /// one, never one of the clothes.
    pub fn arrange(&mut self, arrange: &Arrange) -> Result<(), Refusal> {
        if !self.knows(&arrange.user, &arrange.install) {
            return Err(Refusal::UnknownInstall);
        }
        if !arrange
            .arrangement
            .keys()
            .all(|slot| self.catalog.has_slot(slot))
        {
            return Err(Refusal::UnknownSlot);
        }
        let changed = if arrange.arrangement.is_empty() {
            self.arrangements.remove(&arrange.user).is_some()
        } else if self.arrangements.get(&arrange.user) == Some(&arrange.arrangement) {
            false
        } else {
            self.arrangements
                .insert(arrange.user.clone(), arrange.arrangement.clone());
            true
        };
        if changed {
            self.changes += 1;
        }
        Ok(())
    }

    /// Where `caller` put the things on their desk, empty when everything stands in its standard place.
    pub fn arrangement_of(&self, caller: &str) -> Arrangement {
        self.arrangements.get(caller).cloned().unwrap_or_default()
    }

    /// Buys a thing for the office with the caller's tokens and stands it at the place they chose.
    /// Returns its id.
    pub fn room_buy(&mut self, buy: &RoomBuy) -> Result<u64, Refusal> {
        if !self.knows(&buy.user, &buy.install) {
            return Err(Refusal::UnknownInstall);
        }
        let item = self
            .catalog
            .item(&buy.item)
            .cloned()
            .ok_or(Refusal::UnknownItem)?;
        if item.area != Area::Room {
            return Err(Refusal::WrongArea);
        }
        if item.admin_only() && !self.is_admin(&buy.user) {
            return Err(Refusal::AdminOnly);
        }
        if item.only_given() {
            return Err(Refusal::NotForSale);
        }
        let (price, _) = self.price_of(&item);
        if price == 0 {
            self.wallets.entry(buy.user.clone()).or_default();
        }
        if self.room_items.len() >= MAX_ROOM_ITEMS {
            return Err(Refusal::RoomFull);
        }
        let own = self
            .room_items
            .iter()
            .filter(|thing| thing.owner == buy.user)
            .count();
        if own >= MAX_ROOM_ITEMS_EACH {
            return Err(Refusal::TooMany);
        }
        let wallet = self
            .wallets
            .get_mut(&buy.user)
            .filter(|wallet| wallet.balance() >= price)
            .ok_or(Refusal::NotEnough)?;
        wallet.spent = wallet.spent.saturating_add(price);
        let id = self.next_room_item_id();
        self.room_items.push(RoomItem {
            id,
            item: item.id,
            owner: buy.user.clone(),
            place: Some(buy.place),
            off: false,
        });
        self.changes += 1;
        self.note_spent(&buy.user, price);
        Ok(id)
    }

    /// The id the next thing of the office gets, never given again.
    pub(crate) fn next_room_item_id(&mut self) -> u64 {
        let id = self.next_room_item.max(1);
        self.next_room_item = id.saturating_add(1);
        id
    }

    /// Moves a thing in the office, or puts it away. Anyone may move one that stands there unless the
    /// admin left that to its buyer, and nobody while someone else carries it; only its buyer puts it
    /// away ([`State::check_move`]).
    pub fn room_place(&mut self, place: &RoomPlace, now: u64) -> Result<(), Refusal> {
        if !self.knows(&place.user, &place.install) {
            return Err(Refusal::UnknownInstall);
        }
        self.check_move(&place.user, place.id, place.place.is_none(), now)?;
        let thing = self
            .room_items
            .iter_mut()
            .find(|thing| thing.id == place.id)
            .ok_or(Refusal::UnknownThing)?;
        if thing.place != place.place {
            thing.place = place.place;
            self.changes += 1;
        }
        Ok(())
    }

    /// The things in the office as `caller` sees them: every placed one, and their own put away. An
    /// admin's own thing of someone who is no longer an admin is left out, though it stays kept.
    pub fn room_items_for(&self, caller: &str) -> Vec<RoomItem> {
        self.room_items
            .iter()
            .filter(|thing| thing.place.is_some() || thing.owner == caller)
            .filter(|thing| !self.out_of_reach(&thing.owner, &thing.item))
            .cloned()
            .collect()
    }

    /// Sends a gift of the shop from the caller to `gift.to`, paid with the caller's tokens, and
    /// returns it. It starts now, or when the recipient's latest gift ends, so the gifts to one desk
    /// come one after another and never at once.
    pub fn gift(&mut self, gift: &SendGift, now: u64) -> Result<Gift, Refusal> {
        self.forget_old_gifts(now);
        if !self.knows(&gift.user, &gift.install) {
            return Err(Refusal::UnknownInstall);
        }
        if self.is_banned(&gift.user) {
            return Err(Refusal::Banned);
        }
        if self.is_muted(&gift.user) {
            return Err(Refusal::Muted);
        }
        if !self.scene.gifts {
            return Err(Refusal::GiftsOff);
        }
        let item = self
            .catalog
            .item(&gift.item)
            .cloned()
            .ok_or(Refusal::UnknownItem)?;
        if item.area != Area::Gift {
            return Err(Refusal::WrongArea);
        }
        if item.admin_only() && !self.is_admin(&gift.user) {
            return Err(Refusal::AdminOnly);
        }
        if !self.knows_person(&gift.to) {
            return Err(Refusal::UnknownPerson);
        }
        if gift.to == gift.user {
            return Err(Refusal::SelfGift);
        }
        if !self.at_desk(&gift.to, now) {
            return Err(Refusal::NotHere);
        }
        let theirs: Vec<&Gift> = self
            .gifts
            .iter()
            .filter(|kept| kept.to == gift.to && kept.unfinished(now))
            .collect();
        if theirs.iter().any(|kept| kept.from == gift.user) {
            return Err(Refusal::AlreadySent);
        }
        if theirs.len() >= GIFT_QUEUE {
            return Err(Refusal::DeskFull);
        }
        let start = theirs.iter().map(|kept| kept.end()).fold(now, u64::max);
        let sends = self
            .gift_sends
            .get(&gift.user)
            .map_or(&[][..], Vec::as_slice);
        let within = |window: u64| {
            sends
                .iter()
                .filter(|at| now.saturating_sub(**at) < window)
                .count()
        };
        if within(GIFT_RATE_WINDOW_MS) >= GIFT_RATE_COUNT {
            return Err(Refusal::TooFast);
        }
        if within(GIFT_DAY_MS) >= GIFTS_A_DAY {
            return Err(Refusal::GiftLimit);
        }
        let (price, _) = self.price_of(&item);
        if price == 0 {
            // A free gift needs no tokens, so no wallet to take them from either.
            self.wallets.entry(gift.user.clone()).or_default();
        }
        let wallet = self
            .wallets
            .get_mut(&gift.user)
            .filter(|wallet| wallet.balance() >= price)
            .ok_or(Refusal::NotEnough)?;
        wallet.spent = wallet.spent.saturating_add(price);
        // Half of what was paid goes to the one it is for at once, rounded down; a free gift brings
        // nothing and makes no wallet for them.
        let tokens = price / 2;
        if tokens > 0 {
            let theirs = self.wallets.entry(gift.to.clone()).or_default();
            theirs.received = theirs.received.saturating_add(tokens);
        }
        let id = self.next_gift.max(1);
        self.next_gift = id.saturating_add(1);
        let sent = Gift {
            id,
            item: item.id,
            from: gift.user.clone(),
            to: gift.to.clone(),
            start,
            lasts: item.lasts.unwrap_or_default(),
            tokens,
        };
        self.gifts.push(sent.clone());
        self.gift_sends
            .entry(gift.user.clone())
            .or_default()
            .push(now);
        self.changes += 1;
        self.note_spent(&gift.user, price);
        Ok(sent)
    }

    /// Every gift not finished at `now`, in the order of their ids.
    pub fn gifts_at(&self, now: u64) -> Vec<Gift> {
        let mut gifts: Vec<Gift> = self
            .gifts
            .iter()
            .filter(|gift| gift.unfinished(now))
            .cloned()
            .collect();
        gifts.sort_by_key(|gift| gift.id);
        gifts
    }

    /// Drops the gifts finished at `now` and the sends older than [`GIFT_DAY_MS`]: nothing shows or
    /// counts them any more, so the change count is left alone.
    pub fn forget_old_gifts(&mut self, now: u64) {
        self.gifts.retain(|gift| gift.unfinished(now));
        self.gift_sends.retain(|_, sent| {
            sent.retain(|at| now.saturating_sub(*at) < GIFT_DAY_MS);
            !sent.is_empty()
        });
    }

    /// Whether the office knows anything of `id`, as the admin page lists people: someone in it, or
    /// someone who left a wallet, a thing in the office or a standing behind.
    fn knows_person(&self, id: &str) -> bool {
        self.people.contains_key(id)
            || self.wallets.contains_key(id)
            || self.standings.contains_key(id)
            || self.admins.contains(id)
            || self.room_items.iter().any(|thing| thing.owner == id)
    }

    /// Whether `user` sits at their desk now, as the room draws their row: in the room (an install of
    /// theirs online, so not `offline`), not shut out, and not shown away from the desk, which the room
    /// does only for someone `idle`, not `active` and `away`. Someone whose agent is working sits at
    /// the desk whatever their computer says.
    fn at_desk(&self, user: &str, now: u64) -> bool {
        !self.is_banned(user)
            && self
                .people
                .get(user)
                .is_some_and(|person| match person.current_state(now) {
                    RoomState::Offline => false,
                    RoomState::Working => true,
                    RoomState::Idle => person.active(now) || person.away(now).is_none(),
                })
    }

    /// What `user` has put on, per slot, for everyone to see: an admin's own things only on an
    /// admin's. `area` narrows it to the desk's things or the clothes; `None` is both.
    fn equipped_of(&self, user: &str, area: Option<Area>) -> BTreeMap<String, String> {
        self.wallets
            .get(user)
            .map(|wallet| {
                wallet
                    .equipped
                    .iter()
                    .filter(|(_, item)| area.is_none_or(|area| self.catalog.area_of(item) == area))
                    .filter(|(_, item)| !self.out_of_reach(user, item))
                    .map(|(slot, item)| (slot.clone(), item.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What is on `user`'s desk for everyone to see.
    fn desk_of(&self, user: &str) -> BTreeMap<String, String> {
        self.equipped_of(user, Some(Area::Desk))
    }

    /// What `user`'s figure wears of the shop's clothes, for everyone to see.
    fn wear_of(&self, user: &str) -> BTreeMap<String, String> {
        self.equipped_of(user, Some(Area::Wear))
    }

    /// The shop as `caller` sees it.
    pub fn shop_for(&self, caller: &str) -> ShopView {
        let wallet = self.wallets.get(caller);
        let admin = self.is_admin(caller);
        // The app the caller's newest presence came from.
        let app = self.people.get(caller).and_then(|person| {
            person
                .installs
                .values()
                .max_by_key(|install| install.last_seen)
                .map(|install| install.app.as_deref())
        });
        ShopView {
            items: self
                .catalog
                .items_for(admin, |id| {
                    wallet.is_some_and(|wallet| wallet.owned.contains(id))
                })
                .into_iter()
                .map(|mut item| {
                    (item.price, item.was) = self.price_of(&item);
                    item
                })
                .collect(),
            wallet: wallet.map_or_else(WalletView::default, |wallet| WalletView {
                earned: wallet.earned_in_all(),
                spent: wallet.spent,
                balance: wallet.balance(),
                received: wallet.received,
            }),
            owned: wallet.map_or_else(Vec::new, |wallet| {
                wallet
                    .owned
                    .iter()
                    .filter(|item| !self.out_of_reach(caller, item))
                    .cloned()
                    .collect()
            }),
            // Every slot put on, the desk's and the clothes'.
            equipped: self.equipped_of(caller, None),
            copies: wallet.map_or_else(BTreeMap::new, |wallet| {
                wallet
                    .copies
                    .iter()
                    .filter(|(item, copies)| {
                        **copies > 0
                            && wallet.owned.contains(*item)
                            && !self.out_of_reach(caller, item)
                    })
                    .map(|(item, copies)| (item.clone(), *copies))
                    .collect()
            }),
            credit_days: CREDIT_DAYS,
            admin: admin.then_some(true),
            fair_play: FairPlay {
                daily_cap: self.rules.daily_cap,
                today: wallet.map_or(0, |wallet| wallet.counted_between(&self.day, &self.day)),
                frozen: self
                    .standings
                    .get(caller)
                    .is_some_and(|standing| standing.frozen)
                    .then_some(true),
                update_needed: app
                    .is_some_and(|app| !self.rules.takes_app(app))
                    .then_some(true),
                counts_unattended: self.rules.counts_unattended.then_some(true),
            },
            campaigns: self.campaigns_for(caller),
        }
    }

    /// Forgets one install's presence and totals, and the person with their last install. The
    /// leaderboard is made again for the same day, so a person who left is gone from it at once.
    pub fn leave(&mut self, user: &str, install: &str, now: u64) -> Left {
        let Some(person) = self.people.get_mut(user) else {
            return Left::Nothing;
        };
        if person.installs.remove(install).is_none() {
            return Left::Nothing;
        }
        let left = if person.installs.is_empty() {
            self.people.remove(user);
            Left::Person
        } else {
            person.refresh(now);
            Left::Install
        };
        self.roaming.forget(user);
        self.bowls.forget(user);
        self.changes += 1;
        self.remake_snapshot(now);
        left
    }

    /// Makes the leaderboard snapshot when there is none or it was made on another date, and drops
    /// usage days too old to keep. Returns whether a new one was made.
    pub fn ensure_snapshot(&mut self, today: Date, now: u64) -> bool {
        let key = day_key(today);
        if self.snapshot.as_ref().map(|s| s.made_for.as_str()) == Some(key.as_str()) {
            return false;
        }
        self.prune(today);
        self.snapshot = Some(self.compute_snapshot(today, now));
        self.changes += 1;
        true
    }

    /// Drops usage days, and the credit of days, older than `KEEP_DAYS` before today.
    pub fn prune(&mut self, today: Date) {
        let oldest = day_key(shift(today, -KEEP_DAYS));
        let mut changed = false;
        for install in self
            .people
            .values_mut()
            .flat_map(|p| p.installs.values_mut())
        {
            let before = install.usage.len();
            install.usage.retain(|key, _| *key >= oldest);
            changed |= install.usage.len() != before;
        }
        for wallet in self.wallets.values_mut() {
            let before = wallet.credited.len();
            wallet.credited.retain(|key, _| *key >= oldest);
            changed |= wallet.credited.len() != before;
            wallet.counted.retain(|key, _| *key >= oldest);
            wallet.hours.retain(|key, _| *key >= oldest);
            wallet.voided.retain(|key| *key >= oldest);
        }
        if changed {
            self.changes += 1;
        }
    }

    fn compute_snapshot(&self, today: Date, now: u64) -> Snapshot {
        let as_of = shift(today, -1);
        let to = day_key(as_of);
        let period = |days: i64| self.ranking(&day_key(shift(as_of, 1 - days)), &to);
        Snapshot {
            made_for: day_key(today),
            as_of: to.clone(),
            computed_at: now,
            periods: Periods {
                day: period(1),
                week: period(7),
                month: period(30),
            },
        }
    }

    /// Every person in the office with more than zero tokens that counted between `from` and `to`
    /// (both included), but for those the admin left out of the leaderboard.
    pub(crate) fn ranking(&self, from: &str, to: &str) -> Vec<Ranked> {
        rank(
            self.people
                .iter()
                .filter(|(id, _)| {
                    !self
                        .standings
                        .get(*id)
                        .is_some_and(|standing| standing.hidden)
                })
                .map(|(id, person)| {
                    let tokens = self
                        .wallets
                        .get(id)
                        .map_or(0, |wallet| wallet.counted_between(from, to));
                    (id.clone(), person.name.clone(), tokens)
                })
                .collect(),
        )
    }

    /// Makes the leaderboard again for the day it was made for: someone left, or the admin changed
    /// what counts.
    pub(crate) fn remake_snapshot(&mut self, now: u64) {
        let made_for = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| crate::protocol::parse_day(&snapshot.made_for));
        if let Some(made_for) = made_for {
            self.snapshot = Some(self.compute_snapshot(made_for, now));
            self.changes += 1;
        }
    }

    /// Brings every person's shown state up to `now`.
    fn refresh_all(&mut self, now: u64) {
        let mut changed = false;
        for person in self.people.values_mut() {
            changed |= person.refresh(now);
        }
        if changed {
            self.changes += 1;
        }
    }

    /// The answer to a presence of `caller`: the room with everyone's desk, the leaderboard masked
    /// for them and their shop.
    pub fn answer(&mut self, caller: &str, now: u64) -> PresenceAnswer {
        self.refresh_all(now);
        self.seat_everyone(now);
        let mut people: Vec<RoomRow> = self
            .people
            .iter()
            .filter(|(_, person)| is_listed(person, now))
            .map(|(id, person)| RoomRow {
                id: id.clone(),
                name: person.name.clone(),
                state: person.state,
                since: person.since,
                you: (id == caller).then_some(true),
                desk: Some(self.desk_of(id)).filter(|desk| !desk.is_empty()),
                wear: Some(self.wear_of(id)).filter(|wear| !wear.is_empty()),
                look: self
                    .looks
                    .get(id)
                    .map(|look| self.look_for(id, look))
                    .filter(|look| !look.is_empty()),
                arrangement: self.arrangements.get(id).cloned(),
                // `seat_everyone` above gave everyone listed a seat.
                seat: self.seats.get(id).copied().unwrap_or_default(),
                interaction: None,
                away: person.away(now).map(|since| AwayRow { since }),
                calendar: person
                    .calendar(now)
                    .map(|(busy, until)| CalendarRow { busy, until }),
                active: person.active(now).then_some(true),
                admin: self.is_admin(id).then_some(true),
            })
            .collect();
        people.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        PresenceAnswer {
            protocol: PROTOCOL,
            now,
            every: EVERY_SECONDS,
            people,
            leaderboard: self.leaderboard_for(caller),
            shop: self.shop_for(caller),
            look: self.look_of(caller),
            arrangement: self.arrangement_of(caller),
            room_items: self.room_items_for(caller),
            // Both follow the clock, which this file never reads: the server's route adds them.
            theme: None,
            visitor: None,
            gifts: self.scene.gifts.then(|| self.gifts_at(now)),
            music: self.music_for(caller, now),
            foosball: self.foosball_for(caller, now),
            // Only while the theme is the New Year's, which follows the clock too.
            snowmen: None,
            plow: None,
            board: self.board_for(caller, now),
            organization: self.organization_version.clone(),
            roam: self.roam_view(now),
            bowls: self.bowls.rows(),
        }
    }

    /// The snapshot as `caller` may see it. Other rows keep only their rank and tokens; this is the
    /// one place a client's leaderboard is made, so no other name can leave the server on this path.
    pub fn leaderboard_for(&self, caller: &str) -> Option<MaskedLeaderboard> {
        let snapshot = self.snapshot.as_ref()?;
        let mask = |rows: &[Ranked]| -> Vec<MaskedRow> {
            rows.iter()
                .map(|row| {
                    let you = row.id == caller;
                    MaskedRow {
                        rank: row.rank,
                        tokens: row.tokens,
                        you: you.then_some(true),
                        name: you.then(|| {
                            self.people
                                .get(caller)
                                .map_or_else(|| row.name.clone(), |person| person.name.clone())
                        }),
                    }
                })
                .collect()
        };
        Some(MaskedLeaderboard {
            as_of: snapshot.as_of.clone(),
            computed_at: snapshot.computed_at,
            periods: Periods {
                day: mask(&snapshot.periods.day),
                week: mask(&snapshot.periods.week),
                month: mask(&snapshot.periods.month),
            },
        })
    }

    /// Everything for the admin page, unmasked.
    pub fn admin_view(&mut self, now: u64, today: Date) -> AdminView {
        self.refresh_all(now);
        let key = day_key(today);
        self.day.clone_from(&key);
        let mut people: Vec<AdminPerson> = self
            .known_ids()
            .into_iter()
            .map(|id| self.admin_person(&id, now, &key))
            .collect();
        people.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        AdminView {
            protocol: PROTOCOL,
            now,
            today: key.clone(),
            people,
            today_ranking: self.ranking(&key, &key),
            leaderboard: self.snapshot.clone(),
            rules: self.rules.clone(),
            scene: self.scene.clone(),
            campaigns: self.campaigns.clone(),
            log: self.log.iter().rev().cloned().collect(),
        }
    }

    /// Everyone the office knows anything of: the people in it, and those who left a wallet, a thing
    /// in the office or a standing behind.
    pub(crate) fn known_ids(&self) -> BTreeSet<String> {
        self.people
            .keys()
            .chain(self.wallets.keys())
            .chain(self.standings.keys())
            .chain(self.admins.iter())
            .chain(self.room_items.iter().map(|thing| &thing.owner))
            .cloned()
            .collect()
    }

    /// One person as the admin sees them. `today` is the server's day, `YYYY-MM-DD`.
    pub(crate) fn admin_person(&self, id: &str, now: u64, today: &str) -> AdminPerson {
        let person = self.people.get(id);
        let wallet = self.wallets.get(id);
        let today_usage = person
            .into_iter()
            .flat_map(|person| person.installs.values())
            .filter_map(|install| install.usage.get(today))
            .fold(Usage::default(), |sum, usage| Usage {
                input: sum.input.saturating_add(usage.input),
                output: sum.output.saturating_add(usage.output),
            });
        AdminPerson {
            id: id.to_owned(),
            name: person.map_or_else(|| id.to_owned(), |person| person.name.clone()),
            state: person.map_or(RoomState::Offline, |person| person.state),
            since: person.map_or(0, |person| person.since),
            first_seen: person.map_or(0, |person| person.first_seen),
            last_seen: person.map_or(0, Person::last_seen),
            listed: person.is_some_and(|person| is_listed(person, now)),
            today_usage,
            installs: person
                .into_iter()
                .flat_map(|person| person.installs.iter())
                .map(|(install_id, install)| AdminInstall {
                    install: install_id.clone(),
                    state: install.state,
                    state_since: install.state_since,
                    last_seen: install.last_seen,
                    online: now.saturating_sub(install.last_seen) <= ONLINE_MS,
                    app: install.app.clone(),
                })
                .collect(),
            balance: wallet.map_or(0, Wallet::balance),
            spent: wallet.map_or(0, |wallet| wallet.spent),
            owned: wallet.map_or(0, Wallet::things)
                + self
                    .room_items
                    .iter()
                    .filter(|thing| thing.owner == id)
                    .count(),
            today_counted: wallet.map_or(0, |wallet| wallet.counted_between(today, today)),
            granted: wallet.map_or(0, |wallet| wallet.granted),
            taken: wallet.map_or(0, |wallet| wallet.taken),
            received: wallet.map_or(0, |wallet| wallet.received),
            standing: self.standing(id),
            admin: self.is_admin(id),
            left: person.is_none(),
            gone_until: self.gone_until(id),
            flags: self.flags(id, today),
        }
    }

    /// See [`AdminPerson::gone_until`]. A computer that leaves takes its totals with it while the
    /// wallet keeps what its days were credited, so a day credited more than the computers still
    /// here report had tokens of one that left. Nothing is kept for this beyond the wallet.
    fn gone_until(&self, id: &str) -> Option<String> {
        let person = self.people.get(id)?;
        let (gone, _) = self
            .wallets
            .get(id)?
            .credited
            .iter()
            .rev()
            .find(|(day, credited)| **credited > person.tokens_between(day, day))?;
        let here = person
            .installs
            .values()
            .flat_map(|install| &install.usage)
            .filter(|(_, usage)| usage.tokens() > 0)
            .map(|(day, _)| day)
            .max();
        here.is_none_or(|here| gone > here).then(|| gone.clone())
    }
}

/// Ranks `(id, name, tokens)`: only more than zero tokens, highest first, a tie sharing its rank and
/// the next rank skipping (1, 1, 3). Within a tie the order is by id, so it never moves by chance.
pub fn rank(rows: Vec<(String, String, u64)>) -> Vec<Ranked> {
    let mut rows: Vec<_> = rows
        .into_iter()
        .filter(|(_, _, tokens)| *tokens > 0)
        .collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let mut ranked: Vec<Ranked> = Vec::with_capacity(rows.len());
    for (index, (id, name, tokens)) in rows.into_iter().enumerate() {
        let rank = match ranked.last() {
            Some(previous) if previous.tokens == tokens => previous.rank,
            _ => u32::try_from(index + 1).unwrap_or(u32::MAX),
        };
        ranked.push(Ranked {
            rank,
            id,
            name,
            tokens,
        });
    }
    ranked
}

/// Whether clients list `person` at `now`: seen within `LISTED_MS`.
fn is_listed(person: &Person, now: u64) -> bool {
    now.saturating_sub(person.last_seen()) <= LISTED_MS
}

/// The lowest seat not in `held`.
fn lowest_free(held: &BTreeSet<u32>) -> u32 {
    (0..=u32::MAX)
        .find(|seat| !held.contains(seat))
        .unwrap_or(u32::MAX)
}

/// `date` moved by `days`, held at the calendar's ends rather than failing.
pub(crate) fn shift(date: Date, days: i64) -> Date {
    date.checked_add(Span::new().days(days))
        .unwrap_or(if days < 0 { Date::MIN } else { Date::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::parse_presence;
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;

    fn day(text: &str) -> Date {
        crate::protocol::parse_day(text).unwrap()
    }

    fn presence(
        user: &str,
        name: &str,
        install: &str,
        state: &str,
        usage: serde_json::Value,
    ) -> Presence {
        let body = json!({
            "protocol": 1, "user": user, "name": name, "install": install, "state": state,
            "app": "0.67.0", "usage": usage,
        });
        parse_presence(body.to_string().as_bytes()).unwrap()
    }

    fn row<'a>(answer: &'a PresenceAnswer, id: &str) -> Option<&'a RoomRow> {
        answer.people.iter().find(|row| row.id == id)
    }

    #[test]
    fn usage_merges_with_the_larger_of_each_field_and_repeats_change_nothing() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let first = presence(
            "a",
            "A",
            "i1",
            "working",
            json!({ "2026-12-08": { "input": 10, "output": 5 } }),
        );
        state.presence(&first, T0, today);
        let second = presence(
            "a",
            "A",
            "i1",
            "working",
            json!({ "2026-12-08": { "input": 8, "output": 7 } }),
        );
        state.presence(&second, T0 + 1, today);
        let merged = state.people["a"].installs["i1"].usage["2026-12-08"];
        assert_eq!(
            merged,
            Usage {
                input: 10,
                output: 7
            }
        );
        for _ in 0..3 {
            state.presence(&second, T0 + 2, today);
            state.presence(&first, T0 + 3, today);
        }
        assert_eq!(state.people["a"].installs["i1"].usage["2026-12-08"], merged);
    }

    #[test]
    fn usage_too_old_or_too_far_ahead_is_not_kept() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let p = presence(
            "a",
            "A",
            "i1",
            "idle",
            json!({
                "2026-10-06": { "input": 1, "output": 0 },
                "2026-10-07": { "input": 1, "output": 0 },
                "2026-12-09": { "input": 1, "output": 0 },
                "2026-12-10": { "input": 1, "output": 0 },
            }),
        );
        state.presence(&p, T0, today);
        let kept: Vec<&String> = state.people["a"].installs["i1"].usage.keys().collect();
        assert_eq!(kept, ["2026-10-07", "2026-12-09"]);
        state.prune(day("2026-12-09"));
        let kept: Vec<&String> = state.people["a"].installs["i1"].usage.keys().collect();
        assert_eq!(kept, ["2026-12-09"]);
    }

    #[test]
    fn a_person_is_online_for_45_seconds_after_their_last_presence() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("a", "A", "i1", "working", json!({})), T0, today);
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);
        let answer = state.answer("b", T0 + ONLINE_MS);
        assert_eq!(row(&answer, "a").unwrap().state, RoomState::Working);
        assert_eq!(row(&answer, "a").unwrap().since, T0);
        let answer = state.answer("b", T0 + ONLINE_MS + 1);
        let a = row(&answer, "a").unwrap();
        assert_eq!((a.state, a.since), (RoomState::Offline, T0));
    }

    #[test]
    fn working_wins_across_installs_and_since_follows_the_state() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("a", "A", "laptop", "idle", json!({})), T0, today);
        let answer = state.answer("a", T0);
        assert_eq!(row(&answer, "a").unwrap().state, RoomState::Idle);
        state.presence(
            &presence("a", "A", "desktop", "working", json!({})),
            T0 + 1_000,
            today,
        );
        state.presence(
            &presence("a", "A", "laptop", "idle", json!({})),
            T0 + 2_000,
            today,
        );
        let answer = state.answer("a", T0 + 2_000);
        let a = row(&answer, "a").unwrap();
        assert_eq!((a.state, a.since), (RoomState::Working, T0 + 1_000));
        // The laptop keeps reporting idle; the desktop falls silent and leaves the room.
        let later = T0 + 1_000 + ONLINE_MS + 1;
        state.presence(
            &presence("a", "A", "laptop", "idle", json!({})),
            later,
            today,
        );
        let answer = state.answer("a", later);
        let a = row(&answer, "a").unwrap();
        assert_eq!((a.state, a.since), (RoomState::Idle, later));
        // Both silent: offline since the newest presence.
        let answer = state.answer("a", later + ONLINE_MS + 1);
        let a = row(&answer, "a").unwrap();
        assert_eq!((a.state, a.since), (RoomState::Offline, later));
    }

    fn with(mut body: serde_json::Value, extra: serde_json::Value) -> Presence {
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        parse_presence(body.to_string().as_bytes()).unwrap()
    }

    fn plain(user: &str, install: &str, state: &str) -> serde_json::Value {
        json!({
            "protocol": 1, "user": user, "name": user.to_uppercase(), "install": install,
            "state": state, "app": "0.81.0",
        })
    }

    #[test]
    fn away_holds_while_every_computer_in_the_room_says_so() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let laptop = plain("a", "laptop", "idle");
        let desktop = plain("a", "desktop", "idle");
        state.presence(
            &with(laptop.clone(), json!({ "awaySeconds": 300 })),
            T0,
            today,
        );
        let answer = state.answer("a", T0);
        assert_eq!(
            row(&answer, "a").unwrap().away,
            Some(AwayRow {
                since: T0 - 300_000
            })
        );
        // Another computer of theirs is in use: not away.
        state.presence(&with(desktop.clone(), json!({})), T0 + 1_000, today);
        assert_eq!(row(&state.answer("a", T0 + 1_000), "a").unwrap().away, None);
        // Both idle: away since the later of the two moments they were last used.
        state.presence(
            &with(desktop.clone(), json!({ "awaySeconds": 120 })),
            T0 + 2_000,
            today,
        );
        assert_eq!(
            row(&state.answer("a", T0 + 2_000), "a").unwrap().away,
            Some(AwayRow {
                since: T0 + 2_000 - 120_000
            })
        );
        // The desktop leaves the room; the laptop alone decides.
        let later = T0 + 2_000 + ONLINE_MS + 1;
        state.presence(
            &with(laptop.clone(), json!({ "awaySeconds": 600 })),
            later,
            today,
        );
        let away = row(&state.answer("a", later), "a").unwrap().away.unwrap();
        assert_eq!(away.since, later - 600_000);
        // The next presence measures a few seconds off; the moment shown stays.
        state.presence(
            &with(laptop.clone(), json!({ "awaySeconds": 618 })),
            later + 15_000,
            today,
        );
        assert_eq!(
            row(&state.answer("a", later + 15_000), "a").unwrap().away,
            Some(away)
        );
        // Back at the computer: the presence carries no away.
        state.presence(&with(laptop, json!({})), later + 30_000, today);
        assert_eq!(
            row(&state.answer("a", later + 30_000), "a").unwrap().away,
            None
        );
        // A person who left the room is not away, just gone.
        let gone = later + 30_000 + ONLINE_MS + 1;
        assert_eq!(row(&state.answer("a", gone), "a").unwrap().away, None);
    }

    #[test]
    fn a_calendar_shows_until_it_ends_and_out_of_office_wins() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let meeting = json!({ "calendar": { "busy": "meeting", "endsInSeconds": 1800 } });
        state.presence(
            &with(plain("a", "laptop", "idle"), meeting.clone()),
            T0,
            today,
        );
        let shown = row(&state.answer("a", T0), "a").unwrap().calendar;
        assert_eq!(
            shown,
            Some(CalendarRow {
                busy: Busy::Meeting,
                until: T0 + 1_800_000
            })
        );
        // Measured again a few seconds off: the end shown stays.
        let again = json!({ "calendar": { "busy": "meeting", "endsInSeconds": 1790 } });
        state.presence(
            &with(plain("a", "laptop", "idle"), again),
            T0 + 15_000,
            today,
        );
        assert_eq!(
            row(&state.answer("a", T0 + 15_000), "a").unwrap().calendar,
            shown
        );
        // Out of office on the other computer wins over the meeting.
        let away = json!({ "calendar": { "busy": "outOfOffice", "endsInSeconds": 600 } });
        state.presence(
            &with(plain("a", "desktop", "idle"), away),
            T0 + 20_000,
            today,
        );
        assert_eq!(
            row(&state.answer("a", T0 + 20_000), "a")
                .unwrap()
                .calendar
                .unwrap()
                .busy,
            Busy::OutOfOffice
        );
        // Past its end the meeting is not shown, even before the next presence.
        let mut alone = State::default();
        alone.presence(&with(plain("b", "i", "idle"), meeting), T0, today);
        assert_eq!(
            row(&alone.answer("b", T0 + 1_800_000), "b")
                .unwrap()
                .calendar,
            None
        );
        // A person working in a meeting is still working; the room decides what it shows.
        let mut busy = State::default();
        let call = json!({ "calendar": { "busy": "meeting", "endsInSeconds": 60 } });
        busy.presence(&with(plain("c", "i", "working"), call), T0, today);
        let c = busy.answer("c", T0);
        let c = row(&c, "c").unwrap();
        assert_eq!(c.state, RoomState::Working);
        assert!(c.calendar.is_some());
    }

    #[test]
    fn away_and_the_calendar_are_never_written_to_the_file() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let extra = json!({
            "awaySeconds": 300,
            "calendar": { "busy": "meeting", "endsInSeconds": 1800 },
        });
        state.presence(&with(plain("a", "i", "idle"), extra), T0, today);
        state.presence(
            &with(plain("a", "j", "idle"), json!({ "active": true })),
            T0,
            today,
        );
        let text = String::from_utf8(state.to_file()).unwrap();
        assert!(!text.contains("away"), "{text}");
        assert!(!text.contains("calendar"), "{text}");
        assert!(!text.contains("\"active\""), "{text}");
        let read = State::from_file(text.as_bytes()).unwrap();
        let install = &read.people["a"].installs["i"];
        assert_eq!((install.away_since, install.calendar), (None, None));
        assert!(!read.people["a"].installs["j"].active);
    }

    #[test]
    fn at_the_computer_while_one_computer_in_the_room_says_so() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let laptop = plain("a", "laptop", "idle");
        let desktop = plain("a", "desktop", "idle");
        state.presence(&with(laptop.clone(), json!({ "active": true })), T0, today);
        state.presence(
            &with(desktop.clone(), json!({ "awaySeconds": 900 })),
            T0,
            today,
        );
        let a = row(&state.answer("a", T0), "a").unwrap().clone();
        assert_eq!((a.active, a.away), (Some(true), None));
        // The laptop goes quiet: the desktop alone is in the room, and it is away.
        let later = T0 + ONLINE_MS + 1_000;
        state.presence(
            &with(desktop.clone(), json!({ "awaySeconds": 960 })),
            later,
            today,
        );
        let a = row(&state.answer("a", later), "a").unwrap().clone();
        assert_eq!(a.active, None);
        assert!(a.away.is_some());
        // A presence without it means not at the computer.
        state.presence(
            &with(laptop.clone(), json!({ "active": true })),
            later,
            today,
        );
        assert_eq!(
            row(&state.answer("a", later), "a").unwrap().active,
            Some(true)
        );
        state.presence(&with(laptop, json!({})), later + 15_000, today);
        assert_eq!(
            row(&state.answer("a", later + 15_000), "a").unwrap().active,
            None
        );
    }

    #[test]
    fn people_are_sorted_by_name_then_id_and_the_caller_is_marked() {
        let today = day("2026-12-08");
        let mut state = State::default();
        for (id, name) in [("c", "zeynep"), ("b", "Ali"), ("a", "ali"), ("d", "Burak")] {
            state.presence(&presence(id, name, "i", "idle", json!({})), T0, today);
        }
        let answer = state.answer("d", T0);
        let ids: Vec<&str> = answer.people.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "d", "c"]);
        let marked: Vec<&str> = answer
            .people
            .iter()
            .filter(|r| r.you == Some(true))
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(marked, ["d"]);
        assert_eq!(answer.every, 15);
        assert_eq!(answer.protocol, 1);
    }

    fn seats(answer: &PresenceAnswer) -> Vec<(&str, u32)> {
        let mut seats: Vec<(&str, u32)> = answer
            .people
            .iter()
            .map(|r| (r.id.as_str(), r.seat))
            .collect();
        seats.sort_unstable();
        seats
    }

    #[test]
    fn a_newcomer_takes_the_lowest_free_seat_and_nobody_moves() {
        let today = day("2026-12-08");
        let mut state = State::default();
        for id in ["m", "c", "x"] {
            state.presence(&presence(id, id, "i", "idle", json!({})), T0, today);
        }
        assert_eq!(
            seats(&state.answer("m", T0)),
            [("c", 1), ("m", 0), ("x", 2)]
        );
        // Sorted by id or by name the newcomer would come first; their seat is the next one.
        state.presence(&presence("a", "a", "i", "idle", json!({})), T0 + 1, today);
        assert_eq!(
            seats(&state.answer("a", T0 + 1)),
            [("a", 3), ("c", 1), ("m", 0), ("x", 2)]
        );
        // Every presence after that keeps them where they sit.
        for (n, id) in ["x", "a", "m", "c"].into_iter().enumerate() {
            state.presence(
                &presence(id, id, "i", "working", json!({})),
                T0 + 2 + n as u64,
                today,
            );
        }
        assert_eq!(
            seats(&state.answer("c", T0 + 10)),
            [("a", 3), ("c", 1), ("m", 0), ("x", 2)]
        );
    }

    #[test]
    fn a_seat_left_empty_is_kept_for_its_owner_until_someone_new_needs_it() {
        let today = day("2026-12-08");
        let mut state = State::default();
        for id in ["a", "b", "c"] {
            state.presence(&presence(id, id, "i", "idle", json!({})), T0, today);
        }
        // b turns the office off and on again: back in their own seat, the hole kept meanwhile.
        state.leave("b", "i", T0 + 1);
        assert_eq!(seats(&state.answer("a", T0 + 1)), [("a", 0), ("c", 2)]);
        state.presence(&presence("b", "b", "i", "idle", json!({})), T0 + 2, today);
        assert_eq!(
            seats(&state.answer("a", T0 + 2)),
            [("a", 0), ("b", 1), ("c", 2)]
        );
        // b leaves again and d arrives meanwhile: d takes the empty seat, b gets the next one.
        state.leave("b", "i", T0 + 3);
        state.presence(&presence("d", "d", "i", "idle", json!({})), T0 + 4, today);
        state.presence(&presence("b", "b", "i", "idle", json!({})), T0 + 5, today);
        assert_eq!(
            seats(&state.answer("a", T0 + 5)),
            [("a", 0), ("b", 3), ("c", 2), ("d", 1)]
        );
    }

    #[test]
    fn the_seat_of_someone_no_longer_listed_goes_to_the_next_newcomer() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("old", "Old", "i", "idle", json!({})), T0, today);
        state.presence(&presence("me", "Me", "i", "idle", json!({})), T0, today);
        assert_eq!(state.seat_of("old"), Some(0));
        let later = T0 + LISTED_MS + 1;
        state.presence(&presence("me", "Me", "i", "idle", json!({})), later, today);
        state.presence(
            &presence("new", "New", "i", "idle", json!({})),
            later,
            today,
        );
        assert_eq!(seats(&state.answer("me", later)), [("me", 1), ("new", 0)]);
        // The seat is no longer theirs; coming back they sit at the lowest free one.
        assert_eq!(state.seat_of("old"), None);
        state.presence(
            &presence("old", "Old", "i", "idle", json!({})),
            later + 1,
            today,
        );
        assert_eq!(
            seats(&state.answer("me", later + 1)),
            [("me", 1), ("new", 0), ("old", 2)]
        );
    }

    #[test]
    fn seats_are_saved_and_a_file_without_them_seats_everyone_by_id() {
        let today = day("2026-12-08");
        let mut state = State::default();
        for id in ["b", "a"] {
            state.presence(&presence(id, id, "i", "idle", json!({})), T0, today);
        }
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(text["seats"], json!({ "b": 0, "a": 1 }));
        let read = State::from_file(&bytes).unwrap();
        assert_eq!(read.seats, state.seats);

        // A file of an older server: everyone listed is seated as the room drew them, by id.
        let mut people = text["people"].clone();
        people["c"] = people["a"].clone();
        let old = json!({ "schemaVersion": 1, "people": people });
        let mut old = State::from_file(old.to_string().as_bytes()).unwrap();
        assert!(old.seats.is_empty());
        let changes = old.changes();
        old.seat_everyone(T0);
        assert!(old.changes() > changes);
        assert_eq!(seats(&old.answer("a", T0)), [("a", 0), ("b", 1), ("c", 2)]);

        // One edited by hand with two people on one seat: the first by id keeps it.
        let twice =
            json!({ "schemaVersion": 1, "people": text["people"], "seats": { "a": 0, "b": 0 } });
        let mut twice = State::from_file(twice.to_string().as_bytes()).unwrap();
        assert_eq!(seats(&twice.answer("a", T0)), [("a", 0), ("b", 1)]);
    }

    #[test]
    fn a_person_not_seen_for_30_days_is_left_out_but_kept() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("old", "Old", "i", "idle", json!({})), T0, today);
        state.presence(
            &presence("me", "Me", "i", "idle", json!({})),
            T0 + LISTED_MS,
            today,
        );
        assert!(row(&state.answer("me", T0 + LISTED_MS), "old").is_some());
        let later = T0 + LISTED_MS + 1;
        state.presence(&presence("me", "Me", "i", "idle", json!({})), later, today);
        assert!(row(&state.answer("me", later), "old").is_none());
        let admin = state.admin_view(later, today);
        let old = admin.people.iter().find(|p| p.id == "old").unwrap();
        assert!(!old.listed);
    }

    #[test]
    fn a_computer_that_left_after_the_others_were_last_here_is_told_to_the_admin() {
        const DAY: u64 = 86_400_000;
        let on = |state: &mut State, install: &str, date: &str, days: serde_json::Value, now| {
            state.presence(&presence("a", "A", install, "idle", days), now, day(date));
        };
        let gone = |state: &State| state.admin_person("a", T0, "2026-12-24").gone_until;
        let tokens = || json!({ "input": 100, "output": 5 });
        let mut state = State::default();
        on(
            &mut state,
            "old",
            "2026-12-11",
            json!({ "2026-12-11": tokens() }),
            T0,
        );
        // The new computer reports a day the old one did too, and days of its own.
        let new = json!({ "2026-12-11": tokens(), "2026-12-21": tokens(), "2026-12-22": tokens() });
        on(&mut state, "new", "2026-12-22", new.clone(), T0 + 11 * DAY);
        assert_eq!(gone(&state), None, "both computers are here");

        assert_eq!(state.leave("a", "new", T0 + 11 * DAY), Left::Install);
        let person = state.admin_person("a", T0 + 12 * DAY, "2026-12-23");
        assert_eq!(person.last_seen, T0, "only the old computer is left");
        assert_eq!(person.gone_until.as_deref(), Some("2026-12-22"));

        // It comes back with the same days: nothing is missing, and nothing is credited twice.
        let earned = state.wallets["a"].earned;
        on(&mut state, "new", "2026-12-23", new, T0 + 12 * DAY);
        assert_eq!(gone(&state), None);
        assert_eq!(state.wallets["a"].earned, earned);

        // The other way round: the old one leaves while the new one is in use.
        assert_eq!(state.leave("a", "old", T0 + 12 * DAY), Left::Install);
        assert_eq!(
            gone(&state),
            None,
            "the computer still here is the newer one"
        );
    }

    #[test]
    fn leave_forgets_an_install_and_the_person_with_their_last_one() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = json!({ "2026-12-07": { "input": 100, "output": 0 } });
        state.presence(
            &presence("a", "A", "one", "working", usage.clone()),
            T0,
            today,
        );
        state.presence(&presence("a", "A", "two", "idle", usage), T0, today);
        state.ensure_snapshot(today, T0);
        assert_eq!(state.snapshot().unwrap().periods.day[0].tokens, 200);

        assert_eq!(state.leave("a", "nope", T0), Left::Nothing);
        assert_eq!(state.leave("nobody", "one", T0), Left::Nothing);
        assert_eq!(state.leave("a", "one", T0), Left::Install);
        assert_eq!(state.people["a"].installs.len(), 1);
        assert_eq!(
            row(&state.answer("a", T0), "a").unwrap().state,
            RoomState::Idle
        );
        // What counted stays counted: the leaderboard ranks by the wallet's days, not by what the
        // installs still in the room report.
        assert_eq!(state.snapshot().unwrap().periods.day[0].tokens, 200);

        assert_eq!(state.leave("a", "two", T0), Left::Person);
        assert!(state.people.is_empty());
        let snapshot = state.snapshot().unwrap();
        assert!(snapshot.periods.day.is_empty() && snapshot.periods.month.is_empty());
        assert_eq!(snapshot.made_for, "2026-12-08");
    }

    #[test]
    fn ties_share_a_rank_and_the_next_rank_skips() {
        let ranked = rank(vec![
            ("c".into(), "C".into(), 50),
            ("b".into(), "B".into(), 100),
            ("z".into(), "Z".into(), 0),
            ("a".into(), "A".into(), 100),
            ("d".into(), "D".into(), 50),
            ("e".into(), "E".into(), 10),
        ]);
        let got: Vec<(u32, &str, u64)> = ranked
            .iter()
            .map(|r| (r.rank, r.id.as_str(), r.tokens))
            .collect();
        assert_eq!(
            got,
            [
                (1, "a", 100),
                (1, "b", 100),
                (3, "c", 50),
                (3, "d", 50),
                (5, "e", 10)
            ]
        );
    }

    #[test]
    fn a_caller_sees_only_their_own_name_on_the_leaderboard() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let yesterday = |n: u64| json!({ "2026-12-07": { "input": n, "output": 1 } });
        state.presence(
            &presence("ayilmaz", "Ayşe Yılmaz", "i", "idle", yesterday(900)),
            T0,
            today,
        );
        state.presence(
            &presence("mdemir", "Mehmet Demir", "i", "idle", yesterday(500)),
            T0,
            today,
        );
        state.presence(
            &presence("bkader", "Birkan Kader", "i", "working", yesterday(450)),
            T0,
            today,
        );
        state.ensure_snapshot(today, T0);

        let answer = state.answer("bkader", T0);
        let board = answer.leaderboard.as_ref().unwrap();
        assert_eq!(board.as_of, "2026-12-07");
        let day_rows = &board.periods.day;
        assert_eq!(day_rows.len(), 3);
        assert_eq!(
            day_rows[0],
            MaskedRow {
                rank: 1,
                tokens: 901,
                you: None,
                name: None
            }
        );
        assert_eq!(
            day_rows[2],
            MaskedRow {
                rank: 3,
                tokens: 451,
                you: Some(true),
                name: Some("Birkan Kader".into())
            }
        );
        let text = serde_json::to_string(board).unwrap();
        for hidden in ["Ayşe", "Yılmaz", "ayilmaz", "Mehmet", "mdemir"] {
            assert!(!text.contains(hidden), "{hidden} leaked: {text}");
        }
        assert!(text.contains("Birkan Kader"));
        let row = serde_json::to_value(&day_rows[0]).unwrap();
        assert_eq!(row, json!({ "rank": 1, "tokens": 901 }));
    }

    #[test]
    fn the_periods_end_yesterday_and_cover_one_seven_and_thirty_days() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let p = |id: &str, date: &str| {
            presence(
                id,
                id,
                "i",
                "idle",
                json!({ date: { "input": 1, "output": 0 } }),
            )
        };
        state.presence(&p("today", "2026-12-08"), T0, today);
        state.presence(&p("asof", "2026-12-07"), T0, today);
        state.presence(&p("weekstart", "2026-12-01"), T0, today);
        state.presence(&p("beforeweek", "2026-11-30"), T0, today);
        state.presence(&p("monthstart", "2026-11-08"), T0, today);
        state.presence(&p("beforemonth", "2026-11-07"), T0, today);
        state.ensure_snapshot(today, T0);
        let snapshot = state.snapshot().unwrap();
        let ids = |rows: &[Ranked]| -> Vec<String> {
            let mut ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
            ids.sort();
            ids
        };
        assert_eq!(snapshot.as_of, "2026-12-07");
        assert_eq!(snapshot.made_for, "2026-12-08");
        assert_eq!(ids(&snapshot.periods.day), ["asof"]);
        assert_eq!(ids(&snapshot.periods.week), ["asof", "weekstart"]);
        assert_eq!(
            ids(&snapshot.periods.month),
            ["asof", "beforeweek", "monthstart", "weekstart"]
        );
        let admin = state.admin_view(T0, today);
        assert_eq!(admin.today_ranking.len(), 1);
        assert_eq!(admin.today_ranking[0].id, "today");
    }

    #[test]
    fn the_snapshot_is_made_again_only_when_the_date_changes() {
        let today = day("2026-12-08");
        let mut state = State::default();
        assert!(state.answer("x", T0).leaderboard.is_none());
        assert!(state.ensure_snapshot(today, T0));
        let board = state.leaderboard_for("x").unwrap();
        assert!(board.periods.day.is_empty());
        let usage = json!({ "2026-12-08": { "input": 7, "output": 3 } });
        state.presence(&presence("a", "A", "i", "working", usage), T0 + 10, today);
        assert!(!state.ensure_snapshot(today, T0 + 20));
        assert!(state.snapshot().unwrap().periods.day.is_empty());
        let tomorrow = day("2026-12-09");
        assert!(state.ensure_snapshot(tomorrow, T0 + 30));
        let snapshot = state.snapshot().unwrap();
        assert_eq!(
            (snapshot.as_of.as_str(), snapshot.computed_at),
            ("2026-12-08", T0 + 30)
        );
        assert_eq!(snapshot.periods.day[0].tokens, 10);
        assert!(!state.ensure_snapshot(tomorrow, T0 + 40));
    }

    #[test]
    fn the_file_round_trips_and_a_wrong_schema_is_refused() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = json!({ "2026-12-07": { "input": 3, "output": 4 } });
        state.presence(&presence("a", "Ayşe", "i", "working", usage), T0, today);
        state.ensure_snapshot(today, T0);
        let bytes = state.to_file();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"schemaVersion\": 1"));
        let read = State::from_file(&bytes).unwrap();
        assert_eq!(read.people, state.people);
        assert_eq!(read.snapshot, state.snapshot);

        assert!(State::from_file(b"{").is_err());
        assert!(State::from_file(br#"{"people":{}}"#).is_err());
        let newer = State::from_file(br#"{"schemaVersion":2,"people":{}}"#).unwrap_err();
        assert!(newer.contains("schemaVersion 2"));
        assert!(State::from_file(br#"{"schemaVersion":1}"#)
            .unwrap()
            .people
            .is_empty());
    }

    #[test]
    fn changes_are_counted_for_the_writer() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let start = state.changes();
        state.presence(&presence("a", "A", "i", "idle", json!({})), T0, today);
        let after_presence = state.changes();
        assert!(after_presence > start);
        state.answer("a", T0);
        assert_eq!(state.changes(), after_presence);
        state.answer("a", T0 + ONLINE_MS + 1);
        assert!(state.changes() > after_presence);
    }

    fn buy(user: &str, install: &str, item: &str) -> Buy {
        Buy {
            user: user.into(),
            install: install.into(),
            item: item.into(),
            slot: None,
            place: None,
        }
    }

    /// A buy for `slot`, standing at `place` when one is given.
    fn buy_in(user: &str, item: &str, slot: &str, place: Option<Place>) -> Buy {
        Buy {
            slot: Some(slot.into()),
            place,
            ..buy(user, "i1", item)
        }
    }

    fn equip(user: &str, install: &str, slot: &str, item: Option<&str>) -> Equip {
        Equip {
            user: user.into(),
            install: install.into(),
            slot: slot.into(),
            item: item.map(str::to_owned),
            place: None,
        }
    }

    fn earned(state: &State, user: &str) -> u64 {
        state.wallet(user).map_or(0, |wallet| wallet.earned)
    }

    #[test]
    fn a_wallet_is_credited_only_with_what_a_day_grew() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = |input: u64| json!({ "2026-12-08": { "input": input, "output": 0 } });
        state.presence(&presence("a", "A", "i1", "working", usage(10)), T0, today);
        assert_eq!(earned(&state, "a"), 10);
        for _ in 0..3 {
            state.presence(&presence("a", "A", "i1", "working", usage(10)), T0, today);
        }
        assert_eq!(earned(&state, "a"), 10, "a repeat adds nothing");
        state.presence(&presence("a", "A", "i1", "working", usage(15)), T0, today);
        assert_eq!(earned(&state, "a"), 15);
        // A second computer of the same person counts too.
        state.presence(&presence("a", "A", "i2", "idle", usage(5)), T0, today);
        assert_eq!(earned(&state, "a"), 20);
        // A presence without tokens makes no wallet.
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);
        assert!(state.wallet("b").is_none());
    }

    #[test]
    fn leaving_keeps_the_wallet_and_coming_back_counts_nothing_twice() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = json!({ "2026-12-07": { "input": 40, "output": 2 } });
        state.presence(
            &presence("a", "A", "i1", "working", usage.clone()),
            T0,
            today,
        );
        assert_eq!(state.leave("a", "i1", T0), Left::Person);
        assert_eq!(earned(&state, "a"), 42);
        // Back with the same days, from the same install or a new one.
        state.presence(&presence("a", "A", "i9", "working", usage), T0 + 1, today);
        assert_eq!(earned(&state, "a"), 42);
    }

    #[test]
    fn only_the_last_credit_days_are_credited() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = json!({
            "2026-11-06": { "input": 100, "output": 0 },
            "2026-11-07": { "input": 7, "output": 0 },
            "2026-12-09": { "input": 1, "output": 0 },
        });
        state.presence(&presence("a", "A", "i1", "idle", usage), T0, today);
        assert_eq!(earned(&state, "a"), 8, "31 days back and tomorrow count");
        // The older day still counts on the leaderboard.
        assert!(state.people["a"].installs["i1"]
            .usage
            .contains_key("2026-11-06"));
        state.prune(day("2027-01-08"));
        assert!(state
            .wallet("a")
            .unwrap()
            .credited
            .contains_key("2026-11-07"));
        state.prune(day("2027-01-09"));
        assert!(!state
            .wallet("a")
            .unwrap()
            .credited
            .contains_key("2026-11-07"));
        assert_eq!(earned(&state, "a"), 8, "pruning never takes tokens away");
    }

    #[test]
    fn buying_spends_tokens_and_puts_the_item_on_the_desk() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.set_catalog(Catalog::built_in(1));
        let price = state.catalog().item("monitor.dual").unwrap().price;
        let usage = json!({ "2026-12-08": { "input": price + 5, "output": 0 } });
        state.presence(&presence("a", "A", "i1", "working", usage), T0, today);
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);

        assert_eq!(
            state.buy(&buy("a", "nope", "monitor.dual")),
            Err(Refusal::UnknownInstall)
        );
        assert_eq!(
            state.buy(&buy("a", "i1", "monitor.gold")),
            Err(Refusal::UnknownItem)
        );
        assert_eq!(
            state.buy(&buy("b", "i1", "monitor.dual")),
            Err(Refusal::NotEnough)
        );
        let before = state.changes();
        state.buy(&buy("a", "i1", "monitor.dual")).unwrap();
        assert!(state.changes() > before);
        assert_eq!(
            state.buy(&buy("a", "i1", "monitor.dual")),
            Err(Refusal::Owned)
        );
        assert_eq!(
            state.buy(&buy("a", "i1", "monitor.triple")),
            Err(Refusal::NotEnough)
        );

        let shop = state.shop_for("a");
        assert_eq!(shop.wallet.balance, 5);
        assert_eq!(shop.wallet.spent, price);
        assert_eq!(shop.owned, ["monitor.dual"]);
        assert_eq!(shop.equipped["monitor"], "monitor.dual");
        assert_eq!(shop.credit_days, CREDIT_DAYS);
        // Everything for sale but what only an admin may have.
        assert_eq!(
            shop.items.len(),
            state.catalog().items_for(false, |_| false).len()
        );
        assert!(shop.items.len() < state.catalog().items().len());
        assert!(shop.items.iter().all(|item| item.only.is_none()));

        // Everyone sees the desk; the shop is the caller's own.
        let seen_by_b = state.answer("b", T0);
        let a = row(&seen_by_b, "a").unwrap();
        assert_eq!(a.desk.as_ref().unwrap()["monitor"], "monitor.dual");
        assert!(row(&seen_by_b, "b").unwrap().desk.is_none());
        assert_eq!(seen_by_b.shop.wallet.balance, 0);
        assert!(seen_by_b.shop.owned.is_empty());
        let text = serde_json::to_value(&seen_by_b).unwrap();
        assert_eq!(text["people"][0]["desk"]["monitor"], "monitor.dual");
        assert!(text["people"][1].get("desk").is_none());
        assert_eq!(text["shop"]["creditDays"], CREDIT_DAYS);
    }

    #[test]
    fn equipping_takes_only_owned_items_in_their_own_slot() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = json!({ "2026-12-08": { "input": 1_000_000_000, "output": 0 } });
        state.presence(&presence("a", "A", "i1", "working", usage), T0, today);
        state.buy(&buy("a", "i1", "lamp.arm")).unwrap();
        state.buy(&buy("a", "i1", "lamp.globe")).unwrap();
        assert_eq!(state.shop_for("a").equipped["lamp"], "lamp.globe");

        assert_eq!(
            state.equip(&equip("a", "i2", "lamp", Some("lamp.arm"))),
            Err(Refusal::UnknownInstall)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "chair", None)),
            Err(Refusal::UnknownSlot)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "lamp", Some("lamp.sun"))),
            Err(Refusal::UnknownItem)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "plant", Some("lamp.arm"))),
            Err(Refusal::WrongSlot)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "lamp", Some("lamp.lava"))),
            Err(Refusal::NotOwned)
        );
        state
            .equip(&equip("a", "i1", "lamp", Some("lamp.arm")))
            .unwrap();
        assert_eq!(state.shop_for("a").equipped["lamp"], "lamp.arm");
        let before = state.changes();
        state
            .equip(&equip("a", "i1", "lamp", Some("lamp.arm")))
            .unwrap();
        assert_eq!(
            state.changes(),
            before,
            "the same item again changes nothing"
        );
        state.equip(&equip("a", "i1", "lamp", None)).unwrap();
        assert!(state.shop_for("a").equipped.is_empty());
        assert!(row(&state.answer("a", T0), "a").unwrap().desk.is_none());
        assert_eq!(state.shop_for("a").owned.len(), 2, "taking off keeps it");
    }

    #[test]
    fn a_thing_in_colors_is_bought_once_and_changes_color_for_nothing() {
        let mut state = rich_office();
        assert_eq!(
            state.buy(&buy("a", "i1", "mousepad.leopard.plaid")),
            Err(Refusal::UnknownItem)
        );
        state
            .buy(&buy("a", "i1", "mousepad.leopard.purple"))
            .unwrap();
        let shop = state.shop_for("a");
        assert_eq!(shop.owned, ["mousepad.leopard"]);
        assert_eq!(shop.equipped["mousepad"], "mousepad.leopard.purple");
        let spent = shop.wallet.spent;
        assert_eq!(
            state.buy(&buy("a", "i1", "mousepad.leopard.blue")),
            Err(Refusal::Owned),
            "another color is not another thing"
        );

        let paint = |state: &mut State, slot: &str, item: &str| {
            state.equip(&equip("a", "i1", slot, Some(item)))
        };
        paint(&mut state, "mousepad", "mousepad.leopard.blue").unwrap();
        assert_eq!(
            row(&state.answer("b", T0), "a")
                .unwrap()
                .desk
                .as_ref()
                .unwrap()["mousepad"],
            "mousepad.leopard.blue",
            "everyone sees the new color"
        );
        paint(&mut state, "mousepad", "mousepad.leopard.brown").unwrap();
        assert_eq!(
            state.shop_for("a").equipped["mousepad"],
            "mousepad.leopard",
            "the first color is the thing's own id"
        );
        assert_eq!(
            paint(&mut state, "mousepad", "mousepad.leopard.plaid"),
            Err(Refusal::UnknownItem)
        );
        assert_eq!(
            paint(&mut state, "mousepad.2", "mousepad.leopard.red"),
            Err(Refusal::NotOwned),
            "a second color on the desk needs a second one"
        );
        assert_eq!(state.shop_for("a").wallet.spent, spent);

        // Bought once more, in a color of its own.
        state
            .buy(&buy_in("a", "mousepad.leopard.red", "mousepad.2", None))
            .unwrap();
        let shop = state.shop_for("a");
        assert_eq!(shop.copies["mousepad.leopard"], 1);
        assert_eq!(shop.equipped["mousepad"], "mousepad.leopard");
        assert_eq!(shop.equipped["mousepad.2"], "mousepad.leopard.red");
    }

    /// `a` in the room with a day's ceiling of tokens to spend at a hundredth of the prices, and `b`
    /// with none.
    fn rich_office() -> State {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.set_catalog(Catalog::built_in(1));
        let usage = json!({ "2026-12-08": { "input": 1_000_000_000, "output": 0 } });
        state.presence(&presence("a", "A", "i1", "working", usage), T0, today);
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);
        state
    }

    #[test]
    fn copies_of_a_desks_thing_are_bought_into_copy_slots_nine_in_all() {
        let mut state = rich_office();
        let price = state.catalog().item("plant.cactus").unwrap().price;
        state.buy(&buy("a", "i1", "plant.cactus")).unwrap();
        // An app from before copies names no slot, and the second is refused as it always was.
        assert_eq!(
            state.buy(&buy("a", "i1", "plant.cactus")),
            Err(Refusal::Owned)
        );
        assert_eq!(state.shop_for("a").copies, BTreeMap::new());

        let before = state.changes();
        state
            .buy(&buy_in("a", "plant.cactus", "plant.2", None))
            .unwrap();
        assert!(state.changes() > before);
        let wallet = state.wallet("a").unwrap();
        assert_eq!(wallet.spent, 2 * price, "the price is taken each time");
        assert_eq!(wallet.count_of("plant.cactus"), 2);
        let shop = state.shop_for("a");
        assert_eq!(shop.owned, ["plant.cactus"]);
        assert_eq!(shop.copies["plant.cactus"], 1);
        assert_eq!(shop.equipped["plant"], "plant.cactus");
        assert_eq!(shop.equipped["plant.2"], "plant.cactus");

        for n in 3..=9 {
            state
                .buy(&buy_in("a", "plant.cactus", &format!("plant.{n}"), None))
                .unwrap();
        }
        assert_eq!(state.shop_for("a").copies["plant.cactus"], MAX_COPIES);
        assert_eq!(state.wallet("a").unwrap().count_of("plant.cactus"), 9);
        // A tenth is one too many, whichever slot it would go in.
        let spent = state.wallet("a").unwrap().spent;
        assert_eq!(spent, 9 * price);
        for slot in ["plant.9", "plant"] {
            let refused = state.buy(&buy_in("a", "plant.cactus", slot, None));
            assert_eq!(refused, Err(Refusal::TooManyCopies), "{slot}");
            assert_eq!(Refusal::TooManyCopies.code(), "tooManyCopies");
        }
        assert_eq!(
            state.wallet("a").unwrap().spent,
            spent,
            "a refusal takes nothing"
        );

        // Everyone sees every slot of the desk; the copies are the caller's own.
        let seen_by_b = state.answer("b", T0);
        let desk = row(&seen_by_b, "a").unwrap().desk.clone().unwrap();
        assert_eq!(desk.len(), 9);
        assert_eq!(desk["plant.9"], "plant.cactus");
        let text = serde_json::to_value(&seen_by_b).unwrap();
        assert_eq!(
            text["shop"]["copies"],
            json!({}),
            "always there, empty for b"
        );
        let text = serde_json::to_value(state.answer("a", T0)).unwrap();
        assert_eq!(text["shop"]["copies"], json!({ "plant.cactus": 8 }));
        assert_eq!(text["shop"]["owned"], json!(["plant.cactus"]));
    }

    #[test]
    fn a_slot_named_in_a_buy_must_be_the_items_own_or_a_copy_of_it() {
        let mut state = rich_office();
        assert_eq!(
            state.buy(&buy_in("a", "lamp.arm", "plant.2", None)),
            Err(Refusal::WrongSlot),
            "another slot's copy"
        );
        assert_eq!(
            state.buy(&buy_in("a", "lamp.arm", "plant", None)),
            Err(Refusal::WrongSlot)
        );
        for slot in [
            "lamp.1", "lamp.10", "chair", "chair.2", "top", "top.2", "food.2",
        ] {
            assert_eq!(
                state.buy(&buy_in("a", "lamp.arm", slot, None)),
                Err(Refusal::UnknownSlot),
                "{slot}"
            );
        }
        // Clothes go in their own slot and have no copies; a place on a desk is not theirs.
        for slot in ["top.2", "hat", "lamp"] {
            assert_eq!(
                state.buy(&buy_in("a", "top.hoodie", slot, None)),
                Err(Refusal::WrongSlot),
                "{slot}"
            );
        }
        assert_eq!(
            state.buy(&buy_in("a", "top.hoodie", "top", Some(spot(0.0, 0.0, 0.0)))),
            Err(Refusal::PlaceOffDesk)
        );
        state.buy(&buy_in("a", "top.hoodie", "top", None)).unwrap();
        assert_eq!(
            state.buy(&buy_in("a", "top.hoodie", "top", None)),
            Err(Refusal::Owned)
        );
        // A gift and a thing for the office are never bought for a slot.
        assert_eq!(
            state.buy(&buy_in("a", "gift.tea", "drink.2", None)),
            Err(Refusal::WrongArea)
        );
        assert_eq!(
            state.buy(&buy_in("a", "seating.sofa", "lamp.2", None)),
            Err(Refusal::WrongArea)
        );
        assert_eq!(state.wallet("a").unwrap().owned.len(), 1);
        assert!(state.arrangement_of("a").is_empty());
    }

    #[test]
    fn a_thing_bought_into_a_slot_with_a_place_stands_there() {
        let mut state = rich_office();
        state.buy(&buy("a", "i1", "lamp.arm")).unwrap();
        // A new kind into a copy slot is owned as any first one is.
        let left = spot(-0.6, 0.1, 0.5);
        state
            .buy(&buy_in("a", "lamp.globe", "lamp.2", Some(left)))
            .unwrap();
        assert_eq!(state.arrangement_of("a")["lamp.2"], left);
        assert!(state.wallet("a").unwrap().copies.is_empty());
        // A copy into a taken slot replaces what was there, which stays owned, and moves the place.
        let right = spot(0.7, -0.2, -1.0);
        state
            .buy(&buy_in("a", "lamp.arm", "lamp.2", Some(right)))
            .unwrap();
        let shop = state.shop_for("a");
        assert_eq!(shop.equipped["lamp"], "lamp.arm");
        assert_eq!(shop.equipped["lamp.2"], "lamp.arm");
        assert_eq!(shop.copies["lamp.arm"], 1);
        assert_eq!(shop.owned, ["lamp.arm", "lamp.globe"]);
        assert_eq!(state.arrangement_of("a")["lamp.2"], right);
        // Without a place the slot's place is left as it is.
        state.buy(&buy_in("a", "lamp.arm", "lamp.3", None)).unwrap();
        state
            .buy(&buy_in("a", "lamp.globe", "lamp.2", None))
            .unwrap();
        let arrangement = state.arrangement_of("a");
        assert_eq!(arrangement.len(), 1);
        assert_eq!(arrangement["lamp.2"], right);
        // Everyone sees where it stands.
        let seen_by_b = state.answer("b", T0);
        let a = row(&seen_by_b, "a").unwrap();
        assert_eq!(a.arrangement.as_ref().unwrap()["lamp.2"], right);
        assert_eq!(a.desk.as_ref().unwrap()["lamp.3"], "lamp.arm");
    }

    #[test]
    fn a_copy_slot_takes_an_item_only_while_one_of_it_is_left() {
        let mut state = rich_office();
        state.buy(&buy("a", "i1", "lamp.arm")).unwrap();
        // One owned, and it stands in the lamp's slot already.
        assert_eq!(
            state.equip(&equip("a", "i1", "lamp.2", Some("lamp.arm"))),
            Err(Refusal::NotOwned)
        );
        state.equip(&equip("a", "i1", "lamp", None)).unwrap();
        state
            .equip(&equip("a", "i1", "lamp.2", Some("lamp.arm")))
            .unwrap();
        assert_eq!(state.shop_for("a").equipped["lamp.2"], "lamp.arm");
        let before = state.changes();
        state
            .equip(&equip("a", "i1", "lamp.2", Some("lamp.arm")))
            .unwrap();
        assert_eq!(
            state.changes(),
            before,
            "the same item again changes nothing"
        );

        state.buy(&buy_in("a", "lamp.arm", "lamp.3", None)).unwrap();
        // Two owned, in lamp.2 and lamp.3: a third slot is one more than there are.
        assert_eq!(
            state.equip(&equip("a", "i1", "lamp", Some("lamp.arm"))),
            Err(Refusal::NotOwned)
        );
        state.equip(&equip("a", "i1", "lamp.3", None)).unwrap();
        state
            .equip(&equip("a", "i1", "lamp", Some("lamp.arm")))
            .unwrap();
        assert_eq!(
            state.equip(&equip("a", "i1", "plant.2", Some("lamp.arm"))),
            Err(Refusal::WrongSlot)
        );
        for slot in ["top.2", "lamp.10", "food.2"] {
            assert_eq!(
                state.equip(&equip("a", "i1", slot, Some("lamp.arm"))),
                Err(Refusal::UnknownSlot),
                "{slot}"
            );
        }

        // An item put in a slot may come with its place.
        let place = spot(0.3, 0.2, 0.0);
        let mut placed = equip("a", "i1", "lamp.2", Some("lamp.arm"));
        placed.place = Some(place);
        let before = state.changes();
        state.equip(&placed).unwrap();
        assert!(state.changes() > before, "the place is new");
        assert_eq!(state.arrangement_of("a")["lamp.2"], place);
        placed.slot = "lamp".into();
        state.equip(&placed).unwrap();
        assert_eq!(state.arrangement_of("a")["lamp"], place);

        // Clothes stand on no desk.
        state.buy(&buy("a", "i1", "top.hoodie")).unwrap();
        let mut worn = equip("a", "i1", "top", Some("top.hoodie"));
        worn.place = Some(place);
        assert_eq!(state.equip(&worn), Err(Refusal::PlaceOffDesk));
    }

    #[test]
    fn taking_a_copy_slots_thing_off_forgets_its_place() {
        let mut state = rich_office();
        state.buy(&buy("a", "i1", "mouse.gaming")).unwrap();
        let place = spot(-0.5, 0.2, 0.0);
        state
            .buy(&buy_in("a", "mouse.gaming", "mouse.2", Some(place)))
            .unwrap();
        state
            .arrange(&arrange(
                "a",
                "i1",
                &[("mouse", 0.1, 0.1, 0.0), ("mouse.2", -0.5, 0.2, 0.0)],
            ))
            .unwrap();
        let before = state.changes();
        state.equip(&equip("a", "i1", "mouse.2", None)).unwrap();
        assert!(state.changes() > before);
        let arrangement = state.arrangement_of("a");
        assert!(!arrangement.contains_key("mouse.2"), "gone with its thing");
        assert!(arrangement.contains_key("mouse"));
        // The own slot's place stays, for whatever is put there next.
        state.equip(&equip("a", "i1", "mouse", None)).unwrap();
        assert_eq!(state.arrangement_of("a")["mouse"].x, 0.1);
        assert!(state.shop_for("a").equipped.is_empty());
        assert_eq!(state.wallet("a").unwrap().count_of("mouse.gaming"), 2);
        // An empty copy slot's place, as an arrangement may hold one, goes too; the last one
        // leaves the standard desk.
        state
            .arrange(&arrange("a", "i1", &[("mouse.4", 0.0, 0.0, 0.0)]))
            .unwrap();
        state.equip(&equip("a", "i1", "mouse.4", None)).unwrap();
        assert!(state.arrangement_of("a").is_empty());
        assert!(!state.arrangements.contains_key("a"));
    }

    #[test]
    fn an_arrangement_takes_copy_slots_and_at_most_64_of_them() {
        let mut state = rich_office();
        let slots: Vec<String> = [
            "audio", "deco", "drink", "gadget", "keyboard", "lamp", "monitor", "mouse", "mousepad",
            "plant",
        ]
        .iter()
        .flat_map(|base| {
            std::iter::once((*base).to_owned()).chain((2..=9).map(move |n| format!("{base}.{n}")))
        })
        .take(MAX_ARRANGEMENT_ENTRIES)
        .collect();
        assert_eq!(slots.len(), 64);
        let places: Vec<(&str, f64, f64, f64)> = slots
            .iter()
            .map(|slot| (slot.as_str(), 0.0, 0.0, 0.0))
            .collect();
        state.arrange(&arrange("a", "i1", &places)).unwrap();
        assert_eq!(state.arrangement_of("a").len(), 64);
        for slot in ["top.2", "food.2", "lamp.1"] {
            assert_eq!(
                state.arrange(&arrange("a", "i1", &[(slot, 0.0, 0.0, 0.0)])),
                Err(Refusal::UnknownSlot),
                "{slot}"
            );
        }
        // Full: a place for a slot it does not name is refused, and nothing is bought.
        let outside = "plant.9";
        assert!(!slots.iter().any(|slot| slot == outside));
        state.buy(&buy("a", "i1", "plant.cactus")).unwrap();
        let spent = state.wallet("a").unwrap().spent;
        assert_eq!(
            state.buy(&buy_in(
                "a",
                "plant.cactus",
                outside,
                Some(spot(0.0, 0.0, 0.0))
            )),
            Err(Refusal::TooManyPlaces)
        );
        assert_eq!(Refusal::TooManyPlaces.code(), "tooManyPlaces");
        assert_eq!(state.wallet("a").unwrap().spent, spent);
        let mut placed = equip("a", "i1", outside, Some("plant.cactus"));
        placed.place = Some(spot(0.0, 0.0, 0.0));
        assert_eq!(state.equip(&placed), Err(Refusal::TooManyPlaces));
        // A slot it names takes a new place.
        state
            .buy(&buy_in(
                "a",
                "deco.duck",
                "deco.2",
                Some(spot(0.4, 0.0, 0.0)),
            ))
            .unwrap();
        assert_eq!(state.arrangement_of("a")["deco.2"].x, 0.4);
        assert_eq!(state.arrangement_of("a").len(), 64);
    }

    #[test]
    fn copies_are_saved_and_a_wallet_without_them_is_written_as_before() {
        let mut state = rich_office();
        state.buy(&buy("a", "i1", "deco.duck")).unwrap();
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            text["wallets"]["a"].get("copies").is_none(),
            "no copies, no key: the same bytes as before them"
        );
        state
            .buy(&buy_in("a", "deco.duck", "deco.2", None))
            .unwrap();
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(text["wallets"]["a"]["copies"], json!({ "deco.duck": 1 }));
        let read = State::from_file(&bytes).unwrap();
        assert_eq!(read.wallets, state.wallets);
        // A file from before copies reads, with none.
        let old = State::from_file(
            br#"{"schemaVersion":1,"wallets":{"a":{"earned":10,"spent":4,"owned":["deco.duck"],"equipped":{"deco":"deco.duck"}}}}"#,
        )
        .unwrap();
        let wallet = old.wallet("a").unwrap();
        assert!(wallet.copies.is_empty());
        assert_eq!(wallet.count_of("deco.duck"), 1);
        assert_eq!(wallet.count_of("deco.cat"), 0);
    }

    fn update_look(user: &str, install: &str, look: &[(&str, &str)]) -> UpdateLook {
        UpdateLook {
            user: user.into(),
            install: install.into(),
            look: look
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        }
    }

    #[test]
    fn a_look_is_kept_shown_to_everyone_and_survives_leaving() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("a", "A", "i1", "working", json!({})), T0, today);
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);

        let chosen = [("body", "woman"), ("hair", "bun")];
        assert_eq!(
            state.update_look(&update_look("a", "nope", &chosen)),
            Err(Refusal::UnknownInstall)
        );
        let before = state.changes();
        state.update_look(&update_look("a", "i1", &chosen)).unwrap();
        assert!(state.changes() > before);
        let again = state.changes();
        state.update_look(&update_look("a", "i1", &chosen)).unwrap();
        assert_eq!(
            state.changes(),
            again,
            "the same look again changes nothing"
        );

        let seen_by_b = state.answer("b", T0);
        assert_eq!(
            row(&seen_by_b, "a").unwrap().look.as_ref().unwrap()["body"],
            "woman"
        );
        assert!(row(&seen_by_b, "b").unwrap().look.is_none());
        assert!(seen_by_b.look.is_empty(), "b chose none");
        assert_eq!(state.answer("a", T0).look["hair"], "bun");
        let text = serde_json::to_value(&seen_by_b).unwrap();
        assert_eq!(text["people"][0]["look"]["hair"], "bun");
        assert!(text["people"][1].get("look").is_none());
        assert_eq!(text["look"], json!({}));

        assert_eq!(state.leave("a", "i1", T0), Left::Person);
        state.presence(&presence("a", "A", "i1", "idle", json!({})), T0, today);
        assert_eq!(
            state.look_of("a")["body"],
            "woman",
            "leaving keeps the look"
        );

        state.update_look(&update_look("a", "i1", &[])).unwrap();
        assert!(state.look_of("a").is_empty());
        assert!(row(&state.answer("b", T0), "a").unwrap().look.is_none());
    }

    #[test]
    fn looks_are_saved_and_a_file_without_them_still_reads() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("a", "A", "i1", "working", json!({})), T0, today);
        state
            .update_look(&update_look(
                "a",
                "i1",
                &[("body", "man"), ("beard", "full")],
            ))
            .unwrap();
        let read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.looks, state.looks);
        let old = State::from_file(br#"{"schemaVersion":1,"people":{}}"#).unwrap();
        assert!(old.looks.is_empty());
    }

    #[test]
    fn wallets_are_saved_and_a_file_without_them_still_reads() {
        let today = day("2026-12-08");
        let mut state = State::default();
        let usage = json!({ "2026-12-08": { "input": 1_000_000_000, "output": 0 } });
        state.presence(&presence("a", "A", "i1", "working", usage), T0, today);
        state.buy(&buy("a", "i1", "deco.duck")).unwrap();
        let read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.wallets, state.wallets);
        let old = State::from_file(br#"{"schemaVersion":1,"people":{}}"#).unwrap();
        assert!(old.wallets.is_empty());
    }

    fn arrange(user: &str, install: &str, places: &[(&str, f64, f64, f64)]) -> Arrange {
        Arrange {
            user: user.into(),
            install: install.into(),
            arrangement: places
                .iter()
                .map(|(slot, x, z, turn)| {
                    (
                        (*slot).to_string(),
                        crate::protocol::Place {
                            x: *x,
                            z: *z,
                            turn: *turn,
                            floor: None,
                        },
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn an_arrangement_is_kept_shown_to_everyone_and_survives_leaving() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("a", "A", "i1", "working", json!({})), T0, today);
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);

        let moved = [("mouse", -0.3, 0.16, 0.0), ("lamp", 0.7, -0.25, -1.2)];
        assert_eq!(
            state.arrange(&arrange("a", "nope", &moved)),
            Err(Refusal::UnknownInstall)
        );
        assert_eq!(
            state.arrange(&arrange("a", "i1", &[("chair", 0.0, 0.0, 0.0)])),
            Err(Refusal::UnknownSlot)
        );
        assert!(
            state.arrangement_of("a").is_empty(),
            "a refusal keeps nothing"
        );
        let before = state.changes();
        state.arrange(&arrange("a", "i1", &moved)).unwrap();
        assert!(state.changes() > before);
        let again = state.changes();
        state.arrange(&arrange("a", "i1", &moved)).unwrap();
        assert_eq!(
            state.changes(),
            again,
            "the same arrangement again changes nothing"
        );

        let seen_by_b = state.answer("b", T0);
        assert_eq!(
            row(&seen_by_b, "a").unwrap().arrangement.as_ref().unwrap()["mouse"].x,
            -0.3
        );
        assert!(row(&seen_by_b, "b").unwrap().arrangement.is_none());
        assert!(seen_by_b.arrangement.is_empty(), "b arranged nothing");
        assert_eq!(state.answer("a", T0).arrangement["lamp"].turn, -1.2);
        let text = serde_json::to_value(&seen_by_b).unwrap();
        assert_eq!(
            text["people"][0]["arrangement"]["lamp"],
            json!({ "x": 0.7, "z": -0.25, "turn": -1.2 })
        );
        assert!(text["people"][1].get("arrangement").is_none());
        assert_eq!(text["arrangement"], json!({}));

        assert_eq!(state.leave("a", "i1", T0), Left::Person);
        state.presence(&presence("a", "A", "i1", "idle", json!({})), T0, today);
        assert_eq!(
            state.arrangement_of("a").len(),
            2,
            "leaving keeps the arrangement"
        );

        state.arrange(&arrange("a", "i1", &[])).unwrap();
        assert!(state.arrangement_of("a").is_empty());
        assert!(row(&state.answer("b", T0), "a")
            .unwrap()
            .arrangement
            .is_none());
    }

    #[test]
    fn arrangements_are_saved_and_a_file_without_them_still_reads() {
        let today = day("2026-12-08");
        let mut state = State::default();
        state.presence(&presence("a", "A", "i1", "working", json!({})), T0, today);
        state
            .arrange(&arrange("a", "i1", &[("monitor", 0.1, -0.22, 0.25)]))
            .unwrap();
        let bytes = state.to_file();
        let read = State::from_file(&bytes).unwrap();
        assert_eq!(read.arrangements, state.arrangements);
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            text["arrangements"]["a"]["monitor"],
            json!({ "x": 0.1, "z": -0.22, "turn": 0.25 })
        );
        let old = State::from_file(br#"{"schemaVersion":1,"people":{},"looks":{}}"#).unwrap();
        assert!(old.arrangements.is_empty());
    }

    fn spot(x: f64, z: f64, turn: f64) -> Place {
        Place {
            x,
            z,
            turn,
            floor: None,
        }
    }

    fn room_buy(user: &str, install: &str, item: &str, place: Place) -> RoomBuy {
        RoomBuy {
            user: user.into(),
            install: install.into(),
            item: item.into(),
            place,
        }
    }

    fn room_place(user: &str, install: &str, id: u64, place: Option<Place>) -> RoomPlace {
        RoomPlace {
            user: user.into(),
            install: install.into(),
            id,
            place,
        }
    }

    /// `a` with plenty of tokens and `b` with none, both in the room.
    fn office_with_two() -> State {
        let today = day("2026-12-08");
        let mut state = State::default();
        // More than any day's ceiling lets through: these tests are about the things, not the rules.
        state.rules.daily_cap = None;
        let plenty = json!({ "2026-12-08": { "input": 10_000_000_000u64, "output": 0 } });
        state.presence(&presence("a", "A", "i1", "working", plenty), T0, today);
        state.presence(&presence("b", "B", "i1", "idle", json!({})), T0, today);
        state
    }

    #[test]
    fn a_thing_for_the_office_is_bought_placed_and_seen_by_everyone() {
        let mut state = office_with_two();
        let price = state.catalog().item("seating.sofa").unwrap().price;
        let earned = earned(&state, "a");

        assert_eq!(
            state.room_buy(&room_buy("a", "nope", "seating.sofa", spot(1.0, 1.0, 0.0))),
            Err(Refusal::UnknownInstall)
        );
        assert_eq!(
            state.room_buy(&room_buy("a", "i1", "seating.throne", spot(1.0, 1.0, 0.0))),
            Err(Refusal::UnknownItem)
        );
        assert_eq!(
            state.room_buy(&room_buy("a", "i1", "monitor.dual", spot(1.0, 1.0, 0.0))),
            Err(Refusal::WrongArea),
            "a desk's thing is not for the office"
        );
        assert_eq!(
            state.buy(&buy("a", "i1", "seating.sofa")),
            Err(Refusal::WrongArea),
            "nor the office's for a desk"
        );
        assert_eq!(
            state.room_buy(&room_buy("b", "i1", "seating.sofa", spot(1.0, 1.0, 0.0))),
            Err(Refusal::NotEnough)
        );

        let before = state.changes();
        let sofa = state
            .room_buy(&room_buy("a", "i1", "seating.sofa", spot(2.0, 1.5, 0.5)))
            .unwrap();
        assert!(state.changes() > before);
        // Two of the same are two things, each with its own id.
        let second = state
            .room_buy(&room_buy("a", "i1", "seating.sofa", spot(4.0, 1.5, 0.0)))
            .unwrap();
        assert_ne!(sofa, second);
        let shop = state.shop_for("a");
        assert_eq!(shop.wallet.spent, price * 2);
        assert_eq!(shop.wallet.balance, earned - price * 2);
        assert!(
            shop.owned.is_empty(),
            "the office's things are not a desk's"
        );

        let seen_by_b = state.answer("b", T0);
        assert_eq!(seen_by_b.room_items.len(), 2);
        assert_eq!(
            seen_by_b.room_items[0],
            RoomItem {
                id: sofa,
                item: "seating.sofa".into(),
                owner: "a".into(),
                place: Some(spot(2.0, 1.5, 0.5)),
                off: false,
            }
        );
        let text = serde_json::to_value(&seen_by_b).unwrap();
        assert_eq!(
            text["roomItems"][0],
            json!({ "id": sofa, "item": "seating.sofa", "owner": "a", "place": { "x": 2.0, "z": 1.5, "turn": 0.5 } })
        );
        assert!(text["people"][0].get("interaction").is_none());
        // A desk's thing in the shop has no `area`, as before; the office's says so.
        let items = &text["shop"]["items"];
        let find = |id: &str| {
            items
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == id)
                .unwrap()
                .clone()
        };
        assert!(find("monitor.dual").get("area").is_none());
        assert_eq!(find("seating.sofa")["area"], "room");
    }

    #[test]
    fn only_the_buyer_puts_a_thing_away_and_moves_it_when_the_admin_says_so() {
        let mut state = office_with_two();
        state.scene.carry = false;
        let palm = state
            .room_buy(&room_buy("a", "i1", "greenery.palm", spot(0.5, 0.5, 0.0)))
            .unwrap();

        assert_eq!(
            state.room_place(&room_place("b", "i1", palm, Some(spot(3.0, 3.0, 0.0))), T0),
            Err(Refusal::NotYours)
        );
        assert_eq!(
            state.room_place(&room_place("b", "i1", palm, None), T0),
            Err(Refusal::NotYours)
        );
        assert_eq!(
            state.room_place(&room_place("a", "i1", palm + 100, None), T0),
            Err(Refusal::UnknownThing)
        );
        assert_eq!(
            state.room_place(&room_place("a", "i9", palm, None), T0),
            Err(Refusal::UnknownInstall)
        );
        assert_eq!(
            state.answer("b", T0).room_items[0].place,
            Some(spot(0.5, 0.5, 0.0)),
            "nothing moved"
        );

        state
            .room_place(&room_place("a", "i1", palm, Some(spot(3.0, 2.0, 1.0))), T0)
            .unwrap();
        assert_eq!(
            state.answer("b", T0).room_items[0].place,
            Some(spot(3.0, 2.0, 1.0))
        );
        let before = state.changes();
        state
            .room_place(&room_place("a", "i1", palm, Some(spot(3.0, 2.0, 1.0))), T0)
            .unwrap();
        assert_eq!(state.changes(), before, "the same place changes nothing");

        // Put away: still the buyer's, seen only by them, and placed again later.
        state
            .room_place(&room_place("a", "i1", palm, None), T0)
            .unwrap();
        assert!(state.answer("b", T0).room_items.is_empty());
        let own = state.answer("a", T0).room_items;
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].place, None);
        let text = serde_json::to_value(&own[0]).unwrap();
        assert!(text["place"].is_null());
        state
            .room_place(&room_place("a", "i1", palm, Some(spot(1.0, 1.0, 0.0))), T0)
            .unwrap();
        assert_eq!(state.answer("b", T0).room_items.len(), 1);

        // The buyer leaving keeps the thing where it stands.
        state.leave("a", "i1", T0);
        assert_eq!(state.answer("b", T0).room_items.len(), 1);
    }

    #[test]
    fn the_office_and_each_person_hold_only_so_many_things() {
        let mut state = office_with_two();
        let mut cheap = room_buy("a", "i1", "lighting.floorlamp", spot(1.0, 1.0, 0.0));
        for _ in 0..MAX_ROOM_ITEMS_EACH {
            state.room_buy(&cheap).unwrap();
        }
        assert_eq!(state.room_buy(&cheap), Err(Refusal::TooMany));
        // Put away still counts: it is still theirs.
        let first = state.room_items[0].id;
        state
            .room_place(&room_place("a", "i1", first, None), T0)
            .unwrap();
        assert_eq!(state.room_buy(&cheap), Err(Refusal::TooMany));

        // Others fill the office up to its limit.
        let today = day("2026-12-08");
        let plenty = json!({ "2026-12-08": { "input": 10_000_000_000u64, "output": 0 } });
        let mut user = 0;
        while state.room_items.len() < MAX_ROOM_ITEMS {
            let id = format!("p{user}");
            state.presence(&presence(&id, "P", "i1", "idle", plenty.clone()), T0, today);
            cheap.user = id;
            while state.room_items.len() < MAX_ROOM_ITEMS && state.room_buy(&cheap).is_ok() {}
            user += 1;
        }
        state.presence(&presence("late", "L", "i1", "idle", plenty), T0, today);
        cheap.user = "late".into();
        assert_eq!(state.room_buy(&cheap), Err(Refusal::RoomFull));
    }

    #[test]
    fn the_office_things_are_saved_and_ids_are_never_given_twice() {
        let mut state = office_with_two();
        let rug = state
            .room_buy(&room_buy("a", "i1", "furniture.rug", spot(2.0, 2.0, 0.0)))
            .unwrap();
        assert_eq!(rug, 1);
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(text["roomItems"][0]["item"], "furniture.rug");
        assert_eq!(text["nextRoomItem"], 2);
        let mut read = State::from_file(&bytes).unwrap();
        assert_eq!(read.room_items, state.room_items);
        read.wallets = state.wallets.clone();
        read.people = state.people.clone();
        let next = read
            .room_buy(&room_buy("a", "i1", "furniture.rug", spot(1.0, 1.0, 0.0)))
            .unwrap();
        assert_eq!(next, 2);

        // A counter behind the ids (edited by hand) still never gives one twice.
        let edited = br#"{"schemaVersion":1,"roomItems":[{"id":7,"item":"fun.arcade","owner":"a","place":null}],"nextRoomItem":3}"#;
        assert_eq!(State::from_file(edited).unwrap().next_room_item, 8);
        let old = State::from_file(br#"{"schemaVersion":1,"people":{}}"#).unwrap();
        assert!(old.room_items.is_empty());
    }

    #[test]
    fn the_admin_page_counts_the_office_things_as_owned() {
        let mut state = office_with_two();
        state.buy(&buy("a", "i1", "lamp.arm")).unwrap();
        state
            .room_buy(&room_buy("a", "i1", "fun.jukebox", spot(1.0, 1.0, 0.0)))
            .unwrap();
        let view = state.admin_view(T0, day("2026-12-08"));
        let a = view.people.iter().find(|person| person.id == "a").unwrap();
        assert_eq!(a.owned, 2);
    }

    #[test]
    fn a_dress_and_a_skirt_take_each_other_off() {
        let mut state = office_with_two();
        let worn = |state: &State| state.shop_for("a").equipped;
        let slots = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(slot, id)| ((*slot).to_owned(), (*id).to_owned()))
                .collect()
        };
        state.buy(&buy("a", "i1", "top.hoodie")).unwrap();
        state.buy(&buy("a", "i1", "skirt.denim")).unwrap();
        assert_eq!(
            worn(&state),
            slots(&[("skirt", "skirt.denim"), ("top", "top.hoodie")]),
            "a skirt goes with a top"
        );
        state.buy(&buy("a", "i1", "top.sundress")).unwrap();
        assert_eq!(worn(&state), slots(&[("top", "top.sundress")]));
        state
            .equip(&equip("a", "i1", "skirt", Some("skirt.denim")))
            .unwrap();
        assert_eq!(worn(&state), slots(&[("skirt", "skirt.denim")]));
        state
            .equip(&equip("a", "i1", "top", Some("top.sundress")))
            .unwrap();
        assert_eq!(worn(&state), slots(&[("top", "top.sundress")]));
        assert_eq!(state.shop_for("a").owned.len(), 3, "all stay owned");
    }

    #[test]
    fn clothes_are_bought_worn_and_shown_apart_from_the_desk() {
        let mut state = office_with_two();
        assert_eq!(
            state.buy(&buy("b", "i1", "top.hoodie")),
            Err(Refusal::NotEnough)
        );
        state.buy(&buy("a", "i1", "lamp.arm")).unwrap();
        state.buy(&buy("a", "i1", "top.hoodie")).unwrap();
        state.buy(&buy("a", "i1", "hat.cap")).unwrap();
        // A second hat goes on in place of the first, which stays owned.
        state.buy(&buy("a", "i1", "hat.fedora")).unwrap();
        let shop = state.shop_for("a");
        assert_eq!(
            shop.equipped,
            BTreeMap::from([
                ("hat".to_owned(), "hat.fedora".to_owned()),
                ("lamp".to_owned(), "lamp.arm".to_owned()),
                ("top".to_owned(), "top.hoodie".to_owned()),
            ]),
            "the shop lists every slot put on"
        );
        assert_eq!(shop.owned.len(), 4);

        let seen_by_b = state.answer("b", T0);
        let a = row(&seen_by_b, "a").unwrap();
        assert_eq!(
            a.desk,
            Some(BTreeMap::from([("lamp".to_owned(), "lamp.arm".to_owned())]))
        );
        assert_eq!(a.wear.as_ref().unwrap()["hat"], "hat.fedora");
        assert_eq!(a.wear.as_ref().unwrap()["top"], "top.hoodie");
        let text = serde_json::to_value(&seen_by_b).unwrap();
        assert_eq!(
            text["people"][0]["wear"],
            json!({ "hat": "hat.fedora", "top": "top.hoodie" })
        );
        assert_eq!(text["people"][0]["desk"], json!({ "lamp": "lamp.arm" }));
        assert!(text["people"][1].get("wear").is_none());
        assert!(text.get("theme").is_none() && text.get("visitor").is_none());

        // Clothes go in their own slots, and only clothes go there.
        assert_eq!(
            state.equip(&equip("a", "i1", "top", Some("lamp.arm"))),
            Err(Refusal::WrongSlot)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "lamp", Some("top.hoodie"))),
            Err(Refusal::WrongSlot)
        );
        state
            .equip(&equip("a", "i1", "hat", Some("hat.cap")))
            .unwrap();
        assert_eq!(state.shop_for("a").equipped["hat"], "hat.cap");
        state.equip(&equip("a", "i1", "top", None)).unwrap();
        state.equip(&equip("a", "i1", "hat", None)).unwrap();
        assert!(row(&state.answer("b", T0), "a").unwrap().wear.is_none());
        assert_eq!(state.shop_for("a").owned.len(), 4, "taking off keeps them");

        // Clothes are not for the office, nor arranged on a desk.
        assert_eq!(
            state.room_buy(&room_buy("a", "i1", "top.suit", spot(1.0, 1.0, 0.0))),
            Err(Refusal::WrongArea)
        );
        assert_eq!(
            state.arrange(&arrange("a", "i1", &[("top", 0.0, 0.0, 0.0)])),
            Err(Refusal::UnknownSlot)
        );
    }

    #[test]
    fn a_thing_for_the_office_may_stand_on_the_desks_floor() {
        let mut state = office_with_two();
        let on_floor = Place {
            x: 30.0,
            z: 100.0,
            turn: 0.5,
            floor: Some(crate::protocol::Floor::Office),
        };
        let palm = state
            .room_buy(&room_buy("a", "i1", "greenery.palm", on_floor))
            .unwrap();
        let text = serde_json::to_value(state.answer("b", T0)).unwrap();
        assert_eq!(
            text["roomItems"][0],
            json!({ "id": palm, "item": "greenery.palm", "owner": "a", "place": { "x": 30.0, "z": 100.0, "turn": 0.5, "floor": "office" } })
        );
        let read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.room_items, state.room_items, "the floor is saved");

        // Moved to the lounge, it says no floor.
        state
            .room_place(&room_place("a", "i1", palm, Some(spot(1.0, 2.0, 0.0))), T0)
            .unwrap();
        let text = serde_json::to_value(state.answer("b", T0)).unwrap();
        assert_eq!(
            text["roomItems"][0]["place"],
            json!({ "x": 1.0, "z": 2.0, "turn": 0.0 })
        );
    }

    #[test]
    fn the_scene_is_saved_and_a_file_without_it_reads_the_defaults() {
        use crate::scene::{ThemeChoice, VisitorRule};
        let mut state = State::default();
        state.set_scene(
            Scene {
                theme: ThemeChoice::NewYear,
                visitor: VisitorRule {
                    name: "Ada".into(),
                    days: vec![1, 3],
                    from: 10,
                    until: 12,
                    talk_minutes: 10,
                },
                gifts: false,
                music: true,
                carry: false,
            },
            T0,
        );
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            text["scene"],
            json!({ "theme": "newyear", "visitor": { "name": "Ada", "days": [1, 3], "from": 10, "until": 12, "talkMinutes": 10 }, "gifts": false, "music": true, "carry": false })
        );
        let mut read = State::from_file(&bytes).unwrap();
        assert_eq!(read.scene(), state.scene());
        assert_eq!(read.admin_view(T0, day("2026-12-08")).scene, *state.scene());

        let old = State::from_file(br#"{"schemaVersion":1,"people":{}}"#).unwrap();
        assert_eq!(*old.scene(), Scene::default());
        // A file edited by hand is read as a scene that can be.
        let edited = br#"{"schemaVersion":1,"scene":{"theme":"spring","visitor":{"name":" Ada ","days":[9,2],"from":20,"until":8}}}"#;
        let edited = State::from_file(edited).unwrap();
        let scene = edited.scene();
        assert_eq!(scene.theme, ThemeChoice::Auto);
        assert_eq!(scene.visitor.name, "Ada");
        assert_eq!(scene.visitor.days, [2]);
        assert_eq!((scene.visitor.from, scene.visitor.until), (0, 0));
    }

    fn send(user: &str, install: &str, to: &str, item: &str) -> SendGift {
        SendGift {
            user: user.into(),
            install: install.into(),
            to: to.into(),
            item: item.into(),
        }
    }

    /// A presence of each of `users` at `now` that changes nothing else, so they are at their desks.
    fn at_desks(state: &mut State, users: &[&str], now: u64) {
        for user in users {
            state.presence(
                &presence(user, &user.to_uppercase(), "i1", "idle", json!({})),
                now,
                day("2026-12-08"),
            );
        }
    }

    /// `a`, `c`, `d` and `e` with plenty of tokens and `b` with none, all at their desks at `T0`.
    fn office_of_five() -> State {
        let mut state = office_with_two();
        let plenty = json!({ "2026-12-08": { "input": 10_000_000_000u64, "output": 0 } });
        for user in ["c", "d", "e"] {
            let name = user.to_uppercase();
            state.presence(
                &presence(user, &name, "i1", "idle", plenty.clone()),
                T0,
                day("2026-12-08"),
            );
        }
        state
    }

    /// Seconds from a gift's start to its end, the robot back where it came from.
    fn whole(lasts: u64) -> u64 {
        (GIFT_LEAD_SECONDS + lasts + GIFT_TAIL_SECONDS) * 1000
    }

    #[test]
    fn a_gift_is_paid_queued_for_its_desk_and_seen_by_everyone() {
        let mut state = office_of_five();
        let price = state.catalog().item("gift.tea").unwrap().price;
        let before = state.changes();
        let tea = state.gift(&send("a", "i1", "b", "gift.tea"), T0).unwrap();
        assert!(state.changes() > before);
        assert_eq!(
            tea,
            Gift {
                id: 1,
                item: "gift.tea".into(),
                from: "a".into(),
                to: "b".into(),
                start: T0,
                lasts: 180,
                tokens: price / 2,
            }
        );
        assert_eq!(tea.end(), T0 + whole(180));
        let shop = state.shop_for("a");
        assert_eq!(shop.wallet.spent, price);
        assert_eq!(shop.wallet.balance, earned(&state, "a") - price);
        assert_eq!(shop.wallet.received, 0, "the sender gets nothing back");
        assert!(shop.owned.is_empty(), "a gift is never owned");

        // The next gift to the same desk starts when the one before it ends; one to another desk now.
        let simit = state
            .gift(&send("c", "i1", "b", "gift.simit"), T0 + 1_000)
            .unwrap();
        assert_eq!((simit.id, simit.start), (2, tea.end()));
        let cake = state
            .gift(&send("d", "i1", "b", "gift.cake"), T0 + 2_000)
            .unwrap();
        assert_eq!(cake.start, simit.end());
        let latte = state
            .gift(&send("a", "i1", "c", "gift.latte"), T0 + 3_000)
            .unwrap();
        assert_eq!((latte.id, latte.start, latte.lasts), (4, T0 + 3_000, 240));

        // Everyone sees every gift under way, in the order of their ids.
        let answer = state.answer("e", T0 + 3_000);
        assert_eq!(
            answer.gifts,
            Some(vec![tea.clone(), simit, cake, latte.clone()])
        );
        let text = serde_json::to_value(&answer).unwrap();
        assert_eq!(
            text["gifts"][0],
            json!({
                "id": 1, "item": "gift.tea", "from": "a", "to": "b", "start": T0, "lasts": 180,
                "tokens": price / 2,
            })
        );
        assert_eq!(
            text["shop"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == "gift.tea")
                .unwrap(),
            &json!({ "id": "gift.tea", "slot": "drink", "area": "gift", "price": price, "lasts": 180 })
        );

        // `lasts` is the catalog's when it was sent: a cheaper catalog later changes no gift under way.
        state.set_catalog(Catalog::built_in(1));
        assert_eq!(state.gifts_at(T0 + 3_000)[0].lasts, 180);
    }

    /// A gift of the shop at `price`, for the tests of what a gift brings its recipient.
    fn gift_at(id: &str, price: u64) -> Item {
        Item {
            id: id.into(),
            slot: "drink".into(),
            area: Area::Gift,
            price,
            lasts: Some(60),
            ..Item::default()
        }
    }

    #[test]
    fn half_a_gifts_price_goes_to_the_one_it_is_for() {
        let mut items = Catalog::built_in(100).items().to_vec();
        items.push(gift_at("gift.odd", 1_000_001));
        let mut state = office_of_five();
        state.set_catalog(Catalog::of(items));
        let ranking = state.ranking("2026-12-08", "2026-12-08");
        let counted_of = |state: &State| {
            state
                .wallet("b")
                .map(|wallet| wallet.counted.clone())
                .unwrap_or_default()
        };
        let counted = counted_of(&state);

        let odd = state.gift(&send("a", "i1", "b", "gift.odd"), T0).unwrap();
        // The sender pays it all; the one it is for gets half, rounded down, at once.
        assert_eq!(odd.tokens, 500_000);
        let a = state.shop_for("a").wallet;
        assert_eq!(a.spent, 1_000_001);
        assert_eq!(a.balance, earned(&state, "a") - 1_000_001);
        assert_eq!(a.received, 0);
        let b = state.shop_for("b").wallet;
        assert_eq!(
            b,
            WalletView {
                earned: 0,
                spent: 0,
                balance: 500_000,
                received: 500_000,
            }
        );
        // Gifts are never usage: what counted and the leaderboard stay as they were.
        assert_eq!(state.ranking("2026-12-08", "2026-12-08"), ranking);
        assert_eq!(counted_of(&state), counted);
        assert_eq!(state.wallet("b").unwrap().earned_in_all(), 0);

        // What came with a gift is spent like any other token.
        let mut cheap = Catalog::built_in(100).items().to_vec();
        cheap.push(gift_at("gift.sip", 400_000));
        state.set_catalog(Catalog::of(cheap));
        let sip = state
            .gift(&send("b", "i1", "c", "gift.sip"), T0 + 1)
            .unwrap();
        assert_eq!(sip.tokens, 200_000);
        let b = state.shop_for("b").wallet;
        assert_eq!(
            (b.spent, b.balance, b.received),
            (400_000, 100_000, 500_000)
        );
        assert_eq!(state.wallet("c").unwrap().received, 200_000);
        let text = serde_json::to_value(state.shop_for("b")).unwrap();
        assert_eq!(
            text["wallet"],
            json!({ "earned": 0, "spent": 400_000, "balance": 100_000, "received": 500_000 })
        );
    }

    #[test]
    fn a_recipient_without_a_wallet_gets_one_and_a_free_gift_brings_nothing() {
        let mut items = Catalog::built_in(100).items().to_vec();
        items.push(gift_at("gift.water", 0));
        let mut state = office_of_five();
        state.set_catalog(Catalog::of(items));
        state.wallets.remove("b");
        state.wallets.remove("e");

        // Free: nothing for the one it is for, no wallet made for them, no `tokens` in the record.
        let water = state.gift(&send("a", "i1", "b", "gift.water"), T0).unwrap();
        assert_eq!(water.tokens, 0);
        assert!(state.wallet("b").is_none());
        let text = serde_json::to_value(&water).unwrap();
        assert!(text.get("tokens").is_none(), "{text}");
        assert_eq!(state.shop_for("b").wallet, WalletView::default());

        let tea = state.gift(&send("c", "i1", "e", "gift.tea"), T0).unwrap();
        let price = state.catalog().item("gift.tea").unwrap().price;
        assert_eq!(tea.tokens, price / 2);
        let wallet = state.wallet("e").expect("made with the gift");
        assert_eq!(
            (wallet.received, wallet.earned, wallet.spent),
            (price / 2, 0, 0)
        );
        assert_eq!(wallet.balance(), price / 2);
    }

    #[test]
    fn received_tokens_are_saved_and_a_wallet_without_them_is_written_as_before() {
        let mut state = office_of_five();
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            text["wallets"]["a"].get("received").is_none(),
            "none received, no key: the same bytes as before them"
        );
        let tea = state.gift(&send("a", "i1", "c", "gift.tea"), T0).unwrap();
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(text["wallets"]["c"]["received"], tea.tokens);
        assert!(text["wallets"]["a"].get("received").is_none());
        assert_eq!(text["gifts"][0]["tokens"], tea.tokens);
        let read = State::from_file(&bytes).unwrap();
        assert_eq!(read.wallets, state.wallets);
        assert_eq!(read.gifts, [tea]);
        // A file from before gifts brought tokens reads, with none.
        let old = State::from_file(
            br#"{"schemaVersion":1,"wallets":{"a":{"earned":10,"spent":4}},"gifts":[{"id":1,"item":"gift.tea","from":"a","to":"b","start":1,"lasts":180}]}"#,
        )
        .unwrap();
        let wallet = old.wallet("a").unwrap();
        assert_eq!((wallet.received, wallet.balance()), (0, 6));
        assert_eq!(old.gifts[0].tokens, 0);
    }

    #[test]
    fn what_the_admin_takes_reaches_tokens_that_came_with_gifts() {
        let wallet = Wallet {
            earned: 100,
            granted: 20,
            taken: 150,
            received: 50,
            spent: 10,
            ..Wallet::default()
        };
        // 100 + 20 + 50 - 150 - 10.
        assert_eq!(wallet.balance(), 10);
        assert_eq!(
            wallet.earned_in_all(),
            0,
            "what counted alone, as before gifts"
        );
        let plain = Wallet {
            earned: 100,
            granted: 20,
            taken: 30,
            spent: 10,
            ..Wallet::default()
        };
        assert_eq!(plain.balance(), plain.earned_in_all() - plain.spent);
    }

    #[test]
    fn every_refusal_of_a_gift_comes_in_its_order() {
        let mut state = office_of_five();
        let tea = |user: &str, to: &str| send(user, "i1", to, "gift.tea");
        assert_eq!(
            state.gift(&send("a", "nope", "b", "gift.tea"), T0),
            Err(Refusal::UnknownInstall)
        );
        // Shut out or silenced by the admin.
        state.standings.insert(
            "a".into(),
            Standing {
                banned: true,
                ..Standing::default()
            },
        );
        assert_eq!(state.gift(&tea("a", "b"), T0), Err(Refusal::Banned));
        state.standings.insert(
            "a".into(),
            Standing {
                muted: true,
                ..Standing::default()
            },
        );
        assert_eq!(state.gift(&tea("a", "b"), T0), Err(Refusal::Muted));
        state.standings.remove("a");
        // Turned off by the admin: nothing else is asked.
        state.scene.gifts = false;
        assert_eq!(state.gift(&tea("a", "a"), T0), Err(Refusal::GiftsOff));
        state.scene.gifts = true;
        assert_eq!(
            state.gift(&send("a", "i1", "b", "gift.gold"), T0),
            Err(Refusal::UnknownItem)
        );
        assert_eq!(
            state.gift(&send("a", "i1", "b", "lamp.arm"), T0),
            Err(Refusal::WrongArea)
        );
        assert_eq!(
            state.gift(&tea("a", "nobody"), T0),
            Err(Refusal::UnknownPerson)
        );
        assert_eq!(state.gift(&tea("a", "a"), T0), Err(Refusal::SelfGift));
        // Nobody to pay with: asked last, after everything about the one it is for.
        assert_eq!(
            state.gift(&tea("b", "nobody"), T0),
            Err(Refusal::UnknownPerson)
        );
        assert_eq!(state.gift(&tea("b", "a"), T0), Err(Refusal::NotEnough));
        assert!(
            state.wallet("b").is_none_or(|wallet| wallet.spent == 0),
            "nothing was spent"
        );

        state.gift(&tea("a", "b"), T0).unwrap();
        assert_eq!(
            state.gift(&tea("a", "b"), T0 + 1),
            Err(Refusal::AlreadySent)
        );
        state.gift(&tea("c", "b"), T0 + 2).unwrap();
        state.gift(&tea("d", "b"), T0 + 3).unwrap();
        assert_eq!(state.gift(&tea("e", "b"), T0 + 4), Err(Refusal::DeskFull));
        // Three sent in ten minutes is as many as one person sends that fast.
        state.gift(&tea("a", "c"), T0 + 5).unwrap();
        state.gift(&tea("a", "d"), T0 + 6).unwrap();
        assert_eq!(state.gift(&tea("a", "e"), T0 + 7), Err(Refusal::TooFast));
        assert_eq!(state.gifts.len(), 5, "no refusal sent anything");
    }

    #[test]
    fn an_admins_own_gift_is_only_an_admins_and_free() {
        let mut items = Catalog::built_in(100).items().to_vec();
        items.push(Item {
            id: "gift.crown".into(),
            slot: "food".into(),
            area: Area::Gift,
            price: 0,
            lasts: Some(60),
            only: Some(crate::catalog::Only::Admin),
            ..Item::default()
        });
        let mut state = office_of_five();
        state.set_catalog(Catalog::of(items));
        assert_eq!(
            state.gift(&send("b", "i1", "a", "gift.crown"), T0),
            Err(Refusal::AdminOnly)
        );
        state.admins.insert("b".into());
        let crown = state.gift(&send("b", "i1", "a", "gift.crown"), T0).unwrap();
        assert_eq!(crown.lasts, 60);
        assert_eq!(state.wallet("b").unwrap().spent, 0, "with no tokens at all");
    }

    #[test]
    fn a_gift_is_only_for_someone_at_their_desk() {
        let mut state = office_of_five();
        let tea = |to: &str| send("a", "i1", to, "gift.tea");
        // Away from the computer: the figure is not at the desk.
        state.presence(
            &with(plain("b", "i1", "idle"), json!({ "awaySeconds": 900 })),
            T0,
            day("2026-12-08"),
        );
        assert_eq!(state.gift(&tea("b"), T0), Err(Refusal::NotHere));
        // Back at it.
        state.presence(
            &with(plain("b", "i1", "idle"), json!({})),
            T0 + 1,
            day("2026-12-08"),
        );
        state.gift(&tea("b"), T0 + 1).unwrap();
        // Out of the room: no install of theirs online any more.
        let later = T0 + ONLINE_MS + 10;
        at_desks(&mut state, &["a"], later);
        assert_eq!(state.gift(&tea("c"), later), Err(Refusal::NotHere));
        // Gone, with only a wallet left: known, but not here.
        at_desks(&mut state, &["d"], later);
        state.leave("d", "i1", later);
        assert!(state.wallet("d").is_some());
        assert_eq!(state.gift(&tea("d"), later), Err(Refusal::NotHere));
        // Shut out by the admin: not here, whatever their app says.
        at_desks(&mut state, &["e"], later);
        state.standings.insert(
            "e".into(),
            Standing {
                banned: true,
                ..Standing::default()
            },
        );
        assert_eq!(state.gift(&tea("e"), later), Err(Refusal::NotHere));
    }

    #[test]
    fn someone_whose_agent_works_while_they_are_away_still_sits_at_the_desk() {
        let mut state = office_of_five();
        state.presence(
            &with(plain("b", "i1", "working"), json!({ "awaySeconds": 900 })),
            T0,
            day("2026-12-08"),
        );
        // The room draws them at the desk: working, with `away` on their row.
        let answer = state.answer("a", T0);
        let b = row(&answer, "b").unwrap();
        assert_eq!(b.state, RoomState::Working);
        assert!(b.away.is_some());
        state.gift(&send("a", "i1", "b", "gift.tea"), T0).unwrap();

        // The turn over and still away: now the chair is empty.
        state.presence(
            &with(plain("b", "i1", "idle"), json!({ "awaySeconds": 960 })),
            T0 + 1,
            day("2026-12-08"),
        );
        assert_eq!(
            state.gift(&send("c", "i1", "b", "gift.tea"), T0 + 1),
            Err(Refusal::NotHere)
        );
    }

    #[test]
    fn a_finished_gift_is_dropped_and_the_desk_takes_the_next_at_once() {
        let mut state = office_of_five();
        let tea = state.gift(&send("a", "i1", "b", "gift.tea"), T0).unwrap();
        let end = tea.end();
        assert_eq!(state.answer("c", end - 1).gifts.unwrap().len(), 1);
        assert_eq!(
            state.answer("c", end).gifts,
            Some(Vec::new()),
            "over at its end"
        );
        assert_eq!(state.gifts.len(), 1, "the answer only leaves it out");
        let text = serde_json::to_value(state.answer("c", end)).unwrap();
        assert_eq!(text["gifts"], json!([]));

        // The same sender again, now that theirs is finished, and the desk free: it starts now.
        at_desks(&mut state, &["a", "b"], end);
        let again = state
            .gift(&send("a", "i1", "b", "gift.ayran"), end)
            .unwrap();
        assert_eq!((again.id, again.start), (2, end));
        assert_eq!(state.gifts, [again], "the finished one is gone");
    }

    #[test]
    fn the_limits_on_sending_slide() {
        let mut state = office_of_five();
        let tea = |to: &str| send("a", "i1", to, "gift.tea");
        state.gift(&tea("b"), T0).unwrap();
        at_desks(&mut state, &["a", "c"], T0 + 60_000);
        state.gift(&tea("c"), T0 + 60_000).unwrap();
        at_desks(&mut state, &["a", "d"], T0 + 120_000);
        state.gift(&tea("d"), T0 + 120_000).unwrap();
        at_desks(&mut state, &["a", "e"], T0 + 130_000);
        assert_eq!(state.gift(&tea("e"), T0 + 130_000), Err(Refusal::TooFast));
        // Ten minutes after the first, it no longer counts.
        let later = T0 + GIFT_RATE_WINDOW_MS;
        at_desks(&mut state, &["a", "e"], later - 1);
        assert_eq!(state.gift(&tea("e"), later - 1), Err(Refusal::TooFast));
        at_desks(&mut state, &["a", "e"], later);
        state.gift(&tea("e"), later).unwrap();

        // Fifteen in a day, each an hour apart, the last just now.
        let now = T0 + 2 * GIFT_DAY_MS;
        let hour = 3_600_000;
        state.gift_sends.insert(
            "a".into(),
            (0..GIFTS_A_DAY as u64)
                .map(|n| now - 1 - n * hour)
                .collect(),
        );
        // None in the last ten minutes, so the day is what stops it.
        at_desks(&mut state, &["a", "b"], now + 15 * 60_000);
        assert_eq!(
            state.gift(&tea("b"), now + 15 * 60_000),
            Err(Refusal::GiftLimit)
        );
        // Once the oldest is a day old, one more may go.
        let oldest = now - 1 - (GIFTS_A_DAY as u64 - 1) * hour;
        let next_day = oldest + GIFT_DAY_MS;
        at_desks(&mut state, &["a", "b"], next_day - 1);
        assert_eq!(state.gift(&tea("b"), next_day - 1), Err(Refusal::GiftLimit));
        at_desks(&mut state, &["a", "b"], next_day);
        state.gift(&tea("b"), next_day).unwrap();
        assert_eq!(
            state.gift_sends["a"].len(),
            GIFTS_A_DAY,
            "the send a day old was forgotten, the new one kept"
        );
    }

    #[test]
    fn gifts_are_saved_and_ids_are_never_given_twice() {
        let mut state = office_of_five();
        let tea = state.gift(&send("a", "i1", "b", "gift.tea"), T0).unwrap();
        let bytes = state.to_file();
        let text: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(text["gifts"][0]["item"], "gift.tea");
        assert_eq!(text["nextGift"], 2);
        assert_eq!(text["giftSends"], json!({ "a": [T0] }));
        let mut read = State::from_file(&bytes).unwrap();
        assert_eq!(read.gifts, [tea.clone()]);
        assert_eq!(read.gift_sends, state.gift_sends);
        assert_eq!(
            read.gifts_at(T0),
            [tea.clone()],
            "under way after a restart"
        );

        // Every gift finished and dropped before a save: the counter still goes on.
        read.forget_old_gifts(tea.end());
        assert!(read.gifts.is_empty());
        let mut again = State::from_file(&read.to_file()).unwrap();
        again.people = state.people.clone();
        again.wallets = state.wallets.clone();
        let next = again
            .gift(&send("c", "i1", "b", "gift.ayran"), T0 + 1)
            .unwrap();
        assert_eq!(next.id, 2);

        // Sends a day old are dropped too.
        let mut old = State::default();
        old.gift_sends
            .insert("a".into(), vec![T0, T0 + GIFT_DAY_MS]);
        old.forget_old_gifts(T0 + GIFT_DAY_MS);
        assert_eq!(old.gift_sends["a"], [T0 + GIFT_DAY_MS]);
        old.forget_old_gifts(T0 + 2 * GIFT_DAY_MS);
        assert!(old.gift_sends.is_empty());

        // A counter behind the ids (edited by hand) still never gives one twice, and a file from
        // before gifts reads with none.
        let edited = br#"{"schemaVersion":1,"gifts":[{"id":7,"item":"gift.tea","from":"a","to":"b","start":1,"lasts":180}],"nextGift":3}"#;
        assert_eq!(State::from_file(edited).unwrap().next_gift, 8);
        let older = State::from_file(br#"{"schemaVersion":1,"people":{}}"#).unwrap();
        assert!(older.gifts.is_empty() && older.gift_sends.is_empty());
        assert_eq!(older.next_gift, 1);
    }

    #[test]
    fn gifts_are_left_out_of_the_answer_while_the_admin_turns_them_off() {
        let mut state = office_of_five();
        state.gift(&send("a", "i1", "b", "gift.tea"), T0).unwrap();
        state.set_scene(
            Scene {
                gifts: false,
                ..Scene::default()
            },
            T0,
        );
        let answer = state.answer("c", T0);
        assert_eq!(answer.gifts, None);
        let text = serde_json::to_value(&answer).unwrap();
        assert!(text.get("gifts").is_none());
        assert_eq!(
            state.gift(&send("c", "i1", "b", "gift.tea"), T0),
            Err(Refusal::GiftsOff)
        );
        state.set_scene(Scene::default(), T0);
        assert_eq!(state.answer("c", T0).gifts.unwrap().len(), 1);
    }

    #[test]
    fn a_gift_is_never_bought_put_on_placed_or_arranged() {
        let mut state = office_of_five();
        assert_eq!(
            state.buy(&buy("a", "i1", "gift.tea")),
            Err(Refusal::WrongArea)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "drink", Some("gift.tea"))),
            Err(Refusal::UnknownSlot)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "food", Some("gift.simit"))),
            Err(Refusal::UnknownSlot)
        );
        assert_eq!(
            state.equip(&equip("a", "i1", "food", None)),
            Err(Refusal::UnknownSlot)
        );
        assert_eq!(
            state.room_buy(&room_buy("a", "i1", "gift.cake", spot(1.0, 1.0, 0.0))),
            Err(Refusal::WrongArea)
        );
        assert_eq!(
            state.arrange(&arrange("a", "i1", &[("food", 0.0, 0.0, 0.0)])),
            Err(Refusal::UnknownSlot)
        );
        assert_eq!(state.shop_for("a").wallet.spent, 0);
    }
}
