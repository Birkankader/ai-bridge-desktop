# relay-cli

The `relay` program.

    relay [OPTIONS] --print-config
    relay [OPTIONS] send MESSAGE...

## Options

| Option | What it does |
|---|---|
| `--config FILE` | read the settings from `FILE`; without it, from `relay.conf` in the current directory if there is one, else every setting has its default |
| `--host NAME` | sets `server.host` |
| `--port N` | sets `server.port` |
| `--backoff-ms N` | sets `delivery.backoff_ms` |
| `--timeout-ms N` | sets `delivery.timeout_ms` |
| `--retry-limit N` | sets `delivery.retry_limit` |
| `--simulate-failures N` | do not connect to the server; see `send` below |
| `--print-config` | print the settings and stop |
| `-h`, `--help` | print a summary of the options |

### Flags that set a setting

Every flag that sets a setting is listed in `SETTING_FLAGS` (`src/args.rs`) and is named after
the setting's key, with `-` for `_`: `delivery.timeout_ms` is `--timeout-ms`. All of them work
alike:

- The value is the next argument, even when it starts with `-`, or follows `=` in the same
  argument: `--port 80` and `--port=80` are the same.
- The value is read like the setting's value in a config file, with the same type and limits,
  except that a string has no quotes: `--host relay.example.com`.
- The flag wins over the config file, wherever it is on the command line. When a flag is given
  twice, the last one wins.

The config file is read first, then the flags are applied in the order they are given.

## Errors

A wrong command line or config file makes relay print one line to standard error and exit with
status 2:

| Message | When |
|---|---|
| `error: unknown option ARG` | an option relay does not have |
| `error: FLAG needs a value` | a flag that takes a value is the last argument |
| `error: FLAG ` and a problem of the value, as `relay-config` words it | a flag value the setting does not allow: `error: --port must be between 1 and 65535, got 0`, `error: --port must be an integer` |
| `error: FILE: line N: MESSAGE` | an error in the config file, with `relay-config`'s message: ``error: relay.conf: line 2: `port` must be between 1 and 65535, got 0`` |
| `error: FILE: REASON` | the config file cannot be read |
| `error: give --print-config or send MESSAGE...` | nothing to do |

## `--print-config`

Prints every setting as it is after the config file and the flags were applied, in the config
file format: a `[section]` line for each section, with an empty line before each one but the
first, and a `key = value` line for each setting, followed by two spaces and a comment that says
where the value came from:

| Comment | The value came from |
|---|---|
| `# default` | nothing: it is the setting's default |
| `# line N` | line N of the config file |
| `# --flag` | that command-line flag |

The sections and the keys are in the order of `relay-config`'s `SETTINGS`: `[server]`, then
`[delivery]`, and the keys of a section in alphabetical order. With no config file and no flags:

```text
[server]
host = "localhost"  # default
port = 7070  # default

[delivery]
backoff_ms = 250  # default
dedupe = false  # default
retry_limit = 3  # default
timeout_ms = 2000  # default
```

## `send`

`send MESSAGE...` delivers each message in turn with `relay-core`'s retry loop, using a policy
made from the settings. Every argument after `send` is a message. With `dedupe = true` a message
that was already given is skipped.

The server is `host:port`, over TCP: relay writes the message and a `\n`, and reads one line
back. `OK` means delivered and `REJECTED reason` refused; anything else, a timeout or a
connection error is a transient failure.

`send` prints to standard output, for each message:

- `MESSAGE: attempt K failed: REASON` for each failed attempt
- `MESSAGE: waiting MS ms` for each pause before a retry
- then one of `MESSAGE: delivered on attempt K`, `MESSAGE: rejected on attempt K: REASON` or
  `MESSAGE: gave up after attempt K: REASON`

When some messages were not delivered, it then prints `error: messages not delivered: N` to
standard error and exits with status 1; otherwise it exits with status 0.

With `--simulate-failures N` relay does not connect: every message fails `N` times with the
transient error `simulated failure` and is then delivered, and the pauses are printed but not
waited for. With the default settings:

```text
$ relay --simulate-failures 2 send hello
hello: attempt 1 failed: simulated failure
hello: waiting 250 ms
hello: attempt 2 failed: simulated failure
hello: waiting 500 ms
hello: delivered on attempt 3
```
