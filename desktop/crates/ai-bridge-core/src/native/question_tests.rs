//! `ask_user` over the loopback gateway: the card's wait, its answers, and a goal with nobody there.
use super::*;

fn asking() -> Value {
    json!({"questions":[{"question":"Which database?","header":"Database","options":[{"label":"Postgres"},{"label":"SQLite","description":"No server"}]}]})
}

fn ask_gateway_replies() -> Vec<Reply> {
    vec![
        Reply::tools(vec![("ask", "ask_user", asking())]),
        Reply::final_text("Done"),
    ]
}

fn last_result(rig: &TestRig, cwd: &str, session: &str) -> Value {
    rig.services
        .native
        .store
        .read(cwd, session)
        .unwrap()
        .into_iter()
        .rev()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["name"] == "ask_user"
        })
        .map(|record| record["event"].clone())
        .expect("a result for ask_user")
}

async fn start(rig: &TestRig, session: &str, cwd: &str, goal: bool) -> tokio::task::JoinHandle<()> {
    let runtime = rig.services.native.clone();
    let mut turn = turn(session, cwd, "Set up the database");
    if goal {
        turn.goal = Some("The database works".into());
    }
    tokio::spawn(async move {
        let _ = runtime.execute(turn, "question-turn").await;
    })
}

fn answer_with(rig: &TestRig, record: &Value, answers: Value) -> Result<(), String> {
    rig.services.native.answer_question(
        record["sessionId"].as_str().unwrap(),
        record["runId"].as_str().unwrap(),
        record["event"]["requestId"].as_str().unwrap(),
        record["event"]["toolCallId"].as_str().unwrap(),
        answers.as_object().unwrap(),
    )
}

#[tokio::test]
async fn the_answers_come_back_as_the_tool_result_and_the_turn_goes_on() {
    let gateway = Gateway::new(ask_gateway_replies()).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-ask");
    let session = "native-ask";
    configure(&rig, &gateway, session, &cwd);
    let task = start(&rig, session, &cwd, false).await;
    let card = wait_named_permission(&rig, "ask_user").await;
    assert_eq!(
        card["event"]["preview"]["questions"][0]["options"][1]["description"],
        "No server"
    );
    assert_eq!(
        card["event"]["preview"]["questions"][0]["multiSelect"],
        false
    );
    // The wait does not end the turn.
    assert!(rig.services.native.active(session));
    // An approval is not an answer, and neither is a partial set.
    assert!(answer(&rig.services.native, &card, true).is_err());
    let wrong = answer_with(&rig, &card, json!({"Something else":"Postgres"})).unwrap_err();
    assert!(wrong.contains("answer"), "{wrong}");
    let empty = answer_with(&rig, &card, json!({"Which database?":"  "})).unwrap_err();
    assert!(empty.contains("answer"), "{empty}");
    answer_with(&rig, &card, json!({"Which database?":"My own: DuckDB"})).unwrap();
    task.await.unwrap();

    let result = last_result(&rig, &cwd, session);
    assert_eq!(result["isError"], false);
    assert_eq!(
        result["content"]["answers"]["Which database?"],
        "My own: DuckDB"
    );
    let requests = gateway.requests.lock().unwrap().clone();
    assert!(requests[1].to_string().contains("My own: DuckDB"));
}

#[tokio::test]
async fn cancelling_the_turn_ends_the_wait() {
    let gateway = Gateway::new(ask_gateway_replies()).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-ask-cancel");
    let session = "native-ask-cancel";
    configure(&rig, &gateway, session, &cwd);
    let task = start(&rig, session, &cwd, false).await;
    let card = wait_named_permission(&rig, "ask_user").await;
    assert!(rig.services.native.stop(session));
    tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert!(!rig.services.native.active(session));
    assert!(answer_with(&rig, &card, json!({"Which database?":"Postgres"})).is_err());
    let result = last_result(&rig, &cwd, session);
    assert_eq!(result["isError"], true);
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("cancelled"));
}

#[tokio::test]
async fn declining_tells_the_model_what_the_user_said() {
    let gateway = Gateway::new(ask_gateway_replies()).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-ask-decline");
    let session = "native-ask-decline";
    configure(&rig, &gateway, session, &cwd);
    let task = start(&rig, session, &cwd, false).await;
    let card = wait_named_permission(&rig, "ask_user").await;
    rig.services
        .native
        .answer_with_fields(
            session,
            PermissionAnswer {
                always: false,
                run: card["runId"].as_str().unwrap(),
                request: card["event"]["requestId"].as_str().unwrap(),
                call: card["event"]["toolCallId"].as_str().unwrap(),
                approved: false,
                session: false,
                network: false,
                rule: None,
                reason: Some("Pick for me".into()),
                secret: None,
            },
        )
        .unwrap();
    task.await.unwrap();
    let result = last_result(&rig, &cwd, session);
    assert_eq!(result["isError"], true);
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("Pick for me"));
}

#[tokio::test]
async fn a_goal_with_no_window_never_waits_and_is_told_to_decide() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("ask", "ask_user", asking())]),
        Reply::final_text("I assumed SQLite."),
        Reply::final_text(r#"{"status":"met","reason":"Done"}"#),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-ask-goal");
    let session = "native-ask-goal";
    configure(&rig, &gateway, session, &cwd);
    rig.services.sessions.unsubscribe("native-window");
    let task = start(&rig, session, &cwd, true).await;
    tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    let result = last_result(&rig, &cwd, session);
    assert_eq!(result["isError"], true);
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("Decide by yourself"));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(
        !records
            .iter()
            .any(|record| record["event"]["type"] == "permission_requested"),
        "no card for an empty room"
    );
    let declined: Vec<_> = records
        .iter()
        .filter(|record| record["event"]["type"] == "unattended_decline")
        .collect();
    assert_eq!(declined.len(), 1, "the audit line for the user's return");
    assert_eq!(declined[0]["event"]["name"], "ask_user");
    assert!(declined[0]["event"]["target"]
        .as_str()
        .is_some_and(|t| !t.is_empty()));
}

#[tokio::test]
async fn a_goal_with_a_window_shows_the_card_until_the_window_stays_gone() {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("ask", "ask_user", asking())]),
        Reply::final_text("I assumed SQLite."),
        Reply::final_text(r#"{"status":"met","reason":"Done"}"#),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-ask-goal-window");
    let session = "native-ask-goal-window";
    configure(&rig, &gateway, session, &cwd);
    let task = start(&rig, session, &cwd, true).await;
    wait_named_permission(&rig, "ask_user").await;
    assert!(rig.services.native.active(session));
    rig.services.sessions.unsubscribe("native-window");
    tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    let result = last_result(&rig, &cwd, session);
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("Decide by yourself"));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "unattended_decline"));
}

#[tokio::test]
async fn a_delegated_child_and_plan_mode_see_the_right_tools() {
    use crate::native::mcp::{ToolsetScope, ToolsetSnapshot};
    let has = |scope| {
        ToolsetSnapshot::builtins(scope)
            .definitions
            .iter()
            .any(|tool| tool["function"]["name"] == "ask_user")
    };
    assert!(has(ToolsetScope {
        plan: false,
        web_search: false,
        code_search: false,
        delegated: false,
        command_sandbox: true
    }));
    assert!(has(ToolsetScope {
        plan: true,
        web_search: false,
        code_search: false,
        delegated: false,
        command_sandbox: true
    }));
    assert!(!has(ToolsetScope {
        plan: false,
        web_search: false,
        code_search: false,
        delegated: true,
        command_sandbox: true
    }));
}
