//! Bug reports: what the form in the window sends (`SEND_BUG_REPORT`) becomes one mail to
//! [`recipient`], sent from the user's own Outlook account, with the app's version, the system and
//! the ends of the logs attached when the user leaves that on.
//!
//! Without an organization there is no address. There the same form becomes a public issue on
//! GitHub that waits in the user's browser, filled in, for them to create ([`issue`]).
//!
//! The mail goes out the way the team's `pr-watch` scripts send theirs: through Outlook's COM
//! object (`Outlook.Application`), so it leaves from the account the user is signed in to, with no
//! address, server or password to set ([`outlook`]). Nothing here is a setting.
//!
//! The report is written to disk only for Outlook to read its attachments, in a folder of the
//! system's temp directory that is removed when the send ends; the log says only that a report was
//! sent, or why not.

pub mod issue;
pub mod outlook;

use async_trait::async_trait;
use serde_json::{Map, Value};
use std::path::Path;

/// Where every report goes: the organization's address ([`crate::organization::bug_report_to`]), the
/// build's or the one the office server gave. Empty without one, and then reports become issues on
/// GitHub ([`Target::of`]).
pub fn recipient() -> String {
    crate::organization::bug_report_to()
}
#[cfg(test)]
pub const RECIPIENT: &str = crate::organization::BUG_REPORT_TO;

/// Where the reports of a build go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// By mail to the build's address.
    Mail,
    /// To an issue on GitHub the user creates in their browser.
    Issue,
}

impl Target {
    /// By mail when the build has an address.
    pub fn of(address: &str) -> Self {
        if address.trim().is_empty() {
            Self::Issue
        } else {
            Self::Mail
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Issue => "issue",
        }
    }
}

const MAX_TITLE_CHARS: usize = 200;
const MAX_TEXT_CHARS: usize = 20_000;
const MAX_ATTACHMENTS: usize = 5;
/// The most bytes of files the user may attach, together.
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
/// How much of the end of each log goes with the report.
const LOG_TAIL_BYTES: u64 = 256 * 1024;
/// The logs that go with a report, newest lines last (`logging.md`).
const LOGS: [&str; 2] = ["desktop.log", "webview.log"];

/// Why a report was not sent, as the window shows it: a reason it has words for, and the detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: Reason,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Something the form sent is missing or not valid.
    Invalid,
    /// The files are larger than the form allows.
    TooLarge,
    /// This system has no Outlook to send with (not Windows).
    Unsupported,
    /// Outlook (the classic desktop app) is not installed, or offers no COM object.
    NoOutlook,
    /// Outlook was there but did not send: its own words are the detail.
    Outlook,
    /// The browser that shows the issue could not be started.
    NoBrowser,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::TooLarge => "tooLarge",
            Self::Unsupported => "unsupported",
            Self::NoOutlook => "noOutlook",
            Self::Outlook => "outlook",
            Self::NoBrowser => "noBrowser",
        }
    }
}

impl Failure {
    pub fn new(reason: Reason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }

    fn invalid(detail: impl Into<String>) -> Self {
        Self::new(Reason::Invalid, detail)
    }
}

/// A file that goes with the mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// One mail, as it is handed to a [`Mailer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<Attachment>,
}

/// What a send left: whether the mail still waits in Outlook's Outbox (an Outlook that was not
/// running and could not send it in time sends it when it next runs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sent {
    pub queued: bool,
}

/// What sends a report. The real one is [`outlook::OutlookMailer`]; the test rig puts a recording
/// one in its place, so no test ever sends a real mail.
#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, mail: Mail) -> Result<Sent, Failure>;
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
    pub include_logs: bool,
    pub language: Language,
    /// Where the window was: its page, the chat and its folder, each when it had one.
    pub route: Option<String>,
    pub session_id: Option<String>,
    pub working_dir: Option<String>,
    pub attachments: Vec<Attachment>,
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
        attachments.push(Attachment {
            name: if name.is_empty() {
                "attachment".to_owned()
            } else {
                name.chars().take(200).collect()
            },
            bytes,
        });
    }

    Ok(Report {
        title,
        description,
        steps,
        severity,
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

fn severity_word(report: &Report) -> &'static str {
    let words = labels(report.language);
    match report.severity {
        Severity::Low => words.low,
        Severity::Medium => words.medium,
        Severity::High => words.high,
    }
}

/// The subject: the app, the severity and the title.
pub fn subject(report: &Report) -> String {
    format!(
        "[AI Bridge] {} ({}): {}",
        labels(report.language).subject,
        severity_word(report),
        report.title
    )
}

/// The text of the mail. Who reported it is the Outlook account it is sent from.
pub fn body(report: &Report, environment: &Environment, attachments: &[Attachment]) -> String {
    let words = labels(report.language);
    let mut out = String::new();
    out.push_str(&report.title);
    out.push_str("\n\n");
    out.push_str(&format!(
        "{}: {}\n\n",
        words.severity,
        severity_word(report)
    ));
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
pub async fn log_attachments(logs_dir: &Path) -> Vec<Attachment> {
    let mut attachments = Vec::new();
    for name in LOGS {
        if let Some(bytes) = log_tail(&logs_dir.join(name)).await {
            attachments.push(Attachment {
                name: name.to_owned(),
                bytes,
            });
        }
    }
    attachments
}

/// The mail `report` becomes: to [`recipient`], with the user's files and, when asked, the ends
/// of the logs.
pub async fn mail(report: &Report, environment: &Environment, logs_dir: &Path) -> Mail {
    let mut attachments = report.attachments.clone();
    if report.include_logs {
        attachments.extend(log_attachments(logs_dir).await);
    }
    Mail {
        to: recipient(),
        subject: subject(report),
        body: body(report, environment, &attachments),
        attachments,
    }
}

#[cfg(test)]
mod tests;
