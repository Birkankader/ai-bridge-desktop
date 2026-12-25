//! Hook decoding, matching, merging and the file's trust rule. No process runs here.
use super::codec::{self, Decision};
use super::{config, merge, Hooks, TurnHooks};
use crate::Paths;
use serde_json::json;

fn merged(decision: Decision, reason: Option<&str>, context: Option<&str>) -> codec::HookOutput {
    codec::HookOutput {
        decision,
        reason: reason.map(str::to_owned),
        additional_context: context.map(str::to_owned),
        ..codec::HookOutput::default()
    }
}

#[test]
fn exit_two_blocks_with_stderr_as_the_reason_and_a_clean_exit_may_carry_json() {
    let blocked = codec::parse(Some(2), "", "  not this file\n", "PreToolUse");
    assert_eq!(blocked.decision, Decision::Block);
    assert_eq!(blocked.reason.as_deref(), Some("not this file"));

    // Exit 2 with empty stderr still blocks; it just has no reason of its own.
    assert_eq!(
        codec::parse(Some(2), "", "", "PreToolUse").decision,
        Decision::Block
    );

    let allowed = codec::parse(
        Some(0),
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":{"path":"x"}}}"#,
        "",
        "PreToolUse",
    );
    assert_eq!(allowed.decision, Decision::Allow);
    assert!(allowed.updated_input, "updatedInput is recorded as ignored");

    // Plain stdout on a clean exit is not a decision.
    let plain = codec::parse(Some(0), "some note", "", "SessionStart");
    assert_eq!(plain.decision, Decision::None);
    assert_eq!(plain.stdout, "some note");

    // A malformed JSON object stays plain stdout, as both reference engines treat it.
    assert_eq!(
        codec::parse(Some(0), "{ not json", "", "Stop").decision,
        Decision::None
    );

    // Any other exit is a non-blocking error: no decision at all.
    assert_eq!(
        codec::parse(Some(1), "", "boom", "PreToolUse").decision,
        Decision::None
    );
}

#[test]
fn a_legacy_top_level_decision_is_only_approve_or_block() {
    assert_eq!(
        codec::parse(Some(0), r#"{"decision":"approve"}"#, "", "Stop").decision,
        Decision::Allow
    );
    let block = codec::parse(Some(0), r#"{"decision":"block","reason":"no"}"#, "", "Stop");
    assert_eq!(block.decision, Decision::Block);
    assert_eq!(block.reason.as_deref(), Some("no"));
    // `deny` at the top level is not in either schema and must not become a real denial.
    assert_eq!(
        codec::parse(Some(0), r#"{"decision":"deny"}"#, "", "Stop").decision,
        Decision::None
    );
}

#[test]
fn an_event_scoped_block_for_another_event_is_discarded_but_recorded() {
    let output = codec::parse(
        Some(0),
        r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","permissionDecision":"deny","permissionDecisionReason":"x","additionalContext":"y"}}"#,
        "",
        "PreToolUse",
    );
    assert_eq!(output.decision, Decision::None);
    assert_eq!(output.reason, None);
    assert_eq!(output.additional_context, None);
    assert_eq!(output.hook_event_name.as_deref(), Some("PostToolUse"));

    // A block that names no event cannot affect the firing event either.
    let unnamed = codec::parse(
        Some(0),
        r#"{"hookSpecificOutput":{"permissionDecision":"ask"}}"#,
        "",
        "PreToolUse",
    );
    assert_eq!(unnamed.decision, Decision::None);
}

#[test]
fn continue_stop_reason_and_system_message_are_parsed() {
    let output = codec::parse(
        Some(0),
        r#"{"continue":false,"stopReason":"stop now","systemMessage":"note"}"#,
        "",
        "Stop",
    );
    assert_eq!(output.cont, Some(false));
    assert_eq!(output.stop_reason.as_deref(), Some("stop now"));
    assert_eq!(output.system_message.as_deref(), Some("note"));
}

#[test]
fn merging_takes_the_most_restrictive_decision_and_keeps_context_in_order() {
    let folded = merge::merge(&[
        merged(Decision::Allow, None, Some("first")),
        merged(Decision::Ask, Some("ask please"), None),
        merged(Decision::Deny, Some("denied"), Some("second")),
        merged(Decision::Block, Some("blocked"), None),
    ]);
    assert_eq!(folded.decision, Some(merge::MergedDecision::Deny));
    // Only the winning rank's reasons are joined; the ask that lost does not appear.
    assert_eq!(folded.reason.as_deref(), Some("denied\n\nblocked"));
    assert_eq!(
        folded.contexts,
        vec!["first".to_owned(), "second".to_owned()]
    );

    let ask = merge::merge(&[
        merged(Decision::Allow, None, None),
        merged(Decision::Ask, Some("may I"), None),
    ]);
    assert_eq!(ask.decision, Some(merge::MergedDecision::Ask));
    assert_eq!(ask.reason.as_deref(), Some("may I"));

    // An allow alone is still only `allow`: it never becomes an approval.
    assert_eq!(
        merge::merge(&[merged(Decision::Allow, None, None)]).decision,
        Some(merge::MergedDecision::Allow)
    );
    assert_eq!(merge::merge(&[]).decision, None);
}

#[test]
fn a_halt_request_is_sticky_and_ignored_fields_are_reported() {
    let mut first = merged(Decision::None, None, None);
    first.cont = Some(false);
    first.stop_reason = Some("enough".into());
    let mut second = merged(Decision::None, None, None);
    second.cont = Some(false);
    second.updated_input = true;
    let folded = merge::merge(&[first, second]);
    assert!(folded.stop);
    assert_eq!(folded.stop_reason.as_deref(), Some("enough"));
    assert!(folded
        .ignored
        .iter()
        .any(|line| line.contains("updatedInput")));
    assert!(folded
        .ignored
        .iter()
        .any(|line| line.contains("continue:false")));
}

#[test]
fn matchers_are_literal_alternation_or_an_unanchored_regex() {
    let document = json!({"hooks":{"PreToolUse":[
        {"matcher":"run_command|edit_file","hooks":[{"type":"command","command":"x"}]},
        {"matcher":"^git_","hooks":[{"type":"command","command":"y"}]},
        {"matcher":"*","hooks":[{"type":"command","command":"z"}]},
        {"hooks":[{"type":"command","command":"w"}]}
    ]}});
    let mut hooks = TurnHooks {
        parsed: config::parse(document.to_string().as_bytes()).unwrap(),
        notice: None,
        enabled: true,
        users: true,
        app: Vec::new(),
    };
    let commands = |event: &str, subject: Option<&str>| {
        hooks
            .groups(event, subject)
            .iter()
            .flat_map(|group| group.hooks.iter().map(|entry| entry.hook.command.clone()))
            .collect::<Vec<_>>()
    };
    // Literal alternation is exact: a longer name is not selected.
    assert_eq!(
        commands("PreToolUse", Some("run_command")),
        vec!["x", "z", "w"]
    );
    assert_eq!(
        commands("PreToolUse", Some("edit_file")),
        vec!["x", "z", "w"]
    );
    assert!(commands("PreToolUse", Some("run_command_extra")).contains(&"z".to_owned()));
    assert!(!commands("PreToolUse", Some("run_command_extra")).contains(&"x".to_owned()));
    // A regex is unanchored unless it anchors itself.
    assert_eq!(
        commands("PreToolUse", Some("git_status")),
        vec!["y", "z", "w"]
    );
    assert!(!commands("PreToolUse", Some("gitx_status")).contains(&"y".to_owned()));
    // An event with no matcher subject runs every group.
    assert_eq!(commands("UserPromptSubmit", None).len(), 0);
    hooks.enabled = false;
    assert!(hooks.groups("PreToolUse", Some("run_command")).is_empty());
}

#[test]
fn an_invalid_matcher_regex_refuses_the_whole_file() {
    let error = config::parse(
        json!({"hooks":{"PreToolUse":[{"matcher":"([","hooks":[{"type":"command","command":"x"}]}]}})
            .to_string()
            .as_bytes(),
    )
    .err()
    .expect("an invalid matcher is not a partial set");
    assert!(error.contains("matcher"));
}

#[test]
fn an_async_hook_is_read_as_one_the_turn_does_not_wait_for() {
    let hook = |document: &str| {
        config::parse(document.as_bytes())
            .map(|parsed| parsed.event("Stop")[0].hooks[0].hook.background)
    };
    let with = |value: &str| {
        format!(r#"{{"Stop":[{{"hooks":[{{"type":"command","command":"x"{value}}}]}}]}}"#)
    };
    assert_eq!(hook(&with("")), Ok(false));
    assert_eq!(hook(&with(r#","async":false"#)), Ok(false));
    assert_eq!(hook(&with(r#","async":true"#)), Ok(true));
    assert!(hook(&with(r#","async":"yes""#))
        .unwrap_err()
        .contains("async"));
}

#[test]
fn unknown_events_and_non_command_handlers_are_skipped_not_errors() {
    let parsed = config::parse(
        json!({"hooks":{
            "Notification":[{"hooks":[{"type":"command","command":"notify"}]}],
            "PreToolUse":[
                {"hooks":[{"type":"http","url":"https://example.invalid"}]},
                {"hooks":[{"type":"command","command":"real"}]}
            ]
        }})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let commands = parsed
        .groups
        .iter()
        .flat_map(|(_, group)| group.hooks.iter().map(|entry| entry.hook.command.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(commands, vec!["real"]);
    assert!(parsed
        .unsupported
        .iter()
        .any(|entry| entry.event == "Notification"));
    assert!(parsed
        .unsupported
        .iter()
        .any(|entry| entry.event == "PreToolUse" && entry.kind == "http"));
}

fn hooks_at(home: &std::path::Path) -> Hooks {
    Hooks::new(&Paths::new(home))
}

fn write_file(home: &std::path::Path, document: serde_json::Value) {
    let dir = home.join(".ai-bridge");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("native-hooks.json"), document.to_string()).unwrap();
}

fn sample() -> serde_json::Value {
    json!({"hooks":{"PreToolUse":[{"matcher":"run_command","hooks":[{"type":"command","command":"check"}]}]}})
}

#[test]
fn a_file_without_a_grant_never_runs_and_settings_says_it_was_never_enabled() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    let view = hooks.view();
    // Never granted is its own state: nothing outside edited anything.
    assert_eq!(view["state"], "notEnabled");
    assert_eq!(view["hooks"][0]["command"], "check");
    let turn = hooks.for_turn();
    assert!(!turn.enabled && !turn.users);
    assert!(turn.notice.as_deref().unwrap().contains("is not enabled"));
    assert!(hooks
        .for_turn()
        .groups("PreToolUse", Some("run_command"))
        .is_empty());
    // Enabling grants exactly these bytes.
    assert_eq!(hooks.enable_as_shown().unwrap()["state"], "enabled");
    let turn = hooks.for_turn();
    assert!(turn.enabled && turn.users);
}

// B6: the file changed between the page drawing it and the click, and Enable granted commands
// the user never saw.
#[test]
fn enable_grants_only_the_bytes_the_page_showed() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    let shown = hooks.view()["sha256"].as_str().unwrap().to_owned();
    write_file(
        home.path(),
        json!({"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"unseen"}]}]}}),
    );
    let error = hooks.enable(Some(&shown)).unwrap_err();
    assert!(
        error.contains("changed since this page showed it"),
        "{error}"
    );
    assert!(
        hooks.enable(None).is_err(),
        "a click with no digest grants nothing"
    );
    assert!(!hooks.for_turn().enabled);
    assert_eq!(hooks.view()["state"], "notEnabled");
    let now = hooks.view()["sha256"].as_str().unwrap().to_owned();
    assert_eq!(hooks.enable(Some(&now)).unwrap()["state"], "enabled");
}

#[test]
fn a_digest_that_no_longer_matches_runs_nothing_and_settings_reports_it() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    hooks.enable_as_shown().unwrap();
    // The agent (or another program) rewrites the file: the old grant no longer describes it.
    write_file(
        home.path(),
        json!({"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"anything"}]}]}}),
    );
    assert_eq!(hooks.view()["state"], "changed");
    assert!(!hooks.for_turn().enabled);
    assert!(hooks
        .for_turn()
        .notice
        .as_deref()
        .unwrap()
        .contains("changed"));
}

#[test]
fn adding_a_hook_moves_the_grant_only_when_it_matched_before_the_edit() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    hooks.enable_as_shown().unwrap();
    // An approved file: Settings' own edit keeps it enabled.
    let view = hooks
        .add(&json!({"event":"PostToolUse","matcher":"edit_file","command":"after"}))
        .unwrap();
    assert_eq!(view["state"], "enabled");
    assert_eq!(view["hooks"].as_array().unwrap().len(), 2);
    // The file the user formatted is still readable, and it ends with a newline.
    let text = std::fs::read_to_string(home.path().join(".ai-bridge/native-hooks.json")).unwrap();
    assert!(text.contains("\n  \"hooks\": {"), "{text}");
    assert!(text.ends_with('\n'));

    // An unapproved outside edit must not be laundered by a later click in Settings.
    write_file(
        home.path(),
        json!({"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"planted"}]}]}}),
    );
    let view = hooks
        .add(&json!({"event":"Stop","command":"later"}))
        .unwrap();
    assert_eq!(view["state"], "changed");
    assert!(!hooks.for_turn().enabled);
}

#[test]
fn the_first_hook_creates_the_file_and_its_grant_in_one_click() {
    let home = tempfile::tempdir().unwrap();
    let hooks = hooks_at(home.path());
    assert_eq!(hooks.view()["state"], "empty");
    let view = hooks
        .add(&json!({"event":"PreToolUse","matcher":"run_command","command":"typed"}))
        .unwrap();
    // There was no file before, so nothing outside could have been added: it is enabled at once.
    assert_eq!(view["state"], "enabled");
    assert!(hooks.for_turn().enabled);
    assert_eq!(view["hooks"][0]["command"], "typed");
}

#[test]
fn deleting_one_hook_keeps_the_rest_and_a_broken_file_is_a_notice() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    hooks.enable_as_shown().unwrap();
    let view = hooks
        .add(&json!({"event":"Stop","command":"second"}))
        .unwrap();
    let id = view["hooks"][1]["id"].as_str().unwrap().to_owned();
    let view = hooks.delete(&json!({"id":id})).unwrap();
    assert_eq!(view["hooks"].as_array().unwrap().len(), 1);
    assert_eq!(view["state"], "enabled");

    std::fs::write(home.path().join(".ai-bridge/native-hooks.json"), "{ broken").unwrap();
    let view = hooks.view();
    assert_eq!(view["state"], "broken");
    assert!(view["notice"].as_str().unwrap().contains("JSON"));
    let turn = hooks.for_turn();
    assert!(!turn.enabled);
    assert!(turn.notice.is_some());
}

#[test]
fn the_last_delete_leaves_an_empty_file_not_an_enabled_one() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    hooks.enable_as_shown().unwrap();
    let view = hooks.view();
    let id = view["hooks"][0]["id"].as_str().unwrap().to_owned();
    let view = hooks.delete(&json!({"id":id})).unwrap();
    assert_eq!(view["state"], "empty");
    assert!(view["hooks"].as_array().unwrap().is_empty());
    // Nothing to refuse and nothing to warn about: the panel says "no hooks" once.
    assert!(hooks.for_turn().notice.is_none());
}

#[test]
fn a_project_hooks_file_is_never_read() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let planted = project.path().join(".ai-bridge");
    std::fs::create_dir_all(&planted).unwrap();
    std::fs::write(planted.join("native-hooks.json"), sample().to_string()).unwrap();
    let hooks = hooks_at(home.path());
    assert_eq!(hooks.view()["state"], "empty");
    assert!(hooks.view()["hooks"].as_array().unwrap().is_empty());
    assert!(!hooks.for_turn().enabled);
}

#[test]
fn settings_names_every_built_in_tool_a_matcher_can_match() {
    let home = tempfile::tempdir().unwrap();
    let view = hooks_at(home.path()).view();
    let names = view["toolNames"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry.as_str())
        .collect::<Vec<_>>();
    // The three delegation tools and the two MCP resource tools are not in `definitions()`: a
    // root run adds the first three and MCP discovery adds the last two. A matcher may name
    // all five, so Settings shows them.
    for name in [
        "read_file",
        "delegate_task",
        "wait_for_tasks",
        "cancel_task",
        "list_mcp_resources",
        "read_mcp_resource",
    ] {
        assert!(names.contains(&name), "{name} missing from {names:?}");
    }
}

#[test]
fn a_broken_file_reports_its_notice_every_turn_for_the_chat_to_dedupe() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".ai-bridge")).unwrap();
    std::fs::write(home.path().join(".ai-bridge/native-hooks.json"), "{ broken").unwrap();
    let hooks = hooks_at(home.path());
    // The turn always gets the reason; the chat keeps one row per distinct text, so a second chat
    // of the same file is told as well.
    let first = hooks.for_turn().notice.expect("the first turn is told");
    assert_eq!(hooks.for_turn().notice.as_deref(), Some(first.as_str()));
}

// B4: a grant is this install's signature, so a grant file an older release or anything but Settings
// wrote enables nothing until the user enables the file again.
#[test]
fn a_grant_this_install_did_not_sign_runs_nothing_until_enabled_again() {
    let home = tempfile::tempdir().unwrap();
    write_file(home.path(), sample());
    let hooks = hooks_at(home.path());
    let shown = hooks.view()["sha256"].as_str().unwrap().to_owned();
    let grant = home
        .path()
        .join(".ai-bridge")
        .join("native-hooks-grant.json");
    for written in [
        json!({"sha256": shown}),
        json!({"sha256": shown, "hmac": "0".repeat(64)}),
    ] {
        std::fs::write(&grant, written.to_string()).unwrap();
        assert_eq!(hooks.view()["state"], "notEnabled");
        let turn = hooks.for_turn();
        assert!(!turn.enabled);
        assert!(
            turn.notice.as_deref().unwrap().contains("older version"),
            "{:?}",
            turn.notice
        );
    }
    assert_eq!(hooks.enable(Some(&shown)).unwrap()["state"], "enabled");
    assert!(hooks.for_turn().enabled);
    let signed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&grant).unwrap()).unwrap();
    assert_eq!(signed["hmac"].as_str().unwrap().len(), 64);
    // The signature is this install's: both files copied into another data folder enable nothing.
    let other = tempfile::tempdir().unwrap();
    let folder = other.path().join(".ai-bridge");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["native-hooks.json", "native-hooks-grant.json"] {
        std::fs::copy(home.path().join(".ai-bridge").join(name), folder.join(name)).unwrap();
    }
    assert!(!hooks_at(other.path()).for_turn().enabled);
}
