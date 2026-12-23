//! Commands about one field, box, list or menu of the window: writing into a field by its name,
//! switching a box on or off, choosing from a list, dragging, and scrolling or waiting until
//! something shows. Each names its control, so none of them needs a model.

use super::{is, named_key, number, target, Local, Words};

/// What a field is called after its name, with the ending that says something goes into it.
const INTO: &[&str] = &[
    "alanina",
    "kutusuna",
    "kutucuguna",
    "bolumune",
    "kismina",
    "satirina",
    "hucresine",
];

const FIELD: &[&str] = &["field", "box", "input"];

/// Several steps said as one, or one that needs its control looked up.
pub(super) fn read(words: &Words) -> Option<Vec<Local>> {
    select(words)
        .or_else(|| until(words))
        .or_else(|| clear(words))
        .or_else(|| fill(words))
        .or_else(|| pick(words))
        .or_else(|| check(words))
        .or_else(|| drag(words))
        .or_else(|| tab(words))
        .or_else(|| screen(words))
        .or_else(|| style(words))
}

fn split(words: &Words, at: &[&str]) -> Option<(Words, Words)> {
    (1..words.len().saturating_sub(1))
        .find(|i| at.contains(&words.folded[*i].as_str()))
        .map(|i| (words.slice(0, i), words.slice(i + 1, words.len())))
}

/// `Konu alanına yarınki toplantı yaz`, `type tomorrow into the subject field`,
/// `set the width to 40`.
fn fill(words: &Words) -> Option<Vec<Local>> {
    let fill = |field: &Words, text: String, clear: bool| {
        (!text.is_empty())
            .then(|| target(field))
            .flatten()
            .map(|names| vec![Local::Fill { names, text, clear }])
    };
    if let Some((field, rest)) = split(words, INTO) {
        let text = rest
            .before_any(&["yaz", "gir"])
            .or_else(|| rest.after("yaz"))?;
        let text = text.before("diye").unwrap_or(text);
        return fill(&field, text.text(), false);
    }
    if let Some(rest) = words.after("set") {
        let (field, value) = split(&rest, &["to"])?;
        return fill(&field, value.text(), true);
    }
    let rest = words.after_any(&["type", "write", "enter"])?;
    // The last `into`: the text may hold one of its own.
    let at = (1..rest.len().saturating_sub(1))
        .rev()
        .find(|i| matches!(rest.folded[*i].as_str(), "into" | "in"))?;
    let field = rest.slice(at + 1, rest.len());
    // `type I live in Ankara` is all text: only a field said to be one, or `into`, is a place.
    if rest.folded[at] == "in" && field.before_any(FIELD).is_none() {
        return None;
    }
    fill(&field, rest.slice(0, at).text(), false)
}

/// `Konu alanını temizle`, `clear the subject field`.
fn clear(words: &Words) -> Option<Vec<Local>> {
    let field = words
        .before_any(&["temizle", "bosalt"])
        .and_then(|rest| rest.before_any(&["alanini", "kutusunu", "kutucugunu", "bolumunu"]))
        .or_else(|| {
            words
                .after_any(&["clear the", "clear", "empty the"])?
                .before_any(FIELD)
        })?;
    target(&field).map(|names| {
        vec![Local::Fill {
            names,
            text: String::new(),
            clear: true,
        }]
    })
}

/// `Beni hatırla'yı işaretle`, `turn off notifications`.
fn check(words: &Words) -> Option<Vec<Local>> {
    let (rest, on) = if let Some(rest) = words
        .before_any(&["isaretini kaldir", "devre disi birak"])
        .or_else(|| words.after_any(&["uncheck", "untick", "turn off", "switch off", "disable"]))
    {
        (rest, false)
    } else {
        let rest = words
            .before_any(&["isaretle", "etkinlestir"])
            .or_else(|| words.after_any(&["check", "tick", "turn on", "switch on", "enable"]))?;
        (rest, true)
    };
    let rest = rest
        .before_any(&[
            "kutusunu",
            "kutucugunu",
            "secenegini",
            "ayarini",
            "kutusunun",
        ])
        .unwrap_or(rest);
    target(&rest).map(|names| vec![Local::Turn { names, on }])
}

/// `Dosya menüsünden Yazdır'ı seç`, `choose Dark from the Theme list`.
fn pick(words: &Words) -> Option<Vec<Local>> {
    let pick = |from: &Words, item: &Words| {
        Some(vec![Local::Pick {
            from: target(from)?,
            item: target(item)?,
        }])
    };
    if let Some((from, item)) = split(words, &["menusunden", "listesinden", "kutusundan"]) {
        return pick(&from, &item.before_any(&["sec", "tikla", "ac"])?);
    }
    let rest = words.after_any(&["choose", "select", "pick", "click"])?;
    let (item, from) = split(&rest, &["from"])?;
    pick(
        &from.before_any(&["menu", "list", "dropdown", "box"])?,
        &item,
    )
}

/// `Rapor'u Arşiv'e sürükle`, `drag report to archive`.
fn drag(words: &Words) -> Option<Vec<Local>> {
    let (what, to) = match words.before_any(&["surukle", "surukleyip birak"]) {
        // One of two words each, or parted by the ending the first name was said with.
        Some(both) if both.len() == 2 => (both.slice(0, 1), both.slice(1, 2)),
        Some(both) => {
            let at = (1..both.len()).find(|i| both.folded[i - 1].contains('\''))?;
            (both.slice(0, at), both.slice(at, both.len()))
        }
        None => split(
            &words.after_any(&["drag the", "drag"])?,
            &["to", "onto", "into"],
        )?,
    };
    // `drag it to the left` says no name.
    if [&what, &to].iter().any(|words| {
        is(
            "it|this|that|bunu|sunu|buraya|suraya|the left|the right|left|right|here|there|sola|saga|up|down",
            &words.joined(),
        )
    }) {
        return None;
    }
    Some(vec![Local::Drag {
        names: target(&what)?,
        to: target(&to)?,
    }])
}

/// Scrolling or waiting until something is on the screen.
fn until(words: &Words) -> Option<Vec<Local>> {
    const SHOWN: &[&str] = &[
        "gorunene kadar",
        "cikana kadar",
        "gelene kadar",
        "gorunceye kadar",
    ];
    const IS_THERE: &[&str] = &[
        "is visible",
        "appears",
        "shows up",
        "shows",
        "is there",
        "comes up",
    ];
    if let Some(rest) = words.before("kaydir") {
        return target(&rest.before_any(SHOWN)?).map(|names| vec![Local::ScrollTo(names)]);
    }
    if let Some(rest) = words.before("bekle") {
        return Some(vec![Local::WaitFor(rest.before_any(SHOWN)?.text())]);
    }
    if let Some(rest) = words.after_any(&["scroll until", "scroll down until"]) {
        return target(&rest.before_any(IS_THERE)?).map(|names| vec![Local::ScrollTo(names)]);
    }
    if let Some(rest) = words.after("scroll to") {
        return target(&rest).map(|names| vec![Local::ScrollTo(names)]);
    }
    words
        .after_any(&["wait until", "wait for"])
        .map(|rest| {
            let rest = rest.after("the").unwrap_or(rest);
            rest.before_any(&["to appear", "to show up"])
                .or_else(|| rest.before_any(IS_THERE))
                .unwrap_or(rest)
        })
        // A number of seconds is another command; `wait for me` is none.
        .filter(|rest| !rest.is_empty() && !rest.joined().starts_with(|c: char| c.is_ascii_digit()))
        .filter(|rest| {
            !is("me|it|that|this|us", &rest.joined())
                && rest
                    .before_any(&["seconds", "second", "minutes", "minute"])
                    .is_none()
        })
        .map(|rest| vec![Local::WaitFor(rest.text())])
}

/// `satırı seç`, `select the word`: two presses each.
fn select(words: &Words) -> Option<Vec<Local>> {
    let said = words.joined();
    let keys = if is(
        "satiri sec|bu satiri sec|select line|select the line|select this line",
        &said,
    ) {
        SELECT_LINE
    } else if is(
        "kelimeyi sec|bu kelimeyi sec|select word|select the word|select this word",
        &said,
    ) {
        SELECT_WORD
    } else {
        return None;
    };
    Some(keys.iter().map(|keys| named_key(keys)).collect())
}

pub(super) const SELECT_LINE: [&str; 2] = ["home", "shift+end"];
pub(super) const SELECT_WORD: [&str; 2] = ["ctrl+left", "ctrl+shift+right"];

/// `üçüncü sekme`, `go to tab 3`: a browser's first eight, and its last.
fn tab(words: &Words) -> Option<Vec<Local>> {
    if is(
        "son sekme|son sekmeye gec|en son sekmeye gec|go to the last tab|the last tab",
        &words.joined(),
    ) {
        return Some(vec![named_key("ctrl+9")]);
    }
    let which = words
        .before_any(&["sekme", "sekmeye gec", "sekmeyi ac"])
        .or_else(|| {
            words.after_any(&[
                "go to tab number",
                "go to tab",
                "switch to tab",
                "tab number",
                "tab",
            ])
        })?;
    number(&which)
        .filter(|n| (1..=8).contains(n))
        .map(|n| vec![named_key(&format!("ctrl+{n}"))])
}

/// `ikinci ekrana bak`, `look at screen 2`, `follow the window`: which screen is looked at.
fn screen(words: &Words) -> Option<Vec<Local>> {
    if is(
        "pencerenin ekranina bak|pencereyi takip et|ekrani serbest birak|follow the window|look at the window's screen|any screen",
        &words.joined(),
    ) {
        return Some(vec![Local::Screen(0)]);
    }
    let which = words
        .before_any(&["ekrana bak", "ekrani kullan", "ekrana gec", "ekranda calis"])
        .or_else(|| {
            words.after_any(&[
                "look at screen number",
                "look at screen",
                "use screen",
                "work on screen",
                "switch to screen",
            ])
        })
        .or_else(|| {
            words
                .after_any(&["look at the", "use the"])?
                .before_any(&["screen", "monitor"])
        })?;
    let ordinal = ["first", "second", "third", "fourth"]
        .iter()
        .position(|word| *word == which.joined())
        .map(|at| at + 1);
    ordinal
        .or_else(|| number(&which))
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (1..=9).contains(n))
        .map(|n| vec![Local::Screen(n)])
}

/// Bold and its like: the button of the window, because the keys differ between languages of Office.
fn style(words: &Words) -> Option<Vec<Local>> {
    let said = words.joined();
    let found = [
        (
            "kalin yap|bunu kalin yap|kalinlastir|bold|make it bold|make this bold",
            ["kalin", "bold"],
        ),
        (
            "italik yap|bunu italik yap|italic|make it italic|make this italic",
            ["italik", "italic"],
        ),
        (
            "altini ciz|bunun altini ciz|underline|underline it|underline this",
            ["alti cizili", "underline"],
        ),
    ]
    .into_iter()
    .find(|(phrases, _)| is(phrases, &said))?;
    Some(vec![Local::Click {
        names: found.1.iter().map(|name| (*name).to_owned()).collect(),
        click: "click",
    }])
}

#[cfg(test)]
mod tests {
    use super::super::{read, Command, Local, Moment};
    use serde_json::json;

    fn one(text: &str) -> Local {
        match read(text, &Moment::default()) {
            Some(Command::Do(mut steps)) if steps.len() == 1 => steps.remove(0),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn a_field_is_written_into_by_its_name() {
        for (said, field, wanted) in [
            (
                "Konu alanına yarınki toplantı yaz",
                "konu",
                "yarınki toplantı",
            ),
            ("Ad kutusuna yaz Ayşe", "ad", "Ayşe"),
            (
                "type see you tomorrow into the subject field",
                "subject",
                "see you tomorrow",
            ),
            (
                "type I live in Ankara in the address box",
                "address",
                "I live in Ankara",
            ),
        ] {
            assert!(
                matches!(one(said), Local::Fill { names, text, clear: false } if names[0] == field && text == wanted),
                "{said}: {:?}",
                one(said)
            );
        }
        assert!(
            matches!(one("set the width to 40"), Local::Fill { names, text, clear: true } if names[0] == "width" && text == "40")
        );
        for said in ["Konu alanını temizle", "clear the konu field"] {
            assert!(
                matches!(one(said), Local::Fill { names, text, clear: true } if names[0] == "konu" && text.is_empty()),
                "{said}"
            );
        }
        // No field is named: all of it is the text.
        assert_eq!(
            one("type I live in Ankara"),
            Local::Act(json!({ "do": "type", "text": "I live in Ankara" }))
        );
    }

    #[test]
    fn a_box_is_switched_and_a_list_chosen_from() {
        for (said, name, wanted) in [
            ("Bildirimler'i işaretle", "bildirimler", true),
            (
                "Bildirimler kutusunun işaretini kaldır",
                "bildirimler",
                false,
            ),
            ("turn on dark mode", "dark mode", true),
            ("uncheck the newsletter box", "newsletter", false),
        ] {
            assert!(
                matches!(one(said), Local::Turn { names, on } if names[0] == name && on == wanted),
                "{said}: {:?}",
                one(said)
            );
        }
        for said in [
            "Dosya menüsünden Yazdır'ı seç",
            "choose yazdir from the dosya menu",
        ] {
            assert!(
                matches!(one(said), Local::Pick { from, item } if from[0] == "dosya" && item[0] == "yazdir"),
                "{said}: {:?}",
                one(said)
            );
        }
    }

    #[test]
    fn things_are_dragged_and_waited_for_by_name() {
        for said in ["Rapor'u Arşiv'e sürükle", "drag rapor to arsiv"] {
            assert!(
                matches!(one(said), Local::Drag { names, to } if names[0] == "rapor" && to[0] == "arsiv"),
                "{said}: {:?}",
                one(said)
            );
        }
        for said in [
            "Kaynakça görünene kadar kaydır",
            "scroll until kaynakça is visible",
        ] {
            assert!(
                matches!(one(said), Local::ScrollTo(names) if names.contains(&"kaynakca".to_owned())),
                "{said}: {:?}",
                one(said)
            );
        }
        assert_eq!(
            one("Kaydedildi görünene kadar bekle"),
            Local::WaitFor("Kaydedildi".into())
        );
        assert_eq!(
            one("wait until Saved appears"),
            Local::WaitFor("Saved".into())
        );
        assert_eq!(
            one("wait 3 seconds"),
            Local::Act(json!({ "do": "wait", "seconds": 3.0 }))
        );
        // Not for these: they have meanings of their own, or none the app knows.
        assert_eq!(read("drag it to the left", &Moment::default()), None);
        assert_eq!(
            read("wait a minute", &Moment::default()),
            Some(Command::Pause)
        );
        assert!(
            matches!(one("scroll to the top"), Local::Act(step) if step["keys"] == "ctrl+home")
        );
    }

    #[test]
    fn the_screen_to_look_at_is_chosen_by_its_number() {
        for said in [
            "ikinci ekrana bak",
            "2. ekranı kullan",
            "look at screen 2",
            "use the second screen",
        ] {
            assert_eq!(one(said), Local::Screen(2), "{said}");
        }
        assert_eq!(one("pencereyi takip et"), Local::Screen(0));
    }

    #[test]
    fn something_is_remembered_for_the_program_in_front() {
        for said in [
            "bu programda şunu hatırla tarihleri gün ay yıl yaz",
            "for this app remember that tarihleri gün ay yıl yaz",
            "remember for this app that tarihleri gün ay yıl yaz",
        ] {
            assert_eq!(
                one(said),
                Local::RememberHere("tarihleri gün ay yıl yaz".into()),
                "{said}"
            );
        }
    }

    #[test]
    fn tabs_lines_and_styles() {
        for said in ["üçüncü sekmeye geç", "go to tab 3"] {
            assert!(
                matches!(one(said), Local::Act(step) if step["keys"] == "ctrl+3"),
                "{said}"
            );
        }
        let Some(Command::Do(steps)) = read("satırı seç", &Moment::default()) else {
            panic!()
        };
        assert_eq!(steps.len(), 2);
        assert!(
            matches!(one("kalın yap"), Local::Click { names, .. } if names == ["kalin", "bold"])
        );
    }
}
