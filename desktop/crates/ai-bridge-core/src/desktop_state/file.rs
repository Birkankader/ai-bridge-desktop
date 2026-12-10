//! Reading and writing `desktop-state.json`.
//!
//! * **Reading is lenient.** The file is the app's own state, and the worst thing it can do is stop
//!   the app from opening a window. So [`load`] never fails: a missing or empty file is "nothing to
//!   restore", a file that cannot be understood (not JSON, not an object, a version this build does
//!   not know, `windows` that is not a list) is moved to `desktop-state.json.bad` and read as
//!   "nothing to restore" too, and one entry that cannot come back (a route that is not on the
//!   allowlist, say) drops that window only. Every cause is logged and returned in
//!   [`Loaded::notes`].
//! * **Writing never is.** [`save`] goes through
//!   [`update_json_file`](crate::settings::atomic_json::update_json_file): a temporary file and a
//!   rename, every key that is not ours left as it was, and a file that cannot be parsed is not
//!   overwritten. (Such a file was moved aside at the start, so it only happens when something else
//!   wrote it since.)

use super::{SavedWindow, FILE_NAME};
use crate::settings::atomic_json::{
    is_blank, parse_object_for_update, read_text_lossy, update_json_file, JsonRead, JsonUpdate,
};
use serde_json::Value;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The `version` this build reads and writes.
pub const FORMAT_VERSION: u64 = 1;

/// How many windows are restored at most. A file that lists more is not one the app wrote.
pub const MAX_WINDOWS: usize = 16;

/// Added to the file name for the copy of a file that could not be understood.
pub const BAD_SUFFIX: &str = ".bad";

/// The key of the time (milliseconds since 1970) the list was saved before an update's install.
pub const UPDATE_RESTART_KEY: &str = "updateRestart";

/// How old the mark of an update's install may be for a start to be the one the installer made. An
/// install takes seconds to a minute or two; a mark that is older belongs to an install that did not
/// happen (an installer that could not start), and that start is an ordinary one.
pub const UPDATE_RESTART_WINDOW: Duration = Duration::from_secs(5 * 60);

/// What the file held, as far as it could be read.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The windows to open, in order. The first one takes the `main` label.
    pub windows: Vec<SavedWindow>,
    /// Why anything is missing from `windows`, for the log and for tests. Empty when the file was
    /// fine, or did not exist.
    pub notes: Vec<String>,
    /// This start is the one an update's installer made (the file holds a fresh [`UPDATE_RESTART_KEY`]):
    /// the windows come back as they were, the minimized ones minimized.
    pub after_update: bool,
}

impl Loaded {
    fn note(&mut self, text: String) {
        tracing::warn!("{text}");
        self.notes.push(text);
    }
}

/// Read the saved windows. Never fails; see the module docs.
pub async fn load(path: &Path) -> Loaded {
    let mut loaded = Loaded::default();
    let raw = match read_text_lossy(path).await {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            tracing::info!("no saved windows ({FILE_NAME} does not exist)");
            return loaded;
        }
        Err(e) => {
            loaded.note(format!(
                "{FILE_NAME} cannot be read ({e}), so no window comes back"
            ));
            set_aside(path, &mut loaded).await;
            return loaded;
        }
    };
    if is_blank(&raw) {
        tracing::info!("no saved windows ({FILE_NAME} is empty)");
        return loaded;
    }
    let map = match parse_object_for_update(&raw) {
        JsonRead::Ok(map) => map,
        JsonRead::Unreadable { reason } => {
            loaded.note(format!("{FILE_NAME} cannot be understood ({reason})"));
            set_aside(path, &mut loaded).await;
            return loaded;
        }
    };
    match map.get("version").and_then(Value::as_u64) {
        Some(FORMAT_VERSION) => {}
        other => {
            loaded.note(format!(
                "{FILE_NAME} has version {}, and this build reads version {FORMAT_VERSION}",
                other.map_or_else(|| "none".to_owned(), |v| v.to_string())
            ));
            set_aside(path, &mut loaded).await;
            return loaded;
        }
    }
    let entries = match map.get("windows") {
        None => return loaded,
        Some(Value::Array(entries)) => entries,
        Some(_) => {
            loaded.note(format!("{FILE_NAME} has a \"windows\" that is not a list"));
            set_aside(path, &mut loaded).await;
            return loaded;
        }
    };
    loaded.after_update = is_fresh_update_mark(map.get(UPDATE_RESTART_KEY), now_millis());
    for (index, entry) in entries.iter().enumerate() {
        if loaded.windows.len() >= MAX_WINDOWS {
            let ignored = entries.len() - index;
            loaded.note(format!(
                "{FILE_NAME} lists more than {MAX_WINDOWS} windows; the last {ignored} are ignored"
            ));
            break;
        }
        match SavedWindow::from_json(entry) {
            Ok(window) => loaded.windows.push(window),
            Err(reason) => loaded.note(format!(
                "window {} of {FILE_NAME} is dropped: {reason}",
                index + 1
            )),
        }
    }
    tracing::info!(
        windows = loaded.windows.len(),
        after_update = loaded.after_update,
        "saved windows read"
    );
    loaded
}

/// Now, in milliseconds since 1970 (0 for a clock before it).
pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// Whether the mark of an update's install says this start is the installer's: a number of
/// milliseconds no older than [`UPDATE_RESTART_WINDOW`] at `now`, and not more than a minute ahead
/// of it (a clock that was set back a little).
fn is_fresh_update_mark(mark: Option<&Value>, now: u64) -> bool {
    let Some(at) = mark.and_then(Value::as_u64) else {
        return false;
    };
    let window = UPDATE_RESTART_WINDOW.as_millis() as u64;
    at <= now.saturating_add(60_000) && now.saturating_sub(at) <= window
}

/// Move a file that could not be understood to `<name>.bad`, replacing an earlier copy: it is kept
/// for the user and is not read again. A failure only costs the copy.
async fn set_aside(path: &Path, loaded: &mut Loaded) {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(BAD_SUFFIX);
    let bad: PathBuf = path.with_file_name(name);
    let moved = async {
        match tokio::fs::remove_file(&bad).await {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        tokio::fs::rename(path, &bad).await
    }
    .await;
    match moved {
        Ok(()) => tracing::warn!(copy = %bad.display(), "the unreadable file was kept aside"),
        Err(e) => loaded.note(format!(
            "{FILE_NAME} could not be moved aside to {} ({e})",
            bad.display()
        )),
    }
}

/// Write the list of windows, keeping every other key of the file. A write that would change
/// nothing is skipped. (The tracker writes through [`save_if`]; this is the plain form.)
#[cfg(test)]
pub async fn save(path: &Path, windows: &[SavedWindow]) -> JsonUpdate {
    save_if(path, windows, None, || true).await
}

/// [`save`], unless `still_wanted` says no. It is asked **inside** the file's turn (the lock every
/// writer of the file takes), after the file was read and before it is written: a write that waited
/// for its turn while a newer one went first is thereby refused, and cannot put its older list over
/// the newer one.
///
/// `update_restart` is the mark of the save before an update's install ([`UPDATE_RESTART_KEY`]):
/// written with the list in the same write, and taken out by every write without one.
pub async fn save_if(
    path: &Path,
    windows: &[SavedWindow],
    update_restart: Option<u64>,
    still_wanted: impl FnOnce() -> bool,
) -> JsonUpdate {
    let list = Value::Array(windows.iter().map(SavedWindow::to_json).collect());
    let mark = update_restart.map(Value::from);
    update_json_file(path, move |mut current| {
        if !still_wanted() {
            return Ok(None);
        }
        let unchanged = current.get("version").and_then(Value::as_u64) == Some(FORMAT_VERSION)
            && current.get("windows") == Some(&list)
            && current.get(UPDATE_RESTART_KEY) == mark.as_ref();
        if unchanged {
            return Ok(None);
        }
        current.insert("version".into(), FORMAT_VERSION.into());
        current.insert("windows".into(), list);
        match mark {
            Some(mark) => current.insert(UPDATE_RESTART_KEY.into(), mark),
            None => current.remove(UPDATE_RESTART_KEY),
        };
        Ok(Some(current))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_state::Geometry;
    use serde_json::json;

    fn window(route: &str, x: i32) -> SavedWindow {
        SavedWindow {
            route: route.into(),
            geometry: Some(Geometry {
                x,
                y: 80,
                width: 1280,
                height: 820,
            }),
            maximized: false,
            minimized: false,
        }
    }

    fn state_file(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join(FILE_NAME)
    }

    fn bad_copy(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join(format!("{FILE_NAME}{BAD_SUFFIX}"))
    }

    #[tokio::test]
    async fn a_missing_file_restores_nothing_and_says_nothing_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load(&state_file(&dir)).await;
        assert_eq!(loaded, Loaded::default());
        assert!(!bad_copy(&dir).exists());
    }

    #[tokio::test]
    async fn an_empty_file_restores_nothing_and_stays_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        for content in ["", "  \n\t"] {
            std::fs::write(state_file(&dir), content).unwrap();
            let loaded = load(&state_file(&dir)).await;
            assert_eq!(loaded, Loaded::default(), "{content:?}");
            assert!(state_file(&dir).exists());
            assert!(!bad_copy(&dir).exists());
        }
    }

    #[tokio::test]
    async fn the_windows_written_are_the_windows_read() {
        let dir = tempfile::tempdir().unwrap();
        let windows = vec![
            window("sessions/abc?workingDir=C%3A%5Cwork", -1920),
            SavedWindow {
                maximized: true,
                ..window("settings/model?workingDir=%2Fp", 120)
            },
            SavedWindow {
                route: "sessions/new?workingDir=%2Fp".into(),
                geometry: None,
                maximized: false,
                minimized: true,
            },
        ];
        assert!(save(&state_file(&dir), &windows).await.is_ok());

        let text = std::fs::read_to_string(state_file(&dir)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["version"], 1);
        assert_eq!(
            written["windows"][0],
            json!({
                "route": "sessions/abc?workingDir=C%3A%5Cwork",
                "x": -1920, "y": 80, "width": 1280, "height": 820, "maximized": false
            })
        );

        let loaded = load(&state_file(&dir)).await;
        assert_eq!(loaded.windows, windows);
        assert!(loaded.notes.is_empty());
    }

    #[tokio::test]
    async fn keys_the_file_has_that_this_build_does_not_know_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            state_file(&dir),
            r#"{"theme":"later","version":1,"windows":[],"lastFocused":"main"}"#,
        )
        .unwrap();
        assert!(save(
            &state_file(&dir),
            &[window("sessions/new?workingDir=%2Fp", 10)]
        )
        .await
        .is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(state_file(&dir)).unwrap()).unwrap();
        assert_eq!(saved["theme"], "later");
        assert_eq!(saved["lastFocused"], "main");
        assert_eq!(saved["windows"][0]["route"], "sessions/new?workingDir=%2Fp");
        let keys: Vec<_> = saved.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["theme", "version", "windows", "lastFocused"]);
    }

    #[tokio::test]
    async fn the_save_before_an_update_marks_the_file_and_the_next_save_takes_the_mark_out() {
        let dir = tempfile::tempdir().unwrap();
        let windows = [window("sessions/new?workingDir=%2Fp", 10)];
        let now = now_millis();
        assert!(save_if(&state_file(&dir), &windows, Some(now), || true)
            .await
            .is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(state_file(&dir)).unwrap()).unwrap();
        assert_eq!(saved[UPDATE_RESTART_KEY], json!(now));
        let loaded = load(&state_file(&dir)).await;
        assert!(loaded.after_update);
        assert_eq!(loaded.windows, windows);

        // The same list without the mark is a change: the mark goes.
        assert!(save(&state_file(&dir), &windows).await.is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(state_file(&dir)).unwrap()).unwrap();
        assert!(saved.get(UPDATE_RESTART_KEY).is_none(), "{saved}");
        assert!(!load(&state_file(&dir)).await.after_update);
    }

    #[test]
    fn only_a_fresh_mark_makes_a_start_the_installers() {
        let now = 1_765_360_000_000_u64;
        let window = UPDATE_RESTART_WINDOW.as_millis() as u64;
        assert!(is_fresh_update_mark(Some(&json!(now)), now));
        assert!(is_fresh_update_mark(Some(&json!(now - window)), now));
        assert!(!is_fresh_update_mark(Some(&json!(now - window - 1)), now));
        // A clock set back a little still counts; a mark far in the future does not.
        assert!(is_fresh_update_mark(Some(&json!(now + 30_000)), now));
        assert!(!is_fresh_update_mark(Some(&json!(now + 3_600_000)), now));
        for mark in [json!("soon"), json!(-1), json!(1.5), Value::Null] {
            assert!(!is_fresh_update_mark(Some(&mark), now), "{mark}");
        }
        assert!(!is_fresh_update_mark(None, now));
    }

    #[tokio::test]
    async fn saving_what_is_already_there_does_not_touch_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let windows = [window("sessions/new?workingDir=%2Fp", 10)];
        save(&state_file(&dir), &windows).await;
        let before = std::fs::metadata(state_file(&dir))
            .unwrap()
            .modified()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(save(&state_file(&dir), &windows).await.is_ok());
        let after = std::fs::metadata(state_file(&dir))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(before, after);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_understood_is_kept_aside_once_and_read_as_nothing() {
        for (content, reason) in [
            ("{\"version\":1,\"windows\":[", "not json"),
            ("[1,2,3]", "not an object"),
            (
                "{\"version\":2,\"windows\":[]}",
                "a version from the future",
            ),
            ("{\"windows\":[]}", "no version"),
            (
                "{\"version\":\"1\",\"windows\":[]}",
                "a version that is text",
            ),
            (
                "{\"version\":1,\"windows\":{\"a\":1}}",
                "windows is not a list",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(state_file(&dir), content).unwrap();
            let loaded = load(&state_file(&dir)).await;
            assert!(loaded.windows.is_empty(), "{reason}");
            assert_eq!(loaded.notes.len(), 1, "{reason}: {:?}", loaded.notes);
            assert!(!state_file(&dir).exists(), "{reason}: the file is moved");
            assert_eq!(
                std::fs::read_to_string(bad_copy(&dir)).unwrap(),
                content,
                "{reason}: the copy is the file as it was"
            );
            // The next write starts a fresh file; the copy stays.
            assert!(save(
                &state_file(&dir),
                &[window("sessions/new?workingDir=%2Fp", 1)]
            )
            .await
            .is_ok());
            assert_eq!(load(&state_file(&dir)).await.windows.len(), 1, "{reason}");
            assert!(bad_copy(&dir).exists(), "{reason}");
        }
    }

    #[tokio::test]
    async fn a_second_bad_file_replaces_the_copy_of_the_first() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(state_file(&dir), "first {").unwrap();
        load(&state_file(&dir)).await;
        std::fs::write(state_file(&dir), "second {").unwrap();
        load(&state_file(&dir)).await;
        assert_eq!(std::fs::read_to_string(bad_copy(&dir)).unwrap(), "second {");
        let copies = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(copies, 1, "one copy, not one per start");
    }

    #[tokio::test]
    async fn an_entry_that_cannot_come_back_drops_that_window_only() {
        let dir = tempfile::tempdir().unwrap();
        let content = json!({
            "version": 1,
            "windows": [
                { "route": "sessions/a?workingDir=%2Fp", "x": 1, "y": 2, "width": 1000, "height": 700 },
                { "route": "diff/toolu_1?workingDir=%2Fp", "x": 1, "y": 2, "width": 1000, "height": 700 },
                { "route": "https://evil.example/", "x": 1, "y": 2, "width": 1000, "height": 700 },
                { "route": "sessions/b?evil=1" },
                "not an entry",
                { "route": "settings?workingDir=%2Fp" }
            ]
        });
        std::fs::write(state_file(&dir), content.to_string()).unwrap();
        let loaded = load(&state_file(&dir)).await;
        let routes: Vec<_> = loaded.windows.iter().map(|w| w.route.as_str()).collect();
        assert_eq!(
            routes,
            ["sessions/a?workingDir=%2Fp", "settings?workingDir=%2Fp"]
        );
        assert_eq!(loaded.notes.len(), 4);
        assert!(loaded.notes[0].contains("window 2"), "{:?}", loaded.notes);
        assert!(
            loaded.notes[0].contains("diff/toolu_1"),
            "{:?}",
            loaded.notes
        );
        // A file with a bad entry is still the app's file: nothing is moved.
        assert!(state_file(&dir).exists());
        assert!(!bad_copy(&dir).exists());
    }

    #[tokio::test]
    async fn a_file_with_more_windows_than_any_session_has_is_cut() {
        let dir = tempfile::tempdir().unwrap();
        let entries: Vec<_> = (0..MAX_WINDOWS + 5)
            .map(|i| json!({ "route": format!("sessions/s{i}?workingDir=%2Fp") }))
            .collect();
        std::fs::write(
            state_file(&dir),
            json!({ "version": 1, "windows": entries }).to_string(),
        )
        .unwrap();
        let loaded = load(&state_file(&dir)).await;
        assert_eq!(loaded.windows.len(), MAX_WINDOWS);
        assert_eq!(
            loaded.windows[MAX_WINDOWS - 1].route,
            "sessions/s15?workingDir=%2Fp"
        );
        assert!(loaded.notes[0].contains("last 5"), "{:?}", loaded.notes);
    }

    #[tokio::test]
    async fn the_directory_is_made_on_the_first_write() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join(".ai-bridge").join(FILE_NAME);
        assert!(save(&nested, &[window("sessions/new?workingDir=%2Fp", 1)])
            .await
            .is_ok());
        assert_eq!(load(&nested).await.windows.len(), 1);
    }
}
