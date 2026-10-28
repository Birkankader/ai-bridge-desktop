//! Reading MCP server configuration out of the files that define it.
//!
//! Ports `backend/src/core/features/mcp-config-files.ts` and its tests. Kept as one module because
//! "where does MCP configuration live" is a single decision: `CLAUDE_CONFIG_DIR` overriding the
//! home directory, local scope hiding under `projects[cwd]`, project scope in the workspace's own
//! `.mcp.json`. Two copies of that would drift.
//!
//! Node read `process.env.CLAUDE_CONFIG_DIR`, which the dispatcher projected from the request's
//! settings onto the process; here the directory the request's [`crate::cli::CliContext`] resolved
//! is passed in ([`ClaudeConfig`]), so two windows with different config directories cannot race.

use super::types::JsonObject;
use crate::settings::atomic_json::{self, JsonUpdate, Mutated};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Where the user-level Claude config file lives for one request.
#[derive(Debug, Clone)]
pub struct ClaudeConfig {
    /// `CLAUDE_CONFIG_DIR` as the CLI will see it; `None` = unset (the CLI then keeps its global
    /// config in `~/.claude.json`).
    config_dir: Option<PathBuf>,
    home: PathBuf,
}

impl ClaudeConfig {
    pub fn new(config_dir: Option<&Path>, home: &Path) -> Self {
        Self {
            config_dir: config_dir
                .filter(|dir| !dir.as_os_str().is_empty())
                .map(Path::to_path_buf),
            home: home.to_path_buf(),
        }
    }

    /// `claudeJsonPath()`: the file that stores `mcpServers`, `projects` and `disabledMcpServers`.
    pub fn claude_json_path(&self) -> PathBuf {
        self.config_dir
            .as_deref()
            .unwrap_or(&self.home)
            .join(".claude.json")
    }

    /// `claudeJsonDisplayPath()`: the form shown next to the user/local scope groups in the UI.
    /// `~/.claude.json` normally, or the absolute `<CLAUDE_CONFIG_DIR>/.claude.json` when that
    /// directory overrides the home directory, so the displayed path always matches where
    /// `claude mcp add` writes.
    pub fn claude_json_display_path(&self) -> String {
        match &self.config_dir {
            Some(dir) => display(&dir.join(".claude.json")),
            None => "~/.claude.json".to_owned(),
        }
    }

    /// `readClaudeJson()`: the parsed file, or an empty object when it is absent, unreadable, not
    /// JSON or not an object. A reader may be that lenient; a writer ([`Self::update_claude_json`])
    /// may not.
    pub async fn read_claude_json(&self) -> JsonObject {
        match read_json(&self.claude_json_path()).await {
            Some(Value::Object(map)) => map,
            _ => JsonObject::new(),
        }
    }

    /// `updateClaudeJson(mutate)`: change `~/.claude.json` in place.
    ///
    /// Read-modify-write rather than a plain write, because that file holds far more than
    /// whatever the caller came to change: every project the user has opened, their history, their
    /// MCP config. The read and the write are one step here: atomic, serialized per path, and
    /// refused outright on a file that exists but cannot be parsed (issue #386).
    pub async fn update_claude_json(
        &self,
        mutate: impl FnOnce(JsonObject) -> Mutated,
    ) -> JsonUpdate {
        atomic_json::update_json_file(&self.claude_json_path(), mutate).await
    }

    /// `collectMcpServerConfigs(cwd)`: every MCP server the user has configured anywhere, plus the
    /// workspace's own `.mcp.json`.
    ///
    /// Deliberately not narrowed to the entry that matches `cwd`. The CLI decides which
    /// `projects[...]` entry a directory belongs to by its own rule, and that rule is not the
    /// literal path: a git worktree is filed under the main checkout's path, and a subdirectory is
    /// filed under the project root. Matching on the literal `cwd` therefore finds nothing in
    /// exactly the cases where a caller most needs an answer, and finding nothing here is silent.
    /// Reproducing the CLI's resolution would be guesswork against an undocumented rule, so this
    /// returns the superset. That is sound for the question being asked ("what could a CLI have
    /// started"), not "which entry wins": callers that act on the answer match a container against
    /// a configuration AND against the window it appeared in.
    ///
    /// Names are not returned and duplicates are not resolved, for the same reason.
    pub async fn collect_mcp_server_configs(&self, cwd: Option<&str>) -> Vec<Value> {
        let user_data = self.read_claude_json().await;
        let mut configs = configs_in(&user_data);
        if let Some(Value::Object(projects)) = user_data.get("projects") {
            for entry in projects.values() {
                configs.extend(configs_in_value(entry));
            }
        }
        if let Some(cwd) = cwd.filter(|cwd| !cwd.is_empty()) {
            if let Some(project) = read_project_mcp_json(cwd).await {
                configs.extend(configs_in_value(&project));
            }
        }
        configs
    }
}

/// `join(...)` as Node prints it: the platform separator throughout.
fn display(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text
    }
}

async fn read_json(path: &Path) -> Option<Value> {
    let text = atomic_json::read_text_lossy(path).await.ok()?;
    serde_json::from_str(&text).ok()
}

/// `readProjectMcpJson(cwd)`: `{cwd}/.mcp.json` (project-scope server configs), `None` when it is
/// absent or invalid: config enrichment is best-effort.
pub async fn read_project_mcp_json(cwd: &str) -> Option<Value> {
    read_json(&Path::new(cwd).join(".mcp.json")).await
}

/// `extractProjectEntry(data, cwd)`: the per-project entry (`projects[cwd]`) of `~/.claude.json`,
/// where local-scope servers live under its `mcpServers`.
pub fn extract_project_entry<'a>(data: &'a Value, cwd: &str) -> Option<&'a Value> {
    data.get("projects")?.as_object()?.get(cwd)
}

/// `extractServerConfig(data, name)`: one server's raw config out of an `mcpServers` map, verbatim
/// (no key renaming) per the original-data-preservation rule.
pub fn extract_server_config<'a>(data: &'a Value, name: &str) -> Option<&'a JsonObject> {
    data.get("mcpServers")?.as_object()?.get(name)?.as_object()
}

fn configs_in(data: &JsonObject) -> Vec<Value> {
    match data.get("mcpServers") {
        Some(Value::Object(servers)) => servers
            .values()
            .filter(|config| config.is_object())
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

fn configs_in_value(data: &Value) -> Vec<Value> {
    data.as_object().map(configs_in).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Real files under temp directories, not mocks: what is pinned down here is which files get
    /// read and how their contents are combined.
    struct Rig {
        _dir: tempfile::TempDir,
        config_dir: PathBuf,
        workspace: PathBuf,
        config: ClaudeConfig,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let config_dir = dir.path().join("cfg");
            let workspace = dir.path().join("ws");
            std::fs::create_dir_all(&config_dir).unwrap();
            std::fs::create_dir_all(&workspace).unwrap();
            let config = ClaudeConfig::new(Some(&config_dir), &dir.path().join("home"));
            Self {
                _dir: dir,
                config_dir,
                workspace,
                config,
            }
        }

        fn write_claude_json(&self, data: Value) {
            std::fs::write(self.config_dir.join(".claude.json"), data.to_string()).unwrap();
        }

        fn write_project_mcp_json(&self, data: Value) {
            std::fs::write(self.workspace.join(".mcp.json"), data.to_string()).unwrap();
        }

        async fn collect(&self) -> Vec<Value> {
            self.config
                .collect_mcp_server_configs(Some(&self.workspace.to_string_lossy()))
                .await
        }
    }

    #[tokio::test]
    async fn returns_user_scope_servers() {
        let rig = Rig::new();
        rig.write_claude_json(
            json!({ "mcpServers": { "a": { "command": "npx", "args": ["a"] } } }),
        );
        assert_eq!(
            rig.collect().await,
            vec![json!({ "command": "npx", "args": ["a"] })]
        );
    }

    #[tokio::test]
    async fn returns_the_workspace_mcp_json_servers() {
        let rig = Rig::new();
        rig.write_claude_json(json!({}));
        rig.write_project_mcp_json(
            json!({ "mcpServers": { "p": { "command": "docker", "args": ["run", "img"] } } }),
        );
        assert_eq!(
            rig.collect().await,
            vec![json!({ "command": "docker", "args": ["run", "img"] })]
        );
    }

    #[tokio::test]
    async fn returns_project_entry_servers_filed_under_a_path_that_is_not_the_given_cwd() {
        // The regression this exists for. The CLI files a git worktree's local-scope servers
        // under the MAIN checkout's path, so looking up `projects[cwd]` finds nothing while a CLI
        // started in that worktree happily starts those servers.
        let rig = Rig::new();
        rig.write_claude_json(json!({
            "projects": {
                "/some/other/checkout": { "mcpServers": { "d": { "command": "docker", "args": ["run", "img"] } } }
            }
        }));
        let found = rig
            .config
            .collect_mcp_server_configs(Some("/a/completely/unrelated/worktree"))
            .await;
        assert_eq!(
            found,
            vec![json!({ "command": "docker", "args": ["run", "img"] })]
        );
    }

    #[tokio::test]
    async fn combines_every_source_rather_than_letting_one_scope_win() {
        let rig = Rig::new();
        rig.write_claude_json(json!({
            "mcpServers": { "u": { "command": "user-cmd" } },
            "projects": { "/elsewhere": { "mcpServers": { "l": { "command": "local-cmd" } } } }
        }));
        rig.write_project_mcp_json(json!({ "mcpServers": { "p": { "command": "project-cmd" } } }));
        let mut commands: Vec<String> = rig
            .collect()
            .await
            .iter()
            .map(|c| c["command"].as_str().unwrap().to_owned())
            .collect();
        commands.sort();
        assert_eq!(commands, ["local-cmd", "project-cmd", "user-cmd"]);
    }

    #[tokio::test]
    async fn returns_nothing_when_no_configuration_exists_so_callers_stay_inert() {
        let rig = Rig::new();
        assert!(rig.collect().await.is_empty());
    }

    #[tokio::test]
    async fn survives_a_malformed_claude_json_instead_of_throwing_at_the_spawn_path() {
        let rig = Rig::new();
        std::fs::write(rig.config_dir.join(".claude.json"), "{ not json").unwrap();
        assert!(rig.collect().await.is_empty());
    }

    #[tokio::test]
    async fn ignores_project_entries_whose_mcp_servers_is_missing_or_not_an_object() {
        let rig = Rig::new();
        rig.write_claude_json(json!({ "projects": { "/a": {}, "/b": { "mcpServers": "nope" } } }));
        assert!(rig.collect().await.is_empty());
    }

    #[tokio::test]
    async fn works_with_no_workspace_at_all() {
        let rig = Rig::new();
        rig.write_claude_json(json!({ "mcpServers": { "a": { "command": "npx" } } }));
        assert_eq!(
            rig.config.collect_mcp_server_configs(None).await,
            vec![json!({ "command": "npx" })]
        );
    }

    #[tokio::test]
    async fn does_not_read_a_mcp_json_outside_the_given_workspace() {
        let rig = Rig::new();
        rig.write_claude_json(json!({}));
        let other = rig._dir.path().join("other");
        std::fs::create_dir_all(other.join("sub")).unwrap();
        std::fs::write(
            other.join(".mcp.json"),
            json!({ "mcpServers": { "x": { "command": "nope" } } }).to_string(),
        )
        .unwrap();
        assert!(rig.collect().await.is_empty());
    }

    #[test]
    fn the_global_config_is_in_the_config_dir_when_one_is_set_and_in_home_otherwise() {
        let home = Path::new("/home/u");
        let set = ClaudeConfig::new(Some(Path::new("/cfg")), home);
        assert_eq!(
            set.claude_json_path(),
            Path::new("/cfg").join(".claude.json")
        );
        let unset = ClaudeConfig::new(None, home);
        assert_eq!(unset.claude_json_path(), home.join(".claude.json"));
        // An empty value is as good as none: the CLI would not use "" as a directory either.
        let empty = ClaudeConfig::new(Some(Path::new("")), home);
        assert_eq!(empty.claude_json_path(), home.join(".claude.json"));
    }

    #[test]
    fn the_display_path_names_the_override_or_the_home_shorthand() {
        let home = Path::new("/home/u");
        assert_eq!(
            ClaudeConfig::new(None, home).claude_json_display_path(),
            "~/.claude.json"
        );
        let shown = ClaudeConfig::new(Some(Path::new("/cfg")), home).claude_json_display_path();
        assert!(shown.ends_with(".claude.json") && shown.contains("cfg"));
        assert!(!shown.starts_with('~'));
    }

    #[test]
    fn a_server_config_is_extracted_verbatim_including_headers_and_env() {
        // `claude mcp get` drops headers/env (and omits config entirely for non-connected
        // servers): the settings file is the source of truth, so Edit must not lose them.
        let data = json!({ "mcpServers": { "srv": { "type": "http", "url": "u", "headers": { "X-Test": "1" } } } });
        assert_eq!(
            extract_server_config(&data, "srv").map(|c| Value::Object(c.clone())),
            Some(json!({ "type": "http", "url": "u", "headers": { "X-Test": "1" } }))
        );
        let stdio = json!({ "mcpServers": { "srv": { "command": "npx", "args": ["x"], "env": { "API_KEY": "secret" } } } });
        assert_eq!(
            extract_server_config(&stdio, "srv").map(|c| Value::Object(c.clone())),
            Some(json!({ "command": "npx", "args": ["x"], "env": { "API_KEY": "secret" } }))
        );
    }

    #[test]
    fn extraction_gives_none_when_the_server_is_absent_or_the_shape_is_malformed() {
        assert_eq!(
            extract_server_config(&json!({ "mcpServers": {} }), "srv"),
            None
        );
        assert_eq!(extract_server_config(&json!({}), "srv"), None);
        assert_eq!(extract_server_config(&Value::Null, "srv"), None);
        assert_eq!(
            extract_server_config(&json!({ "mcpServers": { "srv": "not-an-object" } }), "srv"),
            None
        );
    }

    #[test]
    fn the_project_entry_is_found_by_its_exact_path() {
        let data = json!({ "projects": { "/p": { "mcpServers": {} } } });
        assert!(extract_project_entry(&data, "/p").is_some());
        assert!(extract_project_entry(&data, "/q").is_none());
        assert!(extract_project_entry(&json!({}), "/p").is_none());
        assert!(extract_project_entry(&Value::Null, "/p").is_none());
    }

    #[tokio::test]
    async fn an_update_keeps_every_other_key_and_refuses_a_file_it_cannot_read() {
        let rig = Rig::new();
        rig.write_claude_json(json!({ "keep": 1, "disabledMcpServers": ["a"] }));
        let result = rig
            .config
            .update_claude_json(|mut data| {
                data.insert("disabledMcpServers".into(), json!(["a", "b"]));
                Ok(Some(data))
            })
            .await;
        assert_eq!(result, JsonUpdate::Ok);
        let saved: Value = serde_json::from_str(
            &std::fs::read_to_string(rig.config_dir.join(".claude.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(saved["keep"], 1);
        assert_eq!(saved["disabledMcpServers"], json!(["a", "b"]));

        std::fs::write(rig.config_dir.join(".claude.json"), "{ not json").unwrap();
        let refused = rig.config.update_claude_json(|data| Ok(Some(data))).await;
        assert!(matches!(refused, JsonUpdate::Error(_)));
        assert_eq!(
            std::fs::read_to_string(rig.config_dir.join(".claude.json")).unwrap(),
            "{ not json"
        );
    }
}
