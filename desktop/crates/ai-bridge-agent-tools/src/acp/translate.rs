//! Pure translation between the Agent Client Protocol and the Claude CLI's stream-json vocabulary
//! that the rest of the app speaks. No I/O here, so every rule is unit-testable on its own.
//!
//! Ports `backend/src/agent-tools/acp/translate.ts` and its tests (`acp-translate.test.ts`).
//!
//! JSON that comes from the agent is carried as `serde_json::Value`, never re-modelled: a tool call
//! is the agent's own object with its updates merged in, and it travels to the chat unedited
//! (`acp_tool_call`).

use ai_bridge_core::recovery::api_failure::{classify_api_failure, ApiFailureKind};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::LazyLock;

pub type Json = Map<String, Value>;

// --- Command line --------------------------------------------------------------------------------

/// The Claude CLI flags the backend passes that matter to a harness (`BridgeArgs`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeArgs {
    pub session_id: Option<String>,
    pub resume: bool,
    pub no_persistence: bool,
    pub permission_mode: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// Read the same flags the backend hands `claude`, so the bridge can stand in for the CLI without
/// the spawn path learning a second vocabulary. Flags with no meaning for a harness (`--settings`,
/// `--verbose`, formats) are skipped. `harness_model` is `AI_BRIDGE_HARNESS_MODEL`: model ids such
/// as DeepSeek Harness's `["provider","model"]` cannot survive a Windows command line, so the
/// backend hands them over in the environment (`parseBridgeArgs`).
///
/// `--add-dir` (the linked projects of a workspace) is the one flag with a meaning that is dropped on
/// purpose: no ACP harness takes extra roots, so the directories are not passed on. They are named
/// in a warning, so the log shows why a harness chat cannot see a linked project.
pub fn parse_bridge_args(argv: &[String], harness_model: Option<&str>) -> BridgeArgs {
    let mut args = BridgeArgs::default();
    let mut dropped_dirs: Vec<String> = Vec::new();
    let mut i = 0;
    while i < argv.len() {
        let value = argv.get(i + 1).cloned();
        match argv[i].as_str() {
            "--session-id" => {
                args.session_id = value;
                i += 1;
            }
            "--resume" => {
                args.session_id = value;
                args.resume = true;
                i += 1;
            }
            "--permission-mode" => {
                args.permission_mode = value;
                i += 1;
            }
            "--model" => {
                args.model = value;
                i += 1;
            }
            "--effort" => {
                args.effort = value;
                i += 1;
            }
            "--add-dir" => {
                dropped_dirs.extend(value);
                i += 1;
            }
            "--no-session-persistence" => args.no_persistence = true,
            _ => {}
        }
        i += 1;
    }
    if !dropped_dirs.is_empty() {
        tracing::warn!(
            "ACP harness takes no extra roots; the linked projects of this workspace are not shared with it (dropped --add-dir: {})",
            dropped_dirs.join(", ")
        );
    }
    if let Some(model) = harness_model.filter(|model| !model.is_empty()) {
        args.model = Some(model.to_owned());
    }
    args
}

// --- Harness environment -------------------------------------------------------------------------

/// OpenCode tools that only look, matching what Claude Code runs without asking.
const OPENCODE_READ_ONLY: [&str; 6] = ["read", "glob", "grep", "list", "todoread", "todowrite"];

/// OpenCode's documented inline config.
pub const OPENCODE_CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";

/// The mode `codex-acp` starts a session in, as its README documents it.
pub const CODEX_MODE_ENV: &str = "INITIAL_AGENT_MODE";

/// The variable [`harness_agent_env`] sets for a harness; its current value is the `existing` that
/// function builds on. `None` for a harness that asks by itself.
pub fn harness_agent_env_var(harness: &str) -> Option<&'static str> {
    match harness {
        "opencode" => Some(OPENCODE_CONFIG_ENV),
        "codex" => Some(CODEX_MODE_ENV),
        _ => None,
    }
}

/// Env that makes a harness ask the client before it acts, so the GUI's permission mode decides
/// (the bridge auto-allows whatever that mode allows). `existing` is the current value of the
/// harness's variable ([`harness_agent_env_var`]).
///
/// OpenCode runs every tool without asking by default. Its documented inline config
/// (`OPENCODE_CONFIG_CONTENT`) turns that into "ask" for everything but read-only tools, MCP tools
/// such as computer use included. Rules the user already put in that variable are kept; a blanket
/// rule there is left alone (`harnessAgentEnv`).
///
/// Codex works in the project without asking by default (its `agent` mode). `INITIAL_AGENT_MODE`
/// starts it in `read-only` instead, which asks before it edits a file and before a command needs
/// more than reading. A mode the user set there stands.
pub fn harness_agent_env(harness: &str, existing: Option<&str>) -> Vec<(String, String)> {
    match harness {
        "opencode" => opencode_agent_env(existing),
        "codex" if existing.is_some_and(|mode| !mode.trim().is_empty()) => Vec::new(),
        "codex" => vec![(CODEX_MODE_ENV.to_owned(), "read-only".to_owned())],
        _ => Vec::new(),
    }
}

fn opencode_agent_env(existing: Option<&str>) -> Vec<(String, String)> {
    let mut config = Map::new();
    if let Some(raw) = existing.filter(|raw| !raw.is_empty()) {
        match serde_json::from_str::<Value>(raw) {
            Ok(Value::Object(parsed)) => config = parsed,
            _ => return Vec::new(),
        }
    }
    let own = match config.get("permission") {
        None => Map::new(),
        Some(Value::Object(own)) => own.clone(),
        Some(_) => return Vec::new(),
    };
    let mut permission = Map::new();
    permission.insert("*".into(), json!("ask"));
    for tool in OPENCODE_READ_ONLY {
        permission.insert(tool.into(), json!("allow"));
    }
    permission.extend(own);
    config.insert("permission".into(), Value::Object(permission));
    vec![(
        OPENCODE_CONFIG_ENV.to_owned(),
        Value::Object(config).to_string(),
    )]
}

// --- Session config options (ACP `configOptions`) ------------------------------------------------

/// One selectable value of a config option.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigOptionValue {
    pub value: String,
    pub name: Option<String>,
    pub description: Option<String>,
}

/// A session config option, with the groups of its values flattened (`ConfigOption`,
/// `optionValues`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigOption {
    pub id: String,
    pub category: Option<String>,
    pub current_value: Option<String>,
    pub values: Vec<ConfigOptionValue>,
}

fn string_of(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

impl ConfigOption {
    /// Read an option the way the agent sent it: `options` is a list of values, or of groups of
    /// values.
    pub fn from_json(value: &Value) -> Option<ConfigOption> {
        let object = value.as_object()?;
        let mut values = Vec::new();
        for entry in object
            .get("options")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            if let Some(group) = entry.get("options").and_then(Value::as_array) {
                values.extend(group.iter().filter_map(config_value));
            } else if let Some(single) = config_value(entry) {
                values.push(single);
            }
        }
        Some(ConfigOption {
            id: string_of(object.get("id")).unwrap_or_default(),
            category: string_of(object.get("category")),
            current_value: string_of(object.get("currentValue")),
            values,
        })
    }

    pub fn value_names(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(|v| v.value.as_str())
    }
}

fn config_value(value: &Value) -> Option<ConfigOptionValue> {
    let object = value.as_object()?;
    Some(ConfigOptionValue {
        value: string_of(object.get("value"))?,
        name: string_of(object.get("name")),
        description: string_of(object.get("description")),
    })
}

/// The options of a `configOptions` list.
pub fn config_options(list: &[Value]) -> Vec<ConfigOption> {
    list.iter().filter_map(ConfigOption::from_json).collect()
}

/// The option of a category, else the one with that id (`findOption`).
pub fn find_option<'a>(options: &'a [ConfigOption], category: &str) -> Option<&'a ConfigOption> {
    options
        .iter()
        .find(|o| o.category.as_deref() == Some(category))
        .or_else(|| options.iter().find(|o| o.id == category))
}

pub fn find_option_mut<'a>(
    options: &'a mut [ConfigOption],
    category: &str,
) -> Option<&'a mut ConfigOption> {
    let at = options
        .iter()
        .position(|o| o.category.as_deref() == Some(category))
        .or_else(|| options.iter().position(|o| o.id == category))?;
    options.get_mut(at)
}

/// Our effort vocabulary, weakest to strongest, as a rank. `auto` means "the harness's own default".
fn effort_rank(level: &str) -> Option<i32> {
    Some(match level {
        "off" | "none" => 0,
        "minimal" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "xhigh" => 5,
        "max" => 6,
        _ => return None,
    })
}

/// The levels our effort picker offers.
pub const PICKER_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The harness value to select for our effort level, or `None` to leave the harness's default alone.
/// An exact match wins; otherwise the nearest level the harness offers, preferring the stronger one
/// on a tie, so "medium" on a harness with only low/high gets high rather than silently less
/// reasoning (`pickEffortValue`).
pub fn pick_effort_value(effort: Option<&str>, option: Option<&ConfigOption>) -> Option<String> {
    let effort = effort.filter(|e| !e.is_empty() && *e != "auto")?;
    let option = option?;
    if option.value_names().any(|v| v == effort) {
        return Some(effort.to_owned());
    }
    let wanted = effort_rank(effort)?;
    let mut best: Option<(&str, i32)> = None; // (value, distance)
    for value in option.value_names() {
        // Never switch reasoning off by approximation.
        let Some(rank) = effort_rank(value).filter(|rank| *rank != 0) else {
            continue;
        };
        let distance = (rank - wanted).abs();
        let better = match best {
            None => true,
            Some((current, current_distance)) => {
                distance < current_distance
                    || (distance == current_distance && rank > effort_rank(current).unwrap_or(-1))
            }
        };
        if better {
            best = Some((value, distance));
        }
    }
    best.map(|(value, _)| value.to_owned())
}

/// The picker levels this harness can honour exactly (`supportedPickerEfforts`).
pub fn supported_picker_efforts(option: Option<&ConfigOption>) -> Vec<&'static str> {
    PICKER_EFFORTS
        .iter()
        .copied()
        .filter(|level| option.is_some_and(|o| o.value_names().any(|v| v == *level)))
        .collect()
}

/// The model picker's catalogue, in the shape the Claude CLI's `initialize` answer uses. `default`
/// leads, as in Claude's own list, and means "whatever the harness picks", so a user who never
/// chooses keeps following the harness (`pickerModels`).
pub fn picker_models(options: &[ConfigOption], harness_label: &str) -> Vec<Value> {
    let model = find_option(options, "model");
    let efforts = supported_picker_efforts(find_option(options, "thought_level"));
    let effort_fields = |entry: &mut Map<String, Value>| {
        if !efforts.is_empty() {
            entry.insert("supportsEffort".into(), json!(true));
            entry.insert("supportedEffortLevels".into(), json!(efforts));
        }
    };
    let current = model.and_then(|m| {
        let current = m.current_value.as_deref()?;
        m.values.iter().find(|v| v.value == current)
    });
    let mut list = Vec::new();
    let mut first = Map::new();
    first.insert("value".into(), json!("default"));
    first.insert(
        "displayName".into(),
        match current
            .and_then(|c| c.name.as_deref())
            .filter(|n| !n.is_empty())
        {
            Some(name) => json!(format!("Default ({name})")),
            None => json!("Default"),
        },
    );
    first.insert(
        "description".into(),
        json!(format!("{harness_label} default model")),
    );
    effort_fields(&mut first);
    list.push(Value::Object(first));
    for value in model.map(|m| m.values.as_slice()).unwrap_or_default() {
        let mut entry = Map::new();
        entry.insert("value".into(), json!(value.value));
        entry.insert(
            "displayName".into(),
            json!(value.name.as_deref().unwrap_or(&value.value)),
        );
        entry.insert(
            "description".into(),
            json!(value.description.as_deref().unwrap_or("")),
        );
        effort_fields(&mut entry);
        list.push(Value::Object(entry));
    }
    list
}

// --- Permission modes ----------------------------------------------------------------------------

/// Claude permission-mode flags (the vocabulary `--permission-mode` and `system/init` use).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeMode {
    Default,
    AcceptEdits,
    Plan,
    BypassPermissions,
    Auto,
}

impl ClaudeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ClaudeMode::Default => "default",
            ClaudeMode::AcceptEdits => "acceptEdits",
            ClaudeMode::Plan => "plan",
            ClaudeMode::BypassPermissions => "bypassPermissions",
            ClaudeMode::Auto => "auto",
        }
    }
}

pub fn normalize_mode(mode: Option<&str>) -> ClaudeMode {
    match mode {
        Some("acceptEdits") => ClaudeMode::AcceptEdits,
        Some("plan") => ClaudeMode::Plan,
        Some("bypassPermissions") => ClaudeMode::BypassPermissions,
        Some("auto") => ClaudeMode::Auto,
        _ => ClaudeMode::Default,
    }
}

/// The harness session mode for a Claude mode: only plan has a counterpart (`pickModeValue`).
pub fn pick_mode_value(
    mode: ClaudeMode,
    option: Option<&ConfigOption>,
    base_value: Option<&str>,
) -> Option<String> {
    let option = option?;
    if mode == ClaudeMode::Plan {
        return option
            .value_names()
            .any(|v| v == "plan")
            .then(|| "plan".to_owned());
    }
    if option.current_value.as_deref() == Some("plan") {
        return match base_value.filter(|base| !base.is_empty() && *base != "plan") {
            Some(base) => Some(base.to_owned()),
            None => option
                .value_names()
                .find(|v| *v != "plan")
                .map(str::to_owned),
        };
    }
    None
}

// --- Tool calls ----------------------------------------------------------------------------------

/// An ACP tool call: the agent's own object (`toolCallId`, `title`, `kind`, `status`, `rawInput`,
/// `rawOutput`, `locations`, `content`, and whatever else it sent), with its updates merged in.
pub type AcpToolCall = Json;

/// Merge a `tool_call_update` into what is known about the call; absent fields keep their value
/// (`mergeToolCall`).
pub fn merge_tool_call(previous: Option<&AcpToolCall>, update: &AcpToolCall) -> AcpToolCall {
    let mut merged = match previous {
        Some(previous) => previous.clone(),
        None => {
            let mut fresh = Map::new();
            if let Some(id) = update.get("toolCallId") {
                fresh.insert("toolCallId".into(), id.clone());
            }
            fresh
        }
    };
    for (key, value) in update {
        if value.is_null() {
            continue;
        }
        if key == "rawInput" {
            if let Value::Object(fields) = value {
                if fields.is_empty() && previous.is_some_and(|p| truthy(p.get("rawInput"))) {
                    continue;
                }
            }
        }
        if key == "locations" {
            if let Value::Array(items) = value {
                let had = previous
                    .and_then(|p| p.get("locations"))
                    .and_then(Value::as_array)
                    .is_some_and(|l| !l.is_empty());
                if items.is_empty() && had {
                    continue;
                }
            }
        }
        merged.insert(key.clone(), value.clone());
    }
    merged
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

fn str_field<'a>(object: &'a Json, key: &str) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn raw_input(call: &AcpToolCall) -> Json {
    match call.get("rawInput") {
        Some(Value::Object(raw)) => raw.clone(),
        _ => Map::new(),
    }
}

/// Whether the call is described well enough to show (its arguments are known).
pub fn tool_call_ready(call: &AcpToolCall) -> bool {
    if matches!(call.get("rawInput"), Some(Value::Object(raw)) if !raw.is_empty()) {
        return true;
    }
    if matches!(call.get("content"), Some(Value::Array(items)) if !items.is_empty()) {
        return true;
    }
    matches!(
        call.get("status").and_then(Value::as_str),
        Some("in_progress" | "completed" | "failed")
    )
}

/// `path.isAbsolute` of the platform.
pub fn is_absolute(path: &str) -> bool {
    if cfg!(windows) {
        let bytes = path.as_bytes();
        matches!(bytes.first(), Some(b'/' | b'\\'))
            || (bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && matches!(bytes[2], b'/' | b'\\'))
    } else {
        path.starts_with('/')
    }
}

/// `path.resolve(cwd, relative)`: joined with this platform's separators, `.` and `..` resolved.
fn resolve_in(cwd: &str, relative: &str) -> String {
    let mut out = PathBuf::from(cwd);
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.to_string_lossy().into_owned()
}

fn absolute_path(path: Option<&str>, cwd: &str) -> Option<String> {
    let path = path?;
    Some(if is_absolute(path) {
        path.to_owned()
    } else {
        resolve_in(cwd, path)
    })
}

fn call_path(call: &AcpToolCall, raw: &Json, cwd: &str) -> Option<String> {
    let located = call
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|locations| {
            locations.iter().find_map(|location| {
                location
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|path| is_absolute(path))
            })
        });
    if let Some(path) = located {
        return Some(path.to_owned());
    }
    let named = str_field(raw, "filePath")
        .or_else(|| str_field(raw, "file_path"))
        .or_else(|| str_field(raw, "path"));
    absolute_path(named, cwd)
}

/// The ACP kind each harness tool name stands for. DeepSeek Harness reports every call as `other`,
/// titled with its own tool name, so the name is all there is to go on. Exact names only: a
/// descriptive title such as OpenCode's "Read a.txt" never matches.
fn kind_by_tool_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "read" => "read",
        "write" | "edit" => "edit",
        "grep" | "glob" => "search",
        "bash" | "pwsh" => "execute",
        "web_fetch" => "fetch",
        _ => return None,
    })
}

fn tool_name(call: &AcpToolCall) -> String {
    let name = str_field(call, "name")
        .or_else(|| str_field(call, "title"))
        .unwrap_or("");
    name.trim().to_lowercase()
}

/// The call's kind, or the one its tool name stands for when the harness says only `other`.
fn call_kind(call: &AcpToolCall) -> Option<String> {
    let kind = str_field(call, "kind");
    match kind {
        Some(kind) if kind != "other" => Some(kind.to_owned()),
        _ => kind_by_tool_name(&tool_name(call))
            .map(str::to_owned)
            .or_else(|| kind.map(str::to_owned)),
    }
}

/// The tool a call is presented as: Claude's name and input.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeTool {
    pub name: String,
    pub input: Value,
}

fn tool(name: &str, fields: Vec<(&str, Value)>) -> ClaudeTool {
    ClaudeTool {
        name: name.to_owned(),
        input: Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        ),
    }
}

/// Present an ACP tool call as the Claude tool it corresponds to, when the correspondence is exact,
/// so the chat draws its usual card (a Read, a Bash command, an edit with its diff). Anything else
/// keeps the harness's own tool name and arguments untouched and renders as a generic tool
/// (`toClaudeTool`).
pub fn to_claude_tool(call: &AcpToolCall, cwd: &str) -> ClaudeTool {
    let raw = raw_input(call);
    let path = call_path(call, &raw, cwd);
    let own_name = str_field(call, "name")
        .or_else(|| str_field(call, "title"))
        .or_else(|| str_field(call, "kind"))
        .unwrap_or("tool");
    let own = ClaudeTool {
        name: own_name.to_owned(),
        input: call.get("rawInput").cloned().unwrap_or_else(|| json!({})),
    };
    match call_kind(call).as_deref() {
        Some("read") => {
            let Some(path) = path else { return own };
            let mut fields = vec![("file_path", json!(path))];
            if let Some(offset @ Value::Number(_)) = raw.get("offset") {
                fields.push(("offset", offset.clone()));
            }
            if let Some(limit @ Value::Number(_)) = raw.get("limit") {
                fields.push(("limit", limit.clone()));
            }
            tool("Read", fields)
        }
        Some("edit") => {
            let Some(path) = path else { return own };
            let old_string = str_field(&raw, "oldString").or_else(|| str_field(&raw, "old_string"));
            let new_string = raw
                .get("newString")
                .and_then(Value::as_str)
                .or_else(|| raw.get("new_string").and_then(Value::as_str));
            if let (Some(old), Some(new)) = (old_string, new_string) {
                return tool(
                    "Edit",
                    vec![
                        ("file_path", json!(path)),
                        ("old_string", json!(old)),
                        ("new_string", json!(new)),
                    ],
                );
            }
            if let Some(content) = raw.get("content").and_then(Value::as_str) {
                return tool(
                    "Write",
                    vec![("file_path", json!(path)), ("content", json!(content))],
                );
            }
            let diffs: Vec<&Value> = call
                .get("content")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter(|item| item.get("type").and_then(Value::as_str) == Some("diff"))
                        .collect()
                })
                .unwrap_or_default();
            if let [diff] = diffs.as_slice() {
                let new_text = diff.get("newText").and_then(Value::as_str).unwrap_or("");
                let old_text = diff.get("oldText").and_then(Value::as_str);
                return match old_text {
                    None | Some("") => tool(
                        "Write",
                        vec![("file_path", json!(path)), ("content", json!(new_text))],
                    ),
                    Some(old) => tool(
                        "Edit",
                        vec![
                            ("file_path", json!(path)),
                            ("old_string", json!(old)),
                            ("new_string", json!(new_text)),
                        ],
                    ),
                };
            }
            own
        }
        Some("execute") => {
            let Some(command) = str_field(&raw, "command").or_else(|| str_field(&raw, "cmd"))
            else {
                return own;
            };
            let shell = if tool_name(call) == "pwsh" {
                "PowerShell"
            } else {
                "Bash"
            };
            let mut fields = vec![("command", json!(command))];
            if let Some(description) = raw
                .get("description")
                .filter(|_| str_field(&raw, "description").is_some())
            {
                fields.push(("description", description.clone()));
            }
            tool(shell, fields)
        }
        Some("search") => {
            let Some(pattern) = str_field(&raw, "pattern").or_else(|| str_field(&raw, "query"))
            else {
                return own;
            };
            let at = absolute_path(str_field(&raw, "path"), cwd);
            let label = format!(
                "{} {}",
                call.get("name").and_then(Value::as_str).unwrap_or(""),
                call.get("title").and_then(Value::as_str).unwrap_or("")
            )
            .to_lowercase();
            let mut fields = vec![("pattern", json!(pattern))];
            if let Some(at) = &at {
                fields.push(("path", json!(at)));
            }
            if label.contains("glob") {
                return tool("Glob", fields);
            }
            if let Some(include) = raw
                .get("include")
                .filter(|_| str_field(&raw, "include").is_some())
            {
                fields.push(("glob", include.clone()));
            }
            tool("Grep", fields)
        }
        Some("fetch") => {
            let Some(url) = str_field(&raw, "url") else {
                return own;
            };
            tool(
                "WebFetch",
                vec![
                    ("url", json!(url)),
                    ("prompt", json!(str_field(&raw, "prompt").unwrap_or(""))),
                ],
            )
        }
        _ => own,
    }
}

/// The text a tool result shows, from the call's ACP content (or its raw output)
/// (`toolResultText`).
pub fn tool_result_text(call: &AcpToolCall) -> String {
    let mut parts: Vec<String> = Vec::new();
    for item in call
        .get("content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        match item.get("type").and_then(Value::as_str) {
            Some("content") => {
                let inner = item.get("content");
                match inner.and_then(|i| i.get("type")).and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) =
                            inner.and_then(|i| i.get("text")).and_then(Value::as_str)
                        {
                            parts.push(text.to_owned());
                        }
                    }
                    Some("resource_link") => {
                        if let Some(uri) = inner.and_then(|i| i.get("uri")).and_then(Value::as_str)
                        {
                            parts.push(uri.to_owned());
                        }
                    }
                    _ => {}
                }
            }
            Some("diff") => {
                if let Some(path) = item.get("path").and_then(Value::as_str) {
                    parts.push(format!("Updated {path}"));
                }
            }
            Some("terminal") => parts.push("(terminal output)".to_owned()),
            _ => {}
        }
    }
    if !parts.is_empty() {
        return parts.join("\n");
    }
    match call.get("rawOutput") {
        Some(Value::String(out)) => return out.clone(),
        Some(Value::Object(out)) => {
            for key in ["output", "stdout", "result", "error", "message"] {
                if let Some(text) = str_field(out, key) {
                    return text.to_owned();
                }
            }
        }
        _ => {}
    }
    if call.get("status").and_then(Value::as_str) == Some("failed") {
        "The tool failed.".to_owned()
    } else {
        "Done.".to_owned()
    }
}

/// An ACP plan, as the TodoWrite input the chat renders as a task list (`planToTodos`).
pub fn plan_to_todos(entries: &Value) -> Vec<Value> {
    let Some(entries) = entries.as_array() else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let content = entry.get("content")?.as_str()?;
            let status = entry
                .get("status")
                .and_then(Value::as_str)
                .filter(|status| matches!(*status, "in_progress" | "completed"))
                .unwrap_or("pending");
            Some(json!({ "content": content, "status": status, "activeForm": content }))
        })
        .collect()
}

// --- Prompts -------------------------------------------------------------------------------------

/// A Claude user message's content as ACP prompt blocks (`toAcpPrompt`).
pub fn to_acp_prompt(content: &Value, accepts_images: bool) -> Vec<Value> {
    if let Value::String(text) = content {
        return vec![json!({ "type": "text", "text": text })];
    }
    let Some(blocks) = content.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut dropped_images = 0;
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = block.get("text").and_then(Value::as_str) {
                    out.push(json!({ "type": "text", "text": text }));
                }
            }
            Some("image") => {
                let source = block.get("source");
                let data = source
                    .filter(|s| s.get("type").and_then(Value::as_str) == Some("base64"))
                    .and_then(|s| s.get("data"))
                    .and_then(Value::as_str);
                match (accepts_images, data) {
                    (true, Some(data)) => {
                        let media_type = source
                            .and_then(|s| s.get("media_type"))
                            .filter(|m| !m.is_null())
                            .map(js_string)
                            .unwrap_or_else(|| "image/png".to_owned());
                        out.push(json!({ "type": "image", "mimeType": media_type, "data": data }));
                    }
                    _ => dropped_images += 1,
                }
            }
            _ => {}
        }
    }
    if dropped_images > 0 {
        out.push(json!({
            "type": "text",
            "text": format!("[{dropped_images} attached image(s) omitted: this agent does not accept images]")
        }));
    }
    out
}

/// `String(value)` of a JSON value.
pub fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}

/// Several queued messages folded into one prompt, in the order they were sent (`joinPrompts`).
pub fn join_prompts(prompts: Vec<Vec<Value>>) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, prompt) in prompts.into_iter().enumerate() {
        if i > 0 {
            out.push(json!({ "type": "text", "text": "\n\n" }));
        }
        out.extend(prompt);
    }
    out
}

/// True when `content` is the bare slash command `name` and nothing else (`isCommandPrompt`).
pub fn is_command_prompt(content: &Value, name: &str) -> bool {
    let text = match content {
        Value::String(text) => Some(text.as_str()),
        Value::Array(blocks) if blocks.len() == 1 => {
            if blocks[0].get("type").and_then(Value::as_str) == Some("text") {
                blocks[0].get("text").and_then(Value::as_str)
            } else {
                None
            }
        }
        _ => None,
    };
    text.is_some_and(|text| js_trim(text) == format!("/{name}"))
}

/// `String.prototype.trim`: the whitespace JavaScript trims.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

// --- Failed turns --------------------------------------------------------------------------------

/// A JSON-RPC error object (`RpcError`).
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl RpcError {
    pub fn from_json(value: &Value) -> RpcError {
        RpcError {
            code: value.get("code").and_then(Value::as_i64).unwrap_or(-32603),
            message: value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            data: value.get("data").filter(|data| !data.is_null()).cloned(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut error = Map::new();
        error.insert("code".into(), json!(self.code));
        error.insert("message".into(), json!(self.message));
        if let Some(data) = &self.data {
            error.insert("data".into(), data.clone());
        }
        Value::Object(error)
    }
}

/// ACP's `auth_required` error: the agent starts no session before it is signed in.
pub const AUTH_REQUIRED: i64 = -32000;

/// What a refused `session/new` says: the agent's own words, and for an agent that asks for a
/// sign-in, the command its users sign in with in a terminal (`sign_in`, such as `codex login`).
pub fn session_failure_message(error: &RpcError, label: &str, sign_in: &str) -> String {
    if error.code != AUTH_REQUIRED || sign_in.is_empty() {
        return error.message.clone();
    }
    let hint = format!(
        "If {label} is not signed in, run `{sign_in}` in a terminal, then send the message again."
    );
    match js_trim(&error.message).trim_end_matches('.') {
        "" => hint,
        message => format!("{message}. {hint}"),
    }
}

/// A failed turn, told the way the Claude CLI tells its own API errors (`HarnessApiError`).
#[derive(Debug, Clone, PartialEq)]
pub struct HarnessApiError {
    pub kind: ApiFailureKind,
    /// The error code of the CLI's synthetic API-error entry.
    pub error: &'static str,
    /// The HTTP status, when the harness named one that fits the failure.
    pub status: Option<u16>,
    /// `API Error: ...`, followed by the harness's own words.
    pub text: String,
}

fn error_name_kind(name: &str) -> Option<ApiFailureKind> {
    Some(match name {
        "provider.rate-limit" => ApiFailureKind::Rate,
        "provider.transport" | "provider.timeout" => ApiFailureKind::Network,
        "provider.internal" => ApiFailureKind::Server,
        _ => return None,
    })
}

const LASTING_ERROR_NAMES: [&str; 5] = [
    "provider.auth",
    "provider.quota",
    "provider.content-filter",
    "provider.no-route",
    "provider.unsupported-operation",
];

/// Failures that waiting does not heal: an empty balance, a used-up quota, a refused key.
static LASTING_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    let alternatives = [
        r"insufficient[\s_-]+(?:quota|balance|credits?)",
        r"(?:quota|usage[\s_-]+limit)[\s_-]+(?:exceeded|exhausted|reached)",
        r"exceed(?:ed|s)?[\s_-]+(?:(?:your|the)[\s_-]+)?(?:current[\s_-]+)?quota",
        r"out[\s_-]+of[\s_-]+(?:credits?|budget)",
        r"\b40[123]\b",
        "unauthori[sz]ed",
        r"invalid[\s_-]+api[\s_-]+key",
    ];
    Regex::new(&format!("(?i){}", alternatives.join("|"))).expect("a valid pattern")
});
static RATE_LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b429\b|rate[\s_-]?limit|too many requests").expect("a valid pattern")
});
/// Statuses that mean the same whatever words surround them.
static STATUS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(408|413|429|5\d\d)\b").expect("a valid pattern"));

/// The code the CLI's synthetic API-error entry carries per kind. A rate limit carries the
/// provider's own error type, not the CLI's `rate_limit` or a 429 status: those two mark a Claude
/// usage-limit notice, which the chat offers to resume at its reset or by switching Claude accounts.
fn code_of(kind: ApiFailureKind) -> &'static str {
    match kind {
        ApiFailureKind::Rate => "rate_limit_error",
        ApiFailureKind::Server => "server_error",
        ApiFailureKind::Network => "unknown",
        ApiFailureKind::Context => "invalid_request",
        ApiFailureKind::Output => "max_output_tokens",
    }
}

fn fitting_status(kind: ApiFailureKind, status: u16) -> bool {
    match kind {
        ApiFailureKind::Rate | ApiFailureKind::Output => false,
        ApiFailureKind::Server => status >= 500,
        ApiFailureKind::Network => status == 408,
        ApiFailureKind::Context => status == 413,
    }
}

fn status_in(detail: &str) -> Option<u16> {
    STATUS.captures(detail)?.get(1)?.as_str().parse().ok()
}

fn failure_kind(error_name: Option<&str>, detail: &str) -> Option<ApiFailureKind> {
    if let Some(kind) = error_name.and_then(error_name_kind) {
        return Some(kind);
    }
    if error_name.is_some_and(|name| LASTING_ERROR_NAMES.contains(&name)) {
        return None;
    }
    if LASTING_FAILURE.is_match(detail) {
        return None;
    }
    if RATE_LIMIT.is_match(detail) {
        return Some(ApiFailureKind::Rate);
    }
    classify_api_failure(detail, None, status_in(detail).map(f64::from))
}

/// Read a harness's failed `session/prompt` as the API error the Claude CLI would have reported, so
/// automatic recovery retries it and the chat shows it as a temporary failure. `None` for every
/// other failure (a refused key, an empty balance, an internal fault), which keeps its plain
/// wording.
///
/// Harnesses retry rate limits and dropped connections themselves first; this is what is left once
/// they give up. OpenCode names the provider failure in `data.errorName`; DeepSeek Harness only in
/// the message ("Internal error: turn failed: <the provider's text>") (`harnessApiError`).
pub fn harness_api_error(rpc: &RpcError, label: &str) -> Option<HarnessApiError> {
    let data = rpc.data.as_ref().and_then(Value::as_object);
    let error_name = data
        .and_then(|d| d.get("errorName"))
        .and_then(Value::as_str);
    let detail = [
        Some(rpc.message.as_str()),
        data.and_then(|d| d.get("details")).and_then(Value::as_str),
        data.and_then(|d| d.get("message")).and_then(Value::as_str),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    let kind = failure_kind(error_name, &detail)?;
    let status = status_in(&detail).filter(|status| fitting_status(kind, *status));
    // The chat reads the failure from the text as well; say what the code means when the harness's
    // own words do not.
    let lead = if kind == ApiFailureKind::Network
        && classify_api_failure(&detail, None, None) != Some(ApiFailureKind::Network)
    {
        "Connection error. "
    } else {
        ""
    };
    Some(HarnessApiError {
        kind,
        error: code_of(kind),
        status,
        text: format!("API Error: {lead}{label}: {detail}"),
    })
}

/// Deep equality for plain JSON values (key order insensitive, `1` and `1.0` the same)
/// (`sameJson`).
pub fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_json(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, value)| y.get(key).is_some_and(|other| same_json(value, other)))
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod tests;
