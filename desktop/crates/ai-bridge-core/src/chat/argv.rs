//! What a chat CLI is started with: its argv, its checkpointing variable, and the permission-mode
//! decisions that depend on them.
//!
//! Ports `buildClaudeArgs`, `isKnownInputMode`, `readReportedMode`, `buildCheckpointingEnv` and
//! `needsRestartForMode` of `backend/src/core/claude-process.ts` with their tests
//! (`claude-process.test.ts`, the pure half of `setPermissionMode.test.ts`). The mode vocabulary
//! itself (`INPUT_MODE_TO_CLI_FLAG`) is [`crate::sessions::input_mode`], shared with the history.

use crate::sessions::input_mode::{cli_flag_for_input_mode, input_mode_for_cli_flag};
use serde_json::{Map, Value};

/// The variable that makes a headless CLI snapshot a file before editing it.
pub const CHECKPOINTING_ENV: &str = "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING";

/// Whether `mode` is one of the InputModes the table knows. An exact match: `toString`,
/// `__proto__` and the other keys a JavaScript lookup also "answered" for are not modes.
pub fn is_known_input_mode(mode: &str) -> bool {
    cli_flag_for_input_mode(mode).is_some()
}

/// The permission mode a CLI stream event reports, translated into our InputMode vocabulary, or
/// `None` when this event does not report one.
///
/// The CLI announces its mode on `system/init` (at spawn) and again on `system/status` when it
/// changes the mode itself, which is how an approved ExitPlanMode plan leaving plan mode becomes
/// observable without inspecting the tool call.
pub fn read_reported_mode(event: &Value) -> Option<&'static str> {
    if event.get("type").and_then(Value::as_str) != Some("system") {
        return None;
    }
    let flag = event.get("permissionMode").and_then(Value::as_str)?;
    input_mode_for_cli_flag(flag)
}

/// The argv for spawning the Claude CLI in interactive print mode. A pure function so the flag
/// composition (session flag, permission mode, pinned model) is testable without a process.
pub fn build_claude_args(
    session_flag: &str,
    target_session_id: &str,
    input_mode: Option<&str>,
    model: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--input-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--replay-user-messages",
        "--permission-prompt-tool",
        "stdio",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect();

    args.push(session_flag.to_owned());
    args.push(target_session_id.to_owned());

    // No requested mode means nothing has established one for this session yet, so the CLI is
    // left to read its own `permissions.defaultMode`. Passing a flag here would override that
    // setting rather than defer to it - `--permission-mode default` names the ask-before-edits
    // mode, it does not mean "follow settings".
    if let Some(flag) = input_mode.and_then(cli_flag_for_input_mode) {
        args.push("--permission-mode".to_owned());
        args.push(flag.to_owned());
    }

    // Pin the user-selected model so the spawn honors it even when the previous process has
    // exited - set_model only reaches a live process. 'default' is the CLI's own fallback, so
    // passing it is redundant; omit it to avoid handing the CLI a no-op alias.
    if let Some(model) = model.filter(|model| !model.is_empty() && *model != "default") {
        args.push("--model".to_owned());
        args.push(model.to_owned());
    }
    args
}

/// The env that decides whether the CLI snapshots a file before editing it, which is what a code
/// rewind restores from (issue #356).
///
/// The CLI's interactive REPL reads the `fileCheckpointingEnabled` setting (default true); a
/// headless caller reaches a branch where the same feature is off unless
/// `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING` says otherwise. Spawning without it takes away
/// something the CLI gives a terminal user, and passing it restores the parity. Only an explicit
/// `false` is an answer: anything else is a value we cannot read, and reading it as "off" would
/// silently cost the user their rewinds.
pub fn build_checkpointing_env(claude_settings: &Map<String, Value>) -> Vec<(String, String)> {
    if claude_settings.get("fileCheckpointingEnabled") == Some(&Value::Bool(false)) {
        return Vec::new();
    }
    vec![(CHECKPOINTING_ENV.to_owned(), "true".to_owned())]
}

/// Whether a live CLI running under `live_mode` can serve a message requesting
/// `requested_mode`, or has to be restarted first.
///
/// `--permission-mode` is a spawn-time flag and no official CLI command changes it in place, so
/// honoring a mid-chat mode change means respawning (#172). `live_mode` tracks the CLI, not
/// merely the flag it was spawned with: the CLI reports its own mode on `system/init` and
/// `system/status`, and the stream handler keeps the record in step.
///
/// `None` for `live_mode` means a process whose mode was never recorded (a reclaimed session):
/// restarting is the safe reading, because reusing it would gamble on an unknown mode. No
/// requested mode is not a mode to compare against - the sender has none to ask for, and killing
/// a working CLI to respawn an identical one would interrupt the session for nothing.
pub fn needs_restart_for_mode(live_mode: Option<&str>, requested_mode: Option<&str>) -> bool {
    match requested_mode.filter(|mode| !mode.is_empty()) {
        None => false,
        Some(requested) => live_mode != Some(requested),
    }
}

/// The variable that makes the CLI read the `CLAUDE.md` of the directories added with `--add-dir`
/// as well (what a workspace's "read linked CLAUDE.md" switch turns on).
pub const LINKED_CLAUDE_MD_ENV: &str = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";

/// `--add-dir` entries for the directories a workspace links to a chat (R5). The argv builder
/// above stays the session's; a workspace appends these after the launch settings, one flag per
/// directory in the workspace's order (`claude --add-dir A --add-dir B`).
pub fn add_dir_args(directories: &[String]) -> Vec<String> {
    directories
        .iter()
        .flat_map(|dir| ["--add-dir".to_owned(), dir.clone()])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn position(args: &[String], flag: &str) -> Option<usize> {
        args.iter().position(|arg| arg == flag)
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        position(args, flag).is_some_and(|i| args.get(i + 1).map(String::as_str) == Some(value))
    }

    // --- buildClaudeArgs -----------------------------------------------------------------------

    #[test]
    fn includes_the_core_stream_json_print_mode_flags_and_the_session_flag() {
        let args = build_claude_args("--session-id", "sid-1", Some("ask_before_edit"), None);
        for flag in [
            "-p",
            "--verbose",
            "--include-partial-messages",
            "--replay-user-messages",
        ] {
            assert!(args.iter().any(|arg| arg == flag), "{flag}");
        }
        assert!(has_pair(&args, "--output-format", "stream-json"));
        assert!(has_pair(&args, "--input-format", "stream-json"));
        assert!(has_pair(&args, "--permission-prompt-tool", "stdio"));
        // session flag and id appear adjacent
        assert!(has_pair(&args, "--session-id", "sid-1"));
    }

    #[test]
    fn maps_the_input_mode_to_the_matching_permission_mode_flag() {
        for (mode, flag) in [
            ("plan", "plan"),
            ("bypass", "bypassPermissions"),
            ("auto_edit", "acceptEdits"),
            ("auto", "auto"),
            ("ask_before_edit", "default"),
        ] {
            let args = build_claude_args("--resume", "s", Some(mode), None);
            assert!(has_pair(&args, "--permission-mode", flag), "{mode}");
        }
    }

    #[test]
    fn omits_permission_mode_for_an_unknown_input_mode() {
        for mode in ["nonsense", "yolo", "toString", "__proto__", ""] {
            let args = build_claude_args("--session-id", "s", Some(mode), None);
            assert!(position(&args, "--permission-mode").is_none(), "{mode}");
        }
    }

    // #264: `--permission-mode default` names the ask-before-edits mode; it does not mean "use
    // whatever settings say". Omitting the flag lets the CLI read its own settings.
    #[test]
    fn omits_permission_mode_when_no_mode_is_requested_so_the_cli_reads_its_own_settings() {
        let args = build_claude_args("--session-id", "s", None, None);
        assert!(position(&args, "--permission-mode").is_none());
    }

    #[test]
    fn pins_an_explicitly_selected_model() {
        let args = build_claude_args("--resume", "s", Some("ask_before_edit"), Some("opus[1m]"));
        assert!(has_pair(&args, "--model", "opus[1m]"));
    }

    #[test]
    fn omits_model_when_none_is_given_or_for_the_default_alias() {
        assert!(position(&build_claude_args("--resume", "s", None, None), "--model").is_none());
        assert!(position(
            &build_claude_args("--resume", "s", None, Some("default")),
            "--model"
        )
        .is_none());
    }

    #[test]
    fn workspace_directories_become_repeated_add_dir_flags() {
        assert_eq!(
            add_dir_args(&["/a".to_owned(), "/b".to_owned()]),
            ["--add-dir", "/a", "--add-dir", "/b"]
        );
        assert!(add_dir_args(&[]).is_empty());
    }

    // --- buildCheckpointingEnv -------------------------------------------------------------------

    fn settings(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn on() -> Vec<(String, String)> {
        vec![(CHECKPOINTING_ENV.to_owned(), "true".to_owned())]
    }

    #[test]
    fn checkpointing_is_on_when_the_setting_is_absent_or_true() {
        assert_eq!(build_checkpointing_env(&Map::new()), on());
        assert_eq!(
            build_checkpointing_env(&settings(json!({ "fileCheckpointingEnabled": true }))),
            on()
        );
    }

    #[test]
    fn checkpointing_passes_nothing_when_the_setting_says_false() {
        assert!(
            build_checkpointing_env(&settings(json!({ "fileCheckpointingEnabled": false })))
                .is_empty()
        );
    }

    #[test]
    fn checkpointing_stays_on_for_a_non_boolean_value() {
        for value in [json!("no"), json!(null), json!(0)] {
            assert_eq!(
                build_checkpointing_env(&settings(json!({ "fileCheckpointingEnabled": value }))),
                on()
            );
        }
    }

    // --- needsRestartForMode ---------------------------------------------------------------------

    #[test]
    fn reuses_the_live_process_when_the_requested_mode_is_what_it_runs() {
        assert!(!needs_restart_for_mode(Some("plan"), Some("plan")));
        assert!(!needs_restart_for_mode(
            Some("ask_before_edit"),
            Some("ask_before_edit")
        ));
    }

    // #172: `--permission-mode` only applies at spawn, so a live CLI keeps its original mode.
    #[test]
    fn restarts_when_the_user_picked_a_different_mode_mid_chat() {
        assert!(needs_restart_for_mode(
            Some("plan"),
            Some("ask_before_edit")
        ));
        assert!(needs_restart_for_mode(
            Some("ask_before_edit"),
            Some("plan")
        ));
        assert!(needs_restart_for_mode(Some("bypass"), Some("auto_edit")));
    }

    #[test]
    fn restarts_when_the_live_mode_is_unknown() {
        assert!(needs_restart_for_mode(None, Some("plan")));
    }

    #[test]
    fn reuses_the_live_process_when_the_message_requests_no_mode_at_all() {
        assert!(!needs_restart_for_mode(Some("plan"), None));
        assert!(!needs_restart_for_mode(None, None));
        assert!(!needs_restart_for_mode(Some("plan"), Some("")));
    }

    // --- readReportedMode ------------------------------------------------------------------------

    #[test]
    fn reads_the_mode_the_cli_announces_at_spawn() {
        assert_eq!(
            read_reported_mode(
                &json!({ "type": "system", "subtype": "init", "permissionMode": "plan" })
            ),
            Some("plan")
        );
    }

    // #172: approving an ExitPlanMode plan leaves plan mode with NO respawn, and the CLI
    // announces that on system/status.
    #[test]
    fn reads_the_mode_the_cli_switches_to_on_its_own() {
        assert_eq!(
            read_reported_mode(
                &json!({ "type": "system", "subtype": "status", "permissionMode": "default" })
            ),
            Some("ask_before_edit")
        );
    }

    #[test]
    fn translates_cli_flag_names_into_the_webview_vocabulary() {
        assert_eq!(
            read_reported_mode(&json!({ "type": "system", "permissionMode": "bypassPermissions" })),
            Some("bypass")
        );
        assert_eq!(
            read_reported_mode(&json!({ "type": "system", "permissionMode": "acceptEdits" })),
            Some("auto_edit")
        );
    }

    #[test]
    fn reports_nothing_for_events_that_carry_no_mode_or_an_unknown_one() {
        assert_eq!(read_reported_mode(&json!({ "type": "assistant" })), None);
        assert_eq!(
            read_reported_mode(&json!({ "type": "system", "subtype": "init" })),
            None
        );
        assert_eq!(
            read_reported_mode(&json!({ "type": "result", "permissionMode": "plan" })),
            None
        );
        assert_eq!(
            read_reported_mode(&json!({ "type": "system", "permissionMode": "somethingNew" })),
            None
        );
        assert_eq!(read_reported_mode(&json!(7)), None);
    }

    // --- isKnownInputMode ------------------------------------------------------------------------

    #[test]
    fn knows_exactly_the_modes_the_webview_offers() {
        for mode in ["plan", "bypass", "ask_before_edit", "auto_edit", "auto"] {
            assert!(is_known_input_mode(mode), "{mode}");
        }
        for mode in [
            "",
            "yolo",
            "PLAN",
            "default",
            "acceptEdits",
            "toString",
            "__proto__",
            "constructor",
        ] {
            assert!(!is_known_input_mode(mode), "{mode}");
        }
    }
}
