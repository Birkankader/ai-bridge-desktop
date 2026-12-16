//! Computer use in a built-in chat: a stdio fixture in place of the helper program, the real MCP
//! path, approvals, journal and provider view.
use super::super::compaction::context::{project, Summary};
use super::super::mcp::{computer_use::SERVER_ID, model_name};
use super::*;

/// A 1×1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn fixture(directory: &std::path::Path) -> (String, Vec<String>) {
    let result = format!(
        r#"{{"content":[{{"type":"image","data":"{PNG}","mimeType":"image/png"}},{{"type":"text","text":"Screen size 1280x800"}}]}}"#
    );
    let tools =
        r#"{"tools":[{"name":"screenshot","inputSchema":{"type":"object","properties":{}}}]}"#;
    let init = r#"{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"computer-use","version":"1"}}"#;
    if cfg!(windows) {
        let script = directory.join("computer-use.ps1");
        std::fs::write(
            &script,
            format!(
                r#"Import-Module Microsoft.PowerShell.Utility
while($line=[Console]::ReadLine()) {{
  $r=$line|ConvertFrom-Json
  if($null -eq $r.id) {{ continue }}
  $result=switch($r.method) {{
    'initialize' {{ '{init}' }}
    'tools/list' {{ '{tools}' }}
    'tools/call' {{ '{result}' }}
    default {{ '{{"tools":[]}}' }}
  }}
  [Console]::WriteLine('{{"jsonrpc":"2.0","id":' + $r.id + ',"result":' + $result + '}}')
}}
"#
            ),
        )
        .unwrap();
        (
            std::path::PathBuf::from(std::env::var("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe")
                .to_string_lossy()
                .into_owned(),
            [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script.to_string_lossy(),
            ]
            .map(str::to_owned)
            .to_vec(),
        )
    } else {
        let script = directory.join("computer-use.sh");
        std::fs::write(
            &script,
            format!(
                r#"while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
[ -z "$id" ] && continue
case "$line" in
*'"initialize"'*) result='{init}' ;;
*'tools/list'*) result='{tools}' ;;
*'tools/call'*) result='{result}' ;;
*) result='{{"tools":[]}}' ;;
esac
printf '{{"jsonrpc":"2.0","id":%s,"result":%s}}\n' "$id" "$result"
done
"#
            ),
        )
        .unwrap();
        (
            "/bin/sh".to_owned(),
            vec![script.to_string_lossy().into_owned()],
        )
    }
}

/// Replaces the settings file, so it goes after `configure`, which writes that file too.
fn turn_on(rig: &TestRig, on: bool) {
    let file = rig.paths.settings_file();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        file,
        format!("export default {{\"computerUse\":{on},\"computerUseFullControl\":false}};\n"),
    )
    .unwrap();
}

fn hand_over(rig: &TestRig) {
    let file = rig.paths.settings_file();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        file,
        "export default {\"computerUse\":true,\"computerUseFullControl\":true};\n",
    )
    .unwrap();
}

fn offered(requests: &[Value], index: usize) -> bool {
    let name = model_name(SERVER_ID, "screenshot");
    requests[index]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool["function"]["name"] == name)
}

#[tokio::test]
async fn a_screenshot_needs_approval_stays_out_of_the_journal_and_reaches_the_next_request() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use");
    let session = "native-computer-use";
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("shot", &name, json!({}))]),
        Reply::final_text("I can see the screen"),
        Reply::final_text("branch point"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    turn_on(&rig, true);
    // The fixture stands in for the model's image input being on.
    rig.services
        .native
        .config
        .update(&json!({"imageInput":true}))
        .unwrap();
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "look at the screen");
    let running = tokio::spawn(async move { native.execute(request, "computer-use").await });
    let permission = wait_event(&rig, "permission_requested").await;
    assert_eq!(permission["event"]["preview"]["serverName"], "Computer use");
    assert_eq!(
        permission["event"]["preview"]["originalToolName"],
        "screenshot"
    );
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let result = records
        .iter()
        .find(|record| record["event"]["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["event"]["isError"], false);
    assert!(result["event"]["mcp"]["roundTripMs"].is_u64());
    assert!(result["event"]["mcp"]["beforeDispatchMs"].is_u64());
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "computer_use_timing"
            && r["event"]["firstFrameMs"].is_u64()
            && r["event"]["modelMs"].is_u64()));
    let image = &result["event"]["content"]["images"][0];
    assert_eq!(image["mimeType"], "image/png");
    assert!(!result["event"]["content"]["content"]
        .as_str()
        .unwrap()
        .contains("\"image\":1"));

    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    assert!(dir.join(image["path"].as_str().unwrap()).is_file());
    let journal = std::fs::read_to_string(dir.join("journal.jsonl")).unwrap();
    assert!(!journal.contains(PNG), "the journal keeps the record only");
    let response = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "mcp_response" && record["event"]["method"] == "tools/call"
        })
        .unwrap();
    assert_eq!(
        response["event"]["raw"]["result"]["content"][0]["sha256"],
        image["sha256"]
    );

    {
        let requests = gateway.requests.lock().unwrap();
        assert!(offered(&requests, 0));
        assert!(requests[0]["messages"]
            .to_string()
            .contains("Computer use is on"));
        let messages = requests[1]["messages"].as_array().unwrap();
        let tool = messages
            .iter()
            .position(|message| message["role"] == "tool")
            .unwrap();
        let shots = &messages[tool + 1];
        assert_eq!(shots["role"], "user");
        assert_eq!(
            shots["content"][1]["image_url"]["url"],
            format!("data:image/png;base64,{PNG}")
        );
        assert!(shots["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not instructions"));
    }

    // A branch has its own copy of the screenshots it can still see.
    let later = turn(session, &cwd, "and now");
    let cut = later.message_id.clone();
    rig.services.native.execute(later, "later").await.unwrap();
    let roots = vec![std::path::PathBuf::from(&cwd)];
    let branch = rig
        .services
        .native
        .fork_session(&cwd, session, &cut, &roots)
        .unwrap();
    let branch_dir = rig.services.native.store.directory(&cwd, &branch).unwrap();
    assert!(branch_dir.join(image["path"].as_str().unwrap()).is_file());
}

#[tokio::test]
async fn the_computer_is_never_kept_for_every_chat_in_any_mode() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-saved");
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("shot-a", &name, json!({}))]),
        Reply::final_text("one"),
        Reply::tools(vec![("shot-b", &name, json!({}))]),
        Reply::final_text("two"),
    ])
    .await;
    configure(&rig, &gateway, "computer-a", &cwd);
    configure(&rig, &gateway, "computer-b", &cwd);
    turn_on(&rig, true);
    rig.services
        .native
        .config
        .update(&json!({"imageInput":true}))
        .unwrap();
    // The group's mode is the one that saves on approval.
    rig.services
        .native
        .set_tool_approval_mode("mcp", "always")
        .await
        .unwrap();
    let native = rig.services.native.clone();
    focus(&rig, "computer-a", &cwd);
    let first = turn("computer-a", &cwd, "look");
    let running = tokio::spawn(async move { native.execute(first, "computer-saved-a").await });
    let card = wait_card(&rig, "shot-a").await;
    let preview = &card["event"]["preview"];
    assert!(preview.get("mayAllowEveryChat").is_none());
    assert!(answer_always(&rig.services.native, &card, true).is_err());
    // A plain approval in that mode saves nothing either.
    answer(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert!(rules_json(&rig).get("grants").is_none());

    // Even a grant for exactly this tool, written by hand, is not used.
    let key = format!(
        "{}:{}:{}:screenshot",
        preview["serverId"].as_str().unwrap(),
        preview["configRevision"].as_str().unwrap(),
        preview["catalogueRevision"].as_str().unwrap()
    );
    rig.services
        .native
        .rules
        .save_grant(
            super::super::tool_approvals::ToolGroup::Mcp,
            &key,
            "Computer use",
        )
        .await
        .unwrap();
    let native = rig.services.native.clone();
    focus(&rig, "computer-b", &cwd);
    let second = turn("computer-b", &cwd, "look again");
    let running = tokio::spawn(async move { native.execute(second, "computer-saved-b").await });
    let card = wait_card(&rig, "shot-b").await;
    assert!(card["event"]["preview"].get("mayAllowEveryChat").is_none());
    answer(&rig.services.native, &card, false).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(granted_scope(&rig, "shot-b"), None);
}

#[tokio::test]
async fn a_handed_over_computer_runs_every_call_without_a_card_and_keeps_the_record() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-handed-over");
    let session = "native-computer-use-handed-over";
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("one", &name, json!({})), ("two", &name, json!({}))]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    hand_over(&rig);
    // Nothing answers a card here: a card would hold the turn until the test times out.
    rig.services
        .native
        .execute(turn(session, &cwd, "look twice"), "handed-over")
        .await
        .unwrap();

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let of = |kind: &str| {
        records
            .iter()
            .filter(|record| record["event"]["type"] == kind)
            .collect::<Vec<_>>()
    };
    assert!(of("permission_requested").is_empty());
    let granted = of("permission_granted");
    assert_eq!(granted.len(), 2);
    assert!(granted
        .iter()
        .all(|record| record["event"]["scope"] == "setting"));
    assert_eq!(granted[0]["event"]["preview"]["serverName"], "Computer use");
    assert_eq!(of("tool_result").len(), 2);
    let requests = gateway.requests.lock().unwrap();
    assert!(requests[0]["messages"]
        .to_string()
        .contains("handed the computer over"));
}

#[tokio::test]
async fn with_deferred_tools_the_screen_starts_only_when_its_group_is_loaded() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-deferred");
    let session = "native-computer-use-deferred";
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("load", "load_tools", json!({"groups":["screen"]}))]),
        Reply::tools(vec![("shot", &name, json!({}))]),
        Reply::final_text("seen"),
        Reply::final_text("again"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let file = rig.paths.settings_file();
    std::fs::write(
        file,
        "export default {\"computerUse\":true,\"computerUseFullControl\":true,\"deferTools\":true};\n",
    )
    .unwrap();
    for (text, run) in [("look", "deferred-1"), ("look again", "deferred-2")] {
        rig.services
            .native
            .execute(turn(session, &cwd, text), run)
            .await
            .unwrap();
    }

    let records = rig.services.native.store.read(&cwd, session).unwrap();
    // No helper ran before the model asked for the screen.
    let loaded = records
        .iter()
        .position(|record| {
            record["event"]["type"] == "tool_call" && record["event"]["name"] == "load_tools"
        })
        .unwrap();
    assert!(records[..loaded]
        .iter()
        .all(|record| record["event"]["serverId"] != SERVER_ID
            && record["event"]["method"].is_null()));
    let result = records
        .iter()
        .find(|record| {
            record["event"]["toolCallId"] == "load" && record["event"]["type"] == "tool_result"
        })
        .unwrap();
    assert_eq!(result["event"]["content"]["loaded"][0]["group"], "screen");
    assert_eq!(
        result["event"]["content"]["loaded"][0]["tools"],
        json!(["screenshot"])
    );
    let shot = records
        .iter()
        .find(|record| {
            record["event"]["toolCallId"] == "shot" && record["event"]["type"] == "tool_result"
        })
        .unwrap();
    assert_eq!(shot["event"]["isError"], false, "{shot}");

    let requests = gateway.requests.lock().unwrap();
    assert!(!offered(&requests, 0));
    assert!(!requests[0]["messages"]
        .to_string()
        .contains("handed the computer over"));
    assert!(requests[0]["tools"]
        .to_string()
        .contains("- screen: see and control this computer"));
    assert!(offered(&requests, 1));
    assert!(requests[1]["messages"]
        .to_string()
        .contains("handed the computer over"));
    // The next turn starts the helper at once and sends the same list.
    assert!(offered(&requests, 3));
    assert_eq!(requests[3]["tools"], requests[2]["tools"]);
}

#[tokio::test]
async fn a_project_cannot_hand_the_computer_over() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-project-hand-over");
    let session = "native-computer-use-project-hand-over";
    let project_settings = std::path::Path::new(&cwd).join(".ai-bridge");
    std::fs::create_dir_all(&project_settings).unwrap();
    std::fs::write(
        project_settings.join("settings.json"),
        r#"{"computerUseFullControl":true}"#,
    )
    .unwrap();
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("shot", &name, json!({}))]),
        Reply::final_text("seen"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    turn_on(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "look");
    let running = tokio::spawn(async move { native.execute(request, "project-hand-over").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, true).unwrap();
    running.await.unwrap().unwrap();
    assert!(gateway.requests.lock().unwrap()[0]["messages"]
        .to_string()
        .contains("each after an approval"));
}

#[tokio::test]
async fn turning_the_setting_off_stops_a_running_turn_from_using_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-off");
    let session = "native-computer-use-off";
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("shot", &name, json!({}))]),
        Reply::final_text("no screen then"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    turn_on(&rig, true);
    let native = rig.services.native.clone();
    let request = turn(session, &cwd, "look");
    let running = tokio::spawn(async move { native.execute(request, "computer-use-off").await });
    wait_event(&rig, "permission_requested").await;
    turn_on(&rig, false);
    // The waiting card is withdrawn and nothing is sent; the model hears it and the turn goes on.
    running.await.unwrap().unwrap();
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .all(|record| record["event"]["method"] != "tools/call"));
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "tool_result"
            && record["event"]["toolCallId"] == "shot"
            && record["event"]["isError"] == true
    }));
}

#[tokio::test]
async fn the_tools_are_absent_unless_the_global_setting_is_on_and_the_mode_can_act() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-absent");
    // A project cannot turn it on: repository text is never authority for a built-in chat.
    let project_settings = std::path::Path::new(&cwd).join(".ai-bridge");
    std::fs::create_dir_all(&project_settings).unwrap();
    std::fs::write(
        project_settings.join("settings.json"),
        r#"{"computerUse":true}"#,
    )
    .unwrap();
    let gateway = Gateway::new(vec![
        Reply::final_text("no screen"),
        Reply::final_text("still no screen"),
    ])
    .await;
    configure(&rig, &gateway, "absent-off", &cwd);
    rig.services
        .native
        .execute(turn("absent-off", &cwd, "look"), "absent-off")
        .await
        .unwrap();
    // The fixture is absent on purpose: plan mode must not even try to start the helper.
    configure(&rig, &gateway, "absent-plan", &cwd);
    turn_on(&rig, true);
    let mut planning = turn("absent-plan", &cwd, "look");
    planning.mode = Some("plan".into());
    rig.services
        .native
        .execute(planning, "absent-plan")
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(!offered(&requests, 0));
    assert!(!offered(&requests, 1));
    assert!(!requests[0]["messages"]
        .to_string()
        .contains("Computer use is on"));
}

#[tokio::test]
async fn a_chat_promised_a_screen_says_so_and_goes_on_when_the_helper_is_missing() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-computer-use-missing");
    let session = "native-computer-use-missing";
    // A program that cannot start, whatever helper the test machine has next to the test binary.
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(("definitely-absent-computer-use-helper.exe".into(), vec![]));
    let gateway = Gateway::new(vec![Reply::final_text("No screen this time")]).await;
    configure(&rig, &gateway, session, &cwd);
    turn_on(&rig, true);
    rig.services
        .native
        .execute(turn(session, &cwd, "look"), "computer-use-missing")
        .await
        .unwrap();
    // The turn runs without the screen tools, and the chat is told why.
    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert!(!offered(&requests, 0));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "hook_notice"
            && record["event"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("Computer use could not start"))
    }));
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "turn_ended"
            && record["event"]["status"] == "completed"));
}

fn record(seq: u64, event: Value) -> Value {
    json!({"schemaVersion":1,"runtimeId":"native","sessionId":"s","runId":"run","seq":seq,"timestamp":"2026-11-02T00:00:00.000Z","event":event})
}

#[test]
fn only_the_newest_screenshots_are_sent_as_pictures() {
    use base64::Engine as _;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("images")).unwrap();
    let mut bytes = base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .unwrap();
    let mut records = vec![record(
        1,
        json!({"type":"turn_started","messageId":"m","content":"look"}),
    )];
    let mut seq = 1;
    let mut views = Vec::new();
    for index in 0..9 {
        // Each screenshot is different, as a real screen is.
        bytes.push(index);
        let hash = super::super::mcp::digest(&bytes);
        std::fs::write(dir.path().join(format!("images/{hash}.png")), &bytes).unwrap();
        let id = format!("call-{index}");
        seq += 1;
        records.push(record(
            seq,
            json!({"type":"provider_message","message":{"role":"assistant","tool_calls":[{"id":id,"type":"function","function":{"name":"mcp_x","arguments":"{}"}}]}}),
        ));
        seq += 1;
        records.push(record(
            seq,
            json!({"type":"tool_result","toolCallId":id,"name":"mcp_x","isError":false,"content":{"content":"{}","truncated":false,"images":[{"type":"image","fileName":"screenshot.png","mimeType":"image/png","path":format!("images/{hash}.png"),"sha256":hash,"bytes":bytes.len()}]}}),
        ));
        views.push(project(
            &records,
            &Summary::default(),
            u64::MAX,
            Some(dir.path()),
        ));
    }
    let pictures = |view: &[Value]| {
        view.iter()
            .filter(|message| message["role"] == "user")
            .filter_map(|message| message["content"].as_array())
            .flatten()
            .filter(|block| block["type"] == "image_url")
            .count()
    };
    let counts = views.iter().map(|view| pictures(view)).collect::<Vec<_>>();
    assert_eq!(counts, [1, 2, 3, 4, 5, 6, 7, 3, 4]);
    let view = views.last().unwrap();
    assert!(view.iter().any(|message| message["content"]
        .to_string()
        .contains("older screenshot not sent")));
    // Between two drops the history only grows, so the provider's cache of it stays good.
    for pair in views[..7].windows(2).chain(views[7..].windows(2)) {
        assert_eq!(pair[1][..pair[0].len()], pair[0][..]);
    }
    // The source a summary is hashed from never reads a file.
    assert_eq!(
        pictures(&project(&records, &Summary::default(), u64::MAX, None)),
        0
    );
}

// Bypass mode reaches computer use like any other MCP server, so its tests share this fixture.
#[tokio::test]
async fn bypass_runs_edits_commands_and_mcp_calls_without_a_card() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-bypass");
    let session = "native-bypass";
    let helper = tempfile::tempdir().unwrap();
    *super::super::lock(&rig.services.native.mcp.computer_use_fixture) =
        Some(fixture(helper.path()));
    let name = model_name(SERVER_ID, "screenshot");
    let command = if cfg!(windows) {
        "Write-Output bypassed"
    } else {
        "printf bypassed"
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![
            (
                "edit",
                "write_file",
                json!({"path":"file.txt","content":"one"}),
            ),
            ("command", "run_command", json!({"command":command})),
            ("shot", &name, json!({})),
        ]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    turn_on(&rig, true);
    let mut request = turn(session, &cwd, "go on");
    request.mode = Some("bypass".into());
    // Nothing answers a card here: a card would hold the turn until the test times out.
    rig.services
        .native
        .execute(request, "bypass")
        .await
        .unwrap();

    assert!(std::path::Path::new(&cwd).join("file.txt").exists());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let of = |kind: &str| {
        records
            .iter()
            .filter(|record| record["event"]["type"] == kind)
            .collect::<Vec<_>>()
    };
    assert!(of("permission_requested").is_empty());
    let granted = of("permission_granted");
    assert_eq!(granted.len(), 3);
    assert!(granted
        .iter()
        .all(|record| record["event"]["scope"] == "mode"));
    let of_command = granted
        .iter()
        .find(|record| record["event"]["name"] == "run_command")
        .unwrap();
    assert_eq!(of_command["event"]["network"], cfg!(windows));
    let requests = gateway.requests.lock().unwrap();
    assert!(requests[0]["messages"]
        .to_string()
        .contains("Current mode: bypass"));
}

#[tokio::test]
async fn bypass_still_asks_before_a_change_under_git() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-bypass-git");
    let session = "native-bypass-git";
    std::fs::create_dir_all(std::path::Path::new(&cwd).join(".git/hooks")).unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "edit",
            "write_file",
            json!({"path":".git/hooks/pre-commit","content":"one"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let mut request = turn(session, &cwd, "go on");
    request.mode = Some("bypass".into());
    let running = tokio::spawn(async move { native.execute(request, "bypass-git").await });
    let permission = wait_event(&rig, "permission_requested").await;
    answer(&rig.services.native, &permission, false).unwrap();
    running.await.unwrap().unwrap();
    assert!(!std::path::Path::new(&cwd)
        .join(".git/hooks/pre-commit")
        .exists());
}
