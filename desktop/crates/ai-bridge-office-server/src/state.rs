//! Everything the server knows, and the rules of docs/desktop/OFFICE.md applied to it: who is in the
//! room and in which state, each install's token totals per day, the daily leaderboard snapshot, and
//! each person's wallet and desk in the shop, and the look each person chose.
//!
//! No method here reads a clock. Each takes the moment (`now`, milliseconds since the Unix epoch) and
//! the server's calendar day (`today`) from its caller, so tests drive time without sleeping and one
//! request sees one moment throughout.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::Span;
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Item};
use crate::protocol::{
    day_key, Buy, Equip, InstallState, Look, Presence, UpdateLook, Usage, PROTOCOL,
};
use crate::protocol::{Arrange, Arrangement};

/// How long after its last presence an install still counts as in the room.
pub const ONLINE_MS: u64 = 45_000;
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
    fn current_state(&self, now: u64) -> RoomState {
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
    /// Per slot, the owned item on the desk. A slot without one shows the desk as it was.
    #[serde(default)]
    pub equipped: BTreeMap<String, String>,
}

impl Wallet {
    pub fn balance(&self) -> u64 {
        self.earned.saturating_sub(self.spent)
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
    Owned,
    NotOwned,
    NotEnough,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::UnknownInstall => "unknownInstall",
            Refusal::UnknownItem => "unknownItem",
            Refusal::UnknownSlot => "unknownSlot",
            Refusal::WrongSlot => "wrongSlot",
            Refusal::Owned => "owned",
            Refusal::NotOwned => "notOwned",
            Refusal::NotEnough => "notEnough",
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Refusal::UnknownInstall => "this install is not in the room; send a presence first",
            Refusal::UnknownItem => "no such item in this server's shop",
            Refusal::UnknownSlot => "no such slot in this server's shop",
            Refusal::WrongSlot => "the item goes in another slot",
            Refusal::Owned => "the item is already yours",
            Refusal::NotOwned => "the item is not yours",
            Refusal::NotEnough => "not enough tokens to spend",
        }
    }
}

/// A wallet as its owner sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct WalletView {
    pub earned: u64,
    pub spent: u64,
    pub balance: u64,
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
    /// How many days back tokens go into a wallet.
    pub credit_days: i64,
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
    /// Their wallet: what they can spend, what they spent and how many things they own.
    pub balance: u64,
    pub spent: u64,
    pub owned: usize,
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
}

/// The whole state of the office.
#[derive(Debug, Default)]
pub struct State {
    people: BTreeMap<String, Person>,
    snapshot: Option<Snapshot>,
    /// Per person, kept when they leave.
    wallets: BTreeMap<String, Wallet>,
    /// Per person, the look they chose; kept when they leave.
    looks: BTreeMap<String, Look>,
    /// Per person, where they put the things on their desk; kept when they leave.
    arrangements: BTreeMap<String, Arrangement>,
    /// Per person, their seat in the room. Kept when they leave or are no longer listed, so they get
    /// it back when they return, unless someone listed sits there by then.
    seats: BTreeMap<String, u32>,
    /// What the shop sells; not saved, it comes with the build and `--price-percent`.
    catalog: Catalog,
    /// Counts changes, so the writer knows whether there is something to save.
    changes: u64,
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
        Ok(State {
            people: file.people,
            snapshot: file.snapshot,
            wallets: file.wallets,
            looks: file.looks,
            arrangements: file.arrangements,
            seats: file.seats,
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
                }
            });
        if install.state != presence.state {
            install.state = presence.state;
            install.state_since = now;
        }
        install.last_seen = now;
        install.app.clone_from(&presence.app);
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
        if days.iter().any(|(_, tokens)| *tokens > 0) {
            let wallet = self.wallets.entry(presence.user.clone()).or_default();
            for (key, tokens) in days {
                let credited = wallet.credited.entry(key).or_insert(0);
                if tokens > *credited {
                    wallet.earned = wallet.earned.saturating_add(tokens - *credited);
                    *credited = tokens;
                }
            }
        }
        self.take_seat(&presence.user, now);
        joined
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

    /// Buys an item for the caller's tokens and puts it on their desk.
    pub fn buy(&mut self, buy: &Buy) -> Result<(), Refusal> {
        if !self.knows(&buy.user, &buy.install) {
            return Err(Refusal::UnknownInstall);
        }
        let item = self
            .catalog
            .item(&buy.item)
            .cloned()
            .ok_or(Refusal::UnknownItem)?;
        let Some(wallet) = self.wallets.get_mut(&buy.user) else {
            return Err(Refusal::NotEnough);
        };
        if wallet.owned.contains(&item.id) {
            return Err(Refusal::Owned);
        }
        if wallet.balance() < item.price {
            return Err(Refusal::NotEnough);
        }
        wallet.spent = wallet.spent.saturating_add(item.price);
        wallet.owned.insert(item.id.clone());
        wallet.equipped.insert(item.slot, item.id);
        self.changes += 1;
        Ok(())
    }

    /// Puts an owned item on the caller's desk, or takes a slot's item off.
    pub fn equip(&mut self, equip: &Equip) -> Result<(), Refusal> {
        if !self.knows(&equip.user, &equip.install) {
            return Err(Refusal::UnknownInstall);
        }
        if !self.catalog.has_slot(&equip.slot) {
            return Err(Refusal::UnknownSlot);
        }
        let Some(id) = &equip.item else {
            let taken_off = self
                .wallets
                .get_mut(&equip.user)
                .is_some_and(|wallet| wallet.equipped.remove(&equip.slot).is_some());
            if taken_off {
                self.changes += 1;
            }
            return Ok(());
        };
        let item = self.catalog.item(id).ok_or(Refusal::UnknownItem)?;
        if item.slot != equip.slot {
            return Err(Refusal::WrongSlot);
        }
        let wallet = self
            .wallets
            .get_mut(&equip.user)
            .filter(|wallet| wallet.owned.contains(id))
            .ok_or(Refusal::NotOwned)?;
        if wallet.equipped.get(&equip.slot) != Some(id) {
            wallet.equipped.insert(equip.slot.clone(), id.clone());
            self.changes += 1;
        }
        Ok(())
    }

    /// Keeps the caller's new look, or with an empty one forgets theirs.
    pub fn update_look(&mut self, update: &UpdateLook) -> Result<(), Refusal> {
        if !self.knows(&update.user, &update.install) {
            return Err(Refusal::UnknownInstall);
        }
        let changed = if update.look.is_empty() {
            self.looks.remove(&update.user).is_some()
        } else if self.looks.get(&update.user) == Some(&update.look) {
            false
        } else {
            self.looks.insert(update.user.clone(), update.look.clone());
            true
        };
        if changed {
            self.changes += 1;
        }
        Ok(())
    }

    /// The look `caller` chose, empty when none.
    pub fn look_of(&self, caller: &str) -> Look {
        self.looks.get(caller).cloned().unwrap_or_default()
    }

    /// Keeps where the caller put the things on their desk, or with an empty arrangement puts them back
    /// in their standard places. Every slot must be one the shop sells for.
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

    /// The shop as `caller` sees it.
    pub fn shop_for(&self, caller: &str) -> ShopView {
        let wallet = self.wallets.get(caller);
        ShopView {
            items: self.catalog.items().to_vec(),
            wallet: wallet.map_or_else(WalletView::default, |wallet| WalletView {
                earned: wallet.earned,
                spent: wallet.spent,
                balance: wallet.balance(),
            }),
            owned: wallet.map_or_else(Vec::new, |wallet| wallet.owned.iter().cloned().collect()),
            equipped: wallet.map_or_else(BTreeMap::new, |wallet| wallet.equipped.clone()),
            credit_days: CREDIT_DAYS,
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
        self.changes += 1;
        let made_for = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| crate::protocol::parse_day(&snapshot.made_for));
        if let Some(made_for) = made_for {
            self.snapshot = Some(self.compute_snapshot(made_for, now));
        }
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

    /// Every person with more than zero tokens between `from` and `to` (both included).
    fn ranking(&self, from: &str, to: &str) -> Vec<Ranked> {
        rank(
            self.people
                .iter()
                .map(|(id, person)| {
                    (
                        id.clone(),
                        person.name.clone(),
                        person.tokens_between(from, to),
                    )
                })
                .collect(),
        )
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
                desk: self
                    .wallets
                    .get(id)
                    .filter(|wallet| !wallet.equipped.is_empty())
                    .map(|wallet| wallet.equipped.clone()),
                look: self.looks.get(id).cloned(),
                arrangement: self.arrangements.get(id).cloned(),
                // `seat_everyone` above gave everyone listed a seat.
                seat: self.seats.get(id).copied().unwrap_or_default(),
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
        let mut people: Vec<AdminPerson> = self
            .people
            .iter()
            .map(|(id, person)| {
                let wallet = self.wallets.get(id);
                let today_usage = person
                    .installs
                    .values()
                    .filter_map(|install| install.usage.get(&key))
                    .fold(Usage::default(), |sum, usage| Usage {
                        input: sum.input.saturating_add(usage.input),
                        output: sum.output.saturating_add(usage.output),
                    });
                AdminPerson {
                    id: id.clone(),
                    name: person.name.clone(),
                    state: person.state,
                    since: person.since,
                    first_seen: person.first_seen,
                    last_seen: person.last_seen(),
                    listed: is_listed(person, now),
                    today_usage,
                    installs: person
                        .installs
                        .iter()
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
                    owned: wallet.map_or(0, |wallet| wallet.owned.len()),
                }
            })
            .collect();
        people.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        AdminView {
            protocol: PROTOCOL,
            now,
            today: key.clone(),
            people,
            today_ranking: self.ranking(&key, &key),
            leaderboard: self.snapshot.clone(),
        }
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
fn shift(date: Date, days: i64) -> Date {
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
        assert_eq!(state.snapshot().unwrap().periods.day[0].tokens, 100);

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
        }
    }

    fn equip(user: &str, install: &str, slot: &str, item: Option<&str>) -> Equip {
        Equip {
            user: user.into(),
            install: install.into(),
            slot: slot.into(),
            item: item.map(str::to_owned),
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
        assert_eq!(shop.items.len(), state.catalog().items().len());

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
}
