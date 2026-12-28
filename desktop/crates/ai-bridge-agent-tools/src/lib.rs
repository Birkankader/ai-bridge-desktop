//! AI Bridge agent tools: helper processes the app starts next to a chat.
//!
//! Replaces `agent-tools.mjs` of the Node backend (`backend/src/agent-tools/`). The binary
//! `ai-bridge-agent-tools` has the same subcommands and flags:
//!
//! * `computer-use-mcp [--text-screenshots]` - a stdio MCP server with screenshot, mouse and keyboard
//!   tools and the window tree ([`computer_use`]).
//! * `web-mcp [--text-screenshots]` - a stdio MCP server with web page and shader tools in a headless
//!   Chrome or Edge ([`web`]).
//! * `acp-bridge --harness <id> [claude flags...]` - runs a third-party agent over the Agent Client
//!   Protocol while speaking the Claude CLI's stream-json on stdio ([`acp`]).
//! * `run [claude -p flags...] [prompt]` - the built-in agent from a console ([`headless`]); the `aib`
//!   command runs it.
//! * `turkish-speech <engine folder> <model folder>` - the Turkish speech model of the app's voice control,
//!   over a private protocol ([`turkish_speech`]).
//!
//! `--text-screenshots` is for a model that does not read images: screenshots and shader output then come
//! back as a text description ([`ai_bridge_core::images`]).
//!
//! The MCP servers are written by hand ([`mcp`]): JSON-RPC 2.0, one message per line. Their server
//! names, tool names, input schemas and result texts are the Node servers', so a chat that moves
//! from the plugin to the app sees the same tools.

pub mod acp;
pub mod browser_tab;
pub mod computer_use;
pub mod headless;
pub mod jsfmt;
pub mod layout;
pub mod mcp;
pub mod private_dir;
pub mod review;
pub mod stop;
pub mod turkish_speech;
pub mod web;
