//! Turn "I accept these hunks, not those" into a tool input the CLI will honour - the write half of
//! issue #109.
//!
//! Ports `backend/src/core/features/partialApproval.ts` and its tests.
//!
//! The CLI lets a permission response hand back an amended `updatedInput` and uses it in place of
//! what Claude proposed (verified against the CLI itself). So a partial accept does not intercept
//! the write: it rewrites the tool call to describe exactly the subset the user kept, and the CLI
//! writes as usual.
//!
//! The amended input MUST keep the shape of the tool being answered. Handing an Edit a Write-shaped
//! input (`file_path` + `content`) is rejected by the CLI with "File has not been read yet" -
//! measured, not assumed. So a partial accept of an Edit stays an Edit, with `old_string` and
//! `new_string` widened to span the whole region the hunks touch: old side as it is on disk now,
//! new side as it should end up. That pair is derived from the same content the preview diffed, so
//! `old_string` matches the file by construction.

use super::hunks::{apply_accepted_ranges, AcceptedRange};
use super::preview::StoredPreview;
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct PartialApproval {
    /// The amended input to hand back as `updatedInput`, in the tool's own shape.
    pub input: Map<String, Value>,
    /// The whole file as it will end up, which the amended input only describes in part - an Edit
    /// carries the changed region, not the result.
    ///
    /// Carried out because what Claude has to be told about is the result, and re-deriving it from
    /// an `old_string`/`new_string` pair outside would be reconstructing what was already computed
    /// here.
    pub content: String,
}

/// The amended tool call for `accepted`, or `None` when the request should proceed unchanged.
///
/// `None` means "nothing to amend": the regions add up to the whole proposal, so Claude's own input
/// already says it. Rejecting everything is NOT expressed here - that is a denial, and denying is
/// the caller's job.
///
/// `edited_content`, when given, is the reviewer's own text for the proposed side (#305). It
/// replaces the proposal, NOT the picking: the hunks the reviewer denied stay denied, and the ones
/// they kept are taken from the edited text.
pub fn build_partial_approval(
    preview: &StoredPreview,
    accepted: &[AcceptedRange],
    edited_content: Option<&str>,
) -> Option<PartialApproval> {
    // Both answers, not one of them.
    //
    // The reviewer's text supersedes the proposal, so it is what the accepted regions are read
    // from - but which regions those are is still the picking's to say. Taking the edited text
    // wholesale ignored every Deny: a reviewer who refused one hunk and corrected a typo in
    // another got BOTH written, silently.
    //
    // The ranges address lines on the proposed side, so they only survive an edit that leaves the
    // line count alone (a typo, a changed constant - what this feature is for). An edit that adds
    // or removes lines shifts every range after it, and there is no honest way to re-derive where a
    // hunk boundary moved to; there the text is the whole answer, which is what it was before
    // ranges entered the picture.
    let proposed_side = edited_content.unwrap_or(&preview.new_content);

    // Reassemble by range only when the ranges can still be trusted to say where the reviewer's
    // text belongs. Two cases where they cannot:
    //
    // * The edit changed the line count, so every range after the insertion addresses a line that
    //   moved.
    // * Nothing was ticked at all, yet something was typed. Reassembling from an empty list yields
    //   the file untouched and drops the edit silently; an edit with no picking is a whole-file
    //   answer.
    let ranges_still_apply = match edited_content {
        None => true,
        Some(edited) => {
            !accepted.is_empty() && line_count(edited) == line_count(&preview.new_content)
        }
    };

    let content = if ranges_still_apply {
        apply_accepted_ranges(&preview.old_content, proposed_side, accepted)?
    } else {
        proposed_side.to_owned()
    };

    // Keeping everything reproduces the proposal, so let the original call through untouched - an
    // Edit stays an Edit, and the CLI's own bookkeeping is undisturbed.
    if content == preview.new_content {
        return None;
    }

    // Write already states the whole file, so the subset just replaces it.
    if preview.tool_name == "Write" {
        let mut input = preview.input.clone();
        input.insert("content".into(), Value::String(content.clone()));
        return Some(PartialApproval { input, content });
    }

    // Edit and MultiEdit must stay in Edit shape (see the module note). Narrow the pair to the
    // region that actually differs so the CLI is not handed the entire file as one string - and so
    // an unrelated concurrent change outside that region does not make `old_string` stop matching.
    let pair = narrow_to_difference(&preview.old_content, &content)?;

    let mut input = Map::new();
    input.insert("file_path".into(), Value::String(preview.file_path.clone()));
    input.insert("old_string".into(), Value::String(pair.old_text));
    input.insert("new_string".into(), Value::String(pair.new_text));
    input.insert("replace_all".into(), Value::Bool(false));
    Some(PartialApproval { input, content })
}

/// The smallest old/new pair that turns one text into another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DifferencePair {
    pub old_text: String,
    pub new_text: String,
}

/// The smallest old/new pair that turns `old_content` into `new_content`, found by trimming the
/// common head and tail.
///
/// `None` when the two are identical - there is no edit to express, and an Edit with an empty
/// `old_string` is ambiguous to the CLI.
///
/// The trim stops at a line boundary so the pair reads as whole lines in the transcript rather than
/// a fragment starting mid-token.
pub fn narrow_to_difference(old_content: &str, new_content: &str) -> Option<DifferencePair> {
    if old_content == new_content {
        return None;
    }
    let old = old_content.as_bytes();
    let new = new_content.as_bytes();

    // Measured in bytes, not UTF-16 units. Both ends are then moved to a line boundary, which sits
    // right after an ASCII newline, so the cut is on a character boundary whichever unit counted.
    let max_head = old.len().min(new.len());
    let mut head = 0usize;
    while head < max_head && old[head] == new[head] {
        head += 1;
    }
    // Back up to just after the last newline so the pair starts on a line. (The Node code
    // searched backwards from `head - 1`, which for a head of 0 is index 0 and not "nowhere": a
    // file that began with a blank line lost its first character from the pair. Here a head of 0
    // stays 0.)
    head = old[..head]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at + 1);

    let max_tail = (old.len() - head).min(new.len() - head);
    let mut tail = 0usize;
    while tail < max_tail && old[old.len() - 1 - tail] == new[new.len() - 1 - tail] {
        tail += 1;
    }
    // Advance to the start of a line so the pair ends on a line boundary.
    let old_tail_start = old.len() - tail;
    let bounded_tail_start = old[old_tail_start.saturating_sub(1)..]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(old.len(), |at| old_tail_start.saturating_sub(1) + at + 1);
    tail = old.len() - head.max(bounded_tail_start);

    // `get` rather than a slice: the arguments above keep both cuts on character boundaries, but
    // a pair that could not be cut would otherwise be a panic in the middle of an approval.
    let old_text = old_content.get(head..old.len() - tail)?;
    let new_text = new_content.get(head..new.len() - tail)?;
    if old_text == new_text {
        return None;
    }

    Some(DifferencePair {
        old_text: old_text.to_owned(),
        new_text: new_text.to_owned(),
    })
}

/// Lines in `text`, counting the way [`AcceptedRange`] coordinates do.
fn line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.strip_suffix('\n').unwrap_or(text).split('\n').count()
}

#[cfg(test)]
mod tests {
    use super::super::hunks::compute_hunks;
    use super::*;
    use serde_json::json;

    fn preview(
        tool_name: &str,
        old_content: &str,
        new_content: &str,
        extra: Value,
    ) -> StoredPreview {
        let mut input = json!({ "file_path": "/tmp/target.ts" })
            .as_object()
            .cloned()
            .unwrap();
        input.extend(extra.as_object().cloned().unwrap_or_default());
        StoredPreview {
            file_path: "/tmp/target.ts".into(),
            old_content: old_content.into(),
            new_content: new_content.into(),
            hunks: compute_hunks(old_content, new_content).unwrap_or_default(),
            input,
            tool_name: tool_name.into(),
            session_id: None,
            control_request_id: None,
        }
    }

    fn before() -> String {
        (0..40)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    fn after() -> String {
        before()
            .replacen("line 2\n", "CHANGED 2\n", 1)
            .replacen("line 30\n", "CHANGED 30\n", 1)
    }

    // The two changed lines, as a review surface would report them (0-based, end-exclusive).
    const FIRST: AcceptedRange = AcceptedRange {
        old_start: 2,
        old_end: 3,
        new_start: 2,
        new_end: 3,
    };
    const SECOND: AcceptedRange = AcceptedRange {
        old_start: 30,
        old_end: 31,
        new_start: 30,
        new_end: 31,
    };

    fn text<'a>(input: &'a Map<String, Value>, key: &str) -> &'a str {
        input.get(key).and_then(Value::as_str).unwrap()
    }

    /// `before.replace(old_string, new_string)` of the amended input: what the CLI would write.
    fn applied(source: &str, input: &Map<String, Value>) -> String {
        source.replacen(text(input, "old_string"), text(input, "new_string"), 1)
    }

    mod partial {
        use super::*;

        #[test]
        fn leaves_a_full_acceptance_untouched() {
            // Claude's own proposal already says this; amending it would turn an Edit into a
            // synthesized one for no reason.
            let p = preview("Edit", &before(), &after(), json!({}));
            assert_eq!(build_partial_approval(&p, &[FIRST, SECOND], None), None);
        }

        #[test]
        fn keeps_an_edit_in_edit_shape() {
            let p = preview("Edit", &before(), &after(), json!({}));
            let amended = build_partial_approval(&p, &[FIRST], None).unwrap();
            assert!(amended.input.contains_key("old_string"));
            assert!(amended.input.contains_key("new_string"));
            assert!(!amended.input.contains_key("content"));
        }

        #[test]
        fn produces_an_old_string_that_actually_occurs_in_the_file() {
            // The CLI fails the edit outright otherwise - this is the invariant the whole
            // approach rests on.
            let p = preview("Edit", &before(), &after(), json!({}));
            for picked in [[FIRST], [SECOND]] {
                let amended = build_partial_approval(&p, &picked, None).unwrap();
                assert!(before().contains(text(&amended.input, "old_string")));
            }
        }

        #[test]
        fn applying_the_amended_edit_yields_exactly_the_accepted_subset() {
            let p = preview("Edit", &before(), &after(), json!({}));

            let first = build_partial_approval(&p, &[FIRST], None).unwrap();
            let after_first = applied(&before(), &first.input);
            assert!(after_first.contains("CHANGED 2\n"));
            assert!(!after_first.contains("CHANGED 30"));
            assert!(after_first.contains("line 30"));
            assert_eq!(after_first, first.content);

            let second = build_partial_approval(&p, &[SECOND], None).unwrap();
            let after_second = applied(&before(), &second.input);
            assert!(after_second.contains("CHANGED 30"));
            assert!(!after_second.contains("CHANGED 2\n"));
        }

        #[test]
        fn replaces_only_the_content_for_a_write_preserving_its_other_input() {
            let p = preview("Write", &before(), &after(), json!({ "content": after() }));
            let amended = build_partial_approval(&p, &[FIRST], None).unwrap();
            assert!(text(&amended.input, "content").contains("CHANGED 2"));
            assert!(!text(&amended.input, "content").contains("CHANGED 30"));
            assert_eq!(text(&amended.input, "file_path"), "/tmp/target.ts");
            // The key keeps the place it had in the CLI's own input.
            let keys: Vec<&String> = amended.input.keys().collect();
            assert_eq!(keys, ["file_path", "content"]);
        }

        #[test]
        fn rewrites_a_multi_edit_as_a_single_edit_of_the_kept_region() {
            // MultiEdit's own shape is a list of pairs; expressing "hunk 1 but not 2" as that
            // list would mean re-deriving each pair. One widened Edit says the same thing and
            // matches the file by construction.
            let p = preview("MultiEdit", &before(), &after(), json!({ "edits": [] }));
            let amended = build_partial_approval(&p, &[FIRST], None).unwrap();
            assert!(amended.input.contains_key("old_string"));
            assert!(before().contains(text(&amended.input, "old_string")));
            assert!(!amended.input.contains_key("edits"));
        }

        #[test]
        fn does_not_set_replace_all_so_only_the_intended_occurrence_changes() {
            let p = preview(
                "Edit",
                "dup\nkeep\ndup\n",
                "CHANGED\nkeep\ndup\n",
                json!({}),
            );
            let range = AcceptedRange {
                old_start: 0,
                old_end: 1,
                new_start: 0,
                new_end: 1,
            };
            // Either it declines, or it produces a pair applied exactly once.
            if let Some(amended) = build_partial_approval(&p, &[range], None) {
                assert_eq!(amended.input.get("replace_all"), Some(&json!(false)));
            }
        }

        #[test]
        fn has_nothing_to_amend_when_the_preview_found_no_hunks() {
            let p = preview("Edit", "same\n", "same\n", json!({}));
            assert_eq!(build_partial_approval(&p, &[], None), None);
        }

        #[test]
        fn the_amended_input_is_exactly_the_edit_the_cli_is_told_to_make() {
            // The wire shape, key by key: this is what ends up in `updatedInput`.
            let p = preview("Edit", "a\nb\nc\n", "A\nb\nc\n", json!({}));
            let range = AcceptedRange {
                old_start: 0,
                old_end: 1,
                new_start: 0,
                new_end: 1,
            };
            let amended = build_partial_approval(&p, &[range], Some("Z\nb\nc\n")).unwrap();
            assert_eq!(
                Value::Object(amended.input).to_string(),
                r#"{"file_path":"/tmp/target.ts","old_string":"a\n","new_string":"Z\n","replace_all":false}"#
            );
        }

        #[test]
        fn replaces_a_write_s_content_even_when_the_input_had_none() {
            let p = preview("Write", "a\nb\n", "A\nb\n", json!({}));
            let range = AcceptedRange {
                old_start: 0,
                old_end: 1,
                new_start: 0,
                new_end: 1,
            };
            let amended = build_partial_approval(&p, &[range], Some("Q\nb\n")).unwrap();
            assert_eq!(text(&amended.input, "content"), "Q\nb\n");
        }
    }

    mod edited {
        use super::*;

        fn typed() -> String {
            before().replacen("line 2\n", "TYPED BY HAND\n", 1)
        }

        #[test]
        fn writes_the_reviewer_text_rather_than_the_proposal() {
            let p = preview("Edit", &before(), &after(), json!({}));
            // Ranges still say "keep both proposed changes"; the edit overrides them.
            let amended = build_partial_approval(&p, &[FIRST, SECOND], Some(&typed())).unwrap();
            let result = applied(&before(), &amended.input);
            assert_eq!(result, typed());
            assert!(result.contains("TYPED BY HAND"));
            assert!(!result.contains("CHANGED 2\n"));
        }

        #[test]
        fn keeps_an_edited_edit_in_edit_shape() {
            let p = preview("Edit", &before(), &after(), json!({}));
            let amended = build_partial_approval(&p, &[FIRST], Some(&typed())).unwrap();
            assert!(amended.input.contains_key("old_string"));
            assert!(!amended.input.contains_key("content"));
            // The CLI matches old_string against the file, so it must occur verbatim.
            assert!(before().contains(text(&amended.input, "old_string")));
        }

        #[test]
        fn replaces_the_whole_file_for_a_write() {
            let p = preview("Write", &before(), &after(), json!({ "content": after() }));
            let amended = build_partial_approval(&p, &[FIRST], Some(&typed())).unwrap();
            assert_eq!(text(&amended.input, "content"), typed());
        }

        #[test]
        fn has_nothing_to_amend_when_the_edit_reproduces_the_proposal() {
            // Typing something and undoing it must not turn an untouched Edit into a synthesized
            // one.
            let p = preview("Edit", &before(), &after(), json!({}));
            assert_eq!(
                build_partial_approval(&p, &[FIRST, SECOND], Some(&after())),
                None
            );
        }

        #[test]
        fn accepts_an_edit_that_lands_on_lines_no_range_covers() {
            // Nothing was ticked, yet the reviewer wrote something. Rebuilding from the empty
            // range list would silently drop it.
            let p = preview("Edit", &before(), &after(), json!({}));
            let amended = build_partial_approval(&p, &[], Some(&typed())).unwrap();
            assert_eq!(applied(&before(), &amended.input), typed());
        }
    }

    mod edited_with_a_selection {
        use super::*;

        const OLD: &str = "a\nb\nc\nd\n";
        // Two separate changes: line 1 and line 3.
        const NEW: &str = "A\nb\nC\nd\n";

        fn write_preview() -> StoredPreview {
            preview("Write", OLD, NEW, json!({ "content": NEW }))
        }

        /// Keep only the first change (line 1), deny the second (line 3).
        const FIRST_ONLY: AcceptedRange = AcceptedRange {
            old_start: 0,
            old_end: 1,
            new_start: 0,
            new_end: 1,
        };

        #[test]
        fn honours_the_denial_while_taking_the_edit() {
            // The bug: the edited text was used wholesale, so a hunk the reviewer had denied got
            // written anyway - silently, with nothing on screen to say so.
            let result =
                build_partial_approval(&write_preview(), &[FIRST_ONLY], Some("EDITED\nb\nC\nd\n"));
            // Line 1 comes from the edit; line 3 stays as it is on disk.
            assert_eq!(result.unwrap().content, "EDITED\nb\nc\nd\n");
        }

        #[test]
        fn carries_the_resulting_file_not_just_the_amended_input() {
            // What Claude is told about is the result, and an Edit's input only carries the
            // region that changed.
            let p = preview("Edit", OLD, NEW, json!({}));
            let result = build_partial_approval(&p, &[FIRST_ONLY], Some("EDITED\nb\nC\nd\n"));
            assert_eq!(result.unwrap().content, "EDITED\nb\nc\nd\n");
        }

        #[test]
        fn falls_back_to_the_whole_edited_text_when_the_line_count_changed() {
            // Ranges address proposal line numbers; an added line moves every one of them, and
            // guessing where a boundary went is worse than taking the text.
            let with_extra_line = "A\nEXTRA\nb\nC\nd\n";
            let result =
                build_partial_approval(&write_preview(), &[FIRST_ONLY], Some(with_extra_line));
            assert_eq!(result.unwrap().content, with_extra_line);
        }

        #[test]
        fn still_applies_the_picking_when_nothing_was_typed() {
            let result = build_partial_approval(&write_preview(), &[FIRST_ONLY], None);
            assert_eq!(result.unwrap().content, "A\nb\nc\nd\n");
        }
    }

    mod narrowing {
        use super::*;

        fn pair(old: &str, new: &str) -> Option<(String, String)> {
            narrow_to_difference(old, new).map(|p| (p.old_text, p.new_text))
        }

        #[test]
        fn is_none_when_the_two_are_identical() {
            assert_eq!(pair("same\n", "same\n"), None);
        }

        #[test]
        fn trims_the_common_head_and_tail_to_whole_lines() {
            assert_eq!(
                pair("a\nbbb\nc\n", "a\nbXb\nc\n"),
                Some(("bbb\n".into(), "bXb\n".into()))
            );
        }

        #[test]
        fn a_change_on_the_first_line_starts_at_the_beginning() {
            assert_eq!(
                pair("hello world\nrest\n", "hullo world\nrest\n"),
                Some(("hello world\n".into(), "hullo world\n".into()))
            );
        }

        #[test]
        fn handles_a_pure_insertion_and_a_pure_deletion() {
            assert_eq!(
                pair("a\nb\n", "a\nmiddle\nb\n"),
                Some(("".into(), "middle\n".into()))
            );
            assert_eq!(
                pair("a\nmiddle\nb\n", "a\nb\n"),
                Some(("middle\n".into(), "".into()))
            );
        }

        #[test]
        fn handles_a_file_without_a_trailing_newline() {
            assert_eq!(pair("a\nb", "a\nB"), Some(("b".into(), "B".into())));
        }

        #[test]
        fn never_cuts_inside_a_multibyte_character() {
            // "é" and "è" share their first byte; the cut still lands on a line boundary.
            assert_eq!(
                pair("x\ncafé\ny\n", "x\ncafè\ny\n"),
                Some(("café\n".into(), "cafè\n".into()))
            );
            assert_eq!(
                pair("日本語\n", "日本人\n"),
                Some(("日本語\n".into(), "日本人\n".into()))
            );
        }

        #[test]
        fn the_pair_turns_the_old_text_into_the_new_one() {
            for (old, new) in [
                ("a\nb\nc\n", "a\nB\nc\n"),
                ("", "fresh\n"),
                ("gone\n", ""),
                ("one\ntwo\nthree", "one\n2\nthree"),
                ("\nfoo\n", "X\nfoo\n"),
            ] {
                let p = narrow_to_difference(old, new).unwrap();
                // Rebuilding from the head and tail around the pair gives the new text back.
                let at = old.find(&p.old_text).unwrap();
                let rebuilt = format!(
                    "{}{}{}",
                    &old[..at],
                    p.new_text,
                    &old[at + p.old_text.len()..]
                );
                assert_eq!(rebuilt, new, "{old:?} -> {new:?}");
            }
        }
    }
}
