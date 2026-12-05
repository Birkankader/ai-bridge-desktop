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

use super::driver::{
    fit_inside, is_modifier, parse_key_combo, Driver, MouseButton, ScreenSize, WindowQuery,
};
use super::window_layout::{
    format_window_layout, parse_window_tree, platform_name, unsupported_message, LayoutContext,
};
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
/// click's result and the model does not have to look again.
const SCREEN_SETTLES: Duration = Duration::from_millis(250);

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
            "description": "Capture the primary screen. Returns a PNG scaled to fit 1280x800; every other tool takes coordinates in this image's pixels.",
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
    // A sequence owns this helper until its last checked step.
    controls: tokio::sync::Mutex<ControlState>,
}

#[derive(Default)]
struct ControlState {
    snapshot: Option<(String, super::controls::Snapshot)>,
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

    /// Screenshot pixels to screen coordinates, against the current screen size.
    async fn to_screen(&self, x: f64, y: f64) -> Result<(i64, i64), String> {
        let screen = self.driver.screen_size().await?;
        let shot = fit_inside(screen, MAX_WIDTH, MAX_HEIGHT);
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
        Ok((sx, sy))
    }

    async fn to_shot(&self, x: i64, y: i64) -> Result<(i64, i64), String> {
        let screen = self.driver.screen_size().await?;
        let shot = fit_inside(screen, MAX_WIDTH, MAX_HEIGHT);
        Ok((
            js_round(x as f64 * shot.width as f64 / screen.width as f64) as i64,
            js_round(y as f64 * shot.height as f64 / screen.height as f64) as i64,
        ))
    }

    async fn move_if_given(&self, args: &Args) -> Result<(), String> {
        if let Some((x, y)) = optional_point(args)? {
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
        self.move_if_given(args).await?;
        self.driver.click(button, count, &modifiers).await?;
        Ok(text("Clicked."))
    }

    /// Waits out the rest of [`SCREEN_SETTLES`] after the latest input, if there is any left.
    async fn screen_settled(&self) {
        let input = *self.last_input.lock().unwrap_or_else(|e| e.into_inner());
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
        if matches!(name, "screenshot" | "window_layout" | "list_controls") {
            self.screen_settled().await;
        }
        let result = match name {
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
            _ => self.act(name, args).await,
        };
        if matches!(
            name,
            "run_control_sequence"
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
        ) {
            *self.last_input.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
        result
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

    async fn act(&self, name: &str, args: &Args) -> Result<Vec<Value>, String> {
        match name {
            "list_tab_controls" | "fill_tab_control" | "click_tab_control" if cfg!(windows) => {
                crate::browser_tab::call(name, args).await.map(text)
            }
            "screenshot" => {
                if self.text_screenshots {
                    // UI text in a screen scaled down to 1280 px is too small to read, so the
                    // description comes from a full-size capture, with its positions scaled to the
                    // screenshot pixels the other tools take.
                    let shot = fit_inside(self.driver.screen_size().await?, MAX_WIDTH, MAX_HEIGHT);
                    let sharp = self
                        .driver
                        .screenshot(TEXT_MAX_WIDTH, TEXT_MAX_HEIGHT)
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
                        "{summary}\nScreenshot {}x{}. The positions above are in these pixels, which the other tools take too.",
                        shot.width, shot.height
                    )));
                }
                let shot = self.driver.screenshot(MAX_WIDTH, MAX_HEIGHT).await?;
                Ok(vec![
                    json!({ "type": "image", "data": shot.data, "mimeType": "image/png" }),
                    json!({ "type": "text", "text": format!("Screenshot {}x{}. Use these pixel coordinates for the other tools.", shot.width, shot.height) }),
                ])
            }
            "cursor_position" => {
                let (x, y) = self.driver.cursor_position().await?;
                let (x, y) = self.to_shot(x, y).await?;
                Ok(text(json!({ "x": x, "y": y }).to_string()))
            }
            "mouse_move" => {
                let (x, y) = self
                    .to_screen(num(args.get("x"), "x")?, num(args.get("y"), "y")?)
                    .await?;
                self.driver.move_mouse(x, y).await?;
                Ok(text("Moved."))
            }
            "left_click" => self.click(args, MouseButton::Left, 1).await,
            "right_click" => self.click(args, MouseButton::Right, 1).await,
            "middle_click" => self.click(args, MouseButton::Middle, 1).await,
            "double_click" => self.click(args, MouseButton::Left, 2).await,
            "triple_click" => self.click(args, MouseButton::Left, 3).await,
            "left_click_drag" => {
                let from = self
                    .to_screen(
                        num(args.get("start_x"), "start_x")?,
                        num(args.get("start_y"), "start_y")?,
                    )
                    .await?;
                let to = self
                    .to_screen(num(args.get("x"), "x")?, num(args.get("y"), "y")?)
                    .await?;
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
                self.move_if_given(args).await?;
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
                self.driver.type_text(typed).await?;
                Ok(text("Typed."))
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
                let tree = parse_window_tree(&self.driver.window_tree(&query).await?)?;
                let screen: ScreenSize = self.driver.screen_size().await?;
                let context = LayoutContext {
                    query,
                    screen,
                    shot: fit_inside(screen, MAX_WIDTH, MAX_HEIGHT),
                };
                Ok(text(format_window_layout(&tree, &context)))
            }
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
            listed.extend(super::controls::tools());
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

    use std::sync::Mutex;

    use super::*;
    use crate::computer_use::driver::{DriverResult, Screenshot};

    pub struct FakeDriver {
        pub log: Mutex<Vec<String>>,
        pub tree: Option<Value>,
        pub queries: Mutex<Vec<WindowQuery>>,
        pub in_control: Mutex<usize>,
    }

    pub const SCREEN: ScreenSize = ScreenSize {
        width: 1920,
        height: 1200,
    };

    impl FakeDriver {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(Vec::new()),
                tree: None,
                queries: Mutex::new(Vec::new()),
                in_control: Mutex::new(0),
            })
        }

        pub fn with_tree(tree: Value) -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(Vec::new()),
                tree: Some(tree),
                queries: Mutex::new(Vec::new()),
                in_control: Mutex::new(0),
            })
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
                data: "PNG".to_string(),
                width: size.width,
                height: size.height,
            })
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
        ];
        if cfg!(windows) {
            expected.extend([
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
