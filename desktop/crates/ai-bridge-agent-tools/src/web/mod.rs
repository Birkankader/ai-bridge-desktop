//! Web page and shader tools in a headless Chrome or Edge, as a stdio MCP server.
//!
//! * [`cdp`] - the DevTools Protocol WebSocket.
//! * [`browser`] - finding, starting and driving the browser; one tab ([`browser::Page`]).
//! * [`page_scripts`] - the JavaScript that runs in the page, and the shapes it answers with.
//! * [`format`] - what the model is told, in text.
//! * [`server`] - the tools ([`server::WebTools`]).

pub mod browser;
pub mod cdp;
pub mod format;
pub mod page_scripts;
pub mod server;

pub use server::{WebTools, WebToolsOptions, WEB_SERVER_NAME};
