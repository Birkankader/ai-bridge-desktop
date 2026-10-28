//! A WSL project opened from a Windows app (issue #57): the CLI cannot be started on the UNC path.
//! The session is told why once, and the turn then fails without a second message over the reason
//! (`StartDeclined`). Ports the first branch of `ensureClaudeProcess`.
//!
//! Windows only: elsewhere a UNC path is not a WSL host mismatch.
#![cfg(windows)]

mod chat_support;

use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::json;

#[tokio::test]
async fn a_wsl_project_on_windows_is_declined_with_one_explanation() {
    let rig = Rig::new();
    let working_dir = r"\\wsl.localhost\Ubuntu\home\me\proj";
    let ack = rig
        .request(
            "w1",
            MessageType::SEND_MESSAGE,
            json!({ "sessionId": "sess-wsl", "workingDir": working_dir, "content": "hi" }),
        )
        .await;
    assert_eq!(ack.kind(), "ACK");
    rig.recorder
        .wait_for_count("w1", MessageType::STREAM_END, 1)
        .await;
    rig.wait_for_idle_queue().await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let errors = rig.recorder.payloads("w1", MessageType::SERVICE_ERROR);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0]["type"], "WSL_HOST_MISMATCH");
    assert!(errors[0]["error"]
        .as_str()
        .unwrap()
        .starts_with("This project is inside WSL."));
    assert_eq!(errors[0]["reason"], errors[0]["error"]);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 1);
    assert!(rig.services.sessions.get_process("sess-wsl").is_none());
}

/// A prewarm of such a project says nothing at all.
#[tokio::test]
async fn a_prewarm_of_a_wsl_project_is_silent() {
    let rig = Rig::new();
    rig.connect("w1");
    let working_dir = r"\\wsl.localhost\Ubuntu\home\me\proj";
    let answer = rig
        .services
        .chat
        .prewarm_claude_process("w1", working_dir, "sess-wsl-warm", None, None)
        .await;
    assert_eq!(answer, Ok(false));
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);
}
