//! Computer use: screenshot, mouse and keyboard tools and the window tree, as a stdio MCP server.
//!
//! * [`driver`] - the OS interface and the key and scale helpers.
//! * [`server`] - the tools ([`server::ComputerUse`]).
//! * [`desktop`] - the desktop as numbered text (`snapshot`); [`background`] - acting on a numbered
//!   control or a menu bar without the mouse or keyboard.
//! * [`window_layout`] - a window's controls as text.
//! * `win_driver` / `win_tree` - Windows: user32 and gdi32 called directly, UI Automation for the tree.
//! * `win_frame` - Windows: the frame around the screens while the agent has the computer.
//! * [`changes`] - whether the screen changed, from small grey pictures; [`marks`] and `win_marks` -
//!   what is drawn over the screen for the user; `win_pointer` - voice control's own pointer;
//!   `win_record` - recordings and the clipboard.
//! * [`live`] - the same computer for voice control: structured looks, single steps and what the user
//!   does meanwhile (`win_watch`).
//! * [`posix_driver`] - macOS and Linux: the external commands of the Node code.
//! * [`android`] - Android emulators and devices through adb, without the desktop.

pub mod android;
#[cfg(windows)]
pub mod app_test;
pub mod background;
pub mod changes;
pub mod controls;
pub mod desktop;
pub mod driver;
pub mod live;
pub mod marks;
pub mod posix_driver;
pub mod server;
#[cfg(windows)]
mod win_apps;
#[cfg(windows)]
mod win_browser;
#[cfg(windows)]
mod win_card;
#[cfg(windows)]
pub mod win_driver;
#[cfg(windows)]
mod win_frame;
#[cfg(windows)]
pub mod win_jab;
#[cfg(windows)]
mod win_marks;
#[cfg(windows)]
mod win_pointer;
#[cfg(windows)]
mod win_record;
#[cfg(windows)]
pub mod win_tree;
#[cfg(windows)]
mod win_watch;
pub mod window_layout;

pub use driver::{create_driver, Driver};
pub use live::LiveControl;
pub use server::{ComputerUse, COMPUTER_USE_SERVER_NAME};
