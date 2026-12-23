//! The office, from its page, its notice and Settings: `GET_OFFICE` and `UPDATE_OFFICE`, its shop:
//! `BUY_OFFICE_ITEM` and `EQUIP_OFFICE_ITEM`, the user's look: `UPDATE_OFFICE_LOOK`, where they put
//! the things on their desk: `ARRANGE_OFFICE_DESK`, the things they buy for the office:
//! `BUY_OFFICE_ROOM_ITEM` and `PLACE_OFFICE_ROOM_ITEM`, the gifts they send: `SEND_OFFICE_GIFT`, the
//! music box: `BUY_OFFICE_COIN` and `PLAY_OFFICE_SONG`, the foosball table: `START_OFFICE_FOOSBALL`,
//! `ACCEPT_OFFICE_FOOSBALL`, `LEAVE_OFFICE_FOOSBALL` and `EXCHANGE_OFFICE_FOOSBALL_FRAME`, and
//! the snowmen they build: `BUILD_OFFICE_SNOWMAN`, and walking about: `ROAM_IN_OFFICE` and
//! `SWITCH_OFFICE_ROOM_ITEM`. The rules are in [`crate::office`].

use crate::office::foosball::{checked_frame, FoosballRequest};
use crate::office::roam::checked_roam;
use crate::office::{OfficeUpdate, Refused, RoomRequest, ShopRequest};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{json, Map, Value};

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

/// `BUY_OFFICE_ITEM { item, slot?, place? }`: buy `item`; with `slot` (its own or a copy slot such
/// as `lamp.2`) a desk's thing the user owns already is bought once more, and `place` (only with a
/// slot) is where it stands on the desk. The office server checks the slot and the place's ranges.
pub(super) async fn buy_office_item(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(item) = request.payload_str("item").filter(|item| !item.is_empty()) else {
        ctx.error(&request, "item must be the id of an item");
        return Ok(());
    };
    let item = item.to_owned();
    let slot = match request.payload_value("slot") {
        None | Some(Value::Null) => None,
        Some(Value::String(slot)) if !slot.is_empty() => Some(slot.clone()),
        Some(_) => {
            ctx.error(&request, "slot must be the id of a slot, or absent");
            return Ok(());
        }
    };
    let place = match desk_place(&request) {
        Ok(place) => place,
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    if place.is_some() && slot.is_none() {
        ctx.error(&request, "place needs a slot, the one the item stands in");
        return Ok(());
    }
    shop(ctx, request, ShopRequest::Buy { item, slot, place }).await
}

/// `EQUIP_OFFICE_ITEM { slot, item, place? }`: put an owned item in `slot` (a copy slot included), or
/// with `item` null take the slot's item off; `place` (only with an item) is where it stands.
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
    let place = match desk_place(&request) {
        Ok(place) => place,
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    if place.is_some() && item.is_none() {
        ctx.error(&request, "place needs an item, the one put in the slot");
        return Ok(());
    }
    shop(ctx, request, ShopRequest::Equip { slot, item, place }).await
}

/// The request's `place` on the desk: absent or null is none, else an object whose `x`, `z` and
/// `turn` are finite numbers. It goes on as it came; the office server checks the ranges.
fn desk_place(request: &Envelope) -> Result<Option<Value>, &'static str> {
    match request.payload_value("place") {
        None | Some(Value::Null) => Ok(None),
        Some(place) => {
            let finite = |key: &str| {
                place
                    .get(key)
                    .and_then(Value::as_f64)
                    .is_some_and(f64::is_finite)
            };
            if place.is_object() && ["x", "z", "turn"].into_iter().all(finite) {
                Ok(Some(place.clone()))
            } else {
                Err("place must be an object with x, z and turn as numbers, or absent")
            }
        }
    }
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

/// `BUY_OFFICE_COIN`: buy one coin of the office's music box and foosball table, paid from the user's wallet. Answers as
/// `PLAY_OFFICE_SONG`.
pub(super) async fn buy_office_coin(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx.services.office.buy_coin().await;
    music_answer(ctx, request, result)
}

/// `PLAY_OFFICE_SONG { song }`: put a song of the music box on for everyone in the office, for one of
/// the user's coins. The office server checks it; this answers the view with the box as the server has
/// it now, or with `refused` and `reason`.
pub(super) async fn play_office_song(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(song) = request.payload_str("song").filter(|song| !song.is_empty()) else {
        ctx.error(&request, "song must be the id of a song");
        return Ok(());
    };
    let song = song.to_owned();
    let result = ctx.services.office.play_song(&song).await;
    music_answer(ctx, request, result)
}

fn music_answer(
    ctx: Ctx,
    request: Envelope,
    result: Result<Result<(), Refused>, String>,
) -> HandlerResult {
    match result {
        Ok(Ok(())) => reply(&ctx, &request, None, None),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// `START_OFFICE_FOOSBALL { table, to? }`: play on the foosball table with the id `table` for one of
/// the user's coins, against the computer or, with `to`, against someone who says yes to it first.
pub(super) async fn start_office_foosball(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(table) = positive(&request, "table") else {
        ctx.error(&request, "table must be the id of a thing in the office");
        return Ok(());
    };
    let to = match request.payload_value("to") {
        None | Some(Value::Null) => None,
        Some(Value::String(to)) if !to.is_empty() => Some(to.clone()),
        Some(_) => {
            ctx.error(&request, "to must be the id of someone, or absent");
            return Ok(());
        }
    };
    foosball(ctx, request, FoosballRequest::Start { table, to }).await
}

/// `ACCEPT_OFFICE_FOOSBALL { match }`: yes to someone's invitation; their coin is played.
pub(super) async fn accept_office_foosball(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(game) = positive(&request, "match") else {
        ctx.error(&request, "match must be the id of a match");
        return Ok(());
    };
    foosball(ctx, request, FoosballRequest::Accept { game }).await
}

/// `LEAVE_OFFICE_FOOSBALL { match }`: leave a match, say no to an invitation or take one back.
pub(super) async fn leave_office_foosball(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(game) = positive(&request, "match") else {
        ctx.error(&request, "match must be the id of a match");
        return Ok(());
    };
    foosball(ctx, request, FoosballRequest::Leave { game }).await
}

fn positive(request: &Envelope, key: &str) -> Option<u64> {
    let value = request.payload_value(key).and_then(Value::as_u64);
    value.filter(|id| *id > 0)
}

async fn foosball(ctx: Ctx, request: Envelope, ask: FoosballRequest) -> HandlerResult {
    match ctx.services.office.foosball(ask).await {
        Ok(Ok(game)) => reply(&ctx, &request, None, Some(("match", game))),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// `EXCHANGE_OFFICE_FOOSBALL_FRAME { match, after?, frame?, score?, over? }`: the page's newest numbers
/// of a match against the other side's. Asked many times a second, so the answer is only what the
/// server said (`{ match, seq, frame? }`), never the view, and nothing is pushed.
pub(super) async fn exchange_office_foosball_frame(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload.as_ref().unwrap_or(&Value::Null);
    let fields = match checked_frame(payload) {
        Ok(fields) => fields,
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    let result = ctx.services.office.exchange_foosball_frame(fields).await;
    raw_answer(ctx, request, result)
}

/// `ROAM_IN_OFFICE { tab, start?, pose?, end? }`: where the user's figure walks against where everyone
/// else's does. Asked several times a second, so the answer is only what the server said (`{ now,
/// roamers, carry, taken? }`), never the view, and nothing is pushed.
pub(super) async fn roam_in_office(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload.as_ref().unwrap_or(&Value::Null);
    let fields = match checked_roam(payload) {
        Ok(fields) => fields,
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    let result = ctx.services.office.roam(fields).await;
    raw_answer(ctx, request, result)
}

/// `SWITCH_OFFICE_ROOM_ITEM { id, on }`: turn a lamp or the fireplace of the office on or off for
/// everyone. Answers the view with the things as the server has them now, or with `refused` and
/// `reason`.
pub(super) async fn switch_office_room_item(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = positive(&request, "id") else {
        ctx.error(&request, "id must be the id of a thing in the office");
        return Ok(());
    };
    let Some(on) = request.payload_bool("on") else {
        ctx.error(&request, "on must be true or false");
        return Ok(());
    };
    let asked = RoomRequest::Switch { id, on };
    match ctx.services.office.room(asked).await {
        Ok(Ok(_)) => reply(&ctx, &request, None, None),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// Answers what the server said as it came, never the view: with `refused` and `reason` when it said no.
fn raw_answer(
    ctx: Ctx,
    request: Envelope,
    result: Result<Result<Value, Refused>, String>,
) -> HandlerResult {
    match result {
        Ok(Ok(Value::Object(answer))) => ctx.ack(&request, answer),
        Ok(Ok(_)) => ctx.error(&request, "The office server's answer was not an object."),
        Ok(Err(refused)) => {
            let refusal = json!({ "refused": refused.code, "reason": refused.reason });
            ctx.ack(&request, refusal.as_object().cloned().unwrap_or_default());
        }
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// `USE_OFFICE_BOARD { action, board?, text?, pen?, id? }`: write a note on a whiteboard of the office,
/// wipe one off or report one. Only the shape of each field is checked here
/// ([`crate::office::board::checked_board`]); the office server checks the rest and keeps the notes. The
/// answer is the view, its `board` as the server now has it, or with `refused` and `reason`.
pub(super) async fn use_office_board(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload.clone().unwrap_or(Value::Null);
    let fields = match crate::office::board::checked_board(&payload) {
        Ok(fields) => fields,
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    match ctx.services.office.use_board(fields).await {
        Ok(Ok(())) => reply(&ctx, &request, None, None),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// `BUILD_OFFICE_SNOWMAN { action, x?, z?, r?, id?, onto?, part?, on? }`: roll a snowball, move a
/// snowman, stack one on another, dress one, or send the snow plough out (`plow`), while the office is
/// dressed for the New Year. Only
/// the shape of each field is checked here (`action` one of `roll`, `move`, `stack`, `decorate`, `plow`;
/// `x`, `z`, `r` numbers; `id`, `onto` positive whole numbers; `part` text; `on` true or false); the
/// office server checks the rest. The fields given go on as they came (a null one as if absent) and
/// the answer is the view, its `snowmen` as the server now has them, or with `refused` and `reason`.
pub(super) async fn build_office_snowman(ctx: Ctx, request: Envelope) -> HandlerResult {
    let action = request.payload_str("action");
    let Some(action) = action.filter(|action| SNOWMAN_ACTIONS.contains(action)) else {
        ctx.error(
            &request,
            "action must be roll, move, stack, decorate or plow",
        );
        return Ok(());
    };
    let mut fields = Map::new();
    fields.insert("action".into(), action.into());
    for key in ["x", "z", "r", "id", "onto", "part", "on"] {
        let Some(value) = request.payload_value(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let (fits, what) = match key {
            "x" | "z" | "r" => (
                value.as_f64().is_some_and(f64::is_finite),
                "must be a number",
            ),
            "id" | "onto" => (
                value.as_u64().is_some_and(|id| id > 0),
                "must be a positive whole number",
            ),
            "part" => (value.is_string(), "must be text"),
            _ => (value.is_boolean(), "must be true or false"),
        };
        if !fits {
            ctx.error(&request, format!("{key} {what}"));
            return Ok(());
        }
        fields.insert(key.into(), value.clone());
    }
    match ctx.services.office.snowman(Value::Object(fields)).await {
        Ok(Ok(())) => reply(&ctx, &request, None, None),
        Ok(Err(refused)) => reply(&ctx, &request, Some(refused), None),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// What `BUILD_OFFICE_SNOWMAN` may ask for.
const SNOWMAN_ACTIONS: [&str; 5] = ["roll", "move", "stack", "decorate", "plow"];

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
    async fn a_slot_and_a_place_in_the_shop_are_checked_before_they_go_out() {
        let rig = TestRig::new();
        let router = rig.router();
        let place = json!({ "x": -0.5, "z": 0.1, "turn": 0.25 });
        for (id, kind, payload) in [
            (
                "b1",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": 2 }),
            ),
            (
                "b2",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": "" }),
            ),
            (
                "b3",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "place": place }),
            ),
            (
                "b4",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": "lamp.2", "place": "left" }),
            ),
            (
                "b5",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": "lamp.2", "place": { "x": 0, "z": 0 } }),
            ),
            (
                "b6",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": "lamp.2", "place": { "x": "0", "z": 0, "turn": 0 } }),
            ),
            (
                "b7",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": "lamp.2", "place": place }),
            ),
            (
                "b8",
                "BUY_OFFICE_ITEM",
                json!({ "item": "lamp.arm", "slot": null, "place": null }),
            ),
            (
                "e1",
                "EQUIP_OFFICE_ITEM",
                json!({ "slot": "lamp.2", "item": null, "place": place }),
            ),
            (
                "e2",
                "EQUIP_OFFICE_ITEM",
                json!({ "slot": "lamp.2", "item": "lamp.arm", "place": [0, 0, 0] }),
            ),
            (
                "e3",
                "EQUIP_OFFICE_ITEM",
                json!({ "slot": "lamp.2", "item": "lamp.arm", "place": place }),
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
        for id in ["b1", "b2"] {
            assert!(error(id).starts_with("slot"), "{id}");
        }
        for id in ["b3", "b4", "b5", "b6", "e1", "e2"] {
            assert!(error(id).starts_with("place"), "{id}");
        }
        // What is well formed goes out, and here finds no connected office.
        for id in ["b7", "b8", "e3"] {
            assert!(error(id).contains("not connected"), "{id}");
        }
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

    #[tokio::test]
    async fn the_music_box_needs_a_song_and_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        for (id, kind, payload) in [
            ("m1", "PLAY_OFFICE_SONG", json!({})),
            ("m2", "PLAY_OFFICE_SONG", json!({ "song": "" })),
            ("m3", "PLAY_OFFICE_SONG", json!({ "song": 5 })),
            ("m4", "PLAY_OFFICE_SONG", json!({ "song": "africa" })),
            ("m5", "BUY_OFFICE_COIN", json!({})),
        ] {
            router
                .handle("main", envelope(kind, Some(id), payload))
                .await;
            // A paired device is in the office as much as this computer is.
            assert_eq!(crate::remote::refusal(kind), None);
        }
        let sent = rig.sink.sent_to("main");
        for (id, part) in [
            ("m1", "song"),
            ("m2", "song"),
            ("m3", "song"),
            ("m4", "not connected"),
            ("m5", "not connected"),
        ] {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            let error = reply.payload.as_ref().unwrap()["error"].as_str().unwrap();
            assert!(error.contains(part), "{id}: {error}");
        }
    }

    #[tokio::test]
    async fn foosball_says_what_is_wrong_and_needs_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        let frame = "EXCHANGE_OFFICE_FOOSBALL_FRAME";
        let asked = [
            ("START_OFFICE_FOOSBALL", json!({}), "table"),
            (
                "START_OFFICE_FOOSBALL",
                json!({ "table": 1, "to": 5 }),
                "to ",
            ),
            (
                "START_OFFICE_FOOSBALL",
                json!({ "table": 1 }),
                "not connected",
            ),
            ("ACCEPT_OFFICE_FOOSBALL", json!({ "match": 0 }), "match"),
            ("LEAVE_OFFICE_FOOSBALL", json!({}), "match"),
            (
                "LEAVE_OFFICE_FOOSBALL",
                json!({ "match": 3 }),
                "not connected",
            ),
            (frame, json!({ "frame": [] }), "match"),
            (frame, json!({ "match": 3, "frame": ["x"] }), "frame"),
            (frame, json!({ "match": 3, "score": [1] }), "score"),
            (frame, json!({ "match": 3, "over": 1 }), "over"),
            (
                frame,
                json!({ "match": 3, "after": 0, "frame": [1.5], "score": [0, 1], "over": false }),
                "not connected",
            ),
        ];
        for (i, (kind, payload, _)) in asked.iter().enumerate() {
            let id = format!("f{i}");
            router
                .handle("main", envelope(kind, Some(&id), payload.clone()))
                .await;
            assert_eq!(crate::remote::refusal(kind), None);
        }
        let sent = rig.sink.sent_to("main");
        for (i, (kind, _, part)) in asked.iter().enumerate() {
            let id = format!("f{i}");
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(&id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            let error = reply.payload.as_ref().unwrap()["error"].as_str().unwrap();
            assert!(error.contains(part), "{id} {kind}: {error}");
        }
    }

    #[tokio::test]
    async fn walking_about_says_what_is_wrong_and_needs_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        let (roam, switch) = ("ROAM_IN_OFFICE", "SWITCH_OFFICE_ROOM_ITEM");
        let pose = json!({ "x": 1.5, "z": 2, "heading": 0 });
        let asked = [
            (roam, json!({}), "tab"),
            (roam, json!({ "tab": "" }), "tab"),
            (roam, json!({ "tab": "t", "pose": [1, 2] }), "pose"),
            (roam, json!({ "tab": "t", "start": 1 }), "start"),
            (roam, json!({ "tab": "t", "end": "yes" }), "end"),
            (
                roam,
                json!({ "tab": "t", "start": true, "pose": pose, "end": null }),
                "not connected",
            ),
            (switch, json!({ "on": true }), "id"),
            (switch, json!({ "id": 3 }), "on"),
            (switch, json!({ "id": 3, "on": false }), "not connected"),
        ];
        for (i, (kind, payload, _)) in asked.iter().enumerate() {
            let id = format!("w{i}");
            router
                .handle("main", envelope(kind, Some(&id), payload.clone()))
                .await;
            // Nothing of it opens on the computer, so a paired device is not refused.
            assert_eq!(crate::remote::refusal(kind), None);
        }
        let sent = rig.sink.sent_to("main");
        for (i, (kind, _, part)) in asked.iter().enumerate() {
            let id = format!("w{i}");
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(&id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            let error = reply.payload.as_ref().unwrap()["error"].as_str().unwrap();
            assert!(error.contains(part), "{id} {kind}: {error}");
        }
    }

    #[tokio::test]
    async fn a_snowman_request_says_what_is_wrong_and_needs_a_connected_office() {
        let rig = TestRig::new();
        let router = rig.router();
        for (id, payload) in [
            ("s1", json!({ "x": 1, "z": 1, "r": 0.2 })),
            ("s2", json!({ "action": "melt" })),
            ("s3", json!({ "action": 3 })),
            (
                "s4",
                json!({ "action": "roll", "x": "1", "z": 1, "r": 0.2 }),
            ),
            (
                "s5",
                json!({ "action": "roll", "x": 1, "z": true, "r": 0.2 }),
            ),
            (
                "s6",
                json!({ "action": "roll", "x": 1, "z": 1, "r": [0.2] }),
            ),
            ("s7", json!({ "action": "move", "id": 0, "x": 1, "z": 1 })),
            ("s8", json!({ "action": "move", "id": -2, "x": 1, "z": 1 })),
            ("s9", json!({ "action": "stack", "id": 2, "onto": 1.5 })),
            (
                "s10",
                json!({ "action": "decorate", "id": 2, "part": 4, "on": true }),
            ),
            (
                "s11",
                json!({ "action": "decorate", "id": 2, "part": "hat", "on": "yes" }),
            ),
            (
                "s12",
                json!({ "action": "roll", "x": 1, "z": 1, "r": 0.2, "id": null }),
            ),
        ] {
            router
                .handle("main", envelope("BUILD_OFFICE_SNOWMAN", Some(id), payload))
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
        for id in ["s1", "s2", "s3"] {
            assert!(error(id).starts_with("action"), "{id}");
        }
        assert!(error("s4").starts_with("x "));
        assert!(error("s5").starts_with("z "));
        assert!(error("s6").starts_with("r "));
        assert!(error("s7").starts_with("id "));
        assert!(error("s8").starts_with("id "));
        assert!(error("s9").starts_with("onto "));
        assert!(error("s10").starts_with("part "));
        assert!(error("s11").starts_with("on "));
        // A null field is as if absent: the request is whole and only waits for a connected office.
        assert!(error("s12").contains("not connected"));
        // Nothing of it opens on the computer, so a paired device is not refused.
        assert_eq!(crate::remote::refusal("BUILD_OFFICE_SNOWMAN"), None);
        assert_eq!(crate::remote::refusal("USE_OFFICE_BOARD"), None);
    }
}
