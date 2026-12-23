//! What the room shows besides its people (docs/desktop/OFFICE.md, "Admin"): a season's theme, a
//! visitor who comes on some days at some hours, and whether people may send each other gifts. All
//! are set on the admin's settings page and kept in `office.json` as `scene`; the theme and the
//! visitor are read against the server machine's local clock when a presence is answered.
//!
//! The rules here are pure: they take the day or the moment from their caller, so tests never wait
//! for December or a Tuesday, and `State` stays free of clock reads.

use jiff::civil::Date;
use jiff::Zoned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::state::State;

/// The most characters of the visitor's name.
pub const MAX_VISITOR_CHARS: usize = 40;
/// The most minutes between two things the visitor says.
pub const MAX_TALK_MINUTES: u16 = 240;
/// The minutes between two things the visitor says until the admin sets their own.
pub const TALK_MINUTES: u16 = 10;
/// The theme of the turn of the year, as the presence answer names it.
pub const NEW_YEAR: &str = "newyear";

/// What the room shows besides its people, set on the admin's settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Scene {
    pub theme: ThemeChoice,
    pub visitor: VisitorRule,
    /// Whether people may send each other gifts (`POST /v1/gift`). On unless the admin turned it
    /// off, so a file from before gifts reads as on.
    pub gifts: bool,
    /// Whether the music box plays (`POST /v1/music/play`). On unless the admin turned it off, so a
    /// file from before it reads as on.
    pub music: bool,
    /// Whether everyone may carry the office's things to another place, not only who bought them. On
    /// unless the admin turned it off, so a file from before it reads as on.
    pub carry: bool,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            theme: ThemeChoice::default(),
            visitor: VisitorRule::default(),
            gifts: true,
            music: true,
            carry: true,
        }
    }
}

/// Which theme the room is dressed in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// The season's own: the new year's from 15 December to 6 January, none otherwise.
    #[default]
    Auto,
    /// None, whatever the day.
    Off,
    /// The new year's, whatever the day.
    NewYear,
}

impl ThemeChoice {
    /// The choice a form or a file names; `None` for one this server does not know.
    pub fn parse(text: &str) -> Option<ThemeChoice> {
        match text {
            "auto" => Some(ThemeChoice::Auto),
            "off" => Some(ThemeChoice::Off),
            "newyear" => Some(ThemeChoice::NewYear),
            _ => None,
        }
    }

    /// The form's value and the file's word.
    pub fn code(self) -> &'static str {
        match self {
            ThemeChoice::Auto => "auto",
            ThemeChoice::Off => "off",
            ThemeChoice::NewYear => "newyear",
        }
    }

    /// The choice in the admin page's Turkish, for the log.
    fn label(self) -> &'static str {
        match self {
            ThemeChoice::Auto => "otomatik",
            ThemeChoice::Off => "kapalı",
            ThemeChoice::NewYear => "yılbaşı",
        }
    }
}

/// A theme a newer server wrote is read as the season's own, so going back to an older server never
/// stops it from starting over a file it cannot read.
impl<'de> Deserialize<'de> for ThemeChoice {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(ThemeChoice::parse(&text).unwrap_or_default())
    }
}

/// Who visits the office, on which days and at which hours of the server machine's local clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VisitorRule {
    /// The name shown over the visitor's figure; empty for no visitor.
    pub name: String,
    /// ISO weekdays, Monday 1 to Sunday 7.
    pub days: Vec<u8>,
    /// The hour the visitor comes, 0 to 23.
    pub from: u8,
    /// The hour the visitor goes, 1 to 24 (24 is midnight at the end of the day).
    pub until: u8,
    /// The visitor says something once in this many minutes, 0 to [`MAX_TALK_MINUTES`]: 0 for never,
    /// 1 at every desk they stop at (about once a minute).
    pub talk_minutes: u16,
}

impl Default for VisitorRule {
    fn default() -> Self {
        VisitorRule {
            name: "Hoca".to_owned(),
            days: vec![2, 4],
            from: 9,
            until: 18,
            talk_minutes: TALK_MINUTES,
        }
    }
}

impl Scene {
    /// The scene with what cannot be part of one left out (see [`VisitorRule::checked`]).
    pub fn checked(self) -> Scene {
        Scene {
            theme: self.theme,
            visitor: self.visitor.checked(),
            gifts: self.gifts,
            music: self.music,
            carry: self.carry,
        }
    }
}

impl VisitorRule {
    /// The rule with what cannot be one left out: a name that is not 1 to [`MAX_VISITOR_CHARS`]
    /// characters without control characters is no visitor; days are 1 to 7, each once, in order;
    /// hours outside 0 to 24, or a start not before the end, are no hours, so the visitor never comes;
    /// more than [`MAX_TALK_MINUTES`] between two things said is that many.
    pub fn checked(mut self) -> VisitorRule {
        let name = self.name.trim();
        self.name = if name_problem(name).is_none() {
            name.to_owned()
        } else {
            String::new()
        };
        self.days.retain(|day| (1..=7).contains(day));
        self.days.sort_unstable();
        self.days.dedup();
        if !has_hours(self.from, self.until) {
            self.from = 0;
            self.until = 0;
        }
        self.talk_minutes = self.talk_minutes.min(MAX_TALK_MINUTES);
        self
    }
}

/// What is wrong with a visitor's name (already trimmed), in the admin page's Turkish; `None` for a
/// name that can be one, the empty name (no visitor) included.
pub fn name_problem(name: &str) -> Option<&'static str> {
    if name.chars().count() > MAX_VISITOR_CHARS {
        Some("Ziyaretçinin adı en çok 40 karakter olabilir.")
    } else if name.chars().any(char::is_control) {
        Some("Ziyaretçinin adında kontrol karakteri olamaz.")
    } else {
        None
    }
}

/// Whether `from` to `until` are hours a visitor can come in: within 0 to 24, the start first.
pub fn has_hours(from: u8, until: u8) -> bool {
    from < until && until <= 24
}

/// The visitor as the presence answer has them, while they are in the office.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitorRow {
    pub name: String,
    /// When they came today, milliseconds since the Unix epoch.
    pub since: u64,
    /// When they go today, milliseconds since the Unix epoch.
    pub until: u64,
    /// How often they say something, as [`VisitorRule::talk_minutes`]; each app works out from it
    /// and `since` at which stops, so every computer hears the same.
    pub talk_minutes: u16,
}

/// The theme the room is dressed in on `today` (the server's local calendar): the new year's for
/// [`ThemeChoice::NewYear`], and for [`ThemeChoice::Auto`] from 15 December to 6 January, both days
/// included; none otherwise.
pub fn theme_on(choice: ThemeChoice, today: Date) -> Option<&'static str> {
    match choice {
        ThemeChoice::Off => None,
        ThemeChoice::NewYear => Some(NEW_YEAR),
        ThemeChoice::Auto => {
            let (month, day) = (today.month(), today.day());
            let season = (month == 12 && day >= 15) || (month == 1 && day <= 6);
            season.then_some(NEW_YEAR)
        }
    }
}

/// The last day of the theme that is on at `today`; `None` while none is on, or while the admin put it
/// on for good.
pub fn theme_until(choice: ThemeChoice, today: Date) -> Option<Date> {
    if choice != ThemeChoice::Auto {
        return None;
    }
    theme_on(choice, today)?;
    let year = today.year() + i16::from(today.month() == 12);
    Date::new(year, 1, 6).ok()
}

/// The visitor while `now` (the server's local clock) is in their hours of one of their days; `None`
/// otherwise, and while the rule names nobody.
pub fn visitor_on(rule: &VisitorRule, now: &Zoned) -> Option<VisitorRow> {
    if rule.name.is_empty() || !has_hours(rule.from, rule.until) {
        return None;
    }
    let weekday = u8::try_from(now.weekday().to_monday_one_offset()).ok()?;
    if !rule.days.contains(&weekday) {
        return None;
    }
    let hour = u8::try_from(now.hour()).ok()?;
    if hour < rule.from || hour >= rule.until {
        return None;
    }
    Some(VisitorRow {
        name: rule.name.clone(),
        since: at_hour(now, rule.from)?,
        until: at_hour(now, rule.until)?,
        talk_minutes: rule.talk_minutes,
    })
}

/// Today's `hour`:00 on `now`'s clock, in milliseconds since the epoch; 24 is the next midnight.
fn at_hour(now: &Zoned, hour: u8) -> Option<u64> {
    let date = now.date();
    let time = if hour >= 24 {
        date.tomorrow().ok()?.at(0, 0, 0, 0)
    } else {
        date.at(i8::try_from(hour).ok()?, 0, 0, 0)
    };
    let zoned = time.to_zoned(now.time_zone().clone()).ok()?;
    u64::try_from(zoned.timestamp().as_millisecond()).ok()
}

/// The weekday `day` (1 to 7) in the admin page's Turkish.
pub fn day_name(day: u8) -> &'static str {
    match day {
        1 => "Pazartesi",
        2 => "Salı",
        3 => "Çarşamba",
        4 => "Perşembe",
        5 => "Cuma",
        6 => "Cumartesi",
        7 => "Pazar",
        _ => "?",
    }
}

/// The visitor in the admin page's Turkish, for the log:
/// `Hoca (Salı, Perşembe 09:00–18:00, 10 dakikada bir konuşur)`.
fn describe_visitor(rule: &VisitorRule) -> String {
    if rule.name.is_empty() {
        return "yok".to_owned();
    }
    let days = if rule.days.is_empty() {
        "hiçbir gün".to_owned()
    } else {
        rule.days
            .iter()
            .map(|day| day_name(*day))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let hours = if has_hours(rule.from, rule.until) {
        format!("{:02}:00–{:02}:00", rule.from, rule.until)
    } else {
        "saat yok".to_owned()
    };
    let talk = match rule.talk_minutes {
        0 => "konuşmaz".to_owned(),
        minutes => format!("{minutes} dakikada bir konuşur"),
    };
    format!("{} ({days} {hours}, {talk})", rule.name)
}

impl State {
    /// The theme, the visitor and the switches of gifts, the music box and carrying, as the admin set them.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Puts a new theme, visitor and switches (gifts, music box, carrying) in force, with one line in the admin's
    /// log. Turned off, the music box goes quiet at once.
    pub fn set_scene(&mut self, scene: Scene, now: u64) {
        let scene = scene.checked();
        if scene == self.scene {
            return;
        }
        let what = format!(
            "Ofis ayarları değişti: tema {}, ziyaretçi {}, hediyeler {}, müzik kutusu {}, eşyaları {} taşıyabilir.",
            scene.theme.label(),
            describe_visitor(&scene.visitor),
            if scene.gifts { "açık" } else { "kapalı" },
            if scene.music { "açık" } else { "kapalı" },
            if scene.carry { "herkes" } else { "yalnızca alan" }
        );
        if !scene.music {
            self.stop_music(now);
        }
        self.scene = scene;
        self.note_act("", what, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use jiff::tz::{self, TimeZone};
    use jiff::Timestamp;

    fn ms(text: &str) -> u64 {
        u64::try_from(text.parse::<Timestamp>().unwrap().as_millisecond()).unwrap()
    }

    /// Three hours ahead of UTC, all year: a clock with no summer time to think about.
    fn local(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Zoned {
        date(year, month, day)
            .at(hour, minute, 0, 0)
            .to_zoned(TimeZone::fixed(tz::offset(3)))
            .unwrap()
    }

    #[test]
    fn the_new_year_comes_from_the_fifteenth_of_december_to_the_sixth_of_january() {
        let auto = ThemeChoice::Auto;
        assert_eq!(theme_on(auto, date(2026, 12, 14)), None);
        assert_eq!(theme_on(auto, date(2026, 12, 15)), Some("newyear"));
        assert_eq!(theme_on(auto, date(2026, 12, 31)), Some("newyear"));
        assert_eq!(theme_on(auto, date(2027, 1, 1)), Some("newyear"));
        assert_eq!(theme_on(auto, date(2027, 1, 6)), Some("newyear"));
        assert_eq!(theme_on(auto, date(2027, 1, 7)), None);
        assert_eq!(theme_on(auto, date(2027, 7, 1)), None);
        assert_eq!(theme_on(ThemeChoice::Off, date(2026, 12, 25)), None);
        assert_eq!(
            theme_on(ThemeChoice::NewYear, date(2027, 7, 1)),
            Some("newyear")
        );
    }

    #[test]
    fn a_theme_of_the_season_ends_on_the_sixth_of_january() {
        let last = |choice, year, month, day| {
            theme_until(choice, jiff::civil::date(year, month, day)).map(|date| date.to_string())
        };
        let ends = Some("2027-01-06".to_owned());
        assert_eq!(last(ThemeChoice::Auto, 2026, 12, 20), ends);
        assert_eq!(last(ThemeChoice::Auto, 2027, 1, 6), ends);
        assert_eq!(last(ThemeChoice::Auto, 2027, 1, 7), None);
        assert_eq!(last(ThemeChoice::NewYear, 2026, 12, 20), None);
        assert_eq!(last(ThemeChoice::Off, 2026, 12, 20), None);
    }

    #[test]
    fn the_visitor_comes_on_their_days_in_their_hours() {
        let rule = VisitorRule::default();
        assert_eq!(
            (rule.name.as_str(), rule.days.as_slice()),
            ("Hoca", &[2u8, 4][..])
        );
        // 15 December 2026 is a Tuesday.
        let row = visitor_on(&rule, &local(2026, 12, 15, 10, 0)).unwrap();
        assert_eq!(
            row,
            VisitorRow {
                name: "Hoca".into(),
                since: ms("2026-12-15T06:00:00Z"),
                until: ms("2026-12-15T15:00:00Z"),
                talk_minutes: 10,
            }
        );
        assert_eq!(
            serde_json::to_value(&row).unwrap(),
            serde_json::json!({ "name": "Hoca", "since": ms("2026-12-15T06:00:00Z"), "until": ms("2026-12-15T15:00:00Z"), "talkMinutes": 10 })
        );
        // The first minute of the hours counts; the hour they go does not.
        assert!(visitor_on(&rule, &local(2026, 12, 15, 9, 0)).is_some());
        assert!(visitor_on(&rule, &local(2026, 12, 15, 17, 59)).is_some());
        assert_eq!(visitor_on(&rule, &local(2026, 12, 15, 18, 0)), None);
        assert_eq!(visitor_on(&rule, &local(2026, 12, 15, 8, 59)), None);
        // A Monday, and a Thursday.
        assert_eq!(visitor_on(&rule, &local(2026, 12, 14, 10, 0)), None);
        assert!(visitor_on(&rule, &local(2026, 12, 17, 10, 0)).is_some());
        // Nobody named, nobody comes.
        let nobody = VisitorRule {
            name: String::new(),
            ..VisitorRule::default()
        };
        assert_eq!(visitor_on(&nobody, &local(2026, 12, 15, 10, 0)), None);
        // Until 24 is midnight at the end of the day; every day at every hour is always.
        let always = VisitorRule {
            name: "Ada".into(),
            days: (1..=7).collect(),
            from: 0,
            until: 24,
            talk_minutes: 0,
        };
        let row = visitor_on(&always, &local(2026, 12, 20, 23, 30)).unwrap();
        assert_eq!(row.since, ms("2026-12-19T21:00:00Z"));
        assert_eq!(row.until, ms("2026-12-20T21:00:00Z"));
        assert_eq!(row.talk_minutes, 0, "a visitor who only looks");
        // Hours that cannot be are none, not a panic.
        for (from, until) in [(18, 9), (9, 9), (9, 25), (30, 40)] {
            let odd = VisitorRule {
                from,
                until,
                ..always.clone()
            };
            assert_eq!(visitor_on(&odd, &local(2026, 12, 15, 10, 0)), None);
        }
    }

    #[test]
    fn a_rule_that_cannot_be_is_checked_into_one_that_can() {
        let checked = VisitorRule {
            name: "  Ada  ".into(),
            days: vec![4, 9, 2, 0, 4, 7],
            from: 9,
            until: 18,
            talk_minutes: 999,
        }
        .checked();
        assert_eq!(checked.name, "Ada");
        assert_eq!(checked.days, [2, 4, 7]);
        assert_eq!((checked.from, checked.until), (9, 18));
        assert_eq!(checked.talk_minutes, MAX_TALK_MINUTES);
        let too_long = VisitorRule {
            name: "x".repeat(41),
            ..VisitorRule::default()
        };
        assert_eq!(too_long.checked().name, "");
        let forty = VisitorRule {
            name: "ç".repeat(40),
            ..VisitorRule::default()
        };
        assert_eq!(forty.checked().name.chars().count(), 40);
        let control = VisitorRule {
            name: "A\u{7}da".into(),
            ..VisitorRule::default()
        };
        assert_eq!(control.checked().name, "");
        for (from, until) in [(18, 9), (9, 9), (9, 25), (25, 26)] {
            let hours = VisitorRule {
                from,
                until,
                ..VisitorRule::default()
            }
            .checked();
            assert_eq!((hours.from, hours.until), (0, 0), "{from}–{until}");
        }
        let whole_day = VisitorRule {
            from: 0,
            until: 24,
            ..VisitorRule::default()
        }
        .checked();
        assert_eq!((whole_day.from, whole_day.until), (0, 24));
    }

    #[test]
    fn a_scene_reads_its_defaults_and_a_theme_it_does_not_know_as_the_seasons() {
        let read: Scene = serde_json::from_str("{}").unwrap();
        assert_eq!(read, Scene::default());
        assert_eq!(read.theme, ThemeChoice::Auto);
        let read: Scene =
            serde_json::from_str(r#"{"theme":"spring","visitor":{"name":"Ada"}}"#).unwrap();
        assert_eq!(read.theme, ThemeChoice::Auto);
        assert_eq!(read.visitor.name, "Ada");
        assert_eq!(read.visitor.days, [2, 4], "the rest from the defaults");
        assert_eq!(read.visitor.talk_minutes, TALK_MINUTES);
        assert!(read.gifts, "a file from before gifts has them on");
        assert!(read.music, "and one from before the music box has it on");
        assert!(read.carry, "and one from before carrying lets everyone");
        let text = serde_json::to_value(Scene {
            theme: ThemeChoice::NewYear,
            visitor: VisitorRule::default(),
            gifts: false,
            music: false,
            carry: false,
        })
        .unwrap();
        assert_eq!(
            text,
            serde_json::json!({
                "theme": "newyear",
                "visitor": { "name": "Hoca", "days": [2, 4], "from": 9, "until": 18, "talkMinutes": 10 },
                "gifts": false,
                "music": false,
                "carry": false
            })
        );
        let off: Scene = serde_json::from_value(text).unwrap();
        assert!(!off.gifts);
        assert!(!off.carry);
        assert!(Scene::default().gifts, "gifts are on out of the box");
        for choice in [ThemeChoice::Auto, ThemeChoice::Off, ThemeChoice::NewYear] {
            assert_eq!(ThemeChoice::parse(choice.code()), Some(choice));
        }
        assert_eq!(ThemeChoice::parse("NewYear"), None);
    }

    #[test]
    fn setting_the_scene_writes_one_line_in_the_log() {
        let mut state = State::default();
        state.set_scene(Scene::default(), 5);
        assert!(state.log.is_empty(), "the same scene changes nothing");
        let before = state.changes();
        state.set_scene(
            Scene {
                theme: ThemeChoice::NewYear,
                visitor: VisitorRule {
                    name: " Ada ".into(),
                    days: vec![5, 1],
                    from: 8,
                    until: 24,
                    talk_minutes: 0,
                },
                gifts: true,
                music: true,
                carry: true,
            },
            7,
        );
        assert!(state.changes() > before);
        assert_eq!(state.scene().visitor.name, "Ada");
        assert_eq!(state.scene().visitor.days, [1, 5]);
        assert_eq!(state.log.len(), 1);
        assert_eq!(
            state.log[0].what,
            "Ofis ayarları değişti: tema yılbaşı, ziyaretçi Ada (Pazartesi, Cuma 08:00–24:00, konuşmaz), hediyeler açık, müzik kutusu açık, eşyaları herkes taşıyabilir."
        );
        state.set_scene(
            Scene {
                theme: ThemeChoice::Auto,
                visitor: VisitorRule::default(),
                gifts: true,
                music: true,
                carry: true,
            },
            9,
        );
        assert_eq!(
            state.log[1].what,
            "Ofis ayarları değişti: tema otomatik, ziyaretçi Hoca (Salı, Perşembe 09:00–18:00, 10 dakikada bir konuşur), hediyeler açık, müzik kutusu açık, eşyaları herkes taşıyabilir."
        );
        state.set_scene(
            Scene {
                theme: ThemeChoice::Off,
                visitor: VisitorRule {
                    name: String::new(),
                    ..VisitorRule::default()
                },
                gifts: true,
                music: true,
                carry: true,
            },
            11,
        );
        assert_eq!(
            state.log[2].what,
            "Ofis ayarları değişti: tema kapalı, ziyaretçi yok, hediyeler açık, müzik kutusu açık, eşyaları herkes taşıyabilir."
        );
        // Turning gifts off alone is a change of its own.
        state.set_scene(
            Scene {
                gifts: false,
                ..state.scene().clone()
            },
            13,
        );
        assert!(!state.scene().gifts);
        assert_eq!(
            state.log[3].what,
            "Ofis ayarları değişti: tema kapalı, ziyaretçi yok, hediyeler kapalı, müzik kutusu açık, eşyaları herkes taşıyabilir."
        );
    }
}
