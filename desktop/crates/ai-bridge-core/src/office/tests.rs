use super::foosball::FoosballRequest;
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
                        "/v1/organization" => (
                            200,
                            json!({"protocol": 1, "version": "v1", "organization": {
                                "gateway": "https://gateway.office.example.com",
                                "chatCompletionsImageModels": ["Office-Large"],
                                "agents": [{"name": "office-expert", "text": "---\ndescription: d\n---\nT"}],
                            }}),
                        ),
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
                        // A server from before gifts has no such route.
                        "/v1/gift" if asked["item"] == "gift.old" => {
                            (404, json!({"error": "no such page"}))
                        }
                        "/v1/gift" if asked["to"] == "nobody" => (
                            404,
                            json!({"protocol": 1, "error": "nobody in this office has this id", "code": "unknownPerson"}),
                        ),
                        "/v1/gift" if asked["item"] == "gift.baklava" => (
                            409,
                            json!({"protocol": 1, "error": "not enough tokens to spend", "code": "notEnough"}),
                        ),
                        "/v1/gift" => {
                            let gift = json!({
                                "id": 7, "item": asked["item"], "from": asked["user"], "to": asked["to"],
                                "start": 1_765_190_030_000u64, "lasts": 180, "later": true,
                            });
                            (
                                200,
                                json!({"protocol": 1, "shop": duck_shop(true), "gift": gift, "gifts": [gift]}),
                            )
                        }
                        // A server from before the music box has no such route.
                        "/v1/music/coin" | "/v1/music/play" if answer["music"].is_null() => {
                            (404, json!({"error": "no such path"}))
                        }
                        "/v1/music/play" if asked["song"] == "africa" => (
                            409,
                            json!({"protocol": 1, "error": "the song plays or waits already", "code": "songWaiting"}),
                        ),
                        "/v1/music/coin" | "/v1/music/play" => (
                            200,
                            json!({"protocol": 1, "shop": duck_shop(true), "music": music_box(1, asked["song"].as_str())}),
                        ),
                        // A server from before foosball has no such route.
                        path if path.starts_with("/v1/foosball/")
                            && answer["foosball"].is_null() =>
                        {
                            (404, json!({"error": "no such path"}))
                        }
                        "/v1/foosball/frame" => (
                            200,
                            json!({"protocol": 1, "match": match_of(5, "playing"), "seq": 9, "frame": [0.5]}),
                        ),
                        "/v1/foosball/start" if asked["to"] == "nobody" => (
                            409,
                            json!({"protocol": 1, "error": "nobody is at their desk", "code": "notHere"}),
                        ),
                        "/v1/foosball/start" | "/v1/foosball/accept" | "/v1/foosball/leave" => (
                            200,
                            json!({"protocol": 1, "shop": duck_shop(true), "match": match_of(5, "playing"), "foosball": table(0, "playing")}),
                        ),
                        // A server from before walking about has neither route.
                        "/v1/roam" | "/v1/room/switch" if answer["roam"].is_null() => {
                            (404, json!({"error": "no such path"}))
                        }
                        "/v1/roam" => (
                            200,
                            json!({
                                "protocol": 1, "now": 1_765_190_050_000u64, "carry": true,
                                "roamers": [{"id": asked["user"], "at": 9, "later": true}],
                            }),
                        ),
                        "/v1/room/switch" if asked["id"] == 9 => (
                            409,
                            json!({"protocol": 1, "error": "there is nothing to turn on or off", "code": "noSwitch"}),
                        ),
                        "/v1/room/switch" => (
                            200,
                            json!({
                                "protocol": 1, "shop": duck_shop(true),
                                "roomItems": [{"id": asked["id"], "item": "lighting.floorlamp", "owner": "ayse", "place": null, "off": true}],
                            }),
                        ),
                        // A server from before writing on whiteboards has no such route.
                        "/v1/board" if answer["board"].is_null() => {
                            (404, json!({"error": "no such path"}))
                        }
                        "/v1/board" if asked["text"] == "kaba" => (
                            409,
                            json!({"protocol": 1, "error": "that does not go on the office's whiteboard", "code": "badWords"}),
                        ),
                        "/v1/board" => (
                            200,
                            json!({
                                "protocol": 1,
                                "board": { "maxChars": 80, "notes": [{
                                    "id": 1, "board": asked["board"], "by": asked["user"],
                                    "text": asked["text"], "pen": asked["pen"], "at": 5, "later": true,
                                }] },
                            }),
                        ),
                        // A server from before snowmen has no such route.
                        "/v1/snowman" if answer["snowmen"].is_null() => {
                            (404, json!({"error": "no such path"}))
                        }
                        "/v1/snowman" if asked["id"] == 9 => (
                            404,
                            json!({"protocol": 1, "error": "no such snowman in the office", "code": "unknownSnowman"}),
                        ),
                        "/v1/snowman" => (
                            200,
                            json!({
                                "protocol": 1,
                                "snowmen": [{
                                    "id": 4, "x": asked["x"], "z": asked["z"],
                                    "balls": [{ "r": asked["r"], "x": asked["x"], "z": asked["z"] }],
                                    "parts": [], "by": asked["user"], "at": 1_765_190_040_000u64, "later": true,
                                }],
                            }),
                        ),
                        // A server whose admin closed the office to whoever asks.
                        _ if answer["code"] == "banned" => (403, answer),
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
        "copies": {"deco.duck": 1},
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
    // The address is the organization's, which a build may fill in, so the test holds for both.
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
        "copies": {},
        "creditDays": 31,
        "later": {"kept": true},
    });
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let duck = || ShopRequest::Buy {
        item: "deco.duck".into(),
        slot: None,
        place: None,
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
    assert_eq!(
        office.view()["shop"]["copies"],
        json!({ "deco.duck": 1 }),
        "the server's shop reaches the page as it came, copies included"
    );
    let refused = office
        .shop(ShopRequest::Buy {
            item: "monitor.dual".into(),
            slot: None,
            place: None,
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
            place: None,
        })
        .await
        .unwrap();
    assert_eq!(office.view()["shop"], duck_shop(false));
    // A copy for a copy slot, with its place on the desk: both go on as they came.
    let place = json!({ "x": -0.5, "z": 0.1, "turn": 0.25, "later": true });
    office
        .shop(ShopRequest::Buy {
            item: "deco.duck".into(),
            slot: Some("deco.2".into()),
            place: Some(place.clone()),
        })
        .await
        .unwrap();
    office
        .shop(ShopRequest::Equip {
            slot: "deco.3".into(),
            item: Some("deco.duck".into()),
            place: Some(place.clone()),
        })
        .await
        .unwrap();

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
    assert!(seen[3].1.get("place").is_none(), "a place only when given");
    assert_eq!(seen[4].0, "/v1/shop/buy");
    assert_eq!(seen[4].1["slot"], "deco.2");
    assert_eq!(seen[4].1["place"], place);
    assert_eq!(seen[5].0, "/v1/shop/equip");
    assert_eq!(seen[5].1["slot"], "deco.3");
    assert_eq!(seen[5].1["item"], "deco.duck");
    assert_eq!(seen[5].1["place"], place);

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
    assert_eq!(office.view()["gifts"], Value::Null, "nor any gifts");
}

#[tokio::test]
async fn gifts_are_sent_and_kept_as_the_server_answers() {
    let mut answer = room();
    answer["gifts"] = json!([{ "id": 2, "item": "gift.simit", "from": "ayse", "to": "mehmet", "start": 1_765_189_990_000u64, "lasts": 180, "later": true }]);
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["gifts"], Value::Null);
    assert!(
        office.gift("mehmet", "gift.tea").await.is_err(),
        "not connected yet"
    );

    office.beat(false).await;
    assert_eq!(
        office.view()["gifts"],
        answer["gifts"],
        "as the server sent them"
    );
    let me = office.view()["me"]["id"].clone();
    let gift = office.gift("mehmet", "gift.tea").await.unwrap().unwrap();
    assert_eq!(
        gift,
        json!({ "id": 7, "item": "gift.tea", "from": me, "to": "mehmet", "start": 1_765_190_030_000u64, "lasts": 180, "later": true }),
        "the server's gift, unchanged"
    );
    assert_eq!(office.view()["gifts"], json!([gift]));
    assert_eq!(office.view()["shop"], duck_shop(true));
    let seen = server.seen();
    assert_eq!(seen[1].0, "/v1/gift");
    let mut keys: Vec<&str> = seen[1]
        .1
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["install", "item", "protocol", "to", "user"]);
    assert_eq!(seen[1].1["to"], "mehmet");
    assert_eq!(seen[1].1["item"], "gift.tea");
    assert_eq!(seen[1].1["user"], me);

    // The server's refusals come back with its code and reason, and keep what the page has.
    let nobody = office
        .gift("nobody", "gift.tea")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        nobody,
        Refused {
            code: "unknownPerson".into(),
            reason: "nobody in this office has this id".into(),
        }
    );
    let poor = office.gift("mehmet", "gift.baklava").await;
    assert_eq!(poor.unwrap().unwrap_err().code, "notEnough");
    assert_eq!(office.view()["gifts"], json!([gift]));
    // A server from before gifts answers 404 with no code.
    let old = office
        .gift("mehmet", "gift.old")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(old.code, NO_GIFTS);
    assert_eq!(old.code, "noGifts");
    assert!(!old.reason.is_empty());

    // Turned off, the gifts go with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["gifts"], Value::Null);
}

/// The music box as a server sends it, with `song` playing if one is.
fn music_box(coins: u32, song: Option<&str>) -> Value {
    let plays: Vec<Value> = song
        .map(|song| json!({ "id": 4, "song": song, "by": "ayse", "start": 1_765_190_003_000u64, "seconds": 215 }))
        .into_iter()
        .collect();
    json!({
        "coinPrice": 2_000_000, "coins": coins, "later": true, "plays": plays,
        "songs": [{ "id": "happy", "title": "Happy", "artist": "Pharrell Williams", "video": "ZbZSe6N_BXs", "seconds": 241 }],
    })
}

/// A foosball match as a server sends it: mehmet and whoever the office is of.
fn match_of(id: u64, stage: &str) -> Value {
    json!({ "id": id, "table": 3, "by": "mehmet", "to": "ayse", "stage": stage, "since": 1_765_190_003_000u64, "score": [0, 0] })
}

/// The foosball table as a server sends it, with one match at `stage`.
fn table(coins: u32, stage: &str) -> Value {
    json!({
        "coinPrice": 2_000_000, "coins": coins, "keeper": "ali", "share": 25, "later": true,
        "matches": [match_of(5, stage)], "wins": [{ "id": "ali", "wins": 2 }],
    })
}

#[tokio::test]
async fn foosball_goes_to_the_server_and_its_table_is_kept_as_it_came() {
    let mut answer = room();
    answer["music"] = music_box(1, None);
    answer["foosball"] = table(1, "invited");
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let at = |url: &str| OfficeUpdate {
        url: Some(url.to_owned()),
        ..OfficeUpdate::default()
    };
    office.update(at(&server.url)).unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["foosball"], answer["foosball"]);

    let start = |to: &str| FoosballRequest::Start {
        table: 3,
        to: Some(to.to_owned()),
    };
    let refused = office.foosball(start("nobody")).await.unwrap().unwrap_err();
    assert_eq!(refused.code, "notHere");
    assert_eq!(office.view()["foosball"], answer["foosball"], "kept");
    let game = office.foosball(start("mehmet")).await.unwrap().unwrap();
    assert_eq!(game, match_of(5, "playing"));
    let view = office.view();
    assert_eq!(view["foosball"], table(0, "playing"));
    assert_eq!(view["music"]["coins"], 0, "one wallet of coins for both");
    assert_eq!(view["shop"], duck_shop(true));
    for ask in [
        FoosballRequest::Accept { game: 5 },
        FoosballRequest::Leave { game: 5 },
    ] {
        office.foosball(ask).await.unwrap().unwrap();
    }
    let fields = foosball::checked_frame(&json!({ "match": 5, "after": 2, "frame": [1, 0.5] }));
    let got = office
        .exchange_foosball_frame(fields.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((&got["seq"], &got["frame"]), (&json!(9), &json!([0.5])));
    let seen = server.seen();
    let paths: Vec<&str> = seen[2..].iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/v1/foosball/start",
            "/v1/foosball/accept",
            "/v1/foosball/leave",
            "/v1/foosball/frame"
        ]
    );
    assert_eq!(
        (&seen[2].1["table"], &seen[2].1["to"]),
        (&json!(3), &json!("mehmet"))
    );
    assert_eq!(seen[3].1["match"], 5);
    assert_eq!(seen[5].1["frame"], json!([1, 0.5]));

    // A server from before it: gone from the view, and a game is refused in words.
    let old = FakeServer::start(room()).await;
    office.update(at(&old.url)).unwrap();
    assert_eq!(office.view()["foosball"], Value::Null);
    office.beat(false).await;
    assert_eq!(office.view()["foosball"], Value::Null);
    let none = office.foosball(start("mehmet")).await.unwrap().unwrap_err();
    assert_eq!(none.code, "noFoosball");
}

#[tokio::test]
async fn an_invitation_to_foosball_is_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    assert_eq!(office.new_invitation(), None);
    let invite = |id: u64, stage: &str| {
        let mut table = table(1, stage);
        table["matches"][0]["id"] = id.into();
        table["matches"][0]["to"] = office.id.clone().into();
        office.lock().foosball = table;
    };
    invite(5, "invited");
    assert_eq!(office.new_invitation(), Some((5, "mehmet".to_owned())));
    assert_eq!(office.new_invitation(), None);
    invite(6, "playing");
    assert_eq!(office.new_invitation(), None, "a match is no invitation");
    invite(7, "invited");
    assert_eq!(office.new_invitation(), Some((7, "mehmet".to_owned())));
    office.lock().foosball["matches"][0]["id"] = 8.into();
    office.lock().foosball["matches"][0]["to"] = "someone".into();
    assert_eq!(office.new_invitation(), None, "someone else's");
}

#[tokio::test]
async fn a_coin_and_a_song_go_to_the_server_and_its_music_box_is_kept_as_it_came() {
    let mut answer = room();
    answer["music"] = music_box(0, None);
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let at = |url: &str| OfficeUpdate {
        url: Some(url.to_owned()),
        ..OfficeUpdate::default()
    };
    office.update(at(&server.url)).unwrap();
    assert_eq!(office.view()["music"], Value::Null);
    assert!(office.buy_coin().await.is_err(), "not connected yet");

    office.beat(false).await;
    assert_eq!(office.view()["music"], answer["music"]);
    office.buy_coin().await.unwrap().unwrap();
    assert_eq!(office.view()["music"], music_box(1, None));
    assert_eq!(office.view()["shop"], duck_shop(true));
    office.play_song("happy").await.unwrap().unwrap();
    assert_eq!(office.view()["music"], music_box(1, Some("happy")));
    let seen = server.seen();
    assert_eq!(seen[1].0, "/v1/music/coin");
    assert_eq!(seen[2].0, "/v1/music/play");
    let mut keys: Vec<&String> = seen[2].1.as_object().unwrap().keys().collect();
    keys.sort_unstable();
    assert_eq!(keys, ["install", "protocol", "song", "user"]);
    assert_eq!(seen[2].1["song"], "happy");

    // A refusal keeps the box the page has.
    let waiting = office.play_song("africa").await.unwrap().unwrap_err();
    assert_eq!(waiting.code, "songWaiting");
    assert_eq!(office.view()["music"], music_box(1, Some("happy")));

    // A server from before the box: gone from the view, and a coin is refused in words.
    let old = FakeServer::start(room()).await;
    office.update(at(&old.url)).unwrap();
    assert_eq!(office.view()["music"], Value::Null, "gone with the server");
    office.beat(false).await;
    assert_eq!(office.view()["music"], Value::Null);
    let none = office.buy_coin().await.unwrap().unwrap_err();
    assert_eq!(none.code, NO_MUSIC);
    assert_eq!(none.code, "noMusic");
}

#[tokio::test]
async fn gifts_a_server_leaves_out_are_null_again() {
    let mut answer = room();
    answer["gifts"] = json!([]);
    let server = FakeServer::start(answer).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["gifts"], json!([]), "on, with none under way");

    // The admin turned gifts off: the server leaves them out, and so does the view.
    let other = FakeServer::start(room()).await;
    office
        .update(OfficeUpdate {
            url: Some(other.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(
        office.view()["gifts"],
        Value::Null,
        "gone with the old server"
    );
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    assert_eq!(office.view()["gifts"], Value::Null);
}

#[tokio::test]
async fn the_cats_bowls_are_shown_as_the_server_sent_them() {
    let mut answer = room();
    answer["bowls"] = json!([{ "id": "food", "lasts": 14400, "at": 5, "by": "ayse", "later": true }, { "id": "water", "lasts": 18000 }]);
    for (sent, seen) in [
        (answer.clone(), answer["bowls"].clone()),
        (room(), Value::Null),
    ] {
        let server = FakeServer::start(sent).await;
        let dir = tempfile::tempdir().unwrap();
        let office = office_in(dir.path());
        office
            .update(OfficeUpdate {
                url: Some(server.url.clone()),
                ..OfficeUpdate::default()
            })
            .unwrap();
        assert_eq!(office.view()["bowls"], Value::Null);
        office.beat(false).await;
        assert_eq!(office.view()["bowls"], seen);
    }
}

#[tokio::test]
async fn snowmen_are_built_and_kept_as_the_server_answers() {
    let mut answer = room();
    answer["theme"] = json!("newyear");
    answer["snowmen"] = json!([{ "id": 1, "x": 3.12, "z": 0.84, "balls": [{ "r": 0.3, "x": 3.12, "z": 0.84 }], "parts": ["eyes"], "by": "ayse", "at": 5, "later": true }]);
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["snowmen"], Value::Null);
    let roll = json!({ "action": "roll", "x": 2.5, "z": 1, "r": 0.2 });
    assert!(
        office.snowman(roll.clone()).await.is_err(),
        "not connected yet"
    );

    office.beat(false).await;
    assert_eq!(
        office.view()["snowmen"],
        answer["snowmen"],
        "as the server sent them"
    );
    let me = office.view()["me"]["id"].clone();
    office.snowman(roll).await.unwrap().unwrap();
    let built = json!([{
        "id": 4, "x": 2.5, "z": 1, "balls": [{ "r": 0.2, "x": 2.5, "z": 1 }], "parts": [],
        "by": me, "at": 1_765_190_040_000u64, "later": true,
    }]);
    assert_eq!(
        office.view()["snowmen"],
        built,
        "the server's list, unchanged"
    );
    let seen = server.seen();
    assert_eq!(seen[1].0, "/v1/snowman");
    let mut keys: Vec<&str> = seen[1]
        .1
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["action", "install", "protocol", "r", "user", "x", "z"],
        "only what was given, beside who asks"
    );
    assert_eq!(seen[1].1["x"], 2.5);
    assert_eq!(seen[1].1["z"], 1);

    // A refusal comes back with its code and reason, and keeps what the page has.
    let unknown = office
        .snowman(json!({ "action": "move", "id": 9, "x": 1, "z": 1 }))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        unknown,
        Refused {
            code: "unknownSnowman".into(),
            reason: "no such snowman in the office".into(),
        }
    );
    assert_eq!(office.view()["snowmen"], built);

    // Turned off, the snowmen go with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["snowmen"], Value::Null);
}

#[tokio::test]
async fn walking_about_passes_both_ways_as_it_came() {
    let mut answer = room();
    answer["roam"] = json!({ "roamers": [{ "id": "ayse", "x": 1, "later": 2 }], "carry": true });
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let moved_to = |url: &str| OfficeUpdate {
        url: Some(url.to_owned()),
        ..OfficeUpdate::default()
    };
    office.update(moved_to(&server.url)).unwrap();
    let asked = json!({ "tab": "t", "start": true, "pose": { "x": 1.5, "z": 2, "heading": 0, "later": 1 }, "end": null, "other": 1 });
    let fields = roam::checked_roam(&asked).unwrap();
    assert!(office.roam(fields.clone()).await.is_err(), "not connected");

    office.beat(false).await;
    assert_eq!(
        office.view()["roam"],
        answer["roam"],
        "as the server sent it"
    );
    let me = office.view()["me"]["id"].clone();
    let said = office.roam(fields.clone()).await.unwrap().unwrap();
    assert_eq!(
        said["roamers"],
        json!([{ "id": me, "at": 9, "later": true }])
    );
    let (path, body) = server.seen()[1].clone();
    assert_eq!((path.as_str(), &body["pose"]), ("/v1/roam", &asked["pose"]));
    assert!(body.get("end").is_none() && body.get("other").is_none());
    assert_eq!(
        office.view()["roam"],
        answer["roam"],
        "an exchange changes no view"
    );

    let switch = |id| RoomRequest::Switch { id, on: false };
    office.room(switch(4)).await.unwrap().unwrap();
    assert_eq!(office.view()["roomItems"][0]["off"], true);
    let no = office.room(switch(9)).await.unwrap().unwrap_err();
    assert_eq!(no.code, "noSwitch");

    // A server from before it sends nothing of it and answers 404 with no code.
    let old = FakeServer::start(room()).await;
    office.update(moved_to(&old.url)).unwrap();
    office.beat(false).await;
    assert!(office.view().contains_key("roam"));
    assert_eq!(office.view()["roam"], Value::Null);
    let refused = office.roam(fields).await.unwrap().unwrap_err();
    assert_eq!(refused.code, roam::NO_ROAMING);
    let refused = office.room(switch(4)).await.unwrap().unwrap_err();
    assert_eq!(refused.code, "noRoaming");
}

#[tokio::test]
async fn a_server_without_snow_or_from_before_snowmen_sends_none() {
    // Something this version does not understand is not taken either.
    let mut answer = room();
    answer["snowmen"] = json!({ "id": 1 });
    let server = FakeServer::start(answer).await;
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
    assert!(office.view().contains_key("snowmen"));
    assert_eq!(office.view()["snowmen"], Value::Null);

    // A server from before snowmen sends no `snowmen` and answers 404 with no code.
    let old = FakeServer::start(room()).await;
    office
        .update(OfficeUpdate {
            url: Some(old.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["snowmen"], Value::Null);
    let refused = office
        .snowman(json!({ "action": "roll", "x": 1, "z": 1, "r": 0.1 }))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, NO_SNOWMEN);
    assert_eq!(refused.code, "noSnowmen");
    assert!(!refused.reason.is_empty());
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

#[tokio::test]
async fn the_theme_the_visitor_the_clothes_and_the_floor_come_through_as_the_server_sent_them() {
    let mut answer = room();
    answer["theme"] = json!("newyear");
    answer["visitor"] =
        json!({ "name": "Hoca", "since": 1_765_180_000_000u64, "until": 1_765_200_000_000u64 });
    answer["people"][0]["wear"] = json!({ "hat": "hat.beret", "top": "top.hoodie" });
    answer["roomItems"] = json!([{ "id": 1, "item": "greenery.palm", "owner": "ayse", "place": { "x": 30, "z": 120, "turn": 0, "floor": "office" } }]);
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["theme"], Value::Null);
    assert_eq!(office.view()["visitor"], Value::Null);
    office.beat(false).await;
    let view = office.view();
    assert_eq!(view["theme"], answer["theme"]);
    assert_eq!(view["visitor"], answer["visitor"]);
    assert_eq!(view["people"], answer["people"], "the clothes are kept");
    assert_eq!(view["roomItems"], answer["roomItems"], "the floor is kept");

    // A place on the desks' floor goes to the server as it came.
    let place = json!({ "x": 12.5, "z": 80, "turn": 1, "floor": "office" });
    let bought = office
        .room(RoomRequest::Buy {
            item: "fun.arcade".into(),
            place: place.clone(),
        })
        .await;
    assert_eq!(bought, Ok(Ok(Some(3))));
    assert_eq!(server.seen()[1].1["place"], place);
    assert_eq!(office.view()["roomItems"][0]["place"], place);

    // Turned off, both go with the room.
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    assert_eq!(office.view()["theme"], Value::Null);
    assert_eq!(office.view()["visitor"], Value::Null);
}

#[tokio::test]
async fn a_server_from_before_themes_sends_no_theme_and_no_visitor() {
    let mut answer = room();
    // Something this version does not understand is not taken either.
    answer["theme"] = json!(7);
    answer["visitor"] = json!("Hoca");
    let server = FakeServer::start(answer).await;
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
    assert_eq!(office.view()["theme"], Value::Null);
    assert_eq!(office.view()["visitor"], Value::Null);

    let plain = FakeServer::start(room()).await;
    office
        .update(OfficeUpdate {
            url: Some(plain.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    assert!(office.view().contains_key("theme"));
    assert_eq!(office.view()["theme"], Value::Null);
    assert_eq!(office.view()["visitor"], Value::Null);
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
async fn an_office_closed_to_the_user_is_said_so_and_shows_nothing() {
    let server = FakeServer::start(json!({
        "protocol": 1,
        "error": "the office's admin has closed the office to you",
        "code": "banned",
    }))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    office
        .update(OfficeUpdate {
            url: Some(server.url.clone()),
            ..OfficeUpdate::default()
        })
        .unwrap();
    // It asks again now and then, so the office opens by itself once the admin opens it.
    assert_eq!(office.beat(false).await, MAX_BACKOFF);
    assert_eq!(office.beat(false).await, MAX_BACKOFF, "never a longer wait");
    let view = office.view();
    assert_eq!(view["status"]["phase"], "banned");
    assert!(view["status"]["error"].is_null(), "the server answered");
    assert_eq!(view["people"], json!([]));
    assert!(view["shop"].is_null());
    // Nothing can be bought or said from here: the office is not connected.
    assert!(office
        .shop(ShopRequest::Buy {
            item: "deco.duck".into(),
            slot: None,
            place: None,
        })
        .await
        .is_err());
}

#[test]
fn half_an_hour_without_anyone_at_the_computer_is_unattended() {
    let idle = |seconds, locked| Some(desk::Idle { seconds, locked });
    let limit = usage::UNATTENDED_AFTER.as_secs();
    assert!(
        !desk::unattended(None),
        "where it cannot be told, someone is there"
    );
    assert!(!desk::unattended(idle(0, false)));
    assert!(!desk::unattended(idle(limit - 1, false)));
    assert!(desk::unattended(idle(limit, false)));
    // A locked screen alone is someone who stepped away: what they asked for still counts.
    assert!(!desk::unattended(idle(60, true)));
    assert!(desk::unattended(idle(limit, true)));
}

#[tokio::test]
async fn the_offices_admin_can_let_what_is_spent_with_nobody_there_count() {
    let answer =
        |fair_play: Value| json!({"protocol": 1, "people": [], "shop": {"fairPlay": fair_play}});
    let lets = FakeServer::start(answer(json!({"today": 0, "countsUnattended": true}))).await;
    let keeps = FakeServer::start(answer(json!({"today": 0}))).await;
    let dir = tempfile::tempdir().unwrap();
    let sensor = Arc::new(FakeSensor {
        idle: Mutex::new(None),
        spans: Vec::new(),
        reads: std::sync::atomic::AtomicUsize::new(0),
    });
    let office = Office::with_sensor(
        &Paths::new(dir.path()),
        "9.9.9",
        Arc::clone(&sensor) as Arc<dyn desk::Sensor>,
    );
    // Someone is at the computer while the office is asked, and gone when the rule is read: the
    // rounds here leave what the rest of the process counts alone.
    let left = |gone: bool| {
        *sensor.idle.lock().unwrap() = Some(desk::Idle {
            seconds: if gone {
                usage::UNATTENDED_AFTER.as_secs()
            } else {
                0
            },
            locked: false,
        });
    };
    let ask = |url: String| {
        left(false);
        office
            .update(OfficeUpdate {
                url: Some(url),
                ..OfficeUpdate::default()
            })
            .unwrap();
    };

    left(true);
    assert!(
        office.unattended(),
        "until an office says otherwise, what is spent with nobody there does not count"
    );
    ask(lets.url.clone());
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    left(true);
    assert!(!office.unattended(), "the admin lets it count");
    // An office that does not say so (the admin took it back, or another office) has the rule.
    ask(keeps.url.clone());
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "connected");
    left(true);
    assert!(office.unattended());
    // Turning the office off does not change what its admin last said.
    ask(lets.url.clone());
    office.beat(false).await;
    office
        .update(OfficeUpdate {
            enabled: Some(false),
            ..OfficeUpdate::default()
        })
        .unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["status"]["phase"], "off");
    left(true);
    assert!(!office.unattended());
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

#[tokio::test]
async fn a_note_goes_to_the_server_and_the_whiteboards_are_kept_as_it_answers() {
    let mut answer = room();
    answer["board"] = json!({ "maxChars": 80, "notes": [], "later": 1 });
    let server = FakeServer::start(answer.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let office = office_in(dir.path());
    let connect = |url: &str| OfficeUpdate {
        url: Some(url.to_owned()),
        ..OfficeUpdate::default()
    };
    office.update(connect(&server.url)).unwrap();
    let note = |text: &str| {
        let asked = json!({ "action": "write", "board": 7, "side": "back", "text": text, "pen": "red", "id": null });
        board::checked_board(&asked).unwrap()
    };
    assert!(
        office.use_board(note("selam")).await.is_err(),
        "not connected yet"
    );
    office.beat(false).await;
    assert_eq!(
        office.view()["board"],
        answer["board"],
        "as the server sent it"
    );
    office.use_board(note("selam")).await.unwrap().unwrap();
    let kept = office.view()["board"].clone();
    assert_eq!(kept["notes"][0]["text"], "selam");
    assert_eq!(kept["notes"][0]["later"], true);
    let refused = office.use_board(note("kaba")).await.unwrap().unwrap_err();
    assert_eq!(refused.code, "badWords");
    assert_eq!(office.view()["board"], kept, "a refusal changes nothing");
    let seen = server.seen();
    let (path, sent) = &seen[1];
    assert_eq!(path, "/v1/board");
    assert_eq!(sent.get("id"), None, "a null field is left out");
    assert_eq!(sent["side"], "back");

    // Turned off, the notes go with the room.
    let old = FakeServer::start(room()).await;
    office.update(connect(&old.url)).unwrap();
    office.beat(false).await;
    assert_eq!(office.view()["board"], Value::Null);
    let refused = office.use_board(note("selam")).await.unwrap().unwrap_err();
    assert_eq!(refused.code, board::NO_BOARDS);
}

#[test]
fn a_whiteboard_request_says_what_is_wrong() {
    for (asked, wrong) in [
        (json!({}), "action"),
        (json!({ "action": "draw" }), "action"),
        (json!({ "action": "write", "board": "7" }), "board"),
        (json!({ "action": "write", "board": 7, "text": 5 }), "text"),
        (
            json!({ "action": "write", "board": 7, "text": "a", "pen": 1 }),
            "pen",
        ),
        (json!({ "action": "write", "board": 7, "side": 2 }), "side"),
        (json!({ "action": "erase", "id": 0 }), "id"),
    ] {
        let error = board::checked_board(&asked).unwrap_err();
        assert!(error.starts_with(wrong), "{error}");
    }
}

/// The organization's settings come from the office's server by themselves, stay while a server from
/// before them or none answers, and go when the office's server has none any more.
#[tokio::test]
async fn the_organizations_settings_are_taken_from_the_server_and_kept() {
    let rig = crate::testing::TestRig::new();
    let (services, office) = (&rig.services, &rig.services.office);
    let kept = || received::read(&rig.paths.data_dir());
    let at = |url: &str| OfficeUpdate {
        url: Some(url.to_owned()),
        ..OfficeUpdate::default()
    };
    // What an app of a public release has before: a profile nobody set up and an empty list.
    let profile = services.native.config.get().unwrap()["id"].clone();
    services
        .native
        .config
        .update(&json!({"endpoint": "", "model": "", "sideModel": null}))
        .unwrap();
    services
        .settings
        .save_setting_to_file("chatCompletionsImageModels", &json!([]))
        .await;

    let mut answer = room();
    let before = FakeServer::start(answer.clone()).await;
    office.update(at(&before.url)).unwrap();
    office.beat(false).await;
    assert!(!office.take_organization(services).await);
    assert_eq!(office.view()["organizationAt"], Value::Null);

    answer["organization"] = json!("v1");
    let server = FakeServer::start(answer.clone()).await;
    office.update(at(&server.url)).unwrap();
    office.beat(false).await;
    assert!(office.take_organization(services).await);
    let given = kept().unwrap();
    assert_eq!(given.gateway, "https://gateway.office.example.com");
    assert_eq!(given.agents[0].0, "office-expert");
    assert!(office.view()["organizationAt"].is_u64());
    let filled = services.native.config.get().unwrap();
    assert_eq!(filled["id"], profile);
    assert_eq!(filled["endpoint"], crate::organization::gateway());
    assert_eq!(filled["model"], crate::organization::model());
    let models = &services.settings.read_file().await["chatCompletionsImageModels"];
    assert_eq!(*models, json!(["Office-Large"]));
    assert!(rig
        .sink
        .broadcasts()
        .iter()
        .any(|message| message.kind == "ORGANIZATION_CHANGED"));

    // The same version is asked for once.
    office.beat(false).await;
    assert!(!office.take_organization(services).await);
    let asked = |server: &FakeServer| {
        let seen = server.seen.lock().unwrap();
        seen.iter()
            .filter(|(path, _)| path == "/v1/organization")
            .count()
    };
    assert_eq!(asked(&server), 1);

    // A server that says nothing of them takes nothing away; one that has none does.
    office.update(at(&before.url)).unwrap();
    office.beat(false).await;
    assert!(!office.take_organization(services).await);
    assert!(kept().is_some());
    answer["organization"] = json!("");
    let none = FakeServer::start(answer).await;
    office.update(at(&none.url)).unwrap();
    office.beat(false).await;
    assert!(office.take_organization(services).await);
    assert_eq!(kept(), None);
    assert_eq!(office.view()["organizationAt"], Value::Null);
    assert_eq!(asked(&none), 0);
}
