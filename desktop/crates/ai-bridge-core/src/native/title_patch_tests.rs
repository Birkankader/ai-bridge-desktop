//! Over the loopback gateway: the generated chat title, a side request that never touches its turn,
//! and `apply_patch`, one approval and one Restore for several files.
use super::*;

/// After `configure`, which writes the same file.
fn titles_setting(rig: &TestRig, on: bool) {
    std::fs::write(
        rig.paths.data_dir().join("settings.js"),
        format!("export default {{ generateChatTitles: {on} }};"),
    )
    .unwrap();
}

fn listed_title(rig: &TestRig, cwd: &str, session: &str) -> Value {
    rig.services
        .native
        .store
        .list(cwd)
        .unwrap()
        .into_iter()
        .find(|row| row["sessionId"] == session || row["id"] == session)
        .map(|row| row["title"].clone())
        .unwrap_or(Value::Null)
}

fn renamed_broadcast(rig: &TestRig) -> Option<Value> {
    rig.sink
        .broadcasts()
        .into_iter()
        .find(|envelope| {
            envelope.kind == "SESSIONS_UPDATED"
                && envelope
                    .payload
                    .as_ref()
                    .is_some_and(|payload| payload["action"] == "rename")
        })
        .and_then(|envelope| envelope.payload)
}

async fn until(what: &str, ready: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out: {what}"));
}

#[tokio::test]
async fn the_first_reply_names_the_chat_with_one_request_and_tells_the_windows() {
    let gateway = Gateway::new(vec![
        Reply::final_text("All done"),
        Reply::final_text("\"Fix the login bug.\""),
        Reply::final_text("Second answer"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-title");
    let session = "native-title";
    configure(&rig, &gateway, session, &cwd);
    titles_setting(&rig, true);
    let runtime = rig.services.native.clone();
    runtime
        .execute(turn(session, &cwd, "The login form is broken"), "t1")
        .await
        .unwrap();
    until("the title", || {
        rig.services.native.store.has_title(&cwd, session)
    })
    .await;
    assert_eq!(listed_title(&rig, &cwd, session), "Fix the login bug");
    until("the broadcast", || renamed_broadcast(&rig).is_some()).await;
    let broadcast = renamed_broadcast(&rig).unwrap();
    assert_eq!(broadcast["session"]["sessionId"], session);
    assert_eq!(broadcast["session"]["title"], "Fix the login bug");

    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        // No tools, and the chat's words as data.
        assert!(requests[1]["tools"]
            .as_array()
            .is_none_or(|tools| tools.is_empty()));
        let asked = requests[1]["messages"].to_string();
        assert!(asked.contains("The login form is broken") && asked.contains("All done"));
    }
    // The side request is not in the chat: its frames are not journaled, and the turn reads the same.
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!records
        .iter()
        .map(Value::to_string)
        .any(|record| record.contains("Fix the login bug")));

    // A later turn of the same chat asks nothing more.
    runtime
        .execute(turn(session, &cwd, "And another thing"), "t2")
        .await
        .unwrap();
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn a_title_the_user_typed_while_it_was_asked_stays() {
    let gateway = Gateway::new_with_delay(
        vec![
            Reply::final_text("All done"),
            Reply::final_text("Generated title"),
        ],
        Some((1, Duration::from_millis(300))),
    )
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-title-user");
    let session = "native-title-user";
    configure(&rig, &gateway, session, &cwd);
    titles_setting(&rig, true);
    rig.services
        .native
        .execute(turn(session, &cwd, "The login form is broken"), "t1")
        .await
        .unwrap();
    until("the title request", || {
        gateway.requests.lock().unwrap().len() == 2
    })
    .await;
    rig.services
        .native
        .store
        .rename(&cwd, session, "Mine")
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(listed_title(&rig, &cwd, session), "Mine");
    assert!(renamed_broadcast(&rig).is_none());
}

#[tokio::test]
async fn a_failed_title_request_is_silent_and_the_turn_is_untouched() {
    let gateway = Gateway::new(vec![
        Reply::final_text("All done"),
        Reply::error(500, r#"{"error":"nope"}"#),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-title-failed");
    let session = "native-title-failed";
    configure(&rig, &gateway, session, &cwd);
    titles_setting(&rig, true);
    rig.services
        .native
        .execute(turn(session, &cwd, "The login form is broken"), "t1")
        .await
        .unwrap();
    until("the title request", || {
        gateway.requests.lock().unwrap().len() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // The one attempt is all it gets, and the chat keeps the title from its first message.
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(!rig.services.native.store.has_title(&cwd, session));
    assert_eq!(
        listed_title(&rig, &cwd, session),
        "The login form is broken"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "turn_ended"
            && record["event"]["status"] == "completed"));
}

#[tokio::test]
async fn with_the_setting_off_nothing_is_asked() {
    let gateway = Gateway::new(vec![Reply::final_text("All done")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-title-off");
    let session = "native-title-off";
    configure(&rig, &gateway, session, &cwd);
    titles_setting(&rig, false);
    rig.services
        .native
        .execute(turn(session, &cwd, "The login form is broken"), "t1")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    assert!(!rig.services.native.store.has_title(&cwd, session));
}

#[tokio::test]
async fn one_card_one_restore_for_every_file_of_a_patch() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "patch",
            "apply_patch",
            json!({"edits":[
                {"path":"a.txt","old_string":"one","new_string":"1"},
                {"path":"b.txt","old_string":"two","new_string":"2"},
                {"path":"c.txt","content":"new\n"},
            ]}),
        )]),
        Reply::final_text("Patched"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-patch");
    let session = "native-patch";
    let folder = std::path::Path::new(&cwd);
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    std::fs::write(folder.join("b.txt"), "two\n").unwrap();
    configure(&rig, &gateway, session, &cwd);
    let runtime = rig.services.native.clone();
    let running = {
        let runtime = runtime.clone();
        let turn = turn(session, &cwd, "Change them");
        tokio::spawn(async move { runtime.execute(turn, "patch-turn").await })
    };
    let card = wait_named_permission(&rig, "apply_patch").await;
    let files = card["event"]["preview"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    assert_eq!(files[0]["after"], "1\n");
    assert_eq!(files[2]["createsFile"], true);
    // Nothing moves until the one answer.
    assert_eq!(
        std::fs::read_to_string(folder.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(!folder.join("c.txt").exists());
    answer(&runtime, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("a.txt")).unwrap(),
        "1\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("b.txt")).unwrap(),
        "2\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("c.txt")).unwrap(),
        "new\n"
    );

    let records = runtime.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "permission_requested")
            .count(),
        1
    );
    let run = records
        .iter()
        .find(|r| r["event"]["type"] == "turn_started")
        .unwrap()["runId"]
        .as_str()
        .unwrap();
    let roots = crate::native::tools::paths::canonical_roots(&[cwd.clone().into()]).unwrap();
    let preview = runtime
        .checkpoints
        .preview(&runtime, &cwd, session, run, &roots)
        .unwrap();
    assert_eq!(preview["canRestore"], true, "{preview}");
    let restored = runtime
        .checkpoints
        .restore(
            &runtime,
            &cwd,
            session,
            preview["previewId"].as_str().unwrap(),
            &roots,
        )
        .await
        .unwrap();
    assert_eq!(restored["status"], "completed");
    assert_eq!(
        std::fs::read_to_string(folder.join("a.txt")).unwrap(),
        "one\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("b.txt")).unwrap(),
        "two\n"
    );
    assert!(!folder.join("c.txt").exists());
}

#[tokio::test]
async fn a_wrong_patch_asks_nothing_and_writes_nothing() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "patch",
            "apply_patch",
            json!({"edits":[
                {"path":"a.txt","old_string":"one","new_string":"1"},
                {"path":"b.txt","old_string":"missing","new_string":"2"},
            ]}),
        )]),
        Reply::final_text("Understood"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-patch-wrong");
    let session = "native-patch-wrong";
    let folder = std::path::Path::new(&cwd);
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    std::fs::write(folder.join("b.txt"), "two\n").unwrap();
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "Change them"), "patch-turn")
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("a.txt")).unwrap(),
        "one\n"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "permission_requested"));
    let result = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["name"] == "apply_patch")
        .unwrap();
    assert_eq!(result["event"]["isError"], true);
    assert!(result["event"]["content"].to_string().contains("b.txt"));
}
