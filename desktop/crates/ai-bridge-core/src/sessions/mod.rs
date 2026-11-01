//! Sessions and their history: reading what the CLI recorded, and tracking what is running now.
//!
//! The transcripts belong to the CLI (`<claude config dir>/projects/<project>/<session>.jsonl`), and
//! every entry reaches the webview as the CLI wrote it (CLAUDE.md "Original Data Preservation"):
//! entries are carried as [`serde_json::Value`], and the only narrowing is paging and the
//! active-chain filter, with the rest always reachable.
//!
//! Transcripts and history - ports of `backend/src/core/features/`:
//!
//! * [`read_jsonl`] - `readJsonlEntries`
//! * [`active_chain`] - `activeChain`
//! * [`history_cache`] - `sessionHistoryCache`
//! * [`extract_info`] - `extractSessionInfo`
//! * [`list`], [`nested`] - `getSessionsList`, `getNestedSessionsList`
//! * [`load_messages`] - `loadSessionMessages` (and the subagent progress it injects)
//! * [`prompt_history`] - `loadPromptHistory`
//! * [`title_overrides`] - `sessionTitleOverrides`
//! * [`generate_id`] - `generateSessionId`
//! * [`updated`] - the `SESSIONS_UPDATED` payload every sender (turn end, fork, delete, rename) builds
//! * [`locations`] - where a transcript is (Claude's tree, or the ACP bridge's); the read side of
//!   `harness-sessions`
//!
//! Small shared pieces they lean on: [`queued_prompts`] and [`continue_prompts`] (from
//! `shared/queued-prompts.ts` and `shared/api-failure.ts`), [`input_mode`] (the permission-mode
//! vocabulary of `claude-process.ts`), [`wsl_path`] (`wsl-path.ts`), and the JavaScript semantics in
//! [`js`] and the file identity in [`file_version`].
//!
//! What is running now - the session half of `ws/connection-manager.ts`:
//!
//! * [`live`] - [`LiveSessions`]: session records, subscribers, the 30 s cleanup, session-scoped
//!   pushes, pending permission requests, the spawned set, and the [`LiveProcess`] slot the session
//!   driver (R1a2) fills.

pub mod active_chain;
pub mod children;
pub mod continue_prompts;
pub mod extract_info;
pub(crate) mod file_version;
pub mod generate_id;
pub mod history_cache;
pub mod input_mode;
pub(crate) mod js;
pub mod list;
pub mod live;
pub mod load_messages;
pub mod locations;
pub mod nested;
pub mod prompt_history;
pub mod queued_prompts;
pub mod read_jsonl;
pub mod title_overrides;
pub mod updated;
pub mod wsl_path;

pub use history_cache::{History, LoadError};
pub use list::{SessionListEntry, SessionListOptions, SessionListPage};
pub use live::{LiveProcess, LiveSessions, ProcessSlot, RuntimeSession, SessionRecord};
pub use load_messages::{PaginatedSessionMessages, SessionHistory};
pub use locations::SessionLocations;
