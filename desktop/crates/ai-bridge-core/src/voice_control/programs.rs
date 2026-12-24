//! The names of the programs of this computer, for the ears: a speech model writes `alt lukku` for
//! `Outlook` in a Turkish sentence unless it was told that the word may come.

use super::grammar::fold;

/// Well-known programs as people say them, the likeliest first. Those that are here are told first.
const KNOWN: [&str; 76] = [
    "Outlook",
    "Excel",
    "Word",
    "Teams",
    "PowerPoint",
    "Chrome",
    "Edge",
    "Firefox",
    "Brave",
    "Opera",
    "WhatsApp",
    "Spotify",
    "OneNote",
    "Visual Studio Code",
    "IntelliJ IDEA",
    "Visual Studio",
    "Docker Desktop",
    "Postman",
    "DBeaver",
    "Notepad++",
    "Photoshop",
    "Illustrator",
    "After Effects",
    "Premiere Pro",
    "Media Encoder",
    "InDesign",
    "Lightroom",
    "Acrobat",
    "Zoom",
    "Slack",
    "Skype",
    "Discord",
    "Telegram",
    "Mattermost",
    "ArcGIS Pro",
    "QGIS",
    "AutoCAD",
    "Blender",
    "Figma",
    "Notion",
    "Obsidian",
    "Power BI",
    "SAP Logon",
    "Visio",
    "Access",
    "OneDrive",
    "Google Drive",
    "Dropbox",
    "Paint",
    "PowerShell",
    "Terminal",
    "Git Bash",
    "GitHub Desktop",
    "SQL Server Management Studio",
    "Oracle SQL Developer",
    "PyCharm",
    "WebStorm",
    "Rider",
    "Android Studio",
    "Cursor",
    "Claude",
    "ChatGPT",
    "Copilot",
    "FileZilla",
    "PuTTY",
    "WinSCP",
    "AnyDesk",
    "TeamViewer",
    "FortiClient",
    "OBS Studio",
    "VLC",
    "Steam",
    "Epic Games",
    "Unity",
    "WinRAR",
    "7-Zip",
];
/// Web pages that are spoken of like programs.
const PAGES: [&str; 3] = ["YouTube", "Gmail", "Google"];
const MAKERS: [&str; 6] = [
    "microsoft ",
    "google ",
    "adobe ",
    "autodesk ",
    "jetbrains ",
    "mozilla ",
];
/// What the name of something other than a program holds.
const NOT_PROGRAMS: [&str; 22] = [
    "uninstall",
    "kaldir",
    "help",
    "yardim",
    "website",
    "documentation",
    "readme",
    "release",
    "notes",
    "support",
    "manual",
    "settings",
    "ayarlar",
    "tools",
    "installer",
    "updater",
    "guncelle",
    "reporter",
    "assistant",
    "demo",
    "get started",
    "recovery",
];
/// The model takes 224 tokens before a recording and forgets the first ones of more. A name takes one
/// for three letters or so, and the examples after the names need a third of them.
const LETTERS: usize = 330;

/// Whether `name` is `known`, with more after it perhaps, such as a year.
fn is(name: &str, known: &str) -> bool {
    name.strip_prefix(known)
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric()))
}

/// A name as it is said: without its maker, its version and what is in brackets.
fn said(name: &str) -> String {
    let name = name.split(['(', '[']).next().unwrap_or(name).trim();
    let makes = MAKERS
        .iter()
        .find(|maker| fold(name).starts_with(**maker))
        .map_or(0, |maker| maker.len());
    let name = name.get(makes..).unwrap_or(name);
    let words: Vec<&str> = name.split_whitespace().collect();
    let version = |word: &&&str| {
        word.trim_start_matches(['v', 'V'])
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.')
    };
    let versions = words.iter().rev().take_while(version).count();
    words[..words.len() - versions].join(" ")
}

/// The names a speech model is told: of the installed programs the well-known ones, some web pages, and
/// as many of the others as there is room for.
pub fn to_tell(installed: &[String]) -> Vec<String> {
    if installed.is_empty() {
        return Vec::new();
    }
    let names: Vec<String> = installed.iter().map(|name| said(name)).collect();
    let folded: Vec<(String, String)> = installed
        .iter()
        .zip(&names)
        .map(|(whole, said)| (fold(whole), fold(said)))
        .collect();
    // Each is one of them at most: `Visual Studio Code` is no `Visual Studio`.
    let here: Vec<&str> = folded
        .iter()
        .filter_map(|(whole, said)| {
            let fits = |known: &&&str| is(whole, &fold(known)) || is(said, &fold(known));
            let longest = KNOWN.iter().filter(fits).max_by_key(|known| known.len());
            longest.copied()
        })
        .collect();
    let known = KNOWN.iter().filter(|known| here.contains(known));
    let mut told: Vec<String> = PAGES
        .iter()
        .chain(known)
        .map(|name| (*name).to_owned())
        .collect();
    let mut others: Vec<&String> = names
        .iter()
        .zip(&folded)
        .filter(|(name, (whole, said))| {
            (3..=18).contains(&name.chars().count())
                && name.split_whitespace().count() <= 2
                && name.chars().all(|c| c.is_alphanumeric() || c == ' ')
                && !NOT_PROGRAMS.iter().any(|not| whole.contains(not))
                && !told.iter().any(|told| is(said, &fold(told)))
        })
        .map(|(name, _)| name)
        .collect();
    // One word is the likelier to be a name nobody could spell.
    others.sort_by_key(|name| (name.split_whitespace().count(), name.to_lowercase()));
    others.dedup();
    told.extend(others.into_iter().cloned());
    let mut letters = 0;
    told.retain(|name| {
        letters += name.len() + 2;
        letters <= LETTERS
    });
    told
}

/// Whether the words name one of `programs`, with an ending perhaps: `Outlook'u`.
pub fn named(words: &str, programs: &[String]) -> bool {
    let words = format!(" {}", fold(words));
    programs.iter().any(|name| {
        name.chars().count() > 3
            && words
                .split(&format!(" {}", fold(name)))
                .skip(1)
                .any(|rest| {
                    let ending = rest.chars().take_while(|c| c.is_alphanumeric()).count();
                    ending <= 3
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn programs_are_told_as_people_say_them() {
        for (name, as_said) in [
            ("Outlook (classic)", "Outlook"),
            ("Microsoft Teams", "Teams"),
            ("Adobe Photoshop 2026", "Photoshop"),
            ("Blender 5.2", "Blender"),
            ("Paradox Launcher v2", "Paradox Launcher"),
            ("Yapışkan Notlar", "Yapışkan Notlar"),
            ("Microsoft", "Microsoft"),
            ("2048", ""),
        ] {
            assert_eq!(said(name), as_said, "{name}");
        }
    }

    #[test]
    fn well_known_programs_come_first_and_only_what_is_here() {
        let told = to_tell(&names(&[
            "Zeplin",
            "Outlook (classic)",
            "Outlook",
            "VLC media player",
            "Uninstall Zeplin",
            "Zeplin Help",
            "Node.js command prompt",
            "Visual Studio Code",
            "Adobe Media Encoder 2026",
        ]));
        assert_eq!(
            told,
            [
                "YouTube",
                "Gmail",
                "Google",
                "Outlook",
                "Visual Studio Code",
                "Media Encoder",
                "VLC",
                "Zeplin"
            ]
        );
        assert!(to_tell(&[]).is_empty());
    }

    #[test]
    fn no_more_names_are_told_than_the_model_takes() {
        let many: Vec<String> = (0..200u8)
            .map(|n| format!("Program{}", char::from(b'a' + n % 26)))
            .chain(KNOWN.iter().map(|name| (*name).to_owned()))
            .collect();
        let told = to_tell(&many);
        assert!(told.join(", ").len() <= LETTERS);
        assert!(told.contains(&"Outlook".to_owned()));
    }

    #[test]
    fn a_program_is_named_with_or_without_an_ending() {
        let programs = names(&["Outlook", "Visual Studio Code", "Word"]);
        for words in [
            "Outlook'ta yeni posta yaz",
            "outlooku göster",
            "bana visual studio code'u anlat",
        ] {
            assert!(named(words, &programs), "{words}");
        }
        for words in ["alt lukku aç", "wordpress nedir", "kod yaz", ""] {
            assert!(!named(words, &programs), "{words}");
        }
    }
}
