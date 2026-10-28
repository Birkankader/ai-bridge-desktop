//! JavaScript's number and string rules where the Node servers' text depends on them.
//!
//! The tools' answers are read by a model and compared by tests character for character, so a number
//! such as `1.5` or a cut string has to come out as it did from the Node code.

pub use ai_bridge_core::images::summary::{js_round, slice_utf16};

/// `String(number)`: no exponent for the sizes these tools print, `0` for negative zero.
pub fn js_num(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else if value.is_nan() {
        "NaN".to_string()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        format!("{value}")
    }
}

/// `number.toFixed(digits)`. Rust rounds an exact tie to even where JavaScript takes the larger value
/// (`0.125.toFixed(2)` is `"0.13"`), so a tie is nudged up by one step first. A negative number keeps
/// its sign even when it rounds to zero, as in JavaScript; negative zero does not.
pub fn to_fixed(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return format!("{:.digits$}", 0.0);
    }
    if !value.is_finite() {
        return js_num(value);
    }
    let magnitude = value.abs();
    let scaled_fraction = format!("{magnitude:.60}");
    let nudge = match scaled_fraction.split_once('.') {
        Some((_, fraction)) if fraction.len() > digits => {
            let rest = &fraction[digits..];
            rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0')
        }
        _ => false,
    };
    let rounded = if nudge {
        f64::from_bits(magnitude.to_bits() + 1)
    } else {
        magnitude
    };
    let text = format!("{rounded:.digits$}");
    if value < 0.0 {
        format!("-{text}")
    } else {
        text
    }
}

/// `text.length` in JavaScript: UTF-16 units.
pub fn utf16_len(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.encode_utf16().count()
    }
}

/// `text.length > max ? `${text.slice(0, max)}…` : text`.
pub fn clip(text: &str, max: usize) -> String {
    if utf16_len(text) > max {
        format!("{}…", slice_utf16(text, max))
    } else {
        text.to_string()
    }
}

/// `JSON.stringify(text)` for a string.
pub fn json_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_numbers_as_javascript_does() {
        assert_eq!(js_num(12.0), "12");
        assert_eq!(js_num(12.3), "12.3");
        assert_eq!(js_num(-0.0), "0");
        assert_eq!(js_num(0.1), "0.1");
        assert_eq!(js_num(-4.0), "-4");
    }

    #[test]
    fn to_fixed_rounds_a_tie_up_like_javascript() {
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(0.25, 1), "0.3");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(1.005, 2), "1.00"); // not a tie in binary: 1.00499999999999989...
        assert_eq!(to_fixed(1.5, 3), "1.500");
        assert_eq!(to_fixed(-0.04, 1), "-0.0");
        assert_eq!(to_fixed(-0.0, 3), "0.000");
        assert_eq!(to_fixed(-0.125, 2), "-0.13");
        assert_eq!(to_fixed(0.4000000059604645, 3), "0.400");
    }

    #[test]
    fn clips_by_utf16_units_and_quotes_like_json_stringify() {
        assert_eq!(clip("abcdef", 4), "abcd…");
        assert_eq!(clip("abcd", 4), "abcd");
        assert_eq!(json_string("a\"b\n"), "\"a\\\"b\\n\"");
        assert_eq!(utf16_len("a\u{1F600}"), 3);
    }
}
