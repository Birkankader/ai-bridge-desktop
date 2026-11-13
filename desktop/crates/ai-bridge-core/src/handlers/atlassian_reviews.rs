//! Reviews of Bitbucket pull requests: the one the user asks for, and the ones the app makes by
//! itself for the pull requests the board lists.
//!
//! A review reads; it changes nothing outside the app. Its comments are drafts in
//! `~/.ai-bridge/atlassian-reviews.json` (`atlassian::reviews`) until the user posts one, and its
//! number and verdict are the app's own opinion, shown beside Bitbucket's answer on whether the
//! pull request can be merged.
//!
//! * **By itself** (`QUEUE_BITBUCKET_REVIEWS`, sent by the board for the pull requests it lists,
//!   while the user has not turned automatic review off): the model reads the diff alone. It
//!   touches no folder: no fetch, no checkout. Two run at a time, each pull request once per
//!   commit.
//! * **Asked for** (`REVIEW_BITBUCKET_PULL_REQUEST`): the same, or with `workingDir` naming a
//!   clone of the repository, the built-in agent reads the branch in a checkout of its own.
//!
//! Both follow the instructions of the user's `code-reviewer` agent when that agent is on (the
//! app's own unless a file of that name replaces it), so editing that agent changes how pull
//! requests are judged. Every change of a review's state is pushed to every window as
//! `BITBUCKET_REVIEW_CHANGED`.

use super::atlassian::answer;
use super::atlassian_work::{
    agent_review, folder, named_pull_request, remote_name, repository_of, review_brief,
    review_system, MODEL_TIMEOUT, REVIEW_DIFF_LIMIT, REVIEW_MAX_TOKENS,
};
use super::git;
use crate::atlassian::bitbucket::{self, Repo};
use crate::atlassian::reviews::{self, By};
use crate::atlassian::Product;
use crate::native::agents::AgentFile;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::services::Services;
use serde_json::{json, Value};
use std::sync::Arc;

/// The agent file whose instructions a review follows.
pub(super) const REVIEWER_AGENT: &str = "code-reviewer";
/// Pull requests one request may put in the line. The board lists at most a page per role.
const MAX_QUEUED: usize = 20;
/// Entries of one request that are looked at, queued or not.
const MAX_NAMED: usize = 200;

/// The reviewing agent, when the user has it on.
fn reviewer(services: &Services) -> Option<AgentFile> {
    services.native.agents.enabled(REVIEWER_AGENT, None).ok()
}

/// Tell every window where one pull request's review stands.
fn changed(services: &Services, key: &str) {
    if let Value::Object(view) = services.atlassian_reviews.view(key) {
        services.broadcast(MessageType::BITBUCKET_REVIEW_CHANGED, view);
    }
}

/// Read one pull request and review it. The answer is the record to save; an error comes with
/// the commit that was being reviewed, when the pull request was read that far.
async fn review(
    services: &Services,
    repo: &Repo,
    id: u64,
    clone: Option<(&str, &str)>,
    reviewer: Option<&AgentFile>,
) -> Result<Value, (Option<String>, String)> {
    let server = services
        .atlassian
        .server(Product::Bitbucket)
        .map_err(|error| (None, error))?;
    let pull_request = bitbucket::pull_request(&server, repo, id)
        .await
        .map_err(|error| (None, error))?;
    let commit = pull_request["fromRef"]["latestCommit"]
        .as_str()
        .map(str::to_owned);
    let instructions = reviewer.map(|agent| agent.instructions.as_str());
    let outcome = async {
        let diff = bitbucket::diff(&server, repo, id).await?;
        let shown = git::bounded_text(&bitbucket::diff_text(&diff), REVIEW_DIFF_LIMIT);
        if shown.trim().is_empty() {
            return Err("The pull request has no diff to review.".to_owned());
        }
        let (reply, source) = match clone {
            Some((working_dir, remote)) => (
                agent_review(
                    services,
                    working_dir,
                    remote,
                    &pull_request,
                    &shown,
                    instructions,
                )
                .await?,
                "agent",
            ),
            None => {
                let profile = services.native.config.load()?;
                let system = review_system(false, instructions);
                let context = format!("{}\nDiff:\n{shown}", review_brief(&pull_request));
                // A model the agent file names is used as named, unless the gateway's own list
                // is known not to have it; then the review is the chat model's, as a child's is.
                let named = reviewer
                    .and_then(|agent| agent.model.as_deref())
                    .filter(|model| {
                        services.native.config.lists_model(&profile, model) != Some(false)
                    });
                let reply = match named {
                    Some(model) => {
                        git::ask_model_as(
                            &profile.for_agent_model(model),
                            &system,
                            context,
                            REVIEW_MAX_TOKENS,
                            MODEL_TIMEOUT,
                        )
                        .await?
                    }
                    None => {
                        git::ask_model(&profile, &system, context, REVIEW_MAX_TOKENS, MODEL_TIMEOUT)
                            .await?
                    }
                };
                (reply, "model")
            }
        };
        let drafts = bitbucket::review_drafts(&reply, &diff)?;
        // Bitbucket's own word on merging rides with the review; a server that does not say
        // leaves it out, and the review stands without it.
        let merge = bitbucket::merge_check(&server, repo, id).await.ok();
        Ok(reviews::record(
            repo,
            id,
            &pull_request,
            drafts,
            By {
                source,
                agent: reviewer.map(|agent| agent.name.as_str()),
            },
            merge,
            &crate::time::iso_now(),
        ))
    }
    .await;
    outcome.map_err(|error| (commit, error))
}

/// A review that is running: if it ends without saying how (its task was dropped), the pull
/// request is not left "reviewing" for good.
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
    clone: Option<(&str, &str)>,
    reviewer: Option<&AgentFile>,
) -> Result<Value, String> {
    changed(services, key);
    let mut running = Running {
        services,
        key,
        over: false,
    };
    let outcome = review(services, repo, id, clone, reviewer).await;
    running.over = true;
    let result = match outcome {
        Ok(record) => services
            .atlassian_reviews
            .finish(key, record.clone())
            .map(|()| record),
        Err((commit, error)) => {
            services
                .atlassian_reviews
                .fail(key, commit.as_deref(), &error);
            Err(error)
        }
    };
    changed(services, key);
    result
}

/// `GET_BITBUCKET_REVIEWS`: every review the app has, saved or under way, and whether it reviews
/// by itself.
pub(super) async fn get_reviews(ctx: Ctx, request: Envelope) -> HandlerResult {
    let reviews = ctx.services.atlassian_reviews.views();
    let auto_review = ctx.services.atlassian.auto_review();
    answer(
        &ctx,
        &request,
        Ok(json!({"reviews": reviews, "autoReview": auto_review})),
    );
    Ok(())
}

/// `SET_BITBUCKET_AUTO_REVIEW { enabled }`: the user's choice about reviews the app starts.
pub(super) async fn set_auto_review(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = match request.payload_value("enabled").and_then(Value::as_bool) {
        Some(enabled) => ctx.services.atlassian.set_auto_review(enabled),
        None => Err("enabled must be true or false".to_owned()),
    };
    answer(&ctx, &request, result);
    Ok(())
}

/// One automatic review, from its place in the line to its saved result.
async fn automatic(services: Arc<Services>, repo: Repo, id: u64, key: String) {
    let slot = services.atlassian_reviews.slots().acquire_owned().await;
    // Turned off while this one waited: it does not start.
    if slot.is_err() || !services.atlassian.auto_review() {
        services.atlassian_reviews.unqueue(&key);
        changed(&services, &key);
        return;
    }
    let reviewer = reviewer(&services);
    let name = reviewer.as_ref().map(|agent| agent.name.as_str());
    if !services
        .atlassian_reviews
        .claim(&key, "model", name, &crate::time::iso_now())
    {
        return;
    }
    if let Err(error) = run(&services, &repo, id, &key, None, reviewer.as_ref()).await {
        tracing::info!(%error, pull_request = %key, "an automatic review did not finish");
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
            let key = reviews::key(&repo, id);
            let reviews = &services.atlassian_reviews;
            if !reviews.wants(&key, entry["commit"].as_str()) || !reviews.queue(&key) {
                continue;
            }
            changed(services, &key);
            queued.push(json!(key));
            tokio::spawn(automatic(Arc::clone(services), repo, id, key));
        }
        Ok(json!({"status":"ok","autoReview":true,"queued":queued}))
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// `REVIEW_BITBUCKET_PULL_REQUEST`: the user asked for a review now. Drafts of review comments,
/// never posted by this request; the answer is the saved review.
///
/// With `workingDir` naming a clone of the pull request's repository, the built-in agent reads
/// the branch in a checkout of its own (`source: "agent"`). Without one, the model reads the diff
/// alone (`source: "model"`).
pub(super) async fn review_pull_request(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let services = &ctx.services;
        let (repo, id) = named_pull_request(&request)?;
        services.atlassian.server(Product::Bitbucket)?;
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
        let reviewer = reviewer(services);
        let key = reviews::key(&repo, id);
        services.atlassian_reviews.start(
            &key,
            if clone.is_some() { "agent" } else { "model" },
            reviewer.as_ref().map(|agent| agent.name.as_str()),
            &crate::time::iso_now(),
        )?;
        let clone = clone.as_ref().map(|(dir, remote)| (*dir, remote.as_str()));
        let mut record = run(services, &repo, id, &key, clone, reviewer.as_ref()).await?;
        record["status"] = json!("ok");
        Ok(record)
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// `DELETE_BITBUCKET_REVIEW_DRAFTS { projectKey, slug, id, draftIds }`: the user discarded drafts
/// of the saved review. The review's number and summary stay.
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
        ctx.services.atlassian_reviews.discard(&key, &drafts)?;
        changed(&ctx.services, &key);
        Ok(json!({"status":"ok","review":ctx.services.atlassian_reviews.view(&key)}))
    })();
    answer(&ctx, &request, result);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, TestRig};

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
        assert_eq!(listed["reviews"][&key]["review"]["score"], 88);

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
    }

    #[test]
    fn the_reviewer_follows_the_agents_instructions_and_answers_in_the_fixed_shape() {
        let plain = review_system(false, None);
        assert!(plain.starts_with("You review a pull request from its diff alone."));
        assert!(plain.contains("\"score\": number"));
        let with_agent = review_system(false, Some("# Code reviewer\nBe strict.\n"));
        assert!(with_agent.starts_with("# Code reviewer\nBe strict."));
        assert!(with_agent.contains("a fixed shape instead of the one described above"));
        assert!(with_agent.ends_with(&plain));
        assert_eq!(review_system(true, Some("  ")), review_system(true, None));
    }
}
