HIDDEN = r'''
use linediff::{apply_patch, diff, diff_with_context};

// The examples of the README, exactly.

#[test]
fn readme_examples() {
    assert_eq!(
        diff(
            "apple\nbanana\ncherry\ndate\nelderberry\nfig\ngrape\n",
            "apple\nblueberry\ncherry\ndate\nelderberry\nfig\ngrape\nhoneydew\n"
        ),
        "@@ -1,7 +1,8 @@\n apple\n-banana\n+blueberry\n cherry\n date\n elderberry\n fig\n grape\n+honeydew\n"
    );
    assert_eq!(diff("", "one\ntwo\n"), "@@ -0,0 +1,2 @@\n+one\n+two\n");
    assert_eq!(
        diff("a\nb\nc", "a\nb\nc\nd\n"),
        "@@ -1,3 +1,4 @@\n a\n b\n-c\n\\ No newline at end of file\n+c\n+d\n"
    );
    assert_eq!(diff_with_context("a\nb\nc\n", "a\nb\nX\nc\n", 0), "@@ -2,0 +3 @@\n+X\n");
    assert_eq!(
        diff("a\nb", "a\nb\n"),
        "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n"
    );
}

// Hunk headers.

#[test]
fn empty_ranges_name_the_line_before() {
    assert_eq!(diff("one\ntwo\n", ""), "@@ -1,2 +0,0 @@\n-one\n-two\n");
    assert_eq!(diff("", "only"), "@@ -0,0 +1 @@\n+only\n\\ No newline at end of file\n");
    assert_eq!(diff_with_context("a\nb\nc\n", "a\nc\n", 0), "@@ -2 +1,0 @@\n-b\n");
    assert_eq!(diff_with_context("a\nb\nc\n", "top\na\nb\nc\n", 0), "@@ -0,0 +1 @@\n+top\n");
    assert_eq!(diff_with_context("a\nb\nc\n", "a\nb\nc\nend\n", 0), "@@ -3,0 +4 @@\n+end\n");
    assert_eq!(diff_with_context("a\nb\nc\n", "b\nc\n", 0), "@@ -1 +0,0 @@\n-a\n");
    assert_eq!(diff_with_context("a\nb\nc\n", "a\nb\n", 1), "@@ -2,2 +2 @@\n b\n-c\n");
}

#[test]
fn single_line_ranges_have_no_count() {
    assert_eq!(diff("x\n", "y\n"), "@@ -1 +1 @@\n-x\n+y\n");
    assert_eq!(diff_with_context("a\nb\nc\n", "a\nB\nc\n", 0), "@@ -2 +2 @@\n-b\n+B\n");
}

#[test]
fn patches_made_by_other_tools_apply_at_their_place() {
    let old = "a\nb\nc\n";
    assert_eq!(apply_patch(old, "@@ -2,0 +3 @@\n+X\n").unwrap(), "a\nb\nX\nc\n");
    assert_eq!(apply_patch(old, "@@ -0,0 +1 @@\n+top\n").unwrap(), "top\na\nb\nc\n");
    assert_eq!(apply_patch(old, "@@ -3,0 +4 @@\n+end\n").unwrap(), "a\nb\nc\nend\n");
    assert_eq!(apply_patch(old, "@@ -1,0 +2,2 @@\n+p\n+q\n").unwrap(), "a\np\nq\nb\nc\n");
    assert_eq!(apply_patch("", "@@ -0,0 +1,2 @@\n+one\n+two\n").unwrap(), "one\ntwo\n");
    assert_eq!(apply_patch("one\ntwo\n", "@@ -1,2 +0,0 @@\n-one\n-two\n").unwrap(), "");
    assert_eq!(
        apply_patch(old, "--- a/f\n+++ b/f\n@@ -1,0 +2 @@\n+x\n@@ -3 +4 @@\n-c\n+C\n").unwrap(),
        "a\nx\nb\nC\n"
    );
    assert_eq!(
        apply_patch("a\nb", "@@ -2 +2 @@\n-b\n\\ No newline at end of file\n+b\n").unwrap(),
        "a\nb\n"
    );
}

#[test]
fn hunks_merge_when_their_context_would_touch() {
    let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
    // Six unchanged lines (3 to 8) between the changes: one hunk.
    let new = old.replace("\n2\n", "\ntwo\n").replace("\n9\n", "\nnine\n");
    assert_eq!(
        diff(&old, &new),
        "@@ -1,12 +1,12 @@\n 1\n-2\n+two\n 3\n 4\n 5\n 6\n 7\n 8\n-9\n+nine\n 10\n 11\n 12\n"
    );
    // Seven: two hunks.
    let new = old.replace("\n2\n", "\ntwo\n").replace("\n10\n", "\nten\n");
    assert_eq!(
        diff(&old, &new),
        "@@ -1,5 +1,5 @@\n 1\n-2\n+two\n 3\n 4\n 5\n@@ -7,7 +7,7 @@\n 7\n 8\n 9\n-10\n+ten\n 11\n 12\n 13\n"
    );
}

// Missing final newlines.

#[test]
fn no_newline_markers() {
    assert_eq!(
        diff("a\nb", "a\nc"),
        "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
    );
    assert_eq!(diff("a\nb\n", "a\nb"), "@@ -1,2 +1,2 @@\n a\n-b\n+b\n\\ No newline at end of file\n");
    assert_eq!(
        diff("a\nb\nc", "A\nb\nc"),
        "@@ -1,3 +1,3 @@\n-a\n+A\n b\n c\n\\ No newline at end of file\n"
    );
    assert_eq!(
        diff("x\ny", "x\ny\nz"),
        "@@ -1,2 +1,3 @@\n x\n-y\n\\ No newline at end of file\n+y\n+z\n\\ No newline at end of file\n"
    );
    for (old, new) in [("a\nb", "a\nb\n"), ("a\nb\n", "a\nb"), ("a\nb", "a\nc"), ("a", ""), ("", "a"), ("a", "a\n")] {
        for context in 0..=3 {
            let patch = diff_with_context(old, new, context);
            assert_eq!(apply_patch(old, &patch).as_deref(), Ok(new), "{old:?} -> {new:?}, context {context}:\n{patch}");
        }
    }
}

// Non-ASCII text.

#[test]
fn non_ascii_text() {
    let old = "größe: 1\nstraße\n";
    let new = "größe: 2\nstraße\n";
    let patch = diff(old, new);
    assert_eq!(patch, "@@ -1,2 +1,2 @@\n-größe: 1\n+größe: 2\n straße\n");
    assert_eq!(apply_patch(old, &patch).as_deref(), Ok(new));

    let old = "日本語\nテキスト\n😀 smile\nnaïve café\nend\n";
    let new = "日本語\nテキスト!\n😀 smile\nnaïve café\nend\nü\n";
    let patch = diff(old, new);
    assert_eq!(apply_patch(old, &patch).as_deref(), Ok(new), "{patch}");
}

// apply_patch(old, &diff(old, new)) == new, for many generated pairs of texts.

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn percent(&mut self, p: u64) -> bool {
        self.next() % 100 < p
    }
}

const WORDS: &[&str] = &[
    "alpha", "beta", "gamma", "delta", "", "x", "y", "größe", "straße 7", "日本語のテキスト",
    "naïve café", "😀 emoji", "ü", "    indented", "tab\there", "crlf\r", "\\ backslash",
    "@@ -1 +1 @@", "-dash", "+plus", " space", "end",
];

fn word(rng: &mut Rng) -> &'static str {
    WORDS[rng.below(WORDS.len())]
}

fn text(lines: &[&str], final_newline: bool) -> String {
    let mut text = lines.join("\n");
    if final_newline && !lines.is_empty() {
        text.push('\n');
    }
    text
}

fn pair(rng: &mut Rng) -> (String, String) {
    let old: Vec<&str> = (0..rng.below(14)).map(|_| word(rng)).collect();
    let new: Vec<&str> = if rng.percent(10) {
        (0..rng.below(10)).map(|_| word(rng)).collect()
    } else {
        let mut new = Vec::new();
        for line in &old {
            if rng.percent(10) {
                new.push(word(rng));
            }
            if rng.percent(15) {
                continue;
            }
            new.push(if rng.percent(15) { word(rng) } else { line });
        }
        if rng.percent(20) {
            new.push(word(rng));
        }
        new
    };
    (text(&old, rng.percent(70)), text(&new, rng.percent(70)))
}

#[test]
fn round_trips() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..4000 {
        let (old, new) = pair(&mut rng);
        let context = rng.below(5);
        let patch = diff_with_context(&old, &new, context);
        assert_eq!(
            apply_patch(&old, &patch).as_deref(),
            Ok(new.as_str()),
            "case {case}, context {context}\nold: {old:?}\nnew: {new:?}\npatch:\n{patch}"
        );
        if old == new {
            assert_eq!(patch, "", "case {case}");
        }
        if context == 3 {
            assert_eq!(patch, diff(&old, &new), "case {case}");
        }
    }
}
'''


def verify(ctx):
    ctx.check(ctx.tests_kept("tests/roundtrip.rs"), "tests/roundtrip.rs was changed")
    ctx.write("tests/hidden.rs", HIDDEN)
    ctx.passes(["cargo", "test", "--quiet", "--offline"], timeout=600)
