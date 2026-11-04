//! Files: the `@` mention index, the `fileSuggestion` override, watching a file, and native drops
//! (R2a of ADR section 9.2).
//!
//! | Module | Ports (`backend/src/...`) |
//! |---|---|
//! | [`index`], [`rank`] | `core/handlers/listProjectFiles.ts` (`fetchFilesAndDirs`, `rankFiles`) |
//! | [`suggestion`] | `core/features/fileSuggestion.ts` |
//! | [`suggestion_trust`] | none: the user's trust of a project's own `fileSuggestion` command |
//! | [`watch`] | `bridge/browser-bridge.ts` `watchFile` |
//! | [`native_drop`] | `core/handlers/nativeDropFlush.ts`, `ws/connection-manager.ts` (the drop stash) |

pub mod content_search;
pub mod index;
pub mod native_drop;
pub mod rank;
pub mod suggestion;
pub mod suggestion_trust;
pub mod tree;
pub mod watch;

pub use index::{FileIndex, FilesAndDirs};
pub use rank::{rank_files, EntryKind, FileEntry};
