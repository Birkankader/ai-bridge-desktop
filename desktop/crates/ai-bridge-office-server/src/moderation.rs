//! Fair play and the admin's hand (docs/desktop/OFFICE.md, "Fair play" and "Admin"): the rules that
//! decide which tokens count, how the admin sets a person apart, and everything the admin page can
//! do to one person.
//!
//! The office believes what an app says about its tokens, and an app can be made to say anything.
//! So the rules here are ceilings rather than proofs: a day counts up to a ceiling, an app older
//! than the one the office asks for counts nothing, and the admin sees what looks off and decides
//! the rest by hand.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::campaigns::NotGiven;
use crate::catalog::{split_color, split_slot, Area, MAX_COPIES};
use crate::protocol::{day_key, parse_day, Look, MAX_TOKENS};
use crate::state::{shift, AdminPerson, State, CREDIT_DAYS};

/// The ceiling of a day until the admin sets another: three busy days of the person the shop's
/// prices were chosen for.
pub const DEFAULT_DAILY_CAP: u64 = 30_000_000;
/// The admin's acts kept.
pub const MAX_LOG: usize = 300;
/// The look choices only an admin may wear.
pub const ADMIN_LOOK: [&str; 2] = ["crown", "cape"];
/// A day whose tokens grew in this many hours of the clock, or more, was nobody's working day.
pub const ALL_DAY_HOURS: u32 = 16;
/// Days back the flags look.
const FLAG_DAYS: i64 = 7;
/// The most characters of the admin's note on a person.
pub const MAX_NOTE_CHARS: usize = 500;

/// The rules of fair play, set on the admin page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rules {
    /// The most tokens of one day that count for one person; `null` for no ceiling.
    pub daily_cap: Option<u64>,
    /// The oldest app whose tokens count, `x.y.z`; `null` for any. An app that does not say its
    /// version is older than every version.
    pub min_app: Option<String>,
    /// Whether what an agent spends at a computer nobody has used for half an hour counts. The app
    /// leaves those tokens out by itself unless the server's answer says this ([`FairPlay`]).
    pub counts_unattended: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            daily_cap: Some(DEFAULT_DAILY_CAP),
            min_app: None,
            counts_unattended: false,
        }
    }
}

impl Rules {
    /// The rules with what cannot be a rule left out: a ceiling of nothing, a version that is none.
    pub fn checked(mut self) -> Rules {
        self.daily_cap = self
            .daily_cap
            .filter(|cap| *cap > 0)
            .map(|cap| cap.min(MAX_TOKENS));
        self.min_app = self
            .min_app
            .map(|text| text.trim().to_owned())
            .filter(|text| version(text).is_some());
        self
    }

    /// Whether the tokens of an app of version `app` count.
    pub fn takes_app(&self, app: Option<&str>) -> bool {
        let Some(least) = self.min_app.as_deref().and_then(version) else {
            return true;
        };
        app.and_then(version).is_some_and(|app| app >= least)
    }
}

/// `1.2.3` as numbers, a pre-release or build suffix left off. `None` for anything else.
pub fn version(text: &str) -> Option<[u64; 4]> {
    let core = text.trim().split(['-', '+']).next()?;
    let mut parts = [0u64; 4];
    let mut count = 0;
    for part in core.split('.') {
        if count == parts.len() || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts[count] = part.parse().ok()?;
        count += 1;
    }
    (count > 0).then_some(parts)
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// How the admin set a person apart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Standing {
    /// Nothing they spend counts: no tokens for the wallet, none for the leaderboard.
    #[serde(skip_serializing_if = "is_false")]
    pub frozen: bool,
    /// Left out of the leaderboard.
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Cannot say anything in the office's chat.
    #[serde(skip_serializing_if = "is_false")]
    pub muted: bool,
    /// Not let into the office at all.
    #[serde(skip_serializing_if = "is_false")]
    pub banned: bool,
    /// The admin's own note, shown on the admin page only.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Standing {
    fn is_default(&self) -> bool {
        *self == Standing::default()
    }
}

/// One thing the admin did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub at: u64,
    /// The person it was done to; empty for the office as a whole.
    pub target: String,
    /// What was done, in the admin page's Turkish.
    pub what: String,
}

/// What looks off about a person's tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Flag {
    /// Some tokens of the last days did not count.
    Held,
    /// A day of the last days grew in [`ALL_DAY_HOURS`] hours of the clock or more.
    AllDay,
    /// Their app is older than the one the office asks for.
    OldApp,
}

impl Flag {
    /// The pill on the admin page.
    pub fn label(self) -> &'static str {
        match self {
            Flag::Held => "sayılmayan token",
            Flag::AllDay => "gece gündüz",
            Flag::OldApp => "eski sürüm",
        }
    }

    /// What the pill means.
    pub fn meaning(self) -> &'static str {
        match self {
            Flag::Held => "Son 7 günde bildirdiği tokenların bir kısmı kurallar gereği sayılmadı.",
            Flag::AllDay => "Son 7 günün birinde tokenları 16 ya da daha çok farklı saatte arttı.",
            Flag::OldApp => "Uygulaması, ofisin istediği en eski sürümden daha eski.",
        }
    }
}

/// What the admin can do to one person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Give tokens.
    Grant(u64),
    /// Take tokens.
    Take(u64),
    /// Count every kept day again by the ceiling in force.
    Recount,
    /// Strike a day out: nothing of it counts.
    VoidDay(String),
    /// Strike every kept day out.
    VoidAll,
    /// Count a struck-out day again.
    RestoreDay(String),
    Freeze(bool),
    Hide(bool),
    Mute(bool),
    Ban(bool),
    /// Make them an admin of the office, or no longer one.
    Admin(bool),
    Note(String),
    /// Give a thing of the shop for nothing; a desk's thing they own already is given as a copy.
    GiveItem(String),
    /// Take a thing, every copy of it, off their desk and out of what they own.
    TakeItem {
        item: String,
        refund: bool,
    },
    /// Take everything off their desk and put what is left back in its standard place.
    ClearDesk,
    /// Forget the look they chose.
    ResetLook,
    /// Take one of their things out of the office.
    RemoveThing {
        id: u64,
        refund: bool,
    },
    /// Empty the wallet: tokens, what was spent, the things.
    ResetWallet,
    /// Forget one computer of theirs, by its install id. Their tokens and things stay, and a
    /// computer still in the office is back at its next presence.
    ForgetInstall(String),
    /// Forget the person altogether.
    Forget,
}

/// A count of tokens as the admin typed it: digits, with dots, commas, spaces or underscores
/// between them.
pub fn parse_tokens(text: &str) -> Result<u64, String> {
    let digits: String = text
        .chars()
        .filter(|c| !matches!(c, '.' | ',' | '_' | ' ' | '\u{a0}'))
        .collect();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("\"{text}\" bir token sayısı değil."));
    }
    digits
        .parse::<u64>()
        .ok()
        .filter(|tokens| *tokens <= MAX_TOKENS)
        .ok_or_else(|| "Token sayısı çok büyük.".to_owned())
}

impl Act {
    /// Reads the act a form of the admin page sent.
    pub fn parse(fields: &[(String, String)]) -> Result<Act, String> {
        let get = |name: &str| crate::auth::field(fields, name).unwrap_or_default().trim();
        let on = || matches!(get("on"), "1" | "true" | "on");
        let refund = || matches!(get("refund"), "1" | "true" | "on");
        let tokens = || {
            parse_tokens(get("tokens")).and_then(|tokens| {
                if tokens == 0 {
                    Err("Token sayısı sıfırdan büyük olmalı.".to_owned())
                } else {
                    Ok(tokens)
                }
            })
        };
        let day = || {
            parse_day(get("day"))
                .map(day_key)
                .ok_or_else(|| format!("\"{}\" bir gün değil (YYYY-AA-GG).", get("day")))
        };
        let item = || {
            Some(get("item"))
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| "Eşya seçilmedi.".to_owned())
        };
        Ok(match get("action") {
            "grant" => Act::Grant(tokens()?),
            "take" => Act::Take(tokens()?),
            "recount" => Act::Recount,
            "voidDay" => Act::VoidDay(day()?),
            "voidAll" => Act::VoidAll,
            "restoreDay" => Act::RestoreDay(day()?),
            "freeze" => Act::Freeze(on()),
            "hide" => Act::Hide(on()),
            "mute" => Act::Mute(on()),
            "ban" => Act::Ban(on()),
            "admin" => Act::Admin(on()),
            "note" => Act::Note(get("note").chars().take(MAX_NOTE_CHARS).collect()),
            "giveItem" => Act::GiveItem(item()?),
            "takeItem" => Act::TakeItem {
                item: item()?,
                refund: refund(),
            },
            "clearDesk" => Act::ClearDesk,
            "resetLook" => Act::ResetLook,
            "removeThing" => Act::RemoveThing {
                id: get("thing")
                    .parse()
                    .map_err(|_| "Ofis eşyası seçilmedi.".to_owned())?,
                refund: refund(),
            },
            "resetWallet" => Act::ResetWallet,
            "forgetInstall" => Act::ForgetInstall(
                Some(get("install"))
                    .filter(|install| !install.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| "Bilgisayar seçilmedi.".to_owned())?,
            ),
            "forget" => Act::Forget,
            other => return Err(format!("\"{other}\" diye bir işlem yok.")),
        })
    }
}

/// A count with dots between thousands, as the admin page writes it.
fn dotted(n: u64) -> String {
    crate::admin::thousands(n)
}

/// One day of a person on the admin page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminDay {
    pub day: String,
    /// What their apps reported for the day.
    pub raw: u64,
    /// How much of it counted.
    pub counted: u64,
    /// The hours of the clock (UTC) in which it grew, bit `h` for hour `h`.
    pub hours: u32,
    pub voided: bool,
}

/// One thing a person owns for their desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminOwned {
    pub item: String,
    /// How many of it they own: 1, or more for a desk's thing with copies.
    pub count: u32,
    /// On the desk, or for clothes on the figure.
    pub equipped: bool,
    /// What it costs in the shop now.
    pub price: u64,
    /// Where it goes: `desk`, or `wear` for clothes.
    pub area: Area,
}

/// One thing a person has in the office.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminThing {
    pub id: u64,
    pub item: String,
    pub placed: bool,
    pub price: u64,
}

/// Everything about one person, for their page of the admin pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminDetail {
    pub person: AdminPerson,
    /// The tokens that counted, ever.
    pub earned: u64,
    /// The kept days, newest first.
    pub days: Vec<AdminDay>,
    pub owned: Vec<AdminOwned>,
    pub things: Vec<AdminThing>,
    pub look: Look,
    /// The shop's things the admin can give: what they do not own, and a desk's thing they own fewer
    /// of than one may.
    pub giveable: Vec<String>,
    /// What the admin did to them, newest first.
    pub log: Vec<LogEntry>,
}

impl State {
    /// What looks off about `id`'s tokens. `today` is the server's day, `YYYY-MM-DD`.
    pub(crate) fn flags(&self, id: &str, today: &str) -> Vec<Flag> {
        let mut flags = Vec::new();
        let from = parse_day(today).map_or_else(String::new, |day| day_key(shift(day, -FLAG_DAYS)));
        if let Some(wallet) = self.wallets.get(id) {
            let held = wallet
                .credited
                .range(from.clone()..)
                .any(|(day, raw)| *raw > wallet.counted.get(day).copied().unwrap_or(0));
            if held {
                flags.push(Flag::Held);
            }
            let all_day = wallet
                .hours
                .range(from..)
                .any(|(_, hours)| hours.count_ones() >= ALL_DAY_HOURS);
            if all_day {
                flags.push(Flag::AllDay);
            }
        }
        let newest = self.people.get(id).and_then(|person| {
            person
                .installs
                .values()
                .max_by_key(|install| install.last_seen)
        });
        if newest.is_some_and(|install| !self.rules.takes_app(install.app.as_deref())) {
            flags.push(Flag::OldApp);
        }
        flags
    }

    /// Whether the admin closed the office to `user`.
    pub fn is_banned(&self, user: &str) -> bool {
        self.standings.get(user).is_some_and(|s| s.banned)
    }

    /// Whether the admin took `user`'s voice in the chat.
    pub fn is_muted(&self, user: &str) -> bool {
        self.standings.get(user).is_some_and(|s| s.muted)
    }

    /// The rules in force.
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Writes one line of the admin log. `target` is a person's id, or empty for the office.
    pub(crate) fn note_act(&mut self, target: &str, what: String, now: u64) {
        self.log.push(LogEntry {
            at: now,
            target: target.to_owned(),
            what,
        });
        if self.log.len() > MAX_LOG {
            let extra = self.log.len() - MAX_LOG;
            self.log.drain(..extra);
        }
        self.changes += 1;
    }

    /// Puts new rules in force. They hold for what comes in from now on; what counted before stays
    /// as it is until the admin counts a person again.
    pub fn set_rules(&mut self, rules: Rules, now: u64) {
        let rules = rules.checked();
        if rules == self.rules {
            return;
        }
        let cap = rules
            .daily_cap
            .map_or_else(|| "yok".to_owned(), |cap| format!("{} token", dotted(cap)));
        let app = rules.min_app.clone().unwrap_or_else(|| "yok".to_owned());
        let unattended = if rules.counts_unattended {
            "sayılır"
        } else {
            "sayılmaz"
        };
        self.rules = rules;
        self.note_act(
            "",
            format!(
                "Kurallar değişti: günlük tavan {cap}, en eski sürüm {app}, bilgisayar başında kimse yokken harcanan {unattended}."
            ),
            now,
        );
    }

    fn standing_mut(&mut self, target: &str) -> &mut Standing {
        self.standings.entry(target.to_owned()).or_default()
    }

    /// Drops a standing that says nothing, so the file lists only people the admin set apart.
    fn tidy_standing(&mut self, target: &str) {
        if self.standings.get(target).is_some_and(Standing::is_default) {
            self.standings.remove(target);
        }
    }

    /// What a day counts by the ceiling in force.
    fn by_the_rules(&self, raw: u64) -> u64 {
        self.rules.daily_cap.map_or(raw, |cap| raw.min(cap))
    }

    /// Sets what `day` of `target` counts, and moves what they earned by the difference.
    fn set_counted(&mut self, target: &str, day: &str, counts: u64) {
        let Some(wallet) = self.wallets.get_mut(target) else {
            return;
        };
        let before = wallet.counted.get(day).copied().unwrap_or(0);
        wallet.earned = wallet.earned.saturating_sub(before).saturating_add(counts);
        if counts == 0 {
            wallet.counted.remove(day);
        } else {
            wallet.counted.insert(day.to_owned(), counts);
        }
    }

    /// Does `act` to `target` and writes it into the log. The answer says what was done; the error,
    /// why nothing was, both in the admin page's Turkish.
    pub fn act(&mut self, target: &str, act: Act, now: u64) -> Result<String, String> {
        if !self.known_ids().contains(target) && !matches!(act, Act::Ban(true) | Act::Admin(true)) {
            return Err(format!("Ofis \"{target}\" diye birini tanımıyor."));
        }
        let done = match act {
            Act::Grant(tokens) => {
                let wallet = self.wallets.entry(target.to_owned()).or_default();
                wallet.granted = wallet.granted.saturating_add(tokens);
                format!("{} token verildi.", dotted(tokens))
            }
            Act::Take(tokens) => {
                let wallet = self.wallets.entry(target.to_owned()).or_default();
                wallet.taken = wallet.taken.saturating_add(tokens);
                format!("{} token alındı.", dotted(tokens))
            }
            Act::Recount => {
                let days: Vec<(String, u64)> = self
                    .wallets
                    .get(target)
                    .map(|wallet| {
                        wallet
                            .credited
                            .iter()
                            .map(|(day, raw)| (day.clone(), *raw))
                            .collect()
                    })
                    .unwrap_or_default();
                let before = self.wallets.get(target).map_or(0, |wallet| wallet.earned);
                for (day, raw) in days {
                    let voided = self
                        .wallets
                        .get(target)
                        .is_some_and(|wallet| wallet.voided.contains(&day));
                    let counts = if voided { 0 } else { self.by_the_rules(raw) };
                    self.set_counted(target, &day, counts);
                }
                let after = self.wallets.get(target).map_or(0, |wallet| wallet.earned);
                self.remake_snapshot(now);
                format!(
                    "Günler tavana göre yeniden sayıldı: kazanılan {} → {} token.",
                    dotted(before),
                    dotted(after)
                )
            }
            Act::VoidDay(day) => {
                let wallet = self.wallets.entry(target.to_owned()).or_default();
                wallet.voided.insert(day.clone());
                self.set_counted(target, &day, 0);
                self.remake_snapshot(now);
                format!("{day} günü silindi: o günün tokenları sayılmıyor.")
            }
            Act::VoidAll => {
                let days: Vec<String> = self
                    .wallets
                    .get(target)
                    .map(|wallet| wallet.credited.keys().cloned().collect())
                    .unwrap_or_default();
                for day in &days {
                    if let Some(wallet) = self.wallets.get_mut(target) {
                        wallet.voided.insert(day.clone());
                    }
                    self.set_counted(target, day, 0);
                }
                self.remake_snapshot(now);
                format!("Tutulan {} günün hepsi silindi.", days.len())
            }
            Act::RestoreDay(day) => {
                let raw = self.wallets.get_mut(target).and_then(|wallet| {
                    wallet.voided.remove(&day);
                    wallet.credited.get(&day).copied()
                });
                let counts = self.by_the_rules(raw.unwrap_or(0));
                self.set_counted(target, &day, counts);
                self.remake_snapshot(now);
                format!("{day} günü yeniden sayıldı: {} token.", dotted(counts))
            }
            Act::Freeze(on) => {
                self.standing_mut(target).frozen = on;
                if on {
                    "Kazanç donduruldu: harcadığı tokenlar sayılmıyor.".to_owned()
                } else {
                    "Kazanç yeniden açıldı.".to_owned()
                }
            }
            Act::Hide(on) => {
                self.standing_mut(target).hidden = on;
                self.remake_snapshot(now);
                if on {
                    "Sıralamadan çıkarıldı.".to_owned()
                } else {
                    "Sıralamaya geri alındı.".to_owned()
                }
            }
            Act::Mute(on) => {
                self.standing_mut(target).muted = on;
                if on {
                    "Sohbette susturuldu.".to_owned()
                } else {
                    "Sohbette yeniden konuşabiliyor.".to_owned()
                }
            }
            Act::Ban(on) => {
                self.standing_mut(target).banned = on;
                if on {
                    self.people.remove(target);
                    self.remake_snapshot(now);
                    "Ofisten uzaklaştırıldı.".to_owned()
                } else {
                    "Ofise yeniden girebiliyor.".to_owned()
                }
            }
            Act::Admin(on) => {
                if on {
                    self.admins.insert(target.to_owned());
                    "Yönetici yapıldı.".to_owned()
                } else {
                    self.admins.remove(target);
                    "Yöneticilikten alındı.".to_owned()
                }
            }
            Act::Note(note) => {
                self.standing_mut(target).note = note;
                "Not güncellendi.".to_owned()
            }
            Act::GiveItem(id) => {
                let item = self
                    .catalog()
                    .item(&id)
                    .cloned()
                    .ok_or_else(|| format!("Dükkânda \"{id}\" diye bir eşya yok."))?;
                if item.admin_only() && !self.is_admin(target) {
                    return Err("Bu eşya yöneticiye özel; önce yönetici yapın.".to_owned());
                }
                // Put on, on the desk or the figure, when nothing is in its slot yet; one more of a
                // desk's thing is a copy, which the person puts in one of its copy slots themselves.
                match self.hand_over(target, &item) {
                    Ok(1) => format!("{id} verildi."),
                    Ok(count) => format!("{id} verildi; artık {count} tane."),
                    Err(NotGiven::Theirs) => return Err("Bu eşya zaten onun.".to_owned()),
                    Err(NotGiven::TooManyCopies) => {
                        return Err(format!(
                            "Bundan zaten {} tane var; birinden en çok bu kadar olabilir.",
                            MAX_COPIES + 1
                        ))
                    }
                    // Never owned: people send gifts to each other.
                    Err(NotGiven::Gift) => {
                        return Err(
                            "Hediyeler verilemez; ofistekiler onları birbirine gönderir."
                                .to_owned(),
                        )
                    }
                }
            }
            Act::TakeItem { item, refund } => {
                let price = self.catalog().item(&item).map_or(0, |item| item.price);
                let wallet = self
                    .wallets
                    .get_mut(target)
                    .filter(|wallet| wallet.owned.contains(&item))
                    .ok_or_else(|| "Bu eşya onun değil.".to_owned())?;
                // Every one of it: the first and its copies, off every slot that holds one.
                let count = wallet.count_of(&item);
                wallet.owned.remove(&item);
                wallet.copies.remove(&item);
                let mut emptied = Vec::new();
                wallet.equipped.retain(|slot, equipped| {
                    let keep = split_color(equipped).0 != item;
                    if !keep {
                        emptied.push(slot.clone());
                    }
                    keep
                });
                let back = price.saturating_mul(u64::from(count));
                if refund {
                    wallet.spent = wallet.spent.saturating_sub(back);
                }
                // A copy slot's place goes with its thing, as when its owner takes it off.
                for slot in emptied {
                    if split_slot(&slot).1.is_some() {
                        self.forget_place(target, &slot);
                    }
                }
                let what = if count > 1 {
                    format!("{item} ({count} tane)")
                } else {
                    item
                };
                if refund {
                    format!("{what} geri alındı, {} token iade edildi.", dotted(back))
                } else {
                    format!("{what} geri alındı, iade yok.")
                }
            }
            Act::ClearDesk => {
                // The desk only: the clothes go with the figure.
                let catalog = self.catalog().clone();
                if let Some(wallet) = self.wallets.get_mut(target) {
                    wallet
                        .equipped
                        .retain(|_, item| catalog.area_of(item) != Area::Desk);
                }
                self.arrangements.remove(target);
                "Masası boşaltıldı.".to_owned()
            }
            Act::ResetLook => {
                self.looks.remove(target);
                let catalog = self.catalog().clone();
                let undressed = self.wallets.get_mut(target).is_some_and(|wallet| {
                    let before = wallet.equipped.len();
                    wallet
                        .equipped
                        .retain(|_, item| catalog.area_of(item) != Area::Wear);
                    wallet.equipped.len() != before
                });
                if undressed {
                    "Görünümü sıfırlandı, giysileri çıkarıldı.".to_owned()
                } else {
                    "Görünümü sıfırlandı.".to_owned()
                }
            }
            Act::RemoveThing { id, refund } => {
                let at = self
                    .room_items
                    .iter()
                    .position(|thing| thing.id == id && thing.owner == target)
                    .ok_or_else(|| "Ofiste onun böyle bir eşyası yok.".to_owned())?;
                let thing = self.room_items.remove(at);
                let price = self
                    .catalog()
                    .item(&thing.item)
                    .map_or(0, |item| item.price);
                if refund {
                    if let Some(wallet) = self.wallets.get_mut(target) {
                        wallet.spent = wallet.spent.saturating_sub(price);
                    }
                    format!(
                        "{} ofisten kaldırıldı, {} token iade edildi.",
                        thing.item,
                        dotted(price)
                    )
                } else {
                    format!("{} ofisten kaldırıldı, iade yok.", thing.item)
                }
            }
            Act::ResetWallet => {
                if let Some(wallet) = self.wallets.get_mut(target) {
                    wallet.earned = 0;
                    wallet.spent = 0;
                    wallet.granted = 0;
                    wallet.taken = 0;
                    wallet.received = 0;
                    wallet.coins = 0;
                    wallet.owned.clear();
                    wallet.copies.clear();
                    wallet.equipped.clear();
                }
                // What campaigns gave them is gone with the rest and is not given again.
                for campaign in &mut self.campaigns {
                    if let Some(tally) = campaign.people.get_mut(target) {
                        tally.spent = 0;
                    }
                }
                self.arrangements.remove(target);
                self.room_items.retain(|thing| thing.owner != target);
                "Cüzdanı sıfırlandı: tokenları ve eşyaları gitti.".to_owned()
            }
            Act::ForgetInstall(install) => {
                let app = self
                    .people
                    .get(target)
                    .and_then(|person| person.installs.get(&install))
                    .map(|install| install.app.as_deref().unwrap_or("sürüm yok").to_owned());
                let Some(app) = app else {
                    return Err("Bu bilgisayar artık listede yok.".to_owned());
                };
                // The same as when the computer leaves by itself.
                self.leave(target, &install, now);
                format!("Bilgisayarı silindi: {install} ({app}).")
            }
            Act::Forget => {
                self.people.remove(target);
                self.wallets.remove(target);
                self.looks.remove(target);
                self.arrangements.remove(target);
                self.seats.remove(target);
                self.standings.remove(target);
                self.admins.remove(target);
                for campaign in &mut self.campaigns {
                    campaign.people.remove(target);
                }
                self.room_items.retain(|thing| thing.owner != target);
                self.forget_in_foosball(target);
                self.remake_snapshot(now);
                "Ofisten tamamen silindi.".to_owned()
            }
        };
        self.tidy_standing(target);
        self.note_act(target, done.clone(), now);
        Ok(done)
    }

    /// Everything about `id` for their admin page; `None` for someone the office knows nothing of.
    pub fn admin_detail(&mut self, id: &str, now: u64, today: Date) -> Option<AdminDetail> {
        if !self.known_ids().contains(id) {
            return None;
        }
        let key = day_key(today);
        self.day.clone_from(&key);
        let person = self.admin_person(id, now, &key);
        let wallet = self.wallets.get(id);
        let oldest = day_key(shift(today, -CREDIT_DAYS));
        let mut days: BTreeMap<String, AdminDay> = BTreeMap::new();
        if let Some(wallet) = wallet {
            for (day, raw) in wallet.credited.range(oldest.clone()..) {
                days.insert(
                    day.clone(),
                    AdminDay {
                        day: day.clone(),
                        raw: *raw,
                        counted: wallet.counted.get(day).copied().unwrap_or(0),
                        hours: wallet.hours.get(day).copied().unwrap_or(0),
                        voided: wallet.voided.contains(day),
                    },
                );
            }
        }
        let owned = wallet
            .map(|wallet| {
                wallet
                    .owned
                    .iter()
                    .map(|item| AdminOwned {
                        item: item.clone(),
                        count: wallet.count_of(item),
                        equipped: wallet
                            .equipped
                            .values()
                            .any(|equipped| split_color(equipped).0 == item),
                        price: self.catalog().item(item).map_or(0, |item| item.price),
                        area: self.catalog().area_of(item),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let things = self
            .room_items
            .iter()
            .filter(|thing| thing.owner == id)
            .map(|thing| AdminThing {
                id: thing.id,
                item: thing.item.clone(),
                placed: thing.place.is_some(),
                price: self
                    .catalog()
                    .item(&thing.item)
                    .map_or(0, |item| item.price),
            })
            .collect();
        let giveable = self
            .catalog()
            .items()
            .iter()
            .filter(|item| item.area != Area::Gift)
            .filter(|item| {
                // A desk's thing until they own the most of it one may; clothes until they own one.
                let most = match item.area {
                    Area::Desk => MAX_COPIES + 1,
                    _ => 1,
                };
                item.area == Area::Room
                    || wallet.map_or(0, |wallet| wallet.count_of(&item.id)) < most
            })
            .filter(|item| !item.admin_only() || self.is_admin(id))
            .map(|item| item.id.clone())
            .collect();
        Some(AdminDetail {
            earned: wallet.map_or(0, |wallet| wallet.earned),
            days: days.into_values().rev().collect(),
            owned,
            things,
            look: self.looks.get(id).cloned().unwrap_or_default(),
            giveable,
            log: self
                .log
                .iter()
                .rev()
                .filter(|entry| entry.target == id)
                .cloned()
                .collect(),
            person,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{parse_buy, parse_look, parse_presence, parse_room_buy};
    use crate::state::Refusal;
    use serde_json::json;

    const NOW: u64 = 1_765_190_000_000;

    fn today() -> Date {
        Date::new(2026, 12, 8).unwrap()
    }

    fn presence(state: &mut State, user: &str, app: &str, usage: serde_json::Value) {
        presence_at(state, user, app, usage, NOW);
    }

    fn presence_at(state: &mut State, user: &str, app: &str, usage: serde_json::Value, now: u64) {
        let body = json!({
            "protocol": 1, "user": user, "name": user.to_uppercase(), "install": "i1",
            "state": "working", "app": app, "usage": usage
        });
        let presence = parse_presence(body.to_string().as_bytes()).unwrap();
        state.ensure_snapshot(today(), now);
        state.presence(&presence, now, today());
    }

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert_eq!(version("0.84.0"), Some([0, 84, 0, 0]));
        assert_eq!(version(" 1.2 "), Some([1, 2, 0, 0]));
        assert_eq!(version("0.84.0-beta.1"), Some([0, 84, 0, 0]));
        for bad in ["", "v1.2", "1..2", "1.2.3.4.5", "one", "1.x"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        let rules = Rules {
            daily_cap: None,
            min_app: Some("0.84.0".into()),
            counts_unattended: false,
        };
        assert!(rules.takes_app(Some("0.84.0")));
        assert!(rules.takes_app(Some("0.100.1")));
        assert!(!rules.takes_app(Some("0.83.9")));
        assert!(!rules.takes_app(Some("something")));
        assert!(!rules.takes_app(None), "an app that does not say is older");
        assert!(Rules::default().takes_app(None));
    }

    #[test]
    fn rules_that_cannot_be_rules_are_left_out() {
        let rules = Rules {
            daily_cap: Some(0),
            min_app: Some("newest".into()),
            counts_unattended: false,
        }
        .checked();
        assert_eq!(rules.daily_cap, None);
        assert_eq!(rules.min_app, None);
        let read: Rules = serde_json::from_str("{}").unwrap();
        assert_eq!(
            read,
            Rules::default(),
            "a file without a rule has the default"
        );
        let none: Rules = serde_json::from_str(r#"{"dailyCap":null}"#).unwrap();
        assert_eq!(none.daily_cap, None, "null is no ceiling");
        assert!(
            !none.counts_unattended,
            "a file from before the rule leaves the unattended tokens out"
        );
    }

    #[test]
    fn the_office_says_when_unattended_tokens_count() {
        let mut state = State::default();
        presence(&mut state, "ada", "0.84.0", json!({}));
        let shop = serde_json::to_value(state.shop_for("ada")).unwrap();
        assert_eq!(
            shop["fairPlay"].get("countsUnattended"),
            None,
            "absent while the app is to leave them out"
        );
        state.set_rules(
            Rules {
                counts_unattended: true,
                ..Rules::default()
            },
            NOW,
        );
        let shop = serde_json::to_value(state.shop_for("ada")).unwrap();
        assert_eq!(shop["fairPlay"]["countsUnattended"], true);
        assert!(state
            .log
            .last()
            .unwrap()
            .what
            .contains("kimse yokken harcanan sayılır"));
        // The same rules again change nothing and are not logged twice.
        let logged = state.log.len();
        state.set_rules(
            Rules {
                counts_unattended: true,
                ..Rules::default()
            },
            NOW,
        );
        assert_eq!(state.log.len(), logged);
    }

    #[test]
    fn a_day_counts_up_to_its_ceiling() {
        let mut state = State::default();
        state.set_rules(
            Rules {
                daily_cap: Some(1_000),
                min_app: None,
                counts_unattended: false,
            },
            NOW,
        );
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 700, "output": 0 } }),
        );
        assert_eq!(state.wallet("ada").unwrap().earned, 700);
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 5_000, "output": 0 } }),
        );
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.earned, 1_000, "held at the ceiling");
        assert_eq!(
            wallet.credited["2026-12-08"], 5_000,
            "what came is remembered"
        );
        assert_eq!(wallet.counted["2026-12-08"], 1_000);
        // Another day has its own ceiling, and the first never grows past its own.
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-07": { "input": 300, "output": 0 }, "2026-12-08": { "input": 9_000, "output": 0 } }),
        );
        assert_eq!(state.wallet("ada").unwrap().earned, 1_300);
        let shop = state.shop_for("ada");
        assert_eq!(shop.fair_play.daily_cap, Some(1_000));
        assert_eq!(shop.fair_play.today, 1_000);
        assert_eq!(shop.wallet.balance, 1_300);
        // The leaderboard is made of what counted.
        let ranking = state.ranking("2026-12-07", "2026-12-08");
        assert_eq!(ranking[0].tokens, 1_300);
        assert_eq!(state.flags("ada", "2026-12-08"), [Flag::Held]);
    }

    #[test]
    fn an_app_older_than_the_office_asks_for_counts_nothing() {
        let mut state = State::default();
        state.set_rules(
            Rules {
                daily_cap: None,
                min_app: Some("0.84.0".into()),
                counts_unattended: false,
            },
            NOW,
        );
        presence(
            &mut state,
            "old",
            "0.83.0",
            json!({ "2026-12-08": { "input": 500, "output": 0 } }),
        );
        assert_eq!(state.wallet("old").unwrap().earned, 0);
        let shop = state.shop_for("old");
        assert_eq!(shop.fair_play.update_needed, Some(true));
        assert_eq!(state.flags("old", "2026-12-08"), [Flag::Held, Flag::OldApp]);
        // After the update only what grows from then on counts: what was held back stays out.
        presence(
            &mut state,
            "old",
            "0.84.0",
            json!({ "2026-12-08": { "input": 800, "output": 0 } }),
        );
        assert_eq!(state.wallet("old").unwrap().earned, 300);
        assert_eq!(state.shop_for("old").fair_play.update_needed, None);
    }

    #[test]
    fn the_hours_a_day_grew_in_are_kept() {
        let mut state = State::default();
        let hour = 3_600_000;
        for step in 0..17u64 {
            presence_at(
                &mut state,
                "bot",
                "0.84.0",
                json!({ "2026-12-08": { "input": 100 * (step + 1), "output": 0 } }),
                NOW + step * hour,
            );
        }
        let wallet = state.wallet("bot").unwrap();
        assert_eq!(wallet.hours["2026-12-08"].count_ones(), 17);
        assert_eq!(state.flags("bot", "2026-12-08"), [Flag::AllDay]);
        // A day reported long after it ended has no hours: nobody watched it grow.
        presence(
            &mut state,
            "late",
            "0.84.0",
            json!({ "2026-11-20": { "input": 100, "output": 0 } }),
        );
        assert!(state.wallet("late").unwrap().hours.is_empty());
    }

    #[test]
    fn a_file_from_before_the_rules_keeps_what_it_credited() {
        let file = json!({
            "schemaVersion": 1,
            "wallets": { "ada": { "earned": 900, "spent": 100, "credited": { "2026-12-07": 900 } } }
        });
        let state = State::from_file(file.to_string().as_bytes()).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.counted["2026-12-07"], 900);
        assert_eq!(wallet.balance(), 800);
        assert_eq!(state.rules(), &Rules::default());
        // Written and read again, the rules are there and nothing is counted twice.
        let again = State::from_file(&state.to_file()).unwrap();
        assert_eq!(again.wallet("ada").unwrap(), wallet);
    }

    #[test]
    fn the_admin_gives_takes_and_counts_again() {
        let mut state = State::default();
        state.set_rules(
            Rules {
                daily_cap: None,
                min_app: None,
                counts_unattended: false,
            },
            NOW,
        );
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-07": { "input": 9_000, "output": 0 }, "2026-12-08": { "input": 400, "output": 0 } }),
        );
        assert_eq!(state.wallet("ada").unwrap().balance(), 9_400);
        state.act("ada", Act::Grant(100), NOW).unwrap();
        state.act("ada", Act::Take(500), NOW).unwrap();
        assert_eq!(state.wallet("ada").unwrap().balance(), 9_000);
        assert_eq!(state.shop_for("ada").wallet.earned, 9_000);
        // A ceiling set afterwards holds for what was counted before only when the admin says so.
        state.set_rules(
            Rules {
                daily_cap: Some(1_000),
                min_app: None,
                counts_unattended: false,
            },
            NOW,
        );
        assert_eq!(state.wallet("ada").unwrap().earned, 9_400);
        let done = state.act("ada", Act::Recount, NOW).unwrap();
        assert!(done.contains("9.400 → 1.400"), "{done}");
        assert_eq!(state.wallet("ada").unwrap().earned, 1_400);
        assert_eq!(state.ranking("2026-12-07", "2026-12-07")[0].tokens, 1_000);
        // More was taken than is left: the balance stops at nothing.
        state.act("ada", Act::Take(1_000_000), NOW).unwrap();
        assert_eq!(state.wallet("ada").unwrap().balance(), 0);
        assert!(state.act("nobody", Act::Grant(5), NOW).is_err());
    }

    #[test]
    fn giving_taking_and_emptying_a_wallet_reach_tokens_that_came_with_gifts() {
        let mut state = State::default();
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 1_000, "output": 0 } }),
        );
        state.wallets.get_mut("ada").unwrap().received = 500;
        assert_eq!(state.wallet("ada").unwrap().balance(), 1_500);
        state.act("ada", Act::Grant(100), NOW).unwrap();
        assert_eq!(state.wallet("ada").unwrap().balance(), 1_600);
        // A take larger than what counted and was given still takes from what came with gifts.
        state.act("ada", Act::Take(1_400), NOW).unwrap();
        assert_eq!(state.wallet("ada").unwrap().balance(), 200);
        let person = state.admin_person("ada", NOW, "2026-12-08");
        assert_eq!((person.balance, person.received), (200, 500));
        state.act("ada", Act::ResetWallet, NOW).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert_eq!((wallet.balance(), wallet.received), (0, 0));
    }

    #[test]
    fn a_day_struck_out_counts_nothing_until_it_is_restored() {
        let mut state = State::default();
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 400, "output": 0 } }),
        );
        state
            .act("ada", Act::VoidDay("2026-12-08".into()), NOW)
            .unwrap();
        assert_eq!(state.wallet("ada").unwrap().earned, 0);
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 900, "output": 0 } }),
        );
        assert_eq!(
            state.wallet("ada").unwrap().earned,
            0,
            "what comes later counts nothing either"
        );
        assert!(state.ranking("2026-12-08", "2026-12-08").is_empty());
        state
            .act("ada", Act::RestoreDay("2026-12-08".into()), NOW)
            .unwrap();
        assert_eq!(state.wallet("ada").unwrap().earned, 900);
        state.act("ada", Act::VoidAll, NOW).unwrap();
        assert_eq!(state.wallet("ada").unwrap().earned, 0);
        assert!(state.wallet("ada").unwrap().voided.contains("2026-12-08"));
    }

    #[test]
    fn frozen_hidden_and_banned() {
        let mut state = State::default();
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 400, "output": 0 } }),
        );
        presence(
            &mut state,
            "bob",
            "0.84.0",
            json!({ "2026-12-08": { "input": 300, "output": 0 } }),
        );
        state.act("ada", Act::Freeze(true), NOW).unwrap();
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 4_000, "output": 0 } }),
        );
        assert_eq!(state.wallet("ada").unwrap().earned, 400);
        assert_eq!(state.shop_for("ada").fair_play.frozen, Some(true));
        state.act("ada", Act::Freeze(false), NOW).unwrap();
        assert!(
            state.standings.is_empty(),
            "a standing that says nothing is not kept"
        );

        state.act("ada", Act::Hide(true), NOW).unwrap();
        let ranking = state.ranking("2026-12-08", "2026-12-08");
        assert_eq!(ranking.len(), 1);
        assert_eq!(ranking[0].id, "bob");
        assert!(state.act("ada", Act::Mute(true), NOW).is_ok());
        assert!(state.is_muted("ada"));

        state.act("bob", Act::Ban(true), NOW).unwrap();
        assert!(state.is_banned("bob"));
        assert!(
            !state.knows("bob", "i1"),
            "a banned person is out of the room"
        );
        assert!(
            state.wallet("bob").is_some(),
            "their wallet waits for the admin's word"
        );
        // Someone the office never saw can be kept out before they come.
        state.act("mallory", Act::Ban(true), NOW).unwrap();
        assert!(state.is_banned("mallory"));
        let log = &state.admin_view(NOW, today()).log;
        assert_eq!(log[0].target, "mallory");
        assert_eq!(log[0].what, "Ofisten uzaklaştırıldı.");
    }

    #[test]
    fn only_an_admin_has_an_admins_own_things() {
        let mut state = State::default();
        presence(&mut state, "boss", "0.84.0", json!({}));
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 400, "output": 0 } }),
        );
        let buy = |user: &str, item: &str| {
            parse_buy(
                json!({ "protocol": 1, "user": user, "install": "i1", "item": item })
                    .to_string()
                    .as_bytes(),
            )
            .unwrap()
        };
        assert_eq!(
            state.buy(&buy("ada", "deco.nameplate")),
            Err(Refusal::AdminOnly)
        );
        assert_eq!(
            state.buy(&buy("boss", "deco.nameplate")),
            Err(Refusal::AdminOnly)
        );
        assert!(state
            .shop_for("boss")
            .items
            .iter()
            .all(|item| !item.admin_only()));

        state.act("boss", Act::Admin(true), NOW).unwrap();
        let shop = state.shop_for("boss");
        assert_eq!(shop.admin, Some(true));
        assert!(shop.items.iter().any(|item| item.id == "deco.nameplate"));
        // Free, so an admin who never spent a token can have it.
        assert_eq!(state.buy(&buy("boss", "deco.nameplate")), Ok(()));
        let rack = parse_room_buy(
            json!({ "protocol": 1, "user": "boss", "install": "i1", "item": "fun.serverrack",
                    "place": { "x": 0.0, "z": 0.0, "turn": 0.0 } })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        assert!(state.room_buy(&rack).is_ok());
        let look = |user: &str| {
            parse_look(
                json!({ "protocol": 1, "user": user, "install": "i1",
                        "look": { "crown": "gold", "cape": "royal", "hair": "bob" } })
                .to_string()
                .as_bytes(),
            )
            .unwrap()
        };
        state.update_look(&look("boss")).unwrap();
        state.update_look(&look("ada")).unwrap();
        assert_eq!(state.look_of("boss").len(), 3);
        assert_eq!(
            state.look_of("ada").keys().collect::<Vec<_>>(),
            ["hair"],
            "the crown and the cape are left out for anyone else"
        );

        let answer = state.answer("ada", NOW);
        let boss = answer.people.iter().find(|row| row.id == "boss").unwrap();
        assert_eq!(boss.admin, Some(true));
        assert_eq!(boss.desk.as_ref().unwrap()["deco"], "deco.nameplate");
        assert_eq!(boss.look.as_ref().unwrap()["crown"], "gold");
        assert_eq!(answer.room_items.len(), 1);
        assert_eq!(answer.shop.admin, None);

        // No longer an admin: the things stay kept, but nobody sees them.
        state.act("boss", Act::Admin(false), NOW).unwrap();
        let answer = state.answer("boss", NOW);
        let boss = answer.people.iter().find(|row| row.id == "boss").unwrap();
        assert_eq!(boss.admin, None);
        assert_eq!(boss.desk, None);
        assert_eq!(
            boss.look.as_ref().unwrap().keys().collect::<Vec<_>>(),
            ["hair"]
        );
        assert!(answer.room_items.is_empty());
        assert!(answer.shop.owned.is_empty());
        state.act("boss", Act::Admin(true), NOW).unwrap();
        assert_eq!(state.answer("boss", NOW).shop.owned, ["deco.nameplate"]);
    }

    #[test]
    fn a_thing_that_is_not_for_sale_comes_only_from_the_admin() {
        let mut state = State::default();
        for user in ["boss", "ada"] {
            presence(&mut state, user, "0.84.0", json!({}));
        }
        state.act("boss", Act::Admin(true), NOW).unwrap();
        let buy = |user: &str| {
            parse_buy(
                json!({ "protocol": 1, "user": user, "install": "i1", "item": "drink.raki" })
                    .to_string()
                    .as_bytes(),
            )
            .unwrap()
        };
        let listed = |state: &State, user: &str| {
            state
                .shop_for(user)
                .items
                .iter()
                .any(|item| item.id == "drink.raki")
        };
        for user in ["boss", "ada"] {
            assert_eq!(state.buy(&buy(user)), Err(Refusal::NotForSale));
            assert!(!listed(&state, user), "nothing to buy, so nothing to see");
        }
        let detail = state.admin_detail("ada", NOW, today()).unwrap();
        assert!(detail.giveable.contains(&"drink.raki".to_owned()));

        // Given to someone who is no admin and never spent a token: on their desk for everyone.
        state
            .act("ada", Act::GiveItem("drink.raki".into()), NOW)
            .unwrap();
        assert!(listed(&state, "ada"));
        assert!(!listed(&state, "boss"));
        assert_eq!(state.shop_for("ada").owned, ["drink.raki"]);
        let answer = state.answer("boss", NOW);
        let ada = answer.people.iter().find(|row| row.id == "ada").unwrap();
        assert_eq!(ada.desk.as_ref().unwrap()["drink"], "drink.raki");
        assert_eq!(
            state.buy(&buy("ada")),
            Err(Refusal::NotForSale),
            "having one does not sell another"
        );

        state
            .act(
                "ada",
                Act::TakeItem {
                    item: "drink.raki".into(),
                    refund: true,
                },
                NOW,
            )
            .unwrap();
        assert!(!listed(&state, "ada"));
        assert_eq!(state.wallet("ada").unwrap().spent, 0);
    }

    #[test]
    fn the_admin_gives_and_takes_things() {
        let mut state = State::default();
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 20_000_000, "output": 0 } }),
        );
        let buy = parse_buy(
            json!({ "protocol": 1, "user": "ada", "install": "i1", "item": "plant.cactus" })
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        state.buy(&buy).unwrap();
        let price = state.catalog().item("plant.cactus").unwrap().price;
        assert_eq!(state.wallet("ada").unwrap().spent, price);
        let done = state
            .act(
                "ada",
                Act::TakeItem {
                    item: "plant.cactus".into(),
                    refund: true,
                },
                NOW,
            )
            .unwrap();
        assert!(done.contains("iade edildi"), "{done}");
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.spent, 0);
        assert!(wallet.owned.is_empty() && wallet.equipped.is_empty());

        state
            .act("ada", Act::GiveItem("lamp.lava".into()), NOW)
            .unwrap();
        assert_eq!(state.wallet("ada").unwrap().equipped["lamp"], "lamp.lava");
        // Given again, a desk's thing is a copy, which waits for a copy slot.
        assert_eq!(
            state
                .act("ada", Act::GiveItem("lamp.lava".into()), NOW)
                .unwrap(),
            "lamp.lava verildi; artık 2 tane."
        );
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.copies["lamp.lava"], 1);
        assert_eq!(wallet.equipped.len(), 1);
        assert!(state
            .act("ada", Act::GiveItem("deco.nameplate".into()), NOW)
            .is_err());
        assert!(state
            .act("ada", Act::GiveItem("no.such".into()), NOW)
            .is_err());
        state
            .act("ada", Act::GiveItem("seating.sofa".into()), NOW)
            .unwrap();
        let detail = state.admin_detail("ada", NOW, today()).unwrap();
        assert_eq!(detail.things.len(), 1);
        assert!(!detail.things[0].placed, "a given thing waits put away");
        assert_eq!(detail.owned[0].item, "lamp.lava");
        assert_eq!(detail.owned[0].count, 2);
        assert_eq!(detail.person.owned, 3, "two lamps and the sofa");
        assert_eq!(detail.days[0].day, "2026-12-08");
        assert_eq!(detail.days[0].raw, 20_000_000);
        assert!(
            detail.giveable.contains(&"lamp.lava".to_owned()),
            "one more may be given"
        );
        assert!(!detail.giveable.contains(&"deco.nameplate".to_owned()));
        assert_eq!(detail.log.len(), 4);

        let thing = detail.things[0].id;
        state
            .act(
                "ada",
                Act::RemoveThing {
                    id: thing,
                    refund: false,
                },
                NOW,
            )
            .unwrap();
        assert!(state
            .admin_detail("ada", NOW, today())
            .unwrap()
            .things
            .is_empty());
        state.act("ada", Act::ResetWallet, NOW).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.balance(), 0);
        assert!(wallet.owned.is_empty());
        assert_eq!(
            wallet.credited["2026-12-08"], 20_000_000,
            "the days stay, so nothing counts twice"
        );
        state.act("ada", Act::Forget, NOW).unwrap();
        assert!(state.admin_detail("ada", NOW, today()).is_none());
        assert!(state.wallet("ada").is_none());
    }

    #[test]
    fn the_admin_deletes_one_computer_and_the_tokens_stay() {
        let mut state = State::default();
        let beat = |state: &mut State, install: &str, app: &str, now: u64| {
            let body = json!({
                "protocol": 1, "user": "ada", "name": "Ada", "install": install, "state": "idle",
                "app": app, "usage": { "2026-12-08": { "input": 1_000, "output": 0 } }
            });
            let presence = crate::protocol::parse_presence(body.to_string().as_bytes()).unwrap();
            state.presence(&presence, now, today());
        };
        let left = |state: &mut State| -> Vec<String> {
            let detail = state.admin_detail("ada", NOW, today()).unwrap();
            let installs = detail.person.installs.into_iter();
            installs.map(|install| install.install).collect()
        };
        let delete = |install: &str| Act::ForgetInstall(install.into());
        beat(&mut state, "old", "0.80.0", NOW - 1_000);
        beat(&mut state, "new", "0.96.0", NOW);
        assert_eq!(state.wallet("ada").unwrap().balance(), 2_000);

        let done = state.act("ada", delete("old"), NOW).unwrap();
        assert!(done.contains("old") && done.contains("0.80.0"), "{done}");
        assert_eq!(left(&mut state), ["new"]);
        assert!(state.act("ada", delete("old"), NOW).is_err(), "it is gone");

        // The last one: they are out of the room, and what they have stays theirs.
        state.act("ada", delete("new"), NOW).unwrap();
        assert!(left(&mut state).is_empty());
        assert!(state.admin_detail("ada", NOW, today()).unwrap().person.left);
        assert_eq!(state.wallet("ada").unwrap().balance(), 2_000);

        // Still in the office: back at its next presence, and nothing is credited twice.
        beat(&mut state, "new", "0.96.0", NOW + 1_000);
        assert_eq!(left(&mut state), ["new"]);
        assert_eq!(state.wallet("ada").unwrap().balance(), 2_000);

        let form = [("action", "forgetInstall"), ("install", " new ")];
        assert_eq!(Act::parse(&fields(&form)), Ok(delete("new")));
        assert!(Act::parse(&fields(&form[..1])).is_err());
    }

    #[test]
    fn the_admin_takes_a_thing_off_the_desk_whatever_its_color() {
        let mut state = State::default();
        state.set_catalog(crate::catalog::Catalog::built_in(1));
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 20_000_000, "output": 0 } }),
        );
        let body = json!({ "protocol": 1, "user": "ada", "install": "i1", "item": "mousepad.leopard.blue" });
        state
            .buy(&parse_buy(body.to_string().as_bytes()).unwrap())
            .unwrap();
        let detail = state.admin_detail("ada", NOW, today()).unwrap();
        assert_eq!(detail.owned[0].item, "mousepad.leopard");
        assert!(detail.owned[0].equipped);
        state
            .act(
                "ada",
                Act::TakeItem {
                    item: "mousepad.leopard".into(),
                    refund: true,
                },
                NOW,
            )
            .unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.spent, 0);
        assert!(wallet.owned.is_empty() && wallet.equipped.is_empty());
    }

    #[test]
    fn the_admin_gives_and_takes_every_copy_of_a_thing() {
        let mut state = State::default();
        state.set_catalog(crate::catalog::Catalog::built_in(1));
        presence(
            &mut state,
            "ada",
            "0.84.0",
            json!({ "2026-12-08": { "input": 20_000_000, "output": 0 } }),
        );
        let buy = |slot: Option<&str>, place: Option<serde_json::Value>| {
            let mut body =
                json!({ "protocol": 1, "user": "ada", "install": "i1", "item": "lamp.arm" });
            if let Some(slot) = slot {
                body["slot"] = json!(slot);
            }
            if let Some(place) = place {
                body["place"] = place;
            }
            parse_buy(body.to_string().as_bytes()).unwrap()
        };
        let price = state.catalog().item("lamp.arm").unwrap().price;
        state.buy(&buy(None, None)).unwrap();
        state
            .buy(&buy(
                Some("lamp.2"),
                Some(json!({ "x": 0.5, "z": 0, "turn": 0 })),
            ))
            .unwrap();
        state.buy(&buy(Some("lamp.3"), None)).unwrap();
        state.buy(&buy(Some("lamp"), None)).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.count_of("lamp.arm"), 4);
        assert_eq!(wallet.spent, 4 * price);
        let detail = state.admin_detail("ada", NOW, today()).unwrap();
        assert_eq!(detail.owned.len(), 1);
        assert_eq!(detail.owned[0].count, 4);
        assert!(detail.owned[0].equipped);
        assert_eq!(detail.person.owned, 4, "each copy is a thing");
        state
            .arrange(&crate::protocol::Arrange {
                user: "ada".into(),
                install: "i1".into(),
                arrangement: [("lamp", 0.1), ("lamp.2", 0.5), ("lamp.3", -0.5)]
                    .into_iter()
                    .map(|(slot, x)| {
                        (
                            slot.to_owned(),
                            crate::protocol::Place {
                                x,
                                z: 0.0,
                                turn: 0.0,
                                floor: None,
                            },
                        )
                    })
                    .collect(),
            })
            .unwrap();

        // Taken with the tokens back: every one, the price of each, off every slot; the copy slots'
        // places go with them, the lamp's own stays.
        let done = state
            .act(
                "ada",
                Act::TakeItem {
                    item: "lamp.arm".into(),
                    refund: true,
                },
                NOW,
            )
            .unwrap();
        assert_eq!(
            done,
            format!(
                "lamp.arm (4 tane) geri alındı, {} token iade edildi.",
                dotted(4 * price)
            )
        );
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.spent, 0);
        assert!(wallet.owned.is_empty() && wallet.copies.is_empty() && wallet.equipped.is_empty());
        let arrangement = state.arrangement_of("ada");
        assert_eq!(arrangement.keys().collect::<Vec<_>>(), ["lamp"]);

        // Given up to nine in all, then no more.
        for n in 1..=9 {
            let done = state
                .act("ada", Act::GiveItem("deco.duck".into()), NOW)
                .unwrap();
            if n > 1 {
                assert_eq!(done, format!("deco.duck verildi; artık {n} tane."));
            }
        }
        assert_eq!(state.wallet("ada").unwrap().copies["deco.duck"], MAX_COPIES);
        assert!(state
            .act("ada", Act::GiveItem("deco.duck".into()), NOW)
            .unwrap_err()
            .contains("9 tane"));
        let detail = state.admin_detail("ada", NOW, today()).unwrap();
        assert!(!detail.giveable.contains(&"deco.duck".to_owned()));
        assert!(detail.giveable.contains(&"deco.cat".to_owned()));
        // Taken without the tokens back, nothing returns.
        state
            .buy(
                &parse_buy(
                    json!({ "protocol": 1, "user": "ada", "install": "i1", "item": "deco.cat" })
                        .to_string()
                        .as_bytes(),
                )
                .unwrap(),
            )
            .unwrap();
        let spent = state.wallet("ada").unwrap().spent;
        let done = state
            .act(
                "ada",
                Act::TakeItem {
                    item: "deco.duck".into(),
                    refund: false,
                },
                NOW,
            )
            .unwrap();
        assert_eq!(done, "deco.duck (9 tane) geri alındı, iade yok.");
        assert_eq!(state.wallet("ada").unwrap().spent, spent);

        // Clearing the desk takes the copy slots off too; emptying the wallet forgets the copies.
        state
            .buy(
                &parse_buy(
                    json!({ "protocol": 1, "user": "ada", "install": "i1", "item": "deco.cat", "slot": "deco.5" })
                        .to_string()
                        .as_bytes(),
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(state.wallet("ada").unwrap().equipped["deco.5"], "deco.cat");
        state.act("ada", Act::ClearDesk, NOW).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert!(wallet.equipped.is_empty());
        assert_eq!(wallet.count_of("deco.cat"), 2, "still theirs");
        assert!(state.arrangement_of("ada").is_empty());
        state.act("ada", Act::ResetWallet, NOW).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert!(wallet.owned.is_empty() && wallet.copies.is_empty());
    }

    #[test]
    fn the_admin_gives_clothes_and_the_desk_and_the_figure_are_cleared_apart() {
        let mut state = State::default();
        presence(&mut state, "ada", "0.84.0", json!({}));
        state
            .act("ada", Act::GiveItem("lamp.lava".into()), NOW)
            .unwrap();
        state
            .act("ada", Act::GiveItem("top.hoodie".into()), NOW)
            .unwrap();
        // A second top is owned, and waits while the first is worn.
        state
            .act("ada", Act::GiveItem("top.suit".into()), NOW)
            .unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert_eq!(wallet.equipped["top"], "top.hoodie");
        assert!(wallet.owned.contains("top.suit"));
        assert!(state
            .act("ada", Act::GiveItem("top.hoodie".into()), NOW)
            .is_err());
        let detail = state.admin_detail("ada", NOW, today()).unwrap();
        let owned = |id: &str| detail.owned.iter().find(|owned| owned.item == id).unwrap();
        assert!(owned("top.hoodie").equipped);
        assert_eq!(owned("top.hoodie").area, Area::Wear);
        assert!(!owned("top.suit").equipped);
        assert_eq!(owned("lamp.lava").area, Area::Desk);
        assert!(!detail.giveable.contains(&"top.suit".to_owned()));
        assert!(detail.giveable.contains(&"hat.cap".to_owned()));

        // Clearing the desk leaves the clothes on; resetting the figure takes them off.
        state.act("ada", Act::ClearDesk, NOW).unwrap();
        let wallet = state.wallet("ada").unwrap();
        assert!(!wallet.equipped.contains_key("lamp"));
        assert_eq!(wallet.equipped["top"], "top.hoodie");
        let done = state.act("ada", Act::ResetLook, NOW).unwrap();
        assert_eq!(done, "Görünümü sıfırlandı, giysileri çıkarıldı.");
        assert!(state.wallet("ada").unwrap().equipped.is_empty());
        assert_eq!(state.wallet("ada").unwrap().owned.len(), 3, "still theirs");
        assert_eq!(
            state.act("ada", Act::ResetLook, NOW).unwrap(),
            "Görünümü sıfırlandı."
        );
    }

    #[test]
    fn acts_are_read_from_a_form() {
        assert_eq!(
            Act::parse(&fields(&[("action", "grant"), ("tokens", "1.500.000")])),
            Ok(Act::Grant(1_500_000))
        );
        assert_eq!(
            Act::parse(&fields(&[("action", "take"), ("tokens", " 2 000 ")])),
            Ok(Act::Take(2_000))
        );
        assert!(Act::parse(&fields(&[("action", "grant"), ("tokens", "0")])).is_err());
        assert!(Act::parse(&fields(&[("action", "grant"), ("tokens", "çok")])).is_err());
        assert!(Act::parse(&fields(&[
            ("action", "grant"),
            ("tokens", "99999999999999999")
        ]))
        .is_err());
        assert_eq!(
            Act::parse(&fields(&[("action", "voidDay"), ("day", "2026-12-08")])),
            Ok(Act::VoidDay("2026-12-08".into()))
        );
        assert!(Act::parse(&fields(&[("action", "voidDay"), ("day", "yesterday")])).is_err());
        assert_eq!(
            Act::parse(&fields(&[("action", "freeze"), ("on", "1")])),
            Ok(Act::Freeze(true))
        );
        assert_eq!(
            Act::parse(&fields(&[("action", "ban"), ("on", "0")])),
            Ok(Act::Ban(false))
        );
        assert_eq!(
            Act::parse(&fields(&[
                ("action", "takeItem"),
                ("item", "lamp.lava"),
                ("refund", "on")
            ])),
            Ok(Act::TakeItem {
                item: "lamp.lava".into(),
                refund: true
            })
        );
        assert_eq!(
            Act::parse(&fields(&[("action", "removeThing"), ("thing", "7")])),
            Ok(Act::RemoveThing {
                id: 7,
                refund: false
            })
        );
        let long = "x".repeat(MAX_NOTE_CHARS + 50);
        match Act::parse(&fields(&[("action", "note"), ("note", &long)])) {
            Ok(Act::Note(note)) => assert_eq!(note.chars().count(), MAX_NOTE_CHARS),
            other => panic!("{other:?}"),
        }
        assert!(Act::parse(&fields(&[("action", "explode")])).is_err());
    }

    #[test]
    fn the_log_keeps_only_the_newest_acts() {
        let mut state = State::default();
        presence(&mut state, "ada", "0.84.0", json!({}));
        for n in 0..MAX_LOG as u64 + 20 {
            state.act("ada", Act::Grant(1), NOW + n).unwrap();
        }
        assert_eq!(state.log.len(), MAX_LOG);
        assert_eq!(state.log.last().unwrap().at, NOW + MAX_LOG as u64 + 19);
        let read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.log.len(), MAX_LOG);
    }
}
