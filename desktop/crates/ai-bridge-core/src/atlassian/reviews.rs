//! The reviews the app made of Bitbucket pull requests: `~/.ai-bridge/atlassian-reviews.json`,
//! global only, and which of them are waiting or running now (memory only).
//!
//! ```json
//! { "schemaVersion": 1,
//!   "reviews": { "PRJ/app/7": {
//!     "projectKey": "PRJ", "slug": "app", "id": 7, "commit": "abc123…",
//!     "source": "model", "agent": "code-reviewer",
//!     "score": 86, "verdict": "ready", "counts": { "bug": 0, "risk": 1, "nit": 2 },
//!     "summary": "…", "drafts": [ { "id": 1, "text": "…", "severity": "risk", "anchor": { … } } ],
//!     "merge": { "canMerge": true, "conflicted": false, "vetoes": [] },
//!     "reviewedAt": "2026-11-13T09:00:00Z" } } }
//! ```
//!
//! A review is the app's own reading of a pull request at one commit. Nothing in it is on
//! Bitbucket: its comments are drafts until the user posts one, and a posted draft is marked, not
//! removed. `merge` is Bitbucket's own answer to "can this be merged", as it came.
//!
//! A missing file means nothing was reviewed. A file that cannot be read means the same, and it is
//! never rewritten until a review is saved, which first keeps the old bytes as
//! `atlassian-reviews.json.bad`. The newest [`MAX_REVIEWS`] are kept.

use super::bitbucket::Repo;
use crate::paths::Paths;
use crate::settings::atomic_json::atomic_write_bytes;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

pub const FILE_NAME: &str = "atlassian-reviews.json";
/// Reviews kept on disk; the oldest go first.
pub const MAX_REVIEWS: usize = 300;
/// Automatic reviews that run at once. Each is one model request with a large diff.
const AT_ONCE: usize = 2;
/// A review with a `bug` comment is never scored above this, whatever number the reviewer wrote.
const BUG_CEILING: u64 = 60;
/// From this score up, with no `bug` comment, the reviewer's verdict is `ready`.
const READY_FROM: u64 = 80;
/// Below this score the verdict is `blocked`.
const BLOCKED_BELOW: u64 = 50;

/// What is happening to one pull request's review right now.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Live {
    /// Waiting for one of the automatic reviews' places.
    Queued,
    /// `source` is `agent` (a checkout of the branch) or `model` (the diff alone).
    Reviewing {
        source: &'static str,
        agent: Option<String>,
        since: String,
    },
    /// The last try failed at this commit; an automatic review does not try that commit again.
    Failed {
        commit: Option<String>,
        error: String,
    },
}

pub struct Reviews {
    path: PathBuf,
    gate: Mutex<()>,
    live: Mutex<HashMap<String, Live>>,
    slots: Arc<Semaphore>,
}

/// The file as read, and whether it was there but unreadable.
struct Read {
    reviews: Map<String, Value>,
    unreadable: bool,
}

/// The name a review is kept under: `PRJ/app/7`.
pub fn key(repo: &Repo, id: u64) -> String {
    format!("{}/{}/{id}", repo.project_key, repo.slug)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Reviews {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join(FILE_NAME))
    }

    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            gate: Mutex::new(()),
            live: Mutex::new(HashMap::new()),
            slots: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// The places automatic reviews wait for.
    pub fn slots(&self) -> Arc<Semaphore> {
        Arc::clone(&self.slots)
    }

    fn read(&self) -> Read {
        let nothing = |unreadable| Read {
            reviews: Map::new(),
            unreadable,
        };
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return nothing(false),
            Err(_) => return nothing(true),
        };
        let Ok(Value::Object(mut body)) = serde_json::from_slice::<Value>(&bytes) else {
            return nothing(true);
        };
        match body.remove("reviews") {
            Some(Value::Object(reviews)) => Read {
                reviews,
                unreadable: false,
            },
            None => nothing(false),
            Some(_) => nothing(true),
        }
    }

    fn write(&self, mut read: Read) -> Result<(), String> {
        if read.unreadable {
            // The old bytes are the user's: kept beside the file before it is replaced.
            let mut bad = self.path.clone().into_os_string();
            bad.push(".bad");
            let _ = std::fs::copy(&self.path, PathBuf::from(bad));
        }
        while read.reviews.len() > MAX_REVIEWS {
            let oldest = read
                .reviews
                .iter()
                .min_by_key(|(_, review)| review["reviewedAt"].as_str().unwrap_or("").to_owned())
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => read.reviews.remove(&key),
                None => break,
            };
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let body = json!({"schemaVersion": 1, "reviews": read.reviews});
        let bytes = serde_json::to_vec_pretty(&body).map_err(|error| error.to_string())?;
        atomic_write_bytes(&self.path, &bytes, true).map_err(|error| error.to_string())
    }

    /// The saved review of one pull request, as it was saved.
    pub fn stored(&self, key: &str) -> Option<Value> {
        self.read().reviews.remove(key)
    }

    fn view_of(key: &str, stored: Option<Value>, live: Option<&Live>) -> Value {
        let mut view = json!({"key": key, "review": stored});
        match live {
            Some(Live::Queued) => view["state"] = json!("queued"),
            Some(Live::Reviewing {
                source,
                agent,
                since,
            }) => {
                view["state"] = json!("reviewing");
                view["source"] = json!(source);
                view["agent"] = json!(agent);
                view["since"] = json!(since);
            }
            Some(Live::Failed { error, .. }) => {
                view["state"] = json!("failed");
                view["error"] = json!(error);
            }
            None => {
                let state = if view["review"].is_null() {
                    "none"
                } else {
                    "done"
                };
                view["state"] = json!(state);
            }
        }
        view
    }

    /// One pull request's review as a window shows it: `{ key, state, review }`, where `state` is
    /// `none`, `queued`, `reviewing`, `done` or `failed` and `review` is the saved one (the last
    /// finished review stays while a new one runs), or null.
    pub fn view(&self, key: &str) -> Value {
        let stored = self.stored(key);
        Self::view_of(key, stored, lock(&self.live).get(key))
    }

    /// Every review the app knows of, saved or under way, by key.
    pub fn views(&self) -> Map<String, Value> {
        let mut reviews = self.read().reviews;
        let live = lock(&self.live).clone();
        let mut keys: Vec<String> = reviews.keys().cloned().collect();
        keys.extend(
            live.keys()
                .filter(|key| !reviews.contains_key(*key))
                .cloned(),
        );
        keys.into_iter()
            .map(|key| {
                let view = Self::view_of(&key, reviews.remove(&key), live.get(&key));
                (key, view)
            })
            .collect()
    }

    /// Whether an automatic review of this pull request at this commit would be new work: not
    /// waiting or running, not saved for that commit, and not already failed for it.
    pub fn wants(&self, key: &str, commit: Option<&str>) -> bool {
        match lock(&self.live).get(key) {
            Some(Live::Queued | Live::Reviewing { .. }) => return false,
            Some(Live::Failed {
                commit: failed_at, ..
            }) if failed_at.as_deref() == commit => return false,
            _ => {}
        }
        match (self.stored(key), commit) {
            (None, _) => true,
            (Some(review), Some(commit)) => review["commit"] != commit,
            // Without a commit to compare, a saved review is taken as current.
            (Some(_), None) => false,
        }
    }

    /// An automatic review takes its place in the line. False when one waits or runs already.
    pub fn queue(&self, key: &str) -> bool {
        let mut live = lock(&self.live);
        if matches!(live.get(key), Some(Live::Queued | Live::Reviewing { .. })) {
            return false;
        }
        live.insert(key.to_owned(), Live::Queued);
        true
    }

    /// A waiting review's turn came. False when it no longer waits (the user started one
    /// themselves meanwhile), and then it must not run.
    pub fn claim(&self, key: &str, source: &'static str, agent: Option<&str>, now: &str) -> bool {
        let mut live = lock(&self.live);
        if live.get(key) != Some(&Live::Queued) {
            return false;
        }
        live.insert(key.to_owned(), reviewing(source, agent, now));
        true
    }

    /// The user asked for a review now. An error when one is running already; a waiting one is
    /// taken over.
    pub fn start(
        &self,
        key: &str,
        source: &'static str,
        agent: Option<&str>,
        now: &str,
    ) -> Result<(), String> {
        let mut live = lock(&self.live);
        if matches!(live.get(key), Some(Live::Reviewing { .. })) {
            return Err("A review of this pull request is already running.".into());
        }
        live.insert(key.to_owned(), reviewing(source, agent, now));
        Ok(())
    }

    /// A review ended without a result.
    pub fn fail(&self, key: &str, commit: Option<&str>, error: &str) {
        lock(&self.live).insert(
            key.to_owned(),
            Live::Failed {
                commit: commit.map(str::to_owned),
                error: error.to_owned(),
            },
        );
    }

    /// A waiting review that will not run after all (automatic review was turned off meanwhile).
    pub fn unqueue(&self, key: &str) {
        let mut live = lock(&self.live);
        if live.get(key) == Some(&Live::Queued) {
            live.remove(key);
        }
    }

    /// A review ended with a result: it replaces the saved one.
    pub fn finish(&self, key: &str, review: Value) -> Result<(), String> {
        let saved = {
            let _gate = lock(&self.gate);
            let mut read = self.read();
            read.reviews.insert(key.to_owned(), review);
            self.write(read)
        };
        match &saved {
            Ok(()) => {
                lock(&self.live).remove(key);
            }
            Err(error) => self.fail(key, None, error),
        }
        saved
    }

    fn change_drafts(
        &self,
        key: &str,
        change: impl FnOnce(&mut Vec<Value>) -> bool,
    ) -> Result<(), String> {
        let _gate = lock(&self.gate);
        let mut read = self.read();
        let Some(Value::Array(drafts)) = read
            .reviews
            .get_mut(key)
            .and_then(|review| review.get_mut("drafts"))
        else {
            return Ok(());
        };
        if !change(drafts) {
            return Ok(());
        }
        self.write(read)
    }

    /// The user posted one draft as a comment: it is marked, so it is not offered again.
    pub fn mark_posted(&self, key: &str, draft: u64) -> Result<(), String> {
        self.change_drafts(key, |drafts| {
            let mut changed = false;
            for each in drafts.iter_mut().filter(|each| each["id"] == draft) {
                each["posted"] = json!(true);
                changed = true;
            }
            changed
        })
    }

    /// The user discarded drafts: they leave the saved review; its score and summary stay.
    pub fn discard(&self, key: &str, which: &[u64]) -> Result<(), String> {
        self.change_drafts(key, |drafts| {
            let before = drafts.len();
            drafts.retain(|each| !each["id"].as_u64().is_some_and(|id| which.contains(&id)));
            drafts.len() != before
        })
    }
}

fn reviewing(source: &'static str, agent: Option<&str>, now: &str) -> Live {
    Live::Reviewing {
        source,
        agent: agent.map(str::to_owned),
        since: now.to_owned(),
    }
}

/// How many drafts of each severity a review has. A severity the reviewer made up counts as a nit.
fn counts(drafts: &[Value]) -> (u64, u64, u64) {
    let mut found = (0, 0, 0);
    for draft in drafts {
        match draft["severity"].as_str() {
            Some("bug") => found.0 += 1,
            Some("risk") => found.1 += 1,
            _ => found.2 += 1,
        }
    }
    found
}

/// The review's number from 0 to 100, "how ready is this to merge", and the verdict that follows
/// from it.
///
/// The reviewer writes the number. One it did not write (or wrote as something else) is worked out
/// from its comments: 100, less 30 for a bug, 10 for a risk and 2 for a small thing. A review with
/// a bug is never above [`BUG_CEILING`], so the number and the comments cannot disagree on the
/// thing that matters most.
///
/// `ready`: [`READY_FROM`] or more and no bug. `blocked`: below [`BLOCKED_BELOW`]. `changes`: the
/// rest.
pub fn judge(said: &Value, drafts: &[Value]) -> (u64, &'static str) {
    let (bugs, risks, nits) = counts(drafts);
    let worked_out = 100u64
        .saturating_sub(bugs * 30)
        .saturating_sub(risks * 10)
        .saturating_sub(nits * 2)
        .max(5);
    let mut score = said
        .as_f64()
        .filter(|number| number.is_finite())
        .map(|number| number.round().clamp(0.0, 100.0) as u64)
        .unwrap_or(worked_out);
    if bugs > 0 {
        score = score.min(BUG_CEILING);
    }
    let verdict = if score < BLOCKED_BELOW {
        "blocked"
    } else if score >= READY_FROM && bugs == 0 {
        "ready"
    } else {
        "changes"
    };
    (score, verdict)
}

/// Who reviewed: `source` is `agent` (a checkout of the branch) or `model` (the diff alone), and
/// `agent` names the agent file whose instructions the reviewer followed, when there was one.
#[derive(Clone, Copy, Debug)]
pub struct By<'a> {
    pub source: &'a str,
    pub agent: Option<&'a str>,
}

/// What is saved of one finished review. `drafts` is the reviewer's reply as
/// [`super::bitbucket::review_drafts`] read it; each draft gets a number of its own here.
pub fn record(
    repo: &Repo,
    id: u64,
    pull_request: &Value,
    mut drafts: Value,
    by: By<'_>,
    merge: Option<Value>,
    now: &str,
) -> Value {
    let mut list = match drafts["drafts"].take() {
        Value::Array(list) => list,
        _ => Vec::new(),
    };
    for (index, draft) in list.iter_mut().enumerate() {
        draft["id"] = json!(index as u64 + 1);
    }
    let (score, verdict) = judge(&drafts["score"], &list);
    let (bugs, risks, nits) = counts(&list);
    json!({
        "projectKey": repo.project_key,
        "slug": repo.slug,
        "id": id,
        "commit": pull_request["fromRef"]["latestCommit"],
        "title": pull_request["title"],
        "source": by.source,
        "agent": by.agent,
        "score": score,
        "verdict": verdict,
        "counts": {"bug": bugs, "risk": risks, "nit": nits},
        "summary": drafts["summary"],
        "drafts": list,
        "merge": merge,
        "reviewedAt": now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> Repo {
        Repo::new("PRJ", "app").unwrap()
    }

    fn review(commit: &str, at: &str) -> Value {
        record(
            &repo(),
            7,
            &json!({"title":"T","fromRef":{"latestCommit":commit}}),
            json!({"summary":"Fine.","score":91,"drafts":[{"text":"rename","severity":"nit"},{"text":"check","severity":"risk"}]}),
            By {
                source: "model",
                agent: Some("code-reviewer"),
            },
            Some(json!({"canMerge":true,"conflicted":false,"vetoes":[]})),
            at,
        )
    }

    #[test]
    fn the_number_follows_the_reviewer_and_a_bug_caps_it() {
        let nit = json!({"text":"x","severity":"nit"});
        let risk = json!({"text":"x","severity":"risk"});
        let bug = json!({"text":"x","severity":"bug"});
        assert_eq!(judge(&json!(92), &[]), (92, "ready"));
        assert_eq!(judge(&json!(92.4), &[nit.clone()]), (92, "ready"));
        assert_eq!(judge(&json!(70), &[risk.clone()]), (70, "changes"));
        assert_eq!(judge(&json!(30), &[]), (30, "blocked"));
        // The reviewer said 95 and found a bug: the bug wins.
        assert_eq!(judge(&json!(95), &[bug.clone()]), (60, "changes"));
        assert_eq!(judge(&json!(250), &[]), (100, "ready"));
        assert_eq!(judge(&json!(-3), &[]), (0, "blocked"));
        // No number: worked out from the comments.
        assert_eq!(judge(&Value::Null, &[]), (100, "ready"));
        assert_eq!(
            judge(&json!("high"), &[risk.clone(), nit.clone()]),
            (88, "ready")
        );
        assert_eq!(judge(&Value::Null, &[bug.clone(), risk]), (60, "changes"));
        assert_eq!(
            judge(&Value::Null, &[bug.clone(), bug.clone()]),
            (40, "blocked")
        );
        assert_eq!(
            judge(&Value::Null, &[bug.clone(), bug.clone(), bug.clone(), bug]),
            (5, "blocked")
        );
    }

    #[test]
    fn a_finished_review_is_saved_with_numbered_drafts_and_shown_as_done() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        assert_eq!(key, "PRJ/app/7");
        assert_eq!(reviews.view(&key)["state"], "none");
        assert!(reviews.wants(&key, Some("abc")));

        assert!(reviews.queue(&key));
        assert!(!reviews.queue(&key), "one place in the line");
        assert!(!reviews.wants(&key, Some("abc")));
        assert_eq!(reviews.view(&key)["state"], "queued");
        assert!(reviews.claim(&key, "model", Some("code-reviewer"), "t1"));
        assert!(!reviews.claim(&key, "model", None, "t1"), "claimed once");
        let running = reviews.view(&key);
        assert_eq!(running["state"], "reviewing");
        assert_eq!(running["agent"], "code-reviewer");
        assert!(reviews.start(&key, "agent", None, "t1").is_err());

        reviews
            .finish(&key, review("abc", "2026-11-13T09:00:00Z"))
            .unwrap();
        let done = reviews.view(&key);
        assert_eq!(done["state"], "done");
        assert_eq!(done["review"]["score"], 91);
        assert_eq!(done["review"]["verdict"], "ready");
        assert_eq!(done["review"]["counts"], json!({"bug":0,"risk":1,"nit":1}));
        assert_eq!(done["review"]["drafts"][0]["id"], 1);
        assert_eq!(done["review"]["drafts"][1]["id"], 2);
        assert_eq!(done["review"]["merge"]["canMerge"], true);
        // The same commit is not reviewed again by itself; a new commit is.
        assert!(!reviews.wants(&key, Some("abc")));
        assert!(reviews.wants(&key, Some("def")));
        assert!(!reviews.wants(&key, None));
        assert_eq!(reviews.views().len(), 1);
    }

    #[test]
    fn a_posted_draft_is_marked_and_a_discarded_one_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t")).unwrap();
        reviews.mark_posted(&key, 2).unwrap();
        reviews.discard(&key, &[1]).unwrap();
        let drafts = reviews.stored(&key).unwrap()["drafts"].clone();
        assert_eq!(drafts.as_array().unwrap().len(), 1);
        assert_eq!(drafts[0]["id"], 2);
        assert_eq!(drafts[0]["posted"], true);
        // The score is the review's, not the drafts': it stays.
        assert_eq!(reviews.stored(&key).unwrap()["score"], 91);
        // A review that is not there is nothing to change.
        reviews.mark_posted("PRJ/app/9", 1).unwrap();
    }

    #[test]
    fn a_failure_is_remembered_for_its_commit_and_a_takeover_stops_the_waiting_one() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.fail(&key, Some("abc"), "The provider did not answer in time.");
        let failed = reviews.view(&key);
        assert_eq!(failed["state"], "failed");
        assert_eq!(failed["error"], "The provider did not answer in time.");
        assert!(!reviews.wants(&key, Some("abc")));
        assert!(reviews.wants(&key, Some("def")));
        // The user starts one while another waits: the waiting one finds its place gone.
        assert!(reviews.queue(&key));
        reviews.start(&key, "agent", None, "t").unwrap();
        assert!(!reviews.claim(&key, "model", None, "t"));
        reviews.unqueue(&key);
        assert_eq!(reviews.view(&key)["state"], "reviewing");
    }

    #[test]
    fn an_unreadable_file_reviews_nothing_and_keeps_its_bytes_on_the_next_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, b"{ not json").unwrap();
        let reviews = Reviews::at(&path);
        assert!(reviews.views().is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
        reviews.finish("PRJ/app/7", review("abc", "t")).unwrap();
        let mut bad = path.clone().into_os_string();
        bad.push(".bad");
        assert_eq!(std::fs::read(PathBuf::from(bad)).unwrap(), b"{ not json");
        assert_eq!(reviews.view("PRJ/app/7")["state"], "done");
    }

    #[test]
    fn only_the_newest_reviews_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let mut read = reviews.read();
        for index in 0..MAX_REVIEWS + 2 {
            read.reviews.insert(
                format!("PRJ/app/{index}"),
                json!({"reviewedAt": format!("2026-11-13T09:{:02}:{:02}Z", index / 60, index % 60)}),
            );
        }
        reviews.write(read).unwrap();
        let kept = reviews.read().reviews;
        assert_eq!(kept.len(), MAX_REVIEWS);
        assert!(!kept.contains_key("PRJ/app/0"));
        assert!(!kept.contains_key("PRJ/app/1"));
        assert!(kept.contains_key("PRJ/app/2"));
    }
}
