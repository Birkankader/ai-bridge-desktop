use super::{bounded, paths, result_text, string, ToolContext};
use crate::search::fs::{stamp_file, FileStamp};
use globset::GlobMatcher;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 10000;
const MAX_SEARCH_BYTES: usize = 8 * 1024 * 1024;
const MAX_SCANNED_BYTES: usize = 128 * 1024 * 1024;
const MAX_MATCHES: u64 = 500;
const MAX_CONTEXT_LINES: usize = 5;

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
    let mut input = File::open(path).map_err(|e| e.to_string())?;
    let before = stamp_file(&input).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    (&mut input)
        .take((MAX_FILE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FILE {
        return Err("File exceeds the 2 MiB native text limit".into());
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
    if text.contains('\0')
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
    {
        return Err("Binary content is not supported by text tools".into());
    }
    Ok((text, encoding))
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
}

impl PreparedFile {
    pub(super) fn summary(&self) -> Value {
        json!({"tool":self.name,"path":self.path,"baseHash":self.before.as_deref().map(hash),"resultHash":hash(&self.after),"before":self.before_text,"after":self.after_text,"createsFile":self.before.is_none()})
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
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
    let (before, before_stamp) = match snapshot {
        Some((bytes, stamp)) => (Some(bytes), Some(stamp)),
        None => (None, None),
    };
    let (before_text, encoding) = if let Some(bytes) = &before {
        decode(bytes)?
    } else {
        (String::new(), Encoding::Utf8)
    };
    let after_text = if name == "edit_file" {
        if before.is_none() {
            return Err("Edit requires an existing file".into());
        }
        let old = newlines(string(args, "old_string")?, &before_text);
        let new = newlines(string(args, "new_string")?, &before_text);
        if old.is_empty() || before_text.matches(&old).count() != 1 {
            return Err("old_string must match exactly once; no edit was prepared".into());
        }
        // Reuse the existing review algorithm after the stricter unique-match guard.
        crate::review::proposed_edit::apply_edit_operation(
            &before_text,
            crate::review::proposed_edit::EditOperation {
                old_string: Some(&old),
                new_string: Some(&new),
                replace_all: false,
            },
        )
        .ok_or("Edit has no matching base")?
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
    })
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

pub(super) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    file: PreparedFile,
) -> Result<Value, String> {
    let lock = lock(&file.path);
    let _guard = lock.lock().await;
    context.check_cancelled()?;
    if context.isolated_worktree {
        paths::reject_git_metadata(&file.path.to_string_lossy())?;
    }
    check_base(roots, &file)?;
    let stage = stage(&file.path, &file.after, None)?;
    let result = (|| {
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
        // The per-path mutex excludes native writers. Filesystem rename has no portable atomic
        // compare-and-swap with unrelated external writers: one can still modify the destination
        // after this check and before rename. The guarantee is atomic whole-file replacement,
        // with stale-base detection through the final check, not a filesystem transaction.
        check_base(roots, &file)?;
        install(&stage, &file.path, file.before.is_none())?;
        if let Some(receipt) = &mut receipt {
            crate::native::checkpoints::finish_mutation(
                context.checkpoint.as_ref().unwrap(),
                receipt,
                &file.path,
            )
            .map_err(|e| format!("CHECKPOINT_FATAL: {e}"))?;
        }
        Ok(
            json!({"path":file.path,"writtenBytes":file.after.len(),"sha256":hash(&file.after),"checkpointMutationId":receipt.map(|r|r.mutation_id)}),
        )
    })();
    result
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

fn glob_matcher(value: Option<&Value>) -> Result<Option<GlobMatcher>, String> {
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
    builder.filter_entry(|entry| {
        !entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
            && paths::reject_link(entry.path()).is_ok()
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
                Err(_) => return Err(original),
            }
        }
        Err(error) => return Err(error),
    };
    if !saved_output {
        paths::record_touched(context, roots, &path);
    }
    if context.isolated_worktree {
        paths::reject_git_metadata(&path.to_string_lossy())?;
    }
    if name == "read_file" {
        if !path.is_file() {
            return Err("Target is not a regular file".into());
        }
        let bytes = read_limited(
            &path,
            if saved_output {
                64 * 1024 * 1024
            } else {
                MAX_FILE
            },
        )?;
        let content = if saved_output {
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            decode(&bytes)?.0
        };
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
                .filter(|v| (1..=super::MODEL_OUTPUT as u64).contains(v))
                .ok_or("limit must contain 1–32768 bytes")? as usize,
        };
        if offset > content.len() || !content.is_char_boundary(offset) {
            return Err("offset must be a UTF-8 boundary within content; use nextOffset from the previous read".into());
        }
        let page = bounded(&content[offset..], limit);
        if page.is_empty() && offset != content.len() {
            return Err("limit is smaller than the next UTF-8 character".into());
        }
        let next = offset + page.len();
        let mut result = json!({"content":page,"offset":offset,"nextOffset":if next<content.len(){Some(next)}else{None},"totalBytes":content.len(),"truncated":next<content.len(),"path":path,"sha256":hash(&bytes)});
        if next < content.len() {
            if saved_output {
                result["outputPath"] = json!(path);
            } else {
                let full = result_text(context, &content)?;
                if let Some(output) = full.get("outputPath") {
                    result["outputPath"] = output.clone();
                }
            }
        }
        return Ok(result);
    }
    let depth = match args.get("depth") {
        None => 64,
        Some(value) => value
            .as_u64()
            .filter(|depth| (1..=64).contains(depth))
            .ok_or("depth must be between 1 and 64")? as usize,
    };
    let explicit_depth = args.get("depth").is_some();
    let recursive = name == "search_files"
        || explicit_depth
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
            &mut entries,
            &mut visited,
        )?
    };
    if name == "list_files" {
        let text = entries
            .iter()
            .map(|p| format!("{}{}", p.display(), if p.is_dir() { "/" } else { "" }))
            .collect::<Vec<_>>()
            .join("\n");
        let mut result = result_text(context, &text)?;
        result["entryLimitReached"] = json!(limit);
        return Ok(result);
    }
    let query = string(args, "query")?;
    if query.is_empty() || query.len() > 4096 {
        return Err("query must contain 1–4096 bytes".into());
    }
    let regex_mode = args
        .get("regex")
        .map(|value| value.as_bool().ok_or("regex must be boolean"))
        .transpose()?
        .unwrap_or(false);
    let case_insensitive = args
        .get("case_insensitive")
        .map(|value| value.as_bool().ok_or("case_insensitive must be boolean"))
        .transpose()?
        .unwrap_or(false);
    let context_lines = args
        .get("context_lines")
        .map(|value| {
            value
                .as_u64()
                .filter(|lines| *lines <= MAX_CONTEXT_LINES as u64)
                .map(|lines| lines as usize)
                .ok_or("context_lines must be between 0 and 5")
        })
        .transpose()?
        .unwrap_or(0);
    let pattern = if regex_mode {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let expression = regex::RegexBuilder::new(&pattern)
        .case_insensitive(case_insensitive)
        .build()
        .map_err(|_| "query is not a valid regular expression".to_string())?;
    let mut output = String::new();
    let mut limit = limit;
    let mut skipped = 0;
    let mut scanned = 0;
    let mut matches = 0u64;
    for path in entries {
        context.check_cancelled()?;
        if !path.is_file() {
            continue;
        }
        if paths::revalidate(roots, &path, false).is_err() {
            skipped += 1;
            continue;
        }
        let content = match read_bytes(&path).and_then(|b| decode(&b).map(|t| t.0)) {
            Ok(text) => text,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        scanned += content.len();
        if scanned > MAX_SCANNED_BYTES {
            limit = true;
            break;
        }
        let lines = content.lines().collect::<Vec<_>>();
        let matched = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| expression.is_match(line))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let remaining = MAX_MATCHES.saturating_sub(matches) as usize;
        let selected = &matched[..remaining.min(matched.len())];
        if selected.len() < matched.len() {
            limit = true;
        }
        matches += selected.len() as u64;
        let match_set = selected.iter().copied().collect::<HashSet<_>>();
        let mut last = 0usize;
        for &index in selected {
            let first = index.saturating_sub(context_lines).max(last);
            let end = (index + context_lines + 1).min(lines.len());
            if first > last && !output.is_empty() {
                output.push_str("--\n");
            }
            for (shown, line) in lines.iter().enumerate().take(end).skip(first) {
                let preview = bounded(line, 8192);
                let separator = if match_set.contains(&shown) { ':' } else { '-' };
                output.push_str(&format!(
                    "{}{separator}{}{separator}{preview}\n",
                    path.display(),
                    shown + 1,
                ));
            }
            last = end;
            if output.len() >= MAX_SEARCH_BYTES {
                limit = true;
                break;
            }
        }
        if limit || output.len() >= MAX_SEARCH_BYTES {
            break;
        }
    }
    let mut result = result_text(context, &output)?;
    result["searchLimitReached"] = json!(limit);
    result["skippedFiles"] = json!(skipped);
    result["matchCount"] = json!(matches);
    result["regex"] = json!(regex_mode);
    Ok(result)
}
