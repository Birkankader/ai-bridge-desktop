//! The user's skills: one folder per skill in `~/.ai-bridge/skills/<name>/SKILL.md`.
//!
//! The prompt lists each enabled skill's name and description under a fixed budget; the model reads
//! one on demand with the read-only `read_skill` tool, which takes a name and never a path. A skill
//! is trusted only because the user put it there: its text cannot grant an approval, skip one, or
//! add authority of any kind. The enable/disable choice is global (`native-skills.json`), never read
//! from a project.
//!
//! The app ships a few skills of its own. They are listed beside the user's and turned off the same
//! way, but nothing is written into the user's folder; a folder of the same name there replaces one.
//!
//! Every enabled skill reaches every harness: any of them can start one with a `/` command, whose
//! text is the skill, and Claude Code also gets them through its documented `--plugin-dir`.

use super::user_files;
use crate::Paths;
use serde_json::{json, Value};
use std::collections::HashSet;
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
const FILE_NAME: &str = "SKILL.md";
/// The skills the app ships, by name.
const BUNDLED: &[(&str, &str)] = &[(
    "develop-with-subagents",
    include_str!("bundled/develop-with-subagents/SKILL.md"),
)];

pub struct Skills {
    dir: PathBuf,
    bundled: &'static [(&'static str, &'static str)],
    /// `None` when the folder has no parent to hold the choice file; then the choice is treated as
    /// unreadable, which enables nothing.
    state: Option<PathBuf>,
    gate: Mutex<()>,
}

/// One installed skill, as the prompt and Settings see it.
struct Installed {
    name: String,
    description: String,
    /// Why it cannot be used, in which case the description is empty.
    problem: Option<String>,
    /// The app ships it and the user has no folder of that name.
    bundled: bool,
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

/// `name` and `description` are both required frontmatter keys of a skill.
pub(super) fn frontmatter(text: &str) -> Option<(String, String)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut name = None;
    let mut description = None;
    for line in lines {
        let trimmed = line.trim_end();
        if trimmed == "---" {
            break;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches(['"', '\'']);
        match key.trim().to_ascii_lowercase().as_str() {
            "name" if !value.is_empty() => name = Some(value.to_owned()),
            "description" if !value.is_empty() => description = Some(value.to_owned()),
            _ => {}
        }
    }
    Some((name?, description?))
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
                };
                if folder_problem(&name) {
                    skill.problem = Some("name".into());
                    return skill;
                }
                let metadata = match std::fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        skill.problem = Some("unreadable".into());
                        return skill;
                    }
                };
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    skill.problem = Some("not_a_folder".into());
                    return skill;
                }
                match user_files::read_bounded(&path.join(FILE_NAME), MAX_SKILL_HEADER) {
                    Err(reason) => skill.problem = Some(reason),
                    Ok((text, _)) => match frontmatter(&text) {
                        None => skill.problem = Some("frontmatter".into()),
                        Some((declared, description)) => {
                            if declared != name || description.chars().count() > MAX_DESCRIPTION {
                                skill.problem = Some("frontmatter".into());
                            } else {
                                skill.description = description;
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
            if let Some((_, description)) = frontmatter(text) {
                skills.push(Installed {
                    name: (*name).to_owned(),
                    description,
                    problem: None,
                    bundled: true,
                });
            }
        }
        for (name, description, _) in self.plugin_skills() {
            if !skills.iter().any(|skill| skill.name == name) {
                skills.push(Installed {
                    name,
                    description,
                    problem: None,
                    bundled: false,
                });
            }
        }
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        skills
    }

    fn plugin_skills(&self) -> Vec<(String, String, String)> {
        self.dir
            .parent()
            .map(|data_dir| super::plugins::Plugins::at(data_dir).skills())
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
        let skills = self
            .installed()
            .into_iter()
            .map(|skill| {
                json!({
                    "name": skill.name,
                    "description": skill.description,
                    "enabled": readable && skill.problem.is_none() && !disabled.contains(&skill.name),
                    "problem": skill.problem,
                    "bundled": skill.bundled,
                })
            })
            .collect::<Vec<_>>();
        json!({"folder": self.dir, "skills": skills, "notice": notice})
    }

    /// What the prompt gets: the enabled skills that fit the budget, and the ones it had to leave
    /// out (disabled skills are the user's choice, not a skip). A broken choice file means none.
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
        Ok(self.list())
    }

    /// One skill's text, by name only: the path is built here, never taken from the model.
    pub fn read(&self, name: &str) -> Result<Value, String> {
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
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            if let Some((_, text)) = self.bundled.iter().find(|(bundled, _)| *bundled == name) {
                return Ok(json!({"name": name, "content": text, "truncated": false}));
            }
            let (_, _, text) = self
                .plugin_skills()
                .into_iter()
                .find(|(skill, ..)| skill == name)
                .ok_or_else(not_listed)?;
            return Ok(json!({"name": name, "content": text, "truncated": false}));
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("That skill is not a folder".into());
        }
        let (text, truncated) = user_files::read_bounded(&path.join(FILE_NAME), MAX_SKILL_FILE)
            .map_err(|reason| match reason.as_str() {
                "symlink" => "The skill file is a link and is not followed".to_owned(),
                "not_utf8" => "The skill file is not valid UTF-8".to_owned(),
                _ => "The skill file is unreadable".to_owned(),
            })?;
        Ok(json!({"name": name, "content": text, "truncated": truncated}))
    }

    /// Every skill that can be used now, with its description and text. Turned off, broken or
    /// unreadable ones have no place here, and a broken choice file means none.
    fn usable(&self) -> Vec<(String, String, String)> {
        self.installed()
            .into_iter()
            .filter(|skill| skill.problem.is_none())
            .filter_map(|skill| {
                let read = self.read(&skill.name).ok()?;
                let text = read["content"].as_str()?.to_owned();
                Some((skill.name, skill.description, text))
            })
            .collect()
    }

    /// The `/` commands that start the skills, on any harness: each body is the skill's text and
    /// then what the user typed. A skill the user turned off has none.
    pub fn skill_commands(&self) -> Vec<Value> {
        self.usable()
            .into_iter()
            .map(|(name, description, text)| {
                json!({
                    "name": name,
                    "description": description,
                    "body": format!("{}\n\n## The task\n\n$ARGUMENTS", without_frontmatter(&text)),
                    "problem": null,
                })
            })
            .collect()
    }

    /// A plugin folder in the data directory holding the enabled skills, for the Claude CLI's
    /// `--plugin-dir`, so the user's `~/.claude` stays untouched. It is rewritten only when its
    /// text changed. `None` when no skill is on or the folder cannot be written: the chat still
    /// starts, and the `/` command still works.
    ///
    /// Each copy keeps only the name, the description and the instructions. Other frontmatter means
    /// something to Claude Code (`allowed-tools`, `hooks`), and a skill must not add authority on one
    /// harness that it does not have on another.
    pub fn claude_plugin_dir(&self) -> Option<PathBuf> {
        let root = self.dir.parent()?.join("claude-plugin");
        let manifest = json!({
            "name": "ai-bridge",
            "description": "The skills of AI Bridge",
        });
        let write = |path: &Path, text: &str| -> std::io::Result<()> {
            if std::fs::read(path).is_ok_and(|bytes| bytes == text.as_bytes()) {
                return Ok(());
            }
            std::fs::create_dir_all(path.parent().unwrap_or(&root))?;
            // Two windows can start chats together; neither may leave the other half a file.
            let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
            std::fs::write(&temp, text)?;
            std::fs::rename(&temp, path).inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })
        };
        let usable = self.usable();
        let folders = root.join("skills");
        if let Ok(entries) = std::fs::read_dir(&folders) {
            for entry in entries.filter_map(Result::ok) {
                let name = entry.file_name();
                if !usable.iter().any(|(usable, ..)| name == usable.as_str()) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        if usable.is_empty() {
            return None;
        }
        for (name, description, text) in &usable {
            let copy = format!(
                "---\nname: {name}\ndescription: {}\n---\n\n{}\n",
                json!(description),
                without_frontmatter(text)
            );
            if let Err(error) = write(&folders.join(name).join(FILE_NAME), &copy) {
                tracing::warn!("Could not write the skill {name}: {error}");
                return None;
            }
        }
        if let Err(error) = write(
            &root.join(".claude-plugin").join("plugin.json"),
            &manifest.to_string(),
        ) {
            tracing::warn!("Could not write the skills plugin: {error}");
            return None;
        }
        Some(root)
    }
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
        assert_eq!(names(&loaded), ["develop-with-subagents"]);
        let listed = skills.list();
        assert_eq!(listed["skills"][0]["bundled"], json!(true));
        assert_eq!(listed["skills"][0]["enabled"], json!(true));
        assert!(skills.read("develop-with-subagents").unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("delegate_task"));
        assert!(!skills.folder().exists());

        skills.set_enabled("develop-with-subagents", false).unwrap();
        assert!(skills.for_prompt().0.is_empty());
        assert_eq!(
            skills.read("develop-with-subagents").unwrap_err(),
            not_listed()
        );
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
        assert_eq!(skills.list()["skills"][0]["bundled"], json!(false));
        assert_eq!(skills.for_prompt().0[0]["description"], json!("My own way"));
        let commands = skills.skill_commands();
        assert_eq!(commands[0]["description"], json!("My own way"));
        assert_eq!(
            commands[0]["body"],
            json!("Mine.\n\n## The task\n\n$ARGUMENTS")
        );
    }

    #[test]
    fn the_command_body_is_the_skill_without_frontmatter_and_ends_with_the_task() {
        let home = tempfile::tempdir().unwrap();
        let commands = Skills::new(&Paths::new(home.path())).skill_commands();
        let body = commands[0]["body"].as_str().unwrap();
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
            let (declared, description) = frontmatter(text).unwrap();
            assert_eq!(declared, *name);
            assert!(!description.contains(": "), "{description}");
            assert!(description.chars().count() <= MAX_DESCRIPTION);
            assert!(text.len() <= MAX_SKILL_FILE);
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
}
