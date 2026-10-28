//! Handlers for the scheduled-message ("send later") engine: `scheduleMessage.ts`.
//!
//! * `SCHEDULE_MESSAGE`: create a reservation for a session;
//! * `CANCEL_SCHEDULED_MESSAGE`: cancel a reservation by id;
//! * `UPDATE_SCHEDULED_MESSAGE`: edit a reservation in place;
//! * `GET_SCHEDULED_MESSAGES`: list a session's reservations;
//! * `SCHEDULED_MESSAGE_DELIVERED`: the window that was handed a due reservation reports what
//!   became of it.
//!
//! ACK/ERROR conventions follow the other request handlers: a request that cannot be understood is
//! an `ERROR { requestId, error }`, and a failure of the engine reaches the router, which reports
//! it the same way. Local scheduling never depends on sponsor status or a remote service.

use super::fields;
use crate::protocol::{Envelope, MessageType};
use crate::recovery::AutoResumeStatus;
use crate::router::{Ctx, HandlerResult};
use crate::scheduled::{kind, to_json, Patch, ScheduledMessage};
use crate::time::iso_now;
use serde_json::{Map, Value};

/// `SCHEDULE_MESSAGE`: persist + arm a reservation, then ACK with the created reservation.
pub(super) async fn schedule_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(session_id), Some(send_at), Some(message)) = (
        request.payload_non_empty_str("sessionId"),
        request.payload_non_empty_str("sendAt"),
        request.payload_non_empty_str("message"),
    ) else {
        ctx.error(&request, "sessionId, sendAt and message are required");
        return Ok(());
    };

    // Record which window set the reservation (read from the connection registry, not the
    // payload, so it always reflects the actual requesting window). Delivery prefers this window.
    // A window is its own panel in the desktop app.
    let panel_id = ctx
        .services
        .connections
        .contains(&ctx.connection)
        .then(|| ctx.connection.clone());

    let reservation = ScheduledMessage {
        id: uuid::Uuid::new_v4().to_string(),
        session_id: session_id.to_owned(),
        send_at: send_at.to_owned(),
        message: message.to_owned(),
        kind: request
            .payload_str("kind")
            .unwrap_or(kind::AUTO_RESUME)
            .to_owned(),
        created_at: iso_now(),
        panel_id,
        extra: Map::new(),
    };
    ctx.services
        .scheduled
        .schedule_message(reservation.clone())
        .await?;

    ctx.ack(
        &request,
        fields([("scheduledMessage", to_json(&reservation))]),
    );
    Ok(())
}

/// The `sessionId` and `id` a request names, or the error it is answered with.
fn target_of(request: &Envelope) -> Option<(&str, &str)> {
    Some((
        request.payload_non_empty_str("sessionId")?,
        request.payload_non_empty_str("id")?,
    ))
}

/// `CANCEL_SCHEDULED_MESSAGE`: clear a reservation's timer + remove it, then ACK.
pub(super) async fn cancel_scheduled_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        ctx.error(&request, "sessionId and id are required");
        return Ok(());
    };
    ctx.services
        .scheduled
        .cancel_schedule(session_id, id)
        .await?;
    ctx.ack(&request, Map::new());
    Ok(())
}

/// `UPDATE_SCHEDULED_MESSAGE`: edit a reservation in place (message and/or sendAt) by id, then
/// ACK. A missing id/session errors; an unknown id is a no-op (still ACKed) since the list may
/// have changed under the editor.
pub(super) async fn update_scheduled_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        ctx.error(&request, "sessionId and id are required");
        return Ok(());
    };
    let patch = Patch {
        message: request.payload_str("message").map(str::to_owned),
        send_at: request.payload_str("sendAt").map(str::to_owned),
    };
    ctx.services
        .scheduled
        .edit_scheduled_message(session_id, id, &patch)
        .await?;
    ctx.ack(&request, Map::new());
    Ok(())
}

/// `SCHEDULED_MESSAGE_DELIVERED`: the selected window reports normal send-path admission. Only
/// successful admission removes the reservation. A rejected admission releases the recipient claim
/// for a later attach, without starting an automatic retry loop. Missing `delivered` retains
/// legacy success semantics. There is no reply.
pub(super) async fn scheduled_message_delivered(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        return Ok(());
    };
    let delivered = request.payload_bool("delivered") != Some(false);
    let reservation = ctx
        .services
        .scheduled
        .settle_scheduled_delivery(session_id, id, &ctx.connection, delivered)
        .await;
    if let (false, Some(reservation)) = (delivered, reservation) {
        if reservation.kind == kind::AUTO_RESUME {
            ctx.services.sessions.broadcast_to_session(
                session_id,
                MessageType::AUTO_RESUME_STATUS,
                AutoResumeStatus::failed(
                    session_id,
                    id,
                    "The scheduled message could not be sent.",
                )
                .to_payload(),
                None,
            );
        }
    }
    Ok(())
}

/// `GET_SCHEDULED_MESSAGES`: return a session's current reservation list (ACK).
pub(super) async fn get_scheduled_messages(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        ctx.error(&request, "sessionId is required");
        return Ok(());
    };
    let schedules = ctx
        .services
        .scheduled
        .store()
        .read_raw_for_session(session_id)
        .await;
    ctx.ack(&request, fields([("schedules", Value::Array(schedules))]));
    Ok(())
}
