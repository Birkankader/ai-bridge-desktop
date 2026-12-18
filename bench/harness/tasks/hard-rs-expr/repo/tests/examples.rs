use intcalc::{evaluate, Env, EvalError};

#[test]
fn arithmetic() {
    let env = Env::new();
    assert_eq!(evaluate("1 + 2 * 3", &env), Ok(7));
    assert_eq!(evaluate("(1 + 2) * 3", &env), Ok(9));
    assert_eq!(evaluate("2 ^ 10", &env), Ok(1024));
    assert_eq!(evaluate("2 + 3 * 4", &env), Ok(14));
    assert_eq!(evaluate("(-3) ^ 2", &env), Ok(9));
}

#[test]
fn variables_and_functions() {
    let env = Env::new().with("x", 21);
    assert_eq!(evaluate("x * 2", &env), Ok(42));
    assert_eq!(evaluate("max(1, x, 3)", &env), Ok(21));
    assert_eq!(evaluate("abs(-4)", &env), Ok(4));
    assert_eq!(evaluate("clamp(15, 0, 10)", &env), Ok(10));
}

#[test]
fn errors() {
    let env = Env::new();
    assert_eq!(evaluate("1 / 0", &env), Err(EvalError::DivisionByZero { offset: 2 }));
    assert_eq!(evaluate("1 +", &env), Err(EvalError::UnexpectedEnd { offset: 3 }));
    assert_eq!(
        evaluate("y", &env),
        Err(EvalError::UnknownVariable { name: "y".into(), offset: 0 })
    );
    assert_eq!(
        evaluate("1 # 2", &env),
        Err(EvalError::UnexpectedChar { ch: '#', offset: 2 })
    );
}
