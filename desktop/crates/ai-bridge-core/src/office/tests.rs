use super::*;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// A stand-in office server: records each request's path and body, and answers by path. Its shop
/// sells `deco.duck` and nothing else, and puts anything owned on the desk.
struct FakeServer {
    url: String,
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

impl FakeServer {
    async fn start(answer: Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let record = Arc::clone(&seen);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let record = Arc::clone(&record);
                let answer = answer.clone();
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let mut buffer = [0u8; 4096];
                    let (head_end, length) = loop {
                        let n = socket.read(&mut buffer).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        bytes.extend_from_slice(&buffer[..n]);
                        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                            let length = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            break (end + 4, length);
                        }
                    };
                    while bytes.len() < head_end + length {
                        let n = socket.read(&mut buffer).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        bytes.extend_from_slice(&buffer[..n]);
                    }
                    let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
                    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let body: Value =
                        serde_json::from_slice(&bytes[head_end..]).unwrap_or(Value::Null);
                    record.lock().unwrap().push((path.clone(), body));
                    let asked = record.lock().unwrap().last().unwrap().1.clone();
                    let (status, text) = match path.as_str() {
                        "/v1/leave" => (200, json!({"protocol": 1})),
                        "/v1/shop/buy" if asked["item"] == "deco.duck" => {
                            (200, json!({"protocol": 1, "shop": duck_shop(true)}))
                        }
                        "/v1/shop/buy" => (
                            409,
                            json!({"protocol": 1, "error": "not enough tokens to spend", "code": "notEnough"}),
                        ),
                        "/v1/shop/equip" => (200, json!({"protocol": 1, "shop": duck_shop(false)})),
                        "/v1/shop/broken" => (500, json!({"protocol": 1, "error": "boom"})),
                        "/v1/look" if asked["install"] == "gone" => (
                            403,
                            json!({"protocol": 1, "error": "not in the room", "code": "unknownInstall"}),
                        ),
                        "/v1/look" => (200, json!({"protocol": 1, "look": asked["look"]})),
                        "/v1/desk/arrange" if asked["arrangement"].get("chair").is_some() => (
                            404,
                            json!({"protocol": 1, "error": "no such slot in this server's shop", "code": "unknownSlot"}),
                        ),
                        "/v1/desk/arrange" => (
                            200,
                            json!({"protocol": 1, "arrangement": asked["arrangement"]}),
                        ),
                        "/v1/room/buy" if asked["item"] == "fun.arcade" => (
                            200,
                            json!({
                                "protocol": 1, "shop": duck_shop(true), "bought": 3,
                                "roomItems": [{"id": 3, "item": "fun.arcade", "owner": asked["user"], "place": asked["place"]}],
                            }),
                        ),
                        "/v1/room/buy" => (
                            409,
                            json!({"protocol": 1, "error": "the office holds as many things as it can", "code": "roomFull"}),
                        ),
                        "/v1/room/place" if asked["id"] == 9 => (
                            409,
                            json!({"protocol": 1, "error": "only the one who bought it may move it", "code": "notYours"}),
                        ),
                        "/v1/room/place" => (
                            200,
                            json!({
                                "protocol": 1, "shop": duck_shop(true),
                                "roomItems": [{"id": asked["id"], "item": "fun.arcade", "owner": asked["user"], "place": asked["place"]}],
                            }),
                        ),
                        _ => (200, answer),
                    };
                    let text = text.to_string();
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                        text.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        Self { url, seen }
    }

    fn seen(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }
}

/// The fake server's shop: the duck owned, and on the desk when `worn`.
fn duck_shop(worn: bool) -> Value {
    json!({
        "items": [{"id": "deco.duck", "slot": "deco", "price": 4}],
        "wallet": {"earned": 10, "spent": 4, "balance": 6},
        "owned": ["deco.duck"],
        "equipped": if worn { json!({"deco": "deco.duck"}) } else { json!({}) },
        "creditDays": 31,
    })
}

fn office_in(dir: &std::path::Path) -> Office {
    Office::new(&Paths::new(dir), "9.9.9")
}

fn data_dir(dir: &std::path::Path) -> PathBuf {
    let data = dir.join(".ai-bridge");
    std::fs::create_dir_all(&data).unwrap();
    data
}

fn room() -> Value {
    json!({
        "protocol": 1,
        "now": 1_765_190_000_000u64,
        "every": 20,
        "people": [
            {"id": "ayse", "name": "Ayşe", "state": "offline", "since": 1, "extra": {"kept": true}},
        ],
        "leaderboard": {
            "asOf": "2026-12-07",
            "computedAt": 5,
            "periods": {"day": [{"rank": 1, "tokens": 10}], "week": [], "month": []},
        },
    })
}

#[test]
fn with_no_file_it_is_on_and_without_a_built_in_address_there_is_no_server() {
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let view = office.view();
    assert_eq!(view["enabled"], true);
    assert_eq!(view["informed"], false);
    assert_eq!(view["customUrl"], Value::Null);
    assert_eq!(view["url"], BUILT_IN_URL);
    // The address is a constant that a build may fill in, so the test holds for both.
    #[allow(clippy::const_is_empty)]
    let expected = if BUILT_IN_URL.is_empty() {
        "noServer"
    } else {
        "connecting"
    };
    assert_eq!(view["status"]["phase"], expected);
    assert_eq!(view["me"]["state"], "idle");
    assert!(view["people"].as_array().unwrap().is_empty());
    assert!(!dir.path().join(".ai-bridge").join(FILE_NAME).exists());
}

#[test]
fn a_file_that_cannot_be_read_means_off_until_the_user_changes_something() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_dir(dir.path());
    std::fs::write(data.join(FILE_NAME), b"{\"enabled\": \"yes\"}").unwrap();
    let office = office_in(dir.path());
    let view = office.view();
    assert_eq!(view["enabled"], false);
    assert!(view["notice"].as_str().unwrap().contains("office.json"));
    assert_eq!(view["status"]["phase"], "off");

    office
        .update(OfficeUpdate {
            enabled: Some(true),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(
        std::fs::read(data.join(format!("{FILE_NAME}.bad"))).unwrap(),
        b"{\"enabled\": \"yes\"}"
    );
    let view = office.view();
    assert_eq!(view["enabled"], true);
    assert_eq!(view["notice"], Value::Null);
}

#[test]
fn an_address_must_be_a_plain_http_address() {
    assert_eq!(normalize_url("  "), Ok(None));
    assert_eq!(
        normalize_url("http://office.local:7420/"),
        Ok(Some("http://office.local:7420".into()))
    );
    assert_eq!(
        normalize_url("https://intra.example/office"),
        Ok(Some("https://intra.example/office".into()))
    );
    for bad in [
        "office.local:7420",
        "ftp://office",
        "http://user:pw@office",
        "http://office/?a=1",
        "http://office/#x",
        "not a url",
    ] {
        assert!(normalize_url(bad).is_err(), "{bad} was taken");
    }
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    assert!(office
        .update(OfficeUpdate {
            url: Some("ftp://x".into()),
            ..OfficeUpdate::default()
        })
        .is_err());
}

#[test]
fn the_notice_is_remembered_once_and_turning_on_again_drops_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let data = data_dir(dir.path());
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            informed: true,
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["enabled"], false);
    let at = saved["informedAt"].as_u64().unwrap();
    office
        .update(OfficeUpdate {
            informed: true,
            enabled: Some(true),
            ..OfficeUpdate::default()
        })
        .unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.join(FILE_NAME)).unwrap()).unwrap();
    assert!(saved.get("enabled").is_none(), "absent means on");
    assert_eq!(saved["informedAt"].as_u64(), Some(at));
    assert_eq!(office.view()["informed"], true);
}

#[tokio::test]
async fn a_presence_says_who_and_what_and_the_answer_comes_through_as_the_server_sent_it() {
    let server = FakeServer::start(room()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    let wait = office.beat(true).await;
    assert_eq!(wait, Duration::from_secs(20), "the server's `every`");

    let seen = server.seen();
    assert_eq!(seen.len(), 1);
    let (path, body) = &seen[0];
    assert_eq!(path, "/v1/presence");
    assert_eq!(body["protocol"], 1);
    assert_eq!(body["state"], "working");
    assert_eq!(body["app"], "9.9.9");
    assert_eq!(body["user"], json!(office.id));
    assert!(body["usage"].is_object());
    let install = body["install"].as_str().unwrap().to_owned();
    assert!(install_ok(&install));
    // Only these keys: nothing about chats, files or models.
    let mut keys: Vec<&str> = body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["app", "install", "name", "protocol", "state", "usage", "user"]
    );

    let view = office.view();
    assert_eq!(view["status"]["phase"], "connected");
    assert_eq!(view["people"], room()["people"]);
    assert_eq!(view["leaderboard"], room()["leaderboard"]);
    assert_eq!(view["shop"], Value::Null, "a server from before the shop");
    assert_eq!(view["serverNow"], 1_765_190_000_000u64);
    assert_eq!(view["me"]["state"], "working");
    // The fake server's clock stands still in the past: it is that far behind this computer's.
    let behind = 1_765_190_000_000i64 - i64::try_from(crate::protocol::now_ms()).unwrap();
    let offset = view["clockOffset"].as_i64().unwrap();
    assert!((offset - behind).abs() < 60_000, "{offset} vs {behind}");

    // The install id is kept for the next presence.
    office.beat(false).await;
    let seen = server.seen();
    assert_eq!(seen[1].1["install"], json!(install));
    assert_eq!(seen[1].1["state"], "idle");
}

#[tokio::test]
async fn the_shop_passes_the_choice_on_and_keeps_the_servers_answer() {
    let mut answer = room();
    answer["shop"] = json!({
        "items": [{"id": "deco.duck", "slot": "deco", "price": 4}],
        "wallet": {"earned": 10, "spent": 0, "balance": 10},
        "owned": [],
        "equipped": {},
        "creditDays": 31,
        "later": {"kept": true},
    });
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let duck = || ShopRequest::Buy {
        item: "deco.duck".into(),
    };
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    // Before the first answer nothing goes out.
    let early = office.shop(duck()).await.unwrap_err();
    assert!(early.contains("not connected"), "{early}");
    assert!(server.seen().is_empty());

    office.beat(false).await;
    assert_eq!(office.view()["shop"], answer["shop"]);
    assert_eq!(office.shop(duck()).await, Ok(None));
    assert_eq!(office.view()["shop"], duck_shop(true));
    let refused = office
        .shop(ShopRequest::Buy {
            item: "monitor.dual".into(),
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refused.code, "notEnough");
    assert_eq!(refused.reason, "not enough tokens to spend");
    assert_eq!(
        office.view()["shop"],
        duck_shop(true),
        "a refusal changes nothing"
    );
    office
        .shop(ShopRequest::Equip {
            slot: "deco".into(),
            item: None,
        })
        .await
        .unwrap();
    assert_eq!(office.view()["shop"], duck_shop(false));

    let seen = server.seen();
    let presence = &seen[0].1;
    assert_eq!(seen[1].0, "/v1/shop/buy");
    let mut keys: Vec<&str> = seen[1]
        .1
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["install", "item", "protocol", "user"]);
    assert_eq!(seen[1].1["install"], presence["install"]);
    assert_eq!(seen[1].1["user"], presence["user"]);
    assert_eq!(seen[3].0, "/v1/shop/equip");
    assert_eq!(seen[3].1["slot"], "deco");
    assert_eq!(seen[3].1["item"], Value::Null);

    // An error without a code is said as an error.
    let failed = send(&server.url, "/v1/shop/broken", &json!({}))
        .await
        .unwrap();
    assert_eq!(failed.0, 500);
    assert!(post(&server.url, "/v1/shop/broken", &json!({}))
        .await
        .unwrap_err()
        .contains("500: boom"));

    // Turned off, the shop goes with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["shop"], Value::Null);
    assert!(office.shop(duck()).await.is_err());
}

#[tokio::test]
async fn the_look_is_passed_on_and_kept_as_the_server_answers() {
    let mut answer = room();
    answer["look"] = json!({ "body": "man" });
    let server = FakeServer::start(answer).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["look"], Value::Null);
    assert!(
        office.update_look(json!({})).await.is_err(),
        "not connected yet"
    );

    office.beat(false).await;
    assert_eq!(office.view()["look"], json!({ "body": "man" }));
    let chosen = json!({ "body": "woman", "hair": "bun" });
    assert_eq!(office.update_look(chosen.clone()).await, Ok(None));
    assert_eq!(office.view()["look"], chosen);
    let seen = server.seen();
    assert_eq!(seen[1].0, "/v1/look");
    assert_eq!(seen[1].1["look"], chosen);
    assert_eq!(seen[1].1["user"], seen[0].1["user"]);
    assert_eq!(seen[1].1["install"], seen[0].1["install"]);

    // Turned off, the look goes with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["look"], Value::Null);
}

#[tokio::test]
async fn the_arrangement_is_passed_on_and_kept_as_the_server_answers() {
    let mut answer = room();
    answer["arrangement"] = json!({ "mouse": { "x": -0.3, "z": 0.16, "turn": 0 } });
    answer["people"][0]["arrangement"] =
        json!({ "lamp": { "x": 0.5, "z": -0.1, "turn": 1.5, "later": [1] } });
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["arrangement"], Value::Null);
    assert!(
        office.arrange(json!({})).await.is_err(),
        "not connected yet"
    );

    office.beat(false).await;
    assert_eq!(office.view()["arrangement"], answer["arrangement"]);
    assert_eq!(
        office.view()["people"],
        answer["people"],
        "everyone's arrangement comes through as the server sent it"
    );
    let moved = json!({
        "monitor": { "x": 0.1, "z": -0.2, "turn": 0.3, "later": true },
        "keyboard": { "x": 0, "z": 0.2, "turn": 0 },
    });
    assert_eq!(office.arrange(moved.clone()).await, Ok(None));
    assert_eq!(office.view()["arrangement"], moved);
    let seen = server.seen();
    assert_eq!(seen[1].0, "/v1/desk/arrange");
    assert_eq!(seen[1].1["arrangement"], moved);
    let mut keys: Vec<&str> = seen[1]
        .1
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["arrangement", "install", "protocol", "user"]);
    assert_eq!(seen[1].1["user"], seen[0].1["user"]);
    assert_eq!(seen[1].1["install"], seen[0].1["install"]);

    let refused = office
        .arrange(json!({ "chair": { "x": 0, "z": 0, "turn": 0 } }))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refused.code, "unknownSlot");
    assert_eq!(
        office.view()["arrangement"],
        moved,
        "a refusal changes nothing"
    );
    assert_eq!(office.arrange(json!({})).await, Ok(None));
    assert_eq!(office.view()["arrangement"], json!({}));

    // Turned off, the arrangement goes with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["arrangement"], Value::Null);
    assert!(office.arrange(moved).await.is_err());
}

#[tokio::test]
async fn the_office_things_are_passed_on_and_kept_as_the_server_answers() {
    let mut answer = room();
    answer["roomItems"] = json!([{ "id": 1, "item": "seating.sofa", "owner": "ayse", "place": { "x": 1, "z": 2, "turn": 0 }, "later": true }]);
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["roomItems"], Value::Null);
    let place = json!({ "x": 2.5, "z": 1, "turn": 0.5 });
    let buy = RoomRequest::Buy {
        item: "fun.arcade".into(),
        place: place.clone(),
    };
    assert!(office.room(buy.clone()).await.is_err(), "not connected yet");

    office.beat(false).await;
    assert_eq!(
        office.view()["roomItems"],
        answer["roomItems"],
        "as the server sent them"
    );
    assert_eq!(office.room(buy).await, Ok(Ok(Some(3))));
    assert_eq!(office.view()["roomItems"][0]["place"], place);
    assert_eq!(office.view()["shop"], duck_shop(true));
    let seen = server.seen();
    assert_eq!(seen[1].0, "/v1/room/buy");
    let mut keys: Vec<&str> = seen[1]
        .1
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["install", "item", "place", "protocol", "user"]);
    assert_eq!(seen[1].1["place"], place);

    let full = office
        .room(RoomRequest::Buy {
            item: "fun.foosball".into(),
            place: place.clone(),
        })
        .await;
    assert_eq!(full.unwrap().unwrap_err().code, "roomFull");
    let away = office
        .room(RoomRequest::Place {
            id: 3,
            place: Value::Null,
        })
        .await;
    assert_eq!(away, Ok(Ok(None)));
    assert_eq!(office.view()["roomItems"][0]["place"], Value::Null);
    assert_eq!(server.seen()[3].1["place"], Value::Null);
    let theirs = office
        .room(RoomRequest::Place {
            id: 9,
            place: place.clone(),
        })
        .await;
    assert_eq!(theirs.unwrap().unwrap_err().code, "notYours");

    // Turned off, the things go with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["roomItems"], Value::Null);
}

#[tokio::test]
async fn a_server_from_before_the_office_things_sends_none() {
    let server = FakeServer::start(room()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    assert_eq!(office.view()["roomItems"], Value::Null);
}

#[tokio::test]
async fn a_server_from_before_arranging_sends_no_arrangement() {
    let server = FakeServer::start(room()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    assert_eq!(office.view()["arrangement"], Value::Null);
}

#[tokio::test]
async fn a_server_from_before_looks_sends_none() {
    let server = FakeServer::start(room()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    assert_eq!(office.view()["look"], Value::Null);
}

#[test]
fn the_server_read_its_clock_halfway_through_the_request() {
    assert_eq!(clock_offset(1_000, 900, 1_000), 50);
    assert_eq!(clock_offset(1_000, 1_000, 1_100), -50);
    assert_eq!(clock_offset(7, 3, 4), 4);
    assert_eq!(clock_offset(u64::MAX, u64::MAX - 1, u64::MAX), 1);
    assert_eq!(clock_offset(u64::MAX, 0, 0), i64::MAX);
    assert_eq!(clock_offset(0, u64::MAX, u64::MAX), i64::MIN);
}

#[tokio::test]
async fn turning_it_off_leaves_the_server_and_clears_the_room() {
    let server = FakeServer::start(room()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert!(office.view()["people"].as_array().unwrap().is_empty());
    assert_eq!(office.view()["clockOffset"], Value::Null);
    let wait = office.beat(false).await;
    assert_eq!(wait, QUIET_EVERY);
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].0, "/v1/leave");
    assert_eq!(seen[1].1["install"], seen[0].1["install"]);
    assert_eq!(office.view()["status"]["phase"], "off");
    // Nothing more goes out while it is off.
    office.beat(true).await;
    assert_eq!(server.seen().len(), 2);
}

#[tokio::test]
async fn a_server_that_cannot_be_reached_is_said_and_waited_for_longer() {
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(closed),
            ..OfficeUpdate::default()
        })
        .unwrap();
    let first = office.beat(false).await;
    let second = office.beat(false).await;
    assert!(second > first);
    assert!(second <= MAX_BACKOFF);
    let view = office.view();
    assert_eq!(view["status"]["phase"], "unreachable");
    assert!(view["status"]["error"]
        .as_str()
        .unwrap()
        .contains("could not be reached"));
}

#[tokio::test]
async fn an_answer_it_does_not_understand_is_not_taken() {
    let server = FakeServer::start(json!({"protocol": 2, "people": []})).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "unreachable");
}

/// A stand-in for Windows and Outlook: an idle time the test sets and a calendar it counts reads of.
struct FakeSensor {
    idle: Mutex<Option<desk::Idle>>,
    spans: Vec<desk::Span>,
    reads: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl desk::Sensor for FakeSensor {
    fn idle(&self) -> Option<desk::Idle> {
        *self.idle.lock().unwrap()
    }

    async fn calendar(&self) -> Result<desk::Read, String> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(desk::Read::Items(self.spans.clone()))
    }
}

#[tokio::test]
async fn away_and_the_calendar_go_out_while_shared_and_never_what_the_meeting_is() {
    let server = FakeServer::start(room()).await;
    let dir = tempfile::tempdir().unwrap();
    let data = data_dir(dir.path());
    let now = crate::protocol::now_ms();
    let sensor = Arc::new(FakeSensor {
        idle: Mutex::new(Some(desk::Idle {
            seconds: 700,
            locked: false,
        })),
        spans: vec![desk::Span {
            busy: desk::Busy::Meeting,
            start: now - 60_000,
            end: now + 1_800_000,
        }],
        reads: Default::default(),
    });
    let office = Arc::new(Office::with_sensor(
        &Paths::new(dir.path()),
        "9.9.9",
        Arc::clone(&sensor) as Arc<dyn desk::Sensor>,
    ));
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["shareStatus"], true, "absent means on");
    office.read_calendar_if_due();
    for _ in 0..200 {
        if !office.calendar().spans.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    office.beat(false).await;
    let body = server.seen()[0].1.clone();
    assert_eq!(body["awaySeconds"], 700);
    assert!(body.get("active").is_none());
    // The kind and how long until it ends: nothing else of the meeting.
    let calendar = body["calendar"].as_object().unwrap();
    assert_eq!(calendar.len(), 2, "{calendar:?}");
    assert_eq!(calendar["busy"], "meeting");
    let ends = calendar["endsInSeconds"].as_u64().unwrap();
    assert!((1_700..=1_800).contains(&ends), "{ends}");
    // Not read again until it is due.
    office.read_calendar_if_due();
    tokio::task::yield_now().await;
    assert_eq!(sensor.reads.load(Ordering::SeqCst), 1);

    // Back at the computer: no away.
    *sensor.idle.lock().unwrap() = Some(desk::Idle {
        seconds: 3,
        locked: false,
    });
    office.beat(false).await;
    assert!(server.seen()[1].1.get("awaySeconds").is_none());
    assert_eq!(server.seen()[1].1["active"], true);
    // A locked screen is away at once.
    *sensor.idle.lock().unwrap() = Some(desk::Idle {
        seconds: 3,
        locked: true,
    });
    office.beat(false).await;
    assert_eq!(server.seen()[2].1["awaySeconds"], 3);
    assert!(server.seen()[2].1.get("active").is_none());

    // Kept to themselves: none of it goes, and what was read is forgotten.
    *sensor.idle.lock().unwrap() = Some(desk::Idle {
        seconds: 3,
        locked: false,
    });
    office
        .update(OfficeUpdate {
            share_status: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.join(FILE_NAME)).unwrap()).unwrap();
    assert_eq!(saved["shareStatus"], false);
    assert_eq!(office.view()["shareStatus"], false);
    assert!(office.calendar().spans.is_empty());
    office.beat(false).await;
    let body = server.seen()[3].1.clone();
    assert!(body.get("awaySeconds").is_none());
    assert!(body.get("calendar").is_none());
    assert!(body.get("active").is_none());
    office.read_calendar_if_due();
    tokio::task::yield_now().await;
    assert_eq!(sensor.reads.load(Ordering::SeqCst), 1, "not read while off");

    // On again: the file says nothing, which means on.
    office
        .update(OfficeUpdate {
            share_status: Some(true),
            ..OfficeUpdate::default()
        })
        .unwrap();
    let saved: Value =
        serde_json::from_slice(&std::fs::read(data.join(FILE_NAME)).unwrap()).unwrap();
    assert!(saved.get("shareStatus").is_none());
}

#[test]
fn a_share_status_that_is_not_true_or_false_makes_the_file_unreadable() {
    assert_eq!(
        parse_config(br#"{"shareStatus": false}"#).map(|c| c.shares_status()),
        Some(false)
    );
    assert!(parse_config(br#"{"shareStatus": "no"}"#).is_none());
    assert_eq!(
        parse_config(br#"{}"#).map(|c| c.shares_status()),
        Some(true)
    );
}
