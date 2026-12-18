//! The edit script between two sequences, from their longest common subsequence.

/// One step of an edit script. The indexes are positions in the old and new sequences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `old[old]` and `new[new]` are the same item.
    Equal { old: usize, new: usize },
    /// `old[old]` is not in the new sequence.
    Delete { old: usize },
    /// `new[new]` is not in the old sequence.
    Insert { new: usize },
}

/// A shortest edit script from `old` to `new`: every item of both, in order, as `Equal`,
/// `Delete` or `Insert`. In each run of changes the deletions come before the insertions.
pub fn edit_script<T: PartialEq>(old: &[T], new: &[T]) -> Vec<Op> {
    // A common prefix and suffix are equal anyway; the table is only built for the middle.
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];
    let (n, m) = (a.len(), b.len());

    // table[i][j] is the length of a longest common subsequence of a[i..] and b[j..].
    let mut table = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if a[i] == b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }

    let mut ops: Vec<Op> = (0..prefix).map(|k| Op::Equal { old: k, new: k }).collect();
    let mut deletes = Vec::new();
    let mut inserts = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            ops.append(&mut deletes);
            ops.append(&mut inserts);
            ops.push(Op::Equal { old: prefix + i, new: prefix + j });
            i += 1;
            j += 1;
        } else if j == m || (i < n && table[i + 1][j] >= table[i][j + 1]) {
            deletes.push(Op::Delete { old: prefix + i });
            i += 1;
        } else {
            inserts.push(Op::Insert { new: prefix + j });
            j += 1;
        }
    }
    ops.append(&mut deletes);
    ops.append(&mut inserts);
    let (old_tail, new_tail) = (old.len() - suffix, new.len() - suffix);
    ops.extend((0..suffix).map(|k| Op::Equal { old: old_tail + k, new: new_tail + k }));
    ops
}

#[cfg(test)]
mod tests {
    use super::Op::{Delete, Equal, Insert};
    use super::*;

    #[test]
    fn deletions_come_first() {
        assert_eq!(
            edit_script(&["a", "b", "c"], &["a", "x", "y", "c"]),
            vec![
                Equal { old: 0, new: 0 },
                Delete { old: 1 },
                Insert { new: 1 },
                Insert { new: 2 },
                Equal { old: 2, new: 3 },
            ]
        );
    }

    #[test]
    fn empty_sides() {
        assert_eq!(edit_script::<&str>(&[], &[]), vec![]);
        assert_eq!(edit_script(&[], &["a"]), vec![Insert { new: 0 }]);
        assert_eq!(edit_script(&["a"], &[]), vec![Delete { old: 0 }]);
    }

    #[test]
    fn keeps_the_longest_common_subsequence() {
        let ops = edit_script(&["a", "b", "c", "d", "e"], &["b", "c", "x", "e", "a"]);
        let equal = ops.iter().filter(|op| matches!(op, Equal { .. })).count();
        assert_eq!(equal, 3);
    }
}
