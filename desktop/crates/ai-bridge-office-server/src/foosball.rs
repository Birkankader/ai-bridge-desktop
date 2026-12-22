//! The office's foosball table (docs/desktop/OFFICE.md, "Foosball"): a game takes one coin, the same
//! coin the music box takes, against the computer or against someone in the office.
//!
//! This server knows no rules of the game. The app of the one who started a match (the host) works out
//! the ball and posts what it sees as a frame of numbers; the other player's app posts their rods the
//! same way; each request is answered with the newest frame of the other side, and anyone else in the
//! room is answered with the host's, so they watch the match on the table. Matches live in memory only.
//!
//! What is kept in `office.json` is what the admin set ([`Rules`]: whether the table is open, who gets
//! a share of each coin and how much), how much that share has brought so far, and who won the matches
//! between people of the last week.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{self, PROTOCOL};
use crate::state::{Refusal, RoomState, ShopView, State};

/// The catalog's thing a match is played on.
pub const TABLE: &str = "fun.foosball";
/// How long an invitation waits for its answer.
pub const INVITE_MS: u64 = 60_000;
/// How long a player whose app says nothing is waited for; then the other one wins.
pub const GONE_MS: u64 = 15_000;
/// How long the players' apps may take to say something for the first time.
pub const ARRIVE_MS: u64 = 30_000;
/// No match is longer than this.
pub const MATCH_MS: u64 = 20 * 60 * 1000;
/// How long a match that ended is still told to those who ask for it, so both players see how.
pub const TOLD_MS: u64 = 20_000;
/// How many invitations one person may send within [`INVITE_RATE_MS`].
pub const INVITE_RATE: usize = 5;
pub const INVITE_RATE_MS: u64 = 2 * 60 * 1000;
/// How long a win counts in the week's list.
pub const WEEK_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// The most people in the week's list.
const WINNERS: usize = 5;
/// The most wins kept, the newest: far more than a week of one table.
const MAX_RESULTS: usize = 2_000;
/// The most numbers of one frame, and how large each may be.
const MAX_FRAME: usize = 48;
const MAX_NUMBER: f64 = 10_000.0;
/// The most goals one side of a match may have.
const MAX_GOALS: u64 = 99;

/// What the admin set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rules {
    /// Whether anyone may play.
    pub on: bool,
    /// How much of the price of each coin played goes to `keeper`, in percent.
    pub share: u8,
    /// The person who gets that share; empty for nobody.
    pub keeper: String,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            on: true,
            share: 25,
            keeper: String::new(),
        }
    }
}

impl Rules {
    pub fn checked(mut self) -> Rules {
        self.share = self.share.min(100);
        self
    }
}

/// One match between two people, won.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Won {
    pub at: u64,
    pub by: String,
    pub over: String,
}

/// Everything about foosball. The matches and what their limits count are in memory only.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Foosball {
    pub rules: Rules,
    /// Tokens the share has brought to whoever the admin chose, in all.
    pub shared: u64,
    pub results: Vec<Won>,
    #[serde(skip)]
    matches: Vec<Match>,
    #[serde(skip)]
    last_id: u64,
    #[serde(skip)]
    invites: BTreeMap<String, Vec<u64>>,
}

impl Foosball {
    pub fn checked(mut self) -> Foosball {
        self.rules = self.rules.checked();
        let extra = self.results.len().saturating_sub(MAX_RESULTS);
        self.results.drain(..extra);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Invited,
    Playing,
    Over,
}

/// How a match, or an invitation to one, ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    /// Played to its end.
    Played,
    /// One of the two left it, or their app went away.
    Left,
    /// The one invited said no.
    Declined,
    /// The one who invited took it back.
    Cancelled,
    /// Nobody answered, or the match took too long.
    Expired,
}

/// A match as everyone sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MatchView {
    pub id: u64,
    /// The thing in the office it is played on.
    pub table: u64,
    /// Who started it, and whose app works out the ball.
    pub by: String,
    /// The other player; absent against the computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub stage: Stage,
    /// When its stage began, on the server's clock.
    pub since: u64,
    pub score: [u64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
    /// Who won; absent while nobody did, and when the computer did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winner: Option<String>,
}

/// The newest numbers of one side, and when that side was last heard.
#[derive(Debug, Clone, Default)]
struct Side {
    frame: Vec<f64>,
    seq: u64,
    heard: Option<u64>,
}

#[derive(Debug, Clone)]
struct Match {
    view: MatchView,
    host: Side,
    guest: Side,
}

impl Match {
    fn has(&self, user: &str) -> bool {
        self.view.by == user || self.view.to.as_deref() == Some(user)
    }

    fn live(&self) -> bool {
        self.view.stage != Stage::Over
    }

    /// The other of the two players; none against the computer.
    fn other(&self, user: &str) -> Option<String> {
        if self.view.by == user {
            self.view.to.clone()
        } else {
            Some(self.view.by.clone())
        }
    }

    fn finish(&mut self, end: End, winner: Option<String>, now: u64) {
        self.view.stage = Stage::Over;
        self.view.since = now;
        self.view.end = Some(end);
        self.view.winner = winner;
    }

    /// Whether `side` has said nothing for too long.
    fn gone(&self, side: &Side, now: u64) -> bool {
        match side.heard {
            Some(heard) => now.saturating_sub(heard) > GONE_MS,
            None => now.saturating_sub(self.view.since) > ARRIVE_MS,
        }
    }
}

/// One row of the week's winners.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Wins {
    pub id: String,
    pub wins: u64,
}

/// Foosball as a caller sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoosballView {
    pub coin_price: u64,
    /// The caller's own coins, the ones of the music box.
    pub coins: u32,
    /// Who gets `share` percent of each coin played; both absent while nobody does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keeper: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<u8>,
    /// The matches being played and the invitations waiting.
    pub matches: Vec<MatchView>,
    /// Who won the most matches against others in the last seven days, the most first.
    pub wins: Vec<Wins>,
}

/// The answer to `POST /v1/foosball/start`, `/accept` and `/leave`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoosballAnswer {
    pub protocol: u64,
    pub shop: ShopView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foosball: Option<FoosballView>,
    /// The match the request was about, as it is now.
    #[serde(rename = "match")]
    pub game: MatchView,
}

/// The answer to `POST /v1/foosball/frame`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FrameAnswer {
    pub protocol: u64,
    #[serde(rename = "match")]
    pub game: MatchView,
    /// The number of the newest frame of the other side; 0 while there is none.
    pub seq: u64,
    /// That frame, when it is newer than the one the caller has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Vec<f64>>,
}

/// A checked `POST /v1/foosball/start`: a match on the thing `table`, against `to` or the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub user: String,
    pub install: String,
    pub table: u64,
    pub to: Option<String>,
}

/// A checked `POST /v1/foosball/accept` or `/leave`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub user: String,
    pub install: String,
    pub id: u64,
}

/// A checked `POST /v1/foosball/frame`.
#[derive(Debug, Clone, PartialEq)]
pub struct Exchange {
    pub user: String,
    pub install: String,
    pub id: u64,
    /// The number of the newest frame the caller has of the other side.
    pub after: u64,
    pub frame: Option<Vec<f64>>,
    pub score: Option<[u64; 2]>,
    pub over: bool,
}

fn positive(map: &serde_json::Map<String, Value>, field: &str) -> Result<u64, String> {
    map.get(field)
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| format!("{field}: must be a positive integer"))
}

pub fn parse_start(body: &[u8]) -> Result<Start, String> {
    let map = protocol::object(body)?;
    Ok(Start {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        table: positive(&map, "table")?,
        to: match map.get("to") {
            None | Some(Value::Null) => None,
            value => Some(protocol::login("to", value)?),
        },
    })
}

pub fn parse_named(body: &[u8]) -> Result<Named, String> {
    let map = protocol::object(body)?;
    Ok(Named {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        id: positive(&map, "match")?,
    })
}

pub fn parse_exchange(body: &[u8]) -> Result<Exchange, String> {
    let map = protocol::object(body)?;
    let frame = match map.get("frame") {
        None | Some(Value::Null) => None,
        Some(Value::Array(numbers)) if numbers.len() <= MAX_FRAME => Some(
            numbers
                .iter()
                .map(|n| n.as_f64().filter(|n| n.abs() <= MAX_NUMBER))
                .collect::<Option<Vec<f64>>>()
                .ok_or_else(|| format!("frame: numbers of at most {MAX_NUMBER}"))?,
        ),
        Some(_) => return Err(format!("frame: a list of at most {MAX_FRAME} numbers")),
    };
    let score = match map.get("score") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let goals: Option<Vec<u64>> = value
                .as_array()
                .map(|sides| sides.iter().filter_map(Value::as_u64).collect());
            match goals.as_deref() {
                Some([a, b]) if *a <= MAX_GOALS && *b <= MAX_GOALS => Some([*a, *b]),
                _ => return Err(format!("score: two integers from 0 to {MAX_GOALS}")),
            }
        }
    };
    Ok(Exchange {
        user: protocol::user(map.get("user"))?,
        install: protocol::install(map.get("install"))?,
        id: positive(&map, "match")?,
        after: map.get("after").and_then(Value::as_u64).unwrap_or_default(),
        frame,
        score,
        over: map.get("over") == Some(&Value::Bool(true)),
    })
}

/// Why a request about a match was refused, for the refusals another part of the office shares.
pub fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NoCoin => "a game takes a coin; buy one first",
        Refusal::NotHere => "they are not in the office now",
        Refusal::TooFast => "at most 5 invitations in 2 minutes; wait a little",
        other => other.reason(),
    }
}

impl State {
    /// Starts a match against the computer for one of the caller's coins, or invites someone to one:
    /// that takes the coin only when they say yes. Returns the match.
    pub fn start_foosball(&mut self, start: &Start, now: u64) -> Result<MatchView, Refusal> {
        self.tidy_foosball(now);
        self.may_play(&start.user, &start.install)?;
        let stands = self
            .room_items
            .iter()
            .any(|thing| thing.id == start.table && thing.item == TABLE && thing.place.is_some());
        if !stands {
            return Err(Refusal::NoTable);
        }
        let live = || self.foosball.matches.iter().filter(|game| game.live());
        if live().any(|game| game.has(&start.user)) {
            return Err(Refusal::Playing);
        }
        if live().any(|game| game.view.table == start.table) {
            return Err(Refusal::TableBusy);
        }
        if let Some(to) = &start.to {
            if self.is_muted(&start.user) {
                return Err(Refusal::Muted);
            }
            if *to == start.user {
                return Err(Refusal::SelfMatch);
            }
            let Some(person) = self.people.get(to) else {
                return Err(Refusal::UnknownPerson);
            };
            if self.is_banned(to) || person.current_state(now) == RoomState::Offline {
                return Err(Refusal::NotHere);
            }
            if live().any(|game| game.has(to)) {
                return Err(Refusal::TheyPlay);
            }
            if self.coins_of(&start.user) == 0 {
                return Err(Refusal::NoCoin);
            }
            let sent = self.foosball.invites.entry(start.user.clone()).or_default();
            sent.retain(|at| now.saturating_sub(*at) < INVITE_RATE_MS);
            if sent.len() >= INVITE_RATE {
                return Err(Refusal::TooFast);
            }
            sent.push(now);
        } else {
            self.take_coin(&start.user)?;
        }
        // Past the clock, so an id from before a restart is never another match's.
        let id = now.max(self.foosball.last_id.saturating_add(1));
        self.foosball.last_id = id;
        let view = MatchView {
            id,
            table: start.table,
            by: start.user.clone(),
            to: start.to.clone(),
            stage: if start.to.is_some() {
                Stage::Invited
            } else {
                Stage::Playing
            },
            since: now,
            score: [0, 0],
            end: None,
            winner: None,
        };
        self.foosball.matches.push(Match {
            view: view.clone(),
            host: Side::default(),
            guest: Side::default(),
        });
        Ok(view)
    }

    /// The one invited says yes: the coin of the one who invited is played and the match begins.
    pub fn accept_foosball(&mut self, named: &Named, now: u64) -> Result<MatchView, Refusal> {
        self.tidy_foosball(now);
        self.may_play(&named.user, &named.install)?;
        let place = self
            .foosball
            .matches
            .iter()
            .position(|game| {
                game.view.id == named.id
                    && game.view.stage == Stage::Invited
                    && game.view.to.as_deref() == Some(&named.user)
            })
            .ok_or(Refusal::UnknownMatch)?;
        let host = self.foosball.matches[place].view.by.clone();
        if let Err(refusal) = self.take_coin(&host) {
            // The coin went into the music box meanwhile.
            self.foosball.matches[place].finish(End::Cancelled, None, now);
            return Err(refusal);
        }
        let game = &mut self.foosball.matches[place];
        game.view.stage = Stage::Playing;
        game.view.since = now;
        Ok(game.view.clone())
    }

    /// Leaves a match, which the other player then wins; says no to an invitation; or takes one back.
    /// A match that is over stays as it ended.
    pub fn leave_foosball(&mut self, named: &Named, now: u64) -> Result<MatchView, Refusal> {
        self.tidy_foosball(now);
        if !self.knows(&named.user, &named.install) {
            return Err(Refusal::UnknownInstall);
        }
        let game = self
            .foosball
            .matches
            .iter_mut()
            .find(|game| game.view.id == named.id && game.has(&named.user))
            .ok_or(Refusal::UnknownMatch)?;
        match game.view.stage {
            Stage::Over => {}
            Stage::Invited if game.view.by == named.user => {
                game.finish(End::Cancelled, None, now);
            }
            Stage::Invited => game.finish(End::Declined, None, now),
            Stage::Playing => {
                let winner = game.other(&named.user);
                game.finish(End::Left, winner, now);
            }
        }
        let view = game.view.clone();
        self.note_wins(now);
        Ok(view)
    }

    /// Takes the caller's newest frame of a match they play and answers with the other side's; anyone
    /// else in the room is answered with the host's.
    pub fn exchange_foosball(&mut self, said: &Exchange, now: u64) -> Result<FrameAnswer, Refusal> {
        self.tidy_foosball(now);
        self.may_play(&said.user, &said.install)?;
        let game = self
            .foosball
            .matches
            .iter_mut()
            .find(|game| game.view.id == said.id)
            .ok_or(Refusal::UnknownMatch)?;
        let hosts = game.view.by == said.user;
        let plays = game.has(&said.user);
        if plays && game.view.stage == Stage::Playing {
            let side = if hosts {
                &mut game.host
            } else {
                &mut game.guest
            };
            side.heard = Some(now);
            if let Some(frame) = &said.frame {
                side.frame.clone_from(frame);
                side.seq += 1;
            }
            if hosts {
                if let Some(score) = said.score {
                    game.view.score = score;
                }
                if said.over {
                    let [ours, theirs] = game.view.score;
                    let winner = if ours > theirs {
                        Some(game.view.by.clone())
                    } else {
                        game.view.to.clone().filter(|_| theirs > ours)
                    };
                    game.finish(End::Played, winner, now);
                }
            }
        }
        let other = if hosts { &game.guest } else { &game.host };
        let answer = FrameAnswer {
            protocol: PROTOCOL,
            game: game.view.clone(),
            seq: other.seq,
            frame: (other.seq != said.after && other.seq > 0).then(|| other.frame.clone()),
        };
        if answer.game.stage == Stage::Over {
            self.note_wins(now);
        }
        Ok(answer)
    }

    /// Foosball as `caller` sees it at `now`; `None` while the admin closed the table.
    pub fn foosball_for(&mut self, caller: &str, now: u64) -> Option<FoosballView> {
        self.tidy_foosball(now);
        let Rules { on, share, keeper } = &self.foosball.rules;
        if !on {
            return None;
        }
        let shares = !keeper.is_empty() && *share > 0;
        Some(FoosballView {
            coin_price: self.catalog().music().coin_price,
            coins: self.coins_of(caller),
            keeper: shares.then(|| keeper.clone()),
            share: shares.then_some(*share),
            matches: self
                .foosball
                .matches
                .iter()
                .filter(|game| game.live())
                .map(|game| game.view.clone())
                .collect(),
            wins: self.winners(now),
        })
    }

    /// The answer to a request of `caller` about `game`.
    pub fn foosball_answer(&mut self, caller: &str, game: MatchView, now: u64) -> FoosballAnswer {
        FoosballAnswer {
            protocol: PROTOCOL,
            shop: self.shop_for(caller),
            foosball: self.foosball_for(caller, now),
            game,
        }
    }

    /// Puts what the admin set in force. Closing the table ends every match on it.
    pub fn set_foosball(&mut self, rules: Rules, now: u64) {
        let rules = rules.checked();
        if rules == self.foosball.rules {
            return;
        }
        let keeper = if rules.keeper.is_empty() || rules.share == 0 {
            "pay yok".to_owned()
        } else {
            format!("jetonların %{} payı {} kişisine", rules.share, rules.keeper)
        };
        let what = format!(
            "Langırt ayarları değişti: {}, {keeper}.",
            if rules.on { "açık" } else { "kapalı" }
        );
        if !rules.on {
            self.foosball.matches.clear();
        }
        self.foosball.rules = rules;
        self.note_act("", what, now);
    }

    /// Forgets someone the admin removed: no share goes to them and no win names them.
    pub(crate) fn forget_in_foosball(&mut self, user: &str) {
        if self.foosball.rules.keeper == user {
            self.foosball.rules.keeper.clear();
        }
        let named = |won: &Won| won.by == user || won.over == user;
        self.foosball.results.retain(|won| !named(won));
        self.foosball.matches.retain(|game| !game.has(user));
    }

    fn coins_of(&self, user: &str) -> u32 {
        self.wallets.get(user).map_or(0, |wallet| wallet.coins)
    }

    fn may_play(&self, user: &str, install: &str) -> Result<(), Refusal> {
        if !self.knows(user, install) {
            return Err(Refusal::UnknownInstall);
        }
        if self.is_banned(user) {
            return Err(Refusal::Banned);
        }
        if !self.foosball.rules.on {
            return Err(Refusal::FoosballOff);
        }
        Ok(())
    }

    /// Plays one coin of `user`'s: it is gone, and the admin's share of its price goes to the person
    /// they chose. Nobody gets a share of their own coin.
    fn take_coin(&mut self, user: &str) -> Result<(), Refusal> {
        let wallet = self
            .wallets
            .get_mut(user)
            .filter(|wallet| wallet.coins > 0)
            .ok_or(Refusal::NoCoin)?;
        wallet.coins -= 1;
        self.changes += 1;
        let price = self.catalog().music().coin_price;
        let Rules { share, keeper, .. } = &self.foosball.rules;
        let tokens = price / 100 * u64::from(*share) + price % 100 * u64::from(*share) / 100;
        if tokens > 0 && !keeper.is_empty() && keeper != user {
            let theirs = self.wallets.entry(keeper.clone()).or_default();
            theirs.received = theirs.received.saturating_add(tokens);
            self.foosball.shared = self.foosball.shared.saturating_add(tokens);
        }
        Ok(())
    }

    /// Ends what has waited or run too long, and drops the matches nobody has to be told of any more.
    fn tidy_foosball(&mut self, now: u64) {
        for game in &mut self.foosball.matches {
            let since = now.saturating_sub(game.view.since);
            match game.view.stage {
                Stage::Invited if since > INVITE_MS => game.finish(End::Expired, None, now),
                Stage::Playing => {
                    let host_gone = game.gone(&game.host, now);
                    let guest_gone = game.view.to.is_some() && game.gone(&game.guest, now);
                    if host_gone && guest_gone || since > MATCH_MS {
                        game.finish(End::Expired, None, now);
                    } else if host_gone {
                        let winner = game.view.to.clone();
                        game.finish(End::Left, winner, now);
                    } else if guest_gone {
                        let winner = Some(game.view.by.clone());
                        game.finish(End::Left, winner, now);
                    }
                }
                _ => {}
            }
        }
        self.note_wins(now);
        self.foosball
            .matches
            .retain(|game| game.live() || now.saturating_sub(game.view.since) <= TOLD_MS);
        self.foosball.invites.retain(|_, sent| {
            sent.retain(|at| now.saturating_sub(*at) < INVITE_RATE_MS);
            !sent.is_empty()
        });
    }

    /// Writes down who won the matches between two people that ended at `now`, each once.
    fn note_wins(&mut self, now: u64) {
        let mut changed = false;
        for game in &mut self.foosball.matches {
            if game.live() || game.view.since != now {
                continue;
            }
            // Both sides go once a match is written down, so no later call at `now` counts it again.
            let (Some(winner), Some(to)) = (&game.view.winner, &game.view.to) else {
                continue;
            };
            if game.host.heard.is_none() || game.guest.heard.is_none() {
                continue;
            }
            let over = if winner == to { &game.view.by } else { to };
            self.foosball.results.push(Won {
                at: now,
                by: winner.clone(),
                over: over.clone(),
            });
            game.host.heard = None;
            game.guest.heard = None;
            changed = true;
        }
        if changed {
            self.foosball
                .results
                .retain(|won| now.saturating_sub(won.at) < WEEK_MS);
            let extra = self.foosball.results.len().saturating_sub(MAX_RESULTS);
            self.foosball.results.drain(..extra);
            self.changes += 1;
        }
    }

    fn winners(&self, now: u64) -> Vec<Wins> {
        let mut wins: BTreeMap<&str, u64> = BTreeMap::new();
        for won in &self.foosball.results {
            if now.saturating_sub(won.at) < WEEK_MS {
                *wins.entry(&won.by).or_default() += 1;
            }
        }
        let mut rows: Vec<Wins> = wins
            .into_iter()
            .map(|(id, wins)| Wins {
                id: id.to_owned(),
                wins,
            })
            .collect();
        rows.sort_by(|a, b| b.wins.cmp(&a.wins).then_with(|| a.id.cmp(&b.id)));
        rows.truncate(WINNERS);
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{MusicCoin, Place};
    use crate::state::{RoomItem, Wallet};
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;

    fn enter(state: &mut State, user: &str, now: u64) {
        let body = json!({
            "protocol": 1, "user": user, "name": user, "install": "i1", "state": "idle", "usage": {}
        });
        let presence = protocol::parse_presence(body.to_string().as_bytes()).unwrap();
        state.presence(&presence, now, jiff::civil::date(2026, 12, 22));
    }

    /// `a`, `b` and `c` in the room with two coins each, and a table with the id 7.
    fn office() -> State {
        let mut state = State::default();
        for user in ["a", "b", "c"] {
            enter(&mut state, user, T0);
            let wallet = Wallet {
                coins: 2,
                ..Wallet::default()
            };
            state.wallets.insert(user.into(), wallet);
        }
        state.room_items.push(RoomItem {
            id: 7,
            item: TABLE.into(),
            owner: "c".into(),
            place: Some(Place {
                x: 1.0,
                z: 1.0,
                turn: 0.0,
                floor: None,
            }),
        });
        state
    }

    fn start(user: &str, to: Option<&str>) -> Start {
        Start {
            user: user.into(),
            install: "i1".into(),
            table: 7,
            to: to.map(str::to_owned),
        }
    }

    fn named(user: &str, id: u64) -> Named {
        Named {
            user: user.into(),
            install: "i1".into(),
            id,
        }
    }

    fn says(user: &str, id: u64) -> Exchange {
        Exchange {
            user: user.into(),
            install: "i1".into(),
            id,
            after: 0,
            frame: None,
            score: None,
            over: false,
        }
    }

    #[test]
    fn a_game_against_the_computer_takes_a_coin_and_shares_its_price() {
        let mut state = office();
        let price = state.catalog().music().coin_price;
        state.set_foosball(
            Rules {
                keeper: "c".into(),
                ..Rules::default()
            },
            T0,
        );
        let game = state.start_foosball(&start("a", None), T0).unwrap();
        assert_eq!(game.stage, Stage::Playing);
        assert_eq!(state.wallets["a"].coins, 1);
        assert_eq!(state.wallets["c"].received, price / 4);
        assert_eq!(state.foosball.shared, price / 4);
        // One table, one match; and one match a person.
        assert_eq!(
            state.start_foosball(&start("b", None), T0),
            Err(Refusal::TableBusy)
        );
        assert_eq!(
            state.start_foosball(&start("a", None), T0),
            Err(Refusal::Playing)
        );
        state.leave_foosball(&named("a", game.id), T0).unwrap();
        // The keeper's own coin brings them nothing, and a win over the computer is no win.
        state.start_foosball(&start("c", None), T0).unwrap();
        assert_eq!(state.wallets["c"].received, price / 4);
        assert!(state.foosball_for("a", T0).unwrap().wins.is_empty());
    }

    #[test]
    fn the_admin_chooses_the_share_and_nobody_chosen_gets_none() {
        let mut state = office();
        let price = state.catalog().music().coin_price;
        state.start_foosball(&start("a", None), T0).unwrap();
        assert_eq!(state.foosball.shared, 0);
        let rules = Rules {
            on: true,
            share: 40,
            keeper: "b".into(),
        };
        state.set_foosball(rules, T0);
        let later = T0 + ARRIVE_MS + 1;
        for user in ["a", "b", "c"] {
            enter(&mut state, user, later);
        }
        state.start_foosball(&start("c", None), later).unwrap();
        assert_eq!(state.wallets["b"].received, price * 2 / 5);
        let view = state.foosball_for("a", later).unwrap();
        assert_eq!((view.keeper.as_deref(), view.share), (Some("b"), Some(40)));
        state.forget_in_foosball("b");
        assert_eq!(state.foosball_for("a", later).unwrap().keeper, None);
    }

    #[test]
    fn an_invitation_takes_the_coin_only_when_it_is_accepted() {
        let mut state = office();
        let game = state.start_foosball(&start("a", Some("b")), T0).unwrap();
        assert_eq!(game.stage, Stage::Invited);
        assert_eq!(state.wallets["a"].coins, 2);
        assert_eq!(
            state.accept_foosball(&named("c", game.id), T0),
            Err(Refusal::UnknownMatch),
            "only the one invited says yes"
        );
        let playing = state.accept_foosball(&named("b", game.id), T0 + 5).unwrap();
        assert_eq!(playing.stage, Stage::Playing);
        assert_eq!(state.wallets["a"].coins, 1);
        assert_eq!(state.wallets["b"].coins, 2);

        let mut state = office();
        let game = state.start_foosball(&start("a", Some("b")), T0).unwrap();
        let no = state.leave_foosball(&named("b", game.id), T0).unwrap();
        assert_eq!((no.stage, no.end), (Stage::Over, Some(End::Declined)));
        // The one who asked learns of it from the match itself.
        let told = state.exchange_foosball(&says("a", game.id), T0).unwrap();
        assert_eq!(told.game.end, Some(End::Declined));
        assert_eq!(state.wallets["a"].coins, 2);
        let game = state.start_foosball(&start("a", Some("b")), T0).unwrap();
        let late = state
            .exchange_foosball(&says("a", game.id), T0 + INVITE_MS + 1)
            .unwrap();
        assert_eq!(late.game.end, Some(End::Expired));
    }

    #[test]
    fn an_invitation_needs_someone_who_can_play() {
        let mut state = office();
        let ask = |state: &mut State, to: &str| state.start_foosball(&start("a", Some(to)), T0);
        assert_eq!(ask(&mut state, "a"), Err(Refusal::SelfMatch));
        assert_eq!(ask(&mut state, "nobody"), Err(Refusal::UnknownPerson));
        state.wallets.get_mut("a").unwrap().coins = 0;
        assert_eq!(ask(&mut state, "b"), Err(Refusal::NoCoin));
        state.wallets.get_mut("a").unwrap().coins = 1;
        for _ in 0..INVITE_RATE {
            let game = ask(&mut state, "b").unwrap();
            state.leave_foosball(&named("a", game.id), T0).unwrap();
        }
        assert_eq!(ask(&mut state, "b"), Err(Refusal::TooFast));
        let away = T0 + crate::state::ONLINE_MS + 1;
        assert_eq!(
            state.start_foosball(&start("a", Some("b")), away),
            Err(Refusal::NotHere)
        );
        state.room_items[0].place = None;
        assert_eq!(
            state.start_foosball(&start("a", None), T0),
            Err(Refusal::NoTable)
        );
    }

    #[test]
    fn each_side_gets_the_others_frame_and_the_host_ends_the_match() {
        let mut state = office();
        let id = state.start_foosball(&start("a", Some("b")), T0).unwrap().id;
        state.accept_foosball(&named("b", id), T0).unwrap();
        let host = Exchange {
            frame: Some(vec![1.0, 2.0]),
            score: Some([4, 2]),
            ..says("a", id)
        };
        let first = state.exchange_foosball(&host, T0 + 10).unwrap();
        assert_eq!((first.seq, first.frame), (0, None));
        let guest = Exchange {
            frame: Some(vec![0.5]),
            // The guest's word on the score is not taken.
            score: Some([0, 9]),
            over: true,
            ..says("b", id)
        };
        let heard = state.exchange_foosball(&guest, T0 + 20).unwrap();
        assert_eq!(heard.frame, Some(vec![1.0, 2.0]));
        assert_eq!(
            (heard.game.score, heard.game.stage),
            ([4, 2], Stage::Playing)
        );
        let again = Exchange {
            after: heard.seq,
            ..guest.clone()
        };
        assert_eq!(
            state.exchange_foosball(&again, T0 + 30).unwrap().frame,
            None
        );
        // Someone watching gets the host's frame and changes nothing.
        let watching = Exchange {
            frame: Some(vec![9.0]),
            ..says("c", id)
        };
        let seen = state.exchange_foosball(&watching, T0 + 30).unwrap();
        assert_eq!(seen.frame, Some(vec![1.0, 2.0]));
        assert_eq!(
            state
                .exchange_foosball(&says("a", id), T0 + 30)
                .unwrap()
                .frame,
            Some(vec![0.5])
        );
        let last = Exchange {
            score: Some([5, 2]),
            over: true,
            ..says("a", id)
        };
        let over = state.exchange_foosball(&last, T0 + 40).unwrap().game;
        assert_eq!(over.winner.as_deref(), Some("a"));
        // The end is counted once, whoever asks after it.
        state.exchange_foosball(&says("b", id), T0 + 40).unwrap();
        state.leave_foosball(&named("b", id), T0 + 40).unwrap();
        let view = state.foosball_for("c", T0 + 40).unwrap();
        assert!(view.matches.is_empty());
        let one = Wins {
            id: "a".into(),
            wins: 1,
        };
        assert_eq!(view.wins, [one]);
        assert!(state
            .foosball_for("c", T0 + 41 + WEEK_MS)
            .unwrap()
            .wins
            .is_empty());
    }

    #[test]
    fn a_player_who_leaves_or_goes_silent_loses() {
        let mut state = office();
        let id = state.start_foosball(&start("a", Some("b")), T0).unwrap().id;
        state.accept_foosball(&named("b", id), T0).unwrap();
        state.exchange_foosball(&says("a", id), T0).unwrap();
        state.exchange_foosball(&says("b", id), T0).unwrap();
        let later = T0 + GONE_MS;
        state.exchange_foosball(&says("a", id), later).unwrap();
        let told = state.exchange_foosball(&says("a", id), later + 1).unwrap();
        assert_eq!(told.game.end, Some(End::Left));
        assert_eq!(told.game.winner.as_deref(), Some("a"));
        assert_eq!(state.foosball.results.len(), 1);

        // Someone who never came to the table wins and loses nothing in the week's list.
        let mut state = office();
        let id = state.start_foosball(&start("a", Some("b")), T0).unwrap().id;
        state.accept_foosball(&named("b", id), T0).unwrap();
        state.leave_foosball(&named("a", id), T0 + 5).unwrap();
        assert!(state.foosball.results.is_empty());
    }

    #[test]
    fn a_closed_table_plays_nothing_and_the_same_coin_is_sold_while_either_is_open() {
        let mut state = office();
        let id = state.start_foosball(&start("a", None), T0).unwrap().id;
        let closed = Rules {
            on: false,
            ..Rules::default()
        };
        state.set_foosball(closed, T0);
        assert_eq!(state.foosball_for("a", T0), None);
        assert_eq!(
            state.exchange_foosball(&says("a", id), T0),
            Err(Refusal::FoosballOff)
        );
        let coin = MusicCoin {
            user: "b".into(),
            install: "i1".into(),
        };
        state.wallets.get_mut("b").unwrap().granted = u64::MAX / 4;
        state.buy_coin(&coin).unwrap();
        state.scene.music = false;
        assert_eq!(state.buy_coin(&coin), Err(Refusal::MusicOff));
        state.set_foosball(Rules::default(), T0);
        state.buy_coin(&coin).unwrap();
        assert_eq!(state.wallets["b"].coins, 4);
    }

    #[test]
    fn the_file_keeps_the_rules_and_the_wins_and_never_a_match() {
        let mut state = office();
        state.set_foosball(
            Rules {
                on: true,
                share: 30,
                keeper: "c".into(),
            },
            T0,
        );
        state.foosball.results.push(Won {
            at: T0,
            by: "a".into(),
            over: "b".into(),
        });
        state.start_foosball(&start("a", None), T0).unwrap();
        let mut read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.foosball.rules, state.foosball.rules);
        assert_eq!(read.foosball.shared, state.foosball.shared);
        let view = read.foosball_for("a", T0).unwrap();
        assert!(view.matches.is_empty());
        assert_eq!(view.wins.len(), 1);
        let old = State::from_file(br#"{"schemaVersion":1}"#).unwrap();
        assert_eq!(old.foosball.rules, Rules::default());
    }

    #[test]
    fn requests_that_cannot_be_are_refused() {
        let body = |extra: Value| {
            let mut body = json!({ "protocol": 1, "user": "A", "install": "i1", "match": 5 });
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            body.to_string().into_bytes()
        };
        let good = parse_exchange(&body(json!({ "frame": [1, -2.5], "score": [1, 0] }))).unwrap();
        assert_eq!(good.frame, Some(vec![1.0, -2.5]));
        assert_eq!(good.user, "a");
        for bad in [
            json!({ "frame": ["x"] }),
            json!({ "frame": [1e9] }),
            json!({ "frame": vec![0; 49] }),
            json!({ "score": [1] }),
            json!({ "score": [1, 100] }),
            json!({ "match": 0 }),
        ] {
            assert!(parse_exchange(&body(bad.clone())).is_err(), "{bad}");
        }
        assert!(parse_start(&body(json!({}))).is_err(), "no table");
        let start = parse_start(&body(json!({ "table": 7, "to": "Ayse" }))).unwrap();
        assert_eq!(start.to.as_deref(), Some("ayse"));
        assert_eq!(parse_named(&body(json!({}))).unwrap().id, 5);
    }
}
