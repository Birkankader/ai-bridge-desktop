//! Windows: the mouse, keyboard and screen through user32 and gdi32, called directly.
//!
//! Ports `backend/src/agent-tools/computer-use/win-driver.ts`, which kept one long-lived PowerShell that
//! compiled a small user32 interop once and then ran commands sent on stdin (spawning a shell per action
//! would cost a second or more every time). The process is native now, so the same calls are made
//! in-process: `SetProcessDpiAwarenessContext`, `SendInput`, `SetCursorPos`, `GetCursorPos`, `GetSystemMetrics`, and a
//! GDI capture (`BitBlt` from the screen into a bitmap, `GetDIBits`) scaled and encoded to PNG here.
//!
//! The process is made aware of each display's DPI before anything else, so screen sizes, cursor
//! coordinates and UI Automation rectangles are physical pixels on every display, whatever its scale.
//!
//! Nothing in this file runs in the automated tests: every function acts on the real desktop (the tests
//! use a fake driver). The pure parts - the key table, the BGRA conversion and where a window's
//! frame lies in the picture it draws of itself - are tested.

use std::mem::size_of;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::Engine;
use serde_json::Value;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HALFTONE, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::HiDpi::{GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
    IsHungAppWindow, IsIconic, IsWindow, SetCursorPos, SetProcessDPIAware, SM_CXSCREEN,
    SM_CYSCREEN,
};

use super::desktop::{DesktopQuery, DesktopSnapshot, DesktopWindow, Element};
use super::driver::{
    fit_inside, virtual_key, Driver, DriverResult, Located, Mark, MouseButton, Placement,
    PointedAt, Rect, ScreenSize, Screenshot, UserInput, WindowCommand, WindowQuery, JPEG, PNG,
};

/// Virtual keys whose events need the extended-key flag (the arrows, the navigation block).
const EXTENDED: [u16; 10] = [0x26, 0x28, 0x25, 0x27, 0x24, 0x23, 0x21, 0x22, 0x2d, 0x2e];

const MOUSEEVENTF_WHEEL: u32 = 0x800;
const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
const KEYEVENTF_EXTENDEDKEY: u32 = 0x1;
const KEYEVENTF_KEYUP: u32 = 0x2;
const KEYEVENTF_UNICODE: u32 = 0x4;
const VK_RETURN: u16 = 0x0d;
/// Marks an event as this program's own, for the hooks that watch the user (`win_watch`): "AIBR".
pub(super) const OWN_INPUT: usize = 0x4149_4252;
/// The wait after a character, so that a page that works on every key keeps up.
const TYPING_GAP: Duration = Duration::from_millis(4);
/// The same in the Notepad of Windows 11, which loses or repeats letters of a faster burst of
/// Unicode key events.
const NOTEPAD_GAP: Duration = Duration::from_millis(15);
/// WHEEL_DELTA, per notch.
const WHEEL_DELTA: i64 = 120;

fn button_flags(button: MouseButton) -> (u32, u32) {
    match button {
        MouseButton::Left => (0x2, 0x4),
        MouseButton::Right => (0x8, 0x10),
        MouseButton::Middle => (0x20, 0x40),
    }
}

/// One input sequence at a time. Tool calls run at the same time (the server answers concurrently),
/// and the input of two of them - one typing, one clicking with Shift held - would interleave into
/// something neither asked for. Held for a whole sequence, never across an `await`.
static INPUT_SEQUENCE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_input_sequence() -> std::sync::MutexGuard<'static, ()> {
    INPUT_SEQUENCE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Press `keys` (virtual key, extended) in order, run `during`, and let them go in reverse order -
/// also when a key could not be pressed, or `during` failed: a key left down stays down on the
/// user's machine until they notice. `press(key, up, extended)` is one key event. The first
/// failure is the one reported.
fn hold_keys<T>(
    keys: &[(u16, bool)],
    press: &mut dyn FnMut(u16, bool, bool) -> DriverResult<()>,
    during: impl FnOnce() -> DriverResult<T>,
) -> DriverResult<T> {
    let mut down: Vec<(u16, bool)> = Vec::with_capacity(keys.len());
    let mut outcome = Ok(());
    for &(vk, extended) in keys {
        match press(vk, false, extended) {
            Ok(()) => down.push((vk, extended)),
            Err(error) => {
                outcome = Err(error);
                break;
            }
        }
    }
    let result = match outcome {
        Ok(()) => during(),
        Err(error) => Err(error),
    };
    for &(vk, extended) in down.iter().rev() {
        // A key that is not let go stays down: one more try.
        if press(vk, true, extended).is_err() {
            let _ = press(vk, true, extended);
        }
    }
    result
}

/// A press of one thing that must be let go: `press`, then `release`; a release that fails is tried
/// once more, because a button or key that stays down is worse than an error.
fn tap(
    press: impl FnOnce() -> DriverResult<()>,
    mut release: impl FnMut() -> DriverResult<()>,
) -> DriverResult<()> {
    press()?;
    match release() {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = release();
            Err(error)
        }
    }
}

/// Where this program last put the pointer for a press that has not come yet.
static AIM: std::sync::Mutex<Option<(i64, i64, Instant)>> = std::sync::Mutex::new(None);
/// A press that comes later than this is where the pointer is by then.
const AIM_HOLDS: Duration = Duration::from_millis(1_000);

/// The place just aimed at, for the press to carry in itself. Something else may move the pointer
/// between the two: the user's hand, or Remote Desktop, which puts it back where the other computer
/// has it within some 20 ms. A press that only follows a movement would then land there, even one
/// sent together with it.
fn aimed() -> Option<(i32, i32)> {
    let aim = AIM.lock().unwrap_or_else(|e| e.into_inner()).take();
    let (x, y, _) = aim.filter(|(_, _, at)| at.elapsed() < AIM_HOLDS)?;
    let screen = super::win_tree::virtual_screen();
    Some((
        absolute(x - screen.x, screen.width),
        absolute(y - screen.y, screen.height),
    ))
}

/// MOUSEEVENTF_MOVE | MOUSEEVENTF_VIRTUALDESK | MOUSEEVENTF_ABSOLUTE
const MOVE_ABSOLUTE: u32 = 0x1 | 0x4000 | 0x8000;

/// A pixel in the 65536 parts Windows divides the desktop into, in the middle of the pixel's own.
fn absolute(pixel: i64, size: i64) -> i32 {
    let size = size.max(1);
    ((pixel.clamp(0, size - 1) * 2 + 1) * 65_536 / (size * 2)) as i32
}

fn send(input: INPUT) -> DriverResult<()> {
    send_all(&[input])
}

fn send_all(inputs: &[INPUT]) -> DriverResult<()> {
    super::win_marks::make_way();
    // SAFETY: fully initialized INPUTs and the true size of one.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        super::win_apps::sent_input();
        Ok(())
    } else {
        Err("Windows did not accept the input (another program with higher rights may be in front).".to_string())
    }
}

fn mouse_input(flags: u32, data: u32, place: Option<(i32, i32)>) -> INPUT {
    let (dx, dy) = place.unwrap_or_default();
    let flags = flags | place.map_or(0, |_| MOVE_ABSOLUTE);
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: MOUSE_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: OWN_INPUT,
            },
        },
    }
}

/// A button or the wheel, at the place just aimed at.
fn mouse(flags: u32, data: u32) -> DriverResult<()> {
    send(mouse_input(flags, data, aimed()))
}

/// `count` clicks at the place just aimed at, with nothing in between.
fn clicks(down: u32, up: u32, count: u32) -> DriverResult<()> {
    let place = aimed();
    let inputs: Vec<INPUT> = (0..count)
        .flat_map(|_| [down, up])
        .map(|flags| mouse_input(flags, 0, place))
        .collect();
    send_all(&inputs).inspect_err(|_| {
        // Only some of them went in: the button must not stay down.
        let _ = send(mouse_input(up, 0, place));
    })
}

fn key(vk: u16, up: bool, extended: bool) -> DriverResult<()> {
    let flags =
        if up { KEYEVENTF_KEYUP } else { 0 } | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    send(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: KEYBD_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: OWN_INPUT,
            },
        },
    })
}

/// A character as a Unicode key event, down and up; a newline is the Enter key.
fn unicode_key(unit: u16, up: bool) -> DriverResult<()> {
    let flags = KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 };
    send(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYBD_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: OWN_INPUT,
            },
        },
    })
}

/// Set by [`Driver::interrupt`]: the typing under way stops after the current character.
static INTERRUPTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn type_units(text: &str) -> DriverResult<()> {
    INTERRUPTED.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut class = [0u16; 32];
    // SAFETY: plain window queries with a buffer of its stated size.
    let length = unsafe { GetClassNameW(GetForegroundWindow(), &mut class) };
    let gap = if String::from_utf16_lossy(&class[..length.max(0) as usize]) == "Notepad" {
        NOTEPAD_GAP
    } else {
        TYPING_GAP
    };
    for (typed, unit) in text.encode_utf16().enumerate() {
        if INTERRUPTED.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(format!(
                "Typing was stopped after {typed} of {} characters.",
                text.encode_utf16().count()
            ));
        }
        match unit {
            0x0a => tap(
                || key(VK_RETURN, false, false),
                || key(VK_RETURN, true, false),
            )?,
            0x0d => {}
            unit => tap(|| unicode_key(unit, false), || unicode_key(unit, true))?,
        }
        // The two halves of a surrogate pair are one character.
        if !(0xd800..0xdc00).contains(&unit) {
            std::thread::sleep(gap);
        }
    }
    Ok(())
}

fn screen_metrics() -> ScreenSize {
    // SAFETY: plain metrics queries.
    unsafe {
        ScreenSize {
            width: i64::from(GetSystemMetrics(SM_CXSCREEN)),
            height: i64::from(GetSystemMetrics(SM_CYSCREEN)),
        }
    }
}

/// The primary screen as top-down BGRA, `width` x `height`.
#[cfg(test)]
pub(super) fn capture_bgra(width: i32, height: i32) -> DriverResult<Vec<u8>> {
    capture_bgra_at(0, 0, width, height)
}

/// A part of the desktop (screen coordinates, any display) as top-down BGRA.
fn capture_bgra_at(x: i32, y: i32, width: i32, height: i32) -> DriverResult<Vec<u8>> {
    if width <= 0 || height <= 0 {
        return Err("The screen has no size.".to_string());
    }
    // SAFETY: the screen device context is released on every path.
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("Could not get the screen to capture.".to_string());
        }
        let pixels = copy_dc_bgra_at(screen_dc, x, y, width, height);
        ReleaseDC(None, screen_dc);
        pixels
    }
}

/// What a device context shows, as top-down BGRA: `BitBlt` into a bitmap of our own, then `GetDIBits`.
/// The tests run it on a memory device context they paint themselves, never on the screen.
///
/// # Safety
/// `source` must be a valid device context for the whole call.
#[cfg(test)]
unsafe fn copy_dc_bgra(source: HDC, width: i32, height: i32) -> DriverResult<Vec<u8>> {
    copy_dc_bgra_at(source, 0, 0, width, height)
}

/// [`copy_dc_bgra`] from `x`, `y` of the source.
///
/// # Safety
/// `source` must be a valid device context for the whole call.
unsafe fn copy_dc_bgra_at(
    source: HDC,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> DriverResult<Vec<u8>> {
    let memory_dc = CreateCompatibleDC(Some(source));
    let bitmap = CreateCompatibleBitmap(source, width, height);
    let previous = SelectObject(memory_dc, HGDIOBJ(bitmap.0));
    let copied = BitBlt(
        memory_dc,
        0,
        0,
        width,
        height,
        Some(source),
        x,
        y,
        SRCCOPY | CAPTUREBLT,
    );
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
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
    let lines = if copied.is_ok() {
        GetDIBits(
            memory_dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    } else {
        0
    };
    SelectObject(memory_dc, previous);
    let _ = DeleteObject(HGDIOBJ(bitmap.0));
    let _ = DeleteDC(memory_dc);
    if copied.is_err() || lines == 0 {
        return Err("Could not capture the screen.".to_string());
    }
    Ok(pixels)
}

/// Paints `place` of the screen black in a picture of `area` that is `size` large.
fn black_out(bgra: &mut [u8], area: Rect, size: ScreenSize, place: &Rect) {
    let Some(seen) = place.intersect(&area) else {
        return;
    };
    // Outwards to whole pixels, and one more for what the scaling mixed in.
    let from = |at: i64, all: i64, shown: i64| (at * shown / all - 1).max(0) as usize;
    let to = |at: i64, all: i64, shown: i64| ((at * shown + all - 1) / all + 1).min(shown) as usize;
    let (left, top) = (seen.x - area.x, seen.y - area.y);
    let x = from(left, area.width, size.width)..to(left + seen.width, area.width, size.width);
    for y in from(top, area.height, size.height)..to(top + seen.height, area.height, size.height) {
        let row = y * size.width as usize;
        bgra[(row + x.start) * 4..(row + x.end) * 4].fill(0);
    }
}

/// BGRA (alpha ignored: GDI leaves it at zero) to RGB, then scaled to `target` when it differs.
pub fn bgra_to_rgb_image(
    bgra: &[u8],
    width: u32,
    height: u32,
    target: (u32, u32),
) -> image::RgbImage {
    let mut rgb = Vec::with_capacity(bgra.len() / 4 * 3);
    for pixel in bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    let full =
        image::RgbImage::from_raw(width, height, rgb).expect("a buffer of width x height pixels");
    if (width, height) == target {
        full
    } else {
        image::imageops::resize(
            &full,
            target.0,
            target.1,
            image::imageops::FilterType::CatmullRom,
        )
    }
}

/// A PNG of the primary screen scaled to `target`, as base64.
fn capture_png(target: ScreenSize) -> DriverResult<String> {
    let screen = screen_metrics();
    capture_png_area(Rect::new(0, 0, screen.width, screen.height), target)
}

/// A PNG of a part of the desktop (screen coordinates) scaled to `target`, as base64.
fn capture_png_area(area: Rect, target: ScreenSize) -> DriverResult<String> {
    let bgra = capture_bgra_at(
        area.x as i32,
        area.y as i32,
        area.width as i32,
        area.height as i32,
    )?;
    let image = bgra_to_rgb_image(
        &bgra,
        area.width as u32,
        area.height as u32,
        (target.width as u32, target.height as u32),
    );
    encode_png(&image)
}

/// `PW_RENDERFULLCONTENT`: the window's content as the compositor has it, so a window drawn with
/// DirectX (a browser, an Electron app) is not black.
const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

/// The part `area` of a top-down BGRA picture `width` pixels wide.
pub fn crop_bgra(bgra: &[u8], width: u32, area: (u32, u32, u32, u32)) -> Vec<u8> {
    let (x, y, w, h) = area;
    let stride = width as usize * 4;
    let mut cut = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y..y + h {
        let start = row as usize * stride + x as usize * 4;
        cut.extend_from_slice(&bgra[start..start + w as usize * 4]);
    }
    cut
}

/// Where `part` of a window (its offset from the window's top-left corner and its size, in physical
/// pixels) lies in the picture the window drew of itself at `drawn` size, while its rectangle is
/// `outer` large in physical pixels: `(x, y, width, height)` in the picture, never outside it and never
/// empty. The same numbers when the two sizes agree, as for a window aware of the display's scale.
/// Scaled when they do not: a window that is not aware of it draws itself at 96 DPI and the system
/// stretches that bitmap on screen, so on a display at 200% it draws half the size of its rectangle.
pub fn drawn_area(part: Rect, outer: ScreenSize, drawn: (u32, u32)) -> (u32, u32, u32, u32) {
    let along = |start: i64, length: i64, whole: i64, drawn: u32| {
        let drawn = i64::from(drawn.max(1));
        let scale = |at: i64| {
            if whole == drawn || whole <= 0 {
                at
            } else {
                (at as f64 * drawn as f64 / whole as f64).round() as i64
            }
        };
        let from = scale(start).clamp(0, drawn - 1);
        let to = scale(start + length).clamp(from + 1, drawn);
        (from as u32, (to - from) as u32)
    };
    let (x, width) = along(part.x, part.width, outer.width, drawn.0);
    let (y, height) = along(part.y, part.height, outer.height, drawn.1);
    (x, y, width, height)
}

/// The size of a window's rectangle in its own coordinates, which is the size `PrintWindow` makes it
/// draw at, whatever this thread's awareness of the display's scale: for a window that is not aware of
/// the scale it is smaller than its rectangle in this process's physical pixels. Read with this thread
/// switched to the window's own awareness for the one call. `None` when Windows cannot say.
fn own_size(hwnd: HWND) -> Option<(i32, i32)> {
    // SAFETY: plain window queries; the thread's own awareness is put back before returning.
    unsafe {
        let previous = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(hwnd));
        if previous.0.is_null() {
            return None;
        }
        let mut rect = RECT::default();
        let read = GetWindowRect(hwnd, &mut rect);
        SetThreadDpiAwarenessContext(previous);
        read.ok()?;
        let size = (rect.right - rect.left, rect.bottom - rect.top);
        (size.0 > 0 && size.1 > 0).then_some(size)
    }
}

/// One window as it draws itself, even where other windows cover it (`PrintWindow`), cut to the
/// frame the user sees (the window's rectangle has invisible resize borders around it), as top-down
/// BGRA of the size it comes with, and that frame in screen coordinates (physical pixels). The
/// picture is smaller than the frame when the system scales the window up on screen (see
/// [`drawn_area`]); it is scaled to its picture size with the rest.
fn print_window_bgra(hwnd: HWND) -> DriverResult<(Vec<u8>, (u32, u32), Rect)> {
    // SAFETY: plain window queries, then GDI objects of our own released on every path.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("it has closed".to_string());
        }
        if IsIconic(hwnd).as_bool() {
            return Err("it is minimized (switch_window restores it)".to_string());
        }
        if IsHungAppWindow(hwnd).as_bool() {
            return Err("it is not responding".to_string());
        }
        let mut outer = RECT::default();
        GetWindowRect(hwnd, &mut outer).map_err(|e| e.message())?;
        let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
        if width <= 0 || height <= 0 {
            return Err("it has no size".to_string());
        }
        let outer_rect = Rect::new(
            i64::from(outer.left),
            i64::from(outer.top),
            i64::from(width),
            i64::from(height),
        );
        let frame = super::win_tree::frame(hwnd)
            .and_then(|f| f.intersect(&outer_rect))
            .unwrap_or(outer_rect);
        // The window draws itself at its own size, which is not its physical one when the system
        // scales it: drawn into a bitmap of the physical size, it would fill only a corner of it.
        let (drawn_width, drawn_height) = own_size(hwnd).unwrap_or((width, height));
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("there was no screen to draw it on".to_string());
        }
        let memory_dc = CreateCompatibleDC(Some(screen_dc));
        let bitmap = CreateCompatibleBitmap(screen_dc, drawn_width, drawn_height);
        let previous = SelectObject(memory_dc, HGDIOBJ(bitmap.0));
        let printed = PrintWindow(hwnd, memory_dc, PW_RENDERFULLCONTENT).as_bool();
        let mut pixels = vec![0u8; drawn_width as usize * drawn_height as usize * 4];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: drawn_width,
                biHeight: -drawn_height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = if printed {
            GetDIBits(
                memory_dc,
                bitmap,
                0,
                drawn_height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        SelectObject(memory_dc, previous);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(memory_dc);
        ReleaseDC(None, screen_dc);
        if !printed || lines == 0 {
            return Err("it would not draw itself for a picture".to_string());
        }
        let area = drawn_area(
            Rect::new(
                frame.x - outer_rect.x,
                frame.y - outer_rect.y,
                frame.width,
                frame.height,
            ),
            outer_rect.size(),
            (drawn_width as u32, drawn_height as u32),
        );
        let cut = crop_bgra(&pixels, drawn_width as u32, area);
        Ok((cut, (area.2, area.3), frame))
    }
}

/// [`print_window_bgra`] scaled to fit inside max_width x max_height, as a PNG. Its size follows
/// the frame on screen, so the numbers drawn from the controls' physical rectangles sit on them.
fn window_png(handle: usize, max_width: i64, max_height: i64) -> DriverResult<Screenshot> {
    let (bgra, (width, height), frame) = print_window_bgra(HWND(handle as _))?;
    let target = fit_inside(frame.size(), max_width, max_height);
    let image = bgra_to_rgb_image(
        &bgra,
        width,
        height,
        (target.width as u32, target.height as u32),
    );
    Ok(Screenshot {
        data: encode_png(&image)?,
        width: target.width,
        height: target.height,
        mime: PNG,
    })
}

/// A part of the desktop scaled by GDI while it is copied, as top-down BGRA: several times faster
/// than a copy at full size that is scaled here, and still sharp enough to read.
pub(super) fn capture_scaled(area: Rect, target: ScreenSize) -> DriverResult<Vec<u8>> {
    if area.is_empty() || target.width <= 0 || target.height <= 0 {
        return Err("The screen has no size.".to_string());
    }
    // SAFETY: every object made here is released on every path.
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("Could not get the screen to capture.".to_string());
        }
        let memory_dc = CreateCompatibleDC(Some(screen_dc));
        let bitmap = CreateCompatibleBitmap(screen_dc, target.width as i32, target.height as i32);
        let previous = SelectObject(memory_dc, HGDIOBJ(bitmap.0));
        SetStretchBltMode(memory_dc, HALFTONE);
        let _ = SetBrushOrgEx(memory_dc, 0, 0, None);
        let copied = StretchBlt(
            memory_dc,
            0,
            0,
            target.width as i32,
            target.height as i32,
            Some(screen_dc),
            area.x as i32,
            area.y as i32,
            area.width as i32,
            area.height as i32,
            SRCCOPY | CAPTUREBLT,
        );
        let pixels = copied
            .as_bool()
            .then(|| copy_dc_bgra_at(memory_dc, 0, 0, target.width as i32, target.height as i32));
        SelectObject(memory_dc, previous);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(memory_dc);
        ReleaseDC(None, screen_dc);
        pixels.unwrap_or_else(|| Err("Could not capture the screen.".to_string()))
    }
}

/// A small grey picture of a part of the desktop, to tell whether it changed ([`super::live`]).
fn thumbnail_at(area: Rect) -> DriverResult<Vec<u8>> {
    let target = ScreenSize {
        width: super::changes::THUMB_WIDTH as i64,
        height: super::changes::THUMB_HEIGHT as i64,
    };
    Ok(capture_scaled(area, target)?
        .chunks_exact(4)
        .map(|p| ((u32::from(p[2]) * 77 + u32::from(p[1]) * 150 + u32::from(p[0]) * 29) >> 8) as u8)
        .collect())
}

/// Lets go of every modifier key and mouse button this program may still hold.
fn release_everything() {
    let _sequence = one_input_sequence();
    for vk in [0x10u16, 0x11, 0x12, 0x5b] {
        // SAFETY: a plain query.
        if unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            let _ = key(vk, true, false);
        }
    }
    // SAFETY: a plain query.
    if unsafe { GetAsyncKeyState(1) } < 0 {
        let _ = mouse(button_flags(MouseButton::Left).1, 0);
    }
}

/// An image as a JPEG, base64: a screenshot is a quarter of its PNG and written in a fraction of the time.
fn encode_jpeg(image: &image::RgbImage) -> DriverResult<String> {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode_image(image)
        .map_err(|error| error.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg))
}

/// An image as a PNG, base64.
fn encode_png(image: &image::RgbImage) -> DriverResult<String> {
    let mut png = Vec::new();
    {
        use image::ImageEncoder;
        let encoder = image::codecs::png::PngEncoder::new_with_quality(
            &mut png,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Adaptive,
        );
        encoder
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

pub struct WindowsDriver;

impl WindowsDriver {
    pub fn new() -> DriverResult<Self> {
        // SAFETY: process-wide switches; each may report failure when a manifest already set it.
        // Per display, so every display is in its own physical pixels when their scales differ;
        // system-wide where Windows is older than 10 1703.
        unsafe {
            if windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
                windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            )
            .is_err()
            {
                let _ = SetProcessDPIAware();
            }
        }
        Ok(Self)
    }
}

/// What a window tree read may take past its own budget. The budget is only checked between UI Automation
/// calls, and one call waits for as long as the window's thread does.
const WINDOW_TREE_GRACE_MS: u64 = 4_000;

/// Runs a window tree read on a thread of its own and stops waiting at the limit. The thread is left to
/// finish when the call it is stuck in returns: a blocking task of the runtime could hold up its shutdown.
async fn within<F, T>(limit: Duration, read: F) -> DriverResult<T>
where
    F: FnOnce() -> DriverResult<T> + Send + 'static,
    T: Send + 'static,
{
    match on_own_thread(limit, read).await {
        Some(result) => result,
        None => Err(format!(
            "The window did not answer UI Automation within {} seconds, so it may be busy or not responding. Nothing was changed. The screenshot tool still shows it; call window_layout again later.",
            limit.as_secs()
        )),
    }
}

/// Runs `read` on a thread of its own; `None` when it did not answer within `limit`.
async fn on_own_thread<F, T>(limit: Duration, read: F) -> Option<DriverResult<T>>
where
    F: FnOnce() -> DriverResult<T> + Send + 'static,
    T: Send + 'static,
{
    let (sender, answer) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read());
    });
    match tokio::time::timeout(limit, answer).await {
        Ok(Ok(result)) => Some(result),
        Ok(Err(_)) => Some(Err(
            "The window reader stopped before it answered.".to_string()
        )),
        Err(_) => None,
    }
}

/// How long finding a control of a snapshot again may take before its snapshot position is used.
const LOCATE_LIMIT: Duration = Duration::from_millis(2_500);
/// All the text of a long page.
const WORDS_LIMIT: Duration = Duration::from_secs(12);
/// How long a window may take to draw itself for window_picture.
const PICTURE_LIMIT: Duration = Duration::from_secs(4);
/// How long an action through accessibility, or a menu, may take before it is called unknown. A
/// provider that blocks (a button whose click opens a modal dialog, in some toolkits) answers late.
const BACKGROUND_LIMIT: Duration = Duration::from_secs(6);

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> DriverResult<T> + Send + 'static,
) -> DriverResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

#[async_trait]
impl Driver for WindowsDriver {
    async fn screen_size(&self) -> DriverResult<ScreenSize> {
        Ok(screen_metrics())
    }

    fn has_window_tree(&self) -> bool {
        true
    }

    async fn list_controls(&self) -> DriverResult<super::controls::Snapshot> {
        within(Duration::from_secs(4), super::win_tree::list_controls).await
    }

    async fn control_step(
        &self,
        window: &super::controls::Window,
        target: &super::controls::Target,
        action: &super::controls::Action,
    ) -> DriverResult<()> {
        let (window, target, action) = (window.clone(), target.clone(), action.clone());
        if let Some(test) = window.test.clone() {
            return test
                .on_desktop(move |_| super::win_tree::control_step(&window, &target, &action))
                .await;
        }
        tokio::task::spawn_blocking(move || {
            super::win_tree::control_step(&window, &target, &action)
        })
        .await
        .map_err(|err| err.to_string())?
    }

    fn show_agent_in_control(&self) {
        super::win_frame::keep_on();
    }

    async fn window_tree(&self, query: &WindowQuery) -> DriverResult<Value> {
        let query = query.clone();
        let limit = Duration::from_millis(query.budget_ms + WINDOW_TREE_GRACE_MS);
        within(limit, move || super::win_tree::read(&query)).await
    }

    async fn displays(&self) -> DriverResult<Vec<Rect>> {
        let found = super::win_apps::displays();
        if found.is_empty() {
            let screen = screen_metrics();
            return Ok(vec![Rect::new(0, 0, screen.width, screen.height)]);
        }
        Ok(found)
    }

    async fn screenshot_area(
        &self,
        area: Rect,
        max_width: i64,
        max_height: i64,
    ) -> DriverResult<Screenshot> {
        let target = fit_inside(area.size(), max_width, max_height);
        let data = blocking(move || capture_png_area(area, target)).await?;
        Ok(Screenshot {
            data,
            width: target.width,
            height: target.height,
            mime: PNG,
        })
    }

    async fn desktop(&self, query: &DesktopQuery) -> DriverResult<DesktopSnapshot> {
        let query = query.clone();
        let limit = Duration::from_millis(query.budget_ms + WINDOW_TREE_GRACE_MS);
        within(limit, move || super::win_tree::read_desktop(&query)).await
    }

    async fn locate(
        &self,
        window: &DesktopWindow,
        element: &Element,
    ) -> DriverResult<Option<Located>> {
        let (window, element) = (window.clone(), element.clone());
        on_own_thread(LOCATE_LIMIT, move || {
            super::win_tree::locate(&window, &element)
        })
        .await
        .unwrap_or(Ok(None))
    }

    async fn read_value(
        &self,
        window: &DesktopWindow,
        element: &Element,
    ) -> DriverResult<Option<String>> {
        let (window, element) = (window.clone(), element.clone());
        on_own_thread(LOCATE_LIMIT, move || {
            super::win_tree::read_value(&window, &element)
        })
        .await
        .unwrap_or(Ok(None))
    }

    fn reach_through_card(&self) -> Option<Box<dyn Send>> {
        super::win_card::through()
    }

    async fn read_words(
        &self,
        window: &DesktopWindow,
        most: usize,
    ) -> DriverResult<(String, bool)> {
        let handle = window.handle;
        on_own_thread(WORDS_LIMIT, move || {
            super::win_tree::read_words(handle, most)
        })
        .await
        .unwrap_or(Err("The window took too long to give its text.".into()))
    }

    async fn page_address(&self, window: &DesktopWindow) -> DriverResult<Option<String>> {
        let handle = window.handle;
        on_own_thread(WORDS_LIMIT, move || super::win_tree::page_address(handle))
            .await
            .unwrap_or(Err("The window took too long to give its address.".into()))
    }

    async fn window_picture(
        &self,
        window: &DesktopWindow,
        max_width: i64,
        max_height: i64,
    ) -> DriverResult<Screenshot> {
        let handle = window.handle;
        on_own_thread(PICTURE_LIMIT, move || {
            window_png(handle, max_width, max_height)
        })
        .await
        .unwrap_or_else(|| Err("it did not draw itself in time".to_string()))
    }

    async fn background(
        &self,
        window: &DesktopWindow,
        element: &Element,
        action: &super::background::Background,
    ) -> DriverResult<super::background::Done> {
        let (window, element, action) = (window.clone(), element.clone(), action.clone());
        on_own_thread(BACKGROUND_LIMIT, move || {
            super::win_tree::background(&window, &element, &action)
        })
        .await
        .unwrap_or_else(|| {
            Err("the app did not answer in time, so whether it happened is not known. Take a snapshot to see.".to_string())
        })
    }

    async fn window_menu(
        &self,
        query: &WindowQuery,
        path: &[String],
    ) -> DriverResult<(String, super::background::MenuAnswer)> {
        let (query, path) = (query.clone(), path.to_vec());
        on_own_thread(BACKGROUND_LIMIT, move || {
            super::win_apps::window_menu(&query, &path)
        })
        .await
        .unwrap_or_else(|| Err("The window did not answer in time.".to_string()))
    }

    async fn foreground(&self) -> DriverResult<(String, u32)> {
        Ok(super::win_tree::foreground())
    }

    async fn open_app(&self, name: &str) -> DriverResult<String> {
        let name = name.to_string();
        blocking(move || super::win_apps::open_app(&name)).await
    }

    async fn switch_window(
        &self,
        query: &WindowQuery,
        placement: Placement,
    ) -> DriverResult<String> {
        let query = query.clone();
        blocking(move || super::win_apps::switch_window(&query, placement)).await
    }

    fn user_input_age(&self) -> Option<Duration> {
        super::win_apps::user_input_age()
    }

    fn screen_locked(&self) -> bool {
        ai_bridge_core::screen_lock::locked()
    }

    async fn screenshot(&self, max_width: i64, max_height: i64) -> DriverResult<Screenshot> {
        let target = fit_inside(screen_metrics(), max_width, max_height);
        let data = tokio::task::spawn_blocking(move || capture_png(target))
            .await
            .map_err(|error| error.to_string())??;
        Ok(Screenshot {
            data,
            width: target.width,
            height: target.height,
            mime: PNG,
        })
    }

    async fn cursor_position(&self) -> DriverResult<(i64, i64)> {
        let mut point = POINT::default();
        // SAFETY: an out-pointer to a local.
        unsafe { GetCursorPos(&mut point) }.map_err(|error| error.message())?;
        Ok((i64::from(point.x), i64::from(point.y)))
    }

    async fn move_mouse(&self, x: i64, y: i64) -> DriverResult<()> {
        // SAFETY: plain call.
        super::win_watch::moved_to(x, y);
        unsafe { SetCursorPos(x as i32, y as i32) }.map_err(|error| error.message())?;
        super::win_apps::sent_input();
        *AIM.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, y, Instant::now()));
        Ok(())
    }

    async fn click(
        &self,
        button: MouseButton,
        count: u32,
        modifiers: &[String],
    ) -> DriverResult<()> {
        let _sequence = one_input_sequence();
        let held: Vec<(u16, bool)> = modifiers
            .iter()
            .filter_map(|m| virtual_key(m))
            .map(|vk| (vk, false))
            .collect();
        hold_keys(&held, &mut key, || {
            let (down, up) = button_flags(button);
            clicks(down, up, count)
        })
    }

    async fn mouse_button(&self, button: MouseButton, down: bool) -> DriverResult<()> {
        let _sequence = one_input_sequence();
        let (press, release) = button_flags(button);
        mouse(if down { press } else { release }, 0)
    }

    async fn scroll(&self, dx: i64, dy: i64) -> DriverResult<()> {
        let _sequence = one_input_sequence();
        // WHEEL_DELTA (120) per notch; positive wheel data scrolls up / right.
        if dy != 0 {
            mouse(MOUSEEVENTF_WHEEL, (-dy * WHEEL_DELTA) as i32 as u32)?;
        }
        if dx != 0 {
            mouse(MOUSEEVENTF_HWHEEL, (dx * WHEEL_DELTA) as i32 as u32)?;
        }
        Ok(())
    }

    async fn type_text(&self, text: &str) -> DriverResult<()> {
        let text = text.to_owned();
        blocking(move || {
            let _sequence = one_input_sequence();
            type_units(&text)
        })
        .await
    }

    async fn thumbnail(&self, area: Rect) -> DriverResult<Vec<u8>> {
        blocking(move || thumbnail_at(area)).await
    }

    async fn picture(
        &self,
        area: Rect,
        max_width: i64,
        max_height: i64,
        covered: Vec<Rect>,
    ) -> DriverResult<Screenshot> {
        let target = fit_inside(area.size(), max_width, max_height);
        blocking(move || {
            let mut bgra = capture_scaled(area, target)?;
            for place in &covered {
                black_out(&mut bgra, area, target, place);
            }
            let size = (target.width as u32, target.height as u32);
            Ok(Screenshot {
                data: encode_jpeg(&bgra_to_rgb_image(&bgra, size.0, size.1, size))?,
                width: target.width,
                height: target.height,
                mime: JPEG,
            })
        })
        .await
    }

    async fn window_command(&self, command: WindowCommand) -> DriverResult<String> {
        blocking(move || super::win_apps::window_command(command)).await
    }

    async fn find_app(&self, names: Vec<String>) -> Option<String> {
        blocking(move || Ok(super::win_apps::find_app(&names)))
            .await
            .ok()
            .flatten()
    }

    async fn app_names(&self) -> Vec<String> {
        blocking(|| Ok(super::win_apps::app_names()))
            .await
            .unwrap_or_default()
    }

    async fn open_address(&self, address: &str) -> DriverResult<()> {
        let address = address.to_owned();
        blocking(move || super::win_apps::open_address(&address)).await
    }

    fn show_marks(&self, marks: Vec<Mark>) {
        super::win_marks::show(marks);
    }

    fn clear_marks(&self) {
        super::win_marks::clear();
    }

    fn show_pointer(&self, at: Option<(i64, i64)>) {
        super::win_pointer::show(at);
    }

    async fn copy_picture(&self, area: Rect) -> DriverResult<()> {
        blocking(move || {
            let bgra = capture_bgra_at(
                area.x as i32,
                area.y as i32,
                area.width as i32,
                area.height as i32,
            )?;
            super::win_record::copy_picture(&bgra, area.width as i32, area.height as i32)
        })
        .await
    }

    fn mark_style(&self, size: f64, colour: &str) {
        super::win_marks::set_style(size, colour);
    }

    async fn copy_text(&self, text: &str) -> DriverResult<()> {
        let text = text.to_owned();
        blocking(move || super::win_record::copy_text(&text)).await
    }

    async fn open_own_browser(&self, address: Option<&str>) -> DriverResult<String> {
        let address = address.map(str::to_owned);
        blocking(move || super::win_browser::open(address.as_deref())).await
    }

    fn is_part_of(&self, window: usize, place: Option<(i64, i64)>) -> bool {
        super::win_apps::is_part_of(window, place)
    }

    fn mouse_tolerance(&self, pixels: i32) {
        super::win_watch::set_tolerance(pixels);
    }

    async fn record(&self, area: Rect, seconds: f64, file: &std::path::Path) -> DriverResult<()> {
        let file = file.to_owned();
        blocking(move || super::win_record::record(area, seconds, &file)).await
    }

    fn watch_user(&self) -> Option<tokio::sync::mpsc::UnboundedReceiver<UserInput>> {
        Some(super::win_watch::start())
    }

    fn watch_text(&self, on: bool) {
        super::win_watch::watch_text(on);
    }

    async fn element_at(&self, x: i64, y: i64) -> DriverResult<Option<PointedAt>> {
        within(LOCATE_LIMIT, move || super::win_tree::element_at(x, y)).await
    }

    async fn focused_element(&self) -> DriverResult<Option<PointedAt>> {
        within(LOCATE_LIMIT, super::win_tree::focused_element).await
    }

    fn interrupt(&self) {
        INTERRUPTED.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn release_everything(&self) {
        release_everything();
    }

    async fn press_keys(&self, keys: &[String]) -> DriverResult<()> {
        let mut codes = Vec::with_capacity(keys.len());
        for k in keys {
            let vk = virtual_key(k).ok_or_else(|| format!("Unknown key: {k}"))?;
            codes.push((vk, EXTENDED.contains(&vk)));
        }
        let _sequence = one_input_sequence();
        hold_keys(&codes, &mut key, || Ok(()))
    }
}

#[cfg(test)]
mod background_test;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_is_aimed_at_exactly_on_any_desktop() {
        for size in [800, 1920, 3024, 3840, 7680, 11_520] {
            for pixel in 0..size {
                let there = i64::from(absolute(pixel, size)) * size / 65_536;
                assert_eq!(there, pixel, "of {size}");
            }
        }
    }

    #[tokio::test]
    async fn a_window_tree_read_that_never_returns_ends_at_the_limit() {
        let (release, stuck) = std::sync::mpsc::channel::<()>();
        let error = within(Duration::from_millis(50), move || {
            let _ = stuck.recv();
            Ok(Value::Null)
        })
        .await
        .unwrap_err();
        assert!(error.contains("did not answer UI Automation"), "{error}");
        drop(release);
    }

    #[tokio::test]
    async fn a_window_tree_read_within_the_limit_answers() {
        let answer = within(Duration::from_secs(30), || Ok(Value::Bool(true))).await;
        assert_eq!(answer, Ok(Value::Bool(true)));
        let refused = within(Duration::from_secs(30), || {
            Err::<Value, _>("no".to_string())
        })
        .await;
        assert_eq!(refused, Err("no".to_string()));
    }

    /// `hold_keys` over `keys` with the key event number `fail_at` (from 1) refused; the events
    /// made, as `(key, up)`, and the outcome.
    fn run_hold(
        keys: &[(u16, bool)],
        fail_at: Option<usize>,
        during_fails: bool,
    ) -> (Vec<(u16, bool)>, DriverResult<()>) {
        let log = std::cell::RefCell::new(Vec::new());
        let mut press = |vk: u16, up: bool, _: bool| {
            log.borrow_mut().push((vk, up));
            let number = log.borrow().len();
            if Some(number) == fail_at {
                Err(format!("event {number} refused"))
            } else {
                Ok(())
            }
        };
        let result = hold_keys(keys, &mut press, || {
            if during_fails {
                Err("during".to_owned())
            } else {
                Ok(())
            }
        });
        (log.into_inner(), result)
    }

    #[test]
    fn keys_go_down_in_order_and_up_in_reverse() {
        let (events, result) = run_hold(&[(1, false), (2, false)], None, false);
        assert!(result.is_ok());
        assert_eq!(events, [(1, false), (2, false), (2, true), (1, true)]);
    }

    // A modifier held when the next key is refused (a window of higher rights in front) stayed
    // down on the user's machine.
    #[test]
    fn a_key_that_could_not_be_pressed_lets_go_of_the_ones_already_down() {
        let (events, result) = run_hold(&[(1, false), (2, false), (3, false)], Some(3), false);
        assert_eq!(result.unwrap_err(), "event 3 refused");
        // 3 was refused, so it is not down and is not released; 2 and 1 are, in reverse.
        assert_eq!(
            events,
            [(1, false), (2, false), (3, false), (2, true), (1, true)]
        );
    }

    #[test]
    fn what_is_done_while_they_are_held_fails_and_they_are_let_go_all_the_same() {
        let (events, result) = run_hold(&[(1, false), (2, false)], None, true);
        assert_eq!(result.unwrap_err(), "during");
        assert_eq!(events, [(1, false), (2, false), (2, true), (1, true)]);
    }

    #[test]
    fn a_release_that_fails_is_tried_again() {
        let (events, result) = run_hold(&[(1, false), (2, false)], Some(3), false);
        assert!(result.is_ok());
        assert_eq!(
            events,
            [(1, false), (2, false), (2, true), (2, true), (1, true)]
        );
    }

    #[test]
    fn a_button_or_key_that_was_pressed_is_let_go_even_when_the_release_fails_once() {
        let calls = std::cell::RefCell::new(Vec::new());
        let mut attempts = 0;
        let result = tap(
            || {
                calls.borrow_mut().push("press");
                Ok(())
            },
            || {
                calls.borrow_mut().push("release");
                attempts += 1;
                if attempts == 1 {
                    Err("refused".to_owned())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.unwrap_err(), "refused");
        assert_eq!(calls.into_inner(), ["press", "release", "release"]);
        // A press that is refused is not followed by a release.
        let released = std::cell::Cell::new(false);
        let refused = tap(
            || Err("no".to_owned()),
            || {
                released.set(true);
                Ok(())
            },
        );
        assert!(refused.is_err() && !released.get());
    }

    #[test]
    fn converts_bgra_to_rgb_and_scales() {
        // Two pixels: blue-ish and red-ish in BGRA order.
        let bgra = [200, 100, 50, 0, 10, 20, 30, 0];
        let image = bgra_to_rgb_image(&bgra, 2, 1, (2, 1));
        assert_eq!(image.as_raw(), &[50, 100, 200, 30, 20, 10]);
        let big: Vec<u8> = std::iter::repeat_n([0, 0, 255, 0], 16 * 16)
            .flatten()
            .collect();
        let small = bgra_to_rgb_image(&big, 16, 16, (4, 4));
        assert_eq!((small.width(), small.height()), (4, 4));
        // A flat red screen stays flat red when scaled.
        assert!(small.pixels().all(|p| p.0 == [255, 0, 0]));
    }

    #[test]
    fn a_covered_place_is_black_and_the_rest_is_kept() {
        let size = ScreenSize {
            width: 20,
            height: 10,
        };
        let mut bgra = vec![200u8; 20 * 10 * 4];
        // Half size: 40,20 to 60,30 of the screen is 10,5 to 20,10 of an area that starts at 20,10.
        let area = Rect::new(20, 10, 40, 20);
        black_out(&mut bgra, area, size, &Rect::new(40, 20, 100, 100));
        black_out(&mut bgra, area, size, &Rect::new(500, 500, 10, 10));
        let at = |x: usize, y: usize| bgra[(y * 20 + x) * 4];
        assert_eq!((at(10, 5), at(19, 9)), (0, 0));
        assert_eq!((at(8, 5), at(10, 3), at(0, 0)), (200, 200, 200));
    }

    #[test]
    fn cuts_the_frame_out_of_a_window_picture() {
        // 4x3 pixels, each one's first byte its index.
        let bgra: Vec<u8> = (0..12u8).flat_map(|i| [i, 0, 0, 0]).collect();
        let cut = crop_bgra(&bgra, 4, (1, 1, 2, 2));
        let firsts: Vec<u8> = cut.chunks_exact(4).map(|p| p[0]).collect();
        assert_eq!(firsts, [5, 6, 9, 10]);
        assert_eq!(crop_bgra(&bgra, 4, (0, 0, 4, 3)), bgra);
    }

    /// The probe window of the report: a WinForms window on a display at 200%, its rectangle 1072x918
    /// physical pixels with invisible borders of 14 on the left, right and bottom.
    const PROBE_FRAME: Rect = Rect {
        x: 14,
        y: 0,
        width: 1044,
        height: 904,
    };
    const PROBE_OUTER: ScreenSize = ScreenSize {
        width: 1072,
        height: 918,
    };

    #[test]
    fn the_frame_of_a_window_that_draws_at_its_physical_size_is_cut_as_it_is() {
        assert_eq!(
            drawn_area(PROBE_FRAME, PROBE_OUTER, (1072, 918)),
            (14, 0, 1044, 904)
        );
        // No frame inside the rectangle: the whole of it.
        assert_eq!(
            drawn_area(Rect::new(0, 0, 1072, 918), PROBE_OUTER, (1072, 918)),
            (0, 0, 1072, 918)
        );
    }

    #[test]
    fn the_frame_of_a_window_the_system_scales_is_found_in_its_smaller_picture() {
        // Not aware of the display's scale: it draws itself at 96 DPI, half its physical size.
        assert_eq!(
            drawn_area(PROBE_FRAME, PROBE_OUTER, (536, 459)),
            (7, 0, 522, 452)
        );
        // At 150%, where the borders are not whole pixels of the drawn picture: rounded.
        assert_eq!(
            drawn_area(
                Rect::new(11, 0, 783, 678),
                ScreenSize {
                    width: 805,
                    height: 689
                },
                (536, 459)
            ),
            (7, 0, 522, 452)
        );
        // Aware of the system's scale only, on a display with a smaller one: a larger picture.
        assert_eq!(
            drawn_area(
                Rect::new(7, 0, 522, 452),
                ScreenSize {
                    width: 536,
                    height: 459
                },
                (1072, 918)
            ),
            (14, 0, 1044, 904)
        );
    }

    #[test]
    fn the_frame_found_in_a_drawn_picture_stays_inside_it_and_is_never_empty() {
        let outer = ScreenSize {
            width: 100,
            height: 80,
        };
        assert_eq!(
            drawn_area(Rect::new(-10, -10, 200, 200), outer, (50, 40)),
            (0, 0, 50, 40)
        );
        assert_eq!(
            drawn_area(Rect::new(99, 79, 1, 1), outer, (50, 40)),
            (49, 39, 1, 1)
        );
        assert_eq!(
            drawn_area(Rect::new(500, 500, 0, 0), outer, (50, 40)),
            (49, 39, 1, 1)
        );
    }

    /// A window drawn at half its physical size fills the whole picture, and what it drew lands
    /// where it is on screen: where the numbers from its controls' physical rectangles go.
    #[test]
    fn a_window_drawn_at_half_size_fills_its_picture_where_it_is_on_screen() {
        // Drawn 40x30 (a border of 2 on the left, right and bottom), physically 80x60; a red block at
        // 10..20 x 8..14 of the drawn picture, the rest grey.
        let (drawn_width, drawn_height) = (40u32, 30u32);
        let bgra: Vec<u8> = (0..drawn_width * drawn_height)
            .flat_map(|i| {
                let (x, y) = (i % drawn_width, i / drawn_width);
                if (10..20).contains(&x) && (8..14).contains(&y) {
                    [0, 0, 255, 0]
                } else {
                    [128, 128, 128, 0]
                }
            })
            .collect();
        let frame = Rect::new(4, 0, 72, 56);
        let area = drawn_area(
            frame,
            ScreenSize {
                width: 80,
                height: 60,
            },
            (drawn_width, drawn_height),
        );
        assert_eq!(area, (2, 0, 36, 28));
        let cut = crop_bgra(&bgra, drawn_width, area);
        let image = bgra_to_rgb_image(&cut, area.2, area.3, (72, 56));
        // On screen the block is at 20..40 x 16..28 of the rectangle, 16..36 x 16..28 of the frame.
        let red = |x: u32, y: u32| {
            let [r, g, b] = image.get_pixel(x, y).0;
            r > 200 && g < 60 && b < 60
        };
        assert!(red(17, 17) && red(34, 26) && red(26, 22));
        assert!(!red(13, 22) && !red(39, 22) && !red(26, 13) && !red(26, 31));
        // The bottom-right corner is the window's grey, not black.
        assert!(image
            .get_pixel(71, 55)
            .0
            .iter()
            .all(|&c| (126..=130).contains(&c)));
    }

    /// The BitBlt/GetDIBits path on a memory bitmap the test paints itself (left half blue, right half
    /// red). The screen is not read: its device context is only asked for the bitmap's format.
    #[test]
    fn copies_a_device_context_as_top_down_bgra() {
        use windows::Win32::Foundation::{COLORREF, RECT};
        use windows::Win32::Graphics::Gdi::{CreateSolidBrush, FillRect};
        // SAFETY: every object created is released below.
        let pixels = unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, 8, 4);
            ReleaseDC(None, screen);
            let previous = SelectObject(memory, HGDIOBJ(bitmap.0));
            // COLORREF is 0x00BBGGRR.
            let red = CreateSolidBrush(COLORREF(0x0000_00ff));
            let blue = CreateSolidBrush(COLORREF(0x00ff_0000));
            FillRect(
                memory,
                &RECT {
                    left: 0,
                    top: 0,
                    right: 8,
                    bottom: 4,
                },
                red,
            );
            FillRect(
                memory,
                &RECT {
                    left: 0,
                    top: 0,
                    right: 4,
                    bottom: 2,
                },
                blue,
            );
            let pixels = copy_dc_bgra(memory, 8, 4);
            SelectObject(memory, previous);
            let _ = DeleteObject(HGDIOBJ(red.0));
            let _ = DeleteObject(HGDIOBJ(blue.0));
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(memory);
            pixels
        }
        .unwrap();
        assert_eq!(pixels.len(), 8 * 4 * 4);
        let at = |x: usize, y: usize| &pixels[(y * 8 + x) * 4..(y * 8 + x) * 4 + 3];
        // Top-down: the blue block is in the top-left corner, the rest is red; bytes are B, G, R.
        assert_eq!(at(0, 0), [255, 0, 0]);
        assert_eq!(at(3, 1), [255, 0, 0]);
        assert_eq!(at(4, 0), [0, 0, 255]);
        assert_eq!(at(0, 2), [0, 0, 255]);
        assert_eq!(at(7, 3), [0, 0, 255]);
        // And it turns into the RGB image the model gets.
        let image = bgra_to_rgb_image(&pixels, 8, 4, (8, 4));
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255]);
        assert_eq!(image.get_pixel(7, 3).0, [255, 0, 0]);
    }

    #[test]
    fn the_extended_keys_are_the_arrows_and_the_navigation_block() {
        for name in [
            "up", "down", "left", "right", "home", "end", "pageup", "pagedown", "insert", "delete",
        ] {
            assert!(EXTENDED.contains(&virtual_key(name).unwrap()), "{name}");
        }
        assert!(!EXTENDED.contains(&virtual_key("enter").unwrap()));
    }

    /// Acts on the real desktop: reads the real screen size and cursor, which is harmless, but it is kept
    /// out of the normal run with the rest of the real-driver tests. Run with `--ignored`.
    #[tokio::test]
    #[ignore = "uses the real desktop"]
    async fn the_real_screen_and_cursor_can_be_read() {
        let driver = WindowsDriver::new().unwrap();
        let size = driver.screen_size().await.unwrap();
        assert!(size.width > 0 && size.height > 0);
        let (x, y) = driver.cursor_position().await.unwrap();
        assert!(x >= 0 && y >= 0);
    }

    /// Captures the user's real screen. Run with `--ignored`.
    #[tokio::test]
    #[ignore = "captures the real screen"]
    async fn the_real_screen_can_be_captured_as_a_png() {
        let driver = WindowsDriver::new().unwrap();
        let shot = driver.screenshot(1280, 800).await.unwrap();
        assert!(shot.width <= 1280 && shot.height <= 800);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&shot.data)
            .unwrap();
        assert_eq!(&bytes[..4], &[0x89, 0x50, 0x4e, 0x47]);
    }
}
