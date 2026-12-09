//! Everything the server knows, and the rules of docs/desktop/OFFICE.md applied to it: who is in the
//! room and in which state, each install's token totals per day, and the daily leaderboard snapshot.
//!
//! No method here reads a clock. Each takes the moment (`now`, milliseconds since the Unix epoch) and
//! the server's calendar day (`today`) from its caller, so tests drive time without sleeping and one
//! request sees one moment throughout.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::Span;
use serde::{Deserialize, Serialize};

use crate::protocol::{day_key, InstallState, Presence, Usage, PROTOCOL};

/// How long after its last presence an install still counts as in the room.
pub const ONLINE_MS: u64 = 45_000;
/// A person not seen for this long is left out of `people` (kept in the data).
pub const LISTED_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// Days of usage kept, counted back from today; older days are dropped from storage.
pub const KEEP_DAYS: i64 = 62;
/// How many days after today a usage day may be: a client a few time zones east is already on
/// tomorrow. A later day could never be ranked and would only grow the file, so it is ignored.
pub const AHEAD_DAYS: i64 = 1;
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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOut<'a> {
    schema_version: u32,
    people: &'a BTreeMap<String, Person>,
    snapshot: &'a Option<Snapshot>,
}

/// The whole state of the office.
#[derive(Debug, Default)]
pub struct State {
    people: BTreeMap<String, Person>,
    snapshot: Option<Snapshot>,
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
            changes: 0,
        })
    }

    /// The bytes of `office.json`.
    pub fn to_file(&self) -> Vec<u8> {
        let file = FileOut {
            schema_version: SCHEMA_VERSION,
            people: &self.people,
            snapshot: &self.snapshot,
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
        joined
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

    /// Drops usage days older than `KEEP_DAYS` before today.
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

    /// The answer to a presence of `caller`: the room, and the leaderboard masked for them.
    pub fn answer(&mut self, caller: &str, now: u64) -> PresenceAnswer {
        self.refresh_all(now);
        let mut people: Vec<RoomRow> = self
            .people
            .iter()
            .filter(|(_, person)| now.saturating_sub(person.last_seen()) <= LISTED_MS)
            .map(|(id, person)| RoomRow {
                id: id.clone(),
                name: person.name.clone(),
                state: person.state,
                since: person.since,
                you: (id == caller).then_some(true),
            })
            .collect();
        people.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        PresenceAnswer {
            protocol: PROTOCOL,
            now,
            every: EVERY_SECONDS,
            people,
            leaderboard: self.leaderboard_for(caller),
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
                    listed: now.saturating_sub(person.last_seen()) <= LISTED_MS,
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
}
