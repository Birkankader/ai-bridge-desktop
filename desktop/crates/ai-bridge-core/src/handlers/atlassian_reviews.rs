//! Reviews of Bitbucket pull requests: the one the user asks for, and the ones the app makes by
//! itself for the pull requests the board lists.
//!
//! A review reads; it changes nothing outside the app. Its comments are drafts in
//! `~/.ai-bridge/atlassian-reviews.json` (`atlassian::reviews`) until the user posts one, and its
//! number and verdict are the app's own opinion, shown beside Bitbucket's answer on whether the
//! pull request can be merged.
//!
//! Every review is the built-in agent's, reading the branch in a checkout of its own
//! (`atlassian_review_reading`): in the app's own copy of the repository, or in a clone of the
//! user's when the user picked one. Two to four reviewers read it at the same time, as many as
//! the size of the change asks for, and an auditor checks and merges their reports into the one
//! review (`atlassian_review_team`). When the branch cannot be read so (no git, no helper program,
//! a fetch the server refused) or no reviewer gives a review, the model reads the diff alone, and
//! the review says why (`fallback`). The user can also ask for a review of the diff alone.
//!
//! * **By itself**, while the user has not turned automatic review off: the app looks at the
//!   user's open pull requests on Bitbucket itself ([`watch_pull_requests`], every
//!   [`WATCH_EVERY`], with no window needed), and the board hands over the ones it lists
//!   (`QUEUE_BITBUCKET_REVIEWS`). These read the app's own copy, never a folder of the user's. One
//!   runs at a time ([`AT_ONCE`]), in the order they were queued, each pull request once per
//!   commit, and once more each [`reviews::AGENT_AGAIN_AFTER`] while the agent could not read it
//!   and the diff was read instead: a review is two to five processes of the agent asking the
//!   gateway the user's chats ask, usually with the same key. A review of a pull request already
//!   reviewed is told what the last one found, to check rather than find again in other words; one
//!   of a later commit is also told which files changed since, and a new finding that is not a bug
//!   in a file that did not change is left out unless a file that did is its `cause`
//!   (`reviews::hold_back`), so a review after a fix says what became of the last one's findings
//!   and what the fix brought, wherever it did, not a new list.
//! * **Asked for** (`REVIEW_BITBUCKET_PULL_REQUEST`): the same, or with `workingDir` naming a
//!   clone of the repository, the agent reads the branch in a checkout of that clone; with
//!   `diffOnly`, the model reads the diff alone. With `teamId`, a team template of the user's
//!   reviews instead of the reviewers the size of the change asks for: each of its agents that is
//!   on reads the whole pull request on its own instructions and model, as many at once as the
//!   team's tasks at once allow, and the saved review names the team. It starts at once, whatever
//!   else runs. The reviews the app starts by itself never take a team.
//!
//! Both follow the instructions of the user's `code-reviewer` agent when that agent is on (the
//! app's own unless a file of that name replaces it), so editing that agent changes how pull
//! requests are judged, and its `model` is the one that reviews when the gateway has it. Every
//! change of a review's state is pushed to every window as `BITBUCKET_REVIEW_CHANGED`: a running
//! review says there what it is waiting for, and a waiting one its place in the line. A review
//! that ends is also an OS notification, so the user hears of it with no window on the board; a
//! failure is told once, not again while it fails the same way.
//!
//! A review goes on through provider failures that time can fix, as a chat's turn does: the
//! agent's reviewers and auditor are turns of the built-in agent and wait them out themselves, and
//! the model's review of the diff waits them out here ([`ask_until_reviewed`]), saying so in its
//! state (`waiting`). A refusal (a key, a model or a request the provider will not take) ends it.
//! So does a gateway that asks for a wait longer than a minute (`reading::gateway_rest`: out of
//! quota for a while): the review stops rather than hold the gateway the chats need, the reviews
//! the app starts by itself rest until the wait is over ([`rest_line`]), and the pull request is
//! reviewed again at the same commit after it. Each turn of the agent also has a time limit
//! (`reading::TURN_LIMIT`).

use super::atlassian::answer;
use super::atlassian_review_reading::{self as reading, Place};
use super::atlassian_review_said as said;
use super::atlassian_review_team as team;
use super::atlassian_work::{
    folder, named_pull_request, remote_name, repository_of, REVIEW_DIFF_LIMIT, REVIEW_MAX_TOKENS,
};
use super::git;
use crate::atlassian::bitbucket::{self, Repo};
use crate::atlassian::reviews::{self, Audit, By, Claim, Stage};
use crate::atlassian::Product;
use crate::native::agents::AgentFile;
use crate::native::teams::ReviewTeam;
use crate::native::Patience;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::services::Services;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The agent file whose instructions a review follows.
pub(super) const REVIEWER_AGENT: &str = "code-reviewer";
/// Pull requests one request may put in the line. The board lists at most a page per role.
const MAX_QUEUED: usize = 20;
/// Entries of one request that are looked at, queued or not.
const MAX_NAMED: usize = 200;
/// How long after the start the app first looks at Bitbucket by itself: the windows come first.
const WATCH_FIRST: Duration = Duration::from_secs(30);
/// How often the app looks at the user's open pull requests by itself.
pub(crate) const WATCH_EVERY: Duration = Duration::from_secs(5 * 60);
/// The board's two lists: waiting for the user's review, and opened by the user.
const WATCHED_ROLES: [&str; 2] = ["REVIEWER", "AUTHOR"];
/// The longest failure a notification repeats.
const NOTIFIED_ERROR: usize = 200;
/// The longest reason a review keeps for having read the diff alone.
const FALLBACK_REASON: usize = 500;
/// How many times in all the model is asked to review the diff while its replies hold no review.
const REPLY_TRIES: u32 = 3;
/// How many of the reviews the app starts by itself run at the same time. One: each is a team of
/// the agent on the gateway the user's chats use, and several at once used up its quota for the
/// chats too.
const AT_ONCE: usize = 1;
/// What a review the gateway stopped is remembered as having been told, whatever wait it named.
const GATEWAY_STOP: &str = "the gateway asked for a long wait";
/// How long a review that waits in the line sleeps at most before it looks at the line again, when
/// nothing tells it to: a rest that ran out just as it looked would otherwise leave it waiting for
/// a turn nobody calls.
const LINE_LOOK: Duration = Duration::from_secs(30);
/// How many saved reviews have their drafts compared with the comments at the same time.
const COMPARED_AT_ONCE: usize = 3;

/// Ask the model to review the diff until a reply holds a review, going on through what a chat's
/// turn goes on through ([`Patience`]): an outage (a 429, a gateway that is down, a broken
/// connection) is waited out with no limit on the tries, and a broken reply goes again a bounded
/// number of times in a row. A refusal (a bad key, a missing model, a request too large) ends the
/// review with its words, and so does a gateway that asks for a wait longer than a minute
/// (`reading::gateway_rest`); a reply that still holds no review after [`REPLY_TRIES`] is returned
/// as it is, and the drafts say why it is not one. `waits` is told of each wait before it starts (the
/// provider's words, the try, the kind, the delay); `again` when the next request goes out.
async fn ask_until_reviewed<A, F>(
    mut ask: A,
    waits: impl Fn(&str, u32, &'static str, Duration),
    again: impl Fn(),
) -> Result<String, String>
where
    A: FnMut() -> F,
    F: Future<Output = Result<String, String>>,
{
    let mut patience = Patience::default();
    let mut replies = 0;
    loop {
        match ask().await {
            Ok(reply) => {
                patience.completed();
                replies += 1;
                if bitbucket::review_json(&reply).is_some() || replies >= REPLY_TRIES {
                    return Ok(reply);
                }
                tracing::info!(
                    tries = replies,
                    "the model's reply held no review; it is asked again"
                );
            }
            Err(error) => {
                // Out of quota for a while: the review gives the gateway back to the chats.
                if reading::gateway_rest(&error).is_some() {
                    return Err(error);
                }
                let Some(retry) = patience.next(&error) else {
                    return Err(error);
                };
                // A wait may repeat for days: the log names the first tries, then every doubling.
                if retry.attempt() <= 3 || retry.attempt().is_power_of_two() {
                    tracing::warn!(
                        %error,
                        kind = retry.kind(),
                        attempt = retry.attempt(),
                        delay_ms = retry.delay().as_millis() as u64,
                        "a review's model request failed; it waits and asks again"
                    );
                }
                waits(&error, retry.attempt(), retry.kind(), retry.delay());
                tokio::time::sleep(retry.delay()).await;
                again();
            }
        }
    }
}

/// The reviewing agent, when the user has it on.
fn reviewer(services: &Services) -> Option<AgentFile> {
    services.native.agents.enabled(REVIEWER_AGENT, None).ok()
}

/// Tell every window where one pull request's review stands.
pub(super) fn changed(services: &Services, key: &str) {
    if let Value::Object(view) = services.atlassian_reviews.view(key) {
        services.broadcast(MessageType::BITBUCKET_REVIEW_CHANGED, view);
    }
}

/// Tell every window the new place of each review that waits: the line moved.
fn line_moved(services: &Services) {
    for view in services.atlassian_reviews.queued() {
        if let Value::Object(view) = view {
            services.broadcast(MessageType::BITBUCKET_REVIEW_CHANGED, view);
        }
    }
}

/// The gateway asked a review for a wait longer than a minute: the reviews the app starts by
/// itself rest that long, and the ones waiting are told until when. The answer is the wait, when
/// `error` asked for one.
fn rest_line(services: &Services, error: &str) -> Option<Duration> {
    let wait = reading::gateway_rest(error)?;
    services.atlassian_reviews.rest(wait);
    tracing::info!(
        seconds = wait.as_secs(),
        "the gateway asked a review for a long wait; the automatic reviews rest"
    );
    line_moved(services);
    Some(wait)
}

/// What a review the gateway stopped says: how long it asked for, what happens next, and its own
/// words.
fn stopped_for(wait: Duration, error: &str) -> String {
    format!(
        "The gateway asked for a wait of {} min (too many requests), so the review stopped and left it to the chats. The reviews the app starts by itself go on after that wait. {error}",
        wait.as_secs().div_ceil(60)
    )
}

/// How a review reads the pull request.
#[derive(Clone, Copy)]
enum Reading<'a> {
    /// The agent, in a checkout of a clone of the user's.
    Clone {
        working_dir: &'a str,
        remote: &'a str,
    },
    /// The agent, in a checkout of the app's own copy of the repository.
    Copy,
    /// The model, from the diff alone.
    Diff,
}

impl Reading<'_> {
    /// Who reads, as a running review says it: `agent` or `model`.
    fn source(self) -> &'static str {
        match self {
            Self::Diff => "model",
            Self::Clone { .. } | Self::Copy => "agent",
        }
    }
}

/// A reason cut to [`FALLBACK_REASON`] characters.
pub(super) fn reason(error: &str) -> String {
    let error = error.trim();
    if error.chars().count() <= FALLBACK_REASON {
        return error.to_owned();
    }
    error.chars().take(FALLBACK_REASON).collect::<String>() + "\u{2026}"
}

/// Read one pull request and review it. The answer is the record to save; an error comes with
/// the commit that was being reviewed, when the pull request was read that far.
///
/// Along the way the review says what it is waiting for (`reviews::Stage`), and the windows are
/// told each time. What does not depend on each other is asked for together, and then the stage
/// names the answer that is still out.
async fn review(
    services: &Services,
    repo: &Repo,
    id: u64,
    key: &str,
    reading: Reading<'_>,
    reviewer: Option<&AgentFile>,
    team: Option<&ReviewTeam>,
) -> Result<Value, (Option<String>, String)> {
    let server = services
        .atlassian
        .server(Product::Bitbucket)
        .map_err(|error| (None, error))?;
    let reviews = &services.atlassian_reviews;
    let stage = |stage: Stage| {
        if reviews.stage(key, stage, &crate::time::iso_now()) {
            changed(services, key);
        }
    };
    // The pull request and its diff are asked for together, with its commits and comments. The
    // review starts out waiting for the pull request; when that came and the diff is still out, it
    // waits for the diff.
    let diff_came = AtomicBool::new(false);
    let (pull_request, diff, mut context) = tokio::join!(
        async {
            let pull_request = bitbucket::pull_request(&server, repo, id).await;
            if pull_request.is_ok() && !diff_came.load(Ordering::SeqCst) {
                stage(Stage::Diff);
            }
            pull_request
        },
        async {
            let diff = bitbucket::diff(&server, repo, id).await;
            diff_came.store(true, Ordering::SeqCst);
            if let Ok(diff) = &diff {
                if reviews.diff_read(key, bitbucket::diff_stats(diff)) {
                    changed(services, key);
                }
            }
            diff
        },
        reading::context(&server, repo, id),
    );
    let pull_request = pull_request.map_err(|error| (None, error))?;
    // A diff the server did not give says nothing about the commit: the failure is not named by
    // it, so the app's next look asks again instead of leaving the commit unreviewed.
    let diff = diff.map_err(|error| (None, error))?;
    let commit = pull_request["fromRef"]["latestCommit"]
        .as_str()
        .map(str::to_owned);
    let instructions = reviewer.map(|agent| agent.instructions.as_str());
    let outcome = async {
        context.dismissed = reviews.dismissed(key);
        // What the last review found is checked again, not found anew in other words: at the same
        // commit (a review asked again, or one the agent makes after the diff was read alone) and
        // at a later one, where the review is also told which files changed since.
        context.earlier = reviews.earlier(key, commit.as_deref());
        context.follow_up = context.earlier.as_ref().is_some_and(|earlier| {
            earlier.followed_up_by(team.and_then(|team| team.snapshot["id"].as_str()))
        });
        let since = async {
            match (&context.earlier, commit.as_deref()) {
                (Some(earlier), Some(commit)) if !earlier.same_commit => {
                    bitbucket::changed_since(&server, repo, id, &earlier.commit, commit)
                        .await
                        .map_err(|error| {
                            tracing::info!(%error, pull_request = %key, "what changed since the last review is not known");
                        })
                        .ok()
                }
                _ => None,
            }
        };
        let (issues, since) = tokio::join!(
            reading::issues(services, repo, id, &pull_request),
            since
        );
        context.issues = issues;
        context.since = since;
        let notes = reading::notes(&pull_request, &context, &diff);
        if notes.files.trim().is_empty() {
            return Err("The pull request has no diff to review.".to_owned());
        }
        // Bitbucket's own word on merging rides with the review; a server that does not say
        // leaves it out, and the review stands without it. It does not depend on what the
        // reviewer finds, so it is asked for while the reviewer works, not after.
        let merge_check = bitbucket::merge_check(&server, repo, id);
        tokio::pin!(merge_check);
        let mut merge: Option<Option<Value>> = None;
        // A model the agent file names is used as named, unless the gateway's own list is known
        // not to have it; then the review is the chat model's, as a child's is.
        let profile = services.native.config.load();
        let usable = |model: &str| {
            profile.as_ref().is_ok_and(|profile| {
                services.native.config.lists_model(profile, model) != Some(false)
            })
        };
        let named = reviewer
            .and_then(|agent| agent.model.as_deref())
            .filter(|model| usable(model));
        let reviewed = async {
            let place = match reading {
                Reading::Clone {
                    working_dir,
                    remote,
                } => Some(Place::Clone {
                    working_dir,
                    remote,
                }),
                Reading::Copy => Some(Place::Copy),
                Reading::Diff => None,
            };
            let mut fallback = None;
            if let Some(place) = place {
                // The user's team: each of its agents reads the whole pull request, as many at
                // once as the team allows. Otherwise the size of the change decides.
                let (parts, at_once) = match team {
                    Some(team) => {
                        let name = team.snapshot["name"].as_str().unwrap_or_default();
                        let members = team
                            .agents
                            .iter()
                            .map(|agent| team::Member {
                                team: name.to_owned(),
                                agent: agent.name.clone(),
                                instructions: agent.instructions.clone(),
                                model: agent.model.clone().filter(|model| usable(model)),
                            })
                            .collect();
                        (team::team_parts(members), team.at_once)
                    }
                    None => {
                        let parts = team::plan(&diff);
                        let count = parts.len();
                        (parts, count)
                    }
                };
                let progress = |total: u64, done: u64| {
                    if reviews.reviewers(key, total, done) {
                        changed(services, key);
                    }
                };
                match reading::agent_review(
                    services,
                    &server,
                    repo,
                    id,
                    place,
                    &pull_request,
                    &notes,
                    &parts,
                    at_once,
                    instructions,
                    named,
                    &stage,
                    &progress,
                )
                .await
                {
                    Ok(answer) => {
                        // The auditor stopped for the gateway: the reports stand, merged, and
                        // the next automatic review waits.
                        if let Some(error) = &answer.rest {
                            rest_line(services, error);
                        }
                        let audit = Audit {
                            reviewers: answer.reviewers,
                            audited: answer.audited,
                        };
                        return Ok::<_, String>((answer.reply, "agent", None, Some(audit)));
                    }
                    // Reading the diff would only wait for the gateway too.
                    Err(error) if reading::gateway_rest(&error).is_some() => return Err(error),
                    Err(error) => {
                        tracing::info!(%error, pull_request = %key, "the agent could not review; reading the diff alone");
                        if reviews.read_diff_instead(key, &crate::time::iso_now()) {
                            changed(services, key);
                        }
                        fallback = Some(reason(&error));
                    }
                }
            }
            let profile = profile.as_ref().map_err(String::clone)?;
            let system = reading::review_system(reading::Role::Diff, instructions);
            let context = reading::diff_message(&notes, REVIEW_DIFF_LIMIT);
            stage(Stage::Model);
            // The reply streams for most of a review's time: the windows are told how much of
            // it came, so a long request is seen to be alive.
            let received = |chars: u64| {
                if reviews.received(key, chars) {
                    changed(services, key);
                }
            };
            let (system, context, received) = (&system, &context, &received);
            let ask = move || async move {
                match named {
                    Some(model) => {
                        git::ask_model_as_counting(
                            &profile.for_agent_model(model),
                            system,
                            context.clone(),
                            REVIEW_MAX_TOKENS,
                            None,
                            received,
                        )
                        .await
                    }
                    // The profile's own model, never its side model: a review that reads only the
                    // diff is judged by the model the agent's reviewers run on, so the number does
                    // not depend on which of the two ways the pull request was read.
                    None => {
                        git::ask_model_as_counting(
                            profile,
                            system,
                            context.clone(),
                            REVIEW_MAX_TOKENS,
                            None,
                            received,
                        )
                        .await
                    }
                }
            };
            let waits = |error: &str, attempt: u32, kind: &'static str, delay: Duration| {
                let retry_at = crate::time::iso_from_millis(
                    crate::time::now_millis()
                        .saturating_add(i64::try_from(delay.as_millis()).unwrap_or(i64::MAX)),
                );
                if reviews.waiting(key, error, &retry_at, attempt, kind) {
                    changed(services, key);
                }
            };
            let again = || {
                if reviews.asking_again(key) {
                    changed(services, key);
                }
            };
            let reply = ask_until_reviewed(ask, waits, again).await?;
            Ok((reply, "model", fallback, None))
        };
        tokio::pin!(reviewed);
        let (reply, source, fallback, audit) = loop {
            tokio::select! {
                reviewed = &mut reviewed => break reviewed?,
                answer = &mut merge_check, if merge.is_none() => merge = Some(answer.ok()),
            }
        };
        stage(Stage::Drafts);
        let mut drafts = bitbucket::review_drafts(&reply, &diff)?;
        // After a review of an earlier commit that read the branch, a new finding that is not a
        // bug in a file that has not changed since leaves, unless it names a file that did as its
        // cause: the reviewer was told so, and this is what holds it to that.
        let held_back = match (&context.earlier, &context.since) {
            (Some(earlier), Some(since)) if context.follow_up => drafts["drafts"]
                .as_array_mut()
                .map_or(0, |list| reviews::hold_back(list, &earlier.findings, since)),
            _ => 0,
        };
        // What people already said is marked before the review is saved, so it is never offered
        // for posting first.
        let compared =
            said::mark_new(services, &mut drafts["drafts"], context.activities.as_ref()).await;
        let merge = match merge {
            Some(merge) => merge,
            // The reviewer was faster than Bitbucket: only now does the review wait for it.
            None => {
                stage(Stage::Merge);
                merge_check.await.ok()
            }
        };
        let mut record = reviews::record(
            repo,
            id,
            &pull_request,
            drafts,
            By {
                source,
                agent: reviewer.map(|agent| agent.name.as_str()),
                fallback: fallback.as_deref(),
                audit,
                team: team.map(|team| &team.snapshot),
            },
            merge,
            &crate::time::iso_now(),
        );
        if let Some(compared) = compared {
            record["saidChecked"] = json!(compared);
        }
        if held_back > 0 {
            record["heldBack"] = json!(held_back);
        }
        Ok(record)
    }
    .await;
    outcome.map_err(|error| (commit, error))
}

/// A review that is running: if it ends without saying how (its task was dropped), the pull
/// request is not left "reviewing" for good. Failing it is also what frees its place among the
/// automatic reviews, so the next one in the line starts.
struct Running<'a> {
    services: &'a Services,
    key: &'a str,
    over: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.over {
            self.services
                .atlassian_reviews
                .fail(self.key, None, "The review was interrupted.");
            changed(self.services, self.key);
        }
    }
}

/// Run a review that already has its place (`start` or `claim`), save it and tell the windows.
async fn run(
    services: &Services,
    repo: &Repo,
    id: u64,
    key: &str,
    reading: Reading<'_>,
    reviewer: Option<&AgentFile>,
    team: Option<&ReviewTeam>,
) -> Result<Value, String> {
    changed(services, key);
    let before = services.atlassian_reviews.stored(key);
    let mut running = Running {
        services,
        key,
        over: false,
    };
    let outcome = review(services, repo, id, key, reading, reviewer, team).await;
    running.over = true;
    // What a failure is told as: its own words, but a stop for the gateway is one failure however
    // long the gateway asks for each time, so it is told once and not at every try.
    let mut told_as = None;
    let result = match outcome {
        Ok(record) => services.atlassian_reviews.finish(key, record),
        Err((commit, error)) => match rest_line(services, &error) {
            // Stopped by the gateway, not by the pull request: no commit is named, so it is
            // queued again at the same commit and reviewed once the wait is over.
            Some(wait) => {
                told_as = Some(GATEWAY_STOP);
                let error = stopped_for(wait, &error);
                services.atlassian_reviews.fail(key, None, &error);
                Err(error)
            }
            None => {
                services
                    .atlassian_reviews
                    .fail(key, commit.as_deref(), &error);
                Err(error)
            }
        },
    };
    changed(services, key);
    match (&result, &before) {
        // Nothing new to tell: the app's retry of a review of the diff alone ends so while the
        // agent still cannot read the branch.
        (Ok(after), Some(before)) if same_outcome(before, after) => {
            services.atlassian_reviews.forget_failure(key);
        }
        _ => notify(services, key, &result, told_as).await,
    }
    result
}

/// Whether a review saved again says what the one before it said: the same commit, read the same
/// way, with the same number and verdict.
fn same_outcome(before: &Value, after: &Value) -> bool {
    ["commit", "source", "score", "verdict"]
        .iter()
        .all(|field| before[*field] == after[*field])
}

/// Whether the user reads the app in English. Anything else, a missing setting included, is
/// Turkish, as the windows are.
pub(super) async fn english(services: &Services) -> bool {
    services
        .settings
        .read_file()
        .await
        .get("uiLanguage")
        .and_then(Value::as_str)
        == Some("english")
}

/// The OS notification of a review that ended: its title and body.
fn notification(key: &str, result: &Result<Value, String>, english: bool) -> (String, String) {
    match result {
        Ok(record) => {
            let name = match record["title"].as_str().map(str::trim) {
                Some(title) if !title.is_empty() => format!("{key} \u{b7} {title}"),
                _ => key.to_owned(),
            };
            let verdict = match (record["verdict"].as_str(), english) {
                (Some("ready"), true) => "ready to merge",
                (Some("ready"), false) => "birleştirmeye hazır",
                (Some("blocked"), true) => "not ready",
                (Some("blocked"), false) => "hazır değil",
                (_, true) => "changes suggested",
                (_, false) => "değişiklik öneriliyor",
            };
            let score = record["score"]
                .as_u64()
                .map_or_else(String::new, |score| format!("{score}/100, "));
            let title = if english {
                "Pull request reviewed"
            } else {
                "Pull request incelendi"
            };
            (title.to_owned(), format!("{name}\n{score}{verdict}"))
        }
        Err(error) => {
            let mut error = error.trim().to_owned();
            if error.chars().count() > NOTIFIED_ERROR {
                error = error.chars().take(NOTIFIED_ERROR).collect::<String>() + "\u{2026}";
            }
            let title = if english {
                "Pull request review did not finish"
            } else {
                "Pull request incelemesi bitmedi"
            };
            (title.to_owned(), format!("{key}\n{error}"))
        }
    }
}

/// Tell the user, in an OS notification, how a review ended. A failure that was told already for
/// this pull request is not told again, so a review the app keeps starting does not repeat itself.
/// `told_as` names the failure when its words differ from one time to the next.
async fn notify(
    services: &Services,
    key: &str,
    result: &Result<Value, String>,
    told_as: Option<&str>,
) {
    let reviews = &services.atlassian_reviews;
    match result {
        Ok(_) => reviews.forget_failure(key),
        Err(error) => {
            if !reviews.tell_failure(key, told_as.unwrap_or(error)) {
                return;
            }
        }
    }
    let (title, body) = notification(key, result, english(services).await);
    if let Err(error) = services.host.show_notification(&title, &body, None).await {
        tracing::debug!(%error, pull_request = %key, "could not tell of a review that ended");
    }
}

/// `GET_BITBUCKET_REVIEWS`: every review the app has, saved or under way, whether it reviews by
/// itself and how many of those reviews run at once.
pub(super) async fn get_reviews(ctx: Ctx, request: Envelope) -> HandlerResult {
    let reviews = ctx.services.atlassian_reviews.views();
    let auto_review = ctx.services.atlassian.auto_review();
    answer(
        &ctx,
        &request,
        Ok(json!({"reviews": reviews, "autoReview": auto_review, "atOnce": AT_ONCE})),
    );
    Ok(())
}

/// `SET_BITBUCKET_AUTO_REVIEW { enabled }`: the user's choice about reviews the app starts.
pub(super) async fn set_auto_review(ctx: Ctx, request: Envelope) -> HandlerResult {
    let enabled = request.payload_value("enabled").and_then(Value::as_bool);
    let result = match enabled {
        Some(enabled) => ctx.services.atlassian.set_auto_review(enabled),
        None => Err("enabled must be true or false".to_owned()),
    };
    // Turned off: the reviews that wait leave the line now, not when their turn would have come.
    ctx.services.atlassian_reviews.wake();
    // Turned on: the app looks at Bitbucket now, not at its next round.
    if enabled == Some(true) && result.is_ok() {
        ctx.services.atlassian_reviews.look_now();
    }
    answer(&ctx, &request, result);
    Ok(())
}

/// One automatic review, from its place in the line to its saved result.
async fn automatic(services: Arc<Services>, repo: Repo, id: u64, key: String) {
    let reviews = &services.atlassian_reviews;
    let reviewer = loop {
        // Asked for before the line is looked at, so a place freed in between is not missed.
        let turn = reviews.turn();
        // Turned off while this one waited: it does not start.
        if !services.atlassian.auto_review() {
            reviews.unqueue(&key);
            changed(&services, &key);
            line_moved(&services);
            return;
        }
        let reviewer = reviewer(&services);
        let name = reviewer.as_ref().map(|agent| agent.name.as_str());
        let now = crate::time::iso_now();
        match reviews.claim(&key, Reading::Copy.source(), name, &now, AT_ONCE) {
            Claim::Started => break reviewer,
            // The user started one themselves meanwhile: that one runs, this one does not.
            Claim::Gone => return,
            Claim::Wait => match reviews.resting() {
                // The gateway asked for a long wait: this one looks again once it has passed.
                Some(left) => tokio::select! {
                    () = turn => {}
                    () = tokio::time::sleep(left) => {}
                },
                None => tokio::select! {
                    () = turn => {}
                    () = tokio::time::sleep(LINE_LOOK) => {}
                },
            },
        }
    };
    // The ones still waiting are each one place nearer.
    line_moved(&services);
    if let Err(error) = run(
        &services,
        &repo,
        id,
        &key,
        Reading::Copy,
        reviewer.as_ref(),
        None,
    )
    .await
    {
        tracing::info!(%error, pull_request = %key, "an automatic review did not finish");
    }
}

/// Put one pull request in the line of automatic reviews when it has no review at its commit and
/// none waits or runs. The answer is its key when it was queued.
fn enqueue(services: &Arc<Services>, repo: Repo, id: u64, commit: Option<&str>) -> Option<String> {
    let key = reviews::key(&repo, id);
    let reviews = &services.atlassian_reviews;
    if !reviews.wants(&key, commit, crate::time::now_millis())
        || !reviews.queue(&key, &crate::time::iso_now())
    {
        return None;
    }
    changed(services, &key);
    tokio::spawn(automatic(Arc::clone(services), repo, id, key.clone()));
    Some(key)
}

/// The open pull requests of one dashboard page, as the board's rows name them: repository,
/// number, the commit the branch is at and how many comments it has. A row that names no
/// repository is left out.
fn listed(page: &Value) -> Vec<(Repo, u64, Option<String>, u64)> {
    page["values"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["state"].as_str().is_none_or(|state| state == "OPEN"))
        .filter_map(|row| {
            let repository = &row["toRef"]["repository"];
            let repo = Repo::new(
                repository["project"]["key"].as_str()?,
                repository["slug"].as_str()?,
            )
            .ok()?;
            let id = row["id"].as_u64().filter(|id| *id > 0)?;
            let commit = row["fromRef"]["latestCommit"].as_str().map(str::to_owned);
            let comments = row["properties"]["commentCount"].as_u64().unwrap_or(0);
            Some((repo, id, commit, comments))
        })
        .collect()
}

/// The app's own look at Bitbucket: the user's open pull requests in the board's two lists (the
/// first page of each, as the board shows), each put in the line when it has no review at its
/// commit. Then the saved reviews of the ones with comments have their open drafts compared with
/// what people said since ([`said::check_saved`]). The answer is the keys that were queued.
/// Nothing is asked of Bitbucket while automatic review is off, and nothing while it is not
/// connected.
pub(crate) async fn look(services: &Arc<Services>) -> Result<Vec<String>, String> {
    if !services.atlassian.auto_review() {
        return Ok(Vec::new());
    }
    let server = services.atlassian.server(Product::Bitbucket)?;
    let mut seen = std::collections::HashSet::new();
    let mut queued = Vec::new();
    let mut commented = Vec::new();
    // The two lists are asked for together. One that the server did not give does not take the
    // other with it: only when neither came is the look a failure.
    let [reviewing, opened] = WATCHED_ROLES;
    let (reviewing, opened) = tokio::join!(
        bitbucket::dashboard(&server, reviewing, 0),
        bitbucket::dashboard(&server, opened, 0),
    );
    let pages = match (reviewing, opened) {
        (Err(error), Err(_)) => return Err(error),
        (reviewing, opened) => [reviewing, opened],
    };
    for page in pages {
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                tracing::info!(%error, "one of the lists of pull requests did not come");
                continue;
            }
        };
        for (repo, id, commit, comments) in listed(&page) {
            if !seen.insert(reviews::key(&repo, id)) {
                continue;
            }
            if comments > 0 {
                commented.push((repo.clone(), id));
            }
            if queued.len() < MAX_QUEUED {
                queued.extend(enqueue(services, repo, id, commit.as_deref()));
            }
        }
    }
    // A few at a time: each is a request to Bitbucket and, when there is something new to compare,
    // one to the model.
    futures_util::stream::iter(commented)
        .for_each_concurrent(COMPARED_AT_ONCE, |(repo, id)| async move {
            let key = reviews::key(&repo, id);
            if let Err(error) = said::check_saved(services, &repo, id, &key, None).await {
                tracing::debug!(%error, pull_request = %key, "could not compare the drafts with the comments");
            }
        })
        .await;
    Ok(queued)
}

/// Review the user's open pull requests with no window open: look at Bitbucket a little after the
/// start, then every [`WATCH_EVERY`], and at once when automatic review is turned on or the
/// connection changes. Runs for as long as the app does.
pub(crate) async fn watch_pull_requests(services: Arc<Services>) {
    tokio::select! {
        () = tokio::time::sleep(WATCH_FIRST) => {}
        () = services.atlassian_reviews.asked_to_look() => {}
    }
    loop {
        match look(&services).await {
            Ok(queued) if !queued.is_empty() => {
                tracing::info!(count = queued.len(), "pull requests queued for a review");
            }
            Ok(_) => {}
            // Not connected, or the server could not be reached: the next round tries again.
            Err(error) => tracing::debug!(%error, "could not look at the pull requests"),
        }
        tokio::select! {
            () = tokio::time::sleep(WATCH_EVERY) => {}
            () = services.atlassian_reviews.asked_to_look() => {}
        }
    }
}

/// `QUEUE_BITBUCKET_REVIEWS { pullRequests: [{ projectKey, slug, id, commit? }] }`: the board lists
/// these pull requests; review the ones that have no review at their commit. Answers at once with
/// the keys that were put in the line; the reviews follow as `BITBUCKET_REVIEW_CHANGED`. With
/// automatic review off nothing is queued.
pub(super) async fn queue_reviews(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let services = &ctx.services;
        if !services.atlassian.auto_review() {
            return Ok(json!({"status":"ok","autoReview":false,"queued":[]}));
        }
        // Not connected: said once here, not once per pull request.
        services.atlassian.server(Product::Bitbucket)?;
        let named = request
            .payload_value("pullRequests")
            .and_then(Value::as_array)
            .ok_or("pullRequests must be a list")?;
        let mut queued = Vec::new();
        for entry in named.iter().take(MAX_NAMED) {
            if queued.len() == MAX_QUEUED {
                break;
            }
            let repo = Repo::new(
                entry["projectKey"].as_str().unwrap_or_default(),
                entry["slug"].as_str().unwrap_or_default(),
            )?;
            let id = entry["id"]
                .as_u64()
                .filter(|id| *id > 0)
                .ok_or("id is required")?;
            if let Some(key) = enqueue(services, repo, id, entry["commit"].as_str()) {
                queued.push(json!(key));
            }
        }
        Ok(json!({"status":"ok","autoReview":true,"queued":queued}))
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// `REVIEW_BITBUCKET_PULL_REQUEST`: the user asked for a review now. Drafts of review comments,
/// never posted by this request; the answer is the saved review.
///
/// The built-in agent reads the branch (`source: "agent"`): in a checkout of the clone that
/// `workingDir` names, or without one in the app's own copy of the repository. With `teamId`, the
/// agents of that team template of the user's read it, each the whole pull request, and the saved
/// review names the team (`team`). With `diffOnly`, the model reads the diff alone (`source:
/// "model"`), as it also does when the agent could not review (`fallback` says why); a team cannot
/// read the diff alone, so the two together are refused.
pub(super) async fn review_pull_request(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let services = &ctx.services;
        let (repo, id) = named_pull_request(&request)?;
        services.atlassian.server(Product::Bitbucket)?;
        let team = match request.payload_value("teamId") {
            None | Some(Value::Null) => None,
            Some(Value::String(team)) if !team.trim().is_empty() => {
                if request.payload_bool("diffOnly") == Some(true) {
                    return Err(
                        "A team reads the branch, so it cannot review the diff alone.".to_owned(),
                    );
                }
                Some(services.native.review_team(team.trim())?)
            }
            Some(_) => return Err("teamId must name a team template.".to_owned()),
        };
        let clone = match request.payload_non_empty_str("workingDir") {
            None => None,
            Some(working_dir) => {
                let (_, found_repo, found) = repository_of(&ctx, folder(&request)?).await?;
                if found_repo != repo {
                    return Err("That folder is a clone of another repository.".to_owned());
                }
                Some((working_dir, remote_name(&found)?.to_owned()))
            }
        };
        let reading = match &clone {
            Some((working_dir, remote)) => Reading::Clone {
                working_dir,
                remote,
            },
            None if request.payload_bool("diffOnly") == Some(true) => Reading::Diff,
            None => Reading::Copy,
        };
        let reviewer = reviewer(services);
        let key = reviews::key(&repo, id);
        services.atlassian_reviews.start(
            &key,
            reading.source(),
            reviewer.as_ref().map(|agent| agent.name.as_str()),
            &crate::time::iso_now(),
        )?;
        if let Some(team) = &team {
            services.atlassian_reviews.set_team(&key, &team.snapshot);
        }
        // If this pull request was waiting in the line, the ones behind it moved up.
        line_moved(services);
        let mut record = run(
            services,
            &repo,
            id,
            &key,
            reading,
            reviewer.as_ref(),
            team.as_ref(),
        )
        .await?;
        record["status"] = json!("ok");
        Ok(record)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// `DELETE_BITBUCKET_REVIEW_DRAFTS { projectKey, slug, id, draftIds, remember?, reviewedAt? }`: the
/// user discarded drafts of the saved review. Its number, verdict and counts are worked out again
/// from the drafts that are left (posted ones count); its summary stays. With `remember`
/// (discarded one by one as not worth raising), the next reviews of the pull request are told not
/// to raise them again. `reviewedAt` names the review the numbers are of: when another review was
/// saved since, nothing is discarded, since its numbers are other findings.
pub(super) async fn delete_review_drafts(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (repo, id) = named_pull_request(&request)?;
        let drafts = request
            .payload_value("draftIds")
            .and_then(Value::as_array)
            .ok_or("draftIds must be a list")?
            .iter()
            .map(|draft| draft.as_u64().ok_or("draftIds must be numbers"))
            .collect::<Result<Vec<_>, _>>()?;
        let key = reviews::key(&repo, id);
        let remember = request.payload_bool("remember") == Some(true);
        let reviewed_at = request.payload_non_empty_str("reviewedAt");
        ctx.services
            .atlassian_reviews
            .discard(&key, &drafts, remember, reviewed_at)?;
        changed(&ctx.services, &key);
        Ok(json!({"status":"ok","review":ctx.services.atlassian_reviews.view(&key)}))
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// `CHECK_BITBUCKET_REVIEW_DRAFTS { projectKey, slug, id }`: before the user posts drafts,
/// compare the saved review's open drafts with what people said on the pull request since the last
/// comparison, and answer the review as it is now. A comparison that fails is said as the error;
/// the review stays as it was.
pub(super) async fn check_review_drafts(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let (repo, id) = named_pull_request(&request)?;
        let key = reviews::key(&repo, id);
        let marked = said::check_saved(&ctx.services, &repo, id, &key, None).await?;
        Ok(json!({
            "status": "ok",
            "marked": marked,
            "review": ctx.services.atlassian_reviews.view(&key),
        }))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, HostCall, TestRig};

    async fn request(rig: &TestRig, kind: MessageType, payload: Value) -> Envelope {
        let before = rig.sink.sent_to("main").len();
        rig.router()
            .handle("main", envelope(kind.as_str(), Some("r1"), payload))
            .await;
        rig.sink
            .sent_to("main")
            .split_off(before)
            .into_iter()
            .find(|e| e.kind != "BRIDGE_READY")
            .expect("an answer")
    }

    async fn connect(rig: &TestRig) {
        request(
            rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"bitbucket","url":"https://bitbucket.example.com"}),
        )
        .await;
    }

    #[tokio::test]
    async fn nothing_is_reviewed_without_a_connection_or_with_a_bad_name() {
        let rig = TestRig::new();
        // A new install starts on the company's Bitbucket address; clearing it is "no address".
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"bitbucket","url":null}),
        )
        .await;
        let named =
            json!({"pullRequests":[{"projectKey":"PRJ","slug":"app","id":1,"commit":"abc"}]});
        for (kind, body) in [
            (MessageType::QUEUE_BITBUCKET_REVIEWS, named.clone()),
            (
                MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
                json!({"projectKey":"PRJ","slug":"app","id":1}),
            ),
            (
                MessageType::SET_BITBUCKET_AUTO_REVIEW,
                json!({"enabled":false}),
            ),
        ] {
            assert_eq!(request(&rig, kind, body).await.kind, "ERROR", "{kind:?}");
        }
        connect(&rig).await;
        for body in [
            json!({"pullRequests":[{"projectKey":"PRJ/x","slug":"app","id":1}]}),
            json!({"pullRequests":[{"projectKey":"PRJ","slug":"..","id":1}]}),
            json!({"pullRequests":[{"projectKey":"PRJ","slug":"app","id":0}]}),
            json!({"pullRequests":"all"}),
        ] {
            let refused = request(&rig, MessageType::QUEUE_BITBUCKET_REVIEWS, body.clone()).await;
            assert_eq!(refused.kind, "ERROR", "{body}");
        }
        assert!(rig.services.atlassian_reviews.views().is_empty());
    }

    #[tokio::test]
    async fn with_automatic_review_off_nothing_is_put_in_the_line() {
        let rig = TestRig::new();
        connect(&rig).await;
        let on = request(&rig, MessageType::GET_BITBUCKET_REVIEWS, json!({})).await;
        assert_eq!(on.payload.unwrap()["autoReview"], true);
        let off = request(
            &rig,
            MessageType::SET_BITBUCKET_AUTO_REVIEW,
            json!({"enabled":false}),
        )
        .await;
        assert_eq!(off.payload.unwrap()["bitbucket"]["autoReview"], false);
        let answer = request(
            &rig,
            MessageType::QUEUE_BITBUCKET_REVIEWS,
            json!({"pullRequests":[{"projectKey":"PRJ","slug":"app","id":1,"commit":"abc"}]}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(answer["autoReview"], false);
        assert_eq!(answer["queued"], json!([]));
        assert!(rig.services.atlassian_reviews.views().is_empty());
        // Turning it on again writes nothing but the absence of "off".
        let on = request(
            &rig,
            MessageType::SET_BITBUCKET_AUTO_REVIEW,
            json!({"enabled":true}),
        )
        .await;
        assert_eq!(on.payload.unwrap()["bitbucket"]["autoReview"], true);
    }

    #[tokio::test]
    async fn a_pull_request_reviewed_at_its_commit_is_not_queued_again_and_its_drafts_can_go() {
        let rig = TestRig::new();
        connect(&rig).await;
        let repo = Repo::new("PRJ", "app").unwrap();
        let key = reviews::key(&repo, 1);
        let record = reviews::record(
            &repo,
            1,
            &json!({"title":"T","fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"S","score":88,"drafts":[{"text":"a","severity":"nit"},{"text":"b","severity":"risk"}]}),
            By {
                source: "model",
                agent: Some(REVIEWER_AGENT),
                fallback: None,
                audit: None,
                team: None,
            },
            None,
            "2026-11-13T09:00:00Z",
        );
        rig.services.atlassian_reviews.finish(&key, record).unwrap();
        let answer = request(
            &rig,
            MessageType::QUEUE_BITBUCKET_REVIEWS,
            json!({"pullRequests":[{"projectKey":"PRJ","slug":"app","id":1,"commit":"abc"}]}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(answer["queued"], json!([]));

        let listed = request(&rig, MessageType::GET_BITBUCKET_REVIEWS, json!({}))
            .await
            .payload
            .unwrap();
        assert_eq!(listed["reviews"][&key]["state"], "done");
        assert_eq!(listed["reviews"][&key]["review"]["score"], 87);

        let before = rig.sink.broadcasts().len();
        let left = request(
            &rig,
            MessageType::DELETE_BITBUCKET_REVIEW_DRAFTS,
            json!({"projectKey":"PRJ","slug":"app","id":1,"draftIds":[1]}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(
            left["review"]["review"]["drafts"],
            json!([{"text":"b","severity":"risk","id":2}])
        );
        assert_eq!(left["review"]["review"]["score"], 88);
        let pushed = rig.sink.broadcasts().split_off(before);
        assert!(pushed
            .iter()
            .any(|envelope| envelope.kind == "BITBUCKET_REVIEW_CHANGED"));

        // Numbers named as those of a review that is no longer the saved one discard nothing:
        // they would be other findings of the review that replaced it.
        let stale = request(
            &rig,
            MessageType::DELETE_BITBUCKET_REVIEW_DRAFTS,
            json!({"projectKey":"PRJ","slug":"app","id":1,"draftIds":[2],"reviewedAt":"2026-11-12T09:00:00Z"}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(
            stale["review"]["review"]["drafts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let own = request(
            &rig,
            MessageType::DELETE_BITBUCKET_REVIEW_DRAFTS,
            json!({"projectKey":"PRJ","slug":"app","id":1,"draftIds":[2],"reviewedAt":"2026-11-13T09:00:00Z"}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(own["review"]["review"]["drafts"], json!([]));
        assert_eq!(own["review"]["review"]["score"], 100);
    }

    /// A Bitbucket server and a model gateway in one: every pull request has the same diff and
    /// can be merged, and the model answers only once the test lets it.
    struct Fake {
        base: String,
        /// The model requests that arrived.
        arrived: Arc<std::sync::atomic::AtomicUsize>,
        release: tokio::sync::watch::Sender<bool>,
        /// How many model requests are still answered 429 before one is answered.
        busy: Arc<std::sync::atomic::AtomicUsize>,
        /// The `Retry-After` of those 429s, in seconds.
        wait: Arc<std::sync::atomic::AtomicU64>,
        /// The bodies of the model requests that arrived, in order.
        asked: Arc<std::sync::Mutex<Vec<String>>>,
    }

    fn sample_diff() -> Value {
        json!({"diffs":[{"destination":{"toString":"src/a.rs"},"hunks":[{
            "sourceLine":1,"sourceSpan":2,"destinationLine":1,"destinationSpan":3,
            "segments":[
                {"type":"CONTEXT","lines":[{"source":1,"destination":1,"line":"fn a() {"}]},
                {"type":"REMOVED","lines":[{"source":2,"destination":2,"line":"    old();"}]},
                {"type":"ADDED","lines":[
                    {"source":3,"destination":2,"line":"    new();"},
                    {"source":3,"destination":3,"line":"    more();"}]}]}]}]})
    }

    fn reviewers_reply() -> String {
        json!({"summary":"Fine.","score":90,"comments":[
            {"text":"rename this","severity":"nit","path":"src/a.rs","line":2,"lineType":"ADDED"}
        ]})
        .to_string()
    }

    /// The reply as a stream: the model's thinking first, then the answer in two pieces.
    fn stream() -> String {
        let reply = reviewers_reply();
        let (first, second) = reply.split_at(reply.len() / 2);
        let frame = |delta: Value, finish: Value| {
            format!(
                "data: {}\n\n",
                json!({"choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
            )
        };
        format!(
            "{}{}{}data: [DONE]\n\n",
            frame(json!({"reasoning_content":"thinking"}), Value::Null),
            frame(json!({"content":first}), Value::Null),
            frame(json!({"content":second}), json!("stop")),
        )
    }

    async fn fake() -> Fake {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let arrived = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (release, released) = tokio::sync::watch::channel(false);
        let counted = arrived.clone();
        let busy = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let limited = busy.clone();
        let wait = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let asked = wait.clone();
        let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = bodies.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let counted = counted.clone();
                let limited = limited.clone();
                let asked = asked.clone();
                let kept = kept.clone();
                let mut released = released.clone();
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let mut chunk = [0_u8; 4096];
                    let (path, body) = loop {
                        let read = socket.read(&mut chunk).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        bytes.extend_from_slice(&chunk[..read]);
                        let text = String::from_utf8_lossy(&bytes);
                        let Some((head, body)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let length = head
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break (
                                head.split_whitespace().nth(1).unwrap_or("").to_owned(),
                                body.to_owned(),
                            );
                        }
                    };
                    let left = limited.load(Ordering::SeqCst);
                    if path.ends_with("/chat/completions")
                        && left > 0
                        && limited
                            .compare_exchange(left, left - 1, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok()
                    {
                        let body = r#"{"error":{"message":"Too many requests"}}"#;
                        let seconds = asked.load(Ordering::SeqCst);
                        let _ = socket
                            .write_all(
                                format!(
                                    "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {seconds}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                    body.len()
                                )
                                .as_bytes(),
                            )
                            .await;
                        return;
                    }
                    let (kind, body) = if path.ends_with("/chat/completions") {
                        kept.lock().unwrap().push(body);
                        counted.fetch_add(1, Ordering::SeqCst);
                        let _ = released.wait_for(|released| *released).await;
                        ("text/event-stream", stream())
                    } else if path.contains("/dashboard/pull-requests") {
                        // Both lists name pull request 2; a merged one is not reviewed.
                        let row = |id: u64, state: &str| {
                            json!({"id":id,"state":state,"title":"T",
                                "fromRef":{"latestCommit":"abc1234"},
                                "toRef":{"repository":{"slug":"app","project":{"key":"PRJ"}}}})
                        };
                        let values = if path.contains("role=REVIEWER") {
                            json!([row(1, "OPEN"), row(2, "OPEN"), row(3, "MERGED")])
                        } else {
                            json!([row(2, "OPEN")])
                        };
                        ("application/json", json!({"values":values}).to_string())
                    } else if path.contains("/changes?") {
                        // What changed between two commits of the branch: another file than the
                        // one the reviewer comments on.
                        (
                            "application/json",
                            json!({"values":[{"path":{"toString":"src/other.rs"}}],"isLastPage":true})
                                .to_string(),
                        )
                    } else if path.contains("/diff") {
                        ("application/json", sample_diff().to_string())
                    } else if path.ends_with("/merge") {
                        (
                            "application/json",
                            json!({"canMerge":true,"conflicted":false,"vetoes":[]}).to_string(),
                        )
                    } else {
                        (
                            "application/json",
                            json!({"title":"T","description":"D",
                                "fromRef":{"id":"refs/heads/feature","displayId":"feature","latestCommit":"abc1234"},
                                "toRef":{"displayId":"main"}})
                            .to_string(),
                        )
                    };
                    let _ = socket
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nX-AUSERNAME: ada\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        Fake {
            base,
            arrived,
            release,
            busy,
            wait,
            asked: bodies,
        }
    }

    /// A rig whose Bitbucket and model are the fake.
    async fn rig_with(fake: &Fake) -> TestRig {
        let rig = TestRig::new();
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product":"bitbucket","url":fake.base}),
        )
        .await;
        rig.services
            .native
            .config
            .update(&json!({
                "endpoint": format!("{}/v1/chat/completions", fake.base),
                "model": "fixture",
                "apiKey": "mock-only",
                "embeddingModel": null,
            }))
            .unwrap();
        rig
    }

    fn child_agents_at_once(rig: &TestRig, value: u32) {
        use crate::native::delegation::concurrency;
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            rig.paths.data_dir().join("settings.js"),
            format!("export default {};", json!({(concurrency::SETTING): value})),
        )
        .unwrap();
    }

    async fn until(what: impl Fn() -> bool) {
        tokio::time::timeout(std::time::Duration::from_secs(60), async {
            while !what() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("in time");
    }

    fn named(ids: std::ops::RangeInclusive<u64>) -> Value {
        let named: Vec<Value> = ids
            .map(|id| json!({"projectKey":"PRJ","slug":"app","id":id,"commit":"abc1234"}))
            .collect();
        json!({"pullRequests": named})
    }

    /// What the windows were told of one pull request's review, in order.
    fn pushed(rig: &TestRig, key: &str) -> Vec<Value> {
        rig.sink
            .broadcasts()
            .into_iter()
            .filter(|envelope| envelope.kind == "BITBUCKET_REVIEW_CHANGED")
            .filter_map(|envelope| envelope.payload)
            .filter(|view| view["key"] == key)
            .collect()
    }

    #[tokio::test]
    async fn the_app_looks_at_bitbucket_by_itself_and_tells_when_each_review_ended() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let reviews = &rig.services.atlassian_reviews;
        fake.release.send(true).unwrap();

        // No window asked: the app's own look finds the open pull requests of both lists, once each.
        let queued = look(&rig.services).await.unwrap();
        assert_eq!(queued, ["PRJ/app/1", "PRJ/app/2"]);
        until(|| {
            ["PRJ/app/1", "PRJ/app/2"]
                .iter()
                .all(|key| reviews.view(key)["state"] == "done")
        })
        .await;
        let told = || -> Vec<(String, String)> {
            let mut told: Vec<_> = rig
                .host
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    HostCall::ShowNotification(title, body, session) => {
                        assert_eq!(session, None);
                        Some((title, body))
                    }
                    _ => None,
                })
                .collect();
            told.sort();
            told
        };
        until(|| told().len() == 2).await;
        let told = told();
        // One small thing: 98, worked out from the comment; the 90 the model wrote is not read.
        assert_eq!(
            told,
            [
                (
                    "Pull request incelendi".to_owned(),
                    "PRJ/app/1 \u{b7} T\n98/100, birleştirmeye hazır".to_owned()
                ),
                (
                    "Pull request incelendi".to_owned(),
                    "PRJ/app/2 \u{b7} T\n98/100, birleştirmeye hazır".to_owned()
                ),
            ]
        );

        // Reviewed at their commit: the next look queues nothing.
        assert!(look(&rig.services).await.unwrap().is_empty());
        // Turned off: nothing is asked of Bitbucket at all.
        rig.services.atlassian.set_auto_review(false).unwrap();
        assert!(look(&rig.services).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn without_a_connection_the_look_says_so_and_queues_nothing() {
        let rig = TestRig::new();
        assert!(look(&rig.services).await.is_err());
        assert!(rig.services.atlassian_reviews.queued().is_empty());
    }

    #[test]
    fn a_notification_names_the_pull_request_and_the_verdict_or_the_failure() {
        let record = json!({"title":"  Fix login ","score":42,"verdict":"blocked"});
        assert_eq!(
            notification("PRJ/app/7", &Ok(record), true),
            (
                "Pull request reviewed".to_owned(),
                "PRJ/app/7 \u{b7} Fix login\n42/100, not ready".to_owned()
            )
        );
        let untitled = json!({"verdict":"changes"});
        assert_eq!(
            notification("PRJ/app/7", &Ok(untitled), false).1,
            "PRJ/app/7\ndeğişiklik öneriliyor"
        );
        let long = "x".repeat(500);
        let (title, body) = notification("PRJ/app/7", &Err(long), true);
        assert_eq!(title, "Pull request review did not finish");
        assert_eq!(body.chars().count(), "PRJ/app/7\n".chars().count() + 201);
        assert!(body.ends_with('\u{2026}'));
    }

    #[test]
    fn a_failure_is_told_once_until_a_review_saves() {
        let reviews = reviews::Reviews::at(std::path::Path::new("unused.json"));
        assert!(reviews.tell_failure("PRJ/app/1", "down"));
        assert!(!reviews.tell_failure("PRJ/app/1", "down"));
        assert!(reviews.tell_failure("PRJ/app/1", "refused"));
        assert!(reviews.tell_failure("PRJ/app/2", "down"));
        reviews.forget_failure("PRJ/app/1");
        assert!(reviews.tell_failure("PRJ/app/1", "refused"));
    }

    #[tokio::test]
    async fn turning_automatic_review_on_asks_for_a_look_now() {
        let rig = TestRig::new();
        request(
            &rig,
            MessageType::SET_BITBUCKET_AUTO_REVIEW,
            json!({"enabled": true}),
        )
        .await;
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            rig.services.atlassian_reviews.asked_to_look(),
        )
        .await
        .expect("a look was asked for");
    }

    #[tokio::test]
    async fn automatic_reviews_run_one_at_a_time_and_each_says_what_it_is_doing() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let reviews = &rig.services.atlassian_reviews;
        // However many child agents the user lets a chat run, the reviews go one by one.
        child_agents_at_once(&rig, 3);
        let keys = ["PRJ/app/1", "PRJ/app/2", "PRJ/app/3", "PRJ/app/4"];
        let answer = request(&rig, MessageType::QUEUE_BITBUCKET_REVIEWS, named(1..=4))
            .await
            .payload
            .unwrap();
        assert_eq!(answer["queued"], json!(keys));

        // The first is with the model, and the others wait in their order.
        until(|| fake.arrived.load(Ordering::SeqCst) == 1).await;
        let view = reviews.view("PRJ/app/1");
        assert_eq!(view["state"], "reviewing");
        assert_eq!(view["stage"], "model");
        assert_eq!(view["source"], "model");
        assert!(view["stageSince"].is_string());
        assert_eq!(view["diffStats"], json!({"files":1,"added":2,"removed":1}));
        let listed = request(&rig, MessageType::GET_BITBUCKET_REVIEWS, json!({}))
            .await
            .payload
            .unwrap();
        assert_eq!(listed["atOnce"], 1);
        for (key, position) in keys[1..].iter().zip(1..) {
            let waiting = &listed["reviews"][key];
            assert_eq!(waiting["state"], "queued", "{key}");
            assert_eq!(waiting["position"], position, "{key}");
            assert!(waiting["queuedAt"].is_string());
            assert!(waiting.get("restUntil").is_none());
        }

        // One the user asks for starts at once beside it and takes no place: the second still
        // waits while it runs.
        let router = rig.router();
        let asked = router.handle(
            "main",
            envelope(
                MessageType::REVIEW_BITBUCKET_PULL_REQUEST.as_str(),
                Some("r9"),
                json!({"projectKey":"PRJ","slug":"app","id":5}),
            ),
        );
        let meanwhile = async {
            until(|| fake.arrived.load(Ordering::SeqCst) == 2).await;
            assert_eq!(reviews.view("PRJ/app/5")["state"], "reviewing");
            assert_eq!(reviews.view("PRJ/app/2")["state"], "queued");
            fake.release.send(true).unwrap();
        };
        tokio::join!(asked, meanwhile);
        until(|| keys.iter().all(|key| reviews.view(key)["state"] == "done")).await;
        assert_eq!(fake.arrived.load(Ordering::SeqCst), 5);

        for key in keys.iter().chain(["PRJ/app/5"].iter()) {
            let saved = reviews.stored(key).unwrap();
            // One small thing: 98, worked out from it, not the 90 the reviewer wrote.
            assert_eq!(saved["score"], 98, "{key}");
            // The agent was to read the branch, and this test has no helper program for it: the
            // diff was read instead, and the review says why.
            assert_eq!(saved["source"], "model");
            assert!(
                saved["fallback"]
                    .as_str()
                    .is_some_and(|why| why.contains("helper program is missing")),
                "{key}: {saved}"
            );
            assert_eq!(saved["commit"], "abc1234");
            // Asked for beside the model, and in the record all the same.
            assert_eq!(saved["merge"]["canMerge"], true, "{key}");
            assert_eq!(saved["drafts"][0]["anchor"]["path"], "src/a.rs");
            assert!(saved["durationMs"].is_u64(), "{key}: {saved}");
        }

        // The windows saw the first review go through its stages, and how much of the reply came.
        let told = pushed(&rig, "PRJ/app/1");
        let steps: Vec<&str> = told
            .iter()
            .map(|view| {
                view["stage"]
                    .as_str()
                    .unwrap_or(view["state"].as_str().unwrap())
            })
            .collect();
        let mut expected = ["queued", "pullRequest", "model", "drafts", "done"].iter();
        let mut next = expected.next();
        for step in &steps {
            if Some(step) == next {
                next = expected.next();
            }
        }
        assert_eq!(next, None, "{steps:?}");
        let received: Vec<u64> = told
            .iter()
            .filter_map(|view| view["received"].as_u64())
            .collect();
        assert!(!received.is_empty(), "{told:?}");
        let whole = ("thinking".len() + reviewers_reply().len()) as u64;
        assert!(received.iter().all(|chars| (0..=whole).contains(chars)));
        // Each telling of the reply says when the provider last sent anything.
        assert!(told
            .iter()
            .filter(|view| view.get("received").is_some())
            .all(|view| view["heardAt"].is_string()));
        // The fourth was told its place while it waited, then ran when a place was free.
        let fourth = pushed(&rig, "PRJ/app/4");
        assert_eq!(fourth[0]["state"], "queued");
        assert_eq!(fourth[0]["position"], 4);
        assert!(fourth.iter().any(|view| view["position"] == 1));
        assert_eq!(fourth.last().unwrap()["state"], "done");
    }

    #[tokio::test]
    async fn a_review_of_the_diff_alone_is_asked_for_by_name_and_has_no_fallback() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        fake.release.send(true).unwrap();
        let answer = request(
            &rig,
            MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
            json!({"projectKey":"PRJ","slug":"app","id":6,"diffOnly":true}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(answer["source"], "model");
        assert!(answer.get("fallback").is_none(), "{answer}");
        let told = pushed(&rig, "PRJ/app/6");
        assert!(told
            .iter()
            .filter(|view| view["state"] == "reviewing")
            .all(|view| view["source"] == "model"));
        // Without the name, the agent is to read the branch: the review starts as the agent's.
        let rig = rig_with(&fake).await;
        let answer = request(
            &rig,
            MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
            json!({"projectKey":"PRJ","slug":"app","id":7}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(answer["source"], "model");
        assert!(answer["fallback"].is_string(), "{answer}");
        assert_eq!(pushed(&rig, "PRJ/app/7")[0]["source"], "agent");
    }

    #[tokio::test]
    async fn a_review_again_at_the_same_commit_is_told_what_the_last_one_found() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        fake.release.send(true).unwrap();
        let ask = || {
            request(
                &rig,
                MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
                json!({"projectKey":"PRJ","slug":"app","id":6,"diffOnly":true}),
            )
        };
        let first = ask().await.payload.unwrap();
        assert_eq!(first["status"], "ok", "{first}");
        let second = ask().await.payload.unwrap();
        assert_eq!(second["status"], "ok", "{second}");
        let asked = fake.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 2);
        // The first review had nothing before it; the second checks what the first found.
        assert!(!asked[0].contains("same commit"), "{}", asked[0]);
        assert!(
            asked[1].contains("earlier review of this same commit"),
            "{}",
            asked[1]
        );
        assert!(
            asked[1].contains("src/a.rs:2 (nit): rename this"),
            "{}",
            asked[1]
        );
        // The second said what the first said: the user is told once.
        let told = rig
            .host
            .calls()
            .into_iter()
            .filter(|call| matches!(call, HostCall::ShowNotification(..)))
            .count();
        assert_eq!(told, 1);
    }

    #[tokio::test]
    async fn a_review_after_a_fix_checks_the_last_findings_and_adds_nothing_small_to_unchanged_code(
    ) {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        fake.release.send(true).unwrap();
        let repo = Repo::new("PRJ", "app").unwrap();
        let key = reviews::key(&repo, 6);
        // The agent reviewed an earlier commit of the branch and found a risk, which the user
        // posted. The branch moved on since; Bitbucket says only `src/other.rs` changed.
        let earlier = |source: &'static str| {
            reviews::record(
                &repo,
                6,
                &json!({"title":"T","fromRef":{"latestCommit":"0123abc4567"}}),
                json!({"summary":"S","drafts":[
                    {"text":"may be empty","severity":"risk","anchor":{"path":"src/a.rs","line":2,"lineType":"ADDED"},"posted":true,"commentId":9}
                ]}),
                By {
                    source,
                    agent: Some(REVIEWER_AGENT),
                    fallback: None,
                    audit: None,
                    team: None,
                },
                None,
                "2026-11-13T09:00:00Z",
            )
        };
        let ask = || {
            request(
                &rig,
                MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
                json!({"projectKey":"PRJ","slug":"app","id":6,"diffOnly":true}),
            )
        };
        rig.services
            .atlassian_reviews
            .finish(&key, earlier("agent"))
            .unwrap();
        let after = ask().await.payload.unwrap();
        assert_eq!(after["status"], "ok", "{after}");
        let asked = fake.asked.lock().unwrap().clone();
        assert!(
            asked[0]
                .contains("The app reviewed an earlier commit of this pull request (0123abc4567)"),
            "{}",
            asked[0]
        );
        assert!(
            asked[0].contains("No file of the pull request changed since"),
            "{}",
            asked[0]
        );
        assert!(
            asked[0].contains("src/a.rs:2 (risk): may be empty"),
            "{}",
            asked[0]
        );
        // The reviewer's one finding is new, small and in a file that did not change since: it is
        // left out, and the review says so. The earlier risk is gone, since it was not found again.
        assert_eq!(after["drafts"], json!([]), "{after}");
        assert_eq!(after["heldBack"], 1);
        assert_eq!(after["score"], 100);
        assert_eq!(after["previous"]["commit"], "0123abc4567");
        assert_eq!(after["previous"]["score"], 88);
        assert_eq!(after["previous"]["gone"], 1);
        assert_eq!(after["previous"]["kept"], 0);

        // After a review that read the diff alone, the code is read for the first time: nothing is
        // left out.
        rig.services
            .atlassian_reviews
            .finish(&key, earlier("model"))
            .unwrap();
        let first_read = ask().await.payload.unwrap();
        assert_eq!(
            first_read["drafts"].as_array().unwrap().len(),
            1,
            "{first_read}"
        );
        assert!(first_read.get("heldBack").is_none(), "{first_read}");
        assert_eq!(first_read["previous"]["new"], 1);
    }

    #[tokio::test]
    async fn a_pull_request_names_the_user_the_token_belongs_to() {
        // Bitbucket names the user in every answer's header; the page finds their own verdict by it.
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let answer = request(
            &rig,
            MessageType::GET_BITBUCKET_PULL_REQUEST,
            json!({"projectKey":"PRJ","slug":"app","id":9}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(answer["me"], "ada", "{answer}");
        assert_eq!(answer["pullRequest"]["title"], "T");
    }

    #[tokio::test]
    async fn the_review_of_the_diff_waits_out_an_outage_and_ends_only_on_a_refusal() {
        use std::sync::atomic::AtomicU32;
        use std::sync::Mutex;
        // A gateway busy far more times than a broken reply may repeat: each failure is waited
        // out, said before the wait, and the review is the reply that comes at last.
        let tries = AtomicU32::new(0);
        let told = Mutex::new(Vec::new());
        let again = AtomicU32::new(0);
        let reply = ask_until_reviewed(
            || {
                let tried = tries.fetch_add(1, Ordering::SeqCst);
                async move {
                    if tried < 14 {
                        Err("Provider returned HTTP 429.".to_owned())
                    } else {
                        Ok(reviewers_reply())
                    }
                }
            },
            |error: &str, attempt, kind, _| {
                told.lock().unwrap().push((error.to_owned(), attempt, kind));
            },
            || {
                again.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await
        .unwrap();
        assert_eq!(reply, reviewers_reply());
        let told = told.into_inner().unwrap();
        assert_eq!(told.len(), 14);
        assert_eq!(told[0], ("Provider returned HTTP 429.".into(), 1, "rate"));
        assert_eq!(told[13].1, 14);
        assert_eq!(again.load(Ordering::SeqCst), 14);

        // A refusal is not asked again: a bad key stays bad however long the review waits.
        let tries = AtomicU32::new(0);
        let error = ask_until_reviewed(
            || {
                tries.fetch_add(1, Ordering::SeqCst);
                async { Err::<String, _>("Provider returned HTTP 401.".to_owned()) }
            },
            |_: &str, _, _, _| panic!("a refusal is not waited for"),
            || {},
        )
        .await
        .unwrap_err();
        assert_eq!(error, "Provider returned HTTP 401.");
        assert_eq!(tries.load(Ordering::SeqCst), 1);

        // A broken reply goes again a bounded number of times in a row, then ends the review.
        let tries = AtomicU32::new(0);
        let error = ask_until_reviewed(
            || {
                tries.fetch_add(1, Ordering::SeqCst);
                async { Err::<String, _>("Provider returned malformed JSON.".to_owned()) }
            },
            |_: &str, _, _, _| {},
            || {},
        )
        .await
        .unwrap_err();
        assert_eq!(error, "Provider returned malformed JSON.");
        assert_eq!(tries.load(Ordering::SeqCst), 11);

        // A reply with no review in it is asked for again, and the last one stands as it is.
        let tries = AtomicU32::new(0);
        let reply = ask_until_reviewed(
            || {
                tries.fetch_add(1, Ordering::SeqCst);
                async { Ok::<_, String>("I could not review this.".to_owned()) }
            },
            |_: &str, _, _, _| panic!("a reply is not waited for"),
            || {},
        )
        .await
        .unwrap();
        assert_eq!(reply, "I could not review this.");
        assert_eq!(tries.load(Ordering::SeqCst), REPLY_TRIES);
    }

    #[tokio::test]
    async fn a_busy_gateway_does_not_end_a_review_and_the_board_is_told_it_waits() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        fake.release.send(true).unwrap();
        // More 429s than one request tries: the review's own wait takes over from the provider's.
        fake.busy.store(5, Ordering::SeqCst);
        let answer = request(
            &rig,
            MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
            json!({"projectKey":"PRJ","slug":"app","id":8,"diffOnly":true}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(answer["status"], "ok", "{answer}");
        assert_eq!(fake.busy.load(Ordering::SeqCst), 0);
        let told = pushed(&rig, "PRJ/app/8");
        let waiting = told
            .iter()
            .find_map(|view| view.get("waiting"))
            .expect("a view that says the review waits");
        assert_eq!(waiting["kind"], "rate", "{waiting}");
        assert_eq!(waiting["attempt"], 1);
        assert!(
            waiting["error"].as_str().unwrap().contains("429"),
            "{waiting}"
        );
        assert!(waiting["retryAt"].is_string());
        // Asked again, the review says so: the last view while it reviews no longer waits.
        let last = told
            .iter()
            .rev()
            .find(|view| view["state"] == "reviewing")
            .unwrap();
        assert!(last.get("waiting").is_none(), "{last}");
        assert!(rig.services.atlassian_reviews.view("PRJ/app/8")["waiting"].is_null());
    }

    #[tokio::test]
    async fn a_long_wait_asked_by_the_gateway_stops_the_review_and_rests_the_line() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let reviews = &rig.services.atlassian_reviews;
        fake.release.send(true).unwrap();
        // Out of quota for half an hour: the first request of the first review is told so.
        fake.wait.store(1800, Ordering::SeqCst);
        fake.busy.store(1, Ordering::SeqCst);
        request(&rig, MessageType::QUEUE_BITBUCKET_REVIEWS, named(1..=2)).await;
        until(|| reviews.view("PRJ/app/1")["state"] == "failed").await;
        let error = reviews.view("PRJ/app/1")["error"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(error.contains("a wait of 30 min"), "{error}");
        assert!(
            error.contains("Provider asked to retry after 1800 seconds"),
            "{error}"
        );
        // Not failed for good at its commit: the next look queues it again.
        assert!(reviews.wants("PRJ/app/1", Some("abc1234"), 0));
        // The next one waits for the gateway and says until when, and asks it nothing meanwhile.
        until(|| reviews.view("PRJ/app/2")["restUntil"].is_string()).await;
        assert_eq!(reviews.view("PRJ/app/2")["state"], "queued");
        assert!(reviews.resting().is_some());
        assert!(pushed(&rig, "PRJ/app/2")
            .iter()
            .any(|view| view["restUntil"].is_string()));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(reviews.view("PRJ/app/2")["state"], "queued");
        assert_eq!(fake.arrived.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_review_of_the_diff_stops_at_a_long_wait_instead_of_sitting_it_out() {
        let error = futures_util::FutureExt::now_or_never(ask_until_reviewed(
            || async {
                Err::<String, _>(
                    "Provider asked to retry after 1800 seconds; wait before sending another message."
                        .to_owned(),
                )
            },
            |_: &str, _, _, _| panic!("a long wait is not sat out"),
            || {},
        ))
        .expect("no wait")
        .unwrap_err();
        assert!(error.starts_with("Provider asked to retry after 1800"));
    }

    #[tokio::test]
    async fn turning_automatic_review_off_empties_the_line_at_once() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let reviews = &rig.services.atlassian_reviews;
        request(&rig, MessageType::QUEUE_BITBUCKET_REVIEWS, named(1..=3)).await;
        until(|| fake.arrived.load(Ordering::SeqCst) == 1).await;
        assert_eq!(reviews.queued().len(), 2);
        request(
            &rig,
            MessageType::SET_BITBUCKET_AUTO_REVIEW,
            json!({"enabled":false}),
        )
        .await;
        until(|| reviews.queued().is_empty()).await;
        assert_eq!(reviews.view("PRJ/app/2")["state"], "none");
        assert_eq!(reviews.view("PRJ/app/3")["state"], "none");
        // The one that runs goes on to its end.
        assert_eq!(reviews.view("PRJ/app/1")["state"], "reviewing");
        fake.release.send(true).unwrap();
        until(|| reviews.view("PRJ/app/1")["state"] == "done").await;
        assert_eq!(fake.arrived.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_review_that_is_dropped_frees_its_place_for_the_next_in_the_line() {
        let rig = TestRig::new();
        let reviews = &rig.services.atlassian_reviews;
        assert!(reviews.queue("PRJ/app/1", "t"));
        assert!(reviews.queue("PRJ/app/2", "t"));
        assert_eq!(
            reviews.claim("PRJ/app/1", "model", None, "t", 1),
            Claim::Started
        );
        let turn = reviews.turn();
        assert_eq!(
            reviews.claim("PRJ/app/2", "model", None, "t", 1),
            Claim::Wait
        );
        let before = rig.sink.broadcasts().len();
        // The review's task goes away in the middle: nothing said how it ended.
        drop(Running {
            services: &rig.services,
            key: "PRJ/app/1",
            over: false,
        });
        let failed = reviews.view("PRJ/app/1");
        assert_eq!(failed["state"], "failed");
        assert_eq!(failed["error"], "The review was interrupted.");
        let told = rig.sink.broadcasts().split_off(before);
        assert!(told.iter().any(|envelope| {
            envelope.kind == "BITBUCKET_REVIEW_CHANGED"
                && envelope
                    .payload
                    .as_ref()
                    .is_some_and(|view| view["state"] == "failed")
        }));
        tokio::time::timeout(std::time::Duration::from_secs(10), turn)
            .await
            .expect("the waiting review is told");
        assert_eq!(
            reviews.claim("PRJ/app/2", "model", None, "t", 1),
            Claim::Started
        );
        // A review that said how it ended leaves the record alone.
        drop(Running {
            services: &rig.services,
            key: "PRJ/app/2",
            over: true,
        });
        assert_eq!(reviews.view("PRJ/app/2")["state"], "reviewing");
    }

    /// Two team templates of the user's: one with an app agent and one that is gone, one with only
    /// the agent that is gone.
    fn write_teams(rig: &TestRig) {
        let file = rig.paths.data_dir().join("native-team-templates.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            serde_json::to_vec(&json!({"schemaVersion":1,"templates":[
                {"id":"t-1","name":"Acme reviewers","description":"","agents":["code-reviewer","gone-agent"],"maxParallel":1,"color":"cyan","plan":{"goal":"","steps":[{"id":"a","title":"","prompt":"","agent":"debugger"}]}},
                {"id":"t-2","name":"Nobody","description":"","agents":["gone-agent"]}
            ]}))
            .unwrap(),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn a_team_reviews_with_its_agents_that_are_on_and_is_named_as_it_was() {
        let rig = TestRig::new();
        write_teams(&rig);
        let team = rig.services.native.review_team("t-1").unwrap();
        // Its list, then the agents its steps name; the one that is gone is left out and named.
        let names: Vec<&str> = team
            .agents
            .iter()
            .map(|agent| agent.name.as_str())
            .collect();
        assert_eq!(names, ["code-reviewer", "debugger"]);
        assert_eq!(team.at_once, 1);
        assert_eq!(
            team.snapshot,
            json!({"id":"t-1","name":"Acme reviewers","agents":["code-reviewer","debugger"],"unavailable":["gone-agent"],"color":"cyan"})
        );
        let error = rig.services.native.review_team("t-2").err().unwrap();
        assert!(error.contains("has no subagent that is on"), "{error}");
        let error = rig.services.native.review_team("t-9").err().unwrap();
        assert!(error.contains("no longer exists"), "{error}");
    }

    #[tokio::test]
    async fn a_review_asked_of_a_team_that_cannot_review_is_refused_before_it_starts() {
        let rig = TestRig::new();
        connect(&rig).await;
        write_teams(&rig);
        for (body, words) in [
            (
                json!({"projectKey":"PRJ","slug":"app","id":1,"teamId":"t-1","diffOnly":true}),
                "cannot review the diff alone",
            ),
            (
                json!({"projectKey":"PRJ","slug":"app","id":1,"teamId":"t-2"}),
                "has no subagent that is on",
            ),
            (
                json!({"projectKey":"PRJ","slug":"app","id":1,"teamId":"t-9"}),
                "no longer exists",
            ),
            (
                json!({"projectKey":"PRJ","slug":"app","id":1,"teamId":7}),
                "teamId must name a team template",
            ),
        ] {
            let refused = request(
                &rig,
                MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
                body.clone(),
            )
            .await;
            assert_eq!(refused.kind, "ERROR", "{body}");
            assert!(
                refused
                    .payload
                    .as_ref()
                    .unwrap()
                    .to_string()
                    .contains(words),
                "{body}: {:?}",
                refused.payload
            );
        }
        // Nothing started, so nothing is reviewing.
        assert!(rig.services.atlassian_reviews.views().is_empty());
    }
}
