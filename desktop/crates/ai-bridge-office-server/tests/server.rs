//! Starts the real server on a loopback port in this process and talks raw HTTP/1.1 to it, the way
//! any client would. Nothing leaves the machine.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_bridge_office_server::{serve, Office};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&self.body)))
    }

    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }
}

/// Sends `head` (the request line and headers, without the blank line) and `body`, and reads the
/// answer until the server closes the connection.
async fn exchange(address: SocketAddr, head: &str, body: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("{head}\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("an answer with headers");
    let head = String::from_utf8(raw[..split].to_vec()).unwrap();
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status code");
    Reply {
        status,
        head,
        body: raw[split + 4..].to_vec(),
    }
}

async fn get(address: SocketAddr, path: &str) -> Reply {
    exchange(address, &format!("GET {path} HTTP/1.1"), b"").await
}

async fn post(address: SocketAddr, path: &str, body: &Value) -> Reply {
    let body = body.to_string();
    let head = format!(
        "POST {path} HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: {}",
        body.len()
    );
    exchange(address, &head, body.as_bytes()).await
}

#[tokio::test]
async fn the_server_answers_over_real_http() {
    let data = tempfile::tempdir().unwrap();
    let office = Arc::new(Office::open(data.path(), None).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let health = get(address, "/v1/health").await;
    assert_eq!(health.status, 200);
    let health_json = health.json();
    assert_eq!(health_json["protocol"], 1);
    assert_eq!(health_json["ok"], true);
    assert_eq!(health_json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(health.header("cache-control").as_deref(), Some("no-store"));
    assert_eq!(
        health.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );

    let presence = json!({
        "protocol": 1,
        "user": "BKader",
        "name": "Birkan Kader",
        "install": "0b6f0d8e-2a7c-4b38-a0a6-7f9c0e6d1f52",
        "state": "working",
        "app": "0.67.0",
        "usage": { "2026-12-08": { "input": 120345, "output": 8812 } }
    });
    let reply = post(address, "/v1/presence", &presence).await;
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    let answer = reply.json();
    assert_eq!(answer["protocol"], 1);
    assert_eq!(answer["every"], 15);
    assert!(answer["now"].as_u64().unwrap() > 0);
    assert_eq!(
        answer["people"],
        json!([{
            "id": "bkader",
            "name": "Birkan Kader",
            "state": "working",
            "since": answer["now"],
            "you": true
        }])
    );
    // The snapshot is made at start, so there is a leaderboard even before anyone spent a token.
    assert!(answer["leaderboard"]["asOf"].is_string());
    assert!(answer["leaderboard"]["periods"]["day"].is_array());

    let newer = post(address, "/v1/presence", &json!({ "protocol": 2 })).await;
    assert_eq!(newer.status, 400);
    assert_eq!(newer.json()["protocol"], 1);
    assert!(newer.json()["error"].as_str().unwrap().contains("newer"));

    let bad = exchange(
        address,
        "POST /v1/presence HTTP/1.1\r\nContent-Length: 5",
        b"{oops",
    )
    .await;
    assert_eq!(bad.status, 400);

    let missing = get(address, "/nope").await;
    assert_eq!(missing.status, 404);
    assert_eq!(missing.json()["protocol"], 1);
    assert!(missing.json()["error"].is_string());

    let wrong_method = get(address, "/v1/presence").await;
    assert_eq!(wrong_method.status, 405);
    assert_eq!(wrong_method.header("allow").as_deref(), Some("POST"));

    // A body announced over 64 KiB is refused before it is sent.
    let large = exchange(
        address,
        "POST /v1/presence HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 70000",
        b"",
    )
    .await;
    assert_eq!(large.status, 413);

    // The admin view opens from this machine when no password is set, and has the name.
    let admin = get(address, "/admin.json").await;
    assert_eq!(admin.status, 200);
    assert_eq!(admin.json()["people"][0]["name"], "Birkan Kader");
    let page = get(address, "/").await;
    assert_eq!(page.status, 200);
    assert!(page
        .header("content-security-policy")
        .unwrap()
        .contains("default-src 'none'"));
    assert!(String::from_utf8_lossy(&page.body).contains("Birkan Kader"));

    let leave = post(
        address,
        "/v1/leave",
        &json!({ "protocol": 1, "user": "bkader", "install": "0b6f0d8e-2a7c-4b38-a0a6-7f9c0e6d1f52" }),
    )
    .await;
    assert_eq!(leave.status, 200);
    assert_eq!(leave.json(), json!({ "protocol": 1 }));
    let admin = get(address, "/admin.json").await;
    assert_eq!(admin.json()["people"], json!([]));

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["schemaVersion"], 1);
    assert_eq!(saved["people"], json!({}));
    assert!(saved["snapshot"]["madeFor"].is_string());
}

#[tokio::test]
async fn a_password_guards_the_admin_page_even_from_this_machine() {
    let data = tempfile::tempdir().unwrap();
    let office = Arc::new(Office::open(data.path(), Some("s3cret".into())).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let refused = get(address, "/admin.json").await;
    assert_eq!(refused.status, 401);
    assert_eq!(
        refused.header("www-authenticate").as_deref(),
        Some("Basic realm=\"AI Bridge office\"")
    );
    // "admin:s3cret" in base64.
    let allowed = exchange(
        address,
        "GET /admin.json HTTP/1.1\r\nAuthorization: Basic YWRtaW46czNjcmV0",
        b"",
    )
    .await;
    assert_eq!(allowed.status, 200);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
}
