//! The built-in agent's tools for Jira and Bitbucket: what a chat (a scheduled one included) needs
//! to answer "what is new on my pull requests?" or "which days have no worklog?".
//!
//! Every tool here reads, except `jira_propose_worklog`, which writes nothing to Jira: it leaves a
//! draft the user confirms on the Board page, as a review's comments are drafts until posted. The
//! tools are offered only while the product has an address and a token, and only to a root chat.
//! The token never reaches the model: requests are made here, with the user's own connection.

use super::bitbucket::{self, Repo};
use super::work::Work;
use super::{client, jira, Atlassian, Product, Server};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The most of one answer the model is given.
const RESULT_LIMIT: usize = 96 * 1024;
/// Issues whose worklogs one `jira_worklogs` call reads.
const WORKLOG_ISSUES: u64 = 50;
const SEARCH_FIELDS: &str =
    "summary,status,assignee,priority,issuetype,updated,timetracking,project";
const ISSUE_FIELDS: &str = "summary,status,description,assignee,reporter,priority,issuetype,labels,comment,timetracking,updated,project";

const NAMES: [&str; 6] = [
    "jira_search",
    "jira_issue",
    "jira_worklogs",
    "jira_propose_worklog",
    "bitbucket_pull_requests",
    "bitbucket_pull_request_activity",
];

/// Whether `name` is one of these tools, which the native runtime runs itself.
pub fn is_tool(name: &str) -> bool {
    NAMES.contains(&name)
}

fn connected(atlassian: &Atlassian, product: Product) -> Option<Server> {
    atlassian
        .server(product)
        .ok()
        .filter(|server| server.token.is_some())
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"type":"function","function":{
        "name": name,
        "description": description,
        "parameters": {"type":"object","properties":properties,"required":required,"additionalProperties":false},
    }})
}

/// The tools of the products that are connected now; none when neither is.
pub fn definitions(atlassian: &Atlassian) -> Vec<Value> {
    let mut out = Vec::new();
    if connected(atlassian, Product::Jira).is_some() {
        out.push(tool(
            "jira_search",
            "Search the user's Jira Data Center with JQL, as the user (their own permissions). Returns Jira's search answer with each issue's summary, status, assignee, priority, type, time tracking and last update. Use `currentUser()` for the user. Read-only.",
            json!({"jql":{"type":"string","minLength":1,"maxLength":4096},"startAt":{"type":"integer","minimum":0},"maxResults":{"type":"integer","minimum":1,"maximum":50}}),
            &["jql"],
        ));
        out.push(tool(
            "jira_issue",
            "Read one Jira issue by key (PRJ-123): its fields, description and comments, as Jira keeps them. Read-only.",
            json!({"key":{"type":"string","minLength":3,"maxLength":80}}),
            &["key"],
        ));
        out.push(tool(
            "jira_worklogs",
            "The user's own Jira worklogs between two dates (YYYY-MM-DD, both included): each entry with its issue, start and seconds, and the seconds logged per day. A day that is missing from `days` has no worklog. Read-only.",
            json!({"from":{"type":"string","pattern":"^\\d{4}-\\d{2}-\\d{2}$"},"to":{"type":"string","pattern":"^\\d{4}-\\d{2}-\\d{2}$"}}),
            &["from", "to"],
        ));
        out.push(tool(
            "jira_propose_worklog",
            "Propose one worklog for the user to confirm. Nothing is written to Jira by this call: the proposal waits on the app's Board page, where the user adds or discards it. Ask the user what they worked on before proposing; never invent hours. timeSpent is Jira's format (`2h`, `1h 30m`, `45m`); date is the day worked (YYYY-MM-DD).",
            json!({"key":{"type":"string","minLength":3,"maxLength":80},"timeSpent":{"type":"string","minLength":2,"maxLength":32},"date":{"type":"string","pattern":"^\\d{4}-\\d{2}-\\d{2}$"},"comment":{"type":"string","maxLength":2000}}),
            &["key", "timeSpent", "date"],
        ));
    }
    if connected(atlassian, Product::Bitbucket).is_some() {
        out.push(tool(
            "bitbucket_pull_requests",
            "The user's open pull requests on their Bitbucket Data Center: `AUTHOR` for the ones they opened, `REVIEWER` for the ones waiting for their review. Returns Bitbucket's own list, each with its repository (`toRef.repository.project.key`, `toRef.repository.slug`), id, title, reviewers and comment count. Read-only.",
            json!({"role":{"type":"string","enum":["AUTHOR","REVIEWER"]}}),
            &["role"],
        ));
        out.push(tool(
            "bitbucket_pull_request_activity",
            "The activity of one pull request (projectKey, slug, id from bitbucket_pull_requests): comments with their author, time, text and the file and line they are on, approvals and updates, newest first. Read-only.",
            json!({"projectKey":{"type":"string","minLength":1,"maxLength":128},"slug":{"type":"string","minLength":1,"maxLength":128},"id":{"type":"integer","minimum":1},"start":{"type":"integer","minimum":0}}),
            &["projectKey", "slug", "id"],
        ));
    }
    out
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

/// A calendar date as the tools take one.
fn date(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    let ok = bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    (ok && (1..=12).contains(&month) && (1..=31).contains(&day)).then_some(value)
}

/// Jira's own duration text: numbers with `w`, `d`, `h` or `m`, separated by spaces.
fn time_spent(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    let part_ok = |part: &&str| {
        let (number, unit) = part.split_at(part.len().saturating_sub(1));
        !number.is_empty()
            && number.len() <= 4
            && number.bytes().all(|b| b.is_ascii_digit())
            && number.parse::<u32>().is_ok_and(|n| n > 0)
            && matches!(unit, "w" | "d" | "h" | "m")
    };
    (!parts.is_empty() && parts.len() <= 4 && parts.iter().all(part_ok)).then(|| parts.join(" "))
}

/// An answer the model can take: Jira's or Bitbucket's JSON as it came, or its start when it is
/// larger than a tool result may be.
fn bounded(value: Value) -> Value {
    let text = value.to_string();
    if text.len() <= RESULT_LIMIT {
        return value;
    }
    let mut end = RESULT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    json!({
        "truncated": true,
        "note": "The answer was cut: narrow the question (a smaller maxResults, a later start).",
        "text": &text[..end],
    })
}

/// The user's worklogs in a period: the issues that have one (by JQL), then each issue's
/// worklogs, kept when the user wrote them and their day is in the period.
async fn worklogs(server: &Server, from: &str, to: &str) -> Result<Value, String> {
    let me = client::get(server, "/rest/api/2/myself").await?.body;
    let mine = |author: &Value| {
        ["key", "name", "accountId"].iter().any(|field| {
            author[field]
                .as_str()
                .is_some_and(|value| Some(value) == me[field].as_str())
        })
    };
    let jql = format!(
        "worklogAuthor = currentUser() AND worklogDate >= \"{from}\" AND worklogDate <= \"{to}\""
    );
    let path = format!(
        "/rest/api/2/search?jql={}&fields=summary&maxResults={WORKLOG_ISSUES}",
        client::query_value(&jql)
    );
    let found = client::get(server, &path).await?.body;
    let mut entries = Vec::new();
    let mut days: BTreeMap<String, u64> = BTreeMap::new();
    for issue in found["issues"].as_array().into_iter().flatten() {
        let Some(key) = issue["key"].as_str().and_then(jira::issue_key) else {
            continue;
        };
        let logs = client::get(server, &format!("/rest/api/2/issue/{key}/worklog"))
            .await?
            .body;
        for log in logs["worklogs"].as_array().into_iter().flatten() {
            let Some(day) = log["started"]
                .as_str()
                .and_then(|started| started.get(..10))
            else {
                continue;
            };
            if !mine(&log["author"]) || day < from || day > to {
                continue;
            }
            let seconds = log["timeSpentSeconds"].as_u64().unwrap_or(0);
            *days.entry(day.to_owned()).or_default() += seconds;
            entries.push(json!({
                "issue": key,
                "summary": issue["fields"]["summary"],
                "started": log["started"],
                "timeSpentSeconds": seconds,
                "timeSpent": log["timeSpent"],
                "comment": log["comment"],
            }));
        }
    }
    let more = found["total"].as_u64().unwrap_or(0) > WORKLOG_ISSUES;
    Ok(json!({
        "from": from,
        "to": to,
        "user": me["displayName"],
        "days": days,
        "entries": entries,
        "note": if more { "More than 50 issues have worklogs in this period; ask for a shorter one." } else { "" },
    }))
}

/// Run one tool for a chat. `session_id` is kept with a proposed worklog, so the Board can say
/// which chat proposed it.
pub async fn run(
    atlassian: &Atlassian,
    work: &Work,
    name: &str,
    args: &Value,
    session_id: &str,
) -> Result<Value, String> {
    let allowed: &[&str] = match name {
        "jira_search" => &["jql", "startAt", "maxResults"],
        "jira_issue" => &["key"],
        "jira_worklogs" => &["from", "to"],
        "jira_propose_worklog" => &["key", "timeSpent", "date", "comment"],
        "bitbucket_pull_requests" => &["role"],
        "bitbucket_pull_request_activity" => &["projectKey", "slug", "id", "start"],
        _ => return Err(format!("Unknown tool: {name}")),
    };
    let object: &Map<String, Value> = args.as_object().ok_or("Tool arguments must be an object")?;
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!(
            "Unknown tool argument `{key}` for {name}. Its arguments are: {}.",
            allowed.join(", ")
        ));
    }
    let product = if name.starts_with("jira_") {
        Product::Jira
    } else {
        Product::Bitbucket
    };
    let server = connected(atlassian, product).ok_or_else(|| {
        format!(
            "{} is not connected: the user adds its address and a token in Settings › Integrations.",
            product.name()
        )
    })?;
    match name {
        "jira_search" => {
            let jql = jira::jql_or_default(Some(text(args, "jql")?))?;
            let start = args["startAt"].as_u64().unwrap_or(0);
            let max = args["maxResults"].as_u64().unwrap_or(25).clamp(1, 50);
            let path = format!(
                "/rest/api/2/search?jql={}&fields={SEARCH_FIELDS}&startAt={start}&maxResults={max}",
                client::query_value(&jql)
            );
            Ok(bounded(client::get(&server, &path).await?.body))
        }
        "jira_issue" => {
            let key = jira::issue_key(text(args, "key")?).ok_or("Not an issue key.")?;
            let path = format!("/rest/api/2/issue/{key}?fields={ISSUE_FIELDS}");
            Ok(bounded(client::get(&server, &path).await?.body))
        }
        "jira_worklogs" => {
            let from = date(text(args, "from")?).ok_or("from must be YYYY-MM-DD")?;
            let to = date(text(args, "to")?).ok_or("to must be YYYY-MM-DD")?;
            if to < from {
                return Err("to is before from".into());
            }
            Ok(bounded(worklogs(&server, from, to).await?))
        }
        "jira_propose_worklog" => {
            let key = jira::issue_key(text(args, "key")?).ok_or("Not an issue key.")?;
            let spent = time_spent(text(args, "timeSpent")?)
                .ok_or("timeSpent must be Jira's format, such as `2h` or `1h 30m`.")?;
            let day = date(text(args, "date")?).ok_or("date must be YYYY-MM-DD")?;
            let comment = args["comment"].as_str().unwrap_or("").trim();
            let draft = work.propose_worklog(
                key,
                &spent,
                day,
                comment,
                session_id,
                &crate::time::iso_now(),
            )?;
            Ok(json!({
                "status": "proposed",
                "draft": draft,
                "note": "Nothing was written to Jira. The user adds or discards this on the Board page of the app.",
            }))
        }
        "bitbucket_pull_requests" => Ok(bounded(
            bitbucket::dashboard(&server, text(args, "role")?, 0).await?,
        )),
        "bitbucket_pull_request_activity" => {
            let repo = Repo::new(text(args, "projectKey")?, text(args, "slug")?)?;
            let id = args["id"]
                .as_u64()
                .filter(|id| *id > 0)
                .ok_or("id is required")?;
            let start = args["start"].as_u64().unwrap_or(0);
            Ok(bounded(
                bitbucket::activities(&server, &repo, id, start).await?,
            ))
        }
        _ => Err(format!("Unknown tool: {name}")),
    }
}

#[cfg(test)]
pub(super) fn test_date(value: &str) -> bool {
    date(value).is_some()
}

#[cfg(test)]
pub(super) fn test_time_spent(value: &str) -> Option<String> {
    time_spent(value)
}
