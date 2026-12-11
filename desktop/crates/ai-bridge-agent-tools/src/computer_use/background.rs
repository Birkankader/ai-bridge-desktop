//! Working in a window without the mouse or keyboard: the tools that act on a numbered control of a
//! snapshot through the platform's accessibility (press, set text, scroll) and on a window's classic
//! menu bar, so that the user keeps the mouse and the keyboard and the window stays where it is,
//! behind others if it was.
//!
//! The platform does the acting ([`super::Driver::background`], [`super::Driver::window_menu`]; on
//! Windows `win_tree::background` through UI Automation and `win_apps` through the menu calls). What it
//! answers is written out here, so that part is tested without a screen.

use serde_json::{json, Map, Value};

/// The longest text set_control_text takes in one call, in UTF-16 units (as `type`).
pub const MAX_TEXT: usize = 5000;
/// How much of a field's old text an answer shows.
const SHOWN_TEXT: usize = 500;
/// How many menus deep a path may go.
const MAX_MENU_DEPTH: usize = 6;

/// Which way scroll_control scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    pub fn vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }

    /// Toward the end (down or right).
    pub fn forward(self) -> bool {
        matches!(self, Self::Down | Self::Right)
    }

    fn end(self) -> &'static str {
        match self {
            Self::Up => "the top",
            Self::Down => "the bottom",
            Self::Left => "the left end",
            Self::Right => "the right end",
        }
    }
}

/// What to do with a field that already holds text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextMode {
    Replace,
    Append,
}

/// What a background tool asks of a control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Background {
    Press,
    SetText {
        text: String,
        mode: Option<TextMode>,
    },
    Scroll {
        direction: Direction,
        /// About one mouse-wheel notch each.
        amount: u32,
    },
}

/// What the platform did.
#[derive(Debug, Clone, PartialEq)]
pub enum Done {
    Invoked,
    /// Its toggle state afterwards, when it could be read.
    Toggled(Option<&'static str>),
    Selected,
    Expanded,
    Collapsed,
    /// The default action accessibility names for it.
    DefaultAction(String),
    Text {
        before: String,
        /// What it reads afterwards; `None` when that could not be read.
        now: Option<String>,
        expected: String,
        mode: Option<TextMode>,
    },
    Scrolled {
        direction: Direction,
        /// Whether it moved at all (it was not at the end already).
        moved: bool,
        vertical: Option<f64>,
        horizontal: Option<f64>,
    },
}

/// The tool names, for the dispatcher.
pub const CONTROL_TOOLS: [&str; 3] = ["press_control", "set_control_text", "scroll_control"];

/// What a background control tool was asked, from its arguments (the label is read by the server).
pub fn action(name: &str, args: &Map<String, Value>) -> Result<Background, String> {
    match name {
        "press_control" => Ok(Background::Press),
        "set_control_text" => {
            let text = match args.get("text").and_then(Value::as_str) {
                Some(text) => text.to_string(),
                None => return Err("text must be a string".to_string()),
            };
            if crate::jsfmt::utf16_len(&text) > MAX_TEXT {
                return Err(format!("text is limited to {MAX_TEXT} characters per call"));
            }
            let mode = match args.get("mode") {
                None | Some(Value::Null) => None,
                Some(Value::String(mode)) if mode == "replace" => Some(TextMode::Replace),
                Some(Value::String(mode)) if mode == "append" => Some(TextMode::Append),
                Some(_) => return Err("mode must be replace or append".to_string()),
            };
            Ok(Background::SetText { text, mode })
        }
        "scroll_control" => {
            let direction = match args.get("direction").and_then(Value::as_str) {
                Some("up") => Direction::Up,
                Some("down") => Direction::Down,
                Some("left") => Direction::Left,
                Some("right") => Direction::Right,
                _ => return Err("direction must be up, down, left or right".to_string()),
            };
            let amount = match args.get("amount") {
                None | Some(Value::Null) => 3.0,
                Some(value) => value
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("amount must be a number")?,
            };
            Ok(Background::Scroll {
                direction,
                amount: (crate::jsfmt::js_round(amount) as i64).clamp(1, 20) as u32,
            })
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

fn shown(text: &str) -> String {
    let mut kept: String = text.chars().take(SHOWN_TEXT).collect();
    if kept.len() < text.len() {
        kept.push('\u{2026}');
    }
    kept
}

/// The text a field gets: `text` in an empty field, else as `mode` says. A field that holds text and
/// no mode is refused, so a draft is never written over by accident.
pub fn new_text(before: &str, text: &str, mode: Option<TextMode>) -> Result<String, String> {
    match mode {
        _ if before.is_empty() => Ok(text.to_string()),
        Some(TextMode::Replace) => Ok(text.to_string()),
        Some(TextMode::Append) => Ok(format!("{before}{text}")),
        None => Err(format!(
            "it already holds {:?}. Pass mode: replace to put the text in its place, or mode: append to add it after.",
            shown(before)
        )),
    }
}

fn percent(p: f64) -> String {
    format!("{}%", crate::jsfmt::js_round(p.clamp(0.0, 100.0)))
}

/// The answer the model reads. `what` names the control (`[3] Button "OK"`).
pub fn report(what: &str, done: &Done) -> String {
    match done {
        Done::Invoked => format!("Pressed {what}, without the mouse."),
        Done::Toggled(Some(state)) => format!("Toggled {what}; it is {state} now."),
        Done::Toggled(None) => format!("Toggled {what}."),
        Done::Selected => format!("Selected {what}."),
        Done::Expanded => format!("Expanded {what}."),
        Done::Collapsed => format!("Collapsed {what}."),
        Done::DefaultAction(action) if action.trim().is_empty() => {
            format!("Did the default action of {what}.")
        }
        Done::DefaultAction(action) => format!("Did {:?} on {what}.", action.trim()),
        Done::Text {
            before,
            now,
            expected,
            mode,
        } => {
            let mut answer = match now {
                Some(now) if now == expected => {
                    format!("Set the text of {what}; it reads {:?} now.", shown(now))
                }
                Some(now) => format!(
                    "Set the text of {what}, but it reads {:?} rather than what was set: the app may have changed or refused it. Take a snapshot to see.",
                    shown(now)
                ),
                None => format!("Set the text of {what}; it could not be read back."),
            };
            if *mode == Some(TextMode::Replace) && !before.is_empty() {
                answer.push_str(&format!(" It held {:?} before.", shown(before)));
            }
            answer
        }
        Done::Scrolled {
            direction,
            moved,
            vertical,
            horizontal,
        } => {
            let at = if direction.vertical() {
                vertical.map(|p| format!("{} down", percent(p)))
            } else {
                horizontal.map(|p| format!("{} across", percent(p)))
            };
            match (moved, at) {
                (false, _) => format!(
                    "{what} is already at {}; nothing scrolled.",
                    direction.end()
                ),
                (true, Some(at)) => format!("Scrolled {what}; it is {at} now."),
                (true, None) => format!("Scrolled {what}."),
            }
        }
    }
}

// --- Menu bar -------------------------------------------------------------------------------------

/// One item of a menu as the platform reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub title: String,
    pub shortcut: Option<String>,
    pub enabled: bool,
    pub checked: bool,
    pub submenu: bool,
}

impl MenuItem {
    /// An item from the text Windows keeps for it: `&Save\tCtrl+S` is "Save" with "Ctrl+S".
    pub fn from_text(text: &str, enabled: bool, checked: bool, submenu: bool) -> Self {
        let (title, shortcut) = match text.split_once('\t') {
            Some((title, shortcut)) => (title, Some(shortcut.trim().to_string())),
            None => (text, None),
        };
        let mut plain = String::new();
        let mut chars = title.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '&' {
                if chars.peek() == Some(&'&') {
                    plain.push('&');
                    chars.next();
                }
                continue;
            }
            plain.push(c);
        }
        Self {
            title: plain.trim().to_string(),
            shortcut: shortcut.filter(|s| !s.is_empty()),
            enabled,
            checked,
            submenu,
        }
    }

    /// Whether `wanted` names this item: case and a trailing ellipsis do not matter.
    pub fn matches(&self, wanted: &str) -> bool {
        fn plain(text: &str) -> String {
            text.trim()
                .trim_end_matches("...")
                .trim_end_matches('\u{2026}')
                .trim()
                .to_lowercase()
        }
        !self.title.is_empty()
            && plain(&self.title) == plain(&MenuItem::from_text(wanted, true, false, false).title)
    }
}

/// What window_menu did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAnswer {
    /// The items of the menu at `path` (the menu bar when it is empty).
    Listed {
        path: Vec<String>,
        items: Vec<MenuItem>,
    },
    /// The command at `path` was chosen.
    Chose { path: Vec<String> },
}

/// window_menu's `path`: the titles from the menu bar down.
pub fn menu_path(args: &Map<String, Value>) -> Result<Vec<String>, String> {
    let path = match args.get("path") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::String(one)) => vec![Value::String(one.clone())],
        Some(Value::Array(path)) => path.clone(),
        Some(_) => {
            return Err(
                "path must be a list of menu titles, such as [\"File\", \"Save\"]".to_string(),
            )
        }
    };
    if path.len() > MAX_MENU_DEPTH {
        return Err(format!("path goes at most {MAX_MENU_DEPTH} menus deep"));
    }
    path.into_iter()
        .map(|title| match title {
            Value::String(title) if !title.trim().is_empty() => Ok(title.trim().to_string()),
            _ => Err("each title of path must be a menu item's text".to_string()),
        })
        .collect()
}

/// Where a path leads, as the answers name it.
pub fn path_name(path: &[String]) -> String {
    if path.is_empty() {
        "the menu bar".to_string()
    } else {
        path.join(" \u{203a} ")
    }
}

/// The items a path did not find, named for the model.
pub fn missing_item(wanted: &str, path: &[String], items: &[MenuItem]) -> String {
    let titles: Vec<String> = items
        .iter()
        .filter(|i| !i.title.is_empty())
        .map(|i| format!("{:?}", i.title))
        .collect();
    format!(
        "There is no {wanted:?} in {}. It has: {}.",
        path_name(path),
        if titles.is_empty() {
            "nothing with a title".to_string()
        } else {
            titles.join(", ")
        }
    )
}

/// window_menu's answer.
pub fn menu_text(window: &str, answer: &MenuAnswer) -> String {
    match answer {
        MenuAnswer::Chose { path } => format!(
            "Chose {} in {window:?}, without opening the menu. Take a snapshot or a screenshot to see what it did.",
            path_name(path)
        ),
        MenuAnswer::Listed { path, items } => {
            let mut lines = vec![format!("{} of {window:?}:", path_name(path))];
            if items.is_empty() {
                lines.push("(empty)".to_string());
            }
            for item in items {
                let mut line = format!(
                    "- {}",
                    if item.title.is_empty() {
                        "(drawn by the app, no text)"
                    } else {
                        &item.title
                    }
                );
                if item.submenu {
                    line.push_str(" \u{203a}");
                }
                if let Some(shortcut) = &item.shortcut {
                    line.push_str(&format!(" ({shortcut})"));
                }
                if item.checked {
                    line.push_str(", checked");
                }
                if !item.enabled {
                    line.push_str(", disabled");
                }
                lines.push(line);
            }
            lines.push(format!(
                "Add a title to path to open a menu (\u{203a}) or to choose a command, e.g. {}.",
                json!(path
                    .iter()
                    .cloned()
                    .chain(items.iter().find(|i| i.enabled && !i.title.is_empty()).map(|i| i.title.clone()))
                    .collect::<Vec<_>>())
            ));
            lines.join("\n")
        }
    }
}

// --- The tools ------------------------------------------------------------------------------------

/// The tools that come with a desktop reader that can act through accessibility.
pub fn tools() -> Vec<Value> {
    let label = json!({ "type": "integer", "minimum": 1, "description": "A number from the latest snapshot." });
    vec![
        json!({
            "name": "press_control",
            "description": "Press a numbered control of the latest snapshot through Windows accessibility: a button is pressed, a check box or switch toggled, a list, tab or tree item selected, a tree node expanded or collapsed. The mouse and keyboard stay with the user and the window is not brought to the front, so its window may be behind others: snapshot with window numbers the controls of one window even when it is covered. Opening a drop-down list or a menu is refused, as is a control that offers no such action; then use left_click with the label, which takes the mouse. A window the app opens in answer may still come to the front.",
            "inputSchema": {
                "type": "object",
                "properties": { "label": label },
                "required": ["label"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "set_control_text",
            "description": "Set the text of a numbered text field of the latest snapshot through Windows accessibility, without the keyboard and without bringing its window to the front, then read it back. When the field already holds text, mode says what to do with it: replace (what it held is returned) or append; without mode such a field is refused, so nothing is written over by accident. Password fields are refused (ask the user to type those), and so are fields that do not take text this way, as rich-text editors, documents and chat message boxes often do: use type with the label for them, which takes the keyboard.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "label": label,
                    "text": { "type": "string" },
                    "mode": { "type": "string", "enum": ["replace", "append"], "description": "What to do with text the field already holds." },
                },
                "required": ["label", "text"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "scroll_control",
            "description": "Scroll the area a numbered control of the latest snapshot is in (or the area itself) through Windows accessibility, without the mouse and without bringing its window to the front. Says how far it is scrolled afterwards. Take a snapshot again to see what came into view.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "label": label,
                    "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                    "amount": { "type": "number", "description": "1-20 steps of about a mouse-wheel notch each (default 3)." },
                },
                "required": ["label", "direction"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "window_menu",
            "description": "Read or use the classic menu bar (File, Edit, View...) of a window without opening a menu and without bringing the window to the front. Without path it lists the menu bar; a path to a menu lists its items with their shortcuts and states, and a path to a command chooses it, as clicking it would (use this in place of shortcuts such as Ctrl+S). Apps with a ribbon or a menu strip of their own have no such menu bar: their commands are controls, for snapshot and press_control.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "window": { "type": "string", "description": "A part of the window's title, or its process id." },
                    "path": { "type": "array", "items": { "type": "string" }, "description": "Menu titles from the menu bar down, e.g. [\"File\", \"Save As\"]." },
                },
                "required": ["window"],
                "additionalProperties": false,
            },
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn reads_each_tools_arguments() {
        assert_eq!(
            action("press_control", &args(json!({}))),
            Ok(Background::Press)
        );
        assert_eq!(
            action(
                "set_control_text",
                &args(json!({ "text": "hi", "mode": "append" }))
            ),
            Ok(Background::SetText {
                text: "hi".into(),
                mode: Some(TextMode::Append)
            })
        );
        assert_eq!(
            action("set_control_text", &args(json!({ "text": "hi" }))),
            Ok(Background::SetText {
                text: "hi".into(),
                mode: None
            })
        );
        assert!(action("set_control_text", &args(json!({}))).is_err());
        assert!(action(
            "set_control_text",
            &args(json!({ "text": "a", "mode": "over" }))
        )
        .is_err());
        assert!(action(
            "set_control_text",
            &args(json!({ "text": "x".repeat(MAX_TEXT + 1) }))
        )
        .unwrap_err()
        .contains("5000"));
        assert_eq!(
            action("scroll_control", &args(json!({ "direction": "down" }))),
            Ok(Background::Scroll {
                direction: Direction::Down,
                amount: 3
            })
        );
        assert_eq!(
            action(
                "scroll_control",
                &args(json!({ "direction": "left", "amount": 99 }))
            ),
            Ok(Background::Scroll {
                direction: Direction::Left,
                amount: 20
            })
        );
        assert!(action("scroll_control", &args(json!({ "direction": "in" }))).is_err());
    }

    #[test]
    fn a_field_that_holds_text_is_written_over_only_when_asked() {
        assert_eq!(new_text("", "new", None), Ok("new".to_string()));
        assert_eq!(
            new_text("old", "new", Some(TextMode::Replace)),
            Ok("new".to_string())
        );
        assert_eq!(
            new_text("old", " new", Some(TextMode::Append)),
            Ok("old new".to_string())
        );
        let refused = new_text("a draft", "new", None).unwrap_err();
        assert!(refused.contains("\"a draft\""), "{refused}");
        assert!(refused.contains("mode: replace") && refused.contains("mode: append"));
    }

    #[test]
    fn says_what_was_done_and_what_a_field_reads_now() {
        let what = "[3] Button \"OK\"";
        assert_eq!(
            report(what, &Done::Invoked),
            "Pressed [3] Button \"OK\", without the mouse."
        );
        assert_eq!(
            report(what, &Done::Toggled(Some("on"))),
            "Toggled [3] Button \"OK\"; it is on now."
        );
        assert_eq!(
            report(what, &Done::DefaultAction("Jump".into())),
            "Did \"Jump\" on [3] Button \"OK\"."
        );
        let field = "[5] Edit \"Name\"";
        let set = |now: Option<&str>, mode| Done::Text {
            before: "old".into(),
            now: now.map(str::to_string),
            expected: "new".into(),
            mode,
        };
        assert_eq!(
            report(field, &set(Some("new"), Some(TextMode::Replace))),
            "Set the text of [5] Edit \"Name\"; it reads \"new\" now. It held \"old\" before."
        );
        assert!(report(field, &set(Some("new"), Some(TextMode::Append))).ends_with("now."));
        assert!(report(field, &set(Some("NEW"), None)).contains("rather than what was set"));
        assert!(report(field, &set(None, None)).contains("could not be read back"));
        let long = "x".repeat(SHOWN_TEXT + 10);
        let answer = report(
            field,
            &Done::Text {
                before: long.clone(),
                now: Some("y".into()),
                expected: "y".into(),
                mode: Some(TextMode::Replace),
            },
        );
        assert!(answer.contains('\u{2026}') && !answer.contains(&long));
    }

    #[test]
    fn says_how_far_an_area_is_scrolled_or_that_it_was_at_the_end() {
        let what = "[7] List";
        let scrolled = |direction, moved| Done::Scrolled {
            direction,
            moved,
            vertical: Some(41.6),
            horizontal: None,
        };
        assert_eq!(
            report(what, &scrolled(Direction::Down, true)),
            "Scrolled [7] List; it is 42% down now."
        );
        assert_eq!(
            report(what, &scrolled(Direction::Down, false)),
            "[7] List is already at the bottom; nothing scrolled."
        );
        assert_eq!(
            report(what, &scrolled(Direction::Right, true)),
            "Scrolled [7] List."
        );
    }

    #[test]
    fn reads_menu_texts_and_matches_titles_loosely() {
        let save = MenuItem::from_text("&Save As...\tCtrl+Shift+S", true, false, false);
        assert_eq!(save.title, "Save As...");
        assert_eq!(save.shortcut.as_deref(), Some("Ctrl+Shift+S"));
        assert!(save.matches("save as"));
        assert!(save.matches("Save As…"));
        assert!(save.matches("&Save As..."));
        assert!(!save.matches("Save"));
        let both = MenuItem::from_text("Fish && &Chips", true, false, true);
        assert_eq!(both.title, "Fish & Chips");
        assert!(!MenuItem::from_text("", true, false, false).matches(""));
    }

    #[test]
    fn reads_the_path_and_lists_a_menu_with_its_states() {
        assert_eq!(menu_path(&args(json!({}))), Ok(Vec::new()));
        assert_eq!(
            menu_path(&args(json!({ "path": "File" }))),
            Ok(vec!["File".to_string()])
        );
        assert_eq!(
            menu_path(&args(json!({ "path": [" File ", "Save"] }))),
            Ok(vec!["File".to_string(), "Save".to_string()])
        );
        assert!(menu_path(&args(json!({ "path": ["File", ""] }))).is_err());
        assert!(menu_path(&args(json!({ "path": [1] }))).is_err());
        assert!(menu_path(&args(
            json!({ "path": ["a", "b", "c", "d", "e", "f", "g"] })
        ))
        .is_err());

        let items = vec![
            MenuItem::from_text("&Undo\tCtrl+Z", false, false, false),
            MenuItem::from_text("Word &Wrap", true, true, false),
            MenuItem::from_text("&Recent", true, false, true),
            MenuItem::from_text("", true, false, false),
        ];
        let listed = menu_text(
            "Untitled - Notepad",
            &MenuAnswer::Listed {
                path: vec!["Edit".into()],
                items: items.clone(),
            },
        );
        assert_eq!(
            listed,
            "Edit of \"Untitled - Notepad\":\n- Undo (Ctrl+Z), disabled\n- Word Wrap, checked\n- Recent \u{203a}\n- (drawn by the app, no text)\nAdd a title to path to open a menu (\u{203a}) or to choose a command, e.g. [\"Edit\",\"Word Wrap\"]."
        );
        assert_eq!(
            menu_text("Paint", &MenuAnswer::Chose { path: vec!["File".into(), "Save".into()] }),
            "Chose File \u{203a} Save in \"Paint\", without opening the menu. Take a snapshot or a screenshot to see what it did."
        );
        assert_eq!(
            missing_item("Sav", &["File".to_string()], &items),
            "There is no \"Sav\" in File. It has: \"Undo\", \"Word Wrap\", \"Recent\"."
        );
        assert!(missing_item("x", &[], &[]).contains("in the menu bar"));
    }

    #[test]
    fn every_tool_has_an_object_schema_that_names_its_required_fields() {
        for tool in tools() {
            let schema = &tool["inputSchema"];
            assert_eq!(schema["type"], "object");
            for required in schema["required"].as_array().unwrap() {
                assert!(schema["properties"]
                    .get(required.as_str().unwrap())
                    .is_some());
            }
        }
    }
}
