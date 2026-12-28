//! The Jira, Bitbucket and Confluence Data Center connections in Settings › Jira, Bitbucket & Office.
//!
//! Every answer is the view of [`crate::atlassian::Atlassian::view`], or the server's own JSON
//! for a test; a token is never sent back.

use crate::atlassian::{client, jira, remote, Product};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{json, Value};

pub(super) fn answer(ctx: &Ctx, request: &Envelope, result: Result<Value, String>) {
    match result {
        Ok(Value::Object(fields)) => ctx.ack(request, fields),
        Ok(other) => ctx.ack(request, json!({"value":other}).as_object().unwrap().clone()),
        Err(error) => ctx.error(request, error),
    }
}

fn product_of(request: &Envelope) -> Result<Product, String> {
    request
        .payload_non_empty_str("product")
        .and_then(Product::parse)
        .ok_or_else(|| "product must be jira, bitbucket or confluence".to_owned())
}

/// A Bitbucket address or token was saved: the app's own look for pull requests to review comes
/// now, not at its next round.
fn bitbucket_changed(ctx: &Ctx, product: Product, result: &Result<Value, String>) {
    if product == Product::Bitbucket && result.is_ok() {
        ctx.services.atlassian_reviews.look_now();
    }
}

pub(super) async fn get_connections(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request, Ok(ctx.services.atlassian.view()));
    Ok(())
}

/// Save one server's address: a string sets it, null or an empty string forgets it.
pub(super) async fn update_connection(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let product = product_of(&request)?;
        let url = match request.payload_value("url") {
            Some(Value::String(url)) => Some(url.as_str()),
            Some(Value::Null) | None => None,
            _ => return Err("url must be a string or null".to_owned()),
        };
        let result = ctx.services.atlassian.update(product, url);
        bitbucket_changed(&ctx, product, &result);
        result
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// Save or clear one server's token: a string sets it, null clears it.
pub(super) async fn set_token(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let product = product_of(&request)?;
        let token = match request.payload_value("token") {
            Some(Value::String(token)) => Some(token.as_str()),
            Some(Value::Null) | None => None,
            _ => return Err("token must be a string or null".to_owned()),
        };
        let result = ctx.services.atlassian.set_token(product, token);
        bitbucket_changed(&ctx, product, &result);
        result
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// The test the user clicked: the server's description of itself and of the token's user.
pub(super) async fn test_connection(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let product = product_of(&request)?;
        let server = ctx.services.atlassian.server(product)?;
        client::test(&server).await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// A non-negative whole number from the payload, or `default` when absent.
fn number(request: &Envelope, key: &str, default: u64) -> Result<u64, String> {
    match request.payload_value(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_u64()
            .ok_or_else(|| format!("{key} must be a whole number")),
    }
}

/// Save the board's question, its board, where its issues come from and the sprint picked.
pub(super) async fn update_board_view(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request
        .payload
        .as_ref()
        .filter(|payload| payload.is_object())
    {
        Some(changes) => ctx.services.atlassian.update_board(changes),
        None => Err("The board settings must be an object".into()),
    };
    answer(&ctx, &request, result);
    Ok(())
}

/// Save a question under a name (`name`, `jql`).
pub(super) async fn create_query(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let name = request.payload_str("name").ok_or("name must be a string")?;
        let jql = request.payload_str("jql").ok_or("jql must be a string")?;
        ctx.services.atlassian.create_query(name, jql)
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// Forget one saved query (`id`). One that is not there is not an error.
pub(super) async fn delete_query(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        ctx.services.atlassian.delete_query(id)
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// One page of the board's issues: the saved question searched, or the chosen board's own.
pub(super) async fn get_issues(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let start_at = number(&request, "startAt", 0)?;
        let server = ctx.services.atlassian.server(Product::Jira)?;
        let board = ctx.services.atlassian.board()?;
        let mut issues = jira::issues(&server, &board, start_at).await?;
        // What the user started from an issue rides beside Jira's answer, never inside it.
        issues["work"] = ctx.services.atlassian_work.view();
        Ok(issues)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

fn key_of(request: &Envelope) -> Result<&str, String> {
    request
        .payload_non_empty_str("key")
        .ok_or_else(|| "key is required".to_owned())
}

pub(super) async fn get_issue(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let key = key_of(&request)?;
        let server = ctx.services.atlassian.server(Product::Jira)?;
        let issue = jira::issue(&server, key).await?;
        // The branch the board suggests, and what was already started from this issue.
        let branch = jira::branch_for(key, issue["fields"]["summary"].as_str().unwrap_or(""));
        let work = ctx.services.atlassian_work.of(key);
        Ok(json!({"issue":issue,"branch":branch,"work":work}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

pub(super) async fn get_transitions(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let key = key_of(&request)?;
        let server = ctx.services.atlassian.server(Product::Jira)?;
        Ok(json!({"transitions":jira::transitions(&server, key).await?}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// The user moved an issue on the board.
pub(super) async fn transition_issue(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let key = key_of(&request)?;
        let id = match request.payload_value("transitionId") {
            Some(Value::String(id)) => id.clone(),
            Some(Value::Number(id)) => id.to_string(),
            _ => return Err("transitionId is required".to_owned()),
        };
        let server = ctx.services.atlassian.server(Product::Jira)?;
        jira::transition(&server, key, &id).await?;
        Ok(json!({"status":"ok"}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

pub(super) async fn get_boards(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let start_at = number(&request, "startAt", 0)?;
        let server = ctx.services.atlassian.server(Product::Jira)?;
        let boards = jira::boards(&server, request.payload_str("name"), start_at).await?;
        Ok(json!({"boards":boards}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

pub(super) async fn get_board_configuration(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let id = number(&request, "boardId", 0)?;
        if id == 0 {
            return Err("boardId is required".to_owned());
        }
        let server = ctx.services.atlassian.server(Product::Jira)?;
        Ok(json!({"configuration":jira::board_configuration(&server, id).await?}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// The Bitbucket repository a folder is a clone of. Found from the git remotes alone; with a
/// token, the server's own JSON for that repository rides along, or the reason it could not.
pub(super) async fn get_repository(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let working_dir = request
            .payload_non_empty_str("workingDir")
            .ok_or("workingDir is required")?;
        let server = ctx.services.atlassian.server(Product::Bitbucket)?;
        let Some(repository) = remote::detect(&server, working_dir).await? else {
            return Ok(json!({"repository":null}));
        };
        let mut answer = json!({"repository":repository});
        if server.token.is_some() {
            let path = format!(
                "/rest/api/1.0/projects/{}/repos/{}",
                segment(repository["projectKey"].as_str().unwrap_or_default()),
                segment(repository["slug"].as_str().unwrap_or_default()),
            );
            match client::get(&server, &path).await {
                Ok(reply) => answer["api"] = reply.body,
                Err(error) => answer["error"] = json!(error),
            }
        }
        Ok(answer)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// One percent-encoded path segment (a personal project is `~user`).
fn segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::segment;
    use crate::protocol::{Envelope, MessageType};
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn request(rig: &TestRig, kind: MessageType, payload: Value) -> Envelope {
        let before = rig.sink.sent_to("main").len();
        rig.router()
            .handle("main", envelope(kind.as_str(), Some("r1"), payload))
            .await;
        rig.sink
            .sent_to("main")
            .split_off(before)
            .into_iter()
            .find(|e| e.kind != "BRIDGE_READY")
            .expect("an answer")
    }

    #[tokio::test]
    async fn an_address_and_a_token_are_saved_and_the_view_never_carries_the_token() {
        let rig = TestRig::new();
        let answer = request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"jira","url":"https://jira.example.com/"}),
        )
        .await;
        assert_eq!(
            answer.payload.as_ref().unwrap()["jira"]["url"],
            "https://jira.example.com"
        );
        let answer = request(
            &rig,
            MessageType::SET_ATLASSIAN_TOKEN,
            json!({"product":"jira","token":"tok-secret-1"}),
        )
        .await;
        let payload = answer.payload.unwrap();
        assert_eq!(payload["jira"]["hasToken"], true);
        assert!(!payload.to_string().contains("tok-secret-1"));
        assert_eq!(
            rig.host
                .credentials()
                .stored("ai-bridge/atlassian/jira")
                .as_deref(),
            Some("tok-secret-1")
        );
        let answer = request(&rig, MessageType::GET_ATLASSIAN_CONNECTIONS, json!({})).await;
        assert_eq!(answer.payload.unwrap()["jira"]["hasToken"], true);
        let refused = request(
            &rig,
            MessageType::SET_ATLASSIAN_TOKEN,
            json!({"product":"bamboo","token":"x"}),
        )
        .await;
        assert_eq!(refused.kind, "ERROR");
    }

    #[tokio::test]
    async fn a_folder_cloned_from_the_server_names_its_repository() {
        let rig = TestRig::new();
        let folder = rig.project_dir("clone");
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .args(args)
                .current_dir(&folder)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        };
        git(&["init", "-q"]);
        git(&["remote", "add", "upstream", "https://github.com/o/r.git"]);
        git(&[
            "remote",
            "add",
            "origin",
            "https://jdoe@bitbucket.example.com/scm/PRJ/app.git",
        ]);
        // A new install starts on the company's Bitbucket address; clearing it is "no address".
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"bitbucket","url":null}),
        )
        .await;
        let missing = request(
            &rig,
            MessageType::GET_BITBUCKET_REPOSITORY,
            json!({"workingDir":folder}),
        )
        .await;
        assert_eq!(missing.kind, "ERROR");
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"bitbucket","url":"https://bitbucket.example.com"}),
        )
        .await;
        // No token: the folder is read, the server is not asked.
        let answer = request(
            &rig,
            MessageType::GET_BITBUCKET_REPOSITORY,
            json!({"workingDir":folder}),
        )
        .await;
        let payload = answer.payload.unwrap();
        assert_eq!(
            payload["repository"],
            json!({"projectKey":"PRJ","slug":"app","remote":"origin"})
        );
        assert!(
            payload.get("api").is_none() && payload.get("error").is_none(),
            "{payload}"
        );
        assert!(!payload.to_string().contains("jdoe"));
    }

    #[tokio::test]
    async fn the_board_view_is_saved_on_the_jira_entry_and_a_board_needs_a_token() {
        let rig = TestRig::new();
        // A new install starts on the company's Jira address; clearing it is "no address".
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"jira","url":null}),
        )
        .await;
        let refused = request(
            &rig,
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            json!({"jql":"project = X"}),
        )
        .await;
        assert_eq!(refused.kind, "ERROR", "no Jira address yet");
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"jira","url":"https://jira.example.com"}),
        )
        .await;
        let saved = request(
            &rig,
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            json!({"jql":"project = X","boardId":3}),
        )
        .await;
        let payload = saved.payload.unwrap();
        assert_eq!(payload["jira"]["jql"], "project = X");
        assert_eq!(payload["jira"]["boardId"], 3);
        // No token: nothing is asked of the server, and each request says why.
        for (kind, body) in [
            (MessageType::GET_JIRA_ISSUES, json!({})),
            (MessageType::GET_JIRA_ISSUE, json!({"key":"PRJ-1"})),
            (MessageType::GET_JIRA_BOARDS, json!({})),
            (
                MessageType::GET_JIRA_BOARD_CONFIGURATION,
                json!({"boardId":3}),
            ),
            (
                MessageType::TRANSITION_JIRA_ISSUE,
                json!({"key":"PRJ-1","transitionId":"31"}),
            ),
        ] {
            assert_eq!(request(&rig, kind, body).await.kind, "ERROR", "{kind:?}");
        }
        let missing = request(
            &rig,
            MessageType::TRANSITION_JIRA_ISSUE,
            json!({"key":"PRJ-1"}),
        )
        .await;
        assert_eq!(missing.kind, "ERROR");
        let paged = request(&rig, MessageType::GET_JIRA_ISSUES, json!({"startAt":"ten"})).await;
        assert_eq!(paged.kind, "ERROR");
    }

    /// A loopback server that answers each path with its JSON (404 for any other) and keeps the
    /// paths it was asked, in order.
    async fn serve(answers: Vec<(&str, Value)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let answers: HashMap<String, String> = answers
            .into_iter()
            .map(|(path, body)| (path.to_owned(), body.to_string()))
            .collect();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                while !bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buffer[..n]);
                }
                let head = String::from_utf8_lossy(&bytes).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                seen.lock().unwrap().push(path.clone());
                let (status, body) = match answers.get(&path) {
                    Some(body) => (200, body.as_str()),
                    None => (404, "{}"),
                };
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        (base, asked)
    }

    #[tokio::test]
    async fn the_issues_of_the_chosen_board_are_its_active_sprints() {
        let sprints =
            json!({"values":[{"id":31,"state":"active","name":"Sprint 12","goal":"kept"}]});
        let issues = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"PRJ-1","fields":{"summary":"S"}}]});
        let (base, asked) = serve(vec![
            (
                "/rest/agile/1.0/board/7/sprint?state=active",
                sprints.clone(),
            ),
            (
                "/rest/agile/1.0/board/7/sprint/31/issue?startAt=0&maxResults=50",
                issues.clone(),
            ),
        ])
        .await;
        let rig = TestRig::new();
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"jira","url":base}),
        )
        .await;
        request(
            &rig,
            MessageType::SET_ATLASSIAN_TOKEN,
            json!({"product":"jira","token":"tok-1"}),
        )
        .await;
        let refused = request(
            &rig,
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            json!({"issueSource":"board"}),
        )
        .await;
        assert_eq!(refused.kind, "ERROR");
        let words = refused.payload.unwrap()["error"].to_string();
        assert!(words.contains("Choose a board first"), "{words}");
        let saved = request(
            &rig,
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            json!({"boardId":7,"issueSource":"board","sprintId":30}),
        )
        .await;
        let payload = saved.payload.unwrap();
        assert_eq!(payload["jira"]["issueSource"], "board");
        assert_eq!(payload["jira"]["sprintId"], 30);
        assert_eq!(payload["jira"]["queries"], json!([]));

        let answer = request(&rig, MessageType::GET_JIRA_ISSUES, json!({})).await;
        assert_eq!(answer.kind, "ACK");
        let payload = answer.payload.unwrap();
        assert_eq!(payload["source"], "sprint");
        assert_eq!(payload["sprint"], sprints["values"][0]);
        assert_eq!(payload["sprints"], sprints["values"]);
        assert_eq!(payload["search"], issues);
        assert_eq!(payload["jql"], Value::Null);
        assert!(payload["work"].is_object(), "{payload}");
        assert_eq!(
            *asked.lock().unwrap(),
            [
                "/rest/agile/1.0/board/7/sprint?state=active",
                "/rest/agile/1.0/board/7/sprint/31/issue?startAt=0&maxResults=50",
            ]
        );

        // Another board forgets the sprint; no board forgets the source too.
        let moved = request(
            &rig,
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            json!({"boardId":8}),
        )
        .await;
        assert_eq!(moved.payload.unwrap()["jira"]["sprintId"], Value::Null);
        let cleared = request(
            &rig,
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            json!({"boardId":null}),
        )
        .await;
        let payload = cleared.payload.unwrap();
        assert_eq!(payload["jira"]["issueSource"], "query");
        assert_eq!(payload["jira"]["boardId"], Value::Null);
    }

    #[tokio::test]
    async fn a_query_is_saved_and_deleted_and_each_answer_is_the_view() {
        let rig = TestRig::new();
        // A new install starts on the company's Jira address; clearing it is "no address".
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"jira","url":null}),
        )
        .await;
        let refused = request(
            &rig,
            MessageType::CREATE_JIRA_QUERY,
            json!({"name":"Mine","jql":"project = X"}),
        )
        .await;
        assert_eq!(refused.kind, "ERROR", "no Jira address yet");
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"jira","url":"https://jira.example.com"}),
        )
        .await;
        let saved = request(
            &rig,
            MessageType::CREATE_JIRA_QUERY,
            json!({"name":" Mine ","jql":"project = X"}),
        )
        .await;
        assert_eq!(saved.kind, "ACK");
        let payload = saved.payload.unwrap();
        assert_eq!(payload["jira"]["url"], "https://jira.example.com");
        let id = payload["jira"]["queries"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            payload["jira"]["queries"],
            json!([{"id":id,"name":"Mine","jql":"project = X"}])
        );
        let replaced = request(
            &rig,
            MessageType::CREATE_JIRA_QUERY,
            json!({"name":"mine","jql":"project = Y"}),
        )
        .await;
        assert_eq!(
            replaced.payload.unwrap()["jira"]["queries"],
            json!([{"id":id,"name":"Mine","jql":"project = Y"}])
        );
        for bad in [
            json!({"jql":"project = X"}),
            json!({"name":"No question"}),
            json!({"name":"","jql":"project = X"}),
            json!({"name":"Empty","jql":" "}),
            json!({"name":7,"jql":"project = X"}),
        ] {
            let refused = request(&rig, MessageType::CREATE_JIRA_QUERY, bad.clone()).await;
            assert_eq!(refused.kind, "ERROR", "{bad}");
        }
        let read = request(&rig, MessageType::GET_ATLASSIAN_CONNECTIONS, json!({})).await;
        assert_eq!(
            read.payload.unwrap()["jira"]["queries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let missing = request(&rig, MessageType::DELETE_JIRA_QUERY, json!({"id":"gone"})).await;
        assert_eq!(
            missing.kind, "ACK",
            "an id that is not there is not an error"
        );
        assert_eq!(
            missing.payload.unwrap()["jira"]["queries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let deleted = request(&rig, MessageType::DELETE_JIRA_QUERY, json!({"id":id})).await;
        assert_eq!(deleted.payload.unwrap()["jira"]["queries"], json!([]));
        let refused = request(&rig, MessageType::DELETE_JIRA_QUERY, json!({})).await;
        assert_eq!(refused.kind, "ERROR");
    }

    #[test]
    fn a_path_segment_is_encoded_except_for_the_unreserved_characters() {
        assert_eq!(segment("~jdoe"), "~jdoe");
        assert_eq!(segment("PRJ"), "PRJ");
        assert_eq!(segment("a b/c"), "a%20b%2Fc");
    }
}
