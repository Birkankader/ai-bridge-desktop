//! Hunks: the changes of an edit script with the unchanged lines around them.

use std::fmt;

use crate::lcs::Op;
use crate::lines::Line;

/// The lines a hunk covers in one of the two texts, as its header writes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// The `l` of `-l,s` / `+l,s`: the number of the first line, counting from 1, or for an
    /// empty range the number of the line before it.
    pub start: usize,
    /// The `s`: the number of lines.
    pub len: usize,
}

impl Range {
    /// The range of `len` lines that starts at the 0-based line index `index`.
    pub fn at(index: usize, len: usize) -> Range {
        if len == 0 {
            // An empty range is named by the line before it: `index` counted from 1.
            Range { start: index, len }
        } else {
            Range { start: index + 1, len }
        }
    }

    /// The 0-based index of the range's first line; for an empty range, of the line after it.
    pub fn index(&self) -> usize {
        if self.len == 0 {
            self.start
        } else {
            self.start - 1
        }
    }

    /// Reads `l,s` or `l` (where `s` is 1).
    pub fn parse(text: &str) -> Option<Range> {
        let (start, len) = text.split_once(',').unwrap_or((text, "1"));
        let start: usize = start.parse().ok()?;
        let len: usize = len.parse().ok()?;
        if start == 0 && len > 0 {
            return None;
        }
        Some(Range { start, len })
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.len == 1 {
            write!(f, "{}", self.start)
        } else {
            write!(f, "{},{}", self.start, self.len)
        }
    }
}

/// What a line of a hunk is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In both texts.
    Context,
    /// Only in the old text.
    Removed,
    /// Only in the new text.
    Added,
}

impl Kind {
    /// The character that starts the line in a unified diff.
    pub fn sign(self) -> char {
        match self {
            Kind::Context => ' ',
            Kind::Removed => '-',
            Kind::Added => '+',
        }
    }
}

/// One line of a hunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HunkLine<'a> {
    pub kind: Kind,
    pub line: Line<'a>,
}

/// A hunk: its ranges in the old and the new text, and its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk<'a> {
    pub old: Range,
    pub new: Range,
    pub lines: Vec<HunkLine<'a>>,
}

impl<'a> Hunk<'a> {
    /// The lines the hunk expects in the old text: its context and removed lines.
    pub fn old_lines(&self) -> impl Iterator<Item = Line<'a>> + '_ {
        self.lines.iter().filter(|line| line.kind != Kind::Added).map(|line| line.line)
    }

    /// The lines the hunk puts in the new text: its context and added lines.
    pub fn new_lines(&self) -> impl Iterator<Item = Line<'a>> + '_ {
        self.lines.iter().filter(|line| line.kind != Kind::Removed).map(|line| line.line)
    }
}

/// Groups the changes of `ops` (an edit script from `old` to `new`) into hunks, with up to
/// `context` unchanged lines around each change. Changes separated by at most `2 × context`
/// unchanged lines share a hunk.
pub fn hunks<'a>(ops: &[Op], old: &[Line<'a>], new: &[Line<'a>], context: usize) -> Vec<Hunk<'a>> {
    // positions[k]: the old and new line indexes just before ops[k].
    let mut positions = Vec::with_capacity(ops.len() + 1);
    let (mut old_pos, mut new_pos) = (0, 0);
    for op in ops {
        positions.push((old_pos, new_pos));
        match op {
            Op::Equal { .. } => {
                old_pos += 1;
                new_pos += 1;
            }
            Op::Delete { .. } => old_pos += 1,
            Op::Insert { .. } => new_pos += 1,
        }
    }
    positions.push((old_pos, new_pos));

    let changes: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, Op::Equal { .. }))
        .map(|(k, _)| k)
        .collect();

    let mut hunks = Vec::new();
    let mut next = 0;
    while next < changes.len() {
        let first = changes[next];
        let mut last = first;
        next += 1;
        // The ops between two changes are all unchanged lines.
        while next < changes.len() && changes[next] - last - 1 <= 2 * context {
            last = changes[next];
            next += 1;
        }
        let start = first.saturating_sub(context);
        let end = (last + 1 + context).min(ops.len());

        let mut lines = Vec::with_capacity(end - start);
        for op in &ops[start..end] {
            lines.push(match *op {
                Op::Equal { old: i, .. } => HunkLine { kind: Kind::Context, line: old[i] },
                Op::Delete { old: i } => HunkLine { kind: Kind::Removed, line: old[i] },
                Op::Insert { new: j } => HunkLine { kind: Kind::Added, line: new[j] },
            });
        }
        let (old_index, new_index) = positions[start];
        let (old_end, new_end) = positions[end];
        hunks.push(Hunk {
            old: Range::at(old_index, old_end - old_index),
            new: Range::at(new_index, new_end - new_index),
            lines,
        });
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_display() {
        assert_eq!(Range::at(2, 4).to_string(), "3,4");
        assert_eq!(Range::at(6, 1).to_string(), "7");
        assert_eq!(Range::parse("7"), Some(Range { start: 7, len: 1 }));
        assert_eq!(Range::parse("3,4"), Some(Range { start: 3, len: 4 }));
        assert_eq!(Range::parse("3,x"), None);
    }

    #[test]
    fn index_is_the_inverse_of_at() {
        for (index, len) in [(0, 1), (0, 5), (3, 1), (3, 2)] {
            assert_eq!(Range::at(index, len).index(), index);
        }
    }
}
