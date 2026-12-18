HIDDEN = r'''
use intcalc::{evaluate, Env, EvalError};
use EvalError::*;

/// The smallest i64, written so that it parses.
const MIN: &str = "(-9223372036854775807 - 1)";

fn env() -> Env {
    Env::new()
        .with("x", 3)
        .with("r", 2)
        .with("lo", i64::MIN)
        .with("min", 1)
        .with("_tmp1", 5)
        .with("x2", 10)
        .with("größe", 21)
        .with("straße", 7)
        .with("π", 3)
        .with("ä", 2)
        .with("日本", 100)
}

fn ok(input: &str, expected: i64) {
    assert_eq!(evaluate(input, &env()), Ok(expected), "input: {input:?}");
}

fn err(input: &str, expected: EvalError) {
    assert_eq!(evaluate(input, &env()), Err(expected), "input: {input:?}");
}

fn tok(found: &str, offset: usize) -> EvalError {
    UnexpectedToken { found: found.to_string(), offset }
}

fn var(name: &str, offset: usize) -> EvalError {
    UnknownVariable { name: name.to_string(), offset }
}

fn arity(name: &str, found: usize, offset: usize) -> EvalError {
    WrongArity { name: name.to_string(), found, offset }
}

#[test]
fn precedence_and_associativity() {
    ok("-2^2", -4);
    ok("2^3^2", 512);
    ok("(2^3)^2", 64);
    ok("-3^2", -9);
    ok("2*-3^2", -18);
    ok("10 - 2 - 3", 5);
    ok("2 * 3 % 4", 2);
    ok("7 / 2 * 2", 6);
    ok("--2", 2);
    ok("2 - -3", 5);
    ok("2^--1", 2);
    ok("-x^2", -9);
    ok("2^3*2", 16);
    ok("-2 ^ 2 ^ 0", -2);
    ok("1 - 2 * 3 + 4", -1);
    ok("2 * 3 ^ 2", 18);
}

#[test]
fn floor_division_and_remainder() {
    ok("7 / 2", 3);
    ok("-7 / 2", -4);
    ok("7 / -2", -4);
    ok("-7 / -2", 3);
    ok("-(7 / 2)", -3);
    ok("-6 / 3", -2);
    ok("-7 % 2", 1);
    ok("7 % -2", -1);
    ok("-7 % -2", -1);
    ok("-6 % 3", 0);
    ok("100 / 7 % 4", 2);
    ok(&format!("{MIN} % -1"), 0);
    err(&format!("{MIN} / -1"), Overflow { offset: 27 });
    err("1/0", DivisionByZero { offset: 1 });
    err("5 % (3 - 3)", DivisionByZero { offset: 2 });
    err("0 / 0", DivisionByZero { offset: 2 });
}

#[test]
fn powers() {
    ok("0^0", 1);
    ok("x ^ 0", 1);
    ok("1 ^ 9223372036854775807", 1);
    ok("(-1) ^ 9223372036854775807", -1);
    ok("(-1) ^ 9223372036854775806", 1);
    ok("0 ^ 9223372036854775807", 0);
    ok("(-2) ^ 63", i64::MIN);
    ok("2 ^ 62", 4611686018427387904);
    ok("10 ^ 18", 1_000_000_000_000_000_000);
    err("2 ^ 63", Overflow { offset: 2 });
    err("(-2) ^ 64", Overflow { offset: 5 });
    err("2 ^ 4294967296", Overflow { offset: 2 });
    err("3 ^ 4294967297", Overflow { offset: 2 });
    err("10 ^ 19", Overflow { offset: 3 });
    err("2 ^ -1", NegativeExponent { offset: 2 });
    err("2^-2^2", NegativeExponent { offset: 1 });
    err("x ^ -1 + 1/0", NegativeExponent { offset: 2 });
    err("(1/0) ^ -1", DivisionByZero { offset: 2 });
}

#[test]
fn overflow() {
    err("9223372036854775807 + 1", Overflow { offset: 20 });
    ok("-9223372036854775807 - 1", i64::MIN);
    err("-9223372036854775807 - 2", Overflow { offset: 21 });
    err(&format!("-{MIN}"), Overflow { offset: 0 });
    err("2 * -lo", Overflow { offset: 4 });
    err("3037000500 * 3037000500", Overflow { offset: 11 });
    err("lo - 1", Overflow { offset: 3 });
    ok("lo + 1 - 1", i64::MIN);
}

#[test]
fn literals() {
    ok("9223372036854775807", i64::MAX);
    err("9223372036854775808", LiteralTooLarge { offset: 0 });
    err("-9223372036854775808", LiteralTooLarge { offset: 1 });
    ok("007 + 0", 7);
    err("1/0 + 99999999999999999999", LiteralTooLarge { offset: 6 });
}

#[test]
fn syntax_errors() {
    err("1 + + $", UnexpectedChar { ch: '$', offset: 6 });
    err("1 = 1", UnexpectedChar { ch: '=', offset: 2 });
    err("1.5", UnexpectedChar { ch: '.', offset: 1 });
    err("2x", tok("x", 1));
    err("x ** 2", tok("*", 3));
    err("+1", tok("+", 0));
    err("1 2", tok("2", 2));
    err("1 007", tok("007", 2));
    err("(1))", tok(")", 3));
    err("()", tok(")", 1));
    err("min(1,)", tok(")", 6));
    err("min(1 2)", tok("2", 6));
    err("1, 2", tok(",", 1));
    err("y )", tok(")", 2));
    err("", UnexpectedEnd { offset: 0 });
    err("   ", UnexpectedEnd { offset: 3 });
    err("1 + ", UnexpectedEnd { offset: 4 });
    err("(1 + 2", UnexpectedEnd { offset: 6 });
    err("min(1,", UnexpectedEnd { offset: 6 });
    err("-", UnexpectedEnd { offset: 1 });
    err("1/0 +", UnexpectedEnd { offset: 5 });
}

#[test]
fn byte_offsets_after_multibyte_characters() {
    ok("größe * 2", 42);
    ok("π * r ^ 2", 12);
    ok("_tmp1 + x2", 15);
    err("größe + 1/0", DivisionByZero { offset: 11 });
    err("straße - ünknown", var("ünknown", 10));
    err("日本 + y", var("y", 9));
    err("größe € 2", UnexpectedChar { ch: '€', offset: 8 });
    err("日本 日本", tok("日本", 7));
    err("ä^-1", NegativeExponent { offset: 2 });
    err("π *", UnexpectedEnd { offset: 4 });
    err("größe\u{a0}+\u{a0}y", var("y", 12));
    err("abs(größe) + abs(lo)", Overflow { offset: 15 });
    err("_tmp1 + x2 + größe2", var("größe2", 13));
    err("ünknown(1)", UnknownFunction { name: "ünknown".into(), offset: 0 });
}

#[test]
fn functions() {
    ok("min(3, 1, 2)", 1);
    ok("max(3, 1, 2)", 3);
    ok("min(5)", 5);
    ok("max(-5)", -5);
    ok("abs(5)", 5);
    ok("clamp(-5, 0, 10)", 0);
    ok("clamp(5, 5, 5)", 5);
    ok("clamp(7, 0, 10)", 7);
    ok("max(lo, -1)", -1);
    ok("max(1, 2) ^ 2", 4);
    ok("-abs(-3)", -3);
    ok("-min(2, 3) ^ 2", -4);
    ok("max(1, 7, 3) - min(4, 2)", 5);
    err("abs(lo)", Overflow { offset: 0 });
    err("clamp(1, 3, 2)", InvalidClampRange { offset: 0 });
    err("2 * clamp(1, 3, 2)", InvalidClampRange { offset: 4 });
}

#[test]
fn calls_are_checked_before_their_arguments() {
    err("min()", arity("min", 0, 0));
    err("max()", arity("max", 0, 0));
    err("abs()", arity("abs", 0, 0));
    err("abs(1, 2)", arity("abs", 2, 0));
    err("clamp(1, 2)", arity("clamp", 2, 0));
    err("clamp(1, 2, 3, 4)", arity("clamp", 4, 0));
    err("abs(1, 1/0)", arity("abs", 2, 0));
    err("nope(1/0)", UnknownFunction { name: "nope".into(), offset: 0 });
    err("MIN(1, 2)", UnknownFunction { name: "MIN".into(), offset: 0 });
    err("x(1)", UnknownFunction { name: "x".into(), offset: 0 });
    err("größe(1)", UnknownFunction { name: "größe".into(), offset: 0 });
    err("abs(1/0)", DivisionByZero { offset: 5 });
    err("clamp(1/0, 3, 2)", DivisionByZero { offset: 7 });
    err("max(y, 1/0)", var("y", 4));
    err("max(1, y, z)", var("y", 7));
    err("max(1/0, y)", DivisionByZero { offset: 5 });
}

#[test]
fn function_names_are_not_reserved() {
    ok("min(min, 2)", 1);
    ok("min + 1", 2);
    ok("min (4, 2)", 2);
    ok("min ( 4 , 2 )", 2);
}

#[test]
fn errors_in_evaluation_order() {
    err("1/0 + y", DivisionByZero { offset: 1 });
    err("y + 1/0", var("y", 0));
    err("y * z", var("y", 0));
}
'''


def verify(ctx):
    ctx.check(ctx.tests_kept("tests/examples.rs"), "tests/examples.rs was changed")
    ctx.write("tests/hidden.rs", HIDDEN)
    ctx.passes(["cargo", "test", "--quiet", "--offline"], timeout=600)
