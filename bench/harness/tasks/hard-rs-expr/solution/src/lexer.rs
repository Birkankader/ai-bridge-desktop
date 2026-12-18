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
pub fn tokenize(input: &str) -> Result<Vec<Token>, EvalError> {
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();
    while let Some(&(offset, ch)) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch.is_ascii_digit() || ch.is_alphabetic() || ch == '_' {
            let number = ch.is_ascii_digit();
            let mut end = offset;
            while let Some(&(at, c)) = chars.peek() {
                let continues = if number { c.is_ascii_digit() } else { c.is_alphanumeric() || c == '_' };
                if !continues {
                    break;
                }
                end = at + c.len_utf8();
                chars.next();
            }
            let text = &input[offset..end];
            let kind = if number {
                TokenKind::Number(text.parse().map_err(|_| EvalError::LiteralTooLarge { offset })?)
            } else {
                TokenKind::Ident(text.to_string())
            };
            tokens.push(Token { kind, offset, text: text.to_string() });
            continue;
        }
        let kind = match ch {
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '^' => TokenKind::Caret,
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            ',' => TokenKind::Comma,
            _ => return Err(EvalError::UnexpectedChar { ch, offset }),
        };
        chars.next();
        tokens.push(Token { kind, offset, text: ch.to_string() });
    }
    Ok(tokens)
}
