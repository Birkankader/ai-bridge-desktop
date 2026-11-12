//! The user's memory through the real loop: what a request carries, and that a change by the agent
//! always waits for its own card, in full-access mode too.
use super::{answer, configure, events, turn, wait_event, Gateway, Reply};
use crate::native::headless::HeadlessPolicy;
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::time::Duration;

fn tool_names(body: &Value) -> Vec<String> {
    body["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn system_texts(body: &Value) -> Vec<String> {
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == "system")
        .filter_map(|message| message["content"].as_str().map(str::to_owned))
        .collect()
}

fn memory_position(texts: &[String]) -> Option<usize> {
    texts
        .iter()
        .position(|text| text.starts_with("Memory the user saved for every chat follows."))
}

fn bypass_turn(session: &str, cwd: &str, text: &str) -> super::Turn {
    let mut turn = turn(session, cwd, text);
    turn.mode = Some("bypass".into());
    turn
}

fn set_call(id: &str, key: &str, text: &str) -> Reply {
    Reply::tools(vec![(id, "set_memory", json!({"key":key,"text":text}))])
}

async fn wait_for(rig: &TestRig, call: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(card) = events(rig).into_iter().find(|event| {
                event["event"]["type"] == "permission_requested"
                    && event["event"]["toolCallId"] == json!(call)
            }) {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no card for {call}"))
}

/// Nobody switched memory on here: a home without the file has the two tools, and no message while
/// there is nothing to say.
#[tokio::test]
async fn a_home_without_the_file_has_memory_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-default");
    let session = "memory-default";
    assert!(!rig.paths.data_dir().join("native-memory.json").exists());
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "memory")
        .await
        .unwrap();
    let body = gateway.requests.lock().unwrap()[0].clone();
    let names = tool_names(&body);
    assert!(names.iter().any(|name| name == "set_memory"), "{names:?}");
    assert!(names.iter().any(|name| name == "delete_memory"));
    assert!(memory_position(&system_texts(&body)).is_none());
    assert!(!rig.paths.data_dir().join("native-memory.json").exists());
}

#[tokio::test]
async fn memory_off_adds_no_tools_and_no_message() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-off");
    let session = "memory-off";
    // Entries are kept while it is off.
    let memory = &rig.services.native.memory;
    memory.update_enabled(true).unwrap();
    memory
        .create_entry("tone", "Answer in Turkish.", "settings", None)
        .unwrap();
    memory.update_enabled(false).unwrap();
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "memory")
        .await
        .unwrap();
    let body = gateway.requests.lock().unwrap()[0].clone();
    let names = tool_names(&body);
    assert!(names.iter().any(|name| name == "read_file"));
    assert!(
        !names.iter().any(|name| name.ends_with("_memory")),
        "{names:?}"
    );
    assert!(memory_position(&system_texts(&body)).is_none());
}

#[tokio::test]
async fn entries_are_in_the_prefix_before_the_environment_and_stay_frozen() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-prefix");
    let session = "memory-prefix";
    let memory = &rig.services.native.memory;
    memory.update_enabled(true).unwrap();
    memory
        .create_entry("tone", "Answer in Turkish.", "settings", None)
        .unwrap();
    let gateway = Gateway::new(vec![Reply::final_text("one"), Reply::final_text("two")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "first"), "memory")
        .await
        .unwrap();
    // A change between turns reaches the chat behind its history, not in front of it.
    memory
        .create_entry("style", "Short sentences.", "settings", None)
        .unwrap();
    rig.services
        .native
        .execute(turn(session, &cwd, "second"), "memory")
        .await
        .unwrap();
    let bodies = gateway.requests.lock().unwrap().clone();

    let first = system_texts(&bodies[0]);
    let at = memory_position(&first).expect("the memory message is in the first request");
    assert!(first[at].contains("- tone: Answer in Turkish."));
    assert!(!first[at].contains("style"));
    assert!(
        first[at + 1].starts_with("Workspace environment:"),
        "{first:?}"
    );
    let names = tool_names(&bodies[0]);
    assert!(
        names.contains(&"set_memory".to_owned()) && names.contains(&"delete_memory".to_owned())
    );

    // The journal's frozen prefix holds it once, in front of the environment message.
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let prefixes = records
        .iter()
        .filter(|record| record["event"]["type"] == "prompt_prefix")
        .collect::<Vec<_>>();
    assert_eq!(prefixes.len(), 1);
    let frozen = prefixes[0]["event"]["messages"].as_array().unwrap();
    let last = frozen.len() - 1;
    assert!(frozen[last - 1]["content"]
        .as_str()
        .unwrap()
        .starts_with("Memory the user saved"));
    assert!(frozen[last]["content"]
        .as_str()
        .unwrap()
        .starts_with("Workspace environment:"));

    // The second request keeps the prefix and says the new entry after the history.
    let second = system_texts(&bodies[1]);
    assert_eq!(memory_position(&second), Some(at));
    assert!(!second[at].contains("style"));
    let messages = bodies[1]["messages"].as_array().unwrap();
    let last_user = messages
        .iter()
        .rposition(|message| message["role"] == "user")
        .unwrap();
    let added = messages
        .iter()
        .position(|message| {
            message["content"].as_str().is_some_and(|text| {
                text.starts_with("These instructions were added or changed")
                    && text.contains("- style: Short sentences.")
            })
        })
        .expect("the changed entries follow the history");
    assert!(added > last_user);
}

#[tokio::test]
async fn a_save_by_the_agent_always_asks_even_in_full_access_mode() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-bypass");
    let session = "memory-bypass";
    rig.services.native.memory.update_enabled(true).unwrap();
    let gateway = Gateway::new(vec![
        set_call("save", "tone", "Answer in Turkish."),
        Reply::final_text("saved"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = bypass_turn(session, &cwd, "remember that I like Turkish answers");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_for(&rig, "save").await;
    let preview = &card["event"]["preview"];
    assert_eq!(preview["tool"], "set_memory");
    assert_eq!(preview["askReason"], "memory");
    assert_eq!(preview["key"], "tone");
    assert_eq!(preview["text"], "Answer in Turkish.");
    assert_eq!(preview["before"], Value::Null);
    // Nothing is written until the answer, and no "for this chat" answer is on offer.
    assert_eq!(rig.services.native.memory.view()["entries"], json!([]));
    assert!(preview.get("mayAllowEveryChat").is_none());
    assert!(!events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "permission_granted"));
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();

    let entry = rig.services.native.memory.view()["entries"][0].clone();
    assert_eq!(entry["key"], "tone");
    assert_eq!(entry["text"], "Answer in Turkish.");
    assert_eq!(entry["source"], "chat");
    assert_eq!(entry["sessionId"], session);
    let result = events(&rig)
        .into_iter()
        .find(|event| {
            event["event"]["type"] == "tool_result" && event["event"]["toolCallId"] == "save"
        })
        .unwrap();
    assert_eq!(result["event"]["content"]["status"], "saved");
    assert_eq!(result["event"]["isError"], json!(false));

    // The next request carries the entry behind the history; the prompt prefix was set before it.
    let bodies = gateway.requests.lock().unwrap().clone();
    assert!(memory_position(&system_texts(&bodies[0])).is_none());
    let after = bodies[1]["messages"].to_string();
    assert!(after.contains("These instructions were added or changed"));
    assert!(after.contains("- tone: Answer in Turkish."));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|record| record["event"]["type"] == "prompt_prefix")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_denied_save_writes_nothing_and_a_replace_shows_the_old_text() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-deny");
    let session = "memory-deny";
    let memory = &rig.services.native.memory;
    memory.update_enabled(true).unwrap();
    memory
        .create_entry("tone", "Be verbose.", "settings", None)
        .unwrap();
    let gateway = Gateway::new(vec![
        set_call("save", "tone", "Be brief."),
        Reply::final_text("understood"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "remember: be brief");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_event(&rig, "permission_requested").await;
    assert_eq!(card["event"]["preview"]["before"], "Be verbose.");
    assert!(card["event"]["preview"].get("askReason").is_none());
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(memory.view()["entries"][0]["text"], "Be verbose.");
    assert_eq!(memory.view()["entries"][0]["source"], "settings");
}

#[tokio::test]
async fn a_delete_asks_and_removes_only_after_the_answer() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-delete");
    let session = "memory-delete";
    let memory = &rig.services.native.memory;
    memory.update_enabled(true).unwrap();
    memory
        .create_entry("tone", "Be brief.", "settings", None)
        .unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("drop", "delete_memory", json!({"key":"tone"}))]),
        Reply::final_text("removed"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = bypass_turn(session, &cwd, "forget the tone");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_for(&rig, "drop").await;
    assert_eq!(card["event"]["preview"]["tool"], "delete_memory");
    assert_eq!(card["event"]["preview"]["before"], "Be brief.");
    assert_eq!(card["event"]["preview"]["askReason"], "memory");
    assert_eq!(memory.view()["entries"].as_array().unwrap().len(), 1);
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(memory.view()["entries"], json!([]));
}

#[tokio::test]
async fn a_console_run_has_no_memory_tools_and_no_message() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-headless");
    let session = "memory-headless";
    let memory = &rig.services.native.memory;
    memory.update_enabled(true).unwrap();
    memory
        .create_entry("tone", "Answer in Turkish.", "settings", None)
        .unwrap();
    rig.services.native.set_headless_policy(HeadlessPolicy {
        max_turns: Some(5),
        ..HeadlessPolicy::default()
    });
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "memory")
        .await
        .unwrap();
    let body = gateway.requests.lock().unwrap()[0].clone();
    assert!(!tool_names(&body)
        .iter()
        .any(|name| name.ends_with("_memory")));
    assert!(memory_position(&system_texts(&body)).is_none());
}

#[tokio::test]
async fn a_memory_file_that_cannot_be_read_is_said_once_and_left_alone() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-broken");
    let session = "memory-broken";
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("native-memory.json");
    std::fs::write(&file, "{ broken").unwrap();
    let gateway = Gateway::new(vec![Reply::final_text("one"), Reply::final_text("two")]).await;
    configure(&rig, &gateway, session, &cwd);
    for text in ["first", "second"] {
        rig.services
            .native
            .execute(turn(session, &cwd, text), "memory")
            .await
            .unwrap();
    }
    let notices = events(&rig)
        .into_iter()
        .filter(|event| {
            event["event"]["type"] == "hook_notice"
                && event["event"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("native-memory.json.bad"))
        })
        .count();
    assert_eq!(notices, 1);
    for body in gateway.requests.lock().unwrap().iter() {
        assert!(!tool_names(body)
            .iter()
            .any(|name| name.ends_with("_memory")));
        assert!(memory_position(&system_texts(body)).is_none());
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
}

#[tokio::test]
async fn plan_mode_still_reaches_the_card_and_saves_after_the_answer() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-plan");
    let session = "memory-plan";
    rig.services.native.memory.update_enabled(true).unwrap();
    let gateway = Gateway::new(vec![
        set_call("save", "tone", "Answer in Turkish."),
        Reply::final_text("saved"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let mut request = turn(session, &cwd, "plan it, and remember that I like Turkish");
    request.mode = Some("plan".into());
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_for(&rig, "save").await;
    assert_eq!(card["event"]["preview"]["tool"], "set_memory");
    assert_eq!(rig.services.native.memory.view()["entries"], json!([]));
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    let entry = rig.services.native.memory.view()["entries"][0].clone();
    assert_eq!(entry["key"], "tone");
    assert_eq!(entry["source"], "chat");
    let names = tool_names(&gateway.requests.lock().unwrap()[0]);
    assert!(names.iter().any(|name| name == "set_memory"), "{names:?}");
}

#[tokio::test]
async fn a_delegated_child_has_no_memory_tools_and_no_memory_message() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-child");
    let memory = &rig.services.native.memory;
    memory.update_enabled(true).unwrap();
    memory
        .create_entry("tone", "Answer in Turkish.", "settings", None)
        .unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch-alpha",
            "delegate_task",
            json!({"title":"Alpha","prompt":"CHILD_ALPHA"}),
        )]),
        Reply::final_text("Intermediate parent answer"),
        Reply::tools(vec![("child-call", "list_files", json!({"path":"."}))]),
        Reply::final_text("CHILD_RESULT"),
        Reply::final_text("PARENT_SYNTHESIS"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = super::delegation_tests::start(&rig, "root", &cwd).await;
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .expect("the delegated turn did not finish")
        .unwrap()
        .unwrap();
    let bodies = gateway.requests.lock().unwrap().clone();
    let is_child = |body: &Value| body.to_string().contains("independent child coding task");
    let (children, roots): (Vec<_>, Vec<_>) = bodies.iter().partition(|body| is_child(body));
    assert!(!children.is_empty(), "no child request was made");
    // The root has the tools and the message, so the child's lack of them is the exclusion.
    for body in &roots {
        let names = tool_names(body);
        assert!(names.iter().any(|name| name == "set_memory"), "{names:?}");
    }
    assert!(memory_position(&system_texts(roots[0])).is_some());
    for body in &children {
        assert!(!tool_names(body)
            .iter()
            .any(|name| name.ends_with("_memory")));
        assert!(!body.to_string().contains("Memory the user saved"));
        assert!(!body.to_string().contains("Answer in Turkish."));
    }
}
