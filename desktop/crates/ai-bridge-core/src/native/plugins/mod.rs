//! Plugins: a folder under `~/.ai-bridge/plugins/<name>/` that bundles what already exists, the user's
//! kinds of commands, skills, agents, command hooks and MCP server definitions. Nothing of a plugin runs
//! in this process, and no project can install one: the folder is the user's, and only the user's click
//! in Settings turns it on.
//!
//! Enabling records the SHA-256 of the exact contents in `native-plugins.json`. A folder whose contents
//! differ from that is off again until the user enables it again, with one notice per chat. Everything a
//! plugin offers comes from the bytes that digest was checked against, read in one go, so a file changed
//! after the check is not what is used. Its hooks need a grant of their own, the rule of the user's own
//! hooks file, and its MCP servers are ordinary servers that start disabled, so the same grants apply. A
//! broken plugin is left out with a reason in Settings and never breaks a chat.
//!
//! The app ships plugins of its own ([`BUNDLED`], every folder of `bundled/plugins/`). They are
//! compiled in, so an update of the app brings new ones and new contents of the old ones, and they are
//! code of this app: on until the user turns one off, with no digest to confirm. Besides skills, agents
//! and commands, one may name what it runs (`runtime` in its `plugin.json`: programs of the plugin pack
//! next to the app, Node.js, a browser, a Python program the pack's `uv` installs), Claude Code shaped
//! hooks and MCP servers of its own. Those servers are the app's ([`AppServer`]): never written into
//! `native-mcp.json`, started by the built-in agent's MCP path like the computer use server, and only
//! while [`super::pack::readiness`] says the plugin can run here. Nothing is written into the user's
//! folder, and a folder of the same name there replaces one.
use super::agents::{self, AgentFile};
use super::hooks::config as hook_config;
use super::mcp::config::{Config, ConfigStore};
use super::{commands, pack, skills};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(test)]
mod tests;

const FOLDER: &str = "plugins";
const STATE: &str = "native-plugins.json";
const MANIFEST: &str = "plugin.json";
const HOOKS: &str = "hooks.json";
const SERVERS: &str = "mcp.json";
/// What a plugin choice's signature covers, so it can never pass for another kind of grant.
const PURPOSE: &str = "native-plugin";
/// Stands for the plugin's own folder in hook commands and MCP definitions.
const ROOT: &str = "${PLUGIN_ROOT}";
const MAX_PLUGINS: usize = 32;
const MAX_FILES: usize = 256;
const MAX_FILE: usize = 1024 * 1024;
const MAX_TOTAL: usize = 8 * 1024 * 1024;
const MAX_DEPTH: usize = 8;
const MAX_NAME: usize = 40;
const MAX_SHOWN_NAME: usize = 64;
const MAX_DESCRIPTION: usize = 1024;
const UNREADABLE_STATE: &str =
    "native-plugins.json cannot be read, so no plugin is on. Your choices are kept until you fix or remove it.";
const CHANGED_AFTER_LOOK: &str =
    "This plugin changed since this page showed it. Look at it again before you turn it on.";

/// One plugin the app ships: its name, and its files by their path in the plugin.
type Bundled = (&'static str, &'static [(&'static str, &'static str)]);

/// The plugins the app ships: every folder of `bundled/plugins/`, listed by `build.rs`.
pub(crate) const BUNDLED: &[Bundled] = include!(concat!(env!("OUT_DIR"), "/bundled_plugins.rs"));

/// The text of one file of one of the app's plugins (Ponytail's rules for the prompt).
pub(crate) fn app_file(plugin: &str, path: &str) -> Option<&'static str> {
    BUNDLED
        .iter()
        .find(|(name, _)| *name == plugin)?
        .1
        .iter()
        .find(|(file, _)| *file == path)
        .map(|(_, text)| *text)
}

/// What one of the app's plugins says beyond a user plugin's fields, and its own MCP servers.
#[derive(Clone, Default)]
struct AppParts {
    runtime: pack::Runtime,
    /// Where it comes from: `url`, `commit`, `package`, `license`, as `plugin.json` says.
    source: Value,
    /// Its hooks were written for Claude Code (`"hookShape": "claude-code"`).
    claude_hooks: bool,
    servers: Vec<AppServerSpec>,
}

/// A key one of the app's servers sends, which the user saves in Settings.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CredentialSpec {
    pub id: String,
    pub header: String,
    #[serde(default)]
    pub prefix: String,
    /// The server works without it (at a lower limit).
    #[serde(default)]
    pub optional: bool,
}

/// Something outside the app one of its servers needs before it can start: an IDE that listens on
/// this computer. Until the port answers the plugin waits, and no chat tries the server.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WaitSpec {
    /// The port on `127.0.0.1` that answers while it runs.
    pub port: u16,
    /// What the user does, said in Settings while nothing answers.
    pub what: String,
}

/// One MCP server of one of the app's plugins, as its `mcp.json` says.
#[derive(Clone, Debug)]
pub(crate) struct AppServerSpec {
    /// Its name in hook matchers (`mcp__<name>__<tool>`) and in the chat.
    pub name: String,
    /// What its tools' names start with for the model (`serena_`); empty keeps the server's own.
    pub tools: String,
    /// It reaches a service on the internet.
    pub online: bool,
    /// Files one of which marks a project it is for (Serena's `pom.xml`, `package.json`, ...).
    /// Empty: every chat.
    pub when: Vec<String>,
    pub credential: Option<CredentialSpec>,
    /// Its tools the model is not offered: what the built-in agent's own tools already do.
    pub exclude: Vec<String>,
    pub waits: Option<WaitSpec>,
    /// `stdio` (`command`, `args`, `cwd`, `env`) or `http` (`url`, `headers`), `${...}` not yet
    /// expanded.
    pub config: Value,
}

/// One server of one of the app's plugins that is on and can run here.
#[derive(Clone, Debug)]
pub(crate) struct AppServer {
    pub plugin: String,
    pub version: String,
    pub spec: AppServerSpec,
    pub runtime: pack::Runtime,
    /// `${PLUGIN_ROOT}`: the plugin's folder in the pack.
    pub root: PathBuf,
    /// `${PLUGIN_DATA}`: `~/.ai-bridge/plugin-data/<plugin>`.
    pub data: PathBuf,
}

impl AppServer {
    pub fn id(&self) -> String {
        pack::app_server_id(&self.plugin, &self.spec.name)
    }
    /// The variables its texts may name, besides `${WORKSPACE}`.
    pub fn vars(&self) -> Vec<(&'static str, String)> {
        app_vars(&self.root, &self.data)
    }
}

/// `${PLUGIN_ROOT}` (and Claude Code's `${CLAUDE_PLUGIN_ROOT}`) and `${PLUGIN_DATA}`, with forward
/// slashes in `PLUGIN_DATA_URL` style for texts that are not paths of this system (YAML).
fn app_vars(root: &Path, data: &Path) -> Vec<(&'static str, String)> {
    let root = root.display().to_string();
    let data_text = data.display().to_string();
    vec![
        ("PLUGIN_ROOT", root.clone()),
        ("CLAUDE_PLUGIN_ROOT", root),
        ("PLUGIN_DATA_SLASHED", data_text.replace('\\', "/")),
        ("PLUGIN_DATA", data_text),
    ]
}

fn expand_with(text: &str, vars: &[(&'static str, String)]) -> String {
    let vars = vars
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect::<Vec<_>>();
    pack::expand(text, &vars)
}

/// The variables a plugin's hooks and servers get from its `runtime.env`, expanded, and
/// `CLAUDE_PLUGIN_ROOT`, which Claude Code gives every plugin's hooks.
fn app_env(runtime: &pack::Runtime, root: &Path, data: &Path) -> Vec<(String, String)> {
    let vars = app_vars(root, data);
    std::iter::once(("CLAUDE_PLUGIN_ROOT".to_owned(), root.display().to_string()))
        .chain(
            runtime
                .env
                .iter()
                .map(|(key, value)| (key.clone(), expand_with(value, &vars))),
        )
        .collect()
}

/// The plugin's folder in the pack: `runtime.root`, else the pack itself.
fn app_root(runtime: &pack::Runtime) -> Option<PathBuf> {
    let pack = pack::root()?;
    Some(match &runtime.root {
        Some(folder) => pack.join(folder),
        None => pack,
    })
}

fn tools_prefix_ok(prefix: &str) -> bool {
    prefix.len() <= 24
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// The `mcp.json` of one of the app's plugins: kept as written, expanded when a chat starts one.
fn app_servers_of(bytes: &[u8]) -> Result<Vec<AppServerSpec>, String> {
    let document: Value =
        serde_json::from_slice(bytes).map_err(|_| format!("{SERVERS} is not valid JSON."))?;
    let servers = document["servers"]
        .as_array()
        .ok_or_else(|| format!("{SERVERS} needs a list of servers."))?;
    servers
        .iter()
        .map(|server| {
            let name = server["name"]
                .as_str()
                .filter(|name| valid_name(name, MAX_SHOWN_NAME))
                .ok_or_else(|| format!("A server in {SERVERS} has no usable name."))?;
            let tools = server["tools"].as_str().unwrap_or("");
            if !tools_prefix_ok(tools) {
                return Err(format!("The server {name} has an unusable tools prefix."));
            }
            let config = server["config"].clone();
            match config["type"].as_str() {
                Some("stdio") if config["command"].is_string() => {}
                Some("http") if config["url"].is_string() => {}
                _ => return Err(format!("The server {name} in {SERVERS} is not valid.")),
            }
            let credential = match server.get("credential") {
                None | Some(Value::Null) => None,
                Some(value) => Some(
                    serde_json::from_value::<CredentialSpec>(value.clone())
                        .map_err(|_| format!("The key of the server {name} is not valid."))?,
                ),
            };
            let waits = match server.get("waits") {
                None | Some(Value::Null) => None,
                Some(value) => Some(
                    serde_json::from_value::<WaitSpec>(value.clone())
                        .map_err(|_| format!("What the server {name} waits for is not valid."))?,
                ),
            };
            let exclude = server["exclude"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            Ok(AppServerSpec {
                name: name.to_owned(),
                tools: tools.to_owned(),
                online: server["online"] == true,
                when: server["when"]["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|file| valid_name(&file.replace('.', "_"), MAX_NAME))
                    .map(str::to_owned)
                    .collect(),
                credential,
                exclude,
                waits,
                config,
            })
        })
        .collect()
}

fn valid_name(name: &str, limit: usize) -> bool {
    !name.is_empty()
        && name.len() <= limit
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Every file of a folder, read now. A link anywhere refuses the folder: what it points at is not what
/// the digest would cover the next time.
fn read_folder(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut files = BTreeMap::new();
    let mut total = 0usize;
    let mut pending = vec![(root.to_path_buf(), String::new(), 0usize)];
    while let Some((folder, prefix, depth)) = pending.pop() {
        if depth > MAX_DEPTH {
            return Err("The folders go too deep.".into());
        }
        let entries = std::fs::read_dir(&folder).map_err(|_| "The folder cannot be read.")?;
        for entry in entries {
            let entry = entry.map_err(|_| "The folder cannot be read.")?;
            let name = entry.file_name();
            let name = name.to_str().ok_or("A file name is not valid text.")?;
            let relative = format!("{prefix}{name}");
            let kind = entry
                .file_type()
                .map_err(|_| "The folder cannot be read.")?;
            if kind.is_symlink() {
                return Err(format!("{relative} is a link, and links are not followed."));
            }
            if kind.is_dir() {
                pending.push((entry.path(), format!("{relative}/"), depth + 1));
                continue;
            }
            if !kind.is_file() {
                return Err(format!("{relative} is not a file."));
            }
            let bytes =
                std::fs::read(entry.path()).map_err(|_| format!("{relative} cannot be read."))?;
            if bytes.len() > MAX_FILE {
                return Err(format!("{relative} is larger than 1 MiB."));
            }
            total += bytes.len();
            if files.len() >= MAX_FILES || total > MAX_TOTAL {
                return Err("The plugin is larger than the 256 files or 8 MiB it may hold.".into());
            }
            files.insert(relative, bytes);
        }
    }
    Ok(files)
}

/// Over names and contents, each with its length, so that moving a byte between two files shows.
fn digest(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hash = Sha256::new();
    for (path, bytes) in files {
        hash.update((path.len() as u64).to_le_bytes());
        hash.update(path.as_bytes());
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    format!("{:x}", hash.finalize())
}

fn text<'a>(path: &str, bytes: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(bytes).map_err(|_| format!("{path} is not valid UTF-8."))
}

/// `${PLUGIN_ROOT}` in every text of a value.
fn expand(value: &mut Value, root: &str) {
    match value {
        Value::String(text) => *text = text.replace(ROOT, root),
        Value::Array(items) => items.iter_mut().for_each(|item| expand(item, root)),
        Value::Object(fields) => fields.values_mut().for_each(|item| expand(item, root)),
        _ => {}
    }
}

/// One skill of a plugin, from the bytes the plugin's digest was checked against: its shown name
/// (`<plugin>-<name>`), what its frontmatter says, its text, and its `references/` and `scripts/`
/// files keyed by their path in the skill's folder.
#[derive(Clone)]
pub(crate) struct PluginSkill {
    pub name: String,
    pub meta: skills::SkillMeta,
    pub text: String,
    pub files: BTreeMap<String, Vec<u8>>,
    /// The skill had more files than are offered.
    pub files_truncated: bool,
    /// The plugin it comes from.
    pub plugin: String,
}

/// One agent of a plugin, with the plugin's name and the exact text its digest was checked against.
#[derive(Clone)]
pub(crate) struct PluginAgent {
    pub plugin: String,
    pub agent: AgentFile,
    pub text: String,
}

/// What the whole folder says, or why it cannot be used. One broken part breaks the plugin: half a
/// plugin would run hooks whose commands were never there.
struct Plugin {
    name: String,
    version: String,
    description: String,
    sha256: String,
    commands: Vec<Value>,
    skills: Vec<PluginSkill>,
    agents: Vec<PluginAgent>,
    hooks: Option<(Vec<u8>, String)>,
    servers: Vec<(String, Value)>,
    /// One of the app's own plugins: what it runs, and its servers.
    app: Option<AppParts>,
}

fn read_plugin(
    files: &BTreeMap<String, Vec<u8>>,
    root: &Path,
    folder_name: Option<&str>,
) -> Result<Plugin, String> {
    read_plugin_as(files, root, folder_name, false)
}

/// `app`: one of the app's own plugins, whose skills keep their names when they already carry the
/// plugin's (`ponytail`, `ponytail-review`), and whose `runtime`, hooks and servers are the app's.
fn read_plugin_as(
    files: &BTreeMap<String, Vec<u8>>,
    root: &Path,
    folder_name: Option<&str>,
    app: bool,
) -> Result<Plugin, String> {
    let manifest = files
        .get(MANIFEST)
        .ok_or_else(|| format!("There is no {MANIFEST}."))?;
    let manifest: Value =
        serde_json::from_slice(manifest).map_err(|_| format!("{MANIFEST} is not valid JSON."))?;
    let name = manifest["name"]
        .as_str()
        .filter(|name| valid_name(name, MAX_NAME))
        .ok_or_else(|| {
            format!("{MANIFEST} needs a name of letters, digits, - and _, at most {MAX_NAME} long.")
        })?
        .to_owned();
    if folder_name.is_some_and(|folder| folder != name) {
        return Err(format!(
            "The name in {MANIFEST} is not the name of the folder."
        ));
    }
    let description: String = manifest["description"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(MAX_DESCRIPTION)
        .collect();
    let version = manifest["version"].as_str().unwrap_or("").to_owned();
    let shown = |item: &str| -> Result<String, String> {
        let shown = if app && (item == name || item.starts_with(&format!("{name}-"))) {
            item.to_owned()
        } else {
            format!("{name}-{item}")
        };
        if valid_name(&shown, MAX_SHOWN_NAME) {
            Ok(shown)
        } else {
            Err(format!("The name {shown} is not usable."))
        }
    };
    let root_text = root.display().to_string();
    let mut plugin = Plugin {
        sha256: digest(files),
        version,
        description,
        commands: vec![],
        skills: vec![],
        agents: vec![],
        hooks: None,
        servers: vec![],
        app: None,
        name: name.clone(),
    };
    if app {
        let runtime = match manifest.get("runtime") {
            None | Some(Value::Null) => pack::Runtime::default(),
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|_| format!("The runtime in {MANIFEST} is not valid."))?,
        };
        plugin.app = Some(AppParts {
            runtime,
            source: manifest.get("source").cloned().unwrap_or(Value::Null),
            claude_hooks: manifest["hookShape"] == "claude-code",
            servers: match files.get(SERVERS) {
                Some(bytes) => app_servers_of(bytes)?,
                None => vec![],
            },
        });
    }
    for (path, bytes) in files {
        if let Some(file) = path
            .strip_prefix("commands/")
            .and_then(|rest| rest.strip_suffix(".md"))
            .filter(|file| !file.contains('/'))
        {
            let source = text(path, bytes)?;
            if bytes.len() > commands::MAX_COMMAND_FILE {
                return Err(format!("{path} is too large."));
            }
            let (description, body) = commands::split_frontmatter(source)
                .map_err(|()| format!("{path} has a frontmatter block that does not end."))?;
            let body = body.trim();
            if body.is_empty() {
                return Err(format!("{path} is empty."));
            }
            plugin.commands.push(json!({
                "name": shown(file)?,
                "description": description.unwrap_or_else(|| commands::generated_description(body)),
                "body": body,
                "problem": null,
                "plugin": name,
            }));
        } else if let Some(folder) = path
            .strip_prefix("skills/")
            .and_then(|rest| rest.strip_suffix("/SKILL.md"))
            .filter(|folder| !folder.contains('/'))
        {
            let source = text(path, bytes)?;
            if bytes.len() > skills::MAX_SKILL_FILE {
                return Err(format!("{path} is too large."));
            }
            let meta = skills::metadata(source)
                .filter(|meta| {
                    meta.name == folder && meta.description.chars().count() <= MAX_DESCRIPTION
                })
                .ok_or_else(|| {
                    format!("{path} needs a name equal to its folder, a description, and valid options (disable-model-invocation and user-invocable are true or false, argument-hint is short, allowed-tools is a short list).")
                })?;
            if !meta.model_invocable && !meta.user_invocable {
                return Err(format!(
                    "{path}: Neither you nor the agent can start this skill."
                ));
            }
            // Its own files come from the same verified bytes: only `references/` and `scripts/`,
            // plain names, so deep, and so many.
            let prefix = format!("skills/{folder}/");
            let mut bundled = files
                .iter()
                .filter_map(|(file, bytes)| {
                    let relative = file.strip_prefix(&prefix)?;
                    skills::bundle_path_ok(relative).then(|| (relative.to_owned(), bytes.clone()))
                })
                .collect::<Vec<_>>();
            let files_truncated = bundled.len() > skills::MAX_BUNDLE_FILES;
            bundled.truncate(skills::MAX_BUNDLE_FILES);
            plugin.skills.push(PluginSkill {
                name: shown(&meta.name)?,
                meta,
                text: source.to_owned(),
                files: bundled.into_iter().collect(),
                files_truncated,
                plugin: name.clone(),
            });
        } else if let Some(file) = path
            .strip_prefix("agents/")
            .and_then(|rest| rest.strip_suffix(".md"))
            .filter(|file| !file.contains('/'))
        {
            let source = text(path, bytes)?;
            let agent = agents::parse(&shown(file)?, source)
                .ok_or_else(|| format!("{path} needs a description and instructions."))?;
            plugin.agents.push(PluginAgent {
                plugin: name.clone(),
                agent,
                text: source.to_owned(),
            });
        }
    }
    if let Some(bytes) = files.get(HOOKS) {
        hook_config::parse(bytes).map_err(|reason| format!("{HOOKS}: {reason}"))?;
        plugin.hooks = Some((bytes.clone(), super::mcp::digest(bytes)));
    }
    if let Some(bytes) = files.get(SERVERS).filter(|_| !app) {
        let document: Value =
            serde_json::from_slice(bytes).map_err(|_| format!("{SERVERS} is not valid JSON."))?;
        let servers = document["servers"]
            .as_array()
            .ok_or_else(|| format!("{SERVERS} needs a list of servers."))?;
        for server in servers {
            let item = server["name"]
                .as_str()
                .filter(|name| valid_name(name, MAX_NAME))
                .ok_or_else(|| format!("A server in {SERVERS} has no usable name."))?;
            let mut config = server["config"].clone();
            expand(&mut config, &root_text);
            let parsed: Config = serde_json::from_value(config.clone())
                .map_err(|_| format!("The server {item} in {SERVERS} is not valid."))?;
            parsed
                .validate()
                .map_err(|reason| format!("The server {item} in {SERVERS}: {reason}"))?;
            plugin.servers.push((format!("{name}: {item}"), config));
        }
    }
    Ok(plugin)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    enabled: BTreeMap<String, Enabled>,
    /// The app's own plugins the user turned off, by name.
    #[serde(rename = "appOff", skip_serializing_if = "Vec::is_empty")]
    app_off: Vec<String>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Enabled {
    /// The contents the user turned on.
    sha256: String,
    /// The `hooks.json` the user turned on as well, by the digest of its bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    hooks: Option<String>,
    /// The ordinary MCP servers this made, so they go with it.
    servers: Vec<ServerRecord>,
    /// This install's signature of the name, `sha256` and `hooks` (`native/grant_key.rs`). A choice
    /// without one, an older release's included, turns nothing on.
    #[serde(skip_serializing_if = "String::is_empty")]
    hmac: String,
}

/// What the signature of one plugin's choice covers.
fn grant_message(name: &str, enabled: &Enabled) -> String {
    format!(
        "{name}\n{}\n{}",
        enabled.sha256,
        enabled.hooks.as_deref().unwrap_or("")
    )
}
#[derive(Clone, Serialize, Deserialize)]
struct ServerRecord {
    id: String,
    name: String,
}

/// One plugin's hooks for a turn.
pub(crate) struct PluginHooks {
    pub(crate) parsed: hook_config::Parsed,
    /// Of one of the app's own plugins, not of one the user installed.
    pub(crate) app: bool,
}

pub struct Plugins {
    dir: PathBuf,
    state: PathBuf,
    bundled: &'static [Bundled],
    gate: Mutex<()>,
}

impl Plugins {
    pub fn at(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(FOLDER),
            state: data_dir.join(STATE),
            bundled: BUNDLED,
            gate: Mutex::new(()),
        }
    }
    /// The same folder without the app's own plugins: what the user installed, and nothing else.
    pub(crate) fn without_bundled(self) -> Self {
        Self {
            bundled: &[],
            ..self
        }
    }
    /// One of the app's own plugins, unless a folder of the user's has its name.
    fn bundled(&self, name: &str) -> Option<Result<Plugin, String>> {
        let (_, files) = self.bundled.iter().find(|(bundled, _)| *bundled == name)?;
        let root = self.dir.join(name);
        if root.exists() {
            return None;
        }
        let files = files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
            .collect::<BTreeMap<_, _>>();
        // Its hooks and servers start only while the plugin can run here ([`Self::hooks`],
        // [`Self::app_servers`]); no grant is asked for: they are the app's.
        Some(read_plugin_as(&files, &root, Some(name), true))
    }
    /// The app's own plugins that are on: every one the user did not turn off.
    fn bundled_on(&self, state: &State) -> Vec<Plugin> {
        self.bundled
            .iter()
            .filter(|(name, _)| !state.app_off.iter().any(|off| off == name))
            .filter_map(|(name, _)| self.bundled(name)?.ok())
            .collect()
    }
    pub fn folder(&self) -> PathBuf {
        self.dir.clone()
    }
    fn data_dir(&self) -> &Path {
        self.state.parent().unwrap_or(Path::new("."))
    }
    /// Whether this install signed the choice as it reads now.
    fn signed(&self, name: &str, enabled: &Enabled) -> bool {
        super::grant_key::verify(
            self.data_dir(),
            PURPOSE,
            &grant_message(name, enabled),
            Some(&enabled.hmac),
        )
    }
    /// Sign the choice after the user's click changed it.
    fn seal(&self, name: &str, enabled: &mut Enabled) -> Result<(), String> {
        enabled.hmac =
            super::grant_key::sign(self.data_dir(), PURPOSE, &grant_message(name, enabled))?;
        Ok(())
    }
    fn read_state(&self) -> Result<State, String> {
        match std::fs::read(&self.state) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| UNREADABLE_STATE.to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(_) => Err(UNREADABLE_STATE.into()),
        }
    }
    fn write_state(&self, state: &State) -> Result<(), String> {
        use std::io::Write;
        let failed = || "Could not save the plugin choices.".to_owned();
        let parent = self.state.parent().ok_or_else(failed)?;
        std::fs::create_dir_all(parent).map_err(|_| failed())?;
        let temp = self
            .state
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let body = serde_json::to_vec(state).map_err(|_| failed())?;
        let written = std::fs::File::create(&temp)
            .and_then(|mut file| {
                file.write_all(&body)?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&temp, &self.state));
        written.map_err(|_| {
            let _ = std::fs::remove_file(&temp);
            failed()
        })
    }
    fn load(&self, name: &str) -> Result<Plugin, String> {
        let root = self.dir.join(name);
        let files = read_folder(&root)?;
        read_plugin(&files, &root, Some(name))
    }
    /// The plugins whose contents are what the user turned on, then the app's own that are on. Nothing
    /// else is ever offered. No file of the folder is read while the user turned none on, so plugins
    /// cost a chat nothing but the app's own, which are already in memory.
    fn on(&self) -> Vec<(Plugin, Enabled)> {
        let Ok(state) = self.read_state() else {
            return vec![];
        };
        let bundled = self.bundled_on(&state);
        state
            .enabled
            .into_iter()
            .filter(|(name, _)| valid_name(name, MAX_NAME))
            .filter_map(|(name, enabled)| {
                let plugin = self.load(&name).ok()?;
                (plugin.sha256 == enabled.sha256 && self.signed(&name, &enabled))
                    .then_some((plugin, enabled))
            })
            .chain(
                bundled
                    .into_iter()
                    .map(|plugin| (plugin, Enabled::default())),
            )
            .collect()
    }
    pub fn commands(&self) -> Vec<Value> {
        self.on()
            .into_iter()
            .flat_map(|(plugin, _)| plugin.commands)
            .collect()
    }
    /// Each skill with its text, options and own files, all from the verified bytes.
    pub(crate) fn skills(&self) -> Vec<PluginSkill> {
        self.on()
            .into_iter()
            .flat_map(|(plugin, _)| plugin.skills)
            .collect()
    }
    pub fn agents(&self) -> Vec<AgentFile> {
        self.plugin_agents()
            .into_iter()
            .map(|agent| agent.agent)
            .collect()
    }
    /// Each agent with the plugin it comes from and its text, for the agent editor's read-only view.
    pub(crate) fn plugin_agents(&self) -> Vec<PluginAgent> {
        self.on()
            .into_iter()
            .flat_map(|(plugin, _)| plugin.agents)
            .collect()
    }
    /// The hooks that hold their own grant, parsed from the bytes it was checked against, and the
    /// hooks of the app's own plugins that can run here.
    pub(crate) fn hooks(&self) -> Vec<PluginHooks> {
        self.on()
            .into_iter()
            .filter_map(|(plugin, enabled)| {
                if plugin.app.is_some() {
                    let parsed = self.app_hooks(&plugin)?;
                    return Some(PluginHooks { parsed, app: true });
                }
                let (bytes, sha256) = plugin.hooks?;
                if enabled.hooks.as_deref() != Some(sha256.as_str()) {
                    return None;
                }
                let mut parsed = hook_config::parse(&bytes).ok()?;
                let root = self.dir.join(&plugin.name).display().to_string();
                for (_, group) in &mut parsed.groups {
                    for entry in &mut group.hooks {
                        entry.id = format!("{}:{}", plugin.name, entry.id);
                        entry.hook.command = entry.hook.command.replace(ROOT, &root);
                    }
                }
                Some(PluginHooks { parsed, app: false })
            })
            .collect()
    }
    /// One app plugin's hooks, with its folder, its data folder and Node.js filled in, or none while
    /// it cannot run here.
    fn app_hooks(&self, plugin: &Plugin) -> Option<hook_config::Parsed> {
        let app = plugin.app.as_ref()?;
        let (bytes, _) = plugin.hooks.as_ref()?;
        if !pack::readiness(self.data_dir(), &plugin.name, &app.runtime).usable() {
            return None;
        }
        let root = app_root(&app.runtime)?;
        let data = pack::data_dir(self.data_dir(), &plugin.name);
        let vars = app_vars(&root, &data);
        let env = app_env(&app.runtime, &root, &data);
        let node = app.runtime.node.as_ref().and_then(|_| pack::node());
        let mut parsed = hook_config::parse(bytes).ok()?;
        for (_, group) in &mut parsed.groups {
            group.claude_shape = app.claude_hooks;
            for entry in &mut group.hooks {
                entry.id = format!("{}:{}", plugin.name, entry.id);
                let hook = &mut entry.hook;
                hook.command = expand_with(&hook.command, &vars);
                // `node` is the Node.js the readiness check found, which a PATH may not hold.
                if hook.args.is_some() && hook.command == "node" {
                    if let Some(node) = &node {
                        hook.command = node.path.display().to_string();
                    }
                }
                if let Some(args) = &mut hook.args {
                    for arg in args.iter_mut() {
                        *arg = expand_with(arg, &vars);
                    }
                }
                hook.env.extend(env.iter().cloned());
                hook.claude_shape = app.claude_hooks;
            }
        }
        Some(parsed)
    }
    /// The servers of the app's own plugins that are on and can run here now.
    pub(crate) fn app_servers(&self) -> Vec<AppServer> {
        let Ok(state) = self.read_state() else {
            return vec![];
        };
        self.bundled_on(&state)
            .into_iter()
            .filter_map(|plugin| {
                let app = plugin.app?;
                if app.servers.is_empty()
                    || !pack::readiness(self.data_dir(), &plugin.name, &app.runtime).usable()
                {
                    return None;
                }
                let root = app_root(&app.runtime).or_else(|| {
                    // A plugin whose servers need nothing of the pack (an online service).
                    (app.runtime.root.is_none() && app.runtime.bin.is_empty())
                        .then(|| self.data_dir().to_path_buf())
                })?;
                let data = pack::data_dir(self.data_dir(), &plugin.name);
                Some(
                    app.servers
                        .into_iter()
                        .filter(|spec| self.server_waits(&plugin.name, spec).is_none())
                        .map(|spec| AppServer {
                            plugin: plugin.name.clone(),
                            version: plugin.version.clone(),
                            spec,
                            runtime: app.runtime.clone(),
                            root: root.clone(),
                            data: data.clone(),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .flatten()
            .collect()
    }
    /// Why one of a usable plugin's servers cannot start now: its key is required and not saved, or
    /// what it waits for does not answer. No chat tries it until then.
    pub(crate) fn server_waits(&self, plugin: &str, spec: &AppServerSpec) -> Option<String> {
        if let Some(credential) = spec.credential.as_ref().filter(|c| !c.optional) {
            if pack::credential(self.data_dir(), plugin, &credential.id).is_none() {
                return Some(format!("{} waits for its key: add it below.", spec.name));
            }
        }
        let waits = spec.waits.as_ref()?;
        (!pack::listening(waits.port)).then(|| waits.what.clone())
    }
    /// Whether one of the app's plugins is still on: the cheap look a running server's check makes.
    pub(crate) fn app_plugin_on(&self, name: &str) -> bool {
        self.bundled.iter().any(|(bundled, _)| *bundled == name)
            && !self.dir.join(name).exists()
            && self
                .read_state()
                .is_ok_and(|state| !state.app_off.iter().any(|off| off == name))
    }
    /// What one of the app's plugins added to its environment, for its servers.
    pub(crate) fn app_server_env(server: &AppServer) -> Vec<(String, String)> {
        app_env(&server.runtime, &server.root, &server.data)
    }
    /// Starts what the app's plugins that are on install for themselves (Serena, with the pack's
    /// `uv`), on threads of their own, and writes their seed files. `again`: also what failed before
    /// (Settings' "Install again").
    pub fn prepare_runtimes(&self, again: bool) {
        let Ok(state) = self.read_state() else {
            return;
        };
        for plugin in self.bundled_on(&state) {
            let Some(app) = &plugin.app else {
                continue;
            };
            let seeds = self.seeds(&plugin.name, &app.runtime);
            if let Some(python) = &app.runtime.python {
                if again {
                    pack::forget_install(self.data_dir(), &plugin.name);
                }
                pack::start_provision(self.data_dir(), &plugin.name, python, seeds.clone(), again);
            }
            pack::write_seeds(self.data_dir(), &plugin.name, &seeds, true);
        }
    }
    /// Settings' "Check again": Node.js and the browser are looked for again, what has not been
    /// installed is started, and the list answers with what holds now.
    pub fn check_again(&self, servers: &ConfigStore) -> Value {
        pack::forget();
        self.prepare_runtimes(false);
        self.view(servers)
    }
    /// Settings' "Install again" of one of the app's plugins that installs a program of its own
    /// (Serena): what its last install left in its data folder is forgotten and it runs again.
    pub fn reinstall(&self, name: &str, servers: &ConfigStore) -> Result<Value, String> {
        let plugin = self
            .bundled(name)
            .ok_or_else(|| "Unknown plugin.".to_owned())??;
        let app = plugin.app.as_ref().ok_or("Unknown plugin.")?;
        let python = app
            .runtime
            .python
            .as_ref()
            .ok_or("This plugin installs nothing of its own.")?;
        pack::forget_install(self.data_dir(), name);
        let seeds = self.seeds(name, &app.runtime);
        pack::start_provision(self.data_dir(), name, python, seeds, true);
        Ok(self.view(servers))
    }
    /// The key the user gives one of the app's plugins for its own service (Context7's), or `None`
    /// to remove it. It goes to the credential store, never into a file the app shows.
    pub fn set_key(
        &self,
        name: &str,
        id: &str,
        value: Option<&str>,
        servers: &ConfigStore,
    ) -> Result<Value, String> {
        let plugin = self
            .bundled(name)
            .ok_or_else(|| "Unknown plugin.".to_owned())??;
        let takes = plugin.app.as_ref().is_some_and(|app| {
            app.servers.iter().any(|server| {
                server
                    .credential
                    .as_ref()
                    .is_some_and(|credential| credential.id == id)
            })
        });
        if !takes {
            return Err("This plugin takes no such key.".into());
        }
        pack::set_credential(self.data_dir(), name, id, value)?;
        Ok(self.view(servers))
    }
    /// A plugin's seed files, by their path in its data folder, with their text expanded.
    fn seeds(&self, plugin: &str, runtime: &pack::Runtime) -> Vec<(String, String)> {
        if runtime.seed.is_empty() {
            return vec![];
        }
        let data = self.data_dir().join(pack::DATA_FOLDER).join(plugin);
        let vars = app_vars(&app_root(runtime).unwrap_or_else(|| data.clone()), &data);
        runtime
            .seed
            .iter()
            .filter_map(|(target, file)| {
                let text = app_file(plugin, file)?;
                Some((target.clone(), expand_with(text, &vars)))
            })
            .collect()
    }
    /// Brings the MCP servers in line with what is on, and says what a chat should say: the plugins
    /// that changed or stopped working. Never an error: the chat goes on without them.
    pub fn reconcile(&self, servers: &ConfigStore) -> Vec<String> {
        let _guard = super::lock(&self.gate);
        let mut state = match self.read_state() {
            Ok(state) => state,
            Err(notice) => {
                return if self.state.exists() {
                    vec![notice]
                } else {
                    vec![]
                };
            }
        };
        let mut notices = vec![];
        let mut changed = false;
        for (name, enabled) in &mut state.enabled {
            let reason = match self.load(name) {
                Ok(plugin) if plugin.sha256 == enabled.sha256 && self.signed(name, enabled) => {
                    continue
                }
                Ok(plugin) if plugin.sha256 == enabled.sha256 => format!(
                    "The plugin {name} was turned on by an older version of AI Bridge or outside Settings, and this version cannot confirm that, so it is off until you enable it again in Settings › Plugins & hooks."
                ),
                Ok(_) => format!(
                    "The plugin {name} changed, so it is off until you enable it again in Settings › Plugins & hooks."
                ),
                Err(reason) => format!("The plugin {name} is off: {reason}"),
            };
            notices.push(reason);
            // Off for good: contents that change back are not something the user turned on again.
            if !enabled.sha256.is_empty() {
                delete_servers(servers, &enabled.servers);
                enabled.servers.clear();
                enabled.sha256.clear();
                enabled.hooks = None;
                changed = true;
            }
        }
        if changed {
            if let Err(error) = self.write_state(&state) {
                tracing::warn!("{error}");
            }
        }
        notices
    }
    /// Settings' view: every folder with what it holds, its state and the digest a click refers to.
    pub fn view(&self, servers: &ConfigStore) -> Value {
        let _guard = super::lock(&self.gate);
        self.view_locked(servers)
    }
    fn view_locked(&self, servers: &ConfigStore) -> Value {
        let (state, notice) = match self.read_state() {
            Ok(state) => (state, Value::Null),
            Err(notice) => (State::default(), json!(notice)),
        };
        let mut names = std::fs::read_dir(&self.dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                    .filter(|name| !name.starts_with('.'))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        names.sort();
        names.truncate(MAX_PLUGINS);
        let known = servers.list().unwrap_or_default();
        // The app's own first: on unless turned off, and nothing of them to confirm or delete.
        let app = self.bundled.iter().filter_map(|(name, _)| {
            let mut row = json!({"name": name, "source": "app"});
            match self.bundled(name)? {
                Err(reason) => {
                    row["state"] = json!("broken");
                    row["problem"] = json!(reason);
                }
                Ok(plugin) => {
                    let off = state.app_off.iter().any(|off| off == name);
                    row["state"] = json!(if off { "off" } else { "on" });
                    describe(&mut row, &plugin);
                    self.describe_app(&mut row, &plugin, off);
                }
            }
            Some(row)
        });
        let plugins = names.into_iter().map(|name| {
            let enabled = state.enabled.get(&name);
            let mut row = json!({"name": name, "source": "user"});
            if !valid_name(&name, MAX_NAME) {
                row["state"] = json!("broken");
                row["problem"] = json!("The folder name is not usable.");
                return row;
            }
            match self.load(&name) {
                Err(reason) => {
                    row["state"] = json!("broken");
                    row["problem"] = json!(reason);
                }
                Ok(plugin) => {
                    let on = enabled.is_some_and(|enabled| {
                        enabled.sha256 == plugin.sha256 && self.signed(&name, enabled)
                    });
                    row["state"] = json!(match (on, enabled.is_some()) {
                        (true, _) => "on",
                        (false, true) => "changed",
                        (false, false) => "off",
                    });
                    describe(&mut row, &plugin);
                    let root = self.dir.join(&plugin.name).display().to_string();
                    row["hooks"] = json!(plugin
                        .hooks
                        .as_ref()
                        .map(|(bytes, _)| hook_rows(bytes, &root))
                        .unwrap_or_default());
                    row["hooksEnabled"] = json!(
                        on && plugin.hooks.as_ref().is_some_and(|(_, sha256)| {
                            enabled.and_then(|enabled| enabled.hooks.as_deref())
                                == Some(sha256.as_str())
                        })
                    );
                    row["servers"] = json!(plugin
                        .servers
                        .iter()
                        .map(|(name, config)| {
                            let on = known
                                .iter()
                                .any(|(server, enabled)| server.name == *name && *enabled);
                            json!({"name": name, "config": config, "enabled": on})
                        })
                        .collect::<Vec<_>>());
                }
            }
            row
        });
        let plugins = app.chain(plugins).collect::<Vec<_>>();
        json!({"folder": self.dir, "plugins": plugins, "notice": notice})
    }
    /// What Settings shows of one of the app's plugins: where it comes from, whether it can run
    /// here and why not, its hooks and servers, and what its install could not prepare.
    fn describe_app(&self, row: &mut Value, plugin: &Plugin, off: bool) {
        let Some(app) = &plugin.app else {
            return;
        };
        row["sourceInfo"] = app.source.clone();
        let root = app_root(&app.runtime)
            .map(|root| root.display().to_string())
            .unwrap_or_default();
        row["hooks"] = json!(plugin
            .hooks
            .as_ref()
            .map(|(bytes, _)| hook_rows(bytes, &root))
            .unwrap_or_default());
        row["hooksEnabled"] = json!(!off && plugin.hooks.is_some());
        let ids = app
            .servers
            .iter()
            .map(|spec| pack::app_server_id(&plugin.name, &spec.name))
            .collect::<Vec<_>>();
        row["servers"] = json!(app
            .servers
            .iter()
            .zip(&ids)
            .map(|(spec, id)| {
                let mut server = json!({
                    "name": spec.name,
                    "id": id,
                    "online": spec.online,
                    "when": spec.when,
                    "enabled": !off,
                });
                if let Some(credential) = &spec.credential {
                    server["credential"] = json!({
                        "id": credential.id,
                        "optional": credential.optional,
                        "saved": pack::credential(self.data_dir(), &plugin.name, &credential.id).is_some(),
                    });
                }
                server
            })
            .collect::<Vec<_>>());
        let readiness = if off {
            None
        } else {
            let base = pack::readiness(self.data_dir(), &plugin.name, &app.runtime);
            let waits = app
                .servers
                .iter()
                .filter_map(|spec| self.server_waits(&plugin.name, spec))
                .collect::<Vec<_>>();
            Some(if base == pack::Readiness::Ready && !waits.is_empty() {
                pack::Readiness::Waiting(waits.join(" "))
            } else {
                pack::with_servers(base, &ids)
            })
        };
        row["readiness"] = readiness.map_or(Value::Null, |readiness| readiness.to_json());
        let notes = pack::install_notes(self.data_dir(), &plugin.name);
        if !notes.is_empty() {
            row["installNotes"] = json!(notes);
        }
        if plugin.name == "ponytail" {
            // The level the core reads, from the global file only, so the row shows what is in effect.
            row["level"] = json!(pack::ponytail_level(self.data_dir()));
            row["levels"] = json!(pack::PONYTAIL_LEVELS);
        }
        row["runtime"] = json!({
            "node": app.runtime.node,
            "browser": app.runtime.browser,
            "python": app.runtime.python.as_ref().map(|python| json!({"package": python.package, "version": python.version})),
            "bin": app.runtime.bin,
        });
    }
    /// A copy of a local folder the user chose, off until they turn it on. The folder is read once and
    /// what was read is what is written, so what was checked is what is installed.
    pub fn install(&self, source: &Path, servers: &ConfigStore) -> Result<Value, String> {
        let _guard = super::lock(&self.gate);
        let files = read_folder(source)?;
        let manifest: Value = files
            .get(MANIFEST)
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .ok_or_else(|| format!("There is no usable {MANIFEST}."))?;
        let name = manifest["name"]
            .as_str()
            .filter(|name| valid_name(name, MAX_NAME))
            .ok_or_else(|| format!("{MANIFEST} needs a usable name."))?
            .to_owned();
        let target = self.dir.join(&name);
        read_plugin(&files, &target, Some(&name))?;
        let failed = || "Could not install the plugin.".to_owned();
        let incoming = self.dir.join(format!(".install-{}", uuid::Uuid::new_v4()));
        let written = (|| -> std::io::Result<()> {
            for (path, bytes) in &files {
                let file = incoming.join(path);
                if let Some(parent) = file.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(file, bytes)?;
            }
            Ok(())
        })();
        if written.is_err() {
            let _ = std::fs::remove_dir_all(&incoming);
            return Err(failed());
        }
        let outgoing = self.dir.join(format!(".removed-{}", uuid::Uuid::new_v4()));
        let had = target.exists();
        if had && std::fs::rename(&target, &outgoing).is_err() {
            let _ = std::fs::remove_dir_all(&incoming);
            return Err(failed());
        }
        if std::fs::rename(&incoming, &target).is_err() {
            if had {
                let _ = std::fs::rename(&outgoing, &target);
            }
            let _ = std::fs::remove_dir_all(&incoming);
            return Err(failed());
        }
        let _ = std::fs::remove_dir_all(&outgoing);
        Ok(self.view_locked(servers))
    }
    /// The user's click. `sha256` is what the page showed: contents that changed since then are not
    /// what the user looked at.
    pub fn set_enabled(
        &self,
        name: &str,
        enabled: bool,
        sha256: Option<&str>,
        servers: &ConfigStore,
    ) -> Result<Value, String> {
        let _guard = super::lock(&self.gate);
        if !valid_name(name, MAX_NAME) {
            return Err("Unknown plugin.".into());
        }
        let mut state = self.read_state()?;
        if self.bundled(name).is_some() {
            // The app's own: the switch is the whole choice, and only "off" is written down.
            state.app_off.retain(|off| off != name);
            if !enabled {
                state.app_off.push(name.to_owned());
            }
            self.write_state(&state)?;
            return Ok(self.view_locked(servers));
        }
        if enabled {
            let plugin = self.load(name)?;
            if sha256 != Some(plugin.sha256.as_str()) {
                return Err(CHANGED_AFTER_LOOK.into());
            }
            let earlier = state.enabled.get(name).cloned().unwrap_or_default();
            delete_servers(servers, &earlier.servers);
            let mut made = vec![];
            for (server, config) in &plugin.servers {
                match servers.mutate("create", &json!({"name": server, "config": config})) {
                    Ok(answer) => made.push(ServerRecord {
                        id: answer["server"]["id"].as_str().unwrap_or("").to_owned(),
                        name: server.clone(),
                    }),
                    Err(error) => {
                        delete_servers(servers, &made);
                        return Err(format!("The server {server}: {error}"));
                    }
                }
            }
            let mut choice = Enabled {
                sha256: plugin.sha256,
                hooks: None,
                servers: made.clone(),
                hmac: String::new(),
            };
            if let Err(error) = self.seal(name, &mut choice) {
                delete_servers(servers, &made);
                return Err(error);
            }
            state.enabled.insert(name.to_owned(), choice);
            if let Err(error) = self.write_state(&state) {
                delete_servers(servers, &made);
                return Err(error);
            }
        } else if let Some(earlier) = state.enabled.remove(name) {
            self.write_state(&state)?;
            delete_servers(servers, &earlier.servers);
        }
        Ok(self.view_locked(servers))
    }
    /// The grant of a plugin's hooks: the same act as enabling the user's own file, for these bytes.
    pub fn enable_hooks(
        &self,
        name: &str,
        sha256: Option<&str>,
        servers: &ConfigStore,
    ) -> Result<Value, String> {
        let _guard = super::lock(&self.gate);
        if !valid_name(name, MAX_NAME) {
            return Err("Unknown plugin.".into());
        }
        let mut state = self.read_state()?;
        let plugin = self.load(name)?;
        let signed = state
            .enabled
            .get(name)
            .is_some_and(|enabled| self.signed(name, enabled));
        let enabled = state
            .enabled
            .get_mut(name)
            .filter(|enabled| signed && enabled.sha256 == plugin.sha256)
            .ok_or("Turn this plugin on first.")?;
        if sha256 != Some(plugin.sha256.as_str()) {
            return Err(CHANGED_AFTER_LOOK.into());
        }
        let (_, hooks) = plugin.hooks.as_ref().ok_or("This plugin has no hooks.")?;
        enabled.hooks = Some(hooks.clone());
        self.seal(name, enabled)?;
        self.write_state(&state)?;
        Ok(self.view_locked(servers))
    }
    /// The user's click: the plugin's copy, its choice and its servers go. The folder they installed
    /// it from is not touched.
    pub fn delete(&self, name: &str, servers: &ConfigStore) -> Result<Value, String> {
        let _guard = super::lock(&self.gate);
        if !valid_name(name, MAX_NAME) {
            return Err("Unknown plugin.".into());
        }
        let mut state = self.read_state()?;
        if let Some(earlier) = state.enabled.remove(name) {
            self.write_state(&state)?;
            delete_servers(servers, &earlier.servers);
        }
        let target = self.dir.join(name);
        let metadata = std::fs::symlink_metadata(&target);
        match metadata {
            Ok(metadata) if metadata.file_type().is_symlink() => std::fs::remove_file(&target)
                .or_else(|_| std::fs::remove_dir(&target))
                .map_err(|_| "Could not delete the plugin.")?,
            Ok(_) => {
                std::fs::remove_dir_all(&target).map_err(|_| "Could not delete the plugin.")?
            }
            Err(_) => {}
        }
        Ok(self.view_locked(servers))
    }
    pub fn ensure_folder(&self) -> Result<String, String> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|_| "Could not create the plugins folder.".to_owned())?;
        Ok(self.dir.display().to_string())
    }
}

/// What a plugin holds, for its row in Settings.
fn describe(row: &mut Value, plugin: &Plugin) {
    row["version"] = json!(plugin.version);
    row["description"] = json!(plugin.description);
    row["sha256"] = json!(plugin.sha256);
    row["commands"] = json!(plugin
        .commands
        .iter()
        .map(|command| command["name"].clone())
        .collect::<Vec<_>>());
    row["skills"] = json!(plugin
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect::<Vec<_>>());
    row["agents"] = json!(plugin
        .agents
        .iter()
        .map(|agent| agent.agent.name.as_str())
        .collect::<Vec<_>>());
}

fn hook_rows(bytes: &[u8], root: &str) -> Vec<Value> {
    let Ok(parsed) = hook_config::parse(bytes) else {
        return vec![];
    };
    parsed
        .groups
        .iter()
        .flat_map(|(event, group)| {
            group.hooks.iter().map(move |entry| {
                json!({
                    "event": event,
                    "matcher": entry.matcher,
                    "command": entry.hook.command.replace(ROOT, root),
                })
            })
        })
        .collect()
}

/// A server the user removed by hand is simply gone already.
fn delete_servers(servers: &ConfigStore, records: &[ServerRecord]) {
    let Ok(known) = servers.list() else {
        return;
    };
    for record in records {
        if let Some((server, _)) = known.iter().find(|(server, _)| server.id == record.id) {
            if let Err(error) = servers.mutate(
                "delete",
                &json!({"serverId": server.id, "revision": server.revision}),
            ) {
                tracing::warn!(
                    "The plugin server {} could not be removed: {error}",
                    record.name
                );
            }
        }
    }
}
