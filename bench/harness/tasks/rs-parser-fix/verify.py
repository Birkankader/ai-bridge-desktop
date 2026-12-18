HIDDEN = r'''
use kvparse::{get, parse, ParseError};

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[test]
fn value_with_equals() {
    assert_eq!(parse("q=a=b=c; x = 1").unwrap(), pairs(&[("q", "a=b=c"), ("x", "1")]));
    assert_eq!(get("token=abc==;user=me", "token"), Some("abc==".into()));
}

#[test]
fn empty_segments_are_skipped_but_counted() {
    assert_eq!(parse("").unwrap(), pairs(&[]));
    assert_eq!(parse(" ; ;").unwrap(), pairs(&[]));
    assert_eq!(parse(";;a=1;;").unwrap(), pairs(&[("a", "1")]));
    assert_eq!(parse("a=1; ;b"), Err(ParseError::MissingEquals(3)));
    assert_eq!(parse(";= v"), Err(ParseError::EmptyKey(2)));
}

#[test]
fn empty_value_allowed() {
    assert_eq!(parse("a=;b= ").unwrap(), pairs(&[("a", ""), ("b", "")]));
}

#[test]
fn duplicates_after_trim() {
    assert_eq!(parse("k=1; k =2"), Err(ParseError::DuplicateKey("k".into())));
}

#[test]
fn get_misses() {
    assert_eq!(get("a=1", "b"), None);
    assert_eq!(get("a", "a"), None);
}

#[test]
fn display() {
    assert_eq!(ParseError::MissingEquals(2).to_string(), "segment 2 has no '='");
}
'''


def verify(ctx):
    ctx.check(ctx.test_module_kept("src/lib.rs"), "existing tests in src/lib.rs were changed or removed")
    ctx.write("tests/hidden.rs", HIDDEN)
    ctx.passes(["cargo", "test", "--quiet", "--offline"], timeout=600)
