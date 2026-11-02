//! window_layout: a desktop window's controls as text, from the UI tree the app shows to accessibility
//! tools, so a model that cannot see images can still say "the Cancel button sits 4 px lower than OK".
//!
//! Ports `backend/src/agent-tools/computer-use/window-layout.ts`. The web tools do the same for pages
//! ([`crate::web::format`]); the box geometry is shared ([`crate::layout`]).
//!
//! The platform reader (`win_tree` on Windows) reports the window and its elements in screen pixels
//! with the properties its source names. Here they are checked, put in tree order, given refs, scaled
//! to the screenshot pixels the other computer-use tools take, and searched for layout slips.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::driver::{ScreenSize, WindowQuery};
use crate::jsfmt::{clip, js_num, js_round, json_string};
use crate::layout::{outside_by, overlap_size, sibling_pairs, Axis, Box4, Boxed, SiblingPair};

pub type Rect = [f64; 4];

/// One element as the reader reports it: UI Automation's properties, or the Java Access Bridge's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawElement {
    pub parent: isize,
    pub control_type: Option<String>,
    pub name: Option<String>,
    pub automation_id: Option<String>,
    pub class_name: Option<String>,
    pub framework_id: Option<String>,
    /// x, y, width, height in screen pixels.
    pub bounding_rectangle: Option<Rect>,
    pub is_enabled: Option<bool>,
    pub is_offscreen: Option<bool>,
    pub has_keyboard_focus: Option<bool>,
    pub is_password: Option<bool>,
    pub is_scroll_pattern_available: Option<bool>,
    pub toggle_state: Option<String>,
    pub is_selected: Option<bool>,
    pub value: Option<String>,
    /// The Java Access Bridge's role and comma-separated states, in en_US.
    pub role: Option<String>,
    pub description: Option<String>,
    pub states: Option<String>,
    pub children_count: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowSummary {
    pub title: String,
    pub pid: i64,
    pub process: Option<String>,
    pub class_name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowInfo {
    pub summary: WindowSummary,
    pub framework_id: Option<String>,
    /// The frame as drawn, in screen pixels.
    pub bounding_rectangle: Option<Rect>,
    pub is_minimized: Option<bool>,
    pub is_foreground: Option<bool>,
    pub is_not_responding: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeSource {
    Uia,
    JavaAccessBridge,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowTree {
    /// The display's DPI; 96 is 100%.
    pub dpi: i64,
    pub window: Option<WindowInfo>,
    /// Every titled top-level window, when none matched.
    pub windows: Option<Vec<WindowSummary>>,
    /// Other windows that matched as well, front to back.
    pub also_matched: Option<Vec<WindowSummary>>,
    pub source: Option<TreeSource>,
    /// Why the Java Access Bridge could not read a Java window: off, no-client, load-failed: ..., failed: ...
    pub java: Option<String>,
    /// Breadth-first, each after its parent.
    pub elements: Vec<RawElement>,
    /// The list reached max_elements with more left.
    pub full: bool,
    /// The time ran out first.
    pub timed_out: bool,
    /// Listed elements whose children were never read.
    pub unread: i64,
}

// --- Checking what the reader sent ----------------------------------------------------------------

fn string_field(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_string)
}

fn bool_field(object: &Map<String, Value>, key: &str) -> Option<bool> {
    object.get(key).and_then(Value::as_bool)
}

/// JavaScript's `Math.round` of a finite number, else the fallback.
fn int(value: Option<&Value>, fallback: i64) -> i64 {
    match value.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => js_round(n) as i64,
        _ => fallback,
    }
}

fn rect(value: Option<&Value>) -> Option<Rect> {
    let array = value?.as_array()?;
    if array.len() != 4 {
        return None;
    }
    let mut out = [0.0; 4];
    for (slot, item) in out.iter_mut().zip(array) {
        let n = item.as_f64().filter(|n| n.is_finite())?;
        *slot = n;
    }
    Some(out)
}

fn summary(value: Option<&Value>) -> Option<WindowSummary> {
    let object = value?.as_object()?;
    Some(WindowSummary {
        title: string_field(object, "title").unwrap_or_default(),
        pid: int(object.get("pid"), 0),
        process: string_field(object, "process"),
        class_name: string_field(object, "className"),
    })
}

fn summaries(value: Option<&Value>) -> Option<Vec<WindowSummary>> {
    value?.as_array().map(|items| {
        items
            .iter()
            .filter_map(|item| summary(Some(item)))
            .collect()
    })
}

/// The reader's JSON as a [`WindowTree`], keeping only well-formed fields.
pub fn parse_window_tree(raw: &Value) -> Result<WindowTree, String> {
    let Some(raw) = raw.as_object() else {
        return Err("The window reader returned no result.".to_string());
    };
    let mut elements: Vec<RawElement> = Vec::new();
    for item in raw
        .get("elements")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let Some(item) = item.as_object() else {
            continue;
        };
        let parent = int(item.get("parent"), -1);
        elements.push(RawElement {
            // A parent always comes first; anything else is read as a top element.
            parent: if parent >= 0 && (parent as usize) < elements.len() {
                parent as isize
            } else {
                -1
            },
            control_type: string_field(item, "controlType"),
            name: string_field(item, "name"),
            automation_id: string_field(item, "automationId"),
            class_name: string_field(item, "className"),
            framework_id: string_field(item, "frameworkId"),
            bounding_rectangle: rect(item.get("boundingRectangle")),
            is_enabled: bool_field(item, "isEnabled"),
            is_offscreen: bool_field(item, "isOffscreen"),
            has_keyboard_focus: bool_field(item, "hasKeyboardFocus"),
            is_password: bool_field(item, "isPassword"),
            is_scroll_pattern_available: bool_field(item, "isScrollPatternAvailable"),
            toggle_state: string_field(item, "toggleState"),
            is_selected: bool_field(item, "isSelected"),
            value: string_field(item, "value"),
            role: string_field(item, "role"),
            description: string_field(item, "description"),
            states: string_field(item, "states"),
            children_count: item.get("childrenCount").and_then(Value::as_f64),
        });
    }
    let window = summary(raw.get("window")).map(|summary| {
        let w = raw.get("window").and_then(Value::as_object);
        WindowInfo {
            summary,
            framework_id: w.and_then(|w| string_field(w, "frameworkId")),
            bounding_rectangle: rect(w.and_then(|w| w.get("boundingRectangle"))),
            is_minimized: w.and_then(|w| bool_field(w, "isMinimized")),
            is_foreground: w.and_then(|w| bool_field(w, "isForeground")),
            is_not_responding: w.and_then(|w| bool_field(w, "isNotResponding")),
        }
    });
    let dpi = int(raw.get("dpi"), 96);
    Ok(WindowTree {
        dpi: if dpi > 0 { dpi } else { 96 },
        window,
        windows: summaries(raw.get("windows")),
        also_matched: summaries(raw.get("alsoMatched")),
        source: match raw.get("source").and_then(Value::as_str) {
            Some("uia") => Some(TreeSource::Uia),
            Some("java-access-bridge") => Some(TreeSource::JavaAccessBridge),
            _ => None,
        },
        java: string_field(raw, "java"),
        elements,
        full: raw.get("full").and_then(Value::as_bool) == Some(true),
        timed_out: raw.get("timedOut").and_then(Value::as_bool) == Some(true),
        unread: int(raw.get("unread"), 0),
    })
}

// --- Elements in tree order, in three units -------------------------------------------------------

/// An element ready to describe and measure.
#[derive(Debug, Clone)]
pub struct WindowNode {
    pub ref_: String,
    /// Index of the node this one is inside, -1 for the top.
    pub parent: isize,
    pub depth: usize,
    /// UI Automation's control type, or the Java role.
    pub kind: String,
    pub raw: RawElement,
    /// Screen pixels.
    pub screen: Option<Box4>,
    /// Screenshot pixels, the ones the other tools take.
    pub shot: Option<Box4>,
    /// 96-DPI pixels (screen pixels / the display scale), the unit WinForms, WPF, Swing and Qt layouts are
    /// usually written in.
    pub box96: Option<Box4>,
    pub enabled: bool,
    pub offscreen: bool,
    pub focused: bool,
    pub selected: bool,
    /// checked, unchecked or partly checked, for what can be checked.
    pub checked: Option<&'static str>,
    /// Drawn by Windows or the toolkit rather than laid out by the app: the title bar, scroll bars.
    pub chrome: bool,
    /// Its children may scroll past its edges.
    pub scrolls: bool,
}

const CHROME: [&str; 3] = ["TitleBar", "ScrollBar", "scroll bar"];
const SCROLLERS: [&str; 10] = [
    "List",
    "Tree",
    "DataGrid",
    "Table",
    "Document",
    "viewport",
    "scroll pane",
    "list",
    "table",
    "tree",
];
/// Controls that should never cover each other; containers may.
const LEAVES: [&str; 23] = [
    "Button",
    "CheckBox",
    "RadioButton",
    "Edit",
    "Text",
    "ComboBox",
    "Hyperlink",
    "Slider",
    "Spinner",
    "ProgressBar",
    "SplitButton",
    "push button",
    "toggle button",
    "check box",
    "radio button",
    "text",
    "password text",
    "label",
    "combo box",
    "slider",
    "spin box",
    "progress bar",
    "hyperlink",
];

fn toggle_word(state: &str) -> Option<&'static str> {
    match state {
        "On" => Some("checked"),
        "Off" => Some("unchecked"),
        "Indeterminate" => Some("partly checked"),
        _ => None,
    }
}

fn has_state(element: &RawElement, state: &str) -> bool {
    element
        .states
        .as_deref()
        .unwrap_or("")
        .split(',')
        .any(|s| s.trim() == state)
}

#[derive(Debug, Clone, Copy)]
pub struct Scale {
    pub screen: ScreenSize,
    pub shot: ScreenSize,
    /// Screen pixels per 96-DPI pixel.
    pub display: f64,
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

/// The elements depth-first, as they nest, with refs w1, w2, ... in that order.
pub fn window_nodes(tree: &WindowTree, scale: &Scale) -> Vec<WindowNode> {
    let mut children: HashMap<isize, Vec<usize>> = HashMap::new();
    for (index, element) in tree.elements.iter().enumerate() {
        children.entry(element.parent).or_default().push(index);
    }
    let java = tree.source == Some(TreeSource::JavaAccessBridge);
    let fx = scale.shot.width as f64 / scale.screen.width as f64;
    let fy = scale.shot.height as f64 / scale.screen.height as f64;
    let mut nodes: Vec<WindowNode> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn visit(
        index: usize,
        parent: isize,
        depth: usize,
        chrome: bool,
        tree: &WindowTree,
        children: &HashMap<isize, Vec<usize>>,
        java: bool,
        (fx, fy): (f64, f64),
        display: f64,
        nodes: &mut Vec<WindowNode>,
    ) {
        let raw = &tree.elements[index];
        let kind = if java {
            non_empty(&raw.role).or(non_empty(&raw.control_type))
        } else {
            non_empty(&raw.control_type).or(non_empty(&raw.role))
        }
        .unwrap_or("element")
        .to_string();
        let s = raw.bounding_rectangle;
        let in_chrome = chrome || CHROME.contains(&kind.as_str());
        let node = WindowNode {
            ref_: format!("w{}", nodes.len() + 1),
            parent,
            depth,
            raw: raw.clone(),
            screen: s,
            shot: s.map(|s| [s[0] * fx, s[1] * fy, s[2] * fx, s[3] * fy]),
            box96: s.map(|s| {
                [
                    s[0] / display,
                    s[1] / display,
                    s[2] / display,
                    s[3] / display,
                ]
            }),
            enabled: if java {
                has_state(raw, "enabled")
            } else {
                raw.is_enabled != Some(false)
            },
            offscreen: if java {
                !has_state(raw, "showing")
            } else {
                raw.is_offscreen == Some(true)
            },
            focused: if java {
                has_state(raw, "focused")
            } else {
                raw.has_keyboard_focus == Some(true)
            },
            selected: if java {
                has_state(raw, "selected")
            } else {
                raw.is_selected == Some(true)
            },
            checked: if java {
                if has_state(raw, "checked") {
                    Some("checked")
                } else if kind.contains("check box")
                    || kind.contains("radio button")
                    || kind.contains("toggle button")
                {
                    Some("unchecked")
                } else {
                    None
                }
            } else {
                toggle_word(raw.toggle_state.as_deref().unwrap_or(""))
            },
            chrome: in_chrome,
            scrolls: raw.is_scroll_pattern_available == Some(true)
                || SCROLLERS.contains(&kind.as_str()),
            kind,
        };
        nodes.push(node);
        let at = (nodes.len() - 1) as isize;
        for &child in children
            .get(&(index as isize))
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            visit(
                child,
                at,
                depth + 1,
                in_chrome,
                tree,
                children,
                java,
                (fx, fy),
                display,
                nodes,
            );
        }
    }

    for &top in children.get(&-1).map(Vec::as_slice).unwrap_or_default() {
        visit(
            top,
            -1,
            0,
            false,
            tree,
            &children,
            java,
            (fx, fy),
            scale.display,
            &mut nodes,
        );
    }
    nodes
}

// --- Wording --------------------------------------------------------------------------------------

/// 12 as "12", 12.345 as "12.3".
fn num(value: f64) -> String {
    js_num(js_round(value * 10.0) / 10.0)
}

fn box_text(b: &Box4) -> String {
    format!("{},{} {}x{}", num(b[0]), num(b[1]), num(b[2]), num(b[3]))
}

fn quoted(text: &str) -> String {
    json_string(&clip(text, 80))
}

fn is_readable_class(class: &str) -> bool {
    let mut chars = class.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && class.len() <= 40
        && class.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn node_name(node: &WindowNode) -> String {
    let mut name = format!("{} {}", node.ref_, node.kind);
    let raw = &node.raw;
    // A toolkit's own class (TextBlock, QPushButton) says what the code calls it; WinForms' generated ones do not.
    if let Some(class) = non_empty(&raw.class_name) {
        if class != node.kind && is_readable_class(class) {
            name.push('.');
            name.push_str(class);
        }
    }
    if let Some(label) = non_empty(&raw.name) {
        name.push(' ');
        name.push_str(&quoted(label));
    }
    if let Some(id) = non_empty(&raw.automation_id) {
        if !id.chars().all(|c| c.is_ascii_digit()) {
            let plain = id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'));
            name.push_str(" #");
            name.push_str(&if plain {
                id.to_string()
            } else {
                json_string(id)
            });
        }
    }
    name
}

fn node_line(node: &WindowNode, parent: Option<&WindowNode>, scale: &Scale) -> String {
    let raw = &node.raw;
    let outside = node.screen.is_some_and(|s| {
        s[0] >= scale.screen.width as f64
            || s[1] >= scale.screen.height as f64
            || s[0] + s[2] <= 0.0
            || s[1] + s[3] <= 0.0
    });
    let framework = match (
        non_empty(&raw.framework_id),
        parent.and_then(|p| non_empty(&p.raw.framework_id)),
    ) {
        (Some(f), Some(pf)) if f != pf && !node.chrome => format!("[{f}]"),
        _ => String::new(),
    };
    let mut flags: Vec<String> = vec![
        node.shot.as_ref().map_or("no box".to_string(), box_text),
        framework,
        if node.enabled {
            String::new()
        } else {
            "disabled".to_string()
        },
        if node.offscreen {
            "offscreen".to_string()
        } else {
            String::new()
        },
        if outside {
            "outside the screenshot".to_string()
        } else {
            String::new()
        },
        if node.focused {
            "focused".to_string()
        } else {
            String::new()
        },
        node.checked.unwrap_or("").to_string(),
        if node.selected {
            "selected".to_string()
        } else {
            String::new()
        },
        if raw.is_password == Some(true) {
            "password".to_string()
        } else {
            String::new()
        },
        non_empty(&raw.value).map_or(String::new(), |v| format!("value {}", quoted(v))),
        match non_empty(&raw.description) {
            Some(d) if Some(d) != raw.name.as_deref() => format!("description {}", quoted(d)),
            _ => String::new(),
        },
    ];
    flags.retain(|f| !f.is_empty());
    format!("{} {}", node_name(node), flags.join(" \u{b7} "))
}

/// "4 px", and the screen pixels too when the display is scaled.
fn px(value: f64, scale: &Scale) -> String {
    let app = value.abs();
    if scale.display == 1.0 {
        format!("{} px", num(app))
    } else {
        format!("{} px ({} screen px)", num(app), num(app * scale.display))
    }
}

// --- Findings -------------------------------------------------------------------------------------

fn near(d: f64) -> bool {
    d.abs() >= 0.5 && d.abs() <= 6.0
}

fn aligned(d: f64) -> bool {
    d.abs() < 0.5
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteKind {
    /// The subject sits off the other.
    Shift,
    /// It is bigger or smaller.
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    /// All of them.
    All,
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy)]
struct Note {
    subject: usize,
    other: usize,
    axis: Axis,
    kind: NoteKind,
    edge: Edge,
    /// Subject minus other, in 96-DPI pixels.
    d: f64,
}

fn flip(note: Note) -> Note {
    Note {
        subject: note.other,
        other: note.subject,
        d: -note.d,
        ..note
    }
}

fn kind_key(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Shift => "shift",
        NoteKind::Size => "size",
    }
}

/// What is off between two siblings in a row or column, if anything.
fn pair_notes(pair: &SiblingPair, nodes: &[WindowNode]) -> Vec<Note> {
    let SiblingPair {
        a,
        b,
        axis,
        start,
        center,
        end,
        size,
    } = *pair;
    let mut notes = Vec::new();
    let base = Note {
        subject: b,
        other: a,
        axis,
        kind: NoteKind::Shift,
        edge: Edge::All,
        d: 0.0,
    };
    // The same control type side by side should be the same size; a label and a field need not be.
    if nodes[a].kind == nodes[b].kind && near(size) {
        notes.push(Note {
            kind: NoteKind::Size,
            edge: Edge::All,
            d: size,
            ..base
        });
    }
    // Lined up by start, middle or end is a choice; none of them, by a few pixels, is a slip.
    let edges = [
        (Edge::Start, start),
        (Edge::Center, center),
        (Edge::End, end),
    ];
    if !edges.iter().any(|(_, d)| aligned(*d)) {
        let mut best = edges[0];
        for candidate in &edges[1..] {
            if candidate.1.abs() < best.1.abs() {
                best = *candidate;
            }
        }
        if near(best.1) {
            notes.push(Note {
                kind: NoteKind::Shift,
                edge: if aligned(size) { Edge::All } else { best.0 },
                d: best.1,
                ..base
            });
        }
    }
    notes
}

struct Words {
    shift: [&'static str; 2],
    size: [&'static str; 2],
    start: &'static str,
    center: &'static str,
    end: &'static str,
}

const ROW_WORDS: Words = Words {
    shift: ["lower", "higher"],
    size: ["taller", "shorter"],
    start: "top",
    center: "middle",
    end: "bottom",
};
const COLUMN_WORDS: Words = Words {
    shift: ["further right", "further left"],
    size: ["wider", "narrower"],
    start: "left edge",
    center: "middle",
    end: "right edge",
};

fn list_names(nodes: &[&WindowNode]) -> String {
    let mut names: Vec<String> = nodes.iter().take(3).map(|n| node_name(n)).collect();
    if nodes.len() > 3 {
        names.push(format!("{} more", nodes.len() - 3));
    }
    if names.len() > 1 {
        let last = names.pop().unwrap_or_default();
        format!("{} and {}", names.join(", "), last)
    } else {
        names.pop().unwrap_or_default()
    }
}

/// Siblings a few pixels out of line. A pair's note names the odd one out: the one off the same way
/// (shifted, or sized) from more of its siblings, else the one further right or down. One element off from
/// several siblings by the same amount is one line.
pub fn window_near_misses(nodes: &[WindowNode], scale: &Scale) -> Vec<String> {
    let candidate = |n: &WindowNode| {
        n.box96.is_some_and(|b| b[2] >= 8.0 && b[3] >= 8.0)
            && n.parent >= 0
            && !n.offscreen
            && !n.chrome
    };
    let boxed: Vec<Boxed> = nodes
        .iter()
        .map(|n| Boxed {
            parent: n.parent,
            box4: n.box96.unwrap_or([0.0; 4]),
        })
        .collect();
    let notes: Vec<Note> = sibling_pairs(&boxed, &|i| candidate(&nodes[i]))
        .into_iter()
        .flat_map(|p| pair_notes(&p, nodes))
        .collect();
    let mut involved: HashMap<(usize, &'static str), usize> = HashMap::new();
    for note in &notes {
        for n in [note.subject, note.other] {
            *involved.entry((n, kind_key(note.kind))).or_insert(0) += 1;
        }
    }
    let oriented: Vec<Note> = notes
        .iter()
        .map(|note| {
            let s = involved
                .get(&(note.subject, kind_key(note.kind)))
                .copied()
                .unwrap_or(0);
            let o = involved
                .get(&(note.other, kind_key(note.kind)))
                .copied()
                .unwrap_or(0);
            let axis_index = if note.axis == Axis::Row { 0 } else { 1 };
            let later = nodes[note.subject].box96.unwrap_or([0.0; 4])[axis_index]
                >= nodes[note.other].box96.unwrap_or([0.0; 4])[axis_index];
            if s > o || (s == o && later) {
                *note
            } else {
                flip(*note)
            }
        })
        .collect();
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<Note>> = HashMap::new();
    for note in oriented {
        let sign = if note.d > 0.0 {
            1
        } else if note.d < 0.0 {
            -1
        } else {
            0
        };
        let id = format!(
            "{} {} {} {} {}",
            nodes[note.subject].ref_,
            if note.axis == Axis::Row {
                "row"
            } else {
                "column"
            },
            kind_key(note.kind),
            sign,
            js_round(note.d.abs() * 2.0)
        );
        if !groups.contains_key(&id) {
            order.push(id.clone());
        }
        groups.entry(id).or_default().push(note);
    }
    let mut out = Vec::new();
    for id in order {
        let group = &groups[&id];
        let first = group[0];
        let (subject, axis, kind, d) = (&nodes[first.subject], first.axis, first.kind, first.d);
        // "Its middle is 2 px lower" only when that is the one thing off from every sibling named.
        let edge = if group.iter().all(|n| n.edge == first.edge) {
            first.edge
        } else {
            Edge::All
        };
        let words = if axis == Axis::Row {
            &ROW_WORDS
        } else {
            &COLUMN_WORDS
        };
        let others_nodes: Vec<&WindowNode> = group.iter().map(|n| &nodes[n.other]).collect();
        let others = list_names(&others_nodes);
        let which = usize::from(d <= 0.0);
        if kind == NoteKind::Size {
            out.push(format!(
                "{} is {} {} than {}",
                node_name(subject),
                px(d, scale),
                words.size[which],
                others
            ));
        } else if edge == Edge::All {
            out.push(format!(
                "{} sits {} {} than {}",
                node_name(subject),
                px(d, scale),
                words.shift[which],
                others
            ));
        } else {
            let edge_word = match edge {
                Edge::Start => words.start,
                Edge::Center => words.center,
                _ => words.end,
            };
            out.push(format!(
                "{}: its {} is {} {} than that of {}, and no edge lines up",
                node_name(subject),
                edge_word,
                px(d, scale),
                words.shift[which],
                others
            ));
        }
        if out.len() >= 12 {
            break;
        }
    }
    out
}

/// Controls cut off by their container or the window, overlapping controls, a window past the screen's edge.
pub fn window_findings(tree: &WindowTree, nodes: &[WindowNode], scale: &Scale) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let java = tree.source == Some(TreeSource::JavaAccessBridge);
    for node in nodes {
        let Some(parent) = (node.parent >= 0).then(|| &nodes[node.parent as usize]) else {
            continue;
        };
        let (Some(parent_box), Some(node_box)) = (parent.box96, node.box96) else {
            continue;
        };
        if node.offscreen || node.chrome || parent.scrolls {
            continue;
        }
        let past: Vec<_> = outside_by(node_box, parent_box)
            .into_iter()
            .filter(|(_, d)| *d > 1.0)
            .collect();
        if past.is_empty() {
            continue;
        }
        let sides = past
            .iter()
            .map(|(side, d)| format!("{} past its {} edge", px(*d, scale), side.name()))
            .collect::<Vec<_>>()
            .join(", ");
        // Windows clips a child window to its parent, and Swing paints children inside theirs; WPF may draw past.
        let framework = node.raw.framework_id.as_deref().unwrap_or("");
        let clips = java || parent.parent < 0 || framework == "WinForm" || framework == "Win32";
        out.push(format!(
            "{} {} {}: {}",
            node_name(node),
            if clips {
                "is cut off by"
            } else {
                "sticks out of"
            },
            node_name(parent),
            sides
        ));
        if out.len() >= 15 {
            break;
        }
    }
    let mut overlaps = 0;
    let leaves: Vec<&WindowNode> = nodes
        .iter()
        .filter(|n| {
            n.box96.is_some() && !n.offscreen && !n.chrome && LEAVES.contains(&n.kind.as_str())
        })
        .collect();
    'outer: for i in 0..leaves.len() {
        if overlaps >= 8 {
            break;
        }
        for j in i + 1..leaves.len() {
            if overlaps >= 8 {
                break 'outer;
            }
            let (a, b) = (leaves[i], leaves[j]);
            if a.parent != b.parent {
                continue;
            }
            let (w, h) = overlap_size(a.box96.unwrap_or([0.0; 4]), b.box96.unwrap_or([0.0; 4]));
            if w > 2.0 && h > 2.0 {
                out.push(format!(
                    "{} and {} overlap by {}x{} px",
                    node_name(a),
                    node_name(b),
                    num(w),
                    num(h)
                ));
                overlaps += 1;
            }
        }
    }
    out.truncate(30);
    out
}

// --- The whole answer -----------------------------------------------------------------------------

fn framework_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "WinForm" => "WinForms",
        "WPF" => "WPF",
        "Win32" => "Win32",
        "DirectUI" => "DirectUI",
        "XAML" => "XAML (WinUI/UWP)",
        "Qt" => "Qt",
        _ => return None,
    })
}

/// A game engine's window, which draws everything on the GPU.
fn engine_of(window: &WindowInfo) -> Option<&'static str> {
    let class = window.summary.class_name.as_deref().unwrap_or("");
    let process = window.summary.process.as_deref().unwrap_or("");
    if class.starts_with("UnityWnd")
        || class.starts_with("UnityContainer")
        || process.eq_ignore_ascii_case("Unity")
    {
        return Some("Unity");
    }
    if class == "UnrealWindow"
        || ["UnrealEditor", "UE4Editor", "UE5Editor"]
            .iter()
            .any(|p| process.eq_ignore_ascii_case(p))
    {
        return Some("Unreal Engine");
    }
    None
}

const JAVA_ON: &str = "Turn it on with \"jabswitch -enable\" (jabswitch is in the JDK's bin folder) and restart the app, or start the app with \
-Djavax.accessibility.assistive_technologies=com.sun.java.accessibility.AccessBridge.";

fn java_note(problem: &str) -> String {
    let lead = "This is a Java AWT/Swing window. Swing draws its controls itself, so they can only be read through the Java Access Bridge";
    if problem == "off" {
        return format!("{lead}, which is off for this app. {JAVA_ON} Until then only the window frame is listed.");
    }
    if problem == "no-client" {
        return format!(
            "{lead}, and its client (windowsaccessbridge-64.dll) was not found next to the app's java.exe, in JAVA_HOME\\bin or in System32. \
It comes with Java 8 and later; set JAVA_HOME to a 64-bit JDK. Until then only the window frame is listed."
        );
    }
    format!("{lead}, which could not be used ({problem}). Only the window frame is listed.")
}

fn window_summary_text(w: &WindowSummary) -> String {
    format!(
        "{} ({}pid {})",
        quoted(&w.title),
        w.process
            .as_ref()
            .map_or(String::new(), |p| format!("{p}, ")),
        w.pid
    )
}

fn window_list(windows: &Option<Vec<WindowSummary>>) -> String {
    let list: Vec<String> = windows
        .iter()
        .flatten()
        .take(25)
        .map(window_summary_text)
        .collect();
    if list.is_empty() {
        "No titled windows are open.".to_string()
    } else {
        format!("Open windows, front to back: {}.", list.join("; "))
    }
}

#[derive(Debug, Clone)]
pub struct LayoutContext {
    pub query: WindowQuery,
    pub screen: ScreenSize,
    pub shot: ScreenSize,
}

pub fn format_window_layout(tree: &WindowTree, context: &LayoutContext) -> String {
    let query = &context.query;
    let Some(window) = &tree.window else {
        let missing = if let Some(pid) = query.pid {
            format!("No window belongs to process {pid}.")
        } else if let Some(title) = non_empty(&query.title) {
            format!("No window's title contains {}.", quoted(title))
        } else {
            "No window is in front.".to_string()
        };
        return format!(
            "{missing} {} Pass window a part of a title, or a process id.",
            window_list(&tree.windows)
        );
    };
    let scale = Scale {
        screen: context.screen,
        shot: context.shot,
        display: tree.dpi as f64 / 96.0,
    };
    let nodes = window_nodes(tree, &scale);
    let frame = window.bounding_rectangle;
    let fx = scale.shot.width as f64 / scale.screen.width as f64;
    let fy = scale.shot.height as f64 / scale.screen.height as f64;
    let toolkit = if tree.source == Some(TreeSource::JavaAccessBridge) {
        "Java Swing/AWT, read through the Java Access Bridge".to_string()
    } else {
        let id = window.framework_id.as_deref().unwrap_or("");
        let name = framework_name(id).map_or_else(
            || {
                if id.is_empty() {
                    "unknown toolkit".to_string()
                } else {
                    id.to_string()
                }
            },
            str::to_string,
        );
        format!("{name}, read through UI Automation")
    };
    let mut out: Vec<String> = vec![
        format!(
            "Window {}: {}; process {} (pid {}){}.",
            quoted(&window.summary.title),
            toolkit,
            window.summary.process.as_deref().unwrap_or("?"),
            window.summary.pid,
            frame.map_or(String::new(), |f| format!(", at {}", box_text(&[f[0] * fx, f[1] * fy, f[2] * fx, f[3] * fy])))
        ),
        format!(
            "Boxes are x,y WxH in screenshot pixels (the {}x{} screen shown at {}x{}), which the other tools take.{}",
            scale.screen.width,
            scale.screen.height,
            scale.shot.width,
            scale.shot.height,
            if scale.display != 1.0 { format!(" The display is scaled to {}%.", js_round(scale.display * 100.0)) } else { String::new() }
        ),
    ];
    let mut notes: Vec<String> = Vec::new();
    if window.is_minimized == Some(true) {
        notes.push("The window is minimized, so it has no layout to read. Restore it (click it on the taskbar) and call window_layout again.".to_string());
        out.push(String::new());
        out.extend(notes);
        return out.join("\n");
    }
    if window.is_not_responding == Some(true) {
        out.push(String::new());
        out.push("The window is not responding, so its controls cannot be read now. The screenshot tool still shows it; call window_layout again once it recovers.".to_string());
        return out.join("\n");
    }
    let engine = engine_of(window);
    let content = nodes.iter().filter(|n| n.parent >= 0 && !n.chrome).count();
    if let Some(problem) = &tree.java {
        notes.push(java_note(problem));
    } else if let Some(engine) = engine {
        notes.push(format!("{engine} draws its interface on the GPU and shows no controls to accessibility tools beyond the window frame and native menus. The screenshot's text description is the way to see what is inside."));
    } else if content <= 1
        && frame.is_some_and(|f| f[2] * f[3] > 200.0 * 150.0 * scale.display * scale.display)
    {
        notes.push("The window shows almost no controls to UI Automation, so it likely draws its own interface (a game engine, a canvas, a custom-drawn toolkit). The screenshot's text description is the way to see what is inside.".to_string());
    }
    if let Some(frame) = frame {
        let past: Vec<_> = outside_by(
            frame,
            [
                0.0,
                0.0,
                scale.screen.width as f64,
                scale.screen.height as f64,
            ],
        )
        .into_iter()
        .filter(|(_, d)| *d > 2.0)
        .collect();
        if past.iter().any(|(side, d)| {
            *d >= if matches!(side.name(), "left" | "right") {
                frame[2]
            } else {
                frame[3]
            }
        }) {
            notes.push("The window is not on the primary screen, so it is not in the screenshot and the other tools cannot reach it.".to_string());
        } else if !past.is_empty() {
            notes.push(format!(
                "The window reaches past the screen ({}); that part is not in the screenshot.",
                past.iter()
                    .map(|(side, d)| format!("{} px past the {}", num(d * fx), side.name()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if window.is_foreground == Some(false) {
        notes.push("It is not the window in front, so other windows may cover parts of it in a screenshot.".to_string());
    }
    if let Some(also) = tree.also_matched.as_ref().filter(|a| !a.is_empty()) {
        notes.push(format!(
            "Other windows match too: {}. Pass window their pid to read one of them.",
            also.iter()
                .map(window_summary_text)
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    if !notes.is_empty() {
        out.push(String::new());
        out.extend(notes);
    }

    out.push(String::new());
    out.push("Elements (indented = inside the element above; \"#\" an automation id, \".\" a toolkit class):".to_string());
    for node in &nodes {
        let parent = (node.parent >= 0).then(|| &nodes[node.parent as usize]);
        out.push(format!(
            "{}- {}",
            "  ".repeat(node.depth),
            node_line(node, parent, &scale)
        ));
    }
    if tree.full || tree.timed_out {
        let inside = if tree.unread > 0 {
            format!(
                ", so what is inside {} of the elements above was not read",
                tree.unread
            )
        } else {
            String::new()
        };
        out.push(if tree.timed_out {
            format!("\u{2026} Reading stopped at the time limit{inside}.")
        } else {
            format!("\u{2026} The list stops at {} elements{inside}. Pass a higher max_elements (up to 1000) to see more.", query.max_elements)
        });
    }

    let misses = window_near_misses(&nodes, &scale);
    let unit = if scale.display != 1.0 {
        format!(
            " Distances are in 96-DPI pixels (screen pixels \u{f7} {}), the unit layout code is usually written in.",
            js_num(js_round(scale.display * 100.0) / 100.0)
        )
    } else {
        String::new()
    };
    if !misses.is_empty() {
        out.push(String::new());
        out.push(format!(
            "Almost aligned (siblings a few pixels out of line, often a layout slip).{unit}"
        ));
        out.extend(misses.iter().map(|m| format!("- {m}")));
    }
    let findings = window_findings(tree, &nodes, &scale);
    if !findings.is_empty() {
        out.push(String::new());
        out.push(format!(
            "Worth a look:{}",
            if misses.is_empty() {
                unit
            } else {
                String::new()
            }
        ));
        out.extend(findings.iter().map(|f| format!("- {f}")));
    }
    out.join("\n")
}

/// What window_layout says on a platform whose driver has no reader.
pub fn unsupported_message(platform: &str) -> String {
    match platform {
        "darwin" => "window_layout is not supported on macOS yet: it reads a window's controls from the accessibility tree, and only the Windows reader (UI Automation) exists so far. \
Use the screenshot tool to see the window for now."
            .to_string(),
        "linux" => "window_layout is not supported on Linux yet: it reads a window's controls from the accessibility tree, and only the Windows reader (UI Automation) exists so far; AT-SPI is still to come. \
Use the screenshot tool to see the window for now."
            .to_string(),
        other => format!("window_layout is not supported on {other} yet. Use the screenshot tool to see the window for now."),
    }
}

/// Node's `process.platform` for this build.
pub fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SCREEN: ScreenSize = ScreenSize {
        width: 1920,
        height: 1200,
    };

    fn shot() -> ScreenSize {
        super::super::driver::fit_inside(SCREEN, 1280, 800)
    }

    /// At 100%, so 96-DPI pixels are screen pixels; the screenshot is the screen at 2/3.
    fn scale100() -> Scale {
        Scale {
            screen: SCREEN,
            shot: shot(),
            display: 1.0,
        }
    }

    /// A WinForms dialog as UI Automation reports it, top-level breadth-first like the reader.
    fn dialog_json(extra: Vec<Value>, dpi: i64) -> Value {
        let mut elements = vec![
            json!({"parent": -1, "controlType": "Window", "name": "Settings", "frameworkId": "WinForm", "boundingRectangle": [300, 150, 480, 300]}),
            json!({"parent": 0, "controlType": "TitleBar", "name": "Settings", "automationId": "TitleBar", "frameworkId": "WinForm", "boundingRectangle": [300, 150, 480, 30]}),
            json!({"parent": 0, "controlType": "Button", "name": "OK", "automationId": "okButton", "frameworkId": "WinForm", "boundingRectangle": [500, 400, 80, 28], "hasKeyboardFocus": true}),
            json!({"parent": 0, "controlType": "Button", "name": "Cancel", "automationId": "cancelButton", "frameworkId": "WinForm", "boundingRectangle": [590, 404, 80, 28]}),
            // Title bar buttons, drawn by Windows, a pixel apart: never a finding.
            json!({"parent": 1, "controlType": "Button", "name": "Minimize", "frameworkId": "WinForm", "boundingRectangle": [650, 150, 40, 29]}),
            json!({"parent": 1, "controlType": "Button", "name": "Close", "frameworkId": "WinForm", "boundingRectangle": [700, 151, 40, 29]}),
        ];
        elements.extend(extra);
        json!({
            "dpi": dpi,
            "window": {"title": "Settings", "pid": 42, "process": "MyApp", "className": "WindowsForms10.Window.8.app", "frameworkId": "WinForm", "boundingRectangle": [300, 150, 480, 300], "isMinimized": false, "isForeground": true},
            "source": "uia",
            "elements": elements,
            "full": false, "timedOut": false, "unread": 0,
        })
    }

    fn dialog(extra: Vec<Value>) -> WindowTree {
        parse_window_tree(&dialog_json(extra, 96)).unwrap()
    }

    fn layout(tree: &WindowTree) -> String {
        layout_for(
            tree,
            WindowQuery {
                title: None,
                pid: None,
                max_elements: 200,
                budget_ms: 8000,
            },
        )
    }

    fn layout_for(tree: &WindowTree, query: WindowQuery) -> String {
        format_window_layout(
            tree,
            &LayoutContext {
                query,
                screen: SCREEN,
                shot: shot(),
            },
        )
    }

    fn button(name: &str, parent: i64, b: [i64; 4]) -> Value {
        json!({"parent": parent, "controlType": "Button", "name": name, "frameworkId": "WinForm", "boundingRectangle": b})
    }

    #[test]
    fn parse_keeps_well_formed_fields_and_drops_the_rest() {
        let tree = parse_window_tree(&json!({
            "dpi": "big",
            "window": {"title": "A", "pid": "7", "boundingRectangle": [1, 2, 3]},
            "source": "something",
            "elements": [
                {"parent": -1, "controlType": "Window", "boundingRectangle": [0, 0, 10, 10], "isEnabled": "no"},
                "junk",
                {"parent": 5, "controlType": "Button", "name": 3, "boundingRectangle": [0, 0, 1, null]},
            ],
            "full": "yes",
        }))
        .unwrap();
        assert_eq!(tree.dpi, 96);
        let window = tree.window.unwrap();
        assert_eq!(
            (
                window.summary.title.as_str(),
                window.summary.pid,
                window.bounding_rectangle
            ),
            ("A", 0, None)
        );
        assert_eq!(tree.source, None);
        assert_eq!(tree.elements.len(), 2);
        assert_eq!(tree.elements[0].parent, -1);
        assert_eq!(tree.elements[0].control_type.as_deref(), Some("Window"));
        assert_eq!(
            tree.elements[0].bounding_rectangle,
            Some([0.0, 0.0, 10.0, 10.0])
        );
        assert_eq!(tree.elements[0].is_enabled, None);
        // A parent that does not come first is read as a top element.
        assert_eq!(
            (
                tree.elements[1].parent,
                tree.elements[1].name.clone(),
                tree.elements[1].bounding_rectangle
            ),
            (-1, None, None)
        );
        assert_eq!((tree.full, tree.timed_out, tree.unread), (false, false, 0));
        assert!(parse_window_tree(&json!("nope"))
            .unwrap_err()
            .contains("no result"));
    }

    #[test]
    fn lists_the_tree_depth_first_with_refs_in_screenshot_and_96_dpi_pixels() {
        let tree = parse_window_tree(&dialog_json(vec![], 120)).unwrap();
        let nodes = window_nodes(
            &tree,
            &Scale {
                display: 1.25,
                ..scale100()
            },
        );
        let names: Vec<_> = nodes
            .iter()
            .map(|n| {
                format!(
                    "{} {} {}",
                    n.ref_,
                    n.kind,
                    n.raw.name.as_deref().unwrap_or("")
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                "w1 Window Settings",
                "w2 TitleBar Settings",
                "w3 Button Minimize",
                "w4 Button Close",
                "w5 Button OK",
                "w6 Button Cancel"
            ]
        );
        assert_eq!(
            nodes.iter().map(|n| n.parent).collect::<Vec<_>>(),
            [-1, 0, 1, 1, 0, 0]
        );
        let ok = &nodes[4];
        let rounded: Vec<f64> = ok
            .shot
            .unwrap()
            .iter()
            .map(|n| (n * 100.0).round() / 100.0)
            .collect();
        assert_eq!(rounded, [333.33, 266.67, 53.33, 18.67]);
        assert_eq!(ok.box96, Some([400.0, 320.0, 64.0, 22.4]));
        assert!(ok.focused);
        assert_eq!(
            nodes
                .iter()
                .filter(|n| n.chrome)
                .map(|n| n.ref_.as_str())
                .collect::<Vec<_>>(),
            ["w2", "w3", "w4"]
        );
    }

    #[test]
    fn reads_the_java_access_bridges_roles_and_states() {
        let tree = parse_window_tree(&json!({
            "dpi": 96, "source": "java-access-bridge", "window": {"title": "Swing", "pid": 1, "className": "SunAwtFrame"},
            "elements": [
                {"parent": -1, "role": "frame", "name": "Swing", "states": "enabled,showing", "boundingRectangle": [0, 0, 400, 300]},
                {"parent": 0, "role": "check box", "name": "Remember", "states": "enabled,showing,checked,focused", "boundingRectangle": [10, 10, 100, 20]},
                {"parent": 0, "role": "check box", "name": "Again", "states": "showing", "boundingRectangle": [10, 40, 100, 20]},
                {"parent": 0, "role": "panel", "states": "enabled"},
            ],
        }))
        .unwrap();
        let nodes = window_nodes(&tree, &scale100());
        let (remember, again, hidden) = (&nodes[1], &nodes[2], &nodes[3]);
        assert_eq!(
            (
                remember.kind.as_str(),
                remember.checked,
                remember.focused,
                remember.enabled,
                remember.offscreen
            ),
            ("check box", Some("checked"), true, true, false)
        );
        assert_eq!((again.checked, again.enabled), (Some("unchecked"), false));
        assert_eq!((hidden.offscreen, hidden.shot), (true, None));
        assert!(
            layout(&tree).contains(
                "- w2 check box \"Remember\" 6.7,6.7 66.7x13.3 \u{b7} focused \u{b7} checked"
            ),
            "{}",
            layout(&tree)
        );
    }

    #[test]
    fn describes_the_window_its_elements_and_a_button_4_px_lower_than_its_neighbour() {
        let text = layout(&dialog(vec![]));
        assert!(text.contains("Window \"Settings\": WinForms, read through UI Automation; process MyApp (pid 42), at 200,100 320x200."), "{text}");
        assert!(text.contains("Boxes are x,y WxH in screenshot pixels (the 1920x1200 screen shown at 1280x800), which the other tools take."));
        assert!(
            text.contains("  - w5 Button \"OK\" #okButton 333.3,266.7 53.3x18.7 \u{b7} focused"),
            "{text}"
        );
        assert!(text.contains("- w6 Button \"Cancel\" #cancelButton sits 4 px lower than w5 Button \"OK\" #okButton"), "{text}");
        assert!(!text.contains("Minimize") || !text.contains("Minimize\" sits"));
        assert!(!text.contains("Worth a look"), "{text}");
    }

    #[test]
    fn gives_the_screen_pixels_too_on_a_scaled_display() {
        // At 150% the 4 px slip is 6 screen pixels; boxes stay in screenshot pixels.
        let mut raw = dialog_json(vec![], 144);
        for element in raw["elements"].as_array_mut().unwrap() {
            let b: Vec<f64> = element["boundingRectangle"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_f64().unwrap() * 1.5)
                .collect();
            element["boundingRectangle"] = json!(b);
        }
        let text = layout(&parse_window_tree(&raw).unwrap());
        assert!(text.contains("The display is scaled to 150%."), "{text}");
        assert!(
            text.contains("Distances are in 96-DPI pixels (screen pixels \u{f7} 1.5)"),
            "{text}"
        );
        assert!(
            text.contains("sits 4 px (6 screen px) lower than w5 Button \"OK\""),
            "{text}"
        );
    }

    #[test]
    fn names_the_odd_one_out_once_when_it_is_off_from_several_siblings() {
        let text = layout(&dialog(vec![button("Help", 0, [680, 400, 80, 28])]));
        assert!(text.contains("w6 Button \"Cancel\" #cancelButton sits 4 px lower than w5 Button \"OK\" #okButton and w7 Button \"Help\""), "{text}");
        assert_eq!(text.matches("sits").count(), 1, "{text}");
    }

    #[test]
    fn leaves_alone_what_lines_up_on_purpose_and_words_sizes_and_edges() {
        let edit = |name: &str, b: [i64; 4]| json!({"parent": 0, "controlType": "Edit", "name": name, "boundingRectangle": b});
        let text = layout(&dialog(vec![
            // A label centred on a taller field: a choice, not a slip.
            json!({"parent": 0, "controlType": "Text", "name": "Name", "boundingRectangle": [320, 204, 60, 16]}),
            edit("Name", [390, 200, 200, 24]),
            // Stacked fields, the lowest 3 px further right.
            edit("Email", [390, 240, 200, 24]),
            edit("Phone", [393, 280, 200, 24]),
            // Stacked, one 2 px narrower with its left edge in line.
            edit("City", [390, 320, 198, 24]),
            // Side by side, the same type, 2 px taller with tops aligned.
            json!({"parent": 0, "controlType": "CheckBox", "name": "A", "boundingRectangle": [320, 380, 60, 20]}),
            json!({"parent": 0, "controlType": "CheckBox", "name": "B", "boundingRectangle": [400, 380, 60, 22]}),
        ]));
        assert!(!text.contains("Text \"Name\" sits"), "{text}");
        assert!(text.contains("w10 Edit \"Phone\" sits 3 px further right than w8 Edit \"Name\", w9 Edit \"Email\" and w11 Edit \"City\""), "{text}");
        assert!(text.contains("w11 Edit \"City\" is 2 px narrower than w8 Edit \"Name\", w9 Edit \"Email\" and w10 Edit \"Phone\""), "{text}");
        assert_eq!(text.matches("Edit \"City\"").count(), 3, "{text}");
        assert!(
            text.contains("w13 CheckBox \"B\" is 2 px taller than w12 CheckBox \"A\""),
            "{text}"
        );
    }

    #[test]
    fn finds_controls_cut_off_by_their_container_overlaps_and_skips_what_scrolls() {
        let text = layout(&dialog(vec![
            json!({"parent": 0, "controlType": "Pane", "automationId": "tools", "frameworkId": "WinForm", "boundingRectangle": [320, 200, 100, 40]}),
            json!({"parent": 0, "controlType": "List", "automationId": "items", "frameworkId": "WinForm", "boundingRectangle": [320, 260, 100, 60], "isScrollPatternAvailable": true}),
            button("Apply", 0, [640, 404, 60, 28]),
            button("Wide", 6, [360, 206, 90, 28]),
            json!({"parent": 7, "controlType": "ListItem", "name": "Row 9", "frameworkId": "WinForm", "boundingRectangle": [320, 330, 100, 20]}),
        ]));
        assert!(
            text.contains(
                "- w8 Button \"Wide\" is cut off by w7 Pane #tools: 30 px past its right edge"
            ),
            "{text}"
        );
        assert!(!text.contains("Row 9\" is cut off"), "{text}");
        assert!(
            text.contains(
                "- w6 Button \"Cancel\" #cancelButton and w11 Button \"Apply\" overlap by 30x28 px"
            ),
            "{text}"
        );
        // Cancel and Apply share a top, so OK is the one out of line.
        assert!(text.contains("- w5 Button \"OK\" #okButton sits 4 px higher than w6 Button \"Cancel\" #cancelButton and w11 Button \"Apply\""), "{text}");
    }

    #[test]
    fn says_a_wpf_child_sticks_out_rather_than_is_cut_off() {
        let tree = parse_window_tree(&json!({
            "dpi": 96, "source": "uia", "window": {"title": "W", "pid": 1, "frameworkId": "WPF", "boundingRectangle": [0, 0, 500, 400]},
            "elements": [
                {"parent": -1, "controlType": "Window", "frameworkId": "WPF", "boundingRectangle": [0, 0, 500, 400]},
                {"parent": 0, "controlType": "Group", "name": "Box", "frameworkId": "WPF", "boundingRectangle": [10, 40, 200, 100]},
                {"parent": 1, "controlType": "Button", "name": "Go", "frameworkId": "WPF", "boundingRectangle": [150, 120, 80, 30]},
            ],
        }))
        .unwrap();
        assert!(layout(&tree).contains("w3 Button \"Go\" sticks out of w2 Group \"Box\": 20 px past its right edge, 10 px past its bottom edge"), "{}", layout(&tree));
    }

    fn frame_only(window: Value, extra: Value) -> WindowTree {
        let mut raw = json!({
            "dpi": 96, "source": "uia", "window": {"title": "App", "pid": 9, "boundingRectangle": [0, 0, 800, 600]},
            "elements": [
                {"parent": -1, "controlType": "Window", "boundingRectangle": [0, 0, 800, 600]},
                {"parent": 0, "controlType": "TitleBar", "boundingRectangle": [0, 0, 800, 30]},
            ],
        });
        for (key, value) in window.as_object().unwrap() {
            raw["window"][key] = value.clone();
        }
        for (key, value) in extra.as_object().unwrap() {
            raw[key] = value.clone();
        }
        parse_window_tree(&raw).unwrap()
    }

    #[test]
    fn explains_swing_without_the_java_access_bridge_game_engines_and_empty_trees() {
        let text = layout(&frame_only(
            json!({"className": "SunAwtFrame", "process": "java"}),
            json!({"java": "off"}),
        ));
        assert!(
            text.contains("Turn it on with \"jabswitch -enable\""),
            "{text}"
        );
        assert!(layout(&frame_only(
            json!({"className": "SunAwtFrame"}),
            json!({"java": "no-client"})
        ))
        .contains("(windowsaccessbridge-64.dll) was not found"));
        assert!(layout(&frame_only(
            json!({"className": "SunAwtFrame"}),
            json!({"java": "load-failed: boom"})
        ))
        .contains("which could not be used (load-failed: boom)"));
        assert!(layout(&frame_only(
            json!({"className": "UnityWndClass", "process": "MyGame"}),
            json!({})
        ))
        .contains("Unity draws its interface on the GPU"));
        assert!(
            layout(&frame_only(json!({"className": "UnrealWindow"}), json!({})))
                .contains("Unreal Engine draws its interface on the GPU")
        );
        assert!(
            layout(&frame_only(json!({"className": "Canvas"}), json!({})))
                .contains("shows almost no controls to UI Automation")
        );
        assert!(layout(&frame_only(json!({"isMinimized": true}), json!({})))
            .contains("The window is minimized"));
        assert!(
            layout(&frame_only(json!({"isNotResponding": true}), json!({})))
                .contains("The window is not responding")
        );
    }

    #[test]
    fn says_where_the_window_is_when_the_screenshot_cannot_show_all_of_it() {
        let at = |b: [i64; 4], extra: Value| {
            let mut raw = json!({
                "dpi": 96, "source": "uia", "window": {"title": "X", "pid": 1, "boundingRectangle": b, "isForeground": false},
                "elements": [
                    {"parent": -1, "controlType": "Window", "boundingRectangle": b},
                    {"parent": 0, "controlType": "Button", "boundingRectangle": [b[0] + 10, b[1] + 40, 80, 28]},
                ],
            });
            for (key, value) in extra.as_object().unwrap() {
                raw[key] = value.clone();
            }
            layout(&parse_window_tree(&raw).unwrap())
        };
        assert!(at([1800, 100, 400, 300], json!({})).contains("The window reaches past the screen (186.7 px past the right); that part is not in the screenshot."));
        assert!(at([2000, 100, 400, 300], json!({})).contains("not on the primary screen"));
        assert!(at([2000, 100, 400, 300], json!({})).contains("outside the screenshot"));
        assert!(at([100, 100, 400, 300], json!({})).contains("It is not the window in front"));
        assert!(at(
            [100, 100, 400, 300],
            json!({"alsoMatched": [{"title": "X (2)", "pid": 5, "process": "app"}]})
        )
        .contains("Other windows match too: \"X (2)\" (app, pid 5). Pass window their pid"));
    }

    #[test]
    fn says_when_the_list_stopped_early() {
        let tree = dialog(vec![]);
        let full = WindowTree {
            full: true,
            unread: 3,
            ..tree.clone()
        };
        assert!(layout(&full).contains("\u{2026} The list stops at 200 elements, so what is inside 3 of the elements above was not read. Pass a higher max_elements"));
        let timed = WindowTree {
            timed_out: true,
            unread: 1,
            ..tree
        };
        assert!(layout(&timed).contains("\u{2026} Reading stopped at the time limit, so what is inside 1 of the elements above was not read."));
    }

    #[test]
    fn lists_the_open_windows_when_none_matches() {
        let tree = parse_window_tree(&json!({"dpi": 96, "windows": [{"title": "Notes", "pid": 3, "process": "notepad"}, {"title": "Mail", "pid": 4}]})).unwrap();
        let query = |title: Option<&str>, pid: Option<u64>| WindowQuery {
            title: title.map(String::from),
            pid,
            max_elements: 200,
            budget_ms: 8000,
        };
        assert_eq!(
            layout_for(&tree, query(Some("Settings"), None)),
            "No window's title contains \"Settings\". Open windows, front to back: \"Notes\" (notepad, pid 3); \"Mail\" (pid 4). Pass window a part of a title, or a process id."
        );
        assert!(layout_for(&tree, query(None, Some(77)))
            .starts_with("No window belongs to process 77."));
        assert!(layout_for(&tree, query(None, None)).starts_with("No window is in front."));
        let empty = parse_window_tree(&json!({"dpi": 96, "windows": []})).unwrap();
        assert!(layout_for(&empty, query(None, None)).contains("No titled windows are open."));
    }

    #[test]
    fn unsupported_platforms_say_so() {
        assert!(unsupported_message("darwin")
            .starts_with("window_layout is not supported on macOS yet"));
        assert!(unsupported_message("linux").contains("AT-SPI is still to come"));
        assert_eq!(
            unsupported_message("freebsd"),
            "window_layout is not supported on freebsd yet. Use the screenshot tool to see the window for now."
        );
    }

    #[test]
    fn quotes_and_names_like_the_node_code() {
        let tree = dialog(vec![
            json!({"parent": 0, "controlType": "Edit", "name": "x".repeat(100), "automationId": "has space", "className": "TextBox", "boundingRectangle": [320, 200, 100, 24]}),
        ]);
        let nodes = window_nodes(&tree, &scale100());
        let name = node_name(nodes.last().unwrap());
        assert!(name.starts_with("w7 Edit.TextBox \""), "{name}");
        assert!(
            name.contains(&format!("{}\u{2026}\"", "x".repeat(80))),
            "{name}"
        );
        assert!(name.ends_with(" #\"has space\""), "{name}");
    }
}
