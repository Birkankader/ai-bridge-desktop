//! An expression tree to its value (SPEC.md, sections 4 and 5).

use crate::parser::Expr;
use crate::{Env, EvalError};

/// Evaluates `expr` with the variables of `env`.
pub fn eval(_expr: &Expr, _env: &Env) -> Result<i64, EvalError> {
    todo!("eval")
}
