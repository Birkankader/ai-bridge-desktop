use super::{bounded, edit_lock, paths, result_text, string, ToolContext};
use crate::native::read_deny::ReadDeny;
use crate::search::fs::{stamp_file, FileStamp};
use globset::GlobMatcher;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub(super) const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 10000;
/// The lines one read returns when `limit` does not say.
const READ_LINES: usize = 2000;
/// A line longer than this is cut in a read, so one minified line cannot fill the page.
const MAX_LINE_BYTES: usize = 8 * 1024;
const MAX_NAMED_LINES: usize = 10;

#[derive(Clone, Copy)]
pub(crate) enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!("File exceeds the {limit} byte native text limit"));
    }
    Ok(bytes)
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    read_limited(path, MAX_FILE)
}

pub(crate) fn snapshot(path: &Path) -> Result<(Vec<u8>, FileStamp), String> {
    snapshot_up_to(path, MAX_FILE, "File exceeds the 2 MiB native text limit")
}

/// The same read with another limit: a file a command changed need not be text.
pub(crate) fn snapshot_up_to(
    path: &Path,
    limit: usize,
    too_large: &str,
) -> Result<(Vec<u8>, FileStamp), String> {
    let mut input = File::open(path).map_err(|e| e.to_string())?;
    let before = stamp_file(&input).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    (&mut input)
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(too_large.into());
    }
    let after = stamp_file(&input).map_err(|e| e.to_string())?;
    if before != after {
        return Err("File changed while reading the snapshot".into());
    }
    Ok((bytes, after))
}

pub(crate) fn decode(bytes: &[u8]) -> Result<(String, Encoding), String> {
    let (text, encoding) = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if bytes.len() % 2 != 0 {
            return Err("Malformed UTF-16 text".into());
        }
        let le = bytes[0] == 0xff;
        let words: Vec<_> = bytes[2..]
            .chunks_exact(2)
            .map(|b| {
                if le {
                    u16::from_le_bytes([b[0], b[1]])
                } else {
                    u16::from_be_bytes([b[0], b[1]])
                }
            })
            .collect();
        (
            String::from_utf16(&words).map_err(|_| "Malformed UTF-16 text")?,
            if le {
                Encoding::Utf16Le
            } else {
                Encoding::Utf16Be
            },
        )
    } else {
        let bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
        (
            std::str::from_utf8(if bom { &bytes[3..] } else { bytes })
                .map_err(|_| "Unsupported text encoding; binary files are not edited")?
                .to_owned(),
            if bom {
                Encoding::Utf8Bom
            } else {
                Encoding::Utf8
            },
        )
    };
    if binary(&text) {
        return Err(BINARY.into());
    }
    Ok((text, encoding))
}

const BINARY: &str = "Binary content is not supported by text tools";

pub(super) fn binary(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
}

fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [vec![0xef, 0xbb, 0xbf], text.as_bytes().to_vec()].concat(),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let le = matches!(encoding, Encoding::Utf16Le);
            let mut bytes = if le {
                vec![0xff, 0xfe]
            } else {
                vec![0xfe, 0xff]
            };
            for word in text.encode_utf16() {
                bytes.extend_from_slice(&if le {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                });
            }
            bytes
        }
    }
}

fn newlines(text: &str, base: &str) -> String {
    // Mixed newline files remain byte-for-byte intact outside the replaced range. The inserted
    // text follows the existing first newline; no whole-file normalization is performed by Edit.
    let crlf = base
        .find('\n')
        .is_some_and(|i| i > 0 && base.as_bytes()[i - 1] == b'\r');
    let lf = text.replace("\r\n", "\n");
    if crlf {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

pub(super) struct PreparedFile {
    name: String,
    path: PathBuf,
    before: Option<Vec<u8>>,
    before_stamp: Option<FileStamp>,
    after: Vec<u8>,
    before_text: String,
    after_text: String,
    /// How an `old_string` that matched nowhere exactly was found (`loose_edit`), one per edit.
    loose_notes: Vec<String>,
}

impl PreparedFile {
    pub(super) fn summary(&self) -> Value {
        json!({"tool":self.name,"path":self.path,"baseHash":self.before.as_deref().map(hash),"resultHash":hash(&self.after),"before":self.before_text,"after":self.after_text,"createsFile":self.before.is_none()})
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    /// Whether this proposal is a replacement in an existing file, so another can follow it.
    pub(super) fn is_edit(&self) -> bool {
        self.name == "edit_file"
    }
    /// The before and after text an approval card carries for this file.
    pub(super) fn text_len(&self) -> usize {
        self.before_text.len() + self.after_text.len()
    }
    /// One more exact replacement on top of what this file already proposes, for a patch that edits
    /// one file several times. It follows the same checks as the first one.
    pub(super) fn replace_next(&mut self, old: &str, new: &str) -> Result<(), String> {
        let encoding = match &self.before {
            Some(bytes) => decode(bytes)?.1,
            None => return Err("Edit requires an existing file".into()),
        };
        let old = newlines(old, &self.before_text);
        let new = newlines(new, &self.before_text);
        let mut note = None;
        let after_text = match check_match(&self.after_text, &old, &new, false, &self.path) {
            Ok(()) => crate::review::proposed_edit::apply_edit_operation(
                &self.after_text,
                crate::review::proposed_edit::EditOperation {
                    old_string: Some(&old),
                    new_string: Some(&new),
                    replace_all: false,
                },
            )
            .ok_or("Edit has no matching base")?,
            Err(error) => {
                let (after_text, how) =
                    loose_edit(&self.after_text, &old, &new, false, &self.path).ok_or(error)?;
                note = Some(how);
                after_text
            }
        };
        let after = encode(&after_text, encoding);
        if after.len() > MAX_FILE {
            return Err("Proposed file exceeds 2 MiB text limit".into());
        }
        decode(&after)?;
        self.after = after;
        self.after_text = after_text;
        self.loose_notes.extend(note);
        Ok(())
    }
    /// The same stale-base check `execute` makes, without writing, so a patch can check every file
    /// before it writes the first one.
    pub(super) fn check_current(&self, roots: &[PathBuf]) -> Result<(), String> {
        check_base(roots, self)
    }
}

pub(super) fn prepare(
    context: &ToolContext,
    roots: &[PathBuf],
    name: &str,
    args: &Value,
) -> Result<PreparedFile, String> {
    context.check_cancelled()?;
    let path = paths::resolve(roots, string(args, "path")?, name == "write_file")?;
    paths::reject_app_data(context.data_dir.as_deref(), roots, &path)?;
    if ReadDeny::load(context.data_dir.as_deref()).denies(roots, &path) {
        return Err(ReadDeny::refusal(string(args, "path")?));
    }
    paths::record_touched(context, roots, &path);
    if context.isolated_worktree {
        paths::reject_git_metadata(&path.to_string_lossy())?;
    }
    let snapshot = match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => {
            if metadata.permissions().readonly() {
                return Err("File is read-only".into());
            }
            Some(snapshot(&path)?)
        }
        Ok(_) => return Err("Target is not a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    // A whole file replaces what is there only once the chat has seen it (`read_first`).
    if name == "write_file" && snapshot.is_some() {
        if let Some(read) = &context.read_files {
            if !read
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .contains(&path)
            {
                return Err(super::read_first::NOT_READ.into());
            }
        }
    }
    let (before, before_stamp) = match snapshot {
        Some((bytes, stamp)) => (Some(bytes), Some(stamp)),
        None => (None, None),
    };
    let (before_text, encoding) = if let Some(bytes) = &before {
        decode(bytes)?
    } else {
        (String::new(), Encoding::Utf8)
    };
    let mut loose_notes = Vec::new();
    let after_text = if name == "edit_file" {
        if before.is_none() {
            return Err("Edit requires an existing file".into());
        }
        let replace_all = args
            .get("replace_all")
            .map(|value| value.as_bool().ok_or("replace_all must be boolean"))
            .transpose()?
            .unwrap_or(false);
        let old = newlines(string(args, "old_string")?, &before_text);
        let new = newlines(string(args, "new_string")?, &before_text);
        // Everything below stops before an action exists, so a failed edit never asks for approval.
        match check_match(&before_text, &old, &new, replace_all, &path) {
            // Reuse the existing review algorithm after the stricter unique-match guard.
            Ok(()) => crate::review::proposed_edit::apply_edit_operation(
                &before_text,
                crate::review::proposed_edit::EditOperation {
                    old_string: Some(&old),
                    new_string: Some(&new),
                    replace_all,
                },
            )
            .ok_or("Edit has no matching base")?,
            Err(error) => {
                let (after_text, how) =
                    loose_edit(&before_text, &old, &new, replace_all, &path).ok_or(error)?;
                loose_notes.push(how);
                after_text
            }
        }
    } else {
        let content = string(args, "content")?;
        if before.is_some() {
            newlines(content, &before_text)
        } else {
            content.to_owned()
        }
    };
    let after = encode(&after_text, encoding);
    if after.len() > MAX_FILE {
        return Err("Proposed file exceeds 2 MiB text limit".into());
    }
    decode(&after)?;
    Ok(PreparedFile {
        name: name.into(),
        path,
        before,
        before_stamp,
        after,
        before_text,
        after_text,
        loose_notes,
    })
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

/// The file's text after an edit whose `old` is nowhere in `text` exactly but matches one place
/// once whitespace is set aside (`edit_match`), and the note that says how. Never with
/// `replace_all`, never in a secret file, whose misses all get one answer, and never when `new` is
/// in the file already, which `no_match` reports as an edit made before.
fn loose_edit(
    text: &str,
    old: &str,
    new: &str,
    replace_all: bool,
    path: &Path,
) -> Option<(String, String)> {
    if replace_all
        || old.is_empty()
        || old == new
        || text.contains(old)
        || (!new.is_empty() && text.contains(new))
        || paths::is_secret_file(path)
    {
        return None;
    }
    let found = super::edit_match::find(text, old, new)?;
    let after = format!(
        "{}{}{}",
        &text[..found.start],
        found.replacement,
        &text[found.end..]
    );
    if after == text {
        return None;
    }
    let lines = match (found.first_line, found.last_line) {
        (first, last) if first == last => format!("line {first}"),
        (first, last) => format!("lines {first} to {last}"),
    };
    Some((
        after,
        format!(
            "old_string did not match exactly; it matched {lines} of the file {}. Read those lines if the result is not what you meant.",
            found.how
        ),
    ))
}

fn check_match(
    text: &str,
    old: &str,
    new: &str,
    replace_all: bool,
    path: &Path,
) -> Result<(), String> {
    if old.is_empty() {
        return Err("old_string is empty; no edit was prepared. Name the text to replace, or use write_file to replace a whole file.".into());
    }
    if old == new {
        return Err(
            "old_string and new_string are the same text; no edit was prepared.".to_owned(),
        );
    }
    let matches = text.match_indices(old).collect::<Vec<_>>();
    // A secret file's bytes need a card, so a guess may not learn whether, how often or where it
    // matches: one answer for every miss and every repeat.
    let refused = if replace_all {
        matches.is_empty()
    } else {
        matches.len() != 1
    };
    if refused && paths::is_secret_file(path) {
        return Err(
            "old_string does not match exactly one place in this file; no edit was prepared. Read the file again before preparing a new edit."
                .into(),
        );
    }
    match matches.len() {
        0 => Err(no_match(text, old, new, path)),
        1 => Ok(()),
        _ if replace_all => Ok(()),
        count => {
            let lines = matches
                .iter()
                .take(MAX_NAMED_LINES)
                .map(|(at, _)| line_of(text, *at).to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let more = if count > MAX_NAMED_LINES { ", ..." } else { "" };
            Err(format!(
                "old_string matches {count} times (lines {lines}{more}); no edit was prepared. Add surrounding text to make it unique, or set replace_all to true to replace every match."
            ))
        }
    }
}

fn no_match(text: &str, old: &str, new: &str, path: &Path) -> String {
    if !new.is_empty() {
        if let Some(at) = text.find(new) {
            return format!(
                "old_string was not found, and new_string is already in the file at line {}; no edit was prepared. The change looks applied already: read the file to confirm instead of trying again.",
                line_of(text, at)
            );
        }
    }
    let mut message = "old_string was not found; no edit was prepared.".to_owned();
    // The prefix read_file shows is the likeliest wrong copy, and it never matches.
    if old
        .split_once(": ")
        .is_some_and(|(number, _)| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
    {
        message.push_str(" old_string starts with a line number: the `12: ` that read_file shows is not part of the file.");
    }
    // An error reaches the model with no approval, so a secret file's lines stay out of it.
    if paths::is_secret_file(path) {
        message.push_str(" Read the file again before preparing a new edit.");
        return message;
    }
    let closest = closest_lines(text, old);
    if closest.is_empty() {
        message
            .push_str(" No similar line exists; read the file again before preparing a new edit.");
    } else {
        message.push_str(" The closest lines in the file are:\n");
        message.push_str(&closest.join("\n"));
    }
    message
}

fn pairs(text: &str) -> Vec<(char, char)> {
    let chars = text.chars().take(400).collect::<Vec<_>>();
    let mut pairs = chars.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>();
    pairs.sort_unstable();
    pairs
}

/// How much of two sorted pair lists is shared, from 0 to 1.
fn similarity(a: &[(char, char)], b: &[(char, char)]) -> f64 {
    let (mut i, mut j, mut shared) = (0, 0, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    (2 * shared) as f64 / (a.len() + b.len()).max(1) as f64
}

/// The file's lines nearest the longest line of `old`, numbered as `read_file` numbers them.
fn closest_lines(text: &str, old: &str) -> Vec<String> {
    let Some(needle) = old
        .lines()
        .map(str::trim)
        .max_by_key(|line| line.len())
        .filter(|line| !line.is_empty())
    else {
        return vec![];
    };
    let wanted = pairs(needle);
    let mut scored = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            let score = if line.trim() == needle {
                1.0
            } else {
                similarity(&wanted, &pairs(line.trim()))
            };
            (score, index, line)
        })
        .filter(|(score, _, _)| *score >= 0.5)
        .collect::<Vec<_>>();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(3)
        .map(|(score, index, line)| {
            let exact = if score == 1.0 && line.trim() == needle {
                " (the same text, with different whitespace or surrounding lines)"
            } else {
                ""
            };
            format!("{}: {}{exact}", index + 1, bounded(line, 200))
        })
        .collect()
}

pub(crate) fn lock(path: &Path) -> Arc<tokio::sync::Mutex<()>> {
    type Locks = Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>;
    static LOCKS: OnceLock<Locks> = OnceLock::new();
    LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(path.to_path_buf())
        .or_default()
        .clone()
}

fn check_base(roots: &[PathBuf], file: &PreparedFile) -> Result<(), String> {
    if paths::revalidate(roots, &file.path, file.before.is_none())? != file.path {
        return Err("File path changed during review".into());
    }
    let current = match std::fs::symlink_metadata(&file.path) {
        Ok(meta) if meta.is_file() => Some(snapshot(&file.path)?),
        Ok(_) => return Err("File type changed during review".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let (bytes, stamp) = match current {
        Some((bytes, stamp)) => (Some(bytes), Some(stamp)),
        None => (None, None),
    };
    if bytes != file.before || stamp != file.before_stamp {
        return Err("File changed during review; prepare a new proposal".into());
    }
    Ok(())
}

/// Writes one prepared file. `snippet_budget` bounds the bytes of changed lines an edit's result
/// carries (`edit_snippet`): a whole one for `edit_file`, a share of one for a file of a patch.
pub(super) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    file: PreparedFile,
    snippet_budget: usize,
) -> Result<Value, String> {
    let lock = lock(&file.path);
    let _guard = lock.lock().await;
    context.check_cancelled()?;
    if context.isolated_worktree {
        paths::reject_git_metadata(&file.path.to_string_lossy())?;
    }
    check_base(roots, &file)?;
    let stage = stage(&file.path, &file.after, None)?;
    let result: Result<_, String> = (|| {
        let mut receipt = context
            .checkpoint
            .as_ref()
            .map(|checkpoint| {
                crate::native::checkpoints::prepare_mutation(
                    checkpoint,
                    roots,
                    &file.path,
                    file.before.as_deref(),
                    file.before_stamp.as_ref(),
                    &file.after,
                    &stage,
                )
            })
            .transpose()?;
        context.check_cancelled()?;
        // This final identity + byte/hash-equivalent check is immediately before installation.
        // The per-path mutex excludes native writers of this process, and the edit lock those of
        // another AI Bridge process (the app and a console run), held only for the check and the
        // rename. Filesystem rename has no portable atomic compare-and-swap with unrelated
        // external writers: one can still modify the destination after this check and before
        // rename. The guarantee is atomic whole-file replacement, with stale-base detection
        // through the final check, not a filesystem transaction.
        {
            let _edit_lock = edit_lock::EditLock::acquire(context.data_dir.as_deref(), &file.path)?;
            check_base(roots, &file)?;
            install(&stage, &file.path, file.before.is_none())?;
        }
        if let Some(receipt) = &mut receipt {
            crate::native::checkpoints::finish_mutation(
                context.checkpoint.as_ref().unwrap(),
                receipt,
                &file.path,
            )
            .map_err(|e| format!("CHECKPOINT_FATAL: {e}"))?;
        }
        Ok(receipt)
    })();
    let mut receipt = result?;
    let mut value = json!({"path":file.path,"writtenBytes":file.after.len(),"sha256":hash(&file.after),"checkpointMutationId":receipt.as_ref().map(|r|r.mutation_id.clone())});
    if !file.loose_notes.is_empty() {
        value["looseMatch"] = json!({"notes": file.loose_notes});
    }
    let mut formatted = None;
    if let Some(rule) = context
        .formatter
        .as_ref()
        .filter(|rule| rule.applies_to(&file.path))
    {
        let outcome = run_formatter(context, roots, rule, &file, receipt.as_mut()).await;
        value["formatter"] = outcome.report();
        if let Some(bytes) = outcome.written {
            value["writtenBytes"] = json!(bytes.len());
            value["sha256"] = json!(hash(&bytes));
            formatted = Some(bytes);
        }
    }
    // An edit's result shows the lines around each change in the file as written (after the
    // formatter, when it changed something). A whole-file write shows none: the model sent it.
    if file.is_edit() {
        let decoded = formatted.as_deref().map(decode);
        let after_text = match &decoded {
            None => Some(file.after_text.as_str()),
            Some(Ok((text, _))) => Some(text.as_str()),
            Some(Err(_)) => None,
        };
        if let Some(snippet) = after_text.and_then(|after| {
            super::edit_snippet::snippet(&file.before_text, after, snippet_budget)
        }) {
            value["snippet"] = snippet;
        }
    }
    // The file is written: other edits of it need not wait for the parse.
    drop(_guard);
    let PreparedFile {
        path,
        before,
        after,
        ..
    } = file;
    let after = formatted.unwrap_or(after);
    let checked = tokio::task::spawn_blocking(move || {
        super::syntax_check::check(&path, before.as_deref(), &after)
    })
    .await;
    if let Ok(Some(syntax)) = checked {
        value["syntax"] = syntax;
    }
    Ok(value)
}

struct FormatterOutcome {
    status: &'static str,
    note: Option<String>,
    /// What the formatter left in the file, when it differs from the edit.
    written: Option<Vec<u8>>,
}
impl FormatterOutcome {
    fn report(&self) -> Value {
        let mut report = json!({"status":self.status});
        if let Some(note) = &self.note {
            report["note"] = json!(note);
        }
        report
    }
}

const FORMATTER_NOTE_CHARS: usize = 500;

/// Run the user's formatter on a file just written, in the same sandbox as `run_command`. The edit has
/// happened whatever this does, so each way it can go wrong is a note. The caller holds the path lock.
async fn run_formatter(
    context: &ToolContext,
    roots: &[PathBuf],
    rule: &crate::native::formatter::Rule,
    file: &PreparedFile,
    receipt: Option<&mut crate::native::checkpoints::Mutation>,
) -> FormatterOutcome {
    let root = roots
        .iter()
        .find(|root| file.path.starts_with(root))
        .map(|root| root.to_string_lossy().into_owned());
    let args = json!({
        "command": rule.command_for(&file.path),
        "cwd": root,
        "timeout_ms": rule.time_limit_ms,
    });
    // Its output is not the agent's command output, and its own journal lines would only confuse the
    // edit's receipt.
    let quiet = ToolContext {
        journal_emitter: None,
        on_process_change: None,
        checkpoint: None,
        formatter: None,
        command_sandbox: true,
        ..context.clone()
    };
    let ran = match super::command::prepare(&quiet, roots, &args) {
        Ok(prepared) => super::command::execute(&quiet, roots, prepared).await,
        Err(error) => Err(error),
    };
    let (mut status, mut note) = match &ran {
        Ok(result) if result["termination"] == "timed_out" => (
            "timed_out",
            Some(format!(
                "The formatter did not finish in {} seconds and was stopped.",
                rule.time_limit_ms.div_ceil(1000)
            )),
        ),
        Ok(result) if result["exitCode"] == 0 && result["termination"].is_null() => {
            ("unchanged", None)
        }
        Ok(result) => {
            let said = result["stderr"].as_str().unwrap_or("").trim();
            let said = said.chars().take(FORMATTER_NOTE_CHARS).collect::<String>();
            (
                "failed",
                Some(format!(
                    "The formatter failed (exit code {}): {said}",
                    result["exitCode"]
                )),
            )
        }
        Err(error) => (
            "failed",
            Some(format!("The formatter could not run: {error}")),
        ),
    };
    // Even a failed formatter may have rewritten the file; what counts is what is there now.
    let current = paths::revalidate(roots, &file.path, true).and_then(|_| snapshot(&file.path));
    let (bytes, stamp) = match current {
        Ok(current) => current,
        Err(error) => {
            return FormatterOutcome {
                status: "failed",
                note: Some(format!(
                    "The file could not be read after the formatter ran ({error}). Read it before you edit it again; Restore will refuse it while it differs from this edit."
                )),
                written: None,
            };
        }
    };
    if bytes == file.after {
        return FormatterOutcome {
            status,
            note,
            written: None,
        };
    }
    if status == "unchanged" {
        status = "changed";
    }
    if let (Some(checkpoint), Some(receipt)) = (&context.checkpoint, receipt) {
        if let Err(error) = crate::native::checkpoints::amend_mutation(
            checkpoint, receipt, &file.path, &bytes, stamp,
        ) {
            let warning = format!(
                "The checkpoint could not record the formatted file ({error}), so Restore will refuse this file until it matches the edit again."
            );
            note = Some(match note {
                Some(note) => format!("{note} {warning}"),
                None => warning,
            });
        }
    }
    FormatterOutcome {
        status,
        note,
        written: Some(bytes),
    }
}

/// Shared flushed sibling staging and installation for native edits and checkpoint restores.
/// Callers hold the path lock and perform a final exact-state/ancestor check before install.
pub(crate) struct Staged {
    pub path: PathBuf,
    pub stamp: FileStamp,
}
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
pub(crate) fn stage(
    path: &Path,
    bytes: &[u8],
    permissions: Option<std::fs::Permissions>,
) -> Result<Staged, String> {
    let temp = path
        .parent()
        .ok_or("Missing parent")?
        .join(format!(".ai-bridge-edit-{}.tmp", uuid::Uuid::new_v4()));
    let permissions = permissions.or_else(|| std::fs::metadata(path).ok().map(|m| m.permissions()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // A file that has permissions keeps its bytes private until they are set. A new file has none
    // to keep: it gets what any program's new file gets, the user's umask.
    #[cfg(unix)]
    if permissions.is_some() {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut output = options.open(&temp).map_err(|e| e.to_string())?;
        output.write_all(bytes).map_err(|e| e.to_string())?;
        if let Some(permissions) = permissions {
            output
                .set_permissions(permissions)
                .map_err(|e| e.to_string())?;
        }
        output.sync_all().map_err(|e| e.to_string())?;
        Ok(Staged {
            path: temp.clone(),
            stamp: stamp_file(&output).map_err(|e| e.to_string())?,
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}
pub(crate) fn install(stage: &Staged, path: &Path, create: bool) -> Result<(), String> {
    if create {
        std::fs::hard_link(&stage.path, path).map_err(|e| e.to_string())?;
        // Removing the staging hard link changes the file's change time. Do it before callers
        // capture the durable installed receipt, or a create would invalidate its own signature.
        std::fs::remove_file(&stage.path).map_err(|e| {
            format!("CHECKPOINT_FATAL: Created file installed but staging cleanup failed: {e}")
        })
    } else {
        std::fs::rename(&stage.path, path).map_err(|e| e.to_string())
    }
}

pub(super) fn glob_matcher(value: Option<&Value>) -> Result<Option<GlobMatcher>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let pattern = value.as_str().ok_or("glob must be a string")?;
    if pattern.is_empty() || pattern.len() > 1024 {
        return Err("glob must contain 1–1024 characters".into());
    }
    let matcher = globset::GlobBuilder::new(pattern)
        .literal_separator(false)
        .build()
        .map_err(|_| "glob is not a valid pattern".to_string())?
        .compile_matcher();
    Ok(Some(matcher))
}

#[allow(clippy::too_many_arguments)]
fn collect(
    context: &ToolContext,
    roots: &[PathBuf],
    path: &Path,
    recursive: bool,
    depth: usize,
    glob: Option<&GlobMatcher>,
    deny: ReadDeny,
    entries: &mut Vec<PathBuf>,
    visited: &mut usize,
) -> Result<bool, String> {
    context.check_cancelled()?;
    paths::revalidate(roots, path, false)?;
    let base = path;
    let mut builder = ignore::WalkBuilder::new(path);
    builder
        .hidden(false)
        .follow_links(false)
        .parents(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .require_git(false)
        .threads(1)
        .max_depth(Some(if recursive { depth.clamp(1, 64) } else { 1 }));
    let kept_roots = roots.to_vec();
    builder.filter_entry(move |entry| {
        !entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
            && paths::reject_link(entry.path()).is_ok()
            && !deny.denies(&kept_roots, entry.path())
    });
    let mut limited = false;
    let mut found = Vec::new();
    for item in builder.build() {
        context.check_cancelled()?;
        let Ok(entry) = item else {
            continue;
        };
        if entry.depth() == 0 {
            continue;
        }
        *visited += 1;
        if *visited > MAX_ENTRIES {
            limited = true;
            break;
        }
        let path = entry.path();
        if paths::reject_link(path).is_err() {
            continue;
        }
        if let Some(glob) = glob {
            let relative = path
                .strip_prefix(base)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            if !glob.is_match(&relative) {
                continue;
            }
        }
        found.push(path.to_path_buf());
    }
    found.sort();
    entries.extend(found);
    Ok(limited)
}

/// UTF-16 text as a UTF-8 stream, so a large file of it reads by line like any other. A PowerShell
/// 5.1 `>` writes this encoding, so large logs on Windows are often in it.
struct Utf16Text<R> {
    input: R,
    little_endian: bool,
    pending: Vec<u8>,
}

impl<R: Read> Utf16Text<R> {
    fn unit(&mut self) -> std::io::Result<Option<u16>> {
        let mut bytes = [0u8; 2];
        let mut got = 0;
        while got < 2 {
            match self.input.read(&mut bytes[got..])? {
                0 if got == 0 => return Ok(None),
                0 => break,
                read => got += read,
            }
        }
        if got < 2 {
            return Err(std::io::Error::other("Malformed UTF-16 text"));
        }
        Ok(Some(if self.little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }))
    }
}

impl<R: Read> Read for Utf16Text<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.pending.is_empty() {
            let Some(first) = self.unit()? else {
                return Ok(0);
            };
            let second = if (0xd800..0xdc00).contains(&first) {
                self.unit()?
            } else {
                None
            };
            let units = [Some(first), second];
            for decoded in char::decode_utf16(units.into_iter().flatten()) {
                let c = decoded.map_err(|_| std::io::Error::other("Malformed UTF-16 text"))?;
                self.pending
                    .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        }
        let count = out.len().min(self.pending.len());
        out[..count].copy_from_slice(&self.pending[..count]);
        self.pending.drain(..count);
        Ok(count)
    }
}

/// The next line's bytes without its newline, at most `MAX_LINE_BYTES` of them, and whether it was
/// cut. A line that is not `kept` is only passed over. Memory stays bounded on any file.
fn next_line(reader: &mut impl BufRead, keep: bool) -> std::io::Result<Option<(Vec<u8>, bool)>> {
    let mut line = Vec::new();
    let mut cut = false;
    let mut any = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(any.then_some((line, cut)));
        }
        any = true;
        let newline = available.iter().position(|byte| *byte == b'\n');
        let used = newline.map_or(available.len(), |at| at + 1);
        if keep {
            let chunk = &available[..newline.unwrap_or(available.len())];
            let room = MAX_LINE_BYTES.saturating_sub(line.len());
            line.extend_from_slice(&chunk[..room.min(chunk.len())]);
            cut |= chunk.len() > room;
        }
        reader.consume(used);
        if newline.is_some() {
            return Ok(Some((line, cut)));
        }
    }
}

fn line_text(bytes: &[u8], cut: bool) -> Result<String, String> {
    let unsupported = || "Unsupported text encoding; binary files are not edited".to_owned();
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        // A cut can fall inside a character; only what comes before it is shown.
        Err(error) if cut && error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).map_err(|_| unsupported())?
        }
        Err(_) => return Err(unsupported()),
    };
    if binary(text) {
        return Err(BINARY.into());
    }
    Ok(text.strip_suffix('\r').unwrap_or(text).to_owned())
}

struct LinePage {
    text: String,
    first: usize,
    shown: usize,
    /// The line to read next when this page stopped before the end.
    next: Option<usize>,
    total: Option<usize>,
    cut: Vec<usize>,
}

/// One page of numbered lines, starting at line `offset` (1 is the first). It ends at `limit` lines
/// or at the model's output budget, whichever comes first. `count_all` goes on to the end of the
/// input for the total, which only a small file can afford.
fn page_of_lines(
    mut reader: impl BufRead,
    offset: usize,
    limit: usize,
    count_all: bool,
) -> Result<LinePage, String> {
    let mut page = LinePage {
        text: String::new(),
        first: offset,
        shown: 0,
        next: None,
        total: None,
        cut: vec![],
    };
    let mut number = 0usize;
    while let Some((bytes, cut)) =
        next_line(&mut reader, page.next.is_none() && number + 1 >= offset)
            .map_err(|e| e.to_string())?
    {
        number += 1;
        if number < offset || page.next.is_some() {
            continue;
        }
        let mut row = String::new();
        if page.shown < limit {
            row = format!("{number}: {}", line_text(&bytes, cut)?);
        }
        if page.shown == limit || page.text.len() + row.len() + 1 > super::MODEL_OUTPUT {
            page.next = Some(number);
            if !count_all {
                break;
            }
            continue;
        }
        if page.shown > 0 {
            page.text.push('\n');
        }
        page.text.push_str(&row);
        page.shown += 1;
        if cut {
            page.cut.push(number);
        }
    }
    if number < offset && (offset > 1 || number > 0) {
        return Err(format!(
            "offset {offset} is past the end of the file, which has {number} lines"
        ));
    }
    if count_all || page.next.is_none() {
        page.total = Some(number);
    }
    Ok(page)
}

/// `read_file` of a workspace file: a PDF, DOCX, XLSX, ODT or ODS as its text, any other file as it
/// is.
fn read_workspace_file(context: &ToolContext, path: &Path, args: &Value) -> Result<Value, String> {
    if super::pdf::is_pdf(path) {
        read_pdf(context, path, args)
    } else if super::office::kind_of(path).is_some() {
        read_office(context, path, args)
    } else {
        read_lines(context, path, args)
    }
}

/// The text of a DOCX, XLSX, ODT or ODS, paged by line like a text file. It has no `sha256`: the
/// text is not the file's bytes, and nothing edits a document through this.
fn read_office(context: &ToolContext, path: &Path, args: &Value) -> Result<Value, String> {
    let (offset, limit) = page_args(args)?;
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let document = super::office::read(path, || context.check_cancelled().is_err())?;
    let page = page_of_lines(document.text.as_bytes(), offset, limit, true)?;
    let mut result = lines_result(context, path, size, page, None, Some(&document.text))?;
    result["format"] = json!(document.kind.extension());
    if !document.sheets.is_empty() {
        result["sheets"] = json!(document.sheets);
    }
    if let Some(note) = document.notice() {
        let notice = match result["notice"].as_str() {
            Some(before) => format!("{note} {before}"),
            None => note,
        };
        result["notice"] = json!(notice);
    }
    Ok(result)
}

/// A PDF's text, paged by line like a text file. It has no `sha256`: the text is not the file's
/// bytes, and nothing edits a PDF.
fn read_pdf(context: &ToolContext, path: &Path, args: &Value) -> Result<Value, String> {
    let (offset, limit) = page_args(args)?;
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let pdf = super::pdf::read(path, || context.check_cancelled().is_err())?;
    let page = page_of_lines(pdf.text.as_bytes(), offset, limit, true)?;
    let mut result = lines_result(context, path, size, page, None, Some(&pdf.text))?;
    result["format"] = json!("pdf");
    result["pdfPages"] = json!(pdf.pages);
    if let Some(note) = pdf.notice() {
        let notice = match result["notice"].as_str() {
            Some(before) => format!("{note} {before}"),
            None => note,
        };
        result["notice"] = json!(notice);
    }
    Ok(result)
}

/// The `offset` and `limit` of a read by line.
fn page_args(args: &Value) -> Result<(usize, usize), String> {
    let offset = match args.get("offset") {
        None => 1,
        Some(value) => value
            .as_u64()
            .and_then(|line| usize::try_from(line).ok())
            .ok_or("offset must be a line number, 1 or more")?
            .max(1),
    };
    let limit = match args.get("limit") {
        None => READ_LINES,
        Some(value) => value
            .as_u64()
            .filter(|lines| *lines >= 1)
            .and_then(|lines| usize::try_from(lines).ok())
            .ok_or("limit must be a number of lines, 1 or more")?,
    };
    Ok((offset, limit))
}

/// Reads a workspace file by line at any size. Up to `MAX_FILE` the whole file is checked and hashed
/// as before; above it the file is streamed, so only the page is held and only the page is checked.
fn read_lines(context: &ToolContext, path: &Path, args: &Value) -> Result<Value, String> {
    let (offset, limit) = page_args(args)?;
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let (page, sha256, whole) = if size <= MAX_FILE as u64 {
        let bytes = read_bytes(path)?;
        let text = decode(&bytes)?.0;
        let page = page_of_lines(text.as_bytes(), offset, limit, true)?;
        (page, Some(hash(&bytes)), Some(text))
    } else {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let mut head = [0u8; 3];
        let mut got = 0;
        while got < head.len() {
            match file.read(&mut head[got..]).map_err(|e| e.to_string())? {
                0 => break,
                read => got += read,
            }
        }
        let head = &head[..got];
        let wide = head.starts_with(&[0xff, 0xfe]) || head.starts_with(&[0xfe, 0xff]);
        let skip = if wide {
            2
        } else if head.starts_with(&[0xef, 0xbb, 0xbf]) {
            3
        } else {
            0
        };
        file.seek(SeekFrom::Start(skip))
            .map_err(|e| e.to_string())?;
        let page = if wide {
            let text = Utf16Text {
                input: BufReader::new(file),
                little_endian: head[0] == 0xff,
                pending: vec![],
            };
            page_of_lines(BufReader::new(text), offset, limit, false)?
        } else {
            page_of_lines(BufReader::new(file), offset, limit, false)?
        };
        (page, None, None)
    };
    lines_result(context, path, size, page, sha256, whole.as_deref())
}

/// The result of one page of lines, with the notes on how to read on and on cut lines. `whole` is
/// the complete text when it is held, which a cut line is saved from.
fn lines_result(
    context: &ToolContext,
    path: &Path,
    size: u64,
    page: LinePage,
    sha256: Option<String>,
    whole: Option<&str>,
) -> Result<Value, String> {
    let mut notes = Vec::new();
    if let Some(next) = page.next {
        let last = page.first + page.shown.saturating_sub(1);
        let of = page
            .total
            .map_or(format!("a file of {size} bytes"), |total| {
                format!("{total}")
            });
        notes.push(format!(
            "Showing lines {}-{last} of {of}. To read on, call read_file with offset {next}.",
            page.first
        ));
    }
    let mut output_path = None;
    if !page.cut.is_empty() {
        let lines = page
            .cut
            .iter()
            .take(MAX_NAMED_LINES)
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        // A cut line is the one thing paging by line cannot reach. The saved copy is paged by
        // bytes, which can, and it is written only when a line was cut.
        if let Some(text) = whole {
            let (mut file, saved) = super::output_file(context, "output.txt")?;
            file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            notes.push(format!(
                "Lines cut at {MAX_LINE_BYTES} bytes: {lines}. The complete text is saved at {}; call read_file with that path and pass nextOffset as offset to page it by bytes.",
                saved.display()
            ));
            output_path = Some(saved);
        } else {
            notes.push(format!(
                "Lines cut at {MAX_LINE_BYTES} bytes: {lines}. This file is too large to save a copy; read those lines with a command."
            ));
        }
    }
    let mut result = json!({
        "content": page.text,
        "path": path,
        "offset": page.first,
        "lines": page.shown,
        "nextOffset": page.next,
        "totalLines": page.total,
        "totalBytes": size,
        "truncated": page.next.is_some(),
    });
    if let Some(sha256) = sha256 {
        result["sha256"] = json!(sha256);
    }
    if !page.cut.is_empty() {
        result["cutLines"] = json!(page.cut);
    }
    if let Some(saved) = output_path {
        result["outputPath"] = json!(saved);
    }
    if !notes.is_empty() {
        result["notice"] = json!(notes.join(" "));
    }
    Ok(result)
}

/// A saved tool output is paged by bytes: it is one tool's raw output, often one long line of JSON,
/// and every byte of it has to stay reachable. `nextOffset` is the only offset it hands out.
fn read_saved_output(path: &Path, args: &Value) -> Result<Value, String> {
    let bytes = read_limited(path, 64 * 1024 * 1024)?;
    let content = String::from_utf8_lossy(&bytes).into_owned();
    let offset = match args.get("offset") {
        None => 0,
        Some(v) => v
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or("offset must be a non-negative integer")?,
    };
    let limit = match args.get("limit") {
        None => super::MODEL_OUTPUT,
        Some(v) => v
            .as_u64()
            .filter(|v| *v >= 1)
            .ok_or("limit must be a number of bytes, 1 or more")?
            .min(super::MODEL_OUTPUT as u64) as usize,
    };
    if offset > content.len() {
        return Err(format!(
            "offset {offset} is past the end of this saved output, which has {} bytes",
            content.len()
        ));
    }
    let offset = bounded(&content, offset).len();
    let page = bounded(&content[offset..], limit);
    if page.is_empty() && offset != content.len() {
        return Err("limit is smaller than the next UTF-8 character".into());
    }
    let next = offset + page.len();
    let mut result = json!({"content":page,"offset":offset,"nextOffset":if next<content.len(){Some(next)}else{None},"totalBytes":content.len(),"truncated":next<content.len(),"path":path,"sha256":hash(&bytes)});
    if next < content.len() {
        result["outputPath"] = json!(path);
        result["notice"] = json!(format!(
            "Showing bytes {offset}-{next} of {} of this saved output. To read on, call read_file with offset {next}.",
            content.len()
        ));
    }
    Ok(result)
}

/// What a file tool says of one of AI Bridge's own credential files (`paths::is_app_secret_file`).
const APP_SECRET: &str = "This file holds AI Bridge's own credentials (provider keys, sign-ins or the key that signs the user's grants). File tools never read it, with or without an approval; the user manages it in Settings.";

/// A read of a secret file, waiting for its approval. It carries the arguments it will read with,
/// and the path the approval named, so what runs is what was shown.
pub(super) struct PreparedSecretRead {
    path: PathBuf,
    args: Value,
}

impl PreparedSecretRead {
    pub(super) fn summary(&self) -> Value {
        json!({"tool":"read_file","path":self.path,"secretFile":true,"offset":self.args["offset"],"limit":self.args["limit"]})
    }
}

/// `Some` when this `read_file` call names a secret file. Every other outcome, errors too, is left
/// for `read_tool` to report as it always does.
pub(super) fn prepare_secret_read(
    context: &ToolContext,
    roots: &[PathBuf],
    args: &Value,
) -> Option<PreparedSecretRead> {
    let path = paths::resolve(roots, args.get("path")?.as_str()?, false).ok()?;
    // AI Bridge's own credentials and the files the user keeps from the agent are never read, so
    // they get no card: `read_tool` refuses them.
    if paths::is_app_secret_file(&path)
        || ReadDeny::load(context.data_dir.as_deref()).denies(roots, &path)
    {
        return None;
    }
    (path.is_file() && paths::is_secret_file(&path)).then(|| PreparedSecretRead {
        path,
        args: args.clone(),
    })
}

pub(super) fn execute_secret_read(
    context: &ToolContext,
    roots: &[PathBuf],
    read: &PreparedSecretRead,
) -> Result<Value, String> {
    context.check_cancelled()?;
    if context.isolated_worktree {
        paths::reject_git_metadata(&read.path.to_string_lossy())?;
    }
    if paths::revalidate(roots, &read.path, false)? != read.path {
        return Err("File path changed during review".into());
    }
    if !read.path.is_file() {
        return Err("Target is not a regular file".into());
    }
    paths::record_touched(context, roots, &read.path);
    read_workspace_file(context, &read.path, &read.args)
}

pub(super) fn read_tool(
    context: &ToolContext,
    roots: &[PathBuf],
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let path_input = match args.get("path") {
        None => ".",
        Some(value) => value.as_str().ok_or("path must be a string")?,
    };
    let (path, saved_output) = match paths::resolve(roots, path_input, false) {
        Ok(path) => (path, false),
        Err(original) if name == "read_file" && context.output_dir.is_dir() => {
            // A previous tool result supplies an absolute path here. This exception is read-only,
            // confined to this session's private output directory, and still rejects links/ADS.
            let mut output_context = context.clone();
            output_context.roots = vec![context.output_dir.clone()];
            let output_roots = paths::roots(&output_context)?;
            match paths::resolve(&output_roots, path_input, false) {
                Ok(path) => (path, true),
                Err(_) => return Err(paths::missing_hint(roots, path_input).unwrap_or(original)),
            }
        }
        Err(error) => return Err(paths::missing_hint(roots, path_input).unwrap_or(error)),
    };
    if !saved_output {
        paths::record_touched(context, roots, &path);
    }
    if context.isolated_worktree {
        paths::reject_git_metadata(&path.to_string_lossy())?;
    }
    if !saved_output && paths::is_app_secret_file(&path) {
        return Err(APP_SECRET.into());
    }
    let deny = ReadDeny::load(context.data_dir.as_deref());
    if !saved_output && deny.denies(roots, &path) {
        return Err(ReadDeny::refusal(path_input));
    }
    if name == "read_file" {
        if !path.is_file() {
            return Err("Target is not a regular file".into());
        }
        return if saved_output {
            read_saved_output(&path, args)
        } else {
            read_workspace_file(context, &path, args)
        };
    }
    if name == "search_files" {
        return super::search_files::run(context, roots, &path, args);
    }
    if name == "list_symbols" {
        return super::symbols::list(context, roots, &path, args);
    }
    if name == "find_definitions" {
        return super::project_symbols::find_definitions(context, roots, &path, args);
    }
    if name == "find_references" {
        return super::project_symbols::find_references(context, roots, &path, args);
    }
    if name == "map_project" {
        return super::project_symbols::map_project(context, roots, &path, args);
    }
    let depth = match args.get("depth") {
        None => 64,
        Some(value) => value
            .as_u64()
            .filter(|depth| (1..=64).contains(depth))
            .ok_or("depth must be between 1 and 64")? as usize,
    };
    let explicit_depth = args.get("depth").is_some();
    let recursive = explicit_depth
        || match args.get("recursive") {
            None => false,
            Some(v) => v.as_bool().ok_or("recursive must be boolean")?,
        };
    let glob = glob_matcher(args.get("glob"))?;
    let mut entries = Vec::new();
    let mut visited = 0;
    let limit = if path.is_file() {
        entries.push(path);
        false
    } else {
        collect(
            context,
            roots,
            &path,
            recursive,
            depth,
            glob.as_ref(),
            deny,
            &mut entries,
            &mut visited,
        )?
    };
    let text = entries
        .iter()
        .map(|p| format!("{}{}", p.display(), if p.is_dir() { "/" } else { "" }))
        .collect::<Vec<_>>()
        .join("\n");
    let mut result = result_text(context, &text)?;
    result["entryLimitReached"] = json!(limit);
    if limit {
        result["notice"] = json!(format!(
            "The listing stopped at {MAX_ENTRIES} entries; narrow it with path, glob or depth."
        ));
    }
    Ok(result)
}
