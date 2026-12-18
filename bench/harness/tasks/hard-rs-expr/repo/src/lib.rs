//! `intcalc` evaluates integer expressions such as `max(a, b) * 2 ^ n - 1`.
//!
//! The language is specified in `SPEC.md` at the root of the crate: its tokens, its grammar with
//! precedence and associativity, the arithmetic, the functions, and every error with its offset.
//!
//! ```
//! use intcalc::{evaluate, Env};
//!
//! let env = Env::new().with("width", 12).with("height", 5);
//! assert_eq!(evaluate("width * height - 1", &env), Ok(59));
//! ```

mod error;
mod eval;
mod lexer;
mod parser;

pub use error::EvalError;

use std::collections::HashMap;

/// The variables an expression can read. Names are case-sensitive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Env {
    values: HashMap<String, i64>,
}

impl Env {
    /// An environment with no variables.
    pub fn new() -> Env {
        Env::default()
    }

    /// This environment with `name` set to `value`, for building one in a single expression.
    pub fn with(mut self, name: &str, value: i64) -> Env {
        self.set(name, value);
        self
    }

    /// Sets `name` to `value`, replacing an earlier value.
    pub fn set(&mut self, name: &str, value: i64) {
        self.values.insert(name.to_string(), value);
    }

    /// The value of `name`, if it is set.
    pub fn get(&self, name: &str) -> Option<i64> {
        self.values.get(name).copied()
    }
}

/// Evaluates `input` as specified in `SPEC.md`, reading variables from `env`.
///
/// The three phases run one after the other over the whole input: tokenizing, parsing and
/// evaluating. The first error of the first phase that fails is returned.
pub fn evaluate(input: &str, env: &Env) -> Result<i64, EvalError> {
    let tokens = lexer::tokenize(input)?;
    let expr = parser::parse(&tokens, input.len())?;
    eval::eval(&expr, env)
}

#[cfg(test)]
mod tests {
    use super::Env;

    #[test]
    fn env_set_and_get() {
        let mut env = Env::new().with("a", 1);
        env.set("b", 2);
        env.set("a", 3);
        assert_eq!(env.get("a"), Some(3));
        assert_eq!(env.get("b"), Some(2));
        assert_eq!(env.get("A"), None);
    }
}
