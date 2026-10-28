//! Turn a file-editing tool call into the content that file would have if the user approved it, so
//! the review can show a diff BEFORE anything is written.
//!
//! Ports `backend/src/core/features/proposedEdit.ts` and its tests.
//!
//! The CLI hands us the tool's own input verbatim (`old_string`/`new_string` for Edit, `content`
//! for Write, a list of edits for MultiEdit). Applying them here mirrors what the CLI would do on
//! approval - the point is to preview it, not to write it, so nothing in this module touches the
//! disk.

use serde_json::{Map, Value};

/// Tools whose input describes a file write we can preview. (`NotebookEdit` is not one of them: a
/// cell edit has no old/new string to apply, in Node either.)
pub const FILE_EDITING_TOOLS: [&str; 3] = ["Edit", "Write", "MultiEdit"];

pub fn is_file_editing_tool(tool_name: &str) -> bool {
    FILE_EDITING_TOOLS.contains(&tool_name)
}

/// The single edit shape shared by Edit and by each entry of MultiEdit.
#[derive(Debug, Clone, Copy, Default)]
pub struct EditOperation<'a> {
    pub old_string: Option<&'a str>,
    pub new_string: Option<&'a str>,
    pub replace_all: bool,
}

impl<'a> EditOperation<'a> {
    /// The operation a tool input (or one `edits` entry) describes. A field that is not a string
    /// reads as absent, as `typeof x === 'string'` did.
    pub fn of(input: &'a Map<String, Value>) -> Self {
        Self {
            old_string: input.get("old_string").and_then(Value::as_str),
            new_string: input.get("new_string").and_then(Value::as_str),
            replace_all: input.get("replace_all") == Some(&Value::Bool(true)),
        }
    }
}

/// Apply one Edit operation the way the CLI does: replace the first occurrence, or every
/// occurrence when `replace_all` is set.
///
/// `None` when `old_string` is not present in the source - the same condition the CLI itself
/// treats as a failed edit. Callers surface that as "no preview" rather than guessing at a result
/// that would not match reality.
pub fn apply_edit_operation(source: &str, edit: EditOperation<'_>) -> Option<String> {
    let old_string = edit.old_string.unwrap_or("");
    let new_string = edit.new_string.unwrap_or("");

    // An empty old_string means "insert at the start" for the CLI's Edit tool only when the file
    // is empty; anywhere else it is ambiguous, so decline.
    if old_string.is_empty() {
        return source.is_empty().then(|| new_string.to_owned());
    }
    let at = source.find(old_string)?;

    if edit.replace_all {
        return Some(source.replace(old_string, new_string));
    }
    let mut result = String::with_capacity(source.len() + new_string.len());
    result.push_str(&source[..at]);
    result.push_str(new_string);
    result.push_str(&source[at + old_string.len()..]);
    Some(result)
}

/// The content `file_path` would hold if this tool call were approved.
///
/// `original_content` is `None` for a file that does not exist yet (Write creating one), which is
/// why it is separate from the empty-file case: an empty existing file and a missing file differ
/// for Edit, though not for Write.
///
/// `None` when the call cannot be previewed faithfully - an unknown tool, a malformed input, or an
/// Edit whose `old_string` is absent. `None` means "show no diff", never "show an empty diff",
/// because a wrong preview is worse than none when the user is about to approve on the strength
/// of it.
pub fn compute_proposed_content(
    tool_name: &str,
    input: &Map<String, Value>,
    original_content: Option<&str>,
) -> Option<String> {
    match tool_name {
        "Write" => input
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_owned),
        "Edit" => apply_edit_operation(original_content?, EditOperation::of(input)),
        "MultiEdit" => {
            let original = original_content?;
            let edits = input.get("edits").and_then(Value::as_array)?;
            if edits.is_empty() {
                return None;
            }
            // Each edit sees the result of the previous one, matching the CLI's sequential
            // application - an edit that depends on an earlier one would otherwise look like it
            // failed.
            let mut content = original.to_owned();
            for edit in edits {
                content = match edit {
                    Value::Object(fields) => {
                        apply_edit_operation(&content, EditOperation::of(fields))?
                    }
                    // An array is an object to JavaScript, one with none of the edit's fields.
                    Value::Array(_) => apply_edit_operation(&content, EditOperation::default())?,
                    _ => return None,
                };
            }
            Some(content)
        }
        _ => None,
    }
}

/// The file a file-editing tool call targets, or `None` when it names none.
pub fn extract_file_path(input: &Map<String, Value>) -> Option<&str> {
    // `input.file_path ?? input.path`: only null/absent falls through to `path`.
    let path = match input.get("file_path") {
        None | Some(Value::Null) => input.get("path"),
        other => other,
    };
    path.and_then(Value::as_str).filter(|path| !path.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn edit<'a>(old: &'a str, new: &'a str, replace_all: bool) -> EditOperation<'a> {
        EditOperation {
            old_string: Some(old),
            new_string: Some(new),
            replace_all,
        }
    }

    mod tools {
        use super::*;

        #[test]
        fn accepts_the_tools_that_describe_a_file_write() {
            assert!(is_file_editing_tool("Edit"));
            assert!(is_file_editing_tool("Write"));
            assert!(is_file_editing_tool("MultiEdit"));
        }

        #[test]
        fn rejects_everything_else() {
            assert!(!is_file_editing_tool("Bash"));
            assert!(!is_file_editing_tool("Read"));
            assert!(!is_file_editing_tool(""));
            assert!(!is_file_editing_tool("NotebookEdit"));
        }
    }

    mod operation {
        use super::*;

        #[test]
        fn replaces_the_first_occurrence_only() {
            assert_eq!(
                apply_edit_operation("a b a", edit("a", "X", false)).unwrap(),
                "X b a"
            );
        }

        #[test]
        fn replaces_every_occurrence_when_replace_all_is_set() {
            assert_eq!(
                apply_edit_operation("a b a", edit("a", "X", true)).unwrap(),
                "X b X"
            );
        }

        #[test]
        fn declines_when_old_string_is_absent_from_the_source() {
            // The CLI treats this as a failed edit; previewing a no-op would tell the user their
            // change is empty when in fact it will error.
            assert_eq!(
                apply_edit_operation("hello", edit("nope", "X", false)),
                None
            );
        }

        #[test]
        fn treats_an_empty_old_string_as_an_insert_only_for_an_empty_file() {
            assert_eq!(
                apply_edit_operation("", edit("", "seed", false)).unwrap(),
                "seed"
            );
            assert_eq!(
                apply_edit_operation("existing", edit("", "seed", false)),
                None
            );
        }

        #[test]
        fn handles_a_deletion() {
            assert_eq!(
                apply_edit_operation("keep drop", edit(" drop", "", false)).unwrap(),
                "keep"
            );
        }

        #[test]
        fn does_not_treat_old_string_as_a_regular_expression() {
            // A literal replace is what the CLI does; regex semantics would corrupt any edit
            // containing '.', '$' or brackets.
            assert_eq!(
                apply_edit_operation("a.c abc", edit("a.c", "X", false)).unwrap(),
                "X abc"
            );
        }

        #[test]
        fn reads_a_field_that_is_not_a_string_as_absent() {
            let op = input(json!({ "old_string": 5, "new_string": ["x"], "replace_all": "true" }));
            let op = EditOperation::of(&op);
            assert_eq!(
                (op.old_string, op.new_string, op.replace_all),
                (None, None, false)
            );
        }

        #[test]
        fn replaces_around_multibyte_text() {
            assert_eq!(
                apply_edit_operation("héllo wörld", edit("wörld", "there", false)).unwrap(),
                "héllo there"
            );
        }
    }

    mod proposed {
        use super::*;

        #[test]
        fn write_returns_its_content_even_for_a_file_that_does_not_exist_yet() {
            assert_eq!(
                compute_proposed_content("Write", &input(json!({ "content": "fresh" })), None)
                    .unwrap(),
                "fresh"
            );
            assert_eq!(
                compute_proposed_content(
                    "Write",
                    &input(json!({ "content": "over" })),
                    Some("old")
                )
                .unwrap(),
                "over"
            );
        }

        #[test]
        fn write_with_no_string_content_has_nothing_to_preview() {
            assert_eq!(
                compute_proposed_content("Write", &input(json!({})), None),
                None
            );
        }

        #[test]
        fn edit_applies_against_the_original() {
            let input = input(json!({ "old_string": "one", "new_string": "two" }));
            assert_eq!(
                compute_proposed_content("Edit", &input, Some("one three")).unwrap(),
                "two three"
            );
        }

        #[test]
        fn edit_on_a_missing_file_cannot_be_previewed() {
            // Distinct from an empty file: there is no original to edit at all.
            let input = input(json!({ "old_string": "a", "new_string": "b" }));
            assert_eq!(compute_proposed_content("Edit", &input, None), None);
        }

        #[test]
        fn multi_edit_applies_edits_in_order_each_seeing_the_previous_result() {
            let input = input(json!({ "edits": [
                { "old_string": "a", "new_string": "b" },
                { "old_string": "b", "new_string": "c" }
            ] }));
            assert_eq!(
                compute_proposed_content("MultiEdit", &input, Some("a")).unwrap(),
                "c"
            );
        }

        #[test]
        fn multi_edit_gives_up_entirely_when_one_edit_does_not_apply() {
            // A partial preview would show a file state that never exists.
            let input = input(json!({ "edits": [
                { "old_string": "a", "new_string": "b" },
                { "old_string": "zzz", "new_string": "c" }
            ] }));
            assert_eq!(
                compute_proposed_content("MultiEdit", &input, Some("a")),
                None
            );
        }

        #[test]
        fn multi_edit_with_no_edits_has_nothing_to_preview() {
            assert_eq!(
                compute_proposed_content("MultiEdit", &input(json!({ "edits": [] })), Some("x")),
                None
            );
            assert_eq!(
                compute_proposed_content("MultiEdit", &input(json!({})), Some("x")),
                None
            );
        }

        #[test]
        fn multi_edit_gives_up_on_an_entry_that_is_not_an_object() {
            let input = input(json!({ "edits": [null] }));
            assert_eq!(
                compute_proposed_content("MultiEdit", &input, Some("x")),
                None
            );
        }

        #[test]
        fn an_unknown_tool_is_never_previewed() {
            let input = input(json!({ "command": "rm -rf /" }));
            assert_eq!(compute_proposed_content("Bash", &input, Some("x")), None);
        }
    }

    mod path {
        use super::*;

        #[test]
        fn reads_file_path_falling_back_to_path() {
            assert_eq!(
                extract_file_path(&input(json!({ "file_path": "/a.ts" }))),
                Some("/a.ts")
            );
            assert_eq!(
                extract_file_path(&input(json!({ "path": "/b.ts" }))),
                Some("/b.ts")
            );
            assert_eq!(
                extract_file_path(&input(json!({ "file_path": null, "path": "/b.ts" }))),
                Some("/b.ts")
            );
        }

        #[test]
        fn returns_none_when_there_is_no_usable_path() {
            assert_eq!(extract_file_path(&input(json!({}))), None);
            assert_eq!(extract_file_path(&input(json!({ "file_path": "" }))), None);
            // Some MCP tools reuse `path` for a non-string; it must not crash here.
            assert_eq!(
                extract_file_path(&input(json!({ "path": ["a", "b"] }))),
                None
            );
            // An empty `file_path` is a value, not an absence: it does not fall through.
            assert_eq!(
                extract_file_path(&input(json!({ "file_path": "", "path": "/b.ts" }))),
                None
            );
        }
    }
}
