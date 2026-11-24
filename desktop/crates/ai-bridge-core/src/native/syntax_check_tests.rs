//! The syntax check after an edit, as the model reads it in the turn.
use super::*;

#[tokio::test]
async fn an_edit_that_breaks_the_syntax_is_saved_and_the_model_reads_where() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "write",
            "write_file",
            json!({"path":"lib.rs","content":"fn a() {\n    let x = ;\n}\n"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("syntax-check");
    let session = "syntax-check";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "write it");
    let running = tokio::spawn(async move { native.execute(request, "task").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // The edit is not refused: the file is there as the model wrote it.
    let written = std::fs::read_to_string(std::path::Path::new(&cwd).join("lib.rs")).unwrap();
    assert_eq!(written, "fn a() {\n    let x = ;\n}\n");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "write"
        })
        .unwrap();
    assert_eq!(result["event"]["isError"], false);
    assert_eq!(result["event"]["content"]["syntax"]["parser"], "Rust");
    assert_eq!(result["event"]["content"]["syntax"]["at"][0]["line"], 2);

    let requests = gateway.requests.lock().unwrap();
    let told = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == "write")
        .unwrap()["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(told.starts_with("Wrote 25 bytes to "), "{told}");
    assert!(
        told.contains("\nSyntax check: the Rust parser reads 1 error(s) in the file as written, 0 before this edit: line 2"),
        "{told}"
    );
    assert!(
        !told.contains("\"syntax\""),
        "the model reads a sentence, not the field: {told}"
    );
}
