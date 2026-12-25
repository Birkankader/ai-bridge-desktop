//! The commands this app understands by itself, in Turkish and English, with no model asked: they run
//! the moment the words are there. A phrase counts only when all of it is understood; anything else is
//! the model's.
//!
//! Words are compared folded (lower case, Turkish letters as their plain ones), because a speech
//! engine writes `Not Defteri'ni aç`, `not defterini aç` and `Not defterini aç.` for one sentence.
//! What the user wants typed or searched keeps its own letters.

use serde_json::{json, Value};

mod fields;
pub mod sites;

/// What the user said, when it was understood here.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// End what is running and forget what waits.
    Stop,
    Pause,
    Resume,
    Yes,
    No,
    /// Close voice control.
    Close,
    NewConversation,
    /// Everything said from now on is typed, until `StopDictation`.
    Dictate,
    StopDictation,
    /// Done showing how a routine goes.
    Learned,
    /// Run this once what is running ends.
    Later(String),
    Do(Vec<Local>),
}

/// One thing done without a model.
#[derive(Debug, Clone, PartialEq)]
pub enum Local {
    /// A step the helper takes as it is.
    Act(Value),
    /// An app by one of these names, else this address.
    Open {
        names: Vec<String>,
        url: Option<String>,
    },
    /// A site of the user's own, by its address.
    Site(String),
    /// A name for the page in front, or for this address.
    NameSite {
        name: String,
        url: Option<String>,
    },
    /// A window by one of these names.
    Switch(Vec<String>),
    /// A control by one of these names; `click` is the helper's name of the step.
    Click {
        names: Vec<String>,
        click: &'static str,
    },
    /// A text into the field with one of these names, over what it holds when `clear`.
    Fill {
        names: Vec<String>,
        text: String,
        clear: bool,
    },
    /// A box or switch with one of these names, on or off.
    Turn {
        names: Vec<String>,
        on: bool,
    },
    /// An entry of a menu or list, which is opened first.
    Pick {
        from: Vec<String>,
        item: Vec<String>,
    },
    Drag {
        names: Vec<String>,
        to: Vec<String>,
    },
    /// Down the page until something with one of these names is on the screen.
    ScrollTo(Vec<String>),
    /// Until these words are on the screen.
    WaitFor(String),
    /// The control with this number on the screen.
    Number(usize, &'static str),
    /// Numbers on every control.
    ShowNumbers,
    ClearMarks,
    /// A ring around the control with one of these names.
    PointAt(Vec<String>),
    CopyScreen,
    Record(f64),
    Remember(String),
    /// Remember it for the program in front alone.
    RememberHere(String),
    Forget(String),
    /// Keep the last thing done under a name.
    SaveRoutine(String),
    /// Watch the user do it, and keep that under a name.
    Learn(String),
    /// A routine, and the words said after its name for its blanks.
    RunRoutine(String, String),
    Repeat,
    /// Tell the user when this is so on the screen.
    Watch(String),
    StopWatching,
    /// The screen to look at, counted from 1; 0 is the one the window in front is on.
    Screen(u32),
    /// Keep to the window in front, or to none.
    OneWindow(bool),
    /// A browser of its own, at this address, that knows nothing of the user.
    OwnBrowser(Option<String>),
    /// Whether everything voice control needs works.
    Check,
    /// The latest answer, on the clipboard or typed at the cursor.
    CopyAnswer,
    TypeAnswer,
    /// The card with a longer answer.
    CopyCard,
    CloseCard,
}

impl Command {
    /// The programs it opens or goes to that have no address to go to instead, each by its names.
    pub fn programs(&self) -> impl Iterator<Item = &Vec<String>> {
        let steps = match self {
            Command::Do(steps) => steps.as_slice(),
            _ => &[],
        };
        steps.iter().filter_map(|step| match step {
            Local::Open { names, url: None } | Local::Switch(names) => Some(names),
            _ => None,
        })
    }

    /// Whether it holds no words of the user but an app's name. A speech model told the wrong language
    /// translates what it hears: that spoils a text or a button's name, but not one of these.
    pub fn holds_no_text(&self) -> bool {
        let plain = |step: &Local| match step {
            Local::Act(step) => matches!(
                step["do"].as_str(),
                Some("keys" | "scroll" | "window" | "click" | "double_click" | "right_click")
            ),
            Local::Open { .. }
            | Local::Site(_)
            | Local::Switch(_)
            | Local::Number(..)
            | Local::ShowNumbers
            | Local::ClearMarks
            | Local::CopyScreen
            | Local::Repeat
            | Local::StopWatching
            | Local::Screen(_)
            | Local::OneWindow(_)
            | Local::Check
            | Local::CopyAnswer
            | Local::TypeAnswer
            | Local::CopyCard
            | Local::CloseCard => true,
            _ => false,
        };
        match self {
            Command::Later(_) => false,
            Command::Do(steps) => steps.iter().all(plain),
            _ => true,
        }
    }
}

/// What the grammar needs to know of the moment.
#[derive(Debug, Clone, Default)]
pub struct Moment {
    /// The names of the user's routines.
    pub routines: Vec<String>,
    /// Those of them that take more words after the name.
    pub open_routines: Vec<String>,
    /// The user's own sites: each by its name, with its address.
    pub sites: Vec<(String, String)>,
    pub dictating: bool,
    pub learning: bool,
    /// Numbers are on the screen, so a number alone is a click.
    pub numbered: bool,
}

/// Lower case, and Turkish letters as their plain ones.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => vec!['i'],
            'Ş' | 'ş' => vec!['s'],
            'Ğ' | 'ğ' => vec!['g'],
            'Ü' | 'ü' | 'û' | 'Û' => vec!['u'],
            'Ö' | 'ö' => vec!['o'],
            'Ç' | 'ç' => vec!['c'],
            'â' | 'Â' => vec!['a'],
            'î' | 'Î' => vec!['i'],
            '\u{307}' => vec![],
            '’' | '‘' | '`' => vec!['\''],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

const EDGE: &[char] = &[
    '.', ',', '!', '?', ':', ';', '"', '“', '”', '…', '(', ')', '«', '»', '\'', '’', '‘',
];

/// Words with their folded form beside them.
#[derive(Debug, Clone, Default)]
struct Words {
    raw: Vec<String>,
    folded: Vec<String>,
}

impl Words {
    fn of(text: &str) -> Self {
        let mut words = Self::default();
        for word in text.split_whitespace() {
            let folded = fold(word.trim_matches(EDGE));
            if !folded.is_empty() {
                words.raw.push(word.to_owned());
                words.folded.push(folded);
            }
        }
        words
    }

    fn len(&self) -> usize {
        self.folded.len()
    }

    fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }

    fn joined(&self) -> String {
        self.folded.join(" ")
    }

    fn slice(&self, from: usize, to: usize) -> Self {
        Self {
            raw: self.raw[from..to].to_vec(),
            folded: self.folded[from..to].to_vec(),
        }
    }

    /// Without the words of `phrase` at the start.
    fn after(&self, phrase: &str) -> Option<Self> {
        let words: Vec<&str> = phrase.split(' ').collect();
        (self.len() >= words.len() && self.folded[..words.len()] == words[..])
            .then(|| self.slice(words.len(), self.len()))
    }

    /// Without the words of `phrase` at the end.
    fn before(&self, phrase: &str) -> Option<Self> {
        let words: Vec<&str> = phrase.split(' ').collect();
        let cut = self.len().checked_sub(words.len())?;
        (self.folded[cut..] == words[..]).then(|| self.slice(0, cut))
    }

    fn after_any(&self, phrases: &[&str]) -> Option<Self> {
        phrases.iter().find_map(|phrase| self.after(phrase))
    }

    fn before_any(&self, phrases: &[&str]) -> Option<Self> {
        phrases.iter().find_map(|phrase| self.before(phrase))
    }

    /// What the user said, with the quotes and the final full stop a speech engine adds left out.
    fn text(&self) -> String {
        self.raw
            .join(" ")
            .trim_matches(|c: char| {
                matches!(c, '"' | '“' | '”' | '«' | '»' | ':') || c.is_whitespace()
            })
            .trim_end_matches(['.', ','])
            .to_owned()
    }
}

/// The names a word with a Turkish case ending can stand for: `not defterini` is `not defteri`, and
/// `chromeu` is `chrome`. The words as they were said come first.
pub fn names(said: &str) -> Vec<String> {
    const ENDINGS: [&str; 30] = [
        "sine", "sina", "suna", "yi", "yu", "ni", "nu", "ye", "ya", "ne", "na", "nda", "nde",
        "ndan", "nden", "dan", "den", "tan", "ten", "da", "de", "ta", "te", "nin", "nun", "in",
        "i", "u", "e", "a",
    ];
    let said = fold(said.trim().trim_matches(EDGE));
    let mut found = vec![said.clone()];
    if let Some((stem, ending)) = said.rsplit_once('\'') {
        if !stem.is_empty() && ending.chars().count() <= 5 {
            // With an apostrophe the name ends there, so it is the best guess.
            found.insert(0, stem.to_owned());
            return found;
        }
    }
    for ending in ENDINGS {
        if let Some(stem) = said.strip_suffix(ending) {
            if stem.chars().count() >= 3 && !found.iter().any(|name| name == stem) {
                found.push(stem.trim().to_owned());
            }
        }
    }
    found.truncate(6);
    found
}

const NUMBERS: [(&str, usize); 56] = [
    ("sifir", 0),
    ("bir", 1),
    ("iki", 2),
    ("uc", 3),
    ("dort", 4),
    ("bes", 5),
    ("alti", 6),
    ("yedi", 7),
    ("sekiz", 8),
    ("dokuz", 9),
    ("on", 10),
    ("yirmi", 20),
    ("otuz", 30),
    ("kirk", 40),
    ("elli", 50),
    ("altmis", 60),
    ("yetmis", 70),
    ("seksen", 80),
    ("doksan", 90),
    ("yuz", 100),
    ("ilk", 1),
    ("birinci", 1),
    ("ikinci", 2),
    ("ucuncu", 3),
    ("dorduncu", 4),
    ("besinci", 5),
    ("altinci", 6),
    ("yedinci", 7),
    ("sekizinci", 8),
    ("dokuzuncu", 9),
    ("zero", 0),
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("hundred", 100),
];

/// A number in digits or words, with a Turkish ending on its last word (`on ikiye`, `5'e`).
fn number(words: &Words) -> Option<usize> {
    if words.is_empty() || words.len() > 3 {
        return None;
    }
    let mut total = 0;
    for word in &words.folded {
        for word in word.split('-') {
            let value = names(word).iter().find_map(|word| {
                NUMBERS
                    .iter()
                    .find(|(name, _)| name == word)
                    .map(|(_, value)| *value)
                    .or_else(|| word.parse().ok())
            })?;
            total = if value == 100 {
                total.max(1) * 100
            } else {
                total + value
            };
        }
    }
    (total < 1000).then_some(total)
}

/// Phrases that are one key press: `|` between the phrases, `keys`, and how often.
const KEYS: &[(&str, &str, u32)] = &[
    ("enter|enter'a bas|entera bas|enter tusuna bas|press enter|hit enter|yeni satir|new line|satir atla", "enter", 1),
    ("escape|esc|escape bas|escape'e bas|esc'ye bas|escye bas|press escape|hit escape", "escape", 1),
    ("tab tusuna bas|tab'a bas|taba bas|press tab", "tab", 1),
    ("bosluga bas|bosluk tusuna bas|press space", "space", 1),
    ("kopyala|bunu kopyala|copy|copy that|copy this", "ctrl+c", 1),
    ("yapistir|buraya yapistir|paste|paste it|paste here", "ctrl+v", 1),
    ("cut|cut that|secileni kes|bunu kes", "ctrl+x", 1),
    ("geri al|bunu geri al|undo|undo that", "ctrl+z", 1),
    ("yinele|ileri al|redo", "ctrl+y", 1),
    ("kaydet|dosyayi kaydet|bunu kaydet|save|save it|save the file|save file", "ctrl+s", 1),
    ("tumunu sec|hepsini sec|select all|select everything", "ctrl+a", 1),
    ("geri|geri git|geri don|onceki sayfa|go back|back", "alt+left", 1),
    ("ileri|ileri git|sonraki sayfa|go forward|forward", "alt+right", 1),
    ("yenile|sayfayi yenile|refresh|reload|refresh the page|reload the page", "f5", 1),
    ("yeni sekme|yeni sekme ac|new tab|open a new tab|open new tab", "ctrl+t", 1),
    ("sekmeyi kapat|bu sekmeyi kapat|close tab|close the tab|close this tab", "ctrl+w", 1),
    ("kapatilan sekmeyi ac|kapanan sekmeyi ac|reopen tab|reopen the tab|reopen closed tab", "ctrl+shift+t", 1),
    ("sonraki sekme|sonraki sekmeye gec|next tab", "ctrl+tab", 1),
    ("onceki sekme|onceki sekmeye gec|previous tab|last tab", "ctrl+shift+tab", 1),
    ("yeni pencere|yeni pencere ac|new window|open a new window", "ctrl+n", 1),
    ("yakinlastir|buyut yaziyi|zoom in", "ctrl+=", 1),
    ("uzaklastir|zoom out", "ctrl+minus", 1),
    ("yakinlastirmayi sifirla|zoom u sifirla|normal boyut|reset zoom|actual size", "ctrl+0", 1),
    ("tam ekran|tam ekran yap|full screen|fullscreen", "f11", 1),
    ("en uste git|en basa git|basa don|sayfanin basina git|en uste cik|go to the top|scroll to the top|scroll to top", "ctrl+home", 1),
    ("en alta git|en sona git|sayfanin sonuna git|en alta in|go to the bottom|scroll to the bottom|scroll to bottom", "ctrl+end", 1),
    ("sayfa asagi|bir sayfa asagi|page down", "pagedown", 1),
    ("sayfa yukari|bir sayfa yukari|page up", "pageup", 1),
    ("masaustunu goster|masaustune don|her seyi kucult|show desktop|show the desktop", "win+d", 1),
    ("baslat menusu|baslat menusunu ac|baslati ac|start menu|open the start menu|open start", "win", 1),
    ("pencereyi sola yasla|sola yasla|snap left", "win+left", 1),
    ("pencereyi saga yasla|saga yasla|snap right", "win+right", 1),
    ("pencere degistir|onceki pencereye don|onceki pencere|switch window|previous window", "alt+tab", 1),
    ("ses ac|sesi ac|sesi artir|sesi yukselt|volume up|turn it up|turn up the volume|louder", "volumeup", 5),
    ("ses kis|sesi kis|sesi azalt|volume down|turn it down|turn down the volume|quieter", "volumedown", 5),
    ("sesi kapat|sessize al|mute|unmute|mute the sound", "volumemute", 1),
    ("muzigi durdur|muzigi duraklat|sarkiyi durdur|videoyu durdur|videoyu duraklat|oynat|muzigi baslat|muzigi devam ettir|play|play music|pause the music|pause music|pause the video|play the video", "mediaplaypause", 1),
    ("sonraki sarki|sarkiyi gec|siradaki sarki|next song|next track|skip song|skip this song", "medianext", 1),
    ("onceki sarki|previous song|previous track", "mediaprevious", 1),
    ("adres cubugu|adres cubuguna git|adres cubuguna gec|address bar|go to the address bar", "ctrl+l", 1),
    ("yazdir|bunu yazdir|print|print this|print it", "ctrl+p", 1),
    ("satir basina git|satirin basina git|start of the line|go to the start of the line", "home", 1),
    ("satir sonuna git|satirin sonuna git|end of the line|go to the end of the line", "end", 1),
    ("son kelimeyi sil|delete last word|delete the last word", "ctrl+backspace", 1),
];

/// Every key combination the grammar presses; the helper has a test that it knows them all.
pub fn key_combos() -> impl Iterator<Item = &'static str> {
    KEYS.iter()
        .map(|(_, keys, _)| *keys)
        .chain(fields::SELECT_LINE)
        .chain(fields::SELECT_WORD)
}

const WINDOW: &[(&str, &str)] = &[
    ("pencereyi kapat|bu pencereyi kapat|uygulamayi kapat|programi kapat|close window|close the window|close this window|close the app", "close"),
    ("pencereyi kucult|simge durumuna kucult|bunu kucult|minimize|minimize window|minimize the window|minimize this", "minimize"),
    ("pencereyi buyut|ekrani kapla|tam boyut yap|maximize|maximize window|maximize the window|maximize this", "maximize"),
    ("pencereyi eski haline getir|eski boyutuna getir|restore|restore window|restore the window", "restore"),
];

/// Sites that are asked for by name. The app of that name is tried first.
const SITES: &[(&str, &str)] = &[
    ("youtube", "https://www.youtube.com/"),
    ("google", "https://www.google.com/"),
    ("gmail", "https://mail.google.com/"),
    ("google takvim", "https://calendar.google.com/"),
    ("google calendar", "https://calendar.google.com/"),
    ("google drive", "https://drive.google.com/"),
    ("google haritalar", "https://www.google.com/maps"),
    ("google maps", "https://www.google.com/maps"),
    ("github", "https://github.com/"),
    ("twitter", "https://x.com/"),
    ("facebook", "https://www.facebook.com/"),
    ("instagram", "https://www.instagram.com/"),
    ("linkedin", "https://www.linkedin.com/"),
    ("reddit", "https://www.reddit.com/"),
    ("whatsapp", "https://web.whatsapp.com/"),
    ("netflix", "https://www.netflix.com/"),
    ("spotify", "https://open.spotify.com/"),
    ("chatgpt", "https://chatgpt.com/"),
    ("claude", "https://claude.ai/"),
    ("wikipedia", "https://www.wikipedia.org/"),
    ("vikipedi", "https://tr.wikipedia.org/"),
    ("stack overflow", "https://stackoverflow.com/"),
    ("hacker news", "https://news.ycombinator.com/"),
];

/// Where a search goes: how each place is called in both languages, and its address.
const SEARCHES: &[(&[&str], &[&str], &str)] = &[
    (
        &["google'da", "googleda", "internette", "webde", "web'de"],
        &["google", "the web", "the internet", "web"],
        "https://www.google.com/search?q=",
    ),
    (
        &["youtube'da", "youtubeda"],
        &["youtube"],
        "https://www.youtube.com/results?search_query=",
    ),
    (
        &["haritada", "haritalarda"],
        &["maps", "google maps", "the map"],
        "https://www.google.com/maps/search/",
    ),
    (
        &["vikipedi'de", "vikipedide", "wikipedia'da", "wikipediada"],
        &["wikipedia"],
        "https://www.wikipedia.org/w/index.php?search=",
    ),
    (
        &["github'da", "githubda"],
        &["github"],
        "https://github.com/search?q=",
    ),
];

fn is(phrases: &str, said: &str) -> bool {
    phrases.split('|').any(|phrase| phrase == said)
}

/// Words that carry nothing: said around a command, not part of it.
fn bare(words: &Words) -> Words {
    let mut words = words.clone();
    while let Some(rest) = words
        .after_any(&[
            "lutfen",
            "please",
            "hadi",
            "simdi",
            "hemen",
            "can you",
            "could you",
            "would you",
            "hey",
            "bana",
            "peki",
            "sey",
            "eee",
            "um",
            "uh",
            "ok now",
            "now",
        ])
        .filter(|rest| !rest.is_empty())
    {
        words = rest;
    }
    while let Some(rest) = words
        .before_any(&[
            "lutfen", "please", "for me", "simdi", "hemen", "now", "misin", "musun", "hadi",
        ])
        .filter(|rest| !rest.is_empty())
    {
        words = rest;
    }
    // `açar mısın` and `açabilir misin` are `aç`.
    if let Some(last) = words.folded.last_mut() {
        let plain = match last.as_str() {
            "acar" | "acabilir" | "acsana" | "acin" => Some("ac"),
            "kapatir" | "kapatabilir" | "kapatsana" => Some("kapat"),
            "tiklar" | "tiklayabilir" | "tiklasana" | "tiklayin" => Some("tikla"),
            "yazar" | "yazabilir" | "yazsana" => Some("yaz"),
            "kaydirir" | "kaydirabilir" | "kaydirsana" => Some("kaydir"),
            "arar" | "arayabilir" | "arasana" | "arat" => Some("ara"),
            "gecer" | "gecebilir" | "gecsene" => Some("gec"),
            "gider" | "gidebilir" | "gitsene" | "gidelim" => Some("git"),
            _ => None,
        };
        if let Some(plain) = plain {
            *last = plain.to_owned();
        }
    }
    words
}

/// What `text` asks for, when all of it is understood here.
pub fn read(text: &str, moment: &Moment) -> Option<Command> {
    let words = Words::of(text);
    if words.is_empty() {
        return None;
    }
    let said = words.joined();
    if moment.dictating {
        // Only its own end is a command: anything else is text.
        return is(
            "dikteyi bitir|dikte bitti|dikteyi durdur|yazmayi birak|stop dictation|stop dictating|end dictation",
            &said,
        )
        .then_some(Command::StopDictation);
    }
    if let Some(control) = control(&words, moment) {
        return Some(control);
    }
    let words = bare(&words);
    // Before `later`: `bitince haber ver` waits for what is on the screen, not for a command.
    if let Some(watched) = watched(&words) {
        return Some(Command::Do(vec![Local::Watch(watched)]));
    }
    if let Some(later) = words
        .after_any(&[
            "sonra",
            "bundan sonra",
            "bitince",
            "isin bitince",
            "after that",
            "then",
            "when you're done",
            "next",
        ])
        .filter(|rest| rest.len() >= 2)
    {
        return Some(Command::Later(later.text()));
    }
    sentences(&words, moment)
        .or_else(|| steps(&words, moment))
        .map(Command::Do)
}

/// `Not defterini aç. Merhaba yaz.`: several sentences, each of them understood. A speech model may
/// write one sentence twice, so an app named twice in a row is opened once.
fn sentences(words: &Words, moment: &Moment) -> Option<Vec<Local>> {
    let ends = |at: usize| words.raw[at].ends_with(['.', '!', '?', '…']);
    let last = words.len().checked_sub(1)?;
    if !(0..last).any(ends) {
        return None;
    }
    let (mut all, mut from) = (Vec::<Local>::new(), 0);
    for at in (0..=last).filter(|at| *at == last || ends(*at)) {
        let sentence = bare(&words.slice(from, at + 1));
        from = at + 1;
        let steps = steps(&sentence, moment)?;
        // After `şunu yaz` everything is text, whatever it says.
        let text = matches!(steps.last(), Some(Local::Act(step)) if step["do"] == "type");
        if text && at != last && typed_before(&sentence).is_none() {
            return None;
        }
        for step in steps {
            let again = match (all.last(), &step) {
                (Some(Local::Open { names: before, .. }), Local::Open { names, .. })
                | (Some(Local::Switch(before)), Local::Switch(names)) => {
                    names.iter().any(|name| before.contains(name))
                }
                (Some(Local::Site(before)), Local::Site(url)) => before == url,
                _ => false,
            };
            if !again {
                all.push(step);
            }
        }
    }
    Some(all)
}

/// Whether these words end in `yaz`, so what was said just before them may belong to the text.
pub fn ends_in_type(text: &str) -> bool {
    let words = bare(&Words::of(text));
    typed_before(&words).is_some_and(|text| !text.is_empty())
}

/// `Kendini kapat` and `sesle kontrolü kapat`. A speech model writes the first in many ways, `Canon
/// kapat` and `kendine kabat` among them, and none of those is said of anything else.
fn closes_us(said: &str) -> bool {
    let Some((what, last)) = said.rsplit_once(' ') else {
        return false;
    };
    let close = is("kapat|kapatabilirsin|kapativer", last);
    let as_heard = || {
        let near = ["kapa", "kaba"].iter().any(|start| last.starts_with(start));
        // `Kendini kapatma` and `kendini kapattı` ask for nothing.
        near && last.len() <= 7 && !last.starts_with("kapatm") && !last.starts_with("kapatt")
    };
    match what.replace(' ', "").as_str() {
        "kendini" | "kendine" | "kendinin" | "kendinizi" => close || as_heard(),
        "kendi" | "kendin" | "canon" | "kanon" | "asistani" => close,
        ours => {
            let after = |start: &&str| ours.strip_prefix(*start);
            let ours = ["sesle", "sesli", "ses"].iter().find_map(after);
            let ends = |rest: &str| is("|i|ini|u|unu|lari", rest);
            close
                && ours.is_some_and(|ours| {
                    let of = |name: &&str| ours.strip_prefix(*name).is_some_and(ends);
                    ["kontrol", "komut", "asistan"].iter().any(of)
                })
        }
    }
}

fn control(words: &Words, moment: &Moment) -> Option<Command> {
    let said = bare(words).joined();
    let found = [
        ("dur|durdur|dur artik|iptal|iptal et|vazgec|kes|kes sunu|yeter|birak|stop|stop it|stop that|cancel|abort|never mind|nevermind|dur dur|stop stop", Command::Stop),
        ("bekle|bir dakika|bir saniye|bir dakika bekle|bir saniye bekle|wait a minute|wait a second|duraklat|dur bir|pause|wait|hold on|hang on", Command::Pause),
        ("devam|devam et|surdur|resume|continue|carry on|keep going", Command::Resume),
        ("evet|onay|onayla|onayliyorum|tamam|olur|yap|aynen|gonder gitsin|yes|yeah|yep|yup|ok|okay|confirm|confirmed|do it|go ahead|sure|approve", Command::Yes),
        ("hayir|yok|olmaz|istemiyorum|yapma|hayir yapma|no|nope|don't|do not|don't do it", Command::No),
        ("kapan|kapan artik|artik kapan|sen kapan|kendin kapan|kapanabilirsin|kapat kendini|gorusuruz|gule gule|hosca kal|hoscakal|\
          close voice control|turn off voice control|exit voice control|close yourself|turn yourself off|goodbye|good bye|bye|bye bye", Command::Close),
        ("yeni konusma|bastan basla|konusmayi temizle|unut hepsini|new conversation|start over|clear the conversation", Command::NewConversation),
        ("dikte|dikte baslat|dikteye basla|dikte et|yazmaya basla|start dictation|start dictating|dictation|take dictation", Command::Dictate),
    ]
    .into_iter()
    .find(|(phrases, _)| is(phrases, &said))
    .map(|(_, command)| command)
    .or_else(|| closes_us(&said).then_some(Command::Close));
    if found.is_some() {
        return found;
    }
    (moment.learning
        && is(
            "bitti|ogrenme bitti|bu kadar|kaydi bitir|done|that's it|finished|stop learning",
            &said,
        ))
    .then_some(Command::Learned)
}

/// `indirme bitince haber ver`, `tell me when the download is done`: what to wait for.
fn watched(words: &Words) -> Option<String> {
    let told = words
        .before_any(&[
            "bana haber ver",
            "haber ver",
            "haber et",
            "beni uyar",
            "bana soyle",
            "soyle",
            "bildir",
        ])
        .filter(|rest| {
            let last = rest.folded.last().map_or("", String::as_str);
            let when = ["nca", "nce", "ginda", "ginde", "gunda", "gunde"];
            last == "zaman" || (last != "once" && when.iter().any(|end| last.ends_with(end)))
        })
        .or_else(|| {
            words.after_any(&[
                "tell me when",
                "let me know when",
                "notify me when",
                "alert me when",
                "warn me when",
                "tell me as soon as",
                "let me know as soon as",
            ])
        })?;
    (!told.is_empty()).then(|| told.text())
}

/// One command, or several with `ve`, `sonra`, `and` or `then` between them, each understood.
fn steps(words: &Words, moment: &Moment) -> Option<Vec<Local>> {
    for at in 1..words.len().saturating_sub(1) {
        if !matches!(
            words.folded[at].as_str(),
            "ve" | "sonra" | "and" | "then" | "ardindan"
        ) {
            continue;
        }
        let mut from = at + 1;
        if matches!(words.folded[from].as_str(), "sonra" | "then") {
            from += 1;
        }
        if from >= words.len() {
            continue;
        }
        let Some(first) = step(&bare(&words.slice(0, at)), moment) else {
            continue;
        };
        let rest = steps(&bare(&words.slice(from, words.len())), moment);
        if let Some(rest) = rest {
            return Some([vec![first], rest].concat());
        }
    }
    // The user's own routine comes before what its name could mean here, and what is always said
    // whole (`go to the top`) before a name.
    if !moment
        .routines
        .iter()
        .any(|name| fold(name) == words.joined())
        && !said_whole(words)
    {
        if let Some(steps) = fields::read(words) {
            return Some(steps);
        }
    }
    step(words, moment).map(|step| vec![step])
}

fn act(value: Value) -> Option<Local> {
    Some(Local::Act(value))
}

fn named_key(keys: &str) -> Local {
    Local::Act(json!({ "do": "keys", "keys": keys, "times": 1 }))
}

fn said_whole(words: &Words) -> bool {
    let said = words.joined();
    whole().iter().any(|(phrases, _)| is(phrases, &said))
        || KEYS.iter().any(|(phrases, _, _)| is(phrases, &said))
}

fn step(words: &Words, moment: &Moment) -> Option<Local> {
    let said = words.joined();
    if words.is_empty() {
        return None;
    }
    if let Some(name) = moment.routines.iter().find(|name| {
        let name = fold(name);
        said == name
            || [
                ("", " rutinini calistir"),
                ("", " calistir"),
                ("run ", ""),
                ("run ", " routine"),
            ]
            .iter()
            .any(|(before, after)| said == format!("{before}{name}{after}"))
    }) {
        return Some(Local::RunRoutine(name.clone(), String::new()));
    }
    if let Some((name, more)) = moment.open_routines.iter().find_map(|name| {
        let more = words.after(&Words::of(name).joined())?;
        (!more.is_empty()).then(|| (name.clone(), more.text()))
    }) {
        return Some(Local::RunRoutine(name, more));
    }
    if let Some((_, local)) = whole().into_iter().find(|(phrases, _)| is(phrases, &said)) {
        return Some(local);
    }
    if let Some((_, keys, times)) = KEYS.iter().find(|(phrases, _, _)| is(phrases, &said)) {
        return act(json!({ "do": "keys", "keys": keys, "times": times }));
    }
    if let Some((_, command)) = WINDOW.iter().find(|(phrases, _)| is(phrases, &said)) {
        return act(json!({ "do": "window", "command": command }));
    }
    if is(
        "tekrar|tekrarla|bir daha|yine|again|do that again|repeat|repeat that|one more time",
        &said,
    ) {
        return Some(Local::Repeat);
    }
    if is(
        "numaralari goster|numaralandir|numara goster|show numbers|number everything|show labels",
        &said,
    ) {
        return Some(Local::ShowNumbers);
    }
    if is("numaralari gizle|isaretleri sil|isaretleri temizle|cizimleri temizle|cizimleri sil|hide numbers|clear marks|clear drawings|clear the drawings|remove the drawings|clear the screen marks", &said) {
        return Some(Local::ClearMarks);
    }
    if is("ekran goruntusu|ekran goruntusu al|ekrani kopyala|screenshot|take a screenshot|copy the screen", &said) {
        return Some(Local::CopyScreen);
    }
    sites::name(words)
        .or_else(|| record(words))
        .or_else(|| wait(words))
        .or_else(|| scroll(words))
        .or_else(|| one_key(words, moment))
        .or_else(|| click(words, moment))
        .or_else(|| search(words))
        .or_else(|| find(words))
        .or_else(|| keep(words))
        .or_else(|| sites::told(words))
        .or_else(|| own_browser(words, moment))
        .or_else(|| sites::go(words, moment))
        .or_else(|| open(words))
        .or_else(|| point(words))
        .or_else(|| type_text(words))
}

/// Commands that are always said whole.
fn whole() -> [(&'static str, Local); 8] {
    [
        ("izlemeyi birak|izlemeyi durdur|izlemeyi kes|takibi birak|takip etmeyi birak|haber verme|stop watching|stop looking out", Local::StopWatching),
        ("yalniz bu pencereyi kullan|yalnizca bu pencereyi kullan|sadece bu pencereyi kullan|yalniz bu pencerede calis|yalnizca bu pencerede calis|sadece bu pencerede calis|sadece bu pencerede kal|bu pencerede kal|bu pencereden cikma|use only this window|only use this window|work only in this window|only work in this window|stay in this window", Local::OneWindow(true)),
        ("butun pencereleri kullan|tum pencereleri kullan|butun pencereleri kullanabilirsin|tum pencereleri kullanabilirsin|pencere kilidini kaldir|her pencerede calis|use all windows|use any window|you can use all windows", Local::OneWindow(false)),
        ("kendini kontrol et|kendini denetle|kendini test et|sesli kontrolu kontrol et|sesli kontrolu denetle|sesli kontrolu test et|check yourself|check voice control|test voice control|run a self check|self check", Local::Check),
        ("yaniti kopyala|cevabi kopyala|son yaniti kopyala|son cevabi kopyala|yanitini kopyala|cevabini kopyala|copy the answer|copy your answer|copy that answer|copy the last answer", Local::CopyAnswer),
        ("yaniti yaz|cevabi yaz|yaniti buraya yaz|cevabi buraya yaz|son yaniti yaz|son cevabi yaz|type the answer|type your answer|type the answer here|write the answer here", Local::TypeAnswer),
        ("karti kopyala|karttakini kopyala|karttakileri kopyala|ozeti kopyala|copy the card|copy the summary", Local::CopyCard),
        ("karti kapat|karti gizle|karti kaldir|karti sil|ozeti kapat|ozeti gizle|ozeti kaldir|close the card|hide the card|dismiss the card|close the summary|hide the summary", Local::CloseCard),
    ]
}

/// `ayrı tarayıcıda youtube'u aç`, `open github.com in a separate browser`.
fn own_browser(words: &Words, moment: &Moment) -> Option<Local> {
    const THERE: &[&str] = &["ayri tarayicida", "ayri bir tarayicida", "temiz tarayicida"];
    const IN_IT: &[&str] = &[
        "in a separate browser",
        "in its own browser",
        "in a clean browser",
    ];
    let said = words.joined();
    if is(
        "ayri tarayici ac|ayri bir tarayici ac|temiz tarayici ac|open a separate browser|open a clean browser|open its own browser",
        &said,
    ) {
        return Some(Local::OwnBrowser(None));
    }
    let what = words
        .before("ac")
        .and_then(|rest| rest.after_any(THERE).or_else(|| rest.before_any(THERE)))
        .or_else(|| words.after_any(&["open the", "open"])?.before_any(IN_IT))?;
    let names = names(&what.joined());
    let url = address(&what)
        .or_else(|| sites::own(&names, &moment.sites))
        .or_else(|| sites::known(&names))?;
    Some(Local::OwnBrowser(Some(url)))
}

fn record(words: &Words) -> Option<Local> {
    let said = words.joined();
    if is(
        "ekrani kaydet|ekran kaydi|ekran kaydi al|record the screen|record screen|screen recording",
        &said,
    ) {
        return Some(Local::Record(15.0));
    }
    let count = words
        .before_any(&[
            "saniye ekrani kaydet",
            "saniye ekran kaydi al",
            "saniyelik ekran kaydi al",
        ])
        .or_else(|| {
            words
                .after_any(&["record the screen for", "record screen for", "record"])?
                .before("seconds")
        })?;
    number(&count).map(|n| Local::Record((n as f64).clamp(1.0, 60.0)))
}

/// `5 saniye bekle`, `wait 5 seconds`: a stop between two commands, most of all in a routine.
fn wait(words: &Words) -> Option<Local> {
    let (count, each) = if let Some(count) =
        words.before_any(&["saniye bekle", "saniye sonra devam et", "saniye dur"])
    {
        (count, 1)
    } else if let Some(count) = words.before_any(&["dakika bekle", "dakika dur"]) {
        (count, 60)
    } else {
        let count = words.after_any(&["wait for", "wait"])?;
        match count.before_any(&["seconds", "second"]) {
            Some(count) => (count, 1),
            None => (count.before_any(&["minutes", "minute"])?, 60),
        }
    };
    number(&count).and_then(|n| act(json!({ "do": "wait", "seconds": n as f64 * each as f64 })))
}

fn scroll(words: &Words) -> Option<Local> {
    let mut direction = None;
    let mut amount = 6;
    let mut named = false;
    for (at, word) in words.folded.iter().enumerate() {
        match word.as_str() {
            "asagi" | "asagiya" | "down" => direction = Some("down"),
            "yukari" | "yukariya" | "up" => direction = Some("up"),
            "sola" | "left" => direction = Some("left"),
            "saga" | "right" => direction = Some("right"),
            "kaydir" | "scroll" => named = true,
            // Alone these say which way, not that something should scroll.
            "in" | "cik" if at + 1 == words.len() => named = true,
            "biraz" | "azicik" | "little" | "bit" => amount = 3,
            "cok" | "iyice" | "lot" | "more" | "daha" => amount = 15,
            "a" | "the" | "page" | "sayfayi" | "dogru" => {}
            _ => return None,
        }
    }
    let direction = direction?;
    (named || words.len() <= 2)
        .then(|| json!({ "do": "scroll", "direction": direction, "amount": amount }))
        .and_then(act)
}

/// Words after the name of a control that only say what kind it is.
const KINDS: &[&str] = &[
    "dugmesine",
    "dugmesini",
    "butonuna",
    "butonunu",
    "tusuna",
    "linkine",
    "baglantisina",
    "baglantisini",
    "sekmesine",
    "menusune",
    "kutusuna",
    "alanina",
    "simgesine",
    "ikonuna",
    "secenegine",
    "yazisina",
    "yazana",
    "yazan yere",
    "button",
    "link",
    "tab",
    "icon",
    "menu",
    "field",
    "box",
    "option",
    "checkbox",
];

fn target(words: &Words) -> Option<Vec<String>> {
    let words = words
        .after_any(&["the", "on the", "on"])
        .unwrap_or(words.clone());
    let stripped = words.before_any(KINDS);
    let words = stripped.unwrap_or(words);
    if words.is_empty() || words.len() > 6 {
        return None;
    }
    Some(names(&words.text()))
}

/// `7 tuşuna bas`, `press 5`, `press the B key`: a key of one letter or digit.
fn one_key(words: &Words, moment: &Moment) -> Option<Local> {
    let pressed = words
        .before("bas")
        .or_else(|| words.after_any(&["press the", "press", "hit the", "hit"]))?;
    let named = pressed.before_any(&["tusuna", "key"]);
    let is_key = named.is_some();
    let key = named.unwrap_or(pressed);
    if key.len() != 1 {
        return None;
    }
    let digit = number(&key).filter(|n| *n <= 9 && (is_key || !moment.numbered));
    let key = match digit {
        Some(n) => n.to_string(),
        None => names(&key.text()).into_iter().next().filter(|name| {
            name.chars().count() == 1 && name.chars().all(|c| c.is_ascii_alphabetic())
        })?,
    };
    act(json!({ "do": "keys", "keys": key, "times": 1 }))
}

fn click(words: &Words, moment: &Moment) -> Option<Local> {
    if moment.numbered {
        if let Some(n) = number(words) {
            return Some(Local::Number(n, "click"));
        }
    }
    const HERE: &[&str] = &[
        "buraya", "suraya", "buna", "suna", "here", "this", "it", "there", "that", "on this",
        "on it",
    ];
    let after = |ends: &[&str], starts: &[&str]| -> Option<Words> {
        words.before_any(ends).or_else(|| words.after_any(starts))
    };
    // The longer verbs first: `çift tıkla` ends in `tıkla` too.
    let (rest, click) = if let Some(rest) = after(
        &["cift tikla", "iki kere tikla", "iki kez tikla"],
        &[
            "double click on",
            "double click",
            "double-click on",
            "double-click",
        ],
    ) {
        (rest, "double_click")
    } else if let Some(rest) = after(
        &["sag tikla", "sag tusla tikla", "sag tik yap"],
        &[
            "right click on",
            "right click",
            "right-click on",
            "right-click",
        ],
    ) {
        (rest, "right_click")
    } else if let Some(rest) = after(&["orta tusla tikla"], &["middle click on", "middle click"]) {
        (rest, "middle_click")
    } else if let Some(rest) = after(
        &["tikla", "bas", "sec"],
        &["click on", "click", "tap on", "tap", "press"],
    ) {
        (rest, "click")
    } else {
        return None;
    };
    if rest.is_empty() || HERE.contains(&rest.joined().as_str()) {
        return act(json!({ "do": click }));
    }
    let numbered = rest
        .before_any(&[
            "numaraya",
            "numarali",
            "numara",
            "numarali yere",
            "numarali dugmeye",
        ])
        .or_else(|| rest.after_any(&["number", "numara", "on number"]));
    if let Some(n) = numbered.as_ref().or(Some(&rest)).and_then(number) {
        if numbered.is_some() || moment.numbered || rest.len() == 1 {
            return Some(Local::Number(n, click));
        }
    }
    Some(Local::Click {
        names: target(&rest)?,
        click,
    })
}

/// Percent-encoded for a query.
fn query(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

fn search(words: &Words) -> Option<Local> {
    let go = |url: &str, what: &Words| {
        (!what.is_empty()).then(|| {
            Local::Act(json!({ "do": "open_url", "url": format!("{url}{}", query(&what.text())) }))
        })
    };
    for (turkish, english, url) in SEARCHES {
        for place in *turkish {
            let what = words
                .before("ara")
                .and_then(|w| w.after(place).or_else(|| w.before(place)));
            if let Some(what) = what {
                return go(url, &what);
            }
        }
        for place in *english {
            let what = words
                .after(&format!("search {place} for"))
                .or_else(|| words.after("search for")?.before(&format!("on {place}")));
            if let Some(what) = what {
                return go(url, &what);
            }
        }
    }
    go(SEARCHES[0].2, &words.after("google")?)
}

fn find(words: &Words) -> Option<Local> {
    let what = words
        .before_any(&["bul", "kelimesini bul"])
        .and_then(|w| w.after_any(&["sayfada", "burada"]))
        .or_else(|| {
            words
                .after("find")?
                .before_any(&["on this page", "on the page", "here"])
        })?;
    // Two keys and the text: the helper has no step of its own for it.
    (!what.is_empty()).then(|| Local::Act(json!({ "do": "find", "text": what.text() })))
}

/// Memory and routines.
fn keep(words: &Words) -> Option<Local> {
    let some = |words: Words| (!words.is_empty()).then(|| words.text());
    if let Some(what) = words.after_any(&[
        "remember for this app that",
        "remember for this program that",
        "remember for this app",
        "remember for this program",
    ]) {
        return some(what).map(Local::RememberHere);
    }
    if let Some(rest) = words.after_any(&[
        "bu programda",
        "bu uygulamada",
        "bu program icin",
        "bu uygulama icin",
        "in this app",
        "in this program",
        "for this app",
        "for this program",
    ]) {
        if let Some(Local::Remember(what)) = keep(&rest) {
            return Some(Local::RememberHere(what));
        }
    }
    if let Some(what) = words
        .after_any(&[
            "sunu hatirla",
            "bunu hatirla",
            "aklinda tut",
            "sunu aklinda tut",
            "unutma",
            "sunu unutma",
            "remember that",
            "remember",
        ])
        .or_else(|| words.before_any(&["aklinda tut", "bunu hatirla"]))
    {
        return sites::told(&what).or_else(|| some(what).map(Local::Remember));
    }
    if let Some(what) = words
        .after_any(&["sunu unut", "forget that", "forget about", "forget"])
        .or_else(|| words.before("unut"))
    {
        return some(what).map(Local::Forget);
    }
    if let Some(name) = words
        .after_any(&["bunu", "bu yaptigini", "son komutu"])
        .and_then(|w| w.before_any(&["rutini olarak kaydet", "adiyla kaydet", "rutini yap"]))
        .or_else(|| {
            words.after_any(&[
                "save this as routine",
                "save that as routine",
                "save that as",
                "save this routine as",
            ])
        })
    {
        return some(name).map(Local::SaveRoutine);
    }
    if let Some(name) = words
        .after_any(&[
            "ogren",
            "sunu ogren",
            "teach you",
            "let me teach you",
            "watch me",
            "learn",
        ])
        .or_else(|| {
            words
                .after("sana")?
                .before_any(&["ogretecegim", "ogreteyim"])
        })
    {
        return some(name).map(Local::Learn);
    }
    None
}

/// `example.com`, or `example nokta com`.
fn address(words: &Words) -> Option<String> {
    let joined = words.joined().replace(" nokta ", ".").replace(" dot ", ".");
    let name = joined.split('\'').next().unwrap_or_default();
    if name.contains(' ') {
        return None;
    }
    let schemes = ["https://", "http://"];
    let scheme = schemes.into_iter().find(|s| name.starts_with(s));
    let name = &name[scheme.map_or(0, str::len)..];
    let host = name.split('/').next()?;
    // Behind the host capital letters count.
    let typed = words.raw.first()?.trim_matches(EDGE);
    let typed = typed.split(['\'', '’', '‘', '`']).next()?;
    let typed = typed.split_once("://").map_or(typed, |(_, rest)| rest);
    let path = match words.len() {
        1 => &typed[typed.find('/').unwrap_or(typed.len())..],
        _ => &name[host.len()..],
    };
    if let Some(scheme) = scheme {
        return (!host.is_empty()).then(|| format!("{scheme}{host}{path}"));
    }
    let (left, end) = host.rsplit_once('.')?;
    const ENDS: [&str; 16] = [
        "com", "org", "net", "io", "dev", "ai", "tr", "app", "co", "tv", "gov", "edu", "me", "uk",
        "de", "eu",
    ];
    let fits = !left.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && ENDS.contains(&end);
    fits.then(|| format!("https://{host}{path}"))
}

/// Words that make an `open` more than the name of an app: which one is meant takes a look.
const NOT_A_NAME: &[&str] = &[
    "son",
    "ilk",
    "yeni",
    "bir",
    "the",
    "a",
    "an",
    "last",
    "first",
    "latest",
    "new",
    "my",
    "su",
    "bu",
    "o",
    "this",
    "that",
    "dosyayi",
    "file",
    "folder",
    "maili",
    "epostayi",
    "e-postayi",
    "mesaji",
    "email",
    "message",
    "videoyu",
    "video",
    "sayfayi",
    "linki",
    "link",
    "sekmeyi",
    "ayarini",
    "in",
    "with",
    "ile",
    "icinde",
    "deki",
    "daki",
    "and",
    "ve",
];

fn open(words: &Words) -> Option<Local> {
    let switch = words
        .before_any(&[
            "penceresine gec",
            "uygulamasina gec",
            "gec",
            "penceresine don",
        ])
        .or_else(|| words.after_any(&["switch to the", "switch to", "go to the window"]));
    let opened = words
        .before_any(&[
            "uygulamasini ac",
            "programini ac",
            "sitesini ac",
            "ac",
            "baslat",
        ])
        .or_else(|| words.after_any(&["open up", "open the", "open", "launch", "start"]));
    let (rest, switching) = match (switch, opened) {
        (Some(rest), _) => (rest, true),
        (_, Some(rest)) => (rest, false),
        _ => return None,
    };
    if rest.is_empty() || rest.len() > 4 {
        return None;
    }
    // A speech model may write the ending as a word: `Not defteri ni aç`.
    let rest = rest
        .before_any(&["yi", "yu", "ni", "nu"])
        .filter(|name| !name.is_empty())
        .unwrap_or(rest);
    if rest
        .folded
        .iter()
        .any(|word| NOT_A_NAME.contains(&word.as_str()))
    {
        return None;
    }
    let names = names(&rest.joined());
    if switching {
        return Some(Local::Switch(names));
    }
    // A site was looked for before ([`sites::go`]).
    Some(Local::Open { names, url: None })
}

fn point(words: &Words) -> Option<Local> {
    let rest = words
        .before_any(&["nerede goster", "nerede", "nerde", "goster nerede"])
        .or_else(|| {
            words.after_any(&[
                "show me where the",
                "show me where",
                "where is the",
                "where is",
                "where's the",
                "point at the",
                "point at",
            ])
        })?;
    let rest = rest.before("is").unwrap_or(rest);
    target(&rest).map(Local::PointAt)
}

/// Words that ask for something to be written, not typed as said, with their folded endings below.
const COMPOSE: &[&str] = &[
    "mail",
    "eposta",
    "e-posta",
    "mesaj",
    "ileti",
    "mektup",
    "mektub",
    "siir",
    "kod",
    "hikaye",
    "oyku",
    "rapor",
    "liste",
    "cevap",
    "cevab",
    "yanit",
    "ozet",
    "metin",
    "metn",
    "yazi",
    "makale",
    "arastirma",
    "belge",
    "dokuman",
    "dosya",
    "not",
    "yorum",
    "aciklama",
    "tanitim",
    "plan",
    "program",
    "odev",
    "sunum",
    "gonderi",
    "tweet",
    "baslik",
    "cumle",
    "paragraf",
    "formul",
    "fonksiyon",
    "script",
    "sorgu",
    "test",
    "dilekce",
    "teklif",
    "tutanak",
    "duyuru",
    "davet",
    "davetiye",
    "ozgecmis",
    "blog",
    "bana",
    "ona",
    "tane",
    "hakkinda",
    "email",
    "letter",
    "poem",
    "about",
    "summary",
    "reply",
    "report",
];

/// Endings such a word takes: `raporu`, `özetini`, `belgesi`, `mesajları`.
const ENDINGS: &[&str] = &[
    "", "i", "u", "si", "su", "yi", "yu", "ini", "unu", "sini", "sunu", "ler", "lar", "leri",
    "lari",
];

/// Whether "… yaz" asks for a text to be thought up. When in doubt it does: the model can still type
/// the words, but words that were typed are in somebody's document.
fn composes(words: &Words) -> bool {
    let named = words.folded.iter().any(|word| {
        let word = word.split('\'').next().unwrap_or_default();
        COMPOSE.iter().any(|stem| {
            word.strip_prefix(stem)
                .is_some_and(|ending| ENDINGS.contains(&ending))
        })
    });
    // "kısa bir teşekkür", "uzun bir karşılaştırma": one of something, at the end.
    let one_of = words
        .folded
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|word| word == "bir");
    named || one_of
}

/// The text after `şunu yaz` or `type`, to be typed as it was said.
fn typed_after(words: &Words) -> Option<Words> {
    words.after_any(&[
        "sunu yaz",
        "buraya sunu yaz",
        "aynen yaz",
        "yaz",
        "type in",
        "type",
        "yaziyorum",
    ])
}

/// The words before `yaz`, when that is where it was said.
fn typed_before(words: &Words) -> Option<Words> {
    if typed_after(words).is_some() {
        return None;
    }
    words.before_any(&["yaz", "diye yaz", "yaz buraya"])
}

fn type_text(words: &Words) -> Option<Local> {
    let typed = match typed_after(words) {
        Some(rest) => rest,
        None => {
            let rest = typed_before(words)?;
            let rest = rest.before("diye").unwrap_or(rest);
            let rest = rest.after("buraya").unwrap_or(rest);
            if composes(&rest) || rest.len() > 14 {
                return None;
            }
            rest
        }
    };
    let text = typed.text();
    (!text.is_empty())
        .then(|| json!({ "do": "type", "text": text }))
        .and_then(act)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Option<Command> {
        read(text, &Moment::default())
    }

    fn one(text: &str) -> Local {
        match said(text) {
            Some(Command::Do(mut steps)) if steps.len() == 1 => steps.remove(0),
            other => panic!("{text}: {other:?}"),
        }
    }

    fn acted(text: &str) -> Value {
        match one(text) {
            Local::Act(step) => step,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn stop_and_answers_are_understood_in_both_languages() {
        for (text, command) in [
            ("Dur!", Command::Stop),
            ("iptal et", Command::Stop),
            ("Vazgeç.", Command::Stop),
            ("stop", Command::Stop),
            ("Bekle", Command::Pause),
            ("devam et", Command::Resume),
            ("Evet", Command::Yes),
            ("Tamam lütfen", Command::Yes),
            ("go ahead", Command::Yes),
            ("Hayır.", Command::No),
            ("Dikte başlat", Command::Dictate),
            ("yeni konuşma", Command::NewConversation),
            ("Kendini kapat.", Command::Close),
            ("Kendini kapatır mısın?", Command::Close),
            ("kendini kapatabilirsin", Command::Close),
            ("Sesle kontrolü kapat", Command::Close),
            ("Sesli komutu kapat", Command::Close),
            ("Kapan artık", Command::Close),
            ("close yourself", Command::Close),
            // As a speech model wrote `kendini kapat`.
            ("Canon kapat.", Command::Close),
            ("Kendini kapar.", Command::Close),
            ("Kendine kabat.", Command::Close),
            ("Kendi ne kabahat.", Command::Close),
        ] {
            assert_eq!(said(text), Some(command), "{text}");
        }
        assert_eq!(said("müziği durdur ve dur"), None);
        for other in [
            "kendini kapatma",
            "kendini kapattı",
            "Canon'u kapat",
            "kanalı kapat",
            "sesi kapat",
            "pencereyi kapat",
            "Chrome'u kapat",
            "kendini kontrol et",
        ] {
            assert_ne!(said(other), Some(Command::Close), "{other}");
        }
    }

    #[test]
    fn apps_and_sites_open_by_name_whatever_their_ending() {
        for text in [
            "Not Defteri'ni aç",
            "not defterini aç.",
            "Lütfen Not Defterini açar mısın?",
            "Not defteri ni aç.",
        ] {
            let Local::Open { names, .. } = one(text) else {
                panic!("{text}")
            };
            assert!(names.contains(&"not defteri".to_owned()), "{names:?}");
        }
        let Local::Open { names, url } = one("open YouTube") else {
            panic!()
        };
        assert_eq!(names[0], "youtube");
        assert_eq!(url.as_deref(), Some("https://www.youtube.com/"));
        assert_eq!(acted("example.com'u aç")["url"], "https://example.com");
        assert_eq!(acted("example nokta com aç")["url"], "https://example.com");
        // Which one is meant takes a look at the screen.
        for text in [
            "son maili aç",
            "open the last email",
            "yeni bir belge aç",
            "open the file on the left side of it",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
        assert!(matches!(one("Chrome'a geç"), Local::Switch(names) if names[0] == "chrome"));
    }

    #[test]
    fn what_is_typed_keeps_its_letters() {
        assert_eq!(acted("Şunu yaz: Merhaba Dünya!")["text"], "Merhaba Dünya!");
        assert_eq!(acted("merhaba nasılsın yaz")["text"], "merhaba nasılsın");
        assert_eq!(acted("type Hello, World")["text"], "Hello, World");
        assert_eq!(
            acted("yarın bir toplantım var yaz")["text"],
            "yarın bir toplantım var"
        );
        assert_eq!(acted("şunu yaz: haftalık rapor")["text"], "haftalık rapor");
        for text in [
            "Ahmet'e bir mail yaz",
            "bana kısa bir şiir yaz",
            "bunun için uzun bir araştırma yaz",
            "toplantının özetini yaz",
            "haftalık raporu yaz",
            "kısa bir teşekkür yaz",
            "write an email to Sam",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    #[test]
    fn several_commands_run_in_order_only_when_all_are_understood() {
        let Some(Command::Do(steps)) = said("Not Defteri'ni aç ve merhaba yaz ve enter'a bas")
        else {
            panic!()
        };
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1], Local::Act(json!({"do":"type","text":"merhaba"})));
        assert_eq!(said("Not Defteri'ni aç ve dünkü toplantıyı özetle"), None);
        // Words with `and` in them are still one text.
        assert_eq!(acted("type salt and pepper")["text"], "salt and pepper");
    }

    #[test]
    fn sentences_are_commands_of_their_own_and_one_heard_twice_runs_once() {
        for text in [
            "Not defteri aç. Not defteri aç.",
            "Not Defteri'ni aç. Not defterini aç.",
        ] {
            assert!(matches!(one(text), Local::Open { .. }), "{text}");
        }
        let Some(Command::Do(steps)) = said("Not defterini aç. Merhaba yaz. Enter'a bas.") else {
            panic!()
        };
        assert_eq!(steps.len(), 3, "{steps:?}");
        assert_eq!(steps[1], Local::Act(json!({"do":"type","text":"Merhaba"})));
        // Twice may be meant.
        let Some(Command::Do(steps)) = said("Aşağı kaydır. Aşağı kaydır.") else {
            panic!()
        };
        assert_eq!(steps.len(), 2);
        // A text with sentences in it is one text.
        for (text, typed) in [
            (
                "Merhaba, adım Serkan. Nasılsınız yaz.",
                "Merhaba, adım Serkan. Nasılsınız",
            ),
            (
                "Şunu yaz: Merhaba. Not defterini aç.",
                "Merhaba. Not defterini aç",
            ),
        ] {
            assert_eq!(acted(text)["text"], typed);
        }
        assert_eq!(said("Not defterini aç. Dünkü toplantıyı özetle."), None);
    }

    #[test]
    fn only_text_and_names_depend_on_the_language_they_were_heard_in() {
        for text in ["not defterini aç", "aşağı kaydır", "dur", "enter'a bas"] {
            assert!(said(text).unwrap().holds_no_text(), "{text}");
        }
        for text in [
            "merhaba yaz",
            "Gönder düğmesine tıkla",
            "google'da hava durumunu ara",
            "not defterini aç ve merhaba yaz",
        ] {
            assert!(!said(text).unwrap().holds_no_text(), "{text}");
        }
        assert!(ends_in_type("Nasılsınız yaz?") && ends_in_type("nasılsın yazar mısın"));
        assert!(!ends_in_type("yaz") && !ends_in_type("şunu yaz: merhaba"));
    }

    #[test]
    fn clicks_go_to_a_place_a_name_or_a_number() {
        assert_eq!(acted("buraya tıkla"), json!({"do":"click"}));
        assert_eq!(acted("double click"), json!({"do":"double_click"}));
        assert!(
            matches!(one("Gönder düğmesine tıkla"), Local::Click { names, click: "click" } if names[0] == "gonder")
        );
        assert!(
            matches!(one("Gönder'e tıkla"), Local::Click { names, .. } if names[0] == "gonder")
        );
        assert!(
            matches!(one("click the Save button"), Local::Click { names, .. } if names[0] == "save")
        );
        assert!(
            matches!(one("Resim'e sağ tıkla"), Local::Click { names, click: "right_click" } if names[0] == "resim")
        );
        assert_eq!(one("5 numaraya tıkla"), Local::Number(5, "click"));
        assert_eq!(one("click number twenty three"), Local::Number(23, "click"));
        for (text, key) in [
            ("7 tuşuna bas", "7"),
            ("press five", "5"),
            ("Press 5.", "5"),
            ("5'e bas", "5"),
            ("press the B key", "b"),
        ] {
            assert_eq!(
                one(text),
                Local::Act(json!({"do":"keys","keys":key,"times":1})),
                "{text}"
            );
        }
        assert_eq!(
            one("press enter"),
            Local::Act(json!({"do":"keys","keys":"enter","times":1}))
        );
        let numbered = Moment {
            numbered: true,
            ..Default::default()
        };
        assert_eq!(
            read("on iki", &numbered),
            Some(Command::Do(vec![Local::Number(12, "click")]))
        );
        assert_eq!(said("on iki"), None);
    }

    #[test]
    fn scrolling_searching_and_keys() {
        assert_eq!(acted("aşağı kaydır")["direction"], "down");
        assert_eq!(acted("scroll up a bit")["amount"], 3);
        assert_eq!(acted("biraz aşağı in")["amount"], 3);
        assert_eq!(
            acted("Google'da istanbul hava durumu ara")["url"],
            "https://www.google.com/search?q=istanbul%20hava%20durumu"
        );
        assert!(acted("search YouTube for lo-fi")["url"]
            .as_str()
            .unwrap()
            .ends_with("search_query=lo-fi"));
        assert_eq!(acted("sesi kıs")["times"], 5);
        assert_eq!(acted("yeni sekme aç")["keys"], "ctrl+t");
        assert_eq!(acted("pencereyi kapat")["command"], "close");
        assert_eq!(one("10 saniye ekranı kaydet"), Local::Record(10.0));
        for (text, seconds) in [
            ("5 saniye bekle", 5.0),
            ("wait three seconds", 3.0),
            ("2 dakika bekle", 120.0),
        ] {
            let wait = json!({ "do": "wait", "seconds": seconds });
            assert_eq!(one(text), Local::Act(wait), "{text}");
        }
        assert_eq!(one("tekrar"), Local::Repeat);
    }

    #[test]
    fn dictation_types_everything_but_its_own_end() {
        let dictating = Moment {
            dictating: true,
            ..Default::default()
        };
        assert_eq!(read("dur", &dictating), None);
        assert_eq!(
            read("Dikteyi bitir.", &dictating),
            Some(Command::StopDictation)
        );
    }

    #[test]
    fn telling_when_something_happens() {
        for (text, what) in [
            ("İndirme bitince haber ver.", "İndirme bitince"),
            (
                "Yeni bir mail geldiği zaman bana söyle",
                "Yeni bir mail geldiği zaman",
            ),
            ("derleme bittiğinde bana haber ver", "derleme bittiğinde"),
            ("Tell me when the build is done", "the build is done"),
            ("let me know when Ayşe answers", "Ayşe answers"),
        ] {
            assert_eq!(one(text), Local::Watch(what.into()), "{text}");
        }
        assert_eq!(one("izlemeyi bırak"), Local::StopWatching);
        // Something to tell somebody is not something to wait for.
        assert_ne!(
            said("Ahmet'e geleceğimi söyle"),
            Some(Command::Do(vec![Local::Watch("Ahmet'e geleceğimi".into())]))
        );
        assert_eq!(said("tell me what this is"), None);
    }

    #[test]
    fn one_window_an_own_browser_a_check_and_the_answer() {
        assert_eq!(one("Sadece bu pencereyi kullan"), Local::OneWindow(true));
        assert_eq!(one("use all windows"), Local::OneWindow(false));
        assert_eq!(one("kendini kontrol et"), Local::Check);
        assert_eq!(one("yanıtı kopyala"), Local::CopyAnswer);
        assert_eq!(one("type the answer"), Local::TypeAnswer);
        assert_eq!(one("özeti kopyala"), Local::CopyCard);
        assert_eq!(one("Kartı kapat."), Local::CloseCard);
        assert_eq!(one("close the summary"), Local::CloseCard);
        assert_eq!(one("ayrı tarayıcı aç"), Local::OwnBrowser(None));
        for (text, url) in [
            ("ayrı tarayıcıda YouTube'u aç", "https://www.youtube.com/"),
            ("example.com'u ayrı tarayıcıda aç", "https://example.com"),
            ("open github in a separate browser", "https://github.com/"),
        ] {
            assert_eq!(one(text), Local::OwnBrowser(Some(url.into())), "{text}");
        }
    }

    #[test]
    fn a_routine_runs_by_a_name_of_any_words() {
        for name in ["Salzburg'da yaramaz çocuklar", "Ayşe’ye yaz ve gönder"] {
            let moment = Moment {
                routines: vec![name.into()],
                ..Moment::default()
            };
            assert_eq!(
                read(&format!("{name}."), &moment),
                Some(Command::Do(vec![Local::RunRoutine(
                    name.into(),
                    String::new()
                )])),
                "{name}"
            );
        }
    }

    #[test]
    fn a_routine_with_a_blank_takes_the_words_after_its_name() {
        let moment = Moment {
            routines: vec!["Not al".into()],
            open_routines: vec!["Not al".into()],
            ..Moment::default()
        };
        assert_eq!(
            read("Not al: süt ve ekmek al.", &moment),
            Some(Command::Do(vec![Local::RunRoutine(
                "Not al".into(),
                "süt ve ekmek al".into()
            )]))
        );
    }

    #[test]
    fn memory_and_routines() {
        assert_eq!(
            one("Şunu hatırla: varsayılan tarayıcım Edge"),
            Local::Remember("varsayılan tarayıcım Edge".into())
        );
        assert_eq!(
            one("bunu sabah rutini olarak kaydet"),
            Local::SaveRoutine("sabah".into())
        );
        assert_eq!(
            one("learn weekly report"),
            Local::Learn("weekly report".into())
        );
        let known = Moment {
            routines: vec!["Sabah".into()],
            ..Default::default()
        };
        assert_eq!(
            read("sabah rutinini çalıştır", &known),
            Some(Command::Do(vec![Local::RunRoutine(
                "Sabah".into(),
                String::new()
            )]))
        );
        assert_eq!(
            said("Sonra takvimi aç"),
            Some(Command::Later("takvimi aç".into()))
        );
    }

    #[test]
    fn a_question_or_a_task_is_the_models() {
        for text in [
            "ekranda ne yazıyor",
            "bu hatayı düzelt",
            "what does this mean",
            "yarın saat üçe toplantı ekle",
            "rename the layer to background",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }
}
