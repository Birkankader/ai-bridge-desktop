//! `GET_VERSION` (`getVersion.ts`): About's version info.
//!
//! `{ status:'ok', pluginVersion, cliVersion, requiresRestart, clientInfo, osInfo, updatesConfigured }`.
//! The field names are the UI's contract. `pluginVersion` is the app's version; `clientInfo` is the engine the
//! window reports in its user agent.
//!
//! * `cliVersion` is `claude --version`, found through the same locator as every other start of the
//!   CLI (the `cliPath` setting of the request's project, else `claude` on the augmented PATH), so
//!   About reports the binary a chat would run. Simultaneous probes are shared, and nothing is
//!   cached ([`crate::cli::version`]).
//! * `requiresRestart` is `false`. In the plugin it meant "the IDE must restart before the new
//!   plugin version takes effect" (`bridge.requiresRestart()`); the desktop app has no separate
//!   backend process to restart, and updating the app restarts the app. The key stays because the
//!   UI reads it.
//! * `osInfo` comes from the injectable [`crate::sysinfo::OsProbes`] of the services.
//! * `updatesConfigured` is whether this build has an update feed (offline: nothing is asked), so
//!   the Updates section of About can say so before anyone presses "Check now".
//!
//! The Node handler answers `ACK { status: 'error', error }` (not `ERROR`) when it fails; nothing
//! here can fail, since every probe degrades to a null or a plain OS name.

use super::fields;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::sysinfo;
use serde_json::Value;

/// The engine of the window that asked, from its user agent, else the engine any window reported,
/// else the app's own words for it. About and a bug report name the same.
pub(super) fn client_info(ctx: &Ctx) -> Option<String> {
    ctx.services
        .connections
        .client(&ctx.connection)
        .and_then(|c| c.user_agent)
        .or_else(|| ctx.services.connections.user_agent())
        .as_deref()
        .and_then(sysinfo::format_client_info)
        .or_else(|| {
            let fallback = ctx.services.app.client_info.trim();
            (!fallback.is_empty()).then(|| fallback.to_owned())
        })
}

pub(super) async fn get_version(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request.payload_non_empty_str("workingDir");
    let cli = ctx.services.cli.context(working_dir).await;

    let (cli_version, os_info) = tokio::join!(
        ctx.services.cli.cli_version(&cli),
        sysinfo::os_info(ctx.services.os_probes.as_ref())
    );
    let client_info = client_info(&ctx);

    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("pluginVersion", ctx.services.app.version.clone().into()),
            ("cliVersion", cli_version.map_or(Value::Null, Value::String)),
            // `bridge.requiresRestart()` only ever meant "restart the IDE" (module docs): never here.
            ("requiresRestart", false.into()),
            ("clientInfo", client_info.map_or(Value::Null, Value::String)),
            ("osInfo", os_info.into()),
            (
                "updatesConfigured",
                ctx.services.app_updates.configured().into(),
            ),
        ]),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::sysinfo::OsProbes;
    use crate::testing::{envelope, TestRig};
    use async_trait::async_trait;
    use serde_json::json;
    use std::sync::Arc;

    /// An OS that is the same on every machine.
    struct FixedOs;

    #[async_trait]
    impl OsProbes for FixedOs {
        async fn capture(&self, program: &str, args: &[&str]) -> Option<String> {
            let line = format!("{program} {}", args.join(" "));
            if line.ends_with("/C ver") {
                return Some("Microsoft Windows [Version 10.0.26300.1234]".into());
            }
            if line.contains("ProductName") {
                return Some("    ProductName    REG_SZ    Windows 10 Pro".into());
            }
            if program.ends_with("sw_vers") {
                return Some(
                    "ProductName: macOS\nProductVersion: 26.5.2\nBuildVersion: 25F84\n".into(),
                );
            }
            None
        }

        async fn read_text(&self, _path: &str) -> Option<String> {
            Some("PRETTY_NAME=\"Test Linux 1\"\n".into())
        }
    }

    fn rig_with_fixed_os() -> TestRig {
        let mut rig = TestRig::new();
        // The only holder of the services yet: swap the probes before any router exists.
        Arc::get_mut(&mut rig.services)
            .expect("services are not shared yet")
            .os_probes = Arc::new(FixedOs);
        rig
    }

    fn expected_os() -> &'static str {
        if cfg!(windows) {
            "Windows 11 Pro (10.0.26300)"
        } else if cfg!(target_os = "macos") {
            "macOS 26.5.2 (25F84)"
        } else {
            "Test Linux 1"
        }
    }

    async fn version_ack(rig: &TestRig, payload: serde_json::Value) -> serde_json::Value {
        let router = rig.router();
        router
            .handle("main", envelope("GET_VERSION", Some("v1"), payload))
            .await;
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .unwrap()
    }

    #[tokio::test]
    async fn answers_with_the_field_names_about_reads() {
        let rig = rig_with_fixed_os();
        // The cliPath names a file that does not exist: the version is null, the rest is fixed.
        let project = rig.project_dir("p");
        rig.set_cli_path(
            &std::path::Path::new(&project)
                .join("missing-claude.exe")
                .to_string_lossy(),
        );
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("CLIENT_INFO", None, json!({ "userAgent": "Mozilla/5.0 AppleWebKit/537.36 Chrome/141.0.0.0 Safari/537.36 Edg/141.0.3537.71" })),
            )
            .await;
        router
            .handle(
                "main",
                envelope("GET_VERSION", Some("v1"), json!({ "workingDir": project })),
            )
            .await;

        let ack = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .unwrap();
        let keys: Vec<_> = ack.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            vec![
                "requestId",
                "status",
                "pluginVersion",
                "cliVersion",
                "requiresRestart",
                "clientInfo",
                "osInfo",
                "updatesConfigured"
            ]
        );
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["pluginVersion"], "0.0.0-test");
        assert_eq!(ack["requiresRestart"], false);
        assert_eq!(ack["clientInfo"], "Edge 141.0.3537.71");
        assert_eq!(ack["osInfo"], expected_os());
        assert!(ack["cliVersion"].is_null());
        // A host with no updater (the rig's) has no update feed.
        assert_eq!(ack["updatesConfigured"], false);
    }

    #[tokio::test]
    async fn about_learns_that_the_build_has_an_update_feed_without_asking_it() {
        let rig = rig_with_fixed_os();
        rig.host
            .set_updater(crate::testing::UpdaterScript::default());
        let ack = version_ack(&rig, json!({})).await;
        assert_eq!(ack["updatesConfigured"], true);
        assert!(rig.host.calls().is_empty(), "no check is made to find out");
    }

    #[tokio::test]
    async fn without_a_user_agent_the_client_info_is_the_apps_own() {
        let rig = rig_with_fixed_os();
        let ack = version_ack(&rig, json!({})).await;
        assert_eq!(ack["clientInfo"], "AI Bridge Desktop (test)");
    }
}
