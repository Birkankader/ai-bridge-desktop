//! The shop's catalog (docs/desktop/OFFICE.md, "The shop"): what can be bought for a desk, for one's
//! figure to wear, for the office's lounge or as a gift for someone else, in which slot (for the
//! lounge, which kind) it goes and what it costs in tokens. The list is `catalog.json`, compiled in,
//! so a server never sells an item the app cannot draw from a file someone edited by hand. Prices are
//! scaled by `--price-percent`, so an office can make everything cheaper or dearer without a new
//! build; how long a gift lasts is not.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::music::SongBook;

/// The catalog as compiled in. The webview's tests read the same file, so an item without a model or
/// a name fails there.
const CATALOG: &str = include_str!("catalog.json");
/// The lowest and highest `--price-percent`.
pub const MIN_PRICE_PERCENT: u32 = 1;
pub const MAX_PRICE_PERCENT: u32 = 10_000;
/// The most copies of one desk's thing a person may own beyond the first: nine of it in all, one for
/// its own slot and one for each of the slot's copy slots.
pub const MAX_COPIES: u32 = 8;

/// Splits a slot's name into its base slot and, for a copy slot `<base>.<n>` (`n` one digit from 2
/// to 9, as in `lamp.2`), the copy's number. Any other name is its own base, without a number.
/// Whether the base is a slot of a desk is the catalog's to say ([`Catalog::has_slot`]): only a
/// desk's slots have copy slots, never the clothes' and never a gift's.
pub fn split_slot(slot: &str) -> (&str, Option<u8>) {
    if let Some((base, number)) = slot.rsplit_once('.') {
        if let [digit @ b'2'..=b'9'] = number.as_bytes() {
            if !base.is_empty() {
                return (base, Some(digit - b'0'));
            }
        }
    }
    (slot, None)
}

/// Splits the id of a thing put on into the thing's own id and the color it is in: a thing sold in
/// colors ([`Item::colors`]) is put on as `<slot>.<name>.<color>` (`mousepad.leopard.purple`), and as
/// its own id in its first color. It is owned, counted and paid under its own id, whatever its color.
pub fn split_color(id: &str) -> (&str, Option<&str>) {
    match id.match_indices('.').nth(1) {
        Some((at, _)) => (&id[..at], Some(&id[at + 1..])),
        None => (id, None),
    }
}

/// Where a thing of the shop goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    /// On its buyer's desk, one a slot.
    #[default]
    Desk,
    /// In the office's lounge, for everyone, as many as its buyers place.
    Room,
    /// Worn by its buyer's figure, one a slot, as a desk's thing is on the desk.
    Wear,
    /// Sent to someone else (`POST /v1/gift`), who drinks or eats it at their desk. Never owned and
    /// never put on, so its slot (`drink` or `food`) only says which it is.
    Gift,
}

impl Area {
    fn is_desk(&self) -> bool {
        *self == Area::Desk
    }

    /// Whether a thing of this area is put on by its owner, one a slot: on the desk or on the figure.
    /// Such things share the owner's `equipped`, so no wear slot is named as a desk's slot is.
    pub fn equips(self) -> bool {
        matches!(self, Area::Desk | Area::Wear)
    }
}

/// One thing a desk or the office can have.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    /// The desk slot it goes in; for a thing of the office, its kind (a client groups by it).
    pub slot: String,
    /// Absent for a desk's thing, so a client from before the office's things reads the shop as it
    /// did; such a client draws only ids it knows and leaves the office's things out.
    #[serde(default, skip_serializing_if = "Area::is_desk")]
    pub area: Area,
    /// Tokens, already scaled. A thing not for sale to everyone ([`Item::only`]) has none.
    pub price: u64,
    /// Seconds a gift lasts on the desk while it is drunk or eaten; only a gift has it, and
    /// `--price-percent` leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lasts: Option<u64>,
    /// Who alone may have it; absent for a thing anyone can buy. Such a thing is listed only in the
    /// shop of someone who may have it, or, for one that is only given, of someone who has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Only>,
    /// The season a thing was made for; absent for the rest. It is sold all year; a campaign may
    /// cover a season's things (`campaigns.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<Season>,
    /// The colors its owner may put it on in, and change as often as they like for nothing; the first
    /// is the one its own id shows. Empty for a thing of one look.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<String>,
    /// The other slots a piece of clothing takes: a dress goes in `top` and covers `skirt`. Putting it on
    /// takes off what is in them, and putting something in one of them takes it off. Not in the shop's
    /// view: a client knows its own drawings, and the webview's tests hold the two alike.
    #[serde(default, skip_serializing)]
    pub covers: Vec<String>,
    /// Its Turkish name, for the admin pages only: a client has its own names. The webview's tests
    /// hold it to the app's.
    #[serde(default, skip_serializing)]
    pub name: String,
    /// What it costs without the campaign that makes it cheaper now; absent while none does. Never in
    /// the catalog itself: the shop's view adds it.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub was: Option<u64>,
}

/// A season a thing was made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Season {
    NewYear,
}

/// Who alone may have a thing of the shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Only {
    /// The office's admins (the admin page names them).
    Admin,
    /// Whoever the office's admin gave it to on the admin pages. Nobody can buy it, an admin neither.
    Given,
}

impl Item {
    /// Whether it and `other` cannot be worn together, one covering the other's slot.
    pub fn excludes(&self, other: &Item) -> bool {
        self.covers.contains(&other.slot) || other.covers.contains(&self.slot)
    }

    /// Whether only an admin may have it.
    pub fn admin_only(&self) -> bool {
        self.only == Some(Only::Admin)
    }

    /// Whether nobody can buy it: the office's admin gives it on the admin pages.
    pub fn only_given(&self) -> bool {
        self.only == Some(Only::Given)
    }

    /// The id the thing is put on as in `color`: its own for none and for its first, so one look has
    /// one id. `None` for a color it does not come in.
    pub fn in_color(&self, color: Option<&str>) -> Option<String> {
        let Some(color) = color else {
            return Some(self.id.clone());
        };
        match self.colors.iter().position(|known| known == color)? {
            0 => Some(self.id.clone()),
            _ => Some(format!("{}.{color}", self.id)),
        }
    }
}

#[derive(Deserialize)]
struct File {
    items: Vec<Item>,
}

/// The items for sale, in the order the shop lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    items: Vec<Item>,
    /// The music box: its songs and what a coin costs.
    music: SongBook,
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
                // A thing not for sale to everyone has no price at any percent.
                let least = u64::from(item.only.is_none());
                item.price = u64::try_from(scaled).unwrap_or(u64::MAX).max(least);
                item
            })
            .collect();
        let mut music = SongBook::built_in();
        let scaled = u128::from(music.coin_price) * percent / 100;
        music.coin_price = u64::try_from(scaled).unwrap_or(u64::MAX).max(1);
        Catalog { items, music }
    }

    /// A catalog of exactly `items`, prices as given (for tests of a rule no compiled-in item meets).
    #[cfg(test)]
    pub(crate) fn of(items: Vec<Item>) -> Catalog {
        Catalog {
            items,
            music: SongBook::built_in(),
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The music box: its songs and what a coin costs.
    pub fn music(&self) -> &SongBook {
        &self.music
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// The slots of `equipped` that hold what cannot be worn with `item`.
    fn clashing(&self, equipped: &BTreeMap<String, String>, item: &Item) -> Vec<String> {
        equipped
            .iter()
            .filter(|(_, held)| {
                self.item(split_color(held).0)
                    .is_some_and(|other| other.excludes(item))
            })
            .map(|(slot, _)| slot.clone())
            .collect()
    }

    /// Whether something in `equipped` cannot be worn with `item`.
    pub fn clashes(&self, equipped: &BTreeMap<String, String>, item: &Item) -> bool {
        !self.clashing(equipped, item).is_empty()
    }

    /// Takes off what cannot be worn with `item`, which is about to be put on.
    pub fn make_room(&self, equipped: &mut BTreeMap<String, String>, item: &Item) {
        for slot in self.clashing(equipped, item) {
            equipped.remove(&slot);
        }
    }

    /// What the shop lists for a caller: everything anyone can buy, an admin's own things only for an
    /// admin, and a thing that is only given only for someone who has it (`owns`), so their app knows
    /// what they own.
    pub fn items_for(&self, admin: bool, owns: impl Fn(&str) -> bool) -> Vec<Item> {
        self.items
            .iter()
            .filter(|item| match item.only {
                None => true,
                Some(Only::Admin) => admin,
                Some(Only::Given) => owns(&item.id),
            })
            .cloned()
            .collect()
    }

    /// Whether `slot` is a desk's slot: one the shop sells things for a desk in, or one of its copy
    /// slots (`lamp.2` to `lamp.9`).
    pub fn has_slot(&self, slot: &str) -> bool {
        let (base, _) = split_slot(slot);
        self.items
            .iter()
            .any(|item| item.area == Area::Desk && item.slot == base)
    }

    /// Whether `slot` is one something can be put on in: a desk's slot (a copy slot included) or one
    /// of the clothes', which has no copies.
    pub fn has_equip_slot(&self, slot: &str) -> bool {
        self.has_slot(slot)
            || self
                .items
                .iter()
                .any(|item| item.area == Area::Wear && item.slot == slot)
    }

    /// Where the thing `id` goes, in whatever color it is put on. A thing this build no longer sells counts as a desk's, as every
    /// thing did before there were others.
    pub fn area_of(&self, id: &str) -> Area {
        self.item(split_color(id).0)
            .map_or(Area::Desk, |item| item.area)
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
            // A gift's slot only says whether it is drunk or eaten; its id says it is a gift.
            let prefix = if item.area == Area::Gift {
                "gift"
            } else {
                item.slot.as_str()
            };
            assert!(
                item.id.starts_with(&format!("{prefix}.")),
                "{} must start with {prefix}",
                item.id,
            );
            assert!(
                lasts_as_it_should(item),
                "{}: a gift, and only a gift, lasts some seconds",
                item.id
            );
            assert!(
                item.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.'),
                "{} must be lower-case letters, digits and dots",
                item.id
            );
            assert_eq!(
                item.price == 0,
                item.only.is_some(),
                "{}: only a thing not for sale to everyone is free",
                item.id
            );
            assert!(!item.name.is_empty(), "{} needs a name", item.id);
            assert_eq!(
                split_color(&item.id),
                (item.id.as_str(), None),
                "{}: a third part of an id is a color",
                item.id
            );
            let colors: BTreeSet<&String> = item.colors.iter().collect();
            assert_eq!(
                colors.len(),
                item.colors.len(),
                "{}: a color twice",
                item.id
            );
            assert!(
                item.colors.is_empty() || (item.area == Area::Desk && item.colors.len() > 1),
                "{}: only a desk's thing comes in colors, and in more than one",
                item.id
            );
            assert!(
                item.colors
                    .iter()
                    .all(|color| !color.is_empty()
                        && color.chars().all(|c| c.is_ascii_lowercase())),
                "{}: a color is lower-case letters",
                item.id
            );
        }
        let admin: Vec<&str> = file
            .items
            .iter()
            .filter(|item| item.admin_only())
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(
            admin,
            [
                "deco.nameplate",
                "gadget.banhammer",
                "drink.goblet",
                "fun.serverrack"
            ]
        );
        let given: Vec<&str> = file
            .items
            .iter()
            .filter(|item| item.only_given())
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(given, ["drink.raki", "drink.wine", "drink.vikingbeer"]);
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
        let wear = ["hat", "scarf", "skirt", "top", "trousers"];
        assert_eq!(slots(Area::Wear), wear.into_iter().collect());
        // A desk's things and the clothes share one `equipped` by slot, so no slot is both.
        assert!(slots(Area::Desk).is_disjoint(&slots(Area::Wear)));
        assert!(file
            .items
            .iter()
            .filter(|item| item.area == Area::Wear)
            .all(|item| item.only.is_none()));
        assert_eq!(slots(Area::Gift), ["drink", "food"].into_iter().collect());
        let gifts: Vec<(&str, u64, u64)> = file
            .items
            .iter()
            .filter(|item| item.area == Area::Gift)
            .map(|item| (item.id.as_str(), item.price, item.lasts.unwrap_or_default()))
            .collect();
        assert_eq!(
            gifts,
            [
                ("gift.tea", 1_000_000, 180),
                ("gift.ayran", 1_000_000, 120),
                ("gift.turkishcoffee", 1_500_000, 150),
                ("gift.lemonade", 1_500_000, 150),
                ("gift.latte", 2_000_000, 240),
                ("gift.salep", 2_000_000, 200),
                ("gift.cocoa", 2_000_000, 200),
                ("gift.simit", 1_500_000, 180),
                ("gift.gingerbread", 1_500_000, 150),
                ("gift.cake", 3_000_000, 180),
                ("gift.baklava", 4_000_000, 200),
            ]
        );
    }

    #[test]
    fn a_thing_in_a_color_is_the_thing_itself() {
        assert_eq!(split_color("lamp.arm"), ("lamp.arm", None));
        assert_eq!(
            split_color("mousepad.leopard.purple"),
            ("mousepad.leopard", Some("purple"))
        );
        let catalog = Catalog::built_in(100);
        let pad = catalog.item("mousepad.leopard").unwrap();
        assert_eq!(pad.in_color(None).as_deref(), Some("mousepad.leopard"));
        assert_eq!(
            pad.in_color(Some("brown")).as_deref(),
            Some("mousepad.leopard"),
            "the first color is the thing's own id"
        );
        assert_eq!(
            pad.in_color(Some("blue")).as_deref(),
            Some("mousepad.leopard.blue")
        );
        assert_eq!(pad.in_color(Some("plaid")), None);
        let arm = catalog.item("lamp.arm").unwrap();
        assert_eq!(arm.in_color(Some("blue")), None);
        let text = serde_json::to_value(pad).unwrap();
        assert_eq!(text["colors"][0], "brown");
        assert!(serde_json::to_value(arm).unwrap().get("colors").is_none());
    }

    /// A gift lasts some seconds on the desk; nothing else lasts at all.
    fn lasts_as_it_should(item: &Item) -> bool {
        (item.area == Area::Gift) == item.lasts.is_some_and(|lasts| lasts > 0)
    }

    #[test]
    fn a_gift_without_seconds_or_a_thing_with_them_is_caught() {
        // The rule the test above holds the compiled-in file to, on items made to break it.
        let read = |text: &str| serde_json::from_str::<Item>(text).unwrap();
        let gift = read(
            r#"{ "id": "gift.tea", "slot": "drink", "area": "gift", "price": 1, "lasts": 180 }"#,
        );
        assert_eq!(gift.area, Area::Gift);
        assert!(lasts_as_it_should(&gift));
        for wrong in [
            r#"{ "id": "gift.tea", "slot": "drink", "area": "gift", "price": 1 }"#,
            r#"{ "id": "gift.tea", "slot": "drink", "area": "gift", "price": 1, "lasts": 0 }"#,
            r#"{ "id": "lamp.arm", "slot": "lamp", "price": 1, "lasts": 60 }"#,
        ] {
            assert!(!lasts_as_it_should(&read(wrong)), "{wrong}");
        }
        assert!(!Area::Gift.equips());
    }

    #[test]
    fn prices_scale_by_the_percent_and_never_reach_zero() {
        let full = Catalog::built_in(100);
        let half = Catalog::built_in(50);
        let item = &full.items()[0];
        assert_eq!(half.item(&item.id).unwrap().price, item.price / 2);
        let cheapest = Catalog::built_in(0);
        assert!(cheapest
            .items()
            .iter()
            .all(|item| item.price >= 1 || item.only.is_some()));
        let dear = Catalog::built_in(10_000);
        assert_eq!(dear.item("deco.nameplate").unwrap().price, 0);
        assert_eq!(dear.item("drink.raki").unwrap().price, 0);
        let nothing = |_: &str| false;
        assert!(full
            .items_for(false, nothing)
            .iter()
            .all(|item| item.only.is_none()));
        assert!(full
            .items_for(true, nothing)
            .iter()
            .all(|item| !item.only_given()));
        assert_eq!(full.items_for(true, |_| true).len(), full.items().len());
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
        assert!(!full.has_slot("top"), "clothes are not on a desk");
        assert!(full.has_equip_slot("top"));
        assert!(full.has_equip_slot("monitor"));
        assert!(!full.has_equip_slot("seating"));
        assert_eq!(full.area_of("hat.fedora"), Area::Wear);
        assert_eq!(full.area_of("fun.arcade"), Area::Room);
        assert_eq!(full.area_of("gone.thing"), Area::Desk);
        let text = serde_json::to_value(full.item("top.hoodie").unwrap()).unwrap();
        assert_eq!(
            text,
            serde_json::json!({ "id": "top.hoodie", "slot": "top", "area": "wear", "price": 60_000_000 })
        );
        // A gift's price scales as every price does; how long it lasts does not.
        assert_eq!(half.item("gift.tea").unwrap().price, 500_000);
        // And so does a coin of the music box; how long a song lasts does not.
        assert_eq!(half.music().coin_price, full.music().coin_price / 2);
        assert_eq!(half.music().songs, full.music().songs);
        assert_eq!(half.item("gift.tea").unwrap().lasts, Some(180));
        assert_eq!(dear.item("gift.tea").unwrap().lasts, Some(180));
        assert_eq!(full.area_of("gift.simit"), Area::Gift);
        assert!(!full.has_slot("food"), "a gift is never on a desk");
        assert!(!full.has_equip_slot("food"));
        // A desk's slot has copy slots, 2 to 9; the clothes' and a gift's have none.
        assert!(full.has_slot("lamp.2") && full.has_slot("lamp.9"));
        assert!(full.has_equip_slot("drink.3"));
        for not in [
            "lamp.1", "lamp.10", "lamp.0", "lamp.", "lamp.x", ".2", "chair.2",
        ] {
            assert!(!full.has_slot(not), "{not}");
            assert!(!full.has_equip_slot(not), "{not}");
        }
        for not in ["top.2", "hat.9", "food.2", "seating.2"] {
            assert!(!full.has_slot(not), "{not}");
            assert!(!full.has_equip_slot(not), "{not}");
        }
        let text = serde_json::to_value(full.item("gift.tea").unwrap()).unwrap();
        assert_eq!(
            text,
            serde_json::json!({ "id": "gift.tea", "slot": "drink", "area": "gift", "price": 1_000_000, "lasts": 180 })
        );
    }

    #[test]
    fn a_slot_splits_into_its_base_and_its_copy() {
        assert_eq!(split_slot("lamp"), ("lamp", None));
        assert_eq!(split_slot("lamp.2"), ("lamp", Some(2)));
        assert_eq!(split_slot("mousepad.9"), ("mousepad", Some(9)));
        for own in [
            "lamp.1", "lamp.0", "lamp.10", "lamp.22", "lamp.", ".2", "lamp.a",
        ] {
            assert_eq!(split_slot(own), (own, None), "{own}");
        }
        assert_eq!(split_slot("a.b.3"), ("a.b", Some(3)));
    }
}
