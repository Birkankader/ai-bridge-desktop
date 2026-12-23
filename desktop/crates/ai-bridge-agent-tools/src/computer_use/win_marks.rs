//! Windows: what the agent draws over the screen for the user: a ring on a button, an arrow, a box,
//! words, the numbered steps of an explanation.
//!
//! Every mark is a small window of its own with an alpha per pixel, made and moved on one thread.
//! Clicks go through it, it never takes the focus, and screen captures leave it out, so the model
//! never takes its own drawing for a part of the app. A drawing the pointer rests on shows an X, the
//! one thing here that takes a click: it takes that drawing away. The windows belong to this helper process and
//! go with it.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GetDC,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_WORDBREAK, HDC,
    HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect,
    PeekMessageW, RegisterClassW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_HIDE, SW_SHOWNA, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

use super::driver::{Mark, MarkShape, Rect};

/// The marks' window class, which the desktop reader skips by this name.
pub(super) const CLASS_NAME: &str = "AIBridgeComputerUseMark";
const CLASS: PCWSTR = w!("AIBridgeComputerUseMark");

/// Colours that stand out on light and on dark windows, with a graphite edge under them. The first
/// is the usual one.
const INKS: [(&str, [f64; 3]); 4] = [
    ("orange", [255.0, 122.0, 26.0]),
    ("blue", [46.0, 155.0, 255.0]),
    ("green", [43.0, 201.0, 110.0]),
    ("pink", [255.0, 77.0, 157.0]),
];
/// Which of [`INKS`], and the size in hundredths.
static INK: AtomicUsize = AtomicUsize::new(0);
static PERCENT: AtomicUsize = AtomicUsize::new(100);
pub(super) const EDGE: [f64; 3] = [0x17 as f64, 0x1A as f64, 0x20 as f64];
pub(super) const PAPER: [f64; 3] = [0xFF as f64, 0xFF as f64, 0xFF as f64];

const FADE: Duration = Duration::from_millis(140);
const STEP: Duration = Duration::from_millis(25);
/// How long the pointer rests on a drawing before its X shows, and stays after it left.
const RESTS: Duration = Duration::from_millis(350);
const LEAVES: Duration = Duration::from_millis(700);
/// More marks than this at once say nothing; the oldest go.
const MOST: usize = 40;

/// From one point to another, in pixels.
type Line = ((f64, f64), (f64, f64));

#[derive(Default)]
struct Wanted {
    marks: Vec<(u64, Mark, Instant)>,
    next: u64,
}

static WANTED: Mutex<Option<Wanted>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
static THREAD: Once = Once::new();

/// How the marks drawn from now on look.
pub(super) fn set_style(size: f64, colour: &str) {
    let ink = INKS.iter().position(|(name, _)| *name == colour);
    INK.store(ink.unwrap_or(0), Ordering::Relaxed);
    PERCENT.store((size.clamp(0.5, 3.0) * 100.0) as usize, Ordering::Relaxed);
}

pub(super) fn ink() -> [f64; 3] {
    INKS[INK.load(Ordering::Relaxed)].1
}

/// How large drawings are, 1 being the usual size.
pub(super) fn size() -> f64 {
    PERCENT.load(Ordering::Relaxed) as f64 / 100.0
}

pub(super) fn show(marks: Vec<Mark>) {
    {
        let mut wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = wanted.get_or_insert_with(Wanted::default);
        let now = Instant::now();
        for mark in marks {
            wanted.next += 1;
            wanted.marks.push((wanted.next, mark, now));
        }
        let extra = wanted.marks.len().saturating_sub(MOST);
        wanted.marks.drain(..extra);
    }
    CHANGED.notify_one();
    THREAD.call_once(|| {
        std::thread::spawn(draw);
    });
}

pub(super) fn clear() {
    if let Some(wanted) = WANTED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        wanted.marks.clear();
    }
    CHANGED.notify_one();
}

/// The window of the X, zero while there is none, and whether it was clicked.
static CROSS: AtomicIsize = AtomicIsize::new(0);
static CROSSED: AtomicBool = AtomicBool::new(false);
/// Until when no X shows, because the agent itself uses the mouse.
static QUIET: Mutex<Option<Instant>> = Mutex::new(None);

/// The agent is about to press something: its own click must never land on an X.
pub(super) fn make_way() {
    if WANTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_none_or(|wanted| wanted.marks.is_empty())
    {
        return;
    }
    *QUIET.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Instant::now() + Duration::from_secs(1));
    let cross = CROSS.load(Ordering::Relaxed);
    if cross != 0 {
        // SAFETY: a window of this process, or one that is gone, which fails.
        let _ = unsafe { ShowWindow(HWND(cross as *mut _), SW_HIDE) };
    }
}

/// The X of the drawing under the pointer.
#[derive(Default)]
struct Cross {
    /// The drawing the pointer is on, since when, and when it was last there.
    over: Option<(u64, Instant, Instant)>,
    shown: Option<(u64, HWND)>,
}

impl Cross {
    /// Follows the pointer; the drawing whose X was clicked.
    fn follow(&mut self, open: &[(u64, HWND, Instant, Option<Duration>)]) -> Option<u64> {
        let crossed = CROSSED.swap(false, Ordering::Relaxed);
        if let Some((id, _)) = self.shown.filter(|_| crossed) {
            self.hide();
            return Some(id);
        }
        let now = Instant::now();
        let quiet = QUIET
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|until| now < until);
        let gone = |id: u64| !open.iter().any(|(other, ..)| *other == id);
        if quiet || self.over.is_some_and(|(id, ..)| gone(id)) {
            self.over = None;
            self.hide();
            return None;
        }
        let mut at = POINT::default();
        // SAFETY: an out-pointer to a local.
        if unsafe { GetCursorPos(&mut at) }.is_err() {
            return None;
        }
        let at = (i64::from(at.x), i64::from(at.y));
        let on = |hwnd: HWND| area_of(hwnd).is_some_and(|area| area.contains(at.0, at.1));
        let under = match self.shown.filter(|(_, hwnd)| on(*hwnd)) {
            Some((id, _)) => Some(id),
            // The newest is on top.
            None => open
                .iter()
                .rev()
                .find(|(_, hwnd, ..)| on(*hwnd))
                .map(|(id, ..)| *id),
        };
        match (under, &mut self.over) {
            (Some(id), Some((over, _, last))) if id == *over => *last = now,
            (None, Some((_, _, last))) if now.duration_since(*last) < LEAVES => {}
            _ => {
                self.over = under.map(|id| (id, now, now));
                self.hide();
            }
        }
        let (id, since, _) = self.over?;
        if self.shown.is_none() && now.duration_since(since) >= RESTS {
            let area = open
                .iter()
                .find(|(other, ..)| *other == id)
                .and_then(|(_, hwnd, ..)| area_of(*hwnd))?;
            let hwnd = put(&cross(area)?, false)?;
            fade(hwnd, 255);
            CROSS.store(hwnd.0 as isize, Ordering::Relaxed);
            self.shown = Some((id, hwnd));
        }
        None
    }

    fn hide(&mut self) {
        CROSS.store(0, Ordering::Relaxed);
        if let Some((_, hwnd)) = self.shown.take() {
            // SAFETY: a live window of this thread.
            let _ = unsafe { DestroyWindow(hwnd) };
        }
    }
}

fn area_of(hwnd: HWND) -> Option<Rect> {
    let mut rect = RECT::default();
    // SAFETY: an out-pointer to a local.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(Rect::new(
        i64::from(rect.left),
        i64::from(rect.top),
        i64::from(rect.right - rect.left),
        i64::from(rect.bottom - rect.top),
    ))
}

/// The X for a drawing that takes up `area`: on its upper right corner.
fn cross(area: Rect) -> Option<Canvas> {
    let screen = display_of(area.right() - 1, area.y)?;
    let scale = scale_at(area.right() - 1, area.y);
    let side = (24.0 * scale) as i64;
    let place = Rect::new(
        (area.right() - side / 2).clamp(screen.x, (screen.right() - side).max(screen.x)),
        (area.y - side / 2).clamp(screen.y, (screen.bottom() - side).max(screen.y)),
        side,
        side,
    );
    let mut canvas = Canvas::new(place);
    canvas.plate(place, side as f64 / 2.0, EDGE, 1.0);
    let (x, y) = (place.x as f64, place.y as f64);
    let (from, to) = (side as f64 * 0.34, side as f64 * 0.66);
    for line in [
        ((x + from, y + from), (x + to, y + to)),
        ((x + to, y + from), (x + from, y + to)),
    ] {
        canvas.stroke(line.0, line.1, 2.2 * scale, PAPER, 1.0);
    }
    Some(canvas)
}

/// How visible a mark is: it fades in, stays, and fades out.
fn alpha(age: Duration, lasts: Option<Duration>) -> f64 {
    let into = (age.as_secs_f64() / FADE.as_secs_f64()).min(1.0);
    let out = lasts.map_or(1.0, |lasts| {
        (lasts.saturating_sub(age).as_secs_f64() / FADE.as_secs_f64()).min(1.0)
    });
    into.min(out)
}

fn draw() {
    let mut open: Vec<(u64, HWND, Instant, Option<Duration>)> = Vec::new();
    let mut on_top = Instant::now();
    let mut cross = Cross::default();
    loop {
        let marks: Vec<(u64, Mark, Instant)> = {
            let guard = WANTED.lock().unwrap_or_else(|e| e.into_inner());
            let mut guard = if open.is_empty() {
                CHANGED
                    .wait_while(guard, |wanted| {
                        wanted.as_ref().is_none_or(|w| w.marks.is_empty())
                    })
                    .unwrap_or_else(|e| e.into_inner())
            } else {
                guard
            };
            let wanted = guard.get_or_insert_with(Wanted::default);
            wanted
                .marks
                .retain(|(_, mark, since)| mark.lasts.is_none_or(|l| since.elapsed() < l));
            wanted.marks.clone()
        };
        open.retain(|(id, hwnd, _, _)| {
            let kept = marks.iter().any(|(wanted, _, _)| wanted == id);
            if !kept {
                // SAFETY: a live window of this thread.
                let _ = unsafe { DestroyWindow(*hwnd) };
            }
            kept
        });
        for (id, mark, since) in &marks {
            if !open.iter().any(|(shown, ..)| shown == id) {
                if let Some(hwnd) = open_window(mark) {
                    open.push((*id, hwnd, *since, mark.lasts));
                }
            }
        }
        if let Some(id) = cross.follow(&open) {
            if let Some(wanted) = WANTED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                wanted.marks.retain(|(shown, ..)| *shown != id);
            }
        }
        for (_, hwnd, since, lasts) in &open {
            fade(*hwnd, (alpha(since.elapsed(), *lasts) * 255.0) as u8);
        }
        if on_top.elapsed() > Duration::from_secs(1) {
            on_top = Instant::now();
            // The X last, so it stays over its drawing.
            for hwnd in open
                .iter()
                .map(|(_, hwnd, ..)| hwnd)
                .chain(cross.shown.iter().map(|(_, hwnd)| hwnd))
            {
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
        let mut message = MSG::default();
        // SAFETY: an out-pointer to a local; the messages go to this thread's own windows.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(STEP);
    }
}

unsafe extern "system" fn window_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Only the X takes the mouse, and never the focus.
    match message {
        WM_LBUTTONDOWN => {
            CROSSED.store(true, Ordering::Relaxed);
            return LRESULT(0);
        }
        // MA_NOACTIVATE
        WM_MOUSEACTIVATE => return LRESULT(3),
        _ => {}
    }
    // SAFETY: the arguments Windows gave this procedure, passed on unchanged.
    DefWindowProcW(hwnd, message, wparam, lparam)
}

fn register_class() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        // SAFETY: a class of static names and a procedure that only calls the system's.
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_procedure),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                lpszClassName: CLASS,
                ..Default::default()
            });
        }
    });
}

/// The display scale at a place, 1 at 96 dpi.
pub(super) fn scale_at(x: i64, y: i64) -> f64 {
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: plain queries with out-pointers to locals.
    unsafe {
        let monitor = windows::Win32::Graphics::Gdi::MonitorFromPoint(
            POINT {
                x: x as i32,
                y: y as i32,
            },
            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
        );
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    f64::from(dpi_x) / 96.0
}

// --- Drawing ----------------------------------------------------------------------------------------

/// Premultiplied `[b, g, r, a]` pixels of one mark, and where on the screen they go.
pub(super) struct Canvas {
    pub area: Rect,
    pub pixels: Vec<[u8; 4]>,
}

impl Canvas {
    pub(super) fn new(area: Rect) -> Self {
        Self {
            area,
            pixels: vec![[0; 4]; (area.width * area.height) as usize],
        }
    }

    pub(super) fn over(&mut self, x: i64, y: i64, color: [f64; 3], alpha: f64) {
        if alpha <= 0.0 || x < 0 || y < 0 || x >= self.area.width || y >= self.area.height {
            return;
        }
        let pixel = &mut self.pixels[(y * self.area.width + x) as usize];
        let keep = 1.0 - alpha;
        let mix = |under: u8, over: f64| {
            (f64::from(under) * keep + over * alpha).round().min(255.0) as u8
        };
        *pixel = [
            mix(pixel[0], color[2]),
            mix(pixel[1], color[1]),
            mix(pixel[2], color[0]),
            mix(pixel[3], 255.0),
        ];
    }

    /// A line of `width` with round ends, in screen coordinates; a line of no length is a dot.
    fn stroke(
        &mut self,
        from: (f64, f64),
        to: (f64, f64),
        width: f64,
        color: [f64; 3],
        alpha: f64,
    ) {
        let (ox, oy) = (self.area.x as f64, self.area.y as f64);
        let (ax, ay, bx, by) = (from.0 - ox, from.1 - oy, to.0 - ox, to.1 - oy);
        let half = width / 2.0;
        let (dx, dy) = (bx - ax, by - ay);
        let length = dx * dx + dy * dy;
        let left = (ax.min(bx) - half - 1.0).floor().max(0.0) as i64;
        let right = (ax.max(bx) + half + 1.0).ceil().min(self.area.width as f64) as i64;
        let top = (ay.min(by) - half - 1.0).floor().max(0.0) as i64;
        let bottom = (ay.max(by) + half + 1.0)
            .ceil()
            .min(self.area.height as f64) as i64;
        for y in top..bottom {
            for x in left..right {
                let (px, py) = (x as f64 + 0.5 - ax, y as f64 + 0.5 - ay);
                let along = if length > 0.0 {
                    ((px * dx + py * dy) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let distance = (px - along * dx).hypot(py - along * dy);
                self.over(x, y, color, (half - distance + 0.5).clamp(0.0, 1.0) * alpha);
            }
        }
    }

    /// A drawn line: the graphite edge first, then the ink.
    fn ink(&mut self, lines: &[Line], width: f64, edge: f64) {
        for (from, to) in lines {
            self.stroke(*from, *to, width + 2.0 * edge, EDGE, 0.55);
        }
        for (from, to) in lines {
            self.stroke(*from, *to, width, ink(), 1.0);
        }
    }

    /// A filled box with round corners.
    fn plate(&mut self, area: Rect, radius: f64, color: [f64; 3], alpha: f64) {
        let (x0, y0) = ((area.x - self.area.x) as f64, (area.y - self.area.y) as f64);
        let (half_w, half_h) = (area.width as f64 / 2.0, area.height as f64 / 2.0);
        for y in 0..area.height {
            for x in 0..area.width {
                let dx = ((x as f64 + 0.5 - half_w).abs() - (half_w - radius)).max(0.0);
                let dy = ((y as f64 + 0.5 - half_h).abs() - (half_h - radius)).max(0.0);
                let cover = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                self.over(x0 as i64 + x, y0 as i64 + y, color, cover * alpha);
            }
        }
    }
}

type Lines = Vec<Line>;

fn ellipse(area: &Rect) -> Lines {
    let (cx, cy) = (
        area.x as f64 + area.width as f64 / 2.0,
        area.y as f64 + area.height as f64 / 2.0,
    );
    // Around the corners of the rectangle, not through them.
    let (rx, ry) = (
        area.width as f64 / 2.0 * std::f64::consts::SQRT_2,
        area.height as f64 / 2.0 * std::f64::consts::SQRT_2,
    );
    let at = |step: usize| {
        let angle = step as f64 / 64.0 * std::f64::consts::TAU;
        (cx + rx * angle.cos(), cy + ry * angle.sin())
    };
    (0..64).map(|step| (at(step), at(step + 1))).collect()
}

/// The lines of a shape, and the width of the ink.
fn lines_of(shape: &MarkShape, scale: f64) -> (Lines, f64) {
    let point = |p: (i64, i64)| (p.0 as f64, p.1 as f64);
    match shape {
        MarkShape::Point { x, y } => {
            let radius = (17.0 * scale) as i64;
            let ring = Rect::new(
                x - (radius as f64 / std::f64::consts::SQRT_2) as i64,
                y - (radius as f64 / std::f64::consts::SQRT_2) as i64,
                (radius as f64 * std::f64::consts::SQRT_2) as i64,
                (radius as f64 * std::f64::consts::SQRT_2) as i64,
            );
            let mut lines = ellipse(&ring);
            lines.push((point((*x, *y)), point((*x, *y))));
            (lines, 4.0 * scale)
        }
        MarkShape::Box(r) => {
            let pad = (4.0 * scale) as i64;
            let (l, t, right, b) = (r.x - pad, r.y - pad, r.right() + pad, r.bottom() + pad);
            (
                vec![
                    (point((l, t)), point((right, t))),
                    (point((right, t)), point((right, b))),
                    (point((right, b)), point((l, b))),
                    (point((l, b)), point((l, t))),
                ],
                3.5 * scale,
            )
        }
        MarkShape::Circle(r) => (ellipse(r), 3.5 * scale),
        MarkShape::Line { from, to } => (vec![(point(*from), point(*to))], 4.0 * scale),
        MarkShape::Arrow { from, to } => {
            let (a, b) = (point(*from), point(*to));
            let angle = (b.1 - a.1).atan2(b.0 - a.0);
            let head = (18.0 * scale).min((b.0 - a.0).hypot(b.1 - a.1) * 0.6);
            let wing = |turn: f64| {
                (
                    b.0 - head * (angle + turn).cos(),
                    b.1 - head * (angle + turn).sin(),
                )
            };
            (vec![(a, b), (b, wing(0.5)), (b, wing(-0.5))], 4.5 * scale)
        }
        MarkShape::Label { .. } | MarkShape::Number { .. } => (Vec::new(), 0.0),
    }
}

/// Where the words of a mark go: their plate's middle at the bottom of the shape, or on it.
fn words_anchor(shape: &MarkShape, scale: f64) -> (i64, i64, bool) {
    let gap = (14.0 * scale) as i64;
    match shape {
        MarkShape::Point { x, y } => (*x, y + 2 * gap, false),
        MarkShape::Box(r) => (r.x + r.width / 2, r.bottom() + gap, false),
        MarkShape::Circle(r) => (
            r.x + r.width / 2,
            r.bottom() + (r.height as f64 * 0.21) as i64 + gap,
            false,
        ),
        // The words stand where the arrow starts, so it leads from them to the thing.
        MarkShape::Arrow { from, to } => (
            from.0,
            if from.1 <= to.1 {
                from.1 - gap
            } else {
                from.1 + gap
            },
            from.1 <= to.1,
        ),
        MarkShape::Line { from, to } => ((from.0 + to.0) / 2, (from.1 + to.1) / 2 + gap, false),
        MarkShape::Label { x, y } => (*x, *y, false),
        MarkShape::Number { x, y, .. } => (*x, y + 2 * gap, false),
    }
}

struct Words {
    width: i32,
    height: i32,
    /// How much of each pixel the letters cover.
    cover: Vec<u8>,
}

/// Text set in the system's interface font, at most `max_width` wide.
fn set_words(text: &str, size: f64, bold: bool, max_width: i32) -> Option<Words> {
    let mut letters: Vec<u16> = text.encode_utf16().collect();
    if letters.is_empty() {
        return None;
    }
    // SAFETY: every object made here is released here; the bitmap's memory has width x height
    // pixels of four bytes and lives until it is deleted.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let font = CreateFontW(
            -(size.round() as i32),
            0,
            0,
            0,
            if bold { 700 } else { 600 },
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(memory, HGDIOBJ(font.0));
        let mut rect = RECT {
            right: max_width,
            ..Default::default()
        };
        let layout = DT_WORDBREAK | DT_NOPREFIX | DT_CENTER;
        DrawTextW(memory, &mut letters, &mut rect, layout | DT_CALCRECT);
        let (width, height) = (rect.right.max(1), rect.bottom.max(1));
        let words = with_bitmap(memory, width, height, |pixels: &mut [[u8; 4]]| {
            let _ = SetBkMode(memory, TRANSPARENT);
            SetTextColor(memory, COLORREF(0x00FF_FFFF));
            let mut inside = RECT {
                right: width,
                bottom: height,
                ..Default::default()
            };
            DrawTextW(memory, &mut letters, &mut inside, layout);
            pixels.iter().map(|p| p[1]).collect::<Vec<u8>>()
        });
        SelectObject(memory, old_font);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        words.map(|cover| Words {
            width,
            height,
            cover,
        })
    }
}

/// Runs `work` with a top-down 32-bit bitmap of its own selected into `memory`.
///
/// # Safety
/// `memory` must be a live memory device context.
unsafe fn with_bitmap<T>(
    memory: HDC,
    width: i32,
    height: i32,
    work: impl FnOnce(&mut [[u8; 4]]) -> T,
) -> Option<T> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    let previous = SelectObject(memory, HGDIOBJ(bitmap.0));
    let pixels =
        std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), width as usize * height as usize);
    let result = work(pixels);
    SelectObject(memory, previous);
    let _ = DeleteObject(HGDIOBJ(bitmap.0));
    Some(result)
}

/// A mark's pixels.
pub(super) fn paint(mark: &Mark, screen: Rect, scale: f64) -> Option<Canvas> {
    let (lines, width) = lines_of(&mark.shape, scale);
    let edge = 1.5 * scale;
    let number = match mark.shape {
        MarkShape::Number { x, y, number } => Some((x, y, number)),
        _ => None,
    };
    let words = mark
        .text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .and_then(|text| set_words(text, 16.0 * scale, false, (380.0 * scale) as i32));
    let (pad_x, pad_y) = ((12.0 * scale) as i64, (6.0 * scale) as i64);
    let plate = words.as_ref().map(|words| {
        let (x, y, above) = words_anchor(&mark.shape, scale);
        let (w, h) = (
            i64::from(words.width) + 2 * pad_x,
            i64::from(words.height) + 2 * pad_y,
        );
        // Kept whole on the display it belongs to.
        Rect::new(
            (x - w / 2).clamp(screen.x, (screen.right() - w).max(screen.x)),
            (if above { y - h } else { y }).clamp(screen.y, (screen.bottom() - h).max(screen.y)),
            w,
            h,
        )
    });
    let badge = number.map(|(x, y, _)| {
        let side = (34.0 * scale) as i64;
        Rect::new(x - side / 2, y - side / 2, side, side)
    });
    let reach = width / 2.0 + edge + 2.0;
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    let mut include = |l: f64, t: f64, r: f64, b: f64| {
        let (a, c, d, e) = bounds.unwrap_or((l, t, r, b));
        bounds = Some((a.min(l), c.min(t), d.max(r), e.max(b)));
    };
    for (a, b) in &lines {
        include(
            a.0.min(b.0) - reach,
            a.1.min(b.1) - reach,
            a.0.max(b.0) + reach,
            a.1.max(b.1) + reach,
        );
    }
    for area in [&plate, &badge].into_iter().flatten() {
        include(
            area.x as f64,
            area.y as f64,
            area.right() as f64,
            area.bottom() as f64,
        );
    }
    let (l, t, r, b) = bounds?;
    let area = Rect::new(
        l.floor() as i64,
        t.floor() as i64,
        (r.ceil() - l.floor()) as i64,
        (b.ceil() - t.floor()) as i64,
    )
    .intersect(&screen)?;
    let mut canvas = Canvas::new(area);
    canvas.ink(&lines, width, edge);
    if let (Some((_, _, number)), Some(badge)) = (number, badge) {
        canvas.plate(badge, badge.width as f64 / 2.0, PAPER, 1.0);
        let inner = (2.0 * scale) as i64;
        let face = Rect::new(
            badge.x + inner,
            badge.y + inner,
            badge.width - 2 * inner,
            badge.height - 2 * inner,
        );
        canvas.plate(face, face.width as f64 / 2.0, ink(), 1.0);
        if let Some(digits) = set_words(&number.to_string(), 18.0 * scale, true, face.width as i32)
        {
            lay_words(&mut canvas, &digits, badge, EDGE);
        }
    }
    if let (Some(words), Some(plate)) = (&words, plate) {
        canvas.plate(plate, 9.0 * scale, EDGE, 0.94);
        lay_words(&mut canvas, words, plate, PAPER);
    }
    Some(canvas)
}

/// Puts set words in the middle of a plate.
fn lay_words(canvas: &mut Canvas, words: &Words, plate: Rect, color: [f64; 3]) {
    let x0 = plate.x - canvas.area.x + (plate.width - i64::from(words.width)) / 2;
    let y0 = plate.y - canvas.area.y + (plate.height - i64::from(words.height)) / 2;
    for y in 0..words.height {
        for x in 0..words.width {
            let cover = words.cover[(y * words.width + x) as usize];
            canvas.over(
                x0 + i64::from(x),
                y0 + i64::from(y),
                color,
                f64::from(cover) / 255.0,
            );
        }
    }
}

fn middle(shape: &MarkShape) -> (i64, i64) {
    match shape {
        MarkShape::Point { x, y } | MarkShape::Label { x, y } | MarkShape::Number { x, y, .. } => {
            (*x, *y)
        }
        MarkShape::Box(r) | MarkShape::Circle(r) => r.center(),
        MarkShape::Arrow { to, .. } | MarkShape::Line { to, .. } => *to,
    }
}

/// The display with this place on it, else the first.
fn display_of(x: i64, y: i64) -> Option<Rect> {
    let displays = super::win_apps::displays();
    displays
        .iter()
        .find(|d| d.contains(x, y))
        .or(displays.first())
        .copied()
}

fn open_window(mark: &Mark) -> Option<HWND> {
    let (x, y) = middle(&mark.shape);
    let screen = display_of(x, y)?;
    let canvas = paint(mark, screen, scale_at(x, y) * size())?;
    put(&canvas, true)
}

/// A window with these pixels, not visible yet; clicks go `through` it or to it.
pub(super) fn put(canvas: &Canvas, through: bool) -> Option<HWND> {
    register_class();
    let area = canvas.area;
    let mut style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    if through {
        style |= WS_EX_TRANSPARENT;
    }
    // SAFETY: a window of the class registered above, with no parent or parameter; the bitmap's
    // pixels are copied by the window before it is released.
    unsafe {
        let hwnd = CreateWindowExW(
            style,
            CLASS,
            PCWSTR::null(),
            WS_POPUP,
            area.x as i32,
            area.y as i32,
            area.width as i32,
            area.height as i32,
            None,
            None,
            GetModuleHandleW(None).ok().map(Into::into),
            None,
        )
        .ok()?;
        let screen_dc = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen_dc));
        with_bitmap(memory, area.width as i32, area.height as i32, |pixels| {
            pixels.copy_from_slice(&canvas.pixels);
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(screen_dc),
                Some(&POINT {
                    x: area.x as i32,
                    y: area.y as i32,
                }),
                Some(&SIZE {
                    cx: area.width as i32,
                    cy: area.height as i32,
                }),
                Some(memory),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend(0)),
                ULW_ALPHA,
            );
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen_dc);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        Some(hwnd)
    }
}

const fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
    }
}

pub(super) fn fade(hwnd: HWND, alpha: u8) {
    // SAFETY: a live window of this thread; only its blend changes.
    let _ = unsafe {
        UpdateLayeredWindow(
            hwnd,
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

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    fn mark(shape: MarkShape, text: Option<&str>) -> Mark {
        Mark {
            shape,
            text: text.map(str::to_owned),
            lasts: None,
        }
    }

    #[test]
    fn a_mark_fades_in_stays_and_fades_out() {
        let lasts = Some(Duration::from_secs(2));
        assert_eq!(alpha(Duration::ZERO, lasts), 0.0);
        assert_eq!(alpha(Duration::from_secs(1), lasts), 1.0);
        assert!(alpha(Duration::from_millis(1950), lasts) < 0.5);
        assert_eq!(alpha(Duration::from_secs(600), None), 1.0);
    }

    #[test]
    fn a_box_is_drawn_around_its_target_and_leaves_the_middle_free() {
        let target = Rect::new(100, 200, 80, 30);
        let canvas = paint(&mark(MarkShape::Box(target), None), SCREEN, 1.0).unwrap();
        assert!(canvas.area.covers(&target));
        let alpha_at = |x: i64, y: i64| {
            canvas.pixels[((y - canvas.area.y) * canvas.area.width + x - canvas.area.x) as usize][3]
        };
        assert_eq!(alpha_at(140, 215), 0);
        assert_eq!(alpha_at(140, 196), 255);
    }

    #[test]
    fn what_is_drawn_stays_on_the_display() {
        for shape in [
            MarkShape::Point { x: 2, y: 2 },
            MarkShape::Number {
                x: 1919,
                y: 1079,
                number: 12,
            },
            MarkShape::Arrow {
                from: (-50, 40),
                to: (500, 900),
            },
            MarkShape::Label { x: 1900, y: 1070 },
        ] {
            let canvas = paint(&mark(shape, Some("Şuraya tıkla")), SCREEN, 1.5).unwrap();
            assert!(SCREEN.covers(&canvas.area), "{shape:?} {:?}", canvas.area);
            assert!(canvas.pixels.iter().any(|p| p[3] == 255), "{shape:?}");
        }
        assert!(paint(&mark(MarkShape::Label { x: 5, y: 5 }, None), SCREEN, 1.0).is_none());
    }
}
