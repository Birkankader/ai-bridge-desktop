//! A chat keeps its servers between turns, and what that must never cost it.
use super::super::mcp::{
    model_name,
    tests::{enable, stdio_config},
};
use super::*;

fn stdio_server(rig: &TestRig, name: &str, directory: &std::path::Path) -> Value {
    let service = &rig.services.native.mcp;
    let s = service
        .mutate(
            "create",
            &json!({"name":name,"config":stdio_config(directory, false)}),
        )
        .unwrap()["server"]
        .clone();
    enable(service, &s);
    s
}

fn count(rig: &TestRig, kind: &str) -> usize {
    events(rig)
        .iter()
        .filter(|e| e["event"]["type"] == kind)
        .count()
}

async fn wait_live(rig: &TestRig, wanted: usize) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while rig.services.cli.live().len() != wanted {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{} live processes", rig.services.cli.live().len()));
}

/// One finished turn that makes no tool call.
async fn plain_turn(rig: &TestRig, session: &str, cwd: &str, id: &str) {
    rig.services
        .native
        .clone()
        .execute(turn(session, cwd, "Hello"), id)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_chat_keeps_one_server_process_across_its_turns() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-pool");
    let session = "native-mcp-pool";
    let installed = tempfile::tempdir().unwrap();
    let s = stdio_server(&rig, "Kept", installed.path());
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("first-call", &name, json!({"value":1}))]),
        Reply::final_text("One"),
        Reply::tools(vec![("second-call", &name, json!({"value":2}))]),
        Reply::final_text("Two"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "One");
    let running = tokio::spawn(async move { native.execute(request, "pool-one").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    let pids = rig.services.cli.live().pids();
    assert_eq!(pids.len(), 1, "the server waits for the next turn");
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Two");
    let running = tokio::spawn(async move { native.execute(request, "pool-two").await });
    let second = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = events(&rig)
                .into_iter()
                .filter(|e| e["event"]["type"] == "permission_requested")
                .nth(1)
            {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    answer(&rig.services.native, &second, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(rig.services.cli.live().pids(), pids, "the same process");
    assert_eq!(
        std::fs::read_to_string(installed.path().join("called")).unwrap(),
        "11"
    );
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let initialized = records
        .iter()
        .filter(|r| r["event"]["type"] == "mcp_response" && r["event"]["method"] == "initialize")
        .count();
    assert_eq!(initialized, 1, "started once");
    let listed = records
        .iter()
        .filter(|r| r["event"]["type"] == "mcp_response" && r["event"]["method"] == "tools/list")
        .count();
    assert_eq!(listed, 2, "each turn reads the catalogue again");
    assert_eq!(count(&rig, "mcp_reconnected"), 0);
    // The provider's prefix cache sees the same tool bytes from both turns.
    {
        let requests = gateway.requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert_eq!(requests[2]["tools"], requests[0]["tools"]);
    }
    rig.services.native.mcp.close_chat(session);
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn a_grant_revoked_between_turns_ends_the_connection_and_it_is_not_used() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-revoked");
    let session = "native-mcp-revoked";
    let installed = tempfile::tempdir().unwrap();
    let s = stdio_server(&rig, "Revoked", installed.path());
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::final_text("One"),
        Reply::final_text("Two"),
        Reply::final_text("Three"),
        Reply::final_text("Four"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "revoked-one").await;
    wait_live(&rig, 1).await;
    // Through Settings: it ends at once, with no turn running.
    rig.services
        .native
        .mcp
        .mutate(
            "enable",
            &json!({"serverId":s["id"],"revision":s["revision"],"enabled":false}),
        )
        .unwrap();
    wait_live(&rig, 0).await;
    plain_turn(&rig, session, &cwd, "revoked-two").await;
    assert_eq!(rig.services.cli.live().len(), 0);
    let has_tool = |request: &Value| {
        request["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["function"]["name"] == name.as_str())
    };
    {
        let requests = gateway.requests.lock().unwrap();
        assert!(has_tool(&requests[0]));
        assert!(!has_tool(&requests[1]));
    }
    // Behind the app's back: the grant file no longer holds it, and the kept process is not asked.
    enable(&rig.services.native.mcp, &s);
    plain_turn(&rig, session, &cwd, "revoked-three").await;
    wait_live(&rig, 1).await;
    let grants = rig.services.paths.data_dir().join("native-mcp-grants.json");
    std::fs::write(&grants, "{}").unwrap();
    let called = installed.path().join("called");
    plain_turn(&rig, session, &cwd, "revoked-four").await;
    wait_live(&rig, 0).await;
    assert!(!called.exists());
    let requests = gateway.requests.lock().unwrap();
    assert!(!has_tool(&requests[3]));
}

#[tokio::test]
async fn a_changed_configuration_gets_a_new_process() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-changed");
    let session = "native-mcp-changed";
    let installed = tempfile::tempdir().unwrap();
    let s = stdio_server(&rig, "Changed", installed.path());
    let gateway = Gateway::new(vec![Reply::final_text("One"), Reply::final_text("Two")]).await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "changed-one").await;
    let before = rig.services.cli.live().pids();
    assert_eq!(before.len(), 1);
    let service = &rig.services.native.mcp;
    let updated = service
        .mutate(
            "update",
            &json!({"serverId":s["id"],"revision":s["revision"],"name":"Changed again","config":s["config"]}),
        )
        .unwrap()["server"]
        .clone();
    wait_live(&rig, 0).await;
    enable(service, &updated);
    plain_turn(&rig, session, &cwd, "changed-two").await;
    let after = rig.services.cli.live().pids();
    assert_eq!(after.len(), 1);
    assert_ne!(after, before);
    service.close_chat(session);
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn a_server_that_crashed_between_turns_restarts_on_the_next_one() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-crash");
    let session = "native-mcp-crash";
    let installed = tempfile::tempdir().unwrap();
    let s = stdio_server(&rig, "Crashing", installed.path());
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::final_text("One"),
        Reply::tools(vec![("after-crash", &name, json!({"value":1}))]),
        Reply::final_text("Two"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "crash-one").await;
    let before = rig.services.cli.live().pids();
    assert_eq!(before.len(), 1);
    rig.services.cli.live().kill_all();
    wait_live(&rig, 0).await;
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Two");
    let running = tokio::spawn(async move { native.execute(request, "crash-two").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(count(&rig, "mcp_reconnected"), 1);
    assert_eq!(count(&rig, "mcp_server_skipped"), 0);
    let after = rig.services.cli.live().pids();
    assert_eq!(after.len(), 1);
    assert_ne!(after, before);
    assert_eq!(
        std::fs::read_to_string(installed.path().join("called")).unwrap(),
        "1"
    );
    rig.services.native.mcp.close_chat(session);
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn one_server_that_cannot_come_back_fails_neither_the_turn_nor_the_other_server() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-gone-for-good");
    let session = "native-mcp-gone-for-good";
    let gone = tempfile::tempdir().unwrap();
    let healthy_dir = tempfile::tempdir().unwrap();
    stdio_server(&rig, "Gone", gone.path());
    let healthy = stdio_server(&rig, "Healthy", healthy_dir.path());
    let name = model_name(healthy["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::final_text("One"),
        Reply::tools(vec![("healthy-call", &name, json!({"value":1}))]),
        Reply::final_text("Two"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "gone-one").await;
    assert_eq!(rig.services.cli.live().len(), 2);
    rig.services.cli.live().kill_all();
    wait_live(&rig, 0).await;
    // The program's script is gone, so the restart cannot get an answer.
    std::fs::remove_file(gone.path().join(if cfg!(windows) {
        "tool-server.ps1"
    } else {
        "tool-server.sh"
    }))
    .unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Two");
    let running = tokio::spawn(async move { native.execute(request, "gone-two").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(count(&rig, "mcp_server_skipped"), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == "healthy-call")
        .unwrap();
    assert_eq!(result["event"]["outcome"], "completed");
    rig.services.native.mcp.close_chat(session);
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn an_idle_chat_gives_its_servers_up_and_a_later_turn_starts_them_again() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-idle");
    let session = "native-mcp-idle";
    let installed = tempfile::tempdir().unwrap();
    stdio_server(&rig, "Idle", installed.path());
    let gateway = Gateway::new(vec![Reply::final_text("One"), Reply::final_text("Two")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .mcp
        .set_pool_idle_limit(Duration::from_millis(300));
    plain_turn(&rig, session, &cwd, "idle-one").await;
    wait_live(&rig, 0).await;
    plain_turn(&rig, session, &cwd, "idle-two").await;
    assert_eq!(count(&rig, "mcp_server_skipped"), 0);
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn a_plan_turn_has_no_server_tools_and_leaves_the_kept_process_alone() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-plan-pool");
    let session = "native-mcp-plan-pool";
    let installed = tempfile::tempdir().unwrap();
    let s = stdio_server(&rig, "Planned", installed.path());
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::final_text("One"),
        Reply::final_text("Plan"),
        Reply::final_text("Three"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "plan-one").await;
    let pids = rig.services.cli.live().pids();
    let mut request = turn(session, &cwd, "Plan it");
    request.mode = Some("plan".into());
    rig.services
        .native
        .clone()
        .execute(request, "plan-two")
        .await
        .unwrap();
    assert_eq!(rig.services.cli.live().pids(), pids);
    plain_turn(&rig, session, &cwd, "plan-three").await;
    assert_eq!(rig.services.cli.live().pids(), pids);
    {
        let requests = gateway.requests.lock().unwrap();
        let has_tool = |request: &Value| {
            request["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["function"]["name"] == name.as_str())
        };
        assert!(has_tool(&requests[0]));
        assert!(!has_tool(&requests[1]));
        assert_eq!(requests[2]["tools"], requests[0]["tools"]);
    }
    rig.services.native.mcp.close_chat(session);
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn a_connection_with_an_answer_still_owed_is_not_kept() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-owed");
    let session = "native-mcp-owed";
    let installed = tempfile::tempdir().unwrap();
    let service = &rig.services.native.mcp;
    let s = service
        .mutate(
            "create",
            &json!({"name":"Owing","config":stdio_config(installed.path(), true)}),
        )
        .unwrap()["server"]
        .clone();
    enable(service, &s);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "held-call",
        &name,
        json!({"value":1}),
    )])])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Hold");
    let running = tokio::spawn(async move { native.execute(request, "owed").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    wait_event(&rig, "tool_started").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    rig.services.native.stop(session);
    let _ = running.await.unwrap();
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn the_app_stopping_ends_what_the_chats_kept() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-quit");
    let session = "native-mcp-quit";
    let installed = tempfile::tempdir().unwrap();
    stdio_server(&rig, "Quit", installed.path());
    let gateway = Gateway::new(vec![Reply::final_text("One")]).await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "quit-one").await;
    assert_eq!(rig.services.cli.live().len(), 1);
    rig.services.native.stop_all();
    wait_live(&rig, 0).await;
}

/// D5: a plugin turned off removes its servers through the configuration store, past the service
/// that ends their processes, which lived on for up to the idle time.
#[tokio::test]
async fn a_server_removed_outside_the_service_ends_its_kept_process() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-removed");
    let installed = tempfile::tempdir().unwrap();
    let server = stdio_server(&rig, "Removed", installed.path());
    let gateway = Gateway::new(vec![Reply::final_text("One"), Reply::final_text("Two")]).await;
    configure(&rig, &gateway, "native-mcp-removed", &cwd);
    plain_turn(&rig, "native-mcp-removed", &cwd, "removed-one").await;
    assert_eq!(rig.services.cli.live().len(), 1);
    rig.services
        .native
        .mcp
        .config
        .mutate(
            "delete",
            &json!({"serverId":server["id"],"revision":server["revision"]}),
        )
        .unwrap();
    // The next turn of another chat notices it, as a plugin change at turn start does.
    configure(&rig, &gateway, "native-mcp-other", &cwd);
    plain_turn(&rig, "native-mcp-other", &cwd, "removed-two").await;
    wait_live(&rig, 0).await;
}

#[tokio::test]
async fn deleting_a_chat_ends_its_server() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-deleted");
    let session = "native-mcp-deleted";
    let installed = tempfile::tempdir().unwrap();
    stdio_server(&rig, "Deleted", installed.path());
    let gateway = Gateway::new(vec![Reply::final_text("One")]).await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "deleted-one").await;
    assert_eq!(rig.services.cli.live().len(), 1);
    rig.services.connections.add("main");
    rig.router()
        .handle(
            "main",
            crate::testing::envelope(
                "DELETE_SESSION",
                Some("delete"),
                json!({"workingDir":cwd,"sessionId":session}),
            ),
        )
        .await;
    assert!(!rig.services.native.store.exists(&cwd, session));
    wait_live(&rig, 0).await;
}
