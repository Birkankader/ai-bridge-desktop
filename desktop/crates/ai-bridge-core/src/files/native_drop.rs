//! Files dropped on a window from the operating system.
//!
//! In the plugin, Kotlin's `CefDragHandler` stashed the paths on drag-enter (`NATIVE_DROP`) and the
//! webview released them with `NATIVE_DROP_FLUSH` on its HTML5 `drop`; the backend then pushed
//! `NATIVE_DROP_ENTRIES` to that window (`backend/src/core/handlers/nativeDropFlush.ts`,
//! `ws/connection-manager.ts`). The desktop app needs neither the stash nor the flush: Tauri
//! delivers the dropped paths with the drop itself, so the host turns them straight into the same
//! push the webview already handles (`ChatInput`):
//!
//! ```json
//! { "type": "NATIVE_DROP_ENTRIES", "payload": { "entries": [{ "path": "...", "type": "file" | "folder" }] } }
//! ```
//!
//! sent to the window that received the drop, nothing sent for an empty drop (the Node handler
//! pushed only `entries.length > 0`). The entry type is what Kotlin decided per file: a directory
//! is a `folder`, anything else a `file`. A path with no text is dropped (`parseNativeDropEntries`
//! in `server.ts`).

use crate::protocol::{Envelope, MessageType};
use crate::router::Sink;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// `{ path, type }` for one dropped path.
pub fn drop_entry(path: &Path) -> Option<Value> {
    let text = path.to_string_lossy();
    if text.is_empty() {
        return None;
    }
    let kind = if path.is_dir() { "folder" } else { "file" };
    Some(json!({ "path": text, "type": kind }))
}

/// The entries of a drop, in the order they were dropped.
pub fn drop_entries(paths: &[PathBuf]) -> Vec<Value> {
    paths.iter().filter_map(|p| drop_entry(p)).collect()
}

/// The `NATIVE_DROP_ENTRIES` push for a drop, or `None` when nothing usable was dropped.
pub fn drop_envelope(paths: &[PathBuf]) -> Option<Envelope> {
    let entries = drop_entries(paths);
    if entries.is_empty() {
        return None;
    }
    let mut payload = Map::new();
    payload.insert("entries".into(), Value::Array(entries));
    Some(Envelope::to_connection(
        MessageType::NATIVE_DROP_ENTRIES,
        payload,
        None,
    ))
}

/// Push a drop to the window `connection`. Returns whether anything was sent.
pub fn push_native_drop(sink: &dyn Sink, connection: &str, paths: &[PathBuf]) -> bool {
    let Some(envelope) = drop_envelope(paths) else {
        return false;
    };
    match sink.send_to(connection, envelope) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%connection, %error, "could not deliver a native drop");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::SinkError;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        sent: Mutex<Vec<(String, Envelope)>>,
    }

    impl Sink for Recorder {
        fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
            self.sent
                .lock()
                .unwrap()
                .push((connection.to_owned(), envelope));
            Ok(())
        }
        fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
            unreachable!("a drop goes to one window")
        }
    }

    struct Failing;
    impl Sink for Failing {
        fn send_to(&self, _: &str, _: Envelope) -> Result<(), SinkError> {
            Err(SinkError("window is gone".into()))
        }
        fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
            Ok(())
        }
    }

    fn dropped() -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "x").unwrap();
        let folder = dir.path().join("src");
        std::fs::create_dir(&folder).unwrap();
        (dir, vec![file, folder])
    }

    #[test]
    fn a_directory_is_a_folder_and_anything_else_a_file() {
        let (_dir, paths) = dropped();
        let entries = drop_entries(&paths);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["type"], "file");
        assert_eq!(entries[1]["type"], "folder");
        assert_eq!(entries[0]["path"], paths[0].to_string_lossy().as_ref());
    }

    #[test]
    fn a_path_that_does_not_exist_is_still_a_file_entry() {
        let entries = drop_entries(&[PathBuf::from("/no/such/file.txt")]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["type"], "file");
    }

    #[test]
    fn an_empty_path_is_dropped() {
        assert!(drop_entries(&[PathBuf::new()]).is_empty());
    }

    #[test]
    fn the_push_is_native_drop_entries_with_the_payload_the_webview_handles() {
        let (_dir, paths) = dropped();
        let envelope = drop_envelope(&paths).expect("an envelope");
        assert_eq!(envelope.kind, "NATIVE_DROP_ENTRIES");
        assert_eq!(envelope.request_id, None);
        let payload = envelope.payload.unwrap();
        assert_eq!(
            payload.as_object().unwrap().keys().collect::<Vec<_>>(),
            vec!["entries"]
        );
        for entry in payload["entries"].as_array().unwrap() {
            assert!(entry["path"].is_string());
            assert!(entry["type"] == "file" || entry["type"] == "folder");
            assert_eq!(entry.as_object().unwrap().len(), 2);
        }
    }

    #[test]
    fn an_empty_drop_sends_nothing() {
        let sink = Recorder::default();
        assert!(!push_native_drop(&sink, "main", &[]));
        assert!(sink.sent.lock().unwrap().is_empty());
    }

    #[test]
    fn a_drop_goes_to_the_window_that_received_it() {
        let (_dir, paths) = dropped();
        let sink = Recorder::default();
        assert!(push_native_drop(&sink, "w-1", &paths));
        let sent = sink.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "w-1");
        assert_eq!(sent[0].1.kind, "NATIVE_DROP_ENTRIES");
    }

    #[test]
    fn a_vanished_window_is_logged_not_fatal() {
        let (_dir, paths) = dropped();
        assert!(!push_native_drop(&Failing, "gone", &paths));
    }
}
