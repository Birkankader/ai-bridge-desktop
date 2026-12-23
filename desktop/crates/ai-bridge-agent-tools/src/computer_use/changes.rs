//! Whether the screen changed, from two small grey pictures of it.
//!
//! A look at the screen after input waits until the screen has stopped changing instead of a fixed
//! time ([`settled`]), and a screenshot that would show what the last one did is not sent again.

use std::time::Duration;

use super::driver::{Driver, Rect};

pub const THUMB_WIDTH: usize = 256;
pub const THUMB_HEIGHT: usize = 160;

/// How far a thumbnail pixel moves before it counts as changed.
const PIXEL_STEP: u8 = 10;
/// Fewer changed pixels than this are a caret, a clock or a spinner, not a new picture.
const FEW_PIXELS: usize = THUMB_WIDTH * THUMB_HEIGHT / 1500;

/// The first moment a settled screen is believed: an app needs a little time to draw anything.
const FIRST_LOOK: Duration = Duration::from_millis(60);
const LOOK_EVERY: Duration = Duration::from_millis(45);
/// A video or an animation never settles.
const AT_MOST: Duration = Duration::from_millis(700);
/// How long to go on looking for a first change when nothing has changed yet.
const NOTHING_YET: Duration = Duration::from_millis(220);

/// Whether two thumbnails show different pictures.
pub fn differ(one: &[u8], other: &[u8]) -> bool {
    one.len() != other.len()
        || one
            .iter()
            .zip(other)
            .filter(|(a, b)| a.abs_diff(**b) > PIXEL_STEP)
            .count()
            > FEW_PIXELS
}

/// Waits until `area` has stopped changing after input, and answers with its last thumbnail.
/// `before` is the thumbnail from before the input: with it, a screen that has not changed at all is
/// given [`NOTHING_YET`] to begin. `None` when the platform has no thumbnails.
pub async fn settled(driver: &dyn Driver, area: Rect, before: Option<&[u8]>) -> Option<Vec<u8>> {
    let started = tokio::time::Instant::now();
    tokio::time::sleep(FIRST_LOOK).await;
    let mut last = driver.thumbnail(area).await.ok()?;
    let mut changed = before.is_none_or(|before| differ(before, &last));
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        let now = driver.thumbnail(area).await.ok()?;
        let moved = differ(&last, &now);
        changed = changed || moved;
        last = now;
        let waited = started.elapsed();
        if waited >= AT_MOST || (!moved && (changed || waited >= NOTHING_YET)) {
            return Some(last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caret_is_no_change_and_a_new_window_is_one() {
        let blank = vec![240u8; THUMB_WIDTH * THUMB_HEIGHT];
        let mut caret = blank.clone();
        for pixel in caret.iter_mut().take(6) {
            *pixel = 0;
        }
        let mut window = blank.clone();
        for pixel in window.iter_mut().take(4_000) {
            *pixel = 20;
        }
        let shimmer: Vec<u8> = blank.iter().map(|p| p - 5).collect();
        assert!(!differ(&blank, &blank));
        assert!(!differ(&blank, &caret));
        assert!(!differ(&blank, &shimmer));
        assert!(differ(&blank, &window));
        assert!(differ(&blank, &blank[1..]));
    }
}
