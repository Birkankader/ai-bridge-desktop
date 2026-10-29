//! Whether each harness can run here, for the Connection page: found or not, where, and its
//! `--version`. Every harness is listed, not only the selected one, so a user can see what
//! switching would need before switching.
//!
//! Ports `backend/src/core/handlers/getHarnessStatus.ts` (`getHarnessStatuses`, `claudeStatus`,
//! `acpHarnessStatus`).

use super::locator::{configured_harness_path, harness_version, locate_harness};
use super::{is_acp_harness, HarnessSource, HarnessStatus, HARNESS_IDS};
use crate::cli::{CliContext, CliRuntime};
use crate::paths::Paths;
use serde_json::Value;

/// The status of every harness, in the order of [`HARNESS_IDS`], for a project. The probes run side
/// by side.
pub async fn harness_statuses(
    cli: &CliRuntime,
    paths: &Paths,
    working_dir: &str,
) -> Vec<HarnessStatus> {
    let context = cli.context(Some(working_dir)).await;
    let rows = HARNESS_IDS.iter().map(|id| {
        let context = &context;
        async move {
            if *id == "native" {
                HarnessStatus {
                    harness: "native".into(),
                    installed: true,
                    source: None,
                    location: None,
                    version: None,
                    error: None,
                    installable: false,
                }
            } else if is_acp_harness(id) {
                acp_harness_status(paths, id, context).await
            } else {
                claude_status(cli, context).await
            }
        }
    });
    futures_util::future::join_all(rows).await
}

async fn claude_status(cli: &CliRuntime, context: &CliContext) -> HarnessStatus {
    let location = context.which();
    let version = cli.cli_version(context).await;
    let configured = context
        .settings
        .get("cliPath")
        .and_then(Value::as_str)
        .is_some_and(|path| !path.is_empty());
    HarnessStatus {
        harness: "claude".to_owned(),
        installed: version.is_some(),
        source: Some(if configured {
            HarnessSource::Setting
        } else {
            HarnessSource::Path
        }),
        location: location.map(|path| path.to_string_lossy().into_owned()),
        version,
        error: None,
        installable: false,
    }
}

async fn acp_harness_status(paths: &Paths, harness: &str, context: &CliContext) -> HarnessStatus {
    let configured = configured_harness_path(&context.settings, harness);
    let lookup = locate_harness(paths, harness, configured.as_deref(), &context.env);
    let Some(located) = lookup.located else {
        return HarnessStatus {
            harness: harness.to_owned(),
            installed: false,
            source: None,
            location: None,
            version: None,
            error: lookup.setting_error,
            installable: true,
        };
    };
    let probe = harness_version(&located, harness, &context.env).await;
    let error: Vec<String> = [lookup.setting_error, probe.error]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .collect();
    HarnessStatus {
        harness: harness.to_owned(),
        installed: true,
        source: Some(located.source),
        location: Some(located.location),
        version: probe.version,
        error: (!error.is_empty()).then(|| error.join("\n")),
        installable: true,
    }
}
