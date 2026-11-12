//! The browser preview's messages. The rules are in [`crate::preview`]; the window is the host's.
//!
//! * `OPEN_PREVIEW { url }` answers `ACK { status: 'ok', url }` with the address it went to, or
//!   `{ status: 'error', error }`;
//! * `SET_PREVIEW_PICKING { on }` and `CLOSE_PREVIEW` answer `{ status: 'ok' | 'error', error? }`;
//! * `SET_PREVIEW_BOUNDS { x, y, width, height }` or `{ hidden: true }` says where the window draws
//!   its preview, and answers the same way;
//! * `GET_PREVIEW_STATE { sessionId? }` answers `{ status: 'ok', open, picking, url?, ports, defaultHost }`.

use super::fields;
use crate::preview::{parse_bounds, ports_of_processes, state_answer};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};

fn answer(ctx: &Ctx, request: &Envelope, result: Result<(), String>) {
    let ack = match result {
        Ok(()) => fields([("status", "ok".into())]),
        Err(error) => fields([("status", "error".into()), ("error", error.into())]),
    };
    ctx.ack(request, ack);
}

pub(super) async fn open_preview(ctx: Ctx, request: Envelope) -> HandlerResult {
    let typed = request.payload_str("url").unwrap_or_default();
    let ack = match ctx.services.previews.open(&ctx.connection, typed).await {
        Ok(url) => fields([("status", "ok".into()), ("url", url.into())]),
        Err(error) => fields([("status", "error".into()), ("error", error.into())]),
    };
    ctx.ack(&request, ack);
    Ok(())
}

pub(super) async fn set_preview_picking(ctx: Ctx, request: Envelope) -> HandlerResult {
    let on = request.payload_bool("on") == Some(true);
    let result = ctx.services.previews.set_picking(&ctx.connection, on).await;
    answer(&ctx, &request, result);
    Ok(())
}

pub(super) async fn close_preview(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx
        .services
        .previews
        .close(&ctx.connection)
        .await
        .map_err(|error| error.to_string());
    answer(&ctx, &request, result);
    Ok(())
}

pub(super) async fn set_preview_bounds(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match parse_bounds(request.payload_object()) {
        Ok(bounds) => {
            ctx.services
                .previews
                .set_bounds(&ctx.connection, bounds)
                .await
        }
        Err(error) => Err(error),
    };
    answer(&ctx, &request, result);
    Ok(())
}

pub(super) async fn get_preview_state(ctx: Ctx, request: Envelope) -> HandlerResult {
    let ports = request
        .payload_non_empty_str("sessionId")
        .map(|session| ports_of_processes(&ctx.services.native, session))
        .unwrap_or_default();
    ctx.ack(
        &request,
        state_answer(&ctx.services.previews, &ctx.connection, &ports),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::host::{HostError, PreviewEvent};
    use crate::protocol::MessageType;
    use crate::testing::{envelope, HostCall, TestRig};
    use serde_json::{json, Value};

    async fn ack(rig: &TestRig, kind: &str, payload: Value) -> Value {
        let id = format!("r-{kind}");
        rig.router()
            .handle("w", envelope(kind, Some(&id), payload))
            .await;
        let sent = rig.sink.sent_to("w");
        let answer = sent
            .iter()
            .rev()
            .find(|e| e.request_id.as_deref() == Some(id.as_str()))
            .expect("an answer");
        answer.payload.clone().expect("a payload")
    }

    fn picks(rig: &TestRig) -> Vec<Value> {
        rig.sink
            .sent_to("w")
            .iter()
            .filter(|e| e.kind == MessageType::PREVIEW_ELEMENT_PICKED.as_str())
            .map(|e| e.payload.clone().expect("a payload"))
            .collect()
    }

    const PICK: &str = r##"{"selector":"#save","text":"Save","html":"<button id=\"save\">Save</button>","url":"http://localhost:3000/"}"##;

    #[tokio::test]
    async fn the_host_opens_what_the_user_typed_as_a_checked_address() {
        let rig = TestRig::new();
        let answer = ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["url"], "http://localhost:3000/");
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::OpenPreview(
                "w".into(),
                "http://localhost:3000/".into()
            )]
        );

        // Refused before the host hears of it.
        for url in [
            "file:///C:/x",
            "javascript:alert(1)",
            "http://tauri.localhost/",
        ] {
            let answer = ack(&rig, "OPEN_PREVIEW", json!({ "url": url })).await;
            assert_eq!(answer["status"], "error", "{url}");
        }
        assert_eq!(rig.host.calls().len(), 1);
    }

    #[tokio::test]
    async fn a_host_that_cannot_open_it_is_an_answer_not_a_state() {
        let rig = TestRig::new();
        rig.host.fail_with(HostError::Failed("no webview".into()));
        let answer = ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;
        assert_eq!(answer["status"], "error");
        assert_eq!(answer["error"], "no webview");
        let state = ack(&rig, "GET_PREVIEW_STATE", json!({})).await;
        assert_eq!(state["open"], false);
    }

    #[tokio::test]
    async fn a_pick_reaches_the_composer_only_when_the_user_asked_for_one() {
        let rig = TestRig::new();
        ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;

        // The page talks by itself: nothing arrives.
        rig.host
            .fire_preview("w", PreviewEvent::Picked(PICK.into()));
        assert!(picks(&rig).is_empty());

        assert_eq!(
            ack(&rig, "SET_PREVIEW_PICKING", json!({ "on": true })).await["status"],
            "ok"
        );
        assert!(rig
            .host
            .calls()
            .contains(&HostCall::SetPreviewPicking("w".into(), true)));
        rig.host
            .fire_preview("w", PreviewEvent::Picked(PICK.into()));
        let got = picks(&rig);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["selector"], "#save");
        assert_eq!(got[0]["url"], "http://localhost:3000/");

        // One pick, one turn: a second one is the page talking by itself again.
        rig.host
            .fire_preview("w", PreviewEvent::Picked(PICK.into()));
        assert_eq!(picks(&rig).len(), 1);
        assert_eq!(
            ack(&rig, "GET_PREVIEW_STATE", json!({})).await["picking"],
            false
        );
    }

    #[tokio::test]
    async fn escape_and_a_new_page_end_picking_without_a_pick() {
        let rig = TestRig::new();
        ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;
        ack(&rig, "SET_PREVIEW_PICKING", json!({ "on": true })).await;
        rig.host.fire_preview("w", PreviewEvent::PickCancelled);
        assert_eq!(
            ack(&rig, "GET_PREVIEW_STATE", json!({})).await["picking"],
            false
        );

        ack(&rig, "SET_PREVIEW_PICKING", json!({ "on": true })).await;
        rig.host.fire_preview(
            "w",
            PreviewEvent::Navigated("http://localhost:3000/next".into()),
        );
        let state = ack(&rig, "GET_PREVIEW_STATE", json!({})).await;
        assert_eq!(state["picking"], false);
        assert_eq!(state["url"], "http://localhost:3000/next");
        assert!(picks(&rig).is_empty());
    }

    #[tokio::test]
    async fn picking_needs_a_preview_and_a_closed_window_ends_it() {
        let rig = TestRig::new();
        let answer = ack(&rig, "SET_PREVIEW_PICKING", json!({ "on": true })).await;
        assert_eq!(answer["status"], "error");
        assert!(rig.host.calls().is_empty());

        ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;
        rig.host.fire_preview("w", PreviewEvent::Closed);
        assert_eq!(
            ack(&rig, "GET_PREVIEW_STATE", json!({})).await["open"],
            false
        );
        let answer = ack(&rig, "SET_PREVIEW_PICKING", json!({ "on": true })).await;
        assert_eq!(answer["status"], "error");
    }

    #[tokio::test]
    async fn a_chat_window_that_goes_away_takes_its_preview_with_it() {
        let rig = TestRig::new();
        ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;
        rig.services.previews.connection_gone("w");
        for _ in 0..50 {
            if rig
                .host
                .calls()
                .contains(&HostCall::ClosePreview("w".into()))
            {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("the preview was not closed: {:?}", rig.host.calls());
    }

    /// The panel says where its preview is drawn, before a preview is open too; what is not a place
    /// on a screen never reaches the host.
    #[tokio::test]
    async fn the_panel_places_and_hides_its_preview_and_nonsense_is_refused() {
        let rig = TestRig::new();
        let place = json!({ "x": 320.4, "y": 88, "width": 640, "height": 480.6 });
        assert_eq!(ack(&rig, "SET_PREVIEW_BOUNDS", place).await["status"], "ok");
        assert_eq!(
            ack(&rig, "SET_PREVIEW_BOUNDS", json!({ "hidden": true })).await["status"],
            "ok"
        );
        // A viewport with no area is a hidden one.
        let flat = json!({ "x": 0, "y": 0, "width": 640, "height": 0 });
        assert_eq!(ack(&rig, "SET_PREVIEW_BOUNDS", flat).await["status"], "ok");
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::SetPreviewBounds("w".into(), Some([320, 88, 640, 481])),
                HostCall::SetPreviewBounds("w".into(), None),
                HostCall::SetPreviewBounds("w".into(), None),
            ]
        );
        for nonsense in [
            json!({}),
            json!({ "x": -1, "y": 0, "width": 10, "height": 10 }),
            json!({ "x": 0, "y": 0, "width": "wide", "height": 10 }),
            json!({ "x": 0, "y": 0, "width": 1e9, "height": 10 }),
            json!({ "x": 0, "y": 0, "width": 10 }),
            json!({ "hidden": "yes" }),
        ] {
            let answer = ack(&rig, "SET_PREVIEW_BOUNDS", nonsense.clone()).await;
            assert_eq!(answer["status"], "error", "{nonsense}");
        }
        assert_eq!(rig.host.calls().len(), 3);
    }

    #[tokio::test]
    async fn a_pick_goes_to_the_window_that_owns_the_preview_and_no_other() {
        let rig = TestRig::new();
        ack(&rig, "OPEN_PREVIEW", json!({ "url": "3000" })).await;
        ack(&rig, "SET_PREVIEW_PICKING", json!({ "on": true })).await;
        rig.host
            .fire_preview("w", PreviewEvent::Picked(PICK.into()));
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .all(|e| e.kind != MessageType::PREVIEW_ELEMENT_PICKED.as_str()));
        assert_eq!(picks(&rig).len(), 1);
    }
}
