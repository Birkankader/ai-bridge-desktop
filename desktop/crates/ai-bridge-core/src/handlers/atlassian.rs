//! The Jira and Bitbucket Data Center connections in Settings › Integrations.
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
        .ok_or_else(|| "product must be jira or bitbucket".to_owned())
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
        ctx.services.atlassian.update(product, url)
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
        ctx.services.atlassian.set_token(product, token)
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

/// Save the board's question and board.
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

/// One page of the board's issues, searched with the saved question.
pub(super) async fn get_issues(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let start_at = number(&request, "startAt", 0)?;
        let server = ctx.services.atlassian.server(Product::Jira)?;
        let board = ctx.services.atlassian.board()?;
        let jql = jira::jql_or_default(board.jql.as_deref())?;
        let search = jira::search(&server, &jql, start_at).await?;
        // What the user started from an issue rides beside Jira's answer, never inside it.
        let work = ctx.services.atlassian_work.view();
        Ok(json!({"jql":jql,"search":search,"work":work}))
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
        let Some(repository) = remote::detect(&server.base, working_dir).await? else {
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
            json!({"product":"confluence","token":"x"}),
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

    #[test]
    fn a_path_segment_is_encoded_except_for_the_unreserved_characters() {
        assert_eq!(segment("~jdoe"), "~jdoe");
        assert_eq!(segment("PRJ"), "PRJ");
        assert_eq!(segment("a b/c"), "a%20b%2Fc");
    }
}
