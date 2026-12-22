//! The number on the app's icon (`Host::show_badge`): how many lines of the office's chat tagged the
//! user and were not read. On Windows a small picture over each window's taskbar button, drawn here
//! because Windows takes a picture and not a number; elsewhere the dock or launcher's own count.

use std::sync::atomic::{AtomicU64, Ordering};

use tauri::{AppHandle, WebviewWindow};

/// The number shown now, for a window that opens later.
static COUNT: AtomicU64 = AtomicU64::new(0);

/// Shows `count` on every window of the app, nothing for 0.
pub fn show(app: &AppHandle, count: u64) {
    COUNT.store(count, Ordering::Relaxed);
    for window in crate::preview::app_windows(app) {
        apply(&window);
    }
}

/// Shows the number on `window`.
pub fn apply(window: &WebviewWindow) {
    let count = COUNT.load(Ordering::Relaxed);
    if let Err(error) = set(window, count) {
        tracing::debug!(%error, "could not show the number on the app's icon");
    }
}

#[cfg(windows)]
fn set(window: &WebviewWindow, count: u64) -> tauri::Result<()> {
    let picture = (count > 0).then(|| draw(count));
    window.set_overlay_icon(
        picture
            .as_deref()
            .map(|rgba| tauri::image::Image::new(rgba, SIZE as u32, SIZE as u32)),
    )
}

#[cfg(not(windows))]
fn set(window: &WebviewWindow, count: u64) -> tauri::Result<()> {
    window.set_badge_count(i64::try_from(count).ok().filter(|count| *count > 0))
}

#[cfg(any(windows, test))]
const SIZE: usize = 32;

/// The digits 0 to 9 and a plus, five pixels wide and seven high, one row a number.
#[cfg(any(windows, test))]
const GLYPHS: [[u8; 7]; 11] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
    [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
];

/// A red disc with `count` in white as RGBA rows: one digit large, `9+` from ten on.
#[cfg(any(windows, test))]
fn draw(count: u64) -> Vec<u8> {
    const RED: [u8; 3] = [0xd9, 0x2d, 0x20];
    let mut rgba = vec![0; SIZE * SIZE * 4];
    let middle = SIZE as f32 / 2.0;
    for (at, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let x = (at % SIZE) as f32 + 0.5 - middle;
        let y = (at / SIZE) as f32 + 0.5 - middle;
        let inside = (middle - x.hypot(y)).clamp(0.0, 1.0);
        pixel[..3].copy_from_slice(&RED);
        pixel[3] = (inside * 255.0) as u8;
    }
    let (glyphs, scale): (&[usize], usize) = match count {
        0..=9 => (&[count as usize], 3),
        _ => (&[9, 10], 2),
    };
    let width = (glyphs.len() * 6 - 1) * scale;
    let (left, top) = ((SIZE - width) / 2, (SIZE - 7 * scale) / 2);
    for (index, glyph) in glyphs.iter().enumerate() {
        for y in 0..7 * scale {
            for x in 0..5 * scale {
                if GLYPHS[*glyph][y / scale] >> (4 - x / scale) & 1 == 1 {
                    let at = ((top + y) * SIZE + left + index * 6 * scale + x) * 4;
                    rgba[at..at + 4].fill(0xff);
                }
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(count: u64) -> usize {
        draw(count)
            .chunks_exact(4)
            .filter(|pixel| *pixel == [0xff; 4])
            .count()
    }

    #[test]
    fn a_count_is_a_red_disc_with_the_number_and_nine_plus_from_ten() {
        let one = draw(1);
        assert_eq!(one.len(), SIZE * SIZE * 4);
        assert_eq!(one[3], 0, "the corner is clear");
        assert_eq!(white(1), 10 * 9, "ten dots of three by three");
        assert_ne!(draw(1), draw(2));
        assert_ne!(draw(9), draw(10));
        assert_eq!(draw(10), draw(250));
    }

    #[test]
    fn the_desktop_host_shows_the_number() {
        let host = include_str!("host.rs");
        assert!(host.contains("fn show_badge(&self, count: u64)"));
        assert!(host.contains("crate::badge::show(&self.app, count)"));
    }
}
