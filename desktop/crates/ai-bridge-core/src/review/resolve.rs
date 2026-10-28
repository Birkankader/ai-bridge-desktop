//! Answer a pending file-edit permission request from a review, with the hunks the user kept (#109).
//!
//! Ports `backend/src/core/features/resolveDiff.ts` and its tests (`resolveDiff.test.ts`, and the
//! `resolveDiffReview` half of `reviewBaseGate.test.ts`).
//!
//! Shared by every review surface - the in-app sheet and the review window alike - because a review
//! is a review wherever it is drawn, and a second decision path would let the two disagree about what
//! an answer means.
//!
//! The selection is made in the diff, which is where the change is legible. An untouched review sends
//! back only hunk ranges, and the backend rebuilds from the change it still holds, so what gets
//! written is the text that was reviewed.
//!
//! A reviewer who edits the proposed side sends that text instead (#305). Once they have typed over
//! the proposal, no set of ranges into the original proposal can describe what is now on screen - so
//! the screen wins.

use super::declined_hunks::declined_anything;
use super::edited_proposal_notice::{build_edited_proposal_notice, EditedProposalChange};
use super::hunks::AcceptedRange;
use super::link::ReviewLink;
use super::partial_approval::{build_partial_approval, narrow_to_difference};
use super::permission_rules::build_session_permission_update;
use super::preview::StoredPreview;
use super::Reviews;
use crate::chat::tool_decision::build_user_declined_content;
use crate::protocol::MessageType;
use serde_json::{json, Map, Value};

/// What `RESOLVE_DIFF` carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveDiffParams {
    pub tool_use_id: String,
    pub control_request_id: String,
    pub session_id: String,
    /// Regions of the proposal the user kept, as the review surface split them. Empty means they
    /// rejected the whole change.
    pub accepted_ranges: Vec<AcceptedRange>,
    /// The proposed side as the reviewer left it, when they edited it (#305).
    ///
    /// Absent means they did not type anything, and the ranges describe the answer on their own.
    /// Present, it IS the answer - it already contains the result of every checkbox they unticked
    /// before typing.
    pub edited_content: Option<String>,
    /// The reviewer pressed "Allow all edits" rather than plain Apply (#393).
    ///
    /// Answers this request exactly as Apply does, and installs the session rule alongside it so
    /// the edits that follow are not asked about at all. Only meaningful on an approval: a refusal
    /// grants nothing.
    pub allow_all_edits_this_session: bool,
}

/// Parse an answer payload, or `None` when it is not usable. Trusts nothing about the wire.
pub fn parse_resolve_diff_params(params: &Map<String, Value>) -> Option<ResolveDiffParams> {
    let id = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    let tool_use_id = id("toolUseId")?;
    let control_request_id = id("controlRequestId")?;
    let session_id = id("sessionId")?;

    // Anything that is not a usable range is dropped: a missing or malformed selection reads as
    // "kept nothing", never as "kept everything" - defaulting the other way would write a change
    // the user never confirmed.
    let accepted_ranges = params
        .get("acceptedRanges")
        .and_then(Value::as_array)
        .map(|ranges| ranges.iter().filter_map(AcceptedRange::from_json).collect())
        .unwrap_or_default();

    // An empty edit is text, not absent: emptying the proposed side is a real answer.
    let edited_content = params
        .get("editedContent")
        .and_then(Value::as_str)
        .map(str::to_owned);

    // Strictly `true`: this grants standing permission, so anything other than the flag being sent
    // on purpose has to read as "not asked for".
    let allow_all_edits_this_session =
        params.get("allowAllEditsThisSession") == Some(&Value::Bool(true));

    Some(ResolveDiffParams {
        tool_use_id,
        control_request_id,
        session_id,
        accepted_ranges,
        edited_content,
        allow_all_edits_this_session,
    })
}

/// How a review ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveDiffOutcome {
    /// The answer reached the CLI and the review is settled.
    Answered,
    /// The base-moved gate kept the review open for the user to refresh and answer again; nothing
    /// was sent.
    Held,
    /// The CLI is gone, so the answer reached nobody. The review is kept open and nothing was
    /// announced as settled.
    Undelivered,
}

impl ResolveDiffOutcome {
    /// The `outcome` of the `RESOLVE_DIFF` acknowledgement.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Held => "held",
            Self::Undelivered => "undelivered",
        }
    }
}

impl Reviews {
    /// Turn the reviewer's answer into the CLI's `control_response`.
    ///
    /// Keeping every hunk sends the request through untouched, so an Edit stays the Edit Claude
    /// wrote. Keeping some rewrites the tool input to exactly that subset. Keeping none is a denial
    /// - writing the file back unchanged would report success for an edit that never happened.
    pub async fn resolve_diff_review(
        &self,
        link: &dyn ReviewLink,
        params: &ResolveDiffParams,
    ) -> ResolveDiffOutcome {
        // Peeked, not taken, until the answer has really gone out.
        //
        // The gate below can refuse to answer and hand the review back to the user, and a review
        // whose entry had already been consumed could never be answered again - the approval
        // buttons would be live with nothing behind them. The same holds when the CLI is gone: the
        // answer reaches nobody, so the entry and the window stay for as long as the user has them
        // open.
        let preview = self.store.peek(&params.tool_use_id);

        // Nothing stored means we never previewed this request (or it was already answered). Let
        // it through as an ordinary approval rather than inventing a decision the user did not
        // make.
        let Some(preview) = preview else {
            // Logged because everything downstream - the picking, the edit, the notice to Claude -
            // depends on this being present, and its absence is silent otherwise: the write goes
            // through as proposed and nothing says why.
            tracing::warn!(
                tool_use_id = %params.tool_use_id,
                "diff resolved with no stored preview, letting the original call through"
            );
            let allow = json!({ "behavior": "allow", "updatedInput": {} });
            if !self.respond(link, params, allow).await {
                return ResolveDiffOutcome::Undelivered;
            }
            self.notify_resolved(params);
            return ResolveDiffOutcome::Answered;
        };

        // An edited proposal answers on its own: the reviewer's text already reflects whatever
        // they unticked before typing, so "kept no ranges" is not a denial here the way it is for
        // an untouched diff.
        let edited = params.edited_content.as_deref();
        let kept_nothing = match edited {
            Some(edited) => edited == preview.old_content,
            None => params.accepted_ranges.is_empty(),
        };

        if kept_nothing {
            let deny = json!({ "behavior": "deny", "message": build_user_declined_content(None) });
            if !self.respond(link, params, deny).await {
                return ResolveDiffOutcome::Undelivered;
            }
            tracing::info!(tool_use_id = %params.tool_use_id, "diff resolved: kept nothing (denied)");
            self.notify_resolved(params);
            return ResolveDiffOutcome::Answered;
        }

        // The gate (#359).
        //
        // Everything below builds what gets written from `preview.old_content` - the file as it was
        // when the request arrived. If disk has moved since, that content is a claim about a file
        // that no longer exists, and writing from it silently discards whatever arrived in the
        // meantime. That is the data loss: a 1090-line file came back as the one line that had been
        // proposed.
        //
        // Checked here rather than trusting the save notifications, because those are an early
        // warning that can miss - a host with no watcher, a save it does not report, a write by
        // another process. This is the last point before the answer goes out, so it is the only
        // place the check is a guarantee.
        //
        // Refusing to answer is safe: the CLI holds a permission request open indefinitely
        // (measured at over three minutes with no answer and no timeout), so the request is still
        // there when the user comes back to it. Deliberately no `respond` when this holds: the
        // request stays open and the entry stays stored, so the review can be refreshed and
        // answered again.
        if self
            .hold_approval_if_base_moved(
                &params.tool_use_id,
                &preview,
                Some(&params.accepted_ranges),
            )
            .await
        {
            return ResolveDiffOutcome::Held;
        }

        let amended = build_partial_approval(&preview, &params.accepted_ranges, edited);
        let mut allow = Map::new();
        allow.insert("behavior".into(), "allow".into());
        allow.insert(
            "updatedInput".into(),
            Value::Object(
                amended
                    .as_ref()
                    .map(|a| a.input.clone())
                    .unwrap_or_default(),
            ),
        );
        if params.allow_all_edits_this_session {
            // Built from the tool that asked, so the review's button and the chat's "yes, allow all
            // edits this session" install the very same rule.
            allow.insert(
                "updatedPermissions".into(),
                build_session_permission_update(&preview.tool_name),
            );
        }
        if !self.respond(link, params, Value::Object(allow)).await {
            return ResolveDiffOutcome::Undelivered;
        }
        if edited.is_some() {
            tracing::info!(tool_use_id = %params.tool_use_id, "diff resolved: applied the reviewer's edited text");
        } else {
            tracing::info!(
                tool_use_id = %params.tool_use_id,
                regions = params.accepted_ranges.len(),
                "diff resolved: kept some regions"
            );
        }

        self.notify_resolved(params);

        // Told whenever what landed is not what was proposed - edited, picked, or both. Silence is
        // the exception, and it has exactly one case: the whole proposal went in untouched, where
        // Claude's own account of it is already true.
        //
        // `amended` is that test, and a precise one: `build_partial_approval` returns `None` when
        // the answer reproduces the proposal exactly, and an input to send in its place otherwise.
        // So it is `None` on a full accept, and on an edit that was typed and then undone.
        //
        // Reporting only edits was too narrow. A reviewer who denies half a change leaves Claude
        // believing all of it was written, and the next turn is built on a file that does not
        // exist.
        if let Some(amended) = amended {
            // Whether the reviewer turned parts down, as opposed to rewriting them: told apart by
            // the accepted ranges, never by counting hunks (the two splits are not comparable).
            let declined_parts = declined_anything(
                &preview.old_content,
                &preview.new_content,
                &params.accepted_ranges,
            );
            tell_claude_about_the_edit(
                link,
                &params.session_id,
                &preview,
                &amended.content,
                declined_parts,
            );
        }
        ResolveDiffOutcome::Answered
    }

    /// Send the answer, and when it reached the CLI settle the review: its entry goes, and so does
    /// the window that was showing it. `false` when the CLI is gone.
    async fn respond(
        &self,
        link: &dyn ReviewLink,
        params: &ResolveDiffParams,
        response: Value,
    ) -> bool {
        // Sent first. Only an answer that was delivered settles the review; consuming the entry and
        // closing the window before knowing would strand the user with a review that has gone while
        // the CLI never heard.
        let envelope = json!({
            "subtype": "success",
            "request_id": params.control_request_id,
            "response": response
        });
        if !link
            .send_control_response(&params.session_id, envelope)
            .await
        {
            tracing::warn!(
                tool_use_id = %params.tool_use_id,
                "diff resolved: the CLI is gone, review kept open"
            );
            return false;
        }
        // Settled for real now, so the entry goes and the window with it.
        self.take_preview(&params.tool_use_id);
        self.close_review_window(&params.tool_use_id);
        true
    }

    /// Tell the chat its prompt is settled.
    ///
    /// Without this the approval panel stays up after the review answered, and pressing Yes there
    /// sends a second decision for a request the CLI has already moved on from - the user sees
    /// their edit apply, then a dead prompt they still have to dismiss.
    fn notify_resolved(&self, params: &ResolveDiffParams) {
        let mut payload = Map::new();
        payload.insert("toolUseId".into(), params.tool_use_id.clone().into());
        payload.insert(
            "controlRequestId".into(),
            params.control_request_id.clone().into(),
        );
        self.sessions.broadcast_to_session(
            &params.session_id,
            MessageType::PERMISSION_RESOLVED,
            payload,
            None,
        );
    }
}

/// Report a corrected proposal to Claude, once the turn that proposed it is over.
///
/// Held rather than sent. Answering a permission request happens mid-turn by definition - the CLI
/// is blocked on the `control_response` - and the CLI clears its pending-message queue as that turn
/// ends, so a notice written to stdin now is enqueued and then discarded. Measured: written at .477,
/// enqueued at .586, removed at .769, while an ordinary user message in the same session went
/// enqueue -> dequeue.
fn tell_claude_about_the_edit(
    link: &dyn ReviewLink,
    session_id: &str,
    preview: &StoredPreview,
    applied: &str,
    declined_parts: bool,
) {
    // What the diff in the notice is measured against.
    //
    // A rewrite is measured against the PROPOSAL: the model knows what it asked for and needs to
    // see where the result departs from it.
    //
    // A decline is measured against the FILE AS IT WAS. Measuring it against the proposal reverses
    // the change on screen - the reviewer declined lowering a threshold from 50000 to 30000, and
    // the notice read "-30000 +50000", which says the reviewer WROTE 50000. They wrote nothing;
    // 50000 was already there. Against the original the same decline renders as no change at all
    // for that hunk, and only the parts that really landed appear.
    let baseline = if declined_parts {
        &preview.old_content
    } else {
        &preview.new_content
    };
    let change = describe_correction(baseline, applied);
    let Some(notice) = build_edited_proposal_notice(change.as_ref(), declined_parts) else {
        // Nothing to report means the applied text matched the proposal exactly. Logged because
        // "the reminder never arrived" and "there was nothing to say" look identical from the
        // chat, and only one of them is a bug.
        tracing::info!(session_id, "edit notice: nothing to report");
        return;
    };
    link.send_after_turn(session_id, &notice);
    tracing::info!(session_id, "edit notice: held until the turn ends");
}

/// What the reviewer changed about the PROPOSAL, narrowed to the lines that actually differ.
///
/// Measured against `proposed` - what the model proposed - rather than against the file on disk,
/// because that is the correction being reported: the model knows what it asked for, and needs to be
/// told where the result departs from it. Diffing against the file instead would restate the whole
/// edit, most of which the model already wrote itself.
///
/// That also keeps a Write's notice short. Its amended input carries the entire file, so quoting it
/// verbatim sent 3.7KB to say one number had changed.
fn describe_correction(proposed: &str, applied: &str) -> Option<EditedProposalChange> {
    narrow_to_difference(proposed, applied).map(|pair| EditedProposalChange {
        old_text: pair.old_text,
        new_text: pair.new_text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::tool_decision::USER_DECLINED_PREFIX;
    use crate::review::hunks::compute_hunks;
    use crate::review::test_support::Rig;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    fn original() -> String {
        let mut lines = vec!["debug: false".to_owned()];
        lines.extend((0..8).map(|i| format!("pad-{i}")));
        lines.push("timeout: 30".into());
        lines.join("\n") + "\n"
    }

    fn proposed() -> String {
        original()
            .replacen("debug: false", "debug: true", 1)
            .replacen("timeout: 30", "timeout: 60", 1)
    }

    // The changed lines as a review surface reports them (0-based, end-exclusive).
    const R_DEBUG: AcceptedRange = AcceptedRange {
        old_start: 0,
        old_end: 1,
        new_start: 0,
        new_end: 1,
    };
    const R_TIMEOUT: AcceptedRange = AcceptedRange {
        old_start: 9,
        old_end: 10,
        new_start: 9,
        new_end: 10,
    };

    fn params(tool_use_id: &str, accepted: &[AcceptedRange]) -> ResolveDiffParams {
        ResolveDiffParams {
            tool_use_id: tool_use_id.into(),
            control_request_id: "ctrl-1".into(),
            session_id: "sess-1".into(),
            accepted_ranges: accepted.to_vec(),
            edited_content: None,
            allow_all_edits_this_session: false,
        }
    }

    fn edited(mut params: ResolveDiffParams, text: &str) -> ResolveDiffParams {
        params.edited_content = Some(text.into());
        params
    }

    /// A real file on disk, holding exactly what the preview claims as its base.
    ///
    /// The approval gate re-reads the file before answering (#359), so a review whose path does not
    /// exist is held rather than answered. Pointing these fixtures at a path that was never created
    /// would make every test here exercise the gate instead of the behaviour it is about.
    fn pending(rig: &Rig, tool_use_id: &str) -> String {
        pending_edit(
            rig,
            tool_use_id,
            "config.txt",
            &original(),
            &proposed(),
            "Edit",
        )
    }

    fn pending_edit(
        rig: &Rig,
        tool_use_id: &str,
        name: &str,
        old: &str,
        new: &str,
        tool_name: &str,
    ) -> String {
        let path = rig.write(name, old);
        let input = if tool_name == "Write" {
            json!({ "file_path": path, "content": new })
        } else {
            json!({ "file_path": path, "old_string": "x", "new_string": "y" })
        };
        rig.reviews.store().remember(
            tool_use_id,
            StoredPreview {
                file_path: path.clone(),
                old_content: old.into(),
                new_content: new.into(),
                hunks: compute_hunks(old, new).unwrap_or_default(),
                input: input.as_object().cloned().unwrap(),
                tool_name: tool_name.into(),
                session_id: Some("sess-1".into()),
                control_request_id: Some("ctrl-1".into()),
            },
        );
        path
    }

    mod parsing {
        use super::*;

        fn good() -> Map<String, Value> {
            json!({
                "toolUseId": "t1", "controlRequestId": "ctrl-1", "sessionId": "sess-1",
                "acceptedRanges": [
                    { "oldStart": 0, "oldEnd": 1, "newStart": 0, "newEnd": 1 },
                    { "oldStart": 9, "oldEnd": 10, "newStart": 9, "newEnd": 10 }
                ]
            })
            .as_object()
            .cloned()
            .unwrap()
        }

        fn with(key: &str, value: Value) -> Map<String, Value> {
            let mut map = good();
            map.insert(key.into(), value);
            map
        }

        #[test]
        fn accepts_a_well_formed_notification() {
            // The session grant is absent here, so it comes back off. Stated rather than left to
            // a comparison ignoring it: a parser that defaulted this to true would hand out
            // standing permission nobody asked for (#393).
            let parsed = parse_resolve_diff_params(&good()).unwrap();
            assert_eq!(
                parsed,
                ResolveDiffParams {
                    tool_use_id: "t1".into(),
                    control_request_id: "ctrl-1".into(),
                    session_id: "sess-1".into(),
                    accepted_ranges: vec![R_DEBUG, R_TIMEOUT],
                    edited_content: None,
                    allow_all_edits_this_session: false,
                }
            );
        }

        #[test]
        fn only_grants_the_session_rule_when_the_flag_is_literally_true() {
            // Anything other than the flag being sent on purpose reads as "not asked for" - a
            // truthy string off the wire must not grant standing permission.
            for value in [
                json!(false),
                json!("true"),
                json!(1),
                json!({}),
                json!(null),
            ] {
                let parsed =
                    parse_resolve_diff_params(&with("allowAllEditsThisSession", value)).unwrap();
                assert!(!parsed.allow_all_edits_this_session);
            }
            assert!(
                !parse_resolve_diff_params(&good())
                    .unwrap()
                    .allow_all_edits_this_session
            );
            let granted =
                parse_resolve_diff_params(&with("allowAllEditsThisSession", json!(true))).unwrap();
            assert!(granted.allow_all_edits_this_session);
        }

        #[test]
        fn rejects_one_missing_any_id_it_must_quote_back() {
            for key in ["toolUseId", "controlRequestId", "sessionId"] {
                let mut bad = good();
                bad.remove(key);
                assert_eq!(parse_resolve_diff_params(&bad), None, "{key}");
                assert_eq!(
                    parse_resolve_diff_params(&with(key, json!(""))),
                    None,
                    "{key} empty"
                );
                assert_eq!(
                    parse_resolve_diff_params(&with(key, json!(7))),
                    None,
                    "{key} not text"
                );
            }
        }

        #[test]
        fn treats_a_missing_selection_as_keeping_nothing() {
            // Not as "keep everything": defaulting the other way would write a change the user
            // never confirmed.
            let mut map = good();
            map.remove("acceptedRanges");
            assert!(parse_resolve_diff_params(&map)
                .unwrap()
                .accepted_ranges
                .is_empty());
            assert!(
                parse_resolve_diff_params(&with("acceptedRanges", json!("all")))
                    .unwrap()
                    .accepted_ranges
                    .is_empty()
            );
        }

        #[test]
        fn drops_malformed_ranges_rather_than_trusting_the_wire() {
            let parsed = parse_resolve_diff_params(&with(
                "acceptedRanges",
                json!([
                    { "oldStart": 0, "oldEnd": 1, "newStart": 0, "newEnd": 1 },
                    { "oldStart": "x" },
                    null,
                    { "oldStart": 1 },
                    { "oldStart": 9, "oldEnd": 10, "newStart": 9, "newEnd": 10 }
                ]),
            ))
            .unwrap();
            assert_eq!(parsed.accepted_ranges, [R_DEBUG, R_TIMEOUT]);
        }

        #[test]
        fn carries_the_edited_proposal_through() {
            let parsed =
                parse_resolve_diff_params(&with("editedContent", json!("typed\n"))).unwrap();
            assert_eq!(parsed.edited_content.as_deref(), Some("typed\n"));
        }

        #[test]
        fn treats_an_empty_edit_as_text_not_as_absent() {
            // Emptying the proposed side is a real answer - "write nothing" - and must not fall
            // back to rebuilding the proposal from ranges.
            let parsed = parse_resolve_diff_params(&with("editedContent", json!(""))).unwrap();
            assert_eq!(parsed.edited_content.as_deref(), Some(""));
        }

        #[test]
        fn ignores_a_non_string_edit_rather_than_trusting_the_wire() {
            let parsed = parse_resolve_diff_params(&with("editedContent", json!(42))).unwrap();
            assert_eq!(parsed.edited_content, None);
        }
    }

    mod resolving {
        use super::*;

        /// The permission answer (`behavior`, `updatedInput`, ...) of the n-th `control_response`
        /// written to the CLI.
        fn answer(rig: &Rig, n: usize) -> Value {
            rig.link.responses()[n].1["response"]["response"].clone()
        }

        #[tokio::test]
        async fn keeping_every_hunk_sends_the_request_through_unchanged() {
            let rig = Rig::new();
            pending(&rig, "t-all");
            rig.resolve(params("t-all", &[R_DEBUG, R_TIMEOUT])).await;

            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "allow");
            // Claude's own proposal already says this; amending would rewrite an Edit into a
            // synthesised one for no reason.
            assert_eq!(response["updatedInput"], json!({}));
        }

        #[tokio::test]
        async fn keeping_some_rewrites_the_tool_input_to_that_subset() {
            let rig = Rig::new();
            pending(&rig, "t-partial");
            rig.resolve(params("t-partial", &[R_DEBUG])).await;

            let input = answer(&rig, 0)["updatedInput"].clone();
            // Stays in Edit shape - a Write-shaped input is rejected by the CLI with "File has not
            // been read yet" (measured).
            assert!(original().contains(input["old_string"].as_str().unwrap()));
            assert!(input["new_string"]
                .as_str()
                .unwrap()
                .contains("debug: true"));
            assert!(!input["new_string"]
                .as_str()
                .unwrap()
                .contains("timeout: 60"));
        }

        #[tokio::test]
        async fn keeping_nothing_is_a_denial_not_a_write_of_unchanged_content() {
            let rig = Rig::new();
            pending(&rig, "t-none");
            rig.resolve(params("t-none", &[])).await;

            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "deny");
            assert!(response["message"]
                .as_str()
                .unwrap()
                .contains(USER_DECLINED_PREFIX));
        }

        #[tokio::test]
        async fn answers_a_request_we_never_previewed_as_a_plain_approval() {
            // No stored change means no basis to narrow it; inventing a decision the user did not
            // make would be worse than approving what they were shown.
            let rig = Rig::new();
            let outcome = rig.resolve(params("t-unknown", &[R_DEBUG])).await;

            assert_eq!(outcome, ResolveDiffOutcome::Answered);
            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "allow");
            assert_eq!(response["updatedInput"], json!({}));
        }

        #[tokio::test]
        async fn consumes_the_preview_so_a_second_answer_cannot_re_apply_it() {
            let rig = Rig::new();
            pending(&rig, "t-once");
            rig.resolve(params("t-once", &[R_DEBUG])).await;
            assert!(rig.reviews.take_preview("t-once").is_none());
        }

        #[tokio::test]
        async fn writes_what_the_reviewer_typed_not_what_was_proposed() {
            let rig = Rig::new();
            pending(&rig, "t-edited");
            let typed = original().replacen("debug: false", "debug: MAYBE", 1);
            // Ranges still say "keep everything"; the typed text overrides them.
            rig.resolve(edited(params("t-edited", &[R_DEBUG, R_TIMEOUT]), &typed))
                .await;

            let response = answer(&rig, 0);
            let input = &response["updatedInput"];
            assert_eq!(response["behavior"], "allow");
            assert_eq!(
                original().replacen(
                    input["old_string"].as_str().unwrap(),
                    input["new_string"].as_str().unwrap(),
                    1
                ),
                typed
            );
            assert!(input["new_string"]
                .as_str()
                .unwrap()
                .contains("debug: MAYBE"));
            assert!(!input["new_string"]
                .as_str()
                .unwrap()
                .contains("debug: true"));
        }

        #[tokio::test]
        async fn applies_an_edit_even_when_no_hunk_was_ticked() {
            // Unticking everything then typing is an answer, not a denial: the text on screen
            // differs from the file, so there is something to write.
            let rig = Rig::new();
            pending(&rig, "t-edited-none");
            let typed = original().replacen("debug: false", "debug: MAYBE", 1);
            rig.resolve(edited(params("t-edited-none", &[]), &typed))
                .await;

            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "allow");
            assert!(response["updatedInput"]["new_string"]
                .as_str()
                .unwrap()
                .contains("debug: MAYBE"));
        }

        #[tokio::test]
        async fn denies_when_the_reviewer_edited_the_proposal_back_to_the_original() {
            // Leaving the proposed side identical to the file means nothing to write. Approving it
            // would report success for an edit that never happened.
            let rig = Rig::new();
            pending(&rig, "t-edited-back");
            rig.resolve(edited(
                params("t-edited-back", &[R_DEBUG, R_TIMEOUT]),
                &original(),
            ))
            .await;

            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "deny");
            assert!(response["message"]
                .as_str()
                .unwrap()
                .contains(USER_DECLINED_PREFIX));
        }

        #[tokio::test]
        async fn lets_an_untouched_edit_through_unchanged() {
            // Typing and undoing leaves the proposal exactly as Claude wrote it, so the original
            // call should still go through rather than be synthesised.
            let rig = Rig::new();
            pending(&rig, "t-edited-noop");
            rig.resolve(edited(
                params("t-edited-noop", &[R_DEBUG, R_TIMEOUT]),
                &proposed(),
            ))
            .await;

            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "allow");
            assert_eq!(response["updatedInput"], json!({}));
        }

        #[tokio::test]
        async fn quotes_the_request_id_the_cli_is_waiting_on() {
            let rig = Rig::new();
            pending(&rig, "t-id");
            let mut p = params("t-id", &[R_DEBUG]);
            p.control_request_id = "ctrl-42".into();
            p.session_id = "sess-9".into();
            rig.resolve(p).await;

            let (session, line) = &rig.link.responses()[0];
            assert_eq!(session, "sess-9");
            assert_eq!(line["type"], "control_response");
            assert_eq!(line["response"]["request_id"], "ctrl-42");
            assert_eq!(line["response"]["subtype"], "success");
        }

        #[tokio::test]
        async fn installs_the_session_rule_alongside_an_approval_when_asked() {
            // "Allow all edits" is Apply plus the rule, built from the tool that asked (#393).
            let rig = Rig::new();
            pending(&rig, "t-rule");
            let mut p = params("t-rule", &[R_DEBUG, R_TIMEOUT]);
            p.allow_all_edits_this_session = true;
            rig.resolve(p).await;

            let response = answer(&rig, 0);
            assert_eq!(response["behavior"], "allow");
            let rules = response["updatedPermissions"][0]["rules"]
                .as_array()
                .unwrap();
            assert_eq!(rules.len(), 4);
            // Not on a refusal: it grants nothing.
            let rig = Rig::new();
            pending(&rig, "t-rule-deny");
            let mut p = params("t-rule-deny", &[]);
            p.allow_all_edits_this_session = true;
            rig.resolve(p).await;
            assert_eq!(answer(&rig, 0)["behavior"], "deny");
            assert!(answer(&rig, 0).get("updatedPermissions").is_none());
        }

        #[tokio::test]
        async fn tells_the_chat_which_request_was_settled_not_just_that_one_was() {
            // Two prompts can be queued; clearing the wrong one would leave the user answering a
            // question that is already gone.
            let rig = Rig::new();
            pending(&rig, "t-a");
            rig.resolve(params("t-a", &[R_DEBUG])).await;

            let resolved = rig.session_pushes(MessageType::PERMISSION_RESOLVED);
            assert_eq!(
                resolved,
                [json!({ "toolUseId": "t-a", "controlRequestId": "ctrl-1" })]
            );
        }
    }

    mod notice {
        use super::*;

        #[tokio::test]
        async fn tells_claude_the_proposal_was_edited_quoting_what_was_applied() {
            // The permission protocol cannot carry this: the transcript keeps the model's own
            // tool_use, so without the reminder it goes on believing it wrote the value it
            // proposed.
            let rig = Rig::new();
            pending(&rig, "t-notice");
            let typed = original().replacen("debug: false", "debug: MAYBE", 1);
            rig.resolve(edited(params("t-notice", &[R_DEBUG, R_TIMEOUT]), &typed))
                .await;

            let held = rig.link.held_for("sess-1");
            assert_eq!(held.len(), 1);
            let text = &held[0];
            // Hidden from the chat: the webview strips this tag before rendering.
            assert!(text.contains("<system-reminder>"));
            assert!(text.contains("The user edited your proposed change"));
            // Quotes the applied text rather than summarising it.
            assert!(text.contains("debug: MAYBE"));
            // And sends the assistant back to what it said before the edit, rather than letting
            // it acknowledge the notice and move on.
            assert!(text.contains("review the actual edits"));
        }

        #[tokio::test]
        async fn answers_the_request_now_and_holds_the_reminder_for_later() {
            // The control_response cannot wait - the CLI is blocked on it. The notice must,
            // because a user message written while that turn finishes is enqueued by the CLI and
            // then dropped as it clears the queue (measured).
            let rig = Rig::new();
            pending(&rig, "t-order");
            let typed = original().replacen("debug: false", "debug: MAYBE", 1);

            rig.resolve(edited(params("t-order", &[R_DEBUG]), &typed))
                .await;

            assert_eq!(rig.link.responses().len(), 1);
            assert_eq!(rig.link.held_for("sess-1").len(), 1);
        }

        #[tokio::test]
        async fn reports_only_what_the_reviewer_changed_about_the_proposal() {
            // Measured against the proposal, not the file: the model already knows what it asked
            // for, and a Write's amended input is the whole file - once 3.7KB to say a single
            // number had changed.
            let rig = Rig::new();
            pending(&rig, "t-narrow");
            let typed = proposed().replacen("debug: true", "debug: MAYBE", 1);
            rig.resolve(edited(params("t-narrow", &[R_DEBUG, R_TIMEOUT]), &typed))
                .await;

            let text = rig.link.held_for("sess-1").remove(0);
            assert!(text.contains("debug: MAYBE"));
            // The untouched lines of the proposal stay out of it.
            assert!(!text.contains("pad-4"));
            assert!(!text.contains("timeout: 60"));
        }

        #[tokio::test]
        async fn reports_a_partial_accept_where_less_landed_than_was_proposed() {
            // Silence here left Claude believing the whole change was written, and the next turn
            // was built on a file that does not exist. Telling it is the rule; saying nothing is
            // the exception, and the exception is a FULL accept.
            let rig = Rig::new();
            pending(&rig, "t-quiet");
            rig.resolve(params("t-quiet", &[R_DEBUG])).await;

            let held = rig.link.held_for("sess-1");
            assert_eq!(held.len(), 1);
            // And it says the rest was declined, not edited: the hunk was left out, not typed over.
            assert!(held[0].contains("declined the rest"));
            assert!(held[0].contains("DECLINED on purpose"));
        }

        #[tokio::test]
        async fn measures_a_decline_against_the_file_as_it_was() {
            // The reviewer declined lowering a threshold; the notice must not read as though they
            // wrote the old value themselves (#359).
            let rig = Rig::new();
            let old = "const T = 50000;\npad\npad\npad\npad\npad\npad\npad\nconst R = 0.1;\n";
            let new = "const T = 30000;\npad\npad\npad\npad\npad\npad\npad\nconst R = 0.15;\n";
            pending_edit(&rig, "t-decline", "d.js", old, new, "Edit");
            let rate_only = AcceptedRange {
                old_start: 8,
                old_end: 9,
                new_start: 8,
                new_end: 9,
            };

            rig.resolve(params("t-decline", &[rate_only])).await;

            let text = rig.link.held_for("sess-1").remove(0);
            assert!(text.contains("+const R = 0.15;"));
            assert!(!text.contains("-30000"));
            assert!(!text.contains("30000"));
        }

        #[tokio::test]
        async fn says_nothing_when_an_edit_reproduced_the_proposal() {
            // Typing and undoing leaves nothing to correct.
            let rig = Rig::new();
            pending(&rig, "t-quiet-noop");
            rig.resolve(edited(
                params("t-quiet-noop", &[R_DEBUG, R_TIMEOUT]),
                &proposed(),
            ))
            .await;

            assert!(rig.link.held_for("sess-1").is_empty());
        }

        #[tokio::test]
        async fn says_nothing_when_the_reviewer_rejected_the_change() {
            let rig = Rig::new();
            pending(&rig, "t-quiet-deny");
            rig.resolve(edited(params("t-quiet-deny", &[]), &original()))
                .await;

            assert!(rig.link.held_for("sess-1").is_empty());
        }

        #[tokio::test]
        async fn says_nothing_when_everything_was_accepted() {
            let rig = Rig::new();
            pending(&rig, "t-quiet-all");
            rig.resolve(params("t-quiet-all", &[R_DEBUG, R_TIMEOUT]))
                .await;

            assert!(rig.link.held_for("sess-1").is_empty());
        }
    }

    mod order_of_sending_and_settling {
        use super::*;

        #[tokio::test]
        async fn sends_the_answer_before_it_consumes_the_preview() {
            let rig = Rig::new();
            pending(&rig, "t-send-first");
            let stored_while_sending = Arc::new(AtomicBool::new(false));
            rig.link.before_delivery({
                let store = Arc::clone(rig.reviews.store());
                let flag = Arc::clone(&stored_while_sending);
                move || flag.store(store.peek("t-send-first").is_some(), Ordering::SeqCst)
            });

            let outcome = rig
                .resolve(params("t-send-first", &[R_DEBUG, R_TIMEOUT]))
                .await;

            // A preview consumed first would be gone for good if the send then failed.
            assert!(stored_while_sending.load(Ordering::SeqCst));
            assert_eq!(outcome, ResolveDiffOutcome::Answered);
            assert!(rig.reviews.store().peek("t-send-first").is_none());
        }

        #[tokio::test]
        async fn closes_the_window_only_after_the_answer_was_delivered() {
            let rig = Rig::new();
            pending(&rig, "t-close-after");
            let closed_while_sending = Arc::new(AtomicBool::new(true));
            rig.link.before_delivery({
                let host = Arc::clone(&rig.host);
                let flag = Arc::clone(&closed_while_sending);
                move || flag.store(!host.closed_windows().is_empty(), Ordering::SeqCst)
            });

            rig.resolve(params("t-close-after", &[R_DEBUG, R_TIMEOUT]))
                .await;

            assert!(!closed_while_sending.load(Ordering::SeqCst));
            rig.wait_for(|| rig.host.closed_windows() == ["t-close-after"])
                .await;
        }
    }

    mod when_the_cli_is_gone {
        use super::*;

        fn expect_review_kept_open(rig: &Rig, id: &str) {
            assert!(rig.reviews.store().peek(id).is_some());
            // No PERMISSION_RESOLVED from notify_resolved: the prompt is not settled.
            assert!(rig
                .session_pushes(MessageType::PERMISSION_RESOLVED)
                .is_empty());
            assert!(rig.link.held_for("sess-1").is_empty());
        }

        async fn kept_open(
            accepted: &[AcceptedRange],
            typed: Option<&str>,
        ) -> (Rig, ResolveDiffOutcome) {
            let rig = Rig::new();
            pending(&rig, "t-gone");
            rig.link.deliver(false);
            let mut p = params("t-gone", accepted);
            p.edited_content = typed.map(str::to_owned);
            let outcome = rig.resolve(p).await;
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            assert!(rig.host.closed_windows().is_empty());
            (rig, outcome)
        }

        #[tokio::test]
        async fn keeps_an_approval_open() {
            let (rig, outcome) = kept_open(&[R_DEBUG, R_TIMEOUT], None).await;
            assert_eq!(outcome, ResolveDiffOutcome::Undelivered);
            expect_review_kept_open(&rig, "t-gone");
        }

        #[tokio::test]
        async fn keeps_a_partial_approval_open_and_tells_claude_nothing() {
            let (rig, outcome) = kept_open(&[R_DEBUG], None).await;
            assert_eq!(outcome, ResolveDiffOutcome::Undelivered);
            expect_review_kept_open(&rig, "t-gone");
        }

        #[tokio::test]
        async fn keeps_an_edited_approval_open_and_tells_claude_nothing() {
            let typed = original().replacen("debug: false", "debug: MAYBE", 1);
            let (rig, outcome) = kept_open(&[R_DEBUG, R_TIMEOUT], Some(&typed)).await;
            assert_eq!(outcome, ResolveDiffOutcome::Undelivered);
            expect_review_kept_open(&rig, "t-gone");
        }

        #[tokio::test]
        async fn keeps_a_denial_open() {
            let (rig, outcome) = kept_open(&[], None).await;
            assert_eq!(outcome, ResolveDiffOutcome::Undelivered);
            expect_review_kept_open(&rig, "t-gone");
        }

        #[tokio::test]
        async fn reports_a_request_it_holds_no_preview_for_as_undelivered_and_announces_nothing() {
            let rig = Rig::new();
            rig.link.deliver(false);

            let outcome = rig
                .resolve(params("t-gone-unknown", &[R_DEBUG, R_TIMEOUT]))
                .await;

            assert_eq!(outcome, ResolveDiffOutcome::Undelivered);
            assert!(rig
                .session_pushes(MessageType::PERMISSION_RESOLVED)
                .is_empty());
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            assert!(rig.host.closed_windows().is_empty());
        }

        #[tokio::test]
        async fn can_be_answered_again_once_the_session_is_back() {
            let rig = Rig::new();
            pending(&rig, "t-gone-retry");
            rig.link.deliver(false);
            let first = rig
                .resolve(params("t-gone-retry", &[R_DEBUG, R_TIMEOUT]))
                .await;
            assert_eq!(first, ResolveDiffOutcome::Undelivered);

            rig.link.deliver(true);
            let second = rig
                .resolve(params("t-gone-retry", &[R_DEBUG, R_TIMEOUT]))
                .await;

            assert_eq!(second, ResolveDiffOutcome::Answered);
            assert!(rig.reviews.store().peek("t-gone-retry").is_none());
        }
    }

    // Claude often edits a few files in one turn, so their requests overlap. Each must resolve
    // against its own change: a selection meant for one file applied to another would write a
    // subset nobody chose.
    mod several_files_under_review_at_once {
        use super::*;

        fn file_a_old() -> String {
            let mut lines = vec!["a: 1".to_owned()];
            lines.extend((0..8).map(|i| format!("mid-{i}")));
            lines.push("z: 9".into());
            lines.join("\n") + "\n"
        }

        fn file_a_new() -> String {
            file_a_old()
                .replacen("a: 1", "a: 2", 1)
                .replacen("z: 9", "z: 8", 1)
        }

        fn file_b_old() -> String {
            let mut lines = vec!["b: false".to_owned()];
            lines.extend((0..8).map(|i| format!("pad-{i}")));
            lines.push("c: 30".into());
            lines.join("\n") + "\n"
        }

        fn file_b_new() -> String {
            file_b_old()
                .replacen("b: false", "b: true", 1)
                .replacen("c: 30", "c: 60", 1)
        }

        fn setup(rig: &Rig) -> (String, String) {
            let a = pending_edit(rig, "t-a", "a.ts", &file_a_old(), &file_a_new(), "Edit");
            let b = pending_edit(rig, "t-b", "b.ts", &file_b_old(), &file_b_new(), "Edit");
            (a, b)
        }

        fn answer_for(id: &str, control: &str) -> ResolveDiffParams {
            let mut p = params(id, &[R_DEBUG]);
            p.control_request_id = control.into();
            p
        }

        #[tokio::test]
        async fn resolves_each_request_against_its_own_file() {
            let rig = Rig::new();
            let (path_a, path_b) = setup(&rig);

            // Answer B first, keeping only its first hunk.
            rig.resolve(answer_for("t-b", "ctrl-b")).await;
            let b_input = rig.link.responses()[0].1["response"]["response"]["updatedInput"].clone();
            assert_eq!(b_input["file_path"], path_b.as_str());
            assert!(b_input["new_string"].as_str().unwrap().contains("b: true"));
            assert!(!b_input["new_string"].as_str().unwrap().contains("c: 60"));

            // A is untouched by that, and still resolvable on its own terms.
            rig.resolve(answer_for("t-a", "ctrl-a")).await;
            let a_input = rig.link.responses()[1].1["response"]["response"]["updatedInput"].clone();
            assert_eq!(a_input["file_path"], path_a.as_str());
        }

        #[tokio::test]
        async fn answering_one_file_does_not_consume_another_file_s_preview() {
            let rig = Rig::new();
            setup(&rig);

            rig.resolve(answer_for("t-a", "ctrl-a")).await;

            assert!(rig.reviews.take_preview("t-a").is_none());
            assert!(rig.reviews.take_preview("t-b").is_some());
        }

        #[tokio::test]
        async fn denying_one_file_leaves_the_others_pending() {
            let rig = Rig::new();
            setup(&rig);

            rig.resolve(ResolveDiffParams {
                accepted_ranges: vec![],
                ..answer_for("t-a", "ctrl-a")
            })
            .await;

            assert_eq!(
                rig.link.responses()[0].1["response"]["response"]["behavior"],
                "deny"
            );
            assert!(rig.reviews.take_preview("t-b").is_some());
        }
    }

    mod the_gate {
        use super::*;

        fn lines(n: usize) -> String {
            (1..=n)
                .map(|i| format!("line {i}"))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }

        /// The ranges that keep a whole file's change.
        fn whole_file(base: &str, proposal: &str) -> Vec<AcceptedRange> {
            let count = |text: &str| {
                text.trim_end_matches('\n').split('\n').count() * (!text.is_empty()) as usize
            };
            vec![AcceptedRange {
                old_start: 0,
                old_end: count(base),
                new_start: 0,
                new_end: count(proposal),
            }]
        }

        #[tokio::test]
        async fn holds_the_359_case_instead_of_writing_the_stale_snapshot() {
            let rig = Rig::new();
            let base = lines(1090);
            let path = pending_edit(
                &rig,
                "t-359",
                "index_js.php",
                &base,
                "ONLY THIS LINE\n",
                "Write",
            );
            // The user saved WIP work after the review was built.
            std::fs::write(&path, base.replace("line 900\n", "line 900 USER WIP\n")).unwrap();

            let outcome = rig
                .resolve(params("t-359", &whole_file(&base, "ONLY THIS LINE\n")))
                .await;

            assert_eq!(outcome, ResolveDiffOutcome::Held);
            // Nothing was answered, so the CLI writes nothing.
            assert!(rig.link.responses().is_empty());
            // The surface is told, and told that this was the gate.
            let pushed = rig.broadcasts_of(MessageType::REVIEW_BASE_CHANGED);
            assert_eq!(pushed.len(), 1);
            assert_eq!(pushed[0]["toolUseId"], "t-359");
            assert_eq!(pushed[0]["blockedApproval"], true);
            // The host too.
            rig.wait_for(|| rig.host.notices().len() == 1).await;
            // The user's work is still on disk.
            assert!(std::fs::read_to_string(&path).unwrap().contains("USER WIP"));
        }

        #[tokio::test]
        async fn keeps_the_request_answerable_so_the_held_review_is_not_lost() {
            let rig = Rig::new();
            let base = lines(20);
            let path = pending_edit(&rig, "t-hold", "a.txt", &base, "ONE\n", "Write");
            std::fs::write(&path, base.replace("line 7\n", "line 7 EDITED\n")).unwrap();

            let outcome = rig
                .resolve(params("t-hold", &whole_file(&base, "ONE\n")))
                .await;

            // Reported as held, which is neither an answer nor a failure to deliver one.
            assert_eq!(outcome, ResolveDiffOutcome::Held);
            // The entry survives: a consumed preview could never be answered again, and the
            // approval buttons would be live with nothing behind them.
            assert!(rig.reviews.store().peek("t-hold").is_some());
        }

        #[tokio::test]
        async fn answers_normally_when_the_file_has_not_moved() {
            let rig = Rig::new();
            let base = lines(20);
            pending_edit(&rig, "t-ok", "b.txt", &base, "ONE\n", "Write");

            let outcome = rig
                .resolve(params("t-ok", &whole_file(&base, "ONE\n")))
                .await;

            assert_eq!(outcome, ResolveDiffOutcome::Answered);
            assert_eq!(
                rig.link.responses()[0].1["response"]["response"]["behavior"],
                "allow"
            );
            assert!(rig.reviews.store().peek("t-ok").is_none());
        }

        #[tokio::test]
        async fn lets_a_denial_through_without_checking_disk() {
            // Denying writes nothing, so a moved file is irrelevant - and refusing to deny would
            // strand the request with no way to say no.
            let rig = Rig::new();
            let path = pending_edit(&rig, "t-deny", "c.txt", &lines(20), "ONE\n", "Write");
            std::fs::write(&path, "completely different\n").unwrap();

            rig.resolve(params("t-deny", &[])).await;

            assert_eq!(
                rig.link.responses()[0].1["response"]["response"]["behavior"],
                "deny"
            );
        }

        #[tokio::test]
        async fn holds_when_the_file_has_been_deleted_under_the_review() {
            let rig = Rig::new();
            let path = pending_edit(&rig, "t-gone", "gone.txt", &lines(5), "ONE\n", "Write");
            std::fs::remove_file(&path).unwrap();

            rig.resolve(params("t-gone", &whole_file(&lines(5), "ONE\n")))
                .await;

            assert!(rig.link.responses().is_empty());
            let pushed = rig.broadcasts_of(MessageType::REVIEW_BASE_CHANGED);
            assert_eq!(pushed[0]["reason"], "unreadable");
        }

        #[tokio::test]
        async fn lets_a_write_creating_a_new_file_through() {
            // Base '' and still absent is not a change; blocking it would break every new-file
            // write.
            let rig = Rig::new();
            let path = rig.path("new.txt");
            rig.reviews.store().remember(
                "t-new",
                StoredPreview {
                    file_path: path,
                    old_content: String::new(),
                    new_content: "fresh\n".into(),
                    hunks: vec![],
                    input: json!({ "content": "fresh\n" })
                        .as_object()
                        .cloned()
                        .unwrap(),
                    tool_name: "Write".into(),
                    session_id: None,
                    control_request_id: None,
                },
            );

            rig.resolve(params("t-new", &whole_file("", "fresh\n")))
                .await;

            assert_eq!(rig.link.responses().len(), 1);
        }

        /// A held approval must leave the review on screen: closing the window before knowing
        /// whether the answer would go out is what once took the review away while its question
        /// was still open.
        #[tokio::test]
        async fn leaves_the_review_window_open_when_it_holds_the_approval() {
            let rig = Rig::new();
            let base = lines(1090);
            let path = pending_edit(
                &rig,
                "t-held-open",
                "held-open.php",
                &base,
                "ONLY THIS LINE\n",
                "Write",
            );
            std::fs::write(&path, base.replace("line 20\n", "line 20 USER WIP\n")).unwrap();

            rig.resolve(params(
                "t-held-open",
                &whole_file(&base, "ONLY THIS LINE\n"),
            ))
            .await;
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;

            assert!(rig.link.responses().is_empty());
            assert!(rig.host.closed_windows().is_empty());
            // Still answerable: the reviewer refreshes and decides again.
            assert!(rig.reviews.store().peek("t-held-open").is_some());
        }

        /// The other half of the same contract: once the answer really goes out, the review has to
        /// come down.
        #[tokio::test]
        async fn closes_the_review_window_once_the_approval_really_goes_out() {
            let rig = Rig::new();
            let base = lines(20);
            pending_edit(&rig, "t-answered", "answered.php", &base, "ONE\n", "Write");

            rig.resolve(params("t-answered", &whole_file(&base, "ONE\n")))
                .await;

            rig.wait_for(|| rig.host.closed_windows() == ["t-answered"])
                .await;
        }

        #[tokio::test]
        async fn closes_the_window_of_a_request_it_holds_no_preview_for() {
            // Nothing stored means the request was already answered elsewhere - and a window
            // opened for it is exactly what would still be on screen.
            let rig = Rig::new();
            rig.resolve(params("t-elsewhere", &[R_DEBUG])).await;
            rig.wait_for(|| rig.host.closed_windows() == ["t-elsewhere"])
                .await;
        }

        #[tokio::test]
        async fn a_window_that_will_not_close_does_not_take_the_decision_down() {
            // The answer has already gone to the CLI by then.
            let rig = Rig::new();
            rig.host.fail_closing();
            pending(&rig, "t-err");

            let outcome = rig.resolve(params("t-err", &[R_DEBUG, R_TIMEOUT])).await;

            assert_eq!(outcome, ResolveDiffOutcome::Answered);
            assert_eq!(rig.link.responses().len(), 1);
        }
    }

    mod refreshing_a_held_review {
        use super::*;
        use crate::review::refresh_review::RefreshOutcome;

        fn lines(n: usize) -> String {
            (1..=n)
                .map(|i| format!("line {i}"))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }

        #[tokio::test]
        async fn makes_the_held_approval_succeed_afterwards() {
            let rig = Rig::new();
            let base = lines(20);
            let path = pending_edit(&rig, "t-seq", "seq.txt", &base, "REPLACED\n", "Write");
            std::fs::write(&path, base.replace("line 9\n", "line 9 WIP\n")).unwrap();
            let whole = |old: &str, new: &str| {
                vec![AcceptedRange {
                    old_start: 0,
                    old_end: old.trim_end().split('\n').count(),
                    new_start: 0,
                    new_end: new.trim_end().split('\n').count(),
                }]
            };

            // First approval is held.
            let first = rig
                .resolve(params("t-seq", &whole(&base, "REPLACED\n")))
                .await;
            assert_eq!(first, ResolveDiffOutcome::Held);
            assert!(rig.link.responses().is_empty());

            // The user refreshes, then approves again.
            let RefreshOutcome::Refreshed(refreshed) = rig.reviews.refresh_review("t-seq").await
            else {
                panic!("the base moved");
            };
            let second = rig
                .resolve(params(
                    "t-seq",
                    &whole(&refreshed.old_content, &refreshed.new_content),
                ))
                .await;

            assert_eq!(second, ResolveDiffOutcome::Answered);
            assert_eq!(
                rig.link.responses()[0].1["response"]["response"]["behavior"],
                "allow"
            );
        }
    }
}
