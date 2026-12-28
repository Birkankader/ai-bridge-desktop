//! The connection file, the tokens, the clone addresses and the connection test over a loopback
//! server.
use super::client;
use super::remote::{
    self, clone_bases, first_match, parse_remotes, repository_of, resolved_bases, Repository,
};
use super::*;
use crate::credential_store::{CredentialStoreKind, FakeCredentialStore};
use std::collections::HashMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn store_at(dir: &Path, kind: CredentialStoreKind) -> (Atlassian, Arc<FakeCredentialStore>) {
    let atlassian = Atlassian::at(&dir.join(FILE_NAME));
    let store = Arc::new(FakeCredentialStore::new(kind));
    atlassian.set_credential_store(store.clone());
    (atlassian, store)
}

#[test]
fn an_address_keeps_its_context_path_and_loses_the_trailing_slash() {
    assert_eq!(
        server_url(" https://Jira.Example.com/jira/ ").as_deref(),
        Some("https://jira.example.com/jira")
    );
    assert_eq!(
        server_url("http://bitbucket.local:7990").as_deref(),
        Some("http://bitbucket.local:7990")
    );
    for refused in [
        "",
        "jira.example.com",
        "ftp://jira.example.com",
        "https://user:secret@jira.example.com",
        "https://jira.example.com/?a=1",
        "https://jira.example.com/#top",
    ] {
        assert_eq!(server_url(refused), None, "{refused}");
    }
}

#[test]
fn nothing_saved_means_the_default_addresses_no_token_and_no_notice() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    let view = atlassian.view();
    assert_eq!(
        view["jira"],
        json!({
            "url":"https://jira.example.com","hasToken":false,"jql":null,"boardId":null,
            "issueSource":"query","sprintId":null,"onlyMine":false,"queries":[],
        })
    );
    assert_eq!(
        view["bitbucket"],
        json!({"url":"https://bitbucket.example.com","hasToken":false,"autoReview":true})
    );
    assert_eq!(view["tokenLocation"], "windows_credential_manager");
    assert_eq!(view["notice"], Value::Null);
    // The address is there, the token is not: nothing is connected until the user pastes one.
    let server = atlassian.server(Product::Jira).unwrap();
    assert_eq!(server.base, "https://jira.example.com");
    assert_eq!(server.token, None);
    // Reading writes nothing.
    assert!(!dir.path().join(FILE_NAME).exists());
    // The board's settings work on the default address, which they then write down beside them.
    atlassian
        .update_board(&json!({"jql":"project = X"}))
        .unwrap();
    atlassian.set_auto_review(false).unwrap();
    let view = atlassian.view();
    assert_eq!(view["jira"]["url"], "https://jira.example.com");
    assert_eq!(view["jira"]["jql"], "project = X");
    assert_eq!(view["bitbucket"]["autoReview"], false);
}

#[test]
fn a_cleared_address_stays_cleared_and_keeps_the_rest_of_its_entry() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian
        .update_board(&json!({"jql":"project = X"}))
        .unwrap();
    let view = atlassian.update(Product::Jira, None).unwrap();
    assert_eq!(view["jira"]["url"], Value::Null);
    assert_eq!(view["bitbucket"]["url"], "https://bitbucket.example.com");
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(file["jira"]["url"], Value::Null);
    assert_eq!(file["jira"]["jql"], "project = X");
    // A fresh read, as at the next start, still has no address, so nothing asks that server.
    let (again, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    assert_eq!(again.view()["jira"]["url"], Value::Null);
    let error = again.server(Product::Jira).unwrap_err();
    assert!(
        error.contains("Settings › Jira, Bitbucket & Office"),
        "{error}"
    );
    assert!(again.update_board(&json!({"jql":"project = Y"})).is_err());
    // Saving an address again brings back the board's question.
    let view = again
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    assert_eq!(view["jira"]["url"], "https://jira.example.com");
    assert_eq!(view["jira"]["jql"], "project = X");
}

#[test]
fn a_token_goes_to_the_secret_store_and_never_to_the_file_or_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, store) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian
        .update(Product::Jira, Some("https://jira.example.com/"))
        .unwrap();
    let view = atlassian
        .set_token(Product::Jira, Some("  pat-123  "))
        .unwrap();
    assert_eq!(
        view["jira"],
        json!({
            "url":"https://jira.example.com","hasToken":true,"jql":null,"boardId":null,
            "issueSource":"query","sprintId":null,"onlyMine":false,"queries":[],
        })
    );
    assert_eq!(view["bitbucket"]["hasToken"], false);
    assert_eq!(
        store.stored("ai-bridge/atlassian/jira").as_deref(),
        Some("pat-123")
    );
    let file = std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!file.contains("pat-123"), "{file}");
    assert!(!view.to_string().contains("pat-123"));
    let server = atlassian.server(Product::Jira).unwrap();
    assert_eq!(server.base, "https://jira.example.com");
    assert_eq!(server.token.as_deref(), Some("pat-123"));

    let view = atlassian.set_token(Product::Jira, None).unwrap();
    assert_eq!(view["jira"]["hasToken"], false);
    assert_eq!(store.stored("ai-bridge/atlassian/jira"), None);
}

#[test]
fn a_host_without_a_secret_store_keeps_the_token_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::File);
    atlassian
        .update(Product::Bitbucket, Some("https://bitbucket.example.com"))
        .unwrap();
    let view = atlassian
        .set_token(Product::Bitbucket, Some("bb-token"))
        .unwrap();
    assert_eq!(view["tokenLocation"], "file_private");
    assert_eq!(view["bitbucket"]["hasToken"], true);
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(file["tokens"]["bitbucket"], "bb-token");
    // Changing the address keeps the token.
    atlassian
        .update(Product::Bitbucket, Some("https://bitbucket.example.com/bb"))
        .unwrap();
    assert_eq!(
        atlassian
            .server(Product::Bitbucket)
            .unwrap()
            .token
            .as_deref(),
        Some("bb-token")
    );
    atlassian.set_token(Product::Bitbucket, None).unwrap();
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert!(file.get("tokens").is_none(), "{file}");
}

#[test]
fn a_store_failure_is_an_error_and_never_writes_the_token_to_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, store) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    store.fail("the store is closed");
    assert!(atlassian.set_token(Product::Jira, Some("pat")).is_err());
    assert!(!dir.path().join(FILE_NAME).exists());
    assert_eq!(atlassian.view()["tokenLocation"], "unknown");
}

#[test]
fn an_unreadable_file_is_a_notice_and_only_a_saved_address_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{ not json").unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    let view = atlassian.view();
    assert_eq!(view["notice"], NOTICE);
    assert_eq!(view["jira"]["url"], Value::Null);
    assert!(atlassian.server(Product::Jira).is_err());
    assert_eq!(
        std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap(),
        "{ not json"
    );
    let view = atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    assert_eq!(view["notice"], Value::Null);
    assert_eq!(view["jira"]["url"], "https://jira.example.com");
}

#[test]
fn a_wrong_address_is_refused_and_an_empty_one_forgets_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    assert!(atlassian
        .update(Product::Jira, Some("jira.example.com"))
        .is_err());
    atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    let view = atlassian.update(Product::Jira, Some("  ")).unwrap();
    assert_eq!(view["jira"]["url"], Value::Null);
}

#[test]
fn fields_this_version_does_not_know_survive_a_save() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(FILE_NAME),
        r#"{"jira":{"url":"https://jira.example.com"},"boards":{"kept":true}}"#,
    )
    .unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian
        .update(Product::Bitbucket, Some("https://bitbucket.example.com"))
        .unwrap();
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(file["boards"], json!({"kept":true}));
    assert_eq!(file["jira"]["url"], "https://jira.example.com");
}

fn repo(project: &str, slug: &str) -> Option<Repository> {
    Some(Repository {
        project_key: project.into(),
        slug: slug.into(),
    })
}

#[test]
fn a_clone_address_on_the_server_names_its_project_and_repository() {
    let base = "https://bitbucket.example.com";
    assert_eq!(
        repository_of(
            base,
            "https://jdoe@bitbucket.example.com/scm/PRJ/my-repo.git"
        ),
        repo("PRJ", "my-repo")
    );
    assert_eq!(
        repository_of(base, "ssh://git@bitbucket.example.com:7999/PRJ/my-repo.git"),
        repo("PRJ", "my-repo")
    );
    assert_eq!(
        repository_of(
            base,
            "ssh://git@Bitbucket.Example.com:7999/%7Ejdoe/tools.git"
        ),
        repo("~jdoe", "tools")
    );
    assert_eq!(
        repository_of(base, "git@bitbucket.example.com:PRJ/my-repo.git"),
        repo("PRJ", "my-repo")
    );
    assert_eq!(
        repository_of(base, "https://bitbucket.example.com/scm/PRJ/no-suffix"),
        repo("PRJ", "no-suffix")
    );
}

#[test]
fn a_context_path_and_port_must_match_for_an_http_remote() {
    let base = "https://example.com/bitbucket";
    assert_eq!(
        repository_of(base, "https://example.com/bitbucket/scm/PRJ/r.git"),
        repo("PRJ", "r")
    );
    assert_eq!(
        repository_of(base, "https://example.com/scm/PRJ/r.git"),
        None
    );
    assert_eq!(
        repository_of("http://bb.local:7990", "http://bb.local:8080/scm/PRJ/r.git"),
        None
    );
}

#[test]
fn a_remote_elsewhere_or_of_another_shape_is_no_repository() {
    let base = "https://bitbucket.example.com";
    for remote in [
        "https://github.com/owner/repo.git",
        "https://bitbucket.example.com/projects/PRJ/repos/r/browse",
        "https://bitbucket.example.com/scm/PRJ/r/extra.git",
        r"C:\work\repo",
        "../other",
    ] {
        assert_eq!(repository_of(base, remote), None, "{remote}");
    }
}

fn remotes(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(name, address)| ((*name).to_owned(), (*address).to_owned()))
        .collect()
}

#[test]
fn the_servers_clone_links_name_its_other_addresses() {
    let page = json!({"values":[{"slug":"r","links":{"clone":[
        {"href":"https://jdoe@bitbucket.example.com:8443/bb/scm/prj/r.git","name":"http"},
        {"href":"ssh://git@192.0.2.10:7999/prj/r.git","name":"ssh"},
    ]}}]});
    let bases = clone_bases(&page);
    assert_eq!(
        bases,
        vec![
            "https://bitbucket.example.com:8443/bb".to_owned(),
            "ssh://192.0.2.10".to_owned(),
        ]
    );
    // A clone made from the clone button's SSH address, on the server's IP address.
    let found = first_match(
        &bases,
        &remotes(&[("origin", "ssh://git@192.0.2.10:7999/acme/acme-j.git")]),
    )
    .unwrap();
    assert_eq!(
        found,
        json!({"projectKey":"acme","slug":"acme-j","remote":"origin"})
    );
    // The SSH address takes SSH remotes only.
    assert_eq!(
        first_match(
            &bases,
            &remotes(&[("origin", "https://192.0.2.10/scm/acme/acme-j.git")])
        ),
        None
    );
    assert!(clone_bases(&json!({"values":[]})).is_empty());
    assert!(clone_bases(&json!({"errors":[]})).is_empty());
}

#[tokio::test]
async fn a_remote_on_an_ip_address_the_servers_host_resolves_to_is_the_servers() {
    let on_ip = remotes(&[
        ("upstream", "https://github.com/o/r.git"),
        ("origin", "ssh://git@127.0.0.1:7999/acme/acme-j.git"),
    ]);
    let bases = resolved_bases("https://localhost:8443/bb", &on_ip).await;
    assert_eq!(bases, vec!["https://127.0.0.1:8443/bb".to_owned()]);
    assert_eq!(
        first_match(&bases, &on_ip).unwrap()["slug"],
        json!("acme-j")
    );
    // A remote on another host name is not looked up, and an address the host does not resolve
    // to is not the server's.
    assert!(resolved_bases(
        "https://localhost",
        &remotes(&[("origin", "ssh://git@other.example.com/P/r.git")])
    )
    .await
    .is_empty());
    assert!(resolved_bases(
        "https://localhost",
        &remotes(&[("origin", "ssh://git@192.0.2.10:7999/P/r.git")])
    )
    .await
    .is_empty());
}

#[tokio::test]
async fn with_a_token_a_remote_on_the_servers_ssh_address_is_found() {
    let page = json!({"values":[{"links":{"clone":[
        {"href":"ssh://git@192.0.2.10:7999/prj/r.git","name":"ssh"},
    ]}}]});
    let (canned, seen) = canned(vec![(
        "/rest/api/1.0/repos?limit=1",
        200,
        "application/json",
        "",
        page.to_string(),
    )]);
    let base = serve(canned).await;
    let on_ip = remotes(&[("origin", "ssh://git@192.0.2.10:7999/acme/acme-j.git")]);
    let without = Server {
        product: Product::Bitbucket,
        base: base.clone(),
        token: None,
    };
    assert_eq!(remote::find(&without, &on_ip).await, None);
    assert!(seen.lock().unwrap().is_empty(), "no token, no request");
    let with = Server {
        token: Some("pat-1".into()),
        ..without
    };
    assert_eq!(
        remote::find(&with, &on_ip).await,
        Some(json!({"projectKey":"acme","slug":"acme-j","remote":"origin"}))
    );
    // Kept: the second look asks the server nothing.
    assert!(remote::find(&with, &on_ip).await.is_some());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn git_remote_v_gives_each_remote_once_with_its_fetch_address() {
    let output = "origin\thttps://a/scm/P/r.git (fetch)\norigin\thttps://push/scm/P/r.git (push)\nupstream\tssh://git@b/P/r.git (fetch)\nupstream\tssh://git@b/P/r.git (push)\n";
    assert_eq!(
        parse_remotes(output),
        vec![
            ("origin".to_owned(), "https://a/scm/P/r.git".to_owned()),
            ("upstream".to_owned(), "ssh://git@b/P/r.git".to_owned()),
        ]
    );
}

#[test]
fn the_server_words_of_jira_and_bitbucket_error_bodies_are_read() {
    assert_eq!(
        client::server_words(&json!({"errorMessages":["Issue does not exist"],"errors":{}}))
            .as_deref(),
        Some("Issue does not exist")
    );
    assert_eq!(
        client::server_words(&json!({"errorMessages":[],"errors":{"summary":"required"}}))
            .as_deref(),
        Some("summary: required")
    );
    assert_eq!(
        client::server_words(&json!({"errors":[{"context":null,"message":"Authentication failed.","exceptionName":"x"}]})).as_deref(),
        Some("Authentication failed.")
    );
    assert_eq!(client::server_words(&json!({"ok":true})), None);
}

/// One canned answer per path: status, content type, extra header lines, body. Records the
/// `Authorization` header of every request.
type Answer = (u16, &'static str, String, String);
/// Every request as (path, `Authorization` header).
type Seen = Arc<std::sync::Mutex<Vec<(String, String)>>>;

/// Every request in full: method, path, head, body.
type Requests = Arc<std::sync::Mutex<Vec<(String, String, String, String)>>>;

struct Canned {
    /// Keyed by path, or by `METHOD path` for an answer to one method only.
    answers: HashMap<String, Answer>,
    seen: Seen,
    requests: Requests,
}

async fn serve(canned: Canned) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let canned = Arc::new(canned);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let canned = canned.clone();
            tokio::spawn(async move {
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..n]);
                    if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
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
                let body_in = String::from_utf8_lossy(&bytes[end..end + length]).into_owned();
                let method = head.split_whitespace().next().unwrap_or("").to_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                canned.requests.lock().unwrap().push((
                    method.clone(),
                    path.clone(),
                    head.clone(),
                    body_in,
                ));
                let auth = head
                    .lines()
                    .find_map(|line| {
                        line.split_once(':')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                            .map(|(_, v)| v.trim().to_owned())
                    })
                    .unwrap_or_default();
                canned.seen.lock().unwrap().push((path.clone(), auth));
                let (status, kind, extra, body) = canned
                    .answers
                    .get(&format!("{method} {path}"))
                    .or_else(|| canned.answers.get(&path))
                    .cloned()
                    .unwrap_or((404, "application/json", String::new(), "{}".into()));
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    base
}

fn canned(answers: Vec<(&str, u16, &'static str, &str, String)>) -> (Canned, Seen) {
    let (canned, seen, _) = canned_with_requests(answers);
    (canned, seen)
}

fn canned_with_requests(
    answers: Vec<(&str, u16, &'static str, &str, String)>,
) -> (Canned, Seen, Requests) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let requests: Requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let answers = answers
        .into_iter()
        .map(|(path, status, kind, extra, body)| {
            (path.to_owned(), (status, kind, extra.to_owned(), body))
        })
        .collect();
    (
        Canned {
            answers,
            seen: seen.clone(),
            requests: requests.clone(),
        },
        seen,
        requests,
    )
}

#[tokio::test]
async fn the_jira_test_sends_the_token_and_answers_the_servers_own_json() {
    let info = json!({"baseUrl":"https://jira.example.com","version":"9.12.4","deploymentType":"Server","futureField":[1]});
    let me = json!({"name":"jdoe","displayName":"Jane Doe","emailAddress":"jane@example.com"});
    let (canned, seen) = canned(vec![
        (
            "/jira/rest/api/2/serverInfo",
            200,
            "application/json",
            "",
            info.to_string(),
        ),
        (
            "/jira/rest/api/2/myself",
            200,
            "application/json",
            "",
            me.to_string(),
        ),
    ]);
    let base = serve(canned).await;
    let server = Server {
        product: Product::Jira,
        base: format!("{base}/jira"),
        token: Some("pat-1".into()),
    };
    let answer = client::test(&server).await.unwrap();
    assert_eq!(answer["status"], "ok");
    assert_eq!(answer["server"], info);
    assert_eq!(answer["user"], me);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert!(
        seen.iter().all(|(_, auth)| auth == "Bearer pat-1"),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_refused_token_a_sign_in_page_and_a_wrong_path_are_said_in_words() {
    let (canned, _) = canned(vec![
        (
            "/a/rest/api/2/serverInfo",
            200,
            "application/json",
            "",
            "{}".into(),
        ),
        (
            "/a/rest/api/2/myself",
            401,
            "application/json",
            "",
            json!({"errorMessages":["You are not authenticated."]}).to_string(),
        ),
        (
            "/b/rest/api/2/serverInfo",
            200,
            "text/html",
            "",
            "<html><body>Log in</body></html>".into(),
        ),
    ]);
    let base = serve(canned).await;
    let server = |path: &str| Server {
        product: Product::Jira,
        base: format!("{base}{path}"),
        token: Some("secret-token-xyz".into()),
    };
    let refused = client::test(&server("/a")).await.unwrap_err();
    assert!(refused.contains("refused the token (401)"), "{refused}");
    assert!(refused.contains("You are not authenticated."), "{refused}");
    let page = client::test(&server("/b")).await.unwrap_err();
    assert!(page.contains("web page"), "{page}");
    let missing = client::test(&server("/c")).await.unwrap_err();
    assert!(missing.contains("404"), "{missing}");
    assert!(!format!("{refused}{page}{missing}").contains("secret-token-xyz"));
}

#[tokio::test]
async fn no_token_means_no_request() {
    let server = Server {
        product: Product::Bitbucket,
        base: "http://127.0.0.1:9".into(),
        token: None,
    };
    let error = client::test(&server).await.unwrap_err();
    assert!(error.contains("personal access token"), "{error}");
}

#[tokio::test]
async fn the_bitbucket_test_finds_the_tokens_user_by_the_name_the_server_gives() {
    let props = json!({"version":"8.19.1","buildNumber":"8019001","displayName":"Bitbucket"});
    let users = json!({"values":[
        {"name":"jdoe2","slug":"jdoe2","id":2},
        {"name":"JDoe","slug":"jdoe","id":1,"displayName":"Jane Doe","type":"NORMAL"}
    ],"isLastPage":true});
    let (canned, seen) = canned(vec![
        (
            "/rest/api/1.0/application-properties",
            200,
            "application/json",
            "",
            props.to_string(),
        ),
        (
            "/rest/api/1.0/dashboard/pull-requests?limit=1",
            200,
            "application/json",
            "X-AUSERNAME: jdoe\r\n",
            json!({"values":[]}).to_string(),
        ),
        (
            "/rest/api/1.0/users?filter=jdoe&limit=25",
            200,
            "application/json",
            "",
            users.to_string(),
        ),
    ]);
    let base = serve(canned).await;
    let server = Server {
        product: Product::Bitbucket,
        base,
        token: Some("bb".into()),
    };
    let answer = client::test(&server).await.unwrap();
    assert_eq!(answer["server"], props);
    assert_eq!(answer["userName"], "jdoe");
    assert_eq!(answer["user"], users["values"][1]);
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|(_, auth)| auth == "Bearer bb"));
}

#[tokio::test]
async fn an_unreachable_server_is_said_in_words() {
    // Nothing listens on a port the test just let go of.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let server = Server {
        product: Product::Jira,
        base: format!("http://127.0.0.1:{port}"),
        token: Some("pat".into()),
    };
    let error = client::test(&server).await.unwrap_err();
    assert!(
        error.contains("refused the connection") || error.contains("Could not connect"),
        "{error}"
    );
}

#[test]
fn an_issue_key_is_a_project_key_a_dash_and_a_number() {
    for key in ["PRJ-1", "abc-42", "A_B2-1234567"] {
        assert_eq!(super::jira::issue_key(key), Some(key), "{key}");
    }
    for key in [
        "",
        "PRJ",
        "PRJ-",
        "-1",
        "1PRJ-1",
        "PRJ-1a",
        "PRJ-1/../x",
        "PRJ 1-2",
        "P-R-1/x",
    ] {
        assert_eq!(super::jira::issue_key(key), None, "{key}");
    }
}

#[test]
fn the_board_keeps_its_question_and_board_across_a_new_address() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian.update(Product::Jira, None).unwrap();
    assert!(atlassian
        .update_board(&json!({"jql":"project = X"}))
        .is_err());
    atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    let view = atlassian
        .update_board(&json!({"jql":"  project = X  ","boardId":12}))
        .unwrap();
    assert_eq!(view["jira"]["jql"], "project = X");
    assert_eq!(view["jira"]["boardId"], 12);
    atlassian
        .update(Product::Jira, Some("https://jira2.example.com"))
        .unwrap();
    let board = atlassian.board().unwrap();
    assert_eq!(board.jql.as_deref(), Some("project = X"));
    assert_eq!(board.board_id, Some(12));
    // Leaving one out keeps it; null forgets it.
    let view = atlassian.update_board(&json!({"boardId":null})).unwrap();
    assert_eq!(view["jira"]["jql"], "project = X");
    assert_eq!(view["jira"]["boardId"], Value::Null);
    let view = atlassian.update_board(&json!({"jql":""})).unwrap();
    assert_eq!(view["jira"]["jql"], Value::Null);
    assert!(atlassian.update_board(&json!({"boardId":-1})).is_err());
    assert!(atlassian.update_board(&json!({"boardId":"x"})).is_err());
}

#[tokio::test]
async fn the_search_sends_the_question_as_a_query_value_and_answers_jiras_json() {
    let page = json!({"startAt":50,"maxResults":50,"total":51,"issues":[{"key":"PRJ-1","fields":{"summary":"S","customfield_10010":"kept"}}]});
    let (canned, _, requests) = canned_with_requests(vec![(
        "/rest/api/2/search?jql=project+%3D+%22A+%26+B%22&startAt=50&maxResults=50",
        200,
        "application/json",
        "",
        page.to_string(),
    )]);
    let base = serve(canned).await;
    let server = Server {
        product: Product::Jira,
        base,
        token: Some("t".into()),
    };
    let answer = super::jira::search(&server, "project = \"A & B\"", 50)
        .await
        .unwrap();
    assert_eq!(answer, page);
    assert_eq!(requests.lock().unwrap()[0].0, "GET");
}

#[tokio::test]
async fn a_transition_posts_its_id_and_jiras_refusal_is_said_in_its_words() {
    let refusal = json!({"errorMessages":[],"errors":{"resolution":"Resolution is required."}});
    let (canned, _, requests) = canned_with_requests(vec![
        (
            "POST /rest/api/2/issue/PRJ-1/transitions",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "POST /rest/api/2/issue/PRJ-2/transitions",
            400,
            "application/json",
            "",
            refusal.to_string(),
        ),
    ]);
    let base = serve(canned).await;
    let server = Server {
        product: Product::Jira,
        base,
        token: Some("t".into()),
    };
    super::jira::transition(&server, "PRJ-1", "31")
        .await
        .unwrap();
    let error = super::jira::transition(&server, "PRJ-2", "41")
        .await
        .unwrap_err();
    assert!(error.contains("answered 400"), "{error}");
    assert!(
        error.contains("resolution: Resolution is required."),
        "{error}"
    );
    assert!(super::jira::transition(&server, "PRJ-1", "3 1")
        .await
        .is_err());
    assert!(super::jira::transition(&server, "../x", "1").await.is_err());
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2, "a bad key or id sends nothing");
    let (method, _, head, body) = &requests[0];
    assert_eq!(method, "POST");
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        json!({"transition":{"id":"31"}})
    );
    let head = head.to_ascii_lowercase();
    assert!(head.contains("x-atlassian-token: no-check"), "{head}");
    assert!(head.contains("content-type: application/json"), "{head}");
}

#[tokio::test]
async fn boards_are_narrowed_by_name_and_a_boards_columns_come_as_they_are() {
    let boards = json!({"values":[{"id":7,"name":"Team board","type":"scrum"}],"isLast":true});
    let config =
        json!({"id":7,"columnConfig":{"columns":[{"name":"To Do","statuses":[{"id":"1"}]}]}});
    let (canned, _) = canned(vec![
        (
            "/rest/agile/1.0/board?startAt=0&maxResults=50&name=Team+board",
            200,
            "application/json",
            "",
            boards.to_string(),
        ),
        (
            "/rest/agile/1.0/board/7/configuration",
            200,
            "application/json",
            "",
            config.to_string(),
        ),
    ]);
    let base = serve(canned).await;
    let server = Server {
        product: Product::Jira,
        base,
        token: Some("t".into()),
    };
    assert_eq!(
        super::jira::boards(&server, Some(" Team board "), 0)
            .await
            .unwrap(),
        boards
    );
    assert_eq!(
        super::jira::board_configuration(&server, 7).await.unwrap(),
        config
    );
}

fn jira_at(base: String) -> Server {
    Server {
        product: Product::Jira,
        base,
        token: Some("t".into()),
    }
}

/// A canned 200 with a JSON body.
fn ok<'a>(path: &'a str, body: &Value) -> (&'a str, u16, &'static str, &'a str, String) {
    (path, 200, "application/json", "", body.to_string())
}

/// The paths asked so far, in order.
fn paths(requests: &Requests) -> Vec<String> {
    requests
        .lock()
        .unwrap()
        .iter()
        .map(|(_, path, _, _)| path.clone())
        .collect()
}

#[test]
fn the_boards_own_issues_are_a_saved_choice_that_needs_a_board() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    let file = || -> Value {
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap()
    };
    // No board yet: neither the source nor a sprint can be saved.
    let error = atlassian
        .update_board(&json!({"issueSource":"board"}))
        .unwrap_err();
    assert!(error.contains("Choose a board first"), "{error}");
    let error = atlassian.update_board(&json!({"sprintId":31})).unwrap_err();
    assert!(error.contains("Choose a board first"), "{error}");
    assert_eq!(atlassian.view()["jira"]["issueSource"], "query");

    // The board may come in the same message.
    let view = atlassian
        .update_board(&json!({"boardId":7,"issueSource":"board","sprintId":31}))
        .unwrap();
    assert_eq!(view["jira"]["boardId"], 7);
    assert_eq!(view["jira"]["issueSource"], "board");
    assert_eq!(view["jira"]["sprintId"], 31);
    let board = atlassian.board().unwrap();
    assert_eq!(board.source, IssueSource::Board);
    assert_eq!(board.sprint_id, Some(31));

    // The same board again keeps the sprint, another board forgets it and keeps the source.
    let view = atlassian.update_board(&json!({"boardId":7})).unwrap();
    assert_eq!(view["jira"]["sprintId"], 31);
    let view = atlassian.update_board(&json!({"boardId":8})).unwrap();
    assert_eq!(view["jira"]["sprintId"], Value::Null);
    assert_eq!(view["jira"]["issueSource"], "board");
    let view = atlassian
        .update_board(&json!({"boardId":9,"sprintId":40}))
        .unwrap();
    assert_eq!(
        view["jira"]["sprintId"], 40,
        "a sprint given with its board"
    );
    let view = atlassian.update_board(&json!({"sprintId":null})).unwrap();
    assert_eq!(view["jira"]["sprintId"], Value::Null);

    // Only the board is written: the search is the absent value.
    let view = atlassian
        .update_board(&json!({"issueSource":"query"}))
        .unwrap();
    assert_eq!(view["jira"]["issueSource"], "query");
    assert!(file()["jira"].get("issueSource").is_none(), "{}", file());
    for refused in [
        json!({"issueSource":"sprint"}),
        json!({"issueSource":null}),
        json!({"sprintId":0}),
        json!({"sprintId":"31"}),
        json!({"boardId":null,"issueSource":"board"}),
    ] {
        assert!(atlassian.update_board(&refused).is_err(), "{refused}");
    }
    assert_eq!(
        file()["jira"]["boardId"],
        9,
        "a refused change saves nothing"
    );

    // No board: the source and the sprint go with it.
    atlassian
        .update_board(&json!({"issueSource":"board","sprintId":41}))
        .unwrap();
    let view = atlassian.update_board(&json!({"boardId":null})).unwrap();
    assert_eq!(view["jira"]["boardId"], Value::Null);
    assert_eq!(view["jira"]["issueSource"], "query");
    assert_eq!(view["jira"]["sprintId"], Value::Null);
    let jira = file()["jira"].clone();
    assert!(
        jira.get("issueSource").is_none() && jira.get("sprintId").is_none(),
        "{jira}"
    );

    // A file that names the board's issues without a board is read as the search.
    std::fs::write(
        dir.path().join(FILE_NAME),
        r#"{"jira":{"url":"https://jira.example.com","issueSource":"board","sprintId":5}}"#,
    )
    .unwrap();
    let board = atlassian.board().unwrap();
    assert_eq!(board.source, IssueSource::Query);
    assert_eq!(board.sprint_id, None);
}

#[tokio::test]
async fn the_board_source_asks_the_active_sprints_and_then_that_sprints_issues() {
    let sprints = json!({"maxResults":50,"startAt":0,"isLast":true,"values":[
        {"id":31,"self":"https://jira.example.com/rest/agile/1.0/sprint/31","state":"active","name":"Sprint 12","originBoardId":7,"goal":"kept"}
    ]});
    let narrowed = json!({"expand":"schema,names","startAt":50,"maxResults":50,"total":51,"issues":[{"key":"PRJ-1","fields":{"summary":"S","sprint":{"id":31},"customfield_10010":"kept"}}]});
    let whole =
        json!({"startAt":0,"maxResults":50,"total":2,"issues":[{"key":"PRJ-1"},{"key":"PRJ-2"}]});
    let found = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"PRJ-9"}]});
    let default_search = format!(
        "/rest/api/2/search?jql={}&startAt=0&maxResults=50",
        client::query_value(super::jira::DEFAULT_JQL)
    );
    let (canned, _, requests) = canned_with_requests(vec![
        ok("/rest/agile/1.0/board/7/sprint?state=active", &sprints),
        ok(
            "/rest/agile/1.0/board/7/sprint/31/issue?startAt=50&maxResults=50&jql=labels+%3D+%22a+%26+b%22",
            &narrowed,
        ),
        ok(
            "/rest/agile/1.0/board/7/sprint/31/issue?startAt=0&maxResults=50",
            &whole,
        ),
        ok(&default_search, &found),
    ]);
    let base = serve(canned).await;
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian.update(Product::Jira, Some(&base)).unwrap();
    atlassian.set_token(Product::Jira, Some("t")).unwrap();
    atlassian
        .update_board(&json!({"jql":"labels = \"a & b\"","boardId":7,"issueSource":"board"}))
        .unwrap();
    let server = atlassian.server(Product::Jira).unwrap();

    // The saved question narrows the sprint.
    let answer = super::jira::issues(&server, &atlassian.board().unwrap(), 50)
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({
            "jql":"labels = \"a & b\"",
            "search":narrowed,
            "source":"sprint",
            "sprint":sprints["values"][0],
            "sprints":sprints["values"],
            "onlyMine":false,
        })
    );

    // No saved question: the sprint is the team's, so the default question is not asked of it.
    atlassian.update_board(&json!({"jql":null})).unwrap();
    let answer = super::jira::issues(&server, &atlassian.board().unwrap(), 0)
        .await
        .unwrap();
    assert_eq!(answer["jql"], Value::Null);
    assert_eq!(answer["search"], whole);
    assert_eq!(answer["source"], "sprint");

    // Back to the search: the default question, and the board is not asked.
    atlassian
        .update_board(&json!({"issueSource":"query"}))
        .unwrap();
    let answer = super::jira::issues(&server, &atlassian.board().unwrap(), 0)
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({
            "jql":super::jira::DEFAULT_JQL,
            "search":found,
            "source":"query",
            "sprint":null,
            "sprints":[],
            "onlyMine":false,
        })
    );
    assert_eq!(
        paths(&requests),
        [
            "/rest/agile/1.0/board/7/sprint?state=active",
            "/rest/agile/1.0/board/7/sprint/31/issue?startAt=50&maxResults=50&jql=labels+%3D+%22a+%26+b%22",
            "/rest/agile/1.0/board/7/sprint?state=active",
            "/rest/agile/1.0/board/7/sprint/31/issue?startAt=0&maxResults=50",
            default_search.as_str(),
        ]
    );
    assert!(requests
        .lock()
        .unwrap()
        .iter()
        .all(|(method, ..)| method == "GET"));
}

#[tokio::test]
async fn a_saved_sprint_is_used_while_it_is_active_and_the_first_one_when_it_is_gone() {
    let sprints = json!({"values":[
        {"id":31,"state":"active","name":"Team A 12"},
        {"id":32,"state":"active","name":"Team B 12"}
    ]});
    let first = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"A-1"}]});
    let second = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"B-1"}]});
    let (canned, _, requests) = canned_with_requests(vec![
        ok("/rest/agile/1.0/board/7/sprint?state=active", &sprints),
        ok(
            "/rest/agile/1.0/board/7/sprint/31/issue?startAt=0&maxResults=50",
            &first,
        ),
        ok(
            "/rest/agile/1.0/board/7/sprint/32/issue?startAt=0&maxResults=50",
            &second,
        ),
    ]);
    let server = jira_at(serve(canned).await);
    let board = |sprint_id| BoardView {
        jql: None,
        board_id: Some(7),
        source: IssueSource::Board,
        sprint_id,
        only_mine: false,
    };
    let answer = super::jira::issues(&server, &board(Some(32)), 0)
        .await
        .unwrap();
    assert_eq!(answer["sprint"], sprints["values"][1]);
    assert_eq!(answer["search"], second);
    assert_eq!(answer["sprints"], sprints["values"], "both are offered");

    // Sprint 30 has ended since it was picked.
    let answer = super::jira::issues(&server, &board(Some(30)), 0)
        .await
        .unwrap();
    assert_eq!(answer["sprint"], sprints["values"][0]);
    assert_eq!(answer["search"], first);

    let answer = super::jira::issues(&server, &board(None), 0).await.unwrap();
    assert_eq!(answer["sprint"], sprints["values"][0]);
    let asked = paths(&requests);
    assert_eq!(asked.len(), 6, "{asked:?}");
    assert!(asked[1].contains("/sprint/32/issue"), "{asked:?}");
    assert!(asked[3].contains("/sprint/31/issue"), "{asked:?}");
}

#[tokio::test]
async fn a_board_without_sprints_or_without_an_active_one_gives_its_own_issues() {
    let kanban = json!({"errorMessages":["The board does not support sprints"],"errors":{}});
    let seven = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"K-1"}]});
    let eight = json!({"startAt":50,"maxResults":50,"total":51,"issues":[{"key":"S-1"}]});
    let (canned, _, requests) = canned_with_requests(vec![
        (
            "/rest/agile/1.0/board/7/sprint?state=active",
            400,
            "application/json",
            "",
            kanban.to_string(),
        ),
        ok(
            "/rest/agile/1.0/board/7/issue?startAt=0&maxResults=50",
            &seven,
        ),
        ok(
            "/rest/agile/1.0/board/8/sprint?state=active",
            &json!({"maxResults":50,"startAt":0,"isLast":true,"values":[]}),
        ),
        ok(
            "/rest/agile/1.0/board/8/issue?startAt=50&maxResults=50&jql=project+%3D+X",
            &eight,
        ),
    ]);
    let server = jira_at(serve(canned).await);
    let board = |board_id, jql: Option<&str>, sprint_id| BoardView {
        jql: jql.map(str::to_owned),
        board_id: Some(board_id),
        source: IssueSource::Board,
        sprint_id,
        only_mine: false,
    };
    // A Kanban board: Jira answers 400 to the sprint request.
    let answer = super::jira::issues(&server, &board(7, None, None), 0)
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({"jql":null,"search":seven,"source":"board","sprint":null,"sprints":[],"onlyMine":false})
    );
    // A Scrum board between sprints, with a saved sprint that has ended.
    let answer = super::jira::issues(&server, &board(8, Some("project = X"), Some(31)), 50)
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({"jql":"project = X","search":eight,"source":"board","sprint":null,"sprints":[],"onlyMine":false})
    );
    assert_eq!(paths(&requests).len(), 4);
}

#[tokio::test]
async fn a_refused_sprint_request_is_an_error_and_never_the_boards_issues() {
    let issues = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"K-1"}]});
    let (canned, _, requests) = canned_with_requests(vec![
        (
            "/rest/agile/1.0/board/7/sprint?state=active",
            403,
            "application/json",
            "",
            json!({"errorMessages":["You do not have permission to view this board."]}).to_string(),
        ),
        (
            "/rest/agile/1.0/board/8/sprint?state=active",
            401,
            "application/json",
            "",
            "{}".into(),
        ),
        ok(
            "/rest/agile/1.0/board/7/issue?startAt=0&maxResults=50",
            &issues,
        ),
        ok(
            "/rest/agile/1.0/board/8/issue?startAt=0&maxResults=50",
            &issues,
        ),
        ok(
            "/rest/agile/1.0/board/9/issue?startAt=0&maxResults=50",
            &issues,
        ),
    ]);
    let server = jira_at(serve(canned).await);
    let board = |board_id| BoardView {
        jql: None,
        board_id: Some(board_id),
        source: IssueSource::Board,
        sprint_id: None,
        only_mine: false,
    };
    let error = super::jira::issues(&server, &board(7), 0)
        .await
        .unwrap_err();
    assert!(error.contains("(403)"), "{error}");
    assert!(
        error.contains("You do not have permission to view this board."),
        "{error}"
    );
    let error = super::jira::issues(&server, &board(8), 0)
        .await
        .unwrap_err();
    assert!(error.contains("(401)"), "{error}");
    // Board 9 is not there: the canned server answers 404.
    let error = super::jira::issues(&server, &board(9), 0)
        .await
        .unwrap_err();
    assert!(error.contains("(404)"), "{error}");
    let asked = paths(&requests);
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked
        .iter()
        .all(|path| path.ends_with("/sprint?state=active")));

    // A server that cannot be reached is an error too.
    let gone = jira_at("http://127.0.0.1:1".into());
    assert!(super::jira::issues(&gone, &board(7), 0).await.is_err());
}

#[test]
fn a_query_is_saved_under_a_name_and_the_same_name_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    // A cleared address saves no query; the default address would.
    std::fs::write(dir.path().join(FILE_NAME), r#"{"jira":{"url":null}}"#).unwrap();
    let error = atlassian.create_query("Mine", "project = X").unwrap_err();
    assert!(
        error.contains("Settings › Jira, Bitbucket & Office"),
        "{error}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap(),
        r#"{"jira":{"url":null}}"#
    );
    std::fs::write(
        dir.path().join(FILE_NAME),
        r#"{"jira":{"url":"https://jira.example.com","later":{"kept":true}}}"#,
    )
    .unwrap();

    let view = atlassian
        .create_query(
            "  Sprint bugs  ",
            "  type = Bug AND sprint in openSprints()  ",
        )
        .unwrap();
    let queries = view["jira"]["queries"].as_array().unwrap().clone();
    assert_eq!(queries.len(), 1);
    let first_id = queries[0]["id"].as_str().unwrap().to_owned();
    assert!(uuid::Uuid::parse_str(&first_id).is_ok(), "{first_id}");
    assert_eq!(
        queries[0],
        json!({"id":first_id,"name":"Sprint bugs","jql":"type = Bug AND sprint in openSprints()"})
    );
    let view = atlassian
        .create_query("Mine", "assignee = currentUser()")
        .unwrap();
    let second_id = view["jira"]["queries"][1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first_id, second_id);

    // The same name in another case: the new JQL, the same id, name and place.
    let view = atlassian.create_query("SPRINT BUGS", "type = Bug").unwrap();
    assert_eq!(
        view["jira"]["queries"],
        json!([
            {"id":first_id,"name":"Sprint bugs","jql":"type = Bug"},
            {"id":second_id,"name":"Mine","jql":"assignee = currentUser()"},
        ])
    );

    // A bad name or a bad JQL saves nothing.
    let long_name = "n".repeat(MAX_QUERY_NAME + 1);
    let long_jql = format!("summary ~ \"{}\"", "x".repeat(4096));
    for (name, jql) in [
        ("", "project = X"),
        ("   ", "project = X"),
        (long_name.as_str(), "project = X"),
        ("Empty", ""),
        ("Empty", "   "),
        ("Long", long_jql.as_str()),
    ] {
        assert!(
            atlassian.create_query(name, jql).is_err(),
            "{name:?} {jql:?}"
        );
    }
    assert_eq!(
        atlassian.view()["jira"]["queries"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Eighty characters are a name, counted as characters and not as bytes.
    let eighty = "ş".repeat(MAX_QUERY_NAME);
    let view = atlassian.create_query(&eighty, "project = X").unwrap();
    let eighty_id = view["jira"]["queries"][2]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(view["jira"]["queries"][2]["name"], eighty);

    // They stay with a new address, beside the fields this version does not know.
    atlassian
        .update(Product::Jira, Some("https://jira2.example.com"))
        .unwrap();
    atlassian.update_board(&json!({"boardId":3})).unwrap();
    let view = atlassian.view();
    assert_eq!(view["jira"]["url"], "https://jira2.example.com");
    assert_eq!(view["jira"]["queries"].as_array().unwrap().len(), 3);
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(file["jira"]["later"], json!({"kept":true}));
    assert_eq!(file["jira"]["queries"][1]["name"], "Mine");

    // Deleting: one that is not there is not an error, and the last one takes the list with it.
    let view = atlassian.delete_query("not-an-id").unwrap();
    assert_eq!(view["jira"]["queries"].as_array().unwrap().len(), 3);
    let view = atlassian.delete_query(&first_id).unwrap();
    assert_eq!(
        view["jira"]["queries"],
        json!([
            {"id":second_id,"name":"Mine","jql":"assignee = currentUser()"},
            {"id":eighty_id,"name":eighty,"jql":"project = X"},
        ])
    );
    atlassian.delete_query(&second_id).unwrap();
    let view = atlassian.delete_query(&eighty_id).unwrap();
    assert_eq!(view["jira"]["queries"], json!([]));
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert!(file["jira"].get("queries").is_none(), "{file}");
    assert_eq!(file["jira"]["boardId"], 3);
}

#[test]
fn at_most_fifty_queries_are_kept_and_a_replacement_is_not_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    for n in 0..MAX_QUERIES {
        atlassian
            .create_query(&format!("Query {n}"), &format!("project = P{n}"))
            .unwrap();
    }
    let error = atlassian
        .create_query("One more", "project = X")
        .unwrap_err();
    assert!(error.contains("At most 50"), "{error}");
    let view = atlassian.create_query("query 49", "project = New").unwrap();
    let queries = view["jira"]["queries"].as_array().unwrap();
    assert_eq!(queries.len(), MAX_QUERIES);
    assert_eq!(queries[49]["jql"], "project = New");
    assert_eq!(
        queries[0]["name"], "Query 0",
        "in the order they were saved"
    );
    let id = queries[0]["id"].as_str().unwrap().to_owned();
    atlassian.delete_query(&id).unwrap();
    atlassian.create_query("One more", "project = X").unwrap();
}

#[test]
fn a_query_the_file_holds_in_another_shape_is_left_out_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let broken = "{ not json";
    std::fs::write(dir.path().join(FILE_NAME), broken).unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    // Neither a delete nor a refused save replaces a file that could not be read.
    assert_eq!(atlassian.delete_query("x").unwrap()["notice"], NOTICE);
    assert!(atlassian.create_query("Mine", "project = X").is_err());
    // Nor does a board setting, though the default addresses would otherwise allow one.
    assert!(atlassian
        .update_board(&json!({"jql":"project = X"}))
        .is_err());
    assert!(atlassian.set_auto_review(false).is_err());
    assert_eq!(
        std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap(),
        broken
    );

    std::fs::write(
        dir.path().join(FILE_NAME),
        r#"{"jira":{"url":"https://jira.example.com","queries":[
            {"id":"a","name":"Kept","jql":"project = A","colour":"red"},
            {"name":"No id","jql":"project = B"},
            "text"
        ]}}"#,
    )
    .unwrap();
    assert_eq!(
        atlassian.view()["jira"]["queries"],
        json!([{"id":"a","name":"Kept","jql":"project = A","colour":"red"}])
    );
    let view = atlassian.create_query("kept", "project = C").unwrap();
    assert_eq!(
        view["jira"]["queries"],
        json!([{"id":"a","name":"Kept","jql":"project = C","colour":"red"}])
    );
    let file: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(file["jira"]["queries"].as_array().unwrap().len(), 3);
}

fn bitbucket(base: String) -> Server {
    Server {
        product: Product::Bitbucket,
        base,
        token: Some("t".into()),
    }
}

#[test]
fn a_repository_and_a_branch_are_checked_before_they_are_sent() {
    use super::bitbucket::{branch_name, Repo};
    assert!(Repo::new("PRJ", "my-app.web").is_ok());
    assert_eq!(Repo::new(" ~jdoe ", "notes").unwrap().project_key, "~jdoe");
    for (key, slug) in [
        ("", "a"),
        ("P/x", "a"),
        ("PRJ", ".."),
        ("PRJ", "a b"),
        ("~", "a"),
        ("PRJ", "a?b"),
    ] {
        assert!(Repo::new(key, slug).is_err(), "{key} {slug}");
    }
    assert_eq!(
        branch_name("refs/heads/feature/PRJ-1-x"),
        Some("feature/PRJ-1-x")
    );
    assert_eq!(branch_name(" main "), Some("main"));
    for name in [
        "", "-x", "a..b", "a b", "a~1", "x:y", "a/", "/a", "a@{1}", "a\\b", "a.",
    ] {
        assert_eq!(branch_name(name), None, "{name}");
    }
}

#[tokio::test]
async fn the_builds_of_a_pull_request_are_its_latest_commits_as_bitbucket_keeps_them() {
    use super::bitbucket::{self, commit_id};
    let commit = "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567";
    let page = json!({"size":2,"isLastPage":true,"values":[
        {"state":"FAILED","key":"ci","name":"CI #41","url":"https://ci/41","description":"2 tests failed","dateAdded":1,"extra":"kept"},
        {"state":"SUCCESSFUL","key":"lint","name":"Lint","url":"https://ci/l","dateAdded":2}
    ]});
    let (canned, _, requests) = canned_with_requests(vec![(
        "/rest/build-status/1.0/commits/0a1b2c3d4e5f60718293a4b5c6d7e8f901234567?limit=50",
        200,
        "application/json",
        "",
        page.to_string(),
    )]);
    let server = bitbucket(serve(canned).await);
    let pull_request = json!({"fromRef":{"latestCommit":commit}});
    // Every field the server sent is passed on as it came.
    assert_eq!(
        bitbucket::pull_request_builds(&server, &pull_request)
            .await
            .unwrap(),
        page
    );
    // No commit named: nothing is asked.
    assert_eq!(
        bitbucket::pull_request_builds(&server, &json!({"fromRef":{}}))
            .await
            .unwrap(),
        Value::Null
    );
    // A commit id goes into a path, so anything else is refused before a request.
    for bad in ["", "abc", "0a1b2c3d/../x", "0a1b2c3?x=1", &"a".repeat(65)] {
        assert_eq!(commit_id(bad), None, "{bad}");
        assert!(bitbucket::builds(&server, bad).await.is_err(), "{bad}");
    }
    assert_eq!(commit_id(" 0a1b2c3 "), Some("0a1b2c3"));
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_builds_of_a_list_are_counted_in_one_request() {
    use super::bitbucket;
    let first = "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567";
    let second = "1a1b2c3d4e5f60718293a4b5c6d7e8f901234567";
    // The second commit has no build: Bitbucket leaves it out. A count it adds later is kept.
    let counts = json!({(first): {"successful": 2, "inProgress": 0, "failed": 1, "unknown": 1}});
    let path = "/rest/build-status/1.0/commits/stats";
    let (canned, _, requests) = canned_with_requests(vec![(
        path,
        200,
        "application/json",
        "",
        counts.to_string(),
    )]);
    let server = bitbucket(serve(canned).await);
    assert_eq!(
        bitbucket::build_counts(&server, &[second, first, "not/a-commit", first])
            .await
            .unwrap(),
        counts
    );
    let sent = requests.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].0.as_str(), sent[0].1.as_str()), ("POST", path));
    // Each commit once, and nothing that is none.
    assert_eq!(sent[0].3, json!([first, second]).to_string());
    // An empty list asks nothing.
    assert_eq!(
        bitbucket::build_counts(&server, &["", "main"])
            .await
            .unwrap(),
        json!({})
    );
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_pull_request_is_opened_with_both_refs_in_the_same_repository() {
    use super::bitbucket::{self, NewPullRequest, Repo};
    let made = json!({"id":12,"title":"PRJ-1: T","state":"OPEN","links":{"self":[{"href":"https://b/pr/12"}]}});
    let (canned, _, requests) = canned_with_requests(vec![(
        "POST /rest/api/1.0/projects/PRJ/repos/app/pull-requests",
        201,
        "application/json",
        "",
        made.to_string(),
    )]);
    let server = bitbucket(serve(canned).await);
    let repo = Repo::new("PRJ", "app").unwrap();
    let new = NewPullRequest {
        title: " PRJ-1: T ".into(),
        description: "Why".into(),
        from_branch: "feature/PRJ-1-t".into(),
        to_branch: "refs/heads/main".into(),
        reviewers: vec!["jdoe".into(), " ".into()],
    };
    assert_eq!(
        bitbucket::create_pull_request(&server, &repo, &new)
            .await
            .unwrap(),
        made
    );
    let same = NewPullRequest {
        to_branch: "feature/PRJ-1-t".into(),
        ..new.clone()
    };
    assert!(bitbucket::create_pull_request(&server, &repo, &same)
        .await
        .is_err());
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    let repository = json!({"slug":"app","project":{"key":"PRJ"}});
    assert_eq!(
        serde_json::from_str::<Value>(&requests[0].3).unwrap(),
        json!({
            "title":"PRJ-1: T",
            "description":"Why",
            "fromRef":{"id":"refs/heads/feature/PRJ-1-t","repository":repository},
            "toRef":{"id":"refs/heads/main","repository":repository},
            "reviewers":[{"user":{"name":"jdoe"}}],
        })
    );
}

#[tokio::test]
async fn a_line_comment_carries_its_anchor_and_a_reply_only_its_parent() {
    use super::bitbucket::{self, Anchor, Repo};
    let (canned, _, requests) = canned_with_requests(vec![(
        "POST /rest/api/1.0/projects/PRJ/repos/app/pull-requests/7/comments",
        201,
        "application/json",
        "",
        json!({"id":1}).to_string(),
    )]);
    let server = bitbucket(serve(canned).await);
    let repo = Repo::new("PRJ", "app").unwrap();
    let anchor =
        Anchor::parse(&json!({"path":"src/a.rs","line":4,"lineType":"ADDED","fileType":"TO"}))
            .unwrap();
    bitbucket::comment(&server, &repo, 7, " Check this ", Some(&anchor), None)
        .await
        .unwrap();
    bitbucket::comment(&server, &repo, 7, "Agreed", Some(&anchor), Some(1))
        .await
        .unwrap();
    assert!(bitbucket::comment(&server, &repo, 7, "  ", None, None)
        .await
        .is_err());
    assert!(bitbucket::comment(&server, &repo, 0, "x", None, None)
        .await
        .is_err());
    assert!(Anchor::parse(&json!({"path":"a","line":0})).is_err());
    assert!(Anchor::parse(&json!({"path":"a","line":1,"lineType":"NEW"})).is_err());
    assert!(Anchor::parse(&json!({"line":1})).is_err());
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&requests[0].3).unwrap(),
        json!({"text":"Check this","anchor":{"path":"src/a.rs","diffType":"EFFECTIVE","line":4,"lineType":"ADDED","fileType":"TO"}})
    );
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].3).unwrap(),
        json!({"text":"Agreed","parent":{"id":1}})
    );
}

#[tokio::test]
async fn a_verdict_is_put_on_the_tokens_own_participant() {
    use super::bitbucket::{self, Repo};
    let (canned, _, requests) = canned_with_requests(vec![
        (
            "/rest/api/1.0/dashboard/pull-requests?limit=1",
            200,
            "application/json",
            "X-AUSERNAME: J.Doe\r\n",
            json!({"values":[]}).to_string(),
        ),
        (
            "/rest/api/1.0/users?filter=J.Doe&limit=25",
            200,
            "application/json",
            "",
            json!({"values":[{"name":"j.doe2","slug":"j.doe2"},{"name":"j.doe","slug":"j.doe"}]})
                .to_string(),
        ),
        (
            "PUT /rest/api/1.0/projects/PRJ/repos/app/pull-requests/7/participants/j.doe",
            200,
            "application/json",
            "",
            json!({"status":"NEEDS_WORK","approved":false}).to_string(),
        ),
    ]);
    let server = bitbucket(serve(canned).await);
    let repo = Repo::new("PRJ", "app").unwrap();
    let answer = bitbucket::set_status(&server, &repo, 7, "NEEDS_WORK")
        .await
        .unwrap();
    assert_eq!(answer["status"], "NEEDS_WORK");
    assert!(bitbucket::set_status(&server, &repo, 7, "MERGED")
        .await
        .is_err());
    let requests = requests.lock().unwrap().clone();
    let put = requests.iter().find(|request| request.0 == "PUT").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&put.3).unwrap(),
        json!({"status":"NEEDS_WORK"})
    );
}

#[tokio::test]
async fn my_pull_requests_and_a_branchs_are_asked_with_their_filters() {
    use super::bitbucket::{self, Repo};
    let mine = json!({"values":[{"id":3}],"isLastPage":true});
    let of_branch = json!({"values":[{"id":9,"state":"MERGED"}]});
    let (canned, _) = canned(vec![
        (
            "/rest/api/1.0/dashboard/pull-requests?role=REVIEWER&state=OPEN&order=NEWEST&start=0&limit=50",
            200,
            "application/json",
            "",
            mine.to_string(),
        ),
        (
            "/rest/api/1.0/projects/PRJ/repos/app/pull-requests?at=refs%2Fheads%2Ffeature%2FPRJ-1-x&direction=OUTGOING&state=ALL&order=NEWEST&limit=50",
            200,
            "application/json",
            "",
            of_branch.to_string(),
        ),
    ]);
    let server = bitbucket(serve(canned).await);
    let repo = Repo::new("PRJ", "app").unwrap();
    assert_eq!(
        bitbucket::dashboard(&server, "REVIEWER", 0).await.unwrap(),
        mine
    );
    assert!(bitbucket::dashboard(&server, "OWNER", 0).await.is_err());
    assert_eq!(
        bitbucket::branch_pull_requests(&server, &repo, "feature/PRJ-1-x")
            .await
            .unwrap(),
        of_branch
    );
}

#[test]
fn a_branch_is_suggested_from_the_key_and_the_summary() {
    use super::jira::{branch_for, slug};
    assert_eq!(
        branch_for("PRJ-12", "Login page: fix the Çağrı ışığı!"),
        "feature/PRJ-12-login-page-fix-the-cagri-isigi"
    );
    assert_eq!(branch_for("PRJ-1", "  ---  "), "feature/PRJ-1");
    assert_eq!(branch_for("PRJ-1", "日本語"), "feature/PRJ-1");
    let long = slug("one two three four five six seven eight nine ten eleven twelve");
    assert_eq!(long, "one-two-three-four-five-six-seven-eight");
    assert_eq!(
        slug("abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz").len(),
        40
    );
    assert!(super::bitbucket::branch_name(&branch_for("PRJ-12", "Şifre sıfırlama")).is_some());
}

#[test]
fn a_chat_from_an_issue_starts_with_the_issues_own_words() {
    use super::jira::{acceptance_criteria, work_prompt};
    let issue = json!({
        "key": "PRJ-12",
        "names": {"customfield_10010": "Acceptance Criteria", "customfield_10011": "Sprint"},
        "fields": {
            "summary": "Reset a password",
            "issuetype": {"name": "Story"},
            "priority": {"name": "High"},
            "status": {"name": "To Do"},
            "description": "h2. Why\nUsers forget.",
            "customfield_10010": "* A mail is sent\n* The link expires",
            "customfield_10011": "Sprint 4",
        }
    });
    assert_eq!(
        acceptance_criteria(&issue).as_deref(),
        Some("* A mail is sent\n* The link expires")
    );
    let prompt = work_prompt(
        "https://jira.example.com/",
        &issue,
        Some("feature/PRJ-12-reset-a-password"),
    );
    assert_eq!(
        prompt,
        "Work on Jira issue PRJ-12: Reset a password\nhttps://jira.example.com/browse/PRJ-12\nType: Story · Priority: High · Status: To Do\nBranch: feature/PRJ-12-reset-a-password\n\nDescription:\nh2. Why\nUsers forget.\n\nAcceptance criteria:\n* A mail is sent\n* The link expires\n"
    );
    let bare = json!({"key":"PRJ-1","fields":{"summary":"S","description":null}});
    assert_eq!(acceptance_criteria(&bare), None);
    assert_eq!(
        work_prompt("https://j", &bare, None),
        "Work on Jira issue PRJ-1: S\nhttps://j/browse/PRJ-1\n\nThe issue has no description.\n"
    );
}

#[test]
fn started_work_is_kept_per_issue_and_a_pull_request_stays_with_its_branch() {
    use super::work::Work;
    let dir = tempfile::tempdir().unwrap();
    let work = Work::at(&dir.path().join("atlassian-work.json"));
    assert_eq!(work.view(), json!({"issues":{},"notice":null}));
    work.start(
        "PRJ-1",
        "D:/code/app",
        Some("feature/PRJ-1-x"),
        "2026-11-11T09:00:00Z",
    )
    .unwrap();
    work.set_pull_request("PRJ-1", json!({"projectKey":"PRJ","slug":"app","id":7}))
        .unwrap();
    work.set_pull_request("PRJ-9", json!({"id":1})).unwrap();
    // Started again on the same branch: the pull request is still its.
    let again = work
        .start(
            "PRJ-1",
            "D:/code/app",
            Some("feature/PRJ-1-x"),
            "2026-11-12T09:00:00Z",
        )
        .unwrap();
    assert_eq!(again["pullRequest"]["id"], 7);
    // Another branch starts afresh.
    let other = work
        .start(
            "PRJ-1",
            "D:/code/app",
            Some("feature/PRJ-1-y"),
            "2026-11-13T09:00:00Z",
        )
        .unwrap();
    assert!(other.get("pullRequest").is_none());
    assert_eq!(work.of("PRJ-1").unwrap()["branch"], "feature/PRJ-1-y");
    assert!(work.of("PRJ-9").is_none());
    work.forget("PRJ-1").unwrap();
    assert_eq!(work.view()["issues"], json!({}));
}

#[test]
fn unreadable_started_work_is_a_notice_and_its_bytes_are_kept_on_the_next_save() {
    use super::work::Work;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("atlassian-work.json");
    std::fs::write(&path, b"{ not json").unwrap();
    let work = Work::at(&path);
    let view = work.view();
    assert_eq!(view["issues"], json!({}));
    assert!(view["notice"]
        .as_str()
        .unwrap()
        .contains("could not be read"));
    assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
    work.start("PRJ-1", "/p", None, "2026-11-11T09:00:00Z")
        .unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("atlassian-work.json.bad")).unwrap(),
        b"{ not json"
    );
    assert_eq!(work.view()["notice"], Value::Null);
    assert!(work.of("PRJ-1").unwrap().get("branch").is_none());
}

fn sample_diff() -> Value {
    json!({"diffs":[
        {
            "source":{"toString":"src/a.rs"},
            "destination":{"toString":"src/a.rs"},
            "hunks":[{"sourceLine":1,"sourceSpan":3,"destinationLine":1,"destinationSpan":3,"segments":[
                {"type":"CONTEXT","lines":[{"source":1,"destination":1,"line":"fn main() {"}]},
                {"type":"REMOVED","lines":[{"source":2,"destination":2,"line":"    old();"}]},
                {"type":"ADDED","lines":[{"source":3,"destination":2,"line":"    new();"}]},
                {"type":"CONTEXT","lines":[{"source":3,"destination":3,"line":"}"}]},
            ]}],
        },
        {"source":{"toString":"gone.txt"},"destination":null,"hunks":[{"sourceLine":1,"sourceSpan":1,"destinationLine":0,"destinationSpan":0,"segments":[
            {"type":"REMOVED","lines":[{"source":1,"destination":0,"line":"bye"}]},
        ]}]},
    ]})
}

#[test]
fn a_diff_is_shown_to_the_reviewer_with_the_numbers_comments_anchor_at() {
    assert_eq!(
        super::bitbucket::diff_text(&sample_diff()),
        "=== src/a.rs\n@@ -1,3 +1,3 @@\n      1 | fn main() {\n-     2 |     old();\n+     2 |     new();\n      3 | }\n=== gone.txt\n@@ -1,1 +0,0 @@\n-     1 | bye\n"
    );
}

#[test]
fn a_reviewers_reply_becomes_drafts_whose_anchors_the_diff_has() {
    let reply = "Here is my review:\n```json\n{\"summary\":\" Looks fine. \",\"comments\":[\
        {\"path\":\"src/a.rs\",\"line\":2,\"lineType\":\"ADDED\",\"severity\":\"bug\",\"text\":\"new() can fail\"},\
        {\"path\":\"src/a.rs\",\"line\":2,\"lineType\":\"REMOVED\",\"text\":\"why removed?\"},\
        {\"path\":\"src/a.rs\",\"line\":3,\"lineType\":\"ADDED\",\"text\":\"wrong type, right line\"},\
        {\"path\":\"src/a.rs\",\"line\":40,\"text\":\"not in the diff\"},\
        {\"path\":\"other.rs\",\"line\":1,\"text\":\"not a file of the diff\"},\
        {\"text\":\"  \"},\
        {\"text\":\"overall\"}]}\n```";
    let drafts = super::bitbucket::review_drafts(reply, &sample_diff()).unwrap();
    assert_eq!(drafts["summary"], "Looks fine.");
    assert_eq!(
        drafts["drafts"],
        json!([
            {"text":"new() can fail","severity":"bug","anchor":{"path":"src/a.rs","line":2,"lineType":"ADDED","fileType":"TO"}},
            {"text":"why removed?","anchor":{"path":"src/a.rs","line":2,"lineType":"REMOVED","fileType":"FROM"}},
            {"text":"wrong type, right line","anchor":{"path":"src/a.rs","line":3,"lineType":"CONTEXT","fileType":"TO"}},
            {"text":"src/a.rs:40: not in the diff","anchor":{"path":"src/a.rs"},"place":{"path":"src/a.rs","line":40}},
            {"text":"other.rs:1: not a file of the diff","place":{"path":"other.rs","line":1}},
            {"text":"overall"},
        ])
    );
    assert!(super::bitbucket::review_drafts("no json here", &sample_diff()).is_err());
    assert!(super::bitbucket::review_drafts("{ broken", &sample_diff()).is_err());
    // A draft's anchor is one the comment request accepts as it is.
    let anchor = super::bitbucket::Anchor::parse(&drafts["drafts"][1]["anchor"]).unwrap();
    assert_eq!(anchor.file_type.as_deref(), Some("FROM"));
}

#[test]
fn a_comment_whose_line_type_is_wrong_or_missing_goes_to_the_line_the_change_has() {
    // Line 2 is both the line the change removes (old 2) and the one it adds (new 2). A reviewer
    // who names the wrong type, or none, means the code as it is now: never the removed line.
    let reply = "{\"summary\":\"S\",\"comments\":[\
        {\"path\":\"src/a.rs\",\"line\":2,\"lineType\":\"CONTEXT\",\"text\":\"wrong type\"},\
        {\"path\":\"src/a.rs\",\"line\":2,\"text\":\"no type\"},\
        {\"path\":\"src/a.rs\",\"line\":2,\"lineType\":\"REMOVED\",\"text\":\"the removed one\"},\
        {\"path\":\"gone.txt\",\"line\":1,\"lineType\":\"ADDED\",\"text\":\"only removed lines\"}]}";
    let drafts = super::bitbucket::review_drafts(reply, &sample_diff()).unwrap();
    let anchors: Vec<Value> = drafts["drafts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|draft| json!([draft["anchor"]["lineType"], draft["anchor"]["fileType"]]))
        .collect();
    assert_eq!(
        anchors,
        [
            json!(["ADDED", "TO"]),
            json!(["ADDED", "TO"]),
            json!(["REMOVED", "FROM"]),
            json!(["REMOVED", "FROM"]),
        ],
        "{drafts}"
    );
}

#[test]
fn a_draft_written_at_an_earlier_commit_goes_to_the_line_it_was_written_for() {
    use super::bitbucket::{landing, note_code, Anchor, Landing};
    let reply = json!({"summary": "S", "comments": [
        {"path": "src/a.rs", "line": 2, "lineType": "ADDED", "text": "can fail"},
        {"path": "src/a.rs", "line": 2, "lineType": "REMOVED", "text": "why removed?"},
        {"path": "src/a.rs", "line": 3, "text": "a brace"},
        {"path": "src/a.rs", "text": "the file"},
        {"text": "overall"},
    ]});
    let written: Value = serde_json::from_str(
        &sample_diff()
            .to_string()
            .replace("new()", "save_all()")
            .replace("old()", "save_one()"),
    )
    .unwrap();
    let mut review = super::bitbucket::review_drafts(&reply.to_string(), &written).unwrap();
    let drafts = review["drafts"].as_array_mut().unwrap();
    note_code(drafts, &written);
    // Each draft on a line keeps what the line says: the added one and the removed one have the
    // same number and are not mixed up.
    assert_eq!(drafts[0]["code"], "save_all();");
    assert_eq!(drafts[1]["code"], "save_one();");
    assert_eq!(drafts[2]["code"], "}");
    assert!(drafts[3].get("code").is_none() && drafts[4].get("code").is_none());

    let anchor = |draft: &Value| Anchor::parse(&draft["anchor"]).unwrap();
    let line =
        |number: u64, line: &str| json!({"source": number, "destination": number, "line": line});
    let diff_of = |path: &str, lines: Vec<Value>| {
        json!({"diffs": [{
            "source": {"toString": path}, "destination": {"toString": path},
            "hunks": [{"segments": [{"type": "ADDED", "lines": lines}]}],
        }]})
    };
    let at = |landed: &Landing| match landed {
        Landing::Line(anchor) => (anchor.line, anchor.line_type.clone()),
        other => panic!("{other:?}"),
    };
    // The same diff: the same line.
    let wanted = anchor(&drafts[0]);
    let code = drafts[0]["code"].as_str();
    assert_eq!(
        landing(&written, &wanted, code),
        Landing::Line(wanted.clone())
    );
    // Ten lines came before it, and its indentation changed: it is followed to its new number.
    let moved = diff_of(
        "src/a.rs",
        vec![line(2, "use x;"), line(12, "        save_all();")],
    );
    assert_eq!(
        at(&landing(&moved, &wanted, code)),
        (Some(12), Some("ADDED".into()))
    );
    // The line itself changed, or two lines say the same: only the file is known, whatever stands
    // at the old number now.
    let file = Landing::File(Anchor {
        path: "src/a.rs".into(),
        line: None,
        line_type: None,
        file_type: None,
    });
    assert_eq!(
        landing(
            &diff_of("src/a.rs", vec![line(2, "try_save_all()?;")]),
            &wanted,
            code
        ),
        file
    );
    let twice = diff_of(
        "src/a.rs",
        vec![line(5, "save_all();"), line(9, "save_all();")],
    );
    assert_eq!(landing(&twice, &wanted, code), file);
    // Not even the one at the old number: seven lines added above both would put the first there.
    let one_there = diff_of(
        "src/a.rs",
        vec![line(2, "save_all();"), line(9, "save_all();")],
    );
    assert_eq!(landing(&one_there, &wanted, code), file);
    // A brace says too little, and a draft of an older release kept no words at all.
    assert_eq!(landing(&written, &anchor(&drafts[2]), Some("}")), file);
    assert_eq!(landing(&written, &wanted, None), file);
    // A removed line is looked for among the removed ones only.
    let restored = diff_of("src/a.rs", vec![line(2, "save_one();")]);
    assert_eq!(
        landing(&restored, &anchor(&drafts[1]), Some("save_one();")),
        file
    );
    // The file left the diff; a comment on a file needs only the file.
    assert_eq!(
        landing(&diff_of("src/b.rs", vec![]), &wanted, code),
        Landing::Gone
    );
    assert_eq!(
        at(&landing(&moved, &anchor(&drafts[3]), None)),
        (None, None)
    );
}

#[test]
fn a_finding_a_fix_brings_about_in_an_unchanged_file_stays_when_the_reviewer_names_the_fix() {
    // The fix is in `src/a.rs`; its callers are in files it did not touch, one of them not even in
    // the pull request. The cause may be written as loosely as a path.
    let reply = json!({"summary": "S", "comments": [
        {"path": "src/caller.rs", "line": 9, "severity": "risk", "text": "new() may now fail", "cause": "`./src/a.rs:2`"},
        {"path": "gone.txt", "line": 1, "severity": "nit", "text": "said nowhere", "cause": "src/caller.rs"},
        {"path": "src/caller.rs", "line": 30, "severity": "risk", "text": "was there before", "cause": " "},
    ]});
    let review = super::bitbucket::review_drafts(&reply.to_string(), &sample_diff()).unwrap();
    let mut drafts = review["drafts"].as_array().unwrap().clone();
    assert_eq!(drafts[0]["cause"], "src/a.rs");
    assert_eq!(drafts[1]["cause"], "src/caller.rs");
    assert!(drafts[2].get("cause").is_none(), "{drafts:?}");
    let left = super::reviews::hold_back(&mut drafts, &[], &["src/a.rs".to_owned()]);
    assert_eq!(left, 2);
    assert_eq!(
        drafts,
        [json!({
            "text": "src/caller.rs:9: new() may now fail",
            "severity": "risk",
            "cause": "src/a.rs",
            "place": {"path": "src/caller.rs", "line": 9},
        })]
    );
}

#[test]
fn a_diff_bitbucket_cut_short_says_so_to_the_reviewer() {
    let mut diff = sample_diff();
    assert!(!super::bitbucket::review_diff(&diff)
        .files
        .contains("cut this diff short"));
    diff["truncated"] = json!(true);
    let read = super::bitbucket::review_diff(&diff);
    assert!(
        read.files
            .contains("Bitbucket cut this diff short: more files changed than are listed here"),
        "{}",
        read.files
    );
}

#[test]
fn the_files_a_cut_diff_leaves_out_are_named_and_known_to_be_unread() {
    use super::bitbucket::{cut_files, files_beyond, name_missing, named_paths, review_diff};
    let mut diff = sample_diff();
    let first = named_paths(&diff).unwrap()[0].clone();
    diff["truncated"] = json!(true);
    assert_eq!(named_paths(&diff), None);
    assert!(cut_files(&diff).is_empty());
    let sent = diff["diffs"].as_array().unwrap().len();
    let paths = [&first, "src/far.rs", "package-lock.json"].map(str::to_owned);
    name_missing(&mut diff, &paths);
    // Named once, and the diff is whole again as a list of files.
    assert_eq!(diff["truncated"], false);
    let named = named_paths(&diff).unwrap();
    assert_eq!(diff["diffs"].as_array().unwrap().len(), sent + 2);
    assert_eq!(named[named.len() - 2..], paths[1..]);
    // Of a lock file no reviewer reads the lines, so it is never unread.
    assert_eq!(cut_files(&diff), ["src/far.rs"]);
    let read = review_diff(&diff);
    // Neither its kind of change nor its number of lines is known, and none is made up.
    assert!(
        read.files
            .contains("\nsrc/far.rs  (the server did not send its diff)\n"),
        "{}",
        read.files
    );
    assert!(!read.files.contains("cut this diff short"));

    // A file whose diff, a hunk of it or a segment was cut.
    for cut in [
        json!({"truncated": true}),
        json!({"hunks": [{"truncated": true}]}),
        json!({"hunks": [{"segments": [{"truncated": true}]}]}),
        json!({"hunks": [{"segments": [
            {"type": "ADDED", "lines": [{"destination": 1, "line": "x", "truncated": true}]}]}]}),
    ] {
        let mut entry = json!({"destination": {"toString": "src/long.rs"}});
        for (field, value) in cut.as_object().unwrap() {
            entry[field] = value.clone();
        }
        let diff = json!({"diffs": [entry]});
        assert_eq!(cut_files(&diff), ["src/long.rs"], "{cut}");
        assert!(review_diff(&diff)
            .files
            .contains("the server cut the rest of its diff"));
    }

    // What the request has no room for: the file its limit falls into and every one after it.
    let text = "=== a.rs\n+ one\n=== Cargo.lock\n(lock file)\n=== b.rs\n+ two\n+ three\n";
    assert!(files_beyond(text, text.len()).is_empty());
    assert_eq!(files_beyond(text, text.len() - 10), ["b.rs"]);
    assert_eq!(files_beyond(text, 12), ["a.rs", "b.rs"]);
    // One with no line of a diff (a picture, a rename) leaves nothing unread there.
    let text = "=== a.rs\n+ one\n=== logo.png\n(binary file)\n";
    assert!(files_beyond(text, 18).is_empty());
    let mut diff = json!({"diffs": [], "truncated": true});
    name_missing(
        &mut diff,
        &["assets/Logo.PNG", "src/png"].map(str::to_owned),
    );
    assert_eq!(cut_files(&diff), ["src/png"]);
}

/// A commit may have more builds than one answer holds, and the failed one may be the last.
#[tokio::test]
async fn the_builds_of_a_commit_are_read_to_the_last_page() {
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let first = format!("/rest/build-status/1.0/commits/{commit}?limit=50");
    let page = |state: &str, next: Option<u64>| {
        json!({"size": 1, "values": [{"state": state, "key": state}],
            "isLastPage": next.is_none(), "nextPageStart": next})
        .to_string()
    };
    let server = |base: String| Server {
        product: Product::Bitbucket,
        base,
        token: Some("t".into()),
    };
    let json = "application/json";
    let (answers, _) = canned(vec![
        (&first, 200, json, "", page("SUCCESSFUL", Some(1))),
        (
            &format!("{first}&start=1"),
            200,
            json,
            "",
            page("INPROGRESS", Some(2)),
        ),
        (
            &format!("{first}&start=2"),
            200,
            json,
            "",
            page("FAILED", None),
        ),
    ]);
    let builds = super::bitbucket::builds(&server(serve(answers).await), commit)
        .await
        .unwrap();
    let states: Vec<&str> = builds["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|build| build["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["SUCCESSFUL", "INPROGRESS", "FAILED"]);
    assert_eq!(builds["isLastPage"], true);
    assert_eq!(builds["size"], 3);

    // A server that always has one more is not asked for ever, and says that there are more.
    let endless: Vec<(String, String)> = (0..20)
        .map(|n| {
            let path = if n == 0 {
                first.clone()
            } else {
                format!("{first}&start={n}")
            };
            (path, page("SUCCESSFUL", Some(n + 1)))
        })
        .collect();
    let (answers, seen) = canned(
        endless
            .iter()
            .map(|(path, body)| (path.as_str(), 200, json, "", body.clone()))
            .collect(),
    );
    let builds = super::bitbucket::builds(&server(serve(answers).await), commit)
        .await
        .unwrap();
    assert_eq!(builds["isLastPage"], false);
    assert_eq!(seen.lock().unwrap().len(), 10);
}

#[test]
fn the_paths_that_changed_since_a_commit_are_known_only_from_a_whole_answer() {
    let page = json!({"isLastPage": true, "values": [
        {"path": {"toString": "src/a.rs"}},
        {"path": {"toString": "src/new.rs"}, "srcPath": {"toString": "src/old.rs"}},
        {"path": {"toString": "src/a.rs"}},
    ]});
    assert_eq!(
        super::bitbucket::changed_paths(&page).unwrap(),
        ["src/a.rs", "src/new.rs", "src/old.rs"]
    );
    // Nothing changed is an answer; more pages, or no list at all, is not: a list with files
    // missing would read as "these did not change".
    assert_eq!(
        super::bitbucket::changed_paths(&json!({"values": []})).unwrap(),
        Vec::<String>::new()
    );
    let mut more = page.clone();
    more["isLastPage"] = json!(false);
    assert!(super::bitbucket::changed_paths(&more).is_none());
    assert!(super::bitbucket::changed_paths(&json!({"errors": []})).is_none());
    // A file that got another name is the same file; a copy leaves the first where it is.
    let mut copied = page.clone();
    copied["values"][0] = json!({"type": "COPY",
        "path": {"toString": "src/copy.rs"}, "srcPath": {"toString": "src/a.rs"}});
    for page in [page, copied] {
        assert_eq!(
            super::bitbucket::renamed_paths(&page),
            [("src/old.rs".to_owned(), "src/new.rs".to_owned())]
        );
    }
}

#[test]
fn a_path_the_reviewer_wrote_loosely_still_finds_its_file_of_the_diff() {
    let mut diff = sample_diff();
    let entries = diff["diffs"].as_array_mut().unwrap();
    entries.push(json!({"source":{"toString":"old/name.rs"},"destination":{"toString":"lib/new_name.rs"},"hunks":[]}));
    entries.push(
        json!({"source":{"toString":"x/mod.rs"},"destination":{"toString":"x/mod.rs"},"hunks":[]}),
    );
    entries.push(
        json!({"source":{"toString":"y/mod.rs"},"destination":{"toString":"y/mod.rs"},"hunks":[]}),
    );
    // The added line 2: the diff also has a removed line 2.
    let anchored = |path: &str, line: Value| -> Value {
        let comment = json!({"path": path, "line": line, "lineType": "ADDED", "text": "t"});
        let reply = json!({"summary": "S", "comments": [comment]});
        super::bitbucket::review_drafts(&reply.to_string(), &diff).unwrap()["drafts"][0].clone()
    };
    let on_line_2 = json!({"text":"t","anchor":{"path":"src/a.rs","line":2,"lineType":"ADDED","fileType":"TO"}});
    // Quotes, `\`, `./`, a `git diff`'s `b/`, another letter case, the end of the path, the line
    // written after the path or as a string, the folder of the review's checkout before it.
    for (path, line) in [
        ("`src/a.rs`", json!(2)),
        ("src\\a.rs", json!(2)),
        ("./src/a.rs", json!(2)),
        ("/src/a.rs", json!(2)),
        ("b/src/a.rs", json!(2)),
        ("SRC/A.rs", json!(2)),
        ("a.rs", json!(2)),
        ("src/a.rs:2", Value::Null),
        ("src/a.rs:2:7", Value::Null),
        ("src/a.rs#L2-L3", Value::Null),
        ("src/a.rs", json!("2")),
        (
            "C:\\Users\\me\\AppData\\Local\\Temp\\ai-bridge-review-1234\\src\\a.rs",
            json!(2),
        ),
        ("/tmp/ai-bridge-review-1234/src/a.rs:2", Value::Null),
    ] {
        assert_eq!(anchored(path, line), on_line_2, "{path}");
    }
    // The path before a rename names the file after it.
    assert_eq!(
        anchored("old/name.rs", Value::Null),
        json!({"text":"t","anchor":{"path":"lib/new_name.rs"}})
    );
    // A name two files of the diff end with is neither of them; folders the diff's path does not
    // have make another file, one the change may not have touched.
    assert_eq!(
        anchored("mod.rs", Value::Null),
        json!({"text":"mod.rs: t","place":{"path":"mod.rs"}})
    );
    assert_eq!(
        anchored("lib/src/a.rs", json!(2)),
        json!({"text":"lib/src/a.rs:2: t","place":{"path":"lib/src/a.rs","line":2}})
    );
    assert_eq!(
        anchored("src\\other.rs:9", Value::Null),
        json!({"text":"src/other.rs:9: t","place":{"path":"src/other.rs","line":9}})
    );
}

#[test]
fn a_finding_kept_in_the_same_words_does_not_say_its_place_twice() {
    // A re-review keeps an earlier finding on a file outside the diff: its place is said once.
    for text in ["t", "src/other.rs:9: t"] {
        let reply =
            json!({"summary":"S","comments":[{"text":text,"path":"src/other.rs","line":9}]})
                .to_string();
        let drafts = super::bitbucket::review_drafts(&reply, &sample_diff()).unwrap();
        assert_eq!(drafts["drafts"][0]["text"], "src/other.rs:9: t", "{text}");
    }
}

#[test]
fn the_review_is_found_in_a_reply_whose_words_have_braces_of_their_own() {
    use super::bitbucket::review_json;
    // Words with code in them before the answer: the first `{` is not the answer's.
    let reply = "I read `fn main() {` and the test.\n```json\n{\"summary\":\"S\",\"score\":70,\"comments\":[{\"text\":\"a {b}\"}]}\n```\nDone }";
    let found = review_json(reply).unwrap();
    assert_eq!(found["summary"], "S");
    assert_eq!(found["comments"][0]["text"], "a {b}");
    // Of several objects, the last one that is a review: a draft first, the answer after it.
    let twice = "{\"summary\":\"draft\",\"comments\":[]} then, checked: {\"summary\":\"final\",\"comments\":[]}";
    assert_eq!(review_json(twice).unwrap()["summary"], "final");
    // An object that is not a review is not one.
    assert_eq!(review_json("{\"files\": 3}"), None);
    assert_eq!(review_json("no braces"), None);
    let drafts = super::bitbucket::review_drafts(reply, &sample_diff()).unwrap();
    // The number a reviewer wrote is not carried: the app works it out from the drafts.
    assert!(drafts.get("score").is_none(), "{drafts}");
    // A summary alone, or a number alone, is no review: it would read as one that found nothing.
    assert_eq!(
        review_json("{\"summary\": \"I could not read it all.\"}"),
        None
    );
    assert_eq!(review_json("{\"score\": 40}"), None);
    assert_eq!(
        super::bitbucket::review_drafts("{\"files\": 3}", &sample_diff()).unwrap_err(),
        "The reviewer's answer is not valid JSON."
    );
}

#[test]
fn a_reviewer_reads_every_changed_file_and_the_lines_of_lock_files_are_left_out() {
    use super::bitbucket::{left_out, review_diff};
    let mut diff = sample_diff();
    let lines = |kind: &str, count: u64| json!({"type": kind, "lines": (1..=count).map(|n| json!({"source": n, "destination": n, "line": "x"})).collect::<Vec<_>>()});
    let more = [
        json!({"source": null, "destination": {"toString": "web/pnpm-lock.yaml"},
               "hunks": [{"segments": [lines("ADDED", 4)]}]}),
        json!({"source": {"toString": "old/b.rs"}, "destination": {"toString": "src/b.rs"},
               "hunks": [], "truncated": true}),
        json!({"source": {"toString": "logo.png"}, "destination": {"toString": "logo.png"},
               "binary": true}),
        json!({"source": {"toString": "dist/app.min.js"}, "destination": {"toString": "dist/app.min.js"},
               "hunks": [{"segments": [lines("REMOVED", 2), lines("ADDED", 3)]}]}),
    ];
    diff["diffs"].as_array_mut().unwrap().extend(more);
    let read = review_diff(&diff);
    assert_eq!(
        read.files,
        "src/a.rs  +1 -1\n\
         gone.txt  +0 -1  (deleted)\n\
         web/pnpm-lock.yaml  +4 -0  (new file; lock file: its lines are left out of the diff)\n\
         src/b.rs  +0 -0  (renamed from old/b.rs; the server cut the rest of its diff)\n\
         logo.png  +0 -0  (binary)\n\
         dist/app.min.js  +3 -2  (generated file: its lines are left out of the diff)\n"
    );
    // The code's lines are as the reviewer always read them; the lock file's are said, not shown.
    assert!(read
        .text
        .starts_with(&super::bitbucket::diff_text(&sample_diff())));
    assert!(read.text.contains("=== web/pnpm-lock.yaml\n(lock file: 4 added and 0 removed lines left out; read the file in the checkout if they matter)\n"));
    assert!(read
        .text
        .contains("=== dist/app.min.js\n(generated file: 3 added and 2 removed lines left out;"));
    assert!(read.text.contains("=== logo.png\n(binary file)\n"));
    assert_eq!(left_out("Cargo.lock"), Some("lock file"));
    assert_eq!(left_out("a/b/STYLE.MIN.CSS"), Some("generated file"));
    assert_eq!(left_out("src/lock.rs"), None);
    assert_eq!(left_out("Cargo.lock.md"), None);
}

fn names(definitions: &[Value]) -> Vec<String> {
    definitions
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_agent_gets_the_tools_of_the_products_that_are_connected() {
    use super::agent_tools::{definitions, is_tool};
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    assert!(definitions(&atlassian).is_empty());
    atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    // An address with no token offers nothing: the tool could only fail.
    assert!(definitions(&atlassian).is_empty());
    atlassian
        .set_token(Product::Jira, Some("secret-token-xyz"))
        .unwrap();
    let jira = definitions(&atlassian);
    let jira_names = names(&jira);
    assert_eq!(
        jira_names[..4],
        [
            "jira_search",
            "jira_issue",
            "jira_worklogs",
            "jira_propose_worklog"
        ]
    );
    // Reading, and creating, changing and deleting issues, comments, transitions and worklogs.
    for name in [
        "jira_projects",
        "jira_create_fields",
        "jira_transitions",
        "jira_issue_worklogs",
        "jira_create_issue",
        "jira_update_issue",
        "jira_delete_issue",
        "jira_add_comment",
        "jira_update_comment",
        "jira_delete_comment",
        "jira_transition_issue",
        "jira_add_worklog",
        "jira_delete_worklog",
        "jira_link_types",
        "jira_link_issues",
        "jira_delete_issue_link",
    ] {
        assert!(jira_names.iter().any(|n| n == name), "{name}");
    }
    assert!(jira_names.iter().all(|name| name.starts_with("jira_")));
    assert!(!json!(jira).to_string().contains("secret-token-xyz"));
    atlassian
        .update(Product::Bitbucket, Some("https://bitbucket.example.com"))
        .unwrap();
    atlassian.set_token(Product::Bitbucket, Some("t")).unwrap();
    let both = names(&definitions(&atlassian));
    assert_eq!(both.len(), 34);
    assert!(both.iter().all(|name| is_tool(name)));
    // Every name is offered once, and every change asks first.
    let mut unique = both.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), both.len());
    assert_eq!(
        both.iter()
            .filter(|name| super::agent_tools::is_change(name))
            .count(),
        19
    );
    assert!(!is_tool("read_file"));
    assert!(super::agent_tools::test_date("2026-11-30"));
    for bad in ["2026-13-01", "2026-1-1", "20261101", "2026-11-00", "x"] {
        assert!(!super::agent_tools::test_date(bad), "{bad}");
    }
    assert_eq!(
        super::agent_tools::test_time_spent(" 1h  30m ").as_deref(),
        Some("1h 30m")
    );
    for bad in ["", "2", "h", "0h", "2 hours", "1h; rm", "1h 2m 3d 4w 5h"] {
        assert_eq!(super::agent_tools::test_time_spent(bad), None, "{bad}");
    }
}

#[tokio::test]
async fn the_users_worklogs_are_summed_by_day_and_a_proposal_only_waits() {
    use super::agent_tools::run;
    use super::work::Work;
    let search = json!({"total":2,"issues":[{"key":"PRJ-1","fields":{"summary":"One"}},{"key":"PRJ-2","fields":{"summary":"Two"}}]});
    let logs_one = json!({"worklogs":[
        {"author":{"name":"jdoe"},"started":"2026-11-03T09:00:00.000+0300","timeSpentSeconds":7200,"timeSpent":"2h","comment":"a"},
        {"author":{"name":"other"},"started":"2026-11-03T09:00:00.000+0300","timeSpentSeconds":3600},
        {"author":{"name":"jdoe"},"started":"2026-10-31T09:00:00.000+0300","timeSpentSeconds":3600},
    ]});
    let logs_two = json!({"worklogs":[
        {"author":{"name":"jdoe"},"started":"2026-11-03T14:00:00.000+0300","timeSpentSeconds":1800},
        {"author":{"name":"jdoe"},"started":"2026-11-04T10:00:00.000+0300","timeSpentSeconds":3600},
    ]});
    let (canned, _, requests) = canned_with_requests(vec![
        ("/rest/api/2/myself", 200, "application/json", "", json!({"name":"jdoe","displayName":"Jane Doe"}).to_string()),
        (
            "/rest/api/2/search?jql=worklogAuthor+%3D+currentUser%28%29+AND+worklogDate+%3E%3D+%222026-11-01%22+AND+worklogDate+%3C%3D+%222026-11-30%22&fields=summary&maxResults=50",
            200,
            "application/json",
            "",
            search.to_string(),
        ),
        ("/rest/api/2/issue/PRJ-1/worklog", 200, "application/json", "", logs_one.to_string()),
        ("/rest/api/2/issue/PRJ-2/worklog", 200, "application/json", "", logs_two.to_string()),
        ("POST /rest/api/2/issue/PRJ-1/worklog", 201, "application/json", "", json!({"id":"10"}).to_string()),
    ]);
    let base = serve(canned).await;
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian.update(Product::Jira, Some(&base)).unwrap();
    atlassian.set_token(Product::Jira, Some("t")).unwrap();
    let work = Work::at(&dir.path().join("atlassian-work.json"));

    let answer = run(
        &atlassian,
        &work,
        "jira_worklogs",
        &json!({"from":"2026-11-01","to":"2026-11-30"}),
        "s1",
    )
    .await
    .unwrap();
    assert_eq!(answer["days"], json!({"2026-11-03":9000,"2026-11-04":3600}));
    assert_eq!(answer["entries"].as_array().unwrap().len(), 3);
    assert_eq!(answer["user"], "Jane Doe");

    // A proposal writes nothing to Jira: it waits in the app.
    let before = requests.lock().unwrap().len();
    let proposed = run(
        &atlassian,
        &work,
        "jira_propose_worklog",
        &json!({"key":"PRJ-1","timeSpent":"2h","date":"2026-11-05","comment":" Review "}),
        "s1",
    )
    .await
    .unwrap();
    assert_eq!(proposed["status"], "proposed");
    assert_eq!(requests.lock().unwrap().len(), before);
    let drafts = work.worklog_drafts();
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0]["key"], "PRJ-1");
    assert_eq!(drafts[0]["comment"], "Review");
    assert_eq!(drafts[0]["sessionId"], "s1");

    for (name, args) in [
        (
            "jira_worklogs",
            json!({"from":"2026-11-30","to":"2026-11-01"}),
        ),
        (
            "jira_propose_worklog",
            json!({"key":"PRJ-1","timeSpent":"lots","date":"2026-11-05"}),
        ),
        (
            "jira_propose_worklog",
            json!({"key":"../x","timeSpent":"1h","date":"2026-11-05"}),
        ),
        ("jira_issue", json!({"key":"PRJ-1","expand":"all"})),
        ("bitbucket_pull_requests", json!({"role":"AUTHOR"})),
        ("run_command", json!({})),
    ] {
        assert!(
            run(&atlassian, &work, name, &args, "s1").await.is_err(),
            "{name} {args}"
        );
    }

    // The user's yes is what writes: the worklog goes to Jira as it was proposed.
    let server = atlassian.server(Product::Jira).unwrap();
    super::jira::add_worklog(&server, "PRJ-1", "2h", "2026-11-05", "Review")
        .await
        .unwrap();
    let requests = requests.lock().unwrap().clone();
    let post = requests.iter().find(|request| request.0 == "POST").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&post.3).unwrap(),
        json!({"timeSpent":"2h","started":"2026-11-05T12:00:00.000+0000","comment":"Review"})
    );
    let id = drafts[0]["id"].as_str().unwrap();
    work.remove_worklog_draft(id).unwrap();
    assert!(work.worklog_drafts().is_empty());
    assert!(work.worklog_draft(id).is_none());
}

#[test]
fn only_mine_puts_the_assignee_in_front_and_keeps_the_order_at_the_end() {
    use super::jira::{only_mine, MINE};
    assert_eq!(only_mine(None), MINE);
    assert_eq!(only_mine(Some("  ")), MINE);
    assert_eq!(
        only_mine(Some("labels = x OR type = Bug")),
        "assignee = currentUser() AND (labels = x OR type = Bug)"
    );
    assert_eq!(
        only_mine(Some("project = X order  by rank DESC")),
        "assignee = currentUser() AND (project = X) order  by rank DESC"
    );
    assert_eq!(
        only_mine(Some("ORDER BY updated")),
        "assignee = currentUser() ORDER BY updated"
    );
    // A quoted text, or a word that only starts with "order", is not the order.
    assert_eq!(
        only_mine(Some(r#"summary ~ "order by \"x\"" AND reorder = 1"#)),
        r#"assignee = currentUser() AND (summary ~ "order by \"x\"" AND reorder = 1)"#
    );
    assert_eq!(
        only_mine(Some("summary ~ 'sıra order bylaw'")),
        "assignee = currentUser() AND (summary ~ 'sıra order bylaw')"
    );
}

#[test]
fn only_mine_is_saved_beside_the_board_and_stays_when_the_board_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian
        .update(Product::Jira, Some("https://jira.example.com"))
        .unwrap();
    let file = || -> Value {
        serde_json::from_slice(&std::fs::read(dir.path().join(FILE_NAME)).unwrap()).unwrap()
    };
    assert_eq!(atlassian.view()["jira"]["onlyMine"], false);
    let view = atlassian
        .update_board(&json!({"boardId":7,"issueSource":"board","onlyMine":true}))
        .unwrap();
    assert_eq!(view["jira"]["onlyMine"], true);
    assert_eq!(file()["jira"]["onlyMine"], true);
    let view = atlassian.update_board(&json!({"boardId":8})).unwrap();
    assert_eq!(view["jira"]["onlyMine"], true, "another board keeps it");
    assert!(atlassian.board().unwrap().only_mine);
    for refused in [
        json!({"onlyMine":"yes"}),
        json!({"onlyMine":null}),
        json!({"onlyMine":1}),
    ] {
        assert!(atlassian.update_board(&refused).is_err(), "{refused}");
    }
    // Off is the absent value.
    let view = atlassian.update_board(&json!({"onlyMine":false})).unwrap();
    assert_eq!(view["jira"]["onlyMine"], false);
    assert!(file()["jira"].get("onlyMine").is_none(), "{}", file());
}

#[tokio::test]
async fn only_mine_narrows_the_sprint_and_the_board_and_never_the_search() {
    let sprints = json!({"values":[{"id":31,"state":"active","name":"Sprint 12"}]});
    let mine = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"A-1"}]});
    let found = json!({"startAt":0,"maxResults":50,"total":1,"issues":[{"key":"A-9"}]});
    let narrowed = |jql: &str| client::query_value(jql);
    let sprint_path = format!(
        "/rest/agile/1.0/board/7/sprint/31/issue?startAt=0&maxResults=50&jql={}",
        narrowed("assignee = currentUser() AND (labels = x)")
    );
    let board_path = format!(
        "/rest/agile/1.0/board/8/issue?startAt=0&maxResults=50&jql={}",
        narrowed("assignee = currentUser()")
    );
    let search_path = format!(
        "/rest/api/2/search?jql={}&startAt=0&maxResults=50",
        narrowed("project = X")
    );
    let (canned, _, requests) = canned_with_requests(vec![
        ok("/rest/agile/1.0/board/7/sprint?state=active", &sprints),
        ok(&sprint_path, &mine),
        (
            "/rest/agile/1.0/board/8/sprint?state=active",
            400,
            "application/json",
            "",
            json!({"errorMessages":["The board does not support sprints"]}).to_string(),
        ),
        ok(&board_path, &mine),
        ok(&search_path, &found),
    ]);
    let server = jira_at(serve(canned).await);
    let view = |board_id, jql: Option<&str>, source| BoardView {
        jql: jql.map(str::to_owned),
        board_id: Some(board_id),
        source,
        sprint_id: None,
        only_mine: true,
    };

    let answer = super::jira::issues(&server, &view(7, Some("labels = x"), IssueSource::Board), 0)
        .await
        .unwrap();
    assert_eq!(answer["source"], "sprint");
    assert_eq!(answer["jql"], "assignee = currentUser() AND (labels = x)");
    assert_eq!(answer["onlyMine"], true);
    assert_eq!(answer["search"], mine);

    let answer = super::jira::issues(&server, &view(8, None, IssueSource::Board), 0)
        .await
        .unwrap();
    assert_eq!(answer["source"], "board");
    assert_eq!(answer["jql"], "assignee = currentUser()");
    assert_eq!(answer["onlyMine"], true);

    // The search asks the user's own question as it is.
    let answer = super::jira::issues(
        &server,
        &view(8, Some("project = X"), IssueSource::Query),
        0,
    )
    .await
    .unwrap();
    assert_eq!(answer["source"], "query");
    assert_eq!(answer["jql"], "project = X");
    assert_eq!(answer["onlyMine"], false);
    assert_eq!(answer["search"], found);
    assert_eq!(
        paths(&requests),
        [
            "/rest/agile/1.0/board/7/sprint?state=active",
            sprint_path.as_str(),
            "/rest/agile/1.0/board/8/sprint?state=active",
            board_path.as_str(),
            search_path.as_str(),
        ]
    );
}

#[tokio::test]
async fn a_change_is_checked_and_shown_before_anything_is_sent_and_then_made_as_jira_documents() {
    use super::agent_tools::{asks_every_time, change_preview, run};
    use super::work::Work;
    let (canned, _, requests) = canned_with_requests(vec![
        (
            "POST /rest/api/2/issue",
            201,
            "application/json",
            "",
            json!({"id":"10001","key":"PRJ-7"}).to_string(),
        ),
        (
            "PUT /rest/api/2/issue/PRJ-7",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "DELETE /rest/api/2/issue/PRJ-7?deleteSubtasks=false",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "POST /rest/api/2/issue/PRJ-7/comment",
            201,
            "application/json",
            "",
            json!({"id":"5"}).to_string(),
        ),
        (
            "PUT /rest/api/2/issue/PRJ-7/comment/5",
            200,
            "application/json",
            "",
            json!({"id":"5"}).to_string(),
        ),
        (
            "DELETE /rest/api/2/issue/PRJ-7/comment/5",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "POST /rest/api/2/issue/PRJ-7/transitions",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "DELETE /rest/api/2/issue/PRJ-7/worklog/9",
            204,
            "application/json",
            "",
            String::new(),
        ),
    ]);
    let base = serve(canned).await;
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian.update(Product::Jira, Some(&base)).unwrap();
    atlassian.set_token(Product::Jira, Some("t")).unwrap();
    let work = Work::at(&dir.path().join("atlassian-work.json"));

    let create = json!({"projectKey":"PRJ","issueType":"Bug","summary":" Login fails ","description":"Steps","fields":{"labels":["x"]}});
    let preview = change_preview(&atlassian, "jira_create_issue", &create).unwrap();
    assert_eq!(preview["tool"], "atlassian");
    assert_eq!(preview["product"], "Jira");
    assert_eq!(preview["operation"], "create");
    assert_eq!(preview["target"], "PRJ");
    assert_eq!(preview["server"], "127.0.0.1");
    assert_eq!(preview["everyTime"], false);
    assert_eq!(preview["arguments"], create);
    // A preview asks the server nothing.
    assert!(requests.lock().unwrap().is_empty());

    assert_eq!(
        run(&atlassian, &work, "jira_create_issue", &create, "s1")
            .await
            .unwrap()["key"],
        "PRJ-7"
    );
    let update = json!({"key":"PRJ-7","summary":"New","update":{"labels":[{"add":"y"}]}});
    assert_eq!(
        change_preview(&atlassian, "jira_update_issue", &update).unwrap()["operation"],
        "update"
    );
    assert_eq!(
        run(&atlassian, &work, "jira_update_issue", &update, "s1")
            .await
            .unwrap(),
        json!({"status":"done"})
    );
    for (name, args) in [
        (
            "jira_add_comment",
            json!({"key":"PRJ-7","body":"Looks good"}),
        ),
        (
            "jira_update_comment",
            json!({"key":"PRJ-7","commentId":"5","body":"Better"}),
        ),
        ("jira_delete_comment", json!({"key":"PRJ-7","commentId":5})),
        (
            "jira_transition_issue",
            json!({"key":"PRJ-7","transitionId":"31","fields":{"resolution":{"name":"Done"}},"comment":"Fixed"}),
        ),
        (
            "jira_delete_worklog",
            json!({"key":"PRJ-7","worklogId":"9"}),
        ),
        ("jira_delete_issue", json!({"key":"PRJ-7"})),
    ] {
        change_preview(&atlassian, name, &args).unwrap();
        run(&atlassian, &work, name, &args, "s1").await.unwrap();
    }
    let sent = requests.lock().unwrap().clone();
    let body = |method: &str, path: &str| -> Value {
        let request = sent
            .iter()
            .find(|request| request.0 == method && request.1 == path)
            .unwrap_or_else(|| panic!("{method} {path}"));
        serde_json::from_str(&request.3).unwrap_or(Value::Null)
    };
    assert_eq!(
        body("POST", "/rest/api/2/issue"),
        json!({"fields":{"labels":["x"],"project":{"key":"PRJ"},"issuetype":{"name":"Bug"},"summary":"Login fails","description":"Steps"}})
    );
    assert_eq!(
        body("PUT", "/rest/api/2/issue/PRJ-7"),
        json!({"fields":{"summary":"New"},"update":{"labels":[{"add":"y"}]}})
    );
    assert_eq!(
        body("POST", "/rest/api/2/issue/PRJ-7/transitions"),
        json!({"transition":{"id":"31"},"fields":{"resolution":{"name":"Done"}},"update":{"comment":[{"add":{"body":"Fixed"}}]}})
    );
    assert_eq!(
        body("PUT", "/rest/api/2/issue/PRJ-7/comment/5"),
        json!({"body":"Better"})
    );
    // Every write says it is not a browser form.
    assert!(sent
        .iter()
        .filter(|request| request.0 != "GET")
        .all(|request| request
            .2
            .to_ascii_lowercase()
            .contains("x-atlassian-token: no-check")));

    // A delete is asked every time; a create can be kept for the chat.
    assert!(asks_every_time("jira_delete_issue", &json!({})));
    assert!(asks_every_time("bitbucket_merge_pull_request", &json!({})));
    assert!(!asks_every_time("jira_create_issue", &json!({})));

    // What would go into a path or a body is checked before any card.
    let before = requests.lock().unwrap().len();
    for (name, args) in [
        ("jira_update_issue", json!({"key":"PRJ-7"})),
        ("jira_update_issue", json!({"key":"../PRJ-7","summary":"x"})),
        (
            "jira_delete_comment",
            json!({"key":"PRJ-7","commentId":"5/../../x"}),
        ),
        (
            "jira_create_issue",
            json!({"projectKey":"PRJ/x","issueType":"Bug","summary":"s"}),
        ),
        (
            "jira_create_issue",
            json!({"projectKey":"PRJ","issueType":"Bug","summary":"s","fields":"x"}),
        ),
        (
            "jira_add_worklog",
            json!({"key":"PRJ-7","timeSpent":"lots","date":"2026-11-05"}),
        ),
        (
            "jira_delete_issue",
            json!({"key":"PRJ-7","deleteSubtasks":"yes"}),
        ),
        (
            "jira_add_comment",
            json!({"key":"PRJ-7","body":"x","extra":1}),
        ),
        (
            "bitbucket_merge_pull_request",
            json!({"projectKey":"P","slug":"r","id":1,"version":0}),
        ),
    ] {
        assert!(
            change_preview(&atlassian, name, &args).is_err(),
            "{name} {args}"
        );
        assert!(
            run(&atlassian, &work, name, &args, "s1").await.is_err(),
            "{name} {args}"
        );
    }
    assert_eq!(requests.lock().unwrap().len(), before);
}

#[tokio::test]
async fn a_pull_request_change_names_its_version_and_keeps_what_it_does_not_change() {
    use super::agent_tools::{change_preview, run};
    use super::work::Work;
    let pr = "/rest/api/1.0/projects/PRJ/repos/app/pull-requests/12";
    let current = json!({"id":12,"version":3,"title":"Old","description":"Keep","reviewers":[{"user":{"name":"ali"}}]});
    let (canned, _, requests) = canned_with_requests(vec![
        (pr, 200, "application/json", "", current.to_string()),
        (
            "PUT /rest/api/1.0/projects/PRJ/repos/app/pull-requests/12",
            200,
            "application/json",
            "",
            json!({"id":12,"version":4}).to_string(),
        ),
        (
            "POST /rest/api/1.0/projects/PRJ/repos/app/pull-requests/12/merge?version=4",
            200,
            "application/json",
            "",
            json!({"state":"MERGED"}).to_string(),
        ),
        (
            "POST /rest/api/1.0/projects/PRJ/repos/app/pull-requests/12/decline?version=4",
            200,
            "application/json",
            "",
            json!({"state":"DECLINED"}).to_string(),
        ),
        (
            "PUT /rest/api/1.0/projects/PRJ/repos/app/pull-requests/12/comments/7",
            200,
            "application/json",
            "",
            json!({"id":7,"version":2}).to_string(),
        ),
        (
            "DELETE /rest/api/1.0/projects/PRJ/repos/app/pull-requests/12/comments/7?version=2",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "POST /rest/api/1.0/projects/PRJ/repos/app/pull-requests/12/comments",
            201,
            "application/json",
            "",
            json!({"id":8}).to_string(),
        ),
    ]);
    let base = serve(canned).await;
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian.update(Product::Bitbucket, Some(&base)).unwrap();
    atlassian.set_token(Product::Bitbucket, Some("t")).unwrap();
    let work = Work::at(&dir.path().join("atlassian-work.json"));

    let update = json!({"projectKey":"PRJ","slug":"app","id":12,"version":3,"title":"New"});
    let preview = change_preview(&atlassian, "bitbucket_update_pull_request", &update).unwrap();
    assert_eq!(preview["product"], "Bitbucket");
    assert_eq!(preview["target"], "PRJ/app #12");
    run(
        &atlassian,
        &work,
        "bitbucket_update_pull_request",
        &update,
        "s1",
    )
    .await
    .unwrap();
    let put = requests
        .lock()
        .unwrap()
        .iter()
        .find(|request| request.0 == "PUT")
        .cloned()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&put.3).unwrap(),
        json!({"version":3,"title":"New","description":"Keep","reviewers":[{"user":{"name":"ali"}}]})
    );
    // A version the server has moved past is refused before the write.
    let stale = json!({"projectKey":"PRJ","slug":"app","id":12,"version":2,"title":"New"});
    let error = run(
        &atlassian,
        &work,
        "bitbucket_update_pull_request",
        &stale,
        "s1",
    )
    .await
    .unwrap_err();
    assert!(error.contains("changed since it was read"), "{error}");

    for (name, args, operation) in [
        (
            "bitbucket_merge_pull_request",
            json!({"projectKey":"PRJ","slug":"app","id":12,"version":4}),
            "merge",
        ),
        (
            "bitbucket_decline_pull_request",
            json!({"projectKey":"PRJ","slug":"app","id":12,"version":4}),
            "decline",
        ),
        (
            "bitbucket_update_comment",
            json!({"projectKey":"PRJ","slug":"app","id":12,"commentId":7,"version":1,"text":"Fixed"}),
            "update",
        ),
        (
            "bitbucket_delete_comment",
            json!({"projectKey":"PRJ","slug":"app","id":12,"commentId":7,"version":2}),
            "delete",
        ),
        (
            "bitbucket_add_comment",
            json!({"projectKey":"PRJ","slug":"app","id":12,"text":"Here","path":"src/a.rs","line":4}),
            "create",
        ),
    ] {
        assert_eq!(
            change_preview(&atlassian, name, &args).unwrap()["operation"],
            operation,
            "{name}"
        );
        run(&atlassian, &work, name, &args, "s1").await.unwrap();
    }
    let sent = requests.lock().unwrap().clone();
    let comment = sent
        .iter()
        .find(|request| request.0 == "POST" && request.1.ends_with("/comments"))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&comment.3).unwrap()["anchor"],
        json!({"path":"src/a.rs","diffType":"EFFECTIVE","line":4,"lineType":"ADDED","fileType":"TO"})
    );
    for (name, args) in [
        (
            "bitbucket_add_comment",
            json!({"projectKey":"PRJ","slug":"app","id":12,"text":"x","line":4}),
        ),
        (
            "bitbucket_add_comment",
            json!({"projectKey":"PRJ","slug":"app","id":12,"text":"x","path":"a","parentId":3}),
        ),
        (
            "bitbucket_update_pull_request",
            json!({"projectKey":"PRJ","slug":"app","id":12,"version":3}),
        ),
        (
            "bitbucket_update_pull_request",
            json!({"projectKey":"PRJ","slug":"app","id":12,"title":"x"}),
        ),
        (
            "bitbucket_set_review_status",
            json!({"projectKey":"PRJ","slug":"app","id":12,"status":"LOVE"}),
        ),
        (
            "bitbucket_create_pull_request",
            json!({"projectKey":"PRJ","slug":"app","title":"t","fromBranch":"a","toBranch":"a"}),
        ),
        (
            "bitbucket_delete_comment",
            json!({"projectKey":"../x","slug":"app","id":12,"commentId":7,"version":2}),
        ),
    ] {
        assert!(
            change_preview(&atlassian, name, &args).is_err(),
            "{name} {args}"
        );
    }
}

#[test]
fn a_link_s_words_name_its_type_and_the_side_the_issue_is_on() {
    use super::agent_changes::test_link_side;
    let types = json!({"issueLinkTypes":[
        {"id":"10000","name":"Blocks","inward":"is blocked by","outward":"blocks"},
        {"id":"10100","name":"Hierarchy","inward":"is child of","outward":"is parent of"},
        {"id":"10200","name":"Relates","inward":"relates to","outward":"relates to"},
    ]});
    assert_eq!(test_link_side(&types, "is child of").unwrap(), "inward");
    assert_eq!(test_link_side(&types, " Is Parent Of ").unwrap(), "outward");
    assert_eq!(test_link_side(&types, "Blocks").unwrap(), "outward");
    assert_eq!(test_link_side(&types, "relates to").unwrap(), "either");
    assert_eq!(test_link_side(&types, "Relates").unwrap(), "either");
    let unknown = test_link_side(&types, "duplicates").unwrap_err();
    assert!(
        unknown.contains("Hierarchy (is parent of / is child of)"),
        "{unknown}"
    );
}

#[tokio::test]
async fn a_link_that_replaces_another_is_asked_every_time_and_deletes_the_old_one_once_the_new_one_is_there(
) {
    use super::agent_tools::{asks_every_time, change_preview, run};
    use super::work::Work;
    let types = json!({"issueLinkTypes":[
        {"id":"10100","name":"Hierarchy","inward":"is child of","outward":"is parent of"},
    ]});
    // PRJ-5 is already a child of PRJ-2 (link 200) and still of PRJ-1 (link 100).
    let issue = json!({"key":"PRJ-5","fields":{"issuelinks":[
        {"id":"100","type":{"id":"10100","name":"Hierarchy","inward":"is child of","outward":"is parent of"},"inwardIssue":{"key":"PRJ-1"}},
        {"id":"200","type":{"id":"10100","name":"Hierarchy","inward":"is child of","outward":"is parent of"},"inwardIssue":{"key":"PRJ-2"}},
        {"id":"300","type":{"id":"10100","name":"Hierarchy","inward":"is child of","outward":"is parent of"},"outwardIssue":{"key":"PRJ-9"}},
    ]}});
    let (canned, _, requests) = canned_with_requests(vec![
        (
            "GET /rest/api/2/issueLinkType",
            200,
            "application/json",
            "",
            types.to_string(),
        ),
        (
            "GET /rest/api/2/issue/PRJ-5?fields=issuelinks",
            200,
            "application/json",
            "",
            issue.to_string(),
        ),
        (
            "DELETE /rest/api/2/issueLink/100",
            204,
            "application/json",
            "",
            String::new(),
        ),
        (
            "GET /rest/api/2/issueLink/300",
            200,
            "application/json",
            "",
            json!({"id":"300","inwardIssue":{"key":"PRJ-5"},"outwardIssue":{"key":"PRJ-9"}})
                .to_string(),
        ),
        (
            "GET /rest/api/2/issueLink/400",
            200,
            "application/json",
            "",
            json!({"id":"400","inwardIssue":{"key":"OTH-1"},"outwardIssue":{"key":"OTH-2"}})
                .to_string(),
        ),
        (
            "DELETE /rest/api/2/issueLink/300",
            204,
            "application/json",
            "",
            String::new(),
        ),
    ]);
    let base = serve(canned).await;
    let dir = tempfile::tempdir().unwrap();
    let (atlassian, _) = store_at(dir.path(), CredentialStoreKind::WindowsCredentialManager);
    atlassian.update(Product::Jira, Some(&base)).unwrap();
    atlassian.set_token(Product::Jira, Some("t")).unwrap();
    let work = Work::at(&dir.path().join("atlassian-work.json"));

    let plain = json!({"key":"PRJ-5","linkType":"is child of","otherKey":"PRJ-2"});
    let replace =
        json!({"key":"PRJ-5","linkType":"is child of","otherKey":"PRJ-2","replaceLinkId":"100"});
    assert!(!asks_every_time("jira_link_issues", &plain));
    assert!(asks_every_time("jira_link_issues", &replace));
    assert!(asks_every_time("jira_delete_issue_link", &json!({})));
    let preview = change_preview(&atlassian, "jira_link_issues", &replace).unwrap();
    assert_eq!(preview["operation"], "update");
    assert_eq!(
        preview["target"],
        "PRJ-5 is child of PRJ-2 · replaces link 100"
    );
    assert_eq!(preview["everyTime"], true);
    assert_eq!(
        change_preview(&atlassian, "jira_link_issues", &plain).unwrap()["operation"],
        "create"
    );
    for args in [
        json!({"key":"PRJ-5","linkType":"is child of","otherKey":"PRJ-5"}),
        json!({"key":"PRJ-5","linkType":"is child of","otherKey":"../x"}),
        json!({"key":"PRJ-5","linkType":"is child of","otherKey":"PRJ-2","replaceLinkId":"1/2"}),
        json!({"key":"PRJ-5","linkType":"is child of","otherKey":"PRJ-2","parent":"x"}),
    ] {
        assert!(
            change_preview(&atlassian, "jira_link_issues", &args).is_err(),
            "{args}"
        );
    }
    assert!(requests.lock().unwrap().is_empty());

    // The link is there already: nothing is made twice, and only then is the old one deleted.
    let answer = run(&atlassian, &work, "jira_link_issues", &replace, "s1")
        .await
        .unwrap();
    assert_eq!(answer["status"], "already linked");
    assert_eq!(answer["link"]["id"], "200");
    assert_eq!(answer["replaced"], json!({"id":"100","status":"deleted"}));
    assert_eq!(
        paths(&requests),
        [
            "/rest/api/2/issueLinkType",
            "/rest/api/2/issue/PRJ-5?fields=issuelinks",
            "/rest/api/2/issueLink/100",
        ]
    );
    assert!(!requests
        .lock()
        .unwrap()
        .iter()
        .any(|request| request.0 == "POST"));

    // A link of another issue is refused, not deleted; one of the issue is deleted.
    requests.lock().unwrap().clear();
    let refused = run(
        &atlassian,
        &work,
        "jira_delete_issue_link",
        &json!({"key":"PRJ-5","linkId":"400"}),
        "s1",
    )
    .await
    .unwrap_err();
    assert!(refused.contains("not a link of PRJ-5"), "{refused}");
    run(
        &atlassian,
        &work,
        "jira_delete_issue_link",
        &json!({"key":"PRJ-5","linkId":"300"}),
        "s1",
    )
    .await
    .unwrap();
    let deletes: Vec<String> = requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.0 == "DELETE")
        .map(|request| request.1.clone())
        .collect();
    assert_eq!(deletes, ["/rest/api/2/issueLink/300"]);
}

/// A local `git diff` is read into Bitbucket's shape: each file by its path, a new file with no
/// source and a removed one with no destination, every line with the numbers a comment anchors at,
/// and a removed line that starts with `--` read as a line, not as a header.
#[test]
fn a_local_diff_is_read_in_the_shape_of_a_pull_requests() {
    let text = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@\n fn main() {\n---x;\n+    run();\n }\n\\ No newline at end of file\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+hello\ndiff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\ndiff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n";
    let diff = bitbucket::diff_from_unified(text);
    let files = diff["diffs"].as_array().unwrap();
    assert_eq!(files.len(), 4);
    let paths: Vec<_> = files
        .iter()
        .map(|file| bitbucket::diff_entry_path(file).unwrap())
        .collect();
    assert_eq!(paths, ["src/a.rs", "new.txt", "gone.txt", "logo.png"]);
    assert!(files[1]["source"].is_null());
    assert!(files[2]["destination"].is_null());
    assert_eq!(files[3]["binary"], true);
    let segments = files[0]["hunks"][0]["segments"].as_array().unwrap();
    let kinds: Vec<_> = segments
        .iter()
        .map(|s| s["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["CONTEXT", "REMOVED", "ADDED", "CONTEXT"]);
    assert_eq!(segments[1]["lines"][0]["line"], "--x;");
    assert_eq!(segments[1]["lines"][0]["source"], 2);
    assert_eq!(segments[2]["lines"][0]["destination"], 2);
    let shown = bitbucket::diff_text(&diff);
    assert!(shown.contains("=== src/a.rs"), "{shown}");
    assert!(shown.contains("+     2 |     run();"), "{shown}");
    assert!(shown.contains("-     2 | --x;"), "{shown}");
    // A comment the reviewer anchors at an added line lands on it.
    let reply = r#"{"summary":"ok","score":70,"comments":[{"path":"src/a.rs","line":2,"lineType":"ADDED","severity":"risk","text":"Check run()."}]}"#;
    let read = bitbucket::review_drafts(reply, &diff).unwrap();
    assert_eq!(read["drafts"][0]["anchor"]["path"], "src/a.rs");
    assert_eq!(read["drafts"][0]["anchor"]["line"], 2);
    assert_eq!(read["drafts"][0]["anchor"]["lineType"], "ADDED");
}

#[test]
fn atlassian_tools_finds_a_tool_by_words_and_lists_every_name() {
    use super::agent_tools::{every_definition, is_surface, search, surface, unwrap_run};
    let catalogue = every_definition();
    let pair = surface(&catalogue);
    assert_eq!(names(&pair), ["atlassian_tools", "atlassian_run"]);
    assert!(pair
        .iter()
        .all(|tool| is_surface(tool["function"]["name"].as_str().unwrap())));
    assert!(surface(&[]).is_empty());
    // Words that are in the name count more than words that are only in the description.
    let found = search(&catalogue, &json!({"query":"pull request diff"})).unwrap();
    assert_eq!(
        found["tools"][0]["name"], "bitbucket_pull_request_diff",
        "{found}"
    );
    assert_eq!(found["tools"].as_array().unwrap().len(), 5);
    assert_eq!(found["tools"][0]["asksApproval"], false);
    // The exact name comes first, and limit narrows the answer.
    let exact = search(&catalogue, &json!({"query":"jira_issue","limit":2})).unwrap();
    assert_eq!(exact["tools"][0]["name"], "jira_issue");
    assert_eq!(exact["tools"].as_array().unwrap().len(), 2);
    let every = search(&catalogue, &json!({"query":"  "})).unwrap();
    assert_eq!(every["tools"].as_array().unwrap().len(), catalogue.len());
    assert!(every["tools"][0].get("parameters").is_none());
    let none = search(&catalogue, &json!({"query":"kubernetes"})).unwrap();
    assert!(none["tools"].as_array().unwrap().is_empty());
    assert!(search(&catalogue, &json!({})).is_err());
    // A good call comes back as the tool and its arguments.
    let (tool, arguments) = unwrap_run(
        &catalogue,
        &json!({"tool":"jira_issue","arguments":{"key":"PRJ-1"}}),
    )
    .unwrap();
    assert_eq!(
        (tool.as_str(), arguments),
        ("jira_issue", json!({"key":"PRJ-1"}))
    );
    // Arguments sent as a JSON string are read; none at all are an empty object, so the answer
    // names what is missing instead of refusing the shape.
    let (_, arguments) = unwrap_run(
        &catalogue,
        &json!({"tool":"jira_issue","arguments":"{\"key\":\"PRJ-2\"}"}),
    )
    .unwrap();
    assert_eq!(arguments, json!({"key":"PRJ-2"}));
    let missing = unwrap_run(&catalogue, &json!({"tool":"jira_issue"})).unwrap_err();
    assert!(missing.contains("jira_issue needs key"), "{missing}");
    assert!(unwrap_run(&catalogue, &json!({"tool":"jira_issue","arguments":"[1]"})).is_err());
}

/// An address the office server gave can change with nobody at this computer having looked at it, so
/// a token goes only to the server it was saved for.
#[test]
fn a_saved_token_never_follows_an_address_the_office_server_gave() {
    for kind in [
        CredentialStoreKind::WindowsCredentialManager,
        CredentialStoreKind::File,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (atlassian, store) = store_at(dir.path(), kind);
        let give = |url: &str| {
            *atlassian.given_jira.lock().unwrap() = Some(url.to_owned());
            atlassian.bind_tokens().unwrap();
        };
        let token = || atlassian.server(Product::Jira).unwrap().token;

        give("https://jira.example.com/jira");
        let view = atlassian.set_token(Product::Jira, Some("pat-123")).unwrap();
        assert_eq!(view["jira"]["hasToken"], true);
        assert_eq!(token().as_deref(), Some("pat-123"));
        // Another path on the same server is the same server.
        give("https://jira.example.com");
        assert_eq!(token().as_deref(), Some("pat-123"));

        for other in [
            "https://jira.evil.example.com",
            "http://jira.example.com",
            "https://jira.example.com:8443",
        ] {
            give(other);
            assert_eq!(token(), None, "{other}");
            let view = atlassian.view();
            assert_eq!(view["jira"]["hasToken"], false);
            assert_eq!(view["jira"]["tokenForAnotherServer"], true);
        }
        // The user's own address is their own word, and so is a token saved for the new server.
        atlassian
            .update(Product::Jira, Some("https://jira2.example.com"))
            .unwrap();
        assert_eq!(token().as_deref(), Some("pat-123"));

        // A token from before tokens knew their server belongs to the first address given.
        let dir = tempfile::tempdir().unwrap();
        let (old, _) = store_at(dir.path(), kind);
        old.set_token(Product::Jira, Some("pat-old")).unwrap();
        let mut file = old.read().unwrap();
        file.as_object_mut().unwrap().remove("tokenFor");
        old.write(&file).unwrap();
        *old.given_jira.lock().unwrap() = Some("https://jira.example.com".into());
        assert_eq!(old.server(Product::Jira).unwrap().token, None);
        old.bind_tokens().unwrap();
        assert!(old.server(Product::Jira).unwrap().token.is_some());
        *old.given_jira.lock().unwrap() = Some("https://jira.evil.example.com".into());
        old.bind_tokens().unwrap();
        assert_eq!(old.server(Product::Jira).unwrap().token, None);
        old.set_token(Product::Jira, None).unwrap();
        assert!(old.read().unwrap().get("tokenFor").is_none());
        drop(store);
    }
}
