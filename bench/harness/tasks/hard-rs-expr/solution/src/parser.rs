//! Tokens to an expression tree (SPEC.md, section 3).

use crate::lexer::{Token, TokenKind};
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
pub fn parse(tokens: &[Token], input_len: usize) -> Result<Expr, EvalError> {
    let mut parser = Parser { tokens, pos: 0, input_len };
    let expr = parser.expr()?;
    if parser.peek().is_some() {
        return Err(parser.unexpected());
    }
    Ok(expr)
}

struct Parser<'t> {
    tokens: &'t [Token],
    pos: usize,
    input_len: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&TokenKind> {
        self.tokens.get(self.pos).map(|token| &token.kind)
    }

    fn offset(&self) -> usize {
        self.tokens[self.pos].offset
    }

    /// The error for the token at the current position, or for the end of the input.
    fn unexpected(&self) -> EvalError {
        match self.tokens.get(self.pos) {
            Some(token) => EvalError::UnexpectedToken { found: token.text.clone(), offset: token.offset },
            None => EvalError::UnexpectedEnd { offset: self.input_len },
        }
    }

    fn expect(&mut self, kind: TokenKind) -> Result<(), EvalError> {
        if self.peek() == Some(&kind) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    // expr = term { ("+" | "-") term }
    fn expr(&mut self) -> Result<Expr, EvalError> {
        let mut left = self.term()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::Plus) => BinOp::Add,
                Some(TokenKind::Minus) => BinOp::Sub,
                _ => return Ok(left),
            };
            let offset = self.offset();
            self.pos += 1;
            let right = self.term()?;
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), offset };
        }
    }

    // term = unary { ("*" | "/" | "%") unary }
    fn term(&mut self) -> Result<Expr, EvalError> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::Star) => BinOp::Mul,
                Some(TokenKind::Slash) => BinOp::Div,
                Some(TokenKind::Percent) => BinOp::Rem,
                _ => return Ok(left),
            };
            let offset = self.offset();
            self.pos += 1;
            let right = self.unary()?;
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right), offset };
        }
    }

    // unary = "-" unary | power
    fn unary(&mut self) -> Result<Expr, EvalError> {
        if self.peek() == Some(&TokenKind::Minus) {
            let offset = self.offset();
            self.pos += 1;
            let operand = self.unary()?;
            return Ok(Expr::Neg { operand: Box::new(operand), offset });
        }
        self.power()
    }

    // power = atom [ "^" unary ]
    fn power(&mut self) -> Result<Expr, EvalError> {
        let base = self.atom()?;
        if self.peek() != Some(&TokenKind::Caret) {
            return Ok(base);
        }
        let offset = self.offset();
        self.pos += 1;
        let exponent = self.unary()?;
        Ok(Expr::Binary { op: BinOp::Pow, left: Box::new(base), right: Box::new(exponent), offset })
    }

    // atom = number | identifier "(" [ expr { "," expr } ] ")" | identifier | "(" expr ")"
    fn atom(&mut self) -> Result<Expr, EvalError> {
        let Some(token) = self.tokens.get(self.pos) else {
            return Err(self.unexpected());
        };
        let offset = token.offset;
        match &token.kind {
            TokenKind::Number(value) => {
                self.pos += 1;
                Ok(Expr::Number(*value))
            }
            TokenKind::Ident(name) => {
                let name = name.clone();
                self.pos += 1;
                if self.peek() != Some(&TokenKind::LParen) {
                    return Ok(Expr::Var { name, offset });
                }
                self.pos += 1;
                let mut args = Vec::new();
                if self.peek() == Some(&TokenKind::RParen) {
                    self.pos += 1;
                    return Ok(Expr::Call { name, args, offset });
                }
                loop {
                    args.push(self.expr()?);
                    match self.peek() {
                        Some(TokenKind::Comma) => self.pos += 1,
                        Some(TokenKind::RParen) => {
                            self.pos += 1;
                            return Ok(Expr::Call { name, args, offset });
                        }
                        _ => return Err(self.unexpected()),
                    }
                }
            }
            TokenKind::LParen => {
                self.pos += 1;
                let inner = self.expr()?;
                self.expect(TokenKind::RParen)?;
                Ok(inner)
            }
            _ => Err(self.unexpected()),
        }
    }
}
