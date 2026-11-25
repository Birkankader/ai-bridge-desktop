//! The project-wide symbol tools of the built-in agent: `find_definitions` says where a name is
//! defined, `find_references` where it is used, and `map_project` lists the files the rest of a
//! project uses most, with what each one defines.
//!
//! Matching is by name. tree-sitter knows the shape of a file, not what a name refers to, so two
//! methods called `render` are one name here, and a result says so. The files come from
//! `symbol_index`: parsed once, kept in memory until they change, never written anywhere.

use super::{
    files, grammars, outline, result_text, search_files, symbol_index, symbols, ToolContext,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The definitions `find_definitions` lists.
const MAX_DEFINITIONS: usize = 200;
/// `find_definitions` shows the source of its matches when there are no more than this many, and
/// spends at most this many lines on it: a definition that does not fit in what is left is listed
/// without its source.
const SOURCE_DEFINITIONS: usize = 5;
const SOURCE_LINES: usize = 300;
/// The characters one line of that source keeps.
const MAX_SOURCE_LINE: usize = 400;
/// The names a search by words lists.
const MAX_WORD_MATCHES: usize = 30;
/// The uses `find_references` lists on one page, by default and at most.
const DEFAULT_REFERENCES: usize = 100;
const MAX_REFERENCES: usize = 500;
/// The definitions `find_references` names before its uses.
const NAMED_DEFINITIONS: usize = 10;
/// The files `map_project` lists, by default and at most.
const DEFAULT_MAP_FILES: usize = 30;
const MAX_MAP_FILES: usize = 200;
/// The definitions a project map shows for one file.
const MAP_DEFINITIONS: usize = 15;
/// The characters a line of source keeps in a result.
const MAX_LINE: usize = 200;
/// PageRank's damping, and the rounds it runs at most.
const DAMPING: f64 = 0.85;
const ROUNDS: usize = 60;

/// The kinds a project map shows even when no other file uses them.
const SHAPES: &[&str] = &[
    "class",
    "interface",
    "enum",
    "record",
    "annotation",
    "struct",
    "union",
    "type",
    "trait",
    "module",
    "namespace",
    "impl",
    "function",
    "method",
    "constructor",
    "macro",
    "delegate",
];

const SEPARATORS: [char; 3] = ['.', ':', '#'];

/// A name's qualifier and its last part, split at the last separator outside generic arguments:
/// (`Map<K, V>`, `get`) for `Map<K, V>::get`.
fn split_last(name: &str) -> (&str, &str) {
    let name = name.trim_end_matches(SEPARATORS);
    let mut depth = 0usize;
    for (at, character) in name.char_indices().rev() {
        match character {
            '>' => depth += 1,
            '<' => depth = depth.saturating_sub(1),
            _ if depth == 0 && SEPARATORS.contains(&character) => {
                return (
                    name[..at].trim_end_matches(SEPARATORS),
                    &name[at + character.len_utf8()..],
                );
            }
            _ => {}
        }
    }
    ("", name)
}

/// A name without its qualifier and generic arguments: `render` for `View.render`, `View::render`
/// and `View#render`; `Foo` for `Foo<T>`.
fn bare(name: &str) -> &str {
    let (_, last) = split_last(name);
    last.split('<').next().unwrap_or(last)
}

/// A name as asked: its last part, and the part written before it (`View` in `View.render`).
struct Wanted {
    asked: String,
    name: String,
    qualifier: Option<String>,
    /// The name was written as words (`user defined 3d model`), so there is no one name to look for.
    spaced: bool,
}

/// The words of a name as someone writes it from memory, in lower case: split at spaces and
/// punctuation, at a capital after a small letter, at the end of a run of capitals and at a digit
/// after a letter (`UserDefined3DModels` is user, defined, 3d, models). A one-letter word says too
/// little and is left out unless nothing else is there. Each word once, in the order it first
/// comes; [`every_word`] keeps the repeats.
pub(super) fn words(text: &str) -> Vec<String> {
    let mut words = every_word(text);
    let mut seen = HashSet::new();
    words.retain(|word| seen.insert(word.clone()));
    words
}

/// The words of a text split as [`words`] splits them, every time each one comes.
pub(super) fn every_word(text: &str) -> Vec<String> {
    let characters = text.chars().collect::<Vec<_>>();
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for (at, &character) in characters.iter().enumerate() {
        if !character.is_alphanumeric() {
            words.push(std::mem::take(&mut current));
            continue;
        }
        let before = at
            .checked_sub(1)
            .map(|before| characters[before])
            .filter(|before| before.is_alphanumeric());
        let after_is_small = characters
            .get(at + 1)
            .is_some_and(|after| after.is_lowercase());
        let starts_a_word = before.is_some_and(|before| {
            (before.is_lowercase() && character.is_uppercase())
                || (before.is_alphabetic() && character.is_numeric())
                || (before.is_uppercase() && character.is_uppercase() && after_is_small)
        });
        if starts_a_word {
            words.push(std::mem::take(&mut current));
        }
        current.extend(character.to_lowercase());
    }
    words.push(current);
    words.retain(|word| !word.is_empty());
    if words.iter().any(|word| word.chars().count() > 1) {
        words.retain(|word| word.chars().count() > 1);
    }
    words
}

/// `spaced` says whether the tool also takes a name written as words.
fn wanted(args: &Value, spaced: bool) -> Result<Wanted, String> {
    let asked = args
        .get("name")
        .ok_or("name is required")?
        .as_str()
        .ok_or("name must be a string")?
        .trim();
    if asked.is_empty() {
        return Err("name must not be empty".into());
    }
    if asked.chars().any(char::is_whitespace) {
        if !spaced {
            return Err(
                "name must be one symbol name, such as render or View.render, with no spaces; search_files finds other text."
                    .into(),
            );
        }
        if words(asked).is_empty() {
            return Err("name must hold a letter or a digit".into());
        }
        return Ok(Wanted {
            asked: asked.to_owned(),
            name: asked.to_owned(),
            qualifier: None,
            spaced: true,
        });
    }
    let name = bare(asked);
    if name.is_empty() {
        return Err("name must name a symbol, such as render or View.render".into());
    }
    let (before, _) = split_last(asked);
    Ok(Wanted {
        asked: asked.to_owned(),
        name: name.to_owned(),
        qualifier: (!before.is_empty()).then(|| bare(before).to_owned()),
        spaced: false,
    })
}

/// How a name matched what was asked; the first kind that matched anything is the one listed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Match {
    Exact,
    Case,
    Part,
    /// The name holds every word of what was asked, in any order.
    Words,
}

fn name_match(candidate: &str, wanted: &str, lower: &str, parts: bool) -> Option<Match> {
    let candidate = bare(candidate);
    if candidate == wanted {
        return Some(Match::Exact);
    }
    let candidate = candidate.to_lowercase();
    if candidate == lower {
        Some(Match::Case)
    } else if parts && candidate.contains(lower) {
        Some(Match::Part)
    } else {
        None
    }
}

/// Whether a definition is inside `qualifier`, or names it itself (`Shape::area`).
fn qualified(symbols: &outline::Symbols, index: usize, qualifier: &str) -> bool {
    let definition = &symbols.definitions[index];
    let (before, _) = split_last(&definition.name);
    if !before.is_empty() && bare(before).eq_ignore_ascii_case(qualifier) {
        return true;
    }
    let mut parent = definition.parent;
    while let Some(at) = parent {
        if bare(&symbols.definitions[at].name).eq_ignore_ascii_case(qualifier) {
            return true;
        }
        parent = symbols.definitions[at].parent;
    }
    false
}

fn count_arg(args: &Value, key: &str, default: usize, max: usize) -> Result<usize, String> {
    match args.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .filter(|count| (1..=max as u64).contains(count))
            .map(|count| count as usize)
            .ok_or_else(|| format!("{key} must be between 1 and {max}")),
    }
}

fn offset_arg(args: &Value) -> Result<usize, String> {
    match args.get("offset") {
        None => Ok(0),
        Some(value) => value
            .as_u64()
            .map(|offset| offset as usize)
            .ok_or_else(|| "offset must be a whole number of 0 or more".to_string()),
    }
}

/// The source files of the call's scope, read for `name` (every file when `None`).
fn scan(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    args: &Value,
    name: Option<&str>,
) -> Result<symbol_index::Scan, String> {
    let glob = files::glob_matcher(args.get("glob"))?;
    symbol_index::scan(context, roots, path, glob.as_ref(), name)
}

/// The notes of a scan, and one more when it found no source file at all.
fn scan_notes(scan: &symbol_index::Scan) -> Vec<String> {
    let mut notes = scan.notes();
    if scan.sources == 0 {
        notes.push(format!(
            "No source file under this path is in a language these tools read ({}); search_files searches any text.",
            symbols::languages()
        ));
    }
    notes
}

/// `kind name`, and the definition it is inside.
fn described(symbols: &outline::Symbols, index: usize) -> String {
    let definition = &symbols.definitions[index];
    let mut text = format!("{} {}", definition.kind, definition.name);
    if let Some(parent) = definition.parent {
        let parent = &symbols.definitions[parent];
        text.push_str(&format!(" in {} {}", parent.kind, parent.name));
    }
    text
}

fn signature(line: &str) -> &str {
    line.trim_end().trim_end_matches('{').trim_end()
}

/// The uses of `names` in the files read: how many, and in how many files.
fn uses(scan: &symbol_index::Scan, names: &HashSet<&str>) -> (usize, usize) {
    let mut places = 0;
    let mut files = 0;
    for (_, symbols) in &scan.files {
        let here = symbols
            .references
            .iter()
            .filter(|reference| names.contains(bare(&reference.name)))
            .count();
        places += here;
        files += usize::from(here > 0);
    }
    (places, files)
}

/// `find_definitions`: where a name is defined, across the project.
pub(super) fn find_definitions(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    args: &Value,
) -> Result<Value, String> {
    let wanted = wanted(args, true)?;
    let mut found = Vec::new();
    let mut scan = symbol_index::Scan::default();
    if !wanted.spaced {
        scan = self::scan(context, roots, path, args, Some(&wanted.name))?;
        let lower = wanted.name.to_lowercase();
        for (file, (_, symbols)) in scan.files.iter().enumerate() {
            for (index, definition) in symbols.definitions.iter().enumerate() {
                if let Some(how) = name_match(&definition.name, &wanted.name, &lower, true) {
                    found.push((how, file, index));
                }
            }
        }
    }
    let mut notes = Vec::new();
    // No name is or holds what was asked: the model wrote it from memory. Look for the names that
    // hold each of its words, which a second read of the files finds by the longest one.
    let asked_words = words(&wanted.name);
    if found.is_empty() && (wanted.spaced || asked_words.len() > 1) {
        let longest = asked_words
            .iter()
            .max_by_key(|word| word.len())
            .map(String::as_str);
        scan = self::scan(context, roots, path, args, longest)?;
        let mut closest = Vec::new();
        for (file, (_, symbols)) in scan.files.iter().enumerate() {
            for (index, definition) in symbols.definitions.iter().enumerate() {
                let name = bare(&definition.name).to_lowercase();
                if asked_words.iter().all(|word| name.contains(word.as_str())) {
                    closest.push((name.chars().count(), file, index));
                }
            }
        }
        // The names with the least beside the words come first when there are too many to list.
        let all = closest.len();
        closest.sort();
        closest.truncate(MAX_WORD_MATCHES);
        if all > closest.len() {
            notes.push(format!(
                "{} more names hold these words and were not listed; add a word or narrow it with path or glob.",
                all - closest.len()
            ));
        }
        found = closest
            .into_iter()
            .map(|(_, file, index)| (Match::Words, file, index))
            .collect();
        found.sort_by_key(|&(_, file, index)| (file, index));
    }
    let best = found.iter().map(|(how, ..)| *how).min();
    found.retain(|(how, ..)| Some(*how) == best);
    match best {
        Some(Match::Words) => notes.insert(
            0,
            format!(
                "No definition is named `{}`; these names hold each of its words ({}).",
                wanted.name,
                asked_words.join(", ")
            ),
        ),
        Some(Match::Case) => notes.push(format!(
            "No definition is named exactly `{}`; these differ from it only in case.",
            wanted.name
        )),
        Some(Match::Part) => notes.push(format!(
            "No definition is named `{}`; these names contain it.",
            wanted.name
        )),
        _ => {}
    }
    if let Some(qualifier) = &wanted.qualifier {
        let inside = found
            .iter()
            .filter(|(_, file, index)| qualified(&scan.files[*file].1, *index, qualifier))
            .copied()
            .collect::<Vec<_>>();
        if inside.is_empty() {
            if !found.is_empty() {
                notes.push(format!(
                    "No `{}` is defined inside `{qualifier}`; these are every definition of `{}`.",
                    wanted.name, wanted.name
                ));
            }
        } else {
            found = inside;
        }
    }
    // A few matches come with their source, so the model need not ask for it in a second reply.
    let with_source = found.len() <= SOURCE_DEFINITIONS;
    let mut source_left = SOURCE_LINES;
    let mut without_source = 0;
    let mut sources: HashMap<usize, Option<Vec<String>>> = HashMap::new();
    let mut text = String::new();
    let mut last_file = None;
    for &(_, file, index) in found.iter().take(MAX_DEFINITIONS) {
        let (path, symbols) = &scan.files[file];
        if last_file != Some(file) {
            text.push_str(&format!("\n{}\n", path.display()));
            last_file = Some(file);
        }
        let definition = &symbols.definitions[index];
        text.push_str(&format!(
            "  {}-{} {}",
            definition.start,
            definition.end,
            described(symbols, index)
        ));
        let declared = signature(&definition.signature);
        if !declared.is_empty() {
            text.push_str(&format!(": {declared}"));
        }
        text.push('\n');
        if !with_source {
            continue;
        }
        let length = definition.end.saturating_sub(definition.start) + 1;
        let lines = sources
            .entry(file)
            .or_insert_with(|| source_lines(path))
            .as_ref()
            .and_then(|lines| lines.get(definition.start.saturating_sub(1)..definition.end))
            .filter(|_| length <= source_left);
        match lines {
            Some(lines) => {
                source_left -= length;
                for (offset, line) in lines.iter().enumerate() {
                    text.push_str(&format!("{}: {line}\n", definition.start + offset));
                }
            }
            None => without_source += 1,
        }
    }
    if !found.is_empty() && !with_source {
        notes.push(format!(
            "The source is shown when at most {SOURCE_DEFINITIONS} definitions match; narrow it with path, glob or a qualified name, or read one with read_file (offset its first line, limit its line count)."
        ));
    } else if without_source > 0 {
        notes.push(format!(
            "The source of {without_source} of these is not shown: one result shows at most {SOURCE_LINES} lines of source. Read it with read_file (offset its first line, limit its line count); list_symbols shows what is inside it."
        ));
    }
    let all_files = found
        .iter()
        .map(|(_, file, _)| *file)
        .collect::<HashSet<_>>()
        .len();
    if found.len() > MAX_DEFINITIONS {
        notes.push(format!(
            "{} more definitions were not listed; narrow it with path, glob or a qualified name such as View.{}.",
            found.len() - MAX_DEFINITIONS,
            wanted.name
        ));
    }
    let names = found
        .iter()
        .map(|&(_, file, index)| bare(&scan.files[file].1.definitions[index].name))
        .collect::<HashSet<_>>();
    let (places, used_in) = uses(&scan, &names);
    let header = if found.is_empty() {
        format!(
            "No definition of `{}` in the {} source files read.\n",
            wanted.asked, scan.sources
        )
    } else {
        let used = if places == 0 {
            "no file read uses it by name".to_string()
        } else {
            format!(
                "used by name at {places} places in {used_in} files; find_references lists them"
            )
        };
        format!(
            "{} definitions of `{}` in {all_files} files ({used}):\n",
            found.len(),
            wanted.asked
        )
    };
    notes.extend(scan_notes(&scan));
    let mut result = result_text(context, &format!("{header}{text}"))?;
    result["symbolCount"] = json!(found.len());
    result["fileCount"] = json!(all_files);
    result["referenceCount"] = json!(places);
    result["sourceFiles"] = json!(scan.sources);
    if !notes.is_empty() {
        result["notice"] = json!(notes.join(" "));
    }
    Ok(result)
}

/// Every line of one file as `read_file` shows a line, read again for a result. `None` when the file
/// can no longer be read as text.
fn source_lines(path: &Path) -> Option<Vec<String>> {
    let bytes = files::read_limited(path, symbols::MAX_PARSE_BYTES).ok()?;
    let (text, _) = search_files::decode_text(bytes)?;
    Some(
        text.lines()
            .map(|line| match line.char_indices().nth(MAX_SOURCE_LINE) {
                Some((at, _)) => format!("{}…", &line[..at]),
                None => line.to_owned(),
            })
            .collect(),
    )
}

/// The lines asked for of one file, shortened, read again for a result.
fn lines_of(path: &Path, wanted: &HashSet<usize>) -> HashMap<usize, String> {
    let Ok(bytes) = files::read_limited(path, symbols::MAX_PARSE_BYTES) else {
        return HashMap::new();
    };
    let Some((text, _)) = search_files::decode_text(bytes) else {
        return HashMap::new();
    };
    text.lines()
        .enumerate()
        .filter(|(index, _)| wanted.contains(&(index + 1)))
        .map(|(index, line)| {
            let line = line.trim();
            let shown = match line.char_indices().nth(MAX_LINE) {
                Some((at, _)) => format!("{}…", &line[..at]),
                None => line.to_owned(),
            };
            (index + 1, shown)
        })
        .collect()
}

/// `find_references`: where a name is used, across the project, a page at a time.
pub(super) fn find_references(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    args: &Value,
) -> Result<Value, String> {
    let wanted = wanted(args, false)?;
    let limit = count_arg(args, "limit", DEFAULT_REFERENCES, MAX_REFERENCES)?;
    let offset = offset_arg(args)?;
    let scan = scan(context, roots, path, args, Some(&wanted.name))?;
    let lower = wanted.name.to_lowercase();
    let mut found = Vec::new();
    let mut defined = Vec::new();
    for (file, (_, symbols)) in scan.files.iter().enumerate() {
        for (index, reference) in symbols.references.iter().enumerate() {
            if let Some(how) = name_match(&reference.name, &wanted.name, &lower, false) {
                found.push((how, file, index));
            }
        }
        for (index, definition) in symbols.definitions.iter().enumerate() {
            if let Some(how) = name_match(&definition.name, &wanted.name, &lower, false) {
                defined.push((how, file, index));
            }
        }
    }
    let best = found.iter().map(|(how, ..)| *how).min();
    found.retain(|(how, ..)| Some(*how) == best);
    let best_definition = defined.iter().map(|(how, ..)| *how).min();
    defined.retain(|(how, ..)| Some(*how) == best_definition);
    let mut notes = Vec::new();
    if best == Some(Match::Case) {
        notes.push(format!(
            "No use is named exactly `{}`; these differ from it only in case.",
            wanted.name
        ));
    }
    if let Some(qualifier) = &wanted.qualifier {
        notes.push(format!(
            "A use is matched by its name alone, so these are every use of `{}`, not only those of `{qualifier}`.",
            wanted.name
        ));
    }
    let total = found.len();
    let all_files = found
        .iter()
        .map(|(_, file, _)| *file)
        .collect::<HashSet<_>>()
        .len();
    let mut text = if total == 0 {
        format!(
            "No use of `{}` in the {} source files read.\n",
            wanted.name, scan.sources
        )
    } else {
        format!(
            "`{}` is used at {total} places in {all_files} files. Uses are matched by name, so a different symbol with the same name is listed too.\n",
            wanted.name
        )
    };
    if !defined.is_empty() {
        let named = defined
            .iter()
            .take(NAMED_DEFINITIONS)
            .map(|&(_, file, index)| {
                let (path, symbols) = &scan.files[file];
                let definition = &symbols.definitions[index];
                format!(
                    "{} {}-{} {}",
                    path.display(),
                    definition.start,
                    definition.end,
                    described(symbols, index)
                )
            })
            .collect::<Vec<_>>();
        let more = defined.len().saturating_sub(NAMED_DEFINITIONS);
        text.push_str(&format!("Defined at: {}", named.join("; ")));
        if more > 0 {
            text.push_str(&format!("; and {more} more (find_definitions lists them)"));
        }
        text.push('\n');
    } else if total > 0 {
        text.push_str("No definition of it was found in the files read.\n");
    }
    let page = found
        .iter()
        .skip(offset)
        .take(limit)
        .copied()
        .collect::<Vec<_>>();
    let mut wanted_lines: HashMap<usize, HashSet<usize>> = HashMap::new();
    for &(_, file, index) in &page {
        wanted_lines
            .entry(file)
            .or_default()
            .insert(scan.files[file].1.references[index].line);
    }
    let texts = wanted_lines
        .into_iter()
        .map(|(file, lines)| {
            context.check_cancelled()?;
            Ok((file, lines_of(&scan.files[file].0, &lines)))
        })
        .collect::<Result<HashMap<_, _>, String>>()?;
    let mut last_file = None;
    for &(_, file, index) in &page {
        let (path, symbols) = &scan.files[file];
        if last_file != Some(file) {
            text.push_str(&format!("\n{}\n", path.display()));
            last_file = Some(file);
        }
        let reference = &symbols.references[index];
        text.push_str(&format!("  {} {}", reference.line, reference.kind));
        if let Some(enclosing) = reference.enclosing {
            let definition = &symbols.definitions[enclosing];
            text.push_str(&format!(
                " in {} {} ({}-{})",
                definition.kind, definition.name, definition.start, definition.end
            ));
        }
        if let Some(line) = texts
            .get(&file)
            .and_then(|lines| lines.get(&reference.line))
            .filter(|line| !line.is_empty())
        {
            text.push_str(&format!(": {line}"));
        }
        text.push('\n');
    }
    let shown_to = offset + page.len();
    if shown_to < total {
        notes.push(format!(
            "This page lists uses {}-{shown_to} of {total}; call find_references again with offset {shown_to} for the next page.",
            offset + 1
        ));
    } else if page.is_empty() && total > 0 {
        notes.push(format!("There are no uses after the first {offset}."));
    }
    notes.extend(scan_notes(&scan));
    let mut result = result_text(context, &text)?;
    result["referenceCount"] = json!(total);
    result["fileCount"] = json!(all_files);
    result["sourceFiles"] = json!(scan.sources);
    if !notes.is_empty() {
        result["notice"] = json!(notes.join(" "));
    }
    Ok(result)
}

/// The language a file's names belong to: a TypeScript file can use a JavaScript one, and a C++ file
/// a C header, but a `get` in a TypeScript file is never a Rust `get`.
fn family(path: &Path) -> Option<&'static str> {
    let grammar = path
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(grammars::for_extension)?;
    Some(match grammars::GRAMMARS[grammar].name {
        "JavaScript" | "TypeScript" | "TSX" => "JavaScript",
        "C" | "C++" => "C",
        other => other,
    })
}

/// Whether a path, below the folder mapped, is a test file or in a test folder.
fn is_test_path(path: &Path, base: &Path) -> bool {
    let relative = path.strip_prefix(base).unwrap_or(path);
    let folder = relative.parent().is_some_and(|parent| {
        parent.components().any(|component| {
            let name = component.as_os_str().to_string_lossy().to_ascii_lowercase();
            matches!(
                name.as_str(),
                "test" | "tests" | "__tests__" | "__mocks__" | "spec" | "testdata"
            )
        })
    });
    let name = relative
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    folder
        || stem == "tests"
        || stem == "test"
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem.ends_with("_spec")
        || stem.ends_with("Test")
        || stem.ends_with("Tests")
        || lower.starts_with("test_")
        || lower.contains(".test.")
        || lower.contains(".spec.")
}

/// Whether a definition is test code: inside a module called `tests` or `test` (Rust's `mod tests`).
fn in_tests(symbols: &outline::Symbols, index: usize) -> bool {
    let mut at = Some(index);
    while let Some(current) = at {
        let definition = &symbols.definitions[current];
        if definition.kind == "module" && matches!(definition.name.as_str(), "tests" | "test") {
            return true;
        }
        at = definition.parent;
    }
    false
}

/// How much one use of a name says, as in Aider's repository map: a long `snake_case` or
/// `camelCase` name means one thing, while `get`, a name many files define or a private `_name`
/// says little.
fn specificity(name: &str, definers: usize) -> f64 {
    let mut weight = 1.0;
    let compound = (name.contains('_') && name.chars().any(char::is_alphabetic))
        || (name.chars().any(char::is_uppercase) && name.chars().any(char::is_lowercase));
    if compound && name.chars().count() >= 8 {
        weight *= 10.0;
    }
    if name.starts_with('_') {
        weight *= 0.1;
    }
    if definers > 5 {
        weight *= 0.1;
    }
    weight
}

/// Each file's rank, and the other files that use a name it defines. A file that uses a name
/// another file of its language defines points at it, more strongly the more often it uses it,
/// the more specific the name and the fewer files define it, and a tenth as strongly through a
/// value (`x.len()`); PageRank over those links ranks the files the rest of the project leans on
/// first. Test code is never pointed at.
struct Ranking {
    rank: Vec<f64>,
    used_by: Vec<usize>,
    /// For a file and a name it defines: the other files that use that name.
    name_users: HashMap<(usize, String), usize>,
}

fn rank(files: &[(PathBuf, Arc<outline::Symbols>)], base: &Path) -> Ranking {
    let count = files.len();
    let families = files
        .iter()
        .map(|(path, _)| family(path))
        .collect::<Vec<_>>();
    let mut definers: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    // A macro's use (`json!`) names a macro, never the function of the same name.
    let mut macros: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (file, (path, symbols)) in files.iter().enumerate() {
        let Some(family) = families[file] else {
            continue;
        };
        if is_test_path(path, base) {
            continue;
        }
        for (index, definition) in symbols.definitions.iter().enumerate() {
            // `impl HashMap<…>` adds to a type defined elsewhere, often in a library: the type's own
            // definition is what a use of its name points at.
            if definition.kind == "impl" || in_tests(symbols, index) {
                continue;
            }
            let name = bare(&definition.name);
            let list = definers.entry((family, name)).or_default();
            if list.last() != Some(&file) {
                list.push(file);
            }
            if definition.kind == "macro" {
                let list = macros.entry((family, name)).or_default();
                if list.last() != Some(&file) {
                    list.push(file);
                }
            }
        }
    }
    let mut links: Vec<Vec<(usize, f64)>> = vec![Vec::new(); count];
    let mut users: Vec<HashSet<usize>> = vec![HashSet::new(); count];
    let mut name_users: HashMap<(usize, &str), HashSet<usize>> = HashMap::new();
    for (file, (_, symbols)) in files.iter().enumerate() {
        let Some(family) = families[file] else {
            continue;
        };
        // Uses by the name itself, and uses through a value (`x.len()`), which are mostly a
        // library's methods and say little about which file is meant.
        let mut used: HashMap<(&str, bool), (usize, usize)> = HashMap::new();
        for reference in &symbols.references {
            let counts = used
                .entry((bare(&reference.name), reference.kind == "macro"))
                .or_default();
            if reference.member {
                counts.1 += 1;
            } else {
                counts.0 += 1;
            }
        }
        let mut targets: HashMap<usize, f64> = HashMap::new();
        for ((name, macro_use), (plain, member)) in used {
            let named = if macro_use { &macros } else { &definers };
            let Some(list) = named.get(&(family, name)) else {
                continue;
            };
            // A name the file defines itself is most likely its own.
            if list.contains(&file) {
                continue;
            }
            let specific = specificity(name, list.len());
            let weight = (specific * (plain as f64).sqrt() + 0.1 * (member as f64).sqrt())
                / list.len() as f64;
            for &target in list {
                *targets.entry(target).or_default() += weight;
                // A file counts as used through names that say something.
                if plain > 0 && specific >= 1.0 {
                    users[target].insert(file);
                    name_users.entry((target, name)).or_default().insert(file);
                }
            }
        }
        let mut targets = targets.into_iter().collect::<Vec<_>>();
        targets.sort_by_key(|(target, _)| *target);
        links[file] = targets;
    }
    let mut rank = vec![1.0 / count.max(1) as f64; count];
    for _ in 0..ROUNDS {
        let mut next = vec![(1.0 - DAMPING) / count as f64; count];
        let mut dangling = 0.0;
        for (file, targets) in links.iter().enumerate() {
            let total = targets.iter().map(|(_, weight)| weight).sum::<f64>();
            if total <= 0.0 {
                dangling += rank[file];
                continue;
            }
            for &(target, weight) in targets {
                next[target] += DAMPING * rank[file] * weight / total;
            }
        }
        for value in &mut next {
            *value += DAMPING * dangling / count as f64;
        }
        let change = next
            .iter()
            .zip(&rank)
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>();
        rank = next;
        if change < 1e-10 {
            break;
        }
    }
    Ranking {
        rank,
        used_by: users.iter().map(HashSet::len).collect(),
        name_users: name_users
            .into_iter()
            .map(|((file, name), users)| ((file, name.to_owned()), users.len()))
            .collect(),
    }
}

/// The depth of a definition: 0 at the top of its file.
fn depth(symbols: &outline::Symbols, index: usize) -> usize {
    let mut depth = 0;
    let mut parent = symbols.definitions[index].parent;
    while let Some(at) = parent {
        depth += 1;
        parent = symbols.definitions[at].parent;
    }
    depth
}

/// `map_project`: the files the rest of the project uses most, with what each defines.
pub(super) fn map_project(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    args: &Value,
) -> Result<Value, String> {
    let limit = count_arg(args, "limit", DEFAULT_MAP_FILES, MAX_MAP_FILES)?;
    let scan = scan(context, roots, path, args, None)?;
    context.check_cancelled()?;
    let ranking = rank(&scan.files, path);
    let mut order = (0..scan.files.len())
        .filter(|&file| !scan.files[file].1.definitions.is_empty())
        .collect::<Vec<_>>();
    order.sort_by(|&a, &b| {
        ranking.rank[b]
            .total_cmp(&ranking.rank[a])
            .then(ranking.used_by[b].cmp(&ranking.used_by[a]))
            .then(a.cmp(&b))
    });
    let listed = order.len().min(limit);
    let mut text = format!(
        "{} source files read under {}; the {listed} that other files use most come first. A file counts as used when another file of its language uses a name it defines, matched by name; test code is not counted.\n",
        scan.files.len(),
        path.display()
    );
    let mut shown_definitions = 0;
    for &file in order.iter().take(limit) {
        let (path, symbols) = &scan.files[file];
        let used_by = ranking.used_by[file];
        let language = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(grammars::for_extension)
            .map_or("", |grammar| grammars::GRAMMARS[grammar].name);
        text.push_str(&format!("\n{} ({language}", path.display()));
        if used_by > 0 {
            text.push_str(&format!(
                ", used by {used_by} file{}",
                if used_by == 1 { "" } else { "s" }
            ));
        }
        text.push_str(")\n");
        // The top of the file first, then its members, the ones other files use first of all.
        let mut candidates = symbols
            .definitions
            .iter()
            .enumerate()
            .filter_map(|(index, definition)| {
                let depth = depth(symbols, index);
                let uses = ranking
                    .name_users
                    .get(&(file, bare(&definition.name).to_owned()))
                    .copied()
                    .unwrap_or(0);
                (depth <= 1
                    && !in_tests(symbols, index)
                    && (uses > 0 || SHAPES.contains(&definition.kind)))
                .then_some((depth, uses, index))
            })
            .collect::<Vec<_>>();
        let available = candidates.len();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        candidates.truncate(MAP_DEFINITIONS);
        candidates.sort_by_key(|(_, _, index)| *index);
        for &(depth, uses, index) in &candidates {
            let definition = &symbols.definitions[index];
            text.push_str(&format!(
                "{}{}-{} {} {}",
                "  ".repeat(depth + 1),
                definition.start,
                definition.end,
                definition.kind,
                definition.name
            ));
            if uses > 0 {
                text.push_str(&format!(" (used by {uses})"));
            }
            text.push('\n');
        }
        shown_definitions += candidates.len();
        if available > candidates.len() {
            text.push_str(&format!(
                "  … {} more; list_symbols lists them all\n",
                available - candidates.len()
            ));
        }
    }
    let mut notes = Vec::new();
    if order.len() > listed {
        notes.push(format!(
            "{} more files define something; raise limit (at most {MAX_MAP_FILES}) or narrow it with path or glob.",
            order.len() - listed
        ));
    }
    notes.extend(scan_notes(&scan));
    let mut result = result_text(context, &text)?;
    result["symbolCount"] = json!(shown_definitions);
    result["fileCount"] = json!(listed);
    result["sourceFiles"] = json!(scan.files.len());
    if !notes.is_empty() {
        result["notice"] = json!(notes.join(" "));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_loses_its_qualifier_and_generic_arguments() {
        assert_eq!(bare("View.render"), "render");
        assert_eq!(bare("Shape::area"), "area");
        assert_eq!(bare("View#render"), "render");
        assert_eq!(bare("Foo<T>"), "Foo");
        assert_eq!(bare("Map<K, V>::get"), "get");
        assert_eq!(bare("a::Foo<b::T>"), "Foo");
        assert_eq!(bare("render"), "render");
        let parsed = wanted(&json!({"name":"View.render"}), false).unwrap();
        assert_eq!(
            (parsed.name.as_str(), parsed.qualifier.as_deref()),
            ("render", Some("View"))
        );
        let parsed = wanted(&json!({"name":"a::b::C"}), false).unwrap();
        assert_eq!(
            (parsed.name.as_str(), parsed.qualifier.as_deref()),
            ("C", Some("b"))
        );
        let parsed = wanted(&json!({"name":"render"}), true).unwrap();
        assert_eq!((parsed.name.as_str(), parsed.qualifier), ("render", None));
        assert!(!parsed.spaced);
        assert!(wanted(&json!({"name":"two words"}), false).is_err());
        assert!(wanted(&json!({"name":"..."}), true).is_err());
        assert!(wanted(&json!({}), true).is_err());
        // Words are a name only where the tool looks for them, and only when they hold a word.
        let spaced = wanted(&json!({"name":" two  words "}), true).unwrap();
        assert!(spaced.spaced && spaced.qualifier.is_none());
        assert_eq!(spaced.name, "two  words");
        assert!(wanted(&json!({"name":". :"}), true).is_err());
    }

    #[test]
    fn a_name_is_cut_into_the_words_someone_would_remember() {
        let cut = |text: &str| words(text).join(" ");
        assert_eq!(cut("UserDefined3DModels"), "user defined 3d models");
        assert_eq!(
            cut("test048UserDefined3DModels"),
            "test 048user defined 3d models"
        );
        assert_eq!(cut("Models3DUserDefined"), "models 3d user defined");
        assert_eq!(cut("HTTPServer"), "http server");
        assert_eq!(cut("snake_case-name.part"), "snake case name part");
        assert_eq!(cut("user  defined 3d"), "user defined 3d");
        assert_eq!(cut("render"), "render");
        // A word said twice is one word, and a single letter says too little beside a real word.
        assert_eq!(cut("get a Get"), "get");
        assert_eq!(cut("x"), "x");
        assert_eq!(cut(" . "), "");
    }

    #[test]
    fn the_file_others_use_ranks_first() {
        let grammar = grammars::for_extension("java").unwrap();
        let parse = |text: &str| {
            Arc::new(
                outline::read(
                    grammar,
                    text,
                    true,
                    &std::sync::atomic::AtomicBool::new(false),
                )
                .unwrap(),
            )
        };
        let files = vec![
            (
                PathBuf::from("A.java"),
                parse("class A { void a() { new Core().run(); } }"),
            ),
            (
                PathBuf::from("B.java"),
                parse("class B { void b() { new Core().run(); new A().a(); } }"),
            ),
            (
                PathBuf::from("Core.java"),
                parse("class Core { void run() { } }"),
            ),
        ];
        let ranking = rank(&files, Path::new(""));
        assert!(ranking.rank[2] > ranking.rank[0], "{:?}", ranking.rank);
        assert!(ranking.rank[0] > ranking.rank[1], "{:?}", ranking.rank);
        assert_eq!(ranking.used_by, vec![1, 0, 2]);
        assert_eq!(ranking.name_users[&(2, "Core".to_string())], 2);
        // `.run()` is a use through a value.
        assert_eq!(ranking.name_users.get(&(2, "run".to_string())), None);
        let total = ranking.rank.iter().sum::<f64>();
        assert!((total - 1.0).abs() < 1e-6, "{total}");
    }

    #[test]
    fn a_use_points_only_at_code_of_its_language_that_is_not_a_test() {
        let parse = |extension: &str, text: &str| {
            let grammar = grammars::for_extension(extension).unwrap();
            Arc::new(
                outline::read(
                    grammar,
                    text,
                    true,
                    &std::sync::atomic::AtomicBool::new(false),
                )
                .unwrap(),
            )
        };
        let files = vec![
            (
                PathBuf::from("src/store.rs"),
                parse(
                    "rs",
                    "pub fn get() {}\n#[cfg(test)]\nmod tests { pub fn helper() {} }\n",
                ),
            ),
            (
                PathBuf::from("src/user.rs"),
                parse("rs", "fn go() { get(); helper(); }\n"),
            ),
            (
                PathBuf::from("web/app.ts"),
                parse("ts", "function go() { get(); helper(); }\n"),
            ),
            (
                PathBuf::from("tests/util.rs"),
                parse("rs", "pub fn get_all() {}\n"),
            ),
            (
                PathBuf::from("src/caller.rs"),
                parse("rs", "fn go() { get_all(); }\n"),
            ),
            (
                PathBuf::from("src/list.rs"),
                parse("rs", "pub fn is_empty() {}\n"),
            ),
            (
                PathBuf::from("src/other.rs"),
                parse("rs", "fn go(values: V) { values.is_empty(); }\n"),
            ),
            (
                PathBuf::from("src/http.rs"),
                parse("rs", "pub fn json_body() {}\n"),
            ),
            (
                PathBuf::from("src/send.rs"),
                parse("rs", "fn go() { json_body!(1); }\n"),
            ),
            (
                PathBuf::from("src/ext.rs"),
                parse("rs", "impl Extra for HashMap<String, String> {}\n"),
            ),
            (
                PathBuf::from("src/maps.rs"),
                parse("rs", "fn go(map: HashMap<String, String>) {}\n"),
            ),
        ];
        let ranking = rank(&files, Path::new(""));
        // The Rust user, not the TypeScript file; and the test helper and test file are no target.
        // `values.is_empty()` in the last file is a use through a value, so it makes no file used.
        // `json_body!` names a macro, so it is no use of the function `json_body`.
        // An impl of a library's `HashMap` does not make its file the `HashMap` others use.
        assert_eq!(ranking.used_by, vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(ranking.rank[5] > ranking.rank[6], "{:?}", ranking.rank);
        assert_eq!(ranking.name_users.get(&(0, "helper".to_string())), None);
        assert!(is_test_path(
            Path::new("D:/p/src/a_test.go"),
            Path::new("D:/p")
        ));
        assert!(is_test_path(
            Path::new("D:/p/src/MapTest.java"),
            Path::new("D:/p")
        ));
        assert!(is_test_path(
            Path::new("D:/p/web/a.test.tsx"),
            Path::new("D:/p")
        ));
        assert!(is_test_path(
            Path::new("D:/p/pkg/test_io.py"),
            Path::new("D:/p")
        ));
        assert!(is_test_path(
            Path::new("D:/p/src/__tests__/a.ts"),
            Path::new("D:/p")
        ));
        assert!(!is_test_path(
            Path::new("D:/test/p/src/latest.rs"),
            Path::new("D:/test/p")
        ));
        assert!(specificity("read_session", 1) > specificity("get", 1));
        assert!(specificity("ToolContext", 1) > specificity("Env", 1));
        assert!(specificity("render", 6) < specificity("render", 1));
    }
}
