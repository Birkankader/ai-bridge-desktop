//! Handlers for the scheduled-message ("send later") engine: `scheduleMessage.ts`.
//!
//! * `SCHEDULE_MESSAGE`: create a reservation for a session, one-off or repeating;
//! * `CANCEL_SCHEDULED_MESSAGE`: cancel a reservation by id;
//! * `UPDATE_SCHEDULED_MESSAGE`: edit a reservation in place (message, time, pause, repeat);
//! * `GET_SCHEDULED_MESSAGES`: list a session's reservations;
//! * `RUN_SCHEDULED_MESSAGE`: send a reservation now;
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
use crate::scheduled::recurrence::{system_time_zone, Repeat};
use crate::scheduled::{kind, to_json, Patch, ScheduledMessage, MAX_REPEATING_PER_CHAT};
use crate::time::{iso_from_millis, iso_now, now_millis};
use serde_json::{Map, Value};

/// `SCHEDULE_MESSAGE`: persist + arm a reservation, then ACK with the created reservation.
///
/// With a `repeat` (`{ frequency, minute?, time?, weekday?, timeZone? }`) the message repeats and
/// the core works out `sendAt`, the first run, itself; a missing `timeZone` is the computer's.
pub(super) async fn schedule_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let repeating = request
        .payload_value("repeat")
        .is_some_and(|repeat| !repeat.is_null());
    let send_at = request.payload_non_empty_str("sendAt");
    let (Some(session_id), Some(message), true) = (
        request.payload_non_empty_str("sessionId"),
        request.payload_non_empty_str("message"),
        repeating || send_at.is_some(),
    ) else {
        ctx.error(&request, "sessionId, sendAt and message are required");
        return Ok(());
    };
    let message_kind = request.payload_str("kind").unwrap_or(kind::AUTO_RESUME);

    let mut repeat = None;
    let mut first_run = send_at.unwrap_or_default().to_owned();
    if repeating {
        if message_kind != kind::USER_SCHEDULED {
            ctx.error(&request, "Only a message you schedule can repeat.");
            return Ok(());
        }
        let parsed = match repeat_of(&request) {
            Ok(repeat) => repeat,
            Err(error) => {
                ctx.error(&request, &error);
                return Ok(());
            }
        };
        let Some(next) = parsed.next_after(now_millis()) else {
            ctx.error(&request, "The first run cannot be worked out.");
            return Ok(());
        };
        let held = ctx
            .services
            .scheduled
            .store()
            .read_for_session(session_id)
            .await
            .iter()
            .filter(|schedule| schedule.repeat.is_some())
            .count();
        if held >= MAX_REPEATING_PER_CHAT {
            ctx.error(
                &request,
                format!("A chat can have {MAX_REPEATING_PER_CHAT} repeating messages at most."),
            );
            return Ok(());
        }
        first_run = iso_from_millis(next);
        repeat = Some(parsed);
    }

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
        send_at: first_run,
        message: message.to_owned(),
        kind: message_kind.to_owned(),
        created_at: iso_now(),
        panel_id,
        repeat,
        ..ScheduledMessage::default()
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

/// The `repeat` a request carries, checked, with the computer's time zone when it names none.
fn repeat_of(request: &Envelope) -> Result<Repeat, String> {
    let Some(Value::Object(object)) = request.payload_value("repeat") else {
        return Err("repeat must be an object.".into());
    };
    let mut object = object.clone();
    let names_zone = object
        .get("timeZone")
        .and_then(Value::as_str)
        .is_some_and(|zone| !zone.trim().is_empty());
    if !names_zone {
        // A computer whose zone has no name (a bare container) runs on UTC, which the row shows.
        let zone = system_time_zone().unwrap_or_else(|| "UTC".to_owned());
        object.insert("timeZone".into(), zone.into());
    }
    let repeat: Repeat = serde_json::from_value(Value::Object(object))
        .map_err(|error| format!("repeat is not valid: {error}"))?;
    repeat
        .validate()
        .map_err(|error| format!("repeat: {error}"))?;
    Ok(repeat)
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

/// `UPDATE_SCHEDULED_MESSAGE`: edit a reservation in place (message, sendAt, `paused`, `repeat`)
/// by id, then ACK. A missing id/session errors; an unknown id is a no-op (still ACKed) since the
/// list may have changed under the editor. `repeat: null` makes the message a one-off one (and
/// `sendAt` is then its time).
pub(super) async fn update_scheduled_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        ctx.error(&request, "sessionId and id are required");
        return Ok(());
    };
    let repeat = match request.payload_value("repeat") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::Object(_)) => match repeat_of(&request) {
            Ok(repeat) => match serde_json::to_value(repeat) {
                Ok(value) => Some(Some(value)),
                Err(error) => {
                    ctx.error(&request, error.to_string());
                    return Ok(());
                }
            },
            Err(error) => {
                ctx.error(&request, &error);
                return Ok(());
            }
        },
        Some(_) => {
            ctx.error(&request, "repeat must be an object or null.");
            return Ok(());
        }
    };
    let patch = Patch {
        message: request.payload_str("message").map(str::to_owned),
        send_at: request.payload_str("sendAt").map(str::to_owned),
        paused: request.payload_bool("paused"),
        repeat,
    };
    ctx.services
        .scheduled
        .edit_scheduled_message(session_id, id, &patch)
        .await?;
    ctx.ack(&request, Map::new());
    Ok(())
}

/// `RUN_SCHEDULED_MESSAGE`: send a reservation now through the same one-window delivery as a due
/// run, then ACK. An error says why it could not be handed to a window.
pub(super) async fn run_scheduled_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        ctx.error(&request, "sessionId and id are required");
        return Ok(());
    };
    match ctx
        .services
        .scheduled
        .run_scheduled_message(session_id, id, &ctx.connection)
        .await
    {
        Ok(()) => ctx.ack(&request, Map::new()),
        Err(error) => ctx.error(&request, &error.0),
    }
    Ok(())
}

/// `SCHEDULED_MESSAGE_DELIVERED`: the selected window reports normal send-path admission. Only
/// successful admission removes a one-off reservation (a repeating one moves to its next run). A
/// rejected admission releases the recipient claim for a later attach, without starting an
/// automatic retry loop. Missing `delivered` retains legacy success semantics. `occurrence` is the
/// run the window was handed, echoed. There is no reply.
pub(super) async fn scheduled_message_delivered(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        return Ok(());
    };
    let delivered = request.payload_bool("delivered") != Some(false);
    let reservation = ctx
        .services
        .scheduled
        .settle_scheduled_delivery(
            session_id,
            id,
            &ctx.connection,
            request.payload_non_empty_str("occurrence"),
            delivered,
        )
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
    // A window that attaches asks for the list: a repeating run whose delivery was out with a window
    // that is gone is taken up again here instead of waiting for the next start of the app.
    ctx.services
        .scheduled
        .restore_schedules_for_session(session_id)
        .await;
    let schedules = ctx
        .services
        .scheduled
        .store()
        .read_raw_for_session(session_id)
        .await;
    ctx.ack(&request, fields([("schedules", Value::Array(schedules))]));
    Ok(())
}
