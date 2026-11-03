//! The user's own agents: one Markdown file per agent in `~/.ai-bridge/agents/<name>.md`.
//!
//! The frontmatter holds a `description`, an optional `tools` allow-list and an optional `read_only`
//! flag; the body is the agent's instructions. The parent model sees each enabled agent as a named
//! choice on `delegate_task`, and the child starts with those instructions and that tool set. An
//! allow-list only narrows what a child already has: an agent file grants nothing, and every approval
//! a child needs is still asked for. Global only, never read from a project, for the same reason as
//! commands and skills: repository text must not become an agent the user trusts. The enable/disable
//! choice is global too (`native-agents.json`).

use super::user_files;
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
const MAX_TOOLS: usize = 128;

/// One usable agent, read from its file for one turn or one launch.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentFile {
    pub name: String,
    pub description: String,
    /// `None` keeps the tools a child already has; a list keeps only those of them.
    pub tools: Option<Vec<String>>,
    pub read_only: bool,
    pub instructions: String,
}

pub struct Agents {
    dir: PathBuf,
    state: PathBuf,
    gate: Mutex<()>,
}

/// One file in the folder, as Settings sees it.
struct Listed {
    name: String,
    /// Why it cannot be used.
    problem: Option<String>,
    agent: Option<AgentFile>,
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
            gate: Mutex::new(()),
        }
    }

    /// The names the user turned off. A broken file means every agent is off and the list says so:
    /// a file that cannot be read never re-enables something the user turned off.
    fn disabled(&self) -> Result<HashSet<String>, String> {
        let bytes = match std::fs::read(&self.state) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
            Err(_) => return Err("native-agents.json is unreadable; no agent is enabled".into()),
            Ok(bytes) => bytes,
        };
        let unusable = || "native-agents.json is unusable; no agent is enabled".to_owned();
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
                    },
                    Err(problem) => Listed {
                        name,
                        problem: Some(problem),
                        agent: None,
                    },
                }
            })
            .collect::<Vec<_>>();
        // The user's own file wins a name.
        if let Some(data_dir) = self.dir.parent() {
            for agent in super::plugins::Plugins::at(data_dir).agents() {
                if !listed.iter().any(|file: &Listed| file.name == agent.name) {
                    listed.push(Listed {
                        name: agent.name.clone(),
                        problem: None,
                        agent: Some(agent),
                    });
                }
            }
        }
        listed
    }

    /// The settings list: every file with whether it is enabled, and the notice when the choice file
    /// cannot be read.
    pub fn list(&self) -> Value {
        let (disabled, notice) = match self.disabled() {
            Ok(disabled) => (disabled, Value::Null),
            Err(notice) => (HashSet::new(), json!(notice)),
        };
        let readable = notice.is_null();
        let agents = self
            .listed()
            .into_iter()
            .map(|file| {
                let agent = file.agent.as_ref();
                json!({
                    "name": file.name,
                    "description": agent.map_or("", |agent| agent.description.as_str()),
                    "enabled": readable && file.problem.is_none() && !disabled.contains(&file.name),
                    "problem": file.problem,
                    "readOnly": agent.is_some_and(|agent| agent.read_only),
                    "tools": agent.and_then(|agent| agent.tools.clone()),
                })
            })
            .collect::<Vec<_>>();
        json!({"folder": self.dir, "agents": agents, "notice": notice})
    }

    /// What a root turn offers its model, and the one notice about what it could not offer. Nothing
    /// here can fail a chat: a broken file only leaves that one agent out.
    pub fn for_delegation(&self) -> (Vec<AgentFile>, Option<String>) {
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
        for file in self.listed() {
            if disabled.contains(&file.name) {
                continue;
            }
            match file.agent {
                None => left_out.push(format!(
                    "{}.md ({})",
                    file.name,
                    file.problem.as_deref().unwrap_or("unreadable")
                )),
                Some(agent) => {
                    let size = agent.name.len() + agent.description.len() + 4;
                    if used + size > MAX_CHOICES {
                        left_out.push(format!("{}.md (budget)", file.name));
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
    pub fn enabled(&self, name: &str) -> Result<AgentFile, String> {
        let (agents, _) = self.for_delegation();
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

    /// Turn one agent file on or off. The file is written atomically and never rewritten from a
    /// broken read.
    pub fn set_enabled(&self, name: &str, enabled: bool) -> Result<Value, String> {
        let _guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if !self.listed().iter().any(|file| file.name == name) {
            return Err("Unknown agent".into());
        }
        let mut disabled = self.disabled()?;
        if enabled {
            disabled.remove(name);
        } else {
            disabled.insert(name.to_owned());
        }
        let mut names = disabled.into_iter().collect::<Vec<_>>();
        names.sort();
        let body = json!({"disabled": names}).to_string();
        let failed = || "Could not save the agent settings.".to_owned();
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
        Ok(self.list())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Agents) {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("agents")).unwrap();
        let agents = Agents::at(home.path());
        (home, agents)
    }

    fn write(home: &Path, name: &str, text: &str) {
        std::fs::write(home.join("agents").join(name), text).unwrap();
    }

    #[test]
    fn a_file_gives_its_description_tools_flag_and_instructions() {
        let agent = parse(
            "reviewer",
            "---\r\ndescription: \"Reviews a diff\"\r\ntools: [read_file, \"search_files\"]\r\nread_only: true\r\nmodel: ignored\r\n---\r\n\r\nFind real bugs.\r\n",
        )
        .unwrap();
        assert_eq!(agent.description, "Reviews a diff");
        assert_eq!(
            agent.tools,
            Some(vec!["read_file".to_owned(), "search_files".to_owned()])
        );
        assert!(agent.read_only);
        assert_eq!(agent.instructions, "Find real bugs.");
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
        let (offered, notice) = agents.for_delegation();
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
        let (offered, notice) = agents.for_delegation();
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
        let (offered, notice) = agents.for_delegation();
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
        assert_eq!(agents.for_delegation().0.len(), 1);
        let off = agents.enabled("a").unwrap_err();
        let never = agents.enabled("never").unwrap_err();
        assert_eq!(off, never);
        assert!(off.contains(": b"), "{off}");
        agents.set_enabled("a", true).unwrap();
        assert_eq!(agents.enabled("a").unwrap().instructions, "body");
        assert!(agents.set_enabled("never", true).is_err());
    }

    #[test]
    fn a_broken_choice_file_enables_nothing_and_is_not_rewritten() {
        let (home, agents) = folder();
        write(home.path(), "a.md", "---\ndescription: d\n---\nbody");
        let state = home.path().join("native-agents.json");
        std::fs::write(&state, "{broken").unwrap();
        let (offered, notice) = agents.for_delegation();
        assert!(offered.is_empty());
        assert!(notice.unwrap().contains("no agent is enabled"));
        let listed = agents.list();
        assert_eq!(listed["agents"][0]["enabled"], false);
        assert!(listed["notice"].is_string());
        assert!(agents.set_enabled("a", false).is_err());
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "{broken");
    }

    #[test]
    fn nothing_is_said_when_no_agent_is_installed() {
        let home = tempfile::tempdir().unwrap();
        let agents = Agents::at(home.path());
        assert_eq!(agents.for_delegation(), (Vec::new(), None));
        assert_eq!(agents.list()["agents"], json!([]));
    }
}
