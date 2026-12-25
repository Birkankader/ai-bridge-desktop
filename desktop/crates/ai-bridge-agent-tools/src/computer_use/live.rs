//! The same computer for voice control (`ai_bridge_core::voice_control`), as a private stdio server
//! the core talks to itself: no model sees these tools.
//!
//! What differs from [`super::server`]: a look answers with structured data the core works on (its
//! own commands, the rules of what needs a yes), with the picture beside it and left out when
//! nothing changed; one `act` tool runs one step and never waits for the user to be still, because
//! the core pauses on the user's input itself; and that input is told as it happens, in
//! notifications.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai_bridge_core::voice_control::is_own_window;
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use super::changes;
use super::desktop::{
    DesktopQuery, DesktopSnapshot, DesktopWindow, Element, ElementKind, View, WindowStatus,
};
use super::driver::{
    fit_inside, is_modifier, parse_key_combo, Driver, Mark, MarkShape, MouseButton, Placement,
    PointedAt, Rect, UserInput, WindowCommand, WindowQuery,
};
use super::marks;
use crate::mcp::ToolServer;

/// The picture a model gets: large enough to read, small enough to be quick.
const MAX_WIDTH: i64 = 1280;
const MAX_HEIGHT: i64 = 800;
const MAX_ELEMENTS: usize = 260;
/// How long the controls of a window are read before going on with what there is.
const READ_BUDGET_MS: u64 = 1_200;
const MAX_TEXT: usize = 8_000;
/// How long the mark of a click stays.
const CLICK_MARK: Duration = Duration::from_millis(650);
/// How long the card lets the mouse through after a step.
const CLICK_LANDS: Duration = Duration::from_millis(40);
/// The most characters of a window's whole text that are given at once.
const MAX_WORDS: usize = 40_000;
/// The method of the notifications that tell what the user did.
pub const USER_INPUT: &str = "notifications/ai-bridge/user_input";

/// Said when a step would type into a password field.
pub const PASSWORD_FIELD: &str =
    "That is a password field. Voice control does not type passwords: the user types it themself.";

/// Said when no installed app has the name; the core looks for these words.
pub use ai_bridge_core::voice_control::NO_SUCH_APP;

type Args = Map<String, Value>;

#[derive(Default)]
struct State {
    snapshot: DesktopSnapshot,
    view: Option<View>,
    /// The window the last look read, which steps go to even while the bar has the keyboard.
    target: Option<DesktopWindow>,
    /// The thumbnail behind the last picture that was sent, and the one from before the last step.
    sent: Option<Vec<u8>>,
    before: Option<Vec<u8>>,
    acted: bool,
    /// The only window that may be used.
    home: Option<DesktopWindow>,
}

pub struct LiveControl {
    driver: Arc<dyn Driver>,
    state: tokio::sync::Mutex<State>,
    events: UnboundedSender<Value>,
    listener: Mutex<Option<UnboundedReceiver<Value>>>,
    learning: Arc<std::sync::atomic::AtomicBool>,
    /// The thumbnail behind the last glance of the lookout.
    glanced: tokio::sync::Mutex<Option<Vec<u8>>>,
    /// The display the user chose to have looked at, counted from 1; 0 is the window's own.
    display: AtomicUsize,
}

fn text(args: &Args, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn number(args: &Args, key: &str) -> Option<f64> {
    args.get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
}

/// One name or a list of names to try in order.
fn names(args: &Args, key: &str) -> Vec<String> {
    match args.get(key) {
        Some(Value::Array(all)) => all
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => text(args, key).into_iter().collect(),
    }
}

/// How long the window of a clicked field has to come to the front.
const COMES_FORWARD: Duration = Duration::from_millis(400);
/// How long a field has to show what was typed into it.
const TAKES_TEXT: Duration = Duration::from_millis(700);

fn yes(args: &Args, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn answer(value: Value) -> Vec<Value> {
    vec![json!({ "type": "text", "text": value.to_string() })]
}

fn pointed_json(pointed: &PointedAt) -> Value {
    json!({
        "role": pointed.role,
        "name": pointed.name,
        "automationId": pointed.automation_id,
        "password": pointed.password,
        "enabled": pointed.enabled,
        "window": pointed.window,
        "process": pointed.process,
        "value": pointed.value,
    })
}

/// Whether a key the user pressed while a routine is taught is part of a password, which is not
/// learned. The field is read a moment after the key: once one is for a password, so are the next,
/// until a key or click that leaves the field.
fn of_a_secret(secret: &mut bool, input: &UserInput, hidden: bool) -> bool {
    match input {
        UserInput::Click { .. } => {
            *secret = hidden;
            false
        }
        // Tab, Enter and Escape leave the field and say nothing of what it holds.
        UserInput::Key {
            vk: 0x09 | 0x0D | 0x1B,
            ..
        } => {
            *secret = false;
            false
        }
        UserInput::Key { .. } => {
            *secret |= hidden;
            *secret
        }
        _ => false,
    }
}

/// Whether keys go to another window or to the system: the Windows key, Alt+Tab, Alt+Esc, Ctrl+Esc.
fn leaves_window(keys: &[String]) -> bool {
    let has = |name: &str| keys.iter().any(|key| key == name);
    has("meta") || (has("alt") && (has("tab") || has("escape"))) || (has("ctrl") && has("escape"))
}

fn outside(home: &DesktopWindow) -> String {
    format!(
        "That place is not in {:?}, the only window that may be used now.",
        home.title.trim()
    )
}

fn button_name(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
    }
}

impl LiveControl {
    pub fn new(driver: Arc<dyn Driver>) -> Self {
        let (events, listener) = unbounded_channel();
        Self {
            driver,
            state: Default::default(),
            events,
            listener: Mutex::new(Some(listener)),
            learning: Default::default(),
            glanced: Default::default(),
            display: AtomicUsize::new(0),
        }
    }

    pub fn close(&self) {
        self.driver.release_everything();
        self.driver.clear_marks();
        self.driver.close();
    }

    /// The place in `displays` of the one the user chose; none when they did not, or it is gone.
    fn chosen(&self, displays: &[Rect]) -> Option<usize> {
        let chosen = self.display.load(Ordering::Relaxed).checked_sub(1)?;
        (chosen < displays.len()).then_some(chosen)
    }

    /// The display the user chose, else the one a window is on, or the one with the pointer.
    async fn view_for(&self, window: Option<&Rect>) -> Result<View, String> {
        let displays = self.driver.displays().await?;
        if let Some(display) = self.chosen(&displays) {
            return Ok(View {
                shot: fit_inside(displays[display].size(), MAX_WIDTH, MAX_HEIGHT),
                displays,
                display,
            });
        }
        let place = match window.filter(|r| !r.is_empty()) {
            Some(rect) => Some(rect.center()),
            None => self.driver.cursor_position().await.ok(),
        };
        let display = place
            .and_then(|(x, y)| displays.iter().position(|d| d.contains(x, y)))
            .unwrap_or(0);
        let area = displays
            .get(display)
            .copied()
            .ok_or("There is no display to look at.")?;
        Ok(View {
            shot: fit_inside(area.size(), MAX_WIDTH, MAX_HEIGHT),
            displays,
            display,
        })
    }

    /// Reads the window the user works in: the one in front, or the one behind the bar when the bar
    /// has the keyboard.
    async fn read_window(&self) -> Result<DesktopSnapshot, String> {
        let front = DesktopQuery {
            title: None,
            pid: None,
            handle: None,
            foreground_only: true,
            max_elements: MAX_ELEMENTS,
            budget_ms: READ_BUDGET_MS,
        };
        let read = self.driver.desktop(&front).await?;
        // On a display the user chose, what counts is the uppermost window there.
        let displays = self.driver.displays().await?;
        let there = |rect: &Rect| {
            let (x, y) = rect.center();
            self.chosen(&displays)
                .is_none_or(|display| displays[display].contains(x, y))
        };
        let elsewhere = read.windows.first().is_some_and(|w| !there(&w.rect));
        let own = read
            .windows
            .first()
            .filter(|w| w.status == WindowStatus::OwnApp || is_own_window(&w.title) || elsewhere);
        let Some(own) = own else { return Ok(read) };
        // This app itself is read like any other program when the user works in it. Behind the bar
        // it is the next window that matters.
        let query = if is_own_window(&own.title) || elsewhere {
            let all = self
                .driver
                .desktop(&DesktopQuery {
                    foreground_only: false,
                    max_elements: 50,
                    ..front.clone()
                })
                .await?;
            let next = all.windows.iter().find(|w| {
                !w.taskbar
                    && !is_own_window(&w.title)
                    && !matches!(w.status, WindowStatus::Minimized)
                    && there(&w.rect)
            });
            match next {
                Some(next) => DesktopQuery {
                    // By its handle: the main window's title is the start of the bar's.
                    handle: Some(next.handle),
                    foreground_only: false,
                    ..front
                },
                None if elsewhere => return Ok(DesktopSnapshot::default()),
                None => return Ok(all),
            }
        } else {
            DesktopQuery {
                handle: Some(own.handle),
                foreground_only: false,
                ..front
            }
        };
        self.driver.desktop(&query).await
    }

    /// One window as it is now, with its controls; an error when it is gone.
    async fn read_one(&self, handle: usize, controls: usize) -> Result<DesktopSnapshot, String> {
        let query = DesktopQuery {
            title: None,
            pid: None,
            handle: Some(handle),
            foreground_only: false,
            max_elements: controls,
            budget_ms: READ_BUDGET_MS,
        };
        let read = self.driver.desktop(&query).await?;
        let there = read.windows.first().is_some_and(|w| w.handle == handle);
        there
            .then_some(read)
            .ok_or("That window is not open any more.".into())
    }

    /// What the lookout sees: a look of its own, which leaves the element ids and the picture of the
    /// last [`Self::look`] as they are. `window` is the handle to read, else the one in front.
    async fn glance(&self, args: &Args) -> Result<Vec<Value>, String> {
        if self.driver.screen_locked() {
            return Ok(answer(json!({ "locked": true })));
        }
        let snapshot = match number(args, "window") {
            Some(handle) => self.read_one(handle as usize, MAX_ELEMENTS).await,
            None => self.read_window().await,
        }
        .unwrap_or_default();
        let window = snapshot.windows.first();
        let view = self.view_for(window.map(|w| &w.rect)).await?;
        let mut content = Vec::new();
        let mut glanced = self.glanced.lock().await;
        let area = view.area();
        let thumb = self.driver.thumbnail(area).await.ok();
        let unchanged =
            matches!((&thumb, &*glanced), (Some(now), Some(last)) if !changes::differ(now, last));
        if !unchanged || yes(args, "fresh") {
            if yes(args, "picture") {
                let shot = self
                    .driver
                    .picture(area, MAX_WIDTH, MAX_HEIGHT, snapshot.secrets())
                    .await?;
                content.push(json!({ "type": "image", "data": shot.data, "mimeType": shot.mime }));
            }
            *glanced = thumb;
        }
        let cursor = match yes(args, "pointer") {
            true => self.driver.cursor_position().await.ok(),
            false => None,
        };
        let mut shown = self.describe(&snapshot, &view, cursor, unchanged);
        shown["handle"] = json!(window.map(|w| w.handle));
        content.insert(0, answer(shown).remove(0));
        Ok(content)
    }

    /// The window the user works in, or the only one that may be used.
    async fn window_to_read(&self) -> Result<DesktopWindow, String> {
        if self.driver.screen_locked() {
            return Err("The screen is locked.".into());
        }
        let home = { self.state.lock().await.home.clone() };
        let window = match home {
            Some(home) => Some(home),
            None => self.read_window().await?.windows.into_iter().next(),
        };
        Ok(window.ok_or("There is no window to read.")?)
    }

    /// The address of the page the user looks at; null when there is none.
    async fn page(&self) -> Result<Vec<Value>, String> {
        let window = self.window_to_read().await?;
        let url = self.driver.page_address(&window).await?;
        Ok(answer(json!({ "url": url })))
    }

    /// All the text of that window.
    async fn read(&self) -> Result<Vec<Value>, String> {
        let window = self.window_to_read().await?;
        let (text, more) = self.driver.read_words(&window, MAX_WORDS).await?;
        if text.trim().is_empty() {
            return Err("This window gives no text: use the picture, and scroll.".into());
        }
        Ok(answer(json!({ "text": text, "more": more })))
    }

    /// Keeps to the window the user works in, or lets every window be used again.
    async fn one_window(&self, on: bool) -> Result<Vec<Value>, String> {
        let window = match on {
            true => {
                let read = self.read_window().await?;
                let window = read.windows.into_iter().next();
                Some(window.ok_or("There is no window to keep to.")?)
            }
            false => None,
        };
        let title = window.as_ref().map(|w| w.title.trim().to_owned());
        self.state.lock().await.home = window;
        Ok(answer(json!({ "window": title })))
    }

    /// Refuses a step that leaves the only window that may be used, and brings that window to the
    /// front for the others.
    async fn stay_home(&self, state: &State, kind: &str, args: &Args) -> Result<(), String> {
        let Some(home) = &state.home else {
            return Ok(());
        };
        let title = home.title.trim();
        let leaves = match kind {
            "open_app" | "open_url" | "open_own_browser" | "switch_window" => true,
            "keys" => leaves_window(&parse_key_combo(&text(args, "keys").unwrap_or_default())),
            _ => false,
        };
        if leaves {
            return Err(format!(
                "Only the window {title:?} may be used now, as the user asked. They can say that all windows may be used again."
            ));
        }
        if self.driver.is_part_of(home.handle, None) {
            return Ok(());
        }
        // Its title may have changed since, as a browser's does.
        let now = self.read_one(home.handle, 1).await?;
        let window = now.windows.first().unwrap_or(home);
        let query = WindowQuery {
            title: Some(window.title.trim().to_owned()),
            pid: Some(u64::from(window.pid)),
            max_elements: 0,
            budget_ms: 0,
        };
        let placement = Placement::default();
        self.driver.switch_window(&query, placement).await?;
        match self.driver.is_part_of(home.handle, None) {
            true => Ok(()),
            false => Err(format!("{title:?} did not come to the front.")),
        }
    }

    async fn look(&self, args: &Args) -> Result<Vec<Value>, String> {
        let mut state = self.state.lock().await;
        if self.driver.screen_locked() {
            return Ok(answer(json!({ "locked": true })));
        }
        if std::mem::take(&mut state.acted) {
            if let Some(view) = &state.view {
                changes::settled(self.driver.as_ref(), view.area(), state.before.as_deref()).await;
            }
        }
        let wants_elements = args.get("elements").and_then(Value::as_bool) != Some(false);
        let snapshot = if let Some(home) = &state.home {
            self.read_one(home.handle, MAX_ELEMENTS).await?
        } else if wants_elements {
            // A window that answers no accessibility still has its picture.
            self.read_window().await.unwrap_or_default()
        } else {
            DesktopSnapshot::default()
        };
        let target = snapshot.windows.first().cloned();
        let view = self.view_for(target.as_ref().map(|w| &w.rect)).await?;
        let mut content = Vec::new();
        let mut unchanged = false;
        if yes(args, "picture") {
            let area = view.area();
            let thumb = self.driver.thumbnail(area).await.ok();
            let same_place = state.view.as_ref().is_some_and(|last| last.area() == area);
            unchanged = same_place
                && matches!((&thumb, &state.sent), (Some(now), Some(sent)) if !changes::differ(now, sent));
            // `fresh`: the picture is wanted even when it is the last one again.
            if !unchanged || yes(args, "fresh") {
                let shot = self
                    .driver
                    .picture(area, MAX_WIDTH, MAX_HEIGHT, snapshot.secrets())
                    .await?;
                content.push(json!({ "type": "image", "data": shot.data, "mimeType": shot.mime }));
                state.sent = thumb;
            }
        }
        let cursor = self.driver.cursor_position().await.ok();
        let shown = self.describe(&snapshot, &view, cursor, unchanged);
        content.insert(0, answer(shown).remove(0));
        state.snapshot = snapshot;
        state.target = target;
        state.view = Some(view);
        Ok(content)
    }

    fn describe(
        &self,
        snapshot: &DesktopSnapshot,
        view: &View,
        cursor: Option<(i64, i64)>,
        unchanged: bool,
    ) -> Value {
        let elements: Vec<Value> = snapshot
            .elements
            .iter()
            .enumerate()
            .filter_map(|(id, e)| {
                let rect = view.rect_to_shot(&e.rect)?;
                let mut shown = json!({
                    "id": id,
                    "kind": match e.kind {
                        ElementKind::Control => "control",
                        ElementKind::Scroll => "scroll",
                        ElementKind::Text => "text",
                    },
                    "role": e.role,
                    "name": e.name,
                    "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height,
                });
                let map = shown.as_object_mut().expect("an object");
                for (key, on) in [
                    ("disabled", !e.enabled),
                    ("focused", e.focused),
                    ("password", e.password),
                    ("selected", e.selected),
                ] {
                    if on {
                        map.insert(key.into(), json!(true));
                    }
                }
                if let Some(value) = e.value.as_ref().filter(|_| !e.password) {
                    map.insert("value".into(), json!(value));
                }
                if let Some(toggle) = e.toggle {
                    map.insert("toggle".into(), json!(toggle));
                }
                if !e.automation_id.is_empty() {
                    map.insert("automationId".into(), json!(e.automation_id));
                }
                Some(shown)
            })
            .collect();
        let window = snapshot.windows.first();
        json!({
            "shot": { "width": view.shot.width, "height": view.shot.height },
            "display": view.display + 1,
            "displays": view.displays.len(),
            "window": window.map(|w| json!({ "title": w.title.trim(), "process": w.process, "pid": w.pid, "handle": w.handle })),
            "readable": window.is_some_and(|w| matches!(w.status, WindowStatus::Read | WindowStatus::Partial)),
            "elements": elements,
            "cursor": cursor.and_then(|(x, y)| view.to_shot(x, y)).map(|(x, y)| json!({ "x": x, "y": y })),
            "unchanged": unchanged,
        })
    }

    /// The titled windows, front to back, without the bar.
    async fn windows(&self) -> Result<Vec<Value>, String> {
        let all = self
            .driver
            .desktop(&DesktopQuery {
                title: None,
                pid: None,
                handle: None,
                foreground_only: false,
                max_elements: 1,
                budget_ms: 300,
            })
            .await?;
        let windows: Vec<Value> = all
            .windows
            .iter()
            .filter(|w| !w.taskbar && !w.title.trim().is_empty() && !is_own_window(&w.title))
            .map(|w| {
                json!({
                    "title": w.title.trim(),
                    "process": w.process,
                    "foreground": w.foreground,
                    "minimized": w.status == WindowStatus::Minimized,
                })
            })
            .collect();
        Ok(answer(json!({ "windows": windows })))
    }

    fn element(state: &State, id: usize) -> Result<(&DesktopWindow, &Element), String> {
        let element = state
            .snapshot
            .elements
            .get(id)
            .ok_or_else(|| format!("There is no element {id} in the last look."))?;
        Ok((&state.snapshot.windows[element.window], element))
    }

    /// Where a step goes, in screen coordinates: an element found again where it is now, or a place
    /// of the picture.
    async fn place(
        &self,
        state: &State,
        args: &Args,
        element: &str,
        x: &str,
        y: &str,
    ) -> Result<Option<(i64, i64)>, String> {
        if let Some(id) = number(args, element) {
            let (window, found) = Self::element(state, id as usize)?;
            let name = if found.name.is_empty() {
                found.role.clone()
            } else {
                format!("{:?}", found.name)
            };
            return match self.driver.locate(window, found).await {
                Err(reason) => Err(format!("{name} cannot be used: {reason}.")),
                Ok(Some(now)) => match now.covered_by {
                    Some(over) => Err(format!("{name} is under the window {over:?} now.")),
                    None => Ok(Some(now.rect.center())),
                },
                Ok(None) => Ok(Some(found.rect.center())),
            };
        }
        let (Some(px), Some(py)) = (number(args, x), number(args, y)) else {
            // Where the pointer is.
            let home = state.home.as_ref().filter(|_| x == "x");
            if let (Some(home), Ok(at)) = (home, self.driver.cursor_position().await) {
                let clicks = text(args, "do").is_some_and(|kind| kind.ends_with("click"));
                if clicks && !self.driver.is_part_of(home.handle, Some(at)) {
                    return Err(outside(home));
                }
            }
            return Ok(None);
        };
        let view = state
            .view
            .as_ref()
            .ok_or("There has been no look at the screen yet.")?;
        let (area, shot) = (view.area(), view.shot);
        if px < 0.0 || py < 0.0 || px >= shot.width as f64 || py >= shot.height as f64 {
            return Err(format!(
                "({px}, {py}) is outside the {}x{} picture.",
                shot.width, shot.height
            ));
        }
        let at = (
            area.x + (px * area.width as f64 / shot.width as f64).round() as i64,
            area.y + (py * area.height as f64 / shot.height as f64).round() as i64,
        );
        match &state.home {
            Some(home) if !self.driver.is_part_of(home.handle, Some(at)) => Err(outside(home)),
            _ => Ok(Some(at)),
        }
    }

    /// Keys and words go to the window the last look read: while the bar has the keyboard, that
    /// window is brought to the front first.
    async fn give_keyboard_to_target(&self, state: &State) -> Result<(), String> {
        let (front, _) = self.driver.foreground().await.unwrap_or_default();
        if !is_own_window(&front) {
            return Ok(());
        }
        let target = state
            .target
            .as_ref()
            .filter(|w| !w.title.trim().is_empty())
            .ok_or("There is no window to type into.")?;
        self.driver
            .switch_window(
                &WindowQuery {
                    title: Some(target.title.trim().to_owned()),
                    pid: None,
                    max_elements: 0,
                    budget_ms: 0,
                },
                Placement::default(),
            )
            .await
            .map(|_| ())
    }

    /// Moves the mouse, with the app's own pointer beside it for the user to follow.
    async fn point_to(&self, (x, y): (i64, i64)) -> Result<(), String> {
        self.driver.show_pointer(Some((x, y)));
        self.driver.move_mouse(x, y).await
    }

    fn mark_click(&self, x: i64, y: i64) {
        if self.driver.draws_marks() {
            self.driver.show_marks(vec![Mark {
                shape: MarkShape::Point { x, y },
                text: None,
                lasts: Some(CLICK_MARK),
            }]);
        }
    }

    async fn act(&self, args: &Args) -> Result<Vec<Value>, String> {
        if self.driver.screen_locked() {
            return Err("The screen is locked.".into());
        }
        let mut state = self.state.lock().await;
        // Not the frame an agent puts around the screens: the bar tells what runs, and the pointer where.
        self.driver.show_pointer(None);
        if let Some(view) = &state.view {
            state.before = self.driver.thumbnail(view.area()).await.ok();
        }
        let through = self.driver.reach_through_card();
        let done = self.step(&state, args).await;
        if through.is_some() {
            // The system hands a click out a moment after it was sent.
            tokio::time::sleep(CLICK_LANDS).await;
        }
        drop(through);
        state.acted = true;
        done.map(|said| answer(json!({ "said": said })))
    }

    async fn step(&self, state: &State, args: &Args) -> Result<String, String> {
        let kind = text(args, "do").unwrap_or_default();
        self.stay_home(state, &kind, args).await?;
        let clicks = match kind.as_str() {
            "click" => Some((MouseButton::Left, 1)),
            "double_click" => Some((MouseButton::Left, 2)),
            "triple_click" => Some((MouseButton::Left, 3)),
            "right_click" => Some((MouseButton::Right, 1)),
            "middle_click" => Some((MouseButton::Middle, 1)),
            _ => None,
        };
        if let Some((button, count)) = clicks {
            let modifiers = text(args, "modifiers").map_or(Vec::new(), |m| parse_key_combo(&m));
            if let Some(other) = modifiers.iter().find(|m| !is_modifier(m)) {
                return Err(format!("{other} is not a key to hold during a click."));
            }
            if let Some((x, y)) = self.place(state, args, "element", "x", "y").await? {
                self.point_to((x, y)).await?;
                self.mark_click(x, y);
            } else if let Ok((x, y)) = self.driver.cursor_position().await {
                self.driver.show_pointer(Some((x, y)));
                self.mark_click(x, y);
            }
            self.driver.click(button, count, &modifiers).await?;
            return Ok("Clicked.".into());
        }
        match kind.as_str() {
            "move" => {
                let to = self
                    .place(state, args, "element", "x", "y")
                    .await?
                    .ok_or("move needs an element, or x and y")?;
                self.point_to(to).await?;
                Ok("Moved.".into())
            }
            "drag" => {
                let from = self
                    .place(state, args, "element", "x", "y")
                    .await?
                    .ok_or("drag needs an element, or x and y")?;
                let to = self
                    .place(state, args, "to_element", "to_x", "to_y")
                    .await?
                    .ok_or("drag needs to_element, or to_x and to_y")?;
                self.drag(from, to).await?;
                Ok("Dragged.".into())
            }
            "scroll" => {
                if let Some(to) = self.place(state, args, "element", "x", "y").await? {
                    self.point_to(to).await?;
                }
                let amount = number(args, "amount")
                    .unwrap_or(5.0)
                    .round()
                    .clamp(1.0, 60.0) as i64;
                let (dx, dy) = match text(args, "direction").as_deref() {
                    Some("down") => (0, amount),
                    Some("up") => (0, -amount),
                    Some("right") => (amount, 0),
                    Some("left") => (-amount, 0),
                    _ => return Err("direction must be up, down, left or right".into()),
                };
                self.driver.scroll(dx, dy).await?;
                Ok("Scrolled.".into())
            }
            "type" => self.type_text(state, args).await,
            "keys" => {
                let keys = text(args, "keys").ok_or("keys must name a key")?;
                self.give_keyboard_to_target(state).await?;
                let times = number(args, "times").unwrap_or(1.0).clamp(1.0, 50.0) as u32;
                let combo = parse_key_combo(&keys);
                for _ in 0..times {
                    self.driver.press_keys(&combo).await?;
                }
                Ok("Pressed.".into())
            }
            "open_app" => {
                let wanted = names(args, "name");
                let name = match (&wanted[..], text(args, "url")) {
                    ([], _) => return Err("open_app needs a name".into()),
                    ([one], None) => one.clone(),
                    (several, url) => match self.driver.find_app(several.to_vec()).await {
                        Some(name) => name,
                        // No such app here: its site.
                        None => {
                            let url = url.ok_or(NO_SUCH_APP)?;
                            self.driver.open_address(&url).await?;
                            return Ok(format!("Opened {url}."));
                        }
                    },
                };
                self.driver.open_app(&name).await
            }
            "find" => {
                self.give_keyboard_to_target(state).await?;
                let what = text(args, "text").ok_or("find needs a text")?;
                self.driver.press_keys(&parse_key_combo("ctrl+f")).await?;
                tokio::time::sleep(Duration::from_millis(250)).await;
                self.driver.type_text(&what).await?;
                self.driver.press_keys(&parse_key_combo("enter")).await?;
                Ok(format!("Looked for {what:?}."))
            }
            "open_url" => {
                let url = text(args, "url").ok_or("open_url needs a url")?;
                self.driver.open_address(&url).await?;
                Ok(format!("Opened {url}."))
            }
            "open_own_browser" => {
                let url = text(args, "url");
                self.driver.open_own_browser(url.as_deref()).await
            }
            "switch_window" => {
                let mut failed = "switch_window needs a window".to_owned();
                for title in names(args, "window") {
                    let query = WindowQuery {
                        title: Some(title),
                        pid: None,
                        max_elements: 0,
                        budget_ms: 0,
                    };
                    match self
                        .driver
                        .switch_window(&query, Placement::default())
                        .await
                    {
                        Ok(front) => return Ok(format!("{front:?} is in front.")),
                        Err(error) => failed = error,
                    }
                }
                Err(failed)
            }
            "window" => {
                self.give_keyboard_to_target(state).await?;
                let command = match text(args, "command").as_deref() {
                    Some("minimize") => WindowCommand::Minimize,
                    Some("maximize") => WindowCommand::Maximize,
                    Some("restore") => WindowCommand::Restore,
                    Some("close") => WindowCommand::Close,
                    _ => return Err("command must be minimize, maximize, restore or close".into()),
                };
                self.driver
                    .window_command(command)
                    .await
                    .map(|title| format!("Done with {title:?}."))
            }
            other => Err(format!("There is no step {other:?}.")),
        }
    }

    async fn drag(&self, from: (i64, i64), to: (i64, i64)) -> Result<(), String> {
        self.point_to(from).await?;
        self.driver.mouse_button(MouseButton::Left, true).await?;
        self.driver.show_pointer(Some(to));
        // In small steps: many programs start a drag only once they have seen the pointer move.
        let moved = async {
            for step in 1..=10 {
                let along = |a: i64, b: i64| a + (b - a) * step / 10;
                self.driver
                    .move_mouse(along(from.0, to.0), along(from.1, to.1))
                    .await?;
                tokio::time::sleep(Duration::from_millis(12)).await;
            }
            Ok::<(), String>(())
        }
        .await;
        let released = self.driver.mouse_button(MouseButton::Left, false).await;
        moved?;
        released
    }

    async fn type_text(&self, state: &State, args: &Args) -> Result<String, String> {
        let typed = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or("type needs a text")?;
        if typed.encode_utf16().count() > MAX_TEXT {
            return Err(format!("A text to type is at most {MAX_TEXT} characters."));
        }
        let mut field = None;
        if let Some(id) = number(args, "element") {
            let (window, element) = Self::element(state, id as usize)?;
            if element.password {
                return Err(PASSWORD_FIELD.into());
            }
            field = Some((window.clone(), element.clone()));
        }
        match self.place(state, args, "element", "x", "y").await? {
            Some((x, y)) => {
                self.point_to((x, y)).await?;
                self.mark_click(x, y);
                self.driver.click(MouseButton::Left, 1, &[]).await?;
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            None => self.give_keyboard_to_target(state).await?,
        }
        // The keys go to the window in front, which must be the field's.
        let main = state.snapshot.windows.first();
        if let Some(window) = main.filter(|_| field.is_some()) {
            let until = Instant::now() + COMES_FORWARD;
            while !self.driver.is_part_of(window.handle, None) {
                if Instant::now() >= until {
                    return Err(format!(
                        "Nothing was typed: {:?} did not come to the front.",
                        window.title.trim()
                    ));
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        if let Ok(Some(focused)) = self.driver.focused_element().await {
            if focused.password {
                return Err(PASSWORD_FIELD.into());
            }
        }
        if yes(args, "clear") {
            for keys in ["ctrl+a", "backspace"] {
                self.driver.press_keys(&parse_key_combo(keys)).await?;
            }
        }
        let before = self.value_of(&field).await;
        if !typed.is_empty() {
            self.driver.type_text(typed).await?;
        }
        if yes(args, "enter") {
            self.driver.press_keys(&parse_key_combo("enter")).await?;
            return Ok("Typed and pressed Enter.".into());
        }
        let mut now = self.value_of(&field).await;
        // A program may take the last letters a moment after they were sent.
        let until = Instant::now() + TAKES_TEXT;
        while !typed.is_empty() && now.is_some() && now == before {
            if Instant::now() >= until {
                return Err("The field did not take the text: it reads as before.".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            now = self.value_of(&field).await;
        }
        Ok(match now {
            Some(value) => format!(
                "Typed. The field reads {:?}.",
                value.chars().take(200).collect::<String>()
            ),
            None => "Typed.".into(),
        })
    }

    async fn value_of(&self, field: &Option<(DesktopWindow, Element)>) -> Option<String> {
        let (window, element) = field.as_ref()?;
        self.driver.read_value(window, element).await.ok().flatten()
    }

    async fn show(&self, args: &Args) -> Result<Vec<Value>, String> {
        let state = self.state.lock().await;
        let view = match &state.view {
            Some(view) => view.clone(),
            None => self.view_for(None).await?,
        };
        let marks = marks::read(
            args.get("marks").unwrap_or(&Value::Null),
            "element",
            &view,
            &|id| Self::element(&state, id).map(|(_, element)| element.rect),
        )?;
        if yes(args, "clear") {
            self.driver.clear_marks();
        }
        self.driver.show_marks(marks);
        Ok(answer(json!({ "said": "Drawn." })))
    }

    /// The area a picture or a recording takes: the display, or the window the last look read.
    async fn area(&self, args: &Args) -> Result<Rect, String> {
        let state = self.state.lock().await;
        let view = match &state.view {
            Some(view) => view.clone(),
            None => self.view_for(None).await?,
        };
        let window = state
            .target
            .as_ref()
            .filter(|_| yes(args, "window"))
            .and_then(|w| w.rect.intersect(&view.area()));
        Ok(window.unwrap_or(view.area()))
    }

    /// The control under the pointer, for "this one" and "click here".
    async fn pointed(&self) -> Result<Vec<Value>, String> {
        let (x, y) = self.driver.cursor_position().await?;
        let found = self.driver.element_at(x, y).await.ok().flatten();
        Ok(answer(
            json!({ "element": found.as_ref().map(pointed_json) }),
        ))
    }

    /// Starts telling what the user does.
    fn watch(&self) -> Result<Vec<Value>, String> {
        let Some(mut inputs) = self.driver.watch_user() else {
            return Ok(answer(json!({ "watching": false })));
        };
        let (events, driver, learning) = (
            self.events.clone(),
            self.driver.clone(),
            self.learning.clone(),
        );
        tokio::spawn(async move {
            let mut secret = false;
            while let Some(input) = inputs.recv().await {
                let mut params = match &input {
                    UserInput::Move => json!({ "kind": "move" }),
                    UserInput::Wheel => json!({ "kind": "wheel" }),
                    UserInput::EscapeTwice => json!({ "kind": "escape_twice" }),
                    UserInput::Click { x, y, button } => {
                        json!({ "kind": "click", "x": x, "y": y, "button": button_name(*button) })
                    }
                    UserInput::Key {
                        vk,
                        text,
                        modifiers,
                    } => json!({ "kind": "key", "vk": vk, "text": text, "modifiers": modifiers }),
                };
                if learning.load(std::sync::atomic::Ordering::Relaxed) {
                    let read = match &input {
                        UserInput::Click { x, y, .. } => driver.element_at(*x, *y).await,
                        UserInput::Key { .. } => driver.focused_element().await,
                        _ => Ok(None),
                    };
                    // A field that cannot be read may be one for a password.
                    let hidden = match &read {
                        Ok(element) => element.as_ref().is_some_and(|e| e.password),
                        Err(_) => matches!(input, UserInput::Key { .. }),
                    };
                    if of_a_secret(&mut secret, &input, hidden) {
                        // Neither the letter nor the key that wrote it.
                        params["text"] = Value::Null;
                        params["vk"] = Value::Null;
                    }
                    let element = read.ok().flatten();
                    params["element"] = json!(element.as_ref().map(pointed_json));
                }
                let told = events
                    .send(json!({ "jsonrpc": "2.0", "method": USER_INPUT, "params": params }));
                if told.is_err() {
                    break;
                }
            }
        });
        Ok(answer(json!({ "watching": true })))
    }
}

#[async_trait]
impl ToolServer for LiveControl {
    fn name(&self) -> &str {
        "ai-bridge-voice-control"
    }

    /// Listed for the handshake only: the core knows them.
    fn tools(&self) -> Vec<Value> {
        [
            "look",
            "glance",
            "act",
            "show",
            "clear",
            "copy",
            "copy_text",
            "record",
            "pointed",
            "read",
            "page",
            "windows",
            "has_app",
            "app_names",
            "one_window",
            "setup",
            "watch",
            "learn",
            "release",
        ]
        .into_iter()
        .map(|name| json!({ "name": name, "inputSchema": { "type": "object" } }))
        .collect()
    }

    fn notifications(&self) -> Option<UnboundedReceiver<Value>> {
        self.listener
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    async fn call(&self, name: &str, args: Args) -> Result<Vec<Value>, String> {
        match name {
            "look" => self.look(&args).await,
            "glance" => self.glance(&args).await,
            "read" => self.read().await,
            "page" => self.page().await,
            "one_window" => self.one_window(yes(&args, "on")).await,
            // The user's choices (`Config::for_helper`).
            "setup" => {
                let size = match text(&args, "markSize").as_deref() {
                    Some("small") => 0.7,
                    Some("large") => 1.6,
                    _ => 1.0,
                };
                let colour = text(&args, "markColour").unwrap_or_default();
                self.driver.mark_style(size, &colour);
                let display = args.get("display").and_then(Value::as_u64).unwrap_or(0);
                self.display.store(display as usize, Ordering::Relaxed);
                self.driver
                    .mouse_tolerance(match text(&args, "mouseSensitivity").as_deref() {
                        Some("low") => 60,
                        Some("high") => 5,
                        _ => 14,
                    });
                Ok(answer(json!({})))
            }
            "copy_text" => {
                let words = args.get("text").and_then(Value::as_str).unwrap_or_default();
                self.driver.copy_text(words).await?;
                Ok(answer(json!({ "said": "Copied." })))
            }
            "act" => self.act(&args).await,
            "show" => self.show(&args).await,
            "clear" => {
                self.driver.clear_marks();
                Ok(answer(json!({})))
            }
            "copy" => {
                let area = self.area(&args).await?;
                self.driver.copy_picture(area).await?;
                Ok(answer(json!({ "said": "Copied." })))
            }
            "record" => {
                let area = self.area(&args).await?;
                let file = text(&args, "file").ok_or("record needs a file")?;
                let seconds = number(&args, "seconds").unwrap_or(10.0).clamp(1.0, 60.0);
                self.driver
                    .record(area, seconds, std::path::Path::new(&file))
                    .await?;
                Ok(answer(json!({ "file": file })))
            }
            "pointed" => self.pointed().await,
            "windows" => self.windows().await,
            "has_app" => {
                let found = self.driver.find_app(names(&args, "name")).await;
                Ok(answer(json!({ "found": found })))
            }
            "app_names" => Ok(answer(json!({ "names": self.driver.app_names().await }))),
            "watch" => self.watch(),
            "learn" => {
                let on = yes(&args, "on");
                self.learning
                    .store(on, std::sync::atomic::Ordering::Relaxed);
                self.driver.watch_text(on);
                Ok(answer(json!({})))
            }
            // Never behind the lock a long step holds: this is what ends that step.
            "release" => {
                self.driver.interrupt();
                self.driver.release_everything();
                Ok(answer(json!({})))
            }
            other => Err(format!("Unknown tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::server::fake::{FakeDriver, SCREEN};
    use super::*;
    use ai_bridge_core::voice_control::CARD_TITLE;

    fn args(value: Value) -> Args {
        value.as_object().cloned().unwrap()
    }

    fn data(content: &[Value]) -> Value {
        serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap()
    }

    fn mail() -> DesktopSnapshot {
        let mut window = DesktopWindow::new(
            7,
            "Mail",
            "mail",
            Rect::new(0, 0, SCREEN.width, SCREEN.height),
        );
        window.foreground = true;
        let mut password = Element::new(
            0,
            ElementKind::Control,
            "Edit",
            "Password",
            Rect::new(300, 300, 200, 30),
        );
        password.password = true;
        password.value = Some("hunter2".into());
        DesktopSnapshot {
            windows: vec![window],
            elements: vec![
                Element::new(
                    0,
                    ElementKind::Control,
                    "Button",
                    "Send",
                    Rect::new(150, 150, 60, 30),
                ),
                password,
            ],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn a_look_answers_with_the_controls_in_the_pixels_of_the_picture() {
        let driver = FakeDriver::with_desktop(vec![mail()]);
        let live = LiveControl::new(driver.clone());
        let seen = live
            .call("look", args(json!({"picture":true})))
            .await
            .unwrap();
        let look = data(&seen);
        assert_eq!(look["shot"], json!({"width":1280,"height":800}));
        assert_eq!(look["window"]["title"], "Mail");
        assert_eq!(look["elements"][0]["name"], "Send");
        assert_eq!(look["elements"][0]["x"], 100);
        assert_eq!(seen[1]["type"], "image");
        // A secret never leaves the helper.
        assert_eq!(look["elements"][1]["password"], true);
        assert!(!look.to_string().contains("hunter2"));
        assert!(
            driver.log().contains(&"cover 300,300 200x30".to_owned()),
            "the picture must not show it either"
        );
    }

    #[tokio::test]
    async fn the_whole_text_of_the_window_behind_the_card_is_read() {
        let mut open = mail();
        let mut card =
            DesktopWindow::new(9, CARD_TITLE, "ai-bridge-desktop", Rect::new(0, 0, 9, 9));
        card.foreground = true;
        open.windows[0].foreground = false;
        open.windows.insert(0, card);
        let driver = FakeDriver::with_desktop(vec![open.clone(), open, mail()]);
        *driver.value.lock().unwrap() = Some("Merhaba, teklif ektedir.".into());
        let live = LiveControl::new(driver.clone());
        let read = data(&live.call("read", Args::new()).await.unwrap());
        assert_eq!(
            read,
            json!({ "text": "Merhaba, teklif ektedir.", "more": false })
        );
        assert!(driver.log().contains(&"words Mail".to_owned()));
        *driver.value.lock().unwrap() = None;
        let error = live.call("read", Args::new()).await.unwrap_err();
        assert!(error.contains("no text"), "{error}");
    }

    #[tokio::test]
    async fn a_step_goes_to_an_element_of_the_last_look() {
        let driver = FakeDriver::with_desktop(vec![mail()]);
        let live = LiveControl::new(driver.clone());
        assert!(live
            .call("act", args(json!({"do":"click","element":0})))
            .await
            .is_err());
        live.call("look", Args::new()).await.unwrap();
        live.call("act", args(json!({"do":"click","element":0})))
            .await
            .unwrap();
        live.call("act", args(json!({"do":"click","x":10,"y":20})))
            .await
            .unwrap();
        let log = driver.log().join("|");
        assert!(log.contains("move 180,165"), "{log}");
        assert!(log.contains("move 15,30"), "{log}");
        // The user follows its own pointer there, and no frame blinks around the screens.
        assert!(log.contains("pointer 180,165"), "{log}");
        assert_eq!(*driver.in_control.lock().unwrap(), 0);
    }

    #[test]
    fn every_key_the_spoken_commands_press_is_known() {
        for keys in ai_bridge_core::voice_control::grammar::key_combos() {
            for key in parse_key_combo(keys) {
                assert!(super::super::driver::virtual_key(&key).is_some(), "{key}");
            }
        }
    }

    #[tokio::test]
    async fn only_the_window_the_user_named_is_used() {
        let driver = FakeDriver::with_desktop(vec![mail()]);
        let live = LiveControl::new(driver.clone());
        let kept = live
            .call("one_window", args(json!({"on":true})))
            .await
            .unwrap();
        assert_eq!(data(&kept)["window"], "Mail");
        live.call("look", Args::new()).await.unwrap();
        for step in [
            json!({"do":"open_app","name":"Paint"}),
            json!({"do":"open_url","url":"https://example.com"}),
            json!({"do":"switch_window","window":"Paint"}),
            json!({"do":"keys","keys":"alt+tab"}),
            json!({"do":"keys","keys":"win+r"}),
        ] {
            let refused = live.call("act", args(step)).await.unwrap_err();
            assert!(refused.contains("Only the window \"Mail\""), "{refused}");
        }
        for step in [
            json!({"do":"click","element":0}),
            json!({"do":"keys","keys":"ctrl+tab"}),
        ] {
            live.call("act", args(step)).await.unwrap();
        }
        live.call("one_window", args(json!({"on":false})))
            .await
            .unwrap();
        live.call("act", args(json!({"do":"keys","keys":"alt+tab"})))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn the_display_the_user_chose_is_looked_at_and_its_uppermost_window_read() {
        let mut both = mail();
        let mut paint = DesktopWindow::new(9, "Paint", "mspaint", Rect::new(2000, 50, 800, 600));
        paint.status = WindowStatus::Read;
        let there = DesktopSnapshot {
            windows: vec![paint.clone()],
            ..Default::default()
        };
        both.windows.push(paint);
        let with = |reads: Vec<DesktopSnapshot>| {
            let driver = FakeDriver::with_desktop(reads);
            *driver.displays.lock().unwrap() = vec![
                Rect::new(0, 0, SCREEN.width, SCREEN.height),
                Rect::new(1920, 0, 1280, 800),
            ];
            LiveControl::new(driver)
        };
        // One look at the window in front; then that one, every window, and the one chosen.
        let live = with(vec![both.clone(), both.clone(), both.clone(), there]);
        let first = live.call("look", Args::new()).await.unwrap();
        assert_eq!(
            (&data(&first)["display"], &data(&first)["displays"]),
            (&json!(1), &json!(2))
        );
        live.call("setup", args(json!({ "display": 2 })))
            .await
            .unwrap();
        let second = live.call("look", Args::new()).await.unwrap();
        assert_eq!(data(&second)["display"], 2);
        assert_eq!(data(&second)["window"]["handle"], 9);
        // One that is not connected any more does not count.
        let live = with(vec![both]);
        live.call("setup", args(json!({ "display": 5 })))
            .await
            .unwrap();
        let gone = live.call("look", Args::new()).await.unwrap();
        assert_eq!(data(&gone)["display"], 1);
    }

    #[tokio::test]
    async fn a_glance_leaves_the_last_look_as_it_is() {
        let live = LiveControl::new(FakeDriver::with_desktop(vec![mail()]));
        live.call("look", Args::new()).await.unwrap();
        let seen = live
            .call("glance", args(json!({"picture":true})))
            .await
            .unwrap();
        assert_eq!((&data(&seen)["handle"], seen.len()), (&json!(7), 2));
        live.call("act", args(json!({"do":"click","element":0})))
            .await
            .unwrap();
    }

    #[test]
    fn no_key_of_a_password_is_learned() {
        let key = |vk| UserInput::Key {
            vk,
            text: None,
            modifiers: Vec::new(),
        };
        let mut secret = false;
        assert!(!of_a_secret(&mut secret, &key(0x41), false));
        assert!(of_a_secret(&mut secret, &key(0x42), true));
        // The field is left before this key was looked at: it was still for the password.
        assert!(of_a_secret(&mut secret, &key(0x43), false));
        assert!(!of_a_secret(&mut secret, &key(0x09), false));
        assert!(!of_a_secret(&mut secret, &key(0x44), false));
        let click = UserInput::Click {
            x: 1,
            y: 1,
            button: MouseButton::Left,
        };
        assert!(!of_a_secret(&mut secret, &click, true));
        assert!(of_a_secret(&mut secret, &key(0x45), false));
    }

    #[tokio::test]
    async fn a_field_that_does_not_take_the_text_is_told() {
        let driver = FakeDriver::with_desktop(vec![mail()]);
        *driver.value.lock().unwrap() = Some("as before".into());
        let live = LiveControl::new(driver.clone());
        live.call("look", Args::new()).await.unwrap();
        let typed = live
            .call("act", args(json!({"do":"type","element":0,"text":"hello"})))
            .await;
        assert!(typed.unwrap_err().contains("did not take the text"));
    }

    #[tokio::test]
    async fn nothing_is_typed_into_a_password_field() {
        let driver = FakeDriver::with_desktop(vec![mail()]);
        let live = LiveControl::new(driver.clone());
        live.call("look", Args::new()).await.unwrap();
        let refused = live
            .call(
                "act",
                args(json!({"do":"type","element":1,"text":"secret"})),
            )
            .await
            .unwrap_err();
        assert_eq!(refused, PASSWORD_FIELD);
        assert!(!driver.log().join("|").contains("secret"));
    }

    #[tokio::test]
    async fn a_step_that_does_not_exist_or_lacks_its_place_says_so() {
        let live = LiveControl::new(FakeDriver::with_desktop(vec![mail()]));
        for (step, why) in [
            (json!({"do":"dance"}), "no step"),
            (json!({"do":"drag","x":1,"y":1}), "to_element"),
            (json!({"do":"scroll","direction":"sideways"}), "direction"),
            (json!({"do":"click","x":5000,"y":1}), "outside"),
        ] {
            live.call("look", Args::new()).await.unwrap();
            let error = live.call("act", args(step)).await.unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }
}
