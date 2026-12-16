//! Over the loopback gateway: a root chat's rarely used tools wait behind `load_tools` until the
//! model loads them or calls one by its name, and the chat keeps what it loaded.
use super::*;

/// After `configure`, which writes the same file.
fn defer_tools(rig: &TestRig) {
    std::fs::write(
        rig.paths.data_dir().join("settings.js"),
        "export default { deferTools: true };",
    )
    .unwrap();
}

fn tools(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect()
}

fn has(request: &Value, name: &str) -> bool {
    tools(request).iter().any(|tool| tool == name)
}

#[tokio::test]
async fn a_loaded_group_is_offered_from_the_next_step_and_kept_into_the_next_turn() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("load", "load_tools", json!({"groups":["canvas"]}))]),
        Reply::final_text("loaded"),
        Reply::final_text("still here"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-tool-groups");
    let session = "native-tool-groups";
    configure(&rig, &gateway, session, &cwd);
    defer_tools(&rig);
    for (text, run) in [("write it up", "t1"), ("and now", "t2")] {
        rig.services
            .native
            .execute(turn(session, &cwd, text), run)
            .await
            .unwrap();
    }

    let requests = gateway.requests.lock().unwrap();
    assert!(has(&requests[0], "load_tools"));
    assert!(has(&requests[0], "read_file"));
    for held in ["canvas_write", "delegate_task", "add_note", "search_chats"] {
        assert!(!has(&requests[0], held), "{held}");
    }
    let load = requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "load_tools")
        .unwrap();
    assert!(load["function"]["description"]
        .as_str()
        .unwrap()
        .contains("- canvas: write, change and read documents"));
    assert!(has(&requests[1], "canvas_write"));
    assert!(has(&requests[1], "load_tools"));
    assert!(!has(&requests[1], "delegate_task"));
    // The next turn starts with the same list, so the provider's cache still holds it.
    assert_eq!(requests[2]["tools"], requests[1]["tools"]);
    drop(requests);

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["name"] == "load_tools"
        })
        .unwrap();
    assert_eq!(result["event"]["isError"], false);
    assert_eq!(result["event"]["content"]["loaded"][0]["group"], "canvas");
    let snapshots = records
        .iter()
        .filter(|record| record["event"]["type"] == "toolset_snapshot")
        .collect::<Vec<_>>();
    assert_eq!(
        snapshots.len(),
        2,
        "one at the start, one when canvas was loaded"
    );
    let groups = |snapshot: &Value| {
        snapshot["event"]["deferred"]
            .as_array()
            .unwrap()
            .iter()
            .map(|group| group["group"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(groups(snapshots[0]).contains(&"canvas".to_owned()));
    assert!(!groups(snapshots[1]).contains(&"canvas".to_owned()));
}

#[tokio::test]
async fn a_held_back_tool_called_by_its_name_runs_and_brings_its_group() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("notes", "read_notes", json!({}))]),
        Reply::final_text("no notes"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-tool-groups-direct");
    let session = "native-tool-groups-direct";
    configure(&rig, &gateway, session, &cwd);
    defer_tools(&rig);
    rig.services
        .native
        .execute(turn(session, &cwd, "what did I note?"), "t1")
        .await
        .unwrap();

    let requests = gateway.requests.lock().unwrap();
    assert!(!has(&requests[0], "read_notes"));
    assert!(has(&requests[1], "read_notes"));
    assert!(has(&requests[1], "add_note"));
    drop(requests);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|record| {
            record["event"]["toolCallId"] == "notes" && record["event"]["type"] == "tool_result"
        })
        .unwrap();
    assert_eq!(result["event"]["isError"], false, "{result}");
}

#[tokio::test]
async fn without_the_setting_every_tool_is_sent_as_before() {
    let gateway = Gateway::new(vec![Reply::final_text("hi")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-tool-groups-off");
    let session = "native-tool-groups-off";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "t1")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert!(!has(&requests[0], "load_tools"));
    assert!(has(&requests[0], "delegate_task"));
    assert!(has(&requests[0], "canvas_write"));
}
