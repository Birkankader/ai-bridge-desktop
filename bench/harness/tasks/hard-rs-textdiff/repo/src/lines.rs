//! Splitting a text into lines, and joining lines back into a text.

/// One line of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Line<'a> {
    /// The line without its `\n` (a `\r` before the `\n` stays in it).
    pub text: &'a str,
    /// Whether a `\n` ends the line. Only the last line of a text can lack one.
    pub newline: bool,
}

/// The lines of `text`. An empty text has none.
pub fn split_lines(text: &str) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(end) => {
                lines.push(Line { text: &rest[..end], newline: true });
                rest = &rest[end + 1..];
            }
            None => {
                lines.push(Line { text: rest, newline: false });
                rest = "";
            }
        }
    }
    lines
}

/// The text of `lines`: each line followed by its `\n`, if it has one.
pub fn join_lines(lines: &[Line<'_>]) -> String {
    let mut text = String::with_capacity(lines.iter().map(|line| line.text.len() + 1).sum());
    for line in lines {
        text.push_str(line.text);
        if line.newline {
            text.push('\n');
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_a_missing_final_newline() {
        assert_eq!(split_lines(""), vec![]);
        assert_eq!(
            split_lines("a\n\nb"),
            vec![
                Line { text: "a", newline: true },
                Line { text: "", newline: true },
                Line { text: "b", newline: false },
            ]
        );
        assert_eq!(split_lines("x\r\n"), vec![Line { text: "x\r", newline: true }]);
    }

    #[test]
    fn join_is_the_inverse_of_split() {
        for text in ["", "\n", "a", "a\n", "a\nb", "a\nb\n", "\n\nx\r\n", "ü\nö"] {
            assert_eq!(join_lines(&split_lines(text)), text);
        }
    }
}
