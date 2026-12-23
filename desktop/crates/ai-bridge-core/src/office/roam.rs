//! Walking about the office freely (docs/desktop/OFFICE.md, "Walking about"). The page walks the
//! user's figure and draws everyone else's; the app only carries where they are between the page and
//! the office server, several times a second while someone walks. Nothing of it is kept, pushed or
//! written here.

use super::{refused, send, Office, Refused};
use serde_json::{Map, Value};

/// The code of a refusal from a server older than walking about (it answers 404 with no code).
pub const NO_ROAMING: &str = "noRoaming";
const NO_ROAMING_REASON: &str =
    "This office server is older than walking about, so nobody else sees it.";

pub(super) fn too_old() -> Refused {
    Refused {
        code: NO_ROAMING.to_owned(),
        reason: NO_ROAMING_REASON.to_owned(),
    }
}

impl Office {
    /// Sends what the page says of the user's figure (`fields`, checked by the caller) to the server
    /// this install is connected to. `Ok(Ok(_))` with what the server said, as it came; `Ok(Err(_))`
    /// when it said no ([`NO_ROAMING`] when it is older than walking about), an error when it could not
    /// be asked.
    pub async fn roam(&self, fields: Map<String, Value>) -> Result<Result<Value, Refused>, String> {
        let (url, body) = self.request(Value::Object(fields))?;
        let (status, answer) = send(&url, "/v1/roam", &body).await?;
        if status == 404 && answer["code"].as_str().is_none() {
            return Ok(Err(too_old()));
        }
        if !(200..300).contains(&status) {
            return refused(status, &answer).map(Err);
        }
        Ok(Ok(answer))
    }
}

/// The fields of a roam request as the page sent them, their shapes checked: `tab` text, `pose` an
/// object, `start` and `end` true or false. Absent and null ones are left out; the server checks the
/// rest.
pub fn checked_roam(payload: &Value) -> Result<Map<String, Value>, String> {
    let mut fields = Map::new();
    for key in ["tab", "pose", "start", "end"] {
        let Some(value) = payload.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let (fits, what) = match key {
            "tab" => (
                value.as_str().is_some_and(|tab| !tab.is_empty()),
                "must name the window that asks",
            ),
            "pose" => (value.is_object(), "must be an object with x, z and heading"),
            _ => (value.is_boolean(), "must be true or false"),
        };
        if !fits {
            return Err(format!("{key} {what}"));
        }
        fields.insert(key.to_owned(), value.clone());
    }
    if !fields.contains_key("tab") {
        return Err("tab must name the window that asks".to_owned());
    }
    Ok(fields)
}
