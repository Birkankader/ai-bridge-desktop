# relay-config

The config file of relay: its format, its settings, and the errors it reports.

```rust
let config = relay_config::parse("[server]\nport = 9000\n").unwrap();
assert_eq!(config.server.port, 9000);
assert_eq!(config.delivery.timeout_ms, 2000); // the default
```

## Format

The file is UTF-8 text, read line by line. Each line, with spaces around it ignored, is one of:

- empty, or a comment starting with `#` (a whole line only; there are no comments after a value)
- a section header: `[name]`
- a setting: `key = value`, in the section of the last header above it

A value is an integer (`250`, `-1`), a string in double quotes (`"relay.example.com"`, no escapes)
or `true` / `false`. Each setting has one type, and may be set once in a file; a section may
appear more than once. A setting that is not in the file has its default.

## Settings

| Section | Key | Type | Default | Allowed |
|---|---|---|---|---|
| `server` | `host` | string | `"localhost"` | not empty |
| `server` | `port` | integer | `7070` | 1 to 65535 |
| `delivery` | `backoff_ms` | integer | `250` | 0 to 10000 |
| `delivery` | `dedupe` | boolean | `false` | |
| `delivery` | `retry_limit` | integer | `3` | 0 to 10 |
| `delivery` | `timeout_ms` | integer | `2000` | 100 to 60000 |

Every setting is described once, in `SETTINGS` (`src/schema.rs`): its section, key, type,
default and limits. The parser, the defaults, the command-line flags of `relay-cli` and
`--print-config` all work from that table, in its order: by section, and alphabetically by key
within a section. The rest of relay names a setting `section.key`, such as `delivery.timeout_ms`.

## Errors

`parse` stops at the first error. A `ConfigError` has the number of the line it is on (counting
from 1) and displays as `line N: ` followed by one of these messages:

| Message | When |
|---|---|
| ``expected `[section]` or `key = value` `` | a line that is none of the forms above |
| ``unknown section `[name]` `` | a section relay does not have |
| ``unknown key `key` in `[section]` `` | a key that section does not have |
| `` `key` is not in a section `` | a setting before the first section header |
| `` `key` is set twice (first on line M) `` | a setting given a second time |
| `` `key` must be an integer `` | a value of the wrong type for an integer setting (also `a string`, `true or false`) |
| `` `key` must be between MIN and MAX, got V `` | an integer outside the setting's limits |
| `` `key` must not be empty `` | an empty string for a string setting |

For example: ``line 7: `port` must be between 1 and 65535, got 0``.

The last three messages, without the key, are the `Problem`s of a value. `relay-cli` reports a
bad flag value with the same words (`error: --port must be between 1 and 65535, got 0`).
