//! A source file cut into the pieces an index holds.
//!
//! A piece is at most [`LINES`] lines. Where the file's outline is known a piece ends where a
//! definition begins, so a method and the comment above it stay in one piece; a definition longer
//! than a piece is cut into pieces that share a few lines. Each piece is sent to the embedding model
//! with the file's path and the definitions it is inside written above it, which is most of what
//! tells two similar pieces apart.
use super::super::{grammars, outline};
use sha2::{Digest, Sha256};
use std::path::Path;

/// The lines of one piece at most, and the fewest before a piece ends at a definition.
pub(super) const LINES: usize = 60;
const MIN_LINES: usize = 20;
/// The lines two pieces of one long definition share.
const OVERLAP: usize = 10;
/// The characters of one piece and of one line of it that are sent.
const MAX_CHARS: usize = 6000;
const MAX_LINE_CHARS: usize = 400;
/// The lines above a definition that are looked at for its comment.
const MAX_LEAD: usize = 30;
/// The names of definitions one piece keeps.
const MAX_NAMES: usize = 16;
/// A file whose lines are this long on average is generated or minified, and is not read.
const MAX_AVERAGE_LINE: usize = 400;

/// Source files with no outline, cut by lines alone.
const PLAIN: &[&str] = &[
    "kt", "kts", "scala", "groovy", "gradle", "rb", "php", "swift", "m", "mm", "dart", "lua",
    "sql", "vue", "svelte", "sh", "bash", "ps1", "psm1", "bat", "cmd", "pl", "r", "jl", "ex",
    "exs", "erl", "hs", "clj", "fs", "vb", "pas", "css", "scss", "less", "proto", "graphql", "md",
    "mdx", "rst",
];

/// Whether the index reads a file, and the grammar that gives its outline when it has one.
pub(super) fn kind(path: &Path) -> Option<Option<usize>> {
    let extension = path.extension()?.to_str()?;
    if let Some(grammar) = grammars::for_extension(extension) {
        return Some(Some(grammar));
    }
    let lower = extension.to_ascii_lowercase();
    PLAIN.contains(&lower.as_str()).then_some(None)
}

/// One piece of a file. Lines are one-based and both included.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Piece {
    pub(super) start: usize,
    pub(super) end: usize,
    /// The definitions the piece's first line is inside, outermost first, joined by ` > `.
    pub(super) inside: String,
    /// The definitions that begin in the piece.
    pub(super) names: Vec<String>,
    /// What is sent to the embedding model.
    pub(super) text: String,
}

impl Piece {
    /// The name the index knows this piece's vector by: its text, path included.
    pub(super) fn hash(&self) -> [u8; 16] {
        let digest = Sha256::digest(self.text.as_bytes());
        let mut hash = [0u8; 16];
        hash.copy_from_slice(&digest[..16]);
        hash
    }
}

/// Whether a line belongs to the definition under it: a comment, an annotation or a decorator.
fn leads(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "*", "#", "@", "\"\"\"", "--"]
        .iter()
        .any(|mark| line.starts_with(mark))
}

fn shortened(line: &str) -> &str {
    match line.char_indices().nth(MAX_LINE_CHARS) {
        Some((at, _)) => &line[..at],
        None => line,
    }
}

/// Whether a file's text is worth reading: not generated into a few endless lines.
pub(super) fn readable(text: &str) -> bool {
    let lines = text.lines().count().max(1);
    text.len() / lines <= MAX_AVERAGE_LINE
}

/// The pieces of `text`. `relative` is the file's path below its project folder, with `/`.
pub(super) fn pieces(relative: &str, text: &str, symbols: Option<&outline::Symbols>) -> Vec<Piece> {
    let lines = text.lines().collect::<Vec<_>>();
    let count = lines.len();
    let definitions = symbols.map_or(&[][..], |symbols| symbols.definitions.as_slice());
    // The lines a piece may begin at: a definition's first line, or the first line of its comment.
    let mut cut = vec![false; count + 2];
    for definition in definitions {
        if definition.start < 1 || definition.start > count {
            continue;
        }
        let mut at = definition.start;
        while at > 1 && definition.start - at < MAX_LEAD && leads(lines[at - 2]) {
            at -= 1;
        }
        cut[at] = true;
    }
    let mut pieces = Vec::new();
    let mut start = 1;
    while start <= count {
        let limit = (start + LINES - 1).min(count);
        let mut characters = 0;
        let mut fit = start;
        for line in start..=limit {
            characters += shortened(lines[line - 1]).len() + 1;
            if characters > MAX_CHARS && line > start {
                break;
            }
            fit = line;
        }
        let (end, next) = if fit < limit {
            (fit, fit + 1)
        } else if limit == count {
            (count, count + 1)
        } else {
            match (start + MIN_LINES..=limit + 1)
                .rev()
                .find(|line| cut[*line])
            {
                Some(line) => (line - 1, line),
                None => (limit, limit + 1 - OVERLAP),
            }
        };
        if lines[start - 1..end]
            .iter()
            .any(|line| !line.trim().is_empty())
        {
            let mut around = definitions
                .iter()
                .filter(|definition| definition.start < start && definition.end >= start)
                .collect::<Vec<_>>();
            around.sort_by_key(|definition| definition.start);
            let inside = around
                .iter()
                .map(|definition| definition.name.as_str())
                .collect::<Vec<_>>()
                .join(" > ");
            let mut names: Vec<String> = Vec::new();
            for definition in definitions {
                if (start..=end).contains(&definition.start)
                    && names.len() < MAX_NAMES
                    && !names.contains(&definition.name)
                {
                    names.push(definition.name.clone());
                }
            }
            let mut text = format!("File: {relative}\n");
            if !inside.is_empty() {
                text.push_str(&format!("In: {inside}\n"));
            }
            for line in &lines[start - 1..end] {
                text.push_str(shortened(line));
                text.push('\n');
            }
            pieces.push(Piece {
                start,
                end,
                inside,
                names,
                text,
            });
        }
        start = next;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn java(text: &str) -> outline::Symbols {
        let grammar = grammars::for_extension("java").unwrap();
        outline::read(grammar, text, false, &AtomicBool::new(false)).unwrap()
    }

    #[test]
    fn a_short_file_is_one_piece_with_its_path_and_names() {
        let text = "class Shape {\n    // The area.\n    double area() { return 0; }\n}\n";
        let symbols = java(text);
        let pieces = pieces("src/Shape.java", text, Some(&symbols));
        assert_eq!(pieces.len(), 1);
        assert_eq!((pieces[0].start, pieces[0].end), (1, 4));
        assert_eq!(pieces[0].names, ["Shape", "area"]);
        assert_eq!(pieces[0].inside, "");
        assert!(pieces[0]
            .text
            .starts_with("File: src/Shape.java\nclass Shape {\n"));
        assert_eq!(pieces[0].hash(), pieces[0].clone().hash());
    }

    #[test]
    fn a_piece_ends_where_a_definition_and_its_comment_begin() {
        let mut text = String::from("class Big {\n");
        for method in 0..6 {
            text.push_str(&format!(
                "    /** Does {method}. */\n    @Deprecated\n    void m{method}() {{\n"
            ));
            for line in 0..14 {
                text.push_str(&format!("        step{line}();\n"));
            }
            text.push_str("    }\n");
        }
        text.push_str("}\n");
        let symbols = java(&text);
        let pieces = pieces("Big.java", &text, Some(&symbols));
        // 18 lines a method: three fit in a piece, and the fourth begins the next one at its comment.
        assert!(pieces.len() >= 2, "{pieces:?}");
        let lines = text.lines().collect::<Vec<_>>();
        for piece in &pieces[1..] {
            assert!(
                lines[piece.start - 1].contains("/** Does"),
                "{}",
                lines[piece.start - 1]
            );
            assert_eq!(piece.inside, "Big");
            assert!(piece.text.starts_with("File: Big.java\nIn: Big\n"));
            assert!(piece.end - piece.start < LINES);
        }
        // Every line is in exactly one piece: nothing is shared when the cuts are at definitions.
        let covered = pieces
            .iter()
            .map(|piece| piece.end - piece.start + 1)
            .sum::<usize>();
        assert_eq!(covered, lines.len());
        assert_eq!(pieces[0].names[..3], ["Big", "m0", "m1"]);
    }

    #[test]
    fn a_long_definition_and_a_file_without_outline_are_cut_by_lines_that_overlap() {
        let text = (1..=150)
            .map(|line| format!("line {line}\n"))
            .collect::<String>();
        let pieces = pieces("notes.md", &text, None);
        assert_eq!(
            pieces
                .iter()
                .map(|piece| (piece.start, piece.end))
                .collect::<Vec<_>>(),
            [(1, 60), (51, 110), (101, 150)]
        );
        assert!(kind(Path::new("a/notes.md")).is_some_and(|grammar| grammar.is_none()));
        assert!(kind(Path::new("a/Map3D.java")).is_some_and(|grammar| grammar.is_some()));
        assert!(kind(Path::new("a/data.json")).is_none());
        assert!(kind(Path::new("a/Makefile")).is_none());
    }

    #[test]
    fn long_lines_are_shortened_and_blank_pieces_and_minified_files_left_out() {
        let wide = "x".repeat(5000);
        let text = format!("{wide}\n{wide}\nlast\n");
        let pieces = pieces("wide.js", &text, None);
        assert!(pieces
            .iter()
            .all(|piece| piece.text.len() <= MAX_CHARS + 200));
        assert!(pieces[0].text.contains(&"x".repeat(MAX_LINE_CHARS)));
        assert!(!pieces[0].text.contains(&"x".repeat(MAX_LINE_CHARS + 1)));
        assert!(super::pieces("blank.py", "\n\n   \n", None).is_empty());
        assert!(super::pieces("empty.py", "", None).is_empty());
        assert!(!readable(&format!("{}\n", "y".repeat(100_000))));
        assert!(readable("short\nlines\n"));
    }
}
