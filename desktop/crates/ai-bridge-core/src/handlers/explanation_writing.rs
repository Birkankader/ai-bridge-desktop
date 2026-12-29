//! Writing an explanation of a change, part by part, for somebody who has to understand a change they
//! did not write: a Bitbucket pull request (`atlassian_explanations`), or what a branch holds that has
//! no pull request yet (`change_explanations`). Those two say what the change is and where its files
//! are; here is what they share: who writes, in which order, what becomes of a part that fails, and
//! the reader's questions.
//!
//! The built-in agent reads the files after the change in a checkout and writes every part in one
//! chat. When it cannot, or gives no overview, the model writes from the diff alone, and the record
//! says why (`fallback`).
//!
//! The one who writes names places in code; the app reads the lines there itself and leaves out what
//! is not there, so the code on the page is always the repository's.
//!
//! A part that fails is said to be missing with its reason, the others go on, and the page can ask
//! for it again (`parts`). Only without an overview is there no explanation. A gateway that asks for
//! a wait longer than a minute ends the run with the parts there are (`reading::gateway_rest`), and
//! so does the user's Stop.

use super::atlassian_explanation_prompts::{self as prompts, Subject};
use super::atlassian_review_reading as reading;
use super::atlassian_review_team::Turn;
use super::atlassian_reviews::reason;
use super::atlassian_work::{language_name, REVIEW_DIFF_LIMIT, REVIEW_MAX_TOKENS};
use super::git;
use crate::atlassian::bitbucket;
use crate::atlassian::explanation_parts::{self as parts, Cleaned, Part, Sources};
use crate::atlassian::explanations::{Explanations, Step};
use crate::cli::env::Env;
use crate::native::Patience;
use crate::protocol::{Envelope, MessageType};
use crate::services::Services;
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::future::Future;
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
pub(super) const ASK_DIFF_LIMIT: usize = 96 * 1024;
const MAX_FOCUS_CHARS: usize = 2_000;
const MAX_QUESTION_CHARS: usize = 4_000;
const MAX_ANSWER_CHARS: usize = 8_000;
const MAX_PLACE_CHARS: usize = 400;

/// Why a part is not there when the user stopped the run. The page says it in its own words.
pub(super) const STOPPED: &str = "stopped";

pub(super) fn now() -> String {
    crate::time::iso_now()
}

/// Explanations of one kind: where they are kept, what is explained in them and how the windows
/// hear of one.
#[derive(Clone, Copy)]
pub(super) struct Shelf<'a> {
    pub(super) services: &'a Services,
    pub(super) store: &'a Explanations,
    pub(super) push: MessageType,
    pub(super) subject: Subject,
}

impl Shelf<'_> {
    /// Tell every window where one explanation stands.
    pub(super) fn changed(&self, key: &str) {
        if let Value::Object(view) = self.store.view(key) {
            self.services.broadcast(self.push, view);
        }
    }

    pub(super) fn step(&self, key: &str, step: Step) {
        self.store.step(key, step, &now());
        self.changed(key);
    }
}

/// What the user asked for.
pub(super) struct Asked {
    pub(super) language: String,
    pub(super) focus: Option<String>,
    /// The parts to write, in order.
    pub(super) wanted: Vec<Part>,
    /// Only these parts, added to the saved explanation.
    pub(super) adds: bool,
}

/// `text` when it says something, at most `most` characters of it.
pub(super) fn said(text: Option<&str>, most: usize) -> Option<String> {
    let text = text?.trim();
    (!text.is_empty()).then(|| text.chars().take(most).collect())
}

pub(super) fn asked_language(request: &Envelope) -> Result<String, String> {
    match request.payload_non_empty_str("language") {
        None => Ok("English".to_owned()),
        Some(text) => language_name(text)
            .map(str::to_owned)
            .ok_or_else(|| "language is not the name of one".to_owned()),
    }
}

pub(super) fn asked(request: &Envelope) -> Result<Asked, String> {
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
pub(super) struct Material {
    /// What is known of the change in words: what the pull request says, its commits, its issue.
    pub(super) brief: String,
    pub(super) files: String,
    pub(super) diff_text: String,
    pub(super) diff: Value,
}

impl Material {
    pub(super) fn of(brief: String, diff: Value) -> Self {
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
pub(super) type AskModel<'a> =
    dyn Fn(String, String) -> BoxFuture<'a, Result<String, String>> + Sync + 'a;

/// Who writes the explanation.
pub(super) enum Writer<'a> {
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

pub(super) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The parts of an explanation without the lines of code the app put in: what a model has to know
/// of them, at a tenth of the size.
pub(super) fn outline(value: &Value) -> Value {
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

pub(super) fn read_reply(reply: &str, part: Part, clean: &Clean<'_>) -> Result<Cleaned, String> {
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
pub(super) fn keep(record: &mut Value, part: Part, value: Value, left_out: u64) {
    record["parts"][part.as_str()] = value;
    record["leftOut"] = json!(record["leftOut"].as_u64().unwrap_or(0) + left_out);
}

/// Say why a part is not there, or with `None` that nothing is missing of it any more.
pub(super) fn missing(record: &mut Value, part: Part, why: Option<&str>) {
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
pub(super) struct Run<'a> {
    pub(super) shelf: Shelf<'a>,
    pub(super) key: &'a str,
    pub(super) system: String,
    pub(super) material: &'a Material,
    pub(super) writer: Writer<'a>,
}

impl Run<'_> {
    fn draft(&self) -> Value {
        self.shelf.store.draft(self.key).unwrap_or(Value::Null)
    }

    fn change(&self, change: impl FnOnce(&mut Value)) {
        self.shelf.store.write_draft(self.key, change);
        self.shelf.changed(self.key);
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
        let prompt = prompts::part(self.shelf.subject, part, self.writer.checkout().is_some());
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
            self.shelf.store.flows(self.key, at as u64, total);
            self.shelf.changed(self.key);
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
    pub(super) async fn write(&self, wanted: &[Part]) -> Result<(), String> {
        for (at, part) in wanted.iter().enumerate() {
            self.shelf.step(self.key, Step::Writing(*part));
            let Err(error) = self.part(*part).await else {
                continue;
            };
            if *part == Part::Overview {
                return Err(error);
            }
            tracing::info!(%error, part = part.as_str(), key = %self.key, "a part of an explanation was not written");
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

/// Whether every flow the overview names is there.
pub(super) fn all_flows(record: &Value) -> bool {
    let count = |list: &Value| list.as_array().map_or(0, Vec::len);
    count(&record["parts"]["flows"]["flows"]) >= count(&record["parts"]["overview"]["flows"])
}

/// What the reader asks: a question of their own, or whether their answer to an open one is right.
pub(super) enum Question {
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

pub(super) fn question(request: &Envelope) -> Result<Question, String> {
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
pub(super) fn judged(reply: &str) -> Result<Value, String> {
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

/// Write what was asked for into the record that is being written, which says already what is
/// explained: the agent in the checkout that `check_out` makes, or, when that cannot be, the model
/// from the diff alone. An error means there is nothing to read. Every chat the agent has is
/// named in `chats`, to delete at the end.
pub(super) async fn write_parts(
    shelf: Shelf<'_>,
    key: &str,
    asked: &Asked,
    material: &Material,
    chats: &Mutex<Vec<String>>,
    check_out: impl Future<Output = Result<PathBuf, String>>,
) -> Result<(), String> {
    let store = shelf.store;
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
        let checkout = check_out.await?;
        let notes = reading::Notes {
            brief: material.brief.clone(),
            files: material.files.clone(),
            diff: material.diff_text.clone(),
            earlier: String::new(),
            open: crate::atlassian::reviews::ToAnswer::default(),
        };
        reading::write_notes(&checkout, shelf.subject.brief_file(), &notes)?;
        if asked.adds {
            reading::write_new(
                &checkout
                    .join(reading::REVIEW_NOTES_DIR)
                    .join(prompts::SO_FAR_FILE),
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
            shelf,
            key,
            system: format!("{}{focus}", prompts::system(shelf.subject, language, true)),
            material,
            writer: Writer::Agent {
                turn: &turn,
                checkout,
                chat: Mutex::new(None),
                chats,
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
    tracing::info!(%error, key = %key, "the agent could not explain; reading the diff alone");
    store.read_diff_instead(key);
    store.write_draft(key, |record| {
        record["source"] = json!("model");
        record["fallback"] = json!(reason(&error));
    });
    shelf.changed(key);
    let profile = shelf.services.native.config.load()?;
    let ask = |system: String, message: String| -> BoxFuture<'_, Result<String, String>> {
        let profile = &profile;
        Box::pin(async move {
            git::ask_model_as_counting(profile, &system, message, REVIEW_MAX_TOKENS, None, &|_| {})
                .await
        })
    };
    let run = Run {
        shelf,
        key,
        system: format!("{}{focus}", prompts::system(shelf.subject, language, false)),
        material,
        writer: Writer::Model {
            ask: &ask,
            told: material.told(REVIEW_DIFF_LIMIT),
        },
    };
    run.write(&asked.wanted).await
}

/// Put the saved explanation in the place of the empty record, to write `wanted` of it: a part
/// some of which is missing is completed, one that is there is written anew.
pub(super) fn go_on_with(shelf: Shelf<'_>, key: &str, saved: Value, wanted: &[Part]) {
    shelf.store.write_draft(key, |record| {
        *record = saved;
        for part in wanted {
            if record["missing"][part.as_str()].is_null() {
                if let Some(parts) = record["parts"].as_object_mut() {
                    parts.remove(part.as_str());
                }
            }
        }
    });
}

/// An explanation that is being written: if its task ends without saying how, it is not left
/// "explaining" for good.
struct Running<'a> {
    shelf: Shelf<'a>,
    key: &'a str,
    over: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.over {
            self.shelf
                .store
                .give_up(self.key, Some("The explanation was interrupted."));
            self.shelf.changed(self.key);
        }
    }
}

/// See the writing of an explanation that already has its place through: save what there is of it at
/// the end and tell the windows. `None` when the user stopped it.
pub(super) async fn see_through(
    shelf: Shelf<'_>,
    key: &str,
    wanted: &[Part],
    stop: Arc<Notify>,
    work: impl Future<Output = Result<(), String>>,
) -> Option<Result<Value, String>> {
    let store = shelf.store;
    shelf.changed(key);
    let mut running = Running {
        shelf,
        key,
        over: false,
    };
    let outcome = tokio::select! {
        outcome = work => Some(outcome),
        // Dropping the work ends the agent's process with it.
        () = stop.notified() => None,
    };
    let result = match outcome {
        Some(Err(error)) => {
            store.give_up(key, Some(&reason(&error)));
            Some(Err(error))
        }
        Some(Ok(())) => Some(store.finish(key, &now())),
        None => {
            store.write_draft(key, |record| {
                for part in wanted {
                    let there = record["parts"][part.as_str()].is_object();
                    if !there || *part == Part::Flows && !all_flows(record) {
                        missing(record, *part, Some(STOPPED));
                    }
                }
            });
            // Stopped before there was anything to read: what was saved before stays, and nothing
            // is said to have failed.
            if store.finish(key, &now()).is_err() {
                store.give_up(key, None);
            }
            None
        }
    };
    running.over = true;
    shelf.changed(key);
    result
}

/// Answer the reader's question on the explanation `key`, and keep it there, or judge their answer
/// to one of the quiz. `diff` is asked for only when the question is their own.
pub(super) async fn answer_reader(
    shelf: Shelf<'_>,
    key: &str,
    request: &Envelope,
    diff: impl Future<Output = Option<String>>,
) -> Result<Value, String> {
    let language = asked_language(request)?;
    let question = question(request)?;
    let record = shelf.store.view(key)["explanation"].clone();
    if !record["parts"]["overview"].is_object() {
        return Err("There is no explanation to ask about.".into());
    }
    let explained = format!(
        "{}: {}\n\nThe explanation:\n{}\n",
        shelf.subject.heading(),
        record["title"].as_str().unwrap_or_default(),
        outline(&record["parts"])
    );
    let (system, message) = match &question {
        Question::Exercise {
            question,
            expected,
            answer,
        } => (
            prompts::exercise_system(shelf.subject, &language),
            format!("{explained}\n---\nThe question: {question}\n\nWhat a good answer says: {expected}\n\nThe reader's answer:\n{answer}"),
        ),
        Question::Own { question, place } => {
            // Without the diff the explanation has to do.
            let diff = diff
                .await
                .map(|diff| format!("\nDiff:\n{}\n", reading::cut(&diff, ASK_DIFF_LIMIT)))
                .unwrap_or_default();
            let place = if place.is_empty() {
                String::new()
            } else {
                format!("\nThe reader is at: {place}\n")
            };
            (
                prompts::ask_system(shelf.subject, &language),
                format!("{explained}{diff}\n---{place}\nThe question: {question}"),
            )
        }
    };
    let profile = shelf.services.native.config.load()?;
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
            shelf.store.answered(
                key,
                json!({
                    "id": uuid::Uuid::new_v4().to_string(),
                    "question": question,
                    "place": place,
                    "answer": answer,
                    "askedAt": now(),
                }),
            )?;
            shelf.changed(key);
            Ok(json!({"status": "ok", "answer": answer}))
        }
    }
}
