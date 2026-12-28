//! A review of a change in a local Git repository, by the same steps as the app's review of a
//! Bitbucket pull request ([`super::atlassian_reviews`]): the same notes, reviewers, auditor,
//! drafts, score and memory of the review before it. It is there to measure those steps on changes
//! whose defects are known (`bench/review`); the app itself never asks for it.
//!
//! What a server would add is not there: comments and commits, a Jira issue, a merge check. A
//! review the agent could not make is an error here, never a review of the diff alone, so a
//! measurement says what it measured.

use super::atlassian_review_reading as reading;
use super::atlassian_review_team as team;
use super::atlassian_reviews::{
    audit_of, drafts_of, models_asked, models_for, note_reading, read_diff_alone, reviewer, Read,
};
use super::git;
use crate::atlassian::bitbucket::{self, Repo};
use crate::atlassian::reviews::{self, By, Reviews, Stage};
use crate::cli::env::Env;
use crate::services::Services;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The change to review and where its reviews are kept.
pub struct LocalReview<'a> {
    /// A checkout of the change: its `HEAD` is the commit under review. The review writes its
    /// notes into it, as it does into the checkout it makes of a pull request.
    pub checkout: &'a Path,
    /// The commit or branch the change goes to; the diff is from where the two parted.
    pub base: &'a str,
    /// What the pull request says: `title` and `description`.
    pub title: &'a str,
    pub description: &'a str,
    /// Where the review is saved, and where the one before it is looked up: a second review of the
    /// same file after a fix is told the findings of the first, as the app's is.
    pub reviews: &'a Reviews,
    /// The model reads the diff alone, instead of the agent reading the checkout.
    pub diff_only: bool,
}

/// The name a local review is kept under: there is one change to a file of reviews.
const LOCAL: (&str, &str, u64) = ("LOCAL", "change", 1);

/// One commit's full hash.
async fn commit_of(checkout: &str, name: &str) -> Result<String, String> {
    if name.is_empty() || name.starts_with('-') {
        return Err(format!("{name:?} is not a commit."));
    }
    let wanted = format!("{name}^{{commit}}");
    let hash = git::read_text(checkout, &["rev-parse", "--verify", &wanted]).await?;
    Ok(hash.trim().to_owned())
}

/// The numbers of every turn's `usage`, added up by name.
fn usage_of(results: &[Value]) -> Value {
    let mut total: Map<String, Value> = Map::new();
    for (name, value) in results
        .iter()
        .filter_map(|result| result["usage"].as_object())
        .flatten()
    {
        if let Some(value) = value.as_u64() {
            let sum = total.get(name).and_then(Value::as_u64).unwrap_or(0) + value;
            total.insert(name.clone(), json!(sum));
        }
    }
    Value::Object(total)
}

/// Review the change. The answer is `{ review, turns, usage }`: the record as the app would save it,
/// how many turns of the agent it took, and what they used (nothing is counted for a review of the
/// diff alone). `stage` is told what the review waits for.
pub async fn review_local(
    services: &Services,
    change: LocalReview<'_>,
    stage: &(dyn Fn(Stage) + Sync),
) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let checkout = change.checkout.to_string_lossy().into_owned();
    let head = commit_of(&checkout, "HEAD").await?;
    let base = commit_of(&checkout, change.base).await?;
    // As much of the code around a change as Bitbucket's diff has.
    let range = format!("{base}...{head}");
    let diff = git::read_text(
        &checkout,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "-U10",
            &range,
        ],
    )
    .await?;
    let diff = bitbucket::diff_from_unified(&diff);
    let pull_request = json!({
        "id": LOCAL.2,
        "title": change.title,
        "description": change.description,
        "fromRef": {"displayId": "change", "latestCommit": head},
        "toRef": {"displayId": "main"},
    });
    let repo = Repo::new(LOCAL.0, LOCAL.1)?;
    let key = reviews::key(&repo, LOCAL.2);
    let mut context = reading::Context {
        dismissed: change.reviews.dismissed(&key),
        earlier: change.reviews.earlier(&key, Some(&head)),
        ..reading::Context::default()
    };
    if let Some(earlier) = context.earlier.as_ref().filter(|each| !each.same_commit) {
        let range = format!("{}..{head}", earlier.commit);
        // With no renames looked for, one is its old path and its new one, as Bitbucket names both.
        let changed =
            git::read_text(&checkout, &["diff", "--no-renames", "--name-only", &range]).await?;
        let renamed = git::read_text(
            &checkout,
            &["diff", "--name-status", "--diff-filter=R", "-M", &range],
        )
        .await?;
        context.follow_up = earlier.followed_up_by(None);
        context.since = Some(changed.lines().map(str::to_owned).collect());
        context.renamed = renamed
            .lines()
            .filter_map(|line| {
                let (from, to) = line.split_once('\t')?.1.split_once('\t')?;
                Some((from.to_owned(), to.to_owned()))
            })
            .collect();
    }
    context.bring_forward(&diff);
    let notes = reading::notes(&pull_request, &context, &diff);
    if notes.files.trim().is_empty() {
        return Err("The change has no diff to review.".to_owned());
    }
    let agent = reviewer(services);
    let instructions = agent.as_ref().map(|agent| agent.instructions.as_str());
    let profile = services.native.config.load();
    let (named, own) = models_for(services, &profile, agent.as_ref());
    let results = Arc::new(Mutex::new(Vec::new()));
    let (reply, read, audit, models) = if change.diff_only {
        let profile = profile.as_ref().map_err(String::clone)?;
        stage(Stage::Model);
        let reply = read_diff_alone(
            profile,
            named,
            instructions,
            &notes,
            &|_| {},
            |_, _, _, _| {},
            || {},
        )
        .await?;
        let read = Read::diff_alone(&notes, &diff);
        (reply, read, None, models_asked(&[], own, false))
    } else {
        let program = crate::harness::launch::agent_tools_program(&Env::from_process());
        if !program.is_file() {
            return Err(format!("{} is not there.", program.display()));
        }
        let parts = team::plan(&diff);
        let answer = reading::review_in_checkout(
            services,
            &program,
            change.checkout,
            &notes,
            &parts,
            parts.len(),
            instructions,
            named,
            stage,
            &|_, _| {},
            Some(results.clone()),
        )
        .await?;
        let models = models_asked(&parts, own, answer.audited.is_some());
        let audit = audit_of(&answer);
        let read = Read::branch(&parts, &answer, &notes, &diff);
        (answer.reply, read, Some(audit), models)
    };
    stage(Stage::Drafts);
    let (drafts, held_back) = drafts_of(&reply, &diff, &context, &read)?;
    let mut record = reviews::record(
        &repo,
        LOCAL.2,
        &pull_request,
        drafts,
        By {
            source: read.source(),
            agent: agent.as_ref().map(|agent| agent.name.as_str()),
            fallback: None,
            audit,
            team: None,
        },
        None,
        &crate::time::iso_now(),
    );
    note_reading(&mut record, held_back, &models, &read);
    record["durationMs"] = json!(started.elapsed().as_millis() as u64);
    let review = change.reviews.finish(&key, record)?;
    let results = results
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(json!({"review": review, "turns": results.len(), "usage": usage_of(&results)}))
}
