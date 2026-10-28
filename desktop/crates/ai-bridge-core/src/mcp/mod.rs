//! MCP server management: the list, the detail, add/remove/enable, the registry search and the GUI
//! sign-in. This is R3a of ADR section 9.
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | [`types`] | `shared/mcp.ts` |
//! | [`config_files`] | `features/mcp-config-files.ts` |
//! | [`env_expansion`] | `features/mcp-env-expansion.ts` |
//! | [`parser`] | `features/mcp-parser.ts` (the text of `claude mcp list` / `get`) |
//! | [`status`] | `features/mcp-status.ts` (`mcp_status` of a live CLI: the fast path, see its header) |
//! | [`manager`] | `features/mcp-manager.ts` (the list, reconnect, enable, add, remove, logout) |
//! | [`tools`], [`client`] | `features/mcp-tools.ts` (+ the MCP SDK's client, written out) |
//! | [`registry`] | `features/mcp-registry.ts` |
//! | [`login`], [`pty`] | `features/mcp-login.ts` (+ `@lydell/node-pty` -> `portable-pty`) |
//! | [`reclaimer`] | `mcp-container-reclaimer.ts` |
//! | [`http`], [`text`], [`cancel`] | the shared client and test server, byte-stream text helpers, the abort signal |
//! | [`adapters`], [`services`] | the app's CLI runtime, sessions and settings behind the traits above |
//!
//! The handlers are in `handlers/mcp.rs`.
//!
//! # The two routes to a server list
//!
//! CLAUDE.md "CLI Equivalence": the MCP screens are built on the official `claude mcp
//! list/get/add-json/remove/logout/login` commands. The one undocumented thing used is the
//! `mcp_status` control request of [`status`], a recorded principle exception
//! (`docs/principle-exceptions/363-mcp-status-control-request.md`) that is only ever the fast path:
//! every failure of it falls back to the official commands in [`manager`], which stay the
//! guaranteed route.

pub mod adapters;
pub mod cancel;
pub mod client;
pub mod config_files;
pub mod env_expansion;
pub mod http;
pub mod login;
pub mod manager;
pub mod parser;
pub mod pty;
pub mod reclaimer;
pub mod registry;
pub mod services;
pub mod status;
pub mod text;
pub mod tools;
pub mod types;

pub use cancel::CancelSignal;
pub use services::McpServices;
