//! The terminal panel's handlers: the user's own shells, per window.
//!
//! Every answer is an `ACK` with a `status`, so a failure is shown in the panel
//! instead of surfacing as a bridge error. `TERMINAL_WRITE` is fire-and-forget:
//! keystrokes must not wait for a reply.

use super::fields;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{json, Value};

fn ack_error(ctx: &Ctx, request: &Envelope, error: impl std::fmt::Display) {
    // A fire-and-forget message (no requestId) has nobody waiting for an answer.
    if request.request_id.is_none() {
        return;
    }
    ctx.ack(
        request,
        fields([
            ("status", json!("error")),
            ("error", json!(error.to_string())),
        ]),
    );
}

fn ack_ok(ctx: &Ctx, request: &Envelope) {
    if request.request_id.is_some() {
        ctx.ack(request, fields([("status", json!("ok"))]));
    }
}

fn dimension(request: &Envelope, key: &str, fallback: u16) -> u16 {
    request
        .payload_value(key)
        .and_then(Value::as_u64)
        .filter(|value| (2..=1000).contains(value))
        .map(|value| value as u16)
        .unwrap_or(fallback)
}

/// `TERMINAL_OPEN { workingDir, cols, rows, command? }`: one shell of the user's own, or with
/// `command` one line the user chose, run by that shell.
pub(super) async fn open(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        ack_error(&ctx, &request, "workingDir is required");
        return Ok(());
    };
    // `terminalShell` is a program to launch, so it is honoured from the global
    // settings only (a project file is never read for it).
    let merged = ctx.services.settings.read_merged(None).await;
    let shell = merged
        .settings
        .get("terminalShell")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    match ctx.services.terminals.open(
        &ctx.connection,
        working_dir,
        shell.as_deref(),
        request.payload_non_empty_str("command"),
        dimension(&request, "cols", 80),
        dimension(&request, "rows", 24),
    ) {
        Ok(terminal) => {
            ctx.ack(
                &request,
                fields([("status", json!("ok")), ("terminal", terminal)]),
            );
        }
        Err(error) => ack_error(&ctx, &request, error),
    }
    Ok(())
}

/// `TERMINAL_WRITE { terminalId, data }`: one keystroke batch.
///
/// It is answered when the request carries a request id, because the panel keeps one
/// write in flight per terminal and only sends the next batch after this one is done.
pub(super) async fn write(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(id), Some(data)) = (
        request.payload_non_empty_str("terminalId"),
        request.payload_str("data"),
    ) else {
        ack_error(&ctx, &request, "terminalId and data are required");
        return Ok(());
    };
    match ctx.services.terminals.write(&ctx.connection, id, data) {
        Ok(()) => ack_ok(&ctx, &request),
        Err(error) => ack_error(&ctx, &request, error),
    }
    Ok(())
}

/// `TERMINAL_RESIZE { terminalId, cols, rows }`.
pub(super) async fn resize(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = request.payload_non_empty_str("terminalId") else {
        ack_error(&ctx, &request, "terminalId is required");
        return Ok(());
    };
    match ctx.services.terminals.resize(
        &ctx.connection,
        id,
        dimension(&request, "cols", 80),
        dimension(&request, "rows", 24),
    ) {
        Ok(()) => ack_ok(&ctx, &request),
        Err(error) => ack_error(&ctx, &request, error),
    }
    Ok(())
}

/// `TERMINAL_CLOSE { terminalId }`.
pub(super) async fn close(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(id) = request.payload_non_empty_str("terminalId") else {
        ack_error(&ctx, &request, "terminalId is required");
        return Ok(());
    };
    if ctx.services.terminals.close(&ctx.connection, id) {
        ack_ok(&ctx, &request);
    } else {
        ack_error(&ctx, &request, "No such terminal in this window");
    }
    Ok(())
}
