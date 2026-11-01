//! Named profiles: documented model discovery and a credential that never leaves the provider call.
use super::{configure, events, turn, Gateway, Reply};
use crate::testing::TestRig;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Models {
    base: String,
    seen: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Models {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Models {
    async fn new(body: String) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let headers = read_headers(&mut socket).await;
                recorded.lock().unwrap().push(headers.clone());
                // The client may stop reading at its size bound; that is the point of this fixture.
                let _ = socket
                    .write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes())
                    .await;
            }
        });
        Self { base, seen, task }
    }
}

async fn read_headers(socket: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
        if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
            return String::from_utf8(bytes).unwrap();
        }
    }
}

#[tokio::test]
async fn discovery_uses_the_documented_endpoint_with_the_credential_only_there() {
    let rig = TestRig::new();
    let mut entries = (0..520)
        .map(|index| json!({"id":format!("model-{index}")}))
        .collect::<Vec<_>>();
    entries.push(json!({"id":"model-0"}));
    entries.push(json!({"id":""}));
    let server = Models::new(json!({"data":entries}).to_string()).await;
    rig.services
        .native
        .config
        .update(&json!({
            "endpoint":format!("{}/v1/chat/completions", server.base),
            "model":"model-0",
            "apiKey":"mock-native-secret"
        }))
        .unwrap();
    let listed = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap();
    assert_eq!(listed.len(), 500, "the list is bounded");
    assert_eq!(listed[0], "model-0");
    assert!(!listed.iter().any(|model| model.is_empty()));
    // The credential goes to the derived list URL and nowhere else, and lists nothing secret.
    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].starts_with("GET /v1/models HTTP/1.1"),
        "{}",
        seen[0]
    );
    assert!(seen[0]
        .to_ascii_lowercase()
        .contains("authorization: bearer mock-native-secret"));
    assert!(!listed
        .iter()
        .any(|model| model.contains("mock-native-secret")));
    // The second call answers from memory; Refresh asks the provider again.
    rig.services
        .native
        .config
        .models(None, false)
        .await
        .unwrap();
    assert_eq!(server.seen.lock().unwrap().len(), 1, "cached in memory");
    rig.services.native.config.models(None, true).await.unwrap();
    assert_eq!(
        server.seen.lock().unwrap().len(),
        2,
        "Refresh bypasses the cache"
    );
}

#[tokio::test]
async fn anthropic_discovery_asks_for_one_full_page_of_models() {
    let rig = TestRig::new();
    let server =
        Models::new(json!({"data":[{"id":"claude-a"},{"id":"claude-b"}]}).to_string()).await;
    rig.services
        .native
        .config
        .update(&json!({
            "protocol":"anthropic_messages",
            "endpoint":format!("{}/v1/messages", server.base),
            "model":"claude-a",
            "apiKey":"mock-native-secret"
        }))
        .unwrap();
    let listed = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap();
    assert_eq!(listed, ["claude-a", "claude-b"]);
    // `GET /v1/models` answers one page of 20 by default on this protocol.
    let seen = server.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].starts_with("GET /v1/models?limit=1000 HTTP/1.1"),
        "{}",
        seen[0]
    );
    let headers = seen[0].to_ascii_lowercase();
    assert!(headers.contains("x-api-key: mock-native-secret"));
    assert!(headers.contains("anthropic-version: 2023-06-01"));
}

#[tokio::test]
async fn discovery_is_bounded_and_refuses_endpoints_without_a_list_path() {
    let rig = TestRig::new();
    let oversized = json!({"data":(0..6000).map(|index| json!({"id":format!("{index}-{}", "x".repeat(240))})).collect::<Vec<_>>()}).to_string();
    let server = Models::new(oversized).await;
    rig.services
        .native
        .config
        .update(&json!({
            "endpoint":format!("{}/v1/chat/completions", server.base),
            "model":"m",
            "apiKey":"mock-native-secret"
        }))
        .unwrap();
    let error = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap_err();
    assert!(error.contains("size limit"), "{error}");
    // A URL whose documented list path cannot be derived never contacts anything.
    rig.services
        .native
        .config
        .update(&json!({"endpoint":"https://gateway.example/custom"}))
        .unwrap();
    let error = rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .unwrap_err();
    assert!(error.contains("type the model ID"), "{error}");
    assert!(rig
        .services
        .native
        .config
        .models(None, false)
        .await
        .is_err());
}

/// A chat's profile choice, its journal record and what a new chat starts from.
#[tokio::test]
async fn a_chat_keeps_its_own_profile_and_model_and_records_the_switch() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-model-switch");
    let session = "native-model-switch";
    let gateway = Gateway::new(vec![Reply::final_text("first answer")]).await;
    configure(&rig, &gateway, session, &cwd);
    let active = rig.services.native.config.get().unwrap();
    let active_id = active["id"].as_str().unwrap().to_owned();
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "switch-task")
        .await
        .unwrap();
    let created = rig.services.native.config.create("Other", None).unwrap();
    let other = created["profiles"][1]["id"].as_str().unwrap().to_owned();
    rig.services
        .native
        .config
        .update(&json!({"profileId":other,"endpoint":gateway.endpoint,"model":"other-default","apiKey":"other-secret"}))
        .unwrap();
    // The chat's own choice is stored and recorded as one app-owned journal event.
    rig.services
        .native
        .set_model(&cwd, session, &other, "other-model")
        .unwrap();
    let choice = rig
        .services
        .native
        .store
        .model_choice(&cwd, session)
        .unwrap()
        .unwrap();
    assert_eq!(choice["profileId"], json!(other));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let switched = records
        .iter()
        .find(|record| record["event"]["type"] == "model_switched")
        .unwrap();
    assert_eq!(switched["event"]["profileId"], json!(other));
    assert_eq!(switched["event"]["model"], "other-model");
    assert_eq!(switched["provider"], Value::Null);
    assert_eq!(events(&rig), records);
    // The chat's model comes from its choice; a new chat answers from the active profile.
    let chat = rig
        .services
        .native
        .chat_model(Some(&cwd), Some(session))
        .unwrap();
    assert_eq!(chat["profileId"], json!(other));
    assert_eq!(chat["model"], "other-model");
    assert_eq!(chat["choiceMissing"], false);
    let fresh = rig.services.native.chat_model(None, None).unwrap();
    assert_eq!(fresh["profileId"], json!(active_id));
    // A profile that loses its credential refuses the send instead of falling back to another one.
    rig.services
        .native
        .config
        .update(&json!({"profileId":other,"apiKey":null}))
        .unwrap();
    let refused = rig
        .services
        .native
        .execute(turn(session, &cwd, "again"), "switch-task-2")
        .await
        .unwrap_err();
    assert!(refused.contains("API key"), "{refused}");
    // Deleting the profile fails the chat closed and the picker says the choice is gone.
    let deleted = rig.services.native.config.delete(&other).unwrap();
    assert_eq!(deleted["activeProfileId"], json!(active_id));
    let missing = rig
        .services
        .native
        .chat_model(Some(&cwd), Some(session))
        .unwrap();
    assert_eq!(missing["choiceMissing"], true);
    assert!(rig
        .services
        .native
        .execute(turn(session, &cwd, "again"), "switch-task-3")
        .await
        .unwrap_err()
        .contains("no longer exists"));
}

/// The stored key never reaches a journal, a push or a log.
#[tokio::test]
async fn the_provider_credential_never_reaches_a_journal_push_or_log() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-credential");
    let session = "native-credential";
    let gateway = Gateway::new(vec![Reply::final_text("done")]).await;
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .native
        .execute(turn(session, &cwd, "hello"), "credential-task")
        .await
        .unwrap();
    let directory = rig.services.native.store.directory(&cwd, session).unwrap();
    let journal = std::fs::read(directory.join("journal.jsonl")).unwrap();
    assert!(
        !String::from_utf8_lossy(&journal).contains("mock-native-secret"),
        "the journal must never hold the credential"
    );
    for envelope in rig.sink.sent_to("native-window") {
        assert!(
            !serde_json::to_string(&envelope)
                .unwrap()
                .contains("mock-native-secret"),
            "a push must never hold the credential"
        );
    }
    for envelope in rig.sink.broadcasts() {
        assert!(!serde_json::to_string(&envelope)
            .unwrap()
            .contains("mock-native-secret"));
    }
    let logs = rig.paths.data_dir().join("logs");
    if let Ok(entries) = std::fs::read_dir(logs) {
        for entry in entries.flatten() {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                assert!(
                    !String::from_utf8_lossy(&bytes).contains("mock-native-secret"),
                    "{} must never hold the credential",
                    entry.path().display()
                );
            }
        }
    }
}
