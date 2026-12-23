//! The tool lists against the Node servers' own.
//!
//! `tests/fixtures/node-tools.json` is the `TOOLS` array of `backend/src/agent-tools/computer-use/server.ts`
//! and of `backend/src/agent-tools/web/server.ts`, written out by running those modules (not typed in by
//! hand), so a chat that moves from the plugin to the app sees the same names, descriptions and input
//! schemas. Regenerate it only if the Node servers change before they are retired.

use ai_bridge_agent_tools::computer_use::server::tools as computer_use_tools;
use ai_bridge_agent_tools::web::server::tools as web_tools;
use serde_json::Value;

fn fixture() -> Value {
    let mut node: Value = serde_json::from_str(include_str!("fixtures/node-tools.json"))
        .expect("the fixture is JSON");
    // The one text that differs on purpose: a screenshot is no longer always a PNG.
    let screenshot = &mut node["computerUse"][0]["description"];
    let told = screenshot
        .as_str()
        .expect("the screenshot tool comes first");
    assert!(told.contains("Returns a PNG scaled"));
    *screenshot = told
        .replace("Returns a PNG scaled", "Returns a picture scaled")
        .into();
    node
}

/// The Node server's tools, which come first; the ones added since follow them.
fn first_computer_use_tools() -> Vec<Value> {
    let tools = computer_use_tools();
    let added: Vec<_> = tools[14..].iter().map(|tool| &tool["name"]).collect();
    assert_eq!(added, ["run_steps", "zoom"]);
    tools[..14].to_vec()
}

#[test]
fn the_computer_use_tools_are_the_node_servers() {
    let node = fixture()["computerUse"].clone();
    let ours = Value::Array(first_computer_use_tools());
    assert_eq!(node.as_array().unwrap().len(), 14);
    assert_eq!(ours, node);
}

#[test]
fn the_web_tools_are_the_node_servers() {
    let node = fixture()["web"].clone();
    let ours = Value::Array(web_tools());
    assert_eq!(node.as_array().unwrap().len(), 8);
    assert_eq!(ours, node);
}

#[test]
fn the_key_order_of_each_tool_is_the_nodes_too() {
    // serde_json keeps insertion order here; compare the text so a reordered schema is noticed as well.
    let node = fixture();
    let ours = serde_json::json!({ "computerUse": first_computer_use_tools(), "web": web_tools() });
    assert_eq!(
        serde_json::to_string_pretty(&ours).unwrap(),
        serde_json::to_string_pretty(&node).unwrap()
    );
}
