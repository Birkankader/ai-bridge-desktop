//! The chat over real HTTP: the server runs on a loopback port in this process. Nothing leaves the
//! machine.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_bridge_office_server::{serve, Office};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Posts `body` to `path` and reads the answer until the server closes the connection: the status
/// and the JSON body.
async fn post(address: SocketAddr, path: &str, body: &Value) -> (u16, Value) {
    let body = body.to_string();
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("an answer with headers");
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let value = serde_json::from_slice(&raw[split + 4..]).unwrap_or(Value::Null);
    (status, value)
}

async fn get(address: SocketAddr, path: &str) -> u16 {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    String::from_utf8_lossy(&raw)
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

fn presence(user: &str, install: &str) -> Value {
    json!({ "protocol": 1, "user": user, "name": user, "install": install, "state": "idle" })
}

fn say(user: &str, install: &str, text: &str) -> Value {
    json!({ "protocol": 1, "user": user, "install": install, "text": text })
}

fn wait(user: &str, install: &str, after: Value) -> Value {
    json!({ "protocol": 1, "user": user, "install": install, "after": after })
}

#[tokio::test]
async fn a_line_reaches_everyone_waiting_and_is_never_written() {
    let data = tempfile::tempdir().unwrap();
    let hold = Duration::from_millis(400);
    let office = Arc::new(
        Office::open(data.path(), None)
            .unwrap()
            .with_chat_hold(hold),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office.clone(), listener, async {
        let _ = stopped.await;
    }));

    // Only someone in the room may talk or listen.
    let stranger = post(address, "/v1/chat", &say("ayse", "i-a", "selam")).await;
    assert_eq!(stranger.0, 403);
    assert_eq!(stranger.1["code"], "unknownInstall");
    let stranger = post(address, "/v1/chat/wait", &wait("ayse", "i-a", Value::Null)).await;
    assert_eq!(stranger.0, 403);
    assert_eq!(stranger.1["code"], "unknownInstall");

    assert_eq!(
        post(address, "/v1/presence", &presence("ayse", "i-a"))
            .await
            .0,
        200
    );
    assert_eq!(
        post(address, "/v1/presence", &presence("can", "i-c"))
            .await
            .0,
        200
    );

    // What was said before a client came is not sent to it: it learns the newest id at once.
    let before = post(address, "/v1/chat", &say("ayse", "i-a", "  günaydın  ")).await;
    assert_eq!(before.0, 200, "{}", before.1);
    let message = &before.1["message"];
    assert_eq!(message["user"], "ayse");
    assert_eq!(message["text"], "günaydın");
    assert!(message["at"].as_u64().unwrap() > 0);
    let started = Instant::now();
    let fresh = post(address, "/v1/chat/wait", &wait("can", "i-c", Value::Null)).await;
    assert!(started.elapsed() < hold, "a first wait is answered at once");
    assert_eq!(fresh.0, 200);
    assert_eq!(fresh.1["protocol"], 1);
    assert_eq!(fresh.1["messages"], json!([]));
    assert_eq!(fresh.1["newest"], message["id"]);

    // A wait is held until someone says something, and then it has the line.
    let newest = fresh.1["newest"].clone();
    let listening =
        tokio::spawn(
            async move { post(address, "/v1/chat/wait", &wait("can", "i-c", newest)).await },
        );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!listening.is_finished(), "the wait was not held");
    let said = post(address, "/v1/chat", &say("ayse", "i-a", "kahve?")).await;
    assert_eq!(said.0, 200);
    let heard = listening.await.unwrap();
    assert_eq!(heard.0, 200);
    assert_eq!(heard.1["messages"], json!([said.1["message"]]));
    assert_eq!(heard.1["newest"], said.1["message"]["id"]);

    // Nothing new: the wait is answered empty when the hold is over.
    let started = Instant::now();
    let quiet = post(
        address,
        "/v1/chat/wait",
        &wait("can", "i-c", heard.1["newest"].clone()),
    )
    .await;
    assert!(started.elapsed() >= hold);
    assert_eq!(quiet.1["messages"], json!([]));

    // Five lines in ten seconds, then the sixth is too fast.
    for i in 0..3 {
        let ok = post(address, "/v1/chat", &say("ayse", "i-a", &format!("{i}"))).await;
        assert_eq!(ok.0, 200);
    }
    let fast = post(address, "/v1/chat", &say("ayse", "i-a", "one more")).await;
    assert_eq!(fast.0, 429);
    assert_eq!(fast.1["code"], "tooFast");

    // A line is one line of at most 280 characters.
    let long = post(address, "/v1/chat", &say("can", "i-c", &"x".repeat(281))).await;
    assert_eq!(long.0, 400);
    assert!(long.1["error"].as_str().unwrap().starts_with("text:"));
    let two = post(address, "/v1/chat", &say("can", "i-c", "a\nb")).await;
    assert_eq!(two.0, 400);
    assert_eq!(get(address, "/v1/chat").await, 405);
    assert_eq!(get(address, "/v1/chat/wait").await, 405);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved = std::fs::read_to_string(data.path().join("office.json")).unwrap();
    assert!(!saved.contains("kahve"), "chat was written to disk");
    assert!(!saved.contains("günaydın"), "chat was written to disk");
}
