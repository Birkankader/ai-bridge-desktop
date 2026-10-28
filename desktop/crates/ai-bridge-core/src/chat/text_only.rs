//! The `textOnlyModels` setting: models that do not read images.
//!
//! Ports `backend/src/core/features/text-only-models.ts` and its tests. A model without an image
//! encoder cannot use an image block, and the server in front of it usually fails the whole
//! request. The image then stays in the conversation, so every later turn fails the same way and
//! the chat looks dead. For these models a message's images go as a text description instead
//! (`image-summary.ts`, R3), and the computer-use screenshot tool answers in text.
//!
//! Entries are matched as [`crate::cli::model_list`] describes.

use crate::cli::model_list::{model_list_matches, valid_model_list, MAX_MODEL_LIST_ENTRIES};
use serde_json::Value;

pub const MAX_TEXT_ONLY_MODELS: usize = MAX_MODEL_LIST_ENTRIES;

pub fn valid_text_only_models(value: &Value) -> bool {
    valid_model_list(value)
}

/// Whether any of a model's names matches an entry of the `textOnlyModels` setting.
pub fn is_text_only_model(entries: &Value, model_names: &[&str]) -> bool {
    model_list_matches(entries, model_names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_an_id_without_regard_to_case() {
        assert!(is_text_only_model(
            &json!(["GLM-5.3-Flash"]),
            &["glm-5.3-flash"]
        ));
        assert!(!is_text_only_model(&json!(["glm-5.3-flash"]), &["glm-5.3"]));
    }

    #[test]
    fn treats_star_as_any_run_of_characters_and_nothing_else_as_special() {
        assert!(is_text_only_model(&json!(["glm-*"]), &["glm-5.3-flash"]));
        assert!(is_text_only_model(&json!(["*"]), &["default"]));
        // The dot is literal: "glm-5x3" is not "glm-5.3".
        assert!(!is_text_only_model(&json!(["glm-5.3"]), &["glm-5x3"]));
        assert!(is_text_only_model(&json!(["glm-[5]"]), &["glm-[5]"]));
    }

    #[test]
    fn matches_the_id_after_a_provider_prefix() {
        assert!(is_text_only_model(
            &json!(["glm-5.3-flash"]),
            &["office/glm-5.3-flash"]
        ));
        assert!(is_text_only_model(
            &json!(["office/*"]),
            &["office/glm-5.3-flash"]
        ));
    }

    #[test]
    fn is_off_for_an_empty_or_malformed_setting_or_no_model_names() {
        assert!(!is_text_only_model(&json!([]), &["glm"]));
        assert!(!is_text_only_model(&Value::Null, &["glm"]));
        assert!(!is_text_only_model(&json!("glm"), &["glm"]));
        assert!(!is_text_only_model(&json!(["*"]), &[]));
    }

    #[test]
    fn a_valid_list_is_non_empty_strings_up_to_the_cap() {
        assert!(valid_text_only_models(&json!(["glm-*"])));
        assert!(valid_text_only_models(&json!([])));
        assert!(!valid_text_only_models(&json!([" "])));
        assert!(!valid_text_only_models(&json!([1])));
        let too_many: Vec<&str> = vec!["m"; MAX_TEXT_ONLY_MODELS + 1];
        assert!(!valid_text_only_models(&json!(too_many)));
    }
}
