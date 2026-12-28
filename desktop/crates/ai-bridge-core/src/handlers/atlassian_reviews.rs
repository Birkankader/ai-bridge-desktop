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
use crate::atlassian::reviews::{self, Audit, By, Claim, Reader, Stage, Unread};
use crate::atlassian::Product;
use crate::native::agents::AgentFile;
use crate::native::config::Profile;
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
pub(super) fn reviewer(services: &Services) -> Option<AgentFile> {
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
    let mut diff = diff.map_err(|error| (None, error))?;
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
        // A diff too long for the server ends early. Its list of the changed files does not, so the
        // review knows which ones it has to read without their diff, or did not read.
        let (issues, since, paths) = tokio::join!(
            reading::issues(services, repo, id, &pull_request),
            since,
            bitbucket::paths_beyond(&server, repo, id, &diff),
        );
        context.issues = issues;
        if let Some(since) = since {
            context.since = Some(since.paths);
            context.renamed = since.renamed;
        }
        if let Some(paths) = paths {
            bitbucket::name_missing(&mut diff, &paths);
        }
        context.bring_forward(&diff);
        let notes = reading::notes(&pull_request, &context, &diff);
        if notes.files.trim().is_empty() {
            return Err("The pull request has no diff to review.".to_owned());
        }
        // A model the agent file names is used as named, unless the gateway's own list is known
        // not to have it; then the review is the chat model's, as a child's is.
        let profile = services.native.config.load();
        let usable = |model: &str| usable_model(services, &profile, model);
        let (named, own) = models_for(services, &profile, reviewer);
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
                        let audit = audit_of(&answer);
                        let models = models_asked(&parts, own, answer.audited.is_some());
                        let read = Read::branch(&parts, &answer, &notes, &diff);
                        return Ok::<_, String>((answer.reply, read, None, Some(audit), models));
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
            stage(Stage::Model);
            // The reply streams for most of a review's time: the windows are told how much of
            // it came, so a long request is seen to be alive.
            let received = |chars: u64| {
                if reviews.received(key, chars) {
                    changed(services, key);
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
            let reply =
                read_diff_alone(profile, named, instructions, &notes, &received, waits, again)
                    .await?;
            let read = Read::diff_alone(&notes, &diff);
            Ok((reply, read, fallback, None, models_asked(&[], own, false)))
        };
        let (reply, read, fallback, audit, models) = reviewed.await?;
        stage(Stage::Drafts);

        let (mut drafts, held_back) = drafts_of(&reply, &diff, &context, &read)?;
        // What people already said is marked before the review is saved, so it is never offered
        // for posting first.
        let compared =
            said::mark_new(services, &mut drafts["drafts"], context.activities.as_ref()).await;
        // Bitbucket's own word on merging, how the commit's builds went and what people say of the
        // pull request ride with the review; a server that does not say leaves them out, and the
        // review stands without. They are asked for last: builds run, colleagues ask for changes,
        // and commits are pushed while the reviewers read, and the review ends with what is true
        // then.
        stage(Stage::Merge);
        let (merge, builds, pull_request_now) = tokio::join!(
            bitbucket::merge_check(&server, repo, id),
            bitbucket::pull_request_builds(&server, &pull_request),
            bitbucket::pull_request(&server, repo, id),
        );
        let mut record = reviews::record(
            repo,
            id,
            &pull_request,
            drafts,
            By {
                source: read.source(),
                agent: reviewer.map(|agent| agent.name.as_str()),
                fallback: fallback.as_deref(),
                audit,
                team: team.map(|team| &team.snapshot),
            },
            merge.ok(),
            &crate::time::iso_now(),
        );
        let now = pull_request_now.as_ref().unwrap_or(&pull_request);
        let needs_work = needs_work(now);
        if needs_work > 0 {
            record["needsWork"] = json!(needs_work);
        }
        // What was read is not what would be merged any more.
        if let Some(newer) = now["fromRef"]["latestCommit"]
            .as_str()
            .filter(|now| record["commit"].as_str().is_some_and(|read| read != *now))
        {
            record["newerCommit"] = json!(newer);
        }
        if let Some(compared) = compared {
            record["saidChecked"] = json!(compared);
        }
        // Null says that Bitbucket did not answer; a review saved before builds were asked for has
        // no such field.
        record["builds"] = builds.unwrap_or(Value::Null);
        note_reading(&mut record, held_back, &models, &read);
        Ok(record)
    }
    .await;
    outcome.map_err(|error| (commit, error))
}

/// Whether a model an agent file names can be asked: yes unless the gateway's own list is known not
/// to have it.
fn usable_model(services: &Services, profile: &Result<Profile, String>, model: &str) -> bool {
    profile
        .as_ref()
        .is_ok_and(|profile| services.native.config.lists_model(profile, model) != Some(false))
}

/// The model the reviewer's agent file names, when it can be asked, and the model that reads what
/// no agent with a model of its own does: that one, or else the profile's.
pub(super) fn models_for<'a>(
    services: &Services,
    profile: &'a Result<Profile, String>,
    reviewer: Option<&'a AgentFile>,
) -> (Option<&'a str>, Option<&'a str>) {
    let named = reviewer
        .and_then(|agent| agent.model.as_deref())
        .filter(|model| usable_model(services, profile, model));
    let own = named.or_else(|| profile.as_ref().ok()?.public["model"].as_str());
    (named, own)
}

/// The model reads the diff alone, waiting out what [`ask_until_reviewed`] does; `received` is told
/// how much of its reply came.
#[allow(clippy::too_many_arguments)]
pub(super) async fn read_diff_alone(
    profile: &Profile,
    named: Option<&str>,
    instructions: Option<&str>,
    notes: &reading::Notes,
    received: git::Received<'_>,
    waits: impl Fn(&str, u32, &'static str, Duration),
    again: impl Fn(),
) -> Result<String, String> {
    let system = reading::review_system(reading::Role::Diff, instructions);
    let context = reading::diff_message(notes, REVIEW_DIFF_LIMIT);
    let chosen = named.map(|model| profile.for_agent_model(model));
    // The profile's own model, never its side model: a review that reads only the diff is judged by
    // the model the agent's reviewers run on, so the number does not depend on which of the two
    // ways the pull request was read.
    let profile = chosen.as_ref().unwrap_or(profile);
    let (system, context) = (&system, &context);
    let ask = move || {
        git::ask_model_as_counting(
            profile,
            system,
            context.clone(),
            REVIEW_MAX_TOKENS,
            None,
            received,
        )
    };
    ask_until_reviewed(ask, waits, again).await
}

/// How the agent's reviewers and auditor went, as a record keeps it.
pub(super) fn audit_of(answer: &team::TeamAnswer) -> Audit {
    Audit {
        reviewers: answer.reviewers,
        audited: answer.audited,
        cut_short: answer.audit_cut_short,
    }
}

/// How many reviewers of a pull request ask for changes on Bitbucket.
fn needs_work(pull_request: &Value) -> usize {
    let reviewers = pull_request["reviewers"].as_array().into_iter().flatten();
    reviewers
        .filter(|reviewer| reviewer["status"] == "NEEDS_WORK")
        .count()
}

/// How a review read the pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Read {
    pub reader: Reader,
    /// What it may not have read in full.
    pub unread: Unread,
}

impl Read {
    pub(super) fn branch(
        parts: &[team::Part],
        answer: &team::TeamAnswer,
        notes: &reading::Notes,
        diff: &Value,
    ) -> Self {
        let stopped = team::stopped_files(parts, &answer.unfinished, diff);
        Self {
            reader: if answer.audited == Some(false) {
                Reader::Unaudited
            } else {
                Reader::Branch
            },
            unread: reading::unread(diff, &notes.diff, reading::AGENT_DIFF_LIMIT, &stopped),
        }
    }

    pub(super) fn diff_alone(notes: &reading::Notes, diff: &Value) -> Self {
        Self {
            reader: Reader::Diff,
            unread: reading::unread(diff, &notes.diff, REVIEW_DIFF_LIMIT, &[]),
        }
    }

    /// As a record names it.
    pub(super) fn source(&self) -> &'static str {
        match self.reader {
            Reader::Branch | Reader::Unaudited => "agent",
            Reader::Diff => "model",
        }
    }
}

/// What a record says of its reading beside what [`reviews::record`] writes: how many new findings
/// were left out, which models judged the change (what a finding is worth depends on them, and a
/// review is compared with another one by them), and what may not have been read in full.
pub(super) fn note_reading(record: &mut Value, held_back: usize, models: &[String], read: &Read) {
    if let Some(unread) = read.unread.json() {
        record["unread"] = unread;
    }
    if held_back > 0 {
        record["heldBack"] = json!(held_back);
    }
    if !models.is_empty() {
        record["models"] = json!(models);
    }
}

/// The reviewer's reply as the drafts of a review: anchored to the diff, each known as the finding
/// of the last review it is, and, in a review after one of an earlier commit that read the branch,
/// without the new findings that are no bug in files that have not changed since (unless one names
/// a file that did as its cause): the reviewer was told so, and this is what holds it to that. The
/// findings of the last review that this one did not check again are among them, marked so
/// ([`reviews::left_open`]). The answer is `{ summary, drafts }` and how many were left out.
pub(super) fn drafts_of(
    reply: &str,
    diff: &Value,
    context: &reading::Context,
    read: &Read,
) -> Result<(Value, usize), String> {
    let mut review = bitbucket::review_drafts(reply, diff)?;
    let Some(drafts) = review["drafts"].as_array_mut() else {
        return Ok((review, 0));
    };
    bitbucket::note_code(drafts, diff);
    let Some(earlier) = &context.earlier else {
        reviews::recognise(drafts, &[], &|_| false);
        return Ok((review, 0));
    };
    reviews::recognise(drafts, &earlier.findings, &|path| context.unchanged(path));
    let settled =
        bitbucket::review_json(reply).map_or_else(Vec::new, |said| bitbucket::settled(&said));
    let in_diff = bitbucket::named_paths(diff);
    let since = context.since(in_diff.as_deref());
    let open = reviews::left_open(drafts, earlier, read.reader, &settled, since);
    let held_back = match &context.since {
        // What the last review did not read is as new as what changed since.
        Some(since) if context.follow_up => {
            let new: Vec<String> = since.iter().chain(&earlier.unread.files).cloned().collect();
            // One that is settled, or that stays by itself, is not there in other words.
            let unanswered: Vec<Value> = earlier
                .findings
                .iter()
                .filter(|finding| {
                    let stays = open.iter().any(|each| each["id"] == finding["id"]);
                    let gone = finding["id"]
                        .as_u64()
                        .is_some_and(|number| settled.contains(&number));
                    !stays && !gone
                })
                .cloned()
                .collect();
            reviews::hold_back(drafts, &unanswered, &new)
        }
        _ => 0,
    };
    if !open.is_empty() {
        drafts.extend(open.iter().filter_map(|finding| {
            let moved = finding["path"]
                .as_str()
                .is_some_and(|path| !context.unchanged(path));
            bitbucket::carried_draft(finding, diff, moved)
        }));
        // The heaviest first, as a reviewer lists them: what a long list loses is its end.
        drafts.sort_by_key(reviews::weight);
    }
    reviews::note_outside(drafts, earlier);
    reviews::note_branch(drafts, earlier, read.reader, since);
    Ok((review, held_back))
}

/// The models a review asked, each once: the ones of the reviewers that name their own (`parts`,
/// empty when the diff alone was read), then the review's (`own`), which reads what no such
/// reviewer does and checks the findings.
pub(super) fn models_asked(parts: &[team::Part], own: Option<&str>, audited: bool) -> Vec<String> {
    let named = parts.iter().map(|part| {
        part.member
            .as_ref()
            .and_then(|member| member.model.as_deref())
    });
    let every_one_named = !parts.is_empty() && named.clone().all(|model| model.is_some());
    let rest = own.filter(|_| audited || !every_one_named);
    let mut models: Vec<String> = Vec::new();
    for model in named.flatten().chain(rest) {
        if !models.iter().any(|known| known == model) {
            models.push(model.to_owned());
        }
    }
    models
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
/// way, with the same number and verdict and the same words about it ([`conclusion`]): a build that
/// failed since is news.
fn same_outcome(before: &Value, after: &Value) -> bool {
    ["commit", "source", "score", "verdict"]
        .iter()
        .all(|field| before[*field] == after[*field])
        && conclusion(before, true) == conclusion(after, true)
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

/// A finished review in the words of its notification: what it concluded, and then everything that
/// makes that less than it sounds. "Ready to merge" is said only when nothing speaks against it:
/// the agent read all of the branch's change, its findings were checked to the end, none of them is
/// a risk, the branch still ends at the commit that was read, no build of it failed or is still
/// running, no reviewer asks for changes, and Bitbucket said that it allows the merge. A `ready`
/// review of which one of these does not hold says what it found, which is nothing that blocks, and
/// the rest of the line says why that is not the same.
fn conclusion(record: &Value, english: bool) -> String {
    let say = |en: &str, tr: &str| {
        if english {
            en.to_owned()
        } else {
            tr.to_owned()
        }
    };
    let merge = &record["merge"];
    let risks = record["counts"]["risk"].as_u64().unwrap_or(0);
    let mut but = Vec::new();
    if record["verdict"] == "ready" && record["newerCommit"].is_string() {
        but.push(say(
            "the branch has a newer commit",
            "dalda daha yeni bir commit var",
        ));
    }
    if merge["conflicted"] == true {
        but.push(say("it conflicts with its target", "hedef dalla çakışıyor"));
    }
    let ready = record["verdict"] == "ready";
    if ready && merge["conflicted"] != true && merge["canMerge"] != true {
        but.push(if merge["canMerge"] == false {
            say(
                "Bitbucket does not allow the merge yet",
                "Bitbucket birleştirmeye henüz izin vermiyor",
            )
        } else {
            say(
                "Bitbucket did not say whether it can be merged",
                "Bitbucket birleştirilip birleştirilemeyeceğini söylemedi",
            )
        });
    }
    but.extend(builds_words(
        &record["builds"],
        record.get("builds").is_some(),
        ready,
        english,
    ));
    if let Some(count) = record["needsWork"].as_u64().filter(|_| ready) {
        but.push(match (count, english) {
            (1, true) => "1 reviewer asked for changes".to_owned(),
            (_, true) => format!("{count} reviewers asked for changes"),
            (_, false) => format!("{count} gözden geçiren düzeltme istedi"),
        });
    }
    if record["source"] == "model" {
        but.push(say("only the diff was read", "yalnızca diff okundu"));
    }
    let unread = &record["unread"];
    if let Some(count) = unread["count"].as_u64() {
        but.push(match (count, english) {
            (1, true) => "1 file may not have been read in full".to_owned(),
            (_, true) => format!("{count} files may not have been read in full"),
            (_, false) => format!("{count} dosya tam okunmamış olabilir"),
        });
    } else if unread.is_object() {
        but.push(say(
            "part of the change may not have been read",
            "değişikliğin bir kısmı okunmamış olabilir",
        ));
    }
    let carried = reviews::carried_over(record);
    if carried > 0 {
        but.push(match (carried, english) {
            (1, true) => "1 earlier finding was not checked again".to_owned(),
            (_, true) => format!("{carried} earlier findings were not checked again"),
            (_, false) => format!("önceki {carried} bulgu yeniden denetlenmedi"),
        });
    }
    if record["audited"] == false {
        but.push(say(
            "the findings were not checked",
            "bulgular denetlenmedi",
        ));
    } else if record["auditCutShort"] == true {
        but.push(say(
            "the check of the findings stopped early",
            "bulguların denetimi yarıda kaldı",
        ));
    }
    let verdict = match record["verdict"].as_str() {
        Some("ready") if risks > 0 => match (risks, english) {
            (1, true) => "no bug found, 1 risk to look at".to_owned(),
            (_, true) => format!("no bug found, {risks} risks to look at"),
            (_, false) => format!("hata bulunmadı, bakılacak {risks} risk var"),
        },
        Some("ready") if but.is_empty() => say("ready to merge", "birleştirmeye hazır"),
        Some("ready") => say(
            "nothing found that blocks the merge",
            "birleştirmeyi engelleyen bir bulgu yok",
        ),
        Some("blocked") => say("not ready", "hazır değil"),
        _ => say("changes suggested", "değişiklik öneriliyor"),
    };
    if but.is_empty() {
        verdict
    } else {
        format!("{verdict}; {}", but.join(", "))
    }
}

/// What the builds of the reviewed commit (`page`, as Bitbucket answered; null when it did not)
/// take from a review's conclusion, if anything. A failed build is said beside every verdict; one
/// that still runs, or whose end is not known, only where the merge would be next (`ready`).
/// `asked` is false for a record that does not say anything of builds.
fn builds_words(page: &Value, asked: bool, ready: bool, english: bool) -> Option<String> {
    let said = page["values"].as_array();
    let builds = said.map_or(&[][..], Vec::as_slice);
    let count = |state: &str| {
        builds
            .iter()
            .filter(|build| build["state"] == state)
            .count()
    };
    let failed = count("FAILED");
    if failed > 0 {
        return Some(match (failed, english) {
            (1, true) => "1 build failed".to_owned(),
            (_, true) => format!("{failed} builds failed"),
            (_, false) => format!("{failed} build başarısız"),
        });
    }
    if !ready || !asked {
        return None;
    }
    // Not said, or more builds than the app reads: the failed one may be among the rest.
    if said.is_none() || page["isLastPage"] == false {
        return Some(if english {
            "Bitbucket did not say how the builds went".to_owned()
        } else {
            "Bitbucket build sonuçlarını söylemedi".to_owned()
        });
    }
    let running = count("INPROGRESS");
    if running > 0 {
        return Some(match (running, english) {
            (1, true) => "1 build is still running".to_owned(),
            (_, true) => format!("{running} builds are still running"),
            (_, false) => format!("{running} build sürüyor"),
        });
    }
    let unknown = builds.len() - count("SUCCESSFUL");
    (unknown > 0).then(|| match (unknown, english) {
        (1, true) => "1 build ended with no known result".to_owned(),
        (_, true) => format!("{unknown} builds ended with no known result"),
        (_, false) => format!("{unknown} build'in sonucu belli değil"),
    })
}

/// The OS notification of a review that ended: its title and body.
fn notification(key: &str, result: &Result<Value, String>, english: bool) -> (String, String) {
    match result {
        Ok(record) => {
            let name = match record["title"].as_str().map(str::trim) {
                Some(title) if !title.is_empty() => format!("{key} \u{b7} {title}"),
                _ => key.to_owned(),
            };
            let verdict = conclusion(record, english);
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
        /// The bodies of the comments posted on a pull request, in order.
        posted: Arc<std::sync::Mutex<Vec<Value>>>,
        /// The states of the builds of every commit; none is a commit nothing was reported for.
        builds: Arc<std::sync::Mutex<Vec<&'static str>>>,
        /// Whether the server cuts the diff short.
        diff_cut: Arc<AtomicBool>,
        /// Whether a commit was pushed since, and somebody asks for changes.
        moved_on: Arc<AtomicBool>,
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
        let posted = Arc::new(std::sync::Mutex::new(Vec::new()));
        let comments = posted.clone();
        let builds = Arc::new(std::sync::Mutex::new(Vec::new()));
        let states = builds.clone();
        let diff_cut = Arc::new(AtomicBool::new(false));
        let short = diff_cut.clone();
        let moved_on = Arc::new(AtomicBool::new(false));
        let later = moved_on.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let counted = counted.clone();
                let limited = limited.clone();
                let asked = asked.clone();
                let kept = kept.clone();
                let comments = comments.clone();
                let (built, cut, later) = (states.clone(), short.clone(), later.clone());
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
                    } else if path.ends_with("/comments") {
                        comments
                            .lock()
                            .unwrap()
                            .push(serde_json::from_str(&body).unwrap_or(Value::Null));
                        ("application/json", json!({"id": 501}).to_string())
                    } else if path.ends_with("/commits/stats") {
                        let states = built.lock().unwrap().clone();
                        let count =
                            |state: &str| states.iter().filter(|each| **each == state).count();
                        let mut stats = json!({});
                        if !states.is_empty() {
                            stats["abc1234"] = json!({"successful": count("SUCCESSFUL"),
                                "inProgress": count("INPROGRESS"), "failed": count("FAILED")});
                        }
                        ("application/json", stats.to_string())
                    } else if path.contains("/build-status/") {
                        let states = built.lock().unwrap().clone();
                        let values: Vec<Value> = states
                            .iter()
                            .map(|state| json!({"state": state, "key": "unit"}))
                            .collect();
                        (
                            "application/json",
                            json!({"values": values, "isLastPage": true}).to_string(),
                        )
                    } else if path.contains("/changes?withComments") {
                        ("application/json", json!({"values":[{"path":{"toString":"src/a.rs"}},{"path":{"toString":"src/far.rs"}},
                            {"path":{"toString":"Cargo.lock"}}],"isLastPage":true}).to_string())
                    } else if path.contains("/changes?") {
                        // What changed between two commits of the branch: another file than the
                        // one the reviewer comments on.
                        (
                            "application/json",
                            json!({"values":[{"path":{"toString":"src/other.rs"}}],"isLastPage":true})
                                .to_string(),
                        )
                    } else if path.contains("/diff") {
                        let mut diff = sample_diff();
                        diff["truncated"] = json!(cut.load(Ordering::SeqCst));
                        ("application/json", diff.to_string())
                    } else if path.ends_with("/merge") {
                        (
                            "application/json",
                            json!({"canMerge":true,"conflicted":false,"vetoes":[]}).to_string(),
                        )
                    } else {
                        (
                            "application/json",
                            pull_request_json(later.load(Ordering::SeqCst)).to_string(),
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
            posted,
            builds,
            diff_cut,
            moved_on,
        }
    }

    /// The fake's pull request; `later`, with a commit pushed since and somebody who asks for
    /// changes.
    fn pull_request_json(later: bool) -> Value {
        let (commit, status) = if later {
            ("def5678", "NEEDS_WORK")
        } else {
            ("abc1234", "UNAPPROVED")
        };
        json!({"title":"T","description":"D",
            "fromRef":{"id":"refs/heads/feature","displayId":"feature","latestCommit":commit},
            "toRef":{"displayId":"main"},
            "reviewers":[{"user":{"name":"bob"},"status":status}]})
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
        // One small thing: 98, worked out from the comment; the 90 the model wrote is not read. The
        // agent could not read the branch here, so the review does not call the change ready.
        assert_eq!(
            told,
            [
                (
                    "Pull request incelendi".to_owned(),
                    "PRJ/app/1 \u{b7} T\n98/100, birleştirmeyi engelleyen bir bulgu yok; yalnızca diff okundu".to_owned()
                ),
                (
                    "Pull request incelendi".to_owned(),
                    "PRJ/app/2 \u{b7} T\n98/100, birleştirmeyi engelleyen bir bulgu yok; yalnızca diff okundu".to_owned()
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
    fn a_notification_says_ready_to_merge_only_when_nothing_speaks_against_it() {
        let clear = json!({
            "score": 98, "verdict": "ready", "source": "agent", "audited": true,
            "counts": {"bug": 0, "risk": 0, "nit": 1, "unused": 0},
            "merge": {"canMerge": true, "conflicted": false, "vetoes": []},
        });
        let line = |change: Value, english: bool| {
            let mut record = clear.clone();
            for (field, value) in change.as_object().unwrap() {
                record[field] = value.clone();
            }
            let body = notification("PRJ/app/7", &Ok(record), english).1;
            body.lines().last().unwrap().to_owned()
        };
        assert_eq!(line(json!({}), true), "98/100, ready to merge");
        assert_eq!(line(json!({}), false), "98/100, birleştirmeye hazır");
        // No reviewer found anything an auditor checks, so none ran: nothing was left unchecked.
        assert_eq!(
            line(json!({"audited": null}), true),
            "98/100, ready to merge"
        );
        assert_eq!(
            line(
                json!({"merge": {"canMerge": false, "conflicted": true}}),
                false
            ),
            "98/100, birleştirmeyi engelleyen bir bulgu yok; hedef dalla çakışıyor"
        );
        assert_eq!(
            line(
                json!({"merge": {"canMerge": false, "conflicted": false}}),
                true
            ),
            "98/100, nothing found that blocks the merge; Bitbucket does not allow the merge yet"
        );
        assert_eq!(
            line(json!({"merge": null, "source": "model"}), true),
            "98/100, nothing found that blocks the merge; Bitbucket did not say whether it can be merged, only the diff was read"
        );
        assert_eq!(
            line(json!({"auditCutShort": true}), true),
            "98/100, nothing found that blocks the merge; the check of the findings stopped early"
        );
        // One or two risks leave a review `ready`, and they are named.
        assert_eq!(
            line(json!({"score": 88, "counts": {"risk": 1}}), true),
            "88/100, no bug found, 1 risk to look at"
        );
        assert_eq!(
            line(
                json!({"score": 83, "counts": {"risk": 2}, "audited": false}),
                false
            ),
            "83/100, hata bulunmadı, bakılacak 2 risk var; bulgular denetlenmedi"
        );
        // What makes a review less certain is said of every verdict; that Bitbucket waits is not.
        assert_eq!(
            line(
                json!({"score": 60, "verdict": "changes", "source": "model", "merge": {"canMerge": false}}),
                true
            ),
            "60/100, changes suggested; only the diff was read"
        );
        // Part of the change was not read, or a finding of the review before was not checked again.
        assert_eq!(
            line(
                json!({"unread": {"files": ["a", "b"], "count": 2, "why": ["stopped"]}}),
                false
            ),
            "98/100, birleştirmeyi engelleyen bir bulgu yok; 2 dosya tam okunmamış olabilir"
        );
        assert_eq!(
            line(json!({"unread": {"files": [], "why": ["server"]}}), true),
            "98/100, nothing found that blocks the merge; part of the change may not have been read"
        );
        assert_eq!(
            line(
                json!({"score": 60, "verdict": "changes", "drafts": [{"carriedOver": true}, {}]}),
                false
            ),
            "60/100, değişiklik öneriliyor; önceki 1 bulgu yeniden denetlenmedi"
        );
        // A person who asked for changes holds a merge back; a review that asks for them itself
        // says nothing new with it.
        let pull_request = json!({"reviewers": [
            {"status": "NEEDS_WORK"}, {"status": "APPROVED"}, {"status": "UNAPPROVED"}]});
        assert_eq!(needs_work(&pull_request), 1);
        assert_eq!(needs_work(&json!({})), 0);
        assert_eq!(
            line(json!({"needsWork": 1}), true),
            "98/100, nothing found that blocks the merge; 1 reviewer asked for changes"
        );
        assert_eq!(
            line(json!({"needsWork": 2}), false),
            "98/100, birleştirmeyi engelleyen bir bulgu yok; 2 gözden geçiren düzeltme istedi"
        );
        assert_eq!(
            line(
                json!({"score": 60, "verdict": "changes", "needsWork": 2}),
                true
            ),
            "60/100, changes suggested"
        );
        // What was read is not all the branch holds any more.
        assert_eq!(
            line(json!({"newerCommit": "def5678"}), true),
            "98/100, nothing found that blocks the merge; the branch has a newer commit"
        );
        assert_eq!(
            line(json!({"newerCommit": "def5678"}), false),
            "98/100, birleştirmeyi engelleyen bir bulgu yok; dalda daha yeni bir commit var"
        );
    }

    #[test]
    fn a_review_saved_again_is_told_again_only_when_it_says_something_new() {
        let record = |state: &str| {
            json!({"commit": "abc", "source": "agent", "score": 98, "verdict": "ready",
                "merge": {"canMerge": true}, "builds": {"values": [{"state": state}]}})
        };
        assert!(same_outcome(&record("SUCCESSFUL"), &record("SUCCESSFUL")));
        assert!(!same_outcome(&record("SUCCESSFUL"), &record("FAILED")));
    }

    #[test]
    fn a_notification_looks_at_the_builds_before_it_says_ready_to_merge() {
        let line = |verdict: &str, builds: Option<Value>, english: bool| {
            let mut record = json!({
                "verdict": verdict, "source": "agent", "counts": {"risk": 0},
                "merge": {"canMerge": true, "conflicted": false},
            });
            if let Some(builds) = builds {
                record["builds"] = builds;
            }
            conclusion(&record, english)
        };
        let builds = |states: &[&str]| {
            let values: Vec<Value> = states.iter().map(|state| json!({"state": state})).collect();
            Some(json!({"values": values}))
        };
        // Passed, or a repository with no build server: nothing stands in the way.
        let passed = builds(&["SUCCESSFUL", "SUCCESSFUL"]);
        assert_eq!(line("ready", passed, true), "ready to merge");
        assert_eq!(line("ready", builds(&[]), true), "ready to merge");
        // A review saved before builds were asked for says nothing of them.
        assert_eq!(line("ready", None, true), "ready to merge");
        // A build that failed is said of every verdict, before the ones that still run.
        let failed = || builds(&["SUCCESSFUL", "FAILED", "INPROGRESS"]);
        assert_eq!(
            line("ready", failed(), false),
            "birleştirmeyi engelleyen bir bulgu yok; 1 build başarısız"
        );
        assert_eq!(
            line("changes", failed(), true),
            "changes suggested; 1 build failed"
        );
        // One that runs, has no result the app knows, or was not told only holds a merge back.
        let running = || builds(&["SUCCESSFUL", "INPROGRESS"]);
        assert_eq!(
            line("ready", running(), true),
            "nothing found that blocks the merge; 1 build is still running"
        );
        assert_eq!(line("changes", running(), true), "changes suggested");
        assert_eq!(
            line("ready", builds(&["CANCELLED"]), false),
            "birleştirmeyi engelleyen bir bulgu yok; 1 build'in sonucu belli değil"
        );
        assert_eq!(
            line("ready", Some(Value::Null), true),
            "nothing found that blocks the merge; Bitbucket did not say how the builds went"
        );
        // More builds than the app reads: the failed one may be among the rest, and one that was
        // seen to fail is known.
        let more = |states: &[&str]| {
            let mut page = builds(states).unwrap();
            page["isLastPage"] = json!(false);
            Some(page)
        };
        assert_eq!(
            line("ready", more(&["SUCCESSFUL"]), true),
            "nothing found that blocks the merge; Bitbucket did not say how the builds went"
        );
        assert_eq!(
            line("ready", more(&["FAILED"]), true),
            "nothing found that blocks the merge; 1 build failed"
        );
    }

    #[tokio::test]
    async fn a_review_keeps_how_the_builds_went_and_a_list_asks_for_them_all_at_once() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        fake.release.send(true).unwrap();
        *fake.builds.lock().unwrap() = vec!["SUCCESSFUL", "FAILED"];
        let review = request(
            &rig,
            MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
            json!({"projectKey":"PRJ","slug":"app","id":6,"diffOnly":true}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(review["status"], "ok", "{review}");
        assert_eq!(review["builds"]["values"][1]["state"], "FAILED");
        // All of the change was read.
        assert!(review.get("unread").is_none(), "{review}");
        until(|| {
            rig.host.calls().iter().any(|call| {
                matches!(call, HostCall::ShowNotification(_, body, _) if body.contains("1 build başarısız"))
            })
        })
        .await;
        let list = request(
            &rig,
            MessageType::GET_BITBUCKET_PULL_REQUESTS,
            json!({"role":"REVIEWER"}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(
            list["pullRequests"]["values"].as_array().unwrap().len(),
            3,
            "{list}"
        );
        assert_eq!(
            list["builds"],
            json!({"abc1234": {"successful": 1, "inProgress": 0, "failed": 1}})
        );
    }

    #[tokio::test]
    async fn a_review_of_a_diff_the_server_cut_names_what_it_did_not_read() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        fake.release.send(true).unwrap();
        fake.diff_cut.store(true, Ordering::SeqCst);
        let review = request(
            &rig,
            MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
            json!({"projectKey":"PRJ","slug":"app","id":6,"diffOnly":true}),
        )
        .await
        .payload
        .unwrap();
        // The file the diff left out, by Bitbucket's list of changes; a lock file is never read.
        assert_eq!(
            review["unread"],
            json!({"files": ["src/far.rs"], "count": 1, "why": ["server"]}),
            "{review}"
        );
        let asked = fake.asked.lock().unwrap()[0].clone();
        assert!(
            asked.contains("src/far.rs  (the server did not send its diff)"),
            "{asked}"
        );
        assert!(!asked.contains("more files changed than are listed here"));
    }

    #[tokio::test]
    async fn a_review_ends_with_what_people_said_and_pushed_while_it_ran() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let review = |id: u64| {
            request(
                &rig,
                MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
                json!({"projectKey":"PRJ","slug":"app","id":id,"diffOnly":true}),
            )
        };
        let (answer, ()) = tokio::join!(review(6), async {
            while fake.arrived.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // The model is reading: a commit is pushed, and a colleague asks for changes.
            fake.moved_on.store(true, Ordering::SeqCst);
            fake.release.send(true).unwrap();
        });
        let saved = answer.payload.unwrap();
        assert_eq!(saved["commit"], "abc1234", "{saved}");
        assert_eq!(saved["newerCommit"], "def5678");
        assert_eq!(saved["needsWork"], 1);
        // One that nothing happened to says neither.
        let still = review(7).await.payload.unwrap();
        assert_eq!(still["commit"], "def5678");
        assert!(still.get("newerCommit").is_none(), "{still}");
    }

    /// What a review says is held against the last one's findings where their code is now.
    #[test]
    fn a_finding_is_known_again_under_the_new_name_and_line_of_its_code() {
        let context = |changed: &[&str], renamed: &[(&str, &str)], findings: Value| {
            let owned = |path: &&str| (*path).to_owned();
            let mut context = reading::Context {
                earlier: Some(reviews::Earlier {
                    commit: "0123abc".to_owned(),
                    same_commit: false,
                    read_branch: true,
                    team: None,
                    unread: Unread::default(),
                    findings: findings.as_array().unwrap().clone(),
                }),
                since: Some(changed.iter().map(owned).collect()),
                renamed: renamed
                    .iter()
                    .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
                    .collect(),
                ..reading::Context::default()
            };
            context.bring_forward(&sample_diff());
            context
        };
        let bug = |path: &str, line: u64, code: &str| {
            json!([{"id": 1, "text": "can fail", "severity": "bug", "path": path, "line": line,
                "lineType": "ADDED", "code": code}])
        };
        let branch = Read {
            reader: Reader::Branch,
            unread: Unread::default(),
        };
        // Each draft: the finding it is, whether it was only carried over, and its kind.
        let drafts = |context: &reading::Context, comments: Value, settled: &[u64]| -> Vec<Value> {
            let reply = json!({"summary": "S", "comments": comments, "settled": settled});
            let (review, _) =
                drafts_of(&reply.to_string(), &sample_diff(), context, &branch).unwrap();
            let drafts = review["drafts"].as_array().unwrap().iter();
            drafts
                .map(|draft| json!([draft["earlier"], draft["carriedOver"], draft["severity"]]))
                .collect()
        };
        let known = |severity: &str| vec![json!([1, null, severity])];

        // Its file has another name: the reviewers are asked about that one, and the finding is
        // known there by its words alone, and by its number when it is a lesser kind now.
        let renamed = context(
            &["src/old.rs", "src/a.rs"],
            &[("src/old.rs", "src/a.rs")],
            bug("src/old.rs", 2, "new();"),
        );
        let findings = &renamed.earlier.as_ref().unwrap().findings;
        assert_eq!(findings[0]["path"], "src/a.rs");
        let again = json!([{"text": "can fail", "severity": "bug", "path": "src/a.rs", "line": 3}]);
        assert_eq!(drafts(&renamed, again, &[]), known("bug"));
        let lesser = json!([{"text": "other words", "severity": "risk", "path": "src/a.rs",
            "line": 3, "earlier": 1}]);
        assert_eq!(drafts(&renamed, lesser, &[]), known("risk"));

        // Its line has another number now: a finding there, in other words, is this one, and a new
        // one at the old number is not.
        let lower = context(&["src/a.rs"], &[], bug("src/a.rs", 40, "more();"));
        assert_eq!(lower.earlier.as_ref().unwrap().findings[0]["line"], 3);
        let words = |line: u64| json!([{"text": "other words", "severity": "bug", "path": "src/a.rs", "line": line}]);
        assert_eq!(drafts(&lower, words(3), &[]), known("bug"));
        let lost = context(&["src/a.rs"], &[], bug("src/a.rs", 2, "was_here();"));
        assert_eq!(
            drafts(&lost, words(3), &[]),
            [json!([null, null, "bug"]), json!([1, true, "bug"])]
        );

        // The reviewer says that the finding is settled and finds another bug beside it: that one
        // is new.
        let fixed = context(&["src/a.rs"], &[], bug("src/a.rs", 2, "new();"));
        assert_eq!(drafts(&fixed, words(3), &[1]), [json!([null, null, "bug"])]);

        // Two findings beside each other: what is said on the line of one is that one, and a lesser
        // thing never stands in for a bug nobody spoke of.
        let mut two = bug("src/a.rs", 1, "fn a() {");
        two[0]["lineType"] = json!("CONTEXT");
        two.as_array_mut()
            .unwrap()
            .push(json!({"id": 2, "text": "is slow", "severity": "risk",
            "path": "src/a.rs", "line": 3, "lineType": "ADDED", "code": "more();"}));
        let two = context(&["src/a.rs"], &[], two);
        let risk =
            json!([{"text": "other words", "severity": "risk", "path": "src/a.rs", "line": 3}]);
        assert_eq!(
            drafts(&two, risk, &[]),
            [json!([1, true, "bug"]), json!([2, null, "risk"])]
        );
        let beside =
            json!([{"text": "other words", "severity": "risk", "path": "src/a.rs", "line": 1}]);
        assert_eq!(
            drafts(&two, beside, &[2]),
            [json!([1, true, "bug"]), json!([null, null, "risk"])]
        );

        // One on the whole change that its reviewer now has a file for, and the other way round.
        let mut whole = bug("src/a.rs", 2, "new();");
        whole[0].as_object_mut().unwrap().remove("path");
        let whole = context(&["src/a.rs"], &[], whole);
        let placed = json!([{"text": "other words", "severity": "bug", "path": "db/schema.sql",
            "earlier": 1}]);
        assert_eq!(drafts(&whole, placed, &[]), known("bug"));
        let unplaced = json!([{"text": "other words", "severity": "bug", "earlier": 1}]);
        assert_eq!(drafts(&fixed, unplaced, &[]), known("bug"));

        // Its file left the pull request: with the rename undone, or because the target branch got
        // the same change. What changed since is not known: it stays.
        let gone: Vec<Value> = Vec::new();
        let undone = context(
            &["lib/y.rs", "lib/x.rs"],
            &[("lib/y.rs", "lib/x.rs")],
            bug("lib/y.rs", 2, "new();"),
        );
        assert_eq!(drafts(&undone, json!([]), &[]), gone);
        let merged = context(&["src/a.rs"], &[], bug("lib/y.rs", 2, "new();"));
        assert_eq!(drafts(&merged, json!([]), &[]), gone);
        let mut unknown = context(&[], &[], bug("lib/y.rs", 2, "new();"));
        unknown.since = None;
        let carried = vec![json!([1, true, "bug"])];
        assert_eq!(drafts(&unknown, json!([]), &[]), carried);
    }

    /// A finding on a file outside the pull request does not go with an edit of that file that came
    /// and went, however many reviews lie between.
    #[test]
    fn a_finding_from_outside_the_diff_stays_one() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = reviews::Reviews::at(&dir.path().join("reviews.json"));
        let read = |reader: Reader| Read {
            reader,
            unread: Unread::default(),
        };
        let silent = json!({"summary": "S", "comments": []}).to_string();
        let save = |commit: &str, source: &str, drafts: Value| {
            let drafts: Vec<Value> = drafts
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(at, draft)| {
                    let mut draft = draft.clone();
                    draft["id"] = json!(at + 1);
                    draft
                })
                .collect();
            reviews
                .finish(
                    "PRJ/app/6",
                    json!({"commit": commit, "source": source, "reviewedAt": commit, "drafts": drafts}),
                )
                .unwrap();
        };
        let context = |commit: &str, changed: &[&str]| {
            let mut context = reading::Context {
                earlier: reviews.earlier("PRJ/app/6", Some(commit)),
                since: Some(changed.iter().map(|path| (*path).to_owned()).collect()),
                ..reading::Context::default()
            };
            context.bring_forward(&sample_diff());
            context
        };
        save(
            "c1",
            "agent",
            json!([{"text": "src/a.rs:2: can fail", "severity": "bug",
                "place": {"path": "src/a.rs", "line": 2}}]),
        );
        // The file is in the diff now, and the finding has an anchor there.
        let now = context("c2", &["src/a.rs"]);
        let (review, _) = drafts_of(&silent, &sample_diff(), &now, &read(Reader::Diff)).unwrap();
        assert!(review["drafts"][0]["anchor"].is_object(), "{review}");
        assert_eq!(review["drafts"][0]["outside"], true);
        // Its file changed after the branch showed it: the next review of the branch is not told
        // that nothing can have fixed it, though nothing changed since the last review.
        assert_eq!(review["drafts"][0]["branchCommit"], "c1");
        assert_eq!(review["drafts"][0]["branchChanged"], true);
        save("c2", "model", review["drafts"].clone());
        let in_diff = bitbucket::named_paths(&sample_diff());
        let retried = context("c2", &[]);
        let earlier = retried.earlier.as_ref().unwrap();
        let open = earlier.to_answer(retried.since(in_diff.as_deref()));
        assert_eq!((open.all, open.untouched), (vec![1], Vec::new()));
        let settled = json!({"summary": "S", "comments": [], "settled": [1]}).to_string();
        let (review, _) =
            drafts_of(&settled, &sample_diff(), &retried, &read(Reader::Unaudited)).unwrap();
        assert_eq!(review["drafts"], json!([]));
        // The edit was taken back: the file is not in the diff, and the finding is as true as it was.
        let mut back = context("c3", &["src/a.rs"]);
        let elsewhere = json!({"diffs": [{"destination": {"toString": "src/b.rs"}, "hunks": []}]});
        back.bring_forward(&elsewhere);
        let (review, _) = drafts_of(&silent, &elsewhere, &back, &read(Reader::Branch)).unwrap();
        assert_eq!(review["drafts"][0]["earlier"], 1, "{review}");
        assert_eq!(review["drafts"][0]["text"], "src/a.rs: can fail");
    }

    /// What a review writes down of a finding for the one after it.
    #[test]
    fn a_finding_takes_with_it_what_the_next_review_has_to_know() {
        let finding = |path: &str| {
            json!({"id": 1, "text": "can fail", "severity": "bug", "path": path, "line": 2,
                "lineType": "ADDED", "code": "new();"})
        };
        let context = |finding: Value, since: Option<&[&str]>| reading::Context {
            earlier: Some(reviews::Earlier {
                commit: "0123abc".to_owned(),
                same_commit: false,
                read_branch: true,
                team: None,
                unread: Unread::default(),
                findings: vec![finding],
            }),
            since: since.map(|paths| paths.iter().map(|path| (*path).to_owned()).collect()),
            ..reading::Context::default()
        };
        let draft = |comments: Value, context: &reading::Context| -> Value {
            let reply = json!({"summary": "S", "comments": comments}).to_string();
            let read = Read {
                reader: Reader::Branch,
                unread: Unread::default(),
            };
            let (review, _) = drafts_of(&reply, &sample_diff(), context, &read).unwrap();
            review["drafts"][0].clone()
        };
        // Nobody spoke of it, and its code changed: it may be fixed by now, also when nothing
        // changes until the next review.
        let changed = context(finding("src/a.rs"), Some(&["src/a.rs"]));
        assert_eq!(draft(json!([]), &changed)["branchChanged"], true);
        let still = context(finding("src/a.rs"), Some(&[]));
        assert!(draft(json!([]), &still).get("branchChanged").is_none());
        // Said again it is known to be there.
        let again = json!([{"text": "can fail", "severity": "bug", "path": "src/a.rs", "line": 2, "earlier": 1}]);
        assert!(draft(again, &changed).get("branchChanged").is_none());
        // Its reviewer found its place in a file the pull request does not have, or its file is not
        // in the diff and nobody knows why: it is a finding outside the diff from now on.
        let elsewhere =
            json!([{"text": "can fail", "severity": "bug", "path": "db/schema.sql", "earlier": 1}]);
        let elsewhere = draft(elsewhere, &changed);
        assert_eq!(elsewhere["earlier"], 1);
        assert!(elsewhere.get("outside").is_none(), "{elsewhere}");
        let unknown = draft(json!([]), &context(finding("src/away.rs"), None));
        assert_eq!(unknown["place"]["path"], "src/away.rs");
        assert!(unknown.get("outside").is_none(), "{unknown}");
        // And one from outside that belongs to a file of the diff goes with that file.
        let mut outside = finding("db/schema.sql");
        outside["outside"] = json!(true);
        let placed = json!([{"text": "can fail", "severity": "bug", "path": "src/a.rs", "line": 2, "earlier": 1}]);
        let placed = draft(placed, &context(outside, Some(&["src/a.rs"])));
        assert_eq!(placed["earlier"], 1);
        assert!(placed.get("outside").is_none(), "{placed}");
    }

    /// What becomes of the last review's findings that a new review says nothing of.
    #[test]
    fn a_finding_nobody_checked_again_stays_in_the_review() {
        let finding = |id: u64, severity: &str, path: &str| {
            json!({"id": id, "text": format!("finding {id}"), "severity": severity, "path": path,
                "line": 2, "lineType": "ADDED", "code": "new();"})
        };
        // The second one is on a file the diff never had.
        let outside = |mut finding: Value| {
            finding["outside"] = json!(true);
            finding
        };
        let context = |same_commit: bool, read_branch: bool, since: &[&str]| reading::Context {
            earlier: Some(reviews::Earlier {
                commit: "0123abc".to_owned(),
                same_commit,
                read_branch,
                team: None,
                unread: Unread::default(),
                findings: vec![
                    finding(1, "bug", "src/a.rs"),
                    outside(finding(2, "risk", "src/away.rs")),
                    finding(3, "nit", "src/a.rs"),
                ],
            }),
            since: Some(since.iter().map(|path| (*path).to_owned()).collect()),
            ..reading::Context::default()
        };
        let read = |reader: Reader| Read {
            reader,
            unread: Unread::default(),
        };
        let left = |reply: Value, context: &reading::Context, read: &Read| -> Vec<u64> {
            let (review, _) = drafts_of(&reply.to_string(), &sample_diff(), context, read).unwrap();
            review["drafts"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|draft| draft["carriedOver"] == true)
                .map(|draft| draft["earlier"].as_u64().unwrap())
                .collect()
        };
        let nothing = || json!({"summary": "S", "comments": []});
        let settled = |numbers: &[u64]| json!({"summary": "S", "comments": [], "settled": numbers});
        let diff_alone = read(Reader::Diff);
        let branch = read(Reader::Branch);
        let unaudited = read(Reader::Unaudited);

        // The diff alone was read after the branch was: all of it stays, the heaviest first.
        let later = context(false, true, &["src/a.rs"]);
        assert_eq!(left(nothing(), &later, &diff_alone), [1, 2, 3]);
        // What the diff itself shows settled goes, but not at the commit the branch was read at.
        assert_eq!(left(settled(&[1, 3]), &later, &diff_alone), [2]);
        let same = context(true, true, &[]);
        assert_eq!(left(settled(&[1, 3]), &same, &diff_alone), [1, 2, 3]);
        // One of a file that is no longer in the diff goes with it, whoever reads.
        let was_in = |context: &mut reading::Context| {
            context.earlier.as_mut().unwrap().findings[1]["outside"] = json!(false);
        };
        let mut back = context(false, true, &["src/away.rs"]);
        assert_eq!(left(nothing(), &back, &diff_alone), [1, 2, 3]);
        was_in(&mut back);
        assert_eq!(left(nothing(), &back, &diff_alone), [1, 3]);
        assert_eq!(left(nothing(), &back, &branch), [1]);
        // Not one that has another name now: it goes on there.
        let mut renamed = context(false, true, &["src/away.rs", "src/a.rs"]);
        was_in(&mut renamed);
        renamed.renamed = vec![("src/away.rs".to_owned(), "src/a.rs".to_owned())];
        renamed.bring_forward(&sample_diff());
        let (review, _) = drafts_of(
            &nothing().to_string(),
            &sample_diff(),
            &renamed,
            &diff_alone,
        )
        .unwrap();
        assert_eq!(review["drafts"][1]["earlier"], 2);
        assert_eq!(review["drafts"][1]["anchor"]["path"], "src/a.rs");
        // After a review that read no more than this one, silence takes a finding back.
        let weak = context(false, false, &[]);
        assert_eq!(left(nothing(), &weak, &diff_alone), [0u64; 0]);

        // The branch was read: a bug or a risk needs an answer, whether its file changed or not.
        assert_eq!(left(nothing(), &later, &branch), [1, 2]);
        assert_eq!(left(settled(&[1, 2]), &later, &branch), [0u64; 0]);
        assert_eq!(left(nothing(), &same, &branch), [1, 2]);
        // Nobody checked the reviewers: what they settle in code that is as it was stays too.
        assert_eq!(left(settled(&[1, 2]), &later, &unaudited), [2]);

        // Said again in other words and with no number, beside its line and of its kind: found
        // again, and known by its number from then on.
        let said = |severity: &str, line: u64| {
            json!({"summary": "S", "comments": [
                {"text": "other words", "severity": severity, "path": "src/a.rs", "line": line}]})
        };
        assert_eq!(left(said("bug", 3), &same, &branch), [2]);
        // The diff's reader was told to say nothing of what it cannot see: only on the very line.
        assert_eq!(left(said("bug", 3), &same, &diff_alone), [1, 2, 3]);
        let (review, _) = drafts_of(
            &said("bug", 2).to_string(),
            &sample_diff(),
            &same,
            &diff_alone,
        )
        .unwrap();
        assert_eq!(review["drafts"][0]["earlier"], 1);
        assert_eq!(review["drafts"][0]["branchCommit"], "0123abc");
        // An auditor may find that a bug is a risk, when it says which bug: a risk beside one may
        // be another one.
        assert_eq!(left(said("risk", 2), &same, &branch), [1, 2]);
        assert_eq!(left(said("risk", 2), &same, &diff_alone), [1, 2, 3]);
        let lowered = json!({"summary": "S", "comments": [
            {"text": "other words", "severity": "nit", "path": "src/a.rs", "line": 2, "earlier": 1}]});
        let kind = |read: &Read| {
            drafts_of(&lowered.to_string(), &sample_diff(), &same, read)
                .unwrap()
                .0["drafts"][0]["severity"]
                .clone()
        };
        assert_eq!(kind(&branch), "risk", "the carried risk is the heaviest");
        assert_eq!(kind(&diff_alone), "bug");
        assert_eq!(kind(&unaudited), "bug");
        // Two comments on lines the diff does not show are two findings.
        let mut hidden = context(true, true, &[]);
        hidden.earlier.as_mut().unwrap().findings[0]["line"] = json!(500);
        assert_eq!(left(said("bug", 900), &hidden, &branch), [1, 2]);

        // A bug on no file: whatever changed, somebody has to say what became of it.
        let mut whole = context(false, true, &["src/a.rs"]);
        let finding = &mut whole.earlier.as_mut().unwrap().findings[1];
        finding.as_object_mut().unwrap().remove("path");
        assert_eq!(left(nothing(), &whole, &branch), [1, 2]);
        assert_eq!(left(settled(&[2]), &whole, &branch), [1]);

        // What a review of the diff alone keeps of the branch's findings, said again or not, is
        // still the branch's for the next one, and may be settled there: the branch was read at an
        // earlier commit than the one that review and this one read.
        let mut chain = context(true, false, &[]);
        chain.earlier.as_mut().unwrap().findings[0]["branchCommit"] = json!("9999999");
        assert_eq!(left(nothing(), &chain, &diff_alone), [1]);
        assert_eq!(left(settled(&[1]), &chain, &diff_alone), [0u64; 0]);
        assert_eq!(left(nothing(), &chain, &branch), [1]);

        // A draft that stays is on its line of the diff, and one outside the diff has its place.
        let (review, _) =
            drafts_of(&nothing().to_string(), &sample_diff(), &same, &branch).unwrap();
        assert_eq!(
            review["drafts"],
            json!([
                {"text": "finding 1", "severity": "bug", "earlier": 1, "carriedOver": true, "code": "new();",
                    "anchor": {"path": "src/a.rs", "line": 2, "lineType": "ADDED", "fileType": "TO"}},
                {"text": "src/away.rs:2: finding 2", "severity": "risk", "earlier": 2, "carriedOver": true,
                    "place": {"path": "src/away.rs", "line": 2}},
            ])
        );
    }

    #[test]
    fn a_review_names_each_model_it_asked_once() {
        let member = |model: Option<&str>| team::Member {
            team: "Backend".to_owned(),
            agent: "a".to_owned(),
            instructions: String::new(),
            model: model.map(str::to_owned),
        };
        // The app's own reviewers, and the diff alone: the review's own model.
        let own = team::plan(&json!({"diffs": []}));
        assert_eq!(models_asked(&own, Some("big"), true), ["big"]);
        assert_eq!(models_asked(&[], Some("big"), false), ["big"]);
        // Every agent of a team on its own model: the review's own only when the auditor ran.
        let team = team::team_parts(vec![
            member(Some("a")),
            member(Some("b")),
            member(Some("a")),
        ]);
        assert_eq!(models_asked(&team, Some("big"), false), ["a", "b"]);
        assert_eq!(models_asked(&team, Some("big"), true), ["a", "b", "big"]);
        // One without a model of its own reads on the review's.
        let team = team::team_parts(vec![member(None), member(Some("a"))]);
        assert_eq!(models_asked(&team, Some("big"), false), ["a", "big"]);
        assert!(models_asked(&[], None, false).is_empty());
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
        // left out, and the review says so. The risk the branch showed is still there: this review
        // read the diff alone and says nothing of it, so it stays, posted as it was.
        assert_eq!(after["drafts"].as_array().unwrap().len(), 1, "{after}");
        let kept = &after["drafts"][0];
        assert_eq!(kept["text"], "may be empty");
        assert_eq!(kept["carriedOver"], true);
        assert_eq!(kept["posted"], true);
        assert_eq!(kept["commentId"], 9);
        assert_eq!(after["heldBack"], 1);
        assert_eq!(after["score"], 88);
        assert_eq!(after["previous"]["commit"], "0123abc4567");
        assert_eq!(after["previous"]["score"], 88);
        assert_eq!(after["previous"]["gone"], 0);
        assert_eq!(after["previous"]["kept"], 0);
        assert_eq!(after["previous"]["carried"], 1);
        // A second review of the diff alone keeps it too, by where it came from.
        let again = ask().await.payload.unwrap();
        assert!(
            again["drafts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|draft| draft["carriedOver"] == true && draft["text"] == "may be empty"),
            "{again}"
        );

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

    /// The benchmark's way in (`bench/review`) goes through the same steps, down to the review
    /// after a fix knowing the finding of the one before it.
    #[tokio::test]
    async fn a_change_in_a_local_repository_is_reviewed_as_a_pull_request_is() {
        use crate::handlers::{review_local, LocalReview};
        let fake = fake().await;
        fake.release.send(true).unwrap();
        let rig = rig_with(&fake).await;
        let folder = rig.project_dir("change");
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
                .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&folder)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        };
        let write = |path: &str, text: &str| {
            let path = std::path::Path::new(&folder).join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("src/a.rs", "fn a() {\n    old();\n}\n");
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "one"]);
        git(&["switch", "-q", "-c", "change"]);
        write("src/a.rs", "fn a() {\n    new_name();\n}\n");
        git(&["commit", "-q", "-a", "-m", "two"]);
        let reviews = reviews::Reviews::at(&rig.paths.data_dir().join("measured.json"));
        let change = |base| LocalReview {
            checkout: std::path::Path::new(&folder),
            base,
            title: "Use the new name",
            description: "D",
            reviews: &reviews,
            diff_only: true,
        };
        let first = review_local(&rig.services, change("main"), &|_| {})
            .await
            .unwrap();
        let review = &first["review"];
        assert_eq!(review["source"], "model");
        assert_eq!(review["models"], json!(["fixture"]));
        assert_eq!(review["drafts"][0]["text"], "rename this");
        assert_eq!(review["drafts"][0]["code"], "new_name();");
        assert_eq!(review["counts"]["nit"], 1);
        assert!(review.get("previous").is_none(), "{review}");
        // Another file changes; the reviewer says the same again.
        write("src/b.rs", "fn b() {}\n");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "three"]);
        let second = review_local(&rig.services, change("main"), &|_| {})
            .await
            .unwrap();
        assert_eq!(second["review"]["drafts"][0]["earlier"], 1);
        assert_eq!(second["review"]["previous"]["kept"], 1);
        let asked = fake.asked.lock().unwrap()[1].clone();
        assert!(
            asked.contains("- [1] src/a.rs:2 (nit): rename this"),
            "{asked}"
        );
        // Nothing of it is among the app's own reviews, and an option is no commit.
        assert!(rig.services.atlassian_reviews.views().is_empty());
        let refused = review_local(&rig.services, change("--output=x"), &|_| {}).await;
        assert!(refused.unwrap_err().contains("not a commit"));
    }

    #[tokio::test]
    async fn a_draft_of_an_earlier_commit_is_posted_on_its_own_line_or_not_at_all() {
        let fake = fake().await;
        let rig = rig_with(&fake).await;
        let post = |anchor: Value, commit: &'static str, code: &'static str| {
            request(
                &rig,
                MessageType::CREATE_BITBUCKET_PULL_REQUEST_COMMENT,
                json!({"projectKey":"PRJ","slug":"app","id":6,"text":"can fail",
                    "anchor":anchor,"commit":commit,"code":code}),
            )
        };
        let on =
            |line: u64| json!({"path":"src/a.rs","line":line,"lineType":"ADDED","fileType":"TO"});
        let posted = || std::mem::take(&mut *fake.posted.lock().unwrap());
        // Written at the commit the branch still has: posted where it says, with nothing looked up.
        let same = post(on(9), "abc1234", "gone();").await.payload.unwrap();
        assert_eq!(same["status"], "ok", "{same}");
        assert_eq!(posted()[0]["anchor"]["line"], 9);
        // At an earlier commit its line was number 9; the line is number 3 now, and it goes there.
        let moved = post(on(9), "0123abc", "more();").await.payload.unwrap();
        assert_eq!(moved["status"], "ok", "{moved}");
        assert_eq!(moved["anchor"], on(3));
        assert_eq!(posted()[0]["anchor"]["line"], 3);
        // The line is not there any more, though another one has its number: nothing is posted, and
        // the window is told the place that is left.
        let gone = post(on(2), "0123abc", "old_name();").await.payload.unwrap();
        assert_eq!(gone["status"], "moved", "{gone}");
        assert_eq!(gone["anchor"], json!({"path":"src/a.rs"}));
        assert!(posted().is_empty());
        // Nor is the file: the place goes into the words of a comment on the pull request.
        let away = json!({"path":"src/b.rs","line":4,"lineType":"ADDED","fileType":"TO"});
        let away = post(away, "0123abc", "old_name();").await.payload.unwrap();
        assert_eq!(
            away,
            json!({"requestId":away["requestId"],"status":"moved",
                "place":{"path":"src/b.rs","line":4},"text":"src/b.rs:4: can fail"})
        );
        assert!(posted().is_empty());
        // A draft on a line the diff does not show says it in its text: right as long as nothing
        // changed its file, and never said twice.
        let hidden = |path: &'static str| {
            request(
                &rig,
                MessageType::CREATE_BITBUCKET_PULL_REQUEST_COMMENT,
                json!({"projectKey":"PRJ","slug":"app","id":6,"text":format!("{path}:40: can fail"),
                    "anchor":{"path":path},"commit":"0123abc"}),
            )
        };
        let still = hidden("src/a.rs").await.payload.unwrap();
        assert_eq!(still["status"], "ok", "{still}");
        assert_eq!(posted()[0]["text"], "src/a.rs:40: can fail");
        let away = hidden("src/b.rs").await.payload.unwrap();
        assert_eq!(
            away["place"],
            json!({"path":"src/b.rs","line":40}),
            "{away}"
        );
        assert_eq!(away["text"], "src/b.rs:40: can fail");
        assert!(posted().is_empty());
        // The server cut the diff and names the file among the changed ones: it is not gone.
        fake.diff_cut.store(true, Ordering::SeqCst);
        let cut = hidden("src/far.rs").await.payload.unwrap();
        assert_eq!(cut["status"], "ok", "{cut}");
        let there = posted()[0]["anchor"].clone();
        assert_eq!(
            (&there["path"], &there["line"]),
            (&json!("src/far.rs"), &Value::Null)
        );
        // A comment the user wrote on the diff names no commit: it is posted as it is.
        let own = request(
            &rig,
            MessageType::CREATE_BITBUCKET_PULL_REQUEST_COMMENT,
            json!({"projectKey":"PRJ","slug":"app","id":6,"text":"mine","anchor":on(3)}),
        )
        .await
        .payload
        .unwrap();
        assert_eq!(own["status"], "ok", "{own}");
        assert_eq!(posted().len(), 1);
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
