//! Workspaces as the app meets them (ARCHITECTURE section 9.4): the six requests over the real
//! router, the push to every window, and the chat driver starting the fake CLI with a workspace's
//! linked projects. Real [`Services`](ai_bridge_core::Services) over a temporary home; the CLI is
//! `fake-claude` and the rig refuses to run anything else (see `chat_support`). `git` is run for
//! `GET_GIT_STATE` in repositories made inside the test's own temp folder, and those tests do
//! nothing when it is not installed.

mod chat_support;

use ai_bridge_core::chat::EnsureParams;
use ai_bridge_core::harness::launch::AGENT_TOOLS_ENV;
use ai_bridge_core::projects::normalize_project_path;
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

// --- helpers -------------------------------------------------------------------------------------

#[tokio::test]
async fn opening_chat_without_a_folder_reuses_a_separate_working_directory() {
    let rig = Rig::new();
    let open = || ask(&rig, MessageType::OPEN_CHAT_WITHOUT_FOLDER, json!({}));
    let first = open().await;
    let path = Path::new(first["path"].as_str().unwrap());
    assert_eq!(path, rig.dir.path().join("home").join("AI Bridge Chats"));
    assert!(path.is_dir());
    let context = ask(&rig, MessageType::GET_SETTINGS, json!({"workingDir": path})).await;
    assert_eq!(context["chatWithoutFolder"], true);
    assert_eq!(context["chatDir"], first["path"]);
    let elsewhere = folder(&rig, "proj");
    let project = ask(
        &rig,
        MessageType::GET_SETTINGS,
        json!({"workingDir": elsewhere}),
    )
    .await;
    assert_eq!(project["chatDir"], first["path"]);
    assert_eq!(project.get("chatWithoutFolder"), None);
    assert_eq!(project.get("projectError"), None);
    let missing = ask(
        &rig,
        MessageType::GET_SETTINGS,
        json!({"workingDir": rig.dir.path().join("missing")}),
    )
    .await;
    assert!(missing["projectError"].is_string());
    assert!(missing["settings"].get("projectError").is_none());
    let note = path.join("note");
    std::fs::write(&note, "keep").unwrap();
    assert_eq!(open().await["path"], first["path"]);
    assert_eq!(std::fs::read_to_string(note).unwrap(), "keep");
}

/// An existing folder under the rig's temp directory, as the path a window would send.
fn folder(rig: &Rig, name: &str) -> String {
    let dir = rig.dir.path().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

/// A request from window `w1`, answered with the body of its `ACK` (or `ERROR`).
async fn ask(rig: &Rig, kind: MessageType, payload: Value) -> Value {
    rig.request("w1", kind, payload).await.payload()
}

async fn create_workspace(rig: &Rig, name: &str, main: &str, linked: &[&str]) -> Value {
    let answer = ask(
        rig,
        MessageType::CREATE_WORKSPACE,
        json!({ "name": name, "mainProject": main, "linkedProjects": linked }),
    )
    .await;
    assert_eq!(answer["status"], "ok", "{answer}");
    answer["workspace"].clone()
}

async fn stored_sessions(rig: &Rig) -> Value {
    ask(rig, MessageType::GET_WORKSPACES, json!({})).await["sessions"].clone()
}

/// The bodies of the `WORKSPACES_UPDATED` pushes window `w1` has had, oldest first.
fn pushes(rig: &Rig) -> Vec<Value> {
    rig.recorder.payloads("w1", MessageType::WORKSPACES_UPDATED)
}

fn workspaces_file(rig: &Rig) -> std::path::PathBuf {
    rig.paths.data_dir().join("workspaces.json")
}

fn has_pair(argv: &[String], flag: &str, value: &str) -> bool {
    argv.iter()
        .position(|a| a == flag)
        .is_some_and(|i| argv.get(i + 1).map(String::as_str) == Some(value))
}

/// The directories after each `--add-dir`, in the order they were given.
fn add_dirs(argv: &[String]) -> Vec<String> {
    argv.windows(2)
        .filter(|pair| pair[0] == "--add-dir")
        .map(|pair| pair[1].clone())
        .collect()
}

const LINKED_CLAUDE_MD: &str = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";

/// A CLI that starts, takes `turns` messages and answers each, then stays alive.
fn turns(count: usize) -> Vec<Value> {
    let mut steps = vec![init()];
    for _ in 0..count {
        steps.extend(turn("ok"));
    }
    steps.push(sleeping());
    steps
}

/// Wait until `window` has seen `count` finished turns and the queue is empty.
async fn wait_for_results(rig: &Rig, count: usize) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let seen = rig
            .recorder
            .cli_events("w1")
            .iter()
            .filter(|e| e.contains(r#""type":"result""#))
            .count();
        if seen >= count {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "only {seen} of {count} turns ended"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    rig.wait_for_idle_queue().await;
}

/// A transcript the session list can title and order.
fn write_session(rig: &Rig, project: &Project, id: &str, title: &str, last: &str) {
    let dir = rig
        .home
        .join(".claude")
        .join("projects")
        .join(normalize_project_path(&project.path()));
    std::fs::create_dir_all(&dir).unwrap();
    // Every line names the folder it was made in, as Claude's do: deleting a project removes only
    // the chats made in it.
    let cwd = project.path();
    let lines = [
        json!({ "uuid": "u1", "parentUuid": null, "type": "user", "timestamp": "2025-01-01T00:00:00Z",
            "cwd": cwd, "message": { "content": [{ "type": "text", "text": title }] } }),
        json!({ "uuid": "a1", "parentUuid": "u1", "type": "assistant", "timestamp": last,
            "cwd": cwd, "message": { "content": [{ "type": "text", "text": "reply" }] } }),
    ];
    std::fs::write(
        dir.join(format!("{id}.jsonl")),
        lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
}

fn listed(answer: &Value) -> Vec<String> {
    answer["sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("no sessions in {answer}"))
        .iter()
        .map(|s| s["sessionId"].as_str().unwrap().to_owned())
        .collect()
}

// --- the six requests ----------------------------------------------------------------------------

#[tokio::test]
async fn a_fresh_home_has_no_workspaces_and_asking_creates_no_file() {
    let rig = Rig::new();
    let answer = ask(&rig, MessageType::GET_WORKSPACES, json!({})).await;
    assert_eq!(
        answer,
        json!({ "requestId": "req-1", "status": "ok", "workspaces": [], "sessions": {} })
    );
    assert!(!workspaces_file(&rig).exists());
}

#[tokio::test]
async fn create_update_and_delete_answer_and_every_window_hears_of_each_change() {
    let rig = Rig::new();
    let (main, lib, other) = (
        folder(&rig, "main"),
        folder(&rig, "lib"),
        folder(&rig, "other"),
    );

    let created = ask(
        &rig,
        MessageType::CREATE_WORKSPACE,
        json!({ "name": " AI Bridge ve site ", "mainProject": main, "linkedProjects": [lib, lib] }),
    )
    .await;
    assert_eq!(created["status"], "ok");
    let workspace = created["workspace"].clone();
    let id = workspace["id"].as_str().unwrap().to_owned();
    assert_eq!(workspace["name"], "AI Bridge ve site");
    assert_eq!(workspace["mainProject"], json!(main));
    assert_eq!(
        workspace["linkedProjects"],
        json!([lib]),
        "duplicates dropped"
    );
    assert_eq!(workspace["readLinkedClaudeMd"], true, "on unless said off");
    assert_eq!(workspace["hidden"], false);
    assert!(workspace["createdAt"].as_str().unwrap().ends_with('Z'));

    let updated = ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "name": "Renamed", "linkedProjects": [other, lib], "readLinkedClaudeMd": false }),
    )
    .await;
    assert_eq!(updated["status"], "ok");
    assert_eq!(updated["workspace"]["name"], "Renamed");
    assert_eq!(updated["workspace"]["linkedProjects"], json!([other, lib]));
    assert_eq!(updated["workspace"]["readLinkedClaudeMd"], false);
    assert_eq!(updated["workspace"]["mainProject"], json!(main));

    let listed = ask(&rig, MessageType::GET_WORKSPACES, json!({})).await;
    assert_eq!(listed["workspaces"], json!([updated["workspace"]]));

    let deleted = ask(&rig, MessageType::DELETE_WORKSPACE, json!({ "id": id })).await;
    assert_eq!(
        deleted,
        json!({ "requestId": deleted["requestId"], "status": "ok" })
    );
    assert_eq!(
        ask(&rig, MessageType::GET_WORKSPACES, json!({})).await["workspaces"],
        json!([])
    );

    // One broadcast per change, with the shape of GET_WORKSPACES, to windows that asked nothing.
    let seen = pushes(&rig);
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0]["workspaces"], json!([workspace]));
    assert_eq!(seen[1]["workspaces"], json!([updated["workspace"]]));
    assert_eq!(seen[2], json!({ "workspaces": [], "sessions": {} }));
    for entry in rig
        .recorder
        .entries()
        .iter()
        .filter(|e| e.kind() == "WORKSPACES_UPDATED")
    {
        assert_eq!(entry.window, None, "to all windows, not to the asker");
    }
    assert_eq!(
        rig.recorder
            .count("another-window", MessageType::WORKSPACES_UPDATED),
        3
    );
}

#[tokio::test]
async fn a_request_that_cannot_be_done_is_an_error_ack_and_changes_nothing() {
    let rig = Rig::new();
    let main = folder(&rig, "main");
    let missing = rig
        .dir
        .path()
        .join("nowhere")
        .to_string_lossy()
        .into_owned();
    let made = create_workspace(&rig, "W", &main, &[]).await;
    let id = made["id"].clone();
    let file = std::fs::read_to_string(workspaces_file(&rig)).unwrap();
    let pushes_before = pushes(&rig).len();

    let cases: Vec<(MessageType, Value, &str)> = vec![
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "  ", "mainProject": main, "linkedProjects": [] }),
            "The environment needs a name.",
        ),
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "n", "mainProject": missing, "linkedProjects": [] }),
            "The main project is not an existing folder",
        ),
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "n", "mainProject": main, "linkedProjects": [missing] }),
            "A linked project is not an existing folder",
        ),
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "n", "mainProject": main, "linkedProjects": [main] }),
            "The main project cannot also be a linked project.",
        ),
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "n", "mainProject": main, "linkedProjects": "not a list" }),
            "linkedProjects must be a list of folder paths.",
        ),
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "n", "mainProject": main, "linkedProjects": [3] }),
            "linkedProjects must be a list of folder paths.",
        ),
        (
            MessageType::UPDATE_WORKSPACE,
            json!({ "id": "ghost", "name": "n" }),
            "This environment no longer exists.",
        ),
        (
            MessageType::UPDATE_WORKSPACE,
            json!({ "id": id, "mainProject": missing }),
            "The main project of an environment cannot change",
        ),
        (
            MessageType::UPDATE_WORKSPACE,
            json!({ "id": id, "name": "" }),
            "The environment needs a name.",
        ),
        (MessageType::UPDATE_WORKSPACE, json!({}), "id is required."),
        (MessageType::DELETE_WORKSPACE, json!({}), "id is required."),
        (
            MessageType::LINK_PROJECT,
            json!({ "sessionId": "s" }),
            "sessionId, workingDir and project are required.",
        ),
        (
            MessageType::LINK_PROJECT,
            json!({ "sessionId": "s", "workingDir": main, "project": missing }),
            "The project to link is not an existing folder",
        ),
        (
            MessageType::GET_GIT_STATE,
            json!({}),
            "workingDir is required.",
        ),
    ];
    for (kind, payload, expected) in cases {
        let entry = rig.request("w1", kind, payload.clone()).await;
        // `ACK { status: "error", error }`, which is what the webview reads - not an `ERROR`.
        assert_eq!(entry.kind(), "ACK", "{kind} {payload}");
        let body = entry.payload();
        assert_eq!(body["status"], "error", "{kind} {payload}");
        assert!(
            body["error"].as_str().unwrap().starts_with(expected),
            "{kind} {payload}: {body}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(workspaces_file(&rig)).unwrap(),
        file,
        "none of it reached the file"
    );
    assert_eq!(pushes(&rig).len(), pushes_before, "and nobody was told");
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_never_overwritten_by_any_request() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(1));
    let lib = folder(&rig, "lib");
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    std::fs::write(workspaces_file(&rig), "{broken").unwrap();

    // Reading it shows nothing.
    let answer = ask(&rig, MessageType::GET_WORKSPACES, json!({})).await;
    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["workspaces"], json!([]));
    assert_eq!(answer["sessions"], json!({}));

    // Writing it is refused, whichever request asks.
    for (kind, payload) in [
        (
            MessageType::CREATE_WORKSPACE,
            json!({ "name": "n", "mainProject": project.path(), "linkedProjects": [] }),
        ),
        (
            MessageType::LINK_PROJECT,
            json!({ "sessionId": "s", "workingDir": project.path(), "project": lib }),
        ),
        (MessageType::DELETE_WORKSPACE, json!({ "id": "w" })),
    ] {
        let answer = ask(&rig, kind, payload).await;
        assert_eq!(answer["status"], "error", "{kind}");
        assert!(
            answer["error"]
                .as_str()
                .unwrap()
                .contains("refusing to overwrite"),
            "{kind}: {answer}"
        );
    }

    // A chat that names a workspace cannot be mapped to it, so it is not started without it.
    let sent = rig
        .send_message(
            "w1",
            &project,
            "sess-x",
            "hi",
            json!({ "workspaceId": "any" }),
        )
        .await;
    assert_eq!(sent.kind(), "ERROR");
    assert!(sent.payload()["error"]
        .as_str()
        .unwrap()
        .contains("refusing to overwrite"));
    assert!(project.records().is_empty(), "no CLI was started");

    assert_eq!(
        std::fs::read_to_string(workspaces_file(&rig)).unwrap(),
        "{broken"
    );
    assert!(pushes(&rig).is_empty());
}

// --- LINK_PROJECT --------------------------------------------------------------------------------

#[tokio::test]
async fn link_project_makes_a_hidden_workspace_for_a_plain_chat_and_a_visible_one_when_saved() {
    let rig = Rig::new();
    let (main, site, docs) = (
        folder(&rig, "ai-bridge"),
        folder(&rig, "personel-website"),
        folder(&rig, "docs"),
    );

    let hidden = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "s1", "workingDir": main, "project": site }),
    )
    .await;
    assert_eq!(hidden["status"], "ok");
    assert_eq!(hidden["workspace"]["hidden"], true);
    assert_eq!(hidden["workspace"]["mainProject"], json!(main));
    assert_eq!(hidden["workspace"]["linkedProjects"], json!([site]));
    assert_eq!(hidden["workspace"]["name"], "ai-bridge + personel-website");
    // The chat is in it, and the windows have been told (the hidden workspace included).
    assert_eq!(
        stored_sessions(&rig).await,
        json!({ "s1": hidden["workspace"]["id"] })
    );
    assert_eq!(
        pushes(&rig).last().unwrap()["workspaces"],
        json!([hidden["workspace"]])
    );

    // Saved at once: visible, named as asked.
    let saved = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "s2", "workingDir": main, "project": site,
            "saveAsWorkspace": true, "name": "AI Bridge ve site" }),
    )
    .await;
    assert_eq!(saved["workspace"]["hidden"], false);
    assert_eq!(saved["workspace"]["name"], "AI Bridge ve site");
    assert_ne!(saved["workspace"]["id"], hidden["workspace"]["id"]);

    // A chat that is already in a workspace gets the project added to that workspace.
    let more = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "s2", "workingDir": main, "project": docs }),
    )
    .await;
    assert_eq!(more["workspace"]["id"], saved["workspace"]["id"]);
    assert_eq!(more["workspace"]["linkedProjects"], json!([site, docs]));
    assert_eq!(more["workspace"]["hidden"], false);

    // Saving the hidden one makes it visible under the name; its chat keeps its place.
    let promoted = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "s1", "workingDir": main, "project": docs,
            "saveAsWorkspace": true, "name": "Promoted" }),
    )
    .await;
    assert_eq!(promoted["workspace"]["id"], hidden["workspace"]["id"]);
    assert_eq!(promoted["workspace"]["hidden"], false);
    assert_eq!(promoted["workspace"]["name"], "Promoted");
    assert_eq!(promoted["workspace"]["linkedProjects"], json!([site, docs]));
    let sessions = stored_sessions(&rig).await;
    assert_eq!(sessions["s1"], promoted["workspace"]["id"]);
    assert_eq!(sessions["s2"], saved["workspace"]["id"]);

    // And a project cannot be linked to itself.
    let refused = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "s3", "workingDir": main, "project": main }),
    )
    .await;
    assert_eq!(refused["status"], "error");
}

// --- the CLI's arguments and environment ---------------------------------------------------------

#[tokio::test]
async fn a_workspace_chat_starts_its_cli_in_the_main_project_with_an_add_dir_per_linked_project() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(1));
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let workspace = create_workspace(&rig, "Three", &project.path(), &[&gamma, &beta]).await;
    let id = workspace["id"].as_str().unwrap();

    rig.send_message(
        "w1",
        &project,
        "sess-ws",
        "hello",
        json!({ "workspaceId": id, "inputMode": "plan", "model": "opus" }),
    )
    .await;
    rig.wait_for_starts(&project, 1).await;

    let argv = project.argv(0);
    // In the workspace's order, one flag each - `claude --add-dir C --add-dir B`.
    assert_eq!(add_dirs(&argv), [gamma.clone(), beta.clone()]);
    assert!(
        has_pair(&argv, "--add-dir", &gamma),
        "the first flag is the first project"
    );
    // After the flags the argv builder produces, not among them.
    let first_dir = argv.iter().position(|a| a == "--add-dir").unwrap();
    for flag in ["--session-id", "--permission-mode", "--model", "--settings"] {
        let at = argv.iter().position(|a| a == flag).unwrap();
        assert!(at < first_dir, "{flag} comes before --add-dir: {argv:?}");
    }
    assert!(has_pair(&argv, "--session-id", "sess-ws"));
    // CLAUDE.md of the linked projects is read, and the chat still runs in the main project.
    assert_eq!(project.env(0, LINKED_CLAUDE_MD).as_deref(), Some("1"));
    let cwd = project.records()[0]["cwd"].as_str().unwrap().to_owned();
    assert_eq!(
        Path::new(&cwd).file_name(),
        Path::new(&project.path()).file_name()
    );

    // The first send mapped the chat, and the windows were told.
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-ws": id }));
    assert_eq!(
        pushes(&rig).last().unwrap()["sessions"],
        json!({ "sess-ws": id })
    );
    wait_for_results(&rig, 1).await;
}

#[tokio::test]
async fn the_switch_decides_whether_the_linked_claude_md_is_read() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(1));
    let beta = folder(&rig, "beta");
    let off = ask(
        &rig,
        MessageType::CREATE_WORKSPACE,
        json!({ "name": "Off", "mainProject": project.path(), "linkedProjects": [beta],
            "readLinkedClaudeMd": false }),
    )
    .await["workspace"]
        .clone();

    rig.send_message(
        "w1",
        &project,
        "sess-off",
        "hello",
        json!({ "workspaceId": off["id"] }),
    )
    .await;
    rig.wait_for_starts(&project, 1).await;
    assert_eq!(add_dirs(&project.argv(0)), [beta]);
    assert_eq!(project.env(0, LINKED_CLAUDE_MD), None);
    wait_for_results(&rig, 1).await;
}

#[tokio::test]
async fn a_plain_chat_and_a_chat_naming_a_workspace_that_is_not_its_own_get_nothing_extra() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(1));
    let elsewhere = rig.project("elsewhere", &turns(1));
    let gamma = folder(&rig, "gamma");
    let rooted_elsewhere = create_workspace(&rig, "Elsewhere", &elsewhere.path(), &[&gamma]).await;

    // No workspace: the argv of a project chat, as it always was.
    rig.send_message("w1", &project, "sess-plain", "hello", json!({}))
        .await;
    rig.wait_for_starts(&project, 1).await;
    assert!(add_dirs(&project.argv(0)).is_empty());
    assert_eq!(project.env(0, LINKED_CLAUDE_MD), None);
    wait_for_results(&rig, 1).await;

    // A workspace that does not exist, and one whose main project is another folder: not mapped,
    // not applied; the chat runs as a project chat.
    for (session, named) in [
        ("sess-ghost", json!("ghost")),
        ("sess-wrong", rooted_elsewhere["id"].clone()),
    ] {
        let project = rig.project(&format!("p-{session}"), &turns(1));
        rig.send_message(
            "w1",
            &project,
            session,
            "hello",
            json!({ "workspaceId": named }),
        )
        .await;
        rig.wait_for_starts(&project, 1).await;
        assert!(add_dirs(&project.argv(0)).is_empty(), "{session}");
        assert_eq!(project.env(0, LINKED_CLAUDE_MD), None, "{session}");
    }
    assert_eq!(stored_sessions(&rig).await, json!({}));
}

#[tokio::test]
async fn the_stored_mapping_wins_over_the_workspace_a_later_send_names() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(3));
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let first = create_workspace(&rig, "First", &project.path(), &[&beta]).await;
    let second = create_workspace(&rig, "Second", &project.path(), &[&gamma]).await;
    let (first_id, second_id) = (
        first["id"].as_str().unwrap(),
        second["id"].as_str().unwrap(),
    );

    rig.send_message(
        "w1",
        &project,
        "sess-a",
        "one",
        json!({ "workspaceId": first_id }),
    )
    .await;
    wait_for_results(&rig, 1).await;
    // The same chat names the other workspace: it stays where it is, and its CLI is kept.
    rig.send_message(
        "w1",
        &project,
        "sess-a",
        "two",
        json!({ "workspaceId": second_id }),
    )
    .await;
    wait_for_results(&rig, 2).await;
    // No workspace named at all (a window that lost track): the same.
    rig.send_message("w1", &project, "sess-a", "three", json!({}))
        .await;
    wait_for_results(&rig, 3).await;

    assert_eq!(project.records().len(), 1, "never restarted");
    assert_eq!(add_dirs(&project.argv(0)), [beta]);
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-a": first_id }));
}

#[tokio::test]
async fn linking_a_project_restarts_the_cli_at_the_next_message_with_resume_and_the_new_list() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(2));
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let id = workspace["id"].as_str().unwrap();

    rig.send_message(
        "w1",
        &project,
        "sess-link",
        "one",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 1).await;
    assert_eq!(add_dirs(&project.argv(0)), [beta.clone()]);
    assert!(has_pair(&project.argv(0), "--session-id", "sess-link"));

    let linked = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-link", "workingDir": project.path(), "project": gamma }),
    )
    .await;
    assert_eq!(linked["status"], "ok");
    assert_eq!(
        linked["workspace"]["id"], id,
        "added to the chat's own workspace"
    );
    assert_eq!(linked["workspace"]["linkedProjects"], json!([beta, gamma]));

    // Nothing restarts by itself: the running CLI is simply out of date.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(project.records().len(), 1);
    assert!(is_alive(project.pid(0)));

    // The next message does it, the way a changed permission mode does.
    rig.send_message(
        "w1",
        &project,
        "sess-link",
        "two",
        json!({ "workspaceId": id }),
    )
    .await;
    rig.wait_for_starts(&project, 2).await;
    wait_for_results(&rig, 2).await;
    let argv = project.argv(1);
    assert!(has_pair(&argv, "--resume", "sess-link"), "{argv:?}");
    assert!(!argv.contains(&"--session-id".to_owned()));
    assert_eq!(add_dirs(&argv), [beta, gamma]);
    assert_eq!(project.env(1, LINKED_CLAUDE_MD).as_deref(), Some("1"));
    wait_until_gone_async(project.pid(0)).await;
    // The swap was ours: no error and no end of stream between the two CLIs, and the second prompt
    // reached the second CLI only.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.recorder.count("w1", MessageType::STREAM_END), 0);
    assert_eq!(project.stdin_log().len(), 2);
}

#[tokio::test]
async fn linking_from_a_plain_chat_restarts_it_with_resume_and_the_project_added() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(2));
    let site = folder(&rig, "site");

    rig.send_message("w1", &project, "sess-plain", "one", json!({}))
        .await;
    wait_for_results(&rig, 1).await;
    assert!(add_dirs(&project.argv(0)).is_empty());

    let linked = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-plain", "workingDir": project.path(), "project": site }),
    )
    .await;
    assert_eq!(linked["workspace"]["hidden"], true);

    // The window does not name a workspace: it was a plain chat when it sent. The mapping that
    // LINK_PROJECT stored is what the CLI is started from.
    rig.send_message("w1", &project, "sess-plain", "two", json!({}))
        .await;
    rig.wait_for_starts(&project, 2).await;
    wait_for_results(&rig, 2).await;
    let argv = project.argv(1);
    assert!(has_pair(&argv, "--resume", "sess-plain"), "{argv:?}");
    assert_eq!(add_dirs(&argv), [site]);
    assert_eq!(project.env(1, LINKED_CLAUDE_MD).as_deref(), Some("1"));
    wait_until_gone_async(project.pid(0)).await;
}

#[tokio::test]
async fn a_changed_list_or_switch_restarts_the_cli_and_a_rename_does_not() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(4));
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta, &gamma]).await;
    let id = workspace["id"].as_str().unwrap();
    let send = |text: &'static str| {
        rig.send_message(
            "w1",
            &project,
            "sess-up",
            text,
            json!({ "workspaceId": id }),
        )
    };

    send("one").await;
    wait_for_results(&rig, 1).await;

    // A rename changes nothing about how the CLI was launched.
    let renamed = ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "name": "Renamed" }),
    )
    .await;
    assert_eq!(renamed["status"], "ok");
    send("two").await;
    wait_for_results(&rig, 2).await;
    assert_eq!(project.records().len(), 1);

    // The order of the list is the order of the flags: a new order is a new launch.
    ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "linkedProjects": [gamma, beta] }),
    )
    .await;
    send("three").await;
    rig.wait_for_starts(&project, 2).await;
    wait_for_results(&rig, 3).await;
    assert!(has_pair(&project.argv(1), "--resume", "sess-up"));
    assert_eq!(add_dirs(&project.argv(1)), [gamma.clone(), beta.clone()]);
    assert_eq!(project.env(1, LINKED_CLAUDE_MD).as_deref(), Some("1"));

    // So is the switch.
    ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "readLinkedClaudeMd": false }),
    )
    .await;
    send("four").await;
    rig.wait_for_starts(&project, 3).await;
    wait_for_results(&rig, 4).await;
    assert!(has_pair(&project.argv(2), "--resume", "sess-up"));
    assert_eq!(add_dirs(&project.argv(2)), [gamma, beta]);
    assert_eq!(project.env(2, LINKED_CLAUDE_MD), None);
}

#[tokio::test]
async fn deleting_a_workspace_takes_its_chats_back_to_a_plain_project_chat() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(2));
    let beta = folder(&rig, "beta");
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let id = workspace["id"].as_str().unwrap();

    rig.send_message(
        "w1",
        &project,
        "sess-del",
        "one",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 1).await;
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-del": id }));

    let deleted = ask(&rig, MessageType::DELETE_WORKSPACE, json!({ "id": id })).await;
    assert_eq!(deleted["status"], "ok");
    assert_eq!(stored_sessions(&rig).await, json!({}));

    // The window may still name it; there is nothing to map to, and the CLI that has the projects
    // is out of date.
    rig.send_message(
        "w1",
        &project,
        "sess-del",
        "two",
        json!({ "workspaceId": id }),
    )
    .await;
    rig.wait_for_starts(&project, 2).await;
    wait_for_results(&rig, 2).await;
    let argv = project.argv(1);
    assert!(has_pair(&argv, "--resume", "sess-del"));
    assert!(add_dirs(&argv).is_empty());
    assert_eq!(project.env(1, LINKED_CLAUDE_MD), None);
}

#[tokio::test]
async fn a_prewarmed_cli_of_a_workspace_chat_has_the_projects_and_the_send_reuses_it() {
    let rig = Rig::new();
    rig.connect("w1");
    let project = rig.project("alpha", &turns(1));
    let beta = folder(&rig, "beta");
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let id = workspace["id"].as_str().unwrap();

    let ack = rig
        .request(
            "w1",
            MessageType::PREWARM_SESSION,
            json!({ "sessionId": "sess-warm", "workingDir": project.path(), "workspaceId": id }),
        )
        .await;
    assert_eq!(ack.kind(), "ACK");
    rig.wait_for_starts(&project, 1).await;
    assert_eq!(add_dirs(&project.argv(0)), [beta]);
    assert_eq!(project.env(0, LINKED_CLAUDE_MD).as_deref(), Some("1"));
    // A warm-up maps nothing: only a send does.
    assert_eq!(stored_sessions(&rig).await, json!({}));

    rig.send_message(
        "w1",
        &project,
        "sess-warm",
        "hello",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 1).await;
    assert_eq!(
        project.records().len(),
        1,
        "the warm CLI was the one that answered"
    );
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-warm": id }));
}

#[tokio::test]
async fn creating_a_session_in_a_workspace_is_acknowledged_and_maps_nothing() {
    let rig = Rig::new();
    let main = folder(&rig, "main");
    let workspace = create_workspace(&rig, "W", &main, &[]).await;
    let ack = ask(
        &rig,
        MessageType::CREATE_SESSION,
        json!({ "workspaceId": workspace["id"] }),
    )
    .await;
    assert_eq!(ack, json!({ "requestId": ack["requestId"] }));
    assert_eq!(stored_sessions(&rig).await, json!({}));
}

/// A rig whose chats run on the OpenCode harness behind the ACP bridge. The helper program that
/// stands in for the bridge is the fake CLI, which records what it was started with.
fn harness_rig() -> Rig {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var(AGENT_TOOLS_ENV, FAKE_CLAUDE));
    let rig = Rig::new();
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, harnessPaths: {{ opencode: {} }}, harness: \"opencode\" }};\n",
            json!(FAKE_CLAUDE),
            json!(FAKE_CLAUDE),
        ),
    )
    .unwrap();
    rig
}

#[tokio::test]
async fn a_harness_chat_of_a_workspace_is_handed_the_same_list() {
    let rig = harness_rig();
    let project = rig.project("alpha", &[init(), sleeping()]);
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-h", "workingDir": project.path(), "project": beta }),
    )
    .await;
    ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-h", "workingDir": project.path(), "project": gamma }),
    )
    .await;

    rig.assert_fake_cli(Some(&project.path())).await;
    let started = rig
        .services
        .chat
        .ensure_claude_process(EnsureParams::new(&project.path(), "sess-h").connection("w1"))
        .await;
    assert_eq!(started, Ok(true));
    rig.wait_for_starts(&project, 1).await;

    let argv = project.argv(0);
    assert_eq!(argv[..3], ["acp-bridge", "--harness", "opencode"]);
    // The bridge takes the CLI's flags as they are, so the list rides along (and is ignored by
    // the harness that has no use for it).
    assert_eq!(add_dirs(&argv), [beta, gamma]);
    assert_eq!(project.env(0, LINKED_CLAUDE_MD).as_deref(), Some("1"));
}

// --- the session list ----------------------------------------------------------------------------

#[tokio::test]
async fn workspace_chats_are_listed_under_the_workspace_and_hidden_ones_stay_with_the_project() {
    let rig = Rig::new();
    let project = rig.project("alpha", &[]);
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    for (id, title, last) in [
        ("s-plain", "A plain chat", "2025-01-04T00:00:00Z"),
        ("s-visible", "In the workspace", "2025-01-03T00:00:00Z"),
        ("s-hidden", "Linked on the way", "2025-01-02T00:00:00Z"),
        ("s-second", "In the other workspace", "2025-01-01T00:00:00Z"),
    ] {
        write_session(&rig, &project, id, title, last);
    }
    let before = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path() }),
    )
    .await;
    assert_eq!(
        listed(&before),
        ["s-plain", "s-visible", "s-hidden", "s-second"]
    );
    let visible_entry = before["sessions"][1].clone();

    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let second = create_workspace(&rig, "Second", &project.path(), &[&gamma]).await;
    let (id, second_id) = (
        workspace["id"].as_str().unwrap(),
        second["id"].as_str().unwrap(),
    );
    // s-visible and s-second are mapped by a send; s-hidden by linking from a plain chat.
    let services = &rig.services;
    assert!(services
        .workspaces
        .map_session("s-visible", id, &project.path())
        .await
        .unwrap());
    assert!(services
        .workspaces
        .map_session("s-second", second_id, &project.path())
        .await
        .unwrap());
    ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "s-hidden", "workingDir": project.path(), "project": beta }),
    )
    .await;

    // The project lists what is not in a visible workspace, hidden ones included.
    let project_list = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "includeNested": true }),
    )
    .await;
    assert_eq!(listed(&project_list), ["s-plain", "s-hidden"]);
    assert_eq!(project_list["total"], 2);

    // A workspace lists its own chats, entry for entry as they were.
    let in_workspace = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "workspaceId": id }),
    )
    .await;
    assert_eq!(listed(&in_workspace), ["s-visible"]);
    assert_eq!(in_workspace["sessions"][0], visible_entry);
    assert_eq!(in_workspace["total"], 1);
    // The webview asks with `includeNested: false` next to the workspace.
    let flat = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "workspaceId": id, "includeNested": false }),
    )
    .await;
    assert_eq!(listed(&flat), ["s-visible"]);
    assert_eq!(flat["sessions"][0], visible_entry);
    let in_second = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "workspaceId": second_id, "includeNested": true }),
    )
    .await;
    assert_eq!(listed(&in_second), ["s-second"]);

    // Paging counts what is listed, not what the project holds.
    let page = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "limit": 1 }),
    )
    .await;
    assert_eq!(listed(&page), ["s-plain"]);
    assert_eq!(page["total"], 2);
    assert_eq!(page["hasMore"], true);
    let rest = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "limit": 1, "offset": page["nextOffset"] }),
    )
    .await;
    assert_eq!(listed(&rest), ["s-hidden"]);
    assert_eq!(rest["hasMore"], false);

    // Deleting the workspace puts its chats back where the project lists them.
    ask(&rig, MessageType::DELETE_WORKSPACE, json!({ "id": id })).await;
    let again = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path() }),
    )
    .await;
    assert_eq!(listed(&again), ["s-plain", "s-visible", "s-hidden"]);
}

#[tokio::test]
async fn a_workspace_listing_needs_the_workspace_and_its_main_project() {
    let rig = Rig::new();
    let project = rig.project("alpha", &[]);
    let beta = folder(&rig, "beta");
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let id = workspace["id"].as_str().unwrap();

    let linked_project = rig
        .request(
            "w1",
            MessageType::GET_SESSIONS,
            json!({ "workingDir": beta, "workspaceId": id }),
        )
        .await;
    assert_eq!(linked_project.kind(), "ERROR");
    assert!(linked_project.payload()["error"]
        .as_str()
        .unwrap()
        .contains("main project of the workspace"));
    let unknown = rig
        .request(
            "w1",
            MessageType::GET_SESSIONS,
            json!({ "workingDir": project.path(), "workspaceId": "ghost" }),
        )
        .await;
    assert_eq!(unknown.kind(), "ERROR");
    assert!(unknown.payload()["error"]
        .as_str()
        .unwrap()
        .contains("was not found"));
}

#[tokio::test]
async fn deleting_a_chat_drops_its_place_in_the_workspace_and_a_branch_of_it_takes_its_place() {
    let rig = Rig::new();
    let project = rig.project("alpha", &[]);
    let beta = folder(&rig, "beta");
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let id = workspace["id"].as_str().unwrap();
    // A chat with two sends, so there is something to branch from.
    let dir = rig
        .home
        .join(".claude")
        .join("projects")
        .join(normalize_project_path(&project.path()));
    std::fs::create_dir_all(&dir).unwrap();
    let entries = [
        json!({ "type": "user", "uuid": "u1", "message": { "role": "user", "content": "first" } }),
        json!({ "type": "assistant", "uuid": "a1", "parentUuid": "u1",
            "message": { "role": "assistant", "content": [{ "type": "text", "text": "ok" }] } }),
        json!({ "type": "user", "uuid": "u2", "parentUuid": "a1", "message": { "role": "user", "content": "second" } }),
    ];
    std::fs::write(
        dir.join("sess-w.jsonl"),
        entries
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();
    rig.services
        .workspaces
        .map_session("sess-w", id, &project.path())
        .await
        .unwrap();

    let forked = ask(
        &rig,
        MessageType::FORK_SESSION,
        json!({ "sessionId": "sess-w", "sendUuid": "u2", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(forked["status"], "ok", "{forked}");
    let branch = forked["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(
        stored_sessions(&rig).await,
        json!({ "sess-w": id, branch.as_str(): id })
    );

    let deleted = ask(
        &rig,
        MessageType::DELETE_SESSION,
        json!({ "sessionId": "sess-w", "workingDir": project.path() }),
    )
    .await;
    assert_eq!(deleted["status"], "ok", "{deleted}");
    assert_eq!(stored_sessions(&rig).await, json!({ branch.as_str(): id }));
    assert_eq!(
        pushes(&rig).last().unwrap()["sessions"],
        json!({ branch.as_str(): id }),
        "the windows were told"
    );
}

#[tokio::test]
async fn a_linked_folder_that_is_gone_is_skipped_at_launch_and_comes_back_with_a_restart() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(3));
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta, &gamma]).await;
    let id = workspace["id"].as_str().unwrap();
    let send = |text: &'static str| {
        rig.send_message(
            "w1",
            &project,
            "sess-gone",
            text,
            json!({ "workspaceId": id }),
        )
    };

    // The folder is gone before the chat's first launch: no flag for it.
    std::fs::remove_dir_all(&gamma).unwrap();
    send("one").await;
    wait_for_results(&rig, 1).await;
    assert_eq!(add_dirs(&project.argv(0)), [beta.clone()]);
    // It is only skipped: the workspace still lists it.
    let listed = ask(&rig, MessageType::GET_WORKSPACES, json!({})).await;
    assert_eq!(
        listed["workspaces"][0]["linkedProjects"],
        json!([beta, gamma])
    );

    // It comes back (the drive is mounted again): the next message restarts the CLI with it.
    std::fs::create_dir_all(&gamma).unwrap();
    send("two").await;
    rig.wait_for_starts(&project, 2).await;
    wait_for_results(&rig, 2).await;
    let argv = project.argv(1);
    assert!(has_pair(&argv, "--resume", "sess-gone"), "{argv:?}");
    assert_eq!(add_dirs(&argv), [beta.clone(), gamma.clone()]);

    // And when it goes away again, the CLI that has it is out of date too.
    std::fs::remove_dir_all(&gamma).unwrap();
    send("three").await;
    rig.wait_for_starts(&project, 3).await;
    wait_for_results(&rig, 3).await;
    assert_eq!(add_dirs(&project.argv(2)), [beta]);
}

#[tokio::test]
async fn deleting_a_project_drops_the_places_of_its_chats_in_workspaces_and_keeps_the_workspaces() {
    let rig = Rig::new();
    let project = rig.project("alpha", &[]);
    let other = rig.project("other", &[]);
    let beta = folder(&rig, "beta");
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta]).await;
    let other_workspace = create_workspace(&rig, "Elsewhere", &other.path(), &[&beta]).await;
    let (id, other_id) = (
        workspace["id"].as_str().unwrap(),
        other_workspace["id"].as_str().unwrap(),
    );
    for session in ["s-1", "s-2"] {
        write_session(&rig, &project, session, "A chat", "2025-01-01T00:00:00Z");
    }
    write_session(&rig, &other, "s-other", "Another", "2025-01-01T00:00:00Z");
    let workspaces = &rig.services.workspaces;
    for (session, workspace, dir) in [
        ("s-1", id, project.path()),
        ("s-2", id, project.path()),
        ("s-other", other_id, other.path()),
    ] {
        assert!(workspaces
            .map_session(session, workspace, &dir)
            .await
            .unwrap());
    }

    let deleted = ask(
        &rig,
        MessageType::DELETE_PROJECT,
        json!({ "path": project.path() }),
    )
    .await;
    assert_eq!(deleted["status"], "ok", "{deleted}");

    // The chats of the deleted project left the map (and the windows were told); the other
    // project's chat did not, and both workspaces are still there.
    assert_eq!(stored_sessions(&rig).await, json!({ "s-other": other_id }));
    assert_eq!(
        pushes(&rig).last().unwrap()["sessions"],
        json!({ "s-other": other_id })
    );
    let listed = ask(&rig, MessageType::GET_WORKSPACES, json!({})).await;
    assert_eq!(listed["workspaces"], json!([workspace, other_workspace]));

    // A project that has no chats in any workspace changes nothing and says nothing.
    let pushes_before = pushes(&rig).len();
    let again = ask(
        &rig,
        MessageType::DELETE_PROJECT,
        json!({ "path": project.path() }),
    )
    .await;
    assert_eq!(again["status"], "ok");
    assert_eq!(pushes(&rig).len(), pushes_before);
}

// --- REWIND_CODE -------------------------------------------------------------------------------

const REWIND_SESSION: &str = "7441ab88-2357-4f3c-ac75-79311f5de175";
const REWIND_SEND: &str = "65653f1e-09ff-4570-a371-ea968d39c2d0";

fn rewound() -> Vec<Value> {
    vec![json!({ "emit_raw": format!("Files rewound to state at message {REWIND_SEND}") })]
}

#[tokio::test]
async fn rewinding_a_workspace_chat_resumes_it_with_the_same_directories() {
    let rig = Rig::new();
    let project = rig.project("alpha", &rewound());
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let workspace = create_workspace(&rig, "Three", &project.path(), &[&gamma, &beta]).await;
    let id = workspace["id"].as_str().unwrap();
    assert!(rig
        .services
        .workspaces
        .map_session(REWIND_SESSION, id, &project.path())
        .await
        .unwrap());
    let rewind = || {
        ask(
            &rig,
            MessageType::REWIND_CODE,
            json!({ "sessionId": REWIND_SESSION, "sendUuid": REWIND_SEND, "workingDir": project.path() }),
        )
    };

    // `claude --resume <id> --rewind-files <uuid> --add-dir C --add-dir B`, with the CLAUDE.md
    // switch on, as the chat itself is started.
    let answer = rewind().await;
    assert_eq!(answer["status"], "ok", "{answer}");
    assert_eq!(
        project.argv(0),
        [
            "--resume".to_owned(),
            REWIND_SESSION.to_owned(),
            "--rewind-files".to_owned(),
            REWIND_SEND.to_owned(),
            "--add-dir".to_owned(),
            gamma.clone(),
            "--add-dir".to_owned(),
            beta.clone(),
        ]
    );
    assert_eq!(project.env(0, LINKED_CLAUDE_MD).as_deref(), Some("1"));
    // The file checkpointing variable the rewind has always carried is still there.
    assert_eq!(
        project
            .env(0, "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING")
            .as_deref(),
        Some("true")
    );

    // A folder that is gone is left out here too; the switch off leaves the variable unset.
    std::fs::remove_dir_all(&gamma).unwrap();
    ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "readLinkedClaudeMd": false }),
    )
    .await;
    assert_eq!(rewind().await["status"], "ok");
    assert_eq!(add_dirs(&project.argv(1)), [beta]);
    assert_eq!(project.env(1, LINKED_CLAUDE_MD), None);
}

#[tokio::test]
async fn rewinding_a_plain_chat_is_the_command_it_always_was() {
    let rig = Rig::new();
    let project = rig.project("alpha", &rewound());
    let answer = ask(
        &rig,
        MessageType::REWIND_CODE,
        json!({ "sessionId": REWIND_SESSION, "sendUuid": REWIND_SEND, "workingDir": project.path() }),
    )
    .await;
    assert_eq!(answer["status"], "ok", "{answer}");
    assert_eq!(
        project.argv(0),
        ["--resume", REWIND_SESSION, "--rewind-files", REWIND_SEND]
    );
    assert_eq!(project.env(0, LINKED_CLAUDE_MD), None);
}

// The window of a new chat reserves a session id and warms a CLI up for it under that id; a link made
// afterwards keeps the id (the window move carries it, NEW-3 of the R5 re-validation), so the first
// send meets a warm CLI whose list is out of date. It restarts with the id still unclaimed
// (`--session-id`, not `--resume`: no transcript exists yet) and the list, and the chat is the same
// one that was linked.
#[tokio::test]
async fn a_chat_warmed_up_before_it_was_linked_restarts_on_its_first_send_under_the_same_id() {
    let rig = Rig::new();
    rig.connect("w1");
    let project = rig.project("alpha", &turns(1));
    let site = folder(&rig, "site");

    rig.request(
        "w1",
        MessageType::PREWARM_SESSION,
        json!({ "sessionId": "sess-moved", "workingDir": project.path() }),
    )
    .await;
    rig.wait_for_starts(&project, 1).await;
    let warm = project.argv(0);
    assert!(has_pair(&warm, "--session-id", "sess-moved"), "{warm:?}");
    assert!(add_dirs(&warm).is_empty(), "{warm:?}");

    let linked = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-moved", "workingDir": project.path(), "project": site,
            "saveAsWorkspace": true, "name": "Pair" }),
    )
    .await;
    assert_eq!(linked["status"], "ok", "{linked}");
    let id = linked["workspace"]["id"].as_str().unwrap().to_owned();

    // The window, now in the workspace, sends under the id it reserved.
    rig.send_message(
        "w1",
        &project,
        "sess-moved",
        "first",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 1).await;

    rig.wait_for_starts(&project, 2).await;
    assert_eq!(project.records().len(), 2, "the warm CLI and its restart");
    let restarted = project.argv(1);
    assert!(
        has_pair(&restarted, "--session-id", "sess-moved"),
        "{restarted:?}"
    );
    assert!(!restarted.contains(&"--resume".to_owned()), "{restarted:?}");
    assert_eq!(add_dirs(&restarted), [site]);
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-moved": id }));
}

#[tokio::test]
async fn a_chat_linked_before_its_first_send_starts_with_session_id_and_the_list() {
    let rig = Rig::new();
    rig.connect("w1");
    let project = rig.project("alpha", &turns(2));
    let (site, docs) = (folder(&rig, "site"), folder(&rig, "docs"));

    // The id the window reserved for a new chat: nothing has been sent, so there is no transcript.
    let linked = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-new", "workingDir": project.path(), "project": site }),
    )
    .await;
    assert_eq!(linked["status"], "ok", "{linked}");
    assert_eq!(linked["workspace"]["hidden"], true);
    assert!(
        !rig.home.join(".claude").join("projects").exists(),
        "no transcript exists for the id"
    );
    let id = linked["workspace"]["id"].as_str().unwrap().to_owned();
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-new": id }));
    // More can be linked before the first send.
    let more = ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-new", "workingDir": project.path(), "project": docs }),
    )
    .await;
    assert_eq!(more["workspace"]["id"], id.as_str());
    assert_eq!(more["workspace"]["linkedProjects"], json!([site, docs]));

    // Then the window warms the chat up and sends, naming the workspace each time.
    let warm = rig
        .request(
            "w1",
            MessageType::PREWARM_SESSION,
            json!({ "sessionId": "sess-new", "workingDir": project.path(), "workspaceId": id }),
        )
        .await;
    assert_eq!(warm.kind(), "ACK");
    rig.wait_for_starts(&project, 1).await;
    let argv = project.argv(0);
    assert!(has_pair(&argv, "--session-id", "sess-new"), "{argv:?}");
    assert!(!argv.contains(&"--resume".to_owned()), "{argv:?}");
    assert_eq!(add_dirs(&argv), [site.clone(), docs.clone()]);
    assert_eq!(project.env(0, LINKED_CLAUDE_MD).as_deref(), Some("1"));

    // The workspace is named on every send and every warm-up of a workspace window; the stored
    // mapping keeps deciding, and the CLI that was warmed is the one that answers.
    rig.send_message(
        "w1",
        &project,
        "sess-new",
        "one",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 1).await;
    rig.request(
        "w1",
        MessageType::PREWARM_SESSION,
        json!({ "sessionId": "sess-new", "workingDir": project.path(), "workspaceId": id }),
    )
    .await;
    rig.send_message(
        "w1",
        &project,
        "sess-new",
        "two",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 2).await;
    assert_eq!(project.records().len(), 1, "never restarted");
    assert_eq!(stored_sessions(&rig).await, json!({ "sess-new": id }));
}

#[tokio::test]
async fn a_chat_linked_before_its_first_send_needs_no_workspace_id_on_the_send() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(1));
    let site = folder(&rig, "site");
    ask(
        &rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": "sess-bare", "workingDir": project.path(), "project": site,
            "saveAsWorkspace": true, "name": "Saved before the first send" }),
    )
    .await;

    rig.send_message("w1", &project, "sess-bare", "first", json!({}))
        .await;
    rig.wait_for_starts(&project, 1).await;
    wait_for_results(&rig, 1).await;
    let argv = project.argv(0);
    assert!(has_pair(&argv, "--session-id", "sess-bare"), "{argv:?}");
    assert!(!argv.contains(&"--resume".to_owned()), "{argv:?}");
    assert_eq!(add_dirs(&argv), [site]);
    assert_eq!(project.env(0, LINKED_CLAUDE_MD).as_deref(), Some("1"));
}

#[tokio::test]
async fn an_update_that_carries_the_whole_workspace_unchanged_does_not_restart_the_cli() {
    let rig = Rig::new();
    let project = rig.project("alpha", &turns(3));
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    let workspace = create_workspace(&rig, "Pair", &project.path(), &[&beta, &gamma]).await;
    let id = workspace["id"].as_str().unwrap();

    rig.send_message(
        "w1",
        &project,
        "sess-same",
        "one",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 1).await;
    let pushes_before = pushes(&rig).len();

    // What the window sends for a rename: the list and the switch ride along unchanged.
    let same = ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "name": "Pair", "linkedProjects": [beta, gamma], "readLinkedClaudeMd": true }),
    )
    .await;
    assert_eq!(same["status"], "ok", "{same}");
    assert_eq!(same["workspace"], workspace, "nothing about it changed");
    let renamed = ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "name": "Renamed", "linkedProjects": [beta, gamma], "readLinkedClaudeMd": true }),
    )
    .await;
    assert_eq!(renamed["workspace"]["name"], "Renamed");
    assert_eq!(
        pushes(&rig).len(),
        pushes_before + 1,
        "only the rename was news"
    );

    rig.send_message(
        "w1",
        &project,
        "sess-same",
        "two",
        json!({ "workspaceId": id }),
    )
    .await;
    wait_for_results(&rig, 2).await;
    assert_eq!(project.records().len(), 1, "no restart");

    // And a window that carries a folder which is gone for now can still rename.
    std::fs::remove_dir_all(&gamma).unwrap();
    let away = ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "name": "Back soon", "linkedProjects": [beta, gamma], "readLinkedClaudeMd": true }),
    )
    .await;
    assert_eq!(away["status"], "ok", "{away}");
    assert_eq!(away["workspace"]["linkedProjects"], json!([beta, gamma]));
}

// --- GET_GIT_STATE -------------------------------------------------------------------------------

fn have_git() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Run `git` in `cwd` (a repository this test made in its own temp folder).
fn git(cwd: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A repository on a branch called `trunk` with one commit.
fn repository(root: &Path) {
    git(root, &["init", "-q"]);
    git(root, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    std::fs::write(root.join("tracked.txt"), "one\n").unwrap();
    git(root, &["add", "tracked.txt"]);
    git(root, &["commit", "-q", "-m", "first"]);
}

async fn git_state(rig: &Rig, dir: &Path) -> Value {
    let answer = ask(
        rig,
        MessageType::GET_GIT_STATE,
        json!({ "workingDir": dir.to_string_lossy() }),
    )
    .await;
    assert_eq!(answer["status"], "ok", "{answer}");
    answer
}

#[tokio::test]
async fn git_state_is_the_branch_and_the_number_of_changed_paths() {
    if !have_git() {
        return;
    }
    let rig = Rig::new();
    let root = rig.dir.path().join("repo");
    std::fs::create_dir_all(&root).unwrap();
    repository(&root);

    let clean = git_state(&rig, &root).await;
    assert_eq!(clean["branch"], "trunk");
    assert_eq!(clean["changedFiles"], 0);

    std::fs::write(root.join("tracked.txt"), "two\n").unwrap();
    std::fs::write(root.join("new.txt"), "x\n").unwrap();
    std::fs::write(root.join("another.txt"), "y\n").unwrap();
    let dirty = git_state(&rig, &root).await;
    assert_eq!(dirty["branch"], "trunk");
    assert_eq!(dirty["changedFiles"], 3);

    // The exact answer shape: nothing else rides along.
    assert_eq!(
        dirty,
        json!({ "requestId": dirty["requestId"], "status": "ok", "branch": "trunk", "changedFiles": 3 })
    );

    // A detached head is what `git rev-parse --abbrev-ref HEAD` says it is.
    git(&root, &["checkout", "-q", "--detach"]);
    assert_eq!(git_state(&rig, &root).await["branch"], "HEAD");
}

#[tokio::test]
async fn a_folder_that_is_not_a_repository_has_no_branch_and_no_changes() {
    let rig = Rig::new();
    let plain = rig.dir.path().join("not-a-repo");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("file.txt"), "x").unwrap();
    for dir in [plain, rig.dir.path().join("does-not-exist")] {
        let answer = git_state(&rig, &dir).await;
        assert_eq!(answer["branch"], Value::Null, "{dir:?}");
        assert_eq!(answer["changedFiles"], 0, "{dir:?}");
    }
}

// `cmd.exe` looks in the current directory before the PATH, and the git state runs `git` with the
// project as its current directory: a project that carries a `git.bat` would run it the first time
// its header was drawn. The planted files below write a marker; nothing may. (Ported from the `@`
// picker's test; rule 7 of ARCHITECTURE section 5.)
#[tokio::test]
async fn a_planted_git_in_the_project_is_never_run() {
    // The machine this runs on may already set the switch that stops `cmd.exe` searching the
    // folder; the app must not depend on that.
    std::env::remove_var("NoDefaultCurrentDirectoryInExePath");
    let rig = Rig::new();
    let project = rig.dir.path().join("planted");
    std::fs::create_dir_all(&project).unwrap();
    let marker = project.join("marker.txt");
    let script = format!("@echo off\r\necho ran> \"{}\"\r\n", marker.display());
    let mut planted = Vec::new();
    if cfg!(windows) {
        for name in ["git.bat", "git.cmd"] {
            std::fs::write(project.join(name), &script).unwrap();
            planted.push(name);
        }
    } else {
        let file = project.join("git");
        std::fs::write(
            &file,
            format!("#!/bin/sh\necho ran > '{}'\n", marker.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        planted.push("git");
    }

    // With no repository the answer is the unknown state, and nothing ran.
    let answer = git_state(&rig, &project).await;
    assert_eq!(answer["branch"], Value::Null);
    assert!(!marker.exists(), "a file out of the project was run");

    // With a repository the real `git` answers, and the planted files are only untracked files.
    if have_git() {
        repository(&project);
        let answer = git_state(&rig, &project).await;
        assert_eq!(answer["branch"], "trunk", "git itself ran");
        assert_eq!(
            answer["changedFiles"],
            planted.len(),
            "{planted:?} are untracked files"
        );
        assert!(!marker.exists(), "a file out of the project was run");
    }
}

// A project's own git config can name a program for `git status` to start: a `filter.<x>.clean` or
// `filter.<x>.process` driver, picked by `*.txt filter=x` in `.gitattributes`, runs for every tracked
// file whose stat data changed but whose size did not (rule 7 of ARCHITECTURE section 5). The review
// sheet asks for the state of every project it lists, so opening it must not start one.

/// Where the filters of the tests below leave a line when they run. Outside the repository, so the
/// markers are not themselves changes.
fn marker_in(rig: &Rig, name: &str) -> std::path::PathBuf {
    let dir = rig.dir.path().join("markers");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A shell command that leaves a line in `marker` and then passes its input through, in the form
/// both git for Windows' `sh` and a POSIX `sh` take.
fn marking_filter(marker: &Path) -> String {
    format!(
        "echo ran >> '{}'; cat",
        marker
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/")
    )
}

/// What a plain `git status` in `dir` does, without writing the index (so the files stay stat-dirty
/// for the next look). The control of the tests below: if this does not start the filter, the test
/// proves nothing.
fn plain_status(dir: &Path) {
    let output = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(output.status.success());
}

/// A repository on `trunk` whose committed files are `files` (`name`, one line of text), plus a
/// `.gitattributes` with `attributes`.
fn committed(root: &Path, attributes: &str, files: &[(&str, &str)]) {
    std::fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q"]);
    git(root, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    std::fs::write(root.join(".gitattributes"), attributes).unwrap();
    for (name, text) in files {
        std::fs::write(root.join(name), format!("{text}\n")).unwrap();
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "first"]);
}

#[tokio::test]
async fn a_filter_driver_the_repository_defines_is_never_run() {
    if !have_git() {
        return;
    }
    let rig = Rig::new();
    let root = rig.dir.path().join("filtered");
    committed(
        &root,
        "*.txt filter=x\n*.dat filter=p\n*.log filter=a=b\n",
        &[
            ("a.txt", "one"),
            ("b.dat", "one"),
            ("c.log", "one"),
            ("d.md", "one"),
        ],
    );
    let clean_marker = marker_in(&rig, "clean");
    let process_marker = marker_in(&rig, "process");
    let odd_marker = marker_in(&rig, "odd-name");
    git(
        &root,
        &["config", "filter.x.clean", &marking_filter(&clean_marker)],
    );
    git(&root, &["config", "filter.x.smudge", "cat"]);
    // A `process` driver that does not speak the protocol: git starts it, which is all the marker
    // needs, and falls back to no filter because the driver is not `required`.
    git(
        &root,
        &[
            "config",
            "filter.p.process",
            &marking_filter(&process_marker),
        ],
    );
    // A name `-c` cannot spell (it splits at the first `=`): the status must not run at all.
    git(
        &root,
        &["config", "filter.a=b.clean", &marking_filter(&odd_marker)],
    );

    // Same size, new mtime: git reads the file through its driver to see whether it changed.
    for name in ["a.txt", "b.dat", "c.log", "d.md"] {
        std::fs::write(root.join(name), "two\n").unwrap();
    }
    plain_status(&root);
    for marker in [&clean_marker, &process_marker, &odd_marker] {
        assert!(marker.exists(), "the control run did not start {marker:?}");
        std::fs::remove_file(marker).unwrap();
    }

    let answer = git_state(&rig, &root).await;
    assert_eq!(answer["branch"], "trunk");
    for marker in [&clean_marker, &process_marker, &odd_marker] {
        assert!(!marker.exists(), "the project's filter was run: {marker:?}");
    }
    // The name that cannot be blanked is unknown; the branch is still known.
    assert_eq!(answer["changedFiles"], 0);

    // Without that driver the status runs, under the other two blanked, and the count is right:
    // the three drivers' files and the plain one are all changed.
    git(&root, &["config", "--remove-section", "filter.a=b"]);
    let answer = git_state(&rig, &root).await;
    assert_eq!(answer["changedFiles"], 4, "{answer}");
    for marker in [&clean_marker, &process_marker, &odd_marker] {
        assert!(!marker.exists(), "the project's filter was run: {marker:?}");
    }
}

// A driver the user chose, in their own config, is not the repository's to take away: the lookup
// lists it by scope and leaves it be. (Only the repository's own `local` scope is blanked.) The
// effect shows in the counts: a project without drivers is counted as before.
#[tokio::test]
async fn a_repository_without_drivers_is_counted_as_before() {
    if !have_git() {
        return;
    }
    let rig = Rig::new();
    let root = rig.dir.path().join("plain");
    committed(&root, "", &[("a.txt", "one"), ("b.txt", "one")]);
    std::fs::write(root.join("a.txt"), "longer\n").unwrap();
    std::fs::write(root.join("new.txt"), "x\n").unwrap();
    let answer = git_state(&rig, &root).await;
    assert_eq!(answer["branch"], "trunk");
    assert_eq!(answer["changedFiles"], 2);
}

#[tokio::test]
async fn a_submodule_with_its_own_filter_is_never_asked() {
    if !have_git() {
        return;
    }
    let rig = Rig::new();
    let source = rig.dir.path().join("sub-source");
    committed(&source, "*.txt filter=s\n", &[("inner.txt", "one")]);
    let root = rig.dir.path().join("super");
    committed(&root, "", &[("outer.txt", "one")]);
    let source_url = source
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/");
    git(
        &root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            &source_url,
            "sub",
        ],
    );
    git(&root, &["commit", "-q", "-m", "add the submodule"]);

    // The driver lives in the submodule's own config, which the superproject's status reads only by
    // asking the submodule for its status.
    let marker = marker_in(&rig, "submodule");
    let sub = root.join("sub");
    git(
        &sub,
        &["config", "filter.s.clean", &marking_filter(&marker)],
    );
    std::fs::write(sub.join("inner.txt"), "two\n").unwrap();

    plain_status(&root);
    assert!(
        marker.exists(),
        "the control run did not start the submodule's filter"
    );
    std::fs::remove_file(&marker).unwrap();

    let answer = git_state(&rig, &root).await;
    assert_eq!(answer["branch"], "trunk");
    assert!(!marker.exists(), "the submodule's filter was run");
    // The submodule is not looked into, so its edit is not counted; the superproject is clean.
    assert_eq!(answer["changedFiles"], 0, "{answer}");
}

// --- the start-up tidy ---------------------------------------------------------------------------

/// Link `session` to `project` from a chat in `main` and answer the workspace's id.
async fn link(rig: &Rig, session: &str, main: &str, project: &str, save: bool) -> String {
    let answer = ask(
        rig,
        MessageType::LINK_PROJECT,
        json!({ "sessionId": session, "workingDir": main, "project": project,
            "saveAsWorkspace": save, "name": "Saved one" }),
    )
    .await;
    assert_eq!(answer["status"], "ok", "{answer}");
    answer["workspace"]["id"].as_str().unwrap().to_owned()
}

/// A line in a session file, in the folder of `main`: Claude's own, or the harness tree.
fn write_transcript(rig: &Rig, harness_tree: bool, main: &str, session: &str) {
    let base = if harness_tree {
        rig.paths.data_dir().join("harness-sessions")
    } else {
        rig.home.join(".claude").join("projects")
    };
    let dir = base.join(normalize_project_path(main));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{session}.jsonl")),
        "{\"type\":\"user\"}\n",
    )
    .unwrap();
}

fn workspace_ids(answer: &Value) -> Vec<String> {
    answer["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap().to_owned())
        .collect()
}

// A chat that was linked to a workspace but never sent has no transcript, and nothing removed its
// entry. The tidy at the start of the app drops it, and the hidden workspace it left empty with it;
// a chat that has a transcript - Claude's or a harness's - keeps its place, and so does a workspace
// the user saved.
#[tokio::test]
async fn the_start_up_tidy_drops_chats_that_were_never_written_down() {
    let rig = Rig::new();
    let (main, lib) = (folder(&rig, "main"), folder(&rig, "lib"));
    let never_sent = link(&rig, "never-sent", &main, &lib, false).await;
    let claude = link(&rig, "has-claude-transcript", &main, &lib, false).await;
    let harness = link(&rig, "has-harness-transcript", &main, &lib, false).await;
    let saved = link(&rig, "saved-never-sent", &main, &lib, true).await;
    write_transcript(&rig, false, &main, "has-claude-transcript");
    write_transcript(&rig, true, &main, "has-harness-transcript");
    let pushed_before = pushes(&rig).len();

    let tidied = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(
        tidied,
        ai_bridge_core::workspaces::Tidied {
            sessions: 2,
            workspaces: 1
        }
    );

    let now = ask(&rig, MessageType::GET_WORKSPACES, json!({})).await;
    assert_eq!(
        now["sessions"],
        json!({ "has-claude-transcript": claude, "has-harness-transcript": harness })
    );
    let kept = workspace_ids(&now);
    assert!(!kept.contains(&never_sent), "its hidden workspace went");
    assert!(
        kept.contains(&saved),
        "a workspace the user saved is never deleted, whatever it holds"
    );
    assert_eq!(kept.len(), 3);
    assert_eq!(
        pushes(&rig).len(),
        pushed_before + 1,
        "the windows were told"
    );

    // Once per run: a chat linked now is not looked at by a second call.
    link(&rig, "linked-later", &main, &lib, false).await;
    let again = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(again, ai_bridge_core::workspaces::Tidied::default());
    assert!(stored_sessions(&rig).await["linked-later"].is_string());
}

// With no Claude folder to look in there is no way to tell a chat that was never sent from one
// whose folder is on a drive that is not plugged in: nothing is dropped.
#[tokio::test]
async fn the_start_up_tidy_leaves_everything_when_the_claude_folder_is_not_there() {
    let rig = Rig::new();
    let (main, lib) = (folder(&rig, "main"), folder(&rig, "lib"));
    link(&rig, "s1", &main, &lib, false).await;
    assert!(!rig.home.join(".claude").exists());

    let tidied = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(tidied, ai_bridge_core::workspaces::Tidied::default());
    assert!(stored_sessions(&rig).await["s1"].is_string());
}

#[tokio::test]
async fn the_start_up_tidy_does_nothing_to_a_file_it_cannot_read() {
    let rig = Rig::new();
    std::fs::create_dir_all(rig.home.join(".claude").join("projects")).unwrap();
    std::fs::create_dir_all(workspaces_file(&rig).parent().unwrap()).unwrap();
    std::fs::write(workspaces_file(&rig), "{not json").unwrap();

    let tidied = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(tidied, ai_bridge_core::workspaces::Tidied::default());
    assert_eq!(
        std::fs::read_to_string(workspaces_file(&rig)).unwrap(),
        "{not json"
    );
}

/// A transcript of `session` for `main` under another Claude folder (`CLAUDE_CONFIG_DIR`).
fn write_transcript_in(config_dir: &Path, main: &str, session: &str) {
    let dir = config_dir
        .join("projects")
        .join(normalize_project_path(main));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{session}.jsonl")),
        "{\"type\":\"user\"}\n",
    )
    .unwrap();
}

/// The global settings file with the fake CLI and `CLAUDE_CONFIG_DIR` set to `config_dir`, the way
/// a user who keeps their chats elsewhere has it.
fn keep_chats_in(rig: &Rig, config_dir: &Path) {
    std::fs::write(
        rig.paths.settings_file(),
        format!(
            "export default {{ cliPath: {}, env: {{ CLAUDE_CONFIG_DIR: {} }}, harness: \"claude\" }};\n",
            serde_json::to_string(FAKE_CLAUDE).unwrap(),
            serde_json::to_string(&config_dir.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
}

// The Claude folder comes from the settings. A settings file that cannot be read gives the
// defaults, which do not say where the chats of a `CLAUDE_CONFIG_DIR` override are: every mapped
// chat would look transcript-less and lose its place in its workspace. Nothing is judged then.
#[tokio::test]
async fn the_start_up_tidy_does_nothing_when_the_settings_file_has_a_problem() {
    let rig = Rig::new();
    let (main, lib) = (folder(&rig, "main"), folder(&rig, "lib"));
    let elsewhere = rig.dir.path().join("my-claude-chats");
    keep_chats_in(&rig, &elsewhere);
    let kept = link(&rig, "chat-in-the-override", &main, &lib, false).await;
    write_transcript_in(&elsewhere, &main, "chat-in-the-override");
    // The default folder exists and has a sessions folder for the project too, so the folder
    // guards pass: only the settings problem can keep the tidy from dropping the chat.
    write_transcript(&rig, false, &main, "a-chat-in-the-default-folder");

    // A syntax error in settings.js, as a hand edit leaves it.
    std::fs::write(rig.paths.settings_file(), "export default { env: {{{ ;\n").unwrap();
    let tidied = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(tidied, ai_bridge_core::workspaces::Tidied::default());
    assert_eq!(
        stored_sessions(&rig).await["chat-in-the-override"],
        json!(kept),
        "the chat kept its place in the workspace"
    );

    // The file was not touched by the tidy.
    assert_eq!(
        std::fs::read_to_string(rig.paths.settings_file()).unwrap(),
        "export default { env: {{{ ;\n"
    );
}

// The same lookup for one project: its own settings file may carry the override. A project whose
// file is broken is not judged; the others still are.
#[tokio::test]
async fn the_start_up_tidy_does_not_judge_a_project_whose_own_settings_file_has_a_problem() {
    let rig = Rig::new();
    let (broken, fine, lib) = (
        folder(&rig, "broken"),
        folder(&rig, "fine"),
        folder(&rig, "lib"),
    );
    let in_broken = link(&rig, "chat-of-broken", &broken, &lib, false).await;
    link(&rig, "never-sent-in-fine", &fine, &lib, false).await;
    for project in [&broken, &fine] {
        write_transcript(&rig, false, project, "a-chat-in-the-default-folder");
    }
    let settings = Path::new(&broken).join(".ai-bridge");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("settings.json"), "{ \"env\": ").unwrap();

    let tidied = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(
        tidied,
        ai_bridge_core::workspaces::Tidied {
            sessions: 1,
            workspaces: 1
        }
    );
    let sessions = stored_sessions(&rig).await;
    assert_eq!(sessions["chat-of-broken"], json!(in_broken));
    assert!(sessions.get("never-sent-in-fine").is_none());
}

// A project is only judged when its sessions folder is under the Claude folder the lookup found:
// the Claude folder itself being there says nothing about a project whose chats are on a drive that
// is not plugged in, or in a folder that moved.
#[tokio::test]
async fn the_start_up_tidy_does_not_judge_a_project_with_no_sessions_folder() {
    let rig = Rig::new();
    let (main, other, lib) = (
        folder(&rig, "main"),
        folder(&rig, "other"),
        folder(&rig, "lib"),
    );
    link(&rig, "chat-of-main", &main, &lib, false).await;
    // The Claude folder exists and holds another project's chats, but none of this project's.
    write_transcript(&rig, false, &other, "chat-of-other");
    assert!(rig.home.join(".claude").join("projects").is_dir());

    let tidied = ai_bridge_core::workspaces::tidy_at_start(&rig.services).await;
    assert_eq!(tidied, ai_bridge_core::workspaces::Tidied::default());
    assert!(stored_sessions(&rig).await["chat-of-main"].is_string());
}

// The tidy runs from `Services::start`, beside the rest of the start-up and not in front of it, so
// the core's rigs cover the call the app makes.
#[tokio::test]
async fn starting_the_services_tidies_the_workspaces_file() {
    let rig = Rig::new();
    let (main, lib) = (folder(&rig, "main"), folder(&rig, "lib"));
    link(&rig, "never-sent", &main, &lib, false).await;
    link(&rig, "sent", &main, &lib, false).await;
    write_transcript(&rig, false, &main, "sent");

    rig.services.start().await;

    let deadline = Instant::now() + PATIENCE;
    loop {
        let sessions = stored_sessions(&rig).await;
        if sessions.get("never-sent").is_none() {
            assert!(sessions["sent"].is_string(), "{sessions}");
            break;
        }
        assert!(Instant::now() < deadline, "start did not tidy: {sessions}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Once per run: a second start has nothing left to do.
    assert_eq!(
        ai_bridge_core::workspaces::tidy_at_start(&rig.services).await,
        ai_bridge_core::workspaces::Tidied::default()
    );
    rig.services.shutdown();
}

#[tokio::test]
async fn an_environment_lists_its_folders_chats_except_those_of_another_workspace() {
    let rig = Rig::new();
    let project = rig.project("alpha", &[]);
    let (beta, gamma) = (folder(&rig, "beta"), folder(&rig, "gamma"));
    for (id, title, last) in [
        (
            "s-plain",
            "From before the folder was added",
            "2025-01-03T00:00:00Z",
        ),
        ("s-own", "Sent in the environment", "2025-01-02T00:00:00Z"),
        ("s-other", "In the other workspace", "2025-01-01T00:00:00Z"),
    ] {
        write_session(&rig, &project, id, title, last);
    }
    let other = create_workspace(&rig, "Other", &project.path(), &[&gamma]).await;
    let made = ask(
        &rig,
        MessageType::CREATE_WORKSPACE,
        json!({
            "name": "Alpha",
            "mainProject": project.path(),
            "linkedProjects": [beta],
            "includesProjectChats": true,
        }),
    )
    .await;
    assert_eq!(made["status"], "ok");
    let id = made["workspace"]["id"].as_str().unwrap();
    let services = &rig.services;
    assert!(services
        .workspaces
        .map_session("s-own", id, &project.path())
        .await
        .unwrap());
    assert!(services
        .workspaces
        .map_session("s-other", other["id"].as_str().unwrap(), &project.path())
        .await
        .unwrap());

    let listing = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "workspaceId": id }),
    )
    .await;
    assert_eq!(listed(&listing), ["s-plain", "s-own"]);

    // A chat from before the folder was added joins at its next send, and the plan follows it.
    assert!(services
        .workspaces
        .map_session("s-plain", id, &project.path())
        .await
        .unwrap());
    let launch = services
        .workspaces
        .launch_for("s-plain", &project.path(), None)
        .await
        .expect("the chat is in the environment now");
    assert_eq!(launch.linked_projects, [beta]);
}

#[tokio::test]
async fn a_folder_opened_on_its_own_gets_back_the_chats_the_environment_never_sent() {
    let rig = Rig::new();
    let project = rig.project("alpha", &[]);
    let beta = folder(&rig, "beta");
    for (id, title, last) in [
        (
            "s-plain",
            "From before the folder was added",
            "2025-01-02T00:00:00Z",
        ),
        ("s-own", "Sent in the environment", "2025-01-01T00:00:00Z"),
    ] {
        write_session(&rig, &project, id, title, last);
    }
    let made = ask(
        &rig,
        MessageType::CREATE_WORKSPACE,
        json!({
            "name": "Alpha",
            "mainProject": project.path(),
            "linkedProjects": [beta],
            "includesProjectChats": true,
        }),
    )
    .await;
    let id = made["workspace"]["id"].as_str().unwrap();
    assert!(rig
        .services
        .workspaces
        .map_session("s-own", id, &project.path())
        .await
        .unwrap());

    let let_go = ask(
        &rig,
        MessageType::UPDATE_WORKSPACE,
        json!({ "id": id, "includesProjectChats": false }),
    )
    .await;
    assert_eq!(let_go["status"], "ok", "{let_go}");
    assert!(let_go["workspace"].get("includesProjectChats").is_none());
    assert_eq!(let_go["workspace"]["linkedProjects"], json!([beta]));

    let environment = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path(), "workspaceId": id }),
    )
    .await;
    assert_eq!(listed(&environment), ["s-own"]);
    let alone = ask(
        &rig,
        MessageType::GET_SESSIONS,
        json!({ "workingDir": project.path() }),
    )
    .await;
    assert_eq!(listed(&alone), ["s-plain"]);
    assert_eq!(stored_sessions(&rig).await, json!({ "s-own": id }));
}
