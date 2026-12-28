//! The Bitbucket Data Center requests of the board, each through the documented REST API
//! (`/rest/api/1.0`), each answer the server's own JSON as it came.
//!
//! * my pull requests: `GET /dashboard/pull-requests?role=REVIEWER|AUTHOR&state=OPEN`
//! * a branch's pull requests: `GET /projects/{p}/repos/{r}/pull-requests?at=refs/heads/{b}&direction=OUTGOING&state=ALL`
//! * open one: `POST /projects/{p}/repos/{r}/pull-requests`
//! * one pull request, its diff, changes and activities: `GET .../pull-requests/{id}[/diff|/changes|/activities]`
//! * whether it can be merged: `GET .../pull-requests/{id}/merge`
//! * a comment: `POST .../pull-requests/{id}/comments`
//! * a verdict: `PUT .../pull-requests/{id}/participants/{userSlug}` (`APPROVED`, `NEEDS_WORK`, `UNAPPROVED`)
//! * the default branch, branches and users: `GET .../default-branch` (`.../branches/default` on a
//!   server before 7.5), `GET .../branches`, `GET /users`

use super::client::{self, query_value};
use super::Server;
use serde_json::{json, Value};

/// One page of a list. Bitbucket's own default is 25.
pub const PAGE: u64 = 50;
/// Context lines around a change in a diff the page draws. Bitbucket's own default.
const CONTEXT_LINES: u64 = 10;
const MAX_TEXT: usize = 32 * 1024;

/// A repository on the server: its project key (`PRJ`, or `~user` for a personal project) and slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub project_key: String,
    pub slug: String,
}

impl Repo {
    /// Checked before either part goes into a path: a key or slug is letters, digits, `.`, `-`,
    /// `_`, and a leading `~` on a personal project's key.
    pub fn new(project_key: &str, slug: &str) -> Result<Self, String> {
        let key = project_key.trim();
        let slug = slug.trim();
        let part_ok = |text: &str| {
            !text.is_empty()
                && text.len() <= 128
                && text != "."
                && text != ".."
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        if !part_ok(key.strip_prefix('~').unwrap_or(key)) || !part_ok(slug) {
            return Err("Not a Bitbucket repository.".into());
        }
        Ok(Self {
            project_key: key.to_owned(),
            slug: slug.to_owned(),
        })
    }

    fn base(&self) -> String {
        format!(
            "/rest/api/1.0/projects/{}/repos/{}",
            segment(&self.project_key),
            segment(&self.slug)
        )
    }
}

/// One percent-encoded path segment (a personal project is `~user`).
pub fn segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A branch name as git allows one, loosely: no control character, space, `..`, or the characters
/// git itself refuses. It goes into a query value or a JSON body, never into a path.
pub fn branch_name(text: &str) -> Option<&str> {
    let name = text.trim();
    let name = name.strip_prefix("refs/heads/").unwrap_or(name);
    let ok = !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('-')
        && !name.starts_with('/')
        && !name.ends_with('/')
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && name.chars().all(|c| {
            !c.is_control() && !matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        });
    ok.then_some(name)
}

fn role(text: &str) -> Result<&'static str, String> {
    match text {
        "REVIEWER" => Ok("REVIEWER"),
        "AUTHOR" => Ok("AUTHOR"),
        "PARTICIPANT" => Ok("PARTICIPANT"),
        _ => Err("role must be REVIEWER, AUTHOR or PARTICIPANT".into()),
    }
}

/// The token user's open pull requests in one role, across every repository.
pub async fn dashboard(server: &Server, role_name: &str, start: u64) -> Result<Value, String> {
    let role = role(role_name)?;
    let path = format!(
        "/rest/api/1.0/dashboard/pull-requests?role={role}&state=OPEN&order=NEWEST&start={start}&limit={PAGE}"
    );
    Ok(client::get(server, &path).await?.body)
}

/// Every pull request out of a branch, open or not, the newest first.
pub async fn branch_pull_requests(
    server: &Server,
    repo: &Repo,
    branch: &str,
) -> Result<Value, String> {
    let branch = branch_name(branch).ok_or("Not a branch name.")?;
    let path = format!(
        "{}/pull-requests?at={}&direction=OUTGOING&state=ALL&order=NEWEST&limit={PAGE}",
        repo.base(),
        query_value(&format!("refs/heads/{branch}"))
    );
    Ok(client::get(server, &path).await?.body)
}

/// The repository's default branch (`{"id":"refs/heads/main","displayId":"main",...}`).
pub async fn default_branch(server: &Server, repo: &Repo) -> Result<Value, String> {
    match client::get(server, &format!("{}/default-branch", repo.base())).await {
        Ok(reply) => Ok(reply.body),
        // A server before 7.5 has only the older address.
        Err(_) => Ok(
            client::get(server, &format!("{}/branches/default", repo.base()))
                .await?
                .body,
        ),
    }
}

/// The repository's branches, narrowed by a typed text.
pub async fn branches(server: &Server, repo: &Repo, filter: Option<&str>) -> Result<Value, String> {
    let mut path = format!("{}/branches?orderBy=MODIFICATION&limit={PAGE}", repo.base());
    if let Some(filter) = filter.map(str::trim).filter(|text| !text.is_empty()) {
        path.push_str(&format!("&filterText={}", query_value(filter)));
    }
    Ok(client::get(server, &path).await?.body)
}

/// Users by a typed text, for the reviewers of a new pull request.
pub async fn users(server: &Server, filter: &str) -> Result<Value, String> {
    let path = format!(
        "/rest/api/1.0/users?filter={}&limit=25",
        query_value(filter.trim())
    );
    Ok(client::get(server, &path).await?.body)
}

/// The name of the user the token belongs to, from the `X-AUSERNAME` header of one small answer;
/// none from a server that does not send it.
pub async fn token_user_name(server: &Server) -> Result<Option<String>, String> {
    Ok(
        client::get(server, "/rest/api/1.0/dashboard/pull-requests?limit=1")
            .await?
            .user_name,
    )
}

/// The user the token belongs to, as the server lists them (`name`, `slug`, `displayName`).
/// Bitbucket names the user in its `X-AUSERNAME` answer header; a server that does not send it
/// leaves the user unknown, which is an error for what needs one (a verdict).
pub async fn whoami(server: &Server) -> Result<Value, String> {
    let name = token_user_name(server)
        .await?
        .ok_or("Bitbucket did not say which user the token belongs to.")?;
    let found = users(server, &name).await?;
    found["values"]
        .as_array()
        .and_then(|values| {
            values.iter().find(|entry| {
                entry["name"]
                    .as_str()
                    .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&name))
            })
        })
        .cloned()
        .ok_or_else(|| "Bitbucket does not list the token's user.".to_owned())
}

/// What a new pull request is made of.
#[derive(Debug, Clone)]
pub struct NewPullRequest {
    pub title: String,
    pub description: String,
    pub from_branch: String,
    pub to_branch: String,
    /// User names (`name`, not the display name).
    pub reviewers: Vec<String>,
}

/// Open a pull request inside one repository, from a branch into another.
pub async fn create_pull_request(
    server: &Server,
    repo: &Repo,
    new: &NewPullRequest,
) -> Result<Value, String> {
    let title = new.title.trim();
    if title.is_empty() || title.len() > 255 {
        return Err("A pull request needs a title of at most 255 characters.".into());
    }
    if new.description.len() > MAX_TEXT {
        return Err("The description is too long.".into());
    }
    let from = branch_name(&new.from_branch).ok_or("Not a branch name.")?;
    let to = branch_name(&new.to_branch).ok_or("Not a branch name.")?;
    if from == to {
        return Err("The pull request's branch and its target are the same.".into());
    }
    let repository = json!({"slug":repo.slug,"project":{"key":repo.project_key}});
    let reviewers: Vec<Value> = new
        .reviewers
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(|name| json!({"user":{"name":name}}))
        .collect();
    let body = json!({
        "title": title,
        "description": new.description,
        "fromRef": {"id": format!("refs/heads/{from}"), "repository": repository},
        "toRef": {"id": format!("refs/heads/{to}"), "repository": repository},
        "reviewers": reviewers,
    });
    Ok(
        client::post(server, &format!("{}/pull-requests", repo.base()), &body)
            .await?
            .body,
    )
}

fn pull_request_base(repo: &Repo, id: u64) -> Result<String, String> {
    if id == 0 {
        return Err("Not a pull request id.".into());
    }
    Ok(format!("{}/pull-requests/{id}", repo.base()))
}

pub async fn pull_request(server: &Server, repo: &Repo, id: u64) -> Result<Value, String> {
    Ok(pull_request_seen_by(server, repo, id).await?.0)
}

/// [`pull_request`] and the name of the user the token belongs to, as Bitbucket names them in the
/// answer's `X-AUSERNAME` header (none from a server that does not send it), so the page can say
/// which reviewer is the user without asking again.
pub async fn pull_request_seen_by(
    server: &Server,
    repo: &Repo,
    id: u64,
) -> Result<(Value, Option<String>), String> {
    let answer = client::get(server, &pull_request_base(repo, id)?).await?;
    Ok((answer.body, answer.user_name))
}

/// The pull request's diff as Bitbucket structures it (`diffs[].hunks[].segments[].lines[]`).
pub async fn diff(server: &Server, repo: &Repo, id: u64) -> Result<Value, String> {
    let path = format!(
        "{}/diff?contextLines={CONTEXT_LINES}&withComments=false",
        pull_request_base(repo, id)?
    );
    Ok(client::get(server, &path).await?.body)
}

/// Bitbucket's own answer to "can this pull request be merged now":
/// `{ canMerge, conflicted, outcome, vetoes: [{ summaryMessage, detailedMessage }] }`. A veto is a
/// merge check of the repository that the pull request does not pass yet.
pub async fn merge_check(server: &Server, repo: &Repo, id: u64) -> Result<Value, String> {
    let path = format!("{}/merge", pull_request_base(repo, id)?);
    Ok(client::get(server, &path).await?.body)
}

/// A commit id as Bitbucket names one: 7 to 64 hex digits. It goes into a path.
pub fn commit_id(text: &str) -> Option<&str> {
    let id = text.trim();
    (id.len() >= 7 && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
}

/// What the build servers reported for one commit, as Bitbucket keeps it: a page of
/// `{ state: SUCCESSFUL | FAILED | INPROGRESS, key, name, url, description, dateAdded }`, the
/// latest of each build key. The address every Bitbucket Server and Data Center release answers.
pub async fn builds(server: &Server, commit: &str) -> Result<Value, String> {
    let commit = commit_id(commit).ok_or("Not a commit id.")?;
    let path = format!("/rest/build-status/1.0/commits/{commit}?limit={PAGE}");
    Ok(client::get(server, &path).await?.body)
}

/// The builds of the commit a pull request's branch is at: `Null` when Bitbucket names no commit.
pub async fn pull_request_builds(server: &Server, pull_request: &Value) -> Result<Value, String> {
    match pull_request["fromRef"]["latestCommit"].as_str() {
        Some(commit) => builds(server, commit).await,
        None => Ok(Value::Null),
    }
}

/// The pull request's commits, newest first: a page of `{ id, displayId, message, author }`.
pub async fn pull_request_commits(server: &Server, repo: &Repo, id: u64) -> Result<Value, String> {
    let path = format!(
        "{}/commits?withCounts=false&limit={PAGE}",
        pull_request_base(repo, id)?
    );
    Ok(client::get(server, &path).await?.body)
}

/// The most changed paths asked for when a review wants to know what changed since an earlier one.
const CHANGES_PAGE: u64 = 1000;

/// The paths a page of Bitbucket's changes names (`values[].path.toString`, and `srcPath` for a
/// rename), when the page is the whole answer; `None` when more pages follow, since a list with
/// files missing would read as "these did not change".
pub(super) fn changed_paths(page: &Value) -> Option<Vec<String>> {
    if page["isLastPage"] == false {
        return None;
    }
    let mut paths = Vec::new();
    for change in page["values"].as_array()? {
        for side in ["path", "srcPath"] {
            if let Some(path) = change[side]["toString"].as_str() {
                if !paths.iter().any(|known| known == path) {
                    paths.push(path.to_owned());
                }
            }
        }
    }
    Some(paths)
}

/// The paths that changed in a pull request between two commits of its branch, `since` (the older,
/// which an earlier review read) and `until` (the one under review): what Bitbucket itself shows
/// as the changes since a commit. A server that does not answer that is asked to compare the two
/// commits instead. An error when neither says, or the answer has more than [`CHANGES_PAGE`]
/// paths: the caller then does not know what changed, and must not take anything as unchanged.
pub async fn changed_since(
    server: &Server,
    repo: &Repo,
    id: u64,
    since: &str,
    until: &str,
) -> Result<Vec<String>, String> {
    let since = commit_id(since).ok_or("Not a commit id.")?;
    let until = commit_id(until).ok_or("Not a commit id.")?;
    let ranged = format!(
        "{}/changes?changeScope=RANGE&sinceId={since}&untilId={until}&withComments=false&limit={CHANGES_PAGE}",
        pull_request_base(repo, id)?
    );
    let page = match client::get(server, &ranged).await {
        // An answer that names its scope and names another one is of a server that did not take
        // the range: it lists the whole pull request, not what changed since.
        Ok(answer)
            if answer.body["properties"]["changeScope"]
                .as_str()
                .is_none_or(|scope| scope.eq_ignore_ascii_case("RANGE")) =>
        {
            answer.body
        }
        _ => {
            let compared = format!(
                "{}/compare/changes?from={until}&to={since}&limit={CHANGES_PAGE}",
                repo.base()
            );
            client::get(server, &compared).await?.body
        }
    };
    changed_paths(&page).ok_or_else(|| "Bitbucket named too many changed files.".to_owned())
}

/// One page of the pull request's activities: comments, approvals, updates.
pub async fn activities(
    server: &Server,
    repo: &Repo,
    id: u64,
    start: u64,
) -> Result<Value, String> {
    let path = format!(
        "{}/activities?start={start}&limit={PAGE}",
        pull_request_base(repo, id)?
    );
    Ok(client::get(server, &path).await?.body)
}

/// Where a comment sits in the diff. Without one the comment is on the pull request as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub path: String,
    /// The line in the file after the change (`TO`) or before it (`FROM`); none is a comment on
    /// the file.
    pub line: Option<u64>,
    /// `ADDED`, `REMOVED` or `CONTEXT`.
    pub line_type: Option<String>,
    /// `FROM` or `TO`.
    pub file_type: Option<String>,
}

impl Anchor {
    /// Read from a payload's `anchor` object, refusing what Bitbucket would not understand.
    pub fn parse(value: &Value) -> Result<Self, String> {
        let path = value["path"]
            .as_str()
            .map(str::trim)
            .filter(|path| !path.is_empty() && path.len() <= 4096 && !path.contains('\0'))
            .ok_or("A comment's anchor needs a path.")?
            .to_owned();
        let line = match &value["line"] {
            Value::Null => None,
            other => Some(
                other
                    .as_u64()
                    .filter(|line| *line > 0)
                    .ok_or("A comment's line must be a positive number.")?,
            ),
        };
        let pick = |key: &str, allowed: &[&str]| -> Result<Option<String>, String> {
            match value[key].as_str() {
                None => Ok(None),
                Some(text) if allowed.contains(&text) => Ok(Some(text.to_owned())),
                Some(_) => Err(format!("{key} is not one of {}.", allowed.join(", "))),
            }
        };
        Ok(Self {
            path,
            line,
            line_type: pick("lineType", &["ADDED", "REMOVED", "CONTEXT"])?,
            file_type: pick("fileType", &["FROM", "TO"])?,
        })
    }

    fn json(&self) -> Value {
        let mut anchor = json!({"path": self.path, "diffType": "EFFECTIVE"});
        if let Some(line) = self.line {
            anchor["line"] = json!(line);
            anchor["lineType"] = json!(self.line_type.as_deref().unwrap_or("ADDED"));
            anchor["fileType"] = json!(self.file_type.as_deref().unwrap_or("TO"));
        }
        anchor
    }
}

/// Post one comment: on the pull request, on a file or a line of its diff, or as a reply.
pub async fn comment(
    server: &Server,
    repo: &Repo,
    id: u64,
    text: &str,
    anchor: Option<&Anchor>,
    parent: Option<u64>,
) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("A comment needs text.".into());
    }
    if text.len() > MAX_TEXT {
        return Err("The comment is too long.".into());
    }
    let mut body = json!({"text": text});
    if let Some(parent) = parent {
        body["parent"] = json!({"id": parent});
    } else if let Some(anchor) = anchor {
        body["anchor"] = anchor.json();
    }
    Ok(client::post(
        server,
        &format!("{}/comments", pull_request_base(repo, id)?),
        &body,
    )
    .await?
    .body)
}

/// The token user's verdict on a pull request: `APPROVED`, `NEEDS_WORK`, or `UNAPPROVED` to take
/// either back.
pub async fn set_status(
    server: &Server,
    repo: &Repo,
    id: u64,
    status: &str,
) -> Result<Value, String> {
    let status = match status {
        "APPROVED" => "APPROVED",
        "NEEDS_WORK" => "NEEDS_WORK",
        "UNAPPROVED" => "UNAPPROVED",
        _ => return Err("status must be APPROVED, NEEDS_WORK or UNAPPROVED".into()),
    };
    let me = whoami(server).await?;
    let slug = me["slug"]
        .as_str()
        .or_else(|| me["name"].as_str())
        .ok_or("Bitbucket does not list the token's user.")?;
    let path = format!(
        "{}/participants/{}",
        pull_request_base(repo, id)?,
        segment(slug)
    );
    Ok(client::put(server, &path, &json!({"status": status}))
        .await?
        .body)
}

/// Merge a pull request at the `version` the caller saw, as the repository's merge settings say
/// (its default strategy). Bitbucket refuses a pull request that moved since (a newer version) or
/// that a merge check vetoes, and answers the merged pull request.
pub async fn merge(server: &Server, repo: &Repo, id: u64, version: u64) -> Result<Value, String> {
    let path = format!("{}/merge?version={version}", pull_request_base(repo, id)?);
    Ok(client::post(server, &path, &json!({})).await?.body)
}

// --- a review's drafts ---------------------------------------------------------------------------

/// The path a diff entry is about: the file after the change, or before it for a deleted file.
fn diff_path(entry: &Value) -> Option<&str> {
    entry["destination"]["toString"]
        .as_str()
        .or_else(|| entry["source"]["toString"].as_str())
}

/// The number a comment on this line is anchored at, and on which side: an added or unchanged
/// line by its number after the change (`TO`), a removed line by its number before it (`FROM`).
fn anchor_of(kind: &str, line: &Value) -> Option<(u64, &'static str)> {
    match kind {
        "REMOVED" => line["source"].as_u64().map(|n| (n, "FROM")),
        "ADDED" | "CONTEXT" => line["destination"].as_u64().map(|n| (n, "TO")),
        _ => None,
    }
}

/// Bitbucket's diff JSON as text a model can read and cite: one block per file, every line with
/// the number a comment on it is anchored at (`+` added, `-` removed, a space unchanged).
pub fn diff_text(diff: &Value) -> String {
    let mut out = String::new();
    for entry in diff["diffs"].as_array().into_iter().flatten() {
        if let Some(path) = diff_path(entry) {
            file_text(&mut out, path, entry);
        }
    }
    out
}

/// One file of [`diff_text`].
fn file_text(out: &mut String, path: &str, entry: &Value) {
    out.push_str(&format!("=== {path}\n"));
    if entry["binary"] == true {
        out.push_str("(binary file)\n");
    }
    for hunk in entry["hunks"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            hunk["sourceLine"].as_u64().unwrap_or(0),
            hunk["sourceSpan"].as_u64().unwrap_or(0),
            hunk["destinationLine"].as_u64().unwrap_or(0),
            hunk["destinationSpan"].as_u64().unwrap_or(0),
        ));
        for segment in hunk["segments"].as_array().into_iter().flatten() {
            let kind = segment["type"].as_str().unwrap_or("CONTEXT");
            let mark = match kind {
                "ADDED" => '+',
                "REMOVED" => '-',
                _ => ' ',
            };
            for line in segment["lines"].as_array().into_iter().flatten() {
                let number = anchor_of(kind, line).map_or(0, |(number, _)| number);
                out.push_str(&format!(
                    "{mark}{number:>6} | {}\n",
                    line["line"].as_str().unwrap_or("")
                ));
            }
        }
    }
    if entry["truncated"] == true {
        out.push_str("(the rest of this file's diff was cut by the server)\n");
    }
}

/// Files whose changed lines a review leaves out: a package manager writes them, and their lines
/// would take the room of the code. They stay in the list of files with their counts.
const LOCK_FILES: [&str; 18] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "Cargo.lock",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "composer.lock",
    "Gemfile.lock",
    "go.sum",
    "packages.lock.json",
    "gradle.lockfile",
    "flake.lock",
    "mix.lock",
    "pubspec.lock",
    "Podfile.lock",
];
/// Endings of files a build writes: minified code and source maps.
const GENERATED_ENDINGS: [&str; 4] = [".min.js", ".min.css", ".js.map", ".css.map"];

/// Why a review leaves a file's lines out, when it does.
pub fn left_out(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if LOCK_FILES.contains(&name) {
        Some("lock file")
    } else if GENERATED_ENDINGS
        .iter()
        .any(|ending| name.to_ascii_lowercase().ends_with(ending))
    {
        Some("generated file")
    } else {
        None
    }
}

/// The lines one file of a diff adds and removes.
fn file_counts(entry: &Value) -> (u64, u64) {
    let mut counts = (0, 0);
    for hunk in entry["hunks"].as_array().into_iter().flatten() {
        for segment in hunk["segments"].as_array().into_iter().flatten() {
            let lines = segment["lines"].as_array().map_or(0, Vec::len) as u64;
            match segment["type"].as_str() {
                Some("ADDED") => counts.0 += lines,
                Some("REMOVED") => counts.1 += lines,
                _ => {}
            }
        }
    }
    counts
}

/// What a reviewer reads of a diff: `files`, one line per changed file with the lines it adds and
/// removes and what kind of change it is, and `text`, the diff as [`diff_text`] writes it with
/// the lines of lock files and generated files left out (said in their place).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewDiff {
    pub files: String,
    pub text: String,
}

pub fn review_diff(diff: &Value) -> ReviewDiff {
    let mut files = String::new();
    let mut text = String::new();
    for entry in diff["diffs"].as_array().into_iter().flatten() {
        let Some(path) = diff_path(entry) else {
            continue;
        };
        let (added, removed) = file_counts(entry);
        let source = entry["source"]["toString"].as_str();
        let destination = entry["destination"]["toString"].as_str();
        let mut notes = Vec::new();
        match (source, destination) {
            (None, Some(_)) => notes.push("new file".to_owned()),
            (Some(_), None) => notes.push("deleted".to_owned()),
            (Some(from), Some(to)) if from != to => notes.push(format!("renamed from {from}")),
            _ => {}
        }
        if entry["binary"] == true {
            notes.push("binary".to_owned());
        }
        let skipped = left_out(path);
        if let Some(why) = skipped {
            notes.push(format!("{why}: its lines are left out of the diff"));
        }
        if entry["truncated"] == true {
            notes.push("the server cut the rest of its diff".to_owned());
        }
        files.push_str(&format!("{path}  +{added} -{removed}"));
        if !notes.is_empty() {
            files.push_str(&format!("  ({})", notes.join("; ")));
        }
        files.push('\n');
        match skipped {
            Some(why) => text.push_str(&format!(
                "=== {path}\n({why}: {added} added and {removed} removed lines left out; read the file in the checkout if they matter)\n"
            )),
            None => file_text(&mut text, path, entry),
        }
    }
    // The server cut the diff as a whole: the list is not every changed file, and says so.
    if diff["truncated"] == true {
        files.push_str(
            "(Bitbucket cut this diff short: more files changed than are listed here, and their lines are not in the diff.)\n",
        );
    }
    ReviewDiff { files, text }
}

/// One changed file of a diff, as a review cuts a pull request into parts: its path, the lines it
/// adds and removes, and whether a reviewer reads its lines (a lock file, a generated file or a
/// binary file is only listed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub lines: u64,
    pub read: bool,
}

pub fn changed_files(diff: &Value) -> Vec<ChangedFile> {
    diff["diffs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = diff_path(entry)?;
            let (added, removed) = file_counts(entry);
            Some(ChangedFile {
                path: path.to_owned(),
                lines: added + removed,
                read: entry["binary"] != true && left_out(path).is_none(),
            })
        })
        .collect()
}

/// How large a diff is: the files it touches and the lines it adds and removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffStats {
    pub files: u64,
    pub added: u64,
    pub removed: u64,
}

/// The size of Bitbucket's diff JSON, counted from what the server sent. A file whose diff the
/// server cut counts with the lines that came.
pub fn diff_stats(diff: &Value) -> DiffStats {
    let mut stats = DiffStats {
        files: 0,
        added: 0,
        removed: 0,
    };
    for entry in diff["diffs"].as_array().into_iter().flatten() {
        stats.files += 1;
        for hunk in entry["hunks"].as_array().into_iter().flatten() {
            for segment in hunk["segments"].as_array().into_iter().flatten() {
                let lines = segment["lines"].as_array().map_or(0, Vec::len) as u64;
                match segment["type"].as_str() {
                    Some("ADDED") => stats.added += lines,
                    Some("REMOVED") => stats.removed += lines,
                    _ => {}
                }
            }
        }
    }
    stats
}

/// A draft's place as the reviewer named it, when the diff has that line: the anchor Bitbucket
/// accepts. A line the diff does not show becomes a comment on the file; a path the diff does not
/// have becomes a comment on the pull request.
fn draft_anchor(
    diff: &Value,
    path: &str,
    line: Option<u64>,
    line_type: Option<&str>,
) -> Option<Value> {
    let entry = diff["diffs"]
        .as_array()?
        .iter()
        .find(|entry| diff_path(entry) == Some(path))?;
    let mut anchor = json!({"path": path});
    let Some(wanted) = line else {
        return Some(anchor);
    };
    let find = |fits: &dyn Fn(&str) -> bool| {
        for hunk in entry["hunks"].as_array().into_iter().flatten() {
            for segment in hunk["segments"].as_array().into_iter().flatten() {
                let kind = segment["type"].as_str().unwrap_or("CONTEXT");
                if !fits(kind) {
                    continue;
                }
                for each in segment["lines"].as_array().into_iter().flatten() {
                    if let Some((number, side)) = anchor_of(kind, each) {
                        if number == wanted {
                            return Some((number, kind, side));
                        }
                    }
                }
            }
        }
        None
    };
    // Under the type the reviewer named; then, before giving the line up, under any type: a line
    // of the file as it is now first (a reviewer in a checkout reads those numbers), and a removed
    // line, which is numbered by the file before the change, only when no other has the number.
    let found = line_type
        .and_then(|asked| find(&|kind| kind == asked))
        .or_else(|| find(&|kind| kind != "REMOVED"))
        .or_else(|| find(&|kind| kind == "REMOVED"));
    if let Some((number, kind, side)) = found {
        anchor["line"] = json!(number);
        anchor["lineType"] = json!(kind);
        anchor["fileType"] = json!(side);
    }
    Some(anchor)
}

/// One side of a `diff --git` header or a `---`/`+++` line, without its `a/` or `b/` and the
/// quotes Git puts around an unusual name. `None` for `/dev/null`: the file is new or gone.
fn unified_side(text: &str) -> Option<String> {
    let text = text.trim_end_matches(['\r', '\n']);
    let text = text.split('\t').next().unwrap_or(text);
    if text == "/dev/null" {
        return None;
    }
    let text = text
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(text);
    let text = text
        .strip_prefix("a/")
        .or_else(|| text.strip_prefix("b/"))
        .unwrap_or(text);
    Some(text.to_owned())
}

/// `@@ -12,3 +12,4 @@`: where a hunk starts on each side and how many lines it has there.
fn unified_hunk(line: &str) -> Option<(u64, u64, u64, u64)> {
    let ranges = line.strip_prefix("@@ ")?.split(" @@").next()?;
    let (before, after) = ranges.split_once(' ')?;
    let range = |text: &str, sign: char| -> Option<(u64, u64)> {
        let text = text.strip_prefix(sign)?;
        Some(match text.split_once(',') {
            Some((start, span)) => (start.parse().ok()?, span.parse().ok()?),
            None => (text.parse().ok()?, 1),
        })
    };
    let (source, source_span) = range(before, '-')?;
    let (destination, destination_span) = range(after, '+')?;
    Some((source, source_span, destination, destination_span))
}

/// A `git diff` in the shape of Bitbucket's diff JSON, so a change that is not a pull request is
/// shown to a reviewer, and its comments anchored, the way a pull request's are ([`diff_text`],
/// [`review_drafts`]): per file `source` and `destination` (`toString`, `null` for a side that is
/// `/dev/null`), `binary`, and `hunks` of `segments` (`ADDED`, `REMOVED`, `CONTEXT`) whose `lines`
/// carry their `source` and `destination` numbers and their `line`.
pub fn diff_from_unified(text: &str) -> Value {
    let mut diffs: Vec<Value> = Vec::new();
    // The lines left in the hunk that is being read, before and after the change.
    let (mut left_before, mut left_after) = (0u64, 0u64);
    let (mut source, mut destination) = (0u64, 0u64);
    for line in text.lines() {
        let in_hunk = left_before > 0 || left_after > 0;
        if !in_hunk {
            if let Some(header) = line.strip_prefix("diff --git ") {
                let split = header.rfind(" b/").or_else(|| header.rfind(" \"b/"));
                let (old, new) = match split {
                    Some(at) => (&header[..at], &header[at + 1..]),
                    None => (header, header),
                };
                diffs.push(json!({
                    "source": unified_side(old).map(|path| json!({"toString": path})),
                    "destination": unified_side(new).map(|path| json!({"toString": path})),
                    "hunks": [],
                }));
                continue;
            }
            let Some(file) = diffs.last_mut() else {
                continue;
            };
            if let Some(old) = line.strip_prefix("--- ") {
                file["source"] =
                    unified_side(old).map_or(Value::Null, |path| json!({"toString": path}));
            } else if let Some(new) = line.strip_prefix("+++ ") {
                file["destination"] =
                    unified_side(new).map_or(Value::Null, |path| json!({"toString": path}));
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                file["binary"] = json!(true);
            } else if let Some((before, before_span, after, after_span)) = unified_hunk(line) {
                (source, destination) = (before, after);
                (left_before, left_after) = (before_span, after_span);
                if let Some(hunks) = file["hunks"].as_array_mut() {
                    hunks.push(json!({
                        "sourceLine": before,
                        "sourceSpan": before_span,
                        "destinationLine": after,
                        "destinationSpan": after_span,
                        "segments": [],
                    }));
                }
            }
            continue;
        }
        let (kind, entry) = match line.chars().next() {
            Some('+') => {
                let entry = json!({"destination": destination, "line": &line[1..]});
                destination += 1;
                left_after = left_after.saturating_sub(1);
                ("ADDED", entry)
            }
            Some('-') => {
                let entry = json!({"source": source, "line": &line[1..]});
                source += 1;
                left_before = left_before.saturating_sub(1);
                ("REMOVED", entry)
            }
            // "\ No newline at end of file" belongs to the line before it.
            Some('\\') => continue,
            _ => {
                let text = line.strip_prefix(' ').unwrap_or(line);
                let entry = json!({"source": source, "destination": destination, "line": text});
                source += 1;
                destination += 1;
                left_before = left_before.saturating_sub(1);
                left_after = left_after.saturating_sub(1);
                ("CONTEXT", entry)
            }
        };
        let Some(segments) = diffs
            .last_mut()
            .and_then(|file| file["hunks"].as_array_mut())
            .and_then(|hunks| hunks.last_mut())
            .and_then(|hunk| hunk["segments"].as_array_mut())
        else {
            continue;
        };
        match segments.last_mut() {
            Some(segment) if segment["type"] == kind => {
                if let Some(lines) = segment["lines"].as_array_mut() {
                    lines.push(entry);
                }
            }
            _ => segments.push(json!({"type": kind, "lines": [entry]})),
        }
    }
    json!({"diffs": diffs})
}

/// The path a file of [`diff_from_unified`] (or of Bitbucket's diff) is known by.
pub fn diff_entry_path(entry: &Value) -> Option<&str> {
    diff_path(entry)
}

/// An object with the list of comments a review answer has (empty when nothing was found). A reply
/// with a summary alone is no review: the number is worked out from the comments, so it would read
/// as a review that found nothing, when it is one that could not say ("I could not read it all").
fn is_review(value: &Value) -> bool {
    value.get("comments").is_some_and(Value::is_array)
}

/// The JSON object of a reviewer's reply ([`reply_object`]): the last object that has a review's
/// keys.
pub fn review_json(reply: &str) -> Option<Value> {
    reply_object(reply, &is_review)
}

/// The JSON object a model was asked for, out of its reply. Usually the reply is that object, maybe
/// in a code fence or after a sentence. When the words around it have braces of their own, or the
/// reply holds several objects, it is the last object that `fits`.
pub fn reply_object(reply: &str, fits: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if let (Some(start), Some(end)) = (reply.find('{'), reply.rfind('}')) {
        if start < end {
            if let Ok(value) = serde_json::from_str::<Value>(&reply[start..=end]) {
                if fits(&value) {
                    return Some(value);
                }
            }
        }
    }
    let mut found = None;
    let mut from = 0;
    while let Some(offset) = reply[from..].find('{') {
        let start = from + offset;
        let mut values = serde_json::Deserializer::from_str(&reply[start..]).into_iter::<Value>();
        match values.next() {
            Some(Ok(value)) if fits(&value) => {
                found = Some(value);
                from = start + values.byte_offset().max(1);
            }
            _ => from = start + 1,
        }
    }
    found
}

/// The folder a review's checkout is made in, under the temp folder: `ai-bridge-review-<uuid>`.
const REVIEW_CHECKOUT: &str = super::review_repos::CHECKOUT_PREFIX;

/// A path as a reviewer wrote it, made plain, and the line written at its end: no quotes or
/// backticks around it, `/` between its folders, no `:12`, `:12:5`, `:12-20` or `#L12` at its end,
/// nothing up to the review's checkout folder before it (an agent that names a file by where it
/// read it), and no `./` or `/` before it.
pub(super) fn reviewer_path(raw: &str) -> (String, Option<u64>) {
    let path = raw
        .trim()
        .trim_matches(|c| c == '`' || c == '"' || c == '\'')
        .trim()
        .replace('\\', "/");
    let (mut path, line) = line_at_end(&path);
    if let Some(at) = path.find(REVIEW_CHECKOUT) {
        if let Some(slash) = path[at..].find('/') {
            path = &path[at + slash + 1..];
        }
    }
    while let Some(rest) = path.strip_prefix("./").or_else(|| path.strip_prefix('/')) {
        path = rest;
    }
    (path.to_owned(), line)
}

/// A path without the line named at its end, and that line: the first number of `#L12`,
/// `#L12-L20`, `:12`, `:12:5` or `:12-20`.
fn line_at_end(path: &str) -> (&str, Option<u64>) {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if let Some((head, tail)) = path.rsplit_once("#L") {
        let (first, rest) = tail.split_once('-').unwrap_or((tail, ""));
        if digits(first) && (rest.is_empty() || digits(rest.trim_start_matches('L'))) {
            return (head, first.parse().ok());
        }
    }
    let (mut head, mut line) = (path, None);
    // `:12:5` is a line and a column: the line is the first number.
    for _ in 0..2 {
        let Some((before, tail)) = head.rsplit_once(':') else {
            break;
        };
        let (first, rest) = tail.split_once('-').unwrap_or((tail, ""));
        if !digits(first) || !(rest.is_empty() || digits(rest)) {
            break;
        }
        line = first.parse().ok();
        head = before;
    }
    (head, line)
}

/// The diff's own path of the file a reviewer named, when the diff has that file: the path the
/// diff writes, or the one before a rename, as given; else, when exactly one file of the diff fits,
/// in other letter case, without a `git diff`'s `a/` or `b/` before it, or as the end of the diff's
/// path (a file named without all its folders). A path with folders the diff's does not have is no
/// file of the diff: that may be a file the change did not touch.
fn diff_file<'a>(diff: &'a Value, named: &str) -> Option<&'a str> {
    let entries = diff["diffs"].as_array()?;
    let sides = |entry: &'a Value| {
        [
            entry["destination"]["toString"].as_str(),
            entry["source"]["toString"].as_str(),
        ]
        .into_iter()
        .flatten()
    };
    if let Some(entry) = entries
        .iter()
        .find(|entry| sides(entry).any(|side| side == named))
    {
        return diff_path(entry);
    }
    // The one file of the diff a side of which passes `fits`; none when two files do.
    let only = |fits: &dyn Fn(&str) -> bool| -> Option<&'a str> {
        let mut found = entries
            .iter()
            .filter(|entry| sides(entry).any(|side| fits(&side.to_lowercase())))
            .filter_map(diff_path);
        let first = found.next()?;
        found.all(|other| other == first).then_some(first)
    };
    let named = named.to_lowercase();
    let bare = named
        .strip_prefix("a/")
        .or_else(|| named.strip_prefix("b/"));
    let tail = format!("/{named}");
    only(&|side| side == named)
        .or_else(|| bare.and_then(|bare| only(&|side| side == bare)))
        .or_else(|| only(&|side| side.ends_with(&tail)))
}

/// The reviewer's reply as drafts: `{ summary, drafts: [{ text, severity?, cause?, anchor?, place? }] }`.
/// `cause` is the file whose change brings the finding about, when the reviewer named one, by the
/// path the diff has for it (`reviews::hold_back` reads it).
/// The reply is the JSON object the reviewer was asked for, possibly inside prose or a code fence.
/// Every anchor is checked against the diff, so a draft the user posts lands where Bitbucket
/// accepts it. A draft on a file the diff does not have has no anchor: it is posted on the pull
/// request with the place at the start of its text, and `place` (`path`, and `line` when the
/// reviewer named one) keeps it apart, so the draft is still shown under its file.
pub fn review_drafts(reply: &str, diff: &Value) -> Result<Value, String> {
    if !reply.contains('{') {
        return Err("The reviewer answered with no JSON.".into());
    }
    let body =
        review_json(reply).ok_or_else(|| "The reviewer's answer is not valid JSON.".to_owned())?;
    let mut drafts = Vec::new();
    for comment in body["comments"].as_array().into_iter().flatten() {
        let Some(text) = comment["text"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        else {
            continue;
        };
        let mut draft = json!({"text": text});
        if let Some(severity) = comment["severity"].as_str() {
            draft["severity"] = json!(severity);
        }
        let (cause, _) = reviewer_path(comment["cause"].as_str().unwrap_or(""));
        if !cause.is_empty() {
            draft["cause"] = json!(diff_file(diff, &cause).unwrap_or(&cause));
        }
        let (path, line_in_path) = reviewer_path(comment["path"].as_str().unwrap_or(""));
        if !path.is_empty() {
            let line = comment["line"]
                .as_u64()
                .or_else(|| comment["line"].as_str()?.trim().parse().ok())
                .or(line_in_path)
                .filter(|line| *line > 0);
            match diff_file(diff, &path)
                .and_then(|file| draft_anchor(diff, file, line, comment["lineType"].as_str()))
            {
                Some(anchor) => draft["anchor"] = anchor,
                // Not a file of this diff: said in the text, so the place goes with the comment,
                // and kept apart, so the draft is listed under its file.
                None => {
                    let place = match line {
                        Some(line) => format!("{path}:{line}"),
                        None => path.clone(),
                    };
                    // A finding an earlier review made here may come back with its place said.
                    let prefix = format!("{place}: ");
                    draft["text"] = if text.starts_with(&prefix) {
                        json!(text)
                    } else {
                        json!(format!("{prefix}{text}"))
                    };
                    draft["place"] = match line {
                        Some(line) => json!({"path": path, "line": line}),
                        None => json!({"path": path}),
                    };
                }
            }
        }
        drafts.push(draft);
        if drafts.len() == 50 {
            break;
        }
    }
    // No number: `reviews::judge` works it out from the drafts. One a reviewer still writes is not
    // read.
    Ok(json!({
        "summary": body["summary"].as_str().unwrap_or("").trim(),
        "drafts": drafts,
    }))
}
