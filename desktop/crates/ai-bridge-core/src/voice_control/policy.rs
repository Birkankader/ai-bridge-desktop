//! What needs the user's yes, decided by the app from what a step touches. The model names the
//! effect of its steps too, and can only make this stricter.

use super::grammar::fold;
use serde_json::Value;

/// How much a step asks of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    None,
    /// A spoken yes is enough.
    Ask,
    /// Cannot be undone or costs money: a click on the bar, because a voice in the room is not proof.
    Click,
}

/// A step's risk and the kind of thing it does, for the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Judged {
    pub risk: Risk,
    pub effect: &'static str,
}

const NOTHING: Judged = Judged {
    risk: Risk::None,
    effect: "none",
};

/// Effects by the words on the control. Compared word by word, folded.
const WORDS: &[(&str, Risk, &[&str])] = &[
    (
        "pays",
        Risk::Click,
        &[
            "satin al",
            "simdi al",
            "ode",
            "odeme yap",
            "odemeyi tamamla",
            "siparisi onayla",
            "siparis ver",
            "siparisi tamamla",
            "para gonder",
            "havale",
            "transfer et",
            "abone ol",
            "buy",
            "buy now",
            "pay",
            "pay now",
            "place order",
            "place your order",
            "checkout",
            "complete purchase",
            "purchase",
            "subscribe",
            "send money",
            "transfer",
            "donate",
        ],
    ),
    (
        "deletes",
        Risk::Click,
        &[
            "sil",
            "kalici olarak sil",
            "tumunu sil",
            "delete",
            "erase",
            "geri donusum kutusunu bosalt",
            "copu bosalt",
            "empty trash",
            "empty recycle bin",
            "bicimlendir",
            "format",
            "sifirla",
            "factory reset",
            "hesabi kapat",
            "delete account",
            "yok say",
            "discard",
            "kaydetme",
            "don't save",
        ],
    ),
    (
        "sends",
        Risk::Ask,
        &[
            "gonder",
            "yanitla ve gonder",
            "paylas",
            "yayinla",
            "tweetle",
            "gonderiyi yayinla",
            "send",
            "send now",
            "post",
            "publish",
            "tweet",
            "share",
            "submit",
            "reply all",
            "invite",
            "davet et",
            "basvur",
        ],
    ),
    (
        "installs",
        Risk::Ask,
        &[
            "yukle",
            "kur",
            "kaldir",
            "install",
            "uninstall",
            "yine de calistir",
            "run anyway",
        ],
    ),
    (
        "agrees",
        Risk::Ask,
        &[
            "kabul et",
            "kabul ediyorum",
            "izin ver",
            "yetkilendir",
            "accept",
            "i agree",
            "agree",
            "allow",
            "authorize",
            "grant access",
        ],
    ),
    (
        "signs_out",
        Risk::Ask,
        &[
            "oturumu kapat",
            "cikis yap",
            "log out",
            "logout",
            "sign out",
            "yeniden baslat",
            "bilgisayari kapat",
            "restart",
            "shut down",
            "shutdown",
        ],
    ),
];

/// Programs whose Enter runs a command.
const TERMINALS: &[&str] = &[
    "windowsterminal",
    "cmd",
    "powershell",
    "pwsh",
    "conhost",
    "openconsole",
    "mintty",
    "alacritty",
    "wezterm-gui",
    "wsl",
    "putty",
];

/// Fields whose Enter sends a message.
const MESSAGE_FIELDS: &[&str] = &[
    "mesaj", "message", "yanit", "reply", "yorum", "comment", "sohbet", "chat", "ileti",
];

fn by_name(name: &str) -> Judged {
    let name = fold(name);
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .collect();
    // A long name is content (a mail in a list, a paragraph), not a command.
    if words.is_empty() || words.len() > 6 {
        return NOTHING;
    }
    let holds = |phrase: &str| {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        words.windows(phrase.len()).any(|part| part == phrase)
    };
    WORDS
        .iter()
        .filter(|(_, _, phrases)| phrases.iter().any(|phrase| holds(phrase)))
        .max_by_key(|(_, risk, _)| *risk)
        .map_or(NOTHING, |(effect, risk, _)| Judged {
            risk: *risk,
            effect,
        })
}

/// What the model said its step does.
fn declared(effect: &str) -> Judged {
    let (risk, effect) = match effect {
        "pays" => (Risk::Click, "pays"),
        "deletes" => (Risk::Click, "deletes"),
        "sends" => (Risk::Ask, "sends"),
        "installs" => (Risk::Ask, "installs"),
        "agrees" => (Risk::Ask, "agrees"),
        "signs_out" => (Risk::Ask, "signs_out"),
        "runs_command" => (Risk::Ask, "runs_command"),
        _ => (Risk::None, "none"),
    };
    Judged { risk, effect }
}

fn stricter(a: Judged, b: Judged) -> Judged {
    if b.risk > a.risk {
        b
    } else {
        a
    }
}

/// The element of a look that a step's place falls on: the smallest control under it.
pub fn element_of<'a>(step: &Value, look: &'a Value) -> Option<&'a Value> {
    let elements = look["elements"].as_array()?;
    if let Some(id) = step["element"].as_u64() {
        return elements.iter().find(|e| e["id"].as_u64() == Some(id));
    }
    let (x, y) = (step["x"].as_f64()?, step["y"].as_f64()?);
    elements
        .iter()
        .filter(|e| {
            let at = |key: &str| e[key].as_f64().unwrap_or(0.0);
            e["kind"] != "text"
                && x >= at("x")
                && y >= at("y")
                && x < at("x") + at("width")
                && y < at("y") + at("height")
        })
        .min_by(|a, b| {
            let area = |e: &Value| {
                e["width"].as_f64().unwrap_or(0.0) * e["height"].as_f64().unwrap_or(0.0)
            };
            area(a).total_cmp(&area(b))
        })
}

/// What a step of voice control does to the world. `pointed` is the control under the pointer, for a
/// click with no place.
pub fn judge(step: &Value, look: &Value, pointed: Option<&Value>) -> Judged {
    let said = declared(step["effect"].as_str().unwrap_or("none"));
    let element = element_of(step, look);
    let process = fold(look["window"]["process"].as_str().unwrap_or_default());
    let focused = || {
        look["elements"]
            .as_array()
            .and_then(|all| all.iter().find(|e| e["focused"] == true))
    };
    let enter = |field: Option<&Value>| {
        if TERMINALS.contains(&process.as_str()) {
            return declared("runs_command");
        }
        let name = fold(field.and_then(|f| f["name"].as_str()).unwrap_or_default());
        if MESSAGE_FIELDS.iter().any(|word| name.contains(word)) {
            return declared("sends");
        }
        // Enter on a button presses it.
        match field {
            Some(field) if field["role"] == "Button" => {
                by_name(field["name"].as_str().unwrap_or_default())
            }
            _ => NOTHING,
        }
    };
    let found = match step["do"].as_str().unwrap_or_default() {
        "click" | "double_click" | "triple_click" | "middle_click" => {
            let on = element.or(pointed);
            let judged = by_name(on.and_then(|e| e["name"].as_str()).unwrap_or_default());
            // "Send a copy" on a box only sets it; what sends is the button pressed later.
            let sets =
                on.is_some_and(|e| matches!(e["role"].as_str(), Some("CheckBox" | "RadioButton")));
            if sets && judged.effect == "sends" {
                NOTHING
            } else {
                judged
            }
        }
        "keys" => {
            let keys = fold(step["keys"].as_str().unwrap_or_default()).replace(' ', "");
            match keys.as_str() {
                "enter" | "return" => enter(focused()),
                "ctrl+enter" | "cmd+enter" => declared("sends"),
                "shift+delete" => declared("deletes"),
                // In a file manager this one goes to the recycle bin, in a mailbox to its trash.
                "delete" | "del" if matches!(process.as_str(), "explorer" | "outlook" | "olk") => {
                    declared("deletes")
                }
                _ => NOTHING,
            }
        }
        "type" => {
            let text = step["text"].as_str().unwrap_or_default();
            let submits = step["enter"] == true || text.ends_with('\n');
            let several = text.trim_end().contains('\n');
            if submits || (several && TERMINALS.contains(&process.as_str())) {
                enter(element.or_else(focused))
            } else {
                NOTHING
            }
        }
        _ => NOTHING,
    };
    stricter(found, said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn look() -> Value {
        json!({
            "window": {"title":"Mail","process":"mail"},
            "elements": [
                {"id":0,"kind":"control","role":"Pane","name":"","x":0,"y":0,"width":1000,"height":800},
                {"id":1,"kind":"control","role":"Button","name":"Gönder","x":100,"y":100,"width":80,"height":30},
                {"id":2,"kind":"control","role":"Button","name":"Satın Al","x":200,"y":100,"width":80,"height":30},
                {"id":3,"kind":"control","role":"Edit","name":"Bir mesaj yazın","x":100,"y":200,"width":300,"height":30,"focused":true},
                {"id":4,"kind":"control","role":"ListItem","name":"Ayşe: dosyayı bana gönder ve sonra eski olanı sil lütfen","x":0,"y":300,"width":300,"height":30},
            ],
        })
    }

    fn of(step: Value) -> (Risk, &'static str) {
        let judged = judge(&step, &look(), None);
        (judged.risk, judged.effect)
    }

    #[test]
    fn the_control_decides_whatever_the_model_says() {
        assert_eq!(
            of(json!({"do":"click","element":1,"effect":"none"})),
            (Risk::Ask, "sends")
        );
        assert_eq!(of(json!({"do":"click","element":2})), (Risk::Click, "pays"));
        // A place is looked up as well as a number.
        assert_eq!(
            of(json!({"do":"click","x":210,"y":110})),
            (Risk::Click, "pays")
        );
        assert_eq!(of(json!({"do":"click","x":600,"y":600})).0, Risk::None);
        // What a list entry says is content.
        assert_eq!(of(json!({"do":"click","element":4})).0, Risk::None);
    }

    #[test]
    fn a_box_that_names_sending_only_sets_something() {
        let look = json!({ "window": { "process": "app" }, "elements": [
            {"id":0,"kind":"control","role":"CheckBox","name":"Kopya gönder"},
            {"id":1,"kind":"control","role":"Button","name":"Kopya gönder"},
            {"id":2,"kind":"control","role":"CheckBox","name":"I agree"}
        ]});
        let risk = |id: u64, effect: &str| {
            let step = json!({ "do": "click", "element": id, "effect": effect });
            judge(&step, &look, None).risk
        };
        assert_eq!(risk(0, "none"), Risk::None);
        assert_eq!(risk(1, "none"), Risk::Ask);
        assert_eq!(risk(2, "none"), Risk::Ask);
        assert_eq!(risk(0, "sends"), Risk::Ask, "the model's word still counts");
    }

    #[test]
    fn the_model_can_only_make_it_stricter() {
        assert_eq!(
            of(json!({"do":"click","element":0,"effect":"deletes"})).0,
            Risk::Click
        );
        assert_eq!(
            of(json!({"do":"click","element":2,"effect":"sends"})).0,
            Risk::Click
        );
    }

    #[test]
    fn enter_sends_in_a_message_field_and_runs_in_a_terminal() {
        assert_eq!(
            of(json!({"do":"keys","keys":"enter"})),
            (Risk::Ask, "sends")
        );
        assert_eq!(
            of(json!({"do":"type","element":3,"text":"selam"})).0,
            Risk::None
        );
        assert_eq!(
            of(json!({"do":"type","element":3,"text":"selam","enter":true})).1,
            "sends"
        );
        let terminal = json!({"window":{"process":"WindowsTerminal"},"elements":[]});
        assert_eq!(
            judge(&json!({"do":"keys","keys":"Enter"}), &terminal, None).effect,
            "runs_command"
        );
        assert_eq!(
            judge(&json!({"do":"type","text":"dir\nrm x"}), &terminal, None).effect,
            "runs_command"
        );
        assert_eq!(
            of(json!({"do":"keys","keys":"shift+delete"})).0,
            Risk::Click
        );
    }

    #[test]
    fn a_click_with_no_place_is_judged_by_what_is_under_the_pointer() {
        let judged = judge(
            &json!({"do":"click"}),
            &look(),
            Some(&json!({"name":"Delete"})),
        );
        assert_eq!(judged.risk, Risk::Click);
    }
}
