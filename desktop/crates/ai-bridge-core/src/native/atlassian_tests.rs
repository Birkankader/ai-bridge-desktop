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
        Reply::tools(vec![("create-2", "jira_create_issue", create.clone())]),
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
