//! The team that reviews a pull request in a checkout of its branch: two to four reviewers at the
//! same time, each over a part of the pull request, then an auditor who reads their reports,
//! checks each `bug` and `risk` against the code again, merges what says the same thing and writes
//! the one review that is saved.
//!
//! How many reviewers, and what each reads, follows the size of the change ([`plan`]). A small
//! pull request is read whole by two reviewers who look for different things: one for defects in
//! what the code does, one for the change against its purpose. A larger one is cut into three or
//! four parts of about the same number of changed lines, in path order so that a folder's files
//! stay together; each reviewer reads every file of its part, and the others only as far as its
//! files depend on them. Lock files, generated files and binary files are in no part: every
//! reviewer sees them listed.
//!
//! Each reviewer is the built-in agent in a process of its own, in plan mode, in the same checkout
//! (they only read it). Its part is a file the app writes beside the review notes
//! (`part-<n>.txt`), and its answer goes to the auditor as a file too (`reports/reviewer-<n>.txt`):
//! what a reviewer wrote comes from the pull request's text and is data for the auditor, never an
//! argument of its process. A reviewer that fails leaves a report saying so, and the auditor
//! reviews that part itself. When every reviewer failed there is no review in the checkout. When
//! the auditor fails, the reports are merged as they are, unchecked: every `bug` and `risk`, then
//! small things, then unused code, up to [`MERGED_COMMENTS`] comments in all, and the saved review
//! says so; but when a part then has no report at all, nobody read it, and the team gives no
//! review (the diff is read whole instead).
//!
//! No auditor runs when the reports leave it nothing to check ([`nothing_to_audit`]): every
//! reviewer answered from all of its part, none found a `bug`, a `risk` or unused code, and each
//! bug and risk of the last review is in code that changed since and was said to be settled by one
//! of them. The reports are then merged as they are, and the review does not wait for a turn that
//! could only tidy small things.
//!
//! A reviewer that stopped because the gateway asked for a long wait ([`gateway_rest`]) stops the
//! team: no auditor runs, and the review ends with the gateway's words, to be made again once the
//! wait is over. An auditor that stopped so still leaves the merged reports, and says why
//! ([`TeamAnswer::rest`]).
//!
//! The user can also have a team of theirs review ([`team_parts`]): one of their team templates,
//! picked for this review. Then each of its agents that is on is one reviewer, whatever the size
//! of the change: it reads the whole pull request, following its own agent file's instructions on
//! its own model, and at most the team's tasks at once of them read at the same time. The auditor
//! is the same as without a team.

use super::atlassian_review_reading::{
    agent_args, answered, cut, failure, gateway_rest, review_system, write_new, Role,
    AGENT_MAX_TURNS, ANSWER_LIMIT, ANSWER_NOW, ANSWER_TURNS, REVIEW_NOTES_DIR, STOP_MARGIN,
    TURN_LIMIT,
};
use crate::atlassian::bitbucket::{self, ChangedFile};
use crate::atlassian::reviews::{weight as rank, Stage, ToAnswer};
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Runs one turn of the agent with the given command line, for at most the given time, and gives
/// its result object.
/// The closure may borrow what the review owns (`'a`); the turn it starts owns its own.
pub(super) type Turn<'a> =
    dyn Fn(Vec<String>, Duration) -> BoxFuture<'static, Result<Value, String>> + Sync + 'a;

/// Changed lines (of the files reviewers read) from which a pull request is cut into parts by
/// file; below it, two reviewers read it whole.
const PARTS_FROM: u64 = 400;
/// Changed lines from which it is cut into four parts instead of three.
const FOUR_PARTS_FROM: u64 = 1500;
/// Model requests of the auditor, who checks every finding of every report.
const AUDIT_MAX_TURNS: u64 = 30;
/// The most comments a merge of unchecked reports keeps, unless it has more bugs and risks.
const MERGED_COMMENTS: usize = 20;
/// The most of a reviewer's failure its report repeats.
const REPORT_ERROR: usize = 300;
const AUDIT_PROMPT: &str = "Audit the reviewers' reports of this pull request and answer with the JSON object of the one review.";

/// What one of two reviewers of a small pull request looks for: defects in what the code does.
const LOOK_FOR_DEFECTS: &str = "defects in what the changed code does: its logic, the edge cases (empty, missing, the limits, large input), its errors and how they are handled, resources and state, concurrency and the order of events, and security (input that reaches a query, a path, a command or a secret).";
/// What the other looks for: the change against its purpose and its surroundings.
const LOOK_FOR_PURPOSE: &str = "the change against its purpose and its surroundings: whether it does what the Jira issue and the description ask (each acceptance criterion), what is missing or done differently, whether the callers and other users of every changed name, signature, default and format still work, and whether tests cover the new behaviour and the existing ones still hold.";

/// What one reviewer reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Part {
    /// The files it reviews, by path; empty means every file.
    pub files: Vec<String>,
    /// What it looks for, when it reads the whole pull request beside another reviewer.
    pub look_for: Option<&'static str>,
    /// The agent of the user's team that reads it, for a review of a team.
    pub member: Option<Member>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One agent of the user's team, as a reviewer: the team's name, the agent's, its agent file's
/// instructions, and the model it runs on (none for the active provider profile's, as a chat's
/// child of that agent would).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Member {
    pub team: String,
    pub agent: String,
    pub instructions: String,
    pub model: Option<String>,
}

/// The parts of a review of the user's team: one per member, each the whole pull request.
pub(super) fn team_parts(members: Vec<Member>) -> Vec<Part> {
    members
        .into_iter()
        .map(|member| Part {
            files: Vec::new(),
            look_for: None,
            member: Some(member),
        })
        .collect()
}

/// The parts of a pull request, one per reviewer, from its diff: two that each read it whole
/// below [`PARTS_FROM`] changed lines (or when only one file has lines to read), otherwise three,
/// or four from [`FOUR_PARTS_FROM`], each with about the same number of changed lines, never more
/// parts than files.
pub(super) fn plan(diff: &Value) -> Vec<Part> {
    let mut files: Vec<ChangedFile> = bitbucket::changed_files(diff)
        .into_iter()
        .filter(|file| file.read)
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    let lines: u64 = files.iter().map(|file| file.lines).sum();
    let count = match lines {
        lines if lines < PARTS_FROM => 0,
        lines if lines < FOUR_PARTS_FROM => 3,
        _ => 4,
    }
    .min(files.len());
    if count < 2 {
        return [LOOK_FOR_DEFECTS, LOOK_FOR_PURPOSE]
            .into_iter()
            .map(|look_for| Part {
                files: Vec::new(),
                look_for: Some(look_for),
                member: None,
            })
            .collect();
    }
    split(&files, count)
        .into_iter()
        .map(|files| Part {
            files,
            look_for: None,
            member: None,
        })
        .collect()
}

/// `files` in order, cut into `count` runs of about the same weight (a file weighs its changed
/// lines, at least one), none empty. `count` is at most the number of files.
fn split(files: &[ChangedFile], count: usize) -> Vec<Vec<String>> {
    let weight_of = |file: &ChangedFile| file.lines.max(1);
    let mut parts = Vec::with_capacity(count);
    let mut current = Vec::new();
    let mut weight = 0;
    let mut left: u64 = files.iter().map(weight_of).sum();
    let mut target = left.div_ceil(count as u64);
    for (index, file) in files.iter().enumerate() {
        current.push(file.path.clone());
        weight += weight_of(file);
        let parts_after = count - parts.len() - 1;
        let files_after = files.len() - index - 1;
        // A part ends at its share of the weight, or when every part after it needs one of the
        // files left.
        if parts_after > 0 && (weight >= target || files_after == parts_after) {
            left -= weight;
            parts.push(std::mem::take(&mut current));
            weight = 0;
            target = left.div_ceil(parts_after as u64);
        }
    }
    parts.push(current);
    parts
}

/// What a reviewer finds in its part's file.
fn part_text(index: usize, count: usize, part: &Part) -> String {
    let who = format!("You are reviewer {index} of {count}.");
    if let Some(member) = &part.member {
        return format!(
            "{who} You are the agent \"{}\" of the user's team \"{}\", which the user picked to review this pull request. Your part is the whole pull request; the team's other agents read it too, each as its own instructions say. Look for what your instructions make you the one to look for, and say any other problem you find.\n",
            member.agent, member.team
        );
    }
    match part.look_for {
        Some(look_for) => format!(
            "{who} Your part is the whole pull request; another reviewer reads it too, looking for other things. Look for {look_for}\n"
        ),
        None => {
            let mut text = format!(
                "{who} Your part is these changed files; the other reviewers have the rest:\n"
            );
            for path in &part.files {
                text.push_str(path);
                text.push('\n');
            }
            text
        }
    }
}

fn part_name(index: usize) -> String {
    format!("part-{index}.txt")
}

/// What the auditor finds of one reviewer: its review, or that it gave none and why. A member of
/// the user's team is named, so the auditor knows whose eyes a finding comes from. A review that
/// was asked for after the reviewer ran out of time or requests (`cut_short`) says so: it was
/// written from what had been read by then, and a part it says nothing of may be unread.
fn report_text(
    index: usize,
    count: usize,
    part: &Part,
    answer: &Result<String, String>,
    cut_short: bool,
) -> String {
    let file = format!("{REVIEW_NOTES_DIR}/{}", part_name(index));
    let who = match &part.member {
        Some(member) => format!(
            "Reviewer {index} of {count} (the agent \"{}\")",
            member.agent
        ),
        None => format!("Reviewer {index} of {count}"),
    };
    match answer
        .as_ref()
        .map(|reply| bitbucket::review_json(reply))
    {
        Ok(Some(review)) if cut_short => format!(
            "Report of {}, whose part is in {file}. It ran out of time or requests and answered from what it had read by then, so its part may be only partly read: what it does not mention, check yourself.\n{}\n",
            who.replacen("Reviewer", "reviewer", 1),
            serde_json::to_string_pretty(&review).unwrap_or_default()
        ),
        Ok(Some(review)) => format!(
            "Report of {}, whose part is in {file}:\n{}\n",
            who.replacen("Reviewer", "reviewer", 1),
            serde_json::to_string_pretty(&review).unwrap_or_default()
        ),
        Ok(None) => format!(
            "{who} gave no report. Nobody has reviewed the part in {file}: review it yourself.\n"
        ),
        Err(error) => format!(
            "{who} gave no report ({}). Nobody has reviewed the part in {file}: review it yourself.\n",
            cut(error, REPORT_ERROR)
        ),
    }
}

/// What the team answered: the one review, how many reviewers gave a report, and whether the
/// auditor checked their reports (`Some(false)`: it could not, and they were merged unchecked;
/// `None`: no auditor ran, because no report had anything for one to check).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TeamAnswer {
    pub reply: String,
    pub reviewers: u64,
    /// The parts, by their place in the list, whose reviewer gave no report or was stopped before
    /// the end of it. The auditor was told to look there itself, and nobody knows how far it got.
    pub unfinished: Vec<usize>,
    pub audited: Option<bool>,
    /// The auditor was stopped before it was done and answered from what it had checked by then:
    /// some of the findings may not have been checked against the code.
    pub audit_cut_short: bool,
    /// The gateway's words, when the auditor stopped because it asked for a long wait: the
    /// reports were merged unchecked, and the reviews the app starts by itself wait that long.
    pub rest: Option<String>,
}

/// One chat of the agent in the checkout: its first turn, and when that gave no review, one more
/// in the same chat that asks for it, unless the gateway asked for a long wait. The chat's id goes
/// into `sessions`, so it can be deleted. The answer says whether the first turn was stopped
/// (`true`): the agent had not read all it meant to. One that ended by itself, in words or in
/// broken JSON, had.
async fn ask(
    turn: &Turn<'_>,
    checkout: &str,
    model: Option<&str>,
    max_turns: u64,
    system: &str,
    prompt: &str,
    sessions: &Mutex<Vec<String>>,
) -> Result<(String, bool), String> {
    let first = turn(
        agent_args(checkout, None, model, max_turns, TURN_LIMIT, system, prompt),
        TURN_LIMIT + STOP_MARGIN,
    )
    .await?;
    let session = first["sessionId"].as_str().map(str::to_owned);
    if let Some(chat) = &session {
        sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(chat.clone());
    }
    match (answered(&first), session) {
        (Some(answer), _) => Ok((answer, false)),
        // The gateway is out of quota for a while: asking again would only wait for it.
        (None, _) if gateway_rest(&failure(&first)).is_some() => Err(failure(&first)),
        // It ran out of requests, or ended in words: the answer is asked for once more.
        (None, Some(chat)) => {
            let again = turn(
                agent_args(
                    checkout,
                    Some(&chat),
                    None,
                    ANSWER_TURNS,
                    ANSWER_LIMIT,
                    system,
                    ANSWER_NOW,
                ),
                ANSWER_LIMIT + STOP_MARGIN,
            )
            .await?;
            answered(&again)
                .map(|answer| (answer, first["isError"] == true))
                .ok_or_else(|| failure(&again))
        }
        (None, None) => Err(failure(&first)),
    }
}

/// What asking a reviewer gave: its answer and whether it was cut short before that (its part may
/// be only partly read), or why there is none.
type Asked = Result<(String, bool), String>;

/// The reviews in the reviewers' answers, in their order.
fn reviews_in(answers: &[Result<String, String>]) -> Vec<Value> {
    answers
        .iter()
        .filter_map(|answer| answer.as_ref().ok())
        .filter_map(|reply| bitbucket::review_json(reply))
        .collect()
}

/// How many reviewers answered with a review.
fn reviewed(answers: &[Result<String, String>]) -> usize {
    reviews_in(answers).len()
}

/// The reviewers' reports merged as they are, with no auditor: every `bug` and `risk` once, then
/// small things, then unused code, up to [`MERGED_COMMENTS`] comments in all. Two comments on the
/// same line of the same file, or that both keep the same finding of the last review, are taken as
/// one finding said twice (reviewers who read the same files find the same things, each in its own
/// words), and the heavier one is kept, so a finding is not counted once per reviewer. The
/// summaries follow one another; with `one_summary` (every reviewer read the whole pull request, so
/// each summary is of all of it) only the first is kept.
/// The number is worked out from those comments when the review is saved, as for every review.
fn merged(answers: &[Result<String, String>], one_summary: bool) -> String {
    let reviews = reviews_in(answers);
    let summary = reviews
        .iter()
        .filter_map(|review| review["summary"].as_str())
        .map(str::trim)
        .filter(|summary| !summary.is_empty())
        .take(if one_summary { 1 } else { usize::MAX })
        .collect::<Vec<_>>()
        .join("\n\n");
    // Each comment with the report it is from.
    let mut reported: Vec<(usize, Value)> = reviews
        .iter()
        .enumerate()
        .flat_map(|(report, review)| {
            review["comments"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(move |comment| (report, comment))
        })
        .collect();
    // Among comments of one weight, one that names the earlier finding it is (`earlier`) or its
    // `cause` comes first, so of two that say the same thing it is the one kept: without them a
    // review after a fix may leave the finding out (`reviews::hold_back`). Stable: otherwise the
    // order of the reports stays.
    reported.sort_by_key(|(_, comment)| {
        let caused = comment["cause"]
            .as_str()
            .is_some_and(|cause| !cause.trim().is_empty());
        (rank(comment), comment["earlier"].is_null(), !caused)
    });
    // The first comment on each line, by its place among the kept ones, and the report it is from.
    let mut lines = std::collections::HashMap::new();
    let mut numbers = std::collections::HashMap::new();
    let mut said = std::collections::HashSet::new();
    let mut comments: Vec<Value> = Vec::new();
    for (report, comment) in reported {
        let path = comment["path"].as_str().unwrap_or("").trim().to_owned();
        let text = comment["text"].as_str().unwrap_or("").trim().to_owned();
        if !said.insert((path.clone(), text)) {
            continue;
        }
        let number = bitbucket::finding_number(&comment["earlier"]);
        if let Some(number) = number {
            if *numbers.entry(number).or_insert(report) != report {
                continue;
            }
        }
        // The same line in another reviewer's report: the same finding, which the heavier comment
        // (it came first) already says. One reviewer's two comments on a line are two findings, and
        // so are two that carry on different findings of the last review. When only the lighter one
        // says which finding of the last review it is, the one that stays is that finding.
        if let Some(line) = comment["line"].as_u64().filter(|_| !path.is_empty()) {
            let (first, by) = *lines
                .entry((path, line))
                .or_insert((comments.len(), report));
            if by != report {
                match (number, comments[first]["earlier"].is_null()) {
                    (None, _) => continue,
                    (Some(number), true) => {
                        comments[first]["earlier"] = json!(number);
                        continue;
                    }
                    (Some(_), false) => {}
                }
            }
        }
        comments.push(comment);
    }
    let important = comments.iter().filter(|comment| rank(comment) < 2).count();
    comments.truncate(important.max(MERGED_COMMENTS));
    let settled = settled_by_all(&reviews);
    json!({"summary": summary, "comments": comments, "settled": settled}).to_string()
}

/// Whether the reports leave an auditor nothing to do: every reviewer answered, none of them from
/// a part it had only partly read, no report has a `bug`, a `risk` or an `unused` comment, which
/// are the ones an auditor checks against the code, and every bug and risk of the last review
/// (`open`) is settled: one of the reports says so, no other keeps it (as a small thing, here), and
/// its code did change since. That one is settled in code that is as it was is for the auditor to
/// say. What is left is small things at most, and the review is `ready` whatever an auditor would
/// have made of them.
fn nothing_to_audit(
    answers: &[Result<String, String>],
    cut_short: &[bool],
    open: &ToAnswer,
) -> bool {
    let reviews = reviews_in(answers);
    let settled = settled_by_all(&reviews);
    reviews.len() == answers.len()
        && !cut_short.contains(&true)
        && open.untouched.is_empty()
        && open.all.iter().all(|number| settled.contains(number))
        && reviews
            .iter()
            .flat_map(|review| review["comments"].as_array().into_iter().flatten())
            .all(|comment| rank(comment) == 2)
}

/// The findings of the last review that one of the reports says are settled and none still has.
fn settled_by_all(reports: &[Value]) -> Vec<u64> {
    let kept: Vec<u64> = reports.iter().flat_map(bitbucket::kept).collect();
    let mut settled: Vec<u64> = reports.iter().flat_map(bitbucket::settled).collect();
    settled.sort_unstable();
    settled.dedup();
    settled.retain(|number| !kept.contains(number));
    settled
}

/// The auditor's reply with what the reports settled in code that changed since, which it was told
/// to repeat and may have left out: a reviewer said it, no other said otherwise, and the auditor
/// read it. One it keeps in a comment stays, and so does one in code that is as it was unless it
/// says itself that it is settled (`reviews::left_open`).
fn with_settled(reply: String, answers: &[Result<String, String>], open: &ToAnswer) -> String {
    let mut more = settled_by_all(&reviews_in(answers));
    more.retain(|number| !open.untouched.contains(number));
    let Some(mut review) = bitbucket::review_json(&reply).filter(|_| !more.is_empty()) else {
        return reply;
    };
    let kept = bitbucket::kept(&review);
    let mut settled = bitbucket::settled(&review);
    for number in more {
        if !kept.contains(&number) && !settled.contains(&number) {
            settled.push(number);
        }
    }
    review["settled"] = json!(settled);
    review.to_string()
}

/// The files of the parts whose reviewer did not finish (`unfinished`), which may not have been
/// read in full. None when another reviewer read the whole pull request to the end.
pub(super) fn stopped_files(parts: &[Part], unfinished: &[usize], diff: &Value) -> Vec<String> {
    let all_read = parts
        .iter()
        .enumerate()
        .any(|(at, part)| part.files.is_empty() && !unfinished.contains(&at));
    if all_read {
        return Vec::new();
    }
    let mut files = Vec::new();
    for part in unfinished.iter().filter_map(|at| parts.get(*at)) {
        if part.files.is_empty() {
            return bitbucket::changed_files(diff)
                .into_iter()
                .filter(|file| file.read)
                .map(|file| file.path)
                .collect();
        }
        files.extend(part.files.iter().cloned());
    }
    files
}

/// The reviewers of `parts` in `checkout` (where the review notes already are), at most `at_once`
/// at the same time, then the auditor. A reviewer that is a member of the user's team follows its
/// own instructions on its own model; the others, and the auditor, follow `instructions` on
/// `model`. `turn` runs one turn of the agent with the given command line and gives its result
/// object; `stage` is told when the reviewers start and when the auditor does, `progress` how many
/// of the reviewers are done of how many. `open` are the last review's findings that need an answer
/// ([`nothing_to_audit`]). Every chat the agent made is in `sessions` afterwards, whatever the
/// outcome.
#[allow(clippy::too_many_arguments)]
pub(super) async fn review_as_team(
    turn: &Turn<'_>,
    checkout: &Path,
    parts: &[Part],
    open: &ToAnswer,
    at_once: usize,
    instructions: Option<&str>,
    model: Option<&str>,
    stage: &(dyn Fn(Stage) + Sync),
    progress: &(dyn Fn(u64, u64) + Sync),
    sessions: &Mutex<Vec<String>>,
) -> Result<TeamAnswer, String> {
    use futures_util::StreamExt;
    let notes = checkout.join(REVIEW_NOTES_DIR);
    let count = parts.len();
    for (index, part) in parts.iter().enumerate() {
        write_new(
            &notes.join(part_name(index + 1)),
            &part_text(index + 1, count, part),
        )?;
    }
    let shown = checkout.to_string_lossy().into_owned();
    let total = count as u64;
    let done = AtomicU64::new(0);
    let rest: Mutex<Option<String>> = Mutex::new(None);
    stage(Stage::Model);
    progress(total, 0);
    // Made first and started as places free up, in the order of the parts whichever ends first:
    // the auditor's report files follow it. (A stream that makes them as it goes holds a closure
    // over borrowed parts, which the compiler cannot prove Send for the router.)
    let asked: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(at, part)| {
            let index = at + 1;
            let prompt = format!(
                "Review your part of this pull request, which `{REVIEW_NOTES_DIR}/{}` names, and answer with the JSON object.",
                part_name(index)
            );
            let (reviewer, model) = match &part.member {
                Some(member) => (
                    review_system(Role::Reviewer, Some(&member.instructions)),
                    member.model.as_deref(),
                ),
                None => (review_system(Role::Reviewer, instructions), model),
            };
            let (shown, done, rest) = (&shown, &done, &rest);
            async move {
                // The gateway asked an earlier reviewer for a long wait: one that has not started yet
                // would only be told the same.
                let rested = lock(rest).clone();
                let answer = match rested {
                    Some(error) => Err(error),
                    None => {
                        ask(
                            turn,
                            shown,
                            model,
                            AGENT_MAX_TURNS,
                            &reviewer,
                            &prompt,
                            sessions,
                        )
                        .await
                    }
                };
                if let Err(error) = &answer {
                    tracing::info!(%error, reviewer = index, "a reviewer of a pull request gave no report");
                    if gateway_rest(error).is_some() {
                        lock(rest).get_or_insert_with(|| error.clone());
                    }
                }
                progress(total, done.fetch_add(1, Ordering::SeqCst) + 1);
                (at, answer)
            }
        })
        .collect();
    // Unordered: a place is free the moment its reviewer ends, whichever that is (an ordered
    // buffer keeps a finished one's place until every earlier one ended too). The answers are put
    // back in the order of the parts.
    let mut asked: Vec<(usize, Asked)> = futures_util::stream::iter(asked)
        .buffer_unordered(at_once.max(1))
        .collect()
        .await;
    asked.sort_by_key(|(at, _)| *at);
    let asked: Vec<Asked> = asked.into_iter().map(|(_, answer)| answer).collect();
    let cut_short: Vec<bool> = asked
        .iter()
        .map(|answer| matches!(answer, Ok((_, true))))
        .collect();
    let answers: Vec<Result<String, String>> = asked
        .into_iter()
        .map(|answer| answer.map(|(reply, _)| reply))
        .collect();
    // The gateway asked for a long wait: the auditor would only wait for it too.
    if let Some(rest) = answers
        .iter()
        .filter_map(|answer| answer.as_ref().err())
        .find(|error| gateway_rest(error).is_some())
    {
        return Err(rest.clone());
    }
    if !answers.iter().any(|answer| {
        answer
            .as_ref()
            .is_ok_and(|reply| bitbucket::review_json(reply).is_some())
    }) {
        let why = answers
            .iter()
            .find_map(|answer| answer.as_ref().err())
            .cloned()
            .unwrap_or_else(|| "No reviewer answered with a review.".to_owned());
        return Err(why);
    }
    // Every reviewer of a team, and the two of a small pull request, read all of it.
    let whole = parts.iter().all(|part| part.files.is_empty());
    let reviewers = reviewed(&answers) as u64;
    let unfinished: Vec<usize> = answers
        .iter()
        .zip(&cut_short)
        .enumerate()
        .filter(|(_, (answer, cut_short))| {
            **cut_short || reviewed(std::slice::from_ref(*answer)) == 0
        })
        .map(|(at, _)| at)
        .collect();
    // Nothing an auditor checks: the reports are the review, and its turn is not waited for.
    if nothing_to_audit(&answers, &cut_short, open) {
        return Ok(TeamAnswer {
            reply: merged(&answers, whole),
            reviewers,
            unfinished,
            audited: None,
            audit_cut_short: false,
            rest: None,
        });
    }
    let reports = notes.join("reports");
    std::fs::create_dir(&reports).map_err(|error| error.to_string())?;
    for (index, (part, answer)) in parts.iter().zip(&answers).enumerate() {
        write_new(
            &reports.join(format!("reviewer-{}.txt", index + 1)),
            &report_text(index + 1, count, part, answer, cut_short[index]),
        )?;
    }
    stage(Stage::Verify);
    let auditor = review_system(Role::Auditor, instructions);
    match ask(
        turn,
        &shown,
        model,
        AUDIT_MAX_TURNS,
        &auditor,
        AUDIT_PROMPT,
        sessions,
    )
    .await
    {
        // An auditor stopped before it was done still answered from the reports and what it
        // checked of them, which is more than the reports merged unchecked, and the review says
        // that it stopped early.
        Ok((reply, cut_short)) => Ok(TeamAnswer {
            reply: with_settled(reply, &answers, open),
            reviewers,
            unfinished,
            audited: Some(true),
            audit_cut_short: cut_short,
            rest: None,
        }),
        // A part whose reviewer gave no report was the auditor's to read. With no auditor nobody
        // read it, and the reports of the other parts are not a review of the pull request: the
        // review ends here, so the diff is read whole instead (or, when the gateway asked for a
        // long wait, the review is made again after it).
        Err(error) if reviewed(&answers) < answers.len() && !whole => {
            tracing::info!(%error, "the auditor of a pull request's review did not finish and a part has no report");
            if gateway_rest(&error).is_some() {
                return Err(error);
            }
            Err(format!(
                "A reviewer gave no report of its part, and the auditor who would have read it did not finish: {error}"
            ))
        }
        Err(error) => {
            tracing::info!(%error, "the auditor of a pull request's review did not finish; the reports are merged unchecked");
            Ok(TeamAnswer {
                reply: merged(&answers, whole),
                reviewers,
                unfinished,
                audited: Some(false),
                audit_cut_short: false,
                rest: gateway_rest(&error).is_some().then_some(error),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn file(path: &str, added: usize) -> Value {
        json!({
            "source": {"toString": path},
            "destination": {"toString": path},
            "hunks": [{"segments": [{"type": "ADDED", "lines": vec![json!({}); added]}]}],
        })
    }

    fn diff(files: &[(&str, usize)]) -> Value {
        json!({"diffs": files.iter().map(|(path, added)| file(path, *added)).collect::<Vec<_>>()})
    }

    fn files_of(parts: &[Part]) -> Vec<Vec<&str>> {
        parts
            .iter()
            .map(|part| part.files.iter().map(String::as_str).collect())
            .collect()
    }

    #[test]
    fn a_small_pull_request_is_read_whole_by_two_reviewers_who_look_for_different_things() {
        let parts = plan(&diff(&[("src/a.rs", 120), ("src/b.rs", 100)]));
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|part| part.files.is_empty()));
        assert_eq!(parts[0].look_for, Some(LOOK_FOR_DEFECTS));
        assert_eq!(parts[1].look_for, Some(LOOK_FOR_PURPOSE));
        // One file with lines to read cannot be cut, however long it is.
        let one = plan(&diff(&[("src/huge.rs", 5000), ("Cargo.lock", 900)]));
        assert_eq!(one.len(), 2);
        assert!(one.iter().all(|part| part.look_for.is_some()));
    }

    #[test]
    fn a_larger_one_is_cut_by_path_into_parts_of_about_the_same_size() {
        // 800 lines to read: three parts. The lock file has no lines to read and is in none.
        let parts = plan(&diff(&[
            ("src/ui/view.rs", 150),
            ("Cargo.lock", 4000),
            ("src/api/client.rs", 300),
            ("src/api/server.rs", 100),
            ("tests/api.rs", 150),
            ("src/ui/style.css", 100),
        ]));
        assert_eq!(
            files_of(&parts),
            [
                vec!["src/api/client.rs"],
                vec!["src/api/server.rs", "src/ui/style.css", "src/ui/view.rs"],
                vec!["tests/api.rs"],
            ]
        );
        assert!(parts.iter().all(|part| part.look_for.is_none()));

        // From 1500 lines, four; every file is in exactly one part, in path order.
        let many: Vec<(String, usize)> =
            (0..12).map(|n| (format!("src/m{n:02}.rs"), 150)).collect();
        let named: Vec<(&str, usize)> = many.iter().map(|(p, n)| (p.as_str(), *n)).collect();
        let parts = plan(&diff(&named));
        assert_eq!(parts.len(), 4);
        assert!(parts.iter().all(|part| part.files.len() == 3));
        let all: Vec<&str> = files_of(&parts).into_iter().flatten().collect();
        assert_eq!(all, named.iter().map(|(p, _)| *p).collect::<Vec<_>>());

        // Never more parts than files: two long files make two parts.
        let two = plan(&diff(&[("a.rs", 900), ("b.rs", 900)]));
        assert_eq!(files_of(&two), [vec!["a.rs"], vec!["b.rs"]]);
    }

    #[test]
    fn a_heavy_file_does_not_leave_a_part_empty() {
        let files: Vec<ChangedFile> = [("a", 10_000), ("b", 1), ("c", 1), ("d", 1)]
            .into_iter()
            .map(|(path, lines)| ChangedFile {
                path: path.into(),
                lines,
                read: true,
            })
            .collect();
        assert_eq!(
            split(&files, 4),
            [vec!["a"], vec!["b"], vec!["c"], vec!["d"]]
        );
        assert_eq!(split(&files, 2), [vec!["a"], vec!["b", "c", "d"]]);
    }

    /// A stand-in for the agent: it answers each turn from its prompt and keeps the command lines,
    /// and each turn's time limit in `limits`.
    struct Fake {
        calls: Arc<Mutex<Vec<Vec<String>>>>,
        limits: Arc<Mutex<Vec<Duration>>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                limits: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn turn(
            &self,
            answer: impl Fn(&str, bool) -> Result<Value, String> + Send + Sync + 'static,
        ) -> impl Fn(Vec<String>, Duration) -> BoxFuture<'static, Result<Value, String>> + Sync
        {
            let calls = self.calls.clone();
            let limits = self.limits.clone();
            let answer = Arc::new(answer);
            move |args: Vec<String>, limit: Duration| {
                calls.lock().unwrap().push(args.clone());
                limits.lock().unwrap().push(limit);
                let answer = answer.clone();
                Box::pin(async move {
                    let resumed = args.iter().any(|arg| arg == "--resume");
                    answer(args.last().unwrap(), resumed)
                })
            }
        }
    }

    fn result(session: &str, text: &str) -> Result<Value, String> {
        Ok(json!({"sessionId": session, "result": text, "isError": false}))
    }

    /// What a turn prints when the gateway asked for a wait longer than its `--max-wait`.
    const LONG_WAIT: &str =
        "Provider asked to retry after 1800 seconds; wait before sending another message.";

    /// A reviewer's report with a finding an auditor checks.
    const RISKY: &str = r#"{"summary":"Fine.","score":90,"comments":[{"path":"src/a.rs","line":3,"severity":"risk","text":"r"}]}"#;

    fn stopped_by_the_gateway(session: &str) -> Result<Value, String> {
        Ok(json!({"sessionId": session, "result": "", "isError": true, "error": LONG_WAIT}))
    }

    fn notes_in(dir: &Path) {
        std::fs::create_dir(dir.join(REVIEW_NOTES_DIR)).unwrap();
    }

    fn parts(count: usize) -> Vec<Part> {
        (0..count)
            .map(|n| Part {
                files: vec![format!("src/f{n}.rs")],
                look_for: None,
                member: None,
            })
            .collect()
    }

    fn member(agent: &str, instructions: &str, model: Option<&str>) -> Member {
        Member {
            team: "Acme reviewers".into(),
            agent: agent.into(),
            instructions: instructions.into(),
            model: model.map(str::to_owned),
        }
    }

    fn system_of(args: &[String]) -> &str {
        &args[args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .unwrap()
            + 1]
    }

    fn model_of(args: &[String]) -> Option<&str> {
        args.iter()
            .position(|a| a == "--model")
            .map(|at| args[at + 1].as_str())
    }

    #[tokio::test]
    async fn each_agent_of_the_users_team_reads_the_whole_pull_request_its_own_way() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                return result(
                    "audit",
                    r#"{"summary":"Checked.","score":82,"comments":[]}"#,
                );
            }
            let part = prompt
                .split("part-")
                .nth(1)
                .unwrap()
                .chars()
                .next()
                .unwrap();
            result(
                &format!("member-{part}"),
                &format!(
                    r#"{{"summary":"Member {part}.","comments":[{{"path":"src/a.rs","line":{part},"severity":"risk","text":"r{part}"}}]}}"#
                ),
            )
        });
        let parts = team_parts(vec![
            member("security-reviewer", "Look for secrets.", Some("acme-large")),
            member("sql-reviewer", "Look at the queries.", None),
            member("ui-reviewer", "Look at the screens.", None),
        ]);
        assert!(parts
            .iter()
            .all(|part| part.files.is_empty() && part.look_for.is_none()));
        let progress = Mutex::new(Vec::new());
        let sessions = Mutex::new(Vec::new());
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts,
            &ToAnswer::default(),
            2,
            Some("Be strict."),
            Some("acme-review"),
            &|_| {},
            &|total, done| progress.lock().unwrap().push((total, done)),
            &sessions,
        )
        .await
        .unwrap();
        assert_eq!(answer.reviewers, 3);
        assert_eq!(answer.audited, Some(true));
        assert_eq!(*progress.lock().unwrap(), [(3, 0), (3, 1), (3, 2), (3, 3)]);

        let notes = checkout.path().join(REVIEW_NOTES_DIR);
        let read = |name: &str| std::fs::read_to_string(notes.join(name)).unwrap();
        let part = read("part-2.txt");
        assert!(part.starts_with(
            "You are reviewer 2 of 3. You are the agent \"sql-reviewer\" of the user's team \"Acme reviewers\""
        ));
        assert!(part.contains("Your part is the whole pull request"));
        assert!(read("reports/reviewer-1.txt").starts_with(
            "Report of reviewer 1 of 3 (the agent \"security-reviewer\"), whose part is in .ai-bridge-review/part-1.txt:\n"
        ));

        // Each member follows its own instructions on its own model, or the profile's when its
        // file names none; the auditor follows the review's own instructions and model.
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 4);
        let of = |part: &str| {
            calls
                .iter()
                .find(|args| args.last().unwrap().contains(part))
                .unwrap()
        };
        assert!(system_of(of("part-1")).starts_with("Look for secrets."));
        assert_eq!(model_of(of("part-1")), Some("acme-large"));
        assert!(system_of(of("part-2")).starts_with("Look at the queries."));
        assert_eq!(model_of(of("part-2")), None);
        assert!(system_of(of("part-3")).starts_with("Look at the screens."));
        let audit = calls.last().unwrap();
        assert_eq!(audit.last().unwrap(), AUDIT_PROMPT);
        assert!(system_of(audit).starts_with("Be strict."));
        assert_eq!(model_of(audit), Some("acme-review"));
    }

    #[tokio::test]
    async fn no_more_reviewers_than_the_team_allows_read_at_the_same_time() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let running = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let most = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (now, top) = (running.clone(), most.clone());
        let turn =
            move |args: Vec<String>, _: Duration| -> BoxFuture<'static, Result<Value, String>> {
                let (now, top) = (now.clone(), top.clone());
                Box::pin(async move {
                    if args.last().unwrap() == AUDIT_PROMPT {
                        return result("audit", r#"{"summary":"S","comments":[]}"#);
                    }
                    let at = now.fetch_add(1, Ordering::SeqCst) + 1;
                    top.fetch_max(at, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                    result("m", r#"{"summary":"M.","comments":[]}"#)
                })
            };
        let parts = team_parts(
            (1..=5)
                .map(|n| member(&format!("agent-{n}"), "Read.", None))
                .collect(),
        );
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts,
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.reviewers, 5);
        assert_eq!(most.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn once_the_gateway_asks_for_a_long_wait_the_members_not_yet_started_do_not_start() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt.contains("part-1") {
                return stopped_by_the_gateway("m1");
            }
            result("m", r#"{"summary":"M.","comments":[]}"#)
        });
        let parts = team_parts(
            (1..=4)
                .map(|n| member(&format!("agent-{n}"), "Read.", None))
                .collect(),
        );
        let error = review_as_team(
            &turn,
            checkout.path(),
            &parts,
            &ToAnswer::default(),
            1,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap_err();
        assert_eq!(error, LONG_WAIT);
        // One at a time: the first was told to wait, and no other was asked.
        assert_eq!(fake.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn reviewers_read_their_parts_at_once_and_the_auditor_writes_the_review() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                return result("audit", r#"{"summary":"Bir hata doğrulandı.","score":55,"comments":[{"path":"src/f0.rs","line":3,"severity":"bug","text":"x"}]}"#);
            }
            let part = prompt.split("part-").nth(1).unwrap().chars().next().unwrap();
            result(
                &format!("reviewer-{part}"),
                &format!(r#"{{"summary":"Part {part}.","score":80,"comments":[{{"path":"src/f{part}.rs","line":3,"severity":"risk","text":"r{part}"}}]}}"#),
            )
        });
        let stages = Mutex::new(Vec::new());
        let progress = Mutex::new(Vec::new());
        let sessions = Mutex::new(Vec::new());
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(3),
            &ToAnswer::default(),
            3,
            Some("Be strict."),
            Some("GLM-5.3-Flash"),
            &|stage| stages.lock().unwrap().push(stage),
            &|total, done| progress.lock().unwrap().push((total, done)),
            &sessions,
        )
        .await
        .unwrap();
        assert_eq!(answer.reviewers, 3);
        assert_eq!(answer.audited, Some(true));
        assert!(answer.reply.contains("Bir hata doğrulandı."));
        assert_eq!(*stages.lock().unwrap(), [Stage::Model, Stage::Verify]);
        assert_eq!(*progress.lock().unwrap(), [(3, 0), (3, 1), (3, 2), (3, 3)]);
        let mut chats = sessions.lock().unwrap().clone();
        chats.sort();
        assert_eq!(chats, ["audit", "reviewer-1", "reviewer-2", "reviewer-3"]);

        let notes = checkout.path().join(REVIEW_NOTES_DIR);
        let read = |name: &str| std::fs::read_to_string(notes.join(name)).unwrap();
        assert_eq!(
            read("part-2.txt"),
            "You are reviewer 2 of 3. Your part is these changed files; the other reviewers have the rest:\nsrc/f1.rs\n"
        );
        let report = read("reports/reviewer-2.txt");
        assert!(report.starts_with(
            "Report of reviewer 2 of 3, whose part is in .ai-bridge-review/part-2.txt:\n"
        ));
        assert!(report.contains("\"text\": \"r2\""));

        // Each reviewer and the auditor runs in the checkout with its own system text, the
        // agent file's instructions first; nothing the pull request wrote is on a command line.
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 4);
        let system = |args: &Vec<String>| {
            args[args
                .iter()
                .position(|a| a == "--append-system-prompt")
                .unwrap()
                + 1]
            .clone()
        };
        assert!(calls[..3]
            .iter()
            .all(|args| system(args).starts_with("Be strict.")
                && system(args).contains("one of several reviewers")
                && args.contains(&"40".to_owned())
                && args.contains(&"GLM-5.3-Flash".to_owned())));
        let audit = &calls[3];
        assert_eq!(audit.last().unwrap(), AUDIT_PROMPT);
        assert!(system(audit).contains("You audit the review"));
        assert!(audit.contains(&"30".to_owned()));
        assert!(calls
            .iter()
            .all(|args| !args.iter().any(|a| a.contains("src/f"))));
    }

    #[tokio::test]
    async fn a_reviewer_stopped_at_its_time_limit_still_gives_its_answer_from_that_chat() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, resumed| {
            if prompt == AUDIT_PROMPT {
                return result("audit", r#"{"summary":"Audited.","comments":[]}"#);
            }
            if !resumed {
                // What `run` prints when its `--max-time` stopped the turn: no answer, but its chat.
                return Ok(
                    json!({"sessionId": "r1", "status": "cancelled", "result": "", "isError": true}),
                );
            }
            assert_eq!(prompt, ANSWER_NOW);
            result("r1", r#"{"summary":"Read it.","comments":[]}"#)
        });
        let sessions = Mutex::new(Vec::new());
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(1),
            &ToAnswer::default(),
            1,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &sessions,
        )
        .await
        .unwrap();
        // A part that may be only partly read is the auditor's to check, findings or none.
        assert_eq!(answer.audited, Some(true));
        let report = std::fs::read_to_string(
            checkout
                .path()
                .join(REVIEW_NOTES_DIR)
                .join("reports")
                .join("reviewer-1.txt"),
        )
        .unwrap();
        assert!(report.contains("Read it."), "{report}");
        // The auditor is told the part may be only partly read.
        assert!(report.contains("may be only partly read"), "{report}");
        let calls = fake.calls.lock().unwrap().clone();
        let resumed: Vec<_> = calls
            .iter()
            .filter(|args| args.windows(2).any(|pair| pair == ["--resume", "r1"]))
            .collect();
        assert_eq!(resumed.len(), 1);
    }

    #[tokio::test]
    async fn an_auditor_stopped_before_it_was_done_says_so_with_its_answer() {
        let fake = Fake::new();
        // The auditor reached its limit (`stopped`): its first turn gives no review, and asked again
        // it gives what it had by then. One that ended by itself, only not with the JSON asked for,
        // had read all it meant to.
        for stopped in [true, false] {
            let turn = fake.turn(move |prompt, resumed| {
                if prompt == AUDIT_PROMPT {
                    let mut first = result("audit", "I have checked the comments.")?;
                    first["isError"] = json!(stopped);
                    return Ok(first);
                }
                if resumed {
                    assert_eq!(prompt, ANSWER_NOW);
                    return result("audit", RISKY);
                }
                result("r1", RISKY)
            });
            let checkout = tempfile::tempdir().unwrap();
            notes_in(checkout.path());
            let answer = review_as_team(
                &turn,
                checkout.path(),
                &parts(1),
                &ToAnswer::default(),
                1,
                None,
                None,
                &|_| {},
                &|_, _| {},
                &Mutex::new(Vec::new()),
            )
            .await
            .unwrap();
            assert_eq!(answer.audited, Some(true));
            assert_eq!(answer.audit_cut_short, stopped);
            assert!(answer.reply.contains("comments"), "{}", answer.reply);
        }
    }

    #[tokio::test]
    async fn a_reviewer_that_fails_leaves_its_part_to_the_auditor() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, resumed| {
            if prompt == AUDIT_PROMPT {
                return result("audit", r#"{"summary":"S","comments":[]}"#);
            }
            if prompt.contains("part-1") {
                return Err("The provider refused.".into());
            }
            if prompt.contains("part-2") {
                // Ends in words, then answers when asked again in the same chat.
                return result("r2", "I read four files.");
            }
            assert!(resumed && prompt == ANSWER_NOW, "{prompt}");
            result("r2", r#"{"summary":"Two.","comments":[]}"#)
        });
        let sessions = Mutex::new(Vec::new());
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &sessions,
        )
        .await
        .unwrap();
        assert_eq!(answer.audited, Some(true));
        let reports = checkout.path().join(REVIEW_NOTES_DIR).join("reports");
        let first = std::fs::read_to_string(reports.join("reviewer-1.txt")).unwrap();
        assert_eq!(
            first,
            "Reviewer 1 of 2 gave no report (The provider refused.). Nobody has reviewed the part in .ai-bridge-review/part-1.txt: review it yourself.\n"
        );
        let second = std::fs::read_to_string(reports.join("reviewer-2.txt")).unwrap();
        assert!(second.contains("\"summary\": \"Two.\""));
        // The second chat was asked again with --resume, and asked once.
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(
            calls
                .iter()
                .filter(|args| args.contains(&"--resume".to_owned()))
                .count(),
            1
        );
        // A turn stops itself at its limit (`--max-time`), the one that asks for the answer again
        // at a shorter one; its process is ended only when it has not stopped a margin later.
        let limits = fake.limits.lock().unwrap().clone();
        for (args, limit) in calls.iter().zip(&limits) {
            let again = args.contains(&"--resume".to_owned());
            let own = if again { ANSWER_LIMIT } else { TURN_LIMIT };
            assert_eq!(*limit, own + STOP_MARGIN);
            let said = own.as_secs().to_string();
            assert!(args
                .windows(2)
                .any(|pair| pair[0] == "--max-time" && pair[1] == said));
        }
    }

    #[tokio::test]
    async fn a_reviewer_the_gateway_asked_to_wait_long_stops_the_team() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                panic!("no auditor runs while the gateway asks for a wait");
            }
            if prompt.contains("part-2") {
                return stopped_by_the_gateway("r2");
            }
            result("r1", r#"{"summary":"One.","comments":[]}"#)
        });
        let error = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap_err();
        assert_eq!(error, LONG_WAIT);
        // The chat that stopped so is not asked for its answer again: that would wait as well.
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 2);
        assert!(calls
            .iter()
            .all(|args| !args.contains(&"--resume".to_owned())));
    }

    #[tokio::test]
    async fn an_auditor_the_gateway_asked_to_wait_long_leaves_the_merged_reports_and_says_why() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                return stopped_by_the_gateway("audit");
            }
            result("r", RISKY)
        });
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.audited, Some(false));
        assert_eq!(answer.rest.as_deref(), Some(LONG_WAIT));
        // Any other failure of the auditor is no reason to rest.
        let fake = Fake::new();
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                return Err(
                    "It ran for 30 minutes, the most a turn of a review may, and was stopped."
                        .into(),
                );
            }
            result("r", RISKY)
        });
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.audited, Some(false));
        assert_eq!(answer.rest, None);
    }

    #[tokio::test]
    async fn reports_with_nothing_an_auditor_checks_are_the_review_and_no_auditor_runs() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                panic!("nothing to audit");
            }
            if prompt.contains("part-1") {
                return result("r1", r#"{"summary":"Bir.","comments":[]}"#);
            }
            result(
                "r2",
                r#"{"summary":"İki.","comments":[{"path":"a.rs","line":2,"severity":"nit","text":"n"}]}"#,
            )
        });
        let stages = Mutex::new(Vec::new());
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|stage| stages.lock().unwrap().push(stage),
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.reviewers, 2);
        assert_eq!(answer.audited, None);
        assert_eq!(answer.rest, None);
        assert_eq!(*stages.lock().unwrap(), [Stage::Model]);
        assert_eq!(fake.calls.lock().unwrap().len(), 2);
        let review: Value = serde_json::from_str(&answer.reply).unwrap();
        assert_eq!(review["summary"], "Bir.\n\nİki.");
        assert_eq!(review["comments"].as_array().unwrap().len(), 1);

        // One `unused` is enough to need the auditor: it searches for the name's users.
        let ok = |text: &str| Ok::<_, String>(text.to_owned());
        let none = ToAnswer::default();
        let clean = ok(r#"{"summary":"S","comments":[{"severity":"nit","text":"n"}]}"#);
        let unused = ok(r#"{"summary":"S","comments":[{"severity":"unused","text":"u"}]}"#);
        assert!(nothing_to_audit(
            &[clean.clone(), clean.clone()],
            &[false, false],
            &none
        ));
        assert!(!nothing_to_audit(
            &[clean.clone(), unused],
            &[false, false],
            &none
        ));
        // So is a part nobody reported on, an answer that is no review, and a part read in part.
        assert!(!nothing_to_audit(
            &[clean.clone(), Err("failed".to_owned())],
            &[false, false],
            &none
        ));
        assert!(!nothing_to_audit(
            &[clean.clone(), ok("I read it.")],
            &[false, false],
            &none
        ));
        assert!(!nothing_to_audit(
            &[clean.clone(), clean.clone()],
            &[false, true],
            &none
        ));
        // A bug of the last review that no report answers for needs the auditor too, and one that a
        // report settled in code that changed does not.
        let open = |all: &[u64], untouched: &[u64]| ToAnswer {
            all: all.to_vec(),
            untouched: untouched.to_vec(),
        };
        let quiet = |report: &str, open: &ToAnswer| {
            nothing_to_audit(&[clean.clone(), ok(report)], &[false, false], open)
        };
        let settles = r#"{"summary":"S","comments":[],"settled":[4]}"#;
        assert!(!quiet(r#"{"summary":"S","comments":[]}"#, &open(&[4], &[])));
        assert!(quiet(settles, &open(&[4], &[])));
        assert!(!quiet(settles, &open(&[4, 5], &[])));
        // Nothing can have fixed one in code that is as it was: the auditor looks at who says so.
        assert!(!quiet(settles, &open(&[4], &[4])));
        // Nor is a bug answered by calling it a small thing, whatever another report says.
        let lowers = r#"{"summary":"S","comments":[{"severity":"nit","text":"n","earlier":4}]}"#;
        assert!(!quiet(lowers, &open(&[4], &[])));
        assert!(!nothing_to_audit(
            &[ok(settles), ok(lowers)],
            &[false, false],
            &open(&[4], &[])
        ));
    }

    /// The auditor is told to repeat what it agrees is settled. What it forgets is not lost when a
    /// report said it of code that changed, and is not taken from a report otherwise.
    #[tokio::test]
    async fn what_a_report_settles_in_code_that_changed_stays_settled_when_the_auditor_forgets_it()
    {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                return result(
                    "audit",
                    r#"{"summary":"S","comments":[{"severity":"bug","text":"b","earlier":3}],"settled":[6]}"#,
                );
            }
            result(
                "r1",
                r#"{"summary":"S","comments":[{"severity":"nit","text":"n","earlier":5}],"settled":[1,2,3,5]}"#,
            )
        });
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(1),
            &ToAnswer {
                all: vec![1, 2, 3, 5, 6],
                untouched: vec![2],
            },
            1,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.audited, Some(true));
        let review: Value = serde_json::from_str(&answer.reply).unwrap();
        // 2 is in code that did not change, 3 is kept by the auditor, and 5 the report itself keeps.
        assert_eq!(bitbucket::settled(&review), [6, 1]);
    }

    #[test]
    fn the_files_of_a_reviewer_that_did_not_finish_may_be_unread() {
        let entry = |path: &str| {
            json!({"destination": {"toString": path}, "hunks": [{"segments": [
                {"type": "ADDED", "lines": [{"destination": 1, "line": "x"}]}]}]})
        };
        let diff = json!({"diffs": [entry("a.rs"), entry("b.rs"), entry("Cargo.lock")]});
        let part = |files: &[&str]| Part {
            files: files.iter().map(|path| (*path).to_owned()).collect(),
            look_for: None,
            member: None,
        };
        // Each has files of its own: those of the one that stopped.
        let split = [part(&["a.rs"]), part(&["b.rs"])];
        assert!(stopped_files(&split, &[], &diff).is_empty());
        assert_eq!(stopped_files(&split, &[1], &diff), ["b.rs"]);
        // Both read everything: one that finished is enough, and none leaves every file a reviewer
        // reads.
        let whole = [part(&[]), part(&[])];
        assert!(stopped_files(&whole, &[0], &diff).is_empty());
        assert_eq!(stopped_files(&whole, &[0, 1], &diff), ["a.rs", "b.rs"]);
    }

    #[tokio::test]
    async fn a_part_nobody_read_is_no_review_when_the_auditor_fails_too() {
        let reply = |prompt: &str| {
            if prompt == AUDIT_PROMPT {
                return Err("The auditor stopped.".to_owned());
            }
            if prompt.contains("part-1") {
                return Err("The provider refused.".to_owned());
            }
            result("r2", RISKY)
        };
        // Each reviewer had files of its own: the first part was read by nobody, so what the
        // second found is not a review of the pull request.
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(move |prompt, _| reply(prompt));
        let error = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap_err();
        assert_eq!(
            error,
            "A reviewer gave no report of its part, and the auditor who would have read it did not finish: The auditor stopped."
        );
        // Each read the whole pull request: the one that answered did review all of it, and the
        // review says one reviewer read it.
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(move |prompt, _| reply(prompt));
        let whole = team_parts(vec![
            member("security-reviewer", "Read.", None),
            member("sql-reviewer", "Read.", None),
        ]);
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &whole,
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.reviewers, 1);
        assert_eq!(answer.audited, Some(false));
    }

    #[tokio::test]
    async fn without_a_single_report_there_is_no_review_in_the_checkout() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|_, _| Err("The gateway is down.".into()));
        let error = review_as_team(
            &turn,
            checkout.path(),
            &parts(3),
            &ToAnswer::default(),
            3,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap_err();
        assert_eq!(error, "The gateway is down.");
        // No auditor was asked.
        assert_eq!(fake.calls.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn when_the_auditor_fails_the_reports_are_merged_unchecked() {
        let checkout = tempfile::tempdir().unwrap();
        notes_in(checkout.path());
        let fake = Fake::new();
        let turn = fake.turn(|prompt, _| {
            if prompt == AUDIT_PROMPT {
                return Err("The auditor stopped.".into());
            }
            if prompt.contains("part-1") {
                return result("r1", r#"{"summary":"Bir.","score":70,"comments":[{"path":"a.rs","line":1,"severity":"nit","text":"n"},{"path":"a.rs","line":2,"severity":"bug","text":"b"}]}"#);
            }
            result("r2", r#"{"summary":"İki.","score":85,"comments":[{"path":"a.rs","line":2,"severity":"bug","text":"b"},{"severity":"risk","text":"r"}]}"#)
        });
        let answer = review_as_team(
            &turn,
            checkout.path(),
            &parts(2),
            &ToAnswer::default(),
            2,
            None,
            None,
            &|_| {},
            &|_, _| {},
            &Mutex::new(Vec::new()),
        )
        .await
        .unwrap();
        assert_eq!(answer.audited, Some(false));
        assert_eq!(answer.reviewers, 2);
        let review: Value = serde_json::from_str(&answer.reply).unwrap();
        assert_eq!(review["summary"], "Bir.\n\nİki.");
        // No reviewer's number is carried: the saved review works its own out from the comments.
        assert!(review.get("score").is_none());
        // The same bug once, bugs and risks first.
        let severities: Vec<&str> = review["comments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["severity"].as_str().unwrap())
            .collect();
        assert_eq!(severities, ["bug", "risk", "nit"]);
    }

    #[test]
    fn a_merge_keeps_every_bug_and_risk_and_small_things_up_to_the_limit() {
        let review = |severity: &str, count: usize| {
            let comments: Vec<Value> = (0..count)
                .map(|n| json!({"severity": severity, "text": format!("{severity}{n}")}))
                .collect();
            Ok(json!({"summary": "", "comments": comments}).to_string())
        };
        let kept: Value =
            serde_json::from_str(&merged(&[review("nit", 30), review("risk", 25)], false)).unwrap();
        let comments = kept["comments"].as_array().unwrap();
        assert_eq!(comments.len(), 25);
        assert!(comments.iter().all(|c| c["severity"] == "risk"));
        assert!(kept.get("score").is_none());
        let few: Value =
            serde_json::from_str(&merged(&[review("nit", 30), review("bug", 2)], false)).unwrap();
        assert_eq!(few["comments"].as_array().unwrap().len(), MERGED_COMMENTS);
    }

    /// Both keep the same finding of the last review, a line apart and in their own words.
    #[test]
    fn a_merge_keeps_one_comment_of_two_reports_that_name_the_same_earlier_finding() {
        let report = |line: u64, severity: &str| {
            Ok::<_, String>(
                json!({"summary": "S", "comments": [
                    {"path": "a.rs", "line": line, "severity": severity, "text": format!("t{line}"), "earlier": 3}]})
                .to_string(),
            )
        };
        let kept: Value =
            serde_json::from_str(&merged(&[report(14, "risk"), report(15, "bug")], true)).unwrap();
        assert_eq!(kept["comments"].as_array().unwrap().len(), 1, "{kept}");
        assert_eq!(kept["comments"][0]["severity"], "bug");
    }

    /// Two reports on one line: the heavier is kept, and which finding of the last review it is
    /// goes with it when only the other one said so.
    #[test]
    fn a_merge_keeps_which_earlier_finding_a_line_is_about() {
        let report = |severity: &str, earlier: Option<u64>| {
            let mut comment =
                json!({"path": "a.rs", "line": 4, "severity": severity, "text": severity});
            if let Some(number) = earlier {
                comment["earlier"] = json!(number);
            }
            Ok::<_, String>(json!({"summary": "S", "comments": [comment]}).to_string())
        };
        let kept = |answers: &[Result<String, String>]| -> Vec<Value> {
            let merged: Value = serde_json::from_str(&merged(answers, true)).unwrap();
            let comments = merged["comments"].as_array().unwrap().iter();
            comments
                .map(|comment| json!([comment["severity"], comment["earlier"]]))
                .collect()
        };
        assert_eq!(
            kept(&[report("bug", None), report("risk", Some(3))]),
            [json!(["bug", 3])]
        );
        assert_eq!(
            kept(&[report("bug", Some(3)), report("risk", None)]),
            [json!(["bug", 3])]
        );
        // Two findings of the last review on one line are two still.
        assert_eq!(
            kept(&[report("bug", Some(3)), report("risk", Some(5))]),
            [json!(["bug", 3]), json!(["risk", 5])]
        );
    }

    #[test]
    fn a_merge_keeps_the_comment_that_names_the_cause_of_a_finding_said_twice() {
        let report = |comments: Value| {
            Ok::<_, String>(json!({"summary": "S", "comments": comments}).to_string())
        };
        let answers = [
            report(json!([{"path":"a.rs","line":4,"severity":"risk","text":"may be null"}])),
            report(json!([
                {"path":"a.rs","line":4,"severity":"risk","text":"can now be null","cause":"b.rs"},
                {"path":"c.rs","line":1,"severity":"bug","text":"panics"}
            ])),
        ];
        let review: Value = serde_json::from_str(&merged(&answers, true)).unwrap();
        // A heavier comment still comes first, and the cause goes with the comment that is kept.
        assert_eq!(
            review["comments"],
            json!([
                {"path":"c.rs","line":1,"severity":"bug","text":"panics"},
                {"path":"a.rs","line":4,"severity":"risk","text":"can now be null","cause":"b.rs"}
            ])
        );
    }

    #[test]
    fn a_merge_counts_a_finding_two_reviewers_made_once() {
        let report = |summary: &str, comments: Value| {
            Ok::<_, String>(json!({"summary": summary, "comments": comments}).to_string())
        };
        // Two reviewers of the whole pull request found the same line, each in its own words and
        // one of them as a risk: it is one finding, the heavier. One reviewer's two comments on a
        // line are two findings, and a comment on no line is never taken for another.
        let answers = [
            report(
                "Bir.",
                json!([
                    {"path":"a.rs","line":4,"severity":"risk","text":"may panic"},
                    {"path":"a.rs","line":9,"severity":"nit","text":"rename"},
                    {"path":"a.rs","line":9,"severity":"nit","text":"no comment"},
                    {"path":"a.rs","severity":"nit","text":"no test"}
                ]),
            ),
            report(
                "İki.",
                json!([
                    {"path":"a.rs","line":4,"severity":"bug","text":"panics on an empty list"},
                    {"path":"a.rs","line":9,"severity":"nit","text":"name it better"},
                    {"path":"a.rs","severity":"nit","text":"no docs"},
                    {"path":"b.rs","line":4,"severity":"risk","text":"may panic"}
                ]),
            ),
        ];
        let review: Value = serde_json::from_str(&merged(&answers, true)).unwrap();
        let texts: Vec<&str> = review["comments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            texts,
            [
                "panics on an empty list",
                "may panic",
                "rename",
                "no comment",
                "no test",
                "no docs"
            ]
        );
        assert_eq!(review["comments"][1]["path"], "b.rs");
        // Each summary is of the whole pull request: one is enough.
        assert_eq!(review["summary"], "Bir.");
        let parts: Value = serde_json::from_str(&merged(&answers, false)).unwrap();
        assert_eq!(parts["summary"], "Bir.\n\nİki.");
    }

    #[test]
    fn a_merge_sorts_bug_risk_nit_then_unused_and_cuts_unused_first() {
        let review = |severity: &str, count: usize| {
            let comments: Vec<Value> = (0..count)
                .map(|n| json!({"severity": severity, "text": format!("{severity}{n}")}))
                .collect();
            Ok(json!({"summary": "", "comments": comments}).to_string())
        };
        let ordered: Value = serde_json::from_str(&merged(
            &[
                review("unused", 1),
                review("nit", 1),
                review("risk", 1),
                review("bug", 1),
            ],
            false,
        ))
        .unwrap();
        let severities: Vec<&str> = ordered["comments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["severity"].as_str().unwrap())
            .collect();
        assert_eq!(severities, ["bug", "risk", "nit", "unused"]);

        let cut: Value =
            serde_json::from_str(&merged(&[review("unused", 15), review("nit", 30)], false))
                .unwrap();
        let comments = cut["comments"].as_array().unwrap();
        assert_eq!(comments.len(), MERGED_COMMENTS);
        assert!(comments.iter().all(|c| c["severity"] == "nit"));
    }
}
