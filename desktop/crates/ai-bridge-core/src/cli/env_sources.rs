//! The environment an MCP server is spawned with, and the map its `${VAR}` placeholders resolve
//! against.
//!
//! Ports `backend/src/core/features/env-sources.ts` and its tests. The `claude` CLI expands a
//! placeholder against its own process environment, into which it has already injected the `env`
//! blocks it reads from disk. Our process is a separate one, so none of that reaches our
//! environment: without reading those files ourselves, a placeholder that resolves in the
//! terminal resolves to nothing in the panel (#364).
//!
//! We deliberately read more files than the CLI does. Measured against CLI 2.1.170, the CLI
//! expands against the user scope only: the `env` of a project's `.claude/settings.json` is
//! injected into the spawned server's environment yet is NOT visible to `${VAR}` expansion in the
//! same run, so a project that keeps its secret in project scope cannot reference it from
//! `.mcp.json`. That split is treated here as a CLI defect rather than a contract to mirror,
//! because the report in #364 puts its value in exactly the place the CLI skips. The same
//! reasoning covers the files below that the CLI ignores entirely: reading a value a user wrote is
//! harmless, silently ignoring it is not.
//!
//! One map serves both purposes. Expansion source and spawned-server environment are the same
//! object, so the two can never disagree about what `FOO` means.
//!
//! Where Node read `process.env` (with `CLAUDE_CONFIG_DIR` projected onto it) and `homedir()`, the
//! caller passes them in [`EnvSourceContext`]: there is no process-wide slot to project onto.

use super::env::Env;
use crate::settings::claude::read_json_file_safe;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// What the Node module read from the process.
#[derive(Debug, Clone, Copy)]
pub struct EnvSourceContext<'a> {
    /// `process.env`: the lowest layer.
    pub process_env: &'a Env,
    /// The `CLAUDE_CONFIG_DIR` in effect for this request (the settings override, else the one
    /// inherited at startup); `None` when neither is set, and the CLI then uses `~/.claude` and
    /// `~/.claude.json`.
    pub claude_config_dir: Option<&'a Path>,
    /// `homedir()`
    pub home: &'a Path,
}

impl EnvSourceContext<'_> {
    /// `getClaudeConfigDir()`: the config area. `CLAUDE_CONFIG_DIR`, else `~/.claude`.
    fn config_dir(&self) -> PathBuf {
        self.claude_config_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.home.join(".claude"))
    }

    /// Where `~/.claude.json` lives. `CLAUDE_CONFIG_DIR` relocates the whole config area, so the
    /// file sits directly inside it rather than beside a home dir that is no longer in play: the
    /// same resolution `mcp-manager` uses for the config it writes, so both agree on which file
    /// is "the" global config.
    fn json_base(&self) -> PathBuf {
        self.claude_config_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.home.to_path_buf())
    }

    fn user_claude_json_path(&self) -> PathBuf {
        self.json_base().join(".claude.json")
    }

    /// User-scope files that may carry an `env` block, lowest precedence first.
    ///
    /// `settings.json` and `settings.local.json` come last because they are the files a user
    /// edits to set settings on purpose; the `.claude.json` / `.mcp.json` family is written by
    /// tooling, and an `env` placed there is read only so that it is not silently dropped.
    ///
    /// With `CLAUDE_CONFIG_DIR` set, the first two entries resolve to the same file; duplicates
    /// are removed so a value is not merged twice under one precedence.
    fn user_scope_env_files(&self) -> Vec<PathBuf> {
        let config_dir = self.config_dir();
        let json_base = self.json_base();
        dedupe(vec![
            json_base.join(".claude.json"),
            config_dir.join(".claude.json"),
            config_dir.join("claude.json"),
            json_base.join(".mcp.json"),
            config_dir.join(".mcp.json"),
            config_dir.join("mcp.json"),
            config_dir.join("settings.json"),
            config_dir.join("settings.local.json"),
        ])
    }
}

/// Project-scope files, mirroring the user-scope list one-for-one so that a value can be placed in
/// the same shape of file at either level.
fn project_scope_env_files(project_path: &Path) -> Vec<PathBuf> {
    let claude_dir = project_path.join(".claude");
    dedupe(vec![
        project_path.join(".claude.json"),
        claude_dir.join(".claude.json"),
        claude_dir.join("claude.json"),
        project_path.join(".mcp.json"),
        claude_dir.join(".mcp.json"),
        claude_dir.join("mcp.json"),
        claude_dir.join("settings.json"),
        claude_dir.join("settings.local.json"),
    ])
}

fn dedupe<T: PartialEq>(items: Vec<T>) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(items.len());
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// Pull the `env` block out of a parsed config file.
///
/// Only string values are taken. A number or object under `env` cannot be handed to a child
/// process as it is, and coercing it would invent a value the user never wrote, so it is skipped
/// rather than stringified.
fn read_env_block(json: &Map<String, Value>) -> Vec<(String, String)> {
    json.get("env")
        .and_then(Value::as_object)
        .map(|env| {
            env.iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// The `env` of `projects[<projectPath>]` inside `~/.claude.json`.
///
/// This entry is a home-dir file holding project-specific state (it is where `claude mcp add
/// --scope local` puts a server), so it belongs to the project group despite its location, and
/// sits below the project's own files because a file the user edits by hand outranks one tooling
/// maintains.
///
/// The CLI keys this map by the resolved path, so a project reached through a symlink (`/tmp` ->
/// `/private/tmp` on macOS) is stored under a name that does not match the path we were handed.
/// Both spellings are tried.
fn read_project_entry_env(
    claude_json: &Map<String, Value>,
    project_path: &str,
) -> Vec<(String, String)> {
    let Some(projects) = claude_json.get("projects").and_then(Value::as_object) else {
        return Vec::new();
    };
    for key in dedupe(vec![
        project_path.to_owned(),
        resolve_real_path(project_path),
    ]) {
        if let Some(entry) = projects.get(&key).and_then(Value::as_object) {
            return read_env_block(entry);
        }
    }
    Vec::new()
}

/// The path with symlinks resolved, or the path itself when it cannot be resolved.
fn resolve_real_path(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(real) => simplify_verbatim(&real).to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    }
}

/// `canonicalize` on Windows answers `\\?\C:\dir`; `realpathSync` answers `C:\dir`, which is the
/// spelling the CLI stores.
fn simplify_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        let drive = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\';
        if drive {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

async fn read_env_of(file: &Path) -> Vec<(String, String)> {
    read_env_block(&read_json_file_safe(file).await)
}

/// Build the environment for an MCP server, merging every layer that may define one, lowest
/// precedence first.
///
/// Ordering, from weakest to strongest:
///
/// 1. the process environment
/// 2. the user-scope files, in `user_scope_env_files` order
/// 3. `projects[<projectPath>].env` in the global `.claude.json`
/// 4. the project-scope files, in `project_scope_env_files` order
///
/// Without a `project_path` only the first two apply, which is the correct answer for a server
/// that has no project to be read from rather than a degraded one. A missing file changes nothing.
pub async fn build_mcp_env_source(ctx: &EnvSourceContext<'_>, project_path: Option<&str>) -> Env {
    let mut merged = ctx.process_env.clone();

    for file in ctx.user_scope_env_files() {
        for (key, value) in read_env_of(&file).await {
            merged.set(key, value);
        }
    }

    if let Some(project_path) = project_path.filter(|p| !p.is_empty()) {
        let global_config = read_json_file_safe(&ctx.user_claude_json_path()).await;
        for (key, value) in read_project_entry_env(&global_config, project_path) {
            merged.set(key, value);
        }
        for file in project_scope_env_files(Path::new(project_path)) {
            for (key, value) in read_env_of(&file).await {
                merged.set(key, value);
            }
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    // These tests drive the real file system rather than a mock: the whole point of the module is
    // which paths it looks at, and a mocked read would assert our own idea of those paths instead
    // of the ones that get opened. A temp directory stands in for the home scope (as
    // CLAUDE_CONFIG_DIR) so no test ever reads or writes the developer's actual `~/.claude`.

    struct Fixture {
        _root: tempfile::TempDir,
        config_dir: PathBuf,
        project_dir: PathBuf,
        project_claude_dir: PathBuf,
        process_env: Env,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let config_dir = root.path().join("config");
            let project_dir = root.path().join("project");
            let project_claude_dir = project_dir.join(".claude");
            fs::create_dir_all(&config_dir).unwrap();
            fs::create_dir_all(&project_claude_dir).unwrap();
            Self {
                _root: root,
                config_dir,
                project_dir,
                project_claude_dir,
                process_env: Env::new().with("PATH", "/the/process/path"),
            }
        }

        fn write(&self, path: PathBuf, value: Value) {
            fs::write(path, value.to_string()).unwrap();
        }

        async fn build(&self, project: Option<&Path>) -> Env {
            let ctx = EnvSourceContext {
                process_env: &self.process_env,
                claude_config_dir: Some(&self.config_dir),
                home: Path::new("/not/a/real/home"),
            };
            build_mcp_env_source(&ctx, project.and_then(Path::to_str)).await
        }
    }

    #[tokio::test]
    async fn starts_from_the_process_environment() {
        let fixture = Fixture::new();
        let env = fixture.build(None).await;
        assert_eq!(env.get("PATH"), Some("/the/process/path"));
    }

    #[tokio::test]
    async fn lets_a_user_scope_settings_json_override_the_process_environment() {
        let mut fixture = Fixture::new();
        fixture
            .process_env
            .set("AI_BRIDGE_TEST_ONE", "from-process");
        fixture.write(
            fixture.config_dir.join("settings.json"),
            json!({ "env": { "AI_BRIDGE_TEST_ONE": "from-settings" } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("AI_BRIDGE_TEST_ONE"), Some("from-settings"));
    }

    #[tokio::test]
    async fn orders_the_user_scope_claude_json_then_settings_json_then_settings_local_json() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.config_dir.join(".claude.json"),
            json!({ "env": { "A": "claude-json", "B": "claude-json", "C": "claude-json" } }),
        );
        fixture.write(
            fixture.config_dir.join("settings.json"),
            json!({ "env": { "B": "settings", "C": "settings" } }),
        );
        fixture.write(
            fixture.config_dir.join("settings.local.json"),
            json!({ "env": { "C": "settings-local" } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("A"), Some("claude-json"));
        assert_eq!(env.get("B"), Some("settings"));
        assert_eq!(env.get("C"), Some("settings-local"));
    }

    #[tokio::test]
    async fn reads_the_mcp_json_family_in_the_user_scope_too() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.config_dir.join("mcp.json"),
            json!({ "env": { "FROM_MCP_JSON": "yes" } }),
        );
        fixture.write(
            fixture.config_dir.join(".mcp.json"),
            json!({ "env": { "FROM_DOT_MCP_JSON": "yes" } }),
        );
        fixture.write(
            fixture.config_dir.join("claude.json"),
            json!({ "env": { "FROM_CLAUDE_JSON": "yes" } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("FROM_MCP_JSON"), Some("yes"));
        assert_eq!(env.get("FROM_DOT_MCP_JSON"), Some("yes"));
        assert_eq!(env.get("FROM_CLAUDE_JSON"), Some("yes"));
    }

    #[tokio::test]
    async fn lets_every_project_scope_file_outrank_the_user_scope() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.config_dir.join("settings.local.json"),
            json!({ "env": { "P1": "user", "P2": "user", "P3": "user", "P4": "user", "P5": "user", "P6": "user" } }),
        );
        fixture.write(
            fixture.project_dir.join(".claude.json"),
            json!({ "env": { "P1": "project" } }),
        );
        fixture.write(
            fixture.project_claude_dir.join(".claude.json"),
            json!({ "env": { "P2": "project" } }),
        );
        fixture.write(
            fixture.project_claude_dir.join("claude.json"),
            json!({ "env": { "P3": "project" } }),
        );
        fixture.write(
            fixture.project_dir.join(".mcp.json"),
            json!({ "env": { "P4": "project" } }),
        );
        fixture.write(
            fixture.project_claude_dir.join("mcp.json"),
            json!({ "env": { "P5": "project" } }),
        );
        fixture.write(
            fixture.project_claude_dir.join("settings.json"),
            json!({ "env": { "P6": "project" } }),
        );

        let env = fixture.build(Some(&fixture.project_dir)).await;
        for key in ["P1", "P2", "P3", "P4", "P5", "P6"] {
            assert_eq!(
                env.get(key),
                Some("project"),
                "{key} should come from the project scope"
            );
        }
    }

    #[tokio::test]
    async fn orders_the_project_scope_settings_json_then_settings_local_json() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.project_claude_dir.join("settings.json"),
            json!({ "env": { "X": "settings", "Y": "settings" } }),
        );
        fixture.write(
            fixture.project_claude_dir.join("settings.local.json"),
            json!({ "env": { "Y": "settings-local" } }),
        );
        let env = fixture.build(Some(&fixture.project_dir)).await;
        assert_eq!(env.get("X"), Some("settings"));
        assert_eq!(env.get("Y"), Some("settings-local"));
    }

    #[tokio::test]
    async fn reads_projects_entry_env_from_the_global_config_below_the_project_files() {
        let fixture = Fixture::new();
        let key = fixture.project_dir.to_string_lossy().into_owned();
        fixture.write(
            fixture.config_dir.join(".claude.json"),
            json!({
                "env": { "FROM_GLOBAL": "global" },
                "projects": { key: { "env": { "FROM_ENTRY": "entry", "SHARED": "entry" } } }
            }),
        );
        fixture.write(
            fixture.project_claude_dir.join("settings.json"),
            json!({ "env": { "SHARED": "project-file" } }),
        );
        let env = fixture.build(Some(&fixture.project_dir)).await;
        assert_eq!(env.get("FROM_ENTRY"), Some("entry"));
        assert_eq!(env.get("SHARED"), Some("project-file"));
        // The entry outranks the plain global env of the same file.
        assert_eq!(env.get("FROM_GLOBAL"), Some("global"));
    }

    #[tokio::test]
    async fn lets_projects_entry_env_outrank_the_user_scope() {
        let fixture = Fixture::new();
        let key = fixture.project_dir.to_string_lossy().into_owned();
        fixture.write(
            fixture.config_dir.join("settings.local.json"),
            json!({ "env": { "SCOPED": "user" } }),
        );
        fixture.write(
            fixture.config_dir.join(".claude.json"),
            json!({ "projects": { key: { "env": { "SCOPED": "entry" } } } }),
        );
        let env = fixture.build(Some(&fixture.project_dir)).await;
        assert_eq!(env.get("SCOPED"), Some("entry"));
    }

    #[tokio::test]
    async fn finds_the_projects_entry_under_the_resolved_path_too() {
        let fixture = Fixture::new();
        // The project is addressed through a path with a `..` detour: canonicalizing it yields
        // the name the CLI stored.
        let detour = fixture
            .project_dir
            .join("..")
            .join("project")
            .to_string_lossy()
            .into_owned();
        let stored = resolve_real_path(&detour);
        fixture.write(
            fixture.config_dir.join(".claude.json"),
            json!({ "projects": { stored: { "env": { "VIA_REAL_PATH": "yes" } } } }),
        );
        let ctx = EnvSourceContext {
            process_env: &fixture.process_env,
            claude_config_dir: Some(&fixture.config_dir),
            home: Path::new("/not/a/real/home"),
        };
        let env = build_mcp_env_source(&ctx, Some(&detour)).await;
        assert_eq!(env.get("VIA_REAL_PATH"), Some("yes"));
    }

    #[tokio::test]
    async fn ignores_the_project_layers_entirely_without_a_project_path() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.project_claude_dir.join("settings.json"),
            json!({ "env": { "ONLY_IN_PROJECT": "yes" } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("ONLY_IN_PROJECT"), None);
    }

    #[tokio::test]
    async fn skips_a_missing_file_malformed_json_and_a_non_object_env() {
        let fixture = Fixture::new();
        fs::write(fixture.config_dir.join("settings.json"), "{ not json").unwrap();
        fixture.write(
            fixture.config_dir.join("settings.local.json"),
            json!({ "env": "not-an-object" }),
        );
        fixture.write(
            fixture.config_dir.join("mcp.json"),
            json!({ "env": { "SURVIVES": "yes" } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("SURVIVES"), Some("yes"));
    }

    #[tokio::test]
    async fn skips_non_string_values_rather_than_coercing_them() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.config_dir.join("settings.json"),
            json!({ "env": { "STR": "kept", "NUM": 1, "OBJ": { "a": 1 }, "NUL": null, "ARR": ["x"] } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("STR"), Some("kept"));
        for skipped in ["NUM", "OBJ", "NUL", "ARR"] {
            assert_eq!(env.get(skipped), None, "{skipped}");
        }
    }

    #[test]
    fn a_config_dir_makes_the_two_claude_json_spellings_one_file() {
        // $CLAUDE_CONFIG_DIR/.claude.json is both "~/.claude.json" and "~/.claude/.claude.json";
        // one file must not be applied at two ranks.
        let env = Env::new();
        let config = Path::new("/cfg");
        let ctx = EnvSourceContext {
            process_env: &env,
            claude_config_dir: Some(config),
            home: Path::new("/home/me"),
        };
        let files = ctx.user_scope_env_files();
        let claude_json = config.join(".claude.json");
        assert_eq!(files.iter().filter(|f| **f == claude_json).count(), 1);
        assert_eq!(files.len(), 6);

        // Without it they are two files: ~/.claude.json and ~/.claude/.claude.json.
        let ctx = EnvSourceContext {
            process_env: &env,
            claude_config_dir: None,
            home: Path::new("/home/me"),
        };
        let files = ctx.user_scope_env_files();
        assert!(files.contains(&Path::new("/home/me").join(".claude.json")));
        assert!(files.contains(&Path::new("/home/me").join(".claude").join(".claude.json")));
        assert_eq!(files.len(), 8);
    }

    #[tokio::test]
    async fn merges_a_duplicate_path_only_once_under_a_config_dir() {
        let fixture = Fixture::new();
        fixture.write(
            fixture.config_dir.join(".claude.json"),
            json!({ "env": { "ONCE": "claude-json" } }),
        );
        fixture.write(
            fixture.config_dir.join("settings.json"),
            json!({ "env": { "ONCE": "settings" } }),
        );
        let env = fixture.build(None).await;
        assert_eq!(env.get("ONCE"), Some("settings"));
    }

    #[test]
    fn a_verbatim_drive_prefix_is_removed_but_a_unc_path_is_kept() {
        assert_eq!(
            simplify_verbatim(Path::new(r"\\?\C:\work\app")),
            PathBuf::from(r"C:\work\app")
        );
        assert_eq!(
            simplify_verbatim(Path::new(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\?\UNC\server\share")
        );
    }
}
