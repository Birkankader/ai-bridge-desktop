//! What a review needs of the session driver.
//!
//! The Node code imported `sendControlResponseToProcess` (`claude-process.ts`) and `sendAfterTurn`
//! (`afterTurn.ts`) straight into `resolveDiff.ts`, and its tests replaced them with module mocks.
//! Here the review states what it needs as a trait the session driver implements
//! ([`crate::chat::ChatDriver`]), which is what lets the review be tested without a CLI and lets
//! the driver own the review without the review owning the driver.

use async_trait::async_trait;
use serde_json::Value;

#[async_trait]
pub trait ReviewLink: Send + Sync {
    /// Write a `control_response` to the session's CLI: `response` is the envelope's `response`
    /// (`{subtype: "success", request_id, response: {...}}`).
    ///
    /// `true` when it reached the CLI. A CLI that is gone, or a pipe that cannot be written, is
    /// `false`, and the review then stays open for as long as the user has it.
    async fn send_control_response(&self, session_id: &str, response: Value) -> bool;

    /// Hold `content` for Claude until the turn it belongs to is over (`sendAfterTurn`).
    fn send_after_turn(&self, session_id: &str, content: &str);
}
