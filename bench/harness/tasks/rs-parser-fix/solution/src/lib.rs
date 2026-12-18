//! Parse `key=value` pairs separated by semicolons, such as `host=example.org; port=80;`.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// A segment has no `=`. Carries the 1-based position of the segment.
    MissingEquals(usize),
    /// A segment has nothing before its `=`. Carries the 1-based position of the segment.
    EmptyKey(usize),
    /// The same key appears twice. Carries the key.
    DuplicateKey(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::MissingEquals(n) => write!(f, "segment {n} has no '='"),
            ParseError::EmptyKey(n) => write!(f, "segment {n} has an empty key"),
            ParseError::DuplicateKey(key) => write!(f, "key '{key}' appears twice"),
        }
    }
}

/// Parse `input` into its pairs, in order.
///
/// - Segments are separated by `;`. Empty or whitespace-only segments (for example after a
///   trailing `;`) are skipped, but still count for the positions in errors.
/// - A segment is split at its **first** `=`: everything after it, other `=` signs included,
///   is the value.
/// - Keys and values are trimmed of surrounding whitespace. A value may be empty; a key may not.
/// - A key may appear only once.
pub fn parse(input: &str) -> Result<Vec<(String, String)>, ParseError> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (index, segment) in input.split(';').enumerate() {
        let position = index + 1;
        if segment.trim().is_empty() {
            continue;
        }
        let Some((key, value)) = segment.split_once('=') else {
            return Err(ParseError::MissingEquals(position));
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() {
            return Err(ParseError::EmptyKey(position));
        }
        if pairs.iter().any(|(k, _)| k == key) {
            return Err(ParseError::DuplicateKey(key.to_string()));
        }
        pairs.push((key.to_string(), value.to_string()));
    }
    Ok(pairs)
}

/// The value of `key` in `input`, or `None` when it is not there or `input` does not parse.
pub fn get(input: &str, key: &str) -> Option<String> {
    parse(input)
        .ok()?
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_pairs() {
        assert_eq!(
            parse("a=1;b=2").unwrap(),
            vec![("a".into(), "1".into()), ("b".into(), "2".into())]
        );
    }

    #[test]
    fn trailing_semicolon_and_spaces() {
        assert_eq!(
            parse(" host = example.org ; port=80; ").unwrap(),
            vec![("host".into(), "example.org".into()), ("port".into(), "80".into())]
        );
    }

    #[test]
    fn errors() {
        assert_eq!(parse("a=1;b"), Err(ParseError::MissingEquals(2)));
        assert_eq!(parse("=x"), Err(ParseError::EmptyKey(1)));
        assert_eq!(parse("a=1;a=2"), Err(ParseError::DuplicateKey("a".into())));
    }
}
