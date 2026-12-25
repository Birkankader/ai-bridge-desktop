//! Team templates: saved choices of agents, how many of their tasks work at once, and an optional plan
//! skeleton, for the built-in agent's plans of tasks. The skeleton's steps fix who works and in which
//! order; its goal and a step's title and prompt may be left empty, and the lead writes them for the
//! message from the step's agent.
//!
//! Global only, in `~/.ai-bridge/native-team-templates.json`: a project is never read, so repository
//! text cannot become a team the user picks. A template grants nothing. Picked in the composer, it is
//! attached to that one message as a snapshot the lead reads as the user's choice; the plan it leads
//! to is still checked and shown on its card, and approvals, the sandbox and hooks apply as always.
//! A file that cannot be read means no templates and a notice, and it is never rewritten until the
//! user saves a template; that save keeps the unreadable bytes beside it as
//! `native-team-templates.json.bad`.
//!
//! `color` and `icon` give a team its look, from the lists in `identity`. A save refuses a value the
//! app does not know; one already in the file is dropped on read, never a reason the file is broken.
use super::identity;
use super::task_plan::{self, Plan, Rules};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const FILE: &str = "native-team-templates.json";
const SCHEMA_VERSION: u64 = 1;
pub const MAX_TEMPLATES: usize = 50;
const MAX_NAME: usize = 80;
const MAX_DESCRIPTION: usize = 500;
const MAX_AGENTS: usize = 16;
const MAX_AGENT_NAME: usize = 64;
const MAX_ID: usize = 64;
/// A larger file is not read at all.
const MAX_FILE: u64 = 1024 * 1024;
const UNREADABLE: &str = "The team templates could not be read, so none are offered. Saving a template replaces the file and keeps the old one as native-team-templates.json.bad.";
const NOT_VALID: &str = "The team templates are not valid, so none are offered. Saving a template replaces the file and keeps the old one as native-team-templates.json.bad.";

pub struct Teams {
    file: PathBuf,
    /// Every write of the file: a save, a delete and an agent's rename.
    gate: Mutex<()>,
}

/// What renaming an agent did to the templates: the file's bytes before, for [`Teams::put_back`],
/// and the templates that changed (`id`, `name`).
pub struct Renamed {
    pub before: Vec<u8>,
    pub templates: Vec<Value>,
}

/// Why the file gave no templates: it is not there, or it is there and this version cannot use it.
enum Loaded {
    Templates(Vec<Value>),
    Broken(String),
}

fn text(
    object: &Map<String, Value>,
    key: &str,
    max: usize,
    required: bool,
) -> Result<String, String> {
    let value = match object.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(_) => return Err(format!("{key} must be text.")),
    };
    if required && value.is_empty() {
        return Err(format!("A team template needs a {key}."));
    }
    if value.chars().count() > max || value.contains('\0') {
        return Err(format!("{key} must have at most {max} characters."));
    }
    Ok(value)
}

fn agent_names(object: &Map<String, Value>) -> Result<Vec<String>, String> {
    let listed = match object.get("agents") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Array(items)) => items,
        Some(_) => return Err("The subagents must be a list.".into()),
    };
    let mut agents = Vec::new();
    for item in listed {
        let name = item
            .as_str()
            .ok_or("Each subagent must be named by text.")?
            .trim();
        if name.is_empty() || name.chars().count() > MAX_AGENT_NAME {
            return Err(format!(
                "A subagent name must have 1 to {MAX_AGENT_NAME} characters."
            ));
        }
        if !agents.iter().any(|known: &String| known == name) {
            agents.push(name.to_owned());
        }
    }
    if agents.len() > MAX_AGENTS {
        return Err(format!("A team has at most {MAX_AGENTS} subagents."));
    }
    Ok(agents)
}

fn max_parallel(object: &Map<String, Value>) -> Result<Option<u32>, String> {
    let limit = super::delegation::concurrency::MAX;
    match object.get("maxParallel") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|value| (1..=u64::from(limit)).contains(value))
            .map(|value| Some(value as u32))
            .ok_or_else(|| format!("Tasks at once must be from 1 to {limit}.")),
    }
}

/// The plan skeleton in the tool's own shape, without what belongs to one chat: no step is locked,
/// and the number at once is the template's.
fn skeleton(object: &Map<String, Value>) -> Result<Option<Plan>, String> {
    let Some(value) = object.get("plan").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let mut plan: Plan = serde_json::from_value(value.clone())
        .map_err(|error| format!("The plan skeleton is not a plan: {error}"))?;
    plan.max_parallel = None;
    for step in &mut plan.steps {
        step.locked = false;
    }
    Ok(Some(plan))
}

/// The error of a save that one step of the skeleton caused starts with `[step <id>] ` (a step id is
/// letters, digits, - and _), then the sentence; an error about anything else is the sentence alone.
/// The webview reads the prefix with `parseTeamStepError` (`webview/src/shared/native-teams.ts`) to
/// show the message under that step. The answer's shape is unchanged: it is still one error string.
fn step_error(step: Option<&str>, message: &str) -> String {
    match step {
        Some(id) => format!("[step {id}] {message}"),
        None => message.to_owned(),
    }
}

/// One stored template as the file holds it. The file's own templates are read without the agents
/// that exist now, which change outside it; a turn names the ones that are not there.
fn stored(value: &Value) -> Result<Value, String> {
    let object = value
        .as_object()
        .ok_or("A team template must be an object.")?;
    let id = text(object, "id", MAX_ID, true)?;
    let name = text(object, "name", MAX_NAME, true)?;
    let description = text(object, "description", MAX_DESCRIPTION, false)?;
    let agents = agent_names(object)?;
    let parallel = max_parallel(object)?;
    let plan = skeleton(object)?;
    if plan
        .as_ref()
        .is_some_and(|plan| plan.steps.len() > task_plan::MAX_STEPS)
    {
        return Err(format!(
            "A plan skeleton has at most {} steps.",
            task_plan::MAX_STEPS
        ));
    }
    let mut template = json!({"id":id,"name":name,"description":description,"agents":agents,"createdAt":object.get("createdAt").cloned().unwrap_or(Value::Null),"updatedAt":object.get("updatedAt").cloned().unwrap_or(Value::Null)});
    if let Some(parallel) = parallel {
        template["maxParallel"] = json!(parallel);
    }
    if let Some(plan) = plan {
        template["plan"] = json!(plan);
    }
    // A look the app does not know is dropped, never a reason the file cannot be used.
    if let Some(color) = object
        .get("color")
        .and_then(Value::as_str)
        .and_then(identity::color)
    {
        template["color"] = json!(color);
    }
    if let Some(icon) = object
        .get("icon")
        .and_then(Value::as_str)
        .and_then(identity::icon)
    {
        template["icon"] = json!(icon);
    }
    Ok(template)
}

/// Whether a template names this agent, in its list or on a step of its plan.
fn names_agent(template: &Value, agent: &str) -> bool {
    template["agents"]
        .as_array()
        .is_some_and(|agents| agents.iter().any(|known| known == agent))
        || template["plan"]["steps"]
            .as_array()
            .is_some_and(|steps| steps.iter().any(|step| step["agent"] == agent))
}

impl Teams {
    pub fn new(paths: &crate::Paths) -> Self {
        Self {
            file: paths.data_dir().join(FILE),
            gate: Mutex::new(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The templates that name this agent (`id`, `name`). None when the file cannot be read.
    pub fn naming(&self, agent: &str) -> Vec<Value> {
        match self.load() {
            Loaded::Templates(templates) => templates
                .iter()
                .filter(|template| names_agent(template, agent))
                .map(|template| json!({"id":template["id"],"name":template["name"]}))
                .collect(),
            Loaded::Broken(_) => vec![],
        }
    }

    /// The agent `old` is now called `new`: every template that names it, in its list or on a step,
    /// names the new name. `None` when no template named it, or when the file cannot be read, which
    /// is never rewritten here.
    pub fn rename_agent(&self, old: &str, new: &str) -> Result<Option<Renamed>, String> {
        let _guard = self.lock();
        let Loaded::Templates(mut templates) = self.load() else {
            return Ok(None);
        };
        let now = crate::time::iso_now();
        let mut changed = Vec::new();
        for template in &mut templates {
            if !names_agent(template, old) {
                continue;
            }
            let mut agents = Vec::<Value>::new();
            for agent in template["agents"].as_array().cloned().unwrap_or_default() {
                let agent = if agent == old { json!(new) } else { agent };
                if !agents.contains(&agent) {
                    agents.push(agent);
                }
            }
            template["agents"] = json!(agents);
            // `get_mut`, not `[]`: indexing to write would add a `plan` to a template that has none.
            if let Some(steps) = template
                .get_mut("plan")
                .and_then(|plan| plan.get_mut("steps"))
                .and_then(Value::as_array_mut)
            {
                for step in steps.iter_mut().filter(|step| step["agent"] == old) {
                    step["agent"] = json!(new);
                }
            }
            template["updatedAt"] = json!(now);
            changed.push(json!({"id":template["id"],"name":template["name"]}));
        }
        if changed.is_empty() {
            return Ok(None);
        }
        let before = std::fs::read(&self.file)
            .map_err(|_| "The team templates could not be read again.".to_owned())?;
        self.write(&templates)?;
        Ok(Some(Renamed {
            before,
            templates: changed,
        }))
    }

    /// Writes back the bytes [`Teams::rename_agent`] replaced, when a rename has to be undone.
    pub fn put_back(&self, before: &[u8]) -> Result<(), String> {
        let _guard = self.lock();
        crate::settings::atomic_json::atomic_write_bytes(&self.file, before, false)
            .map_err(|_| "Team templates could not be saved.".to_owned())
    }

    fn load(&self) -> Loaded {
        match std::fs::metadata(&self.file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Loaded::Templates(vec![])
            }
            Err(_) => return Loaded::Broken(UNREADABLE.into()),
            Ok(metadata) if !metadata.is_file() || metadata.len() > MAX_FILE => {
                return Loaded::Broken(UNREADABLE.into())
            }
            Ok(_) => {}
        }
        let Ok(bytes) = std::fs::read(&self.file) else {
            return Loaded::Broken(UNREADABLE.into());
        };
        let Ok(document) = serde_json::from_slice::<Value>(&bytes) else {
            return Loaded::Broken(NOT_VALID.into());
        };
        if document["schemaVersion"].as_u64() != Some(SCHEMA_VERSION) {
            return Loaded::Broken(NOT_VALID.into());
        }
        let Some(listed) = document["templates"].as_array() else {
            return Loaded::Broken(NOT_VALID.into());
        };
        if listed.len() > MAX_TEMPLATES {
            return Loaded::Broken(NOT_VALID.into());
        }
        match listed.iter().map(stored).collect::<Result<Vec<_>, _>>() {
            Ok(templates) => Loaded::Templates(templates),
            Err(error) => Loaded::Broken(format!("{NOT_VALID} {error}")),
        }
    }

    /// What Settings and the composer show.
    pub fn view(&self) -> Value {
        match self.load() {
            Loaded::Templates(templates) => json!({"templates":templates}),
            Loaded::Broken(notice) => json!({"templates":[],"notice":notice}),
        }
    }

    fn write(&self, templates: &[Value]) -> Result<(), String> {
        let parent = self.file.parent().ok_or("Team templates have no folder.")?;
        std::fs::create_dir_all(parent).map_err(|_| "Team templates could not be saved.")?;
        let bytes = serde_json::to_vec_pretty(
            &json!({"schemaVersion":SCHEMA_VERSION,"templates":templates}),
        )
        .map_err(|_| "Team templates could not be saved.")?;
        crate::settings::atomic_json::atomic_write_bytes(&self.file, &bytes, false)
            .map_err(|_| "Team templates could not be saved.".to_owned())
    }

    /// The templates a save starts from. A file this version cannot use is replaced only by this
    /// explicit save, and only once its bytes are kept aside.
    fn for_save(&self) -> Result<Vec<Value>, String> {
        match self.load() {
            Loaded::Templates(templates) => Ok(templates),
            Loaded::Broken(_) => {
                let aside = self.file.with_extension("json.bad");
                std::fs::copy(&self.file, &aside).map_err(|_| {
                    "The unreadable team templates could not be kept aside, so nothing was saved."
                        .to_owned()
                })?;
                Ok(vec![])
            }
        }
    }

    /// The user's save of one template, new when `id` is absent. `rules` holds the agents that are
    /// enabled now: a template names only those, and its skeleton passes the plan's own checks.
    pub fn save(&self, payload: &Value, rules: &Rules) -> Result<Value, String> {
        let _guard = self.lock();
        let object = payload
            .as_object()
            .ok_or("A team template must be an object.")?;
        let name = text(object, "name", MAX_NAME, true)?;
        let description = text(object, "description", MAX_DESCRIPTION, false)?;
        let color = identity::requested(object.get("color"), "color")?;
        let icon = identity::requested(object.get("icon"), "icon")?;
        let agents = agent_names(object)?;
        for agent in &agents {
            if !rules.agents.iter().any(|(known, _)| known == agent) {
                return Err(format!(
                    "The subagent \"{agent}\" is not one of the enabled subagents."
                ));
            }
        }
        let parallel = max_parallel(object)?;
        let mut plan = skeleton(object)?;
        if let Some(plan) = plan.as_mut() {
            let mut located = None;
            task_plan::check_skeleton(plan, rules, &mut located).map_err(|error| {
                step_error(
                    located.as_deref(),
                    &format!("The plan skeleton cannot be used: {error}"),
                )
            })?;
            if let Some(step) = plan.steps.iter().find(|step| {
                step.agent
                    .as_ref()
                    .is_some_and(|agent| !agents.contains(agent))
            }) {
                return Err(step_error(
                    Some(&step.id),
                    &format!(
                        "Step {} uses the subagent \"{}\", which is not one of this team's subagents.",
                        step.id,
                        step.agent.as_deref().unwrap_or_default()
                    ),
                ));
            }
        }
        let mut templates = self.for_save()?;
        let lowered = name.to_lowercase();
        let id = object.get("id").and_then(Value::as_str).map(str::to_owned);
        let at = match &id {
            Some(id) => Some(
                templates
                    .iter()
                    .position(|template| template["id"] == json!(id))
                    .ok_or("This team template no longer exists.")?,
            ),
            None => None,
        };
        if templates.iter().enumerate().any(|(index, template)| {
            Some(index) != at
                && template["name"]
                    .as_str()
                    .is_some_and(|other| other.to_lowercase() == lowered)
        }) {
            return Err(format!("A team template named \"{name}\" already exists."));
        }
        if at.is_none() && templates.len() >= MAX_TEMPLATES {
            return Err(format!("At most {MAX_TEMPLATES} team templates are kept."));
        }
        let now = crate::time::iso_now();
        let created = at.map_or_else(|| json!(now), |at| templates[at]["createdAt"].clone());
        let mut template = json!({"id":id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),"name":name,"description":description,"agents":agents,"createdAt":created,"updatedAt":now});
        if let Some(parallel) = parallel {
            template["maxParallel"] = json!(parallel);
        }
        if let Some(plan) = plan {
            template["plan"] = json!(plan);
        }
        if let Some(color) = color {
            template["color"] = json!(color);
        }
        if let Some(icon) = icon {
            template["icon"] = json!(icon);
        }
        match at {
            Some(at) => templates[at] = template.clone(),
            None => templates.push(template.clone()),
        }
        self.write(&templates)?;
        Ok(json!({"template":template,"templates":templates}))
    }

    pub fn delete(&self, id: &str) -> Result<Value, String> {
        let _guard = self.lock();
        let mut templates = match self.load() {
            Loaded::Templates(templates) => templates,
            Loaded::Broken(notice) => return Err(notice),
        };
        let at = templates
            .iter()
            .position(|template| template["id"] == json!(id))
            .ok_or("This team template no longer exists.")?;
        templates.remove(at);
        self.write(&templates)?;
        Ok(self.view())
    }

    /// What one message carries: the template as it is now, the agents of it that are not enabled
    /// any more, and the number at once within today's Subagents at once.
    pub fn resolve(&self, id: &str, rules: &Rules) -> Result<Value, String> {
        let templates = match self.load() {
            Loaded::Templates(templates) => templates,
            Loaded::Broken(notice) => return Err(notice),
        };
        let template = templates
            .into_iter()
            .find(|template| template["id"] == json!(id))
            .ok_or("The team template picked for this message no longer exists.")?;
        let mut named =
            serde_json::from_value::<Vec<String>>(template["agents"].clone()).unwrap_or_default();
        for step in template["plan"]["steps"].as_array().into_iter().flatten() {
            if let Some(agent) = step["agent"].as_str() {
                if !named.iter().any(|known| known == agent) {
                    named.push(agent.to_owned());
                }
            }
        }
        let unavailable = named
            .into_iter()
            .filter(|agent| !rules.agents.iter().any(|(known, _)| known == agent))
            .collect::<Vec<_>>();
        let mut team = json!({"type":"team","id":template["id"],"name":template["name"],"agents":template["agents"],"unavailable":unavailable});
        if let Some(parallel) = template["maxParallel"].as_u64() {
            team["maxParallel"] = json!(parallel.min(u64::from(rules.parallel)));
        }
        if !template["plan"].is_null() {
            team["plan"] = template["plan"].clone();
        }
        // The look it had, so the chip on a sent message keeps it after the template changes.
        for key in ["color", "icon"] {
            if template[key].is_string() {
                team[key] = template[key].clone();
            }
        }
        Ok(team)
    }
}

/// Whether a skeleton leaves its goal or a step's title or prompt for the lead to write.
fn has_blanks(plan: &Value) -> bool {
    let blank = |value: &Value| value.as_str().is_none_or(|text| text.trim().is_empty());
    blank(&plan["goal"])
        || plan["steps"].as_array().is_some_and(|steps| {
            steps
                .iter()
                .any(|step| blank(&step["title"]) || blank(&step["prompt"]))
        })
}

/// The text the model reads for a team attached to a message. The template's texts are the user's,
/// written in Settings or on a plan card, so they direct the work; they cannot change any authority.
pub(crate) fn message_text(team: &Value) -> String {
    let name = serde_json::to_string(team["name"].as_str().unwrap_or("team")).unwrap_or_default();
    let list = |value: &Value| {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let agents = list(&team["agents"]);
    let mut lines = vec![
        format!("<team template={name}>"),
        "The user picked this team for the message above. It is a choice of who works on it, not a permission: every approval, the sandbox and the hooks apply as always.".to_owned(),
        if agents.is_empty() {
            "Agents: the general agent.".to_owned()
        } else {
            format!("Agents: {agents}.")
        },
    ];
    let unavailable = list(&team["unavailable"]);
    if !unavailable.is_empty() {
        lines.push(format!(
            "Not available now (turned off or removed), so leave them out: {unavailable}."
        ));
    }
    if let Some(parallel) = team["maxParallel"].as_u64() {
        lines.push(format!("At most {parallel} tasks at once."));
    }
    if team["plan"].is_object() {
        lines.push("Propose the work with propose_task_plan, starting from this plan skeleton and changing it to fit the message:".to_owned());
        lines.push(serde_json::to_string(&team["plan"]).unwrap_or_default());
        if has_blanks(&team["plan"]) {
            lines.push("An empty goal, title or prompt in the skeleton is yours to write for this message. For a step with an agent, write what that agent does here from the message and the agent's own description; keep the steps, their agents and their order.".to_owned());
        }
    } else {
        lines.push(
            "When the work splits into tasks, propose them with propose_task_plan using these agents."
                .to_owned(),
        );
    }
    lines.push("</team>".to_owned());
    lines.join("\n")
}

/// A team template as a review of a Bitbucket pull request takes it: one reviewer for each of its
/// enabled agents, in its order (its list, then the agents its steps name), at most `at_once` of
/// them reading at the same time.
pub struct ReviewTeam {
    /// Who reviews, as the saved review keeps it: `id`, `name`, `agents` (the ones that read),
    /// `unavailable` (the ones it names that are turned off or removed, left out; absent when none)
    /// and its look (`color`, `icon`) when it has one.
    pub snapshot: Value,
    /// The file of each agent that reads, as it is now.
    pub agents: Vec<super::agents::AgentFile>,
    /// The template's tasks at once within today's Subagents at once, or that setting alone.
    pub at_once: usize,
}

impl super::NativeRuntime {
    /// The team template `id` for a review of a pull request. An error when it no longer exists, the
    /// file cannot be read, or none of its agents is on: a team with no agent cannot review.
    pub fn review_team(&self, id: &str) -> Result<ReviewTeam, String> {
        let (rules, _) = self.plan_rules(vec![], false, None);
        let team = self.teams.resolve(id, &rules)?;
        let mut named: Vec<String> = team["agents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        for step in team["plan"]["steps"].as_array().into_iter().flatten() {
            if let Some(agent) = step["agent"].as_str() {
                if !named.iter().any(|known| known == agent) {
                    named.push(agent.to_owned());
                }
            }
        }
        let mut agents = Vec::new();
        let mut unavailable = Vec::new();
        for name in named {
            match self.agents.enabled(&name, None) {
                Ok(agent) => agents.push(agent),
                Err(_) => unavailable.push(name),
            }
        }
        let name = team["name"].as_str().unwrap_or_default();
        if agents.is_empty() {
            return Err(format!(
                "The team \"{name}\" has no subagent that is on, so it cannot review. Add a subagent to it, or turn its subagents on, on the Teams tab."
            ));
        }
        let at_once = team["maxParallel"]
            .as_u64()
            .map_or(rules.parallel, |parallel| parallel as u32)
            .max(1) as usize;
        let mut snapshot = json!({
            "id": team["id"],
            "name": name,
            "agents": agents.iter().map(|agent| agent.name.as_str()).collect::<Vec<_>>(),
        });
        if !unavailable.is_empty() {
            snapshot["unavailable"] = json!(unavailable);
        }
        for key in ["color", "icon"] {
            if team[key].is_string() {
                snapshot[key] = team[key].clone();
            }
        }
        Ok(ReviewTeam {
            snapshot,
            agents,
            at_once,
        })
    }

    /// A save from Settings or a plan card, checked against the agents that are enabled now.
    pub fn save_team_template(&self, payload: &Value) -> Result<Value, String> {
        let (rules, _) = self.plan_rules(vec![], false, None);
        self.teams.save(payload, &rules)
    }

    /// A message's attachments with its team template read as it is now. A send names the template
    /// by id; the journal keeps what it was, so a later edit does not change an earlier message.
    pub fn resolve_team_attachments(
        &self,
        cwd: &str,
        attachments: &[Value],
    ) -> Result<Vec<Value>, String> {
        if !attachments
            .iter()
            .any(|attachment| attachment["type"] == "team")
        {
            return Ok(attachments.to_vec());
        }
        let (rules, _) = self.plan_rules(vec![], false, Some(std::path::Path::new(cwd)));
        attachments
            .iter()
            .map(|attachment| {
                if attachment["type"] != "team" {
                    return Ok(attachment.clone());
                }
                let id = attachment["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .ok_or("The team attachment names no template.")?;
                self.teams.resolve(id, &rules)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn teams(home: &Path) -> Teams {
        Teams::new(&crate::Paths::new(home))
    }

    fn rules() -> Rules {
        Rules {
            agents: vec![("crs-reviewer".into(), true), ("postgis".into(), false)],
            locked: vec![],
            parallel: 3,
            plan_mode: false,
        }
    }

    fn plan_skeleton() -> Value {
        json!({"goal":"Review the map","max_parallel":2,"steps":[
            {"id":"crs","title":"Check projections","agent":"crs-reviewer","prompt":"Check","locked":true},
            {"id":"sql","title":"Index","agent":"postgis","prompt":"Index","depends_on":["crs"]},
        ]})
    }

    #[test]
    fn a_template_is_saved_updated_and_deleted() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        assert_eq!(teams.view(), json!({"templates":[]}));
        let saved = teams
            .save(
                &json!({"name":" GIS review ","agents":["postgis","crs-reviewer","postgis"],"maxParallel":2,"plan":plan_skeleton()}),
                &rules(),
            )
            .unwrap();
        let template = &saved["template"];
        assert_eq!(template["name"], "GIS review");
        assert_eq!(template["agents"], json!(["postgis", "crs-reviewer"]));
        // A chat's lock and the skeleton's own number at once are not kept; the read-only agent's
        // step only reads, as the plan's check makes it.
        assert_eq!(template["plan"]["steps"][0]["locked"], false);
        assert_eq!(template["plan"]["steps"][0]["read_only"], true);
        assert!(template["plan"].get("max_parallel").is_none());
        let id = template["id"].as_str().unwrap().to_owned();

        let renamed = teams
            .save(
                &json!({"id":id,"name":"Review","agents":["postgis"]}),
                &rules(),
            )
            .unwrap();
        assert_eq!(renamed["templates"].as_array().unwrap().len(), 1);
        assert_eq!(renamed["template"]["createdAt"], template["createdAt"]);
        assert!(renamed["template"].get("plan").is_none());
        assert!(teams
            .save(&json!({"name":"review"}), &rules())
            .unwrap_err()
            .contains("already exists"));
        assert_eq!(teams.delete(&id).unwrap(), json!({"templates":[]}));
        assert!(teams.delete(&id).unwrap_err().contains("no longer exists"));
    }

    #[test]
    fn a_save_error_names_the_step_it_concerns() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        let error = |plan: Value, agents: Value| {
            teams
                .save(&json!({"name":"x","agents":agents,"plan":plan}), &rules())
                .unwrap_err()
        };
        let mut unknown = plan_skeleton();
        unknown["steps"][1]["agent"] = json!("ghost");
        let message = error(unknown, json!(["postgis", "crs-reviewer"]));
        assert!(message.starts_with("[step sql] "), "{message}");
        let mut missing = plan_skeleton();
        missing["steps"][1]["depends_on"] = json!(["nope"]);
        let message = error(missing, json!(["postgis", "crs-reviewer"]));
        assert!(message.starts_with("[step sql] "), "{message}");
        let message = error(plan_skeleton(), json!(["postgis"]));
        assert!(message.starts_with("[step crs] "), "{message}");
        let mut empty = plan_skeleton();
        empty["steps"] = json!([]);
        let message = error(empty, json!(["postgis"]));
        assert!(!message.starts_with("[step"), "{message}");
        let message = teams.save(&json!({"name":"  "}), &rules()).unwrap_err();
        assert!(!message.starts_with("[step"), "{message}");
    }

    #[test]
    fn a_template_names_only_enabled_agents_and_a_skeleton_that_can_run() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        assert!(teams
            .save(&json!({"name":"x","agents":["nobody"]}), &rules())
            .unwrap_err()
            .contains("not one of the enabled subagents"));
        let mut circle = plan_skeleton();
        circle["steps"][0]["depends_on"] = json!(["sql"]);
        assert!(teams
            .save(
                &json!({"name":"x","agents":["postgis","crs-reviewer"],"plan":circle}),
                &rules()
            )
            .unwrap_err()
            .contains("circle"));
        assert!(teams
            .save(
                &json!({"name":"x","agents":["postgis"],"plan":plan_skeleton()}),
                &rules()
            )
            .unwrap_err()
            .contains("not one of this team's subagents"));
        assert!(teams
            .save(&json!({"name":"x","maxParallel":9}), &rules())
            .unwrap_err()
            .contains("from 1 to 8"));
        assert!(teams.save(&json!({"name":"  "}), &rules()).is_err());
        assert!(!home.path().join(".ai-bridge").join(FILE).exists());
    }

    #[test]
    fn an_unreadable_file_offers_nothing_and_is_kept_aside_by_the_next_save() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        let file = home.path().join(".ai-bridge").join(FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"{ not json").unwrap();
        let view = teams.view();
        assert_eq!(view["templates"], json!([]));
        assert!(view["notice"].as_str().unwrap().contains("not valid"));
        // Nothing but the user's save touches it: not a view, not a delete, not a message.
        assert!(teams.delete("any").is_err());
        assert!(teams.resolve("any", &rules()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
        teams.save(&json!({"name":"Fresh"}), &rules()).unwrap();
        assert_eq!(
            std::fs::read(file.with_extension("json.bad")).unwrap(),
            b"{ not json"
        );
        assert_eq!(teams.view()["templates"][0]["name"], "Fresh");
        // A file of another version, or with a template this version cannot read, is not valid either.
        std::fs::write(&file, br#"{"schemaVersion":2,"templates":[]}"#).unwrap();
        assert!(teams.view()["notice"].is_string());
        std::fs::write(&file, br#"{"schemaVersion":1,"templates":[{"id":"a","name":"A","plan":{"goal":"g","steps":[],"extra":1}}]}"#).unwrap();
        assert!(teams.view()["notice"].is_string());
    }

    #[test]
    fn a_message_carries_the_template_as_it_is_now() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        let saved = teams
            .save(
                &json!({"name":"GIS \"review\"","agents":["postgis","crs-reviewer"],"maxParallel":8,"plan":plan_skeleton()}),
                &rules(),
            )
            .unwrap();
        let id = saved["template"]["id"].as_str().unwrap();
        // The reviewer was turned off since, and Subagents at once is 3 now.
        let now = Rules {
            agents: vec![("postgis".into(), false)],
            ..rules()
        };
        let team = teams.resolve(id, &now).unwrap();
        assert_eq!(team["type"], "team");
        assert_eq!(team["unavailable"], json!(["crs-reviewer"]));
        assert_eq!(team["maxParallel"], 3);
        let text = message_text(&team);
        assert!(
            text.starts_with("<team template=\"GIS \\\"review\\\"\">"),
            "{text}"
        );
        assert!(text.contains("Agents: postgis, crs-reviewer."));
        assert!(text.contains("leave them out: crs-reviewer."));
        assert!(text.contains("At most 3 tasks at once."));
        assert!(text.contains("propose_task_plan, starting from this plan skeleton"));
        assert!(text.contains("\"id\":\"sql\""));
        assert!(text.contains("not a permission"));
        assert!(teams
            .resolve("gone", &now)
            .unwrap_err()
            .contains("no longer exists"));
    }

    #[test]
    fn a_skeleton_may_leave_the_goal_titles_and_prompts_to_the_lead() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        let plan = json!({"goal":"  ","steps":[
            {"id":"step-1","title":"","agent":"postgis","prompt":""},
            {"id":"step-2","title":" Check ","agent":"crs-reviewer","prompt":"","depends_on":["step-1"]},
        ]});
        let saved = teams
            .save(
                &json!({"name":"Order","agents":["postgis","crs-reviewer"],"plan":plan}),
                &rules(),
            )
            .unwrap();
        let steps = &saved["template"]["plan"]["steps"];
        assert_eq!(saved["template"]["plan"]["goal"], "");
        assert_eq!(
            (steps[0]["title"].as_str(), steps[0]["prompt"].as_str()),
            (Some(""), Some(""))
        );
        assert_eq!(steps[1]["title"], "Check");
        // Everything else is still checked: the order, and the agents of the team.
        assert_eq!(steps[1]["depends_on"], json!(["step-1"]));
        let mut circle = saved["template"]["plan"].clone();
        circle["steps"][0]["depends_on"] = json!(["step-2"]);
        assert!(teams
            .save(
                &json!({"name":"Loop","agents":["postgis","crs-reviewer"],"plan":circle}),
                &rules()
            )
            .is_err());
        // The lead is told the blanks are its own to write.
        let id = saved["template"]["id"].as_str().unwrap();
        let text = message_text(&teams.resolve(id, &rules()).unwrap());
        assert!(text.contains("is yours to write"), "{text}");
        // A skeleton with every field written says nothing of blanks.
        let full = teams
            .save(
                &json!({"name":"Full","agents":["postgis","crs-reviewer"],"plan":plan_skeleton()}),
                &rules(),
            )
            .unwrap();
        let id = full["template"]["id"].as_str().unwrap();
        assert!(!message_text(&teams.resolve(id, &rules()).unwrap()).contains("is yours to write"));
    }

    #[test]
    fn a_template_keeps_a_known_look_refuses_an_unknown_one_and_drops_one_it_reads() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        let saved = teams
            .save(
                &json!({"name":"Look","agents":["postgis"],"color":"green","icon":"globe"}),
                &rules(),
            )
            .unwrap();
        assert_eq!(saved["template"]["color"], "green");
        assert_eq!(saved["template"]["icon"], "globe");
        let id = saved["template"]["id"].as_str().unwrap().to_owned();
        let team = teams.resolve(&id, &rules()).unwrap();
        assert_eq!(
            (team["color"].as_str(), team["icon"].as_str()),
            (Some("green"), Some("globe"))
        );

        // A save names only what the app knows.
        let wrong = teams
            .save(&json!({"name":"Other","color":"teal"}), &rules())
            .unwrap_err();
        assert!(wrong.contains("teal"), "{wrong}");
        assert!(teams
            .save(&json!({"name":"Other","icon":"unicorn"}), &rules())
            .is_err());
        // null means none.
        let plain = teams
            .save(
                &json!({"id":id,"name":"Look","agents":["postgis"],"color":null}),
                &rules(),
            )
            .unwrap();
        assert!(plain["template"].get("color").is_none());
        assert!(plain["template"].get("icon").is_none());

        // A look written by something else that the app does not know is dropped, and the template
        // is still offered.
        let file = crate::Paths::new(home.path()).data_dir().join(FILE);
        let mut document: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        document["templates"][0]["color"] = json!("teal");
        document["templates"][0]["icon"] = json!("map");
        std::fs::write(&file, serde_json::to_vec(&document).unwrap()).unwrap();
        let view = teams.view();
        assert_eq!(view["templates"].as_array().unwrap().len(), 1);
        assert!(view["templates"][0].get("color").is_none());
        assert_eq!(view["templates"][0]["icon"], "map");
        let team = teams.resolve(&id, &rules()).unwrap();
        assert!(team.get("color").is_none());
        assert_eq!(team["icon"], "map");
    }

    #[test]
    fn renaming_an_agent_renames_it_in_every_template_and_can_be_put_back() {
        let home = tempfile::tempdir().unwrap();
        let teams = teams(home.path());
        assert!(teams
            .rename_agent("postgis", "spatial-sql")
            .unwrap()
            .is_none());
        let both = teams
            .save(
                &json!({"name":"GIS review","agents":["postgis","crs-reviewer"],"plan":plan_skeleton()}),
                &rules(),
            )
            .unwrap();
        let rules_with_new = Rules {
            agents: vec![("crs-reviewer".into(), true), ("spatial-sql".into(), false)],
            ..rules()
        };
        teams
            .save(&json!({"name":"Other","agents":["crs-reviewer"]}), &rules())
            .unwrap();
        let planless = teams
            .save(&json!({"name":"No plan","agents":["postgis"]}), &rules())
            .unwrap();
        let file = crate::Paths::new(home.path()).data_dir().join(FILE);
        let naming = vec![
            json!({"id":both["template"]["id"],"name":"GIS review"}),
            json!({"id":planless["template"]["id"],"name":"No plan"}),
        ];
        assert_eq!(teams.naming("postgis"), naming);
        let before = std::fs::read(&file).unwrap();

        let renamed = teams
            .rename_agent("postgis", "spatial-sql")
            .unwrap()
            .unwrap();
        assert_eq!(renamed.before, before);
        assert_eq!(renamed.templates, naming);
        let view = teams.view();
        assert!(view.get("notice").is_none(), "{view}");
        let template = &view["templates"][0];
        assert_eq!(template["agents"], json!(["spatial-sql", "crs-reviewer"]));
        assert_eq!(template["plan"]["steps"][1]["agent"], "spatial-sql");
        assert_eq!(view["templates"][1]["agents"], json!(["crs-reviewer"]));
        // A template without a plan gets none.
        assert_eq!(view["templates"][2]["agents"], json!(["spatial-sql"]));
        assert!(view["templates"][2].get("plan").is_none());
        assert!(teams.naming("postgis").is_empty());
        // The renamed template still resolves with the new name enabled.
        let id = template["id"].as_str().unwrap();
        assert_eq!(
            teams.resolve(id, &rules_with_new).unwrap()["unavailable"],
            json!([])
        );

        teams.put_back(&renamed.before).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), before);

        // Renaming onto a name the template already has keeps one.
        let merged = teams
            .rename_agent("postgis", "crs-reviewer")
            .unwrap()
            .unwrap();
        assert_eq!(merged.templates.len(), 2);
        assert_eq!(
            teams.view()["templates"][0]["agents"],
            json!(["crs-reviewer"])
        );

        // A file that cannot be read is never rewritten.
        std::fs::write(&file, b"{broken").unwrap();
        assert!(teams.rename_agent("crs-reviewer", "x").unwrap().is_none());
        assert!(teams.naming("crs-reviewer").is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), b"{broken");
    }
}
