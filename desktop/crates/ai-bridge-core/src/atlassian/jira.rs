//! The Jira Data Center requests of the board, each through the documented REST API, each
//! answer the server's own JSON as it came.
//!
//! * search: `GET /rest/api/2/search` (JQL, a page of 50, every navigable field)
//! * one issue: `GET /rest/api/2/issue/{key}?expand=renderedFields,names`
//! * its transitions: `GET /rest/api/2/issue/{key}/transitions?expand=transitions.fields`
//! * a transition: `POST /rest/api/2/issue/{key}/transitions`
//! * boards: `GET /rest/agile/1.0/board`, a board's columns: `.../board/{id}/configuration`
//! * a board's active sprints: `GET /rest/agile/1.0/board/{id}/sprint?state=active`
//! * a sprint's issues on a board: `GET /rest/agile/1.0/board/{id}/sprint/{sprintId}/issue`
//! * a board's issues: `GET /rest/agile/1.0/board/{id}/issue`
//!
//! The two issue requests take the search's `startAt` and `maxResults` and, only when the user
//! saved a question, `jql`, which narrows them. Like the search they name no `fields`, so each
//! issue comes with every navigable field and a card reads the same whichever request found it.

use super::client::{self, query_value};
use super::{BoardView, IssueSource, Server};
use serde_json::{json, Value};

/// The board's question when the user has not written one: their open issues, the newest
/// change first.
pub const DEFAULT_JQL: &str =
    "assignee = currentUser() AND resolution = Unresolved ORDER BY updated DESC";
/// One page of the board. Jira's own default for the search.
pub const PAGE: u64 = 50;
const MAX_JQL: usize = 4096;

/// An issue key as Jira makes them (`PRJ-123`): a project key that starts with a letter, a
/// dash, a number. Checked before it goes into a path, so a key can never name another resource.
pub fn issue_key(text: &str) -> Option<&str> {
    let text = text.trim();
    let (project, number) = text.rsplit_once('-')?;
    let mut letters = project.chars();
    let first_ok = letters.next().is_some_and(|c| c.is_ascii_alphabetic());
    let rest_ok = letters.all(|c| c.is_ascii_alphanumeric() || c == '_');
    let number_ok =
        !number.is_empty() && number.len() <= 12 && number.bytes().all(|b| b.is_ascii_digit());
    (first_ok && rest_ok && number_ok && project.len() <= 64).then_some(text)
}

/// A JQL the user wrote, or the default when there is none. A JQL is sent as a query value and
/// never into a path.
pub fn jql_or_default(jql: Option<&str>) -> Result<String, String> {
    match jql.map(str::trim).filter(|jql| !jql.is_empty()) {
        None => Ok(DEFAULT_JQL.to_owned()),
        Some(jql) if jql.len() > MAX_JQL => Err("The JQL is too long.".into()),
        Some(jql) => Ok(jql.to_owned()),
    }
}

/// The clause that keeps only the user's own issues.
pub const MINE: &str = "assignee = currentUser()";

/// Where a JQL's `ORDER BY` starts, outside quoted text, or `None` when it has none.
fn order_by_at(jql: &str) -> Option<usize> {
    // Bytes, not characters: every byte compared is ASCII, which is never part of a longer
    // character, so each index found is a character boundary.
    let bytes = jql.as_bytes();
    let word = |at: usize| bytes.get(at).is_some_and(|b| b.is_ascii_alphanumeric());
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            // An escaped character inside quotes neither ends nor starts anything.
            Some(_) if b == b'\\' => i += 1,
            Some(open) if b == open => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if (i == 0 || !word(i - 1))
                && bytes[i..].len() > 5
                && bytes[i..i + 5].eq_ignore_ascii_case(b"order")
                && bytes[i + 5].is_ascii_whitespace() =>
            {
                let mut by = i + 5;
                while bytes.get(by).is_some_and(u8::is_ascii_whitespace) {
                    by += 1;
                }
                if bytes
                    .get(by..by + 2)
                    .is_some_and(|two| two.eq_ignore_ascii_case(b"by"))
                    && !word(by + 2)
                {
                    return Some(i);
                }
            }
            None => {}
        }
        i += 1;
    }
    None
}

/// `jql` narrowed to the user's own issues: [`MINE`] alone, or `MINE AND (<jql>)` with the
/// question's `ORDER BY` kept at the end, where JQL wants it.
pub fn only_mine(jql: Option<&str>) -> String {
    let Some(jql) = jql.map(str::trim).filter(|jql| !jql.is_empty()) else {
        return MINE.to_owned();
    };
    let (filter, order) = match order_by_at(jql) {
        Some(at) => (jql[..at].trim(), Some(jql[at..].trim())),
        None => (jql, None),
    };
    let mut out = if filter.is_empty() {
        MINE.to_owned()
    } else {
        format!("{MINE} AND ({filter})")
    };
    if let Some(order) = order {
        out.push(' ');
        out.push_str(order);
    }
    out
}

/// One page of the search, from `start_at`.
pub async fn search(server: &Server, jql: &str, start_at: u64) -> Result<Value, String> {
    let path = format!(
        "/rest/api/2/search?jql={}&startAt={start_at}&maxResults={PAGE}",
        query_value(jql)
    );
    Ok(client::get(server, &path).await?.body)
}

/// One issue, with its rendered fields beside the raw ones and the names of its fields (a custom
/// field is `customfield_10010` in `fields` and "Acceptance Criteria" in `names`).
pub async fn issue(server: &Server, key: &str) -> Result<Value, String> {
    let key = issue_key(key).ok_or("Not an issue key.")?;
    Ok(client::get(
        server,
        &format!("/rest/api/2/issue/{key}?expand=renderedFields,names"),
    )
    .await?
    .body)
}

/// The transitions the token's user may make on an issue now, with the fields each one asks for.
pub async fn transitions(server: &Server, key: &str) -> Result<Value, String> {
    let key = issue_key(key).ok_or("Not an issue key.")?;
    Ok(client::get(
        server,
        &format!("/rest/api/2/issue/{key}/transitions?expand=transitions.fields"),
    )
    .await?
    .body)
}

/// Make one transition. A transition whose screen requires a field the board does not fill is
/// refused by Jira with its own words.
pub async fn transition(server: &Server, key: &str, transition_id: &str) -> Result<(), String> {
    let key = issue_key(key).ok_or("Not an issue key.")?;
    let id = transition_id.trim();
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Not a transition id.".into());
    }
    client::post(
        server,
        &format!("/rest/api/2/issue/{key}/transitions"),
        &json!({"transition":{"id":id}}),
    )
    .await?;
    Ok(())
}

/// The Jira Software boards the token's user can see, a page of 50, optionally by name.
pub async fn boards(server: &Server, name: Option<&str>, start_at: u64) -> Result<Value, String> {
    let mut path = format!("/rest/agile/1.0/board?startAt={start_at}&maxResults={PAGE}");
    if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
        path.push_str(&format!("&name={}", query_value(name)));
    }
    Ok(client::get(server, &path).await?.body)
}

/// A board's configuration: its columns and the statuses each column holds.
pub async fn board_configuration(server: &Server, board_id: u64) -> Result<Value, String> {
    Ok(client::get(
        server,
        &format!("/rest/agile/1.0/board/{board_id}/configuration"),
    )
    .await?
    .body)
}

/// The active sprints of a board as Jira lists them, or `None` for a board that has no sprints:
/// Jira answers 400 ("The board does not support sprints") for a Kanban board. Every other
/// failure is the request's error.
pub async fn active_sprints(server: &Server, board_id: u64) -> Result<Option<Value>, String> {
    let path = format!("/rest/agile/1.0/board/{board_id}/sprint?state=active");
    match client::get(server, &path).await {
        Ok(reply) => Ok(Some(reply.body)),
        Err(error) if is_bad_request(server, &error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether an error of the client is a 400. The client gives its failures in words only, and its
/// sentence for a status it has no advice for starts with the status, so that start is read here.
/// A test goes through the client, so a change of its words fails that test.
fn is_bad_request(server: &Server, error: &str) -> bool {
    error.starts_with(&format!("{} answered 400.", server.product.name()))
}

/// `startAt`, `maxResults` and the user's own question, when there is one, for a request for a
/// board's issues. The default question is the search's and is never sent here.
fn issue_page(jql: Option<&str>, start_at: u64) -> String {
    let mut query = format!("startAt={start_at}&maxResults={PAGE}");
    if let Some(jql) = jql.map(str::trim).filter(|jql| !jql.is_empty()) {
        query.push_str(&format!("&jql={}", query_value(jql)));
    }
    query
}

/// One page of the issues of one sprint as a board shows them, narrowed by `jql` when given. The
/// answer has the search's shape (`startAt`, `maxResults`, `total`, `issues`).
pub async fn sprint_issues(
    server: &Server,
    board_id: u64,
    sprint_id: u64,
    jql: Option<&str>,
    start_at: u64,
) -> Result<Value, String> {
    let path = format!(
        "/rest/agile/1.0/board/{board_id}/sprint/{sprint_id}/issue?{}",
        issue_page(jql, start_at)
    );
    Ok(client::get(server, &path).await?.body)
}

/// One page of a board's own issues, narrowed by `jql` when given, in the search's shape.
pub async fn board_issues(
    server: &Server,
    board_id: u64,
    jql: Option<&str>,
    start_at: u64,
) -> Result<Value, String> {
    let path = format!(
        "/rest/agile/1.0/board/{board_id}/issue?{}",
        issue_page(jql, start_at)
    );
    Ok(client::get(server, &path).await?.body)
}

/// One page of the board's issues, from where the user chose: `{ jql, search, source, sprint,
/// sprints }`.
///
/// * The search (`source: "query"`): the saved question or the default, across Jira.
/// * The chosen board with an active sprint (`source: "sprint"`): the issues of the picked sprint
///   when it is still active, else of the first. `sprint` is that sprint and `sprints` every
///   active one, each as Jira gave it.
/// * The chosen board without sprints or without an active one (`source: "board"`): the board's
///   own issues.
///
/// For a board `jql` is the question that narrows its issues, or null: the saved one, with
/// [`MINE`] in front of it when only the user's own issues are asked for. `onlyMine` says whether
/// they were.
pub async fn issues(server: &Server, board: &BoardView, start_at: u64) -> Result<Value, String> {
    let board_id = match (board.source, board.board_id) {
        (IssueSource::Board, Some(board_id)) => board_id,
        _ => {
            let jql = jql_or_default(board.jql.as_deref())?;
            let search = search(server, &jql, start_at).await?;
            return Ok(json!({
                "jql": jql,
                "search": search,
                "source": "query",
                "sprint": null,
                "sprints": [],
                "onlyMine": false,
            }));
        }
    };
    // The saved question is checked as the search checks it; the default is never put in its place.
    let jql = board
        .jql
        .as_deref()
        .map(|jql| jql_or_default(Some(jql)))
        .transpose()?;
    let jql = if board.only_mine {
        Some(only_mine(jql.as_deref()))
    } else {
        jql
    };
    let jql = jql.as_deref();
    let sprints = active_sprints(server, board_id)
        .await?
        .and_then(|page| page["values"].as_array().cloned())
        .unwrap_or_default();
    // A sprint id goes into a path only as a number, so a sprint without one cannot be asked.
    let id_of = |sprint: &Value| sprint["id"].as_u64();
    let picked = sprints
        .iter()
        .find(|sprint| board.sprint_id.is_some() && id_of(sprint) == board.sprint_id)
        .or_else(|| sprints.iter().find(|sprint| id_of(sprint).is_some()))
        .and_then(|sprint| Some((id_of(sprint)?, sprint)));
    match picked {
        Some((sprint_id, sprint)) => {
            let search = sprint_issues(server, board_id, sprint_id, jql, start_at).await?;
            Ok(json!({
                "jql": jql,
                "search": search,
                "source": "sprint",
                "sprint": sprint,
                "sprints": sprints,
                "onlyMine": board.only_mine,
            }))
        }
        None => {
            let search = board_issues(server, board_id, jql, start_at).await?;
            Ok(json!({
                "jql": jql,
                "search": search,
                "source": "board",
                "sprint": null,
                "sprints": [],
                "onlyMine": board.only_mine,
            }))
        }
    }
}

/// The most of a description or a criteria field a chat is started with.
const PROMPT_TEXT_LIMIT: usize = 16 * 1024;
const SLUG_LIMIT: usize = 40;

/// A summary as the end of a branch name: lower-case ASCII letters and digits, words joined by
/// one dash, at most 40 characters, cut at a word when it can be. Turkish and other accented Latin
/// letters become their base letter; anything else is a word break.
pub fn slug(summary: &str) -> String {
    let mut out = String::new();
    for c in summary.chars() {
        let mapped: &str = match c {
            'ç' | 'Ç' => "c",
            'ğ' | 'Ğ' => "g",
            'ı' | 'İ' | 'í' | 'ì' | 'î' | 'ï' => "i",
            'ö' | 'Ö' | 'ó' | 'ò' | 'ô' | 'õ' => "o",
            'ş' | 'Ş' | 'ß' => "s",
            'ü' | 'Ü' | 'ú' | 'ù' | 'û' => "u",
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'Ä' => "a",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'ñ' => "n",
            _ => "",
        };
        if !mapped.is_empty() {
            out.push_str(mapped);
        } else if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let mut out = out.trim_end_matches('-').to_owned();
    if out.len() > SLUG_LIMIT {
        let cut = out[..SLUG_LIMIT]
            .rfind('-')
            .filter(|at| *at >= SLUG_LIMIT / 2);
        out.truncate(cut.unwrap_or(SLUG_LIMIT));
        out = out.trim_end_matches('-').to_owned();
    }
    out
}

/// The branch the board suggests for an issue: `feature/PRJ-123-short-summary`.
pub fn branch_for(key: &str, summary: &str) -> String {
    let slug = slug(summary);
    if slug.is_empty() {
        format!("feature/{key}")
    } else {
        format!("feature/{key}-{slug}")
    }
}

fn cut(text: &str) -> String {
    let text = text.trim();
    if text.len() <= PROMPT_TEXT_LIMIT {
        return text.to_owned();
    }
    let mut end = PROMPT_TEXT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n[Cut here: the rest is on the issue's page.]",
        &text[..end]
    )
}

/// The issue's acceptance criteria, when the server has a text field named so (Jira has no
/// standard one). Found by the field's name in `names`, in English or Turkish.
pub fn acceptance_criteria(issue: &Value) -> Option<String> {
    let names = issue["names"].as_object()?;
    names.iter().find_map(|(id, name)| {
        let name = name.as_str()?.to_lowercase();
        if !(name.contains("acceptance") || name.contains("kabul kriter")) {
            return None;
        }
        issue["fields"][id]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(cut)
    })
}

/// The first message of a chat started from an issue: what the issue asks for, in the issue's
/// own words, with its page's address. Wiki markup stays as it was typed.
pub fn work_prompt(base: &str, issue: &Value, branch: Option<&str>) -> String {
    let key = issue["key"].as_str().unwrap_or_default();
    let fields = &issue["fields"];
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let mut out = format!(
        "Work on Jira issue {key}: {}\n{}/browse/{key}\n",
        text(&fields["summary"]).unwrap_or_default(),
        base.trim_end_matches('/')
    );
    let facts: Vec<String> = [
        ("Type", &fields["issuetype"]["name"]),
        ("Priority", &fields["priority"]["name"]),
        ("Status", &fields["status"]["name"]),
    ]
    .into_iter()
    .filter_map(|(label, value)| text(value).map(|value| format!("{label}: {value}")))
    .collect();
    if !facts.is_empty() {
        out.push_str(&facts.join(" · "));
        out.push('\n');
    }
    if let Some(branch) = branch {
        out.push_str(&format!("Branch: {branch}\n"));
    }
    match text(&fields["description"]) {
        Some(description) => out.push_str(&format!("\nDescription:\n{}\n", cut(&description))),
        None => out.push_str("\nThe issue has no description.\n"),
    }
    if let Some(criteria) = acceptance_criteria(issue) {
        out.push_str(&format!("\nAcceptance criteria:\n{criteria}\n"));
    }
    out
}

/// Add one worklog to an issue: Jira's duration text (`2h`, `1h 30m`), the day worked and an
/// optional comment. The day is sent as noon UTC, which is that same day in every time zone a
/// user is likely to be in.
pub async fn add_worklog(
    server: &Server,
    key: &str,
    time_spent: &str,
    date: &str,
    comment: &str,
) -> Result<Value, String> {
    let key = issue_key(key).ok_or("Not an issue key.")?;
    let mut body = json!({
        "timeSpent": time_spent,
        "started": format!("{date}T12:00:00.000+0000"),
    });
    if !comment.is_empty() {
        body["comment"] = json!(comment);
    }
    Ok(
        client::post(server, &format!("/rest/api/2/issue/{key}/worklog"), &body)
            .await?
            .body,
    )
}
