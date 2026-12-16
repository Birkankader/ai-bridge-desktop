//! Tools the built-in agent loads when it needs them (`deferTools`, on unless the user turns it off).
//!
//! A root chat's requests carry the tools most turns use and `load_tools`. The rest wait behind it in
//! named groups: the screen, the delegation tools, the canvas, notes, memory, Jira and Bitbucket, the
//! chat search, MCP resources, the secret request, and each MCP server's tools. A group the model
//! loads, or one whose tool it calls by name, goes back where it stood in the full list and a new
//! `toolset_snapshot` is written. The chat keeps it until a summary takes away the history that used
//! it. The screen's helper program starts only when its group is loaded.
//!
//! A delegated child keeps its whole list: its parent and its agent's allow-list chose it.
use super::mcp::{computer_use, Route, ToolsetSnapshot};
use super::NativeRuntime;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const LOAD: &str = "load_tools";
/// The global setting, read from `~/.ai-bridge/settings.js` only.
pub const SETTING: &str = "deferTools";
pub const SCREEN: &str = "screen";
const SCREEN_SUMMARY: &str =
    "see and control this computer: screenshots, the mouse, the keyboard and its windows";
/// The most tool names one group's line lists before it says how many more there are.
const LISTED: usize = 16;

/// The built-in tools that wait, by group: its name, its tools and what they are for.
const NATIVE: &[(&str, &[&str], &str)] = &[
    (
        "tasks",
        &[
            "delegate_task",
            "wait_for_tasks",
            "follow_up_task",
            "apply_task_result",
            "merge_task_results",
            "cancel_task",
            "propose_task_plan",
        ],
        "give work to child agents in worktrees of their own, propose a plan of tasks, and wait for, continue, merge, apply or cancel them",
    ),
    (
        "canvas",
        &["canvas_write", "canvas_edit", "canvas_read"],
        "write, change and read documents on the canvas beside the chat",
    ),
    (
        "notes",
        &["add_note", "read_notes"],
        "add to and read the user's notes of this folder",
    ),
    (
        "memory",
        &["set_memory", "delete_memory"],
        "save or delete an entry of the user's memory",
    ),
    (
        "jira",
        &["atlassian_tools", "atlassian_run"],
        "find and run the Jira and Bitbucket tools",
    ),
    ("chats", &["search_chats"], "search this project's earlier chats"),
    (
        "resources",
        &["list_mcp_resources", "read_mcp_resource"],
        "list and read the resources the MCP servers offer",
    ),
    (
        "secrets",
        &["request_secret"],
        "ask the user for a secret value that never enters the chat",
    ),
];

/// Tools held back together, and what the model is told about them.
#[derive(Clone, Debug)]
pub struct Group {
    pub id: String,
    summary: String,
    /// The tools' own names; an MCP tool's name on its server, which says more than the name the
    /// model calls it by.
    names: Vec<String>,
    definitions: Vec<Value>,
    /// The screen: its server starts when the group is loaded, so its tools are not known before.
    connect: bool,
}

/// A turn's held-back groups, and the order of the full list their tools go back into.
#[derive(Clone, Debug, Default)]
pub struct Deferral {
    groups: Vec<Group>,
    order: Vec<String>,
}
impl Deferral {
    /// What a `toolset_snapshot` says is held back: each group with its tools.
    pub fn public(&self) -> Option<Value> {
        (!self.groups.is_empty()).then(|| {
            json!(self
                .groups
                .iter()
                .map(|group| json!({"group":group.id,"tools":group.names}))
                .collect::<Vec<_>>())
        })
    }
}

/// What one load did.
#[derive(Default)]
pub struct Loading {
    loaded: Vec<(String, Vec<String>)>,
    already: Vec<String>,
    unknown: Vec<String>,
    failed: Vec<(String, String)>,
    /// The screen was asked for: the caller starts its server, then calls [`screen_connected`].
    pub screen: bool,
}
impl Loading {
    /// Whether the tool list changed, so a new snapshot is on record before the next request.
    pub fn changed(&self) -> bool {
        !self.loaded.is_empty()
    }
    pub fn fail(&mut self, group: &str, error: String) {
        self.failed.push((group.to_owned(), error));
    }
    /// The tool result: what was loaded, and why anything else was not.
    pub fn response(&self, snapshot: &ToolsetSnapshot) -> (Value, bool) {
        let mut response = json!({
            "status": if self.loaded.is_empty() && self.already.is_empty() { "error" } else { "ok" },
            "loaded": self.loaded.iter().map(|(group, tools)| json!({"group":group,"tools":tools})).collect::<Vec<_>>(),
        });
        if !self.loaded.is_empty() {
            response["note"] = json!("These tools are offered from your next step on.");
        }
        if !self.already.is_empty() {
            response["alreadyLoaded"] = json!(self.already);
        }
        if !self.failed.is_empty() {
            response["failed"] = json!(self
                .failed
                .iter()
                .map(|(group, error)| json!({"group":group,"error":error}))
                .collect::<Vec<_>>());
        }
        if !self.unknown.is_empty() {
            response["unknown"] = json!(self.unknown);
            response["available"] = json!(snapshot
                .deferral
                .iter()
                .flat_map(|deferral| deferral.groups.iter().map(|group| group.id.clone()))
                .collect::<Vec<_>>());
        }
        let failed = self.loaded.is_empty() && self.already.is_empty();
        (response, failed)
    }
}

/// The group of an MCP server: its name in lower case, words joined by `-`, and never the name of a
/// built-in group.
fn server_group(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    while id.ends_with('-') {
        id.pop();
    }
    if id.is_empty() {
        return "mcp".to_owned();
    }
    if id == SCREEN || id == "mcp" || NATIVE.iter().any(|(group, ..)| *group == id) {
        id.insert_str(0, "mcp-");
    }
    id
}

fn route_group(route: &Route) -> String {
    if computer_use::owned(&route.server) {
        SCREEN.to_owned()
    } else {
        server_group(&route.server.name)
    }
}

fn native_group(name: &str) -> Option<&'static str> {
    NATIVE
        .iter()
        .find(|(_, tools, _)| tools.contains(&name))
        .map(|(group, ..)| *group)
}

/// The group a tool of the full list waits in; `None` for the tools every request carries.
fn group_of(routes: &BTreeMap<String, Route>, name: &str) -> Option<String> {
    match routes.get(name) {
        Some(route) => Some(route_group(route)),
        None => native_group(name).map(str::to_owned),
    }
}

fn name_of(definition: &Value) -> &str {
    definition["function"]["name"].as_str().unwrap_or_default()
}

/// The groups the chat has loaded since its last summary: the ones `load_tools` loaded and the ones
/// a tool was called from, so a chat that used a tool before this setting keeps it. A message that
/// brings a team loads the tasks, which the team is for.
pub fn loaded_in(records: &[Value], attachments: &[Value]) -> BTreeSet<String> {
    let mut loaded = BTreeSet::new();
    if attachments
        .iter()
        .any(|attachment| attachment["type"] == "team")
    {
        loaded.insert("tasks".to_owned());
    }
    // What a summary covers is out of the conversation; what it kept is still in it.
    let cut = records
        .iter()
        .rev()
        .find(|record| record["event"]["type"] == "compaction_committed")
        .and_then(|record| record["event"]["coveredThroughSeq"].as_u64());
    for record in records.iter().rev() {
        if let (Some(cut), Some(seq)) = (cut, record["seq"].as_u64()) {
            if seq <= cut {
                break;
            }
        }
        let event = &record["event"];
        if event["type"] != "tool_result" {
            continue;
        }
        if event["name"] == LOAD {
            for group in event["content"]["loaded"].as_array().into_iter().flatten() {
                if let Some(id) = group["group"].as_str() {
                    loaded.insert(id.to_owned());
                }
            }
            continue;
        }
        if let Some(server) = event["mcp"].as_object() {
            let id = if server.get("serverId").and_then(Value::as_str)
                == Some(computer_use::SERVER_ID)
            {
                SCREEN.to_owned()
            } else {
                server_group(
                    server
                        .get("serverName")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                )
            };
            loaded.insert(id);
            continue;
        }
        if let Some(group) = event["name"].as_str().and_then(native_group) {
            loaded.insert(group.to_owned());
        }
    }
    loaded
}

/// Holds back every group not in `loaded` and adds `load_tools` for them. `screen_waits` is a
/// screen that is on but was not started, so its group is offered with no tools known yet.
pub fn defer(snapshot: &mut ToolsetSnapshot, loaded: &BTreeSet<String>, screen_waits: bool) {
    let order = snapshot
        .definitions
        .iter()
        .map(|definition| name_of(definition).to_owned())
        .collect::<Vec<_>>();
    let mut groups: Vec<Group> = Vec::new();
    let mut kept = Vec::new();
    for definition in std::mem::take(&mut snapshot.definitions) {
        let name = name_of(&definition).to_owned();
        let Some(id) = group_of(&snapshot.routes, &name).filter(|id| !loaded.contains(id)) else {
            kept.push(definition);
            continue;
        };
        let route = snapshot.routes.get(&name);
        let at = match groups.iter().position(|group| group.id == id) {
            Some(at) => at,
            None => {
                let summary = match (route, native_group(&name)) {
                    (Some(route), _) => {
                        format!("the tools of the MCP server \"{}\"", route.server.name)
                    }
                    (None, Some(group)) => NATIVE
                        .iter()
                        .find(|(native, ..)| *native == group)
                        .map(|(.., summary)| (*summary).to_owned())
                        .unwrap_or_default(),
                    (None, None) => String::new(),
                };
                groups.push(Group {
                    id,
                    summary,
                    names: Vec::new(),
                    definitions: Vec::new(),
                    connect: false,
                });
                groups.len() - 1
            }
        };
        groups[at]
            .names
            .push(route.map_or_else(|| name.clone(), |route| route.original.clone()));
        groups[at].definitions.push(definition);
    }
    if screen_waits && !loaded.contains(SCREEN) && !groups.iter().any(|group| group.id == SCREEN) {
        groups.push(Group {
            id: SCREEN.to_owned(),
            summary: SCREEN_SUMMARY.to_owned(),
            names: Vec::new(),
            definitions: Vec::new(),
            connect: true,
        });
    }
    snapshot.definitions = kept;
    snapshot.deferral = Some(Deferral { groups, order });
    arrange(snapshot);
}

/// Puts the list in the order of the full one, the screen's tools last since their server may start
/// in the middle of a turn, and `load_tools` after them while anything waits. The same groups give
/// the same list whenever they were loaded, so the provider's cache still holds the next turn.
fn arrange(snapshot: &mut ToolsetSnapshot) {
    let ToolsetSnapshot {
        definitions,
        routes,
        deferral,
        ..
    } = snapshot;
    let Some(deferral) = deferral.as_ref() else {
        return;
    };
    definitions.retain(|definition| name_of(definition) != LOAD);
    definitions.sort_by_key(|definition| {
        let name = name_of(definition);
        let screen = routes
            .get(name)
            .is_some_and(|route| computer_use::owned(&route.server));
        let at = deferral.order.iter().position(|known| known == name);
        (screen, at.unwrap_or(usize::MAX))
    });
    if !deferral.groups.is_empty() {
        definitions.push(load_definition(&deferral.groups));
    }
    snapshot.seal();
}

fn load_definition(groups: &[Group]) -> Value {
    let mut description = String::from(
        "Load tools that are held back to keep each request small. Load a group when the task needs one of its tools: they are offered from your next step on and stay for the rest of this chat. Groups:",
    );
    for group in groups {
        description.push_str(&format!("\n- {}: {}", group.id, group.summary));
        if !group.names.is_empty() {
            let shown = group.names.iter().take(LISTED).cloned().collect::<Vec<_>>();
            let more = group.names.len().saturating_sub(LISTED);
            let more = if more > 0 {
                format!(", and {more} more")
            } else {
                String::new()
            };
            description.push_str(&format!(" ({}{more})", shown.join(", ")));
        }
    }
    let ids = groups
        .iter()
        .map(|group| group.id.clone())
        .collect::<Vec<_>>();
    json!({"type":"function","function":{"name":LOAD,"description":description,"parameters":{"type":"object","properties":{"groups":{"type":"array","items":{"type":"string","enum":ids},"minItems":1,"description":"The groups to load, by name."}},"required":["groups"],"additionalProperties":false}}})
}

/// The group of a held-back tool the model called by its name.
pub fn holding(snapshot: &ToolsetSnapshot, name: &str) -> Option<String> {
    snapshot.deferral.as_ref()?.groups.iter().find_map(|group| {
        group
            .definitions
            .iter()
            .any(|definition| name_of(definition) == name)
            .then(|| group.id.clone())
    })
}

/// The groups a `load_tools` call asks for. One name given as text is read as a list of one.
pub fn requested(args: &Value) -> Result<Vec<String>, String> {
    let groups = match &args["groups"] {
        Value::String(group) => vec![group.clone()],
        Value::Array(groups) => groups
            .iter()
            .map(|group| group.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or("groups must be a list of group names")?,
        _ => return Err("groups must be a list of group names".into()),
    };
    let groups = groups
        .into_iter()
        .map(|group| group.trim().to_owned())
        .filter(|group| !group.is_empty())
        .collect::<Vec<_>>();
    if groups.is_empty() {
        return Err("Name at least one group to load.".into());
    }
    Ok(groups)
}

/// Puts the groups asked for back into the list. The screen is only marked: its server has to start
/// first ([`Loading::screen`], then [`screen_connected`]).
pub fn load(snapshot: &mut ToolsetSnapshot, wanted: &[String]) -> Loading {
    let mut loading = Loading::default();
    for id in wanted {
        let seen = loading.loaded.iter().any(|(group, _)| group == id)
            || loading.already.contains(id)
            || loading.unknown.contains(id)
            || (loading.screen && id == SCREEN);
        if seen {
            continue;
        }
        let at = snapshot
            .deferral
            .as_ref()
            .and_then(|deferral| deferral.groups.iter().position(|group| &group.id == id));
        match (at, snapshot.deferral.as_mut()) {
            (Some(at), Some(deferral)) if deferral.groups[at].connect => loading.screen = true,
            (Some(at), Some(deferral)) => {
                let group = deferral.groups.remove(at);
                snapshot.definitions.extend(group.definitions);
                loading.loaded.push((group.id, group.names));
            }
            _ => {
                let offered = snapshot.definitions.iter().any(|definition| {
                    group_of(&snapshot.routes, name_of(definition)).as_ref() == Some(id)
                });
                if offered {
                    loading.already.push(id.clone());
                } else {
                    loading.unknown.push(id.clone());
                }
            }
        }
    }
    if loading.changed() {
        arrange(snapshot);
    }
    loading
}

/// The screen's server started and its tools are in the list: the group no longer waits.
pub fn screen_connected(snapshot: &mut ToolsetSnapshot, loading: &mut Loading) {
    if let Some(deferral) = snapshot.deferral.as_mut() {
        deferral.groups.retain(|group| group.id != SCREEN);
    }
    let names = snapshot
        .definitions
        .iter()
        .filter_map(|definition| snapshot.routes.get(name_of(definition)))
        .filter(|route| computer_use::owned(&route.server))
        .map(|route| route.original.clone())
        .collect();
    loading.loaded.push((SCREEN.to_owned(), names));
    arrange(snapshot);
}

impl NativeRuntime {
    /// Whether a root chat's requests hold back the tools it has not loaded. Only the global file
    /// counts. A loopback test scripts every request's tool list; one that wants groups says so.
    pub(super) fn defer_tools_on(&self) -> bool {
        let source = std::fs::read(self.data_dir.join("settings.js"))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        super::title::side_request_allowed(source.as_deref(), SETTING, !cfg!(test))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::mcp::ToolsetScope;

    fn full() -> ToolsetSnapshot {
        let mut snapshot = ToolsetSnapshot::builtins(ToolsetScope {
            plan: false,
            web_search: true,
            code_search: false,
            delegated: false,
            command_sandbox: false,
        });
        snapshot
            .definitions
            .extend(super::super::delegation::definitions());
        snapshot
            .definitions
            .push(super::super::chat_search::definition());
        snapshot
            .definitions
            .extend(super::super::canvas::definitions());
        snapshot
            .definitions
            .extend(crate::notes::tools::definitions());
        snapshot.seal();
        snapshot
    }

    fn names(snapshot: &ToolsetSnapshot) -> Vec<String> {
        snapshot
            .definitions
            .iter()
            .map(|definition| name_of(definition).to_owned())
            .collect()
    }

    fn offered(snapshot: &ToolsetSnapshot, name: &str) -> bool {
        names(snapshot).iter().any(|offered| offered == name)
    }

    #[test]
    fn the_rarely_used_tools_wait_behind_load_tools_and_the_core_stays() {
        let mut snapshot = full();
        let before = snapshot.id.clone();
        defer(&mut snapshot, &BTreeSet::new(), true);
        for name in [
            "read_file",
            "edit_file",
            "run_command",
            "update_plan",
            "ask_user",
            "git_commit",
            "web_search",
        ] {
            assert!(offered(&snapshot, name), "{name}");
        }
        for name in [
            "delegate_task",
            "propose_task_plan",
            "canvas_write",
            "add_note",
            "search_chats",
            "request_secret",
        ] {
            assert!(!offered(&snapshot, name), "{name}");
        }
        assert_eq!(names(&snapshot).last().map(String::as_str), Some(LOAD));
        assert_ne!(snapshot.id, before, "a new list is a new toolset");
        let load = snapshot.definitions.last().unwrap();
        assert_eq!(
            load["function"]["parameters"]["properties"]["groups"]["items"]["enum"],
            json!(["secrets", "tasks", "chats", "canvas", "notes", "screen"])
        );
        let description = load["function"]["description"].as_str().unwrap();
        assert!(description.contains("- tasks: give work to child agents"));
        assert!(description.contains("(delegate_task, wait_for_tasks,"));
        assert!(description.contains("- screen: see and control this computer"));
        let event = snapshot.event();
        assert_eq!(event["deferred"][1]["group"], "tasks");
        assert_eq!(event["deferred"][5], json!({"group":"screen","tools":[]}));
    }

    #[test]
    fn a_loaded_group_goes_back_where_it_stood_and_the_list_matches_a_turn_that_started_with_it() {
        let mut later = full();
        defer(&mut later, &BTreeSet::new(), false);
        let loading = load(
            &mut later,
            &["canvas".to_owned(), "canvas".to_owned(), "nope".to_owned()],
        );
        assert!(loading.changed());
        let (response, failed) = loading.response(&later);
        assert!(!failed);
        assert_eq!(response["loaded"][0]["group"], "canvas");
        assert_eq!(
            response["loaded"][0]["tools"],
            json!(["canvas_write", "canvas_edit", "canvas_read"])
        );
        assert_eq!(response["unknown"], json!(["nope"]));
        assert_eq!(
            response["available"],
            json!(["secrets", "tasks", "chats", "notes"])
        );

        let mut started = full();
        defer(&mut started, &BTreeSet::from(["canvas".to_owned()]), false);
        assert_eq!(names(&later), names(&started));
        assert_eq!(later.id, started.id);

        let again = load(&mut later, &["canvas".to_owned()]);
        assert!(!again.changed());
        assert_eq!(again.response(&later).0["alreadyLoaded"], json!(["canvas"]));
    }

    #[test]
    fn with_every_group_loaded_there_is_no_load_tools() {
        let mut snapshot = full();
        let all = ["secrets", "tasks", "chats", "canvas", "notes"].map(str::to_owned);
        defer(&mut snapshot, &BTreeSet::from(all), false);
        assert!(!offered(&snapshot, LOAD));
        assert!(snapshot.event().get("deferred").is_none());
        let unknown = load(&mut snapshot, &["tasks".to_owned(), "screen".to_owned()]);
        let (response, failed) = unknown.response(&snapshot);
        assert!(!failed);
        assert_eq!(response["alreadyLoaded"], json!(["tasks"]));
        assert_eq!(response["unknown"], json!(["screen"]));
    }

    #[test]
    fn the_screen_is_only_marked_until_its_server_starts() {
        let mut snapshot = full();
        defer(&mut snapshot, &BTreeSet::new(), true);
        let loading = load(&mut snapshot, &["screen".to_owned()]);
        assert!(loading.screen);
        assert!(!loading.changed());
        assert!(snapshot.event()["deferred"]
            .as_array()
            .unwrap()
            .iter()
            .any(|group| group["group"] == "screen"));
    }

    #[test]
    fn a_held_back_tool_is_found_by_its_name() {
        let mut snapshot = full();
        defer(&mut snapshot, &BTreeSet::new(), false);
        assert_eq!(
            holding(&snapshot, "delegate_task").as_deref(),
            Some("tasks")
        );
        assert_eq!(holding(&snapshot, "read_file"), None);
        assert_eq!(holding(&snapshot, "made_up"), None);
    }

    #[test]
    fn the_chat_keeps_what_it_loaded_or_used_until_a_summary() {
        let record = |seq: u64, event: Value| json!({"seq":seq,"event":event});
        let records = vec![
            record(
                1,
                json!({"type":"tool_result","name":"canvas_write","content":{}}),
            ),
            record(
                2,
                json!({"type":"compaction_committed","coveredThroughSeq":2}),
            ),
            record(
                3,
                json!({"type":"tool_result","name":"read_file","content":{}}),
            ),
            record(
                4,
                json!({"type":"tool_result","name":LOAD,"content":{"loaded":[{"group":"notes","tools":[]}]}}),
            ),
            record(
                5,
                json!({"type":"tool_result","name":"mcp_x","mcp":{"serverId":computer_use::SERVER_ID,"serverName":"Computer use"}}),
            ),
            record(
                6,
                json!({"type":"tool_result","name":"mcp_y","mcp":{"serverId":"s","serverName":"Context Mode"}}),
            ),
            record(
                7,
                json!({"type":"tool_result","name":"delegate_task","content":{}}),
            ),
            record(
                8,
                json!({"type":"tool_call","name":"search_chats","arguments":{}}),
            ),
        ];
        let loaded = loaded_in(&records, &[]);
        assert_eq!(
            loaded.into_iter().collect::<Vec<_>>(),
            ["context-mode", "notes", "screen", "tasks"]
        );
        let team = loaded_in(&[], &[json!({"type":"team","id":"t"})]);
        assert!(team.contains("tasks"));
    }

    #[test]
    fn a_server_group_is_named_from_its_server_and_never_takes_a_built_in_name() {
        assert_eq!(server_group("Context Mode"), "context-mode");
        assert_eq!(server_group("  serena  "), "serena");
        assert_eq!(server_group("Tasks"), "mcp-tasks");
        assert_eq!(server_group("screen"), "mcp-screen");
        assert_eq!(server_group("☃"), "mcp");
        assert_eq!(server_group("MCP"), "mcp-mcp");
    }

    #[test]
    fn requested_groups_are_a_list_of_names() {
        assert_eq!(
            requested(&json!({"groups":["tasks"," canvas "]})).unwrap(),
            ["tasks", "canvas"]
        );
        assert_eq!(requested(&json!({"groups":"tasks"})).unwrap(), ["tasks"]);
        assert!(requested(&json!({"groups":[]})).is_err());
        assert!(requested(&json!({"groups":[1]})).is_err());
        assert!(requested(&json!({})).is_err());
    }
}
