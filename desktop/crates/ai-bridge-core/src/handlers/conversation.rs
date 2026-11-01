//! The conversation tools: `SEARCH_CONVERSATIONS`, `CANCEL_CONVERSATION_SEARCH`,
//! `GET_CONVERSATION_ANNOTATIONS` and `SAVE_CONVERSATION_ANNOTATION`.
//!
//! Ports `backend/src/core/handlers/conversationTools.ts` (one handler for the four in Node, one
//! function each here) and `conversationTools.test.ts`.
//!
//! The contract is Node's, exactly: success is `ACK { requestId, ...fields }`, and every failure -
//! a request that is missing what it needs, an expired cursor, a cancelled search, an unreadable
//! annotation file - is `ERROR { requestId, error }` with the message. None of these answers
//! `ACK { status: "error" }`.
//!
//! A search runs against the Claude config directory of the project it was asked about
//! (`AppSettings::claude_config_dir(Some(workingDir))`), so a project that overrides
//! `CLAUDE_CONFIG_DIR` searches its own transcripts.

use crate::annotations::AnnotationQuery;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::search::{SearchPage, SearchRequest};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// A page that carries both search sources in one cursor. Cursors that predate native search stay
/// plain strings, so an existing client and the Claude half keep their exact contract.
const COMBINED_CURSOR: &str = "combined1:";

#[derive(Serialize, Deserialize)]
struct CombinedCursor {
    claude: Option<String>,
    native: Option<String>,
    /// The native half has no more pages; it must not restart and repeat results.
    #[serde(default)]
    native_done: bool,
}

/// `SEARCH_CONVERSATIONS { searchId, query, workingDir, allProjects?, cursor?, limit? }`: one page
/// of a search. Answers with the page, or `ERROR` with why not.
pub(super) async fn search_conversations(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(search_id), Some(query), Some(working_dir)) = (
        request.payload_str("searchId"),
        request.payload_str("query"),
        request.payload_str("workingDir"),
    ) else {
        ctx.error(&request, "Search request is missing its query or directory");
        return Ok(());
    };

    // This window's earlier search is aborted at once, before anything is awaited.
    let search = &ctx.services.conversation_search;
    let active = search.begin(&ctx.connection, search_id);

    let supplied = request.payload_str("cursor").map(str::to_owned);
    let mut combined = supplied
        .as_deref()
        .and_then(|cursor| cursor.strip_prefix(COMBINED_CURSOR))
        .and_then(|json| serde_json::from_str::<CombinedCursor>(json).ok());
    let claude_cursor = match &combined {
        Some(combined) => combined.claude.clone(),
        None => supplied.clone(),
    };
    let native_done = combined
        .as_ref()
        .is_some_and(|combined| combined.native_done);
    let native_cursor = combined
        .as_mut()
        .and_then(|combined| combined.native.take());
    let all_projects = request.payload_bool("allProjects") == Some(true);
    let limit = request
        .payload_value("limit")
        .and_then(Value::as_f64)
        .unwrap_or(30.0)
        .clamp(1.0, 50.0) as usize;

    // The Claude transcripts keep their own resumable cursor and engine.
    let mut page = if combined.is_some() && claude_cursor.is_none() {
        SearchPage {
            results: Vec::new(),
            next_cursor: None,
            scanned_files: 0,
            total_files: 0,
            skipped_entries: 0,
            scope_truncated: false,
        }
    } else {
        let claude_config_dir = ctx
            .services
            .settings
            .claude_config_dir(Some(working_dir))
            .await;
        let mut page = SearchRequest::new(&ctx.connection, query, working_dir, claude_config_dir);
        page.all_projects = all_projects;
        page.cursor = claude_cursor;
        page.limit = Some(limit as f64);
        page.signal = Some(active.token());
        page.cancellation_id = Some(search_id.to_owned());
        match search.index().search(page).await {
            Ok(page) => page,
            Err(error) => {
                ctx.error(&request, error);
                return Ok(());
            }
        }
    };

    // Native journals are scanned by the same page, bounded and cancellable. A cursor that says the
    // native half is finished never restarts it, so results are not repeated.
    let remaining = limit.saturating_sub(page.results.len()).max(1);
    if !native_done {
        let native = crate::native::search::search(
            &ctx.services.native.store,
            query,
            working_dir,
            all_projects,
            native_cursor.as_deref(),
            remaining,
            Some(&active.token()),
        );
        let native = match native {
            Ok(native) => native,
            Err(error) => {
                ctx.error(&request, error);
                return Ok(());
            }
        };
        page.results.extend(native.results);
        page.scanned_files += native.scanned_files;
        let native_next = native.cursor;
        if native_next.is_some() || page.next_cursor.is_some() {
            let done = native_next.is_none();
            page.next_cursor = Some(format!(
                "{COMBINED_CURSOR}{}",
                serde_json::to_string(&CombinedCursor {
                    claude: page.next_cursor,
                    native: native_next,
                    native_done: done,
                })
                .unwrap()
            ));
        }
    } else if page.next_cursor.is_some() {
        // The native half is done; carry that fact while the Claude half continues.
        page.next_cursor = Some(format!(
            "{COMBINED_CURSOR}{}",
            serde_json::to_string(&CombinedCursor {
                claude: page.next_cursor,
                native: None,
                native_done: true,
            })
            .unwrap()
        ));
    }

    ctx.ack(&request, page.to_fields());
    Ok(())
}

/// `CANCEL_CONVERSATION_SEARCH { searchId }`: stop the page that search has running and close the
/// cursors it left open. Always answers `ACK {}`.
pub(super) async fn cancel_conversation_search(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services
        .conversation_search
        .cancel(&ctx.connection, request.payload_str("searchId"));
    ctx.ack(&request, Map::new());
    Ok(())
}

/// `GET_CONVERSATION_ANNOTATIONS { workingDir?, sessionId?, messageUuid?, offset?, limit? }`
pub(super) async fn get_conversation_annotations(ctx: Ctx, request: Envelope) -> HandlerResult {
    let text = |key: &str| request.payload_str(key).map(str::to_owned);
    let number = |key: &str| request.payload_value(key).and_then(Value::as_f64);
    let query = AnnotationQuery {
        working_dir: text("workingDir"),
        session_id: text("sessionId"),
        message_uuid: text("messageUuid"),
        offset: number("offset"),
        limit: number("limit"),
    };
    match ctx.services.annotations.list(&query).await {
        Ok(page) => ctx.ack(&request, page.to_fields()),
        Err(error) => ctx.error(&request, error),
    }
    Ok(())
}

/// `SAVE_CONVERSATION_ANNOTATION { workingDir, sessionId, messageUuid, bookmarked, note }`:
/// `ACK { annotation }` with what was stored, or `null` when the message has neither bookmark nor
/// note any more.
pub(super) async fn save_conversation_annotation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload.clone().unwrap_or_else(|| json!({}));
    match ctx.services.annotations.save(&payload).await {
        Ok(annotation) => {
            let mut fields = Map::new();
            fields.insert("annotation".into(), annotation.unwrap_or(Value::Null));
            ctx.ack(&request, fields);
        }
        Err(error) => ctx.error(&request, error),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::protocol::Envelope;
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};
    use std::path::PathBuf;

    /// Window `window` asks; the one answer comes back.
    async fn ask(rig: &TestRig, window: &str, kind: &str, id: &str, payload: Value) -> Envelope {
        let before = rig.sink.sent_to(window).len();
        rig.router()
            .handle(window, envelope(kind, Some(id), payload))
            .await;
        let mut sent = rig.sink.sent_to(window).split_off(before);
        assert_eq!(sent.len(), 1, "{kind}: {sent:?}");
        sent.remove(0)
    }

    fn payload(answer: &Envelope) -> Value {
        answer.payload.clone().expect("a payload")
    }

    /// The transcripts folder of `/work` under the rig's default Claude config directory.
    fn project_dir(rig: &TestRig) -> PathBuf {
        let dir = rig.paths.home().join(".claude/projects/-work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn message(uuid: &str, text: &str) -> String {
        format!(
            "{}\n",
            json!({ "type": "user", "uuid": uuid, "cwd": "/work", "message": { "content": text } })
        )
    }

    // --- conversationTools.test.ts -------------------------------------------------------------

    #[tokio::test]
    async fn cancels_a_retained_cursor_after_its_page_response_has_removed_the_active_request() {
        let rig = TestRig::new();
        std::fs::write(
            project_dir(&rig).join("large.jsonl"),
            "x".repeat(2 * 1024 * 1024),
        )
        .unwrap();
        let owner = "cancel-paused-handler";

        let page = ask(
            &rig,
            owner,
            "SEARCH_CONVERSATIONS",
            "initial",
            json!({ "searchId": "search-a", "query": "needle", "workingDir": "/work" }),
        )
        .await;
        assert_eq!(page.kind, "ACK");
        assert_eq!(page.request_id.as_deref(), Some("initial"));
        let cursor = payload(&page)["nextCursor"]
            .as_str()
            .expect("a cursor")
            .to_owned();

        let cancelled = ask(
            &rig,
            owner,
            "CANCEL_CONVERSATION_SEARCH",
            "cancel",
            json!({ "searchId": "search-a" }),
        )
        .await;
        assert_eq!(cancelled.kind, "ACK");
        assert_eq!(payload(&cancelled), json!({ "requestId": "cancel" }));

        let resumed = ask(
            &rig,
            owner,
            "SEARCH_CONVERSATIONS",
            "resume",
            json!({ "searchId": "search-b", "query": "needle", "workingDir": "/work", "cursor": cursor }),
        )
        .await;
        assert_eq!(resumed.kind, "ERROR");
        assert_eq!(
            payload(&resumed),
            json!({ "requestId": "resume", "error": "Search expired; start again" })
        );
    }

    // --- the contract of the four handlers -----------------------------------------------------

    #[tokio::test]
    async fn a_search_answers_with_the_page_in_the_node_key_order() {
        let rig = TestRig::new();
        std::fs::write(
            project_dir(&rig).join("session-a.jsonl"),
            message("m1", "find the needle here"),
        )
        .unwrap();
        let answer = ask(
            &rig,
            "main",
            "SEARCH_CONVERSATIONS",
            "r1",
            json!({ "searchId": "s", "query": "NEEDLE", "workingDir": "/work", "limit": 5 }),
        )
        .await;
        assert_eq!(answer.kind, "ACK");
        let body = payload(&answer);
        let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "requestId",
                "results",
                "nextCursor",
                "scannedFiles",
                "totalFiles",
                "skippedEntries",
                "scopeTruncated"
            ]
        );
        // Whatever the first page got to, following the cursors finds the one hit.
        let mut results = body["results"].as_array().unwrap().clone();
        let mut last = body;
        let mut pages = 0;
        while let Some(cursor) = last["nextCursor"].as_str().map(str::to_owned) {
            pages += 1;
            assert!(pages < 20, "the search does not end");
            let next = ask(
                &rig,
                "main",
                "SEARCH_CONVERSATIONS",
                &format!("r{pages}"),
                json!({ "searchId": "s", "query": "NEEDLE", "workingDir": "/work", "cursor": cursor }),
            )
            .await;
            last = payload(&next);
            results.extend(last["results"].as_array().unwrap().clone());
        }
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["messageUuid"], "m1");
        assert_eq!(results[0]["snippet"], "find the needle here");
        assert_eq!(last["nextCursor"], Value::Null);
        assert_eq!(last["scannedFiles"], 1);
    }

    #[tokio::test]
    async fn a_search_missing_its_query_or_directory_is_an_error_not_an_error_ack() {
        let rig = TestRig::new();
        for payload_value in [
            json!({ "searchId": "s", "workingDir": "/work" }),
            json!({ "searchId": "s", "query": "needle" }),
            json!({ "query": "needle", "workingDir": "/work" }),
            json!({ "searchId": "s", "query": 4, "workingDir": "/work" }),
        ] {
            let answer = ask(&rig, "main", "SEARCH_CONVERSATIONS", "r", payload_value).await;
            assert_eq!(answer.kind, "ERROR");
            assert_eq!(
                payload(&answer),
                json!({ "requestId": "r", "error": "Search request is missing its query or directory" })
            );
        }
    }

    #[tokio::test]
    async fn a_query_that_is_too_short_is_an_error() {
        let rig = TestRig::new();
        let answer = ask(
            &rig,
            "main",
            "SEARCH_CONVERSATIONS",
            "r",
            json!({ "searchId": "s", "query": "n", "workingDir": "/work" }),
        )
        .await;
        assert_eq!(answer.kind, "ERROR");
        assert_eq!(payload(&answer)["error"], "Search needs 2–300 characters");
    }

    #[tokio::test]
    async fn another_window_cannot_continue_a_cursor_it_did_not_open() {
        let rig = TestRig::new();
        std::fs::write(
            project_dir(&rig).join("large.jsonl"),
            "x".repeat(2 * 1024 * 1024),
        )
        .unwrap();
        let first = ask(
            &rig,
            "window-a",
            "SEARCH_CONVERSATIONS",
            "a",
            json!({ "searchId": "s", "query": "needle", "workingDir": "/work" }),
        )
        .await;
        let cursor = payload(&first)["nextCursor"].as_str().unwrap().to_owned();
        let stolen = ask(
            &rig,
            "window-b",
            "SEARCH_CONVERSATIONS",
            "b",
            json!({ "searchId": "s", "query": "needle", "workingDir": "/work", "cursor": cursor }),
        )
        .await;
        assert_eq!(stolen.kind, "ERROR");
        assert_eq!(payload(&stolen)["error"], "Search expired; start again");
    }

    #[tokio::test]
    async fn cancel_without_a_search_id_still_acks() {
        let rig = TestRig::new();
        let answer = ask(&rig, "main", "CANCEL_CONVERSATION_SEARCH", "c", json!({})).await;
        assert_eq!(answer.kind, "ACK");
        assert_eq!(payload(&answer), json!({ "requestId": "c" }));
    }

    #[tokio::test]
    async fn closing_a_window_closes_the_searches_it_left_open() {
        let rig = TestRig::new();
        std::fs::write(
            project_dir(&rig).join("large.jsonl"),
            "x".repeat(2 * 1024 * 1024),
        )
        .unwrap();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SEARCH_CONVERSATIONS",
                    Some("a"),
                    json!({ "searchId": "s", "query": "needle", "workingDir": "/work" }),
                ),
            )
            .await;
        assert_eq!(rig.services.conversation_search.index().open_cursors(), 1);
        router.disconnect("main");
        assert_eq!(rig.services.conversation_search.index().open_cursors(), 0);
    }

    #[tokio::test]
    async fn annotations_round_trip_through_the_handlers_and_the_node_file() {
        let rig = TestRig::new();
        let target =
            json!({ "workingDir": "/work", "sessionId": "session-a", "messageUuid": "message-a" });
        let with = |extra: Value| {
            let mut merged = target.as_object().unwrap().clone();
            merged.extend(extra.as_object().unwrap().clone());
            Value::Object(merged)
        };

        let saved = ask(
            &rig,
            "main",
            "SAVE_CONVERSATION_ANNOTATION",
            "save",
            with(json!({ "bookmarked": true, "note": "  keep this  " })),
        )
        .await;
        assert_eq!(saved.kind, "ACK");
        let body = payload(&saved);
        assert_eq!(body["requestId"], "save");
        assert_eq!(body["annotation"]["note"], "keep this");
        assert_eq!(body["annotation"]["bookmarked"], true);

        // On disk: the object keyed by the JSON array, as the plugin wrote it.
        let file = rig.paths.data_dir().join("conversation-annotations.json");
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            stored[r#"["/work","session-a","message-a"]"#]["note"],
            "keep this"
        );

        let listed = ask(
            &rig,
            "main",
            "GET_CONVERSATION_ANNOTATIONS",
            "list",
            json!({ "workingDir": "/work", "limit": 1 }),
        )
        .await;
        assert_eq!(listed.kind, "ACK");
        let page = payload(&listed);
        assert_eq!(page["annotations"].as_array().unwrap().len(), 1);
        assert_eq!(page["nextOffset"], Value::Null);

        let removed = ask(
            &rig,
            "main",
            "SAVE_CONVERSATION_ANNOTATION",
            "remove",
            with(json!({ "bookmarked": false, "note": "" })),
        )
        .await;
        assert_eq!(
            payload(&removed),
            json!({ "requestId": "remove", "annotation": null })
        );
        let empty = ask(
            &rig,
            "main",
            "GET_CONVERSATION_ANNOTATIONS",
            "again",
            json!({}),
        )
        .await;
        assert_eq!(payload(&empty)["annotations"], json!([]));
    }

    #[tokio::test]
    async fn a_bad_annotation_is_an_error_and_a_damaged_file_is_never_overwritten() {
        let rig = TestRig::new();
        let invalid = ask(
            &rig,
            "main",
            "SAVE_CONVERSATION_ANNOTATION",
            "bad",
            json!({ "workingDir": "/work", "sessionId": "../x", "messageUuid": "m", "bookmarked": true, "note": "" }),
        )
        .await;
        assert_eq!(invalid.kind, "ERROR");
        assert_eq!(
            payload(&invalid),
            json!({ "requestId": "bad", "error": "Invalid conversation target" })
        );
        let none = ask(
            &rig,
            "main",
            "SAVE_CONVERSATION_ANNOTATION",
            "none",
            json!(null),
        )
        .await;
        assert_eq!(payload(&none)["error"], "Invalid conversation target");

        let file = rig.paths.data_dir().join("conversation-annotations.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{damaged").unwrap();
        let refused = ask(
            &rig,
            "main",
            "SAVE_CONVERSATION_ANNOTATION",
            "refuse",
            json!({ "workingDir": "/work", "sessionId": "s", "messageUuid": "m", "bookmarked": true, "note": "x" }),
        )
        .await;
        assert_eq!(refused.kind, "ERROR");
        assert!(payload(&refused)["error"]
            .as_str()
            .unwrap()
            .contains("refusing to overwrite"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{damaged");
        let unreadable = ask(
            &rig,
            "main",
            "GET_CONVERSATION_ANNOTATIONS",
            "read",
            json!({}),
        )
        .await;
        assert_eq!(unreadable.kind, "ERROR");
        assert_eq!(
            payload(&unreadable)["error"],
            "Could not read saved bookmarks and notes"
        );
    }
}
