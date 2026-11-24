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
//! | [`space`] | none: the free space the built-in agent's journal watch looks at |

pub mod content_search;
pub mod index;
pub mod native_drop;
pub mod rank;
pub(crate) mod space;
pub mod suggestion;
pub mod suggestion_trust;
pub mod tree;
pub mod watch;

pub use index::{FileIndex, FilesAndDirs};
pub use rank::{rank_files, EntryKind, FileEntry};
pub(crate) use space::free_space;

/// Whether a path names a network share or a device instead of a local file: `\\host\share\x`,
/// `//host/share/x`, `\\?\UNC\host\share`, `\\.\pipe\x`, `\??\C:\x`. Touching one of these can
/// contact another machine (an SMB server answers with the user's sign-in), so a path the model
/// chose is refused before any file-system call. This machine's own `\\?\C:\x` is an ordinary path.
pub(crate) fn is_network_or_device_path(path: &str) -> bool {
    let path = path.replace('\\', "/");
    if let Some(rest) = path.strip_prefix("//?/") {
        let bytes = rest.as_bytes();
        let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        return !drive;
    }
    path.starts_with("//") || path.starts_with("/??/")
}

#[cfg(test)]
mod tests {
    use super::is_network_or_device_path;

    #[test]
    fn a_network_share_or_a_device_is_told_from_a_local_path() {
        for path in [
            r"\\host\s\a.md",
            "//host/s/a.md",
            r"\\?\UNC\host\s\a",
            r"\\.\pipe\x",
            r"\??\C:\x",
        ] {
            assert!(is_network_or_device_path(path), "{path}");
        }
        for path in [r"C:\a\b.md", "/home/a/b.md", r"\\?\C:\a\b.md", "src/a.ts"] {
            assert!(!is_network_or_device_path(path), "{path}");
        }
    }
}
