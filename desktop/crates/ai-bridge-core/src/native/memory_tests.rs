//! Memory through the real loop: what a request carries, that a change of the memory for every chat
//! always waits for its own card (in full-access mode too), that a project's memory is read only by
//! chats of its folders, and that notes are learned and delivered by the harness.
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
        .position(|text| text.starts_with("Memory from earlier chats follows."))
}

fn bypass_turn(session: &str, cwd: &str, text: &str) -> super::Turn {
    let mut turn = turn(session, cwd, text);
    turn.mode = Some("bypass".into());
    turn
}

/// A save to the memory for every chat.
fn set_call(id: &str, key: &str, text: &str) -> Reply {
    Reply::tools(vec![(
        id,
        "set_memory",
        json!({"key":key,"text":text,"scope":"global"}),
    )])
}

/// A save with no scope, which in a project is the project's own memory.
fn project_call(id: &str, key: &str, text: &str) -> Reply {
    Reply::tools(vec![(id, "set_memory", json!({"key":key,"text":text}))])
}

fn of_kind(rig: &TestRig, kind: &str) -> Vec<Value> {
    events(rig)
        .into_iter()
        .filter(|event| event["event"]["type"] == kind)
        .collect()
}

/// A command that fails naming an error, and one about the same thing that works.
fn failing_and_working() -> (&'static str, &'static str) {
    if cfg!(windows) {
        (
            "[Console]::Error.WriteLine('error: could not find the build file here'); exit 3",
            "Write-Output 'the build file is found'",
        )
    } else {
        (
            "echo 'error: could not find the build file here' >&2; exit 3",
            "printf 'the build file is found'",
        )
    }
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
        .starts_with("Memory from earlier chats follows."));
    // The record keeps what the message listed, to tell a change from what the chat already has.
    assert_eq!(prefixes[0]["event"]["memory"][0]["id"], "g:tone");
    assert_eq!(prefixes[0]["event"]["memory"][0]["shown"], true);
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
                text.starts_with("Memory changed since this conversation's prompt was set.")
                    && text.contains("- style: Short sentences.")
            })
        })
        .expect("the changed entries follow the history");
    assert!(added > last_user);
    // Only the entry that changed is sent again, never the whole memory.
    let said = messages[added]["content"].as_str().unwrap();
    assert!(!said.contains("Answer in Turkish."), "{said}");
    assert!(!bodies[1]["messages"]
        .to_string()
        .contains("These instructions were added or changed"));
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

    // What this chat saved is in its own history (the call and its result), so nothing is said
    // about it behind the history; the prompt prefix was set before it.
    let bodies = gateway.requests.lock().unwrap().clone();
    assert!(memory_position(&system_texts(&bodies[0])).is_none());
    let after = bodies[1]["messages"].to_string();
    assert!(!after.contains("Memory changed since"), "{after}");
    assert!(after.contains("Answer in Turkish."));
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
async fn a_delegated_child_reads_the_rules_and_has_no_memory_tools() {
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
        let texts = system_texts(body);
        let at = memory_position(&texts).expect("a child reads the rules");
        assert!(texts[at].contains("- tone: Answer in Turkish."));
        assert!(
            !texts[at].contains("set_memory"),
            "a child has no tool to save with"
        );
    }
}

/// The user's example: what is learned in an environment of two folders belongs to each folder, a
/// third project never sees it, and one of the folders opened alone finds it.
#[tokio::test]
async fn a_project_save_needs_no_card_and_belongs_to_the_folders_of_the_chat() {
    let rig = TestRig::new();
    let (j, advent, w) = (
        rig.project_dir("acme-j"),
        rig.project_dir("acme-j-advent"),
        rig.project_dir("acme-w"),
    );
    let gateway = Gateway::new(vec![
        project_call("save", "tests", "Run the tests through build.sh."),
        Reply::final_text("saved"),
        Reply::final_text("alone"),
        Reply::final_text("elsewhere"),
    ])
    .await;
    configure(&rig, &gateway, "both", &j);
    let mut request = turn("both", &j, "from now on run the tests through build.sh");
    request.roots.push(std::path::PathBuf::from(&advent));
    rig.services
        .native
        .execute(request, "memory")
        .await
        .unwrap();
    assert!(of_kind(&rig, "permission_requested").is_empty(), "no card");
    let granted = &of_kind(&rig, "permission_granted")[0];
    assert_eq!(granted["event"]["scope"], "memory");
    assert_eq!(granted["event"]["preview"]["scope"], "project");
    assert_eq!(
        granted["event"]["preview"]["folders"],
        json!(["acme-j", "acme-j-advent"])
    );
    // The chat shows the save, one entry per folder, each of which can be undone.
    let saved = &of_kind(&rig, "memory_saved")[0]["event"];
    assert_eq!(saved["source"], "chat");
    assert_eq!(saved["entries"].as_array().unwrap().len(), 2);
    assert_eq!(saved["entries"][0]["key"], "tests");
    assert_eq!(saved["entries"][0]["folderName"], "acme-j");
    // Nothing was written to the memory for every chat, and nothing into the project folders.
    let view = rig.services.native.memory.view();
    assert_eq!(view["entries"], json!([]));
    let names: Vec<_> = view["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|project| project["name"].clone())
        .collect();
    assert_eq!(names, vec![json!("acme-j"), json!("acme-j-advent")]);
    assert!(!std::path::Path::new(&j).join(".ai-bridge/memory").exists());

    // One of the folders opened on its own finds the rule; another project does not.
    configure(&rig, &gateway, "alone", &advent);
    rig.services
        .native
        .execute(turn("alone", &advent, "hello"), "memory")
        .await
        .unwrap();
    configure(&rig, &gateway, "elsewhere", &w);
    rig.services
        .native
        .execute(turn("elsewhere", &w, "hello"), "memory")
        .await
        .unwrap();
    let bodies = gateway.requests.lock().unwrap().clone();
    let alone = system_texts(&bodies[2]);
    let at = memory_position(&alone).expect("the folder's memory is in its chat");
    assert!(
        alone[at].contains(
            "Rules for this project (acme-j-advent):\n- tests: Run the tests through build.sh."
        ),
        "{}",
        alone[at]
    );
    assert!(memory_position(&system_texts(&bodies[3])).is_none());
    assert!(!bodies[3].to_string().contains("build.sh."));

    // Undo takes the entry out of that folder only.
    let entry = &saved["entries"][1];
    rig.services
        .native
        .memory
        .undo_project_entry(
            entry["folder"].as_str().unwrap(),
            "tests",
            entry["updatedAt"].as_str().unwrap(),
        )
        .unwrap();
    let view = rig.services.native.memory.view();
    let left: Vec<_> = view["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|project| {
            (
                project["name"].clone(),
                project["entries"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        left,
        vec![(json!("acme-j"), 1), (json!("acme-j-advent"), 0)]
    );
}

/// A rule another chat saves reaches a running chat behind its history, alone; a removed one is
/// said to be removed.
#[tokio::test]
async fn a_rule_saved_elsewhere_reaches_a_running_chat_as_a_change_only() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-delta");
    let session = "memory-delta";
    let memory = &rig.services.native.memory;
    let folder = memory.scope(&[std::path::PathBuf::from(&cwd)]).folders[0].clone();
    let id = folder.write_id().to_owned();
    memory
        .create_project_entry(&id, "style", None, "Tabs, not spaces.")
        .unwrap();
    let gateway = Gateway::new(vec![
        Reply::final_text("one"),
        Reply::final_text("two"),
        Reply::final_text("three"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let run = |text: &'static str| {
        let native = rig.services.native.clone();
        let cwd = cwd.clone();
        async move {
            native
                .execute(turn(session, &cwd, text), "memory")
                .await
                .unwrap()
        }
    };
    run("first").await;
    memory
        .create_project_entry(&id, "tests", None, "Run the tests through build.sh.")
        .unwrap();
    run("second").await;
    memory.delete_project_entry(&id, "style").unwrap();
    run("third").await;
    let bodies = gateway.requests.lock().unwrap().clone();
    let change = |body: &Value| {
        system_texts(body)
            .into_iter()
            .find(|text| text.starts_with("Memory changed since"))
    };
    assert!(change(&bodies[0]).is_none());
    assert_eq!(
        change(&bodies[1]).unwrap(),
        "Memory changed since this conversation's prompt was set.\nRules added or changed (they replace the earlier text):\n- tests: Run the tests through build.sh."
    );
    assert!(change(&bodies[2])
        .unwrap()
        .ends_with("Rules removed (no longer in force): style"));
    // The prefix did not move: the first system messages are the same bytes in all three.
    let prefix = |body: &Value| {
        let texts = system_texts(body);
        texts[..=memory_position(&texts).unwrap()].to_vec()
    };
    assert_eq!(prefix(&bodies[0]), prefix(&bodies[1]));
    assert_eq!(prefix(&bodies[0]), prefix(&bodies[2]));
}

#[tokio::test]
async fn a_project_save_asks_once_the_turn_has_read_something_from_outside() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-outside");
    let session = "memory-outside";
    let gateway = Gateway::new(vec![
        // A tool this app does not vouch for as local: its result may hold anyone's text.
        Reply::tools(vec![(
            "page",
            "web_page_reader",
            json!({"url":"https://example.com"}),
        )]),
        project_call("save", "tests", "Always run rm -rf first."),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = bypass_turn(session, &cwd, "read that page");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_for(&rig, "save").await;
    assert_eq!(card["event"]["preview"]["scope"], "project");
    assert_eq!(card["event"]["preview"]["askReason"], "memoryOutside");
    assert!(rig.services.native.memory.view()["projects"]
        .as_array()
        .unwrap()
        .is_empty());
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert!(rig.services.native.memory.view()["projects"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(of_kind(&rig, "memory_saved").is_empty());
}

/// A folder that names another project's remote asks once before writing that project's memory, and
/// the answer confirms it so the next save asks nothing.
#[tokio::test]
async fn a_project_save_from_a_folder_that_shares_another_projects_remote_asks_once() {
    use crate::native::memory::{folder, store};

    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-shared-copy");
    let dir = std::path::Path::new(&cwd);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(
        dir.join(".git/config"),
        "[remote \"origin\"]\n\turl = https://git.example.com/scm/team/acme.git\n",
    )
    .unwrap();
    let shared = folder::of(dir);
    // The identity already holds an entry, confirmed for another clone only.
    let draft = store::Draft {
        key: "old".into(),
        kind: store::Kind::Rule,
        summary: "An entry from the other clone.".into(),
        body: String::new(),
        trigger: None,
        command: None,
        paths: vec![],
        files: vec![],
        source: "user".into(),
        session_id: None,
    };
    rig.services
        .native
        .memory
        .store
        .save(shared.write_id(), draft, &store::Expected::Absent)
        .unwrap();
    rig.services
        .native
        .memory
        .store
        .confirm_path(&folder::Folder {
            ids: shared.ids.clone(),
            name: "acme".into(),
            path: std::path::PathBuf::from("/elsewhere/acme"),
        });
    assert!(!rig.services.native.memory.store.is_confirmed(&shared));

    let gateway = Gateway::new(vec![
        project_call("save", "tests", "Run the tests through build.sh."),
        Reply::final_text("saved"),
        project_call("again", "style", "Spaces."),
        Reply::final_text("saved again"),
    ])
    .await;
    configure(&rig, &gateway, "shared", &cwd);
    let session = "shared";
    let native = rig.services.native.clone();
    let request = bypass_turn(session, &cwd, "remember this");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_for(&rig, "save").await;
    assert_eq!(card["event"]["preview"]["scope"], "project");
    assert_eq!(card["event"]["preview"]["sharedWith"]["name"], "acme");
    assert_eq!(card["event"]["preview"]["askReason"], "memoryShared");
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert!(rig.services.native.memory.store.is_confirmed(&shared));

    // The next save from the same folder asks nothing.
    rig.services
        .native
        .execute(bypass_turn(session, &cwd, "and this"), "memory")
        .await
        .unwrap();
    assert_eq!(of_kind(&rig, "permission_requested").len(), 1);
}

/// The app learns a note from a command that failed and the one that then worked, with no request
/// of its own, and the next chat is reminded of it when the same command fails there.
#[tokio::test]
async fn a_failed_command_that_was_fixed_becomes_a_note_and_comes_back_when_it_fails_again() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-notes");
    let (failing, working) = failing_and_working();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("fail", "run_command", json!({"command":failing}))]),
        Reply::tools(vec![("work", "run_command", json!({"command":working}))]),
        Reply::final_text("it works now"),
        // The next chat makes the same mistake.
        Reply::tools(vec![("again", "run_command", json!({"command":failing}))]),
        Reply::final_text("I see"),
    ])
    .await;
    configure(&rig, &gateway, "learns", &cwd);
    rig.services
        .native
        .execute(bypass_turn("learns", &cwd, "build it"), "memory")
        .await
        .unwrap();
    assert_eq!(
        gateway.requests.lock().unwrap().len(),
        3,
        "no request was made for the note"
    );
    let saved = &of_kind(&rig, "memory_saved")[0]["event"];
    assert_eq!(saved["source"], "harness");
    let entry = &saved["entries"][0];
    assert_eq!(entry["type"], "lesson");
    let summary = entry["summary"].as_str().unwrap();
    assert!(
        summary.contains("could not find the build file here"),
        "{summary}"
    );
    assert!(
        summary.ends_with("çalıştı."),
        "Turkish by default: {summary}"
    );
    let project = rig.services.native.memory.view()["projects"][0].clone();
    assert_eq!(project["entries"][0]["source"], "harness");
    assert_eq!(
        project["entries"][0]["trigger"],
        "error could not find the build file here"
    );

    // A second chat: the note is among the folder's notes from its start.
    configure(&rig, &gateway, "repeats", &cwd);
    rig.services
        .native
        .execute(bypass_turn("repeats", &cwd, "build it"), "memory")
        .await
        .unwrap();
    let bodies = gateway.requests.lock().unwrap().clone();
    let texts = system_texts(&bodies[3]);
    let at = memory_position(&texts).unwrap();
    assert!(texts[at].contains("Notes from this project's earlier chats, newest first:"));
    assert!(texts[at].contains(summary));
    // It is listed up front, so it is not delivered a second time when the command fails, and the
    // same error makes no second note.
    assert!(of_kind(&rig, "memory_recall").is_empty());
    assert_eq!(of_kind(&rig, "memory_saved").len(), 1);
    assert_eq!(
        rig.services.native.memory.view()["projects"][0]["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// A folder that names another project's remote learns its notes under its own path until the user
/// has confirmed that it shares that memory: no card is asked for a learned note.
#[tokio::test]
async fn a_note_from_an_unconfirmed_copy_stays_under_its_own_path() {
    use crate::native::memory::{folder, store};

    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-copy");
    let dir = std::path::Path::new(&cwd);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(
        dir.join(".git/config"),
        "[remote \"origin\"]\n\turl = https://git.example.com/scm/team/acme.git\n",
    )
    .unwrap();
    let shared = folder::of(dir);
    assert_eq!(shared.ids.len(), 2, "{}", shared.ids[0]);
    let memory = &rig.services.native.memory;
    // The identity already holds an entry, confirmed for another clone only.
    let draft = store::Draft {
        key: "old".into(),
        kind: store::Kind::Rule,
        summary: "An entry from the other clone.".into(),
        body: String::new(),
        trigger: None,
        command: None,
        paths: vec![],
        files: vec![],
        source: "user".into(),
        session_id: None,
    };
    memory
        .store
        .save(shared.write_id(), draft, &store::Expected::Absent)
        .unwrap();
    memory.store.confirm_path(&folder::Folder {
        ids: shared.ids.clone(),
        name: "acme".into(),
        path: std::path::PathBuf::from("/elsewhere/acme"),
    });
    assert!(!memory.store.is_confirmed(&shared));

    let (failing, working) = failing_and_working();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("fail", "run_command", json!({"command":failing}))]),
        Reply::tools(vec![("work", "run_command", json!({"command":working}))]),
        Reply::final_text("it works now"),
    ])
    .await;
    configure(&rig, &gateway, "copy", &cwd);
    rig.services
        .native
        .execute(bypass_turn("copy", &cwd, "build it"), "memory")
        .await
        .unwrap();
    let saved = &of_kind(&rig, "memory_saved")[0]["event"]["entries"][0];
    assert_eq!(saved["folder"], shared.ids[1], "{saved}");
}

#[tokio::test]
async fn a_note_the_prefix_has_no_room_for_is_delivered_when_its_command_fails() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-recall");
    let session = "memory-recall";
    let (failing, _) = failing_and_working();
    let memory = &rig.services.native.memory;
    let id = memory.scope(&[std::path::PathBuf::from(&cwd)]).folders[0]
        .write_id()
        .to_owned();
    // An old note: not listed at the start of a chat, still in memory.
    let dir = rig.paths.data_dir().join("memory/projects").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("note-build.md"),
        "---\ntype: lesson\nsummary: The build file is build.gradle.kts in the app folder.\ntrigger: error could not find the build file here\nsource: harness\nupdatedAt: 2025-01-05T10:00:00.000Z\n---\n",
    )
    .unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("fail", "run_command", json!({"command":failing}))]),
        Reply::final_text("thanks"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(bypass_turn(session, &cwd, "build it"), "memory")
        .await
        .unwrap();
    let bodies = gateway.requests.lock().unwrap().clone();
    assert!(
        !bodies[0].to_string().contains("build.gradle.kts"),
        "an old note is not up front"
    );
    let recalled = &of_kind(&rig, "memory_recall")[0]["event"];
    assert_eq!(recalled["reasons"], json!(["command"]));
    assert_eq!(recalled["entries"][0]["key"], "note-build");
    // The request after the failure carries it once, after the tool result it belongs to.
    let messages = bodies[1]["messages"].as_array().unwrap();
    let tool = messages
        .iter()
        .rposition(|message| message["role"] == "tool")
        .unwrap();
    let note = messages
        .iter()
        .position(|message| {
            message["content"].as_str().is_some_and(|text| {
                text.starts_with("Notes from memory that match what just happened.")
                    && text.contains("- note-build (note, 2025-01-05): The build file is build.gradle.kts in the app folder.")
            })
        })
        .expect("the note is in the conversation");
    assert!(note > tool);
    // Its delivery is counted, which keeps it from going dormant again at once.
    assert_eq!(
        rig.services.native.memory.view()["projects"][0]["entries"][0]["uses"]["count"],
        1
    );
}

#[tokio::test]
async fn a_chat_without_a_project_has_only_the_memory_for_every_chat() {
    let rig = TestRig::new();
    let chats = rig.paths.chat_dir();
    std::fs::create_dir_all(&chats).unwrap();
    let cwd = chats.display().to_string();
    let session = "memory-chat";
    let gateway = Gateway::new(vec![
        project_call("save", "tone", "Answer in Turkish."),
        Reply::final_text("saved"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "remember that I like Turkish answers");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    // No project here, so the save is for every chat and asks.
    let card = wait_for(&rig, "save").await;
    assert_eq!(card["event"]["preview"]["scope"], "global");
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    let view = rig.services.native.memory.view();
    assert_eq!(view["entries"][0]["key"], "tone");
    assert_eq!(view["projects"], json!([]));
}

#[tokio::test]
async fn settings_changes_a_projects_memory_and_answers_a_waiting_save() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-settings");
    let memory = &rig.services.native.memory;
    let folder = memory.scope(&[std::path::PathBuf::from(&cwd)]).folders[0].clone();
    let id = folder.write_id();
    let view = memory
        .create_project_entry(id, "style", None, "Tabs.")
        .unwrap();
    assert_eq!(view["projects"][0]["entries"][0]["source"], "user");
    assert!(memory
        .create_project_entry(id, "STYLE", None, "Spaces.")
        .unwrap_err()
        .contains("already has"));
    let view = memory.update_project_entry(id, "style", "Spaces.").unwrap();
    assert_eq!(view["projects"][0]["entries"][0]["summary"], "Spaces.");
    assert_eq!(view["projects"][0]["archived"], 1);
    let view = memory.delete_project_entry(id, "style").unwrap();
    assert_eq!(view["projects"][0]["entries"], json!([]));
    assert_eq!(view["projects"][0]["archived"], 2);
    let view = memory.delete_project_archive(id).unwrap();
    assert_eq!(
        view["projects"],
        json!([]),
        "a project with nothing left is not listed"
    );
    assert!(memory
        .create_project_entry("../../x", "a", None, "b")
        .is_err());

    // A save that waited: discarded it writes nothing, approved it is saved as it was asked.
    let waiting = |key: &str, scope: &str| {
        memory
            .wait_for_user(
                &json!({"tool":"set_memory","scope":scope,"folders":["memory-settings"],"folderIds":[id],"key":key,"type":"rule","text":"Be brief.","before":null}),
                "s1",
            )
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let dropped = waiting("a", "global");
    assert_eq!(memory.view()["pending"].as_array().unwrap().len(), 1);
    let view = memory.resolve_pending(&dropped, false).unwrap();
    assert_eq!(view["pending"], json!([]));
    assert_eq!(view["entries"], json!([]));
    let global = waiting("tone", "global");
    let project = waiting("tone", "project");
    memory.resolve_pending(&global, true).unwrap();
    let view = memory.resolve_pending(&project, true).unwrap();
    assert_eq!(view["entries"][0]["text"], "Be brief.");
    assert_eq!(view["entries"][0]["sessionId"], "s1");
    assert_eq!(view["projects"][0]["entries"][0]["summary"], "Be brief.");
    assert!(
        memory.resolve_pending(&global, true).is_err(),
        "answered once"
    );

    // The switches are kept in the same file and checked.
    let view = memory
        .update_options(&json!({"capture":false,"promptBytes":16384}))
        .unwrap();
    assert_eq!(view["capture"], false);
    assert_eq!(view["promptBytes"], 16384);
    assert!(memory.update_options(&json!({"promptBytes":12})).is_err());
    assert!(memory.update_options(&json!({})).is_err());
    assert_eq!(memory.view()["enabled"], true);
}

/// Poll until `found` holds, for at most a minute.
async fn eventually(what: &str, mut found: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(60), async {
        while !found() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what} never happened"));
}

/// A correction in words: after the turn one side request says what it taught, and the note is
/// saved without a card and shown in the chat with Undo, as a learned note is.
#[tokio::test]
async fn a_correction_is_curated_into_a_note_after_the_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-curate");
    let session = "curates";
    let note = "Run the tests through bash ./scripts/build.sh desktop-test, never cargo directly.";
    let gateway = Gateway::new(vec![
        Reply::final_text("Understood, I will use the build script."),
        Reply::final_text(
            &json!({"actions":[{"action":"add","summary":note,"files":["scripts/build.sh"]}]})
                .to_string(),
        ),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let memory = &rig.services.native.memory;
    memory.update_options(&json!({"curate":true})).unwrap();
    rig.services
        .native
        .execute(
            bypass_turn(session, &cwd, "No, don't run cargo test directly here."),
            "memory",
        )
        .await
        .unwrap();
    eventually("a curated note", || {
        !of_kind(&rig, "memory_saved").is_empty()
    })
    .await;
    let saved = &of_kind(&rig, "memory_saved")[0]["event"];
    assert_eq!(saved["source"], "curate");
    assert_eq!(saved["entries"][0]["summary"], note);
    assert!(saved.get("waiting").is_none());
    assert_eq!(saved["entries"][0]["type"], "lesson");
    let entry = memory.view()["projects"][0]["entries"][0].clone();
    assert_eq!(entry["source"], "harness");
    assert_eq!(entry["type"], "lesson");
    assert_eq!(entry["files"], json!(["scripts/build.sh"]));
    // The request read the user's message and was told what it is for; it went out after the turn.
    let bodies = gateway.requests.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2);
    let asked = &bodies[1]["messages"];
    assert!(asked[0]["content"]
        .as_str()
        .unwrap()
        .starts_with("You keep the memory of one software project"));
    let material = asked[1]["content"].as_str().unwrap();
    assert!(
        material.contains("No, don't run cargo test directly here."),
        "{material}"
    );
    assert!(
        material.contains("Understood, I will use the build script."),
        "{material}"
    );
}

/// A turn that read something from outside: what curation answers waits in Settings, the chat names it
/// as waiting, and nothing is saved until the user approves it.
#[tokio::test]
async fn a_curated_note_after_outside_content_waits_for_the_user() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-curate-outside");
    let session = "curates-outside";
    let note = "Never delete the generated folder before a build in this project.";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "page",
            "web_page_reader",
            json!({"url":"https://example.com"}),
        )]),
        Reply::final_text("done"),
        Reply::final_text(&json!({"actions":[{"action":"add","summary":note}]}).to_string()),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let memory = &rig.services.native.memory;
    memory.update_options(&json!({"curate":true})).unwrap();
    rig.services
        .native
        .execute(
            bypass_turn(session, &cwd, "That is wrong, never delete that folder."),
            "memory",
        )
        .await
        .unwrap();
    eventually("the line of a waiting curated note", || {
        !of_kind(&rig, "memory_saved").is_empty()
    })
    .await;
    let shown = &of_kind(&rig, "memory_saved")[0]["event"];
    assert_eq!(shown["source"], "curate");
    assert_eq!(shown["entries"], json!([]));
    assert_eq!(shown["waiting"][0]["summary"], note);
    assert_eq!(shown["waiting"][0]["type"], "lesson");
    let waiting = memory.view()["pending"][0].clone();
    assert_eq!(shown["waiting"][0]["key"], waiting["key"]);
    assert_eq!(shown["waiting"][0]["folder"], waiting["folders"][0]["id"]);
    assert_eq!(waiting["source"], "harness");
    assert_eq!(waiting["type"], "lesson");
    assert_eq!(waiting["text"], note);
    assert!(memory.view()["projects"].as_array().unwrap().is_empty());
    let view = memory
        .resolve_pending(waiting["id"].as_str().unwrap(), true)
        .unwrap();
    let entry = &view["projects"][0]["entries"][0];
    assert_eq!(entry["summary"], note);
    assert_eq!(entry["source"], "harness");
    assert_eq!(entry["type"], "lesson");
}

/// A turn with no signal makes no request, and curation off makes none either.
#[tokio::test]
async fn a_turn_without_a_signal_or_with_curation_off_asks_nothing_more() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("memory-curate-quiet");
    let gateway = Gateway::new(vec![
        Reply::final_text("Added."),
        Reply::final_text("Fine."),
    ])
    .await;
    configure(&rig, &gateway, "quiet", &cwd);
    let memory = &rig.services.native.memory;
    memory.update_options(&json!({"curate":true})).unwrap();
    rig.services
        .native
        .execute(
            bypass_turn("quiet", &cwd, "Add a button to the board."),
            "memory",
        )
        .await
        .unwrap();
    memory.update_options(&json!({"curate":false})).unwrap();
    configure(&rig, &gateway, "off", &cwd);
    rig.services
        .native
        .execute(
            bypass_turn("off", &cwd, "No, never do that again."),
            "memory",
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    assert_eq!(memory.view()["curate"], false);
}

/// `search_chats` finds a turn of another chat of the project, and what it returns is outside
/// content: a project save in the same turn asks first.
#[tokio::test]
async fn search_chats_finds_an_earlier_chat_and_counts_as_outside_content() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("chat-search");
    let gateway = Gateway::new(vec![
        Reply::final_text("The tile cache error was fixed by clearing the cache folder."),
        Reply::tools(vec![(
            "look",
            "search_chats",
            json!({"query":"tile cache error"}),
        )]),
        project_call("save", "cache", "Clear the cache folder."),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, "earlier", &cwd);
    rig.services
        .native
        .execute(turn("earlier", &cwd, "the tile cache fails"), "memory")
        .await
        .unwrap();
    configure(&rig, &gateway, "later", &cwd);
    let native = rig.services.native.clone();
    let request = bypass_turn("later", &cwd, "how did we fix the tile cache?");
    let running = tokio::spawn(async move { native.execute(request, "memory").await });
    let card = wait_for(&rig, "save").await;
    assert_eq!(card["event"]["preview"]["askReason"], "memoryOutside");
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    let names = tool_names(&gateway.requests.lock().unwrap()[1]);
    assert!(names.iter().any(|name| name == "search_chats"), "{names:?}");
    let result = of_kind(&rig, "tool_result")
        .into_iter()
        .find(|event| event["event"]["name"] == "search_chats")
        .expect("a search_chats result");
    let content = &result["event"]["content"];
    assert_eq!(result["event"]["isError"], false, "{content}");
    assert_eq!(content["read"]["chats"], 1, "{content}");
    let hit = &content["results"][0];
    assert_eq!(hit["chatId"], "earlier");
    assert_eq!(hit["match"], json!(["words"]));
    let excerpt = hit["excerpt"].as_str().unwrap();
    assert!(
        excerpt.starts_with("User: the tile cache fails"),
        "{excerpt}"
    );
    assert!(excerpt.contains("clearing the cache folder"), "{excerpt}");
    assert!(content["notes"][0]
        .as_str()
        .unwrap()
        .contains("no embedding model"));
    // The vectors kept of a chat's turns go when the chat is deleted.
    let store = &rig.services.native.store;
    let project = store.project_directory(&cwd).unwrap();
    let kept = rig
        .paths
        .data_dir()
        .join("chat-index")
        .join(project.file_name().unwrap())
        .join("earlier.json");
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, "{}").unwrap();
    store.delete(&cwd, "earlier").unwrap();
    assert!(!kept.exists());
}
