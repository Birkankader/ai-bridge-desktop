//! A failed update that needs more rights than the app has.
//!
//! Ports `isPermissionFailure`, `terminalHint` and `permissionErrorMessage` of
//! `backend/src/core/handlers/updateCli.ts` and their tests
//! (`handlers/__tests__/updateCli.test.ts`).
//!
//! A global install location the non-interactive app cannot write to (a sudo-needing system
//! package manager, an admin-only `Program Files`) must not fail silently: the user is told WHY the
//! automatic update could not proceed and is handed the exact command to run in a terminal
//! (CLI equivalence: whatever the GUI would have run, the user can run).

use crate::cli::Platform;
use regex::Regex;
use std::sync::OnceLock;

/// True when an update failure looks like a permission problem: a global install location the
/// current (non-interactive) user cannot write to. Matches both the OS errno codes
/// (`EACCES`/`EPERM`) and the common textual phrasings package managers print (npm's "EACCES:
/// permission denied", "need sudo", ...), since a shelled-out package manager reports the failure in
/// stdout/stderr text rather than as a code.
pub fn is_permission_failure(output: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    // The JavaScript pattern is ASCII-only (`\b` is an ASCII word boundary, `.` stops at a line
    // terminator), so the Unicode versions of both are switched off.
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(?-u:\b)(?:EACCES|EPERM)(?-u:\b)",
            r"|permission denied",
            r"|operation not permitted",
            r"|(?-u:\b)sudo(?-u:\b)",
            r"|needs? (?:to be )?run[^\n\r\u2028\u2029]*(?:root|administrator)",
            r"|requires? (?:root|administrator|elevation)",
        ))
        .expect("the permission pattern is valid")
    });
    pattern.is_match(output)
}

/// The command the user can paste into a terminal to update the CLI themselves.
pub fn terminal_hint(command: &str, args: &[String]) -> String {
    std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The user-facing message for a permission-blocked update. Non-silent: it explains WHY the
/// automatic update could not proceed and gives the exact command (with `sudo` where a system
/// location needs elevation).
pub fn permission_error_message(
    command: &str,
    args: &[String],
    output: &str,
    platform: Platform,
) -> String {
    let hint = terminal_hint(command, args);
    let suggested = match platform {
        Platform::Windows => hint,
        Platform::Unix => format!("sudo {hint}"),
    };
    let original = if output.is_empty() {
        String::new()
    } else {
        format!("(original error: {output})")
    };
    format!(
        "The update could not complete because it needs elevated permissions to write to a global \
         install location. Run it yourself in a terminal:\n\n    {suggested}\n\n{original}"
    )
    .trim()
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn detects_the_eacces_errno_code_npm_global_write_denied() {
        assert!(is_permission_failure(
            "npm ERR! code EACCES\nnpm ERR! syscall mkdir"
        ));
    }

    #[test]
    fn detects_the_eperm_errno_code() {
        assert!(is_permission_failure(
            "Error: EPERM: operation not permitted, open ..."
        ));
    }

    #[test]
    fn detects_a_plain_permission_denied_phrasing() {
        assert!(is_permission_failure(
            "mkdir: /usr/local/lib: Permission denied"
        ));
    }

    #[test]
    fn detects_operation_not_permitted() {
        assert!(is_permission_failure("rename: operation not permitted"));
    }

    #[test]
    fn detects_a_need_sudo_style_hint() {
        assert!(is_permission_failure("You need sudo to install globally"));
    }

    #[test]
    fn detects_requires_administrator() {
        assert!(is_permission_failure(
            "This operation requires administrator privileges"
        ));
    }

    #[test]
    fn detects_needs_to_be_run_as_root() {
        assert!(is_permission_failure(
            "This command needs to be run as root"
        ));
        assert!(is_permission_failure("need run by an Administrator"));
    }

    #[test]
    fn an_unrelated_failure_is_not_a_permission_failure() {
        assert!(!is_permission_failure(
            "npm ERR! network request to registry failed"
        ));
        assert!(!is_permission_failure(
            "No matching version found for @anthropic-ai/claude-code@9.9.9"
        ));
        assert!(!is_permission_failure(""));
    }

    #[test]
    fn does_not_misfire_on_the_substring_supervisor_word_boundary_on_sudo() {
        assert!(!is_permission_failure("supervisor restarted the daemon"));
    }

    // `.` of the JavaScript pattern does not cross a line terminator.
    #[test]
    fn the_run_as_root_hint_does_not_span_lines() {
        assert!(!is_permission_failure("need run it\nroot of the tree"));
    }

    #[test]
    fn terminal_hint_joins_the_command_and_args_into_a_runnable_line() {
        assert_eq!(
            terminal_hint(
                "npm",
                &args(&["install", "-g", "@anthropic-ai/claude-code@latest"])
            ),
            "npm install -g @anthropic-ai/claude-code@latest"
        );
    }

    #[test]
    fn terminal_hint_formats_the_native_claude_update_command() {
        assert_eq!(terminal_hint("claude", &args(&["update"])), "claude update");
    }

    #[test]
    fn the_message_tells_the_user_to_run_it_in_a_terminal_with_the_exact_command() {
        let message = permission_error_message(
            "npm",
            &args(&["install", "-g", "pkg"]),
            "EACCES",
            Platform::Unix,
        );
        assert!(message.to_lowercase().contains("terminal"));
        assert!(message.contains("npm install -g pkg"));
    }

    #[test]
    fn the_message_prefixes_sudo_off_windows() {
        let message = permission_error_message(
            "npm",
            &args(&["install", "-g", "pkg"]),
            "EACCES",
            Platform::Unix,
        );
        assert!(message.contains("sudo npm install -g pkg"));
    }

    #[test]
    fn the_message_does_not_prefix_sudo_on_windows() {
        let message = permission_error_message(
            "winget",
            &args(&["upgrade", "--id", "Anthropic.ClaudeCode", "-e"]),
            "Access is denied",
            Platform::Windows,
        );
        assert!(!message.contains("sudo"));
        assert!(message.contains("winget upgrade --id Anthropic.ClaudeCode -e"));
    }

    #[test]
    fn the_message_embeds_the_original_error_and_omits_the_parenthetical_when_empty() {
        let with = permission_error_message(
            "npm",
            &args(&["install", "-g", "pkg"]),
            "EACCES: denied",
            Platform::Unix,
        );
        assert!(with.contains("(original error: EACCES: denied)"));
        let without =
            permission_error_message("npm", &args(&["install", "-g", "pkg"]), "", Platform::Unix);
        assert!(!without.contains("original error"));
        // `.trim()`: no trailing blank lines are left behind.
        assert!(without.ends_with("sudo npm install -g pkg"));
    }
}
