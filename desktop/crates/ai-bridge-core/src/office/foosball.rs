//! The office's foosball table (docs/desktop/OFFICE.md, "Foosball"). The app passes the user's choice
//! on to the office server (a game against the computer, an invitation, a yes, a leave), and while a
//! match runs carries the page's frames there and the other side's back, many times a second. The game
//! itself is the page's: nothing here or on the server knows its rules.
//!
//! An invitation to the user is an OS notification of its own while no window with the Office page has
//! the focus, once each; every window shows it as well, from the view's `foosball`.

use super::{refused, send, Office, Refused, WRONG_ANSWER};
use crate::services::Services;
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;

/// The code of a refusal from a server older than foosball (it answers 404 with no code).
pub const NO_FOOSBALL: &str = "noFoosball";
const NO_FOOSBALL_REASON: &str = "This office server is older than foosball, so nothing is played.";
/// The most numbers of one frame, as the server takes them.
const MAX_FRAME: usize = 48;

/// What the user asked of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoosballRequest {
    /// A game on the thing `table`, against the person `to` or, with none, the computer.
    Start { table: u64, to: Option<String> },
    /// Yes to the invitation `game`.
    Accept { game: u64 },
    /// Leave the match `game`, say no to it or take the invitation back.
    Leave { game: u64 },
}

impl Office {
    /// Asks the server this install is connected to. `Ok(Ok(match))` with the match as the server sent
    /// it when it did it (its new shop and foosball are kept), `Ok(Err(_))` when it said no
    /// ([`NO_FOOSBALL`] when it is older than foosball), an error when it could not be asked.
    pub async fn foosball(
        &self,
        request: FoosballRequest,
    ) -> Result<Result<Value, Refused>, String> {
        let (path, fields) = match request {
            FoosballRequest::Start { table, to } => {
                ("/v1/foosball/start", json!({ "table": table, "to": to }))
            }
            FoosballRequest::Accept { game } => ("/v1/foosball/accept", json!({ "match": game })),
            FoosballRequest::Leave { game } => ("/v1/foosball/leave", json!({ "match": game })),
        };
        let (url, answer) = match self.ask_foosball(path, fields).await? {
            Ok(done) => done,
            Err(refused) => return Ok(Err(refused)),
        };
        let wrong = || WRONG_ANSWER.to_owned();
        let game = answer
            .get("match")
            .filter(|game| game.is_object())
            .ok_or_else(wrong)?;
        let shop = answer
            .get("shop")
            .filter(|shop| shop.is_object())
            .ok_or_else(wrong)?;
        let foosball = object(&answer, "foosball");
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.shop = shop.clone();
            if inner.music.is_object() && foosball["coins"].is_u64() {
                // One wallet of coins for both.
                inner.music["coins"] = foosball["coins"].clone();
            }
            inner.foosball = foosball;
        }
        Ok(Ok(game.clone()))
    }

    /// Sends the page's newest frame of a match and answers what the server said, as it came: the
    /// match, `seq` and the other side's `frame` when there is a newer one. Nothing is kept or pushed.
    pub async fn exchange_foosball_frame(
        &self,
        fields: Map<String, Value>,
    ) -> Result<Result<Value, Refused>, String> {
        let asked = self
            .ask_foosball("/v1/foosball/frame", Value::Object(fields))
            .await?;
        Ok(asked.map(|(_, answer)| answer))
    }

    async fn ask_foosball(
        &self,
        path: &str,
        fields: Value,
    ) -> Result<Result<(String, Value), Refused>, String> {
        let (url, body) = self.request(fields)?;
        let (status, answer) = send(&url, path, &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(Refused {
                code: NO_FOOSBALL.to_owned(),
                reason: NO_FOOSBALL_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        Ok(Ok((url, answer)))
    }

    /// The invitation waiting for the user's answer that they were not told of yet: its id and the
    /// name of the one who invited. Each is given once.
    pub(super) fn new_invitation(&self) -> Option<(u64, String)> {
        let (id, by) = {
            let inner = self.lock();
            let game = inner.foosball["matches"].as_array()?.iter().find(|game| {
                game["stage"] == "invited" && game["to"].as_str() == Some(self.id.as_str())
            })?;
            (game["id"].as_u64()?, game["by"].as_str()?.to_owned())
        };
        let told = self.foosball_told.swap(id, Ordering::AcqRel);
        (told != id).then(|| (id, self.name_of(&by)))
    }

    /// Tells the user of an invitation to a match, unless a window with the Office page has the focus.
    pub async fn tell_of_foosball(&self, services: &Services) {
        let Some((_, name)) = self.new_invitation() else {
            return;
        };
        if self.chat.focused() {
            return;
        }
        let (title, body) = if super::chat::english(services).await {
            (
                format!("{name} invites you to foosball"),
                "Open AI Bridge to accept within a minute.",
            )
        } else {
            (
                format!("{name} sizi langırta çağırıyor"),
                "Kabul etmek için bir dakika içinde AI Bridge'i açın.",
            )
        };
        if let Err(error) = services.host.show_notification(&title, body, None).await {
            tracing::debug!(%error, "could not tell of an invitation to foosball");
        }
    }
}

/// The object `field` of an answer as it came, or null.
pub(super) fn object(answer: &Value, field: &str) -> Value {
    match answer.get(field) {
        Some(value @ Value::Object(_)) => value.clone(),
        _ => Value::Null,
    }
}

/// The fields of a frame as the page sent them, their shapes checked: `match` a positive whole number,
/// `after` a whole number, `frame` a list of numbers, `score` two whole numbers, `over` true or false.
/// Absent and null ones are left out; the server checks the rest.
pub fn checked_frame(payload: &Value) -> Result<Map<String, Value>, String> {
    let mut fields = Map::new();
    for key in ["match", "after", "frame", "score", "over"] {
        let Some(value) = payload.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let list = value.as_array();
        let (fits, what) = match key {
            "match" => (
                value.as_u64().is_some_and(|id| id > 0),
                "must be the id of a match",
            ),
            "after" => (value.is_u64(), "must be a whole number"),
            "frame" => (
                list.is_some_and(|n| n.len() <= MAX_FRAME && n.iter().all(Value::is_number)),
                "must be a short list of numbers",
            ),
            "score" => (
                list.is_some_and(|n| n.len() == 2 && n.iter().all(Value::is_u64)),
                "must be two whole numbers",
            ),
            _ => (value.is_boolean(), "must be true or false"),
        };
        if !fits {
            return Err(format!("{key} {what}"));
        }
        fields.insert(key.to_owned(), value.clone());
    }
    if !fields.contains_key("match") {
        return Err("match must be the id of a match".to_owned());
    }
    Ok(fields)
}
