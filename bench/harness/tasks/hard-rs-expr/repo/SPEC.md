# The intcalc expression language

This is the specification of `intcalc::evaluate(input, env)`. It reads one expression from
`input`, evaluates it with 64-bit signed integers (`i64`) and returns its value or one error.

Every error carries an **offset**: a byte offset into `input`, as used for slicing a `str`. A
character that takes several bytes in UTF-8 counts with all of its bytes: in `größe + $` the `$`
is at offset 10, not 8. Each error below says what its offset points at.

## 1. Phases

`evaluate` works in three phases, each over the whole input before the next one starts:

1. **Tokenizing** splits the whole input into tokens (section 2).
2. **Parsing** builds one expression from the whole token list (section 3).
3. **Evaluating** computes its value (sections 4 and 5).

If a phase fails, its first error is returned and the later phases do not run. So in
`1/0 + $` the tokenizer rejects `$` before anything is divided, and in `x + )` the parser
rejects `)` before `x` is looked up.

## 2. Tokens

Whitespace (any character for which Rust's `char::is_whitespace` is true) separates tokens and
is otherwise ignored. It may appear between any two tokens and is never required.

| Token | Form |
|---|---|
| number | one or more ASCII digits `0`–`9`; leading zeros are allowed (`007` is 7) |
| identifier | a letter (`char::is_alphabetic`) or `_`, followed by any number of characters that are letters or digits (`char::is_alphanumeric`) or `_` |
| operator | `+` `-` `*` `/` `%` `^` |
| punctuation | `(` `)` `,` |

Tokens are taken greedily from left to right: a number ends at the first character that is not
an ASCII digit and an identifier at the first character that cannot continue it. So `2x` is the
number `2` followed by the identifier `x`, while `x2` is one identifier. There is no `**`
operator: `**` is two `*` tokens.

Tokenizer errors:

- `UnexpectedChar { ch, offset }`: a character that cannot start a token, such as `$`, `#`, `.`,
  `=` or `€`. `offset` is where that character starts.
- `LiteralTooLarge { offset }`: a number whose value is greater than `i64::MAX`
  (9223372036854775807). `offset` is where its first digit is.

There are no negative literals: `-5` is unary minus applied to `5`. Since `9223372036854775808`
is too large, `-9223372036854775808` is a `LiteralTooLarge` error at offset 1; the smallest
`i64` can be computed as `-9223372036854775807 - 1`.

## 3. Grammar

```text
expr  = term  { ("+" | "-") term }
term  = unary { ("*" | "/" | "%") unary }
unary = "-" unary | power
power = atom [ "^" unary ]
atom  = number
      | identifier "(" [ expr { "," expr } ] ")"
      | identifier
      | "(" expr ")"
```

The whole input must be exactly one `expr`.

What this means:

- `+` and `-` bind loosest, then `*`, `/` and `%`. All five are left-associative:
  `10 - 2 - 3` is `(10 - 2) - 3`, and `2 * 3 % 4` is `(2 * 3) % 4`.
- Unary minus binds tighter than `*`, `/` and `%` but looser than `^`: `-7 / 2` is `(-7) / 2`,
  and `-2 ^ 2` is `-(2 ^ 2)`, which is -4.
- `^` is right-associative: `2 ^ 3 ^ 2` is `2 ^ (3 ^ 2)`, which is 512. Its right operand may
  start with unary minus: `2 ^ -1` parses (and fails when evaluated, see section 4), and
  `2 ^ --1` is `2 ^ 1`.
- There is no unary plus: `+1` is an error.
- An identifier directly followed by `(` (whitespace between them allowed) is a function call;
  anywhere else an identifier is a variable. `min (1, 2)` is a call.
- Arguments are separated by commas; there is no trailing comma. `f()` is a call with no
  arguments.

Parser errors:

- `UnexpectedToken { found, offset }`: the first token at which the input stops matching the
  grammar. `found` is that token's text exactly as written in the input, and `offset` is where it
  starts. For example `1 2` fails at `2`, `1 + * 2` at `*`, `min(1,)` at `)`, and `(1))` at the
  last `)`.
- `UnexpectedEnd { offset }`: the input ends where the grammar needs another token, as in the
  empty input, `1 +`, `(1` or `min(1,`. `offset` is the length of the input in bytes, trailing whitespace
  included.

## 4. Evaluation

The operands of an operator, and the arguments of a call, are evaluated from left to right, and
before the operator or function itself is applied. The first error met in that order is
returned: `x + 1/0` reports the unknown variable `x`, and `1/0 + x` the division by zero.

All arithmetic is exact on `i64`. A result that does not fit in an `i64` is an `Overflow` error;
nothing wraps around or saturates.

| Expression | Value | Errors, and the token their offset points at |
|---|---|---|
| `a + b`, `a - b`, `a * b` | the exact result | `Overflow`: the operator |
| `-a` | the negation of `a` | `Overflow` when `a` is `i64::MIN`: the `-` |
| `a / b` | the quotient rounded toward negative infinity: `7 / 2` is 3, `-7 / 2` is -4, `7 / -2` is -4, `-7 / -2` is 3 | `DivisionByZero` when `b` is 0; `Overflow` when the quotient does not fit (only `i64::MIN / -1`): the `/` |
| `a % b` | `a - b * (a / b)` with `/` as above, so a non-zero result has the sign of `b`: `7 % 2` is 1, `-7 % 2` is 1, `7 % -2` is -1, `-7 % -2` is -1. `i64::MIN % -1` is 0 | `DivisionByZero` when `b` is 0: the `%` |
| `a ^ b` | `a` to the power `b`. `x ^ 0` is 1 for every `x`, `0 ^ 0` included. Every exponent from 0 to `i64::MAX` is allowed: `1 ^ 9223372036854775807` is 1 | `NegativeExponent` when `b` is negative; `Overflow` when the result does not fit: the `^` |

A variable is looked up in the `Env` by its exact name (names are case-sensitive). A name that
is not there is `UnknownVariable { name, offset }`, with the offset of the identifier.

## 5. Functions

| Function | Arguments | Value |
|---|---|---|
| `min(a, …)` | one or more | the smallest argument |
| `max(a, …)` | one or more | the largest argument |
| `abs(a)` | exactly one | the absolute value of `a`; `Overflow` when `a` is `i64::MIN` |
| `clamp(x, lo, hi)` | exactly three | `lo` when `x < lo`, `hi` when `x > hi`, otherwise `x`; `InvalidClampRange` when `lo > hi` |

Function names are case-sensitive and are not reserved: a variable may be called `min`, so with
`min` set to 1 in the `Env`, `min(min, 2)` is 1 and `min + 1` is 2.

A call is checked **before** its arguments are evaluated:

1. If the name is not one of the four functions above: `UnknownFunction { name, offset }`. This
   holds for a name that is also a variable: `x(1)` is an unknown function even when `x` is set.
2. If the number of arguments is not allowed for that function:
   `WrongArity { name, found, offset }`, where `found` is the number of arguments given.

Then the arguments are evaluated from left to right, and then the function is applied, which can
fail with `Overflow` (`abs`) or `InvalidClampRange` (`clamp`).

The offset of every error of a call (`UnknownFunction`, `WrongArity`, and `Overflow` or
`InvalidClampRange` from the function itself) is where the function's name starts. Errors from
inside an argument keep their own offsets.

So `abs(1, 1/0)` is `WrongArity`, `nope(1/0)` is `UnknownFunction`, `abs(1/0)` is
`DivisionByZero` at the `/`, and `clamp(1/0, 3, 2)` is `DivisionByZero` too, because the range
is only checked once the arguments have values.

## 6. Examples

| Input | Result |
|---|---|
| `2 + 3 * 4` | 14 |
| `2 * 3 ^ 2` | 18 |
| `-3 ^ 2` | -9 |
| `(-3) ^ 2` | 9 |
| `2 ^ 3 ^ 2` | 512 |
| `100 / 7 % 4` | 2 |
| `max(1, 7, 3) - min(4, 2)` | 5 |
| `clamp(15, 0, 10)` | 10 |
| `1 +` | `UnexpectedEnd { offset: 3 }` |
| `1 # 2` | `UnexpectedChar { ch: '#', offset: 2 }` |
| `2 ^ 63` | `Overflow { offset: 2 }` |
| `max()` | `WrongArity { name: "max", found: 0, offset: 0 }` |
