//! Agent files over the loopback gateway: the parent's named choices, the child's instructions and
//! narrowed tools, and a broken file that only gets a notice.
use super::*;

/// The parent launches `launch`, waits and ends; the child tries `list_files`, which the allow-list
/// below leaves out, and reports.
async fn agent_gateway(launch: Value) -> Gateway {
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
                let reply = if is_child(&body) {
                    match results.len() {
                        0 => Reply::tools(vec![("look", "list_files", json!({"path":"."}))]),
                        _ => Reply::final_text("REVIEWED"),
                    }
                } else {
                    let launched = results.first().and_then(|result| {
                        serde_json::from_str::<Value>(result["content"].as_str()?).ok()
                    });
                    match (results.len(), launched) {
                        (0, _) => Reply::tools(vec![("launch", "delegate_task", launch)]),
                        (1, Some(launched)) if launched["taskId"].is_string() => {
                            Reply::tools(vec![(
                                "wait",
                                "wait_for_tasks",
                                json!({"task_ids":[launched["taskId"]]}),
                            )])
                        }
                        _ => Reply::final_text("ROOT_DONE"),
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

fn is_child(body: &Value) -> bool {
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "user")
        .and_then(|message| message["content"].as_str())
        .is_some_and(|seed| seed.contains("independent child coding task"))
}

fn tool_names(body: &Value) -> Vec<String> {
    body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect()
}

fn install(rig: &TestRig) {
    let folder = rig.paths.data_dir().join("agents");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("reviewer.md"),
        "---\ndescription: Reviews a diff\ntools: [read_file]\nread_only: true\n---\nFollow the REVIEWER RULES.",
    )
    .unwrap();
    std::fs::write(folder.join("broken.md"), "no frontmatter").unwrap();
}

#[tokio::test]
async fn a_child_runs_with_the_instructions_and_tools_of_the_agent_its_parent_named() {
    let gateway =
        agent_gateway(json!({"title":"Review","prompt":"Look at it","agent":"reviewer"})).await;
    let rig = TestRig::new();
    install(&rig);
    let cwd = rig.project_dir("native-agent-file");
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let requests = gateway.requests.lock().unwrap().clone();
    let root = requests.iter().find(|body| !is_child(body)).unwrap();
    let delegate = root["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "delegate_task")
        .unwrap();
    let choice = &delegate["function"]["parameters"]["properties"]["agent"];
    // The user's file first, then the agents the app ships.
    let mut offered = vec!["reviewer"];
    offered.extend(
        crate::native::agents::bundled_names()
            .into_iter()
            .filter(|name| !name.starts_with("acme-j-")),
    );
    assert_eq!(choice["enum"], json!(offered));
    assert!(choice["description"]
        .as_str()
        .unwrap()
        .contains("- reviewer: Reviews a diff"));
    assert!(choice["description"]
        .as_str()
        .unwrap()
        .contains("- gis-crs-reviewer: Reviews GIS code"));

    let children = requests
        .iter()
        .filter(|body| is_child(body))
        .collect::<Vec<_>>();
    assert_eq!(children.len(), 2);
    // The allow-list narrows what the child has; the progress note is every child's own.
    assert_eq!(tool_names(children[0]), ["read_file", "report_progress"]);
    let seed = children[0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "user")
        .unwrap()["content"]
        .as_str()
        .unwrap();
    assert!(seed.contains("Follow the REVIEWER RULES."), "{seed}");
    // The run loop enforces the list: the call the model made anyway was refused, not run.
    let refused = children[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool")
        .unwrap();
    assert!(
        refused["content"]
            .as_str()
            .unwrap()
            .contains("not available in this request snapshot"),
        "{refused}"
    );

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let accepted = records
        .iter()
        .find(|record| record["event"]["type"] == "delegation_task_accepted")
        .unwrap();
    assert_eq!(accepted["event"]["agent"], "reviewer");
    // The task names its agent too, so the task board can show it on the card.
    assert_eq!(accepted["event"]["task"]["agent"], "reviewer");
    // The file's flag makes the task read-only though the launch did not ask for it.
    assert_eq!(accepted["event"]["task"]["readOnly"], true);
    // The rail's child row names the agent too, so it can draw that agent's mark.
    let rows = rig.services.native.child_sessions(&cwd, session).unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["agent"], "reviewer");
    let notices = records
        .iter()
        .filter(|record| record["event"]["type"] == "hook_notice")
        .collect::<Vec<_>>();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0]["event"]["message"]
        .as_str()
        .unwrap()
        .contains("broken.md (frontmatter)"));
    gateway.task.abort();
}

#[tokio::test]
async fn a_launch_that_names_no_listed_agent_is_refused_and_the_chat_goes_on() {
    let gateway =
        agent_gateway(json!({"title":"Review","prompt":"Look at it","agent":"broken"})).await;
    let rig = TestRig::new();
    install(&rig);
    let cwd = rig.project_dir("native-agent-refused");
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let requests = gateway.requests.lock().unwrap().clone();
    assert!(!requests.iter().any(is_child));
    let refused = requests.last().unwrap()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool")
        .unwrap()
        .clone();
    assert!(
        refused["content"]
            .as_str()
            .unwrap()
            .contains("The agents are: reviewer"),
        "{refused}"
    );
    gateway.task.abort();
}

/// The app ships agents, so a user without agent files has choices too; with every one turned off the
/// tool is the plain one again, and the catalogue and its cache with it.
#[tokio::test]
async fn with_every_agent_off_the_delegation_tool_has_no_choice_and_no_notice_is_written() {
    let gateway = agent_gateway(json!({"title":"Review","prompt":"Look at it"})).await;
    let rig = TestRig::new();
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    std::fs::write(
        rig.paths.data_dir().join("native-agents.json"),
        json!({"disabled": crate::native::agents::bundled_names()}).to_string(),
    )
    .unwrap();
    let cwd = rig.project_dir("native-agent-none");
    let session = "root";
    configure(&rig, &gateway, session, &cwd);
    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    tokio::time::timeout(Duration::from_secs(60), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let requests = gateway.requests.lock().unwrap().clone();
    let delegate = requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "delegate_task")
        .unwrap();
    assert!(delegate["function"]["parameters"]["properties"]
        .get("agent")
        .is_none());
    assert_eq!(delegate, &crate::native::delegation::definitions()[0]);
    assert!(!rig
        .services
        .native
        .store
        .read(&cwd, session)
        .unwrap()
        .iter()
        .any(|record| record["event"]["type"] == "hook_notice"));
    gateway.task.abort();
}
