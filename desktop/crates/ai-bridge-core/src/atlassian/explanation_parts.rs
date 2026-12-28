//! What the explanation of a pull request is made of: its parts as the model writes them, cleaned
//! for the page, and the code each one points at.
//!
//! The model never supplies the code a reader sees. It names a place (`path`, `side`, `from`, `to`,
//! and `first`, the text of the first line), and [`Sources`] reads those lines itself: the new side
//! from the checkout of the branch, the old side from the diff. A place whose lines do not hold
//! what the model said they do is moved to where that text is, or left out and counted
//! ([`Cleaned::left_out`]), so the page can say that something was not shown. That is what makes an
//! explanation safe to learn from: its words may be wrong, its code may not.

use super::bitbucket;
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

/// The parts of an explanation, in the order they are written and read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// What the change is, why it was made, what is different and which files play which role.
    Overview,
    /// The words and techniques a reader has to know first.
    Concepts,
    /// What runs, step by step, each step with its code.
    Flows,
    /// The choices the change made, what can go wrong, and the questions a senior would ask.
    Decisions,
    /// Questions and tasks to check oneself with.
    Quiz,
}

impl Part {
    pub const ALL: [Part; 5] = [
        Part::Overview,
        Part::Concepts,
        Part::Flows,
        Part::Decisions,
        Part::Quiz,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Flows => "flows",
            Self::Concepts => "concepts",
            Self::Decisions => "decisions",
            Self::Quiz => "quiz",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.as_str() == text)
    }

    /// Whether a reply's object is this part's: it has the key only this part has.
    pub fn fits(self, value: &Value) -> bool {
        match self {
            Self::Overview => value["headline"].is_string(),
            // One flow is written at a time.
            Self::Flows => value["steps"].is_array(),
            Self::Concepts => value["concepts"].is_array(),
            Self::Decisions => value["decisions"].is_array() || value["questions"].is_array(),
            Self::Quiz => value["questions"].is_array(),
        }
    }
}

/// The flows one explanation walks through at most.
pub const MAX_FLOWS: usize = 4;
const MAX_STEPS: usize = 14;
const MAX_PLACES: usize = 4;
const MAX_LINES: u64 = 60;
const MAX_LINE_CHARS: usize = 400;
const MAX_NOTES: usize = 12;
const MAX_LIST: usize = 16;
/// The longest text of one field.
const MAX_TEXT: usize = 4_000;
/// The largest file whose lines are read from the checkout.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// One line of a file as the page shows it: its text and what the pull request did to it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    text: String,
    /// `added` on the new side, `removed` on the old one, none for a line that did not change.
    change: Option<&'static str>,
}

type Lines = Rc<BTreeMap<u64, Line>>;

/// The two sides of the change, read as they are asked for: the branch's files from its checkout
/// (or, without one, only the lines the diff shows) and the files before it from the diff.
pub struct Sources<'a> {
    checkout: Option<PathBuf>,
    diff: &'a Value,
    read: RefCell<HashMap<(String, bool), Option<Lines>>>,
}

impl<'a> Sources<'a> {
    pub fn new(checkout: Option<&Path>, diff: &'a Value) -> Self {
        Self {
            // A link in the path of the temp folder is followed once, here, so a file of the
            // checkout can be told from one a link in the branch leads out to.
            checkout: checkout.and_then(|path| std::fs::canonicalize(path).ok()),
            diff,
            read: RefCell::new(HashMap::new()),
        }
    }

    fn entry(&self, path: &str, old: bool) -> Option<&'a Value> {
        let side = if old { "source" } else { "destination" };
        self.diff["diffs"]
            .as_array()?
            .iter()
            .find(|entry| entry[side]["toString"].as_str() == Some(path))
    }

    /// The lines of one side the diff itself shows, by their number on that side.
    fn diff_lines(&self, path: &str, old: bool) -> BTreeMap<u64, Line> {
        let mut lines = BTreeMap::new();
        let Some(entry) = self.entry(path, old) else {
            return lines;
        };
        let (number, own, change) = if old {
            ("source", "REMOVED", "removed")
        } else {
            ("destination", "ADDED", "added")
        };
        for hunk in entry["hunks"].as_array().into_iter().flatten() {
            for segment in hunk["segments"].as_array().into_iter().flatten() {
                let kind = segment["type"].as_str().unwrap_or("CONTEXT");
                if kind != own && kind != "CONTEXT" {
                    continue;
                }
                for line in segment["lines"].as_array().into_iter().flatten() {
                    if let Some(at) = line[number].as_u64() {
                        lines.insert(
                            at,
                            Line {
                                text: line["line"].as_str().unwrap_or("").to_owned(),
                                change: (kind == own).then_some(change),
                            },
                        );
                    }
                }
            }
        }
        lines
    }

    /// A file of the checkout, when `path` names a plain file inside it: no way up, no link out.
    fn file(&self, path: &str) -> Option<String> {
        let root = self.checkout.as_ref()?;
        let relative = Path::new(path);
        if relative.as_os_str().is_empty()
            || !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        let real = std::fs::canonicalize(root.join(relative)).ok()?;
        let meta = std::fs::metadata(&real).ok()?;
        if !real.starts_with(root) || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return None;
        }
        let bytes = std::fs::read(&real).ok()?;
        if bytes.contains(&0) {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn lines(&self, path: &str, old: bool) -> Option<Lines> {
        let key = (path.to_owned(), old);
        if let Some(known) = self.read.borrow().get(&key) {
            return known.clone();
        }
        let shown = self.diff_lines(path, old);
        let lines = match (!old).then(|| self.file(path)).flatten() {
            Some(text) => (1u64..)
                .zip(text.lines())
                .map(|(number, text)| {
                    let line = Line {
                        text: text.trim_end_matches('\r').to_owned(),
                        change: shown.get(&number).and_then(|line| line.change),
                    };
                    (number, line)
                })
                .collect(),
            None => shown,
        };
        let lines = (!lines.is_empty()).then(|| Rc::new(lines));
        self.read.borrow_mut().insert(key, lines.clone());
        lines
    }

    /// The place a model named, as the page shows it: the real lines, their change, and the notes
    /// on single lines. None when there is no such file or line, or when the text the model gave
    /// for the first line is nowhere in the file.
    fn place(&self, named: &Value) -> Option<Value> {
        let (path, line_in_path) =
            bitbucket::reviewer_path(named["path"].as_str().unwrap_or_default());
        if path.is_empty() {
            return None;
        }
        let asked_old = named["side"].as_str() == Some("old");
        // A deleted file has no new side and a new one no old side: the side it has is meant.
        let (old, lines) = match self.lines(&path, asked_old) {
            Some(lines) => (asked_old, lines),
            None => (!asked_old, self.lines(&path, !asked_old)?),
        };
        let from = number(&named["from"]).or(line_in_path)?;
        let to = number(&named["to"]).unwrap_or(from);
        let (from, to) = (from.min(to), from.max(to));
        let moved = shift(&lines, from, named["first"].as_str().unwrap_or(""))?;
        let start = from.checked_add_signed(moved)?;
        let end = to
            .checked_add_signed(moved)?
            .min(start.saturating_add(MAX_LINES - 1));
        let shown: Vec<Value> = lines
            .range(start..=end)
            .map(|(number, line)| {
                let mut shown = json!({"n": number, "text": cut_line(&line.text)});
                if let Some(change) = line.change {
                    shown["change"] = json!(change);
                }
                shown
            })
            .collect();
        let (first, last) = (shown.first()?["n"].clone(), shown.last()?["n"].clone());
        let notes: Vec<Value> = named["notes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|note| {
                let line = number(&note["line"])?.checked_add_signed(moved)?;
                let text = text(&note["text"])?;
                (lines.contains_key(&line) && (start..=end).contains(&line))
                    .then(|| json!({"line": line, "text": text}))
            })
            .take(MAX_NOTES)
            .collect();
        let mut place = json!({
            "path": path,
            "side": if old { "old" } else { "new" },
            "from": first,
            "to": last,
            "lines": shown,
        });
        if !notes.is_empty() {
            place["notes"] = Value::Array(notes);
        }
        Some(place)
    }
}

/// A line number a model wrote, as a number or as text.
fn number(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|number| *number > 0)
}

/// A line without what an editor or a model changes without meaning to: its indent and the width of
/// the spaces in it.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How far the lines the model means are from the numbers it gave. Models miscount; the text of
/// the first line says where the place really is. Without that text the numbers are taken as they
/// are, when the file has the line.
fn shift(lines: &BTreeMap<u64, Line>, from: u64, first: &str) -> Option<i64> {
    let wanted = plain(first);
    if wanted.is_empty() {
        return lines.contains_key(&from).then_some(0);
    }
    if lines
        .get(&from)
        .is_some_and(|line| plain(&line.text) == wanted)
    {
        return Some(0);
    }
    lines
        .iter()
        .filter(|(_, line)| plain(&line.text) == wanted)
        .min_by_key(|(number, _)| number.abs_diff(from))
        .and_then(|(number, _)| {
            i64::try_from(*number)
                .ok()?
                .checked_sub(i64::try_from(from).ok()?)
        })
}

fn cut_line(text: &str) -> String {
    if text.chars().count() <= MAX_LINE_CHARS {
        return text.to_owned();
    }
    text.chars().take(MAX_LINE_CHARS).collect::<String>() + "\u{2026}"
}

/// A field the model wrote, when it wrote something.
fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= MAX_TEXT {
        return Some(text.to_owned());
    }
    Some(text.chars().take(MAX_TEXT).collect::<String>() + "\u{2026}")
}

/// A part as the page takes it, and how many places in code the model named that are not there.
#[derive(Clone, Debug, PartialEq)]
pub struct Cleaned {
    pub part: Value,
    pub left_out: u64,
}

/// Reads one reply's object into the page's shape.
struct Cleaner<'a, 'b> {
    sources: &'a Sources<'b>,
    left_out: Cell<u64>,
}

impl Cleaner<'_, '_> {
    /// The places of one item, at most [`MAX_PLACES`]. A single place not in a list is one too.
    fn code(&self, value: &Value) -> Vec<Value> {
        let one = [value.clone()];
        let named = match value {
            Value::Array(list) => list.as_slice(),
            Value::Object(_) => one.as_slice(),
            _ => &[],
        };
        let mut places = Vec::new();
        for named in named {
            match self.sources.place(named) {
                Some(place) if places.len() < MAX_PLACES => places.push(place),
                Some(_) => {}
                None => self.left_out.set(self.left_out.get() + 1),
            }
        }
        places
    }

    /// The items of a list that have every one of `needed`, each with the texts of `wanted` it has
    /// and its code.
    fn items(&self, list: &Value, needed: &[&str], wanted: &[&str], most: usize) -> Vec<Value> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| self.item(item, needed, wanted))
            .take(most)
            .map(Value::Object)
            .collect()
    }

    fn item(&self, item: &Value, needed: &[&str], wanted: &[&str]) -> Option<Map<String, Value>> {
        let mut out = Map::new();
        for key in needed {
            out.insert((*key).to_owned(), json!(text(&item[*key])?));
        }
        for key in wanted {
            if let Some(text) = text(&item[*key]) {
                out.insert((*key).to_owned(), json!(text));
            }
        }
        let code = self.code(&item["code"]);
        if !code.is_empty() {
            out.insert("code".into(), Value::Array(code));
        }
        Some(out)
    }

    fn done(self, part: Value) -> Cleaned {
        Cleaned {
            part,
            left_out: self.left_out.get(),
        }
    }
}

fn texts(list: &Value, most: usize) -> Vec<Value> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
        .take(most)
        .map(Value::String)
        .collect()
}

/// `value` when it is one of `known`; otherwise nothing.
fn one_of(value: &Value, known: &[&'static str]) -> Option<&'static str> {
    let named = value.as_str()?.trim();
    known.iter().copied().find(|known| *known == named)
}

/// Where a reason comes from: written down by the author, or read out of the code by the model.
const REASON_SOURCES: [&str; 5] = ["description", "issue", "commits", "comments", "code"];
const STEP_KINDS: [&str; 7] = [
    "start", "read", "process", "decision", "external", "write", "end",
];
const CONCEPT_KINDS: [&str; 4] = ["domain", "technology", "pattern", "project"];

/// Every changed file of the diff with its counts and what kind of change it is, and the role the
/// model gave it. The list is the diff's: a file the model did not speak of is still there, and one
/// the pull request does not change is not.
fn files(diff: &Value, named: &Value) -> Vec<Value> {
    let mut roles: HashMap<String, String> = HashMap::new();
    for file in named.as_array().into_iter().flatten() {
        let (path, _) = bitbucket::reviewer_path(file["path"].as_str().unwrap_or_default());
        if let Some(role) = text(&file["role"]) {
            roles.entry(path).or_insert(role);
        }
    }
    diff["diffs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = bitbucket::diff_entry_path(entry)?;
            let source = entry["source"]["toString"].as_str();
            let destination = entry["destination"]["toString"].as_str();
            let kind = match (source, destination) {
                (None, Some(_)) => "new",
                (Some(_), None) => "deleted",
                (Some(from), Some(to)) if from != to => "renamed",
                _ => "changed",
            };
            let stats = bitbucket::diff_stats(&json!({"diffs": [entry]}));
            let mut file = json!({
                "path": path,
                "kind": kind,
                "added": stats.added,
                "removed": stats.removed,
            });
            if kind == "renamed" {
                file["was"] = json!(source);
            }
            let role = roles
                .get(path)
                .or_else(|| source.and_then(|source| roles.get(source)));
            if let Some(role) = role {
                file["role"] = json!(role);
            }
            Some(file)
        })
        .collect()
}

/// The first part: `headline`, `summary`, `why` with where that reason is from, what is different
/// (`changes`), every changed file with its role, the `flows` to explain next and what the model
/// could not make sure of.
pub fn overview(reply: &Value, sources: &Sources<'_>) -> Result<Cleaned, String> {
    let cleaner = Cleaner {
        sources,
        left_out: Cell::new(0),
    };
    let headline = text(&reply["headline"]).ok_or("The overview has no headline.")?;
    let summary = text(&reply["summary"]).ok_or("The overview has no summary.")?;
    let flows: Vec<Value> = reply["flows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|flow| {
            let mut out = json!({"name": text(&flow["name"])?});
            if let Some(about) = text(&flow["about"]) {
                out["about"] = json!(about);
            }
            Some(out)
        })
        .take(MAX_FLOWS)
        .collect();
    let mut part = json!({
        "headline": headline,
        "summary": summary,
        "changes": cleaner.items(&reply["changes"], &["topic", "after"], &["before"], 8),
        "files": files(sources.diff, &reply["files"]),
        "flows": flows,
        "unsure": texts(&reply["unsure"], MAX_LIST),
    });
    if let Some(why) = text(&reply["why"]) {
        part["why"] = json!(why);
        // A reason nobody wrote down is the model's own reading, and the page says so.
        part["whySource"] = json!(one_of(&reply["whySource"], &REASON_SOURCES).unwrap_or("code"));
    }
    Ok(cleaner.done(part))
}

/// One flow under the name the overview gave it: what it is for, what starts it, what goes in and
/// comes out, and its steps.
pub fn flow(reply: &Value, name: &str, sources: &Sources<'_>) -> Result<Cleaned, String> {
    let cleaner = Cleaner {
        sources,
        left_out: Cell::new(0),
    };
    let mut steps = Vec::new();
    for step in reply["steps"].as_array().into_iter().flatten() {
        let Some(mut item) = cleaner.item(step, &["title", "text"], &[]) else {
            continue;
        };
        item.insert(
            "kind".into(),
            json!(one_of(&step["kind"], &STEP_KINDS).unwrap_or("process")),
        );
        // How the step was done before the change, with the old code.
        let before = match &step["before"] {
            Value::String(_) => cleaner.item(&json!({"text": step["before"]}), &["text"], &[]),
            before => cleaner.item(before, &["text"], &[]),
        };
        if let Some(before) = before {
            item.insert("before".into(), Value::Object(before));
        }
        steps.push(Value::Object(item));
        if steps.len() == MAX_STEPS {
            break;
        }
    }
    if steps.is_empty() {
        return Err("The flow has no steps.".into());
    }
    let mut part = json!({
        "name": name,
        "steps": steps,
    });
    for key in ["goal", "starts", "input", "output"] {
        if let Some(text) = text(&reply[key]) {
            part[key] = json!(text);
        }
    }
    Ok(cleaner.done(part))
}

/// The words and techniques the reader needs, each said simply, then in depth, then where it is in
/// this change.
pub fn concepts(reply: &Value, sources: &Sources<'_>) -> Result<Cleaned, String> {
    let cleaner = Cleaner {
        sources,
        left_out: Cell::new(0),
    };
    let mut concepts = Vec::new();
    for concept in reply["concepts"].as_array().into_iter().flatten() {
        let Some(mut item) = cleaner.item(concept, &["term", "simple"], &["detail", "here"]) else {
            continue;
        };
        item.insert(
            "kind".into(),
            json!(one_of(&concept["kind"], &CONCEPT_KINDS).unwrap_or("technology")),
        );
        concepts.push(Value::Object(item));
        if concepts.len() == MAX_LIST {
            break;
        }
    }
    if concepts.is_empty() {
        return Err("The answer has no concepts.".into());
    }
    Ok(cleaner.done(json!({ "concepts": concepts })))
}

/// The choices the change made with their cost, the cases that can go wrong, and the questions a
/// senior developer would ask with their answers.
pub fn decisions(reply: &Value, sources: &Sources<'_>) -> Result<Cleaned, String> {
    let cleaner = Cleaner {
        sources,
        left_out: Cell::new(0),
    };
    let mut decisions = cleaner.items(
        &reply["decisions"],
        &["title", "reason"],
        &["choice", "alternative", "cost", "reasonSource"],
        MAX_LIST,
    );
    for decision in &mut decisions {
        let source = one_of(&decision["reasonSource"], &REASON_SOURCES).unwrap_or("code");
        decision["reasonSource"] = json!(source);
    }
    let risks = cleaner.items(&reply["risks"], &["title", "text"], &["handled"], MAX_LIST);
    let questions = cleaner.items(&reply["questions"], &["question", "answer"], &[], MAX_LIST);
    if decisions.is_empty() && risks.is_empty() && questions.is_empty() {
        return Err("The answer has no decisions, risks or questions.".into());
    }
    Ok(cleaner.done(json!({
        "decisions": decisions,
        "risks": risks,
        "questions": questions,
    })))
}

/// The questions and tasks to check oneself with. A question to choose from is kept only when it
/// has two options or more and exactly one of them is right.
pub fn quiz(reply: &Value, sources: &Sources<'_>) -> Result<Cleaned, String> {
    let cleaner = Cleaner {
        sources,
        left_out: Cell::new(0),
    };
    let mut questions = Vec::new();
    for question in reply["questions"].as_array().into_iter().flatten() {
        let options: Vec<Value> = question["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|option| {
                let mut out = json!({
                    "text": text(&option["text"])?,
                    "right": option["right"] == true,
                });
                if let Some(why) = text(&option["why"]) {
                    out["why"] = json!(why);
                }
                Some(out)
            })
            .take(6)
            .collect();
        if options.is_empty() {
            let Some(mut item) = cleaner.item(question, &["question", "expected"], &[]) else {
                continue;
            };
            item.insert("type".into(), json!("open"));
            questions.push(Value::Object(item));
        } else {
            let right = options.iter().filter(|each| each["right"] == true).count();
            if options.len() < 2 || right != 1 {
                continue;
            }
            let Some(mut item) = cleaner.item(question, &["question"], &[]) else {
                continue;
            };
            item.insert("type".into(), json!("choice"));
            item.insert("options".into(), Value::Array(options));
            questions.push(Value::Object(item));
        }
        if questions.len() == MAX_LIST {
            break;
        }
    }
    let tasks = cleaner.items(&reply["tasks"], &["title", "text"], &["answer"], 6);
    if questions.is_empty() && tasks.is_empty() {
        return Err("The answer has no questions that can be asked.".into());
    }
    Ok(cleaner.done(json!({ "questions": questions, "tasks": tasks })))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/thumbs.py b/src/thumbs.py
--- a/src/thumbs.py
+++ b/src/thumbs.py
@@ -1,4 +1,5 @@
 import os
-magick.run_command('resize', source=image)
-magick.run_command('write', input='thumbnail')
+ds = pillow.Open(image)
+pillow.Thumbnail(out, ds, 'thumbnail')
+ds = None
 print('done')
diff --git a/old/magick.py b/old/magick.py
--- a/old/magick.py
+++ /dev/null
@@ -1,2 +0,0 @@
-def session():
-    return magick.init()
";

    fn checkout() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(
            root.path().join("src/thumbs.py"),
            "import os\r\nds = pillow.Open(image)\r\npillow.Thumbnail(out, ds, 'thumbnail')\r\nds = None\r\nprint('done')\r\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn code_is_read_from_the_file_and_marked_as_the_diff_marks_it() {
        let root = checkout();
        let diff = bitbucket::diff_from_unified(DIFF);
        let sources = Sources::new(Some(root.path()), &diff);
        let place = sources
            .place(&json!({
                "path": "src/thumbs.py", "from": 1, "to": 3, "first": "import  os",
                "notes": [{"line": 3, "text": "Computes the thumbnail"}, {"line": 9, "text": "nowhere"}],
            }))
            .unwrap();
        assert_eq!(
            place,
            json!({
                "path": "src/thumbs.py", "side": "new", "from": 1, "to": 3,
                "lines": [
                    {"n": 1, "text": "import os"},
                    {"n": 2, "text": "ds = pillow.Open(image)", "change": "added"},
                    {"n": 3, "text": "pillow.Thumbnail(out, ds, 'thumbnail')", "change": "added"},
                ],
                "notes": [{"line": 3, "text": "Computes the thumbnail"}],
            })
        );
    }

    #[test]
    fn a_miscounted_place_moves_to_its_first_line_with_its_notes() {
        let root = checkout();
        let diff = bitbucket::diff_from_unified(DIFF);
        let sources = Sources::new(Some(root.path()), &diff);
        let place = sources
            .place(&json!({
                "path": "src/thumbs.py", "from": 1, "to": 2, "first": "pillow.Thumbnail(out, ds, 'thumbnail')",
                "notes": [{"line": 2, "text": "Closes the file"}],
            }))
            .unwrap();
        assert_eq!((&place["from"], &place["to"]), (&json!(3), &json!(4)));
        assert_eq!(place["notes"][0]["line"], 4);
    }

    #[test]
    fn a_place_that_is_not_there_is_left_out() {
        let root = checkout();
        std::fs::write(root.path().parent().unwrap().join("outside.txt"), "secret").unwrap();
        let diff = bitbucket::diff_from_unified(DIFF);
        let sources = Sources::new(Some(root.path()), &diff);
        for named in [
            json!({"path": "src/thumbs.py", "from": 2, "first": "pillow.Rotate(out, ds)"}),
            json!({"path": "src/thumbs.py", "from": 40}),
            json!({"path": "src/thumbs.py"}),
            json!({"path": "src/aspect.py", "from": 1}),
            json!({"path": "../outside.txt", "from": 1}),
            json!({"path": "", "from": 1}),
        ] {
            assert_eq!(sources.place(&named), None, "{named}");
        }
        let cleaned = flow(
            &json!({"steps": [{"title": "Open", "text": "Opens the picture",
                "code": [{"path": "src/thumbs.py", "from": 2}, {"path": "src/aspect.py", "from": 1}]}]}),
            "Thumbnail",
            &sources,
        )
        .unwrap();
        assert_eq!(cleaned.left_out, 1);
        assert_eq!(
            cleaned.part["steps"][0]["code"].as_array().unwrap().len(),
            1
        );
        assert_eq!(cleaned.part["name"], "Thumbnail");
    }

    #[test]
    fn the_old_code_comes_from_the_diff_and_a_deleted_file_has_only_that() {
        let root = checkout();
        let diff = bitbucket::diff_from_unified(DIFF);
        let sources = Sources::new(Some(root.path()), &diff);
        let old = sources
            .place(&json!({"path": "src/thumbs.py", "side": "old", "from": 2, "to": 3}))
            .unwrap();
        assert_eq!(old["side"], "old");
        assert_eq!(old["lines"][1]["change"], "removed");
        assert_eq!(
            old["lines"][0]["text"],
            "magick.run_command('resize', source=image)"
        );
        // Named on the side it does not have.
        let deleted = sources
            .place(&json!({"path": "old/magick.py", "side": "new", "from": 1, "to": 2}))
            .unwrap();
        assert_eq!(deleted["side"], "old");
    }

    #[test]
    fn without_a_checkout_the_lines_the_diff_shows_are_enough() {
        let diff = bitbucket::diff_from_unified(DIFF);
        let sources = Sources::new(None, &diff);
        let place = sources
            .place(&json!({"path": "src/thumbs.py", "from": 2, "to": 4}))
            .unwrap();
        assert_eq!(place["lines"].as_array().unwrap().len(), 3);
        assert_eq!(place["lines"][0]["change"], "added");
    }

    #[test]
    fn the_overview_lists_every_changed_file_and_no_other() {
        let diff = bitbucket::diff_from_unified(DIFF);
        let sources = Sources::new(None, &diff);
        let cleaned = overview(
            &json!({
                "headline": "Thumbnail moves to Pillow",
                "summary": "The thumbnail is computed by Pillow.",
                "why": "ImageMagick needed a session.",
                "whySource": "guess",
                "changes": [{"topic": "Engine", "before": "ImageMagick", "after": "Pillow"}, {"topic": "No after"}],
                "files": [{"path": "./src/thumbs.py", "role": "Computes the thumbnail"}, {"path": "README.md", "role": "?"}],
                "flows": [{"name": "Thumbnail", "about": "From picture to thumbnail"}, {"about": "no name"}],
                "unsure": ["Whether the output is the same", ""],
            }),
            &sources,
        )
        .unwrap();
        let part = cleaned.part;
        assert_eq!(part["whySource"], "code");
        assert_eq!(part["changes"].as_array().unwrap().len(), 1);
        assert_eq!(
            part["flows"],
            json!([{"name": "Thumbnail", "about": "From picture to thumbnail"}])
        );
        assert_eq!(part["unsure"], json!(["Whether the output is the same"]));
        assert_eq!(
            part["files"],
            json!([
                {"path": "src/thumbs.py", "kind": "changed", "added": 3, "removed": 2, "role": "Computes the thumbnail"},
                {"path": "old/magick.py", "kind": "deleted", "added": 0, "removed": 2},
            ])
        );
        assert!(overview(&json!({"headline": "x"}), &sources).is_err());
    }

    #[test]
    fn a_question_without_exactly_one_right_option_is_not_asked() {
        let diff = json!({"diffs": []});
        let sources = Sources::new(None, &diff);
        let option =
            |text: &str, right: bool| json!({"text": text, "right": right, "why": "because"});
        let cleaned = quiz(
            &json!({"questions": [
                {"question": "One right?", "options": [option("a", true), option("b", false)]},
                {"question": "Two right?", "options": [option("a", true), option("b", true)]},
                {"question": "None right?", "options": [option("a", false), option("b", false)]},
                {"question": "Say it", "expected": "In your words"},
                {"question": "No answer"},
            ]}),
            &sources,
        )
        .unwrap();
        let kinds: Vec<_> = cleaned.part["questions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|question| question["type"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(kinds, ["choice", "open"]);
        assert!(quiz(&json!({"questions": []}), &sources).is_err());
    }
}
