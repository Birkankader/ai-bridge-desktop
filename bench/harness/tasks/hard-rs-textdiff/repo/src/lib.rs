//! Line diffs in the unified format (`diff -u`), and applying them back.
//!
//! ```
//! let old = "a\nb\nc\n";
//! let new = "a\nB\nc\n";
//! let patch = linediff::diff(old, new);
//! assert_eq!(patch, "@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n");
//! assert_eq!(linediff::apply_patch(old, &patch).unwrap(), new);
//! ```
//!
//! The format, and what `apply_patch` accepts, are described in the crate's README.

mod hunk;
mod lcs;
mod lines;
mod patch;
mod unified;

pub use patch::PatchError;

/// The number of context lines `diff` shows around each change.
pub const DEFAULT_CONTEXT: usize = 3;

/// The unified diff from `old` to `new`, with [`DEFAULT_CONTEXT`] lines of context. Two equal
/// texts give an empty string.
pub fn diff(old: &str, new: &str) -> String {
    diff_with_context(old, new, DEFAULT_CONTEXT)
}

/// The unified diff from `old` to `new`, with `context` lines of context around each change.
pub fn diff_with_context(old: &str, new: &str, context: usize) -> String {
    let old_lines = lines::split_lines(old);
    let new_lines = lines::split_lines(new);
    let ops = lcs::edit_script(&old_lines, &new_lines);
    let hunks = hunk::hunks(&ops, &old_lines, &new_lines, context);
    unified::render(&hunks)
}

/// `old` with the hunks of the unified diff `patch` applied.
pub fn apply_patch(old: &str, patch: &str) -> Result<String, PatchError> {
    let hunks = patch::parse(patch)?;
    patch::apply(old, &hunks)
}
