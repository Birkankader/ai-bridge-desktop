//! Telling a temporary API failure from one that must not be retried.
//!
//! Ports `classifyApiFailure` of `backend/src/shared/api-failure.ts` and `readApiFailure`,
//! `errorText` and the retry constants of `backend/src/core/features/api-recovery.ts`, with the
//! "API failure recognition" cases of `api-recovery.test.ts`.
//!
//! Only real failure envelopes are eligible: a quoted error in an ordinary reply and a failed tool
//! result never restart a conversation. The caller decides whether an event can carry a failure at
//! all ([`read_api_failure`] checks the markers the CLI puts on one).

use crate::sessions::js::is_truthy;
use crate::time::millis_from_iso;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// What a failure is, for deciding how to recover from it (`ApiFailureKind`).
///
/// * `Network`: the connection to the provider broke. Retried quickly.
/// * `Server`: a 5xx / overloaded answer. Retried with a longer backoff.
/// * `Rate`: a 429 without a quota reset time. Retried after the provider's delay.
/// * `Context`: the conversation no longer fits the model. Recovered by compaction.
/// * `Output`: one reply outgrew the output token limit. Recovered by compaction and a resume in
///   smaller steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiFailureKind {
    Network,
    Server,
    Rate,
    Context,
    Output,
}

impl ApiFailureKind {
    /// The word the UI knows the kind by.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Server => "server",
            Self::Rate => "rate",
            Self::Context => "context",
            Self::Output => "output",
        }
    }

    /// Network, server and rate failures heal by themselves; context and output ones need the
    /// conversation to change.
    pub fn is_transient(self) -> bool {
        !matches!(self, Self::Context | Self::Output)
    }

    /// First retry delay (`BASE_RETRY_MS`); transient kinds double from here on each attempt.
    pub fn base_retry_ms(self) -> i64 {
        match self {
            Self::Network | Self::Context => 2_000,
            Self::Server => 5_000,
            Self::Rate => 60_000,
            Self::Output => 0,
        }
    }

    /// The longest a transient kind waits between attempts (`MAX_RETRY_MS`).
    pub fn max_retry_ms(self) -> i64 {
        match self {
            Self::Network => 30_000,
            Self::Server => 60_000,
            Self::Rate => 300_000,
            Self::Context | Self::Output => 0,
        }
    }

    /// Automatic attempts allowed for a transient kind (`MAX_TRANSIENT_ATTEMPTS`). Network drops
    /// (VPN, Wi-Fi, proxies closing idle sockets) usually heal within a couple of minutes.
    pub fn max_attempts(self) -> Option<u32> {
        match self {
            Self::Network => Some(8),
            Self::Server => Some(6),
            Self::Rate => Some(4),
            Self::Context | Self::Output => None,
        }
    }
}

impl std::fmt::Display for ApiFailureKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A failure the CLI reported: what it is, how long the provider asked to wait, and its text.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiFailure {
    pub kind: ApiFailureKind,
    pub retry_ms: i64,
    pub text: String,
}

/// A regular expression written in JavaScript's dialect. `.` does not match any line terminator
/// there (Rust's stops at `\n` only) and `\b` is ASCII-only (Rust's is Unicode).
fn js_regex(pattern: &str) -> Regex {
    let pattern = pattern
        .replace('.', "[^\\n\\r\\u{2028}\\u{2029}]")
        .replace("\\b", "(?-u:\\b)");
    Regex::new(&format!("(?i){pattern}")).expect("a valid pattern")
}

static CONTEXT_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    js_regex(
        r"maximum context|context.{0,30}(?:exceed|length|window|limit)|prompt.{0,20}too long|input.{0,20}too long|context_length_exceeded",
    )
});

/// The CLI's "Claude's response exceeded the N output token maximum". Its code,
/// `max_output_tokens`, also marks "the model has reached its context window limit", which the
/// context check claims first.
static OUTPUT_FAILURE: LazyLock<Regex> =
    LazyLock::new(|| js_regex(r"exceeded the [\d,]+ output token maximum"));

/// Transport failures across CLI versions and runtimes: Bun's fetch ("The socket connection was
/// closed unexpectedly"), the CLI's own wording ("Connection closed mid-response", "Connection to
/// the API was lost (ECONNRESET)", "Response stalled mid-stream"), the SDK's "Connection error."
/// and Node/undici codes for CLIs running on Node.
static NETWORK_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    js_regex(
        &[
            "socket connection was closed",
            "socket hang ?up",
            "connection (?:was )?(?:closed|lost|reset|refused|aborted|dropped)",
            "connection to the api was lost",
            "connection error",
            "closed (?:mid-response|while thinking)",
            "stalled (?:mid-stream|while thinking)",
            "stream idle timeout",
            "request timed out",
            "timed out",
            "fetch failed",
            "failed to fetch",
            "network (?:error|is unreachable|is down)",
            "other side closed",
            "\\bterminated\\b",
            "unable to connect to (?:the )?api",
            "ECONNRESET",
            "ECONNREFUSED",
            "ECONNABORTED",
            "ETIMEDOUT",
            "EPIPE",
            "ENOTFOUND",
            "EAI_AGAIN",
            "ENETUNREACH",
            "ENETDOWN",
            "EHOSTUNREACH",
            "EHOSTDOWN",
            "ConnectionClosed",
            "ConnectionRefused",
            "FailedToOpenSocket",
            "ERR_SOCKET_CLOSED",
            "UND_ERR_[A-Z_]+",
            "StreamSuspended",
            "ERR_PROXY_TUNNEL",
        ]
        .join("|"),
    )
});

/// Provider-side failures whose envelope carried no parseable status.
static SERVER_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    js_regex(
        r"overloaded|server error|bad gateway|service unavailable|gateway time-?out|\b(?:500|502|503|504|529)\b",
    )
});

/// Certificate and TLS trust problems do not fix themselves; retrying only delays the real advice.
static TRUST_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    js_regex(r"certificate|\bSSL\b|\bTLS\b|self[- ]signed|CERT_|HOSTNAME_MISMATCH")
});

/// `String(code)` of the code the CLI attached to a synthetic API-error message.
fn code_text(code: Option<&Value>) -> String {
    match code {
        None => "undefined".into(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// Classify one API failure from its text, the CLI's error code and the HTTP status when known.
/// `None` for failures that must not be retried automatically (authentication, billing, invalid
/// requests, trust errors).
///
/// The caller decides whether the text belongs to an API failure at all: quoted errors in ordinary
/// replies and failed tool results are never passed here.
pub fn classify_api_failure(
    text: &str,
    code: Option<&Value>,
    status: Option<f64>,
) -> Option<ApiFailureKind> {
    let status = status.filter(|status| status.is_finite());
    let code_string = code_text(code);
    if (status.is_none() || status == Some(400.0) || status == Some(413.0))
        && CONTEXT_FAILURE.is_match(text)
    {
        return Some(ApiFailureKind::Context);
    }
    if status.is_none()
        && (code == Some(&Value::String("max_output_tokens".into()))
            || OUTPUT_FAILURE.is_match(text))
    {
        return Some(ApiFailureKind::Output);
    }
    if status.is_some_and(|status| (500.0..=599.0).contains(&status)) {
        return Some(ApiFailureKind::Server);
    }
    if status == Some(429.0) || matches!(code_string.as_str(), "rate_limit" | "rate_limit_error") {
        return Some(ApiFailureKind::Rate);
    }
    if status == Some(408.0) {
        return Some(ApiFailureKind::Network);
    }
    // A status says what the provider answered; only transport failures have none.
    if status.is_some() {
        return None;
    }
    if TRUST_FAILURE.is_match(text) {
        return None;
    }
    if NETWORK_FAILURE.is_match(text) {
        return Some(ApiFailureKind::Network);
    }
    if matches!(
        code_string.as_str(),
        "server_error" | "api_error" | "overloaded_error"
    ) || SERVER_FAILURE.is_match(text)
    {
        return Some(ApiFailureKind::Server);
    }
    None
}

// --- reading an event ---------------------------------------------------------------------------

/// `Number(value)` for a JSON value.
fn js_number(value: &Value) -> f64 {
    match value {
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::Bool(flag) => f64::from(u8::from(*flag)),
        Value::Null => 0.0,
        Value::String(text) => {
            let text = crate::sessions::js::js_trim(text);
            match text {
                "" => 0.0,
                "Infinity" | "+Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                _ if text
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')) =>
                {
                    text.parse().unwrap_or(f64::NAN)
                }
                _ => f64::NAN,
            }
        }
        Value::Array(_) | Value::Object(_) => f64::NAN,
    }
}

/// `Date.parse(text)` for the two shapes a `retry-after` header takes: an ISO date, or an HTTP date
/// (`Sun, 06 Nov 1994 08:49:37 GMT`).
fn parse_date(text: &str) -> Option<i64> {
    if let Some(millis) = millis_from_iso(text) {
        return Some(millis);
    }
    static HTTP_DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^\s*(?:[A-Za-z]{3},\s*)?(\d{1,2})\s+([A-Za-z]{3})\s+(\d{4})\s+(\d{2}):(\d{2}):(\d{2})\s*(?:GMT|UTC|Z)?\s*$",
        )
        .expect("a valid pattern")
    });
    let parts = HTTP_DATE.captures(text)?;
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let month = MONTHS
        .iter()
        .position(|name| name.eq_ignore_ascii_case(&parts[2]))?
        + 1;
    let iso = format!(
        "{}-{month:02}-{:0>2}T{}:{}:{}Z",
        &parts[3], &parts[1], &parts[4], &parts[5], &parts[6]
    );
    millis_from_iso(&iso)
}

fn has_parent(event: &Value) -> bool {
    is_truthy(event.get("parent_tool_use_id")) || is_truthy(event.get("parentToolUseID"))
}

/// The text of every part of an event that can name a failure, one per line.
fn error_text(event: &Value) -> String {
    let mut parts: Vec<&str> = Vec::new();
    match event.get("error") {
        Some(Value::String(text)) => parts.push(text),
        Some(error) => {
            if let Some(message) = error.get("message").and_then(Value::as_str) {
                parts.push(message);
            }
        }
        None => {}
    }
    // A result's `result` is the final reply text. It names the failure only when the turn ended
    // on one; otherwise a reply that merely discusses a refused connection would read as a
    // network failure.
    if let Some(result) = event.get("result").and_then(Value::as_str) {
        static API_ERROR_START: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)^\s*API Error").expect("a valid pattern"));
        if event.get("type").and_then(Value::as_str) != Some("result")
            || API_ERROR_START.is_match(result)
        {
            parts.push(result);
        }
    }
    if let Some(errors) = event.get("errors").and_then(Value::as_array) {
        parts.extend(errors.iter().filter_map(Value::as_str));
    }
    match event.pointer("/message/content") {
        Some(Value::Array(blocks)) => parts.extend(
            blocks
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|block| block.get("text").and_then(Value::as_str)),
        ),
        Some(Value::String(text)) => parts.push(text),
        _ => {}
    }
    parts.join("\n")
}

/// The first of the values that is neither absent nor `null` (`a ?? b ?? c`).
fn first_set<'a>(values: impl IntoIterator<Item = Option<&'a Value>>) -> Option<&'a Value> {
    values.into_iter().flatten().find(|value| !value.is_null())
}

/// Read an API failure out of one event of the CLI's stream. Only actual API failure envelopes are
/// eligible. Quoted errors in normal assistant replies and failed tool results must never restart
/// a conversation.
pub fn read_api_failure(event: &Value) -> Option<ApiFailure> {
    if has_parent(event) {
        return None;
    }
    let text = error_text(event);
    let event_type = event.get("type").and_then(Value::as_str);
    let is_true = |key: &str| event.get(key) == Some(&Value::Bool(true));
    let marked = is_true("is_api_error_message")
        || is_true("isApiErrorMessage")
        || (event_type == Some("result") && is_true("is_error"))
        || event_type == Some("error")
        || (event_type == Some("assistant") && event.get("error").is_some_and(Value::is_string));
    if !marked {
        return None;
    }
    let error = event.get("error").filter(|error| error.is_object());
    let code = match event.get("error") {
        Some(Value::String(_)) => event.get("error"),
        _ => first_set([
            error.and_then(|error| error.get("type")),
            error.and_then(|error| error.get("code")),
        ]),
    };
    static STATUS_IN_TEXT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:API\s*Error|HTTP(?:\s*Error)?)\s*:\s*(\d{3})").expect("a valid pattern")
    });
    let status_from_text = STATUS_IN_TEXT
        .captures(&text)
        .map(|captures| Value::String(captures[1].to_owned()));
    let status = first_set([
        event.get("api_error_status"),
        event.get("apiErrorStatus"),
        event.get("status"),
        error.and_then(|error| error.get("status")),
        status_from_text.as_ref(),
    ])
    .map_or(f64::NAN, js_number);
    let kind = classify_api_failure(&text, code, status.is_finite().then_some(status))?;
    // The existing quota-reset scheduler owns subscription limits with a reset time. Do not race
    // it with an independent retry timer.
    static QUOTA_RESET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)resets?\s+(?:at\s+)?(?:\d|in\s+\d)").expect("a valid pattern")
    });
    if kind == ApiFailureKind::Rate && QUOTA_RESET.is_match(&text) {
        return None;
    }
    let mut retry_ms = kind.base_retry_ms();
    static RETRY_AFTER_IN_TEXT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)retry[- ]after\s*[:=]?\s*(\d+(?:\.\d+)?)").expect("a valid pattern")
    });
    let retry_after_from_text = RETRY_AFTER_IN_TEXT
        .captures(&text)
        .map(|captures| Value::String(captures[1].to_owned()));
    let headers = event.get("headers").filter(|headers| headers.is_object());
    let retry_after = first_set([
        headers.and_then(|headers| headers.get("retry-after")),
        event.get("retry_after"),
        retry_after_from_text.as_ref(),
    ])
    .filter(|value| value.is_number() || value.is_string());
    if let Some(retry_after) = retry_after {
        let seconds = js_number(retry_after);
        let delay = if seconds.is_finite() {
            seconds * 1000.0
        } else {
            let shown = match retry_after {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            parse_date(&shown).map_or(f64::NAN, |at| (at - crate::time::now_millis()) as f64)
        };
        // setTimeout overflows above this value. Leave exceptionally long limits to a manual
        // retry instead of retrying earlier than the provider permits.
        if delay > 2_147_483_647.0 {
            return None;
        }
        if delay.is_finite() && delay > 0.0 {
            retry_ms = retry_ms.max(delay as i64);
        }
    }
    Some(ApiFailure {
        kind,
        retry_ms,
        text,
    })
}

/// Delay before transient attempt `attempt` (1-based), never earlier than the provider asked
/// (`transientRetryDelay`).
pub fn transient_retry_delay(failure: &ApiFailure, attempt: u32) -> i64 {
    if !failure.kind.is_transient() {
        return failure.retry_ms;
    }
    let base = failure.kind.base_retry_ms();
    // Rate limits wait as long as the provider says, without compounding it.
    let grown = if failure.kind == ApiFailureKind::Rate {
        base
    } else {
        base.saturating_mul(1_i64 << attempt.saturating_sub(1).min(40))
    };
    failure.retry_ms.max(grown.min(failure.kind.max_retry_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CONTEXT_ERROR: &str = "API Error:400 This model's maximum context length is 126000 tokens. However, you requested 32000 output tokens and your prompt contains at lease 101011 input tokens, for a total of at least 133011 tokens. Please reduce the length of the input prompt or the number of requested output tokens. (parameter=input_token, value=101011)";
    // What the CLI reports once its own resume attempts after a cut-off reply run out.
    const OUTPUT_ERROR: &str = "API Error: Claude's response exceeded the 8192 output token maximum. To configure this behavior, set the CLAUDE_CODE_MAX_OUTPUT_TOKENS environment variable.";

    fn api(text: &str) -> Value {
        json!({ "type": "assistant", "is_api_error_message": true,
            "message": { "content": [{ "type": "text", "text": text }] } })
    }

    fn api_with(text: &str, extra: Value) -> Value {
        let mut event = api(text);
        for (key, value) in extra.as_object().unwrap() {
            event[key] = value.clone();
        }
        event
    }

    fn cut_off() -> Value {
        api_with(OUTPUT_ERROR, json!({ "error": "max_output_tokens" }))
    }

    fn kind_of(event: &Value) -> Option<ApiFailureKind> {
        read_api_failure(event).map(|failure| failure.kind)
    }

    #[test]
    fn recognizes_a_context_failure() {
        assert_eq!(kind_of(&api(CONTEXT_ERROR)), Some(ApiFailureKind::Context));
    }

    #[test]
    fn recognizes_both_metadata_spellings_result_errors_and_stderr_envelopes() {
        let camel = api_with(
            "API Error:500 internal server error",
            json!({ "is_api_error_message": null, "isApiErrorMessage": true }),
        );
        assert_eq!(kind_of(&camel), Some(ApiFailureKind::Server));
        let failed_result = json!({ "type": "result", "is_error": true,
            "errors": ["API Error:500 internal server error"] });
        assert_eq!(kind_of(&failed_result), Some(ApiFailureKind::Server));
        let stderr = json!({ "type": "error", "error": CONTEXT_ERROR });
        assert_eq!(kind_of(&stderr), Some(ApiFailureKind::Context));
    }

    #[test]
    fn does_not_retry_quoted_errors_tool_failures_subagent_failures_auth_invalid_requests_or_quota_resets(
    ) {
        let events = [
            api_with(CONTEXT_ERROR, json!({ "is_api_error_message": false })),
            json!({ "type": "user", "message": { "content": [
                { "type": "tool_result", "is_error": true, "content": CONTEXT_ERROR }] } }),
            api_with(CONTEXT_ERROR, json!({ "parent_tool_use_id": "child" })),
            api("API Error:401 unauthorized"),
            api("API Error:403 forbidden"),
            api("API Error:400 invalid tool schema"),
            api_with(
                "You've hit your limit \u{b7} resets 3am",
                json!({ "error": "rate_limit" }),
            ),
        ];
        for event in events {
            assert_eq!(read_api_failure(&event), None, "{event}");
        }
    }

    #[test]
    fn backs_off_rate_limits_and_respects_the_providers_retry_after() {
        let retry = |event: Value| read_api_failure(&event).unwrap().retry_ms;
        assert_eq!(retry(api("API Error:429 too many requests")), 60_000);
        assert_eq!(retry(api("API Error:429 retry-after: 120")), 120_000);
        assert_eq!(
            retry(api_with(
                "API Error:503 unavailable",
                json!({ "headers": { "retry-after": "90" } })
            )),
            90_000
        );
    }

    #[test]
    fn a_retry_after_too_long_for_a_timer_is_left_to_a_manual_retry() {
        let event = api_with(
            "API Error:503 unavailable",
            json!({ "headers": { "retry-after": "9999999999" } }),
        );
        assert_eq!(read_api_failure(&event), None);
    }

    #[test]
    fn an_http_date_retry_after_waits_until_that_date() {
        let at = crate::time::now_millis() + 120_000;
        let days = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
        let iso = crate::time::iso_from_millis(at);
        let (year, month, day) = (&iso[0..4], &iso[5..7], &iso[8..10]);
        let weekday = days[((at / 86_400_000).rem_euclid(7)) as usize];
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let header = format!(
            "{weekday}, {day} {} {year} {} GMT",
            months[month.parse::<usize>().unwrap() - 1],
            &iso[11..19]
        );
        let event = api_with(
            "API Error:503 unavailable",
            json!({ "headers": { "retry-after": header } }),
        );
        let waited = read_api_failure(&event).unwrap().retry_ms;
        assert!((115_000..=121_000).contains(&waited), "{waited}");
    }

    #[test]
    fn recognizes_dropped_connections_across_cli_versions_as_network_failures() {
        let cases = [
            // Bun's fetch, as reported by the native CLI on several office machines.
            ("API Error: The socket connection was closed unexpectedly. For more information, pass `verbose: true` in the second argument to fetch()", "unknown"),
            ("API Error: Connection closed mid-response. The response above may be incomplete.", "server_error"),
            ("API Error: Connection closed while thinking, before producing a response. Try again.", "server_error"),
            ("API Error: Response stalled mid-stream. The response above may be incomplete.", "server_error"),
            ("API Error: Connection to the API was lost (ECONNRESET). This is usually temporary \u{2014} try again.", "server_error"),
            ("API Error: Connection error.", "server_error"),
            ("API Error: Request timed out.", "unknown"),
            ("API Error: terminated", "unknown"),
        ];
        for (text, error) in cases {
            let failure = read_api_failure(&api_with(text, json!({ "error": error }))).unwrap();
            assert_eq!(failure.kind, ApiFailureKind::Network, "{text}");
            assert_eq!(failure.retry_ms, 2000, "{text}");
        }
        // A CLI that dies on a transport failure reports it only on stderr.
        assert_eq!(
            kind_of(&json!({ "type": "error", "error": "TypeError: fetch failed" })),
            Some(ApiFailureKind::Network)
        );
        assert_eq!(
            kind_of(&json!({ "type": "error", "error": "Error: read ECONNRESET" })),
            Some(ApiFailureKind::Network)
        );
    }

    #[test]
    fn reads_a_failed_result_by_its_api_error_not_by_the_reply_text_it_carries() {
        let failed = json!({ "type": "result", "is_error": true,
            "result": "API Error: Connection error." });
        assert_eq!(kind_of(&failed), Some(ApiFailureKind::Network));
        let discusses = json!({ "type": "result", "subtype": "error_max_turns", "is_error": true,
            "result": "The dev server refused the connection (ECONNREFUSED); start it with npm run dev." });
        assert_eq!(read_api_failure(&discusses), None);
    }

    #[test]
    fn recognizes_a_reply_cut_off_by_the_output_limit_apart_from_a_full_context_window() {
        let failure = read_api_failure(&cut_off()).unwrap();
        assert_eq!(
            (failure.kind, failure.retry_ms),
            (ApiFailureKind::Output, 0)
        );
        let camel = api_with(
            OUTPUT_ERROR,
            json!({ "error": "max_output_tokens", "is_api_error_message": null,
                "isApiErrorMessage": true }),
        );
        assert_eq!(kind_of(&camel), Some(ApiFailureKind::Output));
        // The CLI marks a full context window with the same code.
        let full = api_with(
            "API Error: The model has reached its context window limit.",
            json!({ "error": "max_output_tokens" }),
        );
        assert_eq!(kind_of(&full), Some(ApiFailureKind::Context));
    }

    #[test]
    fn classifies_provider_failures_without_a_status_and_leaves_trust_errors_to_the_user() {
        let with = |text: &str, error: &str| kind_of(&api_with(text, json!({ "error": error })));
        assert_eq!(
            with(
                "API Error: Server error mid-response. The response above may be incomplete.",
                "server_error"
            ),
            Some(ApiFailureKind::Server)
        );
        assert_eq!(
            with("API Error: Repeated 529 Overloaded errors", "unknown"),
            Some(ApiFailureKind::Server)
        );
        assert_eq!(
            with(
                "Unable to connect to API: Self-signed certificate detected. Check your proxy or corporate SSL certificates",
                "unknown"
            ),
            None
        );
        assert_eq!(
            with(
                "API Error: 401 {\"type\":\"error\",\"error\":{\"type\":\"authentication_error\"}}",
                "authentication_failed"
            ),
            None
        );
        assert_eq!(with("Credit balance is too low", "billing_error"), None);
    }

    #[test]
    fn a_status_the_envelope_carries_decides_before_the_words() {
        let with_status = |status: Value, text: &str| {
            kind_of(&json!({ "type": "result", "is_error": true, "result": text,
                "api_error_status": status }))
        };
        assert_eq!(
            with_status(json!(529), "API Error: whatever"),
            Some(ApiFailureKind::Server)
        );
        assert_eq!(
            with_status(json!("429"), "API Error: whatever"),
            Some(ApiFailureKind::Rate)
        );
        assert_eq!(
            with_status(json!(408), "API Error: whatever"),
            Some(ApiFailureKind::Network)
        );
        assert_eq!(with_status(json!(401), "API Error: connection error"), None);
        // 400 and 413 still read the words: they are how a full context window is reported.
        assert_eq!(
            with_status(json!(413), "API Error: prompt is too long"),
            Some(ApiFailureKind::Context)
        );
    }

    #[test]
    fn the_retry_delays_double_up_to_each_kinds_cap_and_never_undercut_the_provider() {
        let failure = |kind, retry_ms| ApiFailure {
            kind,
            retry_ms,
            text: String::new(),
        };
        let network = failure(ApiFailureKind::Network, 2000);
        let delays: Vec<i64> = (1..=8)
            .map(|attempt| transient_retry_delay(&network, attempt))
            .collect();
        assert_eq!(
            delays,
            [2000, 4000, 8000, 16000, 30000, 30000, 30000, 30000]
        );
        let server = failure(ApiFailureKind::Server, 5000);
        let delays: Vec<i64> = (1..=6)
            .map(|attempt| transient_retry_delay(&server, attempt))
            .collect();
        assert_eq!(delays, [5000, 10000, 20000, 40000, 60000, 60000]);
        // A rate limit waits as long as the provider says, without compounding it.
        let rate = failure(ApiFailureKind::Rate, 60000);
        assert_eq!(transient_retry_delay(&rate, 4), 60000);
        assert_eq!(
            transient_retry_delay(&failure(ApiFailureKind::Rate, 120_000), 2),
            120_000
        );
        // Not a transient kind: the failure's own delay.
        assert_eq!(
            transient_retry_delay(&failure(ApiFailureKind::Context, 2000), 3),
            2000
        );
    }
}
