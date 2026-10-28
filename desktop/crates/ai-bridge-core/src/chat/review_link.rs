//! The session driver as the review sees it.
//!
//! A review answers a permission request with a `control_response` and may hold a notice for Claude
//! until its turn ends; both are the driver's to do ([`crate::review::ReviewLink`]).

use super::ChatDriver;
use crate::review::ReviewLink;
use async_trait::async_trait;
use serde_json::Value;

#[async_trait]
impl ReviewLink for ChatDriver {
    async fn send_control_response(&self, session_id: &str, response: Value) -> bool {
        self.send_control_response_to_process(session_id, response)
            .await
    }

    fn send_after_turn(&self, session_id: &str, content: &str) {
        self.held.send_after_turn(session_id, content);
    }
}
