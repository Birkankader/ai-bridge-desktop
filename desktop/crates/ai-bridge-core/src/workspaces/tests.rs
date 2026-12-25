//! The workspace store and service on a temporary data directory, with a recording sink for the
//! `WORKSPACES_UPDATED` pushes. The handlers, the chat driver and the CLI arguments are covered by
//! `tests/workspaces.rs`, against the fake CLI.

use super::*;
use crate::testing::RecordingSink;
use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;

struct Fixture {
    root: tempfile::TempDir,
    sink: Arc<RecordingSink>,
    service: WorkspaceService,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let sink = Arc::new(RecordingSink::default());
        let service = WorkspaceService::new(&root.path().join("data"), sink.clone());
        Self {
            root,
            sink,
            service,
        }
    }

    /// An existing folder named `name`, as a string.
    fn folder(&self, name: &str) -> String {
        let dir = self.root.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    fn file(&self) -> PathBuf {
        self.service.store().path().to_path_buf()
    }

    fn write_file(&self, text: &str) {
        std::fs::create_dir_all(self.file().parent().unwrap()).unwrap();
        std::fs::write(self.file(), text).unwrap();
    }

    fn stored(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.file()).unwrap()).unwrap()
    }

    fn pushes(&self) -> Vec<Value> {
        self.sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "WORKSPACES_UPDATED")
            .map(|e| e.payload.unwrap())
            .collect()
    }

    async fn create(&self, name: &str, main: &str, linked: &[&str]) -> Value {
        self.service
            .create(NewWorkspace {
                name: name.into(),
                main_project: main.into(),
                linked_projects: linked.iter().map(|p| (*p).to_owned()).collect(),
                read_linked_claude_md: None,
                includes_project_chats: false,
            })
            .await
            .unwrap()
    }
}

fn keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn message_of(error: Result<Value, WorkspaceError>) -> String {
    error.unwrap_err().0
}

// --- the file ------------------------------------------------------------------------------------

#[tokio::test]
async fn a_new_file_has_the_documented_shape_and_key_order() {
    let f = Fixture::new();
    let (main, lib) = (f.folder("main"), f.folder("lib"));
    let created = f.create("  Site + app  ", &main, &[&lib]).await;

    assert_eq!(
        keys(&created),
        [
            "id",
            "name",
            "mainProject",
            "linkedProjects",
            "readLinkedClaudeMd",
            "createdAt",
            "hidden"
        ]
    );
    assert_eq!(created["name"], "Site + app", "the name is trimmed");
    assert_eq!(created["readLinkedClaudeMd"], true, "on unless said off");
    assert_eq!(created["hidden"], false);
    assert_eq!(created["linkedProjects"], json!([lib]));
    let created_at = created["createdAt"].as_str().unwrap();
    assert!(
        created_at.ends_with('Z') && created_at.contains('T') && created_at.len() == 24,
        "an ISO date like the other stores' dates: {created_at}"
    );
    // The id is a uuid, as the scheduled messages' ids are.
    assert!(uuid::Uuid::parse_str(created["id"].as_str().unwrap()).is_ok());

    let saved = f.stored();
    assert_eq!(keys(&saved), ["version", "workspaces", "sessions"]);
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["workspaces"], json!([created]));
    assert_eq!(saved["sessions"], json!({}));
    assert!(
        std::fs::read_to_string(f.file()).unwrap().ends_with("}\n"),
        "pretty printed with a trailing newline, like the other stores"
    );
}

#[tokio::test]
async fn keys_this_build_does_not_know_survive_every_change_at_every_level() {
    let f = Fixture::new();
    let (main, lib, extra) = (f.folder("main"), f.folder("lib"), f.folder("extra"));
    f.write_file(
        &json!({
            "version": 1,
            "futureTop": { "kept": true },
            "workspaces": [
                { "id": "w1", "name": "One", "mainProject": main, "linkedProjects": [lib],
                  "readLinkedClaudeMd": true, "createdAt": "2026-10-01T00:00:00.000Z",
                  "hidden": false, "color": "pine", "pinned": 3 },
                { "id": "w2", "name": "Two", "mainProject": extra, "linkedProjects": [],
                  "readLinkedClaudeMd": false, "createdAt": "2026-10-02T00:00:00.000Z",
                  "hidden": true, "futureKey": [1, 2] },
                "not a workspace"
            ],
            "sessions": { "s1": "w1", "s2": 7 }
        })
        .to_string(),
    );

    // Change a workspace, map a session, link a project, delete the other workspace.
    f.service
        .update(WorkspaceChanges {
            id: "w1".into(),
            name: Some("Renamed".into()),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    assert!(f.service.map_session("s3", "w1", &main).await.unwrap());
    f.service.delete("w2").await.unwrap();

    let saved = f.stored();
    assert_eq!(saved["futureTop"], json!({ "kept": true }));
    let workspaces = saved["workspaces"].as_array().unwrap();
    assert_eq!(workspaces.len(), 2, "w2 left, the stray entry stayed");
    assert_eq!(workspaces[0]["name"], "Renamed");
    assert_eq!(workspaces[0]["color"], "pine");
    assert_eq!(workspaces[0]["pinned"], 3);
    assert_eq!(
        keys(&workspaces[0]),
        [
            "id",
            "name",
            "mainProject",
            "linkedProjects",
            "readLinkedClaudeMd",
            "createdAt",
            "hidden",
            "color",
            "pinned"
        ],
        "a change edits the key in place"
    );
    assert_eq!(workspaces[1], json!("not a workspace"));
    assert_eq!(
        saved["sessions"],
        json!({ "s1": "w1", "s2": 7, "s3": "w1" }),
        "a mapping this build cannot read stays; the deleted workspace's entries went"
    );

    // And what the windows are told leaves out what is not a workspace or a mapping.
    let snapshot = f.service.snapshot().await;
    assert_eq!(snapshot.workspaces.len(), 1);
    assert_eq!(snapshot.workspaces[0]["color"], "pine");
    assert!(!snapshot.sessions.contains_key("s2"));
}

#[tokio::test]
async fn a_file_that_cannot_be_read_reads_empty_and_is_never_written_over() {
    let f = Fixture::new();
    let main = f.folder("main");
    for damaged in [
        "{not json",
        "[1, 2]",
        "\"text\"",
        "{\"workspaces\":[]}{",
        "\u{feff}{}",
    ] {
        f.write_file(damaged);
        assert_eq!(f.service.snapshot().await, Snapshot::default(), "{damaged}");

        let refused = f
            .service
            .create(NewWorkspace {
                name: "x".into(),
                main_project: main.clone(),
                linked_projects: vec![],
                read_linked_claude_md: None,
                includes_project_chats: false,
            })
            .await
            .unwrap_err();
        assert!(refused.0.contains("refusing to overwrite"), "{refused}");
        assert!(f.service.delete("w").await.is_err(), "{damaged}");
        assert!(f.service.map_session("s", "w", &main).await.is_err());
        assert_eq!(std::fs::read_to_string(f.file()).unwrap(), damaged);
    }
    assert!(f.pushes().is_empty(), "nothing changed, nobody is told");
}

#[tokio::test]
async fn a_list_or_map_of_the_wrong_type_is_not_replaced() {
    let f = Fixture::new();
    let main = f.folder("main");
    for (text, key) in [
        (r#"{"workspaces":{"a":1},"sessions":{}}"#, "workspaces"),
        (r#"{"workspaces":[],"sessions":["s"]}"#, "sessions"),
    ] {
        f.write_file(text);
        let refused = f
            .service
            .create(NewWorkspace {
                name: "x".into(),
                main_project: main.clone(),
                linked_projects: vec![],
                read_linked_claude_md: None,
                includes_project_chats: false,
            })
            .await
            .unwrap_err();
        assert!(refused.0.contains(&format!("\"{key}\"")), "{refused}");
        assert_eq!(std::fs::read_to_string(f.file()).unwrap(), text);
        assert_eq!(f.service.snapshot().await, Snapshot::default());
    }
}

#[tokio::test]
async fn a_change_that_changes_nothing_writes_nothing_and_tells_nobody() {
    let f = Fixture::new();
    // Nothing to delete in a file that is not there: no file appears.
    f.service.delete("nope").await.unwrap();
    f.service.forget_session("s").await.unwrap();
    assert!(!f.file().exists());
    assert!(!f.service.map_session("s", "nope", "/x").await.unwrap());
    assert!(!f.file().exists());
    assert!(f.pushes().is_empty());

    let (main, lib) = (f.folder("main"), f.folder("lib"));
    let created = f.create("One", &main, &[&lib]).await;
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(f.pushes().len(), 1);
    let before = std::fs::read_to_string(f.file()).unwrap();

    f.service
        .update(WorkspaceChanges {
            id: id.clone(),
            name: Some("One".into()),
            linked_projects: Some(vec![lib.clone()]),
            read_linked_claude_md: Some(true),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    f.service.delete("nope").await.unwrap();
    assert_eq!(std::fs::read_to_string(f.file()).unwrap(), before);
    assert_eq!(f.pushes().len(), 1, "no push for a change that is none");
}

// --- create --------------------------------------------------------------------------------------

#[tokio::test]
async fn create_checks_the_name_and_every_path() {
    let f = Fixture::new();
    let (main, lib) = (f.folder("main"), f.folder("lib"));
    let new = |name: &str, main: &str, linked: &[&str]| NewWorkspace {
        name: name.into(),
        main_project: main.into(),
        linked_projects: linked.iter().map(|p| (*p).to_owned()).collect(),
        read_linked_claude_md: None,
        includes_project_chats: false,
    };

    for blank in ["", "   ", "\t\n"] {
        let refused = message_of(f.service.create(new(blank, &main, &[&lib])).await);
        assert_eq!(refused, "The environment needs a name.");
    }
    let missing = f.root.path().join("missing").to_string_lossy().into_owned();
    let refused = message_of(f.service.create(new("n", &missing, &[&lib])).await);
    assert!(refused.starts_with("The main project is not an existing folder"));
    assert!(refused.contains(&missing));
    let refused = message_of(f.service.create(new("n", &main, &[&lib, &missing])).await);
    assert!(refused.starts_with("A linked project is not an existing folder"));
    // A file is not a folder.
    let file = f.root.path().join("a-file.txt");
    std::fs::write(&file, "x").unwrap();
    let refused = message_of(
        f.service
            .create(new("n", &main, &[&file.to_string_lossy()]))
            .await,
    );
    assert!(refused.contains("not an existing folder"));
    let refused = message_of(f.service.create(new("n", &main, &[""])).await);
    assert_eq!(refused, "A linked project is empty.");
    let refused = message_of(f.service.create(new("n", "", &[])).await);
    assert_eq!(refused, "The main project is empty.");
    // The main project may not be linked to itself, however it is spelled.
    let refused = message_of(
        f.service
            .create(new("n", &main, &[&lib, &format!("{main}/")]))
            .await,
    );
    assert_eq!(refused, "The main project cannot also be a linked project.");

    assert!(!f.file().exists(), "none of the refusals wrote anything");
    assert!(f.pushes().is_empty());
}

#[tokio::test]
async fn create_drops_duplicate_links_and_keeps_the_given_order() {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let created = f
        .create("Dupes", &main, &[&b, &a, &format!("{b}/"), &a])
        .await;
    assert_eq!(
        created["linkedProjects"],
        json!([b, a]),
        "first mention wins, same folder under another spelling is the same folder"
    );
    // A workspace with no linked project is allowed.
    let alone = f.create("Alone", &f.folder("solo"), &[]).await;
    assert_eq!(alone["linkedProjects"], json!([]));
}

#[tokio::test]
async fn create_stores_the_switch_as_given_and_pushes_the_whole_list() {
    let f = Fixture::new();
    let (main, lib) = (f.folder("main"), f.folder("lib"));
    let created = f
        .service
        .create(NewWorkspace {
            name: "Off".into(),
            main_project: main.clone(),
            linked_projects: vec![lib],
            read_linked_claude_md: Some(false),
            includes_project_chats: false,
        })
        .await
        .unwrap();
    assert_eq!(created["readLinkedClaudeMd"], false);
    let pushes = f.pushes();
    assert_eq!(pushes.len(), 1);
    assert_eq!(pushes[0]["workspaces"], json!([created]));
    assert_eq!(pushes[0]["sessions"], json!({}));
}

// --- update --------------------------------------------------------------------------------------

#[tokio::test]
async fn update_changes_only_what_is_given() {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let created = f.create("Old", &main, &[&a]).await;
    let id = created["id"].as_str().unwrap().to_owned();

    let renamed = f
        .service
        .update(WorkspaceChanges {
            id: id.clone(),
            name: Some("  New  ".into()),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    assert_eq!(renamed["name"], "New");
    assert_eq!(renamed["linkedProjects"], json!([a]));
    assert_eq!(renamed["createdAt"], created["createdAt"]);

    let relinked = f
        .service
        .update(WorkspaceChanges {
            id: id.clone(),
            linked_projects: Some(vec![b.clone(), a.clone(), b.clone()]),
            read_linked_claude_md: Some(false),
            // The same main project (spelled differently) is not a change.
            main_project: Some(format!("{main}/")),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    assert_eq!(relinked["linkedProjects"], json!([b, a]));
    assert_eq!(relinked["readLinkedClaudeMd"], false);
    assert_eq!(relinked["name"], "New");
    assert_eq!(f.stored()["workspaces"], json!([relinked]));
    assert_eq!(f.pushes().len(), 3);
}

#[tokio::test]
async fn update_refuses_what_create_refuses_and_a_different_main_project() {
    let f = Fixture::new();
    let (main, a, other) = (f.folder("main"), f.folder("a"), f.folder("other"));
    let created = f.create("W", &main, &[&a]).await;
    let id = created["id"].as_str().unwrap().to_owned();
    let change = |changes: WorkspaceChanges| WorkspaceChanges {
        id: id.clone(),
        ..changes
    };

    let refused = message_of(
        f.service
            .update(change(WorkspaceChanges {
                name: Some("  ".into()),
                ..WorkspaceChanges::default()
            }))
            .await,
    );
    assert_eq!(refused, "The environment needs a name.");
    let missing = f.root.path().join("gone").to_string_lossy().into_owned();
    let refused = message_of(
        f.service
            .update(change(WorkspaceChanges {
                linked_projects: Some(vec![missing]),
                ..WorkspaceChanges::default()
            }))
            .await,
    );
    assert!(refused.contains("not an existing folder"));
    let refused = message_of(
        f.service
            .update(change(WorkspaceChanges {
                linked_projects: Some(vec![main.clone()]),
                ..WorkspaceChanges::default()
            }))
            .await,
    );
    assert_eq!(refused, "The main project cannot also be a linked project.");
    let refused = message_of(
        f.service
            .update(change(WorkspaceChanges {
                main_project: Some(other),
                name: Some("Moved".into()),
                ..WorkspaceChanges::default()
            }))
            .await,
    );
    assert!(refused.starts_with("The main project of an environment cannot change"));
    let refused = message_of(
        f.service
            .update(WorkspaceChanges {
                id: "unknown".into(),
                name: Some("x".into()),
                ..WorkspaceChanges::default()
            })
            .await,
    );
    assert_eq!(refused, "This environment no longer exists.");
    let refused = message_of(f.service.update(WorkspaceChanges::default()).await);
    assert_eq!(refused, "id is required.");

    // Nothing of it reached the file, not even the rename that came with the refused main project.
    assert_eq!(f.stored()["workspaces"], json!([created]));
    assert_eq!(f.pushes().len(), 1);
}

// --- delete and sessions -------------------------------------------------------------------------

#[tokio::test]
async fn deleting_a_workspace_drops_its_chats_from_the_map_and_nothing_else() {
    let f = Fixture::new();
    let (main, other_main, lib) = (f.folder("main"), f.folder("other"), f.folder("lib"));
    let one = f.create("One", &main, &[&lib]).await;
    let two = f.create("Two", &other_main, &[]).await;
    let (one_id, two_id) = (one["id"].as_str().unwrap(), two["id"].as_str().unwrap());
    assert!(f.service.map_session("s1", one_id, &main).await.unwrap());
    assert!(f.service.map_session("s2", one_id, &main).await.unwrap());
    assert!(f
        .service
        .map_session("s3", two_id, &other_main)
        .await
        .unwrap());

    f.service.delete(one_id).await.unwrap();

    let saved = f.stored();
    assert_eq!(saved["workspaces"], json!([two]));
    assert_eq!(saved["sessions"], json!({ "s3": two_id }));
    assert!(std::path::Path::new(&main).exists(), "no folder is touched");
    let last = f.pushes().pop().unwrap();
    assert_eq!(last["sessions"], json!({ "s3": two_id }));
}

#[tokio::test]
async fn a_chat_is_mapped_at_its_first_send_and_keeps_its_workspace() {
    let f = Fixture::new();
    let (main, other_main) = (f.folder("main"), f.folder("other"));
    let one = f.create("One", &main, &[]).await;
    let two = f.create("Two", &other_main, &[]).await;
    let (one_id, two_id) = (one["id"].as_str().unwrap(), two["id"].as_str().unwrap());

    assert!(f.service.map_session("s1", one_id, &main).await.unwrap());
    // The mapping decides from then on, not the id a later send names.
    assert!(f
        .service
        .map_session("s1", two_id, &other_main)
        .await
        .unwrap());
    assert_eq!(f.stored()["sessions"]["s1"], one_id);
    // A workspace that does not exist, or one rooted elsewhere, maps nothing.
    assert!(!f.service.map_session("s2", "ghost", &main).await.unwrap());
    assert!(!f
        .service
        .map_session("s2", one_id, &other_main)
        .await
        .unwrap());
    assert!(f.stored()["sessions"].get("s2").is_none());
    // The main project is compared the way the project pins are.
    assert!(f
        .service
        .map_session("s4", one_id, &format!("{main}/"))
        .await
        .unwrap());
}

#[tokio::test]
async fn forgetting_a_session_and_copying_its_place_for_a_branch() {
    let f = Fixture::new();
    let main = f.folder("main");
    let one = f.create("One", &main, &[]).await;
    let id = one["id"].as_str().unwrap();
    f.service.map_session("s1", id, &main).await.unwrap();

    f.service.copy_mapping("s1", "branch").await.unwrap();
    f.service
        .copy_mapping("plain", "plain-branch")
        .await
        .unwrap();
    assert_eq!(f.stored()["sessions"], json!({ "s1": id, "branch": id }));

    f.service.forget_session("s1").await.unwrap();
    assert_eq!(f.stored()["sessions"], json!({ "branch": id }));
}

// --- link a project ------------------------------------------------------------------------------

fn link(session: &str, working_dir: &str, project: &str) -> LinkRequest {
    LinkRequest {
        session_id: session.into(),
        working_dir: working_dir.into(),
        project: project.into(),
        save_as_workspace: false,
        name: None,
    }
}

#[tokio::test]
async fn linking_from_a_plain_chat_makes_a_hidden_workspace_and_maps_the_chat() {
    let f = Fixture::new();
    let (main, site) = (f.folder("ai-bridge"), f.folder("personel-website"));
    let made = f
        .service
        .link_project(link("s1", &main, &site))
        .await
        .unwrap();

    assert_eq!(made["hidden"], true);
    assert_eq!(made["mainProject"], json!(main));
    assert_eq!(made["linkedProjects"], json!([site]));
    assert_eq!(made["readLinkedClaudeMd"], true);
    assert_eq!(made["name"], "ai-bridge + personel-website");
    assert_eq!(f.stored()["sessions"]["s1"], made["id"]);
    // The windows hear about it, hidden workspace included (the UI filters it out).
    assert_eq!(f.pushes().pop().unwrap()["workspaces"], json!([made]));
    // Hidden: its chats stay in the project's list.
    let snapshot = f.service.snapshot().await;
    assert!(snapshot.visible_session_ids().is_empty());
    assert_eq!(
        snapshot.session_ids_of(made["id"].as_str().unwrap()).len(),
        1
    );
}

#[tokio::test]
async fn linking_with_save_as_workspace_makes_a_visible_workspace_with_the_given_name() {
    let f = Fixture::new();
    let (main, site) = (f.folder("ai-bridge"), f.folder("site"));
    let named = f
        .service
        .link_project(LinkRequest {
            save_as_workspace: true,
            name: Some("  AI Bridge ve site ".into()),
            ..link("s1", &main, &site)
        })
        .await
        .unwrap();
    assert_eq!(named["hidden"], false);
    assert_eq!(named["name"], "AI Bridge ve site");

    let unnamed = f
        .service
        .link_project(LinkRequest {
            save_as_workspace: true,
            name: Some("   ".into()),
            ..link("s2", &main, &site)
        })
        .await
        .unwrap();
    assert_eq!(unnamed["hidden"], false);
    assert_eq!(unnamed["name"], "ai-bridge + site");
    let snapshot = f.service.snapshot().await;
    assert_eq!(snapshot.visible_session_ids().len(), 2);
}

#[tokio::test]
async fn linking_from_a_chat_already_in_a_workspace_adds_to_that_workspace() {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let made = f.create("Shared", &main, &[&a]).await;
    let id = made["id"].as_str().unwrap();
    f.service.map_session("s1", id, &main).await.unwrap();

    let updated = f.service.link_project(link("s1", &main, &b)).await.unwrap();
    assert_eq!(updated["id"], made["id"], "no second workspace");
    assert_eq!(updated["linkedProjects"], json!([a, b]));
    assert_eq!(updated["hidden"], false, "a saved workspace stays saved");
    assert_eq!(updated["name"], "Shared", "and keeps its name");
    assert_eq!(f.stored()["workspaces"].as_array().unwrap().len(), 1);

    // Linking it again changes nothing and says nothing.
    let pushes = f.pushes().len();
    let again = f
        .service
        .link_project(link("s1", &main, &format!("{b}/")))
        .await
        .unwrap();
    assert_eq!(again["linkedProjects"], json!([a, b]));
    assert_eq!(f.pushes().len(), pushes);
}

#[tokio::test]
async fn saving_a_chats_hidden_workspace_makes_it_visible_under_the_name() {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let hidden = f.service.link_project(link("s1", &main, &a)).await.unwrap();
    assert_eq!(hidden["hidden"], true);

    let saved = f
        .service
        .link_project(LinkRequest {
            save_as_workspace: true,
            name: Some("Saved".into()),
            ..link("s1", &main, &b)
        })
        .await
        .unwrap();
    assert_eq!(saved["id"], hidden["id"]);
    assert_eq!(saved["hidden"], false);
    assert_eq!(saved["name"], "Saved");
    assert_eq!(saved["linkedProjects"], json!([a, b]));

    // Without a name the saved workspace is called after what it spans.
    let (other_main, c) = (f.folder("m2"), f.folder("c"));
    f.service
        .link_project(link("s2", &other_main, &c))
        .await
        .unwrap();
    let saved = f
        .service
        .link_project(LinkRequest {
            save_as_workspace: true,
            ..link("s2", &other_main, &c)
        })
        .await
        .unwrap();
    assert_eq!(saved["hidden"], false);
    assert_eq!(saved["name"], "m2 + c");
}

#[tokio::test]
async fn linking_checks_the_folders_and_does_not_link_a_project_to_itself() {
    let f = Fixture::new();
    let (main, a) = (f.folder("main"), f.folder("a"));
    let missing = f.root.path().join("missing").to_string_lossy().into_owned();

    let refused = message_of(f.service.link_project(link("s1", &main, &missing)).await);
    assert!(refused.starts_with("The project to link is not an existing folder"));
    let refused = message_of(f.service.link_project(link("s1", &missing, &a)).await);
    assert!(refused.starts_with("The chat's project is not an existing folder"));
    let refused = message_of(f.service.link_project(link("s1", &main, &main)).await);
    assert_eq!(refused, "The main project cannot also be a linked project.");
    let refused = message_of(f.service.link_project(link("", &main, &a)).await);
    assert_eq!(refused, "sessionId is required.");

    // A chat in a workspace linking that workspace's own main project.
    let made = f.create("W", &main, &[&a]).await;
    f.service
        .map_session("s2", made["id"].as_str().unwrap(), &main)
        .await
        .unwrap();
    let refused = message_of(f.service.link_project(link("s2", &main, &main)).await);
    assert_eq!(
        refused,
        "This is already the main project of the environment."
    );
    // And a chat whose directory is not the workspace's main project.
    let refused = message_of(f.service.link_project(link("s2", &a, &main)).await);
    assert!(refused.contains("whose main project is another folder"));

    assert_eq!(f.stored()["workspaces"], json!([made]));
}

#[tokio::test]
async fn a_mapping_to_a_workspace_that_is_gone_is_replaced_by_a_new_link() {
    let f = Fixture::new();
    let (main, a) = (f.folder("main"), f.folder("a"));
    f.write_file(
        &json!({ "version": 1, "workspaces": [], "sessions": { "s1": "ghost" } }).to_string(),
    );
    let made = f.service.link_project(link("s1", &main, &a)).await.unwrap();
    assert_eq!(f.stored()["sessions"]["s1"], made["id"]);
}

// --- what a chat is started with -----------------------------------------------------------------

#[tokio::test]
async fn the_launch_plan_follows_the_stored_mapping_then_the_named_workspace() {
    let f = Fixture::new();
    let (main, other_main, a, b) = (
        f.folder("main"),
        f.folder("other"),
        f.folder("a"),
        f.folder("b"),
    );
    let one = f.create("One", &main, &[&a, &b]).await;
    let two = f.create("Two", &other_main, &[]).await;
    let (one_id, two_id) = (one["id"].as_str().unwrap(), two["id"].as_str().unwrap());

    // A plain chat has none.
    assert_eq!(f.service.launch_for("plain", &main, None).await, None);
    // A chat that has not sent yet gets the workspace its window names, when it is rooted there.
    let named = f
        .service
        .launch_for("new", &main, Some(one_id))
        .await
        .unwrap();
    assert_eq!(named.linked_projects, [a.clone(), b.clone()]);
    assert_eq!(
        named.args(),
        ["--add-dir", a.as_str(), "--add-dir", b.as_str()]
    );
    assert_eq!(
        named.env(),
        [(
            "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD".to_owned(),
            "1".to_owned()
        )]
    );
    assert_eq!(
        f.service.launch_for("new", &main, Some(two_id)).await,
        None,
        "rooted elsewhere"
    );
    assert_eq!(
        f.service.launch_for("new", &main, Some("ghost")).await,
        None
    );
    // Once mapped, the mapping wins over the name.
    f.service
        .map_session("mapped", one_id, &main)
        .await
        .unwrap();
    let launch = f
        .service
        .launch_for("mapped", &main, Some(two_id))
        .await
        .unwrap();
    assert_eq!(launch.workspace_id, one_id);
}

#[tokio::test]
async fn the_launch_plan_has_no_variable_when_the_switch_is_off_and_its_fingerprint_follows_the_list(
) {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let made = f.create("W", &main, &[&a]).await;
    let id = made["id"].as_str().unwrap().to_owned();
    f.service.map_session("s", &id, &main).await.unwrap();
    let launch = |changes: WorkspaceChanges| {
        let service = &f.service;
        let id = id.clone();
        async move {
            service
                .update(WorkspaceChanges { id, ..changes })
                .await
                .unwrap();
            service.launch_for("s", "", None).await.unwrap()
        }
    };

    let start = f.service.launch_for("s", &main, None).await.unwrap();
    let longer = launch(WorkspaceChanges {
        linked_projects: Some(vec![a.clone(), b.clone()]),
        ..WorkspaceChanges::default()
    })
    .await;
    assert_ne!(
        start.fingerprint(),
        longer.fingerprint(),
        "a new project restarts the CLI"
    );
    let reordered = launch(WorkspaceChanges {
        linked_projects: Some(vec![b, a]),
        ..WorkspaceChanges::default()
    })
    .await;
    assert_ne!(
        longer.fingerprint(),
        reordered.fingerprint(),
        "the order is the CLI's argv"
    );
    let off = launch(WorkspaceChanges {
        read_linked_claude_md: Some(false),
        ..WorkspaceChanges::default()
    })
    .await;
    assert_ne!(
        reordered.fingerprint(),
        off.fingerprint(),
        "so is the switch"
    );
    assert!(off.env().is_empty());
    let renamed = launch(WorkspaceChanges {
        name: Some("Another name".into()),
        ..WorkspaceChanges::default()
    })
    .await;
    assert_eq!(
        off.fingerprint(),
        renamed.fingerprint(),
        "a name changes nothing about the launch"
    );
}

#[tokio::test]
async fn visible_and_hidden_workspaces_list_their_chats_differently() {
    let f = Fixture::new();
    let (main, lib) = (f.folder("main"), f.folder("lib"));
    let visible = f.create("Visible", &main, &[&lib]).await;
    let hidden = f
        .service
        .link_project(link("hidden-chat", &main, &lib))
        .await
        .unwrap();
    let visible_id = visible["id"].as_str().unwrap();
    f.service
        .map_session("visible-chat", visible_id, &main)
        .await
        .unwrap();

    let snapshot = f.service.snapshot().await;
    assert_eq!(
        snapshot.visible_session_ids(),
        HashSet::from(["visible-chat".to_owned()])
    );
    assert_eq!(
        snapshot.session_ids_of(hidden["id"].as_str().unwrap()),
        HashSet::from(["hidden-chat".to_owned()])
    );
    assert_eq!(snapshot.workspaces.len(), 2, "both are sent to the windows");
}

#[tokio::test]
async fn a_linked_folder_that_is_gone_is_left_out_of_the_launch_but_stays_in_the_store() {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let made = f.create("W", &main, &[&a, &b]).await;
    f.service
        .map_session("s", made["id"].as_str().unwrap(), &main)
        .await
        .unwrap();
    let both = f.service.launch_for("s", &main, None).await.unwrap();
    assert_eq!(both.linked_projects, [a.clone(), b.clone()]);

    std::fs::remove_dir_all(&a).unwrap();
    let without = f.service.launch_for("s", &main, None).await.unwrap();
    assert_eq!(without.linked_projects, [b.clone()]);
    assert_ne!(
        both.fingerprint(),
        without.fingerprint(),
        "the CLI is out of date"
    );
    assert_eq!(
        f.stored()["workspaces"][0]["linkedProjects"],
        json!([a, b]),
        "the store still has it: the drive may come back"
    );

    // It comes back: the plan is what it was, and so is the fingerprint.
    std::fs::create_dir_all(&a).unwrap();
    let back = f.service.launch_for("s", &main, None).await.unwrap();
    assert_eq!(back, both);
    assert_eq!(back.fingerprint(), both.fingerprint());
    // A file where the folder was is not a folder either.
    std::fs::remove_dir_all(&a).unwrap();
    std::fs::write(&a, "x").unwrap();
    assert_eq!(
        f.service
            .launch_for("s", &main, None)
            .await
            .unwrap()
            .linked_projects,
        [b]
    );
}

#[tokio::test]
async fn an_update_that_sends_the_whole_list_is_not_refused_over_a_folder_that_is_gone() {
    let f = Fixture::new();
    let (main, a, b) = (f.folder("main"), f.folder("a"), f.folder("b"));
    let made = f.create("W", &main, &[&a, &b]).await;
    let id = made["id"].as_str().unwrap().to_owned();
    std::fs::remove_dir_all(&a).unwrap();

    // A rename that carries the list and the switch as they are.
    let renamed = f
        .service
        .update(WorkspaceChanges {
            id: id.clone(),
            name: Some("Renamed".into()),
            linked_projects: Some(vec![a.clone(), b.clone()]),
            read_linked_claude_md: Some(true),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    assert_eq!(
        renamed["linkedProjects"],
        json!([a, b]),
        "the folder stays listed"
    );
    // The same update with nothing to rename changes nothing.
    let pushes = f.pushes().len();
    f.service
        .update(WorkspaceChanges {
            id: id.clone(),
            name: Some("Renamed".into()),
            linked_projects: Some(vec![a.clone(), b.clone()]),
            read_linked_claude_md: Some(true),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    assert_eq!(f.pushes().len(), pushes);

    // A folder that is new to the list still has to be there.
    let missing = f
        .root
        .path()
        .join("never-was")
        .to_string_lossy()
        .into_owned();
    let refused = message_of(
        f.service
            .update(WorkspaceChanges {
                id,
                linked_projects: Some(vec![a, b, missing]),
                ..WorkspaceChanges::default()
            })
            .await,
    );
    assert!(refused.starts_with("A linked project is not an existing folder"));
}

// --- the start-up tidy ---------------------------------------------------------------------------

fn entry(id: &str, main: &str, hidden: bool) -> Value {
    json!({
        "id": id, "name": id, "mainProject": main, "linkedProjects": [],
        "readLinkedClaudeMd": true, "createdAt": "2026-10-01T00:00:00.000Z", "hidden": hidden,
        "futureKey": id
    })
}

fn ids(set: &[&str]) -> HashSet<String> {
    set.iter().map(|id| (*id).to_owned()).collect()
}

#[tokio::test]
async fn forgetting_unused_sessions_deletes_only_the_hidden_workspaces_left_without_any() {
    let f = Fixture::new();
    let main = f.folder("main");
    f.write_file(
        &json!({
            "version": 1,
            "futureTop": { "kept": true },
            "workspaces": [
                entry("seen", &main, false),
                entry("hidden-gone", &main, true),
                entry("hidden-kept", &main, true),
                entry("hidden-empty", &main, true),
                "not a workspace"
            ],
            "sessions": {
                "s-seen": "seen", "s-gone": "hidden-gone", "s-kept": "hidden-kept",
                "s-also-gone": "hidden-kept", "s-odd": 7, "s-dangling": "no-such"
            }
        })
        .to_string(),
    );

    // `s-seen` and `s-gone` are named as having no transcript, and so is `s-also-gone`; `s-nobody`
    // was never mapped. The rest are not looked at.
    let tidied = f
        .service
        .forget_unused(&ids(&["s-seen", "s-gone", "s-also-gone", "s-nobody"]))
        .await
        .unwrap();
    assert_eq!(
        tidied,
        Tidied {
            sessions: 3,
            workspaces: 2
        }
    );

    let saved = f.stored();
    assert_eq!(
        saved["sessions"],
        json!({ "s-kept": "hidden-kept", "s-odd": 7, "s-dangling": "no-such" }),
        "unknown mappings stay"
    );
    let remaining: Vec<&str> = saved["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap_or("-"))
        .collect();
    assert_eq!(
        remaining,
        ["seen", "hidden-kept", "-"],
        "a visible workspace is never deleted, even with no chat left; the stray entry stays"
    );
    assert_eq!(saved["futureTop"], json!({ "kept": true }));
    assert_eq!(saved["workspaces"][0]["futureKey"], "seen");
    assert_eq!(f.pushes().len(), 1, "the windows are told once");

    // The same call again changes nothing: no write, no push.
    let before = std::fs::read_to_string(f.file()).unwrap();
    let again = f
        .service
        .forget_unused(&ids(&["s-seen", "s-gone"]))
        .await
        .unwrap();
    assert_eq!(again, Tidied::default());
    assert_eq!(std::fs::read_to_string(f.file()).unwrap(), before);
    assert_eq!(f.pushes().len(), 1);
}

#[tokio::test]
async fn a_hidden_workspace_that_never_had_a_session_goes_even_when_no_session_does() {
    let f = Fixture::new();
    let main = f.folder("main");
    f.write_file(
        &json!({
            "version": 1,
            "workspaces": [entry("hidden-empty", &main, true), entry("seen", &main, false)],
            "sessions": {}
        })
        .to_string(),
    );
    let tidied = f.service.forget_unused(&HashSet::new()).await.unwrap();
    assert_eq!(
        tidied,
        Tidied {
            sessions: 0,
            workspaces: 1
        }
    );
    assert_eq!(f.stored()["workspaces"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_not_tidied() {
    let f = Fixture::new();
    for damaged in [
        "{not json",
        "[1, 2]",
        r#"{"workspaces":[],"sessions":["s"]}"#,
    ] {
        f.write_file(damaged);
        assert!(f.service.forget_unused(&ids(&["s"])).await.is_err());
        assert_eq!(std::fs::read_to_string(f.file()).unwrap(), damaged);
    }
    assert!(f.pushes().is_empty());
}

// --- a workspace that includes its project's chats -------------------------------------------------

#[tokio::test]
async fn a_folder_has_one_environment_and_other_workspaces_do_not_carry_the_key() {
    let f = Fixture::new();
    let (main, lib, site) = (f.folder("main"), f.folder("lib"), f.folder("site"));
    let environment = |name: &str, linked: &str| NewWorkspace {
        name: name.into(),
        main_project: main.clone(),
        linked_projects: vec![linked.to_owned()],
        read_linked_claude_md: None,
        includes_project_chats: true,
    };

    let plain = f.create("Plain", &main, &[&lib]).await;
    assert!(plain.get("includesProjectChats").is_none());

    let made = f.service.create(environment("Main", &lib)).await.unwrap();
    assert_eq!(made["includesProjectChats"], true);
    assert!(Workspace::from_value(&made).unwrap().includes_project_chats);

    let second = f
        .service
        .create(environment("Again", &site))
        .await
        .unwrap_err();
    assert_eq!(second.0, "This folder already belongs to an environment.");
    assert_eq!(f.stored()["workspaces"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_folder_opened_on_its_own_is_let_go_and_only_one_workspace_can_take_it_back() {
    let f = Fixture::new();
    let (main, lib) = (f.folder("main"), f.folder("lib"));
    let made = f
        .service
        .create(NewWorkspace {
            name: "Main".into(),
            main_project: main.clone(),
            linked_projects: vec![lib.clone()],
            read_linked_claude_md: None,
            includes_project_chats: true,
        })
        .await
        .unwrap();
    let id = made["id"].as_str().unwrap().to_owned();
    let change = |includes: bool| WorkspaceChanges {
        id: id.clone(),
        includes_project_chats: Some(includes),
        ..WorkspaceChanges::default()
    };

    let let_go = f.service.update(change(false)).await.unwrap();
    assert!(let_go.get("includesProjectChats").is_none());
    assert_eq!(let_go["name"], "Main");
    assert_eq!(let_go["linkedProjects"], json!([lib]));
    assert_eq!(f.stored()["workspaces"], json!([let_go]));
    let pushes = f.pushes().len();
    f.service.update(change(false)).await.unwrap();
    assert_eq!(f.pushes().len(), pushes, "letting go twice writes nothing");

    // Another workspace of the folder can now hold its chats, and then this one cannot.
    let other = f
        .service
        .create(NewWorkspace {
            name: "Other".into(),
            main_project: main.clone(),
            linked_projects: vec![lib.clone()],
            read_linked_claude_md: None,
            includes_project_chats: true,
        })
        .await
        .unwrap();
    assert_eq!(other["includesProjectChats"], true);
    let refused = message_of(f.service.update(change(true)).await);
    assert_eq!(refused, "This folder already belongs to an environment.");

    let other_id = other["id"].as_str().unwrap().to_owned();
    f.service
        .update(WorkspaceChanges {
            id: other_id,
            includes_project_chats: Some(false),
            ..WorkspaceChanges::default()
        })
        .await
        .unwrap();
    let taken_back = f.service.update(change(true)).await.unwrap();
    assert_eq!(taken_back["includesProjectChats"], true);
}
