//! Voice control's messages; the work is in [`crate::voice_control`].

use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::voice_control::store::HISTORY_FILE_NAME;
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

fn done(
    ctx: &Ctx,
    request: &Envelope,
    result: Result<Map<String, Value>, String>,
) -> HandlerResult {
    match result {
        Ok(payload) => ctx.ack(request, payload),
        Err(error) => ctx.error(request, error),
    }
    Ok(())
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// `OPEN_VOICE_CONTROL`: show the bar.
pub(super) async fn open(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ctx.services.host.open_voice_control().await;
    done(
        &ctx,
        &request,
        result.map(|()| Map::new()).map_err(|e| e.to_string()),
    )
}

/// `CLOSE_VOICE_CONTROL`: end the work and take the bar away.
pub(super) async fn close(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.voice_control.close();
    let result = ctx.services.host.close_voice_control().await;
    done(
        &ctx,
        &request,
        result.map(|()| Map::new()).map_err(|e| e.to_string()),
    )
}

/// A length in logical pixels that a page asks its window to have.
fn length(request: &Envelope, key: &str, most: f64) -> Option<f64> {
    request
        .payload_value(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(40.0, most))
}

/// `RESIZE_VOICE_CARD`: the card is as high as what it shows.
pub(super) async fn resize_card(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(height) = length(&request, "height", 4_000.0) else {
        ctx.error(&request, "height is required");
        return Ok(());
    };
    let result = ctx.services.host.resize_voice_card(height).await;
    done(
        &ctx,
        &request,
        result.map(|()| Map::new()).map_err(|e| e.to_string()),
    )
}

/// `RESIZE_VOICE_CONTROL`: the bar is as large as what it shows.
pub(super) async fn resize(ctx: Ctx, request: Envelope) -> HandlerResult {
    let size = |key: &str| length(&request, key, 900.0);
    let (Some(width), Some(height)) = (size("width"), size("height")) else {
        ctx.error(&request, "width and height are required");
        return Ok(());
    };
    let result = ctx.services.host.resize_voice_control(width, height).await;
    done(
        &ctx,
        &request,
        result.map(|()| Map::new()).map_err(|e| e.to_string()),
    )
}

/// `FOCUS_VOICE_CONTROL`: the bar's text box takes the keyboard, or gives it back.
pub(super) async fn focus(ctx: Ctx, request: Envelope) -> HandlerResult {
    let wanted = request.payload_value("focused") == Some(&Value::Bool(true));
    let result = ctx.services.host.focus_voice_control(wanted).await;
    done(
        &ctx,
        &request,
        result.map(|()| Map::new()).map_err(|e| e.to_string()),
    )
}

/// `START_VOICE_CONTROL`: the bar is there; start the helper that sees and moves the desktop.
pub(super) async fn start(ctx: Ctx, request: Envelope) -> HandlerResult {
    let control = &ctx.services.voice_control;
    control.attend(&ctx.connection);
    done(
        &ctx,
        &request,
        control.start().map(|()| object(control.view())),
    )
}

/// `SEND_VOICE_COMMAND`: words of the user.
pub(super) async fn command(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(text) = request.payload_non_empty_str("text") else {
        ctx.error(&request, "There are no words.");
        return Ok(());
    };
    let text: String = text.chars().take(4_000).collect();
    let spoken = request.payload_value("spoken") == Some(&Value::Bool(true));
    let (began, ended) = (ago(&request, "beganAgoMs"), ago(&request, "endedAgoMs"));
    let result = ctx.services.voice_control.hear(&text, spoken, began, ended);
    done(
        &ctx,
        &request,
        result.map(|taken| object(json!({ "taken": taken }))),
    )
}

/// The moment that `request` says was so long ago: when the user began or ended what it carries.
fn ago(request: &Envelope, field: &str) -> Instant {
    let ago = request
        .payload_value(field)
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(120_000);
    let now = Instant::now();
    now.checked_sub(Duration::from_millis(ago)).unwrap_or(now)
}

/// `SEND_VOICE_AUDIO`: speech for a live model. The bar sends one after another, each once the one
/// before was answered.
pub(super) async fn audio(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session) = ctx.services.voice_control.session() else {
        ctx.error(
            &request,
            "Voice control is not open any more. Open it again.",
        );
        return Ok(());
    };
    if let Some(audio) = request.payload_non_empty_str("audio") {
        use base64::Engine;
        let Ok(pcm) = base64::engine::general_purpose::STANDARD.decode(audio) else {
            ctx.error(&request, "The sound is not valid.");
            return Ok(());
        };
        if request.payload_str("state") == Some("begin") {
            session.voice_begins();
        }
        session.voice_goes_on(&pcm);
    }
    let text = request.payload_non_empty_str("text");
    let taken = match request.payload_str("state").unwrap_or_default() {
        "end" => session.voice_ends(text, ago(&request, "beganAgoMs")),
        "drop" => {
            session.voice_drops();
            false
        }
        "words" => {
            session.voice_words(text.unwrap_or_default());
            true
        }
        _ => true,
    };
    ctx.ack(&request, object(json!({ "taken": taken })));
    Ok(())
}

/// `CONTROL_VOICE`: the bar's buttons.
pub(super) async fn control(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session) = ctx.services.voice_control.session() else {
        ctx.error(
            &request,
            "Voice control is not open any more. Open it again.",
        );
        return Ok(());
    };
    let id = request.payload_value("id").and_then(Value::as_u64);
    match request.payload_str("action").unwrap_or_default() {
        "stop" => session.stop(),
        "pause" => session.hold(true),
        "resume" => session.hold(false),
        "listening" => session.listening(),
        "clear" => session.forget_conversation(),
        "stop_watching" => session.stop_watching(),
        "all_windows" => {
            if let Err(error) = session.one_window(false).await {
                ctx.error(&request, error);
                return Ok(());
            }
        }
        "close_card" => {
            session.close_card();
        }
        "copy_card" => {
            if let Err(error) = session.copy_card().await {
                ctx.error(&request, error);
                return Ok(());
            }
        }
        "copy_answer" => {
            if let Err(error) = session.copy_answer().await {
                ctx.error(&request, error);
                return Ok(());
            }
        }
        answer @ ("yes" | "no") if id.is_some() => {
            session.answer(id, answer == "yes");
        }
        _ => {
            ctx.error(&request, "There is no such action.");
            return Ok(());
        }
    }
    ctx.ack(&request, Map::new());
    Ok(())
}

/// `GET_VOICE_CONTROL`: the choices, the state, the history and the local speech engine.
pub(super) async fn get(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.ack(&request, everything(&ctx));
    Ok(())
}

fn everything(ctx: &Ctx) -> Map<String, Value> {
    let control = &ctx.services.voice_control;
    let mut all = object(control.store.view());
    all.insert("state".into(), control.view());
    all.insert("history".into(), json!(control.store.history()));
    all.insert("speech".into(), control.speech.view());
    all.insert(
        "historyFile".into(),
        json!(ctx.services.paths.data_dir().join(HISTORY_FILE_NAME)),
    );
    all
}

/// `SAVE_VOICE_CONTROL`: change the choices a patch names; `clearHistory` empties the history. A
/// shortcut another program holds is saved all the same and told as `shortcutError`.
pub(super) async fn save(ctx: Ctx, request: Envelope) -> HandlerResult {
    let control = &ctx.services.voice_control;
    let before = control.store.config();
    if let Some(Value::Object(patch)) = request.payload_value("patch") {
        if let Err(error) = control.store.patch(patch) {
            ctx.error(&request, error);
            return Ok(());
        }
    }
    if request.payload_value("clearHistory") == Some(&Value::Bool(true)) {
        control.store.clear_history();
    }
    let after = control.store.config();
    if before.local_model != after.local_model || before.speech != after.speech {
        control.speech.stop().await;
    }
    if before.for_helper() != after.for_helper() {
        control.set_up();
    }
    if before.place != after.place && control.session().is_some() {
        // The open bar goes there.
        let _ = ctx.services.host.open_voice_control().await;
    }
    let shortcut = if before.shortcut == after.shortcut {
        None
    } else {
        ctx.services.apply_voice_shortcut().await.err()
    };
    let mut all = everything(&ctx);
    all.insert("shortcutError".into(), json!(shortcut));
    ctx.services
        .broadcast(MessageType::VOICE_CONTROL_EVENT, object(control.view()));
    ctx.ack(&request, all);
    Ok(())
}

/// `INSTALL_SPEECH_ENGINE`: download the local engine and one model; the progress is pushed.
pub(super) async fn install_speech(ctx: Ctx, request: Envelope) -> HandlerResult {
    let control = &ctx.services.voice_control;
    let name = request
        .payload_non_empty_str("model")
        .map_or_else(|| control.local_model(), str::to_owned);
    let result = control.speech.install(&name).await;
    if result.is_ok() {
        ctx.services
            .broadcast(MessageType::VOICE_CONTROL_EVENT, object(control.view()));
    }
    done(
        &ctx,
        &request,
        result.map(|()| object(control.speech.view())),
    )
}

/// `REMOVE_SPEECH_ENGINE`: delete one model, or the engine with all of them.
pub(super) async fn remove_speech(ctx: Ctx, request: Envelope) -> HandlerResult {
    let control = &ctx.services.voice_control;
    let result = control
        .speech
        .remove(request.payload_non_empty_str("model"))
        .await;
    ctx.services
        .broadcast(MessageType::VOICE_CONTROL_EVENT, object(control.view()));
    done(
        &ctx,
        &request,
        result.map(|()| object(control.speech.view())),
    )
}
