//! Safe read-modify-write for JSON files we do not own.
//!
//! Ports `backend/src/core/features/atomic-json.ts` and its tests. Every function here exists
//! because of one incident (issue #386): a user's `~/.claude/settings.json` went from 20 keys to 3.
//! Two defects had to line up for that, and both are addressed here.
//!
//! 1. **The write was not atomic.** Truncate-then-write, with two writers overlapping, leaves the
//!    shorter payload with the tail of the longer one behind it, and the file no longer parses.
//! 2. **"cannot be read" was treated as "is empty".** Returning `{}` for an unparseable file is
//!    reasonable for a reader and destructive as the read half of a read-modify-write: a file we
//!    merely failed to read is reborn holding a single key.
//!
//! These files are the user's, not ours (their MCP servers, status line, plugin list, CLI
//! preferences), so the answer to "I could not read it" is to refuse the write.

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// What a read for a read-modify-write found.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonRead {
    Ok(Map<String, Value>),
    Unreadable { reason: String },
}

/// Outcome of an attempted update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonUpdate {
    Ok,
    Error(String),
}

impl JsonUpdate {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok)
    }
}

fn describe_value(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Array(_) => "an array",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Object(_) => "an object",
    }
}

/// `readFile(path, 'utf-8')`: the whole file as text, with every byte sequence that is not valid
/// UTF-8 replaced by U+FFFD instead of failing the read.
///
/// A settings file edited by hand in a legacy code page (cp1254, say) still reads: the bad bytes
/// become replacement characters inside whatever string or comment held them, and the JSON around
/// them parses as before. A file that still does not parse after this stays protected from writes.
/// A byte order mark is kept as a leading U+FEFF, as Node keeps it.
pub async fn read_text_lossy(path: &Path) -> std::io::Result<String> {
    let bytes = tokio::fs::read(path).await?;
    Ok(decode_lossy(bytes))
}

/// The decode of [`read_text_lossy`] for bytes already in memory.
pub fn decode_lossy(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|invalid| String::from_utf8_lossy(invalid.as_bytes()).into_owned())
}

/// What JavaScript's `String.prototype.trim` strips (WhiteSpace and LineTerminator). It differs from
/// Rust's `char::is_whitespace` in two places that matter here: U+FEFF (a byte order mark) is
/// whitespace, and U+0085 is not.
fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// `raw.trim() === ''`
pub(crate) fn is_blank(raw: &str) -> bool {
    raw.chars().all(is_js_whitespace)
}

/// Read a JSON file as the read half of a read-modify-write, reporting an absent file and an
/// unreadable one as different things.
///
/// An existing-but-EMPTY file is `Ok` with no keys: it is the one shape where nothing can be lost
/// by writing. Valid JSON that is not an object (`null`, `[1,2,3]`, `"text"`) is unreadable, and so
/// is text that starts with a byte order mark (see [`parse_object_for_update`]).
pub async fn read_json_for_update(path: &Path) -> JsonRead {
    let raw = match read_text_lossy(path).await {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => return JsonRead::Ok(Map::new()),
        Err(e) => {
            return JsonRead::Unreadable {
                reason: e.to_string(),
            }
        }
    };
    parse_object_for_update(&raw)
}

pub(crate) fn parse_object_for_update(raw: &str) -> JsonRead {
    // No byte order mark is skipped: `JSON.parse` rejects text that starts with one, so the Node
    // backend called such a file unreadable and refused to write it, and so does this (accepting it
    // and saving it back without the BOM would be a silent edit of the user's file). A file that is
    // nothing but a BOM and whitespace is blank, as `trim()` made it there.
    if is_blank(raw) {
        return JsonRead::Ok(Map::new());
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Object(map)) => JsonRead::Ok(map),
        Ok(other) => JsonRead::Unreadable {
            reason: format!("expected a JSON object, found {}", describe_value(&other)),
        },
        Err(e) => JsonRead::Unreadable {
            reason: e.to_string(),
        },
    }
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Windows can fail a rename while an antivirus scanner, a file indexer or another process still
/// holds the target open. The condition is transient, so a short backoff turns a spurious save
/// failure into a save.
const RENAME_RETRY_DELAYS_MS: [u64; 3] = [10, 40, 120];

fn is_retryable_rename_error(error: &std::io::Error) -> bool {
    // EBUSY (16, Linux), ERROR_SHARING_VIOLATION (32) and ERROR_LOCK_VIOLATION (33) on Windows.
    error.kind() == ErrorKind::PermissionDenied
        || matches!(error.raw_os_error(), Some(16 | 32 | 33))
}

async fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match tokio::fs::rename(from, to).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                if attempt >= RENAME_RETRY_DELAYS_MS.len() || !is_retryable_rename_error(&e) {
                    return Err(e);
                }
                tokio::time::sleep(Duration::from_millis(RENAME_RETRY_DELAYS_MS[attempt])).await;
                attempt += 1;
            }
        }
    }
}

/// Write via a temp file in the same directory and `rename()` it over the target, so a reader sees
/// either the old file or the new one and never a half-written one. The temp file has to be a
/// sibling: `rename` is only atomic within one filesystem, and a temp directory can be on another.
///
/// The target's permission bits are carried over (the rename replaces the file itself), so a file
/// the user locked down to 600 does not come back readable by everyone.
pub async fn atomic_write_file(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(parent).await?;
    }
    let permissions = tokio::fs::metadata(path)
        .await
        .ok()
        .map(|m| m.permissions());

    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(name);

    let result = async {
        tokio::fs::write(&tmp, content).await?;
        if let Some(permissions) = permissions {
            // Carry the bits over. On Windows this only mirrors the read-only flag, and a
            // read-only file would then fail the rename, exactly as it would have in Node.
            #[cfg(unix)]
            tokio::fs::set_permissions(&tmp, permissions).await?;
            #[cfg(not(unix))]
            let _ = permissions;
        }
        rename_with_retry(&tmp, path).await
    }
    .await;

    if let Err(error) = result {
        // Clearing the temp file must not replace the reason the write failed.
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(error);
    }
    Ok(())
}

/// [`atomic_write_file`] for code that does not run on the async runtime: a sibling temp file, flushed
/// to the disk before the rename, renamed with the same retries and removed when anything fails, so a
/// crash or a full disk leaves the old bytes or the new ones and never part of them. `private` makes the
/// file readable by the user alone on Unix.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let result = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let mut attempt = 0;
        loop {
            match std::fs::rename(&tmp, path) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    if attempt >= RENAME_RETRY_DELAYS_MS.len() || !is_retryable_rename_error(&e) {
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(RENAME_RETRY_DELAYS_MS[attempt]));
                    attempt += 1;
                }
            }
        }
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

type FileLock = Arc<tokio::sync::Mutex<()>>;

/// Serializes updates per file path. Two read-modify-write cycles of our own overlapping would read
/// the same starting content and the second write would drop the first one's key. Cross-process
/// overlap is not what this solves - the atomic rename is.
fn file_lock(path: &Path) -> FileLock {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, FileLock>>> = OnceLock::new();
    let key = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .entry(key)
        .or_default()
        .clone()
}

/// What `mutate` returns: `None` means "nothing to change" and skips the write entirely.
pub type Mutated = Result<Option<Map<String, Value>>, String>;

/// Read a JSON file, apply `mutate`, and save the result atomically.
///
/// A file that exists but cannot be read aborts the update: it is reported as an error and left
/// exactly as it was found. `mutate` receives the parsed object and returns the replacement,
/// `Ok(None)` for "no change", or `Err(message)` to abort.
pub async fn update_json_file(
    path: &Path,
    mutate: impl FnOnce(Map<String, Value>) -> Mutated,
) -> JsonUpdate {
    let lock = file_lock(path);
    let _turn = lock.lock().await;

    let current = match read_json_for_update(path).await {
        JsonRead::Ok(map) => map,
        JsonRead::Unreadable { reason } => {
            let error = format!(
                "refusing to overwrite {}: it exists but could not be read ({reason})",
                path.display()
            );
            tracing::error!("{error}");
            return JsonUpdate::Error(error);
        }
    };

    let next = match mutate(current) {
        Ok(Some(next)) => next,
        Ok(None) => return JsonUpdate::Ok,
        Err(error) => {
            tracing::error!(path = %path.display(), %error, "failed to update");
            return JsonUpdate::Error(error);
        }
    };
    let mut text = match serde_json::to_string_pretty(&Value::Object(next)) {
        Ok(text) => text,
        Err(e) => return JsonUpdate::Error(e.to_string()),
    };
    text.push('\n');
    match atomic_write_file(path, &text).await {
        Ok(()) => JsonUpdate::Ok,
        Err(e) => {
            tracing::error!(path = %path.display(), error = %e, "failed to update");
            JsonUpdate::Error(e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("object")
    }

    fn file(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("settings.json")
    }

    #[tokio::test]
    async fn an_absent_file_is_an_empty_object_not_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            read_json_for_update(&dir.path().join("nope.json")).await,
            JsonRead::Ok(Map::new())
        );
    }

    #[tokio::test]
    async fn a_file_that_does_not_parse_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"a":1}{"a":1}"#).unwrap(); // what a torn write leaves behind
        assert!(matches!(
            read_json_for_update(&file(&dir)).await,
            JsonRead::Unreadable { .. }
        ));
    }

    #[tokio::test]
    async fn valid_json_that_is_not_an_object_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        for content in ["null", "[1,2,3]", "\"text\"", "42"] {
            std::fs::write(file(&dir), content).unwrap();
            assert!(
                matches!(
                    read_json_for_update(&file(&dir)).await,
                    JsonRead::Unreadable { .. }
                ),
                "{content}"
            );
        }
    }

    // An empty file has nothing to preserve, so writing over it loses nothing - and refusing would
    // leave the user permanently unable to save.
    #[tokio::test]
    async fn an_existing_but_empty_file_is_an_empty_object() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), "   \n").unwrap();
        assert_eq!(
            read_json_for_update(&file(&dir)).await,
            JsonRead::Ok(Map::new())
        );
    }

    #[tokio::test]
    async fn returns_the_parsed_object_when_the_file_is_readable() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"env":{"A":"1"}}"#).unwrap();
        assert_eq!(
            read_json_for_update(&file(&dir)).await,
            JsonRead::Ok(object(json!({ "env": { "A": "1" } })))
        );
    }

    // `JSON.parse` rejects a leading BOM, so Node called such a file unreadable and refused to write
    // it. Accepting it and saving it back without the BOM would be a silent edit of the user's file.
    #[tokio::test]
    async fn a_byte_order_mark_makes_a_file_unreadable_as_in_node() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), "\u{feff}{\"a\":1}").unwrap();
        assert!(matches!(
            read_json_for_update(&file(&dir)).await,
            JsonRead::Unreadable { .. }
        ));
    }

    #[tokio::test]
    async fn an_update_refuses_a_file_that_starts_with_a_byte_order_mark_and_leaves_it_alone() {
        let dir = tempfile::tempdir().unwrap();
        let with_bom = "\u{feff}{\"a\":1}";
        std::fs::write(file(&dir), with_bom).unwrap();
        let result = update_json_file(&file(&dir), |mut current| {
            current.insert("b".into(), json!(2));
            Ok(Some(current))
        })
        .await;
        assert!(matches!(&result, JsonUpdate::Error(e) if e.contains("refusing to overwrite")));
        assert_eq!(
            std::fs::read(file(&dir)).unwrap(),
            with_bom.as_bytes(),
            "the BOM must survive"
        );
    }

    // `raw.trim() === ''` is true for a BOM (U+FEFF is JavaScript whitespace): nothing to lose.
    #[tokio::test]
    async fn a_file_holding_only_a_byte_order_mark_and_whitespace_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        for content in ["\u{feff}", "\u{feff}\n  \r\n", "\u{a0}\u{2028}"] {
            std::fs::write(file(&dir), content).unwrap();
            assert_eq!(
                read_json_for_update(&file(&dir)).await,
                JsonRead::Ok(Map::new()),
                "{content:?}"
            );
        }
        // U+0085 is whitespace to Rust but not to JavaScript's trim().
        std::fs::write(file(&dir), "\u{85}").unwrap();
        assert!(matches!(
            read_json_for_update(&file(&dir)).await,
            JsonRead::Unreadable { .. }
        ));
    }

    // A hand-edited cp1254 file: Node's `readFile(..., 'utf-8')` replaces the bad bytes and goes on.
    #[tokio::test]
    async fn bytes_that_are_not_utf8_become_replacement_characters_instead_of_failing_the_read() {
        let dir = tempfile::tempdir().unwrap();
        // {"name":"<C7>a<F0>r<FD>","n":1}: the Turkish letters as single cp1254 bytes.
        let mut bytes = b"{\"name\":\"".to_vec();
        bytes.extend_from_slice(&[0xC7, b'a', 0xF0, b'r', 0xFD]);
        bytes.extend_from_slice(b"\",\"n\":1}");
        std::fs::write(file(&dir), &bytes).unwrap();

        match read_json_for_update(&file(&dir)).await {
            JsonRead::Ok(map) => {
                assert_eq!(map["n"], json!(1));
                assert_eq!(map["name"], json!("\u{fffd}a\u{fffd}r\u{fffd}"));
            }
            other => panic!("expected the file to read, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_file_that_does_not_parse_even_after_lossy_decoding_stays_protected() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = b"{\"a\": ".to_vec();
        bytes.extend_from_slice(&[0xC7, 0xF0]); // not JSON, and not UTF-8 either
        std::fs::write(file(&dir), &bytes).unwrap();
        let result = update_json_file(&file(&dir), |mut current| {
            current.insert("b".into(), json!(2));
            Ok(Some(current))
        })
        .await;
        assert!(matches!(&result, JsonUpdate::Error(e) if e.contains("refusing to overwrite")));
        assert_eq!(std::fs::read(file(&dir)).unwrap(), bytes);
    }

    #[test]
    fn decode_lossy_keeps_valid_text_and_a_leading_byte_order_mark() {
        assert_eq!(decode_lossy("héllo".as_bytes().to_vec()), "héllo");
        assert_eq!(decode_lossy("\u{feff}x".as_bytes().to_vec()), "\u{feff}x");
        assert_eq!(decode_lossy(vec![b'a', 0xFF, b'b']), "a\u{fffd}b");
    }

    #[tokio::test]
    async fn update_preserves_every_other_key_and_their_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"c":3,"a":1,"b":2}"#).unwrap();
        let result = update_json_file(&file(&dir), |mut current| {
            current.insert("a".into(), json!(10));
            Ok(Some(current))
        })
        .await;
        assert!(result.is_ok());
        let text = std::fs::read_to_string(file(&dir)).unwrap();
        assert_eq!(text, "{\n  \"c\": 3,\n  \"a\": 10,\n  \"b\": 2\n}\n");
    }

    // The wipe itself: without this guard the file comes back holding only {"model":"x"}.
    #[tokio::test]
    async fn refuses_to_write_over_a_file_that_exists_but_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let corrupted = "{\"a\":1}\n{\"a\":1}";
        std::fs::write(file(&dir), corrupted).unwrap();

        let result = update_json_file(&file(&dir), |mut current| {
            current.insert("model".into(), json!("x"));
            Ok(Some(current))
        })
        .await;

        assert!(matches!(&result, JsonUpdate::Error(e) if e.contains("refusing to overwrite")));
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), corrupted);
    }

    #[tokio::test]
    async fn creates_the_file_and_its_directory_when_nothing_is_there_yet() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a").join("b").join("settings.json");
        let result = update_json_file(&nested, |_| Ok(Some(object(json!({ "k": 1 }))))).await;
        assert!(result.is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&nested).unwrap()).unwrap();
        assert_eq!(saved, json!({ "k": 1 }));
    }

    #[tokio::test]
    async fn skips_the_write_entirely_when_mutate_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"a":1}"#).unwrap();
        let before = std::fs::metadata(file(&dir)).unwrap().modified().unwrap();
        assert!(update_json_file(&file(&dir), |_| Ok(None)).await.is_ok());
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), r#"{"a":1}"#);
        assert_eq!(
            std::fs::metadata(file(&dir)).unwrap().modified().unwrap(),
            before
        );
    }

    // Two of our own read-modify-write cycles overlapping used to read the same starting content,
    // so the second write dropped the first one's key.
    #[tokio::test]
    async fn serializes_concurrent_updates_so_no_key_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"base":true}"#).unwrap();

        let keys: Vec<String> = (0..20).map(|i| format!("k{i}")).collect();
        let path = file(&dir);
        let updates = keys.iter().map(|key| {
            let key = key.clone();
            let path = path.clone();
            tokio::spawn(async move {
                update_json_file(&path, move |mut current| {
                    current.insert(key.clone(), json!(key));
                    Ok(Some(current))
                })
                .await
            })
        });
        for update in futures_join(updates).await {
            assert!(update.is_ok());
        }
        let saved: Map<String, Value> =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut found: Vec<&str> = saved.keys().map(String::as_str).collect();
        found.sort_unstable();
        let mut expected: Vec<&str> = keys.iter().map(String::as_str).collect();
        expected.push("base");
        expected.sort_unstable();
        assert_eq!(found, expected);
    }

    async fn futures_join(
        handles: impl Iterator<Item = tokio::task::JoinHandle<JsonUpdate>>,
    ) -> Vec<JsonUpdate> {
        let mut out = Vec::new();
        for handle in handles.collect::<Vec<_>>() {
            out.push(handle.await.unwrap());
        }
        out
    }

    #[tokio::test]
    async fn leaves_no_temp_files_behind() {
        let dir = tempfile::tempdir().unwrap();
        update_json_file(&file(&dir), |_| Ok(Some(object(json!({ "a": 1 }))))).await;
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["settings.json"]);
    }

    #[tokio::test]
    async fn reports_an_error_instead_of_panicking_when_mutate_aborts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"a":1}"#).unwrap();
        let result = update_json_file(&file(&dir), |_| Err("boom".to_owned())).await;
        assert_eq!(result, JsonUpdate::Error("boom".into()));
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), r#"{"a":1}"#);
    }

    // A failed update must not wedge the chain for that path.
    #[tokio::test]
    async fn keeps_accepting_updates_after_one_fails() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), r#"{"a":1}"#).unwrap();
        update_json_file(&file(&dir), |_| Err("boom".to_owned())).await;
        let result = update_json_file(&file(&dir), |mut current| {
            current.insert("b".into(), json!(2));
            Ok(Some(current))
        })
        .await;
        assert!(result.is_ok());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(file(&dir)).unwrap()).unwrap();
        assert_eq!(saved, json!({ "a": 1, "b": 2 }));
    }

    #[tokio::test]
    async fn a_shorter_payload_never_leaves_the_tail_of_a_longer_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), json!({ "long": "x".repeat(4000) }).to_string()).unwrap();
        atomic_write_file(&file(&dir), "{\"short\":1}\n")
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(file(&dir)).unwrap(),
            "{\"short\":1}\n"
        );
    }

    // The rename replaces the file itself, so the target's bits have to be carried over. Unix only:
    // Windows has no permission bits to carry.
    #[cfg(unix)]
    #[tokio::test]
    async fn preserves_the_permission_bits_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(&dir), "{\"a\":1}").unwrap();
        std::fs::set_permissions(file(&dir), std::fs::Permissions::from_mode(0o600)).unwrap();
        atomic_write_file(&file(&dir), "{\"b\":2}\n").await.unwrap();
        let mode = std::fs::metadata(file(&dir)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
