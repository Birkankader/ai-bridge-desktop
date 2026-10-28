//! Background tasks as a window meets them: the live output of a log, the transcript of an agent,
//! and the paths that must not be readable - through the router and the real file watcher, over
//! temporary folders.

#[path = "search_support/mod.rs"]
mod support;

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use support::{eventually, Rig};

const CHANGED: &str = "BACKGROUND_TASK_OUTPUT_CHANGED";

/// The rig with its own tmp root for task output.
fn rig_with_tmp() -> (Rig, PathBuf) {
    let rig = Rig::new();
    let tmp = rig.paths.home().join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    rig.services.background.set_tmp_base(Some(&tmp));
    (rig, tmp)
}

fn append(path: &Path, text: &str) {
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

#[tokio::test]
async fn a_growing_log_reaches_the_window_as_a_snapshot_and_then_appends() {
    let (rig, tmp) = rig_with_tmp();
    let log = tmp.join("build.output");
    std::fs::write(&log, "compiling\n").unwrap();
    let file = log.to_string_lossy().into_owned();

    rig.tell(
        "main",
        "WATCH_BACKGROUND_TASK_OUTPUT",
        json!({ "outputFile": file }),
    )
    .await;
    eventually("the snapshot", || {
        !rig.sink.pushes("main", CHANGED).is_empty()
    })
    .await;
    let first = &rig.sink.pushes("main", CHANGED)[0];
    assert_eq!(first["kind"], "snapshot");
    assert_eq!(first["outputFile"], file.as_str());
    assert_eq!(first["text"], "compiling\n");

    append(&log, "linking\n");
    eventually("the append", || rig.sink.pushes("main", CHANGED).len() >= 2).await;
    let last = rig.sink.pushes("main", CHANGED).pop().unwrap();
    assert_eq!(last["kind"], "append");
    assert_eq!(last["offset"], 10);
    assert_eq!(last["endOffset"], 18);
    assert_eq!(last["text"], "linking\n");

    // Truncated and rewritten: the window is told to start over.
    std::fs::write(&log, "fresh\n").unwrap();
    eventually("the reset", || {
        rig.sink
            .pushes("main", CHANGED)
            .last()
            .is_some_and(|p| p["kind"] == "reset")
    })
    .await;
    assert_eq!(
        rig.sink.pushes("main", CHANGED).pop().unwrap()["text"],
        "fresh\n"
    );

    rig.tell(
        "main",
        "UNWATCH_BACKGROUND_TASK_OUTPUT",
        json!({ "outputFile": file }),
    )
    .await;
    let count = rig.sink.pushes("main", CHANGED).len();
    append(&log, "after unwatch\n");
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    assert_eq!(rig.sink.pushes("main", CHANGED).len(), count);
}

#[tokio::test]
async fn two_windows_watch_one_log_and_closing_one_does_not_stop_the_other() {
    let (rig, tmp) = rig_with_tmp();
    let log = tmp.join("shared.output");
    std::fs::write(&log, "one\n").unwrap();
    let file = log.to_string_lossy().into_owned();
    for window in ["left", "right"] {
        rig.tell(
            window,
            "WATCH_BACKGROUND_TASK_OUTPUT",
            json!({ "outputFile": file }),
        )
        .await;
    }
    eventually("both snapshots", || {
        !rig.sink.pushes("left", CHANGED).is_empty()
            && !rig.sink.pushes("right", CHANGED).is_empty()
    })
    .await;
    assert_eq!(rig.services.background.watchers.watched_files(), 1);

    rig.router.disconnect("left");
    assert_eq!(rig.services.background.watchers.watched_files(), 1);
    let left = rig.sink.pushes("left", CHANGED).len();
    append(&log, "two\n");
    eventually("the remaining window's append", || {
        rig.sink.pushes("right", CHANGED).len() >= 2
    })
    .await;
    assert_eq!(
        rig.sink.pushes("left", CHANGED).len(),
        left,
        "the closed window hears nothing"
    );

    rig.router.disconnect("right");
    assert_eq!(rig.services.background.watchers.watched_files(), 0);
}

#[tokio::test]
async fn a_file_outside_the_task_folders_is_never_read() {
    let (rig, _tmp) = rig_with_tmp();
    let secret = rig.paths.home().join("secret.txt");
    std::fs::write(&secret, "top secret").unwrap();
    rig.tell(
        "main",
        "WATCH_BACKGROUND_TASK_OUTPUT",
        json!({ "outputFile": secret.to_string_lossy() }),
    )
    .await;
    eventually("the push", || !rig.sink.pushes("main", CHANGED).is_empty()).await;
    assert!(rig
        .sink
        .pushes("main", CHANGED)
        .iter()
        .all(|p| p["text"] == ""));
}

#[tokio::test]
async fn an_agent_transcript_arrives_as_the_cli_wrote_it() {
    let rig = Rig::new();
    let dir = rig
        .claude_dir()
        .join("projects")
        .join("proj")
        .join("sess")
        .join("subagents")
        .join("workflows")
        .join("wf_1");
    std::fs::create_dir_all(&dir).unwrap();
    let lines = [
        json!({ "type": "user", "uuid": "u1", "message": { "role": "user", "content": "go" } }),
        json!({ "type": "assistant", "uuid": "u2", "extra": { "keepMe": [1, { "deep": true }] },
                "message": { "role": "assistant", "content": [{ "type": "text", "text": "done" }] } }),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(dir.join("agent-a1.jsonl"), text + "{\"half").unwrap();

    let answers = rig
        .ask(
            "main",
            "GET_AGENT_TRANSCRIPT",
            "t",
            json!({ "transcriptDir": dir.to_string_lossy(), "agentId": "a1" }),
        )
        .await;
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].kind, "ACK");
    let payload = answers[0].payload.clone().unwrap();
    assert_eq!(payload["status"], "ok");
    assert_eq!(payload["truncated"], false);
    assert_eq!(payload["entries"], Value::Array(lines.to_vec()));

    // The same request for an agent that has not started, and for one that tries to climb out.
    for agent in ["not-yet", "../../../x"] {
        let answers = rig
            .ask(
                "main",
                "GET_AGENT_TRANSCRIPT",
                "t2",
                json!({ "transcriptDir": dir.to_string_lossy(), "agentId": agent }),
            )
            .await;
        assert_eq!(answers[0].payload.clone().unwrap()["entries"], json!([]));
    }
}

#[tokio::test]
async fn finding_a_task_output_for_a_made_up_task_is_a_null_path() {
    let (rig, _tmp) = rig_with_tmp();
    let answers = rig
        .ask(
            "main",
            "FIND_BG_TASK_OUTPUT_PATH",
            "f",
            json!({ "taskId": "no-such-task", "workingDir": "/work" }),
        )
        .await;
    assert_eq!(answers[0].kind, "ACK");
    assert_eq!(
        answers[0].payload.clone().unwrap(),
        json!({ "requestId": "f", "path": null })
    );
}
