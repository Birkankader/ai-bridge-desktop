use linediff::{apply_patch, diff, diff_with_context, PatchError};

const FRUIT: &str = "apple\nbanana\ncherry\ndate\nelderberry\nfig\ngrape\n";
const FRUIT_NEW: &str = "apple\nblueberry\ncherry\ndate\nelderberry\nfig\ngrape\nhoneydew\n";

#[test]
fn readme_example() {
    let patch = diff(FRUIT, FRUIT_NEW);
    assert_eq!(
        patch,
        "@@ -1,7 +1,8 @@\n apple\n-banana\n+blueberry\n cherry\n date\n elderberry\n fig\n grape\n+honeydew\n"
    );
    assert_eq!(apply_patch(FRUIT, &patch).unwrap(), FRUIT_NEW);
}

#[test]
fn equal_texts_give_no_hunks() {
    assert_eq!(diff(FRUIT, FRUIT), "");
    assert_eq!(apply_patch(FRUIT, "").unwrap(), FRUIT);
}

#[test]
fn two_hunks() {
    let old: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    let new = old.replace("line 4\n", "line four\n").replace("line 25\n", "");
    let patch = diff(&old, &new);
    assert_eq!(patch.matches("@@ -").count(), 2);
    assert!(patch.starts_with("@@ -1,7 +1,7 @@\n line 1\n"));
    assert!(patch.contains("@@ -22,7 +22,6 @@\n"));
    assert_eq!(apply_patch(&old, &patch).unwrap(), new);
}

#[test]
fn round_trips_with_other_contexts() {
    let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let new = "a\nB\nc\nd\ne\nf\nG\nh\ni\n";
    for context in 1..=4 {
        let patch = diff_with_context(old, new, context);
        assert_eq!(apply_patch(old, &patch).unwrap(), new, "context {context}:\n{patch}");
    }
}

#[test]
fn file_headers_are_skipped() {
    let patch = format!("--- a/fruit.txt\n+++ b/fruit.txt\n{}", diff(FRUIT, FRUIT_NEW));
    assert_eq!(apply_patch(FRUIT, &patch).unwrap(), FRUIT_NEW);
}

#[test]
fn errors() {
    let patch = diff(FRUIT, FRUIT_NEW);
    let other = FRUIT.replace("cherry", "kiwi");
    assert_eq!(apply_patch(&other, &patch), Err(PatchError::Mismatch { hunk: 1 }));
    assert!(matches!(
        apply_patch(FRUIT, "@@ -1,2 +1,2 @@\n apple\n?banana\n"),
        Err(PatchError::Malformed { line: 3, .. })
    ));
    assert_eq!(
        apply_patch("a\n", "@@ -5 +5 @@\n-x\n+y\n"),
        Err(PatchError::OutOfPlace { hunk: 1 })
    );
}
