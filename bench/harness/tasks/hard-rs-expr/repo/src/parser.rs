//! Tokens to an expression tree (SPEC.md, section 3).

use crate::lexer::Token;
use crate::EvalError;

/// A binary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

/// An expression. Every node keeps the offset its errors point at (SPEC.md, sections 4 and 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Number(i64),
    /// A variable; `offset` is where its name starts.
    Var { name: String, offset: usize },
    /// Unary minus; `offset` is the `-`'s.
    Neg { operand: Box<Expr>, offset: usize },
    /// `left op right`; `offset` is the operator's.
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr>, offset: usize },
    /// A function call; `offset` is where the function's name starts.
    Call { name: String, args: Vec<Expr>, offset: usize },
}

/// Parses the whole token list as one expression. `input_len` is the length of the input in
/// bytes, the offset of `UnexpectedEnd`.
pub fn parse(_tokens: &[Token], _input_len: usize) -> Result<Expr, EvalError> {
    todo!("parse")
}
