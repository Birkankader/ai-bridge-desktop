//! The note the app writes when the model keeps making the same calls and getting the same answers.
use super::*;

fn note_at(request: &Value) -> Option<usize> {
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .position(|message| {
            message["role"] == "system"
                && message["content"]
                    .as_str()
                    .is_some_and(|text| text.contains("the same read_file call 3 times in a row"))
        })
}

#[tokio::test]
async fn the_same_call_with_the_same_result_three_times_gets_one_note_and_the_turn_goes_on() {
    let read = |id: &str| Reply::tools(vec![(id, "read_file", json!({"path":"same.txt"}))]);
    let gateway = Gateway::new(vec![
        read("r1"),
        read("r2"),
        read("r3"),
        read("r4"),
        Reply::final_text("done"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("repeat-guard");
    std::fs::write(std::path::Path::new(&cwd).join("same.txt"), "unchanged\n").unwrap();
    let session = "repeat-guard";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read it"), "task")
        .await
        .unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let notes = records
        .iter()
        .filter(|record| record["event"]["type"] == "repeated_calls")
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 1, "{records:?}");
    assert_eq!(notes[0]["event"]["toolCallIds"], json!(["r1", "r2", "r3"]));
    // Nothing was stopped or asked: the turn went on to its end.
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "turn_ended" && record["event"]["status"] == "completed"
    }));
    // The window was told, so the transcript can show the line.
    assert!(events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "repeated_calls"));

    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert!(note_at(&requests[2]).is_none());
    let at = note_at(&requests[3]).expect("the request after the third same result has the note");
    // Directly after the third result, and in the next request at the same place with the same
    // history before it, so what the provider cached still matches.
    assert_eq!(requests[3]["messages"][at - 1]["tool_call_id"], "r3");
    assert_eq!(note_at(&requests[4]), Some(at));
    assert_eq!(
        requests[3]["messages"].as_array().unwrap()[..=at],
        requests[4]["messages"].as_array().unwrap()[..=at]
    );
}
