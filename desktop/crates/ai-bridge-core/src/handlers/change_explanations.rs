//! Explanations of a change that has no pull request yet, for the one who has to know it: often the
//! developer whose agent wrote it. `EXPLAIN_GIT_CHANGES` and what the page asks around it. The page
//! and the writing are a pull request's (`explanation_writing`); here is what the change is.
//!
//! By default it is everything the branch holds that the one it left does not, what is not committed
//! and new files included: the branch's commits alone would explain half of a work in progress. The
//! branch it is compared with is found (`git_summary::find_base`) or named by the user, and it is
//! compared from the commit where the two parted, so what others did there since is not in it. The
//! user can have only what is not committed explained instead.
//!
//! An explanation takes minutes, so it is written from a snapshot (`vcs::change_snapshot`) and the
//! user can go on working. The record keeps the snapshot's tree, by which the page can say that the
//! files are no longer the ones that were explained (`CHECK_GIT_CHANGES_EXPLANATION`).
//!
//! Files whose names say they hold secrets, and the ones the user closed to the agent, reach neither
//! the model nor the copy the agent reads; the page names them. Nothing in the repository changes
//! and nothing is sent anywhere but to the user's model.
//!
//! `~/.ai-bridge/change-explanations/<id>.json`, one a branch of a folder.

use super::atlassian::answer;
use super::atlassian_explanation_prompts::Subject;
use super::atlassian_review_reading as reading;
use super::atlassian_reviews::{english, reason};
use super::explanation_writing::{
    answer_reader, asked, go_on_with, lock, now, see_through, write_parts, Asked, Material, Shelf,
    ASK_DIFF_LIMIT,
};
use super::{git, git_summary};
use crate::atlassian::bitbucket;
use crate::atlassian::explanations::{Step, DIFF_TEXT};
use crate::atlassian::review_repos;
use crate::atlassian::{jira, Product};
use crate::changelog::history;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::services::Services;
use crate::vcs::change_snapshot::{Snapshot, SnapshotError};
use crate::vcs::safe_git::{Limits, SafeGit};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

const READ: Limits = Limits {
    timeout: Duration::from_secs(30),
    max_buffer: 4 * 1024 * 1024,
};
/// Commits the explainer is told of, the newest first.
const MAX_COMMITS: &str = "--max-count=100";
const COMMITS_LIMIT: usize = 24 * 1024;
/// Jira issues that are read for the reason of a change.
const MAX_ISSUES: usize = 3;
/// Files named on the page as not read.
const MAX_NAMED: usize = 100;

/// The explanations of changes without a pull request.
fn shelf(services: &Services) -> Shelf<'_> {
    Shelf {
        services,
        store: &services.change_explanations,
        push: MessageType::GIT_CHANGES_EXPLANATION_CHANGED,
        subject: Subject::Change,
    }
}

fn words(error: SnapshotError) -> String {
    match error {
        SnapshotError::Git(error) => git::git_words(&error),
        other => other.to_string(),
    }
}

/// The repository a message is about, the branch it is on, and the name its explanation has.
struct Place {
    root: String,
    /// `None` on a detached `HEAD`.
    branch: Option<String>,
    key: String,
}

impl Place {
    fn folder(&self) -> &str {
        self.root
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.root)
    }

    /// What the change is called: its branch.
    fn title(&self) -> &str {
        self.branch.as_deref().unwrap_or("HEAD")
    }
}

async fn place(request: &Envelope) -> Result<Place, String> {
    let folder = request
        .payload_non_empty_str("workingDir")
        .ok_or("workingDir is required")?;
    let root = git::top_level(&SafeGit::new(), folder)
        .await
        .map_err(|error| git::git_words(&error))?;
    let branch = git::current_branch(&root).await;
    let key = format!("{root}#{}", branch.as_deref().unwrap_or("HEAD"));
    Ok(Place { root, branch, key })
}

/// What of the work is explained.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Scope {
    /// Everything since the branch left another one: the one named, or the one that is found.
    Branch(Option<String>),
    Uncommitted,
}

impl Scope {
    fn parse(scope: Option<&str>, base: Option<&str>) -> Result<Self, String> {
        match scope {
            None | Some("branch") => Ok(Self::Branch(base.map(str::to_owned))),
            Some("uncommitted") => Ok(Self::Uncommitted),
            Some(_) => Err("scope must be branch or uncommitted".into()),
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            Self::Branch(_) => "branch",
            Self::Uncommitted => "uncommitted",
        }
    }
}

/// What the files are compared with.
struct Compared {
    scope: Scope,
    /// The branch the change left, as git writes it short; `None` when only what is not committed
    /// is explained, or there is no other branch.
    name: Option<String>,
    /// The commit the two parted at, or the empty tree before the first commit.
    base: String,
}

async fn one_line(git: &SafeGit, root: &str, args: &[&str]) -> Option<String> {
    let done = git.exec(root, &[], args, READ).await.ok()?;
    let line = done.stdout.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

async fn compared(git: &SafeGit, place: &Place, scope: Scope) -> Result<Compared, String> {
    let root = &place.root;
    let Some(head) = git_summary::head_commit(git, root).await else {
        let args = ["hash-object", "-t", "tree", "--stdin"];
        let empty = one_line(git, root, &args)
            .await
            .ok_or("The repository could not be read.")?;
        return Ok(Compared {
            scope: Scope::Uncommitted,
            name: None,
            base: empty,
        });
    };
    let named = match &scope {
        Scope::Uncommitted => None,
        Scope::Branch(Some(name)) => Some(name.clone()),
        Scope::Branch(None) => git_summary::find_base(git, root, place.branch.as_deref())
            .await
            .map(|base| base.name),
    };
    let Some(name) = named else {
        return Ok(Compared {
            scope,
            name: None,
            base: head,
        });
    };
    // A name that git would take for an option is no branch.
    let commit = if name.starts_with('-') || name.contains(char::is_whitespace) {
        None
    } else {
        let commit = format!("{name}^{{commit}}");
        one_line(git, root, &["rev-parse", "--verify", "--quiet", &commit]).await
    };
    let commit = commit.ok_or_else(|| format!("There is no branch {name} here."))?;
    let base = one_line(git, root, &["merge-base", &commit, "HEAD"])
        .await
        .ok_or_else(|| format!("This branch and {name} have no commit in common."))?;
    Ok(Compared {
        scope,
        name: Some(name),
        base,
    })
}

/// The files as they are now, against what they are compared with.
async fn snapshot(
    services: &Services,
    place: &Place,
    compared: &Compared,
) -> Result<Snapshot, String> {
    let git = SafeGit::new();
    let status = git::read_status(&git, &place.root)
        .await
        .map_err(|error| git::git_words(&error))?;
    let changed = status.files.into_iter().map(|file| file.path).collect();
    let keep_out = git::kept_from_agent(&services.paths.data_dir(), &place.root);
    Snapshot::take(git, &place.root, compared.base.clone(), changed, keep_out)
        .await
        .map_err(words)
}

/// The commits of the change, the newest first, with what they say.
async fn commits(git: &SafeGit, place: &Place, compared: &Compared) -> String {
    if compared.scope == Scope::Uncommitted {
        return String::new();
    }
    let range = format!("{}..HEAD", compared.base);
    let args = ["log", MAX_COMMITS, "--format=- %h %s%n%w(0,4,4)%b", &range];
    let text = one_line(git, &place.root, &args).await.unwrap_or_default();
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    reading::cut(&lines.join("\n"), COMMITS_LIMIT)
}

/// What is known of the change in words.
async fn brief(
    services: &Services,
    place: &Place,
    compared: &Compared,
    withheld: &[String],
    too_large: &[String],
    cut: bool,
) -> String {
    let commits = commits(&SafeGit::new(), place, compared).await;
    let mut out = format!(
        "A change in the repository {}, on the branch {}.\n",
        place.folder(),
        place.title()
    );
    match (&compared.name, &compared.scope) {
        (Some(name), _) => out.push_str(&format!("It is everything this branch holds that {name} did not when the branch left it, what is not committed yet included.\n")),
        (None, Scope::Uncommitted) => out.push_str("It is only what is not committed yet.\n"),
        (None, Scope::Branch(_)) => out.push_str("There is no other branch to compare with, so it is what is not committed yet.\n"),
    }
    if !commits.is_empty() {
        out.push_str(&format!("\nCommits, newest first:\n{commits}\n"));
    }
    let mut left_out = |why: &str, files: &[String]| {
        if !files.is_empty() {
            let files: Vec<&str> = files.iter().take(MAX_NAMED).map(String::as_str).collect();
            out.push_str(&format!("\n{why}\n{}\n", files.join("\n")));
        }
    };
    left_out(
        "These files changed too and are not shown, because they may hold secrets or the user keeps them from you:",
        withheld,
    );
    left_out(
        "These files changed too and are not shown, because they are very large:",
        too_large,
    );
    if cut {
        out.push_str("\nThe diff is longer than what is shown of it: its end is missing.\n");
    }
    if let Ok(server) = services.atlassian.server(Product::Jira) {
        let named = format!("{} {commits}", place.title().to_uppercase());
        let mut keys = history::issue_keys(&named);
        keys.truncate(MAX_ISSUES);
        let asked = keys.iter().map(|key| jira::issue(&server, key));
        for issue in futures_util::future::join_all(asked).await.iter().flatten() {
            out.push_str(&format!("\n{}\n", reading::issue_text(issue)));
        }
    }
    out
}

/// What a run leaves behind until it is cleaned up, however it ends.
#[derive(Default)]
struct Bench {
    checkout: Mutex<Option<PathBuf>>,
    chats: Mutex<Vec<String>>,
}

impl Bench {
    async fn clean(&self, services: &Services) {
        let checkout = lock(&self.checkout).take();
        let chats = std::mem::take(&mut *lock(&self.chats));
        let Some(path) = checkout else {
            return;
        };
        // The chats belong to a folder that is about to go: they are not kept.
        let shown = path.to_string_lossy().into_owned();
        for chat in chats {
            let _ = services.native.store.delete(&shown, &chat);
        }
        let _ = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(path)).await;
        // A chat whose id a stopped turn never printed goes once its checkout is gone.
        services.native.store.delete_left_review_chats();
    }
}

/// Read the change and write what was asked for into the record that is being written. An error
/// means there is nothing to read.
async fn explain(
    services: &Services,
    place: &Place,
    asked: &Asked,
    scope: Scope,
    bench: &Bench,
) -> Result<(), String> {
    let shelf = shelf(services);
    let (store, key) = (shelf.store, place.key.as_str());
    shelf.step(key, Step::Change);
    let saved = store.saved(key);
    let scope = match &saved {
        Some(saved) if asked.adds => scope_of(saved)?,
        _ => scope,
    };
    let compared = compared(&SafeGit::new(), place, scope).await?;
    let snapshot = snapshot(services, place, &compared).await?;
    let (text, cut) = snapshot
        .diff()
        .await
        .map_err(|error| git::git_words(&error))?;
    let mut diff = bitbucket::diff_from_unified(&text);
    let keep_out = git::kept_from_agent(&services.paths.data_dir(), &place.root);
    // A secret file may have changed in a commit too.
    let mut withheld = git::withhold(&keep_out, &mut diff);
    for path in &snapshot.withheld {
        if !withheld.contains(path) {
            withheld.push(path.clone());
        }
    }
    store.diff_read(key, bitbucket::diff_stats(&diff));
    let brief = brief(
        services,
        place,
        &compared,
        &withheld,
        &snapshot.too_large,
        cut,
    )
    .await;
    let material = Material::of(brief, diff);
    if material.files.trim().is_empty() {
        return Err(match &compared.name {
            Some(name) => format!("There is nothing here that {name} does not have."),
            None => "There is nothing here that is not committed yet.".to_owned(),
        });
    }
    if asked.adds {
        let saved = saved.ok_or("There is no explanation to add to.")?;
        if saved["tree"] != json!(snapshot.tree) || saved["base"] != json!(snapshot.base) {
            return Err("The files have changed since this explanation was written. Have the change explained again as a whole.".into());
        }
        go_on_with(shelf, key, saved, &asked.wanted);
    } else {
        // What the user asked is theirs: it goes over to the new explanation.
        let questions = saved
            .map(|saved| saved["questions"].clone())
            .filter(Value::is_array);
        store.write_draft(key, |record| {
            if let Some(questions) = questions {
                record["questions"] = questions;
            }
            record["title"] = json!(place.title());
            record["folder"] = json!(place.folder());
            record["root"] = json!(place.root);
            record["from"] = json!(place.branch);
            record["to"] = json!(compared.name);
            record["scope"] = json!(compared.scope.as_str());
            record["base"] = json!(snapshot.base);
            record["tree"] = json!(snapshot.tree);
            record["language"] = json!(asked.language);
            record["source"] = json!("agent");
            if let Some(focus) = &asked.focus {
                record["focus"] = json!(focus);
            }
            for (name, files) in [("withheld", &withheld), ("tooLarge", &snapshot.too_large)] {
                if !files.is_empty() {
                    record[name] = json!(files.iter().take(MAX_NAMED).collect::<Vec<_>>());
                }
            }
            if cut {
                record["partly"] = json!(true);
            }
            record[DIFF_TEXT] = json!(reading::cut(&material.diff_text, ASK_DIFF_LIMIT));
        });
    }
    shelf.changed(key);
    let check_out = async {
        shelf.step(key, Step::Checkout);
        let path = review_repos::new_checkout_path();
        // Known before it is made, so a run stopped in the middle of it is cleaned up too.
        *lock(&bench.checkout) = Some(path.clone());
        let notes = format!("{}/", reading::REVIEW_NOTES_DIR);
        // The notes for the agent get a folder no file of the project is in.
        let kept: crate::vcs::change_snapshot::KeepOut =
            Arc::new(move |path: &str| path.starts_with(&notes) || keep_out(path));
        snapshot.check_out(kept, &path).await.map_err(words)?;
        Ok(path)
    };
    write_parts(shelf, key, asked, &material, &bench.chats, check_out).await
}

/// The scope a saved explanation was written with.
fn scope_of(record: &Value) -> Result<Scope, String> {
    Scope::parse(record["scope"].as_str(), record["to"].as_str())
}

/// Write an explanation that already has its place and tell the user of its end.
async fn run(services: Arc<Services>, place: Place, asked: Asked, scope: Scope, stop: Arc<Notify>) {
    let services = &*services;
    let bench = Bench::default();
    let work = explain(services, &place, &asked, scope, &bench);
    let ended = see_through(shelf(services), &place.key, &asked.wanted, stop, work).await;
    if let Some(result) = ended {
        let (title, body) = notification(&place, &result, english(services).await);
        if let Err(error) = services.host.show_notification(&title, &body, None).await {
            tracing::debug!(%error, "could not tell of an explanation that ended");
        }
    }
    bench.clean(services).await;
}

/// The OS notification of an explanation that ended: its title and body.
fn notification(place: &Place, result: &Result<Value, String>, english: bool) -> (String, String) {
    let title = match (result.is_ok(), english) {
        (true, true) => "Change explained",
        (true, false) => "Değişiklik anlatımı hazır",
        (false, true) => "Change explanation did not finish",
        (false, false) => "Değişiklik anlatımı tamamlanamadı",
    };
    let says = match result {
        Ok(record) => record["parts"]["overview"]["headline"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        Err(error) => reason(error),
    };
    let body = format!("{} · {}\n{says}", place.folder(), place.title());
    (title.to_owned(), body)
}

/// `EXPLAIN_GIT_CHANGES`: start an explanation and answer at once.
pub(super) async fn explain_changes(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let asked = asked(&request)?;
        let scope = Scope::parse(
            request.payload_non_empty_str("scope"),
            request.payload_non_empty_str("base"),
        )?;
        let place = place(&request).await?;
        let store = &ctx.services.change_explanations;
        if asked.adds && store.saved(&place.key).is_none() {
            return Err("There is no explanation to add to.".to_owned());
        }
        let stop = store.start(&place.key, &asked.wanted, &now())?;
        store.step(&place.key, Step::Change, &now());
        let view = store.view(&place.key);
        tokio::spawn(run(Arc::clone(&ctx.services), place, asked, scope, stop));
        Ok(json!({"status": "started", "explanation": view}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// `STOP_GIT_CHANGES_EXPLANATION`: end one that is being written; the parts there are stay.
pub(super) async fn stop_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = place(&request).await.map(
        |place| json!({"status": "ok", "stopped": ctx.services.change_explanations.stop(&place.key)}),
    );
    answer(&ctx, &request, result);
    Ok(())
}

/// `GET_GIT_CHANGES_EXPLANATION`: where the explanation of the branch the folder is on stands.
pub(super) async fn get_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = place(&request).await.map(|place| {
        json!({
            "explanation": ctx.services.change_explanations.view(&place.key),
            "root": place.root,
            "folder": place.folder(),
            "branch": place.branch,
        })
    });
    answer(&ctx, &request, result);
    Ok(())
}

/// `DELETE_GIT_CHANGES_EXPLANATION`: remove a saved explanation from this computer.
pub(super) async fn delete_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let place = place(&request).await?;
        let store = &ctx.services.change_explanations;
        store.delete(&place.key)?;
        shelf(&ctx.services).changed(&place.key);
        Ok(json!({"status": "ok", "explanation": store.view(&place.key)}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// `ASK_GIT_CHANGES_EXPLANATION`: a question of the reader, or their answer to one of the quiz.
pub(super) async fn ask_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let place = place(&request).await?;
        let shelf = shelf(&ctx.services);
        // The diff the explanation was written from: the files may be others by now.
        let diff = async { shelf.store.diff_text(&place.key) };
        answer_reader(shelf, &place.key, &request, diff).await
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

/// Whether the files are still the ones the saved explanation is of.
async fn is_current(services: &Services, place: &Place) -> Result<bool, String> {
    let Some(saved) = services.change_explanations.saved(&place.key) else {
        return Ok(true);
    };
    let compared = compared(&SafeGit::new(), place, scope_of(&saved)?).await?;
    let snapshot = snapshot(services, place, &compared).await?;
    Ok(saved["tree"] == json!(snapshot.tree) && saved["base"] == json!(snapshot.base))
}

/// `CHECK_GIT_CHANGES_EXPLANATION`.
pub(super) async fn check_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = async {
        let place = place(&request).await?;
        let current = is_current(&ctx.services, &place).await?;
        Ok(json!({"status": "ok", "current": current}))
    }
    .await;
    answer(&ctx, &request, result);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::atlassian_explanations::tests::{body, fake, reply_to, request, rig_with};
    use super::super::git_summary::tests::run;
    use super::*;
    use crate::testing::{HostCall, TestRig};
    use std::path::Path;

    const FILE: &str = "src/thumbs.py";
    const BEFORE: &str = "import os\nmagick.run_command('resize')\n";
    const AFTER: &str = "import os\npillow.Thumbnail(out, ds, 'thumbnail')\n";

    /// A repository whose branch `ABC-12-pillow` left `main` with one commit; one more change of it
    /// and a new file are not committed, and neither is a file that holds a secret.
    async fn repository() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        run(at, &["init", "-q", "-b", "main"]).await;
        std::fs::create_dir(at.join("src")).unwrap();
        std::fs::write(at.join(FILE), BEFORE).unwrap();
        std::fs::write(at.join(".env"), "KEY=committed\n").unwrap();
        commit(at, "first").await;
        run(at, &["switch", "-q", "-c", "ABC-12-pillow"]).await;
        std::fs::write(at.join("notes.txt"), "committed on the branch\n").unwrap();
        commit(at, "Pillow replaces ImageMagick").await;
        std::fs::write(at.join(FILE), AFTER).unwrap();
        std::fs::write(at.join("new.txt"), "a new file\n").unwrap();
        std::fs::write(at.join(".env"), "KEY=changed\n").unwrap();
        folder
    }

    fn of(folder: &Path, more: Value) -> Value {
        let mut payload = json!({"workingDir": folder, "language": "Turkish"});
        for (name, value) in more.as_object().into_iter().flatten() {
            payload[name] = value.clone();
        }
        payload
    }

    async fn commit(folder: &Path, message: &str) {
        run(folder, &["add", "."]).await;
        run(folder, &["commit", "-q", "-m", message]).await;
    }

    async fn over(rig: &TestRig, folder: &Path) -> Value {
        tokio::time::timeout(Duration::from_secs(60), async {
            while rig.services.change_explanations.explaining() > 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("in time");
        let answer = request(
            rig,
            MessageType::GET_GIT_CHANGES_EXPLANATION,
            of(folder, json!({})),
        )
        .await;
        body(&answer)["explanation"].clone()
    }

    async fn check(rig: &TestRig, folder: &Path) -> Value {
        let kind = MessageType::CHECK_GIT_CHANGES_EXPLANATION;
        body(&request(rig, kind, of(folder, json!({}))).await)["current"].clone()
    }

    #[tokio::test]
    async fn a_branch_is_explained_with_what_is_not_committed_and_without_its_secrets() {
        let (base, asks) = fake(|message| Some(reply_to(message).to_string())).await;
        let rig = rig_with(&base).await;
        let folder = repository().await;
        let at = folder.path();
        let started = request(
            &rig,
            MessageType::EXPLAIN_GIT_CHANGES,
            of(at, json!({"focus": "neden Pillow"})),
        )
        .await;
        assert_eq!(body(&started)["status"], json!("started"));
        assert_eq!(body(&started)["explanation"]["step"], json!("change"));
        let view = over(&rig, at).await;
        assert_eq!(view["state"], json!("done"), "{view:#}");
        let record = &view["explanation"];
        assert_eq!(record["from"], json!("ABC-12-pillow"));
        assert_eq!(record["title"], json!("ABC-12-pillow"));
        assert_eq!(record["to"], json!("main"));
        assert_eq!(record["scope"], json!("branch"));
        assert_eq!(record["withheld"], json!([".env"]));
        // The code on the page is the file's as it is now, with what is not committed.
        let step = &record["parts"]["flows"]["flows"][0]["steps"][0];
        assert_eq!(step["code"][0]["path"], json!(FILE));
        assert!(step["code"].to_string().contains("pillow.Thumbnail"));
        assert!(step["before"]["code"].to_string().contains("magick"));
        assert!(record.get(DIFF_TEXT).is_none(), "no window is sent it");

        let first = asks.lock().unwrap()[0].clone();
        for told in [
            "ABC-12-pillow",
            "everything this branch holds that main did not",
            "Pillow replaces ImageMagick",
            "committed on the branch",
            "a new file",
            "pillow.Thumbnail",
        ] {
            assert!(first.contains(told), "{told} in {first}");
        }
        assert!(asks.lock().unwrap().iter().all(|ask| !ask.contains("KEY=")));
        let told = rig.host.calls();
        assert!(told.iter().any(|call| matches!(call, HostCall::ShowNotification(title, ..) if title == "Change explained" || title == "Değişiklik anlatımı hazır")), "{told:?}");

        // A question is asked with the diff the explanation was written from.
        let answered = request(
            &rig,
            MessageType::ASK_GIT_CHANGES_EXPLANATION,
            of(at, json!({"question": "Neden?", "place": "Overview"})),
        )
        .await;
        assert_eq!(body(&answered)["status"], json!("ok"));
        let asked = asks.lock().unwrap().last().unwrap().clone();
        assert!(asked.contains("Neden?") && asked.contains("a new file"));
        assert_eq!(
            over(&rig, at).await["explanation"]["questions"][0]["question"],
            json!("Neden?")
        );
    }

    #[tokio::test]
    async fn the_page_knows_when_the_files_are_no_longer_the_explained_ones() {
        let (base, _) = fake(|message| Some(reply_to(message).to_string())).await;
        let rig = rig_with(&base).await;
        let folder = repository().await;
        let at = folder.path();
        request(&rig, MessageType::EXPLAIN_GIT_CHANGES, of(at, json!({}))).await;
        assert_eq!(over(&rig, at).await["state"], json!("done"));
        assert_eq!(check(&rig, at).await, json!(true));
        // To commit the same files changes nothing that was explained.
        run(at, &["add", "new.txt", FILE]).await;
        run(at, &["commit", "-q", "-m", "second"]).await;
        assert_eq!(check(&rig, at).await, json!(true));
        std::fs::write(at.join("new.txt"), "another text\n").unwrap();
        assert_eq!(check(&rig, at).await, json!(false));

        // A part cannot be added to an explanation of other files, and what is there stays.
        let adds = of(at, json!({"parts": ["quiz"]}));
        request(&rig, MessageType::EXPLAIN_GIT_CHANGES, adds).await;
        let view = over(&rig, at).await;
        assert!(view["error"].as_str().unwrap().contains("have changed"));
        assert!(view["explanation"]["parts"]["quiz"].is_object());

        // Another branch of the same folder has none.
        run(at, &["switch", "-q", "-c", "other"]).await;
        assert_eq!(over(&rig, at).await["state"], json!("none"));
    }

    #[tokio::test]
    async fn only_what_is_not_committed_can_be_explained_and_a_branch_can_be_named() {
        let (base, asks) = fake(|message| Some(reply_to(message).to_string())).await;
        let rig = rig_with(&base).await;
        let folder = repository().await;
        let at = folder.path();
        let only = of(at, json!({"scope": "uncommitted"}));
        request(&rig, MessageType::EXPLAIN_GIT_CHANGES, only).await;
        let view = over(&rig, at).await;
        assert_eq!(view["explanation"]["scope"], json!("uncommitted"));
        assert_eq!(view["explanation"]["to"], Value::Null);
        let first = asks.lock().unwrap()[0].clone();
        assert!(first.contains("a new file") && !first.contains("committed on the branch"));

        run(at, &["branch", "older", "main"]).await;
        let named = of(at, json!({"base": "older"}));
        request(&rig, MessageType::EXPLAIN_GIT_CHANGES, named).await;
        assert_eq!(over(&rig, at).await["explanation"]["to"], json!("older"));

        for (name, says) in [("gone", "no branch gone"), ("--all", "no branch --all")] {
            let named = of(at, json!({"base": name}));
            request(&rig, MessageType::EXPLAIN_GIT_CHANGES, named).await;
            let view = over(&rig, at).await;
            assert_eq!(view["state"], json!("failed"));
            assert!(view["error"].as_str().unwrap().contains(says), "{view}");
            // What was written before is still there to read.
            assert_eq!(view["explanation"]["to"], json!("older"));
        }
    }

    #[tokio::test]
    async fn a_folder_without_a_change_and_one_without_git_say_so() {
        let (base, asks) = fake(|message| Some(reply_to(message).to_string())).await;
        let rig = rig_with(&base).await;
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let refused = request(&rig, MessageType::EXPLAIN_GIT_CHANGES, of(at, json!({}))).await;
        assert_eq!(refused.kind, "ERROR", "{:?}", refused.payload);
        run(at, &["init", "-q", "-b", "main"]).await;
        std::fs::write(at.join("a.txt"), "one\n").unwrap();
        commit(at, "first").await;
        request(&rig, MessageType::EXPLAIN_GIT_CHANGES, of(at, json!({}))).await;
        let view = over(&rig, at).await;
        assert_eq!(view["state"], json!("failed"));
        assert!(view["error"].as_str().unwrap().contains("not committed"));
        assert!(asks.lock().unwrap().is_empty());
    }
}
