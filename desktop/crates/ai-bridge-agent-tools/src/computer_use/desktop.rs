//! The desktop as text: the controls of every window on the screen, each with a number the mouse and
//! keyboard tools take in place of coordinates (the `snapshot` tool), the screenshot with those numbers
//! drawn on it, and the tools that came with them (`wait_for`, `open_app`, `switch_window`).
//!
//! The reader is the platform's ([`super::Driver::desktop`]; on Windows `win_tree::desktop`, through UI
//! Automation). Everything in this file is pure, so it is tested without a screen.

use serde_json::{json, Map, Value};

use super::driver::{Rect, ScreenSize};

/// How many entries a snapshot lists when the model does not say.
pub const DEFAULT_MAX_ELEMENTS: usize = 300;
const MIN_MAX_ELEMENTS: f64 = 50.0;
const MAX_MAX_ELEMENTS: f64 = 1000.0;
/// How long the reader walks the windows before answering with what it has.
pub const DESKTOP_BUDGET_MS: u64 = 6_000;
/// The longest name or value a line shows.
const MAX_LINE_TEXT: usize = 120;

/// What the snapshot reader is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopQuery {
    /// Only the windows whose title contains this.
    pub title: Option<String>,
    /// Only the windows of this process.
    pub pid: Option<u64>,
    /// Only this window, by the platform's handle.
    pub handle: Option<usize>,
    /// Only the window in front (wait_for's text conditions).
    pub foreground_only: bool,
    pub max_elements: usize,
    pub budget_ms: u64,
}

impl DesktopQuery {
    pub fn everything() -> Self {
        Self {
            title: None,
            pid: None,
            handle: None,
            foreground_only: false,
            max_elements: DEFAULT_MAX_ELEMENTS,
            budget_ms: DESKTOP_BUDGET_MS,
        }
    }

    /// Whether the model named one window.
    pub fn names_a_window(&self) -> bool {
        self.title.is_some() || self.pid.is_some() || self.handle.is_some()
    }
}

/// The `window` argument of a tool: a part of a title, or a process id. Empty or missing means none.
pub fn window_arg(args: &Map<String, Value>) -> Result<(Option<String>, Option<u64>), String> {
    let window = match args.get("window") {
        None | Some(Value::Null) => return Ok((None, None)),
        Some(Value::Number(n)) => Value::String(crate::jsfmt::js_num(n.as_f64().unwrap_or(0.0))),
        Some(other) => other.clone(),
    };
    if window == Value::String(String::new()) {
        return Ok((None, None));
    }
    let trimmed = match &window {
        Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return Err("window must be a part of a window's title, or a process id".to_string()),
    };
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        Ok((None, trimmed.parse().ok()))
    } else {
        Ok((Some(trimmed), None))
    }
}

/// The snapshot tool's arguments.
pub fn desktop_query(args: &Map<String, Value>) -> Result<DesktopQuery, String> {
    let (title, pid) = window_arg(args)?;
    let max = match args.get("max_elements") {
        None | Some(Value::Null) => DEFAULT_MAX_ELEMENTS as f64,
        Some(value) => value
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or("max_elements must be a number")?,
    };
    if !(MIN_MAX_ELEMENTS..=MAX_MAX_ELEMENTS).contains(&max) {
        return Err("max_elements must be a number from 50 to 1000".to_string());
    }
    Ok(DesktopQuery {
        title,
        pid,
        handle: None,
        foreground_only: false,
        max_elements: crate::jsfmt::js_round(max) as usize,
        budget_ms: DESKTOP_BUDGET_MS,
    })
}

/// What a listed element is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    /// Something to click, type into, pick or open: it gets a number.
    Control,
    /// An area that scrolls: it gets a number, for `scroll`.
    Scroll,
    /// Text on the screen, listed without a number.
    Text,
}

/// One element of a window, as the reader saw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Its window, an index into [`DesktopSnapshot::windows`].
    pub window: usize,
    pub kind: ElementKind,
    /// The control type's name, as `window_layout` prints it ("Button", "Edit").
    pub role: String,
    /// The control type's id, which the reader checks again before acting.
    pub role_id: i32,
    pub name: String,
    pub automation_id: String,
    pub value: Option<String>,
    /// Its visible part, in screen coordinates.
    pub rect: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub password: bool,
    /// "on", "off" or "mixed".
    pub toggle: Option<&'static str>,
    pub selected: bool,
    pub expanded: Option<bool>,
    /// How far it is scrolled, vertically and horizontally, in percent; `None` where it cannot scroll
    /// that way.
    pub scroll: Option<(Option<f64>, Option<f64>)>,
    /// The platform's identity of the element, to find it again.
    pub runtime_id: Vec<i32>,
}

impl Element {
    /// An element with nothing but what tests and readers always set.
    pub fn new(window: usize, kind: ElementKind, role: &str, name: &str, rect: Rect) -> Self {
        Self {
            window,
            kind,
            role: role.to_string(),
            role_id: 0,
            name: name.to_string(),
            automation_id: String::new(),
            value: None,
            rect,
            enabled: true,
            focused: false,
            password: false,
            toggle: None,
            selected: false,
            expanded: None,
            scroll: None,
            runtime_id: Vec::new(),
        }
    }

    pub fn numbered(&self) -> bool {
        self.kind != ElementKind::Text
    }
}

/// How a window was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowStatus {
    Read,
    /// The time or the number of entries ran out inside it.
    Partial,
    /// Other windows lie over all of it.
    Covered,
    NotResponding,
    Minimized,
    Failed(String),
    /// A window of the program the agent runs in: left out unless asked for by name.
    OwnApp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopWindow {
    /// The platform's handle, to find it again.
    pub handle: usize,
    pub pid: u32,
    pub title: String,
    pub process: String,
    /// Its frame, in screen coordinates.
    pub rect: Rect,
    pub foreground: bool,
    pub taskbar: bool,
    pub status: WindowStatus,
}

impl DesktopWindow {
    pub fn new(handle: usize, title: &str, process: &str, rect: Rect) -> Self {
        Self {
            handle,
            pid: 0,
            title: title.to_string(),
            process: process.to_string(),
            rect,
            foreground: false,
            taskbar: false,
            status: WindowStatus::Read,
        }
    }
}

/// The windows in the order they are listed (the one in front first, the taskbar last) and their
/// elements, grouped by window in that order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DesktopSnapshot {
    pub windows: Vec<DesktopWindow>,
    pub elements: Vec<Element>,
    /// The number of entries ran out before every window was read.
    pub full: bool,
}

impl DesktopSnapshot {
    /// Where its password fields are, which no picture for a model shows.
    pub fn secrets(&self) -> Vec<Rect> {
        self.elements
            .iter()
            .filter(|e| e.password)
            .map(|e| e.rect)
            .collect()
    }
}

impl DesktopSnapshot {
    /// Whether `text` is in a window title or in a control's name or value, ignoring case.
    pub fn mentions(&self, text: &str) -> bool {
        let wanted = text.trim().to_lowercase();
        if wanted.is_empty() {
            return false;
        }
        let has = |s: &str| s.to_lowercase().contains(&wanted);
        self.windows
            .iter()
            .filter(|w| w.status != WindowStatus::OwnApp)
            .any(|w| has(&w.title))
            || self
                .elements
                .iter()
                .any(|e| has(&e.name) || (!e.password && e.value.as_deref().is_some_and(has)))
    }
}

/// Whether a reading of a window holds a page with nothing in it yet: a document over at least a
/// quarter of the window and no other element inside it. Apps built on Chromium (browsers, Electron,
/// WebView2) build their accessibility tree only once something asks for it, so the first reading
/// of such a window often has the page's frame and nothing in it; a moment later it is there.
pub fn page_still_empty(window: &Rect, elements: &[Element]) -> bool {
    elements.iter().enumerate().any(|(at, document)| {
        document.role == "Document"
            && document.rect.width * document.rect.height * 4 >= window.width * window.height
            && !elements
                .iter()
                .enumerate()
                .any(|(other, e)| other != at && document.rect.covers(&e.rect))
    })
}

/// The screenshot the model is looking at: the displays, which one, and the size of its picture.
#[derive(Debug, Clone)]
pub struct View {
    pub displays: Vec<Rect>,
    pub display: usize,
    pub shot: ScreenSize,
}

impl View {
    pub fn area(&self) -> Rect {
        self.displays[self.display.min(self.displays.len() - 1)]
    }

    /// A screen point in the screenshot's pixels, when it is on the current display.
    pub fn to_shot(&self, x: i64, y: i64) -> Option<(i64, i64)> {
        let area = self.area();
        area.contains(x, y).then(|| {
            (
                crate::jsfmt::js_round(
                    (x - area.x) as f64 * self.shot.width as f64 / area.width as f64,
                ) as i64,
                crate::jsfmt::js_round(
                    (y - area.y) as f64 * self.shot.height as f64 / area.height as f64,
                ) as i64,
            )
        })
    }

    /// A screen rectangle in the screenshot's pixels, cut to the current display.
    pub fn rect_to_shot(&self, rect: &Rect) -> Option<Rect> {
        let area = self.area();
        let part = rect.intersect(&area)?;
        let fx = self.shot.width as f64 / area.width as f64;
        let fy = self.shot.height as f64 / area.height as f64;
        let x = ((part.x - area.x) as f64 * fx).floor() as i64;
        let y = ((part.y - area.y) as f64 * fy).floor() as i64;
        let right = ((part.right() - area.x) as f64 * fx).ceil() as i64;
        let bottom = ((part.bottom() - area.y) as f64 * fy).ceil() as i64;
        Some(Rect::new(x, y, (right - x).max(1), (bottom - y).max(1)))
    }

    /// The display (from 1) a point is on.
    fn display_of(&self, x: i64, y: i64) -> Option<usize> {
        self.displays
            .iter()
            .position(|d| d.contains(x, y))
            .map(|i| i + 1)
    }

    fn place(&self, x: i64, y: i64) -> String {
        match self.to_shot(x, y) {
            Some((sx, sy)) => format!("at {sx},{sy}"),
            None => match self.display_of(x, y) {
                Some(display) => format!("on display {display}"),
                None => "off the screen".to_string(),
            },
        }
    }
}

/// A snapshot written out for the model, and which element each number stands for.
pub struct Described {
    pub text: String,
    /// The element (an index into [`DesktopSnapshot::elements`]) of number `n` at `n - 1`.
    pub labels: Vec<usize>,
}

fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{kept}\u{2026}")
}

/// A name or value as a quoted string, line breaks escaped, cut to a line's length.
fn quoted(text: &str) -> String {
    serde_json::to_string(&clip(text, MAX_LINE_TEXT)).unwrap_or_default()
}

/// A window's title in quotes, or, for a window without one, the program it belongs to.
pub fn window_name(window: &DesktopWindow) -> String {
    if !window.title.trim().is_empty() {
        quoted(&window.title)
    } else if window.process.is_empty() {
        "a window without a title".to_string()
    } else {
        format!("a window of {} without a title", window.process)
    }
}

fn percent(p: f64) -> String {
    format!("{}%", crate::jsfmt::js_round(p.clamp(0.0, 100.0)) as i64)
}

fn element_line(label: Option<usize>, element: &Element, view: &View) -> String {
    if element.kind == ElementKind::Text {
        return format!("- {}", quoted(&element.name));
    }
    let mut line = format!("[{}] {}", label.unwrap_or(0), element.role);
    if !element.name.trim().is_empty() {
        line.push(' ');
        line.push_str(&quoted(&element.name));
    } else if !element.automation_id.is_empty() {
        line.push_str(&format!(" #{}", clip(&element.automation_id, 60)));
    }
    if let Some(value) = element
        .value
        .as_deref()
        .filter(|v| !element.password && !v.trim().is_empty() && v.trim() != element.name.trim())
    {
        line.push_str(" = ");
        line.push_str(&quoted(value));
    }
    let mut flags: Vec<String> = Vec::new();
    if element.password {
        flags.push("password".into());
    }
    if element.focused {
        flags.push("focused".into());
    }
    if !element.enabled {
        flags.push("disabled".into());
    }
    if let Some(toggle) = element.toggle {
        flags.push(toggle.into());
    }
    if element.selected {
        flags.push("selected".into());
    }
    match element.expanded {
        Some(true) => flags.push("expanded".into()),
        Some(false) => flags.push("collapsed".into()),
        None => {}
    }
    if let Some((vertical, horizontal)) = element.scroll {
        let mut ways = Vec::new();
        if let Some(v) = vertical {
            ways.push(format!("vertically {}", percent(v)));
        }
        if let Some(h) = horizontal {
            ways.push(format!("horizontally {}", percent(h)));
        }
        if !ways.is_empty() {
            flags.push(format!("scrolled {}", ways.join(", ")));
        }
    }
    if !flags.is_empty() {
        line.push_str(&format!(" ({})", flags.join(", ")));
    }
    let (x, y) = element.rect.center();
    line.push(' ');
    line.push_str(&view.place(x, y));
    line
}

fn window_line(window: &DesktopWindow, view: &View) -> String {
    if window.taskbar {
        return "Taskbar:".to_string();
    }
    let mut line = if window.title.trim().is_empty() {
        "Window without a title".to_string()
    } else {
        format!("Window {}", quoted(&window.title))
    };
    if !window.process.is_empty() {
        line.push_str(&format!(" ({})", window.process));
    }
    line.push_str(if window.foreground {
        " in front"
    } else {
        " behind"
    });
    match view.rect_to_shot(&window.rect) {
        Some(r)
            if view.area().covers(&window.rect)
                || view.area().contains(window.rect.x, window.rect.y) =>
        {
            line.push_str(&format!(" at {},{} {}x{}", r.x, r.y, r.width, r.height));
        }
        _ => {
            let (x, y) = window.rect.center();
            line.push(' ');
            line.push_str(&view.place(x, y));
        }
    }
    if window.status == WindowStatus::Partial {
        line.push_str(", partly read");
    }
    line.push(':');
    line
}

/// The snapshot as the model reads it.
pub fn describe(snapshot: &DesktopSnapshot, id: &str, view: &View) -> Described {
    let mut lines: Vec<String> = Vec::new();
    let display = if view.displays.len() > 1 {
        format!(
            " of display {} of {}",
            view.display + 1,
            view.displays.len()
        )
    } else {
        String::new()
    };
    lines.push(format!(
        "Snapshot {id}, in the pixels of the {}x{} screenshot{display}. Give a [number] as label to the mouse and keyboard tools; run_control_sequence takes snapshot \"{id}\" and the numbers of the window in front.",
        view.shot.width, view.shot.height
    ));
    let mut labels: Vec<usize> = Vec::new();
    let mut covered: Vec<String> = Vec::new();
    let mut hung: Vec<String> = Vec::new();
    let mut minimized: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    let mut own: Vec<String> = Vec::new();
    for (index, window) in snapshot.windows.iter().enumerate() {
        match &window.status {
            WindowStatus::Covered => {
                covered.push(window_name(window));
                continue;
            }
            WindowStatus::NotResponding => {
                hung.push(window_name(window));
                continue;
            }
            WindowStatus::Minimized => {
                minimized.push(window_name(window));
                continue;
            }
            WindowStatus::Failed(reason) => {
                failed.push(format!("{} ({reason})", window_name(window)));
                continue;
            }
            WindowStatus::OwnApp => {
                own.push(window_name(window));
                continue;
            }
            WindowStatus::Read | WindowStatus::Partial => {}
        }
        lines.push(String::new());
        lines.push(window_line(window, view));
        let mut listed = 0;
        for (at, element) in snapshot.elements.iter().enumerate() {
            if element.window != index {
                continue;
            }
            listed += 1;
            let label = element.numbered().then(|| {
                labels.push(at);
                labels.len()
            });
            lines.push(element_line(label, element, view));
        }
        if listed == 0 {
            lines.push("(no controls to list; use screenshot to see it)".to_string());
        }
    }
    if labels.is_empty() && lines.len() == 1 {
        lines.push(String::new());
        lines.push("No window with controls is on the screen.".to_string());
    }
    let mut notes: Vec<String> = Vec::new();
    if !covered.is_empty() {
        notes.push(format!(
            "Behind other windows: {} (switch_window brings one to the front).",
            covered.join(", ")
        ));
    }
    if !minimized.is_empty() {
        notes.push(format!(
            "Minimized: {} (switch_window restores one).",
            minimized.join(", ")
        ));
    }
    if !hung.is_empty() {
        notes.push(format!("Not responding, so not read: {}.", hung.join(", ")));
    }
    if !failed.is_empty() {
        notes.push(format!("Could not be read: {}.", failed.join(", ")));
    }
    if !own.is_empty() {
        notes.push(format!(
            "Not listed: {} (the app this agent runs in; pass its title as window to read it).",
            own.join(", ")
        ));
    }
    if snapshot.full {
        notes.push(
            "The list stopped at its size: pass a larger max_elements (up to 1000), or window to read one window."
                .to_string(),
        );
    }
    if !notes.is_empty() {
        lines.push(String::new());
        lines.extend(notes);
    }
    Described {
        text: lines.join("\n"),
        labels,
    }
}

/// The numbered elements on the current display, with their boxes in screenshot pixels.
pub fn label_boxes(
    snapshot: &DesktopSnapshot,
    labels: &[usize],
    view: &View,
) -> Vec<(usize, Rect)> {
    labels
        .iter()
        .enumerate()
        .filter_map(|(i, &at)| {
            let element = snapshot.elements.get(at)?;
            let (x, y) = element.rect.center();
            view.to_shot(x, y)?;
            Some((i + 1, view.rect_to_shot(&element.rect)?))
        })
        .collect()
}

/// The numbered elements of one window, with their boxes in the pixels of a picture of that window
/// alone (`picture` being its size).
pub fn window_boxes(
    snapshot: &DesktopSnapshot,
    labels: &[usize],
    window: usize,
    picture: ScreenSize,
) -> Vec<(usize, Rect)> {
    let Some(frame) = snapshot.windows.get(window).map(|w| w.rect) else {
        return Vec::new();
    };
    if frame.is_empty() {
        return Vec::new();
    }
    let fx = picture.width as f64 / frame.width as f64;
    let fy = picture.height as f64 / frame.height as f64;
    labels
        .iter()
        .enumerate()
        .filter_map(|(i, &at)| {
            let element = snapshot.elements.get(at).filter(|e| e.window == window)?;
            let part = element.rect.intersect(&frame)?;
            let x = ((part.x - frame.x) as f64 * fx).floor() as i64;
            let y = ((part.y - frame.y) as f64 * fy).floor() as i64;
            let right = ((part.right() - frame.x) as f64 * fx).ceil() as i64;
            let bottom = ((part.bottom() - frame.y) as f64 * fy).ceil() as i64;
            Some((
                i + 1,
                Rect::new(x, y, (right - x).max(1), (bottom - y).max(1)),
            ))
        })
        .collect()
}

// --- The numbers drawn on the screenshot ---------------------------------------------------------

/// Digits 0-9 as 3x5 dots, a row of three bits per line.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];
/// Dark enough that white digits read on each.
const PALETTE: [[u8; 3]; 8] = [
    [214, 39, 40],
    [31, 119, 180],
    [44, 140, 44],
    [148, 52, 168],
    [200, 90, 0],
    [0, 128, 128],
    [140, 86, 75],
    [60, 60, 160],
];
const DOT: u32 = 2;

fn fill(image: &mut image::RgbImage, x: i64, y: i64, width: i64, height: i64, color: [u8; 3]) {
    let (w, h) = (image.width() as i64, image.height() as i64);
    for py in y.max(0)..(y + height).min(h) {
        for px in x.max(0)..(x + width).min(w) {
            image.put_pixel(px as u32, py as u32, image::Rgb(color));
        }
    }
}

/// Draws each box's outline and its number in a tag at its top-left corner, above the box when there
/// is room.
pub fn annotate(image: &mut image::RgbImage, boxes: &[(usize, Rect)]) {
    for &(label, rect) in boxes {
        let color = PALETTE[label % PALETTE.len()];
        let line = 2;
        fill(image, rect.x, rect.y, rect.width, line, color);
        fill(image, rect.x, rect.bottom() - line, rect.width, line, color);
        fill(image, rect.x, rect.y, line, rect.height, color);
        fill(image, rect.right() - line, rect.y, line, rect.height, color);
        let digits: Vec<usize> = label
            .to_string()
            .bytes()
            .map(|b| usize::from(b - b'0'))
            .collect();
        let dot = DOT as i64;
        let tag_width = digits.len() as i64 * 4 * dot + dot;
        let tag_height = 7 * dot;
        let tag_y = if rect.y >= tag_height {
            rect.y - tag_height
        } else {
            rect.y
        };
        fill(image, rect.x, tag_y, tag_width, tag_height, color);
        for (n, digit) in digits.iter().enumerate() {
            let left = rect.x + dot + n as i64 * 4 * dot;
            for (row, bits) in DIGITS[*digit].iter().enumerate() {
                for col in 0..3 {
                    if bits & (0b100 >> col) != 0 {
                        fill(
                            image,
                            left + col * dot,
                            tag_y + dot + row as i64 * dot,
                            dot,
                            dot,
                            [255, 255, 255],
                        );
                    }
                }
            }
        }
    }
}

/// A base64 PNG or JPEG with each box drawn on it, as a base64 JPEG.
pub fn annotate_shot(shot: &str, boxes: &[(usize, Rect)]) -> Result<String, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(shot)
        .map_err(|e| e.to_string())?;
    let mut picture = image::load_from_memory(&bytes)
        .map_err(|e| e.to_string())?
        .to_rgb8();
    annotate(&mut picture, boxes);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&picture)
        .map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(out))
}

// --- Apps -------------------------------------------------------------------------------------------

/// An app of the Start menu: its name and the id it is started by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub id: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Pick<'a> {
    One(&'a App),
    Several(Vec<&'a App>),
    None,
}

/// The app a name means: the same name, then a name that starts with it, then one that contains it,
/// then one that has all its words, then an id that contains it. Several equally good matches are
/// named rather than guessed at, unless they carry the same name.
pub fn pick_app<'a>(apps: &'a [App], query: &str) -> Pick<'a> {
    let wanted = query.trim().to_lowercase();
    if wanted.is_empty() {
        return Pick::None;
    }
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let tier = |app: &App| -> Option<u8> {
        let name = app.name.to_lowercase();
        let id = app.id.to_lowercase();
        if name == wanted || id == wanted {
            Some(0)
        } else if name.starts_with(&wanted) {
            Some(1)
        } else if name.contains(&wanted) {
            Some(2)
        } else if words.iter().all(|w| name.contains(w)) {
            Some(3)
        } else if id.contains(&wanted) {
            Some(4)
        } else {
            None
        }
    };
    let Some(best) = apps.iter().filter_map(tier).min() else {
        return Pick::None;
    };
    let mut found: Vec<&App> = apps.iter().filter(|a| tier(a) == Some(best)).collect();
    let first = found[0].name.to_lowercase();
    if found.len() == 1 || found.iter().all(|a| a.name.to_lowercase() == first) {
        return Pick::One(found[0]);
    }
    found.sort_by_key(|a| (a.name.chars().count(), a.name.to_lowercase()));
    found.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    found.truncate(10);
    Pick::Several(found)
}

// --- The tools ------------------------------------------------------------------------------------

/// The tools that come with a desktop reader.
pub fn tools(text_screenshots: bool) -> Vec<Value> {
    let mut snapshot_properties = json!({
        "window": { "type": "string", "description": "Only the windows whose title contains this, or a process id; such a window may be behind others. Default: every window that shows." },
        "max_elements": { "type": "number", "description": "How many entries to list at most, 50-1000 (default 300)." },
    });
    if !text_screenshots {
        snapshot_properties["screenshot"] = json!({ "type": "boolean", "description": "Also return a screenshot with each number drawn on its control: of the current display, or with window, of that window alone as it draws itself, even where other windows cover it." });
    }
    vec![
        json!({
            "name": "snapshot",
            "description": "List what is on the screen as text: the window in front first, then the other windows that show, then the taskbar. Each control the mouse or keyboard can use gets a [number], with its type, name, value, state and its middle in screenshot pixels; text on the screen follows without a number. Pass label: <number> to left_click, double_click, right_click, middle_click, triple_click, mouse_move, scroll, type or left_click_drag in place of x and y: the control is found again first, so a window that moved does not matter, and one that another window now covers is refused. The numbers last until the next snapshot. Controls under another window are left out. To work in a window while the user keeps the mouse and keyboard, snapshot it by window (it may lie behind others) and use press_control, set_control_text, scroll_control and window_menu, which do not move the mouse or bring it to the front. Games and other GPU-drawn windows list no controls; use screenshot for those.",
            "inputSchema": { "type": "object", "properties": snapshot_properties, "additionalProperties": false },
        }),
        json!({
            "name": "wait_for",
            "description": "Wait until something is on the screen rather than looking again and again: text_appears and text_disappears look for text in the names and values of the controls and in the title of the window in front (or of window), window_in_front waits for a window whose title contains text to be in front. Answers as soon as it holds, or says that it timed out.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "until": { "type": "string", "enum": ["text_appears", "text_disappears", "window_in_front"] },
                    "text": { "type": "string" },
                    "window": { "type": "string", "description": "For the text conditions: the window to read, by a part of its title or its process id. Default: the window in front." },
                    "timeout": { "type": "number", "description": "Seconds, 0.5-60 (default 10)." },
                },
                "required": ["until", "text"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "open_app",
            "description": "Open an installed app by its name in the Start menu (for example \"Calculator\", \"Notepad\" or \"Excel\") and wait for its window. When several apps match equally, it names them and opens none.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false,
            },
        }),
        json!({
            "name": "switch_window",
            "description": "Bring a window to the front, restoring it when it is minimized; with x and y, or width and height, also move or resize it (screenshot pixels).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "window": { "type": "string", "description": "A part of the window's title, or its process id." },
                    "x": { "type": "number" }, "y": { "type": "number" },
                    "width": { "type": "number" }, "height": { "type": "number" },
                },
                "required": ["window"],
                "additionalProperties": false,
            },
        }),
    ]
}

/// The tools a label can stand in for, and what to call its coordinates.
pub const LABELLED: [&str; 8] = [
    "left_click",
    "right_click",
    "middle_click",
    "double_click",
    "triple_click",
    "mouse_move",
    "scroll",
    "type",
];

/// Adds what a desktop reader makes possible to the plain tools: a label in place of coordinates,
/// the field options of `type`, and the display of `screenshot`.
pub fn augment(listed: &mut [Value]) {
    let label =
        |description: &str| json!({ "type": "integer", "minimum": 1, "description": description });
    for tool in listed.iter_mut() {
        let name = tool["name"].as_str().unwrap_or_default().to_string();
        let schema = &mut tool["inputSchema"];
        if LABELLED.contains(&name.as_str()) {
            let description = if name == "type" {
                "A number from the latest snapshot: that field is clicked first, and what it holds afterwards is read back."
            } else {
                "A number from the latest snapshot, in place of x and y."
            };
            schema["properties"]["label"] = label(description);
            if name == "mouse_move" {
                if let Some(object) = schema.as_object_mut() {
                    object.remove("required");
                }
            }
        }
        match name.as_str() {
            "type" => {
                schema["properties"]["clear"] = json!({ "type": "boolean", "description": "Empty the field first (Ctrl+A, then Backspace)." });
                schema["properties"]["press_enter"] =
                    json!({ "type": "boolean", "description": "Press Enter after the text." });
            }
            "left_click_drag" => {
                schema["properties"]["start_label"] =
                    label("A number from the latest snapshot, in place of start_x and start_y.");
                schema["properties"]["label"] =
                    label("A number from the latest snapshot, in place of x and y.");
                if let Some(object) = schema.as_object_mut() {
                    object.remove("required");
                }
            }
            "screenshot" => {
                schema["properties"]["display"] = json!({ "type": "integer", "minimum": 1, "description": "The display to capture, 1 being the primary; the other tools then take its pixels. Default: the one captured last." });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn view() -> View {
        View {
            displays: vec![Rect::new(0, 0, 1920, 1200)],
            display: 0,
            shot: ScreenSize {
                width: 1280,
                height: 800,
            },
        }
    }

    fn notepad() -> DesktopSnapshot {
        let mut front = DesktopWindow::new(
            1,
            "Untitled - Notepad",
            "Notepad",
            Rect::new(240, 150, 1440, 900),
        );
        front.foreground = true;
        let behind =
            DesktopWindow::new(2, "Calculator", "CalculatorApp", Rect::new(0, 0, 600, 900));
        let mut covered = DesktopWindow::new(3, "Mail", "olk", Rect::new(300, 200, 400, 300));
        covered.status = WindowStatus::Covered;
        let mut taskbar = DesktopWindow::new(4, "", "explorer", Rect::new(0, 1140, 1920, 60));
        taskbar.taskbar = true;
        let mut own = DesktopWindow::new(
            5,
            "AI Bridge",
            "ai-bridge-desktop",
            Rect::new(0, 0, 900, 900),
        );
        own.status = WindowStatus::OwnApp;
        let mut small = DesktopWindow::new(6, "Teams", "ms-teams", Rect::default());
        small.status = WindowStatus::Minimized;
        let mut edit = Element::new(
            0,
            ElementKind::Control,
            "Edit",
            "Text editor",
            Rect::new(240, 210, 1440, 800),
        );
        edit.value = Some("hello\nworld".into());
        edit.focused = true;
        edit.scroll = Some((Some(30.4), None));
        let mut wrap = Element::new(
            0,
            ElementKind::Control,
            "CheckBox",
            "Word wrap",
            Rect::new(300, 180, 90, 20),
        );
        wrap.toggle = Some("on");
        let status = Element::new(
            0,
            ElementKind::Text,
            "Text",
            "Ln 1, Col 6",
            Rect::new(1500, 1020, 100, 20),
        );
        let mut seven = Element::new(
            1,
            ElementKind::Control,
            "Button",
            "",
            Rect::new(30, 600, 90, 60),
        );
        seven.automation_id = "num7Button".into();
        seven.enabled = false;
        let start = Element::new(
            3,
            ElementKind::Control,
            "Button",
            "Start",
            Rect::new(0, 1140, 48, 60),
        );
        DesktopSnapshot {
            windows: vec![front, behind, covered, taskbar, own, small],
            elements: vec![edit, wrap, status, seven, start],
            full: false,
        }
    }

    #[test]
    fn writes_each_window_with_its_numbered_controls_in_screenshot_pixels() {
        let described = describe(&notepad(), "ab12", &view());
        let expected = [
            "Snapshot ab12, in the pixels of the 1280x800 screenshot. Give a [number] as label to the mouse and keyboard tools; run_control_sequence takes snapshot \"ab12\" and the numbers of the window in front.",
            "",
            "Window \"Untitled - Notepad\" (Notepad) in front at 160,100 960x600:",
            "[1] Edit \"Text editor\" = \"hello\\nworld\" (focused, scrolled vertically 30%) at 640,407",
            "[2] CheckBox \"Word wrap\" (on) at 230,127",
            "- \"Ln 1, Col 6\"",
            "",
            "Window \"Calculator\" (CalculatorApp) behind at 0,0 400x600:",
            "[3] Button #num7Button (disabled) at 50,420",
            "",
            "Taskbar:",
            "[4] Button \"Start\" at 16,780",
            "",
            "Behind other windows: \"Mail\" (switch_window brings one to the front).",
            "Minimized: \"Teams\" (switch_window restores one).",
            "Not listed: \"AI Bridge\" (the app this agent runs in; pass its title as window to read it).",
        ];
        assert_eq!(described.text, expected.join("\n"));
        assert_eq!(described.labels, [0, 1, 3, 4]);
    }

    #[test]
    fn a_page_with_nothing_in_it_is_one_to_read_again() {
        let window = Rect::new(0, 0, 1000, 800);
        let page = Element::new(
            0,
            ElementKind::Control,
            "Document",
            "",
            Rect::new(0, 40, 1000, 760),
        );
        let close = Element::new(
            0,
            ElementKind::Control,
            "Button",
            "Close",
            Rect::new(970, 0, 30, 30),
        );
        assert!(page_still_empty(&window, &[close.clone(), page.clone()]));
        let link = Element::new(
            0,
            ElementKind::Control,
            "Hyperlink",
            "Home",
            Rect::new(20, 60, 80, 20),
        );
        assert!(!page_still_empty(
            &window,
            &[close.clone(), page.clone(), link]
        ));
        let small = Element::new(
            0,
            ElementKind::Control,
            "Document",
            "",
            Rect::new(0, 0, 300, 200),
        );
        assert!(!page_still_empty(&window, &[close, small]));
    }

    #[test]
    fn a_window_without_a_title_is_named_by_its_program() {
        let mut snapshot = notepad();
        snapshot.windows[1].title = String::new();
        snapshot.windows[2].title = "  ".into();
        let text = describe(&snapshot, "ab12", &view()).text;
        assert!(
            text.contains("\nWindow without a title (CalculatorApp) behind at 0,0 400x600:\n"),
            "{text}"
        );
        assert!(
            text.contains("Behind other windows: a window of olk without a title ("),
            "{text}"
        );
        assert!(!text.contains("\"\""), "{text}");
    }

    #[test]
    fn a_control_on_another_display_says_which_and_a_full_list_says_how_to_see_more() {
        let mut snapshot = notepad();
        snapshot.full = true;
        snapshot.elements[1].rect = Rect::new(2000, 100, 50, 20);
        let mut view = view();
        view.displays.push(Rect::new(1920, 0, 1920, 1080));
        let text = describe(&snapshot, "x", &view).text;
        assert!(text.contains("screenshot of display 1 of 2."), "{text}");
        assert!(
            text.contains("[2] CheckBox \"Word wrap\" (on) on display 2"),
            "{text}"
        );
        assert!(
            text.ends_with(
                "pass a larger max_elements (up to 1000), or window to read one window."
            ),
            "{text}"
        );
    }

    #[test]
    fn a_password_field_shows_no_value_and_long_text_is_cut() {
        let mut snapshot = notepad();
        snapshot.elements[0].password = true;
        snapshot.elements[1].name = "w".repeat(300);
        let text = describe(&snapshot, "x", &view()).text;
        assert!(
            text.contains("[1] Edit \"Text editor\" (password, focused,"),
            "{text}"
        );
        assert!(!text.contains("hello"), "{text}");
        assert!(
            text.contains(&format!("\"{}\u{2026}\"", "w".repeat(120))),
            "{text}"
        );
    }

    #[test]
    fn finds_text_in_titles_names_and_values_but_not_in_a_password_or_the_own_app() {
        let mut snapshot = notepad();
        assert!(snapshot.mentions("HELLO"));
        assert!(snapshot.mentions("calculator"));
        assert!(snapshot.mentions("col 6"));
        assert!(!snapshot.mentions("AI Bridge"));
        assert!(!snapshot.mentions("  "));
        snapshot.elements[0].password = true;
        assert!(!snapshot.mentions("hello"));
    }

    #[test]
    fn puts_each_number_on_the_current_display_only() {
        let snapshot = notepad();
        let described = describe(&snapshot, "x", &view());
        let boxes = label_boxes(&snapshot, &described.labels, &view());
        assert_eq!(boxes.len(), 4);
        assert_eq!(boxes[1], (2, Rect::new(200, 120, 60, 14)));
        let mut second = view();
        second.displays.push(Rect::new(1920, 0, 1920, 1080));
        second.display = 1;
        assert!(label_boxes(&snapshot, &described.labels, &second).is_empty());
    }

    #[test]
    fn puts_the_numbers_of_one_window_on_its_own_picture() {
        let snapshot = notepad();
        let described = describe(&snapshot, "x", &view());
        // Notepad's frame is 1440x900 at 240,150; its picture is half that size.
        let picture = ScreenSize {
            width: 720,
            height: 450,
        };
        let boxes = window_boxes(&snapshot, &described.labels, 0, picture);
        assert_eq!(
            boxes,
            vec![
                (1, Rect::new(0, 30, 720, 400)),
                (2, Rect::new(30, 15, 45, 10)),
            ]
        );
        // Only that window's numbers, and nothing for a window that is not there.
        let calculator = window_boxes(
            &snapshot,
            &described.labels,
            1,
            ScreenSize {
                width: 600,
                height: 900,
            },
        );
        assert_eq!(calculator, vec![(3, Rect::new(30, 600, 90, 60))]);
        assert!(window_boxes(&snapshot, &described.labels, 9, picture).is_empty());
    }

    #[test]
    fn draws_the_outline_and_the_number_of_each_box() {
        let mut image = image::RgbImage::from_pixel(60, 60, image::Rgb([0, 0, 0]));
        annotate(&mut image, &[(1, Rect::new(10, 30, 30, 20))]);
        let color = PALETTE[1];
        // The outline.
        assert_eq!(image.get_pixel(10, 40).0, color);
        assert_eq!(image.get_pixel(39, 40).0, color);
        assert_eq!(image.get_pixel(25, 49).0, color);
        // Inside is left alone.
        assert_eq!(image.get_pixel(25, 40).0, [0, 0, 0]);
        // The tag sits above the box. The top row of "1" has only its middle dot, which starts
        // at x = 10 + 2 (the tag's margin) + 2 (one dot) and y = 16 + 2.
        assert_eq!(image.get_pixel(10, 16).0, color);
        assert_eq!(image.get_pixel(14, 18).0, [255, 255, 255]);
        assert_eq!(image.get_pixel(15, 19).0, [255, 255, 255]);
        assert_eq!(image.get_pixel(12, 18).0, color);
        assert_eq!(image.get_pixel(16, 18).0, color);
        // A box at the top edge carries its tag inside, and nothing is drawn outside the image.
        let mut top = image::RgbImage::from_pixel(20, 20, image::Rgb([0, 0, 0]));
        annotate(&mut top, &[(12, Rect::new(0, 0, 40, 40))]);
        assert_eq!(top.get_pixel(0, 0).0, PALETTE[12 % PALETTE.len()]);
    }

    #[test]
    fn numbers_a_png_and_refuses_what_is_not_one() {
        use base64::Engine;
        let mut png = Vec::new();
        image::RgbImage::from_pixel(40, 40, image::Rgb([0, 0, 0]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(png);
        let drawn = annotate_shot(&encoded, &[(3, Rect::new(5, 20, 20, 10))]).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(drawn)
            .unwrap();
        let picture = image::load_from_memory(&bytes).unwrap().to_rgb8();
        // A JPEG keeps the colour, not every value of it.
        let near = picture.get_pixel(5, 25).0;
        assert!(
            near.iter().zip(PALETTE[3]).all(|(a, b)| a.abs_diff(b) < 40),
            "{near:?}"
        );
        assert!(annotate_shot("PNG", &[]).is_err());
    }

    fn apps() -> Vec<App> {
        [
            (
                "Calculator",
                "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            ),
            (
                "Notepad",
                "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe",
            ),
            ("Visual Studio 2022", "VisualStudio.a0f1"),
            ("Visual Studio Code", "Microsoft.VisualStudioCode"),
            ("Visual Studio Installer", "VSInstaller"),
            ("Excel", "Microsoft.Office.EXCEL.EXE.15"),
            ("Excel", "Microsoft.Office.EXCEL.EXE.16"),
        ]
        .into_iter()
        .map(|(name, id)| App {
            name: name.into(),
            id: id.into(),
        })
        .collect()
    }

    #[test]
    fn picks_the_app_a_name_means_and_names_the_ones_it_cannot_choose_between() {
        let apps = apps();
        assert_eq!(pick_app(&apps, " calculator "), Pick::One(&apps[0]));
        assert_eq!(pick_app(&apps, "calc"), Pick::One(&apps[0]));
        assert_eq!(pick_app(&apps, "notepad.exe"), Pick::One(&apps[1]));
        assert_eq!(pick_app(&apps, "code"), Pick::One(&apps[3]));
        assert_eq!(pick_app(&apps, "studio code"), Pick::One(&apps[3]));
        assert_eq!(
            pick_app(&apps, "excel"),
            Pick::One(&apps[5]),
            "the same name twice"
        );
        match pick_app(&apps, "visual studio") {
            Pick::Several(found) => assert_eq!(
                found.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
                [
                    "Visual Studio 2022",
                    "Visual Studio Code",
                    "Visual Studio Installer"
                ]
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(pick_app(&apps, "photoshop"), Pick::None);
        assert_eq!(pick_app(&apps, ""), Pick::None);
    }

    #[test]
    fn reads_the_snapshot_arguments() {
        let query = desktop_query(&args(json!({ "window": "Note", "max_elements": 80 }))).unwrap();
        assert_eq!(
            (query.title.as_deref(), query.pid, query.max_elements),
            (Some("Note"), None, 80)
        );
        assert_eq!(
            desktop_query(&args(json!({ "window": 42 }))).unwrap().pid,
            Some(42)
        );
        assert_eq!(
            desktop_query(&Map::new()).unwrap(),
            DesktopQuery::everything()
        );
        assert!(desktop_query(&args(json!({ "max_elements": 10 })))
            .unwrap_err()
            .contains("50 to 1000"));
        assert!(desktop_query(&args(json!({ "window": [] })))
            .unwrap_err()
            .contains("title"));
    }

    #[test]
    fn a_label_stands_in_for_coordinates_only_where_a_reader_is() {
        let mut listed = super::super::server::tools();
        augment(&mut listed);
        let tool = |name: &str| listed.iter().find(|t| t["name"] == name).unwrap().clone();
        for name in LABELLED {
            assert!(
                tool(name)["inputSchema"]["properties"]["label"].is_object(),
                "{name}"
            );
        }
        assert!(tool("mouse_move")["inputSchema"].get("required").is_none());
        assert!(tool("left_click_drag")["inputSchema"]
            .get("required")
            .is_none());
        assert!(tool("type")["inputSchema"]["properties"]["press_enter"].is_object());
        assert_eq!(tool("type")["inputSchema"]["required"], json!(["text"]));
        assert!(tool("screenshot")["inputSchema"]["properties"]["display"].is_object());
        assert!(tool("key")["inputSchema"]["properties"]
            .get("label")
            .is_none());
        // A model that reads no images is not offered a picture with the snapshot.
        let names = |text| {
            tools(text)
                .iter()
                .map(|t| t["inputSchema"]["properties"].get("screenshot").is_some())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(false), [true, false, false, false]);
        assert_eq!(names(true), [false, false, false, false]);
    }
}
