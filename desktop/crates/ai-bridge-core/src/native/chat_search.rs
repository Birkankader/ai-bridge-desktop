//! `search_chats`: the built-in agent's earlier chats of the same project, searched by the agent.
//!
//! "How did we fix this last month" is in an earlier chat, and memory keeps only what was saved.
//! This read-only tool ranks every turn of the project's other chats two ways and fuses the two:
//!
//! - **words**: BM25 over the turn's text (what the user wrote and what the agent answered), read
//!   from the journals at every call;
//! - **meaning**: when the profile names an embedding model, one vector per turn (the user's
//!   message and the turn's last reply), kept under `~/.ai-bridge/chat-index/<project>/<chat>.json`
//!   with the hash of the text it was made from and never the text, so a turn is embedded once.
//!
//! Bounds: the 300 most recently written chats, at most the last 16 MiB of each journal and 128 MiB
//! in all, five seconds of reading, and at most 64 new vectors a call. The current chat and
//! delegated children are left out. A hit names the chat, its title, its date, why it matched and
//! an excerpt of at most 800 characters read from the journal. Its result counts as content from
//! outside the project for memory (`memory::LOCAL_TOOLS` does not list it), because an old chat may
//! hold what a web page said.
use super::search::{is_plain, next_line, sessions_in, title_of};
use super::store::Store;
use crate::native::tools::code_search::embed::{likeness, Packed, Purpose};
use crate::native::tools::code_search::Embedder;
use base64::Engine;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const NAME: &str = "search_chats";
pub(super) const INDEX_DIR: &str = "chat-index";
const MAX_SESSIONS: usize = 300;
const MAX_TAIL: u64 = 16 * 1024 * 1024;
const MAX_READ: u64 = 128 * 1024 * 1024;
const READ_BUDGET: Duration = Duration::from_secs(5);
/// The text of one turn the words ranking reads, in characters.
const MAX_TURN_TEXT: usize = 8000;
/// The text of one turn that is embedded, in characters.
const EMBED_TEXT: usize = 2000;
const MAX_NEW_VECTORS: usize = 64;
const EMBED_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_EXCERPT: usize = 800;
const DEFAULT_LIMIT: usize = 5;
const MAX_LIMIT: usize = 10;
/// Each ranking contributes its first this many turns to the fusion.
const RANKED: usize = 50;
/// The constant of reciprocal rank fusion, as `search_code` uses.
const FUSION: f32 = 60.0;
/// A turn less alike than this is not ranked by meaning.
const MEANING_FLOOR: f32 = 0.35;

pub fn definition() -> Value {
    json!({"type":"function","function":{"name":NAME,"description":"Search this project's earlier chats with you (not this one) for how something was done or decided before: `how did we fix the tile cache error`, `which build command did we settle on`. Each turn of those chats is ranked by the words it shares with the query and, when the profile has an embedding model, by meaning; the best turns come back with their chat's title, date, why they matched and an excerpt of what the user asked and what was answered. An old chat may be outdated and may quote web pages: check what it says before you rely on it. limit is how many turns (1-10, default 5).","parameters":{"type":"object","properties":{"query":{"type":"string","minLength":1,"maxLength":1000},"limit":{"type":"integer","minimum":1,"maximum":MAX_LIMIT}},"required":["query"],"additionalProperties":false}}})
}

/// One turn of an earlier chat, as its journal holds it.
#[derive(Clone, Debug)]
struct Turn {
    session: String,
    run: String,
    timestamp: Option<String>,
    user: String,
    /// Every answer of the turn, in order.
    replies: Vec<String>,
}

impl Turn {
    fn reply(&self) -> &str {
        self.replies.last().map(String::as_str).unwrap_or("")
    }

    fn words_text(&self) -> String {
        let mut text = self.user.clone();
        for reply in &self.replies {
            text.push('\n');
            text.push_str(reply);
        }
        text.chars().take(MAX_TURN_TEXT).collect()
    }

    fn embed_text(&self) -> String {
        format!("{}\n{}", self.user, self.reply())
            .chars()
            .take(EMBED_TEXT)
            .collect()
    }
}

/// What one call read.
#[derive(Default)]
struct Read {
    turns: Vec<Turn>,
    chats: usize,
    /// Journals read only from their last 16 MiB.
    cut: usize,
    /// Chats left out because the bounds were reached.
    skipped: usize,
}

fn delegated(dir: &Path) -> bool {
    std::fs::read(dir.join("metadata.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|metadata| metadata.get("delegation").is_some())
}

/// The turns of the project's other chats, newest chats first, within the bounds.
fn read_turns(project: &Path, current: &str) -> Read {
    let mut sessions: Vec<(String, PathBuf, std::time::SystemTime)> = sessions_in(project)
        .into_iter()
        .filter(|(id, journal)| {
            id != current && journal.parent().is_some_and(|dir| !delegated(dir))
        })
        .filter_map(|(id, journal)| {
            let modified = std::fs::metadata(&journal).ok()?.modified().ok()?;
            Some((id, journal, modified))
        })
        .collect();
    sessions.sort_by(|a, b| b.2.cmp(&a.2));
    let mut read = Read::default();
    let started = Instant::now();
    let mut bytes = 0u64;
    for (at, (session, journal, _)) in sessions.iter().enumerate() {
        if at >= MAX_SESSIONS || bytes >= MAX_READ || started.elapsed() >= READ_BUDGET {
            read.skipped = sessions.len() - at;
            break;
        }
        let Some((turns, length, cut)) = journal_turns(journal, session) else {
            continue;
        };
        bytes = bytes.saturating_add(length);
        read.chats += 1;
        read.cut += usize::from(cut);
        read.turns.extend(turns);
    }
    read
}

/// The turns of one journal (its last [`MAX_TAIL`] bytes), the bytes read and whether it was cut.
fn journal_turns(journal: &Path, session: &str) -> Option<(Vec<Turn>, u64, bool)> {
    if !is_plain(journal) {
        return None;
    }
    let mut file = std::fs::File::open(journal).ok()?;
    let length = file.metadata().ok()?.len();
    let start = length.saturating_sub(MAX_TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    if start > 0 {
        // The first line is cut in the middle.
        next_line(&mut reader, &mut line).ok()?;
    }
    let mut turns: Vec<Turn> = vec![];
    let mut withdrawn: HashSet<String> = HashSet::new();
    while let Ok(Some(_)) = next_line(&mut reader, &mut line) {
        let Ok(record) = serde_json::from_str::<Value>(line.trim_end()) else {
            continue;
        };
        let event = &record["event"];
        let run = record["runId"].as_str().unwrap_or("");
        match event["type"].as_str() {
            Some("turn_started") => {
                let user = event["content"].as_str().unwrap_or("").trim();
                if !user.is_empty() && !run.is_empty() {
                    turns.push(Turn {
                        session: session.to_owned(),
                        run: run.to_owned(),
                        timestamp: record["timestamp"].as_str().map(str::to_owned),
                        user: user.to_owned(),
                        replies: vec![],
                    });
                }
            }
            Some("assistant_message") => {
                let text = event["text"].as_str().unwrap_or("").trim();
                if let Some(turn) = turns.iter_mut().rev().find(|turn| turn.run == run) {
                    if !text.is_empty() {
                        turn.replies.push(text.to_owned());
                    }
                }
            }
            Some("turn_withdrawn") => {
                if let Some(run) = event["withdrawnRunId"].as_str() {
                    withdrawn.insert(run.to_owned());
                }
            }
            _ => {}
        }
    }
    turns.retain(|turn| !withdrawn.contains(&turn.run));
    Some((turns, length - start, start > 0))
}

/// The words of a text, lower case: letters and digits, two to forty characters. Turkish dotted and
/// dotless i are one letter here, because `HATASI` lower-cases to `hatasi` while it is typed
/// `hatası`.
fn tokens(text: &str) -> Vec<String> {
    text.replace('İ', "i")
        .to_lowercase()
        .replace('ı', "i")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| (2..=40).contains(&word.chars().count()))
        .map(str::to_owned)
        .collect()
}

/// BM25 of each turn against the query's words: (turn, score, the query words it holds), best first.
fn by_words(turns: &[Turn], query: &[String]) -> Vec<(usize, f32, Vec<String>)> {
    const K1: f32 = 1.2;
    const B: f32 = 0.75;
    let documents: Vec<HashMap<String, usize>> = turns
        .iter()
        .map(|turn| {
            let mut counts = HashMap::new();
            for token in tokens(&turn.words_text()) {
                *counts.entry(token).or_insert(0) += 1;
            }
            counts
        })
        .collect();
    let lengths: Vec<f32> = documents
        .iter()
        .map(|counts| counts.values().sum::<usize>() as f32)
        .collect();
    let average = (lengths.iter().sum::<f32>() / lengths.len().max(1) as f32).max(1.0);
    let total = documents.len() as f32;
    let mut scored = vec![];
    for (at, counts) in documents.iter().enumerate() {
        let mut score = 0.0;
        let mut held = vec![];
        for word in query {
            let Some(&count) = counts.get(word) else {
                continue;
            };
            let with = documents
                .iter()
                .filter(|other| other.contains_key(word))
                .count() as f32;
            let idf = ((total - with + 0.5) / (with + 0.5) + 1.0).ln();
            let count = count as f32;
            score +=
                idf * count * (K1 + 1.0) / (count + K1 * (1.0 - B + B * lengths[at] / average));
            held.push(word.clone());
        }
        if score > 0.0 {
            scored.push((at, score, held));
        }
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored
}

fn text_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One chat's stored vectors: by run id, the hash of the text and the vector.
type Stored = HashMap<String, (String, Packed)>;

fn index_file(data_dir: &Path, project: &Path, session: &str) -> Option<PathBuf> {
    let name = project.file_name()?.to_str()?;
    Some(
        data_dir
            .join(INDEX_DIR)
            .join(name)
            .join(format!("{session}.json")),
    )
}

fn load_index(path: &Path, source: &str) -> Stored {
    let Some(value) = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    else {
        return HashMap::new();
    };
    if value["schemaVersion"] != 1 || value["source"] != source {
        return HashMap::new();
    }
    let mut stored = HashMap::new();
    for (run, turn) in value["turns"].as_object().into_iter().flatten() {
        let (Some(hash), Some(scale), Some(values)) = (
            turn["hash"].as_str(),
            turn["scale"].as_f64(),
            turn["values"].as_str(),
        ) else {
            continue;
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(values) else {
            continue;
        };
        stored.insert(
            run.clone(),
            (
                hash.to_owned(),
                Packed {
                    scale: scale as f32,
                    values: bytes.into_iter().map(|byte| byte as i8).collect(),
                },
            ),
        );
    }
    stored
}

fn save_index(path: &Path, source: &str, stored: &Stored) {
    let mut turns = Map::new();
    for (run, (hash, packed)) in stored {
        let bytes: Vec<u8> = packed.values.iter().map(|value| *value as u8).collect();
        turns.insert(
            run.clone(),
            json!({"hash":hash,"scale":packed.scale,"values":base64::engine::general_purpose::STANDARD.encode(bytes)}),
        );
    }
    let document = json!({"schemaVersion":1,"source":source,"turns":turns});
    let Ok(bytes) = serde_json::to_vec(&document) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(error) = crate::settings::atomic_json::atomic_write_bytes(path, &bytes, true) {
        tracing::info!(%error, "the vectors of a chat were not kept");
    }
}

/// How alike each turn is to the query, for the turns with a vector: (turn, likeness), best first,
/// and a note when some turns had none. New vectors are made for at most [`MAX_NEW_VECTORS`] turns,
/// the newest chats first, and kept.
async fn by_meaning(
    embedder: &Embedder,
    data_dir: &Path,
    project: &Path,
    turns: &[Turn],
    query: &str,
) -> Result<(Vec<(usize, f32)>, Option<String>), String> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let question = tokio::time::timeout(
        EMBED_TIMEOUT,
        embedder.question_for(query, Purpose::Notes, &cancel),
    )
    .await
    .map_err(|_| "the embedding request timed out".to_owned())??;
    let source = embedder.notes_source();
    let mut indexes: HashMap<String, (PathBuf, Stored, bool)> = HashMap::new();
    for turn in turns {
        if indexes.contains_key(&turn.session) {
            continue;
        }
        if let Some(path) = index_file(data_dir, project, &turn.session) {
            let stored = load_index(&path, &source);
            indexes.insert(turn.session.clone(), (path, stored, false));
        }
    }
    let mut missing: Vec<usize> = vec![];
    for (at, turn) in turns.iter().enumerate() {
        let Some((_, stored, _)) = indexes.get(&turn.session) else {
            continue;
        };
        let hash = text_hash(&turn.embed_text());
        if stored.get(&turn.run).is_none_or(|(kept, _)| *kept != hash) {
            missing.push(at);
        }
    }
    let left = missing.len().saturating_sub(MAX_NEW_VECTORS);
    missing.truncate(MAX_NEW_VECTORS);
    let mut note = None;
    if !missing.is_empty() {
        let texts: Vec<String> = missing.iter().map(|at| turns[*at].embed_text()).collect();
        match tokio::time::timeout(
            EMBED_TIMEOUT,
            embedder.documents_for(&texts, Purpose::Notes, &cancel),
        )
        .await
        {
            Ok(Ok(vectors)) => {
                for (at, vector) in missing.iter().zip(vectors) {
                    let turn = &turns[*at];
                    if let (Some(vector), Some((_, stored, changed))) =
                        (vector, indexes.get_mut(&turn.session))
                    {
                        stored.insert(turn.run.clone(), (text_hash(&turn.embed_text()), vector));
                        *changed = true;
                    }
                }
            }
            Ok(Err(error)) => note = Some(format!("New turns were not embedded ({error}).")),
            Err(_) => note = Some("New turns were not embedded: the request timed out.".into()),
        }
    }
    if left > 0 {
        note = Some(format!(
            "{left} turns have no vector yet; they are made at the next searches."
        ));
    }
    for (path, stored, changed) in indexes.values() {
        if *changed {
            save_index(path, &source, stored);
        }
    }
    let mut scored: Vec<(usize, f32)> = turns
        .iter()
        .enumerate()
        .filter_map(|(at, turn)| {
            let (_, stored, _) = indexes.get(&turn.session)?;
            let (hash, packed) = stored.get(&turn.run)?;
            (*hash == text_hash(&turn.embed_text()) && packed.values.len() == question.len())
                .then(|| (at, likeness(&question, packed.scale, &packed.values)))
        })
        .filter(|(_, score)| *score >= MEANING_FLOOR)
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok((scored, note))
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= limit {
        return text;
    }
    let cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// What the user asked and what was answered, around the first word of the query the answer holds.
fn excerpt(turn: &Turn, words: &[String]) -> String {
    let user = clip(&turn.user, 250);
    let budget = MAX_EXCERPT.saturating_sub(user.chars().count() + 20);
    let reply = turn
        .replies
        .iter()
        .rev()
        .find(|reply| {
            let lower = reply.to_lowercase();
            words.iter().any(|word| lower.contains(word.as_str()))
        })
        .map(String::as_str)
        .unwrap_or_else(|| turn.reply());
    let reply = reply.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = reply.chars().collect();
    let lower: Vec<char> = reply.to_lowercase().chars().collect();
    let at = if chars.len() == lower.len() {
        words
            .iter()
            .filter_map(|word| {
                let word: Vec<char> = word.chars().collect();
                lower
                    .windows(word.len().max(1))
                    .position(|window| window == word.as_slice())
            })
            .min()
            .unwrap_or(0)
    } else {
        0
    };
    let start = at.saturating_sub(budget / 4);
    let end = (start + budget).min(chars.len());
    let mut shown: String = chars[start..end].iter().collect();
    if start > 0 {
        shown = format!("…{shown}");
    }
    if end < chars.len() {
        shown.push('…');
    }
    if shown.is_empty() {
        format!("User: {user}")
    } else {
        format!("User: {user}\nAnswer: {shown}")
    }
}

/// Run one search for the chat `current` of the folder `working_dir`.
pub(crate) async fn run(
    store: &Store,
    data_dir: &Path,
    embedder: Option<&Embedder>,
    working_dir: &str,
    current: &str,
    args: &Value,
) -> Result<Value, String> {
    let query = args["query"]
        .as_str()
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .ok_or("query is required")?
        .chars()
        .take(1000)
        .collect::<String>();
    let limit = args["limit"]
        .as_u64()
        .map_or(DEFAULT_LIMIT, |limit| (limit as usize).clamp(1, MAX_LIMIT));
    let project = store.project_directory(working_dir)?;
    let read = {
        let project = project.clone();
        let current = current.to_owned();
        tokio::task::spawn_blocking(move || {
            if is_plain(&project) && project.is_dir() {
                read_turns(&project, &current)
            } else {
                Read::default()
            }
        })
        .await
        .map_err(|error| error.to_string())?
    };
    let mut words: Vec<String> = vec![];
    for word in tokens(&query) {
        if !words.contains(&word) {
            words.push(word);
        }
    }
    let ranked_words = by_words(&read.turns, &words);
    let mut notes: Vec<String> = vec![];
    let ranked_meaning = match embedder {
        Some(embedder) if !read.turns.is_empty() => {
            match by_meaning(embedder, data_dir, &project, &read.turns, &query).await {
                Ok((scored, note)) => {
                    notes.extend(note);
                    scored
                }
                Err(error) => {
                    notes.push(format!("Only words were searched: {error}."));
                    vec![]
                }
            }
        }
        Some(_) => vec![],
        None => {
            notes.push(
                "Only words were searched: this profile names no embedding model.".to_owned(),
            );
            vec![]
        }
    };
    let mut fused: HashMap<usize, f32> = HashMap::new();
    for (rank, (at, _, _)) in ranked_words.iter().take(RANKED).enumerate() {
        *fused.entry(*at).or_default() += 1.0 / (FUSION + rank as f32 + 1.0);
    }
    for (rank, (at, _)) in ranked_meaning.iter().take(RANKED).enumerate() {
        *fused.entry(*at).or_default() += 1.0 / (FUSION + rank as f32 + 1.0);
    }
    let mut order: Vec<(usize, f32)> = fused.into_iter().collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let held: HashMap<usize, &Vec<String>> = ranked_words
        .iter()
        .map(|(at, _, held)| (*at, held))
        .collect();
    let alike: HashMap<usize, f32> = ranked_meaning.iter().copied().collect();
    let mut titles: HashMap<String, String> = HashMap::new();
    let results: Vec<Value> = order
        .into_iter()
        .take(limit)
        .map(|(at, _)| {
            let turn = &read.turns[at];
            let title = titles
                .entry(turn.session.clone())
                .or_insert_with(|| title_of(&project, &turn.session))
                .clone();
            let mut matched = vec![];
            let mut hit = json!({"chatId":turn.session,"title":title,"date":turn.timestamp});
            if let Some(held) = held.get(&at) {
                matched.push("words");
                hit["words"] = json!(held);
            }
            if let Some(score) = alike.get(&at) {
                matched.push("meaning");
                hit["likeness"] = json!((score * 100.0).round() / 100.0);
            }
            hit["match"] = json!(matched);
            hit["excerpt"] = json!(excerpt(
                turn,
                held.get(&at).map(|held| held.as_slice()).unwrap_or(&[])
            ));
            hit
        })
        .collect();
    if read.cut > 0 {
        notes.push(format!(
            "{} long chats were read only from their last 16 MiB.",
            read.cut
        ));
    }
    if read.skipped > 0 {
        notes.push(format!(
            "{} older chats were not read: the search stops at 300 chats, 128 MiB or five seconds.",
            read.skipped
        ));
    }
    let mut answer = json!({
        "query": query,
        "results": results,
        "read": {"chats": read.chats, "turns": read.turns.len()},
    });
    if results_empty(&answer) {
        answer["notice"] = json!(if read.chats == 0 {
            "This project has no other chats with the built-in agent."
        } else {
            "No earlier turn matched. Try other words, or describe what was done."
        });
    }
    if !notes.is_empty() {
        answer["notes"] = json!(notes);
    }
    Ok(answer)
}

fn results_empty(answer: &Value) -> bool {
    answer["results"].as_array().is_none_or(Vec::is_empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(session: &str, run: &str, user: &str, reply: &str) -> Turn {
        Turn {
            session: session.into(),
            run: run.into(),
            timestamp: None,
            user: user.into(),
            replies: vec![reply.into()],
        }
    }

    #[test]
    fn words_rank_the_turn_that_holds_more_of_the_query_first() {
        let turns = vec![
            turn("a", "1", "add a button", "Added the button to the board."),
            turn(
                "b",
                "2",
                "the tile cache fails",
                "The tile cache error was fixed by clearing the cache folder before the build.",
            ),
            turn("c", "3", "cache the list", "The list is cached now."),
        ];
        let ranked = by_words(&turns, &tokens("tile cache error"));
        assert_eq!(ranked[0].0, 1);
        assert_eq!(ranked[0].2, vec!["tile", "cache", "error"]);
        assert!(ranked.iter().all(|(at, _, _)| *at != 0));
        assert_eq!(
            tokens("Önbellek HATASI, İstanbul"),
            vec!["önbellek", "hatasi", "istanbul"]
        );
        assert_eq!(tokens("hatası"), tokens("HATASI"));
    }

    #[test]
    fn a_journal_gives_its_turns_without_withdrawn_ones_and_the_excerpt_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("journal.jsonl");
        let lines = [
            json!({"runId":"r1","timestamp":"2026-11-01T10:00:00Z","event":{"type":"turn_started","content":"fix the tile cache"}}),
            json!({"runId":"r1","event":{"type":"assistant_message","text":"Looking."}}),
            json!({"runId":"r1","event":{"type":"assistant_message","text":format!("{} The tile cache was cleared. {}", "word ".repeat(300), "end ".repeat(300))}}),
            json!({"runId":"r2","event":{"type":"turn_started","content":"try again"}}),
            json!({"runId":"r2","event":{"type":"turn_withdrawn","withdrawnRunId":"r2"}}),
        ];
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(&journal, text).unwrap();
        let (turns, _, cut) = journal_turns(&journal, "s").unwrap();
        assert!(!cut);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].replies.len(), 2);
        assert_eq!(turns[0].timestamp.as_deref(), Some("2026-11-01T10:00:00Z"));
        let shown = excerpt(&turns[0], &tokens("tile cache"));
        assert!(
            shown.chars().count() <= MAX_EXCERPT,
            "{}",
            shown.chars().count()
        );
        assert!(
            shown.starts_with("User: fix the tile cache\nAnswer: …"),
            "{shown}"
        );
        assert!(shown.contains("The tile cache was cleared."), "{shown}");
    }

    #[test]
    fn vectors_are_kept_without_text_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chat-index").join("p").join("s.json");
        let mut stored: Stored = HashMap::new();
        stored.insert(
            "r1".into(),
            (
                "abcd".into(),
                Packed {
                    scale: 0.5,
                    values: vec![1, -2, 3],
                },
            ),
        );
        save_index(&path, "u|m|notes1", &stored);
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("tile"));
        let back = load_index(&path, "u|m|notes1");
        assert_eq!(back["r1"].1.values, vec![1, -2, 3]);
        assert!(load_index(&path, "u|other|notes1").is_empty());
    }
}
