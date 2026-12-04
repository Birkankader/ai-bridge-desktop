//! A goal driving real turns over the loopback gateway, and the develop-then-apply workflow of the
//! bundled skill: a child that edits, an answer that covers the rest of its task, and the parent
//! bringing the result into the project.
use super::*;

const NOT_MET: &str = r#"{"status":"not_met","reason":"The tests are missing"}"#;
const MET: &str = r#"{"status":"met","reason":"The tests pass"}"#;
const BLOCKED: &str = r#"{"status":"blocked","reason":"Needs a key from the user"}"#;

fn goal_turn(session: &str, cwd: &str, objective: &str) -> Turn {
    let mut turn = turn(session, cwd, objective);
    turn.goal = Some(objective.to_owned());
    turn
}

async fn wait_goal(rig: &TestRig, status: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(found) = events(rig).into_iter().find(|record| {
                record["event"]["type"] == "goal_updated" && record["event"]["status"] == status
            }) {
                return found["event"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No goal {status}: {:?}", events(rig)))
}

async fn wait_idle(rig: &TestRig, session: &str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while rig.services.native.active(session) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_goal_keeps_starting_turns_until_its_check_says_met() {
    let gateway = Gateway::new(vec![
        Reply::final_text("First pass"),
        Reply::final_text(NOT_MET),
        Reply::final_text("Second pass"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-met");
    let session = "native-goal-met";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(
            goal_turn(session, &cwd, "All tests pass"),
            "goal-first-turn",
        )
        .await
        .unwrap();
    let achieved = wait_goal(&rig, "achieved").await;
    assert_eq!(achieved["reason"], "The tests pass");
    wait_idle(&rig, session).await;

    let starts = events(&rig)
        .into_iter()
        .filter(|record| record["event"]["type"] == "turn_started")
        .collect::<Vec<_>>();
    assert_eq!(starts.len(), 2);
    assert!(starts[0]["event"]["origin"].is_null());
    assert_eq!(starts[1]["event"]["origin"], "goal");

    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 4);
    // The working turns know the goal; the check is a separate request with no tools.
    assert!(requests[0].to_string().contains("All tests pass"));
    assert!(requests[1].get("tools").is_none());
    assert!(requests[2].to_string().contains("The tests are missing"));

    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap());
    assert_eq!(goal.unwrap().status, "achieved");
}

/// The goal's chat as the crashed app left it: a run that started and never ended, and the goal active.
fn a_goal_the_last_run_left(rig: &TestRig, session: &str, cwd: &str, age_hours: i64) {
    a_goal_the_last_run_left_as(rig, session, cwd, age_hours, "active");
}

/// [`a_goal_the_last_run_left`] with the goal in `status` (`active` or `waiting`).
fn a_goal_the_last_run_left_as(
    rig: &TestRig,
    session: &str,
    cwd: &str,
    age_hours: i64,
    status: &str,
) {
    let store = &rig.services.native.store;
    let mut journal = store.open(cwd, session).unwrap();
    journal
        .append("old-run", json!({"type":"session_started"}), None)
        .unwrap();
    journal
        .append(
            "old-run",
            json!({"type":"turn_started","messageId":"u1","content":"All tests pass"}),
            None,
        )
        .unwrap();
    let set = super::super::goal::set_event("All tests pass");
    let goal_id = set["goalId"].clone();
    journal.append("old-run", set, None).unwrap();
    if status != "active" {
        journal
            .append(
                "old-run",
                json!({"type":"goal_updated","goalId":goal_id,"status":status,"turnsUsed":0,"reason":"The provider could not be reached"}),
                None,
            )
            .unwrap();
    }
    journal.mark_goal_working("bypass").unwrap();
    if age_hours > 0 {
        let path = journal.dir.join("journal.jsonl");
        let old =
            crate::time::iso_from_millis(crate::time::now_millis() - age_hours * 60 * 60 * 1000);
        drop(journal);
        let text = std::fs::read_to_string(&path).unwrap();
        let aged = text
            .lines()
            .map(|line| {
                let mut record: Value = serde_json::from_str(line).unwrap();
                record["timestamp"] = json!(old);
                record.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, aged + "\n").unwrap();
    }
}

#[tokio::test]
async fn the_goal_a_crash_left_goes_on_at_the_next_start_with_its_mode() {
    let gateway = Gateway::new(vec![Reply::final_text("Went on"), Reply::final_text(MET)]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-resume");
    let session = "native-goal-resume";
    configure(&rig, &gateway, session, &cwd);
    a_goal_the_last_run_left(&rig, session, &cwd, 0);

    rig.services.resume_goals().await;
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .any(|record| { record["runId"] == "old-run" && record["event"]["type"] == "turn_ended" }));
    let requests = gateway.requests.lock().unwrap().clone();
    assert!(requests[0].to_string().contains("Current mode: bypass"));
    assert!(rig.services.native.goals_to_resume().is_empty());
}

#[tokio::test]
async fn a_goal_left_for_more_than_a_day_waits_for_the_user() {
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-old");
    let session = "native-goal-old";
    configure(&rig, &gateway, session, &cwd);
    a_goal_the_last_run_left(&rig, session, &cwd, 30);

    rig.services.resume_goals().await;

    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap());
    assert_eq!(goal.unwrap().status, "paused");
    assert!(gateway.requests.lock().unwrap().is_empty());
    assert!(rig.services.native.goals_to_resume().is_empty());
}

#[tokio::test]
async fn a_goal_waiting_for_its_provider_for_more_than_a_day_is_paused_too() {
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-old-waiting");
    let session = "native-goal-old-waiting";
    configure(&rig, &gateway, session, &cwd);
    a_goal_the_last_run_left_as(&rig, session, &cwd, 30, "waiting");
    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap());
    assert_eq!(goal.unwrap().status, "waiting");

    rig.services.resume_goals().await;

    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap())
        .unwrap();
    assert_eq!(goal.status, "paused");
    assert!(goal.reason.unwrap().contains("more than a day"));
    assert!(gateway.requests.lock().unwrap().is_empty());
    assert!(rig.services.native.goals_to_resume().is_empty());
}

#[tokio::test]
async fn a_goal_whose_saved_mode_cannot_be_read_waits_for_the_user() {
    let gateway = Gateway::new(vec![]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-no-mode");
    let session = "native-goal-no-mode";
    configure(&rig, &gateway, session, &cwd);
    a_goal_the_last_run_left(&rig, session, &cwd, 0);
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    std::fs::write(dir.join("goal-working.json"), "{\"mo").unwrap();

    rig.services.resume_goals().await;

    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap());
    assert_eq!(goal.unwrap().status, "paused");
    assert!(gateway.requests.lock().unwrap().is_empty());
}

/// `bypass` -> `plan` while a goal's turn runs, and the disk refuses the file that names the mode: the
/// goal pauses and says why, so a start after a crash cannot go on in `bypass`, even when the old
/// marker could not be removed either.
#[tokio::test]
async fn a_mode_change_that_cannot_be_saved_stops_the_goal_going_on_in_the_old_mode() {
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    let gateway = Gateway::new(vec![Reply {
        body: format!("data: {partial}\n\n"),
        hold: true,
        status: 200,
        content_type: "text/event-stream",
    }])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-mode-unsaved");
    let session = "native-goal-mode-unsaved";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let mut request = goal_turn(session, &cwd, "All tests pass");
    request.mode = Some("bypass".into());
    let running = tokio::spawn(async move { native.execute(request, "goal-mode").await });
    wait_event(&rig, "text_delta").await;
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    let marker = dir.join("goal-working.json");
    assert!(std::fs::read_to_string(&marker).unwrap().contains("bypass"));
    std::fs::write(dir.join(".fail-goal-working"), "").unwrap();

    assert!(rig.services.native.set_mode(session, "plan"));

    let paused = wait_goal(&rig, "paused").await;
    assert!(
        paused["reason"]
            .as_str()
            .unwrap()
            .contains("permission mode could not be saved"),
        "{paused}"
    );
    // The worst case: the marker of the old mode is still there. The app goes away as in a crash.
    std::fs::write(&marker, r#"{"mode":"bypass"}"#).unwrap();
    rig.services.native.stop_all();
    let _ = tokio::time::timeout(Duration::from_secs(10), running)
        .await
        .unwrap();

    let restarted = reload(&rig);
    for (cwd, session, mode) in restarted.goals_to_resume() {
        restarted.resume_goal(&cwd, &session, vec![cwd.clone().into()], mode);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!restarted.active(session));
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap());
    assert_eq!(goal.unwrap().status, "paused");
}

#[tokio::test]
async fn a_goal_set_after_a_restart_of_the_core_is_checked_and_goes_on() {
    let gateway = Gateway::new(vec![
        Reply::final_text("First pass"),
        Reply::final_text(NOT_MET),
        Reply::final_text("Second pass"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-after-restart");
    let session = "native-goal-after-restart";
    configure(&rig, &gateway, session, &cwd);
    rig.services.restart_core().await;

    rig.services
        .native
        .clone()
        .execute(
            goal_turn(session, &cwd, "All tests pass"),
            "goal-after-restart",
        )
        .await
        .unwrap();
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;
    let starts = events(&rig)
        .into_iter()
        .filter(|record| record["event"]["type"] == "turn_started")
        .count();
    assert_eq!(starts, 2);
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn a_goal_working_when_the_core_restarts_goes_on_after_it() {
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    let gateway = Gateway::new(vec![
        Reply {
            body: format!("data: {partial}\n\n"),
            hold: true,
            status: 200,
            content_type: "text/event-stream",
        },
        Reply::final_text("Went on"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-during-restart");
    let session = "native-goal-during-restart";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = goal_turn(session, &cwd, "All tests pass");
    let running = tokio::spawn(async move { native.execute(request, "goal-during-restart").await });
    wait_event(&rig, "text_delta").await;

    rig.services.restart_core().await;
    let _ = tokio::time::timeout(Duration::from_secs(10), running)
        .await
        .unwrap();

    // The restart is not the user pressing Stop: the goal went on, and nothing paused it.
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;
    assert!(!events(&rig).iter().any(|record| {
        record["event"]["type"] == "goal_updated" && record["event"]["status"] == "paused"
    }));
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn closing_the_app_does_not_read_as_the_user_stopping_the_goal() {
    let gateway = Gateway::new(vec![Reply::final_text("Cut off by the closing app")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-closing");
    let session = "native-goal-closing";
    configure(&rig, &gateway, session, &cwd);
    rig.services.native.stop_all();
    let _ = rig
        .services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "All tests pass"), "goal-closing")
        .await;
    let goal = super::super::goal::current(&rig.services.native.store.read(&cwd, session).unwrap());
    assert_eq!(goal.unwrap().status, "active");
    assert_eq!(rig.services.native.goals_to_resume().len(), 1);
}

#[tokio::test]
async fn the_machine_stays_awake_only_while_a_turn_runs() {
    use crate::testing::HostCall;
    let gateway = Gateway::new(vec![Reply::final_text("one")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-awake");
    let session = "native-awake";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(turn(session, &cwd, "hello"), "awake")
        .await
        .unwrap();
    let calls = rig
        .host
        .calls()
        .into_iter()
        .filter(|call| matches!(call, HostCall::SetKeepAwake(_)))
        .collect::<Vec<_>>();
    assert_eq!(
        calls,
        [
            HostCall::SetKeepAwake(crate::host::Awake::Computer),
            HostCall::SetKeepAwake(crate::host::Awake::Off)
        ]
    );
}

#[tokio::test]
async fn a_blocked_goal_pauses_with_the_reason_and_starts_nothing() {
    let gateway = Gateway::new(vec![
        Reply::final_text("I could not go on"),
        Reply::final_text(BLOCKED),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-blocked");
    let session = "native-goal-blocked";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Deploy it"), "goal-blocked-turn")
        .await
        .unwrap();
    let paused = wait_goal(&rig, "paused").await;
    assert_eq!(paused["reason"], "Needs a key from the user");
    wait_idle(&rig, session).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_check_that_cannot_be_read_is_asked_again_before_a_turn_is_spent() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Done, I think"),
        Reply::final_text("Sure, looks good to me."),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-unreadable");
    let session = "native-goal-unreadable";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-unreadable-turn")
        .await
        .unwrap();
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn a_check_that_stays_unreadable_counts_as_not_met_and_the_work_goes_on() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Done, I think"),
        Reply::final_text("Sure, looks good to me."),
        Reply::final_text("Really, it is all fine."),
        Reply::final_text("Second pass"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-still-unreadable");
    let session = "native-goal-still-unreadable";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-still-unreadable")
        .await
        .unwrap();
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;
    assert!(!events(&rig).iter().any(|record| {
        record["event"]["type"] == "goal_updated" && record["event"]["status"] == "paused"
    }));
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 5);
    let next = requests[3].to_string();
    assert!(!next.contains("not met yet"));
    assert!(next.contains("Keep working toward the goal: Ship it"));
}

#[tokio::test]
async fn a_goal_has_no_limit_on_its_turns() {
    const ROUNDS: u64 = 25;
    let mut replies = vec![];
    for _ in 0..ROUNDS {
        replies.push(Reply::final_text("Not there yet"));
        replies.push(Reply::final_text(NOT_MET));
    }
    replies.push(Reply::final_text("There"));
    replies.push(Reply::final_text(MET));
    let gateway = Gateway::new(replies).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-long");
    let session = "native-goal-long";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "All tests pass"), "goal-long-turn")
        .await
        .unwrap();
    let achieved = wait_goal(&rig, "achieved").await;
    assert_eq!(achieved["turnsUsed"], ROUNDS);
    assert!(achieved.get("maxTurns").is_none());
    wait_idle(&rig, session).await;
}

#[tokio::test]
async fn resuming_a_goal_that_ran_out_of_turns_in_an_older_release_goes_on() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Halfway"),
        Reply::final_text(BLOCKED),
        Reply::final_text("The rest"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-old-exhausted");
    let session = "native-goal-old-exhausted";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Finish it"), "goal-old-exhausted")
        .await
        .unwrap();
    let paused = wait_goal(&rig, "paused").await;
    wait_idle(&rig, session).await;
    let journal = Mutex::new(rig.services.native.store.open(&cwd, session).unwrap());
    rig.services
        .native
        .emit(
            &journal,
            "older-release",
            json!({"type":"goal_updated","goalId":paused["goalId"],"status":"exhausted","turnsUsed":20,"maxTurns":20,"reason":"Out of turns"}),
            None,
        )
        .unwrap();
    drop(journal);
    let roots = vec![std::path::PathBuf::from(&cwd)];
    rig.services
        .native
        .clone()
        .update_goal(&cwd, session, "active", &roots)
        .unwrap();
    let achieved = wait_goal(&rig, "achieved").await;
    assert_eq!(achieved["turnsUsed"], 20);
    wait_idle(&rig, session).await;
}

/// Answers at once, instead of after the request's own retries.
fn outage_reply() -> Reply {
    Reply::error(503, "Overloaded, retry after 120 seconds")
}

#[tokio::test]
async fn a_goal_waits_out_a_provider_that_cannot_be_reached_and_goes_on_by_itself() {
    let gateway = Gateway::new(vec![
        outage_reply(),
        outage_reply(),
        Reply::final_text("Back at it"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-outage");
    let session = "native-goal-outage";
    configure(&rig, &gateway, session, &cwd);
    let failed = rig
        .services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-outage-turn")
        .await;
    assert!(failed.unwrap_err().starts_with("Provider asked to retry"));
    let waiting = wait_goal(&rig, "waiting").await;
    assert!(waiting["reason"]
        .as_str()
        .unwrap()
        .contains("retry after 120"));
    let achieved = wait_goal(&rig, "achieved").await;
    // Tries during an outage are not turns of work.
    assert_eq!(achieved["turnsUsed"], 0);
    wait_idle(&rig, session).await;
    assert!(!events(&rig).iter().any(|record| {
        record["event"]["type"] == "goal_updated" && record["event"]["status"] == "paused"
    }));
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn a_goal_also_waits_out_an_outage_during_its_check() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Did the work"),
        outage_reply(),
        Reply::final_text("Still done"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-check-outage");
    let session = "native-goal-check-outage";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-check-outage")
        .await
        .unwrap();
    wait_goal(&rig, "waiting").await;
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn a_provider_that_refuses_the_request_pauses_the_goal_and_is_not_asked_again() {
    let gateway = Gateway::new(vec![Reply::error(401, "Invalid API key")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-refused");
    let session = "native-goal-refused";
    configure(&rig, &gateway, session, &cwd);
    let failed = rig
        .services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-refused-turn")
        .await;
    assert!(failed.is_err());
    let paused = wait_goal(&rig, "paused").await;
    assert_eq!(
        paused["reason"],
        "Provider returned HTTP 401. Invalid API key"
    );
    wait_idle(&rig, session).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_end_of_a_wait_leaves_a_goal_that_is_no_longer_waiting_alone() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Halfway"),
        Reply::final_text(BLOCKED),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-wait-over");
    let session = "native-goal-wait-over";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    native
        .clone()
        .execute(goal_turn(session, &cwd, "Finish it"), "goal-wait-over")
        .await
        .unwrap();
    wait_goal(&rig, "paused").await;
    wait_idle(&rig, session).await;
    let roots = vec![std::path::PathBuf::from(&cwd)];
    native.retry_after_outage(&cwd, session, roots.clone(), None);
    native.retry_after_outage(&cwd, "a-chat-that-was-deleted", roots, None);
    wait_idle(&rig, session).await;
    let goal = super::super::goal::current(&native.store.read(&cwd, session).unwrap()).unwrap();
    assert_eq!(goal.status, "paused");
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert!(!native.store.exists(&cwd, "a-chat-that-was-deleted"));
}

fn turn_started_ids(rig: &TestRig, cwd: &str, session: &str) -> Vec<String> {
    rig.services
        .native
        .store
        .read(cwd, session)
        .unwrap()
        .iter()
        .filter(|record| record["event"]["type"] == "turn_started")
        .map(|record| record["event"]["messageId"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_branch_takes_an_active_goal_along_paused_and_resuming_it_works_there() {
    let gateway = Gateway::new(vec![
        Reply::final_text("First pass"),
        Reply::final_text(NOT_MET),
        Reply::final_text("Second pass"),
        Reply::final_text(MET),
        Reply::final_text("The branch's pass"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-branch");
    let session = "native-goal-branch";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-branch-turn")
        .await
        .unwrap();
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;

    let roots = vec![std::path::PathBuf::from(&cwd)];
    let cut = turn_started_ids(&rig, &cwd, session).pop().unwrap();
    let branch = rig
        .services
        .native
        .fork_session(&cwd, session, &cut, &roots)
        .unwrap();
    let store = &rig.services.native.store;
    let goal = super::super::goal::current(&store.read(&cwd, &branch).unwrap()).unwrap();
    assert_eq!(goal.objective, "Ship it");
    assert_eq!(goal.status, "paused");
    assert_eq!(goal.turns_used, 1);
    assert!(goal.reason.unwrap().contains("branched off"));
    // Making the branch started nothing, and the chat it came from is as it was.
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
    let source = super::super::goal::current(&store.read(&cwd, session).unwrap()).unwrap();
    assert_eq!(source.status, "achieved");

    rig.services
        .native
        .clone()
        .update_goal(&cwd, &branch, "active", &roots)
        .unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let records = store.read(&cwd, &branch).unwrap();
            if super::super::goal::current(&records).is_some_and(|goal| goal.status == "achieved") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("The branch's goal was not achieved");
    wait_idle(&rig, &branch).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 6);
}

#[tokio::test]
async fn a_branch_cut_before_the_goal_was_set_has_no_goal() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Plain answer"),
        Reply::final_text("Goal work"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-branch-before");
    let session = "native-goal-branch-before";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    native
        .clone()
        .execute(turn(session, &cwd, "Hello"), "goal-branch-before-1")
        .await
        .unwrap();
    native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-branch-before-2")
        .await
        .unwrap();
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;

    let roots = vec![std::path::PathBuf::from(&cwd)];
    let cut = turn_started_ids(&rig, &cwd, session).pop().unwrap();
    let branch = native.fork_session(&cwd, session, &cut, &roots).unwrap();
    let records = native.store.read(&cwd, &branch).unwrap();
    assert!(super::super::goal::current(&records).is_none());
}

#[tokio::test]
async fn pausing_and_clearing_a_goal_between_turns_is_saved_and_clearing_ends_it() {
    let gateway = Gateway::new(vec![
        Reply::final_text("Halfway"),
        Reply::final_text(BLOCKED),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-update");
    let session = "native-goal-update";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Finish it"), "goal-update-turn")
        .await
        .unwrap();
    wait_goal(&rig, "paused").await;
    wait_idle(&rig, session).await;

    let roots = vec![std::path::PathBuf::from(&cwd)];
    let cleared = rig
        .services
        .native
        .clone()
        .update_goal(&cwd, session, "cleared", &roots)
        .unwrap();
    assert_eq!(cleared["goal"]["status"], "cleared");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(super::super::goal::current(&records).is_none());
    // Nothing to resume now, and nothing is started.
    assert!(rig
        .services
        .native
        .clone()
        .update_goal(&cwd, session, "active", &roots)
        .is_err());
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

/// A root turn scripted by how many tool results it has seen; a child that writes twice.
async fn workflow_gateway() -> Gateway {
    workflow_gateway_launching(
        json!({"title":"Develop","prompt":"Build it","max_requests":64,"max_tool_calls":256}),
    )
    .await
}

async fn workflow_gateway_launching(launch: Value) -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(vec![]));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            let launch = launch.clone();
            tokio::spawn(async move {
                let (_, body) = request(&mut socket).await;
                seen.lock().unwrap().push(body.clone());
                let messages = body["messages"].as_array().unwrap();
                let results = messages
                    .iter()
                    .filter(|message| message["role"] == "tool")
                    .collect::<Vec<_>>();
                let child = messages
                    .iter()
                    .find(|message| message["role"] == "user")
                    .and_then(|message| message["content"].as_str())
                    .is_some_and(|seed| seed.contains("independent child coding task"));
                let reply = if child {
                    match results.len() {
                        0 => Reply::tools(vec![(
                            "first-write",
                            "write_file",
                            json!({"path":"feature.txt","content":"the feature"}),
                        )]),
                        1 => Reply::tools(vec![(
                            "second-write",
                            "write_file",
                            json!({"path":"second.txt","content":"more of it"}),
                        )]),
                        _ => Reply::final_text("DEVELOPED"),
                    }
                } else {
                    let task = results.first().map(|result| {
                        serde_json::from_str::<Value>(result["content"].as_str().unwrap()).unwrap()
                            ["taskId"]
                            .clone()
                    });
                    match results.len() {
                        0 => Reply::tools(vec![("launch", "delegate_task", launch)]),
                        1 => Reply::tools(vec![(
                            "wait",
                            "wait_for_tasks",
                            json!({"task_ids":[task]}),
                        )]),
                        2 => Reply::tools(vec![(
                            "apply",
                            "apply_task_result",
                            json!({"task_id":task}),
                        )]),
                        _ => Reply::final_text("WORKFLOW_DONE"),
                    }
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            reply.body.len(),
                            reply.body
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            });
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

async fn wait_task_permission(rig: &TestRig) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = events(rig).into_iter().find(|record| {
                record["event"]["type"] == "delegation_task_updated"
                    && record["event"]["task"]["status"] == "waiting_permission"
            }) {
                return found["event"]["task"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No child permission: {:?}", events(rig)))
}

#[tokio::test]
async fn a_child_allowed_for_its_task_is_applied_to_the_project_after_the_parents_approval() {
    let gateway = workflow_gateway().await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-apply-flow");
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start(&rig, session, &cwd).await;

    let task = wait_task_permission(&rig).await;
    let pending = &task["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            &cwd,
            session,
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
            task["childSessionId"].as_str().unwrap(),
            task["childRunId"].as_str().unwrap(),
            pending["requestId"].as_str().unwrap(),
            pending["toolCallId"].as_str().unwrap(),
            true,
            false,
            true,
            None,
        )
        .unwrap();

    // The second write of the child asks nothing; the next card is the parent's apply.
    let card = wait_event(&rig, "permission_requested").await;
    assert_eq!(card["sessionId"], session);
    assert_eq!(card["event"]["preview"]["tool"], "apply_task_result");
    let files = card["event"]["preview"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["afterText"], "the feature");
    assert!(!std::path::Path::new(&cwd).join("feature.txt").exists());
    answer(&rig.services.native, &card, true).unwrap();

    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("feature.txt")).unwrap(),
        "the feature"
    );
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("second.txt")).unwrap(),
        "more of it"
    );

    // The rail's rows and the child chat's way back to its parent.
    let rows = rig.services.native.child_sessions(&cwd, session).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["title"], "Develop");
    assert_eq!(rows[0]["status"], "completed");
    let child = rows[0]["id"].as_str().unwrap();
    let parent = rig
        .services
        .native
        .session_parent(&cwd, child)
        .unwrap()
        .unwrap();
    assert_eq!(parent["rootSessionId"], session);
    assert_eq!(parent["title"], "Develop");
    assert!(rig
        .services
        .native
        .session_parent(&cwd, session)
        .unwrap()
        .is_none());
    assert!(rig
        .services
        .native
        .child_sessions(&cwd, child)
        .unwrap()
        .is_empty());
    let listed = rig.services.native.store.list(&cwd).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["childCount"], 1);
}

/// One child in a chat over two folders, allowed for its task, then the parent's apply. Returns the
/// chat's own folder and the linked one once the turn has finished.
async fn develop_in_two_folders(
    rig: &TestRig,
    launch: impl FnOnce(&str) -> Value,
) -> (String, String) {
    let cwd = rig.project_dir("native-several-own");
    let linked = rig.project_dir("native-several-linked");
    let gateway = workflow_gateway_launching(launch(&linked)).await;
    let session = "root";
    configure(rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start_in_roots(
        rig,
        session,
        &cwd,
        vec![cwd.clone().into(), linked.clone().into()],
    )
    .await;

    let task = wait_task_permission(rig).await;
    let pending = &task["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            &cwd,
            session,
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
            task["childSessionId"].as_str().unwrap(),
            task["childRunId"].as_str().unwrap(),
            pending["requestId"].as_str().unwrap(),
            pending["toolCallId"].as_str().unwrap(),
            true,
            false,
            true,
            None,
        )
        .unwrap();
    let card = wait_event(rig, "permission_requested").await;
    assert_eq!(card["event"]["preview"]["tool"], "apply_task_result");
    answer(&rig.services.native, &card, true).unwrap();
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    (cwd, linked)
}

#[tokio::test]
async fn a_child_in_a_chat_over_several_folders_works_in_the_chats_own_folder() {
    let rig = TestRig::new();
    let (cwd, linked) = develop_in_two_folders(
        &rig,
        |_| json!({"title":"Develop","prompt":"Build it","max_requests":64,"max_tool_calls":256}),
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&cwd).join("feature.txt")).unwrap(),
        "the feature"
    );
    assert!(!std::path::Path::new(&linked).join("feature.txt").exists());
}

#[tokio::test]
async fn a_child_named_onto_a_linked_folder_copies_it_and_applies_back_to_it() {
    let rig = TestRig::new();
    let (cwd, linked) = develop_in_two_folders(&rig, |linked| {
        json!({"title":"Develop","prompt":"Build it","root":linked,"max_requests":64,"max_tool_calls":256})
    })
    .await;
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&linked).join("feature.txt")).unwrap(),
        "the feature"
    );
    assert!(!std::path::Path::new(&cwd).join("feature.txt").exists());
    let rows = rig.services.native.child_sessions(&cwd, "root").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["status"], "completed");
}

#[tokio::test]
async fn a_root_that_is_not_one_of_the_chats_folders_starts_no_child() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-several-refused");
    let linked = rig.project_dir("native-several-refused-linked");
    let outside = rig.project_dir("native-several-refused-outside");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Develop","prompt":"Build it","root":outside}),
        )]),
        Reply::final_text("NO_CHILD"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    let running = super::delegation_tests::start_in_roots(
        &rig,
        "root",
        &cwd,
        vec![cwd.clone().into(), linked.into()],
    )
    .await;
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let records = rig.services.native.store.read(&cwd, "root").unwrap();
    let refused = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(refused["event"]["isError"], true);
    assert!(refused["event"]["content"]
        .to_string()
        .contains("workspace roots"));
    assert!(!records.iter().any(|record| record["event"]["type"]
        .as_str()
        .is_some_and(|name| name.starts_with("delegation_"))));
}

#[tokio::test]
async fn a_childs_source_is_the_named_root_the_earlier_tasks_or_the_chats_own() {
    use crate::native::delegation::source_root;
    use std::path::{Path, PathBuf};
    let rig = TestRig::new();
    let own = rig.project_dir("native-source-own");
    let linked = rig.project_dir("native-source-linked");
    let outside = rig.project_dir("native-source-outside");
    let roots: Vec<PathBuf> = vec![own.clone().into(), linked.clone().into()];
    let linked_path = Path::new(&linked);
    let pick =
        |named: Option<&str>, earlier: Option<&Path>| source_root(&roots, &own, named, earlier);

    assert_eq!(pick(None, None).unwrap(), Path::new(&own));
    assert_eq!(pick(Some(&linked), None).unwrap(), linked_path);
    assert_eq!(pick(None, Some(linked_path)).unwrap(), linked_path);
    assert_eq!(pick(Some(&linked), Some(linked_path)).unwrap(), linked_path);
    assert!(pick(Some(&own), Some(linked_path))
        .unwrap_err()
        .contains("continue_from"));
    assert!(pick(Some(&outside), None)
        .unwrap_err()
        .contains("workspace roots"));
}

/// A child that runs out of requests after its first write, and a second child that continues it.
async fn continuation_gateway() -> Gateway {
    continuation_gateway_launching(json!({"title":"Develop","prompt":"Build it","max_requests":1}))
        .await
}

async fn continuation_gateway_launching(launch: Value) -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(vec![]));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            let launch = launch.clone();
            tokio::spawn(async move {
                let (_, body) = request(&mut socket).await;
                seen.lock().unwrap().push(body.clone());
                let messages = body["messages"].as_array().unwrap();
                let results = messages
                    .iter()
                    .filter(|message| message["role"] == "tool")
                    .collect::<Vec<_>>();
                let seed = messages
                    .iter()
                    .find(|message| message["role"] == "user")
                    .and_then(|message| message["content"].as_str())
                    .unwrap_or_default();
                let task = |index: usize| {
                    serde_json::from_str::<Value>(results[index]["content"].as_str().unwrap())
                        .unwrap()["taskId"]
                        .clone()
                };
                let reply = if seed.contains("continues task") {
                    match results.len() {
                        0 => Reply::tools(vec![(
                            "read-earlier",
                            "read_file",
                            json!({"path":"feature.txt"}),
                        )]),
                        1 => Reply::tools(vec![(
                            "second-write",
                            "write_file",
                            json!({"path":"second.txt","content":"the rest"}),
                        )]),
                        _ => Reply::final_text("FINISHED"),
                    }
                } else if seed.contains("independent child coding task") {
                    Reply::tools(vec![(
                        "first-write",
                        "write_file",
                        json!({"path":"feature.txt","content":"the feature"}),
                    )])
                } else {
                    match results.len() {
                        0 => Reply::tools(vec![("launch", "delegate_task", launch)]),
                        1 => Reply::tools(vec![(
                            "wait",
                            "wait_for_tasks",
                            json!({"task_ids":[task(0)]}),
                        )]),
                        2 => Reply::tools(vec![(
                            "go-on",
                            "delegate_task",
                            json!({"title":"Develop, continued","prompt":"Finish it","continue_from":task(0)}),
                        )]),
                        3 => Reply::tools(vec![(
                            "wait-again",
                            "wait_for_tasks",
                            json!({"task_ids":[task(2)]}),
                        )]),
                        4 => Reply::tools(vec![(
                            "apply",
                            "apply_task_result",
                            json!({"task_id":task(2)}),
                        )]),
                        _ => Reply::final_text("WORKFLOW_DONE"),
                    }
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            reply.body.len(),
                            reply.body
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            });
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

/// The next child waiting for an answer, other than the ones already answered.
async fn answer_next_child(rig: &TestRig, session: &str, cwd: &str, done: &[String]) -> String {
    let task = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = events(rig).into_iter().find(|record| {
                record["event"]["type"] == "delegation_task_updated"
                    && record["event"]["task"]["status"] == "waiting_permission"
                    && !done
                        .iter()
                        .any(|id| record["event"]["task"]["taskId"] == id.as_str())
            }) {
                return found["event"]["task"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No child permission: {:?}", events(rig)));
    let pending = &task["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            cwd,
            session,
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
            task["childSessionId"].as_str().unwrap(),
            task["childRunId"].as_str().unwrap(),
            pending["requestId"].as_str().unwrap(),
            pending["toolCallId"].as_str().unwrap(),
            true,
            false,
            false,
            None,
        )
        .unwrap();
    task["taskId"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_task_on_a_linked_folder_is_continued_on_that_folder() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-continue-own");
    let linked = rig.project_dir("native-continue-linked");
    let gateway = continuation_gateway_launching(
        json!({"title":"Develop","prompt":"Build it","root":linked,"max_requests":1}),
    )
    .await;
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start_in_roots(
        &rig,
        session,
        &cwd,
        vec![cwd.clone().into(), linked.clone().into()],
    )
    .await;

    let first = answer_next_child(&rig, session, &cwd, &[]).await;
    answer_next_child(&rig, session, &cwd, std::slice::from_ref(&first)).await;
    let card = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &card, true).unwrap();
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    for file in ["feature.txt", "second.txt"] {
        assert!(std::path::Path::new(&linked).join(file).exists());
        assert!(!std::path::Path::new(&cwd).join(file).exists());
    }
}

#[tokio::test]
async fn a_task_that_ran_out_of_budget_is_continued_with_its_saved_changes() {
    let gateway = continuation_gateway().await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-continue-flow");
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start(&rig, session, &cwd).await;

    let first = answer_next_child(&rig, session, &cwd, &[]).await;
    let second = answer_next_child(&rig, session, &cwd, std::slice::from_ref(&first)).await;

    // The earlier work was already in the second child's folder, and its report in its brief.
    let requests = gateway.requests.lock().unwrap().clone();
    assert!(requests.iter().any(|body| {
        body["messages"].as_array().unwrap().iter().any(|message| {
            message["role"] == "tool"
                && message["content"]
                    .as_str()
                    .is_some_and(|text| text.contains("the feature"))
        }) && body.to_string().contains("continues task")
    }));

    // Applying the last task brings in both, and the project had neither until then.
    let card = wait_event(&rig, "permission_requested").await;
    assert_eq!(card["event"]["preview"]["taskId"], second.as_str());
    let shown = card["event"]["preview"]["files"].as_array().unwrap();
    assert_eq!(shown.len(), 2);
    assert!(!std::path::Path::new(&cwd).join("feature.txt").exists());
    answer(&rig.services.native, &card, true).unwrap();
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let project = std::path::Path::new(&cwd);
    assert_eq!(
        std::fs::read_to_string(project.join("feature.txt")).unwrap(),
        "the feature"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("second.txt")).unwrap(),
        "the rest"
    );

    let group = rig
        .services
        .native
        .native_tasks(&cwd, session, None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["tasks"][0]["status"], "budget_exhausted");
    assert_eq!(group["tasks"][1]["status"], "completed");
    assert_eq!(group["tasks"][1]["continuedFrom"], first.as_str());
    assert!(group["tasks"][1]["deadlineAt"].is_null());
    assert!(group["deadlineAt"].is_null());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    super::super::delegation::validate(&records).unwrap();
}

#[tokio::test]
async fn a_check_that_keeps_coming_back_broken_waits_and_never_pauses_the_goal() {
    let empty = || {
        Reply::frames(vec![
            json!({"choices":[{"index":0,"delta":{"content":""},"finish_reason":"stop"}]}),
        ])
    };
    let gateway = Gateway::new(vec![
        Reply::final_text("Did the work"),
        empty(),
        empty(),
        Reply::final_text("Still done"),
        Reply::final_text(MET),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-goal-check-broken");
    let session = "native-goal-check-broken";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .clone()
        .execute(goal_turn(session, &cwd, "Ship it"), "goal-check-broken")
        .await
        .unwrap();
    let waiting = wait_goal(&rig, "waiting").await;
    assert_eq!(
        waiting["reason"],
        "This request requires a nonempty, complete stop response without tool calls."
    );
    wait_goal(&rig, "achieved").await;
    wait_idle(&rig, session).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 5);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(
        !records
            .iter()
            .any(|r| r["event"]["type"] == "goal_updated" && r["event"]["status"] == "paused"),
        "a broken check paused the goal"
    );
}

#[tokio::test]
async fn a_second_turn_with_the_same_tools_writes_no_second_toolset_snapshot() {
    let gateway = Gateway::new(vec![Reply::final_text("one"), Reply::final_text("two")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-one-snapshot");
    let session = "native-one-snapshot";
    configure(&rig, &gateway, session, &cwd);
    for (text, task) in [("first", "snapshot-1"), ("second", "snapshot-2")] {
        rig.services
            .native
            .clone()
            .execute(turn(session, &cwd, text), task)
            .await
            .unwrap();
    }
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let snapshots = records
        .iter()
        .filter(|r| r["event"]["type"] == "toolset_snapshot")
        .count();
    assert_eq!(snapshots, 1, "the unchanged toolset is on record once");
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1]["tools"], requests[0]["tools"]);
}
