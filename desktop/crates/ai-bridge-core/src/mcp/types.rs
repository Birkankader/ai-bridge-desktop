//! The MCP words the UI and the CLI share: statuses, scopes, transports and the sign-in states.
//!
//! Ports `backend/src/shared/mcp.ts` (mirrored 1:1 by `webview/src/shared/mcp.ts`). The values are
//! the wire strings; the enums here only name them so the Rust code cannot misspell one.
//!
//! A server is carried as a [`JsonObject`] (a `serde_json::Map` that keeps the order of its keys)
//! and not as a struct: the Node code built each entry from the CLI's own text or JSON and left
//! out the keys it did not know (`tools` of a `claude mcp get` entry, say), and the UI tells
//! "absent" from "empty". Original data preservation also asks that a config read from a settings
//! file reach the UI as it was written, with every key it holds.

use serde_json::{Map, Value};

/// A JSON object whose key order is the order of insertion, like a JavaScript object literal.
pub type JsonObject = Map<String, Value>;

/// Runtime connection status of an MCP server (`McpServerStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServerStatus {
    Connected,
    Failed,
    /// The server requires authentication before it can connect.
    NeedsAuth,
    /// A connection attempt is in progress.
    Pending,
    /// Manually disabled by the user (`disabledMcpServers`). Not reported by the CLI.
    Disabled,
}

impl McpServerStatus {
    pub const ALL: [McpServerStatus; 5] = [
        McpServerStatus::Connected,
        McpServerStatus::Failed,
        McpServerStatus::NeedsAuth,
        McpServerStatus::Pending,
        McpServerStatus::Disabled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Failed => "failed",
            Self::NeedsAuth => "needs-auth",
            Self::Pending => "pending",
            Self::Disabled => "disabled",
        }
    }

    /// The status a wire word names, if it is one of ours.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == word)
    }
}

/// The config scope a server belongs to (`McpServerScope`); the list is grouped by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServerScope {
    /// `.mcp.json` in the project root.
    Project,
    /// Local project-level config (`projects[cwd]` of `~/.claude.json`).
    Local,
    /// User-level config in `~/.claude.json`.
    User,
    /// Managed by claude.ai (connectors such as Gmail, Calendar, Notion).
    ClaudeAi,
    Managed,
    Enterprise,
}

impl McpServerScope {
    pub const ALL: [McpServerScope; 6] = [
        McpServerScope::Project,
        McpServerScope::Local,
        McpServerScope::User,
        McpServerScope::ClaudeAi,
        McpServerScope::Managed,
        McpServerScope::Enterprise,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Local => "local",
            Self::User => "user",
            Self::ClaudeAi => "claudeai",
            Self::Managed => "managed",
            Self::Enterprise => "enterprise",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.as_str() == word)
    }
}

/// Transport protocol of an MCP server (`McpTransportType`).
pub mod transport {
    pub const STDIO: &str = "stdio";
    pub const HTTP: &str = "http";
    /// Server-Sent Events (legacy, deprecated upstream).
    pub const SSE: &str = "sse";
    pub const WS: &str = "ws";
    /// A claude.ai managed connector (OAuth through the claude.ai org URL, no "Clear auth").
    pub const CLAUDEAI_PROXY: &str = "claudeai-proxy";
}

/// Lifecycle of a GUI-driven `claude mcp login` run, pushed as `MCP_SERVER_AUTHENTICATION_STATUS`
/// (`McpAuthenticationState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpAuthenticationState {
    Starting,
    AwaitingCallback,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
}

impl McpAuthenticationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::AwaitingCallback => "awaiting-callback",
            Self::Verifying => "verifying",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed-out",
        }
    }

    /// The run is over: nothing more is reported for it.
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::TimedOut
        )
    }
}

/// `{ ...pairs }` in order, as an object literal. A key given twice keeps its first position and
/// its last value, like a repeated key of an object literal.
pub fn object<const N: usize>(pairs: [(&str, Value); N]) -> JsonObject {
    pairs
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_round_trip() {
        for status in McpServerStatus::ALL {
            assert_eq!(McpServerStatus::from_word(status.as_str()), Some(status));
        }
        for scope in McpServerScope::ALL {
            assert_eq!(McpServerScope::from_word(scope.as_str()), Some(scope));
        }
        assert_eq!(McpServerStatus::from_word("something-new"), None);
        assert_eq!(McpServerScope::from_word("dynamic"), None);
    }

    #[test]
    fn the_wire_words_are_the_shared_ones() {
        assert_eq!(McpServerStatus::NeedsAuth.as_str(), "needs-auth");
        assert_eq!(McpServerScope::ClaudeAi.as_str(), "claudeai");
        assert_eq!(
            McpAuthenticationState::AwaitingCallback.as_str(),
            "awaiting-callback"
        );
        assert_eq!(McpAuthenticationState::TimedOut.as_str(), "timed-out");
    }

    #[test]
    fn only_the_last_four_states_are_finished() {
        assert!(!McpAuthenticationState::Starting.is_finished());
        assert!(!McpAuthenticationState::AwaitingCallback.is_finished());
        assert!(!McpAuthenticationState::Verifying.is_finished());
        assert!(McpAuthenticationState::Succeeded.is_finished());
        assert!(McpAuthenticationState::Failed.is_finished());
        assert!(McpAuthenticationState::Cancelled.is_finished());
        assert!(McpAuthenticationState::TimedOut.is_finished());
    }
}
