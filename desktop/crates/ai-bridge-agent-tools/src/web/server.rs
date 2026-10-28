//! Web page and shader tools as a local stdio MCP server, for checking the UI and shaders an agent
//! builds: a page as its elements with boxes and styles plus the layout slips in them, its console,
//! clicks and typing, and a GLSL fragment shader drawn on the CPU with its output in numbers.
//!
//! Ports `backend/src/agent-tools/web/server.ts`. Everything runs in a headless Chrome or Edge already on
//! the computer ([`super::browser`]), started at the first call. For a model that does not read images
//! (`--text-screenshots`), screenshots and shader output come back as text.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai_bridge_core::images::summary::{ImageAttachment, SummaryOptions};
use async_trait::async_trait;
use serde_json::{json, Map, Value};

use super::browser::{find_browser, Browser, Clip, Page};
use super::format::{format_console, format_console_summary, format_layout, format_shader};
use super::page_scripts::{
    LayoutSnapshot, Located, ShaderResult, COLLECT_LAYOUT, LOCATE_ELEMENT, RENDER_SHADER,
};
use crate::computer_use::server::{DescribeImages, SystemDescribe};
use crate::jsfmt::{js_num, js_round, json_string, slice_utf16, to_fixed, utf16_len};
use crate::mcp::ToolServer;

pub const WEB_SERVER_NAME: &str = "ai-bridge-web";

type Args = Map<String, Value>;

fn target(description: &str) -> Value {
    json!({ "type": "string", "description": format!("{description}: a ref from page_layout (such as e12) or a CSS selector.") })
}

/// The tools, as `tools/list` shows them.
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "open_page",
            "description": "Open a web page in a headless browser (the Chrome or Edge on this computer; no GPU needed) and describe it: each visible element with its ref, box and \
        styles, the layout slips found (almost-aligned siblings with the styles that differ, cut-off text, elements out of their parent, overlaps, sideways scroll) and console errors. \
        Use it to check a page you build, e.g. a dev server at http://localhost:5173. Call it again to reload.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "An http(s) or file URL, a local HTML file path, or host:port such as localhost:5173." },
                    "width": { "type": "number", "description": "Viewport width in CSS pixels, 320-3840 (default 1280)." },
                    "height": { "type": "number", "description": "Viewport height in CSS pixels, 200-2400 (default 800)." },
                },
                "required": ["url"],
            },
        }),
        json!({
            "name": "page_layout",
            "description": "Describe the open page again as open_page does, e.g. after a click or after your change reached it (a dev server with hot reload updates it by itself), or one part of it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": target("Describe only this element and what is inside it"),
                    "max_elements": { "type": "number", "description": "How many elements to list at most, 20-1000 (default 200)." },
                },
            },
        }),
        json!({
            "name": "page_screenshot",
            "description": "Capture the open page, or one element of it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": target("Capture only this element"),
                    "full_page": { "type": "boolean", "description": "The whole page rather than the viewport." },
                },
            },
        }),
        json!({
            "name": "page_click",
            "description": "Click an element of the open page, in its middle, as a user would; it is scrolled into view first.",
            "inputSchema": { "type": "object", "properties": { "target": target("The element to click") }, "required": ["target"] },
        }),
        json!({
            "name": "page_type",
            "description": "Type text into an input, textarea or editable element of the open page.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": target("The field"),
                    "text": { "type": "string" },
                    "clear": { "type": "boolean", "description": "Replace what the field holds (default true); false adds to the end." },
                    "submit": { "type": "boolean", "description": "Press Enter afterwards." },
                },
                "required": ["target", "text"],
            },
        }),
        json!({
            "name": "page_evaluate",
            "description": "Run a JavaScript expression in the open page and return its value as JSON (a promise is awaited), e.g. to read app state, scroll, or check computed styles.",
            "inputSchema": { "type": "object", "properties": { "expression": { "type": "string" } }, "required": ["expression"] },
        }),
        json!({
            "name": "page_console",
            "description": "The console messages, uncaught errors and failed requests of the open page since it was opened.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "render_shader",
            "description": "Compile and draw a GLSL fragment shader over the whole canvas on the CPU (WebGL2 with SwiftShader; no GPU needed) and report what it drew: \
        compile errors with their lines, each channel's range, values outside 0-1, NaN, and exact samples. Takes a Shadertoy shader (mainImage with iTime, iResolution, iMouse), \
        GLSL ES 3.00 (#version 300 es) or GLSL ES 1.00 (gl_FragColor); u_time, u_resolution, u_mouse and time, resolution, mouse are set too.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fragment": { "type": "string", "description": "The fragment shader source." },
                    "width": { "type": "number", "description": "1-1024 (default 256)." },
                    "height": { "type": "number", "description": "1-1024 (default 256)." },
                    "times": { "type": "array", "items": { "type": "number" }, "description": "Times in seconds to draw a frame at, up to 8 (default [0])." },
                    "mouse": { "type": "array", "items": { "type": "number" }, "description": "[x, y] in pixels from the bottom-left (default the center)." },
                    "uniforms": { "type": "object", "description": "Values for other uniforms by name: a number, boolean, or array for vectors and matrices." },
                    "samples": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "More [x, y] fragCoord points to report exactly (the center and corners always are)." },
                },
                "required": ["fragment"],
            },
        }),
    ]
}

const SCREENSHOT_AS_TEXT: &str = "Capture the open page, or one element of it, and describe the picture in text: the text read from it, its shapes with their positions, and its colors. \
page_layout describes the elements themselves more exactly.";
const SHADER_AS_TEXT: &str =
    " The drawn image is described in text: its shapes with their positions, and its colors.";

const NO_BROWSER: &str = "No Chrome, Edge or Chromium was found on this computer. Install one, or set AI_BRIDGE_BROWSER to the browser program's path.";
const NO_PAGE: &str = "No page is open. Call open_page first.";
const SHADER_TIMEOUT: Duration = Duration::from_secs(20);

fn text(value: impl Into<String>) -> Vec<Value> {
    vec![json!({ "type": "text", "text": value.into() })]
}

fn str_arg(value: Option<&Value>, name: &str) -> Result<String, String> {
    match value.and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => Ok(s.to_string()),
        _ => Err(format!("{name} must be a non-empty string")),
    }
}

fn bounded(
    value: Option<&Value>,
    name: &str,
    min: f64,
    max: f64,
    fallback: u32,
) -> Result<u32, String> {
    let Some(value) = value else {
        return Ok(fallback);
    };
    match value.as_f64() {
        Some(n) if n.is_finite() && n >= min && n <= max => Ok(js_round(n) as u32),
        _ => Err(format!(
            "{name} must be a number from {} to {}",
            js_num(min),
            js_num(max)
        )),
    }
}

fn numbers(value: &Value, name: &str) -> Result<Vec<f64>, String> {
    let message = || format!("{name} must be an array of numbers");
    let items = value.as_array().ok_or_else(message)?;
    items
        .iter()
        .map(|v| v.as_f64().filter(|n| n.is_finite()).ok_or_else(message))
        .collect()
}

/// The path as an absolute, tidy one: `.` and `..` resolved without touching the disk, as `path.resolve`.
fn resolve_path(cwd: &Path, value: &str) -> PathBuf {
    let joined = cwd.join(value);
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_)) | None
                ) {
                    out.pop();
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn file_url(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| format!("file://{}", path.display()))
}

/// `^[a-z][a-z0-9+.-]*://`
fn has_scheme_slashes(value: &str) -> bool {
    let mut chars = value.char_indices();
    match chars.next() {
        Some((_, c)) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    for (i, c) in chars {
        if c == ':' {
            return value[i..].starts_with("://");
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// `^[\w.-]+:\d+(\/|$)`
fn is_host_port(value: &str) -> bool {
    let host_len = value
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        .count();
    if host_len == 0 || value.as_bytes().get(host_len) != Some(&b':') {
        return false;
    }
    let rest = &value[host_len + 1..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && (digits == rest.len() || rest.as_bytes()[digits] == b'/')
}

/// What the model may write for a page: a URL, a file path, or host:port.
pub fn page_url(input: &str, cwd: &Path) -> String {
    let value = input.trim();
    let lower = value.to_ascii_lowercase();
    if has_scheme_slashes(value)
        || ["about:", "data:", "blob:"]
            .iter()
            .any(|p| lower.starts_with(p))
    {
        return value.to_string();
    }
    let drive = {
        let b = value.as_bytes();
        b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/')
    };
    if drive
        || Path::new(value).is_absolute()
        || value.starts_with('/')
        || value.starts_with('\\')
        || value.starts_with('.')
    {
        return file_url(&resolve_path(cwd, value));
    }
    if is_host_port(value) || lower == "localhost" || lower.starts_with("localhost/") {
        return format!("http://{value}");
    }
    let local = resolve_path(cwd, value);
    if local.exists() {
        file_url(&local)
    } else {
        format!("http://{value}")
    }
}

/// Options and test seams.
#[derive(Clone)]
pub struct WebToolsOptions {
    /// For a model that does not read images: screenshots and shader output come back as text.
    pub text_screenshots: bool,
    pub find_browser: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub describe: Arc<dyn DescribeImages>,
}

impl Default for WebToolsOptions {
    fn default() -> Self {
        Self {
            text_screenshots: false,
            find_browser: Arc::new(find_browser),
            describe: Arc::new(SystemDescribe),
        }
    }
}

#[derive(Default)]
struct State {
    browser: Option<Arc<Browser>>,
    page: Option<Arc<Page>>,
    shader_page: Option<Arc<Page>>,
}

/// Runs the tools. Exported for tests.
pub struct WebTools {
    options: WebToolsOptions,
    state: Mutex<State>,
    /// The browsers this instance started and that are still running: what [`WebTools::kill`] ends.
    live: Arc<super::browser::LiveBrowsers>,
    /// One tool at a time: the tools share one page.
    serial: tokio::sync::Mutex<()>,
}

impl WebTools {
    pub fn new(options: WebToolsOptions) -> Self {
        Self {
            options,
            state: Mutex::new(State::default()),
            live: super::browser::LiveBrowsers::new(),
            serial: tokio::sync::Mutex::new(()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn get_browser(&self) -> Result<Arc<Browser>, String> {
        let current = self.state().browser.clone();
        if let Some(browser) = current.filter(|b| !b.is_closed()) {
            return Ok(browser);
        }
        // A browser that crashed or was closed takes its tabs with it.
        {
            let mut state = self.state();
            state.browser = None;
            state.page = None;
            state.shader_page = None;
        }
        let executable = (self.options.find_browser)().ok_or(NO_BROWSER)?;
        let browser = Arc::new(Browser::launch(&executable, &self.live).await?);
        self.state().browser = Some(browser.clone());
        Ok(browser)
    }

    fn open_page(&self) -> Result<Arc<Page>, String> {
        self.state().page.clone().ok_or_else(|| NO_PAGE.to_string())
    }

    async fn layout(
        &self,
        page: &Page,
        target: Option<String>,
        max_nodes: u32,
    ) -> Result<String, String> {
        let mut options = Map::new();
        if let Some(target) = target {
            options.insert("target".to_string(), json!(target));
        }
        options.insert("maxNodes".to_string(), json!(max_nodes));
        let snapshot: LayoutSnapshot = page
            .call(COLLECT_LAYOUT, vec![Value::Object(options)])
            .await?;
        Ok(format_layout(&snapshot, page.document_status()))
    }

    /// Console errors and warnings that arrived after `since` entries, as one line or none.
    fn console_since(page: &Page, since: usize) -> Vec<String> {
        let fresh: Vec<_> = page
            .log_since(since)
            .into_iter()
            .filter(|e| e.level == "error" || e.level == "warn")
            .collect();
        if fresh.is_empty() {
            Vec::new()
        } else {
            let mut lines = vec![String::new()];
            lines.extend(format_console_summary(&fresh, 5));
            lines
        }
    }

    async fn locate(page: &Page, target: &str, focus: Value) -> Result<Located, String> {
        page.call(LOCATE_ELEMENT, vec![json!(target), focus]).await
    }

    /// Runs one tool; `Err` is the message the model reads.
    pub async fn run(&self, name: &str, args: &Args) -> Result<Vec<Value>, String> {
        let _serial = self.serial.lock().await;
        match name {
            "open_page" => {
                let cwd = std::env::current_dir().unwrap_or_default();
                let url = page_url(&str_arg(args.get("url"), "url")?, &cwd);
                let width = bounded(args.get("width"), "width", 320.0, 3840.0, 1280)?;
                let height = bounded(args.get("height"), "height", 200.0, 2400.0, 800)?;
                let browser = self.get_browser().await?;
                let existing = self.state().page.clone();
                let page = match existing {
                    Some(page) => {
                        page.set_viewport(width, height).await?;
                        page
                    }
                    None => {
                        let page = Arc::new(browser.new_page(width, height).await?);
                        self.state().page = Some(page.clone());
                        page
                    }
                };
                let started = Instant::now();
                let loaded = page.navigate(&url, Duration::from_secs(30)).await?;
                let note = if loaded {
                    format!(
                        "Loaded in {} s",
                        to_fixed(started.elapsed().as_secs_f64(), 1)
                    )
                } else {
                    "The page had not finished loading after 30 s; this is how it looks so far"
                        .to_string()
                };
                let layout = self.layout(&page, None, 200).await?;
                let mut out = vec![
                    format!("{note} ({}).", browser.version),
                    layout,
                    String::new(),
                ];
                out.extend(format_console_summary(&page.log(), 5));
                Ok(text(out.join("\n")))
            }
            "page_layout" => {
                let page = self.open_page()?;
                let max_nodes =
                    bounded(args.get("max_elements"), "max_elements", 20.0, 1000.0, 200)?;
                let target = args
                    .get("target")
                    .map(|t| str_arg(Some(t), "target"))
                    .transpose()?;
                let layout = self.layout(&page, target, max_nodes).await?;
                let mut out = vec![layout, String::new()];
                out.extend(format_console_summary(&page.log(), 5));
                Ok(text(out.join("\n")))
            }
            "page_screenshot" => {
                let page = self.open_page()?;
                let mut clip: Option<Clip> = None;
                if let Some(t) = args.get("target") {
                    let found =
                        Self::locate(&page, &str_arg(Some(t), "target")?, Value::Null).await?;
                    clip = Some(Clip {
                        x: found.box_[0],
                        y: found.box_[1],
                        width: found.box_[2].max(1.0),
                        height: found.box_[3].max(1.0),
                    });
                }
                let data = page
                    .screenshot(
                        clip,
                        args.get("full_page").and_then(Value::as_bool) == Some(true),
                    )
                    .await?;
                if self.options.text_screenshots {
                    let image = ImageAttachment {
                        file_name: "page.png".to_string(),
                        mime_type: "image/png".to_string(),
                        base64: data,
                    };
                    let summary = self
                        .options
                        .describe
                        .describe(&[image], &SummaryOptions::default())
                        .await?
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    let origin = clip.map_or(String::new(), |c| {
                        format!(
                            "; add {},{} to a position for its place on the page",
                            js_num(c.x),
                            js_num(c.y)
                        )
                    });
                    return Ok(text(format!(
                        "{summary}\nPositions are CSS pixels of the capture{origin}."
                    )));
                }
                let caption = match clip {
                    Some(c) => format!(
                        "Captured {}x{} at {},{}.",
                        js_num(c.width),
                        js_num(c.height),
                        js_num(c.x),
                        js_num(c.y)
                    ),
                    None => "Captured.".to_string(),
                };
                Ok(vec![
                    json!({ "type": "image", "data": data, "mimeType": "image/png" }),
                    json!({ "type": "text", "text": caption }),
                ])
            }
            "page_click" => {
                let page = self.open_page()?;
                let since = page.log_len();
                let href = |value: Option<Value>| {
                    value
                        .and_then(|v| v.as_str().map(String::from))
                        .unwrap_or_default()
                };
                let before = href(
                    page.evaluate("location.href", Duration::from_secs(30))
                        .await?,
                );
                let found =
                    Self::locate(&page, &str_arg(args.get("target"), "target")?, Value::Null)
                        .await?;
                page.click(found.x, found.y).await?;
                page.settle(Duration::from_millis(300), Duration::from_secs(3))
                    .await;
                let after = match page
                    .evaluate("location.href", Duration::from_secs(30))
                    .await
                {
                    Ok(value) => href(value),
                    Err(_) => before.clone(),
                };
                let mut lines = vec![format!(
                    "Clicked {} {}{} at {},{} in the viewport.",
                    found.ref_,
                    found.tag,
                    if found.text.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", json_string(&found.text))
                    },
                    js_num(js_round(found.x)),
                    js_num(js_round(found.y))
                )];
                if let Some(covered) = found.covered.as_ref().filter(|c| !c.is_empty()) {
                    lines.push(format!(
                        "Note: {covered} lies on top of it there, so the click went to that."
                    ));
                }
                if after != before {
                    lines.push(format!("The page went to {after}."));
                }
                lines.extend(Self::console_since(&page, since));
                lines.push(String::new());
                lines.push("Call page_layout to see the page now.".to_string());
                Ok(text(lines.join("\n")))
            }
            "page_type" => {
                let page = self.open_page()?;
                let since = page.log_len();
                let Some(value) = args.get("text").and_then(Value::as_str) else {
                    return Err("text must be a string".to_string());
                };
                let focus =
                    json!({ "clear": args.get("clear").and_then(Value::as_bool) != Some(false) });
                let found =
                    Self::locate(&page, &str_arg(args.get("target"), "target")?, focus).await?;
                if !value.is_empty() {
                    page.insert_text(value).await?;
                }
                let submit = args.get("submit").and_then(Value::as_bool) == Some(true);
                if submit {
                    page.press_enter().await?;
                }
                page.settle(Duration::from_millis(300), Duration::from_secs(3))
                    .await;
                let mut lines = vec![format!(
                    "Typed {} characters into {} {}{}.",
                    utf16_len(value),
                    found.ref_,
                    found.tag,
                    if submit { " and pressed Enter" } else { "" }
                )];
                lines.extend(Self::console_since(&page, since));
                Ok(text(lines.join("\n")))
            }
            "page_evaluate" => {
                let page = self.open_page()?;
                let value = page
                    .evaluate(
                        &str_arg(args.get("expression"), "expression")?,
                        Duration::from_secs(30),
                    )
                    .await?;
                let json = match value {
                    None => "undefined".to_string(),
                    Some(value) => serde_json::to_string_pretty(&value).unwrap_or_default(),
                };
                let length = utf16_len(&json);
                Ok(text(if length > 20_000 {
                    format!(
                        "{}\n\u{2026} ({} more characters)",
                        slice_utf16(&json, 20_000),
                        length - 20_000
                    )
                } else {
                    json
                }))
            }
            "page_console" => Ok(text(format_console(&self.open_page()?.log()))),
            "render_shader" => self.render_shader(args).await,
            other => Err(format!("Unknown tool: {other}")),
        }
    }

    async fn render_shader(&self, args: &Args) -> Result<Vec<Value>, String> {
        let fragment = str_arg(args.get("fragment"), "fragment")?;
        if utf16_len(&fragment) > 200_000 {
            return Err("fragment is longer than 200000 characters".to_string());
        }
        let width = bounded(args.get("width"), "width", 1.0, 1024.0, 256)?;
        let height = bounded(args.get("height"), "height", 1.0, 1024.0, 256)?;
        let times = match args.get("times") {
            None => vec![0.0],
            Some(value) => numbers(value, "times")?,
        };
        if times.is_empty() || times.len() > 8 {
            return Err("times must hold 1 to 8 numbers".to_string());
        }
        let mouse = match args.get("mouse") {
            None => vec![f64::from(width) / 2.0, f64::from(height) / 2.0],
            Some(value) => numbers(value, "mouse")?,
        };
        if mouse.len() != 2 {
            return Err("mouse must be [x, y]".to_string());
        }
        let mut uniforms = Map::new();
        if let Some(given) = args.get("uniforms") {
            let Some(object) = given.as_object() else {
                return Err("uniforms must be an object of name: value".to_string());
            };
            for (key, value) in object {
                if value.is_number() || value.is_boolean() {
                    uniforms.insert(key.clone(), value.clone());
                } else {
                    uniforms.insert(
                        key.clone(),
                        json!(numbers(value, &format!("uniforms.{key}"))?),
                    );
                }
            }
        }
        let mut samples: Vec<Value> = Vec::new();
        if let Some(given) = args.get("samples") {
            let points: Vec<Value> = match given {
                Value::Array(items) => items.clone(),
                _ => vec![Value::Null],
            };
            for point in &points {
                let p = numbers(point, "samples")?;
                if p.len() != 2 {
                    return Err("each sample must be [x, y]".to_string());
                }
                samples.push(json!([p[0], p[1]]));
            }
            samples.truncate(16);
        }

        let browser = self.get_browser().await?;
        let existing = self.state().shader_page.clone();
        let page = match existing {
            Some(page) => page,
            None => {
                let page = Arc::new(browser.new_page(64, 64).await?);
                self.state().shader_page = Some(page.clone());
                page
            }
        };
        let options = json!({
            "fragment": fragment, "width": width, "height": height, "times": times,
            "mouse": [mouse[0], mouse[1]], "uniforms": uniforms, "samples": samples,
        });
        let result: ShaderResult = match page
            .call_within(SHADER_TIMEOUT, RENDER_SHADER, vec![options])
            .await
        {
            Ok(result) => result,
            Err(error) => {
                if !error.contains("got no answer") {
                    return Err(error);
                }
                // The draw still runs in the GPU process and holds up every tab, so that process is
                // ended (the browser starts it again) and the tab replaced.
                self.state().shader_page = None;
                let restarted = browser.restart_gpu().await.unwrap_or(false);
                page.close().await;
                return Err(format!(
                    "The shader did not finish in {} s; a loop that runs too long, or forever, is the usual cause.{}",
                    SHADER_TIMEOUT.as_secs(),
                    if restarted { " The browser's GPU process was restarted to stop it." } else { "" }
                ));
            }
        };
        let describe = self.options.text_screenshots;
        let mut content = vec![
            json!({ "type": "text", "text": format_shader(&result, width, height, describe) }),
        ];
        if !describe {
            for frame in &result.frames {
                content
                    .push(json!({ "type": "image", "data": frame.png, "mimeType": "image/png" }));
            }
        }
        Ok(content)
    }

    pub async fn close(&self) {
        let browser = {
            let mut state = self.state();
            state.page = None;
            state.shader_page = None;
            state.browser.clone()
        };
        if let Some(browser) = browser {
            browser.close().await;
            // Only now is it forgotten: until then it is where `kill` looks for it.
            let mut state = self.state();
            if state
                .browser
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, &browser))
            {
                state.browser = None;
            }
        }
    }

    /// The browsers this instance started and that have not exited.
    pub fn live_browsers(&self) -> &Arc<super::browser::LiveBrowsers> {
        &self.live
    }

    /// Synchronous, for process exit: the fallback of a `close` that took too long. Ends every
    /// browser this instance started, a half-started one or one a `close` in progress holds
    /// included.
    pub fn kill(&self) {
        let browser = self.state().browser.clone();
        if let Some(browser) = browser {
            browser.kill();
        }
        self.live.kill_all();
    }
}

#[async_trait]
impl ToolServer for WebTools {
    fn name(&self) -> &str {
        WEB_SERVER_NAME
    }

    fn tools(&self) -> Vec<Value> {
        let mut listed = tools();
        if self.options.text_screenshots {
            for tool in &mut listed {
                match tool["name"].as_str() {
                    Some("page_screenshot") => {
                        tool["description"] = Value::String(SCREENSHOT_AS_TEXT.to_string())
                    }
                    Some("render_shader") => {
                        let description = format!(
                            "{}{}",
                            tool["description"].as_str().unwrap_or(""),
                            SHADER_AS_TEXT
                        );
                        tool["description"] = Value::String(description);
                    }
                    _ => {}
                }
            }
        }
        listed
    }

    async fn call(&self, name: &str, arguments: Map<String, Value>) -> Result<Vec<Value>, String> {
        self.run(name, &arguments).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Args {
        value.as_object().cloned().unwrap_or_default()
    }

    fn no_browser() -> WebTools {
        WebTools::new(WebToolsOptions {
            find_browser: Arc::new(|| None),
            ..Default::default()
        })
    }

    #[test]
    fn keeps_urls_and_turns_host_port_and_paths_into_ones() {
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(
            page_url("http://localhost:5173/app", &cwd),
            "http://localhost:5173/app"
        );
        assert_eq!(page_url("about:blank", &cwd), "about:blank");
        assert_eq!(
            page_url("data:text/html,<p>hi</p>", &cwd),
            "data:text/html,<p>hi</p>"
        );
        assert_eq!(page_url("localhost:5173", &cwd), "http://localhost:5173");
        assert_eq!(page_url("localhost", &cwd), "http://localhost");
        assert_eq!(
            page_url("127.0.0.1:8080/index.html", &cwd),
            "http://127.0.0.1:8080/index.html"
        );
        assert_eq!(
            page_url("  https://example.com  ", &cwd),
            "https://example.com"
        );
        let relative = cwd.join("dist").join("index.html");
        assert_eq!(
            page_url("./dist/index.html", &cwd),
            url::Url::from_file_path(&relative).unwrap().to_string()
        );
        let absolute = cwd.join("page.html");
        assert_eq!(
            page_url(&absolute.to_string_lossy(), &cwd),
            url::Url::from_file_path(&absolute).unwrap().to_string()
        );
        // `..` is resolved as path.resolve does.
        let up = cwd.parent().unwrap().join("x.html");
        assert_eq!(
            page_url("../x.html", &cwd),
            url::Url::from_file_path(&up).unwrap().to_string()
        );
        // Something that is neither a file nor a URL is taken for a host.
        assert_eq!(
            page_url("example.com/page", &cwd),
            "http://example.com/page"
        );
    }

    #[test]
    fn an_existing_relative_file_is_a_file_url() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("page.html"), "<p>").unwrap();
        let url = page_url("page.html", dir.path());
        assert!(url.starts_with("file:///"), "{url}");
        assert!(url.ends_with("/page.html"), "{url}");
    }

    #[test]
    fn checks_the_numbers_and_strings_it_is_given() {
        assert_eq!(bounded(None, "width", 1.0, 1024.0, 256).unwrap(), 256);
        assert_eq!(
            bounded(Some(&json!(100.4)), "width", 1.0, 1024.0, 256).unwrap(),
            100
        );
        assert_eq!(
            bounded(Some(&json!(4096)), "width", 1.0, 1024.0, 256).unwrap_err(),
            "width must be a number from 1 to 1024"
        );
        assert_eq!(
            bounded(Some(&json!("9")), "width", 1.0, 1024.0, 256).unwrap_err(),
            "width must be a number from 1 to 1024"
        );
        assert_eq!(
            str_arg(Some(&json!("  ")), "url").unwrap_err(),
            "url must be a non-empty string"
        );
        assert_eq!(
            str_arg(None, "url").unwrap_err(),
            "url must be a non-empty string"
        );
        assert!(numbers(&json!([1, "a"]), "times").is_err());
    }

    #[tokio::test]
    async fn says_so_when_there_is_no_browser_to_run() {
        let tools = no_browser();
        let error = tools
            .run("open_page", &args(json!({ "url": "localhost:5173" })))
            .await
            .unwrap_err();
        assert!(
            error.contains("No Chrome, Edge or Chromium was found"),
            "{error}"
        );
        let error = tools.run("render_shader", &args(json!({ "fragment": "void mainImage(out vec4 c, in vec2 p) { c = vec4(1.0); }" }))).await.unwrap_err();
        assert!(error.contains("AI_BRIDGE_BROWSER"), "{error}");
    }

    #[tokio::test]
    async fn asks_for_open_page_before_the_page_tools() {
        let tools = no_browser();
        for name in [
            "page_layout",
            "page_screenshot",
            "page_console",
            "page_evaluate",
            "page_click",
            "page_type",
        ] {
            let error = tools
                .run(
                    name,
                    &args(json!({ "expression": "1", "target": "e1", "text": "x" })),
                )
                .await
                .unwrap_err();
            assert_eq!(error, "No page is open. Call open_page first.", "{name}");
        }
    }

    #[tokio::test]
    async fn checks_shader_arguments_before_starting_a_browser() {
        let tools = WebTools::new(WebToolsOptions {
            find_browser: Arc::new(|| panic!("should not be called")),
            ..Default::default()
        });
        let run = |a: Value| {
            let tools = &tools;
            async move { tools.run("render_shader", &args(a)).await.unwrap_err() }
        };
        assert_eq!(
            run(json!({ "fragment": "x", "times": [0, 1, 2, 3, 4, 5, 6, 7, 8] })).await,
            "times must hold 1 to 8 numbers"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "times": [] })).await,
            "times must hold 1 to 8 numbers"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "width": 4096 })).await,
            "width must be a number from 1 to 1024"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "uniforms": { "uColor": "red" } })).await,
            "uniforms.uColor must be an array of numbers"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "uniforms": [1] })).await,
            "uniforms must be an object of name: value"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "mouse": [1] })).await,
            "mouse must be [x, y]"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "samples": [[1]] })).await,
            "each sample must be [x, y]"
        );
        assert_eq!(
            run(json!({ "fragment": "x", "samples": 5 })).await,
            "samples must be an array of numbers"
        );
        assert_eq!(
            run(json!({ "fragment": "x".repeat(200_001) })).await,
            "fragment is longer than 200000 characters"
        );
        assert_eq!(run(json!({})).await, "fragment must be a non-empty string");
    }

    #[tokio::test]
    async fn lists_every_tool_it_answers() {
        let names: Vec<String> = tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "open_page",
                "page_layout",
                "page_screenshot",
                "page_click",
                "page_type",
                "page_evaluate",
                "page_console",
                "render_shader"
            ]
        );
        assert_eq!(no_browser().name(), "ai-bridge-web");
        assert_eq!(
            no_browser().run("nope", &Args::new()).await.unwrap_err(),
            "Unknown tool: nope"
        );
    }

    #[test]
    fn the_text_mode_changes_only_two_descriptions() {
        let plain = no_browser().tools();
        let text_mode = WebTools::new(WebToolsOptions {
            text_screenshots: true,
            find_browser: Arc::new(|| None),
            ..Default::default()
        })
        .tools();
        for (a, b) in plain.iter().zip(&text_mode) {
            match a["name"].as_str().unwrap() {
                "page_screenshot" => assert!(b["description"].as_str().unwrap().starts_with(
                    "Capture the open page, or one element of it, and describe the picture in text"
                )),
                "render_shader" => {
                    assert!(b["description"]
                        .as_str()
                        .unwrap()
                        .starts_with(a["description"].as_str().unwrap()));
                    assert!(b["description"]
                        .as_str()
                        .unwrap()
                        .ends_with("its shapes with their positions, and its colors."));
                }
                _ => assert_eq!(a, b),
            }
        }
    }
}
