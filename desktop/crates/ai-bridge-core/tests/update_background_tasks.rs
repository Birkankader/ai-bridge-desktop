//! An update of the app while a CLI has a background task running, over the real CLI driver and the
//! fake CLI (`src/bin/fake-claude.rs`): the CLI reports `task_started` for a dev server that never
//! finishes, the window asks to install and is told `busy` with `reason: 'backgroundTasks'` and the
//! count, asks again with `allowBackgroundTasks` ("Install anyway"), and the install ends the CLI
//! (its process is gone and the task is `stopped`), writes the windows down and calls the installer.
//! A reply that is running cannot be forced, and once the installer was called the core turns
//! new work away.

mod chat_support;

use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const SESSION: &str = "sess-dev-server";

fn task_started() -> Value {
    json!({ "emit": { "type": "system", "subtype": "task_started", "session_id": "$session",
        "tool_use_id": "toolu_dev", "task_id": "bdev1", "task_type": "local_bash",
        "description": "npm run dev" } })
}

/// A turn that starts a dev server in the background and ends, with the CLI still alive.
fn dev_server_turn() -> Vec<Value> {
    vec![
        init(),
        expect_user(),
        task_started(),
        assistant("The dev server is running in the background."),
        result("done"),
        sleeping(),
    ]
}

/// A turn that has started the dev server and is still replying.
fn dev_server_and_still_replying() -> Vec<Value> {
    vec![
        init(),
        expect_user(),
        task_started(),
        assistant("Starting the dev server..."),
        sleeping(),
    ]
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn install(rig: &Rig, payload: Value) -> Value {
    rig.request("w1", MessageType::INSTALL_UPDATE, payload)
        .await
        .payload()
}

/// Offer an update and let the window learn of it.
async fn offer_update(rig: &Rig) {
    rig.host.offer_update("0.14.0");
    let found = rig
        .request("w1", MessageType::CHECK_FOR_UPDATE, json!({}))
        .await
        .payload();
    assert_eq!(found["available"], true, "{found}");
}

#[tokio::test]
async fn a_dev_server_in_the_background_is_named_and_install_anyway_ends_it_with_its_cli() {
    let rig = Rig::new();
    let project = rig.project("dev-server", &dev_server_turn());
    rig.send_message("w1", &project, SESSION, "start the dev server", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    rig.wait_for_starts(&project, 1).await;
    let pid = project.pid(0);
    assert!(is_alive(pid));
    // The core counted what the CLI reported.
    assert_eq!(rig.services.workflows.running_count(), 1);
    offer_update(&rig).await;

    // Not streaming, not queued: the background task alone makes it ask.
    let busy = install(&rig, json!({})).await;
    assert_eq!(
        busy,
        json!({ "requestId": busy["requestId"], "status": "busy",
            "reason": "backgroundTasks", "count": 1 })
    );
    assert!(rig.host.update_calls().is_empty(), "nothing was downloaded");
    assert!(is_alive(pid), "nothing was ended");
    assert!(!rig.services.install_gate.is_up());

    // "Install anyway".
    let started = install(&rig, json!({ "allowBackgroundTasks": true })).await;
    assert_eq!(started["status"], "ok", "{started}");
    until("the installer", || {
        rig.host.update_calls().last() == Some(&"install")
    })
    .await;

    // The order of the core: download, then (the CLIs ended) the windows written down, then the installer.
    assert_eq!(
        rig.host.update_calls(),
        vec!["download", "save_window_state", "install"]
    );
    // The CLI, and with it the dev server, is gone before the windows are saved ...
    wait_until_gone_async(pid).await;
    // ... the window that watched the task is told it was stopped ...
    let progress = rig.recorder.payloads("w1", MessageType::WORKFLOW_PROGRESS);
    assert_eq!(
        progress.last().map(|task| task["status"].clone()),
        Some(json!("stopped")),
        "{progress:?}"
    );
    assert_eq!(rig.services.workflows.running_count(), 0);
    // ... and the core turns new work away from now on.
    assert!(rig.services.install_gate.is_up());
    let refused = rig
        .send_message("w1", &project, SESSION, "one more thing", json!({}))
        .await
        .payload();
    assert_eq!(refused["reason"], "updateInstalling", "{refused}");
    assert_eq!(project.records().len(), 1, "no new CLI was started");
}

#[tokio::test]
async fn install_anyway_does_not_cover_a_reply_that_is_still_running() {
    let rig = Rig::new();
    let project = rig.project("replying", &dev_server_and_still_replying());
    rig.send_message("w1", &project, SESSION, "start the dev server", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "assistant").await;
    rig.wait_for_starts(&project, 1).await;
    let pid = project.pid(0);
    assert_eq!(rig.services.workflows.running_count(), 1);
    offer_update(&rig).await;

    for payload in [json!({}), json!({ "allowBackgroundTasks": true })] {
        let busy = install(&rig, payload).await;
        assert_eq!(busy["status"], "busy", "{busy}");
        assert_eq!(busy["reason"], "reply", "{busy}");
        assert!(busy.get("count").is_none(), "{busy}");
    }
    assert!(rig.host.update_calls().is_empty());
    assert!(is_alive(pid), "the reply was not cut off");
}
