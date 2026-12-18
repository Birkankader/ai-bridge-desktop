use relay_config::{parse, Config, Origin, Problem};

fn error(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn defaults() {
    let config = parse("").unwrap();
    assert_eq!(config, Config::default());
    assert_eq!(config.server.host, "localhost");
    assert_eq!(config.server.port, 7070);
    assert_eq!(config.delivery.backoff_ms, 250);
    assert!(!config.delivery.dedupe);
    assert_eq!(config.delivery.timeout_ms, 2000);
    assert_eq!(config.delivery.retry_limit, 3);
    assert_eq!(config.origin("server.port"), Origin::Default);
}

#[test]
fn retry_limit() {
    let config = parse("[delivery]\nretry_limit = 0\n").unwrap();
    assert_eq!(config.delivery.retry_limit, 0);
    assert_eq!(config.origin("delivery.retry_limit"), Origin::File { line: 2 });
    assert_eq!(parse("[delivery]\nretry_limit = 10").unwrap().delivery.retry_limit, 10);
    assert_eq!(
        error("[delivery]\nretry_limit = 11\n"),
        "line 2: `retry_limit` must be between 0 and 10, got 11"
    );
    assert_eq!(error("[delivery]\nretry_limit = true\n"), "line 2: `retry_limit` must be an integer");
}

#[test]
fn a_full_file() {
    let text = "# relay\n\n[server]\nhost = \"relay.example.com\"\n  port=9000  \n[delivery]\nbackoff_ms = 0\ndedupe = true\ntimeout_ms = 60000\n";
    let config = parse(text).unwrap();
    assert_eq!(config.server.host, "relay.example.com");
    assert_eq!(config.server.port, 9000);
    assert_eq!(config.delivery.backoff_ms, 0);
    assert!(config.delivery.dedupe);
    assert_eq!(config.delivery.timeout_ms, 60000);
    assert_eq!(config.origin("server.port"), Origin::File { line: 5 });
    assert_eq!(config.origin("delivery.timeout_ms"), Origin::File { line: 9 });
}

#[test]
fn crlf_and_repeated_sections() {
    let config = parse("[delivery]\r\nbackoff_ms = 5\r\n[server]\r\nport = 1\r\n[delivery]\r\ntimeout_ms = 100\r\n").unwrap();
    assert_eq!(config.delivery.backoff_ms, 5);
    assert_eq!(config.server.port, 1);
    assert_eq!(config.delivery.timeout_ms, 100);
}

#[test]
fn errors() {
    assert_eq!(error("[server]\nport 80\n"), "line 2: expected `[section]` or `key = value`");
    assert_eq!(error("[client]\n"), "line 1: unknown section `[client]`");
    assert_eq!(error("[server]\ntimeout_ms = 5\n"), "line 2: unknown key `timeout_ms` in `[server]`");
    assert_eq!(error("port = 80\n"), "line 1: `port` is not in a section");
    assert_eq!(
        error("[server]\nport = 80\n\nport = 81\n"),
        "line 4: `port` is set twice (first on line 2)"
    );
    assert_eq!(error("[server]\nport = \"80\"\n"), "line 2: `port` must be an integer");
    assert_eq!(error("[server]\nhost = local\n"), "line 2: `host` must be a string");
    assert_eq!(error("[delivery]\ndedupe = yes\n"), "line 2: `dedupe` must be true or false");
    assert_eq!(error("[server]\nport = 0\n"), "line 2: `port` must be between 1 and 65535, got 0");
    assert_eq!(
        error("[delivery]\ntimeout_ms = 99\n"),
        "line 2: `timeout_ms` must be between 100 and 60000, got 99"
    );
    assert_eq!(error("[server]\nhost = \"\"\n"), "line 2: `host` must not be empty");
    assert_eq!(parse("\n\n[nope]").unwrap_err().line, 3);
}

#[test]
fn flags_override_the_file() {
    let mut config = parse("[delivery]\ntimeout_ms = 500\n").unwrap();
    config.set_from_flag("delivery.timeout_ms", "700", "--timeout-ms").unwrap();
    assert_eq!(config.delivery.timeout_ms, 700);
    assert_eq!(config.origin("delivery.timeout_ms"), Origin::Flag("--timeout-ms".into()));
    assert_eq!(
        config.set_from_flag("server.port", "70000", "--port"),
        Err(Problem::OutOfRange { min: 1, max: 65_535, got: 70000 })
    );
    assert_eq!(config.server.port, 7070);
}
