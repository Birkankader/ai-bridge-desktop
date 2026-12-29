//! Access from another device, from Settings: `GET_REMOTE_ACCESS`, `UPDATE_REMOTE_ACCESS`,
//! `CREATE_REMOTE_PAIRING_CODE` and `DELETE_REMOTE_DEVICE`. The rules are in [`crate::remote`]. A paired
//! device never reaches these: the transport refuses them ([`crate::remote::refusal`]).

use super::fields;
use crate::protocol::Envelope;
use crate::remote::RemoteUpdate;
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;

pub(super) async fn get_remote_access(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.ack(&request, ctx.services.remote.view());
    Ok(())
}

pub(super) async fn update_remote_access(ctx: Ctx, request: Envelope) -> HandlerResult {
    let port = match request.payload_value("port") {
        Some(value) => match value.as_u64().and_then(|port| u16::try_from(port).ok()) {
            Some(port) => Some(port),
            None => {
                ctx.error(&request, "The port must be a number from 1024 to 65535.");
                return Ok(());
            }
        },
        None => None,
    };
    let host_name = request.payload_value("hostName").map(|value| match value {
        Value::String(name) => Some(name.clone()),
        _ => None,
    });
    let update = RemoteUpdate {
        enabled: request.payload_bool("enabled"),
        address: request.payload_str("address").map(str::to_owned),
        port,
        host_name,
    };
    match ctx
        .services
        .remote
        .update(ctx.services.host.as_ref(), update)
        .await
    {
        Ok(()) => ctx.ack(&request, ctx.services.remote.view()),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// The one message that carries the code: to the window that asked, and only as this ACK.
pub(super) async fn create_remote_pairing_code(ctx: Ctx, request: Envelope) -> HandlerResult {
    // Absent is false, what a code always gave: the settings page sends its choice every time.
    let content_hidden = request.payload_bool("contentHidden").unwrap_or(false);
    match ctx.services.remote.create_pairing_code(content_hidden) {
        Ok((code, expires_at)) => ctx.ack(
            &request,
            fields([("code", code.into()), ("expiresAt", expires_at.into())]),
        ),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

pub(super) async fn delete_remote_device(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = request.payload_non_empty_str("id") else {
        ctx.error(&request, "id is required");
        return Ok(());
    };
    match ctx.services.remote.delete_device(id) {
        Ok(_) => ctx.ack(&request, ctx.services.remote.view()),
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    #[tokio::test]
    async fn settings_turn_it_on_make_a_code_and_turn_it_off() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("GET_REMOTE_ACCESS", Some("r0"), json!({})))
            .await;
        router
            .handle(
                "main",
                envelope(
                    "UPDATE_REMOTE_ACCESS",
                    Some("r1"),
                    json!({ "enabled": true }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("CREATE_REMOTE_PAIRING_CODE", Some("r2"), json!({})),
            )
            .await;
        router
            .handle(
                "main",
                envelope(
                    "UPDATE_REMOTE_ACCESS",
                    Some("r3"),
                    json!({ "enabled": false }),
                ),
            )
            .await;
        let sent = rig.sink.sent_to("main");
        let ack = |id: &str| {
            sent.iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"))
                .payload
                .clone()
                .unwrap()
        };
        assert_eq!(ack("r0")["enabled"], false);
        assert_eq!(ack("r0")["listening"], json!(null));
        assert_eq!(ack("r1")["enabled"], true);
        assert_eq!(ack("r1")["listening"], "127.0.0.1:47830");
        assert_eq!(ack("r2")["code"].as_str().unwrap().len(), 9);
        assert_eq!(ack("r3")["listening"], json!(null));
        // The code went to the window that asked, and nothing announced carries it.
        let code = ack("r2")["code"].as_str().unwrap().to_owned();
        for pushed in rig.sink.broadcasts() {
            assert!(!serde_json::to_string(&pushed).unwrap().contains(&code));
        }
    }

    #[tokio::test]
    async fn a_port_that_is_not_one_is_refused() {
        let rig = TestRig::new();
        let router = rig.router();
        for port in [json!("x"), json!(70000), json!(80)] {
            router
                .handle(
                    "main",
                    envelope("UPDATE_REMOTE_ACCESS", Some("r"), json!({ "port": port })),
                )
                .await;
        }
        let sent = rig.sink.sent_to("main");
        assert_eq!(sent.iter().filter(|e| e.kind == "ERROR").count(), 3);
    }
}
