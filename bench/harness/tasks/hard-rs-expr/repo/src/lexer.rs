//! Input text to tokens (SPEC.md, section 2).

use crate::EvalError;

/// What a token is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// A number literal and its value.
    Number(i64),
    /// A variable or function name.
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
}

/// One token of the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    /// The byte offset in the input where the token starts.
    pub offset: usize,
    /// The token's text exactly as written in the input.
    pub text: String,
}

/// Splits the whole of `input` into tokens, or returns the first tokenizer error
/// (`UnexpectedChar` or `LiteralTooLarge`).
pub fn tokenize(_input: &str) -> Result<Vec<Token>, EvalError> {
    todo!("tokenize")
}
