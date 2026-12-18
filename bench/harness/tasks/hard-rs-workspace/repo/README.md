# relay

`relay` delivers short text messages to a relay server, one line per message over TCP, and tries
again when the server cannot be reached.

    relay --config relay.conf send "build 412 passed" "deploy started"
    relay --print-config

## Crates

| Crate | What it is |
|---|---|
| [`relay-config`](crates/relay-config/README.md) | the config file: its format, its settings with their defaults and limits, and its errors |
| [`relay-core`](crates/relay-core/src/lib.rs) | delivering one message: the attempts, the retries and the pauses between them |
| [`relay-cli`](crates/relay-cli/README.md) | the `relay` program: command-line flags, `--print-config`, `send` |

`relay-cli` reads the config file with `relay-config`, applies the command-line flags on top of
it, and hands each message to `relay-core` with a `Policy` made from the result. `relay-core`
knows nothing about files or flags.

[`relay.conf.example`](relay.conf.example) is a config file with every setting.

## Development

    cargo test
    cargo run -p relay-cli -- --print-config
    cargo run -p relay-cli -- --simulate-failures 2 send hello

Each crate documents its own conventions (error messages, flags, output formats) in its README
or its doc comments; new settings and flags follow them.
