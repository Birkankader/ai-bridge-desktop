//! The symbol tools of the built-in agent. `list_symbols` gives one source file's outline: its
//! classes, functions and methods with the lines each one covers, so a model reads the one method it
//! wants instead of paging through the file to find it.
//!
//! Symbols come from tree-sitter (`outline`), with no index on disk and nothing written anywhere.

use super::{files, grammars, outline, paths, result_text, search_files, ToolContext};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The largest file read for its symbols. A generated header of 6.7 MiB parses in under two
/// seconds, and the parser stops itself after five.
pub(super) const MAX_PARSE_BYTES: usize = 8 * 1024 * 1024;
/// The definitions one outline lists; `name` narrows a longer one.
const MAX_LISTED: usize = 2000;

/// The languages the symbol tools read, for a message.
pub(super) fn languages() -> String {
    grammars::GRAMMARS
        .iter()
        .map(|grammar| grammar.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// One file read for its symbols.
struct Source {
    grammar: usize,
    text: String,
    /// Bytes that are not UTF-8 were replaced to read it.
    lossy: bool,
}

fn source(roots: &[PathBuf], path: &Path) -> Result<Source, String> {
    // The outline shows the line that declares each symbol, so a secret file is not read here.
    if paths::is_secret_file(path) {
        return Err(
            "This file's name marks it as secret; read_file can read it after an approval.".into(),
        );
    }
    let grammar = path
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(grammars::for_extension)
        .ok_or_else(|| {
            format!(
                "list_symbols reads {} files; read this one with read_file or search it with search_files.",
                languages()
            )
        })?;
    paths::revalidate(roots, path, false)?;
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_PARSE_BYTES as u64 {
        return Err(format!(
            "The file is over {} MiB; read it in pages with read_file.",
            MAX_PARSE_BYTES / (1024 * 1024)
        ));
    }
    let bytes = files::read_limited(path, MAX_PARSE_BYTES)?;
    let (text, lossy) = search_files::decode_text(bytes).ok_or("The file is not text.")?;
    Ok(Source {
        grammar,
        text,
        lossy,
    })
}

/// The line that declares a symbol, without the brace that opens its body.
fn signature(line: &str) -> &str {
    line.trim_end().trim_end_matches('{').trim_end()
}

/// `list_symbols`: one file's definitions, nested as in the file.
pub(super) fn list(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    args: &Value,
) -> Result<Value, String> {
    if !path.is_file() {
        return Err("path must be one source file; list_symbols does not read a folder.".into());
    }
    let filter = match args.get("name") {
        None => None,
        Some(value) => {
            let name = value.as_str().ok_or("name must be a string")?.trim();
            if name.is_empty() {
                return Err("name must not be empty".into());
            }
            Some(name.to_lowercase())
        }
    };
    let source = source(roots, path)?;
    context.check_cancelled()?;
    let symbols = outline::read(source.grammar, &source.text, false, &context.cancelled)?;
    let definitions = &symbols.definitions;
    let mut shown = vec![filter.is_none(); definitions.len()];
    let mut matched = 0;
    if let Some(filter) = &filter {
        for (index, definition) in definitions.iter().enumerate() {
            if !definition.name.to_lowercase().contains(filter.as_str()) {
                continue;
            }
            matched += 1;
            // The definitions around a match come along, so its place in the file shows.
            let mut at = Some(index);
            while let Some(current) = at {
                shown[current] = true;
                at = definitions[current].parent;
            }
        }
    }
    let lines = source.text.lines().count();
    let language = grammars::GRAMMARS[source.grammar].name;
    let mut text = format!(
        "{}: {language}, {lines} lines, {} definitions\n",
        path.display(),
        definitions.len()
    );
    let mut listed = 0;
    let mut left = 0;
    for (index, definition) in definitions.iter().enumerate() {
        if !shown[index] {
            continue;
        }
        if listed == MAX_LISTED {
            left += 1;
            continue;
        }
        let mut depth = 0;
        let mut parent = definition.parent;
        while let Some(current) = parent {
            depth += 1;
            parent = definitions[current].parent;
        }
        let declared = signature(&definition.signature);
        text.push_str(&format!(
            "{}{}-{} {} {}",
            "  ".repeat(depth),
            definition.start,
            definition.end,
            definition.kind,
            definition.name
        ));
        if !declared.is_empty() {
            text.push_str(&format!(": {declared}"));
        }
        text.push('\n');
        listed += 1;
    }
    let mut notes = Vec::new();
    if left > 0 {
        notes.push(format!(
            "{left} more definitions were not listed; narrow the outline with name."
        ));
    }
    if let Some(filter) = &filter {
        if matched == 0 {
            notes.push(format!("No definition's name contains `{filter}`."));
        }
    }
    if symbols.errors {
        notes.push(
            "The file has syntax the parser could not read; a definition near it may be missing."
                .into(),
        );
    }
    if source.lossy {
        notes.push(
            "The file is not UTF-8 text; characters that are not UTF-8 are shown as \u{fffd}."
                .into(),
        );
    }
    let mut result = result_text(context, &text)?;
    result["symbolCount"] = json!(listed);
    result["language"] = json!(language);
    result["totalLines"] = json!(lines);
    if !notes.is_empty() {
        result["notice"] = json!(notes.join(" "));
    }
    Ok(result)
}
