//! A chat with computer use or web tools switched on, and no helper program next to the app: the
//! chat does not start, and the window is told what is missing (it used to start without the tools,
//! and the CLI failed to load their servers where nobody looked).

mod chat_support;

use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::json;

/// Turns one switch on and computer use, on by default, off unless it is the one under test.
fn switch_on(rig: &Rig, setting: &str) {
    let others = if setting == "computerUse" {
        ""
    } else {
        "computerUse: false, "
    };
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, {others}{setting}: true, harness: \"claude\" }};\n",
            serde_json::to_string(FAKE_CLAUDE).unwrap()
        ),
    )
    .unwrap();
}

#[tokio::test]
async fn computer_use_without_its_helper_program_says_so_and_starts_nothing() {
    let rig = Rig::new();
    let project = rig.project("tools", &[init(), expect_user(), sleeping()]);
    switch_on(&rig, "computerUse");
    // The test executable lives in `deps/`, the helper in the folder above it: not here.

    rig.send_message("w1", &project, "sess-tools", "hello", json!({}))
        .await;

    let said = rig
        .recorder
        .wait_for("the missing helper to be said", |e| {
            e.kind() == MessageType::SERVICE_ERROR.as_str()
        })
        .await
        .payload();
    assert_eq!(said["type"], "SPAWN_ERROR");
    let reason = said["reason"].as_str().unwrap();
    assert!(
        reason.starts_with("Computer use is turned on, but the helper program"),
        "{reason}"
    );
    assert!(reason.contains("Turn it off in Settings"), "{reason}");
    assert_eq!(said["error"], said["reason"]);
    rig.wait_for_idle_queue().await;
    assert_eq!(
        rig.services.chat.processes_started(),
        0,
        "a CLI started anyway"
    );
    assert!(project.records().is_empty());
}

#[tokio::test]
async fn web_tools_without_their_helper_program_say_so_too() {
    let rig = Rig::new();
    let project = rig.project("web", &[init(), expect_user(), sleeping()]);
    switch_on(&rig, "webTools");

    rig.send_message("w1", &project, "sess-web", "hello", json!({}))
        .await;

    let said = rig
        .recorder
        .wait_for("the missing helper to be said", |e| {
            e.kind() == MessageType::SERVICE_ERROR.as_str()
        })
        .await
        .payload();
    assert!(
        said["reason"]
            .as_str()
            .unwrap()
            .starts_with("Web tools is turned on"),
        "{said}"
    );
    rig.wait_for_idle_queue().await;
    assert_eq!(rig.services.chat.processes_started(), 0);
}
