//! A plan of tasks through the real loop: the card, the user's edits, the order and the limit the app
//! runs it in, a step that depends on a failed one, the lock a later plan must keep, and the rooms
//! with nobody there to approve.
use super::*;
use std::collections::HashSet;
use std::path::Path;

fn tool_contents(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| {
            serde_json::from_str(message["content"].as_str().unwrap_or("null"))
                .unwrap_or(Value::Null)
        })
        .collect()
}

fn proposal() -> Value {
    json!({"goal":"Build the feature","max_parallel":2,"steps":[
        {"id":"a","title":"Write A","prompt":"TASK_A","scope":["src/**"]},
        {"id":"b","title":"Write B","prompt":"TASK_B","scope":["src/b.txt"]},
        // No base: C waits for one writing step, so it starts from A's saved changes.
        {"id":"c","title":"Go on from A","prompt":"TASK_C","scope":["src/c.txt"],"depends_on":["a"]},
        {"id":"x","title":"Fail","prompt":"TASK_X","scope":["docs/x.md"]},
        {"id":"y","title":"After the failure","prompt":"TASK_Y","scope":["docs/y.md"],"depends_on":["x"]},
    ]})
}

/// Children answer by the task their seed names; TASK_X's gateway call fails. The lead proposes the
/// plan, then says DONE; in the next turn it proposes the plan again with the locked step changed.
async fn plan_gateway() -> Gateway {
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
            tokio::spawn(async move {
                let (_, body) = request(&mut socket).await;
                seen.lock().unwrap().push(body.clone());
                let messages = body["messages"].as_array().unwrap();
                let seed = messages
                    .iter()
                    .find(|message| message["role"] == "user")
                    .and_then(|message| message["content"].as_str())
                    .unwrap_or_default();
                let results = tool_contents(messages);
                let write = |id: &str, path: &str| {
                    Reply::tools(vec![(
                        id,
                        "write_file",
                        json!({"path":path,"content":format!("{id} bytes")}),
                    )])
                };
                let report = "What changed\nOne file\nWhy this approach\nAsked\nHow it was verified\nRead back\nRisks and open questions\nNone";
                let reply = if seed.contains("independent child coding task") {
                    // C's seed names the task it goes on from, so it is matched first.
                    let task = ["TASK_C", "TASK_X", "TASK_B", "TASK_A"]
                        .into_iter()
                        .find(|name| seed.contains(name));
                    match (task, results.len()) {
                        (Some("TASK_X"), _) => {
                            Reply::error(400, r#"{"error":{"message":"refused"}}"#)
                        }
                        (Some("TASK_A"), 0) => write("a", "src/a.txt"),
                        (Some("TASK_B"), 0) => write("b", "src/b.txt"),
                        (Some("TASK_C"), 0) => {
                            Reply::tools(vec![("c-read", "read_file", json!({"path":"src/a.txt"}))])
                        }
                        (Some("TASK_C"), 1) => write("c", "src/c.txt"),
                        _ => Reply::final_text(report),
                    }
                } else {
                    let done = messages.iter().rposition(|message| {
                        message["role"] == "assistant" && message["content"] == "DONE"
                    });
                    match done {
                        None if results.is_empty() => {
                            Reply::tools(vec![("plan", "propose_task_plan", proposal())])
                        }
                        None => Reply::final_text("DONE"),
                        Some(at) if tool_contents(&messages[at..]).is_empty() => {
                            let mut again = proposal();
                            again["steps"][0]["prompt"] = json!("TASK_A, but differently");
                            Reply::tools(vec![("again", "propose_task_plan", again)])
                        }
                        Some(_) => Reply::final_text("AGAIN"),
                    }
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {} OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            reply.status,
                            reply.content_type,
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

/// Allow every child action that asks, as the board's card would, until the turn has ended.
async fn approve_until_done(
    rig: &TestRig,
    cwd: &str,
    mut running: tokio::sync::oneshot::Receiver<Result<(), String>>,
) {
    let mut answered = HashSet::new();
    tokio::time::timeout(Duration::from_secs(180), async {
        loop {
            if let Ok(result) = running.try_recv() {
                result.unwrap();
                return;
            }
            for record in events(rig) {
                let task = &record["event"]["task"];
                if record["event"]["type"] != "delegation_task_updated"
                    || task["status"] != "waiting_permission"
                {
                    continue;
                }
                let pending = &task["pendingPermission"];
                if !answered.insert(pending["requestId"].as_str().unwrap().to_owned()) {
                    continue;
                }
                let _ = rig.services.native.answer_native_task(
                    cwd,
                    task["rootSessionId"].as_str().unwrap(),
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
                );
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("The plan did not finish: {:?}", events(rig)));
}

async fn card(rig: &TestRig, call: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = events(rig).into_iter().find(|record| {
                record["event"]["type"] == "permission_requested"
                    && record["event"]["toolCallId"] == call
            }) {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No card for {call}: {:?}", events(rig)))
}

fn approve(rig: &TestRig, card: &Value, plan: &Value) -> Result<(), String> {
    rig.services
        .native
        .answer_task_plan(
            card["sessionId"].as_str().unwrap(),
            card["runId"].as_str().unwrap(),
            card["event"]["requestId"].as_str().unwrap(),
            card["event"]["toolCallId"].as_str().unwrap(),
            plan,
        )
        .expect("a plan request")
}

fn of_type<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|record| record["event"]["type"] == kind)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_approved_plan_runs_in_order_within_its_limit_and_keeps_what_the_user_locked() {
    let gateway = plan_gateway().await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-task-plan");
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    // The project has the folder the steps write into; a worktree copies it.
    std::fs::create_dir_all(Path::new(&cwd).join("src")).unwrap();
    std::fs::write(Path::new(&cwd).join("src/keep.txt"), "kept").unwrap();

    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    let shown = card(&rig, "plan").await;
    let preview = &shown["event"]["preview"];
    assert_eq!(preview["tool"], "propose_task_plan");
    assert_eq!(preview["title"], "Build the feature");
    assert_eq!(preview["parallelLimit"], 3);
    // A and B may write src/b.txt at the same time; C waits for A.
    assert_eq!(
        preview["warnings"],
        json!([{"kind":"scope","steps":["a","b"]}])
    );
    assert_eq!(preview["plan"]["steps"][2]["base"], "a");
    assert_eq!(preview["plan"]["steps"][0]["locked"], false);

    // A plain approval is no plan, and a plan in a circle is refused with the card still up.
    let native = &rig.services.native;
    assert!(answer(native, &shown, true).is_err());
    let mut circle = preview["plan"].clone();
    circle["steps"][0]["depends_on"] = json!(["c"]);
    assert!(approve(&rig, &shown, &circle)
        .unwrap_err()
        .contains("circle"));
    // The user renames B and locks A.
    let mut edited = preview["plan"].clone();
    edited["steps"][1]["title"] = json!("Write B, edited");
    edited["steps"][0]["locked"] = json!(true);
    approve(&rig, &shown, &edited).unwrap();

    approve_until_done(&rig, &cwd, running).await;

    let records = native.store.read(&cwd, session).unwrap();
    let proposed = of_type(&records, "task_plan_proposed");
    let approved = of_type(&records, "task_plan_approved");
    assert_eq!(proposed.len(), 1);
    assert_eq!(proposed[0]["event"]["plan"]["steps"][1]["title"], "Write B");
    assert_eq!(approved[0]["event"]["edited"], true);
    assert_eq!(
        approved[0]["event"]["plan"]["steps"][1]["title"],
        "Write B, edited"
    );

    // Two at a time: X starts only once A or B has ended, and C only once A completed.
    let started = of_type(&records, "task_plan_step_started")
        .into_iter()
        .map(|record| {
            (
                record["event"]["stepId"].as_str().unwrap().to_owned(),
                (
                    record["seq"].as_u64().unwrap(),
                    record["event"]["taskId"].clone(),
                ),
            )
        })
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(started.len(), 4, "{started:?}");
    let ended = |step: &str| {
        records
            .iter()
            .find(|record| {
                record["event"]["type"] == "delegation_task_updated"
                    && record["event"]["task"]["taskId"] == started[step].1
                    && crate::native::delegation::terminal(
                        record["event"]["task"]["status"].as_str().unwrap_or(""),
                    )
            })
            .map(|record| record["seq"].as_u64().unwrap())
            .unwrap()
    };
    assert!(started["x"].0 > ended("a").min(ended("b")));
    assert!(started["c"].0 > ended("a"));
    let skipped = of_type(&records, "task_plan_step_skipped");
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0]["event"]["stepId"], "y");
    assert_eq!(skipped[0]["event"]["reason"], "Step x ended failed");

    let result = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "plan"
        })
        .unwrap()["event"]
        .clone();
    let content = &result["content"];
    assert_eq!(result["isError"], false, "{result}");
    let statuses = content["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["status"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        [
            "completed",
            "completed",
            "completed",
            "failed",
            "not_started"
        ]
    );
    // C started from A's saved changes: it read A's file in its own worktree before it wrote.
    let c = content["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["taskId"] == started["c"].1)
        .unwrap();
    assert_eq!(c["continuedFrom"], started["a"].1, "{c}");
    let of_c = gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|body| {
            body["messages"].as_array().unwrap().iter().any(|m| {
                m["role"] == "user"
                    && m["content"]
                        .as_str()
                        .is_some_and(|text| text.contains("TASK_C"))
            })
        })
        .flat_map(|body| {
            body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["role"] == "tool")
                .map(|m| m["content"].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert!(
        of_c.iter().any(|result| result.contains("a bytes")),
        "C did not see A's file: {of_c:?}"
    );
    // C read A's report in its own seed, and the journal names its base task and the reports.
    let c_seed = gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .flat_map(|body| body["messages"].as_array().unwrap().clone())
        .filter(|m| m["role"] == "user")
        .filter_map(|m| m["content"].as_str().map(str::to_owned))
        .find(|text| text.contains("TASK_C"))
        .unwrap();
    assert!(
        c_seed.contains("### Step a: Write A (its changes are in your folder)"),
        "{c_seed}"
    );
    assert!(c_seed.contains("How it was verified"), "{c_seed}");
    let started_event = |step: &str| {
        of_type(&records, "task_plan_step_started")
            .into_iter()
            .find(|record| record["event"]["stepId"] == step)
            .unwrap()["event"]
            .clone()
    };
    assert_eq!(started_event("c")["base"], started["a"].1);
    assert_eq!(started_event("c")["reports"], json!(["a"]));
    assert_eq!(started_event("a")["base"], Value::Null);
    assert_eq!(started_event("a")["reports"], json!([]));
    // A went on in C: what is left to bring in is B and C.
    let next = content["next"].as_str().unwrap();
    assert!(next.contains("merge_task_results"), "{next}");
    assert!(
        next.contains(started["b"].1.as_str().unwrap())
            && next.contains(started["c"].1.as_str().unwrap())
    );
    assert!(!next.contains(started["a"].1.as_str().unwrap()), "{next}");
    // The reports went to the lead in that call; nothing reached the project.
    assert!(of_type(&records, "delegation_results")
        .iter()
        .any(|record| record["event"]["mode"] == "tool"));
    for file in ["src/a.txt", "src/b.txt", "src/c.txt"] {
        assert!(!Path::new(&cwd).join(file).exists(), "{file}");
    }
    let finished = of_type(&records, "task_plan_finished");
    assert_eq!(finished.len(), 1);

    // The next plan of this chat must keep the step the user locked.
    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    tokio::time::timeout(Duration::from_secs(120), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let records = native.store.read(&cwd, session).unwrap();
    let again = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "again"
        })
        .unwrap()["event"]
        .clone();
    assert_eq!(again["isError"], true);
    assert!(
        again["content"]["error"]
            .as_str()
            .unwrap()
            .contains("locked step a"),
        "{again}"
    );
    assert_eq!(of_type(&records, "task_plan_proposed").len(), 1);
}

fn plan_replies() -> Vec<Reply> {
    vec![
        Reply::tools(vec![("plan", "propose_task_plan", proposal())]),
        Reply::final_text("I launched them myself."),
        Reply::final_text(r#"{"status":"met","reason":"Done"}"#),
    ]
}

fn plan_result(rig: &TestRig, cwd: &str, session: &str) -> Value {
    rig.services
        .native
        .store
        .read(cwd, session)
        .unwrap()
        .into_iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "plan"
        })
        .map(|record| record["event"].clone())
        .expect("a result for the plan")
}

#[tokio::test]
async fn a_goal_with_no_window_shows_no_plan_and_the_lead_launches_the_tasks_itself() {
    let gateway = Gateway::new(plan_replies()).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-plan-goal");
    let session = "native-plan-goal";
    configure(&rig, &gateway, session, &cwd);
    rig.services.sessions.unsubscribe("native-window");
    let mut goal = turn(session, &cwd, "Build the feature");
    goal.goal = Some("The feature works".into());
    let _ = tokio::time::timeout(
        Duration::from_secs(20),
        rig.services.native.execute(goal, "plan-goal-turn"),
    )
    .await
    .unwrap();
    let result = plan_result(&rig, &cwd, session);
    assert_eq!(result["isError"], true);
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("Launch the tasks yourself with delegate_task"));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(
        of_type(&records, "permission_requested").is_empty(),
        "no card for an empty room"
    );
    let declined = of_type(&records, "unattended_decline");
    assert_eq!(declined.len(), 1);
    assert_eq!(declined[0]["event"]["target"], "Build the feature");
    assert!(of_type(&records, "task_plan_approved").is_empty());
}

#[tokio::test]
async fn a_run_from_a_console_declines_the_plan_and_says_so() {
    let gateway = Gateway::new(plan_replies()).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-plan-headless");
    let session = "native-plan-headless";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .set_unattended("Nobody is there to approve this.");
    let _ = tokio::time::timeout(
        Duration::from_secs(20),
        rig.services.native.execute(
            turn(session, &cwd, "Build the feature"),
            "plan-headless-turn",
        ),
    )
    .await
    .unwrap();
    let result = plan_result(&rig, &cwd, session);
    assert_eq!(result["isError"], true);
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("runs from a console"));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(of_type(&records, "unattended_decline").len(), 1);
    assert!(of_type(&records, "task_plan_step_started").is_empty());
}

#[tokio::test]
async fn a_wrong_plan_goes_back_to_the_model_without_a_card() {
    let mut wrong = proposal();
    wrong["steps"][0]["agent"] = json!("nobody");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("plan", "propose_task_plan", wrong)]),
        Reply::final_text("Fixed nothing."),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-plan-wrong");
    let session = "native-plan-wrong";
    configure(&rig, &gateway, session, &cwd);
    let _ = tokio::time::timeout(
        Duration::from_secs(20),
        rig.services
            .native
            .execute(turn(session, &cwd, "Build the feature"), "plan-wrong-turn"),
    )
    .await
    .unwrap();
    let result = plan_result(&rig, &cwd, session);
    assert_eq!(result["isError"], true);
    assert_eq!(result["outcome"], "not_started");
    assert!(result["content"]["error"]
        .as_str()
        .unwrap()
        .contains("\"nobody\""));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(of_type(&records, "permission_requested").is_empty());
    assert!(of_type(&records, "task_plan_proposed").is_empty());
}

#[tokio::test]
async fn a_team_template_reaches_the_lead_as_the_users_choice_and_a_gone_one_refuses_the_send() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-team");
    let session = "native-team";
    let gateway = Gateway::new(vec![Reply::final_text("noted")]).await;
    configure(&rig, &gateway, session, &cwd);
    let native = &rig.services.native;
    let saved = native
        .save_team_template(&json!({"name":"Pair","maxParallel":2,"plan":{"goal":"Do it","steps":[{"id":"a","title":"A","prompt":"Write A"}]}}))
        .unwrap();
    let id = saved["template"]["id"].as_str().unwrap().to_owned();
    let mut request = turn(session, &cwd, "Build it");
    request.attachments = vec![json!({"type":"team","id":id,"name":"Pair"})];
    native.execute(request, "team").await.unwrap();
    {
        let requests = gateway.requests.lock().unwrap();
        let user = requests[0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|message| message["role"] == "user")
            .unwrap();
        let texts = user["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(texts[0], "Build it");
        assert!(
            texts[1].starts_with("<team template=\"Pair\">"),
            "{texts:?}"
        );
        assert!(texts[1].contains("not a permission"));
        assert!(texts[1].contains("At most 2 tasks at once."));
        assert!(texts[1].contains("\"prompt\":\"Write A\""));
    }
    // The message keeps the template as it was when it was sent, not the id alone.
    let records = native.store.read(&cwd, session).unwrap();
    let team = &records
        .iter()
        .find(|record| record["event"]["type"] == "turn_started")
        .unwrap()["event"]["attachments"][0];
    assert_eq!(team["type"], "team");
    assert_eq!(team["name"], "Pair");
    assert_eq!(team["maxParallel"], 2);
    assert_eq!(team["plan"]["steps"][0]["id"], "a");

    native.teams.delete(&id).unwrap();
    let mut again = turn(session, &cwd, "Build it again");
    again.attachments = vec![json!({"type":"team","id":id,"name":"Pair"})];
    let error = native.execute(again, "gone").await.unwrap_err();
    assert!(error.contains("no longer exists"), "{error}");
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}
