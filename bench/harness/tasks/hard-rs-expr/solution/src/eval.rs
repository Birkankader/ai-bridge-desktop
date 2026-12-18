//! An expression tree to its value (SPEC.md, sections 4 and 5).

use crate::parser::{BinOp, Expr};
use crate::{Env, EvalError};

/// Evaluates `expr` with the variables of `env`.
pub fn eval(expr: &Expr, env: &Env) -> Result<i64, EvalError> {
    match expr {
        Expr::Number(value) => Ok(*value),
        Expr::Var { name, offset } => env
            .get(name)
            .ok_or_else(|| EvalError::UnknownVariable { name: name.clone(), offset: *offset }),
        Expr::Neg { operand, offset } => {
            let value = eval(operand, env)?;
            value.checked_neg().ok_or(EvalError::Overflow { offset: *offset })
        }
        Expr::Binary { op, left, right, offset } => {
            let a = eval(left, env)?;
            let b = eval(right, env)?;
            binary(*op, a, b, *offset)
        }
        Expr::Call { name, args, offset } => call(name, args, *offset, env),
    }
}

fn binary(op: BinOp, a: i64, b: i64, offset: usize) -> Result<i64, EvalError> {
    let overflow = EvalError::Overflow { offset };
    match op {
        BinOp::Add => a.checked_add(b).ok_or(overflow),
        BinOp::Sub => a.checked_sub(b).ok_or(overflow),
        BinOp::Mul => a.checked_mul(b).ok_or(overflow),
        BinOp::Div => {
            if b == 0 {
                return Err(EvalError::DivisionByZero { offset });
            }
            let quotient = a.checked_div(b).ok_or(overflow)?;
            // Round toward negative infinity: step down when the exact quotient was negative
            // and not whole.
            if a % b != 0 && ((a < 0) != (b < 0)) {
                Ok(quotient - 1)
            } else {
                Ok(quotient)
            }
        }
        BinOp::Rem => {
            if b == 0 {
                return Err(EvalError::DivisionByZero { offset });
            }
            if b == -1 {
                return Ok(0);
            }
            let rem = a % b;
            if rem != 0 && ((rem < 0) != (b < 0)) {
                Ok(rem + b)
            } else {
                Ok(rem)
            }
        }
        BinOp::Pow => {
            if b < 0 {
                return Err(EvalError::NegativeExponent { offset });
            }
            power(a, b).ok_or(overflow)
        }
    }
}

/// `base ^ exponent` for a non-negative exponent of any size, or `None` when it does not fit.
fn power(base: i64, exponent: i64) -> Option<i64> {
    match base {
        0 => Some(if exponent == 0 { 1 } else { 0 }),
        1 => Some(1),
        -1 => Some(if exponent % 2 == 0 { 1 } else { -1 }),
        // |base| >= 2: anything above 2^63 does not fit.
        _ if exponent > 63 => None,
        _ => base.checked_pow(exponent as u32),
    }
}

fn call(name: &str, args: &[Expr], offset: usize, env: &Env) -> Result<i64, EvalError> {
    let arity_ok = match name {
        "min" | "max" => !args.is_empty(),
        "abs" => args.len() == 1,
        "clamp" => args.len() == 3,
        _ => return Err(EvalError::UnknownFunction { name: name.to_string(), offset }),
    };
    if !arity_ok {
        return Err(EvalError::WrongArity { name: name.to_string(), found: args.len(), offset });
    }
    let values = args.iter().map(|arg| eval(arg, env)).collect::<Result<Vec<i64>, _>>()?;
    match name {
        "min" => Ok(*values.iter().min().expect("at least one argument")),
        "max" => Ok(*values.iter().max().expect("at least one argument")),
        "abs" => values[0].checked_abs().ok_or(EvalError::Overflow { offset }),
        _ => {
            let (x, lo, hi) = (values[0], values[1], values[2]);
            if lo > hi {
                return Err(EvalError::InvalidClampRange { offset });
            }
            Ok(x.clamp(lo, hi))
        }
    }
}
