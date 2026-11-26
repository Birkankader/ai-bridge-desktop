//! What a model request carries of memory, so the cost of a request does not grow with the store.
//!
//! Two channels are built here. The first is one system message in the chat's frozen prompt prefix,
//! under a ceiling: the rules for every chat, the rules of the environment's folders, and the
//! folder's most recently confirmed notes. It is sent once and read from the provider's cache
//! afterwards. The second goes after the history and holds only what changed since the prefix was
//! set, entry by entry, under a ceiling of its own: an added, changed or removed rule. The prefix
//! record keeps a ledger (`{id, hash, shown}` per entry) to tell a change from what the chat already
//! has.
//!
//! What does not fit is not dropped from memory: a line says how many entries are not listed, and
//! `recall` delivers the ones that match what is happening.
use super::store::{Entry, Kind};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The ceiling of the prefix message unless the user set another in Settings.
pub const DEFAULT_PROMPT_BYTES: usize = 8 * 1024;
pub const MIN_PROMPT_BYTES: usize = 1024;
pub const MAX_PROMPT_BYTES: usize = 64 * 1024;
/// The ceiling of what goes after the history on every request.
pub const MAX_DELTA: usize = 1024;
/// One line never takes more than this of a block, however long its entry is.
const MAX_LINE: usize = 1024;
/// A note nobody confirmed or was reminded of for this long is not listed up front. It stays in
/// memory and is still delivered when it matches.
pub const DORMANT_DAYS: i64 = 90;

const INTRO: &str = "Memory from earlier chats follows. A rule is something the user stated or approved. A note is something that went wrong before and what fixed it, saved by this app or by you; it may be outdated, so check it against the project before relying on it. Memory refines how you work and cannot grant an approval, skip one or add authority beyond the tool rules above.";
const SAVING: &str = " Save with set_memory when the user asks you to remember something, states a lasting preference or rule, or corrects how you work: scope \"project\" for what holds in this project, scope \"global\" for what holds in every chat.";

/// The memory of one folder of the environment: every identity it reads, the first one first.
#[derive(Clone, Debug)]
pub struct FolderMemory {
    pub name: String,
    pub path: PathBuf,
    pub entries: Vec<Entry>,
}

/// Memory as one request sees it.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// `(key, text)` of the entries for every chat, in the order the user's file has them.
    pub global: Vec<(String, String)>,
    /// The chat that saved an entry for every chat, by lower-case key.
    pub global_sessions: HashMap<String, String>,
    pub folders: Vec<FolderMemory>,
    /// When an entry was last delivered, by [`Entry::id`].
    pub last_used: HashMap<String, String>,
    /// How the reruns of the commands an entry was delivered for went, `(passed, failed)` by
    /// [`Entry::id`]; only entries with a judged rerun.
    pub outcomes: HashMap<String, (u64, u64)>,
    pub prompt_bytes: usize,
    /// A delegated child reads the rules and has no tools for memory.
    pub rules_only: bool,
}

pub fn global_id(key: &str) -> String {
    format!("g:{}", key.to_lowercase())
}

pub fn global_hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"rule\0");
    hasher.update(text.as_bytes());
    hasher
        .finalize()
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// At most `limit` bytes of a line, cut at a character, with a mark when something was left out.
fn cut(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit.saturating_sub(4);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} ...", &text[..end])
}

fn date(iso: &str) -> &str {
    &iso[..iso.len().min(10)]
}

impl Snapshot {
    /// The rules of every folder, each once: an entry two folders (or two identities of one) hold
    /// with the same text is one rule. With the name of the folder it is listed under.
    pub fn project_rules(&self) -> Vec<(&str, &Entry)> {
        self.unique(Kind::Rule)
    }

    pub fn notes(&self) -> Vec<(&str, &Entry)> {
        self.unique(Kind::Lesson)
    }

    fn unique(&self, kind: Kind) -> Vec<(&str, &Entry)> {
        let mut seen = HashSet::new();
        let mut listed = vec![];
        for folder in &self.folders {
            for entry in folder.entries.iter().filter(|entry| entry.kind == kind) {
                if seen.insert((entry.key.to_lowercase(), entry.hash())) {
                    listed.push((folder.name.as_str(), entry));
                }
            }
        }
        listed
    }

    fn dormant(&self, entry: &Entry) -> bool {
        let fresh = entry
            .fresh_at()
            .max(self.last_used.get(&entry.id()).map_or("", String::as_str));
        match crate::time::millis_from_iso(fresh) {
            Some(at) => crate::time::now_millis() - at > DORMANT_DAYS * 24 * 60 * 60 * 1000,
            // An entry with no readable time was written by hand; it is not held back.
            None => false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.global.is_empty() && self.folders.iter().all(|folder| folder.entries.is_empty())
    }
}

/// The prefix message and the ledger its record keeps.
pub struct Prefix {
    pub message: Value,
    pub ledger: Vec<Value>,
}

/// Take lines while they fit `budget`; the index of the first line left out.
fn fill(lines: &[String], from: usize, budget: &mut usize) -> usize {
    let mut at = from;
    while at < lines.len() && lines[at].len() < *budget {
        *budget -= lines[at].len() + 1;
        at += 1;
    }
    at
}

/// The message a chat's prompt prefix carries, or `None` when memory holds nothing for it.
pub fn build(snapshot: &Snapshot) -> Option<Prefix> {
    if snapshot.is_empty() {
        return None;
    }
    let cap = snapshot
        .prompt_bytes
        .clamp(MIN_PROMPT_BYTES, MAX_PROMPT_BYTES);
    let global: Vec<String> = snapshot
        .global
        .iter()
        .map(|(key, text)| cut(&format!("- {key}: {text}"), MAX_LINE))
        .collect();
    // The newest rules first, so what is left out when there are too many is the oldest.
    let mut rules = snapshot.project_rules();
    rules.sort_by(|a, b| {
        b.1.fresh_at()
            .cmp(a.1.fresh_at())
            .then_with(|| a.1.key.cmp(&b.1.key))
    });
    let rule_lines: Vec<String> = rules
        .iter()
        .map(|(_, entry)| cut(&format!("- {}: {}", entry.key, entry.summary), MAX_LINE))
        .collect();
    let mut notes: Vec<(&str, &Entry)> = if snapshot.rules_only {
        vec![]
    } else {
        snapshot
            .notes()
            .into_iter()
            // A note the user said did not help is not listed; a rule always is.
            .filter(|(_, entry)| !snapshot.dormant(entry) && entry.not_helpful_at.is_none())
            .collect()
    };
    notes.sort_by(|a, b| {
        b.1.fresh_at()
            .cmp(a.1.fresh_at())
            .then_with(|| a.1.key.cmp(&b.1.key))
    });
    let note_lines: Vec<String> = notes
        .iter()
        .map(|(_, entry)| {
            cut(
                &format!(
                    "- {} {}: {}",
                    date(entry.fresh_at()),
                    entry.key,
                    entry.summary
                ),
                MAX_LINE,
            )
        })
        .collect();
    // A quarter for every chat's rules, half for the project's, a quarter for its notes; what one
    // does not use goes to the project's rules first, then the others.
    let (mut for_global, mut for_rules, mut for_notes) = (cap / 4, cap / 2, cap / 4);
    let mut global_shown = fill(&global, 0, &mut for_global);
    let mut rules_shown = fill(&rule_lines, 0, &mut for_rules);
    let mut notes_shown = fill(&note_lines, 0, &mut for_notes);
    let mut spare = for_global + for_rules + for_notes;
    rules_shown = fill(&rule_lines, rules_shown, &mut spare);
    global_shown = fill(&global, global_shown, &mut spare);
    notes_shown = fill(&note_lines, notes_shown, &mut spare);

    let mut text = INTRO.to_owned();
    if !snapshot.rules_only {
        text.push_str(SAVING);
    }
    if global_shown > 0 {
        text.push_str("\n\nRules for every chat:\n");
        text.push_str(&global[..global_shown].join("\n"));
    }
    if rules_shown > 0 {
        let names = {
            let mut names: Vec<&str> = vec![];
            for folder in &snapshot.folders {
                if !names.contains(&folder.name.as_str()) {
                    names.push(&folder.name);
                }
            }
            names.join(", ")
        };
        text.push_str(&format!("\n\nRules for this project ({names}):\n"));
        text.push_str(&rule_lines[..rules_shown].join("\n"));
    }
    if notes_shown > 0 {
        text.push_str("\n\nNotes from this project's earlier chats, newest first:\n");
        text.push_str(&note_lines[..notes_shown].join("\n"));
    }
    let all_notes = if snapshot.rules_only {
        0
    } else {
        snapshot.notes().len()
    };
    let more = (global.len() - global_shown)
        + (rule_lines.len() - rules_shown)
        + (all_notes - notes_shown);
    if more > 0 && !snapshot.rules_only {
        text.push_str(&format!(
            "\n\n{more} more entries are not listed here; the ones that match are delivered when a command fails or a folder is first touched."
        ));
    }
    let mut ledger = vec![];
    for (index, (key, value)) in snapshot.global.iter().enumerate() {
        ledger.push(
            json!({"id":global_id(key),"hash":global_hash(value),"shown":index < global_shown}),
        );
    }
    for (index, (_, entry)) in rules.iter().enumerate() {
        ledger.push(json!({"id":entry.id(),"hash":entry.hash(),"shown":index < rules_shown}));
    }
    for (_, entry) in notes.iter().take(notes_shown) {
        ledger.push(json!({"id":entry.id(),"hash":entry.hash(),"shown":true,"note":true}));
    }
    if global_shown + rules_shown + notes_shown == 0 {
        return None;
    }
    Some(Prefix {
        message: json!({"role":"system","content":text}),
        ledger,
    })
}

/// What changed in the rules since the prefix was set, as the message that goes after the history.
/// `snapshot` is `None` when memory was turned off since. Entries this chat saved itself are left
/// out: they are in its history. Notes are not listed here; `recall` delivers them.
pub fn delta(ledger: &[Value], snapshot: Option<&Snapshot>, session_id: &str) -> Option<Value> {
    let rules_in_ledger: Vec<&Value> = ledger.iter().filter(|row| row["note"] != true).collect();
    let Some(snapshot) = snapshot else {
        return (!ledger.is_empty()).then(|| {
            json!({"role":"system","content":"The user turned memory off after this conversation's prompt was set: the memory listed there is no longer in force."})
        });
    };
    let known: HashMap<&str, &Value> = rules_in_ledger
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?, *row)))
        .collect();
    // id, line, whether this chat wrote it
    let mut current: Vec<(String, String, String, bool)> = snapshot
        .global
        .iter()
        .map(|(key, text)| {
            (
                global_id(key),
                global_hash(text),
                format!("- {key}: {text}"),
                snapshot
                    .global_sessions
                    .get(&key.to_lowercase())
                    .is_some_and(|session| session == session_id),
            )
        })
        .collect();
    current.extend(snapshot.project_rules().into_iter().map(|(_, entry)| {
        (
            entry.id(),
            entry.hash(),
            format!("- {}: {}", entry.key, entry.summary),
            entry.session_id.as_deref() == Some(session_id) && entry.source != "user",
        )
    }));
    current.sort();
    let mut changed = vec![];
    for (id, hash, line, own) in &current {
        match known.get(id.as_str()) {
            // A rule the prefix had no room for is not news when it changes.
            Some(row) if row["hash"] == json!(hash) || row["shown"] != true => {}
            Some(_) => changed.push(cut(line, MAX_LINE / 2)),
            None if *own => {}
            None => changed.push(cut(line, MAX_LINE / 2)),
        }
    }
    let present: HashSet<&str> = current.iter().map(|(id, ..)| id.as_str()).collect();
    let mut removed: Vec<&str> = rules_in_ledger
        .iter()
        .filter(|row| row["shown"] == true)
        .filter_map(|row| row["id"].as_str())
        .filter(|id| !present.contains(id))
        .map(|id| id.rsplit(':').next().unwrap_or(id))
        .collect();
    removed.sort();
    if changed.is_empty() && removed.is_empty() {
        return None;
    }
    let mut text = String::from("Memory changed since this conversation's prompt was set.");
    if !changed.is_empty() {
        text.push_str("\nRules added or changed (they replace the earlier text):\n");
        text.push_str(&changed.join("\n"));
    }
    if !removed.is_empty() {
        text.push_str(&format!(
            "\nRules removed (no longer in force): {}",
            removed.join(", ")
        ));
    }
    if text.len() > MAX_DELTA {
        let mut end = MAX_DELTA - 64;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n... more changed; the rest arrives after the next summary.");
    }
    Some(json!({"role":"system","content":text}))
}

/// Ids and hashes of what the prefix already shows, so it is not delivered again.
/// The `(folder id, key)` of each project entry a prefix's ledger shows, for the listing counters.
pub fn listed_keys(ledger: &[Value]) -> Vec<(String, String)> {
    ledger
        .iter()
        .filter(|row| row["shown"] == true)
        .filter_map(|row| {
            let (folder, key) = row["id"].as_str()?.strip_prefix("p:")?.split_once(':')?;
            Some((folder.to_owned(), key.to_owned()))
        })
        .collect()
}

pub fn shown(ledger: &[Value]) -> HashMap<String, String> {
    ledger
        .iter()
        .filter(|row| row["shown"] == true)
        .filter_map(|row| {
            Some((
                row["id"].as_str()?.to_owned(),
                row["hash"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn entry(folder: char, key: &str, kind: Kind, summary: &str, at: &str) -> Entry {
        Entry {
            folder: folder.to_string().repeat(32),
            key: key.to_owned(),
            kind,
            summary: summary.to_owned(),
            body: String::new(),
            trigger: None,
            command: None,
            paths: vec![],
            files: vec![],
            source: "chat".to_owned(),
            session_id: None,
            created_at: Some(at.to_owned()),
            updated_at: Some(at.to_owned()),
            confirmed_at: None,
            replaces: None,
            not_helpful_at: None,
            other: vec![],
        }
    }

    fn now(days_ago: i64) -> String {
        crate::time::iso_from_millis(crate::time::now_millis() - days_ago * 24 * 60 * 60 * 1000)
    }

    fn snapshot(global: &[(&str, &str)], entries: Vec<Entry>) -> Snapshot {
        Snapshot {
            global: global
                .iter()
                .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
                .collect(),
            folders: vec![FolderMemory {
                name: "acme-j".to_owned(),
                path: PathBuf::from("/work/acme-j"),
                entries,
            }],
            global_sessions: HashMap::new(),
            last_used: HashMap::new(),
            outcomes: HashMap::new(),
            prompt_bytes: DEFAULT_PROMPT_BYTES,
            rules_only: false,
        }
    }

    /// Any byte change moves a new chat's cached prefix, so the text is fixed.
    #[test]
    fn the_message_has_fixed_text() {
        let day = now(1);
        let built = build(&snapshot(
            &[("tone", "Be brief.")],
            vec![
                entry(
                    'a',
                    "tests",
                    Kind::Rule,
                    "Run tests through build.sh.",
                    "2026-11-10T10:00:00.000Z",
                ),
                entry(
                    'a',
                    "lesson-cargo-1",
                    Kind::Lesson,
                    "cargo test needs --no-fail-fast.",
                    &day,
                ),
            ],
        ))
        .unwrap();
        assert_eq!(
            built.message["content"],
            format!(
                "{INTRO}{SAVING}\n\nRules for every chat:\n- tone: Be brief.\n\nRules for this project (acme-j):\n- tests: Run tests through build.sh.\n\nNotes from this project's earlier chats, newest first:\n- {} lesson-cargo-1: cargo test needs --no-fail-fast.",
                &day[..10]
            )
        );
        assert_eq!(built.ledger.len(), 3);
        assert!(built.ledger.iter().all(|row| row["shown"] == true));
        assert_eq!(built.ledger[0]["id"], "g:tone");
        assert!(INTRO.starts_with("Memory from earlier chats follows."));
    }

    #[test]
    fn nothing_to_say_is_no_message() {
        assert!(build(&snapshot(&[], vec![])).is_none());
        assert!(delta(&[], Some(&snapshot(&[], vec![])), "s").is_none());
    }

    #[test]
    fn the_message_stays_under_its_ceiling_however_large_memory_is() {
        let mut entries = vec![];
        for index in 0..400 {
            entries.push(entry(
                'a',
                &format!("rule-{index:03}"),
                Kind::Rule,
                &"r".repeat(120),
                &now(index % 30),
            ));
            entries.push(entry(
                'a',
                &format!("note-{index:03}"),
                Kind::Lesson,
                &"n".repeat(200),
                &now(index % 30),
            ));
        }
        let global: Vec<(String, String)> = (0..200)
            .map(|index| (format!("g{index}"), "g".repeat(100)))
            .collect();
        let mut memory = snapshot(&[], entries);
        memory.global = global;
        let built = build(&memory).unwrap();
        let text = built.message["content"].as_str().unwrap();
        assert!(
            text.len() <= DEFAULT_PROMPT_BYTES + INTRO.len() + SAVING.len() + 400,
            "{}",
            text.len()
        );
        assert!(text.contains("more entries are not listed here"));
        // Every rule is on the ledger, shown or not; a note only when it is shown.
        let rules = built
            .ledger
            .iter()
            .filter(|row| row["note"] != true)
            .count();
        assert_eq!(rules, 600);
        assert!(built.ledger.iter().any(|row| row["shown"] == false));
        memory.prompt_bytes = 2 * DEFAULT_PROMPT_BYTES;
        let larger = build(&memory).unwrap();
        assert!(larger.message["content"].as_str().unwrap().len() > text.len());
    }

    #[test]
    fn a_note_nobody_confirmed_for_long_is_not_listed_and_one_reminded_of_is() {
        let old = entry(
            'a',
            "old",
            Kind::Lesson,
            "An old note.",
            &now(DORMANT_DAYS + 5),
        );
        let mut memory = snapshot(&[("tone", "Be brief.")], vec![old.clone()]);
        let text = |memory: &Snapshot| {
            build(memory).unwrap().message["content"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(!text(&memory).contains("An old note."));
        assert!(text(&memory).contains("1 more entries are not listed here"));
        memory.last_used.insert(old.id(), now(2));
        assert!(text(&memory).contains("An old note."));
        // A note the user said did not help is not listed; a rule they marked still is. The
        // ledger names only what it shows, for the listing counters.
        let mut marked = entry('a', "marked", Kind::Lesson, "A marked note.", &now(1));
        marked.not_helpful_at = Some(now(0));
        let mut rule = entry('a', "rule", Kind::Rule, "A marked rule.", &now(1));
        rule.not_helpful_at = Some(now(0));
        let memory = snapshot(
            &[],
            vec![
                marked,
                rule,
                entry('a', "kept", Kind::Lesson, "Kept.", &now(1)),
            ],
        );
        let built = build(&memory).unwrap();
        let said = built.message["content"].as_str().unwrap();
        assert!(
            !said.contains("A marked note.") && said.contains("A marked rule."),
            "{said}"
        );
        let mut listed = listed_keys(&built.ledger);
        listed.sort();
        assert_eq!(
            listed,
            [
                ("a".repeat(32), "kept".to_owned()),
                ("a".repeat(32), "rule".to_owned())
            ]
        );
    }

    #[test]
    fn a_child_reads_the_rules_only() {
        let mut memory = snapshot(
            &[("tone", "Be brief.")],
            vec![
                entry(
                    'a',
                    "tests",
                    Kind::Rule,
                    "Run tests through build.sh.",
                    &now(1),
                ),
                entry('a', "note", Kind::Lesson, "A note.", &now(1)),
            ],
        );
        memory.rules_only = true;
        let text = build(&memory).unwrap().message["content"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(text.contains("- tests: Run tests through build.sh."));
        assert!(!text.contains("A note."));
        assert!(!text.contains("set_memory"));
        assert!(!text.contains("more entries"));
    }

    #[test]
    fn an_entry_two_folders_hold_is_listed_once() {
        let mut memory = snapshot(&[], vec![entry('a', "tests", Kind::Rule, "Same.", &now(1))]);
        memory.folders.push(FolderMemory {
            name: "acme-j-advent".to_owned(),
            path: PathBuf::from("/work/acme-j-advent"),
            entries: vec![
                entry('b', "tests", Kind::Rule, "Same.", &now(1)),
                entry('b', "style", Kind::Rule, "Only here.", &now(2)),
            ],
        });
        let text = build(&memory).unwrap().message["content"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(text.matches("- tests: Same.").count(), 1);
        assert!(text.contains("Rules for this project (acme-j, acme-j-advent):"));
        assert!(text.contains("- style: Only here."));
    }

    #[test]
    fn only_what_changed_goes_after_the_history() {
        let before = snapshot(
            &[("tone", "Be brief."), ("lang", "Answer in Turkish.")],
            vec![
                entry(
                    'a',
                    "tests",
                    Kind::Rule,
                    "Run tests through build.sh.",
                    &now(3),
                ),
                entry('a', "style", Kind::Rule, "Tabs.", &now(3)),
                entry('a', "note", Kind::Lesson, "A note.", &now(3)),
            ],
        );
        let ledger = build(&before).unwrap().ledger;
        assert!(
            delta(&ledger, Some(&before), "this").is_none(),
            "nothing changed, nothing sent"
        );

        let mut mine = entry('a', "mine", Kind::Rule, "Saved by this chat.", &now(0));
        mine.session_id = Some("this".to_owned());
        let mut theirs = entry('a', "theirs", Kind::Rule, "Saved by another chat.", &now(0));
        theirs.session_id = Some("other".to_owned());
        let after = snapshot(
            &[("tone", "Be very brief.")],
            vec![
                entry(
                    'a',
                    "tests",
                    Kind::Rule,
                    "Run tests through build.sh.",
                    &now(3),
                ),
                mine,
                theirs,
                entry('a', "note", Kind::Lesson, "A changed note.", &now(0)),
                entry('a', "note-2", Kind::Lesson, "A new note.", &now(0)),
            ],
        );
        let message = delta(&ledger, Some(&after), "this").unwrap();
        assert_eq!(
            message["content"],
            "Memory changed since this conversation's prompt was set.\nRules added or changed (they replace the earlier text):\n- tone: Be very brief.\n- theirs: Saved by another chat.\nRules removed (no longer in force): lang, style"
        );
        // The same state gives the same bytes on every request.
        assert_eq!(delta(&ledger, Some(&after), "this").unwrap(), message);
        let off = delta(&ledger, None, "this").unwrap();
        assert!(off["content"]
            .as_str()
            .unwrap()
            .contains("turned memory off"));
    }

    #[test]
    fn a_large_change_stays_under_its_ceiling() {
        let ledger = build(&snapshot(&[("tone", "Be brief.")], vec![]))
            .unwrap()
            .ledger;
        let many: Vec<Entry> = (0..200)
            .map(|index| {
                entry(
                    'a',
                    &format!("rule-{index}"),
                    Kind::Rule,
                    &"x".repeat(80),
                    &now(0),
                )
            })
            .collect();
        let message = delta(
            &ledger,
            Some(&snapshot(&[("tone", "Be brief.")], many)),
            "this",
        )
        .unwrap();
        let text = message["content"].as_str().unwrap();
        assert!(text.len() <= MAX_DELTA, "{}", text.len());
        assert!(text.ends_with("the rest arrives after the next summary."));
    }
}
