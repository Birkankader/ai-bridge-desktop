//! Does a saved place still exist? The monitor fit of a restored window.
//!
//! A window comes back where it was only when its title area is still reachable: at least
//! [`MIN_VISIBLE_PX`] by [`MIN_VISIBLE_PX`] pixels of the strip along the top of the window lie on
//! a monitor that exists now. A monitor that was unplugged, a window that was dragged half off a
//! screen and a resolution change all fail that test, and the window is centred on the primary
//! monitor instead, at its saved size, kept within that monitor and above the minimum size.
//!
//! A window that passes the test is still **fitted** to the monitor that holds most of its title
//! area: its size is cut to the work area of that monitor (but not below the minimum size) and its
//! place is pulled back so that the whole window lies on it. The size is the inner one (the page),
//! the place the outer one, so the fit counts the window's frame (title bar and borders,
//! [`Defaults::frame`]) in: with the inner size cut to the work area and the title bar on top of it, the
//! bottom of the page would lie under the taskbar. That is what a resolution or scale
//! change between two runs needs: a window saved on a 4K screen and opened on a 1080p one has its
//! title area on the screen and the rest of it far beyond. (A window that spanned two monitors
//! comes back inside the one that held most of it.)
//!
//! Everything is in physical pixels; the scale factor of a monitor turns the logical minimum size
//! into pixels. A monitor here is its **work area**, the screen without the taskbar.

use super::Geometry;

/// How many pixels, across and down, of the title area must lie on a monitor.
pub const MIN_VISIBLE_PX: i64 = 100;

/// The title area is the top strip of the window: its full width and this many pixels down (the
/// whole window, when it is shorter).
pub const TITLE_AREA_PX: u32 = 100;

/// A monitor's work area (the screen without the taskbar), in physical pixels on the virtual
/// desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Physical pixels per logical pixel (1.0, 1.25, 1.5, 2.0 ...).
    pub scale: f64,
}

/// The sizes a window has when nothing is known, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Defaults {
    /// The size of a new window.
    pub size: (f64, f64),
    /// The smallest a window may be (`min_inner_size`).
    pub min_size: (f64, f64),
    /// What a window's outer size has beyond its inner size, in physical pixels: the borders across,
    /// the title bar and the borders down. The app reads it from a window it has just built; `(0, 0)`
    /// where it is not known (the window is then fitted by its inner size alone).
    pub frame: (u32, u32),
}

/// Where a restored window opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// At the saved place, fitted to its monitor (see the module docs): the size is within the work
    /// area and not below the minimum, the place is pulled back so that the window lies on it.
    Saved(Geometry),
    /// The saved place is gone: centred on the primary monitor.
    Centered(Geometry),
    /// Nothing usable is known: the default size, wherever the system puts a new window.
    Default,
}

/// Decide where a window with the `saved` geometry opens, given the `monitors` of today and the
/// `primary` one.
pub fn place(
    saved: Option<Geometry>,
    monitors: &[MonitorArea],
    primary: Option<MonitorArea>,
    defaults: Defaults,
) -> Placement {
    let Some(saved) = saved.filter(|g| g.width > 0 && g.height > 0) else {
        return Placement::Default;
    };
    // With no monitor to test against nothing can be said to be gone: let the system place it.
    let Some(fallback) = primary.or_else(|| monitors.first().copied()) else {
        return Placement::Default;
    };

    let (frame_w, frame_h) = defaults.frame;
    if let Some(monitor) = holding_monitor(saved, monitors) {
        let (min_w, min_h) = minimum(defaults, monitor);
        // Within the work area (the frame is outside the inner size), never below the minimum (a
        // monitor smaller than the minimum gets a window that is a little too big rather than an
        // unusable one).
        let width = saved
            .width
            .min(monitor.width.saturating_sub(frame_w))
            .max(min_w);
        let height = saved
            .height
            .min(monitor.height.saturating_sub(frame_h))
            .max(min_h);
        return Placement::Saved(Geometry {
            x: pulled_back(
                saved.x,
                width.saturating_add(frame_w),
                monitor.x,
                monitor.width,
            ),
            y: pulled_back(
                saved.y,
                height.saturating_add(frame_h),
                monitor.y,
                monitor.height,
            ),
            width,
            height,
        });
    }

    let (min_w, min_h) = minimum(defaults, &fallback);
    // The saved size, within the monitor, but never below the minimum (a monitor smaller than the
    // minimum gets a window that is a little too big rather than an unusable one).
    let width = saved
        .width
        .min(fallback.width.saturating_sub(frame_w))
        .max(min_w);
    let height = saved
        .height
        .min(fallback.height.saturating_sub(frame_h))
        .max(min_h);
    Placement::Centered(Geometry {
        x: centred(fallback.x, fallback.width, width.saturating_add(frame_w)),
        y: centred(fallback.y, fallback.height, height.saturating_add(frame_h)),
        width,
        height,
    })
}

/// The monitor that holds a window's title area: among those that pass [`title_area_on`], the one
/// with the most of the title area on it (the first of equals).
fn holding_monitor(saved: Geometry, monitors: &[MonitorArea]) -> Option<&MonitorArea> {
    let strip = saved.height.min(TITLE_AREA_PX);
    monitors
        .iter()
        .filter(|monitor| title_area_on(saved, monitor))
        .fold(None, |best: Option<&MonitorArea>, monitor| {
            let area = |m: &MonitorArea| {
                overlap(saved.x, saved.width, m.x, m.width) * overlap(saved.y, strip, m.y, m.height)
            };
            match best {
                Some(best) if area(best) >= area(monitor) => Some(best),
                _ => Some(monitor),
            }
        })
}

/// The start of a span of `size` that was at `start`, moved the least that makes it lie in the span
/// of `extent` that starts at `origin`. A span that is longer than the extent starts at `origin`.
fn pulled_back(start: i32, size: u32, origin: i32, extent: u32) -> i32 {
    let last_start = i64::from(origin) + i64::from(extent) - i64::from(size);
    let fitted = i64::from(start).min(last_start).max(i64::from(origin));
    fitted as i32
}

/// The minimum size in pixels on `monitor`.
fn minimum(defaults: Defaults, monitor: &MonitorArea) -> (u32, u32) {
    let scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
        monitor.scale
    } else {
        1.0
    };
    (
        (defaults.min_size.0 * scale).ceil() as u32,
        (defaults.min_size.1 * scale).ceil() as u32,
    )
}

/// The start of a span of `size` centred in the span of `extent` that starts at `origin`; never
/// before `origin`.
fn centred(origin: i32, extent: u32, size: u32) -> i32 {
    origin.saturating_add((i64::from(extent) - i64::from(size)).max(0) as i32 / 2)
}

/// Whether the title area of a window at `g` has at least [`MIN_VISIBLE_PX`] by [`MIN_VISIBLE_PX`]
/// pixels on `monitor`. A window that is narrower or shorter than that needs all of it visible.
fn title_area_on(g: Geometry, monitor: &MonitorArea) -> bool {
    let strip = g.height.min(TITLE_AREA_PX);
    let across = overlap(g.x, g.width, monitor.x, monitor.width);
    let down = overlap(g.y, strip, monitor.y, monitor.height);
    across >= MIN_VISIBLE_PX.min(i64::from(g.width)) && down >= MIN_VISIBLE_PX.min(i64::from(strip))
}

/// How many pixels of the span that starts at `start` and is `len` long lie in the span that starts
/// at `from` and is `extent` long (negative when they do not meet).
fn overlap(start: i32, len: u32, from: i32, extent: u32) -> i64 {
    let (start, from) = (i64::from(start), i64::from(from));
    let end = (start + i64::from(len)).min(from + i64::from(extent));
    end - start.max(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: Defaults = Defaults {
        size: (1280.0, 820.0),
        min_size: (900.0, 600.0),
        frame: (0, 0),
    };

    /// A window on Windows 11 at 125 %: 9 px of invisible border on each side, a 38 px title bar.
    const FRAMED: Defaults = Defaults {
        frame: (18, 47),
        ..DEFAULTS
    };

    fn monitor(x: i32, y: i32, width: u32, height: u32) -> MonitorArea {
        MonitorArea {
            x,
            y,
            width,
            height,
            scale: 1.0,
        }
    }

    fn window(x: i32, y: i32, width: u32, height: u32) -> Option<Geometry> {
        Some(Geometry {
            x,
            y,
            width,
            height,
        })
    }

    const PRIMARY: MonitorArea = MonitorArea {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.0,
    };

    #[test]
    fn a_window_whose_title_area_is_on_a_monitor_opens_where_it_was() {
        let placement = place(
            window(120, 80, 1280, 820),
            &[PRIMARY],
            Some(PRIMARY),
            DEFAULTS,
        );
        assert_eq!(
            placement,
            Placement::Saved(window(120, 80, 1280, 820).unwrap())
        );
    }

    #[test]
    fn a_window_on_a_second_monitor_stays_there_while_that_monitor_exists() {
        let left = monitor(-1920, 0, 1920, 1080);
        let saved = window(-1700, 100, 1280, 820);
        assert_eq!(
            place(saved, &[PRIMARY, left], Some(PRIMARY), DEFAULTS),
            Placement::Saved(saved.unwrap())
        );
        // A monitor above the primary one has negative y.
        let above = monitor(0, -1080, 1920, 1080);
        let saved = window(300, -900, 1280, 820);
        assert_eq!(
            place(saved, &[PRIMARY, above], Some(PRIMARY), DEFAULTS),
            Placement::Saved(saved.unwrap())
        );
    }

    #[test]
    fn a_monitor_that_is_gone_sends_the_window_to_the_middle_of_the_primary_one() {
        let saved = window(-1700, 100, 1280, 820);
        let placement = place(saved, &[PRIMARY], Some(PRIMARY), DEFAULTS);
        // (1920 - 1280) / 2 and (1080 - 820) / 2, at the saved size.
        assert_eq!(
            placement,
            Placement::Centered(window(320, 130, 1280, 820).unwrap())
        );
    }

    #[test]
    fn centring_is_on_the_primary_monitor_wherever_it_sits_on_the_desktop() {
        let primary = monitor(1920, 200, 2560, 1440);
        let placement = place(
            window(-5000, 0, 1000, 700),
            &[monitor(0, 0, 1920, 1080), primary],
            Some(primary),
            DEFAULTS,
        );
        assert_eq!(
            placement,
            Placement::Centered(window(1920 + 780, 200 + 370, 1000, 700).unwrap())
        );
    }

    #[test]
    fn a_window_dragged_mostly_off_the_screen_comes_back_into_view() {
        // Only 60 px of its width is on the monitor.
        let right_edge = window(1860, 100, 1280, 820);
        assert!(matches!(
            place(right_edge, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Centered(_)
        ));
        // Its title area is above the monitor.
        let above = window(100, -200, 1280, 820);
        assert!(matches!(
            place(above, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Centered(_)
        ));
        // Its title area is below the monitor, whatever of the window is not.
        let below = window(100, 1000, 1280, 820);
        assert!(matches!(
            place(below, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Centered(_)
        ));
    }

    #[test]
    fn exactly_the_least_that_is_visible_still_counts_as_visible() {
        // 100 px of width on the monitor, the whole 100 px strip: the window stays on its monitor
        // (it is then pulled back in, which the fitting tests below pin).
        let edge = window(1820, 0, 1280, 820);
        assert!(matches!(
            place(edge, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Saved(_)
        ));
        // 99 px is not enough.
        let one_less = window(1821, 0, 1280, 820);
        assert!(matches!(
            place(one_less, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Centered(_)
        ));
        // The bottom edge: the strip must fit 100 px down.
        let low = window(100, 980, 1280, 820);
        assert!(matches!(
            place(low, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Saved(_)
        ));
        let too_low = window(100, 981, 1280, 820);
        assert!(matches!(
            place(too_low, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Centered(_)
        ));
    }

    // A window that is saved at its place keeps it only as far as it lies on the monitor. The
    // saved size is the one of the screen it was on, and the screen of today may be smaller.
    #[test]
    fn a_giant_saved_size_is_cut_to_the_work_area_and_the_window_is_pulled_back_onto_it() {
        // The first E2E run: 32767 x 32767 at (50, 50) opened at 32785 x 32814 on a 4K screen.
        let big = monitor(0, 0, 3840, 2160);
        let giant = window(50, 50, 32767, 32767);
        assert_eq!(
            place(giant, &[big], Some(big), DEFAULTS),
            Placement::Saved(window(0, 0, 3840, 2160).unwrap())
        );
        // On a monitor that does not start at the origin the window starts at the monitor.
        let second = monitor(1920, -200, 2560, 1440);
        assert_eq!(
            place(
                window(2000, -100, u32::MAX, u32::MAX),
                &[PRIMARY, second],
                Some(PRIMARY),
                DEFAULTS
            ),
            Placement::Saved(window(1920, -200, 2560, 1440).unwrap())
        );
    }

    #[test]
    fn a_window_saved_on_a_4k_screen_opens_within_the_work_area_of_a_1080p_one() {
        // 1920 x 1040: the 1080p screen without its taskbar. The title area is on the screen, the
        // rest of the window was on the 4K screen that is gone.
        let work_area = monitor(0, 0, 1920, 1040);
        let saved = window(200, 150, 3200, 1900);
        assert_eq!(
            place(saved, &[work_area], Some(work_area), DEFAULTS),
            Placement::Saved(window(0, 0, 1920, 1040).unwrap())
        );
        // A normal-sized window that merely hangs over the bottom edge keeps its size and moves up.
        let low = window(300, 700, 1280, 820);
        assert_eq!(
            place(low, &[work_area], Some(work_area), DEFAULTS),
            Placement::Saved(window(300, 220, 1280, 820).unwrap())
        );
    }

    // The first E2E run of the fit: the inner size was cut to the work area, and the outer rectangle
    // then ran 18 px past its right edge and 47 px past its bottom (the bottom of the page under the
    // taskbar). The frame is outside the inner size.
    #[test]
    fn the_frame_of_the_window_is_counted_so_that_the_outer_rectangle_lies_on_the_work_area() {
        let work_area = monitor(0, 0, 3840, 2100);
        let giant = window(50, 50, 32767, 32767);
        assert_eq!(
            place(giant, &[work_area], Some(work_area), FRAMED),
            Placement::Saved(window(0, 0, 3840 - 18, 2100 - 47).unwrap())
        );
        // A window that hangs over the corner keeps its size and is pulled back by its OUTER size.
        let corner = window(3400, 1800, 1500, 1000);
        assert_eq!(
            place(corner, &[work_area], Some(work_area), FRAMED),
            Placement::Saved(window(3840 - 1500 - 18, 2100 - 1000 - 47, 1500, 1000).unwrap())
        );
        // Without a known frame the same window is fitted by its inner size alone.
        assert_eq!(
            place(corner, &[work_area], Some(work_area), DEFAULTS),
            Placement::Saved(window(3840 - 1500, 2100 - 1000, 1500, 1000).unwrap())
        );
        // A window that fits is not moved by a pixel, frame or not.
        let fits = window(100, 100, 1500, 1000);
        assert_eq!(
            place(fits, &[work_area], Some(work_area), FRAMED),
            Placement::Saved(fits.unwrap())
        );
    }

    #[test]
    fn a_centred_window_counts_its_frame_too() {
        let work_area = monitor(0, 0, 1920, 1000);
        // The monitor of the saved place is gone; the size is cut to the room inside the frame and
        // the outer rectangle is centred.
        let placement = place(
            window(9000, 0, 5000, 5000),
            &[work_area],
            Some(work_area),
            FRAMED,
        );
        assert_eq!(
            placement,
            Placement::Centered(window(0, 0, 1920 - 18, 1000 - 47).unwrap())
        );
        // A small one is centred by its outer size: (1920 - (1000 + 18)) / 2, (1000 - (600 + 47)) / 2.
        let placement = place(
            window(9000, 0, 1000, 600),
            &[work_area],
            Some(work_area),
            Defaults {
                min_size: (100.0, 100.0),
                ..FRAMED
            },
        );
        assert_eq!(
            placement,
            Placement::Centered(window(451, 176, 1000, 600).unwrap())
        );
    }

    #[test]
    fn a_window_that_hangs_over_an_edge_is_pulled_back_the_least_that_fits() {
        // Over the right edge (this was `exactly the least that is visible`: 100 px of it).
        assert_eq!(
            place(
                window(1820, 0, 1280, 820),
                &[PRIMARY],
                Some(PRIMARY),
                DEFAULTS
            ),
            Placement::Saved(window(640, 0, 1280, 820).unwrap())
        );
        // Over the bottom edge, and over the left edge (the title strip has to be 100 px down on the
        // monitor, so a window cannot hang over the top one and be kept).
        assert_eq!(
            place(
                window(100, 980, 1280, 820),
                &[PRIMARY],
                Some(PRIMARY),
                DEFAULTS
            ),
            Placement::Saved(window(100, 260, 1280, 820).unwrap())
        );
        assert_eq!(
            place(
                window(-1100, 40, 1280, 820),
                &[PRIMARY],
                Some(PRIMARY),
                DEFAULTS
            ),
            Placement::Saved(window(0, 40, 1280, 820).unwrap())
        );
        // A window that fits is not moved by a pixel.
        let fits = window(640, 260, 1280, 820);
        assert_eq!(
            place(fits, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Saved(fits.unwrap())
        );
    }

    #[test]
    fn a_window_is_fitted_to_the_monitor_it_is_on_not_the_primary_one() {
        let right = monitor(1920, 0, 2560, 1440);
        // 20 px of its width on the primary monitor, the rest on the right one.
        let saved = window(1900, 50, 3000, 1500);
        assert_eq!(
            place(saved, &[PRIMARY, right], Some(PRIMARY), DEFAULTS),
            Placement::Saved(window(1920, 0, 2560, 1440).unwrap())
        );
        // The monitor is chosen by the title area, whatever order they are listed in.
        assert_eq!(
            place(saved, &[right, PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Saved(window(1920, 0, 2560, 1440).unwrap())
        );
    }

    #[test]
    fn a_monitor_smaller_than_the_minimum_gets_the_minimum_at_its_corner_when_the_window_is_kept() {
        let tiny = monitor(0, 0, 800, 500);
        // Its title area is on the monitor, so it is kept; 900 x 600 does not fit 800 x 500 and is
        // placed at the corner rather than before it.
        assert_eq!(
            place(window(10, 10, 1280, 820), &[tiny], Some(tiny), DEFAULTS),
            Placement::Saved(window(0, 0, 900, 600).unwrap())
        );
    }

    #[test]
    fn a_smaller_monitor_than_the_window_clamps_the_size_to_it() {
        let small = monitor(0, 0, 1366, 768);
        // Saved on a big monitor that is gone: the size is cut to the screen of today.
        let placement = place(window(3000, 0, 2400, 1300), &[small], Some(small), DEFAULTS);
        assert_eq!(
            placement,
            Placement::Centered(window(0, 0, 1366, 768).unwrap())
        );
    }

    #[test]
    fn a_monitor_smaller_than_the_minimum_gets_the_minimum_not_less() {
        let tiny = monitor(0, 0, 800, 500);
        let placement = place(window(5000, 0, 1280, 820), &[tiny], Some(tiny), DEFAULTS);
        // 900 x 600 does not fit 800 x 500, and is placed at the monitor's corner (never before it).
        assert_eq!(
            placement,
            Placement::Centered(window(0, 0, 900, 600).unwrap())
        );
    }

    #[test]
    fn the_minimum_size_follows_the_scale_of_the_monitor() {
        let hidpi = MonitorArea {
            scale: 1.5,
            ..PRIMARY
        };
        // 900 x 600 logical is 1350 x 900 physical at 150 %.
        let placement = place(window(100, 100, 1000, 700), &[hidpi], Some(hidpi), DEFAULTS);
        assert_eq!(
            placement,
            Placement::Saved(window(100, 100, 1350, 900).unwrap())
        );
        let placement = place(
            window(9000, 100, 1000, 700),
            &[hidpi],
            Some(hidpi),
            DEFAULTS,
        );
        assert_eq!(
            placement,
            Placement::Centered(window(285, 90, 1350, 900).unwrap())
        );
    }

    #[test]
    fn a_window_straddling_two_monitors_is_kept_while_one_of_them_shows_enough() {
        let right = monitor(1920, 0, 1920, 1080);
        let saved = window(1700, 100, 1280, 820); // 220 px on the primary, the rest on the right one
                                                  // It comes back inside the monitor that holds most of it ...
        assert_eq!(
            place(saved, &[PRIMARY, right], Some(PRIMARY), DEFAULTS),
            Placement::Saved(window(1920, 100, 1280, 820).unwrap())
        );
        // ... and with the right monitor gone, 220 px of it is still on the primary one: kept, and
        // pulled back onto it.
        assert_eq!(
            place(saved, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Saved(window(640, 100, 1280, 820).unwrap())
        );
    }

    #[test]
    fn nothing_known_or_no_monitor_to_test_against_leaves_it_to_the_system() {
        assert_eq!(
            place(None, &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Default
        );
        assert_eq!(
            place(window(10, 10, 0, 500), &[PRIMARY], Some(PRIMARY), DEFAULTS),
            Placement::Default
        );
        assert_eq!(
            place(window(10, 10, 800, 600), &[], None, DEFAULTS),
            Placement::Default
        );
    }

    #[test]
    fn without_a_primary_monitor_the_first_one_is_used() {
        let first = monitor(0, 0, 1600, 900);
        let placement = place(window(9000, 0, 1000, 700), &[first], None, DEFAULTS);
        assert_eq!(
            placement,
            Placement::Centered(window(300, 100, 1000, 700).unwrap())
        );
    }
}
