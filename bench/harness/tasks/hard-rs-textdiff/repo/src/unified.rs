//! Writing hunks in the unified format.

use std::fmt::Write;

use crate::hunk::Hunk;

/// The line that follows a line without a newline.
pub const NO_NEWLINE: &str = "\\ No newline at end of file";

/// The unified diff of `hunks`: for each hunk its header, then its lines.
pub fn render(hunks: &[Hunk<'_>]) -> String {
    let mut out = String::new();
    for hunk in hunks {
        let _ = writeln!(out, "@@ -{} +{} @@", hunk.old, hunk.new);
        for line in &hunk.lines {
            out.push(line.kind.sign());
            out.push_str(line.line.text);
            out.push('\n');
        }
        // A text can only lack a newline at its very end, which is where its last hunk ends.
        if hunk.lines.last().is_some_and(|last| !last.line.newline) {
            out.push_str(NO_NEWLINE);
            out.push('\n');
        }
    }
    out
}
