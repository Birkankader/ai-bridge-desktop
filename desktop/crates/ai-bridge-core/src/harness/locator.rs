//! Finding, and when asked installing, the program behind an ACP harness.
//!
//! Ports `backend/src/core/features/harness-locator.ts` and its tests.
//!
//! A harness is not always a command on PATH. The app may be started with a PATH without the npm
//! global directory, and a user who works on the harness itself runs it from a source checkout
//! (`pnpm dsh`) with nothing installed at all. So the app looks in the places a user can have it, in
//! this order:
//!
//!   1. the location entered in Settings (`harnessPaths`, global settings only): an executable, an
//!      npm install folder, or a deepseek-harness source checkout
//!   2. `AI_BRIDGE_HARNESS_COMMAND`, the environment override
//!   3. the copy the app installed under `~/.ai-bridge/harnesses/<id>`
//!   4. the command on PATH, as a terminal would run it
//!
//! and hands the bridge the command it found (`AI_BRIDGE_HARNESS_COMMAND`), so the bridge never
//! depends on a PATH lookup itself. Nothing here edits the user's PATH or shell profile; the "alias"
//! lives in the app's own settings.
//!
//! # Differences from the Node module
//!
//! * There is no Node backend, so there is no "the node this backend runs on". A harness that is a
//!   node script (dsh) runs on the `node` the augmented PATH finds, as an absolute path when it is
//!   found ([`harness_node`]).
//! * npm is the `npm` the augmented PATH finds; the Node module preferred the `npm-cli.js` that
//!   shipped with its own node.
//! * Programs are started through the shared [`Command`] (Windows `cmd.exe` quoting rules,
//!   `.exe` directly) instead of `execFile` / a joined shell line.

use super::dsh_patch::dsh_provider_patch;
use super::{acp_command, harness_label, npm_package, HarnessSource};
use crate::app_update::{GateSlot, InstallGate, INSTALLING};
use crate::cli::command::{Command, CommandError, CommandOptions};
use crate::cli::locator::which;
use crate::cli::{Env, Platform};
use crate::paths::Paths;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::watch;

/// The override a user (or a test) sets for a harness installed off PATH, as a JSON array
/// (`["C:/tools/opencode.exe","acp"]`).
pub const HARNESS_COMMAND_ENV: &str = "AI_BRIDGE_HARNESS_COMMAND";

/// A harness that was found (`LocatedHarness`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedHarness {
    /// argv that serves the harness over ACP stdio.
    pub command: Vec<String>,
    pub source: HarnessSource,
    /// The executable, script or source folder behind the command.
    pub location: String,
}

/// The outcome of a lookup (`HarnessLookup`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HarnessLookup {
    pub located: Option<LocatedHarness>,
    /// Why the location entered in Settings could not be used (the others were tried).
    pub setting_error: Option<String>,
}

/// `~/.ai-bridge/harnesses/<id>`, where the app installs a harness (`managedHarnessDir`).
pub fn managed_harness_dir(paths: &Paths, harness: &str) -> PathBuf {
    paths.data_dir().join("harnesses").join(harness)
}

/// The `node` a harness script runs on: the one the augmented PATH finds, as an absolute path so it
/// does not depend on the PATH the app was started with later, else plain `node` (`harnessNode`).
pub fn harness_node(env: &Env) -> String {
    which("node", env, Platform::current())
        .map(|found| found.to_string_lossy().into_owned())
        .unwrap_or_else(|| "node".to_owned())
}

fn executable_name(harness: &str) -> &'static str {
    acp_command(harness).first().copied().unwrap_or("")
}

fn acp_args(harness: &str) -> Vec<String> {
    acp_command(harness)
        .iter()
        .skip(1)
        .map(|arg| (*arg).to_owned())
        .collect()
}

fn extension(file: &Path) -> String {
    file.extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

/// A JavaScript file, or an extension-less npm bin that starts with a node shebang.
fn is_node_script(file: &Path) -> bool {
    match extension(file).as_str() {
        ".js" | ".mjs" | ".cjs" => return true,
        "" => {}
        _ => return false,
    }
    use std::io::Read;
    let mut head = Vec::with_capacity(128);
    let read = std::fs::File::open(file).and_then(|f| f.take(128).read_to_end(&mut head));
    if read.is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&head);
    let first_line = text.split('\n').next().unwrap_or("");
    first_line.starts_with("#!") && contains_word(first_line, "node")
}

/// `/\bword\b/`.
fn contains_word(text: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `path.join(base, relative)`: a relative path that may use either separator, joined with the
/// separators of this platform, `.` and `..` resolved (a `bin` entry of a package.json is written
/// with `/` whatever the platform).
fn join_normalized(base: &Path, relative: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn run_file(file: &Path, args: &[String], env: &Env) -> Vec<String> {
    let mut command = Vec::with_capacity(args.len() + 2);
    if is_node_script(file) {
        command.push(harness_node(env));
    }
    command.push(path_text(file));
    command.extend(args.iter().cloned());
    command
}

/// The `bin` entry an installed package declares for `executable`, when it exists on disk
/// (`packageEntry`).
fn package_entry(package_dir: &Path, executable: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(package_dir.join("package.json")).ok()?;
    let package: Value = serde_json::from_str(&text).ok()?;
    let bin = match package.get("bin")? {
        Value::String(bin) => bin.as_str(),
        Value::Object(bins) => bins.get(executable)?.as_str()?,
        _ => return None,
    };
    let entry = join_normalized(package_dir, bin);
    entry.exists().then_some(entry)
}

/// The harness package installed under an npm prefix (`<prefix>/node_modules/<package>`).
fn package_under(prefix: &Path, harness: &str) -> Option<PathBuf> {
    let mut dir = prefix.join("node_modules");
    for part in npm_package(harness).split('/') {
        dir = dir.join(part);
    }
    package_entry(&dir, executable_name(harness))
}

/// The file a `pkg.exports` condition points at (`"./esm": "./dist/esm/index.mjs"` or nested
/// conditions).
fn export_target(value: &Value) -> Option<String> {
    match value {
        Value::String(target) => Some(target.clone()),
        Value::Object(conditions) => ["import", "node", "default"]
            .iter()
            .find_map(|key| export_target(conditions.get(*key)?)),
        _ => None,
    }
}

/// A file the checkout's tsx package exports (`./esm`, `./esm/api`), when it is on disk.
fn tsx_export(root: &Path, subpath: &str, fallback: &str) -> Option<PathBuf> {
    let dir = root.join("node_modules").join("tsx");
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let package: Value = serde_json::from_str(&text).ok()?;
    let target = package
        .get("exports")
        .and_then(|exports| exports.get(subpath))
        .and_then(export_target)
        .unwrap_or_else(|| fallback.to_owned());
    let file = join_normalized(&dir, &target);
    file.exists().then_some(file)
}

fn file_url(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map(|url| url.to_string())
        .unwrap_or_else(|()| path_text(path))
}

/// The `--import` module that starts tsx for a checkout. `pnpm dsh` runs in the checkout, where tsx
/// reads its tsconfig, and that tsconfig's `paths` send each `@deepseek-ai/*` import to the
/// package's TypeScript source, so nothing has to be built. The chat starts dsh in the user's
/// project instead (dsh works in the directory it starts in), where tsx would find no such tsconfig
/// and fall back to the packages' unbuilt `lib/` files. So this module registers tsx with the
/// checkout's tsconfig. Not `TSX_TSCONFIG_PATH`: dsh passes its environment on to the shell
/// commands it runs, where the user's own tsx scripts would pick it up. Threads and processes dsh
/// starts with its own `execArgv` load this module too.
fn source_loader(paths: &Paths, root: &Path, api: &Path) -> std::io::Result<PathBuf> {
    let tsconfig = root.join("tsconfig.json");
    let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
    let text = format!(
        "// Written by AI Bridge: runs this deepseek-harness checkout like `pnpm dsh` does.\n\
         // Checkout: {}\n\
         import {{ register }} from {};\n\
         register({{ tsconfig: {} }});\n",
        root.display(),
        quoted(&file_url(api)),
        quoted(&path_text(&tsconfig)),
    );
    let digest = Sha256::digest(root.to_string_lossy().as_bytes());
    let name: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let file = managed_harness_dir(paths, "deepseek")
        .join("source")
        .join(format!("{}.mjs", &name[..12]));
    if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&file, text)?;
    }
    Ok(file)
}

/// A deepseek-harness checkout, run the way its root `pnpm dsh` script does
/// (`node --import tsx/esm apps/cli/src/bin.ts`), with the checkout's tsconfig (see
/// [`source_loader`]). Loaders are passed as file URLs so they resolve from the project directory the
/// harness runs in, and the project stays the invoking directory, as with an installed `dsh`.
fn source_checkout_command(
    paths: &Paths,
    root: &Path,
    harness: &str,
    env: &Env,
) -> Option<Vec<String>> {
    if harness != "deepseek" {
        return None;
    }
    let entry = root.join("apps").join("cli").join("src").join("bin.ts");
    if !entry.exists() {
        return None;
    }
    let api = tsx_export(root, "./esm/api", "dist/esm/api/index.mjs");
    let loader = match api {
        Some(api) => source_loader(paths, root, &api).ok(),
        None => tsx_export(root, "./esm", "dist/esm/index.mjs"),
    }?;
    let mut command = vec![
        harness_node(env),
        "--import".to_owned(),
        file_url(&loader),
        path_text(&entry),
    ];
    command.extend(acp_args(harness));
    Some(command)
}

/// The executable itself inside a folder (`<dir>/dsh`, `dsh.cmd`, `dsh.exe`).
fn executable_in(dir: &Path, harness: &str) -> Option<PathBuf> {
    let name = executable_name(harness);
    let suffixes: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ""]
    } else {
        &[""]
    };
    suffixes
        .iter()
        .map(|suffix| dir.join(format!("{name}{suffix}")))
        .find(|file| file.is_file())
}

fn expand_home(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        home.to_path_buf()
    } else if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        home.join(rest)
    } else {
        PathBuf::from(path)
    }
}

enum FromSetting {
    Found(LocatedHarness),
    Error(String),
}

fn from_setting(paths: &Paths, harness: &str, configured: &str, env: &Env) -> FromSetting {
    let expanded = expand_home(configured.trim(), paths.home());
    let path = std::path::absolute(&expanded).unwrap_or(expanded);
    let found = |command: Vec<String>, location: &Path| {
        FromSetting::Found(LocatedHarness {
            command,
            source: HarnessSource::Setting,
            location: path_text(location),
        })
    };
    if !path.exists() {
        return FromSetting::Error(format!("{} does not exist.", path.display()));
    }
    if !path.is_dir() {
        return found(run_file(&path, &acp_args(harness), env), &path);
    }
    if let Some(command) = source_checkout_command(paths, &path, harness, env) {
        return found(command, &path);
    }
    if let Some(entry) =
        package_entry(&path, executable_name(harness)).or_else(|| package_under(&path, harness))
    {
        return found(run_file(&entry, &acp_args(harness), env), &entry);
    }
    if let Some(executable) = executable_in(&path, harness) {
        return found(run_file(&executable, &acp_args(harness), env), &executable);
    }
    FromSetting::Error(format!(
        "No {} found in {}.",
        harness_label(harness),
        path.display()
    ))
}

fn from_env(env: &Env) -> Option<LocatedHarness> {
    let raw = env.get_non_empty(HARNESS_COMMAND_ENV)?;
    let command = parse_command_override(raw)?;
    Some(LocatedHarness {
        location: command.join(" "),
        command,
        source: HarnessSource::Env,
    })
}

/// The `AI_BRIDGE_HARNESS_COMMAND` value as an argv: a non-empty JSON array of strings; `None` for
/// anything else (the bridge reports a malformed override itself).
pub fn parse_command_override(raw: &str) -> Option<Vec<String>> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let items = parsed.as_array()?;
    let command: Option<Vec<String>> = items
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect();
    command.filter(|command| !command.is_empty())
}

/// `realpath` without the `\\?\` prefix Windows adds to canonical paths.
fn real_path(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(real) => {
            let text = real.to_string_lossy();
            match text.strip_prefix(r"\\?\") {
                Some(plain) if !plain.starts_with("UNC\\") => PathBuf::from(plain),
                _ => real,
            }
        }
        Err(_) => path.to_path_buf(),
    }
}

fn from_path(harness: &str, env: &Env) -> Option<LocatedHarness> {
    let found = which(executable_name(harness), env, Platform::current())?;
    // On Windows npm puts a `.cmd` shim beside the package it launches; on POSIX the bin is a
    // symlink to it. Either way run the package's own entry, so a node script does not depend on
    // `node` being on the app's PATH.
    let beside = if cfg!(windows) {
        found.parent().and_then(|dir| package_under(dir, harness))
    } else {
        None
    };
    let entry = beside.unwrap_or_else(|| real_path(&found));
    Some(LocatedHarness {
        command: run_file(&entry, &acp_args(harness), env),
        source: HarnessSource::Path,
        location: path_text(&found),
    })
}

/// Look for `harness` in the places a user can have it, in order (`locateHarness`). `configured` is
/// the `harnessPaths` entry; `env` the environment of the lookup (the override and PATH).
pub fn locate_harness(
    paths: &Paths,
    harness: &str,
    configured: Option<&str>,
    env: &Env,
) -> HarnessLookup {
    let mut setting_error = None;
    if let Some(configured) = configured.filter(|c| !c.trim().is_empty()) {
        match from_setting(paths, harness, configured, env) {
            FromSetting::Found(located) => {
                return HarnessLookup {
                    located: Some(located),
                    setting_error: None,
                }
            }
            FromSetting::Error(error) => setting_error = Some(error),
        }
    }
    let managed =
        package_under(&managed_harness_dir(paths, harness), harness).map(|entry| LocatedHarness {
            command: run_file(&entry, &acp_args(harness), env),
            source: HarnessSource::Managed,
            location: path_text(&entry),
        });
    let located = from_env(env)
        .or(managed)
        .or_else(|| from_path(harness, env));
    HarnessLookup {
        located,
        setting_error,
    }
}

/// The `harnessPaths` entry for `harness` in the settings that apply to a project. The settings are
/// the merged ones, whose launch-program keys come from the global file only.
pub fn configured_harness_path(settings: &Map<String, Value>, harness: &str) -> Option<String> {
    settings
        .get("harnessPaths")?
        .as_object()?
        .get(harness)?
        .as_str()
        .map(str::to_owned)
}

/// The env that points the ACP bridge at the harness found for a project. Empty when it was not
/// found (the bridge then reports it missing with the install hint) or when the user's own
/// `AI_BRIDGE_HARNESS_COMMAND` already does (`harnessCommandEnv`).
pub fn harness_command_env(
    paths: &Paths,
    harness: &str,
    settings: &Map<String, Value>,
    env: &Env,
) -> Vec<(String, String)> {
    if !super::is_acp_harness(harness) {
        return Vec::new();
    }
    let lookup = locate_harness(
        paths,
        harness,
        configured_harness_path(settings, harness).as_deref(),
        env,
    );
    let Some(located) = lookup.located else {
        return Vec::new();
    };
    if located.source == HarnessSource::Env {
        return Vec::new();
    }
    let command = if harness == "deepseek" {
        with_dsh_providers(paths, located.command, env)
    } else {
        located.command
    };
    let value = serde_json::to_string(&command).unwrap_or_default();
    vec![(HARNESS_COMMAND_ENV.to_owned(), value)]
}

/// `command` with the user's dsh providers layered in (see [`super::dsh_patch`]): `--patch` is a
/// launcher flag, so it goes before the app's `--profile acp` (`withDshProviders`).
pub fn with_dsh_providers(paths: &Paths, command: Vec<String>, env: &Env) -> Vec<String> {
    let tail = acp_args("deepseek");
    let Some(at) = command.len().checked_sub(tail.len()) else {
        return command;
    };
    if command[at..] != tail[..] {
        return command;
    }
    let out_dir = managed_harness_dir(paths, "deepseek").join("patches");
    match dsh_provider_patch(&out_dir, env, paths.home()) {
        Some(patch) => {
            let mut patched: Vec<String> = command[..at].to_vec();
            patched.push("--patch".to_owned());
            patched.push(path_text(&patch.file));
            patched.extend(tail);
            patched
        }
        None => command,
    }
}

/// What `<harness> --version` said (`harnessVersion`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VersionProbe {
    pub version: Option<String>,
    pub error: Option<String>,
}

/// The last lines a failed command printed, else its message (`lastLines`).
fn last_lines(error: &CommandError, count: usize) -> String {
    let text = [error.stderr.as_str(), error.stdout.as_str()]
        .join("\n")
        .trim()
        .to_owned();
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return error.to_string();
    }
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// First line of `<command> --version`, run with the command the chat would use.
pub async fn harness_version(located: &LocatedHarness, harness: &str, env: &Env) -> VersionProbe {
    let tail = acp_args(harness);
    let command = &located.command;
    let Some(split) = command
        .len()
        .checked_sub(tail.len())
        .filter(|split| *split > 0)
    else {
        return VersionProbe::default();
    };
    if command[split..] != tail[..] {
        return VersionProbe::default();
    }
    let mut args: Vec<String> = command[1..split].to_vec();
    args.push("--version".to_owned());
    let run = Command::new(command[0].clone(), args).with_options(CommandOptions {
        timeout: Some(Duration::from_secs(30)),
        env: Some(env.clone()),
        ..CommandOptions::default()
    });
    match run.exec().await {
        Ok(output) => {
            let text = if output.stdout.trim().is_empty() {
                output.stderr.trim()
            } else {
                output.stdout.trim()
            };
            match text.lines().next().map(str::trim).filter(|l| !l.is_empty()) {
                Some(line) => VersionProbe {
                    version: Some(line.to_owned()),
                    error: None,
                },
                None => VersionProbe::default(),
            }
        }
        Err(error) => {
            let message = last_lines(&error, 4);
            VersionProbe {
                version: None,
                error: Some(if message.is_empty() {
                    "Could not read its version.".to_owned()
                } else {
                    message
                }),
            }
        }
    }
}

const INSTALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const INSTALL_MAX_BUFFER: usize = 16 * 1024 * 1024;

type InstallOutcome = Option<Result<(), String>>;

/// The installs in flight. A second click while one runs waits for the same run.
#[derive(Default)]
pub struct HarnessInstaller {
    running: Mutex<HashMap<String, watch::Receiver<InstallOutcome>>>,
    /// The environment `npm` is looked up and run in, instead of the CLI's (a test seam).
    env_override: Mutex<Option<Env>>,
    /// The installing gate: no install starts while the app is being updated.
    gate: GateSlot,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl HarnessInstaller {
    pub fn new() -> Self {
        Self::default()
    }

    /// Share the installing gate (see [`crate::app_update::InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.gate.set(gate);
    }

    /// Look `npm` up and run it in `env` from now on, instead of in the CLI's environment: a test
    /// puts a fake `npm` on a PATH of its own. `None` goes back to the CLI's.
    pub fn use_env(&self, env: Option<Env>) {
        *lock(&self.env_override) = env;
    }

    /// The environment [`HarnessInstaller::use_env`] set, if any.
    pub fn env_override(&self) -> Option<Env> {
        lock(&self.env_override).clone()
    }

    /// Whether any install is running (`npm install` is writing into the app's own folders).
    pub fn any_installing(&self) -> bool {
        !lock(&self.running).is_empty()
    }

    /// Whether an install of `harness` is running (`isInstallingHarness`).
    pub fn is_installing(&self, harness: &str) -> bool {
        lock(&self.running).contains_key(harness)
    }

    /// `npm install <package>@latest` into the app's own folder for the harness: the same package
    /// `npm install -g` would put on PATH, without touching the user's global installs
    /// (`installHarness`). `env` is the environment of the `npm` lookup and run.
    pub async fn install(
        self: &Arc<Self>,
        paths: &Paths,
        harness: &str,
        env: &Env,
    ) -> Result<(), String> {
        let mut receiver = {
            let mut running = lock(&self.running);
            match running.get(harness) {
                Some(receiver) => receiver.clone(),
                // Looked at under the lock that `any_installing` reads: a run is either in the map
                // before the gate goes up (the install of the app waits for it) or is refused here.
                None if self.gate.is_up() => return Err(INSTALLING.to_owned()),
                None => {
                    let (sender, receiver) = watch::channel(None);
                    running.insert(harness.to_owned(), receiver.clone());
                    let (installer, paths, env) = (Arc::clone(self), paths.clone(), env.clone());
                    let harness = harness.to_owned();
                    tokio::spawn(async move {
                        let outcome = run_install(&paths, &harness, &env).await;
                        lock(&installer.running).remove(&harness);
                        let _ = sender.send(Some(outcome));
                    });
                    receiver
                }
            }
        };
        loop {
            if let Some(outcome) = receiver.borrow_and_update().clone() {
                return outcome;
            }
            if receiver.changed().await.is_err() {
                return Err("The install was interrupted.".to_owned());
            }
        }
    }
}

async fn run_install(paths: &Paths, harness: &str, env: &Env) -> Result<(), String> {
    let dir = managed_harness_dir(paths, harness);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| error.to_string())?;
    let manifest = dir.join("package.json");
    if !manifest.exists() {
        let text =
            format!("{{\n  \"name\": \"ai-bridge-harness-{harness}\",\n  \"private\": true\n}}\n");
        tokio::fs::write(&manifest, text)
            .await
            .map_err(|error| error.to_string())?;
    }
    let spec = format!("{}@latest", npm_package(harness));
    let npm = npm_program(env);
    let args = vec![
        "install".to_owned(),
        spec.clone(),
        "--prefix".to_owned(),
        path_text(&dir),
        "--no-fund".to_owned(),
        "--no-audit".to_owned(),
        "--loglevel=error".to_owned(),
    ];
    let run = Command::new(npm, args).with_options(CommandOptions {
        cwd: Some(dir.clone()),
        timeout: Some(INSTALL_TIMEOUT),
        max_buffer: Some(INSTALL_MAX_BUFFER),
        env: Some(env.clone()),
        ..CommandOptions::default()
    });
    if let Err(error) = run.exec().await {
        return Err(format!(
            "npm install {spec} failed: {}",
            last_lines(&error, 4)
        ));
    }
    if package_under(&dir, harness).is_none() {
        return Err(format!(
            "npm finished, but {spec} is not in {}.",
            dir.display()
        ));
    }
    Ok(())
}

/// The `npm` to run: the file the PATH lookup finds, else the bare name.
fn npm_program(env: &Env) -> String {
    which("npm", env, Platform::current())
        .map(|found| path_text(&found))
        .unwrap_or_else(|| "npm".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes an installed package the way npm lays it out: package.json plus its bin file.
    fn write_package(dir: &Path, name: &str, command: &str, bin: &str, content: &str) -> PathBuf {
        std::fs::create_dir_all(join_normalized(dir, bin).parent().unwrap()).unwrap();
        std::fs::write(
            dir.join("package.json"),
            serde_json::json!({ "name": name, "bin": { command: bin } }).to_string(),
        )
        .unwrap();
        std::fs::write(join_normalized(dir, bin), content).unwrap();
        join_normalized(dir, bin)
    }

    struct Fixture {
        home: tempfile::TempDir,
        paths: Paths,
        env: Env,
    }

    impl Fixture {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let paths = Paths::new(home.path());
            Self {
                home,
                paths,
                // Nothing on PATH: a developer machine's own opencode must not answer.
                env: Env::new().with("PATH", ""),
            }
        }

        fn managed(&self, harness: &str) -> PathBuf {
            managed_harness_dir(&self.paths, harness)
        }

        fn locate(&self, harness: &str, configured: Option<&str>) -> HarnessLookup {
            locate_harness(&self.paths, harness, configured, &self.env)
        }
    }

    #[test]
    fn runs_the_copy_the_app_installed_with_its_own_node_before_looking_at_path() {
        let f = Fixture::new();
        let pkg = f
            .managed("deepseek")
            .join("node_modules")
            .join("@deepseek-ai")
            .join("dsh");
        let entry = write_package(
            &pkg,
            "@deepseek-ai/dsh",
            "dsh",
            "lib/bin.js",
            "#!/usr/bin/env node\n",
        );

        let located = f.locate("deepseek", None).located.unwrap();

        assert_eq!(
            located,
            LocatedHarness {
                command: vec![
                    harness_node(&f.env),
                    path_text(&entry),
                    "--profile".into(),
                    "acp".into()
                ],
                source: HarnessSource::Managed,
                location: path_text(&entry),
            }
        );
    }

    /// A deepseek-harness checkout with tsx installed; `api` adds tsx's `./esm/api` export.
    fn write_checkout(f: &Fixture, api: bool) -> (PathBuf, PathBuf) {
        let repo = f.home.path().join("deepseek-harness");
        std::fs::create_dir_all(repo.join("apps/cli/src")).unwrap();
        std::fs::write(repo.join("apps/cli/src/bin.ts"), "").unwrap();
        let tsx = repo.join("node_modules/tsx");
        std::fs::create_dir_all(tsx.join("dist/esm/api")).unwrap();
        let mut exports = serde_json::json!({ "./esm": "./dist/esm/index.mjs" });
        if api {
            exports["./esm/api"] =
                serde_json::json!({ "import": { "default": "./dist/esm/api/index.mjs" } });
        }
        std::fs::write(
            tsx.join("package.json"),
            serde_json::json!({ "name": "tsx", "exports": exports }).to_string(),
        )
        .unwrap();
        std::fs::write(tsx.join("dist/esm/index.mjs"), "").unwrap();
        if api {
            std::fs::write(tsx.join("dist/esm/api/index.mjs"), "").unwrap();
        }
        (repo, tsx)
    }

    #[test]
    fn runs_a_deepseek_harness_source_checkout_like_pnpm_dsh_with_the_checkouts_tsconfig() {
        let f = Fixture::new();
        let (repo, tsx) = write_checkout(&f, true);

        let located = f
            .locate("deepseek", Some(&path_text(&repo)))
            .located
            .unwrap();

        let command = &located.command;
        assert_eq!(command[0], harness_node(&f.env));
        assert_eq!(command[1], "--import");
        assert_eq!(
            command[3],
            path_text(&join_normalized(&repo, "apps/cli/src/bin.ts"))
        );
        assert_eq!(command[4..], ["--profile", "acp"]);
        assert_eq!(located.source, HarnessSource::Setting);
        assert_eq!(located.location, path_text(&repo));
        // The project is the working directory, so tsx is told where the checkout's tsconfig is.
        let loader = url::Url::parse(&command[2])
            .unwrap()
            .to_file_path()
            .unwrap();
        assert!(loader.starts_with(f.managed("deepseek").join("source")));
        let text = std::fs::read_to_string(&loader).unwrap();
        assert!(text.contains(&format!(
            "import {{ register }} from {};",
            serde_json::to_string(&file_url(&join_normalized(&tsx, "dist/esm/api/index.mjs")))
                .unwrap()
        )));
        assert!(text.contains(&format!(
            "register({{ tsconfig: {} }});",
            serde_json::to_string(&path_text(&repo.join("tsconfig.json"))).unwrap()
        )));

        let again = f.locate("deepseek", Some(&path_text(&repo)));
        assert_eq!(again.located.unwrap().command, located.command);
    }

    #[test]
    fn falls_back_to_tsx_esm_when_the_checkouts_tsx_has_no_register_api() {
        let f = Fixture::new();
        let (repo, tsx) = write_checkout(&f, false);

        let located = f
            .locate("deepseek", Some(&path_text(&repo)))
            .located
            .unwrap();

        assert_eq!(
            located.command[..3],
            [
                harness_node(&f.env),
                "--import".to_owned(),
                file_url(&join_normalized(&tsx, "dist/esm/index.mjs"))
            ]
        );
    }

    #[test]
    fn accepts_an_npm_install_folder_and_runs_a_native_bin_directly() {
        let f = Fixture::new();
        let prefix = f.home.path().join("tools");
        let entry = write_package(
            &join_normalized(&prefix, "node_modules/@opencode/cli"),
            "@opencode/cli",
            "opencode",
            "bin/opencode.exe",
            "MZ",
        );

        let located = f
            .locate("opencode", Some(&path_text(&prefix)))
            .located
            .unwrap();

        assert_eq!(
            located,
            LocatedHarness {
                command: vec![path_text(&entry), "acp".into()],
                source: HarnessSource::Setting,
                location: path_text(&entry),
            }
        );
    }

    #[test]
    fn reports_a_location_that_does_not_exist_and_still_finds_the_harness_elsewhere() {
        let f = Fixture::new();
        write_package(
            &f.managed("deepseek").join("node_modules/@deepseek-ai/dsh"),
            "@deepseek-ai/dsh",
            "dsh",
            "lib/bin.js",
            "#!/usr/bin/env node\n",
        );
        let missing = f.home.path().join("nowhere");

        let lookup = f.locate("deepseek", Some(&path_text(&missing)));

        assert_eq!(
            lookup.setting_error,
            Some(format!("{} does not exist.", missing.display()))
        );
        assert_eq!(lookup.located.unwrap().source, HarnessSource::Managed);
    }

    #[test]
    fn a_folder_with_no_harness_in_it_is_reported_by_name() {
        let f = Fixture::new();
        let empty = f.home.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let lookup = f.locate("opencode", Some(&path_text(&empty)));
        assert_eq!(
            lookup.setting_error,
            Some(format!("No OpenCode found in {}.", empty.display()))
        );
        assert_eq!(lookup.located, None);
    }

    #[test]
    fn prefers_the_environment_override_over_the_apps_own_copy() {
        let mut f = Fixture::new();
        write_package(
            &f.managed("deepseek").join("node_modules/@deepseek-ai/dsh"),
            "@deepseek-ai/dsh",
            "dsh",
            "lib/bin.js",
            "#!/usr/bin/env node\n",
        );
        f.env.set(
            HARNESS_COMMAND_ENV,
            r#"["C:/tools/dsh.exe","--profile","acp"]"#,
        );

        let located = f.locate("deepseek", None).located.unwrap();

        assert_eq!(
            located,
            LocatedHarness {
                command: vec!["C:/tools/dsh.exe".into(), "--profile".into(), "acp".into()],
                source: HarnessSource::Env,
                location: "C:/tools/dsh.exe --profile acp".into(),
            }
        );
        // The bridge reads that override itself; nothing is added for it.
        assert!(harness_command_env(&f.paths, "deepseek", &Map::new(), &f.env).is_empty());
    }

    #[test]
    fn a_malformed_override_is_ignored_here_and_reported_by_the_bridge() {
        for raw in ["not json", "[]", "[1]", r#"{"a":1}"#, r#"["a",2]"#] {
            assert_eq!(parse_command_override(raw), None, "{raw}");
        }
        assert_eq!(
            parse_command_override(r#"["a","b"]"#),
            Some(vec!["a".into(), "b".into()])
        );
    }

    #[test]
    fn finds_the_command_a_terminal_would_run_on_path() {
        let mut f = Fixture::new();
        let bin = f.home.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let name = if cfg!(windows) {
            "opencode.exe"
        } else {
            "opencode"
        };
        let program = bin.join(name);
        std::fs::write(&program, "MZ").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        f.env.set("PATH", path_text(&bin));

        let located = f.locate("opencode", None).located.unwrap();

        assert_eq!(located.source, HarnessSource::Path);
        assert_eq!(located.location, path_text(&program));
        assert_eq!(located.command.last().unwrap(), "acp");
        assert!(
            located.command[0].to_lowercase().ends_with("opencode")
                || located.command[0].to_lowercase().ends_with("opencode.exe")
        );
    }

    /// `target` as a path relative to the directory the tests run in, if they share a root.
    fn relative_from_here(target: &Path) -> Option<PathBuf> {
        let here = std::fs::canonicalize(std::env::current_dir().ok()?).ok()?;
        let target = std::fs::canonicalize(target).ok()?;
        let (here, target): (Vec<_>, Vec<_>) =
            (here.components().collect(), target.components().collect());
        let common = here.iter().zip(&target).take_while(|(a, b)| a == b).count();
        if common == 0 {
            return None;
        }
        let mut relative = PathBuf::new();
        for _ in common..here.len() {
            relative.push("..");
        }
        for component in &target[common..] {
            relative.push(component.as_os_str());
        }
        Some(relative)
    }

    // A relative PATH entry is a place relative to whatever directory the lookup is made from - a
    // project. The same lookups find the harness, the `node` it runs on and the `npm` that installs
    // it.
    #[test]
    fn a_relative_path_entry_does_not_find_a_harness_a_node_or_an_npm() {
        let mut f = Fixture::new();
        let bin = f.home.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let suffix = if cfg!(windows) { ".exe" } else { "" };
        for name in ["opencode", "node", "npm"] {
            let program = bin.join(format!("{name}{suffix}"));
            std::fs::write(&program, "MZ").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let Some(relative) = relative_from_here(&bin) else {
            eprintln!("skipped: the temp folder shares no root with the working directory");
            return;
        };

        // The same folder, spelled absolute, is found: the file is there and executable.
        f.env.set("PATH", path_text(&bin));
        assert!(f.locate("opencode", None).located.is_some());
        assert!(harness_node(&f.env).to_lowercase().contains("node"));
        assert!(npm_program(&f.env).starts_with(&path_text(&bin)));

        f.env.set("PATH", path_text(&relative));
        assert!(f.locate("opencode", None).located.is_none());
        assert_eq!(harness_node(&f.env), "node");
        assert_eq!(npm_program(&f.env), "npm");
    }

    #[test]
    fn reads_the_harness_paths_setting_for_one_harness_only() {
        let settings =
            serde_json::json!({ "harnessPaths": { "deepseek": "C:/src/dsh", "opencode": 3 } });
        let settings = settings.as_object().unwrap();
        assert_eq!(
            configured_harness_path(settings, "deepseek"),
            Some("C:/src/dsh".into())
        );
        assert_eq!(configured_harness_path(settings, "opencode"), None);
        assert_eq!(configured_harness_path(&Map::new(), "deepseek"), None);
    }

    #[test]
    fn hands_dsh_the_users_providers_with_patch_before_the_apps_profile_acp() {
        let f = Fixture::new();
        let profile = f.home.path().join(".dsh/profiles/web");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(
            profile.join("cordis.patch.yml"),
            "- id: agent-default-model\n  config:\n    provider: deepseek-official\n    model: deepseek-v4-pro\n",
        )
        .unwrap();
        let command: Vec<String> = ["node", "bin.ts", "--profile", "acp"]
            .map(String::from)
            .to_vec();

        let patched = with_dsh_providers(&f.paths, command.clone(), &f.env);

        assert_eq!(patched[..3], ["node", "bin.ts", "--patch"]);
        assert_eq!(patched[4..], ["--profile", "acp"]);
        assert!(Path::new(&patched[3]).starts_with(f.managed("deepseek").join("patches")));
        // Nothing to carry, or a command that does not end in the app's profile: left as it is.
        let empty = Fixture::new();
        assert_eq!(
            with_dsh_providers(&empty.paths, command, &empty.env),
            ["node", "bin.ts", "--profile", "acp"]
        );
        assert_eq!(
            with_dsh_providers(&f.paths, vec!["dsh".into()], &f.env),
            ["dsh"]
        );
    }

    #[test]
    fn the_command_env_carries_the_located_command_as_json() {
        let f = Fixture::new();
        let prefix = f.home.path().join("tools");
        let entry = write_package(
            &join_normalized(&prefix, "node_modules/@opencode/cli"),
            "@opencode/cli",
            "opencode",
            "bin/opencode.exe",
            "MZ",
        );
        let settings = serde_json::json!({ "harnessPaths": { "opencode": path_text(&prefix) } });

        let env = harness_command_env(&f.paths, "opencode", settings.as_object().unwrap(), &f.env);

        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "AI_BRIDGE_HARNESS_COMMAND");
        assert_eq!(
            parse_command_override(&env[0].1).unwrap(),
            [path_text(&entry), "acp".to_owned()]
        );
        assert!(harness_command_env(&f.paths, "claude", &Map::new(), &f.env).is_empty());
        assert!(harness_command_env(&f.paths, "opencode", &Map::new(), &f.env).is_empty());
    }

    #[test]
    fn node_scripts_are_js_files_and_extension_less_files_with_a_node_shebang() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let file = dir.path().join(name);
            std::fs::write(&file, text).unwrap();
            file
        };
        assert!(is_node_script(&write("a.js", "")));
        assert!(is_node_script(&write("a.MJS", "")));
        assert!(is_node_script(&write("a.cjs", "")));
        assert!(!is_node_script(&write("a.exe", "#!/usr/bin/env node")));
        assert!(is_node_script(&write(
            "bin",
            "#!/usr/bin/env node\nconsole.log(1)"
        )));
        assert!(is_node_script(&write("bin2", "#!/usr/bin/node\n")));
        assert!(!is_node_script(&write("bin3", "#!/bin/sh\nnode x")));
        assert!(!is_node_script(&write(
            "bin4",
            "#!/usr/bin/env nodejs-fork\n"
        )));
        assert!(!is_node_script(&dir.path().join("missing")));
    }

    // --- the version probe and the install, against fake programs -----------------------------

    #[cfg(windows)]
    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let file = dir.join(format!("{name}.cmd"));
        let body = body.replace("\r\n", "\n").replace('\n', "\r\n");
        std::fs::write(&file, format!("@echo off\r\n{body}\r\n")).unwrap();
        file
    }

    #[cfg(unix)]
    fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let file = dir.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    #[tokio::test]
    async fn the_version_is_the_first_line_of_the_harness_saying_so() {
        let dir = tempfile::tempdir().unwrap();
        let program = write_script(dir.path(), "fake-opencode", "echo 1.4.2\necho second line");
        let located = LocatedHarness {
            command: vec![path_text(&program), "acp".into()],
            source: HarnessSource::Setting,
            location: path_text(&program),
        };

        let probe = harness_version(&located, "opencode", &Env::new()).await;

        assert_eq!(probe.version.as_deref(), Some("1.4.2"));
        assert_eq!(probe.error, None);
    }

    #[tokio::test]
    async fn a_failing_version_probe_reports_the_last_lines_it_printed() {
        let dir = tempfile::tempdir().unwrap();
        let program = write_script(
            dir.path(),
            "broken-opencode",
            if cfg!(windows) {
                "echo boot failed 1>&2\r\necho missing config 1>&2\r\nexit /b 3"
            } else {
                "echo boot failed >&2\necho missing config >&2\nexit 3"
            },
        );
        let located = LocatedHarness {
            command: vec![path_text(&program), "acp".into()],
            source: HarnessSource::Setting,
            location: path_text(&program),
        };

        let probe = harness_version(&located, "opencode", &Env::new()).await;

        assert_eq!(probe.version, None);
        assert_eq!(probe.error.as_deref(), Some("boot failed\nmissing config"));
    }

    #[tokio::test]
    async fn a_command_that_does_not_end_in_the_acp_arguments_has_no_version_to_probe() {
        let located = LocatedHarness {
            command: vec!["whatever".into(), "serve".into()],
            source: HarnessSource::Env,
            location: "whatever serve".into(),
        };
        assert_eq!(
            harness_version(&located, "opencode", &Env::new()).await,
            VersionProbe::default()
        );
    }

    /// A PATH that holds only a fake `npm`, which lays an opencode package out under `--prefix`.
    fn fake_npm_path(dir: &Path, installs: bool) -> Env {
        let bin = dir.join("fake-bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = dir.join("npm.log");
        let log_text = path_text(&log);
        if cfg!(windows) {
            let mut body = format!("echo %* > \"{log_text}\"\r\n");
            if installs {
                body.push_str(
                    "set \"DIR=%~4\"\r\nmkdir \"%DIR%\\node_modules\\@opencode\\cli\\bin\"\r\n\
                     > \"%DIR%\\node_modules\\@opencode\\cli\\package.json\" echo {\"name\":\"@opencode/cli\",\"bin\":{\"opencode\":\"bin/opencode.js\"}}\r\n\
                     > \"%DIR%\\node_modules\\@opencode\\cli\\bin\\opencode.js\" echo //\r\n",
                );
            } else {
                body.push_str("echo registry unreachable 1>&2\r\nexit /b 1\r\n");
            }
            write_script(&bin, "npm", &body);
        } else {
            let mut body = format!("echo \"$@\" > '{log_text}'\n");
            if installs {
                body.push_str(
                    "DIR=\"$4\"\n/bin/mkdir -p \"$DIR/node_modules/@opencode/cli/bin\"\n\
                     echo '{\"name\":\"@opencode/cli\",\"bin\":{\"opencode\":\"bin/opencode.js\"}}' > \"$DIR/node_modules/@opencode/cli/package.json\"\n\
                     echo '//' > \"$DIR/node_modules/@opencode/cli/bin/opencode.js\"\n",
                );
            } else {
                body.push_str("echo registry unreachable >&2\nexit 1\n");
            }
            write_script(&bin, "npm", &body);
        }
        // The shell itself must still be found on Windows (cmd.exe is started by absolute path).
        Env::new().with("PATH", path_text(&bin))
    }

    #[tokio::test]
    async fn installs_the_package_into_the_apps_own_folder_and_finds_it_afterwards() {
        let f = Fixture::new();
        let env = fake_npm_path(f.home.path(), true);
        let installer = Arc::new(HarnessInstaller::new());

        installer.install(&f.paths, "opencode", &env).await.unwrap();

        let dir = f.managed("opencode");
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("package.json")).unwrap())
                .unwrap();
        assert_eq!(manifest["name"], "ai-bridge-harness-opencode");
        assert_eq!(manifest["private"], true);
        let log = std::fs::read_to_string(f.home.path().join("npm.log")).unwrap();
        assert!(
            log.contains("install @opencode/cli@latest --prefix"),
            "{log}"
        );
        assert!(
            log.contains("--no-fund --no-audit --loglevel=error"),
            "{log}"
        );
        let located = locate_harness(&f.paths, "opencode", None, &f.env)
            .located
            .unwrap();
        assert_eq!(located.source, HarnessSource::Managed);
        assert!(!installer.is_installing("opencode"));
    }

    #[tokio::test]
    async fn a_failed_install_says_what_npm_printed() {
        let f = Fixture::new();
        let env = fake_npm_path(f.home.path(), false);
        let installer = Arc::new(HarnessInstaller::new());

        let error = installer
            .install(&f.paths, "opencode", &env)
            .await
            .unwrap_err();

        assert!(
            error.starts_with("npm install @opencode/cli@latest failed: ")
                && error.contains("registry unreachable"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn an_install_that_leaves_no_package_behind_is_an_error() {
        let f = Fixture::new();
        // An npm that succeeds and installs nothing.
        let bin = f.home.path().join("fake-bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_script(
            &bin,
            "npm",
            if cfg!(windows) { "exit /b 0" } else { "exit 0" },
        );
        let env = Env::new().with("PATH", path_text(&bin));
        let installer = Arc::new(HarnessInstaller::new());

        let error = installer
            .install(&f.paths, "deepseek", &env)
            .await
            .unwrap_err();

        assert_eq!(
            error,
            format!(
                "npm finished, but @deepseek-ai/dsh@latest is not in {}.",
                f.managed("deepseek").display()
            )
        );
    }

    #[tokio::test]
    async fn a_second_click_while_an_install_runs_waits_for_the_same_run() {
        let f = Fixture::new();
        let env = fake_npm_path(f.home.path(), true);
        let installer = Arc::new(HarnessInstaller::new());

        let (first, second) = tokio::join!(
            installer.install(&f.paths, "opencode", &env),
            installer.install(&f.paths, "opencode", &env),
        );

        assert_eq!((first, second), (Ok(()), Ok(())));
    }
}
