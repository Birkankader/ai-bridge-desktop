//! The prompts the user typed in a session, for the composer's up/down-arrow history.
//!
//! Ports `backend/src/core/features/loadPromptHistory.ts` and `loadPromptHistory.test.ts`. Entries
//! are the transcript's own, in transcript order, exactly as they sit in the session file - no
//! field is renamed, dropped or rewritten. Turning an entry into composer text is the webview's
//! job.

use super::continue_prompts::is_auto_continue_prompt;
use super::js::{js_len, js_trim, js_trim_start, str_field, uuid_of};
use super::load_messages::SessionHistory;
use super::locations::SessionLocations;
use super::queued_prompts::{is_queue_operation, queued_mid_turn_counts};
use serde_json::Value;
use std::collections::HashMap;

/// How many prompts one page of history carries.
///
/// Small on purpose. The composer needs the newest few the moment the user presses Up, and pages
/// further back only if they keep walking. Sending the whole list up front is what we are
/// avoiding: measured over 197 sessions of this repo, the newest 100 prompts serialise to 8KB at
/// the median but 21MB at the worst, because a prompt carries whatever was pasted into it (base64
/// images, long text).
pub const PROMPT_HISTORY_PAGE_SIZE: usize = 20;

/// How many bytes of entries one page may carry.
///
/// A count alone does not bound a page, because one prompt can be arbitrarily large on its own: a
/// prompt with a pasted screenshot carries the image as base64, and the worst session measured
/// serialises 100 prompts to 21MB. Stripping the image blocks out of the entry is not an option -
/// that is the entry editing the original-data principle forbids - so the page is bounded by size
/// instead, which is the range split the same principle allows.
///
/// A page always yields at least one entry, so an oversized prompt is still reachable; it just
/// arrives on a page of its own.
pub const PROMPT_HISTORY_PAGE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct PromptHistoryPage {
    /// The matching entries, in transcript order (oldest first).
    pub entries: Vec<Value>,
    /// More prompts exist before this page.
    pub has_more: bool,
    /// Cursor for the next page: the uuid of this page's oldest entry.
    pub oldest_uuid: Option<String>,
}

/// CLI-authored text that occupies a `user` entry without a human having typed it.
///
/// Content is the only signal for these. Measured across every project on the machine the Node
/// version was written on, no field distinguishes them from a real prompt - not even
/// `permissionMode`, which the CLI stamps on anything it *processes* as a prompt including the
/// ones it writes itself: 153 `<task-notification>`, 25 `<ide_opened_file>` and 11
/// `<system-reminder>` entries all carried it.
///
/// Anchored at the start, and listed by name rather than matching any tag, so a prompt that merely
/// opens with markup the user typed still counts as typed.
const CLI_AUTHORED_PREFIXES: [&str; 7] = [
    "<command-name>",
    "<command-message>",
    "<local-command-stdout>",
    "<task-notification>",
    "<ide_opened_file>",
    "<system-reminder>",
    "[Request interrupted by user",
];

fn is_cli_authored_text(text: &str) -> bool {
    let text = js_trim_start(text);
    CLI_AUTHORED_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
}

/// The text a `user` entry carries, ignoring non-text blocks.
fn text_of(entry: &Value) -> String {
    let content = entry.get("message").and_then(|m| m.get("content"));
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|block| block.is_object() && str_field(block, "type") == Some("text"))
            .map(|block| str_field(block, "text").unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn has_tool_result_block(entry: &Value) -> bool {
    entry
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .is_some_and(|blocks| {
            blocks
                .iter()
                .any(|block| str_field(block, "type") == Some("tool_result"))
        })
}

fn flag(entry: &Value, key: &str) -> bool {
    super::js::is_truthy(entry.get(key))
}

/// Whether a chain entry is a prompt the user actually typed.
///
/// Most `user` entries are not: in one 9,326-line session, 1,281 of 1,345 `user` entries were
/// tool_result plumbing and only ~46 were typed. So the test is a series of nets, each justified
/// by what was measured in real transcripts:
///
/// 1. Structural flags the CLI does set - isMeta (skill preambles, image dimension notes),
///    isCompactSummary (the continuation blob), isSidechain (subagent turns), isSynthetic /
///    sourceToolUseID (skill-expanded prompts).
/// 2. tool_result blocks, and entries whose text is empty once non-text blocks are ignored.
/// 3. `permissionMode`, which the CLI stamps on every entry it *processed* as a prompt. That is a
///    weaker claim than "a human typed this" - the CLI stamps its own injected prompts too - but
///    it is exact in the other direction: not one of the 29,721 tool results, meta entries or
///    interrupt markers carried it. So it is used to reject, never on its own to accept, and only
///    for chains that stamp it at all, so a session written by a CLI old enough not to set the
///    field degrades to the other nets rather than reporting an empty history.
/// 4. [`CLI_AUTHORED_PREFIXES`], which catches what is left: the entries the CLI wrote into the
///    conversation itself, which no field sets apart.
pub fn is_typed_prompt(entry: &Value, chain_stamps_permission_mode: bool) -> bool {
    if str_field(entry, "type") != Some("user") {
        return false;
    }
    if [
        "isMeta",
        "isCompactSummary",
        "isSidechain",
        "isSynthetic",
        "sourceToolUseID",
    ]
    .iter()
    .any(|key| flag(entry, key))
    {
        return false;
    }
    if has_tool_result_block(entry) {
        return false;
    }

    let text = text_of(entry);
    if js_trim(&text).is_empty() {
        return false;
    }
    if is_cli_authored_text(&text) {
        return false;
    }
    // Sent by automatic API recovery, not typed.
    if is_auto_continue_prompt(&text) {
        return false;
    }

    if chain_stamps_permission_mode && entry.get("permissionMode").is_none() {
        return false;
    }
    true
}

/// Whether any `user` entry in the chain carries `permissionMode`.
pub fn chain_stamps_permission_mode(chain: &[Value]) -> bool {
    chain.iter().any(|entry| {
        str_field(entry, "type") == Some("user") && entry.get("permissionMode").is_some()
    })
}

/// The prompts of a chain, in transcript order, including the ones that exist only as queue
/// bookkeeping.
///
/// A message typed while a turn is running never becomes a `user` entry at all - the CLI records
/// an `enqueue` and a `remove` and nothing else - so a filter that only looks at `user` entries
/// silently loses it. The chat transcript already rebuilds those; this is the same recovery for
/// the history, off the same shared pairing rule, so a message cannot show up in the transcript
/// and be missing from the history.
///
/// The queue entry is taken at its `enqueue`, which is when the user typed it. (The transcript
/// instead renders it at the `remove`, where the CLI consumed it, because that is where the bubble
/// belongs in the reply flow. Both orderings agree on the order of the prompts themselves, which
/// is all the history walks.)
pub fn collect_prompts(chain: &[Value]) -> Vec<&Value> {
    let stamped = chain_stamps_permission_mode(chain);
    let queued_mid_turn = queued_mid_turn_counts(chain);
    let mut taken_so_far: HashMap<&str, usize> = HashMap::new();

    let mut prompts = Vec::new();
    for entry in chain {
        if is_queue_operation(entry) {
            if str_field(entry, "operation") != Some("enqueue") {
                continue;
            }
            let Some(content) = str_field(entry, "content") else {
                continue;
            };
            let taken = taken_so_far.entry(content).or_default();
            *taken += 1;
            if *taken <= queued_mid_turn.get(content).copied().unwrap_or(0) {
                prompts.push(entry);
            }
            continue;
        }
        if is_typed_prompt(entry, stamped) {
            prompts.push(entry);
        }
    }
    prompts
}

/// One page of the prompts typed in a session, newest page first.
///
/// Mirrors the transcript paging contract on purpose (`beforeUuid` cursor, `hasMore`,
/// `oldestUuid`) so both paths read the same way and neither can drift into its own idea of what a
/// page means.
pub fn page_of_prompts(
    chain: &[Value],
    before_uuid: Option<&str>,
    limit: Option<usize>,
) -> PromptHistoryPage {
    let prompts = collect_prompts(chain);

    // A cursor that is not in the list means the chain was rebuilt under the client (an edit or
    // rewind can drop entries). Serving the newest page rather than an empty one keeps the history
    // reachable, the same way the transcript loader recovers from a missing cursor.
    let mut end = prompts.len();
    if let Some(cursor) = before_uuid.filter(|cursor| !cursor.is_empty()) {
        if let Some(index) = prompts
            .iter()
            .position(|entry| str_field(entry, "uuid") == Some(cursor))
        {
            end = index;
        }
    }

    // A page always holds at least one prompt. Node let a page size below 1 through and then read
    // `prompts[end].uuid` one past the list, which threw and was answered with `ACK {status:'error'}`;
    // indexing one past the end here is a panic, so the size is clamped instead and the caller gets
    // the newest prompt.
    let page_size = limit.unwrap_or(PROMPT_HISTORY_PAGE_SIZE).max(1);

    // Walk back from the newest end, taking entries until either budget is spent. The first entry
    // is taken unconditionally so an oversized prompt still gets a page rather than stalling
    // paging with an empty one.
    let mut start = end;
    let mut bytes = 0;
    while start > 0 && end - start < page_size {
        let size = serde_json::to_string(prompts[start - 1]).map_or(0, |json| js_len(&json));
        if start < end && bytes + size > PROMPT_HISTORY_PAGE_BYTES {
            break;
        }
        bytes += size;
        start -= 1;
    }

    // The cursor has to be the FIRST entry of the page, and a queued prompt is a queue-operation
    // record with no uuid to be. Extend the page back to an entry that has one, the way the
    // transcript loader snaps its own page boundary: any uuid-less entry left in front of the
    // cursor would be sent again with the next page, and the client can only dedupe by uuid.
    while start > 0 && uuid_of(prompts[start]).is_none() {
        start -= 1;
    }

    let entries: Vec<Value> = prompts[start..end]
        .iter()
        .map(|entry| (*entry).clone())
        .collect();
    let oldest_uuid = entries.iter().find_map(uuid_of).map(str::to_owned);
    PromptHistoryPage {
        entries,
        has_more: start > 0,
        oldest_uuid,
    }
}

/// [`page_of_prompts`] over the session's active chain, which comes from the same fingerprinted cache
/// the transcript pages use. An unreadable transcript is an empty history, not a failure.
pub async fn load_prompt_history(
    history: &SessionHistory,
    locations: &SessionLocations,
    working_dir: &str,
    session_id: &str,
    before_uuid: Option<&str>,
    limit: Option<usize>,
) -> PromptHistoryPage {
    let chain = history
        .load_active_chain(locations, working_dir, session_id)
        .await;
    page_of_prompts(&chain, before_uuid, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::continue_prompts::AUTO_CONTINUE_PROMPT;
    use serde_json::{json, Map};

    /// The text a prompt entry carries, in whichever shape it was written.
    fn entry_text(entry: &Value) -> String {
        match entry["message"]["content"].clone() {
            Value::String(text) => text,
            Value::Array(blocks) => blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .map(|b| b["text"].as_str().unwrap_or("").to_owned())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        }
    }

    /// A `user` entry the CLI would have written for a prompt the person typed.
    fn prompt(uuid: &str, text: &str) -> Value {
        prompt_with(uuid, text, json!({}))
    }

    fn prompt_with(uuid: &str, text: &str, extra: Value) -> Value {
        let mut entry = json!({
            "type": "user",
            "uuid": uuid,
            "permissionMode": "acceptEdits",
            "message": { "role": "user", "content": [{ "type": "text", "text": text }] },
        });
        let object: &mut Map<String, Value> = entry.as_object_mut().unwrap();
        for (key, value) in extra.as_object().unwrap() {
            if value.is_null() && key == "permissionMode" {
                object.remove(key); // `permissionMode: undefined`
            } else {
                object.insert(key.clone(), value.clone());
            }
        }
        entry
    }

    fn uuids(page: &PromptHistoryPage) -> Vec<&str> {
        page.entries
            .iter()
            .map(|e| e["uuid"].as_str().unwrap_or("-"))
            .collect()
    }

    fn numbered(count: usize) -> Vec<Value> {
        (0..count)
            .map(|i| prompt(&format!("u{i}"), &format!("prompt {i}")))
            .collect()
    }

    // --- isTypedPrompt -------------------------------------------------------------------------

    #[test]
    fn accepts_a_typed_prompt_as_string_content_or_text_blocks() {
        assert!(is_typed_prompt(&prompt("u1", "hello"), true));
        assert!(is_typed_prompt(
            &json!({ "type": "user", "uuid": "u2", "permissionMode": "default",
                      "message": { "role": "user", "content": "hello" } }),
            true
        ));
    }

    #[test]
    fn rejects_the_tool_results_that_make_up_most_user_entries() {
        // Measured: 1,281 of 1,345 user entries in one session were these.
        assert!(!is_typed_prompt(
            &json!({ "type": "user", "uuid": "u1", "message": { "role": "user",
                "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "ok" }] } }),
            true
        ));
    }

    #[test]
    fn rejects_entries_the_cli_flags_as_its_own() {
        for (key, value) in [
            ("isMeta", json!(true)),
            ("isCompactSummary", json!(true)),
            ("isSidechain", json!(true)),
            ("isSynthetic", json!(true)),
            ("sourceToolUseID", json!("t1")),
        ] {
            let entry = prompt_with("u1", "something", json!({ key: value }));
            assert!(!is_typed_prompt(&entry, true), "{key}");
        }
        // A flag that is present but false does not reject.
        assert!(is_typed_prompt(
            &prompt_with("u1", "x", json!({ "isMeta": false })),
            true
        ));
    }

    #[test]
    fn rejects_the_continuation_automatic_api_recovery_sent() {
        assert!(!is_typed_prompt(&prompt("u1", AUTO_CONTINUE_PROMPT), true));
        assert!(!is_typed_prompt(
            &prompt("u2", &format!("{AUTO_CONTINUE_PROMPT}\n")),
            true
        ));
        assert!(is_typed_prompt(&prompt("u3", "continue"), true));
    }

    #[test]
    fn rejects_cli_authored_text_that_carries_no_flag_at_all() {
        // These three carry nothing to distinguish them by field - content is the only signal.
        let no_flags = json!({ "permissionMode": null });
        for text in [
            "<command-name>/model</command-name>",
            "<local-command-stdout>Set model</local-command-stdout>",
            "[Request interrupted by user for tool use]",
        ] {
            assert!(
                !is_typed_prompt(&prompt_with("u", text, no_flags.clone()), false),
                "{text}"
            );
        }
    }

    #[test]
    fn rejects_the_prompts_the_cli_writes_into_the_conversation_itself() {
        // These DO carry permissionMode - the CLI stamps whatever it processes as a prompt,
        // including its own - so only their text sets them apart.
        for text in [
            "<task-notification>\n<task-id>by3nh39lb</task-id>\n</task-notification>",
            "<ide_opened_file>src/App.tsx</ide_opened_file>",
            "<system-reminder>be brief</system-reminder>",
            "  \n <system-reminder>indented</system-reminder>",
        ] {
            assert!(!is_typed_prompt(&prompt("u", text), true), "{text}");
        }
    }

    #[test]
    fn keeps_a_prompt_that_merely_opens_with_markup_the_user_typed() {
        // The list is by name rather than "any tag" so typing about markup still counts as typing.
        assert!(is_typed_prompt(
            &prompt("u1", "<div> is not closing, why?"),
            true
        ));
    }

    #[test]
    fn rejects_an_entry_with_no_text_once_non_text_blocks_are_ignored() {
        assert!(!is_typed_prompt(
            &json!({ "type": "user", "uuid": "u1", "permissionMode": "default",
                      "message": { "role": "user", "content": [{ "type": "image", "source": {} }] } }),
            true
        ));
        assert!(!is_typed_prompt(&prompt("u2", "   "), true));
    }

    #[test]
    fn requires_permission_mode_only_when_the_chain_stamps_it() {
        let unstamped = json!({
            "type": "user", "uuid": "u1",
            "message": { "role": "user", "content": [{ "type": "text", "text": "hello" }] },
        });
        // A chain that stamps the field: an entry without it was not a prompt.
        assert!(!is_typed_prompt(&unstamped, true));
        // A chain old enough not to stamp it must still yield its history rather than reporting an
        // empty one.
        assert!(is_typed_prompt(&unstamped, false));
    }

    #[test]
    fn only_user_entries_can_be_prompts() {
        assert!(!is_typed_prompt(
            &json!({ "type": "assistant", "uuid": "a", "permissionMode": "default",
                      "message": { "content": "hello" } }),
            true
        ));
    }

    // --- chainStampsPermissionMode ---------------------------------------------------------------

    #[test]
    fn a_chain_stamps_the_mode_when_any_user_entry_carries_the_field() {
        assert!(chain_stamps_permission_mode(&[prompt("u1", "a")]));
    }

    #[test]
    fn a_chain_that_never_carries_the_field_does_not_stamp() {
        assert!(!chain_stamps_permission_mode(&[
            json!({ "type": "user", "uuid": "u1", "message": { "role": "user", "content": "a" } }),
            json!({ "type": "assistant", "uuid": "a1", "message": { "role": "assistant", "content": [] } }),
        ]));
    }

    // --- loadPromptHistory -----------------------------------------------------------------------

    #[test]
    fn returns_the_newest_page_in_transcript_order_with_a_cursor() {
        let page = page_of_prompts(&numbered(25), None, None);
        assert_eq!(page.entries.len(), 20);
        assert_eq!(page.entries[0]["uuid"], "u5");
        assert_eq!(page.entries[19]["uuid"], "u24");
        assert!(page.has_more);
        assert_eq!(page.oldest_uuid.as_deref(), Some("u5"));
    }

    #[test]
    fn pages_further_back_from_a_cursor() {
        let page = page_of_prompts(&numbered(25), Some("u5"), None);
        assert_eq!(uuids(&page), vec!["u0", "u1", "u2", "u3", "u4"]);
        assert!(!page.has_more);
    }

    #[test]
    fn serves_the_newest_page_when_the_cursor_is_gone_from_the_chain() {
        // An edit or rewind can rebuild the chain under the client. Returning an empty page would
        // strand the history instead of letting paging self-heal.
        let page = page_of_prompts(&numbered(3), Some("gone"), None);
        assert_eq!(page.entries.len(), 3);
        assert!(!page.has_more);
    }

    #[test]
    fn honours_the_requested_limit() {
        let page = page_of_prompts(&numbered(25), None, Some(3));
        assert_eq!(uuids(&page), vec!["u22", "u23", "u24"]);
        assert!(page.has_more);
    }

    #[test]
    fn a_page_size_below_one_is_clamped_to_one_instead_of_indexing_past_the_end() {
        // `limit: 0` (or a negative one, which the handler turns into 0) used to leave `start` at the
        // end of the list and index `prompts[len]`.
        let page = page_of_prompts(&numbered(25), None, Some(0));
        assert_eq!(uuids(&page), vec!["u24"]);
        assert!(page.has_more);
        assert_eq!(page.oldest_uuid.as_deref(), Some("u24"));

        let page = page_of_prompts(&numbered(25), Some("u5"), Some(0));
        assert_eq!(uuids(&page), vec!["u4"]);
        assert!(page.has_more);

        let page = page_of_prompts(&numbered(1), None, Some(0));
        assert_eq!(uuids(&page), vec!["u0"]);
        assert!(!page.has_more);

        // Nothing to page: still an empty page, with or without a size.
        assert_eq!(page_of_prompts(&[], None, Some(0)).entries.len(), 0);
        assert_eq!(
            page_of_prompts(&numbered(25), Some("u0"), Some(0))
                .entries
                .len(),
            0
        );
    }

    #[test]
    fn skips_the_plumbing_between_prompts() {
        let chain = vec![
            prompt("u1", "first"),
            json!({ "type": "assistant", "uuid": "a1",
                     "message": { "role": "assistant", "content": [{ "type": "text", "text": "reply" }] } }),
            json!({ "type": "user", "uuid": "u2",
                     "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t", "content": "x" }] } }),
            prompt_with(
                "u3",
                "[Request interrupted by user]",
                json!({ "permissionMode": null }),
            ),
            prompt("u4", "second"),
        ];
        assert_eq!(
            uuids(&page_of_prompts(&chain, None, None)),
            vec!["u1", "u4"]
        );
    }

    #[test]
    fn stops_a_page_at_the_byte_budget_rather_than_the_count() {
        // One prompt with a pasted screenshot can be megabytes on its own; a count alone would let
        // a page carry all of them.
        let big = "x".repeat(PROMPT_HISTORY_PAGE_BYTES);
        let chain = vec![
            prompt("u1", "small"),
            prompt("u2", &big),
            prompt("u3", &big),
        ];
        let page = page_of_prompts(&chain, None, None);
        assert_eq!(uuids(&page), vec!["u3"]);
        assert!(page.has_more);
    }

    #[test]
    fn always_yields_the_oversized_prompt_itself_rather_than_an_empty_page() {
        let huge = "x".repeat(PROMPT_HISTORY_PAGE_BYTES * 3);
        let chain = vec![prompt("u1", "small"), prompt("u2", &huge)];
        let page = page_of_prompts(&chain, None, None);
        assert_eq!(uuids(&page), vec!["u2"]);
        assert!(page.has_more);
    }

    #[test]
    fn passes_entries_through_without_editing_them() {
        // The original-data principle: the backend must not rename, drop or rewrite any field on
        // the way to the webview.
        let entry = prompt_with(
            "u1",
            "hello",
            json!({
                "message": {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "hello" },
                        { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AAA" } },
                    ],
                },
                "timestamp": "2026-09-03T00:00:00.000Z",
                "cwd": "/w",
                "somethingNew": { "kept": [1, 2, 3] },
            }),
        );
        let page = page_of_prompts(std::slice::from_ref(&entry), None, None);
        assert_eq!(page.entries, vec![entry]);
    }

    #[test]
    fn includes_a_prompt_that_exists_only_as_queue_bookkeeping() {
        // Typed while a turn was running: the CLI writes no `user` entry for it at all, so a
        // filter that only reads `user` entries loses the message. The transcript already rebuilds
        // these; the history has to agree.
        let chain = vec![
            prompt("u1", "before"),
            json!({ "type": "queue-operation", "operation": "enqueue", "content": "typed mid-turn" }),
            json!({ "type": "queue-operation", "operation": "remove", "content": "typed mid-turn" }),
            prompt("u2", "after"),
        ];
        let page = page_of_prompts(&chain, None, None);
        let texts: Vec<String> = page
            .entries
            .iter()
            .map(|e| {
                e["content"]
                    .as_str()
                    .map_or_else(|| entry_text(e), str::to_owned)
            })
            .collect();
        assert_eq!(texts, vec!["before", "typed mid-turn", "after"]);
    }

    #[test]
    fn does_not_double_count_a_message_the_cli_also_wrote_a_user_entry_for() {
        // enqueue -> dequeue means it was accepted while idle and a real `user` entry exists;
        // taking the queue entry too would show it twice in a row.
        let chain = vec![
            json!({ "type": "queue-operation", "operation": "enqueue", "content": "sent while idle" }),
            json!({ "type": "queue-operation", "operation": "dequeue", "content": "sent while idle" }),
            prompt("u1", "sent while idle"),
        ];
        let page = page_of_prompts(&chain, None, None);
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0]["uuid"], "u1");
    }

    #[test]
    fn starts_a_page_at_an_entry_that_has_a_uuid_since_the_cursor_must_be_one() {
        // A queued prompt has no uuid to be the cursor. Left at the front of a page, it would be
        // sent again with the next page and the client, which dedupes by uuid, would show it twice.
        //
        // Sized so the queued prompt lands exactly on the page boundary: 31 prompts in all, a
        // 20-entry page starts at index 11, so the queued one is put there.
        let mut chain: Vec<Value> = (0..11)
            .map(|i| prompt(&format!("u{i}"), &format!("prompt {i}")))
            .collect();
        chain.push(
            json!({ "type": "queue-operation", "operation": "enqueue", "content": "queued" }),
        );
        chain
            .push(json!({ "type": "queue-operation", "operation": "remove", "content": "queued" }));
        chain.extend((11..30).map(|i| prompt(&format!("u{i}"), &format!("prompt {i}"))));

        let page = page_of_prompts(&chain, None, None);

        // Without the snap the page would begin on the queued entry, whose uuid is missing, and
        // the cursor would point past it.
        assert!(page.entries[0]["uuid"].is_string());
        assert_eq!(
            page.oldest_uuid.as_deref(),
            page.entries[0]["uuid"].as_str()
        );
        assert_eq!(page.entries[0]["uuid"], "u10");
    }

    #[test]
    fn returns_an_empty_page_for_a_session_with_no_prompts() {
        assert_eq!(
            page_of_prompts(&[], None, None),
            PromptHistoryPage {
                entries: Vec::new(),
                has_more: false,
                oldest_uuid: None,
            }
        );
    }
}
