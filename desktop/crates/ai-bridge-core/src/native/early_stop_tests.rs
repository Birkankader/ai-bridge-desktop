//! Replies that would end a turn too early (`early_stop`), as a turn meets them.
use super::*;

fn nudges<'a>(records: &'a [Value], reason: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|record| {
            record["event"]["type"] == "auto_continue" && record["event"]["reason"] == reason
        })
        .map(|record| &record["event"])
        .collect()
}

const WRITTEN_CALL: &str =
    "I'll read it.\n<tool_call>read_file\n<arg_key>path</arg_key>\n<arg_value>a.txt</arg_value>\n</tool_call>";

#[tokio::test]
async fn a_tool_call_written_as_text_is_sent_back_and_then_made() {
    let gateway = Gateway::new(vec![
        Reply::final_text(WRITTEN_CALL),
        Reply::tools(vec![("read", "read_file", json!({"path":"a.txt"}))]),
        Reply::final_text("It says hello."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("tool-text");
    std::fs::write(std::path::Path::new(&cwd).join("a.txt"), "hello").unwrap();
    let session = "tool-text";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "what does a.txt say"), "task")
        .await
        .unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let sent_back = nudges(&records, "tool_text");
    assert_eq!(sent_back.len(), 1);
    assert_eq!(sent_back[0]["attempt"], 1);
    assert_eq!(sent_back[0]["maxAttempts"], 2);
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[1]["messages"]
        .to_string()
        .contains("wrote a tool call as text (`<tool_call>`)"));
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "tool_result"
            && record["event"]["toolCallId"] == "read"
            && record["event"]["isError"] == false));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_turn_is_asked_about_text_calls_twice_and_then_ends() {
    let gateway = Gateway::new(vec![
        Reply::final_text(WRITTEN_CALL),
        Reply::final_text(WRITTEN_CALL),
        Reply::final_text(WRITTEN_CALL),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("tool-text-limit");
    let session = "tool-text-limit";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "read a.txt"), "task")
        .await
        .unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(nudges(&records, "tool_text").len(), 2);
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn open_steps_of_the_turns_plan_are_shown_once() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "plan",
            "update_plan",
            json!({"steps":[
                {"step":"Find the bug","status":"done"},
                {"step":"Fix the parser","status":"in_progress"},
                {"step":"Run the tests","status":"pending"}
            ]}),
        )]),
        Reply::final_text("Next I will fix the parser."),
        Reply::final_text("The fix waits for your answer about the format."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("open-plan");
    let session = "open-plan";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "fix the parser"), "task")
        .await
        .unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let shown = nudges(&records, "open_plan");
    assert_eq!(shown.len(), 1, "once a turn, though the steps stay open");
    let note = shown[0]["content"].as_str().unwrap();
    assert!(note.contains("- Fix the parser\n- Run the tests"), "{note}");
    assert!(!note.contains("Find the bug"), "{note}");
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn a_question_plan_mode_and_an_earlier_turns_plan_end_the_turn_as_before() {
    let open = || {
        Reply::tools(vec![(
            "plan",
            "update_plan",
            json!({"steps":[{"step":"Change the schema","status":"pending"}]}),
        )])
    };
    let gateway = Gateway::new(vec![
        open(),
        Reply::final_text("Should the old column be kept?"),
        // The next turn records no plan of its own; the earlier one is not its plan.
        Reply::final_text("Kept."),
        open(),
        Reply::final_text("Planned."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("open-plan-quiet");
    let session = "open-plan-quiet";
    configure(&rig, &gateway, session, &cwd);
    let native = &rig.services.native;
    native
        .execute(turn(session, &cwd, "change it"), "task")
        .await
        .unwrap();
    native
        .execute(turn(session, &cwd, "keep it"), "task")
        .await
        .unwrap();
    let plan = Turn {
        mode: Some("plan".into()),
        ..turn(session, &cwd, "plan the next one")
    };
    native.execute(plan, "task").await.unwrap();

    let records = native.store.read(&cwd, session).unwrap();
    assert!(nudges(&records, "open_plan").is_empty());
    assert_eq!(gateway.requests.lock().unwrap().len(), 5);
}

fn nudging(rig: &TestRig) {
    rig.services
        .native
        .verify_nudges
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

#[tokio::test]
async fn a_turn_that_changed_code_and_ran_nothing_is_asked_once_to_check_it() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "edit",
            "edit_file",
            json!({"path":"lib.rs","old_string":"1","new_string":"2"}),
        )]),
        Reply::final_text("Changed it."),
        Reply::tools(vec![("check", "run_command", json!({"command":"echo ok"}))]),
        Reply::final_text("It builds."),
        // The next turn writes again and stops twice: it is asked once, then the turn ends.
        Reply::tools(vec![(
            "again",
            "edit_file",
            json!({"path":"lib.rs","old_string":"2","new_string":"3"}),
        )]),
        Reply::final_text("Changed it again."),
        Reply::final_text("Nothing here can check it."),
    ])
    .await;
    let rig = TestRig::new();
    nudging(&rig);
    let cwd = rig.project_dir("verify-nudge");
    std::fs::write(
        std::path::Path::new(&cwd).join("lib.rs"),
        "const A: u8 = 1;\n",
    )
    .unwrap();
    let session = "verify-nudge";
    configure(&rig, &gateway, session, &cwd);
    let bypass = |text: &str| Turn {
        mode: Some("bypass".into()),
        ..turn(session, &cwd, text)
    };
    let native = &rig.services.native;
    native.execute(bypass("change it"), "task").await.unwrap();

    let records = native.store.read(&cwd, session).unwrap();
    let asked = nudges(&records, "verify");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["maxAttempts"], 1);
    let note = asked[0]["content"].as_str().unwrap();
    assert!(note.contains("lib.rs)"), "{note}");
    assert!(gateway.requests.lock().unwrap()[2]["messages"]
        .to_string()
        .contains("ran no command after your last change"));
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");

    native.execute(bypass("again"), "task").await.unwrap();
    let records = native.store.read(&cwd, session).unwrap();
    assert_eq!(nudges(&records, "verify").len(), 2, "one a turn");
    assert_eq!(gateway.requests.lock().unwrap().len(), 7);
    assert_eq!(records.last().unwrap()["event"]["status"], "completed");
}

#[tokio::test]
async fn documentation_and_a_question_end_the_turn_without_the_check() {
    let edit = |id: &str, path: &str, from: &str, to: &str| {
        Reply::tools(vec![(
            id,
            "edit_file",
            json!({"path":path,"old_string":from,"new_string":to}),
        )])
    };
    let gateway = Gateway::new(vec![
        edit("docs", "README.md", "old", "new"),
        Reply::final_text("Documented."),
        edit("code", "lib.rs", "1", "2"),
        Reply::final_text("Should I also change the tests?"),
    ])
    .await;
    let rig = TestRig::new();
    nudging(&rig);
    let cwd = rig.project_dir("verify-quiet");
    std::fs::write(std::path::Path::new(&cwd).join("README.md"), "old\n").unwrap();
    std::fs::write(
        std::path::Path::new(&cwd).join("lib.rs"),
        "const A: u8 = 1;\n",
    )
    .unwrap();
    let session = "verify-quiet";
    configure(&rig, &gateway, session, &cwd);
    let bypass = |text: &str| Turn {
        mode: Some("bypass".into()),
        ..turn(session, &cwd, text)
    };
    let native = &rig.services.native;
    native.execute(bypass("document it"), "task").await.unwrap();
    native.execute(bypass("change it"), "task").await.unwrap();

    let records = native.store.read(&cwd, session).unwrap();
    assert!(nudges(&records, "verify").is_empty());
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
}
