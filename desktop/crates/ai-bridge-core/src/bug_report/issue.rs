//! A bug report as an issue on GitHub: the address of the project's new issue page with the title and
//! the text filled in. The user reads it there and creates it from their own GitHub account.
//!
//! An issue is public, so it holds only what the user wrote and the version of the app, the system
//! and the web view: no chat, folder, page, file or log.

use super::{labels, severity_word, Environment, Language, Report};

const NEW_ISSUE_URL: &str = "https://github.com/Birkankader/ai-bridge-desktop/issues/new";

/// The longest address Windows hands a browser is 2,083 characters; this stays under it.
pub const MAX_URL_CHARS: usize = 2_000;
/// The most of it a title may take: 200 letters of two bytes each fit whole.
const MAX_TITLE_IN_URL: usize = 1_200;

/// The address to open and, when the report does not fit into it, the whole text for the user to
/// copy there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub url: String,
    pub text: Option<String>,
}

/// One query value, with `+` for a space as GitHub documents it.
fn query_value(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// The title as the address carries it, cut between two characters when it is too long.
fn title_value(title: &str) -> String {
    let whole = query_value(title);
    if whole.len() <= MAX_TITLE_IN_URL {
        return whole;
    }
    let end = query_value("…");
    let mut out = String::new();
    for character in title.chars() {
        let next = query_value(character.encode_utf8(&mut [0; 4]));
        if out.len() + next.len() + end.len() > MAX_TITLE_IN_URL {
            break;
        }
        out.push_str(&next);
    }
    out.push_str(&end);
    out
}

/// The text of the issue, in Markdown.
fn text(report: &Report, environment: &Environment) -> String {
    let words = labels(report.language);
    let mut out = format!(
        "**{}:** {}\n\n### {}\n\n{}\n\n",
        words.severity,
        severity_word(report),
        words.description,
        report.description
    );
    if !report.steps.is_empty() {
        out.push_str(&format!("### {}\n\n{}\n\n", words.steps, report.steps));
    }
    out.push_str(&format!(
        "### {}\n\n- {}: {}\n- {}: {}\n",
        words.environment, words.version, environment.version, words.os, environment.os
    ));
    if let Some(client) = &environment.client {
        out.push_str(&format!("- {}: {client}\n", words.client));
    }
    out
}

/// What stands in the page when the report is too long for the address. It names the form's button.
fn paste_here(language: Language) -> &'static str {
    match language {
        Language::Turkish => {
            "Rapor buraya sığmadı. AI Bridge'de \"Raporu kopyala\" düğmesine basın ve bu yazının yerine yapıştırın."
        }
        Language::English => {
            "The report did not fit here. Press \"Copy the report\" in AI Bridge and paste it over this text."
        }
    }
}

/// The issue `report` becomes.
pub fn issue(report: &Report, environment: &Environment) -> Issue {
    let title = title_value(&report.title);
    let address = |body: &str| format!("{NEW_ISSUE_URL}?title={title}&body={}", query_value(body));
    let text = text(report, environment);
    let url = address(&text);
    if url.len() <= MAX_URL_CHARS {
        return Issue { url, text: None };
    }
    Issue {
        url: address(paste_here(report.language)),
        text: Some(text),
    }
}
