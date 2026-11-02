//! Windows: the frame that blinks around every screen while an agent has the computer.
//!
//! A thick graphite band with rounded inner corners, a thin ivory line along its inside and a soft shadow
//! falling into the screen. Each monitor gets four windows, one per side, so that only the frame's own
//! pixels are in memory, each pixel with its own alpha; together they draw one shape.
//!
//! The windows belong to this helper process, so a turn that ends or a helper that dies takes them along,
//! whichever agent started it. Clicks go through them, they never take the focus, and screen captures
//! leave them out: the model must not see the frame in a screenshot, nor window_layout among the windows.

use std::f64::consts::TAU;
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
    GetDeviceCaps, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HGDIOBJ, HMONITOR, LOGPIXELSX,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW,
    SetWindowDisplayAffinity, SetWindowPos, ShowWindow, UpdateLayeredWindow, HWND_TOPMOST, MSG,
    PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNA, ULW_ALPHA,
    WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// The frame's window class. Two chats have two helpers, so window_layout skips it by this name.
pub(super) const CLASS_NAME: &str = "AIBridgeComputerUseFrame";
const CLASS: PCWSTR = w!("AIBridgeComputerUseFrame");

/// The logo's graphite and ivory (`WorkbenchMark`). The ivory line keeps the frame visible over a dark
/// window, where graphite alone would not show.
const GRAPHITE: [f64; 3] = [0x17 as f64, 0x1A as f64, 0x20 as f64];
const IVORY: [f64; 3] = [0xF2 as f64, 0xEB as f64, 0xDD as f64];

/// The frame's sizes at 100% display scale.
const BAND: f64 = 14.0;
const LINE: f64 = 1.5;
const SHADOW: f64 = 20.0;
/// How dark the shadow starts, right under the ivory line.
const SHADOW_STRENGTH: f64 = 0.45;

/// A step usually comes this soon after the last one, so a model thinking does not put the frame out.
/// Waiting longer means it is not acting: an approval card that stays open, or a chat that went quiet
/// with its helper still running (Claude Code keeps it between turns).
const STAYS_ON: Duration = Duration::from_secs(30);

/// One blink: from gone to fully there and back. Slow enough never to be a strobe.
const BLINK: Duration = Duration::from_millis(1200);
const FRAME_STEP: Duration = Duration::from_millis(33);
/// How often the frame goes back over a window that took the top since.
const BACK_ON_TOP: Duration = Duration::from_secs(1);

static LAST_STEP: Mutex<Option<Instant>> = Mutex::new(None);
static STEP_TAKEN: Condvar = Condvar::new();
static THREAD: Once = Once::new();

/// A step of the agent: the frame comes on, or stays on for [`STAYS_ON`] more.
pub(super) fn keep_on() {
    *LAST_STEP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    STEP_TAKEN.notify_one();
    THREAD.call_once(|| {
        std::thread::spawn(draw_while_on);
    });
}

fn is_on(last_step: Option<Instant>, now: Instant) -> bool {
    last_step.is_some_and(|step| now.saturating_duration_since(step) < STAYS_ON)
}

fn draw_while_on() {
    loop {
        drop(
            STEP_TAKEN
                .wait_while(
                    LAST_STEP.lock().unwrap_or_else(|e| e.into_inner()),
                    |step| !is_on(*step, Instant::now()),
                )
                .unwrap_or_else(|e| e.into_inner()),
        );
        let frames = Frames::open(true);
        let started = Instant::now();
        let mut on_top = started;
        while is_on(
            *LAST_STEP.lock().unwrap_or_else(|e| e.into_inner()),
            Instant::now(),
        ) {
            frames.pump();
            frames.set_alpha(alpha_at(started.elapsed()));
            if on_top.elapsed() >= BACK_ON_TOP {
                frames.bring_on_top();
                on_top = Instant::now();
            }
            std::thread::sleep(FRAME_STEP);
        }
    }
}

/// How visible the whole frame is at this moment of its blink, from none at all to full.
fn alpha_at(elapsed: Duration) -> u8 {
    let phase = elapsed.as_secs_f64() / BLINK.as_secs_f64();
    (255.0 * (0.5 - 0.5 * (phase * TAU).cos())).round() as u8
}

/// The frame's shape on one screen, in pixels.
#[derive(Clone, Copy)]
struct Shape {
    screen: (i32, i32),
    band: f64,
    line: f64,
    shadow: f64,
}

impl Shape {
    fn new(screen: (i32, i32), dpi: i32) -> Self {
        let scale = f64::from(dpi) / 96.0;
        Self {
            screen,
            band: (BAND * scale).round(),
            line: (LINE * scale).round().max(1.0),
            shadow: (SHADOW * scale).round(),
        }
    }

    /// How far the frame reaches into the screen. The corner radius is the shadow's length, so the
    /// shadow of a corner stays inside this as well, and four side windows hold the whole shape.
    fn reach(&self) -> i32 {
        (self.band + self.shadow) as i32
    }

    /// How far this pixel's middle is inside the opening of the band; negative is on the band.
    fn depth(&self, x: i32, y: i32) -> f64 {
        let radius = self.shadow;
        let half = (
            f64::from(self.screen.0) / 2.0 - self.band - radius,
            f64::from(self.screen.1) / 2.0 - self.band - radius,
        );
        let from_center = (
            (f64::from(x) + 0.5 - f64::from(self.screen.0) / 2.0).abs() - half.0,
            (f64::from(y) + 0.5 - f64::from(self.screen.1) / 2.0).abs() - half.1,
        );
        let outside = from_center.0.max(0.0).hypot(from_center.1.max(0.0));
        radius - outside - from_center.0.max(from_center.1).min(0.0)
    }

    /// This pixel as premultiplied `[b, g, r, a]`.
    fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        let depth = self.depth(x, y);
        // A half-pixel ramp on each boundary keeps the rounded corners smooth.
        let covers = |edge: f64| (edge - depth + 0.5).clamp(0.0, 1.0);
        let band = covers(0.0);
        let line = covers(self.line);
        let fade = (1.0 - (depth - self.line) / (self.shadow - self.line)).clamp(0.0, 1.0);
        let shadow = SHADOW_STRENGTH * fade * fade;
        let alpha = line + (1.0 - line) * shadow;
        // The band over the ivory, the ivory over the shadow; the shadow is graphite.
        let color = |channel: usize| {
            let solid = GRAPHITE[channel] * band + IVORY[channel] * (1.0 - band);
            solid * line + GRAPHITE[channel] * (1.0 - line) * shadow
        };
        [
            color(2).round() as u8,
            color(1).round() as u8,
            color(0).round() as u8,
            (alpha * 255.0).round() as u8,
        ]
    }

    /// The four windows, in screen pixels: `(left, top, width, height)`.
    fn sides(&self) -> [(i32, i32, i32, i32); 4] {
        let (width, height) = self.screen;
        let reach = self.reach().min(width / 2).min(height / 2);
        let between = (height - 2 * reach).max(0);
        [
            (0, 0, width, reach),
            (0, height - reach, width, reach),
            (0, reach, reach, between),
            (width - reach, reach, reach, between),
        ]
    }
}

fn system_dpi() -> i32 {
    // SAFETY: the screen device context is released.
    unsafe {
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX);
        ReleaseDC(None, dc);
        dpi
    }
}

unsafe extern "system" fn collect_monitor(
    _: HMONITOR,
    _: HDC,
    rect: *mut RECT,
    list: LPARAM,
) -> BOOL {
    // SAFETY: `monitors` passes a live Vec that outlives EnumDisplayMonitors, and Windows a live rect.
    (*(list.0 as *mut Vec<RECT>)).push(*rect);
    true.into()
}

fn monitors() -> Vec<RECT> {
    let mut rects: Vec<RECT> = Vec::new();
    // SAFETY: the callback only pushes into `rects`, which outlives the call.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut rects as *mut Vec<RECT> as isize),
        )
    };
    rects
}

unsafe extern "system" fn window_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the arguments Windows gave this procedure, passed on unchanged.
    DefWindowProcW(hwnd, message, wparam, lparam)
}

fn register_class() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        // SAFETY: a class of static names and a procedure that only calls the system's.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_procedure),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
        }
    });
}

const fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
    }
}

/// Gives a window its pixels: the part of `shape` at `side`, placed `origin` away from the monitor's.
fn paint(hwnd: HWND, shape: &Shape, side: (i32, i32, i32, i32), origin: (i32, i32)) {
    let (left, top, width, height) = side;
    // SAFETY: the bitmap's memory has width x height pixels of four bytes, and everything made here is
    // released here; the window keeps its own copy.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // A negative height asks for a top-down bitmap.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) =
            CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            let pixels = std::slice::from_raw_parts_mut(
                bits.cast::<[u8; 4]>(),
                width as usize * height as usize,
            );
            for y in 0..height {
                for x in 0..width {
                    pixels[(y * width + x) as usize] = shape.pixel(left + x, top + y);
                }
            }
            let previous = SelectObject(memory, HGDIOBJ(bitmap.0));
            let at = POINT {
                x: origin.0 + left,
                y: origin.1 + top,
            };
            let size = SIZE {
                cx: width,
                cy: height,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(screen),
                Some(&at),
                Some(&size),
                Some(memory),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend(0)),
                ULW_ALPHA,
            );
            SelectObject(memory, previous);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
    }
}

/// The frame's windows, for the monitors at the moment it came on. Used on the thread that made them.
struct Frames(Vec<HWND>);

impl Frames {
    fn open(leave_out_of_captures: bool) -> Self {
        register_class();
        let dpi = system_dpi();
        let mut windows = Vec::new();
        for monitor in monitors() {
            let shape = Shape::new(
                (monitor.right - monitor.left, monitor.bottom - monitor.top),
                dpi,
            );
            for side in shape.sides() {
                if side.2 <= 0 || side.3 <= 0 {
                    continue;
                }
                // SAFETY: a window of the class registered above, with no parent or parameter.
                let created = unsafe {
                    CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TRANSPARENT
                            | WS_EX_TOPMOST
                            | WS_EX_TOOLWINDOW
                            | WS_EX_NOACTIVATE,
                        CLASS,
                        PCWSTR::null(),
                        WS_POPUP,
                        monitor.left + side.0,
                        monitor.top + side.1,
                        side.2,
                        side.3,
                        None,
                        None,
                        GetModuleHandleW(None).ok().map(Into::into),
                        None,
                    )
                };
                let Ok(hwnd) = created else { continue };
                paint(hwnd, &shape, side, (monitor.left, monitor.top));
                // SAFETY: a window made above. A Windows too old for this shows the frame in a
                // screenshot, which is harmless.
                unsafe {
                    if leave_out_of_captures {
                        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
                    }
                    let _ = ShowWindow(hwnd, SW_SHOWNA);
                }
                windows.push(hwnd);
            }
        }
        Self(windows)
    }

    fn pump(&self) {
        let mut message = MSG::default();
        // SAFETY: an out-pointer to a local; every message of this thread's windows goes to their procedure.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    fn set_alpha(&self, alpha: u8) {
        for hwnd in &self.0 {
            // SAFETY: a live window of this thread; only its blend changes, its pixels stay.
            let _ = unsafe {
                UpdateLayeredWindow(
                    *hwnd,
                    None,
                    None,
                    None,
                    None,
                    None,
                    COLORREF(0),
                    Some(&blend(alpha)),
                    ULW_ALPHA,
                )
            };
        }
    }

    fn bring_on_top(&self) {
        for hwnd in &self.0 {
            // SAFETY: a live window of this thread; nothing moves or takes the focus.
            let _ = unsafe {
                SetWindowPos(
                    *hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        for hwnd in &self.0 {
            // SAFETY: a live window of this thread.
            let _ = unsafe { DestroyWindow(*hwnd) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (i32, i32) = (1920, 1080);

    #[test]
    fn the_frame_blinks_from_gone_to_full_and_back() {
        assert_eq!(alpha_at(Duration::ZERO), 0);
        assert_eq!(alpha_at(BLINK / 2), 255);
        assert_eq!(alpha_at(BLINK), 0);
        assert!(alpha_at(BLINK / 4) > alpha_at(BLINK / 8));
    }

    #[test]
    fn the_frame_goes_out_when_the_agent_stops_taking_steps() {
        let now = Instant::now();
        assert!(!is_on(None, now));
        assert!(is_on(Some(now), now));
        let later = now + STAYS_ON;
        assert!(!is_on(Some(now), later));
        assert!(is_on(Some(now + Duration::from_secs(1)), later));
    }

    #[test]
    fn the_frame_keeps_its_proportions_at_every_display_scale() {
        let at_100 = Shape::new(SCREEN, 96);
        assert_eq!((at_100.band, at_100.line, at_100.shadow), (14.0, 2.0, 20.0));
        let at_200 = Shape::new(SCREEN, 192);
        assert_eq!((at_200.band, at_200.line, at_200.shadow), (28.0, 3.0, 40.0));
    }

    #[test]
    fn across_the_frame_come_graphite_ivory_a_fading_shadow_and_nothing() {
        let shape = Shape::new(SCREEN, 96);
        let y = SCREEN.1 / 2;
        assert_eq!(shape.pixel(0, y), [0x20, 0x1A, 0x17, 255]);
        assert_eq!(shape.pixel(13, y), [0x20, 0x1A, 0x17, 255]);
        assert_eq!(shape.pixel(14, y), [0xDD, 0xEB, 0xF2, 255]);
        let near = shape.pixel(17, y)[3];
        let far = shape.pixel(30, y)[3];
        assert!(near > far && far > 0, "{near} {far}");
        assert_eq!(shape.pixel(40, y)[3], 0);
        assert_eq!(shape.pixel(SCREEN.0 / 2, y)[3], 0);
        // Premultiplied: no channel is above the alpha, or Windows would draw it wrong.
        for x in 0..40 {
            let [b, g, r, a] = shape.pixel(x, y);
            assert!(b <= a && g <= a && r <= a, "{x}");
        }
    }

    #[test]
    fn the_inner_corners_are_round_and_the_four_sides_hold_the_whole_shape() {
        let shape = Shape::new(SCREEN, 96);
        // The band's own corner square, cut by the curve: band near the corner, opening past the curve.
        assert_eq!(shape.pixel(15, 15)[3], 255);
        assert!(shape.depth(34, 34) > 0.0);
        let sides = shape.sides();
        let held = |x: i32, y: i32| {
            sides
                .iter()
                .filter(|(left, top, width, height)| {
                    x >= *left && x < left + width && y >= *top && y < top + height
                })
                .count()
        };
        for (x, y) in [
            (0, 0),
            (1919, 1079),
            (0, 540),
            (1919, 540),
            (960, 0),
            (960, 1079),
        ] {
            assert_eq!(held(x, y), 1, "({x}, {y})");
        }
        // Whatever shows lies in a side window, however far along the corner's curve.
        let reach = shape.reach();
        for x in 0..SCREEN.0 {
            for y in (0..SCREEN.1).step_by(7) {
                if shape.pixel(x, y)[3] > 0 {
                    assert_eq!(held(x, y), 1, "({x}, {y})");
                }
                if x >= reach && x < SCREEN.0 - reach && y >= reach && y < SCREEN.1 - reach {
                    assert_eq!(shape.pixel(x, y)[3], 0, "({x}, {y})");
                }
            }
        }
    }

    /// The real screen: run by hand with `--ignored`. Set `FRAME_PICTURE` to a path to save a capture
    /// with the frame in it.
    #[test]
    #[ignore = "draws on the real screen"]
    fn the_frame_is_on_the_screen_lets_clicks_through_and_stays_out_of_captures() {
        use super::super::win_driver::capture_bgra;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetSystemMetrics, SetProcessDPIAware,
            WindowFromPoint, SM_CXSCREEN, SM_CYSCREEN,
        };
        // SAFETY: plain metrics queries and a process-wide switch the driver makes as well.
        let (width, height) = unsafe {
            let _ = SetProcessDPIAware();
            (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
        };
        let settle = |frames: &Frames| {
            for _ in 0..15 {
                frames.pump();
                std::thread::sleep(FRAME_STEP);
            }
        };
        // The middle of the left edge, in the band, as the bytes a capture holds there.
        let at_edge = |pixels: &[u8]| {
            let offset = ((height / 2 * width + 1) * 4) as usize;
            [pixels[offset + 2], pixels[offset + 1], pixels[offset]]
        };
        let foreground = unsafe { GetForegroundWindow() };

        let shown = Frames::open(false);
        shown.set_alpha(255);
        settle(&shown);
        let visible = capture_bgra(width, height).unwrap();
        assert_eq!(at_edge(&visible), [0x17, 0x1A, 0x20], "the logo's graphite");
        if let Ok(path) = std::env::var("FRAME_PICTURE") {
            super::super::win_driver::bgra_to_rgb_image(
                &visible,
                width as u32,
                height as u32,
                (width as u32, height as u32),
            )
            .save(path)
            .unwrap();
        }
        // SAFETY: a plain query at a point, and an out-buffer of a local.
        let under = unsafe {
            WindowFromPoint(POINT {
                x: 1,
                y: height / 2,
            })
        };
        let mut class = [0u16; 64];
        let length = unsafe { GetClassNameW(under, &mut class) } as usize;
        assert_ne!(String::from_utf16_lossy(&class[..length]), CLASS_NAME);
        assert_eq!(unsafe { GetForegroundWindow() }, foreground);
        // The blink reaches nothing at all.
        shown.set_alpha(0);
        settle(&shown);
        let gone = capture_bgra(width, height).unwrap();
        assert_ne!(
            at_edge(&gone),
            [0x17, 0x1A, 0x20],
            "at the bottom of the blink"
        );
        drop(shown);

        let hidden = Frames::open(true);
        hidden.set_alpha(255);
        settle(&hidden);
        let captured = capture_bgra(width, height).unwrap();
        assert_ne!(
            at_edge(&captured),
            [0x17, 0x1A, 0x20],
            "left out of the capture"
        );
        drop(hidden);
    }
}
