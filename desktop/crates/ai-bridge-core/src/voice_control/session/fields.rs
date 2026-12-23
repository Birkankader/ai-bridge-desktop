//! The commands about one field, box, list or thing on the page, done by its name: the control is
//! looked up in a fresh look, and what cannot be told apart is numbered or left to the model.

use super::{named, LocalEnd, Session};
use crate::voice_control::grammar::{fold, Local};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// How far down a page is looked for something, in turns of the wheel.
const MAX_SCROLLS: usize = 40;
/// How long a menu or list may take to open.
const OPENS_WITHIN: Duration = Duration::from_millis(2_500);

/// The one control with one of these names that `fits`, or why there is none.
fn only(look: &Value, names: &[String], fits: impl Fn(&Value) -> bool) -> Result<Value, LocalEnd> {
    let found: Vec<&Value> = named(look, names).into_iter().filter(|e| fits(e)).collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(LocalEnd::Model(format!(
            "no such control is named {:?}.",
            names[0]
        ))),
        several => Err(LocalEnd::Model(format!(
            "{} controls are named {:?}.",
            several.len(),
            names[0]
        ))),
    }
}

fn is_field(element: &Value) -> bool {
    matches!(
        element["role"].as_str(),
        Some("Edit" | "Document" | "ComboBox" | "Spinner")
    )
}

/// Whether something with one of these names is on the screen, a heading or text included.
fn shows(look: &Value, names: &[String]) -> bool {
    look["elements"].as_array().into_iter().flatten().any(|e| {
        let name = fold(e["name"].as_str().unwrap_or_default());
        names
            .iter()
            .any(|wanted| wanted.chars().count() >= 3 && name.contains(wanted.as_str()))
    })
}

/// What the wheel can turn in the window, the largest first; null is whatever is under the pointer.
fn scrollable(look: &Value) -> Vec<Value> {
    let size = |e: &Value| e["width"].as_i64().unwrap_or(0) * e["height"].as_i64().unwrap_or(0);
    let mut areas: Vec<&Value> = look["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "scroll")
        .collect();
    areas.sort_by_key(|e| std::cmp::Reverse(size(e)));
    let mut names: Vec<Value> = areas.into_iter().take(3).map(place).collect();
    names.push(Value::Null);
    names
}

/// How an area is known again in the next look, where its number may be another.
fn place(area: &Value) -> Value {
    json!([area["role"], area["name"], area["x"], area["y"]])
}

impl Session {
    async fn fresh(&self) -> Result<Value, LocalEnd> {
        self.look(false)
            .await
            .map(|seen| seen.data)
            .map_err(LocalEnd::Failed)
    }

    /// A command about a control by its name.
    pub(super) async fn by_name(&self, step: &Local, cancel: &AtomicBool) -> LocalEnd {
        let end = match step {
            Local::Fill { names, text, clear } => self.fill(names, text, *clear, cancel).await,
            Local::Turn { names, on } => self.turn(names, *on, cancel).await,
            Local::Pick { from, item } => self.pick(from, item, cancel).await,
            Local::Drag { names, to } => self.drag(names, to, cancel).await,
            Local::ScrollTo(names) => self.scroll_to(names, cancel).await,
            Local::WaitFor(text) => {
                let step = json!({ "do": "wait_for", "text": text });
                match self.wait_for(&step, cancel).await {
                    Ok(_) => Ok(LocalEnd::Done),
                    Err(_) if Self::cancelled(cancel) => Ok(LocalEnd::Stopped),
                    Err(reason) => Ok(LocalEnd::Failed(reason)),
                }
            }
            _ => Err(LocalEnd::Model("no control is named.".into())),
        };
        end.unwrap_or_else(|end| end)
    }

    async fn fill(
        &self,
        names: &[String],
        text: &str,
        clear: bool,
        cancel: &AtomicBool,
    ) -> Result<LocalEnd, LocalEnd> {
        let field = only(&self.fresh().await?, names, is_field)?;
        if field["password"] == true {
            self.note("password");
            return Ok(LocalEnd::Denied);
        }
        let step = json!({ "do": "type", "element": field["id"], "text": text, "clear": clear });
        Ok(self.local_act(step, cancel).await)
    }

    async fn turn(
        &self,
        names: &[String],
        on: bool,
        cancel: &AtomicBool,
    ) -> Result<LocalEnd, LocalEnd> {
        let switch = only(&self.fresh().await?, names, |e| {
            e["toggle"].is_string() || e["role"] == "RadioButton"
        })?;
        let is_on = switch["toggle"] == "on" || switch["selected"] == true;
        if is_on == on {
            self.note("already");
            return Ok(LocalEnd::Done);
        }
        let step = json!({ "do": "click", "element": switch["id"] });
        let end = self.local_act(step, cancel).await;
        if !matches!(end, LocalEnd::Done) || self.store.config().mode != "act" {
            return Ok(end);
        }
        // The user's own mouse may have come between: only a box that changed is done.
        for _ in 0..4 {
            self.nap(Duration::from_millis(120), cancel).await;
            if Self::cancelled(cancel) {
                return Ok(LocalEnd::Stopped);
            }
            let now = only(&self.fresh().await?, names, |e| e["role"] == switch["role"]);
            // A page that moved on after the click has no such box any more.
            let Ok(now) = now else {
                return Ok(LocalEnd::Done);
            };
            if (now["toggle"] == "on" || now["selected"] == true) == on {
                return Ok(LocalEnd::Done);
            }
        }
        Err(LocalEnd::Model(format!(
            "{:?} was clicked and stayed as it was.",
            names[0]
        )))
    }

    async fn pick(
        &self,
        from: &[String],
        item: &[String],
        cancel: &AtomicBool,
    ) -> Result<LocalEnd, LocalEnd> {
        let look = self.fresh().await?;
        let list = only(&look, from, |_| true)?;
        let opened = self
            .local_act(json!({ "do": "click", "element": list["id"] }), cancel)
            .await;
        // Nothing opens while the steps are only told or pointed at.
        if !matches!(opened, LocalEnd::Done) || self.store.config().mode != "act" {
            return Ok(opened);
        }
        let until = Instant::now() + OPENS_WITHIN;
        loop {
            self.nap(Duration::from_millis(150), cancel).await;
            if Self::cancelled(cancel) {
                return Ok(LocalEnd::Stopped);
            }
            match only(&self.fresh().await?, item, |e| e["id"] != list["id"]) {
                Ok(entry) => {
                    let step = json!({ "do": "click", "element": entry["id"] });
                    return Ok(self.local_act(step, cancel).await);
                }
                Err(end) if Instant::now() >= until => return Err(end),
                Err(_) => {}
            }
        }
    }

    async fn drag(
        &self,
        names: &[String],
        to: &[String],
        cancel: &AtomicBool,
    ) -> Result<LocalEnd, LocalEnd> {
        let look = self.fresh().await?;
        let (what, place) = (only(&look, names, |_| true)?, only(&look, to, |_| true)?);
        let step = json!({ "do": "drag", "element": what["id"], "to_element": place["id"] });
        Ok(self.local_act(step, cancel).await)
    }

    async fn scroll_to(&self, names: &[String], cancel: &AtomicBool) -> Result<LocalEnd, LocalEnd> {
        let mut look = self.fresh().await?;
        let mut areas = scrollable(&look).into_iter();
        let mut area = areas.next().unwrap_or_default();
        for _ in 0..MAX_SCROLLS {
            if shows(&look, names) {
                return Ok(LocalEnd::Done);
            }
            let mut step = json!({ "do": "scroll", "direction": "down", "amount": 5 });
            let now = look["elements"].as_array().into_iter().flatten();
            if let Some(there) = now.into_iter().find(|e| place(e) == area) {
                step["element"] = there["id"].clone();
            }
            let end = self.local_act(step, cancel).await;
            if !matches!(end, LocalEnd::Done) || self.store.config().mode == "dry" {
                return Ok(end);
            }
            self.nap(Duration::from_millis(250), cancel).await;
            if Self::cancelled(cancel) {
                return Ok(LocalEnd::Stopped);
            }
            let next = self.fresh().await?;
            if next["elements"] == look["elements"] {
                // Its end, or nothing to scroll: the next one.
                match areas.next() {
                    Some(other) => area = other,
                    None => break,
                }
            }
            look = next;
        }
        Err(LocalEnd::Model(format!(
            "{:?} was not found down to the end of the page.",
            names[0]
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_area_that_scrolls_comes_before_what_is_under_the_pointer() {
        let areas = [(20, 30), (300, 400)].map(|(width, height)| {
            json!({ "id": 8, "kind": "scroll", "role": "List", "name": "", "x": width, "y": 1,
                "width": width, "height": height })
        });
        assert_eq!(
            scrollable(&json!({ "elements": areas })),
            [place(&areas[1]), place(&areas[0]), Value::Null]
        );
        assert_eq!(scrollable(&json!({ "elements": [] })), [Value::Null]);
    }
}
