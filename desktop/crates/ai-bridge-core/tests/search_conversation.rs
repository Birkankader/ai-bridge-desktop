//! Conversation search, bookmarks and notes as a window meets them: through the router, the real
//! services, and transcripts and annotation files in a temporary home.

mod search_support;

use search_support::{user_line, Rig};
use serde_json::{json, Value};

fn body(answers: &[ai_bridge_core::Envelope]) -> Value {
    assert_eq!(answers.len(), 1, "{answers:?}");
    answers[0].payload.clone().expect("a payload")
}

#[tokio::test]
async fn a_search_pages_across_every_project_and_each_hit_names_its_session_and_message() {
    let rig = Rig::new();
    for (project, session, text) in [
        ("/work/alpha", "session-alpha", "alpha has the needle"),
        ("/work/beta", "session-beta", "beta has the needle too"),
        ("/work/gamma", "session-gamma", "nothing here"),
    ] {
        std::fs::write(
            rig.project_dir(project).join(format!("{session}.jsonl")),
            user_line(&format!("m-{session}"), project, text),
        )
        .unwrap();
    }

    let mut cursor: Option<String> = None;
    let mut found: Vec<Value> = Vec::new();
    for page in 0..20 {
        let mut request = json!({
            "searchId": "all", "query": "needle", "workingDir": "/work/alpha",
            "allProjects": true, "limit": 1
        });
        if let Some(cursor) = &cursor {
            request["cursor"] = json!(cursor);
        }
        let answers = rig
            .ask("main", "SEARCH_CONVERSATIONS", &format!("p{page}"), request)
            .await;
        assert_eq!(answers[0].kind, "ACK");
        let page = body(&answers);
        found.extend(page["results"].as_array().unwrap().clone());
        match page["nextCursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    let mut sessions: Vec<&str> = found
        .iter()
        .map(|r| r["sessionId"].as_str().unwrap())
        .collect();
    sessions.sort_unstable();
    assert_eq!(sessions, ["session-alpha", "session-beta"]);
    let beta = found
        .iter()
        .find(|r| r["sessionId"] == "session-beta")
        .unwrap();
    assert_eq!(beta["workingDir"], "/work/beta");
    assert_eq!(beta["messageUuid"], "m-session-beta");
    assert_eq!(beta["role"], "user");
    assert_eq!(rig.services.conversation_search.index().open_cursors(), 0);
}

#[tokio::test]
async fn searching_one_project_leaves_the_others_alone() {
    let rig = Rig::new();
    for (project, text) in [
        ("/work/alpha", "alpha needle"),
        ("/work/beta", "beta needle"),
    ] {
        std::fs::write(
            rig.project_dir(project).join("s.jsonl"),
            user_line("m", project, text),
        )
        .unwrap();
    }
    let mut results: Vec<Value> = Vec::new();
    let mut cursor: Option<String> = None;
    for page in 0..20 {
        let mut request = json!({ "searchId": "s", "query": "needle", "workingDir": "/work/beta" });
        if let Some(cursor) = &cursor {
            request["cursor"] = json!(cursor);
        }
        let answers = rig
            .ask("main", "SEARCH_CONVERSATIONS", &format!("r{page}"), request)
            .await;
        let page = body(&answers);
        results.extend(page["results"].as_array().unwrap().clone());
        match page["nextCursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["workingDir"], "/work/beta");
}

#[tokio::test]
async fn a_window_that_closes_mid_search_leaves_no_cursor_behind() {
    let rig = Rig::new();
    std::fs::write(
        rig.project_dir("/work").join("large.jsonl"),
        "x".repeat(2 * 1024 * 1024),
    )
    .unwrap();
    let answers = rig
        .ask(
            "main",
            "SEARCH_CONVERSATIONS",
            "r",
            json!({ "searchId": "s", "query": "needle", "workingDir": "/work" }),
        )
        .await;
    assert!(body(&answers)["nextCursor"].is_string());
    assert_eq!(rig.services.conversation_search.index().open_cursors(), 1);
    rig.router.disconnect("main");
    assert_eq!(rig.services.conversation_search.index().open_cursors(), 0);
}

#[tokio::test]
async fn notes_written_by_the_plugin_are_the_notes_the_desktop_app_shows() {
    let rig = Rig::new();
    // The file as the plugin wrote it: an object keyed by the JSON array of the target.
    let data = rig.paths.data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let legacy = json!({
        r#"["/work","session-a","message-a"]"#: {
            "workingDir": "/work", "sessionId": "session-a", "messageUuid": "message-a",
            "bookmarked": true, "note": "from the plugin", "updatedAt": "2026-01-02T03:04:05.000Z"
        }
    });
    std::fs::write(
        data.join("conversation-annotations.json"),
        serde_json::to_string_pretty(&legacy).unwrap() + "\n",
    )
    .unwrap();

    let listed = rig
        .ask(
            "main",
            "GET_CONVERSATION_ANNOTATIONS",
            "l",
            json!({ "workingDir": "/work", "sessionId": "session-a", "messageUuid": "message-a", "limit": 1 }),
        )
        .await;
    let page = body(&listed);
    assert_eq!(page["annotations"][0]["note"], "from the plugin");
    assert_eq!(page["nextOffset"], Value::Null);

    // A note saved now goes in the same file and the same format, next to the old one.
    let saved = rig
        .ask(
            "main",
            "SAVE_CONVERSATION_ANNOTATION",
            "s",
            json!({ "workingDir": "/work", "sessionId": "session-a", "messageUuid": "message-b",
                    "bookmarked": false, "note": "from the desktop app" }),
        )
        .await;
    assert_eq!(saved[0].kind, "ACK");
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(data.join("conversation-annotations.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(file.as_object().unwrap().len(), 2);
    assert_eq!(
        file[r#"["/work","session-a","message-a"]"#]["note"],
        "from the plugin"
    );
    assert_eq!(
        file[r#"["/work","session-a","message-b"]"#]["note"],
        "from the desktop app"
    );

    // Newest first.
    let all = rig
        .ask(
            "main",
            "GET_CONVERSATION_ANNOTATIONS",
            "a",
            json!({ "workingDir": "/work" }),
        )
        .await;
    let page = body(&all);
    let notes: Vec<String> = page["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["note"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(notes, ["from the desktop app", "from the plugin"]);
}

#[tokio::test]
async fn two_windows_saving_notes_at_once_keep_both() {
    let rig = Rig::new();
    let save = |window: &'static str, uuid: &'static str| {
        let rig = &rig;
        async move {
            rig.ask(
                window,
                "SAVE_CONVERSATION_ANNOTATION",
                uuid,
                json!({ "workingDir": "/work", "sessionId": "s", "messageUuid": uuid,
                        "bookmarked": true, "note": uuid }),
            )
            .await
        }
    };
    let (a, b, c) = tokio::join!(save("w1", "m1"), save("w2", "m2"), save("w1", "m3"));
    for answers in [&a, &b, &c] {
        assert_eq!(answers[0].kind, "ACK");
    }
    let all = rig
        .ask("w1", "GET_CONVERSATION_ANNOTATIONS", "l", json!({}))
        .await;
    assert_eq!(body(&all)["annotations"].as_array().unwrap().len(), 3);
}
