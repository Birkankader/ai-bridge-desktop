//! Jira and Bitbucket changes in a real turn: each waits for the user's card, a create allowed for
//! the chat goes on without one, and a delete is asked every time and sends nothing when declined.
use super::*;
use crate::atlassian::Product;

/// A Jira server that answers every request with `201 {"key":"PRJ-9"}` and keeps the request lines.
async fn jira() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                let end = loop {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..n]);
                    if let Some(i) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.split_once(':')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                while bytes.len() < end + length {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..n]);
                }
                kept.lock()
                    .unwrap()
                    .push(head.lines().next().unwrap_or("").to_owned());
                let body = r#"{"key":"PRJ-9"}"#;
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    (base, seen)
}

#[tokio::test]
async fn a_jira_change_waits_for_its_card_a_chat_grant_skips_the_next_and_a_delete_always_asks() {
    let (base, seen) = jira().await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-jira-changes");
    let session = "native-jira-changes".to_string();
    rig.services
        .atlassian
        .update(Product::Jira, Some(&base))
        .unwrap();
    rig.services
        .atlassian
        .set_token(Product::Jira, Some("jira-token"))
        .unwrap();
    let create = json!({"projectKey":"PRJ","issueType":"Task","summary":"One"});
    let gateway = Gateway::new(vec![
        Reply::tools(vec![("create-1", "jira_create_issue", create.clone())]),
        // The same tool through atlassian_run is the same tool: the chat's grant covers it.
        Reply::tools(vec![(
            "create-2",
            "atlassian_run",
            json!({"tool":"jira_create_issue","arguments":create.clone()}),
        )]),
        Reply::tools(vec![(
            "delete-1",
            "jira_delete_issue",
            json!({"key":"PRJ-9"}),
        )]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, &session, &cwd);
    let native = rig.services.native.clone();
    let request = turn(&session, &cwd, "Make two issues, then delete one");
    let running = tokio::spawn(async move { native.execute(request, "jira-changes").await });

    // Nothing is sent before the user answers the first card.
    let card = wait_named_permission(&rig, "jira_create_issue").await;
    assert_eq!(card["event"]["preview"]["tool"], "atlassian");
    assert_eq!(card["event"]["preview"]["operation"], "create");
    assert_eq!(card["event"]["preview"]["everyTime"], false);
    assert!(seen.lock().unwrap().is_empty());
    rig.services
        .native
        .answer_scoped(
            card["sessionId"].as_str().unwrap(),
            card["runId"].as_str().unwrap(),
            card["event"]["requestId"].as_str().unwrap(),
            card["event"]["toolCallId"].as_str().unwrap(),
            true,
            true,
        )
        .unwrap();

    // The delete is asked although creates are allowed for the chat; declined, it sends nothing.
    let delete = wait_named_permission(&rig, "jira_delete_issue").await;
    assert_eq!(delete["event"]["preview"]["everyTime"], true);
    answer(&rig.services.native, &delete, false).unwrap();
    tokio::time::timeout(Duration::from_secs(20), running)
        .await
        .unwrap_or_else(|_| panic!("the turn did not end: {:?}", events(&rig)))
        .unwrap()
        .unwrap();

    assert_eq!(
        *seen.lock().unwrap(),
        [
            "POST /rest/api/2/issue HTTP/1.1",
            "POST /rest/api/2/issue HTTP/1.1"
        ]
    );
    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let cards = records
        .iter()
        .filter(|r| r["event"]["type"] == "permission_requested")
        .count();
    assert_eq!(cards, 2, "the second create went on without a card");
    let granted = records
        .iter()
        .find(|r| r["event"]["type"] == "permission_granted")
        .unwrap();
    assert_eq!(granted["event"]["toolCallId"], "create-2");
    assert_eq!(granted["event"]["name"], "jira_create_issue");
    assert_eq!(granted["event"]["scope"], "session");
    let result = |call: &str| {
        records
            .iter()
            .find(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == call)
            .unwrap_or_else(|| panic!("no result for {call}"))["event"]
            .clone()
    };
    assert_eq!(result("create-1")["content"]["key"], "PRJ-9");
    assert_eq!(result("create-2")["isError"], false);
    let declined = result("delete-1");
    assert_eq!(declined["isError"], true);
    assert_eq!(declined["outcome"], "not_started");
    // The token never reaches the model or the journal.
    let journal = serde_json::to_string(&records).unwrap();
    assert!(!journal.contains("jira-token"));
    assert!(!json!(gateway.requests.lock().unwrap().clone())
        .to_string()
        .contains("jira-token"));
}

/// The requests carry two tools in place of the Jira and Bitbucket ones: `atlassian_tools` names
/// them and finds one with its parameters, and `atlassian_run` with a wrong argument or an unknown
/// tool says so with the parameters, before anything reaches Jira.
#[tokio::test]
async fn the_requests_carry_two_tools_that_find_and_call_the_jira_and_bitbucket_ones() {
    let (base, seen) = jira().await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-jira-surface");
    let session = "native-jira-surface".to_string();
    rig.services
        .atlassian
        .update(Product::Jira, Some(&base))
        .unwrap();
    rig.services
        .atlassian
        .set_token(Product::Jira, Some("jira-token"))
        .unwrap();
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "find",
            "atlassian_tools",
            json!({"query":"add a comment to an issue"}),
        )]),
        Reply::tools(vec![
            (
                "wrong",
                "atlassian_run",
                json!({"tool":"jira_issue","arguments":{"issue":"PRJ-1"}}),
            ),
            (
                "unknown",
                "atlassian_run",
                json!({"tool":"bitbucket_branches","arguments":{}}),
            ),
        ]),
        Reply::final_text("Done"),
    ])
    .await;
    configure(&rig, &gateway, &session, &cwd);
    rig.services
        .native
        .execute(turn(&session, &cwd, "comment on PRJ-1"), "jira-surface")
        .await
        .unwrap();

    let requests = gateway.requests.lock().unwrap().clone();
    let tools = requests[0]["tools"].as_array().unwrap();
    let names = tools
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .collect::<Vec<_>>();
    assert!(names.contains(&"atlassian_tools") && names.contains(&"atlassian_run"));
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with("jira_") || name.starts_with("bitbucket_")),
        "{names:?}"
    );
    let surface = tools
        .iter()
        .filter(|tool| {
            tool["function"]["name"]
                .as_str()
                .is_some_and(|name| name.starts_with("atlassian_"))
        })
        .map(|tool| tool.to_string().len())
        .sum::<usize>();
    assert!(surface < 3 * 1024, "{surface}");
    let search = tools
        .iter()
        .find(|tool| tool["function"]["name"] == "atlassian_tools")
        .unwrap();
    // Only Jira is connected, so only Jira's tools are named.
    let description = search["function"]["description"].as_str().unwrap();
    assert!(description.contains("jira_add_comment"), "{description}");
    assert!(!description.contains("bitbucket_"), "{description}");

    let records = rig.services.native.store.read(&cwd, &session).unwrap();
    let result = |call: &str| {
        records
            .iter()
            .find(|r| r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == call)
            .unwrap_or_else(|| panic!("no result for {call}"))["event"]
            .clone()
    };
    let found = result("find");
    assert_eq!(found["isError"], false);
    let first = &found["content"]["tools"][0];
    assert_eq!(first["name"], "jira_add_comment", "{found}");
    assert_eq!(first["asksApproval"], true);
    assert!(first["parameters"]["properties"].is_object());
    let wrong = result("wrong");
    assert_eq!(wrong["outcome"], "not_started");
    let error = wrong["content"]["error"].as_str().unwrap();
    assert!(
        error.starts_with(
            "jira_issue has no argument issue. jira_issue needs key. Its parameters: {"
        ),
        "{error}"
    );
    let unknown = result("unknown")["content"]["error"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        unknown.contains("No Jira or Bitbucket tool is named bitbucket_branches"),
        "{unknown}"
    );
    assert!(seen.lock().unwrap().is_empty(), "nothing reached Jira");
}
