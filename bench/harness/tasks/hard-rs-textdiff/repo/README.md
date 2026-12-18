# linediff

Line diffs in the unified format, and applying them back.

```rust
let old = "a\nb\nc\n";
let new = "a\nB\nc\n";
let patch = linediff::diff(old, new);
assert_eq!(patch, "@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n");
assert_eq!(linediff::apply_patch(old, &patch).unwrap(), new);
```

| Function | What it does |
|---|---|
| `diff(old, new)` | the unified diff from `old` to `new`, with 3 lines of context |
| `diff_with_context(old, new, context)` | the same with `context` lines of context (0 or more) |
| `apply_patch(old, patch)` | `old` with the hunks of `patch` applied, or a `PatchError` |

For every pair of texts, `apply_patch(old, &diff(old, new))` and
`apply_patch(old, &diff_with_context(old, new, n))` return `new`: any UTF-8 text, any line
endings, with or without a newline at the end.

## The format

`diff` writes the format of `diff -u` (GNU diffutils) without its two file header lines
(`--- old`, `+++ new`). Two equal texts give an empty string.

### Lines

A text is split into lines at each `\n`. The `\n` is not part of the line; a `\r` before it is
(so a CRLF text keeps its `\r`s). An empty text has no lines. Every line but the last ends with a
`\n`, and the last one may not: in `"a\nb"` the line `b` has no newline.

A line without a newline is a different line from the same text with one, so `"a\nb"` and
`"a\nb\n"` differ in their last line.

### Hunks

The output is a list of hunks, each a header line followed by the hunk's lines:

| Line | Meaning |
|---|---|
| ` text` | a context line, in both texts |
| `-text` | a line of the old text that is not in the new one |
| `+text` | a line of the new text that is not in the old one |
| `\ No newline at end of file` | the line just before this one has no newline |

Within one change the removed lines come before the added lines. A line without a newline (the
last line of a text that does not end with `\n`) is followed directly by
`\ No newline at end of file`, whether it is a context, removed or added line:

```text
@@ -1,2 +1,2 @@
 a
-b
\ No newline at end of file
+b
```

is the diff from `"a\nb"` to `"a\nb\n"`.

Each change is shown with up to `context` unchanged lines before and after it (fewer at the start
and end of a text). Two changes that are separated by at most `2 × context` unchanged lines are
in the same hunk, so the context of two hunks never overlaps or touches.

### Hunk headers

A header is `@@ -l,s +l,s @@`: the hunk's range in the old text, then in the new text.

- `l` is the number of the range's first line, counting from 1, and `s` is the number of lines in
  the range.
- `,s` is left out when `s` is 1: `@@ -7 +7 @@`.
- When `s` is 0 the range is empty, and `l` is the number of the line **before** the place it is
  at, which is 0 at the start of a text.

| Header | Meaning |
|---|---|
| `@@ -3,4 +3,5 @@` | lines 3–6 of the old text became lines 3–7 of the new one |
| `@@ -7 +7 @@` | line 7 of the old text became line 7 of the new one |
| `@@ -0,0 +1,2 @@` | an empty text became two lines |
| `@@ -1,2 +0,0 @@` | the two lines of the old text were removed |
| `@@ -5,0 +6,2 @@` | two lines were added after line 5 (with 0 lines of context) |

## Applying a patch

`apply_patch(old, patch)` applies the hunks of `patch`, in the format above, to `old`:

- Anything before the first hunk header (such as `---` and `+++` lines) is skipped.
- Each hunk has exactly the number of lines its header says, on each side; a
  `\ No newline at end of file` line is not counted.
- The hunks are in order and do not overlap.
- A hunk's context and removed lines must be in `old` exactly where its old range says, a missing
  newline included. There is no fuzz and no search for another place.
- The start of the new range is not checked.

Otherwise it returns a `PatchError`: `Malformed` (with the patch's line number), `OutOfPlace` or
`Mismatch` (with the hunk's number).

## Examples

```text
diff("apple\nbanana\ncherry\ndate\nelderberry\nfig\ngrape\n",
     "apple\nblueberry\ncherry\ndate\nelderberry\nfig\ngrape\nhoneydew\n")

@@ -1,7 +1,8 @@
 apple
-banana
+blueberry
 cherry
 date
 elderberry
 fig
 grape
+honeydew
```

```text
diff("", "one\ntwo\n")

@@ -0,0 +1,2 @@
+one
+two
```

```text
diff("a\nb\nc", "a\nb\nc\nd\n")

@@ -1,3 +1,4 @@
 a
 b
-c
\ No newline at end of file
+c
+d
```

```text
diff_with_context("a\nb\nc\n", "a\nb\nX\nc\n", 0)

@@ -2,0 +3 @@
+X
```

## Layout

| File | What it does |
|---|---|
| `src/lib.rs` | the public functions |
| `src/lines.rs` | splitting a text into lines and joining them back |
| `src/lcs.rs` | the edit script, from a longest common subsequence |
| `src/hunk.rs` | grouping an edit script into hunks; hunk ranges |
| `src/unified.rs` | writing hunks in the unified format |
| `src/patch.rs` | reading a unified diff and applying it |
