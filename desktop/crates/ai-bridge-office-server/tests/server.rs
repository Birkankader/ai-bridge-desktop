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
    assert!(
        saved["wallets"]["ayse"].get("copies").is_none(),
        "a wallet without copies is written as before them"
    );
    assert_eq!(saved["looks"]["ayse"]["body"], "woman");
}

#[tokio::test]
async fn a_desk_takes_copies_of_a_thing_over_real_http() {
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
    let presence = json!({
        "protocol": 1, "user": "ayse", "name": "Ayşe", "install": install,
        "state": "working", "usage": { today: { "input": 2_000_000, "output": 0 } }
    });
    let first = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(first["shop"]["copies"], json!({}));
    let buy = |fields: Value| {
        let mut body =
            json!({ "protocol": 1, "user": "ayse", "install": install, "item": "lamp.arm" });
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    };
    let bought = post(address, "/v1/shop/buy", &buy(json!({}))).await;
    assert_eq!(bought.status, 200);
    // An app from before copies names no slot: a second one is still `owned`.
    let again = post(address, "/v1/shop/buy", &buy(json!({}))).await;
    assert_eq!(again.status, 409);
    assert_eq!(again.json()["code"], "owned");

    let place = json!({ "x": -0.5, "z": 0.1, "turn": 0.25 });
    let copy = post(
        address,
        "/v1/shop/buy",
        &buy(json!({ "slot": "lamp.2", "place": place })),
    )
    .await;
    assert_eq!(copy.status, 200, "{}", String::from_utf8_lossy(&copy.body));
    let shop = &copy.json()["shop"];
    assert_eq!(shop["owned"], json!(["lamp.arm"]));
    assert_eq!(shop["copies"], json!({ "lamp.arm": 1 }));
    assert_eq!(
        shop["equipped"],
        json!({ "lamp": "lamp.arm", "lamp.2": "lamp.arm" })
    );
    let room = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(room["people"][0]["desk"]["lamp.2"], "lamp.arm");
    assert_eq!(room["arrangement"]["lamp.2"], place);
    assert_eq!(room["people"][0]["arrangement"]["lamp.2"], place);

    for (fields, status, code) in [
        (json!({ "slot": "plant.2" }), 409, Some("wrongSlot")),
        (json!({ "slot": "chair.2" }), 404, Some("unknownSlot")),
        (json!({ "place": place }), 400, None),
        (
            json!({ "slot": "lamp.3", "place": { "x": 2, "z": 0, "turn": 0 } }),
            400,
            None,
        ),
        (
            json!({ "item": "top.hoodie", "slot": "top", "place": place }),
            400,
            None,
        ),
    ] {
        let refused = post(address, "/v1/shop/buy", &buy(fields.clone())).await;
        assert_eq!(refused.status, status, "{fields}");
        assert_eq!(refused.json()["code"].as_str(), code, "{fields}");
    }
    for n in 3..=9 {
        let slot = format!("lamp.{n}");
        let copy = post(address, "/v1/shop/buy", &buy(json!({ "slot": slot }))).await;
        assert_eq!(copy.status, 200, "{slot}");
    }
    let tenth = post(address, "/v1/shop/buy", &buy(json!({ "slot": "lamp.9" }))).await;
    assert_eq!(tenth.status, 409);
    assert_eq!(tenth.json()["code"], "tooManyCopies");

    // Equipping a copy slot takes no more than are owned; taking it off forgets its place.
    let equip = |fields: Value| {
        let mut body = json!({ "protocol": 1, "user": "ayse", "install": install });
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    };
    let not_bought = post(
        address,
        "/v1/shop/equip",
        &equip(json!({ "slot": "lamp.2", "item": "lamp.globe" })),
    )
    .await;
    assert_eq!(not_bought.json()["code"], "notOwned");
    let off = post(
        address,
        "/v1/shop/equip",
        &equip(json!({ "slot": "lamp.2", "item": null })),
    )
    .await;
    assert_eq!(off.status, 200);
    assert!(off.json()["shop"]["equipped"].get("lamp.2").is_none());
    let room = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(room["arrangement"], json!({}));
    let moved = post(
        address,
        "/v1/shop/equip",
        &equip(json!({ "slot": "lamp.2", "item": "lamp.arm", "place": place })),
    )
    .await;
    assert_eq!(
        moved.status,
        200,
        "{}",
        String::from_utf8_lossy(&moved.body)
    );
    let room = post(address, "/v1/presence", &presence).await.json();
    assert_eq!(room["arrangement"]["lamp.2"], place);
    let no_place = post(
        address,
        "/v1/shop/equip",
        &equip(json!({ "slot": "lamp.2", "item": null, "place": place })),
    )
    .await;
    assert_eq!(no_place.status, 400);

    // The admin's overview counts every copy.
    let admin = get(address, "/admin.json").await.json();
    assert_eq!(admin["people"][0]["owned"], 9);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.path().join("office.json")).unwrap()).unwrap();
    assert_eq!(saved["wallets"]["ayse"]["copies"], json!({ "lamp.arm": 8 }));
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
async fn things_for_the_office_are_bought_moved_by_anyone_and_put_away_by_their_buyer_over_real_http(
) {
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

    // Everyone sees it, and anyone may move it; only its buyer puts it away.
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
    assert_eq!(moved_by_another.status, 200);
    assert_eq!(moved_by_another.json()["roomItems"][0]["place"]["x"], 0.0);
    let taken_by_another = post(address, "/v1/room/place", &place("mehmet", id, Value::Null)).await;
    assert_eq!(taken_by_another.status, 409);
    assert_eq!(taken_by_another.json()["code"], "notYours");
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
async fn a_song_put_on_for_a_coin_plays_for_everyone_over_real_http() {
    use ai_bridge_office_server::catalog::Catalog;
    use ai_bridge_office_server::protocol::day_key;

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), None)
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(Arc::new(office), listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000006";
    let today = day_key(jiff::Zoned::now().date());
    let presence = |user: &str, tokens: u64| {
        json!({
            "protocol": 1, "user": user, "name": user, "install": install, "state": "idle",
            "usage": { today.clone(): { "input": tokens, "output": 0 } }
        })
    };
    let ask = |user: &str, song: &str| json!({ "protocol": 1, "user": user, "install": install, "song": song });
    let first = post(address, "/v1/presence", &presence("ayse", 25_000))
        .await
        .json();
    post(address, "/v1/presence", &presence("mehmet", 0)).await;
    let box_ = &first["music"];
    assert_eq!(box_["coinPrice"], 20_000, "one percent of two million");
    assert_eq!((&box_["coins"], &box_["plays"]), (&json!(0), &json!([])));
    let song = box_["songs"][0].clone();
    let id = song["id"].as_str().unwrap().to_owned();
    // What an app needs to play it by itself: this server never reaches the internet.
    assert_eq!(song["video"].as_str().unwrap().len(), 11);

    let without = post(address, "/v1/music/play", &ask("ayse", &id)).await;
    assert_eq!(without.status, 409);
    assert_eq!(without.json()["code"], "noCoin");
    let bought = post(address, "/v1/music/coin", &ask("ayse", &id)).await;
    assert_eq!(
        bought.status,
        200,
        "{}",
        String::from_utf8_lossy(&bought.body)
    );
    assert_eq!(bought.json()["music"]["coins"], 1);
    assert_eq!(bought.json()["shop"]["wallet"]["balance"], 5_000);
    let poor = post(address, "/v1/music/coin", &ask("ayse", &id)).await;
    assert_eq!(
        (poor.status, &poor.json()["code"]),
        (409, &json!("notEnough"))
    );
    let unknown = post(address, "/v1/music/play", &ask("ayse", "no.song")).await;
    assert_eq!(
        (unknown.status, &unknown.json()["code"]),
        (404, &json!("unknownSong"))
    );

    // Someone else's app waits on the chat and is told to ask for the room as soon as the song is on.
    let wait = |after: Value| json!({ "protocol": 1, "user": "mehmet", "install": install, "after": after });
    let from = post(address, "/v1/chat/wait", &wait(Value::Null))
        .await
        .json();
    let held = tokio::spawn({
        let body = wait(from["newest"].clone());
        async move { post(address, "/v1/chat/wait", &body).await.json() }
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let played = post(address, "/v1/music/play", &ask("ayse", &id)).await;
    let told = tokio::time::timeout(std::time::Duration::from_secs(5), held)
        .await
        .expect("the wait is answered at once")
        .unwrap();
    assert_eq!(
        (&told["room"], &told["messages"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(
        played.status,
        200,
        "{}",
        String::from_utf8_lossy(&played.body)
    );
    let played = played.json();
    assert_eq!(played["music"]["coins"], 0);
    let plays = &played["music"]["plays"];
    let start = plays[0]["start"].as_u64().unwrap();
    assert_eq!(
        *plays,
        json!([{ "id": 1, "song": id, "by": "ayse", "start": start, "seconds": song["seconds"] }])
    );
    let heard = post(address, "/v1/presence", &presence("mehmet", 0))
        .await
        .json();
    assert_eq!(
        heard["music"]["plays"], *plays,
        "the same moment for everyone"
    );
    assert!(start > heard["now"].as_u64().unwrap() - 60_000);

    let _ = stop.send(());
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn two_people_play_foosball_over_real_http() {
    use ai_bridge_office_server::catalog::Catalog;
    use ai_bridge_office_server::protocol::day_key;

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), None)
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(Arc::new(office), listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000007";
    let today = day_key(jiff::Zoned::now().date());
    let presence = |user: &str, tokens: u64| {
        json!({
            "protocol": 1, "user": user, "name": user, "install": install, "state": "idle",
            "usage": { today.clone(): { "input": tokens, "output": 0 } }
        })
    };
    let ask = |user: &str, fields: Value| {
        let mut body = json!({ "protocol": 1, "user": user, "install": install });
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    };
    // A table costs 1,300,000 at one percent, a coin 20,000.
    post(address, "/v1/presence", &presence("ayse", 2_000_000)).await;
    post(address, "/v1/presence", &presence("mehmet", 0)).await;
    let place = json!({ "x": 2.0, "z": 2.0, "turn": 0 });
    let bought = post(
        address,
        "/v1/room/buy",
        &ask("ayse", json!({ "item": "fun.foosball", "place": place })),
    )
    .await
    .json();
    let table = bought["bought"].as_u64().unwrap();
    let start = ask("ayse", json!({ "table": table, "to": "mehmet" }));
    let without = post(address, "/v1/foosball/start", &start).await;
    assert_eq!(
        (without.status, &without.json()["code"]),
        (409, &json!("noCoin"))
    );
    let coin = post(address, "/v1/music/coin", &ask("ayse", json!({})))
        .await
        .json();
    assert_eq!(
        (&coin["music"]["coins"], &coin["foosball"]["coins"]),
        (&json!(1), &json!(1)),
        "one wallet of coins for both"
    );
    let invited = post(address, "/v1/foosball/start", &start).await.json();
    let id = invited["match"]["id"].as_u64().unwrap();
    let seen = post(address, "/v1/presence", &presence("mehmet", 0))
        .await
        .json();
    assert_eq!(seen["foosball"]["matches"][0], invited["match"]);
    assert_eq!(seen["foosball"]["matches"][0]["stage"], "invited");
    let named = json!({ "match": id });
    let yes = post(
        address,
        "/v1/foosball/accept",
        &ask("mehmet", named.clone()),
    )
    .await
    .json();
    assert_eq!(yes["match"]["stage"], "playing");

    let frame = ask(
        "ayse",
        json!({ "match": id, "frame": [0.25, -1], "score": [1, 0] }),
    );
    post(address, "/v1/foosball/frame", &frame).await;
    let got = post(address, "/v1/foosball/frame", &ask("mehmet", named.clone()))
        .await
        .json();
    assert_eq!(
        (&got["frame"], &got["seq"]),
        (&json!([0.25, -1.0]), &json!(1))
    );
    assert_eq!(got["match"]["score"], json!([1, 0]));
    let left = post(address, "/v1/foosball/leave", &ask("mehmet", named))
        .await
        .json();
    assert_eq!(
        (&left["match"]["end"], &left["match"]["winner"]),
        (&json!("left"), &json!("ayse"))
    );
    assert_eq!(
        left["foosball"]["wins"],
        json!([{ "id": "ayse", "wins": 1 }])
    );

    let _ = stop.send(());
    server.await.unwrap().unwrap();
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
    // Half its price went to the one it is for.
    assert_eq!(
        *made,
        json!({
            "id": 1, "item": "gift.tea", "from": "ayse", "to": "mehmet", "start": start, "lasts": 180,
            "tokens": 5_000,
        })
    );
    assert_eq!(answer["gifts"], json!([made]));
    // One percent of a million, all of it paid by the one who sent it.
    assert_eq!(answer["shop"]["wallet"]["spent"], 10_000);
    assert_eq!(answer["shop"]["wallet"]["received"], 0);
    assert_eq!(answer["protocol"], 1);

    // The one it is for and the one who sent it both see it.
    for user in ["mehmet", "ayse"] {
        let room = post(address, "/v1/presence", &presence(user, 0))
            .await
            .json();
        assert_eq!(room["gifts"], json!([made]), "{user}");
        if user == "mehmet" {
            assert_eq!(
                room["shop"]["wallet"],
                json!({ "earned": 0, "spent": 0, "balance": 5_000, "received": 5_000 })
            );
            // Never usage: nothing of it counted today.
            assert_eq!(room["shop"]["fairPlay"]["today"], 0);
        }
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
    assert_eq!(saved["wallets"]["mehmet"]["received"], 5_000);
    assert!(saved["wallets"]["ayse"].get("received").is_none());
}

#[tokio::test]
async fn snowmen_are_built_only_in_the_new_years_room_and_never_saved_over_real_http() {
    use ai_bridge_office_server::scene::{Scene, ThemeChoice};

    let data = tempfile::tempdir().unwrap();
    let office = Arc::new(Office::open(data.path(), None).unwrap());
    office.state().set_scene(
        Scene {
            theme: ThemeChoice::NewYear,
            ..Scene::default()
        },
        1,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(Arc::clone(&office), listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000005";
    let presence = |user: &str| json!({ "protocol": 1, "user": user, "name": user, "install": install, "state": "idle", "usage": {} });
    let first = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert_eq!(first["theme"], "newyear");
    assert_eq!(first["snowmen"], json!([]), "snow, and nothing built yet");
    assert_eq!(first["plow"], json!({}), "the plough was never sent out");
    post(address, "/v1/presence", &presence("mehmet")).await;

    let snowman = |user: &str, fields: Value| {
        let mut body = json!({ "protocol": 1, "user": user, "install": install });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    let rolled = post(
        address,
        "/v1/snowman",
        &snowman(
            "ayse",
            json!({ "action": "roll", "x": 3.123, "z": 0.844, "r": 0.3004 }),
        ),
    )
    .await;
    assert_eq!(
        rolled.status,
        200,
        "{}",
        String::from_utf8_lossy(&rolled.body)
    );
    let sent = post(
        address,
        "/v1/snowman",
        &snowman("mehmet", json!({ "action": "plow" })),
    )
    .await
    .json();
    assert_eq!(sent["plow"]["by"], "mehmet");
    assert!(sent["plow"]["start"].as_u64().is_some());
    let busy = post(
        address,
        "/v1/snowman",
        &snowman("ayse", json!({ "action": "plow" })),
    )
    .await;
    assert_eq!(
        (busy.status, busy.json()["code"].clone()),
        (409, json!("plowBusy"))
    );
    let answer = rolled.json();
    assert_eq!(answer["protocol"], 1);
    let at = answer["snowmen"][0]["at"].as_u64().unwrap();
    assert_eq!(
        answer["snowmen"],
        json!([{
            "id": 1, "x": 3.12, "z": 0.84, "balls": [{ "r": 0.3, "x": 3.12, "z": 0.84 }],
            "parts": [], "by": "ayse", "at": at,
        }])
    );
    post(
        address,
        "/v1/snowman",
        &snowman(
            "mehmet",
            json!({ "action": "roll", "x": 5, "z": 1, "r": 0.2 }),
        ),
    )
    .await;
    // Anyone stacks and dresses anyone's.
    for fields in [
        json!({ "action": "decorate", "id": 2, "part": "scarf", "on": true }),
        json!({ "action": "decorate", "id": 2, "part": "eyes", "on": true }),
        json!({ "action": "stack", "id": 2, "onto": 1 }),
        json!({ "action": "move", "id": 1, "x": 4, "z": 2 }),
    ] {
        let reply = post(address, "/v1/snowman", &snowman("mehmet", fields.clone())).await;
        assert_eq!(
            reply.status,
            200,
            "{fields}: {}",
            String::from_utf8_lossy(&reply.body)
        );
    }
    let room = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    let built = &room["snowmen"];
    assert_eq!(built.as_array().unwrap().len(), 1);
    assert_eq!(built[0]["id"], 1);
    assert_eq!(
        (built[0]["x"].clone(), built[0]["z"].clone()),
        (json!(4.0), json!(2.0))
    );
    assert_eq!(built[0]["by"], "ayse");
    assert_eq!(built[0]["parts"], json!(["eyes", "scarf"]));
    assert_eq!(
        built[0]["balls"],
        json!([{ "r": 0.3, "x": 3.12, "z": 0.84 }, { "r": 0.2, "x": 5.0, "z": 1.0 }])
    );

    // The refusals and their statuses.
    for (fields, status, code) in [
        (
            json!({ "action": "move", "id": 2, "x": 1, "z": 1 }),
            404,
            "unknownSnowman",
        ),
        (
            json!({ "action": "decorate", "id": 9, "part": "hat", "on": true }),
            404,
            "unknownSnowman",
        ),
    ] {
        let reply = post(address, "/v1/snowman", &snowman("ayse", fields)).await;
        assert_eq!(reply.status, status);
        assert_eq!(reply.json()["code"], code);
        assert!(reply.json()["error"].is_string());
    }
    post(
        address,
        "/v1/snowman",
        &snowman(
            "ayse",
            json!({ "action": "roll", "x": 1, "z": 1, "r": 0.1 }),
        ),
    )
    .await;
    post(
        address,
        "/v1/snowman",
        &snowman(
            "ayse",
            json!({ "action": "roll", "x": 2, "z": 1, "r": 0.1 }),
        ),
    )
    .await;
    post(
        address,
        "/v1/snowman",
        &snowman("ayse", json!({ "action": "stack", "id": 3, "onto": 4 })),
    )
    .await;
    let tall = post(
        address,
        "/v1/snowman",
        &snowman("ayse", json!({ "action": "stack", "id": 4, "onto": 1 })),
    )
    .await;
    assert_eq!(tall.status, 409);
    assert_eq!(tall.json()["code"], "tooTall");
    let stranger = post(
        address,
        "/v1/snowman",
        &json!({ "protocol": 1, "user": "ayse", "install": "other", "action": "roll", "x": 1, "z": 1, "r": 0.1 }),
    )
    .await;
    assert_eq!(stranger.status, 403);
    assert_eq!(stranger.json()["code"], "unknownInstall");
    let malformed = post(
        address,
        "/v1/snowman",
        &snowman(
            "ayse",
            json!({ "action": "roll", "x": 41, "z": 1, "r": 0.1 }),
        ),
    )
    .await;
    assert_eq!(malformed.status, 400);
    assert!(malformed.json()["error"]
        .as_str()
        .unwrap()
        .starts_with("x:"));
    assert!(malformed.json().get("code").is_none());
    assert_eq!(get(address, "/v1/snowman").await.status, 405);

    // The season over: the snow melts, the presence has no `snowmen`, and nothing is built.
    office.state().set_scene(
        Scene {
            theme: ThemeChoice::Off,
            ..Scene::default()
        },
        2,
    );
    let spring = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert!(spring.get("theme").is_none());
    assert!(spring.get("snowmen").is_none(), "{spring}");
    let refused = post(
        address,
        "/v1/snowman",
        &snowman(
            "ayse",
            json!({ "action": "roll", "x": 1, "z": 1, "r": 0.1 }),
        ),
    )
    .await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.json()["code"], "noSnow");
    office.state().set_scene(
        Scene {
            theme: ThemeChoice::NewYear,
            ..Scene::default()
        },
        3,
    );
    let again = post(address, "/v1/presence", &presence("ayse"))
        .await
        .json();
    assert_eq!(
        again["snowmen"],
        json!([]),
        "melted, not kept for the next winter"
    );

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved = std::fs::read_to_string(data.path().join("office.json")).unwrap();
    assert!(!saved.contains("snowm"), "never on disk: {saved}");
}

#[tokio::test]
async fn who_walks_about_is_told_and_carries_a_lamp_that_anyone_switches() {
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

    let install = "5f1c2a90-0000-4000-8000-000000000006";
    let today = day_key(jiff::Zoned::now().date());
    let presence = |user: &str, tokens: u64| {
        json!({
            "protocol": 1, "user": user, "name": user, "install": install, "state": "idle",
            "usage": { today.clone(): { "input": tokens, "output": 0 } }
        })
    };
    for user in ["ayse", "mehmet"] {
        let seen = post(address, "/v1/presence", &presence(user, 5_000_000))
            .await
            .json();
        assert_eq!(seen["roam"], json!({ "roamers": [], "carry": true }));
    }
    let asks = |user: &str, fields: Value| {
        let mut body = json!({ "protocol": 1, "user": user, "install": install });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    let bought = post(
        address,
        "/v1/room/buy",
        &asks(
            "ayse",
            json!({ "item": "lighting.floorlamp", "place": { "x": 1, "z": 1, "turn": 0 } }),
        ),
    )
    .await;
    assert_eq!(bought.status, 200, "{}", bought.json());
    let lamp = bought.json()["bought"].as_u64().unwrap();

    let pose = json!({ "x": 2, "z": 3, "heading": 1, "carry": lamp });
    let walks = post(
        address,
        "/v1/roam",
        &asks("mehmet", json!({ "tab": "m", "start": true, "pose": pose })),
    )
    .await;
    assert_eq!(walks.status, 200);
    assert!(walks.json().get("taken").is_none());
    let watched = post(address, "/v1/roam", &asks("ayse", json!({ "tab": "a" })))
        .await
        .json();
    assert_eq!(watched["roamers"][0]["id"], "mehmet");
    assert_eq!(watched["roamers"][0]["carry"], lamp);
    let room = post(address, "/v1/presence", &presence("ayse", 5_000_000))
        .await
        .json();
    assert_eq!(room["roam"]["roamers"], watched["roamers"]);

    // In mehmet's hands it is moved by nobody else, its buyer included.
    let to = json!({ "id": lamp, "place": { "x": 2, "z": 2, "turn": 0 } });
    let taken = post(address, "/v1/room/place", &asks("ayse", to.clone())).await;
    assert_eq!(
        (taken.status, taken.json()["code"].clone()),
        (409, json!("carried"))
    );
    let put = post(address, "/v1/room/place", &asks("mehmet", to)).await;
    assert_eq!(put.status, 200);

    let off = post(
        address,
        "/v1/room/switch",
        &asks("mehmet", json!({ "id": lamp, "on": false })),
    )
    .await;
    assert_eq!(off.status, 200);
    assert_eq!(off.json()["roomItems"][0]["off"], true);
    assert_eq!(off.json()["roomItems"][0]["owner"], "ayse");

    let ended = post(
        address,
        "/v1/roam",
        &asks("mehmet", json!({ "tab": "m", "end": true })),
    )
    .await;
    assert_eq!(ended.json()["roamers"], json!([]));
    let stranger = post(address, "/v1/roam", &asks("zeynep", json!({ "tab": "z" }))).await;
    assert_eq!(
        (stranger.status, stranger.json()["code"].clone()),
        (403, json!("unknownInstall"))
    );
    let wrong = post(address, "/v1/roam", &asks("ayse", json!({}))).await;
    assert_eq!(wrong.status, 400);
    assert_eq!(get(address, "/v1/roam").await.status, 405);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    let saved = std::fs::read_to_string(data.path().join("office.json")).unwrap();
    assert!(!saved.contains("heading"), "no walk on disk: {saved}");
}

/// Everyone has the same room: whatever one person does, the others' apps, which wait on the chat, are
/// told to ask for the room at once, and it is there when they do.
#[tokio::test]
async fn what_someone_does_reaches_everyone_else_at_once() {
    use ai_bridge_office_server::catalog::Catalog;
    use ai_bridge_office_server::protocol::day_key;
    use ai_bridge_office_server::scene::{Scene, ThemeChoice};

    let data = tempfile::tempdir().unwrap();
    let office = Office::open(data.path(), None)
        .unwrap()
        .with_catalog(Catalog::built_in(1));
    let office = Arc::new(office);
    office.state().set_scene(
        Scene {
            theme: ThemeChoice::NewYear,
            ..Scene::default()
        },
        1,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(office, listener, async {
        let _ = stopped.await;
    }));

    let install = "5f1c2a90-0000-4000-8000-000000000007";
    let today = day_key(jiff::Zoned::now().date());
    let ask = |user: &str, fields: Value| {
        let mut body = json!({ "protocol": 1, "user": user, "install": install });
        for (key, value) in fields.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    let here = |user: &str, state: &str| {
        let used = json!({ &today: { "input": 900_000_000, "output": 0 } });
        ask(
            user,
            json!({ "name": user, "state": state, "usage": used, "active": true }),
        )
    };
    post(address, "/v1/presence", &here("mehmet", "idle")).await;
    post(address, "/v1/presence", &here("ayse", "idle")).await;

    let pose = |z: f64| {
        json!({ "tab": "t1", "pose": { "x": 3.0, "z": z, "heading": 0.0,
            "doing": { "kind": "roll", "target": "ball.200" } } })
    };
    let acts = [
        ("/v1/presence", here("ayse", "working")),
        ("/v1/presence", here("zeynep", "idle")),
        (
            "/v1/look",
            ask("ayse", json!({ "look": { "body": "woman" } })),
        ),
        (
            "/v1/shop/buy",
            ask("ayse", json!({ "item": "plant.cactus" })),
        ),
        (
            "/v1/snowman",
            ask(
                "ayse",
                json!({ "action": "roll", "x": 4.0, "z": 5.0, "r": 0.2 }),
            ),
        ),
        ("/v1/snowman", ask("ayse", json!({ "action": "plow" }))),
        ("/v1/roam", ask("ayse", pose(3.0))),
        (
            "/v1/gift",
            ask("mehmet", json!({ "item": "gift.tea", "to": "zeynep" })),
        ),
        ("/v1/leave", ask("zeynep", json!({}))),
    ];
    for (path, body) in acts {
        let from = post(
            address,
            "/v1/chat/wait",
            &ask("mehmet", json!({ "after": null })),
        )
        .await
        .json();
        let held = tokio::spawn({
            let body = ask("mehmet", json!({ "after": from["newest"] }));
            async move { post(address, "/v1/chat/wait", &body).await.json() }
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let done = post(address, path, &body).await;
        assert_eq!(
            done.status,
            200,
            "{path}: {}",
            String::from_utf8_lossy(&done.body)
        );
        let told = tokio::time::timeout(std::time::Duration::from_secs(5), held)
            .await
            .unwrap_or_else(|_| panic!("nobody was told of {path} {body}"))
            .unwrap();
        assert_eq!(told["room"], true, "{path} {body}");
    }
    post(address, "/v1/roam", &ask("ayse", pose(3.5))).await;

    let room = post(address, "/v1/presence", &here("mehmet", "idle"))
        .await
        .json();
    let row = |id: &str| {
        room["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .cloned()
    };
    let ayse = row("ayse").expect("ayse is in the room");
    assert_eq!(ayse["state"], "working");
    assert_eq!(ayse["look"]["body"], "woman");
    assert_eq!(room["snowmen"].as_array().map(Vec::len), Some(1));
    assert_eq!(room["plow"]["by"], "ayse");
    // Where the ball went before mehmet asked, for a page that was not open then.
    let trail = room["plow"]["trail"].as_array().unwrap();
    assert_eq!(trail.len(), 2, "{trail:?}");
    assert_eq!(
        trail[0].as_array().unwrap()[..3],
        [json!(300), json!(337), json!(20)]
    );
    // The same answer again changes nothing, so apps do not wake each other for ever.
    let from = post(
        address,
        "/v1/chat/wait",
        &ask("ayse", json!({ "after": null })),
    )
    .await
    .json();
    post(address, "/v1/presence", &here("mehmet", "idle")).await;
    let after = post(
        address,
        "/v1/chat/wait",
        &ask("ayse", json!({ "after": null })),
    )
    .await
    .json();
    assert_eq!(from["newest"], after["newest"]);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
}
