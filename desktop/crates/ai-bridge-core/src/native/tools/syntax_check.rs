//! A syntax check after an edit of the built-in agent.
//!
//! The file is parsed as it is now, and as it was before the edit, with the tree-sitter grammars the
//! symbol tools use (Java, Rust, Python, JavaScript, TypeScript, TSX, Go, C, C++, C#). A model that
//! writes a missing brace or a stray token learns it in the edit's own result, not three steps later
//! from a failing build. The edit has happened whatever this finds, so it is a note in the tool
//! result, never a failure. Only errors the edit added say anything: a file that was already broken,
//! or a construct a grammar does not know, stays quiet until the count goes up. A parser can be wrong
//! about macros or syntax newer than its grammar, so the note says what it found and where, and the
//! model reads the lines. Nothing is run and nothing is written.
use super::grammars;
use serde_json::{json, Value};
use std::ops::ControlFlow;
use std::path::Path;
use std::time::{Duration, Instant};
use tree_sitter::{Node, ParseOptions, Parser};

/// A larger file is not checked: an edit's result should not wait for a parse of a huge file.
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// A parse that takes longer is given up, and the edit's result says nothing about syntax.
const PARSE_TIME: Duration = Duration::from_secs(2);
/// How many places the note names.
const MAX_LISTED: usize = 5;
/// How much of an unexpected piece of text the note quotes.
const MAX_TEXT: usize = 60;

struct Problem {
    line: usize,
    column: usize,
    what: String,
}

/// Every place the parser could not read, in the order of the file; `None` when the file could not
/// be parsed in time.
fn problems(grammar: usize, bytes: &[u8]) -> Option<Vec<Problem>> {
    let compiled = grammars::compiled(grammar).ok()?;
    let mut parser = Parser::new();
    parser.set_language(&compiled.language).ok()?;
    let started = Instant::now();
    let mut progress = |_: &tree_sitter::ParseState| {
        if started.elapsed() > PARSE_TIME {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let tree = parser.parse_with_options(
        &mut |at: usize, _| bytes.get(at..).unwrap_or_default(),
        None,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    )?;
    let mut found = vec![];
    // Without recursion: a deeply nested file must not use up the stack.
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let at = node.start_position();
        if node.is_missing() {
            found.push(Problem {
                line: at.row + 1,
                column: at.column + 1,
                what: format!("missing `{}`", node.kind()),
            });
        } else if node.is_error() {
            // What is inside an unreadable piece is one problem, not one per token.
            let text = node.utf8_text(bytes).unwrap_or_default();
            let text = text.lines().next().unwrap_or_default().trim();
            let text = text.chars().take(MAX_TEXT).collect::<String>();
            // A piece that runs over several lines is most often a block left open: its start is
            // where to look, and its end says how far the parser could not follow.
            let end = node.end_position();
            let last = if end.column == 0 && end.row > at.row {
                end.row
            } else {
                end.row + 1
            };
            let what = match (text.is_empty(), last > at.row + 1) {
                (_, true) => format!(
                    "cannot read lines {} to {last}, from `{text}` on",
                    at.row + 1
                ),
                (true, false) => "unexpected text".to_owned(),
                (false, false) => format!("unexpected `{text}`"),
            };
            found.push(Problem {
                line: at.row + 1,
                column: at.column + 1,
                what,
            });
        } else if node.has_error() {
            let mut cursor = node.walk();
            let children = node
                .children(&mut cursor)
                .filter(|child| child.has_error() || child.is_missing())
                .collect::<Vec<Node>>();
            stack.extend(children.into_iter().rev());
        }
    }
    Some(found)
}

/// The lines of `after` (from 1) that differ from `before`, by their common start and end.
fn changed_lines(before: &[u8], after: &[u8]) -> (usize, usize) {
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let line_of = |at: usize| after[..at].iter().filter(|byte| **byte == b'\n').count() + 1;
    (line_of(prefix), line_of(after.len() - suffix))
}

/// The syntax note for a file just written, or `None` when the edit added no error the parser sees
/// (or the file has no grammar here, is too large, or did not parse in time).
pub(super) fn check(path: &Path, before: Option<&[u8]>, after: &[u8]) -> Option<Value> {
    let grammar = grammars::for_extension(path.extension()?.to_str()?)?;
    if after.len() > MAX_BYTES || before.is_some_and(|before| before.len() > MAX_BYTES) {
        return None;
    }
    let mut now = problems(grammar, after)?;
    if now.is_empty() {
        return None;
    }
    let earlier = match before {
        Some(before) => problems(grammar, before)?.len(),
        None => 0,
    };
    if now.len() <= earlier {
        return None;
    }
    // The places the edit touched first: an old error elsewhere is not news. A missing brace often
    // shows at the end of the file, so the others still follow.
    let (first, last) = before.map_or((1, usize::MAX), |before| changed_lines(before, after));
    now.sort_by_key(|problem| {
        (
            !(first..=last).contains(&problem.line),
            problem.line,
            problem.column,
        )
    });
    let name = grammars::GRAMMARS[grammar].name;
    let listed = now.iter().take(MAX_LISTED).collect::<Vec<_>>();
    let places = listed
        .iter()
        .map(|problem| {
            format!(
                "line {}, column {}: {}",
                problem.line, problem.column, problem.what
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let more = match now.len().saturating_sub(MAX_LISTED) {
        0 => String::new(),
        more => format!(" ({more} more)"),
    };
    let note = format!(
        "Syntax check: the {name} parser reads {} error(s) in the file as written, {earlier} before this edit: {places}{more}. The edit is saved. Read those lines and fix what is wrong; the parser can be mistaken about macros or syntax newer than its grammar.",
        now.len()
    );
    Some(json!({
        "parser": name,
        "errors": now.len(),
        "errorsBefore": earlier,
        "at": listed
            .iter()
            .map(|problem| json!({"line": problem.line, "column": problem.column, "problem": problem.what}))
            .collect::<Vec<_>>(),
        "note": note,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rust(before: Option<&str>, after: &str) -> Option<Value> {
        check(
            Path::new("src/lib.rs"),
            before.map(str::as_bytes),
            after.as_bytes(),
        )
    }

    #[test]
    fn an_edit_that_breaks_the_syntax_says_where() {
        let before = "fn a() {\n    let x = 1;\n}\n\nfn b() {}\n";
        let after = "fn a() {\n    let x = ;\n}\n\nfn b() {}\n";
        let found = rust(Some(before), after).expect("a broken statement is found");
        assert_eq!(found["parser"], "Rust");
        assert_eq!(found["errorsBefore"], 0);
        assert_eq!(found["at"][0]["line"], 2);
        let note = found["note"].as_str().unwrap();
        assert!(
            note.starts_with("Syntax check: the Rust parser reads 1 error(s)"),
            "{note}"
        );
        assert!(note.contains("line 2"), "{note}");
        assert!(note.contains("The edit is saved."), "{note}");
    }

    #[test]
    fn a_block_left_open_is_named_from_where_it_starts() {
        // tree-sitter reads an unclosed block as one piece it cannot read, to the end of the file.
        let found = rust(Some("fn a() {}\n"), "fn a() {\n    let x = 1;\n").unwrap();
        let note = found["note"].as_str().unwrap();
        assert!(
            note.contains("line 1, column 1: cannot read lines 1 to 2, from `fn a() {` on"),
            "{note}"
        );
    }

    #[test]
    fn a_missing_token_is_named_as_missing() {
        let found = rust(
            Some("fn a() { b(); }\n"),
            "fn a() { b() }\nfn c() { let x = 1 }\n",
        );
        let note = found.unwrap()["note"].as_str().unwrap().to_owned();
        assert!(note.contains("missing `;`"), "{note}");
    }

    #[test]
    fn a_clean_edit_and_an_already_broken_file_say_nothing() {
        assert!(rust(Some("fn a() {}\n"), "fn a() { let x = 1; }\n").is_none());
        // The file was broken before the edit and is not broken more by it.
        let broken = "fn a() { let x = ; }\n";
        assert!(rust(Some(broken), "fn a() { let y = ; }\n").is_none());
        // A new file is checked against nothing.
        assert!(rust(None, "fn a() {}\n").is_none());
        assert!(rust(None, "fn a( {}\n").is_some());
    }

    #[test]
    fn a_file_with_no_grammar_or_too_large_is_not_checked() {
        assert!(check(Path::new("notes.md"), None, b"fn a( {").is_none());
        assert!(check(Path::new("Makefile"), None, b"fn a( {").is_none());
        let large = format!("fn a( {{{}", " ".repeat(MAX_BYTES));
        assert!(check(Path::new("a.rs"), None, large.as_bytes()).is_none());
    }

    #[test]
    fn the_places_the_edit_touched_come_first() {
        let mut before = String::from("fn old() { let x = ; }\n");
        for index in 0..20 {
            before.push_str(&format!("fn f{index}() {{}}\n"));
        }
        let after = before.replace("fn f15() {}", "fn f15() { let y = ; }");
        let found = rust(Some(&before), &after).unwrap();
        assert_eq!(found["errorsBefore"], 1);
        assert_eq!(found["at"][0]["line"], 17, "{found}");
    }

    #[test]
    fn other_languages_are_read_by_their_own_grammar() {
        let found = check(
            Path::new("app.py"),
            Some(b"def a():\n    return 1\n"),
            b"def a(:\n    return 1\n",
        )
        .unwrap();
        assert_eq!(found["parser"], "Python");
        let found = check(
            Path::new("App.java"),
            Some(b"class A {}\n"),
            b"class A { void a( }\n",
        )
        .unwrap();
        assert_eq!(found["parser"], "Java");
        assert!(check(
            Path::new("app.ts"),
            Some(b"const a = 1;\n"),
            b"const a: number = 1;\n"
        )
        .is_none());
    }
}
