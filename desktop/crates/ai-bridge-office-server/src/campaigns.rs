//! Campaigns (docs/desktop/OFFICE.md, "Campaigns"): what the office's admin sets on the admin pages to
//! make things of the shop cheaper for a while and to give things away. A campaign runs between two
//! days of the server's calendar, or only while the room is dressed for the New Year, and holds a
//! discount on some of the shop, freebies, or both.
//!
//! A discount changes the price the shop names and takes, nothing else: what someone bought stays
//! bought when the campaign ends. Discounts never add up; of several the best one holds. A freebie is
//! given once a person, when they are in the office and what they spent during the campaign reaches
//! its mark (0: to everyone who comes).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::{Area, Catalog, Item, Season, MAX_COPIES};
use crate::moderation::parse_tokens;
use crate::protocol::{day_key, parse_day};
use crate::scene;
use crate::state::{RoomItem, State, MAX_ROOM_ITEMS, MAX_ROOM_ITEMS_EACH};

/// The most campaigns kept, running or not.
pub const MAX_CAMPAIGNS: usize = 20;
/// The most characters of a campaign's name, which everyone in the office sees.
pub const MAX_CAMPAIGN_NAME: usize = 60;
/// The deepest discount: a thing of the shop always costs something.
pub const MAX_PERCENT: u8 = 90;
/// The most things one campaign gives away.
pub const MAX_FREEBIES: usize = 3;
/// What stands for a coin of the music box where a freebie names a thing: it is not in the catalog.
pub const COIN: &str = "coin";

/// While what a campaign may run, besides its days.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    #[default]
    Always,
    /// Only while the room is dressed for the New Year.
    NewYear,
}

/// A part of the shop a discount covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    All,
    /// The things made for the New Year, wherever they go.
    NewYear,
    Desk,
    Wear,
    Room,
    Gift,
    /// The coins of the music box.
    Coin,
}

impl Group {
    pub const EVERY: [Group; 7] = [
        Group::All,
        Group::NewYear,
        Group::Desk,
        Group::Wear,
        Group::Room,
        Group::Gift,
        Group::Coin,
    ];

    /// As a form sends it.
    pub fn code(self) -> &'static str {
        match self {
            Group::All => "all",
            Group::NewYear => "newyear",
            Group::Desk => "desk",
            Group::Wear => "wear",
            Group::Room => "room",
            Group::Gift => "gift",
            Group::Coin => "coin",
        }
    }

    /// As the admin page names it.
    pub fn label(self) -> &'static str {
        match self {
            Group::All => "Dükkândaki her şey",
            Group::NewYear => "Yılbaşı koleksiyonu",
            Group::Desk => "Masa eşyaları",
            Group::Wear => "Kıyafetler",
            Group::Room => "Ofis eşyaları",
            Group::Gift => "Hediyeler (çay, simit…)",
            Group::Coin => "Müzik kutusu jetonu",
        }
    }

    fn covers(self, item: &Item) -> bool {
        match self {
            Group::All => true,
            Group::NewYear => item.season == Some(Season::NewYear),
            Group::Desk => item.area == Area::Desk,
            Group::Wear => item.area == Area::Wear,
            Group::Room => item.area == Area::Room,
            Group::Gift => item.area == Area::Gift,
            Group::Coin => false,
        }
    }
}

/// One thing a campaign gives away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Freebie {
    /// The catalog's thing, or [`COIN`].
    pub item: String,
    /// The tokens a person has to have spent during the campaign; 0 gives it to everyone who comes.
    #[serde(default)]
    pub at: u64,
}

/// What a campaign knows of one person.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    /// Tokens they spent in the shop while it ran.
    #[serde(default)]
    pub spent: u64,
    /// The freebies they were given, by the thing's id.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub got: BTreeSet<String>,
}

/// What the admin's form holds of a campaign, checked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Offer {
    pub name: String,
    /// Whether the admin has it switched on; it runs only while it is.
    pub on: bool,
    pub when: When,
    /// Its first and last day, `YYYY-MM-DD` of the server's calendar, both included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// How many percent cheaper what it covers is; 0 for a campaign that only gives things away.
    pub percent: u8,
    /// What the discount covers: whole parts of the shop, and single things by id.
    pub groups: BTreeSet<Group>,
    pub items: BTreeSet<String>,
    pub freebies: Vec<Freebie>,
}

/// One campaign as `office.json` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Campaign {
    /// Its own id, never given again.
    pub id: u64,
    #[serde(flatten)]
    pub offer: Offer,
    /// Per person, what they spent during it and were given.
    #[serde(default)]
    pub people: BTreeMap<String, Tally>,
}

/// Where a campaign stands today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    /// Its first day, or the New Year's theme, is still to come.
    Waiting,
    Over,
    /// The admin switched it off.
    Off,
}

/// A campaign as a person in the office sees it, while it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CampaignView {
    pub id: u64,
    pub name: String,
    /// The last day it runs, `YYYY-MM-DD`; absent while no end is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    pub percent: u8,
    /// Tokens the caller spent during it.
    pub spent: u64,
    pub freebies: Vec<FreebieView>,
}

/// A freebie as a person in the office sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FreebieView {
    pub item: String,
    pub at: u64,
    /// Whether the caller was given it.
    pub got: bool,
}

impl Offer {
    /// A New Year's campaign to start from: the season's things and the gifts at 30% off, a snow globe
    /// for everyone who comes and the reindeer sweater for who spends a little.
    pub fn new_year() -> Offer {
        Offer {
            name: "Yılbaşı kampanyası".to_owned(),
            on: true,
            when: When::NewYear,
            percent: 30,
            groups: BTreeSet::from([Group::NewYear, Group::Gift]),
            freebies: vec![
                Freebie {
                    item: "deco.snowglobe".to_owned(),
                    at: 0,
                },
                Freebie {
                    item: "top.reindeer".to_owned(),
                    at: 150_000_000,
                },
            ],
            ..Offer::default()
        }
    }

    /// Reads the admin's form: `name`, `on`, `when`, `from`, `until`, `percent`, any number of `group`
    /// and `item`, and the freebies as `free0` to `free2` with their marks `at0` to `at2`. The offer is
    /// what could be read, so the form can be shown again as it was filled in; the error says what is
    /// wrong first, in the page's Turkish.
    pub fn read(fields: &[(String, String)], catalog: &Catalog) -> (Offer, Result<(), String>) {
        let get = |name: &str| crate::auth::field(fields, name).unwrap_or_default().trim();
        let every = |name: &'static str| {
            fields
                .iter()
                .filter(move |(key, _)| key == name)
                .map(|(_, value)| value.trim())
        };
        let mut wrong: Option<String> = None;
        let mut say = |problem: String| {
            wrong.get_or_insert(problem);
        };

        let name: String = get("name").chars().take(MAX_CAMPAIGN_NAME * 4).collect();
        if name.is_empty()
            || name.chars().count() > MAX_CAMPAIGN_NAME
            || name.chars().any(char::is_control)
        {
            say(format!(
                "Kampanyanın adı 1 ile {MAX_CAMPAIGN_NAME} karakter arasında olmalı."
            ));
        }
        let when = match get("when") {
            "newyear" => When::NewYear,
            _ => When::Always,
        };
        let mut date = |field: &str, word: &str| {
            let text = get(field);
            if text.is_empty() {
                return None;
            }
            let date = parse_day(text);
            if date.is_none() {
                say(format!("{word} günü bir tarih değil: \"{text}\"."));
            }
            date.map(day_key)
        };
        let from = date("from", "Başlangıç");
        let until = date("until", "Bitiş");
        if from
            .as_ref()
            .zip(until.as_ref())
            .is_some_and(|(from, until)| from > until)
        {
            say("Başlangıç günü bitiş gününden sonra olamaz.".to_owned());
        }

        let percent = match get("percent") {
            "" => 0,
            text => match text.parse::<u8>() {
                Ok(percent) if percent <= MAX_PERCENT => percent,
                _ => {
                    say(format!(
                        "İndirim 0 ile {MAX_PERCENT} arasında bir tam sayı olmalı."
                    ));
                    0
                }
            },
        };
        let groups: BTreeSet<Group> = every("group")
            .filter_map(|code| Group::EVERY.into_iter().find(|group| group.code() == code))
            .collect();
        let items: BTreeSet<String> = every("item")
            .filter(|id| catalog.item(id).is_some_and(|item| item.only.is_none()))
            .map(str::to_owned)
            .collect();
        if percent > 0 && groups.is_empty() && items.is_empty() {
            say("İndirimin neleri kapsadığını seçin.".to_owned());
        }

        let mut freebies: Vec<Freebie> = Vec::new();
        for row in 0..MAX_FREEBIES {
            let item = get(&format!("free{row}"));
            if item.is_empty() {
                continue;
            }
            if !may_be_given(item, catalog) {
                say(format!("\"{item}\" eşantiyon olarak verilemez."));
                continue;
            }
            if freebies.iter().any(|kept| kept.item == item) {
                say("Aynı eşya iki kez eşantiyon seçilmiş.".to_owned());
                continue;
            }
            let at = match get(&format!("at{row}")) {
                "" => 0,
                text => parse_tokens(text).unwrap_or_else(|problem| {
                    say(problem);
                    0
                }),
            };
            freebies.push(Freebie {
                item: item.to_owned(),
                at,
            });
        }
        if percent == 0 && freebies.is_empty() {
            say("Kampanyada bir indirim ya da en az bir eşantiyon olmalı.".to_owned());
        }

        let offer = Offer {
            name,
            on: get("on") == "1",
            when,
            from,
            until,
            percent,
            groups,
            items,
            freebies,
        };
        (offer, wrong.map_or(Ok(()), Err))
    }

    /// The offer with everything out of bounds put within them, for one read from a file.
    fn checked(mut self) -> Offer {
        self.name = self.name.chars().take(MAX_CAMPAIGN_NAME).collect();
        self.percent = self.percent.min(MAX_PERCENT);
        self.from = self
            .from
            .and_then(|day| parse_day(day.as_str()))
            .map(day_key);
        self.until = self
            .until
            .and_then(|day| parse_day(day.as_str()))
            .map(day_key);
        self.freebies.truncate(MAX_FREEBIES);
        self
    }

    /// Whether the discount covers `item`. A thing not for sale to everyone has no price and is never
    /// part of one.
    fn covers(&self, item: &Item) -> bool {
        item.only.is_none()
            && (self.items.contains(&item.id) || self.groups.iter().any(|group| group.covers(item)))
    }

    fn covers_coins(&self) -> bool {
        self.groups.contains(&Group::All) || self.groups.contains(&Group::Coin)
    }

    /// Where it stands on `day` (`YYYY-MM-DD`; empty for a day not known yet), the room's theme being
    /// `theme`.
    fn status(&self, day: &str, theme: Option<&str>) -> Status {
        if !self.on {
            Status::Off
        } else if self.until.as_deref().is_some_and(|until| day > until) {
            Status::Over
        } else if day.is_empty()
            || self.from.as_deref().is_some_and(|from| day < from)
            || (self.when == When::NewYear && theme != Some(scene::NEW_YEAR))
        {
            Status::Waiting
        } else {
            Status::Running
        }
    }
}

/// Whether `item` can be a freebie: a thing anyone may own, one that is only given included, or a coin.
/// A gift is never owned, and an admin's own thing is not for everyone.
pub fn may_be_given(item: &str, catalog: &Catalog) -> bool {
    item == COIN
        || catalog
            .item(item)
            .is_some_and(|item| !item.admin_only() && item.area != Area::Gift)
}

/// The campaigns of a file, in the order of their ids, none of them out of bounds.
pub fn checked(mut campaigns: Vec<Campaign>) -> Vec<Campaign> {
    campaigns.sort_by_key(|campaign| campaign.id);
    campaigns.dedup_by_key(|campaign| campaign.id);
    for campaign in &mut campaigns {
        campaign.offer = std::mem::take(&mut campaign.offer).checked();
    }
    campaigns
}

/// `price` at `percent` off, at least one token.
fn less(price: u64, percent: u8) -> u64 {
    let rest = u128::from(100 - percent.min(MAX_PERCENT));
    let scaled = u128::from(price) * rest / 100;
    u64::try_from(scaled).unwrap_or(u64::MAX).max(1)
}

/// Why a thing could not be handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotGiven {
    /// Clothes the person has already; there is no second one.
    Theirs,
    /// The person has every copy of a desk's thing one person may.
    TooManyCopies,
    /// Nobody owns a gift.
    Gift,
}

impl State {
    /// The server's calendar day for what comes next, so that a purchase just after midnight already
    /// sees the new day's campaigns.
    pub fn begin(&mut self, today: Date) {
        self.day = day_key(today);
    }

    fn theme(&self) -> Option<&'static str> {
        parse_day(&self.day).and_then(|today| scene::theme_on(self.scene.theme, today))
    }

    pub fn campaigns(&self) -> &[Campaign] {
        &self.campaigns
    }

    pub fn campaign_status(&self, campaign: &Campaign) -> Status {
        campaign.offer.status(&self.day, self.theme())
    }

    /// The deepest discount of the running campaigns that `covers`; 0 for none.
    fn discount(&self, covers: impl Fn(&Offer) -> bool) -> u8 {
        if self.campaigns.is_empty() {
            return 0;
        }
        let theme = self.theme();
        self.campaigns
            .iter()
            .filter(|campaign| campaign.offer.status(&self.day, theme) == Status::Running)
            .filter(|campaign| covers(&campaign.offer))
            .map(|campaign| campaign.offer.percent)
            .max()
            .unwrap_or(0)
    }

    /// What `item` costs now, and what it costs without a campaign when that is more.
    pub fn price_of(&self, item: &Item) -> (u64, Option<u64>) {
        with_discount(item.price, self.discount(|offer| offer.covers(item)))
    }

    /// What `id` costs now; 0 for a thing the shop does not have.
    pub fn price_now(&self, id: &str) -> u64 {
        self.catalog()
            .item(id)
            .map_or(0, |item| self.price_of(item).0)
    }

    /// What a coin of the music box costs now, as [`State::price_of`].
    pub fn coin_price(&self) -> (u64, Option<u64>) {
        with_discount(
            self.catalog().music().coin_price,
            self.discount(Offer::covers_coins),
        )
    }

    /// The running campaigns as `caller` sees them.
    pub(crate) fn campaigns_for(&self, caller: &str) -> Vec<CampaignView> {
        let theme = self.theme();
        let season_ends = parse_day(&self.day)
            .and_then(|today| scene::theme_until(self.scene.theme, today))
            .map(day_key);
        self.campaigns
            .iter()
            .filter(|campaign| campaign.offer.status(&self.day, theme) == Status::Running)
            .map(|campaign| {
                let offer = &campaign.offer;
                let tally = campaign.people.get(caller);
                let season = season_ends.clone().filter(|_| offer.when == When::NewYear);
                CampaignView {
                    id: campaign.id,
                    name: offer.name.clone(),
                    until: match (offer.until.clone(), season) {
                        (Some(own), Some(season)) => Some(own.min(season)),
                        (own, season) => own.or(season),
                    },
                    percent: offer.percent,
                    spent: tally.map_or(0, |tally| tally.spent),
                    freebies: offer
                        .freebies
                        .iter()
                        .filter(|freebie| may_be_given(&freebie.item, self.catalog()))
                        .map(|freebie| FreebieView {
                            item: freebie.item.clone(),
                            at: freebie.at,
                            got: tally.is_some_and(|tally| tally.got.contains(&freebie.item)),
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// Counts what `user` just paid toward the running campaigns, and gives them what that reached.
    pub(crate) fn note_spent(&mut self, user: &str, tokens: u64) {
        if self.campaigns.is_empty() {
            return;
        }
        let theme = self.theme();
        for campaign in &mut self.campaigns {
            if tokens > 0 && campaign.offer.status(&self.day, theme) == Status::Running {
                let tally = campaign.people.entry(user.to_owned()).or_default();
                tally.spent = tally.spent.saturating_add(tokens);
            }
        }
        self.give_freebies(user);
    }

    /// Gives `user` every freebie of the running campaigns they reached and have not been given. A
    /// thing for the office that finds no room now is tried again the next time.
    pub(crate) fn give_freebies(&mut self, user: &str) {
        if self.campaigns.is_empty() {
            return;
        }
        let theme = self.theme();
        let due: Vec<(u64, String)> = self
            .campaigns
            .iter()
            .filter(|campaign| campaign.offer.status(&self.day, theme) == Status::Running)
            .flat_map(|campaign| {
                let tally = campaign.people.get(user);
                let spent = tally.map_or(0, |tally| tally.spent);
                campaign
                    .offer
                    .freebies
                    .iter()
                    .filter(move |freebie| {
                        spent >= freebie.at
                            && !tally.is_some_and(|tally| tally.got.contains(&freebie.item))
                    })
                    .map(|freebie| (campaign.id, freebie.item.clone()))
            })
            .collect();
        for (id, item) in due {
            if !self.give_freebie(user, &item) {
                continue;
            }
            if let Some(campaign) = self.campaigns.iter_mut().find(|kept| kept.id == id) {
                let tally = campaign.people.entry(user.to_owned()).or_default();
                tally.got.insert(item);
            }
            self.changes += 1;
        }
    }

    /// Whether the freebie is settled: given, or something the person has as many of as they can.
    fn give_freebie(&mut self, user: &str, id: &str) -> bool {
        if id == COIN {
            let wallet = self.wallets.entry(user.to_owned()).or_default();
            wallet.coins = wallet.coins.saturating_add(1);
            return true;
        }
        if !may_be_given(id, self.catalog()) {
            return false;
        }
        let Some(item) = self.catalog().item(id).cloned() else {
            return false;
        };
        if item.area == Area::Room {
            let own = self
                .room_items
                .iter()
                .filter(|thing| thing.owner == user)
                .count();
            if own >= MAX_ROOM_ITEMS_EACH || self.room_items.len() >= MAX_ROOM_ITEMS {
                return false;
            }
        }
        // What is refused here (clothes they have, every copy of a thing) stays refused.
        let _ = self.hand_over(user, &item);
        true
    }

    /// Makes `item` the person's, as something given: on the desk or the figure it is put on while its
    /// slot is empty, a second one of a desk's thing is a copy to put on themselves, and a thing for
    /// the office is theirs but put away. Returns how many of it they have then.
    pub(crate) fn hand_over(&mut self, user: &str, item: &Item) -> Result<u32, NotGiven> {
        match item.area {
            Area::Desk | Area::Wear => {
                let wallet = self.wallets.entry(user.to_owned()).or_default();
                if wallet.owned.insert(item.id.clone()) {
                    // Nor over something it cannot be worn with: a skirt given to someone in a dress waits.
                    if !self.catalog.clashes(&wallet.equipped, item) {
                        wallet
                            .equipped
                            .entry(item.slot.clone())
                            .or_insert_with(|| item.id.clone());
                    }
                    return Ok(1);
                }
                if item.area == Area::Wear {
                    return Err(NotGiven::Theirs);
                }
                let copies = wallet.copies.get(&item.id).copied().unwrap_or(0);
                if copies >= MAX_COPIES {
                    return Err(NotGiven::TooManyCopies);
                }
                wallet.copies.insert(item.id.clone(), copies + 1);
                Ok(copies + 2)
            }
            Area::Room => {
                let id = self.next_room_item_id();
                self.room_items.push(RoomItem {
                    id,
                    item: item.id.clone(),
                    owner: user.to_owned(),
                    place: None,
                    off: false,
                });
                Ok(1)
            }
            Area::Gift => Err(NotGiven::Gift),
        }
    }

    /// Keeps `offer` as a new campaign, or as what the campaign `id` offers from now on; what people
    /// spent during it and were given stays. Returns whether it is new; the error is for the admin.
    pub fn save_campaign(
        &mut self,
        id: Option<u64>,
        offer: Offer,
        now: u64,
    ) -> Result<bool, &'static str> {
        let name = offer.name.clone();
        let what = summary(&offer, self.catalog());
        let added = if let Some(id) = id {
            let campaign = self
                .campaigns
                .iter_mut()
                .find(|campaign| campaign.id == id)
                .ok_or("Bu kampanya artık yok.")?;
            campaign.offer = offer;
            false
        } else {
            if self.campaigns.len() >= MAX_CAMPAIGNS {
                return Err("Daha fazla kampanya tutulamaz; önce eskilerden birini silin.");
            }
            let id = self.next_campaign.max(1);
            self.next_campaign = id.saturating_add(1);
            self.campaigns.push(Campaign {
                id,
                offer,
                people: BTreeMap::new(),
            });
            true
        };
        let done = if added { "eklendi" } else { "değişti" };
        self.note_act("", format!("Kampanya {done}: {name} ({what})."), now);
        Ok(added)
    }

    /// Switches the campaign on or off. Returns its name; `None` for one that is gone.
    pub fn switch_campaign(&mut self, id: u64, on: bool, now: u64) -> Option<String> {
        let campaign = self
            .campaigns
            .iter_mut()
            .find(|campaign| campaign.id == id)?;
        let name = campaign.offer.name.clone();
        if campaign.offer.on != on {
            campaign.offer.on = on;
            let done = if on { "açıldı" } else { "kapatıldı" };
            self.note_act("", format!("Kampanya {done}: {name}."), now);
        }
        Some(name)
    }

    /// Deletes the campaign with what it knew of people. What they bought and were given stays theirs.
    pub fn remove_campaign(&mut self, id: u64, now: u64) -> Option<String> {
        let at = self
            .campaigns
            .iter()
            .position(|campaign| campaign.id == id)?;
        let name = self.campaigns.remove(at).offer.name;
        self.note_act("", format!("Kampanya silindi: {name}."), now);
        Some(name)
    }
}

fn with_discount(list: u64, percent: u8) -> (u64, Option<u64>) {
    if percent == 0 || list == 0 {
        return (list, None);
    }
    let price = less(list, percent);
    (price, (price < list).then_some(list))
}

/// The name the admin pages use for a thing a campaign names.
pub fn thing_name(id: &str, catalog: &Catalog) -> String {
    if id == COIN {
        return "Müzik kutusu jetonu".to_owned();
    }
    catalog
        .item(id)
        .map(|item| item.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id.to_owned())
}

/// What an offer is, in a few Turkish words: `%30 indirim: Yılbaşı koleksiyonu; eşantiyon: Kar küresi`.
pub fn summary(offer: &Offer, catalog: &Catalog) -> String {
    let mut parts = Vec::new();
    if offer.percent > 0 {
        let mut covers: Vec<String> = offer
            .groups
            .iter()
            .map(|group| group.label().to_owned())
            .collect();
        match offer.items.len() {
            0 => {}
            few @ 1..=3 => {
                covers.extend(
                    offer
                        .items
                        .iter()
                        .take(few)
                        .map(|id| thing_name(id, catalog)),
                );
            }
            many => covers.push(format!("seçilen {many} eşya")),
        }
        parts.push(format!("%{} indirim: {}", offer.percent, covers.join(", ")));
    }
    if !offer.freebies.is_empty() {
        let things: Vec<String> = offer
            .freebies
            .iter()
            .map(|freebie| thing_name(&freebie.item, catalog))
            .collect();
        parts.push(format!("eşantiyon: {}", things.join(", ")));
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{self, Buy, MusicCoin, Place, RoomBuy, SendGift};
    use crate::scene::{Scene, ThemeChoice};
    use crate::state::{Refusal, Wallet};
    use jiff::civil::date;
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;
    const RICH: u64 = 2_000_000_000;

    fn beat(state: &mut State, user: &str, today: Date) {
        let body = json!({
            "protocol": 1, "user": user, "name": user, "install": "i1", "state": "idle", "usage": {}
        });
        let presence = protocol::parse_presence(body.to_string().as_bytes()).unwrap();
        state.presence(&presence, T0, today);
    }

    /// `a` and `b` in the room on 20 December, the New Year's theme on, with tokens for anything.
    fn office() -> State {
        let mut state = State::default();
        for user in ["a", "b"] {
            beat(&mut state, user, date(2026, 12, 20));
            state.wallets.insert(
                user.into(),
                Wallet {
                    granted: RICH,
                    ..Wallet::default()
                },
            );
        }
        state
    }

    fn buy(item: &str) -> Buy {
        Buy {
            user: "a".into(),
            install: "i1".into(),
            item: item.into(),
            slot: None,
            place: None,
        }
    }

    fn room_buy(item: &str) -> RoomBuy {
        RoomBuy {
            user: "a".into(),
            install: "i1".into(),
            item: item.into(),
            place: Place {
                x: 0.0,
                z: 0.0,
                turn: 0.0,
                floor: None,
            },
        }
    }

    fn off(percent: u8, groups: &[Group]) -> Offer {
        Offer {
            name: "İndirim".into(),
            on: true,
            percent,
            groups: groups.iter().copied().collect(),
            ..Offer::default()
        }
    }

    fn giving(freebies: &[(&str, u64)]) -> Offer {
        Offer {
            name: "Eşantiyon".into(),
            on: true,
            freebies: freebies
                .iter()
                .map(|(item, at)| Freebie {
                    item: (*item).into(),
                    at: *at,
                })
                .collect(),
            ..Offer::default()
        }
    }

    fn list(state: &State, id: &str) -> u64 {
        state.catalog().item(id).unwrap().price
    }

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[test]
    fn the_best_discount_holds_wherever_something_is_paid() {
        let mut state = office();
        state
            .save_campaign(None, off(10, &[Group::All]), T0)
            .unwrap();
        state
            .save_campaign(None, off(50, &[Group::Wear]), T0)
            .unwrap();
        let shop = state.shop_for("a");
        let shown = |id: &str| {
            let item = shop.items.iter().find(|item| item.id == id).unwrap();
            (item.price, item.was)
        };
        let (hat, lamp) = (list(&state, "hat.cap"), list(&state, "lamp.arm"));
        assert_eq!(shown("hat.cap"), (hat / 2, Some(hat)), "never both");
        assert_eq!(shown("lamp.arm"), (lamp / 10 * 9, Some(lamp)));

        let mut paid = hat / 2;
        state.buy(&buy("hat.cap")).unwrap();
        assert_eq!(state.wallets["a"].spent, paid);
        state.room_buy(&room_buy("greenery.ficus")).unwrap();
        paid += list(&state, "greenery.ficus") / 10 * 9;
        assert_eq!(state.wallets["a"].spent, paid);
        let gift = SendGift {
            user: "a".into(),
            install: "i1".into(),
            to: "b".into(),
            item: "gift.tea".into(),
        };
        let sent = state.gift(&gift, T0).unwrap();
        let tea = list(&state, "gift.tea") / 10 * 9;
        paid += tea;
        assert_eq!(state.wallets["a"].spent, paid);
        assert_eq!(sent.tokens, tea / 2, "half of what was paid");
        let coin = state.catalog().music().coin_price;
        let view = state.music_for("a", T0).unwrap();
        assert_eq!(
            (view.coin_price, view.coin_was),
            (coin / 10 * 9, Some(coin))
        );
        let table = state.foosball_for("a", T0).unwrap();
        assert_eq!(table.coin_price, view.coin_price, "one coin, one price");
        let coin_buy = MusicCoin {
            user: "a".into(),
            install: "i1".into(),
        };
        state.buy_coin(&coin_buy).unwrap();
        paid += coin / 10 * 9;
        assert_eq!(state.wallets["a"].spent, paid);
        assert!(state
            .campaigns
            .iter()
            .all(|kept| kept.people["a"].spent == paid));
    }

    #[test]
    fn a_discount_can_be_what_makes_a_thing_affordable() {
        let mut state = office();
        let price = list(&state, "hat.cap");
        state.wallets.get_mut("a").unwrap().granted = price / 2;
        assert_eq!(state.buy(&buy("hat.cap")), Err(Refusal::NotEnough));
        let mut offer = off(50, &[]);
        offer.items.insert("hat.cap".into());
        state.save_campaign(None, offer, T0).unwrap();
        state.buy(&buy("hat.cap")).unwrap();
        assert_eq!(state.wallets["a"].balance(), 0);
        assert_eq!(state.price_now("hat.beret"), list(&state, "hat.beret"));
    }

    #[test]
    fn a_campaign_runs_on_its_days_only() {
        let mut state = office();
        let mut offer = off(20, &[Group::Desk]);
        offer.from = Some("2026-12-24".into());
        offer.until = Some("2026-12-31".into());
        state.save_campaign(None, offer, T0).unwrap();
        let full = list(&state, "lamp.arm");
        for (day, status) in [
            (date(2026, 12, 23), Status::Waiting),
            (date(2026, 12, 24), Status::Running),
            (date(2026, 12, 31), Status::Running),
            (date(2027, 1, 1), Status::Over),
        ] {
            state.begin(day);
            assert_eq!(
                state.campaign_status(&state.campaigns()[0]),
                status,
                "{day}"
            );
            let running = status == Status::Running;
            assert_eq!(state.price_now("lamp.arm") < full, running, "{day}");
            assert_eq!(state.shop_for("a").campaigns.len(), usize::from(running));
        }
        state.begin(date(2026, 12, 24));
        state.switch_campaign(1, false, T0).unwrap();
        assert_eq!(state.price_now("lamp.arm"), full);
        assert_eq!(state.switch_campaign(7, true, T0), None);
    }

    #[test]
    fn the_new_years_campaign_follows_the_theme() {
        let mut state = office();
        state.save_campaign(None, Offer::new_year(), T0).unwrap();
        let glow =
            |state: &State| state.price_now("deco.snowglobe") < list(state, "deco.snowglobe");
        assert!(glow(&state));
        assert_eq!(state.price_now("lamp.arm"), list(&state, "lamp.arm"));
        let view = &state.shop_for("a").campaigns[0];
        assert_eq!(
            view.until.as_deref(),
            Some("2027-01-06"),
            "the season's last day"
        );
        state.begin(date(2027, 1, 7));
        assert!(!glow(&state));
        // The theme the admin put on themselves brings the campaign with it, whatever the day.
        let scene = Scene {
            theme: ThemeChoice::NewYear,
            ..Scene::default()
        };
        state.set_scene(scene, T0);
        state.begin(date(2026, 6, 1));
        assert!(glow(&state));
        assert_eq!(state.shop_for("a").campaigns[0].until, None);
        let scene = Scene {
            theme: ThemeChoice::Off,
            ..Scene::default()
        };
        state.set_scene(scene, T0);
        state.begin(date(2026, 12, 20));
        assert!(!glow(&state));
    }

    #[test]
    fn a_freebie_comes_once_when_it_is_reached() {
        let mut state = office();
        let cap = list(&state, "hat.cap");
        let offer = giving(&[("deco.snowglobe", 0), (COIN, cap), ("fun.piano", cap + 1)]);
        state.save_campaign(None, offer, T0).unwrap();
        assert!(!state.wallets["a"].owned.contains("deco.snowglobe"));
        let day = date(2026, 12, 20);
        beat(&mut state, "a", day);
        beat(&mut state, "a", day);
        assert_eq!(state.wallets["a"].count_of("deco.snowglobe"), 1, "once");
        assert_eq!(state.wallets["a"].equipped["deco"], "deco.snowglobe");
        assert_eq!(state.wallets["a"].spent, 0, "nothing is paid for it");
        assert!(!state.wallets["b"].owned.contains("deco.snowglobe"));

        state.buy(&buy("hat.cap")).unwrap();
        assert_eq!(state.wallets["a"].coins, 1);
        assert!(state.room_items.is_empty());
        let view = state.shop_for("a").campaigns.remove(0);
        assert_eq!(view.spent, cap);
        let got: Vec<bool> = view.freebies.iter().map(|freebie| freebie.got).collect();
        assert_eq!(got, [true, true, false]);

        state.buy(&buy("mousepad.basic")).unwrap();
        assert_eq!(state.room_items.len(), 1);
        assert_eq!(
            state.room_items[0].place, None,
            "put away until its owner places it"
        );

        // Taking something back does not bring it again, nor does emptying the wallet.
        state
            .act("a", crate::moderation::Act::ResetWallet, T0)
            .unwrap();
        beat(&mut state, "a", day);
        assert!(!state.wallets["a"].owned.contains("deco.snowglobe"));
        assert_eq!(state.campaigns[0].people["a"].spent, 0);
        state.act("a", crate::moderation::Act::Forget, T0).unwrap();
        assert!(!state.campaigns[0].people.contains_key("a"));
    }

    #[test]
    fn a_freebie_someone_has_already_is_a_copy_or_settled() {
        let mut state = office();
        state.buy(&buy("deco.duck")).unwrap();
        state.buy(&buy("hat.cap")).unwrap();
        let offer = giving(&[("deco.duck", 0), ("hat.cap", 0), ("greenery.palm", 0)]);
        state.save_campaign(None, offer, T0).unwrap();
        for n in 0..MAX_ROOM_ITEMS_EACH as u64 {
            state.room_items.push(RoomItem {
                id: 100 + n,
                item: "greenery.palm".into(),
                owner: "a".into(),
                place: None,
                off: false,
            });
        }
        let day = date(2026, 12, 20);
        beat(&mut state, "a", day);
        assert_eq!(state.wallets["a"].count_of("deco.duck"), 2);
        assert_eq!(state.wallets["a"].count_of("hat.cap"), 1);
        let got = |state: &State| state.campaigns[0].people["a"].got.clone();
        assert!(got(&state).contains("hat.cap"));
        assert!(!got(&state).contains("greenery.palm"), "no room for it yet");
        state.room_items.pop();
        beat(&mut state, "a", day);
        assert!(got(&state).contains("greenery.palm"));
        assert_eq!(state.room_items.len(), MAX_ROOM_ITEMS_EACH);
    }

    #[test]
    fn the_file_keeps_campaigns_and_reads_one_from_before_them() {
        let mut state = office();
        state.save_campaign(None, Offer::new_year(), T0).unwrap();
        beat(&mut state, "a", date(2026, 12, 20));
        let kept = State::from_file(&state.to_file()).unwrap();
        assert_eq!(kept.campaigns, state.campaigns);
        assert_eq!(kept.next_campaign, 2);

        let mut file: serde_json::Value = serde_json::from_slice(&state.to_file()).unwrap();
        file["campaigns"][0]["percent"] = json!(200);
        file["campaigns"][0]["until"] = json!("some day");
        file["nextCampaign"] = json!(0);
        let kept = State::from_file(file.to_string().as_bytes()).unwrap();
        assert_eq!(kept.campaigns[0].offer.percent, MAX_PERCENT);
        assert_eq!(kept.campaigns[0].offer.until, None);
        assert_eq!(kept.next_campaign, 2);

        let object = file.as_object_mut().unwrap();
        object.remove("campaigns");
        object.remove("nextCampaign");
        let old = State::from_file(file.to_string().as_bytes()).unwrap();
        assert!(old.campaigns.is_empty());
    }

    #[test]
    fn a_shop_without_a_campaign_says_nothing_of_one() {
        let shop = serde_json::to_value(office().shop_for("a")).unwrap();
        assert!(shop.get("campaigns").is_none());
        let items = shop["items"].as_array().unwrap();
        assert!(items.iter().all(|item| item.get("was").is_none()));
        assert!(items.iter().all(|item| item.get("name").is_none()));
    }

    #[test]
    fn the_admins_form_is_read_and_checked() {
        let catalog = Catalog::built_in(100);
        let good = [
            ("name", " Yılbaşı "),
            ("on", "1"),
            ("when", "newyear"),
            ("from", "2026-12-20"),
            ("until", ""),
            ("percent", "25"),
            ("group", "wear"),
            ("group", "gift"),
            ("item", "lamp.arm"),
            ("item", "deco.nameplate"),
            ("free0", "deco.snowglobe"),
            ("at0", ""),
            ("free1", ""),
            ("free2", COIN),
            ("at2", "50.000.000"),
        ];
        let (offer, read) = Offer::read(&fields(&good), &catalog);
        assert_eq!(read, Ok(()));
        assert_eq!(offer.name, "Yılbaşı");
        assert!(offer.on && offer.when == When::NewYear);
        assert_eq!(offer.from.as_deref(), Some("2026-12-20"));
        assert_eq!(offer.until, None);
        assert_eq!(offer.groups, BTreeSet::from([Group::Wear, Group::Gift]));
        let items: Vec<&String> = offer.items.iter().collect();
        assert_eq!(items, ["lamp.arm"], "an admin's own thing is left out");
        let freebies: Vec<(&str, u64)> = offer
            .freebies
            .iter()
            .map(|freebie| (freebie.item.as_str(), freebie.at))
            .collect();
        assert_eq!(freebies, [("deco.snowglobe", 0), (COIN, 50_000_000)]);

        let refused = |name: &str, value: &str| {
            let changed: Vec<(&str, &str)> = good
                .iter()
                .map(|(key, kept)| (*key, if *key == name { value } else { *kept }))
                .collect();
            Offer::read(&fields(&changed), &catalog).1.is_err()
        };
        for (name, value) in [
            ("name", " "),
            ("name", &"x".repeat(MAX_CAMPAIGN_NAME + 1)),
            ("from", "20.12.2026"),
            ("until", "2026-12-19"),
            ("percent", "91"),
            ("percent", "-5"),
            ("free0", "gift.tea"),
            ("free0", "deco.nameplate"),
            ("free0", COIN),
            ("at2", "çok"),
        ] {
            assert!(refused(name, value), "{name}={value}");
        }
        let nothing = [("name", "Boş"), ("percent", "0")];
        assert!(Offer::read(&fields(&nothing), &catalog).1.is_err());
        let of_nothing = [("name", "Boş"), ("percent", "10")];
        assert!(Offer::read(&fields(&of_nothing), &catalog).1.is_err());
    }

    #[test]
    fn a_changed_campaign_keeps_what_it_knows_and_there_is_an_end_to_them() {
        let mut state = office();
        let first = giving(&[("deco.duck", 0)]);
        assert_eq!(state.save_campaign(None, first, T0), Ok(true));
        beat(&mut state, "a", date(2026, 12, 20));
        let second = giving(&[("deco.duck", 0), ("deco.cat", 0)]);
        assert_eq!(state.save_campaign(Some(1), second, T0), Ok(false));
        beat(&mut state, "a", date(2026, 12, 20));
        assert_eq!(state.wallets["a"].count_of("deco.duck"), 1);
        assert_eq!(state.wallets["a"].count_of("deco.cat"), 1);
        assert!(state
            .save_campaign(Some(9), off(5, &[Group::All]), T0)
            .is_err());
        while state.campaigns.len() < MAX_CAMPAIGNS {
            state
                .save_campaign(None, off(5, &[Group::All]), T0)
                .unwrap();
        }
        assert!(state
            .save_campaign(None, off(5, &[Group::All]), T0)
            .is_err());
        assert_eq!(state.remove_campaign(1, T0).as_deref(), Some("Eşantiyon"));
        assert_eq!(state.remove_campaign(1, T0), None);
        assert!(state.log.last().unwrap().what.contains("silindi"));
        // The New Year's campaign the page offers holds only things the shop has.
        for freebie in Offer::new_year().freebies {
            assert!(
                may_be_given(&freebie.item, state.catalog()),
                "{}",
                freebie.item
            );
        }
    }
}
