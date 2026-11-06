//! The skill editor: the app's only writer of `~/.ai-bridge/skills/`, and only on the user's action.
//!
//! A save of `SKILL.md` changes the keys the editor owns (`name`, `description`,
//! `disable-model-invocation`, `user-invocable`, `argument-hint`, `allowed-tools`) and the body, and
//! keeps every other frontmatter line and comment in place and in order, with the file's own line
//! endings; a new file has `\n`. The loader reads the exact bytes before anything is written: as the
//! list reads it (the first 8 KiB) and as `read_skill` reads it, and both must agree with the
//! editor's fields. A `SKILL.md` that changed on disk since the editor read it is never overwritten.
//!
//! A skill's own files live under `references/` and `scripts/` with the loader's limits (plain
//! names, 4 folders deep, 64 files, 128 KiB each). No write follows a link: every part of a path is
//! looked at without following it, and a link anywhere refuses the write. Only UTF-8 text files are
//! read or replaced through the app; any file can be deleted or renamed. The app never runs a script.
//!
//! The app's skills and a plugin's are read-only here; "Customize" is a create under the same name.

use super::{
    bundle_name_ok, bundle_path_ok, folder_problem, metadata, parse_inline_tools, text_of,
    user_bundle, without_frontmatter, Installed, SkillMeta, Skills, Source, BUNDLE_ROOTS,
    FILE_NAME, MAX_ALLOWED_TOOL, MAX_ALLOWED_TOOLS, MAX_ARGUMENT_HINT, MAX_BUNDLE_DEPTH,
    MAX_BUNDLE_ENTRIES, MAX_BUNDLE_FILE, MAX_BUNDLE_FILES, MAX_DESCRIPTION, MAX_SKILL_FILE,
    MAX_SKILL_HEADER,
};
use crate::native::frontmatter::{self, field_error, Edit};
use crate::native::user_files::{self, is_link};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// `SKILL.md` is read this far to show it and to check a save against it.
const MAX_RAW: usize = 4 * MAX_SKILL_FILE;

/// The fields of the editor's form.
#[derive(Clone, Debug)]
pub struct Fields {
    pub description: String,
    pub instructions: String,
    pub model_invocable: bool,
    pub user_invocable: bool,
    pub argument_hint: Option<String>,
    pub allowed_tools: Vec<String>,
}

/// What a save writes: the form's fields, or the exact text of the editor's text mode.
#[derive(Clone, Debug)]
pub enum Content {
    Fields(Fields),
    Raw(String),
}

/// The save request's content: `raw` in text mode, else the form's fields.
pub fn content(payload: &Value) -> Result<Content, String> {
    if let Some(raw) = payload.get("raw").filter(|raw| !raw.is_null()) {
        return raw
            .as_str()
            .map(|raw| Content::Raw(raw.to_owned()))
            .ok_or_else(|| "raw must be text.".to_owned());
    }
    let text = |key: &str| -> Result<String, String> {
        match payload.get(key) {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(text)) => Ok(text.clone()),
            Some(_) => Err(field_error(key, "It must be text.")),
        }
    };
    let flag = |key: &str| -> Result<bool, String> {
        match payload.get(key) {
            None | Some(Value::Null) => Ok(true),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => Err(field_error(key, "It must be true or false.")),
        }
    };
    let description =
        frontmatter::line_value("description", &text("description")?, MAX_DESCRIPTION)?;
    if description.is_empty() {
        return Err(field_error(
            "description",
            "Say what the skill is for: the agent reads it to decide when to open the skill.",
        ));
    }
    let instructions = frontmatter::normalized(&text("instructions")?);
    if instructions.is_empty() {
        return Err(field_error(
            "instructions",
            "The instructions cannot be empty.",
        ));
    }
    let model_invocable = flag("modelInvocable")?;
    let user_invocable = flag("userInvocable")?;
    if !model_invocable && !user_invocable {
        return Err(field_error(
            "invocation",
            "Neither you nor the agent could start this skill. Keep at least one way on.",
        ));
    }
    let hint = frontmatter::line_value("argumentHint", &text("argumentHint")?, MAX_ARGUMENT_HINT)?;
    let allowed_tools = match payload.get("allowedTools") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut tools = Vec::new();
            for item in items {
                let tool = item
                    .as_str()
                    .ok_or_else(|| field_error("allowedTools", "Each entry is text."))?;
                let tool = frontmatter::line_value("allowedTools", tool, MAX_ALLOWED_TOOL)?;
                if !tool.is_empty() && !tools.contains(&tool) {
                    tools.push(tool);
                }
            }
            if tools.len() > MAX_ALLOWED_TOOLS {
                return Err(field_error(
                    "allowedTools",
                    format!("A skill lists at most {MAX_ALLOWED_TOOLS} tools."),
                ));
            }
            tools
        }
        Some(_) => return Err(field_error("allowedTools", "It must be a list.")),
    };
    Ok(Content::Fields(Fields {
        description,
        instructions,
        model_invocable,
        user_invocable,
        argument_hint: (!hint.is_empty()).then_some(hint),
        allowed_tools,
    }))
}

/// The text of one of a skill's own files from an editor: UTF-8 within the loader's limit.
pub fn file_content(payload: &Value) -> Result<Option<String>, String> {
    match payload.get("content") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.len() > MAX_BUNDLE_FILE => Err(field_error(
            "content",
            format!("A file can be at most {} KiB.", MAX_BUNDLE_FILE / 1024),
        )),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(field_error("content", "It must be text.")),
    }
}

/// `allowed-tools` on one line: Claude Code's comma-separated text when plain YAML reads it as
/// written, else a YAML list with each entry quoted. Either way the loader must read it back.
fn allowed_tools_line(tools: &[String]) -> Result<String, String> {
    let joined = tools.join(", ");
    if frontmatter::scalar(&joined).as_deref() == Some(joined.as_str())
        && parse_inline_tools(&joined) == tools
    {
        return Ok(format!("allowed-tools: {joined}"));
    }
    let quoted = tools
        .iter()
        .map(|tool| {
            if !tool.contains('\'') {
                Some(format!("'{tool}'"))
            } else if !tool.contains('"') && !tool.contains('\\') {
                Some(format!("\"{tool}\""))
            } else {
                None
            }
        })
        .collect::<Option<Vec<_>>>();
    match quoted.map(|items| format!("[{}]", items.join(", "))) {
        Some(list) if parse_inline_tools(&list) == tools => Ok(format!("allowed-tools: {list}")),
        _ => Err(field_error(
            "allowedTools",
            "These entries cannot be written so that every reader reads them the same. Leave out quote characters and backslashes.",
        )),
    }
}

/// The `SKILL.md` the fields make for the skill `name`: from `existing` when there is one, changing
/// only what changed.
pub(crate) fn compose(
    existing: Option<&str>,
    name: &str,
    fields: &Fields,
) -> Result<String, String> {
    let split = existing.and_then(|text| frontmatter::split(text).map(|parts| (text, parts)));
    let previous = split.as_ref().and_then(|(text, _)| metadata(text));
    let previous = previous.as_ref();
    let unquotable = |field: &str| {
        field_error(
            field,
            "With both ' and \" (or a backslash) in it, it cannot be written so every reader reads the same text. Leave one of them out.",
        )
    };
    let keep = |changed: bool| !changed && previous.is_some();
    let name_edit = if keep(previous.is_some_and(|meta| meta.name != name)) {
        Edit::Keep
    } else {
        Edit::Set(vec![format!(
            "name: {}",
            frontmatter::scalar(name).ok_or_else(|| unquotable("name"))?
        )])
    };
    let description = if keep(previous.is_some_and(|meta| meta.description != fields.description)) {
        Edit::Keep
    } else {
        Edit::Set(vec![format!(
            "description: {}",
            frontmatter::scalar(&fields.description).ok_or_else(|| unquotable("description"))?
        )])
    };
    let model = if keep(previous.is_some_and(|meta| meta.model_invocable != fields.model_invocable))
    {
        Edit::Keep
    } else if fields.model_invocable {
        Edit::Remove
    } else {
        Edit::Set(vec!["disable-model-invocation: true".into()])
    };
    let user = if keep(previous.is_some_and(|meta| meta.user_invocable != fields.user_invocable)) {
        Edit::Keep
    } else if fields.user_invocable {
        Edit::Remove
    } else {
        Edit::Set(vec!["user-invocable: false".into()])
    };
    let hint = if keep(previous.is_some_and(|meta| meta.argument_hint != fields.argument_hint)) {
        Edit::Keep
    } else {
        match &fields.argument_hint {
            None => Edit::Remove,
            Some(hint) => Edit::Set(vec![format!(
                "argument-hint: {}",
                frontmatter::scalar(hint).ok_or_else(|| unquotable("argumentHint"))?
            )]),
        }
    };
    let tools = if keep(previous.is_some_and(|meta| meta.allowed_tools != fields.allowed_tools)) {
        Edit::Keep
    } else if fields.allowed_tools.is_empty() {
        Edit::Remove
    } else {
        Edit::Set(vec![allowed_tools_line(&fields.allowed_tools)?])
    };
    let edits = [
        ("name", name_edit),
        ("description", description),
        ("disable-model-invocation", model),
        ("user-invocable", user),
        ("argument-hint", hint),
        ("allowed-tools", tools),
    ];
    Ok(match split {
        Some((text, parts)) => {
            let eol = frontmatter::eol(text);
            let mut out = frontmatter::rewrite(&parts, &edits, eol, true);
            if frontmatter::normalized(without_frontmatter(text)) == fields.instructions {
                out.push_str(parts.body);
            } else {
                out.push_str(&frontmatter::body_text(&fields.instructions, eol));
            }
            out
        }
        None => frontmatter::new_file(
            &edits,
            &fields.instructions,
            existing.map_or("\n", frontmatter::eol),
        ),
    })
}

/// Why the loader would not load this `SKILL.md`, in words the editor shows.
fn why_not(text: &str) -> String {
    let reason = (|| {
        let first = text
            .trim_start_matches('\u{feff}')
            .lines()
            .next()
            .unwrap_or("");
        if first.trim_end() != "---" {
            return "it must start with a --- line that opens the frontmatter".to_owned();
        }
        let (mut name, mut description) = (false, false);
        for line in text.lines().skip(1) {
            if line.trim_end() == "---" {
                break;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            if key.starts_with(char::is_whitespace) {
                continue;
            }
            let value = value.trim().trim_matches(['"', '\'']);
            match key.trim().to_ascii_lowercase().as_str() {
                "name" if !value.is_empty() => name = true,
                "description" if !value.is_empty() => description = true,
                "disable-model-invocation" | "user-invocable"
                    if !value.eq_ignore_ascii_case("true")
                        && !value.eq_ignore_ascii_case("false") =>
                {
                    return format!("{} must be true or false", key.trim());
                }
                "argument-hint"
                    if value.chars().count() > MAX_ARGUMENT_HINT
                        || value.chars().any(char::is_control) =>
                {
                    return format!(
                        "argument-hint is at most {MAX_ARGUMENT_HINT} characters on one line"
                    );
                }
                "allowed-tools" => {
                    return format!("allowed-tools lists at most {MAX_ALLOWED_TOOLS} entries of at most {MAX_ALLOWED_TOOL} characters");
                }
                _ => {}
            }
        }
        if !name {
            "it needs a name".to_owned()
        } else if !description {
            "it needs a description".to_owned()
        } else {
            "its frontmatter cannot be read".to_owned()
        }
    })();
    format!("The file would not load: {reason}.")
}

/// The skill the loader reads from exactly these bytes as `name`'s `SKILL.md`, or why it would not.
/// With `fields`, it must also read back as those fields.
fn check(name: &str, text: &str, fields: Option<&Fields>) -> Result<SkillMeta, String> {
    if text.len() > MAX_SKILL_FILE {
        return Err(field_error(
            "instructions",
            format!(
                "SKILL.md can be at most {} KiB; this one would be {} KiB.",
                MAX_SKILL_FILE / 1024,
                text.len().div_ceil(1024)
            ),
        ));
    }
    // The list and the prompt read only the first part of the file; `read_skill` reads all of it.
    let cut = text.len() > MAX_SKILL_HEADER;
    let header = text_of(
        text.as_bytes()[..text.len().min(MAX_SKILL_HEADER)].to_vec(),
        cut,
    )
    .unwrap_or_default();
    let late = || {
        format!(
            "The file would not load: its frontmatter must end within the first {} KiB.",
            MAX_SKILL_HEADER / 1024
        )
    };
    let whole = metadata(text);
    let listed = metadata(&header).ok_or_else(|| match &whole {
        Some(_) => late(),
        None => why_not(text),
    })?;
    if whole.as_ref() != Some(&listed) {
        return Err(late());
    }
    if listed.name != name {
        return Err(field_error(
            "name",
            format!("The frontmatter's name must be the folder's name, {name}."),
        ));
    }
    if listed.description.chars().count() > MAX_DESCRIPTION {
        return Err(field_error(
            "description",
            format!("It can be at most {MAX_DESCRIPTION} characters."),
        ));
    }
    if !listed.model_invocable && !listed.user_invocable {
        return Err(field_error(
            "invocation",
            "Neither you nor the agent could start this skill. Keep at least one way on.",
        ));
    }
    if let Some(fields) = fields {
        let differs = |field: &str| {
            Err(field_error(
                field,
                "It would not read back as written, so nothing was saved.",
            ))
        };
        if listed.description != fields.description {
            return differs("description");
        }
        if listed.model_invocable != fields.model_invocable
            || listed.user_invocable != fields.user_invocable
        {
            return differs("invocation");
        }
        if listed.argument_hint != fields.argument_hint {
            return differs("argumentHint");
        }
        if listed.allowed_tools != fields.allowed_tools {
            return differs("allowedTools");
        }
        if frontmatter::normalized(without_frontmatter(text)) != fields.instructions {
            return differs("instructions");
        }
    }
    Ok(listed)
}

fn name_error(name: &str) -> Option<String> {
    folder_problem(name).then(|| {
        field_error(
            "name",
            "A name has 1 to 64 letters, digits, - and _, and does not start with a dot.",
        )
    })
}

fn path_error() -> String {
    field_error(
        "path",
        format!("A file is under references/ or scripts/, at most {MAX_BUNDLE_DEPTH} folders below it, with names of letters, digits, ., - and _ that do not start with a dot."),
    )
}

/// The bytes of a file in a skill folder: never through a link, at most `limit`, and whether there
/// was more.
fn read_raw(path: &Path, limit: usize) -> Result<(Vec<u8>, bool), String> {
    user_files::read_bounded_bytes(path, limit).map_err(|reason| match reason.as_str() {
        "symlink" => "That file is a link, which the app does not follow or write.".to_owned(),
        _ => "That file could not be read.".to_owned(),
    })
}

/// `relative` below `dir`, looked at one part at a time without following anything: a link at any
/// part refuses it. With `create`, missing folders are made one at a time. The last part may be
/// missing; it must not be a folder.
fn walk(dir: &Path, relative: &str, create: bool) -> Result<PathBuf, String> {
    let link =
        || "A part of that path is a link, which the app does not follow or write.".to_owned();
    match std::fs::symlink_metadata(dir) {
        Ok(kind) if is_link(&kind) => return Err(link()),
        Ok(kind) if kind.is_dir() => {}
        _ => return Err("The skill's folder is not there.".into()),
    }
    let parts = relative.split('/').collect::<Vec<_>>();
    let mut path = dir.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        let last = index + 1 == parts.len();
        match std::fs::symlink_metadata(&path) {
            Ok(kind) if is_link(&kind) => return Err(link()),
            Ok(kind) if last && kind.is_dir() => {
                return Err(field_error("path", "That is a folder, not a file."))
            }
            Ok(kind) if !last && !kind.is_dir() => {
                return Err(field_error(
                    "path",
                    format!("{part} is a file, not a folder."),
                ))
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if !last {
                    if !create {
                        return Err("That skill has no such file".into());
                    }
                    std::fs::create_dir(&path)
                        .map_err(|_| "A folder for the file could not be made.".to_owned())?;
                }
            }
            Err(_) => return Err("That file could not be read.".into()),
        }
    }
    Ok(path)
}

/// Remove the folders above `relative` that a delete or a move left empty, up to the skill's folder.
fn prune(dir: &Path, relative: &str) {
    let mut parts = relative.split('/').collect::<Vec<_>>();
    parts.pop();
    while !parts.is_empty() {
        let folder = parts
            .iter()
            .fold(dir.to_path_buf(), |path, part| path.join(part));
        if std::fs::symlink_metadata(&folder).is_ok_and(|kind| is_link(&kind))
            || std::fs::remove_dir(&folder).is_err()
        {
            return;
        }
        parts.pop();
    }
}

/// One file of a skill as the editor lists it: whether it is UTF-8 text the app can show and edit,
/// and the SHA-256 a delete or a move sends back (none for a file over the limit).
fn listed_file(path: &str, bytes: u64, content: Option<&[u8]>) -> Value {
    let too_large = bytes > MAX_BUNDLE_FILE as u64;
    let content = content.filter(|_| !too_large);
    let text = content.is_some_and(|content| std::str::from_utf8(content).is_ok());
    json!({
        "path": path,
        "bytes": bytes,
        "text": text,
        "tooLarge": too_large,
        "sha256": content.map(frontmatter::digest),
    })
}

impl Skills {
    /// The user's skill folder called `name` in any case: a Windows folder does not tell `A` from
    /// `a`, so neither may a check that a name is free.
    fn user_folder_named(&self, name: &str) -> Option<String> {
        std::fs::read_dir(&self.dir)
            .ok()?
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .find(|folder| folder.eq_ignore_ascii_case(name))
    }

    /// The user's own folder of this exact name, as a real folder (not a link).
    fn own_folder(&self, name: &str) -> Result<PathBuf, String> {
        if folder_problem(name) || self.user_folder_named(name).as_deref() != Some(name) {
            return Err(self.not_editable(name));
        }
        let dir = self.dir.join(name);
        match std::fs::symlink_metadata(&dir) {
            Ok(kind) if is_link(&kind) => {
                Err("This skill's folder is a link, which the app does not follow or write.".into())
            }
            Ok(kind) if kind.is_dir() => Ok(dir),
            _ => Err("This skill is not a folder.".into()),
        }
    }

    fn not_editable(&self, name: &str) -> String {
        match self
            .installed()
            .into_iter()
            .find(|skill| skill.name == name)
            .map(|skill| skill.source)
        {
            Some(Source::App) => "This skill comes with the app and cannot be changed here. Customize makes your own copy under the same name.".to_owned(),
            Some(Source::Plugin { plugin, .. }) => format!("This skill comes from the plugin {plugin} and cannot be changed here. Duplicate it to make your own."),
            _ => "Unknown skill".to_owned(),
        }
    }

    /// The skill a user folder of this name hides: the app's or a plugin's.
    fn hidden(&self, name: &str) -> Value {
        if self.bundled.iter().any(|(bundled, _)| *bundled == name) {
            return json!({"source": "app"});
        }
        match self
            .plugin_skills()
            .into_iter()
            .find(|skill| skill.name == name)
        {
            Some(skill) => json!({"source": "plugin", "plugin": skill.plugin}),
            None => Value::Null,
        }
    }

    /// One skill for the editor: its fields, the exact `SKILL.md` and its SHA-256, where it comes
    /// from, its problem, and its own files with whether each is text the app can edit.
    pub fn detail(&self, name: &str) -> Result<Value, String> {
        let Installed {
            name,
            problem,
            meta,
            source,
            description,
            ..
        } = self
            .installed()
            .into_iter()
            .find(|skill| skill.name == name)
            .ok_or("Unknown skill")?;
        let enabled = problem.is_none() && self.disabled().is_ok_and(|off| !off.contains(&name));
        let mut answer = json!({
            "name": name,
            "source": source.id(),
            "plugin": source.plugin(),
            "editable": matches!(source, Source::User(_)),
            "path": null,
            "description": description,
            "modelInvocable": meta.model_invocable,
            "userInvocable": meta.user_invocable,
            "argumentHint": meta.argument_hint,
            "allowedTools": meta.allowed_tools,
            "problem": problem,
            "enabled": enabled,
            "replaces": null,
            "files": [],
            "limits": {
                "files": MAX_BUNDLE_FILES,
                "depth": MAX_BUNDLE_DEPTH,
                "fileBytes": MAX_BUNDLE_FILE,
                "skillBytes": MAX_SKILL_FILE,
            },
        });
        let text = match &source {
            Source::User(dir) => {
                answer["path"] = json!(dir);
                answer["replaces"] = self.hidden(&name);
                let folder = std::fs::symlink_metadata(dir)
                    .is_ok_and(|kind| !is_link(&kind) && kind.is_dir());
                if folder {
                    let bundle = user_bundle(dir);
                    answer["files"] = json!(bundle
                        .files
                        .iter()
                        .map(|(path, bytes)| {
                            let content = read_raw(&dir.join(path), MAX_BUNDLE_FILE)
                                .ok()
                                .filter(|(_, more)| !more)
                                .map(|(content, _)| content);
                            listed_file(path, *bytes, content.as_deref())
                        })
                        .collect::<Vec<_>>());
                    if bundle.truncated {
                        answer["filesTruncated"] = json!(true);
                    }
                    if bundle.links > 0 {
                        answer["linksSkipped"] = json!(bundle.links);
                    }
                }
                match read_raw(&dir.join(FILE_NAME), MAX_RAW) {
                    Ok((bytes, false)) if folder => {
                        answer["sha256"] = json!(frontmatter::digest(&bytes));
                        String::from_utf8(bytes).ok()
                    }
                    _ => None,
                }
            }
            Source::App => self
                .bundled
                .iter()
                .find(|(bundled, _)| *bundled == name)
                .map(|(_, text)| (*text).to_owned()),
            Source::Plugin { plugin, .. } => self
                .plugin_skills()
                .into_iter()
                .find(|skill| skill.name == name && skill.plugin == *plugin)
                .map(|skill| {
                    answer["files"] = json!(skill
                        .files
                        .iter()
                        .map(|(path, bytes)| listed_file(path, bytes.len() as u64, Some(bytes)))
                        .collect::<Vec<_>>());
                    if skill.files_truncated {
                        answer["filesTruncated"] = json!(true);
                    }
                    skill.text
                }),
        };
        if answer.get("sha256").is_none() {
            answer["sha256"] = json!(text
                .as_deref()
                .filter(|_| !matches!(source, Source::User(_)))
                .map(|text| frontmatter::digest(text.as_bytes())));
        }
        answer["instructions"] = json!(text.as_deref().map(without_frontmatter).unwrap_or(""));
        answer["text"] = json!(text);
        Ok(answer)
    }

    fn saved(&self, name: &str) -> Result<Value, String> {
        Ok(json!({
            "skill": self.detail(name)?,
            "skills": self.list(),
            "replaces": self.hidden(name),
        }))
    }

    /// A new skill folder of the user's with its `SKILL.md`. A name the user already has is refused;
    /// the name of the app's or a plugin's skill is not, and `replaces` says which one it replaces.
    pub fn create(&self, name: &str, content: Content) -> Result<Value, String> {
        if let Some(error) = name_error(name) {
            return Err(error);
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if self.user_folder_named(name).is_some() {
            return Err(field_error(
                "name",
                format!("You already have a skill named \"{name}\"."),
            ));
        }
        let (text, fields) = match content {
            Content::Fields(fields) => (compose(None, name, &fields)?, Some(fields)),
            Content::Raw(text) => (text, None),
        };
        check(name, &text, fields.as_ref())?;
        let dir = self.dir.join(name);
        let failed = || "The skill could not be saved.".to_owned();
        std::fs::create_dir_all(&self.dir).map_err(|_| failed())?;
        std::fs::create_dir(&dir).map_err(|_| failed())?;
        if user_files::write_atomic(&dir.join(FILE_NAME), text.as_bytes()).is_err() {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(failed());
        }
        self.saved(name)
    }

    /// The editor's save of a `SKILL.md` of the user's, and the folder's rename when `new_name`
    /// differs (refused when that name is taken). `base` is the SHA-256 of the bytes it loaded.
    pub fn update(
        &self,
        name: &str,
        new_name: Option<&str>,
        base: &str,
        content: Content,
    ) -> Result<Value, String> {
        let target = new_name.filter(|new| *new != name).unwrap_or(name);
        if let Some(error) = name_error(target) {
            return Err(error);
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let dir = self.own_folder(name)?;
        let file = dir.join(FILE_NAME);
        let before = match read_raw(&file, MAX_RAW) {
            Ok((bytes, false)) if frontmatter::digest(&bytes) == base => bytes,
            _ => return Err(frontmatter::stale("skill's SKILL.md")),
        };
        let existing = String::from_utf8(before.clone()).ok();
        let (text, fields) = match content {
            Content::Fields(fields) => {
                (compose(existing.as_deref(), target, &fields)?, Some(fields))
            }
            Content::Raw(text) => (text, None),
        };
        check(target, &text, fields.as_ref())?;
        let failed = || "The skill could not be saved.".to_owned();
        if target == name {
            user_files::write_atomic(&file, text.as_bytes()).map_err(|_| failed())?;
            return self.saved(name);
        }
        // A Windows folder holds `A` and `a` as one: such a rename is a rename in place.
        if !name.eq_ignore_ascii_case(target) && self.user_folder_named(target).is_some() {
            return Err(field_error(
                "name",
                format!("You already have a skill named \"{target}\"."),
            ));
        }
        let renamed = self.dir.join(target);
        let not_renamed =
            |what: &str| format!("The skill could not be renamed ({what}); nothing changed.");
        std::fs::rename(&dir, &renamed).map_err(|_| not_renamed("the folder is in use"))?;
        if user_files::write_atomic(&renamed.join(FILE_NAME), text.as_bytes()).is_err() {
            let _ = std::fs::rename(&renamed, &dir);
            return Err(not_renamed("SKILL.md could not be written"));
        }
        if self.carry_choice(name, target).is_err() {
            let _ = user_files::write_atomic(&renamed.join(FILE_NAME), &before);
            let _ = std::fs::rename(&renamed, &dir);
            return Err(not_renamed("the on/off choice could not be saved"));
        }
        let mut answer = self.saved(target)?;
        answer["renamed"] = json!({"from": name, "to": target});
        Ok(answer)
    }

    /// A renamed skill the user had turned off stays off under its new name. Nothing changes when
    /// it was on, or when the choice file cannot be read (it is never rewritten from a broken read).
    fn carry_choice(&self, old: &str, new: &str) -> Result<(), String> {
        let (Ok(mut disabled), Some(state)) = (self.disabled(), self.state.clone()) else {
            return Ok(());
        };
        if !disabled.remove(old) {
            return Ok(());
        }
        disabled.insert(new.to_owned());
        let mut names = disabled.into_iter().collect::<Vec<_>>();
        names.sort();
        self.write_disabled(&state, &names)
    }

    /// Delete one skill folder of the user's, with every file in it. When the folder was the user's
    /// copy of the app's or a plugin's skill, `restored` names the one that is back.
    pub fn delete(&self, name: &str, base: Option<&str>) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let dir = self
            .own_folder(name)
            .map_err(|error| match error.as_str() {
                "Unknown skill" => error,
                _ if error.starts_with("This skill comes") => {
                    "Only your own skills can be deleted. Turn this one off instead.".to_owned()
                }
                _ => error,
            })?;
        if let Some(base) = base {
            match read_raw(&dir.join(FILE_NAME), MAX_RAW) {
                Ok((bytes, false)) if frontmatter::digest(&bytes) == base => {}
                _ => return Err(frontmatter::stale("skill's SKILL.md")),
            }
        }
        std::fs::remove_dir_all(&dir).map_err(|_| "The skill could not be deleted.".to_owned())?;
        Ok(json!({"skills": self.list(), "restored": self.hidden(name)}))
    }

    /// A skill folder the user picked (for example a Claude Code skill), copied in under the name
    /// its `SKILL.md` gives: `SKILL.md`, and the files under `references/` and `scripts/` within the
    /// loader's limits. A link anywhere in those refuses the import; a file the loader would not
    /// offer is left out and named in `skipped`.
    pub fn import(&self, source: &Path) -> Result<Value, String> {
        match std::fs::symlink_metadata(source) {
            Ok(kind) if is_link(&kind) => {
                return Err("The folder is a link, which the app does not follow.".into())
            }
            Ok(kind) if kind.is_dir() => {}
            _ => return Err("That is not a folder.".into()),
        }
        let text = match user_files::read_bounded(&source.join(FILE_NAME), MAX_SKILL_FILE) {
            Ok((text, false)) => text,
            Ok((_, true)) => {
                return Err(format!(
                    "Its SKILL.md is larger than {} KiB.",
                    MAX_SKILL_FILE / 1024
                ))
            }
            Err(reason) if reason == "symlink" => {
                return Err("Its SKILL.md is a link, which the app does not follow.".into())
            }
            Err(reason) if reason == "not_utf8" => {
                return Err("Its SKILL.md is not UTF-8 text.".into())
            }
            Err(_) => return Err("The folder has no SKILL.md.".into()),
        };
        let name = metadata(&text)
            .map(|meta| meta.name)
            .ok_or_else(|| why_not(&text))?;
        if folder_problem(&name) {
            return Err(format!("The skill's name \"{name}\" is not usable as a folder name: 1 to 64 letters, digits, - and _."));
        }
        check(&name, &text, None).map_err(|error| {
            error
                .split_once("] ")
                .filter(|_| error.starts_with("[field "))
                .map_or(error.clone(), |(_, message)| message.to_owned())
        })?;
        let (files, mut skipped) = import_files(source)?;
        let mut entries = std::fs::read_dir(source)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .take(MAX_BUNDLE_ENTRIES)
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                    .filter(|entry| entry != FILE_NAME && !BUNDLE_ROOTS.contains(&entry.as_str()))
                    .map(|entry| json!({"path": entry, "reason": "not_copied"}))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        entries.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        skipped.extend(entries);
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if self.user_folder_named(&name).is_some() {
            return Err(format!("You already have a skill named \"{name}\"."));
        }
        let data_dir = self
            .dir
            .parent()
            .ok_or("The skills folder has no data folder.")?;
        let staging = data_dir.join(format!(".skill-import-{}", uuid::Uuid::new_v4()));
        let built = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            std::fs::create_dir(&staging)?;
            user_files::write_atomic(&staging.join(FILE_NAME), text.as_bytes())?;
            for (relative, bytes) in &files {
                let target = staging.join(relative);
                if let Some(folder) = target.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                user_files::write_atomic(&target, bytes)?;
            }
            std::fs::rename(&staging, self.dir.join(&name))
        })();
        if built.is_err() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("The skill could not be copied in.".into());
        }
        let mut answer = self.saved(&name)?;
        answer["status"] = json!("ok");
        answer["skipped"] = json!(skipped);
        Ok(answer)
    }

    /// One of a skill's own files, as text the editor can show: the user's or a plugin's.
    pub fn get_file(&self, name: &str, relative: &str) -> Result<Value, String> {
        if !bundle_path_ok(relative) {
            return Err(path_error());
        }
        let bytes = match self
            .installed()
            .into_iter()
            .find(|skill| skill.name == name)
            .map(|skill| skill.source)
        {
            Some(Source::User(_)) => {
                let path = walk(&self.own_folder(name)?, relative, false)?;
                match read_raw(&path, MAX_BUNDLE_FILE)? {
                    (_, true) => {
                        return Err(format!(
                            "That file is larger than {} KiB, so the app does not open it.",
                            MAX_BUNDLE_FILE / 1024
                        ))
                    }
                    (bytes, false) => bytes,
                }
            }
            Some(Source::Plugin { plugin, .. }) => self
                .plugin_skills()
                .into_iter()
                .find(|skill| skill.name == name && skill.plugin == plugin)
                .and_then(|skill| skill.files.get(relative).cloned())
                .ok_or("That skill has no such file")?,
            Some(Source::App) => return Err("That skill has no such file".into()),
            None => return Err("Unknown skill".into()),
        };
        let sha256 = frontmatter::digest(&bytes);
        let size = bytes.len();
        let content = String::from_utf8(bytes)
            .map_err(|_| "That file is not text, so the app does not open it.".to_owned())?;
        Ok(
            json!({"name": name, "path": relative, "content": content, "sha256": sha256, "bytes": size}),
        )
    }

    /// Create or replace one text file of a skill of the user's, or move a file (`new_path`), with
    /// new text when `content` is given. Replacing or moving a file needs `base`, the SHA-256 of the
    /// bytes the editor loaded; creating one needs none.
    pub fn update_file(
        &self,
        name: &str,
        relative: &str,
        new_path: Option<&str>,
        content: Option<String>,
        base: Option<&str>,
    ) -> Result<Value, String> {
        let target = new_path.filter(|new| *new != relative).unwrap_or(relative);
        if !bundle_path_ok(relative) || !bundle_path_ok(target) {
            return Err(path_error());
        }
        if content.is_none() && target == relative {
            return Err("Nothing to save: send the text, a new path, or both.".into());
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let dir = self.own_folder(name)?;
        let current = walk(&dir, relative, false);
        let exists = match &current {
            Ok(path) => std::fs::symlink_metadata(path).is_ok(),
            Err(error) if error == "That skill has no such file" => false,
            Err(error) => return Err(error.clone()),
        };
        let stale = || frontmatter::stale("file");
        let moving = target != relative;
        if exists {
            // Text is replaced only over the bytes the editor loaded. A move keeps the bytes, so its
            // `base` is checked when it is sent, like a delete's; a file over the limit has none.
            let path = current.as_ref().map_err(Clone::clone)?;
            match (read_raw(path, MAX_BUNDLE_FILE), base) {
                (Ok((bytes, false)), Some(base)) if frontmatter::digest(&bytes) == base => {}
                (Ok(_), None) if content.is_none() => {}
                _ => return Err(stale()),
            }
        } else if moving {
            return Err("That skill has no such file".into());
        } else if base.is_some() {
            return Err(stale());
        } else if user_bundle(&dir).files.len() >= MAX_BUNDLE_FILES {
            return Err(field_error(
                "path",
                format!("A skill has at most {MAX_BUNDLE_FILES} files."),
            ));
        }
        if moving
            && walk(&dir, target, false).is_ok_and(|path| std::fs::symlink_metadata(path).is_ok())
        {
            return Err(field_error("path", format!("{target} already exists.")));
        }
        let failed = || "The file could not be saved.".to_owned();
        let destination = walk(&dir, target, true)?;
        match (&content, moving) {
            (Some(text), _) => {
                user_files::write_atomic(&destination, text.as_bytes()).map_err(|_| failed())?;
                if moving {
                    let source = current.as_ref().map_err(Clone::clone)?;
                    if std::fs::remove_file(source).is_err() {
                        let _ = std::fs::remove_file(&destination);
                        prune(&dir, target);
                        return Err(failed());
                    }
                    prune(&dir, relative);
                }
            }
            (None, _) => {
                let source = current.as_ref().map_err(Clone::clone)?;
                if std::fs::rename(source, &destination).is_err() {
                    prune(&dir, target);
                    return Err(failed());
                }
                prune(&dir, relative);
            }
        }
        let sha256 = read_raw(&destination, MAX_BUNDLE_FILE)
            .ok()
            .filter(|(_, more)| !more)
            .map(|(bytes, _)| frontmatter::digest(&bytes));
        Ok(json!({"skill": self.detail(name)?, "file": {"path": target, "sha256": sha256}}))
    }

    /// Delete one file of a skill of the user's, and the folders it leaves empty.
    pub fn delete_file(
        &self,
        name: &str,
        relative: &str,
        base: Option<&str>,
    ) -> Result<Value, String> {
        if !bundle_path_ok(relative) {
            return Err(path_error());
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let dir = self.own_folder(name)?;
        let path = walk(&dir, relative, false)?;
        if std::fs::symlink_metadata(&path).is_err() {
            return Err("That skill has no such file".into());
        }
        if let Some(base) = base {
            match read_raw(&path, MAX_BUNDLE_FILE) {
                Ok((bytes, false)) if frontmatter::digest(&bytes) == base => {}
                _ => return Err(frontmatter::stale("file")),
            }
        }
        std::fs::remove_file(&path).map_err(|_| "The file could not be deleted.".to_owned())?;
        prune(&dir, relative);
        Ok(json!({"skill": self.detail(name)?}))
    }

    /// Files the user picked, copied into `folder` (`references`, `scripts` or a folder below one)
    /// of a skill of the user's. A file the loader would not offer, one that is there already, or
    /// one past the limit is left out and named in `skipped`.
    pub fn add_files(
        &self,
        name: &str,
        folder: &str,
        sources: &[PathBuf],
    ) -> Result<Value, String> {
        let folder = folder.trim_matches('/');
        if !bundle_path_ok(&format!("{folder}/x")) {
            return Err(path_error());
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let dir = self.own_folder(name)?;
        let mut count = user_bundle(&dir).files.len();
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        for source in sources {
            let file = source
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            let relative = format!("{folder}/{file}");
            let skip = |reason: &str| json!({"name": file, "reason": reason});
            if !bundle_name_ok(&file) {
                skipped.push(skip("name"));
                continue;
            }
            if count >= MAX_BUNDLE_FILES {
                skipped.push(skip("limit"));
                continue;
            }
            let bytes = match user_files::read_bounded_bytes(source, MAX_BUNDLE_FILE) {
                Ok((_, true)) => {
                    skipped.push(skip("too_large"));
                    continue;
                }
                Ok((bytes, false)) => bytes,
                Err(reason) if reason == "symlink" => {
                    skipped.push(skip("link"));
                    continue;
                }
                Err(_) => {
                    skipped.push(skip("unreadable"));
                    continue;
                }
            };
            let target = walk(&dir, &relative, true)?;
            if std::fs::symlink_metadata(&target).is_ok() {
                skipped.push(skip("exists"));
                continue;
            }
            user_files::write_atomic(&target, &bytes)
                .map_err(|_| "A file could not be copied in.".to_owned())?;
            count += 1;
            added.push(relative);
        }
        Ok(json!({"status": "ok", "added": added, "skipped": skipped, "skill": self.detail(name)?}))
    }
}

/// The files of a picked skill folder the import copies, with their bytes, and the ones it leaves
/// out with the reason. A link refuses the whole import.
#[allow(clippy::type_complexity)]
fn import_files(source: &Path) -> Result<(Vec<(String, Vec<u8>)>, Vec<Value>), String> {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let link = |path: &str| {
        format!("The folder holds a link ({path}), which the app does not copy or follow.")
    };
    for root in BUNDLE_ROOTS {
        let start = source.join(root);
        match std::fs::symlink_metadata(&start) {
            Err(_) => continue,
            Ok(kind) if is_link(&kind) => return Err(link(root)),
            Ok(kind) if !kind.is_dir() => {
                skipped.push(json!({"path": root, "reason": "not_copied"}));
                continue;
            }
            Ok(_) => {}
        }
        let mut pending = vec![(start, root.to_owned(), 0usize)];
        while let Some((folder, relative, depth)) = pending.pop() {
            let entries =
                std::fs::read_dir(&folder).map_err(|_| format!("{relative} could not be read."))?;
            let mut entries = entries
                .filter_map(Result::ok)
                .take(MAX_BUNDLE_ENTRIES)
                .map(|entry| {
                    (
                        entry.file_name().to_string_lossy().into_owned(),
                        entry.path(),
                    )
                })
                .collect::<Vec<_>>();
            entries.sort();
            for (name, path) in entries {
                let shown = format!("{relative}/{name}");
                let kind = std::fs::symlink_metadata(&path)
                    .map_err(|_| format!("{shown} could not be read."))?;
                if is_link(&kind) {
                    return Err(link(&shown));
                }
                if !bundle_name_ok(&name) {
                    skipped.push(json!({"path": shown, "reason": "name"}));
                } else if kind.is_dir() {
                    if depth + 1 < MAX_BUNDLE_DEPTH {
                        pending.push((path, shown, depth + 1));
                    } else {
                        skipped.push(json!({"path": shown, "reason": "depth"}));
                    }
                } else if kind.len() > MAX_BUNDLE_FILE as u64 {
                    skipped.push(json!({"path": shown, "reason": "too_large"}));
                } else if kind.is_file() {
                    if files.len() >= MAX_BUNDLE_FILES {
                        return Err(format!(
                            "The folder has more than {MAX_BUNDLE_FILES} files under references/ and scripts/."
                        ));
                    }
                    let (bytes, more) = read_raw(&path, MAX_BUNDLE_FILE)?;
                    if more {
                        skipped.push(json!({"path": shown, "reason": "too_large"}));
                    } else {
                        files.push((shown, bytes));
                    }
                }
            }
        }
    }
    Ok((files, skipped))
}

#[cfg(test)]
mod tests;
