//! Turning one transcript line into a searchable row, and a row into a hit.
//!
//! Ports `contentText`, `indexEntry`, `resultFor` and `entryBytes` of
//! `backend/src/core/features/conversation-search.ts`.
//!
//! JavaScript measured every string in UTF-16 code units, and the numbers it produced travel to
//! the webview (`navigationRanges`, the snippet window) and into the cache's byte accounting. So
//! the lengths and offsets here are UTF-16 as well, and are converted to byte offsets only to cut
//! a Rust string.

use super::fold::{fold, unfolded};
use super::index::ScanState;
use crate::sessions::js::{is_js_whitespace, js_len, js_trim};
use regex::Regex;
use serde::Serialize;
use serde_json::{Number, Value};
use std::sync::OnceLock;

/// Keys that carry ids, signatures and binary data rather than conversation text.
const SKIPPED_KEYS: [&str; 6] = ["source", "data", "id", "tool_use_id", "type", "signature"];

/// How much of a tool-use id map one transcript may retain.
pub(super) const MAX_TOOL_REFERENCE_BYTES: i64 = 4 * 1024 * 1024;

/// `^[a-zA-Z0-9_-]{1,160}$`
pub(crate) fn is_safe_id(text: &str) -> bool {
    (1..=160).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Where a hit at a given offset of a row's text navigates to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NavigationRange {
    /// End of the block, in UTF-16 units of the row's text.
    pub end: usize,
    pub uuid: String,
}

/// One user or assistant entry, flattened to the text a search looks through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IndexedEntry {
    pub working_dir: String,
    pub session_id: String,
    pub message_uuid: String,
    pub source_message_uuid: String,
    pub role: String,
    pub title: String,
    pub timestamp: Option<String>,
    pub text: String,
    /// Byte offset in the file just past this entry's line.
    pub end: u64,
    pub navigation_ranges: Vec<NavigationRange>,
}

/// A hit, in the shape the webview receives it (key order as the Node object had it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub working_dir: String,
    pub session_id: String,
    pub message_uuid: String,
    pub source_message_uuid: String,
    pub role: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    pub snippet: String,
}

/// Why a line did not become a row.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum IndexError {
    /// The line was not usable JSON (`JSON.parse` threw, or the value was `null`).
    Unusable,
    /// This transcript's tool-use bookkeeping outgrew its budget.
    ToolReferenceLimit,
}

/// `String(value)` for a JSON number.
fn number_text(number: &Number) -> String {
    if let Some(float) = number.as_f64().filter(|_| number.is_f64()) {
        let magnitude = float.abs();
        if magnitude != 0.0 && !(1e-6..1e21).contains(&magnitude) {
            // JavaScript switches to exponent form outside this range, and writes the sign.
            let text = format!("{float:e}");
            return match text.split_once('e') {
                Some((mantissa, exponent)) if !exponent.starts_with('-') => {
                    format!("{mantissa}e+{exponent}")
                }
                _ => text,
            };
        }
        return float.to_string();
    }
    number.to_string()
}

/// Append the text of `value` to `out` (`contentText`), returning whether anything was added.
///
/// Visible text, thoughts, command and tool inputs and tool outputs count; ids, signatures and
/// image or document data do not. Pieces are separated by a newline, and empty ones are skipped.
fn write_text(value: &Value, depth: usize, out: &mut String) -> bool {
    if depth > 12 {
        return false;
    }
    match value {
        Value::Null => false,
        Value::String(text) => {
            out.push_str(text);
            !text.is_empty()
        }
        Value::Bool(flag) => {
            out.push_str(if *flag { "true" } else { "false" });
            true
        }
        Value::Number(number) => {
            out.push_str(&number_text(number));
            true
        }
        Value::Array(items) => write_children(items.iter(), depth, out),
        Value::Object(record) => {
            if matches!(
                record.get("type").and_then(Value::as_str),
                Some("image" | "document")
            ) {
                return false;
            }
            write_children(
                record
                    .iter()
                    .filter(|(key, _)| !SKIPPED_KEYS.contains(&key.as_str()))
                    .map(|(_, child)| child),
                depth,
                out,
            )
        }
    }
}

fn write_children<'a>(
    children: impl Iterator<Item = &'a Value>,
    depth: usize,
    out: &mut String,
) -> bool {
    let mut any = false;
    for child in children {
        let mark = out.len();
        if any {
            out.push('\n');
        }
        if write_text(child, depth + 1, out) {
            any = true;
        } else {
            out.truncate(mark);
        }
    }
    any
}

/// `contentText(value)`
pub(super) fn content_text(value: &Value) -> String {
    let mut out = String::new();
    write_text(value, 0, &mut out);
    out
}

fn workflow_tool_id(text: &str) -> Option<String> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r"<tool-use-id>\s*([^<]+)\s*</tool-use-id>").expect("a valid pattern")
    });
    pattern
        .captures(text)
        .and_then(|captures| captures.get(1))
        .map(|id| js_trim(id.as_str()).to_owned())
        .filter(|id| !id.is_empty())
}

/// The first 100 UTF-16 units of `text` with every run of whitespace folded into one space.
fn title_from(text: &str) -> String {
    let mut title = String::new();
    let mut units = 0;
    let mut in_space = false;
    for c in text.chars() {
        units += c.len_utf16();
        if units > 100 {
            break;
        }
        if is_js_whitespace(c) {
            if !in_space {
                title.push(' ');
            }
            in_space = true;
        } else {
            title.push(c);
            in_space = false;
        }
    }
    title
}

/// `indexEntry`: the row for one transcript line, or `None` when the line is not a user or
/// assistant message with text. Updates the scan's `cwd`, title and tool-use map.
pub(super) fn index_entry(
    raw: &str,
    end: u64,
    state: &mut ScanState,
    session_id: &str,
) -> Result<Option<IndexedEntry>, IndexError> {
    let entry: Value = serde_json::from_str(raw).map_err(|_| IndexError::Unusable)?;
    let record = match &entry {
        Value::Object(record) => record,
        // `null.cwd` throws; every other value merely has no fields.
        Value::Null => return Err(IndexError::Unusable),
        _ => return Ok(None),
    };
    // The first one names the chat's folder, as the project list reads it. A later one is where a
    // command of the agent went, and the chat cannot be opened from there.
    if let Some(cwd) = record.get("cwd").and_then(Value::as_str) {
        if state.cwd.is_empty() {
            state.cwd = cwd.to_owned();
        }
    }
    if let Some(title) = record.get("customTitle").and_then(Value::as_str) {
        state.title = title.to_owned();
    }
    if record.get("isSidechain") == Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let Some(uuid) = record
        .get("uuid")
        .and_then(Value::as_str)
        .filter(|uuid| is_safe_id(uuid))
    else {
        return Ok(None);
    };
    let role = match record.get("type").and_then(Value::as_str) {
        Some(role @ ("user" | "assistant")) => role,
        _ => return Ok(None),
    };
    let Some(message) = record.get("message").filter(|m| m.is_object()) else {
        return Ok(None);
    };

    let mut target_uuid = record
        .get("sourceToolUseID")
        .and_then(Value::as_str)
        .map_or_else(
            || uuid.to_owned(),
            |id| {
                state
                    .tools
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| uuid.to_owned())
            },
        );
    let mut navigation_ranges: Vec<NavigationRange> = Vec::new();
    let mut text = String::new();
    let mut text_len = 0usize;

    match message.get("content") {
        Some(Value::Array(blocks)) => {
            for block in blocks {
                if !matches!(block, Value::Object(_) | Value::Array(_)) {
                    continue;
                }
                let block_type = block.get("type").and_then(Value::as_str);
                if block_type == Some("tool_use") {
                    if let Some(id) = block.get("id").and_then(Value::as_str) {
                        let bytes = match state.tools.get(id) {
                            None => ((js_len(id) + js_len(uuid)) * 2 + 64) as i64,
                            Some(previous) => (js_len(uuid) as i64 - js_len(previous) as i64) * 2,
                        };
                        if state.tool_reference_bytes + bytes > MAX_TOOL_REFERENCE_BYTES {
                            return Err(IndexError::ToolReferenceLimit);
                        }
                        state.tool_reference_bytes += bytes;
                        state.tools.insert(id.to_owned(), uuid.to_owned());
                    }
                }
                let mut block_target = target_uuid.clone();
                if block_type == Some("tool_result") {
                    if let Some(id) = block.get("tool_use_id").and_then(Value::as_str) {
                        block_target = state
                            .tools
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| uuid.to_owned());
                    }
                }
                let mark = text.len();
                if !text.is_empty() {
                    text.push('\n');
                }
                let separator_len = text.len() - mark;
                if !write_text(block, 0, &mut text) {
                    text.truncate(mark);
                    continue;
                }
                text_len += separator_len + js_len(&text[mark + separator_len..]);
                navigation_ranges.push(NavigationRange {
                    end: text_len,
                    uuid: block_target,
                });
            }
        }
        Some(content) => text = content_text(content),
        None => {}
    }

    if let Some(workflow_tool) = workflow_tool_id(&text) {
        if let Some(owner) = state.tools.get(&workflow_tool) {
            target_uuid = owner.clone();
        }
        // A workflow notification is folded into its tool card by the WebView. Text blocks start
        // out pointing at the hidden notification; move those ranges to the owner too, and keep
        // the distinct owners of ordinary tool results.
        for range in &mut navigation_ranges {
            if range.uuid == uuid {
                range.uuid = target_uuid.clone();
            }
        }
    }
    if js_trim(&text).is_empty() {
        return Ok(None);
    }
    if state.title.is_empty() && role == "user" {
        state.title = title_from(&text);
    }
    Ok(Some(IndexedEntry {
        working_dir: if state.cwd.is_empty() {
            state.working_dir.clone()
        } else {
            state.cwd.clone()
        },
        session_id: session_id.to_owned(),
        message_uuid: target_uuid,
        source_message_uuid: uuid.to_owned(),
        role: role.to_owned(),
        title: if state.title.is_empty() {
            session_id.to_owned()
        } else {
            state.title.clone()
        },
        timestamp: record
            .get("timestamp")
            .and_then(Value::as_str)
            .map(str::to_owned),
        text,
        end,
        navigation_ranges,
    }))
}

/// The byte index of UTF-16 offset `units` of `text`, rounded up to a character boundary (an
/// offset inside a surrogate pair belongs to the pair).
fn byte_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (index, c) in text.char_indices() {
        if seen >= units {
            return index;
        }
        seen += c.len_utf16();
    }
    text.len()
}

/// `resultFor`: the hit for `query` (already folded, [`fold`]) in `row`, if its text holds it.
pub(super) fn result_for(row: &IndexedEntry, query: &str) -> Option<SearchResult> {
    let at_byte = fold(&row.text).find(query)?;
    if row.working_dir.is_empty() {
        return None;
    }
    let at = js_len(&row.text[..unfolded(&row.text, at_byte)]);
    let text_len = js_len(&row.text);
    let start = at.saturating_sub(75);
    let finish = text_len.min(at + js_len(query) + 150);
    let message_uuid = row
        .navigation_ranges
        .iter()
        .find(|range| at < range.end)
        .map_or(&row.message_uuid, |range| &range.uuid)
        .clone();
    let window = if start < finish {
        &row.text[byte_at(&row.text, start)..byte_at(&row.text, finish)]
    } else {
        ""
    };
    Some(SearchResult {
        working_dir: row.working_dir.clone(),
        session_id: row.session_id.clone(),
        message_uuid,
        source_message_uuid: row.source_message_uuid.clone(),
        role: row.role.clone(),
        title: row.title.clone(),
        timestamp: row.timestamp.clone(),
        snippet: format!(
            "{}{window}{}",
            if start > 0 { "…" } else { "" },
            if finish < text_len { "…" } else { "" }
        ),
    })
}

/// `entryBytes`: what a row costs in the small-file cache.
pub(super) fn entry_bytes(row: &IndexedEntry) -> usize {
    let strings = js_len(&row.text)
        + js_len(&row.working_dir)
        + js_len(&row.session_id)
        + js_len(&row.message_uuid)
        + js_len(&row.source_message_uuid)
        + js_len(&row.title)
        + row.timestamp.as_deref().map_or(0, js_len);
    512 + strings * 2
        + row
            .navigation_ranges
            .iter()
            .map(|range| 64 + js_len(&range.uuid) * 2)
            .sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state() -> ScanState {
        ScanState::for_test("/work")
    }

    fn index(entry: Value, state: &mut ScanState) -> Option<IndexedEntry> {
        index_entry(&entry.to_string(), 10, state, "session-a").unwrap()
    }

    #[test]
    fn ids_are_the_safe_alphabet_up_to_160_characters() {
        assert!(is_safe_id("session-a_1"));
        assert!(is_safe_id(&"a".repeat(160)));
        assert!(!is_safe_id(&"a".repeat(161)));
        assert!(!is_safe_id(""));
        assert!(!is_safe_id("../../outside"));
        assert!(!is_safe_id("a b"));
        assert!(!is_safe_id("ı"));
    }

    #[test]
    fn content_text_keeps_text_and_inputs_and_drops_ids_and_image_data() {
        let block = json!({
            "type": "tool_use", "id": "tool1", "name": "Bash", "input": { "command": "printf NEEDLE" }
        });
        assert_eq!(content_text(&block), "Bash\nprintf NEEDLE");
        let image = json!({ "type": "image", "source": { "type": "base64", "data": "needle" } });
        assert_eq!(content_text(&image), "");
        assert_eq!(
            content_text(&json!([{ "type": "text", "text": "a" }, { "type": "document" }, "b"])),
            "a\nb"
        );
        assert_eq!(
            content_text(&json!({ "n": 3, "t": true, "z": null, "s": "" })),
            "3\ntrue"
        );
        assert_eq!(content_text(&json!(1.5)), "1.5");
    }

    #[test]
    fn content_text_stops_at_depth_twelve() {
        let mut value = json!("deep");
        for _ in 0..13 {
            value = json!([value]);
        }
        assert_eq!(content_text(&value), "");
        let mut value = json!("shallow");
        for _ in 0..12 {
            value = json!([value]);
        }
        assert_eq!(content_text(&value), "shallow");
    }

    #[test]
    fn numbers_print_the_way_javascript_prints_them() {
        let text = |value: Value| number_text(value.as_number().unwrap());
        assert_eq!(text(json!(120000)), "120000");
        assert_eq!(text(json!(100.0)), "100");
        assert_eq!(text(json!(0.1)), "0.1");
        assert_eq!(text(json!(1e21)), "1e+21");
        assert_eq!(text(json!(1.5e-7)), "1.5e-7");
        assert_eq!(text(json!(-3)), "-3");
    }

    #[test]
    fn a_user_message_becomes_a_row_with_its_title_and_directory() {
        let mut state = state();
        let row = index(
            json!({ "type": "user", "uuid": "m1", "cwd": "/work", "timestamp": "2026-01-01T00:00:00Z",
                    "message": { "content": "  hello\n\n  world  " } }),
            &mut state,
        )
        .unwrap();
        assert_eq!(row.working_dir, "/work");
        assert_eq!(row.message_uuid, "m1");
        assert_eq!(row.source_message_uuid, "m1");
        assert_eq!(row.role, "user");
        assert_eq!(row.title, " hello world ");
        assert_eq!(row.timestamp.as_deref(), Some("2026-01-01T00:00:00Z"));
        assert_eq!(row.end, 10);
        assert!(row.navigation_ranges.is_empty());
    }

    #[test]
    fn a_chat_stays_in_the_folder_it_began_in_when_the_agent_goes_into_another() {
        let mut state = ScanState::for_test("");
        let line = |cwd: &str| json!({ "type": "user", "uuid": "m1", "cwd": cwd, "message": { "content": "hello" } });
        index(line("/work"), &mut state).unwrap();
        let row = index(line("/work/webview"), &mut state).unwrap();
        assert_eq!(row.working_dir, "/work");
    }

    #[test]
    fn the_working_directory_falls_back_to_the_search_scope_and_the_title_to_the_session_id() {
        let mut state = state();
        let row = index(
            json!({ "type": "assistant", "uuid": "m1", "message": { "content": "answer" } }),
            &mut state,
        )
        .unwrap();
        assert_eq!(row.working_dir, "/work");
        assert_eq!(row.title, "session-a");
        let mut all = ScanState::for_test("");
        let row = index(
            json!({ "type": "assistant", "uuid": "m1", "message": { "content": "answer" } }),
            &mut all,
        )
        .unwrap();
        assert_eq!(row.working_dir, "");
        assert!(result_for(&row, "answer").is_none());
    }

    #[test]
    fn a_custom_title_wins_over_the_first_prompt() {
        let mut state = state();
        index(
            json!({ "type": "summary", "uuid": "t", "customTitle": "Named", "message": {} }),
            &mut state,
        );
        let row = index(
            json!({ "type": "user", "uuid": "m1", "message": { "content": "first prompt" } }),
            &mut state,
        )
        .unwrap();
        assert_eq!(row.title, "Named");
    }

    #[test]
    fn lines_that_are_not_conversation_text_are_not_rows() {
        let mut state = state();
        for entry in [
            json!({ "type": "user", "uuid": "m", "isSidechain": true, "message": { "content": "x" } }),
            json!({ "type": "user", "uuid": "../m", "message": { "content": "x" } }),
            json!({ "type": "user", "message": { "content": "x" } }),
            json!({ "type": "system", "uuid": "m", "message": { "content": "x" } }),
            json!({ "type": "user", "uuid": "m" }),
            json!({ "type": "user", "uuid": "m", "message": "text" }),
            json!({ "type": "user", "uuid": "m", "message": { "content": "   " } }),
            json!({ "type": "user", "uuid": "m", "message": { "content": [
                { "type": "image", "source": { "type": "base64", "data": "needle" } }] } }),
            json!(5),
            json!([1]),
        ] {
            assert_eq!(index(entry.clone(), &mut state), None, "{entry}");
        }
        assert_eq!(
            index_entry("null", 0, &mut state, "s"),
            Err(IndexError::Unusable)
        );
        assert_eq!(
            index_entry("{broken", 0, &mut state, "s"),
            Err(IndexError::Unusable)
        );
    }

    #[test]
    fn a_tool_output_navigates_to_the_assistant_message_that_ran_the_tool() {
        let mut state = state();
        index(
            json!({ "type": "assistant", "uuid": "assistant-1", "message": { "content": [
                { "type": "tool_use", "id": "tool1", "name": "Bash", "input": { "command": "first" } }] } }),
            &mut state,
        )
        .unwrap();
        let row = index(
            json!({ "type": "user", "uuid": "outputs", "message": { "content": [
                { "type": "tool_result", "tool_use_id": "tool1", "content": "needle output" },
                { "type": "text", "text": "plain" }] } }),
            &mut state,
        )
        .unwrap();
        assert_eq!(row.source_message_uuid, "outputs");
        // The entry itself still belongs to the user message; the block belongs to the tool.
        assert_eq!(row.message_uuid, "outputs");
        assert_eq!(
            row.navigation_ranges,
            vec![
                NavigationRange {
                    end: 13,
                    uuid: "assistant-1".into()
                },
                NavigationRange {
                    end: 19,
                    uuid: "outputs".into()
                },
            ]
        );
        let hit = result_for(&row, "needle").unwrap();
        assert_eq!(hit.message_uuid, "assistant-1");
        assert_eq!(hit.source_message_uuid, "outputs");
    }

    #[test]
    fn a_workflow_notification_is_folded_into_its_tool_card() {
        let mut state = state();
        index(
            json!({ "type": "assistant", "uuid": "assistant", "message": { "content": [
                { "type": "tool_use", "id": "workflow", "name": "Task", "input": { "prompt": "work" } }] } }),
            &mut state,
        )
        .unwrap();
        let row = index(
            json!({ "type": "user", "uuid": "hidden-notification", "message": { "content": [
                { "type": "text", "text": "<task-notification><tool-use-id> workflow </tool-use-id>" },
                { "type": "text", "text": "<summary>needle result</summary></task-notification>" }] } }),
            &mut state,
        )
        .unwrap();
        assert_eq!(row.message_uuid, "assistant");
        assert!(row.navigation_ranges.iter().all(|r| r.uuid == "assistant"));
        let hit = result_for(&row, "needle").unwrap();
        assert_eq!(hit.message_uuid, "assistant");
        assert_eq!(hit.source_message_uuid, "hidden-notification");
    }

    #[test]
    fn a_source_tool_use_id_points_the_entry_at_its_tool() {
        let mut state = state();
        index(
            json!({ "type": "assistant", "uuid": "owner", "message": { "content": [
                { "type": "tool_use", "id": "t9", "name": "Bash", "input": {} }] } }),
            &mut state,
        );
        let row = index(
            json!({ "type": "user", "uuid": "echo", "sourceToolUseID": "t9", "message": { "content": "text" } }),
            &mut state,
        )
        .unwrap();
        assert_eq!(row.message_uuid, "owner");
    }

    #[test]
    fn tool_bookkeeping_has_a_budget() {
        let mut state = state();
        let entry = json!({ "type": "assistant", "uuid": "owner", "message": { "content": [
            { "type": "tool_use", "id": "x".repeat(1_500_000), "name": "Bash", "input": {} }] } });
        assert!(index(entry.clone(), &mut state).is_some());
        let result = index_entry(&entry.to_string(), 0, &mut state, "s");
        // The same id again only re-points the owner, so it costs nothing more.
        assert!(result.is_ok());
        let other = json!({ "type": "assistant", "uuid": "owner2", "message": { "content": [
            { "type": "tool_use", "id": "y".repeat(1_000_000), "name": "Bash", "input": {} }] } });
        assert_eq!(
            index_entry(&other.to_string(), 0, &mut state, "s"),
            Err(IndexError::ToolReferenceLimit)
        );
    }

    fn row(text: &str) -> IndexedEntry {
        IndexedEntry {
            working_dir: "/work".into(),
            session_id: "s".into(),
            message_uuid: "m".into(),
            source_message_uuid: "m".into(),
            role: "user".into(),
            title: "t".into(),
            timestamp: None,
            text: text.into(),
            end: 0,
            navigation_ranges: vec![],
        }
    }

    #[test]
    fn a_snippet_shows_75_characters_before_and_150_after() {
        let text = format!("{}needle{}", "a".repeat(100), "b".repeat(200));
        let hit = result_for(&row(&text), "needle").unwrap();
        assert_eq!(
            hit.snippet,
            format!("…{}needle{}…", "a".repeat(75), "b".repeat(150))
        );
        let short = result_for(&row("a needle here"), "needle").unwrap();
        assert_eq!(short.snippet, "a needle here");
    }

    #[test]
    fn matching_ignores_case_and_a_miss_is_none() {
        assert!(result_for(&row("A NEEDLE"), "needle").is_some());
        // Many letters that fold to fewer bytes stand before the words: the line shown is still theirs.
        let text = format!("{} İzin hatası{}", "İ".repeat(200), "b".repeat(200));
        let hit = result_for(&row(&text), "izin hatasi").unwrap();
        assert_eq!(
            hit.snippet,
            format!("…{} İzin hatası{}…", "İ".repeat(74), "b".repeat(150))
        );
        assert!(result_for(&row("haystack"), "needle").is_none());
    }

    #[test]
    fn offsets_count_utf16_units_so_astral_characters_count_twice() {
        // The match sits after 40 emoji (80 units) and a space, so the window starts at unit 6.
        let text = format!("{} needle tail", "😀".repeat(40));
        let hit = result_for(&row(&text), "needle").unwrap();
        assert!(hit.snippet.starts_with('…'));
        assert!(hit.snippet.contains("needle tail"));
        // 81 units to the match, minus 75: three emoji (6 units) are cut off.
        assert!(hit.snippet.starts_with(&format!("…{}", "😀".repeat(37))));
    }

    #[test]
    fn a_hit_in_a_later_block_navigates_to_that_block() {
        let mut entry = row("one\ntwo needle");
        entry.navigation_ranges = vec![
            NavigationRange {
                end: 3,
                uuid: "first".into(),
            },
            NavigationRange {
                end: 14,
                uuid: "second".into(),
            },
        ];
        assert_eq!(result_for(&entry, "needle").unwrap().message_uuid, "second");
        assert_eq!(result_for(&entry, "one").unwrap().message_uuid, "first");
    }

    #[test]
    fn a_hit_is_serialised_in_the_order_node_built_it() {
        let mut entry = row("needle");
        entry.timestamp = Some("2026-01-01T00:00:00Z".into());
        let text = serde_json::to_string(&result_for(&entry, "needle").unwrap()).unwrap();
        assert_eq!(
            text,
            r#"{"workingDir":"/work","sessionId":"s","messageUuid":"m","sourceMessageUuid":"m","role":"user","title":"t","timestamp":"2026-01-01T00:00:00Z","snippet":"needle"}"#
        );
        let without =
            serde_json::to_string(&result_for(&row("needle"), "needle").unwrap()).unwrap();
        assert!(!without.contains("timestamp"));
    }

    #[test]
    fn a_row_costs_more_with_more_text_and_more_blocks() {
        let small = row("x");
        let mut large = row(&"x".repeat(1000));
        large.navigation_ranges = vec![
            NavigationRange {
                end: 1,
                uuid: "abc".into()
            };
            10
        ];
        assert_eq!(entry_bytes(&small), 512 + (1 + 5 + 1 + 1 + 1 + 1) * 2);
        assert!(entry_bytes(&large) > entry_bytes(&small) + 2000 + 10 * 64);
    }
}
