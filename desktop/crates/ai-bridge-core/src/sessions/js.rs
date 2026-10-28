//! JavaScript semantics the ported code leans on: what `String.prototype.trim` and `\s` count as
//! whitespace, what is "truthy", and what `.length` of a string measures.
//!
//! The Node code compared and measured transcript text with these rules, and transcripts hold
//! whatever the user typed, so the Rust port keeps the same answers instead of the nearest Rust
//! equivalent (`char::is_whitespace` counts U+0085 and not U+FEFF; JavaScript does the opposite).

use serde_json::Value;

/// `\s` / `String.prototype.trim`: the ECMAScript WhiteSpace and LineTerminator sets.
pub(crate) fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `text.trim()`
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `text.trimStart()`
pub(crate) fn js_trim_start(text: &str) -> &str {
    text.trim_start_matches(is_js_whitespace)
}

/// `text.length`: UTF-16 code units, which is what the Node byte budgets counted.
pub(crate) fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `Boolean(value)` for a value that may be absent (`undefined`).
pub(crate) fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `entry.<key>` when it is a string.
pub(crate) fn str_field<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

/// `entry.uuid` when it is a non-empty string (a uuid is the key of the parent/child chain).
pub(crate) fn uuid_of(entry: &Value) -> Option<&str> {
    str_field(entry, "uuid").filter(|uuid| !uuid.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn whitespace_follows_ecmascript_not_unicode_white_space() {
        assert!(is_js_whitespace('\u{FEFF}'));
        assert!(!is_js_whitespace('\u{85}'));
        assert!(is_js_whitespace('\u{A0}'));
        assert_eq!(js_trim("\u{FEFF} a b \u{3000}"), "a b");
        assert_eq!(js_trim_start("  \t x "), "x ");
    }

    #[test]
    fn length_counts_utf16_units() {
        assert_eq!(js_len("abc"), 3);
        assert_eq!(js_len("😀"), 2);
    }

    #[test]
    fn truthiness_matches_javascript() {
        assert!(!is_truthy(None));
        assert!(!is_truthy(Some(&json!(null))));
        assert!(!is_truthy(Some(&json!(false))));
        assert!(!is_truthy(Some(&json!(0))));
        assert!(!is_truthy(Some(&json!(""))));
        assert!(is_truthy(Some(&json!(true))));
        assert!(is_truthy(Some(&json!(2))));
        assert!(is_truthy(Some(&json!("x"))));
        assert!(is_truthy(Some(&json!([]))));
        assert!(is_truthy(Some(&json!({}))));
    }

    #[test]
    fn a_uuid_is_a_non_empty_string() {
        assert_eq!(uuid_of(&json!({ "uuid": "u1" })), Some("u1"));
        assert_eq!(uuid_of(&json!({ "uuid": "" })), None);
        assert_eq!(uuid_of(&json!({ "uuid": 4 })), None);
        assert_eq!(uuid_of(&json!(7)), None);
    }
}
