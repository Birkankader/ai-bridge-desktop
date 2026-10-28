//! Tell Claude that the edit it proposed was corrected before it was applied (#305).
//!
//! Ports `backend/src/core/features/editedProposalNotice.ts` and its tests. The wording is part of
//! the contract with the model: it is carried over word for word.
//!
//! The permission protocol has no room for this. `updatedInput` changes what the CLI writes but not
//! what the model remembers: the transcript keeps the model's own `tool_use`, and the `tool_result`
//! for a write is a single success line with no contents (both measured). So a reviewer who fixes
//! 20000 to 15000 gets the right file and an assistant that goes on believing it wrote 20000 -
//! including in whatever it writes next that references the value.
//!
//! The one channel that reaches the model is a user message, and `<system-reminder>` is the CLI's
//! own idiom for text the model reads but the transcript does not show as speech. The webview strips
//! the tag before rendering, so nothing appears in the chat.
//!
//! Sent as its own message rather than folded into the reviewer's next one: a conversation that ends
//! right after the edit would otherwise never carry it.
//!
//! Known limitation: this arrives at the END of the turn, and the assistant may act before then.
//! Answering a permission request does not end the turn - the CLI hands the tool result back and the
//! assistant carries on in the same one - and a permission response carries text back to the model
//! only on the `deny` branch. So on that path the reviewer may still see the change offered a second
//! time; the wording below is the mitigation, not a fix.

use super::hunks::compute_hunks;

/// What the reviewer's correction changed, as it was written to the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedProposalChange {
    /// The text as the file had it before this write.
    pub old_text: String,
    /// The text the reviewer actually applied.
    pub new_text: String,
}

/// The reminder to send, or `None` when there is nothing to say.
///
/// Deliberately carries the applied text verbatim rather than a summary of it. Not truncated: a
/// whole-file rewrite makes a large pair, and a reminder that silently drops half of it would be
/// worse than a long one - the model would read a partial change as the complete one.
///
/// `declined_parts`: whether parts of the proposal were turned down rather than rewritten. The two
/// read identically in the diff - a hunk the reviewer declined is simply absent from what was
/// written - but they mean opposite things. Told only "the user edited this", the assistant reads a
/// declined hunk as work that went missing and proposes it again, which is the reviewer having to
/// refuse the same change twice (#359).
pub fn build_edited_proposal_notice(
    change: Option<&EditedProposalChange>,
    declined_parts: bool,
) -> Option<String> {
    let change = change?;
    if change.old_text == change.new_text {
        return None;
    }

    let mut body: Vec<String> = vec![
        if declined_parts {
            "The user chose which parts of your proposed change to apply, and declined the rest."
        } else {
            "The user edited your proposed change before applying it."
        }
        .into(),
        if declined_parts {
            // Against the file as it was, so a declined hunk shows as absent rather than as the
            // reviewer having written the original value themselves.
            "This is what changed in the file, out of everything you proposed:"
        } else {
            "This is what was actually written to the file:"
        }
        .into(),
        String::new(),
        "```diff".into(),
    ];
    body.extend(render_diff(change));
    body.extend([
        "```".into(),
        String::new(),
        // Without this the assistant tends to narrate the correction back, which reads as a
        // second answer to a question already settled.
        "Do not explain or ask about this notice.".into(),
        String::new(),
    ]);
    // The previous wording stopped at "say only <one fixed English sentence>", which left two
    // things wrong. It answered in English to a user writing in another language, and it treated
    // the notice as something to acknowledge and move past - while the reply that PRECEDED it may
    // now be describing an edit that was never applied. Acknowledging is not enough; the assistant
    // has to go back and read what actually landed.
    let tail: &[&str] = if declined_parts {
        &[
            // The decisive line. Absent it, the assistant reads its own missing hunk as an
            // omission and offers it again - making the reviewer decline the same change twice.
            "The parts that are missing were DECLINED on purpose. They are not an",
            "omission, and you must not propose them again unless the user asks.",
            "What you said in your previous response may describe changes that were",
            "not applied. Do not restate them as done.",
        ]
    } else {
        &[
            "If the user did not approve your proposal as-is but applied it with edits of",
            "their own, then what you said in your previous response may not match the",
            "change that was actually approved. In that case, send the message",
            "\"I will check the additional edits you made.\" in THE USER'S OWN LANGUAGE,",
            "and then review the actual edits where they differ from what you proposed.",
        ]
    };
    body.extend(tail.iter().map(|line| (*line).to_owned()));

    Some(format!(
        "<system-reminder>\n{}\n</system-reminder>",
        body.join("\n")
    ))
}

/// The change as unified-diff lines: the edited lines with a little context around each, rather
/// than both versions in full.
///
/// Measured before this: correcting three scattered places in one file produced an 80-line notice
/// for three changed lines, because every unchanged line was listed once as removed and again as
/// added.
///
/// Falls back to the whole pair when the differ declines - it bails on inputs too large to diff
/// cheaply, and a long notice still says something true where an empty one would say nothing at all.
fn render_diff(change: &EditedProposalChange) -> Vec<String> {
    if let Some(hunks) = compute_hunks(&change.old_text, &change.new_text) {
        if !hunks.is_empty() {
            return hunks.into_iter().flat_map(|hunk| hunk.lines).collect();
        }
    }
    change
        .old_text
        .split('\n')
        .map(|line| format!("- {line}"))
        .chain(change.new_text.split('\n').map(|line| format!("+ {line}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // A proposal long enough that quoting it whole would be obvious, with the corrections far
    // apart - the shape that exposed the bug in a real review.
    fn proposed() -> String {
        [
            "const FREE_EXPRESS_THRESHOLD = 20000;",
            "const BULK_ITEM_COUNT = 10;",
            "",
            "export function subtotal(items) {",
            "  let total = 0;",
            "  for (const item of items) {",
            "    total += item.price * item.quantity;",
            "  }",
            "  return total;",
            "}",
            "",
            "export function shippingFor(items) {",
            "  const base = subtotal(items);",
            "  return base;",
            "}",
        ]
        .join("\n")
    }

    fn applied() -> String {
        proposed().replacen("20000", "15000", 1).replacen(
            "  return base;",
            "  return base > 0 ? base : 0;",
            1,
        )
    }

    fn change(old: &str, new: &str) -> EditedProposalChange {
        EditedProposalChange {
            old_text: old.into(),
            new_text: new.into(),
        }
    }

    fn quoted(notice: &str) -> &str {
        notice
            .split("```diff")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap()
    }

    #[test]
    fn says_nothing_when_there_is_nothing_to_correct() {
        assert_eq!(build_edited_proposal_notice(None, false), None);
        assert_eq!(
            build_edited_proposal_notice(Some(&change("same", "same")), false),
            None
        );
    }

    #[test]
    fn quotes_the_corrected_lines() {
        let notice =
            build_edited_proposal_notice(Some(&change(&proposed(), &applied())), false).unwrap();
        assert!(notice.contains("-const FREE_EXPRESS_THRESHOLD = 20000;"));
        assert!(notice.contains("+const FREE_EXPRESS_THRESHOLD = 15000;"));
        assert!(notice.contains("+  return base > 0 ? base : 0;"));
    }

    #[test]
    fn does_not_restate_lines_the_reviewer_left_alone() {
        // The bug this guards: both versions were quoted in full, so correcting two lines of a
        // 15-line proposal listed the other 13 twice.
        let notice =
            build_edited_proposal_notice(Some(&change(&proposed(), &applied())), false).unwrap();
        let untouched = quoted(&notice)
            .lines()
            .filter(|line| line.contains("total += item.price"))
            .count();
        // It may appear once as context, never twice as a removal and an addition.
        assert!(untouched <= 1);
    }

    #[test]
    fn stays_far_smaller_than_quoting_the_proposal_twice() {
        // Measured on the QUOTED CHANGE, not the whole notice. The instructions around it are a
        // fixed cost that does not grow with the file.
        let notice =
            build_edited_proposal_notice(Some(&change(&proposed(), &applied())), false).unwrap();
        assert!(quoted(&notice).len() < proposed().len() * 2);
    }

    #[test]
    fn is_wrapped_so_the_chat_never_shows_it() {
        let notice = build_edited_proposal_notice(Some(&change("a\n", "b\n")), false).unwrap();
        assert!(notice.starts_with("<system-reminder>"));
        assert!(notice.trim_end().ends_with("</system-reminder>"));
    }

    #[test]
    fn asks_for_silence_about_the_notice_itself() {
        let notice = build_edited_proposal_notice(Some(&change("a\n", "b\n")), false).unwrap();
        assert!(notice.contains("Do not explain or ask about this notice."));
    }

    #[test]
    fn tells_the_assistant_to_revisit_what_it_said_before_the_edit() {
        // Acknowledging is not enough: the reply that came BEFORE this notice may describe a
        // change that was never applied, so the assistant is sent back to read what actually
        // landed rather than moving on.
        let notice = build_edited_proposal_notice(Some(&change("a\n", "b\n")), false).unwrap();
        assert!(notice.contains("may not match"));
        assert!(notice.contains("review the actual edits"));
    }

    #[test]
    fn asks_for_that_acknowledgement_in_the_user_s_own_language() {
        // A fixed English sentence answered a Korean user in English. The reply is the user's to
        // read, so it follows their language, not the notice's.
        let notice = build_edited_proposal_notice(Some(&change("a\n", "b\n")), false).unwrap();
        assert!(notice.contains("THE USER'S OWN LANGUAGE"));
    }

    #[test]
    fn still_says_something_when_the_whole_file_was_replaced() {
        // Nothing in common: the differ has no context to keep, and the notice must not come back
        // empty.
        let notice = build_edited_proposal_notice(Some(&change("one\n", "two\n")), false).unwrap();
        assert!(notice.contains("one"));
        assert!(notice.contains("two"));
    }

    #[test]
    fn the_edit_wording_is_exactly_what_the_model_has_always_been_sent() {
        let notice = build_edited_proposal_notice(Some(&change("a\n", "b\n")), false).unwrap();
        assert_eq!(
            notice,
            [
                "<system-reminder>",
                "The user edited your proposed change before applying it.",
                "This is what was actually written to the file:",
                "",
                "```diff",
                "-a",
                "+b",
                "```",
                "",
                "Do not explain or ask about this notice.",
                "",
                "If the user did not approve your proposal as-is but applied it with edits of",
                "their own, then what you said in your previous response may not match the",
                "change that was actually approved. In that case, send the message",
                "\"I will check the additional edits you made.\" in THE USER'S OWN LANGUAGE,",
                "and then review the actual edits where they differ from what you proposed.",
                "</system-reminder>",
            ]
            .join("\n")
        );
    }

    #[test]
    fn falls_back_to_both_texts_when_the_differ_has_nothing_to_split() {
        // Texts that differ only by a trailing newline are different as text, yet a diff of their
        // lines finds nothing; the pair is still quoted, line by line, rather than left out.
        let notice = build_edited_proposal_notice(Some(&change("a\nb", "a\nb\n")), false).unwrap();
        assert!(notice.contains("- a\n- b\n+ a\n+ b\n+ \n```"));
    }

    // Declining part of a proposal is not editing it (#359).
    mod when_parts_were_declined_rather_than_edited {
        use super::*;

        fn the_change() -> EditedProposalChange {
            change("a\n", "b\n")
        }

        #[test]
        fn says_they_were_declined_not_edited() {
            let notice = build_edited_proposal_notice(Some(&the_change()), true).unwrap();
            assert!(notice.contains("declined the rest"));
            assert!(!notice.contains("edited your proposed change"));
        }

        #[test]
        fn tells_the_assistant_not_to_propose_the_declined_parts_again() {
            let notice = build_edited_proposal_notice(Some(&the_change()), true).unwrap();
            assert!(notice.contains("DECLINED on purpose"));
            assert!(notice.contains("must not propose them again"));
        }

        #[test]
        fn drops_the_review_the_edits_instruction() {
            // The edit wording asks the assistant to go and review what the reviewer wrote. There
            // is nothing to review when they wrote nothing - they said no.
            let notice = build_edited_proposal_notice(Some(&the_change()), true).unwrap();
            assert!(!notice.contains("THE USER'S OWN LANGUAGE"));
        }

        #[test]
        fn leaves_the_edit_wording_alone_when_nothing_was_declined() {
            let notice = build_edited_proposal_notice(Some(&the_change()), false).unwrap();
            assert!(notice.contains("edited your proposed change"));
            assert!(!notice.contains("DECLINED on purpose"));
        }

        #[test]
        fn the_declined_wording_is_exactly_what_the_model_has_always_been_sent() {
            let notice = build_edited_proposal_notice(Some(&the_change()), true).unwrap();
            assert_eq!(
                notice,
                [
                    "<system-reminder>",
                    "The user chose which parts of your proposed change to apply, and declined the rest.",
                    "This is what changed in the file, out of everything you proposed:",
                    "",
                    "```diff",
                    "-a",
                    "+b",
                    "```",
                    "",
                    "Do not explain or ask about this notice.",
                    "",
                    "The parts that are missing were DECLINED on purpose. They are not an",
                    "omission, and you must not propose them again unless the user asks.",
                    "What you said in your previous response may describe changes that were",
                    "not applied. Do not restate them as done.",
                    "</system-reminder>",
                ]
                .join("\n")
            );
        }
    }
}
