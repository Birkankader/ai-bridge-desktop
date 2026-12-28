//! The reviews the app made of Bitbucket pull requests: `~/.ai-bridge/atlassian-reviews.json`,
//! global only, and which of them are waiting or running now (memory only).
//!
//! ```json
//! { "schemaVersion": 1,
//!   "reviews": { "PRJ/app/7": {
//!     "projectKey": "PRJ", "slug": "app", "id": 7, "commit": "abc123…",
//!     "source": "model", "agent": "code-reviewer",
//!     "score": 96, "verdict": "ready", "counts": { "bug": 0, "risk": 0, "nit": 2, "unused": 0 },
//!     "summary": "…", "drafts": [ { "id": 1, "text": "…", "severity": "risk", "anchor": { … } } ],
//!     "merge": { "canMerge": true, "conflicted": false, "vetoes": [] },
//!     "reviewedAt": "2026-11-13T09:00:00Z", "durationMs": 41250,
//!     "saidChecked": 1042, "dismissed": [ { "text": "…", "severity": "risk", "path": "…", "line": 12 } ] } } }
//! ```
//!
//! A review is the app's own reading of a pull request at one commit. Nothing in it is on
//! Bitbucket: its comments are drafts until the user posts one, and a posted draft is marked, not
//! removed (`posted`, and `commentId`, the number Bitbucket gave the comment). A draft somebody
//! already said on the pull request, in any words, is marked too (`said`: `commentId`, `author` as
//! Bitbucket gave it, and the start of their `text`), so it is still a finding but is never posted
//! again; `saidChecked` is the newest comment the drafts were compared with. `merge` is
//! Bitbucket's own answer to "can this be merged", as it came. `durationMs` is how long the review
//! took, from its start to the save. `dismissed` holds the findings the user discarded one by one,
//! of this review and the earlier ones of the pull request (the newest [`MAX_DISMISSED`]), so the
//! next review is told not to raise them again. A review the user asked of one of their teams
//! keeps that team as it was then (`team`: `id`, `name`, the `agents` that read, the ones it named
//! that were off as `unavailable`, and its `color` and `icon`); a review without one has no `team`.
//!
//! A review that replaces a saved one says what became of that one (`previous`: its `commit`,
//! `score`, `verdict` and `reviewedAt`, and how many of its findings are `kept`, `gone` and how
//! many of this one's are `new`), and the marks of that one's drafts go to the drafts that are the
//! same findings, at a later commit too: each names the finding it is by its number in that review
//! (`earlier`, [`recognise`]). A review after one of an earlier commit that read the branch leaves
//! out a new finding that is not a bug in a file that has not changed since, unless a file that did
//! change is its `cause` ([`hold_back`]); `heldBack` is how many it left out.
//!
//! A missing file means nothing was reviewed. A file that cannot be read means the same, and it is
//! never rewritten until a review is saved, which first keeps the old bytes as
//! `atlassian-reviews.json.bad`. The newest [`MAX_REVIEWS`] are kept.
//!
//! The reviews the app starts by itself wait in a line and start in the order they were queued, as
//! many at once as the caller says each time one could start. There is no fixed number of places:
//! a review holds one for as long as it is `Reviewing`, so a review that ends, fails or is dropped
//! frees its place by leaving that state. A review the user asked for is not counted. While the
//! line rests ([`Reviews::rest`]: the gateway asked a review for a long wait) none of them starts,
//! and each waiting one says until when (`restUntil`).

use super::bitbucket::{self, DiffStats, Landing, Repo};
use crate::paths::Paths;
use crate::settings::atomic_json::atomic_write_bytes;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::futures::Notified;
use tokio::sync::Notify;

pub const FILE_NAME: &str = "atlassian-reviews.json";
/// Reviews kept on disk; the oldest go first.
pub const MAX_REVIEWS: usize = 300;
/// How often the windows are told that more of the model's reply came. A reply streams in many
/// small pieces, and each telling reads the saved reviews.
const RECEIVED_EVERY: Duration = Duration::from_millis(500);
/// A review with a `bug` comment starts here, the most it can be, however few the other comments.
const BUG_CEILING: u64 = 60;
/// However many bugs, a review is never scored below this: past a few, more of them do not make a
/// change less ready, and a thorough review finds more of them in a large change.
const BUG_FLOOR: u64 = 20;
/// From this score up, with no `bug` comment, the verdict is `ready`.
const READY_FROM: u64 = 80;
/// A review with a `risk` comment and no bug starts here. A risk is a case the code leaves open,
/// not a defect that was shown: one or two of them are told and still leave the change `ready`,
/// as a reviewer approves with a comment. From the third the number is below [`READY_FROM`].
const RISK_CEILING: u64 = 88;
/// What each further risk takes off a review with no bug.
const RISK_STEP: u64 = 5;
/// However many risks, a review with no bug is never scored below this, so risks alone never block.
const RISK_FLOOR: u64 = 60;
/// Below this score the verdict is `blocked`.
const BLOCKED_BELOW: u64 = 50;
/// The findings the user dismissed that a pull request's reviews remember, the newest kept.
pub const MAX_DISMISSED: usize = 40;
/// How long a review the agent could not make (the diff was read alone instead, `fallback`) stands
/// at its commit before the reviews the app starts by itself try the agent again. What stopped the
/// agent (a fetch that failed once, a gateway that was down, an older version's fault) may be gone
/// by then. Each try at the same commit that falls back again doubles the wait (`agentTries`), up
/// to [`AGENT_AGAIN_MOST`], so a cause that stays costs a review of the diff less and less often.
pub const AGENT_AGAIN_AFTER: Duration = Duration::from_secs(12 * 60 * 60);
/// The longest wait between two tries of the agent at one commit.
pub const AGENT_AGAIN_MOST: Duration = Duration::from_secs(4 * 24 * 60 * 60);

/// What a running review is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The pull request, from Bitbucket.
    PullRequest,
    /// Its diff, from Bitbucket.
    Diff,
    /// The branch, fetched with git (a review in a checkout only).
    Fetch,
    /// The checkout being made (a review in a checkout only).
    Checkout,
    /// The model's reply to the diff, or the agent's reviewers reading the branch.
    Model,
    /// The auditor checking the reviewers' reports against the code and merging them into one
    /// review (a review by the agent).
    Verify,
    /// The comments being checked against the diff, and against what people already said on the
    /// pull request.
    Drafts,
    /// Bitbucket's answer on whether the pull request can be merged.
    Merge,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PullRequest => "pullRequest",
            Self::Diff => "diff",
            Self::Fetch => "fetch",
            Self::Checkout => "checkout",
            Self::Model => "model",
            Self::Verify => "verify",
            Self::Drafts => "drafts",
            Self::Merge => "merge",
        }
    }
}

/// A review that is running.
#[derive(Clone, Debug)]
struct Reviewing {
    /// `agent` (a checkout of the branch) or `model` (the diff alone).
    source: &'static str,
    agent: Option<String>,
    /// The user's team the review was asked of, as the saved review will keep it. Boxed: most
    /// reviews have none, and the live map holds one of these per review.
    team: Option<Box<Value>>,
    since: String,
    /// Started by the app itself: it holds one of the automatic reviews' places until it ends.
    automatic: bool,
    started: Instant,
    stage: Stage,
    stage_since: String,
    /// Known from the moment the diff was read.
    diff_stats: Option<DiffStats>,
    /// The characters of the model's reply so far, while the stage is [`Stage::Model`] and the
    /// provider streams.
    received: Option<u64>,
    /// When the provider last sent anything at all, while the stage is [`Stage::Model`]: a frame
    /// with no text in it (a keep-alive, a role, usage) counts too. A page can then say how long
    /// the model has been silent, which a clock of the step alone cannot.
    heard: Option<String>,
    /// When the windows were last told `received`.
    told: Option<Instant>,
    /// How many of the agent's reviewers are done, of how many, from the moment they started.
    reviewers: Option<(u64, u64)>,
    /// While the model's request failed in a way time can fix and the review waits to ask again.
    /// Boxed: a review that waits is rare, and the live map holds one of these per review.
    waiting: Option<Box<Waiting>>,
}

/// A review that waits out a provider failure, as a chat's turn does: the provider's words, when it
/// asks again, the how-manieth failure of its kind in a row, and the kind (`rate`, `server`,
/// `network`).
#[derive(Clone, Debug)]
struct Waiting {
    error: String,
    retry_at: String,
    attempt: u32,
    kind: &'static str,
}

/// What is happening to one pull request's review right now.
#[derive(Clone, Debug)]
enum Live {
    /// Waiting for one of the automatic reviews' places. `seq` is its place in the order of
    /// queueing, `at` the time it was queued.
    Queued {
        seq: u64,
        at: String,
    },
    Reviewing(Reviewing),
    /// The last try failed at this commit; an automatic review does not try that commit again.
    Failed {
        commit: Option<String>,
        error: String,
    },
}

/// Until when the line of automatic reviews rests: the moment, and the same as an ISO time.
#[derive(Clone, Debug)]
struct Rest {
    until: Instant,
    at: String,
}

/// What a waiting review found when its turn was looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// It is running now and holds a place.
    Started,
    /// Reviews queued before it, or the running ones, leave it no place yet.
    Wait,
    /// It no longer waits (the user started one themselves meanwhile), and must not run.
    Gone,
}

pub struct Reviews {
    path: PathBuf,
    gate: Mutex<()>,
    live: Mutex<HashMap<String, Live>>,
    /// The number the next queued review gets.
    next_seq: AtomicU64,
    /// Told whenever a waiting review could have a place: one ended or left the line.
    turn: Notify,
    /// Told when the pull requests should be looked at again now, not at the next round of the
    /// app's own look (automatic review was turned on, the Bitbucket connection changed).
    look: Notify,
    /// The failure of each pull request the user was last told about in a notification, so a
    /// review that fails the same way again is not told again.
    told: Mutex<HashMap<String, String>>,
    /// One lock per pull request for comparing its drafts with what people said: two comparisons
    /// of one pull request never run at the same time, those of two run side by side.
    comparing: Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
    /// While the gateway asked for a long wait: no automatic review starts before it. Memory only,
    /// so a restart starts with none.
    rest: Mutex<Option<Rest>>,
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
            next_seq: AtomicU64::new(1),
            turn: Notify::new(),
            look: Notify::new(),
            told: Mutex::new(HashMap::new()),
            comparing: Mutex::new(HashMap::new()),
            rest: Mutex::new(None),
        }
    }

    /// The gateway asked a review to wait `wait`: no automatic review starts before it has passed.
    /// A rest that already lasts longer stays as it is. The caller tells the waiting reviews.
    pub fn rest(&self, wait: Duration) {
        self.rest_at(wait, Instant::now(), crate::time::now_millis());
    }

    fn rest_at(&self, wait: Duration, now: Instant, now_millis: i64) {
        let until = now + wait;
        let mut rest = lock(&self.rest);
        if rest.as_ref().is_some_and(|rest| rest.until >= until) {
            return;
        }
        let millis = i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
        *rest = Some(Rest {
            until,
            at: crate::time::iso_from_millis(now_millis.saturating_add(millis)),
        });
    }

    /// How long the line still rests; `None` once the rest is over, or when there is none.
    pub fn resting(&self) -> Option<Duration> {
        self.resting_at(Instant::now())
    }

    fn resting_at(&self, now: Instant) -> Option<Duration> {
        let mut rest = lock(&self.rest);
        match rest.as_ref() {
            Some(rest) if rest.until > now => Some(rest.until - now),
            Some(_) => {
                *rest = None;
                None
            }
            None => None,
        }
    }

    /// The ISO time the rest ends, while the line rests.
    fn rest_until(&self) -> Option<String> {
        self.resting()?;
        lock(&self.rest).as_ref().map(|rest| rest.at.clone())
    }

    /// The lock of one pull request's comparison with what people said on it.
    pub fn comparing(&self, key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        std::sync::Arc::clone(lock(&self.comparing).entry(key.to_owned()).or_default())
    }

    /// The next time a waiting review could have a place. Ask for it before [`Reviews::claim`]
    /// and wait on it after a [`Claim::Wait`]: a place freed between the two is then not missed.
    pub fn turn(&self) -> Notified<'_> {
        self.turn.notified()
    }

    /// Something the line does not see changed (how many may run at once, automatic review turned
    /// off): the waiting reviews look again.
    pub fn wake(&self) {
        self.turn.notify_waiters();
    }

    /// Ask the app's own look at Bitbucket to come now. Kept until it is next waited for, so a
    /// call while a look runs is not lost.
    pub fn look_now(&self) {
        self.look.notify_one();
    }

    /// The next [`Reviews::look_now`].
    pub fn asked_to_look(&self) -> Notified<'_> {
        self.look.notified()
    }

    /// Whether a failure of this pull request is news: true unless the user was already told of
    /// this very failure. A review that saved forgets what was told.
    pub fn tell_failure(&self, key: &str, error: &str) -> bool {
        let mut told = lock(&self.told);
        if told.get(key).is_some_and(|last| last == error) {
            return false;
        }
        told.insert(key.to_owned(), error.to_owned());
        true
    }

    /// A review of this pull request saved: a later failure is news again.
    pub fn forget_failure(&self, key: &str) {
        lock(&self.told).remove(key);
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

    fn view_of(
        key: &str,
        stored: Option<Value>,
        live: &HashMap<String, Live>,
        rest: Option<&str>,
    ) -> Value {
        let mut view = json!({"key": key, "review": stored});
        match live.get(key) {
            Some(Live::Queued { seq, at }) => {
                view["state"] = json!("queued");
                view["queuedAt"] = json!(at);
                view["position"] = json!(ahead_of(live, *seq) + 1);
                if let Some(until) = rest {
                    view["restUntil"] = json!(until);
                }
            }
            Some(Live::Reviewing(reviewing)) => {
                view["state"] = json!("reviewing");
                view["source"] = json!(reviewing.source);
                view["agent"] = json!(reviewing.agent);
                if let Some(team) = &reviewing.team {
                    view["team"] = Value::clone(team);
                }
                view["since"] = json!(reviewing.since);
                view["stage"] = json!(reviewing.stage.as_str());
                view["stageSince"] = json!(reviewing.stage_since);
                if let Some((total, done)) = reviewing.reviewers {
                    view["reviewers"] = json!({"total": total, "done": done});
                }
                if let Some(stats) = reviewing.diff_stats {
                    view["diffStats"] = json!({
                        "files": stats.files,
                        "added": stats.added,
                        "removed": stats.removed,
                    });
                }
                if let Some(received) = reviewing.received {
                    view["received"] = json!(received);
                }
                if let Some(heard) = &reviewing.heard {
                    view["heardAt"] = json!(heard);
                }
                if let Some(waiting) = &reviewing.waiting {
                    view["waiting"] = json!({
                        "error": waiting.error,
                        "retryAt": waiting.retry_at,
                        "attempt": waiting.attempt,
                        "kind": waiting.kind,
                    });
                }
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
    /// finished review stays while a new one runs), or null. A waiting review also says since when
    /// it waits and its place in the line (`queuedAt`, `position`: 1 starts next), and while the
    /// line rests until when (`restUntil`, an ISO time); a running one
    /// says who reviews since when (`source`, `agent`, `team` when the user's team was asked,
    /// `since`), what it waits for since when
    /// (`stage`, `stageSince`), how many of the agent's reviewers are done once they started
    /// (`reviewers`: `total`, `done`), how large the diff is once it was read (`diffStats`), how
    /// much of the model's reply came so far (`received`), when the provider last sent anything
    /// (`heardAt`) and, while the model's request failed in a way time can fix, what the review
    /// waits out (`waiting`: `error`, `retryAt`, `attempt`, `kind`).
    pub fn view(&self, key: &str) -> Value {
        let stored = self.stored(key);
        let rest = self.rest_until();
        Self::view_of(key, stored, &lock(&self.live), rest.as_deref())
    }

    /// Every review the app knows of, saved or under way, by key.
    pub fn views(&self) -> Map<String, Value> {
        let mut reviews = self.read().reviews;
        let rest = self.rest_until();
        let live = lock(&self.live).clone();
        let mut keys: Vec<String> = reviews.keys().cloned().collect();
        keys.extend(
            live.keys()
                .filter(|key| !reviews.contains_key(*key))
                .cloned(),
        );
        keys.into_iter()
            .map(|key| {
                let view = Self::view_of(&key, reviews.remove(&key), &live, rest.as_deref());
                (key, view)
            })
            .collect()
    }

    /// The waiting reviews as [`Reviews::view`] shows them, the next to start first. When the
    /// line moves, every one of them has a new place to tell.
    pub fn queued(&self) -> Vec<Value> {
        let mut reviews = self.read().reviews;
        let rest = self.rest_until();
        let live = lock(&self.live).clone();
        let mut waiting: Vec<(u64, &String)> = live
            .iter()
            .filter_map(|(key, each)| match each {
                Live::Queued { seq, .. } => Some((*seq, key)),
                _ => None,
            })
            .collect();
        waiting.sort();
        waiting
            .into_iter()
            .map(|(_, key)| Self::view_of(key, reviews.remove(key), &live, rest.as_deref()))
            .collect()
    }

    /// Whether an automatic review of this pull request at this commit would be new work: not
    /// waiting or running, not saved for that commit, and not already failed for it. A review saved
    /// for that commit that the agent could not make is new work again once it is
    /// [`AGENT_AGAIN_AFTER`] old ([`agent_again`]); `now` is the time in milliseconds.
    pub fn wants(&self, key: &str, commit: Option<&str>, now: i64) -> bool {
        match lock(&self.live).get(key) {
            Some(Live::Queued { .. } | Live::Reviewing(_)) => return false,
            Some(Live::Failed {
                commit: failed_at, ..
            }) if failed_at.as_deref() == commit => return false,
            _ => {}
        }
        match (self.stored(key), commit) {
            (None, _) => true,
            (Some(review), Some(commit)) if review["commit"] != commit => true,
            (Some(review), Some(_)) => agent_again(&review, now),
            // Without a commit to compare, a saved review is taken as current.
            (Some(_), None) => false,
        }
    }

    /// An automatic review takes its place at the end of the line. False when one waits or runs
    /// already.
    pub fn queue(&self, key: &str, now: &str) -> bool {
        let mut live = lock(&self.live);
        if matches!(
            live.get(key),
            Some(Live::Queued { .. } | Live::Reviewing(_))
        ) {
            return false;
        }
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        live.insert(
            key.to_owned(),
            Live::Queued {
                seq,
                at: now.to_owned(),
            },
        );
        true
    }

    /// A waiting review looks whether its turn came, with `at_once` automatic reviews allowed to
    /// run together. It starts only when the line does not rest and the running ones and the
    /// reviews queued before it leave a place, so the line starts in the order it was queued
    /// whoever looks first.
    pub fn claim(
        &self,
        key: &str,
        source: &'static str,
        agent: Option<&str>,
        now: &str,
        at_once: usize,
    ) -> Claim {
        let mut live = lock(&self.live);
        let Some(Live::Queued { seq, .. }) = live.get(key) else {
            return Claim::Gone;
        };
        if self.resting().is_some() {
            return Claim::Wait;
        }
        let running = live
            .values()
            .filter(|each| matches!(each, Live::Reviewing(reviewing) if reviewing.automatic))
            .count();
        if running + ahead_of(&live, *seq) >= at_once.max(1) {
            return Claim::Wait;
        }
        live.insert(key.to_owned(), reviewing(source, agent, now, true));
        Claim::Started
    }

    /// How many reviews are running now, the user's and the app's own (an automatic update of the
    /// app waits for them; one that only waits in the line does not count).
    pub fn reviewing(&self) -> usize {
        lock(&self.live)
            .values()
            .filter(|each| matches!(each, Live::Reviewing(_)))
            .count()
    }

    /// The user asked for a review now. An error when one is running already; a waiting one is
    /// taken over. It takes none of the automatic reviews' places.
    pub fn start(
        &self,
        key: &str,
        source: &'static str,
        agent: Option<&str>,
        now: &str,
    ) -> Result<(), String> {
        {
            let mut live = lock(&self.live);
            if matches!(live.get(key), Some(Live::Reviewing(_))) {
                return Err("A review of this pull request is already running.".into());
            }
            live.insert(key.to_owned(), reviewing(source, agent, now, false));
        }
        // A waiting one that was taken over left the line: the ones behind it moved up.
        self.turn.notify_waiters();
        Ok(())
    }

    /// A running review is asked of the user's team (`id`, `name`, `agents`, …, as the saved
    /// review keeps it). Said right after the review starts, before the windows are told. False
    /// when it is not running.
    pub fn set_team(&self, key: &str, team: &Value) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        reviewing.team = Some(Box::new(team.clone()));
        true
    }

    /// A running review went on to wait for something else. False when it is not running, and
    /// then there is nothing to tell.
    pub fn stage(&self, key: &str, stage: Stage, now: &str) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        reviewing.stage = stage;
        reviewing.stage_since = now.to_owned();
        reviewing.received = None;
        reviewing.heard = None;
        reviewing.told = None;
        reviewing.waiting = None;
        true
    }

    /// The model's request failed in a way time can fix: the review waits until `retry_at` and
    /// asks again. False when it is not running.
    pub fn waiting(
        &self,
        key: &str,
        error: &str,
        retry_at: &str,
        attempt: u32,
        kind: &'static str,
    ) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        reviewing.waiting = Some(Box::new(Waiting {
            error: error.to_owned(),
            retry_at: retry_at.to_owned(),
            attempt,
            kind,
        }));
        true
    }

    /// The wait is over and the model is asked again: what came of the earlier request does not
    /// count. False when the review was not waiting.
    pub fn asking_again(&self, key: &str) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        if reviewing.waiting.take().is_none() {
            return false;
        }
        reviewing.received = None;
        reviewing.heard = None;
        reviewing.told = None;
        true
    }

    /// A running review of the agent goes on as one of the diff alone: the agent could not
    /// review. False when it is not running.
    pub fn read_diff_instead(&self, key: &str, now: &str) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        reviewing.source = "model";
        reviewing.stage = Stage::Model;
        reviewing.stage_since = now.to_owned();
        reviewing.received = None;
        reviewing.heard = None;
        reviewing.told = None;
        reviewing.reviewers = None;
        reviewing.waiting = None;
        true
    }

    /// `done` of the agent's `total` reviewers have answered. False when the review is not
    /// running or already said so.
    pub fn reviewers(&self, key: &str, total: u64, done: u64) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        let now = Some((total, done));
        if reviewing.reviewers == now {
            return false;
        }
        reviewing.reviewers = now;
        true
    }

    /// A running review read the diff. False when it is not running.
    pub fn diff_read(&self, key: &str, stats: DiffStats) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        reviewing.diff_stats = Some(stats);
        true
    }

    /// The provider sent a frame, and so many characters of the model's reply came so far (the
    /// same number again for a frame with no text). True when the windows should be told now: the
    /// number and the time are always kept, and told at most once in [`RECEIVED_EVERY`].
    pub fn received(&self, key: &str, chars: u64) -> bool {
        self.received_at(key, chars, Instant::now(), &crate::time::iso_now())
    }

    fn received_at(&self, key: &str, chars: u64, now: Instant, heard: &str) -> bool {
        let mut live = lock(&self.live);
        let Some(Live::Reviewing(reviewing)) = live.get_mut(key) else {
            return false;
        };
        if reviewing.stage != Stage::Model {
            return false;
        }
        reviewing.received = Some(chars);
        reviewing.heard = Some(heard.to_owned());
        let due = reviewing
            .told
            .is_none_or(|told| now.saturating_duration_since(told) >= RECEIVED_EVERY);
        if due {
            reviewing.told = Some(now);
        }
        due
    }

    /// A review ended without a result. Its place is free.
    pub fn fail(&self, key: &str, commit: Option<&str>, error: &str) {
        lock(&self.live).insert(
            key.to_owned(),
            Live::Failed {
                commit: commit.map(str::to_owned),
                error: error.to_owned(),
            },
        );
        self.turn.notify_waiters();
    }

    /// A waiting review that will not run after all (automatic review was turned off meanwhile).
    pub fn unqueue(&self, key: &str) {
        {
            let mut live = lock(&self.live);
            if matches!(live.get(key), Some(Live::Queued { .. })) {
                live.remove(key);
            }
        }
        self.turn.notify_waiters();
    }

    /// A review ended with a result: it replaces the saved one, and its place is free. The answer
    /// is the record as it was saved, with `durationMs` when the review was running here.
    pub fn finish(&self, key: &str, review: Value) -> Result<Value, String> {
        self.finish_at(key, review, Instant::now())
    }

    fn finish_at(&self, key: &str, mut review: Value, now: Instant) -> Result<Value, String> {
        if let Some(Live::Reviewing(reviewing)) = lock(&self.live).get(key) {
            let took = now.saturating_duration_since(reviewing.started);
            review["durationMs"] = json!(u64::try_from(took.as_millis()).unwrap_or(u64::MAX));
        }
        let saved = {
            let _gate = lock(&self.gate);
            let mut read = self.read();
            if let Some(old) = read.reviews.get(key) {
                if review["commit"].is_string() && old["commit"] == review["commit"] {
                    // Dismissed while this review ran, or said again in the very same words.
                    leave_dismissed(old, &mut review);
                    // The agent could not read this commit again: the next try waits longer.
                    if review["fallback"].is_string() && old["fallback"].is_string() {
                        review["agentTries"] = json!(old["agentTries"].as_u64().unwrap_or(1) + 1);
                    }
                }
                // The numbers are held against the review as it is saved now: the user may have
                // discarded drafts of it while this one ran.
                recognise_in(&mut review, &numbered_findings(old));
                leave_discarded(&mut review);
                carry_marks(old, &mut review);
                review["previous"] = previous(old, &review);
            } else {
                recognise_in(&mut review, &[]);
            }
            // What the user dismissed of the earlier reviews stays dismissed.
            let earlier = read
                .reviews
                .get(key)
                .and_then(|old| old["dismissed"].as_array())
                .cloned()
                .unwrap_or_default();
            if !earlier.is_empty() {
                let mut all = earlier;
                all.extend(review["dismissed"].as_array().cloned().unwrap_or_default());
                review["dismissed"] = json!(newest_dismissed(all));
            }
            read.reviews.insert(key.to_owned(), review.clone());
            self.write(read)
        };
        match saved {
            Ok(()) => {
                lock(&self.live).remove(key);
                self.turn.notify_waiters();
                Ok(review)
            }
            // Named by its commit, so a disk that keeps refusing does not make the app review the
            // pull request again at every look (a review asked for still runs).
            Err(error) => {
                self.fail(key, review["commit"].as_str(), &error);
                Err(error)
            }
        }
    }

    /// The user posted one draft as a comment: it is marked, with the number Bitbucket gave the
    /// comment when it said one, so it is not offered again and the comment is not taken for
    /// somebody else's. `reviewed_at` names the review the draft's number is of, when the caller
    /// knows it: numbers start at 1 again in every review. When a new review was saved meanwhile
    /// (several drafts are posted one after another), the draft that carries this finding on is
    /// marked, and when none does, nothing is.
    pub fn mark_posted(
        &self,
        key: &str,
        draft: u64,
        comment: Option<u64>,
        reviewed_at: Option<&str>,
    ) -> Result<(), String> {
        let _gate = lock(&self.gate);
        let mut read = self.read();
        let Some(review) = read.reviews.get_mut(key) else {
            return Ok(());
        };
        let Some(number) = number_of(review, reviewed_at) else {
            return Ok(());
        };
        let mut changed = false;
        for each in review["drafts"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .filter(|each| each[number] == draft)
        {
            each["posted"] = json!(true);
            if let Some(comment) = comment {
                each["commentId"] = json!(comment);
            }
            changed = true;
        }
        if !changed {
            return Ok(());
        }
        self.write(read)
    }

    /// The user discarded drafts: they leave the saved review, and its number, verdict and counts
    /// are worked out again from the drafts that are left, as they were from all of them (the
    /// number is always the comments', so a finding the user threw away no longer lowers it). The
    /// summary stays. With `remember` (discarded one by one, as not worth raising) they are kept in
    /// `dismissed`, and the next reviews of the pull request are told so. `reviewed_at` names the
    /// review the numbers are of, when the caller knows it. When a new review was saved meanwhile,
    /// the drafts that carry those findings on go ([`Self::mark_posted`] finds them the same way):
    /// the user threw the finding away, not that review's words for it.
    pub fn discard(
        &self,
        key: &str,
        which: &[u64],
        remember: bool,
        reviewed_at: Option<&str>,
    ) -> Result<(), String> {
        let _gate = lock(&self.gate);
        let mut read = self.read();
        let Some(review) = read.reviews.get_mut(key) else {
            return Ok(());
        };
        let Some(number) = number_of(review, reviewed_at) else {
            return Ok(());
        };
        let Some(drafts) = review["drafts"].as_array_mut() else {
            return Ok(());
        };
        let (gone, kept): (Vec<Value>, Vec<Value>) =
            std::mem::take(drafts).into_iter().partition(|each| {
                each[number]
                    .as_u64()
                    .is_some_and(|number| which.contains(&number))
            });
        *drafts = kept;
        if gone.is_empty() {
            return Ok(());
        }
        rejudge(review);
        if remember {
            let mut all = review["dismissed"].as_array().cloned().unwrap_or_default();
            all.extend(gone.iter().map(dismissed_finding));
            review["dismissed"] = json!(newest_dismissed(all));
        }
        self.write(read)
    }

    /// The findings the user dismissed in this pull request's reviews, oldest first.
    pub fn dismissed(&self, key: &str) -> Vec<Value> {
        self.stored(key)
            .and_then(|review| review["dismissed"].as_array().cloned())
            .unwrap_or_default()
    }

    /// The saved review of this pull request, as a new review of `commit` is told it: the commit
    /// it was of, and its findings, each with its number, text, kind and place, in its order (its
    /// drafts as they are now: the ones the user discarded are gone from them, posted ones stay). A
    /// new review checks them, so it does not find the same things in other words or other kinds: at
    /// the same commit the same code is read again, and at a later one the author has usually
    /// acted on them. It names the ones it keeps by number, so a finding said in other words is
    /// still known ([`recognise`]). None when nothing is saved, or no commit is named.
    ///
    /// A draft the user dismissed in an earlier review, by its words and its file, is left out: the
    /// review is told not to raise those, and must not be told to keep one at the same time.
    pub fn earlier(&self, key: &str, commit: Option<&str>) -> Option<Earlier> {
        let commit = commit?;
        let review = self.stored(key)?;
        let reviewed = review["commit"].as_str()?.to_owned();
        let dismissed: std::collections::HashSet<(String, Option<String>)> = review["dismissed"]
            .as_array()
            .into_iter()
            .flatten()
            .map(finding_spot)
            .collect();
        let findings = numbered_findings(&review)
            .into_iter()
            .filter(|finding| !dismissed.contains(&finding_spot(finding)))
            .collect();
        Some(Earlier {
            same_commit: reviewed == commit,
            commit: reviewed,
            read_branch: review["source"] == "agent",
            team: review["team"]["id"].as_str().map(str::to_owned),
            unread: Unread::of(&review),
            findings,
        })
    }

    /// Drafts of the review saved at `reviewed_at` that somebody already said: each `(draft id,
    /// said)` is marked unless it was posted or marked before, and `checked` (the newest comment
    /// compared) is kept when it is newer than the last. A review saved since is left alone. The
    /// answer is whether a draft was marked.
    pub fn mark_said(
        &self,
        key: &str,
        reviewed_at: &str,
        marks: &[(u64, Value)],
        checked: u64,
    ) -> Result<bool, String> {
        let _gate = lock(&self.gate);
        let mut read = self.read();
        let Some(review) = read.reviews.get_mut(key) else {
            return Ok(false);
        };
        if review["reviewedAt"].as_str() != Some(reviewed_at) {
            return Ok(false);
        }
        let mut marked = false;
        if let Some(drafts) = review["drafts"].as_array_mut() {
            for (draft, said) in marks {
                for each in drafts.iter_mut().filter(|each| {
                    each["id"] == *draft && each["posted"] != true && each["said"].is_null()
                }) {
                    each["said"] = said.clone();
                    marked = true;
                }
            }
        }
        let newer = review["saidChecked"]
            .as_u64()
            .is_none_or(|last| last < checked);
        if newer {
            review["saidChecked"] = json!(checked);
        }
        if marked || newer {
            self.write(read)?;
        }
        Ok(marked)
    }
}

/// The app's last saved review of a pull request, as a new review of it is told it
/// ([`Reviews::earlier`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Earlier {
    /// The commit that review was of.
    pub commit: String,
    /// Whether that is the commit under review now: the same code is read again.
    pub same_commit: bool,
    /// Whether it read the branch in a checkout (`agent`), not the diff alone.
    pub read_branch: bool,
    /// The team of the user's it was asked of, by its id, when it was.
    pub team: Option<String>,
    /// What it may not have read in full.
    pub unread: Unread,
    /// Its findings, as [`numbered_findings`] writes them.
    pub findings: Vec<Value>,
}

/// The files of a pull request a review may not have read in full: the server cut its diff, the
/// diff was longer than one request takes, or a reviewer stopped before the end of its part. A
/// record keeps it as `unread`: `{ files, count?, why }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    /// Their paths, at most [`MAX_UNREAD`].
    pub files: Vec<String>,
    /// How many there are; none when the server cut the diff and did not say what is missing.
    pub count: Option<u64>,
    /// `server`, `length` and `stopped`, each at most once.
    pub why: Vec<&'static str>,
}

/// The most paths a record names of what was not read in full.
pub const MAX_UNREAD: usize = 100;

/// All of it was read.
impl Default for Unread {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            count: Some(0),
            why: Vec::new(),
        }
    }
}

impl Unread {
    /// What a saved review says it did not read; `why` is for the user and is not read back.
    fn of(review: &Value) -> Self {
        let unread = &review["unread"];
        if unread.is_null() {
            return Self::default();
        }
        Self {
            files: unread["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|path| path.as_str().map(str::to_owned))
                .collect(),
            count: unread["count"].as_u64(),
            why: Vec::new(),
        }
    }

    /// Whether every file that may not have been read in full is named.
    pub fn all_named(&self) -> bool {
        self.count == Some(self.files.len() as u64)
    }

    /// As a record keeps it; none when all of the change was read.
    pub fn json(&self) -> Option<Value> {
        if self.count == Some(0) {
            return None;
        }
        let named = &self.files[..self.files.len().min(MAX_UNREAD)];
        let mut unread = json!({"files": named, "why": self.why});
        if let Some(count) = self.count {
            unread["count"] = json!(count);
        }
        Some(unread)
    }
}

impl Earlier {
    /// Whether a review now, asked of `team` (a team of the user's, by its id, or none), only
    /// follows this one up: it was of an earlier commit, it read the branch, and the same readers
    /// read now. Such a review adds a finding in code that has not changed since only for a bug or
    /// for what the changes since bring about there ([`hold_back`]). Other readers (a team after
    /// the app's own reviewers, or the other way round) read for the first time with their own
    /// eyes, and so does a review after one that read the diff alone, or that left files unread
    /// and could not name them all: all of the pull request is theirs to review.
    pub fn followed_up_by(&self, team: Option<&str>) -> bool {
        !self.same_commit
            && self.read_branch
            && self.unread.all_named()
            && self.team.as_deref() == team
    }

    /// The last commit at which a review that read the branch had this finding: this one's, or, when
    /// it read the diff alone, the one it wrote down (`branchCommit`) of a finding it kept or carried
    /// over from a review that did. None for a finding of the diff alone.
    pub fn branch_commit<'a>(&'a self, finding: &'a Value) -> Option<&'a str> {
        if self.read_branch {
            Some(&self.commit)
        } else {
            finding["branchCommit"].as_str()
        }
    }

    /// The findings of it that a review which reads the branch now has to answer for.
    pub fn to_answer(&self, since: Since<'_>) -> ToAnswer {
        let mut all = Vec::new();
        let mut untouched = Vec::new();
        for finding in &self.findings {
            let Some(number) = finding["id"].as_u64() else {
                continue;
            };
            if weight(finding) > 1
                || self.branch_commit(finding).is_none()
                || since.taken_back(finding)
            {
                continue;
            }
            all.push(number);
            if self.untouched(finding, since) {
                untouched.push(number);
            }
        }
        ToAnswer { all, untouched }
    }

    /// Whether the code a finding is about is as it was, so that no change can have fixed it: its
    /// file did not change since or, for one on the whole change, no file did. What is not known
    /// counts as changed, and one whose code changed between the branch showing it and this review,
    /// which read the diff alone, was changed then (`branchChanged`).
    fn untouched(&self, finding: &Value, since: Since<'_>) -> bool {
        if finding["branchChanged"] == true {
            return false;
        }
        self.same_commit
            || since
                .changed
                .is_some_and(|changed| match finding["path"].as_str() {
                    Some(path) => !changed.iter().any(|each| each == path),
                    None => changed.is_empty(),
                })
    }

    /// Put each finding where its code is in the pull request's `diff` now, once, before anything
    /// names it to a reviewer or compares it with what one says: the finding of a file that got
    /// another name goes under that name, and one in a file that changed goes to the line that says
    /// the same now. When that is not one clear line it keeps its old number, which then says
    /// nothing any more about what is near it (`lineLost`).
    pub fn bring_forward(&mut self, diff: &Value, since: Since<'_>) {
        for finding in &mut self.findings {
            let Some(path) = finding["path"].as_str().map(str::to_owned) else {
                continue;
            };
            let path = match since.moved_to(&path) {
                Some(new) => {
                    finding["path"] = json!(new);
                    new.to_owned()
                }
                None => path,
            };
            let as_it_was = self.same_commit
                || since
                    .changed
                    .is_some_and(|changed| !changed.contains(&path));
            let Some(line) = finding["line"].as_u64().filter(|_| !as_it_was) else {
                continue;
            };
            match bitbucket::line_now(finding, diff, &path, line) {
                Landing::Line(there) => {
                    finding["line"] = json!(there.line);
                    finding["lineType"] = json!(there.line_type);
                }
                _ => finding["lineLost"] = json!(true),
            }
        }
    }
}

/// The findings of the last review, by number, that a review which reads the branch has to answer
/// for ([`Earlier::to_answer`]): every bug and risk that a review of the branch had. Nobody may lose
/// one by saying nothing of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToAnswer {
    pub all: Vec<u64>,
    /// The ones among them in code that is as it was: nothing can have fixed them, so a reviewer
    /// that says one is settled is checked.
    pub untouched: Vec<u64>,
}

/// What became of the pull request's files since the earlier review, and in its diff now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Since<'a> {
    /// Every path that changed since the earlier review, when that is known.
    pub changed: Option<&'a [String]>,
    /// The files that got another path since: the old one and the new one.
    pub renamed: &'a [(String, String)],
    /// Every path the diff names, before and after the change; none when the diff was cut short,
    /// so that a file it does not have may still be part of the pull request.
    pub in_diff: Option<&'a [String]>,
}

impl Since<'_> {
    /// The path the diff has now for a file that was renamed since.
    fn moved_to(&self, path: &str) -> Option<&str> {
        let (_, to) = self.renamed.iter().find(|(from, _)| from == path)?;
        self.in_diff
            .is_some_and(|paths| paths.contains(to))
            .then_some(to)
    }

    /// Whether the pull request no longer has the change a finding is about: its file was in the
    /// diff and is not in it now, under no other name either, because the author took the change
    /// back or the target branch got it too. What changed since has to be known, or a file with
    /// another name would look like one that is gone. A finding on a file the diff did not have to
    /// begin with (`outside`) is not taken back so.
    fn taken_back(&self, finding: &Value) -> bool {
        let Some(path) = finding["path"].as_str() else {
            return false;
        };
        finding["outside"] != true
            && self.changed.is_some()
            && self
                .in_diff
                .is_some_and(|paths| !paths.iter().any(|each| each == path))
            && self.moved_to(path).is_none()
    }
}

/// How many lines may lie between two comments about the same place.
const NEAR: u64 = 3;

/// Who read the pull request for a review, which says what its word on an earlier finding is worth
/// ([`left_open`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// The agent read the branch in a checkout, and an auditor checked what the reviewers said, or
    /// they said nothing that needed one.
    Branch,
    /// The agent read the branch, but the auditor did not finish: nobody checked the reviewers.
    Unaudited,
    /// The model read the diff alone.
    Diff,
}

/// The findings of the last review (`earlier`) that a new one neither has among its `drafts` nor
/// takes back: they stay, as findings it did not check again. `settled` are the numbers of the ones
/// it said are fixed or shown wrong. Only a finding that comes from reading the branch
/// ([`Earlier::branch_commit`]) stays so; one of the diff alone is worth no more than the review
/// that does not repeat it. One whose file left the pull request since is gone with it.
///
/// * A review of the diff alone cannot see what such a finding was read from. It stays unless the
///   reviewer said that the diff shows it settled, and at the commit where the branch was read not
///   even then: nothing is settled by reading less of the same code.
/// * A review that read the branch was asked to say what became of each bug and risk. One it says
///   nothing of stays, whether its file changed or not: silence is no answer. When nobody checked
///   the reviewers, their word does not settle one in code that is as it was either.
///
/// A draft that was not recognised as a finding is taken for the nearest one, said differently, when
/// it is about the same place ([`said_there`]), and then gets its number. A review nobody checked
/// cannot make a finding lighter than it was: one it names by its number gets its kind back.
pub fn left_open(
    drafts: &mut [Value],
    earlier: &Earlier,
    reader: Reader,
    settled: &[u64],
    since: Since<'_>,
) -> Vec<Value> {
    // The nearest first, over all the findings: the comment on the line of one is that one's, and
    // not the one's before it in the list that is two lines away.
    for distance in 0..=NEAR {
        for finding in &earlier.findings {
            let (Some(number), Some(_)) = (finding["id"].as_u64(), earlier.branch_commit(finding))
            else {
                continue;
            };
            // What a reviewer says beside a finding it calls settled is another one, and the old
            // line of a finding whose code is not found again is not its place.
            if settled.contains(&number)
                || finding["lineLost"] == true
                || drafts.iter().any(|draft| draft["earlier"] == number)
            {
                continue;
            }
            let again = drafts.iter_mut().find(|draft| {
                !draft["earlier"].is_u64()
                    && said_there(&dismissed_finding(draft), finding, reader, distance)
            });
            if let Some(draft) = again {
                draft["earlier"] = json!(number);
            }
        }
    }
    let checked = reader == Reader::Branch;
    let mut open = Vec::new();
    for finding in &earlier.findings {
        let (Some(number), Some(commit)) = (finding["id"].as_u64(), earlier.branch_commit(finding))
        else {
            continue;
        };
        let heavy = weight(finding) < 2;
        let named = drafts
            .iter_mut()
            .find(|draft| draft["earlier"].as_u64() == Some(number));
        if let Some(draft) = named {
            if !checked && weight(draft) > weight(finding) {
                draft["severity"] = finding["severity"].clone();
            }
            continue;
        }
        let settled = settled.contains(&number);
        let stays = match reader {
            Reader::Branch => heavy && !settled,
            Reader::Unaudited => heavy && (!settled || earlier.untouched(finding, since)),
            Reader::Diff => !settled || (earlier.same_commit && commit == earlier.commit),
        };
        if stays && !since.taken_back(finding) {
            open.push(finding.clone());
        }
    }
    open
}

/// Whether what a reviewer `said`, with no number, is the `finding` in other words: of the same kind
/// and exactly `distance` lines from it. Only a checked review may be believed that a risk on the
/// finding's very line is the bug now. The other way round both stay: a risk beside a bug nobody
/// spoke of may be another one, and would take the bug off the list. A review of the diff alone was
/// told to say nothing of a finding it cannot see, so what it says beside one is most likely new.
/// Two comments on a file as a whole may be about anything in it.
fn said_there(said: &Value, finding: &Value, reader: Reader, distance: u64) -> bool {
    let (Some(new), Some(old)) = (said["line"].as_u64(), finding["line"].as_u64()) else {
        return false;
    };
    let heavier = reader == Reader::Branch
        && distance == 0
        && weight(finding) < 2
        && weight(said) < weight(finding);
    new.abs_diff(old) == distance
        && (distance == 0 || reader != Reader::Diff)
        && said["path"].is_string()
        && said["path"] == finding["path"]
        && (said["severity"] == finding["severity"] || heavier)
}

/// Write on each draft of a review of the diff alone that is a finding of a review of the branch the
/// commit that one read (`branchCommit`): the next review then still knows where it comes from
/// ([`Earlier::branch_commit`]), whether this one kept it or only carried it over. On those, and on
/// the ones a review of the branch itself only carried over, it is also written when the code
/// changed since a review last had the finding on the branch (`branchChanged`): a later review
/// compares with this one, and would take the code for one nothing can have fixed.
pub fn note_branch(drafts: &mut [Value], earlier: &Earlier, reader: Reader, since: Since<'_>) {
    for draft in drafts {
        let Some(finding) = carried_on(draft, earlier) else {
            continue;
        };
        let Some(commit) = earlier.branch_commit(finding) else {
            continue;
        };
        if reader == Reader::Diff {
            draft["branchCommit"] = json!(commit);
        }
        let seen = reader != Reader::Diff && draft["carriedOver"] != true;
        if !seen && !earlier.untouched(finding, since) {
            draft["branchChanged"] = json!(true);
        }
    }
}

/// Write on each draft that carries on a finding made on a file outside the diff (`outside`) that it
/// was, when this diff has that file: it may leave the diff again with the finding as true as
/// before. A draft on a file this diff does not have says so itself ([`only_placed`]), and one its
/// reviewer put on another file is a finding of that one.
pub fn note_outside(drafts: &mut [Value], earlier: &Earlier) {
    for draft in drafts {
        let was_outside = carried_on(draft, earlier).is_some_and(|finding| {
            finding["outside"] == true && dismissed_finding(draft)["path"] == finding["path"]
        });
        if was_outside && !only_placed(draft) {
            draft["outside"] = json!(true);
        }
    }
}

/// The finding of the last review a draft carries on.
fn carried_on<'a>(draft: &Value, earlier: &'a Earlier) -> Option<&'a Value> {
    let number = draft["earlier"].as_u64()?;
    earlier.findings.iter().find(|each| each["id"] == number)
}

/// Whether a draft is on a file its diff did not have: it has no anchor, only a place.
fn only_placed(draft: &Value) -> bool {
    !draft["anchor"].is_object() && draft["place"].is_object()
}

/// Whether the saved `review` is the one a caller's draft numbers are of: the one saved at
/// `reviewed_at`. A caller that names none is taken at its word.
fn is_review_of(review: &Value, reviewed_at: Option<&str>) -> bool {
    reviewed_at.is_none_or(|at| review["reviewedAt"].as_str() == Some(at))
}

/// Under what name the saved `review`'s drafts have the numbers a caller gives: their own (`id`)
/// when it speaks of this review, the finding each carries on (`earlier`) when it speaks of the one
/// this replaced, and none when it speaks of another.
fn number_of(review: &Value, reviewed_at: Option<&str>) -> Option<&'static str> {
    if is_review_of(review, reviewed_at) {
        Some("id")
    } else if is_review_of(&review["previous"], reviewed_at) {
        Some("earlier")
    } else {
        None
    }
}

/// The number, verdict and counts of a saved review, worked out again from its drafts.
fn rejudge(review: &mut Value) {
    let drafts = review["drafts"].as_array().cloned().unwrap_or_default();
    let (score, verdict) = judge(&drafts);
    let (bugs, risks, nits, unused) = counts(&drafts);
    review["score"] = json!(score);
    review["verdict"] = json!(verdict);
    review["counts"] = json!({"bug": bugs, "risk": risks, "nit": nits, "unused": unused});
}

/// What a draft or a finding says and the file it says it of, to find it again in another review.
/// The line is left out: it moves with every commit, and a review that keeps a finding may correct
/// it.
fn spot(draft: &Value) -> (String, Option<String>) {
    finding_spot(&dismissed_finding(draft))
}

/// [`spot`] of a finding as [`dismissed_finding`] wrote it.
fn finding_spot(finding: &Value) -> (String, Option<String>) {
    (
        finding_words(finding),
        finding["path"].as_str().map(str::to_owned),
    )
}

/// A review of the commit the saved one is of leaves out a draft the user dismissed there, in the
/// same words on the same file: the code it is about has not changed, so it does not come back,
/// whether the reviewer said it again or the user dismissed it while this review ran. The number
/// is then worked out from the drafts that are left.
fn leave_dismissed(old: &Value, review: &mut Value) {
    let dismissed: std::collections::HashSet<(String, Option<String>)> = old["dismissed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(finding_spot)
        .collect();
    if dismissed.is_empty() {
        return;
    }
    let Some(drafts) = review["drafts"].as_array_mut() else {
        return;
    };
    let before = drafts.len();
    drafts.retain(|draft| !dismissed.contains(&spot(draft)));
    if drafts.len() != before {
        rejudge(review);
    }
}

/// A saved review's findings, each as [`dismissed_finding`] writes one with the number of its draft
/// (`id`): what a later review names it by. What a finding needs to stay in that review unsaid
/// ([`left_open`]) goes with it: the kind and the words of its line (`lineType`, and `code` when no
/// other line said the same), its `cause`, the commit at which the branch showed it when that
/// review did not read the branch (`branchCommit`), that its code changed since a review last had
/// it on the branch (`branchChanged`), and whether it is on a file the diff did not have
/// (`outside`).
fn numbered_findings(review: &Value) -> Vec<Value> {
    review["drafts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|draft| {
            let mut finding = dismissed_finding(draft);
            finding["id"] = draft["id"].clone();
            let one_of_several = draft["codeRepeated"] == true;
            let code = if one_of_several {
                &Value::Null
            } else {
                &draft["code"]
            };
            for (field, value) in [
                ("lineType", &draft["anchor"]["lineType"]),
                ("code", code),
                ("cause", &draft["cause"]),
                ("branchCommit", &draft["branchCommit"]),
                ("branchChanged", &draft["branchChanged"]),
            ] {
                if !value.is_null() {
                    finding[field] = value.clone();
                }
            }
            if draft["outside"] == true || only_placed(draft) {
                finding["outside"] = json!(true);
            }
            finding
        })
        .collect()
}

/// A draft the new review only carried over (`carriedOver`) and that is no finding of the saved one
/// any more leaves: the user discarded it while this review ran.
fn leave_discarded(review: &mut Value) {
    let Some(drafts) = review["drafts"].as_array_mut() else {
        return;
    };
    let before = drafts.len();
    drafts.retain(|draft| draft["carriedOver"] != true || draft["earlier"].is_u64());
    if drafts.len() != before {
        rejudge(review);
    }
}

/// Which of the last review's findings (`earlier`, numbered) each draft of a new review is, written
/// as the finding's number in the draft's own `earlier`. A draft that is none of them has none
/// afterwards, whatever the reviewer wrote. Each finding is found once.
///
/// The reviewer is asked for the number and for the same words, and gives neither every time, so a
/// draft is taken for a finding, the surest sign first:
///
/// * in the same words, by the number the reviewer gave, on any file: it may have corrected a wrong
///   path;
/// * in the same words on the same file (the one on the same line, when several fit);
/// * by the number the reviewer gave, on the same file;
/// * of the same kind on the same line of a file that did not change since (`unchanged`): the code
///   there is the same, and this is the same finding in other words;
/// * by the number and the same kind on another file, when the finding's own file did change since:
///   its code may have moved there. Code of an unchanged file is where it was, so a number that
///   names one from elsewhere is a wrong one. A finding on the whole change has no file that could
///   say so, and neither has a draft on it.
pub fn recognise(drafts: &mut [Value], earlier: &[Value], unchanged: &dyn Fn(&str) -> bool) {
    find_again(drafts, earlier, unchanged, false);
}

/// [`recognise`]; with `held` the number a draft has was found by it before, and holds as long as
/// `earlier` has that finding.
fn find_again(
    drafts: &mut [Value],
    earlier: &[Value],
    unchanged: &dyn Fn(&str) -> bool,
    held: bool,
) {
    struct Seen {
        number: Option<u64>,
        spot: (String, Option<String>),
        line: Option<u64>,
        severity: Option<String>,
    }
    /// Whether a new finding is an old one.
    type Sign<'a> = &'a dyn Fn(&Seen, &Seen) -> bool;
    let seen = |finding: &Value, number: &Value| Seen {
        number: number.as_u64(),
        spot: finding_spot(finding),
        line: finding["line"].as_u64(),
        severity: finding["severity"].as_str().map(str::to_owned),
    };
    let mut left: Vec<Seen> = earlier
        .iter()
        .filter(|finding| finding["id"].is_u64())
        .map(|finding| seen(finding, &finding["id"]))
        .collect();
    let now: Vec<Seen> = drafts
        .iter()
        .map(|draft| seen(&dismissed_finding(draft), &draft["earlier"]))
        .collect();
    let numbered = |new: &Seen, old: &Seen| new.number == old.number;
    let same_line = |new: &Seen, old: &Seen| new.line == old.line;
    let same_code = |new: &Seen, old: &Seen| {
        new.line.is_some()
            && same_line(new, old)
            && new.severity == old.severity
            && new.spot.1 == old.spot.1
            && new.spot.1.as_deref().is_some_and(unchanged)
    };
    let moved = |new: &Seen, old: &Seen| {
        numbered(new, old)
            && new.severity == old.severity
            && (new.spot.1.is_none() || old.spot.1.as_deref().is_none_or(|path| !unchanged(path)))
    };
    let signs: [Sign<'_>; 7] = [
        &|new, old| held && numbered(new, old),
        &|new, old| new.spot.0 == old.spot.0 && numbered(new, old),
        &|new, old| new.spot == old.spot && same_line(new, old),
        &|new, old| new.spot == old.spot,
        &|new, old| new.spot.1 == old.spot.1 && numbered(new, old),
        &same_code,
        &moved,
    ];
    let mut found: Vec<Option<u64>> = vec![None; drafts.len()];
    for sign in signs {
        for (new, found) in now.iter().zip(&mut found) {
            if found.is_none() {
                if let Some(at) = left.iter().position(|old| sign(new, old)) {
                    *found = left.remove(at).number;
                }
            }
        }
    }
    for (draft, found) in drafts.iter_mut().zip(found) {
        match (found, draft.as_object_mut()) {
            (Some(number), Some(draft)) => {
                draft.insert("earlier".to_owned(), json!(number));
            }
            (None, Some(draft)) => {
                draft.remove("earlier");
            }
            _ => {}
        }
    }
}

/// [`recognise`] over a whole review as it is saved, where nothing says any more which files changed
/// or have another name: what was recognised keeps its number, unless the user discarded that
/// finding meanwhile.
fn recognise_in(review: &mut Value, earlier: &[Value]) {
    if let Some(drafts) = review["drafts"].as_array_mut() {
        find_again(drafts, earlier, &|_| false, true);
    }
}

/// What a review says of the one it replaces: the commit that one was of, its number and verdict,
/// and how its findings fared: `kept` (still found: a draft names it in `earlier`), `carried` (not
/// checked again, and so still there: a draft that is `carriedOver`; absent when none), `gone` (no
/// longer found: fixed, or shown wrong) and `new` (found now and not then). A window shows a
/// review after a fix as what became of the last one's findings, not as a list to read anew.
fn previous(old: &Value, review: &Value) -> Value {
    let drafts = |review: &Value| review["drafts"].as_array().cloned().unwrap_or_default();
    let (before, now) = (drafts(old), drafts(review));
    let known = now.iter().filter(|draft| draft["earlier"].is_u64()).count();
    let carried = carried_over(review);
    let mut previous = json!({
        "commit": old["commit"],
        "score": old["score"],
        "verdict": old["verdict"],
        "reviewedAt": old["reviewedAt"],
        "kept": known.saturating_sub(carried),
        "gone": before.len().saturating_sub(known),
        "new": now.len() - known,
    });
    if carried > 0 {
        previous["carried"] = json!(carried);
    }
    previous
}

/// How many of a review's findings are ones of an earlier review that it did not check again.
pub fn carried_over(review: &Value) -> usize {
    review["drafts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|draft| draft["carriedOver"] == true)
        .count()
}

/// In a review after one of an earlier commit that read the branch: the drafts that are new (not
/// one of `earlier`'s findings, as [`recognise`] said before), are not a `bug`, and are on a file
/// that has not changed since that review (`changed`: every path that did) leave. That review read
/// that code and the author acted on what it said; a later one that raises a new risk or small
/// thing there each time makes a list that never ends. What the changes since bring about there is
/// no such thing: that review could not have said it, so a draft whose `cause` is a file that did
/// change stays, whatever its kind. A `bug` stays wherever it is, and so does a comment on no file.
///
/// A finding of that review which no draft was recognised as may be there in words and on a line of
/// its own. So as many drafts of a kind stay on a file as it has such findings of that kind: an
/// open risk must not leave the list for being said differently. The answer is how many left.
pub fn hold_back(drafts: &mut Vec<Value>, earlier: &[Value], changed: &[String]) -> usize {
    let did_change = |path: &str| changed.iter().any(|each| each == path);
    let named: Vec<u64> = drafts
        .iter()
        .filter_map(|draft| draft["earlier"].as_u64())
        .collect();
    let mut unanswered: Vec<&Value> = earlier
        .iter()
        .filter(|finding| finding["id"].as_u64().is_none_or(|id| !named.contains(&id)))
        .collect();
    let before = drafts.len();
    drafts.retain(|draft| {
        let Some(path) = spot(draft).1 else {
            return true;
        };
        if draft["severity"] == "bug"
            || draft["earlier"].is_u64()
            || did_change(&path)
            || draft["cause"].as_str().is_some_and(did_change)
        {
            return true;
        }
        let same = unanswered.iter().position(|finding| {
            finding["path"].as_str() == Some(path.as_str())
                && finding["severity"] == draft["severity"]
        });
        same.map(|at| unanswered.remove(at)).is_some()
    });
    before - drafts.len()
}

/// How heavy a comment is, the heaviest first: `bug`, `risk`, a small thing (any kind the reviewer
/// made up too), `unused`.
pub fn weight(comment: &Value) -> u8 {
    match comment["severity"].as_str() {
        Some("bug") => 0,
        Some("risk") => 1,
        Some("unused") => 3,
        _ => 2,
    }
}

/// A draft as a finding to remember (one the user discarded, in `dismissed`) or to check again: its
/// text, kind and place. The text of a draft on a file outside the diff, or on a line the diff does
/// not show, starts with its place (`bitbucket::review_drafts` wrote it there for Bitbucket, and
/// `place` says so); the finding has the place once, in `path` and `line`, so a review that keeps
/// it in the same words does not say the place twice.
fn dismissed_finding(draft: &Value) -> Value {
    let placed = draft["place"].is_object() || !draft["anchor"].is_object();
    let place = if placed {
        &draft["place"]
    } else {
        &draft["anchor"]
    };
    let path = place["path"].as_str();
    let line = path.and(place["line"].as_u64());
    let text = match draft["text"].as_str() {
        Some(text) if placed => json!(bare_text(text, path, line)),
        _ => draft["text"].clone(),
    };
    let mut finding = json!({"text": text});
    if draft["severity"].is_string() {
        finding["severity"] = draft["severity"].clone();
    }
    if let Some(path) = path {
        finding["path"] = json!(path);
        if let Some(line) = line {
            finding["line"] = json!(line);
        }
    }
    finding
}

/// The marks of the saved review that its drafts keep in the review that replaces it: one the user
/// posted (`posted`, `commentId`) or that somebody already said (`said`) stays so, for the draft
/// that is the same finding (`earlier`), so it is not offered again as new.
fn carry_marks(old: &Value, review: &mut Value) {
    let marked: Vec<&Value> = old["drafts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|draft| draft["posted"] == true || draft["said"].is_object())
        .collect();
    if marked.is_empty() {
        return;
    }
    for draft in review["drafts"].as_array_mut().into_iter().flatten() {
        let number = draft["earlier"].as_u64();
        if let Some(old) = marked
            .iter()
            .find(|old| number.is_some() && old["id"].as_u64() == number)
        {
            for field in ["posted", "commentId", "said"] {
                if !old[field].is_null() {
                    draft[field] = old[field].clone();
                }
            }
        }
    }
}

/// `text` without the place at its start (`path:line: ` or `path: `), when it has it there.
fn bare_text<'a>(text: &'a str, path: Option<&str>, line: Option<u64>) -> &'a str {
    let Some(path) = path else {
        return text;
    };
    let place = match line {
        Some(line) => format!("{path}:{line}: "),
        None => format!("{path}: "),
    };
    text.strip_prefix(place.as_str()).unwrap_or(text)
}

/// What a finding says, to compare it with another: its text without its place, with every run of
/// spaces and line breaks as one space (a review is told a finding on one line, and gives it back
/// so). A dismissed finding an older release saved still has the place in its text.
fn finding_words(finding: &Value) -> String {
    let path = finding["path"].as_str();
    bare_text(
        finding["text"].as_str().unwrap_or(""),
        path,
        path.and(finding["line"].as_u64()),
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
}

/// The newest [`MAX_DISMISSED`] of these, one said twice of the same file kept once (its newest).
fn newest_dismissed(all: Vec<Value>) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<Value> = all
        .into_iter()
        .rev()
        .filter(|each| seen.insert(finding_spot(each)))
        .take(MAX_DISMISSED)
        .collect();
    kept.reverse();
    kept
}

/// Whether a saved review is one the agent could not make that is old enough to try the agent
/// again: it read the diff alone in place of the agent (`fallback`), it was not asked of a team of
/// the user's (the reviews the app starts by itself never take one), and it was saved
/// [`AGENT_AGAIN_AFTER`] before `now` or earlier. One whose time cannot be read is old. A review of
/// the diff alone that the user asked for has no `fallback` and stands.
fn agent_again(review: &Value, now: i64) -> bool {
    if !review["fallback"].is_string() || !review["team"].is_null() {
        return false;
    }
    let tries = review["agentTries"].as_u64().unwrap_or(1).clamp(1, 16);
    let wait = AGENT_AGAIN_AFTER
        .saturating_mul(1u32 << (tries - 1))
        .min(AGENT_AGAIN_MOST);
    let after = i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
    review["reviewedAt"]
        .as_str()
        .and_then(crate::time::millis_from_iso)
        .is_none_or(|at| now.saturating_sub(at) >= after)
}

/// A review at its start: the first thing it waits for is the pull request.
fn reviewing(source: &'static str, agent: Option<&str>, now: &str, automatic: bool) -> Live {
    Live::Reviewing(Reviewing {
        source,
        agent: agent.map(str::to_owned),
        team: None,
        since: now.to_owned(),
        automatic,
        started: Instant::now(),
        stage: Stage::PullRequest,
        stage_since: now.to_owned(),
        diff_stats: None,
        received: None,
        heard: None,
        told: None,
        reviewers: None,
        waiting: None,
    })
}

/// How many reviews wait that were queued before the one numbered `seq`.
fn ahead_of(live: &HashMap<String, Live>, seq: u64) -> usize {
    live.values()
        .filter(|each| matches!(each, Live::Queued { seq: other, .. } if *other < seq))
        .count()
}

/// How many drafts of each severity a review has: bug, risk, nit and unused. Any other severity
/// the reviewer made up counts as a nit.
fn counts(drafts: &[Value]) -> (u64, u64, u64, u64) {
    let mut found = (0, 0, 0, 0);
    for draft in drafts {
        match draft["severity"].as_str() {
            Some("bug") => found.0 += 1,
            Some("risk") => found.1 += 1,
            Some("unused") => found.3 += 1,
            _ => found.2 += 1,
        }
    }
    found
}

/// The review's number from 0 to 100, "how ready is this to merge", and the verdict that follows
/// from it, worked out from the comments alone, so the same findings always give the same number
/// and verdict. The worst kind of comment sets the band and the number of comments moves it only
/// inside that band, so a thorough review of a large change, which finds more, cannot take it lower
/// than its worst finding says:
///
/// * a bug: [`BUG_CEILING`], less 10 for each further bug, 2 for each risk and 1 for each small
///   thing, never below [`BUG_FLOOR`];
/// * a risk and no bug: [`RISK_CEILING`], less [`RISK_STEP`] for each further risk and 1 for each
///   small thing, never below [`RISK_FLOOR`];
/// * neither: 100, less 2 for each small thing, never below [`READY_FROM`].
///
/// Unused code never lowers it. A number the reviewer wrote is not read: for the same findings it
/// was a different number from one run to the next, and so was the verdict.
///
/// `ready`: [`READY_FROM`] or more and no bug, which one or two risks with few small things still
/// are. `blocked`: below [`BLOCKED_BELOW`], which takes several bugs, or a bug with many other
/// findings. `changes`: the rest.
pub fn judge(drafts: &[Value]) -> (u64, &'static str) {
    let (bugs, risks, nits, _) = counts(drafts);
    let score = if bugs > 0 {
        BUG_CEILING
            .saturating_sub((bugs - 1).saturating_mul(10))
            .saturating_sub(risks.saturating_mul(2))
            .saturating_sub(nits)
            .max(BUG_FLOOR)
    } else if risks > 0 {
        RISK_CEILING
            .saturating_sub((risks - 1).saturating_mul(RISK_STEP))
            .saturating_sub(nits)
            .max(RISK_FLOOR)
    } else {
        100u64
            .saturating_sub(nits.saturating_mul(2))
            .max(READY_FROM)
    };
    let verdict = if score < BLOCKED_BELOW {
        "blocked"
    } else if score >= READY_FROM && bugs == 0 {
        "ready"
    } else {
        "changes"
    };
    (score, verdict)
}

/// Who reviewed: `source` is `agent` (a checkout of the branch) or `model` (the diff alone),
/// `agent` names the agent file whose instructions the reviewer followed, when there was one (for
/// a review of the user's team, the auditor's), `fallback` says why the diff alone was read when
/// the agent was to review, `audit` how the agent's reviewers and auditor went, for a review of the
/// agent, and `team` the user's team the review was asked of, when it was (`id`, `name`, `agents`,
/// `unavailable`, `color`, `icon`).
#[derive(Clone, Copy, Debug)]
pub struct By<'a> {
    pub source: &'a str,
    pub agent: Option<&'a str>,
    pub fallback: Option<&'a str>,
    pub audit: Option<Audit>,
    pub team: Option<&'a Value>,
}

/// How the agent's reviewers and auditor went: how many reviewers read the pull request, and
/// whether the auditor checked their reports (false: it could not finish, and they were merged as
/// they were; none: no auditor ran, because every reviewer reported and none found anything to
/// check). `cut_short`: the auditor checked them but was stopped before it was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Audit {
    pub reviewers: u64,
    pub audited: Option<bool>,
    pub cut_short: bool,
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
    let (score, verdict) = judge(&list);
    let (bugs, risks, nits, unused) = counts(&list);
    let mut record = json!({
        "projectKey": repo.project_key,
        "slug": repo.slug,
        "id": id,
        "commit": pull_request["fromRef"]["latestCommit"],
        "title": pull_request["title"],
        "source": by.source,
        "agent": by.agent,
        "score": score,
        "verdict": verdict,
        "counts": {"bug": bugs, "risk": risks, "nit": nits, "unused": unused},
        "summary": drafts["summary"],
        "drafts": list,
        "merge": merge,
        "reviewedAt": now,
    });
    if let Some(fallback) = by.fallback {
        record["fallback"] = json!(fallback);
    }
    if let Some(audit) = by.audit {
        record["reviewers"] = json!(audit.reviewers);
        if let Some(audited) = audit.audited {
            record["audited"] = json!(audited);
        }
        if audit.cut_short {
            record["auditCutShort"] = json!(true);
        }
    }
    if let Some(team) = by.team {
        record["team"] = team.clone();
    }
    record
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
                fallback: None,
                audit: None,
                team: None,
            },
            Some(json!({"canMerge":true,"conflicted":false,"vetoes":[]})),
            at,
        )
    }

    #[test]
    fn the_number_is_worked_out_from_the_comments_and_the_same_comments_give_the_same_number() {
        let nit = json!({"text":"x","severity":"nit"});
        let risk = json!({"text":"x","severity":"risk"});
        let bug = json!({"text":"x","severity":"bug"});
        let unused = json!({"text":"x","severity":"unused"});
        let times = |draft: &Value, n: usize| vec![draft.clone(); n];
        assert_eq!(judge(&[]), (100, "ready"));
        assert_eq!(judge(&[nit.clone()]), (98, "ready"));
        // Small things alone never bring it below 80.
        assert_eq!(judge(&times(&nit, 15)), (80, "ready"));
        // A risk lowers it without turning the verdict by itself: one or two are still ready, so
        // a finding called a risk in one review and a small thing in the next does not flip it.
        // From the third they ask for a fix first, and risks alone never block, however many a
        // thorough review found.
        assert_eq!(judge(&[risk.clone()]), (88, "ready"));
        assert_eq!(judge(&[risk.clone(), nit.clone()]), (87, "ready"));
        assert_eq!(judge(&times(&risk, 2)), (83, "ready"));
        let mut two_and_small_things = times(&risk, 2);
        two_and_small_things.extend(times(&nit, 4));
        assert_eq!(judge(&two_and_small_things), (79, "changes"));
        assert_eq!(judge(&times(&risk, 3)), (78, "changes"));
        assert_eq!(judge(&times(&risk, 6)), (63, "changes"));
        assert_eq!(judge(&times(&risk, 9)), (60, "changes"));
        assert_eq!(judge(&times(&risk, 30)), (60, "changes"));
        // A bug caps it; one bug does not block, several do.
        assert_eq!(judge(&[bug.clone()]), (60, "changes"));
        assert_eq!(judge(&[bug.clone(), risk.clone()]), (58, "changes"));
        assert_eq!(judge(&times(&bug, 2)), (50, "changes"));
        assert_eq!(judge(&times(&bug, 3)), (40, "blocked"));
        let mut one_and_many_risks = times(&risk, 6);
        one_and_many_risks.push(bug.clone());
        assert_eq!(judge(&one_and_many_risks), (48, "blocked"));
        // Past a few bugs, more of them do not take it lower.
        assert_eq!(judge(&times(&bug, 5)), (20, "blocked"));
        assert_eq!(judge(&times(&bug, 40)), (20, "blocked"));
        // Unused code is not subtracted.
        assert_eq!(
            judge(&[unused.clone(), unused.clone(), risk.clone()]),
            (88, "ready")
        );
        assert_eq!(judge(&[nit.clone(), unused.clone()]), (98, "ready"));
        // The order of the comments does not matter, and a number the reviewer wrote is not read.
        assert_eq!(
            judge(&[nit.clone(), bug.clone(), risk.clone()]),
            judge(&[risk.clone(), nit.clone(), bug.clone()])
        );
        let said_95 = record(
            &repo(),
            7,
            &json!({"fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"S","score":95,"drafts":[risk.clone()]}),
            By {
                source: "agent",
                agent: None,
                fallback: None,
                audit: None,
                team: None,
            },
            None,
            "t",
        );
        assert_eq!(said_95["score"], 88);
        assert_eq!(said_95["verdict"], "ready");
        assert_eq!(counts(&[nit, unused]), (0, 0, 1, 1));
    }

    #[test]
    fn a_saved_review_counts_unused_code_apart() {
        let saved = record(
            &repo(),
            7,
            &json!({"title":"T","fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"Fine.","score":90,"drafts":[{"text":"unused fn","severity":"unused"},{"text":"rename","severity":"nit"}]}),
            By {
                source: "agent",
                agent: None,
                fallback: None,
                audit: None,
                team: None,
            },
            None,
            "2026-11-13T09:00:00Z",
        );
        assert_eq!(
            saved["counts"],
            json!({"bug":0,"risk":0,"nit":1,"unused":1})
        );
    }

    #[test]
    fn while_the_line_rests_no_automatic_review_starts_and_each_waiting_one_says_until_when() {
        let reviews = Reviews::at(Path::new("unused.json"));
        assert!(reviews.queue("PRJ/app/1", "t"));
        let now = Instant::now();
        let millis = 1_800_000_000_000;
        reviews.rest_at(Duration::from_secs(1800), now, millis);
        assert_eq!(
            reviews.claim("PRJ/app/1", "agent", None, "t", 1),
            Claim::Wait
        );
        let until = crate::time::iso_from_millis(millis + 1_800_000);
        assert_eq!(reviews.view("PRJ/app/1")["restUntil"], until);
        assert_eq!(reviews.queued()[0]["restUntil"], until);
        // A shorter wait asked later does not end the rest sooner.
        reviews.rest_at(Duration::from_secs(90), now, millis);
        assert_eq!(reviews.view("PRJ/app/1")["restUntil"], until);
        assert_eq!(
            reviews.resting_at(now + Duration::from_secs(600)),
            Some(Duration::from_secs(1200))
        );
        // Once it has passed, the line goes on and the waiting review starts.
        assert_eq!(reviews.resting_at(now + Duration::from_secs(1801)), None);
        assert!(reviews.view("PRJ/app/1").get("restUntil").is_none());
        assert_eq!(
            reviews.claim("PRJ/app/1", "agent", None, "t", 1),
            Claim::Started
        );
        // A review the user asks for is not held: it starts at once.
        reviews.rest(Duration::from_secs(1800));
        assert!(reviews.start("PRJ/app/2", "agent", None, "t").is_ok());
    }

    #[test]
    fn a_finished_review_is_saved_with_numbered_drafts_and_shown_as_done() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        assert_eq!(key, "PRJ/app/7");
        assert_eq!(reviews.view(&key)["state"], "none");
        assert!(reviews.wants(&key, Some("abc"), 0));

        assert!(reviews.queue(&key, "t0"));
        assert!(!reviews.queue(&key, "t0"), "one place in the line");
        assert!(!reviews.wants(&key, Some("abc"), 0));
        assert_eq!(reviews.view(&key)["state"], "queued");
        assert_eq!(
            reviews.claim(&key, "model", Some("code-reviewer"), "t1", 3),
            Claim::Started
        );
        assert_eq!(
            reviews.claim(&key, "model", None, "t1", 3),
            Claim::Gone,
            "claimed once"
        );
        let running = reviews.view(&key);
        assert_eq!(running["state"], "reviewing");
        assert_eq!(running["agent"], "code-reviewer");
        assert!(reviews.start(&key, "agent", None, "t1").is_err());

        reviews
            .finish(&key, review("abc", "2026-11-13T09:00:00Z"))
            .unwrap();
        let done = reviews.view(&key);
        assert_eq!(done["state"], "done");
        // A risk and a small thing: worked out from them, whatever number the reviewer wrote.
        assert_eq!(done["review"]["score"], 87);
        assert_eq!(done["review"]["verdict"], "ready");
        assert_eq!(
            done["review"]["counts"],
            json!({"bug":0,"risk":1,"nit":1,"unused":0})
        );
        assert_eq!(done["review"]["drafts"][0]["id"], 1);
        assert_eq!(done["review"]["drafts"][1]["id"], 2);
        assert_eq!(done["review"]["merge"]["canMerge"], true);
        // The same commit is not reviewed again by itself; a new commit is.
        assert!(!reviews.wants(&key, Some("abc"), 0));
        assert!(reviews.wants(&key, Some("def"), 0));
        assert!(!reviews.wants(&key, None, 0));
        // A review of the agent's stands at its commit however old it is.
        assert!(!reviews.wants(&key, Some("abc"), i64::MAX));
        assert_eq!(reviews.views().len(), 1);
    }

    #[test]
    fn a_review_the_agent_could_not_make_is_tried_again_at_its_commit_after_a_while() {
        let saved_at = "2026-12-01T00:00:00Z";
        let then = crate::time::millis_from_iso(saved_at).unwrap();
        let hours = |n: i64| then + n * 60 * 60 * 1000;
        let team = json!({"id":"t-1","name":"Acme reviewers"});
        let made = |fallback: Option<&str>, team: Option<&Value>| {
            let dir = tempfile::tempdir().unwrap();
            let reviews = Reviews::at(&dir.path().join(FILE_NAME));
            let saved = record(
                &repo(),
                7,
                &json!({"fromRef":{"latestCommit":"abc"}}),
                json!({"summary":"S","drafts":[]}),
                By {
                    source: "model",
                    agent: None,
                    fallback,
                    audit: None,
                    team,
                },
                None,
                saved_at,
            );
            reviews.finish("PRJ/app/7", saved).unwrap();
            (dir, reviews)
        };
        // The agent could not read the branch: the diff was read alone instead.
        let (_dir, fell_back) = made(Some("git fetch failed"), None);
        assert!(!fell_back.wants("PRJ/app/7", Some("abc"), hours(11)));
        assert!(fell_back.wants("PRJ/app/7", Some("abc"), hours(12)));
        assert!(fell_back.wants("PRJ/app/7", Some("def"), hours(1)));
        // It fell back again at the same commit: each try waits twice as long, four days at most.
        let fall_again = |reviews: &Reviews| {
            let saved = record(
                &repo(),
                7,
                &json!({"fromRef":{"latestCommit":"abc"}}),
                json!({"summary":"S","drafts":[]}),
                By {
                    source: "model",
                    agent: None,
                    fallback: Some("git fetch failed"),
                    audit: None,
                    team: None,
                },
                None,
                saved_at,
            );
            reviews.finish("PRJ/app/7", saved).unwrap();
        };
        fall_again(&fell_back);
        assert_eq!(fell_back.stored("PRJ/app/7").unwrap()["agentTries"], 2);
        assert!(!fell_back.wants("PRJ/app/7", Some("abc"), hours(23)));
        assert!(fell_back.wants("PRJ/app/7", Some("abc"), hours(24)));
        for _ in 0..4 {
            fall_again(&fell_back);
        }
        assert_eq!(fell_back.stored("PRJ/app/7").unwrap()["agentTries"], 6);
        assert!(!fell_back.wants("PRJ/app/7", Some("abc"), hours(95)));
        assert!(fell_back.wants("PRJ/app/7", Some("abc"), hours(96)));
        // A new commit starts the count again.
        let mut moved = record(
            &repo(),
            7,
            &json!({"fromRef":{"latestCommit":"def"}}),
            json!({"summary":"S","drafts":[]}),
            By {
                source: "model",
                agent: None,
                fallback: Some("git fetch failed"),
                audit: None,
                team: None,
            },
            None,
            saved_at,
        );
        moved = fell_back.finish("PRJ/app/7", moved).unwrap();
        assert!(moved.get("agentTries").is_none(), "{moved}");
        // A review of the diff alone that the user asked for stands.
        let (_dir, asked) = made(None, None);
        assert!(!asked.wants("PRJ/app/7", Some("abc"), hours(100)));
        // So does one a team of the user's was asked for: the app's own reviews never take a team.
        let (_dir, of_team) = made(Some("git fetch failed"), Some(&team));
        assert!(!of_team.wants("PRJ/app/7", Some("abc"), hours(100)));
    }

    #[test]
    fn the_findings_of_the_last_review_are_there_to_check_again() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        assert!(reviews.earlier(&key, Some("abc")).is_none());
        reviews.finish(&key, review("abc", "t")).unwrap();
        let findings = vec![
            json!({"id":1,"text":"rename","severity":"nit"}),
            json!({"id":2,"text":"check","severity":"risk"}),
        ];
        let same = reviews.earlier(&key, Some("abc")).unwrap();
        assert_eq!(
            same,
            Earlier {
                commit: "abc".to_owned(),
                same_commit: true,
                read_branch: false,
                team: None,
                unread: Unread::default(),
                findings: findings.clone(),
            }
        );
        // A later commit is told them too, as the findings of the commit they were made at: the
        // author has usually acted on them, and the review says what became of each.
        let later = reviews.earlier(&key, Some("def")).unwrap();
        assert!(!later.same_commit);
        assert_eq!(later.commit, "abc");
        assert_eq!(later.findings, findings);
        // No commit to compare is none.
        assert!(reviews.earlier(&key, None).is_none());
        // Only a review that read the branch is followed up, by the same readers, at a later
        // commit: one that read the diff alone has not read the code around the change.
        assert!(!later.followed_up_by(None));
        let of_branch = Earlier {
            read_branch: true,
            ..later.clone()
        };
        assert!(of_branch.followed_up_by(None));
        assert!(!of_branch.followed_up_by(Some("team-1")));
        let of_team = Earlier {
            team: Some("team-1".to_owned()),
            ..of_branch.clone()
        };
        assert!(of_team.followed_up_by(Some("team-1")));
        assert!(!of_team.followed_up_by(None));
        // It is followed up with the files it may not have read when it names them all, and not
        // when nobody knows what it left out.
        let partly = |unread: Unread| Earlier {
            unread,
            ..of_branch.clone()
        };
        assert!(partly(Unread {
            files: vec!["a.rs".to_owned()],
            count: Some(1),
            why: Vec::new(),
        })
        .followed_up_by(None));
        assert!(!partly(Unread {
            count: None,
            ..Unread::default()
        })
        .followed_up_by(None));
        assert!(!Earlier {
            same_commit: true,
            ..of_branch
        }
        .followed_up_by(None));

        // A draft on a file outside the diff has its place at the start of its text: the finding
        // has it once, in its place. Words the user dismissed are not told to keep, also from an
        // older release that kept the place in the dismissed text.
        let mut placed = review("abc", "t");
        placed["drafts"] = json!([
            {"id":1,"text":"src/x.rs:4: leaks the handle","severity":"risk","place":{"path":"src/x.rs","line":4}},
            {"id":2,"text":"src/y.rs: no test","severity":"nit","place":{"path":"src/y.rs"}},
            {"id":3,"text":"src/z.rs:9: dead branch","severity":"risk","place":{"path":"src/z.rs","line":9}},
            {"id":4,"text":"rename","severity":"nit"}
        ]);
        placed["dismissed"] = json!([
            {"text":"src/z.rs:9: dead branch","severity":"risk","path":"src/z.rs","line":9},
            {"text":"rename","severity":"nit"}
        ]);
        reviews.finish(&key, placed).unwrap();
        assert_eq!(
            reviews.earlier(&key, Some("abc")).unwrap().findings,
            [
                json!({"id":1,"text":"leaks the handle","severity":"risk","path":"src/x.rs","line":4,"outside":true}),
                json!({"id":2,"text":"no test","severity":"nit","path":"src/y.rs","outside":true})
            ]
        );
        // The team a review was asked of is told by its id.
        let mut of_team = review("abc", "t");
        of_team["source"] = json!("agent");
        of_team["team"] = json!({"id":"team-1","name":"Backend"});
        reviews.finish(&key, of_team).unwrap();
        let earlier = reviews.earlier(&key, Some("def")).unwrap();
        assert!(earlier.read_branch);
        assert_eq!(earlier.team.as_deref(), Some("team-1"));
    }

    #[test]
    fn a_review_that_replaces_one_keeps_what_was_posted_and_said_and_says_what_became_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        let first = reviews.finish(&key, review("abc", "t")).unwrap();
        assert!(first["previous"].is_null(), "{first}");
        reviews.mark_posted(&key, 2, Some(501), None).unwrap();
        // The same findings again, in the same words: the posted one is still posted.
        let again = reviews.finish(&key, review("abc", "u")).unwrap();
        assert!(again["drafts"][0]["posted"].is_null(), "{again}");
        assert_eq!(again["drafts"][1]["posted"], true);
        assert_eq!(again["drafts"][1]["commentId"], 501);
        assert_eq!(
            again["previous"],
            json!({"commit":"abc","score":87,"verdict":"ready","reviewedAt":"t","kept":2,"gone":0,"new":0})
        );
        // A later commit that still has the finding: it is on Bitbucket already, so it is not
        // offered again. Its line may have moved, and its words may be broken over lines.
        let mut later = review("def", "v");
        later["drafts"] = json!([
            {"id":1,"text":"check","severity":"risk","anchor":{"path":"src/a.rs","line":40}},
            {"id":2,"text":"no  test\nfor this","severity":"nit"}
        ]);
        let mut before = review("abc", "u2");
        before["drafts"] = json!([
            {"id":1,"text":"rename","severity":"nit"},
            {"id":2,"text":"check","severity":"risk","anchor":{"path":"src/a.rs","line":12},"posted":true,"commentId":501},
            {"id":3,"text":"no test for this","severity":"nit","said":{"commentId":7}}
        ]);
        reviews.finish(&key, before).unwrap();
        let moved = reviews.finish(&key, later).unwrap();
        assert_eq!(moved["drafts"][0]["posted"], true, "{moved}");
        assert_eq!(moved["drafts"][0]["commentId"], 501);
        assert_eq!(moved["drafts"][1]["said"]["commentId"], 7);
        // Two of the three are still found, "rename" is gone, and nothing is new.
        assert_eq!(moved["previous"]["commit"], "abc");
        assert_eq!(moved["previous"]["reviewedAt"], "u2");
        assert_eq!(moved["previous"]["kept"], 2);
        assert_eq!(moved["previous"]["gone"], 1);
        assert_eq!(moved["previous"]["new"], 0);
        // The same words on another file are another finding: nothing is carried to it.
        let mut elsewhere = review("ghi", "w");
        elsewhere["drafts"] = json!([
            {"id":1,"text":"check","severity":"risk","anchor":{"path":"src/b.rs","line":40}}
        ]);
        let elsewhere = reviews.finish(&key, elsewhere).unwrap();
        assert!(elsewhere["drafts"][0]["posted"].is_null(), "{elsewhere}");
        assert_eq!(elsewhere["previous"]["kept"], 0);
        assert_eq!(elsewhere["previous"]["gone"], 2);
        assert_eq!(elsewhere["previous"]["new"], 1);
    }

    /// What a review after a fix keeps of `drafts`: how many it held back, and of each that stayed
    /// its text and the number of the earlier finding it is.
    fn followed_up(
        mut drafts: Vec<Value>,
        earlier: &[Value],
        changed: &[&str],
    ) -> (usize, Vec<(String, Option<u64>)>) {
        let changed: Vec<String> = changed.iter().map(|path| (*path).to_owned()).collect();
        recognise(&mut drafts, earlier, &|path| {
            !changed.iter().any(|each| each == path)
        });
        let held = hold_back(&mut drafts, earlier, &changed);
        let left = drafts
            .iter()
            .map(|draft| {
                (
                    draft["text"].as_str().unwrap().to_owned(),
                    draft["earlier"].as_u64(),
                )
            })
            .collect();
        (held, left)
    }

    #[test]
    fn a_finding_of_the_last_review_is_known_by_its_number_its_words_or_its_line() {
        let earlier = [
            json!({"id":1,"text":"check","severity":"risk","path":"src/a.rs","line":12}),
            json!({"id":2,"text":"may be empty","severity":"risk","path":"src/a.rs","line":30}),
            json!({"id":4,"text":"leaks","severity":"risk","path":"src/b.rs","line":7}),
            json!({"id":5,"text":"check","severity":"risk","path":"src/a.rs","line":50}),
        ];
        let on = |text: &str, path: &str, line: u64, number: Value| {
            let mut draft =
                json!({"text":text,"severity":"risk","anchor":{"path":path,"line":line}});
            if !number.is_null() {
                draft["earlier"] = number;
            }
            draft
        };
        let known = |drafts: Vec<Value>, unchanged: bool| -> Vec<Option<u64>> {
            let mut drafts = drafts;
            recognise(&mut drafts, &earlier, &|_| unchanged);
            // Said again with nothing known of the files, the numbers stay as they are.
            let first = drafts.clone();
            recognise(&mut drafts, &earlier, &|_| false);
            assert_eq!(drafts, first);
            drafts
                .iter()
                .map(|draft| draft["earlier"].as_u64())
                .collect()
        };
        // By the number, in any words and on any line of the file.
        assert_eq!(
            known(
                vec![on("the list can be empty", "src/a.rs", 33, json!(2))],
                false
            ),
            [Some(2)]
        );
        // By the words, when the reviewer gave no number or a wrong one; of two in the same words
        // each is the one on its own line.
        assert_eq!(
            known(
                vec![
                    on("check", "src/a.rs", 50, Value::Null),
                    on("check", "src/a.rs", 13, json!(4)),
                ],
                false
            ),
            [Some(5), Some(1)]
        );
        // By the number on another file, only when the finding's own file changed since (its code
        // may have moved), and only for the same kind.
        let elsewhere = || on("still leaks here", "src/c.rs", 3, json!(4));
        assert_eq!(known(vec![elsewhere()], false), [Some(4)]);
        assert_eq!(known(vec![elsewhere()], true), [None]);
        let mut graver = elsewhere();
        graver["severity"] = json!("bug");
        assert_eq!(known(vec![graver], false), [None]);
        // By the number and the words on any file, also where nothing changed: a path the last
        // review had wrong is corrected.
        let corrected = || on("leaks", "src/c.rs", 3, json!(4));
        assert_eq!(known(vec![corrected()], true), [Some(4)]);
        assert_eq!(known(vec![corrected()], false), [Some(4)]);
        // By the line, only where the code did not change since, and only for the same kind.
        let reworded = || vec![on("the handle stays open", "src/b.rs", 7, Value::Null)];
        assert_eq!(known(reworded(), true), [Some(4)]);
        assert_eq!(known(reworded(), false), [None]);
        let mut bug = reworded();
        bug[0]["severity"] = json!("bug");
        assert_eq!(known(bug, true), [None]);
        // A number of no finding, one of an unchanged other file and one given twice are not
        // believed.
        assert_eq!(
            known(
                vec![
                    on("a", "src/a.rs", 1, json!(3)),
                    on("b", "src/a.rs", 2, json!(4)),
                    on("c", "src/a.rs", 3, json!(2)),
                    on("d", "src/a.rs", 4, json!(2)),
                ],
                true
            ),
            [None, None, Some(2), None]
        );
    }

    #[test]
    fn an_open_risk_does_not_leave_the_review_after_a_fix_for_being_said_differently() {
        let earlier = [
            json!({"id":1,"text":"may be empty","severity":"risk","path":"src/old.rs","line":9}),
            json!({"id":2,"text":"rename","severity":"nit","path":"src/old.rs","line":40}),
        ];
        let on = |text: &str, severity: &str, line: u64| json!({"text":text,"severity":severity,"anchor":{"path":"src/old.rs","line":line}});
        // In other words, on another line and with no number: nothing says it is the same finding,
        // and it still stays, because that file has a risk nobody answered. What is new beyond the
        // file's findings of a kind leaves.
        let drafts = vec![
            on("a comment is wrong", "nit", 3),
            on("a name is unclear", "nit", 4),
            on("nothing guards the empty list", "risk", 11),
        ];
        assert_eq!(
            followed_up(drafts, &earlier, &["src/fixed.rs"]),
            (
                1,
                vec![
                    ("a comment is wrong".to_owned(), None),
                    ("nothing guards the empty list".to_owned(), None)
                ]
            )
        );
        // With its number it is the earlier finding, and there is no room for another.
        let mut drafts = vec![
            on("nothing guards the empty list", "risk", 11),
            on("a second risk", "risk", 60),
            on("rename", "nit", 40),
        ];
        drafts[0]["earlier"] = json!(1);
        assert_eq!(
            followed_up(drafts, &earlier, &["src/fixed.rs"]),
            (
                1,
                vec![
                    ("nothing guards the empty list".to_owned(), Some(1)),
                    ("rename".to_owned(), Some(2))
                ]
            )
        );
        // A small thing does not take the place of a risk nobody answered: it is new.
        assert_eq!(
            followed_up(
                vec![on("a name is unclear", "nit", 9)],
                &earlier[..1],
                &["src/fixed.rs"]
            )
            .0,
            1
        );
        // A finding of another file keeps nothing here.
        assert_eq!(
            followed_up(
                vec![json!({"text":"x","severity":"risk","anchor":{"path":"src/far.rs","line":1}})],
                &earlier,
                &["src/fixed.rs"]
            )
            .0,
            1
        );
    }

    #[test]
    fn a_reworded_finding_is_still_found_and_keeps_its_marks() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t")).unwrap();
        reviews.mark_posted(&key, 2, Some(501), None).unwrap();
        let mut later = review("def", "u");
        later["drafts"] = json!([
            {"id":1,"text":"nobody checks this","severity":"risk","earlier":2},
            {"id":2,"text":"something else","severity":"nit","earlier":9}
        ]);
        let later = reviews.finish(&key, later).unwrap();
        assert_eq!(later["drafts"][0]["posted"], true, "{later}");
        assert_eq!(later["drafts"][0]["commentId"], 501);
        assert_eq!(later["drafts"][0]["earlier"], 2);
        assert!(later["drafts"][1].get("earlier").is_none(), "{later}");
        assert_eq!(
            [
                &later["previous"]["kept"],
                &later["previous"]["gone"],
                &later["previous"]["new"]
            ],
            [&json!(1), &json!(1), &json!(1)]
        );
        // The user discarded the finding while the next review ran: its number means nothing now.
        reviews.discard(&key, &[1], false, None).unwrap();
        let mut last = review("ghi", "v");
        last["drafts"] = json!([{"id":1,"text":"still unchecked","severity":"risk","earlier":1}]);
        let last = reviews.finish(&key, last).unwrap();
        assert!(last["drafts"][0].get("earlier").is_none(), "{last}");
        // A first review has no finding to name.
        let other = "PRJ/app/8";
        let mut first = review("abc", "t");
        first["drafts"][0]["earlier"] = json!(1);
        let first = reviews.finish(other, first).unwrap();
        assert!(first["drafts"][0].get("earlier").is_none(), "{first}");
    }

    #[test]
    fn a_review_after_a_fix_leaves_out_what_is_new_and_small_in_code_that_did_not_change() {
        let earlier = vec![
            json!({"id":1,"text":"check","severity":"risk","path":"src/a.rs","line":12}),
            json!({"id":2,"text":"whole change is large","severity":"nit"}),
        ];
        let changed = vec!["src/fixed.rs".to_owned()];
        let mut drafts = vec![
            // One of the last review's findings, still there on a line that moved: it stays.
            json!({"text":"check","severity":"risk","anchor":{"path":"src/a.rs","line":14}}),
            // New, in a file that changed since: it stays.
            json!({"text":"off by one","severity":"risk","anchor":{"path":"src/fixed.rs","line":3}}),
            // New and not a bug, in files that did not change: they leave.
            json!({"text":"may be empty","severity":"risk","anchor":{"path":"src/old.rs","line":9}}),
            json!({"text":"rename","severity":"nit","anchor":{"path":"src/a.rs","line":2}}),
            json!({"text":"src/far.rs:5: never called","severity":"unused","place":{"path":"src/far.rs","line":5}}),
            // A bug stays wherever it is, and so does a comment on no file.
            json!({"text":"panics on an empty list","severity":"bug","anchor":{"path":"src/old.rs","line":20}}),
            json!({"text":"no test at all","severity":"risk"}),
        ];
        recognise(&mut drafts, &earlier, &|path| path != "src/fixed.rs");
        assert_eq!(hold_back(&mut drafts, &earlier, &changed), 3);
        let texts: Vec<&str> = drafts
            .iter()
            .map(|draft| draft["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            texts,
            [
                "check",
                "off by one",
                "panics on an empty list",
                "no test at all"
            ]
        );
        // Nothing to leave out a second time.
        assert_eq!(hold_back(&mut drafts, &earlier, &changed), 0);
    }

    #[test]
    fn a_review_after_a_fix_keeps_what_the_fix_brings_about_in_code_that_did_not_change() {
        let changed = vec!["src/fixed.rs".to_owned()];
        let on = |severity: &str, cause: Value| {
            let mut draft = json!({"text":severity,"severity":severity,"anchor":{"path":"src/caller.rs","line":9}});
            if !cause.is_null() {
                draft["cause"] = cause;
            }
            draft
        };
        let mut drafts = vec![
            // The fix brings it about: it stays, whatever its kind.
            on("risk", json!("src/fixed.rs")),
            on("nit", json!("src/fixed.rs")),
            json!({"text":"src/far.rs:5: its last caller went","severity":"unused","place":{"path":"src/far.rs","line":5},"cause":"src/fixed.rs"}),
            // The file named did not change since, or it is the finding's own, or none is named.
            on("risk", json!("src/other.rs")),
            on("risk", json!("src/caller.rs")),
            on("risk", Value::Null),
        ];
        assert_eq!(hold_back(&mut drafts, &[], &changed), 3);
        assert!(
            drafts.len() == 3 && drafts.iter().all(|draft| draft["cause"] == "src/fixed.rs"),
            "{drafts:?}"
        );
    }

    #[test]
    fn a_draft_number_is_of_one_review_only() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t1")).unwrap();
        // The window still showed the review saved at "t0": its numbers are other findings.
        reviews.mark_posted(&key, 2, Some(501), Some("t0")).unwrap();
        reviews.discard(&key, &[1], true, Some("t0")).unwrap();
        let stored = reviews.stored(&key).unwrap();
        assert_eq!(stored["drafts"].as_array().unwrap().len(), 2);
        assert!(stored["drafts"][1]["posted"].is_null(), "{stored}");
        assert!(reviews.dismissed(&key).is_empty());
        // Named as the review that is saved, they do what they say.
        reviews.mark_posted(&key, 2, Some(501), Some("t1")).unwrap();
        reviews.discard(&key, &[1], true, Some("t1")).unwrap();
        let stored = reviews.stored(&key).unwrap();
        assert_eq!(stored["drafts"].as_array().unwrap().len(), 1);
        assert_eq!(stored["drafts"][0]["posted"], true);
        assert_eq!(reviews.dismissed(&key).len(), 1);
    }

    #[test]
    fn a_draft_posted_while_a_new_review_was_saved_is_marked_where_it_is_carried_on() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t1")).unwrap();
        // The next review has the two findings in the other order, and one of its own.
        let mut next = review("abc", "t2");
        next["drafts"] = json!([
            {"id":1,"text":"new here","severity":"bug"},
            {"id":2,"text":"check","severity":"risk"},
            {"id":3,"text":"rename","severity":"nit"},
        ]);
        reviews.finish(&key, next).unwrap();
        // The window was still posting the drafts of the first one, whose number 2 is "check" and
        // whose number 1 is "rename".
        reviews.mark_posted(&key, 1, Some(501), Some("t1")).unwrap();
        let stored = reviews.stored(&key).unwrap();
        let posted: Vec<_> = stored["drafts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|draft| draft["posted"] == true)
            .map(|draft| (draft["text"].clone(), draft["commentId"].clone()))
            .collect();
        assert_eq!(posted, [(json!("rename"), json!(501))]);
    }

    #[test]
    fn a_finding_dismissed_at_a_commit_does_not_come_back_at_that_commit() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t1")).unwrap();
        reviews.discard(&key, &[2], true, None).unwrap();
        // The reviewer says it again at the same commit, its words broken over two lines: it is
        // left out, and the number is the one of what is left.
        let mut again = review("abc", "t2");
        again["drafts"][1]["text"] = json!("check\n");
        let again = reviews.finish(&key, again).unwrap();
        let texts: Vec<&str> = again["drafts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|draft| draft["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, ["rename"]);
        assert_eq!(again["score"], 98);
        assert_eq!(again["verdict"], "ready");
        assert_eq!(
            again["counts"],
            json!({"bug":0,"risk":0,"nit":1,"unused":0})
        );
        // At a later commit the code may have changed: the reviewer is told not to raise it, but
        // one it does raise is shown.
        let later = reviews.finish(&key, review("def", "t3")).unwrap();
        assert_eq!(later["drafts"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_posted_draft_is_marked_and_a_discarded_one_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t")).unwrap();
        reviews.mark_posted(&key, 2, Some(501), None).unwrap();
        reviews.discard(&key, &[1], false, None).unwrap();
        let drafts = reviews.stored(&key).unwrap()["drafts"].clone();
        assert_eq!(drafts.as_array().unwrap().len(), 1);
        assert_eq!(drafts[0]["id"], 2);
        assert_eq!(drafts[0]["posted"], true);
        assert_eq!(drafts[0]["commentId"], 501);
        // The number is the comments' that are left: the risk is posted and stays, so it still
        // counts; the nit is gone.
        let left = reviews.stored(&key).unwrap();
        assert_eq!(left["score"], 88);
        assert_eq!(left["verdict"], "ready");
        assert_eq!(left["counts"], json!({"bug":0,"risk":1,"nit":0,"unused":0}));
        // The risk thrown away too: nothing is left to lower it.
        reviews.discard(&key, &[2], false, None).unwrap();
        let left = reviews.stored(&key).unwrap();
        assert_eq!(left["score"], 100);
        assert_eq!(left["verdict"], "ready");
        assert_eq!(left["counts"], json!({"bug":0,"risk":0,"nit":0,"unused":0}));
        // Cleared, not dismissed: nothing is remembered.
        assert!(reviews.dismissed(&key).is_empty());
        // A review that is not there is nothing to change.
        reviews.mark_posted("PRJ/app/9", 1, None, None).unwrap();
        reviews.discard("PRJ/app/9", &[1], true, None).unwrap();
    }

    /// The page still shows the review that was replaced while the user clicks.
    #[test]
    fn a_draft_discarded_of_the_review_before_goes_from_the_one_that_carried_it_on() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t1")).unwrap();
        let mut second = review("def", "t2");
        // The first draft is new; the second one carries on what was number 1.
        second["drafts"][1]["earlier"] = json!(1);
        reviews.finish(&key, second).unwrap();
        reviews.discard(&key, &[1], true, Some("t1")).unwrap();
        let left = reviews.stored(&key).unwrap()["drafts"].clone();
        assert_eq!(left.as_array().unwrap().len(), 1, "{left}");
        assert_eq!(left[0]["id"], 1);
        assert_eq!(reviews.dismissed(&key)[0]["text"], "check");
        // Of a review from before that one, nothing is known.
        reviews.discard(&key, &[1], true, Some("t0")).unwrap();
        assert_eq!(reviews.stored(&key).unwrap()["drafts"], left);
    }

    #[test]
    fn a_finding_dismissed_one_by_one_is_remembered_by_the_next_reviews() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        let mut first = review("abc", "t1");
        first["drafts"][1]["anchor"] = json!({"path": "src/a.rs", "line": 12, "lineType": "ADDED"});
        reviews.finish(&key, first).unwrap();
        reviews.discard(&key, &[2], true, None).unwrap();
        assert_eq!(
            reviews.dismissed(&key),
            [json!({"text": "check", "severity": "risk", "path": "src/a.rs", "line": 12})]
        );
        // A review of a newer commit keeps what was dismissed, and adds what is dismissed of it.
        let mut second = review("def", "t2");
        second["drafts"][1]["anchor"] =
            json!({"path": "src/a.rs", "line": 40, "lineType": "ADDED"});
        reviews.finish(&key, second).unwrap();
        assert_eq!(reviews.dismissed(&key).len(), 1);
        reviews.discard(&key, &[1, 2], true, None).unwrap();
        let texts: Vec<Value> = reviews
            .dismissed(&key)
            .iter()
            .map(|each| each["text"].clone())
            .collect();
        // "check" dismissed twice of the same file is kept once.
        assert_eq!(texts, [json!("rename"), json!("check")]);
        // Only the newest are kept.
        let many: Vec<Value> = (0..MAX_DISMISSED + 5)
            .map(|n| json!({"text": format!("t{n}")}))
            .collect();
        let kept = newest_dismissed(many);
        assert_eq!(kept.len(), MAX_DISMISSED);
        assert_eq!(kept[0]["text"], "t5");
        // The same words on two files are two findings.
        let on = |path: &str| json!({"text": "No test.", "severity": "nit", "path": path});
        assert_eq!(
            newest_dismissed(vec![on("a.rs"), on("b.rs"), on("a.rs")]),
            [on("b.rs"), on("a.rs")]
        );
        // So the one that was not dismissed is still there to check again.
        let mut twice = review("abc", "t4");
        twice["drafts"] = json!([
            {"id":1,"text":"No test.","severity":"nit","anchor":{"path":"a.rs"}},
            {"id":2,"text":"No test.","severity":"nit","anchor":{"path":"b.rs"}}
        ]);
        twice["dismissed"] = json!([on("a.rs")]);
        reviews.finish(&key, twice).unwrap();
        let left = reviews.earlier(&key, Some("abc")).unwrap().findings;
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0]["path"], "b.rs");
    }

    #[test]
    fn a_draft_somebody_already_said_is_marked_once_and_only_on_its_own_review() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = key(&repo(), 7);
        reviews.finish(&key, review("abc", "t1")).unwrap();
        reviews.mark_posted(&key, 1, Some(500), None).unwrap();
        let said =
            json!({"commentId": 600, "author": {"displayName": "Ayşe"}, "text": "Kontrol et"});
        // A posted draft is not marked; the other is.
        assert!(reviews
            .mark_said(&key, "t1", &[(1, said.clone()), (2, said.clone())], 600)
            .unwrap());
        let stored = reviews.stored(&key).unwrap();
        assert!(stored["drafts"][0]["said"].is_null());
        assert_eq!(stored["drafts"][1]["said"], said);
        assert_eq!(stored["saidChecked"], 600);
        // Marked once: a second comment does not replace the first; an older check is not kept.
        let other = json!({"commentId": 700, "author": {"name": "can"}, "text": "x"});
        assert!(!reviews.mark_said(&key, "t1", &[(2, other)], 550).unwrap());
        let stored = reviews.stored(&key).unwrap();
        assert_eq!(stored["drafts"][1]["said"]["commentId"], 600);
        assert_eq!(stored["saidChecked"], 600);
        // A review saved since is left alone.
        assert!(!reviews.mark_said(&key, "t0", &[(2, said)], 900).unwrap());
        assert_eq!(reviews.stored(&key).unwrap()["saidChecked"], 600);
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
        assert!(!reviews.wants(&key, Some("abc"), 0));
        assert!(reviews.wants(&key, Some("def"), 0));
        // The user starts one while another waits: the waiting one finds its place gone.
        assert!(reviews.queue(&key, "t"));
        reviews.start(&key, "agent", None, "t").unwrap();
        assert_eq!(reviews.claim(&key, "model", None, "t", 3), Claim::Gone);
        reviews.unqueue(&key);
        assert_eq!(reviews.view(&key)["state"], "reviewing");
    }

    fn states(reviews: &Reviews, keys: &[&str]) -> Vec<String> {
        keys.iter()
            .map(|key| reviews.view(key)["state"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn the_line_starts_in_the_order_it_was_queued_whoever_looks_first() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let keys = ["PRJ/app/1", "PRJ/app/2", "PRJ/app/3", "PRJ/app/4"];
        for (index, key) in keys.iter().enumerate() {
            assert!(reviews.queue(key, &format!("t{index}")));
        }
        let waiting = reviews.view("PRJ/app/3");
        assert_eq!(waiting["queuedAt"], "t2");
        assert_eq!(waiting["position"], 3);
        let line: Vec<Value> = reviews
            .queued()
            .iter()
            .map(|view| view["key"].clone())
            .collect();
        assert_eq!(line, keys.map(|key| json!(key)));

        // Two places: the last in the line looks first and finds none, the third likewise.
        assert_eq!(reviews.claim(keys[3], "model", None, "t", 2), Claim::Wait);
        assert_eq!(reviews.claim(keys[2], "model", None, "t", 2), Claim::Wait);
        // The second may start before the first has looked: both places are theirs.
        assert_eq!(
            reviews.claim(keys[1], "model", None, "t", 2),
            Claim::Started
        );
        assert_eq!(reviews.claim(keys[2], "model", None, "t", 2), Claim::Wait);
        assert_eq!(
            reviews.claim(keys[0], "model", None, "t", 2),
            Claim::Started
        );
        assert_eq!(
            states(&reviews, &keys),
            ["reviewing", "reviewing", "queued", "queued"]
        );
        // The ones that wait moved up.
        assert_eq!(reviews.view(keys[2])["position"], 1);
        assert_eq!(reviews.view(keys[3])["position"], 2);
        assert_eq!(reviews.claim(keys[2], "model", None, "t", 2), Claim::Wait);
    }

    #[test]
    fn as_many_run_at_once_as_the_number_says_each_time_one_looks() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let keys = [
            "PRJ/app/1",
            "PRJ/app/2",
            "PRJ/app/3",
            "PRJ/app/4",
            "PRJ/app/5",
        ];
        for key in keys {
            assert!(reviews.queue(key, "t"));
        }
        assert_eq!(
            reviews.claim(keys[0], "model", None, "t", 1),
            Claim::Started
        );
        assert_eq!(reviews.claim(keys[1], "model", None, "t", 1), Claim::Wait);
        // The user raised the number: three run together, with no restart.
        assert_eq!(
            reviews.claim(keys[1], "model", None, "t", 3),
            Claim::Started
        );
        assert_eq!(
            reviews.claim(keys[2], "model", None, "t", 3),
            Claim::Started
        );
        assert_eq!(reviews.claim(keys[3], "model", None, "t", 3), Claim::Wait);
        // Lowered again: the running ones go on, and nothing starts until fewer run than that.
        reviews
            .finish(keys[0], review("abc", "2026-11-13T09:00:00Z"))
            .unwrap();
        assert_eq!(reviews.claim(keys[3], "model", None, "t", 2), Claim::Wait);
        reviews.fail(keys[1], Some("abc"), "The provider did not answer in time.");
        assert_eq!(
            reviews.claim(keys[3], "model", None, "t", 2),
            Claim::Started
        );
        assert_eq!(reviews.claim(keys[4], "model", None, "t", 2), Claim::Wait);
        // A number that is no number still lets one run.
        reviews.fail(keys[2], None, "x");
        reviews.fail(keys[3], None, "x");
        assert_eq!(
            reviews.claim(keys[4], "model", None, "t", 0),
            Claim::Started
        );
    }

    #[test]
    fn a_review_the_user_asked_for_takes_no_place_of_the_automatic_ones() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        reviews.start("PRJ/app/1", "agent", None, "t").unwrap();
        reviews.start("PRJ/app/2", "model", None, "t").unwrap();
        assert!(reviews.queue("PRJ/app/3", "t"));
        assert!(reviews.queue("PRJ/app/4", "t"));
        assert_eq!(
            reviews.claim("PRJ/app/3", "model", None, "t", 1),
            Claim::Started
        );
        assert_eq!(
            reviews.claim("PRJ/app/4", "model", None, "t", 1),
            Claim::Wait
        );
        // The user takes over the one that waits: it leaves the line and runs beside the others.
        assert!(reviews.queue("PRJ/app/5", "t"));
        reviews.start("PRJ/app/4", "model", None, "t").unwrap();
        assert_eq!(reviews.view("PRJ/app/5")["position"], 1);
        assert_eq!(
            reviews.claim("PRJ/app/5", "model", None, "t", 1),
            Claim::Wait
        );
        reviews.fail("PRJ/app/3", None, "The review was interrupted.");
        assert_eq!(
            reviews.claim("PRJ/app/5", "model", None, "t", 1),
            Claim::Started
        );
    }

    #[tokio::test]
    async fn a_waiting_review_is_told_when_a_place_is_free_or_the_line_moved() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let told = |turn| tokio::time::timeout(Duration::from_secs(10), turn);
        assert!(reviews.queue("PRJ/app/1", "t"));
        assert!(reviews.queue("PRJ/app/2", "t"));
        assert!(reviews.queue("PRJ/app/3", "t"));
        assert_eq!(
            reviews.claim("PRJ/app/1", "model", None, "t", 1),
            Claim::Started
        );
        // Asked for before the look, so what happens between the look and the wait is not missed.
        let turn = reviews.turn();
        assert_eq!(
            reviews.claim("PRJ/app/2", "model", None, "t", 1),
            Claim::Wait
        );
        reviews.fail("PRJ/app/1", None, "The review was interrupted.");
        told(turn).await.expect("told of the free place");
        let turn = reviews.turn();
        reviews.unqueue("PRJ/app/2");
        told(turn).await.expect("told that the line moved");
        let turn = reviews.turn();
        reviews
            .start("PRJ/app/9", "model", None, "t")
            .expect("started");
        told(turn).await.expect("told of a takeover");
        let turn = reviews.turn();
        reviews
            .finish("PRJ/app/9", review("abc", "t"))
            .expect("saved");
        told(turn).await.expect("told of the end");
        let turn = reviews.turn();
        reviews.wake();
        told(turn).await.expect("told to look again");
        assert_eq!(
            reviews.claim("PRJ/app/3", "model", None, "t", 1),
            Claim::Started
        );
    }

    #[test]
    fn a_running_review_says_what_it_waits_for_and_how_much_of_the_reply_came() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = "PRJ/app/7";
        assert!(!reviews.stage(key, Stage::Diff, "t"), "nothing runs");
        assert!(!reviews.received(key, 5));
        reviews
            .start(key, "model", Some("code-reviewer"), "t1")
            .unwrap();
        let view = reviews.view(key);
        assert_eq!(view["stage"], "pullRequest");
        assert_eq!(view["stageSince"], "t1");
        assert_eq!(view["since"], "t1");
        assert!(view.get("diffStats").is_none());
        assert!(view.get("received").is_none());

        assert!(reviews.stage(key, Stage::Diff, "t2"));
        assert!(reviews.diff_read(
            key,
            DiffStats {
                files: 2,
                added: 14,
                removed: 3
            }
        ));
        let view = reviews.view(key);
        assert_eq!(view["stage"], "diff");
        assert_eq!(view["stageSince"], "t2");
        assert_eq!(view["since"], "t1", "the review's own start stays");
        assert_eq!(view["diffStats"], json!({"files":2,"added":14,"removed":3}));
        // A count that comes while the review waits for something else is not the reply's.
        assert!(!reviews.received(key, 5));
        assert!(reviews.view(key).get("received").is_none());

        assert!(reviews.stage(key, Stage::Model, "t3"));
        let start = Instant::now();
        let after = |millis| start + Duration::from_millis(millis);
        assert!(reviews.view(key).get("heardAt").is_none());
        assert!(
            reviews.received_at(key, 10, start, "h1"),
            "the first is told"
        );
        assert!(!reviews.received_at(key, 40, after(100), "h2"));
        assert!(!reviews.received_at(key, 90, after(499), "h3"));
        // Not told, and still kept: the next push of any kind carries it.
        assert_eq!(reviews.view(key)["received"], 90);
        assert_eq!(reviews.view(key)["heardAt"], "h3");
        assert!(reviews.received_at(key, 120, after(500), "h4"));
        // A frame with no text keeps the count and says the provider is still there.
        assert!(!reviews.received_at(key, 120, after(900), "h5"));
        assert_eq!(reviews.view(key)["received"], 120);
        assert_eq!(reviews.view(key)["heardAt"], "h5");
        assert!(reviews.received_at(key, 300, after(1000), "h6"));
        assert_eq!(reviews.view(key)["received"], 300);
        assert_eq!(reviews.view(key)["diffStats"]["added"], 14);

        // The next stage starts without a count, and the stages have the names the page knows.
        assert!(reviews.stage(key, Stage::Drafts, "t4"));
        let view = reviews.view(key);
        assert_eq!(view["stage"], "drafts");
        assert!(view.get("received").is_none());
        assert!(view.get("heardAt").is_none());
        let names = [
            Stage::PullRequest,
            Stage::Diff,
            Stage::Fetch,
            Stage::Checkout,
            Stage::Model,
            Stage::Drafts,
            Stage::Merge,
        ]
        .map(Stage::as_str);
        assert_eq!(
            names,
            [
                "pullRequest",
                "diff",
                "fetch",
                "checkout",
                "model",
                "drafts",
                "merge"
            ]
        );
        // A second request (the side model failed) counts from the start again, told at once.
        assert!(reviews.stage(key, Stage::Model, "t5"));
        assert!(reviews.received_at(key, 4, after(1001), "h7"));
    }

    #[test]
    fn an_agent_that_could_not_review_goes_on_as_a_review_of_the_diff_and_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = "PRJ/app/7";
        assert!(!reviews.read_diff_instead(key, "t"), "nothing runs");
        reviews
            .start(key, "agent", Some("code-reviewer"), "t1")
            .unwrap();
        assert!(reviews.stage(key, Stage::Fetch, "t2"));
        assert_eq!(reviews.view(key)["source"], "agent");
        assert!(reviews.stage(key, Stage::Verify, "t3"));
        assert_eq!(reviews.view(key)["stage"], "verify");
        assert!(reviews.read_diff_instead(key, "t4"));
        let view = reviews.view(key);
        assert_eq!(view["source"], "model");
        assert_eq!(view["stage"], "model");
        assert_eq!(view["stageSince"], "t4");
        assert_eq!(view["since"], "t1");
        // The model's reply is counted from here on.
        assert!(reviews.received(key, 3));

        let saved = record(
            &repo(),
            7,
            &json!({"fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"S","drafts":[]}),
            By {
                source: "model",
                agent: Some("code-reviewer"),
                fallback: Some("git fetch failed"),
                audit: None,
                team: None,
            },
            None,
            "t5",
        );
        assert_eq!(saved["fallback"], "git fetch failed");
        assert!(review("abc", "t").get("fallback").is_none());
        assert!(saved.get("reviewers").is_none());
    }

    #[test]
    fn a_review_by_the_agent_s_team_says_how_many_read_it_and_whether_it_was_audited() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = "PRJ/app/7";
        assert!(!reviews.reviewers(key, 3, 0), "nothing runs");
        reviews
            .start(key, "agent", Some("code-reviewer"), "t1")
            .unwrap();
        assert!(reviews.view(key).get("reviewers").is_none());
        assert!(reviews.stage(key, Stage::Model, "t2"));
        assert!(reviews.reviewers(key, 3, 0));
        assert!(!reviews.reviewers(key, 3, 0), "nothing new to tell");
        assert!(reviews.reviewers(key, 3, 2));
        assert_eq!(
            reviews.view(key)["reviewers"],
            json!({"total": 3, "done": 2})
        );
        // The count stays while the auditor works, and goes when the diff is read instead.
        assert!(reviews.stage(key, Stage::Verify, "t3"));
        assert_eq!(reviews.view(key)["reviewers"]["done"], 2);
        assert!(reviews.read_diff_instead(key, "t4"));
        assert!(reviews.view(key).get("reviewers").is_none());

        let saved = record(
            &repo(),
            7,
            &json!({"fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"S","drafts":[]}),
            By {
                source: "agent",
                agent: Some("code-reviewer"),
                fallback: None,
                audit: Some(Audit {
                    reviewers: 3,
                    audited: Some(false),
                    cut_short: false,
                }),
                team: None,
            },
            None,
            "t5",
        );
        assert_eq!(saved["reviewers"], 3);
        assert_eq!(saved["audited"], false);
        assert!(saved.get("auditCutShort").is_none());
        assert!(saved.get("team").is_none());
        // No auditor ran, since no reviewer found anything to check: the review says neither that
        // it was audited nor that it was not.
        let unaudited = record(
            &repo(),
            7,
            &json!({"fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"S","drafts":[]}),
            By {
                source: "agent",
                agent: None,
                fallback: None,
                audit: Some(Audit {
                    reviewers: 2,
                    audited: None,
                    cut_short: false,
                }),
                team: None,
            },
            None,
            "t6",
        );
        assert_eq!(unaudited["reviewers"], 2);
        assert!(unaudited.get("audited").is_none());
    }

    #[test]
    fn a_review_asked_of_the_users_team_names_it_while_it_runs_and_once_saved() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = "PRJ/app/7";
        let team = json!({"id":"t-1","name":"Acme reviewers","agents":["security-reviewer","sql-reviewer"],"color":"cyan"});
        assert!(!reviews.set_team(key, &team), "nothing runs");
        reviews
            .start(key, "agent", Some("code-reviewer"), "t1")
            .unwrap();
        assert!(reviews.view(key).get("team").is_none());
        assert!(reviews.set_team(key, &team));
        assert_eq!(reviews.view(key)["team"], team);
        // It stays when the diff is read instead: the team was asked, and the record says why not.
        assert!(reviews.read_diff_instead(key, "t2"));
        assert_eq!(reviews.view(key)["team"]["name"], "Acme reviewers");

        let saved = record(
            &repo(),
            7,
            &json!({"fromRef":{"latestCommit":"abc"}}),
            json!({"summary":"S","drafts":[]}),
            By {
                source: "agent",
                agent: Some("code-reviewer"),
                fallback: None,
                audit: Some(Audit {
                    reviewers: 2,
                    audited: Some(true),
                    cut_short: true,
                }),
                team: Some(&team),
            },
            None,
            "t3",
        );
        assert_eq!(saved["team"], team);
        assert_eq!(saved["reviewers"], 2);
        // Audited, by an auditor that was stopped before it was done: both are said.
        assert_eq!(saved["audited"], true);
        assert_eq!(saved["auditCutShort"], true);
        let saved = reviews.finish(key, saved).unwrap();
        assert_eq!(reviews.stored(key).unwrap()["team"], saved["team"]);
        // Saved, it is the review's: no running review names a team any more.
        assert_eq!(reviews.view(key)["state"], "done");
        assert!(reviews.view(key).get("team").is_none());
        assert_eq!(reviews.view(key)["review"]["team"]["id"], "t-1");
    }

    #[test]
    fn a_saved_review_says_how_long_it_took() {
        let dir = tempfile::tempdir().unwrap();
        let reviews = Reviews::at(&dir.path().join(FILE_NAME));
        let key = "PRJ/app/7";
        reviews.start(key, "model", None, "t").unwrap();
        let saved = reviews
            .finish_at(
                key,
                review("abc", "t"),
                Instant::now() + Duration::from_millis(41_250),
            )
            .unwrap();
        let took = saved["durationMs"].as_u64().unwrap();
        assert!((41_250..60_000).contains(&took), "{took}");
        assert_eq!(reviews.stored(key).unwrap()["durationMs"], took);
        assert_eq!(reviews.view(key)["state"], "done");
        // A record saved with no review running here has no time to say.
        let saved = reviews.finish("PRJ/app/8", review("abc", "t")).unwrap();
        assert!(saved.get("durationMs").is_none());
    }

    #[test]
    fn a_diff_is_measured_by_its_files_and_its_added_and_removed_lines() {
        let diff = json!({"diffs":[
            {"destination":{"toString":"src/a.rs"},"hunks":[
                {"segments":[
                    {"type":"CONTEXT","lines":[{"source":1,"destination":1,"line":"fn a() {"}]},
                    {"type":"REMOVED","lines":[{"source":2,"destination":2,"line":"    old();"}]},
                    {"type":"ADDED","lines":[
                        {"source":3,"destination":2,"line":"    new();"},
                        {"source":3,"destination":3,"line":"    more();"}]}]},
                {"segments":[
                    {"type":"ADDED","lines":[{"source":9,"destination":10,"line":"}"}]}]}]},
            {"source":{"toString":"gone.txt"},"hunks":[
                {"segments":[{"type":"REMOVED","lines":[
                    {"source":1,"destination":0,"line":"a"},
                    {"source":2,"destination":0,"line":"b"}]}]}]},
            {"destination":{"toString":"logo.png"},"binary":true}
        ]});
        assert_eq!(
            super::super::bitbucket::diff_stats(&diff),
            DiffStats {
                files: 3,
                added: 3,
                removed: 3
            }
        );
        assert_eq!(
            super::super::bitbucket::diff_stats(&json!({})),
            DiffStats {
                files: 0,
                added: 0,
                removed: 0
            }
        );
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
