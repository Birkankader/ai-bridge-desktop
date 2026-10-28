//! Session-scoped permission rules, as the CLI's permission protocol expresses them.
//!
//! Ports `backend/src/shared/permission-rules.ts` (the part the backend uses) and its tests.
//!
//! "Yes, allow all edits this session" used to be kept on the webview's side, which silently
//! auto-answered later prompts for one tool name. The CLI kept asking (the question was hidden, not
//! answered), the memory died with the render, and it covered one tool name while Claude edits
//! files through several (#393). `updatedPermissions` on the allow branch is the documented way to
//! say the same thing to the CLI itself.

use serde_json::{json, Value};

/// The tools Claude writes files with.
///
/// One list, used by everything that has to reason about "an edit": the reload after a write and
/// the session rule below. Two copies drifted apart once already, and a tool missing from one of
/// them is invisible until a user hits exactly that tool.
pub const FILE_EDIT_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// The rules to send when the user answers "yes, and stop asking this session": the `updatedPermissions`
/// array of an allow response.
///
/// An edit tool grants the whole edit family rather than just itself, because the user answering the
/// question is not choosing between `Edit` and `Write` - they are saying they do not want to be asked
/// about edits again, and Claude picks among those tools on its own.
///
/// Every other tool grants only itself. "Allow all commands this session" is a far larger thing to
/// hand over than "allow all edits", and widening it to neighbours nobody named would give away
/// more than the label promises.
pub fn build_session_permission_update(tool_name: &str) -> Value {
    let rules: Vec<Value> = if FILE_EDIT_TOOLS.contains(&tool_name) {
        FILE_EDIT_TOOLS
            .iter()
            .map(|name| json!({ "toolName": name }))
            .collect()
    } else {
        vec![json!({ "toolName": tool_name })]
    };
    json!([{
        "type": "addRules",
        "rules": rules,
        "behavior": "allow",
        // `session` lasts for this CLI run and is written to no settings file.
        "destination": "session"
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn granted(update: &Value) -> Vec<String> {
        update[0]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| rule["toolName"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn grants_the_whole_edit_family_when_an_edit_tool_asked() {
        for tool in FILE_EDIT_TOOLS {
            let mut names = granted(&build_session_permission_update(tool));
            names.sort();
            let mut expected: Vec<String> = FILE_EDIT_TOOLS.iter().map(|t| t.to_string()).collect();
            expected.sort();
            assert_eq!(names, expected, "{tool}");
        }
    }

    #[test]
    fn grants_only_the_tool_that_asked_for_everything_else() {
        assert_eq!(
            build_session_permission_update("Bash")[0]["rules"],
            json!([{ "toolName": "Bash" }])
        );
    }

    #[test]
    fn does_not_widen_bash_into_the_edit_family() {
        // "Allow all commands this session" is a far larger thing to hand over than "allow all
        // edits", so it must never pick up neighbours nobody named.
        let names = granted(&build_session_permission_update("Bash"));
        for edit_tool in FILE_EDIT_TOOLS {
            assert!(!names.contains(&edit_tool.to_owned()));
        }
    }

    #[test]
    fn scopes_the_rule_to_the_session_not_to_any_settings_file() {
        // `session` is what the label promises. A settings destination would outlive the session
        // and change the user's project on their behalf.
        let update = build_session_permission_update("Edit");
        assert_eq!(update[0]["destination"], "session");
        assert_eq!(update[0]["type"], "addRules");
        assert_eq!(update[0]["behavior"], "allow");
    }

    #[test]
    fn carries_mcp_tool_names_through_untouched() {
        assert_eq!(
            build_session_permission_update("mcp__playwright__click")[0]["rules"],
            json!([{ "toolName": "mcp__playwright__click" }])
        );
    }

    #[test]
    fn serializes_in_the_order_the_cli_reads() {
        assert_eq!(
            build_session_permission_update("Bash").to_string(),
            r#"[{"type":"addRules","rules":[{"toolName":"Bash"}],"behavior":"allow","destination":"session"}]"#
        );
    }
}
