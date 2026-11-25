//! Vectors of a project's memory entries: what recall by topic compares a user's message with, and
//! what tells Settings that two entries say the same thing.
//!
//! `memory/projects/<folder id>/topics.json` holds, by lower-case key, the first 16 hexadecimal
//! digits of the SHA-256 of the text that was embedded, the embedding source, and the vector the way
//! `search_code` keeps one (one byte a number with a scale). No text is kept. The vectors are made
//! beside a turn and never waited for: a request that fails makes them at the next turn, and a file
//! that cannot be read is made again. Only a profile that names an embedding model makes or reads
//! them, and a vector of another source is the same as none.
use super::store::{Entry, Store};
use crate::native::tools::code_search::embed::{likeness as packed_likeness, Packed};
use base64::Engine;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

pub const FILE: &str = "topics.json";
/// How alike a user's message and a note must be for the note to be due by topic. A starting value
/// until the gateway's embedding model is measured on real chats.
pub const LIKE: f32 = 0.6;
/// Two entries this alike say the same thing.
pub const SIMILAR: f32 = 0.92;
/// The entries one turn embeds at most; the rest wait for the next turn.
pub const MAX_NEW: usize = 64;
/// A message shorter than this says too little to be matched by topic ("go on", "ok").
pub const MIN_MESSAGE: usize = 16;
/// Pairs are compared for Settings only among this many entries of one project.
const MAX_COMPARED: usize = 2000;

/// The vector of one entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Topic {
    /// [`text_hash`] of the text the vector was made from.
    pub hash: String,
    pub source: String,
    pub vector: Packed,
}

/// What is embedded for an entry: its one line, which is what a model reads of it.
pub fn text(entry: &Entry) -> String {
    entry.summary.clone()
}

pub fn text_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether an entry's vector is the one its text and this source would give.
pub fn current<'a>(
    topics: &'a HashMap<String, Topic>,
    entry: &Entry,
    source: &str,
) -> Option<&'a Topic> {
    topics
        .get(&entry.key.to_lowercase())
        .filter(|topic| topic.source == source && topic.hash == text_hash(&text(entry)))
}

/// How alike a vector of length one and an entry's vector are.
/// A stored vector as numbers again.
pub fn unpacked(packed: &Packed) -> Vec<f32> {
    packed
        .values
        .iter()
        .map(|value| f32::from(*value) * packed.scale)
        .collect()
}

pub fn likeness(question: &[f32], topic: &Topic) -> f32 {
    if question.len() != topic.vector.values.len() {
        return 0.0;
    }
    packed_likeness(question, topic.vector.scale, &topic.vector.values)
}

fn parse(document: &Value) -> HashMap<String, Topic> {
    let mut topics = HashMap::new();
    let Some(vectors) = document["vectors"].as_object() else {
        return topics;
    };
    for (key, value) in vectors {
        let (Some(hash), Some(source), Some(scale), Some(values)) = (
            value["hash"].as_str(),
            value["source"].as_str(),
            value["scale"].as_f64(),
            value["values"].as_str(),
        ) else {
            continue;
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(values) else {
            continue;
        };
        if bytes.is_empty() || !scale.is_finite() {
            continue;
        }
        topics.insert(
            key.to_lowercase(),
            Topic {
                hash: hash.to_owned(),
                source: source.to_owned(),
                vector: Packed {
                    scale: scale as f32,
                    values: bytes.into_iter().map(|byte| byte as i8).collect(),
                },
            },
        );
    }
    topics
}

fn document(topics: &HashMap<String, Topic>) -> Value {
    let mut keys: Vec<&String> = topics.keys().collect();
    keys.sort();
    let mut vectors = Map::new();
    for key in keys {
        let topic = &topics[key];
        let bytes: Vec<u8> = topic
            .vector
            .values
            .iter()
            .map(|value| *value as u8)
            .collect();
        vectors.insert(
            key.clone(),
            json!({
                "hash": topic.hash,
                "source": topic.source,
                "scale": topic.vector.scale,
                "values": base64::engine::general_purpose::STANDARD.encode(bytes),
            }),
        );
    }
    json!({"schemaVersion": 1, "vectors": vectors})
}

type Signature = (u64, Option<SystemTime>);
/// The vectors of one folder identity, by lower-case key.
pub type FolderTopics = Arc<HashMap<String, Topic>>;

/// The vectors of each folder identity, read again only when their file changed.
#[derive(Default)]
pub struct Topics {
    cache: Mutex<HashMap<String, (Signature, FolderTopics)>>,
    /// Vectors are being made: two turns at once do not embed the same entries twice.
    making: Arc<AtomicBool>,
}

/// Held while vectors are made; dropped, the next turn may make them.
pub struct Claim(Arc<AtomicBool>);

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn held<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Topics {
    /// The right to make vectors now, or `None` while another turn makes them.
    pub fn claim(&self) -> Option<Claim> {
        (!self.making.swap(true, Ordering::SeqCst)).then(|| Claim(Arc::clone(&self.making)))
    }

    /// The vectors of one folder identity. A file that is not there or cannot be read is none.
    pub fn load(&self, store: &Store, id: &str) -> Arc<HashMap<String, Topic>> {
        let file = store.folder_dir(id).join(FILE);
        let Ok(metadata) = std::fs::metadata(&file) else {
            held(&self.cache).remove(id);
            return Arc::new(HashMap::new());
        };
        let signature = (metadata.len(), metadata.modified().ok());
        if let Some((known, topics)) = held(&self.cache).get(id) {
            if *known == signature {
                return Arc::clone(topics);
            }
        }
        let topics = Arc::new(
            std::fs::read(&file)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .map(|document| parse(&document))
                .unwrap_or_default(),
        );
        held(&self.cache).insert(id.to_owned(), (signature, Arc::clone(&topics)));
        topics
    }

    /// Add the vectors made for one folder identity and drop those of keys it no longer has.
    pub fn save(
        &self,
        store: &Store,
        id: &str,
        made: HashMap<String, Topic>,
    ) -> Result<(), String> {
        super::store::check_folder_id(id)?;
        let _guard = super::lock();
        let keys: HashSet<String> = store
            .load(id)
            .0
            .iter()
            .map(|entry| entry.key.to_lowercase())
            .collect();
        let mut topics = (*self.load(store, id)).clone();
        topics.extend(made);
        topics.retain(|key, _| keys.contains(key));
        let bytes = serde_json::to_vec(&document(&topics))
            .map_err(|_| "Memory could not be saved.".to_owned())?;
        crate::settings::atomic_json::atomic_write_bytes(
            &store.folder_dir(id).join(FILE),
            &bytes,
            true,
        )
        .map_err(|_| "Memory could not be saved.".to_owned())?;
        held(&self.cache).remove(id);
        Ok(())
    }

    /// The entries whose vector is missing, or was made from another text or source, at most
    /// [`MAX_NEW`], the newest first.
    pub fn missing(&self, store: &Store, entries: &[Entry], source: &str) -> Vec<Entry> {
        let mut by_folder: HashMap<&str, Arc<HashMap<String, Topic>>> = HashMap::new();
        let mut missing: Vec<Entry> = entries
            .iter()
            .filter(|entry| {
                let topics = by_folder
                    .entry(entry.folder.as_str())
                    .or_insert_with(|| self.load(store, &entry.folder));
                current(topics, entry, source).is_none()
            })
            .cloned()
            .collect();
        missing.sort_by(|a, b| b.fresh_at().cmp(a.fresh_at()));
        missing.truncate(MAX_NEW);
        missing
    }

    /// Each entry that is at least [`LIKE`] like the message, by [`Entry::id`].
    pub fn scores<'a>(
        &self,
        store: &Store,
        entries: impl Iterator<Item = &'a Entry>,
        question: &[f32],
        source: &str,
    ) -> HashMap<String, f32> {
        let mut by_folder: HashMap<String, Arc<HashMap<String, Topic>>> = HashMap::new();
        let mut scores = HashMap::new();
        for entry in entries {
            let topics = by_folder
                .entry(entry.folder.clone())
                .or_insert_with(|| self.load(store, &entry.folder));
            let Some(topic) = current(topics, entry, source) else {
                continue;
            };
            let score = likeness(question, topic);
            if score >= LIKE {
                scores.insert(entry.id(), score);
            }
        }
        scores
    }
}

/// For each entry of one project that another says the same as, the key of the most alike other,
/// by lower-case key. Only vectors of one source that match their entry's text count.
pub fn similar(entries: &[Entry], topics: &HashMap<String, Topic>) -> HashMap<String, String> {
    let with: Vec<(&Entry, &Topic)> = entries
        .iter()
        .take(MAX_COMPARED)
        .filter_map(|entry| {
            let topic = topics.get(&entry.key.to_lowercase())?;
            (topic.hash == text_hash(&text(entry))).then_some((entry, topic))
        })
        .collect();
    let unit = |topic: &Topic| -> Vec<f32> { unpacked(&topic.vector) };
    let mut best: HashMap<String, (f32, String)> = HashMap::new();
    for (at, (entry, topic)) in with.iter().enumerate() {
        let vector = unit(topic);
        for (other, other_topic) in with.iter().skip(at + 1) {
            if other_topic.source != topic.source {
                continue;
            }
            let score = likeness(&vector, other_topic);
            if score < SIMILAR {
                continue;
            }
            for (one, two) in [(entry, other), (other, entry)] {
                let slot = best
                    .entry(one.key.to_lowercase())
                    .or_insert((0.0, String::new()));
                if score > slot.0 {
                    *slot = (score, two.key.clone());
                }
            }
        }
    }
    best.into_iter()
        .map(|(key, (_, other))| (key, other))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::store::{Draft, Expected, Kind};
    use super::*;
    use crate::native::tools::code_search::embed::{pack, unit};

    fn store(home: &std::path::Path) -> Store {
        Store::at(home)
    }

    fn save(store: &Store, id: &str, key: &str, summary: &str) -> Entry {
        store
            .save(
                id,
                Draft {
                    key: key.to_owned(),
                    kind: Kind::Lesson,
                    summary: summary.to_owned(),
                    body: String::new(),
                    trigger: None,
                    command: None,
                    paths: vec![],
                    files: vec![],
                    source: "chat".to_owned(),
                    session_id: None,
                },
                &Expected::Anything,
            )
            .unwrap()
    }

    fn topic(entry: &Entry, source: &str, vector: &[f32]) -> Topic {
        Topic {
            hash: text_hash(&text(entry)),
            source: source.to_owned(),
            vector: pack(&unit(vector).unwrap()),
        }
    }

    #[test]
    fn vectors_are_kept_without_text_and_only_for_entries_that_exist() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let id = "a".repeat(32);
        let entry = save(&store, &id, "maven", "Run mvn with -am in x-java.");
        let topics = Topics::default();
        assert!(topics.load(&store, &id).is_empty());
        let mut made = HashMap::new();
        made.insert("maven".to_owned(), topic(&entry, "s", &[1.0, 0.0]));
        made.insert("gone".to_owned(), topic(&entry, "s", &[0.0, 1.0]));
        topics.save(&store, &id, made).unwrap();
        let loaded = topics.load(&store, &id);
        assert_eq!(loaded.len(), 1, "a key with no entry is dropped");
        assert!(current(&loaded, &entry, "s").is_some());
        assert!(current(&loaded, &entry, "other source").is_none());
        let file = std::fs::read_to_string(store.folder_dir(&id).join(FILE)).unwrap();
        assert!(!file.contains("mvn"), "no text is kept: {file}");
    }

    #[test]
    fn a_changed_text_or_source_needs_a_new_vector() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let id = "b".repeat(32);
        let first = save(&store, &id, "one", "First wording.");
        let topics = Topics::default();
        topics
            .save(
                &store,
                &id,
                HashMap::from([("one".to_owned(), topic(&first, "s", &[1.0, 0.0]))]),
            )
            .unwrap();
        let entries = store.load(&id).0.to_vec();
        assert!(topics.missing(&store, &entries, "s").is_empty());
        assert_eq!(topics.missing(&store, &entries, "t").len(), 1);
        save(&store, &id, "one", "Second wording.");
        let entries = store.load(&id).0.to_vec();
        assert_eq!(topics.missing(&store, &entries, "s").len(), 1);
    }

    #[test]
    fn a_message_finds_the_notes_like_it() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let id = "c".repeat(32);
        let near = save(&store, &id, "near", "About layers.");
        let far = save(&store, &id, "far", "About fonts.");
        let topics = Topics::default();
        topics
            .save(
                &store,
                &id,
                HashMap::from([
                    ("near".to_owned(), topic(&near, "s", &[1.0, 0.1])),
                    ("far".to_owned(), topic(&far, "s", &[0.0, 1.0])),
                ]),
            )
            .unwrap();
        let entries = store.load(&id).0.to_vec();
        let question = unit(&[1.0, 0.0]).unwrap();
        let scores = topics.scores(&store, entries.iter(), &question, "s");
        assert!(scores[&near.id()] > 0.9);
        assert!(!scores.contains_key(&far.id()));
        assert!(topics
            .scores(&store, entries.iter(), &question, "other")
            .is_empty());
    }

    #[test]
    fn entries_that_say_the_same_are_named_to_each_other() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let id = "d".repeat(32);
        let one = save(&store, &id, "one", "Use -am.");
        let two = save(&store, &id, "two", "Pass -am to Maven.");
        let three = save(&store, &id, "three", "Fonts are in assets.");
        let topics = HashMap::from([
            ("one".to_owned(), topic(&one, "s", &[1.0, 0.0, 0.01])),
            ("two".to_owned(), topic(&two, "s", &[1.0, 0.0, 0.02])),
            ("three".to_owned(), topic(&three, "s", &[0.0, 1.0, 0.0])),
        ]);
        let similar = similar(&[one, two, three], &topics);
        assert_eq!(similar["one"], "two");
        assert_eq!(similar["two"], "one");
        assert!(!similar.contains_key("three"));
    }
}
