import re

CONFIG_TESTS = r'''
use relay_config::{parse, Config, Origin, Problem};

fn error(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn retry_limit_defaults_to_three() {
    assert_eq!(Config::default().delivery.retry_limit, 3);
    let config = parse("").unwrap();
    assert_eq!(config.delivery.retry_limit, 3);
    assert_eq!(config.origin("delivery.retry_limit"), Origin::Default);
    let config = parse("[delivery]\ntimeout_ms = 500\n").unwrap();
    assert_eq!(config.delivery.retry_limit, 3);
    assert_eq!(config.delivery.timeout_ms, 500);
}

#[test]
fn retry_limit_from_the_file() {
    let config = parse("# relay\n[delivery]\nretry_limit = 7\n").unwrap();
    assert_eq!(config.delivery.retry_limit, 7);
    assert_eq!(config.origin("delivery.retry_limit"), Origin::File { line: 3 });
    assert_eq!(parse("[delivery]\nretry_limit = 0").unwrap().delivery.retry_limit, 0);
    assert_eq!(parse("[delivery]\n  retry_limit=10  ").unwrap().delivery.retry_limit, 10);
    let config = parse("[server]\nport = 9000\n[delivery]\nretry_limit = 1\nbackoff_ms = 5\n").unwrap();
    assert_eq!(config.server.port, 9000);
    assert_eq!(config.delivery.retry_limit, 1);
    assert_eq!(config.delivery.backoff_ms, 5);
    assert_eq!(config.delivery.timeout_ms, 2000);
}

#[test]
fn retry_limit_errors() {
    assert_eq!(
        error("[delivery]\n\nretry_limit = 11\n"),
        "line 3: `retry_limit` must be between 0 and 10, got 11"
    );
    assert_eq!(
        error("[delivery]\nretry_limit = -1\n"),
        "line 2: `retry_limit` must be between 0 and 10, got -1"
    );
    assert_eq!(error("[delivery]\nretry_limit = \"3\"\n"), "line 2: `retry_limit` must be an integer");
    assert_eq!(error("[delivery]\nretry_limit = three\n"), "line 2: `retry_limit` must be an integer");
    assert_eq!(
        error("[delivery]\nretry_limit = 2\nbackoff_ms = 1\nretry_limit = 2\n"),
        "line 4: `retry_limit` is set twice (first on line 2)"
    );
    assert_eq!(error("[server]\nretry_limit = 2\n"), "line 2: unknown key `retry_limit` in `[server]`");
    assert_eq!(error("retry_limit = 2\n"), "line 1: `retry_limit` is not in a section");
    assert_eq!(parse("[delivery]\nretry_limit = 99").unwrap_err().line, 2);
}

#[test]
fn retry_limit_from_a_flag() {
    let mut config = parse("[delivery]\nretry_limit = 1\n").unwrap();
    config.set_from_flag("delivery.retry_limit", "5", "--retry-limit").unwrap();
    assert_eq!(config.delivery.retry_limit, 5);
    assert_eq!(config.origin("delivery.retry_limit"), Origin::Flag("--retry-limit".into()));
    assert_eq!(
        config.set_from_flag("delivery.retry_limit", "11", "--retry-limit"),
        Err(Problem::OutOfRange { min: 0, max: 10, got: 11 })
    );
    assert_eq!(config.delivery.retry_limit, 5);
}

#[test]
fn settings_table_stays_sorted() {
    let delivery: Vec<&str> = relay_config::SETTINGS
        .iter()
        .filter(|setting| setting.section == "delivery")
        .map(|setting| setting.key)
        .collect();
    assert_eq!(delivery, ["backoff_ms", "dedupe", "retry_limit", "timeout_ms"]);
}
'''

CORE_TESTS = r'''
use relay_core::{deliver, Delivered, DeliveryError, Policy, SendError, Sleep, Transport, MAX_PAUSE_MS};

/// Fails transiently `failures` times, then succeeds; records the timeouts it was given.
struct Flaky {
    failures: u32,
    calls: u32,
    timeouts: Vec<u64>,
}

impl Transport for Flaky {
    fn send(&mut self, _message: &str, timeout_ms: u64) -> Result<(), SendError> {
        self.calls += 1;
        self.timeouts.push(timeout_ms);
        if self.calls <= self.failures {
            Err(SendError::Transient(format!("down {}", self.calls)))
        } else {
            Ok(())
        }
    }
}

/// Fails transiently `transient` times, then permanently.
struct ThenRefuses {
    transient: u32,
    calls: u32,
}

impl Transport for ThenRefuses {
    fn send(&mut self, _message: &str, _timeout_ms: u64) -> Result<(), SendError> {
        self.calls += 1;
        if self.calls <= self.transient {
            Err(SendError::Transient("busy".into()))
        } else {
            Err(SendError::Permanent("refused".into()))
        }
    }
}

#[derive(Default)]
struct Pauses(Vec<u64>);

impl Sleep for Pauses {
    fn sleep(&mut self, ms: u64) {
        self.0.push(ms);
    }
}

fn run(policy: &Policy, failures: u32) -> (Result<Delivered, DeliveryError>, u32, Vec<u64>) {
    let mut transport = Flaky { failures, calls: 0, timeouts: Vec::new() };
    let mut pauses = Pauses::default();
    let result = deliver(policy, "m", &mut transport, &mut pauses);
    assert!(transport.timeouts.iter().all(|&t| t == policy.timeout_ms));
    (result, transport.calls, pauses.0)
}

#[test]
fn the_default_is_three_retries() {
    assert_eq!(Policy::default().retry_limit, 3);
    let (result, _, pauses) = run(&Policy::default(), 3);
    assert_eq!(result, Ok(Delivered { attempts: 4 }));
    assert_eq!(pauses, vec![250, 500, 1000]);
    let (result, calls, _) = run(&Policy::default(), 4);
    assert_eq!(result, Err(DeliveryError::GaveUp { attempts: 4, reason: "down 4".into() }));
    assert_eq!(calls, 4);
}

#[test]
fn zero_means_one_attempt() {
    let policy = Policy { retry_limit: 0, ..Policy::default() };
    let (result, calls, pauses) = run(&policy, 1);
    assert_eq!(result, Err(DeliveryError::GaveUp { attempts: 1, reason: "down 1".into() }));
    assert_eq!(calls, 1);
    assert!(pauses.is_empty());
    assert_eq!(run(&policy, 0).0, Ok(Delivered { attempts: 1 }));
}

#[test]
fn every_limit() {
    for limit in 0..=10u32 {
        let policy = Policy { retry_limit: limit, backoff_ms: 100, timeout_ms: 900, ..Policy::default() };
        let expected: Vec<u64> = (0..limit).map(|k| (100u64 << k).min(MAX_PAUSE_MS)).collect();

        let (result, calls, pauses) = run(&policy, limit);
        assert_eq!(result, Ok(Delivered { attempts: limit + 1 }), "limit {limit}");
        assert_eq!(calls, limit + 1);
        assert_eq!(pauses, expected, "limit {limit}");

        let (result, calls, pauses) = run(&policy, limit + 1);
        let reason = format!("down {}", limit + 1);
        assert_eq!(result, Err(DeliveryError::GaveUp { attempts: limit + 1, reason }), "limit {limit}");
        assert_eq!(calls, limit + 1);
        assert_eq!(pauses, expected, "limit {limit}");

        let (result, calls, _) = run(&policy, 1000);
        assert!(matches!(result, Err(DeliveryError::GaveUp { attempts, .. }) if attempts == limit + 1));
        assert_eq!(calls, limit + 1);
    }
}

#[test]
fn pauses_double_up_to_the_cap() {
    let policy = Policy { retry_limit: 10, backoff_ms: 100, ..Policy::default() };
    assert_eq!(run(&policy, 100).2, vec![100, 200, 400, 800, 1600, 3200, 6400, 12_800, 25_600, 30_000]);
    let policy = Policy { retry_limit: 10, backoff_ms: 10_000, ..Policy::default() };
    let mut expected = vec![10_000, 20_000];
    expected.extend([30_000; 8]);
    assert_eq!(run(&policy, 100).2, expected);
    let policy = Policy { retry_limit: 10, backoff_ms: 0, ..Policy::default() };
    assert_eq!(run(&policy, 100).2, vec![0; 10]);
}

#[test]
fn permanent_failures_are_never_retried() {
    for limit in [0, 3, 10] {
        let policy = Policy { retry_limit: limit, ..Policy::default() };
        let mut pauses = Pauses::default();
        let mut transport = ThenRefuses { transient: 0, calls: 0 };
        let result = deliver(&policy, "m", &mut transport, &mut pauses);
        assert_eq!(result, Err(DeliveryError::Rejected { attempts: 1, reason: "refused".into() }));
        assert_eq!(transport.calls, 1);
        assert!(pauses.0.is_empty());
    }
    let policy = Policy { retry_limit: 5, backoff_ms: 7, ..Policy::default() };
    let mut pauses = Pauses::default();
    let mut transport = ThenRefuses { transient: 2, calls: 0 };
    let result = deliver(&policy, "m", &mut transport, &mut pauses);
    assert_eq!(result, Err(DeliveryError::Rejected { attempts: 3, reason: "refused".into() }));
    assert_eq!(pauses.0, vec![7, 14]);
}
'''

CLI_TESTS = r'''
use std::process::Command;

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

fn write_config(name: &str, text: &str) {
    std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name), text).unwrap();
}

fn printed(backoff: &str, retry: &str) -> String {
    format!(
        "[server]\nhost = \"localhost\"  # default\nport = 7070  # default\n\n[delivery]\nbackoff_ms = {backoff}\ndedupe = false  # default\nretry_limit = {retry}\ntimeout_ms = 2000  # default\n"
    )
}

fn failure(status: i32, stderr: &str) -> (i32, String, String) {
    (status, String::new(), stderr.to_string())
}

#[test]
fn print_config_shows_retry_limit_in_its_place() {
    assert_eq!(relay(&["--print-config"]), (0, printed("250  # default", "3  # default"), String::new()));
}

#[test]
fn the_flag_wins_over_the_file() {
    write_config("hidden-retry.conf", "[delivery]\nretry_limit = 1\nbackoff_ms = 10\n");
    assert_eq!(
        relay(&["--config", "hidden-retry.conf", "--print-config"]),
        (0, printed("10  # line 3", "1  # line 2"), String::new())
    );
    assert_eq!(
        relay(&["--retry-limit", "4", "--config", "hidden-retry.conf", "--print-config"]),
        (0, printed("10  # line 3", "4  # --retry-limit"), String::new())
    );
    assert_eq!(
        relay(&["--config", "hidden-retry.conf", "--print-config", "--retry-limit=6"]),
        (0, printed("10  # line 3", "6  # --retry-limit"), String::new())
    );
    assert_eq!(
        relay(&["--retry-limit=2", "--retry-limit", "0", "--print-config"]),
        (0, printed("250  # default", "0  # --retry-limit"), String::new())
    );
}

#[test]
fn flag_errors() {
    assert_eq!(
        relay(&["--retry-limit", "11", "--print-config"]),
        failure(2, "error: --retry-limit must be between 0 and 10, got 11\n")
    );
    assert_eq!(
        relay(&["--retry-limit", "-1", "--print-config"]),
        failure(2, "error: --retry-limit must be between 0 and 10, got -1\n")
    );
    assert_eq!(
        relay(&["--retry-limit=x", "--print-config"]),
        failure(2, "error: --retry-limit must be an integer\n")
    );
    assert_eq!(
        relay(&["--print-config", "--retry-limit"]),
        failure(2, "error: --retry-limit needs a value\n")
    );
    write_config("hidden-bad-retry.conf", "[delivery]\nretry_limit = 12\n");
    assert_eq!(
        relay(&["--config", "hidden-bad-retry.conf", "--retry-limit", "2", "--print-config"]),
        failure(2, "error: hidden-bad-retry.conf: line 2: `retry_limit` must be between 0 and 10, got 12\n")
    );
}

fn attempts(message: &str, pauses: &[u64], end: &str) -> String {
    let mut out = String::new();
    for (k, pause) in pauses.iter().enumerate() {
        out += &format!("{message}: attempt {} failed: simulated failure\n{message}: waiting {pause} ms\n", k + 1);
    }
    out + end
}

#[test]
fn send_uses_the_retry_limit() {
    write_config("hidden-send.conf", "[delivery]\nretry_limit = 1\nbackoff_ms = 10\n");
    assert_eq!(
        relay(&["--config", "hidden-send.conf", "--retry-limit", "4", "--simulate-failures", "4", "send", "m"]),
        (0, attempts("m", &[10, 20, 40, 80], "m: delivered on attempt 5\n"), String::new())
    );
    assert_eq!(
        relay(&["--config", "hidden-send.conf", "--simulate-failures", "4", "send", "m"]),
        (
            1,
            attempts(
                "m",
                &[10],
                "m: attempt 2 failed: simulated failure\nm: gave up after attempt 2: simulated failure\n"
            ),
            "error: messages not delivered: 1\n".to_string()
        )
    );
    assert_eq!(
        relay(&["--retry-limit", "0", "--simulate-failures", "1", "send", "a", "b"]),
        (
            1,
            "a: attempt 1 failed: simulated failure\na: gave up after attempt 1: simulated failure\nb: attempt 1 failed: simulated failure\nb: gave up after attempt 1: simulated failure\n".to_string(),
            "error: messages not delivered: 2\n".to_string()
        )
    );
    let mut pauses = vec![10_000, 20_000];
    pauses.extend([30_000; 8]);
    assert_eq!(
        relay(&["--retry-limit", "10", "--backoff-ms", "10000", "--simulate-failures", "10", "send", "m"]),
        (0, attempts("m", &pauses, "m: delivered on attempt 11\n"), String::new())
    );
    assert_eq!(
        relay(&["--simulate-failures", "3", "--backoff-ms", "1", "send", "m"]),
        (0, attempts("m", &[1, 2, 4], "m: delivered on attempt 4\n"), String::new())
    );
}
'''

PRINTED_DEFAULTS = (
    '[server]\nhost = "localhost"  # default\nport = 7070  # default\n\n'
    '[delivery]\nbackoff_ms = 250  # default\ndedupe = false  # default\n'
    'retry_limit = 3  # default\ntimeout_ms = 2000  # default\n'
)

PRINTED_OVERRIDE = (
    '[server]\nhost = "localhost"  # default\nport = 7070  # default\n\n'
    '[delivery]\nbackoff_ms = 5  # line 4\ndedupe = false  # default\n'
    'retry_limit = 2  # --retry-limit\ntimeout_ms = 2000  # default\n'
)

SEND_OVERRIDE = (
    "job: attempt 1 failed: simulated failure\njob: waiting 5 ms\n"
    "job: attempt 2 failed: simulated failure\njob: waiting 10 ms\n"
    "job: attempt 3 failed: simulated failure\njob: gave up after attempt 3: simulated failure\n"
)


def tests_mention_retry_limit(ctx):
    """Some test the agent added (outside the hidden files) is about the new setting."""
    for rel in ctx.files():
        if not rel.endswith(".rs") or rel.endswith("tests/hidden.rs"):
            continue
        text = ctx.read(rel)
        if "/tests/" in "/" + rel:
            tests = text
        else:
            index = text.find("#[cfg(test)]")
            tests = "" if index == -1 else text[index:]
        if re.search(r"retry[_-]limit", tests):
            return True
    return False


def verify(ctx):
    ctx.check(tests_mention_retry_limit(ctx), "no test was added for retry_limit")
    ctx.write("crates/relay-config/tests/hidden.rs", CONFIG_TESTS)
    ctx.write("crates/relay-core/tests/hidden.rs", CORE_TESTS)
    ctx.write("crates/relay-cli/tests/hidden.rs", CLI_TESTS)
    ctx.passes(["cargo", "test", "--quiet", "--offline"], timeout=900)

    # The program itself, as a user runs it from the workspace.
    ctx.passes(["cargo", "build", "--quiet", "--offline", "-p", "relay-cli"], timeout=600)
    ctx.write("hidden-override.conf", "# hidden\n[delivery]\nretry_limit = 9\nbackoff_ms = 5\n")
    ctx.write("hidden-invalid.conf", "[server]\nhost = \"h\"\n[delivery]\nretry_limit = 11\n")

    def relay(*args):
        result = ctx.run(["cargo", "run", "--quiet", "--offline", "-p", "relay-cli", "--", *args], timeout=300)
        return result.returncode, ctx.normalized(result.stdout), ctx.normalized(result.stderr).strip()

    def last_line(text):
        lines = text.strip().splitlines()
        return lines[-1] if lines else ""

    status, out, err = relay("--print-config")
    ctx.check((status, out) == (0, PRINTED_DEFAULTS), f"relay --print-config printed:\n{out}{err}")

    status, out, err = relay("--retry-limit", "2", "--config", "hidden-override.conf", "--print-config")
    ctx.check((status, out) == (0, PRINTED_OVERRIDE),
              f"relay --retry-limit 2 --config hidden-override.conf --print-config printed:\n{out}{err}")

    status, out, err = relay("--config", "hidden-override.conf", "--retry-limit=2",
                             "--simulate-failures", "5", "send", "job")
    ctx.check(status == 1 and out == SEND_OVERRIDE and last_line(err) == "error: messages not delivered: 1",
              f"send with --retry-limit=2 over the file's 9 exited {status} and printed:\n{out}{err}")

    status, out, err = relay("--retry-limit", "11", "--print-config")
    ctx.check(status == 2 and out == "" and last_line(err) == "error: --retry-limit must be between 0 and 10, got 11",
              f"relay --retry-limit 11 exited {status}: {out}{err}")

    status, out, err = relay("--config", "hidden-invalid.conf", "--print-config")
    expected = "error: hidden-invalid.conf: line 4: `retry_limit` must be between 0 and 10, got 11"
    ctx.check(status == 2 and last_line(err) == expected, f"an invalid retry_limit in the file gave {status}: {out}{err}")
