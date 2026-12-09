//! The office, from its page, its notice and Settings: `GET_OFFICE` and `UPDATE_OFFICE`, its shop:
//! `BUY_OFFICE_ITEM` and `EQUIP_OFFICE_ITEM`, the user's look: `UPDATE_OFFICE_LOOK`, and where they put
//! the things on their desk: `ARRANGE_OFFICE_DESK`. The rules are in [`crate::office`].

use crate::office::{OfficeUpdate, Refused, ShopRequest};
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

async fn shop(ctx: Ctx, request: Envelope, ask: ShopRequest) -> HandlerResult {
    let result = ctx.services.office.shop(ask).await;
    answer(ctx, request, result)
}

/// Answers what the server did with the view: with `refused` and `reason` when it said no.
fn answer(ctx: Ctx, request: Envelope, result: Result<Option<Refused>, String>) -> HandlerResult {
    let office = &ctx.services.office;
    match result {
        Ok(refused) => {
            if refused.is_none() {
                // A presence soon brings the room up to date with the new desk.
                office.wake();
            }
            office.push_if_changed(&ctx.services);
            let mut view = office.view();
            if let Some(refused) = refused {
                view.insert("refused".into(), refused.code.into());
                view.insert("reason".into(), refused.reason.into());
            }
            ctx.ack(&request, view);
        }
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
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
}
