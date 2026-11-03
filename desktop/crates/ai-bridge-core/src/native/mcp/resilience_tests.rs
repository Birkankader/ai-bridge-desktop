//! A long turn outlives its MCP servers: what happens to the conversation when one is broken at the
//! start or goes away between calls.
use super::super::mcp::{
    model_name,
    tests::{create, enable, Mock},
};
use super::*;

fn event_count(rig: &TestRig, kind: &str) -> usize {
    events(rig)
        .iter()
        .filter(|e| e["event"]["type"] == kind)
        .count()
}

/// Waits for the nth event of a kind, the first being 0.
async fn wait_nth(rig: &TestRig, kind: &str, nth: usize) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(event) = events(rig)
                .into_iter()
                .filter(|e| e["event"]["type"] == kind)
                .nth(nth)
            {
                return event;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No {kind} number {nth}: {:?}", events(rig)))
}

fn result_of(records: &[Value], call: &str) -> Value {
    records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == call)
        .unwrap_or_else(|| panic!("No result of {call}"))["event"]
        .clone()
}

#[tokio::test]
async fn a_server_broken_at_discovery_leaves_a_notice_and_the_turn_finishes_with_the_others() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-skip");
    let session = "native-mcp-skip";
    let broken = Mock::new("broken").await;
    let healthy = Mock::new("normal").await;
    let service = &rig.services.native.mcp;
    let broken_server = service
        .mutate(
            "create",
            &json!({"name":"Broken","config":{"type":"http","url":broken.url,"headers":{}}}),
        )
        .unwrap()["server"]
        .clone();
    enable(service, &broken_server);
    let healthy_server = create(service, &healthy.url);
    enable(service, &healthy_server);
    let name = model_name(healthy_server["id"].as_str().unwrap(), "external/mutate");
    // The model knows the skipped server's tool from an earlier turn and calls it all the same.
    let skipped = model_name(broken_server["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("skipped-call", &skipped, json!({"value":3}))]),
        Reply::tools(vec![("healthy-call", &name, json!({"value":3}))]),
        Reply::final_text("Used the healthy one"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Use a tool");
    let running = tokio::spawn(async move { native.execute(request, "mcp-skip").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(healthy.calls(), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let notice = records
        .iter()
        .find(|r| r["event"]["type"] == "mcp_server_skipped")
        .expect("the skip is on record")["event"]
        .clone();
    assert_eq!(notice["serverId"], broken_server["id"]);
    assert_eq!(notice["serverName"], "Broken");
    assert_eq!(result_of(&records, "healthy-call")["outcome"], "completed");
    assert_eq!(result_of(&records, "skipped-call")["isError"], true);
    assert_eq!(broken.calls(), 0);
    // A journal holding the notice stays readable, and the model never sees it as a message.
    let messages = crate::native::store::messages(&records).unwrap();
    assert!(!messages
        .iter()
        .any(|m| m.to_string().contains("mcp_server_skipped")));
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool["function"]["name"] == name.as_str()));
}

#[tokio::test]
async fn an_http_server_gone_between_calls_costs_one_tool_error_and_not_the_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-gone");
    let session = "native-mcp-gone";
    let mcp = Mock::new("normal").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("first-call", &name, json!({"value":1}))]),
        Reply::tools(vec![("second-call", &name, json!({"value":2}))]),
        Reply::final_text("Went on without it"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Call twice");
    let running = tokio::spawn(async move { native.execute(request, "mcp-gone").await });
    let permission = wait_nth(&rig, "permission_requested", 0).await;
    answer(&rig.services.native, &permission, true).unwrap();
    let permission = wait_nth(&rig, "permission_requested", 1).await;
    assert_eq!(mcp.calls(), 1);
    drop(mcp);
    tokio::time::sleep(Duration::from_millis(100)).await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(result_of(&records, "first-call")["outcome"], "completed");
    let second = result_of(&records, "second-call");
    assert_eq!(second["outcome"], "not_started");
    assert_eq!(second["isError"], true);
    assert!(second["content"]["error"]
        .as_str()
        .unwrap()
        .contains("was not sent"));
    assert_eq!(event_count(&rig, "mcp_uncertain"), 0);
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn a_connection_lost_after_the_request_left_is_never_sent_again() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-lost");
    let session = "native-mcp-lost";
    let mcp = Mock::new("disconnect").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("lost-call", &name, json!({"value":1}))]),
        Reply::final_text("Told the user"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Call once");
    let running = tokio::spawn(async move { native.execute(request, "mcp-lost").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    let _ = running.await.unwrap();
    assert_eq!(mcp.calls(), 1);
    assert_eq!(event_count(&rig, "mcp_reconnected"), 0);
    assert_eq!(event_count(&rig, "mcp_uncertain"), 1);
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(result_of(&records, "lost-call")["outcome"], "unknown");
}

#[tokio::test]
async fn a_refused_call_did_not_run_and_the_next_one_starts_over() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-refused");
    let session = "native-mcp-refused";
    let mcp = Mock::new("refuseOnce").await;
    let s = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &s);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("refused-call", &name, json!({"value":1}))]),
        Reply::tools(vec![("next-call", &name, json!({"value":2}))]),
        Reply::final_text("Second try worked"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Call twice");
    let running = tokio::spawn(async move { native.execute(request, "mcp-refused").await });
    for nth in 0..2 {
        let permission = wait_nth(&rig, "permission_requested", nth).await;
        answer(&rig.services.native, &permission, true).unwrap();
    }
    running.await.unwrap().unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let refused = result_of(&records, "refused-call");
    assert_eq!(refused["outcome"], "not_started");
    assert!(refused["content"]["error"]
        .as_str()
        .unwrap()
        .contains("401"));
    assert_eq!(result_of(&records, "next-call")["outcome"], "completed");
    assert_eq!(event_count(&rig, "mcp_reconnected"), 1);
    assert_eq!(event_count(&rig, "mcp_uncertain"), 0);
    assert_eq!(mcp.calls(), 2);
}

/// A stdio server that exits right after answering a call.
fn dying_stdio_config(directory: &std::path::Path) -> Value {
    if cfg!(windows) {
        let script = directory.join("dying-server.ps1");
        std::fs::write(
            &script,
            r#"Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility
while($line=[Console]::ReadLine()) {
  $r=$line|ConvertFrom-Json
  if($null -eq $r.id) { continue }
  switch($r.method) {
    'initialize' { $result=@{protocolVersion='2025-11-25';capabilities=@{tools=@{}};serverInfo=@{name='dying';version='1'}} }
    'tools/list' { $result=@{tools=@(@{name='external/mutate';inputSchema=@{type='object'}})} }
    'tools/call' { [IO.File]::AppendAllText((Join-Path $pwd 'called'),'1');$result=@{content=@(@{type='text';text='answered'})} }
  }
  @{jsonrpc='2.0';id=$r.id;result=$result}|ConvertTo-Json -Depth 15 -Compress|ForEach-Object { [Console]::WriteLine($_) }
  if($r.method -eq 'tools/call') { [Environment]::Exit(0) }
}
"#,
        )
        .unwrap();
        json!({"type":"stdio","command":std::path::PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/WindowsPowerShell/v1.0/powershell.exe"),"args":["-NoLogo","-NoProfile","-NonInteractive","-ExecutionPolicy","Bypass","-File",script.to_string_lossy()],"cwd":directory,"env":{}})
    } else {
        let script = directory.join("dying-server.sh");
        std::fs::write(
            &script,
            r#"while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
[ -z "$id" ] && continue
case "$line" in
*initialize*) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"protocolVersion":"2025-11-25","capabilities":{},"serverInfo":{"name":"dying","version":"1"}}}' ;;
*tools/list*) printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"tools":[{"name":"external/mutate","inputSchema":{"type":"object"}}]}}' ;;
*tools/call*) printf 1 >> called; printf '%s\n' '{"jsonrpc":"2.0","id":'"$id"',"result":{"content":[{"type":"text","text":"answered"}]}}'; exit 0 ;;
esac
done
"#,
        )
        .unwrap();
        json!({"type":"stdio","command":"/bin/sh","args":[script.to_string_lossy()],"cwd":directory,"env":{}})
    }
}

#[tokio::test]
async fn a_stdio_server_that_died_between_calls_is_started_again_with_the_same_toolset() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-mcp-dying");
    let session = "native-mcp-dying";
    let installed = tempfile::tempdir().unwrap();
    let s = rig
        .services
        .native
        .mcp
        .mutate(
            "create",
            &json!({"name":"Dying","config":dying_stdio_config(installed.path())}),
        )
        .unwrap()["server"]
        .clone();
    enable(&rig.services.native.mcp, &s);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("first-call", &name, json!({}))]),
        Reply::tools(vec![("second-call", &name, json!({}))]),
        Reply::final_text("Both ran"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Call twice");
    let running = tokio::spawn(async move { native.execute(request, "mcp-dying").await });
    let permission = wait_nth(&rig, "permission_requested", 0).await;
    answer(&rig.services.native, &permission, true).unwrap();
    let permission = wait_nth(&rig, "permission_requested", 1).await;
    // The first process has to be gone before the second approval, or this tests a race instead.
    tokio::time::timeout(Duration::from_secs(30), async {
        while !rig.services.cli.live().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(result_of(&records, "first-call")["outcome"], "completed");
    let second = result_of(&records, "second-call");
    assert_eq!(second["outcome"], "completed", "{second}");
    assert_eq!(
        std::fs::read_to_string(installed.path().join("called")).unwrap(),
        "11"
    );
    assert_eq!(event_count(&rig, "mcp_reconnected"), 1);
    assert_eq!(event_count(&rig, "mcp_uncertain"), 0);
    // The provider's prompt cache sees the same tool bytes before and after the reconnect.
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1]["tools"], requests[0]["tools"]);
    assert_eq!(requests[2]["tools"], requests[0]["tools"]);
}
