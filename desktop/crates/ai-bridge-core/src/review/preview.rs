//! The change behind a pending file-edit permission request, and where it waits for its answer.
//!
//! Ports `backend/src/core/features/diffPreview.ts` (everything except the bridge calls, which are
//! the [`crate::Host`]'s `close_diff_window` now) and its tests.
//!
//! A preview is a side effect of watching the CLI stream: the `can_use_tool` control request still
//! reaches the window untouched, and the approval buttons stay where they were. Nothing here
//! writes to disk - the diff is a preview of what the CLI would write if the user says yes.

use super::hunks::{compute_hunks, Hunk};
use super::proposed_edit::{compute_proposed_content, extract_file_path, is_file_editing_tool};
use serde::Serialize;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex, MutexGuard};

/// How many unanswered previews are kept (`MAX_PENDING_PREVIEWS`). A turn that dies without
/// answering leaks one small entry per pending edit, which this cap sweeps rather than tracking
/// process lifetimes.
pub const MAX_PENDING_PREVIEWS: usize = 100;

/// What a permission request for a file edit is reviewed against. This is also the payload of
/// `GET_DIFF_PREVIEW`, sent whole: the stored shape is the one the backend reasons about, and
/// trimming it to "what the UI needs today" is the edit the original-data rule exists to prevent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPreview {
    pub file_path: String,
    pub old_content: String,
    pub new_content: String,
    pub hunks: Vec<Hunk>,
    /// The tool input as the CLI sent it, so a partial accept can amend a copy.
    pub input: Map<String, Value>,
    pub tool_name: String,
    /// Who to answer when a review resolves this diff. Stored so a review reopened from the
    /// approval prompt can answer the same request the first one would have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_request_id: Option<String>,
}

impl StoredPreview {
    /// The JSON the window receives.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// A preview that is not stored yet: the file's current and proposed content and the hunks between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPreview {
    pub file_path: String,
    pub old_content: String,
    pub new_content: String,
    pub hunks: Vec<Hunk>,
}

type ConsumeListener = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
struct StoreState {
    /// Insertion order, like the `Map` it replaces: the oldest entry is the first.
    entries: Vec<(String, Arc<StoredPreview>)>,
}

/// Previews for permission requests still awaiting an answer, keyed by `tool_use_id`.
///
/// Kept backend-side so a partial approval sends back only the hunk numbers the user kept: the file
/// contents never make a round trip through the window, and the text written is the text we diffed
/// rather than something reassembled from what the webview happened to render.
///
/// Entries are dropped as soon as the request is answered ([`PreviewStore::take`]).
#[derive(Default)]
pub struct PreviewStore {
    state: Mutex<StoreState>,
    consume_listeners: Mutex<Vec<ConsumeListener>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl PreviewStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store `preview` under `tool_use_id`. At the cap the oldest entry goes first: an unanswered
    /// request this far back is not coming back. Storing under an id that is already there
    /// replaces its entry in place.
    pub fn remember(&self, tool_use_id: &str, preview: StoredPreview) {
        let mut state = lock(&self.state);
        if state.entries.len() >= MAX_PENDING_PREVIEWS {
            state.entries.remove(0);
        }
        let preview = Arc::new(preview);
        match state.entries.iter_mut().find(|(id, _)| id == tool_use_id) {
            Some(entry) => entry.1 = preview,
            None => state.entries.push((tool_use_id.to_owned(), preview)),
        }
    }

    /// Told whenever a preview is consumed, so whoever holds resources for that review can release
    /// them.
    ///
    /// A callback rather than a direct call into the watch module: this module is the one every
    /// review path depends on, so naming the watcher here would close a cycle (watch -> preview ->
    /// watch). The dependency points one way and the watcher registers itself.
    pub fn on_consumed(&self, listener: impl Fn(&str) + Send + Sync + 'static) {
        lock(&self.consume_listeners).push(Arc::new(listener));
    }

    /// Take a preview out, for good - the question is settled, so anything held for it goes too
    /// (otherwise a long session accumulates one file watcher per answered review, #359).
    pub fn take(&self, tool_use_id: &str) -> Option<Arc<StoredPreview>> {
        let taken = {
            let mut state = lock(&self.state);
            let at = state.entries.iter().position(|(id, _)| id == tool_use_id)?;
            state.entries.remove(at).1
        };
        // Outside the state lock: a listener is free to look at the store.
        let listeners: Vec<ConsumeListener> = lock(&self.consume_listeners).clone();
        for listener in listeners {
            listener(tool_use_id);
        }
        Some(taken)
    }

    /// Read a preview without consuming it, for reopening a diff whose question is still on screen.
    /// The answer still needs this entry afterwards, so unlike [`PreviewStore::take`] it stays.
    pub fn peek(&self, tool_use_id: &str) -> Option<Arc<StoredPreview>> {
        lock(&self.state)
            .entries
            .iter()
            .find(|(id, _)| id == tool_use_id)
            .map(|(_, preview)| Arc::clone(preview))
    }

    /// Every pending preview, dropped without telling the consume listeners (test seam;
    /// production code drops entries via [`PreviewStore::take`]).
    pub fn clear(&self) {
        lock(&self.state).entries.clear();
    }

    pub fn len(&self) -> usize {
        lock(&self.state).entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Pending reviews of `file_path`, as `(tool_use_id, preview)` pairs.
    ///
    /// A host that reports saves by path knows nothing about tool use ids, so this is how a save is
    /// turned into "which reviews does that invalidate" (#359). Plural because two edits to the
    /// same file can be awaiting answers at once. Paths are compared after normalising separators
    /// and case, since a path reported by the host and one taken from the CLI's tool input can
    /// spell the same file differently on Windows.
    pub fn previews_for_file(&self, file_path: &str) -> Vec<(String, Arc<StoredPreview>)> {
        let wanted = normalise_path(file_path);
        lock(&self.state)
            .entries
            .iter()
            .filter(|(_, preview)| normalise_path(&preview.file_path) == wanted)
            .map(|(id, preview)| (id.clone(), Arc::clone(preview)))
            .collect()
    }

    /// Restate a pending review against `old_content` as it is on disk now, keeping the same
    /// tool use id so the answer still lands on the same request.
    ///
    /// Replaces the entry rather than mutating it, so a caller holding the previous preview keeps
    /// reading the base it made its decisions against.
    pub fn update_base(
        &self,
        tool_use_id: &str,
        old_content: String,
        new_content: String,
        hunks: Vec<Hunk>,
    ) -> Option<Arc<StoredPreview>> {
        let mut state = lock(&self.state);
        let entry = state.entries.iter_mut().find(|(id, _)| id == tool_use_id)?;
        let updated = Arc::new(StoredPreview {
            old_content,
            new_content,
            hunks,
            ..(*entry.1).clone()
        });
        entry.1 = Arc::clone(&updated);
        Some(updated)
    }
}

/// Compare file paths the way the two sides spell them.
///
/// Windows hands us backslashes from a host and, depending on the tool input, forward slashes from
/// the CLI; case also differs there. Lowercasing is safe for the comparison we need on every
/// platform we ship: the cost of treating two differently-cased paths as one file is a review being
/// checked that did not need checking, and the cost of missing a match is the data loss this exists
/// to stop.
fn normalise_path(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Reads the file, or `None` when it does not exist yet (Write creating one).
async fn read_original(file_path: &str) -> Option<String> {
    // ENOENT is the common case and means "new file". Any other read error (permissions, a
    // directory) is equally un-previewable, so both land here.
    tokio::fs::read(file_path)
        .await
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// The diff a `can_use_tool` request should show, or `None` when there is nothing faithful to
/// show. Split out from the storing so the decision is testable without a host or a CLI.
pub async fn resolve_diff_preview(
    tool_name: &str,
    input: &Map<String, Value>,
) -> Option<ResolvedPreview> {
    if !is_file_editing_tool(tool_name) {
        return None;
    }

    let file_path = extract_file_path(input)?;

    let original_content = read_original(file_path).await;
    let proposed = compute_proposed_content(tool_name, input, original_content.as_deref())?;

    // A preview that matches the file exactly is a no-op edit - opening a diff with no
    // differences just adds a tab the user has to close.
    let old_content = original_content.unwrap_or_default();
    if proposed == old_content {
        return None;
    }

    // A diff too large to split is still worth showing whole - the user keeps the all-or-nothing
    // approval they had, just with the change visible.
    let hunks = compute_hunks(&old_content, &proposed).unwrap_or_default();

    Some(ResolvedPreview {
        file_path: file_path.to_owned(),
        old_content,
        new_content: proposed,
        hunks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn input(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn stored(id: &str) -> StoredPreview {
        StoredPreview {
            file_path: format!("/tmp/{id}.ts"),
            old_content: "a".into(),
            new_content: "b".into(),
            hunks: vec![],
            input: Map::new(),
            tool_name: "Edit".into(),
            session_id: None,
            control_request_id: None,
        }
    }

    mod resolving {
        use super::*;

        fn file_in(dir: &tempfile::TempDir, name: &str, content: &str) -> String {
            let path = dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            path.to_string_lossy().into_owned()
        }

        #[tokio::test]
        async fn previews_an_edit_against_the_file_on_disk() {
            let dir = tempfile::tempdir().unwrap();
            let file = file_in(&dir, "a.txt", "hello world\n");

            let preview = resolve_diff_preview(
                "Edit",
                &input(json!({ "file_path": file, "old_string": "world", "new_string": "there" })),
            )
            .await
            .unwrap();

            assert_eq!(preview.file_path, file);
            assert_eq!(preview.old_content, "hello world\n");
            assert_eq!(preview.new_content, "hello there\n");
            // The split drives per-hunk approval, so the preview must carry it.
            assert!(!preview.hunks.is_empty());
        }

        #[tokio::test]
        async fn previews_a_write_that_creates_a_new_file_as_an_empty_to_content_diff() {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("new.txt").to_string_lossy().into_owned();
            let preview = resolve_diff_preview(
                "Write",
                &input(json!({ "file_path": file, "content": "fresh" })),
            )
            .await
            .unwrap();
            assert_eq!(
                (preview.file_path.as_str(), preview.old_content.as_str()),
                (file.as_str(), "")
            );
            assert_eq!(preview.new_content, "fresh");
        }

        #[tokio::test]
        async fn skips_a_tool_that_does_not_write_files() {
            assert_eq!(
                resolve_diff_preview("Bash", &input(json!({ "command": "ls" }))).await,
                None
            );
        }

        #[tokio::test]
        async fn skips_an_edit_with_no_file_path() {
            assert_eq!(
                resolve_diff_preview(
                    "Edit",
                    &input(json!({ "old_string": "a", "new_string": "b" }))
                )
                .await,
                None
            );
        }

        #[tokio::test]
        async fn skips_an_edit_whose_old_string_is_not_in_the_file() {
            // The CLI would fail this edit; a preview showing no change would mislead.
            let dir = tempfile::tempdir().unwrap();
            let file = file_in(&dir, "a.txt", "hello");
            let preview = resolve_diff_preview(
                "Edit",
                &input(json!({ "file_path": file, "old_string": "absent", "new_string": "x" })),
            )
            .await;
            assert_eq!(preview, None);
        }

        #[tokio::test]
        async fn skips_an_edit_on_a_file_that_does_not_exist() {
            let dir = tempfile::tempdir().unwrap();
            let file = dir
                .path()
                .join("missing.txt")
                .to_string_lossy()
                .into_owned();
            let preview = resolve_diff_preview(
                "Edit",
                &input(json!({ "file_path": file, "old_string": "a", "new_string": "b" })),
            )
            .await;
            assert_eq!(preview, None);
        }

        #[tokio::test]
        async fn skips_a_no_op_edit_rather_than_opening_an_empty_diff() {
            let dir = tempfile::tempdir().unwrap();
            let file = file_in(&dir, "a.txt", "same");
            let preview = resolve_diff_preview(
                "Write",
                &input(json!({ "file_path": file, "content": "same" })),
            )
            .await;
            assert_eq!(preview, None);
        }

        #[tokio::test]
        async fn previews_a_multi_edit_as_the_cumulative_result() {
            let dir = tempfile::tempdir().unwrap();
            let file = file_in(&dir, "a.txt", "one two");
            let preview = resolve_diff_preview(
                "MultiEdit",
                &input(json!({ "file_path": file, "edits": [
                    { "old_string": "one", "new_string": "1" },
                    { "old_string": "two", "new_string": "2" }
                ] })),
            )
            .await
            .unwrap();
            assert_eq!(preview.new_content, "1 2");
        }

        #[tokio::test]
        async fn does_not_preview_a_directory_as_a_file() {
            let dir = tempfile::tempdir().unwrap();
            let preview = resolve_diff_preview(
                "Edit",
                &input(json!({ "file_path": dir.path().to_string_lossy(),
                    "old_string": "a", "new_string": "b" })),
            )
            .await;
            assert_eq!(preview, None);
        }
    }

    mod store {
        use super::*;

        #[test]
        fn hands_a_preview_back_exactly_once() {
            // Consumed on read: a second decision for the same request must not find a stale
            // change to apply.
            let store = PreviewStore::new();
            store.remember("t1", stored("t1"));
            assert_eq!(store.take("t1").unwrap().file_path, "/tmp/t1.ts");
            assert!(store.take("t1").is_none());
        }

        #[test]
        fn knows_nothing_about_a_request_that_never_opened_a_preview() {
            assert!(PreviewStore::new().take("never").is_none());
        }

        #[test]
        fn drops_the_oldest_entries_rather_than_growing_without_bound() {
            // Turns that die without answering would otherwise leak one entry each.
            let store = PreviewStore::new();
            for i in 0..130 {
                store.remember(&format!("t{i}"), stored(&format!("t{i}")));
            }
            assert!(store.take("t0").is_none());
            assert!(store.take("t129").is_some());
            assert_eq!(store.len(), MAX_PENDING_PREVIEWS - 1);
        }

        #[test]
        fn peeking_leaves_the_entry_for_the_answer_that_follows() {
            let store = PreviewStore::new();
            store.remember("t1", stored("t1"));
            assert!(store.peek("t1").is_some());
            assert!(store.peek("t1").is_some());
            assert!(store.take("t1").is_some());
            assert!(store.peek("t1").is_none());
        }

        #[test]
        fn tells_the_listeners_when_a_preview_is_consumed_and_only_then() {
            let store = PreviewStore::new();
            let consumed = Arc::new(AtomicUsize::new(0));
            let seen = Arc::clone(&consumed);
            store.on_consumed(move |id| {
                assert_eq!(id, "t1");
                seen.fetch_add(1, Ordering::SeqCst);
            });
            store.remember("t1", stored("t1"));
            store.peek("t1");
            assert_eq!(consumed.load(Ordering::SeqCst), 0);
            store.take("t1");
            assert_eq!(consumed.load(Ordering::SeqCst), 1);
            // Nothing was there, so nothing was consumed.
            store.take("t1");
            assert_eq!(consumed.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn a_listener_may_look_at_the_store_that_called_it() {
            let store = Arc::new(PreviewStore::new());
            let inner = Arc::clone(&store);
            store.on_consumed(move |_| {
                assert!(inner.peek("t1").is_none());
            });
            store.remember("t1", stored("t1"));
            store.take("t1");
        }

        #[test]
        fn finds_the_reviews_of_a_file_however_its_path_is_spelled() {
            let store = PreviewStore::new();
            let mut a = stored("a");
            a.file_path = "C:\\Work\\Repo\\a.ts".into();
            let mut b = stored("b");
            b.file_path = "c:/work/repo/a.ts".into();
            let other = stored("other");
            store.remember("a", a);
            store.remember("b", b);
            store.remember("other", other);

            let found: Vec<String> = store
                .previews_for_file("C:/Work/Repo/A.ts")
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            assert_eq!(found, ["a", "b"]);
            assert!(store.previews_for_file("/nowhere.ts").is_empty());
        }

        #[test]
        fn restating_a_review_replaces_the_entry_and_keeps_the_caller_s_copy_intact() {
            let store = PreviewStore::new();
            let mut original = stored("t1");
            original.session_id = Some("sess-1".into());
            store.remember("t1", original);
            let before = store.peek("t1").unwrap();

            let updated = store
                .update_base("t1", "new base".into(), "new proposal".into(), vec![])
                .unwrap();

            assert_eq!(updated.old_content, "new base");
            assert_eq!(updated.new_content, "new proposal");
            // Everything else about the request is kept.
            assert_eq!(updated.session_id.as_deref(), Some("sess-1"));
            assert_eq!(updated.tool_name, "Edit");
            assert_eq!(store.peek("t1").unwrap().old_content, "new base");
            // A caller holding the previous preview still reads the base it decided against.
            assert_eq!(before.old_content, "a");
            assert!(store
                .update_base("gone", String::new(), String::new(), vec![])
                .is_none());
        }

        #[test]
        fn storing_under_an_id_again_replaces_it_without_adding_one() {
            let store = PreviewStore::new();
            store.remember("t1", stored("t1"));
            let mut again = stored("t1");
            again.new_content = "second".into();
            store.remember("t1", again);
            assert_eq!(store.len(), 1);
            assert_eq!(store.peek("t1").unwrap().new_content, "second");
        }
    }

    mod wire {
        use super::*;

        #[test]
        fn is_sent_whole_with_the_names_the_webview_reads() {
            let mut preview = stored("t1");
            preview.input = input(json!({ "file_path": "/tmp/t1.ts" }));
            preview.session_id = Some("sess-1".into());
            preview.control_request_id = Some("ctrl-1".into());
            assert_eq!(
                preview.to_json().to_string(),
                r#"{"filePath":"/tmp/t1.ts","oldContent":"a","newContent":"b","hunks":[],"input":{"file_path":"/tmp/t1.ts"},"toolName":"Edit","sessionId":"sess-1","controlRequestId":"ctrl-1"}"#
            );
        }

        #[test]
        fn leaves_out_the_ids_it_does_not_have() {
            let json = stored("t1").to_json();
            let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
            assert_eq!(
                keys,
                [
                    "filePath",
                    "oldContent",
                    "newContent",
                    "hunks",
                    "input",
                    "toolName"
                ]
            );
        }
    }
}
