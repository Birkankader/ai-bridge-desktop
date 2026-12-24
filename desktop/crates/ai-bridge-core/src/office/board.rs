//! Writing on the office's whiteboards (docs/desktop/OFFICE.md, "The whiteboard"): the app carries a
//! note the user writes, wipes off or reports to the office server, which keeps them, applies every
//! rule against abuse and answers with the whiteboards as the user may see them. Nothing of it is
//! written here.

use super::{refused, send, Office, Refused, WRONG_ANSWER};
use serde_json::{Map, Value};

/// The code of a refusal from a server older than writing on whiteboards (it answers 404 with no code).
pub const NO_BOARDS: &str = "noBoards";
const NO_BOARDS_REASON: &str =
    "This office server is older than writing on the whiteboard, so nothing can be written.";

/// What `USE_OFFICE_BOARD` may ask for.
const ACTIONS: [&str; 3] = ["write", "erase", "report"];

impl Office {
    /// Writes on a whiteboard, wipes a note off or reports one (`fields`, checked by the caller) on the
    /// server this install is connected to. `Ok(Ok(()))` when the server did it (what it answered is
    /// kept), `Ok(Err(_))` when it said no ([`NO_BOARDS`] when it is older than this), an error when it
    /// could not be asked.
    pub async fn use_board(
        &self,
        fields: Map<String, Value>,
    ) -> Result<Result<(), Refused>, String> {
        let (url, body) = self.request(Value::Object(fields))?;
        let (status, answer) = send(&url, "/v1/board", &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(Refused {
                code: NO_BOARDS.to_owned(),
                reason: NO_BOARDS_REASON.to_owned(),
            }));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        let board = answer.get("board").ok_or_else(|| WRONG_ANSWER.to_owned())?;
        let mut inner = self.lock();
        if matches!(&inner.config, Ok(c) if c.on() && c.effective_url() == url) {
            inner.board = board.clone();
        }
        Ok(Ok(()))
    }
}

/// The fields of a whiteboard request as the page sent them, their shapes checked: `action` one of
/// [`ACTIONS`], `side`, `text` and `pen` text, `board` and `id` positive whole numbers. Absent and null
/// ones are left out; the server checks the rest.
pub fn checked_board(payload: &Value) -> Result<Map<String, Value>, String> {
    let mut fields = Map::new();
    let action = payload.get("action").and_then(Value::as_str);
    let Some(action) = action.filter(|action| ACTIONS.contains(action)) else {
        return Err("action must be write, erase or report".to_owned());
    };
    fields.insert("action".to_owned(), action.into());
    for key in ["board", "side", "text", "pen", "id"] {
        let Some(value) = payload.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let (fits, what) = match key {
            "side" | "text" | "pen" => (value.is_string(), "must be text"),
            _ => (
                value.as_u64().is_some_and(|id| id > 0),
                "must be a positive whole number",
            ),
        };
        if !fits {
            return Err(format!("{key} {what}"));
        }
        fields.insert(key.to_owned(), value.clone());
    }
    Ok(fields)
}
