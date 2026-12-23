//! macOS and Linux: the external commands of the Node code.
//!
//! Ports `backend/src/agent-tools/computer-use/posix-driver.ts`. Only the Windows driver was moved to
//! direct system calls; these two keep driving the platform's own tools, as the milestone asks.
// The Windows build compiles both and constructs neither.
#![cfg_attr(windows, allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Stdio;

use async_trait::async_trait;
use base64::Engine;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::driver::{fit_inside, Driver, DriverResult, MouseButton, ScreenSize, Screenshot, PNG};

/// Runs a command to the end; its stdout, or the message of its failure.
async fn run(command: &str, args: &[String]) -> DriverResult<String> {
    run_with_input(command, args, None).await
}

async fn run_with_input(
    command: &str,
    args: &[String],
    input: Option<&str>,
) -> DriverResult<String> {
    let mut child = Command::new(command)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                format!("{command} is not installed")
            } else {
                error.to_string()
            }
        })?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes()).await;
    }
    let output = child
        .wait_with_output()
        .await
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let said = stderr.trim();
        Err(if said.is_empty() {
            format!("{command} exited with {}", output.status)
        } else {
            said.to_string()
        })
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// A scratch folder removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn create() -> DriverResult<Self> {
        let path =
            std::env::temp_dir().join(format!("ai-bridge-cu-{}", uuid::Uuid::new_v4().simple()));
        // The screenshots in it are the owner's alone.
        crate::private_dir::create_private_dir_all(&path).map_err(|error| error.to_string())?;
        Ok(Self(path))
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_base64(path: &Path) -> DriverResult<String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn json_string(text: &str) -> String {
    crate::jsfmt::json_string(text)
}

// --- macOS ----------------------------------------------------------------------------------------

/// macOS: `screencapture` for pixels, JXA (osascript -l JavaScript) with the CoreGraphics bridge for the
/// mouse and System Events for the keyboard. Coordinates are points, the unit CGEvent uses. Needs Screen
/// Recording and Accessibility permission for the app that launched the backend.
fn mac_key_code(key: &str) -> Option<u32> {
    Some(match key {
        "enter" => 36,
        "tab" => 48,
        "space" => 49,
        "backspace" => 51,
        "escape" => 53,
        "delete" => 117,
        "home" => 115,
        "end" => 119,
        "pageup" => 116,
        "pagedown" => 121,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        "f1" => 122,
        "f2" => 120,
        "f3" => 99,
        "f4" => 118,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f8" => 100,
        "f9" => 101,
        "f10" => 109,
        "f11" => 103,
        "f12" => 111,
        _ => return None,
    })
}

fn mac_modifier(key: &str) -> Option<&'static str> {
    Some(match key {
        "ctrl" => "control down",
        "shift" => "shift down",
        "alt" => "option down",
        "meta" => "command down",
        _ => return None,
    })
}

pub struct MacDriver;

impl MacDriver {
    async fn jxa(&self, script: &str) -> DriverResult<String> {
        run("osascript", &strings(&["-l", "JavaScript", "-e", script])).await
    }

    async fn mouse_event(&self, event: &str, button: &str, click_state: u32) -> DriverResult<()> {
        self.jxa(&format!(
            "ObjC.import('CoreGraphics');
      var p = $.CGEventGetLocation($.CGEventCreate(null));
      var e = $.CGEventCreateMouseEvent(null, $.{event}, p, $.{button});
      $.CGEventSetIntegerValueField(e, $.kCGMouseEventClickState, {click_state});
      $.CGEventPost($.kCGHIDEventTap, e);"
        ))
        .await?;
        Ok(())
    }

    async fn button(&self, button: MouseButton, down: bool, click_state: u32) -> DriverResult<()> {
        let (press, release, which) = match button {
            MouseButton::Left => (
                "kCGEventLeftMouseDown",
                "kCGEventLeftMouseUp",
                "kCGMouseButtonLeft",
            ),
            MouseButton::Right => (
                "kCGEventRightMouseDown",
                "kCGEventRightMouseUp",
                "kCGMouseButtonRight",
            ),
            MouseButton::Middle => (
                "kCGEventOtherMouseDown",
                "kCGEventOtherMouseUp",
                "kCGMouseButtonCenter",
            ),
        };
        self.mouse_event(if down { press } else { release }, which, click_state)
            .await
    }
}

#[async_trait]
impl Driver for MacDriver {
    async fn screen_size(&self) -> DriverResult<ScreenSize> {
        let out = self
            .jxa("ObjC.import('AppKit'); var f = $.NSScreen.mainScreen.frame; JSON.stringify({w: f.size.width, h: f.size.height})")
            .await?;
        let size: serde_json::Value =
            serde_json::from_str(out.trim()).map_err(|error| error.to_string())?;
        let part = |key: &str| crate::jsfmt::js_round(size[key].as_f64().unwrap_or(0.0)) as i64;
        Ok(ScreenSize {
            width: part("w"),
            height: part("h"),
        })
    }

    async fn screenshot(&self, max_width: i64, max_height: i64) -> DriverResult<Screenshot> {
        let target = fit_inside(self.screen_size().await?, max_width, max_height);
        let dir = TempDir::create()?;
        let raw = dir.join("raw.png");
        let scaled = dir.join("scaled.png");
        run(
            "screencapture",
            &strings(&["-x", "-m", "-t", "png", &raw.to_string_lossy()]),
        )
        .await?;
        run(
            "sips",
            &strings(&[
                "-z",
                &target.height.to_string(),
                &target.width.to_string(),
                &raw.to_string_lossy(),
                "--out",
                &scaled.to_string_lossy(),
            ]),
        )
        .await?;
        Ok(Screenshot {
            data: read_base64(&scaled)?,
            width: target.width,
            height: target.height,
            mime: PNG,
        })
    }

    async fn cursor_position(&self) -> DriverResult<(i64, i64)> {
        let out = self
            .jxa("ObjC.import('CoreGraphics'); var p = $.CGEventGetLocation($.CGEventCreate(null)); JSON.stringify({x: p.x, y: p.y})")
            .await?;
        let p: serde_json::Value =
            serde_json::from_str(out.trim()).map_err(|error| error.to_string())?;
        let part = |key: &str| crate::jsfmt::js_round(p[key].as_f64().unwrap_or(0.0)) as i64;
        Ok((part("x"), part("y")))
    }

    async fn move_mouse(&self, x: i64, y: i64) -> DriverResult<()> {
        self.jxa(&format!(
            "ObjC.import('CoreGraphics');
      $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, $.kCGEventMouseMoved, $.CGPointMake({x}, {y}), $.kCGMouseButtonLeft));"
        ))
        .await?;
        Ok(())
    }

    async fn click(
        &self,
        button: MouseButton,
        count: u32,
        modifiers: &[String],
    ) -> DriverResult<()> {
        if !modifiers.is_empty() {
            return Err("Modifier clicks are not supported on macOS yet.".to_string());
        }
        for i in 1..=count {
            self.button(button, true, i).await?;
            self.button(button, false, i).await?;
        }
        Ok(())
    }

    async fn mouse_button(&self, button: MouseButton, down: bool) -> DriverResult<()> {
        self.button(button, down, 1).await
    }

    async fn scroll(&self, dx: i64, dy: i64) -> DriverResult<()> {
        self.jxa(&format!(
            "ObjC.import('CoreGraphics');
      $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateScrollWheelEvent(null, $.kCGScrollEventUnitLine, 2, {}, {}));",
            -dy, -dx
        ))
        .await?;
        Ok(())
    }

    async fn type_text(&self, text: &str) -> DriverResult<()> {
        self.jxa(&format!(
            "Application('System Events').keystroke({})",
            json_string(text)
        ))
        .await?;
        Ok(())
    }

    async fn press_keys(&self, keys: &[String]) -> DriverResult<()> {
        let using: Vec<&str> = keys.iter().filter_map(|k| mac_modifier(k)).collect();
        let main: Vec<&String> = keys.iter().filter(|k| mac_modifier(k).is_none()).collect();
        if main.len() != 1 {
            return Err("Press one key, optionally with modifiers (e.g. cmd+c).".to_string());
        }
        let key = main[0];
        let opts = if using.is_empty() {
            String::new()
        } else {
            format!(
                ", {{using: {}}}",
                serde_json::to_string(&using).unwrap_or_default()
            )
        };
        if let Some(code) = mac_key_code(key) {
            self.jxa(&format!(
                "Application('System Events').keyCode({code}{opts})"
            ))
            .await?;
        } else if key.chars().count() == 1 {
            self.jxa(&format!(
                "Application('System Events').keystroke({}{opts})",
                json_string(key)
            ))
            .await?;
        } else {
            return Err(format!("Unknown key: {key}"));
        }
        Ok(())
    }
}

// --- Linux ----------------------------------------------------------------------------------------

/// Linux (X11): xdotool for input, and the first screenshot tool found among ImageMagick's `import`,
/// `gnome-screenshot` and `grim` (Wayland). Scaling uses ImageMagick when present; without it the
/// screenshot is sent at full size.
fn xdotool_key(key: &str) -> String {
    match key {
        "enter" => "Return",
        "tab" => "Tab",
        "escape" => "Escape",
        "backspace" => "BackSpace",
        "delete" => "Delete",
        "space" => "space",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Prior",
        "pagedown" => "Next",
        "insert" => "Insert",
        "ctrl" => "ctrl",
        "shift" => "shift",
        "alt" => "alt",
        "meta" => "super",
        other => other,
    }
    .to_string()
}

fn xdotool_button(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "1",
        MouseButton::Middle => "2",
        MouseButton::Right => "3",
    }
}

pub struct LinuxDriver;

#[async_trait]
impl Driver for LinuxDriver {
    async fn screen_size(&self) -> DriverResult<ScreenSize> {
        let out = run("xdotool", &strings(&["getdisplaygeometry"])).await?;
        let mut numbers = out
            .split_whitespace()
            .map(|n| n.parse::<i64>().unwrap_or(0));
        Ok(ScreenSize {
            width: numbers.next().unwrap_or(0),
            height: numbers.next().unwrap_or(0),
        })
    }

    async fn screenshot(&self, max_width: i64, max_height: i64) -> DriverResult<Screenshot> {
        let screen = self.screen_size().await?;
        let target = fit_inside(screen, max_width, max_height);
        let dir = TempDir::create()?;
        let raw = dir.join("raw.png");
        let raw_text = raw.to_string_lossy().into_owned();
        let attempts: [(&str, Vec<String>); 3] = [
            ("import", strings(&["-window", "root", &raw_text])),
            ("gnome-screenshot", strings(&["-f", &raw_text])),
            ("grim", strings(&[&raw_text])),
        ];
        let mut captured = false;
        for (command, args) in &attempts {
            if run(command, args).await.is_ok() {
                captured = true;
                break;
            }
        }
        if !captured {
            return Err(
                "No screenshot tool found. Install ImageMagick (import), gnome-screenshot or grim."
                    .to_string(),
            );
        }
        let scaled = dir.join("scaled.png");
        let resized = run(
            "convert",
            &strings(&[
                &raw_text,
                "-resize",
                &format!("{}x{}!", target.width, target.height),
                &scaled.to_string_lossy(),
            ]),
        )
        .await;
        match resized {
            Ok(_) => Ok(Screenshot {
                data: read_base64(&scaled)?,
                width: target.width,
                height: target.height,
                mime: PNG,
            }),
            Err(_) => Ok(Screenshot {
                data: read_base64(&raw)?,
                width: screen.width,
                height: screen.height,
                mime: PNG,
            }),
        }
    }

    async fn cursor_position(&self) -> DriverResult<(i64, i64)> {
        let out = run("xdotool", &strings(&["getmouselocation", "--shell"])).await?;
        let read = |key: &str| -> i64 {
            out.lines()
                .find_map(|line| line.trim().strip_prefix(key))
                .and_then(|rest| rest.trim_start_matches('=').trim().parse().ok())
                .unwrap_or(0)
        };
        Ok((read("X"), read("Y")))
    }

    async fn move_mouse(&self, x: i64, y: i64) -> DriverResult<()> {
        run(
            "xdotool",
            &strings(&["mousemove", &x.to_string(), &y.to_string()]),
        )
        .await?;
        Ok(())
    }

    async fn click(
        &self,
        button: MouseButton,
        count: u32,
        modifiers: &[String],
    ) -> DriverResult<()> {
        let mods: Vec<String> = modifiers.iter().map(|m| xdotool_key(m)).collect();
        for m in &mods {
            run("xdotool", &strings(&["keydown", m])).await?;
        }
        let clicked = run(
            "xdotool",
            &strings(&[
                "click",
                "--repeat",
                &count.to_string(),
                xdotool_button(button),
            ]),
        )
        .await;
        for m in mods.iter().rev() {
            let _ = run("xdotool", &strings(&["keyup", m])).await;
        }
        clicked.map(|_| ())
    }

    async fn mouse_button(&self, button: MouseButton, down: bool) -> DriverResult<()> {
        run(
            "xdotool",
            &strings(&[
                if down { "mousedown" } else { "mouseup" },
                xdotool_button(button),
            ]),
        )
        .await?;
        Ok(())
    }

    async fn scroll(&self, dx: i64, dy: i64) -> DriverResult<()> {
        if dy != 0 {
            run(
                "xdotool",
                &strings(&[
                    "click",
                    "--repeat",
                    &dy.abs().to_string(),
                    if dy > 0 { "5" } else { "4" },
                ]),
            )
            .await?;
        }
        if dx != 0 {
            run(
                "xdotool",
                &strings(&[
                    "click",
                    "--repeat",
                    &dx.abs().to_string(),
                    if dx > 0 { "7" } else { "6" },
                ]),
            )
            .await?;
        }
        Ok(())
    }

    async fn type_text(&self, text: &str) -> DriverResult<()> {
        run("xdotool", &strings(&["type", "--delay", "5", "--", text])).await?;
        Ok(())
    }

    async fn press_keys(&self, keys: &[String]) -> DriverResult<()> {
        let combo = keys
            .iter()
            .map(|k| xdotool_key(k))
            .collect::<Vec<_>>()
            .join("+");
        run("xdotool", &strings(&["key", "--", &combo])).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_keys_for_xdotool_and_system_events() {
        assert_eq!(xdotool_key("enter"), "Return");
        assert_eq!(xdotool_key("meta"), "super");
        assert_eq!(xdotool_key("f5"), "f5");
        assert_eq!(mac_key_code("enter"), Some(36));
        assert_eq!(mac_key_code("f12"), Some(111));
        assert_eq!(mac_key_code("q"), None);
        assert_eq!(mac_modifier("meta"), Some("command down"));
        assert_eq!(mac_modifier("a"), None);
    }

    #[tokio::test]
    async fn a_missing_program_is_named_in_the_error() {
        let err = run("ai-bridge-no-such-program", &[]).await.unwrap_err();
        assert_eq!(err, "ai-bridge-no-such-program is not installed");
    }
}
