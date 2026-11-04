//! Text for PowerShell, in one place for every route that writes a PowerShell string: the built-in
//! agent's command bootstrap, the formatter after an edit and the terminal the app opens.

/// The body of a PowerShell single-quoted string that reads back as `text`.
///
/// PowerShell ends a single-quoted string at any of its four typographic quotes as well as at the
/// plain one (`\u{2018}`, `\u{2019}`, `\u{201a}`, `\u{201b}`), and a doubled quote of either kind is
/// one quote inside the string. A folder is free to be named `a\u{2019}; calc; \u{2019}` and a
/// command to hold `user\u{2019}s fix`, so every one of them is doubled.
pub fn single_quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len());
    for ch in text.chars() {
        quoted.push(ch);
        if matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            quoted.push(ch);
        }
    }
    quoted
}

#[cfg(test)]
mod tests {
    use super::single_quoted;

    #[test]
    fn every_quote_powershell_ends_a_string_at_is_doubled() {
        assert_eq!(single_quoted("plain"), "plain");
        assert_eq!(single_quoted("it's"), "it''s");
        for quote in ['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
            assert_eq!(
                single_quoted(&format!("a{quote}b")),
                format!("a{quote}{quote}b")
            );
        }
        assert_eq!(
            single_quoted("\u{201c}\u{201d}"),
            "\u{201c}\u{201d}",
            "double quotes stay"
        );
    }
}
