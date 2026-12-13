//! Agent runtimes ("harnesses") a chat can run on, and finding the program behind each.
//!
//! `claude` is the Claude Code CLI itself. The others are third-party agents that speak the Agent
//! Client Protocol (ACP) over stdio; the app runs them through the ACP bridge
//! (`ai-bridge-agent-tools acp-bridge`), which presents them to the rest of the app as a
//! Claude-style stream-json process. Each one is started with the official command its own users
//! would type in a terminal; nothing here depends on an SDK.
//!
//! | Module | Ports (`backend/src/...`) |
//! |---|---|
//! | this file | `shared/harness.ts` |
//! | [`sessions`] | `core/features/harness-sessions.ts` (the write side and `resolveSessionHarness`; the read side is [`crate::sessions::locations`]) |
//! | [`locator`] | `core/features/harness-locator.ts` |
//! | [`dsh_patch`] | `core/features/dsh-provider-patch.ts` |
//! | [`launch`] | `core/harness-launch.ts`, `core/features/agent-mcp-launch.ts` |
//! | [`status`] | `core/handlers/getHarnessStatus.ts` |
//!
//! The handlers are in [`crate::handlers`] (`GET_HARNESS_STATUS`, `INSTALL_HARNESS`).

pub mod dsh_patch;
pub mod launch;
pub mod locator;
pub mod sessions;
pub mod status;

use serde_json::{json, Map, Value};

/// Every runtime a chat can run on (`HARNESS_IDS`).
pub const HARNESS_IDS: [&str; 5] = ["claude", "opencode", "deepseek", "codex", "native"];

/// The runtime a chat runs on when nothing says otherwise (`DEFAULT_HARNESS`).
///
/// The built-in runtime is the product's own agent and the default on a clean
/// install; Claude Code and the ACP runtimes are optional adapters. A chat that
/// already recorded a harness keeps it (`sessions::resolve_session_harness`).
pub const DEFAULT_HARNESS: &str = "native";

pub fn is_harness_id(value: &str) -> bool {
    HARNESS_IDS.contains(&value)
}

/// `isAcpHarness`: every runtime but Claude Code itself.
pub fn is_acp_harness(value: &str) -> bool {
    matches!(value, "opencode" | "deepseek" | "codex")
}

/// The ACP runtimes, in the order of [`HARNESS_IDS`].
pub fn acp_harnesses() -> impl Iterator<Item = &'static str> {
    HARNESS_IDS.into_iter().filter(|id| is_acp_harness(id))
}

/// Product names, shown as they are in every UI language (`HARNESS_LABELS`).
pub fn harness_label(harness: &str) -> &'static str {
    match harness {
        "native" => "AI Bridge",
        "opencode" => "OpenCode",
        "deepseek" => "DeepSeek Harness",
        "codex" => "Codex",
        _ => "Claude Code",
    }
}

/// The command that serves each harness over ACP stdio, as its project documents it
/// (`HARNESS_ACP_COMMANDS`). Empty for a runtime that is not an ACP harness.
///
/// The Codex CLI has no ACP command of its own; `codex-acp` is the ACP adapter the Agent Client
/// Protocol project publishes for it. It runs Codex's own app server and signs in with what
/// `codex login` saved, so a chat runs the same Codex as the terminal.
pub fn acp_command(harness: &str) -> &'static [&'static str] {
    match harness {
        "opencode" => &["opencode", "acp"],
        "deepseek" => &["dsh", "--profile", "acp"],
        "codex" => &["codex-acp"],
        _ => &[],
    }
}

/// Where users install each harness from, for "not found" guidance (`HARNESS_INSTALL_HINTS`).
pub fn install_hint(harness: &str) -> &'static str {
    match harness {
        "opencode" => "npm install -g @opencode/cli",
        "deepseek" => "npm install -g @deepseek-ai/dsh",
        "codex" => "npm install -g @agentclientprotocol/codex-acp",
        _ => "",
    }
}

/// The npm package each harness ships as, built by its project from its GitHub repository. The app
/// installs this into its own data directory when the harness is missing (`HARNESS_NPM_PACKAGES`).
pub fn npm_package(harness: &str) -> &'static str {
    match harness {
        "opencode" => "@opencode/cli",
        "deepseek" => "@deepseek-ai/dsh",
        "codex" => "@agentclientprotocol/codex-acp",
        _ => "",
    }
}

/// The command a user signs a harness in with in a terminal, for one that refuses to start a
/// session until they have. Empty when the harness names none.
pub fn sign_in_command(harness: &str) -> &'static str {
    match harness {
        "codex" => "codex login",
        _ => "",
    }
}

/// Where a harness was found (`HarnessSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarnessSource {
    /// The location the user entered in Settings (`harnessPaths`).
    Setting,
    /// The `AI_BRIDGE_HARNESS_COMMAND` environment override.
    Env,
    /// The copy the app installed under `~/.ai-bridge/harnesses`.
    Managed,
    /// The command on PATH, as a terminal would run it.
    Path,
}

impl HarnessSource {
    pub fn as_str(self) -> &'static str {
        match self {
            HarnessSource::Setting => "setting",
            HarnessSource::Env => "env",
            HarnessSource::Managed => "managed",
            HarnessSource::Path => "path",
        }
    }
}

/// One row of the Connection page's harness list (`HarnessStatus`, `GET_HARNESS_STATUS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessStatus {
    pub harness: String,
    pub installed: bool,
    pub source: Option<HarnessSource>,
    /// The executable, script or source folder that runs.
    pub location: Option<String>,
    /// First line of `<command> --version`.
    pub version: Option<String>,
    /// Why a configured location or the version probe failed.
    pub error: Option<String>,
    /// The app can install it with one click.
    pub installable: bool,
}

impl HarnessStatus {
    /// The wire object, with the fields in the order the Node objects had them: a harness that was
    /// not found lists `installable` before its `error`, every other row after `version`.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("harness".into(), json!(self.harness));
        out.insert("installed".into(), json!(self.installed));
        if self.source.is_none() {
            out.insert("installable".into(), json!(self.installable));
            if let Some(error) = &self.error {
                out.insert("error".into(), json!(error));
            }
            return Value::Object(out);
        }
        if let Some(source) = self.source {
            out.insert("source".into(), json!(source.as_str()));
        }
        if let Some(location) = &self.location {
            out.insert("location".into(), json!(location));
        }
        if let Some(version) = &self.version {
            out.insert("version".into(), json!(version));
        }
        if let Some(error) = &self.error {
            out.insert("error".into(), json!(error));
        }
        out.insert("installable".into(), json!(self.installable));
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_third_party_runtimes_are_acp_harnesses() {
        assert!(!is_acp_harness("claude"));
        assert!(is_acp_harness("opencode") && is_acp_harness("deepseek"));
        assert!(is_acp_harness("codex") && is_harness_id("codex"));
        assert!(!is_acp_harness("native"));
        assert!(!is_acp_harness("bogus") && !is_harness_id("bogus"));
        assert_eq!(
            acp_harnesses().collect::<Vec<_>>(),
            ["opencode", "deepseek", "codex"]
        );
    }

    #[test]
    fn each_harness_is_served_by_the_command_its_project_documents() {
        assert_eq!(acp_command("opencode"), ["opencode", "acp"]);
        assert_eq!(acp_command("deepseek"), ["dsh", "--profile", "acp"]);
        assert_eq!(acp_command("codex"), ["codex-acp"]);
        assert_eq!(npm_package("opencode"), "@opencode/cli");
        assert_eq!(npm_package("deepseek"), "@deepseek-ai/dsh");
        assert_eq!(npm_package("codex"), "@agentclientprotocol/codex-acp");
        assert_eq!(harness_label("deepseek"), "DeepSeek Harness");
        assert_eq!(harness_label("codex"), "Codex");
        assert_eq!(install_hint("opencode"), "npm install -g @opencode/cli");
        assert_eq!(
            install_hint("codex"),
            "npm install -g @agentclientprotocol/codex-acp"
        );
        assert_eq!(sign_in_command("codex"), "codex login");
        assert_eq!(sign_in_command("opencode"), "");
    }

    #[test]
    fn a_status_row_leaves_out_what_it_does_not_know() {
        let missing = HarnessStatus {
            harness: "opencode".into(),
            installed: false,
            source: None,
            location: None,
            version: None,
            error: None,
            installable: true,
        };
        assert_eq!(
            missing.to_json().to_string(),
            r#"{"harness":"opencode","installed":false,"installable":true}"#
        );
        let refused = HarnessStatus {
            error: Some("C:/nowhere does not exist.".into()),
            ..missing.clone()
        };
        assert_eq!(
            refused.to_json().to_string(),
            r#"{"harness":"opencode","installed":false,"installable":true,"error":"C:/nowhere does not exist."}"#
        );
        let found = HarnessStatus {
            installed: true,
            source: Some(HarnessSource::Managed),
            location: Some("C:/h/bin.js".into()),
            version: Some("1.2.3".into()),
            error: Some("x".into()),
            ..missing
        };
        assert_eq!(
            found.to_json().to_string(),
            r#"{"harness":"opencode","installed":true,"source":"managed","location":"C:/h/bin.js","version":"1.2.3","error":"x","installable":true}"#
        );
    }
}
