//! Keeps the machine from going to sleep on its own while the agent works (`Host::set_keep_awake`).
//!
//! Only sleep from being idle is held off. The display may still turn off, and the user's own choice
//! to sleep, shut down or close the lid is theirs on every system.

use std::sync::Mutex;

/// Holds the request for as long as it lives. Dropping it lets the machine sleep again.
#[cfg(windows)]
struct Hold {
    _release: std::sync::mpsc::Sender<()>,
}

#[cfg(windows)]
fn hold() -> Option<Hold> {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };
    let (release, released) = std::sync::mpsc::channel::<()>();
    // The state belongs to the thread that set it, and tokio's threads come and go.
    std::thread::Builder::new()
        .name("keep-awake".into())
        .spawn(move || {
            // SAFETY: takes flags only and touches this thread's state.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            let _ = released.recv();
            // SAFETY: as above.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        })
        .map_err(|error| tracing::warn!(%error, "could not keep the machine awake"))
        .ok()?;
    Some(Hold { _release: release })
}

#[cfg(not(windows))]
struct Hold(std::process::Child);

#[cfg(not(windows))]
impl Drop for Hold {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A helper the system ships, tied to this process so that a crash does not leave it holding.
#[cfg(not(windows))]
fn hold() -> Option<Hold> {
    use std::process::{Command, Stdio};
    let pid = std::process::id().to_string();
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("caffeinate");
        command.args(["-i", "-w", &pid]);
        command
    } else {
        let mut command = Command::new("systemd-inhibit");
        command.args([
            "--what=idle:sleep",
            "--who=AI Bridge",
            "--why=An agent turn is running",
            "--mode=block",
            "tail",
            &format!("--pid={pid}"),
            "-f",
            "/dev/null",
        ]);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Hold)
        .map_err(|error| tracing::warn!(%error, "could not keep the machine awake"))
        .ok()
}

#[derive(Default)]
pub struct KeepAwake(Mutex<Option<Hold>>);

impl KeepAwake {
    pub fn set(&self, on: bool) {
        let mut holding = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !on {
            holding.take();
        } else if holding.is_none() {
            *holding = hold();
        }
    }
}
