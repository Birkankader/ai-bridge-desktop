//! The built-in agent's tools that change Jira and Bitbucket: issues, comments, transitions and
//! worklogs on Jira; pull requests, their comments and the user's verdict on Bitbucket.
//!
//! Each call is shown to the user on an approval card before anything is sent ([`preview`]), in
//! every mode: what reaches the company's servers is outside the workspace and cannot be undone
//! from the app. A create or an update may be allowed for the rest of the chat; a delete, a merge
//! and a decline are asked every time ([`asks_every_time`]). The request is made here with the
//! user's own connection, and the token never reaches the model.

use super::bitbucket::{self, Anchor, NewPullRequest, Repo};
use super::{client, jira, Product, Server};
use serde_json::{json, Map, Value};

/// The most text one comment, description or field set may have.
const MAX_TEXT: usize = 32 * 1024;

pub(super) const NAMES: [&str; 19] = [
    "jira_create_issue",
    "jira_update_issue",
    "jira_delete_issue",
    "jira_add_comment",
    "jira_update_comment",
    "jira_delete_comment",
    "jira_transition_issue",
    "jira_add_worklog",
    "jira_delete_worklog",
    "jira_link_issues",
    "jira_delete_issue_link",
    "bitbucket_create_pull_request",
    "bitbucket_update_pull_request",
    "bitbucket_decline_pull_request",
    "bitbucket_merge_pull_request",
    "bitbucket_add_comment",
    "bitbucket_update_comment",
    "bitbucket_delete_comment",
    "bitbucket_set_review_status",
];

/// Whether `name` changes something on a server, so it needs the user's approval first.
pub fn is_change(name: &str) -> bool {
    NAMES.contains(&name)
}

/// A change the chat never remembers as allowed: each one is a card of its own. A link that
/// replaces another deletes that one, so it is asked every time too.
pub fn asks_every_time(name: &str, args: &Value) -> bool {
    (name == "jira_link_issues" && !args["replaceLinkId"].is_null())
        || matches!(
            name,
            "jira_delete_issue"
                | "jira_delete_comment"
                | "jira_delete_worklog"
                | "jira_delete_issue_link"
                | "bitbucket_decline_pull_request"
                | "bitbucket_merge_pull_request"
                | "bitbucket_delete_comment"
        )
}

/// The arguments each tool takes.
pub(super) fn allowed(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "jira_create_issue" => &[
            "projectKey",
            "issueType",
            "summary",
            "description",
            "fields",
        ],
        "jira_update_issue" => &["key", "summary", "description", "fields", "update"],
        "jira_delete_issue" => &["key", "deleteSubtasks"],
        "jira_add_comment" => &["key", "body"],
        "jira_update_comment" => &["key", "commentId", "body"],
        "jira_delete_comment" => &["key", "commentId"],
        "jira_transition_issue" => &["key", "transitionId", "fields", "comment"],
        "jira_add_worklog" => &["key", "timeSpent", "date", "comment"],
        "jira_delete_worklog" => &["key", "worklogId"],
        "jira_link_issues" => &["key", "linkType", "otherKey", "replaceLinkId"],
        "jira_delete_issue_link" => &["key", "linkId"],
        "bitbucket_create_pull_request" => &[
            "projectKey",
            "slug",
            "title",
            "description",
            "fromBranch",
            "toBranch",
            "reviewers",
        ],
        "bitbucket_update_pull_request" => &[
            "projectKey",
            "slug",
            "id",
            "version",
            "title",
            "description",
            "reviewers",
        ],
        "bitbucket_decline_pull_request" | "bitbucket_merge_pull_request" => {
            &["projectKey", "slug", "id", "version"]
        }
        "bitbucket_add_comment" => &[
            "projectKey",
            "slug",
            "id",
            "text",
            "path",
            "line",
            "lineType",
            "fileType",
            "parentId",
        ],
        "bitbucket_update_comment" => &["projectKey", "slug", "id", "commentId", "version", "text"],
        "bitbucket_delete_comment" => &["projectKey", "slug", "id", "commentId", "version"],
        "bitbucket_set_review_status" => &["projectKey", "slug", "id", "status"],
        _ => return None,
    })
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"type":"function","function":{
        "name": name,
        "description": description,
        "parameters": {"type":"object","properties":properties,"required":required,"additionalProperties":false},
    }})
}

const ASKS: &str = " The user approves this on a card before anything is sent.";

/// The change tools of one product.
pub(super) fn definitions(product: Product) -> Vec<Value> {
    let key = json!({"type":"string","minLength":3,"maxLength":80});
    let id = json!({"type":"string","pattern":"^\\d{1,20}$"});
    let text = json!({"type":"string","minLength":1,"maxLength":MAX_TEXT});
    let fields = json!({"type":"object"});
    if product == Product::Jira {
        return vec![
            tool(
                "jira_create_issue",
                &format!("Create a Jira issue in a project (projectKey from jira_projects). issueType is the type's name or id (jira_create_fields lists them and the fields a type needs). `fields` adds any other field in Jira's REST shape (`{{\"priority\":{{\"name\":\"High\"}},\"labels\":[\"x\"]}}`). Returns Jira's answer with the new key.{ASKS}"),
                json!({"projectKey":{"type":"string","minLength":1,"maxLength":64},"issueType":{"type":"string","minLength":1,"maxLength":128},"summary":{"type":"string","minLength":1,"maxLength":255},"description":{"type":"string","maxLength":MAX_TEXT},"fields":fields}),
                &["projectKey", "issueType", "summary"],
            ),
            tool(
                "jira_update_issue",
                &format!("Change fields of a Jira issue: summary, description, or any field in Jira's REST shape under `fields` (set) or `update` (Jira's add/remove/set operations, e.g. `{{\"labels\":[{{\"add\":\"x\"}}]}}`). Only the fields named change.{ASKS}"),
                json!({"key":key,"summary":{"type":"string","minLength":1,"maxLength":255},"description":{"type":"string","maxLength":MAX_TEXT},"fields":fields,"update":{"type":"object"}}),
                &["key"],
            ),
            tool(
                "jira_delete_issue",
                &format!("Delete a Jira issue for good. An issue with sub-tasks is refused unless deleteSubtasks is true. Only when the user asked for this issue to be deleted.{ASKS}"),
                json!({"key":key,"deleteSubtasks":{"type":"boolean"}}),
                &["key"],
            ),
            tool(
                "jira_add_comment",
                &format!("Add a comment to a Jira issue, in Jira's wiki markup.{ASKS}"),
                json!({"key":key,"body":text}),
                &["key", "body"],
            ),
            tool(
                "jira_update_comment",
                &format!("Replace the text of a comment (its id from jira_issue's comments).{ASKS}"),
                json!({"key":key,"commentId":id,"body":text}),
                &["key", "commentId", "body"],
            ),
            tool(
                "jira_delete_comment",
                &format!("Delete a comment of a Jira issue (its id from jira_issue's comments).{ASKS}"),
                json!({"key":key,"commentId":id}),
                &["key", "commentId"],
            ),
            tool(
                "jira_transition_issue",
                &format!("Move a Jira issue to another status with one of its transitions (transitionId from jira_transitions). `fields` fills what the transition's screen asks (e.g. a resolution); `comment` is added with it.{ASKS}"),
                json!({"key":key,"transitionId":id,"fields":fields,"comment":{"type":"string","maxLength":MAX_TEXT}}),
                &["key", "transitionId"],
            ),
            tool(
                "jira_add_worklog",
                &format!("Log work on a Jira issue now: timeSpent in Jira's format (`2h`, `1h 30m`, `45m`), date the day worked (YYYY-MM-DD). Ask the user what they worked on; never invent hours. jira_propose_worklog leaves a draft on the Jira & PRs page instead.{ASKS}"),
                json!({"key":key,"timeSpent":{"type":"string","minLength":2,"maxLength":32},"date":{"type":"string","pattern":"^\\d{4}-\\d{2}-\\d{2}$"},"comment":{"type":"string","maxLength":2000}}),
                &["key", "timeSpent", "date"],
            ),
            tool(
                "jira_delete_worklog",
                &format!("Delete one worklog of a Jira issue (its id from jira_issue_worklogs).{ASKS}"),
                json!({"key":key,"worklogId":id}),
                &["key", "worklogId"],
            ),
            tool(
                "jira_link_issues",
                &format!("Link two Jira issues so that `key` <linkType> `otherKey` reads as Jira shows it on `key`, e.g. key PRJ-5, linkType \"is child of\", otherKey PRJ-1. linkType is a link type's `inward` or `outward` words or its name (jira_link_types lists them). To move an issue under another parent, or change any existing link, give replaceLinkId: the id of the old link from jira_issue's `issuelinks`, deleted once the new link is there. A link that already exists is not made twice.{ASKS}"),
                json!({"key":key,"linkType":{"type":"string","minLength":1,"maxLength":128},"otherKey":key,"replaceLinkId":id}),
                &["key", "linkType", "otherKey"],
            ),
            tool(
                "jira_delete_issue_link",
                &format!("Remove one link between issues (its id from jira_issue's `issuelinks`; `key` is one of the two issues). The issues stay.{ASKS}"),
                json!({"key":key,"linkId":id}),
                &["key", "linkId"],
            ),
        ];
    }
    let repo = |extra: Value| {
        let mut properties = json!({"projectKey":{"type":"string","minLength":1,"maxLength":128},"slug":{"type":"string","minLength":1,"maxLength":128}});
        if let (Some(target), Some(extra)) = (properties.as_object_mut(), extra.as_object()) {
            target.extend(extra.clone());
        }
        properties
    };
    let pr = json!({"type":"integer","minimum":1});
    let version = json!({"type":"integer","minimum":0});
    let reviewers = json!({"type":"array","items":{"type":"string","minLength":1,"maxLength":255},"maxItems":25});
    vec![
        tool(
            "bitbucket_create_pull_request",
            &format!("Open a pull request in one repository, from a branch into another (bitbucket_branches lists them). reviewers are user names.{ASKS}"),
            repo(json!({"title":{"type":"string","minLength":1,"maxLength":255},"description":{"type":"string","maxLength":MAX_TEXT},"fromBranch":{"type":"string","minLength":1,"maxLength":255},"toBranch":{"type":"string","minLength":1,"maxLength":255},"reviewers":reviewers})),
            &["projectKey", "slug", "title", "fromBranch", "toBranch"],
        ),
        tool(
            "bitbucket_update_pull_request",
            &format!("Change a pull request's title, description or reviewers (user names; the list given replaces the reviewers). version is the pull request's `version` from bitbucket_pull_request; a newer one on the server means read it again.{ASKS}"),
            repo(json!({"id":pr,"version":version,"title":{"type":"string","minLength":1,"maxLength":255},"description":{"type":"string","maxLength":MAX_TEXT},"reviewers":reviewers})),
            &["projectKey", "slug", "id", "version"],
        ),
        tool(
            "bitbucket_decline_pull_request",
            &format!("Decline a pull request (version from bitbucket_pull_request). Only when the user asked for it.{ASKS}"),
            repo(json!({"id":pr,"version":version})),
            &["projectKey", "slug", "id", "version"],
        ),
        tool(
            "bitbucket_merge_pull_request",
            &format!("Merge a pull request (version from bitbucket_pull_request), as the repository's merge settings say. Bitbucket refuses while a merge check fails. Only when the user asked for it.{ASKS}"),
            repo(json!({"id":pr,"version":version})),
            &["projectKey", "slug", "id", "version"],
        ),
        tool(
            "bitbucket_add_comment",
            &format!("Comment on a pull request: on the whole, on a file (`path`), on a line of its diff (`path`, `line`, and lineType ADDED/REMOVED/CONTEXT, fileType TO/FROM as bitbucket_pull_request_diff shows) or as a reply (`parentId`).{ASKS}"),
            repo(json!({"id":pr,"text":text,"path":{"type":"string","minLength":1,"maxLength":4096},"line":{"type":"integer","minimum":1},"lineType":{"type":"string","enum":["ADDED","REMOVED","CONTEXT"]},"fileType":{"type":"string","enum":["FROM","TO"]},"parentId":{"type":"integer","minimum":1}})),
            &["projectKey", "slug", "id", "text"],
        ),
        tool(
            "bitbucket_update_comment",
            &format!("Replace the text of a pull request comment (commentId and its version from bitbucket_pull_request_activity).{ASKS}"),
            repo(json!({"id":pr,"commentId":pr,"version":version,"text":text})),
            &["projectKey", "slug", "id", "commentId", "version", "text"],
        ),
        tool(
            "bitbucket_delete_comment",
            &format!("Delete a pull request comment (commentId and its version from bitbucket_pull_request_activity). Bitbucket refuses a comment that has replies.{ASKS}"),
            repo(json!({"id":pr,"commentId":pr,"version":version})),
            &["projectKey", "slug", "id", "commentId", "version"],
        ),
        tool(
            "bitbucket_set_review_status",
            &format!("The user's own verdict on a pull request: APPROVED, NEEDS_WORK, or UNAPPROVED to take it back.{ASKS}"),
            repo(json!({"id":pr,"status":{"type":"string","enum":["APPROVED","NEEDS_WORK","UNAPPROVED"]}})),
            &["projectKey", "slug", "id", "status"],
        ),
    ]
}

/// One change, checked: everything that goes into a path or a body has been validated.
#[derive(Debug, Clone)]
enum Change {
    CreateIssue {
        fields: Value,
    },
    UpdateIssue {
        key: String,
        body: Value,
    },
    DeleteIssue {
        key: String,
        subtasks: bool,
    },
    AddComment {
        key: String,
        body: String,
    },
    UpdateComment {
        key: String,
        id: String,
        body: String,
    },
    DeleteComment {
        key: String,
        id: String,
    },
    Transition {
        key: String,
        body: Value,
    },
    AddWorklog {
        key: String,
        spent: String,
        day: String,
        comment: String,
    },
    DeleteWorklog {
        key: String,
        id: String,
    },
    LinkIssues {
        key: String,
        link_type: String,
        other: String,
        replace: Option<String>,
    },
    DeleteIssueLink {
        key: String,
        id: String,
    },
    CreatePullRequest {
        repo: Repo,
        new: NewPullRequest,
    },
    UpdatePullRequest {
        repo: Repo,
        id: u64,
        version: u64,
        title: Option<String>,
        description: Option<String>,
        reviewers: Option<Vec<String>>,
    },
    DeclinePullRequest {
        repo: Repo,
        id: u64,
        version: u64,
    },
    MergePullRequest {
        repo: Repo,
        id: u64,
        version: u64,
    },
    AddPullRequestComment {
        repo: Repo,
        id: u64,
        text: String,
        anchor: Option<Anchor>,
        parent: Option<u64>,
    },
    UpdatePullRequestComment {
        repo: Repo,
        id: u64,
        comment: u64,
        version: u64,
        text: String,
    },
    DeletePullRequestComment {
        repo: Repo,
        id: u64,
        comment: u64,
        version: u64,
    },
    SetReviewStatus {
        repo: Repo,
        id: u64,
        status: String,
    },
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

/// A long text the server takes as it is, within [`MAX_TEXT`].
fn long_text(args: &Value, key: &str) -> Result<String, String> {
    let value = text(args, key)?;
    if value.len() > MAX_TEXT {
        return Err(format!("{key} is too long."));
    }
    Ok(value.to_owned())
}

fn optional_long_text(args: &Value, key: &str) -> Result<Option<String>, String> {
    match &args[key] {
        Value::Null => Ok(None),
        Value::String(value) if value.len() <= MAX_TEXT => Ok(Some(value.trim().to_owned())),
        Value::String(_) => Err(format!("{key} is too long.")),
        _ => Err(format!("{key} must be text.")),
    }
}

fn issue_key(args: &Value) -> Result<String, String> {
    jira::issue_key(text(args, "key")?)
        .map(str::to_owned)
        .ok_or_else(|| "Not an issue key.".to_owned())
}

/// A Jira id (a comment's, a worklog's, a transition's): digits, as text or as a number.
fn numeric_id(args: &Value, key: &str) -> Result<String, String> {
    let id = match &args[key] {
        Value::Number(number) => number.as_u64().map(|n| n.to_string()),
        Value::String(value) => Some(value.trim().to_owned()),
        _ => None,
    }
    .filter(|id| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()))
    .ok_or_else(|| format!("{key} must be a number."))?;
    Ok(id)
}

fn positive(args: &Value, key: &str) -> Result<u64, String> {
    args[key]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("{key} must be a positive number."))
}

/// A pull request's or a comment's `version`, which may be 0.
fn version(args: &Value) -> Result<u64, String> {
    args["version"]
        .as_u64()
        .ok_or_else(|| "version must be the number Bitbucket gave.".to_owned())
}

/// A field set the model wrote in Jira's REST shape: an object within [`MAX_TEXT`].
fn object(args: &Value, key: &str) -> Result<Option<Map<String, Value>>, String> {
    match &args[key] {
        Value::Null => Ok(None),
        Value::Object(map) if Value::Object(map.clone()).to_string().len() <= MAX_TEXT => {
            Ok(Some(map.clone()))
        }
        Value::Object(_) => Err(format!("{key} is too large.")),
        _ => Err(format!("{key} must be an object.")),
    }
}

fn project_key(args: &Value) -> Result<String, String> {
    let key = text(args, "projectKey")?;
    (key.len() <= 64 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then(|| key.to_owned())
        .ok_or_else(|| "Not a project key.".to_owned())
}

fn repo(args: &Value) -> Result<Repo, String> {
    Repo::new(text(args, "projectKey")?, text(args, "slug")?)
}

fn reviewers(args: &Value) -> Result<Option<Vec<String>>, String> {
    match &args["reviewers"] {
        Value::Null => Ok(None),
        Value::Array(names) if names.len() <= 25 => names
            .iter()
            .map(|name| {
                name.as_str()
                    .map(str::trim)
                    .filter(|name| !name.is_empty() && name.len() <= 255)
                    .map(str::to_owned)
                    .ok_or_else(|| "reviewers are user names.".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        _ => Err("reviewers must be a list of at most 25 user names.".into()),
    }
}

fn parse(name: &str, args: &Value) -> Result<Change, String> {
    Ok(match name {
        "jira_create_issue" => {
            let mut fields = object(args, "fields")?.unwrap_or_default();
            let kind = text(args, "issueType")?;
            if kind.len() > 128 {
                return Err("issueType is too long.".into());
            }
            let summary = text(args, "summary")?;
            if summary.len() > 255 {
                return Err("summary is too long.".into());
            }
            fields.insert("project".into(), json!({"key": project_key(args)?}));
            fields.insert(
                "issuetype".into(),
                if kind.bytes().all(|b| b.is_ascii_digit()) {
                    json!({"id": kind})
                } else {
                    json!({"name": kind})
                },
            );
            fields.insert("summary".into(), json!(summary));
            if let Some(description) = optional_long_text(args, "description")? {
                fields.insert("description".into(), json!(description));
            }
            Change::CreateIssue {
                fields: Value::Object(fields),
            }
        }
        "jira_update_issue" => {
            let key = issue_key(args)?;
            let mut fields = object(args, "fields")?.unwrap_or_default();
            if !args["summary"].is_null() {
                let summary = text(args, "summary")?;
                if summary.len() > 255 {
                    return Err("summary is too long.".into());
                }
                fields.insert("summary".into(), json!(summary));
            }
            if let Some(description) = optional_long_text(args, "description")? {
                fields.insert("description".into(), json!(description));
            }
            let update = object(args, "update")?;
            if fields.is_empty() && update.as_ref().is_none_or(Map::is_empty) {
                return Err("Name at least one field to change.".into());
            }
            let mut body = json!({});
            if !fields.is_empty() {
                body["fields"] = Value::Object(fields);
            }
            if let Some(update) = update.filter(|update| !update.is_empty()) {
                body["update"] = Value::Object(update);
            }
            Change::UpdateIssue { key, body }
        }
        "jira_delete_issue" => Change::DeleteIssue {
            key: issue_key(args)?,
            subtasks: match &args["deleteSubtasks"] {
                Value::Null => false,
                Value::Bool(value) => *value,
                _ => return Err("deleteSubtasks must be true or false.".into()),
            },
        },
        "jira_add_comment" => Change::AddComment {
            key: issue_key(args)?,
            body: long_text(args, "body")?,
        },
        "jira_update_comment" => Change::UpdateComment {
            key: issue_key(args)?,
            id: numeric_id(args, "commentId")?,
            body: long_text(args, "body")?,
        },
        "jira_delete_comment" => Change::DeleteComment {
            key: issue_key(args)?,
            id: numeric_id(args, "commentId")?,
        },
        "jira_transition_issue" => {
            let key = issue_key(args)?;
            let mut body = json!({"transition":{"id": numeric_id(args, "transitionId")?}});
            if let Some(fields) = object(args, "fields")?.filter(|fields| !fields.is_empty()) {
                body["fields"] = Value::Object(fields);
            }
            if let Some(comment) =
                optional_long_text(args, "comment")?.filter(|comment| !comment.is_empty())
            {
                body["update"] = json!({"comment":[{"add":{"body": comment}}]});
            }
            Change::Transition { key, body }
        }
        "jira_add_worklog" => Change::AddWorklog {
            key: issue_key(args)?,
            spent: jira::time_spent(text(args, "timeSpent")?).ok_or(jira::TIME_SPENT_FORMAT)?,
            day: jira::worklog_date(text(args, "date")?)
                .ok_or("date must be YYYY-MM-DD")?
                .to_owned(),
            comment: args["comment"].as_str().unwrap_or("").trim().to_owned(),
        },
        "jira_delete_worklog" => Change::DeleteWorklog {
            key: issue_key(args)?,
            id: numeric_id(args, "worklogId")?,
        },
        "jira_link_issues" => {
            let key = issue_key(args)?;
            let other = jira::issue_key(text(args, "otherKey")?)
                .ok_or("otherKey is not an issue key.")?
                .to_owned();
            if other.eq_ignore_ascii_case(&key) {
                return Err("An issue is not linked to itself.".into());
            }
            let link_type = text(args, "linkType")?;
            if link_type.len() > 128 {
                return Err("linkType is too long.".into());
            }
            Change::LinkIssues {
                key,
                link_type: link_type.to_owned(),
                other,
                replace: match &args["replaceLinkId"] {
                    Value::Null => None,
                    _ => Some(numeric_id(args, "replaceLinkId")?),
                },
            }
        }
        "jira_delete_issue_link" => Change::DeleteIssueLink {
            key: issue_key(args)?,
            id: numeric_id(args, "linkId")?,
        },
        "bitbucket_create_pull_request" => {
            let new = NewPullRequest {
                title: text(args, "title")?.to_owned(),
                description: optional_long_text(args, "description")?.unwrap_or_default(),
                from_branch: bitbucket::branch_name(text(args, "fromBranch")?)
                    .ok_or("Not a branch name.")?
                    .to_owned(),
                to_branch: bitbucket::branch_name(text(args, "toBranch")?)
                    .ok_or("Not a branch name.")?
                    .to_owned(),
                reviewers: reviewers(args)?.unwrap_or_default(),
            };
            if new.title.len() > 255 {
                return Err("A pull request needs a title of at most 255 characters.".into());
            }
            if new.from_branch == new.to_branch {
                return Err("The pull request's branch and its target are the same.".into());
            }
            Change::CreatePullRequest {
                repo: repo(args)?,
                new,
            }
        }
        "bitbucket_update_pull_request" => {
            let title = match &args["title"] {
                Value::Null => None,
                _ => {
                    let title = text(args, "title")?;
                    if title.len() > 255 {
                        return Err("title is too long.".into());
                    }
                    Some(title.to_owned())
                }
            };
            let description = optional_long_text(args, "description")?;
            let reviewers = reviewers(args)?;
            if title.is_none() && description.is_none() && reviewers.is_none() {
                return Err("Name the title, the description or the reviewers to change.".into());
            }
            Change::UpdatePullRequest {
                repo: repo(args)?,
                id: positive(args, "id")?,
                version: version(args)?,
                title,
                description,
                reviewers,
            }
        }
        "bitbucket_decline_pull_request" => Change::DeclinePullRequest {
            repo: repo(args)?,
            id: positive(args, "id")?,
            version: version(args)?,
        },
        "bitbucket_merge_pull_request" => Change::MergePullRequest {
            repo: repo(args)?,
            id: positive(args, "id")?,
            version: version(args)?,
        },
        "bitbucket_add_comment" => {
            let parent = match &args["parentId"] {
                Value::Null => None,
                _ => Some(positive(args, "parentId")?),
            };
            let anchor = match &args["path"] {
                Value::Null if args["line"].is_null() => None,
                Value::Null => return Err("A comment on a line needs its path.".into()),
                _ => Some(Anchor::parse(&json!({
                    "path": args["path"],
                    "line": args["line"],
                    "lineType": args["lineType"],
                    "fileType": args["fileType"],
                }))?),
            };
            if parent.is_some() && anchor.is_some() {
                return Err(
                    "A reply sits under its parent: give parentId or a path, not both.".into(),
                );
            }
            Change::AddPullRequestComment {
                repo: repo(args)?,
                id: positive(args, "id")?,
                text: long_text(args, "text")?,
                anchor,
                parent,
            }
        }
        "bitbucket_update_comment" => Change::UpdatePullRequestComment {
            repo: repo(args)?,
            id: positive(args, "id")?,
            comment: positive(args, "commentId")?,
            version: version(args)?,
            text: long_text(args, "text")?,
        },
        "bitbucket_delete_comment" => Change::DeletePullRequestComment {
            repo: repo(args)?,
            id: positive(args, "id")?,
            comment: positive(args, "commentId")?,
            version: version(args)?,
        },
        "bitbucket_set_review_status" => {
            let status = text(args, "status")?;
            if !matches!(status, "APPROVED" | "NEEDS_WORK" | "UNAPPROVED") {
                return Err("status must be APPROVED, NEEDS_WORK or UNAPPROVED".into());
            }
            Change::SetReviewStatus {
                repo: repo(args)?,
                id: positive(args, "id")?,
                status: status.to_owned(),
            }
        }
        _ => return Err(format!("Unknown tool: {name}")),
    })
}

impl Change {
    /// What the card says it does: the kind of change and what it is done to.
    fn operation(&self) -> &'static str {
        match self {
            Change::CreateIssue { .. }
            | Change::AddComment { .. }
            | Change::AddWorklog { .. }
            | Change::CreatePullRequest { .. }
            | Change::AddPullRequestComment { .. }
            | Change::LinkIssues { replace: None, .. } => "create",
            Change::LinkIssues { .. } => "update",
            Change::UpdateIssue { .. }
            | Change::UpdateComment { .. }
            | Change::UpdatePullRequest { .. }
            | Change::UpdatePullRequestComment { .. } => "update",
            Change::DeleteIssue { .. }
            | Change::DeleteComment { .. }
            | Change::DeleteWorklog { .. }
            | Change::DeleteIssueLink { .. }
            | Change::DeletePullRequestComment { .. } => "delete",
            Change::Transition { .. } => "transition",
            Change::DeclinePullRequest { .. } => "decline",
            Change::MergePullRequest { .. } => "merge",
            Change::SetReviewStatus { .. } => "review",
        }
    }

    fn target(&self) -> String {
        let pr = |repo: &Repo, id: &u64| format!("{}/{} #{id}", repo.project_key, repo.slug);
        match self {
            Change::CreateIssue { fields } => fields["project"]["key"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            Change::UpdateIssue { key, .. }
            | Change::DeleteIssue { key, .. }
            | Change::AddComment { key, .. }
            | Change::Transition { key, .. }
            | Change::AddWorklog { key, .. } => key.clone(),
            Change::UpdateComment { key, id, .. } | Change::DeleteComment { key, id } => {
                format!("{key} · comment {id}")
            }
            Change::DeleteWorklog { key, id } => format!("{key} · worklog {id}"),
            Change::LinkIssues {
                key,
                link_type,
                other,
                replace,
            } => match replace {
                Some(id) => format!("{key} {link_type} {other} · replaces link {id}"),
                None => format!("{key} {link_type} {other}"),
            },
            Change::DeleteIssueLink { key, id } => format!("{key} · link {id}"),
            Change::CreatePullRequest { repo, new } => format!(
                "{}/{} · {} → {}",
                repo.project_key, repo.slug, new.from_branch, new.to_branch
            ),
            Change::UpdatePullRequest { repo, id, .. }
            | Change::DeclinePullRequest { repo, id, .. }
            | Change::MergePullRequest { repo, id, .. }
            | Change::AddPullRequestComment { repo, id, .. }
            | Change::SetReviewStatus { repo, id, .. } => pr(repo, id),
            Change::UpdatePullRequestComment {
                repo, id, comment, ..
            }
            | Change::DeletePullRequestComment {
                repo, id, comment, ..
            } => format!("{} · comment {comment}", pr(repo, id)),
        }
    }
}

/// The card's preview of one change, or why the call is refused before anything is asked. The
/// arguments are the model's as it sent them; nothing is requested from the server here.
pub(super) fn preview(server: &Server, name: &str, args: &Value) -> Result<Value, String> {
    let change = parse(name, args)?;
    let host = url::Url::parse(&server.base)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| server.base.clone());
    Ok(json!({
        "tool": "atlassian",
        "action": name,
        "product": server.product.name(),
        "server": host,
        "operation": change.operation(),
        "target": change.target(),
        "everyTime": asks_every_time(name, args),
        "arguments": args,
    }))
}

/// What a write answered: the server's own JSON, or `done` for an empty answer (204).
fn answered(body: Value) -> Value {
    if body.is_null() {
        json!({"status":"done"})
    } else {
        body
    }
}

/// Make one approved change.
pub(super) async fn run(server: &Server, name: &str, args: &Value) -> Result<Value, String> {
    let change = parse(name, args)?;
    let issue = |key: &str| format!("/rest/api/2/issue/{key}");
    let body = match change {
        Change::CreateIssue { fields } => {
            client::post(server, "/rest/api/2/issue", &json!({"fields": fields}))
                .await?
                .body
        }
        Change::UpdateIssue { key, body } => client::put(server, &issue(&key), &body).await?.body,
        Change::DeleteIssue { key, subtasks } => {
            client::delete(
                server,
                &format!("{}?deleteSubtasks={subtasks}", issue(&key)),
            )
            .await?
            .body
        }
        Change::AddComment { key, body } => {
            client::post(
                server,
                &format!("{}/comment", issue(&key)),
                &json!({"body": body}),
            )
            .await?
            .body
        }
        Change::UpdateComment { key, id, body } => {
            client::put(
                server,
                &format!("{}/comment/{id}", issue(&key)),
                &json!({"body": body}),
            )
            .await?
            .body
        }
        Change::DeleteComment { key, id } => {
            client::delete(server, &format!("{}/comment/{id}", issue(&key)))
                .await?
                .body
        }
        Change::Transition { key, body } => {
            client::post(server, &format!("{}/transitions", issue(&key)), &body)
                .await?
                .body
        }
        Change::AddWorklog {
            key,
            spent,
            day,
            comment,
        } => jira::add_worklog(server, &key, &spent, &day, &comment).await?,
        Change::DeleteWorklog { key, id } => {
            client::delete(server, &format!("{}/worklog/{id}", issue(&key)))
                .await?
                .body
        }
        Change::LinkIssues {
            key,
            link_type,
            other,
            replace,
        } => link_issues(server, &key, &link_type, &other, replace.as_deref()).await?,
        Change::DeleteIssueLink { key, id } => {
            // Only a link of the issue named: an id from another issue is refused, not deleted.
            let link = client::get(server, &format!("/rest/api/2/issueLink/{id}"))
                .await?
                .body;
            let of = |side: &str| link[side]["key"].as_str().unwrap_or_default().to_owned();
            if !of("inwardIssue").eq_ignore_ascii_case(&key)
                && !of("outwardIssue").eq_ignore_ascii_case(&key)
            {
                return Err(format!(
                    "Link {id} is not a link of {key}. Read the issue's `issuelinks` with jira_issue."
                ));
            }
            client::delete(server, &format!("/rest/api/2/issueLink/{id}"))
                .await?
                .body
        }
        Change::CreatePullRequest { repo, new } => {
            bitbucket::create_pull_request(server, &repo, &new).await?
        }
        Change::UpdatePullRequest {
            repo,
            id,
            version,
            title,
            description,
            reviewers,
        } => {
            // Bitbucket replaces what the body names, so the rest is sent as it is now.
            let current = bitbucket::pull_request(server, &repo, id).await?;
            if current["version"].as_u64() != Some(version) {
                return Err(format!(
                    "The pull request changed since it was read (version {} now). Read it again with bitbucket_pull_request.",
                    current["version"]
                ));
            }
            let reviewers: Vec<Value> = match reviewers {
                Some(names) => names
                    .iter()
                    .map(|name| json!({"user":{"name":name}}))
                    .collect(),
                None => current["reviewers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|reviewer| reviewer["user"]["name"].as_str())
                    .map(|name| json!({"user":{"name":name}}))
                    .collect(),
            };
            let body = json!({
                "version": version,
                "title": title.unwrap_or_else(|| current["title"].as_str().unwrap_or_default().to_owned()),
                "description": description.unwrap_or_else(|| current["description"].as_str().unwrap_or_default().to_owned()),
                "reviewers": reviewers,
            });
            client::put(server, &pull_request_path(&repo, id), &body)
                .await?
                .body
        }
        Change::DeclinePullRequest { repo, id, version } => {
            client::post(
                server,
                &format!("{}/decline?version={version}", pull_request_path(&repo, id)),
                &json!({}),
            )
            .await?
            .body
        }
        Change::MergePullRequest { repo, id, version } => {
            bitbucket::merge(server, &repo, id, version).await?
        }
        Change::AddPullRequestComment {
            repo,
            id,
            text,
            anchor,
            parent,
        } => bitbucket::comment(server, &repo, id, &text, anchor.as_ref(), parent).await?,
        Change::UpdatePullRequestComment {
            repo,
            id,
            comment,
            version,
            text,
        } => {
            client::put(
                server,
                &format!("{}/comments/{comment}", pull_request_path(&repo, id)),
                &json!({"text": text, "version": version}),
            )
            .await?
            .body
        }
        Change::DeletePullRequestComment {
            repo,
            id,
            comment,
            version,
        } => {
            client::delete(
                server,
                &format!(
                    "{}/comments/{comment}?version={version}",
                    pull_request_path(&repo, id)
                ),
            )
            .await?
            .body
        }
        Change::SetReviewStatus { repo, id, status } => {
            bitbucket::set_status(server, &repo, id, &status).await?
        }
    };
    Ok(answered(body))
}

/// Which side of a link type its words name, read from `key`: `Outward` when `key` is the link's
/// source (Jira shows the type's `outward` words on it), `Inward` when it is the target, `Either`
/// when both sides read the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Outward,
    Inward,
    Either,
}

/// The link type `words` names among Jira's link types, and the side `key` is on.
fn link_type_of(types: &Value, words: &str) -> Result<(Value, Side), String> {
    let list = types["issueLinkTypes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let same = |value: &Value| {
        value
            .as_str()
            .is_some_and(|text| text.trim().eq_ignore_ascii_case(words.trim()))
    };
    let found = list
        .iter()
        .find(|kind| same(&kind["outward"]) || same(&kind["inward"]))
        .or_else(|| list.iter().find(|kind| same(&kind["name"])));
    let Some(kind) = found else {
        let known: Vec<String> = list
            .iter()
            .map(|kind| {
                format!(
                    "{} ({} / {})",
                    kind["name"].as_str().unwrap_or_default(),
                    kind["outward"].as_str().unwrap_or_default(),
                    kind["inward"].as_str().unwrap_or_default()
                )
            })
            .collect();
        return Err(format!(
            "No link type reads \"{words}\" on this server. Its link types: {}.",
            known.join("; ")
        ));
    };
    let side = match (same(&kind["outward"]), same(&kind["inward"])) {
        (true, true) => Side::Either,
        (false, true) => Side::Inward,
        _ if kind["outward"] == kind["inward"] => Side::Either,
        _ => Side::Outward,
    };
    Ok((kind.clone(), side))
}

/// The links of one type between `key` and `other`, as Jira lists them on `key`: `outwardIssue`
/// on a link `key` is the source of, `inwardIssue` on one it is the target of.
fn links_to(issue: &Value, type_id: &Value, other: &str) -> Vec<(Value, Side)> {
    issue["fields"]["issuelinks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|link| link["type"]["id"] == *type_id)
        .filter_map(|link| {
            let is = |side: &str| {
                link[side]["key"]
                    .as_str()
                    .is_some_and(|key| key.eq_ignore_ascii_case(other))
            };
            if is("outwardIssue") {
                Some((link.clone(), Side::Outward))
            } else if is("inwardIssue") {
                Some((link.clone(), Side::Inward))
            } else {
                None
            }
        })
        .collect()
}

/// The link of `issue` that reads as `side` towards `other`.
fn wanted_link(issue: &Value, type_id: &Value, other: &str, side: Side) -> Option<Value> {
    links_to(issue, type_id, other)
        .into_iter()
        .find(|(_, found)| side == Side::Either || *found == side)
        .map(|(link, _)| link)
}

async fn post_link(
    server: &Server,
    type_id: &Value,
    source: &str,
    target: &str,
) -> Result<(), String> {
    let body = json!({
        "type": {"id": type_id},
        "inwardIssue": {"key": source},
        "outwardIssue": {"key": target},
    });
    client::post(server, "/rest/api/2/issueLink", &body).await?;
    Ok(())
}

/// Make the link `key` <words> `other` and, once it is there, delete the link it replaces. The
/// link answered is read back from the issue, so it is the one Jira shows; a link Jira made the
/// other way round is taken back and made again with the sides swapped.
async fn link_issues(
    server: &Server,
    key: &str,
    words: &str,
    other: &str,
    replace: Option<&str>,
) -> Result<Value, String> {
    let types = client::get(server, "/rest/api/2/issueLinkType").await?.body;
    let (kind, side) = link_type_of(&types, words)?;
    let type_id = kind["id"].clone();
    let issue_path = format!("/rest/api/2/issue/{key}?fields=issuelinks");
    let before = client::get(server, &issue_path).await?.body;
    let had: Vec<Value> = links_to(&before, &type_id, other)
        .into_iter()
        .map(|(link, _)| link["id"].clone())
        .collect();
    let made = wanted_link(&before, &type_id, other, side).is_none();
    let link = match wanted_link(&before, &type_id, other, side) {
        Some(link) => link,
        None => {
            // The source of a link is the issue Jira shows the `outward` words on.
            let (source, target) = if side == Side::Inward {
                (other, key)
            } else {
                (key, other)
            };
            post_link(server, &type_id, source, target).await?;
            let after = client::get(server, &issue_path).await?.body;
            match wanted_link(&after, &type_id, other, side) {
                Some(link) => link,
                None => {
                    // Jira took the sides the other way round: take that link back and swap them.
                    let reversed = links_to(&after, &type_id, other)
                        .into_iter()
                        .map(|(link, _)| link)
                        .find(|link| !had.contains(&link["id"]));
                    let Some(id) = reversed.as_ref().and_then(|link| link["id"].as_str()) else {
                        return Err(format!(
                            "Jira took the link but {key} does not list it. Read {key} with jira_issue."
                        ));
                    };
                    client::delete(server, &format!("/rest/api/2/issueLink/{id}")).await?;
                    post_link(server, &type_id, target, source).await?;
                    let again = client::get(server, &issue_path).await?.body;
                    wanted_link(&again, &type_id, other, side).ok_or_else(|| {
                        format!("Jira took the link but {key} does not list it as \"{words}\" {other}. Read {key} with jira_issue.")
                    })?
                }
            }
        }
    };
    let mut answer = json!({
        "status": if made { "linked" } else { "already linked" },
        "link": link,
    });
    if let Some(old) = replace.filter(|old| link["id"].as_str() != Some(*old)) {
        let listed = before["fields"]["issuelinks"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|each| each["id"].as_str() == Some(old));
        answer["replaced"] = if !listed {
            json!({"id": old, "error": format!(
                "Link {old} is not a link of {key}, so it was left as it is; the new link is there."
            )})
        } else {
            match client::delete(server, &format!("/rest/api/2/issueLink/{old}")).await {
                Ok(_) => json!({"id": old, "status": "deleted"}),
                Err(error) => json!({"id": old, "error": format!(
                    "The new link is there, but the old one could not be deleted: {error}"
                )}),
            }
        };
    }
    Ok(answer)
}

#[cfg(test)]
pub(super) fn test_link_side(types: &Value, words: &str) -> Result<&'static str, String> {
    link_type_of(types, words).map(|(_, side)| match side {
        Side::Outward => "outward",
        Side::Inward => "inward",
        Side::Either => "either",
    })
}

fn pull_request_path(repo: &Repo, id: u64) -> String {
    format!(
        "/rest/api/1.0/projects/{}/repos/{}/pull-requests/{id}",
        bitbucket::segment(&repo.project_key),
        bitbucket::segment(&repo.slug)
    )
}

/// The product a change tool works on.
pub(super) fn product_of(name: &str) -> Product {
    if name.starts_with("jira_") {
        Product::Jira
    } else {
        Product::Bitbucket
    }
}
