//! The office, from its page, its notice and Settings: `GET_OFFICE` and `UPDATE_OFFICE`, its shop:
//! `BUY_OFFICE_ITEM` and `EQUIP_OFFICE_ITEM`, the user's look: `UPDATE_OFFICE_LOOK`, where they put
//! the things on their desk: `ARRANGE_OFFICE_DESK`, the things they buy for the office:
//! `BUY_OFFICE_ROOM_ITEM` and `PLACE_OFFICE_ROOM_ITEM`, and the gifts they send:
//! `SEND_OFFICE_GIFT`. The rules are in [`crate::office`].

use crate::office::{OfficeUpdate, Refused, RoomRequest, ShopRequest};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{Map, Value};

pub(super) async fn get_office(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.ack(&request, ctx.services.office.view());
    Ok(())
}

pub(super) async fn update_office(ctx: Ctx, request: Envelope) -> HandlerResult {
    let url = match request.payload_value("url") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(url)) => Some(url.clone()),
        Some(_) => {
            ctx.error(&request, "url must be text");
            return Ok(());
        }
    };
    let update = OfficeUpdate {
        enabled: request.payload_bool("enabled"),
        url,
        share_status: request.payload_bool("shareStatus"),
        informed: request.payload_bool("informed").unwrap_or(false),
    };
    let office = &ctx.services.office;
    match office.update(update) {
        Ok(()) => {
            office.wake();
            office.push_if_changed(&ctx.services);
            ctx.ack(&request, office.view());
        }
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

pub(super) async fn buy_office_item(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(item) = request.payload_str("item").filter(|item| !item.is_empty()) else {
        ctx.error(&request, "item must be the id of an item");
        return Ok(());
    };
    let item = item.to_owned();
    shop(ctx, request, ShopRequest::Buy { item }).await
}

pub(super) async fn equip_office_item(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(slot) = request.payload_str("slot").filter(|slot| !slot.is_empty()) else {
        ctx.error(&request, "slot must be the id of a slot");
        return Ok(());
    };
    let slot = slot.to_owned();
    let item = match request.payload_value("item") {
        None | Some(Value::Null) => None,
        Some(Value::String(item)) if !item.is_empty() => Some(item.clone()),
        Some(_) => {
            ctx.error(&request, "item must be the id of an item, or null");
            return Ok(());
        }
    };
    shop(ctx, request, ShopRequest::Equip { slot, item }).await
}

pub(super) async fn update_office_look(ctx: Ctx, request: Envelope) -> HandlerResult {
    let look = match request.payload_value("look") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(look @ Value::Object(_)) => look.clone(),
        Some(_) => {
            ctx.error(&request, "look must be an object of choices, or null");
            return Ok(());
        }
    };
    let result = ctx.services.office.update_look(look).await;
    answer(ctx, request, result)
}

/// `ARRANGE_OFFICE_DESK { arrangement }`: where the user put the things on their desk, per slot
/// `{ x, z, turn }`; null or `{}` puts everything back in its standard place. The office server checks
/// the places; this passes them on as they came.
pub(super) async fn arrange_office_desk(ctx: Ctx, request: Envelope) -> HandlerResult {
    let arrangement = match request.payload_value("arrangement") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(arrangement @ Value::Object(_)) => arrangement.clone(),
        Some(_) => {
            ctx.error(&request, "arrangement must be an object of places, or null");
            return Ok(());
        }
    };
    let result = ctx.services.office.arrange(arrangement).await;
    answer(ctx, request, result)
}

/// `BUY_OFFICE_ROOM_ITEM { item, place }`: buy a thing for the office and stand it at `place`
/// (`{ x, z, turn }` in the lounge). The office server checks the place; this passes it on as it came.
pub(super) async fn buy_office_room_item(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(item) = request.payload_str("item").filter(|item| !item.is_empty()) else {
        ctx.error(&request, "item must be the id of an item");
        return Ok(());
    };
    let item = item.to_owned();
    let place = match request.payload_value("place") {
        Some(place @ Value::Object(_)) => place.clone(),
        _ => {
            ctx.error(&request, "place must be an object with x, z and turn");
            return Ok(());
        }
    };
    let result = ctx
        .services
        .office
        .room(RoomRequest::Buy { item, place })
        .await;
    room_answer(ctx, request, result)
}

/// `PLACE_OFFICE_ROOM_ITEM { id, place }`: stand one of the user's things in the office at `place`,
/// or with `place` null put it away. Only its buyer may; the server says `notYours` to anyone else.
pub(super) async fn place_office_room_item(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = request
        .payload_value("id")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
    else {
        ctx.error(&request, "id must be the id of a thing in the office");
        return Ok(());
    };
    let place = match request.payload_value("place") {
        Some(place @ (Value::Object(_) | Value::Null)) => place.clone(),
        _ => {
            ctx.error(
                &request,
                "place must be an object with x, z and turn, or null to put it away",
            );
            return Ok(());
        }
    };
    let result = ctx
        .services
        .office
        .room(RoomRequest::Place { id, place })
        .await;
    room_answer(ctx, request, result)
}

/// `SEND_OFFICE_GIFT { to, item }`: send the gift `item` to the person `to` at their desk, paid from
/// the user's wallet. The office server checks both; this passes them on as they came and answers the
/// view with `gift`, the server's gift as it sent it, or with `refused` and `reason`.
pub(super) async fn send_office_gift(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(to) = request.payload_str("to").filter(|to| !to.is_empty()) else {
        ctx.error(&request, "to must be the id of someone in the office");
        return Ok(());
    };
    let Some(item) = request.payload_str("item").filter(|item| !item.is_empty()) else {
        ctx.error(&request, "item must be the id of a gift");
        return Ok(());
    };
    let (to, item) = (to.to_owned(), item.to_owned());
    match ctx.services.office.gift(&to, &item).await {
        Ok(Ok(gift)) => reply(&ctx, &request, None, Some(("gift", gift))),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

async fn shop(ctx: Ctx, request: Envelope, ask: ShopRequest) -> HandlerResult {
    let result = ctx.services.office.shop(ask).await;
    answer(ctx, request, result)
}

/// Answers what the server did with the view: with `refused` and `reason` when it said no.
fn answer(ctx: Ctx, request: Envelope, result: Result<Option<Refused>, String>) -> HandlerResult {
    match result {
        Ok(refused) => reply(&ctx, &request, refused, None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// As [`answer`], with `bought` (the new thing's id) after a purchase for the office.
fn room_answer(
    ctx: Ctx,
    request: Envelope,
    result: Result<Result<Option<u64>, Refused>, String>,
) -> HandlerResult {
    match result {
        Ok(Ok(bought)) => reply(
            &ctx,
            &request,
            None,
            bought.map(|id| ("bought", Value::from(id))),
        ),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// Answers with the view, `refused` and `reason` when the server said no, and `done` (a key and what
/// the server gave back) when it did something worth naming.
fn reply(
    ctx: &Ctx,
    request: &Envelope,
    refused: Option<Refused>,
    done: Option<(&'static str, Value)>,
) {
    let office = &ctx.services.office;
    if refused.is_none() {
        // A presence soon brings the room up to date with the new desk or thing.
        office.wake();
    }
    office.push_if_changed(&ctx.services);
    let mut view = office.view();
    if let Some(refused) = refused {
        view.insert("refused".into(), refused.code.into());
        view.insert("reason".into(), refused.reason.into());
    }
    if let Some((key, value)) = done {
        view.insert(key.into(), value);
    }
    ctx.ack(request, view);
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    #[tokio::test]
    async fn the_page_reads_it_and_settings_turn_it_off_and_set_an_address() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("GET_OFFICE", Some("r0"), json!({})))
            .await;
        router
            .handle(
                "main",
                envelope(
                    "UPDATE_OFFICE",
                    Some("r1"),
                    json!({ "enabled": false, "url": "http://office.example:7420/", "informed": true }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("UPDATE_OFFICE", Some("r2"), json!({ "url": "nonsense" })),
            )
            .await;
        router
            .handle(
                "main",
                envelope("UPDATE_OFFICE", Some("r3"), json!({ "url": null })),
            )
            .await;
        let sent = rig.sink.sent_to("main");
        let answer = |id: &str| {
            sent.iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"))
                .clone()
        };
        let first = answer("r0").payload.unwrap();
        assert_eq!(first["enabled"], true);
        assert_eq!(first["informed"], false);
        let second = answer("r1").payload.unwrap();
        assert_eq!(second["enabled"], false);
        assert_eq!(second["customUrl"], "http://office.example:7420");
        assert_eq!(second["informed"], true);
        assert_eq!(second["status"]["phase"], "off");
        assert_eq!(answer("r2").kind, "ERROR");
        let fourth = answer("r3").payload.unwrap();
        assert_eq!(fourth["customUrl"], serde_json::Value::Null);
        assert_eq!(fourth["shop"], serde_json::Value::Null);
        // The shop needs a connected office, and says what is wrong with a request.
        for (id, kind, payload) in [
            ("s1", "BUY_OFFICE_ITEM", json!({ "item": "deco.duck" })),
            ("s2", "BUY_OFFICE_ITEM", json!({})),
            ("s3", "EQUIP_OFFICE_ITEM", json!({ "item": "deco.duck" })),
            (
                "s4",
                "EQUIP_OFFICE_ITEM",
                json!({ "slot": "deco", "item": 5 }),
            ),
            (
                "s5",
                "EQUIP_OFFICE_ITEM",
                json!({ "slot": "deco", "item": null }),
            ),
            ("s6", "UPDATE_OFFICE_LOOK", json!({ "look": "woman" })),
            (
                "s7",
                "UPDATE_OFFICE_LOOK",
                json!({ "look": { "body": "woman" } }),
            ),
        ] {
            router
                .handle("main", envelope(kind, Some(id), payload))
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let error = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            reply.payload.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(error("s1").contains("not connected"));
        assert!(error("s2").starts_with("item"));
        assert!(error("s3").starts_with("slot"));
        assert!(error("s4").starts_with("item"));
        assert!(error("s5").contains("not connected"));
        assert!(error("s6").starts_with("look"));
        assert!(error("s7").contains("not connected"));
        // Every window hears of the change.
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .any(|e| e.kind == "OFFICE_CHANGED"));
    }

    #[tokio::test]
    async fn arranging_the_desk_takes_an_object_and_needs_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        for (id, payload) in [
            ("a1", json!({ "arrangement": "left" })),
            ("a2", json!({ "arrangement": [1, 2] })),
            (
                "a3",
                json!({ "arrangement": { "mouse": { "x": -0.3, "z": 0.16, "turn": 0 } } }),
            ),
            ("a4", json!({ "arrangement": null })),
            ("a5", json!({})),
        ] {
            router
                .handle("main", envelope("ARRANGE_OFFICE_DESK", Some(id), payload))
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let error = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            reply.payload.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(error("a1").starts_with("arrangement"));
        assert!(error("a2").starts_with("arrangement"));
        for id in ["a3", "a4", "a5"] {
            assert!(error(id).contains("not connected"), "{id}");
        }
    }

    #[tokio::test]
    async fn the_office_things_say_what_is_wrong_and_need_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        let place = json!({ "x": 1, "z": 2, "turn": 0 });
        for (id, kind, payload) in [
            ("b1", "BUY_OFFICE_ROOM_ITEM", json!({ "place": place })),
            (
                "b2",
                "BUY_OFFICE_ROOM_ITEM",
                json!({ "item": "fun.arcade" }),
            ),
            (
                "b3",
                "BUY_OFFICE_ROOM_ITEM",
                json!({ "item": "fun.arcade", "place": null }),
            ),
            (
                "b4",
                "BUY_OFFICE_ROOM_ITEM",
                json!({ "item": "fun.arcade", "place": place }),
            ),
            ("p1", "PLACE_OFFICE_ROOM_ITEM", json!({ "place": place })),
            (
                "p2",
                "PLACE_OFFICE_ROOM_ITEM",
                json!({ "id": 0, "place": place }),
            ),
            ("p3", "PLACE_OFFICE_ROOM_ITEM", json!({ "id": 4 })),
            (
                "p4",
                "PLACE_OFFICE_ROOM_ITEM",
                json!({ "id": 4, "place": "away" }),
            ),
            (
                "p5",
                "PLACE_OFFICE_ROOM_ITEM",
                json!({ "id": 4, "place": null }),
            ),
        ] {
            router
                .handle("main", envelope(kind, Some(id), payload))
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let error = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            reply.payload.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(error("b1").starts_with("item"));
        assert!(error("b2").starts_with("place"));
        assert!(error("b3").starts_with("place"));
        assert!(error("p1").starts_with("id"));
        assert!(error("p2").starts_with("id"));
        assert!(error("p3").starts_with("place"));
        assert!(error("p4").starts_with("place"));
        for id in ["b4", "p5"] {
            assert!(error(id).contains("not connected"), "{id}");
        }
        // Nothing of it opens on the computer, so a paired device is not refused.
        for kind in ["BUY_OFFICE_ROOM_ITEM", "PLACE_OFFICE_ROOM_ITEM"] {
            assert_eq!(crate::remote::refusal(kind), None, "{kind}");
        }
    }

    #[tokio::test]
    async fn a_gift_names_someone_and_an_item_and_needs_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        for (id, payload) in [
            ("g1", json!({ "item": "gift.tea" })),
            ("g2", json!({ "to": "", "item": "gift.tea" })),
            ("g3", json!({ "to": 5, "item": "gift.tea" })),
            ("g4", json!({ "to": "mehmet" })),
            ("g5", json!({ "to": "mehmet", "item": "" })),
            ("g6", json!({ "to": "mehmet", "item": null })),
            ("g7", json!({ "to": "mehmet", "item": "gift.tea" })),
        ] {
            router
                .handle("main", envelope("SEND_OFFICE_GIFT", Some(id), payload))
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let error = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            reply.payload.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        for id in ["g1", "g2", "g3"] {
            assert!(error(id).starts_with("to"), "{id}");
        }
        for id in ["g4", "g5", "g6"] {
            assert!(error(id).starts_with("item"), "{id}");
        }
        assert!(error("g7").contains("not connected"));
        // Nothing of it opens on the computer, so a paired device is not refused.
        assert_eq!(crate::remote::refusal("SEND_OFFICE_GIFT"), None);
    }
}
