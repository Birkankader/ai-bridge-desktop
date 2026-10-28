//! Updating the Claude Code CLI the way it was installed (`GET_CLI_UPDATE_INFO`, `UPDATE_CLI`,
//! `PROBE_FABLE_AVAILABILITY`).
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | [`install_coordinate`] | `install-coordinate.ts`: runtime / library / channel of an install, and the single `PackageManager` view of it |
//! | [`plan`] | `cli-update.ts`: the update mode, version comparison, dist-tags, the update command |
//! | [`permission`] | `handlers/updateCli.ts`: `isPermissionFailure`, `terminalHint`, `permissionErrorMessage` |
//! | [`runner`] | `fetchDistTags` (`getCliUpdateInfo.ts`) and `runUpdateSpec` (`updateCli.ts`), behind [`UpdateRunner`] |
//! | [`fable`] | `features/fable-probe.ts` |
//! | `handlers/cli_update.rs` | `getCliUpdateInfo.ts`, `updateCli.ts`, `probeFableAvailability.ts` |
//!
//! CLI equivalence (CLAUDE.md): the update is the command a CLI user runs for the way they installed
//! (`npm install -g`, `pnpm add -g`, `yarn global add`, `volta install`, `claude update`,
//! `brew upgrade`, `winget upgrade`), and the available versions come from `npm view ... dist-tags`.
//! An install whose method cannot be told from its path gets no update at all: showing nothing is
//! safer than running the wrong command and leaving a second copy behind.
//!
//! # What Node did, and what this keeps
//!
//! `install-coordinate.ts` is the three-axis COORDINATE of an install (who installed Node, who owns
//! the global packages, who ships the app), not a coordination of concurrent installs: Node had no
//! lock and did nothing about running sessions. The running CLIs keep the binary they started with;
//! the confirmation dialog of the UI warns that updating "can interrupt running Claude sessions".
//! This port adds exactly one rule on top: [`CliUpdate::update`] runs one update at a time (a second
//! request waits for the first, then runs: two package-manager runs over the same global folder
//! corrupt each other). Nothing here stops or restarts a live CLI.

pub mod fable;
pub mod install_coordinate;
pub mod permission;
pub mod plan;
pub mod runner;

pub use fable::{FableAvailability, FableOptions, FableProbeCache};
pub use install_coordinate::PackageManager;
pub use plan::UpdateMode;
pub use runner::{RunnerError, SystemUpdateRunner, UpdateOutput, UpdateRunner};

use crate::app_update::{GateSlot, InstallGate, INSTALLING};
use crate::cli::{CliContext, CliRuntime, Platform};
use permission::{is_permission_failure, permission_error_message};
use plan::{
    build_update_command, detect_homebrew_cask, detect_package_manager, is_cli_updatable,
    update_mode_for,
};
use serde_json::{Map, Value};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// `CliUpdateInfo`: the result of `GET_CLI_UPDATE_INFO`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// `claude --version`, `None` when the CLI cannot be run.
    pub cli_version: Option<String>,
    pub package_manager: PackageManager,
    pub update_mode: UpdateMode,
    /// The npm `stable` dist-tag, `None` when the lookup failed.
    pub stable: Option<String>,
    /// The npm `latest` dist-tag, `None` when the lookup failed.
    pub latest: Option<String>,
    /// An update is offerable: the mode is not `none` and a newer version exists.
    pub updatable: bool,
}

impl UpdateInfo {
    /// The fields of the ACK, in the order Node sent them (`...info`).
    pub fn to_fields(&self) -> Map<String, Value> {
        let text = |value: &Option<String>| value.clone().map_or(Value::Null, Value::String);
        let mut fields = Map::new();
        fields.insert("cliVersion".into(), text(&self.cli_version));
        fields.insert(
            "packageManager".into(),
            self.package_manager.as_str().into(),
        );
        fields.insert("updateMode".into(), self.update_mode.as_str().into());
        fields.insert("stable".into(), text(&self.stable));
        fields.insert("latest".into(), text(&self.latest));
        fields.insert("updatable".into(), self.updatable.into());
        fields
    }
}

/// How long an update waits behind another one: as long as the page waits for any answer to an
/// install (`INSTALL_REQUEST_TIMEOUT_MS`), after which nobody is listening for the result.
pub const QUEUE_WAIT: std::time::Duration = std::time::Duration::from_secs(300);

/// The CLI updater and the Fable probe: the injectable runner, the one-at-a-time lock and the
/// cached Fable verdict.
pub struct CliUpdate {
    runner: Mutex<Arc<dyn UpdateRunner>>,
    fable: FableProbeCache,
    /// Held for the whole of an update.
    update_lock: tokio::sync::Mutex<()>,
    /// The installing gate: no update starts while the app is being updated.
    gate: GateSlot,
}

impl Default for CliUpdate {
    fn default() -> Self {
        Self::new()
    }
}

impl CliUpdate {
    /// The real runner: `npm view`, the package managers, `claude update`.
    pub fn new() -> Self {
        Self::with_runner(Arc::new(SystemUpdateRunner))
    }

    pub fn with_runner(runner: Arc<dyn UpdateRunner>) -> Self {
        Self {
            runner: Mutex::new(runner),
            fable: FableProbeCache::new(),
            update_lock: tokio::sync::Mutex::new(()),
            gate: GateSlot::default(),
        }
    }

    /// Share the installing gate (see [`crate::app_update::InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.gate.set(gate);
    }

    /// Replace the runner (tests): the rest of the service, and whoever holds it, stays the same.
    pub fn set_runner(&self, runner: Arc<dyn UpdateRunner>) {
        *self.runner.lock().unwrap_or_else(|p| p.into_inner()) = runner;
    }

    fn runner(&self) -> Arc<dyn UpdateRunner> {
        Arc::clone(&self.runner.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Forget the cached Fable verdict: availability is per account.
    pub fn invalidate_fable_probe(&self) {
        self.fable.invalidate();
    }

    /// `getFableAvailability`: the cached verdict, or one real `--model fable` call.
    pub async fn fable_availability(
        &self,
        cli: &CliRuntime,
        context: &CliContext,
        working_dir: Option<&str>,
        force: bool,
    ) -> FableAvailability {
        self.fable
            .get(
                FableOptions {
                    force,
                    ..FableOptions::default()
                },
                || fable::probe_fable_availability(cli, context, working_dir),
            )
            .await
    }

    /// Whether an update is running now (the package manager is replacing the CLI). An update that is
    /// only waiting its turn does not count: it has changed nothing yet.
    pub fn is_updating(&self) -> bool {
        self.update_lock.try_lock().is_err()
    }

    /// `GET_CLI_UPDATE_INFO`: the version, how the CLI was installed, and what could be updated to.
    pub async fn info(&self, cli: &CliRuntime, context: &CliContext, home: &Path) -> UpdateInfo {
        let paths = resolve_claude_paths(context);
        let maybe: Vec<Option<&str>> = paths.iter().map(Option::as_deref).collect();
        let package_manager = detect_package_manager(&maybe, &home.to_string_lossy());
        let update_mode = update_mode_for(package_manager);

        // Skip the registry round-trip when nothing is updatable anyway.
        let (cli_version, tags) = tokio::join!(cli.cli_version(context), async {
            if update_mode == UpdateMode::None {
                plan::DistTags::default()
            } else {
                self.runner().dist_tags().await
            }
        });

        let info = UpdateInfo {
            updatable: is_cli_updatable(
                update_mode,
                cli_version.as_deref(),
                tags.latest.as_deref(),
            ),
            cli_version,
            package_manager,
            update_mode,
            stable: tags.stable,
            latest: tags.latest,
        };
        let rendered = Value::Object(info.to_fields()).to_string();
        tracing::info!(info = %rendered, paths = ?paths, "claude update info");
        info
    }

    /// `UPDATE_CLI`: update the CLI in place with the command that matches how it was installed.
    ///
    /// VERSIONED installs update to `version` (a concrete number the UI resolved from a dist-tag);
    /// SIMPLE installs update to the latest of their channel and ignore it. After the command
    /// succeeds `claude --version` is read again so the UI can show the new version.
    ///
    /// `Ok(new version)`, or `Err(the text the user sees)`.
    ///
    /// An update waits its turn behind another one, but not for ever: it gives up when
    /// `abandoned` resolves (the window that asked is gone), and after [`QUEUE_WAIT`], when the
    /// page has stopped waiting too. An update that has started is never cut short.
    pub async fn update(
        &self,
        cli: &CliRuntime,
        context: &CliContext,
        home: &Path,
        version: Option<&str>,
        abandoned: impl Future<Output = ()>,
    ) -> Result<Option<String>, String> {
        // One update at a time (module docs).
        let _one_at_a_time = tokio::select! {
            guard = self.update_lock.lock() => guard,
            () = abandoned => {
                return Err("The update was not started: nobody was waiting for it any more.".to_owned());
            }
            () = tokio::time::sleep(QUEUE_WAIT) => {
                return Err("Another update is still running. Try again once it has finished.".to_owned());
            }
        };
        // Looked at with the lock held, which is what `is_updating` tries: an update either holds
        // the lock before the gate goes up and the install of the app waits for it, or it sees the
        // gate here. (An update that waited behind another one gets here when that one is done,
        // which can be after the gate went up.)
        if self.gate.is_up() {
            return Err(INSTALLING.to_owned());
        }

        let paths = resolve_claude_paths(context);
        let maybe: Vec<Option<&str>> = paths.iter().map(Option::as_deref).collect();
        let package_manager = detect_package_manager(&maybe, &home.to_string_lossy());
        let update_mode = update_mode_for(package_manager);

        if update_mode == UpdateMode::None {
            return Err(format!(
                "This install method ({package_manager}) has no automatic update path. Update it the way you installed it."
            ));
        }

        let spec = build_update_command(
            package_manager,
            if update_mode == UpdateMode::Versioned {
                version
            } else {
                None
            },
            &detect_homebrew_cask(&maybe),
        )
        .ok_or_else(|| format!("Cannot build an update command for {package_manager}."))?;

        tracing::info!(command = %spec.command, args = %spec.args.join(" "), "claude update exec");

        let UpdateOutput { ok, output } = self
            .runner()
            .run(context, &spec)
            .await
            .map_err(|error| error.0)?;
        if !ok {
            // A global install location the non-interactive app cannot write to (a sudo-needing
            // system package manager, admin-only Program Files). Don't fail silently: tell the
            // user to run it in a terminal, with the exact command.
            if is_permission_failure(&output) {
                return Err(permission_error_message(
                    &spec.command,
                    &spec.args,
                    &output,
                    Platform::current(),
                ));
            }
            return Err(if output.is_empty() {
                "Update command failed".to_owned()
            } else {
                output
            });
        }

        Ok(cli.cli_version(context).await)
    }
}

/// `resolveClaudePaths`: every path we know for the `claude` that would run - the lookup result
/// (the shim) and its real path (the target).
pub fn resolve_claude_paths(context: &CliContext) -> Vec<Option<String>> {
    let which = context.which();
    let real = which
        .as_ref()
        .and_then(|path| std::fs::canonicalize(path).ok())
        .map(|path| simplify_verbatim(&path));
    [which, real]
        .into_iter()
        .map(|path| path.map(|p| p.to_string_lossy().into_owned()))
        .collect()
}

/// `canonicalize` on Windows answers `\\?\C:\dir` or `\\?\UNC\server\share`; `realpathSync` answers
/// `C:\dir` and `\\server\share`, which is the spelling the install detection was written for.
fn simplify_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_prefixes_are_dropped_like_realpath_sync_answers() {
        assert_eq!(
            simplify_verbatim(Path::new(r"\\?\C:\Users\dev\claude.cmd")),
            PathBuf::from(r"C:\Users\dev\claude.cmd")
        );
        assert_eq!(
            simplify_verbatim(Path::new(r"\\?\UNC\server\share\claude.cmd")),
            PathBuf::from(r"\\server\share\claude.cmd")
        );
        // A device path stays as it is.
        assert_eq!(
            simplify_verbatim(Path::new(r"\\?\Volume{1234}\claude.cmd")),
            PathBuf::from(r"\\?\Volume{1234}\claude.cmd")
        );
        assert_eq!(
            simplify_verbatim(Path::new("/usr/bin/claude")),
            PathBuf::from("/usr/bin/claude")
        );
    }

    #[test]
    fn the_info_fields_keep_the_order_and_the_wire_names_of_the_ack() {
        let info = UpdateInfo {
            cli_version: Some("2.1.0".into()),
            package_manager: PackageManager::Homebrew,
            update_mode: UpdateMode::Simple,
            stable: None,
            latest: Some("2.1.5".into()),
            updatable: true,
        };
        let fields = info.to_fields();
        assert_eq!(
            fields.keys().collect::<Vec<_>>(),
            [
                "cliVersion",
                "packageManager",
                "updateMode",
                "stable",
                "latest",
                "updatable"
            ]
        );
        assert_eq!(fields["packageManager"], "homebrew");
        assert_eq!(fields["updateMode"], "simple");
        assert!(fields["stable"].is_null());
        assert_eq!(fields["updatable"], true);
    }
}
