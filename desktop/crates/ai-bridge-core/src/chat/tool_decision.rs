//! The marker of a denied permission.
//!
//! Ports `USER_DECLINED_PREFIX` and `buildUserDeclinedContent` of `backend/src/shared/tool-decision.ts`
//! (mirrored in `webview/src/shared/`). When a user denies a tool the CLI still gets an answer
//! that makes the model know the tool did not run, and its content starts with this marker so the
//! webview can render it as a neutral "Declined" note instead of a red error - and, because the
//! marker lives in the persisted content, the distinction survives a reload.

use crate::sessions::js::js_trim;

/// A leading zero-width sentinel (U+200B) makes the marker practically impossible for a real tool
/// output to reproduce by accident. `String.prototype.trim()` does not strip U+200B, so it
/// survives the CLI round-trip into the persisted `tool_result` content.
pub const USER_DECLINED_PREFIX: &str = "\u{200B}User declined to run this tool.";
const INSTEAD_SEPARATOR: &str = " Asked Claude instead: ";

/// The denial content (model-friendly and webview-detectable).
pub fn build_user_declined_content(reason: Option<&str>) -> String {
    let reason = js_trim(reason.unwrap_or(""));
    if reason.is_empty() {
        USER_DECLINED_PREFIX.to_owned()
    } else {
        format!("{USER_DECLINED_PREFIX}{INSTEAD_SEPARATOR}{reason}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_denial_is_the_marker_alone() {
        assert_eq!(build_user_declined_content(None), USER_DECLINED_PREFIX);
        assert_eq!(
            build_user_declined_content(Some("  \n")),
            USER_DECLINED_PREFIX
        );
        assert!(USER_DECLINED_PREFIX.starts_with('\u{200B}'));
    }

    #[test]
    fn a_reason_follows_the_marker() {
        let content = build_user_declined_content(Some("  use echo instead "));
        assert!(content.starts_with(USER_DECLINED_PREFIX));
        assert_eq!(
            content,
            format!("{USER_DECLINED_PREFIX} Asked Claude instead: use echo instead")
        );
    }
}
