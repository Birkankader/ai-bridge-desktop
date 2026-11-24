//! `write_file` over a file the chat has not read, as a turn meets it.
use super::*;

fn result<'a>(records: &'a [Value], id: &str) -> &'a Value {
    &records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == id
        })
        .unwrap_or_else(|| panic!("no result for {id}"))["event"]
}

#[tokio::test]
async fn a_file_is_replaced_only_after_the_chat_read_it_also_in_a_later_turn() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "blind",
            "write_file",
            json!({"path":"lib.rs","content":"fn guessed() {}\n"}),
        )]),
        Reply::tools(vec![("look", "read_file", json!({"path":"lib.rs"}))]),
        Reply::tools(vec![(
            "seen",
            "write_file",
            json!({"path":"lib.rs","content":"fn seen() {}\n"}),
        )]),
        Reply::final_text("done"),
        Reply::tools(vec![(
            "later",
            "write_file",
            json!({"path":"lib.rs","content":"fn later() {}\n"}),
        )]),
        Reply::final_text("done again"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("read-first");
    std::fs::write(std::path::Path::new(&cwd).join("lib.rs"), "fn user() {}\n").unwrap();
    let session = "read-first";
    configure(&rig, &gateway, session, &cwd);
    let bypass = |text: &str| Turn {
        mode: Some("bypass".into()),
        ..turn(session, &cwd, text)
    };
    rig.services
        .native
        .execute(bypass("rewrite it"), "task")
        .await
        .unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    // The blind write is refused before any approval, and the file is the user's until it was read.
    let blind = result(&records, "blind");
    assert_eq!(blind["isError"], true);
    assert!(
        blind["content"]["error"]
            .as_str()
            .unwrap()
            .contains("has not read it"),
        "{blind}"
    );
    assert_eq!(result(&records, "seen")["isError"], false);
    let file = std::path::Path::new(&cwd).join("lib.rs");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "fn seen() {}\n");

    // A later turn knows the read from the journal.
    rig.services
        .native
        .execute(bypass("once more"), "task")
        .await
        .unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(result(&records, "later")["isError"], false);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "fn later() {}\n");
    // The model was told what to do instead.
    let requests = gateway.requests.lock().unwrap();
    let told = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == "blind")
        .unwrap()["content"]
        .to_string();
    assert!(told.contains("Read it with read_file first"), "{told}");
}
