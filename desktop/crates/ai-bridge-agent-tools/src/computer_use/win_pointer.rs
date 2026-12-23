//! Windows: voice control's own pointer, an arrow in the colour of its drawings that glides to where
//! it clicks. It is how the user sees that the app uses the computer, in place of the frame an agent
//! puts around the screens (`win_frame`).
//!
//! It is a window like a drawing of `win_marks`, and of the same class: clicks go through it, it never
//! takes the focus, and screen captures leave it out. A step never waits for it.

use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, GetCursorPos, PeekMessageW, SetWindowPos, HWND_TOPMOST, MSG,
    PM_REMOVE, SWP_NOACTIVATE, SWP_NOSIZE,
};

use super::driver::Rect;
use super::win_marks::{fade, ink, put, scale_at, size, Canvas, EDGE, PAPER};

/// How long the way to a new place takes.
const GLIDE: Duration = Duration::from_millis(180);
/// How long it stays after the last step: the next one of a command usually comes sooner.
const STAYS: Duration = Duration::from_secs(4);
const FADE: Duration = Duration::from_millis(200);
const GLIDE_STEP: Duration = Duration::from_millis(8);
const REST_STEP: Duration = Duration::from_millis(60);

/// The arrow at 96 dpi with its tip at (0, 0): larger than the system's, which lies on top of it.
const ARROW: [(f64, f64); 7] = [
    (0.0, 0.0),
    (0.0, 27.0),
    (6.2, 21.2),
    (10.6, 31.2),
    (15.4, 29.2),
    (11.0, 19.4),
    (19.6, 19.4),
];
const BORDER: f64 = 2.0;
const SHADE: f64 = 1.5;

/// Where the pointer is going, and until when it shows.
#[derive(Debug, Clone, Copy)]
struct Aim {
    from: (f64, f64),
    to: (f64, f64),
    since: Instant,
    until: Instant,
}

impl Aim {
    /// Fast at first and slow at the end, like a hand.
    fn place(&self, now: Instant) -> (f64, f64) {
        let along = now.saturating_duration_since(self.since).as_secs_f64() / GLIDE.as_secs_f64();
        let along = 1.0 - (1.0 - along.min(1.0)).powi(3);
        let between = |a: f64, b: f64| a + (b - a) * along;
        (
            between(self.from.0, self.to.0),
            between(self.from.1, self.to.1),
        )
    }

    fn alpha(&self, now: Instant) -> f64 {
        let late = now.saturating_duration_since(self.until).as_secs_f64();
        (1.0 - late / FADE.as_secs_f64()).max(0.0)
    }

    fn glides(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < GLIDE
    }

    fn gone(&self, now: Instant) -> bool {
        now >= self.until + FADE
    }
}

static AIM: Mutex<Option<Aim>> = Mutex::new(None);
static MOVED: Condvar = Condvar::new();
static THREAD: Once = Once::new();

/// A step at a place: the pointer goes there, from where it is or from the user's own. A step at no
/// place keeps it where it is.
pub(super) fn show(at: Option<(i64, i64)>) {
    {
        let mut aim = AIM.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let shown = aim.filter(|aim| !aim.gone(now));
        *aim = match (at, shown) {
            (Some((x, y)), shown) => {
                let to = (x as f64, y as f64);
                Some(Aim {
                    from: shown.map_or_else(|| users_pointer().unwrap_or(to), |aim| aim.place(now)),
                    to,
                    since: now,
                    until: now + STAYS,
                })
            }
            (None, Some(aim)) => Some(Aim {
                until: now + STAYS,
                ..aim
            }),
            (None, None) => return,
        };
    }
    MOVED.notify_one();
    THREAD.call_once(|| {
        std::thread::spawn(draw);
    });
}

fn users_pointer() -> Option<(f64, f64)> {
    let mut at = POINT::default();
    // SAFETY: an out-pointer to a local.
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some((f64::from(at.x), f64::from(at.y)))
}

fn draw() {
    loop {
        drop(
            MOVED
                .wait_while(AIM.lock().unwrap_or_else(|e| e.into_inner()), |aim| {
                    aim.is_none_or(|aim| aim.gone(Instant::now()))
                })
                .unwrap_or_else(|e| e.into_inner()),
        );
        // The window, and what it was drawn for: another scale or colour takes another one.
        let mut open: Option<(HWND, (f64, [f64; 3]))> = None;
        loop {
            let guard = AIM.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let Some(aim) = guard.filter(|aim| !aim.gone(now)) else {
                break;
            };
            drop(guard);
            let look = (scale_at(aim.to.0 as i64, aim.to.1 as i64) * size(), ink());
            if open.is_some_and(|(_, drawn)| drawn != look) {
                close(open.take());
            }
            if open.is_none() {
                open = put(&arrow(look.0, look.1), true).map(|hwnd| (hwnd, look));
            }
            let Some((hwnd, _)) = open else { break };
            let (x, y) = aim.place(now);
            let margin = margin(look.0);
            // SAFETY: a live window of this thread; it takes no focus.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x.round() as i32 - margin as i32,
                    y.round() as i32 - margin as i32,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
            fade(hwnd, (aim.alpha(now) * 255.0) as u8);
            pump();
            let moving = aim.glides(now) || aim.alpha(now) < 1.0;
            // A new step is followed at once.
            drop(MOVED.wait_timeout(
                AIM.lock().unwrap_or_else(|e| e.into_inner()),
                if moving { GLIDE_STEP } else { REST_STEP },
            ));
        }
        close(open);
        // Nothing to draw with: not asked for again until the next step.
        let mut aim = AIM.lock().unwrap_or_else(|e| e.into_inner());
        if open.is_none() {
            *aim = None;
        }
    }
}

fn close(window: Option<(HWND, (f64, [f64; 3]))>) {
    if let Some((hwnd, _)) = window {
        // SAFETY: a live window of this thread.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: an out-pointer to a local; the messages go to this thread's own windows.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

/// How far the window reaches past the tip of the arrow.
fn margin(scale: f64) -> i64 {
    ((BORDER + SHADE) * scale).ceil() as i64 + 1
}

/// How far a place is from the edge of the arrow; negative is inside.
fn distance(x: f64, y: f64) -> f64 {
    let (mut nearest, mut inside) = (f64::MAX, false);
    for (at, a) in ARROW.iter().enumerate() {
        let b = ARROW[(at + 1) % ARROW.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let along = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        nearest = nearest.min((x - a.0 - along * dx).hypot(y - a.1 - along * dy));
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * dx / dy {
            inside = !inside;
        }
    }
    if inside {
        -nearest
    } else {
        nearest
    }
}

/// The arrow's pixels: the ink, a white border and a thin dark edge, so it shows on any window.
fn arrow(scale: f64, ink: [f64; 3]) -> Canvas {
    let margin = margin(scale);
    let reach = |side: fn(&(f64, f64)) -> f64| {
        (ARROW.iter().map(side).fold(0.0, f64::max) * scale).ceil() as i64 + 2 * margin
    };
    let area = Rect::new(0, 0, reach(|p| p.0), reach(|p| p.1));
    let mut canvas = Canvas::new(area);
    for y in 0..area.height {
        for x in 0..area.width {
            let on = |n: i64| ((n - margin) as f64 + 0.5) / scale;
            let away = distance(on(x), on(y)) * scale;
            let cover = |edge: f64| (edge * scale - away + 0.5).clamp(0.0, 1.0);
            canvas.over(x, y, EDGE, cover(BORDER + SHADE) * 0.55);
            canvas.over(x, y, PAPER, cover(BORDER));
            canvas.over(x, y, ink, cover(0.0));
        }
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect};

    const INK: [f64; 3] = [255.0, 122.0, 26.0];

    #[test]
    fn the_pointer_glides_to_the_step_and_goes_when_no_other_comes() {
        let since = Instant::now();
        let aim = Aim {
            from: (100.0, 100.0),
            to: (300.0, 200.0),
            since,
            until: since + STAYS,
        };
        assert_eq!(aim.place(since), (100.0, 100.0));
        let (x, y) = aim.place(since + GLIDE / 2);
        assert!(x > 200.0 && x < 300.0 && y > 150.0 && y < 200.0, "{x} {y}");
        assert_eq!(aim.place(since + GLIDE), (300.0, 200.0));
        assert_eq!(aim.alpha(since + STAYS), 1.0);
        assert!(aim.alpha(since + STAYS + FADE / 2) < 0.6);
        assert!(!aim.gone(since + STAYS));
        assert!(aim.gone(since + STAYS + FADE));
    }

    #[test]
    fn the_arrow_points_with_its_tip_and_is_the_colour_of_the_drawings() {
        for scale in [1.0, 1.5, 3.0] {
            let canvas = arrow(scale, INK);
            let at = |x: f64, y: f64| {
                let on = |n: f64| (n * scale) as i64 + margin(scale);
                canvas.pixels[(on(y) * canvas.area.width + on(x)) as usize]
            };
            assert_eq!(at(4.0, 14.0), [26, 122, 255, 255], "inside, at {scale}");
            assert_eq!(at(0.0, 0.0)[3], 255, "the tip, at {scale}");
            assert_eq!(at(18.0, 4.0)[3], 0, "beside it, at {scale}");
            // Nothing is cut off at the sides.
            let (width, height) = (canvas.area.width, canvas.area.height);
            let edge = |x: i64, y: i64| canvas.pixels[(y * width + x) as usize][3];
            assert!((0..width).all(|x| edge(x, 0) == 0 && edge(x, height - 1) == 0));
            assert!((0..height).all(|y| edge(0, y) == 0 && edge(width - 1, y) == 0));
            // Premultiplied: no channel is above the alpha, or Windows would draw it wrong.
            assert!(canvas
                .pixels
                .iter()
                .all(|[b, g, r, a]| b <= a && g <= a && r <= a));
        }
    }

    /// The real screen: run by hand with `--ignored`. `POINTER_PICTURE` is a path for its picture.
    #[test]
    #[ignore = "draws on the real screen"]
    fn the_pointer_is_drawn_and_stays_out_of_captures() {
        if let Ok(path) = std::env::var("POINTER_PICTURE") {
            let canvas = arrow(4.0, INK);
            let (width, height) = (canvas.area.width as u32, canvas.area.height as u32);
            image::RgbImage::from_fn(width, height, |x, y| {
                let [b, g, r, a] = canvas.pixels[(y * width + x) as usize];
                let under = (255 - a) as f64 * if x < width / 2 { 0.95 } else { 0.15 };
                let mix = |c: u8| (f64::from(c) + under).min(255.0) as u8;
                image::Rgb([mix(r), mix(g), mix(b)])
            })
            .save(path)
            .unwrap();
        }
        let picture = || super::super::win_driver::capture_bgra(700, 500).unwrap();
        // Where its tip is, while it is on the screen.
        let tip = || {
            let class: Vec<u16> = format!("{}\0", super::super::win_marks::CLASS_NAME)
                .encode_utf16()
                .collect();
            let mut at = windows::Win32::Foundation::RECT::default();
            // SAFETY: a class name that ends in a null and an out-pointer to a local.
            unsafe {
                let hwnd = FindWindowW(PCWSTR(class.as_ptr()), None).ok()?;
                GetWindowRect(hwnd, &mut at).ok()?;
            }
            let margin = margin(scale_at(400, 300) * size()) as i32;
            Some((at.left + margin, at.top + margin))
        };
        let before = picture();
        assert_eq!(tip(), None);
        show(Some((400, 300)));
        std::thread::sleep(GLIDE * 3);
        assert_eq!(tip(), Some((400, 300)));
        let inside = ((314 * 700 + 404) * 4) as usize;
        assert_eq!(picture()[inside..inside + 3], before[inside..inside + 3]);
        show(Some((600, 420)));
        std::thread::sleep(GLIDE * 3);
        assert_eq!(tip(), Some((600, 420)));
        std::thread::sleep(STAYS + FADE);
        assert_eq!(tip(), None);
    }
}
