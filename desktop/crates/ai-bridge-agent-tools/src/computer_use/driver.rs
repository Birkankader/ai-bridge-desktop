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
    /// The image file, base64.
    pub data: String,
    /// Size of the image the model sees.
    pub width: i64,
    pub height: i64,
    /// Its media type: [`PNG`] or [`JPEG`].
    pub mime: &'static str,
}

pub const PNG: &str = "image/png";
pub const JPEG: &str = "image/jpeg";

/// Something drawn over the screen for the user, in screen coordinates. Clicks go through it and
/// screenshots leave it out.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: MarkShape,
    /// Words beside it, or alone ([`MarkShape::Label`]).
    pub text: Option<String>,
    /// How long it stays. `None`: until it is cleared.
    pub lasts: Option<std::time::Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MarkShape {
    /// A dot in a ring, on one place.
    Point {
        x: i64,
        y: i64,
    },
    Box(Rect),
    /// An ellipse around a rectangle.
    Circle(Rect),
    Arrow {
        from: (i64, i64),
        to: (i64, i64),
    },
    Line {
        from: (i64, i64),
        to: (i64, i64),
    },
    /// Words alone.
    Label {
        x: i64,
        y: i64,
    },
    /// A numbered badge, for the steps of an explanation.
    Number {
        x: i64,
        y: i64,
        number: u32,
    },
}

/// What a window in front is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// What the user did with the mouse or keyboard themself ([`Driver::watch_user`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserInput {
    /// A real movement, not a nudge of the desk.
    Move,
    Wheel,
    Click {
        x: i64,
        y: i64,
        button: MouseButton,
    },
    /// A key went down: its virtual-key code and, for a key that writes, what it writes.
    Key {
        vk: u16,
        text: Option<String>,
        modifiers: Vec<&'static str>,
    },
    /// Escape twice within a second: stop everything.
    EscapeTwice,
}

/// The control at a place, or the one with the keyboard.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PointedAt {
    pub role: String,
    pub name: String,
    pub automation_id: String,
    pub password: bool,
    pub enabled: bool,
    pub window: String,
    pub process: String,
    /// The value of a field, never a password's.
    pub value: Option<String>,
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

    /// A picture of `area` (screen coordinates) for the model: a JPEG where the platform makes one.
    /// `covered` are places it must not show, such as password fields: a program can be set to show
    /// what they hold.
    async fn picture(
        &self,
        area: Rect,
        max_width: i64,
        max_height: i64,
        _covered: Vec<Rect>,
    ) -> DriverResult<Screenshot> {
        self.screenshot_area(area, max_width, max_height).await
    }

    /// A grey thumbnail of `area`, [`super::changes::THUMB_WIDTH`] x [`super::changes::THUMB_HEIGHT`]
    /// bytes, to tell whether the screen changed. `Err` where the platform has none.
    async fn thumbnail(&self, _area: Rect) -> DriverResult<Vec<u8>> {
        Err("No thumbnails on this platform.".to_string())
    }

    /// Minimizes, maximizes, restores or closes the window in front. Answers with its title.
    async fn window_command(&self, _command: WindowCommand) -> DriverResult<String> {
        Err(NO_DESKTOP_READER.to_string())
    }

    /// The first of `names` that is an installed app, without starting it.
    async fn find_app(&self, _names: Vec<String>) -> Option<String> {
        None
    }

    /// The names of the installed apps.
    async fn app_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// Opens a web address or a folder of the user's with the program Windows has for it.
    async fn open_address(&self, _address: &str) -> DriverResult<()> {
        Err("Opening an address is not supported on this platform.".to_string())
    }

    /// Draws over the screen. Only Windows does so far.
    fn show_marks(&self, _marks: Vec<Mark>) {}

    fn clear_marks(&self) {}

    /// Shows voice control's own pointer on its way to a step's place, or keeps it where it is for a
    /// step at no place. Only Windows does so far.
    fn show_pointer(&self, _at: Option<(i64, i64)>) {}

    /// Lets the mouse through voice control's card to the program below until the answer is dropped;
    /// none when no card is open. Only Windows has one so far.
    fn reach_through_card(&self) -> Option<Box<dyn Send>> {
        None
    }

    /// All the text of a window, what is scrolled out of sight included: at most `most` characters,
    /// and whether there is more. Never what a password field holds.
    async fn read_words(
        &self,
        _window: &super::desktop::DesktopWindow,
        _most: usize,
    ) -> DriverResult<(String, bool)> {
        Err("The text of a window cannot be read on this system.".into())
    }

    /// The web address of the page a window shows; none when it shows no page.
    async fn page_address(
        &self,
        _window: &super::desktop::DesktopWindow,
    ) -> DriverResult<Option<String>> {
        Err("The address of a page cannot be read on this system.".into())
    }

    /// How marks look: their size, 1 being the usual one, and their colour by name.
    fn mark_style(&self, _size: f64, _colour: &str) {}

    /// Whether [`Driver::show_marks`] draws.
    fn draws_marks(&self) -> bool {
        cfg!(windows)
    }

    /// Puts a picture of `area` on the clipboard.
    async fn copy_picture(&self, _area: Rect) -> DriverResult<()> {
        Err("Copying a picture is not supported on this platform.".to_string())
    }

    /// Puts words on the clipboard.
    async fn copy_text(&self, _text: &str) -> DriverResult<()> {
        Err("Copying a text is not supported on this platform.".to_string())
    }

    /// Opens a browser with an empty profile of its own, and says what came up.
    async fn open_own_browser(&self, _address: Option<&str>) -> DriverResult<String> {
        Err("A separate browser is not supported on this platform.".to_string())
    }

    /// Whether the window at a place, or the one in front, is `window` or belongs to it: a dialog or
    /// a menu of it.
    fn is_part_of(&self, _window: usize, _place: Option<(i64, i64)>) -> bool {
        true
    }

    /// Records `area` for some seconds into an MP4 file.
    async fn record(
        &self,
        _area: Rect,
        _seconds: f64,
        _file: &std::path::Path,
    ) -> DriverResult<()> {
        Err("Recording the screen is not supported on this platform.".to_string())
    }

    /// What the user does with the mouse and keyboard from now on, this program's own input left
    /// out. `None` where the platform cannot tell. One listener at a time.
    fn watch_user(&self) -> Option<tokio::sync::mpsc::UnboundedReceiver<UserInput>> {
        None
    }

    /// Whether [`UserInput::Key`] says what a key writes, for teaching a routine.
    fn watch_text(&self, _on: bool) {}

    /// How many pixels the user's mouse moves before it counts.
    fn mouse_tolerance(&self, _pixels: i32) {}

    /// The control under a place of the screen.
    async fn element_at(&self, _x: i64, _y: i64) -> DriverResult<Option<PointedAt>> {
        Ok(None)
    }

    /// The control that has the keyboard.
    async fn focused_element(&self) -> DriverResult<Option<PointedAt>> {
        Ok(None)
    }

    /// Stops the typing under way after its current character.
    fn interrupt(&self) {}

    /// Lets go of every key and button this program may still hold.
    fn release_everything(&self) {}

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
        "browserback" => 0xa6,
        "browserforward" => 0xa7,
        "volumemute" => 0xad,
        "volumedown" => 0xae,
        "volumeup" => 0xaf,
        "medianext" => 0xb0,
        "mediaprevious" => 0xb1,
        "mediaplaypause" => 0xb3,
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
