//! Starting with the computer: `GET_START_WITH_SYSTEM` and `SET_START_WITH_SYSTEM`. The system keeps
//! the choice, so there is no setting of ours beside it. Voice control needs the app running to
//! answer its shortcut, and that is what this is for; it never opens the microphone.

use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{json, Map, Value};

async fn answer(ctx: &Ctx, request: &Envelope) {
    match ctx.services.host.starts_with_system().await {
        Ok(state) => {
            let state = json!({ "available": state.is_some(), "enabled": state == Some(true) });
            let Value::Object(state) = state else {
                return ctx.ack(request, Map::new());
            };
            ctx.ack(request, state);
        }
        Err(error) => ctx.error(request, error),
    }
}

pub(super) async fn get(ctx: Ctx, request: Envelope) -> HandlerResult {
    answer(&ctx, &request).await;
    Ok(())
}

pub(super) async fn set(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(on) = request.payload_value("enabled").and_then(Value::as_bool) else {
        ctx.error(&request, "enabled must be true or false.");
        return Ok(());
    };
    match ctx.services.host.set_starts_with_system(on).await {
        Ok(()) => answer(&ctx, &request).await,
        Err(error) => ctx.error(&request, error),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    #[tokio::test]
    async fn it_is_off_until_the_user_turns_it_on() {
        let rig = TestRig::new();
        let router = rig.router();
        for (kind, id, payload) in [
            ("GET_START_WITH_SYSTEM", "r0", json!({})),
            ("SET_START_WITH_SYSTEM", "r1", json!({ "enabled": true })),
            ("SET_START_WITH_SYSTEM", "r2", json!({ "enabled": false })),
            ("SET_START_WITH_SYSTEM", "r3", json!({})),
        ] {
            router
                .handle("main", envelope(kind, Some(id), payload))
                .await;
        }
        let answers: Vec<_> = rig
            .sink
            .sent_to("main")
            .into_iter()
            .map(|e| (e.kind.clone(), e.payload.clone().unwrap_or_default()))
            .collect();
        let enabled: Vec<_> = answers[..3]
            .iter()
            .map(|(_, p)| p["enabled"].clone())
            .collect();
        assert_eq!(enabled, [false, true, false]);
        assert_eq!(answers[3].0, "ERROR");
    }
}
