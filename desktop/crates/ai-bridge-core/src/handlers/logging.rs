//! `LOG_BATCH`: the webview's console output, shipped over IPC.
//!
//! In the Node backend this travelled on a dedicated `/logs` WebSocket (`log-ws.ts`) and the
//! logger wrote it into `server.log` beside the backend's own lines. There is no socket now: the
//! webview's `LogForwarder` sends `{ type: 'LOG_BATCH', payload: { entries: [{ level, source,
//! sessionId, message, timestamp }] } }` as a fire-and-forget message, and the entries are written
//! through `tracing` with the target `webview`, which the app routes to `webview.log` so a chatty
//! console cannot drown the backend's own log.
//!
//! Every entry is kept, whatever its level: `Logger.handleWebViewLogs` wrote all of them and had no
//! level filter. The event carries the fields the file line is built from - `console_level` (the
//! word `server.log` shows: `LOG`, `INFO`, `WARN`, `ERROR`, `DEBUG`), `source`, `session` (empty
//! when the page had none) and `client_ts` (the page's `Date.now()`, which the line shows instead
//! of the arrival time) - and the app's `webview.log` layer ignores the `AI_BRIDGE_LOG` level for
//! this target (`src-tauri/src/logging.rs`).

use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;

/// Entries accepted per batch, and characters kept per message: a runaway page cannot fill the disk
/// through one message.
const MAX_ENTRIES_PER_BATCH: usize = 1_000;
const MAX_MESSAGE_CHARS: usize = 32 * 1024;

fn clip(message: &str) -> String {
    match message.char_indices().nth(MAX_MESSAGE_CHARS) {
        Some((cut, _)) => format!(
            "{}...[truncated: over {MAX_MESSAGE_CHARS} characters]",
            &message[..cut]
        ),
        None => message.to_owned(),
    }
}

/// Credential-shaped text a page logged, and what each shape becomes. The page's console lines can
/// carry a key or a token (its own transcript, a request it shows), and `webview.log` is a file the
/// user shares when something goes wrong. Ordinary words, paths and numbers are left alone.
static REDACTIONS: std::sync::LazyLock<Vec<(regex::Regex, &'static str)>> =
    std::sync::LazyLock::new(|| {
        const KEYS: &str = r#"(?:api[_-]?key|access[_-]?token|refresh[_-]?token|client[_-]?secret|password|passwd|secret|token|authorization|x-api-key)"#;
        let one = |pattern: &str, replacement: &'static str| {
            (
                regex::Regex::new(pattern).expect("literal pattern"),
                replacement,
            )
        };
        let pair = |value: &str, replacement: &'static str| {
            one(
                &format!(r#"(?i)("?{KEYS}"?\s*[:=]\s*){value}"#),
                replacement,
            )
        };
        vec![
            // A PEM private key block, which can span lines.
            one(
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
                "[redacted]",
            ),
            // The token after the scheme, before the pair rule below could take only the word.
            one(
                r"(?i)\b(?:bearer|basic)\s+[A-Za-z0-9._~+/=-]+",
                "[redacted]",
            ),
            // `"apiKey": "…"`, `api_key=…` and the like: the key stays, the value goes. A bare value
            // is taken first, because it stops at a quote and cannot eat the end of a redacted one.
            pair(r#"([^\s"',;&}]+)"#, "$1[redacted]"),
            pair(r#""([^"]*)""#, r#"$1"[redacted]""#),
            pair(r"'([^']*)'", "$1'[redacted]'"),
            // Well-known token shapes.
            one(r"\bsk-[A-Za-z0-9_-]{16,}", "[redacted]"),
            one(r"\bgh[pousr]_[A-Za-z0-9]{20,}", "[redacted]"),
            one(r"\bgithub_pat_[A-Za-z0-9_]{20,}", "[redacted]"),
            one(r"\bxox[abprs]-[A-Za-z0-9-]{10,}", "[redacted]"),
            one(r"\bAKIA[0-9A-Z]{16}\b", "[redacted]"),
            one(r"\bAIza[0-9A-Za-z_-]{35}", "[redacted]"),
            // A JWT: three base64url parts, the first a `{"…` header.
            one(
                r"\beyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+",
                "[redacted]",
            ),
        ]
    });

/// One message with every credential-shaped piece replaced. It runs before [`clip`], so a token cut
/// at the clip boundary cannot survive as a fragment.
fn redact(message: &str) -> String {
    let mut text = message.to_owned();
    for (pattern, replacement) in REDACTIONS.iter() {
        text = pattern.replace_all(&text, *replacement).into_owned();
    }
    text
}

/// The level word of a console level, as `Logger.formatLine` printed it for the page's entries
/// (upper case). `trace` and `warning` are not levels the webview's console has; they are mapped
/// like their `tracing` neighbours, and anything unknown reads as `INFO`.
fn console_level(level: &str) -> &'static str {
    match level {
        "log" => "LOG",
        "warn" | "warning" => "WARN",
        "error" => "ERROR",
        "debug" | "trace" => "DEBUG",
        _ => "INFO",
    }
}

/// Write one entry. The `tracing` level follows the console level (`log` and `info` are both
/// info); `webview.log` takes every level regardless of `AI_BRIDGE_LOG`.
fn write_entry(entry: &serde_json::Map<String, Value>) {
    let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("");
    let message = clip(&redact(text("message")));
    let source = text("source");
    let session = text("sessionId");
    let client_ts = entry.get("timestamp").and_then(Value::as_i64).unwrap_or(0);
    let console_level = console_level(text("level"));
    macro_rules! emit {
        ($level:ident) => {
            tracing::$level!(target: "webview", console_level, source, session, client_ts, "{message}")
        };
    }
    match console_level {
        "ERROR" => emit!(error),
        "WARN" => emit!(warn),
        "DEBUG" => emit!(debug),
        _ => emit!(info),
    }
}

pub(super) async fn log_batch(_ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(entries) = request.payload_value("entries").and_then(Value::as_array) else {
        return Ok(());
    };
    for entry in entries.iter().take(MAX_ENTRIES_PER_BATCH) {
        if let Some(entry) = entry.as_object() {
            write_entry(entry);
        }
    }
    if entries.len() > MAX_ENTRIES_PER_BATCH {
        tracing::warn!(
            target: "webview",
            source = "ai-bridge",
            dropped = entries.len() - MAX_ENTRIES_PER_BATCH,
            "log batch over {MAX_ENTRIES_PER_BATCH} entries; the rest were dropped"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    type Captured = Vec<(tracing::Level, String, Vec<(String, String)>)>;

    /// Records every event: `(level, target, fields as text)`.
    #[derive(Default)]
    struct Capture {
        events: std::sync::Mutex<Captured>,
    }

    struct Fields(Vec<(String, String)>);

    impl tracing::field::Visit for Fields {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push((field.name().to_owned(), format!("{value:?}")));
        }
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push((field.name().to_owned(), value.to_owned()));
        }
    }

    /// The subscriber handed to `with_default`; the events land in the shared [`Capture`].
    struct Recorder(std::sync::Arc<Capture>);

    impl tracing::Subscriber for Recorder {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut fields = Fields(Vec::new());
            event.record(&mut fields);
            self.0.events.lock().unwrap().push((
                *event.metadata().level(),
                event.metadata().target().to_owned(),
                fields.0,
            ));
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    fn written(entries: Value) -> Captured {
        let capture = std::sync::Arc::new(Capture::default());
        tracing::subscriber::with_default(Recorder(capture.clone()), || {
            // Another test's thread may have registered `write_entry`'s callsites while no recorder
            // existed, and `tracing` caches that it is never wanted. Asking again with this recorder
            // in place makes the capture independent of which test ran first.
            tracing::callsite::rebuild_interest_cache();
            for entry in entries.as_array().unwrap() {
                write_entry(entry.as_object().unwrap());
            }
        });
        let events = capture.events.lock().unwrap().clone();
        events
    }

    fn field<'a>(fields: &'a [(String, String)], name: &str) -> &'a str {
        fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .unwrap_or_else(|| panic!("no field {name}"))
    }

    // Node wrote every entry whatever its level; none is dropped for being debug, and `log` stays
    // distinct from `info` in the file.
    #[test]
    fn every_console_level_is_written_under_the_word_node_wrote() {
        let events = written(json!([
            { "level": "log", "message": "a" },
            { "level": "info", "message": "b" },
            { "level": "warn", "message": "c" },
            { "level": "error", "message": "d" },
            { "level": "debug", "message": "e" },
            { "level": "nonsense", "message": "f" },
            { "message": "g" },
        ]));
        let levels: Vec<_> = events
            .iter()
            .map(|(level, _, fields)| (level.as_str(), field(fields, "console_level")))
            .collect();
        assert_eq!(
            levels,
            vec![
                ("INFO", "LOG"),
                ("INFO", "INFO"),
                ("WARN", "WARN"),
                ("ERROR", "ERROR"),
                ("DEBUG", "DEBUG"),
                ("INFO", "INFO"),
                ("INFO", "INFO"),
            ]
        );
        assert!(events.iter().all(|(_, target, _)| target == "webview"));
    }

    #[test]
    fn the_event_carries_what_the_file_line_is_built_from() {
        let events = written(json!([
            { "level": "debug", "source": "webview", "sessionId": "abc123", "message": "rendered", "timestamp": 1730000000000i64 },
            { "level": "log", "message": "bare" },
        ]));
        let (_, _, fields) = &events[0];
        assert_eq!(field(fields, "source"), "webview");
        assert_eq!(field(fields, "session"), "abc123");
        assert_eq!(field(fields, "client_ts"), "1730000000000");
        assert_eq!(field(fields, "message"), "rendered");
        let (_, _, bare) = &events[1];
        assert_eq!(field(bare, "session"), "");
        assert_eq!(field(bare, "client_ts"), "0");
    }

    #[test]
    fn console_level_words_match_the_server_log() {
        assert_eq!(console_level("log"), "LOG");
        assert_eq!(console_level("info"), "INFO");
        assert_eq!(console_level("warn"), "WARN");
        assert_eq!(console_level("warning"), "WARN");
        assert_eq!(console_level("error"), "ERROR");
        assert_eq!(console_level("debug"), "DEBUG");
        assert_eq!(console_level("trace"), "DEBUG");
        assert_eq!(console_level(""), "INFO");
    }

    /// A page can log its own requests and its own transcript, and `webview.log` is a file the user
    /// shares. Each credential shape is written as `[redacted]` and the words around it stay.
    #[test]
    fn credentials_in_a_page_message_are_written_as_redacted() {
        let google = "AIzaSyA1234567890abcdefghijklmnopqrstuv";
        let message = format!(
            "POST with Bearer abcDEF123.-_ and basic Zm9vOmJhcg==\n\
             key -----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----\n\
             {{\"apiKey\":\"sk-abcdefghijklmnop1234\",\"password\":\"hunter2\"}} api_key=SECRETVALUE\n\
             seen ghp_abcdefghijklmnopqrstuvwxyz github_pat_11ABCDEFG0123456789abcdef xoxb-123456789012 AKIAIOSFODNN7EXAMPLE\n\
             jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghij and {google}"
        );
        let events = written(json!([{ "level": "log", "message": message }]));
        let (_, _, fields) = &events[0];
        let text = field(fields, "message");
        for expected in [
            "POST with [redacted] and [redacted]",
            "key [redacted]",
            r#"{"apiKey":"[redacted]","password":"[redacted]"}"#,
            "api_key=[redacted]",
            "seen [redacted] [redacted] [redacted] [redacted]",
            "jwt [redacted] and [redacted]",
        ] {
            assert!(
                text.contains(expected),
                "{expected} is missing from:\n{text}"
            );
        }
        for secret in [
            "abcDEF123.-_",
            "Zm9vOmJhcg==",
            "MIIEow",
            "sk-abcdefghijklmnop1234",
            "hunter2",
            "SECRETVALUE",
            "ghp_abcdefghijklmnopqrstuvwxyz",
            "github_pat_11ABCDEFG0123456789abcdef",
            "xoxb-123456789012",
            "AKIAIOSFODNN7EXAMPLE",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghij",
            google,
        ] {
            assert!(!text.contains(secret), "{secret} survived:\n{text}");
        }
    }

    /// Ordinary text, a path and numbers are written byte for byte.
    #[test]
    fn a_message_without_a_secret_is_written_unchanged() {
        let message = "GET /src/lib.rs 200 in 12 ms; 3 files, 1024 tokens, tokenizer ready";
        let events = written(json!([{ "level": "log", "message": message }]));
        let (_, _, fields) = &events[0];
        assert_eq!(field(fields, "message"), message);
        assert_eq!(redact(message), message);
    }

    #[test]
    fn long_messages_are_cut_with_a_marker() {
        assert_eq!(clip("short"), "short");
        let long = "é".repeat(MAX_MESSAGE_CHARS + 5);
        let clipped = clip(&long);
        assert!(clipped.starts_with(&"é".repeat(MAX_MESSAGE_CHARS)));
        assert!(clipped.ends_with("...[truncated: over 32768 characters]"));
    }

    #[tokio::test]
    async fn a_batch_is_fire_and_forget_and_tolerates_junk_entries() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "LOG_BATCH",
                    None,
                    json!({ "entries": [
                        { "level": "error", "source": "[webview]", "sessionId": "s1", "message": "boom", "timestamp": 1730000000000i64 },
                        { "level": "weird", "message": "still info" },
                        "junk",
                        { "message": 7 }
                    ] }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("LOG_BATCH", None, json!({ "entries": "nope" })),
            )
            .await;
        router
            .handle("main", envelope("LOG_BATCH", None, json!({})))
            .await;
        // Nothing went back.
        assert!(rig.sink.sent_to("main").is_empty());
    }
}
