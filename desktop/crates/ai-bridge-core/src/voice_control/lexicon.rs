//! The English words that people who make software say in Turkish sentences, and what becomes of them
//! when they are heard: a speech model writes `metirmost` for `Mattermost` and `anriyel encin` for
//! `Unreal Engine`. Each word is here with how it sounds, spelled the Turkish way; what was heard and
//! sounds enough like one is written as the word.
//!
//! A word that sounds like a Turkish one is left out (`branch` is heard as `branş`, `bug` as `bağ`,
//! `build it` as `bildi`): what the user said must never turn into something else.

use super::grammar::fold;
use std::sync::LazyLock;

/// A word as it is written, and how it sounds; several ways with `|` between them.
const WORDS: &[(&str, &str)] = &[
    // Mail, talk and meetings.
    ("Mattermost", "metirmost|matırmost|metırmos"),
    ("Outlook", "autluk|avutluk|avluk|altluk"),
    ("Skype", "skayp|iskayp"),
    ("Slack", "slek|sılek"),
    ("Teams", "tims"),
    ("Discord", "diskort|diskord"),
    ("Telegram", "telegram"),
    ("WhatsApp", "vatsap|votsap|vatsep"),
    ("LinkedIn", "linkdin|linktin"),
    ("mail", "meyl"),
    ("e-mail", "imeyl"),
    ("Gmail", "cimeyl"),
    ("inbox", "inboks"),
    ("chat", "çet"),
    ("channel", "çenıl"),
    ("thread", "tıred"),
    ("feedback", "fidbek"),
    ("deadline", "dedlayn"),
    ("daily", "deyli"),
    ("stand-up", "stendap"),
    ("screenshot", "skrinşot|sikrinşot|skrinşat"),
    // Browsers and the web.
    ("Chrome", "krom|kırom|kroum"),
    ("Brave", "breyv|bıreyv|breyf"),
    ("Firefox", "fayırfoks|fayrfoks|fayerfoks"),
    ("Safari", "safari"),
    ("YouTube", "yutub|yutyub"),
    ("Google", "gugıl|gugul"),
    ("Google Drive", "gugıl drayv"),
    ("Stack Overflow", "stek overflov|stek ovırflov"),
    ("ChatGPT", "çet cipiti|çet ci pi ti"),
    ("Claude", "klod|kloud"),
    ("Copilot", "kopaylıt|kopaylot"),
    ("Gemini", "ceminay"),
    ("browser", "bravzır|brauzır"),
    ("localhost", "lokalhost"),
    // Office.
    ("Excel", "eksel|iksel"),
    ("PowerPoint", "pavırpoint|pauırpoynt|pavır poynt"),
    ("OneNote", "vannot|van nout"),
    ("OneDrive", "vandrayv|van drayv"),
    ("SharePoint", "şerpoynt|şeyrpoynt"),
    ("Power BI", "pavır bi ay"),
    ("Dropbox", "dropboks|dıropboks"),
    ("Notion", "noşın|nouşın"),
    ("Spotify", "spotifay|sıpotifay|ispotifay"),
    // Making software.
    (
        "Visual Studio",
        "vijuıl stüdyo|vizual stüdyo|viculıl stüdyo",
    ),
    ("Visual Studio Code", "vijuıl stüdyo kod|vizual stüdyo kod"),
    ("VS Code", "vi es kod"),
    ("IntelliJ", "intelicey|inteliçey"),
    (
        "IntelliJ IDEA",
        "intelicey aydia|intelicey idea|inteli j idea|intel gidi|intel gidi h|intel cidi",
    ),
    ("PyCharm", "payçarm"),
    ("WebStorm", "vebstorm"),
    ("Android Studio", "endroyd stüdyo|android stüdyo"),
    ("Eclipse", "eklips|iklips"),
    ("Cursor", "körsır|kursır"),
    ("Notepad", "notped|noutped"),
    ("Skydive", "skaydayv|skaydayf|skaydiv|spaydi|spidy"),
    ("PowerShell", "pavırşel|pauırşel"),
    ("Git Bash", "git beş"),
    ("GitHub", "githab"),
    ("GitLab", "gitleb"),
    ("Bitbucket", "bitbakıt|bitbaket"),
    ("Jira", "cira|ciıra"),
    ("Confluence", "konfluıns|konfluens"),
    ("Jenkins", "cenkins"),
    ("Docker", "dokır|dakır"),
    ("Kubernetes", "kubernetis|kubernıtis"),
    ("Postman", "postmen|poustmen"),
    ("Swagger", "svegır|sıvegır"),
    ("Grafana", "grafana"),
    ("DBeaver", "dibivır|di bivır"),
    ("PostgreSQL", "postgre es kü el|postgreskuel"),
    ("MySQL", "may es kü el|mayeskuel"),
    ("SQL", "eskuel|es kü el|sikuel"),
    ("MongoDB", "mongo dibi|mongo di bi"),
    ("Elasticsearch", "ilastik sörç|elastik sörç"),
    ("Linux", "linuks"),
    ("Python", "paytın|payton"),
    ("JavaScript", "cavaskript|cava skript"),
    ("TypeScript", "taypskript|tayp skript"),
    ("React", "riekt|riyekt"),
    ("Angular", "engülır|engulır"),
    ("Node.js", "nod cey es|noud cey es"),
    ("Spring Boot", "spring but|sipring but"),
    ("JSON", "ceysın|ceyson"),
    ("API", "eypiay|ey pi ay"),
    ("commit", "kommit|komit"),
    ("merge", "mörc|mörç"),
    ("merge request", "mörc rikuest|mörç rikuest"),
    ("pull request", "pul rikuest|pul rikuvest"),
    ("push", "puş"),
    ("rebase", "ribeyz|ribeys"),
    ("repository", "ripozitori|repozitori"),
    ("deploy", "diploy|deploy"),
    ("release", "rilis|riliz"),
    ("rollback", "rolbek|roulbek"),
    ("backend", "bekend|bek end"),
    ("frontend", "frontend|fırontend"),
    ("framework", "freymvörk|fıreymvörk"),
    ("workflow", "vörkflov"),
    ("pipeline", "payplayn"),
    ("workspace", "vörkspeys"),
    ("component", "kompounent"),
    ("server", "sörvır|servır"),
    ("client", "klayınt|kılayınt"),
    ("database", "deytabeys|databeys"),
    ("query", "kueri|kuveri"),
    ("endpoint", "endpoynt|end poynt"),
    ("request", "rikuest|rikuvest"),
    ("response", "rispons"),
    ("token", "tokın|toukın"),
    ("logout", "logaut"),
    ("debug", "dibag"),
    ("issue", "işyu"),
    ("backlog", "beklog"),
    ("review", "rivyu|riviyu"),
    ("code review", "kod rivyu|koud rivyu"),
    ("feature", "fiçır|fiyçır"),
    ("bugfix", "bagfiks"),
    ("hotfix", "hatfiks|hotfiks"),
    ("refactor", "rifektır|rifaktör"),
    ("unit test", "yunit test"),
    ("staging", "steycing"),
    ("production", "prodakşın|pırodakşın"),
    ("environment", "envayrınmınt|envayrımınt"),
    ("interface", "intırfeys"),
    ("library", "laybreri|laybrıri"),
    ("package", "pekıc"),
    ("script", "skript|sikript"),
    ("software", "softveyr|softver"),
    ("hardware", "hardveyr|hardver"),
    // Files and screens.
    ("file", "fayl"),
    ("folder", "foldır|fouldır"),
    ("download", "davnlod|daunloud"),
    ("upload", "aplod|aploud"),
    ("update", "apdeyt"),
    ("dashboard", "deşbord|deşbort"),
    ("layout", "leyaut|leyavut"),
    ("template", "templeyt"),
    ("desktop", "desktap"),
    // Design and games.
    ("design", "dizayn|dızayn"),
    ("designer", "dizaynır"),
    (
        "Unreal Engine",
        "anriıl encin|anriyel encin|anril encin|unreal encin",
    ),
    ("Unreal", "anriıl|anriyel"),
    ("Unity", "yuniti"),
    ("Blender", "blendır"),
    ("Photoshop", "fotoşop|fotoşap"),
    ("Illustrator", "ilüstreytır|ilastreytır"),
    ("After Effects", "aftır efekts|aftır efekt"),
    ("Premiere", "premiyer|primiyer"),
    ("InDesign", "indizayn"),
    ("render", "rendır"),
];

/// What a Turkish ending is made of, folded: one of each at most, in this order.
const ENDINGS: [&[&str]; 3] = [
    &["ler", "lar"],
    &[
        "imiz", "umuz", "iniz", "unuz", "im", "um", "in", "un", "si", "su", "i", "u",
    ],
    &[
        "yi", "yu", "ni", "nu", "i", "u", "ye", "ya", "ne", "na", "e", "a", "nde", "nda", "de",
        "da", "te", "ta", "nden", "ndan", "den", "dan", "ten", "tan", "nin", "nun", "in", "un",
        "yle", "yla", "le", "la",
    ],
];

/// Turkish words that one of ours and an ending would make, or that one of ours begins like: `yeni test`
/// is no `unit test`.
const TURKISH: [&str; 3] = ["komite", "yeni", "bayt"];

/// The most words a model makes of one name: `alt lukku`, `vi es kod`.
const MOST_WORDS: usize = 4;
/// What letters that differ cost: two vowels that are close, two letters that sound alike, a letter
/// that is easily missed, two other vowels, and any other two.
const CLOSE: usize = 7;
const ALIKE: usize = 8;
const FAINT: usize = 10;
const VOWELS: usize = 12;
const OTHER: usize = 20;

struct Word {
    written: String,
    sounds: Vec<u8>,
    /// How many words it is when it is said.
    said: usize,
}

static KNOWN: LazyLock<Vec<Word>> = LazyLock::new(|| {
    let words = WORDS.iter().flat_map(|(written, said)| {
        said.split('|').map(|said| Word {
            written: (*written).to_owned(),
            sounds: sounds(said),
            said: said.split(' ').count(),
        })
    });
    words.collect()
});

/// The letters that are heard: no accents, no double ones, `x` as the two sounds it is. `ş` and `ç` are
/// `S` and `C`: `puş` is no `pus`.
fn sounds(text: &str) -> Vec<u8> {
    let mut heard: Vec<u8> = Vec::with_capacity(text.len());
    let text: String = text
        .chars()
        .map(|c| match c {
            'ş' | 'Ş' => "S".to_owned(),
            'ç' | 'Ç' => "C".to_owned(),
            c => fold(&c.to_string()),
        })
        .collect();
    for letter in text.bytes().filter(u8::is_ascii_alphanumeric) {
        let letters: &[u8] = match letter {
            b'w' => b"v",
            b'q' => b"k",
            b'x' => b"ks",
            _ => &[letter],
        };
        for letter in letters {
            if heard.last() != Some(letter) {
                heard.push(*letter);
            }
        }
    }
    heard
}

fn is_vowel(letter: u8) -> bool {
    matches!(letter, b'a' | b'e' | b'i' | b'o' | b'u')
}

fn differ(a: u8, b: u8) -> usize {
    let both = |of: &[&[u8]]| of.iter().any(|of| of.contains(&a) && of.contains(&b));
    match a == b {
        true => 0,
        _ if both(&[b"ie", b"ea", b"ou"]) => CLOSE,
        _ if is_vowel(a) && is_vowel(b) => VOWELS,
        _ if both(&[b"bp", b"dt", b"gk", b"vf", b"sz", b"sS", b"cCjS", b"mn"]) => ALIKE,
        _ => OTHER,
    }
}

fn missing(letter: u8) -> usize {
    match letter {
        b'h' | b'g' | b'y' => FAINT,
        _ if is_vowel(letter) => FAINT,
        _ => OTHER,
    }
}

/// How far what was heard is from how a word sounds, in hundredths of the longer one.
fn apart(heard: &[u8], word: &[u8]) -> usize {
    let mut row: Vec<usize> = vec![0];
    for letter in word {
        row.push(row[row.len() - 1] + missing(*letter));
    }
    for a in heard {
        let mut before = row[0];
        row[0] += missing(*a);
        for (at, b) in word.iter().enumerate() {
            let change = before + differ(*a, *b);
            before = row[at + 1];
            row[at + 1] = change.min(before + missing(*a)).min(row[at] + missing(*b));
        }
    }
    row[word.len()] * 100 / (OTHER * heard.len().max(word.len()).max(1))
}

/// How far from a word of so many sounds another may be: a short one with one sound changed is a word
/// of its own.
fn most_apart(sounds: usize) -> usize {
    match sounds {
        0..=5 => 0,
        6 => 6,
        7 | 8 => 12,
        _ => 15,
    }
}

/// A piece of the text: what stands before and behind the letters is kept as it is.
struct Piece<'a> {
    before: &'a str,
    word: &'a str,
    behind: &'a str,
}

fn piece(text: &str) -> Piece<'_> {
    let letters = |c: char| c.is_alphanumeric();
    let from = text.find(letters).unwrap_or(text.len());
    let to = text
        .char_indices()
        .rfind(|(_, c)| letters(*c))
        .map_or(from, |(at, c)| at + c.len_utf8());
    Piece {
        before: &text[..from],
        word: &text[from..to],
        behind: &text[to..],
    }
}

const APOSTROPHES: [char; 4] = ['\'', '’', '‘', '`'];

/// Whether folded letters are a Turkish ending, made of what is left of [`ENDINGS`].
fn is_ending(letters: &str, parts: &[&[&str]]) -> bool {
    letters.is_empty()
        || parts.iter().enumerate().any(|(at, part)| {
            part.iter().any(|part| {
                letters
                    .strip_prefix(part)
                    .is_some_and(|rest| is_ending(rest, &parts[at + 1..]))
            })
        })
}

/// The ways to take an ending off a word that keep `least` letters of it: the word and the ending.
fn endings(word: &str, least: usize) -> Vec<(&str, &str)> {
    if let Some(at) = word.find(APOSTROPHES) {
        return vec![(&word[..at], word[at..].trim_start_matches(APOSTROPHES))];
    }
    let mut ways = vec![(word, "")];
    let long = word.chars().count();
    for (at, (from, _)) in word.char_indices().enumerate() {
        if at >= least && long - at <= 9 && is_ending(&fold(&word[from..]), &ENDINGS) {
            ways.push((&word[..from], &word[from..]));
        }
    }
    ways
}

struct Found<'a> {
    written: &'a str,
    ending: &'a str,
    words: usize,
    apart: usize,
    sounds: usize,
}

/// Whether a word is made of letters alone, but for an apostrophe or a hyphen: not a path or an address.
fn is_plain(word: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || c == '-' || APOSTROPHES.contains(&c);
    !word.is_empty() && word.chars().all(plain)
}

/// The word that the first of `pieces` begin with, if they sound like one.
fn begins<'a>(pieces: &[Piece<'a>], known: &[&'a [Word]]) -> Option<Found<'a>> {
    let mut best: Option<Found> = None;
    let mut before = Vec::new();
    for (at, last) in pieces.iter().take(MOST_WORDS).enumerate() {
        // A name does not go on behind a comma, nor over a word that has none of its own.
        if !is_plain(last.word) || (at > 0 && !last.before.is_empty()) {
            break;
        }
        // Of a single word enough must stay to know it by.
        for (stem, ending) in endings(last.word, if at == 0 { 4 } else { 2 }) {
            let mut heard = before.clone();
            for letter in sounds(stem) {
                if heard.last() != Some(&letter) {
                    heard.push(letter);
                }
            }
            for word in known.iter().copied().flatten() {
                let long = word.sounds.len();
                // One word in pieces has to be nearer: the pieces are words too.
                let most = most_apart(long) / if at + 1 > word.said { 2 } else { 1 };
                let longer = heard.len().max(long);
                let least = heard.len().abs_diff(long) * FAINT * 100 / (OTHER * longer);
                if heard.is_empty() || least > most || differ(heard[0], word.sounds[0]) == OTHER {
                    continue;
                }
                let apart = apart(&heard, &word.sounds);
                let better = best.as_ref().is_none_or(|best| {
                    (long, best.apart, best.ending.len()) > (best.sounds, apart, ending.len())
                });
                // `pull requests` is right as it is, `Intelli J IDEA` is not.
                let right = || {
                    let plain = |text: &str| fold(text).replace([' ', '-'], "");
                    let written = plain(&word.written);
                    let said: String = pieces[..at].iter().map(|p| p.word).collect();
                    let in_pieces = at + 1 > word.written.split(' ').count()
                        && plain(&format!("{said}{stem}")) == written;
                    !in_pieces && plain(&format!("{said}{}", last.word)).starts_with(&written)
                };
                if apart <= most && better && !right() {
                    best = Some(Found {
                        written: &word.written,
                        ending,
                        words: at + 1,
                        apart,
                        sounds: long,
                    });
                }
            }
        }
        if !last.behind.is_empty() || last.word.contains(APOSTROPHES) {
            break;
        }
        for letter in sounds(last.word) {
            if before.last() != Some(&letter) {
                before.push(letter);
            }
        }
    }
    best
}

/// How the name of a program sounds to somebody who reads English, near enough.
fn as_read(name: &str) -> Vec<u8> {
    let mut name = fold(name);
    for (written, said) in [
        ("ph", "f"),
        ("th", "t"),
        ("sh", "s"),
        ("ch", "c"),
        ("ck", "k"),
        ("oo", "u"),
        ("ee", "i"),
        ("ca", "ka"),
        ("co", "ko"),
        ("cu", "ku"),
        ("cl", "kl"),
        ("cr", "kr"),
        ("ct", "kt"),
    ] {
        name = name.replace(written, said);
    }
    sounds(&name)
}

/// `text` with the words that were heard as something else written as they are spelled. `programs` are
/// the names of the programs that are here: they may be misheard too.
pub fn spell(text: &str, programs: &[String]) -> String {
    let here: Vec<Word> = programs
        .iter()
        .map(|name| Word {
            written: name.clone(),
            sounds: as_read(name),
            said: name.split_whitespace().count(),
        })
        // A short name is too much like other words when nobody wrote down how it sounds.
        .filter(|word| word.sounds.len() >= 7)
        .collect();
    let right = |word: &str| {
        let word = fold(word);
        let is = |written: &str| fold(written) == word;
        WORDS.iter().any(|(written, _)| is(written)) || programs.iter().any(|name| is(name))
    };
    let known = [KNOWN.as_slice(), here.as_slice()];
    let pieces: Vec<Piece> = text.split_whitespace().map(piece).collect();
    let mut spelled: Vec<String> = Vec::with_capacity(pieces.len());
    let mut at = 0;
    while at < pieces.len() {
        let first = &pieces[at];
        let as_heard = || format!("{}{}{}", first.before, first.word, first.behind);
        let folded = fold(first.word);
        let turkish = TURKISH.iter().any(|word| folded.starts_with(word));
        // A word that is right may still begin a name: `Google drayv`.
        let least = match endings(first.word, 3).iter().any(|(stem, _)| right(stem)) {
            true => 2,
            false => 1,
        };
        let found = begins(&pieces[at..], &known).filter(|found| {
            // `bu pul rikuest`: the name may begin a word later.
            let later = || begins(&pieces[at + 1..], &known);
            !turkish
                && found.words >= least
                && (found.words == 1
                    || later().is_none_or(|later| {
                        later.written != found.written || later.apart > found.apart
                    }))
        });
        let Some(found) = found else {
            spelled.push(as_heard());
            at += 1;
            continue;
        };
        let last = &pieces[at + found.words - 1];
        let mut written = found.written.to_owned();
        if first.word.starts_with(|c: char| c.is_uppercase()) {
            written[..1].make_ascii_uppercase();
        }
        let mark = if found.ending.is_empty() { "" } else { "'" };
        spelled.push(format!(
            "{}{written}{mark}{}{}",
            first.before, found.ending, last.behind
        ));
        at += found.words;
    }
    spelled.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(text: &str) -> String {
        spell(text, &["FortiClient".to_owned(), "Outlook".to_owned()])
    }

    #[test]
    fn a_word_that_was_heard_by_its_sound_is_written_as_it_is_spelled() {
        for (heard, written) in [
            (
                "Metirmost'u aç ve Birkan Kader'e mesaj at.",
                "Mattermost'u aç ve Birkan Kader'e mesaj at.",
            ),
            ("Matırmosta geç", "Mattermost'a geç"),
            ("Metir most'u aç", "Mattermost'u aç"),
            ("Alt lukku aç", "Outlook'u aç"),
            ("Autluk'ta yeni meyl yaz", "Outlook'ta yeni mail yaz"),
            ("Meyllerimi oku", "Mail'lerimi oku"),
            ("Skayptan ara", "Skype'tan ara"),
            ("Kromu aç, breyv’i kapat", "Chrome'u aç, Brave'i kapat"),
            ("Anriyel encin'i aç", "Unreal Engine'i aç"),
            ("Unreal encini aç", "Unreal Engine'i aç"),
            ("Google drayv'ı aç", "Google Drive'ı aç"),
            ("dizayn klasörünü aç", "design klasörünü aç"),
            ("Bu pul rikuesti aç", "Bu pull request'i aç"),
            ("Komit et ve puş et", "Commit et ve push et"),
            ("Vijual studyo kodu aç", "Visual Studio Code'u aç"),
            ("İntelicey aydia'yı aç", "IntelliJ IDEA'yı aç"),
            ("İntelicey idea'yı aç", "IntelliJ IDEA'yı aç"),
            ("İntelli J İdea'yı aç", "IntelliJ IDEA'yı aç"),
            ("Intel GIDI h", "IntelliJ IDEA"),
            ("Spidy geldi sana öğreteyim", "Skydive geldi sana öğreteyim"),
            ("Skaydayv'ı aç", "Skydive'ı aç"),
            // A program that is here and nobody wrote down the sound of.
            ("Fortiklaynt'ı aç", "FortiClient'ı aç"),
        ] {
            assert_eq!(spelled(heard), written, "{heard}");
        }
    }

    #[test]
    fn words_that_are_right_stay_as_they_are() {
        for text in [
            "Outlook'u aç",
            "Visual Studio Code'u aç",
            "Bu pull request nerede",
            "Açık pull requests listesi",
            "Not defterini aç ve merhaba yaz.",
            // Turkish words that are close to one of ours.
            "Komutu tekrarla",
            "Kitabı aç ve yanıtı oku",
            "Kurumun sayfasını aç",
            "Komitenin kararını oku",
            "Yeni testler yaz",
            "Son baytın değeri",
            "İşlek caddeyi ara",
            "Hava puslu, yer ıslak",
            "Bunu bildim, engeller kalktı",
            "Kule nerede",
            "Intel gidiyor, spiker geldi",
            "Photoshop o dosyayı açsın",
            "Eski eli göster",
            "C:/Projeler/dizayn/krom.txt",
            "",
        ] {
            assert_eq!(spelled(text), text);
        }
    }

    #[test]
    fn every_word_is_found_by_its_own_sound() {
        for (written, said) in WORDS {
            for said in said.split('|') {
                assert_eq!(fold(&spell(said, &[])), fold(written), "{said}");
            }
        }
    }

    #[test]
    fn an_ending_has_its_parts_in_order() {
        for ending in ["", "lerimi", "nin", "umuzdan", "larda", "i"] {
            assert!(is_ending(ending, &ENDINGS), "{ending}");
        }
        for other in ["miler", "dalar", "x", "st"] {
            assert!(!is_ending(other, &ENDINGS), "{other}");
        }
    }
}
