//! The `relay` program, run as a user runs it.

use std::process::Command;

/// Runs relay in a scratch folder; returns its exit status, standard output and standard error.
fn relay(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_relay"))
        .args(args)
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .output()
        .expect("relay runs");
    (
        output.status.code().expect("relay exits"),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// Writes a config file into the scratch folder relay runs in.
fn write_config(name: &str, text: &str) {
    std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name), text).unwrap();
}

#[test]
fn print_config_defaults() {
    let (status, out, err) = relay(&["--print-config"]);
    assert_eq!((status, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "[server]\nhost = \"localhost\"  # default\nport = 7070  # default\n\n[delivery]\nbackoff_ms = 250  # default\ndedupe = false  # default\nretry_limit = 3  # default\ntimeout_ms = 2000  # default\n"
    );
}

#[test]
fn print_config_with_a_file_and_flags() {
    write_config("cli-print.conf", "[delivery]\nbackoff_ms = 10\ntimeout_ms = 500\n");
    let (status, out, _) = relay(&[
        "--timeout-ms=700",
        "--config",
        "cli-print.conf",
        "--host",
        "relay.example.com",
        "--print-config",
    ]);
    assert_eq!(status, 0);
    assert_eq!(
        out,
        "[server]\nhost = \"relay.example.com\"  # --host\nport = 7070  # default\n\n[delivery]\nbackoff_ms = 10  # line 2\ndedupe = false  # default\nretry_limit = 3  # default\ntimeout_ms = 700  # --timeout-ms\n"
    );
}

#[test]
fn errors() {
    assert_eq!(
        relay(&["--port", "0", "--print-config"]),
        (2, String::new(), "error: --port must be between 1 and 65535, got 0\n".to_string())
    );
    assert_eq!(
        relay(&["--print-config", "--timeout-ms"]),
        (2, String::new(), "error: --timeout-ms needs a value\n".to_string())
    );
    assert_eq!(
        relay(&["--backoff-ms", "soon", "--print-config"]),
        (2, String::new(), "error: --backoff-ms must be an integer\n".to_string())
    );
    write_config("cli-bad.conf", "[server]\nport = 0\n");
    assert_eq!(
        relay(&["--config", "cli-bad.conf", "--print-config"]),
        (
            2,
            String::new(),
            "error: cli-bad.conf: line 2: `port` must be between 1 and 65535, got 0\n".to_string()
        )
    );
}

#[test]
fn simulated_send() {
    let (status, out, err) = relay(&["--simulate-failures", "2", "--backoff-ms", "10", "send", "hello"]);
    assert_eq!((status, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "hello: attempt 1 failed: simulated failure\nhello: waiting 10 ms\nhello: attempt 2 failed: simulated failure\nhello: waiting 20 ms\nhello: delivered on attempt 3\n"
    );
}

#[test]
fn simulated_send_gives_up() {
    let (status, out, err) = relay(&["--simulate-failures", "9", "send", "a"]);
    assert_eq!(status, 1);
    assert_eq!(err, "error: messages not delivered: 1\n");
    assert_eq!(
        out,
        "a: attempt 1 failed: simulated failure\na: waiting 250 ms\na: attempt 2 failed: simulated failure\na: waiting 500 ms\na: attempt 3 failed: simulated failure\na: waiting 1000 ms\na: attempt 4 failed: simulated failure\na: gave up after attempt 4: simulated failure\n"
    );
}

#[test]
fn retry_limit_flag() {
    write_config("cli-retry.conf", "[delivery]\nretry_limit = 0\n");
    let (status, out, _) =
        relay(&["--config", "cli-retry.conf", "--retry-limit=1", "--backoff-ms", "5", "--simulate-failures", "1", "send", "m"]);
    assert_eq!(status, 0);
    assert_eq!(out, "m: attempt 1 failed: simulated failure\nm: waiting 5 ms\nm: delivered on attempt 2\n");
    assert_eq!(
        relay(&["--retry-limit", "11", "--print-config"]),
        (2, String::new(), "error: --retry-limit must be between 0 and 10, got 11\n".to_string())
    );
}

#[test]
fn dedupe() {
    write_config("cli-dedupe.conf", "[delivery]\ndedupe = true\n");
    let (status, out, _) =
        relay(&["--config", "cli-dedupe.conf", "--simulate-failures", "0", "send", "a", "b", "a"]);
    assert_eq!(status, 0);
    assert_eq!(out, "a: delivered on attempt 1\nb: delivered on attempt 1\n");
}
