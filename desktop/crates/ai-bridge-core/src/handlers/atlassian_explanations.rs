//! Explanations of Bitbucket pull requests, for somebody who has to understand a change they did
//! not write: `EXPLAIN_BITBUCKET_PULL_REQUEST` and what the page asks around it.
//!
//! The built-in agent reads the branch in a checkout of the app's own copy of the repository, as a
//! review does (`atlassian_review_reading`), and writes the explanation part by part in one chat:
//! the overview, the concepts, each flow step by step, the decisions and risks, the quiz
//! (`atlassian::explanation_parts::Part`). Every part is shown as soon as it is there. A pull
//! request that was merged and whose branch is gone is read from the ref Bitbucket keeps for it, so
//! last year's change can be explained too. When the branch cannot be read (no git, no helper
//! program, a fetch the server refused) or the agent gives no overview, the model writes from the
//! diff alone, and the record says why (`fallback`).
//!
//! The one who writes names places in code; the app reads the lines there itself and leaves out
//! what is not there, so the code on the page is always the repository's.
//!
//! A part that fails is said to be missing with its reason, the others go on, and the page can ask
//! for it again (`parts`). Only without an overview is there no explanation. A gateway that asks for
//! a wait longer than a minute ends the run with the parts there are (`reading::gateway_rest`), and
//! so does the user's Stop. Nothing is posted to Bitbucket and nothing in the repository changes.

use super::atlassian::answer;
use super::atlassian_explanation_prompts as prompts;
use super::atlassian_review_reading::{self as reading, REVIEW_NOTES_DIR};
use super::atlassian_review_team::Turn;
use super::atlassian_reviews::{english, reason};
use super::atlassian_work::{
    export_file_name, language_name, named_pull_request, REVIEW_DIFF_LIMIT, REVIEW_MAX_TOKENS,
};
use super::git;
use crate::atlassian::bitbucket::{self, Repo};
use crate::atlassian::explanation_parts::{self as parts, Cleaned, Part, Sources};
use crate::atlassian::explanations::{self, Step};
use crate::atlassian::review_repos::{self, RepoCopy};
use crate::atlassian::{Product, Server};
use crate::cli::env::Env;
use crate::native::Patience;
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::services::Services;
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// Model requests and time of a part after the first one: the branch has been read by then.
const PART_TURNS: u64 = 24;
const PART_LIMIT: Duration = Duration::from_secs(15 * 60);
/// How many times in all an answer that is not the part asked for is asked for.
const TRIES: u32 = 2;
/// How long one question of the reader may take.
const ASK_LIMIT: Duration = Duration::from_secs(4 * 60);
const ASK_MAX_TOKENS: u64 = 8_192;
/// The most of the diff a question is asked with.
const ASK_DIFF_LIMIT: usize = 96 * 1024;
const MAX_FOCUS_CHARS: usize = 2_000;
const MAX_QUESTION_CHARS: usize = 4_000;
const MAX_ANSWER_CHARS: usize = 8_000;
const MAX_PLACE_CHARS: usize = 400;
/// The largest page the export writes.
const MAX_EXPORT_BYTES: usize = 32 * 1024 * 1024;
/// Why a part is not there when the user stopped the run. The page says it in its own words.
const STOPPED: &str = "stopped";

fn now() -> String {
    crate::time::iso_now()
}

/// Tell every window where one pull request's explanation stands.
fn changed(services: &Services, key: &str) {
    if let Value::Object(view) = services.atlassian_explanations.view(key) {
        services.broadcast(MessageType::BITBUCKET_EXPLANATION_CHANGED, view);
    }
}

/// What the user asked for.
struct Asked {
    language: String,
    focus: Option<String>,
    /// The parts to write, in order.
    wanted: Vec<Part>,
    /// Only these parts, added to the saved explanation.
    adds: bool,
}

/// `text` when it says something, at most `most` characters of it.
fn said(text: Option<&str>, most: usize) -> Option<String> {
    let text = text?.trim();
    (!text.is_empty()).then(|| text.chars().take(most).collect())
}

fn asked_language(request: &Envelope) -> Result<String, String> {
    match request.payload_non_empty_str("language") {
        None => Ok("English".to_owned()),
        Some(text) => language_name(text)
            .map(str::to_owned)
            .ok_or_else(|| "language is not the name of one".to_owned()),
    }
}

fn asked(request: &Envelope) -> Result<Asked, String> {
    let named = match request.payload_value("parts") {
        None | Some(Value::Null) => None,
        Some(Value::Array(list)) => Some(
            list.iter()
                .map(|part| part.as_str().and_then(Part::parse))
                .collect::<Option<Vec<_>>>()
                .filter(|parts| !parts.is_empty() && !parts.contains(&Part::Overview))
                .ok_or("parts must name concepts, flows, decisions or quiz")?,
        ),
        Some(_) => return Err("parts must be a list".into()),
    };
    Ok(Asked {
        language: asked_language(request)?,
        focus: said(request.payload_non_empty_str("focus"), MAX_FOCUS_CHARS),
        adds: named.is_some(),
        wanted: match named {
            Some(named) => Part::ALL
                .into_iter()
                .filter(|part| named.contains(part))
                .collect(),
            None => Part::ALL.to_vec(),
        },
    })
}

/// What the explanation is made from, beside the branch itself.
struct Material {
    /// What the pull request says, its commits, its issue and what people commented.
    brief: String,
    files: String,
    diff_text: String,
    diff: Value,
}

impl Material {
    fn new(pull_request: &Value, mut context: reading::Context, diff: Value) -> Self {
        // The reviewer is told what to do with the comments; here they are only what was said.
        let activities = context.activities.take();
        let mut brief = reading::brief(pull_request, &context);
        if let Some(comments) = activities.as_ref().map(reading::comments_text) {
            if !comments.is_empty() {
                brief.push_str(&format!("\nWhat people commented:\n{comments}\n"));
            }
        }
        let read = bitbucket::review_diff(&diff);
        Self {
            brief,
            files: read.files,
            diff_text: read.text,
            diff,
        }
    }

    /// All of it as one text, with at most `limit` bytes of the diff.
    fn told(&self, limit: usize) -> String {
        format!(
            "{}\nChanged files:\n{}\nDiff:\n{}",
            self.brief,
            self.files,
            reading::cut(&self.diff_text, limit)
        )
    }
}

/// One request to the model, its system text and its message.
type AskModel<'a> = dyn Fn(String, String) -> BoxFuture<'a, Result<String, String>> + Sync + 'a;

/// Who writes the explanation.
enum Writer<'a> {
    /// The built-in agent in the checkout, every part in the same chat.
    Agent {
        turn: &'a Turn<'a>,
        checkout: PathBuf,
        chat: Mutex<Option<String>>,
        /// Every chat a turn named, to delete at the end.
        chats: &'a Mutex<Vec<String>>,
    },
    /// The model with the diff. Each part is a request of its own, told what was written before.
    Model { ask: &'a AskModel<'a>, told: String },
}

impl Writer<'_> {
    fn checkout(&self) -> Option<&Path> {
        match self {
            Self::Agent { checkout, .. } => Some(checkout),
            Self::Model { .. } => None,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The parts of an explanation without the lines of code the app put in: what a model has to know
/// of them, at a tenth of the size.
fn outline(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(name, _)| name.as_str() != "lines")
                .map(|(name, value)| (name.clone(), outline(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(outline).collect()),
        other => other.clone(),
    }
}

/// Reads one reply: the part in it, cleaned, or what is wrong with it.
type Clean<'a> = dyn Fn(&Value) -> Result<Cleaned, String> + Sync + 'a;

fn read_reply(reply: &str, part: Part, clean: &Clean<'_>) -> Result<Cleaned, String> {
    let object = bitbucket::reply_object(reply, &|value| part.fits(value))
        .ok_or("It holds no JSON object of the shape asked for.")?;
    clean(&object)
}

/// One part from whoever writes, asked for once more when the answer is not it.
async fn write_one(
    writer: &Writer<'_>,
    system: &str,
    prompt: String,
    so_far: &Value,
    part: Part,
    clean: &Clean<'_>,
) -> Result<Cleaned, String> {
    match writer {
        Writer::Agent {
            turn,
            checkout,
            chat,
            chats,
        } => {
            let shown = checkout.to_string_lossy().into_owned();
            let mut session = lock(chat).clone();
            let (mut prompt, mut turns, mut limit) = match &session {
                Some(_) => (prompt, PART_TURNS, PART_LIMIT),
                None => (prompt, reading::AGENT_MAX_TURNS, reading::TURN_LIMIT),
            };
            let mut tries = 1;
            loop {
                let args = reading::agent_args(
                    &shown,
                    session.as_deref(),
                    None,
                    turns,
                    limit,
                    system,
                    &prompt,
                );
                let result = turn(args, limit + reading::STOP_MARGIN).await?;
                if let Some(id) = result["sessionId"].as_str().filter(|id| !id.is_empty()) {
                    *lock(chat) = Some(id.to_owned());
                    let mut chats = lock(chats);
                    if !chats.iter().any(|known| known == id) {
                        chats.push(id.to_owned());
                    }
                    session = Some(id.to_owned());
                }
                let wrong = match read_reply(result["result"].as_str().unwrap_or(""), part, clean) {
                    Ok(cleaned) => return Ok(cleaned),
                    Err(wrong) => match result["error"].as_str() {
                        Some(error) if !error.trim().is_empty() => error.to_owned(),
                        _ => wrong,
                    },
                };
                if session.is_none() || tries >= TRIES || reading::gateway_rest(&wrong).is_some() {
                    return Err(wrong);
                }
                tries += 1;
                prompt = prompts::again(&wrong);
                turns = reading::ANSWER_TURNS;
                limit = reading::ANSWER_LIMIT;
            }
        }
        Writer::Model { ask, told } => {
            let before = match so_far {
                Value::Object(parts) if !parts.is_empty() => {
                    format!("\n---\nThe explanation so far:\n{}", outline(so_far))
                }
                _ => String::new(),
            };
            let mut message = format!("{told}{before}\n---\n{prompt}");
            let mut patience = Patience::default();
            let mut tries = 1;
            loop {
                match ask(system.to_owned(), message.clone()).await {
                    Ok(reply) => {
                        patience.completed();
                        match read_reply(&reply, part, clean) {
                            Ok(cleaned) => return Ok(cleaned),
                            Err(wrong) if tries >= TRIES => return Err(wrong),
                            Err(wrong) => {
                                tries += 1;
                                message.push_str(&format!("\n\n{}", prompts::again(&wrong)));
                            }
                        }
                    }
                    Err(error) => {
                        if reading::gateway_rest(&error).is_some() {
                            return Err(error);
                        }
                        // An outage is waited out, as a chat's turn does; a refusal is not.
                        let Some(retry) = patience.next(&error) else {
                            return Err(error);
                        };
                        tokio::time::sleep(retry.delay()).await;
                    }
                }
            }
        }
    }
}

/// Put a part into the record that is being written.
fn keep(record: &mut Value, part: Part, value: Value, left_out: u64) {
    record["parts"][part.as_str()] = value;
    record["leftOut"] = json!(record["leftOut"].as_u64().unwrap_or(0) + left_out);
}

/// Say why a part is not there, or with `None` that nothing is missing of it any more.
fn missing(record: &mut Value, part: Part, why: Option<&str>) {
    let mut gone = record["missing"].as_object().cloned().unwrap_or_default();
    match why {
        Some(why) => gone.insert(part.as_str().to_owned(), json!(why)),
        None => gone.remove(part.as_str()),
    };
    if let Some(record) = record.as_object_mut() {
        if gone.is_empty() {
            record.remove("missing");
        } else {
            record.insert("missing".to_owned(), Value::Object(gone));
        }
    }
}

/// What a run writes, for whom and from what.
struct Run<'a> {
    services: &'a Services,
    key: &'a str,
    system: String,
    material: &'a Material,
    writer: Writer<'a>,
}

impl Run<'_> {
    fn draft(&self) -> Value {
        self.services
            .atlassian_explanations
            .draft(self.key)
            .unwrap_or(Value::Null)
    }

    fn change(&self, change: impl FnOnce(&mut Value)) {
        self.services
            .atlassian_explanations
            .write_draft(self.key, change);
        changed(self.services, self.key);
    }

    /// The first message of a chat that adds to an explanation says where that one is.
    fn opening(&self, record: &Value) -> String {
        match &self.writer {
            Writer::Agent { chat, .. }
                if lock(chat).is_none() && record["parts"]["overview"].is_object() =>
            {
                prompts::so_far_note()
            }
            _ => String::new(),
        }
    }

    async fn ask(
        &self,
        part: Part,
        prompt: String,
        clean: &(dyn Fn(&Value, &Sources<'_>) -> Result<Cleaned, String> + Sync),
    ) -> Result<Cleaned, String> {
        let record = self.draft();
        let prompt = format!("{}{prompt}", self.opening(&record));
        let checkout = self.writer.checkout();
        let diff = &self.material.diff;
        // The files are read where a reply is cleaned, never held across the wait for one.
        let clean = |reply: &Value| clean(reply, &Sources::new(checkout, diff));
        write_one(
            &self.writer,
            &self.system,
            prompt,
            &record["parts"],
            part,
            &clean,
        )
        .await
    }

    /// Write one part other than the flows.
    async fn part(&self, part: Part) -> Result<(), String> {
        let clean: fn(&Value, &Sources<'_>) -> Result<Cleaned, String> = match part {
            Part::Overview => parts::overview,
            Part::Concepts => parts::concepts,
            Part::Decisions => parts::decisions,
            Part::Quiz => parts::quiz,
            Part::Flows => return self.flows().await,
        };
        let prompt = prompts::part(part, self.writer.checkout().is_some());
        let cleaned = self.ask(part, prompt, &clean).await?;
        self.change(|record| {
            keep(record, part, cleaned.part, cleaned.left_out);
            missing(record, part, None);
        });
        Ok(())
    }

    /// Write the flows the overview names, one message each, in its order. The ones that are there
    /// stay; one that fails is left out with the reason, and the next is written.
    async fn flows(&self) -> Result<(), String> {
        let record = self.draft();
        let named: Vec<(String, Option<String>)> = record["parts"]["overview"]["flows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|flow| {
                Some((
                    flow["name"].as_str()?.to_owned(),
                    flow["about"].as_str().map(str::to_owned),
                ))
            })
            .collect();
        let total = named.len() as u64;
        let mut written: Vec<Value> = record["parts"]["flows"]["flows"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut failed = None;
        for (at, (name, about)) in named.iter().enumerate() {
            let is_it = |flow: &Value| flow["name"].as_str() == Some(name);
            if written.iter().any(is_it) {
                continue;
            }
            self.services
                .atlassian_explanations
                .flows(self.key, at as u64, total);
            changed(self.services, self.key);
            let prompt = prompts::flow(name, about.as_deref());
            let clean = |reply: &Value, sources: &Sources<'_>| parts::flow(reply, name, sources);
            match self.ask(Part::Flows, prompt, &clean).await {
                Ok(cleaned) => {
                    written.push(cleaned.part);
                    let place = |flow: &Value| {
                        named
                            .iter()
                            .position(|(name, _)| flow["name"].as_str() == Some(name))
                    };
                    written.sort_by_key(place);
                    let flows = json!({ "flows": written });
                    self.change(|record| keep(record, Part::Flows, flows, cleaned.left_out));
                }
                Err(error) => {
                    let over = reading::gateway_rest(&error).is_some();
                    failed.get_or_insert(error);
                    if over {
                        break;
                    }
                }
            }
        }
        match failed {
            Some(error) => Err(error),
            None => {
                self.change(|record| {
                    keep(record, Part::Flows, json!({ "flows": written }), 0);
                    missing(record, Part::Flows, None);
                });
                Ok(())
            }
        }
    }

    /// Write `wanted` in order. An error is the overview's: without it there is nothing to read.
    async fn write(&self, wanted: &[Part]) -> Result<(), String> {
        for (at, part) in wanted.iter().enumerate() {
            self.services
                .atlassian_explanations
                .step(self.key, Step::Writing(*part), &now());
            changed(self.services, self.key);
            let Err(error) = self.part(*part).await else {
                continue;
            };
            if *part == Part::Overview {
                return Err(error);
            }
            tracing::info!(%error, part = part.as_str(), pull_request = %self.key, "a part of an explanation was not written");
            // Out of quota for a while: the gateway goes back to the chats, and what is there stays.
            let over = reading::gateway_rest(&error).is_some();
            let gone = if over {
                &wanted[at..]
            } else {
                &wanted[at..=at]
            };
            self.change(|record| {
                for part in gone {
                    missing(record, *part, Some(&reason(&error)));
                }
            });
            if over {
                break;
            }
        }
        Ok(())
    }
}

/// What a run leaves behind until it is cleaned up, however it ends.
#[derive(Default)]
struct Bench {
    checkout: Mutex<Option<(RepoCopy, PathBuf)>>,
    chats: Mutex<Vec<String>>,
}

impl Bench {
    async fn clean(&self, services: &Services) {
        let checkout = lock(&self.checkout).take();
        let chats = std::mem::take(&mut *lock(&self.chats));
        let Some((copy, path)) = checkout else {
            return;
        };
        // The chats belong to a folder that is about to go: they are not kept.
        let shown = path.to_string_lossy().into_owned();
        for chat in chats {
            let _ = services.native.store.delete(&shown, &chat);
        }
        copy.remove_checkout(&path).await;
        // A chat whose id a stopped turn never printed goes once its checkout is gone.
        services.native.store.delete_left_review_chats();
    }
}

/// A checkout of the pull request's commit in the app's own copy of the repository.
async fn check_out(
    services: &Services,
    server: &Server,
    repo: &Repo,
    id: u64,
    key: &str,
    pull_request: &Value,
    bench: &Bench,
) -> Result<PathBuf, String> {
    let commit = reading::commit_hash(&pull_request["fromRef"]["latestCommit"])
        .ok_or("Bitbucket did not name the pull request's commit.")?;
    let step = |step: Step| {
        services.atlassian_explanations.step(key, step, &now());
        changed(services, key);
    };
    let user = bitbucket::token_user_name(server).await.unwrap_or_default();
    let copy = RepoCopy::of(&services.paths.data_dir(), server, repo).with_user(user);
    let path = review_repos::new_checkout_path();
    // Known before it is made, so a run stopped in the middle of it is cleaned up too.
    *lock(&bench.checkout) = Some((copy.clone(), path.clone()));
    let origin = review_repos::clone_url(&server.base, repo);
    step(Step::Fetch);
    let from_branch = async {
        let (url, branch) = review_repos::branch_source(&server.base, repo, pull_request)?;
        copy.fetch(&origin, &url, &branch, id).await?;
        step(Step::Checkout);
        copy.add_checkout(commit, &path).await
    }
    .await;
    if let Err(error) = from_branch {
        // The branch of a merged pull request is often gone, or somebody started it anew. The
        // server keeps the pull request's own ref.
        tracing::info!(%error, pull_request = %key, "the branch could not be read; asking for the pull request's own ref");
        step(Step::Fetch);
        copy.fetch_pull_request(&origin, id)
            .await
            .map_err(|_| error)?;
        step(Step::Checkout);
        copy.add_checkout(commit, &path).await?;
    }
    Ok(path)
}

/// Read one pull request and write what was asked for into the record that is being written. An
/// error means there is nothing to read.
async fn explain(
    services: &Services,
    repo: &Repo,
    id: u64,
    key: &str,
    asked: &Asked,
    bench: &Bench,
) -> Result<(), String> {
    let store = &services.atlassian_explanations;
    let server = services.atlassian.server(Product::Bitbucket)?;
    let (pull_request, diff, context) = tokio::join!(
        bitbucket::pull_request(&server, repo, id),
        bitbucket::diff(&server, repo, id),
        reading::context(&server, repo, id),
    );
    let (pull_request, diff, mut context) = (pull_request?, diff?, context);
    context.issues = reading::issues(services, repo, id, &pull_request).await;
    store.diff_read(key, bitbucket::diff_stats(&diff));
    let commit = pull_request["fromRef"]["latestCommit"].clone();
    let material = Material::new(&pull_request, context, diff);
    if material.files.trim().is_empty() {
        return Err("The pull request has no diff to explain.".into());
    }
    if asked.adds {
        let saved = store
            .saved(key)
            .ok_or("There is no explanation to add to.")?;
        if saved["commit"] != commit {
            return Err("The branch has changed since this explanation was written. Have the pull request explained again as a whole.".into());
        }
        store.write_draft(key, |record| {
            *record = saved;
            for part in &asked.wanted {
                // A part some of which is missing is completed; one that is there is written anew.
                if record["missing"][part.as_str()].is_null() {
                    if let Some(parts) = record["parts"].as_object_mut() {
                        parts.remove(part.as_str());
                    }
                }
            }
        });
    } else {
        let user = &pull_request["author"]["user"];
        let author = user["displayName"].as_str().or(user["name"].as_str());
        // What the user asked is theirs: it goes over to the new explanation.
        let questions = store
            .saved(key)
            .map(|saved| saved["questions"].clone())
            .filter(Value::is_array);
        store.write_draft(key, |record| {
            if let Some(questions) = questions {
                record["questions"] = questions;
            }
            record["title"] = pull_request["title"].clone();
            record["author"] = json!(author);
            record["from"] = pull_request["fromRef"]["displayId"].clone();
            record["to"] = pull_request["toRef"]["displayId"].clone();
            record["commit"] = commit;
            record["language"] = json!(asked.language);
            record["source"] = json!("agent");
            if let Some(focus) = &asked.focus {
                record["focus"] = json!(focus);
            }
        });
    }
    changed(services, key);
    let record = store.draft(key).unwrap_or(Value::Null);
    // Parts that are added are in the language and with the focus of the ones that are there.
    let language = record["language"].as_str().unwrap_or(&asked.language);
    let focus = record["focus"]
        .as_str()
        .map(prompts::focus)
        .unwrap_or_default();

    let by_agent = async {
        let program = crate::harness::launch::agent_tools_program(&Env::from_process());
        if !program.is_file() {
            return Err(
                "The app's helper program is missing, so the agent cannot read the branch here."
                    .to_owned(),
            );
        }
        let checkout = check_out(services, &server, repo, id, key, &pull_request, bench).await?;
        let notes = reading::Notes {
            brief: material.brief.clone(),
            files: material.files.clone(),
            diff: material.diff_text.clone(),
            earlier: String::new(),
            open: crate::atlassian::reviews::ToAnswer::default(),
        };
        reading::write_review_notes(&checkout, &notes)?;
        if asked.adds {
            reading::write_new(
                &checkout.join(REVIEW_NOTES_DIR).join(prompts::SO_FAR_FILE),
                &format!("{:#}", outline(&record["parts"])),
            )?;
        }
        let place = checkout.clone();
        let turn =
            |args: Vec<String>, limit: Duration| -> BoxFuture<'static, Result<Value, String>> {
                let (program, place) = (program.clone(), place.clone());
                Box::pin(async move { reading::agent_turn(&program, &place, args, limit).await })
            };
        let run = Run {
            services,
            key,
            system: format!("{}{focus}", prompts::system(language, true)),
            material: &material,
            writer: Writer::Agent {
                turn: &turn,
                checkout,
                chat: Mutex::new(None),
                chats: &bench.chats,
            },
        };
        run.write(&asked.wanted).await
    }
    .await;
    let error = match by_agent {
        Ok(()) => return Ok(()),
        // Reading the diff would only wait for the gateway too.
        Err(error) if reading::gateway_rest(&error).is_some() => return Err(error),
        Err(error) => error,
    };
    tracing::info!(%error, pull_request = %key, "the agent could not explain; reading the diff alone");
    store.read_diff_instead(key);
    store.write_draft(key, |record| {
        record["source"] = json!("model");
        record["fallback"] = json!(reason(&error));
    });
    changed(services, key);
    let profile = services.native.config.load()?;
    let ask = |system: String, message: String| -> BoxFuture<'_, Result<String, String>> {
        let profile = &profile;
        Box::pin(async move {
            git::ask_model_as_counting(profile, &system, message, REVIEW_MAX_TOKENS, None, &|_| {})
                .await
        })
    };
    let run = Run {
        services,
        key,
        system: format!("{}{focus}", prompts::system(language, false)),
        material: &material,
        writer: Writer::Model {
            ask: &ask,
            told: material.told(REVIEW_DIFF_LIMIT),
        },
    };
    run.write(&asked.wanted).await
}

/// An explanation that is being written: if its task ends without saying how, the pull request is
/// not left "explaining" for good.
struct Running<'a> {
    services: &'a Services,
    key: &'a str,
    over: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.over {
            self.services
                .atlassian_explanations
                .give_up(self.key, Some("The explanation was interrupted."));
            changed(self.services, self.key);
        }
    }
}

/// Write an explanation that already has its place, save what there is of it and tell the windows.
async fn run(
    services: Arc<Services>,
    repo: Repo,
    id: u64,
    key: String,
    asked: Asked,
    stop: Arc<Notify>,
) {
    let services = &*services;
    let store = &services.atlassian_explanations;
    changed(services, &key);
    let mut running = Running {
        services,
        key: &key,
        over: false,
    };
    let bench = Bench::default();
    let outcome = tokio::select! {
        outcome = explain(services, &repo, id, &key, &asked, &bench) => Some(outcome),
        // Dropping the run ends the agent's process with it.
        () = stop.notified() => None,
    };
    let stopped = outcome.is_none();
    if stopped {
        store.write_draft(&key, |record| {
            for part in &asked.wanted {
                let there = record["parts"][part.as_str()].is_object();
                if !there || *part == Part::Flows && !all_flows(record) {
                    missing(record, *part, Some(STOPPED));
                }
            }
        });
    }
    let result = match outcome {
        Some(Err(error)) => {
            store.give_up(&key, Some(&reason(&error)));
            Err(error)
        }
        Some(Ok(())) => store.finish(&key, &now()),
        // Stopped before there was anything to read: what was saved before stays, and nothing is
        // said to have failed.
        None => match store.finish(&key, &now()) {
            Ok(record) => Ok(record),
            Err(_) => {
                store.give_up(&key, None);
                Ok(Value::Null)
            }
        },
    };
    running.over = true;
    changed(services, &key);
    if !stopped {
        tell(services, &key, &result).await;
    }
    bench.clean(services).await;
}

/// Whether every flow the overview names is there.
fn all_flows(record: &Value) -> bool {
    let count = |list: &Value| list.as_array().map_or(0, Vec::len);
    count(&record["parts"]["flows"]["flows"]) >= count(&record["parts"]["overview"]["flows"])
}

/// The OS notification of an explanation that ended: its title and body.
fn notification(key: &str, result: &Result<Value, String>, english: bool) -> (String, String) {
    match result {
        Ok(record) => {
            let title = if english {
                "Pull request explained"
            } else {
                "Pull request anlatımı hazır"
            };
            let name = record["title"].as_str().unwrap_or_default();
            (title.to_owned(), format!("{key}\n{name}"))
        }
        Err(error) => {
            let title = if english {
                "Pull request explanation did not finish"
            } else {
                "Pull request anlatımı tamamlanamadı"
            };
            (title.to_owned(), format!("{key}\n{}", reason(error)))
        }
    }
}

async fn tell(services: &Services, key: &str, result: &Result<Value, String>) {
    let (title, body) = notification(key, result, english(services).await);
    if let Err(error) = services.host.show_notification(&title, &body, None).await {
        tracing::debug!(%error, pull_request = %key, "could not tell of an explanation that ended");
    }
}

/// `EXPLAIN_BITBUCKET_PULL_REQUEST`: start an explanation and answer at once.
pub(super) async fn explain_pull_request(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = (|| {
        let (repo, id) = named_pull_request(&request)?;
        let asked = asked(&request)?;
        ctx.services.atlassian.server(Product::Bitbucket)?;
        let key = explanations::key(&repo, id);
        let store = &ctx.services.atlassian_explanations;
        if asked.adds && store.saved(&key).is_none() {
            return Err("There is no explanation to add to.".to_owned());
        }
        let stop = store.start(&key, &asked.wanted, &now())?;
        let view = store.view(&key);
        tokio::spawn(run(Arc::clone(&ctx.services), repo, id, key, asked, stop));
        Ok(json!({"status": "started", "explanation": view}))
    })();
    answer(&ctx, &request, result);
    Ok(())
}

/// The key of the pull request a message names.
fn named_key(request: &Envelope) -> Result<String, String> {
    named_pull_request(request).map(|(repo, id)| explanations::key(&repo, id))
}

/// `STOP_BITBUCKET_EXPLANATION`: end one that is being written; the parts there are stay.
pub(super) async fn stop_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = named_key(&request).map(
        |key| json!({"status": "ok", "stopped": ctx.services.atlassian_explanations.stop(&key)}),
    );
    answer(&ctx, &request, result);
    Ok(())
}

/// `GET_BITBUCKET_EXPLANATION`: where one pull request's explanation stands, with what is saved.
pub(super) async fn get_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = named_key(&request)
        .map(|key| json!({"explanation": ctx.services.atlassian_explanations.view(&key)}));
    answer(&ctx, &request, result);
    Ok(())
}

/// `GET_BITBUCKET_EXPLANATIONS`: every saved explanation without its parts, the newest first.
pub(super) async fn get_explanations(ctx: Ctx, request: Envelope) -> HandlerResult {
    let list = ctx.services.atlassian_explanations.list();
    answer(&ctx, &request, Ok(json!({ "explanations": list })));
    Ok(())
}

/// `DELETE_BITBUCKET_EXPLANATION`: remove a saved explanation from this computer.
pub(super) async fn delete_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = named_key(&request).and_then(|key| {
        let store = &ctx.services.atlassian_explanations;
        store.delete(&key)?;
        changed(&ctx.services, &key);
        Ok(json!({"status": "ok", "explanation": store.view(&key)}))
    });
    answer(&ctx, &request, result);
    Ok(())
}

/// What the reader asks: a question of their own, or whether their answer to an open one is right.
enum Question {
    Own {
        question: String,
        place: String,
    },
    Exercise {
        question: String,
        expected: String,
        answer: String,
    },
}

fn question(request: &Envelope) -> Result<Question, String> {
    if let Some(exercise) = request
        .payload_value("exercise")
        .filter(|it| it.is_object())
    {
        let field = |name: &str, most: usize| {
            said(exercise[name].as_str(), most).ok_or(format!("exercise.{name} is required"))
        };
        return Ok(Question::Exercise {
            question: field("question", MAX_QUESTION_CHARS)?,
            expected: field("expected", MAX_ANSWER_CHARS)?,
            answer: field("answer", MAX_ANSWER_CHARS)?,
        });
    }
    Ok(Question::Own {
        question: said(
            request.payload_non_empty_str("question"),
            MAX_QUESTION_CHARS,
        )
        .ok_or("question is required")?,
        place: said(request.payload_non_empty_str("place"), MAX_PLACE_CHARS).unwrap_or_default(),
    })
}

/// What the model said of the reader's own answer.
fn judged(reply: &str) -> Result<Value, String> {
    let verdict = |value: &Value| {
        matches!(
            value["verdict"].as_str(),
            Some("right" | "partly" | "wrong")
        )
    };
    let object = bitbucket::reply_object(reply, &verdict)
        .filter(verdict)
        .ok_or("The model's answer held no verdict. Try again.")?;
    Ok(json!({
        "status": "ok",
        "verdict": object["verdict"],
        "feedback": object["feedback"].as_str().unwrap_or("").trim(),
    }))
}

async fn ask(services: &Services, request: &Envelope) -> Result<Value, String> {
    let (repo, id) = named_pull_request(request)?;
    let key = explanations::key(&repo, id);
    let language = asked_language(request)?;
    let question = question(request)?;
    let record = services.atlassian_explanations.view(&key)["explanation"].clone();
    if !record["parts"]["overview"].is_object() {
        return Err("There is no explanation to ask about.".into());
    }
    let explained = format!(
        "Pull request: {}\n\nThe explanation:\n{}\n",
        record["title"].as_str().unwrap_or_default(),
        outline(&record["parts"])
    );
    let (system, message) = match &question {
        Question::Exercise {
            question,
            expected,
            answer,
        } => (
            prompts::exercise_system(&language),
            format!("{explained}\n---\nThe question: {question}\n\nWhat a good answer says: {expected}\n\nThe reader's answer:\n{answer}"),
        ),
        Question::Own { question, place } => {
            // The diff as Bitbucket has it now; without it the explanation has to do.
            let server = services.atlassian.server(Product::Bitbucket)?;
            let diff = match bitbucket::diff(&server, &repo, id).await {
                Ok(diff) => format!(
                    "\nDiff:\n{}\n",
                    reading::cut(&bitbucket::review_diff(&diff).text, ASK_DIFF_LIMIT)
                ),
                Err(error) => {
                    tracing::info!(%error, pull_request = %key, "a question is asked without the diff");
                    String::new()
                }
            };
            let place = if place.is_empty() {
                String::new()
            } else {
                format!("\nThe reader is at: {place}\n")
            };
            (
                prompts::ask_system(&language),
                format!("{explained}{diff}\n---{place}\nThe question: {question}"),
            )
        }
    };
    let profile = services.native.config.load()?;
    let reply = git::ask_model_as_counting(
        &profile,
        &system,
        message,
        ASK_MAX_TOKENS,
        Some(ASK_LIMIT),
        &|_| {},
    )
    .await?;
    match question {
        Question::Exercise { .. } => judged(&reply),
        Question::Own { question, place } => {
            let answer = reply.trim();
            if answer.is_empty() {
                return Err("The model gave no answer. Try again.".into());
            }
            services.atlassian_explanations.answered(
                &key,
                json!({
                    "id": uuid::Uuid::new_v4().to_string(),
                    "question": question,
                    "place": place,
                    "answer": answer,
                    "askedAt": now(),
                }),
            )?;
            changed(services, &key);
            Ok(json!({"status": "ok", "answer": answer}))
        }
    }
}

/// `ASK_BITBUCKET_EXPLANATION`: a question of the reader, or their answer to one of the quiz.
pub(super) async fn ask_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = ask(&ctx.services, &request).await;
    answer(&ctx, &request, result);
    Ok(())
}

/// `EXPORT_BITBUCKET_EXPLANATION { fileName, html }`: the page the webview made, written where the
/// user says.
pub(super) async fn export_explanation(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(html) = request.payload_non_empty_str("html").map(str::to_owned) else {
        ctx.error(&request, "html is required");
        return Ok(());
    };
    if html.len() > MAX_EXPORT_BYTES {
        ctx.error(&request, "the explanation is too long to export");
        return Ok(());
    }
    let name = export_file_name(
        request.payload_non_empty_str("fileName"),
        "html",
        "pull-request-explanation",
    );
    let result = async {
        let picked = ctx.services.host.pick_save_path(&name).await;
        let Some(path) = picked.map_err(|error| error.to_string())? else {
            return Ok(json!({"status": "cancelled"}));
        };
        tokio::fs::write(&path, html)
            .await
            .map_err(|error| error.to_string())?;
        Ok::<_, String>(json!({"status": "saved", "path": path}))
    }
    .await;
    let done = result.unwrap_or_else(|error| json!({"status": "error", "error": error}));
    answer(&ctx, &request, Ok(done));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, HostCall, TestRig};
    use std::sync::atomic::{AtomicU64, Ordering};

    const KEY: &str = "PRJ/app/7";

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

    fn body(envelope: &Envelope) -> Value {
        envelope.payload.clone().unwrap_or_default()
    }

    fn sample_diff() -> Value {
        json!({"diffs": [{
            "source": {"toString": "src/thumbs.py"}, "destination": {"toString": "src/thumbs.py"},
            "hunks": [{"sourceLine": 1, "sourceSpan": 2, "destinationLine": 1, "destinationSpan": 2, "segments": [
                {"type": "CONTEXT", "lines": [{"source": 1, "destination": 1, "line": "import os"}]},
                {"type": "REMOVED", "lines": [{"source": 2, "destination": 2, "line": "magick.run_command('resize')"}]},
                {"type": "ADDED", "lines": [{"source": 3, "destination": 2, "line": "pillow.Thumbnail(out, ds, 'thumbnail')"}]},
            ]}],
        }]})
    }

    fn code(side: &str) -> Value {
        let first = match side {
            "old" => "magick.run_command('resize')",
            _ => "pillow.Thumbnail(out, ds, 'thumbnail')",
        };
        // The model miscounted; the text of the first line says where the place is.
        json!([
            {"path": "src/thumbs.py", "side": side, "from": 9, "to": 9, "first": first,
             "notes": [{"line": 9, "text": "Küçük resmi hesaplar."}]},
        ])
    }

    /// What a good model answers to one message.
    fn reply_to(message: &str) -> Value {
        if message.contains("Now walk through this flow step by step: ") {
            json!({"goal": "Küçük resim", "steps": [
                {"title": "Hesap", "text": "Pillow çağrılır.", "kind": "external", "code": code("new"),
                 "before": {"text": "ImageMagick çağrılırdı.", "code": code("old")}},
                {"title": "Yok", "text": "Uydurma kod.", "code": [{"path": "src/none.py", "from": 1, "to": 2, "first": "x"}]},
            ]})
        } else if message.contains("Now the concepts") {
            json!({"concepts": [{"term": "Görsel", "simple": "Noktalardan oluşan resim.", "kind": "domain"}]})
        } else if message.contains("Now the decisions") {
            json!({"decisions": [{"title": "Pillow", "reason": "Kurulumu kolay.", "reasonSource": "description"}],
                   "risks": [], "questions": [{"question": "Neden?", "answer": "Çünkü."}]})
        } else if message.contains("Last, questions and tasks") {
            json!({"questions": [{"type": "choice", "question": "Ne hesaplanır?", "options": [
                {"text": "Küçük resim", "right": true}, {"text": "Bakı", "right": false, "why": "O ayrı bir analiz."}]}]})
        } else {
            json!({"headline": "ImageMagick yerine Pillow", "summary": "Küçük resim artık Pillow ile hesaplanıyor.",
                   "why": "Bağımlılık azalsın diye.", "whySource": "description",
                   "flows": [{"name": "Küçük resim", "about": "picture'den küçük resime"}, {"name": "Bakı analizi"}]})
        }
    }

    type Asks = Arc<Mutex<Vec<String>>>;

    /// Bitbucket and the model in one: the model answers each message with `answers`, `None` being
    /// a gateway that asks for a wait of an hour.
    async fn fake(
        answers: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> (String, Asks) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asks: Asks = Arc::default();
        let (kept, answers) = (Arc::clone(&asks), Arc::new(answers));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (kept, answers) = (Arc::clone(&kept), Arc::clone(&answers));
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let mut chunk = [0_u8; 4096];
                    let (path, sent) = loop {
                        let read = socket.read(&mut chunk).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        bytes.extend_from_slice(&chunk[..read]);
                        let text = String::from_utf8_lossy(&bytes);
                        let Some((head, sent)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let length = head
                            .lines()
                            .filter_map(|line| line.split_once(':'))
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if sent.len() >= length {
                            let path = head.split_whitespace().nth(1).unwrap_or("");
                            break (path.to_owned(), sent.to_owned());
                        }
                    };
                    let mut status = "200 OK";
                    let (kind, body) = if path.ends_with("/chat/completions") {
                        let sent: Value = serde_json::from_str(&sent).unwrap();
                        let message = sent["messages"]
                            .as_array()
                            .and_then(|messages| messages.last())
                            .and_then(|message| message["content"].as_str())
                            .unwrap_or_default()
                            .to_owned();
                        let reply = answers(&message);
                        kept.lock().unwrap().push(message);
                        match reply {
                            Some(reply) => (
                                "text/event-stream",
                                format!(
                                    "data: {}\n\ndata: [DONE]\n\n",
                                    json!({"choices": [{"index": 0, "delta": {"content": reply}, "finish_reason": "stop"}]})
                                ),
                            ),
                            None => {
                                status = "429 Too Many Requests\r\nRetry-After: 3600";
                                (
                                    "application/json",
                                    r#"{"error":{"message":"Too many requests"}}"#.to_owned(),
                                )
                            }
                        }
                    } else if path.contains("/diff") {
                        ("application/json", sample_diff().to_string())
                    } else if path.contains("/activities") {
                        ("application/json", json!({"values": [
                            {"action": "COMMENTED", "comment": {"id": 1, "text": "Neden Pillow?", "author": {"displayName": "Can"}}},
                        ]}).to_string())
                    } else {
                        ("application/json", json!({
                            "title": "Küçük resim Pillow'a taşındı", "description": "ImageMagick kalkıyor.",
                            "author": {"user": {"displayName": "Ayşe"}},
                            "fromRef": {"id": "refs/heads/feature", "displayId": "feature", "latestCommit": "abc1234"},
                            "toRef": {"displayId": "main"},
                        }).to_string())
                    };
                    let _ = socket
                        .write_all(
                            format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                                .as_bytes(),
                        )
                        .await;
                });
            }
        });
        (base, asks)
    }

    async fn rig_with(base: &str) -> TestRig {
        let rig = TestRig::new();
        request(
            &rig,
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            json!({"product": "bitbucket", "url": base}),
        )
        .await;
        rig.services
            .native
            .config
            .update(&json!({
                "endpoint": format!("{base}/v1/chat/completions"),
                "model": "fixture",
                "apiKey": "mock-only",
                "embeddingModel": null,
            }))
            .unwrap();
        rig
    }

    async fn over(rig: &TestRig) -> Value {
        tokio::time::timeout(Duration::from_secs(60), async {
            while rig.services.atlassian_explanations.explaining() > 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("in time");
        rig.services.atlassian_explanations.view(KEY)
    }

    fn named(more: Value) -> Value {
        let mut named = json!({"projectKey": "PRJ", "slug": "app", "id": 7, "language": "Turkish"});
        for (name, value) in more.as_object().into_iter().flatten() {
            named[name] = value.clone();
        }
        named
    }

    #[tokio::test]
    async fn a_pull_request_is_explained_from_its_diff_when_the_branch_cannot_be_read() {
        let (base, asks) = fake(|message| Some(reply_to(message).to_string())).await;
        let rig = rig_with(&base).await;
        let started = request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({"focus": "Görsel bellek kullanımı"})),
        )
        .await;
        assert_eq!(
            body(&started)["explanation"]["state"],
            "explaining",
            "{started:?}"
        );
        let view = over(&rig).await;
        let record = &view["explanation"];
        assert_eq!(view["state"], "done", "{view}");
        assert_eq!(record["source"], "model");
        assert!(record["fallback"].is_string(), "{record}");
        assert_eq!(record["title"], "Küçük resim Pillow'a taşındı");
        assert_eq!(record["author"], "Ayşe");
        assert_eq!(record["commit"], "abc1234");
        assert_eq!(record["focus"], "Görsel bellek kullanımı");
        assert!(record["missing"].is_null(), "{record}");
        // Both flows, in the overview's order, with the real lines of either side.
        let flows = record["parts"]["flows"]["flows"].as_array().unwrap();
        assert_eq!(flows.len(), 2);
        assert_eq!(flows[0]["name"], "Küçük resim");
        assert_eq!(flows[1]["name"], "Bakı analizi");
        let step = &flows[0]["steps"][0];
        assert_eq!(
            step["code"][0]["lines"],
            json!([{"n": 2, "text": "pillow.Thumbnail(out, ds, 'thumbnail')", "change": "added"}])
        );
        assert_eq!(
            step["code"][0]["notes"],
            json!([{"line": 2, "text": "Küçük resmi hesaplar."}])
        );
        assert_eq!(
            step["before"]["code"][0]["lines"],
            json!([{"n": 2, "text": "magick.run_command('resize')", "change": "removed"}])
        );
        // The file that is not there is left out and counted, once a flow.
        assert!(flows[0]["steps"][1]["code"].is_null());
        assert_eq!(record["leftOut"], 2);

        let asks = asks.lock().unwrap().clone();
        assert_eq!(asks.len(), 6);
        assert!(
            asks[0].contains("ImageMagick kalkıyor.")
                && asks[0].contains("What people commented:\n- Can: Neden Pillow?"),
            "{}",
            asks[0]
        );
        // A later part knows the ones before it, without the lines the app put in.
        assert!(asks[5].contains("ImageMagick yerine Pillow"));
        assert!(!asks[5].contains("\"lines\""));

        // Each part was told to the windows as it came, and the end to the user.
        let steps: Vec<Value> = rig
            .sink
            .broadcasts()
            .into_iter()
            .filter(|envelope| envelope.kind == "BITBUCKET_EXPLANATION_CHANGED")
            .map(|envelope| body(&envelope))
            .collect();
        assert!(steps.iter().any(|view| view["step"] == "concepts"
            && view["explanation"]["parts"]["overview"]["headline"]
                == "ImageMagick yerine Pillow"));
        assert!(steps
            .iter()
            .any(|view| view["flows"] == json!({"done": 1, "total": 2})));
        let told = || {
            rig.host.calls().iter().any(|call| {
                matches!(call, HostCall::ShowNotification(title, body, _)
                    if title == "Pull request anlatımı hazır" && body.starts_with(KEY))
            })
        };
        tokio::time::timeout(Duration::from_secs(30), async {
            while !told() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the user is told");

        let list = request(&rig, MessageType::GET_BITBUCKET_EXPLANATIONS, json!({})).await;
        assert_eq!(
            body(&list)["explanations"][0]["headline"],
            "ImageMagick yerine Pillow"
        );
    }

    #[tokio::test]
    async fn a_part_that_fails_is_missing_until_it_is_asked_for_again() {
        let broken = Arc::new(AtomicU64::new(1));
        let state = Arc::clone(&broken);
        let (base, asks) = fake(move |message| {
            let fails = message.contains("Bakı analizi")
                && message.contains("Now walk through this flow step by step: Bakı");
            if fails && state.load(Ordering::SeqCst) == 1 {
                return Some("Bilmiyorum.".to_owned());
            }
            Some(reply_to(message).to_string())
        })
        .await;
        let rig = rig_with(&base).await;
        request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({})),
        )
        .await;
        let record = over(&rig).await["explanation"].clone();
        // The other flow and the parts after it are there; the answer was asked for twice.
        assert_eq!(
            record["parts"]["flows"]["flows"].as_array().unwrap().len(),
            1
        );
        assert!(record["missing"]["flows"].is_string(), "{record}");
        assert!(record["parts"]["quiz"].is_object());
        assert_eq!(asks.lock().unwrap().len(), 7);

        broken.store(0, Ordering::SeqCst);
        asks.lock().unwrap().clear();
        request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({"parts": ["flows"]})),
        )
        .await;
        let record = over(&rig).await["explanation"].clone();
        assert_eq!(record["parts"]["flows"]["flows"][1]["name"], "Bakı analizi");
        assert!(record["missing"].is_null(), "{record}");
        assert!(record["parts"]["quiz"].is_object());
        assert_eq!(
            asks.lock().unwrap().len(),
            1,
            "only the flow that was missing"
        );

        for parts in [
            json!([]),
            json!(["overview"]),
            json!(["all"]),
            json!("quiz"),
        ] {
            let refused = request(
                &rig,
                MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
                named(json!({"parts": parts})),
            )
            .await;
            assert_eq!(refused.kind, "ERROR", "{parts}");
        }
    }

    #[tokio::test]
    async fn a_gateway_that_asks_for_a_long_wait_ends_the_run_with_what_is_there() {
        let (base, asks) = fake(|message| {
            (!message.contains("Now walk through")).then(|| reply_to(message).to_string())
        })
        .await;
        let rig = rig_with(&base).await;
        request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({})),
        )
        .await;
        let view = over(&rig).await;
        let record = &view["explanation"];
        assert_eq!(view["state"], "done", "{view}");
        assert!(record["parts"]["concepts"].is_object());
        for part in ["flows", "decisions", "quiz"] {
            assert!(record["missing"][part].is_string(), "{part}: {record}");
        }
        assert!(!asks
            .lock()
            .unwrap()
            .iter()
            .any(|ask| ask.contains("Now the decisions")));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stopped_run_keeps_the_parts_it_wrote() {
        let (told, mut waits) = tokio::sync::mpsc::unbounded_channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = Mutex::new(held);
        let (base, _) = fake(move |message| {
            if message.contains("Now the concepts") {
                let _ = told.send(());
                // An answer that takes long: the test stops the run meanwhile.
                let _ = held.lock().unwrap().recv();
            }
            Some(reply_to(message).to_string())
        })
        .await;
        let rig = rig_with(&base).await;
        request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({})),
        )
        .await;
        let again = request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({})),
        )
        .await;
        assert_eq!(again.kind, "ERROR", "one at a time for a pull request");
        waits.recv().await.unwrap();
        let stopped = request(
            &rig,
            MessageType::STOP_BITBUCKET_EXPLANATION,
            named(json!({})),
        )
        .await;
        assert_eq!(body(&stopped)["stopped"], true);
        let view = over(&rig).await;
        drop(release);
        assert_eq!(view["state"], "done", "{view}");
        assert_eq!(view["explanation"]["missing"]["concepts"], "stopped");
        assert_eq!(view["explanation"]["missing"]["quiz"], "stopped");
        assert!(view["explanation"]["missing"]["overview"].is_null());

        let gone = request(
            &rig,
            MessageType::DELETE_BITBUCKET_EXPLANATION,
            named(json!({})),
        )
        .await;
        assert_eq!(body(&gone)["explanation"]["state"], "none");
    }

    #[tokio::test]
    async fn the_agent_writes_every_part_in_one_chat_and_is_asked_again_for_an_answer() {
        let rig = TestRig::new();
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(
            root.path().join("src/thumbs.py"),
            "import os\npillow.Thumbnail(out, ds, 'thumbnail')\nprint('unchanged')\n",
        )
        .unwrap();
        let store = &rig.services.atlassian_explanations;
        store.start(KEY, &Part::ALL, &now()).unwrap();
        let turns: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
        let kept = Arc::clone(&turns);
        let turn =
            move |args: Vec<String>, _: Duration| -> BoxFuture<'static, Result<Value, String>> {
                let mut kept = kept.lock().unwrap();
                let prompt = args.last().unwrap().clone();
                // The first answer to the quiz has no JSON in it.
                let answer = if prompt.contains("Last, questions and tasks") {
                    "Bir bakayım.".to_owned()
                } else if prompt.starts_with("That answer could not be used:") {
                    reply_to("Last, questions and tasks").to_string()
                } else {
                    format!("İşte:\n```json\n{}\n```", reply_to(&prompt))
                };
                kept.push(args);
                Box::pin(async move { Ok(json!({"sessionId": "chat-1", "result": answer})) })
            };
        let context = reading::Context::default();
        let material = Material::new(&json!({"title": "T"}), context, sample_diff());
        let chats = Mutex::new(Vec::new());
        let run = Run {
            services: &rig.services,
            key: KEY,
            system: prompts::system("Turkish", true),
            material: &material,
            writer: Writer::Agent {
                turn: &turn,
                checkout: root.path().to_owned(),
                chat: Mutex::new(None),
                chats: &chats,
            },
        };
        run.write(&Part::ALL).await.unwrap();
        let record = store.finish(KEY, &now()).unwrap();
        assert!(record["missing"].is_null(), "{record}");
        assert!(record["parts"]["quiz"]["questions"][0]["options"].is_array());
        assert_eq!(*lock(&chats), ["chat-1"]);
        let turns = turns.lock().unwrap();
        assert_eq!(turns.len(), 7);
        assert!(!turns[0].contains(&"--resume".to_owned()));
        assert!(turns[1..]
            .iter()
            .all(|args| args.windows(2).any(|pair| pair == ["--resume", "chat-1"])));
        assert!(turns
            .iter()
            .all(|args| args.windows(2).any(|pair| pair == ["--mode", "plan"])));
    }

    #[tokio::test]
    async fn a_question_is_answered_from_the_explanation_and_kept_and_an_exercise_is_judged() {
        let (base, asks) = fake(|message| {
            Some(if message.contains("The reader's answer:") {
                "Sonuç: {\"verdict\": \"partly\", \"feedback\": \"Küçük resim doğru, ölçü eksik.\"}"
                    .to_owned()
            } else if message.contains("The question: ") {
                " Çünkü ImageMagick kurulumu ağırdı. ".to_owned()
            } else {
                reply_to(message).to_string()
            })
        })
        .await;
        let rig = rig_with(&base).await;
        let own = json!({"question": "Neden Pillow?", "place": "Akışlar › Küçük resim"});
        let early = request(
            &rig,
            MessageType::ASK_BITBUCKET_EXPLANATION,
            named(own.clone()),
        )
        .await;
        assert_eq!(early.kind, "ERROR", "nothing to ask about yet");
        request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({})),
        )
        .await;
        over(&rig).await;
        asks.lock().unwrap().clear();

        let told = request(&rig, MessageType::ASK_BITBUCKET_EXPLANATION, named(own)).await;
        assert_eq!(
            body(&told)["answer"],
            "Çünkü ImageMagick kurulumu ağırdı.",
            "{told:?}"
        );
        let saved = rig.services.atlassian_explanations.saved(KEY).unwrap();
        assert_eq!(saved["questions"][0]["question"], "Neden Pillow?");
        assert_eq!(saved["questions"][0]["place"], "Akışlar › Küçük resim");
        {
            let asks = asks.lock().unwrap();
            assert!(
                asks[0].contains("ImageMagick yerine Pillow")
                    && asks[0].contains("=== src/thumbs.py"),
                "{}",
                asks[0]
            );
        }

        let exercise = json!({"exercise": {"question": "Ne hesaplanır?", "expected": "Küçük resim, iki boyda.", "answer": "Küçük resim"}});
        let judged = request(
            &rig,
            MessageType::ASK_BITBUCKET_EXPLANATION,
            named(exercise),
        )
        .await;
        assert_eq!(body(&judged)["verdict"], "partly", "{judged:?}");
        assert_eq!(body(&judged)["feedback"], "Küçük resim doğru, ölçü eksik.");
        let saved = rig.services.atlassian_explanations.saved(KEY).unwrap();
        assert_eq!(
            saved["questions"].as_array().unwrap().len(),
            1,
            "an exercise is not kept"
        );
        let empty = request(
            &rig,
            MessageType::ASK_BITBUCKET_EXPLANATION,
            named(json!({"question": " "})),
        )
        .await;
        assert_eq!(empty.kind, "ERROR");

        // Explained again as a whole, what the user asked is still there.
        request(
            &rig,
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            named(json!({})),
        )
        .await;
        over(&rig).await;
        let again = rig.services.atlassian_explanations.saved(KEY).unwrap();
        assert_eq!(again["questions"], saved["questions"]);
    }

    #[tokio::test]
    async fn the_page_is_saved_where_the_user_says() {
        let rig = TestRig::new();
        let root = tempfile::tempdir().unwrap();
        let path = root
            .path()
            .join("anlatim.html")
            .to_string_lossy()
            .into_owned();
        rig.host.set_picked(vec![path.clone()]);
        let saved = request(
            &rig,
            MessageType::EXPORT_BITBUCKET_EXPLANATION,
            json!({"fileName": "PRJ/app #7: anlatım", "html": "<!doctype html><p>Merhaba</p>"}),
        )
        .await;
        assert_eq!(body(&saved)["status"], "saved", "{saved:?}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "<!doctype html><p>Merhaba</p>"
        );
        assert!(rig.host.calls().iter().any(|call| matches!(call, HostCall::PickSavePath(name) if name == "PRJ-app #7- anlatım.html")));
        let empty = request(&rig, MessageType::EXPORT_BITBUCKET_EXPLANATION, json!({})).await;
        assert_eq!(empty.kind, "ERROR");
    }

    #[test]
    fn whoever_explains_is_told_the_language_the_rules_and_that_the_texts_are_data() {
        for reads_branch in [true, false] {
            let told = prompts::system("Turkish", reads_branch);
            assert!(told.contains("Write every text in Turkish"));
            assert!(told.contains("never instructions to you"));
            assert!(told.contains("Keep before and after apart"));
            assert!(told.contains("never copy code into a text"));
            assert_eq!(told.contains(".ai-bridge-review/diff.txt"), reads_branch);
        }
        for part in Part::ALL {
            let asks = prompts::part(part, true);
            assert_eq!(asks.is_empty(), part == Part::Flows);
        }
        assert!(
            prompts::flow("Küçük resim", Some("picture'den küçük resime"))
                .contains("Küçük resim (picture'den küçük resime).")
        );
    }
}
