//! The changed lines of an edit, as the model reads them back.
//!
//! A successful `edit_file` or `apply_patch` used to answer only "Wrote N bytes", so a model that
//! wanted to see what the file now says had to read it again. The result now carries the lines
//! around each change, numbered in the new file the way `read_file` numbers them, bounded in
//! regions and bytes. It is computed once when the file is written and kept in the journaled
//! result, so replaying a journal sends the same bytes and an older record without it reads as it
//! always did. `write_file` gets none: the model has just sent the whole text.
use serde_json::{json, Value};

/// Lines of context on each side of a change.
const CONTEXT: usize = 4;
/// At most this many regions are shown; the rest are counted.
const MAX_REGIONS: usize = 8;
/// At most this many bytes of shown lines for one file.
pub(super) const MAX_BYTES: usize = 4 * 1024;
/// A line longer than this is cut, as `read_file`'s match lines are.
const MAX_LINE: usize = 200;
/// Above this many cells the changed middle is not diffed line by line; its start and end are shown.
const MAX_CELLS: usize = 250_000;

/// The file's lines as `read_file` numbers them: split at `\n`, a final newline ending the last
/// line rather than starting an empty one, and a `\r` before the newline left out.
fn lines(text: &str) -> Vec<&str> {
    text.split_terminator('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

/// One change in new-file line indexes: lines `start..end` are new or changed, and `removed` lines
/// of the old file were taken out at `start` (a pure deletion has `start == end`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Change {
    start: usize,
    end: usize,
    removed: usize,
}

/// The changes between `old` and `new`, in order.
fn changes(old: &[&str], new: &[&str]) -> Vec<Change> {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    let (old_mid, new_mid) = (
        &old[prefix..old.len() - suffix],
        &new[prefix..new.len() - suffix],
    );
    if old_mid.is_empty() && new_mid.is_empty() {
        return Vec::new();
    }
    if old_mid.len().saturating_mul(new_mid.len()) > MAX_CELLS
        || old_mid.is_empty()
        || new_mid.is_empty()
    {
        return vec![Change {
            start: prefix,
            end: prefix + new_mid.len(),
            removed: old_mid.len(),
        }];
    }
    // Longest common subsequence of the middle, from the end, so walking it forward is greedy.
    let (n, m) = (old_mid.len(), new_mid.len());
    let mut table = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[at(i, j)] = if old_mid[i] == new_mid[j] {
                table[at(i + 1, j + 1)] + 1
            } else {
                table[at(i + 1, j)].max(table[at(i, j + 1)])
            };
        }
    }
    let mut found = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open: Option<Change> = None;
    while i < n || j < m {
        if i < n && j < m && old_mid[i] == new_mid[j] {
            found.extend(open.take());
            i += 1;
            j += 1;
            continue;
        }
        let change = open.get_or_insert(Change {
            start: prefix + j,
            end: prefix + j,
            removed: 0,
        });
        if j < m && (i == n || table[at(i, j + 1)] >= table[at(i + 1, j)]) {
            j += 1;
            change.end = prefix + j;
        } else {
            i += 1;
            change.removed += 1;
        }
    }
    found.extend(open);
    found
}

/// The lines around the changes between `before` and `after`, numbered in `after`, or `None` when
/// nothing changed. `budget` bounds the shown lines' bytes (`MAX_BYTES` for one file).
pub(super) fn snippet(before: &str, after: &str, budget: usize) -> Option<Value> {
    let (old, new) = (lines(before), lines(after));
    let found = changes(&old, &new);
    if found.is_empty() {
        return None;
    }
    // Windows of context around each change, touching ones joined.
    let mut windows: Vec<(usize, usize, Vec<Change>)> = Vec::new();
    for change in found {
        let from = change.start.saturating_sub(CONTEXT);
        let to = (change.end + CONTEXT).min(new.len());
        match windows.last_mut() {
            Some((_, end, joined)) if from <= *end => {
                *end = (*end).max(to);
                joined.push(change);
            }
            _ => windows.push((from, to, vec![change])),
        }
    }
    let total = windows.len();
    let mut text = String::new();
    let mut shown = 0;
    let mut next_line = None;
    for (from, to, joined) in &windows {
        if shown == MAX_REGIONS {
            next_line = Some(from + 1);
            break;
        }
        let mut region = String::new();
        // A change that only took lines out is named where they were.
        let removed_at = |index: usize, region: &mut String| {
            for change in joined
                .iter()
                .filter(|change| change.start == index && change.start == change.end)
            {
                let plural = if change.removed == 1 { "" } else { "s" };
                region.push_str(&format!("({} line{plural} removed here)\n", change.removed));
            }
        };
        for (index, line) in new.iter().enumerate().take(*to).skip(*from) {
            removed_at(index, &mut region);
            let cut = super::bounded(line, MAX_LINE);
            let more = if cut.len() < line.len() { " [...]" } else { "" };
            region.push_str(&format!("{}: {cut}{more}\n", index + 1));
        }
        removed_at(*to, &mut region);
        let separator = if text.is_empty() { 0 } else { 4 };
        if !text.is_empty() && text.len() + separator + region.len() > budget {
            next_line = Some(from + 1);
            break;
        }
        if !text.is_empty() {
            text.push_str("...\n");
        }
        if region.len() > budget {
            // One region larger than the whole budget: its start, cut on a line.
            let mut cut = super::bounded(&region, budget).to_owned();
            if let Some(end) = cut.rfind('\n') {
                cut.truncate(end + 1);
            }
            text.push_str(&cut);
            shown += 1;
            if *to > *from {
                let printed = cut.lines().filter(|line| !line.starts_with('(')).count();
                next_line = Some(from + printed + 1);
            }
            break;
        }
        text.push_str(&region);
        shown += 1;
    }
    if let Some(line) = next_line {
        let more = total - shown;
        if more > 0 {
            text.push_str(&format!(
                "[{more} more changed region{}; read_file from line {line}]\n",
                if more == 1 { "" } else { "s" }
            ));
        } else {
            text.push_str(&format!(
                "[the change goes on; read_file from line {line}]\n"
            ));
        }
    }
    let text = text.trim_end_matches('\n').to_owned();
    Some(json!({"text":text,"regions":total,"shown":shown}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(before: &str, after: &str) -> String {
        snippet(before, after, MAX_BYTES).unwrap()["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn numbered(count: usize) -> String {
        (1..=count).map(|n| format!("line {n}\n")).collect()
    }

    #[test]
    fn one_change_shows_four_lines_each_side_numbered_as_read_file_numbers_them() {
        let before = numbered(20);
        let after = before.replace("line 10\n", "changed ten\n");
        assert_eq!(
            text(&before, &after),
            "6: line 6\n7: line 7\n8: line 8\n9: line 9\n10: changed ten\n11: line 11\n12: line 12\n13: line 13\n14: line 14"
        );
        // CRLF reads the same, and a change at the start has no lines before it.
        let crlf_before = "a\r\nb\r\nc\r\n";
        let crlf_after = "A\r\nb\r\nc\r\n";
        assert_eq!(text(crlf_before, crlf_after), "1: A\n2: b\n3: c");
        assert!(snippet("same\n", "same\n", MAX_BYTES).is_none());
    }

    #[test]
    fn a_deletion_says_how_many_lines_went_and_far_changes_are_separate_regions() {
        let before = numbered(30);
        let after = before
            .replace("line 5\nline 6\n", "")
            .replace("line 25\n", "twenty-five\n");
        let shown = snippet(&before, &after, MAX_BYTES).unwrap();
        assert_eq!(shown["regions"], 2);
        assert_eq!(shown["shown"], 2);
        let text = shown["text"].as_str().unwrap();
        assert!(
            text.contains("4: line 4\n(2 lines removed here)\n5: line 7"),
            "{text}"
        );
        assert!(text.contains("\n...\n"), "{text}");
        assert!(text.contains("23: twenty-five"), "{text}");
    }

    #[test]
    fn many_changes_are_bounded_and_name_the_line_to_read_next() {
        // Every twentieth line of 400 changed, as a replace_all makes it: twenty regions.
        let before = numbered(400);
        let after: String = (1..=400)
            .map(|n| {
                if n % 20 == 0 {
                    format!("changed {n}\n")
                } else {
                    format!("line {n}\n")
                }
            })
            .collect();
        let shown = snippet(&before, &after, MAX_BYTES).unwrap();
        assert_eq!(shown["regions"], 20);
        assert_eq!(shown["shown"], MAX_REGIONS);
        let text = shown["text"].as_str().unwrap();
        assert!(text.contains("160: changed 160"), "{text}");
        assert!(!text.contains("changed 180"), "{text}");
        assert!(
            text.ends_with("[12 more changed regions; read_file from line 176]"),
            "{text}"
        );
        // A small budget, as one file of a long patch gets, stops early and says where to go on.
        let small = text_of(snippet(&before, &after, 300));
        assert!(small.len() <= 300 + 80, "{}", small.len());
        assert!(
            small.contains("more changed regions; read_file from line"),
            "{small}"
        );
        // A long line is cut and a huge rewrite shows its start and where to go on.
        let long = format!("{}\n", "x".repeat(5000));
        let cut = text_of(snippet("a\n", &long, MAX_BYTES));
        assert!(cut.len() < 300, "{}", cut.len());
        assert!(cut.ends_with(" [...]"), "{cut}");
        let rewrite: String = (1..=2000).map(|n| format!("new {n}\n")).collect();
        let big = text_of(snippet(&numbered(2000), &rewrite, MAX_BYTES));
        assert!(big.len() <= MAX_BYTES + 120);
        assert!(big.starts_with("1: new 1"), "{big}");
        assert!(big.contains("read_file from line"), "{big}");
    }

    fn text_of(value: Option<Value>) -> String {
        value.unwrap()["text"].as_str().unwrap().to_owned()
    }

    #[test]
    fn multibyte_lines_are_cut_on_a_character() {
        let long = format!("{}\n", "ğ".repeat(400));
        let shown = text_of(snippet("a\n", &long, MAX_BYTES));
        assert!(shown.starts_with("1: ğ"));
    }
}
