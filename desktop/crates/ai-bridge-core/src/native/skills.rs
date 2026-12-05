//! The user's skills: one folder per skill in `~/.ai-bridge/skills/<name>/SKILL.md`.
//!
//! The prompt lists each enabled skill's name and description under a fixed budget; the model reads
//! one on demand with the read-only `read_skill` tool, which takes a name and never a path. A skill
//! is trusted only because the user put it there: its text cannot grant an approval, skip one, or
//! add authority of any kind. The enable/disable choice is global (`native-skills.json`), never read
//! from a project.
//!
//! Four of Claude Code's frontmatter keys are understood: `disable-model-invocation` keeps a skill
//! out of the prompt, `user-invocable: false` keeps it out of the `/` panel, `argument-hint` is shown
//! after the command, and `allowed-tools` is shown and nothing else: it never approves a tool, on
//! any harness. A skill may also bring `references/` and `scripts/` files; the agent reads them by
//! the paths `read_skill` lists and never runs them by reading.
//!
//! The app ships a few skills of its own. They are compiled in, so an update of the app brings new
//! ones and new texts of the old ones. They are listed beside the user's and turned off the same
//! way, but nothing is written into the user's folder; a folder of the same name there replaces one.
//!
//! Every enabled skill reaches every harness: any of them can start one with a `/` command, whose
//! text is the skill, and Claude Code also gets them through its documented `--plugin-dir`.
//!
//! The skill editor (`edit`) is the app's only writer of this folder, and only on the user's action.

mod edit;

pub use edit::{content as edit_content, file_content as edit_file_content};

use super::user_files;
use crate::Paths;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One `SKILL.md` is read up to this many bytes; the rest is reported as truncated.
pub const MAX_SKILL_FILE: usize = 48 * 1024;
/// Listing a skill needs only its frontmatter, which is at the top; the whole file is read only by
/// `read_skill`. This keeps a chat's prompt build from re-reading megabytes per turn.
const MAX_SKILL_HEADER: usize = 8 * 1024;
/// At most this many skills are considered at all.
const MAX_SKILLS: usize = 64;
/// The whole skills block of the prompt shares this budget, so it can never crowd out rules.
pub const MAX_SKILL_PROMPT: usize = 8 * 1024;
const MAX_DESCRIPTION: usize = 1024;
const MAX_ARGUMENT_HINT: usize = 200;
const MAX_ALLOWED_TOOLS: usize = 32;
const MAX_ALLOWED_TOOL: usize = 128;
/// A skill's own files: only these two folders, so much of each, so deep.
const BUNDLE_ROOTS: [&str; 2] = ["references", "scripts"];
pub(super) const MAX_BUNDLE_FILES: usize = 64;
const MAX_BUNDLE_DEPTH: usize = 4;
const MAX_BUNDLE_NAME: usize = 64;
/// One bundled file is read (and copied for Claude Code) up to this many bytes.
pub const MAX_BUNDLE_FILE: usize = 128 * 1024;
/// A folder is looked into for at most this many entries, so a huge one cannot stall a read.
const MAX_BUNDLE_ENTRIES: usize = 4096;
const FILE_NAME: &str = "SKILL.md";
/// The skills the app ships, by name.
const BUNDLED: &[(&str, &str)] = &[
    (
        "debug-failure",
        include_str!("bundled/skills/debug-failure/SKILL.md"),
    ),
    (
        "develop-with-subagents",
        include_str!("bundled/skills/develop-with-subagents/SKILL.md"),
    ),
    (
        "explain-codebase",
        include_str!("bundled/skills/explain-codebase/SKILL.md"),
    ),
    (
        "optimize-performance",
        include_str!("bundled/skills/optimize-performance/SKILL.md"),
    ),
    ("refactor", include_str!("bundled/skills/refactor/SKILL.md")),
    (
        "review-changes",
        include_str!("bundled/skills/review-changes/SKILL.md"),
    ),
    (
        "security-audit",
        include_str!("bundled/skills/security-audit/SKILL.md"),
    ),
    (
        "test-android-app",
        include_str!("bundled/skills/test-android-app/SKILL.md"),
    ),
    (
        "write-docs",
        include_str!("bundled/skills/write-docs/SKILL.md"),
    ),
    (
        "write-tests",
        include_str!("bundled/skills/write-tests/SKILL.md"),
    ),
];

pub struct Skills {
    dir: PathBuf,
    bundled: &'static [(&'static str, &'static str)],
    /// `None` when the folder has no parent to hold the choice file; then the choice is treated as
    /// unreadable, which enables nothing.
    state: Option<PathBuf>,
    gate: Mutex<()>,
}

/// What a skill's frontmatter says. The two switches default to on; a skill that turns both off
/// cannot be started by anyone and is reported as a problem.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SkillMeta {
    pub name: String,
    pub description: String,
    /// `false` for `disable-model-invocation: true`: the agent is not offered the skill.
    pub model_invocable: bool,
    /// `false` for `user-invocable: false`: no `/` command starts it.
    pub user_invocable: bool,
    pub argument_hint: Option<String>,
    /// `allowed-tools`, as written. Shown only; it is never an approval.
    pub allowed_tools: Vec<String>,
}

impl Default for SkillMeta {
    fn default() -> Self {
        SkillMeta {
            name: String::new(),
            description: String::new(),
            model_invocable: true,
            user_invocable: true,
            argument_hint: None,
            allowed_tools: Vec::new(),
        }
    }
}

/// Where a skill's text comes from, which decides where its own files are read.
enum Source {
    User(PathBuf),
    App,
    Plugin { files: usize, plugin: String },
}

impl Source {
    fn id(&self) -> &'static str {
        match self {
            Source::User(_) => "user",
            Source::App => "app",
            Source::Plugin { .. } => "plugin",
        }
    }

    fn plugin(&self) -> Option<&str> {
        match self {
            Source::Plugin { plugin, .. } => Some(plugin),
            _ => None,
        }
    }
}

/// One installed skill, as the prompt and Settings see it.
struct Installed {
    name: String,
    description: String,
    /// Why it cannot be used, in which case the description is empty (an `invocation` problem
    /// keeps it, so the user sees which skill turned both switches off).
    problem: Option<String>,
    /// The app ships it and the user has no folder of that name.
    bundled: bool,
    meta: SkillMeta,
    source: Source,
}

fn folder_problem(name: &str) -> bool {
    name.is_empty()
        || name.len() > 64
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The one answer for a name the agent cannot use: never installed, not a skill name, turned off, or
/// every skill while the choice file is broken. The model is never told that a disabled skill
/// exists, so the four cases cannot be told apart from the answer.
fn not_listed() -> String {
    "There is no skill with that name".to_owned()
}

fn no_such_file() -> String {
    "That skill has no such file".to_owned()
}

/// Exactly `true` or `false`, in any case: a typo must never expose a skill the user meant to hide.
fn parse_bool(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn clean_tool(token: &str) -> String {
    token.trim().trim_matches(['"', '\'']).trim().to_owned()
}

/// Splits at `separator` outside parentheses and quotes, so `Bash(git add:*, git commit:*)` stays
/// one entry. Empty pieces are kept.
fn split_outside(text: &str, separator: impl Fn(char) -> bool) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for character in text.chars() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            }
            current.push(character);
            continue;
        }
        match character {
            '"' | '\'' => {
                quote = Some(character);
                current.push(character);
            }
            '(' => {
                depth += 1;
                current.push(character);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                current.push(character);
            }
            character if depth == 0 && separator(character) => {
                pieces.push(std::mem::take(&mut current));
            }
            character => current.push(character),
        }
    }
    pieces.push(current);
    pieces
}

/// An inline `allowed-tools` value: commas when there is one outside parentheses, else spaces.
fn parse_inline_tools(value: &str) -> Vec<String> {
    let value = value.trim();
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(value);
    let by_comma = split_outside(inner, |character| character == ',');
    let pieces = if by_comma.len() > 1 {
        by_comma
    } else {
        split_outside(inner, char::is_whitespace)
    };
    pieces
        .iter()
        .map(|piece| clean_tool(piece))
        .filter(|tool| !tool.is_empty())
        .collect()
}

/// A value that may go on over the more indented lines under its key, as YAML writes a long one: a
/// folded (`>`) or literal (`|`) block, or a plain value continued on the next lines. It is a
/// one-line summary, so every run of white space becomes one space.
fn multi_line<'a>(
    raw: &str,
    value: &str,
    lines: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
) -> String {
    let block = matches!(raw.chars().next(), Some('>' | '|'))
        && raw[1..]
            .chars()
            .all(|c| matches!(c, '-' | '+') || c.is_ascii_digit());
    let quoted = raw.starts_with(['"', '\'']);
    let mut text = if block {
        String::new()
    } else {
        value.to_owned()
    };
    if !quoted {
        while let Some(next) = lines.peek() {
            let blank = next.trim().is_empty();
            // A plain or block value goes on while its lines are indented; a block keeps its
            // blank lines too.
            let continues = (next.starts_with(char::is_whitespace) && !blank) || (block && blank);
            if !continues {
                break;
            }
            text.push(' ');
            text.push_str(next.trim());
            lines.next();
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The frontmatter of a skill: `name` and `description` are required, the four options are read
/// when present. `None` for a missing name or description, or a bad value of an option (the
/// `frontmatter` problem): a skill with an option the app cannot understand is not loaded.
pub(crate) fn metadata(text: &str) -> Option<SkillMeta> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().peekable();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut name = None;
    let mut description = None;
    let mut meta = SkillMeta::default();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_end();
        if trimmed == "---" {
            break;
        }
        let Some((key, raw)) = trimmed.split_once(':') else {
            continue;
        };
        // The options count only at the top level: an indented line belongs to some other key.
        let top_level = !key.starts_with(char::is_whitespace);
        let raw = raw.trim();
        let value = raw.trim_matches(['"', '\'']);
        match key.trim().to_ascii_lowercase().as_str() {
            "name" if top_level && !value.is_empty() => name = Some(value.to_owned()),
            "description" if top_level => {
                let text = multi_line(raw, value, &mut lines);
                description = (!text.is_empty()).then_some(text);
            }
            "disable-model-invocation" if top_level => {
                meta.model_invocable = !parse_bool(value)?;
            }
            "user-invocable" if top_level => meta.user_invocable = parse_bool(value)?,
            "argument-hint" if top_level => {
                if value.chars().count() > MAX_ARGUMENT_HINT || value.chars().any(char::is_control)
                {
                    return None;
                }
                meta.argument_hint = (!value.is_empty()).then(|| value.to_owned());
            }
            "allowed-tools" if top_level => {
                let tools = if raw.is_empty() {
                    let mut items = Vec::new();
                    while let Some(next) = lines.peek() {
                        let Some(item) = next.trim_start().strip_prefix("- ") else {
                            break;
                        };
                        items.push(clean_tool(item));
                        lines.next();
                    }
                    items.retain(|tool| !tool.is_empty());
                    items
                } else {
                    parse_inline_tools(raw)
                };
                if tools.len() > MAX_ALLOWED_TOOLS
                    || tools
                        .iter()
                        .any(|tool| tool.chars().count() > MAX_ALLOWED_TOOL)
                {
                    return None;
                }
                meta.allowed_tools = tools;
            }
            _ => {}
        }
    }
    meta.name = name?;
    meta.description = description?;
    Some(meta)
}

fn bundle_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_BUNDLE_NAME
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// Whether a path relative to the skill's folder (`references/api.md`) is one the agent may be
/// offered: under one of the two folders, so deep, with plain names.
pub(super) fn bundle_path_ok(relative: &str) -> bool {
    let mut parts = relative.split('/');
    let Some(root) = parts.next() else {
        return false;
    };
    if !BUNDLE_ROOTS.contains(&root) {
        return false;
    }
    let rest = parts.collect::<Vec<_>>();
    !rest.is_empty()
        && rest.len() <= MAX_BUNDLE_DEPTH
        && rest.iter().all(|part| bundle_name_ok(part))
}

/// A skill's own files, as one fresh listing: what `read_skill` offers and what Claude Code gets.
#[derive(Default)]
struct Bundle {
    /// Path relative to the skill's folder with `/`, and size in bytes; sorted.
    files: Vec<(String, u64)>,
    /// More than [`MAX_BUNDLE_FILES`] exist.
    truncated: bool,
    /// Links and junctions that were skipped, never followed.
    links: usize,
}

fn is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

/// The regular files under `references/` and `scripts/` of a user's skill folder. Walks without
/// recursion, looks at every entry without following it, and skips what has a name outside the
/// plain set, a link or a junction.
fn user_bundle(skill_dir: &Path) -> Bundle {
    let mut bundle = Bundle::default();
    'roots: for root in BUNDLE_ROOTS {
        let start = skill_dir.join(root);
        match std::fs::symlink_metadata(&start) {
            Err(_) => continue,
            Ok(kind) if is_link(&kind) => {
                bundle.links += 1;
                continue;
            }
            Ok(kind) if !kind.is_dir() => continue,
            Ok(_) => {}
        }
        let mut pending = vec![(start, root.to_owned(), 0usize)];
        while let Some((folder, relative, depth)) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut entries = entries
                .filter_map(Result::ok)
                .take(MAX_BUNDLE_ENTRIES)
                .filter_map(|entry| {
                    let name = entry.file_name().to_str()?.to_owned();
                    Some((name, entry.path()))
                })
                .filter(|(name, _)| bundle_name_ok(name))
                .collect::<Vec<_>>();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut folders = Vec::new();
            for (name, path) in entries {
                let Ok(kind) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if is_link(&kind) {
                    bundle.links += 1;
                } else if kind.is_dir() {
                    if depth + 1 < MAX_BUNDLE_DEPTH {
                        folders.push((path, format!("{relative}/{name}"), depth + 1));
                    }
                } else if kind.is_file() {
                    if bundle.files.len() >= MAX_BUNDLE_FILES {
                        bundle.truncated = true;
                        break 'roots;
                    }
                    bundle
                        .files
                        .push((format!("{relative}/{name}"), kind.len()));
                }
            }
            pending.extend(folders.into_iter().rev());
        }
    }
    bundle.files.sort();
    bundle
}

/// Where a resolved skill's own files are.
enum Origin {
    User(PathBuf),
    App,
    /// The verified bytes of a plugin, and whether it had more files than are offered.
    Plugin(BTreeMap<String, Vec<u8>>, bool),
}

impl Origin {
    fn bundle(&self) -> Bundle {
        match self {
            Origin::User(dir) => user_bundle(dir),
            Origin::App => Bundle::default(),
            Origin::Plugin(files, truncated) => Bundle {
                files: files
                    .iter()
                    .map(|(path, bytes)| (path.clone(), bytes.len() as u64))
                    .collect(),
                truncated: *truncated,
                links: 0,
            },
        }
    }

    /// The first `limit` bytes of one file the listing named, and whether there was more. `listed`
    /// is a string from [`Origin::bundle`], never the model's argument.
    fn read(&self, listed: &str, limit: usize) -> Option<(Vec<u8>, bool)> {
        match self {
            Origin::User(dir) => user_files::read_bounded_bytes(&dir.join(listed), limit).ok(),
            Origin::App => None,
            Origin::Plugin(files, _) => {
                let bytes = files.get(listed)?;
                Some((
                    bytes[..bytes.len().min(limit)].to_vec(),
                    bytes.len() > limit,
                ))
            }
        }
    }
}

/// UTF-8 text from a read that may have been cut inside a character; anything else is not text.
fn text_of(bytes: Vec<u8>, truncated: bool) -> Option<String> {
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(error) if truncated && error.utf8_error().error_len().is_none() => {
            let valid = error.utf8_error().valid_up_to();
            let mut bytes = error.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).ok()
        }
        Err(_) => None,
    }
}

/// One skill as `read_skill` and the `/` commands see it.
struct Resolved {
    text: String,
    truncated: bool,
    meta: Option<SkillMeta>,
    origin: Origin,
}

/// A skill that can be used now, with what Claude Code's copy needs.
struct Usable {
    name: String,
    description: String,
    text: String,
    meta: SkillMeta,
    origin: Origin,
}

impl Skills {
    /// The one construction. The choice file lives beside the skills folder (in the data
    /// directory), which is why it is derived from the folder rather than passed separately.
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir().join("skills"))
    }

    /// The same folder, for a tool context that points at a fixture instead of the user's home.
    /// The state file is the folder's sibling, so this and [`Skills::new`] cannot disagree about
    /// where the user's choice lives; a folder that has no parent cannot name its choice file, and
    /// then [`Skills::disabled`] answers as broken, which enables nothing.
    pub(crate) fn at(dir: &Path) -> Skills {
        let state = dir
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| parent.join("native-skills.json"));
        Skills {
            dir: dir.to_path_buf(),
            bundled: BUNDLED,
            state,
            gate: Mutex::new(()),
        }
    }

    pub fn folder(&self) -> PathBuf {
        self.dir.clone()
    }

    /// The names the user turned off. A broken file means every skill is off and the list says so:
    /// a file that cannot be read never re-enables something the user turned off.
    fn disabled(&self) -> Result<HashSet<String>, String> {
        let Some(state) = &self.state else {
            return Err("native-skills.json is unreadable; no skill is enabled".into());
        };
        let bytes = match std::fs::read(state) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
            Err(_) => return Err("native-skills.json is unreadable; no skill is enabled".into()),
            Ok(bytes) => bytes,
        };
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "native-skills.json is unusable; no skill is enabled".to_owned())?;
        let names = value["disabled"]
            .as_array()
            .filter(|_| value.as_object().is_some_and(|object| object.len() == 1))
            .ok_or_else(|| "native-skills.json is unusable; no skill is enabled".to_owned())?;
        names
            .iter()
            .map(|name| {
                name.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "native-skills.json is unusable; no skill is enabled".to_owned())
            })
            .collect()
    }

    fn installed(&self) -> Vec<Installed> {
        let mut folders = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter_map(|path| {
                    let name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned)?;
                    Some((name, path))
                })
                .collect::<Vec<_>>(),
            Err(_) => Vec::new(),
        };
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        folders.truncate(MAX_SKILLS);
        let mut skills = folders
            .into_iter()
            .map(|(name, path)| {
                let mut skill = Installed {
                    name: name.clone(),
                    description: String::new(),
                    problem: None,
                    bundled: false,
                    meta: SkillMeta::default(),
                    source: Source::User(path.clone()),
                };
                if folder_problem(&name) {
                    skill.problem = Some("name".into());
                    return skill;
                }
                let kind = match std::fs::symlink_metadata(&path) {
                    Ok(kind) => kind,
                    Err(_) => {
                        skill.problem = Some("unreadable".into());
                        return skill;
                    }
                };
                if kind.file_type().is_symlink() || !kind.is_dir() {
                    skill.problem = Some("not_a_folder".into());
                    return skill;
                }
                // The header is cut at a byte count, which may fall inside a character: that is not
                // a reason the file is not text.
                let header =
                    user_files::read_bounded_bytes(&path.join(FILE_NAME), MAX_SKILL_HEADER)
                        .and_then(|(bytes, cut)| {
                            text_of(bytes, cut).ok_or_else(|| "not_utf8".to_owned())
                        });
                match header {
                    Err(reason) => skill.problem = Some(reason),
                    Ok(text) => match metadata(&text) {
                        None => skill.problem = Some("frontmatter".into()),
                        Some(meta) => {
                            if meta.name != name
                                || meta.description.chars().count() > MAX_DESCRIPTION
                            {
                                skill.problem = Some("frontmatter".into());
                            } else {
                                skill.description = meta.description.clone();
                                if !meta.model_invocable && !meta.user_invocable {
                                    skill.problem = Some("invocation".into());
                                }
                                skill.meta = meta;
                            }
                        }
                    },
                }
                skill
            })
            .collect::<Vec<_>>();
        for (name, text) in self.bundled {
            if skills.iter().any(|skill| skill.name == *name) {
                continue;
            }
            if let Some(meta) = metadata(text) {
                skills.push(Installed {
                    name: (*name).to_owned(),
                    description: meta.description.clone(),
                    problem: None,
                    bundled: true,
                    meta,
                    source: Source::App,
                });
            }
        }
        for skill in self.plugin_skills() {
            if !skills.iter().any(|installed| installed.name == skill.name) {
                skills.push(Installed {
                    name: skill.name,
                    description: skill.meta.description.clone(),
                    problem: None,
                    bundled: false,
                    meta: skill.meta,
                    source: Source::Plugin {
                        files: skill.files.len(),
                        plugin: skill.plugin,
                    },
                });
            }
        }
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        skills
    }

    fn plugin_skills(&self) -> Vec<super::plugins::PluginSkill> {
        self.dir
            .parent()
            .map(|data_dir| {
                let plugins = super::plugins::Plugins::at(data_dir);
                // A store without the app's own skills has none of the app's own plugins either.
                if self.bundled.is_empty() {
                    plugins.without_bundled().skills()
                } else {
                    plugins.skills()
                }
            })
            .unwrap_or_default()
    }

    /// The settings list: every installed skill with whether it is enabled, and the notice when the
    /// choice file is unreadable.
    pub fn list(&self) -> Value {
        let (disabled, notice) = match self.disabled() {
            Ok(disabled) => (disabled, Value::Null),
            Err(notice) => (HashSet::new(), json!(notice)),
        };
        // A choice file that cannot be read enables nothing, so the list must not claim otherwise.
        let readable = notice.is_null();
        let mut used = 0usize;
        let skills = self
            .installed()
            .into_iter()
            .map(|skill| {
                let files = match (&skill.source, &skill.problem) {
                    (Source::User(dir), None) => user_bundle(dir).files.len(),
                    (Source::Plugin { files, .. }, None) => *files,
                    _ => 0,
                };
                let enabled =
                    readable && skill.problem.is_none() && !disabled.contains(&skill.name);
                // The same order and rule as `for_prompt`: what does not fit is left out.
                let mut over_budget = false;
                if enabled && skill.meta.model_invocable {
                    let line = format!("- {}: {}\n", skill.name, skill.description);
                    if used + line.len() > MAX_SKILL_PROMPT {
                        over_budget = true;
                    } else {
                        used += line.len();
                    }
                }
                json!({
                    "name": skill.name,
                    "description": skill.description,
                    "enabled": enabled,
                    "problem": skill.problem,
                    "bundled": skill.bundled,
                    "source": skill.source.id(),
                    "plugin": skill.source.plugin(),
                    "modelInvocable": skill.meta.model_invocable,
                    "userInvocable": skill.meta.user_invocable,
                    "argumentHint": skill.meta.argument_hint,
                    "allowedTools": skill.meta.allowed_tools,
                    "files": files,
                    "overBudget": over_budget,
                })
            })
            .collect::<Vec<_>>();
        json!({
            "folder": self.dir,
            "skills": skills,
            "notice": notice,
            "budget": {"used": used, "max": MAX_SKILL_PROMPT},
        })
    }

    /// What the prompt gets: the enabled skills that fit the budget, and the ones it had to leave
    /// out (disabled skills are the user's choice, not a skip). A broken choice file means none.
    /// A skill with `disable-model-invocation` is the user's choice too: the agent is not offered
    /// it, and it uses none of the budget.
    pub fn for_prompt(&self) -> (Vec<Value>, Vec<Value>) {
        let Ok(disabled) = self.disabled() else {
            return (Vec::new(), Vec::new());
        };
        let mut loaded = Vec::new();
        let mut skipped = Vec::new();
        let mut used = 0usize;
        for skill in self.installed() {
            if disabled.contains(&skill.name) {
                continue;
            }
            if let Some(problem) = skill.problem {
                skipped.push(json!({"name": skill.name, "reason": problem}));
                continue;
            }
            if !skill.meta.model_invocable {
                continue;
            }
            let line = format!("- {}: {}\n", skill.name, skill.description);
            if used + line.len() > MAX_SKILL_PROMPT {
                skipped.push(json!({"name": skill.name, "reason": "budget"}));
                continue;
            }
            used += line.len();
            loaded.push(json!({"name": skill.name, "description": skill.description}));
        }
        (loaded, skipped)
    }

    /// Turn one installed skill on or off. The file is written atomically and never rewritten from
    /// a broken read.
    pub fn set_enabled(&self, name: &str, enabled: bool) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if folder_problem(name) || !self.installed().iter().any(|skill| skill.name == name) {
            return Err("Unknown skill".into());
        }
        // `disabled()` refuses a folder with no choice file, so `state` is known to be there now.
        let state = self
            .state
            .as_ref()
            .ok_or_else(|| "Could not save the skill settings.".to_owned())?;
        let mut disabled = self.disabled()?;
        if enabled {
            disabled.remove(name);
        } else {
            disabled.insert(name.to_owned());
        }
        let mut names = disabled.into_iter().collect::<Vec<_>>();
        names.sort();
        self.write_disabled(state, &names)?;
        Ok(self.list())
    }

    /// The choice file with exactly these names turned off, written atomically. The caller holds the
    /// gate and read the names from a choice file that could be read.
    fn write_disabled(&self, state: &Path, names: &[String]) -> Result<(), String> {
        let body = json!({"disabled": names}).to_string();
        std::fs::create_dir_all(state.parent().unwrap_or(&self.dir))
            .map_err(|_| "Could not save the skill settings.".to_owned())?;
        let temp = state.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temp, state)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&temp);
            return Err("Could not save the skill settings.".into());
        }
        Ok(())
    }

    /// One skill by name only: the path is built here, never taken from the model.
    fn resolve(&self, name: &str) -> Result<Resolved, String> {
        if folder_problem(name) {
            return Err(not_listed());
        }
        // What the user turned off is not available to the agent: a disabled skill answers exactly
        // like a name that was never installed, so the model is not told that it exists. A choice
        // file that cannot be read enables nothing (`for_prompt`), so it makes every skill
        // unreadable here too.
        match self.disabled() {
            Err(_) => return Err(not_listed()),
            Ok(disabled) if disabled.contains(name) => return Err(not_listed()),
            Ok(_) => {}
        }
        let path = self.dir.join(name);
        let Ok(kind) = std::fs::symlink_metadata(&path) else {
            if let Some((_, text)) = self.bundled.iter().find(|(bundled, _)| *bundled == name) {
                return Ok(Resolved {
                    text: (*text).to_owned(),
                    truncated: false,
                    meta: metadata(text),
                    origin: Origin::App,
                });
            }
            let skill = self
                .plugin_skills()
                .into_iter()
                .find(|skill| skill.name == name)
                .ok_or_else(not_listed)?;
            return Ok(Resolved {
                text: skill.text,
                truncated: false,
                meta: Some(skill.meta),
                origin: Origin::Plugin(skill.files, skill.files_truncated),
            });
        };
        if kind.file_type().is_symlink() || !kind.is_dir() {
            return Err("That skill is not a folder".into());
        }
        let (text, truncated) = user_files::read_bounded(&path.join(FILE_NAME), MAX_SKILL_FILE)
            .map_err(|reason| match reason.as_str() {
                "symlink" => "The skill file is a link and is not followed".to_owned(),
                "not_utf8" => "The skill file is not valid UTF-8".to_owned(),
                _ => "The skill file is unreadable".to_owned(),
            })?;
        let meta = metadata(&text);
        // A skill whose frontmatter is not understood (a missing field, a bad option such as
        // `disable-model-invocation: yes`, a name that is not its folder's) is not loaded: a typo
        // must never expose a skill the user meant to hide. Neither the user nor the agent can
        // start one with both switches off, so it is not there for either.
        match &meta {
            Some(meta)
                if meta.name == name
                    && meta.description.chars().count() <= MAX_DESCRIPTION
                    && (meta.model_invocable || meta.user_invocable) => {}
            _ => return Err(not_listed()),
        }
        Ok(Resolved {
            text,
            truncated,
            meta,
            origin: Origin::User(path),
        })
    }

    /// One skill's text, with the list of its own files and what it suggests for tools. By name
    /// only.
    pub fn read(&self, name: &str) -> Result<Value, String> {
        let resolved = self.resolve(name)?;
        let bundle = resolved.origin.bundle();
        let mut answer = json!({
            "name": name,
            "content": resolved.text,
            "truncated": resolved.truncated,
            "files": bundle
                .files
                .iter()
                .map(|(path, bytes)| json!({"path": path, "bytes": bytes}))
                .collect::<Vec<_>>(),
        });
        if bundle.truncated {
            answer["filesTruncated"] = json!(true);
        }
        if bundle.links > 0 {
            answer["linksSkipped"] = json!(bundle.links);
        }
        if let Some(meta) = resolved.meta.filter(|meta| !meta.allowed_tools.is_empty()) {
            answer["allowedTools"] = json!(meta.allowed_tools);
            answer["allowedToolsNote"] =
                json!("Suggested by the skill; never approved in advance.");
        }
        Ok(answer)
    }

    /// One of the skill's own files. `file` must be, byte for byte, a path the fresh listing has;
    /// what is joined onto the folder is the listing's string, never the argument. Text only, read
    /// up to [`MAX_BUNDLE_FILE`] bytes. Reading is all it does: a script is run only through
    /// `run_command` and its usual approval.
    pub fn read_file(&self, name: &str, file: &str) -> Result<Value, String> {
        let resolved = self.resolve(name)?;
        let bundle = resolved.origin.bundle();
        let Some((listed, _)) = bundle.files.iter().find(|(path, _)| path == file) else {
            return Err(no_such_file());
        };
        let (bytes, truncated) = resolved
            .origin
            .read(listed, MAX_BUNDLE_FILE)
            .ok_or_else(no_such_file)?;
        let content =
            text_of(bytes, truncated).ok_or_else(|| "That file is not text".to_owned())?;
        Ok(json!({"name": name, "file": listed, "content": content, "truncated": truncated}))
    }

    /// Every skill that can be used now, with its description and text. Turned off, broken or
    /// unreadable ones have no place here, and a broken choice file means none.
    fn usable(&self) -> Vec<Usable> {
        self.installed()
            .into_iter()
            .filter(|skill| skill.problem.is_none())
            .filter_map(|skill| {
                let resolved = self.resolve(&skill.name).ok()?;
                Some(Usable {
                    name: skill.name,
                    description: skill.description,
                    text: resolved.text,
                    meta: skill.meta,
                    origin: resolved.origin,
                })
            })
            .collect()
    }

    /// The `/` commands that start the skills, on any harness: each body is the skill's text and
    /// then what the user typed. A skill the user turned off has none, nor has one that is
    /// `user-invocable: false`.
    pub fn skill_commands(&self) -> Vec<Value> {
        self.usable()
            .into_iter()
            .filter(|skill| skill.meta.user_invocable)
            .map(|skill| {
                // The agent is not offered a skill that is `disable-model-invocation`, so nothing
                // else tells it the name `read_skill` needs for the skill's own files.
                let own_files = if !skill.meta.model_invocable && !skill.origin.bundle().files.is_empty() {
                    format!(
                        "\n\nThis is the skill `{}`. Its own files are listed by `read_skill` with this name, when you have that tool.",
                        skill.name
                    )
                } else {
                    String::new()
                };
                json!({
                    "name": skill.name,
                    "description": skill.description,
                    "body": format!("{}{own_files}\n\n## The task\n\n$ARGUMENTS", without_frontmatter(&skill.text)),
                    "problem": null,
                    "argumentHint": skill.meta.argument_hint,
                })
            })
            .collect()
    }

    /// A plugin folder in the data directory holding the enabled skills, for the Claude CLI's
    /// `--plugin-dir`, so the user's `~/.claude` stays untouched. It is rewritten only when its
    /// text changed. `None` when no skill is on or the folder cannot be written: the chat still
    /// starts, and the `/` command still works.
    ///
    /// Each copy keeps the name, the description, the instructions, the `references/` and
    /// `scripts/` files, and the options that only restrict Claude Code: `disable-model-invocation`,
    /// `user-invocable` and `argument-hint`. Never `allowed-tools`, which would pre-approve tools
    /// there, nor any other frontmatter that means something to Claude Code (`hooks`): a skill must
    /// not add authority on one harness that it does not have on another.
    pub fn claude_plugin_dir(&self) -> Option<PathBuf> {
        let root = self.dir.parent()?.join("claude-plugin");
        let manifest = json!({
            "name": "ai-bridge",
            "description": "The skills of AI Bridge",
        });
        let write = |path: &Path, bytes: &[u8]| -> std::io::Result<()> {
            if std::fs::read(path).is_ok_and(|current| current == bytes) {
                return Ok(());
            }
            let folder = path.parent().unwrap_or(&root);
            std::fs::create_dir_all(folder)?;
            // Two windows can start chats together; neither may leave the other half a file. The
            // temporary name starts with a dot, which no bundled file's name may, so pruning a
            // folder never takes another window's file from under it.
            let temp = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4()));
            if std::fs::write(&temp, bytes).is_err() {
                // The other window's prune may have removed the folder just made, as it was
                // empty: make it again and write once more.
                std::fs::create_dir_all(folder)?;
                std::fs::write(&temp, bytes)?;
            }
            std::fs::rename(&temp, path).inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })
        };
        let usable = self.usable();
        let folders = root.join("skills");
        if let Ok(entries) = std::fs::read_dir(&folders) {
            for entry in entries.filter_map(Result::ok) {
                let name = entry.file_name();
                if !usable.iter().any(|usable| name == usable.name.as_str()) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        if usable.is_empty() {
            return None;
        }
        for skill in &usable {
            let mut header = format!(
                "---\nname: {}\ndescription: {}\n",
                skill.name,
                json!(skill.description)
            );
            if !skill.meta.model_invocable {
                header.push_str("disable-model-invocation: true\n");
            }
            if !skill.meta.user_invocable {
                header.push_str("user-invocable: false\n");
            }
            if let Some(hint) = &skill.meta.argument_hint {
                header.push_str(&format!("argument-hint: {}\n", json!(hint)));
            }
            let copy = format!("{header}---\n\n{}\n", without_frontmatter(&skill.text));
            let folder = folders.join(&skill.name);
            if let Err(error) = write(&folder.join(FILE_NAME), copy.as_bytes()) {
                tracing::warn!("Could not write the skill {}: {error}", skill.name);
                return None;
            }
            // The bundled files follow the skill; one that cannot be copied is left out, not the
            // whole skill.
            let mut keep = HashSet::new();
            let bundle = skill.origin.bundle();
            for (path, _) in &bundle.files {
                // A file over the limit is left out whole: a truncated script is worse than none.
                let Some((bytes, false)) = skill.origin.read(path, MAX_BUNDLE_FILE) else {
                    continue;
                };
                match write(&folder.join(path), &bytes) {
                    Ok(()) => {
                        keep.insert(path.clone());
                    }
                    Err(error) => {
                        tracing::warn!(
                            "Could not write {path} of the skill {}: {error}",
                            skill.name
                        );
                    }
                }
            }
            for bundle_root in BUNDLE_ROOTS {
                prune_copy(&folder.join(bundle_root), bundle_root, &keep, 0);
            }
        }
        if let Err(error) = write(
            &root.join(".claude-plugin").join("plugin.json"),
            manifest.to_string().as_bytes(),
        ) {
            tracing::warn!("Could not write the skills plugin: {error}");
            return None;
        }
        Some(root)
    }
}

/// Removes from a copied `references/` or `scripts/` folder every regular file that is not in
/// `keep` (paths relative to the skill's folder), then the folders that are left empty. Links are
/// left alone. A dot-named file is another window's file in flight.
fn prune_copy(folder: &Path, relative: &str, keep: &HashSet<String>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let path = entry.path();
        let Ok(kind) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&kind) {
            continue;
        }
        let relative = format!("{relative}/{name}");
        if kind.is_dir() {
            if depth < MAX_BUNDLE_DEPTH + 2 {
                prune_copy(&path, &relative, keep, depth + 1);
            }
        } else if !keep.contains(&relative) && !name.starts_with('.') {
            let _ = std::fs::remove_file(&path);
        }
    }
    // Only succeeds on an empty folder.
    let _ = std::fs::remove_dir(folder);
}

/// A skill's instructions: what follows the closing `---` of its frontmatter.
fn without_frontmatter(text: &str) -> &str {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rest = text;
    let mut opened = false;
    while let Some((line, next)) = rest.split_once('\n') {
        rest = next;
        if line.trim_end() == "---" {
            if opened {
                return rest.trim();
            }
            opened = true;
        }
    }
    text.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skills(home: &Path) -> Skills {
        only_the_users(Skills::new(&Paths::new(home)))
    }

    /// The behaviour of the user's own folder, without the app's skills in the lists.
    fn only_the_users(skills: Skills) -> Skills {
        Skills {
            bundled: &[],
            ..skills
        }
    }

    #[test]
    fn a_bundled_skill_is_listed_read_and_turned_off_without_a_file_in_the_users_folder() {
        let home = tempfile::tempdir().unwrap();
        let skills = Skills::new(&Paths::new(home.path()));
        let (loaded, _) = skills.for_prompt();
        // Every skill the app ships is offered on a clean install, in the order of the names.
        let offered = names(&loaded);
        for (name, _) in BUNDLED {
            assert!(offered.contains(&(*name).to_owned()), "{name}");
        }
        let mut sorted = offered.clone();
        sorted.sort();
        assert_eq!(offered, sorted);
        let listed = skills.list();
        let rows = listed["skills"].as_array().unwrap();
        // A skill only the user starts (`disable-model-invocation`, Context Mode's doctor and stats) is
        // listed and not offered.
        let invocable = rows
            .iter()
            .filter(|row| row["modelInvocable"] == json!(true))
            .count();
        assert_eq!(invocable, offered.len());
        assert!(rows.len() > invocable);
        for row in rows {
            assert_eq!(row["enabled"], json!(true), "{row}");
            // Its own, or one of a plugin the app ships: nothing here is the user's.
            assert!(row["bundled"] == json!(true) || row["source"] == "plugin");
        }
        assert!(skills.read("develop-with-subagents").unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("delegate_task"));
        assert!(!skills.folder().exists());

        skills.set_enabled("develop-with-subagents", false).unwrap();
        assert!(!names(&skills.for_prompt().0).contains(&"develop-with-subagents".to_owned()));
        assert_eq!(
            skills.read("develop-with-subagents").unwrap_err(),
            not_listed()
        );
        assert!(!names(&skills.skill_commands()).contains(&"develop-with-subagents".to_owned()));
        assert!(!skills
            .claude_plugin_dir()
            .unwrap()
            .join("skills/develop-with-subagents")
            .exists());

        // With every one turned off nothing is offered, and nothing is generated for Claude Code.
        let every = skills.list()["skills"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        for name in &every {
            skills.set_enabled(name, false).unwrap();
        }
        assert!(skills.for_prompt().0.is_empty());
        assert!(skills.skill_commands().is_empty());
        assert!(skills.claude_plugin_dir().is_none());
        assert!(!skills.folder().exists());
    }

    #[test]
    fn a_folder_of_the_same_name_replaces_a_bundled_skill() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "develop-with-subagents",
            "---\nname: develop-with-subagents\ndescription: My own way\n---\nMine.\n",
        );
        let skills = Skills::new(&Paths::new(home.path()));
        let mine = |rows: &[Value]| {
            rows.iter()
                .find(|row| row["name"] == "develop-with-subagents")
                .cloned()
                .unwrap()
        };
        let listed = skills.list();
        assert_eq!(
            mine(listed["skills"].as_array().unwrap())["bundled"],
            json!(false)
        );
        assert_eq!(
            mine(&skills.for_prompt().0)["description"],
            json!("My own way")
        );
        let command = mine(&skills.skill_commands());
        assert_eq!(command["description"], json!("My own way"));
        assert_eq!(command["body"], json!("Mine.\n\n## The task\n\n$ARGUMENTS"));
    }

    #[test]
    fn the_command_body_is_the_skill_without_frontmatter_and_ends_with_the_task() {
        let home = tempfile::tempdir().unwrap();
        let commands = Skills::new(&Paths::new(home.path())).skill_commands();
        let command = commands
            .iter()
            .find(|command| command["name"] == "develop-with-subagents")
            .unwrap();
        let body = command["body"].as_str().unwrap();
        assert!(body.starts_with("# Develop with subagents"));
        assert!(body.ends_with("$ARGUMENTS"));
        assert_eq!(body.matches("$ARGUMENTS").count(), 1);
    }

    #[test]
    fn the_claude_plugin_holds_the_enabled_skills_and_stays_in_the_data_directory() {
        let home = tempfile::tempdir().unwrap();
        let skills = Skills::new(&Paths::new(home.path()));
        let root = skills.claude_plugin_dir().unwrap();
        assert_eq!(root, home.path().join(".ai-bridge").join("claude-plugin"));
        let manifest: Value = serde_json::from_slice(
            &std::fs::read(root.join(".claude-plugin").join("plugin.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["name"], json!("ai-bridge"));
        let skill = root
            .join("skills")
            .join("develop-with-subagents")
            .join(FILE_NAME);
        assert!(
            std::fs::read_to_string(&skill)
                .unwrap()
                .starts_with("---\nname: develop-with-subagents")
                || std::fs::read_to_string(&skill)
                    .unwrap()
                    .starts_with("---\r\nname: develop-with-subagents")
        );
        // Asked again with nothing changed, the same folder comes back.
        assert_eq!(skills.claude_plugin_dir().unwrap(), root);
    }

    #[test]
    fn the_users_skill_reaches_every_harness_with_no_authority_of_its_own() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            "---\nname: release\ndescription: Tag: then publish\nallowed-tools: Bash(*)\nhooks: {}\n---\n\nRun the checks first.\n",
        );
        let skills = skills(home.path());
        let commands = skills.skill_commands();
        assert_eq!(commands[0]["name"], json!("release"));
        assert_eq!(
            commands[0]["body"],
            json!("Run the checks first.\n\n## The task\n\n$ARGUMENTS")
        );
        let root = skills.claude_plugin_dir().unwrap();
        let copy = root.join("skills").join("release").join(FILE_NAME);
        assert_eq!(
            std::fs::read_to_string(&copy).unwrap(),
            "---\nname: release\ndescription: \"Tag: then publish\"\n---\n\nRun the checks first.\n"
        );

        // Turned off, it leaves the plugin and the commands.
        skills.set_enabled("release", false).unwrap();
        assert!(skills.skill_commands().is_empty());
        assert!(skills.claude_plugin_dir().is_none());
        assert!(!copy.parent().unwrap().exists());
    }

    #[test]
    fn a_broken_skill_is_no_command_and_stays_out_of_the_plugin() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "broken", "no frontmatter here");
        let skills = skills(home.path());
        assert!(skills.skill_commands().is_empty());
        assert!(skills.claude_plugin_dir().is_none());
    }

    /// Claude Code parses this as YAML, where a colon and a space end a plain value.
    #[test]
    fn the_bundled_descriptions_are_valid_plain_yaml_and_fit_the_budget() {
        for (name, text) in BUNDLED {
            let meta = metadata(text).unwrap();
            let description = meta.description;
            assert_eq!(meta.name, *name);
            assert!(!description.contains(": "), "{description}");
            assert!(description.chars().count() <= MAX_DESCRIPTION);
            assert!(text.len() <= MAX_SKILL_FILE);
        }
    }

    /// A long description written as YAML does over several lines (Ponytail's skills fold theirs) is read
    /// whole, as one line, and the next key is still read.
    #[test]
    fn a_description_over_several_lines_is_read_whole() {
        for text in [
            "---\nname: a\ndescription: >\n  Review a change\n  line by line.\n\nuser-invocable: false\n---\nBody\n",
            "---\nname: a\ndescription: |-\n  Review a change\n  line by line.\nuser-invocable: false\n---\nBody\n",
            "---\nname: a\ndescription: Review a change\n  line by line.\nuser-invocable: false\n---\nBody\n",
            "---\r\nname: a\r\ndescription: >\r\n  Review a change\r\n  line by line.\r\nuser-invocable: false\r\n---\r\nBody\r\n",
        ] {
            let meta = metadata(text).unwrap();
            assert_eq!(meta.description, "Review a change line by line.", "{text:?}");
            assert!(!meta.user_invocable, "{text:?}");
        }
        // A block with nothing in it is no description.
        assert!(metadata("---\nname: a\ndescription: >\nuser-invocable: false\n---\n").is_none());
        // Every skill of the app's plugins has a description of its own.
        for (plugin, files) in super::super::plugins::BUNDLED {
            for (path, text) in files.iter().filter(|(path, _)| path.ends_with(FILE_NAME)) {
                let meta = metadata(text).unwrap();
                assert!(
                    meta.description.len() > 20,
                    "{plugin}/{path}: {}",
                    meta.description
                );
            }
        }
    }

    fn install(home: &Path, folder: &str, text: &str) {
        let dir = home.join(".ai-bridge").join("skills").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE_NAME), text).unwrap();
    }

    const SKILL: &str = "---\nname: release\ndescription: Tag and publish a release\n---\n\nRun the checks first.\n";

    fn names(rows: &[Value]) -> Vec<String> {
        rows.iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn the_prompt_lists_enabled_skills_and_read_returns_one_by_name() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        install(home.path(), "broken", "no frontmatter here");
        let (loaded, skipped) = skills(home.path()).for_prompt();
        assert_eq!(names(&loaded), vec!["release".to_owned()]);
        assert_eq!(loaded[0]["description"], json!("Tag and publish a release"));
        assert_eq!(names(&skipped), vec!["broken".to_owned()]);
        assert_eq!(skipped[0]["reason"], json!("frontmatter"));

        let read = skills(home.path()).read("release").unwrap();
        assert!(read["content"]
            .as_str()
            .unwrap()
            .contains("Run the checks first."));
        assert_eq!(read["truncated"], json!(false));
        // A name only: nothing the model sends can point outside the skills folder.
        assert!(skills(home.path()).read("../release").is_err());
        assert!(skills(home.path()).read("missing").is_err());
    }

    #[test]
    fn a_skill_is_off_when_the_user_turns_it_off_and_the_choice_survives() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        let listed = skills(home.path()).list();
        assert_eq!(listed["skills"][0]["enabled"], json!(true));
        let saved = skills(home.path()).set_enabled("release", false).unwrap();
        assert_eq!(saved["skills"][0]["enabled"], json!(false));
        assert!(skills(home.path()).for_prompt().0.is_empty());
        // The file keeps exactly the documented shape and only the names turned off.
        let state: Value = serde_json::from_slice(
            &std::fs::read(home.path().join(".ai-bridge/native-skills.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(state, json!({"disabled": ["release"]}));
        let saved = skills(home.path()).set_enabled("release", true).unwrap();
        assert_eq!(saved["skills"][0]["enabled"], json!(true));
        assert_eq!(skills(home.path()).for_prompt().0.len(), 1);
    }

    #[test]
    fn a_broken_choice_file_enables_nothing_and_is_never_rewritten() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        let state = home.path().join(".ai-bridge/native-skills.json");
        std::fs::write(&state, "not json").unwrap();
        let listed = skills(home.path()).list();
        assert_eq!(listed["skills"][0]["enabled"], json!(false));
        assert!(listed["notice"].as_str().is_some());
        let (loaded, skipped) = skills(home.path()).for_prompt();
        assert!(loaded.is_empty() && skipped.is_empty());
        // Nor can the agent read one: a broken choice file means no skill is enabled, so every
        // skill answers like a name that was never installed.
        assert_eq!(
            skills(home.path()).read("release").unwrap_err(),
            not_listed()
        );
        assert!(skills(home.path()).set_enabled("release", true).is_err());
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "not json");
    }

    #[test]
    fn a_skill_the_user_turned_off_cannot_be_read() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "review-helper",
            "---\nname: review-helper\ndescription: Review a change\n---\nRead the diff.\n",
        );
        assert!(skills(home.path()).read("review-helper").is_ok());
        skills(home.path())
            .set_enabled("review-helper", false)
            .unwrap();
        let disabled = skills(home.path()).read("review-helper").unwrap_err();
        // The same answer as a name that is not there at all: the model is not told it exists.
        assert_eq!(disabled, not_listed());
        assert_eq!(
            skills(home.path()).read("never-installed").unwrap_err(),
            disabled
        );
        skills(home.path())
            .set_enabled("review-helper", true)
            .unwrap();
        assert!(skills(home.path()).read("review-helper").is_ok());
    }

    /// The tool builds its catalogue with `Skills::at`, so a choice written through `Skills::new`
    /// has to be the same file. This is the case the app hit: `at` looked inside the skills folder,
    /// where no choice file ever is, so a disabled skill stayed readable.
    #[test]
    fn a_choice_written_through_new_is_honoured_through_at() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "review-helper",
            "---\nname: review-helper\ndescription: Review a change\n---\nRead the diff.\n",
        );
        let paths = Paths::new(home.path());
        Skills::new(&paths)
            .set_enabled("review-helper", false)
            .unwrap();
        // One file, in the data directory beside the skills folder, as the app leaves it.
        let state = home.path().join(".ai-bridge").join("native-skills.json");
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&state).unwrap()).unwrap(),
            json!({"disabled": ["review-helper"]})
        );
        // The catalogue the tool builds, from the folder `new` reports: one path rule, so the choice
        // just written is the one read back.
        let folder = Skills::new(&paths).folder();
        let catalogue = only_the_users(Skills::at(&Skills::new(&paths).folder()));
        assert_eq!(folder, catalogue.folder());
        assert_eq!(catalogue.read("review-helper").unwrap_err(), not_listed());
        assert_eq!(catalogue.list()["skills"][0]["enabled"], json!(false));
        assert!(catalogue.for_prompt().0.is_empty());
    }

    /// A folder with no parent cannot name the choice file; that is a broken choice, which enables
    /// nothing, rather than a silent fallback to a path inside the folder.
    #[test]
    fn a_skills_folder_without_a_data_directory_enables_nothing() {
        let skills = Skills::at(Path::new("skills"));
        assert!(skills.list()["notice"].as_str().is_some());
        assert_eq!(skills.read("review-helper").unwrap_err(), not_listed());
        assert!(skills.for_prompt().0.is_empty());
        assert!(skills.set_enabled("review-helper", true).is_err());
    }

    #[test]
    fn a_skill_whose_frontmatter_disagrees_with_its_folder_is_listed_with_the_reason() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            "---\nname: other\ndescription: x\n---\nbody",
        );
        install(home.path(), "nodesc", "---\nname: nodesc\n---\nbody");
        let list = skills(home.path()).list();
        assert_eq!(list["skills"][0]["problem"], json!("frontmatter"));
        assert_eq!(list["skills"][1]["problem"], json!("frontmatter"));
        assert!(skills(home.path()).for_prompt().0.is_empty());
    }

    #[test]
    fn the_description_budget_is_fixed() {
        let home = tempfile::tempdir().unwrap();
        for index in 0..40 {
            install(
                home.path(),
                &format!("skill-{index}"),
                &format!(
                    "---\nname: skill-{index}\ndescription: {}\n---\nbody",
                    "d".repeat(900)
                ),
            );
        }
        let (loaded, skipped) = skills(home.path()).for_prompt();
        let used = loaded
            .iter()
            .map(|row| row["description"].as_str().unwrap().len() + 12)
            .sum::<usize>();
        assert!(used <= MAX_SKILL_PROMPT);
        assert!(!loaded.is_empty() && !skipped.is_empty());
        assert!(skipped
            .iter()
            .all(|row| row["reason"].as_str() == Some("budget")));
    }

    #[test]
    fn a_linked_skill_folder_is_refused() {
        #[cfg(unix)]
        {
            let home = tempfile::tempdir().unwrap();
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join(FILE_NAME), SKILL).unwrap();
            std::fs::create_dir_all(home.path().join(".ai-bridge/skills")).unwrap();
            std::os::unix::fs::symlink(
                outside.path(),
                home.path().join(".ai-bridge/skills/release"),
            )
            .unwrap();
            assert_eq!(
                skills(home.path()).list()["skills"][0]["problem"],
                json!("not_a_folder")
            );
            assert!(skills(home.path()).read("release").is_err());
        }
    }

    fn install_file(home: &Path, folder: &str, relative: &str, bytes: &[u8]) {
        let path = home
            .join(".ai-bridge")
            .join("skills")
            .join(folder)
            .join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn skill_text(extra: &str) -> String {
        format!("---\nname: release\ndescription: Tag and publish a release\n{extra}---\n\nRun the checks first.\n")
    }

    #[test]
    fn the_four_options_are_parsed_and_allowed_tools_come_inline_or_as_a_block() {
        let meta = metadata(&skill_text(
            "disable-model-invocation: TRUE\nuser-invocable: false\nargument-hint: \"[version] [notes]\"\nallowed-tools: Bash(git add:*, git commit:*), Read\n",
        ))
        .unwrap();
        assert!(!meta.model_invocable && !meta.user_invocable);
        assert_eq!(meta.argument_hint.as_deref(), Some("[version] [notes]"));
        assert_eq!(
            meta.allowed_tools,
            ["Bash(git add:*, git commit:*)", "Read"]
        );

        let plain = metadata(&skill_text("")).unwrap();
        assert!(plain.model_invocable && plain.user_invocable);
        assert!(plain.argument_hint.is_none() && plain.allowed_tools.is_empty());

        for (written, expected) in [
            ("allowed-tools: Read Grep\n", vec!["Read", "Grep"]),
            ("allowed-tools: Read, Grep\n", vec!["Read", "Grep"]),
            (
                "allowed-tools: [Read, \"Bash(git:*)\"]\n",
                vec!["Read", "Bash(git:*)"],
            ),
            (
                "allowed-tools:\n  - Read\n  - \"Bash(git add:*)\"\n  - 'Grep'\nuser-invocable: true\n",
                vec!["Read", "Bash(git add:*)", "Grep"],
            ),
            ("allowed-tools:\n- Read\n", vec!["Read"]),
            ("allowed-tools:\n", vec![]),
        ] {
            assert_eq!(
                metadata(&skill_text(written)).unwrap().allowed_tools,
                expected,
                "{written}"
            );
        }
        // The block list stops at the next key.
        assert!(
            !metadata(&skill_text(
                "allowed-tools:\n  - Read\nuser-invocable: false\n"
            ))
            .unwrap()
            .user_invocable
        );
        // An indented key belongs to some other key and is not an option.
        let nested = metadata(&skill_text("metadata:\n  user-invocable: nonsense\n")).unwrap();
        assert!(nested.user_invocable);
    }

    #[test]
    fn a_bad_value_of_an_option_is_a_frontmatter_problem_and_never_loads() {
        let tools = |count: usize| {
            (0..count)
                .map(|n| format!("T{n}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        for extra in [
            "disable-model-invocation: yes\n".to_owned(),
            "disable-model-invocation:\n".to_owned(),
            "user-invocable: 1\n".to_owned(),
            format!("argument-hint: {}\n", "h".repeat(201)),
            format!("allowed-tools: {}\n", tools(33)),
            format!("allowed-tools: {}\n", "t".repeat(129)),
        ] {
            assert!(metadata(&skill_text(&extra)).is_none(), "{extra}");
        }
        // The edges still pass.
        assert!(metadata(&skill_text(&format!(
            "argument-hint: {}\n",
            "h".repeat(200)
        )))
        .is_some());
        assert!(metadata(&skill_text(&format!("allowed-tools: {}\n", tools(32)))).is_some());

        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("disable-model-invocation: yes\n"),
        );
        let skills = skills(home.path());
        assert_eq!(skills.list()["skills"][0]["problem"], json!("frontmatter"));
        assert_eq!(names(&skills.for_prompt().1), ["release"]);
        assert!(skills.for_prompt().0.is_empty() && skills.skill_commands().is_empty());
        // And the agent cannot reach it by guessing the name: the typo exposes nothing.
        assert_eq!(skills.read("release").unwrap_err(), not_listed());
        assert_eq!(
            skills.read_file("release", "SKILL.md").unwrap_err(),
            not_listed()
        );
    }

    #[test]
    fn the_command_of_a_skill_the_agent_is_not_offered_names_it_when_it_has_files() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("disable-model-invocation: true\n"),
        );
        // Nothing to read beyond the text: no line is added.
        let skills = skills(home.path());
        assert_eq!(
            skills.skill_commands()[0]["body"],
            json!("Run the checks first.\n\n## The task\n\n$ARGUMENTS")
        );
        install_file(home.path(), "release", "references/api.md", b"the api");
        let body = skills.skill_commands()[0]["body"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(body.contains("This is the skill `release`."), "{body}");
        assert!(body.contains("`read_skill`"));
        assert!(body.ends_with("## The task\n\n$ARGUMENTS"));

        // A skill the agent is offered already has its name in the prompt.
        install(
            home.path(),
            "other",
            &skill_text("").replace("release", "other"),
        );
        install_file(home.path(), "other", "references/api.md", b"the api");
        let commands = skills.skill_commands();
        let other = commands.iter().find(|c| c["name"] == "other").unwrap();
        assert!(!other["body"]
            .as_str()
            .unwrap()
            .contains("This is the skill"));
    }

    #[test]
    fn a_skill_that_turns_off_both_ways_to_start_it_is_listed_with_the_reason_and_never_loads() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("disable-model-invocation: true\nuser-invocable: false\n"),
        );
        let skills = skills(home.path());
        let row = skills.list()["skills"][0].clone();
        assert_eq!(row["problem"], json!("invocation"));
        assert_eq!(row["description"], json!("Tag and publish a release"));
        assert_eq!(row["enabled"], json!(false));
        let (loaded, skipped) = skills.for_prompt();
        assert!(loaded.is_empty());
        assert_eq!(skipped[0]["reason"], json!("invocation"));
        assert!(skills.skill_commands().is_empty());
        assert!(skills.claude_plugin_dir().is_none());
        assert_eq!(skills.read("release").unwrap_err(), not_listed());
        assert_eq!(
            skills.read_file("release", "references/a.md").unwrap_err(),
            not_listed()
        );
    }

    #[test]
    fn disable_model_invocation_keeps_a_skill_out_of_the_prompt_but_not_out_of_reach() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("disable-model-invocation: true\n"),
        );
        install(
            home.path(),
            "tidy",
            "---\nname: tidy\ndescription: Tidy up\n---\nTidy.\n",
        );
        let skills = skills(home.path());
        let (loaded, skipped) = skills.for_prompt();
        // Not offered, and not a skip either: it is the user's choice, like a disabled skill.
        assert_eq!(names(&loaded), ["tidy"]);
        assert!(skipped.is_empty());
        let commands = skills.skill_commands();
        assert_eq!(names(&commands), ["release", "tidy"]);
        // Once the user starts it with /release, the agent may read it.
        assert!(skills.read("release").unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("Run the checks first."));
        let row = &skills.list()["skills"][0];
        assert_eq!(row["modelInvocable"], json!(false));
        assert_eq!(row["userInvocable"], json!(true));
        assert_eq!(row["enabled"], json!(true));
    }

    #[test]
    fn user_invocable_false_keeps_a_skill_out_of_the_commands_but_in_the_prompt() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("user-invocable: false\n"),
        );
        let skills = skills(home.path());
        assert_eq!(names(&skills.for_prompt().0), ["release"]);
        assert!(skills.skill_commands().is_empty());
        assert_eq!(skills.list()["skills"][0]["userInvocable"], json!(false));
        assert!(skills.read("release").is_ok());
        // Claude Code gets the same restriction.
        let copy = skills.claude_plugin_dir().unwrap();
        let text = std::fs::read_to_string(copy.join("skills/release/SKILL.md")).unwrap();
        assert!(text.contains("user-invocable: false\n"), "{text}");
    }

    #[test]
    fn the_argument_hint_reaches_the_commands_and_the_list_carries_every_new_key() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("argument-hint: <version>\nallowed-tools: Read, Bash(git tag:*)\n"),
        );
        install(
            home.path(),
            "tidy",
            "---\nname: tidy\ndescription: Tidy up\n---\nTidy.\n",
        );
        install_file(home.path(), "release", "references/a.md", b"a");
        let skills = skills(home.path());
        let commands = skills.skill_commands();
        assert_eq!(commands[0]["argumentHint"], json!("<version>"));
        assert_eq!(commands[1]["argumentHint"], Value::Null);
        let list = skills.list();
        let row = &list["skills"][0];
        assert_eq!(row["name"], json!("release"));
        assert_eq!(row["argumentHint"], json!("<version>"));
        assert_eq!(row["allowedTools"], json!(["Read", "Bash(git tag:*)"]));
        assert_eq!(row["files"], json!(1));
        assert_eq!(row["modelInvocable"], json!(true));
        // The old keys are as they were.
        assert_eq!(row["enabled"], json!(true));
        assert_eq!(row["bundled"], json!(false));
        assert_eq!(row["problem"], Value::Null);
        assert_eq!(list["skills"][1]["files"], json!(0));
        assert_eq!(list["skills"][1]["allowedTools"], json!([]));
    }

    #[test]
    fn read_returns_what_the_skill_suggests_and_never_treats_it_as_an_approval() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text("allowed-tools: Bash(*)\n"),
        );
        let read = skills(home.path()).read("release").unwrap();
        assert_eq!(read["allowedTools"], json!(["Bash(*)"]));
        assert!(read["allowedToolsNote"]
            .as_str()
            .unwrap()
            .contains("never approved"));
        install(
            home.path(),
            "tidy",
            "---\nname: tidy\ndescription: Tidy up\n---\nTidy.\n",
        );
        let plain = skills(home.path()).read("tidy").unwrap();
        assert!(plain.get("allowedTools").is_none());
        assert_eq!(plain["files"], json!([]));
        assert!(plain.get("filesTruncated").is_none());
    }

    #[test]
    fn only_references_and_scripts_are_offered_with_plain_names_and_a_bounded_depth() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        for relative in [
            "references/b.md",
            "references/a.md",
            "references/sub/deep/er/x.md",
            "references/sub/deep/er/too/deep.md",
            "scripts/run.sh",
            "references/.hidden",
            "references/.git/config",
            "references/has space.md",
            "references/ünï.md",
            "assets/logo.bin",
            "notes.md",
        ] {
            install_file(home.path(), "release", relative, b"12345");
        }
        let read = skills(home.path()).read("release").unwrap();
        let paths = read["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["path"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            paths,
            [
                "references/a.md",
                "references/b.md",
                "references/sub/deep/er/x.md",
                "scripts/run.sh",
            ]
        );
        assert_eq!(read["files"][0]["bytes"], json!(5));
        assert!(read.get("filesTruncated").is_none());
    }

    #[test]
    fn sixty_five_files_are_sixty_four_and_a_truncated_flag() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        for index in 0..65 {
            install_file(
                home.path(),
                "release",
                &format!("references/f{index:02}.md"),
                b"x",
            );
        }
        let read = skills(home.path()).read("release").unwrap();
        assert_eq!(read["files"].as_array().unwrap().len(), MAX_BUNDLE_FILES);
        assert_eq!(read["filesTruncated"], json!(true));
        // Exactly 64 is not truncated.
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        for index in 0..64 {
            install_file(
                home.path(),
                "release",
                &format!("scripts/f{index:02}.sh"),
                b"x",
            );
        }
        let read = skills(home.path()).read("release").unwrap();
        assert_eq!(read["files"].as_array().unwrap().len(), 64);
        assert!(read.get("filesTruncated").is_none());
    }

    #[test]
    fn a_linked_file_or_folder_is_skipped_and_reported_never_followed() {
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        install_file(home.path(), "release", "references/real.md", b"real");
        std::fs::write(outside.path().join("secret.md"), "secret").unwrap();
        let skill = home.path().join(".ai-bridge/skills/release");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                outside.path().join("secret.md"),
                skill.join("references/link.md"),
            )
            .unwrap();
            std::os::unix::fs::symlink(outside.path(), skill.join("references/folder")).unwrap();
        }
        #[cfg(windows)]
        {
            // A junction needs no privilege, so a machine that refuses to make one is broken for
            // this test: fail rather than pass without showing the case.
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                // mklink refuses the forward slashes the test paths were joined with.
                .arg(skill.join("scripts").to_string_lossy().replace('/', "\\"))
                .arg(outside.path())
                .output()
                .expect("cmd runs");
            assert!(
                made.status.success(),
                "mklink /J failed: {}{}",
                String::from_utf8_lossy(&made.stdout),
                String::from_utf8_lossy(&made.stderr)
            );
            // A file symlink needs a privilege (or developer mode): shown where it is allowed,
            // and said aloud where it is not.
            match std::os::windows::fs::symlink_file(
                outside.path().join("secret.md"),
                skill.join("references").join("link.md"),
            ) {
                Ok(()) => {}
                Err(error) => eprintln!("file symlink not made, case skipped: {error}"),
            }
        }
        let skills = skills(home.path());
        let read = skills.read("release").unwrap();
        let paths = read["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["path"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["references/real.md"]);
        assert!(read["linksSkipped"].as_u64().unwrap() >= 1);
        assert_eq!(
            skills
                .read_file("release", "references/folder/secret.md")
                .unwrap_err(),
            no_such_file()
        );
        assert_eq!(
            skills
                .read_file("release", "scripts/secret.md")
                .unwrap_err(),
            no_such_file()
        );
        // And none of it reaches Claude Code's copy.
        let copy = skills.claude_plugin_dir().unwrap();
        assert!(copy.join("skills/release/references/real.md").is_file());
        assert!(!copy.join("skills/release/scripts").exists());
    }

    #[test]
    fn read_file_reads_only_a_path_the_listing_has_and_says_the_same_for_everything_else() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        install_file(home.path(), "release", "references/api.md", b"the api\n");
        install_file(home.path(), "release", "scripts/run.sh", b"echo hi\n");
        install(
            home.path(),
            "other",
            "---\nname: other\ndescription: o\n---\nx",
        );
        install_file(home.path(), "other", "references/secret.md", b"other's");
        let skills = skills(home.path());

        let read = skills.read_file("release", "references/api.md").unwrap();
        assert_eq!(
            read,
            json!({"name":"release","file":"references/api.md","content":"the api\n","truncated":false})
        );
        assert_eq!(
            skills.read_file("release", "scripts/run.sh").unwrap()["content"],
            json!("echo hi\n")
        );
        for file in [
            "../other/references/secret.md",
            "references/../../other/references/secret.md",
            "references/../scripts/run.sh",
            "/etc/passwd",
            "C:\\x",
            "C:/x",
            "SKILL.md",
            "references",
            "references/",
            "references\\api.md",
            "references//api.md",
            "./references/api.md",
            "references/API.md",
            "references/api.md ",
            "references/missing.md",
            "",
        ] {
            assert_eq!(
                skills.read_file("release", file).unwrap_err(),
                no_such_file(),
                "{file}"
            );
        }
        // The name is checked as `read` checks it.
        assert_eq!(
            skills
                .read_file("../release", "references/api.md")
                .unwrap_err(),
            not_listed()
        );
        assert_eq!(
            skills
                .read_file("missing", "references/api.md")
                .unwrap_err(),
            not_listed()
        );
        skills.set_enabled("release", false).unwrap();
        assert_eq!(
            skills
                .read_file("release", "references/api.md")
                .unwrap_err(),
            not_listed()
        );
    }

    #[test]
    fn a_big_file_is_cut_at_128_kib_and_a_binary_one_is_not_text() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        install_file(
            home.path(),
            "release",
            "references/big.md",
            &vec![b'a'; 200 * 1024],
        );
        // A two-byte character straddles the limit: the cut must not make the file "binary".
        let mut straddle = vec![b'a'; MAX_BUNDLE_FILE - 1];
        straddle.extend_from_slice("é".as_bytes());
        straddle.extend_from_slice(b"tail");
        install_file(home.path(), "release", "references/straddle.md", &straddle);
        install_file(
            home.path(),
            "release",
            "references/exact.md",
            &vec![b'b'; MAX_BUNDLE_FILE],
        );
        install_file(
            home.path(),
            "release",
            "scripts/blob.bin",
            &[0xff, 0xfe, 0x00],
        );
        let skills = skills(home.path());

        let big = skills.read_file("release", "references/big.md").unwrap();
        assert_eq!(big["content"].as_str().unwrap().len(), MAX_BUNDLE_FILE);
        assert_eq!(big["truncated"], json!(true));
        let straddle = skills
            .read_file("release", "references/straddle.md")
            .unwrap();
        assert_eq!(
            straddle["content"].as_str().unwrap().len(),
            MAX_BUNDLE_FILE - 1
        );
        assert_eq!(straddle["truncated"], json!(true));
        let exact = skills.read_file("release", "references/exact.md").unwrap();
        assert_eq!(exact["truncated"], json!(false));
        assert_eq!(
            skills.read_file("release", "scripts/blob.bin").unwrap_err(),
            "That file is not text"
        );
    }

    #[test]
    fn the_claude_copy_has_the_three_keys_the_files_and_never_allowed_tools() {
        let home = tempfile::tempdir().unwrap();
        install(
            home.path(),
            "release",
            &skill_text(
                "disable-model-invocation: true\nargument-hint: \"<version> [notes]\"\nallowed-tools: Bash(*)\nhooks: {}\n",
            ),
        );
        install_file(home.path(), "release", "references/api.md", b"api");
        install_file(home.path(), "release", "references/sub/more.md", b"more");
        install_file(home.path(), "release", "scripts/run.sh", b"echo hi\n");
        install_file(
            home.path(),
            "release",
            "scripts/big.sh",
            &vec![b'x'; MAX_BUNDLE_FILE + 1],
        );
        let skills = skills(home.path());
        let root = skills.claude_plugin_dir().unwrap();
        let folder = root.join("skills").join("release");
        assert_eq!(
            std::fs::read_to_string(folder.join(FILE_NAME)).unwrap(),
            "---\nname: release\ndescription: \"Tag and publish a release\"\ndisable-model-invocation: true\nargument-hint: \"<version> [notes]\"\n---\n\nRun the checks first.\n"
        );
        assert!(!std::fs::read_to_string(folder.join(FILE_NAME))
            .unwrap()
            .contains("allowed-tools"));
        assert_eq!(
            std::fs::read(folder.join("references/api.md")).unwrap(),
            b"api"
        );
        assert_eq!(
            std::fs::read(folder.join("references/sub/more.md")).unwrap(),
            b"more"
        );
        assert_eq!(
            std::fs::read(folder.join("scripts/run.sh")).unwrap(),
            b"echo hi\n"
        );
        // Over the limit: left out whole, never half a script.
        assert!(!folder.join("scripts/big.sh").exists());
    }

    #[test]
    fn a_file_gone_from_the_source_leaves_the_copy_and_an_unchanged_call_writes_nothing() {
        let home = tempfile::tempdir().unwrap();
        install(home.path(), "release", SKILL);
        install_file(home.path(), "release", "references/a.md", b"a");
        install_file(home.path(), "release", "references/sub/b.md", b"b");
        install_file(home.path(), "release", "scripts/c.sh", b"c");
        let skills = skills(home.path());
        let root = skills.claude_plugin_dir().unwrap();
        let folder = root.join("skills/release");

        // Make every copied file look old, so any rewrite would show.
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let copied = [
            folder.join(FILE_NAME),
            folder.join("references/a.md"),
            folder.join("references/sub/b.md"),
            folder.join("scripts/c.sh"),
            root.join(".claude-plugin/plugin.json"),
        ];
        for path in &copied {
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        skills.claude_plugin_dir().unwrap();
        for path in &copied {
            assert_eq!(
                std::fs::metadata(path).unwrap().modified().unwrap(),
                old,
                "{path:?}"
            );
        }

        // A file, then a whole folder, disappear from the source.
        let source = home.path().join(".ai-bridge/skills/release");
        std::fs::remove_file(source.join("references/sub/b.md")).unwrap();
        std::fs::remove_dir_all(source.join("scripts")).unwrap();
        skills.claude_plugin_dir().unwrap();
        assert!(folder.join("references/a.md").is_file());
        assert!(!folder.join("references/sub").exists());
        assert!(!folder.join("scripts").exists());

        // A changed file is rewritten.
        install_file(home.path(), "release", "references/a.md", b"changed");
        skills.claude_plugin_dir().unwrap();
        assert_eq!(
            std::fs::read(folder.join("references/a.md")).unwrap(),
            b"changed"
        );
    }

    #[test]
    fn a_description_over_the_limit_is_not_readable_by_name_either() {
        let home = tempfile::tempdir().unwrap();
        let long = "d".repeat(MAX_DESCRIPTION + 1);
        install(
            home.path(),
            "release",
            &format!(
                "---
name: release
description: {long}
---
Body.
"
            ),
        );
        assert!(skills(home.path()).for_prompt().0.is_empty());
        assert!(skills(home.path()).read("release").is_err());
    }

    #[test]
    fn an_indented_name_or_description_does_not_replace_the_real_one() {
        let meta = metadata(
            "---
name: release
description: Tag it
metadata:
  name: other
  description: nested
---
Body
",
        )
        .unwrap();
        assert_eq!(meta.name, "release");
        assert_eq!(meta.description, "Tag it");
    }
}
