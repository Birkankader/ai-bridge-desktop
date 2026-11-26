//! Over the loopback gateway: the suggested next message, a side request after a turn ends that the
//! window gets as `PROMPT_SUGGESTION` and the journal never sees.
use super::*;

/// After `configure`, which writes the same file.
fn suggestions_setting(rig: &TestRig, on: bool) {
    std::fs::write(
        rig.paths.data_dir().join("settings.js"),
        format!("export default {{ promptSuggestionEnabled: {on} }};"),
    )
    .unwrap();
}

fn suggestions(rig: &TestRig) -> Vec<Value> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|sent| sent.kind == MessageType::PROMPT_SUGGESTION.as_str())
        .filter_map(|sent| sent.payload)
        .collect()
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
async fn a_turn_that_ends_suggests_the_next_message_to_the_window_only() {
    let gateway = Gateway::new(vec![
        Reply::final_text("The form is fixed. Shall I run the tests?"),
        Reply::final_text("\"Yes, run the tests\""),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-suggestion");
    let session = "native-suggestion";
    configure(&rig, &gateway, session, &cwd);
    suggestions_setting(&rig, true);
    rig.services
        .native
        .execute(turn(session, &cwd, "The login form is broken"), "t1")
        .await
        .unwrap();
    until("the suggestion", || !suggestions(&rig).is_empty()).await;
    let sent = suggestions(&rig);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["sessionId"], session);
    assert_eq!(sent[0]["suggestion"], "Yes, run the tests");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let run = records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .map(|record| record["runId"].clone())
        .unwrap();
    assert_eq!(sent[0]["runId"], run);

    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        // No tools, and the chat's words as data.
        assert!(requests[1]["tools"]
            .as_array()
            .is_none_or(|tools| tools.is_empty()));
        let asked = requests[1]["messages"].to_string();
        assert!(asked.contains("The login form is broken") && asked.contains("run the tests?"));
    }
    // The side request is not in the chat: the journal reads as if it had not been asked.
    assert!(!records
        .iter()
        .map(Value::to_string)
        .any(|record| record.contains("Yes, run the tests")));
}

#[tokio::test]
async fn none_and_the_setting_off_send_nothing() {
    let gateway = Gateway::new(vec![
        Reply::final_text("All done"),
        Reply::final_text("NONE"),
        Reply::final_text("Done again"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-suggestion-none");
    let session = "native-suggestion-none";
    configure(&rig, &gateway, session, &cwd);
    suggestions_setting(&rig, true);
    let runtime = rig.services.native.clone();
    runtime
        .execute(turn(session, &cwd, "Tidy the imports"), "t1")
        .await
        .unwrap();
    until("the suggestion request", || {
        gateway.requests.lock().unwrap().len() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(suggestions(&rig).is_empty());

    suggestions_setting(&rig, false);
    runtime
        .execute(turn(session, &cwd, "And the tests"), "t2")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
    assert!(suggestions(&rig).is_empty());
}

#[tokio::test]
async fn plan_mode_asks_for_no_suggestion() {
    let gateway = Gateway::new(vec![Reply::final_text("Here is the plan.")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-suggestion-plan");
    let session = "native-suggestion-plan";
    configure(&rig, &gateway, session, &cwd);
    suggestions_setting(&rig, true);
    let mut planned = turn(session, &cwd, "Plan the login fix");
    planned.mode = Some("plan".into());
    rig.services.native.execute(planned, "t1").await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    assert!(suggestions(&rig).is_empty());
}
