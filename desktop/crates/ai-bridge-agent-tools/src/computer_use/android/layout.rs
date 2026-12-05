//! What `uiautomator dump` says about an Android screen: its elements as accessibility tools see
//! them, the ones worth acting on, and those as text for the model.
//!
//! A Flutter app shows here through its semantics: a `Text` or a button's label is the element's
//! `content-desc` (or `text` for a field), and `Semantics(identifier: …)` is its `resource-id`.

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use crate::computer_use::driver::ScreenSize;
use crate::jsfmt::js_round;

/// How long a label may be in the list; longer text is cut with an ellipsis.
const MAX_LABEL: usize = 120;
/// What a nameless clickable element takes from the text inside it.
const MAX_INNER_LABEL: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i64,
    pub top: i64,
    pub right: i64,
    pub bottom: i64,
}

impl Rect {
    pub fn width(&self) -> i64 {
        self.right - self.left
    }
    pub fn height(&self) -> i64 {
        self.bottom - self.top
    }
    pub fn center(&self) -> (i64, i64) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

/// `[0,0][1080,2400]`.
fn parse_bounds(value: &str) -> Option<Rect> {
    let numbers: Vec<i64> = value
        .split(['[', ']', ','])
        .filter(|part| !part.is_empty())
        .map(|part| part.trim().parse().ok())
        .collect::<Option<_>>()?;
    match numbers.as_slice() {
        [left, top, right, bottom] => Some(Rect {
            left: *left,
            top: *top,
            right: *right,
            bottom: *bottom,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub parent: Option<usize>,
    pub class: String,
    pub package: String,
    pub text: String,
    pub description: String,
    pub hint: String,
    pub id: String,
    pub bounds: Option<Rect>,
    pub clickable: bool,
    pub long_clickable: bool,
    pub checkable: bool,
    pub checked: bool,
    pub scrollable: bool,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub password: bool,
}

impl Node {
    /// `Button` of `android.widget.Button`.
    pub fn kind(&self) -> &str {
        self.class.rsplit('.').next().unwrap_or(&self.class)
    }

    pub fn editable(&self) -> bool {
        self.kind().contains("EditText")
    }

    fn interactive(&self) -> bool {
        self.clickable
            || self.long_clickable
            || self.checkable
            || self.scrollable
            || self.editable()
    }

    fn has_words(&self) -> bool {
        !self.text.trim().is_empty()
            || !self.description.trim().is_empty()
            || !self.hint.trim().is_empty()
    }
}

/// One `uiautomator dump`.
#[derive(Debug, Default)]
pub struct Dump {
    /// 0 to 3, quarter turns from the display's natural orientation.
    pub rotation: i64,
    pub nodes: Vec<Node>,
}

impl Dump {
    /// The display size in the orientation of this dump, from the natural one `wm size` gives.
    pub fn display(&self, natural: ScreenSize) -> ScreenSize {
        if self.rotation % 2 == 1 {
            ScreenSize {
                width: natural.height,
                height: natural.width,
            }
        } else {
            natural
        }
    }
}

/// The XML in what `uiautomator dump` printed: `exec-out … /dev/tty` writes a line of its own
/// after it.
pub fn xml_part(output: &[u8]) -> Option<&[u8]> {
    let start = find(output, b"<?xml").or_else(|| find(output, b"<hierarchy"))?;
    let end_tag = b"</hierarchy>";
    let end = rfind(output, end_tag)? + end_tag.len();
    (end > start).then(|| &output[start..end])
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

pub fn parse(xml: &[u8]) -> Result<Dump, String> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut buffer = Vec::new();
    let mut dump = Dump::default();
    // The open `node` elements, innermost last.
    let mut open: Vec<usize> = Vec::new();
    let mut seen_hierarchy = false;
    loop {
        buffer.clear();
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| format!("The screen's description could not be read: {error}"))?;
        match event {
            Event::Start(start) => {
                let attributes: Vec<(String, String)> = start
                    .attributes()
                    .flatten()
                    .map(|a| {
                        let key: &str = a.key.as_ref();
                        (
                            key.to_string(),
                            a.normalized_value(XmlVersion::Implicit1_0)
                                .map(|v| v.into_owned())
                                .unwrap_or_default(),
                        )
                    })
                    .collect();
                let value = |key: &str| {
                    attributes
                        .iter()
                        .find(|(k, _)| k == key)
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("")
                };
                let flag = |key: &str| value(key) == "true";
                let qname = start.name();
                let name: &str = qname.as_ref();
                match name {
                    "hierarchy" => {
                        seen_hierarchy = true;
                        dump.rotation = value("rotation").parse().unwrap_or(0);
                    }
                    "node" => {
                        let node = Node {
                            parent: open.last().copied(),
                            class: value("class").to_string(),
                            package: value("package").to_string(),
                            text: value("text").to_string(),
                            description: value("content-desc").to_string(),
                            hint: value("hint").to_string(),
                            id: value("resource-id").to_string(),
                            bounds: parse_bounds(value("bounds")),
                            clickable: flag("clickable"),
                            long_clickable: flag("long-clickable"),
                            checkable: flag("checkable"),
                            checked: flag("checked"),
                            scrollable: flag("scrollable"),
                            enabled: value("enabled") != "false",
                            focused: flag("focused"),
                            selected: flag("selected"),
                            password: flag("password"),
                        };
                        dump.nodes.push(node);
                        open.push(dump.nodes.len() - 1);
                    }
                    _ => {}
                }
            }
            Event::End(end) => {
                let qname = end.name();
                let name: &str = qname.as_ref();
                if name == "node" {
                    open.pop();
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !seen_hierarchy {
        return Err("The screen's description has no hierarchy element.".into());
    }
    Ok(dump)
}

/// An element the list offers, with where it is in display pixels.
#[derive(Debug, Clone)]
pub struct Element {
    pub node: usize,
    pub bounds: Rect,
    /// Its words, or for a nameless clickable element the words inside it.
    pub label: String,
    pub label_inside: bool,
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{}…", kept.trim_end())
}

fn own_label(node: &Node) -> String {
    let text = collapse(&node.text);
    let description = collapse(&node.description);
    let hint = collapse(&node.hint);
    if !text.is_empty() {
        text
    } else if !description.is_empty() {
        description
    } else {
        hint
    }
}

/// The words of the elements inside `index`, in order.
fn inner_label(dump: &Dump, index: usize) -> String {
    let mut words: Vec<String> = Vec::new();
    for node in dump.nodes.iter().skip(index + 1) {
        let mut ancestor = node.parent;
        let mut inside = false;
        while let Some(a) = ancestor {
            if a == index {
                inside = true;
                break;
            }
            ancestor = dump.nodes[a].parent;
        }
        if !inside {
            // Descendants come right after their element, so the first node outside ends them.
            break;
        }
        let label = own_label(node);
        if !label.is_empty() && !words.contains(&label) {
            words.push(label);
        }
        if words.join(" ").chars().count() > MAX_INNER_LABEL {
            break;
        }
    }
    cut(&words.join(" "), MAX_INNER_LABEL)
}

/// The elements worth listing: the ones with words and the ones that can be acted on, that take up
/// some of the display.
pub fn elements(dump: &Dump, display: ScreenSize) -> Vec<Element> {
    dump.nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            let bounds = node.bounds?;
            if bounds.width() <= 0
                || bounds.height() <= 0
                || bounds.right <= 0
                || bounds.bottom <= 0
                || bounds.left >= display.width
                || bounds.top >= display.height
            {
                return None;
            }
            if !node.has_words() && !node.interactive() {
                return None;
            }
            let own = own_label(node);
            let (label, label_inside) = if own.is_empty() && (node.clickable || node.long_clickable)
            {
                let inner = inner_label(dump, index);
                let inside = !inner.is_empty();
                (inner, inside)
            } else {
                (own, false)
            };
            Some(Element {
                node: index,
                bounds,
                label: cut(&label, MAX_LABEL),
                label_inside,
            })
        })
        .collect()
}

/// Display pixels to the pixels the model works in, and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    pub display: ScreenSize,
    pub shot: ScreenSize,
}

impl Scale {
    pub fn to_shot(self, x: i64, y: i64) -> (i64, i64) {
        (
            js_round(x as f64 * self.shot.width as f64 / self.display.width as f64) as i64,
            js_round(y as f64 * self.shot.height as f64 / self.display.height as f64) as i64,
        )
    }

    pub fn to_display(self, x: f64, y: f64) -> (i64, i64) {
        (
            js_round(x * self.display.width as f64 / self.shot.width as f64) as i64,
            js_round(y * self.display.height as f64 / self.shot.height as f64) as i64,
        )
    }
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| format!("\"{text}\""))
}

/// One line of the list: `12. Button "Sign in" #login, clickable, at 288,910 (box 32,880 512x60)`.
pub fn element_line(
    dump: &Dump,
    element: &Element,
    target: usize,
    scale: &Scale,
    app: &str,
) -> String {
    let node = &dump.nodes[element.node];
    let mut line = format!("{target}. {}", node.kind());
    if !element.label.is_empty() {
        line.push(' ');
        line.push_str(&quoted(&element.label));
        if element.label_inside {
            line.push_str(" (text inside)");
        }
    } else {
        line.push_str(" (no label)");
    }
    let text = collapse(&node.text);
    let description = collapse(&node.description);
    if !text.is_empty() && !description.is_empty() && description != text {
        line.push_str(&format!(
            " description {}",
            quoted(&cut(&description, MAX_LABEL))
        ));
    }
    let hint = collapse(&node.hint);
    if !hint.is_empty() && hint != element.label {
        line.push_str(&format!(" hint {}", quoted(&cut(&hint, MAX_LABEL))));
    }
    if !node.id.is_empty() {
        line.push_str(&format!(" #{}", node.id));
    }
    let mut states: Vec<&str> = Vec::new();
    if node.editable() {
        states.push("text field");
    }
    if node.password {
        states.push("password");
    }
    if node.clickable {
        states.push("clickable");
    }
    if node.long_clickable {
        states.push("long-clickable");
    }
    if node.scrollable {
        states.push("scrollable");
    }
    if node.checkable {
        states.push(if node.checked {
            "checked"
        } else {
            "not checked"
        });
    }
    if node.selected {
        states.push("selected");
    }
    if node.focused {
        states.push("focused");
    }
    if !node.enabled {
        states.push("disabled");
    }
    if !states.is_empty() {
        line.push_str(", ");
        line.push_str(&states.join(", "));
    }
    let (cx, cy) = element.bounds.center();
    let (x, y) = scale.to_shot(cx, cy);
    let (left, top) = scale.to_shot(element.bounds.left, element.bounds.top);
    let (right, bottom) = scale.to_shot(element.bounds.right, element.bounds.bottom);
    line.push_str(&format!(
        ", at {x},{y} (box {left},{top} {}x{})",
        right - left,
        bottom - top
    ));
    if !node.package.is_empty() && node.package != app {
        line.push_str(&format!(" [{}]", node.package));
    }
    line
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A Flutter login screen as `uiautomator dump` gives it, with the line `exec-out … /dev/tty`
    /// adds at its end.
    pub const LOGIN: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.example.shop" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2400]"><node index="0" text="" resource-id="" class="android.view.View" package="com.example.shop" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2400]"><node index="0" text="" resource-id="" class="android.view.View" package="com.example.shop" content-desc="Welcome back" checkable="false" checked="false" clickable="false" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[60,300][1020,420]" /><node index="1" text="" resource-id="" class="android.widget.EditText" package="com.example.shop" content-desc="" hint="E-mail" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="true" scrollable="false" long-clickable="true" password="false" selected="false" bounds="[60,600][1020,760]" /><node index="2" text="&#8226;&#8226;&#8226;" resource-id="" class="android.widget.EditText" package="com.example.shop" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="true" password="true" selected="false" bounds="[60,800][1020,960]" /><node index="3" text="" resource-id="login_button" class="android.widget.Button" package="com.example.shop" content-desc="Sign in &amp; go" checkable="false" checked="false" clickable="true" enabled="false" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[60,1760][1020,1880]" /><node index="4" text="" resource-id="" class="android.widget.Button" package="com.example.shop" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[940,120][1040,220]" /><node index="5" text="" resource-id="" class="android.widget.CheckBox" package="com.example.shop" content-desc="Remember me" checkable="true" checked="true" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[60,1000][1020,1100]" /><node index="6" text="" resource-id="" class="android.view.View" package="com.example.shop" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[60,1200][1020,1300]"><node index="0" text="" resource-id="" class="android.view.View" package="com.example.shop" content-desc="Forgot password?" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[80,1220][600,1280]" /></node><node index="7" text="" resource-id="" class="android.view.View" package="com.example.shop" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][0,0]" /></node></node></hierarchy>UI hierchary dumped to: /dev/tty
"#;

    fn natural() -> ScreenSize {
        ScreenSize {
            width: 1080,
            height: 2400,
        }
    }

    #[test]
    fn takes_the_xml_out_of_what_the_dump_printed() {
        let xml = xml_part(LOGIN.as_bytes()).unwrap();
        assert!(xml.starts_with(b"<?xml"));
        assert!(xml.ends_with(b"</hierarchy>"));
        assert_eq!(xml_part(b"ERROR: could not get idle state."), None);
    }

    #[test]
    fn reads_the_nodes_their_words_states_and_boxes() {
        let dump = parse(xml_part(LOGIN.as_bytes()).unwrap()).unwrap();
        assert_eq!(dump.rotation, 0);
        assert_eq!(dump.nodes.len(), 11);
        let button = &dump.nodes[5];
        assert_eq!(button.kind(), "Button");
        assert_eq!(button.description, "Sign in & go");
        assert_eq!(button.id, "login_button");
        assert!(!button.enabled);
        assert_eq!(
            button.bounds,
            Some(Rect {
                left: 60,
                top: 1760,
                right: 1020,
                bottom: 1880
            })
        );
        assert_eq!(dump.nodes[3].hint, "E-mail");
        assert_eq!(dump.nodes[4].text, "•••");
        assert_eq!(dump.nodes[9].parent, Some(8));
        assert_eq!(dump.nodes[2].parent, Some(1));
    }

    #[test]
    fn lists_what_has_words_or_can_be_acted_on() {
        let dump = parse(xml_part(LOGIN.as_bytes()).unwrap()).unwrap();
        let listed = elements(&dump, natural());
        let labels: Vec<(&str, &str, bool)> = listed
            .iter()
            .map(|e| (dump.nodes[e.node].kind(), e.label.as_str(), e.label_inside))
            .collect();
        assert_eq!(
            labels,
            vec![
                ("View", "Welcome back", false),
                ("EditText", "E-mail", false),
                ("EditText", "•••", false),
                ("Button", "Sign in & go", false),
                ("Button", "", false),
                ("CheckBox", "Remember me", false),
                ("View", "Forgot password?", true),
                ("View", "Forgot password?", false),
            ]
        );
    }

    #[test]
    fn a_line_says_what_the_element_is_and_where_in_shot_pixels() {
        let dump = parse(xml_part(LOGIN.as_bytes()).unwrap()).unwrap();
        let listed = elements(&dump, natural());
        let scale = Scale {
            display: natural(),
            shot: ScreenSize {
                width: 540,
                height: 1200,
            },
        };
        let app = "com.example.shop";
        let lines: Vec<String> = listed
            .iter()
            .enumerate()
            .map(|(i, e)| element_line(&dump, e, i + 1, &scale, app))
            .collect();
        assert_eq!(
            lines,
            vec![
                r#"1. View "Welcome back", at 270,180 (box 30,150 480x60)"#,
                r#"2. EditText "E-mail", text field, clickable, long-clickable, focused, at 270,340 (box 30,300 480x80)"#,
                r#"3. EditText "•••", text field, password, clickable, long-clickable, at 270,440 (box 30,400 480x80)"#,
                r##"4. Button "Sign in & go" #login_button, clickable, disabled, at 270,910 (box 30,880 480x60)"##,
                r#"5. Button (no label), clickable, at 495,85 (box 470,60 50x50)"#,
                r#"6. CheckBox "Remember me", clickable, checked, at 270,525 (box 30,500 480x50)"#,
                r#"7. View "Forgot password?" (text inside), clickable, at 270,625 (box 30,600 480x50)"#,
                r#"8. View "Forgot password?", at 170,625 (box 40,610 260x30)"#,
            ]
        );
    }

    #[test]
    fn another_app_on_the_screen_is_named() {
        let xml = r#"<hierarchy rotation="1"><node class="android.widget.Button" package="com.android.permissioncontroller" text="Allow" content-desc="" resource-id="com.android.permissioncontroller:id/permission_allow_button" clickable="true" enabled="true" bounds="[100,200][300,260]"/></hierarchy>"#;
        let dump = parse(xml.as_bytes()).unwrap();
        assert_eq!(dump.rotation, 1);
        let display = dump.display(natural());
        assert_eq!(
            display,
            ScreenSize {
                width: 2400,
                height: 1080
            }
        );
        let listed = elements(&dump, display);
        let scale = Scale {
            display,
            shot: display,
        };
        assert_eq!(
            element_line(&dump, &listed[0], 1, &scale, "com.example.shop"),
            r#"1. Button "Allow" #com.android.permissioncontroller:id/permission_allow_button, clickable, at 200,230 (box 100,200 200x60) [com.android.permissioncontroller]"#
        );
    }

    #[test]
    fn a_damaged_description_is_an_error() {
        assert!(parse(b"<node bounds=\"[0,0][1,1]\">").is_err());
        assert!(parse(b"not xml at all").is_err());
    }

    #[test]
    fn scales_both_ways() {
        let scale = Scale {
            display: natural(),
            shot: ScreenSize {
                width: 576,
                height: 1280,
            },
        };
        assert_eq!(scale.to_shot(540, 1200), (288, 640));
        assert_eq!(scale.to_display(288.0, 640.0), (540, 1200));
    }
}
