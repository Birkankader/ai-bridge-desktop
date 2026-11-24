//! Tool results that went stale are left out of what a turn sends, together, and stay out.
use super::*;

const LEFT_OUT: &str = "[Left out to keep the context small: the same read_file call";

fn tool_content(request: &Value, id: &str) -> String {
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == id)
        .and_then(|message| message["content"].as_str())
        .unwrap_or_else(|| panic!("no result for {id}"))
        .to_owned()
}

#[tokio::test]
async fn files_read_again_leave_their_older_copies_out_together_and_the_prefix_holds() {
    let read =
        |id: &str, path: &str| Reply::tools(vec![(id, "read_file", json!({ "path": path }))]);
    let gateway = Gateway::new(vec![
        read("r1", "a.txt"),
        read("r2", "b.txt"),
        read("r3", "c.txt"),
        read("r4", "a.txt"),
        read("r5", "b.txt"),
        read("r6", "c.txt"),
        read("r7", "d.txt"),
        Reply::final_text("done"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("stale-output");
    let dir = std::path::Path::new(&cwd);
    // About 28 KiB a read: three copies read again are over 64 KiB and a fifth of what was read.
    for name in ["a", "b", "c"] {
        let text = (0..500)
            .map(|line| format!("{name} line {line:04} {}\n", "-".repeat(36)))
            .collect::<String>();
        std::fs::write(dir.join(format!("{name}.txt")), text).unwrap();
    }
    std::fs::write(dir.join("d.txt"), "small\n").unwrap();
    let session = "stale-output";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read them"), "task")
        .await
        .unwrap();

    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 8);
    // Two copies read again (56 KiB) are not yet enough to change the history.
    for id in ["r1", "r2"] {
        assert!(
            !tool_content(&requests[5], id).starts_with(LEFT_OUT),
            "{id} too early"
        );
    }
    // The third is, and the three older copies go together; the newer copies stay.
    for id in ["r1", "r2", "r3"] {
        assert!(tool_content(&requests[6], id).starts_with(LEFT_OUT), "{id}");
    }
    for id in ["r4", "r5", "r6"] {
        assert!(tool_content(&requests[6], id).contains("line 0499"), "{id}");
    }
    // The next request repeats that history byte for byte up to the newest result, so the
    // provider's cache holds.
    let before = requests[6]["messages"].as_array().unwrap();
    let after = requests[7]["messages"].as_array().unwrap();
    let last = before
        .iter()
        .position(|message| message["tool_call_id"] == "r6")
        .unwrap();
    assert_eq!(before[..=last], after[..=last]);

    // The journal keeps every byte the reads returned.
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let first = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "r1"
        })
        .unwrap();
    assert!(first["event"]["content"]["content"]
        .as_str()
        .unwrap()
        .contains("a line 0499"));
}
