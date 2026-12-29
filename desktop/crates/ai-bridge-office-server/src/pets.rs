//! The bowls of the office's two cats: one of food and one of water, which people fill.
//!
//! The cats themselves are drawn by the apps, each at the same place at the same moment by the server's
//! clock. What the apps cannot know on their own is when a bowl was filled last and by whom, so that is
//! kept here, in `office.json` with the rest, and told in the presence answer as `bowls`. A full bowl
//! empties evenly over [`Bowl::lasts`]; nothing counts it down, the apps work it out from `at`.
//!
//! Filling is something a figure does like watering a plant: an interaction (`POST /v1/interact`) or,
//! while its person walks about, what it is doing (`POST /v1/roam`), with the kind [`FILL`] and the
//! bowl as its target. So there is no request of its own, and an app from before the bowls passes both by.

use serde::{Deserialize, Serialize};

use crate::state::State;

/// The kind of an interaction that fills a bowl.
pub const FILL: &str = "fill";
/// A bowl filled this lately is not filled again: someone walking about says what they do many times a
/// second.
const AGAIN_MS: u64 = 30_000;

/// One of the two bowls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bowl {
    Food,
    Water,
}

impl Bowl {
    const ALL: [Bowl; 2] = [Bowl::Food, Bowl::Water];

    /// The bowl an interaction's target names.
    fn of(target: &str) -> Option<Bowl> {
        match target {
            "bowl.food" => Some(Bowl::Food),
            "bowl.water" => Some(Bowl::Water),
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Bowl::Food => "food",
            Bowl::Water => "water",
        }
    }

    /// Seconds a full bowl lasts: about twice a working day for each.
    pub fn lasts(self) -> u64 {
        match self {
            Bowl::Food => 4 * 3600,
            Bowl::Water => 5 * 3600,
        }
    }
}

/// When a bowl was filled last, in milliseconds since the Unix epoch, and by whom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Filled {
    at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
}

/// Both bowls as `office.json` keeps them; one nobody filled yet is absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bowls {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    food: Option<Filled>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    water: Option<Filled>,
}

/// A bowl as the presence answer tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BowlRow {
    pub id: &'static str,
    /// Seconds a full one lasts.
    pub lasts: u64,
    /// Absent for one nobody filled yet, which is empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

impl Bowls {
    fn filled(&mut self, bowl: Bowl) -> &mut Option<Filled> {
        match bowl {
            Bowl::Food => &mut self.food,
            Bowl::Water => &mut self.water,
        }
    }

    pub fn rows(&self) -> Vec<BowlRow> {
        Bowl::ALL
            .iter()
            .map(|bowl| {
                let filled = match bowl {
                    Bowl::Food => &self.food,
                    Bowl::Water => &self.water,
                };
                BowlRow {
                    id: bowl.id(),
                    lasts: bowl.lasts(),
                    at: filled.as_ref().map(|filled| filled.at),
                    by: filled.as_ref().and_then(|filled| filled.by.clone()),
                }
            })
            .collect()
    }

    /// Someone left the office for good: the bowl stays as full, and says nobody's name.
    pub(crate) fn forget(&mut self, user: &str) {
        for bowl in Bowl::ALL {
            if let Some(filled) = self.filled(bowl) {
                if filled.by.as_deref() == Some(user) {
                    filled.by = None;
                }
            }
        }
    }
}

impl State {
    /// Fills a bowl when `kind` and `target` say so. `true` when the bowl is full since now, which
    /// everyone is told at once; anything else someone does in the room changes nothing here.
    pub fn fill_bowl(&mut self, user: &str, kind: &str, target: &str, now: u64) -> bool {
        let Some(bowl) = Bowl::of(target).filter(|_| kind == FILL) else {
            return false;
        };
        if self.is_banned(user) {
            return false;
        }
        let filled = self.bowls.filled(bowl);
        if filled
            .as_ref()
            .is_some_and(|filled| now.saturating_sub(filled.at) < AGAIN_MS)
        {
            return false;
        }
        *filled = Some(Filled {
            at: now,
            by: Some(user.to_owned()),
        });
        self.changes += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const T0: u64 = 1_800_000_000_000;

    fn told(state: &State) -> serde_json::Value {
        serde_json::to_value(state.bowls.rows()).unwrap()
    }

    #[test]
    fn a_bowl_is_empty_until_someone_fills_it_and_tells_who_did_and_when() {
        let mut state = State::default();
        assert_eq!(
            told(&state),
            json!([{ "id": "food", "lasts": 14_400 }, { "id": "water", "lasts": 18_000 }])
        );
        assert!(state.fill_bowl("ayse", "fill", "bowl.food", T0));
        assert!(state.fill_bowl("can", "fill", "bowl.water", T0 + 5));
        assert_eq!(
            told(&state),
            json!([
                { "id": "food", "lasts": 14_400, "at": T0, "by": "ayse" },
                { "id": "water", "lasts": 18_000, "at": T0 + 5, "by": "can" },
            ])
        );
        assert_eq!(state.changes(), 2);
    }

    #[test]
    fn only_a_fill_at_a_bowl_fills_and_not_twice_at_once() {
        let mut state = State::default();
        for (kind, target) in [
            ("water", "bowl.water"),
            ("fill", "bowl.milk"),
            ("fill", "cooler"),
        ] {
            assert!(!state.fill_bowl("ayse", kind, target, T0));
        }
        assert!(state.fill_bowl("ayse", "fill", "bowl.food", T0));
        assert!(!state.fill_bowl("can", "fill", "bowl.food", T0 + AGAIN_MS - 1));
        assert!(state.fill_bowl("can", "fill", "bowl.food", T0 + AGAIN_MS));
        assert_eq!(state.changes(), 2);
    }

    #[test]
    fn the_bowls_are_saved_and_a_file_without_them_has_both_empty() {
        let mut state = State::default();
        state.fill_bowl("ayse", "fill", "bowl.water", T0);
        let mut read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.bowls, state.bowls);
        read.bowls.forget("ayse");
        assert_eq!(
            told(&read)[1],
            json!({ "id": "water", "lasts": 18_000, "at": T0 })
        );
        let old = State::from_file(br#"{"schemaVersion":1}"#).unwrap();
        assert_eq!(old.bowls, Bowls::default());
    }
}
