//! AI Bridge Desktop core: everything that does not need a window.
//!
//! * [`protocol`] - the `MessageType` mirror (generated from the webview's enum) and the IPC envelope.
//! * [`router`] - `MessageType -> handler` dispatch, the error ACK for unknown types, per-connection flow.
//! * [`host`] - the `Host` trait: the only way the core reaches the desktop environment (CLAUDE.md "Bridge").
//! * [`settings`] - `~/.ai-bridge/settings.js`, project settings, Claude's own settings files, atomic JSON.
//! * [`projects`] - the project list (derived from Claude's transcripts) and the user's pins/aliases.
//! * [`sessions`] - transcripts and history (list, paged messages, prompt history, titles) and the live-session registry.
//! * [`cli`] - the `claude` CLI as a process: locate, spawn supervised, stream, kill the tree, registry.
//! * [`chat`] - the session driver: one CLI per session, stream-json in and out, the permission flow.
//! * [`files`] - the `@` file index, the `fileSuggestion` override, watching a file, native drops.
//! * [`review`] - the review of a proposed edit: diff preview, partial approval, the base-moved gate, the edited-file tracker.
//! * [`apps`] - the editors and terminals the app can open, and the operating system's sounds.
//! * [`mcp`] - MCP server management: the list, add/remove/enable, the registry search, the sign-in.
//! * [`cli_update`] - updating the CLI the way it was installed, and the Fable availability probe.
//! * [`user_env`] - the Windows user environment (the `ANTHROPIC_*` connection variables) and the connection test.
//! * [`account_watch`] - noticing a login, logout or account switch of the CLI.
//! * [`search`] - conversation search: cursors over the transcripts, the page budget, the small-file cache.
//! * [`annotations`] - the user's bookmarks and notes on messages (`conversation-annotations.json`).
//! * [`background`] - background tasks: output files, live output watchers, agent transcripts.
//! * [`recovery`] - API recovery (retry, compaction) and the timed retry after a usage limit.
//! * [`scheduled`] - "send later": the reservations, their timers and their file.
//! * [`harness`] - the ACP harnesses (OpenCode, DeepSeek Harness, Codex): finding, installing and launching them.
//! * [`workspaces`] - a main project plus linked projects driven as one chat, and the git state of a project.
//! * [`vcs`] - the one hardened way the core starts `git` in a project (`vcs::safe_git`).
//! * [`image_proxy`] - the local proxy that sends images for listed models through `/v1/chat/completions`.
//! * [`desktop_state`] - the windows that were open when the app last quit (`desktop-state.json`): the file format, the closing rule, the monitor fit.
//! * [`organization`] - what a build made for one organization carries: its gateway, its Jira and Bitbucket servers, the bug report address and its own agents.
//! * [`handlers`] - the message handlers ported from `backend/src/core/handlers`.
//!
//! The crate has no Tauri dependency and is tested without a window, a network or a real `claude`.

pub mod account_watch;
pub mod annotations;
pub mod app_update;
pub mod apps;
pub mod atlassian;
pub mod background;
pub mod bug_report;
pub mod changelog;
pub mod chat;
pub mod cli;
pub mod cli_update;
pub mod connections;
pub mod credential_store;
pub mod desktop_state;
pub mod engine;
pub mod files;
pub mod handlers;
pub mod harness;
pub mod host;
pub mod image_proxy;
pub mod images;
pub mod mail;
pub mod mcp;
pub mod native;
pub mod notes;
pub mod office;
pub mod organization;
pub mod paths;
pub mod pdf;
pub mod powershell;
pub mod preview;
pub mod projects;
pub mod protocol;
pub mod recovery;
pub mod remote;
pub mod remote_content;
pub mod review;
pub mod rewind;
pub mod router;
pub mod scheduled;
pub mod screen_lock;
pub mod search;
pub mod services;
pub mod sessions;
pub mod settings;
pub mod sysinfo;
pub mod tasks;
pub mod terminal;
pub mod time;
pub mod user_env;
pub mod vcs;
pub mod voice_control;
pub mod window_chrome;
pub mod workspaces;

#[cfg(test)]
pub(crate) mod testing;

pub use connections::{ConnectionId, Connections};
pub use host::{Host, HostError, HostResult};
pub use paths::Paths;
pub use protocol::{Envelope, MessageType};
pub use router::{Ctx, HandlerError, HandlerResult, Router, Sink, SinkError};
pub use services::{AppInfo, Services};
