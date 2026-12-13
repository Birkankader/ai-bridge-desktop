//! Ports `acp-translate.test.ts`.

use super::*;
use ai_bridge_core::recovery::api_failure::read_api_failure;

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn options(value: Value) -> ConfigOption {
    ConfigOption::from_json(&value).unwrap()
}

fn effort(values: &[&str]) -> ConfigOption {
    options(json!({
        "id": "effort", "category": "thought_level",
        "options": values.iter().map(|v| json!({ "value": v, "name": v })).collect::<Vec<_>>()
    }))
}

fn call(value: Value) -> AcpToolCall {
    value.as_object().cloned().unwrap()
}

fn cwd() -> String {
    std::env::temp_dir()
        .join("work")
        .to_string_lossy()
        .into_owned()
}

fn in_cwd(name: &str) -> String {
    PathBuf::from(cwd())
        .join(name)
        .to_string_lossy()
        .into_owned()
}

// --- parse_bridge_args ---------------------------------------------------------------------------

#[test]
fn reads_the_claude_flags_the_backend_passes() {
    let args = parse_bridge_args(
        &strings(&[
            "-p",
            "--output-format",
            "stream-json",
            "--resume",
            "abc",
            "--permission-mode",
            "plan",
            "--model",
            "m",
            "--effort",
            "high",
            "--settings",
            "x.json",
        ]),
        None,
    );
    assert_eq!(
        args,
        BridgeArgs {
            session_id: Some("abc".into()),
            resume: true,
            no_persistence: false,
            permission_mode: Some("plan".into()),
            model: Some("m".into()),
            effort: Some("high".into()),
        }
    );
}

#[test]
fn takes_the_model_from_the_environment_where_windows_cannot_mangle_it() {
    let args = parse_bridge_args(&strings(&["--session-id", "s"]), Some(r#"["p","m"]"#));
    assert_eq!(args.model.as_deref(), Some(r#"["p","m"]"#));
    assert_eq!(args.session_id.as_deref(), Some("s"));
    assert!(!args.resume);
    // An empty variable is no variable; the flag stays.
    let args = parse_bridge_args(&strings(&["--model", "m"]), Some(""));
    assert_eq!(args.model.as_deref(), Some("m"));
}

#[test]
fn a_probe_does_not_persist_a_session() {
    let args = parse_bridge_args(&strings(&["-p", "--no-session-persistence"]), None);
    assert!(args.no_persistence);
    assert_eq!(args.session_id, None);
}

/// A writer that keeps what the scoped subscriber prints, so a test can read the log.
#[derive(Clone, Default)]
struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `parse_bridge_args` on `argv`, and what it logged.
fn parse_and_log(argv: &[&str]) -> (BridgeArgs, String) {
    let log = LogBuffer::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let args =
        tracing::subscriber::with_default(subscriber, || parse_bridge_args(&strings(argv), None));
    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    (args, text)
}

// No ACP harness takes extra roots, so the linked projects of a workspace are dropped; the log says
// which ones, and the other flags are read as before.
#[test]
fn the_linked_projects_a_harness_cannot_take_are_named_in_a_warning() {
    let (args, log) = parse_and_log(&[
        "--session-id",
        "s",
        "--add-dir",
        "D:\\work\\personel website",
        "--add-dir",
        "D:\\work\\postkit",
        "--model",
        "m",
    ]);
    assert_eq!(args.session_id.as_deref(), Some("s"));
    assert_eq!(args.model.as_deref(), Some("m"));
    assert!(log.contains("WARN"), "{log}");
    assert!(log.contains("--add-dir"), "{log}");
    assert!(
        log.contains("D:\\work\\personel website, D:\\work\\postkit"),
        "{log}"
    );
}

#[test]
fn no_warning_without_linked_projects() {
    let (_, log) = parse_and_log(&["--resume", "abc", "--model", "m"]);
    assert_eq!(log, "");
}

// --- effort and mode -----------------------------------------------------------------------------

#[test]
fn uses_an_exact_effort_match_and_leaves_auto_to_the_harness() {
    assert_eq!(
        pick_effort_value(Some("xhigh"), Some(&effort(&["low", "xhigh"]))).as_deref(),
        Some("xhigh")
    );
    assert_eq!(
        pick_effort_value(Some("auto"), Some(&effort(&["low"]))),
        None
    );
    assert_eq!(pick_effort_value(None, Some(&effort(&["low"]))), None);
    assert_eq!(pick_effort_value(Some("high"), None), None);
    assert_eq!(
        pick_effort_value(Some("bogus"), Some(&effort(&["low"]))),
        None
    );
}

#[test]
fn rounds_to_the_nearest_effort_level_upward_on_a_tie_and_never_to_off() {
    let offered = effort(&["off", "low", "high", "max"]);
    assert_eq!(
        pick_effort_value(Some("medium"), Some(&offered)).as_deref(),
        Some("high")
    );
    assert_eq!(
        pick_effort_value(Some("xhigh"), Some(&offered)).as_deref(),
        Some("max")
    );
    assert_eq!(
        pick_effort_value(Some("low"), Some(&effort(&["off", "high"]))).as_deref(),
        Some("high")
    );
    assert_eq!(
        pick_effort_value(Some("low"), Some(&effort(&["off"]))),
        None
    );
}

#[test]
fn selects_plan_and_returns_to_the_base_mode_afterwards() {
    let modes = options(json!({
        "id": "mode", "category": "mode", "currentValue": "build",
        "options": [{ "value": "build" }, { "value": "plan" }]
    }));
    let in_plan = ConfigOption {
        current_value: Some("plan".into()),
        ..modes.clone()
    };
    assert_eq!(
        pick_mode_value(ClaudeMode::Plan, Some(&modes), Some("build")).as_deref(),
        Some("plan")
    );
    assert_eq!(
        pick_mode_value(ClaudeMode::Default, Some(&in_plan), Some("build")).as_deref(),
        Some("build")
    );
    assert_eq!(
        pick_mode_value(ClaudeMode::Default, Some(&modes), Some("build")),
        None
    );
    // No base mode known: any other the harness offers.
    assert_eq!(
        pick_mode_value(ClaudeMode::Default, Some(&in_plan), None).as_deref(),
        Some("build")
    );
    // A harness with no plan mode has nothing to select.
    let only_build =
        options(json!({ "id": "mode", "category": "mode", "options": [{ "value": "build" }] }));
    assert_eq!(
        pick_mode_value(ClaudeMode::Plan, Some(&only_build), None),
        None
    );
    assert_eq!(pick_mode_value(ClaudeMode::Plan, None, None), None);
}

#[test]
fn only_the_known_permission_modes_are_kept() {
    for mode in [
        "acceptEdits",
        "plan",
        "bypassPermissions",
        "auto",
        "default",
    ] {
        assert_eq!(normalize_mode(Some(mode)).as_str(), mode);
    }
    assert_eq!(normalize_mode(Some("dontAsk")), ClaudeMode::Default);
    assert_eq!(normalize_mode(None), ClaudeMode::Default);
}

#[test]
fn the_model_picker_leads_with_the_harness_default_and_the_efforts_it_can_honour() {
    let list = config_options(&[
        json!({ "id": "model", "category": "model", "currentValue": "m1",
            "options": [{ "group": "g", "name": "G", "options": [
                { "value": "m1", "name": "M1" }, { "value": "m2", "description": "second" }
            ] }] }),
        json!({ "id": "e", "category": "thought_level",
            "options": [{ "value": "low" }, { "value": "weird" }, { "value": "max" }] }),
    ]);
    let models = picker_models(&list, "OpenCode");
    assert_eq!(
        models,
        vec![
            json!({ "value": "default", "displayName": "Default (M1)", "description": "OpenCode default model",
                "supportsEffort": true, "supportedEffortLevels": ["low", "max"] }),
            json!({ "value": "m1", "displayName": "M1", "description": "",
                "supportsEffort": true, "supportedEffortLevels": ["low", "max"] }),
            json!({ "value": "m2", "displayName": "m2", "description": "second",
                "supportsEffort": true, "supportedEffortLevels": ["low", "max"] }),
        ]
    );
    // No models and no efforts: only the default.
    assert_eq!(
        picker_models(&[], "DeepSeek Harness"),
        vec![
            json!({ "value": "default", "displayName": "Default", "description": "DeepSeek Harness default model" })
        ]
    );
}

// --- tool calls ----------------------------------------------------------------------------------

#[test]
fn maps_the_exact_correspondences() {
    let at = cwd();
    assert_eq!(
        to_claude_tool(
            &call(json!({ "toolCallId": "1", "kind": "read", "rawInput": { "path": "a.txt" } })),
            &at
        ),
        ClaudeTool {
            name: "Read".into(),
            input: json!({ "file_path": in_cwd("a.txt") })
        }
    );
    assert_eq!(
        to_claude_tool(
            &call(
                json!({ "toolCallId": "1", "kind": "execute", "rawInput": { "command": "ls", "description": "list" } })
            ),
            &at
        ),
        ClaudeTool {
            name: "Bash".into(),
            input: json!({ "command": "ls", "description": "list" })
        }
    );
    assert_eq!(
        to_claude_tool(
            &call(
                json!({ "toolCallId": "1", "kind": "edit", "rawInput": { "filePath": "b.ts", "oldString": "x", "newString": "y" } })
            ),
            &at
        ),
        ClaudeTool {
            name: "Edit".into(),
            input: json!({ "file_path": in_cwd("b.ts"), "old_string": "x", "new_string": "y" })
        }
    );
    assert_eq!(
        to_claude_tool(
            &call(json!({
                "toolCallId": "1", "kind": "edit", "locations": [{ "path": in_cwd("c.ts") }],
                "content": [{ "type": "diff", "path": in_cwd("c.ts"), "oldText": null, "newText": "new" }]
            })),
            &at
        ),
        ClaudeTool {
            name: "Write".into(),
            input: json!({ "file_path": in_cwd("c.ts"), "content": "new" })
        }
    );
}

#[test]
fn an_edit_with_both_texts_in_a_diff_is_an_edit_and_with_content_a_write() {
    let at = cwd();
    let diff = to_claude_tool(
        &call(
            json!({ "toolCallId": "1", "kind": "edit", "rawInput": { "path": "d.ts" },
            "content": [{ "type": "diff", "path": "d.ts", "oldText": "a", "newText": "b" }] }),
        ),
        &at,
    );
    assert_eq!(
        diff,
        ClaudeTool {
            name: "Edit".into(),
            input: json!({ "file_path": in_cwd("d.ts"), "old_string": "a", "new_string": "b" })
        }
    );
    let write = to_claude_tool(
        &call(
            json!({ "toolCallId": "1", "kind": "edit", "rawInput": { "path": "e.ts", "content": "all" } }),
        ),
        &at,
    );
    assert_eq!(
        write,
        ClaudeTool {
            name: "Write".into(),
            input: json!({ "file_path": in_cwd("e.ts"), "content": "all" })
        }
    );
    // Two diffs are no exact correspondence.
    let two = to_claude_tool(
        &call(
            json!({ "toolCallId": "1", "title": "patch", "kind": "edit", "rawInput": { "path": "f.ts" },
            "content": [{ "type": "diff", "newText": "1" }, { "type": "diff", "newText": "2" }] }),
        ),
        &at,
    );
    assert_eq!(two.name, "patch");
}

#[test]
fn keeps_anything_else_under_the_harness_own_name_and_arguments() {
    assert_eq!(
        to_claude_tool(
            &call(
                json!({ "toolCallId": "1", "name": "webfetch", "kind": "other", "rawInput": { "q": 1 } })
            ),
            &cwd()
        ),
        ClaudeTool {
            name: "webfetch".into(),
            input: json!({ "q": 1 })
        }
    );
    assert_eq!(
        to_claude_tool(&call(json!({ "toolCallId": "1" })), &cwd()),
        ClaudeTool {
            name: "tool".into(),
            input: json!({})
        }
    );
}

/// DeepSeek Harness reports every call as kind `other`, titled with its tool name.
fn dsh(title: &str, raw_input: Value) -> ClaudeTool {
    to_claude_tool(
        &call(
            json!({ "toolCallId": "1", "title": title, "kind": "other", "status": "in_progress", "rawInput": raw_input }),
        ),
        &cwd(),
    )
}

#[test]
fn recognises_deepseek_harness_tools_by_name_when_the_kind_is_other() {
    let read = dsh(
        "read",
        json!({ "file_path": "a.txt", "offset": 10, "limit": 5 }),
    );
    assert_eq!(
        read,
        ClaudeTool {
            name: "Read".into(),
            input: json!({ "file_path": in_cwd("a.txt"), "offset": 10, "limit": 5 })
        }
    );
    assert_eq!(
        dsh(
            "grep",
            json!({ "pattern": "foo", "path": "src", "include": "*.ts" })
        ),
        ClaudeTool {
            name: "Grep".into(),
            input: json!({ "pattern": "foo", "path": in_cwd("src"), "glob": "*.ts" })
        }
    );
    assert_eq!(
        dsh("glob", json!({ "pattern": "**/*.ts" })),
        ClaudeTool {
            name: "Glob".into(),
            input: json!({ "pattern": "**/*.ts" })
        }
    );
    assert_eq!(
        dsh(
            "edit",
            json!({ "file_path": "b.ts", "old_string": "x", "new_string": "y" })
        ),
        ClaudeTool {
            name: "Edit".into(),
            input: json!({ "file_path": in_cwd("b.ts"), "old_string": "x", "new_string": "y" })
        }
    );
    assert_eq!(
        dsh("write", json!({ "file_path": "c.ts", "content": "new" })),
        ClaudeTool {
            name: "Write".into(),
            input: json!({ "file_path": in_cwd("c.ts"), "content": "new" })
        }
    );
    assert_eq!(
        dsh("bash", json!({ "command": "ls", "description": "list" })),
        ClaudeTool {
            name: "Bash".into(),
            input: json!({ "command": "ls", "description": "list" })
        }
    );
    assert_eq!(
        dsh(
            "pwsh",
            json!({ "command": "Get-ChildItem", "description": "list" })
        ),
        ClaudeTool {
            name: "PowerShell".into(),
            input: json!({ "command": "Get-ChildItem", "description": "list" })
        }
    );
    assert_eq!(
        dsh("web_fetch", json!({ "url": "https://example.com" })),
        ClaudeTool {
            name: "WebFetch".into(),
            input: json!({ "url": "https://example.com", "prompt": "" })
        }
    );
}

#[test]
fn matches_only_exact_tool_names_and_keeps_a_named_tool_without_its_arguments_as_is() {
    assert_eq!(
        dsh("Read a.txt", json!({ "file_path": "a.txt" })),
        ClaudeTool {
            name: "Read a.txt".into(),
            input: json!({ "file_path": "a.txt" })
        }
    );
    assert_eq!(
        dsh("read", json!({})),
        ClaudeTool {
            name: "read".into(),
            input: json!({})
        }
    );
}

#[test]
fn lets_a_specific_kind_win_over_the_tool_name() {
    assert_eq!(
        to_claude_tool(
            &call(
                json!({ "toolCallId": "1", "title": "read", "kind": "execute", "rawInput": { "command": "cat a" } })
            ),
            &cwd()
        ),
        ClaudeTool {
            name: "Bash".into(),
            input: json!({ "command": "cat a" })
        }
    );
}

#[test]
fn an_absolute_path_is_kept_as_it_is_and_a_relative_one_is_resolved_in_the_working_directory() {
    let absolute = in_cwd("deep");
    let read = to_claude_tool(
        &call(json!({ "toolCallId": "1", "kind": "read", "rawInput": { "path": absolute } })),
        "/elsewhere",
    );
    assert_eq!(read.input["file_path"], absolute.as_str());
    let up = to_claude_tool(
        &call(json!({ "toolCallId": "1", "kind": "read", "rawInput": { "path": "../a/./b.txt" } })),
        &cwd(),
    );
    assert_eq!(
        up.input["file_path"],
        PathBuf::from(cwd())
            .parent()
            .unwrap()
            .join("a")
            .join("b.txt")
            .to_string_lossy()
            .as_ref()
    );
}

#[test]
fn an_update_fills_in_what_is_known_and_keeps_the_rest() {
    let first = call(
        json!({ "toolCallId": "c", "title": "write", "kind": "edit", "status": "pending", "rawInput": {}, "sessionUpdate": "tool_call" }),
    );
    let update = call(
        json!({ "toolCallId": "c", "status": "pending", "rawInput": { "path": "out.txt" }, "locations": [], "title": null, "sessionUpdate": "tool_call_update" }),
    );
    let merged = merge_tool_call(Some(&first), &update);
    assert_eq!(merged["title"], "write");
    assert_eq!(merged["rawInput"], json!({ "path": "out.txt" }));
    // The agent's own fields travel along, in the order they were first seen.
    assert_eq!(merged["sessionUpdate"], "tool_call_update");
    assert_eq!(
        merged.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "toolCallId",
            "title",
            "kind",
            "status",
            "rawInput",
            "sessionUpdate",
            "locations"
        ]
    );
    // An empty update does not erase what was known.
    let again = merge_tool_call(
        Some(&merged),
        &call(json!({ "toolCallId": "c", "rawInput": {}, "locations": [] })),
    );
    assert_eq!(again["rawInput"], json!({ "path": "out.txt" }));
    // The first sight of a call is the update itself.
    assert_eq!(
        merge_tool_call(None, &update)["rawInput"],
        json!({ "path": "out.txt" })
    );
}

#[test]
fn a_call_is_shown_once_its_arguments_are_known() {
    assert!(!tool_call_ready(&call(
        json!({ "toolCallId": "1", "status": "pending", "rawInput": {} })
    )));
    assert!(tool_call_ready(&call(
        json!({ "toolCallId": "1", "status": "pending", "rawInput": { "a": 1 } })
    )));
    assert!(tool_call_ready(&call(
        json!({ "toolCallId": "1", "status": "pending", "content": [{}] })
    )));
    for status in ["in_progress", "completed", "failed"] {
        assert!(tool_call_ready(&call(
            json!({ "toolCallId": "1", "status": status })
        )));
    }
}

#[test]
fn joins_text_content_and_falls_back_to_raw_output() {
    assert_eq!(
        tool_result_text(&call(json!({ "toolCallId": "1", "content": [
            { "type": "content", "content": { "type": "text", "text": "a" } },
            { "type": "diff", "path": "p" }
        ] }))),
        "a\nUpdated p"
    );
    assert_eq!(
        tool_result_text(&call(
            json!({ "toolCallId": "1", "rawOutput": { "output": "out" } })
        )),
        "out"
    );
    assert_eq!(
        tool_result_text(&call(json!({ "toolCallId": "1", "rawOutput": "built" }))),
        "built"
    );
    assert_eq!(
        tool_result_text(&call(json!({ "toolCallId": "1", "status": "failed" }))),
        "The tool failed."
    );
    assert_eq!(
        tool_result_text(&call(json!({ "toolCallId": "1" }))),
        "Done."
    );
    assert_eq!(
        tool_result_text(&call(json!({ "toolCallId": "1", "content": [
            { "type": "content", "content": { "type": "resource_link", "uri": "file:///a" } },
            { "type": "terminal", "terminalId": "t" }
        ] }))),
        "file:///a\n(terminal output)"
    );
}

// --- prompts -------------------------------------------------------------------------------------

#[test]
fn converts_text_and_images_and_says_so_when_images_cannot_be_sent() {
    let image = json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AAA" } });
    assert_eq!(
        to_acp_prompt(&json!([{ "type": "text", "text": "hi" }, image]), true),
        vec![
            json!({ "type": "text", "text": "hi" }),
            json!({ "type": "image", "mimeType": "image/png", "data": "AAA" })
        ]
    );
    let without = to_acp_prompt(&json!([image]), false);
    assert_eq!(without.len(), 1);
    assert_eq!(without[0]["type"], "text");
    assert_eq!(
        without[0]["text"],
        "[1 attached image(s) omitted: this agent does not accept images]"
    );
    assert_eq!(
        to_acp_prompt(&json!("plain"), false),
        vec![json!({ "type": "text", "text": "plain" })]
    );
    assert!(to_acp_prompt(&json!(7), true).is_empty());
}

#[test]
fn queued_messages_are_one_prompt_in_the_order_they_were_sent() {
    let one = vec![json!({ "type": "text", "text": "a" })];
    let two = vec![json!({ "type": "text", "text": "b" })];
    assert_eq!(
        join_prompts(vec![one.clone(), two]),
        vec![
            json!({ "type": "text", "text": "a" }),
            json!({ "type": "text", "text": "\n\n" }),
            json!({ "type": "text", "text": "b" })
        ]
    );
    assert_eq!(join_prompts(vec![one.clone()]), one);
}

#[test]
fn maps_plan_entries_to_todowrite_todos() {
    assert_eq!(
        plan_to_todos(
            &json!([{ "content": "a", "status": "in_progress", "priority": "high" }, { "content": "b", "status": "weird" }, { "nope": 1 }])
        ),
        vec![
            json!({ "content": "a", "status": "in_progress", "activeForm": "a" }),
            json!({ "content": "b", "status": "pending", "activeForm": "b" })
        ]
    );
    assert!(plan_to_todos(&json!("x")).is_empty());
}

#[test]
fn compares_json_regardless_of_key_order() {
    assert!(same_json(
        &json!({ "a": 1, "b": [1, { "c": 2 }] }),
        &json!({ "b": [1, { "c": 2 }], "a": 1 })
    ));
    assert!(!same_json(&json!({ "a": 1 }), &json!({ "a": 2 })));
    assert!(!same_json(&json!({ "a": 1 }), &json!({ "a": 1, "b": 2 })));
    assert!(same_json(&json!(1), &json!(1.0)));
}

#[test]
fn matches_only_the_bare_command() {
    assert!(is_command_prompt(&json!("/compact"), "compact"));
    assert!(is_command_prompt(&json!(" /compact\n"), "compact"));
    assert!(is_command_prompt(
        &json!([{ "type": "text", "text": "/compact" }]),
        "compact"
    ));
    assert!(!is_command_prompt(&json!("/compact now"), "compact"));
    assert!(!is_command_prompt(
        &json!([{ "type": "text", "text": "/compact" }, { "type": "text", "text": "x" }]),
        "compact"
    ));
    assert!(!is_command_prompt(&json!("please /compact"), "compact"));
}

// --- the harness environment ---------------------------------------------------------------------

fn permission_of(env: &[(String, String)]) -> Value {
    assert_eq!(env.len(), 1);
    assert_eq!(env[0].0, "OPENCODE_CONFIG_CONTENT");
    serde_json::from_str::<Value>(&env[0].1).unwrap()
}

#[test]
fn makes_opencode_ask_before_anything_but_read_only_tools() {
    let config = permission_of(&harness_agent_env("opencode", None));
    assert_eq!(config["permission"]["*"], "ask");
    assert_eq!(config["permission"]["read"], "allow");
    assert!(config["permission"].get("bash").is_none());
}

#[test]
fn keeps_the_users_own_inline_config_and_rules() {
    let own =
        json!({ "model": "x/y", "permission": { "bash": { "git *": "allow" }, "read": "ask" } })
            .to_string();
    let config = permission_of(&harness_agent_env("opencode", Some(&own)));
    assert_eq!(config["model"], "x/y");
    assert_eq!(
        config["permission"],
        json!({ "*": "ask", "read": "ask", "glob": "allow", "grep": "allow", "list": "allow",
            "todoread": "allow", "todowrite": "allow", "bash": { "git *": "allow" } })
    );
}

#[test]
fn leaves_a_blanket_rule_unreadable_config_and_other_harnesses_alone() {
    assert!(harness_agent_env("opencode", Some(r#"{"permission":"allow"}"#)).is_empty());
    assert!(harness_agent_env("opencode", Some("not json")).is_empty());
    assert!(harness_agent_env("opencode", Some("[1]")).is_empty());
    assert!(harness_agent_env("deepseek", None).is_empty());
    assert_eq!(harness_agent_env_var("deepseek"), None);
}

#[test]
fn starts_codex_in_its_read_only_mode_unless_the_user_chose_one() {
    assert_eq!(harness_agent_env_var("codex"), Some("INITIAL_AGENT_MODE"));
    assert_eq!(
        harness_agent_env_var("opencode"),
        Some("OPENCODE_CONFIG_CONTENT")
    );
    assert_eq!(
        harness_agent_env("codex", None),
        [("INITIAL_AGENT_MODE".to_owned(), "read-only".to_owned())]
    );
    assert_eq!(
        harness_agent_env("codex", Some("  ")),
        [("INITIAL_AGENT_MODE".to_owned(), "read-only".to_owned())]
    );
    // The user's own mode is inherited as it is.
    assert!(harness_agent_env("codex", Some("agent-full-access")).is_empty());
}

#[test]
fn a_session_refused_for_want_of_a_sign_in_names_the_harnesses_own_sign_in_command() {
    let refused = |code: i64, message: &str| RpcError {
        code,
        message: message.to_owned(),
        data: None,
    };
    assert_eq!(
        session_failure_message(
            &refused(AUTH_REQUIRED, "Authentication required"),
            "Codex",
            "codex login"
        ),
        "Authentication required. If Codex is not signed in, run `codex login` in a terminal, \
         then send the message again."
    );
    assert_eq!(
        session_failure_message(&refused(AUTH_REQUIRED, " "), "Codex", "codex login"),
        "If Codex is not signed in, run `codex login` in a terminal, then send the message again."
    );
    // Another failure, or a harness that names no sign-in command, keeps the agent's own words.
    assert_eq!(
        session_failure_message(&refused(-32603, "boom"), "Codex", "codex login"),
        "boom"
    );
    assert_eq!(
        session_failure_message(
            &refused(AUTH_REQUIRED, "Authentication required"),
            "OpenCode",
            ""
        ),
        "Authentication required"
    );
}

// --- failed turns --------------------------------------------------------------------------------

fn dsh_failure(text: &str) -> Option<HarnessApiError> {
    harness_api_error(
        &RpcError {
            code: -32603,
            message: format!("Internal error: turn failed: {text}"),
            data: None,
        },
        "DeepSeek Harness",
    )
}

fn opencode_failure(error_name: &str, message: &str) -> Option<HarnessApiError> {
    harness_api_error(
        &RpcError {
            code: -32603,
            message: format!("Internal error: {message}"),
            data: Some(json!({ "service": "session", "errorName": error_name })),
        },
        "OpenCode",
    )
}

/// What automatic recovery makes of the entry the bridge writes for `failure`.
fn recovered(failure: &HarnessApiError) -> Option<ApiFailureKind> {
    let mut event = json!({
        "type": "assistant", "is_api_error_message": true, "error": failure.error,
        "message": { "content": [{ "type": "text", "text": failure.text }] }
    });
    if let Some(status) = failure.status {
        event["api_error_status"] = json!(status);
    }
    read_api_failure(&event).map(|f| f.kind)
}

#[test]
fn reads_the_provider_failure_deepseek_harness_names_only_in_its_message() {
    for (text, kind) in [
        ("Rate limit reached for requests", ApiFailureKind::Rate),
        ("DeepSeek Messages request failed (429)", ApiFailureKind::Rate),
        ("429 Too Many Requests", ApiFailureKind::Rate),
        ("DeepSeek Messages request failed (503)", ApiFailureKind::Server),
        ("The server is overloaded, please try again later.", ApiFailureKind::Server),
        ("fetch failed: read ECONNRESET", ApiFailureKind::Network),
        (
            "This model's maximum context length is 131072 tokens. However, you requested 140000 tokens.",
            ApiFailureKind::Context,
        ),
    ] {
        let failure = dsh_failure(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(failure.kind, kind, "{text}");
        assert_eq!(
            failure.text,
            format!("API Error: DeepSeek Harness: Internal error: turn failed: {text}")
        );
        // The entry must mean the same to recovery as it does here.
        assert_eq!(recovered(&failure), Some(kind), "{text}");
    }
    let server = dsh_failure("DeepSeek Messages request failed (503)").unwrap();
    assert_eq!((server.error, server.status), ("server_error", Some(503)));
}

#[test]
fn reads_the_provider_failure_opencode_names_in_data_error_name() {
    for (name, kind) in [
        ("provider.rate-limit", ApiFailureKind::Rate),
        ("provider.transport", ApiFailureKind::Network),
        ("provider.timeout", ApiFailureKind::Network),
        ("provider.internal", ApiFailureKind::Server),
    ] {
        let failure = opencode_failure(name, "Provider request failed").unwrap();
        assert_eq!(failure.kind, kind, "{name}");
        assert_eq!(recovered(&failure), Some(kind), "{name}");
    }
    assert_eq!(
        opencode_failure("provider.transport", "Provider request failed")
            .unwrap()
            .text,
        "API Error: Connection error. OpenCode: Internal error: Provider request failed"
    );
}

#[test]
fn never_marks_a_rate_limit_as_a_claude_usage_limit_notice() {
    // A 429 status or the CLI's `rate_limit` code would offer to switch Claude accounts.
    let failure = dsh_failure("429 Too Many Requests").unwrap();
    assert_eq!(failure.error, "rate_limit_error");
    assert_eq!(failure.status, None);
}

#[test]
fn leaves_failures_that_waiting_does_not_heal_and_faults_of_the_agent_itself_to_the_user() {
    for text in [
        "Insufficient Balance",
        "429 You exceeded your current quota, please check your plan",
        "401 Unauthorized",
        "invalid api key",
        "assistant output delivery failed: boom",
        "no API key for provider route deepseek-official",
    ] {
        assert_eq!(dsh_failure(text), None, "{text}");
    }
    assert_eq!(
        opencode_failure("provider.auth", "Rate limit of the login service"),
        None
    );
    assert_eq!(
        opencode_failure("provider.quota", "Monthly limit reached"),
        None
    );
    assert_eq!(
        harness_api_error(
            &RpcError {
                code: -32603,
                message: "Internal error: prompt was not queued: busy".into(),
                data: None
            },
            "X"
        ),
        None
    );
}

#[test]
fn a_rpc_error_object_round_trips() {
    let value = json!({ "code": -32603, "message": "boom", "data": { "a": 1 } });
    assert_eq!(RpcError::from_json(&value).to_json(), value);
    assert_eq!(
        RpcError::from_json(&json!({ "message": "x" })).to_json(),
        json!({ "code": -32603, "message": "x" })
    );
}
