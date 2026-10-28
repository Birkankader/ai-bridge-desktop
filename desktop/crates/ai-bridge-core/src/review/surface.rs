//! Where a review is drawn: the `target` of the `OPEN_DIFF` acknowledgement.
//!
//! Ports the `ReviewTarget` enum of `backend/src/shared/diff-surface.ts` (a file shared with the
//! webview that went with the plugin; the last commit that has it is `e74c71a`). The webview now
//! only checks that an answer names a `target` at all (`useOpenDiffReview`). The Node backend chose
//! among the four with `resolveReviewTarget`, from
//! the `diffSurface`, `browserDiffPresentation` and `hostMode` settings and whether an IDE was
//! attached. In the desktop app there is no IDE viewer, no editor tab and no browser to open a tab
//! in: a review is the sheet the webview draws over its own window (ARCHITECTURE section 9.1,
//! decision 7), so the choice has exactly one answer and none of those settings can change it.
//!
//! The answer is [`ReviewTarget::BuiltInOverlay`] - "our review drawn over the chat, which the
//! webview mounts itself" - and not `built-in-window`, because the second is the value that makes a
//! caller open a separate window of the host (`OPEN_DIFF_TAB`), which is exactly what the sheet
//! replaces. The window route `/diff/:id` stays for [`crate::Host::open_diff_window`].

/// Where a review is drawn, once every condition has been taken into account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewTarget {
    /// The IDE's own diff viewer, opened over the bridge. (Retired with the plugin.)
    IdeViewer,
    /// Our diff page in an IDE editor tab, which only the IDE side can open. (Retired.)
    BuiltInTab,
    /// Our diff page drawn over the chat, which the webview mounts itself.
    BuiltInOverlay,
    /// Our diff page in a browser tab or window.
    BuiltInWindow,
}

impl ReviewTarget {
    /// The wire value of the `target` field. The webview only checks that one is present;
    /// `shared/diff-surface.ts`, where it was an enum, is gone.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IdeViewer => "ide-viewer",
            Self::BuiltInTab => "built-in-tab",
            Self::BuiltInOverlay => "built-in-overlay",
            Self::BuiltInWindow => "built-in-window",
        }
    }

    /// The only surface the desktop app draws a review on: the sheet.
    pub const DESKTOP: Self = Self::BuiltInOverlay;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_values_are_the_ones_the_webview_compares_against() {
        assert_eq!(ReviewTarget::IdeViewer.as_str(), "ide-viewer");
        assert_eq!(ReviewTarget::BuiltInTab.as_str(), "built-in-tab");
        assert_eq!(ReviewTarget::BuiltInOverlay.as_str(), "built-in-overlay");
        assert_eq!(ReviewTarget::BuiltInWindow.as_str(), "built-in-window");
    }

    #[test]
    fn the_desktop_draws_the_review_in_the_sheet_not_a_window_of_its_own() {
        assert_eq!(ReviewTarget::DESKTOP, ReviewTarget::BuiltInOverlay);
    }
}
