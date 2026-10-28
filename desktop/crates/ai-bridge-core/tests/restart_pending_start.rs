//! A restart of the core (`RESTART_BACKEND`) while a turn is still starting its CLI.
//!
//! The start waits at the launch gate of the process (the re-read of the Windows user environment
//! holds it), so this test binary has the gate to itself: it is one test.

mod chat_support;

use ai_bridge_core::user_env::launch_gate;
use ai_bridge_core::{Envelope, MessageType};
use chat_support::*;
use serde_json::json;
use std::time::{Duration, Instant};

// A message sent just before the restart is still starting its CLI when the restart runs: the
// restart found no CLI to end, so the start went on and spawned one afterwards. It stops now, and
// the window is told, so the message is sent again rather than waiting for a CLI that never comes.
#[tokio::test]
async fn a_turn_that_is_still_starting_its_cli_does_not_spawn_it_after_a_restart() {
    let rig = Rig::new();
    let project = rig.project("starting", &[init(), expect_user(), sleeping()]);
    // The guard of every start (it resolves the CLI, which waits at the gate) comes first.
    rig.assert_fake_cli(Some(&project.path())).await;

    let hold = launch_gate().hold();
    let message = json!({ "type": MessageType::SEND_MESSAGE.as_str(), "requestId": "r1",
        "payload": { "sessionId": "sess-starting", "workingDir": project.path(), "content": "hello" } });
    rig.router
        .handle("w1", Envelope::from_value(message).unwrap())
        .await;
    let deadline = Instant::now() + PATIENCE;
    while !rig.services.chat.is_start_pending("sess-starting") {
        assert!(Instant::now() < deadline, "the start never began");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    rig.services.restart_core().await;
    drop(hold);

    // The start ends with an error instead of a CLI.
    while rig.services.chat.is_start_pending("sess-starting") {
        assert!(Instant::now() < deadline, "the start never ended");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    rig.wait_for_idle_queue().await;
    assert_eq!(
        rig.services.chat.processes_started(),
        0,
        "a CLI was spawned after the restart"
    );
    assert!(project.records().is_empty());
    assert!(rig.services.sessions.get_runtime_sessions().is_empty());
    let errors = rig.recorder.payloads("w1", MessageType::SERVICE_ERROR);
    assert!(
        errors
            .iter()
            .any(|e| e["error"].as_str().is_some_and(|m| m.contains("restarted"))),
        "{errors:?}"
    );
}
