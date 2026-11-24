//! `offer_new_chat` over the loopback gateway: the card's two answers, a refused call and the setting.
use super::*;

fn offering() -> Reply {
    Reply::tools(vec![(
        "offer",
        "offer_new_chat",
        json!({"title":"Plan a trip"}),
    )])
}

fn offer_result(rig: &TestRig, cwd: &str, session: &str) -> Value {
    rig.services
        .native
        .store
        .read(cwd, session)
        .unwrap()
        .into_iter()
        .rev()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["name"] == "offer_new_chat"
        })
        .map(|record| record["event"].clone())
        .expect("a result for offer_new_chat")
}

/// The chat's first turn, so the next message has something to be unrelated to.
async fn first_turn(rig: &TestRig, session: &str, cwd: &str) {
    rig.services
        .native
        .execute(turn(session, cwd, "Fix the login page"), "offer-first")
        .await
        .unwrap();
}

fn start(rig: &TestRig, next: Turn) -> tokio::task::JoinHandle<Result<(), String>> {
    let runtime = rig.services.native.clone();
    tokio::spawn(async move { runtime.execute(next, "offer-second").await })
}

fn choose(rig: &TestRig, card: &Value, move_it: bool) -> Option<Result<Option<Value>, String>> {
    rig.services.native.answer_offer(
        card["sessionId"].as_str().unwrap(),
        card["runId"].as_str().unwrap(),
        card["event"]["requestId"].as_str().unwrap(),
        card["event"]["toolCallId"].as_str().unwrap(),
        move_it,
    )
}

#[tokio::test]
async fn moving_the_message_ends_the_turn_and_hands_back_what_was_sent() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Fixed."),
        offering(),
        Reply::final_text("Never asked for."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-offer-move");
    let session = "native-offer-move";
    configure(&rig, &gateway, session, &cwd);
    first_turn(&rig, session, &cwd).await;
    let notes = std::path::Path::new(&cwd).join("notes.txt");
    std::fs::write(&notes, "Rome, three days").unwrap();
    let attachment =
        json!({"type":"file","fileName":"notes.txt","absolutePath":notes.to_string_lossy()});
    let mut next = turn(session, &cwd, "Plan me a trip to Rome");
    next.attachments = vec![attachment.clone()];
    let task = start(&rig, next);

    let card = wait_named_permission(&rig, "offer_new_chat").await;
    assert_eq!(card["event"]["preview"]["title"], "Plan a trip");
    assert_eq!(
        card["event"]["preview"]["content"],
        "Plan me a trip to Rome"
    );
    assert_eq!(card["event"]["preview"]["attachments"], 1);
    assert!(rig.services.native.active(session));
    // A plain approval does not move it: only the card's own answer hands the message back.
    assert!(answer(&rig.services.native, &card, true).is_err());
    let moved = choose(&rig, &card, true).unwrap().unwrap().unwrap();
    assert_eq!(moved["content"], "Plan me a trip to Rome");
    assert_eq!(moved["attachments"], json!([attachment]));
    tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let result = offer_result(&rig, &cwd, session);
    assert_eq!(result["isError"], false);
    assert_eq!(result["content"]["choice"], "new_chat");
    // The turn asked nothing more of the model.
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(!rig.services.native.active(session));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let ended = records
        .iter()
        .rev()
        .find(|record| record["event"]["type"] == "turn_ended")
        .unwrap();
    assert_eq!(ended["event"]["status"], "completed");
    assert!(choose(&rig, &card, true).is_none(), "the offer is closed");
}

#[tokio::test]
async fn keeping_the_message_here_lets_the_model_carry_on() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Fixed."),
        offering(),
        Reply::final_text("Here is the plan."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-offer-stay");
    let session = "native-offer-stay";
    configure(&rig, &gateway, session, &cwd);
    first_turn(&rig, session, &cwd).await;
    let task = start(&rig, turn(session, &cwd, "Plan me a trip to Rome"));
    let card = wait_named_permission(&rig, "offer_new_chat").await;
    assert_eq!(choose(&rig, &card, false).unwrap().unwrap(), None);
    tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let result = offer_result(&rig, &cwd, session);
    assert_eq!(result["isError"], false);
    assert_eq!(result["content"]["choice"], "here");
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 3);
    assert!(requests[2]
        .to_string()
        .contains("keep this message in this chat"));
}

#[tokio::test]
async fn another_jira_issue_carries_the_hint_and_may_be_read_before_the_offer() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Fixed."),
        Reply::tools(vec![("look", "list_files", json!({"path":"."}))]),
        offering(),
        Reply::final_text("Here is what it asks."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-offer-jira");
    let session = "native-offer-jira";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(
            turn(session, &cwd, "ACMEJ-1311 numaralı issue'yu çöz"),
            "offer-first",
        )
        .await
        .unwrap();
    let task = start(
        &rig,
        turn(session, &cwd, "ACMEW-6141 numaralı issuya bakar mısın"),
    );
    let card = wait_named_permission(&rig, "offer_new_chat").await;
    assert_eq!(choose(&rig, &card, false).unwrap().unwrap(), None);
    tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    assert_eq!(
        offer_result(&rig, &cwd, session)["content"]["choice"],
        "here"
    );
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 4);
    let hints = |request: &Value| {
        request["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|message| message.to_string().contains("A note from the app"))
            .count()
    };
    assert_eq!(hints(&requests[0]), 0, "the first issue gets no note");
    for request in &requests[1..] {
        assert_eq!(
            hints(request),
            1,
            "every request of the turn carries it once"
        );
    }
    // Right after the user's message, at the same place in every request.
    let messages = requests[1]["messages"].as_array().unwrap();
    let at = messages
        .iter()
        .position(|message| message.to_string().contains("A note from the app"))
        .unwrap();
    assert!(messages[at - 1]
        .to_string()
        .contains("ACMEW-6141 numaralı"));
    assert_eq!(
        requests[3]["messages"][at], messages[at],
        "the note does not move as the turn goes on"
    );
}

#[tokio::test]
async fn a_chats_first_message_and_an_offer_beside_other_calls_are_refused() {
    let gateway = Gateway::new(vec![
        offering(),
        Reply::final_text("Fixed."),
        Reply::tools(vec![
            ("offer", "offer_new_chat", json!({"title":"Plan a trip"})),
            ("look", "list_files", json!({"path":"."})),
        ]),
        Reply::final_text("Here is the plan."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-offer-refused");
    let session = "native-offer-refused";
    configure(&rig, &gateway, session, &cwd);
    first_turn(&rig, session, &cwd).await;
    let first = offer_result(&rig, &cwd, session);
    assert_eq!(first["isError"], true);
    assert!(first["content"]["error"]
        .as_str()
        .unwrap()
        .contains("first request"));

    rig.services
        .native
        .execute(turn(session, &cwd, "Plan me a trip"), "offer-second")
        .await
        .unwrap();
    let beside = offer_result(&rig, &cwd, session);
    assert!(beside["content"]["error"]
        .as_str()
        .unwrap()
        .contains("only call"));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(
        !records.iter().any(|record| {
            record["event"]["type"] == "permission_requested"
                && record["event"]["name"] == "offer_new_chat"
        }),
        "no card for a refused call"
    );
    // The other call of that reply still ran.
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "tool_result" && record["event"]["name"] == "list_files"
    }));
}

#[tokio::test]
async fn the_tool_is_always_offered_and_a_child_never_has_it() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Fixed."),
        Reply::final_text("Again."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-offer-setting");
    let session = "native-offer-setting";
    configure(&rig, &gateway, session, &cwd);
    first_turn(&rig, session, &cwd).await;
    // The switch it once had is no longer read.
    std::fs::write(
        rig.paths.data_dir().join("settings.js"),
        "export default { offerNewChat: false };",
    )
    .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "Plan me a trip"), "offer-second")
        .await
        .unwrap();
    // Identical toolsets share a journal snapshot; check what each request offered.
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert!(request["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["function"]["name"] == "offer_new_chat"));
    }

    use crate::native::mcp::{ToolsetScope, ToolsetSnapshot};
    let has = |delegated| {
        ToolsetSnapshot::builtins(ToolsetScope {
            plan: false,
            web_search: false,
            code_search: false,
            delegated,
            command_sandbox: true,
        })
        .definitions
        .iter()
        .any(|tool| tool["function"]["name"] == "offer_new_chat")
    };
    assert!(has(false));
    assert!(!has(true));
}
