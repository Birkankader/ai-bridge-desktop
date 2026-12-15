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
            "you": true,
            "seat": 0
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
    // Out of the room, and off everyone's screen. The admin still sees what is kept of them (the
    // wallet their tokens made), marked as someone who left, without the name they went by.
    let admin = get(address, "/admin.json").await.json();
    let kept = admin["people"].as_array().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0]["id"], "bkader");
    assert_eq!(kept[0]["left"], true);
    assert_eq!(kept[0]["installs"], json!([]));
    assert_ne!(kept[0]["name"], "Birkan Kader");

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["schemaVersion"], 1);
    assert_eq!(saved["people"], json!({}));
    assert!(saved["snapshot"]["madeFor"].is_string());
}

// The admin pages behind a password (the login, the session, the forms) are in `tests/admin.rs`.

#[tokio::test]
async fn the_shop_sells_and_dresses_the_desk_over_real_http() {
    use ai_bridge_office_server::catalog::Catalog;
    use ai_bridge_office_server::protocol::day_key;

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), None)
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let office = Arc::new(office);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000001";
    let today = day_key(jiff::Zoned::now().date());
    let presence = json!({
        "protocol": 1, "user": "ayse", "name": "Ayşe", "install": install,
        "state": "working", "usage": { today: { "input": 2_000_000, "output": 0 } }
    });
    let first = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(first["shop"]["wallet"]["balance"], 2_000_000);
    assert_eq!(first["shop"]["creditDays"], 31);
    // One percent of the built-in price.
    let dual = first["shop"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "monitor.dual")
        .unwrap()
        .clone();
    assert_eq!(dual["slot"], "monitor");
    assert_eq!(dual["price"], 900_000);

    let buy =
        |item: &str| json!({ "protocol": 1, "user": "ayse", "install": install, "item": item });
    let bought = post(address, "/v1/shop/buy", &buy("monitor.dual")).await;
    assert_eq!(
        bought.status,
        200,
        "{}",
        String::from_utf8_lossy(&bought.body)
    );
    let shop = &bought.json()["shop"];
    assert_eq!(shop["wallet"]["balance"], 1_100_000);
    assert_eq!(shop["owned"], json!(["monitor.dual"]));
    assert_eq!(shop["equipped"], json!({ "monitor": "monitor.dual" }));

    let again = post(address, "/v1/shop/buy", &buy("monitor.dual")).await;
    assert_eq!(again.status, 409);
    assert_eq!(again.json()["code"], "owned");
    let dear = post(address, "/v1/shop/buy", &buy("monitor.triple")).await;
    assert_eq!(dear.status, 409);
    assert_eq!(dear.json()["code"], "notEnough");
    let unknown = post(address, "/v1/shop/buy", &buy("monitor.gold")).await;
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["code"], "unknownItem");
    let stranger = post(
        address,
        "/v1/shop/buy",
        &json!({ "protocol": 1, "user": "ayse", "install": "other", "item": "deco.duck" }),
    )
    .await;
    assert_eq!(stranger.status, 403);
    assert_eq!(stranger.json()["code"], "unknownInstall");
    let malformed = post(address, "/v1/shop/buy", &json!({ "protocol": 1 })).await;
    assert_eq!(malformed.status, 400);
    assert!(malformed.json()["error"]
        .as_str()
        .unwrap()
        .starts_with("user:"));
    assert_eq!(get(address, "/v1/shop/buy").await.status, 405);

    // The room shows the desk to everyone.
    let room = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(
        room["people"][0]["desk"],
        json!({ "monitor": "monitor.dual" })
    );

    let off = post(
        address,
        "/v1/shop/equip",
        &json!({ "protocol": 1, "user": "ayse", "install": install, "slot": "monitor", "item": null }),
    )
    .await;
    assert_eq!(off.status, 200);
    assert_eq!(off.json()["shop"]["equipped"], json!({}));
    let room = post(address, "/v1/presence", &presence).await.json();
    assert!(room["people"][0].get("desk").is_none());
    let wrong = post(
        address,
        "/v1/shop/equip",
        &json!({ "protocol": 1, "user": "ayse", "install": install, "slot": "lamp", "item": "monitor.dual" }),
    )
    .await;
    assert_eq!(wrong.status, 409);
    assert_eq!(wrong.json()["code"], "wrongSlot");

    // A look is kept and shown to everyone.
    assert_eq!(first["look"], json!({}));
    let dressed = post(
        address,
        "/v1/look",
        &json!({ "protocol": 1, "user": "ayse", "install": install,
                 "look": { "body": "woman", "hair": "bun", "shirt": "#4c7be8" } }),
    )
    .await;
    assert_eq!(
        dressed.status,
        200,
        "{}",
        String::from_utf8_lossy(&dressed.body)
    );
    assert_eq!(dressed.json()["look"]["hair"], "bun");
    let room = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(room["people"][0]["look"]["body"], "woman");
    assert_eq!(room["look"]["shirt"], "#4c7be8");
    let bad = post(
        address,
        "/v1/look",
        &json!({ "protocol": 1, "user": "ayse", "install": install, "look": { "body": "<b>" } }),
    )
    .await;
    assert_eq!(bad.status, 400);
    let stranger = post(
        address,
        "/v1/look",
        &json!({ "protocol": 1, "user": "ayse", "install": "other", "look": {} }),
    )
    .await;
    assert_eq!(stranger.status, 403);
    assert_eq!(stranger.json()["code"], "unknownInstall");
    assert_eq!(get(address, "/v1/look").await.status, 405);

    // The admin page shows what is left to spend.
    let admin = get(address, "/admin.json").await.json();
    assert_eq!(admin["people"][0]["balance"], 1_100_000);
    assert_eq!(admin["people"][0]["owned"], 1);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["wallets"]["ayse"]["spent"], 900_000);
    assert_eq!(saved["wallets"]["ayse"]["owned"], json!(["monitor.dual"]));
    assert_eq!(saved["looks"]["ayse"]["body"], "woman");
}

#[tokio::test]
async fn a_desk_is_arranged_and_shown_to_everyone_over_real_http() {
    let data = tempfile::tempdir().unwrap();
    let office = Arc::new(Office::open(data.path(), None).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000002";
    let presence = |user: &str| json!({ "protocol": 1, "user": user, "name": user, "install": install, "state": "idle" });
    let first = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert_eq!(
        first["arrangement"],
        json!({}),
        "this server keeps arrangements"
    );
    post(address, "/v1/presence", &presence("mehmet")).await;

    let arrange = |arrangement: Value| json!({ "protocol": 1, "user": "ayse", "install": install, "arrangement": arrangement });
    let places = json!({
        "mouse": { "x": -0.3, "z": 0.16, "turn": 0 },
        "monitor": { "x": 0.12, "z": -0.22, "turn": 0.35 }
    });
    let kept = post(address, "/v1/desk/arrange", &arrange(places.clone())).await;
    assert_eq!(kept.status, 200, "{}", String::from_utf8_lossy(&kept.body));
    assert_eq!(kept.json()["protocol"], 1);
    assert_eq!(
        kept.json()["arrangement"]["monitor"],
        places["monitor"],
        "the answer is what was kept"
    );

    // Everyone sees it; only the caller gets it as their own.
    let room = post(address, "/v1/presence", &presence("mehmet"))
        .await
        .json();
    let ayse = room["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["id"] == "ayse")
        .unwrap()
        .clone();
    assert_eq!(ayse["arrangement"]["mouse"]["x"], -0.3);
    assert_eq!(room["arrangement"], json!({}));
    let own = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert_eq!(own["arrangement"]["monitor"]["turn"], 0.35);

    let off_the_desk = post(
        address,
        "/v1/desk/arrange",
        &arrange(json!({ "mouse": { "x": 0.9, "z": 0, "turn": 0 } })),
    )
    .await;
    assert_eq!(off_the_desk.status, 400);
    assert!(off_the_desk.json()["error"]
        .as_str()
        .unwrap()
        .starts_with("arrangement.mouse.x"));
    let chair = post(
        address,
        "/v1/desk/arrange",
        &arrange(json!({ "chair": { "x": 0, "z": 0, "turn": 0 } })),
    )
    .await;
    assert_eq!(chair.status, 404);
    assert_eq!(chair.json()["code"], "unknownSlot");
    let stranger = post(
        address,
        "/v1/desk/arrange",
        &json!({ "protocol": 1, "user": "ayse", "install": "other", "arrangement": {} }),
    )
    .await;
    assert_eq!(stranger.status, 403);
    assert_eq!(stranger.json()["code"], "unknownInstall");
    assert_eq!(get(address, "/v1/desk/arrange").await.status, 405);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["arrangements"]["ayse"]["mouse"]["z"], 0.16);

    // Opened again, the desk is as it was left; null puts everything back.
    let office = Arc::new(Office::open(data.path(), None).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));
    let own = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert_eq!(own["arrangement"]["mouse"]["x"], -0.3);
    let reset = post(address, "/v1/desk/arrange", &arrange(Value::Null)).await;
    assert_eq!(reset.status, 200);
    assert_eq!(reset.json()["arrangement"], json!({}));
    let room = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert!(room["people"][0].get("arrangement").is_none());
    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn things_for_the_office_are_bought_and_moved_only_by_their_buyer_over_real_http() {
    use ai_bridge_office_server::catalog::Catalog;
    use ai_bridge_office_server::protocol::day_key;

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), None)
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let office = Arc::new(office);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000003";
    let today = day_key(jiff::Zoned::now().date());
    let presence = |user: &str, tokens: u64| {
        json!({
            "protocol": 1, "user": user, "name": user, "install": install, "state": "idle",
            "usage": { today.clone(): { "input": tokens, "output": 0 } }
        })
    };
    let first = post(address, "/v1/presence", &presence("ayse", 3_000_000))
        .await
        .json();
    assert_eq!(
        first["roomItems"],
        json!([]),
        "this server sells things for the office"
    );
    post(address, "/v1/presence", &presence("mehmet", 0)).await;

    let buy = |user: &str, item: &str, place: Value| json!({ "protocol": 1, "user": user, "install": install, "item": item, "place": place });
    let at = json!({ "x": 2.0, "z": 1.5, "turn": 0.5 });
    let bought = post(
        address,
        "/v1/room/buy",
        &buy("ayse", "seating.sofa", at.clone()),
    )
    .await;
    assert_eq!(
        bought.status,
        200,
        "{}",
        String::from_utf8_lossy(&bought.body)
    );
    let answer = bought.json();
    let id = answer["bought"].as_u64().unwrap();
    assert_eq!(
        answer["roomItems"],
        json!([{ "id": id, "item": "seating.sofa", "owner": "ayse", "place": at }])
    );
    // One percent of 80 million.
    assert_eq!(answer["shop"]["wallet"]["spent"], 800_000);

    let desk = post(
        address,
        "/v1/room/buy",
        &buy("ayse", "lamp.arm", at.clone()),
    )
    .await;
    assert_eq!(desk.status, 409);
    assert_eq!(desk.json()["code"], "wrongArea");
    let poor = post(
        address,
        "/v1/room/buy",
        &buy("mehmet", "fun.arcade", at.clone()),
    )
    .await;
    assert_eq!(poor.status, 409);
    assert_eq!(poor.json()["code"], "notEnough");
    let outside = post(
        address,
        "/v1/room/buy",
        &buy("ayse", "fun.arcade", json!({ "x": 9, "z": 0, "turn": 0 })),
    )
    .await;
    assert_eq!(outside.status, 400);
    assert!(outside.json()["error"]
        .as_str()
        .unwrap()
        .starts_with("place.x"));

    // Everyone sees it; only its buyer moves it.
    let room = post(address, "/v1/presence", &presence("mehmet", 0))
        .await
        .json();
    assert_eq!(room["roomItems"][0]["owner"], "ayse");
    let place = |user: &str, id: u64, place: Value| json!({ "protocol": 1, "user": user, "install": install, "id": id, "place": place });
    let moved_by_another = post(
        address,
        "/v1/room/place",
        &place("mehmet", id, json!({ "x": 0, "z": 0, "turn": 0 })),
    )
    .await;
    assert_eq!(moved_by_another.status, 409);
    assert_eq!(moved_by_another.json()["code"], "notYours");
    let unknown = post(
        address,
        "/v1/room/place",
        &place("ayse", id + 50, Value::Null),
    )
    .await;
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["code"], "unknownThing");
    let moved = post(
        address,
        "/v1/room/place",
        &place("ayse", id, json!({ "x": 4.5, "z": 3, "turn": -1 })),
    )
    .await;
    assert_eq!(moved.status, 200);
    assert_eq!(moved.json()["roomItems"][0]["place"]["x"], 4.5);
    assert!(moved.json().get("bought").is_none());

    // Put away: gone from everyone else's room, still the buyer's.
    let away = post(address, "/v1/room/place", &place("ayse", id, Value::Null)).await;
    assert_eq!(away.status, 200);
    assert!(away.json()["roomItems"][0]["place"].is_null());
    let room = post(address, "/v1/presence", &presence("mehmet", 0))
        .await
        .json();
    assert_eq!(room["roomItems"], json!([]));
    assert_eq!(get(address, "/v1/room/buy").await.status, 405);
    assert_eq!(get(address, "/v1/room/place").await.status, 405);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["roomItems"][0]["id"], id);
    assert_eq!(saved["roomItems"][0]["owner"], "ayse");
}

#[tokio::test]
async fn a_gift_goes_to_someone_at_their_desk_and_everyone_sees_it_over_real_http() {
    use ai_bridge_office_server::catalog::Catalog;
    use ai_bridge_office_server::protocol::day_key;

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), None)
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let office = Arc::new(office);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000004";
    let today = day_key(jiff::Zoned::now().date());
    let presence = |user: &str, tokens: u64| {
        json!({
            "protocol": 1, "user": user, "name": user, "install": install, "state": "idle",
            "usage": { today.clone(): { "input": tokens, "output": 0 } }
        })
    };
    let first = post(address, "/v1/presence", &presence("ayse", 3_000_000))
        .await
        .json();
    assert_eq!(first["gifts"], json!([]), "this server has gifts");
    post(address, "/v1/presence", &presence("mehmet", 0)).await;

    let gift = |user: &str, to: &str, item: &str| json!({ "protocol": 1, "user": user, "install": install, "to": to, "item": item });
    let sent = post(address, "/v1/gift", &gift("ayse", "Mehmet", "gift.tea")).await;
    assert_eq!(sent.status, 200, "{}", String::from_utf8_lossy(&sent.body));
    let answer = sent.json();
    let made = &answer["gift"];
    let start = made["start"].as_u64().unwrap();
    assert_eq!(
        *made,
        json!({ "id": 1, "item": "gift.tea", "from": "ayse", "to": "mehmet", "start": start, "lasts": 180 })
    );
    assert_eq!(answer["gifts"], json!([made]));
    // One percent of a million.
    assert_eq!(answer["shop"]["wallet"]["spent"], 10_000);
    assert_eq!(answer["protocol"], 1);

    // The one it is for and the one who sent it both see it.
    for user in ["mehmet", "ayse"] {
        let room = post(address, "/v1/presence", &presence(user, 0))
            .await
            .json();
        assert_eq!(room["gifts"], json!([made]), "{user}");
    }

    let again = post(address, "/v1/gift", &gift("ayse", "mehmet", "gift.simit")).await;
    assert_eq!(again.status, 409);
    assert_eq!(again.json()["code"], "alreadySent");
    assert!(again.json()["error"].is_string());
    let poor = post(address, "/v1/gift", &gift("mehmet", "ayse", "gift.tea")).await;
    assert_eq!(poor.status, 409);
    assert_eq!(poor.json()["code"], "notEnough");
    let nobody = post(address, "/v1/gift", &gift("ayse", "nobody", "gift.tea")).await;
    assert_eq!(nobody.status, 404);
    assert_eq!(nobody.json()["code"], "unknownPerson");
    let own = post(address, "/v1/gift", &gift("ayse", "ayse", "gift.tea")).await;
    assert_eq!(own.status, 409);
    assert_eq!(own.json()["code"], "selfGift");
    let desk = post(address, "/v1/gift", &gift("ayse", "mehmet", "lamp.arm")).await;
    assert_eq!(desk.status, 409);
    assert_eq!(desk.json()["code"], "wrongArea");
    let stranger = post(
        address,
        "/v1/gift",
        &json!({ "protocol": 1, "user": "ayse", "install": "other", "to": "mehmet", "item": "gift.tea" }),
    )
    .await;
    assert_eq!(stranger.status, 403);
    assert_eq!(stranger.json()["code"], "unknownInstall");
    let malformed = post(
        address,
        "/v1/gift",
        &json!({ "protocol": 1, "user": "ayse", "install": install, "to": "a b", "item": "gift.tea" }),
    )
    .await;
    assert_eq!(malformed.status, 400);
    assert!(malformed.json()["error"]
        .as_str()
        .unwrap()
        .starts_with("to:"));
    assert_eq!(get(address, "/v1/gift").await.status, 405);

    // A gift is never bought for oneself in the shop, nor put on.
    let bought = post(
        address,
        "/v1/shop/buy",
        &json!({ "protocol": 1, "user": "ayse", "install": install, "item": "gift.tea" }),
    )
    .await;
    assert_eq!(bought.json()["code"], "wrongArea");

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["gifts"][0], *made, "a gift under way is saved");
    assert_eq!(saved["nextGift"], 2);
}
