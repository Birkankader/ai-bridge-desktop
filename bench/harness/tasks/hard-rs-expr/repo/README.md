# intcalc

Evaluate integer expressions such as `max(a, b) * 2 ^ n - 1`, for configuration files and
command lines where a full scripting language would be too much.

```rust
use intcalc::{evaluate, Env};

let env = Env::new().with("width", 12).with("height", 5);
assert_eq!(evaluate("width * height - 1", &env), Ok(59));
```

- 64-bit signed integers only; overflow and division by zero are errors, never wrapped values.
- `+ - * / % ^`, unary minus and parentheses, with the usual precedence (`^` binds tightest and
  is right-associative).
- The functions `min`, `max`, `abs` and `clamp`.
- Variables come from an `Env`.
- Every error says where in the input it is, as a byte offset, so a caller can underline it.

The language is specified in [SPEC.md](SPEC.md). Where the code and SPEC.md disagree, SPEC.md is
right.

## Layout

| File | What it does |
|---|---|
| `src/lib.rs` | `evaluate` and `Env` |
| `src/lexer.rs` | input text to tokens |
| `src/parser.rs` | tokens to an expression tree |
| `src/eval.rs` | the expression tree to a value |
| `src/error.rs` | `EvalError` |

## Tests

    cargo test
