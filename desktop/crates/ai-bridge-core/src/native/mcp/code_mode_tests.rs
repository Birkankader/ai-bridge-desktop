//! Code Mode: a small tool list that does not move, and calls that pass through the same gates.
use super::super::mcp::{
    model_name,
    tests::{create, enable, stdio_config, Mock},
};
use super::*;

const TOOL: &str = "Coded/external/mutate";

fn setting(rig: &TestRig, on: bool) {
    let file = rig.paths.settings_file();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // Computer use is on and the sandbox off by default; both stay as the rig's own file has them,
    // so the tools differ only by the setting under test.
    std::fs::write(
        file,
        format!(
            "export default {{\"mcpCodeMode\":{on},\"computerUse\":false,\"commandSandbox\":true}};\n"
        ),
    )
    .unwrap();
}

fn server(rig: &TestRig, name: &str, directory: &std::path::Path, hold: bool) -> Value {
    let service = &rig.services.native.mcp;
    let s = service
        .mutate(
            "create",
            &json!({"name":name,"config":stdio_config(directory, hold)}),
        )
        .unwrap()["server"]
        .clone();
    enable(service, &s);
    s
}

fn names(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect()
}

fn result_of(rig: &TestRig, cwd: &str, session: &str, call: &str) -> Value {
    let records = rig.services.native.store.read(cwd, session).unwrap();
    let results = records
        .iter()
        .filter(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == call)
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 1, "one result for one call of the assistant");
    results[0]["event"].clone()
}

fn content_text(result: &Value) -> String {
    result["content"]["content"]
        .as_str()
        .unwrap_or_else(|| panic!("{result}"))
        .to_owned()
}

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

async fn plain_turn(rig: &TestRig, session: &str, cwd: &str, id: &str) {
    rig.services
        .native
        .clone()
        .execute(turn(session, cwd, "Hello"), id)
        .await
        .unwrap();
}

async fn finished(rig: &TestRig, session: &str) {
    rig.services.native.mcp.close_chat(session);
    tokio::time::timeout(Duration::from_secs(30), async {
        while !rig.services.cli.live().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn it_is_off_by_default_and_a_call_of_the_surface_then_is_refused() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-off");
    let session = "code-mode-off";
    let installed = tempfile::tempdir().unwrap();
    let s = server(&rig, "Coded", installed.path(), false);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("search", "mcp_search", json!({"query":""}))]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "off").await;
    let requests = gateway.requests.lock().unwrap().clone();
    let offered = names(&requests[0]);
    assert!(offered.contains(&model_name(s["id"].as_str().unwrap(), "external/mutate")));
    assert!(!offered.iter().any(|name| name == "mcp_search"));
    assert_eq!(
        result_of(&rig, &cwd, session, "search")["outcome"],
        "not_started"
    );
    finished(&rig, session).await;
}

#[tokio::test]
async fn a_project_settings_file_cannot_turn_it_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-project");
    let session = "code-mode-project";
    let project = std::path::Path::new(&cwd).join(".ai-bridge");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("settings.json"), r#"{"mcpCodeMode":true}"#).unwrap();
    let gateway = Gateway::new(vec![Reply::final_text("Done")]).await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "project").await;
    let requests = gateway.requests.lock().unwrap().clone();
    assert!(!names(&requests[0]).iter().any(|name| name == "mcp_search"));
}

#[tokio::test]
async fn a_search_finds_a_tool_outside_the_list_and_calls_no_server() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-search");
    let session = "code-mode-search";
    let installed = tempfile::tempdir().unwrap();
    let s = server(&rig, "Coded", installed.path(), false);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            ("words", "mcp_search", json!({"query":"mutate"})),
            ("none", "mcp_search", json!({"query":"zebra"})),
            ("bad", "mcp_search", json!({})),
        ]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    plain_turn(&rig, session, &cwd, "search").await;
    let requests = gateway.requests.lock().unwrap().clone();
    let offered = names(&requests[0]);
    assert!(!offered.contains(&model_name(s["id"].as_str().unwrap(), "external/mutate")));
    for surface in ["mcp_search", "mcp_run", "mcp_script"] {
        assert!(offered.iter().any(|name| name == surface), "{surface}");
    }
    // The server's name reaches the model outside the cached prefix.
    let messages = requests[0]["messages"].as_array().unwrap();
    let line = messages
        .iter()
        .position(|m| {
            m["content"]
                .as_str()
                .is_some_and(|text| text.contains("MCP servers connected this turn: Coded."))
        })
        .expect("the servers are named");
    assert!(line > 0);
    assert!(!requests[0]["tools"].to_string().contains("Coded"));

    let found = result_of(&rig, &cwd, session, "words");
    assert!(found["isError"] != true);
    let text = content_text(&found);
    assert!(text.contains(TOOL), "{text}");
    assert!(text.contains("inputSchema"), "{text}");
    assert!(text.contains("untrusted_mcp_content"), "{text}");
    assert!(content_text(&result_of(&rig, &cwd, session, "none")).contains("\"total\":0"));
    assert_eq!(result_of(&rig, &cwd, session, "bad")["isError"], true);
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|e| e["event"]["type"] == "permission_requested")
            .count(),
        0
    );
    assert!(!installed.path().join("called").exists());
    finished(&rig, session).await;
}

#[tokio::test]
async fn a_run_asks_like_any_call_and_one_declined_never_reaches_the_server() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-run");
    let session = "code-mode-run";
    let installed = tempfile::tempdir().unwrap();
    let s = server(&rig, "Coded", installed.path(), false);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            (
                "unknown",
                "mcp_run",
                json!({"tool":"Coded/nothing","arguments":{}}),
            ),
            ("direct", &name, json!({"value":0})),
            (
                "refused",
                "mcp_run",
                json!({"tool":TOOL,"arguments":{"value":1}}),
            ),
            (
                "allowed",
                "mcp_run",
                json!({"tool":TOOL,"arguments":{"value":2}}),
            ),
        ]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Run");
    let running = tokio::spawn(async move { native.execute(request, "run").await });
    let first = wait_nth(&rig, "permission_requested", 0).await;
    // The same exact card as a call from the tool list: its tool, its arguments, its server.
    assert_eq!(first["event"]["name"], name.as_str());
    assert_eq!(first["event"]["toolCallId"], "refused");
    assert_eq!(first["event"]["arguments"], json!({"value":1}));
    assert_eq!(first["event"]["preview"]["serverName"], "Coded");
    assert_eq!(
        first["event"]["preview"]["originalToolName"],
        "external/mutate"
    );
    answer(&rig.services.native, &first, false).unwrap();
    let second = wait_nth(&rig, "permission_requested", 1).await;
    assert!(!installed.path().join("called").exists());
    answer(&rig.services.native, &second, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(installed.path().join("called")).unwrap(),
        "1"
    );
    assert_eq!(
        result_of(&rig, &cwd, session, "unknown")["outcome"],
        "not_started"
    );
    assert_eq!(
        result_of(&rig, &cwd, session, "direct")["outcome"],
        "not_started"
    );
    assert_eq!(
        result_of(&rig, &cwd, session, "refused")["outcome"],
        "not_started"
    );
    let allowed = result_of(&rig, &cwd, session, "allowed");
    assert_eq!(allowed["outcome"], "completed");
    assert_eq!(allowed["mcp"]["originalToolName"], "external/mutate");
    finished(&rig, session).await;
}

#[tokio::test]
async fn a_script_asks_for_every_call_and_a_declined_call_is_thrown_at_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-script");
    let session = "code-mode-script";
    let installed = tempfile::tempdir().unwrap();
    let s = server(&rig, "Coded", installed.path(), false);
    let name = model_name(s["id"].as_str().unwrap(), "external/mutate");
    let code = format!(
        r#"
            let first = run_tool("{TOOL}", #{{ value: 1 }});
            print("first said " + first.text[0]);
            let said = "nothing";
            try {{ run_tool("{TOOL}", #{{ value: 2 }}); }} catch (e) {{ said = e; }}
            let missing = "";
            try {{ run_tool("Coded/nothing"); }} catch (e) {{ missing = e; }}
            #{{ first: first.structuredContent.value, said: said, missing: missing, found: search_tools("mutate")[0].name }}
        "#
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("script", "mcp_script", json!({"code":code}))]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Script");
    let running = tokio::spawn(async move { native.execute(request, "script").await });
    let first = wait_nth(&rig, "permission_requested", 0).await;
    assert_eq!(first["event"]["name"], name.as_str());
    assert_eq!(first["event"]["arguments"], json!({"value":1}));
    answer(&rig.services.native, &first, true).unwrap();
    let second = wait_nth(&rig, "permission_requested", 1).await;
    assert_eq!(second["event"]["arguments"], json!({"value":2}));
    assert_eq!(second["event"]["toolCallId"], "script");
    answer(&rig.services.native, &second, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(installed.path().join("called")).unwrap(),
        "1",
        "the declined call never reached the server"
    );
    let result = result_of(&rig, &cwd, session, "script");
    assert_eq!(result["outcome"], "completed");
    let text = content_text(&result);
    assert!(text.contains("untrusted_mcp_content"), "{text}");
    assert!(
        text.contains(r#"\"first\":42"#) || text.contains(r#""first":42"#),
        "{text}"
    );
    assert!(text.contains("declined"), "{text}");
    assert!(text.contains("first said stdio result"), "{text}");
    assert!(text.contains(TOOL), "{text}");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let steps = records
        .iter()
        .filter(|r| r["event"]["type"] == "mcp_script_call")
        .collect::<Vec<_>>();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["event"]["outcome"], "completed");
    assert_eq!(steps[1]["event"]["outcome"], "not_started");
    // Each response is on record, whole, as for any MCP call.
    assert!(records.iter().any(|r| r["event"]["type"] == "mcp_response"
        && r["event"]["method"] == "tools/call"
        && r["event"]["toolCallId"] == "script"
        && r["event"]["raw"]["unknown"] == "stdio-kept"));
    // The conversation stays one the provider accepts: the journal is read back, and the next
    // request has one tool message for the one tool call.
    let requests = gateway.requests.lock().unwrap().clone();
    let tool_messages = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .count();
    assert_eq!(tool_messages, 1);
    assert!(crate::native::compaction::context::validate(&records, Some(session)).is_ok());
    finished(&rig, session).await;
}

#[tokio::test]
async fn a_script_that_fails_tells_the_model_what_it_already_did_and_the_turn_goes_on() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-fails");
    let session = "code-mode-fails";
    let installed = tempfile::tempdir().unwrap();
    server(&rig, "Coded", installed.path(), false);
    let after_a_call = format!(r#"run_tool("{TOOL}", #{{ value: 1 }}); throw "broke";"#);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            ("syntax", "mcp_script", json!({"code":"let ="})),
            (
                "import",
                "mcp_script",
                json!({"code":"import \"fs\" as fs;"}),
            ),
            ("empty", "mcp_script", json!({})),
            ("after", "mcp_script", json!({"code":after_a_call})),
        ]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Script");
    let running = tokio::spawn(async move { native.execute(request, "fails").await });
    let card = wait_nth(&rig, "permission_requested", 0).await;
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    for call in ["syntax", "import", "empty"] {
        let result = result_of(&rig, &cwd, session, call);
        assert_eq!(result["isError"], true, "{call}");
        assert_eq!(result["outcome"], "not_started", "{call}");
    }
    let after = result_of(&rig, &cwd, session, "after");
    assert_eq!(after["isError"], true);
    assert_eq!(after["outcome"], "error", "a call had run");
    let text = content_text(&after);
    assert!(text.contains("broke"), "{text}");
    assert!(text.contains(TOOL), "{text}");
    assert!(text.contains("completed"), "{text}");
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
    finished(&rig, session).await;
}

#[tokio::test]
async fn the_tool_list_stays_the_same_bytes_whatever_the_servers_and_the_setting_do() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-bytes");
    let session = "code-mode-bytes";
    let gateway = Gateway::new(vec![
        Reply::final_text("One"),
        Reply::final_text("Two"),
        Reply::final_text("Three"),
        Reply::final_text("Four"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    plain_turn(&rig, session, &cwd, "bytes-one").await;
    // A server added in the middle of the chat.
    let installed = tempfile::tempdir().unwrap();
    let s = server(&rig, "Coded", installed.path(), false);
    plain_turn(&rig, session, &cwd, "bytes-two").await;
    // Gone again.
    rig.services
        .native
        .mcp
        .mutate(
            "enable",
            &json!({"serverId":s["id"],"revision":s["revision"],"enabled":false}),
        )
        .unwrap();
    plain_turn(&rig, session, &cwd, "bytes-three").await;
    // The setting turned off: the chat keeps what it started with.
    setting(&rig, false);
    plain_turn(&rig, session, &cwd, "bytes-four").await;
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 4);
    let first = requests[0]["tools"].to_string();
    for request in &requests[1..] {
        assert_eq!(request["tools"].to_string(), first);
    }
    assert!(names(&requests[3]).iter().any(|name| name == "mcp_search"));
    // Only the turn's own line names the server, and it is not part of the prefix.
    let frozen = |request: &Value| -> Vec<Value> {
        request["messages"]
            .as_array()
            .unwrap()
            .iter()
            .take_while(|message| message["role"] == "system")
            .cloned()
            .collect()
    };
    assert_eq!(frozen(&requests[1])[0], frozen(&requests[0])[0]);
    finished(&rig, session).await;
}

#[tokio::test]
async fn servers_too_large_for_the_tool_list_are_all_reachable_and_cost_it_nothing() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-large");
    let session = "code-mode-large";
    let many = Mock::new("many").await;
    let healthy = Mock::new("normal").await;
    let service = &rig.services.native.mcp;
    let first = create(service, &many.url);
    enable(service, &first);
    let second = service
        .mutate(
            "create",
            &json!({"name":"Second","config":{"type":"http","url":healthy.url,"headers":{}}}),
        )
        .unwrap()["server"]
        .clone();
    enable(service, &second);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            ("everything", "mcp_search", json!({"query":"","limit":50})),
            ("second", "mcp_search", json!({"query":"Second"})),
        ]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    plain_turn(&rig, session, &cwd, "large").await;
    let requests = gateway.requests.lock().unwrap().clone();
    let surface = names(&requests[0]);
    assert!(surface.len() < crate::native::mcp::MAX_TOOLS / 2);
    assert!(!requests[0]["tools"].to_string().contains("tool5"));
    let listed = content_text(&result_of(&rig, &cwd, session, "everything"));
    let total =
        crate::native::mcp::MAX_TOOLS - crate::native::tools::ToolExecutor::definitions().len() + 1;
    assert!(
        listed.contains(&format!("\\\"total\\\":{total}"))
            || listed.contains(&format!("\"total\":{total}")),
        "{listed}"
    );
    assert!(
        content_text(&result_of(&rig, &cwd, session, "second")).contains("Second/external/mutate")
    );
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|e| e["event"]["type"] == "mcp_server_skipped")
            .count(),
        0
    );
    rig.services.native.mcp.close_chat(session);
}

#[tokio::test]
async fn a_chat_that_started_without_it_stays_without_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-keeps-off");
    let session = "code-mode-keeps-off";
    let gateway = Gateway::new(vec![Reply::final_text("One"), Reply::final_text("Two")]).await;
    configure(&rig, &gateway, session, &cwd);
    plain_turn(&rig, session, &cwd, "keeps-one").await;
    setting(&rig, true);
    plain_turn(&rig, session, &cwd, "keeps-two").await;
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests[1]["tools"], requests[0]["tools"]);
    assert!(!names(&requests[1]).iter().any(|name| name == "mcp_search"));
}

#[tokio::test]
async fn a_plan_turn_has_no_surface_and_the_chat_is_still_in_code_mode_after_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-plan");
    let session = "code-mode-plan";
    let installed = tempfile::tempdir().unwrap();
    server(&rig, "Coded", installed.path(), false);
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "sneak",
            "mcp_run",
            json!({"tool":TOOL,"arguments":{}}),
        )]),
        Reply::final_text("Planned"),
        Reply::final_text("Normal"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    let mut request = turn(session, &cwd, "Plan");
    request.mode = Some("plan".into());
    rig.services
        .native
        .clone()
        .execute(request, "plan-one")
        .await
        .unwrap();
    assert_eq!(
        result_of(&rig, &cwd, session, "sneak")["outcome"],
        "not_started"
    );
    assert!(!installed.path().join("called").exists());
    setting(&rig, false);
    plain_turn(&rig, session, &cwd, "plan-two").await;
    let requests = gateway.requests.lock().unwrap().clone();
    assert!(!names(&requests[0]).iter().any(|name| name == "mcp_search"));
    assert!(names(&requests[2]).iter().any(|name| name == "mcp_search"));
    finished(&rig, session).await;
}

#[tokio::test]
async fn a_hook_that_refuses_a_call_of_a_script_stops_that_call_only() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-hook");
    let session = "code-mode-hook";
    let installed = tempfile::tempdir().unwrap();
    server(&rig, "Coded", installed.path(), false);
    let reason = if cfg!(windows) {
        "[Console]::Error.WriteLine('not this one'); exit 2"
    } else {
        "printf '%s\\n' 'not this one' >&2; exit 2"
    };
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("native-hooks.json"),
        json!({"hooks":{"PreToolUse":[{"matcher":"mcp__.*|mcp_[0-9a-f].*","hooks":[{"type":"command","command":reason}]}]}})
            .to_string(),
    )
    .unwrap();
    rig.services.native.hooks.enable_as_shown().unwrap();
    let code = format!(
        r#"let said = ""; try {{ run_tool("{TOOL}", #{{ value: 1 }}); }} catch (e) {{ said = e; }} said"#
    );
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("script", "mcp_script", json!({"code":code}))]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    plain_turn(&rig, session, &cwd, "hook").await;
    let result = result_of(&rig, &cwd, session, "script");
    assert_eq!(result["outcome"], "completed", "{result}");
    assert!(content_text(&result).contains("not this one"), "{result}");
    assert!(!installed.path().join("called").exists());
    assert_eq!(
        events(&rig)
            .iter()
            .filter(|e| e["event"]["type"] == "permission_requested")
            .count(),
        0
    );
    finished(&rig, session).await;
}

#[tokio::test]
async fn stopping_the_turn_ends_a_script_that_never_stops() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-stop");
    let session = "code-mode-stop";
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "script",
        "mcp_script",
        json!({"code":"loop { }"}),
    )])])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Script");
    let running = tokio::spawn(async move { native.execute(request, "stop").await });
    wait_nth(&rig, "tool_started", 0).await;
    let started = std::time::Instant::now();
    assert!(rig.services.native.stop(session));
    let _ = running.await.unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "the script's own limit did not end it"
    );
    let result = result_of(&rig, &cwd, session, "script");
    assert_eq!(result["isError"], true);
    assert_eq!(result["outcome"], "not_started");
}

#[tokio::test]
async fn a_call_of_a_script_with_no_answer_has_an_unknown_outcome_on_record() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("code-mode-unknown");
    let session = "code-mode-unknown";
    let installed = tempfile::tempdir().unwrap();
    server(&rig, "Coded", installed.path(), true);
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "script",
        "mcp_script",
        json!({"code":format!(r#"run_tool("{TOOL}", #{{ value: 1 }}); run_tool("{TOOL}", #{{ value: 2 }})"#)}),
    )])])
    .await;
    configure(&rig, &gateway, session, &cwd);
    setting(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "Script");
    let running = tokio::spawn(async move { native.execute(request, "unknown").await });
    let card = wait_nth(&rig, "permission_requested", 0).await;
    answer(&rig.services.native, &card, true).unwrap();
    let called = installed.path().join("called");
    tokio::time::timeout(Duration::from_secs(60), async {
        while !called.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(rig.services.native.stop(session));
    let _ = running.await.unwrap();
    let result = result_of(&rig, &cwd, session, "script");
    assert_eq!(result["outcome"], "unknown", "{result}");
    assert_eq!(
        wait_nth(&rig, "mcp_uncertain", 0).await["event"]["toolCallId"],
        "script"
    );
    assert_eq!(
        std::fs::read_to_string(&called).unwrap(),
        "1",
        "never sent again, never the next"
    );
    // What it may have done keeps no kept connection: it ended with the turn.
    tokio::time::timeout(Duration::from_secs(30), async {
        while !rig.services.cli.live().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_child_keeps_the_tool_list_its_allow_list_narrows() {
    let rig = TestRig::new();
    let installed = tempfile::tempdir().unwrap();
    setting(&rig, true);
    let s = server(&rig, "Coded", installed.path(), false);
    let roots = vec![rig.project_dir("code-mode-child").into()];
    let mut clients = rig
        .services
        .native
        .mcp
        .connect_chat(
            None,
            &roots,
            crate::native::mcp::ToolsetScope {
                plan: false,
                web_search: false,
                code_search: false,
                delegated: true,
                command_sandbox: true,
            },
            Default::default(),
            None,
            &mut |_| Ok(()),
        )
        .await
        .unwrap();
    let offered = clients
        .snapshot
        .definitions
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(offered.contains(&model_name(s["id"].as_str().unwrap(), "external/mutate")));
    assert!(!offered.iter().any(|name| name == "mcp_search"));
    assert!(clients.snapshot.code_mode.is_none());
    rig.services.native.mcp.release(&mut clients).await;
}

#[test]
fn a_chat_takes_its_mode_from_its_last_toolset_and_only_a_new_one_from_the_setting() {
    use crate::native::mcp::code_mode::for_chat;
    let snapshot = |extra: Value| {
        let mut event = json!({"type":"toolset_snapshot","toolsetId":"x"});
        event
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({"event":event})
    };
    assert!(for_chat(&[], true));
    assert!(!for_chat(&[], false));
    assert!(!for_chat(&[snapshot(json!({}))], true));
    assert!(for_chat(&[snapshot(json!({"codeMode":true}))], false));
    assert!(for_chat(
        &[snapshot(json!({})), snapshot(json!({"codeMode":true}))],
        false
    ));
}
