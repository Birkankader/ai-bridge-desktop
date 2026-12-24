//! What people write on the office's whiteboards (docs/desktop/OFFICE.md, "The whiteboard",
//! `POST /v1/board`): short notes on a whiteboard that stands in the office, read by everyone who
//! looks at it.
//!
//! A note is one line of plain text in one of a few pens, always told with who wrote it. The rules
//! against abuse are kept here, never by the app alone: what is not text one can see is taken out
//! ([`clean`]), a note with a word of the list or of the admin's own is refused ([`foul`]), nobody
//! writes fast or much, someone the admin muted does not write at all, and a note
//! [`REPORTS_TO_HIDE`] people reported is hidden until the admin has looked at it. The one who
//! reported it no longer sees it from then on.
//!
//! A whiteboard has two faces ([`Side`]), each with notes and room of its own.
//!
//! Notes are kept in `office.json`, so they outlive a restart, and wipe themselves after
//! [`KEEP_MS`]. They belong to their whiteboard: put away they wait with it, and they go when it is
//! gone.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::protocol;
use crate::state::{Refusal, State};

/// The catalog's thing one writes on.
pub const WHITEBOARD: &str = "furniture.whiteboard";
/// The most characters of one note.
pub const MAX_TEXT_CHARS: usize = 80;
/// The most notes on one face of a whiteboard, everyone's together, and one person's on both of its
/// faces.
pub const MAX_NOTES: usize = 8;
pub const MAX_NOTES_EACH: usize = 3;
/// How long a note stays before it wipes itself.
pub const KEEP_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// One person writes at most one note within [`WRITE_GAP_MS`], and at most [`WRITE_COUNT`] within
/// [`WRITE_WINDOW_MS`].
pub const WRITE_GAP_MS: u64 = 10_000;
pub const WRITE_COUNT: usize = 10;
pub const WRITE_WINDOW_MS: u64 = 60 * 60 * 1000;
/// How many reports one person may make within [`WRITE_WINDOW_MS`].
pub const REPORT_COUNT: usize = 10;
/// How many different people report a note before nobody sees it until the admin has looked.
pub const REPORTS_TO_HIDE: usize = 2;
/// The most words of the admin's own, and the most characters of one.
pub const MAX_WORDS: usize = 300;
pub const MAX_WORD_CHARS: usize = 40;

/// The pens on the whiteboard's tray.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pen {
    #[default]
    Black,
    Blue,
    Red,
    Green,
}

impl Pen {
    fn parse(text: &str) -> Option<Pen> {
        match text {
            "black" => Some(Pen::Black),
            "blue" => Some(Pen::Blue),
            "red" => Some(Pen::Red),
            "green" => Some(Pen::Green),
            _ => None,
        }
    }
}

/// The face of a whiteboard a note is on. A note from before both could be written on is on the front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Front,
    Back,
}

impl Side {
    fn parse(text: &str) -> Option<Side> {
        match text {
            "front" => Some(Side::Front),
            "back" => Some(Side::Back),
            _ => None,
        }
    }

    fn is_front(&self) -> bool {
        *self == Side::Front
    }
}

/// What the admin set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rules {
    /// Whether anyone may write on a whiteboard. Off, no note is told to anyone.
    pub on: bool,
    /// Words that refuse a note beside the ones of this file; one that ends in `*` stands for every
    /// word that begins so.
    pub words: Vec<String>,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            on: true,
            words: Vec::new(),
        }
    }
}

impl Rules {
    /// The rules with the words trimmed, each once, and none that would refuse everything.
    pub fn checked(self) -> Rules {
        let mut words: Vec<String> = Vec::new();
        for word in self.words {
            let word: String = word.trim().chars().take(MAX_WORD_CHARS).collect();
            let letters = folded(word.trim_end_matches('*'));
            if letters.trim().chars().count() >= 2 && !words.contains(&word) {
                words.push(word);
            }
        }
        words.truncate(MAX_WORDS);
        Rules { on: self.on, words }
    }
}

/// One note on a whiteboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// Its own id, given when it was written and never given again.
    pub id: u64,
    /// The office's thing it is on, a whiteboard, and which of its faces.
    pub board: u64,
    #[serde(default, skip_serializing_if = "Side::is_front")]
    pub side: Side,
    /// Who wrote it, the person id the room uses.
    pub by: String,
    pub text: String,
    #[serde(default)]
    pub pen: Pen,
    /// When it was written, in milliseconds on the server's clock.
    pub at: u64,
    /// Who reported it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub reports: BTreeSet<String>,
    /// The admin looked at the reports and let it stay, so they hide it no longer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

impl Note {
    /// Whether nobody sees it until the admin has looked at it.
    pub fn hidden(&self) -> bool {
        !self.kept && self.reports.len() >= REPORTS_TO_HIDE
    }
}

/// Everything about the whiteboards. What the limits count is in memory only.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Boards {
    pub rules: Rules,
    pub notes: Vec<Note>,
    /// The id the next note gets.
    next: u64,
    #[serde(skip)]
    writes: BTreeMap<String, Vec<u64>>,
    #[serde(skip)]
    reports: BTreeMap<String, Vec<u64>>,
}

impl Boards {
    /// What a file holds, with what cannot be left out.
    pub fn checked(mut self) -> Boards {
        self.rules = self.rules.checked();
        self.notes.sort_by_key(|note| note.id);
        self.notes.dedup_by_key(|note| note.id);
        self.next = self
            .notes
            .last()
            .map_or(1, |note| note.id.saturating_add(1))
            .max(self.next);
        self
    }

    /// The times within `window` before `now` kept in `times` for `user`, older ones forgotten.
    fn recent(times: &mut BTreeMap<String, Vec<u64>>, user: &str, now: u64) -> Vec<u64> {
        let Some(kept) = times.get_mut(user) else {
            return Vec::new();
        };
        kept.retain(|at| now.saturating_sub(*at) < WRITE_WINDOW_MS);
        let kept = kept.clone();
        if kept.is_empty() {
            times.remove(user);
        }
        kept
    }
}

/// A note as the app is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteView {
    pub id: u64,
    pub board: u64,
    pub by: String,
    /// The name of who wrote it, also of someone who is not in the office now.
    pub name: String,
    pub text: String,
    pub pen: Pen,
    pub at: u64,
    /// Whether the caller may wipe it off.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub erasable: bool,
}

/// The whiteboards as one person sees them. Its presence says this server keeps notes and the admin
/// lets people write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardView {
    pub max_chars: usize,
    /// How many notes one face of a whiteboard holds, and one person may have on both of its faces.
    pub max_notes: usize,
    pub max_each: usize,
    /// How long a note stays, in days.
    pub days: u64,
    /// The notes on the fronts.
    pub notes: Vec<NoteView>,
    /// The ones on the backs, a list of their own: an app from before them would draw them on the
    /// front, and one that knows them reads from it that this server keeps them.
    pub back: Vec<NoteView>,
}

/// A note as the admin sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteAdmin {
    pub note: Note,
    pub name: String,
    /// Who reported it, by name.
    pub reporters: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardAction {
    Write {
        board: u64,
        side: Side,
        text: String,
        pen: Pen,
    },
    Erase {
        id: u64,
    },
    Report {
        id: u64,
    },
}

impl BoardAction {
    /// Its name in a request, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            BoardAction::Write { .. } => "write",
            BoardAction::Erase { .. } => "erase",
            BoardAction::Report { .. } => "report",
        }
    }
}

/// `POST /v1/board`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseBoard {
    pub user: String,
    pub install: String,
    pub action: BoardAction,
}

/// Reads and checks the body of `POST /v1/board`. Only the fields the action uses are read. The error
/// is the reason for the 400 answer.
pub fn parse_board(body: &[u8]) -> Result<UseBoard, String> {
    let map = protocol::object(body)?;
    let user = protocol::user(map.get("user"))?;
    let install = protocol::install(map.get("install"))?;
    let action = match map.get("action").and_then(Value::as_str) {
        Some("write") => BoardAction::Write {
            board: id(&map, "board")?,
            side: match map.get("side") {
                None | Some(Value::Null) => Side::default(),
                Some(side) => side
                    .as_str()
                    .and_then(Side::parse)
                    .ok_or("side: must be front or back")?,
            },
            text: clean(
                map.get("text")
                    .and_then(Value::as_str)
                    .ok_or("text: must be a string")?,
            )?,
            pen: match map.get("pen") {
                None | Some(Value::Null) => Pen::default(),
                Some(pen) => pen
                    .as_str()
                    .and_then(Pen::parse)
                    .ok_or("pen: must be black, blue, red or green")?,
            },
        },
        Some("erase") => BoardAction::Erase {
            id: id(&map, "id")?,
        },
        Some("report") => BoardAction::Report {
            id: id(&map, "id")?,
        },
        _ => return Err("action: must be write, erase or report".to_string()),
    };
    Ok(UseBoard {
        user,
        install,
        action,
    })
}

fn id(map: &Map<String, Value>, field: &str) -> Result<u64, String> {
    map.get(field)
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| format!("{field}: must be a positive integer"))
}

/// A mark drawn over the letter before it.
fn combining(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{0483}'..='\u{0489}' | '\u{0591}'..='\u{05BD}'
        | '\u{064B}'..='\u{065F}' | '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}'
        | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}'
        | '\u{FE20}'..='\u{FE2F}')
}

/// A character nobody sees, or that turns the text around it about: zero-width and bidirectional
/// marks, tags, soft hyphens, and the private use areas.
fn unseen(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}'
        | '\u{E000}'..='\u{F8FF}' | '\u{E0000}'..='\u{E0FFF}' | '\u{F0000}'..='\u{10FFFF}')
}

/// The text of a note as it is written on the whiteboard: one line, every stretch of white space one
/// space, without control and unseen characters, and with at most two marks over one letter, so no
/// note grows over its neighbours. The error is the reason for the 400 answer.
pub fn clean(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut marks = 0;
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            marks = 2;
            continue;
        }
        if unseen(c) {
            continue;
        }
        if combining(c) {
            marks += 1;
            if out.is_empty() || marks > 2 {
                continue;
            }
        } else {
            marks = 0;
        }
        out.push(c);
    }
    let out = out.trim_end().to_owned();
    let count = out.chars().count();
    if count == 0 || count > MAX_TEXT_CHARS {
        return Err(format!("text: must be 1 to {MAX_TEXT_CHARS} characters"));
    }
    Ok(out)
}

/// Words that refuse a note, as [`folded`] writes them: every word that begins so.
const FOUL_STEMS: &[&str] = &[
    // Turkish. Left out are the ones that without Turkish letters are ordinary words too, such as
    // the many of "sık" and "sıkmak".
    "orospu",
    "siktir",
    "sikey",
    "siker",
    "sikime",
    "sikimd",
    "amcik",
    "aminak",
    "yarrak",
    "yarram",
    "gotveren",
    "gotlek",
    "kahpe",
    "kaltak",
    "pezeven",
    "ibne",
    "gavat",
    "kancik",
    "yavsak",
    "serefsiz",
    "gerizekal",
    "tassak",
    "dalyarak",
    "surtuk",
    "fahise",
    // English.
    "fuck",
    "motherfuck",
    "bitch",
    "cunt",
    "nigger",
    "nigga",
    "faggot",
    "whore",
    "slut",
    "asshole",
    "bullshit",
    "shitt",
    "dickhead",
    "cocksuck",
    "wank",
    "porn",
    "rapist",
    "blowjob",
];

/// The same, but for these words alone.
const FOUL_WORDS: &[&str] = &[
    "amk", "amq", "aq", "shit", "pussy", "cock", "fag", "kike", "milf", "stfu", "retard",
    "retards", "retarded",
];

/// Turkish words that only their own letters tell from ordinary ones ("got", "pic", "sikis"), so they
/// are looked for as they were written, in small letters.
const FOUL_AS_WRITTEN: &[&str] = &[
    "göt",
    "götü",
    "götün",
    "götüne",
    "götünü",
    "götüm",
    "götüme",
    "götümü",
    "götte",
    "götler",
    "oç",
    "piç",
    "piçi",
    "piçin",
    "piçler",
    "piçlik",
    "puşt",
    "puştlar",
    "puştluk",
    "sikiş",
    "sikişme",
    "sikik",
    "siktiğim",
    "siktiğimin",
    "siktiğin",
    "siktiğiminin",
];

/// Phrases of [`folded`] text; the last word may go on.
const FOUL_PHRASES: &[&str] = &[
    "amina koy",
    "amina kodum",
    "amina kodug",
    "geri zekal",
    "ananin ami",
    "anani sik",
];

/// The words of a text, one space between them, in small letters without Turkish or other marks and
/// with the digits and signs people write for letters turned back into them ("b1tch", "$iktir"). A word
/// of digits alone stays.
fn folded(text: &str) -> String {
    words(text, |c| {
        let c = match c {
            'ı' | 'î' | 'í' | 'ì' | 'ï' | 'İ' | '!' | '|' => 'i',
            'ş' | '$' | 'š' => 's',
            'ç' | 'ć' | 'č' => 'c',
            'ğ' => 'g',
            'ö' | 'ô' | 'ó' | 'ò' | 'õ' => 'o',
            'ü' | 'û' | 'ú' | 'ù' => 'u',
            'â' | 'á' | 'à' | 'ä' | 'ã' | 'å' | '@' => 'a',
            'ê' | 'é' | 'è' | 'ë' | '€' => 'e',
            other => other,
        };
        Some(c)
    })
    .split(' ')
    .map(|word| {
        if word.chars().all(|c| c.is_ascii_digit()) {
            return word.to_owned();
        }
        word.chars()
            .map(|c| match c {
                '0' => 'o',
                '1' => 'i',
                '3' => 'e',
                '4' => 'a',
                '5' => 's',
                '7' => 't',
                other => other,
            })
            .collect()
    })
    .collect::<Vec<String>>()
    .join(" ")
}

/// The words of a text in small letters, one space between them, each letter through `letter`. A sign
/// between letters parts words, as a space does, unless `letter` makes a letter of it; one at a word's
/// end, and any but `$` at its beginning, stays a sign, so "tamam!" is "tamam".
fn words(text: &str, letter: impl Fn(char) -> Option<char>) -> String {
    let small: Vec<char> = text
        .chars()
        .filter(|c| !combining(*c))
        .flat_map(|c| match c {
            // Turkish small letters, where Unicode's own would leave a dot over the i.
            'I' => 'ı'.to_lowercase(),
            'İ' => 'i'.to_lowercase(),
            other => other.to_lowercase(),
        })
        .collect();
    let mut out = String::new();
    for (at, &c) in small.iter().enumerate() {
        let beside = |at: Option<usize>| {
            at.and_then(|at| small.get(at))
                .is_some_and(|next| next.is_alphanumeric())
        };
        let stands = c.is_alphanumeric()
            || (beside(Some(at + 1)) && (c == '$' || beside(at.checked_sub(1))));
        let mapped = letter(c).filter(|m| m.is_alphanumeric() && stands);
        match mapped {
            Some(c) => out.push(c),
            None if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            None => {}
        }
    }
    out.trim_end().to_owned()
}

/// `word` with every letter written three times or more in a row written `keep` times.
fn shortened(word: &str, keep: usize) -> String {
    let mut out = String::new();
    let letters: Vec<char> = word.chars().collect();
    let mut at = 0;
    while at < letters.len() {
        let run = letters[at..]
            .iter()
            .take_while(|c| **c == letters[at])
            .count();
        let times = if run >= 3 { keep } else { run };
        out.extend(std::iter::repeat_n(letters[at], times));
        at += run;
    }
    out
}

/// Whether a text holds a word that does not go on the office's whiteboard: one of the lists above or
/// of the admin's `own`. Whole words are compared, from their beginning, so "klasik" and "eksiktir"
/// stay; letters set apart ("s i k t i r"), stretched ("fuuuck") and written with signs count as the
/// word they make.
pub fn foul(text: &str, own: &[String]) -> bool {
    let folded_text = folded(text);
    let mut found: Vec<String> = Vec::new();
    let mut apart = String::new();
    for word in folded_text.split(' ') {
        if word.chars().count() == 1 {
            apart.push_str(word);
            continue;
        }
        if apart.chars().count() > 2 {
            found.push(std::mem::take(&mut apart));
        }
        apart.clear();
        found.push(word.to_owned());
    }
    if apart.chars().count() > 2 {
        found.push(apart);
    }
    let own: Vec<(String, bool)> = own
        .iter()
        .map(|word| (folded(word.trim_end_matches('*')), word.ends_with('*')))
        .filter(|(word, _)| !word.is_empty())
        .collect();
    let bad = |word: &str| {
        FOUL_STEMS.iter().any(|stem| word.starts_with(stem))
            || FOUL_WORDS.contains(&word)
            || own
                .iter()
                .any(|(own, begins)| word == own || (*begins && word.starts_with(own.as_str())))
    };
    if found
        .iter()
        .any(|word| bad(word) || bad(&shortened(word, 1)) || bad(&shortened(word, 2)))
    {
        return true;
    }
    let spaced = format!(" {folded_text} ");
    if FOUL_PHRASES
        .iter()
        .any(|phrase| spaced.contains(&format!(" {phrase}")))
        || own
            .iter()
            .any(|(own, _)| own.contains(' ') && spaced.contains(&format!(" {own}")))
    {
        return true;
    }
    words(text, Some)
        .split(' ')
        .any(|word| FOUL_AS_WRITTEN.contains(&word))
}

/// The reason a request about the whiteboard was refused, in English: the shop's, but for the ones
/// that mean something else here.
pub fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::TooFast => "one note in 10 seconds and 10 in an hour; wait a little",
        Refusal::NotYours => {
            "only who wrote it, the whiteboard's buyer or an admin wipes a note off"
        }
        Refusal::Muted => "the office's admin has turned your writing off",
        other => other.reason(),
    }
}

impl State {
    /// The whiteboards as `caller` sees them: the notes on the ones that stand in the office, oldest
    /// first, without the hidden ones, the ones the caller reported and those of people the admin shut
    /// out. `None` while the admin turned writing off.
    pub fn board_for(&self, caller: &str, now: u64) -> Option<BoardView> {
        if !self.boards.rules.on {
            return None;
        }
        let on = |side: Side| {
            self.boards
                .notes
                .iter()
                .filter(|note| note.side == side && now.saturating_sub(note.at) < KEEP_MS)
                .filter(|note| !note.hidden() && !note.reports.contains(caller))
                .filter(|note| !self.is_banned(&note.by) && self.whiteboard(note.board).is_some())
                .map(|note| NoteView {
                    id: note.id,
                    board: note.board,
                    by: note.by.clone(),
                    name: self.name_on_board(&note.by),
                    text: note.text.clone(),
                    pen: note.pen,
                    at: note.at,
                    erasable: self.may_erase(note, caller),
                })
                .collect()
        };
        Some(BoardView {
            max_chars: MAX_TEXT_CHARS,
            max_notes: MAX_NOTES,
            max_each: MAX_NOTES_EACH,
            days: KEEP_MS / (24 * 60 * 60 * 1000),
            notes: on(Side::Front),
            back: on(Side::Back),
        })
    }

    fn name_on_board(&self, id: &str) -> String {
        self.people
            .get(id)
            .map_or_else(|| id.to_owned(), |person| person.name.clone())
    }

    /// The buyer of a whiteboard that stands in the office.
    fn whiteboard(&self, id: u64) -> Option<&str> {
        self.room_items
            .iter()
            .find(|thing| thing.id == id && thing.item == WHITEBOARD && thing.place.is_some())
            .map(|thing| thing.owner.as_str())
    }

    /// Who wrote a note wipes it off, and who bought the whiteboard, and an admin.
    fn may_erase(&self, note: &Note, user: &str) -> bool {
        note.by == user || self.whiteboard(note.board) == Some(user) || self.is_admin(user)
    }

    /// Forgets the notes whose time is over and the ones of a whiteboard that is no longer the
    /// office's.
    fn prune_notes(&mut self, now: u64) {
        let before = self.boards.notes.len();
        let things = &self.room_items;
        self.boards.notes.retain(|note| {
            now.saturating_sub(note.at) < KEEP_MS && things.iter().any(|t| t.id == note.board)
        });
        if self.boards.notes.len() != before {
            self.changes += 1;
        }
    }

    /// Writes, wipes off or reports a note.
    ///
    /// The checks, in their order: `unknownInstall`, `banned`, `boardOff`; to write also `muted`,
    /// `noBoard`, `tooFast` past the limits above, `badWords` ([`foul`], or the words of a note that
    /// is hidden), `tooManyNotes`, `boardFull`; to wipe off `unknownNote`, `notYours`; to report
    /// `unknownNote`, `tooFast`. A refused request counts against no limit.
    pub fn use_board(&mut self, asked: &UseBoard, now: u64) -> Result<(), Refusal> {
        if !self.knows(&asked.user, &asked.install) {
            return Err(Refusal::UnknownInstall);
        }
        let user = asked.user.as_str();
        if self.is_banned(user) {
            return Err(Refusal::Banned);
        }
        if !self.boards.rules.on {
            return Err(Refusal::BoardOff);
        }
        self.prune_notes(now);
        match &asked.action {
            BoardAction::Write {
                board,
                side,
                text,
                pen,
            } => self.write_note(user, (*board, *side), text, *pen, now),
            BoardAction::Erase { id } => {
                let note = self.note(*id)?;
                if !self.may_erase(note, user) {
                    return Err(Refusal::NotYours);
                }
                let (by, text) = (note.by.clone(), note.text.clone());
                if by != user && self.is_admin(user) {
                    self.note_act(
                        &by,
                        format!("Tahtadaki notu ofiste silindi: “{text}”."),
                        now,
                    );
                }
                self.boards.notes.retain(|note| note.id != *id);
                self.changes += 1;
                Ok(())
            }
            BoardAction::Report { id } => {
                let note = self.note(*id)?;
                // One's own is wiped off, not reported, and one report a person is enough.
                if note.by == user || note.reports.contains(user) {
                    return Ok(());
                }
                if Boards::recent(&mut self.boards.reports, user, now).len() >= REPORT_COUNT {
                    return Err(Refusal::TooFast);
                }
                self.boards
                    .reports
                    .entry(user.to_owned())
                    .or_default()
                    .push(now);
                if let Some(note) = self.boards.notes.iter_mut().find(|note| note.id == *id) {
                    note.reports.insert(user.to_owned());
                }
                self.changes += 1;
                Ok(())
            }
        }
    }

    fn note(&self, id: u64) -> Result<&Note, Refusal> {
        self.boards
            .notes
            .iter()
            .find(|note| note.id == id)
            .ok_or(Refusal::UnknownNote)
    }

    fn write_note(
        &mut self,
        user: &str,
        (board, side): (u64, Side),
        text: &str,
        pen: Pen,
        now: u64,
    ) -> Result<(), Refusal> {
        if self.is_muted(user) {
            return Err(Refusal::Muted);
        }
        if self.whiteboard(board).is_none() {
            return Err(Refusal::NoBoard);
        }
        let recent = Boards::recent(&mut self.boards.writes, user, now);
        let last = recent.last().copied();
        if recent.len() >= WRITE_COUNT
            || last.is_some_and(|at| now.saturating_sub(at) < WRITE_GAP_MS)
        {
            return Err(Refusal::TooFast);
        }
        let same = folded(text);
        let again = self
            .boards
            .notes
            .iter()
            .any(|note| note.hidden() && !same.is_empty() && folded(&note.text) == same);
        if again || foul(text, &self.boards.rules.words) {
            return Err(Refusal::BadWords);
        }
        let on_it = || self.boards.notes.iter().filter(|note| note.board == board);
        if on_it().filter(|note| note.by == user).count() >= MAX_NOTES_EACH {
            return Err(Refusal::TooManyNotes);
        }
        // Each face has room of its own, and a note nobody sees takes no place of those everyone does.
        let on_face = on_it().filter(|note| note.side == side && !note.hidden());
        if on_face.count() >= MAX_NOTES {
            return Err(Refusal::BoardFull);
        }
        let id = self.boards.next.max(1);
        self.boards.next = id.saturating_add(1);
        self.boards.notes.push(Note {
            id,
            board,
            side,
            by: user.to_owned(),
            text: text.to_owned(),
            pen,
            at: now,
            reports: BTreeSet::new(),
            kept: false,
        });
        self.boards
            .writes
            .entry(user.to_owned())
            .or_default()
            .push(now);
        self.changes += 1;
        Ok(())
    }

    /// Every note for the admin, the ones people reported first, then the newest first.
    pub fn board_admin(&mut self, now: u64) -> (Rules, Vec<NoteAdmin>) {
        self.prune_notes(now);
        let mut notes: Vec<NoteAdmin> = self
            .boards
            .notes
            .iter()
            .map(|note| NoteAdmin {
                name: self.name_on_board(&note.by),
                reporters: note
                    .reports
                    .iter()
                    .map(|id| self.name_on_board(id))
                    .collect(),
                note: note.clone(),
            })
            .collect();
        notes.sort_by_key(|row| {
            let waiting = !row.note.kept && !row.note.reports.is_empty();
            (!waiting, std::cmp::Reverse(row.note.id))
        });
        (self.boards.rules.clone(), notes)
    }

    /// Puts the admin's rules in force, with one line in their log.
    pub fn set_board_rules(&mut self, rules: Rules, now: u64) {
        let rules = rules.checked();
        if rules == self.boards.rules {
            return;
        }
        let what = format!(
            "Beyaz tahta: yazmak {}, {} yasaklı kelime eklendi.",
            if rules.on { "açık" } else { "kapalı" },
            rules.words.len()
        );
        self.boards.rules = rules;
        self.note_act("", what, now);
    }

    /// The admin wipes one note off. False when it is not there any more.
    pub fn remove_note(&mut self, id: u64, now: u64) -> bool {
        let Some(at) = self.boards.notes.iter().position(|note| note.id == id) else {
            return false;
        };
        let note = self.boards.notes.remove(at);
        self.note_act(
            &note.by,
            format!("Tahtadaki notu silindi: “{}”.", note.text),
            now,
        );
        true
    }

    /// The admin lets a reported note stay: it is seen again, and further reports hide it no more. False
    /// when it is not there any more.
    pub fn keep_note(&mut self, id: u64, now: u64) -> bool {
        let Some(note) = self.boards.notes.iter_mut().find(|note| note.id == id) else {
            return false;
        };
        note.kept = true;
        note.reports.clear();
        let (by, text) = (note.by.clone(), note.text.clone());
        self.note_act(&by, format!("Tahtadaki notu bırakıldı: “{text}”."), now);
        true
    }

    /// The admin wipes every whiteboard clean. Answers how many notes went.
    pub fn wipe_boards(&mut self, now: u64) -> usize {
        let wiped = self.boards.notes.len();
        self.boards.notes.clear();
        if wiped > 0 {
            self.note_act("", format!("Beyaz tahta silindi: {wiped} not."), now);
        }
        wiped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::moderation::Standing;
    use crate::protocol::{parse_presence, Place};
    use crate::state::RoomItem;
    use jiff::civil::Date;
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;
    const BOARD: u64 = 7;

    /// `a`, `b`, `c` and `d` in the room at `T0`, and a whiteboard `a` bought.
    fn office() -> State {
        let mut state = State::default();
        for user in ["a", "b", "c", "d"] {
            let body = json!({
                "protocol": 1, "user": user, "name": user.to_uppercase(), "install": "i1",
                "state": "idle", "app": "0.95.0", "usage": {},
            });
            let presence = parse_presence(body.to_string().as_bytes()).unwrap();
            state.presence(&presence, T0, Date::new(2026, 12, 20).unwrap());
        }
        state.room_items.push(RoomItem {
            id: BOARD,
            item: WHITEBOARD.to_owned(),
            owner: "a".to_owned(),
            place: Some(spot()),
            off: false,
        });
        state
    }

    fn spot() -> Place {
        let body = json!({
            "protocol": 1, "user": "a", "install": "i1", "id": BOARD,
            "place": { "x": 1.0, "z": 1.0, "turn": 0.0 },
        });
        crate::protocol::parse_room_place(body.to_string().as_bytes())
            .unwrap()
            .place
            .unwrap()
    }

    fn by(user: &str, action: BoardAction) -> UseBoard {
        UseBoard {
            user: user.into(),
            install: "i1".into(),
            action,
        }
    }

    fn write(state: &mut State, user: &str, text: &str, now: u64) -> Result<(), Refusal> {
        write_on(state, Side::Front, user, text, now)
    }

    fn write_on(
        state: &mut State,
        side: Side,
        user: &str,
        text: &str,
        now: u64,
    ) -> Result<(), Refusal> {
        let action = BoardAction::Write {
            board: BOARD,
            side,
            text: text.to_owned(),
            pen: Pen::Blue,
        };
        state.use_board(&by(user, action), now)
    }

    fn texts(state: &State, caller: &str, now: u64) -> Vec<String> {
        let view = state.board_for(caller, now).unwrap();
        view.notes.into_iter().map(|note| note.text).collect()
    }

    #[test]
    fn the_whiteboard_is_sold() {
        assert!(Catalog::built_in(100).item(WHITEBOARD).is_some());
    }

    #[test]
    fn a_note_is_told_to_everyone_with_who_wrote_it() {
        let mut state = office();
        write(&mut state, "b", "Cuma pizza var", T0).unwrap();
        let seen = state.board_for("c", T0 + 1).unwrap();
        assert_eq!(seen.notes.len(), 1);
        assert_eq!(seen.notes[0].name, "B");
        assert_eq!(seen.notes[0].board, BOARD);
        assert!(!seen.notes[0].erasable, "someone else's");
        assert!(state.board_for("b", T0).unwrap().notes[0].erasable);
        assert!(
            state.board_for("a", T0).unwrap().notes[0].erasable,
            "on one's own whiteboard"
        );
        // It is saved, and wipes itself after a week.
        let read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(texts(&read, "c", T0 + 1), ["Cuma pizza var"]);
        assert!(texts(&read, "c", T0 + KEEP_MS).is_empty());
        // Put away, the whiteboard takes its notes along; gone, they are too.
        state.room_items[0].place = None;
        assert!(texts(&state, "c", T0).is_empty());
        assert_eq!(write(&mut state, "c", "merhaba", T0), Err(Refusal::NoBoard));
        state.room_items.clear();
        assert_eq!(state.board_admin(T0).1.len(), 0);
    }

    #[test]
    fn each_face_has_notes_and_room_of_its_own() {
        let mut state = office();
        for (at, user) in ["a", "a", "a", "b", "b", "b", "c", "c"]
            .into_iter()
            .enumerate()
        {
            write(&mut state, user, "ön", T0 + at as u64 * WRITE_GAP_MS).unwrap();
        }
        let later = T0 + 10 * WRITE_GAP_MS;
        assert_eq!(write(&mut state, "d", "ön", later), Err(Refusal::BoardFull));
        write_on(&mut state, Side::Back, "d", "arka", later).unwrap();
        // What one person may have counts on both faces together.
        assert_eq!(
            write_on(&mut state, Side::Back, "a", "arka", later),
            Err(Refusal::TooManyNotes)
        );
        // Saved and read again, a note is still on its face, and the front's list holds only the
        // front's, as an app from before the back reads it.
        let read = State::from_file(&state.to_file()).unwrap();
        let seen = read.board_for("c", later).unwrap();
        assert_eq!(seen.notes.len(), 8);
        assert!(seen.notes.iter().all(|note| note.text == "ön"));
        assert_eq!(seen.back.len(), 1);
        assert_eq!(seen.back[0].text, "arka");
        let told = serde_json::to_value(&seen).unwrap();
        assert_eq!(told["back"][0]["board"], BOARD);
        // A note of a file from before both faces is on the front.
        let old: Note = serde_json::from_value(json!({
            "id": 1, "board": BOARD, "by": "b", "text": "eski", "at": T0,
        }))
        .unwrap();
        assert_eq!(old.side, Side::Front);
    }

    #[test]
    fn nobody_writes_fast_or_much() {
        let mut state = office();
        write(&mut state, "b", "bir", T0).unwrap();
        assert_eq!(
            write(&mut state, "b", "iki", T0 + 9_999),
            Err(Refusal::TooFast)
        );
        write(&mut state, "b", "iki", T0 + 10_000).unwrap();
        write(&mut state, "b", "üç", T0 + 20_000).unwrap();
        assert_eq!(
            write(&mut state, "b", "dört", T0 + 30_000),
            Err(Refusal::TooManyNotes)
        );
        for (at, user) in ["a", "a", "a", "c", "c"].into_iter().enumerate() {
            write(&mut state, user, "not", T0 + (at as u64 + 1) * 10_000).unwrap();
        }
        assert_eq!(
            write(&mut state, "d", "yer?", T0 + 90_000),
            Err(Refusal::BoardFull)
        );
        // Wiping one off and writing again goes on for ten an hour, no more.
        let mut now = T0 + 100_000;
        for _ in 0..(WRITE_COUNT - 3) {
            let own = state.board_for("b", now).unwrap();
            let id = own.notes.iter().find(|n| n.by == "b").unwrap().id;
            state
                .use_board(&by("b", BoardAction::Erase { id }), now)
                .unwrap();
            write(&mut state, "b", "yine", now).unwrap();
            now += WRITE_GAP_MS;
        }
        let id = state
            .board_for("b", now)
            .unwrap()
            .notes
            .iter()
            .find(|n| n.by == "b")
            .unwrap()
            .id;
        state
            .use_board(&by("b", BoardAction::Erase { id }), now)
            .unwrap();
        assert_eq!(write(&mut state, "b", "yine", now), Err(Refusal::TooFast));
        write(&mut state, "b", "yine", T0 + 2 * WRITE_WINDOW_MS).unwrap();
    }

    #[test]
    fn only_some_wipe_a_note_off() {
        let mut state = office();
        write(&mut state, "b", "bir", T0).unwrap();
        let id = state.board_for("b", T0).unwrap().notes[0].id;
        let erase = BoardAction::Erase { id };
        assert_eq!(
            state.use_board(&by("c", erase.clone()), T0),
            Err(Refusal::NotYours)
        );
        state.admins.insert("d".to_owned());
        state.use_board(&by("d", erase.clone()), T0).unwrap();
        assert_eq!(
            state.use_board(&by("b", erase), T0),
            Err(Refusal::UnknownNote)
        );
        assert!(
            state.log.last().unwrap().what.contains("bir"),
            "the admin's log says so"
        );
    }

    #[test]
    fn a_reported_note_is_hidden_until_the_admin_looked() {
        let mut state = office();
        write(&mut state, "b", "kaba söz", T0).unwrap();
        let id = state.board_for("b", T0).unwrap().notes[0].id;
        let report = BoardAction::Report { id };
        // One's own is no report, and twice from one person is one.
        state.use_board(&by("b", report.clone()), T0).unwrap();
        state.use_board(&by("c", report.clone()), T0).unwrap();
        state.use_board(&by("c", report.clone()), T0).unwrap();
        assert!(
            texts(&state, "c", T0).is_empty(),
            "who reported it sees it no more"
        );
        assert_eq!(texts(&state, "a", T0).len(), 1);
        state.use_board(&by("d", report.clone()), T0).unwrap();
        assert!(texts(&state, "a", T0).is_empty());
        assert!(texts(&state, "b", T0).is_empty());
        // The same words do not come back meanwhile, written another way either.
        assert_eq!(
            write(&mut state, "b", "KABA  söz!", T0 + 20_000),
            Err(Refusal::BadWords)
        );
        let (_, rows) = state.board_admin(T0);
        assert_eq!(rows[0].reporters, ["C", "D"]);
        assert!(state.keep_note(id, T0));
        assert_eq!(texts(&state, "c", T0).len(), 1);
        for user in ["a", "c", "d"] {
            state.use_board(&by(user, report.clone()), T0).unwrap();
        }
        assert_eq!(rows.len(), 1);
        assert!(!state.boards.notes[0].hidden(), "the admin let it stay");
        assert!(state.remove_note(id, T0));
        assert!(!state.remove_note(id, T0));
    }

    #[test]
    fn someone_muted_or_shut_out_does_not_write() {
        let mut state = office();
        write(&mut state, "b", "bir", T0).unwrap();
        let standing = |muted, banned| Standing {
            muted,
            banned,
            ..Standing::default()
        };
        state.standings.insert("b".into(), standing(true, false));
        assert_eq!(
            write(&mut state, "b", "iki", T0 + 20_000),
            Err(Refusal::Muted)
        );
        assert_eq!(texts(&state, "a", T0).len(), 1);
        state.standings.insert("b".into(), standing(false, true));
        assert_eq!(
            write(&mut state, "b", "iki", T0 + 20_000),
            Err(Refusal::Banned)
        );
        assert!(
            texts(&state, "a", T0).is_empty(),
            "their notes go with them"
        );
        // Off, there is nothing to tell and nothing to write.
        state.set_board_rules(
            Rules {
                on: false,
                words: vec![" zam* ".into(), "zam*".into(), "*".into(), "a".into()],
            },
            T0,
        );
        assert_eq!(state.boards.rules.words, ["zam*"]);
        assert_eq!(state.board_for("a", T0), None);
        assert_eq!(write(&mut state, "a", "iki", T0), Err(Refusal::BoardOff));
    }

    #[test]
    fn a_note_is_one_line_one_can_see() {
        assert_eq!(clean("  iki\n\tsatır \u{0} ").unwrap(), "iki satır");
        // Unseen characters and the ones that turn text about go; a letter keeps two marks at most.
        assert_eq!(clean("a\u{200B}b\u{202E}c\u{FEFF}").unwrap(), "abc");
        assert_eq!(
            clean("e\u{301}\u{302}\u{303}\u{304}!").unwrap(),
            "e\u{301}\u{302}!"
        );
        assert_eq!(clean("\u{301}a \u{301}b").unwrap(), "a b");
        assert_eq!(clean(&"ş".repeat(80)).unwrap().chars().count(), 80);
        assert!(clean(&"ş".repeat(81)).is_err());
        assert!(clean(" \u{200B} ").is_err());
    }

    #[test]
    fn foul_words_are_found_however_they_are_written() {
        for text in [
            "siktir git",
            "S İ K T İ R",
            "$iktir",
            "siiiiktir",
            "s1kt1r",
            "A.M.K",
            "amına koyayım",
            "sen bir OROSPU çocuğusun",
            "piç",
            "PİÇLER",
            "göt",
            "what the fuuuuck",
            "sh!t",
            "Sh1t happens",
            "geri zekâlı",
            "f\u{200B}uck",
            "şerefsizsin",
        ] {
            let text = clean(text).unwrap();
            assert!(foul(&text, &[]), "{text}");
        }
    }

    #[test]
    fn ordinary_words_stay() {
        for text in [
            "klasik müzik",
            "sık sık mola ver",
            "sik sik mola ver",
            "sıkıntı yok",
            "sikinti yok",
            "sıkıldım",
            "eksiktir",
            "götür beni",
            "goturuyorum",
            "Şikâyet kutusu",
            "got it, new pic",
            "amcam geldi",
            "Amina konuştu",
            "Assassin's Creed",
            "class assignment",
            "Scunthorpe",
            "Nigeria maçı 3!",
            "5 10 15 20",
            "Toplantı 14:30'da!",
            "ananın amcası",
            "peacock",
            "yaratıcı fikirler",
            "ibrik",
            "saat 4 5 6",
            "Pazartesi sprint planı 🎉",
        ] {
            let text = clean(text).unwrap();
            assert!(!foul(&text, &[]), "{text}");
        }
        let own = vec![
            "maaş".to_owned(),
            "zam*".to_owned(),
            "gizli proje".to_owned(),
        ];
        for text in [
            "maaş günü",
            "ZAMMI bekliyoruz",
            "gizli  proje bitti",
            "m a a s",
        ] {
            assert!(foul(&clean(text).unwrap(), &own), "{text}");
        }
        for text in ["maaşlar", "uzaman", "gizli"] {
            assert!(!foul(&clean(text).unwrap(), &own), "{text}");
        }
    }

    #[test]
    fn a_request_says_what_is_wrong_with_it() {
        let body = |fields: serde_json::Value| {
            let mut body = json!({ "protocol": 1, "user": "Ayse", "install": "i-1" });
            for (key, value) in fields.as_object().unwrap() {
                body[key] = value.clone();
            }
            body.to_string().into_bytes()
        };
        let good = parse_board(&body(
            json!({ "action": "write", "board": 7, "text": " selam ", "pen": "red" }),
        ))
        .unwrap();
        assert_eq!(
            good.action,
            BoardAction::Write {
                board: 7,
                side: Side::Front,
                text: "selam".into(),
                pen: Pen::Red
            }
        );
        let back = parse_board(&body(
            json!({ "action": "write", "board": 7, "side": "back", "text": "selam" }),
        ))
        .unwrap();
        assert!(matches!(
            back.action,
            BoardAction::Write {
                side: Side::Back,
                ..
            }
        ));
        for (fields, wrong) in [
            (json!({}), "action"),
            (json!({ "action": "draw" }), "action"),
            (json!({ "action": "write", "text": "a" }), "board"),
            (json!({ "action": "write", "board": 7 }), "text"),
            (json!({ "action": "write", "board": 7, "text": "" }), "text"),
            (
                json!({ "action": "write", "board": 7, "text": "a", "pen": "pink" }),
                "pen",
            ),
            (
                json!({ "action": "write", "board": 7, "side": "top", "text": "a" }),
                "side",
            ),
            (json!({ "action": "erase", "id": 0 }), "id"),
            (json!({ "action": "report" }), "id"),
        ] {
            let error = parse_board(&body(fields)).unwrap_err();
            assert!(error.starts_with(wrong), "{error}");
        }
    }
}
