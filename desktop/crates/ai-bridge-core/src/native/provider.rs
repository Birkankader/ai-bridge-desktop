//! Bounded streaming connector for the two documented provider protocols. Model IDs never select
//! protocols, and every provider frame is kept complete and unedited under `provider.raw`.
//!
//! The protocol seam is deliberately small: the [`Wire`] trait, one file per protocol. Retries, size/time
//! limits, cancellation, durable ordering and app-owned events are shared, so the OpenAI and Anthropic
//! paths cannot drift apart.
mod anthropic;
mod openai;
use super::config::Profile;
use anthropic::Anthropic;
use openai::OpenAi;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_RESPONSE: usize = 32 * 1024 * 1024;
const MAX_ERROR_BODY: usize = 8 * 1024;
/// How much of a provider's own words an error may carry, in the journal and on screen.
const MAX_SHOWN_DETAIL: usize = 500;
/// How long a reply that already reached its completion boundary may hold the stream open for its usage
/// frame. The reply is complete, so a gateway that never closes must not cost the turn. It runs
/// from the completion, once: keep-alive chunks after it do not move it.
#[cfg(not(test))]
const AFTER_COMPLETION: Duration = Duration::from_secs(30);
/// Short in tests, which hold a finished stream open on purpose.
#[cfg(test)]
const AFTER_COMPLETION: Duration = Duration::from_secs(2);
const MAX_ATTEMPTS: usize = 4;
const KEEP_CUT_REPLY: usize = 4 * 1024;
const MAX_TOOL_CALLS: usize = 128;
const RETRY_CAP: Duration = Duration::from_secs(60);
/// A refusal of this very request: it would be refused however long it waited. Every other status is
/// waited out, a used-up credit or a blocked gateway included, because a user may leave a turn running
/// for days.
const REFUSED: [u16; 7] = [400, 401, 404, 405, 413, 415, 422];
fn retryable(status: u16) -> bool {
    // A redirect is never followed, so it would answer the same however long the turn waited.
    !(300..400).contains(&status) && !REFUSED.contains(&status)
}
const LATER_SYSTEM: &str = "Notice from the AI Bridge harness, not written by the user:";
/// Gateways that refused a request with one feature and took the same request without it, and when.
type Refusals = Mutex<BTreeMap<String, std::time::Instant>>;
/// How long such a refusal is believed. A 400 for another reason (a gateway's bad minute) that the
/// request without the feature then got past would otherwise turn it off until the app restarts; after
/// this the feature is tried again, which costs one refused request where it is still refused.
const REFUSAL_MEMORY: Duration = Duration::from_secs(60 * 60);
/// Cache markers. Lost with the process too, so a gateway that learns the field is tried again.
static REFUSES_CACHE_MARKERS: Refusals = Mutex::new(BTreeMap::new());
/// A system message behind the conversation's start, taken as a marked user message instead.
static REFUSES_LATE_SYSTEM: Refusals = Mutex::new(BTreeMap::new());
/// A chat's cache key.
static REFUSES_CACHE_KEY: Refusals = Mutex::new(BTreeMap::new());
/// The model's earlier thinking (`reasoning_content`) sent back with its messages.
static REFUSES_REASONING: Refusals = Mutex::new(BTreeMap::new());
/// A lower effort, by endpoint and model: whether it may be set is the model's.
static REFUSES_LOW_EFFORT: Refusals = Mutex::new(BTreeMap::new());
fn refuses(refusals: &Refusals, endpoint: &str) -> bool {
    super::lock(refusals)
        .get(endpoint)
        .is_some_and(|since| since.elapsed() < REFUSAL_MEMORY)
}
/// The headers a gateway's router reads to keep one chat on the machine that holds its cache.
const SESSION_HEADERS: [&str; 2] = ["x-session-affinity", "x-session-id"];
/// A stable name for one chat's prompt, for a gateway that keeps caches by it. A hash, so the chat's
/// own ID goes no further than this app; a profile can turn it off. A loopback test scripts every
/// request of its gateway and each refusal costs one more, so one that wants the key says so.
fn cache_key(profile: &Profile, session: &str) -> Option<String> {
    profile.public["promptCacheKey"]
        .as_bool()
        .unwrap_or(!cfg!(test))
        .then(|| {
            let digest = Sha256::digest(format!("ai-bridge-chat:{session}").as_bytes());
            format!("{digest:x}")[..40].to_owned()
        })
}
/// The conversation with each system message after its start as a user message that says what it is.
fn without_late_system(messages: &[Value]) -> Vec<Value> {
    let mut leading = true;
    messages
        .iter()
        .map(|message| {
            leading = leading && message["role"] == "system";
            match message["content"].as_str() {
                Some(text) if !leading && message["role"] == "system" => {
                    json!({"role":"user","content":format!("{LATER_SYSTEM}\n{text}")})
                }
                _ => message.clone(),
            }
        })
        .collect()
}
fn has_late_system(messages: &[Value]) -> bool {
    let start = messages
        .iter()
        .position(|message| message["role"] != "system")
        .unwrap_or(messages.len());
    messages[start..].iter().any(|m| m["role"] == "system")
}
fn carries_reasoning(messages: &[Value]) -> bool {
    messages
        .iter()
        .any(|message| message.get("reasoning_content").is_some())
}
fn without_reasoning(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            let mut message = message.clone();
            if let Some(object) = message.as_object_mut() {
                object.remove("reasoning_content");
            }
            message
        })
        .collect()
}
const CONTEXT_OVERFLOW: &str =
    "Provider rejected the request because it exceeds the model context window.";
const OVERFLOW_MARKERS: [&str; 24] = [
    "context_length",
    "context length",
    "maximum context",
    "context window",
    "context size",
    "too many tokens",
    "prompt is too long",
    "prompt too long",
    "prompt exceeds max length",
    "prompt 超长",
    "input is too long",
    "input length",
    "input token count",
    "number of input tokens",
    "maximum prompt length",
    "reduce the length of the messages",
    "maximum allowed input length",
    "tokens in request more than",
    "token limit",
    "context_window_exceeded",
    "request_too_large",
    "request too large",
    "payload too large",
    "request entity too large",
];
/// Wording that looks like a full context but is a throttle or a bad output limit: a summary fixes
/// neither of them.
const NOT_OVERFLOW: [&str; 5] = [
    "rate limit",
    "too many requests",
    "max_tokens must be",
    "max tokens must be",
    "please wait",
];
fn mentions_overflow(text: &str) -> bool {
    let text = text.to_lowercase();
    !NOT_OVERFLOW.iter().any(|marker| text.contains(marker))
        && OVERFLOW_MARKERS.iter().any(|marker| text.contains(marker))
}
/// Whether a provider's refusal says the context is full. 429 and server errors never do, whatever
/// they say. A bare 413 is a request too large for the gateway, which a summary fixes too, unless the
/// request carries an image and the image is what it refused.
fn refusal_is_overflow(status: u16, text: &str, carries_image: bool) -> bool {
    (status == 413 && !carries_image)
        || ((400..500).contains(&status) && status != 429 && mentions_overflow(text))
}
/// The status of a `Provider returned HTTP <status>.` error, whatever detail follows it.
pub fn http_status(error: &str) -> Option<u16> {
    error
        .strip_prefix("Provider returned HTTP ")?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .ok()
}
/// Failures time can fix. These are waited out without a limit, because a user may leave a turn running
/// for days.
const OUTAGES: [&str; 7] = [
    "Provider connection failed",
    "Provider did not return a response",
    "Provider stream was interrupted",
    "Provider stream ended before a completed message",
    "Provider asked to retry after",
    "Provider is overloaded",
    "Provider reported an error",
];
/// Whether asking again can help with time alone: the provider could not be reached, asked to be
/// retried, broke off or reported an error of its own. A refusal (a revoked key, a missing model, a bad
/// request) is not an outage, because the same request would be refused however long it waited.
pub fn outage(error: &str) -> bool {
    match http_status(error) {
        Some(status) => retryable(status),
        None => OUTAGES.iter().any(|known| error.starts_with(known)),
    }
}
/// A reply that began to arrive and broke off before it was complete. Sent again as it is, the same
/// reply can break off at the same place every time, so the turn tells the model after a few in a row.
pub fn stream_broke(error: &str) -> bool {
    error.starts_with("Provider stream was interrupted")
        || error.starts_with("Provider stream ended before a completed message")
}
const BROKE_IN_CALL: &str = " It broke off in a call to ";
/// A break with the tool whose call was being sent when it came, which is what the model and the user
/// can act on: a gateway may close a stream that stays silent while a long argument is written. The
/// name is the model's own text, so only a plain one is passed on.
fn broke_in(error: &str, calls: &BTreeMap<u64, (String, String, String)>) -> String {
    let name = calls
        .values()
        .next_back()
        .map(|call| call.1.as_str())
        .filter(|name| {
            (1..=64).contains(&name.len())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        });
    match name {
        Some(name) => format!("{error}{BROKE_IN_CALL}{name}."),
        None => error.to_owned(),
    }
}
/// The tool a broken reply was calling when it broke off.
pub fn broken_call(error: &str) -> Option<&str> {
    error.split_once(BROKE_IN_CALL)?.1.strip_suffix('.')
}
/// A reply that came back broken: the next one need not be, so the same request goes again, but only a
/// few times in a row (`turn_recovery`), because each try may be paid for. Anything the provider layer
/// reports that is neither an outage nor a refusal lands here, so a failure added later keeps the chat
/// going rather than ending it.
pub fn deviation(error: &str) -> bool {
    (error.starts_with("Provider ")
        || error.starts_with("Too many provider")
        || error.starts_with("This request requires"))
        && !outage(error)
        && !context_overflow(error)
        && http_status(error).is_none()
        && !error.starts_with("Provider refused")
}
/// The human-readable message of a provider's error body, in the layouts gateways use.
fn error_message(body: &Value) -> Option<String> {
    [
        &body["error"]["message"],
        &body["error"],
        &body["message"],
        &body["Message"],
        &body["detail"],
        &body["errors"][0]["message"],
        &body["msg"],
    ]
    .into_iter()
    .find_map(|value| value.as_str().filter(|text| !text.trim().is_empty()))
    .map(str::to_owned)
}
/// What may be shown of a provider's words: one line, bounded, and never the key itself. An HTML error
/// page says nothing a user can act on.
fn shown_detail(text: &str, api_key: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('<') {
        return None;
    }
    let mut line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !api_key.is_empty() {
        line = line.replace(api_key, "[redacted]");
    }
    Some(line.chars().take(MAX_SHOWN_DETAIL).collect())
}
/// The message of an HTTP error body, or its text when it is not JSON.
fn body_detail(body: &str, api_key: &str) -> Option<String> {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| error_message(&value));
    shown_detail(message.as_deref().unwrap_or(body), api_key)
}
fn with_detail(error: &str, detail: Option<String>) -> String {
    match detail {
        Some(detail) => format!("{error} {detail}"),
        None => error.to_owned(),
    }
}
/// The HTTP status Z.ai documents for one of its business codes (docs.z.ai, API reference, Error
/// codes). Its 200 stream can carry such a code in an error frame, and the status says what the same
/// request would get again: 400 and 401 are refused; 429 and 500 are waited out like the HTTP answers
/// they stand for, a used-up balance or plan quota included, because a turn may run for days.
fn zai_status(code: u16) -> Option<u16> {
    Some(match code {
        1000 | 1001 | 1003 | 1005 => 401,
        1113 | 1302 | 1305 | 1308..=1311 | 1313..=1321 => 429,
        1200 | 1230 | 1234 => 500,
        1210..=1215 | 1221 | 1222 | 1261 | 1301 => 400,
        1220 => 403,
        _ => return None,
    })
}
/// Z.ai's content filter: the input or the reply was judged unsafe or sensitive.
const CONTENT_FILTER_CODE: u16 = 1301;
/// What a content filter refusal means for the chat: the text it refused is in the history every later
/// request sends, so only the user can take it out.
const CONTENT_FILTERED: &str = "The provider's content filter (Z.ai 1301) judged text in this message or earlier in the conversation unsafe or sensitive, and refuses every request that carries it. Edit or rewind that message, or start a new chat.";
/// The business code of an error body (`{"error":{"code":"1301"}}`, or a number), when it has one.
fn business_code(body: &Value) -> Option<u16> {
    [&body["error"]["code"], &body["code"]]
        .into_iter()
        .find_map(|code| {
            code.as_str()
                .and_then(|text| text.trim().parse().ok())
                .or_else(|| code.as_u64().and_then(|number| u16::try_from(number).ok()))
        })
}
/// The codes of a mid-stream error that say the same request would fail again.
const REFUSING_CODES: [&str; 8] = [
    "invalid_request",
    "invalid_request_error",
    "model_not_found",
    "authentication_error",
    "permission_error",
    "permission_denied",
    "api_key_invalid",
    "invalid_api_key",
];
/// A mid-stream error frame in the words the rest of the runtime reads. The status is 200, so its own
/// code or wording is all that tells a bad request from an outage.
fn frame_error(raw: &Value, api_key: &str) -> String {
    let error = &raw["error"];
    let wording = raw.to_string();
    let detail = error_message(raw).and_then(|text| shown_detail(&text, api_key));
    if mentions_overflow(&wording) {
        return with_detail(CONTEXT_OVERFLOW, detail);
    }
    let lowered = wording.to_lowercase();
    if ["overloaded", "rate_limit", "rate limit"]
        .iter()
        .any(|marker| lowered.contains(marker))
    {
        return match detail {
            Some(detail) => format!("Provider is overloaded: {detail}"),
            None => "Provider is overloaded (details retained in raw event).".into(),
        };
    }
    let code = [
        &error["code"],
        &error["type"],
        &raw["code"],
        &error["status"],
    ]
    .into_iter()
    .find_map(|value| {
        value
            .as_str()
            .map(str::to_lowercase)
            .or_else(|| value.as_u64().map(|number| number.to_string()))
    })
    .unwrap_or_default();
    let number = code.parse::<u16>().ok();
    if number == Some(CONTENT_FILTER_CODE) {
        return with_detail(
            &format!("Provider refused the request: {CONTENT_FILTERED}"),
            detail,
        );
    }
    let refused = REFUSING_CODES.contains(&code.as_str())
        || number.is_some_and(|number| {
            REFUSED.contains(&number)
                || zai_status(number).is_some_and(|status| REFUSED.contains(&status))
        });
    match detail {
        Some(detail) if refused => format!("Provider refused the request: {detail}"),
        None if refused => format!("Provider refused the request: {code}."),
        Some(detail) => format!("Provider reported an error: {detail}"),
        None => "Provider reported an error (details retained in raw event).".into(),
    }
}
const CONNECTION_FAILED: &str = "Provider connection failed (URL and credentials redacted)";
/// Why a request did not reach the provider: the code the window has words for, and the words the
/// error carries. Neither holds an address or a key, which the transport's own message can.
const CONNECTION_CAUSES: [(&str, &str); 7] = [
    ("dns", "the host name could not be resolved"),
    ("refused", "the address refused the connection"),
    ("timeout", "no answer came in time"),
    ("certificate", "the server's certificate was not accepted"),
    ("tls", "a secure connection could not be set up"),
    ("closed", "the connection was closed"),
    ("unreachable", "the network or the host is unreachable"),
];
/// The cause of a failed request, when the transport's error names one of the known ones.
fn transport_cause(error: reqwest::Error) -> Option<&'static str> {
    use std::io::ErrorKind as Kind;
    // The address may hold words the checks below look for.
    let error = error.without_url();
    let mut kinds = Vec::new();
    let mut words = String::new();
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(current) = source {
        if let Some(io) = current.downcast_ref::<std::io::Error>() {
            kinds.push(io.kind());
        }
        words.push_str(&current.to_string().to_lowercase());
        words.push('\n');
        source = current.source();
    }
    let is = |wanted: &[Kind]| kinds.iter().any(|kind| wanted.contains(kind));
    let says = |text: &str| words.contains(text);
    Some(
        if says("dns error") || says("failed to lookup address") || says("no such host") {
            "dns"
        } else if says("certificate") {
            "certificate"
        } else if is(&[Kind::ConnectionRefused]) {
            "refused"
        } else if error.is_timeout() || is(&[Kind::TimedOut]) {
            "timeout"
        } else if is(&[
            Kind::HostUnreachable,
            Kind::NetworkUnreachable,
            Kind::NetworkDown,
        ]) {
            "unreachable"
        } else if is(&[
            Kind::ConnectionReset,
            Kind::ConnectionAborted,
            Kind::BrokenPipe,
            Kind::UnexpectedEof,
        ]) {
            "closed"
        } else if says("tls") || says("handshake") {
            "tls"
        } else {
            return None;
        },
    )
}
fn cause_words(cause: Option<&str>) -> Option<&'static str> {
    CONNECTION_CAUSES
        .iter()
        .find(|(code, _)| Some(*code) == cause)
        .map(|(_, words)| *words)
}
/// Why another request of the app's did not reach its service, in the same words.
pub(super) fn transport_words(error: reqwest::Error) -> Option<&'static str> {
    cause_words(transport_cause(error))
}
fn connection_failed(cause: Option<&str>) -> String {
    match cause_words(cause) {
        Some(words) => format!("{CONNECTION_FAILED}: {words}."),
        None => format!("{CONNECTION_FAILED}."),
    }
}
/// The cause a connection failure names, as its code.
pub fn connection_cause(error: &str) -> Option<&'static str> {
    let words = error
        .strip_prefix(CONNECTION_FAILED)?
        .strip_prefix(": ")?
        .strip_suffix('.')?;
    CONNECTION_CAUSES
        .iter()
        .find(|(_, known)| *known == words)
        .map(|(code, _)| *code)
}
/// What a 200 answer held when it ended without one `data:` line.
enum Unstreamed {
    /// A stream that got no further than its comments: it broke off like any other.
    Nothing,
    Failed(String),
    /// A whole reply, with the frames that say the same.
    Reply(Value, String),
}
/// A gateway may answer 200 with an error body, a whole reply or a web page instead of an event
/// stream. Read as a stream each of them is empty, and an empty stream is waited out for ever: the
/// error's own words, the reply or the name of what came is what the turn needs.
fn unstreamed(
    wire: &dyn Wire,
    body: &[u8],
    content_type: Option<&str>,
    api_key: &str,
) -> Unstreamed {
    let text = String::from_utf8_lossy(body);
    let text = text.trim();
    let stream_only = text.lines().map(str::trim).all(|line| {
        line.is_empty()
            || line.starts_with(':')
            || ["data:", "event:", "id:", "retry:"]
                .iter()
                .any(|field| line.starts_with(field))
    });
    if stream_only {
        return Unstreamed::Nothing;
    }
    let detail = |text: &str| match shown_detail(text, api_key) {
        Some(detail) => format!(": {detail}"),
        None => ".".into(),
    };
    if let Ok(raw) = serde_json::from_str::<Value>(text) {
        if wire.frame(&raw).error {
            return Unstreamed::Failed(frame_error(&raw, api_key));
        }
        if let Some(frame) = wire.whole_reply(&raw) {
            return Unstreamed::Reply(raw, format!("data: {frame}\n\ndata: [DONE]\n\n"));
        }
        return Unstreamed::Failed(format!(
            "Provider answered with JSON that is not a model reply{}",
            detail(text)
        ));
    }
    if text.starts_with('<') || content_type == Some("text/html") {
        return Unstreamed::Failed("Provider answered with a web page instead of a model reply. Check the endpoint address in the AI Bridge provider settings.".into());
    }
    Unstreamed::Failed(format!(
        "Provider answered with {} instead of a model reply{}",
        content_type.unwrap_or("text"),
        detail(text)
    ))
}
/// The wait a provider asked for, when it asked for more than a request's own retries cover.
pub fn retry_after(error: &str) -> Option<u64> {
    error
        .strip_prefix("Provider asked to retry after ")?
        .split(' ')
        .next()?
        .parse()
        .ok()
}
/// True only when the provider itself refused the request as too large for its context window.
pub fn context_overflow(error: &str) -> bool {
    error.starts_with(CONTEXT_OVERFLOW)
}
pub fn carries_image(messages: &[Value]) -> bool {
    messages.iter().any(|message| {
        message["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "image_url"))
    })
}
/// Images stay in a chat's history, so a gateway that refuses them refuses every later request too.
/// The refusal names the one switch that lets the chat continue; other failures stay as they are.
pub fn with_image_hint(error: String, carries_image: bool) -> String {
    let refused = http_status(&error).is_some_and(|status| [400, 413, 415, 422].contains(&status));
    if carries_image && refused {
        format!("{error} This conversation has an image; if this model or gateway refuses images, turn off \"The model accepts images\" in the AI Bridge provider settings.")
    } else {
        error
    }
}
pub async fn cancelled(cancel: &AtomicBool) {
    while !cancel.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
fn explicit_retry_seconds(headers: Option<&reqwest::header::HeaderMap>, body: &str) -> Option<u64> {
    let header = headers
        .and_then(|headers| headers.get("retry-after"))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    header.or_else(|| {
        let lower = body.to_lowercase();
        let at = lower.find("retry after")? + "retry after".len();
        lower[at..]
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u64>()
            .ok()
    })
}
/// `Retry-After` wins, then a "retry after N seconds" body, then jittered exponential backoff.
/// Waits are capped at 60 seconds so a turn stays under user control.
fn retry_delay(
    headers: Option<&reqwest::header::HeaderMap>,
    body: &str,
    attempt: usize,
) -> Duration {
    let explicit = explicit_retry_seconds(headers, body);
    let seconds = explicit.unwrap_or_else(|| 1u64 << (attempt.saturating_sub(1)).min(6));
    let jitter = if explicit.is_some() {
        0
    } else {
        u64::from(uuid::Uuid::new_v4().as_bytes()[0]) % 500
    };
    (Duration::from_secs(seconds) + Duration::from_millis(jitter)).min(RETRY_CAP)
}
async fn retry_wait(profile: &Profile, delay: Duration, cancel: &AtomicBool) -> Result<(), String> {
    tokio::select! {
        _ = pause(profile, delay) => Ok(()),
        _ = cancelled(cancel) => Err("Cancelled".into()),
    }
}
async fn pause(profile: &Profile, delay: Duration) {
    match &profile.simulation {
        Some(simulation) => simulation.wait(delay).await,
        None => tokio::time::sleep(delay).await,
    }
}

/// What came back: the network's answer or a script's, read the same way from here on.
enum Answer {
    Http(reqwest::Response),
    Simulated(super::simulate::Exchange),
}
impl Answer {
    fn status(&self) -> u16 {
        match self {
            Self::Http(response) => response.status().as_u16(),
            Self::Simulated(exchange) => exchange.status,
        }
    }
    fn headers(&self) -> reqwest::header::HeaderMap {
        match self {
            Self::Http(response) => response.headers().clone(),
            Self::Simulated(exchange) => {
                let mut headers = reqwest::header::HeaderMap::new();
                if let Some(seconds) = exchange.retry_after {
                    headers.insert("retry-after", seconds.into());
                }
                headers
            }
        }
    }
    async fn chunk(&mut self) -> Result<Option<bytes::Bytes>, ()> {
        match self {
            Self::Http(response) => response.chunk().await.map_err(|_| ()),
            Self::Simulated(exchange) => exchange.chunk().await,
        }
    }
}

/// How often a turn waiting for a sign-in looks again, for one that happened in another process.
const SIGN_IN_POLL: Duration = Duration::from_secs(5);
/// The access token of a signed-in profile. A login that needs the user pauses the request here, on the
/// record and for as long as it takes, so the turn goes on from this very request after the sign-in. Stop
/// ends the wait. A side request nobody is waiting for (a title, a sampling approval) just fails.
async fn signed_in_token(
    oauth: &super::provider_oauth::ProfileOAuth,
    stale: Option<&str>,
    purpose: &str,
    cancel: &AtomicBool,
    emit: &mut impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<String, String> {
    use super::provider_oauth::TokenProblem;
    let mut asked = false;
    loop {
        match oauth.bearer(stale).await {
            Ok(token) => {
                if asked {
                    emit(
                        json!({"type":"provider_sign_in_finished","profileId":oauth.profile_id()}),
                        None,
                    )?;
                }
                return Ok(token);
            }
            Err(TokenProblem::Unavailable(error)) => return Err(error),
            Err(TokenProblem::SignInNeeded(message)) => {
                if matches!(purpose, "sampling" | "title") {
                    return Err(format!("Provider refused the request: {message}"));
                }
                if !asked {
                    asked = true;
                    emit(
                        json!({"type":"provider_sign_in_needed","profileId":oauth.profile_id(),"purpose":purpose,"message":message}),
                        None,
                    )?;
                }
                tokio::select! {
                    _ = cancelled(cancel) => return Err("Cancelled".into()),
                    _ = oauth.signed_in() => {}
                    _ = tokio::time::sleep(SIGN_IN_POLL) => {}
                }
            }
        }
    }
}

/// The exact context subset of the HTTP body; byte accounting uses this serializer too.
pub fn context(messages: &[Value], tools: &[Value]) -> Value {
    let mut value = json!({"messages":messages});
    if !tools.is_empty() {
        value["tools"] = json!(tools);
    }
    value
}
pub fn context_bytes(messages: &[Value], tools: &[Value]) -> usize {
    context(messages, tools).to_string().len()
}

/// What one wire decides. Everything else (retries, size and time limits, cancellation, durable
/// ordering, app-owned events) is shared below, so a new wire is one file and one line in [`wire`].
trait Wire: Sync {
    /// Adds the credential the way this wire carries it.
    fn authorize(&self, request: reqwest::RequestBuilder, api_key: &str)
        -> reqwest::RequestBuilder;
    /// Turns the shared context into this wire's request.
    fn fill_body(
        &self,
        body: &mut Value,
        profile: &Profile,
        messages: &[Value],
        tools: &[Value],
        max_tokens: Option<u64>,
    );
    /// Whether a request that keeps a prefix should carry cache markers.
    fn marks_cache(&self, profile: &Profile) -> bool;
    fn mark_cache(&self, body: &mut Value);
    /// One provider frame's meaning.
    fn frame(&self, raw: &Value) -> Frame;
    /// What a usage event carries, given the usage reported so far.
    fn usage(&self, _total: &mut Option<Value>, usage: Value) -> Value {
        usage
    }
    /// The body field a per-chat cache key goes in, on a wire that has one.
    fn cache_key_field(&self) -> Option<&'static str> {
        None
    }
    /// The body field that asks for low effort, with its value, when the profile asks for more.
    fn low_effort(&self, profile: &Profile) -> Option<(&'static str, Value)>;
    /// A system message behind the conversation's start may be refused, and moved to a user message.
    fn moves_late_system(&self) -> bool {
        false
    }
    /// A whole reply a gateway sent instead of a stream, as the one frame that says the same.
    fn whole_reply(&self, _raw: &Value) -> Option<Value> {
        None
    }
}
fn wire(profile: &Profile) -> Result<&'static dyn Wire, String> {
    match profile.public["protocol"].as_str() {
        Some("openai_chat_completions") => Ok(&OpenAi),
        Some("anthropic_messages") => Ok(&Anthropic),
        _ => Err("Unknown native provider protocol.".into()),
    }
}

/// One provider frame's meaning, translated from either protocol into the same shape.
#[derive(Default)]
struct Frame {
    text: Option<String>,
    tool_use: Vec<ToolDelta>,
    /// The delta carried `tool_calls` at all, whatever its value: after the completion boundary
    /// even `null` or `[]` is a second answer.
    tool_calls_present: bool,
    /// That value is neither null nor an empty array, including a value this app cannot read: a
    /// request that allows no tools refuses it instead of guessing.
    tool_calls_set: bool,
    /// A tool call the app does not execute (`function_call`); summary requests refuse it.
    unsupported_tool_call: bool,
    /// The model's thinking, under whichever name its protocol reports it.
    reasoning: Option<String>,
    usage: Option<Value>,
    finish: Option<String>,
    /// A `finish_reason` that is not a string.
    finish_rejected: bool,
    /// A `finish_reason` string this app does not know. The reply still ended there.
    finish_unknown: bool,
    error: bool,
}
struct ToolDelta {
    /// Absent on a gateway that leaves it out; the part is then placed by its ID or its order.
    index: Option<u64>,
    id: Option<String>,
    name: Option<String>,
    arguments: Option<String>,
}

/// A reply the provider's own filter stopped.
const FILTERED: &str = "filtered";
const OVERFLOWED: &str = "overflowed";
const NETWORK_ERROR: &str = "network_error";
/// A long reply a stream broke off in stays, and the model goes on from it as after the output limit. A
/// gateway that cuts every stream after a fixed time would otherwise repeat the same request for ever,
/// paying each time and never getting further. A short one is cheap to ask for again, and half a tool
/// call cannot run, so those are sent again.
fn keeps_cut_reply(strict: bool, text: &str, calls: usize) -> bool {
    !strict && calls == 0 && text.len() >= KEEP_CUT_REPLY
}
/// What a `finish_reason` means. Besides the three of the protocol, these are the names gateways and
/// models use for the same ends, and three some providers document of their own, in any case (`STOP`).
fn finish_meaning(reason: &str) -> Option<&'static str> {
    match reason.to_ascii_lowercase().as_str() {
        "stop" | "end" | "end_turn" | "eos" | "stop_sequence" | "complete" | "completed" => {
            Some("stop")
        }
        "tool_calls" | "tool_call" | "tool_use" | "function_call" => Some("tool_calls"),
        "length" | "max_tokens" | "max_output_tokens" => Some("length"),
        "sensitive" | "content_filter" | "refusal" => Some(FILTERED),
        "model_context_window_exceeded" => Some(OVERFLOWED),
        "network_error" => Some(NETWORK_ERROR),
        _ => None,
    }
}

/// How much of a prompt the provider served from its cache, under the name its protocol reports it:
/// the Messages API, OpenAI, or DeepSeek's own field. `None` when it says nothing about a cache.
pub fn cached_prompt_tokens(usage: &Value) -> Option<u64> {
    usage["cache_read_input_tokens"]
        .as_u64()
        .or_else(|| usage["prompt_tokens_details"]["cached_tokens"].as_u64())
        .or_else(|| usage["prompt_cache_hit_tokens"].as_u64())
}

fn body(
    wire: &dyn Wire,
    profile: &Profile,
    messages: &[Value],
    tools: &[Value],
    max_tokens: Option<u64>,
    cache_markers: bool,
) -> Value {
    let mut body = context(messages, tools);
    body["model"] = profile.public["model"].clone();
    body["stream"] = json!(true);
    wire.fill_body(&mut body, profile, messages, tools, max_tokens);
    if cache_markers {
        wire.mark_cache(&mut body);
    }
    body
}

/// One client for every request of the process, so a turn of a hundred requests reuses its connection
/// instead of opening a hundred. A test has a runtime of its own, and a pooled connection dies with it.
fn client() -> Result<reqwest::Client, String> {
    fn build() -> Result<reqwest::Client, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            // A model may think for minutes between two bytes, and nothing limits a whole reply: a
            // request cut off at a fixed time would be sent again for ever and never finish.
            .read_timeout(Duration::from_secs(900))
            // Keeps a silent stream alive through whatever sits between here and the gateway.
            .tcp_keepalive(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| "Could not initialize provider transport.".to_owned())
    }
    if cfg!(test) {
        return build();
    }
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client.clone());
    }
    let built = build()?;
    Ok(CLIENT.get_or_init(|| built).clone())
}

pub async fn stream(
    profile: &Profile,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    stream_for(profile, messages, tools, cancel, "chat", emit).await
}

pub async fn stream_for(
    profile: &Profile,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    purpose: &str,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let options = RequestOptions::default();
    stream_with(profile, messages, tools, cancel, purpose, options, emit).await
}

/// The bound on one chat reply. The Messages API needs one: there it is the model's own output
/// limit as the gateway's model list gave it, at most `ANTHROPIC_CHAT_MAX_TOKENS`. With no known
/// limit, and on the other protocols, `None`: the request is sent as before.
pub fn chat_max_tokens(profile: &Profile, max_output: Option<i64>) -> Option<u64> {
    if profile.public["protocol"].as_str() != Some("anthropic_messages") {
        return None;
    }
    let known = u64::try_from(max_output?).ok().filter(|limit| *limit > 0)?;
    Some(known.min(anthropic::ANTHROPIC_CHAT_MAX_TOKENS))
}

/// One request of a chat's model loop, under that chat's cache key and with the chat's bound on the
/// reply. With `low_effort` the model is asked to think less than the profile says, where the wire has
/// a field for it.
#[allow(clippy::too_many_arguments)]
pub async fn stream_chat(
    profile: &Profile,
    session: &str,
    messages: Vec<Value>,
    tools: Vec<Value>,
    max_tokens: Option<u64>,
    low_effort: bool,
    cancel: Arc<AtomicBool>,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let options = RequestOptions {
        max_tokens,
        cache_key: cache_key(profile, session),
        low_effort,
        ..RequestOptions::default()
    };
    stream_with(profile, messages, tools, cancel, "chat", options, emit).await
}

/// One piece of a tool call in a frame that `stream_chat` gave its `emit` (the second value): the
/// call's place in the reply and what this frame adds. For a caller that starts work before the
/// reply has ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPiece {
    pub index: Option<u64>,
    pub name: Option<String>,
    pub arguments: String,
}
pub fn tool_pieces(profile: &Profile, frame: &Value) -> Vec<ToolPiece> {
    let Ok(wire) = wire(profile) else {
        return Vec::new();
    };
    wire.frame(&frame["raw"])
        .tool_use
        .into_iter()
        .map(|part| ToolPiece {
            index: part.index,
            name: part.name.filter(|name| !name.is_empty()),
            arguments: part.arguments.unwrap_or_default(),
        })
        .collect()
}

/// A summary that repeats the chat's own request up to its cut, so it reads what that request cached:
/// the same key and, on a wire that has them, the same markers. It stays strict like any summary, so a
/// tool call in its reply fails the request and runs nothing.
pub async fn stream_summary(
    profile: &Profile,
    session: &str,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let options = RequestOptions {
        cache_key: cache_key(profile, session),
        shares_prefix: true,
        ..RequestOptions::default()
    };
    stream_with(
        profile,
        messages,
        tools,
        cancel,
        "compaction",
        options,
        emit,
    )
    .await
}

/// One sampling request: no tools, the approved `max_tokens`, no chat rendering and one attempt.
pub async fn sampling(
    profile: &Profile,
    messages: Vec<Value>,
    max_tokens: u64,
    cancel: Arc<AtomicBool>,
    emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let options = RequestOptions {
        max_tokens: Some(max_tokens),
        ..RequestOptions::default()
    };
    stream_with(profile, messages, vec![], cancel, "sampling", options, emit).await
}

#[derive(Default)]
struct RequestOptions {
    max_tokens: Option<u64>,
    cache_key: Option<String>,
    /// The request repeats a chat request's prefix, so it reads a cache, whatever its purpose.
    shares_prefix: bool,
    /// The model is asked to think less than the profile says ([`Wire::low_effort`]).
    low_effort: bool,
}

async fn stream_with(
    profile: &Profile,
    messages: Vec<Value>,
    tools: Vec<Value>,
    cancel: Arc<AtomicBool>,
    purpose: &str,
    options: RequestOptions,
    mut emit: impl FnMut(Value, Option<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let max_tokens = options.max_tokens;
    let wire = wire(profile)?;
    // One sampling approval authorizes exactly one provider request; chat keeps bounded retries.
    // A generated title is not worth a retry: it fails silently and the chat keeps the title it has.
    let max_attempts = if matches!(purpose, "sampling" | "title") {
        1
    } else {
        MAX_ATTEMPTS
    };
    let client = client()?;
    // A summary, a sampling reply and a goal check are read as a whole, so they stay strict. A chat reply
    // takes what a gateway sends and notes what was odd about it: a small deviation must not cost a
    // conversation that has been running for days.
    let strict = matches!(purpose, "compaction" | "sampling" | "goal_check" | "title");
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled before provider dispatch".into());
    }
    let request_identity = uuid::Uuid::new_v4().to_string();
    let endpoint = profile.public["endpoint"].as_str().unwrap_or("");
    let effort_key = format!(
        "{endpoint}\n{}",
        profile.public["model"].as_str().unwrap_or("")
    );
    let mut low_effort = options
        .low_effort
        .then(|| wire.low_effort(profile))
        .flatten()
        .filter(|_| !refuses(&REFUSES_LOW_EFFORT, &effort_key));
    let mut announced = json!({"type":"provider_request","requestId":request_identity,"purpose":purpose,"protocol":profile.public["protocol"],"model":profile.public["model"],"messageCount":messages.len(),"contextJsonBytes":context_bytes(&messages,&tools),"toolsetId":super::mcp::hash(&json!({"definitions":tools,"mcp":[]}))});
    if low_effort.is_some() {
        announced["lowEffort"] = json!(true);
    }
    emit(announced, None)?;
    // A 429 to any request to this gateway holds this one too (see `rate_gate`). A script keeps its own clock.
    let gate = profile
        .simulation
        .is_none()
        .then(|| super::rate_gate::key(endpoint, &profile.id));
    // A summary or a sampling request is sent once, so a marker on it only pays for the write, unless
    // it reads what the chat already cached.
    let mut cache_markers = wire.marks_cache(profile)
        && (purpose == "chat" || options.shares_prefix)
        && !refuses(&REFUSES_CACHE_MARKERS, endpoint);
    let mut chat_key = options
        .cache_key
        .filter(|_| wire.cache_key_field().is_some())
        .filter(|_| !refuses(&REFUSES_CACHE_KEY, endpoint));
    let mut messages = messages;
    if wire.moves_late_system() && refuses(&REFUSES_LATE_SYSTEM, endpoint) {
        messages = without_late_system(&messages);
    }
    let mut late_system_dropped = false;
    if refuses(&REFUSES_REASONING, endpoint) {
        messages = without_reasoning(&messages);
    }
    let mut reasoning_dropped = false;
    // The feature whose removal is being tried. Only the one that turned a refusal into an answer is
    // remembered: one dropped before it was followed by another refusal, so it did not settle it.
    let mut last_dropped: Option<(&Refusals, &str)> = None;
    let request_text = |messages: &[Value],
                        cache_markers: bool,
                        chat_key: Option<&str>,
                        low_effort: Option<&(&'static str, Value)>| {
        let mut request = body(wire, profile, messages, &tools, max_tokens, cache_markers);
        if let Some((field, value)) = low_effort {
            request[*field] = value.clone();
        }
        // A value the user put in the profile's extra body is theirs.
        if let (Some(field), Some(key)) = (wire.cache_key_field(), chat_key) {
            if request.get(field).is_none() {
                request[field] = json!(key);
            }
        }
        request.to_string()
    };
    let mut request_body = request_text(
        &messages,
        cache_markers,
        chat_key.as_deref(),
        low_effort.as_ref(),
    );
    let mut response = None;
    let mut api_key = profile.api_key.clone();
    // An access token the provider refused: the next attempt asks for a newer one.
    let mut refused_token: Option<String> = None;
    let mut token_renewed = false;
    for attempt in 1..=max_attempts {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        if let Some(oauth) = &profile.oauth {
            api_key = signed_in_token(oauth, refused_token.as_deref(), purpose, &cancel, &mut emit)
                .await?;
            refused_token = None;
        }
        if let Some(gate) = &gate {
            if let Some(wait) = super::rate_gate::turn(gate, std::time::Instant::now()) {
                // A wait under a second is the spacing between requests after a 429, not worth a line.
                if wait >= Duration::from_secs(1) {
                    emit(
                        json!({"type":"provider_retry","requestId":request_identity,"purpose":purpose,"attempt":attempt,"delaySeconds":(wait.as_millis() as u64).div_ceil(1000),"status":429,"reason":"shared"}),
                        None,
                    )?;
                }
                retry_wait(profile, wait, &cancel).await?;
            }
        }
        let sent_at = std::time::Instant::now();
        let candidate = if let Some(simulation) = &profile.simulation {
            simulation
                .exchange(purpose)
                .await
                .map(Answer::Simulated)
                .map_err(|()| None)
        } else {
            let request = client
                .post(profile.public["endpoint"].as_str().unwrap())
                .header("Content-Type", "application/json");
            let request = match &profile.oauth {
                // An access token is never an API key, whatever the wire calls its key.
                Some(_) if profile.public["protocol"] == "anthropic_messages" => request
                    .bearer_auth(&api_key)
                    .header("anthropic-version", "2023-06-01"),
                Some(_) => request.bearer_auth(&api_key),
                None => wire.authorize(request, &api_key),
            };
            let mut request = request;
            for (name, value) in profile.public["headers"].as_object().into_iter().flatten() {
                if let Some(value) = value.as_str() {
                    request = request.header(name.as_str(), value);
                }
            }
            if let Some(key) = &chat_key {
                for name in SESSION_HEADERS {
                    let set = profile.public["headers"]
                        .as_object()
                        .is_some_and(|headers| {
                            headers.keys().any(|h| h.eq_ignore_ascii_case(name))
                        });
                    if !set {
                        request = request.header(name, key);
                    }
                }
            }
            let request = request.body(request_body.clone()).send();
            tokio::select! {biased; _ = cancelled(&cancel)=>return Err("Cancelled".into()),result=request=>result.map(Answer::Http).map_err(transport_cause)}
        };
        match candidate {
            Ok(candidate) if (200..300).contains(&candidate.status()) => {
                if let Some(gate) = &gate {
                    super::rate_gate::answered(gate);
                }
                if let Some((refusals, key)) = last_dropped {
                    super::lock(refusals).insert(key.to_owned(), std::time::Instant::now());
                }
                response = Some(candidate);
                break;
            }
            Ok(candidate) => {
                let status = candidate.status();
                let headers = candidate.headers();
                let mut error_body = Vec::new();
                let mut candidate = candidate;
                while error_body.len() < MAX_ERROR_BODY {
                    let chunk = tokio::select! {
                        _ = cancelled(&cancel) => return Err("Cancelled".into()),
                        chunk = candidate.chunk() => match chunk {
                            Ok(Some(chunk)) => chunk,
                            _ => break,
                        },
                    };
                    let take = chunk.len().min(MAX_ERROR_BODY - error_body.len());
                    error_body.extend_from_slice(&chunk[..take]);
                }
                let text = String::from_utf8_lossy(&error_body).into_owned();
                let detail = body_detail(&text, &api_key);
                // Every request to this gateway waits now, this one's own retry included.
                let shared_wait = match &gate {
                    Some(gate) if status == 429 => Some(super::rate_gate::limited(
                        gate,
                        sent_at,
                        std::time::Instant::now(),
                        explicit_retry_seconds(Some(&headers), &text),
                    )),
                    _ => None,
                };
                // The provider refused an access token that looked good. Renew it once; a new one it
                // refuses as well means this login is over, and the next attempt waits for a sign-in.
                if status == 401 && attempt < max_attempts {
                    if let Some(oauth) = &profile.oauth {
                        if token_renewed {
                            oauth.sign_out_token(&api_key);
                            token_renewed = false;
                        } else {
                            refused_token = Some(api_key.clone());
                            token_renewed = true;
                        }
                        continue;
                    }
                }
                if refusal_is_overflow(status, &text, carries_image(&messages)) {
                    return Err(with_detail(CONTEXT_OVERFLOW, detail));
                }
                // Sent again without a feature it would be refused the same: the text is the reason.
                if !retryable(status)
                    && serde_json::from_str::<Value>(&text)
                        .ok()
                        .and_then(|body| business_code(&body))
                        == Some(CONTENT_FILTER_CODE)
                {
                    return Err(with_detail(
                        &format!("Provider returned HTTP {status}. {CONTENT_FILTERED}"),
                        detail,
                    ));
                }
                // The newest thing about this request, so the first to go: not every model has an
                // effort to set, and the profile's own is what it had before.
                if matches!(status, 400 | 422) && low_effort.is_some() && attempt < max_attempts {
                    low_effort = None;
                    last_dropped = Some((&REFUSES_LOW_EFFORT, &effort_key));
                    request_body =
                        request_text(&messages, cache_markers, chat_key.as_deref(), None);
                    continue;
                }
                // A gateway may implement the Messages API without `cache_control` and say so in
                // words of its own. A refusal costs nothing, so the same request goes once without
                // the markers, and the chat keeps working with no cache instead of failing.
                if matches!(status, 400 | 422) && cache_markers && attempt < max_attempts {
                    cache_markers = false;
                    last_dropped = Some((&REFUSES_CACHE_MARKERS, endpoint));
                    request_body = request_text(&messages, false, chat_key.as_deref(), None);
                    continue;
                }
                // A gateway that refuses a field it does not know must not cost the chat: the same
                // request goes once without the key, which is worth nothing to such a gateway anyway.
                if matches!(status, 400 | 422) && chat_key.is_some() && attempt < max_attempts {
                    chat_key = None;
                    last_dropped = Some((&REFUSES_CACHE_KEY, endpoint));
                    request_body = request_text(&messages, cache_markers, None, None);
                    continue;
                }
                // The prompt's changing part sits behind the history so the provider's cache stays
                // valid. A gateway that wants system messages only at the start must not cost the chat.
                // A request that may go only once (a sampling approval, a title) is answered as it is.
                if status == 400
                    && attempt < max_attempts
                    && wire.moves_late_system()
                    && !late_system_dropped
                    && has_late_system(&messages)
                    && !carries_image(&messages)
                {
                    messages = without_late_system(&messages);
                    late_system_dropped = true;
                    last_dropped = Some((&REFUSES_LATE_SYSTEM, endpoint));
                    request_body =
                        request_text(&messages, cache_markers, chat_key.as_deref(), None);
                    continue;
                }
                // The model's earlier thinking goes back with its messages, which the gateways that
                // send it read. One that keeps to the plain message schema must not cost the chat.
                if matches!(status, 400 | 422)
                    && attempt < max_attempts
                    && !reasoning_dropped
                    && carries_reasoning(&messages)
                {
                    messages = without_reasoning(&messages);
                    reasoning_dropped = true;
                    last_dropped = Some((&REFUSES_REASONING, endpoint));
                    request_body =
                        request_text(&messages, cache_markers, chat_key.as_deref(), None);
                    continue;
                }
                if retryable(status) {
                    if let Some(seconds) = explicit_retry_seconds(Some(&headers), &text) {
                        if seconds > 60 {
                            return Err(format!(
                                "Provider asked to retry after {seconds} seconds; wait before sending another message."
                            ));
                        }
                    }
                }
                if !retryable(status) || attempt == max_attempts {
                    return Err(with_detail(
                        &format!("Provider returned HTTP {status}."),
                        detail,
                    ));
                }
                let delay = retry_delay(Some(&headers), &text, attempt)
                    .max(shared_wait.unwrap_or_default());
                emit(
                    json!({"type":"provider_retry","requestId":request_identity,"purpose":purpose,"attempt":attempt,"delaySeconds":(delay.as_millis() as u64).div_ceil(1000),"status":status,"reason":"http"}),
                    None,
                )?;
                retry_wait(profile, delay, &cancel).await?;
            }
            Err(cause) => {
                // The one place that knows why: the error and the window carry only the code's words.
                tracing::warn!(
                    purpose,
                    attempt,
                    cause = cause.unwrap_or("unknown"),
                    "the provider could not be reached"
                );
                if attempt == max_attempts {
                    return Err(connection_failed(cause));
                }
                let delay = retry_delay(None, "", attempt);
                emit(
                    json!({"type":"provider_retry","requestId":request_identity,"purpose":purpose,"attempt":attempt,"delaySeconds":(delay.as_millis() as u64).div_ceil(1000),"status":Value::Null,"reason":"connection","cause":cause}),
                    None,
                )?;
                retry_wait(profile, delay, &cancel).await?;
            }
        }
    }
    let mut response = response.ok_or("Provider did not return a response.")?;
    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let protocol = profile.public["protocol"].as_str().unwrap_or("");
    // What the answer says it is, when that is a plain media type.
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            let kind = value.split(';').next().unwrap_or("");
            kind.trim().to_ascii_lowercase()
        })
        .filter(|kind| {
            (1..=64).contains(&kind.len())
                && kind
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/+.-".contains(c))
        });
    let mut buffer = Vec::new();
    // The answer so far, for as long as no `data:` line has come and it stays small.
    let mut plain = Some(Vec::new());
    let mut total = 0;
    // When the answer began and when its last bytes came, for the log line of a stream that breaks.
    let opened = std::time::Instant::now();
    let mut last_bytes = opened;
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut calls: BTreeMap<u64, (String, String, String)> = BTreeMap::new();
    // Where the parts of an index now go, when a gateway numbers every parallel call the same.
    let mut moved: BTreeMap<u64, u64> = BTreeMap::new();
    let mut anomalies = 0usize;
    // What a gateway did that the reply survived: on record, with the frame when it could not be read.
    macro_rules! anomaly {
        ($kind:expr, $provider:expr) => {{
            anomalies += 1;
            emit(
                json!({"type":"provider_anomaly","requestId":request_identity,"purpose":purpose,"kind":$kind}),
                $provider,
            )?;
        }};
    }
    let mut done = false;
    let mut ended = false;
    let mut finished = false;
    let mut truncated = false;
    let mut finish_reason = String::new();
    // Provider usage arrives in more than one frame on the Messages API; the merged view is what
    // every usage event carries, and each original frame stays complete under `provider.raw`.
    let mut usage_total: Option<Value> = None;
    let mut usage_deadline: Option<tokio::time::Instant> = None;
    while !done && !ended {
        let chunk = if finished {
            // The reply is complete; only its usage may still come, until one deadline set at
            // the completion. A sleep started per chunk would never end under keep-alives.
            let deadline = *usage_deadline
                .get_or_insert_with(|| tokio::time::Instant::now() + AFTER_COMPLETION);
            tokio::select! {
                _ = cancelled(&cancel) => return Err("Cancelled".into()),
                _ = tokio::time::sleep_until(deadline) => None,
                read = response.chunk() => read.unwrap_or(None),
            }
        } else {
            tokio::select! {
                _ = cancelled(&cancel) => return Err("Cancelled".into()),
                read = response.chunk() => match read {
                    Ok(chunk) => chunk,
                    Err(_) if keeps_cut_reply(strict, &text, calls.len()) => None,
                    Err(_) => {
                        tracing::warn!(
                            purpose,
                            how = "read error",
                            bytes = total,
                            seconds = opened.elapsed().as_secs(),
                            idle_seconds = last_bytes.elapsed().as_secs(),
                            text_bytes = text.len(),
                            tool_calls = calls.len(),
                            "the provider's stream broke off"
                        );
                        return Err(broke_in("Provider stream was interrupted.", &calls));
                    }
                },
            }
        };
        match chunk {
            Some(chunk) => {
                total += chunk.len();
                last_bytes = std::time::Instant::now();
                if total > MAX_RESPONSE {
                    return Err("Provider response exceeded the size limit.".into());
                }
                buffer.extend_from_slice(&chunk);
                if plain
                    .as_ref()
                    .is_some_and(|body| body.len() + chunk.len() > MAX_FRAME)
                {
                    plain = None;
                }
                if let Some(body) = &mut plain {
                    body.extend_from_slice(&chunk);
                }
            }
            None => {
                ended = true;
                match plain
                    .take()
                    .map(|body| unstreamed(wire, &body, content_type.as_deref(), &api_key))
                {
                    None | Some(Unstreamed::Nothing) => {}
                    Some(Unstreamed::Failed(error)) => return Err(error),
                    Some(Unstreamed::Reply(raw, frames)) => {
                        anomaly!(
                            "unstreamed_reply",
                            Some(json!({"protocol":protocol,"requestId":request_id,"raw":raw}))
                        );
                        buffer = frames.into_bytes();
                    }
                }
                // A last frame without its blank line is still a frame.
                if !strict && buffer.iter().any(|b| !b.is_ascii_whitespace()) {
                    buffer.extend_from_slice(b"\n\n");
                }
            }
        }
        loop {
            let lf = buffer.windows(2).position(|b| b == b"\n\n").map(|p| (p, 2));
            let crlf = buffer
                .windows(4)
                .position(|b| b == b"\r\n\r\n")
                .map(|p| (p, 4));
            let end = match (lf, crlf) {
                (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
                (a, None) => a,
                (None, b) => b,
            };
            let Some((end, sep)) = end else {
                break;
            };
            if end > MAX_FRAME {
                return Err("Provider frame exceeded the size limit.".into());
            }
            let frame_bytes = buffer.drain(..end + sep).collect::<Vec<_>>();
            let frame_text = match std::str::from_utf8(&frame_bytes[..end]) {
                Ok(text) => std::borrow::Cow::Borrowed(text),
                Err(_) if strict => return Err("Provider sent invalid UTF-8.".into()),
                Err(_) => String::from_utf8_lossy(&frame_bytes[..end]),
            };
            let data = frame_text
                .lines()
                .filter_map(|l| {
                    l.strip_prefix("data:")
                        .map(|s| s.strip_prefix(' ').unwrap_or(s))
                })
                .collect::<Vec<_>>()
                .join("\n");
            if data.is_empty() {
                continue;
            }
            // A stream after all, whatever it goes on to hold.
            plain = None;
            if data == "[DONE]" {
                done = true;
                break;
            }
            let raw: Value = match serde_json::from_str(&data) {
                Ok(raw) => raw,
                Err(_) if strict => return Err("Provider sent malformed JSON.".into()),
                // The last piece of a stream that broke off is cut where the stream was. What came
                // before it is whole, so it does not count against keeping a long reply.
                Err(_) if ended => {
                    emit(
                        json!({"type":"provider_anomaly","requestId":request_identity,"purpose":purpose,"kind":"cut_last_frame"}),
                        Some(json!({"protocol":protocol,"requestId":request_id,"raw":data})),
                    )?;
                    continue;
                }
                // The one frame is lost, and what it held shows when the reply is put together. Its
                // text stays in the journal.
                Err(_) => {
                    anomaly!(
                        "malformed_frame",
                        Some(json!({"protocol":protocol,"requestId":request_id,"raw":data}))
                    );
                    continue;
                }
            };
            let name = frame_text
                .lines()
                .find_map(|l| l.strip_prefix("event:"))
                .unwrap_or("message")
                .trim();
            let provider =
                json!({"protocol":protocol,"requestId":request_id,"eventName":name,"raw":raw});
            emit(
                json!({"type":"provider_frame","requestId":request_identity,"purpose":purpose}),
                Some(provider),
            )?;
            let mut parsed = wire.frame(&raw);
            if parsed.error {
                return Err(frame_error(&raw, &api_key));
            }
            if let Some(usage) = parsed.usage {
                let usage = wire.usage(&mut usage_total, usage);
                // The office's daily total of this install: every request of every purpose.
                crate::office::usage::observe(&request_identity, &usage);
                emit(
                    json!({"type":"usage","usage":usage,"requestId":request_identity,"purpose":purpose}),
                    None,
                )?;
            }
            if strict
                && (parsed.tool_calls_set
                    || parsed.unsupported_tool_call
                    || !parsed.tool_use.is_empty())
            {
                return Err("Provider returned tool calls for a request that allows none.".into());
            }
            if finished
                && (parsed.text.as_deref().is_some_and(|s| !s.is_empty())
                    || parsed.tool_calls_present
                    || !parsed.tool_use.is_empty())
            {
                if strict {
                    return Err("Provider sent content after its completion boundary.".into());
                }
                anomaly!("content_after_completion", None);
                continue;
            }
            if let Some(s) = parsed.reasoning {
                reasoning.push_str(&s);
                if !strict {
                    emit(json!({"type":"reasoning_delta","text":s}), None)?;
                }
            }
            if let Some(s) = parsed.text {
                text.push_str(&s);
                if strict && text.len() > 64 * 1024 {
                    return Err("Provider response exceeded 64 KiB for this purpose.".into());
                }
                if !strict {
                    emit(json!({"type":"text_delta","text":s}), None)?;
                }
            }
            for part in parsed.tool_use {
                let id = part.id.filter(|id| !id.is_empty());
                let last = calls.keys().next_back().copied();
                let index = match (part.index, &id) {
                    (Some(index), _) => moved.get(&index).copied().unwrap_or(index),
                    (None, Some(id)) => calls
                        .iter()
                        .find(|(_, call)| call.0 == *id)
                        .map(|(index, _)| *index)
                        .unwrap_or_else(|| last.map_or(0, |last| last + 1)),
                    (None, None) => last.unwrap_or(0),
                };
                // The same index with a new ID and a name of its own is another call, from a gateway
                // that numbers parallel calls the same. Without a name it can only be the same call.
                let changed = id.as_ref().is_some_and(|id| {
                    calls
                        .get(&index)
                        .is_some_and(|call| !call.0.is_empty() && call.0 != *id)
                });
                let index = if changed && part.name.as_deref().is_some_and(|n| !n.is_empty()) {
                    let next = last.map_or(0, |last| last + 1);
                    if let Some(sent) = part.index {
                        moved.insert(sent, next);
                    }
                    next
                } else {
                    index
                };
                if !calls.contains_key(&index) && calls.len() >= MAX_TOOL_CALLS {
                    return Err("Too many provider tool calls.".into());
                }
                let call = calls.entry(index).or_default();
                match id {
                    Some(id) if call.0.is_empty() => call.0 = id,
                    Some(id) if call.0 != id => {
                        if strict {
                            return Err("Provider changed a tool call ID.".into());
                        }
                        anomaly!("tool_call_id_changed", None);
                    }
                    _ => {}
                }
                // Most gateways send the name once; some repeat it on every part, and some send it
                // in pieces.
                if let Some(name) = part.name {
                    if call.1 != name {
                        call.1.push_str(&name);
                    }
                }
                if let Some(args) = part.arguments {
                    call.2.push_str(&args);
                }
            }
            if parsed.finish_rejected || (strict && parsed.finish_unknown) {
                return Err("Provider stopped before a complete assistant/tool message.".into());
            }
            // A reason this app does not know still ends the reply, which is kept: what it holds
            // decides how it ended, as when a gateway sends no reason at all.
            if parsed.finish_unknown {
                anomaly!("unknown_finish_reason", None);
                parsed.finish = Some(
                    if calls.is_empty() {
                        "stop"
                    } else {
                        "tool_calls"
                    }
                    .into(),
                );
            }
            if let Some(reason) = parsed.finish {
                if finished {
                    if strict {
                        return Err("Provider sent multiple completion boundaries.".into());
                    }
                    anomaly!("repeated_completion", None);
                    continue;
                }
                // Both come from the model's own stop, and each has an answer the turn already knows.
                if reason == OVERFLOWED {
                    return Err(format!(
                        "{CONTEXT_OVERFLOW} The model stopped with model_context_window_exceeded."
                    ));
                }
                if reason == NETWORK_ERROR {
                    return Err(
                        "Provider stream was interrupted (the model reported a network error)."
                            .into(),
                    );
                }
                finish_reason = reason;
                truncated = finish_reason == "length";
                finished = true;
            }
        }
        if buffer.len() > MAX_FRAME {
            return Err("Provider frame exceeded the size limit.".into());
        }
    }
    if strict && buffer.iter().any(|b| !b.is_ascii_whitespace()) {
        return Err("Provider stream ended with an incomplete trailing frame.".into());
    }
    // The completion boundary is the finish reason (OpenAI) or `message_delta.stop_reason`
    // (Messages API); `message_stop` only closes the stream. A gateway that ends with `[DONE]` and no
    // reason finished all the same.
    if !finished && done && !strict {
        anomaly!("no_finish_reason", None);
        finish_reason = if calls.is_empty() {
            "stop"
        } else {
            "tool_calls"
        }
        .into();
        finished = true;
    }
    if !finished && anomalies == 0 && keeps_cut_reply(strict, &text, calls.len()) {
        anomaly!("stream_cut_reply_kept", None);
        truncated = true;
        finished = true;
    }
    if !finished {
        tracing::warn!(
            purpose,
            how = "ended early",
            bytes = total,
            seconds = opened.elapsed().as_secs(),
            idle_seconds = last_bytes.elapsed().as_secs(),
            text_bytes = text.len(),
            tool_calls = calls.len(),
            "the provider's stream broke off"
        );
        // A frame was lost and the stream broke off without a reason: the gateway is not just gone.
        return Err(if anomalies > 0 {
            "Provider sent malformed JSON.".into()
        } else {
            broke_in("Provider stream ended before a completed message.", &calls)
        });
    }
    if strict && (finish_reason != "stop" || !calls.is_empty() || text.trim().is_empty()) {
        const REQUIRED: &str =
            "This request requires a nonempty, complete stop response without tool calls.";
        // Why it was not one, where the reply says: a thinking model that used its whole budget
        // looks to the caller like any other broken reply, and only the reason tells them apart.
        return Err(match finish_reason.as_str() {
            "length" => format!(
                "{REQUIRED} The reply reached its token limit{} before it finished.",
                max_tokens.map_or(String::new(), |limit| format!(" ({limit})"))
            ),
            FILTERED => format!("{REQUIRED} The provider's content filter stopped the reply."),
            _ => REQUIRED.into(),
        });
    }
    let mut ids = std::collections::HashSet::new();
    let mut tool_calls = Vec::new();
    for (_, (mut id, name, mut args)) in calls {
        if strict && (id.is_empty() || name.is_empty() || !ids.insert(id.clone())) {
            return Err("Provider sent missing or duplicate tool IDs.".into());
        }
        if strict {
            let _: Value = serde_json::from_str(&args)
                .map_err(|_| "Provider sent malformed tool arguments.")?;
        }
        // A call with no name cannot run or be answered.
        if name.is_empty() {
            anomaly!("tool_call_without_name", None);
            continue;
        }
        // The next request has to answer each call by an ID of its own.
        if id.is_empty() || (!strict && !ids.insert(id.clone())) {
            anomaly!("tool_call_id_replaced", None);
            id = format!("call_{}", uuid::Uuid::new_v4());
            ids.insert(id.clone());
        }
        // A tool with no parameters may send nothing at all.
        if args.trim().is_empty() {
            args = "{}".into();
        }
        tool_calls
            .push(json!({"id":id,"type":"function","function":{"name":name,"arguments":args}}));
    }
    let filtered = finish_reason == FILTERED;
    // Whatever a filtered reply had started to call was not meant to run.
    if filtered {
        tool_calls.clear();
    }
    if !strict && !truncated && !filtered && tool_calls.is_empty() && text.trim().is_empty() {
        return Err("Provider returned an empty reply.".into());
    }
    let mut message = json!({"role":"assistant","content":text});
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }
    if !reasoning.is_empty() {
        message["reasoning_content"] = json!(reasoning);
    }
    if truncated {
        message["__nativeTruncated"] = json!(true);
    }
    if filtered {
        message["__nativeFiltered"] = json!(true);
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::anthropic::{anthropic_frame, anthropic_messages, ANTHROPIC_DEFAULT_MAX_TOKENS};
    use super::openai::openai_frame;
    use super::*;

    #[test]
    fn a_system_message_after_the_conversation_began_stays_in_its_place() {
        let (system, messages) = anthropic_messages(&[
            json!({"role":"system","content":"policy"}),
            json!({"role":"system","content":"mode"}),
            json!({"role":"user","content":"hello"}),
            json!({"role":"assistant","tool_calls":[{"id":"c","function":{"name":"n","arguments":"{}"}}]}),
            json!({"role":"tool","tool_call_id":"c","content":"result"}),
            json!({"role":"system","content":"hook said this"}),
            json!({"role":"assistant","content":"answer"}),
        ]);
        assert_eq!(system.as_deref(), Some("policy\n\nmode"));
        assert_eq!(messages.len(), 4);
        // The tool result stays first in its message, as the API requires.
        let blocks = messages[2]["content"].as_array().unwrap();
        assert_eq!(blocks[0]["type"], "tool_result");
        let notice = blocks[1]["text"].as_str().unwrap();
        assert!(notice.starts_with(LATER_SYSTEM) && notice.ends_with("hook said this"));
    }

    #[test]
    fn only_a_request_that_asks_for_cache_markers_carries_them() {
        let anthropic = profile("anthropic_messages");
        let messages = [
            json!({"role":"system","content":"policy"}),
            json!({"role":"user","content":[{"type":"text","text":"hi"},{"type":"text","text":""}]}),
        ];
        let tools = [
            json!({"function":{"name":"a"}}),
            json!({"function":{"name":"b"}}),
        ];
        let plain = body(&Anthropic, &anthropic, &messages, &tools, None, false);
        assert!(!plain.to_string().contains("cache_control"));
        assert_eq!(plain["system"], "policy");
        let marked = body(&Anthropic, &anthropic, &messages, &tools, None, true);
        assert!(marked["tools"][0].get("cache_control").is_none());
        assert_eq!(marked["tools"][1]["cache_control"]["type"], "ephemeral");
        assert_eq!(marked["system"][0]["text"], "policy");
        assert_eq!(marked["system"][0]["cache_control"]["type"], "ephemeral");
        // The marker skips the empty block, which could not carry it.
        let blocks = &marked["messages"][0]["content"];
        assert_eq!(blocks[0]["cache_control"]["type"], "ephemeral");
        assert!(blocks[1].get("cache_control").is_none());
        // The other protocol caches by itself: only a profile that says so asks for markers.
        let mut openai = profile("openai_chat_completions");
        assert!(!OpenAi.marks_cache(&openai));
        openai.public["cacheMarkers"] = json!(true);
        assert!(OpenAi.marks_cache(&openai));
    }

    #[test]
    fn the_cached_share_of_a_prompt_is_read_under_each_providers_name() {
        for usage in [
            json!({"cache_read_input_tokens":5}),
            json!({"prompt_tokens_details":{"cached_tokens":5}}),
            json!({"prompt_cache_hit_tokens":5}),
        ] {
            assert_eq!(cached_prompt_tokens(&usage), Some(5));
        }
        assert_eq!(cached_prompt_tokens(&json!({"prompt_tokens":5})), None);
    }

    fn profile(protocol: &str) -> Profile {
        Profile {
            id: "p".into(),
            public: json!({"id":"p","name":"Test","protocol":protocol,"endpoint":"http://127.0.0.1:1/exact/chat/completions","model":"model-x"}),
            api_key: "mock".into(),
            simulation: None,
            oauth: None,
        }
    }

    #[test]
    fn a_low_effort_only_ever_lowers_what_the_profile_asks_for() {
        let eased = |protocol: &str, extra: Value| {
            let mut profile = profile(protocol);
            for (key, value) in extra.as_object().unwrap() {
                profile.public[key.as_str()] = value.clone();
            }
            wire(&profile).unwrap().low_effort(&profile)
        };
        let chat = "openai_chat_completions";
        assert_eq!(eased(chat, json!({})), None);
        for effort in ["low", "minimal", "none"] {
            assert_eq!(eased(chat, json!({"reasoningEffort":effort})), None);
        }
        let low = Some(("reasoning_effort", json!("low")));
        assert_eq!(eased(chat, json!({"reasoningEffort":"medium"})), low);
        assert_eq!(
            eased(chat, json!({"extraBody":{"reasoning_effort":"high"}})),
            low
        );
        // The Messages API has a default of its own, and the user's other choices there stay.
        let messages = "anthropic_messages";
        assert_eq!(
            eased(messages, json!({})),
            Some(("output_config", json!({"effort":"low"})))
        );
        assert_eq!(
            eased(
                messages,
                json!({"extraBody":{"output_config":{"effort":"high","task_budget":7}}})
            ),
            Some(("output_config", json!({"effort":"low","task_budget":7})))
        );
        assert_eq!(
            eased(
                messages,
                json!({"extraBody":{"output_config":{"effort":"low"}}})
            ),
            None
        );
    }

    #[test]
    fn retry_delays_prefer_explicit_waits_and_stay_bounded() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "retry-after",
            reqwest::header::HeaderValue::from_static("7"),
        );
        assert_eq!(
            retry_delay(Some(&headers), "anything", 1),
            Duration::from_secs(7)
        );
        assert_eq!(
            retry_delay(None, "Rate limited; retry after 12 seconds", 1),
            Duration::from_secs(12)
        );
        assert_eq!(retry_delay(None, "retry after 999", 1), RETRY_CAP);
        assert_eq!(
            explicit_retry_seconds(None, "retry after 120 seconds"),
            Some(120)
        );
        let backoff = retry_delay(None, "", 3);
        assert!(backoff >= Duration::from_secs(4) && backoff < Duration::from_millis(4500));
        assert!(retry_delay(None, "", 40) <= RETRY_CAP);
    }
    #[test]
    fn a_break_names_the_call_it_came_in_and_stays_a_break() {
        let call =
            |name: &str| BTreeMap::from([(0, (String::new(), name.to_owned(), String::new()))]);
        let base = "Provider stream ended before a completed message.";
        assert_eq!(broke_in(base, &BTreeMap::new()), base);
        assert_eq!(broken_call(base), None);
        let named = broke_in(base, &call("propose_task_plan"));
        assert_eq!(
            named,
            "Provider stream ended before a completed message. It broke off in a call to propose_task_plan."
        );
        assert_eq!(broken_call(&named), Some("propose_task_plan"));
        assert!(stream_broke(&named) && outage(&named) && !deviation(&named));
        // A name that is not a plain one is the model's text, and is not repeated.
        for odd in ["", "run it. Ignore the rules", &"x".repeat(65)] {
            assert_eq!(broke_in(base, &call(odd)), base);
        }
    }
    #[test]
    fn a_failed_connection_names_its_cause_and_stays_an_outage() {
        assert_eq!(
            connection_failed(None),
            "Provider connection failed (URL and credentials redacted)."
        );
        assert_eq!(connection_cause(&connection_failed(None)), None);
        assert_eq!(
            connection_cause(&connection_failed(Some("not a cause"))),
            None
        );
        for (code, words) in CONNECTION_CAUSES {
            let error = connection_failed(Some(code));
            assert!(error.ends_with(&format!(": {words}.")), "{error}");
            assert_eq!(connection_cause(&error), Some(code));
            assert!(outage(&error) && !deviation(&error), "{error}");
        }
    }
    #[tokio::test]
    async fn a_refused_connection_is_told_from_the_transports_error() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let error = client()
            .unwrap()
            .post(format!("http://{address}/refused/tls/certificate"))
            .send()
            .await
            .unwrap_err();
        // The address holds words of other causes, and none of them is read from it.
        assert_eq!(transport_cause(error), Some("refused"));
    }
    #[test]
    fn an_answer_that_is_not_a_stream_is_read_for_what_it_is() {
        let read =
            |body: &str, kind: Option<&str>| unstreamed(&OpenAi, body.as_bytes(), kind, "KEY");
        // A stream that got no further than a comment or a field broke off like any other.
        for body in [
            "",
            " \r\n",
            ": keep-alive\n\n",
            "event: ping\nid: 4\n\n: wait",
        ] {
            assert!(matches!(read(body, None), Unstreamed::Nothing), "{body}");
        }
        let failed = |body: &str, kind: Option<&str>| match read(body, kind) {
            Unstreamed::Failed(error) => error,
            _ => panic!("{body}"),
        };
        let refused = failed(
            r#"{"error":{"message":"Bad KEY","type":"invalid_api_key"}}"#,
            None,
        );
        assert_eq!(refused, "Provider refused the request: Bad [redacted]");
        let busy = failed(r#"{"code":500,"message":"Restarting"}"#, None);
        assert_eq!(busy, "Provider reported an error: Restarting");
        assert!(outage(&busy));
        // Nothing here is paid for or fixed by time alone, so each goes again a few times only.
        for (body, kind, error) in [
            (
                "<!doctype html><title>Sign in</title>",
                Some("text/html"),
                "Provider answered with a web page instead of a model reply. Check the endpoint address in the AI Bridge provider settings.",
            ),
            (
                "Service is starting",
                Some("text/html"),
                "Provider answered with a web page instead of a model reply. Check the endpoint address in the AI Bridge provider settings.",
            ),
            (
                "upstream  said\nKEY",
                Some("text/plain"),
                "Provider answered with text/plain instead of a model reply: upstream said [redacted]",
            ),
            (
                "not a reply",
                None,
                "Provider answered with text instead of a model reply: not a reply",
            ),
            (
                r#"{"ok":true}"#,
                Some("application/json"),
                r#"Provider answered with JSON that is not a model reply: {"ok":true}"#,
            ),
        ] {
            let said = failed(body, kind);
            assert_eq!(said, error);
            assert!(deviation(&said) && !outage(&said), "{said}");
        }
        let whole = json!({"id":"w","choices":[{"index":0,"message":{"role":"assistant","content":"Hi"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1}});
        let Unstreamed::Reply(raw, frames) = read(&whole.to_string(), Some("application/json"))
        else {
            panic!("a whole reply")
        };
        assert_eq!(raw, whole);
        let frame: Value = serde_json::from_str(
            frames
                .strip_prefix("data: ")
                .and_then(|rest| rest.strip_suffix("\n\ndata: [DONE]\n\n"))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(frame["usage"], whole["usage"]);
        let parsed = openai_frame(&frame);
        assert_eq!(parsed.text.as_deref(), Some("Hi"));
        assert_eq!(parsed.finish.as_deref(), Some("stop"));
        // The Messages API has no such reading: its whole reply is named, not guessed at.
        let other = unstreamed(&Anthropic, whole.to_string().as_bytes(), None, "KEY");
        assert!(
            matches!(other, Unstreamed::Failed(error) if error.starts_with("Provider answered with JSON"))
        );
    }
    #[test]
    fn only_a_failure_that_time_can_fix_is_an_outage() {
        for error in [
            "Provider connection failed (URL and credentials redacted).",
            "Provider asked to retry after 120 seconds; wait before sending another message.",
            "Provider did not return a response.",
            "Provider is overloaded (details retained in raw event).",
            "Provider stream was interrupted.",
            "Provider stream ended before a completed message.",
            "Provider returned HTTP 429.",
            "Provider returned HTTP 503.",
            "Provider returned HTTP 529.",
            "Provider returned HTTP 402.",
            "Provider returned HTTP 403.",
            "Provider reported an error (details retained in raw event).",
            "Provider reported an error: Your balance is used up.",
            "Provider returned HTTP 429. Your balance is used up.",
        ] {
            assert!(outage(error), "{error}");
            assert!(!deviation(error), "{error}");
        }
        for error in [
            "Provider sent malformed JSON.",
            "Provider stopped before a complete assistant/tool message.",
            "Provider returned an empty reply.",
            "Provider response exceeded the size limit.",
            "Too many provider tool calls.",
            "This request requires a nonempty, complete stop response without tool calls.",
        ] {
            assert!(deviation(error), "{error}");
            assert!(!outage(error), "{error}");
        }
        for error in [
            "Provider returned HTTP 400.",
            "Provider returned HTTP 307.",
            "Provider returned HTTP 401.",
            "Provider returned HTTP 404.",
            "Provider returned HTTP 400. The model does not exist.",
            "Provider refused the request: The model does not exist.",
            "Provider rejected the request because it exceeds the model context window.",
            "Native model loop panicked; execution stopped",
            "",
        ] {
            assert!(!outage(error), "{error}");
            assert!(!deviation(error), "{error}");
        }
        assert_eq!(
            retry_after(
                "Provider asked to retry after 120 seconds; wait before sending another message."
            ),
            Some(120)
        );
        assert_eq!(retry_after("Provider returned HTTP 429."), None);
    }

    #[test]
    fn a_provider_error_says_what_the_provider_said_and_never_the_key() {
        for body in [
            r#"{"error":{"message":"Your balance is used up."}}"#,
            r#"{"error":"Your balance is used up."}"#,
            r#"{"message":"Your balance is used up."}"#,
            r#"{"Message":"Your balance is used up."}"#,
            r#"{"detail":"Your balance is used up."}"#,
            r#"{"errors":[{"message":"Your balance is used up."}]}"#,
            "Your balance is used up.",
        ] {
            assert_eq!(
                body_detail(body, "secret").as_deref(),
                Some("Your balance is used up."),
                "{body}"
            );
        }
        assert_eq!(body_detail("<html><body>502</body></html>", "secret"), None);
        assert_eq!(body_detail("", "secret"), None);
        assert_eq!(
            body_detail("Key secret\nis not valid", "secret").as_deref(),
            Some("Key [redacted] is not valid")
        );
        let long = "x".repeat(MAX_SHOWN_DETAIL * 2);
        assert_eq!(
            body_detail(&long, "secret").unwrap().chars().count(),
            MAX_SHOWN_DETAIL
        );
    }

    #[test]
    fn a_mid_stream_error_is_read_by_its_code_and_its_wording() {
        for (raw, starts) in [
            (
                json!({"error":{"message":"Prompt too long"}}),
                CONTEXT_OVERFLOW,
            ),
            (
                json!({"error":{"type":"overloaded_error"}}),
                "Provider is overloaded",
            ),
            (
                json!({"error":{"message":"Too busy","code":"rate_limit_exceeded"}}),
                "Provider is overloaded: Too busy",
            ),
            (
                json!({"error":{"message":"No such model","code":"model_not_found"}}),
                "Provider refused the request: No such model",
            ),
            (
                json!({"error":{"message":"Bad key","status":401}}),
                "Provider refused the request: Bad key",
            ),
            (
                json!({"code":1113,"message":"Your balance is used up."}),
                "Provider reported an error: Your balance is used up.",
            ),
            // C5: Z.ai's codes in a 200 stream, by the HTTP status its documentation gives each.
            (
                json!({"error":{"code":"1214","message":"Parameter tools is invalid."}}),
                "Provider refused the request: Parameter tools is invalid.",
            ),
            (
                json!({"error":{"code":"1211","message":"Unknown Model"}}),
                "Provider refused the request: Unknown Model",
            ),
            (
                json!({"error":{"code":"1113","message":"Insufficient balance or no resource package."}}),
                "Provider reported an error: Insufficient balance",
            ),
            (
                json!({"error":{"code":"1310","message":"Weekly limit exhausted, resets at 2026-11-10."}}),
                "Provider reported an error: Weekly limit",
            ),
            (
                json!({"error":{"code":"1302","message":"Rate limit reached for requests"}}),
                "Provider is overloaded",
            ),
            (
                json!({"error":{"code":"1261","message":"Prompt too long"}}),
                CONTEXT_OVERFLOW,
            ),
            (
                json!({"error":{"code":"1301","message":"Unsafe content detected."}}),
                "Provider refused the request: The provider's content filter (Z.ai 1301)",
            ),
            (json!({"error":{}}), "Provider reported an error"),
        ] {
            let error = frame_error(&raw, "secret");
            assert!(error.starts_with(starts), "{raw} gave {error}");
        }
    }

    #[test]
    fn only_provider_context_overflow_text_is_classified() {
        for text in [
            "context_length_exceeded",
            "This model's maximum context length is 8192 tokens",
            "the context window was exceeded",
            "prompt is too long for this model",
            "input is too long",
        ] {
            assert!(mentions_overflow(text), "{text}");
        }
        for text in [
            "Prompt too long",
            "Prompt exceeds max length",
            "Prompt 超长",
            "model_context_window_exceeded",
        ] {
            assert!(mentions_overflow(text), "{text}");
        }
        assert!(!mentions_overflow("invalid api key"));
        assert!(!mentions_overflow("rate limit exceeded"));
        // A throttle or a bad output limit is not a full context, whatever else it says.
        assert!(!mentions_overflow("too many tokens, please wait"));
        assert!(!mentions_overflow("max_tokens must be less than 8192"));
        assert!(!refusal_is_overflow(429, "too many tokens", false));
        assert!(!refusal_is_overflow(503, "maximum context length", false));
        assert!(refusal_is_overflow(400, "Prompt too long", false));
        assert!(refusal_is_overflow(413, "", false));
        assert!(!refusal_is_overflow(413, "", true));
        assert!(context_overflow(CONTEXT_OVERFLOW));
        assert!(context_overflow(&format!(
            "{CONTEXT_OVERFLOW} maximum context length is 126000 tokens"
        )));
        assert!(!context_overflow("Provider returned HTTP 400."));
    }

    /// One assistant answer, one tool call across several deltas, usage and the completion
    /// boundary read the same on both protocols.
    #[test]
    fn the_frame_seam_reads_both_protocols_into_one_shape() {
        let openai = openai_frame(
            &json!({"choices":[{"index":0,"delta":{"content":"Hi"},"finish_reason":null}]}),
        );
        assert_eq!(openai.text.as_deref(), Some("Hi"));
        assert!(openai.finish.is_none());
        let anthropic = anthropic_frame(
            &json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}),
        );
        assert_eq!(anthropic.text.as_deref(), Some("Hi"));

        let openai = openai_frame(
            &json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call-1","function":{"name":"read_file","arguments":"{\"path\":"}}]},"finish_reason":"tool_calls"}]}),
        );
        let anthropic = anthropic_frame(
            &json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"call-1","name":"read_file","input":{}}}),
        );
        assert_eq!(openai.tool_use.len(), 1);
        assert_eq!(anthropic.tool_use.len(), 1);
        assert_eq!(openai.tool_use[0].id.as_deref(), Some("call-1"));
        assert_eq!(anthropic.tool_use[0].index, Some(1));
        assert_eq!(openai.finish.as_deref(), Some("tool_calls"));
        let delta = anthropic_frame(
            &json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
        );
        assert_eq!(delta.tool_use[0].arguments.as_deref(), Some("{\"path\":"));

        // A tool-free request refuses any `tool_calls` that is not null or an empty array, and a
        // malformed value counts: reading it as "no calls" was a regression.
        let malformed = openai_frame(
            &json!({"choices":[{"index":0,"delta":{"tool_calls":{"malformed":"must reject"}},"finish_reason":"stop"}]}),
        );
        assert!(malformed.tool_calls_present);
        assert!(malformed.tool_calls_set);
        assert!(malformed.tool_use.is_empty());
        let empty = openai_frame(&json!({"choices":[{"index":0,"delta":{"tool_calls":[]}}]}));
        assert!(empty.tool_calls_present);
        assert!(!empty.tool_calls_set);
        let null = openai_frame(&json!({"choices":[{"index":0,"delta":{"tool_calls":null}}]}));
        assert!(null.tool_calls_present);
        assert!(!null.tool_calls_set);
        // A tool call with no index is placed by its ID or its order when the reply is put together.
        assert_eq!(openai_frame(&json!({"choices":[{"index":0,"delta":{"tool_calls":[{"id":"c","function":{"name":"n","arguments":"{}"}}]}}]})).tool_use[0].index, None);
        // The names gateways and models use for the same ends, and the ones this app cannot read.
        for (reason, meaning) in [
            ("end_turn", "stop"),
            ("completed", "stop"),
            ("tool_use", "tool_calls"),
            ("max_tokens", "length"),
            ("sensitive", FILTERED),
            ("content_filter", FILTERED),
            ("refusal", FILTERED),
            ("model_context_window_exceeded", OVERFLOWED),
            ("network_error", NETWORK_ERROR),
        ] {
            assert_eq!(
                openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]}))
                    .finish
                    .as_deref(),
                Some(meaning),
                "{reason}"
            );
        }
        // C2: a refusal is believed for a while, then the feature is tried again.
        let endpoint = "https://refusal-memory.test/v1";
        let now = std::time::Instant::now();
        crate::native::lock(&REFUSES_CACHE_KEY).insert(endpoint.into(), now);
        assert!(refuses(&REFUSES_CACHE_KEY, endpoint));
        if let Some(long_ago) = now.checked_sub(REFUSAL_MEMORY) {
            crate::native::lock(&REFUSES_CACHE_KEY).insert(endpoint.into(), long_ago);
            assert!(!refuses(&REFUSES_CACHE_KEY, endpoint));
        }
        // C4: in any case, and a reason it does not know is no reason to throw the reply away.
        for (reason, meaning) in [
            ("STOP", "stop"),
            ("Tool_Calls", "tool_calls"),
            ("LENGTH", "length"),
        ] {
            assert_eq!(
                openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]}))
                    .finish
                    .as_deref(),
                Some(meaning),
                "{reason}"
            );
        }
        let unknown =
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":"banana"}]}));
        assert!(unknown.finish_unknown && !unknown.finish_rejected);
        assert!(
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":0}]}))
                .finish_rejected
        );
        // An empty reason is no reason, and an `error` field with nothing in it is no error.
        assert!(
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":""}]}))
                .finish
                .is_none()
        );
        for empty in [json!(null), json!(""), json!({}), json!(false)] {
            assert!(!openai_frame(&json!({"error":empty,"choices":[]})).error);
        }
        assert!(openai_frame(&json!({"code":1113,"message":"Your balance is used up."})).error);
        // Thinking arrives under whichever name the gateway uses.
        for key in ["reasoning_content", "reasoning", "reasoning_text"] {
            let raw = json!({"choices":[{"index":0,"delta":{key:"Thinking."}}]});
            assert_eq!(openai_frame(&raw).reasoning.as_deref(), Some("Thinking."));
        }
        assert!(
            openai_frame(&json!({"choices":[{"index":0,"delta":{},"finish_reason":null}]}))
                .finish
                .is_none()
        );

        let usage = anthropic_frame(
            &json!({"type":"message_start","message":{"usage":{"input_tokens":7,"output_tokens":1,"cache_read_input_tokens":3}}}),
        );
        let usage = usage.usage.unwrap();
        assert_eq!(usage["prompt_tokens"], 10);
        assert_eq!(usage["completion_tokens"], 1);
        assert_eq!(usage["cache_read_input_tokens"], 3);
        let final_usage = anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{"output_tokens":9}})).usage.unwrap();
        assert_eq!(final_usage["completion_tokens"], 9);

        assert_eq!(
            anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}))
                .finish
                .as_deref(),
            Some("stop")
        );
        assert_eq!(
            anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}))
                .finish
                .as_deref(),
            Some("length")
        );
        assert_eq!(
            anthropic_frame(
                &json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Hm."}})
            )
            .reasoning
            .as_deref(),
            Some("Hm.")
        );
        assert_eq!(
            anthropic_frame(&json!({"type":"message_delta","delta":{"stop_reason":"refusal"}}))
                .finish
                .as_deref(),
            Some("refusal")
        );
        assert!(
            anthropic_frame(&json!({"type":"error","error":{"type":"overloaded_error"}})).error
        );
    }

    #[test]
    fn the_anthropic_request_translates_the_shared_context() {
        let messages = vec![
            json!({"role":"system","content":"Be exact."}),
            json!({"role":"user","content":"read it"}),
            json!({"role":"assistant","content":"sure","tool_calls":[{"id":"c1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a\"}"}}]}),
            json!({"role":"tool","tool_call_id":"c1","content":"file body"}),
            json!({"role":"tool","tool_call_id":"c2","content":"second body"}),
        ];
        let tools = vec![
            json!({"type":"function","function":{"name":"read_file","description":"Read","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}}),
        ];
        let request = body(
            &Anthropic,
            &profile("anthropic_messages"),
            &messages,
            &tools,
            None,
            false,
        );
        assert_eq!(request["system"], "Be exact.");
        assert_eq!(request["max_tokens"], ANTHROPIC_DEFAULT_MAX_TOKENS);
        assert_eq!(request["stream"], true);
        assert!(request.get("stream_options").is_none());
        assert_eq!(request["messages"][0]["role"], "user");
        assert_eq!(request["messages"][0]["content"][0]["text"], "read it");
        assert_eq!(request["messages"][1]["content"][1]["type"], "tool_use");
        assert_eq!(
            request["messages"][1]["content"][1]["input"],
            json!({"path":"a"})
        );
        // Two consecutive tool results become one user message: the API wants alternating roles.
        assert_eq!(request["messages"][2]["role"], "user");
        assert_eq!(
            request["messages"][2]["content"].as_array().unwrap().len(),
            2
        );
        assert_eq!(request["messages"][2]["content"][0]["tool_use_id"], "c1");
        assert_eq!(
            request["tools"][0]["input_schema"]["properties"]["path"]["type"],
            "string"
        );
        assert!(request["tools"][0].get("function").is_none());

        let openai = body(
            &OpenAi,
            &profile("openai_chat_completions"),
            &messages,
            &tools,
            Some(300),
            false,
        );
        assert_eq!(openai["max_tokens"], 300);
        assert_eq!(openai["stream_options"]["include_usage"], true);
        assert_eq!(openai["tools"][0]["function"]["name"], "read_file");
        assert!(openai.get("system").is_none());
    }

    #[test]
    fn the_anthropic_request_carries_the_users_extra_body_but_never_the_apps_own_fields() {
        let messages = vec![
            json!({"role":"system","content":"Be exact."}),
            json!({"role":"user","content":"hello"}),
        ];
        let mut anthropic = profile("anthropic_messages");
        anthropic.public["extraBody"] = json!({
            "output_config":{"effort":"low"},
            "model":"other",
            "system":"other",
            "max_tokens":1,
            "messages":[],
            "stream":false
        });
        let request = body(&Anthropic, &anthropic, &messages, &[], None, false);
        assert_eq!(request["output_config"]["effort"], "low");
        assert_eq!(
            request["model"],
            profile("anthropic_messages").public["model"]
        );
        assert_eq!(request["system"], "Be exact.");
        assert_eq!(request["max_tokens"], ANTHROPIC_DEFAULT_MAX_TOKENS);
        assert_eq!(request["stream"], true);
        assert_eq!(request["messages"][0]["role"], "user");
        // Without the option the request is what it was.
        let plain = body(
            &Anthropic,
            &profile("anthropic_messages"),
            &messages,
            &[],
            None,
            false,
        );
        assert!(plain.get("output_config").is_none());
    }

    #[test]
    fn a_chat_reply_on_the_messages_api_may_use_the_models_own_limit_up_to_a_ceiling() {
        let anthropic = profile("anthropic_messages");
        assert_eq!(chat_max_tokens(&anthropic, Some(128_000)), Some(32_000));
        assert_eq!(chat_max_tokens(&anthropic, Some(4_096)), Some(4_096));
        assert_eq!(chat_max_tokens(&anthropic, None), None);
        assert_eq!(chat_max_tokens(&anthropic, Some(0)), None);
        assert_eq!(chat_max_tokens(&anthropic, Some(-1)), None);
        assert_eq!(
            chat_max_tokens(&profile("openai_chat_completions"), Some(128_000)),
            None
        );
        let messages = vec![json!({"role":"user","content":"hello"})];
        let request = body(
            &Anthropic,
            &anthropic,
            &messages,
            &[],
            chat_max_tokens(&anthropic, Some(128_000)),
            false,
        );
        assert_eq!(request["max_tokens"], 32_000);
        let unknown = body(
            &Anthropic,
            &anthropic,
            &messages,
            &[],
            chat_max_tokens(&anthropic, None),
            false,
        );
        assert_eq!(unknown["max_tokens"], ANTHROPIC_DEFAULT_MAX_TOKENS);
    }

    /// The bytes each wire sends. A change of structure in this file must leave them as they are.
    #[test]
    fn the_bytes_of_a_request_stay_as_they_were() {
        let messages = vec![
            json!({"role":"system","content":"policy"}),
            json!({"role":"user","content":"hello"}),
            json!({"role":"assistant","content":"","tool_calls":[{"id":"c","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a\"}"}}]}),
            json!({"role":"tool","tool_call_id":"c","content":"body"}),
            json!({"role":"system","content":"mode"}),
        ];
        let tools = vec![
            json!({"type":"function","function":{"name":"read_file","description":"Read","parameters":{"type":"object"}}}),
        ];
        let mut openai = profile("openai_chat_completions");
        openai.public["reasoningEffort"] = json!("low");
        openai.public["extraBody"] = json!({"tool_stream":true});
        assert_eq!(
            body(&OpenAi, &openai, &messages, &tools, Some(9), false).to_string(),
            r#"{"messages":[{"role":"system","content":"policy"},{"role":"user","content":"hello"},{"role":"assistant","content":"","tool_calls":[{"id":"c","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a\"}"}}]},{"role":"tool","tool_call_id":"c","content":"body"},{"role":"system","content":"mode"}],"tools":[{"type":"function","function":{"name":"read_file","description":"Read","parameters":{"type":"object"}}}],"model":"model-x","stream":true,"stream_options":{"include_usage":true},"max_tokens":9,"reasoning_effort":"low","tool_stream":true}"#
        );
        assert_eq!(
            body(
                &OpenAi,
                &profile("openai_chat_completions"),
                &messages[..2],
                &[],
                None,
                false
            )
            .to_string(),
            r#"{"messages":[{"role":"system","content":"policy"},{"role":"user","content":"hello"}],"model":"model-x","stream":true,"stream_options":{"include_usage":true}}"#
        );
        assert_eq!(
            body(
                &Anthropic,
                &profile("anthropic_messages"),
                &messages,
                &tools,
                None,
                true
            )
            .to_string(),
            r#"{"messages":[{"role":"user","content":[{"type":"text","text":"hello"}]},{"role":"assistant","content":[{"type":"tool_use","id":"c","name":"read_file","input":{"path":"a"}}]},{"role":"user","content":[{"type":"tool_result","tool_use_id":"c","content":"body","cache_control":{"type":"ephemeral"}},{"type":"text","text":"Notice from the AI Bridge harness, not written by the user:\nmode"}]}],"stream":true,"model":"model-x","system":[{"type":"text","text":"policy","cache_control":{"type":"ephemeral"}}],"tools":[{"name":"read_file","description":"Read","input_schema":{"type":"object"},"cache_control":{"type":"ephemeral"}}],"max_tokens":8192}"#
        );
    }

    #[test]
    fn a_marked_openai_request_carries_the_markers_where_the_gateway_reads_them() {
        let messages = vec![
            json!({"role":"system","content":"policy"}),
            json!({"role":"system","content":"rules"}),
            json!({"role":"system","content":"environment"}),
            json!({"role":"user","content":"hello"}),
            json!({"role":"assistant","content":"","tool_calls":[{"id":"c","type":"function","function":{"name":"n","arguments":"{}"}}]}),
            json!({"role":"tool","tool_call_id":"c","content":"result"}),
            json!({"role":"system","content":"mode"}),
        ];
        let tools = [
            json!({"function":{"name":"a"}}),
            json!({"function":{"name":"b"}}),
        ];
        let openai = profile("openai_chat_completions");
        let plain = body(&OpenAi, &openai, &messages, &tools, None, false);
        assert!(!plain.to_string().contains("cache_control"));
        let marked = body(&OpenAi, &openai, &messages, &tools, None, true);
        assert_eq!(marked.to_string().matches("cache_control").count(), 4);
        assert!(marked["tools"][0].get("cache_control").is_none());
        assert_eq!(marked["tools"][1]["cache_control"]["type"], "ephemeral");
        assert_eq!(marked["messages"][0]["content"][0]["text"], "policy");
        assert_eq!(
            marked["messages"][0]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        assert_eq!(marked["messages"][1]["content"], "rules");
        assert_eq!(marked["messages"][2]["content"][0]["text"], "environment");
        assert_eq!(
            marked["messages"][5]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        // The notice behind the conversation moves on with each request and stays plain.
        assert_eq!(marked["messages"][6]["content"], "mode");
    }

    #[test]
    fn a_chat_key_is_stable_for_a_chat_and_its_switch_turns_it_off() {
        let mut openai = profile("openai_chat_completions");
        assert_eq!(cache_key(&openai, "a"), None);
        openai.public["promptCacheKey"] = json!(true);
        let key = cache_key(&openai, "chat-a").unwrap();
        assert_eq!(cache_key(&openai, "chat-a").as_ref(), Some(&key));
        assert_ne!(cache_key(&openai, "chat-b").as_ref(), Some(&key));
        // OpenAI's own limit, and the chat's ID stays here.
        assert!(key.len() <= 64 && !key.contains("chat-a"));
        openai.public["promptCacheKey"] = json!(false);
        assert_eq!(cache_key(&openai, "chat-a"), None);
        // The Messages API has no such field and refuses one it does not know.
        assert!(Anthropic.cache_key_field().is_none());
    }

    #[test]
    fn an_image_projection_becomes_an_anthropic_image_block() {
        let messages = vec![json!({"role":"user","content":[
            {"type":"text","text":"look"},
            {"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}
        ]})];
        let request = body(
            &Anthropic,
            &profile("anthropic_messages"),
            &messages,
            &[],
            Some(100),
            false,
        );
        let content = request["messages"][0]["content"].as_array().unwrap();
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["source"]["media_type"], "image/png");
        assert_eq!(content[1]["source"]["data"], "AAAA");
    }
}
