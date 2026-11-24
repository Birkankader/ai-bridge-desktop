//! A second look for an `edit_file` whose `old_string` matches nowhere exactly.
//!
//! The commonest miss is whitespace: a model copies a block with its trailing spaces dropped, or
//! with the indentation it would write rather than the file's. Retrying costs a request and often
//! misses the same way. So when the exact text is not in the file, the block is looked for line by
//! line, first ignoring trailing whitespace, then ignoring indentation that differs by the same
//! amount on every line. That amount is then added to or taken from `new_string`, so the lines keep
//! their places relative to each other, which is what matters in Python or YAML. Only one place in
//! the file may match; two or more, and the edit is refused as before. Whole lines only: a piece of
//! a line still has to match exactly. Nothing else is guessed, quotes and dashes included. The
//! result says how it matched, and the approval card shows the real change.

/// What a loose match found: the bytes to replace and what goes there.
pub(super) struct Loose {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub how: String,
    /// The lines of the file the block matched, from 1.
    pub first_line: usize,
    pub last_line: usize,
}

/// A block longer than this is not looked for loosely.
const MAX_LINES: usize = 400;

struct Line<'a> {
    start: usize,
    /// The line without its `\n` and `\r`.
    content: &'a str,
    /// Where the next line starts, or the end of the text.
    next: usize,
    terminated: bool,
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut out = vec![];
    let mut start = 0;
    for piece in text.split_inclusive('\n') {
        let terminated = piece.ends_with('\n');
        let content = piece.trim_end_matches('\n').trim_end_matches('\r');
        out.push(Line {
            start,
            content,
            next: start + piece.len(),
            terminated,
        });
        start += piece.len();
    }
    out
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// How the indentation of a block differs from the file's: the same text added to every line, or
/// taken from every line.
#[derive(Clone, Copy, PartialEq)]
enum Shift<'a> {
    Add(&'a str),
    Remove(&'a str),
}

/// The one shift that makes every non-blank line of `old` the file's, if there is one.
fn shift<'a>(file: &[Line<'a>], old: &[&'a str]) -> Option<Shift<'a>> {
    let mut found: Option<Shift> = None;
    for (line, old) in file.iter().zip(old) {
        if old.trim().is_empty() {
            continue;
        }
        let (have, want) = (indent(line.content), indent(old));
        let this = if let Some(extra) = have.strip_suffix(want) {
            Shift::Add(extra)
        } else if let Some(extra) = want.strip_suffix(have) {
            Shift::Remove(extra)
        } else {
            return None;
        };
        match found {
            None => found = Some(this),
            Some(earlier) if earlier == this => {}
            Some(_) => return None,
        }
    }
    found
}

fn describe(shift: Shift<'_>) -> String {
    let amount = |text: &str| {
        let tabs = text.chars().filter(|c| *c == '\t').count();
        let spaces = text.chars().count() - tabs;
        match (spaces, tabs) {
            (spaces, 0) => format!("{spaces} space(s)"),
            (0, tabs) => format!("{tabs} tab(s)"),
            (spaces, tabs) => format!("{spaces} space(s) and {tabs} tab(s)"),
        }
    };
    match shift {
        Shift::Add(extra) => format!(
            "ignoring indentation: the file's lines are indented {} more than old_string, so new_string was indented that much more",
            amount(extra)
        ),
        Shift::Remove(extra) => format!(
            "ignoring indentation: the file's lines are indented {} less than old_string, so new_string was indented that much less",
            amount(extra)
        ),
    }
}

/// The one place `old` matches `text` loosely, and `new` fitted to it; `None` when no place or more
/// than one does, or `new` cannot be fitted. `old` and `new` already have the file's line endings
/// (`files::newlines`), so they say which one it is.
pub(super) fn find(text: &str, old: &str, new: &str) -> Option<Loose> {
    let newline = if old.contains("\r\n") || new.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    // A block that ends with its newline replaces whole lines, newline and all; with an empty
    // `new_string` it removes them. Otherwise `new_string` must end with its newline too, or the
    // edit would join the next line to it.
    let (old_body, whole) = match old.strip_suffix(newline) {
        Some(old_body) => (old_body, true),
        None => (old, false),
    };
    let new_body = match (whole, new.strip_suffix(newline)) {
        (true, _) if new.is_empty() => None,
        (true, None) => return None,
        (true, Some(body)) => Some(body),
        (false, _) => Some(new),
    };
    let old_lines = old_body.split(newline).collect::<Vec<_>>();
    if old_lines.len() > MAX_LINES || old_lines.iter().all(|line| line.trim().is_empty()) {
        return None;
    }
    let file = lines(text);
    let last_start = file.len().checked_sub(old_lines.len())?;
    // Level 0 ignores whitespace at the ends of lines, level 1 indentation as well.
    let fits = |level: usize, at: usize| {
        let block = &file[at..at + old_lines.len()];
        let same = block.iter().zip(&old_lines).all(|(line, old)| match level {
            0 => line.content.trim_end() == old.trim_end(),
            _ => line.content.trim() == old.trim(),
        });
        same && (level == 0 || shift(block, &old_lines).is_some())
    };
    let mut found = None;
    for level in 0..2 {
        let places = (0..=last_start)
            .filter(|at| fits(level, *at))
            .take(2)
            .collect::<Vec<_>>();
        match places.as_slice() {
            [] => continue,
            [at] => {
                found = Some((level, *at));
                break;
            }
            _ => return None,
        }
    }
    let (level, at) = found?;
    let block = &file[at..at + old_lines.len()];
    let last = block.last()?;
    let (replacement, how) = if level == 0 {
        (
            new_body.map(str::to_owned),
            "ignoring whitespace at the ends of lines".to_owned(),
        )
    } else {
        let shift = shift(block, &old_lines)?;
        let fitted = match new_body {
            Some(body) => Some(
                body.split(newline)
                    .map(|line| match shift {
                        _ if line.trim().is_empty() => Some(line.to_owned()),
                        Shift::Add(extra) => Some(format!("{extra}{line}")),
                        Shift::Remove(extra) => line.strip_prefix(extra).map(str::to_owned),
                    })
                    .collect::<Option<Vec<_>>>()?
                    .join(newline),
            ),
            None => None,
        };
        (fitted, describe(shift))
    };
    let (end, replacement) = match (whole, replacement) {
        (true, _) if !last.terminated => return None,
        (true, Some(replacement)) => (last.next, format!("{replacement}{newline}")),
        (true, None) => (last.next, String::new()),
        (false, replacement) => (
            last.start + last.content.len(),
            replacement.unwrap_or_default(),
        ),
    };
    Some(Loose {
        start: block[0].start,
        end,
        replacement,
        how,
        first_line: at + 1,
        last_line: at + old_lines.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, old: &str, new: &str) -> Option<(String, String)> {
        let loose = find(text, old, new)?;
        Some((
            format!(
                "{}{}{}",
                &text[..loose.start],
                loose.replacement,
                &text[loose.end..]
            ),
            loose.how,
        ))
    }

    #[test]
    fn trailing_whitespace_in_the_file_does_not_stop_the_edit() {
        let text = "fn a() {   \n    one();  \n}\n";
        let (after, how) =
            apply(text, "fn a() {\n    one();\n}", "fn a() {\n    two();\n}").unwrap();
        assert_eq!(after, "fn a() {\n    two();\n}\n");
        assert_eq!(how, "ignoring whitespace at the ends of lines");
    }

    #[test]
    fn a_block_indented_differently_is_found_and_new_string_follows_the_file() {
        let text = "class A:\n    def a(self):\n        if x:\n            return 1\n";
        // The model wrote the method as if it were at the top level.
        let old = "def a(self):\n    if x:\n        return 1";
        let new = "def a(self):\n    if x:\n        return 2\n    return 0";
        let (after, how) = apply(text, old, new).unwrap();
        assert_eq!(
            after,
            "class A:\n    def a(self):\n        if x:\n            return 2\n        return 0\n"
        );
        assert!(how.contains("indented 4 space(s) more"), "{how}");

        // And the other way: the model indented more than the file.
        let text = "a:\n  b: 1\n  c: 2\n";
        let (after, how) = apply(text, "    b: 1\n    c: 2", "    b: 1\n    c: 3").unwrap();
        assert_eq!(after, "a:\n  b: 1\n  c: 3\n");
        assert!(how.contains("indented 2 space(s) less"), "{how}");
    }

    #[test]
    fn an_uneven_indentation_or_a_line_that_cannot_lose_it_is_not_guessed() {
        let text = "if a:\n    b()\n    c()\n";
        // Two lines are two spaces deeper than the file, the third two spaces shallower.
        assert!(apply(text, "  if a:\n      b()\n  c()", "x").is_none());
        // new_string has a line with less indentation than what would be taken away.
        let text = "  b: 1\n  c: 2\n";
        assert!(apply(text, "    b: 1\n    c: 2", "    b: 1\nc: 3").is_none());
    }

    #[test]
    fn two_places_that_match_loosely_are_refused() {
        let text = "    x = 1\n    y = 2\n\n        x = 1\n        y = 2\n";
        assert!(apply(text, "x = 1\ny = 2", "x = 3\ny = 4").is_none());
        // A block that is only blank lines is never looked for.
        assert!(apply("a\n\n\nb\n", "  \n ", "c").is_none());
    }

    #[test]
    fn a_block_with_its_newline_replaces_whole_lines_and_crlf_is_kept() {
        let text = "a\r\n  b  \r\nc\r\n";
        let (after, _) = apply(text, "  b\r\n", "  B\r\n").unwrap();
        assert_eq!(after, "a\r\n  B\r\nc\r\n");
        // old_string ends with its newline but new_string does not: that would join two lines.
        assert!(apply(text, "  b\r\n", "  B").is_none());
        // An empty new_string removes the lines.
        let (after, _) = apply(text, "  b\r\n", "").unwrap();
        assert_eq!(after, "a\r\nc\r\n");
        let (after, how) = apply("def a():\n        pass\n    x = 1\n", "    pass\n", "").unwrap();
        assert_eq!(after, "def a():\n    x = 1\n");
        assert!(how.contains("4 space(s) more"), "{how}");
    }

    #[test]
    fn a_piece_of_a_line_still_has_to_match_exactly() {
        assert!(apply(
            "let total = a + b;  \n",
            "total = a + b; ",
            "total = a - b;"
        )
        .is_none());
    }
}
