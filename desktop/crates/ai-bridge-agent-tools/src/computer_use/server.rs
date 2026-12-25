//! Experimental computer use as a local stdio MCP server.
//!
//! Ports `backend/src/agent-tools/computer-use/server.ts`. The Claude CLI's own computer use is
//! macOS-only and not available to the harnesses at all, so this is ours: a plain MCP server any agent
//! can load - Claude through `--mcp-config`, an ACP harness through the session's `mcpServers`. Every
//! tool is an ordinary MCP tool, so the agent's usual permission prompt applies to each action.
//!
//! Coordinates in and out are in the pixels of the last screenshot the model received (scaled to fit
//! 1280x800); the server converts them to the screen's. The `android_` tools ([`super::android`])
//! have their own pixels, the device's, and never touch the desktop.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai_bridge_core::images::summary::{summarize_images, ImageAttachment, SummaryOptions};
use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::desktop::{self, DesktopSnapshot, DesktopWindow, Element, View, WindowStatus};
use super::driver::{
    fit_inside, is_modifier, parse_key_combo, Driver, MouseButton, Placement, Rect, WindowQuery,
    JPEG,
};
use super::window_layout::{
    format_window_layout, parse_window_tree, platform_name, unsupported_message, LayoutContext,
};
use super::{changes, marks};
use crate::jsfmt::{js_num, js_round, utf16_len};
use crate::mcp::ToolServer;

pub const COMPUTER_USE_SERVER_NAME: &str = "ai-bridge-computer-use";

const MAX_WIDTH: i64 = 1280;
const MAX_HEIGHT: i64 = 800;
/// The capture a text screenshot is described from (textScreenshots): the screen's own pixels up to 4K,
/// since OCR misreads text that was scaled down.
const TEXT_MAX_WIDTH: i64 = 3840;
const TEXT_MAX_HEIGHT: i64 = 2400;
const MAX_TEXT: usize = 5000;
/// How long window_layout walks a window's tree before answering with what it has.
const WINDOW_BUDGET_MS: u64 = 8000;
/// What a look at the screen waits after input, so that a click and a screenshot in one reply show the
/// click's result and the model does not have to look again. Where the platform gives thumbnails the
/// wait ends as soon as the screen has stopped changing ([`changes::settled`]); this is the rest.
const SCREEN_SETTLES: Duration = Duration::from_millis(250);
/// How long the user's mouse and keyboard must have been still before this server moves them.
const QUIET: Duration = Duration::from_millis(700);
/// How long it waits for that before giving up.
const QUIET_WAIT: Duration = Duration::from_secs(10);
const USER_ACTIVE: &str = "The user is using the mouse or keyboard, so nothing was done: their input and this tool's would mix. Wait a moment and try again; if they keep on, ask them in the chat whether to go on.";
/// The tools that move the mouse, press keys or change which window has the keyboard.
const INPUT_TOOLS: [&str; 12] = [
    "mouse_move",
    "left_click",
    "right_click",
    "middle_click",
    "double_click",
    "triple_click",
    "left_click_drag",
    "scroll",
    "type",
    "key",
    "open_app",
    "switch_window",
];
/// The tools besides [`INPUT_TOOLS`] that need the screen itself, which a lock takes away.
const SCREEN_TOOLS: [&str; 5] = [
    "screenshot",
    "cursor_position",
    "zoom",
    "copy_screenshot",
    "record_screen",
];
/// Why those are refused while the screen is locked. On a locked screen the mouse and the keyboard
/// reach the lock screen's own desktop, which this program cannot use, and a capture of the display
/// fails; the windows behind it still answer accessibility and draw themselves.
const SCREEN_LOCKED: &str = "The screen is locked, so nothing was done: the mouse, the keyboard and screenshots of the display reach nothing until the user unlocks it. Behind the lock screen the windows still answer: snapshot with window lists a window's controls (with screenshot: true, a picture of that window alone), and press_control, set_control_text, scroll_control and window_menu act on them. If those cannot do it, ask the user to unlock the screen; Keep the screen on and unlocked, in Settings, keeps it from locking on its own while an agent works.";
/// What a snapshot adds while the screen is locked.
const SNAPSHOT_LOCKED: &str = "The screen is locked: until the user unlocks it, the mouse and keyboard tools are refused and there is no screenshot of the display. Act on these controls with press_control, set_control_text, scroll_control and window_menu; with window and screenshot: true, that window is pictured alone, but a browser or an Electron app stops drawing behind the lock, so its picture may be from before the lock.";
/// How long after input a look still waits for the screen to stop changing.
const MAY_STILL_CHANGE: Duration = Duration::from_millis(1_000);
/// The tools run_steps takes, besides the numbered-control ones of a desktop reader.
const STEP_TOOLS: [&str; 17] = [
    "mouse_move",
    "left_click",
    "right_click",
    "middle_click",
    "double_click",
    "triple_click",
    "left_click_drag",
    "scroll",
    "type",
    "key",
    "open_app",
    "switch_window",
    "wait",
    "wait_for",
    "press_control",
    "set_control_text",
    "scroll_control",
];
const MAX_STEPS: usize = 20;
/// How often wait_for looks again.
const WAIT_FOR_EVERY: Duration = Duration::from_millis(400);

type Args = Map<String, Value>;

fn point(description: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "x": { "type": "number", "description": format!("{description} x, in screenshot pixels") },
            "y": { "type": "number", "description": format!("{description} y, in screenshot pixels") },
        },
    })
}

fn click_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "x": { "type": "number", "description": "Target x in screenshot pixels. Omit to click where the cursor is." },
            "y": { "type": "number", "description": "Target y in screenshot pixels. Omit to click where the cursor is." },
            "modifiers": { "type": "string", "description": "Keys held during the click, e.g. \"ctrl\" or \"ctrl+shift\"." },
        },
    })
}

const SCREENSHOT_AS_TEXT: &str = "Capture the primary screen, scaled to fit 1280x800, and describe it in text: the text on it, \
the shapes of the interface with their positions, and its colors. Every other tool takes coordinates in these pixels.";

/// The tools, as `tools/list` shows them.
pub fn tools() -> Vec<Value> {
    let mut mouse_move = point("Target");
    mouse_move["required"] = json!(["x", "y"]);
    vec![
        json!({
            "name": "screenshot",
            "description": "Capture the primary screen. Returns a picture scaled to fit 1280x800; every other tool takes coordinates in this image's pixels.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({ "name": "cursor_position", "description": "Report the mouse position in screenshot pixels.", "inputSchema": { "type": "object", "properties": {} } }),
        json!({ "name": "mouse_move", "description": "Move the mouse.", "inputSchema": mouse_move }),
        json!({ "name": "left_click", "description": "Left-click, optionally after moving to (x, y).", "inputSchema": click_schema() }),
        json!({ "name": "right_click", "description": "Right-click, optionally after moving to (x, y).", "inputSchema": click_schema() }),
        json!({ "name": "middle_click", "description": "Middle-click, optionally after moving to (x, y).", "inputSchema": click_schema() }),
        json!({ "name": "double_click", "description": "Double-click, optionally after moving to (x, y).", "inputSchema": click_schema() }),
        json!({ "name": "triple_click", "description": "Triple-click (select a line), optionally after moving to (x, y).", "inputSchema": click_schema() }),
        json!({
            "name": "left_click_drag",
            "description": "Press the left button at (start_x, start_y), drag to (x, y) and release.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_x": { "type": "number" }, "start_y": { "type": "number" }, "x": { "type": "number" }, "y": { "type": "number" },
                },
                "required": ["start_x", "start_y", "x", "y"],
            },
        }),
        json!({
            "name": "scroll",
            "description": "Scroll the mouse wheel, optionally after moving to (x, y).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "number" }, "y": { "type": "number" },
                    "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                    "amount": { "type": "number", "description": "Wheel notches, 1-20 (default 3)." },
                },
                "required": ["direction"],
            },
        }),
        json!({
            "name": "type",
            "description": "Type text into the focused window, as if from the keyboard.",
            "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] },
        }),
        json!({
            "name": "key",
            "description": "Press a key or combination, e.g. \"enter\", \"ctrl+c\", \"alt+tab\", \"ctrl+shift+t\".",
            "inputSchema": { "type": "object", "properties": { "keys": { "type": "string" } }, "required": ["keys"] },
        }),
        json!({
            "name": "window_layout",
            "description": "Describe a desktop window's controls in text, from the tree the app shows to accessibility tools: each control with a ref, its type, name, \
        automation id, state and box in screenshot pixels, then the layout slips found (siblings a few pixels out of line, controls cut off by their container, overlaps). \
        Reads WPF, WinForms, JavaFX, Qt and Win32 apps, and Java Swing when the Java Access Bridge is on; the window may be behind others. \
        Games and other GPU-drawn windows (Unity, Unreal) show no controls; use the screenshot for those.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "window": { "type": "string", "description": "A part of the window's title, or its process id. Default: the window in front." },
                    "max_elements": { "type": "number", "description": "How many elements to list at most, 20-1000 (default 200)." },
                },
            },
        }),
        json!({
            "name": "wait",
            "description": "Wait before the next action, e.g. for a window to open.",
            "inputSchema": { "type": "object", "properties": { "seconds": { "type": "number", "description": "0.1-30" } }, "required": ["seconds"] },
        }),
        json!({
            "name": "run_steps",
            "description": "Run several steps in one call, one after another, and look at the result once: much faster than a call per step. \
        Use it whenever the next steps do not depend on seeing the screen in between, e.g. click a field, type, press enter. It stops at the first step that fails and says which.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_STEPS,
                        "description": "Each step is a tool of this server by name with its own arguments beside it, e.g. {\"tool\": \"left_click\", \"x\": 40, \"y\": 60}, {\"tool\": \"type\", \"text\": \"hello\"}, {\"tool\": \"key\", \"keys\": \"enter\"}.",
                        "items": { "type": "object", "properties": { "tool": { "type": "string", "enum": STEP_TOOLS } }, "required": ["tool"] },
                    },
                    "then": { "type": "string", "enum": ["screenshot", "snapshot", "nothing"], "description": "What to look at after the last step (default screenshot)." },
                },
                "required": ["steps"],
            },
        }),
        json!({
            "name": "zoom",
            "description": "A sharp picture of one part of the screen at its own size, for text or icons too small to read in the screenshot. Its pixels are not screenshot pixels: keep using the screenshot's for the other tools.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "number", "description": "Left edge, in screenshot pixels" }, "y": { "type": "number", "description": "Top edge, in screenshot pixels" },
                    "width": { "type": "number" }, "height": { "type": "number" },
                },
                "required": ["x", "y", "width", "height"],
            },
        }),
    ]
}

/// The tools of a platform that can draw over the screen and record it.
fn screen_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "draw_on_screen",
            "description": "Draw over the screen for the user: a ring, box, arrow, words or numbered steps on what you talk about, e.g. to show them where to click. Clicks go through the drawing and screenshots leave it out.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "marks": { "type": "array", "minItems": 1, "maxItems": 20, "items": marks::schema("label") },
                    "clear": { "type": "boolean", "description": "Remove earlier drawings first." },
                },
                "required": ["marks"],
            },
        }),
        json!({ "name": "clear_drawings", "description": "Remove everything draw_on_screen drew.", "inputSchema": { "type": "object", "properties": {} } }),
        json!({ "name": "copy_screenshot", "description": "Put a full-size picture of the screen on the clipboard, for the user to paste.", "inputSchema": { "type": "object", "properties": {} } }),
        json!({
            "name": "record_screen",
            "description": "Record the screen into an MP4 file in the user's Videos folder and answer with its path. The recording has no sound.",
            "inputSchema": { "type": "object", "properties": { "seconds": { "type": "number", "description": "1-60 (default 10)" } } },
        }),
    ]
}

fn num(value: Option<&Value>, name: &str) -> Result<f64, String> {
    match value.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => Ok(n),
        _ => Err(format!("{name} must be a number")),
    }
}

fn optional_point(args: &Args) -> Result<Option<(f64, f64)>, String> {
    if !args.contains_key("x") && !args.contains_key("y") {
        return Ok(None);
    }
    Ok(Some((num(args.get("x"), "x")?, num(args.get("y"), "y")?)))
}

fn text(value: impl Into<String>) -> Vec<Value> {
    vec![json!({ "type": "text", "text": value.into() })]
}

fn flag(args: &Args, name: &str) -> Result<bool, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(format!("{name} must be true or false")),
    }
}

/// A label argument: a number of the latest snapshot.
fn label_arg(args: &Args, name: &str) -> Result<Option<usize>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_f64() {
            Some(n) if n >= 1.0 && n.fract() == 0.0 && n <= 1e6 => Ok(Some(n as usize)),
            _ => Err(format!(
                "{name} must be a [number] from the latest snapshot"
            )),
        },
    }
}

/// Moves every `boundingRectangle` of a raw window tree by (dx, dy).
fn shift_rects(value: &mut Value, dx: f64, dy: f64) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                if key == "boundingRectangle" {
                    if let Some(rect) = inner.as_array_mut() {
                        for (index, delta) in [(0, dx), (1, dy)] {
                            if let Some(n) = rect.get(index).and_then(Value::as_f64) {
                                rect[index] = json!(n + delta);
                            }
                        }
                    }
                } else {
                    shift_rects(inner, dx, dy);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| shift_rects(item, dx, dy)),
        _ => {}
    }
}

/// The controls of the window in front, numbered as the snapshot numbers them, for
/// run_control_sequence. `None` when the window in front is not the first one listed.
fn control_snapshot(
    snapshot: &DesktopSnapshot,
    labels: &[usize],
) -> Option<super::controls::Snapshot> {
    let front = snapshot.windows.first().filter(|w| {
        w.foreground && matches!(w.status, WindowStatus::Read | WindowStatus::Partial)
    })?;
    let targets = labels
        .iter()
        .map(|&at| &snapshot.elements[at])
        .take_while(|e| e.window == 0)
        .map(|e| super::controls::Target {
            runtime_id: e.runtime_id.clone(),
            name: e.name.clone(),
            automation_id: e.automation_id.clone(),
            role: e.role_id,
            kind: e.role.clone(),
            enabled: e.enabled,
        })
        .collect();
    Some(super::controls::Snapshot {
        window: super::controls::Window {
            #[cfg(windows)]
            test: None,
            handle: front.handle,
            pid: front.pid,
            title: front.title.clone(),
        },
        targets,
        partial: front.status == WindowStatus::Partial,
    })
}

/// What a label stands for, as a tool names it.
fn label_name(label: usize, element: &Element) -> String {
    if element.name.trim().is_empty() {
        format!("[{label}] {}", element.role)
    } else {
        let name: String = element.name.trim().chars().take(60).collect();
        format!("[{label}] {} {:?}", element.role, name)
    }
}

/// Where a tool acts when it was given labels in place of coordinates: screen points, and the
/// control `type` reads back.
#[derive(Default)]
struct Aim {
    point: Option<(i64, i64)>,
    start: Option<(i64, i64)>,
    field: Option<(DesktopWindow, Element)>,
}

/// window_layout's arguments: a title part or a process id, and how many elements to list.
pub fn window_query(args: &Args) -> Result<WindowQuery, String> {
    let max = match args.get("max_elements") {
        None => 200.0,
        Some(value) => num(Some(value), "max_elements")?,
    };
    if !(20.0..=1000.0).contains(&max) {
        return Err("max_elements must be a number from 20 to 1000".to_string());
    }
    let mut query = WindowQuery {
        title: None,
        pid: None,
        max_elements: js_round(max) as usize,
        budget_ms: WINDOW_BUDGET_MS,
    };
    let window = match args.get("window") {
        None | Some(Value::Null) => return Ok(query),
        Some(Value::Number(n)) => Value::String(js_num(n.as_f64().unwrap_or(0.0))),
        Some(other) => other.clone(),
    };
    if window == Value::String(String::new()) {
        return Ok(query);
    }
    let trimmed = match &window {
        Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return Err("window must be a part of a window's title, or a process id".to_string()),
    };
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        query.pid = trimmed.parse().ok();
    } else {
        query.title = Some(trimmed);
    }
    Ok(query)
}

/// Describes images in text (image summaries); a test seam.
#[async_trait]
pub trait DescribeImages: Send + Sync {
    async fn describe(
        &self,
        images: &[ImageAttachment],
        options: &SummaryOptions,
    ) -> Result<Vec<String>, String>;
}

/// The real description ([`summarize_images`]).
pub struct SystemDescribe;

#[async_trait]
impl DescribeImages for SystemDescribe {
    async fn describe(
        &self,
        images: &[ImageAttachment],
        options: &SummaryOptions,
    ) -> Result<Vec<String>, String> {
        summarize_images(images, options).await
    }
}

/// Runs the tools. Exported for tests with a fake driver.
pub struct ComputerUse {
    driver: Arc<dyn Driver>,
    text_screenshots: bool,
    describe: Arc<dyn DescribeImages>,
    /// The tools of an Android device, when this computer has adb.
    android: Option<super::android::Android>,
    last_input: Mutex<Option<Instant>>,
    /// The screen's thumbnail from before the latest input, where the platform makes one.
    before: Mutex<Option<Vec<u8>>>,
    /// The display the screenshot shows, 0 being the primary.
    display: Mutex<usize>,
    // A sequence owns this helper until its last checked step.
    controls: tokio::sync::Mutex<ControlState>,
}

#[derive(Default)]
struct ControlState {
    snapshot: Option<(String, super::controls::Snapshot)>,
    /// The latest snapshot of the desktop and which element each of its numbers stands for.
    desktop: Option<(DesktopSnapshot, Vec<usize>)>,
    #[cfg(windows)]
    test: Option<Arc<super::app_test::AppTest>>,
}

impl ComputerUse {
    /// `text_screenshots`: for a model that does not read images (the textOnlyModels setting) the
    /// screenshot comes back as a text description of the screen instead of a PNG.
    pub fn new(driver: Arc<dyn Driver>, text_screenshots: bool) -> Self {
        Self {
            driver,
            text_screenshots,
            describe: Arc::new(SystemDescribe),
            android: None,
            last_input: Mutex::new(None),
            before: Mutex::new(None),
            display: Mutex::new(0),
            controls: Default::default(),
        }
    }

    pub fn with_describe(mut self, describe: Arc<dyn DescribeImages>) -> Self {
        self.describe = describe;
        self
    }

    /// Adds the Android tools ([`super::android`]); `None` leaves them out.
    pub fn with_android(mut self, android: Option<super::android::Android>) -> Self {
        self.android = android;
        self
    }

    /// The displays, the one the screenshot shows, and the size of its screenshot.
    async fn view(&self) -> Result<View, String> {
        let mut displays = self.driver.displays().await?;
        if displays.is_empty() {
            let screen = self.driver.screen_size().await?;
            displays.push(Rect::new(0, 0, screen.width, screen.height));
        }
        let display =
            (*self.display.lock().unwrap_or_else(|e| e.into_inner())).min(displays.len() - 1);
        let shot = fit_inside(displays[display].size(), MAX_WIDTH, MAX_HEIGHT);
        Ok(View {
            displays,
            display,
            shot,
        })
    }

    /// Screenshot pixels to screen coordinates, against the display the screenshot shows.
    async fn to_screen(&self, x: f64, y: f64) -> Result<(i64, i64), String> {
        let view = self.view().await?;
        let (screen, shot) = (view.area(), view.shot);
        let sx = js_round(x * screen.width as f64 / shot.width as f64) as i64;
        let sy = js_round(y * screen.height as f64 / shot.height as f64) as i64;
        if sx < 0 || sy < 0 || sx >= screen.width || sy >= screen.height {
            return Err(format!(
                "({}, {}) is outside the {}x{} screenshot",
                js_num(x),
                js_num(y),
                shot.width,
                shot.height
            ));
        }
        Ok((screen.x + sx, screen.y + sy))
    }

    async fn to_shot(&self, x: i64, y: i64) -> Result<(i64, i64), String> {
        let view = self.view().await?;
        let (screen, shot) = (view.area(), view.shot);
        Ok((
            js_round((x - screen.x) as f64 * shot.width as f64 / screen.width as f64) as i64,
            js_round((y - screen.y) as f64 * shot.height as f64 / screen.height as f64) as i64,
        ))
    }

    async fn move_if_given(&self, args: &Args, aim: Option<(i64, i64)>) -> Result<(), String> {
        if let Some((sx, sy)) = aim {
            self.driver.move_mouse(sx, sy).await?;
        } else if let Some((x, y)) = optional_point(args)? {
            let (sx, sy) = self.to_screen(x, y).await?;
            self.driver.move_mouse(sx, sy).await?;
        }
        Ok(())
    }

    async fn click(
        &self,
        args: &Args,
        button: MouseButton,
        count: u32,
        aim: Option<(i64, i64)>,
    ) -> Result<Vec<Value>, String> {
        let modifiers = match args.get("modifiers").and_then(Value::as_str) {
            Some(m) if !m.is_empty() => parse_key_combo(m),
            _ => Vec::new(),
        };
        let unknown: Vec<&str> = modifiers
            .iter()
            .filter(|m| !is_modifier(m))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            return Err(format!("Not a modifier key: {}", unknown.join(", ")));
        }
        self.move_if_given(args, aim).await?;
        self.driver.click(button, count, &modifiers).await?;
        Ok(text("Clicked."))
    }

    /// Waits until the user has left the mouse and keyboard alone for [`QUIET`]; refuses after
    /// [`QUIET_WAIT`].
    async fn wait_for_quiet(&self) -> Result<(), String> {
        let started = tokio::time::Instant::now();
        while let Some(age) = self.driver.user_input_age().filter(|age| *age < QUIET) {
            if started.elapsed() >= QUIET_WAIT {
                return Err(USER_ACTIVE.to_string());
            }
            tokio::time::sleep((QUIET - age).max(Duration::from_millis(50))).await;
        }
        Ok(())
    }

    /// What a label of the latest snapshot stands for: its name for the answers, its window and the
    /// element.
    fn labelled(
        state: &ControlState,
        label: usize,
    ) -> Result<(String, DesktopWindow, Element), String> {
        let Some((snapshot, labels)) = &state.desktop else {
            return Err("There is no snapshot to take a number from: call snapshot first.".into());
        };
        let Some(&at) = labels.get(label - 1) else {
            return Err(if labels.is_empty() {
                format!("[{label}] is not in the latest snapshot, which numbered nothing. Take a snapshot again.")
            } else {
                format!(
                    "[{label}] is not in the latest snapshot, which numbers 1 to {}. Take a snapshot again.",
                    labels.len()
                )
            });
        };
        let element = snapshot.elements[at].clone();
        let window = snapshot.windows[element.window].clone();
        Ok((label_name(label, &element), window, element))
    }

    /// press_control, set_control_text and scroll_control: a control acted on through accessibility.
    async fn background(
        &self,
        state: &ControlState,
        name: &str,
        args: &Args,
    ) -> Result<Vec<Value>, String> {
        let action = super::background::action(name, args)?;
        let label =
            label_arg(args, "label")?.ok_or("label must be a [number] from the latest snapshot")?;
        let (what, window, element) = Self::labelled(state, label)?;
        let done = self
            .driver
            .background(&window, &element, &action)
            .await
            .map_err(|reason| format!("{what}: {reason}"))?;
        Ok(text(super::background::report(&what, &done)))
    }

    /// The window_menu tool.
    async fn window_menu(&self, args: &Args) -> Result<Vec<Value>, String> {
        let (title, pid) = desktop::window_arg(args)?;
        if title.is_none() && pid.is_none() {
            return Err("window must be a part of a window's title, or a process id".into());
        }
        let path = super::background::menu_path(args)?;
        let query = WindowQuery {
            title,
            pid,
            max_elements: 0,
            budget_ms: 0,
        };
        let (window, answer) = self.driver.window_menu(&query, &path).await?;
        Ok(text(super::background::menu_text(&window, &answer)))
    }

    /// The screen point of a label, found again in its window.
    async fn aim(
        &self,
        state: &ControlState,
        args: &Args,
        key: &str,
        coordinates: (&str, &str),
    ) -> Result<Option<((i64, i64), (DesktopWindow, Element))>, String> {
        let Some(label) = label_arg(args, key)? else {
            return Ok(None);
        };
        if args.contains_key(coordinates.0) || args.contains_key(coordinates.1) {
            return Err(format!(
                "Give {key} or {} and {}, not both.",
                coordinates.0, coordinates.1
            ));
        }
        let (what, window, element) = Self::labelled(state, label)?;
        let point = match self.driver.locate(&window, &element).await {
            Err(reason) => {
                return Err(format!(
                    "{what} cannot be used: {reason}. Take a snapshot again."
                ))
            }
            Ok(Some(found)) => {
                if let Some(over) = found.covered_by {
                    return Err(format!(
                        "{what} is under the window {over:?} now. Bring its window to the front with switch_window, or take a snapshot again."
                    ));
                }
                found.rect.center()
            }
            Ok(None) => element.rect.center(),
        };
        Ok(Some((point, (window, element))))
    }

    /// Lists the desktop for the snapshot tool and keeps its numbers.
    async fn snapshot(
        &self,
        current: &mut ControlState,
        args: &Args,
    ) -> Result<Vec<Value>, String> {
        current.desktop = None;
        let picture = flag(args, "screenshot")?;
        if picture && self.text_screenshots {
            return Err("This model reads no images, so snapshot gives no screenshot: leave out screenshot.".into());
        }
        let query = desktop::desktop_query(args)?;
        let snapshot = self.driver.desktop(&query).await?;
        let view = self.view().await?;
        let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        let described = desktop::describe(&snapshot, &id, &view);
        if let Some(controls) = control_snapshot(&snapshot, &described.labels) {
            current.snapshot = Some((id, controls));
        }
        let mut content = text(described.text);
        let locked = self.driver.screen_locked();
        if locked {
            content.push(json!({ "type": "text", "text": SNAPSHOT_LOCKED }));
        }
        if picture {
            // A named window is pictured alone, as it draws itself, so it shows where other
            // windows cover it; the display is the fallback, which a locked screen does not have.
            let named = query
                .names_a_window()
                .then(|| {
                    snapshot.windows.iter().position(|w| {
                        matches!(w.status, WindowStatus::Read | WindowStatus::Partial)
                    })
                })
                .flatten();
            let mut alone = None;
            if let Some(index) = named {
                let window = &snapshot.windows[index];
                match self
                    .driver
                    .window_picture(window, MAX_WIDTH, MAX_HEIGHT)
                    .await
                {
                    Ok(shot) => alone = Some((index, shot)),
                    Err(reason) => content.push(json!({ "type": "text", "text": if locked {
                        format!("Could not picture {} alone ({reason}).", desktop::window_name(window))
                    } else {
                        format!(
                            "Could not picture {} alone ({reason}), so the screenshot shows the display.",
                            desktop::window_name(window)
                        )
                    } })),
                }
            }
            let pictured = match alone {
                Some((index, shot)) => {
                    let size = super::driver::ScreenSize {
                        width: shot.width,
                        height: shot.height,
                    };
                    content.push(json!({ "type": "text", "text": format!(
                        "The screenshot shows {} alone, {}x{}, as it draws itself even where other windows cover it. Its pixels are not screenshot pixels: act on it with the numbers.",
                        desktop::window_name(&snapshot.windows[index]),
                        shot.width,
                        shot.height
                    ) }));
                    let boxes = desktop::window_boxes(&snapshot, &described.labels, index, size);
                    Some((shot, boxes))
                }
                // The answer says so already (SNAPSHOT_LOCKED).
                None if locked => None,
                None => {
                    let shot = self
                        .driver
                        .picture(view.area(), MAX_WIDTH, MAX_HEIGHT, snapshot.secrets())
                        .await?;
                    let boxes = desktop::label_boxes(&snapshot, &described.labels, &view);
                    Some((shot, boxes))
                }
            };
            if let Some((shot, boxes)) = pictured {
                let (data, mime) = match desktop::annotate_shot(&shot.data, &boxes) {
                    Ok(drawn) => (drawn, JPEG),
                    Err(_) => {
                        content.push(json!({ "type": "text", "text": "The numbers could not be drawn on this screenshot." }));
                        (shot.data, shot.mime)
                    }
                };
                content.insert(
                    0,
                    json!({ "type": "image", "data": data, "mimeType": mime }),
                );
            }
        }
        current.desktop = Some((snapshot, described.labels));
        Ok(content)
    }

    /// The wait_for tool.
    async fn wait_for(&self, args: &Args) -> Result<Vec<Value>, String> {
        let until = args
            .get("until")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(
            until,
            "text_appears" | "text_disappears" | "window_in_front"
        ) {
            return Err("until must be text_appears, text_disappears or window_in_front".into());
        }
        let wanted = match args.get("text").and_then(Value::as_str) {
            Some(wanted) if !wanted.trim().is_empty() => wanted.trim().to_string(),
            _ => return Err("text must be the text to wait for".into()),
        };
        let timeout = match args.get("timeout") {
            None | Some(Value::Null) => 10.0,
            Some(value) => num(Some(value), "timeout")?.clamp(0.5, 60.0),
        };
        let (title, pid) = desktop::window_arg(args)?;
        let named = title.is_some() || pid.is_some();
        let query = desktop::DesktopQuery {
            title,
            pid,
            handle: None,
            foreground_only: !named,
            max_elements: 1000,
            budget_ms: 3000,
        };
        let what = match until {
            "text_appears" => format!("{wanted:?} is on the screen"),
            "text_disappears" => format!("{wanted:?} is gone from the screen"),
            _ => format!("a window whose title has {wanted:?} is in front"),
        };
        let started = tokio::time::Instant::now();
        let deadline = Duration::from_secs_f64(timeout);
        let mut problem: Option<String> = None;
        loop {
            let holds = if until == "window_in_front" {
                let (front, _) = self.driver.foreground().await?;
                front.to_lowercase().contains(&wanted.to_lowercase())
            } else {
                let present = match self.driver.desktop(&query).await {
                    Ok(snapshot) => {
                        problem = None;
                        snapshot.mentions(&wanted)
                    }
                    // A window that is named and is not there (yet) holds no text.
                    Err(error) => {
                        if !named {
                            problem = Some(error);
                        }
                        false
                    }
                };
                present == (until == "text_appears")
            };
            let waited = started.elapsed();
            if holds {
                return Ok(text(format!(
                    "Now {what} (after {}s).",
                    js_num((waited.as_secs_f64() * 10.0).round() / 10.0)
                )));
            }
            if waited >= deadline {
                let mut answer = format!(
                    "Timed out after {}s: it is not true that {what}. Take a snapshot or a screenshot to see the screen.",
                    js_num(timeout)
                );
                if let Some(problem) = problem {
                    answer.push_str(&format!(" The screen could not be read: {problem}"));
                }
                return Ok(text(answer));
            }
            tokio::time::sleep(WAIT_FOR_EVERY.min(deadline - waited)).await;
        }
    }

    /// The switch_window tool.
    async fn switch_window(&self, args: &Args) -> Result<Vec<Value>, String> {
        let (title, pid) = desktop::window_arg(args)?;
        if title.is_none() && pid.is_none() {
            return Err("window must be a part of a window's title, or a process id".into());
        }
        let has = |key: &str| args.get(key).is_some_and(|v| !v.is_null());
        let mut placement = Placement::default();
        if has("x") || has("y") {
            placement.position = Some(
                self.to_screen(num(args.get("x"), "x")?, num(args.get("y"), "y")?)
                    .await?,
            );
        }
        if has("width") || has("height") {
            let (width, height) = (
                num(args.get("width"), "width")?,
                num(args.get("height"), "height")?,
            );
            if width < 50.0 || height < 50.0 {
                return Err("width and height must be at least 50".into());
            }
            let view = self.view().await?;
            let (area, shot) = (view.area(), view.shot);
            placement.size = Some((
                js_round(width * area.width as f64 / shot.width as f64) as i64,
                js_round(height * area.height as f64 / shot.height as f64) as i64,
            ));
        }
        let query = WindowQuery {
            title,
            pid,
            max_elements: 0,
            budget_ms: 0,
        };
        let front = self.driver.switch_window(&query, placement).await?;
        Ok(text(format!("{front:?} is in front.")))
    }

    /// Waits until the screen has stopped changing after the latest input, or, without thumbnails,
    /// waits out the rest of [`SCREEN_SETTLES`].
    async fn screen_settled(&self) {
        let input = *self.last_input.lock().unwrap_or_else(|e| e.into_inner());
        let before = self.before.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(before) = before {
            if input.is_none_or(|input| input.elapsed() >= MAY_STILL_CHANGE) {
                return;
            }
            if let Ok(view) = self.view().await {
                if changes::settled(self.driver.as_ref(), view.area(), Some(&before))
                    .await
                    .is_some()
                {
                    return;
                }
            }
        }
        if let Some(rest) = input.and_then(|input| SCREEN_SETTLES.checked_sub(input.elapsed())) {
            tokio::time::sleep(rest).await;
        }
    }

    /// Runs one tool; `Err` is the message the model reads.
    pub async fn run(&self, name: &str, args: &Args) -> Result<Vec<Value>, String> {
        self.dispatch(name, args, false).await
    }

    async fn dispatch(
        &self,
        name: &str,
        args: &Args,
        show_frame: bool,
    ) -> Result<Vec<Value>, String> {
        let mut current = self.controls.lock().await;
        #[cfg(windows)]
        let show_frame = {
            if matches!(name, "prepare_app_test" | "finish_app_test") {
                if !args.is_empty() {
                    return Err(format!("{name} takes no arguments"));
                }
                current.snapshot = None;
                if name == "finish_app_test" {
                    if let Some(test) = &current.test {
                        let test = test.clone();
                        tokio::task::spawn_blocking(move || test.stop())
                            .await
                            .map_err(|e| e.to_string())??;
                    }
                    current.test = None;
                    return Ok(text("App test finished."));
                }
                if current.test.is_none() {
                    current.test = Some(super::app_test::AppTest::create()?);
                }
                return Ok(text(
                    current.test.as_ref().unwrap().instructions()?.to_string(),
                ));
            }
            if current.test.is_some() && !super::app_test::allows(name) {
                return Err("Only test window controls are available during an app test. Use list_controls and run_control_sequence.".into());
            }
            show_frame && current.test.is_none()
        };
        // An Android device is not the desktop, so it shows no frame around the screens.
        let show_frame = show_frame && !super::android::owns(name);
        if show_frame {
            self.driver.show_agent_in_control();
        }
        let result = self.run_step(&mut current, name, args).await;
        if show_frame {
            self.driver.show_agent_in_control();
        }
        result
    }

    async fn run_step(
        &self,
        current: &mut ControlState,
        name: &str,
        args: &Args,
    ) -> Result<Vec<Value>, String> {
        // Refused at once: on a locked screen these would fail only after their waits, with the
        // system's words for some other error.
        if (INPUT_TOOLS.contains(&name) || SCREEN_TOOLS.contains(&name))
            && self.driver.screen_locked()
        {
            return Err(SCREEN_LOCKED.to_string());
        }
        if matches!(
            name,
            "screenshot" | "window_layout" | "list_controls" | "snapshot" | "wait_for"
        ) {
            self.screen_settled().await;
        }
        if INPUT_TOOLS.contains(&name) {
            self.wait_for_quiet().await?;
        }
        if INPUT_TOOLS.contains(&name) {
            if let Ok(view) = self.view().await {
                let before = self.driver.thumbnail(view.area()).await.ok();
                *self.before.lock().unwrap_or_else(|e| e.into_inner()) = before;
            }
        }
        let mut aim = Aim::default();
        if desktop::LABELLED.contains(&name) || name == "left_click_drag" {
            if let Some((point, field)) = self.aim(current, args, "label", ("x", "y")).await? {
                aim.point = Some(point);
                aim.field = Some(field);
            }
            if name == "left_click_drag" {
                aim.start = self
                    .aim(current, args, "start_label", ("start_x", "start_y"))
                    .await?
                    .map(|(point, _)| point);
            }
        }
        let result = match name {
            "snapshot" => self.snapshot(current, args).await,
            "list_controls" => {
                current.snapshot = None;
                let snapshot = self.list_controls(current, args).await?;
                let id = uuid::Uuid::new_v4().simple().to_string();
                let view = snapshot.describe(&id);
                current.snapshot = Some((id, snapshot));
                Ok(text(view))
            }
            "run_control_sequence" => {
                let sequence = super::controls::Sequence::parse(args)?;
                let (_, snapshot) = current
                    .snapshot
                    .as_ref()
                    .filter(|(id, _)| *id == sequence.snapshot)
                    .ok_or("Stale control snapshot. Call list_controls again.")?;
                sequence.run(self.driver.as_ref(), snapshot).await.map(text)
            }
            name if super::background::CONTROL_TOOLS.contains(&name) => {
                self.background(current, name, args).await
            }
            "window_menu" => self.window_menu(args).await,
            "run_steps" => Box::pin(self.run_steps(current, args)).await,
            "draw_on_screen" if self.driver.draws_marks() => {
                self.draw_on_screen(current, args).await
            }
            _ => self.act(name, args, aim).await,
        };
        // A look right after these waits for what they did to show.
        if matches!(
            name,
            "press_control"
                | "set_control_text"
                | "scroll_control"
                | "window_menu"
                | "run_control_sequence"
                | "mouse_move"
                | "left_click"
                | "right_click"
                | "middle_click"
                | "double_click"
                | "triple_click"
                | "left_click_drag"
                | "scroll"
                | "type"
                | "key"
                | "open_app"
                | "switch_window"
        ) {
            *self.last_input.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
        result
    }

    /// The run_steps tool. A step that fails ends it, and the look still comes, so the model sees
    /// where it stands.
    ///
    /// The built-in agent sends the first steps of a list one by one while the model still writes the
    /// rest of it (`native/early_steps.rs`), and then what is left. `ran` is its own, not in the
    /// schema: how many steps of the list came before this call. The numbers go on from there, and
    /// with no step left the call is only the look.
    async fn run_steps(
        &self,
        current: &mut ControlState,
        args: &Args,
    ) -> Result<Vec<Value>, String> {
        let ran = args
            .get("ran")
            .and_then(Value::as_u64)
            .map_or(0, |ran| usize::try_from(ran).unwrap_or(usize::MAX));
        let steps = args
            .get("steps")
            .and_then(Value::as_array)
            .filter(|steps| (1..=MAX_STEPS).contains(&steps.len().saturating_add(ran)))
            .ok_or_else(|| format!("steps must be a list of 1 to {MAX_STEPS} steps"))?;
        let then = match args.get("then").and_then(Value::as_str) {
            None => "screenshot",
            Some(then @ ("screenshot" | "snapshot" | "nothing")) => then,
            Some(_) => return Err("then must be screenshot, snapshot or nothing".into()),
        };
        // Every step is known before the first one runs.
        let mut checked = Vec::with_capacity(steps.len());
        for (at, step) in steps.iter().enumerate() {
            let mut own = step
                .as_object()
                .cloned()
                .ok_or_else(|| format!("step {} must be an object", ran + at + 1))?;
            let tool = own
                .remove("tool")
                .and_then(|tool| tool.as_str().map(str::to_owned))
                .filter(|tool| STEP_TOOLS.contains(&tool.as_str()))
                .ok_or_else(|| {
                    format!(
                        "step {}: tool must be one of {}",
                        ran + at + 1,
                        STEP_TOOLS.join(", ")
                    )
                })?;
            checked.push((tool, own));
        }
        // The step before these was a call of its own, and it may still be showing.
        if ran > 0 && !checked.is_empty() {
            self.screen_settled().await;
        }
        let mut lines = Vec::new();
        for (at, (tool, own)) in checked.iter().enumerate() {
            let last = at + 1 == checked.len();
            let number = ran + at + 1;
            match self.run_step(current, tool, own).await {
                Ok(said) => {
                    let said = said
                        .iter()
                        .filter_map(|part| part["text"].as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    lines.push(format!("{number}. {tool}: {said}"));
                }
                Err(reason) => {
                    lines.push(format!("{number}. {tool} failed: {reason}"));
                    if !last {
                        lines.push(format!(
                            "The {} steps after it were not run.",
                            checked.len() - at - 1
                        ));
                    }
                    break;
                }
            }
            // The next click or key goes to what this one opened.
            if !last && INPUT_TOOLS.contains(&tool.as_str()) {
                self.screen_settled().await;
            }
        }
        let mut content = Vec::new();
        if then != "nothing" {
            match self.run_step(current, then, &Args::new()).await {
                Ok(look) => content = look,
                Err(reason) => lines.push(format!("The screen could not be shown: {reason}")),
            }
        }
        content.push(json!({ "type": "text", "text": lines.join("\n") }));
        Ok(content)
    }

    /// The draw_on_screen tool.
    async fn draw_on_screen(
        &self,
        state: &ControlState,
        args: &Args,
    ) -> Result<Vec<Value>, String> {
        let view = self.view().await?;
        let marks = marks::read(
            args.get("marks").unwrap_or(&Value::Null),
            "label",
            &view,
            &|label| match label {
                0 => Err("label must be a [number] from the latest snapshot".into()),
                label => Self::labelled(state, label).map(|(_, _, element)| element.rect),
            },
        )?;
        if flag(args, "clear")? {
            self.driver.clear_marks();
        }
        self.driver.show_marks(marks);
        Ok(text("Drawn."))
    }

    async fn list_controls(
        &self,
        _state: &ControlState,
        args: &Args,
    ) -> Result<super::controls::Snapshot, String> {
        #[cfg(windows)]
        if let Some(test) = &_state.test {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Selection {
                window: Option<String>,
            }
            let selection: Selection =
                serde_json::from_value(Value::Object(args.clone())).map_err(|e| e.to_string())?;
            return tokio::time::timeout(
                Duration::from_secs(5),
                test.on_desktop(move |test| {
                    super::win_tree::list_test_controls(test, selection.window.as_deref())
                }),
            )
            .await
            .map_err(|_| "The test window did not answer in time".to_string())?;
        }
        if !args.is_empty() {
            return Err("A window can only be selected during an app test.".into());
        }
        self.driver.list_controls().await
    }

    async fn act(&self, name: &str, args: &Args, aim: Aim) -> Result<Vec<Value>, String> {
        match name {
            "list_tab_controls" | "fill_tab_control" | "click_tab_control" if cfg!(windows) => {
                crate::browser_tab::call(name, args).await.map(text)
            }
            "screenshot" => {
                if let Some(display) = label_arg(args, "display").map_err(|_| {
                    "display must be a display's number, 1 being the primary".to_string()
                })? {
                    let count = self.driver.displays().await?.len().max(1);
                    if display > count {
                        return Err(format!(
                            "There is no display {display}: this computer has {count}."
                        ));
                    }
                    *self.display.lock().unwrap_or_else(|e| e.into_inner()) = display - 1;
                }
                let view = self.view().await?;
                let which = if view.displays.len() > 1 {
                    format!(
                        " It shows display {} of {}; pass display to capture another.",
                        view.display + 1,
                        view.displays.len()
                    )
                } else {
                    String::new()
                };
                if self.text_screenshots {
                    // UI text in a screen scaled down to 1280 px is too small to read, so the
                    // description comes from a full-size capture, with its positions scaled to the
                    // screenshot pixels the other tools take.
                    let shot = view.shot;
                    let sharp = self
                        .driver
                        .screenshot_area(view.area(), TEXT_MAX_WIDTH, TEXT_MAX_HEIGHT)
                        .await?;
                    let image = ImageAttachment {
                        file_name: "screenshot.png".to_string(),
                        mime_type: "image/png".to_string(),
                        base64: sharp.data,
                    };
                    let options = SummaryOptions {
                        scale: Some(shot.width as f64 / sharp.width as f64),
                    };
                    let summary = self
                        .describe
                        .describe(&[image], &options)
                        .await?
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    return Ok(text(format!(
                        "{summary}\nScreenshot {}x{}. The positions above are in these pixels, which the other tools take too.{which}",
                        shot.width, shot.height
                    )));
                }
                let shot = self
                    .driver
                    .picture(view.area(), MAX_WIDTH, MAX_HEIGHT, Vec::new())
                    .await?;
                Ok(vec![
                    json!({ "type": "image", "data": shot.data, "mimeType": shot.mime }),
                    json!({ "type": "text", "text": format!("Screenshot {}x{}. Use these pixel coordinates for the other tools.{which}", shot.width, shot.height) }),
                ])
            }
            "zoom" => {
                let (x, y) = self
                    .to_screen(num(args.get("x"), "x")?, num(args.get("y"), "y")?)
                    .await?;
                let (width, height) = (
                    num(args.get("width"), "width")?,
                    num(args.get("height"), "height")?,
                );
                let view = self.view().await?;
                let (area, shot) = (view.area(), view.shot);
                let part = Rect::new(
                    x,
                    y,
                    js_round(width * area.width as f64 / shot.width as f64) as i64,
                    js_round(height * area.height as f64 / shot.height as f64) as i64,
                )
                .intersect(&area)
                .filter(|part| part.width >= 8 && part.height >= 8)
                .ok_or("width and height must be at least a few pixels")?;
                if self.text_screenshots {
                    return Err(
                        "This model reads no images. Use snapshot or window_layout for small text."
                            .into(),
                    );
                }
                let shot = self
                    .driver
                    .picture(part, MAX_WIDTH, MAX_HEIGHT, Vec::new())
                    .await?;
                Ok(vec![
                    json!({ "type": "image", "data": shot.data, "mimeType": shot.mime }),
                    json!({ "type": "text", "text": "That part of the screen alone. Its pixels are not screenshot pixels." }),
                ])
            }
            "clear_drawings" if self.driver.draws_marks() => {
                self.driver.clear_marks();
                Ok(text("Cleared."))
            }
            "copy_screenshot" if self.driver.draws_marks() => {
                let view = self.view().await?;
                self.driver.copy_picture(view.area()).await?;
                Ok(text("The picture is on the clipboard."))
            }
            "record_screen" if self.driver.draws_marks() => {
                let seconds = match args.get("seconds") {
                    None | Some(Value::Null) => 10.0,
                    Some(value) => num(Some(value), "seconds")?.clamp(1.0, 60.0),
                };
                let file = ai_bridge_core::voice_control::recording_file()?;
                let view = self.view().await?;
                self.driver.record(view.area(), seconds, &file).await?;
                Ok(text(format!(
                    "Recorded {}s to {}.",
                    js_num(seconds),
                    file.display()
                )))
            }
            "cursor_position" => {
                let (x, y) = self.driver.cursor_position().await?;
                let (x, y) = self.to_shot(x, y).await?;
                Ok(text(json!({ "x": x, "y": y }).to_string()))
            }
            "mouse_move" => {
                let (x, y) = match aim.point {
                    Some(point) => point,
                    None => {
                        self.to_screen(num(args.get("x"), "x")?, num(args.get("y"), "y")?)
                            .await?
                    }
                };
                self.driver.move_mouse(x, y).await?;
                Ok(text("Moved."))
            }
            "left_click" => self.click(args, MouseButton::Left, 1, aim.point).await,
            "right_click" => self.click(args, MouseButton::Right, 1, aim.point).await,
            "middle_click" => self.click(args, MouseButton::Middle, 1, aim.point).await,
            "double_click" => self.click(args, MouseButton::Left, 2, aim.point).await,
            "triple_click" => self.click(args, MouseButton::Left, 3, aim.point).await,
            "left_click_drag" => {
                let from = match aim.start {
                    Some(point) => point,
                    None => {
                        self.to_screen(
                            num(args.get("start_x"), "start_x")?,
                            num(args.get("start_y"), "start_y")?,
                        )
                        .await?
                    }
                };
                let to = match aim.point {
                    Some(point) => point,
                    None => {
                        self.to_screen(num(args.get("x"), "x")?, num(args.get("y"), "y")?)
                            .await?
                    }
                };
                self.driver.move_mouse(from.0, from.1).await?;
                self.driver.mouse_button(MouseButton::Left, true).await?;
                let moved = async {
                    self.driver
                        .move_mouse(
                            js_round((from.0 + to.0) as f64 / 2.0) as i64,
                            js_round((from.1 + to.1) as f64 / 2.0) as i64,
                        )
                        .await?;
                    self.driver.move_mouse(to.0, to.1).await
                }
                .await;
                // The button is always released, even when a move failed.
                let released = self.driver.mouse_button(MouseButton::Left, false).await;
                moved?;
                released?;
                Ok(text("Dragged."))
            }
            "scroll" => {
                let amount = args.get("amount").and_then(Value::as_f64).unwrap_or(3.0);
                let amount = (js_round(amount) as i64).clamp(1, 20);
                self.move_if_given(args, aim.point).await?;
                let direction = args
                    .get("direction")
                    .and_then(Value::as_str)
                    .unwrap_or("undefined");
                let dy = match direction {
                    "down" => amount,
                    "up" => -amount,
                    _ => 0,
                };
                let dx = match direction {
                    "right" => amount,
                    "left" => -amount,
                    _ => 0,
                };
                if dx == 0 && dy == 0 {
                    return Err("direction must be up, down, left or right".to_string());
                }
                self.driver.scroll(dx, dy).await?;
                Ok(text("Scrolled."))
            }
            "type" => {
                let Some(typed) = args.get("text").and_then(Value::as_str) else {
                    return Err("text must be a string".to_string());
                };
                if utf16_len(typed) > MAX_TEXT {
                    return Err(format!("text is limited to {MAX_TEXT} characters per call"));
                }
                let (clear, enter) = (flag(args, "clear")?, flag(args, "press_enter")?);
                if let Some((x, y)) = aim.point {
                    self.driver.move_mouse(x, y).await?;
                    self.driver.click(MouseButton::Left, 1, &[]).await?;
                }
                if clear {
                    self.driver.press_keys(&parse_key_combo("ctrl+a")).await?;
                    self.driver
                        .press_keys(&parse_key_combo("backspace"))
                        .await?;
                }
                if !typed.is_empty() {
                    self.driver.type_text(typed).await?;
                }
                if enter {
                    self.driver.press_keys(&parse_key_combo("enter")).await?;
                }
                let read_back = match &aim.field {
                    Some((window, element)) if !element.password && !enter => {
                        self.driver.read_value(window, element).await.ok().flatten()
                    }
                    _ => None,
                };
                Ok(text(match read_back {
                    Some(value) => {
                        let value: String = value.chars().take(300).collect();
                        format!("Typed. The field now reads {value:?}.")
                    }
                    None => "Typed.".to_string(),
                }))
            }
            "key" => {
                let keys = match args.get("keys").and_then(Value::as_str) {
                    Some(keys) if !keys.trim().is_empty() => keys,
                    _ => {
                        return Err(
                            "keys must be a key name such as \"enter\" or \"ctrl+c\"".to_string()
                        )
                    }
                };
                self.driver.press_keys(&parse_key_combo(keys)).await?;
                Ok(text("Pressed."))
            }
            "window_layout" => {
                if !self.driver.has_window_tree() {
                    return Ok(text(unsupported_message(platform_name())));
                }
                let query = window_query(args)?;
                let mut raw = self.driver.window_tree(&query).await?;
                let view = self.view().await?;
                let area = view.area();
                // In the pixels of the display the screenshot shows.
                if (area.x, area.y) != (0, 0) {
                    shift_rects(&mut raw, -area.x as f64, -area.y as f64);
                }
                let tree = parse_window_tree(&raw)?;
                let context = LayoutContext {
                    query,
                    screen: area.size(),
                    shot: view.shot,
                };
                Ok(text(format_window_layout(&tree, &context)))
            }
            "wait_for" => self.wait_for(args).await,
            "open_app" => {
                let name = match args.get("name").and_then(Value::as_str) {
                    Some(name) if !name.trim().is_empty() => name.trim(),
                    _ => return Err("name must be the app's name in the Start menu".into()),
                };
                self.driver.open_app(name).await.map(text)
            }
            "switch_window" => self.switch_window(args).await,
            "wait" => {
                let seconds = num(args.get("seconds"), "seconds")?.clamp(0.1, 30.0);
                tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
                Ok(text(format!("Waited {}s.", js_num(seconds))))
            }
            name if super::android::owns(name) => match &self.android {
                Some(android) => {
                    let look = super::android::Look {
                        text_screenshots: self.text_screenshots,
                        describe: self.describe.as_ref(),
                    };
                    android.call(name, args, look).await
                }
                None => Err(super::android::NO_ADB.to_string()),
            },
            other => Err(format!("Unknown tool: {other}")),
        }
    }

    pub fn close(&self) {
        self.driver.close();
    }
}

#[async_trait]
impl ToolServer for ComputerUse {
    fn name(&self) -> &str {
        COMPUTER_USE_SERVER_NAME
    }

    fn tools(&self) -> Vec<Value> {
        let mut listed = tools();
        if self.driver.has_window_tree() {
            listed.extend(desktop::tools(self.text_screenshots));
            listed.extend(super::background::tools());
            desktop::augment(&mut listed);
            listed.extend(super::controls::tools());
        }
        if self.driver.draws_marks() {
            listed.extend(screen_tools());
        }
        if self.android.is_some() {
            listed.extend(super::android::tools(self.text_screenshots));
        }
        if cfg!(windows) {
            listed.extend(crate::browser_tab::tools());
            for (name, description) in [
                ("prepare_app_test", "Prepare a private Windows desktop and empty profiles for testing while the user works. Follow the returned launcher instructions to isolate the app's data and instance. If isolation is unsupported, stop. Use only test window controls."),
                ("finish_app_test", "Close the test processes, remove their temporary profiles and release the separate Windows desktop. Call after success or failure."),
            ] {
                listed.push(json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":{},"additionalProperties":false}}));
            }
        }
        if self.text_screenshots {
            for tool in &mut listed {
                if tool["name"] == "screenshot" {
                    tool["description"] = Value::String(SCREENSHOT_AS_TEXT.to_string());
                }
            }
        }
        listed
    }

    async fn call(&self, name: &str, arguments: Map<String, Value>) -> Result<Vec<Value>, String> {
        self.dispatch(name, &arguments, true).await
    }
}

#[cfg(test)]
pub(crate) mod fake {
    //! A driver that records what the OS would have been asked to do, on a 1920x1200 screen. Nothing
    //! here touches the real mouse, keyboard or screen.

    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;
    use crate::computer_use::desktop::{DesktopQuery, DesktopSnapshot};
    use crate::computer_use::driver::{DriverResult, Located, ScreenSize, Screenshot};

    pub struct FakeDriver {
        pub log: Mutex<Vec<String>>,
        pub tree: Option<Value>,
        pub queries: Mutex<Vec<WindowQuery>>,
        pub in_control: Mutex<usize>,
        /// What snapshot reads, one after another; the last one stays. None: no reader.
        pub desktops: Mutex<VecDeque<DesktopSnapshot>>,
        pub located: Mutex<Option<DriverResult<Option<Located>>>>,
        pub value: Mutex<Option<String>>,
        /// Empty: the primary screen alone.
        pub displays: Mutex<Vec<Rect>>,
        /// What user_input_age answers, one after another; then None.
        pub input_ages: Mutex<VecDeque<Duration>>,
        /// The titles of the window in front, one after another; the last one stays.
        pub fronts: Mutex<VecDeque<String>>,
        /// Screenshots are real PNGs of their size rather than the text "PNG".
        pub real_png: Mutex<bool>,
        /// What background answers; None: Invoked.
        pub done: Mutex<Option<DriverResult<crate::computer_use::background::Done>>>,
        /// What window_picture answers when it is not a picture of the window.
        pub picture_error: Mutex<Option<String>>,
        /// What screen_locked answers.
        pub locked: Mutex<bool>,
    }

    pub const SCREEN: ScreenSize = ScreenSize {
        width: 1920,
        height: 1200,
    };

    impl FakeDriver {
        fn make(tree: Option<Value>) -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(Vec::new()),
                tree,
                queries: Mutex::new(Vec::new()),
                in_control: Mutex::new(0),
                desktops: Mutex::new(VecDeque::new()),
                located: Mutex::new(None),
                value: Mutex::new(None),
                displays: Mutex::new(Vec::new()),
                input_ages: Mutex::new(VecDeque::new()),
                fronts: Mutex::new(VecDeque::new()),
                real_png: Mutex::new(false),
                done: Mutex::new(None),
                picture_error: Mutex::new(None),
                locked: Mutex::new(false),
            })
        }

        pub fn new() -> Arc<Self> {
            Self::make(None)
        }

        pub fn with_tree(tree: Value) -> Arc<Self> {
            Self::make(Some(tree))
        }

        /// A driver with a desktop reader that reads `snapshots` one after another.
        pub fn with_desktop(snapshots: Vec<DesktopSnapshot>) -> Arc<Self> {
            let driver = Self::make(Some(json!({})));
            driver.desktops.lock().unwrap().extend(snapshots);
            driver
        }

        fn next<T: Clone>(queue: &Mutex<VecDeque<T>>) -> Option<T> {
            let mut queue = queue.lock().unwrap();
            if queue.len() > 1 {
                queue.pop_front()
            } else {
                queue.front().cloned()
            }
        }

        fn picture(&self, size: ScreenSize) -> String {
            if !*self.real_png.lock().unwrap() {
                return "PNG".to_string();
            }
            use base64::Engine;
            let mut png = Vec::new();
            image::RgbImage::from_pixel(
                size.width as u32,
                size.height as u32,
                image::Rgb([255, 255, 255]),
            )
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
            base64::engine::general_purpose::STANDARD.encode(png)
        }

        pub fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }

        fn push(&self, line: String) {
            self.log.lock().unwrap().push(line);
        }
    }

    #[async_trait]
    impl Driver for FakeDriver {
        async fn screen_size(&self) -> DriverResult<ScreenSize> {
            Ok(SCREEN)
        }
        fn show_agent_in_control(&self) {
            *self.in_control.lock().unwrap() += 1;
        }
        fn show_pointer(&self, at: Option<(i64, i64)>) {
            if let Some((x, y)) = at {
                self.push(format!("pointer {x},{y}"));
            }
        }
        fn has_window_tree(&self) -> bool {
            self.tree.is_some()
        }
        async fn list_controls(&self) -> DriverResult<crate::computer_use::controls::Snapshot> {
            use crate::computer_use::controls::{Snapshot, Target, Window};
            Ok(Snapshot {
                window: Window {
                    #[cfg(windows)]
                    test: None,
                    handle: 1,
                    pid: 42,
                    title: "Fixture".into(),
                },
                targets: (1..=2)
                    .map(|id| Target {
                        runtime_id: vec![id],
                        name: "Item".into(),
                        automation_id: id.to_string(),
                        role: 1,
                        kind: "Edit".into(),
                        enabled: true,
                    })
                    .collect(),
                partial: false,
            })
        }
        async fn control_step(
            &self,
            _: &crate::computer_use::controls::Window,
            target: &crate::computer_use::controls::Target,
            _: &crate::computer_use::controls::Action,
        ) -> DriverResult<()> {
            self.push(format!("target {}", target.automation_id));
            if target.automation_id == "2" {
                Err("Foreground window changed".into())
            } else {
                Ok(())
            }
        }
        async fn window_tree(&self, query: &WindowQuery) -> DriverResult<Value> {
            self.queries.lock().unwrap().push(query.clone());
            Ok(self.tree.clone().unwrap_or(Value::Null))
        }
        async fn screenshot(&self, max_width: i64, max_height: i64) -> DriverResult<Screenshot> {
            let size = fit_inside(SCREEN, max_width, max_height);
            Ok(Screenshot {
                data: self.picture(size),
                width: size.width,
                height: size.height,
                mime: crate::computer_use::driver::PNG,
            })
        }
        async fn displays(&self) -> DriverResult<Vec<Rect>> {
            let displays = self.displays.lock().unwrap().clone();
            Ok(if displays.is_empty() {
                vec![Rect::new(0, 0, SCREEN.width, SCREEN.height)]
            } else {
                displays
            })
        }
        async fn screenshot_area(
            &self,
            area: Rect,
            max_width: i64,
            max_height: i64,
        ) -> DriverResult<Screenshot> {
            if area == Rect::new(0, 0, SCREEN.width, SCREEN.height) {
                return self.screenshot(max_width, max_height).await;
            }
            self.push(format!(
                "capture {},{} {}x{}",
                area.x, area.y, area.width, area.height
            ));
            let size = fit_inside(area.size(), max_width, max_height);
            Ok(Screenshot {
                data: self.picture(size),
                width: size.width,
                height: size.height,
                mime: crate::computer_use::driver::PNG,
            })
        }
        async fn desktop(&self, query: &DesktopQuery) -> DriverResult<DesktopSnapshot> {
            self.push(format!(
                "desktop {:?} {:?} {} {}",
                query.title, query.pid, query.foreground_only, query.max_elements
            ));
            Self::next(&self.desktops)
                .ok_or_else(|| crate::computer_use::driver::NO_DESKTOP_READER.to_string())
        }
        async fn locate(
            &self,
            _window: &crate::computer_use::desktop::DesktopWindow,
            element: &crate::computer_use::desktop::Element,
        ) -> DriverResult<Option<Located>> {
            self.push(format!("locate {:?}", element.runtime_id));
            self.located.lock().unwrap().clone().unwrap_or(Ok(None))
        }
        async fn read_value(
            &self,
            _window: &crate::computer_use::desktop::DesktopWindow,
            _element: &crate::computer_use::desktop::Element,
        ) -> DriverResult<Option<String>> {
            Ok(self.value.lock().unwrap().clone())
        }
        async fn read_words(
            &self,
            window: &crate::computer_use::desktop::DesktopWindow,
            _most: usize,
        ) -> DriverResult<(String, bool)> {
            self.push(format!("words {}", window.title));
            Ok((
                self.value.lock().unwrap().clone().unwrap_or_default(),
                false,
            ))
        }
        async fn picture(
            &self,
            area: Rect,
            max_width: i64,
            max_height: i64,
            covered: Vec<Rect>,
        ) -> DriverResult<Screenshot> {
            for r in covered {
                self.push(format!("cover {},{} {}x{}", r.x, r.y, r.width, r.height));
            }
            self.screenshot_area(area, max_width, max_height).await
        }
        async fn window_picture(
            &self,
            window: &crate::computer_use::desktop::DesktopWindow,
            max_width: i64,
            max_height: i64,
        ) -> DriverResult<Screenshot> {
            self.push(format!("picture {:?}", window.title));
            if let Some(error) = self.picture_error.lock().unwrap().clone() {
                return Err(error);
            }
            let size = fit_inside(window.rect.size(), max_width, max_height);
            Ok(Screenshot {
                data: self.picture(size),
                width: size.width,
                height: size.height,
                mime: crate::computer_use::driver::PNG,
            })
        }
        async fn background(
            &self,
            _window: &crate::computer_use::desktop::DesktopWindow,
            element: &crate::computer_use::desktop::Element,
            action: &crate::computer_use::background::Background,
        ) -> DriverResult<crate::computer_use::background::Done> {
            self.push(format!("background {:?} {action:?}", element.runtime_id));
            self.done
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(Ok(crate::computer_use::background::Done::Invoked))
        }
        async fn window_menu(
            &self,
            query: &WindowQuery,
            path: &[String],
        ) -> DriverResult<(String, crate::computer_use::background::MenuAnswer)> {
            use crate::computer_use::background::{MenuAnswer, MenuItem};
            self.push(format!("menu {:?} {:?} {path:?}", query.title, query.pid));
            let title = "Untitled - Notepad".to_string();
            Ok(match path {
                [] => (
                    title,
                    MenuAnswer::Listed {
                        path: Vec::new(),
                        items: vec![MenuItem::from_text("&File", true, false, true)],
                    },
                ),
                _ => (
                    title,
                    MenuAnswer::Chose {
                        path: path.to_vec(),
                    },
                ),
            })
        }
        async fn foreground(&self) -> DriverResult<(String, u32)> {
            Ok((Self::next(&self.fronts).unwrap_or_default(), 7))
        }
        async fn open_app(&self, name: &str) -> DriverResult<String> {
            self.push(format!("open {name}"));
            Ok(format!("Opened {name:?}."))
        }
        async fn switch_window(
            &self,
            query: &WindowQuery,
            placement: Placement,
        ) -> DriverResult<String> {
            self.push(format!(
                "switch {:?} {:?} {:?} {:?}",
                query.title, query.pid, placement.position, placement.size
            ));
            Ok(query.title.clone().unwrap_or_default())
        }
        fn user_input_age(&self) -> Option<Duration> {
            self.input_ages.lock().unwrap().pop_front()
        }
        fn screen_locked(&self) -> bool {
            *self.locked.lock().unwrap()
        }
        async fn cursor_position(&self) -> DriverResult<(i64, i64)> {
            Ok((960, 600))
        }
        async fn move_mouse(&self, x: i64, y: i64) -> DriverResult<()> {
            self.push(format!("move {x},{y}"));
            Ok(())
        }
        async fn click(
            &self,
            button: MouseButton,
            count: u32,
            modifiers: &[String],
        ) -> DriverResult<()> {
            let name = match button {
                MouseButton::Left => "left",
                MouseButton::Right => "right",
                MouseButton::Middle => "middle",
            };
            let mods = if modifiers.is_empty() {
                String::new()
            } else {
                format!(" +{}", modifiers.join("+"))
            };
            self.push(format!("click {name} x{count}{mods}"));
            Ok(())
        }
        async fn mouse_button(&self, button: MouseButton, down: bool) -> DriverResult<()> {
            let name = if button == MouseButton::Left {
                "left"
            } else {
                "other"
            };
            self.push(format!("{name} {}", if down { "down" } else { "up" }));
            Ok(())
        }
        async fn scroll(&self, dx: i64, dy: i64) -> DriverResult<()> {
            self.push(format!("scroll {dx},{dy}"));
            Ok(())
        }
        async fn type_text(&self, text: &str) -> DriverResult<()> {
            self.push(format!("type {text}"));
            Ok(())
        }
        async fn press_keys(&self, keys: &[String]) -> DriverResult<()> {
            self.push(format!("keys {}", keys.join("+")));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::fake::FakeDriver;
    use super::*;

    fn args(value: Value) -> Args {
        value.as_object().cloned().unwrap_or_default()
    }

    fn first_text(content: &[Value]) -> String {
        content[0]["text"].as_str().unwrap_or_default().to_string()
    }

    struct Described {
        seen: Mutex<Vec<(String, Option<f64>)>>,
    }

    #[async_trait]
    impl DescribeImages for Described {
        async fn describe(
            &self,
            images: &[ImageAttachment],
            options: &SummaryOptions,
        ) -> Result<Vec<String>, String> {
            let mut seen = self.seen.lock().unwrap();
            Ok(images
                .iter()
                .map(|image| {
                    seen.push((image.base64.clone(), options.scale));
                    "<image-summary>screen</image-summary>".to_string()
                })
                .collect())
        }
    }

    #[tokio::test]
    async fn a_look_at_the_screen_waits_only_right_after_input() {
        let settled =
            |cu: &'static ComputerUse| tokio::time::timeout(Duration::ZERO, cu.screen_settled());
        let cu: &'static ComputerUse =
            Box::leak(Box::new(ComputerUse::new(FakeDriver::new(), false)));
        assert!(settled(cu).await.is_ok(), "nothing happened yet");
        cu.run("screenshot", &Args::new()).await.unwrap();
        cu.run("cursor_position", &Args::new()).await.unwrap();
        assert!(settled(cu).await.is_ok(), "a look is not input");
        cu.run("left_click", &Args::new()).await.unwrap();
        assert!(settled(cu).await.is_err(), "right after a click");
        let started = Instant::now();
        cu.run("screenshot", &Args::new()).await.unwrap();
        assert!(started.elapsed() >= SCREEN_SETTLES - Duration::from_millis(50));
        assert!(settled(cu).await.is_ok(), "the wait is over");
    }

    #[tokio::test]
    async fn every_step_shows_that_the_agent_has_the_computer() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        assert_eq!(
            *driver.in_control.lock().unwrap(),
            0,
            "connecting is no step"
        );
        cu.call("cursor_position", Map::new()).await.unwrap();
        assert_eq!(*driver.in_control.lock().unwrap(), 2, "before and after");
    }

    /// An adb that sees no device.
    struct NoDevice;

    #[async_trait]
    impl crate::computer_use::android::Adb for NoDevice {
        async fn run(&self, args: &[String]) -> Result<Vec<u8>, String> {
            assert_eq!(args, ["devices", "-l"]);
            Ok(b"List of devices attached\n\n".to_vec())
        }
    }

    #[tokio::test]
    async fn the_android_tools_come_with_adb_and_leave_the_desktop_alone() {
        let driver = FakeDriver::new();
        let android = crate::computer_use::android::Android::new(Arc::new(NoDevice));
        let cu = ComputerUse::new(driver.clone(), false).with_android(Some(android));
        let names: Vec<String> = cu
            .tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert!(names.contains(&"android_layout".to_string()), "{names:?}");
        assert!(names.contains(&"screenshot".to_string()), "{names:?}");
        let refused = cu.call("android_layout", Map::new()).await.unwrap_err();
        assert!(refused.starts_with("No Android device"), "{refused}");
        assert_eq!(*driver.in_control.lock().unwrap(), 0, "no frame");
        // Without adb they are not offered, and a call anyway says what is missing.
        let without = ComputerUse::new(FakeDriver::new(), false);
        assert!(!without
            .tools()
            .iter()
            .any(|t| t["name"].as_str().unwrap().starts_with("android_")));
        assert_eq!(
            without
                .run("android_layout", &Args::new())
                .await
                .unwrap_err(),
            crate::computer_use::android::NO_ADB
        );
    }

    #[tokio::test]
    async fn describes_the_screenshot_in_text_for_a_model_that_does_not_read_images() {
        let described = Arc::new(Described {
            seen: Mutex::new(Vec::new()),
        });
        let cu = ComputerUse::new(FakeDriver::new(), true).with_describe(described.clone());
        let shot = cu.run("screenshot", &Args::new()).await.unwrap();
        // Read from the full 1920-wide screen, its positions scaled to the 1280-wide screenshot.
        assert_eq!(
            *described.seen.lock().unwrap(),
            [("PNG".to_string(), Some(1280.0 / 1920.0))]
        );
        assert_eq!(shot.len(), 1);
        assert_eq!(shot[0]["type"], "text");
        let body = first_text(&shot);
        assert!(
            body.starts_with("<image-summary>screen</image-summary>\nScreenshot 1280x800."),
            "{body}"
        );
    }

    #[tokio::test]
    async fn the_text_mode_changes_only_the_screenshot_tool_description() {
        let plain = ComputerUse::new(FakeDriver::new(), false).tools();
        let text = ComputerUse::new(FakeDriver::new(), true).tools();
        assert_eq!(plain.len(), text.len());
        for (a, b) in plain.iter().zip(&text) {
            if a["name"] == "screenshot" {
                assert!(b["description"].as_str().unwrap().starts_with(
                    "Capture the primary screen, scaled to fit 1280x800, and describe it in text"
                ));
                assert_ne!(a["description"], b["description"]);
            } else {
                assert_eq!(a, b);
            }
        }
    }

    #[tokio::test]
    async fn scales_screenshot_coordinates_to_the_screen_and_back() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        let shot = cu.run("screenshot", &Args::new()).await.unwrap();
        assert_eq!(
            shot[0],
            json!({ "type": "image", "data": "PNG", "mimeType": "image/png" })
        );
        assert!(shot[1]["text"].as_str().unwrap().contains("1280x800"));
        cu.run("left_click", &args(json!({ "x": 640, "y": 400 })))
            .await
            .unwrap();
        assert_eq!(driver.log(), ["move 960,600", "click left x1"]);
        assert_eq!(
            first_text(&cu.run("cursor_position", &Args::new()).await.unwrap()),
            "{\"x\":640,\"y\":400}"
        );
    }

    #[tokio::test]
    async fn refuses_points_outside_the_screenshot() {
        let cu = ComputerUse::new(FakeDriver::new(), false);
        let err = cu
            .run("mouse_move", &args(json!({ "x": 1280, "y": 10 })))
            .await
            .unwrap_err();
        assert_eq!(err, "(1280, 10) is outside the 1280x800 screenshot");
        assert!(cu
            .run("mouse_move", &args(json!({ "x": -1, "y": 10 })))
            .await
            .unwrap_err()
            .contains("outside"));
        assert_eq!(
            cu.run("mouse_move", &args(json!({ "x": "1" })))
                .await
                .unwrap_err(),
            "x must be a number"
        );
        assert_eq!(
            cu.run("left_click", &args(json!({ "x": 5 })))
                .await
                .unwrap_err(),
            "y must be a number"
        );
    }

    #[tokio::test]
    async fn drags_with_the_button_held_and_always_releases_it() {
        let driver = FakeDriver::new();
        ComputerUse::new(driver.clone(), false)
            .run(
                "left_click_drag",
                &args(json!({ "start_x": 0, "start_y": 0, "x": 100, "y": 100 })),
            )
            .await
            .unwrap();
        assert_eq!(
            driver.log(),
            [
                "move 0,0",
                "left down",
                "move 75,75",
                "move 150,150",
                "left up"
            ]
        );
    }

    #[tokio::test]
    async fn validates_modifiers_scroll_direction_and_text_length() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        cu.run("double_click", &args(json!({ "modifiers": "Ctrl+Shift" })))
            .await
            .unwrap();
        assert_eq!(driver.log().last().unwrap(), "click left x2 +ctrl+shift");
        let err = cu
            .run("left_click", &args(json!({ "modifiers": "ctrl+a" })))
            .await
            .unwrap_err();
        assert_eq!(err, "Not a modifier key: a");
        cu.run("scroll", &args(json!({ "direction": "up", "amount": 50 })))
            .await
            .unwrap();
        assert_eq!(driver.log().last().unwrap(), "scroll 0,-20");
        cu.run("scroll", &args(json!({ "direction": "right" })))
            .await
            .unwrap();
        assert_eq!(driver.log().last().unwrap(), "scroll 3,0");
        assert_eq!(
            cu.run("scroll", &args(json!({ "direction": "sideways" })))
                .await
                .unwrap_err(),
            "direction must be up, down, left or right"
        );
        assert_eq!(
            cu.run("scroll", &Args::new()).await.unwrap_err(),
            "direction must be up, down, left or right"
        );
        let long = "x".repeat(5001);
        assert_eq!(
            cu.run("type", &args(json!({ "text": long })))
                .await
                .unwrap_err(),
            "text is limited to 5000 characters per call"
        );
        assert_eq!(
            cu.run("type", &args(json!({ "text": 3 })))
                .await
                .unwrap_err(),
            "text must be a string"
        );
        cu.run("type", &args(json!({ "text": "hi\nthere" })))
            .await
            .unwrap();
        assert_eq!(driver.log().last().unwrap(), "type hi\nthere");
        cu.run("key", &args(json!({ "keys": "cmd+Return" })))
            .await
            .unwrap();
        assert_eq!(driver.log().last().unwrap(), "keys meta+enter");
        assert!(cu
            .run("key", &args(json!({ "keys": "  " })))
            .await
            .unwrap_err()
            .starts_with("keys must be a key name"));
    }

    #[tokio::test]
    async fn run_steps_runs_in_order_and_looks_once() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        let steps = json!([
            {"tool":"left_click","x":100,"y":100},
            {"tool":"type","text":"hello"},
            {"tool":"key","keys":"enter"},
        ]);
        let seen = cu
            .run("run_steps", &args(json!({"steps":steps})))
            .await
            .unwrap();
        assert_eq!(seen[0]["type"], "image");
        assert!(seen.last().unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("3. key: Pressed."));
        let log = driver.log().join("|");
        let at = |what: &str| log.find(what).unwrap_or_else(|| panic!("{what} in {log}"));
        assert!(at("move 150,150") < at("type hello") && at("type hello") < at("keys enter"));
    }

    #[tokio::test]
    async fn a_list_sent_in_parts_reads_like_one_and_ends_with_one_look() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        let first = cu
            .run(
                "run_steps",
                &args(json!({"then":"nothing","steps":[{"tool":"type","text":"one"}]})),
            )
            .await
            .unwrap();
        assert!(first_text(&first).starts_with("1. type: "));
        let second = cu
            .run(
                "run_steps",
                &args(json!({"ran":1,"then":"nothing","steps":[{"tool":"scroll","direction":"sideways"}]})),
            )
            .await
            .unwrap();
        assert!(first_text(&second).starts_with("2. scroll failed: "));
        // Nothing left to do: only the look.
        let look = cu
            .run("run_steps", &args(json!({"ran":2,"steps":[]})))
            .await
            .unwrap();
        assert_eq!(look[0]["type"], "image");
        assert_eq!(look.last().unwrap()["text"], "");
        // The parts together are no longer than one list may be.
        assert!(cu
            .run(
                "run_steps",
                &args(json!({"ran":20,"steps":[{"tool":"type","text":"over"}]})),
            )
            .await
            .is_err());
        assert!(!driver.log().join("|").contains("over"));
    }

    #[tokio::test]
    async fn run_steps_stops_at_a_failed_step_and_checks_them_all_first() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        let seen = cu
            .run(
                "run_steps",
                &args(json!({"then":"nothing","steps":[
                    {"tool":"scroll","direction":"sideways"},
                    {"tool":"type","text":"never"},
                ]})),
            )
            .await
            .unwrap();
        let said = first_text(&seen);
        assert!(said.contains("1. scroll failed") && said.contains("were not run"));
        for steps in [
            json!([]),
            json!([{"tool":"type","text":"x"},{"tool":"run_steps","steps":[]}]),
            json!(["type"]),
        ] {
            assert!(cu
                .run("run_steps", &args(json!({"steps":steps})))
                .await
                .is_err());
        }
        assert!(!driver.log().join("|").contains("type"));
    }

    #[tokio::test]
    async fn zoom_captures_its_own_part_of_the_screen() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        cu.run(
            "zoom",
            &args(json!({"x":100,"y":100,"width":200,"height":100})),
        )
        .await
        .unwrap();
        assert!(driver.log().join("|").contains("capture 150,150 300x150"));
        assert!(cu
            .run("zoom", &args(json!({"x":100,"y":100,"width":1,"height":1})))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn waits_between_a_tenth_of_a_second_and_thirty() {
        tokio::time::pause();
        let cu = ComputerUse::new(FakeDriver::new(), false);
        assert_eq!(
            first_text(
                &cu.run("wait", &args(json!({ "seconds": 0 })))
                    .await
                    .unwrap()
            ),
            "Waited 0.1s."
        );
        assert_eq!(
            first_text(
                &cu.run("wait", &args(json!({ "seconds": 500 })))
                    .await
                    .unwrap()
            ),
            "Waited 30s."
        );
        assert_eq!(
            first_text(
                &cu.run("wait", &args(json!({ "seconds": 2.5 })))
                    .await
                    .unwrap()
            ),
            "Waited 2.5s."
        );
        assert_eq!(
            cu.run("wait", &Args::new()).await.unwrap_err(),
            "seconds must be a number"
        );
    }

    #[tokio::test]
    async fn lists_every_tool_it_can_run() {
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        let names: Vec<String> = cu
            .tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        let mut expected = vec![
            "screenshot",
            "cursor_position",
            "mouse_move",
            "left_click",
            "right_click",
            "middle_click",
            "double_click",
            "triple_click",
            "left_click_drag",
            "scroll",
            "type",
            "key",
            "window_layout",
            "wait",
            "run_steps",
            "zoom",
        ];
        if cfg!(windows) {
            expected.extend([
                "draw_on_screen",
                "clear_drawings",
                "copy_screenshot",
                "record_screen",
                "list_tab_controls",
                "fill_tab_control",
                "click_tab_control",
                "prepare_app_test",
                "finish_app_test",
            ]);
        }
        assert_eq!(names, expected);
        for name in ["screenshot", "cursor_position"] {
            cu.run(name, &Args::new()).await.unwrap();
        }
        assert_eq!(
            cu.run("nope", &Args::new()).await.unwrap_err(),
            "Unknown tool: nope"
        );
        assert_eq!(cu.name(), "ai-bridge-computer-use");
    }

    #[tokio::test]
    async fn every_tool_has_an_object_schema_and_its_required_fields_exist() {
        for tool in tools() {
            let schema = &tool["inputSchema"];
            assert_eq!(schema["type"], "object", "{tool}");
            for required in schema["required"].as_array().into_iter().flatten() {
                assert!(
                    schema["properties"]
                        .get(required.as_str().unwrap())
                        .is_some(),
                    "{tool}"
                );
            }
        }
    }

    #[test]
    fn window_query_checks_its_arguments() {
        assert_eq!(
            window_query(&args(json!({ "window": " 123 " })))
                .unwrap()
                .pid,
            Some(123)
        );
        assert_eq!(
            window_query(&args(json!({ "window": "Calc 2" })))
                .unwrap()
                .title
                .as_deref(),
            Some("Calc 2")
        );
        assert_eq!(
            window_query(&args(json!({ "window": 4242 }))).unwrap().pid,
            Some(4242)
        );
        assert_eq!(
            window_query(&args(json!({ "window": "" }))).unwrap().title,
            None
        );
        assert!(window_query(&args(json!({ "max_elements": 5 })))
            .unwrap_err()
            .contains("20 to 1000"));
        assert!(window_query(&args(json!({ "max_elements": 5000 })))
            .unwrap_err()
            .contains("20 to 1000"));
        assert!(window_query(&args(json!({ "window": "   " })))
            .unwrap_err()
            .contains("title"));
        assert!(window_query(&args(json!({ "window": { "a": 1 } })))
            .unwrap_err()
            .contains("title"));
    }

    #[tokio::test]
    async fn control_sequences_validate_all_steps_and_stop_at_changed_targets() {
        let driver = FakeDriver::with_tree(dialog_tree());
        let tools = ComputerUse::new(driver.clone(), false);
        let observe = || async {
            let result = tools.run("list_controls", &Args::new()).await.unwrap();
            serde_json::from_str::<Value>(&first_text(&result)).unwrap()["snapshot"].clone()
        };
        let stale = observe().await;
        let id = observe().await;
        let invoke = json!({"action":"invoke","target":1});
        for request in [
            json!({"snapshot":stale,"steps":[invoke]}),
            json!({"snapshot":id,"steps":[invoke,{"action":"invoke","target":3}]}),
            json!({"snapshot":id,"steps":[invoke,{"action":"set_value","target":1}]}),
            json!({"snapshot":id,"steps":[invoke,{"action":"invoke","target":1,"value":"unexpected"}]}),
            json!({"snapshot":id,"steps":vec![invoke.clone();9]}),
        ] {
            assert!(tools
                .run("run_control_sequence", &args(request))
                .await
                .is_err());
        }
        assert!(driver.log().is_empty());
        let request = json!({"snapshot":id,"steps":[invoke,{"action":"invoke","target":2},invoke]});
        let error = tools
            .run("run_control_sequence", &args(request))
            .await
            .unwrap_err();
        assert!(error.contains("1 earlier steps completed"), "{error}");
        assert_eq!(driver.log(), ["target 1", "target 2"]);
        let request = json!({"snapshot":id,"steps":[invoke,invoke]});
        let result = tools
            .run("run_control_sequence", &args(request))
            .await
            .unwrap();
        let result: Value = serde_json::from_str(&first_text(&result)).unwrap();
        assert_eq!(result["completed"], 2);
        assert_eq!(result["stepMs"].as_array().unwrap().len(), 2);
    }

    fn dialog_tree() -> Value {
        json!({
            "dpi": 96,
            "window": {"title": "Settings", "pid": 42, "process": "MyApp", "frameworkId": "WinForm", "boundingRectangle": [300, 150, 480, 300]},
            "source": "uia",
            "elements": [
                {"parent": -1, "controlType": "Window", "name": "Settings", "frameworkId": "WinForm", "boundingRectangle": [300, 150, 480, 300]},
                {"parent": 0, "controlType": "Button", "name": "OK", "automationId": "okButton", "frameworkId": "WinForm", "boundingRectangle": [500, 400, 80, 28]},
                {"parent": 0, "controlType": "Button", "name": "Cancel", "automationId": "cancelButton", "frameworkId": "WinForm", "boundingRectangle": [590, 404, 80, 28]},
            ],
        })
    }

    #[tokio::test]
    async fn window_layout_passes_a_title_or_a_process_id_and_describes_the_window_in_screenshot_pixels(
    ) {
        let driver = FakeDriver::with_tree(dialog_tree());
        let cu = ComputerUse::new(driver.clone(), false);
        let result = cu
            .run(
                "window_layout",
                &args(json!({ "window": "Sett", "max_elements": 50 })),
            )
            .await
            .unwrap();
        assert!(
            first_text(&result).contains("w3 Button \"Cancel\" #cancelButton sits 4 px lower"),
            "{}",
            first_text(&result)
        );
        cu.run("window_layout", &args(json!({ "window": 4242 })))
            .await
            .unwrap();
        cu.run("window_layout", &Args::new()).await.unwrap();
        let queries = driver.queries.lock().unwrap().clone();
        let q = |title: Option<&str>, pid: Option<u64>, max| WindowQuery {
            title: title.map(String::from),
            pid,
            max_elements: max,
            budget_ms: 8000,
        };
        assert_eq!(
            queries,
            [
                q(Some("Sett"), None, 50),
                q(None, Some(4242), 200),
                q(None, None, 200)
            ]
        );
    }

    #[tokio::test]
    async fn window_layout_says_so_on_a_platform_with_no_reader_yet() {
        let cu = ComputerUse::new(FakeDriver::new(), false);
        let body = first_text(&cu.run("window_layout", &Args::new()).await.unwrap());
        assert!(
            body.starts_with("window_layout is not supported on "),
            "{body}"
        );
        assert!(body.contains(" yet"), "{body}");
    }

    #[tokio::test]
    async fn window_layout_reports_a_reader_that_returned_nothing_usable() {
        let driver = FakeDriver::with_tree(json!("nope"));
        let err = ComputerUse::new(driver, false)
            .run("window_layout", &Args::new())
            .await
            .unwrap_err();
        assert_eq!(err, "The window reader returned no result.");
    }

    use crate::computer_use::desktop::{DesktopWindow, Element, ElementKind};
    use crate::computer_use::driver::Located;

    /// Notepad in front with a text field and a button, Calculator behind it.
    fn notepad() -> DesktopSnapshot {
        let mut front = DesktopWindow::new(
            11,
            "Untitled - Notepad",
            "Notepad",
            Rect::new(0, 0, 960, 600),
        );
        front.foreground = true;
        front.pid = 7;
        let behind = DesktopWindow::new(
            12,
            "Calculator",
            "CalculatorApp",
            Rect::new(1000, 0, 600, 900),
        );
        let mut field = Element::new(
            0,
            ElementKind::Control,
            "Edit",
            "Text editor",
            Rect::new(0, 60, 960, 500),
        );
        field.runtime_id = vec![1];
        field.role_id = 50004;
        field.automation_id = "1".into();
        let mut save = Element::new(
            0,
            ElementKind::Control,
            "Button",
            "Save",
            Rect::new(100, 20, 60, 30),
        );
        save.runtime_id = vec![2];
        save.automation_id = "2".into();
        let mut seven = Element::new(
            1,
            ElementKind::Control,
            "Button",
            "Seven",
            Rect::new(1030, 600, 90, 60),
        );
        seven.runtime_id = vec![3];
        DesktopSnapshot {
            windows: vec![front, behind],
            elements: vec![field, save, seven],
            full: false,
        }
    }

    #[tokio::test]
    async fn the_snapshot_tools_come_with_a_desktop_reader() {
        let cu = ComputerUse::new(FakeDriver::with_desktop(vec![notepad()]), false);
        let listed = cu.tools();
        let names: Vec<&str> = listed.iter().map(|t| t["name"].as_str().unwrap()).collect();
        let at = names.iter().position(|n| *n == "snapshot").unwrap();
        assert_eq!(
            names[at..at + 10],
            [
                "snapshot",
                "wait_for",
                "open_app",
                "switch_window",
                "press_control",
                "set_control_text",
                "scroll_control",
                "window_menu",
                "list_controls",
                "run_control_sequence"
            ]
        );
        let click = listed.iter().find(|t| t["name"] == "left_click").unwrap();
        assert!(click["inputSchema"]["properties"]["label"].is_object());
        // A model that reads no images is offered no picture with the snapshot.
        let text_only = ComputerUse::new(FakeDriver::with_desktop(vec![notepad()]), true);
        let snapshot = text_only
            .tools()
            .into_iter()
            .find(|t| t["name"] == "snapshot")
            .unwrap();
        assert!(snapshot["inputSchema"]["properties"]
            .get("screenshot")
            .is_none());
        assert!(text_only
            .run("snapshot", &args(json!({ "screenshot": true })))
            .await
            .unwrap_err()
            .contains("reads no images"));
    }

    #[tokio::test]
    async fn a_label_of_the_snapshot_stands_for_coordinates_and_is_found_again_first() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        let cu = ComputerUse::new(driver.clone(), false);
        assert_eq!(
            cu.run("left_click", &args(json!({ "label": 1 })))
                .await
                .unwrap_err(),
            "There is no snapshot to take a number from: call snapshot first."
        );
        let listed = first_text(&cu.run("snapshot", &Args::new()).await.unwrap());
        assert!(
            listed.contains("[1] Edit \"Text editor\" at 320,207"),
            "{listed}"
        );
        assert!(
            listed.contains("[3] Button \"Seven\" at 717,420"),
            "{listed}"
        );
        driver.log.lock().unwrap().clear();
        cu.run("double_click", &args(json!({ "label": 2 })))
            .await
            .unwrap();
        assert_eq!(driver.log(), ["locate [2]", "move 130,35", "click left x2"]);
        // It moved since: the mouse goes where it is now.
        *driver.located.lock().unwrap() = Some(Ok(Some(Located {
            rect: Rect::new(200, 20, 60, 30),
            covered_by: None,
        })));
        driver.log.lock().unwrap().clear();
        cu.run("mouse_move", &args(json!({ "label": 2 })))
            .await
            .unwrap();
        assert_eq!(driver.log(), ["locate [2]", "move 230,35"]);
        // Covered or gone: refused, and nothing moves.
        *driver.located.lock().unwrap() = Some(Ok(Some(Located {
            rect: Rect::new(200, 20, 60, 30),
            covered_by: Some("Mail".into()),
        })));
        driver.log.lock().unwrap().clear();
        let covered = cu
            .run("left_click", &args(json!({ "label": 2 })))
            .await
            .unwrap_err();
        assert_eq!(covered, "[2] Button \"Save\" is under the window \"Mail\" now. Bring its window to the front with switch_window, or take a snapshot again.");
        *driver.located.lock().unwrap() = Some(Err("it is no longer in its window".into()));
        let gone = cu
            .run("scroll", &args(json!({ "label": 1, "direction": "down" })))
            .await
            .unwrap_err();
        assert_eq!(gone, "[1] Edit \"Text editor\" cannot be used: it is no longer in its window. Take a snapshot again.");
        assert_eq!(driver.log(), ["locate [2]", "locate [1]"]);
        assert!(cu
            .run("left_click", &args(json!({ "label": 9 })))
            .await
            .unwrap_err()
            .contains("numbers 1 to 3"));
        assert_eq!(
            cu.run("left_click", &args(json!({ "label": 1, "x": 3, "y": 4 })))
                .await
                .unwrap_err(),
            "Give label or x and y, not both."
        );
        assert!(cu
            .run("left_click", &args(json!({ "label": 0 })))
            .await
            .unwrap_err()
            .starts_with("label must be"));
    }

    #[tokio::test]
    async fn a_drag_takes_two_labels_and_run_control_sequence_takes_the_snapshot() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        let cu = ComputerUse::new(driver.clone(), false);
        let listed = first_text(&cu.run("snapshot", &Args::new()).await.unwrap());
        let id = listed
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim_end_matches(',')
            .to_string();
        driver.log.lock().unwrap().clear();
        cu.run(
            "left_click_drag",
            &args(json!({ "start_label": 2, "label": 3 })),
        )
        .await
        .unwrap();
        assert_eq!(
            driver.log(),
            [
                "locate [3]",
                "locate [2]",
                "move 130,35",
                "left down",
                "move 603,333",
                "move 1075,630",
                "left up"
            ]
        );
        // The numbers of the window in front are run_control_sequence's targets.
        driver.log.lock().unwrap().clear();
        let request = json!({ "snapshot": id, "steps": [{ "action": "invoke", "target": 1 }] });
        cu.run("run_control_sequence", &args(request))
            .await
            .unwrap();
        assert_eq!(driver.log(), ["target 1"]);
        let request = json!({ "snapshot": id, "steps": [{ "action": "invoke", "target": 3 }] });
        assert!(
            cu.run("run_control_sequence", &args(request))
                .await
                .is_err(),
            "a control of a window behind"
        );
    }

    #[tokio::test]
    async fn type_can_click_a_field_empty_it_press_enter_and_read_it_back() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        let cu = ComputerUse::new(driver.clone(), false);
        cu.run("snapshot", &Args::new()).await.unwrap();
        *driver.value.lock().unwrap() = Some("hello".into());
        driver.log.lock().unwrap().clear();
        let typed = cu
            .run(
                "type",
                &args(json!({ "label": 1, "text": "hello", "clear": true })),
            )
            .await
            .unwrap();
        assert_eq!(first_text(&typed), "Typed. The field now reads \"hello\".");
        assert_eq!(
            driver.log(),
            [
                "locate [1]",
                "move 480,310",
                "click left x1",
                "keys ctrl+a",
                "keys backspace",
                "type hello"
            ]
        );
        driver.log.lock().unwrap().clear();
        let sent = cu
            .run("type", &args(json!({ "text": "", "press_enter": true })))
            .await
            .unwrap();
        assert_eq!(first_text(&sent), "Typed.");
        assert_eq!(driver.log(), ["keys enter"]);
        assert_eq!(
            cu.run("type", &args(json!({ "text": "x", "clear": "yes" })))
                .await
                .unwrap_err(),
            "clear must be true or false"
        );
    }

    #[tokio::test]
    async fn the_snapshot_can_come_with_the_numbers_drawn_on_the_screenshot() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        *driver.real_png.lock().unwrap() = true;
        let cu = ComputerUse::new(driver.clone(), false);
        let content = cu
            .run("snapshot", &args(json!({ "screenshot": true })))
            .await
            .unwrap();
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[1]["type"], "text");
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(content[0]["data"].as_str().unwrap())
            .unwrap();
        let picture = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!((picture.width(), picture.height()), (1280, 800));
        // The outline of [2] (Save at 100,20 60x30 on the screen) is drawn at a third less.
        assert_ne!(picture.get_pixel(67, 20).0, [255, 255, 255]);
        assert_eq!(picture.get_pixel(640, 790).0, [255, 255, 255]);
    }

    #[tokio::test]
    async fn a_snapshot_of_one_window_comes_with_a_picture_of_that_window_alone() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        *driver.real_png.lock().unwrap() = true;
        let cu = ComputerUse::new(driver.clone(), false);
        let content = cu
            .run(
                "snapshot",
                &args(json!({ "window": "Notepad", "screenshot": true })),
            )
            .await
            .unwrap();
        assert!(driver
            .log()
            .contains(&"picture \"Untitled - Notepad\"".to_string()));
        assert!(!driver.log().iter().any(|l| l.starts_with("capture")));
        assert_eq!(content[0]["type"], "image");
        let note = content[2]["text"].as_str().unwrap();
        assert!(
            note.contains("\"Untitled - Notepad\" alone, 960x600") && note.contains("numbers"),
            "{note}"
        );
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(content[0]["data"].as_str().unwrap())
            .unwrap();
        let picture = image::load_from_memory(&bytes).unwrap().to_rgb8();
        // The window's own pixels: Save's outline at 100,20, not at the display's scale.
        assert_eq!((picture.width(), picture.height()), (960, 600));
        assert_ne!(picture.get_pixel(100, 20).0, [255, 255, 255]);

        // A window that will not draw itself is shown on the display, and the answer says why.
        *driver.picture_error.lock().unwrap() = Some("it is not responding".into());
        let content = cu
            .run(
                "snapshot",
                &args(json!({ "window": "Notepad", "screenshot": true })),
            )
            .await
            .unwrap();
        assert!(content
            .iter()
            .any(|c| c["text"].as_str().is_some_and(|t| t.starts_with(
                "Could not picture \"Untitled - Notepad\" alone (it is not responding)"
            ))));
        assert_eq!(content[0]["type"], "image");
    }

    #[tokio::test]
    async fn a_locked_screen_refuses_the_mouse_keyboard_and_display_and_keeps_the_controls() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        *driver.real_png.lock().unwrap() = true;
        *driver.locked.lock().unwrap() = true;
        let cu = ComputerUse::new(driver.clone(), false);
        // Refused at once, without the quiet wait (the user may be typing their PIN), and nothing
        // reaches the driver.
        driver
            .input_ages
            .lock()
            .unwrap()
            .extend([Duration::ZERO; 4]);
        for (name, arguments) in [
            ("screenshot", json!({})),
            ("cursor_position", json!({})),
            ("left_click", json!({ "x": 10, "y": 10 })),
            ("type", json!({ "text": "x" })),
            ("key", json!({ "keys": "enter" })),
            ("open_app", json!({ "name": "Calculator" })),
            ("switch_window", json!({ "window": "Calculator" })),
        ] {
            assert_eq!(
                cu.run(name, &args(arguments)).await.unwrap_err(),
                SCREEN_LOCKED,
                "{name}"
            );
        }
        assert_eq!(driver.input_ages.lock().unwrap().len(), 4);
        assert!(driver.log().is_empty(), "{:?}", driver.log());

        // The display is not captured; the snapshot says why, and its controls still work.
        let content = cu
            .run("snapshot", &args(json!({ "screenshot": true })))
            .await
            .unwrap();
        assert!(content.iter().all(|c| c["type"] != "image"), "{content:?}");
        assert!(content.iter().any(|c| c["text"] == SNAPSHOT_LOCKED));
        cu.run("press_control", &args(json!({ "label": 2 })))
            .await
            .unwrap();
        assert!(driver.log().contains(&"background [2] Press".to_string()));

        // A named window is still pictured alone...
        let content = cu
            .run(
                "snapshot",
                &args(json!({ "window": "Notepad", "screenshot": true })),
            )
            .await
            .unwrap();
        assert_eq!(content[0]["type"], "image");
        // ...and one that cannot be is not replaced by the display.
        *driver.picture_error.lock().unwrap() = Some("it is minimized".into());
        let content = cu
            .run(
                "snapshot",
                &args(json!({ "window": "Notepad", "screenshot": true })),
            )
            .await
            .unwrap();
        assert!(content.iter().all(|c| c["type"] != "image"), "{content:?}");
        assert!(content
            .iter()
            .any(|c| c["text"]
                == "Could not picture \"Untitled - Notepad\" alone (it is minimized)."));

        // Unlocked again, the keyboard is back.
        *driver.locked.lock().unwrap() = false;
        driver.input_ages.lock().unwrap().clear();
        cu.run("key", &args(json!({ "keys": "enter" })))
            .await
            .unwrap();
        assert!(driver.log().contains(&"keys enter".to_string()));
    }

    #[tokio::test]
    async fn the_background_tools_act_on_a_label_without_the_mouse_or_the_quiet_wait() {
        use crate::computer_use::background::{Done, TextMode};
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        let cu = ComputerUse::new(driver.clone(), false);
        assert!(cu
            .run("press_control", &args(json!({ "label": 1 })))
            .await
            .unwrap_err()
            .contains("call snapshot first"));
        cu.run("snapshot", &args(json!({}))).await.unwrap();
        // The user is typing: the mouse tools would wait, these do not.
        driver
            .input_ages
            .lock()
            .unwrap()
            .extend([Duration::ZERO; 4]);
        let pressed = cu
            .run("press_control", &args(json!({ "label": 2 })))
            .await
            .unwrap();
        assert_eq!(
            first_text(&pressed),
            "Pressed [2] Button \"Save\", without the mouse."
        );
        *driver.done.lock().unwrap() = Some(Ok(Done::Text {
            before: "draft".into(),
            now: Some("new".into()),
            expected: "new".into(),
            mode: Some(TextMode::Replace),
        }));
        let set = cu
            .run(
                "set_control_text",
                &args(json!({ "label": 1, "text": "new", "mode": "replace" })),
            )
            .await
            .unwrap();
        assert_eq!(
            first_text(&set),
            "Set the text of [1] Edit \"Text editor\"; it reads \"new\" now. It held \"draft\" before."
        );
        *driver.done.lock().unwrap() = Some(Err("it is disabled.".into()));
        assert_eq!(
            cu.run(
                "scroll_control",
                &args(json!({ "label": 3, "direction": "down" }))
            )
            .await
            .unwrap_err(),
            "[3] Button \"Seven\": it is disabled."
        );
        let log = driver.log();
        assert!(log.contains(&"background [2] Press".to_string()), "{log:?}");
        assert!(log.iter().any(|l| l.starts_with("background [1] SetText")));
        assert!(log
            .iter()
            .any(|l| l == "background [3] Scroll { direction: Down, amount: 3 }"));
        // No mouse, no keys, and no check of what covers the control.
        assert!(!log.iter().any(|l| l.starts_with("move")
            || l.starts_with("click")
            || l.starts_with("keys")
            || l.starts_with("locate")));
        assert!(cu
            .run("press_control", &args(json!({ "label": 9 })))
            .await
            .unwrap_err()
            .contains("numbers 1 to 3"));
        assert!(cu
            .run("press_control", &args(json!({})))
            .await
            .unwrap_err()
            .contains("label must be"));
        assert!(cu
            .run("set_control_text", &args(json!({ "label": 1 })))
            .await
            .unwrap_err()
            .contains("text must be"));
    }

    #[tokio::test]
    async fn window_menu_lists_the_menu_bar_or_chooses_a_command() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        let cu = ComputerUse::new(driver.clone(), false);
        let listed = cu
            .run("window_menu", &args(json!({ "window": "Notepad" })))
            .await
            .unwrap();
        assert!(first_text(&listed)
            .starts_with("the menu bar of \"Untitled - Notepad\":\n- File \u{203a}"));
        let chose = cu
            .run(
                "window_menu",
                &args(json!({ "window": 7, "path": ["File", "Save"] })),
            )
            .await
            .unwrap();
        assert!(
            first_text(&chose).starts_with("Chose File \u{203a} Save in \"Untitled - Notepad\"")
        );
        assert_eq!(
            driver.log(),
            [
                "menu Some(\"Notepad\") None []",
                "menu None Some(7) [\"File\", \"Save\"]"
            ]
        );
        assert!(cu
            .run("window_menu", &args(json!({})))
            .await
            .unwrap_err()
            .contains("window must be"));
    }

    #[tokio::test]
    async fn the_screenshot_can_show_another_display_and_the_tools_follow_it() {
        let driver = FakeDriver::new();
        *driver.displays.lock().unwrap() =
            vec![Rect::new(0, 0, 1920, 1200), Rect::new(1920, 0, 2560, 1440)];
        let cu = ComputerUse::new(driver.clone(), false);
        let shot = cu
            .run("screenshot", &args(json!({ "display": 2 })))
            .await
            .unwrap();
        assert_eq!(
            shot[1]["text"],
            "Screenshot 1280x720. Use these pixel coordinates for the other tools. It shows display 2 of 2; pass display to capture another."
        );
        cu.run("left_click", &args(json!({ "x": 640, "y": 360 })))
            .await
            .unwrap();
        assert_eq!(
            first_text(&cu.run("cursor_position", &Args::new()).await.unwrap()),
            "{\"x\":-480,\"y\":300}"
        );
        assert_eq!(
            driver.log(),
            ["capture 1920,0 2560x1440", "move 3200,720", "click left x1"]
        );
        assert_eq!(
            cu.run("screenshot", &args(json!({ "display": 3 })))
                .await
                .unwrap_err(),
            "There is no display 3: this computer has 2."
        );
        let back = cu
            .run("screenshot", &args(json!({ "display": 1 })))
            .await
            .unwrap();
        assert!(back[1]["text"].as_str().unwrap().contains("display 1 of 2"));
        assert_eq!(back[0]["data"], "PNG");
    }

    #[tokio::test]
    async fn wait_for_answers_when_it_holds_or_when_the_time_is_up() {
        tokio::time::pause();
        let mut saved = notepad();
        saved.elements[1].name = "Saved".into();
        let driver = FakeDriver::with_desktop(vec![notepad(), notepad(), saved]);
        let cu = ComputerUse::new(driver.clone(), false);
        let seen = cu
            .run(
                "wait_for",
                &args(json!({ "until": "text_appears", "text": "saved" })),
            )
            .await
            .unwrap();
        assert_eq!(
            first_text(&seen),
            "Now \"saved\" is on the screen (after 0.8s)."
        );
        assert_eq!(driver.log()[0], "desktop None None true 1000");
        let gone = cu
            .run(
                "wait_for",
                &args(json!({ "until": "text_disappears", "text": "Saved", "timeout": 1 })),
            )
            .await
            .unwrap();
        assert!(
            first_text(&gone)
                .starts_with("Timed out after 1s: it is not true that \"Saved\" is gone"),
            "{}",
            first_text(&gone)
        );
        driver
            .fronts
            .lock()
            .unwrap()
            .extend(["AI Bridge".to_string(), "Calculator".to_string()]);
        let front = cu
            .run(
                "wait_for",
                &args(json!({ "until": "window_in_front", "text": "calc", "window": "x" })),
            )
            .await
            .unwrap();
        assert_eq!(
            first_text(&front),
            "Now a window whose title has \"calc\" is in front (after 0.4s)."
        );
        assert!(cu
            .run("wait_for", &args(json!({ "until": "soon", "text": "a" })))
            .await
            .is_err());
        assert!(cu
            .run(
                "wait_for",
                &args(json!({ "until": "text_appears", "text": " " }))
            )
            .await
            .is_err());
    }

    #[tokio::test]
    async fn input_waits_for_the_user_to_leave_the_mouse_and_keyboard_alone() {
        tokio::time::pause();
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        driver
            .input_ages
            .lock()
            .unwrap()
            .extend([Duration::from_millis(100), Duration::from_millis(500)]);
        let started = tokio::time::Instant::now();
        cu.run("key", &args(json!({ "keys": "enter" })))
            .await
            .unwrap();
        assert!(
            started.elapsed() >= Duration::from_millis(800),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(driver.log(), ["keys enter"]);
        // Looking needs no quiet.
        driver
            .input_ages
            .lock()
            .unwrap()
            .extend([Duration::ZERO; 3]);
        cu.run("cursor_position", &Args::new()).await.unwrap();
        assert_eq!(driver.input_ages.lock().unwrap().len(), 3);
        driver.input_ages.lock().unwrap().clear();
        // The user keeps on: refused, and nothing is pressed.
        driver
            .input_ages
            .lock()
            .unwrap()
            .extend([Duration::ZERO; 400]);
        assert_eq!(
            cu.run("type", &args(json!({ "text": "x" })))
                .await
                .unwrap_err(),
            USER_ACTIVE
        );
        assert_eq!(driver.log(), ["keys enter"]);
    }

    #[tokio::test]
    async fn open_app_and_switch_window_take_names_and_screenshot_pixels() {
        let driver = FakeDriver::with_desktop(vec![notepad()]);
        let cu = ComputerUse::new(driver.clone(), false);
        assert_eq!(
            first_text(
                &cu.run("open_app", &args(json!({ "name": " Calculator " })))
                    .await
                    .unwrap()
            ),
            "Opened \"Calculator\"."
        );
        assert!(cu
            .run("open_app", &Args::new())
            .await
            .unwrap_err()
            .starts_with("name must be"));
        let moved = cu
            .run(
                "switch_window",
                &args(json!({ "window": "Note", "x": 10, "y": 20, "width": 640, "height": 400 })),
            )
            .await
            .unwrap();
        assert_eq!(first_text(&moved), "\"Note\" is in front.");
        cu.run("switch_window", &args(json!({ "window": 4242 })))
            .await
            .unwrap();
        assert_eq!(
            driver.log(),
            [
                "open Calculator",
                "switch Some(\"Note\") None Some((15, 30)) Some((960, 600))",
                "switch None Some(4242) None None",
            ]
        );
        assert!(cu
            .run("switch_window", &Args::new())
            .await
            .unwrap_err()
            .starts_with("window must be"));
        assert!(cu
            .run(
                "switch_window",
                &args(json!({ "window": "a", "width": 10, "height": 10 }))
            )
            .await
            .unwrap_err()
            .contains("at least 50"));
    }

    #[test]
    fn a_window_tree_moves_into_the_pixels_of_another_display() {
        let mut tree = json!({ "window": { "boundingRectangle": [2000, 100, 300, 200] }, "elements": [{ "boundingRectangle": [2010.5, 110, 30, 20] }, { "name": "x" }] });
        shift_rects(&mut tree, -1920.0, 0.0);
        assert_eq!(
            tree["window"]["boundingRectangle"],
            json!([80.0, 100.0, 300, 200])
        );
        assert_eq!(
            tree["elements"][0]["boundingRectangle"],
            json!([90.5, 110.0, 30, 20])
        );
    }

    /// The whole path a client takes, down to the fake driver: JSON-RPC lines in, the driver's calls out.
    #[tokio::test]
    async fn a_client_drives_the_fake_driver_through_json_rpc() {
        use crate::mcp::handle_line;
        let driver = FakeDriver::new();
        let cu = ComputerUse::new(driver.clone(), false);
        let call = |id: u32, name: &str, arguments: Value| {
            json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
                .to_string()
        };
        let clicked = handle_line(&cu, &call(1, "left_click", json!({ "x": 640, "y": 400 })))
            .await
            .unwrap();
        assert_eq!(
            clicked["result"],
            json!({ "content": [{ "type": "text", "text": "Clicked." }] })
        );
        // A failure is the tool's answer, flagged, not a JSON-RPC error.
        let refused = handle_line(&cu, &call(2, "mouse_move", json!({ "x": 5000, "y": 1 })))
            .await
            .unwrap();
        assert_eq!(
            refused["result"],
            json!({ "content": [{ "type": "text", "text": "(5000, 1) is outside the 1280x800 screenshot" }], "isError": true })
        );
        let typed = handle_line(&cu, &call(3, "type", json!({ "text": "hello" })))
            .await
            .unwrap();
        assert_eq!(typed["result"]["content"][0]["text"], "Typed.");
        assert_eq!(
            driver.log(),
            ["move 960,600", "click left x1", "type hello"]
        );
    }
}
