//! The built-in agent's tools for Jira and Bitbucket: what a chat (a scheduled one included) needs
//! to answer "what is new on my pull requests?" or "which days have no worklog?".
//!
//! The tools here read, and `jira_propose_worklog` writes nothing to Jira: it leaves a draft the
//! user confirms on the Board page. The tools that change something (create, update, delete) are
//! in [`agent_changes`](super::agent_changes) and each needs the user's approval on a card first
//! ([`is_change`], [`change_preview`]). The tools are offered only while the product has an address
//! and a token, and only to a root chat. The token never reaches the model: requests are made
//! here, with the user's own connection.

use super::agent_changes;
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
const ISSUE_FIELDS: &str = "summary,status,description,assignee,reporter,priority,issuetype,labels,comment,timetracking,updated,project,issuelinks,parent,subtasks";

const NAMES: [&str; 15] = [
    "jira_search",
    "jira_issue",
    "jira_worklogs",
    "jira_propose_worklog",
    "jira_projects",
    "jira_create_fields",
    "jira_transitions",
    "jira_issue_worklogs",
    "jira_link_types",
    "bitbucket_pull_requests",
    "bitbucket_pull_request_activity",
    "bitbucket_pull_request",
    "bitbucket_pull_request_diff",
    "bitbucket_repositories",
    "bitbucket_branches",
];

/// Whether `name` is one of these tools or the change tools, which the native runtime runs itself.
pub fn is_tool(name: &str) -> bool {
    NAMES.contains(&name) || agent_changes::is_change(name)
}

pub use agent_changes::{asks_every_time, is_change};

/// The approval card's preview of a change tool's call, or why it is refused before anything is
/// asked (a wrong argument, the product not connected).
pub fn change_preview(atlassian: &Atlassian, name: &str, args: &Value) -> Result<Value, String> {
    let allowed = agent_changes::allowed(name).ok_or_else(|| format!("Unknown tool: {name}"))?;
    check_arguments(name, allowed, args)?;
    let server = connected_or_error(atlassian, agent_changes::product_of(name))?;
    agent_changes::preview(&server, name, args)
}

fn check_arguments(name: &str, allowed: &[&str], args: &Value) -> Result<(), String> {
    let object: &Map<String, Value> = args.as_object().ok_or("Tool arguments must be an object")?;
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!(
            "Unknown tool argument `{key}` for {name}. Its arguments are: {}.",
            allowed.join(", ")
        ));
    }
    Ok(())
}

fn connected_or_error(atlassian: &Atlassian, product: Product) -> Result<Server, String> {
    connected(atlassian, product).ok_or_else(|| {
        format!(
            "{} is not connected: the user adds its address and a token in Settings › Integrations.",
            product.name()
        )
    })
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
    definitions_of(
        connected(atlassian, Product::Jira).is_some(),
        connected(atlassian, Product::Bitbucket).is_some(),
    )
}

/// Every tool of both products, whether connected or not: the room MCP servers leave for them,
/// so connecting Jira later never pushes a turn past the catalogue bounds.
pub fn every_definition() -> Vec<Value> {
    definitions_of(true, true)
}

fn definitions_of(jira: bool, bitbucket: bool) -> Vec<Value> {
    let mut out = Vec::new();
    if jira {
        out.push(tool(
            "jira_search",
            "Search the user's Jira Data Center with JQL, as the user (their own permissions). Returns Jira's search answer with each issue's summary, status, assignee, priority, type, time tracking and last update. Use `currentUser()` for the user. Read-only.",
            json!({"jql":{"type":"string","minLength":1,"maxLength":4096},"startAt":{"type":"integer","minimum":0},"maxResults":{"type":"integer","minimum":1,"maximum":50}}),
            &["jql"],
        ));
        out.push(tool(
            "jira_issue",
            "Read one Jira issue by key (PRJ-123): its fields, description, comments, links to other issues (`issuelinks`, each with its id, its type's `inward`/`outward` words and the other issue), parent and sub-tasks, as Jira keeps them. Read-only.",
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
        out.push(tool(
            "jira_projects",
            "The Jira projects the user can see: each with its key, name and lead. Read-only.",
            json!({}),
            &[],
        ));
        out.push(tool(
            "jira_create_fields",
            "What a new issue in a project needs. Without issueTypeId: the project's issue types (id, name). With it: that type's fields, which are required and their allowed values. Read-only.",
            json!({"projectKey":{"type":"string","minLength":1,"maxLength":64},"issueTypeId":{"type":"string","pattern":"^\\d{1,20}$"}}),
            &["projectKey"],
        ));
        out.push(tool(
            "jira_transitions",
            "The transitions a Jira issue can take now (id, name, the status it leads to and the fields its screen asks for), for jira_transition_issue. Read-only.",
            json!({"key":{"type":"string","minLength":3,"maxLength":80}}),
            &["key"],
        ));
        out.push(tool(
            "jira_issue_worklogs",
            "Every worklog of one Jira issue, with its id, author, start and time spent. Read-only.",
            json!({"key":{"type":"string","minLength":3,"maxLength":80}}),
            &["key"],
        ));
        out.push(tool(
            "jira_link_types",
            "The kinds of link between Jira issues on this server: each with its id, name and the words Jira shows on each side (`outward`, e.g. \"is parent of\"; `inward`, e.g. \"is child of\"), for jira_link_issues. Read-only.",
            json!({}),
            &[],
        ));
        out.extend(agent_changes::definitions(Product::Jira));
    }
    if bitbucket {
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
        let pr = json!({"projectKey":{"type":"string","minLength":1,"maxLength":128},"slug":{"type":"string","minLength":1,"maxLength":128},"id":{"type":"integer","minimum":1}});
        out.push(tool(
            "bitbucket_pull_request",
            "One pull request as Bitbucket keeps it (title, description, state, branches, reviewers, `version` for a change) Bitbucket's own merge check (`canMerge`, `conflicted`, `vetoes`) and the builds reported for its latest commit (`builds.values[]`: `state` SUCCESSFUL, FAILED or INPROGRESS, `name`, `url`, `description`). Read-only.",
            pr.clone(),
            &["projectKey", "slug", "id"],
        ));
        out.push(tool(
            "bitbucket_pull_request_diff",
            "The diff of one pull request as text: one block per file, every line with the number a comment on it is anchored at (`+` added, `-` removed, a space unchanged). Read-only.",
            pr,
            &["projectKey", "slug", "id"],
        ));
        out.push(tool(
            "bitbucket_repositories",
            "Repositories the user can see: of one project (projectKey), or by name across projects. Each with its project key and slug. Read-only.",
            json!({"projectKey":{"type":"string","minLength":1,"maxLength":128},"name":{"type":"string","minLength":1,"maxLength":255},"start":{"type":"integer","minimum":0}}),
            &[],
        ));
        out.push(tool(
            "bitbucket_branches",
            "A repository's branches, newest change first, optionally narrowed by text. Read-only.",
            json!({"projectKey":{"type":"string","minLength":1,"maxLength":128},"slug":{"type":"string","minLength":1,"maxLength":128},"filter":{"type":"string","maxLength":255}}),
            &["projectKey", "slug"],
        ));
        out.extend(agent_changes::definitions(Product::Bitbucket));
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
/// which chat proposed it. A change tool is run only after the user approved its card.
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
        "jira_projects" | "jira_link_types" => &[],
        "jira_create_fields" => &["projectKey", "issueTypeId"],
        "jira_transitions" | "jira_issue_worklogs" => &["key"],
        "bitbucket_pull_request" | "bitbucket_pull_request_diff" => &["projectKey", "slug", "id"],
        "bitbucket_repositories" => &["projectKey", "name", "start"],
        "bitbucket_branches" => &["projectKey", "slug", "filter"],
        _ => match agent_changes::allowed(name) {
            Some(allowed) => allowed,
            None => return Err(format!("Unknown tool: {name}")),
        },
    };
    check_arguments(name, allowed, args)?;
    let product = agent_changes::product_of(name);
    let server = connected_or_error(atlassian, product)?;
    if agent_changes::is_change(name) {
        return Ok(bounded(agent_changes::run(&server, name, args).await?));
    }
    let pull_request = || -> Result<(Repo, u64), String> {
        let repo = Repo::new(text(args, "projectKey")?, text(args, "slug")?)?;
        let id = args["id"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or("id is required")?;
        Ok((repo, id))
    };
    match name {
        "jira_projects" => Ok(bounded(
            client::get(&server, "/rest/api/2/project").await?.body,
        )),
        "jira_link_types" => Ok(bounded(
            client::get(&server, "/rest/api/2/issueLinkType")
                .await?
                .body,
        )),
        "jira_create_fields" => {
            let key = text(args, "projectKey")?;
            if key.len() > 64 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return Err("Not a project key.".into());
            }
            let mut path = format!("/rest/api/2/issue/createmeta/{key}/issuetypes");
            match &args["issueTypeId"] {
                Value::Null => {}
                Value::String(id)
                    if !id.is_empty()
                        && id.len() <= 20
                        && id.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    path.push_str(&format!("/{id}"));
                }
                _ => return Err("issueTypeId must be a number.".into()),
            }
            Ok(bounded(client::get(&server, &path).await?.body))
        }
        "jira_transitions" => Ok(bounded(
            jira::transitions(&server, text(args, "key")?).await?,
        )),
        "jira_issue_worklogs" => Ok(bounded(jira::worklogs(&server, text(args, "key")?).await?)),
        "bitbucket_pull_request" => {
            let (repo, id) = pull_request()?;
            let pull_request = bitbucket::pull_request(&server, &repo, id).await?;
            // The merge check is the server's own words; one it cannot give does not hide the rest.
            let merge = bitbucket::merge_check(&server, &repo, id)
                .await
                .unwrap_or_else(|error| json!({"error": error}));
            let builds = bitbucket::pull_request_builds(&server, &pull_request)
                .await
                .unwrap_or_else(|error| json!({"error": error}));
            Ok(bounded(
                json!({"pullRequest": pull_request, "mergeCheck": merge, "builds": builds}),
            ))
        }
        "bitbucket_pull_request_diff" => {
            let (repo, id) = pull_request()?;
            let diff = bitbucket::diff(&server, &repo, id).await?;
            Ok(bounded(json!({"diff": bitbucket::diff_text(&diff)})))
        }
        "bitbucket_repositories" => {
            let start = args["start"].as_u64().unwrap_or(0);
            let path = match args["projectKey"].as_str().map(str::trim) {
                Some(key) if !key.is_empty() => {
                    let mut path = format!(
                        "/rest/api/1.0/projects/{}/repos?limit=50&start={start}",
                        bitbucket::segment(key)
                    );
                    if let Some(name) = args["name"]
                        .as_str()
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                    {
                        path.push_str(&format!("&name={}", client::query_value(name)));
                    }
                    path
                }
                _ => {
                    let name = args["name"].as_str().map(str::trim).unwrap_or("");
                    format!(
                        "/rest/api/1.0/repos?limit=50&start={start}&name={}",
                        client::query_value(name)
                    )
                }
            };
            Ok(bounded(client::get(&server, &path).await?.body))
        }
        "bitbucket_branches" => {
            let repo = Repo::new(text(args, "projectKey")?, text(args, "slug")?)?;
            Ok(bounded(
                bitbucket::branches(&server, &repo, args["filter"].as_str()).await?,
            ))
        }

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
            let from = jira::worklog_date(text(args, "from")?).ok_or("from must be YYYY-MM-DD")?;
            let to = jira::worklog_date(text(args, "to")?).ok_or("to must be YYYY-MM-DD")?;
            if to < from {
                return Err("to is before from".into());
            }
            Ok(bounded(worklogs(&server, from, to).await?))
        }
        "jira_propose_worklog" => {
            let key = jira::issue_key(text(args, "key")?).ok_or("Not an issue key.")?;
            let spent =
                jira::time_spent(text(args, "timeSpent")?).ok_or(jira::TIME_SPENT_FORMAT)?;
            let day = jira::worklog_date(text(args, "date")?).ok_or("date must be YYYY-MM-DD")?;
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
    jira::worklog_date(value).is_some()
}

#[cfg(test)]
pub(super) fn test_time_spent(value: &str) -> Option<String> {
    jira::time_spent(value)
}
