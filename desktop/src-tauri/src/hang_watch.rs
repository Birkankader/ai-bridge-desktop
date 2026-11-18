//! What `desktop.log` says when the app stops answering, so that a freeze can be told apart
//! afterwards (a stuck window thread, a hung page, a page whose process died), and the one case the
//! app recovers from by itself.
//!
//! * [`log_sleep_and_wake`]: the system going to sleep and waking up, the usual moment a long-running
//!   app is found stuck.
//! * [`watch_main_thread`]: the window thread (Tauri's event loop, which draws every window and
//!   carries every IPC message) not answering for a while, and when it answers again.
//! * [`watch_webview`]: a window's web view process ending or hanging, as WebView2 reports it
//!   (`ProcessFailed`). A page whose own process ended is loaded again: WebView2 does not bring it
//!   back, and a window left on a dead page keeps its last picture and answers nothing. A hung page
//!   is only logged; it may finish what it is doing, and a reload sent to a hung process does not
//!   reach a new one.

use std::sync::mpsc;
use std::time::Duration;

use tauri::{AppHandle, WebviewWindow};

/// How often the window thread is asked to answer.
const PING_EVERY: Duration = Duration::from_secs(5);
/// How long the window thread may take before the log says it is stuck. Long enough that a slow
/// moment (a large window being laid out, a dialog) is not a line of its own.
const STUCK_AFTER: Duration = Duration::from_secs(10);

/// Milliseconds the machine has been awake, never counting time asleep. A wait that spans a sleep
/// is not a stuck thread: the clock the log measures with stops while the machine sleeps.
#[cfg(windows)]
fn awake_ms() -> u64 {
    let mut ticks = 0u64;
    // SAFETY: writes one u64 the call owns for its duration.
    unsafe {
        windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut ticks)
    };
    // 100-nanosecond units.
    ticks / 10_000
}

/// Elsewhere the monotonic clock already stops while the machine sleeps (Linux `CLOCK_MONOTONIC`,
/// macOS `mach_absolute_time`).
#[cfg(not(windows))]
fn awake_ms() -> u64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// What the watch of the window thread writes after one more second of waiting for an answer.
#[derive(Debug, PartialEq, Eq)]
enum Waiting {
    /// Nothing to say yet.
    Quiet,
    /// The thread has not answered for this long: say so, once.
    Stuck(u64),
}

/// Whether a wait of `waited_ms` (awake time) is worth a line, given whether one was written.
fn waiting(waited_ms: u64, already_said: bool) -> Waiting {
    if !already_said && waited_ms >= STUCK_AFTER.as_millis() as u64 {
        Waiting::Stuck(waited_ms)
    } else {
        Waiting::Quiet
    }
}

/// Asks the window thread to answer every few seconds and logs when it has not for
/// [`STUCK_AFTER`], then once more when it answers again, with how long it took. Ends when the
/// event loop is gone.
pub fn watch_main_thread(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("window-thread-watch".into())
        .spawn(move || loop {
            std::thread::sleep(PING_EVERY);
            let (answer, answered) = mpsc::channel::<()>();
            let asked = awake_ms();
            if app
                .run_on_main_thread(move || {
                    let _ = answer.send(());
                })
                .is_err()
            {
                return;
            }
            let mut said = false;
            loop {
                match answered.recv_timeout(Duration::from_secs(1)) {
                    Ok(()) => {
                        if said {
                            let seconds = (awake_ms().saturating_sub(asked)) / 1000;
                            tracing::warn!(seconds, "the window thread answers again");
                        }
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Waiting::Stuck(waited) = waiting(awake_ms().saturating_sub(asked), said)
                        {
                            said = true;
                            tracing::warn!(
                                seconds = waited / 1000,
                                "the window thread has not answered: every window is frozen until it does"
                            );
                        }
                    }
                    // The event loop ended without running the request: the app is quitting.
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the window thread is not watched");
    }
}

/// What a sleep or wake notification is called in the log, or `None` for one that is not logged.
#[cfg_attr(not(windows), allow(dead_code))]
fn power_event(kind: u32) -> Option<&'static str> {
    // PBT_APMSUSPEND, PBT_APMRESUMESUSPEND, PBT_APMRESUMEAUTOMATIC.
    match kind {
        4 => Some("the system is going to sleep"),
        7 => Some("the system woke up and the user is back"),
        18 => Some("the system woke up"),
        _ => None,
    }
}

/// Writes a line when the system goes to sleep and when it wakes. The registration lasts as long as
/// the process.
#[cfg(windows)]
pub fn log_sleep_and_wake() {
    use windows_sys::Win32::System::Power::{
        PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

    unsafe extern "system" fn on_power(
        _context: *const core::ffi::c_void,
        kind: u32,
        _setting: *const core::ffi::c_void,
    ) -> u32 {
        if let Some(what) = power_event(kind) {
            tracing::info!("{what}");
        }
        0
    }

    // The system keeps the address it was given, so the parameters live as long as the process.
    let parameters: &'static mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS =
        Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::null_mut(),
        }));
    let mut registration: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: the parameters are 'static and the callback is a plain function; the handle is written
    // into a local the call owns.
    let status = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            (parameters as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast(),
            &mut registration,
        )
    };
    if status != 0 {
        tracing::debug!(status, "sleep and wake are not logged");
    }
}

#[cfg(not(windows))]
pub fn log_sleep_and_wake() {}

/// What the app does about one `ProcessFailed` report of a window's web view.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Answer {
    /// The page's own process ended: load the page again.
    Reload,
    /// Only a line in the log.
    Log,
}

/// The name of a `COREWEBVIEW2_PROCESS_FAILED_KIND` in the log, and what is done about it.
#[cfg_attr(not(windows), allow(dead_code))]
fn process_failed(kind: i32) -> (&'static str, Answer) {
    match kind {
        0 => ("browser process exited", Answer::Log),
        1 => ("page process exited", Answer::Reload),
        2 => ("page process unresponsive", Answer::Log),
        3 => ("frame process exited", Answer::Log),
        4 => ("utility process exited", Answer::Log),
        5 => ("sandbox helper process exited", Answer::Log),
        6 => ("GPU process exited", Answer::Log),
        7 => ("plugin process exited", Answer::Log),
        8 => ("plugin broker process exited", Answer::Log),
        _ => ("unknown process exited", Answer::Log),
    }
}

/// The name of a `COREWEBVIEW2_PROCESS_FAILED_REASON` in the log.
#[cfg_attr(not(windows), allow(dead_code))]
fn failure_reason(reason: i32) -> &'static str {
    match reason {
        0 => "unexpected",
        1 => "unresponsive",
        2 => "terminated",
        3 => "crashed",
        4 => "launch failed",
        5 => "out of memory",
        6 => "profile deleted",
        _ => "unknown",
    }
}

/// Logs every process failure of the window's web view and loads the page again when its own
/// process ended. Registered once per window, right after it is built.
#[cfg(windows)]
pub fn watch_webview(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ProcessFailedEventArgs2, COREWEBVIEW2_PROCESS_FAILED_KIND,
        COREWEBVIEW2_PROCESS_FAILED_REASON,
    };
    use webview2_com::ProcessFailedEventHandler;
    use windows_core::Interface;

    let label = window.label().to_owned();
    let registered = window.with_webview(move |platform| {
        // SAFETY: COM calls on the window thread, where `with_webview` runs this.
        let core = match unsafe { platform.controller().CoreWebView2() } {
            Ok(core) => core,
            Err(error) => {
                tracing::debug!(window = %label, %error, "web view failures are not watched");
                return;
            }
        };
        let window_label = label.clone();
        let handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: reads into a local; the arguments are valid for the call.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            let (what, answer) = process_failed(kind.0);
            let (reason, exit_code) = match args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                Ok(details) => {
                    let mut reason = COREWEBVIEW2_PROCESS_FAILED_REASON::default();
                    let mut exit_code = 0i32;
                    // SAFETY: as above.
                    let reason = unsafe { details.Reason(&mut reason) }
                        .map(|()| failure_reason(reason.0))
                        .unwrap_or("unknown");
                    // SAFETY: as above.
                    let exit_code = unsafe { details.ExitCode(&mut exit_code) }
                        .map(|()| exit_code)
                        .unwrap_or_default();
                    (reason, exit_code)
                }
                Err(_) => ("unknown", 0),
            };
            match answer {
                Answer::Reload => {
                    tracing::error!(
                        window = %window_label,
                        reason,
                        exit_code,
                        "{what}: the page is loaded again"
                    );
                    if let Some(webview) = sender {
                        // SAFETY: the sender is the web view this handler belongs to, on its thread.
                        if let Err(error) = unsafe { webview.Reload() } {
                            tracing::error!(window = %window_label, %error, "the page was not loaded again");
                        }
                    }
                }
                Answer::Log => {
                    tracing::warn!(window = %window_label, reason, exit_code, "{what}");
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: registers the handler on the window's own web view, on its thread.
        if let Err(error) = unsafe { core.add_ProcessFailed(&handler, &mut token) } {
            tracing::debug!(window = %label, %error, "web view failures are not watched");
        }
    });
    if let Err(error) = registered {
        tracing::debug!(window = window.label(), %error, "web view failures are not watched");
    }
}

/// WebKit reports no process failure to the app; nothing is registered.
#[cfg(not(windows))]
pub fn watch_webview(_window: &WebviewWindow) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_page_process_ending_loads_the_page_again() {
        assert_eq!(process_failed(1), ("page process exited", Answer::Reload));
        for kind in [0, 2, 3, 4, 5, 6, 7, 8, 42] {
            assert_eq!(process_failed(kind).1, Answer::Log, "kind {kind}");
        }
        assert_eq!(process_failed(2).0, "page process unresponsive");
        assert_eq!(process_failed(42).0, "unknown process exited");
    }

    #[test]
    fn failure_reasons_have_names() {
        assert_eq!(failure_reason(5), "out of memory");
        assert_eq!(failure_reason(3), "crashed");
        assert_eq!(failure_reason(-1), "unknown");
    }

    #[test]
    fn sleep_and_wake_are_named_and_other_power_events_are_not() {
        assert_eq!(power_event(4), Some("the system is going to sleep"));
        assert_eq!(power_event(18), Some("the system woke up"));
        assert_eq!(
            power_event(7),
            Some("the system woke up and the user is back")
        );
        assert_eq!(power_event(10), None);
    }

    #[test]
    fn a_stuck_window_thread_is_said_once_and_only_after_the_limit() {
        let limit = STUCK_AFTER.as_millis() as u64;
        assert_eq!(waiting(limit - 1, false), Waiting::Quiet);
        assert_eq!(waiting(limit, false), Waiting::Stuck(limit));
        assert_eq!(waiting(limit * 3, true), Waiting::Quiet);
    }

    #[test]
    fn the_awake_clock_does_not_go_backwards() {
        let first = awake_ms();
        std::thread::sleep(Duration::from_millis(20));
        assert!(awake_ms() >= first);
    }
}
