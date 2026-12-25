//! The agent editor: the app's only writer of `~/.ai-bridge/agents/`, and only on the user's action.
//!
//! A save writes the same Markdown a person would. It changes the keys the editor owns
//! (`description`, `tools`, `read_only`, `model`, `color`, `icon`) and the body, and keeps every other
//! frontmatter line (Claude Code's `name`, anything else) and comment in place and in order,
//! with the file's own line endings; a new file has `\n`. Before anything is written the loader
//! itself reads the exact bytes, and a file that would not load, or would not read back as the
//! editor's fields, is refused with the reason. A file that changed on disk since the editor read it
//! is never overwritten: the editor sends the SHA-256 of the bytes it loaded. Writes are atomic.
//!
//! The app's agents and a plugin's are read-only here. "Customize" is a create under the same name,
//! which then replaces the app's agent (the user's file wins a name), and deleting that copy brings
//! the app's back. Renaming an agent renames it in every team template too, and a rename that cannot
//! finish leaves nothing half-done.

use super::{
    identity, model_name, name_problem, parse, tool_name, user_files, AgentFile, Agents, Listed,
    Source, MAX_AGENT_FILE, MAX_DESCRIPTION, MAX_MODEL, MAX_TOOLS,
};
use crate::native::frontmatter::{self, field_error, Edit};
use crate::native::teams::Teams;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A file is read this far to show it and to check a save against it; a longer one can only be
/// deleted from the app.
const MAX_RAW: usize = 4 * MAX_AGENT_FILE;

/// The fields of the editor's form.
#[derive(Clone, Debug)]
pub(crate) struct Fields {
    pub description: String,
    pub instructions: String,
    pub tools: Option<Vec<String>>,
    pub read_only: bool,
    /// The model a child running as this agent uses: `Some(None)` is the chat's own, and `None` is
    /// a save that did not say, which keeps what the file has.
    pub model: Option<Option<String>>,
    pub color: Option<&'static str>,
    pub icon: Option<&'static str>,
}

/// What a save writes: the form's fields, or the exact text of the editor's text mode (which is how
/// a broken file is fixed from the app).
#[derive(Clone, Debug)]
pub(crate) enum Content {
    Fields(Fields),
    Raw(String),
}

/// The save request's content: `raw` when the editor is in text mode, else the form's fields.
pub(crate) fn content(payload: &Value) -> Result<Content, String> {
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
    let description =
        frontmatter::line_value("description", &text("description")?, MAX_DESCRIPTION)?;
    if description.is_empty() {
        return Err(field_error(
            "description",
            "Say when to use this subagent: the model reads it to choose one.",
        ));
    }
    let instructions = frontmatter::normalized(&text("instructions")?);
    if instructions.is_empty() {
        return Err(field_error(
            "instructions",
            "The instructions cannot be empty.",
        ));
    }
    let tools = match payload.get("tools") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let mut tools = Vec::new();
            for item in items {
                let name = item
                    .as_str()
                    .map(str::trim)
                    .ok_or_else(|| field_error("tools", "Each tool is named by text."))?;
                let name = tool_name(name).ok_or_else(|| {
                    field_error(
                        "tools",
                        format!("\"{name}\" is not a tool name: 1 to 64 letters, digits, - and _."),
                    )
                })?;
                if !tools.contains(&name) {
                    tools.push(name);
                }
            }
            if tools.len() > MAX_TOOLS {
                return Err(field_error(
                    "tools",
                    format!("A subagent names at most {MAX_TOOLS} tools."),
                ));
            }
            Some(tools)
        }
        Some(_) => return Err(field_error("tools", "tools must be a list or null.")),
    };
    let read_only = match payload.get("readOnly") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(field_error("readOnly", "It must be true or false.")),
    };
    let model = match payload.get("model") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(model)) => {
            let model = frontmatter::line_value("model", model, MAX_MODEL)?;
            Some(model_name(&model).ok_or_else(|| {
                field_error(
                    "model",
                    format!("A model ID can be at most {MAX_MODEL} bytes."),
                )
            })?)
        }
        Some(_) => return Err(field_error("model", "It must be text or null.")),
    };
    Ok(Content::Fields(Fields {
        description,
        instructions,
        tools,
        read_only,
        model,
        color: identity::requested(payload.get("color"), "color")
            .map_err(|error| field_error("color", error))?,
        icon: identity::requested(payload.get("icon"), "icon")
            .map_err(|error| field_error("icon", error))?,
    }))
}

/// The file the fields make: from `existing` when there is one, changing only what changed.
pub(crate) fn compose(existing: Option<&str>, fields: &Fields) -> Result<String, String> {
    let previous = existing.and_then(|text| parse("agent", text));
    let previous = previous.as_ref();
    let description = frontmatter::scalar(&fields.description).ok_or_else(|| {
        field_error(
            "description",
            "With both ' and \" (or a backslash) in it, it cannot be written so every reader reads the same text. Leave one of them out.",
        )
    })?;
    let same = |changed: bool| !changed && previous.is_some();
    let description = if same(previous.is_some_and(|agent| agent.description != fields.description))
    {
        Edit::Keep
    } else {
        Edit::Set(vec![format!("description: {description}")])
    };
    let tools = if same(previous.is_some_and(|agent| agent.tools != fields.tools)) {
        Edit::Keep
    } else {
        match &fields.tools {
            None => Edit::Remove,
            Some(tools) => Edit::Set(vec![format!("tools: [{}]", tools.join(", "))]),
        }
    };
    let read_only = if same(previous.is_some_and(|agent| agent.read_only != fields.read_only)) {
        Edit::Keep
    } else if fields.read_only {
        Edit::Set(vec!["read_only: true".into()])
    } else {
        Edit::Remove
    };
    // `model: inherit` reads as no model, so a file that says so keeps its line.
    let model = match &fields.model {
        None => Edit::Keep,
        Some(model) if same(previous.is_some_and(|agent| agent.model != *model)) => Edit::Keep,
        Some(None) => Edit::Remove,
        Some(Some(model)) => {
            let model = frontmatter::scalar(model).ok_or_else(|| {
                field_error(
                    "model",
                    "With both ' and \" (or a backslash) in it, it cannot be written so every reader reads the same text.",
                )
            })?;
            Edit::Set(vec![format!("model: {model}")])
        }
    };
    let look = |old: Option<&str>, new: Option<&str>, key: &str| {
        if same(old != new) {
            Edit::Keep
        } else {
            match new {
                None => Edit::Remove,
                Some(value) => Edit::Set(vec![format!("{key}: {value}")]),
            }
        }
    };
    let color = look(
        previous.and_then(|agent| agent.color.as_deref()),
        fields.color,
        "color",
    );
    let icon = look(
        previous.and_then(|agent| agent.icon.as_deref()),
        fields.icon,
        "icon",
    );
    let edits = [
        ("description", description),
        ("tools", tools),
        ("read_only", read_only),
        ("model", model),
        ("color", color),
        ("icon", icon),
    ];
    // A file with CRLF line ends keeps them in what the loader reads; the editor sends LF.
    let keep_body = previous
        .is_some_and(|agent| frontmatter::normalized(&agent.instructions) == fields.instructions);
    Ok(
        match existing.and_then(|text| frontmatter::split(text).map(|parts| (text, parts))) {
            Some((text, parts)) => {
                let eol = frontmatter::eol(text);
                let mut out = frontmatter::rewrite(&parts, &edits, eol, false);
                if keep_body {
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
        },
    )
}

/// Why the loader would not load `text`, in words the editor shows.
fn why_not(text: &str) -> String {
    let reason = (|| {
        let Some(parts) = frontmatter::split(text) else {
            let opened = text
                .trim_start_matches('\u{feff}')
                .split_inclusive('\n')
                .next()
                .is_some_and(|line| line.trim_end() == "---");
            return if opened {
                "the frontmatter has no closing --- line".to_owned()
            } else {
                "it must start with a --- line that opens the frontmatter".to_owned()
            };
        };
        let mut description = None;
        for line in &parts.lines {
            let Some((key, value)) = line.trim_end().split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "read_only" if !matches!(value, "true" | "false") => {
                    return "read_only must be true or false".to_owned()
                }
                "model" if model_name(value).is_none() => {
                    return format!("the model ID is longer than {MAX_MODEL} bytes")
                }
                "description" if !value.trim_matches(['"', '\'']).is_empty() => {
                    description = Some(value.trim_matches(['"', '\'']).chars().count());
                }
                _ => {}
            }
        }
        match description {
            None => return "it needs a description".to_owned(),
            Some(length) if length > MAX_DESCRIPTION => {
                return format!("the description is longer than {MAX_DESCRIPTION} characters")
            }
            Some(_) => {}
        }
        if parts.body.trim().is_empty() {
            return "it needs instructions below the frontmatter".to_owned();
        }
        format!("each tool name has 1 to 64 letters, digits, - and _, and there are at most {MAX_TOOLS}")
    })();
    format!("The file would not load: {reason}.")
}

/// The agent the loader reads from exactly these bytes, or why it would not. With `fields`, it must
/// also read back as those fields.
fn check(name: &str, text: &str, fields: Option<&Fields>) -> Result<AgentFile, String> {
    if text.len() > MAX_AGENT_FILE {
        return Err(field_error(
            "instructions",
            format!(
                "A subagent file can be at most {} KiB; this one would be {} KiB.",
                MAX_AGENT_FILE / 1024,
                text.len().div_ceil(1024)
            ),
        ));
    }
    let agent = parse(name, text).ok_or_else(|| why_not(text))?;
    if let Some(fields) = fields {
        let differs = |field: &str| {
            Err(field_error(
                field,
                "It would not read back as written, so nothing was saved.",
            ))
        };
        if agent.description != fields.description {
            return differs("description");
        }
        if frontmatter::normalized(&agent.instructions) != fields.instructions {
            return differs("instructions");
        }
        if agent.tools != fields.tools {
            return differs("tools");
        }
        if agent.read_only != fields.read_only {
            return differs("readOnly");
        }
        if fields
            .model
            .as_ref()
            .is_some_and(|model| agent.model != *model)
        {
            return differs("model");
        }
        if agent.color.as_deref() != fields.color {
            return differs("color");
        }
        if agent.icon.as_deref() != fields.icon {
            return differs("icon");
        }
    }
    Ok(agent)
}

fn name_error(name: &str) -> Option<String> {
    name_problem(name).then(|| {
        field_error(
            "name",
            "A name has 1 to 64 letters, digits, - and _, and does not start with a dot.",
        )
    })
}

/// The bytes of a user file: never through a link, at most [`MAX_RAW`], and whether there was more.
fn read_raw(path: &Path) -> Result<(Vec<u8>, bool), String> {
    user_files::read_bounded_bytes(path, MAX_RAW).map_err(|reason| match reason.as_str() {
        "symlink" => {
            "This subagent's file is a link, which the app does not follow or write.".to_owned()
        }
        _ => "This subagent's file could not be read.".to_owned(),
    })
}

impl Agents {
    fn user_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.md"))
    }

    /// The name of the user's file called `name` in any case: a Windows folder does not tell `A.md`
    /// from `a.md`, so neither may a check that a name is free.
    fn user_file_named(&self, name: &str) -> Option<String> {
        std::fs::read_dir(&self.dir)
            .ok()?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension()? == "md").then_some(())?;
                path.file_stem()?.to_str().map(str::to_owned)
            })
            .find(|stem| stem.eq_ignore_ascii_case(name))
    }

    /// The agent a user file of this name hides: a plugin's or the app's.
    fn hidden(&self, name: &str) -> Value {
        if let Some(found) = self.dir.parent().and_then(|data_dir| {
            super::super::plugins::Plugins::at(data_dir)
                .plugin_agents()
                .into_iter()
                .find(|found| found.agent.name == name)
        }) {
            return json!({"source": "plugin", "plugin": found.plugin});
        }
        if self.bundled.iter().any(|(bundled, _)| *bundled == name) {
            return json!({"source": "app"});
        }
        Value::Null
    }

    fn not_editable(&self, name: &str) -> String {
        match self.listed().into_iter().find(|file| file.name == name) {
            Some(Listed {
                source: Source::App,
                ..
            }) => "This subagent comes with the app and cannot be changed here. Customize makes your own copy under the same name.".to_owned(),
            Some(Listed {
                source: Source::Plugin(plugin),
                ..
            }) => format!("This subagent comes from the plugin {plugin} and cannot be changed here. Duplicate it to make your own."),
            _ => "Unknown subagent".to_owned(),
        }
    }

    /// One agent for the editor: its fields, its exact text and that text's SHA-256, where it comes
    /// from, its problem, and the team templates that name it.
    pub fn detail(&self, name: &str, teams: &Teams) -> Result<Value, String> {
        let file = self
            .listed()
            .into_iter()
            .find(|file| file.name == name)
            .ok_or("Unknown subagent")?;
        let enabled = file.problem.is_none()
            && self
                .disabled()
                .is_ok_and(|disabled| !disabled.contains(name));
        let (text, sha256, path, replaces) = match &file.source {
            Source::User => {
                let path = self.user_path(name);
                let (text, sha256) = match read_raw(&path) {
                    Ok((bytes, false)) => (
                        String::from_utf8(bytes.clone()).ok(),
                        Some(frontmatter::digest(&bytes)),
                    ),
                    _ => (None, None),
                };
                (text, sha256, Some(path), self.hidden(name))
            }
            Source::Plugin(plugin) => {
                let text = self.dir.parent().and_then(|data_dir| {
                    super::super::plugins::Plugins::at(data_dir)
                        .plugin_agents()
                        .into_iter()
                        .find(|found| found.agent.name == name && found.plugin == *plugin)
                        .map(|found| found.text)
                });
                let sha256 = text
                    .as_deref()
                    .map(|text| frontmatter::digest(text.as_bytes()));
                (text, sha256, None, Value::Null)
            }
            Source::App => {
                let text = self
                    .bundled
                    .iter()
                    .find(|(bundled, _)| *bundled == name)
                    .map(|(_, text)| (*text).to_owned());
                let sha256 = text
                    .as_deref()
                    .map(|text| frontmatter::digest(text.as_bytes()));
                (text, sha256, None, Value::Null)
            }
        };
        let agent = file.agent.as_ref();
        Ok(json!({
            "name": file.name,
            "source": file.source.id(),
            "plugin": file.source.plugin(),
            "editable": file.source == Source::User,
            "path": path,
            "description": agent.map_or("", |agent| agent.description.as_str()),
            "instructions": agent.map_or("", |agent| agent.instructions.as_str()),
            "tools": agent.and_then(|agent| agent.tools.clone()),
            "readOnly": agent.is_some_and(|agent| agent.read_only),
            "model": agent.and_then(|agent| agent.model.clone()),
            "color": agent.and_then(|agent| agent.color.clone()),
            "icon": agent.and_then(|agent| agent.icon.clone()),
            "problem": file.problem,
            "enabled": enabled,
            "text": text,
            "sha256": sha256,
            "replaces": replaces,
            "teams": teams.naming(name),
        }))
    }

    fn saved(&self, name: &str, teams: &Teams) -> Result<Value, String> {
        Ok(json!({
            "agent": self.detail(name, teams)?,
            "agents": self.list(),
            "replaces": self.hidden(name),
        }))
    }

    /// A new file of the user's. A name the user already has is refused; the name of an app's or a
    /// plugin's agent is not, and the answer's `replaces` says which one the new file now replaces.
    pub(crate) fn create(
        &self,
        name: &str,
        content: Content,
        teams: &Teams,
    ) -> Result<Value, String> {
        if let Some(error) = name_error(name) {
            return Err(error);
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if self.user_file_named(name).is_some() {
            return Err(field_error(
                "name",
                format!("You already have a subagent named \"{name}\"."),
            ));
        }
        let (text, fields) = match content {
            Content::Fields(fields) => (compose(None, &fields)?, Some(fields)),
            Content::Raw(text) => (text, None),
        };
        check(name, &text, fields.as_ref())?;
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| user_files::write_atomic(&self.user_path(name), text.as_bytes()))
            .map_err(|_| "The subagent file could not be saved.".to_owned())?;
        self.saved(name, teams)
    }

    /// The editor's save of a file of the user's, and its rename when `new_name` differs. `base` is
    /// the SHA-256 of the bytes the editor loaded. Answers the saved agent, the list, and the team
    /// templates a rename changed (`teams`).
    pub(crate) fn update(
        &self,
        name: &str,
        new_name: Option<&str>,
        base: &str,
        content: Content,
        teams: &Teams,
    ) -> Result<Value, String> {
        let target = new_name.filter(|new| *new != name).unwrap_or(name);
        if let Some(error) = name_error(target) {
            return Err(error);
        }
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if self.user_file_named(name).as_deref() != Some(name) {
            return Err(self.not_editable(name));
        }
        let path = self.user_path(name);
        let (before, more) = read_raw(&path)?;
        if more || frontmatter::digest(&before) != base {
            return Err(frontmatter::stale("subagent's file"));
        }
        let existing = String::from_utf8(before.clone()).ok();
        let (text, fields) = match content {
            Content::Fields(fields) => (compose(existing.as_deref(), &fields)?, Some(fields)),
            Content::Raw(text) => (text, None),
        };
        check(target, &text, fields.as_ref())?;
        let failed = || "The subagent file could not be saved.".to_owned();
        if target == name {
            user_files::write_atomic(&path, text.as_bytes()).map_err(|_| failed())?;
            let mut answer = self.saved(name, teams)?;
            answer["teams"] = json!([]);
            return Ok(answer);
        }
        let renamed = self.rename(name, target, &path, &before, &text, teams)?;
        let mut answer = self.saved(target, teams)?;
        answer["renamed"] = json!({"from": name, "to": target});
        answer["teams"] = json!(renamed);
        Ok(answer)
    }

    /// Write the new file, rename the agent in the team templates and in the on/off choice, then
    /// remove the old file. Any step that fails undoes the ones before it.
    fn rename(
        &self,
        old: &str,
        new: &str,
        old_path: &Path,
        before: &[u8],
        text: &str,
        teams: &Teams,
    ) -> Result<Vec<Value>, String> {
        let failed =
            |what: &str| format!("The subagent could not be renamed ({what}); nothing changed.");
        let new_path = self.user_path(new);
        // A Windows folder holds `A.md` and `a.md` as one file: such a rename is a rename in place.
        let in_place = old.eq_ignore_ascii_case(new);
        if !in_place && self.user_file_named(new).is_some() {
            return Err(field_error(
                "name",
                format!("You already have a subagent named \"{new}\"."),
            ));
        }
        let undo_file = || {
            if in_place {
                let _ = std::fs::rename(&new_path, old_path);
                let _ = user_files::write_atomic(old_path, before);
            } else {
                let _ = std::fs::remove_file(&new_path);
            }
        };
        if in_place {
            user_files::write_atomic(old_path, text.as_bytes())
                .map_err(|_| failed("the file could not be written"))?;
            if std::fs::rename(old_path, &new_path).is_err() {
                let _ = user_files::write_atomic(old_path, before);
                return Err(failed("the file could not be renamed"));
            }
        } else {
            user_files::write_atomic(&new_path, text.as_bytes())
                .map_err(|_| failed("the new file could not be written"))?;
        }
        let renamed = match teams.rename_agent(old, new) {
            Ok(renamed) => renamed,
            Err(_) => {
                undo_file();
                return Err(failed("the team templates could not be saved"));
            }
        };
        let undo_teams = || {
            if let Some(renamed) = &renamed {
                let _ = teams.put_back(&renamed.before);
            }
        };
        let choice = match self.carry_choice(old, new) {
            Ok(choice) => choice,
            Err(_) => {
                undo_teams();
                undo_file();
                return Err(failed("the on/off choice could not be saved"));
            }
        };
        if !in_place && std::fs::remove_file(old_path).is_err() {
            if let Some(previous) = choice {
                let _ = self.write_disabled(previous);
            }
            undo_teams();
            undo_file();
            return Err(failed("the old file could not be removed"));
        }
        Ok(renamed.map(|renamed| renamed.templates).unwrap_or_default())
    }

    /// A renamed agent the user had turned off stays off under its new name. Answers the choice
    /// before, for an undo; nothing when nothing changed or the choice file cannot be read (it is
    /// never rewritten from a broken read).
    fn carry_choice(&self, old: &str, new: &str) -> Result<Option<HashSet<String>>, String> {
        let Ok(disabled) = self.disabled() else {
            return Ok(None);
        };
        if !disabled.contains(old) {
            return Ok(None);
        }
        let mut changed = disabled.clone();
        changed.remove(old);
        changed.insert(new.to_owned());
        self.write_disabled(changed)?;
        Ok(Some(disabled))
    }

    /// Delete one file of the user's, after `base` when the editor sends one. The team templates that
    /// still name it are in the answer; they stay, and show the agent as off. When the file was the
    /// user's copy of an app's or a plugin's agent, `restored` names the one that is back.
    pub(crate) fn delete(
        &self,
        name: &str,
        base: Option<&str>,
        teams: &Teams,
    ) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if name_problem(name) || self.user_file_named(name).as_deref() != Some(name) {
            return Err(match self.not_editable(name).as_str() {
                "Unknown subagent" => "Unknown subagent".to_owned(),
                _ => {
                    "Only your own subagents can be deleted. Turn this one off instead.".to_owned()
                }
            });
        }
        let path = self.user_path(name);
        if let Some(base) = base {
            match read_raw(&path) {
                Ok((bytes, false)) if frontmatter::digest(&bytes) == base => {}
                _ => return Err(frontmatter::stale("subagent's file")),
            }
        }
        std::fs::remove_file(&path)
            .map_err(|_| "The subagent file could not be deleted.".to_owned())?;
        Ok(json!({
            "agents": self.list(),
            "teams": teams.naming(name),
            "restored": self.hidden(name),
        }))
    }

    /// A file the user picked, copied in unchanged under its own file name after the same checks as
    /// a create.
    pub(crate) fn import(&self, source: &Path, teams: &Teams) -> Result<Value, String> {
        let name = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_owned();
        if name_problem(&name) {
            return Err(format!("The file name \"{name}\" is not a subagent name: 1 to 64 letters, digits, - and _. Rename the file and import it again."));
        }
        let text = match user_files::read_bounded(source, MAX_AGENT_FILE) {
            Ok((text, false)) => text,
            Ok((_, true)) => {
                return Err(format!(
                    "A subagent file can be at most {} KiB.",
                    MAX_AGENT_FILE / 1024
                ))
            }
            Err(reason) if reason == "symlink" => {
                return Err("The file is a link, which the app does not follow.".into())
            }
            Err(reason) if reason == "not_utf8" => return Err("The file is not UTF-8 text.".into()),
            Err(_) => return Err("The file could not be read.".into()),
        };
        self.create(&name, Content::Raw(text), teams)
            .map_err(|error| {
                error
                    .strip_prefix("[field name] ")
                    .unwrap_or(&error)
                    .to_owned()
            })
            .map(|mut answer| {
                answer["status"] = json!("ok");
                answer
            })
    }
}

/// The group of a built-in tool on the agent editor's checklist.
fn builtin_group(name: &str) -> &'static str {
    match name {
        "list_files" | "read_file" | "read_skill" => "read",
        "search_files" | "search_code" | "search_chats" | "list_symbols" | "find_definitions"
        | "find_references" | "map_project" => "search",
        "edit_file" | "write_file" | "apply_patch" => "edit",
        "run_command"
        | "start_process"
        | "read_process_output"
        | "stop_process"
        | "list_processes"
        | "request_secret" => "commands",
        "web_fetch" | "web_search" => "web",
        "ask_user" | "offer_new_chat" | "update_plan" | "write_plan" | "read_plan"
        | "canvas_write" | "canvas_edit" | "canvas_read" | "add_note" | "read_notes" => "chat",
        name if name.starts_with("git_") => "git",
        _ => "other",
    }
}

/// The groups in the order the checklist shows them.
pub const TOOL_GROUPS: &[&str] = &[
    "read",
    "search",
    "edit",
    "commands",
    "git",
    "web",
    "mcp",
    "delegation",
    "memory",
    "chat",
];

/// The first sentence of a tool's text, for one line on the checklist.
fn summary(description: &str) -> String {
    let first = description
        .split_once(". ")
        .map_or(description, |(sentence, _)| sentence)
        .trim_end_matches('.');
    let mut line: String = first.chars().take(200).collect();
    line.push('.');
    line
}

/// The built-in tools an agent's `tools` can name, from the same texts the runtime sends the model
/// (the hooks panel lists its matcher names from the same four), each with its group and one line.
/// An MCP tool is named `mcp__<server>__<tool>` or `mcp__<server>`, which no fixed list holds.
pub fn tools() -> Value {
    use crate::native::{delegation, mcp, memory, tools::ToolExecutor};
    let sources = [
        (None, ToolExecutor::definitions()),
        (Some("delegation"), delegation::definitions()),
        (Some("mcp"), mcp::resource_definitions()),
        (Some("memory"), memory::definitions()),
    ];
    let mut seen = HashSet::new();
    let tools = sources
        .iter()
        .flat_map(|(group, definitions)| definitions.iter().map(move |definition| (*group, definition)))
        .filter_map(|(group, definition)| {
            let name = definition["function"]["name"].as_str()?;
            seen.insert(name.to_owned()).then(|| {
                json!({
                    "name": name,
                    "group": group.unwrap_or_else(|| builtin_group(name)),
                    "summary": summary(definition["function"]["description"].as_str().unwrap_or("")),
                })
            })
        })
        .collect::<Vec<_>>();
    json!({"groups": TOOL_GROUPS, "tools": tools})
}

#[cfg(test)]
mod tests;
