//! The snowmen people build on the desks' floor while the room is dressed for the New Year
//! (docs/desktop/OFFICE.md, `POST /v1/snowman`): someone rolls a snowball where they stand, moves a
//! snowman, stacks one on another (up to [`MAX_BALLS`] balls) and gives one eyes, a nose, a scarf or
//! a hat. Anyone may move, stack or decorate anyone's.
//!
//! Snowmen live in memory only, like the chat: they are never written to `office.json`, a restart
//! melts them, and so does the end of the season. While the theme is not the New Year's the server
//! forgets them all, the presence answer has no `snowmen`, and every request is `noSnow`.
//!
//! The office's snow plough stands on its pad until someone sends it out (`plow`): then it clears the
//! walkways once. The server keeps when it was last sent and refuses another run within
//! [`PLOW_AGAIN_MS`]; each app drives it along its own floor from that moment. It also keeps the run
//! before that one and where snowballs were pushed along lately ([`TRAIL_MS`]), so that the snow lies the
//! same for someone who opens the room later as for those who saw it happen.
//!
//! The server keeps the numbers and the order and checks the limits; it does not know what a snowman
//! looks like. The app draws one from its balls, each where it was rolled, so a stacked snowman
//! leans the way its balls were put together.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::protocol::{self, MAX_OFFICE_X, MAX_OFFICE_Z};
use crate::scene::NEW_YEAR;
use crate::state::{Refusal, State};

/// The most snowmen in the office at once, everyone's together.
pub const MAX_SNOWMEN: usize = 40;
/// The most balls one snowman has: a body, a chest and a head.
pub const MAX_BALLS: usize = 3;
/// The smallest and the largest radius of a ball, in the room's units (metres).
pub const MIN_BALL_R: f64 = 0.06;
pub const MAX_BALL_R: f64 = 0.32;
/// How many snowballs one person may roll within [`ROLL_WINDOW_MS`].
pub const ROLL_COUNT: usize = 12;
pub const ROLL_WINDOW_MS: u64 = 10 * 60 * 1000;
/// How many snowman requests of any kind one person may make within [`ACT_WINDOW_MS`].
pub const ACT_COUNT: usize = 30;
pub const ACT_WINDOW_MS: u64 = 60 * 1000;
/// How long after it was sent out the plough may be sent again: longer than its longest way takes.
pub const PLOW_AGAIN_MS: u64 = 5 * 60 * 1000;
/// How long the way of a pushed snowball is told: until fresh snow filled it again.
pub const TRAIL_MS: u64 = 15 * 60 * 1000;
/// The most places of such ways kept; the oldest go first.
pub const MAX_TRAIL: usize = 400;
/// A place of a way stands for this much of the floor each way, in metres.
const TRAIL_CELL: f64 = 0.2;
/// How far before the figure the near edge of the ball it pushes is, in metres, as the app draws it.
const PUSH_OFF: f64 = 0.17;

/// Something put on a snowman. The order here is the order of `parts` in an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Eyes,
    Nose,
    Scarf,
    Hat,
}

impl Part {
    /// The part a request names; `None` for one this server does not know.
    pub fn parse(text: &str) -> Option<Part> {
        match text {
            "eyes" => Some(Part::Eyes),
            "nose" => Some(Part::Nose),
            "scarf" => Some(Part::Scarf),
            "hat" => Some(Part::Hat),
            _ => None,
        }
    }
}

/// One ball of a snowman: its radius and where on the desks' floor it was rolled, in the frame of a
/// thing placed with `"floor": "office"` (`x` from the floor's left wall, `z` from its back wall).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Ball {
    pub r: f64,
    pub x: f64,
    pub z: f64,
}

/// Only finite numbers are ever kept (`parse_snowman`; JSON has no others), so a ball equals itself.
impl Eq for Ball {}

/// One snowman, as the presence answer and `POST /v1/snowman` have it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snowman {
    /// Its own id, given when its first ball was rolled and never given again while the server runs.
    pub id: u64,
    /// Where it stands on the desks' floor, as a ball's place is given.
    pub x: f64,
    pub z: f64,
    /// Its balls, the bottom one first: the largest first, each where it was rolled.
    pub balls: Vec<Ball>,
    /// What it wears, in the order of [`Part`].
    pub parts: BTreeSet<Part>,
    /// Who rolled its bottom ball, the person id the room uses.
    pub by: String,
    /// When it last changed, milliseconds since the Unix epoch.
    pub at: u64,
}

/// As for [`Ball`].
impl Eq for Snowman {}

impl Snowman {
    /// One ball, nothing on it: what a full office melts first to make room.
    fn plain(&self) -> bool {
        self.balls.len() == 1 && self.parts.is_empty()
    }

    /// Puts more balls on it: the largest at the bottom, of two the same size the one that was there first.
    fn pile(&mut self, balls: impl IntoIterator<Item = Ball>) {
        self.balls.extend(balls);
        self.balls.sort_by(|a, b| b.r.total_cmp(&a.r));
    }
}

/// What a `POST /v1/snowman` asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum SnowAction {
    /// A ball of radius `r` rolled at `x`, `z`: a new snowman of its own, or the next ball of the
    /// snowman `onto`.
    Roll {
        x: f64,
        z: f64,
        r: f64,
        onto: Option<u64>,
    },
    /// Snowman `id` stands at `x`, `z` now; its balls keep the places they were rolled at.
    Move {
        id: u64,
        x: f64,
        z: f64,
    },
    /// The balls of snowman `id` go on snowman `onto`, which keeps its place and its builder; `id`
    /// is gone.
    Stack {
        id: u64,
        onto: u64,
    },
    /// Snowman `id` wears `part`, or with `on` false no longer does.
    Decorate {
        id: u64,
        part: Part,
        on: bool,
    },
    Plow,
}

/// The snow plough as the app is told of it. Both are absent until someone sends it out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PlowView {
    /// When it last started, in milliseconds on the server's clock, and who sent it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When it started the time before that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
    /// Where snowballs were pushed along lately: the middle of the ball on the desks' floor and its
    /// radius, all three in centimetres, and when, in seconds on the server's clock. Oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trail: Vec<[u64; 4]>,
}

impl SnowAction {
    /// The action's name, as a request gives it, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            SnowAction::Roll { .. } => "roll",
            SnowAction::Move { .. } => "move",
            SnowAction::Stack { .. } => "stack",
            SnowAction::Decorate { .. } => "decorate",
            SnowAction::Plow => "plow",
        }
    }
}

/// A checked `POST /v1/snowman`.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildSnowman {
    /// The login name, lower case.
    pub user: String,
    pub install: String,
    pub action: SnowAction,
}

/// The snowmen of the office and what the limits count, in memory only.
#[derive(Debug, Default)]
pub struct Snow {
    /// Every snowman, by id.
    snowmen: BTreeMap<u64, Snowman>,
    /// The id the next snowman gets; never goes back while the server runs, a melt included.
    next: u64,
    /// Per person, when each of their requests of the last [`ACT_WINDOW_MS`] was taken.
    acts: BTreeMap<String, Vec<u64>>,
    /// Per person, when they rolled each snowball of the last [`ROLL_WINDOW_MS`].
    rolls: BTreeMap<String, Vec<u64>>,
    /// When the plough was last sent out, by whom, and when before that; its `trail` stays empty here.
    plow: PlowView,
    /// Where snowballs were pushed along, by the cell of the floor: a ball pushed over it again
    /// takes its place.
    trail: BTreeMap<(u64, u64), [u64; 4]>,
}

impl Snow {
    /// Every snowman, in the order of their ids.
    fn list(&self) -> Vec<Snowman> {
        self.snowmen.values().cloned().collect()
    }

    /// Forgets every snowman and what the limits count; ids go on from where they were.
    fn melt(&mut self) -> usize {
        let melted = self.snowmen.len();
        self.snowmen.clear();
        self.acts.clear();
        self.rolls.clear();
        self.trail.clear();
        melted
    }

    /// Keeps where the ball of someone at `x`, `z` who looks along `heading` is, when `doing` says they
    /// push one (`roll`, with its radius in millimetres as `ball.<radius>`).
    pub(crate) fn pushed(&mut self, x: f64, z: f64, heading: f64, doing: (&str, &str), now: u64) {
        let ("roll", target) = doing else {
            return;
        };
        let Some(r) = target
            .strip_prefix("ball.")
            .and_then(|size| size.parse::<u32>().ok())
            .map(|size| (f64::from(size) / 1000.0).clamp(MIN_BALL_R, MAX_BALL_R))
        else {
            return;
        };
        let x = (x + heading.sin() * (PUSH_OFF + r)).max(0.0);
        let z = (z + heading.cos() * (PUSH_OFF + r)).max(0.0);
        // Never negative and bounded by the floor, so the casts keep every value.
        let cell = ((x / TRAIL_CELL) as u64, (z / TRAIL_CELL) as u64);
        let cm = |metres: f64| (metres * 100.0).round() as u64;
        self.trail.insert(cell, [cm(x), cm(z), cm(r), now / 1000]);
        if self.trail.len() > MAX_TRAIL {
            let oldest = self.trail.iter().min_by_key(|(_, place)| place[3]);
            if let Some(cell) = oldest.map(|(cell, _)| *cell) {
                self.trail.remove(&cell);
            }
        }
    }

    /// The plough and the ways of the snowballs of the last [`TRAIL_MS`].
    fn plow_view(&mut self, now: u64) -> PlowView {
        let since = now.saturating_sub(TRAIL_MS) / 1000;
        self.trail.retain(|_, place| place[3] >= since);
        let mut trail: Vec<[u64; 4]> = self.trail.values().copied().collect();
        trail.sort_by_key(|place| place[3]);
        PlowView {
            trail,
            ..self.plow.clone()
        }
    }

    /// How many of `times` are within `window` of `now`, after dropping the older ones.
    fn recent(times: &mut BTreeMap<String, Vec<u64>>, user: &str, window: u64, now: u64) -> usize {
        let Some(kept) = times.get_mut(user) else {
            return 0;
        };
        kept.retain(|at| now.saturating_sub(*at) < window);
        let count = kept.len();
        if count == 0 {
            times.remove(user);
        }
        count
    }

    fn snowman(&mut self, id: u64) -> Result<&mut Snowman, Refusal> {
        self.snowmen.get_mut(&id).ok_or(Refusal::UnknownSnowman)
    }

    /// Does `action` for `user` at `now`; the limits are the caller's.
    fn apply(&mut self, user: &str, action: &SnowAction, now: u64) -> Result<(), Refusal> {
        match *action {
            SnowAction::Roll {
                x,
                z,
                r,
                onto: Some(onto),
            } => {
                let snowman = self.snowman(onto)?;
                if snowman.balls.len() >= MAX_BALLS {
                    return Err(Refusal::TooTall);
                }
                snowman.pile([Ball { r, x, z }]);
                snowman.at = now;
            }
            SnowAction::Roll {
                x,
                z,
                r,
                onto: None,
            } => {
                if self.snowmen.len() >= MAX_SNOWMEN {
                    // Room for one more by melting the plain snowman that has stood unchanged the
                    // longest; when every one has been stacked or dressed, the office is full.
                    let oldest = self
                        .snowmen
                        .values()
                        .filter(|snowman| snowman.plain())
                        .min_by_key(|snowman| (snowman.at, snowman.id))
                        .map(|snowman| snowman.id)
                        .ok_or(Refusal::SnowFull)?;
                    self.snowmen.remove(&oldest);
                }
                let id = self.next.max(1);
                self.next = id.saturating_add(1);
                self.snowmen.insert(
                    id,
                    Snowman {
                        id,
                        x,
                        z,
                        balls: vec![Ball { r, x, z }],
                        parts: BTreeSet::new(),
                        by: user.to_owned(),
                        at: now,
                    },
                );
            }
            SnowAction::Move { id, x, z } => {
                let snowman = self.snowman(id)?;
                if (snowman.x, snowman.z) != (x, z) {
                    snowman.x = x;
                    snowman.z = z;
                    snowman.at = now;
                }
            }
            SnowAction::Stack { id, onto } => {
                let moved = self
                    .snowmen
                    .get(&id)
                    .map(|snowman| snowman.balls.len())
                    .ok_or(Refusal::UnknownSnowman)?;
                let below = self.snowman(onto)?.balls.len();
                if moved + below > MAX_BALLS {
                    return Err(Refusal::TooTall);
                }
                let Some(top) = self.snowmen.remove(&id) else {
                    return Err(Refusal::UnknownSnowman);
                };
                let snowman = self.snowman(onto)?;
                snowman.pile(top.balls);
                snowman.parts.extend(top.parts);
                snowman.at = now;
            }
            SnowAction::Decorate { id, part, on } => {
                let snowman = self.snowman(id)?;
                let changed = if on {
                    snowman.parts.insert(part)
                } else {
                    snowman.parts.remove(&part)
                };
                if changed {
                    snowman.at = now;
                }
            }
            SnowAction::Plow => {
                let last = self.plow.start;
                if last.is_some_and(|start| now.saturating_sub(start) < PLOW_AGAIN_MS) {
                    return Err(Refusal::PlowBusy);
                }
                self.plow = PlowView {
                    start: Some(now),
                    by: Some(user.to_owned()),
                    before: last,
                    trail: Vec::new(),
                };
            }
        }
        Ok(())
    }
}

/// The reason a snowman request was refused, in English: the shop's, but for `tooFast`, which here
/// counts snowman requests rather than gifts.
pub fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::TooFast => {
            "at most 30 snowman requests a minute and 12 new snowballs in 10 minutes; wait a little"
        }
        other => other.reason(),
    }
}

/// A number of the room rounded to the centimetre, and a radius to the millimetre; `+ 0.0` turns a
/// negative zero into zero.
fn round_to(value: f64, steps: f64) -> f64 {
    (value * steps).round() / steps + 0.0
}

/// Reads and checks the body of `POST /v1/snowman`. Only the fields the action uses are read, so
/// others are ignored, as unknown fields are; places come back rounded to the centimetre and a
/// radius to the millimetre. The error is the reason for the 400 answer.
pub fn parse_snowman(body: &[u8]) -> Result<BuildSnowman, String> {
    let map = protocol::object(body)?;
    let user = protocol::user(map.get("user"))?;
    let install = protocol::install(map.get("install"))?;
    let action = match map.get("action") {
        None | Some(Value::Null) => return Err("action: missing".to_string()),
        Some(Value::String(action)) => action.as_str(),
        Some(_) => return Err("action: must be a string".to_string()),
    };
    let action = match action {
        "roll" => SnowAction::Roll {
            x: place(&map, "x", MAX_OFFICE_X)?,
            z: place(&map, "z", MAX_OFFICE_Z)?,
            r: radius(&map)?,
            onto: match map.get("onto") {
                None | Some(Value::Null) => None,
                Some(_) => Some(id(&map, "onto")?),
            },
        },
        "move" => SnowAction::Move {
            id: id(&map, "id")?,
            x: place(&map, "x", MAX_OFFICE_X)?,
            z: place(&map, "z", MAX_OFFICE_Z)?,
        },
        "stack" => {
            let (id, onto) = (id(&map, "id")?, id(&map, "onto")?);
            if id == onto {
                return Err("onto: must be another snowman than id".to_string());
            }
            SnowAction::Stack { id, onto }
        }
        "decorate" => SnowAction::Decorate {
            id: id(&map, "id")?,
            part: match map.get("part") {
                Some(Value::String(part)) => Part::parse(part),
                _ => None,
            }
            .ok_or_else(|| "part: must be eyes, nose, scarf or hat".to_string())?,
            on: map
                .get("on")
                .and_then(Value::as_bool)
                .ok_or_else(|| "on: must be true or false".to_string())?,
        },
        "plow" => SnowAction::Plow,
        _ => return Err("action: must be roll, move, stack, decorate or plow".to_string()),
    };
    Ok(BuildSnowman {
        user,
        install,
        action,
    })
}

/// A place on the desks' floor, from 0 to `high`, rounded to the centimetre.
fn place(map: &Map<String, Value>, field: &str, high: f64) -> Result<f64, String> {
    map.get(field)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0 && *n <= high)
        .map(|n| round_to(n, 100.0))
        .ok_or_else(|| format!("{field}: must be a number from 0 to {high}"))
}

/// A ball's radius, from [`MIN_BALL_R`] to [`MAX_BALL_R`], rounded to the millimetre.
fn radius(map: &Map<String, Value>) -> Result<f64, String> {
    map.get("r")
        .and_then(Value::as_f64)
        .filter(|r| r.is_finite() && *r >= MIN_BALL_R && *r <= MAX_BALL_R)
        .map(|r| round_to(r, 1000.0))
        .ok_or_else(|| format!("r: must be a number from {MIN_BALL_R} to {MAX_BALL_R}"))
}

/// A snowman's id: a positive integer.
fn id(map: &Map<String, Value>, field: &str) -> Result<u64, String> {
    map.get(field)
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| format!("{field}: must be a positive integer"))
}

impl State {
    /// Every snowman, in the order of their ids, while `theme` (the one the presence answer names)
    /// is the New Year's; otherwise the snow melts and there is none to tell, `None`.
    pub fn snowmen_for(&mut self, theme: Option<&str>) -> Option<Vec<Snowman>> {
        if theme == Some(NEW_YEAR) {
            Some(self.snow.list())
        } else {
            self.snow.melt();
            None
        }
    }

    /// The snow plough and what else cleared the snow lately, while there is snow (see
    /// [`State::snowmen_for`]).
    pub fn plow_for(&mut self, theme: Option<&str>, now: u64) -> Option<PlowView> {
        (theme == Some(NEW_YEAR)).then(|| self.snow.plow_view(now))
    }

    /// Does what `build` asks while `theme` is the New Year's, and answers with every snowman. Nothing
    /// of it is saved, so the change count the writer reads is left alone.
    ///
    /// The checks, in their order: `unknownInstall`, `banned`, `noSnow` (which melts every snowman),
    /// `tooFast` past [`ACT_COUNT`] requests in [`ACT_WINDOW_MS`] or, for a roll, past [`ROLL_COUNT`]
    /// in [`ROLL_WINDOW_MS`], then the action's own: `unknownSnowman`, `tooTall`, `snowFull`, `plowBusy`. A
    /// refused request counts against no limit. Someone the admin muted may still build.
    pub fn build_snowman(
        &mut self,
        build: &BuildSnowman,
        theme: Option<&str>,
        now: u64,
    ) -> Result<Vec<Snowman>, Refusal> {
        if !self.knows(&build.user, &build.install) {
            return Err(Refusal::UnknownInstall);
        }
        if self.is_banned(&build.user) {
            return Err(Refusal::Banned);
        }
        if theme != Some(NEW_YEAR) {
            self.snow.melt();
            return Err(Refusal::NoSnow);
        }
        let snow = &mut self.snow;
        if Snow::recent(&mut snow.acts, &build.user, ACT_WINDOW_MS, now) >= ACT_COUNT {
            return Err(Refusal::TooFast);
        }
        let roll = matches!(build.action, SnowAction::Roll { .. });
        if roll && Snow::recent(&mut snow.rolls, &build.user, ROLL_WINDOW_MS, now) >= ROLL_COUNT {
            return Err(Refusal::TooFast);
        }
        snow.apply(&build.user, &build.action, now)?;
        snow.acts.entry(build.user.clone()).or_default().push(now);
        if roll {
            snow.rolls.entry(build.user.clone()).or_default().push(now);
        }
        Ok(snow.list())
    }

    /// Melts every snowman at once, from the admin's settings page, with one line in the admin's log
    /// when there was any. Answers how many melted.
    pub fn melt_snowmen(&mut self, now: u64) -> usize {
        let melted = self.snow.melt();
        if melted > 0 {
            self.note_act("", format!("Kardan adamlar eritildi: {melted}."), now);
        }
        melted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moderation::Standing;
    use crate::protocol::parse_presence;
    use jiff::civil::Date;
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;
    const SNOW: Option<&str> = Some(NEW_YEAR);

    /// `a` and `b` in the room at `T0`.
    fn office() -> State {
        let mut state = State::default();
        for user in ["a", "b"] {
            let body = json!({
                "protocol": 1, "user": user, "name": user.to_uppercase(), "install": "i1",
                "state": "idle", "app": "0.86.0", "usage": {},
            });
            let presence = parse_presence(body.to_string().as_bytes()).unwrap();
            state.presence(&presence, T0, Date::new(2026, 12, 20).unwrap());
        }
        state
    }

    fn by(user: &str, action: SnowAction) -> BuildSnowman {
        BuildSnowman {
            user: user.into(),
            install: "i1".into(),
            action,
        }
    }

    fn roll(x: f64, z: f64, r: f64) -> SnowAction {
        SnowAction::Roll {
            x,
            z,
            r,
            onto: None,
        }
    }

    fn body(fields: serde_json::Value) -> Vec<u8> {
        let mut body = json!({ "protocol": 1, "user": "Ayse", "install": "i-1" });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        body.to_string().into_bytes()
    }

    #[test]
    fn each_action_is_read_with_its_own_fields_and_rounded() {
        let roll = parse_snowman(&body(
            json!({ "action": "roll", "x": 3.12345, "z": 0.8449, "r": 0.30049, "id": "ignored" }),
        ))
        .unwrap();
        assert_eq!(roll.user, "ayse", "lower case, as every login");
        assert_eq!(roll.install, "i-1");
        assert_eq!(
            roll.action,
            SnowAction::Roll {
                x: 3.12,
                z: 0.84,
                r: 0.3,
                onto: None
            }
        );
        let moved = parse_snowman(&body(
            json!({ "action": "move", "id": 7, "x": 40, "z": 0, "unknown": [1] }),
        ))
        .unwrap();
        assert_eq!(
            moved.action,
            SnowAction::Move {
                id: 7,
                x: 40.0,
                z: 0.0
            }
        );
        let stack = parse_snowman(&body(json!({ "action": "stack", "id": 2, "onto": 1 }))).unwrap();
        assert_eq!(stack.action, SnowAction::Stack { id: 2, onto: 1 });
        let dress = parse_snowman(&body(
            json!({ "action": "decorate", "id": 2, "part": "hat", "on": false }),
        ))
        .unwrap();
        assert_eq!(
            dress.action,
            SnowAction::Decorate {
                id: 2,
                part: Part::Hat,
                on: false
            }
        );
        // A negative zero is kept as zero.
        let zero = parse_snowman(&body(
            json!({ "action": "roll", "x": -0.0, "z": 0.001, "r": 0.06 }),
        ))
        .unwrap();
        let SnowAction::Roll { x, z, .. } = zero.action else {
            panic!("a roll");
        };
        assert!(x.is_sign_positive() && z.is_sign_positive());
        assert_eq!((x, z), (0.0, 0.0));
    }

    #[test]
    fn a_request_that_cannot_be_is_refused_with_its_reason() {
        for (fields, reason) in [
            (json!({}), "action: missing"),
            (json!({ "action": 3 }), "action: must be a string"),
            (
                json!({ "action": "melt" }),
                "action: must be roll, move, stack, decorate or plow",
            ),
            (
                json!({ "action": "roll", "z": 1, "r": 0.1 }),
                "x: must be a number from 0 to 40",
            ),
            (
                json!({ "action": "roll", "x": 40.01, "z": 1, "r": 0.1 }),
                "x: must be a number from 0 to 40",
            ),
            (
                json!({ "action": "roll", "x": 1, "z": -0.01, "r": 0.1 }),
                "z: must be a number from 0 to 240",
            ),
            (
                json!({ "action": "roll", "x": 1, "z": 240.5, "r": 0.1 }),
                "z: must be a number from 0 to 240",
            ),
            (
                json!({ "action": "roll", "x": "1", "z": 1, "r": 0.1 }),
                "x: must be a number from 0 to 40",
            ),
            (
                json!({ "action": "roll", "x": 1, "z": 1, "r": 0.059 }),
                "r: must be a number from 0.06 to 0.32",
            ),
            (
                json!({ "action": "roll", "x": 1, "z": 1, "r": 0.33 }),
                "r: must be a number from 0.06 to 0.32",
            ),
            (
                json!({ "action": "move", "id": 0, "x": 1, "z": 1 }),
                "id: must be a positive integer",
            ),
            (
                json!({ "action": "move", "id": -3, "x": 1, "z": 1 }),
                "id: must be a positive integer",
            ),
            (
                json!({ "action": "move", "id": 1.5, "x": 1, "z": 1 }),
                "id: must be a positive integer",
            ),
            (
                json!({ "action": "move", "id": 1, "z": 1 }),
                "x: must be a number from 0 to 40",
            ),
            (
                json!({ "action": "stack", "id": 1 }),
                "onto: must be a positive integer",
            ),
            (
                json!({ "action": "stack", "id": 2, "onto": 2 }),
                "onto: must be another snowman than id",
            ),
            (
                json!({ "action": "decorate", "id": 1, "part": "carrot", "on": true }),
                "part: must be eyes, nose, scarf or hat",
            ),
            (
                json!({ "action": "decorate", "id": 1, "part": 1, "on": true }),
                "part: must be eyes, nose, scarf or hat",
            ),
            (
                json!({ "action": "decorate", "id": 1, "part": "nose" }),
                "on: must be true or false",
            ),
            (
                json!({ "action": "decorate", "id": 1, "part": "nose", "on": "yes" }),
                "on: must be true or false",
            ),
        ] {
            assert_eq!(
                parse_snowman(&body(fields.clone())),
                Err(reason.to_string()),
                "{fields}"
            );
        }
        assert!(
            parse_snowman(br#"{"protocol":1,"user":"a","action":"roll","x":1,"z":1,"r":0.1}"#)
                .unwrap_err()
                .starts_with("install")
        );
        assert!(parse_snowman(br#"{"protocol":2,"user":"a","install":"i"}"#)
            .unwrap_err()
            .contains("newer"));
    }

    #[test]
    fn a_snowball_is_rolled_moved_dressed_and_stacked() {
        let mut state = office();
        let changes = state.changes();
        let first = state
            .build_snowman(&by("a", roll(3.0, 1.0, 0.3)), SNOW, T0)
            .unwrap();
        assert_eq!(
            first,
            [Snowman {
                id: 1,
                x: 3.0,
                z: 1.0,
                balls: vec![Ball {
                    r: 0.3,
                    x: 3.0,
                    z: 1.0
                }],
                parts: BTreeSet::new(),
                by: "a".into(),
                at: T0,
            }]
        );
        state
            .build_snowman(&by("b", roll(5.0, 2.0, 0.2)), SNOW, T0 + 1)
            .unwrap();
        state
            .build_snowman(&by("b", roll(5.5, 2.5, 0.12)), SNOW, T0 + 2)
            .unwrap();

        // Anyone moves anyone's: the snowman stands elsewhere, its ball where it was rolled.
        let moved = state
            .build_snowman(
                &by(
                    "b",
                    SnowAction::Move {
                        id: 1,
                        x: 4.0,
                        z: 1.5,
                    },
                ),
                SNOW,
                T0 + 3,
            )
            .unwrap();
        assert_eq!((moved[0].x, moved[0].z, moved[0].at), (4.0, 1.5, T0 + 3));
        assert_eq!((moved[0].balls[0].x, moved[0].balls[0].z), (3.0, 1.0));

        // Dressed in any order, told in the order of the parts; taking off what it does not wear
        // changes nothing, not even `at`.
        let dress = |id, part, on| SnowAction::Decorate { id, part, on };
        state
            .build_snowman(&by("a", dress(2, Part::Hat, true)), SNOW, T0 + 4)
            .unwrap();
        state
            .build_snowman(&by("a", dress(3, Part::Eyes, true)), SNOW, T0 + 5)
            .unwrap();
        let undressed = state
            .build_snowman(&by("a", dress(3, Part::Scarf, false)), SNOW, T0 + 6)
            .unwrap();
        assert_eq!(undressed[2].at, T0 + 5);

        // Snowman 2 on 1: the larger ball below, each where it was rolled, the parts together, at 1's
        // place and by 1's builder; 2 is gone.
        let stacked = state
            .build_snowman(&by("b", SnowAction::Stack { id: 2, onto: 1 }), SNOW, T0 + 7)
            .unwrap();
        assert_eq!(stacked.len(), 2);
        let one = &stacked[0];
        assert_eq!(
            (one.id, one.x, one.z, one.by.as_str(), one.at),
            (1, 4.0, 1.5, "a", T0 + 7)
        );
        assert_eq!(
            one.balls,
            [
                Ball {
                    r: 0.3,
                    x: 3.0,
                    z: 1.0
                },
                Ball {
                    r: 0.2,
                    x: 5.0,
                    z: 2.0
                }
            ]
        );
        assert_eq!(one.parts, BTreeSet::from([Part::Hat]));
        // 1 (two balls) on 3: the largest still below, 3's place and builder kept.
        let tall = state
            .build_snowman(&by("a", SnowAction::Stack { id: 1, onto: 3 }), SNOW, T0 + 8)
            .unwrap();
        assert_eq!(tall.len(), 1);
        let three = &tall[0];
        assert_eq!((three.id, three.x, three.by.as_str()), (3, 5.5, "b"));
        let radii: Vec<f64> = three.balls.iter().map(|ball| ball.r).collect();
        assert_eq!(radii, [0.3, 0.2, 0.12]);
        assert_eq!(three.parts, BTreeSet::from([Part::Eyes, Part::Hat]));
        let text = serde_json::to_value(three).unwrap();
        assert_eq!(text["parts"], json!(["eyes", "hat"]));
        assert_eq!(text["balls"][2], json!({ "r": 0.12, "x": 5.5, "z": 2.5 }));

        // A fourth ball is too tall; an id that is gone is unknown.
        state
            .build_snowman(&by("a", roll(1.0, 1.0, 0.1)), SNOW, T0 + 9)
            .unwrap();
        assert_eq!(
            state.build_snowman(
                &by("a", SnowAction::Stack { id: 4, onto: 3 }),
                SNOW,
                T0 + 10
            ),
            Err(Refusal::TooTall)
        );
        for action in [
            SnowAction::Stack { id: 1, onto: 3 },
            SnowAction::Stack { id: 4, onto: 2 },
            SnowAction::Move {
                id: 2,
                x: 1.0,
                z: 1.0,
            },
            dress(9, Part::Nose, true),
        ] {
            assert_eq!(
                state.build_snowman(&by("a", action.clone()), SNOW, T0 + 11),
                Err(Refusal::UnknownSnowman),
                "{action:?}"
            );
        }
        // Ids are never given twice, whatever melted.
        let next = state
            .build_snowman(&by("a", roll(2.0, 2.0, 0.1)), SNOW, T0 + 12)
            .unwrap();
        assert_eq!(next.last().unwrap().id, 5);
        assert_eq!(state.changes(), changes, "nothing of the snow is saved");
        let file: serde_json::Value = serde_json::from_slice(&state.to_file()).unwrap();
        assert!(!file.to_string().contains("snow"), "{file}");
    }

    #[test]
    fn only_the_new_years_room_has_snow() {
        let mut state = office();
        state
            .build_snowman(&by("a", roll(1.0, 1.0, 0.1)), SNOW, T0)
            .unwrap();
        assert_eq!(state.snowmen_for(SNOW).unwrap().len(), 1);
        // The season over: the snow melts, and nothing can be built until it comes again.
        assert_eq!(state.snowmen_for(None), None);
        assert_eq!(state.snowmen_for(SNOW), Some(Vec::new()));
        state
            .build_snowman(&by("a", roll(1.0, 1.0, 0.1)), SNOW, T0 + 1)
            .unwrap();
        assert_eq!(
            state.build_snowman(&by("a", roll(1.0, 1.0, 0.1)), Some("spring"), T0 + 2),
            Err(Refusal::NoSnow)
        );
        assert_eq!(
            state.snowmen_for(SNOW),
            Some(Vec::new()),
            "melted by the refusal too"
        );
        let again = state
            .build_snowman(&by("a", roll(1.0, 1.0, 0.1)), SNOW, T0 + 3)
            .unwrap();
        assert_eq!(again[0].id, 3, "ids go on after a melt");
    }

    #[test]
    fn who_may_build_and_in_which_order_they_are_refused() {
        let mut state = office();
        let ball = roll(1.0, 1.0, 0.1);
        let stranger = BuildSnowman {
            install: "nope".into(),
            ..by("a", ball.clone())
        };
        assert_eq!(
            state.build_snowman(&stranger, None, T0),
            Err(Refusal::UnknownInstall)
        );
        state.standings.insert(
            "a".into(),
            Standing {
                banned: true,
                ..Standing::default()
            },
        );
        assert_eq!(
            state.build_snowman(&by("a", ball.clone()), None, T0),
            Err(Refusal::Banned)
        );
        // Silenced in the chat, but not in the snow.
        state.standings.insert(
            "a".into(),
            Standing {
                muted: true,
                ..Standing::default()
            },
        );
        assert_eq!(
            state.build_snowman(&by("a", ball.clone()), None, T0),
            Err(Refusal::NoSnow)
        );
        assert!(state.build_snowman(&by("a", ball), SNOW, T0).is_ok());
    }

    #[test]
    fn the_limits_on_building_slide_and_count_only_what_was_done() {
        let mut state = office();
        let ball = roll(1.0, 1.0, 0.1);
        for n in 0..ROLL_COUNT as u64 {
            state
                .build_snowman(&by("a", ball.clone()), SNOW, T0 + n)
                .unwrap();
        }
        let now = T0 + ROLL_COUNT as u64;
        assert_eq!(
            state.build_snowman(&by("a", ball.clone()), SNOW, now),
            Err(Refusal::TooFast)
        );
        // Moving still may; someone else may still roll.
        let move_one = SnowAction::Move {
            id: 1,
            x: 2.0,
            z: 2.0,
        };
        state
            .build_snowman(&by("a", move_one.clone()), SNOW, now)
            .unwrap();
        state
            .build_snowman(&by("b", ball.clone()), SNOW, now)
            .unwrap();
        // Ten minutes after the first roll it no longer counts.
        state
            .build_snowman(&by("a", ball.clone()), SNOW, T0 + ROLL_WINDOW_MS)
            .unwrap();

        // Thirty requests of any kind a minute; a refused one counts for nothing.
        let mut other = office();
        other
            .build_snowman(&by("b", ball.clone()), SNOW, T0)
            .unwrap();
        for n in 0..ACT_COUNT as u64 {
            assert_eq!(
                other.build_snowman(&by("a", SnowAction::Stack { id: 9, onto: 1 }), SNOW, T0 + n),
                Err(Refusal::UnknownSnowman)
            );
        }
        for n in 0..ACT_COUNT as u64 {
            other
                .build_snowman(&by("a", move_one.clone()), SNOW, T0 + 100 + n)
                .unwrap();
        }
        assert_eq!(
            other.build_snowman(&by("a", move_one.clone()), SNOW, T0 + 200),
            Err(Refusal::TooFast)
        );
        other
            .build_snowman(&by("a", move_one), SNOW, T0 + 100 + ACT_WINDOW_MS)
            .unwrap();
        assert!(reason(Refusal::TooFast).contains("snowman"));
        assert_eq!(reason(Refusal::NoSnow), Refusal::NoSnow.reason());
    }

    #[test]
    fn a_full_office_melts_its_oldest_plain_snowman_or_refuses() {
        let mut state = office();
        // Forty snowmen, rolled by two people a while apart, so no limit stops them.
        for n in 0..MAX_SNOWMEN as u64 {
            let user = if n % 2 == 0 { "a" } else { "b" };
            let at = T0 + (n / 2) * ROLL_WINDOW_MS;
            state
                .build_snowman(&by(user, roll(1.0, 1.0, 0.1)), SNOW, at)
                .unwrap();
        }
        let later = T0 + 40 * ROLL_WINDOW_MS;
        // Snowman 1 changed last of all: 2 is now the one left unchanged the longest.
        state
            .build_snowman(
                &by(
                    "a",
                    SnowAction::Move {
                        id: 1,
                        x: 2.0,
                        z: 2.0,
                    },
                ),
                SNOW,
                later,
            )
            .unwrap();
        let full = state
            .build_snowman(&by("a", roll(3.0, 3.0, 0.2)), SNOW, later + 1)
            .unwrap();
        assert_eq!(full.len(), MAX_SNOWMEN);
        assert!(full.iter().all(|snowman| snowman.id != 2), "2 melted");
        assert_eq!(full.last().unwrap().id, 41);

        // Every one dressed: no room, and nothing melts.
        let ids: Vec<u64> = full.iter().map(|snowman| snowman.id).collect();
        let mut at = later + 2 * ACT_WINDOW_MS;
        for id in ids {
            at += ACT_WINDOW_MS;
            state
                .build_snowman(
                    &by(
                        "b",
                        SnowAction::Decorate {
                            id,
                            part: Part::Nose,
                            on: true,
                        },
                    ),
                    SNOW,
                    at,
                )
                .unwrap();
        }
        assert_eq!(
            state.build_snowman(&by("a", roll(3.0, 3.0, 0.2)), SNOW, at + 1),
            Err(Refusal::SnowFull)
        );
        assert_eq!(state.snowmen_for(SNOW).unwrap().len(), MAX_SNOWMEN);
    }

    #[test]
    fn the_admin_melts_every_snowman_with_a_line_in_the_log() {
        let mut state = office();
        assert_eq!(state.melt_snowmen(T0), 0);
        assert!(state.log.is_empty(), "nothing melted, nothing to log");
        state
            .build_snowman(&by("a", roll(1.0, 1.0, 0.1)), SNOW, T0)
            .unwrap();
        state
            .build_snowman(&by("b", roll(2.0, 1.0, 0.1)), SNOW, T0)
            .unwrap();
        assert_eq!(state.melt_snowmen(T0 + 1), 2);
        assert_eq!(state.snowmen_for(SNOW), Some(Vec::new()));
        assert!(state
            .log
            .last()
            .unwrap()
            .what
            .contains("Kardan adamlar eritildi: 2."));
    }

    #[test]
    fn a_ball_is_rolled_straight_onto_a_snowman() {
        let mut state = office();
        let onto = |x: f64, r: f64, onto: u64| {
            let action = json!({ "action": "roll", "x": x, "z": 2, "r": r, "onto": onto });
            by("b", parse_snowman(&body(action)).unwrap().action)
        };
        state
            .build_snowman(&by("a", roll(1.0, 1.0, 0.2)), SNOW, T0)
            .unwrap();
        state
            .build_snowman(&onto(2.0, 0.3, 1), SNOW, T0 + 1)
            .unwrap();
        state
            .build_snowman(&onto(3.0, 0.1, 1), SNOW, T0 + 2)
            .unwrap();
        let snowmen = state.snowmen_for(SNOW).unwrap();
        assert_eq!(snowmen.len(), 1);
        assert_eq!(
            (snowmen[0].x, snowmen[0].by.as_str()),
            (1.0, "a"),
            "it stays where it stood"
        );
        let balls: Vec<(f64, f64)> = snowmen[0]
            .balls
            .iter()
            .map(|ball| (ball.r, ball.x))
            .collect();
        assert_eq!(balls, [(0.3, 2.0), (0.2, 1.0), (0.1, 3.0)]);
        assert_eq!(
            state.build_snowman(&onto(3.0, 0.1, 1), SNOW, T0 + 3),
            Err(Refusal::TooTall)
        );
        assert_eq!(
            state.build_snowman(&onto(3.0, 0.1, 9), SNOW, T0 + 4),
            Err(Refusal::UnknownSnowman)
        );
        let wrong = json!({ "action": "roll", "x": 1, "z": 2, "r": 0.1, "onto": "1" });
        assert_eq!(
            parse_snowman(&body(wrong)).unwrap_err(),
            "onto: must be a positive integer"
        );
    }

    #[test]
    fn the_way_of_a_pushed_ball_is_told_until_it_is_snowed_over() {
        let mut state = office();
        let trail = |state: &mut State, now: u64| state.plow_for(SNOW, now).unwrap().trail;
        // Looking along z, a ball of 20 cm is 37 cm ahead.
        state.snow.pushed(2.0, 3.05, 0.0, ("roll", "ball.200"), T0);
        // A little further on it is still over the same cell, and later over the next.
        state
            .snow
            .pushed(2.0, 3.06, 0.0, ("roll", "ball.210"), T0 + 1000);
        state
            .snow
            .pushed(2.0, 3.3, 0.0, ("roll", "ball.220"), T0 + 2000);
        // Nobody pushes anything here.
        state
            .snow
            .pushed(5.0, 5.0, 0.0, ("sit", "seat.1"), T0 + 2000);
        state
            .snow
            .pushed(5.0, 5.0, 0.0, ("roll", "ball.big"), T0 + 2000);
        assert_eq!(
            trail(&mut state, T0 + 2000),
            vec![[200, 344, 21, T0 / 1000 + 1], [200, 369, 22, T0 / 1000 + 2]]
        );
        assert_eq!(trail(&mut state, T0 + 1000 + TRAIL_MS + 1000).len(), 1);
        assert!(trail(&mut state, T0 + 3000 + TRAIL_MS + 1000).is_empty());
        for step in 0..1000_u32 {
            let (x, z) = (f64::from(step % 50) * 0.21, f64::from(step / 50) * 0.21);
            state
                .snow
                .pushed(x, z, 0.0, ("roll", "ball.100"), T0 + u64::from(step) * 1000);
        }
        let kept = trail(&mut state, T0 + 999_000);
        assert_eq!(kept.len(), MAX_TRAIL);
        assert_eq!(kept[MAX_TRAIL - 1][3], T0 / 1000 + 999);
        // Nobody sees any of it without snow, and the end of the season forgets it.
        assert_eq!(state.plow_for(None, T0 + 999_000), None);
        state.snowmen_for(None);
        assert!(trail(&mut state, T0 + 999_000).is_empty());
    }

    #[test]
    fn someone_sends_the_plough_out_and_it_is_not_sent_again_at_once() {
        let mut state = office();
        assert_eq!(state.plow_for(None, T0), None);
        assert_eq!(state.plow_for(SNOW, T0), Some(PlowView::default()));
        let plow = |user: &str| by(user, SnowAction::Plow);
        assert_eq!(
            state.build_snowman(&plow("a"), None, T0),
            Err(Refusal::NoSnow)
        );
        state.build_snowman(&plow("a"), SNOW, T0).unwrap();
        let sent = PlowView {
            start: Some(T0),
            by: Some("a".into()),
            ..PlowView::default()
        };
        assert_eq!(state.plow_for(SNOW, T0), Some(sent.clone()));
        assert_eq!(
            state.build_snowman(&plow("b"), SNOW, T0 + PLOW_AGAIN_MS - 1),
            Err(Refusal::PlowBusy)
        );
        assert_eq!(state.plow_for(SNOW, T0), Some(sent));
        state
            .build_snowman(&plow("b"), SNOW, T0 + PLOW_AGAIN_MS)
            .unwrap();
        let again = state.plow_for(SNOW, T0 + PLOW_AGAIN_MS).unwrap();
        assert_eq!(again.by.as_deref(), Some("b"));
        // The run before is told too, so someone who comes now sees the same snow.
        assert_eq!(again.before, Some(T0));
        assert_eq!(
            parse_snowman(&body(json!({ "action": "plow" })))
                .unwrap()
                .action,
            SnowAction::Plow
        );
    }
}
