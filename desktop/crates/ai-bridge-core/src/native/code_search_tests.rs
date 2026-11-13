//! `search_code` through a whole turn, over the loopback gateway: a profile that names an embedding
//! model puts the tool in the request, a call reads the project's index without a card, and a
//! profile without one has no such tool and sends nothing to the embeddings endpoint.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

const DIMS: usize = 64;

/// A vector that is alike for texts that share words.
fn bag(text: &str) -> Vec<f32> {
    let mut vector = vec![0f32; DIMS];
    let lower = text.to_lowercase();
    for word in lower
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.len() > 2)
    {
        let digest = Sha256::digest(word.as_bytes());
        vector[usize::from(digest[0]) % DIMS] += 1.0;
    }
    vector
}

/// The chat endpoint answers from `replies` in order (and `EXTRA` after them); the embeddings
/// endpoint beside it answers every request and keeps its body.
async fn gateway(replies: Vec<Reply>) -> (Gateway, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(vec![]));
    let embedded = Arc::new(Mutex::new(vec![]));
    let replies = Arc::new(Mutex::new(replies.into_iter().collect::<VecDeque<_>>()));
    let (seen, seen_embedded) = (requests.clone(), embedded.clone());
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (seen, seen_embedded, replies) =
                (seen.clone(), seen_embedded.clone(), replies.clone());
            tokio::spawn(async move {
                let (headers, body) = request(&mut socket).await;
                assert!(headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer mock-native-secret"));
                let (kind, answer) = if headers.starts_with("POST /exact/embeddings HTTP/1.1") {
                    let data = body["input"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .enumerate()
                        .map(|(index, input)| {
                            json!({"index": index, "embedding": bag(input.as_str().unwrap())})
                        })
                        .collect::<Vec<_>>();
                    seen_embedded.lock().unwrap().push(body);
                    ("application/json", json!({"data": data}).to_string())
                } else {
                    assert!(headers.starts_with("POST /exact/chat/completions HTTP/1.1"));
                    seen.lock().unwrap().push(body);
                    let reply = replies
                        .lock()
                        .unwrap()
                        .pop_front()
                        .unwrap_or_else(|| Reply::final_text("EXTRA"));
                    ("text/event-stream", reply.body)
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                            answer.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            });
        }
    });
    (
        Gateway {
            endpoint,
            requests,
            task,
        },
        embedded,
    )
}

fn tool_names(body: &Value) -> Vec<String> {
    body["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_turn_searches_the_project_by_meaning_only_when_the_profile_names_an_embedding_model() {
    let search = json!({"query":"drop the oldest tiles when the cache is over its budget"});
    let (gateway, embedded) = gateway(vec![
        Reply::final_text("NO TOOL"),
        Reply::tools(vec![("find", "search_code", search)]),
        Reply::final_text("FOUND"),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-code-search");
    std::fs::create_dir_all(std::path::Path::new(&cwd).join("src")).unwrap();
    std::fs::write(
        std::path::Path::new(&cwd).join("src/TileCache.java"),
        "class TileCache {\n    /** Drops the oldest tiles until the cache fits its budget. */\n    void evictOldest(int budget) {}\n}\n",
    )
    .unwrap();
    std::fs::write(
        std::path::Path::new(&cwd).join("src/Upload.java"),
        "class Upload {\n    /** Sends the file again after a failure. */\n    boolean sendWithRetry(byte[] file) { return false; }\n}\n",
    )
    .unwrap();
    configure(&rig, &gateway, "plain", &cwd);
    let native = rig.services.native.clone();

    // No embedding model: the tool is not offered and nothing reaches the embeddings endpoint.
    native
        .execute(turn("plain", &cwd, "Hello"), "run-plain")
        .await
        .unwrap();
    let first = gateway.requests.lock().unwrap()[0].clone();
    assert!(tool_names(&first)
        .iter()
        .any(|name| name == "find_definitions"));
    assert!(tool_names(&first).iter().all(|name| name != "search_code"));
    assert!(embedded.lock().unwrap().is_empty());
    assert!(!rig.paths.data_dir().join("code-index").exists());

    // With one, a turn's start reads the project and a call answers from the index, with no card.
    native
        .config
        .update(&json!({"embeddingModel":"test-embed"}))
        .unwrap();
    rig.services
        .sessions
        .subscribe("native-window", "meaning", Some(&cwd));
    native
        .execute(
            turn("meaning", &cwd, "Where are tiles evicted?"),
            "run-meaning",
        )
        .await
        .unwrap();
    let requests = gateway.requests.lock().unwrap().clone();
    let asked = requests
        .iter()
        .find(|body| tool_names(body).iter().any(|name| name == "search_code"))
        .expect("no request offered search_code");
    let description = asked["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "search_code")
        .unwrap()["function"]["description"]
        .as_str()
        .unwrap();
    assert!(
        description.starts_with("Find code by what it does"),
        "{description}"
    );
    let result = requests
        .iter()
        .flat_map(|body| body["messages"].as_array().cloned().unwrap_or_default())
        .find(|message| message["role"] == "tool" && message["tool_call_id"] == "find")
        .expect("the search's result never reached the model");
    let text = result["content"].as_str().unwrap();
    assert!(text.starts_with("1. "), "{text}");
    assert!(
        text.lines()
            .next()
            .unwrap()
            .contains("TileCache.java lines 1-4"),
        "{text}"
    );
    assert!(
        text.contains("3:     void evictOldest(int budget) {}"),
        "{text}"
    );
    assert!(!text.contains("resultCount"), "{text}");
    let bodies = embedded.lock().unwrap().clone();
    assert!(bodies.iter().all(|body| body["model"] == "test-embed"));
    let inputs = bodies
        .iter()
        .flat_map(|body| body["input"].as_array().cloned().unwrap_or_default())
        .filter_map(|input| input.as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    // Each file once and the question once, however the turn's start and the call overlapped.
    assert_eq!(
        inputs
            .iter()
            .filter(|input| input.starts_with("File: "))
            .count(),
        2,
        "{inputs:?}"
    );
    assert_eq!(inputs.len(), 3, "{inputs:?}");
    assert!(rig.paths.data_dir().join("code-index").is_dir());
    assert!(events(&rig)
        .iter()
        .all(|event| event["event"]["type"] != "permission_requested"));
    // The journal keeps the whole result, counts included.
    let records = rig.services.native.store.read(&cwd, "meaning").unwrap();
    let recorded = records
        .iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == "find"
        })
        .expect("no tool_result in the journal");
    assert!(recorded.to_string().contains("resultCount"), "{recorded}");
}
