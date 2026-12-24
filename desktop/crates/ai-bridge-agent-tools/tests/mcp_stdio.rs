//! The `ai-bridge-agent-tools` program itself, talked to over stdin and stdout as an MCP client would.
//!
//! Nothing here asks the computer-use server to act: it is started, listed and pinged only, so the real
//! mouse, keyboard and screen are never touched. The web server is not asked to open a page either, so no
//! browser starts.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ai-bridge-agent-tools"))
}

/// Starts `subcommand`, sends every line of `input`, closes its stdin and returns what it wrote to stdout
/// (one JSON message per line), stderr, and the exit code.
fn talk(subcommand: &[&str], input: &[Value]) -> (Vec<Value>, String, Option<i32>) {
    let mut child = program()
        .args(subcommand)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for message in input {
        writeln!(stdin, "{message}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let answers = BufReader::new(&output.stdout[..])
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    (
        answers,
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code(),
    )
}

fn handshake() -> Vec<Value> {
    vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"ping"}),
    ]
}

fn by_id(answers: &[Value], id: u64) -> &Value {
    answers
        .iter()
        .find(|a| a["id"] == id)
        .unwrap_or_else(|| panic!("no answer for {id}: {answers:?}"))
}

fn tool_names(answer: &Value) -> Vec<String> {
    answer["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_computer_use_server_lists_its_tools_without_touching_the_computer() {
    let mut input = handshake();
    // A tool that does not exist never reaches the driver.
    input.push(json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope","arguments":{}}}));
    let (answers, stderr, code) = talk(&["computer-use-mcp"], &input);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(answers.len(), 4, "{answers:?}");
    let init = by_id(&answers, 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        init["result"]["serverInfo"],
        json!({"name": "ai-bridge-computer-use", "version": "1.0.0"})
    );
    assert_eq!(init["result"]["capabilities"], json!({"tools": {}}));
    let mut expected = vec![
        "screenshot",
        "cursor_position",
        "mouse_move",
        "left_click",
        "right_click",
        "middle_click",
        "double_click",
        "triple_click",
        "left_click_drag",
        "scroll",
        "type",
        "key",
        "window_layout",
        "wait",
        "run_steps",
        "zoom",
    ];
    if cfg!(windows) {
        expected.extend([
            "snapshot",
            "wait_for",
            "open_app",
            "switch_window",
            "press_control",
            "set_control_text",
            "scroll_control",
            "window_menu",
            "list_controls",
            "run_control_sequence",
            "draw_on_screen",
            "clear_drawings",
            "copy_screenshot",
            "record_screen",
            "list_tab_controls",
            "fill_tab_control",
            "click_tab_control",
            "prepare_app_test",
            "finish_app_test",
        ]);
    }
    assert_eq!(tool_names(by_id(&answers, 2)), expected);
    assert_eq!(by_id(&answers, 3)["result"], json!({}));
    assert_eq!(
        by_id(&answers, 4)["result"],
        json!({"content":[{"type":"text","text":"Unknown tool: nope"}],"isError":true})
    );
}

#[test]
fn the_computer_use_server_with_text_screenshots_describes_the_screenshot_as_text() {
    let (answers, _, code) = talk(&["computer-use-mcp", "--text-screenshots"], &handshake());
    assert_eq!(code, Some(0));
    let tools = by_id(&answers, 2)["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    let screenshot = tools.iter().find(|t| t["name"] == "screenshot").unwrap();
    assert!(screenshot["description"].as_str().unwrap().starts_with(
        "Capture the primary screen, scaled to fit 1280x800, and describe it in text"
    ));
}

#[test]
fn the_web_server_lists_its_tools_and_asks_for_open_page_first() {
    let mut input = handshake();
    input.push(
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"page_console"}}),
    );
    input.push(json!({"jsonrpc":"2.0","id":5,"method":"resources/list"}));
    let (answers, stderr, code) = talk(&["web-mcp"], &input);
    assert_eq!(code, Some(0), "{stderr}");
    let init = by_id(&answers, 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "ai-bridge-web");
    assert_eq!(
        tool_names(by_id(&answers, 2)),
        [
            "open_page",
            "page_layout",
            "page_screenshot",
            "page_click",
            "page_type",
            "page_evaluate",
            "page_console",
            "render_shader"
        ]
    );
    assert_eq!(
        by_id(&answers, 4)["result"],
        json!({"content":[{"type":"text","text":"No page is open. Call open_page first."}],"isError":true})
    );
    assert_eq!(by_id(&answers, 5)["error"]["code"], -32601);
}

#[test]
fn a_line_that_is_not_json_gets_a_parse_error_and_the_server_goes_on() {
    let mut child = program()
        .arg("web-mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "this is not json").unwrap();
    writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":7,"method":"ping"})).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let lines: Vec<Value> = BufReader::new(&output.stdout[..])
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines
        .iter()
        .any(|l| l["error"]["code"] == -32700 && l["id"].is_null()));
    assert!(lines
        .iter()
        .any(|l| l["id"] == 7 && l["result"] == json!({})));
}

#[test]
fn the_acp_bridge_refuses_a_harness_it_does_not_know_and_claude_itself() {
    // Without a name, with a name that is none, and with `claude`, which needs no bridge.
    for arguments in [
        &["acp-bridge"][..],
        &["acp-bridge", "--harness"][..],
        &["acp-bridge", "--harness", "bogus"][..],
        &["acp-bridge", "--harness", "claude"][..],
    ] {
        let (answers, stderr, code) = talk(arguments, &[]);
        assert!(answers.is_empty());
        assert_eq!(code, Some(2), "{arguments:?}");
        assert!(
            stderr.contains("[acp-bridge] unknown harness: "),
            "{stderr}"
        );
    }
    let (_, stderr, _) = talk(&["acp-bridge", "--harness", "bogus"], &[]);
    assert!(stderr.contains("unknown harness: bogus"), "{stderr}");
    let (_, stderr, _) = talk(&["acp-bridge"], &[]);
    assert!(stderr.contains("unknown harness: undefined"), "{stderr}");
}

#[test]
fn an_unknown_subcommand_or_none_prints_the_usage() {
    for subcommand in [&["frobnicate"][..], &[][..]] {
        let (_, stderr, code) = talk(subcommand, &[]);
        assert_eq!(code, Some(2));
        assert!(
            stderr.contains(
                "usage: ai-bridge-agent-tools <acp-bridge|computer-use-mcp|voice-control|turkish-speech|web-mcp|run>"
            ),
            "{stderr}"
        );
    }
}
