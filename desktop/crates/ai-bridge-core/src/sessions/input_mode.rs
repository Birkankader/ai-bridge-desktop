//! The permission-mode vocabulary of a transcript.
//!
//! Ports `INPUT_MODE_TO_CLI_FLAG` and `CLI_FLAG_TO_INPUT_MODE` of `backend/src/core/claude-process.ts`.
//! The CLI names its permission modes with its own flag values (`--permission-mode bypassPermissions`),
//! the webview with its own `InputMode` words (`bypass`). Both the live stream (`system` events) and the
//! on-disk JSONL (`user` entries) carry the mode as the CLI's flag in a `permissionMode` field, so the
//! translation is shared: the history reads it here, and the session driver (R1a2) builds `argv` and its
//! `set_permission_mode` request from the same table so the two directions cannot drift apart.

/// `(InputMode, CLI --permission-mode flag)`.
pub const INPUT_MODE_CLI_FLAGS: [(&str, &str); 5] = [
    ("plan", "plan"),
    ("bypass", "bypassPermissions"),
    ("ask_before_edit", "default"),
    ("auto_edit", "acceptEdits"),
    ("auto", "auto"),
];

/// The CLI flag for an InputMode, when the mode is one we know. An exact match against the table:
/// anything else - a mode from a newer webview, a made-up word - is not a mode.
pub fn cli_flag_for_input_mode(input_mode: &str) -> Option<&'static str> {
    INPUT_MODE_CLI_FLAGS
        .iter()
        .find(|(mode, _)| *mode == input_mode)
        .map(|(_, flag)| *flag)
}

/// `CLI_FLAG_TO_INPUT_MODE[flag] ?? null`
pub fn input_mode_for_cli_flag(flag: &str) -> Option<&'static str> {
    INPUT_MODE_CLI_FLAGS
        .iter()
        .find(|(_, cli_flag)| *cli_flag == flag)
        .map(|(mode, _)| *mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flag_translates_back_to_its_input_mode() {
        for (mode, flag) in INPUT_MODE_CLI_FLAGS {
            assert_eq!(input_mode_for_cli_flag(flag), Some(mode));
            assert_eq!(cli_flag_for_input_mode(mode), Some(flag));
        }
        assert_eq!(input_mode_for_cli_flag("bypassPermissions"), Some("bypass"));
        assert_eq!(input_mode_for_cli_flag("default"), Some("ask_before_edit"));
    }

    #[test]
    fn a_word_that_is_not_in_the_table_is_not_a_mode() {
        assert_eq!(input_mode_for_cli_flag("somethingNew"), None);
        // The JavaScript lookup also "answered" for `toString`; an exact match does not.
        assert_eq!(input_mode_for_cli_flag("toString"), None);
        assert_eq!(cli_flag_for_input_mode("__proto__"), None);
        assert_eq!(cli_flag_for_input_mode("bypassPermissions"), None);
    }
}
