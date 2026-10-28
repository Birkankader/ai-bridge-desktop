//! A setting that lists model ids: `textOnlyModels`, `chatCompletionsImageModels`.
//!
//! Ports `backend/src/core/features/model-list.ts`. Each entry is a model id, matched without
//! regard to case, where `*` stands for any run of characters: `glm-5.3-flash`, `glm-*`, or `*`
//! for every model. An entry also matches the id after a provider prefix, so `glm-5.3-flash`
//! covers `office/glm-5.3-flash` the way an ACP harness names it.

use serde_json::Value;

pub const MAX_MODEL_LIST_ENTRIES: usize = 50;
const MAX_ENTRY_CHARS: usize = 200;

/// A list of at most 50 non-blank model ids of at most 200 characters.
pub fn valid_model_list(value: &Value) -> bool {
    let Some(entries) = value.as_array() else {
        return false;
    };
    entries.len() <= MAX_MODEL_LIST_ENTRIES
        && entries.iter().all(|entry| {
            entry
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= MAX_ENTRY_CHARS)
        })
}

/// `*` matches any run of characters (including none); everything else matches itself.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let first = parts[0];
    let last = parts[parts.len() - 1];
    if !text.starts_with(first) {
        return false;
    }
    let mut rest = &text[first.len()..];
    for middle in &parts[1..parts.len() - 1] {
        match rest.find(middle) {
            Some(at) => rest = &rest[at + middle.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// Whether any of a model's names matches an entry of the list. An invalid or empty list matches
/// nothing.
pub fn model_list_matches(entries: &Value, model_names: &[&str]) -> bool {
    if !valid_model_list(entries) {
        return false;
    }
    let patterns: Vec<String> = entries
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|entry| entry.trim().to_lowercase())
        .collect();
    if patterns.is_empty() {
        return false;
    }
    model_names.iter().any(|name| {
        let lower = name.to_lowercase();
        let tail = lower.rsplit('/').next().unwrap_or(&lower);
        patterns
            .iter()
            .any(|pattern| glob_matches(pattern, &lower) || glob_matches(pattern, tail))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_exact_entry_matches_case_insensitively() {
        assert!(model_list_matches(
            &json!(["GLM-5.3-Flash"]),
            &["glm-5.3-flash"]
        ));
        assert!(model_list_matches(
            &json!(["glm-5.3-flash"]),
            &["GLM-5.3-FLASH"]
        ));
        assert!(!model_list_matches(
            &json!(["glm-5.3-flash"]),
            &["glm-5.3-flash-low"]
        ));
    }

    #[test]
    fn a_star_stands_for_any_run_of_characters() {
        assert!(model_list_matches(&json!(["glm-*"]), &["glm-5.3-flash"]));
        assert!(model_list_matches(&json!(["glm-*"]), &["glm-"]));
        assert!(model_list_matches(&json!(["*"]), &["anything/at-all"]));
        assert!(model_list_matches(
            &json!(["*-flash-*"]),
            &["glm-flash-low"]
        ));
        assert!(!model_list_matches(&json!(["*-flash-*"]), &["glm-flash"]));
        assert!(!model_list_matches(&json!(["glm-*"]), &["claude-opus"]));
    }

    #[test]
    fn other_regex_characters_in_an_entry_are_literal() {
        assert!(model_list_matches(&json!(["a.b+c"]), &["a.b+c"]));
        assert!(!model_list_matches(&json!(["a.b+c"]), &["aXb+c"]));
        assert!(!model_list_matches(&json!(["(x)"]), &["x"]));
    }

    #[test]
    fn an_entry_also_matches_the_id_after_a_provider_prefix() {
        assert!(model_list_matches(
            &json!(["glm-5.3-flash"]),
            &["office/glm-5.3-flash"]
        ));
        assert!(model_list_matches(
            &json!(["office/glm-*"]),
            &["office/glm-5"]
        ));
    }

    #[test]
    fn any_of_a_models_names_may_match() {
        assert!(model_list_matches(
            &json!(["sonnet"]),
            &["claude-sonnet-5", "sonnet"]
        ));
    }

    #[test]
    fn an_invalid_or_empty_list_matches_nothing() {
        assert!(!model_list_matches(&json!([]), &["x"]));
        assert!(!model_list_matches(&json!("glm-*"), &["glm-1"]));
        assert!(!model_list_matches(&json!([""]), &[""]));
        assert!(!model_list_matches(&json!([1]), &["1"]));
        assert!(!model_list_matches(&Value::Null, &["x"]));
    }

    #[test]
    fn validity_caps_the_count_and_the_length_and_rejects_blank_entries() {
        assert!(valid_model_list(&json!(["a", "b"])));
        assert!(valid_model_list(&json!([])));
        assert!(!valid_model_list(&json!(["a", "  "])));
        assert!(!valid_model_list(&json!(["a", 3])));
        assert!(!valid_model_list(&json!({})));
        let fifty: Vec<String> = (0..50).map(|i| format!("m{i}")).collect();
        assert!(valid_model_list(&json!(fifty)));
        let fifty_one: Vec<String> = (0..51).map(|i| format!("m{i}")).collect();
        assert!(!valid_model_list(&json!(fifty_one)));
        assert!(valid_model_list(&json!(["x".repeat(200)])));
        assert!(!valid_model_list(&json!(["x".repeat(201)])));
    }
}
