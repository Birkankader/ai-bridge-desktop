//! The MCP servers of the app's own plugins (Context Mode, Context7, Serena). They are built for each
//! turn from the plugin's `mcp.json` and never written into `native-mcp.json`, and they go the way a
//! stored server goes: the same approval, journal, pool and reconnects. What differs:
//!
//! - their ids are fixed ([`pack::app_server_id`]) and their revision is the plugin's version and
//!   definition, so "allow in every chat" holds for them across chats and restarts;
//! - their launch is the app's: a program of the plugin pack, the Node.js the readiness check found,
//!   or the Python program the pack's `uv` installed, with the whole process environment (as the
//!   built-in agent's own commands get it) and what the plugin adds;
//! - their tools have names a model can read (`mcp_serena_find_symbol`, `mcp_ctx_execute`), still
//!   starting with `mcp_`, and their descriptions are the app's, not an untrusted server's;
//! - they are offered only while their plugin is on and can run here, and Serena only in a project
//!   of its languages ([`pack::project_root`]).
use super::config::{self, Binding, Config, Resolved, Server};
use super::{digest, lock, NativeMcp};
use crate::cli::Env;
use crate::native::pack;
use crate::native::plugins::{AppServer, CredentialSpec, Plugins};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What the MCP path keeps of one app server between building it and calling it.
#[derive(Clone)]
pub(super) struct AppMeta {
    pub plugin: String,
    /// What its tools' model names start with after `mcp_`.
    pub prefix: String,
    pub credential: Option<CredentialSpec>,
    /// The headers its definition sends to its address, besides the key.
    pub headers: Vec<(String, String)>,
    /// Its tools the model is not offered.
    pub exclude: Vec<String>,
    /// It is started for a project of its own kind (Serena), so what it offers may depend on it.
    pub project: bool,
}

/// `mcp_` and the tool's own name, `prefix` in front unless it is already there, every character a
/// function name may not hold made `_`. At most 64 characters, what every provider accepts.
pub(super) fn readable_name(prefix: &str, tool: &str) -> String {
    let tool = tool
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let body = if tool.starts_with(prefix) {
        tool
    } else {
        format!("{prefix}{tool}")
    };
    format!("mcp_{body}").chars().take(64).collect()
}

fn separator() -> &'static str {
    if cfg!(windows) {
        ";"
    } else {
        ":"
    }
}

/// `dirs` in front of the environment's PATH, each once.
fn with_path(env: &mut BTreeMap<String, String>, process: &Env, dirs: &[PathBuf]) {
    let current = env
        .get("PATH")
        .cloned()
        .or_else(|| process.get("PATH").map(str::to_owned))
        .unwrap_or_default();
    let mut parts = dirs
        .iter()
        .map(|dir| dir.display().to_string())
        .collect::<Vec<_>>();
    for part in current.split(separator()) {
        if !part.is_empty() && !parts.iter().any(|known| known == part) {
            parts.push(part.to_owned());
        }
    }
    env.insert("PATH".into(), parts.join(separator()));
}

impl NativeMcp {
    /// Whether turns get the servers of the app's plugins: always in the app, never in a unit
    /// test, so no test reaches Context7 over the network or counts its tools.
    fn app_offered(&self) -> bool {
        !cfg!(test)
    }

    /// The servers of the app's plugins a turn of `chat` with these roots gets. One that cannot be
    /// built (its program is gone since the readiness check) is left out and Settings says why.
    pub(super) fn app_servers(&self, chat: Option<&str>, roots: &[PathBuf]) -> Vec<Server> {
        let mut servers = vec![];
        if !self.app_offered() {
            return servers;
        }
        for app in Plugins::at(&self.data_dir).app_servers() {
            let workspace = if app.spec.when.is_empty() {
                roots.first().cloned().unwrap_or_else(|| app.data.clone())
            } else {
                match pack::project_root(roots, &app.spec.when) {
                    Some(root) => root,
                    None => continue,
                }
            };
            let id = app.id();
            match self.app_server(&app, chat.unwrap_or(""), &workspace) {
                Ok(server) => servers.push(server),
                Err(error) => pack::record_failure(&id, &error),
            }
        }
        servers
    }

    /// The ids of every app server whose plugin is on and can run here, whatever the roots.
    pub(super) fn app_server_ids(&self) -> Vec<String> {
        if !self.app_offered() {
            return vec![];
        }
        Plugins::at(&self.data_dir)
            .app_servers()
            .iter()
            .map(AppServer::id)
            .collect()
    }

    fn app_server(&self, app: &AppServer, chat: &str, workspace: &Path) -> Result<Server, String> {
        let mut vars = app.vars();
        vars.push(("WORKSPACE", workspace.display().to_string()));
        vars.push(("CHAT_ID", chat.to_owned()));
        if let Some(python) = &app.runtime.python {
            let program = pack::python_program(&self.data_dir, &app.plugin, python)
                .ok_or_else(|| format!("{} is not installed yet.", python.package))?;
            vars.push(("PYTHON_PROGRAM", program.display().to_string()));
        }
        let expand = |value: &Value| -> String {
            let text = value.as_str().unwrap_or("");
            let vars = vars
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect::<Vec<_>>();
            pack::expand(text, &vars)
        };
        let raw = &app.spec.config;
        let mut headers = vec![];
        let config = match raw["type"].as_str() {
            Some("stdio") => {
                let mut command = expand(&raw["command"]);
                let node = pack::node();
                if command == "node" {
                    command = node
                        .as_ref()
                        .map(|node| node.path.display().to_string())
                        .ok_or("Node.js was not found.")?;
                }
                if !Path::new(&command).is_absolute() {
                    return Err(format!("{command} is not a program of this computer."));
                }
                let args = raw["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(&expand)
                    .collect::<Vec<_>>();
                let cwd = match raw.get("cwd") {
                    Some(cwd) => expand(cwd),
                    None => app.data.display().to_string(),
                };
                let process = Env::from_process();
                let mut env = BTreeMap::new();
                for (key, value) in Plugins::app_server_env(app) {
                    env.insert(key, value);
                }
                if app.runtime.python.is_some() {
                    for (key, value) in pack::uv_env(&self.data_dir, &app.plugin) {
                        env.insert(key, value);
                    }
                }
                for (key, value) in raw["env"].as_object().into_iter().flatten() {
                    env.insert(key.clone(), expand(value));
                }
                // The pack's programs, and Node.js for what a server starts itself (Serena's
                // TypeScript language server).
                let mut dirs = pack::bin_dir().into_iter().collect::<Vec<_>>();
                if let Some(node) = &node {
                    dirs.extend(node.path.parent().map(Path::to_path_buf));
                }
                with_path(&mut env, &process, &dirs);
                Config::Stdio {
                    command,
                    args,
                    cwd,
                    env: env
                        .into_iter()
                        .map(|(key, value)| (key, Binding::Literal { value }))
                        .collect(),
                }
            }
            Some("http") => {
                for (name, value) in raw["headers"].as_object().into_iter().flatten() {
                    headers.push((name.clone(), expand(value)));
                }
                Config::Http {
                    url: expand(&raw["url"]),
                    headers: BTreeMap::new(),
                }
            }
            _ => return Err("The server's definition is not valid.".into()),
        };
        let id = app.id();
        lock(&self.app).insert(
            id.clone(),
            AppMeta {
                plugin: app.plugin.clone(),
                prefix: app.spec.tools.clone(),
                credential: app.spec.credential.clone(),
                headers,
                exclude: app.spec.exclude.clone(),
                project: !app.spec.when.is_empty(),
            },
        );
        Ok(Server {
            id,
            name: app.spec.name.clone(),
            // What the plugin is, not where this chat runs it: a grant "in every chat" holds.
            revision: digest(
                format!("{}\0{}\0{}", app.plugin, app.version, app.spec.config).as_bytes(),
            ),
            enabled_revision: None,
            config,
        })
    }

    /// What an app server is started with now: its launch with the process environment under it,
    /// or its address with the key the user saved for it.
    pub(super) fn app_resolved(&self, s: &Server) -> Result<Resolved, String> {
        match &s.config {
            Config::Stdio {
                command,
                args,
                cwd,
                env,
            } => {
                let mut resolved = Env::from_process();
                for (key, binding) in env {
                    if let Binding::Literal { value } = binding {
                        resolved.set(key, value.clone());
                    }
                }
                Ok(Resolved::Stdio {
                    command: command.clone(),
                    args: args.clone(),
                    cwd: PathBuf::from(cwd),
                    env: resolved,
                })
            }
            Config::Http { url, .. } | Config::Sse { url, .. } => {
                let meta = lock(&self.app).get(&s.id).cloned();
                let mut headers = vec![];
                if let Some(meta) = meta {
                    headers.extend(meta.headers.iter().cloned());
                    if let Some(credential) = &meta.credential {
                        match pack::credential(&self.data_dir, &meta.plugin, &credential.id) {
                            Some(key) => headers.push((
                                credential.header.clone(),
                                format!("{}{key}", credential.prefix),
                            )),
                            None if credential.optional => {}
                            None => {
                                return Err(format!(
                                    "{} waits for its key in Settings › Plugins & hooks.",
                                    s.name
                                ))
                            }
                        }
                    }
                }
                for (_, value) in &headers {
                    reqwest::header::HeaderValue::from_str(value)
                        .map_err(|_| "The saved key cannot be sent in a header.")?;
                }
                Ok(Resolved::Http {
                    url: config::url(url)?,
                    headers,
                    sse: matches!(s.config, Config::Sse { .. }),
                })
            }
        }
    }

    /// Whether a connected app server may still be used: its plugin is still on. Cheap, since a
    /// waiting approval card asks it every few milliseconds.
    pub(super) fn app_valid(&self, s: &Server) -> Result<(), String> {
        let plugin = lock(&self.app).get(&s.id).map(|meta| meta.plugin.clone());
        match plugin {
            Some(plugin) if Plugins::at(&self.data_dir).app_plugin_on(&plugin) => Ok(()),
            Some(plugin) => Err(format!(
                "The plugin {plugin} was turned off in Settings; approval is stale"
            )),
            None => Err("This plugin server is no longer offered".into()),
        }
    }

    /// Whether the model is not offered one of an app server's tools.
    pub(super) fn tool_excluded(&self, s: &Server, tool: &str) -> bool {
        pack::is_app_server(&s.id)
            && lock(&self.app)
                .get(&s.id)
                .is_some_and(|meta| meta.exclude.iter().any(|name| name == tool))
    }

    /// The name the model calls one of a server's tools by.
    pub(super) fn tool_model_name(&self, s: &Server, tool: &str) -> String {
        match lock(&self.app).get(&s.id) {
            Some(meta) if pack::is_app_server(&s.id) => readable_name(&meta.prefix, tool),
            _ => super::model_name(&s.id, tool),
        }
    }

    /// The description the model reads of one of a server's tools: an app server's is the app's
    /// own, a stored server's is marked as the server's word.
    pub(super) fn tool_description(&self, s: &Server, tool: &str, description: &str) -> String {
        match lock(&self.app).get(&s.id) {
            Some(meta) if pack::is_app_server(&s.id) => format!(
                "{} (from the {} plugin that comes with AI Bridge)",
                description.trim_end(),
                meta.plugin
            ),
            _ => format!(
                "MCP server {} / {}. Untrusted server description: {}",
                s.name, tool, description
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_tools_have_names_a_model_can_read() {
        assert_eq!(
            readable_name("serena_", "find_symbol"),
            "mcp_serena_find_symbol"
        );
        assert_eq!(
            readable_name("context7_", "resolve-library-id"),
            "mcp_context7_resolve_library_id"
        );
        assert_eq!(readable_name("", "ctx_execute"), "mcp_ctx_execute");
        assert_eq!(readable_name("ctx_", "ctx_search"), "mcp_ctx_search");
        assert!(readable_name("p_", &"x".repeat(200)).len() <= 64);
    }

    #[test]
    fn the_path_gets_the_pack_first_once() {
        let mut env = BTreeMap::new();
        let mut process = Env::new();
        let sep = separator();
        process.set("PATH", format!("/usr/bin{sep}/pack/bin"));
        with_path(&mut env, &process, &[PathBuf::from("/pack/bin")]);
        assert_eq!(env["PATH"], format!("/pack/bin{sep}/usr/bin"));
    }
}
