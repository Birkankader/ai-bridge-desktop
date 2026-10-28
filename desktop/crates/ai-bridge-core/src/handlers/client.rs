//! `CLIENT_INFO`, `CLIENT_ERROR`, `PANEL_FOCUSED` (`clientInfo.ts`, `clientError.ts`, `panelFocused.ts`).
//!
//! All three are fire-and-forget: the webview never waits for an answer.

use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};

/// The window reports its `navigator.userAgent`, for the browser line of About.
pub(super) async fn client_info(ctx: Ctx, request: Envelope) -> HandlerResult {
    if let Some(user_agent) = request.payload_non_empty_str("userAgent") {
        ctx.services
            .connections
            .set_user_agent(&ctx.connection, user_agent);
    }
    Ok(())
}

/// The webview's single error boundary reports here; the error is logged locally with the
/// webview's own stack. `source` says which hook caught it (`render`, `window.onerror`,
/// `unhandledrejection`) and is kept as sent.
pub(super) async fn client_error(ctx: Ctx, request: Envelope) -> HandlerResult {
    let text = |key: &str| request.payload_non_empty_str(key);
    tracing::error!(
        target: "webview",
        connection = %ctx.connection,
        origin = "webview",
        layer = "frontend",
        source = text("source").unwrap_or(""),
        stack = text("stack").unwrap_or(""),
        component_stack = text("componentStack").unwrap_or(""),
        "{}",
        text("message").unwrap_or("Unknown client error")
    );
    Ok(())
}

/// The webview reports that its window just gained focus, so panel-scoped pushes can be routed to
/// the panel the user is looking at.
pub(super) async fn panel_focused(ctx: Ctx, request: Envelope) -> HandlerResult {
    if let Some(panel_id) = request.payload_non_empty_str("panelId") {
        ctx.services.connections.set_last_focused(panel_id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    #[tokio::test]
    async fn client_info_remembers_the_user_agent_of_that_window() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "w1",
                envelope("CLIENT_INFO", None, json!({ "userAgent": "UA-1" })),
            )
            .await;
        assert_eq!(
            rig.services
                .connections
                .client("w1")
                .unwrap()
                .user_agent
                .as_deref(),
            Some("UA-1")
        );
    }

    #[tokio::test]
    async fn client_info_ignores_a_missing_or_empty_user_agent() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "w1",
                envelope("CLIENT_INFO", None, json!({ "userAgent": "" })),
            )
            .await;
        router
            .handle("w1", envelope("CLIENT_INFO", None, json!({})))
            .await;
        assert_eq!(
            rig.services.connections.client("w1").unwrap().user_agent,
            None
        );
    }

    #[tokio::test]
    async fn panel_focused_updates_the_focus_stack() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("a", envelope("CLIENT_INFO", None, json!({})))
            .await;
        router
            .handle("b", envelope("CLIENT_INFO", None, json!({})))
            .await;
        router
            .handle(
                "a",
                envelope("PANEL_FOCUSED", None, json!({ "panelId": "a" })),
            )
            .await;
        router
            .handle(
                "b",
                envelope("PANEL_FOCUSED", None, json!({ "panelId": "b" })),
            )
            .await;
        assert_eq!(
            rig.services.connections.last_focused().as_deref(),
            Some("b")
        );
        router
            .handle("b", envelope("PANEL_FOCUSED", None, json!({})))
            .await;
        assert_eq!(
            rig.services.connections.last_focused().as_deref(),
            Some("b")
        );
    }

    #[tokio::test]
    async fn client_error_answers_nothing() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "w1",
                envelope(
                    "CLIENT_ERROR",
                    None,
                    json!({ "message": "boom", "stack": "at x", "source": "render" }),
                ),
            )
            .await;
        // Nothing went back, and no connection-ready signal either (it was dropped with the socket).
        assert!(rig.sink.sent_to("w1").is_empty());
    }
}
