//! The shop's catalog (docs/desktop/OFFICE.md, "The shop"): what can be bought for a desk or for the
//! office's lounge, in which slot (for the lounge, which kind) it goes and what it costs in tokens. The list is `catalog.json`, compiled in, so a server
//! never sells an item the app cannot draw from a file someone edited by hand. Prices are scaled by
//! `--price-percent`, so an office can make everything cheaper or dearer without a new build.

use serde::{Deserialize, Serialize};

/// The catalog as compiled in. The webview's tests read the same file, so an item without a model or
/// a name fails there.
const CATALOG: &str = include_str!("catalog.json");
/// The lowest and highest `--price-percent`.
pub const MIN_PRICE_PERCENT: u32 = 1;
pub const MAX_PRICE_PERCENT: u32 = 10_000;

/// Where a thing of the shop goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    /// On its buyer's desk, one a slot.
    #[default]
    Desk,
    /// In the office's lounge, for everyone, as many as its buyers place.
    Room,
}

impl Area {
    fn is_desk(&self) -> bool {
        *self == Area::Desk
    }
}

/// One thing a desk or the office can have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    /// The desk slot it goes in; for a thing of the office, its kind (a client groups by it).
    pub slot: String,
    /// Absent for a desk's thing, so a client from before the office's things reads the shop as it
    /// did; such a client draws only ids it knows and leaves the office's things out.
    #[serde(default, skip_serializing_if = "Area::is_desk")]
    pub area: Area,
    /// Tokens, already scaled.
    pub price: u64,
}

#[derive(Deserialize)]
struct File {
    items: Vec<Item>,
}

/// The items for sale, in the order the shop lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    items: Vec<Item>,
}

impl Default for Catalog {
    fn default() -> Self {
        Catalog::built_in(100)
    }
}

impl Catalog {
    /// The compiled-in catalog with every price at `percent` of its own (at least one token). A file
    /// that does not parse is caught by this crate's tests; were it to reach a build, the shop is
    /// empty rather than the server down.
    pub fn built_in(percent: u32) -> Catalog {
        let percent = u128::from(percent.clamp(MIN_PRICE_PERCENT, MAX_PRICE_PERCENT));
        let items = serde_json::from_str::<File>(CATALOG)
            .map(|file| file.items)
            .unwrap_or_default()
            .into_iter()
            .map(|mut item| {
                let scaled = u128::from(item.price) * percent / 100;
                item.price = u64::try_from(scaled).unwrap_or(u64::MAX).max(1);
                item
            })
            .collect();
        Catalog { items }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Whether `slot` is a desk's slot.
    pub fn has_slot(&self, slot: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.area == Area::Desk && item.slot == slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_compiled_in_catalog_is_whole() {
        let file: File = serde_json::from_str(CATALOG).expect("catalog.json parses");
        assert!(file.items.len() >= 30, "a shop worth opening");
        let mut ids = BTreeSet::new();
        for item in &file.items {
            assert!(ids.insert(item.id.clone()), "{} is listed twice", item.id);
            assert!(
                item.id.starts_with(&format!("{}.", item.slot)),
                "{} must start with its slot {}",
                item.id,
                item.slot
            );
            assert!(
                item.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.'),
                "{} must be lower-case letters, digits and dots",
                item.id
            );
            assert!(item.price > 0, "{} must cost something", item.id);
        }
        let slots = |area: Area| -> BTreeSet<&str> {
            file.items
                .iter()
                .filter(|item| item.area == area)
                .map(|item| item.slot.as_str())
                .collect()
        };
        let desk = [
            "audio", "deco", "drink", "gadget", "keyboard", "lamp", "monitor", "mouse", "mousepad",
            "plant",
        ];
        assert_eq!(slots(Area::Desk), desk.into_iter().collect());
        let room = ["fun", "furniture", "greenery", "lighting", "seating"];
        assert_eq!(slots(Area::Room), room.into_iter().collect());
    }

    #[test]
    fn prices_scale_by_the_percent_and_never_reach_zero() {
        let full = Catalog::built_in(100);
        let half = Catalog::built_in(50);
        let item = &full.items()[0];
        assert_eq!(half.item(&item.id).unwrap().price, item.price / 2);
        let cheapest = Catalog::built_in(0);
        assert!(cheapest.items().iter().all(|item| item.price >= 1));
        assert_eq!(
            Catalog::built_in(1_000_000).item(&item.id).unwrap().price,
            item.price * 100,
            "held at the highest percent"
        );
        assert!(full.has_slot("monitor"));
        assert!(!full.has_slot("chair"));
        assert!(
            !full.has_slot("seating"),
            "the office's kinds are not desk slots"
        );
        assert_eq!(full.item("seating.sofa").unwrap().area, Area::Room);
        assert!(full.item("monitor.dual").is_some());
        assert!(full.item("nothing").is_none());
    }
}
