//! The app's explanations of Bitbucket pull requests: what a change does, how it runs, what one has
//! to know to follow it, why it was made so, and questions to check oneself with.
//! `~/.ai-bridge/atlassian-explanations/<id>.json`, one file a pull request, global only; the id is
//! the first 16 bytes of a SHA-256 of `<projectKey>/<slug>/<id>` in lower case, in hex.
//!
//! ```json
//! { "schemaVersion": 1, "key": "PRJ/app/12", "title": "…", "author": "…", "from": "…", "to": "…",
//!   "commit": "…", "explainedAt": "…", "durationMs": 312000, "language": "Turkish", "focus": "…",
//!   "source": "agent", "fallback": "…",
//!   "parts": { "overview": {…}, "flows": { "flows": […] }, "concepts": {…}, "decisions": {…}, "quiz": {…} },
//!   "missing": { "quiz": "why it is not there" }, "leftOut": 2,
//!   "questions": [ { "id": "…", "question": "…", "answer": "…", "place": "…", "askedAt": "…" } ] }
//! ```
//!
//! An explanation is written part by part ([`Part`]), and each part is shown as soon as it is there:
//! while one is being written the parts live in memory, and the saved one, if any, stays until the
//! new one has its first part. Which explanations are being written, and at which step, is in memory
//! only. Nothing here is on Bitbucket.
//!
//! A missing file means nothing was explained. One that cannot be read means the same, and it is
//! never rewritten until that pull request is explained again, which first keeps the old bytes as
//! `<id>.json.bad`. The newest [`MAX_SAVED`] are kept.
//!
//! The same store with another folder keeps the explanations of changes that have no pull request
//! (`vcs::change_snapshot`, `handlers::change_explanations`: [`CHANGES_DIR_NAME`]). Their records
//! also hold the diff they were written from ([`DIFF_TEXT`]), because nobody else keeps it.

use super::bitbucket::{DiffStats, Repo};
use super::explanation_parts::Part;
use crate::paths::Paths;
use crate::settings::atomic_json::atomic_write_bytes;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

pub const DIR_NAME: &str = "atlassian-explanations";
/// Where the explanations of local changes are.
pub const CHANGES_DIR_NAME: &str = "change-explanations";
/// Explanations kept on disk; the ones made longest ago go first.
const MAX_SAVED: usize = 200;
/// Questions kept with one explanation; the oldest go first.
const MAX_QUESTIONS: usize = 50;

/// The field of a record that holds the diff it was written from, where nobody else keeps it: it is
/// for the reader's later questions and no window is sent it.
pub const DIFF_TEXT: &str = "diffText";

/// What an explanation that is being written waits for: Bitbucket, git, or the part it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    PullRequest,
    /// The change of a local branch is being read, which has no pull request.
    Change,
    Fetch,
    Checkout,
    Writing(Part),
}

impl Step {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PullRequest => "pullRequest",
            Self::Change => "change",
            Self::Fetch => "fetch",
            Self::Checkout => "checkout",
            Self::Writing(part) => part.as_str(),
        }
    }
}

/// An explanation that is being written.
struct Live {
    since: String,
    step: Step,
    step_since: String,
    /// The parts this run writes, in order.
    wanted: Vec<Part>,
    source: &'static str,
    /// The flows written of the ones there are to write.
    flows: Option<(u64, u64)>,
    stats: Option<DiffStats>,
    /// The record as far as it is written.
    draft: Value,
    stop: Arc<Notify>,
}

pub struct Explanations {
    dir: PathBuf,
    gate: Mutex<()>,
    live: Mutex<HashMap<String, Live>>,
    /// Why the last run of a pull request ended without an explanation, until the next one starts.
    failed: Mutex<HashMap<String, String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The name an explanation is kept under: `PRJ/app/7`, as a review's.
pub fn key(repo: &Repo, id: u64) -> String {
    super::reviews::key(repo, id)
}

/// Whether the record has a part.
fn has(record: &Value, part: Part) -> bool {
    record["parts"][part.as_str()].is_object()
}

impl Explanations {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join(DIR_NAME))
    }

    /// The explanations of changes that have no pull request.
    pub fn of_changes(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join(CHANGES_DIR_NAME))
    }

    pub fn at(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            gate: Mutex::new(()),
            live: Mutex::new(HashMap::new()),
            failed: Mutex::new(HashMap::new()),
        }
    }

    fn path(&self, key: &str) -> PathBuf {
        let id: String = Sha256::digest(key.to_lowercase().as_bytes())
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        self.dir.join(format!("{id}.json"))
    }

    fn read(path: &Path) -> Option<Value> {
        let bytes = std::fs::read(path).ok()?;
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .filter(|record| record["key"].is_string() && record["parts"].is_object())
    }

    /// The saved explanation of one pull request.
    pub fn saved(&self, key: &str) -> Option<Value> {
        Self::read(&self.path(key))
    }

    fn write(&self, key: &str, record: &Value) -> Result<(), String> {
        let path = self.path(key);
        if path.exists() && Self::read(&path).is_none() {
            let mut bad = path.clone().into_os_string();
            bad.push(".bad");
            let _ = std::fs::copy(&path, PathBuf::from(bad));
        }
        let bytes = serde_json::to_vec(record).map_err(|error| error.to_string())?;
        atomic_write_bytes(&path, &bytes, true).map_err(|error| error.to_string())
    }

    /// Every file of the folder that holds an explanation.
    fn all(&self) -> Vec<(PathBuf, Value)> {
        std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|path| Self::read(&path).map(|record| (path, record)))
            .collect()
    }

    /// Every saved explanation without its parts, the newest first.
    pub fn list(&self) -> Vec<Value> {
        let mut all: Vec<Value> = self
            .all()
            .into_iter()
            .map(|(_, record)| {
                json!({
                    "key": record["key"],
                    "title": record["title"],
                    "author": record["author"],
                    "commit": record["commit"],
                    "explainedAt": record["explainedAt"],
                    "headline": record["parts"]["overview"]["headline"],
                })
            })
            .collect();
        all.sort_by(|a, b| b["explainedAt"].as_str().cmp(&a["explainedAt"].as_str()));
        all
    }

    fn drop_oldest(&self) {
        let mut all = self.all();
        if all.len() <= MAX_SAVED {
            return;
        }
        all.sort_by(|(_, a), (_, b)| b["explainedAt"].as_str().cmp(&a["explainedAt"].as_str()));
        for (path, _) in all.drain(MAX_SAVED..) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The diff an explanation was written from, when its record keeps it ([`DIFF_TEXT`]).
    pub fn diff_text(&self, key: &str) -> Option<String> {
        let of = |record: Value| record[DIFF_TEXT].as_str().map(str::to_owned);
        self.draft(key)
            .and_then(of)
            .or_else(|| self.saved(key).and_then(of))
    }

    /// Where the explanation of one pull request stands, as the windows are told.
    pub fn view(&self, key: &str) -> Value {
        let mut view = self.whole_view(key);
        if let Some(record) = view["explanation"].as_object_mut() {
            record.remove(DIFF_TEXT);
        }
        view
    }

    fn whole_view(&self, key: &str) -> Value {
        let live = lock(&self.live);
        if let Some(live) = live.get(key) {
            // The saved explanation stays readable until the new one has something to read.
            let shown = if has(&live.draft, Part::Overview) {
                live.draft.clone()
            } else {
                self.saved(key).unwrap_or(Value::Null)
            };
            let mut view = json!({
                "key": key,
                "state": "explaining",
                "explanation": shown,
                "since": live.since,
                "step": live.step.as_str(),
                "stepSince": live.step_since,
                "wanted": live.wanted.iter().map(|part| part.as_str()).collect::<Vec<_>>(),
                "source": live.source,
            });
            if let Some((done, total)) = live.flows {
                view["flows"] = json!({"done": done, "total": total});
            }
            if let Some(stats) = live.stats {
                view["diffStats"] =
                    json!({"files": stats.files, "added": stats.added, "removed": stats.removed});
            }
            return view;
        }
        drop(live);
        let saved = self.saved(key);
        let error = lock(&self.failed).get(key).cloned();
        let mut view = json!({
            "key": key,
            "state": if error.is_some() { "failed" } else if saved.is_some() { "done" } else { "none" },
            "explanation": saved,
        });
        if let Some(error) = error {
            view["error"] = json!(error);
        }
        view
    }

    /// How many explanations are being written.
    pub fn explaining(&self) -> usize {
        lock(&self.live).len()
    }

    /// Take the place of one pull request's explanation, to write `wanted`. The answer is told when
    /// the user stops it.
    pub fn start(&self, key: &str, wanted: &[Part], now: &str) -> Result<Arc<Notify>, String> {
        let mut live = lock(&self.live);
        if live.contains_key(key) {
            return Err("It is being explained already.".into());
        }
        lock(&self.failed).remove(key);
        let stop = Arc::new(Notify::new());
        live.insert(
            key.to_owned(),
            Live {
                since: now.to_owned(),
                step: Step::PullRequest,
                step_since: now.to_owned(),
                wanted: wanted.to_vec(),
                source: "agent",
                flows: None,
                stats: None,
                draft: json!({"schemaVersion": 1, "key": key, "parts": {}}),
                stop: Arc::clone(&stop),
            },
        );
        Ok(stop)
    }

    fn change<T>(&self, key: &str, change: impl FnOnce(&mut Live) -> T) -> Option<T> {
        lock(&self.live).get_mut(key).map(change)
    }

    pub fn step(&self, key: &str, step: Step, now: &str) {
        self.change(key, |live| {
            if live.step != step {
                live.step = step;
                live.step_since = now.to_owned();
            }
        });
    }

    pub fn flows(&self, key: &str, done: u64, total: u64) {
        self.change(key, |live| live.flows = Some((done, total)));
    }

    pub fn diff_read(&self, key: &str, stats: DiffStats) {
        self.change(key, |live| live.stats = Some(stats));
    }

    /// The model writes from the diff alone, since the agent could not read the branch.
    pub fn read_diff_instead(&self, key: &str) {
        self.change(key, |live| live.source = "model");
    }

    /// Change the record that is being written.
    pub fn write_draft(&self, key: &str, change: impl FnOnce(&mut Value)) {
        self.change(key, |live| change(&mut live.draft));
    }

    /// The record as far as it is written.
    pub fn draft(&self, key: &str) -> Option<Value> {
        self.change(key, |live| live.draft.clone())
    }

    /// The user stops an explanation that is being written.
    pub fn stop(&self, key: &str) -> bool {
        self.change(key, |live| live.stop.notify_one()).is_some()
    }

    /// The run is over: what it wrote is saved when it has an overview, however it ended. It counts
    /// as running until the file is there, so nobody sees a pull request without an explanation in
    /// between.
    pub fn finish(&self, key: &str, now: &str) -> Result<Value, String> {
        let _gate = lock(&self.gate);
        let (mut record, since) = self
            .change(key, |live| (live.draft.clone(), live.since.clone()))
            .ok_or("It is not being explained.")?;
        let saved = if has(&record, Part::Overview) {
            record["explainedAt"] = json!(now);
            if let (Some(start), Some(end)) = (
                crate::time::millis_from_iso(&since),
                crate::time::millis_from_iso(now),
            ) {
                record["durationMs"] = json!(end.saturating_sub(start).max(0));
            }
            self.write(key, &record)
        } else {
            Err("The explanation has no overview.".into())
        };
        lock(&self.live).remove(key);
        saved?;
        self.drop_oldest();
        Ok(record)
    }

    /// The run is over and left nothing to read. `error` is said on the page until the next run;
    /// none when the user stopped it.
    pub fn give_up(&self, key: &str, error: Option<&str>) {
        lock(&self.live).remove(key);
        if let Some(error) = error {
            lock(&self.failed).insert(key.to_owned(), error.to_owned());
        }
    }

    /// Keep a question the user asked and its answer with the explanation: in the one that is being
    /// written when its overview is there, otherwise in the saved one.
    pub fn answered(&self, key: &str, question: Value) -> Result<(), String> {
        let _gate = lock(&self.gate);
        let add = |record: &mut Value| {
            let mut questions = record["questions"].as_array().cloned().unwrap_or_default();
            questions.push(question.clone());
            let extra = questions.len().saturating_sub(MAX_QUESTIONS);
            questions.drain(..extra);
            record["questions"] = Value::Array(questions);
        };
        let written = self.change(key, |live| {
            let there = has(&live.draft, Part::Overview);
            if there {
                add(&mut live.draft);
            }
            there
        });
        if written == Some(true) {
            return Ok(());
        }
        let mut record = self
            .saved(key)
            .ok_or("There is no explanation to ask about.")?;
        add(&mut record);
        self.write(key, &record)
    }

    /// Remove a saved explanation. One that is being written stays.
    pub fn delete(&self, key: &str) -> Result<(), String> {
        let _gate = lock(&self.gate);
        lock(&self.failed).remove(key);
        match std::fs::remove_file(self.path(key)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-28T09:00:00.000Z";
    const LATER: &str = "2026-12-28T09:05:00.000Z";

    fn store() -> (tempfile::TempDir, Explanations) {
        let root = tempfile::tempdir().unwrap();
        let store = Explanations::at(&root.path().join(DIR_NAME));
        (root, store)
    }

    fn explain(store: &Explanations, key: &str, headline: &str, now: &str) {
        store.start(key, &Part::ALL, NOW).unwrap();
        store.write_draft(key, |draft| {
            draft["parts"]["overview"] = json!({"headline": headline});
        });
        store.finish(key, now).unwrap();
    }

    #[test]
    fn the_saved_one_stays_until_the_new_one_has_an_overview() {
        let (_root, store) = store();
        assert_eq!(store.view("PRJ/app/1")["state"], "none");
        explain(&store, "PRJ/app/1", "first", LATER);
        let view = store.view("PRJ/app/1");
        assert_eq!(view["state"], "done");
        assert_eq!(view["explanation"]["durationMs"], 300_000);

        store.start("PRJ/app/1", &Part::ALL, LATER).unwrap();
        assert!(store.start("PRJ/app/1", &Part::ALL, LATER).is_err());
        assert_eq!(store.explaining(), 1);
        store.step("PRJ/app/1", Step::Writing(Part::Overview), LATER);
        let view = store.view("PRJ/app/1");
        assert_eq!(
            (&view["state"], &view["step"]),
            (&json!("explaining"), &json!("overview"))
        );
        assert_eq!(
            view["explanation"]["parts"]["overview"]["headline"],
            "first"
        );
        store.write_draft("PRJ/app/1", |draft| {
            draft["parts"]["overview"] = json!({"headline": "second"});
        });
        assert_eq!(
            store.view("PRJ/app/1")["explanation"]["parts"]["overview"]["headline"],
            "second"
        );
    }

    #[test]
    fn a_run_without_an_overview_leaves_the_saved_one_and_says_why() {
        let (_root, store) = store();
        explain(&store, "PRJ/app/1", "first", LATER);
        store.start("PRJ/app/1", &Part::ALL, LATER).unwrap();
        store.give_up("PRJ/app/1", Some("No git."));
        let view = store.view("PRJ/app/1");
        assert_eq!(
            (&view["state"], &view["error"]),
            (&json!("failed"), &json!("No git."))
        );
        assert_eq!(
            view["explanation"]["parts"]["overview"]["headline"],
            "first"
        );
        // Stopped by the user: nothing to complain about.
        store.start("PRJ/app/1", &Part::ALL, LATER).unwrap();
        store.give_up("PRJ/app/1", None);
        assert_eq!(store.view("PRJ/app/1")["state"], "done");
    }

    #[test]
    fn the_list_is_newest_first_and_a_deleted_one_is_gone() {
        let (_root, store) = store();
        explain(&store, "PRJ/app/1", "older", NOW);
        explain(&store, "PRJ/app/2", "newer", LATER);
        let keys: Vec<_> = store
            .list()
            .iter()
            .map(|each| each["key"].clone())
            .collect();
        assert_eq!(keys, ["PRJ/app/2", "PRJ/app/1"]);
        store.delete("prj/APP/2").unwrap();
        store.delete("PRJ/app/9").unwrap();
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn questions_are_kept_with_the_explanation_and_the_oldest_go() {
        let (_root, store) = store();
        assert!(store.answered("PRJ/app/1", json!({"id": "0"})).is_err());
        explain(&store, "PRJ/app/1", "one", NOW);
        for id in 0..=MAX_QUESTIONS {
            store.answered("PRJ/app/1", json!({"id": id})).unwrap();
        }
        let saved = store.saved("PRJ/app/1").unwrap();
        let questions = saved["questions"].as_array().unwrap();
        assert_eq!(questions.len(), MAX_QUESTIONS);
        assert_eq!(questions[0]["id"], 1);
    }

    #[test]
    fn an_unreadable_file_is_kept_beside_the_new_one() {
        let (_root, store) = store();
        let path = store.path("PRJ/app/1");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(store.view("PRJ/app/1")["state"], "none");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
        explain(&store, "PRJ/app/1", "one", NOW);
        let mut bad = path.into_os_string();
        bad.push(".bad");
        assert_eq!(std::fs::read_to_string(bad).unwrap(), "{ broken");
    }
}
