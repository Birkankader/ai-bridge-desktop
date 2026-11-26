//! Bug reports by mail: what the form in the window sends (`SEND_BUG_REPORT`) becomes one message
//! to the addresses of the settings, through the company's mail server, with the app's version, the
//! system and the ends of the logs attached when the user leaves that on.
//!
//! The recipients and the server are global settings (`bugReportTo`, `bugReportSmtpHost`,
//! `bugReportSmtpPort`), read from `~/.ai-bridge/settings.js` only: a project that came with a
//! cloned repository cannot send a user's logs somewhere else. There is no default recipient, so
//! nothing is sent until the user has named one. The server needs no password (see [`smtp`]).
//!
//! Nothing of the report is written to disk or to the log; the log says only that a report was
//! sent, or why not.

pub mod mime;
pub mod smtp;

use serde_json::{Map, Value};
use std::path::Path;

/// The settings keys.
pub const TO_SETTING: &str = "bugReportTo";
pub const HOST_SETTING: &str = "bugReportSmtpHost";
pub const PORT_SETTING: &str = "bugReportSmtpPort";

/// The company's mail server (the MX of example.com), on the port mail servers take mail on.
pub const DEFAULT_HOST: &str = "mail.example.com";
pub const DEFAULT_PORT: u16 = 25;

/// The most recipients the setting may name.
pub const MAX_RECIPIENTS: usize = 5;
/// The longest the recipient setting may be.
pub const MAX_RECIPIENTS_TEXT: usize = 512;

const MAX_TITLE_CHARS: usize = 200;
const MAX_TEXT_CHARS: usize = 20_000;
const MAX_ATTACHMENTS: usize = 5;
/// The most bytes of files the user may attach, together.
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
/// How much of the end of each log goes with the report.
const LOG_TAIL_BYTES: u64 = 256 * 1024;
/// The logs that go with a report, newest lines last (`logging.md`).
const LOGS: [&str; 2] = ["desktop.log", "webview.log"];

/// Whether `text` is one mail address: `local@domain`, with no space, angle bracket, comma or
/// control character, a domain with a dot in it, and at most 254 characters.
pub fn is_address(text: &str) -> bool {
    if text.is_empty() || text.len() > 254 {
        return false;
    }
    let Some((local, domain)) = text.rsplit_once('@') else {
        return false;
    };
    let plain = |part: &str| {
        !part.is_empty()
            && part.chars().all(|c| {
                !c.is_control()
                    && !c.is_whitespace()
                    && !matches!(
                        c,
                        '<' | '>' | '(' | ')' | ',' | ';' | ':' | '"' | '[' | ']' | '\\' | '@'
                    )
            })
    };
    plain(local)
        && plain(domain)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

/// The addresses of the recipient setting: separated by commas, semicolons or spaces. `Err` names
/// what is wrong; an empty text is no recipients.
pub fn parse_recipients(text: &str) -> Result<Vec<String>, String> {
    if text.len() > MAX_RECIPIENTS_TEXT {
        return Err(format!("at most {MAX_RECIPIENTS_TEXT} characters"));
    }
    let mut recipients: Vec<String> = Vec::new();
    for part in text.split([',', ';', ' ', '\t', '\r', '\n']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if !is_address(part) {
            return Err(format!("{part} is not a mail address"));
        }
        if !recipients
            .iter()
            .any(|known| known.eq_ignore_ascii_case(part))
        {
            recipients.push(part.to_owned());
        }
    }
    if recipients.len() > MAX_RECIPIENTS {
        return Err(format!("at most {MAX_RECIPIENTS} addresses"));
    }
    Ok(recipients)
}

/// Whether `text` can be the server's host name or address.
pub fn is_host(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 253
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// Where reports go, from the global settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub to: Vec<String>,
    pub server: smtp::Server,
}

/// The configuration the global settings give, or why there is none to send with.
pub fn config(settings: &Map<String, Value>) -> Result<Config, Failure> {
    let to_text = settings
        .get(TO_SETTING)
        .and_then(Value::as_str)
        .unwrap_or("");
    let to = parse_recipients(to_text).map_err(Failure::invalid_setting)?;
    if to.is_empty() {
        return Err(Failure::new(Reason::NotConfigured, ""));
    }
    let host = settings
        .get(HOST_SETTING)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .unwrap_or(DEFAULT_HOST);
    if !is_host(host) {
        return Err(Failure::invalid_setting(format!(
            "{host} is not a host name"
        )));
    }
    let port = match settings.get(PORT_SETTING) {
        None | Some(Value::Null) => DEFAULT_PORT,
        Some(value) => value
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 0)
            .ok_or_else(|| Failure::invalid_setting("the port must be 1 to 65535".to_owned()))?,
    };
    Ok(Config {
        to,
        server: smtp::Server {
            host: host.trim_matches(['[', ']']).to_owned(),
            port,
        },
    })
}

/// Why a report was not sent, as the window shows it: a reason it has words for, and the detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: Reason,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// No recipient is set.
    NotConfigured,
    /// A setting is there but not valid.
    InvalidSetting,
    /// Something the form sent is missing or too large.
    Invalid,
    Unreachable,
    Tls,
    Rejected,
    TooLarge,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "notConfigured",
            Self::InvalidSetting => "invalidSetting",
            Self::Invalid => "invalid",
            Self::Unreachable => "unreachable",
            Self::Tls => "tls",
            Self::Rejected => "rejected",
            Self::TooLarge => "tooLarge",
        }
    }
}

impl Failure {
    fn new(reason: Reason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }

    fn invalid_setting(detail: String) -> Self {
        Self::new(Reason::InvalidSetting, detail)
    }

    fn invalid(detail: impl Into<String>) -> Self {
        Self::new(Reason::Invalid, detail)
    }
}

impl From<smtp::SendError> for Failure {
    fn from(error: smtp::SendError) -> Self {
        let reason = match &error {
            smtp::SendError::Unreachable(_) | smtp::SendError::Protocol(_) => Reason::Unreachable,
            smtp::SendError::Tls(_) => Reason::Tls,
            smtp::SendError::Rejected { .. } => Reason::Rejected,
            smtp::SendError::TooLarge { .. } => Reason::TooLarge,
        };
        Self::new(reason, error.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Low,
    Medium,
    High,
}

/// The language of the mail's own words (the labels), the window's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Turkish,
    English,
}

/// What the form sends.
#[derive(Debug, Clone)]
pub struct Report {
    pub title: String,
    pub description: String,
    pub steps: String,
    pub severity: Severity,
    pub reporter: String,
    pub include_logs: bool,
    pub language: Language,
    /// Where the window was: its page, the chat and its folder, each when it had one.
    pub route: Option<String>,
    pub session_id: Option<String>,
    pub working_dir: Option<String>,
    pub attachments: Vec<mime::Attachment>,
}

fn text_field(payload: &Map<String, Value>, key: &str) -> String {
    payload
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn optional_field(payload: &Map<String, Value>, key: &str) -> Option<String> {
    let text = text_field(payload, key);
    (!text.is_empty()).then(|| text.chars().take(1000).collect())
}

/// The report the payload of `SEND_BUG_REPORT` describes, or what is wrong with it.
pub fn parse_report(payload: &Map<String, Value>) -> Result<Report, Failure> {
    use base64::Engine as _;
    let title = text_field(payload, "title");
    let description = text_field(payload, "description");
    let steps = text_field(payload, "steps");
    let reporter = text_field(payload, "reporter");
    if title.is_empty() {
        return Err(Failure::invalid("title is empty"));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(Failure::invalid(format!(
            "title is longer than {MAX_TITLE_CHARS} characters"
        )));
    }
    if description.is_empty() {
        return Err(Failure::invalid("description is empty"));
    }
    if description.chars().count() > MAX_TEXT_CHARS || steps.chars().count() > MAX_TEXT_CHARS {
        return Err(Failure::invalid(format!(
            "a text is longer than {MAX_TEXT_CHARS} characters"
        )));
    }
    if !is_address(&reporter) {
        return Err(Failure::invalid("reporter is not a mail address"));
    }
    let severity = match payload.get("severity").and_then(Value::as_str) {
        Some("low") => Severity::Low,
        Some("high") => Severity::High,
        _ => Severity::Medium,
    };
    let language = match payload.get("language").and_then(Value::as_str) {
        Some("en") => Language::English,
        _ => Language::Turkish,
    };
    let context = payload.get("context").and_then(Value::as_object);
    let context_field = |key: &str| context.and_then(|context| optional_field(context, key));

    let mut attachments = Vec::new();
    let mut total = 0usize;
    let files = payload
        .get("attachments")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if files.len() > MAX_ATTACHMENTS {
        return Err(Failure::invalid(format!("at most {MAX_ATTACHMENTS} files")));
    }
    for file in files {
        let name = file
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let data = file.get("data").and_then(Value::as_str).unwrap_or("");
        let content_type = file
            .get("type")
            .and_then(Value::as_str)
            .filter(|kind| !kind.is_empty())
            .unwrap_or("application/octet-stream");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| Failure::invalid(format!("{name} is not base64")))?;
        total += bytes.len();
        if total > MAX_ATTACHMENT_BYTES {
            return Err(Failure::new(
                Reason::TooLarge,
                format!(
                    "the files are larger than {} MiB together",
                    MAX_ATTACHMENT_BYTES / 1024 / 1024
                ),
            ));
        }
        attachments.push(mime::Attachment {
            name: if name.is_empty() {
                "attachment".to_owned()
            } else {
                name.chars().take(200).collect()
            },
            content_type: content_type.to_owned(),
            bytes,
        });
    }

    Ok(Report {
        title,
        description,
        steps,
        severity,
        reporter,
        include_logs: payload
            .get("includeLogs")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        language,
        route: context_field("route"),
        session_id: context_field("sessionId"),
        working_dir: context_field("workingDir"),
        attachments,
    })
}

/// What the app knows about itself and the computer, for the report.
#[derive(Debug, Clone, Default)]
pub struct Environment {
    pub version: String,
    pub os: String,
    pub client: Option<String>,
    /// When the report was sent, ISO 8601.
    pub sent_at: String,
}

struct Labels {
    subject: &'static str,
    severity: &'static str,
    low: &'static str,
    medium: &'static str,
    high: &'static str,
    reporter: &'static str,
    description: &'static str,
    steps: &'static str,
    environment: &'static str,
    version: &'static str,
    os: &'static str,
    client: &'static str,
    page: &'static str,
    chat: &'static str,
    folder: &'static str,
    sent: &'static str,
    attachments: &'static str,
    log_tail: &'static str,
    no_logs: &'static str,
}

const TURKISH: Labels = Labels {
    subject: "Hata bildirimi",
    severity: "Önem",
    low: "Düşük",
    medium: "Orta",
    high: "Yüksek",
    reporter: "Bildiren",
    description: "Ne oldu?",
    steps: "Nasıl tekrarlanır?",
    environment: "Ortam",
    version: "Sürüm",
    os: "İşletim sistemi",
    client: "Web görünümü",
    page: "Sayfa",
    chat: "Sohbet",
    folder: "Klasör",
    sent: "Gönderilme",
    attachments: "Ekler",
    log_tail: "son {} KiB",
    no_logs: "Loglar eklenmedi.",
};

const ENGLISH: Labels = Labels {
    subject: "Bug report",
    severity: "Severity",
    low: "Low",
    medium: "Medium",
    high: "High",
    reporter: "Reported by",
    description: "What happened?",
    steps: "Steps to reproduce",
    environment: "Environment",
    version: "Version",
    os: "Operating system",
    client: "Web view",
    page: "Page",
    chat: "Chat",
    folder: "Folder",
    sent: "Sent",
    attachments: "Attachments",
    log_tail: "last {} KiB",
    no_logs: "Logs were not attached.",
};

fn labels(language: Language) -> &'static Labels {
    match language {
        Language::Turkish => &TURKISH,
        Language::English => &ENGLISH,
    }
}

/// The subject: the app, the severity and the title.
pub fn subject(report: &Report) -> String {
    let words = labels(report.language);
    let severity = match report.severity {
        Severity::Low => words.low,
        Severity::Medium => words.medium,
        Severity::High => words.high,
    };
    format!(
        "[AI Bridge] {} ({severity}): {}",
        words.subject, report.title
    )
}

/// The text of the mail.
pub fn body(
    report: &Report,
    environment: &Environment,
    attachments: &[mime::Attachment],
) -> String {
    let words = labels(report.language);
    let severity = match report.severity {
        Severity::Low => words.low,
        Severity::Medium => words.medium,
        Severity::High => words.high,
    };
    let mut out = String::new();
    out.push_str(&report.title);
    out.push_str("\n\n");
    out.push_str(&format!("{}: {severity}\n", words.severity));
    out.push_str(&format!("{}: {}\n\n", words.reporter, report.reporter));
    out.push_str(&format!("{}\n{}\n", words.description, report.description));
    if !report.steps.is_empty() {
        out.push_str(&format!("\n{}\n{}\n", words.steps, report.steps));
    }
    out.push_str(&format!("\n— {} —\n", words.environment));
    out.push_str(&format!("{}: {}\n", words.version, environment.version));
    out.push_str(&format!("{}: {}\n", words.os, environment.os));
    if let Some(client) = &environment.client {
        out.push_str(&format!("{}: {client}\n", words.client));
    }
    for (label, value) in [
        (words.page, &report.route),
        (words.chat, &report.session_id),
        (words.folder, &report.working_dir),
    ] {
        if let Some(value) = value {
            out.push_str(&format!("{label}: {value}\n"));
        }
    }
    out.push_str(&format!("{}: {}\n", words.sent, environment.sent_at));
    if !attachments.is_empty() {
        let names = attachments
            .iter()
            .map(|attachment| {
                if LOGS.contains(&attachment.name.as_str()) {
                    format!(
                        "{} ({})",
                        attachment.name,
                        words
                            .log_tail
                            .replace("{}", &(LOG_TAIL_BYTES / 1024).to_string())
                    )
                } else {
                    attachment.name.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("{}: {names}\n", words.attachments));
    }
    if !report.include_logs {
        out.push_str(words.no_logs);
        out.push('\n');
    }
    out
}

/// The last [`LOG_TAIL_BYTES`] of a log, from the start of a line; `None` for a log that is not
/// there or is empty.
async fn log_tail(path: &Path) -> Option<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let mut file = tokio::fs::File::open(path).await.ok()?;
    let length = file.metadata().await.ok()?.len();
    if length == 0 {
        return None;
    }
    let start = length.saturating_sub(LOG_TAIL_BYTES);
    file.seek(std::io::SeekFrom::Start(start)).await.ok()?;
    let mut bytes = Vec::with_capacity((length - start) as usize);
    file.take(LOG_TAIL_BYTES)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    if start > 0 {
        // The first line was cut: it starts after its end.
        let cut = bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        bytes.drain(..cut);
    }
    (!bytes.is_empty()).then_some(bytes)
}

/// The ends of the logs that are there, as attachments.
pub async fn log_attachments(logs_dir: &Path) -> Vec<mime::Attachment> {
    let mut attachments = Vec::new();
    for name in LOGS {
        if let Some(bytes) = log_tail(&logs_dir.join(name)).await {
            attachments.push(mime::Attachment {
                name: name.to_owned(),
                content_type: "text/plain; charset=UTF-8".to_owned(),
                bytes,
            });
        }
    }
    attachments
}

/// `Thu, 26 Nov 2026 10:00:00 +0000` for milliseconds since the epoch (RFC 5322, in UTC).
pub fn mail_date(ms: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let iso = crate::time::iso_from_millis(ms);
    // `YYYY-MM-DDTHH:MM:SS.mmmZ`
    let year = &iso[0..4];
    let month = iso[5..7].parse::<usize>().unwrap_or(1);
    let day = iso[8..10].trim_start_matches('0');
    let weekday = DAYS[ms.div_euclid(86_400_000).rem_euclid(7) as usize];
    format!(
        "{weekday}, {day} {} {year} {} +0000",
        MONTHS[month.saturating_sub(1).min(11)],
        &iso[11..19]
    )
}

/// Send `report` with `config`: the text, the user's files and, when asked, the ends of the logs.
pub async fn send(
    config: &Config,
    report: &Report,
    environment: &Environment,
    logs_dir: &Path,
) -> Result<(), Failure> {
    let mut attachments = report.attachments.clone();
    if report.include_logs {
        attachments.extend(log_attachments(logs_dir).await);
    }
    let text = body(report, environment, &attachments);
    let subject = subject(report);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let date = mail_date(crate::time::now_millis());
    let mailer = format!("AI Bridge {}", environment.version);
    let data = mime::build(&mime::Message {
        from: &report.reporter,
        to: &config.to,
        subject: &subject,
        text: &text,
        attachments: &attachments,
        date: &date,
        id: &id,
        mailer: &mailer,
    });
    smtp::send(
        &config.server,
        &smtp::Mail {
            from: report.reporter.clone(),
            to: config.to.clone(),
            data,
        },
    )
    .await
    .map_err(Failure::from)
}

#[cfg(test)]
mod tests;
