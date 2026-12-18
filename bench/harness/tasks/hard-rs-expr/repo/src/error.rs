//! The errors of `evaluate`. SPEC.md says which one is returned when, and where each offset
//! points.

use std::fmt;

/// Why an input could not be evaluated. Every offset is a byte offset into the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// A character that cannot start a token; `offset` is where it starts.
    UnexpectedChar { ch: char, offset: usize },
    /// A number greater than `i64::MAX`; `offset` is where its first digit is.
    LiteralTooLarge { offset: usize },
    /// A token the grammar does not allow there; `found` is its text as written in the input.
    UnexpectedToken { found: String, offset: usize },
    /// The input ended where the grammar needs another token; `offset` is the input's length.
    UnexpectedEnd { offset: usize },
    /// A variable that the `Env` does not have; `offset` is where its name starts.
    UnknownVariable { name: String, offset: usize },
    /// A call of a function that does not exist; `offset` is where its name starts.
    UnknownFunction { name: String, offset: usize },
    /// A call with a number of arguments the function does not take (`found` is the number
    /// given); `offset` is where the function's name starts.
    WrongArity { name: String, found: usize, offset: usize },
    /// `clamp(x, lo, hi)` with `lo > hi`; `offset` is where `clamp` starts.
    InvalidClampRange { offset: usize },
    /// `/` or `%` with a zero divisor; `offset` is the operator's.
    DivisionByZero { offset: usize },
    /// `^` with a negative exponent; `offset` is the `^`'s.
    NegativeExponent { offset: usize },
    /// A result that does not fit in an `i64`; `offset` is the operator's, or for `abs` where
    /// the function's name starts.
    Overflow { offset: usize },
}

impl EvalError {
    /// The byte offset the error points at.
    pub fn offset(&self) -> usize {
        match self {
            EvalError::UnexpectedChar { offset, .. }
            | EvalError::LiteralTooLarge { offset }
            | EvalError::UnexpectedToken { offset, .. }
            | EvalError::UnexpectedEnd { offset }
            | EvalError::UnknownVariable { offset, .. }
            | EvalError::UnknownFunction { offset, .. }
            | EvalError::WrongArity { offset, .. }
            | EvalError::InvalidClampRange { offset }
            | EvalError::DivisionByZero { offset }
            | EvalError::NegativeExponent { offset }
            | EvalError::Overflow { offset } => *offset,
        }
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalError::UnexpectedChar { ch, offset } => {
                write!(f, "unexpected character {ch:?} at byte {offset}")
            }
            EvalError::LiteralTooLarge { offset } => {
                write!(f, "number at byte {offset} is too large")
            }
            EvalError::UnexpectedToken { found, offset } => {
                write!(f, "unexpected `{found}` at byte {offset}")
            }
            EvalError::UnexpectedEnd { offset } => {
                write!(f, "unexpected end of input at byte {offset}")
            }
            EvalError::UnknownVariable { name, offset } => {
                write!(f, "unknown variable `{name}` at byte {offset}")
            }
            EvalError::UnknownFunction { name, offset } => {
                write!(f, "unknown function `{name}` at byte {offset}")
            }
            EvalError::WrongArity { name, found, offset } => {
                write!(f, "`{name}` at byte {offset} cannot take {found} argument(s)")
            }
            EvalError::InvalidClampRange { offset } => {
                write!(f, "`clamp` at byte {offset} has a lower bound above its upper bound")
            }
            EvalError::DivisionByZero { offset } => write!(f, "division by zero at byte {offset}"),
            EvalError::NegativeExponent { offset } => {
                write!(f, "negative exponent at byte {offset}")
            }
            EvalError::Overflow { offset } => write!(f, "overflow at byte {offset}"),
        }
    }
}

impl std::error::Error for EvalError {}

#[cfg(test)]
mod tests {
    use super::EvalError;

    #[test]
    fn display_and_offset() {
        let error = EvalError::WrongArity { name: "abs".into(), found: 2, offset: 4 };
        assert_eq!(error.to_string(), "`abs` at byte 4 cannot take 2 argument(s)");
        assert_eq!(error.offset(), 4);
        let error = EvalError::UnexpectedChar { ch: '$', offset: 7 };
        assert_eq!(error.to_string(), "unexpected character '$' at byte 7");
    }
}
