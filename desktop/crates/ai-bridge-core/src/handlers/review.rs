//! The review handlers: `openDiff.ts`, `getDiffPreview.ts`, `resolveDiff.ts` and
//! `refreshDiffPreview.ts` - `OPEN_DIFF`, `GET_DIFF_PREVIEW`, `RESOLVE_DIFF` and
//! `REFRESH_DIFF_PREVIEW`.
//!
//! The ACK/ERROR split is Node's, exactly: all four answer with an `ACK` (`ERROR` is never sent),
//! and the two that can fail say so as `ACK { requestId, status: "error", error }`, which the webview
//! tells apart from the others.
//!
//! The review sheet reads these with the webview's `ToolsApi`: the shapes below are what it consumes.

use super::fields;
use crate::protocol::Envelope;
use crate::review::{parse_resolve_diff_params, ResolveDiffOutcome, ReviewTarget};
use crate::router::{Ctx, HandlerResult};
use serde_json::{Map, Value};

/// `OPEN_DIFF`: open a review, on whichever surface that review belongs on.
///
/// Two callers, one message. Either the sender supplies the contents, or it names a pending
/// permission request by `toolUseId` and the contents are read from the preview held backend-side.
/// The second is the file name in the approval prompt, and the unprompted open of a fresh request.
/// Sending only the id keeps the file contents off the wire, so what is shown is the text we diffed.
///
/// The surface is decided here and not by the sender (#359). In the desktop app there is one: the
/// sheet the webview draws over its own window, which no host call can open - so the answer is
/// `target: "built-in-overlay"` ([`ReviewTarget::DESKTOP`]) and the sender mounts it. A request that
/// has been answered has no preview left; that is not an error - the click just lost a race with
/// the decision - and it is answered with no `target`, which tells the sender there is nothing to
/// show.
pub(super) async fn open_diff(ctx: Ctx, request: Envelope) -> HandlerResult {
    let tool_use_id = request.payload_non_empty_str("toolUseId");

    // The sender supplied no contents of its own (`filePath === undefined`): look for the pending
    // request. Left alone rather than consumed: the question is still open, and the eventual answer
    // needs this entry to know what to write.
    if request.payload_value("filePath").is_none() {
        if let Some(tool_use_id) = tool_use_id {
            if ctx
                .services
                .chat
                .reviews()
                .peek_preview(tool_use_id)
                .is_none()
            {
                ctx.ack(&request, fields([("status", "ok".into())]));
                return Ok(());
            }
        }
    }

    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("target", ReviewTarget::DESKTOP.as_str().into()),
        ]),
    );
    Ok(())
}

/// `GET_DIFF_PREVIEW`: hand the webview the stored change for a pending permission request, so it
/// can draw the review diff itself.
///
/// Peeked rather than consumed, exactly as `OPEN_DIFF` does: the question is still open, and the
/// eventual answer needs the entry to know what to write. Sent whole rather than picked apart: the
/// stored preview is the shape the backend already reasons about, and trimming it to "what the UI
/// needs today" is the edit the original-data rule exists to prevent.
///
/// A missing preview is not an error: the request may have been answered already, or it was never
/// a file edit worth diffing. The caller draws nothing and the prompt stays as it was.
pub(super) async fn get_diff_preview(ctx: Ctx, request: Envelope) -> HandlerResult {
    let preview = request
        .payload_non_empty_str("toolUseId")
        .and_then(|tool_use_id| ctx.services.chat.reviews().peek_preview(tool_use_id));
    ctx.ack(
        &request,
        fields([(
            "preview",
            preview.map_or(Value::Null, |preview| preview.to_json()),
        )]),
    );
    Ok(())
}

/// `RESOLVE_DIFF`: answer a pending file-edit permission request from the review, with the hunks
/// the reviewer kept.
///
/// Deliberately the same resolver the chat's own prompt shares its gate with: a review is a review
/// wherever it is drawn, and giving each surface its own decision path would let them disagree
/// about what "kept nothing" or "edited back to the original" means.
pub(super) async fn resolve_diff(ctx: Ctx, request: Envelope) -> HandlerResult {
    let empty = Map::new();
    let payload = request.payload_object().unwrap_or(&empty);
    let Some(params) = parse_resolve_diff_params(payload) else {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "malformed RESOLVE_DIFF payload".into()),
            ]),
        );
        return Ok(());
    };

    // Awaited: the resolver reads the file before answering (#359), and an ACK sent ahead of that
    // would tell the surface the review was settled while the gate may still be holding it open.
    let chat = &ctx.services.chat;
    let outcome = chat.reviews().resolve_diff_review(&**chat, &params).await;
    if outcome == ResolveDiffOutcome::Undelivered {
        // The CLI is gone, so the answer reached nobody. The review stays open on the surface;
        // saying "ok" here would tell it the decision had been taken.
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                (
                    "error",
                    "The Claude session is no longer running; the review was kept open.".into(),
                ),
            ]),
        );
        return Ok(());
    }
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("outcome", outcome.as_str().into()),
        ]),
    );
    Ok(())
}

/// `REFRESH_DIFF_PREVIEW`: rebuild a pending review against the current file and hand back the
/// result (#359).
///
/// Reached from the review when the base has moved - either because a save was reported while the
/// review was open, or because the approval gate refused to answer with a stale base.
///
/// Answers with the whole refreshed preview, the same shape `GET_DIFF_PREVIEW` returns, so the
/// surface redraws through the path it already has instead of learning a second one.
pub(super) async fn refresh_diff_preview(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(tool_use_id) = request.payload_non_empty_str("toolUseId") else {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                ("error", "REFRESH_DIFF_PREVIEW requires toolUseId".into()),
            ]),
        );
        return Ok(());
    };

    let outcome = ctx
        .services
        .chat
        .reviews()
        .refresh_review(tool_use_id)
        .await;
    // Sizes, not contents: enough to tell "the surface got a new base" from "the surface got the
    // same one back" when a refresh appears to do nothing, without putting file contents in a log.
    match outcome.preview() {
        Some(preview) => tracing::info!(
            "Refreshed review {tool_use_id}: {} old={}B new={}B hunks={}",
            outcome.status(),
            preview.old_content.len(),
            preview.new_content.len(),
            preview.hunks.len()
        ),
        None => tracing::info!("Refreshed review {tool_use_id}: {}", outcome.status()),
    }

    // Sent whole, as GET_DIFF_PREVIEW does: the stored preview is the shape the backend reasons
    // about, and trimming it here is the edit the project's original-data rule exists to prevent.
    let mut answer = fields([
        ("status", "ok".into()),
        ("outcome", outcome.status().into()),
    ]);
    if let Some(reason) = outcome.reason() {
        answer.insert("reason".into(), reason.into());
    }
    answer.insert(
        "preview".into(),
        outcome
            .preview()
            .map_or(Value::Null, |preview| preview.to_json()),
    );
    ctx.ack(&request, answer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::review::StoredPreview;
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};

    fn preview() -> StoredPreview {
        StoredPreview {
            file_path: "/tmp/cart.js".into(),
            old_content: "before\n".into(),
            new_content: "after\n".into(),
            hunks: vec![],
            input: json!({ "file_path": "/tmp/cart.js", "content": "after\n" })
                .as_object()
                .cloned()
                .unwrap(),
            tool_name: "Write".into(),
            session_id: Some("sess-1".into()),
            control_request_id: Some("ctrl-1".into()),
        }
    }

    /// What the window got in answer to request `id`.
    fn answer(rig: &TestRig, id: &str) -> Value {
        let sent = rig.sink.sent_to("main");
        let envelope = sent
            .iter()
            .rev()
            .find(|e| e.request_id.as_deref() == Some(id))
            .expect("the request was answered");
        assert_eq!(envelope.kind, "ACK", "{envelope:?}");
        envelope.payload.clone().unwrap()
    }

    async fn ask(rig: &TestRig, kind: &str, id: &str, payload: Value) -> Value {
        rig.router()
            .handle("main", envelope(kind, Some(id), payload))
            .await;
        answer(rig, id)
    }

    fn remember(rig: &TestRig, tool_use_id: &str) {
        rig.services
            .chat
            .reviews()
            .store()
            .remember(tool_use_id, preview());
    }

    // Reopening the review diff from the approval prompt.
    mod opening {
        use super::*;

        #[tokio::test]
        async fn names_the_sheet_as_the_surface_for_a_pending_request() {
            let rig = TestRig::new();
            remember(&rig, "toolu_1");

            let answered = ask(&rig, "OPEN_DIFF", "r1", json!({ "toolUseId": "toolu_1" })).await;

            // The webview opens the sheet on any named target in the desktop app; the one named
            // is the surface drawn over the window, never a window of its own.
            assert_eq!(
                answered,
                json!({ "requestId": "r1", "status": "ok", "target": "built-in-overlay" })
            );
        }

        #[tokio::test]
        async fn opens_no_window_of_the_host() {
            let rig = TestRig::new();
            remember(&rig, "toolu_1");
            ask(&rig, "OPEN_DIFF", "r1", json!({ "toolUseId": "toolu_1" })).await;
            assert!(rig.host.calls().is_empty());
        }

        #[tokio::test]
        async fn leaves_the_preview_in_place_so_the_answer_can_still_use_it() {
            // The question is still open after a reopen - consuming the preview here would strand
            // the eventual approval with nothing to write.
            let rig = TestRig::new();
            remember(&rig, "toolu_1");
            ask(&rig, "OPEN_DIFF", "r1", json!({ "toolUseId": "toolu_1" })).await;
            assert!(rig
                .services
                .chat
                .reviews()
                .take_preview("toolu_1")
                .is_some());
        }

        #[tokio::test]
        async fn acknowledges_an_id_it_has_no_preview_for_rather_than_failing() {
            // The request was already answered, so its preview is gone. Nothing to show, and
            // nothing worth reporting as an error: no `target` tells the sender not to mount
            // anything.
            let rig = TestRig::new();
            let answered = ask(&rig, "OPEN_DIFF", "r1", json!({ "toolUseId": "gone" })).await;
            assert_eq!(answered, json!({ "requestId": "r1", "status": "ok" }));
        }

        #[tokio::test]
        async fn still_opens_contents_passed_in_directly() {
            // The original caller hands over the file contents itself; that path keeps working
            // alongside the id-only one.
            let rig = TestRig::new();
            let answered = ask(
                &rig,
                "OPEN_DIFF",
                "r1",
                json!({ "filePath": "/tmp/a.ts", "oldContent": "x", "newContent": "y" }),
            )
            .await;
            assert_eq!(answered["target"], "built-in-overlay");
        }
    }

    // Handing the webview the change behind a pending permission request, so it can draw the
    // review diff itself.
    mod fetching {
        use super::*;

        #[tokio::test]
        async fn answers_with_the_stored_change_for_a_pending_request() {
            let rig = TestRig::new();
            remember(&rig, "toolu_1");

            let answered = ask(
                &rig,
                "GET_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "toolu_1" }),
            )
            .await;

            assert_eq!(answered["requestId"], "r1");
            assert_eq!(answered["preview"], preview().to_json());
        }

        #[tokio::test]
        async fn sends_the_preview_whole_rather_than_a_trimmed_copy() {
            // The original-data rule: the webview gets the structure the backend holds, not "the
            // fields today's UI happens to use". A future reviewer reading the wire should see
            // what Claude proposed, unedited.
            let rig = TestRig::new();
            remember(&rig, "toolu_whole");
            let answered = ask(
                &rig,
                "GET_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "toolu_whole" }),
            )
            .await;
            let sent = answered["preview"].as_object().unwrap();
            for key in preview().to_json().as_object().unwrap().keys() {
                assert!(sent.contains_key(key), "missing {key}");
            }
            assert_eq!(
                answered.to_string(),
                r#"{"requestId":"r1","preview":{"filePath":"/tmp/cart.js","oldContent":"before\n","newContent":"after\n","hunks":[],"input":{"file_path":"/tmp/cart.js","content":"after\n"},"toolName":"Write","sessionId":"sess-1","controlRequestId":"ctrl-1"}}"#
            );
        }

        #[tokio::test]
        async fn leaves_the_preview_in_place_for_the_answer_that_follows() {
            // Peeked, not consumed: the question is still open, and resolving it needs this entry
            // to know what to write.
            let rig = TestRig::new();
            remember(&rig, "toolu_2");
            ask(
                &rig,
                "GET_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "toolu_2" }),
            )
            .await;
            assert!(rig
                .services
                .chat
                .reviews()
                .peek_preview("toolu_2")
                .is_some());
        }

        #[tokio::test]
        async fn answers_null_for_a_request_that_was_already_settled() {
            // Not an error: the fetch just lost a race with the decision, and the caller draws
            // nothing.
            let rig = TestRig::new();
            let answered = ask(
                &rig,
                "GET_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "gone" }),
            )
            .await;
            assert_eq!(answered, json!({ "requestId": "r1", "preview": null }));
        }

        #[tokio::test]
        async fn answers_null_when_no_tool_use_id_was_named() {
            let rig = TestRig::new();
            let answered = ask(&rig, "GET_DIFF_PREVIEW", "r1", json!({})).await;
            assert_eq!(answered["preview"], Value::Null);
        }
    }

    mod resolving {
        use super::*;

        #[tokio::test]
        async fn refuses_a_payload_missing_an_id_it_must_quote_back() {
            // Answering the wrong request would settle a question the user never saw.
            let rig = TestRig::new();
            remember(&rig, "toolu_1");

            let answered = ask(
                &rig,
                "RESOLVE_DIFF",
                "r1",
                json!({ "toolUseId": "toolu_1", "sessionId": "sess-1", "acceptedRanges": [] }),
            )
            .await;

            assert_eq!(
                answered,
                json!({ "requestId": "r1", "status": "error",
                    "error": "malformed RESOLVE_DIFF payload" })
            );
            // Nothing was answered or consumed.
            assert!(rig
                .services
                .chat
                .reviews()
                .peek_preview("toolu_1")
                .is_some());
        }

        #[tokio::test]
        async fn acks_an_error_and_keeps_the_review_when_the_cli_is_gone() {
            // No CLI is running for this session: the answer reaches nobody. Saying "ok" would
            // tell the surface the decision had been taken.
            let rig = TestRig::new();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.txt");
            std::fs::write(&path, "debug: false\n").unwrap();
            let mut stored = preview();
            stored.file_path = path.to_string_lossy().into_owned();
            stored.old_content = "debug: false\n".into();
            stored.new_content = "debug: true\n".into();
            rig.services
                .chat
                .reviews()
                .store()
                .remember("toolu_gone", stored);

            let answered = ask(
                &rig,
                "RESOLVE_DIFF",
                "r1",
                json!({ "toolUseId": "toolu_gone", "controlRequestId": "ctrl-1",
                    "sessionId": "sess-1",
                    "acceptedRanges": [{ "oldStart": 0, "oldEnd": 1, "newStart": 0, "newEnd": 1 }] }),
            )
            .await;

            assert_eq!(
                answered,
                json!({ "requestId": "r1", "status": "error",
                    "error": "The Claude session is no longer running; the review was kept open." })
            );
            // Still answerable, and nothing was announced as settled.
            assert!(rig
                .services
                .chat
                .reviews()
                .peek_preview("toolu_gone")
                .is_some());
            assert!(rig.sink.broadcasts().is_empty());
        }
    }

    mod refreshing {
        use super::*;

        #[tokio::test]
        async fn needs_a_tool_use_id() {
            let rig = TestRig::new();
            let answered = ask(&rig, "REFRESH_DIFF_PREVIEW", "r1", json!({})).await;
            assert_eq!(
                answered,
                json!({ "requestId": "r1", "status": "error",
                    "error": "REFRESH_DIFF_PREVIEW requires toolUseId" })
            );
        }

        #[tokio::test]
        async fn says_unknown_for_a_review_that_was_already_answered() {
            let rig = TestRig::new();
            let answered = ask(
                &rig,
                "REFRESH_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "gone" }),
            )
            .await;
            assert_eq!(
                answered,
                json!({ "requestId": "r1", "status": "ok", "outcome": "unknown", "preview": null })
            );
        }

        #[tokio::test]
        async fn hands_back_the_whole_refreshed_preview() {
            let rig = TestRig::new();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("w.txt").to_string_lossy().into_owned();
            std::fs::write(&path, "line 1\nline 2 WIP\n").unwrap();
            let mut stored = preview();
            stored.file_path = path.clone();
            stored.old_content = "line 1\nline 2\n".into();
            stored.new_content = "REPLACED\n".into();
            stored.input = json!({ "file_path": path, "content": "REPLACED\n" })
                .as_object()
                .cloned()
                .unwrap();
            rig.services
                .chat
                .reviews()
                .store()
                .remember("toolu_1", stored);

            let answered = ask(
                &rig,
                "REFRESH_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "toolu_1" }),
            )
            .await;

            assert_eq!(answered["status"], "ok");
            assert_eq!(answered["outcome"], "refreshed");
            assert!(answered.get("reason").is_none());
            let refreshed = &answered["preview"];
            assert_eq!(refreshed["oldContent"], "line 1\nline 2 WIP\n");
            assert_eq!(refreshed["newContent"], "REPLACED\n");
            assert_eq!(refreshed["toolName"], "Write");
            assert_eq!(refreshed["sessionId"], "sess-1");
            assert_eq!(refreshed["hunks"].as_array().unwrap().len(), 1);
        }

        #[tokio::test]
        async fn says_why_a_proposal_cannot_be_rebuilt() {
            let rig = TestRig::new();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("e.txt").to_string_lossy().into_owned();
            std::fs::write(&path, "something else entirely\n").unwrap();
            let mut stored = preview();
            stored.file_path = path.clone();
            stored.old_content = "line 5\n".into();
            stored.new_content = "line 5 CHANGED\n".into();
            stored.tool_name = "Edit".into();
            stored.input = json!({ "file_path": path, "old_string": "line 5", "new_string": "line 5 CHANGED" })
                .as_object()
                .cloned()
                .unwrap();
            rig.services
                .chat
                .reviews()
                .store()
                .remember("toolu_1", stored);

            let answered = ask(
                &rig,
                "REFRESH_DIFF_PREVIEW",
                "r1",
                json!({ "toolUseId": "toolu_1" }),
            )
            .await;

            assert_eq!(
                answered,
                json!({ "requestId": "r1", "status": "ok", "outcome": "unrebuildable",
                    "reason": "no-longer-applies", "preview": null })
            );
        }
    }
}
