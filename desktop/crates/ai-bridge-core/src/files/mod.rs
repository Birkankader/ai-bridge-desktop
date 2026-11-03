//! Files: the `@` mention index, the `fileSuggestion` override, watching a file, and native drops
//! (R2a of ADR section 9.2).
//!
//! | Module | Ports (`backend/src/...`) |
//! |---|---|
//! | [`index`], [`rank`] | `core/handlers/listProjectFiles.ts` (`fetchFilesAndDirs`, `rankFiles`) |
//! | [`suggestion`] | `core/features/fileSuggestion.ts` |
//! | [`watch`] | `bridge/browser-bridge.ts` `watchFile` |
//! | [`native_drop`] | `core/handlers/nativeDropFlush.ts`, `ws/connection-manager.ts` (the drop stash) |

pub mod content_search;
pub mod index;
pub mod native_drop;
pub mod rank;
pub mod suggestion;
pub mod tree;
pub mod watch;

pub use index::{FileIndex, FilesAndDirs};
pub use rank::{rank_files, EntryKind, FileEntry};
