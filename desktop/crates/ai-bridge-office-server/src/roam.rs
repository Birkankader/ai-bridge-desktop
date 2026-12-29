//! Walking about the office freely (docs/desktop/OFFICE.md, `POST /v1/roam`): someone gets up, walks
//! where they like, uses what stands there and carries the office's things to another place. While
//! they do their app says where their figure is a few times a second and is told where everyone else's
//! is; an app that only shows the room asks the same question without a place of its own.
//!
//! All of it is in memory only, like the chat: a walk is never written to `office.json`, and someone
//! whose app is not heard of for [`SILENT_MS`] sits at their desk again. The server keeps the numbers;
//! what is in the way and what can be done where is the app's.
//!
//! A thing in someone's hands is moved by nobody else until they put it down (`POST /v1/room/place`).
//! The office's admin decides whether everyone may carry its things or only who bought them.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::protocol::{self, MAX_OFFICE_X, MAX_OFFICE_Z, MAX_ROOM_X};
use crate::state::{Refusal, RoomItem, State};

/// Someone whose app has not said where they are for this long is at their desk again.
pub const SILENT_MS: u64 = 15_000;
/// How far outside the floor a figure may be: behind a wall the app draws a little further out.
const EDGE: f64 = 2.0;
/// How many things one person may move or turn on and off within [`HANDLE_WINDOW_MS`].
pub const HANDLE_COUNT: usize = 30;
pub const HANDLE_WINDOW_MS: u64 = 60 * 1000;
/// The most characters of a window's own mark, and of what someone does and where.
const MAX_TAB_CHARS: usize = 64;
const MAX_WORD_CHARS: usize = 96;

/// What someone does at a place: the app's word for it, where, and since when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Doing {
    pub kind: String,
    pub target: String,
    /// When they began, milliseconds since the Unix epoch, on the server's clock.
    pub since: u64,
}

/// Where someone's figure is, as their app says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    /// From the left wall of the desks' floor, on into the lounge, and from the back wall.
    pub x: f64,
    pub z: f64,
    /// Which way the figure looks, in radians.
    pub heading: f64,
    /// What they do, and where.
    pub doing: Option<(String, String)>,
    /// The thing of the office in their hands.
    pub carry: Option<u64>,
}

/// Someone who walks about, as everyone is told.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Roamer {
    /// The person id the room uses.
    pub id: String,
    pub x: f64,
    pub z: f64,
    pub heading: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doing: Option<Doing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carry: Option<u64>,
    /// When this changed last, milliseconds since the Unix epoch.
    pub at: u64,
}

/// Only finite numbers are ever kept (`parse_roam`; JSON has no others), so a roamer equals itself.
impl Eq for Roamer {}

/// What a `POST /v1/roam` says.
#[derive(Debug, Clone, PartialEq)]
pub enum Say {
    /// Only who else walks about is asked.
    Watch,
    /// The caller's figure is here; `start` when the walk begins in this window.
    Here { pose: Pose, start: bool },
    /// The figure is back at its desk.
    End,
}

/// A checked `POST /v1/roam`.
#[derive(Debug, Clone, PartialEq)]
pub struct Roam {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    /// The window that asks: of two of one person, the one that began to walk last is theirs.
    pub tab: String,
    pub say: Say,
}

/// A checked `POST /v1/room/switch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomSwitch {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub id: u64,
    pub on: bool,
}

/// `roam` of the presence answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoamView {
    /// Everyone who walks about now, the caller included, in the order of their ids.
    pub roamers: Vec<Roamer>,
    /// Whether everyone may carry the office's things, not only who bought them.
    pub carry: bool,
}

/// The answer to `POST /v1/roam`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoamAnswer {
    pub protocol: u64,
    pub now: u64,
    pub roamers: Vec<Roamer>,
    pub carry: bool,
    /// `true` when another window of the caller's walks now, so what this one said was not kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<bool>,
}

/// Someone who walks about, and what only the server needs to know of it.
#[derive(Debug)]
struct Walker {
    tab: String,
    /// When their app was heard of last.
    heard: u64,
    roamer: Roamer,
}

/// Everyone who walks about, in memory only.
#[derive(Debug, Default)]
pub struct Roaming {
    walkers: BTreeMap<String, Walker>,
    /// Per person, when they moved or switched each thing of the last [`HANDLE_WINDOW_MS`].
    handled: BTreeMap<String, Vec<u64>>,
}

impl Roaming {
    /// Drops everyone not heard of for [`SILENT_MS`].
    fn refresh(&mut self, now: u64) {
        self.walkers
            .retain(|_, walker| now.saturating_sub(walker.heard) < SILENT_MS);
    }

    fn list(&self) -> Vec<Roamer> {
        self.walkers
            .values()
            .map(|walker| walker.roamer.clone())
            .collect()
    }

    /// Who has the thing `id` in their hands.
    fn carrier(&self, id: u64) -> Option<&str> {
        self.walkers
            .iter()
            .find(|(_, walker)| walker.roamer.carry == Some(id))
            .map(|(user, _)| user.as_str())
    }

    /// Someone left the office, or was shut out.
    pub(crate) fn forget(&mut self, user: &str) {
        self.walkers.remove(user);
    }

    /// Counts one more thing `user` handles, or refuses it past [`HANDLE_COUNT`] a minute.
    fn handle(&mut self, user: &str, now: u64) -> Result<(), Refusal> {
        self.handled.retain(|_, times| {
            times.retain(|at| now.saturating_sub(*at) < HANDLE_WINDOW_MS);
            !times.is_empty()
        });
        let times = self.handled.entry(user.to_owned()).or_default();
        if times.len() >= HANDLE_COUNT {
            return Err(Refusal::TooFast);
        }
        times.push(now);
        Ok(())
    }
}

/// Whether a thing of the office is turned on and off: its lamps and lights, and the fireplace.
pub fn switches(item: &str) -> bool {
    item.starts_with("lighting.") || item == "furniture.fireplace"
}

/// The reason a request about walking or a thing of the office was refused, in English: the shop's,
/// but for `tooFast`, which here counts things handled rather than gifts.
pub fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::TooFast => "at most 30 things moved or switched a minute; wait a little",
        other => other.reason(),
    }
}

/// Reads and checks the body of `POST /v1/roam`: `tab`, and of `pose` (with `start`) and `end` at most
/// one. Places come back rounded to the millimetre. The error is the reason for the 400 answer.
pub fn parse_roam(body: &[u8]) -> Result<Roam, String> {
    let map = protocol::object(body)?;
    let user = protocol::user(map.get("user"))?;
    let install = protocol::install(map.get("install"))?;
    let tab = word(&map, "tab", MAX_TAB_CHARS)?;
    let start = flag(&map, "start")?;
    let end = flag(&map, "end")?;
    let pose = match map.get("pose") {
        None | Some(Value::Null) => None,
        Some(Value::Object(fields)) => Some(pose(fields)?),
        Some(_) => return Err("pose: must be an object with x, z and heading".to_string()),
    };
    let say = match (pose, end) {
        (Some(_), true) => return Err("end: goes without a pose".to_string()),
        (Some(pose), false) => Say::Here { pose, start },
        (None, true) => Say::End,
        (None, false) => Say::Watch,
    };
    Ok(Roam {
        user,
        install,
        tab,
        say,
    })
}

/// Reads and checks the body of `POST /v1/room/switch`.
pub fn parse_room_switch(body: &[u8]) -> Result<RoomSwitch, String> {
    let map = protocol::object(body)?;
    Ok(RoomSwitch {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        id: thing(map.get("id")).ok_or("id: must be a positive integer")?,
        on: map
            .get("on")
            .and_then(Value::as_bool)
            .ok_or("on: must be true or false")?,
    })
}

fn pose(fields: &Map<String, Value>) -> Result<Pose, String> {
    let number = |field: &str, low: f64, high: f64| -> Result<f64, String> {
        fields
            .get(field)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= low && *n <= high)
            // To the millimetre; `+ 0.0` turns a negative zero into zero.
            .map(|n| (n * 1000.0).round() / 1000.0 + 0.0)
            .ok_or_else(|| format!("pose.{field}: must be a number from {low} to {high}"))
    };
    let doing = match fields.get("doing") {
        None | Some(Value::Null) => None,
        Some(Value::Object(doing)) => Some((
            word(doing, "kind", MAX_WORD_CHARS)?,
            word(doing, "target", MAX_WORD_CHARS)?,
        )),
        Some(_) => return Err("pose.doing: must be an object with kind and target".to_string()),
    };
    let carry = match fields.get("carry") {
        None | Some(Value::Null) => None,
        value => Some(thing(value).ok_or("pose.carry: must be a positive integer")?),
    };
    Ok(Pose {
        x: number("x", -EDGE, MAX_OFFICE_X + MAX_ROOM_X + EDGE)?,
        z: number("z", -EDGE, MAX_OFFICE_Z + EDGE)?,
        heading: number("heading", -7.0, 7.0)?,
        doing,
        carry,
    })
}

fn thing(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|id| *id > 0)
}

fn flag(map: &Map<String, Value>, field: &str) -> Result<bool, String> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(format!("{field}: must be true or false")),
    }
}

/// A word of the app's own: letters, digits, dots, dashes and underscores, and what a person id may
/// have beside them, since something is done to a person too.
fn word(map: &Map<String, Value>, field: &str, most: usize) -> Result<String, String> {
    map.get(field)
        .and_then(Value::as_str)
        .filter(|text| {
            let count = text.chars().count();
            count > 0 && count <= most && !text.chars().any(char::is_control)
        })
        .map(str::to_owned)
        .ok_or_else(|| format!("{field}: must be 1 to {most} characters"))
}

impl State {
    /// Everyone who walks about at `now`, and whether everyone may carry things, for the presence.
    pub(crate) fn roam_view(&self, now: u64) -> RoamView {
        RoamView {
            roamers: self
                .roaming
                .walkers
                .values()
                .filter(|walker| now.saturating_sub(walker.heard) < SILENT_MS)
                .map(|walker| walker.roamer.clone())
                .collect(),
            carry: self.scene.carry,
        }
    }

    /// Takes in where the caller's figure is, or that it went back, and answers with everyone who
    /// walks about; the flag says whether someone got up or sat down, which every app is told at once.
    /// Refused for an install not in the room (`unknownInstall`) and someone shut out (`banned`).
    ///
    /// A thing said to be in the caller's hands that cannot be there (someone else has it, it is put
    /// away, or only its buyer may carry it) is left out of what is kept and told.
    pub fn roam(&mut self, asked: &Roam, now: u64) -> Result<(RoamAnswer, bool), Refusal> {
        if !self.knows(&asked.user, &asked.install) {
            return Err(Refusal::UnknownInstall);
        }
        if self.is_banned(&asked.user) {
            self.roaming.forget(&asked.user);
            return Err(Refusal::Banned);
        }
        self.roaming.refresh(now);
        let was = self.roaming.walkers.get(&asked.user);
        let mut taken = None;
        let mut changed = false;
        match &asked.say {
            Say::Watch => {}
            Say::End => {
                if was.is_some_and(|walker| walker.tab == asked.tab) {
                    self.roaming.forget(&asked.user);
                    changed = true;
                }
            }
            Say::Here { pose, start } => {
                if !start && was.is_some_and(|walker| walker.tab != asked.tab) {
                    taken = Some(true);
                } else {
                    changed = was.is_none();
                    let carry = pose
                        .carry
                        .filter(|id| self.may_hold(&asked.user, *id).is_ok());
                    if let Some((kind, target)) = &pose.doing {
                        self.snow
                            .pushed(pose.x, pose.z, pose.heading, (kind, target), now);
                        changed |= self.fill_bowl(&asked.user, kind, target, now);
                    }
                    self.keep_walker(asked, pose, carry, now);
                }
            }
        }
        let answer = RoamAnswer {
            protocol: protocol::PROTOCOL,
            now,
            roamers: self.roaming.list(),
            carry: self.scene.carry,
            taken,
        };
        Ok((answer, changed))
    }

    fn keep_walker(&mut self, asked: &Roam, pose: &Pose, carry: Option<u64>, now: u64) {
        let was = self
            .roaming
            .walkers
            .remove(&asked.user)
            .map(|walker| walker.roamer);
        let doing = pose.doing.as_ref().map(|(kind, target)| {
            let since = was
                .as_ref()
                .and_then(|was| was.doing.as_ref())
                .filter(|doing| doing.kind == *kind && doing.target == *target)
                .map_or(now, |doing| doing.since);
            Doing {
                kind: kind.clone(),
                target: target.clone(),
                since,
            }
        });
        let mut roamer = Roamer {
            id: asked.user.clone(),
            x: pose.x,
            z: pose.z,
            heading: pose.heading,
            doing,
            carry,
            at: now,
        };
        // Someone who stands still keeps the moment they stopped, so apps know nothing moves.
        if let Some(was) = was {
            roamer.at = was.at;
            if roamer != was {
                roamer.at = now;
            }
        }
        self.roaming.walkers.insert(
            asked.user.clone(),
            Walker {
                tab: asked.tab.clone(),
                heard: now,
                roamer,
            },
        );
    }

    /// The thing `id` when `user` may take it up or move it: `unknownThing` for one that stands
    /// nowhere, `notYours` for someone else's while only who bought a thing may carry it, `carried`
    /// while someone else has it in their hands.
    fn may_hold(&self, user: &str, id: u64) -> Result<&RoomItem, Refusal> {
        let thing = self
            .room_items
            .iter()
            .find(|thing| thing.id == id && (thing.place.is_some() || thing.owner == user))
            .ok_or(Refusal::UnknownThing)?;
        if thing.owner != user && !self.scene.carry {
            return Err(Refusal::NotYours);
        }
        if self.roaming.carrier(id).is_some_and(|other| other != user) {
            return Err(Refusal::Carried);
        }
        Ok(thing)
    }

    /// Whether `user` may move the thing `id` at `now`, or put it away, which only who bought it may.
    /// A move of someone else's thing counts against [`HANDLE_COUNT`].
    pub(crate) fn check_move(
        &mut self,
        user: &str,
        id: u64,
        away: bool,
        now: u64,
    ) -> Result<(), Refusal> {
        self.roaming.refresh(now);
        let theirs = self.may_hold(user, id)?.owner != user;
        if theirs && away {
            return Err(Refusal::NotYours);
        }
        if theirs {
            self.roaming.handle(user, now)?;
        }
        Ok(())
    }

    /// Turns a lamp or the fireplace of the office on or off for everyone. Anyone in the room may:
    /// `unknownInstall`, `banned`, `unknownThing` for one that stands nowhere, `noSwitch` for a thing
    /// without one, `tooFast` past [`HANDLE_COUNT`] a minute.
    pub fn room_switch(&mut self, asked: &RoomSwitch, now: u64) -> Result<(), Refusal> {
        if !self.knows(&asked.user, &asked.install) {
            return Err(Refusal::UnknownInstall);
        }
        if self.is_banned(&asked.user) {
            return Err(Refusal::Banned);
        }
        let thing = self
            .room_items
            .iter_mut()
            .find(|thing| thing.id == asked.id && thing.place.is_some())
            .ok_or(Refusal::UnknownThing)?;
        if !switches(&thing.item) {
            return Err(Refusal::NoSwitch);
        }
        if thing.off != asked.on {
            return Ok(());
        }
        self.roaming.handle(&asked.user, now)?;
        thing.off = !asked.on;
        self.changes += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moderation::Standing;
    use crate::protocol::{parse_presence, Place, RoomPlace};
    use jiff::civil::Date;
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;

    fn place(x: f64) -> Place {
        Place {
            x,
            z: 1.0,
            turn: 0.0,
            floor: None,
        }
    }

    /// `a`, `b` and `c` in the room; `a` bought a lamp (1) and a sofa (2), and has a rug put away (3).
    fn office() -> State {
        let mut state = State::default();
        for user in ["a", "b", "c"] {
            let body = json!({
                "protocol": 1, "user": user, "name": user.to_uppercase(), "install": "i1",
                "state": "idle", "app": "0.96.0", "usage": {},
            });
            let presence = parse_presence(body.to_string().as_bytes()).unwrap();
            state.presence(&presence, T0, Date::new(2026, 12, 23).unwrap());
        }
        for (id, item, stands) in [
            (1, "lighting.floorlamp", true),
            (2, "seating.sofa", true),
            (3, "furniture.rug", false),
        ] {
            state.room_items.push(RoomItem {
                id,
                item: item.into(),
                owner: "a".into(),
                place: stands.then(|| place(id as f64)),
                off: false,
            });
        }
        state
    }

    fn here(user: &str, tab: &str, x: f64, carry: Option<u64>) -> Roam {
        Roam {
            user: user.into(),
            install: "i1".into(),
            tab: tab.into(),
            say: Say::Here {
                pose: Pose {
                    x,
                    z: 1.0,
                    heading: 0.5,
                    doing: None,
                    carry,
                },
                start: false,
            },
        }
    }

    fn says(user: &str, tab: &str, say: Say) -> Roam {
        Roam {
            user: user.into(),
            install: "i1".into(),
            tab: tab.into(),
            say,
        }
    }

    fn moves(user: &str, id: u64, to: Option<Place>) -> RoomPlace {
        RoomPlace {
            user: user.into(),
            install: "i1".into(),
            id,
            place: to,
        }
    }

    fn body(fields: serde_json::Value) -> Vec<u8> {
        let mut body = json!({ "protocol": 1, "user": "Ayse", "install": "i-1", "tab": "t1" });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        body.to_string().into_bytes()
    }

    #[test]
    fn a_request_is_read_as_a_watch_a_place_or_an_end() {
        assert_eq!(parse_roam(&body(json!({}))).unwrap().say, Say::Watch);
        assert_eq!(
            parse_roam(&body(json!({ "end": true, "pose": null })))
                .unwrap()
                .say,
            Say::End
        );
        let read = parse_roam(&body(json!({
            "start": true,
            "pose": {
                "x": 1.23456, "z": -0.0, "heading": -3.1, "carry": 4,
                "doing": { "kind": "sit", "target": "item.7" },
            },
        })))
        .unwrap();
        assert_eq!((read.user.as_str(), read.tab.as_str()), ("ayse", "t1"));
        let Say::Here { pose, start } = read.say else {
            panic!("a place");
        };
        assert!(start);
        assert_eq!((pose.x, pose.carry), (1.235, Some(4)));
        assert!(pose.z.is_sign_positive(), "a negative zero is kept as zero");
        assert_eq!(pose.doing, Some(("sit".into(), "item.7".into())));
    }

    #[test]
    fn a_request_that_cannot_be_is_refused_with_its_reason() {
        let at = |more: serde_json::Value| {
            let mut pose = json!({ "x": 1, "z": 1, "heading": 0 });
            for (key, value) in more.as_object().unwrap() {
                pose[key] = value.clone();
            }
            json!({ "pose": pose })
        };
        for (fields, reason) in [
            (json!({ "tab": "" }), "tab: "),
            (json!({ "tab": "x".repeat(65) }), "tab: "),
            (json!({ "end": 1 }), "end: must be true or false"),
            (json!({ "pose": 3 }), "pose: must be an object"),
            (at(json!({ "x": "1" })), "pose.x: "),
            (at(json!({ "x": -2.5 })), "pose.x: "),
            (at(json!({ "z": 300 })), "pose.z: "),
            (at(json!({ "heading": 9 })), "pose.heading: "),
            (at(json!({ "carry": 0 })), "pose.carry: "),
            (at(json!({ "doing": "sit" })), "pose.doing: "),
            (
                at(json!({ "doing": { "kind": "sit", "target": "a\nb" } })),
                "target: ",
            ),
        ] {
            let error = parse_roam(&body(fields.clone())).unwrap_err();
            assert!(error.starts_with(reason), "{fields}: {error}");
        }
        let mut both = at(json!({}));
        both["end"] = json!(true);
        assert!(parse_roam(&body(both)).unwrap_err().starts_with("end: "));
        for fields in [json!({ "on": true }), json!({ "id": 1, "on": "yes" })] {
            assert!(parse_room_switch(&body(fields)).is_err());
        }
    }

    #[test]
    fn who_walks_is_told_to_everyone_until_they_sit_or_are_not_heard_of() {
        let mut state = office();
        let (answer, changed) = state.roam(&here("a", "t1", 1.0, None), T0).unwrap();
        assert!(changed, "got up");
        assert_eq!(answer.roamers.len(), 1);
        let (_, changed) = state.roam(&here("a", "t1", 2.0, None), T0 + 100).unwrap();
        assert!(!changed, "only moved");
        let (seen, _) = state.roam(&says("b", "t9", Say::Watch), T0 + 150).unwrap();
        assert_eq!((seen.roamers[0].x, seen.roamers[0].at), (2.0, T0 + 100));
        // Standing still keeps the moment, and still counts as being heard of.
        let still = here("a", "t1", 2.0, None);
        state.roam(&still, T0 + 10_000).unwrap();
        let view = state.roam_view(T0 + 20_000);
        assert_eq!(view.roamers[0].at, T0 + 100);
        assert!(
            view.carry,
            "everyone carries until the admin says otherwise"
        );
        assert!(state.roam_view(T0 + 25_000).roamers.is_empty(), "silent");

        state.roam(&still, T0 + 30_000).unwrap();
        let (_, changed) = state.roam(&says("a", "t1", Say::End), T0 + 30_100).unwrap();
        assert!(changed && state.roam_view(T0 + 30_100).roamers.is_empty());
    }

    #[test]
    fn the_window_that_began_last_walks_the_figure() {
        let mut state = office();
        state.roam(&here("a", "t1", 1.0, None), T0).unwrap();
        let (other, _) = state.roam(&here("a", "t2", 9.0, None), T0 + 10).unwrap();
        assert_eq!((other.taken, other.roamers[0].x), (Some(true), 1.0));
        let mut start = here("a", "t2", 9.0, None);
        if let Say::Here { start, .. } = &mut start.say {
            *start = true;
        }
        let (began, changed) = state.roam(&start, T0 + 20).unwrap();
        assert_eq!((began.taken, began.roamers[0].x), (None, 9.0));
        assert!(!changed, "they walked already");
        // The first window hears of it, and its end ends nothing.
        let (first, _) = state.roam(&here("a", "t1", 1.0, None), T0 + 30).unwrap();
        assert_eq!(first.taken, Some(true));
        state.roam(&says("a", "t1", Say::End), T0 + 40).unwrap();
        assert_eq!(state.roam_view(T0 + 40).roamers.len(), 1);
    }

    #[test]
    fn what_someone_does_keeps_when_it_began() {
        let mut state = office();
        let sits = |target: &str, heading: f64| {
            let mut asked = here("a", "t1", 1.0, None);
            if let Say::Here { pose, .. } = &mut asked.say {
                pose.doing = Some(("sit".into(), target.into()));
                pose.heading = heading;
            }
            asked
        };
        state.roam(&sits("item.2", 0.0), T0).unwrap();
        let (on, _) = state.roam(&sits("item.2", 1.0), T0 + 500).unwrap();
        assert_eq!(on.roamers[0].doing.as_ref().unwrap().since, T0);
        let (next, _) = state.roam(&sits("item.9", 1.0), T0 + 900).unwrap();
        assert_eq!(next.roamers[0].doing.as_ref().unwrap().since, T0 + 900);
    }

    #[test]
    fn a_thing_is_in_one_persons_hands_and_moved_by_nobody_else_meanwhile() {
        let mut state = office();
        state.roam(&here("b", "t", 1.0, Some(2)), T0).unwrap();
        let (c, _) = state.roam(&here("c", "t", 1.0, Some(2)), T0 + 1).unwrap();
        let carries: Vec<_> = c.roamers.iter().map(|r| (r.id.as_str(), r.carry)).collect();
        assert_eq!(carries, [("b", Some(2)), ("c", None)]);
        // Not even who bought it, until it is down again.
        for user in ["a", "c"] {
            assert_eq!(
                state.room_place(&moves(user, 2, Some(place(3.0))), T0 + 2),
                Err(Refusal::Carried)
            );
        }
        state
            .room_place(&moves("b", 2, Some(place(4.0))), T0 + 3)
            .unwrap();
        state.roam(&here("b", "t", 1.0, None), T0 + 4).unwrap();
        assert_eq!(state.room_items[1].place, Some(place(4.0)));
        assert_eq!(state.room_items[1].owner, "a", "still who bought it");
        state
            .room_place(&moves("a", 2, Some(place(5.0))), T0 + 5)
            .unwrap();
        // A thing put away is in nobody's hands but its buyer's, and nobody else may put one away.
        let (b, _) = state.roam(&here("b", "t", 1.0, Some(3)), T0 + 6).unwrap();
        assert_eq!(b.roamers[0].carry, None);
        assert_eq!(
            state.room_place(&moves("b", 2, None), T0 + 7),
            Err(Refusal::NotYours)
        );
        assert_eq!(
            state.room_place(&moves("b", 3, Some(place(1.0))), T0 + 7),
            Err(Refusal::UnknownThing)
        );
    }

    #[test]
    fn the_admin_may_leave_things_to_who_bought_them() {
        let mut state = office();
        state.scene.carry = false;
        let (b, _) = state.roam(&here("b", "t", 1.0, Some(2)), T0).unwrap();
        assert_eq!((b.carry, b.roamers[0].carry), (false, None));
        assert_eq!(
            state.room_place(&moves("b", 2, Some(place(3.0))), T0),
            Err(Refusal::NotYours)
        );
        let (a, _) = state.roam(&here("a", "t", 1.0, Some(2)), T0).unwrap();
        assert_eq!(a.roamers[0].carry, Some(2));
    }

    #[test]
    fn someone_elses_things_are_moved_so_many_times_a_minute() {
        let mut state = office();
        for i in 0..HANDLE_COUNT {
            let to = place(1.0 + i as f64 / 100.0);
            state.room_place(&moves("b", 2, Some(to)), T0).unwrap();
        }
        let next = moves("b", 2, Some(place(5.0)));
        assert_eq!(state.room_place(&next, T0 + 1), Err(Refusal::TooFast));
        assert!(reason(Refusal::TooFast).contains("things"));
        // One's own as often as one likes, and others' again after a minute.
        state
            .room_place(&moves("a", 2, Some(place(2.0))), T0 + 1)
            .unwrap();
        state.room_place(&next, T0 + HANDLE_WINDOW_MS).unwrap();
    }

    #[test]
    fn anyone_turns_a_lamp_off_and_it_is_kept() {
        let mut state = office();
        let switch = |id: u64, on: bool| RoomSwitch {
            user: "b".into(),
            install: "i1".into(),
            id,
            on,
        };
        state.room_switch(&switch(1, false), T0).unwrap();
        assert!(state.room_items[0].off);
        let kept = State::from_file(&state.to_file()).unwrap();
        assert!(kept.room_items[0].off && !kept.room_items[1].off);
        let file: serde_json::Value = serde_json::from_slice(&state.to_file()).unwrap();
        assert_eq!(file["roomItems"][1].get("off"), None, "only while off");
        state.room_switch(&switch(1, true), T0).unwrap();
        assert!(!state.room_items[0].off);
        assert_eq!(
            state.room_switch(&switch(2, false), T0),
            Err(Refusal::NoSwitch)
        );
        assert_eq!(
            state.room_switch(&switch(9, false), T0),
            Err(Refusal::UnknownThing)
        );
    }

    #[test]
    fn someone_not_in_the_room_or_shut_out_walks_nowhere() {
        let mut state = office();
        let mut stranger = here("a", "t", 1.0, None);
        stranger.install = "i9".into();
        assert_eq!(state.roam(&stranger, T0), Err(Refusal::UnknownInstall));
        state.roam(&here("a", "t", 1.0, None), T0).unwrap();
        state.standings.insert(
            "a".into(),
            Standing {
                banned: true,
                ..Standing::default()
            },
        );
        assert_eq!(
            state.roam(&here("a", "t", 1.0, None), T0),
            Err(Refusal::Banned)
        );
        assert!(state.roam_view(T0).roamers.is_empty());
        // Leaving the office ends a walk as well.
        state.roam(&here("b", "t", 1.0, None), T0).unwrap();
        state.leave("b", "i1", T0);
        assert!(state.roam_view(T0).roamers.is_empty());
    }
}
