//! Keeps the machine from going to sleep on its own while the agent works, and with `keepScreenAwake`
//! the display on and the screen unlocked (`Host::set_keep_awake`).
//!
//! [`Awake::Computer`] holds off only sleep from being idle: the display may still turn off and the
//! screen lock. [`Awake::Screen`] also keeps the display on, and on Windows looks at the time since
//! the last input every [`LOOK_EVERY`]: after [`NUDGE_AFTER`] without any it sends a pointer move of
//! zero pixels, so the screen saver and the idle lock (a policy's "machine inactivity limit"
//! included) count from there. The pointer does not move and no key reaches any program. The user's
//! own choice to sleep, shut down, close the lid or lock the screen is theirs on every system.

use ai_bridge_core::host::Awake;
use std::sync::Mutex;
#[cfg(windows)]
use std::time::Duration;

/// How often a screen hold looks at the time since the last input.
#[cfg(windows)]
const LOOK_EVERY: Duration = Duration::from_secs(20);
/// Input older than this is followed by a nudge. With [`LOOK_EVERY`] the screen is never idle for a
/// full minute, the shortest wait Windows offers for a screen saver.
#[cfg(windows)]
const NUDGE_AFTER: Duration = Duration::from_secs(30);

/// Holds the request for as long as it lives. Dropping it lets the machine sleep again.
#[cfg(windows)]
struct Hold {
    _release: std::sync::mpsc::Sender<()>,
}

#[cfg(windows)]
fn hold(screen: bool) -> Option<Hold> {
    use std::sync::mpsc::RecvTimeoutError;
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    let (release, released) = std::sync::mpsc::channel::<()>();
    let flags = if screen {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    };
    // The state belongs to the thread that set it, and tokio's threads come and go.
    std::thread::Builder::new()
        .name("keep-awake".into())
        .spawn(move || {
            // SAFETY: takes flags only and touches this thread's state.
            unsafe { SetThreadExecutionState(flags) };
            if screen {
                // Dropping the hold drops the sender, which ends the wait at once.
                while let Err(RecvTimeoutError::Timeout) = released.recv_timeout(LOOK_EVERY) {
                    if idle_for().is_some_and(|idle| idle >= NUDGE_AFTER) {
                        nudge();
                    }
                }
            } else {
                let _ = released.recv();
            }
            // SAFETY: as above.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        })
        .map_err(|error| tracing::warn!(%error, "could not keep the machine awake"))
        .ok()?;
    Some(Hold { _release: release })
}

/// How long ago the last input of this session came, the user's or a nudge.
#[cfg(windows)]
fn idle_for() -> Option<Duration> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a valid LASTINPUTINFO with its size set, and it outlives the call.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: takes nothing. Both counts wrap after 49.7 days, and the difference survives that.
    let now = unsafe { GetTickCount() };
    Some(Duration::from_millis(u64::from(
        now.wrapping_sub(info.dwTime),
    )))
}

/// A pointer move of zero pixels: input to the system, a move to nobody. It fails while the screen is
/// already locked, or a program running as administrator has the focus; the next look tries again.
#[cfg(windows)]
fn nudge() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT,
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // SAFETY: one valid mouse input of the size given.
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if sent != 1 {
        tracing::debug!("the screen could not be kept awake this time");
    }
}

#[cfg(not(windows))]
struct Hold(Vec<std::process::Child>);

#[cfg(not(windows))]
impl Drop for Hold {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Helpers the system ships, tied to this process so that a crash does not leave them holding.
#[cfg(not(windows))]
fn hold(screen: bool) -> Option<Hold> {
    use std::process::{Command, Stdio};
    let pid = std::process::id().to_string();
    let follow = |mut command: Command| {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| tracing::warn!(%error, "could not keep the machine awake"))
            .ok()
    };
    // `tail` ends with this process, and the helper's hold with it.
    let until_this_ends = ["tail", &format!("--pid={pid}"), "-f", "/dev/null"].map(String::from);
    let mut children = Vec::new();
    if cfg!(target_os = "macos") {
        let mut command = Command::new("caffeinate");
        // -d: the display stays on, which also keeps the screen saver and its lock away.
        command.args(if screen {
            &["-d", "-i"][..]
        } else {
            &["-i"][..]
        });
        command.args(["-w", &pid]);
        children.extend(follow(command));
    } else {
        let mut command = Command::new("systemd-inhibit");
        command.args([
            "--what=idle:sleep",
            "--who=AI Bridge",
            "--why=An agent turn is running",
            "--mode=block",
        ]);
        command.args(&until_this_ends);
        children.extend(follow(command));
        if screen {
            // GNOME's own idle: what dims, blanks and locks the screen there.
            let mut command = Command::new("gnome-session-inhibit");
            command.args([
                "--inhibit",
                "idle",
                "--app-id",
                "ai-bridge",
                "--reason",
                "An agent turn is running",
            ]);
            command.args(&until_this_ends);
            children.extend(follow(command));
        }
    }
    (!children.is_empty()).then_some(Hold(children))
}

#[derive(Default)]
pub struct KeepAwake(Mutex<Option<(Awake, Hold)>>);

impl KeepAwake {
    pub fn set(&self, awake: Awake) {
        let mut holding = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let screen = match awake {
            Awake::Off => {
                holding.take();
                return;
            }
            Awake::Computer => false,
            Awake::Screen => true,
        };
        if holding.as_ref().is_some_and(|(held, _)| *held == awake) {
            return;
        }
        // The new hold is in place before the old one lets go, so there is no moment without one.
        let next = hold(screen).map(|hold| (awake, hold));
        *holding = next;
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_screen_is_never_idle_for_the_shortest_screen_saver_wait() {
        assert!(NUDGE_AFTER + LOOK_EVERY < Duration::from_secs(60));
        assert!(
            NUDGE_AFTER >= LOOK_EVERY,
            "no nudge while someone is at the keys"
        );
    }

    #[test]
    fn the_time_since_the_last_input_is_known() {
        let idle = idle_for().expect("this session has a last input");
        assert!(idle < Duration::from_secs(60 * 60 * 24 * 50));
    }

    #[test]
    fn a_screen_hold_and_a_computer_hold_replace_each_other_and_end() {
        let awake = KeepAwake::default();
        let held = |awake: &KeepAwake| awake.0.lock().unwrap().as_ref().map(|(held, _)| *held);
        awake.set(Awake::Computer);
        assert_eq!(held(&awake), Some(Awake::Computer));
        awake.set(Awake::Screen);
        assert_eq!(held(&awake), Some(Awake::Screen));
        awake.set(Awake::Off);
        assert_eq!(held(&awake), None);
    }
}
