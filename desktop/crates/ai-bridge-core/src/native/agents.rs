//! The user's own agents: one Markdown file per agent in `~/.ai-bridge/agents/<name>.md`.
//!
//! The frontmatter holds a `description`, an optional `tools` allow-list and an optional `read_only`
//! flag; the body is the agent's instructions. The parent model sees each enabled agent as a named
//! choice on `delegate_task`, and the child starts with those instructions and that tool set. An
//! allow-list only narrows what a child already has: an agent file grants nothing, and every approval
//! a child needs is still asked for. Global only, never read from a project, for the same reason as
//! commands and skills: repository text must not become an agent the user trusts. The enable/disable
//! choice is global too (`native-agents.json`).
//!
//! The app ships a few agents of its own: for everyday development work (review, debugging, tests,
//! exploring a codebase, documentation, refactoring) and for GIS development work. They are compiled
//! in, so an update of the app brings new ones and new texts of the old ones. They are listed after
//! the user's files and the plugins' agents, only under a name neither of them uses, and turned off
//! the same way; nothing is written into the user's folder, and a file of the same name there
//! replaces one.
//!
//! `color` (Claude Code's key and colour names) and `icon` give an agent its look. A value the app
//! does not know is read as none and never makes a file a problem: a cosmetic key must not turn an
//! agent off. The agent editor (`edit`) is the app's only writer of this folder.
//!
//! `model` (Claude Code's key) names the model a child running as this agent sends its requests to,
//! on the chat's own provider. Without it, or with Claude Code's `inherit`, the child uses the chat's
//! model. Whether the provider offers the model is decided when a task is launched, never here: a
//! model the gateway does not list leaves the agent usable, on the chat's model.

mod edit;

use super::{identity, user_files};
use crate::Paths;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One agent file is read up to this many bytes; a longer file is refused, not cut.
const MAX_AGENT_FILE: usize = 32 * 1024;
/// At most this many files are considered at all.
const MAX_AGENTS: usize = 64;
const MAX_DESCRIPTION: usize = 1024;
/// A name or description list on the delegation tool shares this budget, so a large folder cannot
/// crowd the catalogue that every request of the chat sends.
const MAX_CHOICES: usize = 8 * 1024;
/// The most the agent choices add to the delegation tool's schema: each name twice (the enum and the
/// list) and each description once, with room for ordinary JSON escaping. The MCP catalogue leaves
/// this much room, so the app's own agents and the user's never push a turn's tools over its limit.
pub(crate) const CHOICES_RESERVE: usize = 2 * MAX_CHOICES + 512;
const MAX_TOOLS: usize = 128;
/// A model ID is at most this many bytes, as everywhere a model is named.
pub(super) const MAX_MODEL: usize = 256;
/// What naming a model adds to an agent's line on the delegation tool, beside the name itself.
const MODEL_NOTE: usize = " [model: ]".len();
/// The agents the app ships, by name, in the order of their names. Each description stays short, so
/// the user's own agents still fit in [`MAX_CHOICES`] beside them.
const BUNDLED: &[(&str, &str)] = &[
    (
        "code-reviewer",
        include_str!("bundled/agents/code-reviewer.md"),
    ),
    (
        "codebase-explorer",
        include_str!("bundled/agents/codebase-explorer.md"),
    ),
    ("debugger", include_str!("bundled/agents/debugger.md")),
    ("docs-writer", include_str!("bundled/agents/docs-writer.md")),
    (
        "gis-crs-reviewer",
        include_str!("bundled/agents/gis-crs-reviewer.md"),
    ),
    (
        "gis-data-engineer",
        include_str!("bundled/agents/gis-data-engineer.md"),
    ),
    (
        "gis-remote-sensing",
        include_str!("bundled/agents/gis-remote-sensing.md"),
    ),
    (
        "gis-spatial-analyst",
        include_str!("bundled/agents/gis-spatial-analyst.md"),
    ),
    (
        "gis-web-mapping",
        include_str!("bundled/agents/gis-web-mapping.md"),
    ),
    (
        "postgis-specialist",
        include_str!("bundled/agents/postgis-specialist.md"),
    ),
    (
        "qgis-plugin-developer",
        include_str!("bundled/agents/qgis-plugin-developer.md"),
    ),
    ("refactorer", include_str!("bundled/agents/refactorer.md")),
    (
        "security-reviewer",
        include_str!("bundled/agents/security-reviewer.md"),
    ),
    ("test-writer", include_str!("bundled/agents/test-writer.md")),
];

/// The agents the app ships: its own ([`BUNDLED`]) and those of the organization
/// ([`crate::organization::agents`], which the office server can change while the app runs), in the
/// order of their names. A name the app uses itself is never taken from the organization.
fn shipped() -> Vec<(String, String)> {
    with_organization(BUNDLED, crate::organization::agents())
}

fn with_organization(
    own: &[(&str, &str)],
    organization: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let mut all = own
        .iter()
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
        .collect::<Vec<_>>();
    all.extend(
        organization
            .into_iter()
            .filter(|(name, _)| !own.iter().any(|(taken, _)| taken == name)),
    );
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// One of the organization's own agents, which a chat offers only in its projects.
fn organization_agent(name: &str) -> bool {
    !BUNDLED.iter().any(|(own, _)| *own == name)
        && crate::organization::agents()
            .iter()
            .any(|(theirs, _)| theirs == name)
}

/// One usable agent, read from its file for one turn or one launch.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentFile {
    pub name: String,
    pub description: String,
    /// `None` keeps the tools a child already has; a list keeps only those of them.
    pub tools: Option<Vec<String>>,
    pub read_only: bool,
    pub instructions: String,
    /// One of [`identity::COLORS`], or none.
    pub color: Option<String>,
    /// One of [`identity::ICONS`], or none.
    pub icon: Option<String>,
    /// The model a child running as this agent uses, or none for the chat's own.
    pub model: Option<String>,
}

pub struct Agents {
    dir: PathBuf,
    state: PathBuf,
    /// Whether the app's own agents are offered too ([`shipped`]).
    bundled: bool,
    gate: Mutex<()>,
}

/// Where an agent comes from. The user's own file wins a name over a plugin's, which wins over the
/// app's.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    User,
    /// The plugin's name.
    Plugin(String),
    App,
}

impl Source {
    fn id(&self) -> &'static str {
        match self {
            Source::User => "user",
            Source::Plugin(_) => "plugin",
            Source::App => "app",
        }
    }

    fn plugin(&self) -> Option<&str> {
        match self {
            Source::Plugin(name) => Some(name),
            _ => None,
        }
    }
}

/// One agent, as Settings sees it.
struct Listed {
    name: String,
    /// Why it cannot be used.
    problem: Option<String>,
    agent: Option<AgentFile>,
    source: Source,
}

impl Listed {
    /// The app ships it, and no file or plugin of the user's has that name.
    fn bundled(&self) -> bool {
        self.source == Source::App
    }

    /// How a notice names it: the user's own file by its file name, the app's own by its name.
    fn label(&self) -> String {
        if self.bundled() {
            self.name.clone()
        } else {
            format!("{}.md", self.name)
        }
    }

    /// What the model's choice of this agent costs in [`MAX_CHOICES`].
    fn cost(agent: &AgentFile) -> usize {
        agent.name.len()
            + agent.description.len()
            + 4
            + agent
                .model
                .as_ref()
                .map_or(0, |model| model.len() + MODEL_NOTE)
    }
}

/// The names of the agents the app ships, in the order they are offered.
#[cfg(test)]
pub(crate) fn bundled_names() -> Vec<String> {
    shipped().into_iter().map(|(name, _)| name).collect()
}

fn name_problem(name: &str) -> bool {
    name.is_empty()
        || name.len() > 64
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// `[a, b]`, `a, b`, or nothing here and `- a` lines below. Quotes around a name are ignored.
fn tool_names(value: &str) -> Option<Vec<String>> {
    let value = value.trim();
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(value);
    inner
        .split(',')
        .map(|name| name.trim().trim_matches(['"', '\'']))
        .filter(|name| !name.is_empty())
        .map(tool_name)
        .collect()
}

fn tool_name(name: &str) -> Option<String> {
    (!name_problem(name)).then(|| name.to_owned())
}

/// The model a `model:` line names. Nothing, or Claude Code's `inherit`, is the chat's own model
/// (`Some(None)`); a name too long to be a model ID is not readable (`None`).
pub(super) fn model_name(value: &str) -> Option<Option<String>> {
    let value = value.trim().trim_matches(['"', '\'']).trim();
    if value.is_empty() || value.eq_ignore_ascii_case("inherit") {
        return Some(None);
    }
    (value.len() <= MAX_MODEL && !value.chars().any(char::is_control))
        .then(|| Some(value.to_owned()))
}

/// The frontmatter and the body. Anything that could change what the agent may do and cannot be read
/// exactly refuses the file: a `read_only` that is not a boolean never means "may write".
pub(super) fn parse(name: &str, text: &str) -> Option<AgentFile> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut offset = text.split_inclusive('\n').next()?.len();
    let mut closed = false;
    let mut description = None;
    let mut read_only = false;
    let mut tools: Option<Vec<String>> = None;
    let mut color = None;
    let mut icon = None;
    let mut model = None;
    let mut listing = false;
    for line in lines {
        offset += line.len();
        let trimmed = line.trim_end();
        if trimmed == "---" {
            closed = true;
            break;
        }
        if listing {
            if let Some(item) = trimmed.trim_start().strip_prefix("- ") {
                tools
                    .as_mut()?
                    .push(tool_name(item.trim().trim_matches(['"', '\'']))?);
                continue;
            }
            listing = false;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "description" => {
                let value = value.trim_matches(['"', '\'']);
                if !value.is_empty() {
                    description = Some(value.to_owned());
                }
            }
            "read_only" => {
                read_only = match value {
                    "true" => true,
                    "false" => false,
                    _ => return None,
                };
            }
            "tools" if value.is_empty() => {
                tools = Some(Vec::new());
                listing = true;
            }
            "tools" => tools = Some(tool_names(value)?),
            "color" => color = identity::color(value),
            "icon" => icon = identity::icon(value),
            "model" => model = model_name(value)?,
            _ => {}
        }
    }
    let description = description?;
    let instructions = text[offset..].trim();
    if !closed
        || instructions.is_empty()
        || description.chars().count() > MAX_DESCRIPTION
        || tools.as_ref().is_some_and(|tools| tools.len() > MAX_TOOLS)
    {
        return None;
    }
    Some(AgentFile {
        name: name.to_owned(),
        description,
        tools,
        read_only,
        instructions: instructions.to_owned(),
        color: color.map(str::to_owned),
        icon: icon.map(str::to_owned),
        model,
    })
}

impl Agents {
    pub fn new(paths: &Paths) -> Self {
        Self::at(&paths.data_dir())
    }

    fn at(data_dir: &Path) -> Self {
        Agents {
            dir: data_dir.join("agents"),
            state: data_dir.join("native-agents.json"),
            bundled: true,
            gate: Mutex::new(()),
        }
    }

    /// The same folder without the app's own agents, for tests about the user's files and plugins.
    #[cfg(test)]
    pub(crate) fn without_bundled(self) -> Self {
        Agents {
            bundled: false,
            ..self
        }
    }

    fn shipped(&self) -> Vec<(String, String)> {
        if self.bundled {
            shipped()
        } else {
            Vec::new()
        }
    }

    /// The names the user turned off. A broken file means every agent is off and the list says so:
    /// a file that cannot be read never re-enables something the user turned off.
    fn disabled(&self) -> Result<HashSet<String>, String> {
        let bytes = match std::fs::read(&self.state) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
            Err(_) => return Err("native-agents.json is unreadable; no subagent is enabled".into()),
            Ok(bytes) => bytes,
        };
        let unusable = || "native-agents.json is unusable; no subagent is enabled".to_owned();
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| unusable())?;
        value["disabled"]
            .as_array()
            .filter(|_| value.as_object().is_some_and(|object| object.len() == 1))
            .ok_or_else(unusable)?
            .iter()
            .map(|name| name.as_str().map(str::to_owned).ok_or_else(unusable))
            .collect()
    }

    fn listed(&self) -> Vec<Listed> {
        let mut files = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
                .filter_map(|path| {
                    let name = path.file_stem()?.to_str()?.to_owned();
                    Some((name, path))
                })
                .collect::<Vec<_>>(),
            Err(_) => Vec::new(),
        };
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files.truncate(MAX_AGENTS);
        let mut listed = files
            .into_iter()
            .map(|(name, path)| {
                let read = if name_problem(&name) {
                    Err("name".to_owned())
                } else {
                    match user_files::read_bounded(&path, MAX_AGENT_FILE) {
                        Err(reason) => Err(reason),
                        Ok((_, true)) => Err("too_large".to_owned()),
                        Ok((text, false)) => {
                            parse(&name, &text).ok_or_else(|| "frontmatter".to_owned())
                        }
                    }
                };
                match read {
                    Ok(agent) => Listed {
                        name,
                        problem: None,
                        agent: Some(agent),
                        source: Source::User,
                    },
                    Err(problem) => Listed {
                        name,
                        problem: Some(problem),
                        agent: None,
                        source: Source::User,
                    },
                }
            })
            .collect::<Vec<_>>();
        // The user's own file wins a name.
        if let Some(data_dir) = self.dir.parent() {
            for found in super::plugins::Plugins::at(data_dir).plugin_agents() {
                if !listed
                    .iter()
                    .any(|file: &Listed| file.name == found.agent.name)
                {
                    listed.push(Listed {
                        name: found.agent.name.clone(),
                        problem: None,
                        agent: Some(found.agent),
                        source: Source::Plugin(found.plugin),
                    });
                }
            }
        }
        // The app's own come last, so the user's files and plugins win a name and the budget.
        for (name, text) in self.shipped() {
            if listed.iter().any(|file| file.name == name) {
                continue;
            }
            if let Some(agent) = parse(&name, &text) {
                listed.push(Listed {
                    name,
                    problem: None,
                    agent: Some(agent),
                    source: Source::App,
                });
            }
        }
        listed
    }

    /// The settings list: every file with whether it is enabled, its look and where it comes from,
    /// how much of the description budget the enabled ones use, and the notice when the choice file
    /// cannot be read.
    pub fn list(&self) -> Value {
        let (disabled, notice) = match self.disabled() {
            Ok(disabled) => (disabled, Value::Null),
            Err(notice) => (HashSet::new(), json!(notice)),
        };
        let readable = notice.is_null();
        let mut used = 0usize;
        let agents = self
            .listed()
            .into_iter()
            .map(|file| {
                let agent = file.agent.as_ref();
                let enabled = readable && file.problem.is_none() && !disabled.contains(&file.name);
                // The same order and rule as `for_delegation`: what does not fit is left out.
                let over_budget = match agent.filter(|_| enabled) {
                    Some(agent) if used + Listed::cost(agent) > MAX_CHOICES => true,
                    Some(agent) => {
                        used += Listed::cost(agent);
                        false
                    }
                    None => false,
                };
                json!({
                    "name": file.name,
                    "description": agent.map_or("", |agent| agent.description.as_str()),
                    "enabled": enabled,
                    "problem": file.problem,
                    "readOnly": agent.is_some_and(|agent| agent.read_only),
                    "tools": agent.and_then(|agent| agent.tools.clone()),
                    "bundled": file.bundled(),
                    "source": file.source.id(),
                    "plugin": file.source.plugin(),
                    "color": agent.and_then(|agent| agent.color.clone()),
                    "icon": agent.and_then(|agent| agent.icon.clone()),
                    "model": agent.and_then(|agent| agent.model.clone()),
                    "overBudget": over_budget,
                })
            })
            .collect::<Vec<_>>();
        json!({
            "folder": self.dir,
            "agents": agents,
            "notice": notice,
            "budget": {"used": used, "max": MAX_CHOICES},
        })
    }

    /// What a root turn offers its model, and the one notice about what it could not offer. Nothing
    /// here can fail a chat: a broken file only leaves that one agent out.
    pub fn for_delegation(&self, project: Option<&Path>) -> (Vec<AgentFile>, Option<String>) {
        let disabled = match self.disabled() {
            Ok(disabled) => disabled,
            Err(notice) => {
                // Nobody is told about agents when there are none to turn off.
                return (Vec::new(), (!self.listed().is_empty()).then_some(notice));
            }
        };
        let mut agents = Vec::new();
        let mut left_out = Vec::new();
        let mut used = 0usize;
        // Settings can build a team for any project. A chat offers the organization's own agents
        // only inside one of its projects (by folder name or module layout).
        let in_organization = project.is_none_or(crate::organization::offers_its_agents_in);
        for file in self.listed() {
            if !in_organization && file.bundled() && organization_agent(&file.name) {
                continue;
            }
            if disabled.contains(&file.name) {
                continue;
            }
            let label = file.label();
            match file.agent {
                None => left_out.push(format!(
                    "{label} ({})",
                    file.problem.as_deref().unwrap_or("unreadable")
                )),
                Some(agent) => {
                    let size = Listed::cost(&agent);
                    if used + size > MAX_CHOICES {
                        left_out.push(format!("{label} (budget)"));
                    } else {
                        used += size;
                        agents.push(agent);
                    }
                }
            }
        }
        let notice = (!left_out.is_empty())
            .then(|| format!("Agent files that are not in use: {}", left_out.join(", ")));
        (agents, notice)
    }

    /// One enabled agent by name, read again for the launch that names it. The model is never told
    /// that a disabled agent exists: the answer is the same as for a name that was never installed.
    pub fn enabled(&self, name: &str, project: Option<&Path>) -> Result<AgentFile, String> {
        let (agents, _) = self.for_delegation(project);
        let names = agents
            .iter()
            .map(|agent| agent.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        agents
            .iter()
            .find(|agent| agent.name == name)
            .cloned()
            .ok_or_else(|| {
                if names.is_empty() {
                    "There is no agent with that name, and no agent is available".to_owned()
                } else {
                    format!("There is no agent with that name. The agents are: {names}")
                }
            })
    }

    /// Turn one agent on or off, one the app ships included. The choice file is written atomically
    /// and never rewritten from a broken read; the agents folder is never written.
    pub fn set_enabled(&self, name: &str, enabled: bool) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if !self.listed().iter().any(|file| file.name == name) {
            return Err("Unknown subagent".into());
        }
        let mut disabled = self.disabled()?;
        if enabled {
            disabled.remove(name);
        } else {
            disabled.insert(name.to_owned());
        }
        self.write_disabled(disabled)?;
        Ok(self.list())
    }

    /// The choice file with exactly these names turned off, written atomically. The caller holds the
    /// gate and read the names from a choice file that could be read.
    fn write_disabled(&self, disabled: HashSet<String>) -> Result<(), String> {
        let mut names = disabled.into_iter().collect::<Vec<_>>();
        names.sort();
        let body = json!({"disabled": names}).to_string();
        let failed = || "Could not save which subagents are on.".to_owned();
        std::fs::create_dir_all(self.state.parent().unwrap_or(&self.dir)).map_err(|_| failed())?;
        let temp = self
            .state
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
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
            std::fs::rename(&temp, &self.state)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&temp);
            return Err(failed());
        }
        Ok(())
    }
}

pub(crate) use edit::content as edit_content;
pub use edit::tools as tool_catalogue;

#[cfg(test)]
mod tests {
    use super::*;

    /// The user's own folder, without the app's agents in the lists.
    fn folder() -> (tempfile::TempDir, Agents) {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("agents")).unwrap();
        let agents = Agents::at(home.path()).without_bundled();
        (home, agents)
    }

    fn names(agents: &[AgentFile]) -> Vec<&str> {
        agents.iter().map(|agent| agent.name.as_str()).collect()
    }

    /// The model reads every description on each request, and the user's agents share the budget.
    #[test]
    fn the_bundled_agents_are_valid_short_and_fit_well_under_the_budget() {
        let mut used = 0;
        for (name, text) in BUNDLED {
            assert!(!name_problem(name), "{name}");
            let agent = parse(name, text).unwrap_or_else(|| panic!("{name} does not parse"));
            assert!(agent.description.chars().count() <= 300, "{name}");
            // Plain YAML as well, like the bundled skills, should a harness ever parse it as such.
            assert!(!agent.description.contains(": "), "{name}");
            assert_eq!(agent.tools, None, "{name} keeps the tools a child has");
            assert!(text.len() <= MAX_AGENT_FILE, "{name}");
            assert!(agent.instructions.lines().count() >= 15, "{name}");
            used += agent.name.len() + agent.description.len() + 4;
        }
        // Half of the budget at most, so the user's own agents always have the other half.
        assert!(used <= MAX_CHOICES / 2, "{used}");
        let read_only = BUNDLED
            .iter()
            .filter(|(name, text)| parse(name, text).unwrap().read_only)
            .map(|(name, _)| *name)
            .collect::<Vec<_>>();
        assert_eq!(
            read_only,
            [
                "code-reviewer",
                "codebase-explorer",
                "gis-crs-reviewer",
                "security-reviewer"
            ]
        );
        let mut sorted = bundled_names();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted, bundled_names());
    }

    #[test]
    fn a_clean_install_offers_the_bundled_agents_without_a_file_in_the_users_folder() {
        let home = tempfile::tempdir().unwrap();
        let agents = Agents::at(home.path());
        let (offered, notice) = agents.for_delegation(None);
        assert_eq!(names(&offered), bundled_names());
        assert_eq!(notice, None);
        let listed = agents.list();
        let rows = listed["agents"].as_array().unwrap();
        assert_eq!(rows.len(), shipped().len());
        assert!(rows
            .iter()
            .all(|row| row["bundled"] == json!(true) && row["enabled"] == json!(true)));
        let reviewer_row = rows
            .iter()
            .find(|row| row["name"] == "code-reviewer")
            .unwrap();
        assert_eq!(reviewer_row["readOnly"], json!(true));
        let reviewer = agents.enabled("gis-crs-reviewer", None).unwrap();
        assert!(reviewer.read_only);
        assert!(reviewer.instructions.starts_with("# CRS reviewer"));
        assert!(!home.path().join("agents").exists());
    }

    #[test]
    fn organization_agents_are_available_only_in_its_projects_and_their_modules() {
        let home = tempfile::tempdir().unwrap();
        let agents = Agents::at(home.path());
        let name = "acme-desk-build";
        assert!(bundled_names().contains(&name.to_owned()));
        assert!(agents.enabled(name, Some(home.path())).is_err());
        // The app's own agents are offered everywhere.
        assert!(agents.enabled("debugger", Some(home.path())).is_ok());
        assert!(agents
            .enabled(name, Some(&home.path().join("Açme-Desk/src")))
            .is_ok());
        for module in ["desk-core", "desk-app"] {
            let dir = home.path().join(module);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("pom.xml"), "").unwrap();
        }
        assert!(agents.enabled(name, Some(home.path())).is_ok());
    }

    #[test]
    fn an_organization_never_takes_a_name_the_app_uses() {
        let own = [("debugger", "own"), ("refactorer", "own")];
        let agent = |name: &str, text: &str| (name.to_owned(), text.to_owned());
        let theirs = vec![agent("debugger", "theirs"), agent("acme", "theirs")];
        assert_eq!(
            with_organization(&own, theirs),
            [
                agent("acme", "theirs"),
                agent("debugger", "own"),
                agent("refactorer", "own")
            ]
        );
    }

    #[test]
    fn a_file_of_the_same_name_replaces_a_bundled_agent() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("agents")).unwrap();
        write(
            home.path(),
            "gis-crs-reviewer.md",
            "---\ndescription: Mine\n---\nmy own reviewer",
        );
        let agents = Agents::at(home.path());
        let listed = agents.list();
        let rows = listed["agents"].as_array().unwrap();
        assert_eq!(rows.len(), shipped().len());
        let mine = rows
            .iter()
            .find(|row| row["name"] == "gis-crs-reviewer")
            .unwrap();
        assert_eq!(mine["bundled"], json!(false));
        assert_eq!(mine["description"], json!("Mine"));
        assert_eq!(mine["readOnly"], json!(false));
        // The user's file is offered first, and the app's own follow without it.
        let (offered, _) = agents.for_delegation(None);
        assert_eq!(offered[0].name, "gis-crs-reviewer");
        assert_eq!(offered.len(), shipped().len());
        let reviewer = agents.enabled("gis-crs-reviewer", None).unwrap();
        assert_eq!(reviewer.instructions, "my own reviewer");
        assert!(!reviewer.read_only);
    }

    #[test]
    fn turning_a_bundled_agent_off_hides_it_and_writes_only_the_choice_file() {
        let home = tempfile::tempdir().unwrap();
        let agents = Agents::at(home.path());
        let listed = agents.set_enabled("gis-web-mapping", false).unwrap();
        let row = listed["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "gis-web-mapping")
            .unwrap();
        assert_eq!(row["enabled"], json!(false));
        assert_eq!(row["bundled"], json!(true));
        let state: Value =
            serde_json::from_slice(&std::fs::read(home.path().join("native-agents.json")).unwrap())
                .unwrap();
        assert_eq!(state, json!({"disabled": ["gis-web-mapping"]}));
        assert!(!home.path().join("agents").exists());
        let (offered, notice) = agents.for_delegation(None);
        assert!(!names(&offered).contains(&"gis-web-mapping"));
        assert_eq!(offered.len(), shipped().len() - 1);
        assert_eq!(notice, None);
        // The model is not told it exists: the same answer as a name that was never there.
        assert_eq!(
            agents.enabled("gis-web-mapping", None).unwrap_err(),
            agents.enabled("never", None).unwrap_err()
        );
        agents.set_enabled("gis-web-mapping", true).unwrap();
        assert!(agents.enabled("gis-web-mapping", None).is_ok());
    }

    #[test]
    fn the_users_agents_win_the_budget_over_the_bundled_ones() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("agents")).unwrap();
        for index in 0..8 {
            write(
                home.path(),
                &format!("agent{index}.md"),
                &format!("---\ndescription: {}\n---\nbody", "d".repeat(1014)),
            );
        }
        let (offered, notice) = Agents::at(home.path()).for_delegation(None);
        assert!(offered.iter().all(|agent| agent.name.starts_with("agent")));
        let notice = notice.unwrap();
        // The app's own are named as agents, not as files the user could look for.
        assert!(notice.contains("gis-crs-reviewer (budget)"), "{notice}");
        assert!(!notice.contains("gis-crs-reviewer.md"), "{notice}");
    }

    fn write(home: &Path, name: &str, text: &str) {
        std::fs::write(home.join("agents").join(name), text).unwrap();
    }

    #[test]
    fn a_file_gives_its_description_tools_flag_and_instructions() {
        let agent = parse(
            "reviewer",
            "---\r\ndescription: \"Reviews a diff\"\r\ntools: [read_file, \"search_files\"]\r\nread_only: true\r\nmodel: Doc-Reader-2\r\nsomething: ignored\r\n---\r\n\r\nFind real bugs.\r\n",
        )
        .unwrap();
        assert_eq!(agent.description, "Reviews a diff");
        assert_eq!(
            agent.tools,
            Some(vec!["read_file".to_owned(), "search_files".to_owned()])
        );
        assert!(agent.read_only);
        assert_eq!(agent.model.as_deref(), Some("Doc-Reader-2"));
        assert_eq!(agent.instructions, "Find real bugs.");
    }

    #[test]
    fn a_model_is_optional_and_inherit_means_the_chats_own() {
        let model = |line: &str| {
            parse("a", &format!("---\ndescription: d\n{line}---\nbody")).map(|agent| agent.model)
        };
        assert_eq!(model(""), Some(None));
        assert_eq!(model("model:\n"), Some(None));
        // Claude Code's word for "the model of the conversation".
        assert_eq!(model("model: inherit\n"), Some(None));
        assert_eq!(model("model: Inherit\n"), Some(None));
        // A colon or a slash in an ID is part of it, and quotes around it are not.
        assert_eq!(
            model("model: 'org/reader:latest'\n"),
            Some(Some("org/reader:latest".to_owned()))
        );
        assert_eq!(model("Model: opus\n"), Some(Some("opus".to_owned())));
        // Too long to be a model ID: the file is not read as something else.
        assert_eq!(
            model(&format!("model: {}\n", "m".repeat(MAX_MODEL + 1))),
            None
        );
        assert_eq!(
            model(&format!("model: {}\n", "m".repeat(MAX_MODEL))),
            Some(Some("m".repeat(MAX_MODEL)))
        );
    }

    #[test]
    fn the_list_names_each_agents_model_and_the_budget_counts_it() {
        let (home, agents) = folder();
        write(
            home.path(),
            "reader.md",
            "---\ndescription: Reads documents\nmodel: Doc-Reader-2\n---\nbody",
        );
        write(home.path(), "plain.md", "---\ndescription: d\n---\nbody");
        let list = agents.list();
        let row = |name: &str| {
            list["agents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["name"] == name)
                .unwrap()
                .clone()
        };
        assert_eq!(row("reader")["model"], "Doc-Reader-2");
        assert_eq!(row("plain")["model"], Value::Null);
        let plain = "plain".len() + "d".len() + 4;
        let reader = "reader".len()
            + "Reads documents".len()
            + 4
            + "Doc-Reader-2".len()
            + " [model: ]".len();
        assert_eq!(list["budget"]["used"], plain + reader);
    }

    #[test]
    fn tools_are_optional_and_read_in_each_spelling() {
        let tools = |frontmatter: &str| {
            parse("a", &format!("---\ndescription: d\n{frontmatter}---\nbody"))
                .unwrap()
                .tools
        };
        assert_eq!(tools(""), None);
        assert_eq!(tools("tools: []\n"), Some(vec![]));
        let both = Some(vec!["read_file".to_owned(), "mcp__x__y".to_owned()]);
        assert_eq!(tools("tools: read_file, mcp__x__y\n"), both);
        assert_eq!(tools("tools:\n  - read_file\n  - mcp__x__y\n"), both);
        assert_eq!(
            parse("a", "---\ntools:\n  - read_file\ndescription: d\n---\nbody")
                .unwrap()
                .description,
            "d"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_exactly_is_refused() {
        for text in [
            "just text",
            "---\ndescription: d\nno end of the frontmatter",
            "---\nread_only: true\n---\nno description",
            "---\ndescription: d\n---\n   \n",
            // Never read as "may write".
            "---\ndescription: d\nread_only: yes\n---\nbody",
            "---\ndescription: d\ntools: [read file]\n---\nbody",
        ] {
            assert_eq!(parse("a", text), None, "{text}");
        }
    }

    #[test]
    fn a_broken_file_is_listed_and_gives_one_notice_without_taking_the_others() {
        let (home, agents) = folder();
        write(home.path(), "good.md", "---\ndescription: d\n---\nbody");
        write(home.path(), "broken.md", "no frontmatter");
        write(home.path(), "bad name.md", "---\ndescription: d\n---\nbody");
        write(home.path(), "notes.txt", "not an agent");
        let (offered, notice) = agents.for_delegation(None);
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].name, "good");
        let notice = notice.unwrap();
        assert!(notice.contains("broken.md (frontmatter)"), "{notice}");
        assert!(notice.contains("bad name.md (name)"), "{notice}");
        let listed = agents.list();
        assert_eq!(listed["agents"].as_array().unwrap().len(), 3);
        let broken = listed["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["name"] == "broken")
            .unwrap();
        assert_eq!(broken["enabled"], false);
        assert_eq!(broken["problem"], "frontmatter");
    }

    #[test]
    fn an_oversized_file_is_refused_not_cut() {
        let (home, agents) = folder();
        let long = format!("---\ndescription: d\n---\n{}", "x".repeat(MAX_AGENT_FILE));
        write(home.path(), "long.md", &long);
        let (offered, notice) = agents.for_delegation(None);
        assert!(offered.is_empty());
        assert!(notice.unwrap().contains("long.md (too_large)"));
    }

    #[test]
    fn descriptions_past_the_budget_are_left_out_with_a_notice() {
        let (home, agents) = folder();
        for index in 0..20 {
            let description = "d".repeat(1000);
            write(
                home.path(),
                &format!("agent{index:02}.md"),
                &format!("---\ndescription: {description}\n---\nbody"),
            );
        }
        let (offered, notice) = agents.for_delegation(None);
        assert!(offered.len() < 20 && !offered.is_empty());
        assert!(notice.unwrap().contains("(budget)"));
    }

    #[test]
    fn turning_one_off_hides_it_from_the_model_and_from_a_launch() {
        let (home, agents) = folder();
        write(home.path(), "a.md", "---\ndescription: d\n---\nbody");
        write(home.path(), "b.md", "---\ndescription: d\n---\nbody");
        let listed = agents.set_enabled("a", false).unwrap();
        assert_eq!(listed["agents"][0]["enabled"], false);
        assert_eq!(listed["agents"][1]["enabled"], true);
        assert_eq!(agents.for_delegation(None).0.len(), 1);
        let off = agents.enabled("a", None).unwrap_err();
        let never = agents.enabled("never", None).unwrap_err();
        assert_eq!(off, never);
        assert!(off.contains(": b"), "{off}");
        agents.set_enabled("a", true).unwrap();
        assert_eq!(agents.enabled("a", None).unwrap().instructions, "body");
        assert!(agents.set_enabled("never", true).is_err());
    }

    #[test]
    fn a_broken_choice_file_enables_nothing_and_is_not_rewritten() {
        let (home, agents) = folder();
        write(home.path(), "a.md", "---\ndescription: d\n---\nbody");
        let state = home.path().join("native-agents.json");
        std::fs::write(&state, "{broken").unwrap();
        let (offered, notice) = agents.for_delegation(None);
        assert!(offered.is_empty());
        assert!(notice.unwrap().contains("no subagent is enabled"));
        let listed = agents.list();
        assert_eq!(listed["agents"][0]["enabled"], false);
        assert!(listed["notice"].is_string());
        assert!(agents.set_enabled("a", false).is_err());
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "{broken");
    }

    #[test]
    fn nothing_is_said_when_no_agent_is_installed() {
        let home = tempfile::tempdir().unwrap();
        let agents = Agents::at(home.path()).without_bundled();
        assert_eq!(agents.for_delegation(None), (Vec::new(), None));
        assert_eq!(agents.list()["agents"], json!([]));
    }
}
