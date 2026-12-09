//! The office, from its page, its notice and Settings: `GET_OFFICE` and `UPDATE_OFFICE`. The rules are
//! in [`crate::office`].

use crate::office::OfficeUpdate;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;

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
        // Every window hears of the change.
        assert!(rig
            .sink
            .broadcasts()
            .iter()
            .any(|e| e.kind == "OFFICE_CHANGED"));
    }
}
