//! Handlers for the scheduled-message ("send later") engine: `scheduleMessage.ts`.
//!
//! * `SCHEDULE_MESSAGE`: create a reservation for a session, one-off or repeating;
//! * `CANCEL_SCHEDULED_MESSAGE`: cancel a reservation by id;
//! * `UPDATE_SCHEDULED_MESSAGE`: edit a reservation in place (message, time, pause, repeat);
//! * `GET_SCHEDULED_MESSAGES`: list a session's reservations;
//! * `RUN_SCHEDULED_MESSAGE`: send a reservation now.
//!
//! And the core's own send of a due message ([`scheduled_sender`]): the `SEND_MESSAGE` handler,
//! run with no window behind it.
//!
//! ACK/ERROR conventions follow the other request handlers: a request that cannot be understood is
//! an `ERROR { requestId, error }`, and a failure of the engine reaches the router, which reports
//! it the same way. Local scheduling never depends on sponsor status or a remote service.

use super::fields;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::scheduled::recurrence::{system_time_zone, Repeat};
use crate::scheduled::{
    kind, to_json, ChatSender, FindFuture, Found, Patch, ScheduledMessage, ScheduledSend,
    SendFuture, MAX_REPEATING_PER_CHAT,
};
use crate::services::Services;
use crate::time::{iso_from_millis, iso_now, now_millis};
use serde_json::{Map, Value};
use std::sync::{Arc, Weak};

/// The longest name a scheduled task may have.
const TITLE_LIMIT: usize = 200;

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
    // The chat's folder and mode go with it, so the core can send it with no window on the chat.
    let working_dir = request
        .payload_non_empty_str("workingDir")
        .map(str::to_owned)
        .or_else(|| {
            ctx.services
                .sessions
                .get_session(session_id)
                .map(|record| record.working_dir)
                .filter(|dir| !dir.is_empty())
        });
    let input_mode = request
        .payload_non_empty_str("inputMode")
        .map(str::to_owned);

    let mut reservation = ScheduledMessage {
        id: uuid::Uuid::new_v4().to_string(),
        session_id: session_id.to_owned(),
        send_at: first_run,
        message: message.to_owned(),
        kind: message_kind.to_owned(),
        created_at: iso_now(),
        panel_id,
        working_dir,
        input_mode,
        repeat,
        ..ScheduledMessage::default()
    };
    // A scheduled task has a name of its own, shown on the Scheduled tasks page in place of the
    // start of its message. It is a key of the entry like any other this build does not model.
    if let Some(title) = request
        .payload_non_empty_str("title")
        .map(str::trim)
        .filter(|title| !title.is_empty() && title.len() <= TITLE_LIMIT)
    {
        reservation.extra.insert("title".into(), title.into());
    }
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
    // A task's name is a key of the entry the scheduler does not model, so it is changed as the
    // JSON it is: a text sets it, null or an empty text takes it away. Checked before anything is
    // written, and written before the edit below, whose broadcast then carries it.
    let title = match request.payload_value("title") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(title)) => {
            let title = title.trim();
            if title.len() > TITLE_LIMIT {
                ctx.error(&request, "The name is too long.");
                return Ok(());
            }
            Some((!title.is_empty()).then(|| title.to_owned()))
        }
        Some(_) => {
            ctx.error(&request, "title must be a text or null.");
            return Ok(());
        }
    };
    if let Some(title) = title {
        ctx.services
            .scheduled
            .store()
            .modify(session_id, id, |object| {
                match title {
                    Some(title) => object.insert("title".into(), title.into()),
                    None => object.remove("title"),
                };
                Ok(())
            })
            .await?;
    }
    let patch = Patch {
        message: request.payload_str("message").map(str::to_owned),
        send_at: request.payload_str("sendAt").map(str::to_owned),
        paused: request.payload_bool("paused"),
        repeat,
        input_mode: request
            .payload_non_empty_str("inputMode")
            .map(str::to_owned),
    };
    ctx.services
        .scheduled
        .edit_scheduled_message(session_id, id, &patch)
        .await?;
    ctx.ack(&request, Map::new());
    Ok(())
}

/// `RUN_SCHEDULED_MESSAGE`: send a reservation now, the way a due run is sent, then ACK once the
/// chat took it. An error says why it could not be sent.
pub(super) async fn run_scheduled_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some((session_id, id)) = target_of(&request) else {
        ctx.error(&request, "sessionId and id are required");
        return Ok(());
    };
    match ctx
        .services
        .scheduled
        .run_scheduled_message(session_id, id)
        .await
    {
        Ok(()) => ctx.ack(&request, Map::new()),
        Err(error) => ctx.error(&request, &error.0),
    }
    Ok(())
}

/// `GET_ALL_SCHEDULED_MESSAGES`: every chat's reservations, as stored, keyed by session id. For the
/// Scheduled tasks page, which lists what is scheduled across chats; nothing is armed or changed.
pub(super) async fn get_all_scheduled_messages(ctx: Ctx, request: Envelope) -> HandlerResult {
    let schedules = ctx.services.scheduled.store().read_all().await;
    ctx.ack(&request, fields([("schedules", Value::Object(schedules))]));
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

// --- the core's own send ----------------------------------------------------------------------

/// The name the core's sends of scheduled messages go under. No window has it, so nothing is
/// subscribed or answered under it: the answer of the send is read back ([`Ctx::detached`]).
const SCHEDULED_CONNECTION: &str = "scheduled-messages";

/// What sends a due scheduled message: the `SEND_MESSAGE` handler, with the chat's folder, the
/// message and the run's id, as a window would send it. One queue, one path: the message waits behind
/// a running reply like any other, and the chat's views see it arrive.
pub(crate) fn scheduled_sender(services: &Arc<Services>) -> Arc<dyn ChatSender> {
    Arc::new(CoreSender {
        services: Arc::downgrade(services),
    })
}

struct CoreSender {
    /// Weak: the services own the scheduler that owns this.
    services: Weak<Services>,
}

impl ChatSender for CoreSender {
    fn send(&self, send: ScheduledSend) -> SendFuture {
        let services = self.services.upgrade();
        Box::pin(async move {
            let services = services.ok_or_else(|| "The app is closing.".to_owned())?;
            // The office counts what people at the computer ask for; a schedule's turn is nobody's.
            crate::office::usage::mark_scheduled(&send.user_message_id);
            let mut payload = Map::new();
            payload.insert("sessionId".into(), send.session_id.into());
            payload.insert("workingDir".into(), send.working_dir.into());
            payload.insert("content".into(), send.message.into());
            payload.insert("userMessageId".into(), send.user_message_id.clone().into());
            if let Some(mode) = send.input_mode {
                payload.insert("inputMode".into(), mode.into());
            }
            if send.held {
                // The copy a built-in chat holds from before a restart is this message: the send
                // takes it out instead of adding a second one.
                payload.insert("heldMessageId".into(), send.user_message_id.into());
            }
            let mut request = Envelope::to_connection(MessageType::SEND_MESSAGE, payload, None);
            request.request_id = Some(uuid::Uuid::new_v4().to_string());
            let (ctx, replies) = Ctx::detached(services, SCHEDULED_CONNECTION);
            let handled = super::chat::send_message(ctx, request).await;
            let answers = replies.lock().unwrap_or_else(|p| p.into_inner()).clone();
            for answer in answers {
                let refused = answer.kind == MessageType::ERROR.as_str()
                    || answer.payload_str("status") == Some("error");
                if refused {
                    return Err(answer
                        .payload_str("error")
                        .unwrap_or("The chat did not take the message.")
                        .to_owned());
                }
            }
            handled.map_err(|error| error.0)
        })
    }

    fn find(&self, session_id: &str, working_dir: &str, user_message_id: &str) -> FindFuture {
        let services = self.services.upgrade();
        let (session_id, working_dir, user_message_id) = (
            session_id.to_owned(),
            working_dir.to_owned(),
            user_message_id.to_owned(),
        );
        Box::pin(async move {
            let Some(services) = services else {
                return Found::No;
            };
            let waiting = services
                .tasks
                .limiter()
                .snapshot()
                .tasks
                .iter()
                .any(|task| {
                    task.session_id == session_id
                        && task.user_message_id.as_deref() == Some(user_message_id.as_str())
                });
            if waiting {
                return Found::Admitted;
            }
            let held = services
                .native_queue
                .held_messages(&session_id)
                .iter()
                .any(|entry| entry["userMessageId"].as_str() == Some(user_message_id.as_str()));
            if held {
                return Found::Held;
            }
            let store = &services.native.store;
            if !store.exists(&working_dir, &session_id) {
                return Found::No;
            }
            // A built-in chat records every message it started; a CLI chat's queue is not kept
            // across a restart, so there is nothing more to look at for one.
            let started = store.read(&working_dir, &session_id).is_ok_and(|records| {
                records.iter().any(|record| {
                    record["event"]["type"] == "turn_started"
                        && record["event"]["messageId"].as_str() == Some(user_message_id.as_str())
                })
            });
            if started {
                Found::Admitted
            } else {
                Found::No
            }
        })
    }

    fn working_dir(&self, session_id: &str) -> Option<String> {
        let services = self.services.upgrade()?;
        if let Some(dir) = services
            .sessions
            .get_session(session_id)
            .map(|record| record.working_dir)
            .filter(|dir| !dir.is_empty())
        {
            return Some(dir);
        }
        // A built-in chat names its folder in its own metadata.
        if !crate::native::store::valid_id(session_id) {
            return None;
        }
        let folders = services.native.store.project_directories().ok()?;
        folders.iter().find_map(|folder| {
            let bytes = std::fs::read(folder.join(session_id).join("metadata.json")).ok()?;
            let metadata: Value = serde_json::from_slice(&bytes).ok()?;
            let cwd = metadata["cwd"].as_str().filter(|cwd| !cwd.is_empty())?;
            Some(crate::projects::working_dir::plain_working_dir(cwd))
        })
    }

    fn live_input_mode(&self, session_id: &str) -> Option<String> {
        let services = self.services.upgrade()?;
        services
            .sessions
            .get_process(session_id)
            .and_then(|_| services.sessions.get_input_mode(session_id))
    }
}
