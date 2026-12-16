//! The OS side of computer use: one small interface, one implementation per platform.
//!
//! Ports `backend/src/agent-tools/computer-use/driver.ts`. Coordinates here are always the screen's own
//! (physical pixels on Windows and Linux, points on macOS); scaling to and from the screenshot the model
//! sees happens in the server ([`super::server`]), in one place.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::jsfmt::js_round;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    /// PNG, base64.
    pub data: String,
    /// Size of the image the model sees.
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenSize {
    pub width: i64,
    pub height: i64,
}

/// A rectangle in screen coordinates: its top-left corner and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

impl Rect {
    pub fn new(x: i64, y: i64, width: i64, height: i64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn right(&self) -> i64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i64 {
        self.y + self.height
    }

    pub fn contains(&self, x: i64, y: i64) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// Whether `other` lies wholly inside this one.
    pub fn covers(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    pub fn center(&self) -> (i64, i64) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    /// The part both share, if any.
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    pub fn size(&self) -> ScreenSize {
        ScreenSize {
            width: self.width,
            height: self.height,
        }
    }
}

/// Where a control of a snapshot is now ([`Driver::locate`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// Its visible part, in screen coordinates.
    pub rect: Rect,
    /// The title of a window that lies over its middle, when one does.
    pub covered_by: Option<String>,
}

/// Where switch_window puts a window, in screen coordinates: its top-left corner, its size, both or
/// neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Placement {
    pub position: Option<(i64, i64)>,
    pub size: Option<(i64, i64)>,
}

/// Said by the snapshot tools on a platform that has no reader for them.
pub const NO_DESKTOP_READER: &str =
    "snapshot, open_app, switch_window and wait_for need Windows UI Automation.";

/// The window window_layout reads: by a part of its title, by process id, or else the foreground one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowQuery {
    pub title: Option<String>,
    pub pid: Option<u64>,
    pub max_elements: usize,
    /// How long to walk the tree before stopping with what was read so far.
    pub budget_ms: u64,
}

/// Errors are the message the model reads.
pub type DriverResult<T> = Result<T, String>;

#[async_trait]
pub trait Driver: Send + Sync {
    async fn screen_size(&self) -> DriverResult<ScreenSize>;

    /// Whether [`Driver::window_tree`] works on this platform (window-layout.ts checks and describes the
    /// tree). False on the platforms that have no reader yet.
    fn has_window_tree(&self) -> bool {
        false
    }

    async fn list_controls(&self) -> DriverResult<super::controls::Snapshot> {
        Err("Control targeting requires Windows UI Automation.".into())
    }

    async fn control_step(
        &self,
        _window: &super::controls::Window,
        _target: &super::controls::Target,
        _action: &super::controls::Action,
    ) -> DriverResult<()> {
        Err("Control targeting requires Windows UI Automation.".into())
    }

    /// A step of the agent: the user should see that it has the computer. Only Windows draws this so far.
    fn show_agent_in_control(&self) {}

    /// A window's UI tree as the platform's reader reports it, in screen coordinates.
    async fn window_tree(&self, _query: &WindowQuery) -> DriverResult<Value> {
        Err("window_layout is not supported on this platform yet.".to_string())
    }

    /// The displays in screen coordinates, the primary first. The primary screen alone where the
    /// platform cannot tell more.
    async fn displays(&self) -> DriverResult<Vec<Rect>> {
        let screen = self.screen_size().await?;
        Ok(vec![Rect::new(0, 0, screen.width, screen.height)])
    }

    /// A PNG of `area` (screen coordinates), scaled to fit inside max_width x max_height. Only the
    /// primary screen where the platform has nothing else.
    async fn screenshot_area(
        &self,
        area: Rect,
        max_width: i64,
        max_height: i64,
    ) -> DriverResult<Screenshot> {
        let screen = self.screen_size().await?;
        if area == Rect::new(0, 0, screen.width, screen.height) {
            self.screenshot(max_width, max_height).await
        } else {
            Err("Only the primary display can be captured on this platform.".to_string())
        }
    }

    /// The controls of the windows on the screen (the snapshot tool).
    async fn desktop(
        &self,
        _query: &super::desktop::DesktopQuery,
    ) -> DriverResult<super::desktop::DesktopSnapshot> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// Where a control of a snapshot is now. `Ok(None)` when that could not be checked in time, so
    /// the snapshot's own position stands; `Err` when it is gone.
    async fn locate(
        &self,
        _window: &super::desktop::DesktopWindow,
        _element: &super::desktop::Element,
    ) -> DriverResult<Option<Located>> {
        Ok(None)
    }

    /// The value a control of a snapshot shows now, when it has one.
    async fn read_value(
        &self,
        _window: &super::desktop::DesktopWindow,
        _element: &super::desktop::Element,
    ) -> DriverResult<Option<String>> {
        Ok(None)
    }

    /// A PNG of one window of a snapshot as it draws itself, even where other windows cover it,
    /// scaled to fit inside max_width x max_height.
    async fn window_picture(
        &self,
        _window: &super::desktop::DesktopWindow,
        _max_width: i64,
        _max_height: i64,
    ) -> DriverResult<Screenshot> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// Acts on a control of a snapshot through the platform's accessibility, without the mouse or
    /// the keyboard and without bringing its window to the front.
    async fn background(
        &self,
        _window: &super::desktop::DesktopWindow,
        _element: &super::desktop::Element,
        _action: &super::background::Background,
    ) -> DriverResult<super::background::Done> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// Lists a menu of a window's classic menu bar, or chooses a command of it, without opening it.
    /// Answers the window's title too.
    async fn window_menu(
        &self,
        _query: &WindowQuery,
        _path: &[String],
    ) -> DriverResult<(String, super::background::MenuAnswer)> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// The title and process id of the window in front.
    async fn foreground(&self) -> DriverResult<(String, u32)> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// Opens an installed app by name and says what came up.
    async fn open_app(&self, _name: &str) -> DriverResult<String> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// Brings a window to the front and, with a placement, moves or resizes it.
    async fn switch_window(
        &self,
        _query: &WindowQuery,
        _placement: Placement,
    ) -> DriverResult<String> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// How long ago someone other than this program last used the mouse or keyboard, when the
    /// platform can tell.
    fn user_input_age(&self) -> Option<std::time::Duration> {
        None
    }

    /// Whether the screen is locked. Then the mouse, the keyboard and a capture of the display reach
    /// nothing, while the windows behind the lock screen still answer accessibility and draw
    /// themselves. False where the platform cannot tell.
    fn screen_locked(&self) -> bool {
        false
    }

    /// A PNG of the primary screen, scaled to fit inside max_width x max_height.
    async fn screenshot(&self, max_width: i64, max_height: i64) -> DriverResult<Screenshot>;
    async fn cursor_position(&self) -> DriverResult<(i64, i64)>;
    async fn move_mouse(&self, x: i64, y: i64) -> DriverResult<()>;
    async fn click(
        &self,
        button: MouseButton,
        count: u32,
        modifiers: &[String],
    ) -> DriverResult<()>;
    async fn mouse_button(&self, button: MouseButton, down: bool) -> DriverResult<()>;
    async fn scroll(&self, dx: i64, dy: i64) -> DriverResult<()>;
    async fn type_text(&self, text: &str) -> DriverResult<()>;
    /// A combination such as `ctrl+shift+t`, pressed and released in order.
    async fn press_keys(&self, keys: &[String]) -> DriverResult<()>;
    fn close(&self) {}
}

/// Fit a screen inside the box the screenshot is scaled to, never enlarging it.
pub fn fit_inside(screen: ScreenSize, max_width: i64, max_height: i64) -> ScreenSize {
    let ratio = f64::min(
        1.0,
        f64::min(
            max_width as f64 / screen.width as f64,
            max_height as f64 / screen.height as f64,
        ),
    );
    ScreenSize {
        width: (js_round(screen.width as f64 * ratio) as i64).max(1),
        height: (js_round(screen.height as f64 * ratio) as i64).max(1),
    }
}

/// Split `ctrl+shift+t` / `Ctrl + T` into normalized key names.
pub fn parse_key_combo(combo: &str) -> Vec<String> {
    combo
        .split('+')
        .map(|k| k.trim().to_lowercase())
        .filter(|k| !k.is_empty())
        .map(|k| key_alias(&k).map_or(k, str::to_string))
        .collect()
}

fn key_alias(key: &str) -> Option<&'static str> {
    Some(match key {
        "control" => "ctrl",
        "cmd" | "command" | "super" | "win" | "windows" => "meta",
        "option" => "alt",
        "return" => "enter",
        "esc" => "escape",
        "del" => "delete",
        "pgup" | "page_up" => "pageup",
        "pgdn" | "page_down" => "pagedown",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "backspace" => "backspace",
        " " | "spacebar" => "space",
        _ => return None,
    })
}

/// Windows virtual-key codes by key name (`win-driver.ts`'s `virtualKey`): the named keys, a letter, a
/// digit, or F1-F24.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn virtual_key(name: &str) -> Option<u16> {
    let named = match name {
        "enter" => 0x0d,
        "tab" => 0x09,
        "escape" => 0x1b,
        "backspace" => 0x08,
        "delete" => 0x2e,
        "space" => 0x20,
        "insert" => 0x2d,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "ctrl" => 0x11,
        "shift" => 0x10,
        "alt" => 0x12,
        "meta" => 0x5b,
        "capslock" => 0x14,
        "printscreen" => 0x2c,
        "menu" => 0x5d,
        "minus" | "-" => 0xbd,
        "equal" | "=" => 0xbb,
        "comma" | "," => 0xbc,
        "period" | "." => 0xbe,
        "slash" | "/" => 0xbf,
        "semicolon" | ";" => 0xba,
        "quote" | "'" => 0xde,
        "bracketleft" | "[" => 0xdb,
        "bracketright" | "]" => 0xdd,
        "backslash" | "\\" => 0xdc,
        "grave" | "`" => 0xc0,
        _ => 0,
    };
    if named != 0 {
        return Some(named);
    }
    let bytes = name.as_bytes();
    if let [b @ b'a'..=b'z'] = bytes {
        return Some(u16::from(b.to_ascii_uppercase()));
    }
    if let [b @ b'0'..=b'9'] = bytes {
        return Some(u16::from(*b));
    }
    if let Some(number) = name.strip_prefix('f') {
        if !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n @ 1..=24) = number.parse::<u16>() {
                return Some(0x6f + n);
            }
        }
    }
    None
}

pub const MODIFIERS: [&str; 4] = ["ctrl", "shift", "alt", "meta"];

pub fn is_modifier(key: &str) -> bool {
    MODIFIERS.contains(&key)
}

/// The driver of this platform.
pub fn create_driver() -> DriverResult<Arc<dyn Driver>> {
    #[cfg(windows)]
    {
        Ok(Arc::new(super::win_driver::WindowsDriver::new()?))
    }
    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") {
            Ok(Arc::new(super::posix_driver::MacDriver))
        } else {
            Ok(Arc::new(super::posix_driver::LinuxDriver))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_key_combinations() {
        assert_eq!(
            parse_key_combo("Control + Alt + Del"),
            ["ctrl", "alt", "delete"]
        );
        assert_eq!(parse_key_combo("cmd+Return"), ["meta", "enter"]);
        assert_eq!(parse_key_combo("ctrl+shift+t"), ["ctrl", "shift", "t"]);
        assert_eq!(parse_key_combo("Page_Down"), ["pagedown"]);
        assert_eq!(parse_key_combo("ArrowLeft"), ["left"]);
        assert_eq!(parse_key_combo("  +  "), Vec::<String>::new());
        assert_eq!(parse_key_combo("Spacebar"), ["space"]);
    }

    #[test]
    fn fits_a_screen_inside_the_screenshot_box_without_enlarging_it() {
        assert_eq!(
            fit_inside(
                ScreenSize {
                    width: 1920,
                    height: 1080
                },
                1280,
                800
            ),
            ScreenSize {
                width: 1280,
                height: 720
            }
        );
        assert_eq!(
            fit_inside(
                ScreenSize {
                    width: 1024,
                    height: 768
                },
                1280,
                800
            ),
            ScreenSize {
                width: 1024,
                height: 768
            }
        );
        assert_eq!(
            fit_inside(
                ScreenSize {
                    width: 1920,
                    height: 1200
                },
                1280,
                800
            ),
            ScreenSize {
                width: 1280,
                height: 800
            }
        );
        // Tall screens are limited by the height; the size never drops below one pixel.
        assert_eq!(
            fit_inside(
                ScreenSize {
                    width: 1000,
                    height: 2000
                },
                1280,
                800
            ),
            ScreenSize {
                width: 400,
                height: 800
            }
        );
        assert_eq!(
            fit_inside(
                ScreenSize {
                    width: 10_000,
                    height: 1
                },
                1280,
                800
            ),
            ScreenSize {
                width: 1280,
                height: 1
            }
        );
    }

    #[test]
    fn maps_key_names_to_windows_virtual_keys() {
        assert_eq!(virtual_key("a"), Some(0x41));
        assert_eq!(virtual_key("z"), Some(0x5a));
        assert_eq!(virtual_key("7"), Some(0x37));
        assert_eq!(virtual_key("f1"), Some(0x70));
        assert_eq!(virtual_key("f12"), Some(0x7b));
        assert_eq!(virtual_key("f24"), Some(0x87));
        assert_eq!(virtual_key("f25"), None);
        assert_eq!(virtual_key("f0"), None);
        assert_eq!(virtual_key("f01"), None);
        assert_eq!(virtual_key("enter"), Some(0x0d));
        assert_eq!(virtual_key("meta"), Some(0x5b));
        assert_eq!(virtual_key("["), Some(0xdb));
        assert_eq!(virtual_key("nonsense"), None);
        assert_eq!(virtual_key("A"), None);
        assert_eq!(virtual_key(""), None);
    }

    #[test]
    fn knows_the_modifiers() {
        assert!(["ctrl", "shift", "alt", "meta"]
            .iter()
            .all(|m| is_modifier(m)));
        assert!(!is_modifier("a"));
    }
}
