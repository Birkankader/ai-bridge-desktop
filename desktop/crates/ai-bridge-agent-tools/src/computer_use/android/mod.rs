//! Android emulators and devices through `adb`, the commands an Android developer runs in a
//! terminal: `uiautomator dump` reads the screen's elements as accessibility tools see them,
//! `input` taps, types, presses keys and swipes, `screencap` takes the device's own picture and
//! `monkey` starts an app the way its launcher icon does.
//!
//! None of it touches the desktop: the emulator's window may be behind others or minimized, and the
//! user's mouse and keyboard stay theirs. The tools are listed only when adb is found.
//!
//! Positions in and out are the device's display pixels scaled to fit 800x1280 (1280x800 on its
//! side), the same pixels android_screenshot shows. A layout numbers its elements as targets; the
//! numbers go on rising from one layout to the next, so a target of an earlier layout is refused
//! instead of standing for something else on a changed screen.

mod adb;
mod layout;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ai_bridge_core::cli::Env;
use ai_bridge_core::images::summary::{ImageAttachment, SummaryOptions};
use base64::Engine as _;
use serde_json::{json, Map, Value};

pub use adb::{Adb, SystemAdb};
use layout::{Rect, Scale};

use super::driver::{fit_inside, ScreenSize};
use super::server::DescribeImages;
use crate::jsfmt::js_num;

type Args = Map<String, Value>;

const VIEW_LONG: i64 = 1280;
const VIEW_SHORT: i64 = 800;
/// `input text` sends one key event a character, so a long text is slow.
const MAX_TEXT: usize = 2000;
const DEFAULT_ELEMENTS: usize = 150;
/// After an action and before the screen is read again: a tap's ripple and a page's first frames.
/// `uiautomator dump` itself then waits for the screen to settle.
const AFTER_ACTION: Duration = Duration::from_millis(350);
/// After a tap that gives a field the focus, before typing.
const AFTER_FOCUS: Duration = Duration::from_millis(300);
/// After an app was started, on top of [`AFTER_ACTION`].
const AFTER_LAUNCH: Duration = Duration::from_millis(1200);
/// A layout with nothing in it is read once more after this: Flutter builds its semantics only
/// once an accessibility client asks, so the first read of a Flutter screen can be empty.
const EMPTY_AGAIN: Duration = Duration::from_millis(1000);
/// Where `uiautomator dump` writes when it cannot write to /dev/tty.
const DUMP_FILE: &str = "/data/local/tmp/ai-bridge-window.xml";
/// Delete key events per `input keyevent` call.
const DELETES_PER_CALL: usize = 50;

pub const NO_ADB: &str = "adb was not found. Install the Android SDK Platform-Tools (Android Studio installs them) or set ANDROID_HOME, then try again in a new message.";

const NOT_SETTLED: &str = "Android could not read the screen because it did not settle within 10 s, which an animation that never stops (a spinner, a shimmer, a video) causes. Wait and call android_layout again, or use android_screenshot. Turning the device's animations off helps: adb shell settings put global window_animation_scale 0, and the same for transition_animation_scale and animator_duration_scale.";

pub fn owns(tool: &str) -> bool {
    tool.starts_with("android_")
}

fn device_property() -> Value {
    json!({ "type": "string", "description": "The serial of the device, as android_devices lists it. Default: the only one connected." })
}

fn layout_property() -> Value {
    json!({ "type": "boolean", "description": "Answer with the screen read again after the action (default true). In a batch of several steps pass false on all but the last, so the targets stay those of one layout." })
}

fn target_property(what: &str) -> Value {
    json!({ "type": "number", "description": format!("{what}: a target number of the latest android_layout.") })
}

const SCREENSHOT: &str = "Capture the Android device's own screen (not the desktop) through adb, scaled to fit 800x1280; the android_ tools take positions in this image's pixels. Use it for what android_layout cannot name: pictures, colours, a game or a custom-drawn view.";
const SCREENSHOT_AS_TEXT: &str = "Capture the Android device's own screen (not the desktop) through adb and describe it in text: the text on it, the shapes of the interface with their positions, and its colours. Positions are in the device's pixels scaled to fit 800x1280, which the android_ tools take.";

/// The tools, as `tools/list` shows them.
pub fn tools(text_screenshots: bool) -> Vec<Value> {
    vec![
        json!({
            "name": "android_devices",
            "description": "List the Android emulators and devices adb sees, with their serials and whether they can be used.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "android_layout",
            "description": "Read the screen of an Android emulator or device through adb (uiautomator): each element that has words or can be acted on, numbered as a target, with its type, label, resource id (a Flutter Semantics identifier shows as one), state and position. \
        Use this, not the desktop screenshot, for an app on an emulator: it needs no emulator window and names icon buttons a picture does not. Positions are the device's pixels scaled to fit 800x1280, which every android_ tool takes. A target stands for its element until the screen is read again.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device": device_property(),
                    "max_elements": { "type": "number", "description": "How many elements to list at most, 20-1000 (default 150)." },
                },
            },
        }),
        json!({
            "name": "android_screenshot",
            "description": if text_screenshots { SCREENSHOT_AS_TEXT } else { SCREENSHOT },
            "inputSchema": { "type": "object", "properties": { "device": device_property() } },
        }),
        json!({
            "name": "android_tap",
            "description": "Tap an element of the latest android_layout by its target, or a point (x, y) in the pixels of the latest android_layout or android_screenshot. long presses and holds.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device": device_property(),
                    "target": target_property("The element to tap"),
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "long": { "type": "boolean", "description": "Press for 0.8 s (a long press)." },
                    "layout": layout_property(),
                },
            },
        }),
        json!({
            "name": "android_type",
            "description": "Type text on the device as its keyboard would (adb input text): into the focused field, or into target after tapping it. Plain ASCII only; a new line presses Enter. clear first deletes the target's current text; submit presses Enter after the text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device": device_property(),
                    "text": { "type": "string" },
                    "target": target_property("The field to type into"),
                    "clear": { "type": "boolean", "description": "Delete the target's current text first." },
                    "submit": { "type": "boolean", "description": "Press Enter after the text." },
                    "layout": layout_property(),
                },
                "required": ["text"],
            },
        }),
        json!({
            "name": "android_key",
            "description": "Press a key on the device: back, home, enter, tab, delete, escape, menu, recents, search, up, down, left, right, space, page_up, page_down, volume_up, volume_down, power, or an Android KEYCODE_ name or number.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device": device_property(),
                    "key": { "type": "string" },
                    "layout": layout_property(),
                },
                "required": ["key"],
            },
        }),
        json!({
            "name": "android_swipe",
            "description": "Swipe on the device. With direction, scroll the screen, or the target's element, that way: down shows what is further down. Or swipe from (start_x, start_y) to (x, y), for a drag or a gesture.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device": device_property(),
                    "direction": { "type": "string", "enum": ["up", "down", "left", "right"] },
                    "target": target_property("The element to scroll (default: the whole screen)"),
                    "start_x": { "type": "number" }, "start_y": { "type": "number" }, "x": { "type": "number" }, "y": { "type": "number" },
                    "duration_ms": { "type": "number", "description": "How long the finger moves, 100-5000 ms (default 300)." },
                    "layout": layout_property(),
                },
            },
        }),
        json!({
            "name": "android_open_app",
            "description": "Start an app installed on the device by its package name (applicationId), as its launcher icon does. restart stops it first, so it starts again from its first screen.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device": device_property(),
                    "package": { "type": "string", "description": "e.g. com.example.shop" },
                    "restart": { "type": "boolean" },
                    "layout": layout_property(),
                },
                "required": ["package"],
            },
        }),
    ]
}

/// How a screenshot reaches the model.
pub struct Look<'a> {
    pub text_screenshots: bool,
    pub describe: &'a dyn DescribeImages,
}

/// An element a layout listed.
#[derive(Clone, Debug)]
struct Target {
    /// `Button "Sign in"`.
    name: String,
    bounds: Rect,
    /// How many characters its text has, which `clear` deletes.
    text_chars: usize,
}

struct Targets {
    first: usize,
    elements: Vec<Target>,
}

#[derive(Default)]
struct State {
    next_target: usize,
    /// `wm size` of each device, in its natural orientation.
    natural: HashMap<String, ScreenSize>,
    /// The latest layout's or screenshot's pixels of each device.
    views: HashMap<String, Scale>,
    layouts: HashMap<String, Targets>,
}

pub struct Android {
    adb: Arc<dyn Adb>,
    state: Mutex<State>,
}

/// What the model works in for a display of this size.
fn view_size(display: ScreenSize) -> ScreenSize {
    if display.width <= display.height {
        fit_inside(display, VIEW_SHORT, VIEW_LONG)
    } else {
        fit_inside(display, VIEW_LONG, VIEW_SHORT)
    }
}

fn text(value: impl Into<String>) -> Vec<Value> {
    vec![json!({ "type": "text", "text": value.into() })]
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn num(args: &Args, name: &str) -> Result<Option<f64>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_f64() {
            Some(n) if n.is_finite() => Ok(Some(n)),
            _ => Err(format!("{name} must be a number")),
        },
    }
}

fn flag(args: &Args, name: &str, default: bool) -> Result<bool, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{name} must be true or false")),
    }
}

fn target_number(args: &Args) -> Result<Option<usize>, String> {
    match num(args, "target")? {
        None => Ok(None),
        Some(n) if n >= 1.0 && n.fract() == 0.0 => Ok(Some(n as usize)),
        Some(_) => Err("target must be a target number of android_layout".into()),
    }
}

fn point(args: &Args, x: &str, y: &str) -> Result<Option<(f64, f64)>, String> {
    match (num(args, x)?, num(args, y)?) {
        (None, None) => Ok(None),
        (Some(px), Some(py)) => Ok(Some((px, py))),
        _ => Err(format!("{x} and {y} go together")),
    }
}

/// `adb shell` hands its words to the device's sh as one line: single quotes keep every character
/// as it is. `input text` reads `%s` as a space, which some versions need for one.
fn input_text_argument(line: &str) -> String {
    format!("'{}'", line.replace(' ', "%s").replace('\'', "'\\''"))
}

/// The characters `input text` cannot type: it maps each character to a key of the device's
/// keyboard, and only plain ASCII has one everywhere.
fn untypable(text: &str) -> Vec<char> {
    let mut found: Vec<char> = Vec::new();
    for c in text.chars() {
        if !(c.is_ascii_graphic() || c == ' ' || c == '\n' || found.contains(&c)) {
            found.push(c);
        }
    }
    found
}

fn keycode(name: &str) -> Result<String, String> {
    let lowered = name.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    let code = match lowered.as_str() {
        "back" => "4",
        "home" => "3",
        "enter" | "return" => "66",
        "tab" => "61",
        "delete" | "backspace" | "del" => "67",
        "forward_delete" => "112",
        "escape" | "esc" => "111",
        "menu" => "82",
        "recents" | "app_switch" | "overview" => "187",
        "search" => "84",
        "up" => "19",
        "down" => "20",
        "left" => "21",
        "right" => "22",
        "space" => "62",
        "page_up" => "92",
        "page_down" => "93",
        "move_home" => "122",
        "move_end" => "123",
        "volume_up" => "24",
        "volume_down" => "25",
        "mute" | "volume_mute" => "164",
        "power" => "26",
        "camera" => "27",
        _ => "",
    };
    if !code.is_empty() {
        return Ok(code.to_string());
    }
    let upper = name.trim().to_ascii_uppercase();
    let digits = !upper.is_empty() && upper.len() <= 3 && upper.bytes().all(|b| b.is_ascii_digit());
    let keycode_name = upper.len() > "KEYCODE_".len()
        && upper.starts_with("KEYCODE_")
        && upper
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if digits || keycode_name {
        return Ok(upper);
    }
    Err(format!(
        "Not an Android key: {name}. Use back, home, enter, tab, delete, escape, menu, recents, search, up, down, left, right, space, page_up, page_down, volume_up, volume_down, power, or a KEYCODE_ name or number."
    ))
}

/// An Android package name (applicationId): words of letters, digits and underscores joined by dots.
fn valid_package(package: &str) -> bool {
    let words: Vec<&str> = package.split('.').collect();
    words.len() >= 2
        && words.iter().all(|word| {
            word.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

impl Android {
    pub fn new(adb: Arc<dyn Adb>) -> Self {
        Self {
            adb,
            state: Mutex::new(State {
                next_target: 1,
                ..State::default()
            }),
        }
    }

    /// The tools of the adb this computer has, or `None` without one.
    pub fn discover(env: &Env) -> Option<Self> {
        adb::find(env).map(|program| Self::new(Arc::new(SystemAdb::new(program))))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn on(&self, serial: &str, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut all = vec!["-s".to_string(), serial.to_string()];
        all.extend(args.iter().map(|a| a.to_string()));
        self.adb.run(&all).await
    }

    async fn shell(&self, serial: &str, args: &[&str]) -> Result<String, String> {
        let mut all = vec!["shell"];
        all.extend_from_slice(args);
        self.on(serial, &all).await.map(|out| lossy(&out))
    }

    async fn devices(&self) -> Result<Vec<adb::Device>, String> {
        let out = self
            .adb
            .run(&["devices".to_string(), "-l".to_string()])
            .await?;
        Ok(adb::parse_devices(&lossy(&out)))
    }

    async fn serial(&self, args: &Args) -> Result<String, String> {
        let wanted = match args.get("device") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) => Some(s.trim().to_string()),
            Some(_) => return Err("device must be a serial such as emulator-5554".into()),
        };
        adb::choose(&self.devices().await?, wanted.as_deref())
    }

    /// Runs one tool; `Err` is the message the model reads.
    pub async fn call(
        &self,
        name: &str,
        args: &Args,
        look: Look<'_>,
    ) -> Result<Vec<Value>, String> {
        match name {
            "android_devices" => {
                let devices = self.devices().await?;
                if devices.is_empty() {
                    return Ok(text(adb::NO_DEVICE));
                }
                Ok(text(
                    devices
                        .iter()
                        .map(adb::Device::describe)
                        .collect::<Vec<_>>()
                        .join("\n"),
                ))
            }
            "android_layout" => {
                let max = match num(args, "max_elements")? {
                    None => DEFAULT_ELEMENTS,
                    Some(n) => n.clamp(20.0, 1000.0) as usize,
                };
                let serial = self.serial(args).await?;
                self.read_layout(&serial, max).await.map(text)
            }
            "android_screenshot" => {
                let serial = self.serial(args).await?;
                self.screenshot(&serial, look).await
            }
            "android_tap" => self.tap(args).await,
            "android_type" => self.type_text(args).await,
            "android_key" => {
                let key = match args.get("key").and_then(Value::as_str) {
                    Some(key) if !key.trim().is_empty() => keycode(key)?,
                    _ => return Err("key must be a key name such as \"back\" or \"enter\"".into()),
                };
                let layout = flag(args, "layout", true)?;
                let serial = self.serial(args).await?;
                self.shell(&serial, &["input", "keyevent", &key]).await?;
                let named = args
                    .get("key")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim();
                self.after(&serial, layout, format!("Pressed {named}."))
                    .await
            }
            "android_swipe" => self.swipe(args).await,
            "android_open_app" => self.open_app(args).await,
            other => Err(format!("Unknown tool: {other}")),
        }
    }

    async fn natural_size(&self, serial: &str) -> Result<ScreenSize, String> {
        if let Some(size) = self.state().natural.get(serial) {
            return Ok(*size);
        }
        let out = self.shell(serial, &["wm", "size"]).await?;
        let size = adb::parse_wm_size(&out).ok_or_else(|| {
            format!(
                "The device's screen size could not be read: {}",
                adb::clip(out.trim())
            )
        })?;
        self.state().natural.insert(serial.to_string(), size);
        Ok(size)
    }

    /// The XML of the screen: written to /dev/tty, or where that does not work, to a file on the
    /// device that is read and removed.
    async fn dump(&self, serial: &str) -> Result<Vec<u8>, String> {
        let first = self
            .on(serial, &["exec-out", "uiautomator", "dump", "/dev/tty"])
            .await;
        let said = match &first {
            Ok(out) => {
                if let Some(xml) = layout::xml_part(out) {
                    return Ok(xml.to_vec());
                }
                lossy(out)
            }
            Err(error) => error.clone(),
        };
        if said.contains("idle state") {
            return Err(NOT_SETTLED.into());
        }
        let wrote = match self
            .shell(serial, &["uiautomator", "dump", DUMP_FILE])
            .await
        {
            Ok(out) | Err(out) => out,
        };
        if wrote.contains("idle state") {
            return Err(NOT_SETTLED.into());
        }
        if !wrote.contains("dumped to") {
            let reason = if wrote.trim().is_empty() { said } else { wrote };
            return Err(format!(
                "Android could not read the screen: {}",
                adb::clip(reason.trim())
            ));
        }
        let read = self.on(serial, &["exec-out", "cat", DUMP_FILE]).await;
        let _ = self.shell(serial, &["rm", "-f", DUMP_FILE]).await;
        let read = read?;
        layout::xml_part(&read)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "Android wrote no description of the screen.".to_string())
    }

    async fn read_layout(&self, serial: &str, max: usize) -> Result<String, String> {
        let natural = self.natural_size(serial).await?;
        let mut dump = layout::parse(&self.dump(serial).await?)?;
        let mut display = dump.display(natural);
        let mut listed = layout::elements(&dump, display);
        if listed.is_empty() {
            tokio::time::sleep(EMPTY_AGAIN).await;
            dump = layout::parse(&self.dump(serial).await?)?;
            display = dump.display(natural);
            listed = layout::elements(&dump, display);
        }
        let scale = Scale {
            display,
            shot: view_size(display),
        };
        let app = dump
            .nodes
            .first()
            .map(|node| node.package.clone())
            .unwrap_or_default();
        let shown = &listed[..listed.len().min(max)];
        let first = {
            let mut state = self.state();
            let first = state.next_target;
            state.next_target += shown.len();
            state.views.insert(serial.to_string(), scale);
            state.layouts.insert(
                serial.to_string(),
                Targets {
                    first,
                    elements: shown
                        .iter()
                        .map(|element| {
                            let node = &dump.nodes[element.node];
                            Target {
                                name: if element.label.is_empty() {
                                    node.kind().to_string()
                                } else {
                                    format!(
                                        "{} {}",
                                        node.kind(),
                                        serde_json::to_string(&element.label).unwrap_or_default()
                                    )
                                },
                                bounds: element.bounds,
                                text_chars: node.text.chars().count(),
                            }
                        })
                        .collect(),
                },
            );
            first
        };
        let mut out = vec![
            format!(
                "Android screen of {serial}, {}x{} shown at {}x{}{}. App in front: {}.",
                display.width,
                display.height,
                scale.shot.width,
                scale.shot.height,
                if dump.rotation % 2 == 1 { ", on its side" } else { "" },
                if app.is_empty() { "unknown" } else { app.as_str() }
            ),
            format!(
                "Positions are x,y in these {}x{} pixels, which every android_ tool takes. A target stands for its element until the screen is read again.",
                scale.shot.width, scale.shot.height
            ),
        ];
        if shown.is_empty() {
            out.push("No element of this screen is exposed to accessibility. A game, a video, a WebView or a Flutter screen without semantics looks like this: use android_screenshot.".into());
        }
        for (i, element) in shown.iter().enumerate() {
            out.push(layout::element_line(
                &dump,
                element,
                first + i,
                &scale,
                &app,
            ));
        }
        if listed.len() > shown.len() {
            out.push(format!(
                "… {} more elements are not listed; pass a larger max_elements.",
                listed.len() - shown.len()
            ));
        }
        Ok(out.join("\n"))
    }

    async fn screenshot(&self, serial: &str, look: Look<'_>) -> Result<Vec<Value>, String> {
        let png = self.on(serial, &["exec-out", "screencap", "-p"]).await?;
        let picture = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .map_err(|error| format!("The device's screenshot could not be read: {error}"))?;
        let display = ScreenSize {
            width: i64::from(picture.width()),
            height: i64::from(picture.height()),
        };
        let shot = view_size(display);
        self.state()
            .views
            .insert(serial.to_string(), Scale { display, shot });
        let about = format!(
            "Android screen of {serial}, {}x{} shown at {}x{}.",
            display.width, display.height, shot.width, shot.height
        );
        if look.text_screenshots {
            // Text scaled down is too small to read, so the description comes from the full
            // picture, with its positions scaled to the pixels the tools take.
            let summary = look
                .describe
                .describe(
                    &[ImageAttachment {
                        file_name: "android-screen.png".to_string(),
                        mime_type: "image/png".to_string(),
                        base64: base64::engine::general_purpose::STANDARD.encode(&png),
                    }],
                    &SummaryOptions {
                        scale: Some(shot.width as f64 / display.width as f64),
                    },
                )
                .await?
                .into_iter()
                .next()
                .unwrap_or_default();
            return Ok(text(format!(
                "{summary}\n{about} The positions above are in these pixels, which the android_ tools take."
            )));
        }
        let rgb = picture.to_rgb8();
        let scaled = if (shot.width, shot.height) == (display.width, display.height) {
            rgb
        } else {
            image::imageops::resize(
                &rgb,
                shot.width as u32,
                shot.height as u32,
                image::imageops::FilterType::CatmullRom,
            )
        };
        let mut encoded = Vec::new();
        {
            use image::ImageEncoder;
            image::codecs::png::PngEncoder::new_with_quality(
                &mut encoded,
                image::codecs::png::CompressionType::Fast,
                image::codecs::png::FilterType::Adaptive,
            )
            .write_image(
                scaled.as_raw(),
                scaled.width(),
                scaled.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|error| error.to_string())?;
        }
        Ok(vec![
            json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(encoded), "mimeType": "image/png" }),
            json!({ "type": "text", "text": format!("{about} Use these pixel coordinates for the android_ tools.") }),
        ])
    }

    fn target(&self, serial: &str, number: usize) -> Result<Target, String> {
        let state = self.state();
        let Some(targets) = state.layouts.get(serial) else {
            return Err(
                "Read the screen with android_layout first: a target is a number it lists.".into(),
            );
        };
        let end = targets.first + targets.elements.len();
        let range = if targets.elements.is_empty() {
            "it listed none".to_string()
        } else {
            format!("its targets are {}-{}", targets.first, end - 1)
        };
        if (targets.first..end).contains(&number) {
            Ok(targets.elements[number - targets.first].clone())
        } else if number < targets.first {
            Err(format!(
                "Target {number} is from an earlier layout, and the screen has been read again since: {range}."
            ))
        } else {
            Err(format!(
                "The latest layout has no target {number}: {range}."
            ))
        }
    }

    fn scale(&self, serial: &str) -> Result<Scale, String> {
        self.state().views.get(serial).copied().ok_or_else(|| {
            "Read the screen with android_layout or android_screenshot first: positions are in their pixels.".to_string()
        })
    }

    /// A point the model gave, in display pixels.
    fn display_point(&self, scale: &Scale, x: f64, y: f64) -> Result<(i64, i64), String> {
        if x < 0.0 || y < 0.0 || x >= scale.shot.width as f64 || y >= scale.shot.height as f64 {
            return Err(format!(
                "({}, {}) is outside the {}x{} screen",
                js_num(x),
                js_num(y),
                scale.shot.width,
                scale.shot.height
            ));
        }
        Ok(scale.to_display(x, y))
    }

    /// The answer of an action: what was done, and unless `layout` is false the screen read again.
    /// The action has happened either way, so a screen that cannot be read is not an error.
    async fn after(&self, serial: &str, layout: bool, done: String) -> Result<Vec<Value>, String> {
        if !layout {
            return Ok(text(done));
        }
        tokio::time::sleep(AFTER_ACTION).await;
        Ok(text(
            match self.read_layout(serial, DEFAULT_ELEMENTS).await {
                Ok(screen) => format!("{done}\n\n{screen}"),
                Err(error) => format!("{done} The screen could not be read afterwards: {error}"),
            },
        ))
    }

    async fn tap_at(&self, serial: &str, (x, y): (i64, i64), long: bool) -> Result<(), String> {
        let (x, y) = (x.to_string(), y.to_string());
        if long {
            self.shell(serial, &["input", "swipe", &x, &y, &x, &y, "800"])
                .await?;
        } else {
            self.shell(serial, &["input", "tap", &x, &y]).await?;
        }
        Ok(())
    }

    async fn tap(&self, args: &Args) -> Result<Vec<Value>, String> {
        let target = target_number(args)?;
        let at = point(args, "x", "y")?;
        let long = flag(args, "long", false)?;
        let layout = flag(args, "layout", true)?;
        if target.is_some() && at.is_some() {
            return Err("Pass a target or x and y, not both.".into());
        }
        let serial = self.serial(args).await?;
        let (point, what) = match (target, at) {
            (Some(number), _) => {
                let found = self.target(&serial, number)?;
                (
                    found.bounds.center(),
                    format!("target {number}, {}", found.name),
                )
            }
            (None, Some((x, y))) => {
                let scale = self.scale(&serial)?;
                (
                    self.display_point(&scale, x, y)?,
                    format!("{},{}", js_num(x), js_num(y)),
                )
            }
            (None, None) => return Err("Pass a target of android_layout, or x and y.".into()),
        };
        self.tap_at(&serial, point, long).await?;
        let verb = if long { "Long-pressed" } else { "Tapped" };
        self.after(&serial, layout, format!("{verb} {what}.")).await
    }

    async fn type_text(&self, args: &Args) -> Result<Vec<Value>, String> {
        let Some(typed) = args.get("text").and_then(Value::as_str) else {
            return Err("text must be a string".into());
        };
        let typed = typed.replace("\r\n", "\n");
        if typed.chars().count() > MAX_TEXT {
            return Err(format!("text is limited to {MAX_TEXT} characters per call"));
        }
        let odd = untypable(&typed);
        if !odd.is_empty() {
            let shown: Vec<String> = odd
                .iter()
                .map(|c| {
                    if c.is_control() {
                        format!("U+{:04X}", u32::from(*c))
                    } else {
                        c.to_string()
                    }
                })
                .collect();
            return Err(format!(
                "Android's input command types only plain ASCII characters, and the text has {}. Type text without them, or give the field its value another way (a test, or the app's own data).",
                shown.join(" ")
            ));
        }
        let target = target_number(args)?;
        let clear = flag(args, "clear", false)?;
        let submit = flag(args, "submit", false)?;
        let layout = flag(args, "layout", true)?;
        if clear && target.is_none() {
            return Err("clear needs the target whose text to delete.".into());
        }
        let serial = self.serial(args).await?;
        let field = match target {
            Some(number) => Some((number, self.target(&serial, number)?)),
            None => None,
        };
        let mut done: Vec<String> = Vec::new();
        if let Some((number, found)) = &field {
            self.tap_at(&serial, found.bounds.center(), false).await?;
            done.push(format!("Tapped target {number}, {}.", found.name));
            tokio::time::sleep(AFTER_FOCUS).await;
            if clear && found.text_chars > 0 {
                self.shell(&serial, &["input", "keyevent", "123"]).await?;
                let mut left = found.text_chars;
                while left > 0 {
                    let now = left.min(DELETES_PER_CALL);
                    let mut keys = vec!["input", "keyevent"];
                    keys.extend(std::iter::repeat_n("67", now));
                    self.shell(&serial, &keys).await?;
                    left -= now;
                }
                done.push(format!("Deleted its {} characters.", found.text_chars));
            }
        }
        for (i, line) in typed.split('\n').enumerate() {
            if i > 0 {
                self.shell(&serial, &["input", "keyevent", "66"]).await?;
            }
            if !line.is_empty() {
                let argument = input_text_argument(line);
                self.shell(&serial, &["input", "text", &argument]).await?;
            }
        }
        done.push(format!("Typed {} characters.", typed.chars().count()));
        if submit {
            self.shell(&serial, &["input", "keyevent", "66"]).await?;
            done.push("Pressed enter.".into());
        }
        self.after(&serial, layout, done.join(" ")).await
    }

    async fn swipe(&self, args: &Args) -> Result<Vec<Value>, String> {
        let direction = match args.get("direction") {
            None | Some(Value::Null) => None,
            Some(Value::String(d)) if ["up", "down", "left", "right"].contains(&d.as_str()) => {
                Some(d.clone())
            }
            Some(_) => return Err("direction must be up, down, left or right".into()),
        };
        let from = point(args, "start_x", "start_y")?;
        let to = point(args, "x", "y")?;
        let target = target_number(args)?;
        let duration = num(args, "duration_ms")?
            .unwrap_or(300.0)
            .clamp(100.0, 5000.0) as i64;
        let layout = flag(args, "layout", true)?;
        if direction.is_some() && (from.is_some() || to.is_some()) {
            return Err("Pass a direction, or start_x, start_y, x and y, not both.".into());
        }
        let serial = self.serial(args).await?;
        let (start, end, what) = match direction {
            Some(direction) => {
                let (area, whose) = match target {
                    Some(number) => {
                        let found = self.target(&serial, number)?;
                        (found.bounds, format!(" in target {number}, {}", found.name))
                    }
                    None => {
                        let display = self.scale(&serial)?.display;
                        (
                            Rect {
                                left: 0,
                                top: 0,
                                right: display.width,
                                bottom: display.height,
                            },
                            String::new(),
                        )
                    }
                };
                // The finger moves against the content: to show what is further down it goes up.
                let (cx, cy) = area.center();
                let (w, h) = (area.width(), area.height());
                let near = |start: i64, length: i64| start + length * 3 / 10;
                let far = |start: i64, length: i64| start + length * 7 / 10;
                let (start, end) = match direction.as_str() {
                    "down" => ((cx, far(area.top, h)), (cx, near(area.top, h))),
                    "up" => ((cx, near(area.top, h)), (cx, far(area.top, h))),
                    "right" => ((far(area.left, w), cy), (near(area.left, w), cy)),
                    _ => ((near(area.left, w), cy), (far(area.left, w), cy)),
                };
                (start, end, format!("Scrolled {direction}{whose}."))
            }
            None => {
                let (Some(from), Some(to)) = (from, to) else {
                    return Err("Pass a direction, or start_x, start_y, x and y.".into());
                };
                if target.is_some() {
                    return Err("target goes with direction.".into());
                }
                let scale = self.scale(&serial)?;
                (
                    self.display_point(&scale, from.0, from.1)?,
                    self.display_point(&scale, to.0, to.1)?,
                    format!(
                        "Swiped from {},{} to {},{}.",
                        js_num(from.0),
                        js_num(from.1),
                        js_num(to.0),
                        js_num(to.1)
                    ),
                )
            }
        };
        let numbers = [start.0, start.1, end.0, end.1, duration].map(|n| n.to_string());
        let mut command = vec!["input", "swipe"];
        command.extend(numbers.iter().map(String::as_str));
        self.shell(&serial, &command).await?;
        self.after(&serial, layout, what).await
    }

    async fn open_app(&self, args: &Args) -> Result<Vec<Value>, String> {
        let package = match args.get("package").and_then(Value::as_str) {
            Some(package) if valid_package(package.trim()) => package.trim().to_string(),
            _ => return Err(
                "package must be an app's package name (applicationId), such as com.example.shop"
                    .into(),
            ),
        };
        let restart = flag(args, "restart", false)?;
        let layout = flag(args, "layout", true)?;
        let serial = self.serial(args).await?;
        if restart {
            self.shell(&serial, &["am", "force-stop", &package]).await?;
        }
        let started = self
            .shell(
                &serial,
                &[
                    "monkey",
                    "-p",
                    &package,
                    "-c",
                    "android.intent.category.LAUNCHER",
                    "1",
                ],
            )
            .await;
        let said = match &started {
            Ok(out) | Err(out) => out,
        };
        if said.contains("No activities found") {
            return Err(format!(
                "{package} has no app to start on {serial}: is it installed? flutter run, flutter install or adb install puts it there."
            ));
        }
        started?;
        if layout {
            tokio::time::sleep(AFTER_LAUNCH).await;
        }
        let verb = if restart { "Restarted" } else { "Started" };
        self.after(&serial, layout, format!("{verb} {package}."))
            .await
    }
}

#[cfg(test)]
mod tests;
