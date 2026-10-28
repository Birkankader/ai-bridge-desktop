//! `RESTART_BACKEND`: `restartBackend.ts`.
//!
//! The Node handler answered and then exited with code 75 a moment later, and the launcher started
//! the backend again. In the desktop app the core is not a process of its own and the app does not
//! restart: what the user asked for is a fresh start of everything the core runs, which is
//! [`Services::restart_core`].

use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::Map;
use std::time::Duration;

/// How long the answer gets to flush before the restart begins (`setTimeout(..., 300)`).
const FLUSH_DELAY: Duration = Duration::from_millis(300);

/// Answer first, so the window's request resolves before anything is torn down; the restart
/// follows after a short delay.
pub(super) async fn restart_backend(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.ack(&request, Map::new());
    let services = std::sync::Arc::clone(&ctx.services);
    tokio::spawn(async move {
        tokio::time::sleep(FLUSH_DELAY).await;
        services.restart_core().await;
    });
    Ok(())
}
