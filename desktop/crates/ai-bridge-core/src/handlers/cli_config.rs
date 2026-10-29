//! `GET_CLI_CONFIG` (`getCliConfig.ts`) and `GET_DETECTED_CLI_PATH` (`getDetectedCliPath.ts`).
//!
//! * `GET_CLI_CONFIG { workingDir?, refresh? }` answers
//!   `ACK { requestId, status: 'ok', controlResponse }`: the CLI's `initialize` `control_response`
//!   exactly as the CLI printed it, or `null` when the CLI is not available (the UI then shows no
//!   catalogue). A failure is `ACK { status: 'error', error }`, not `ERROR`, as in Node. Without a
//!   `workingDir` the process's current directory is used, as `process.cwd()` was.
//! * `GET_DETECTED_CLI_PATH` answers `ACK { requestId, path }`: the file the lookup finds for the
//!   configured command (`path: null` when it finds nothing). It has no failure path of its own: an
//!   error would reach the client as `ERROR`, the Node handler had no `try` either.
//!
//! The catalogue of the runtime new chats start on is loaded (`harness` setting): `claude`, or an
//! ACP runtime, which answers the same `initialize` through its bridge in the same shape (see
//! `cli::load_cli_config`; the harness is started as `harness::launch` says).

use super::fields;
use crate::cli::{CliContext, HarnessProbe, LoadCliConfigOptions};
use crate::harness::launch::{agent_tools_program, harness_launch};
use crate::harness::locator::harness_command_env;
use crate::paths::Paths;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{Map, Value};

/// The runtime new chats start on: an ACP harness if the setting names one, else Claude.
fn configured_harness(settings: &Map<String, Value>) -> String {
    settings
        .get("harness")
        .and_then(Value::as_str)
        .filter(|h| crate::harness::is_acp_harness(h))
        .unwrap_or(crate::cli::load_cli_config::DEFAULT_HARNESS)
        .to_owned()
}

/// How the catalogue probe starts the bridge of an ACP runtime: the same flags as the Claude probe,
/// the model in the environment, and the command the harness was found as. `None` for Claude.
fn harness_probe(paths: &Paths, context: &CliContext, harness: &str) -> Option<HarnessProbe> {
    if !crate::harness::is_acp_harness(harness) {
        return None;
    }
    let launch = harness_launch(
        harness,
        &crate::cli::load_cli_config::probe_args(),
        &agent_tools_program(&context.env),
    );
    let mut env = launch.env;
    env.extend(harness_command_env(
        paths,
        harness,
        &context.settings,
        &context.env,
    ));
    Some(HarnessProbe {
        program: launch.command,
        args: launch.args,
        env,
    })
}

/// `ACK { requestId, status: "error", error }`: where the Node handler's `catch` answered.
fn error_ack(ctx: &Ctx, request: &Envelope, message: impl std::fmt::Display) {
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("error", message.to_string().into()),
        ]),
    );
}

/// `workingDir || process.cwd()` - the only choice `getCliConfig.ts` makes. Nothing else in it or in
/// `loadCliConfig.ts` selects a directory (the probe runs in exactly the `cwd` it is given; the
/// project root the plugin's launcher passed in `AI_BRIDGE_RUNTIME_SCOPE` only chose which catalogue
/// to warm at startup, and the page always sends its own `workingDir`). `process.cwd()` throws when
/// the directory is gone, and the `try` around the handler answered that as an error ack; a
/// directory the app cannot read is not turned into an empty path to probe in.
fn probe_dir(
    requested: Option<&str>,
    current: std::io::Result<std::path::PathBuf>,
) -> Result<String, std::io::Error> {
    match requested {
        Some(dir) => Ok(dir.to_owned()),
        None => current.map(|dir| dir.to_string_lossy().into_owned()),
    }
}

pub(super) async fn get_cli_config(ctx: Ctx, request: Envelope) -> HandlerResult {
    let settings = ctx
        .services
        .settings
        .read_merged(request.payload_non_empty_str("workingDir"))
        .await;
    let selected = request
        .payload_str("harness")
        .filter(|h| crate::harness::is_harness_id(h))
        .map(str::to_owned)
        .unwrap_or_else(|| {
            settings
                .settings
                .get("harness")
                .and_then(Value::as_str)
                .unwrap_or("claude")
                .to_owned()
        });
    let native = selected == "native";
    if native {
        let profile = ctx.services.native.config.get().unwrap_or(Value::Null);
        let models=profile["model"].as_str().filter(|s|!s.is_empty()).map(|m|serde_json::json!([{"value":m,"displayName":m,"description":"Configured native model"}])).unwrap_or(serde_json::json!([]));
        let response = serde_json::json!({"type":"control_response","response":{"subtype":"success","response":{"models":models,"commands":[],"capabilities":crate::engine::capabilities("native")}}});
        ctx.ack(
            &request,
            fields([("status", "ok".into()), ("controlResponse", response)]),
        );
        return Ok(());
    }
    let refresh = request.payload_bool("refresh") == Some(true);
    let cwd = match probe_dir(
        request.payload_non_empty_str("workingDir"),
        std::env::current_dir(),
    ) {
        Ok(dir) => dir,
        Err(error) => {
            tracing::error!(%error, "Failed to load CLI config");
            error_ack(&ctx, &request, error);
            return Ok(());
        }
    };
    tracing::info!(cwd = %cwd, refresh, "Loading CLI config");

    let cli = &ctx.services.cli;
    let context = cli.context(Some(&cwd)).await;
    // The catalogue depends on who is signed in, so a change of account forgets it
    // (`CliConfigCache::forget`, called by the watch). The file is the one for the config dir applied
    // now; named on every load, watched once.
    ctx.services
        .account_watch
        .watch(&crate::account_watch::global_config_file(
            context.config_dir.as_deref(),
            ctx.services.paths.home(),
        ));
    let harness = if crate::harness::is_harness_id(&selected) {
        selected
    } else {
        configured_harness(&context.settings)
    };
    let harness_probe = harness_probe(&ctx.services.paths, &context, &harness);
    let control_response = cli
        .load_cli_config(
            &context,
            &cwd,
            LoadCliConfigOptions {
                refresh,
                harness,
                harness_probe,
                timeout: None,
            },
        )
        .await;
    if control_response.is_some() {
        tracing::info!("CLI config loaded");
    } else {
        tracing::info!("CLI config: null (CLI may not be available)");
    }

    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("controlResponse", control_response.unwrap_or(Value::Null)),
        ]),
    );
    Ok(())
}

pub(super) async fn get_detected_cli_path(ctx: Ctx, request: Envelope) -> HandlerResult {
    let context = ctx
        .services
        .cli
        .context(request.payload_non_empty_str("workingDir"))
        .await;
    let path = context.which().map_or(Value::Null, |p| {
        Value::String(p.to_string_lossy().into_owned())
    });
    ctx.ack(&request, fields([("path", path)]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    #[test]
    fn only_acp_harnesses_change_the_runtime() {
        assert_eq!(configured_harness(&Map::new()), "claude");
        for (setting, expected) in [
            ("claude", "claude"),
            ("opencode", "opencode"),
            ("deepseek", "deepseek"),
            ("bogus", "claude"),
        ] {
            let settings = json!({ "harness": setting });
            assert_eq!(configured_harness(settings.as_object().unwrap()), expected);
        }
        let not_text = json!({ "harness": 3 });
        assert_eq!(configured_harness(not_text.as_object().unwrap()), "claude");
    }

    #[test]
    fn the_probe_runs_where_the_request_says_and_else_in_the_process_directory() {
        use std::io::{Error, ErrorKind};
        use std::path::PathBuf;
        let here = || Ok(PathBuf::from("/app/here"));
        assert_eq!(probe_dir(Some("/work/proj"), here()).unwrap(), "/work/proj");
        assert_eq!(
            probe_dir(None, here()).unwrap(),
            PathBuf::from("/app/here").to_string_lossy()
        );
        // The request's directory wins even when the process directory is unusable.
        let gone = || Err(Error::new(ErrorKind::NotFound, "cwd is gone"));
        assert_eq!(probe_dir(Some("/work/proj"), gone()).unwrap(), "/work/proj");
        // No directory at all is an error ack, not a probe in an empty path.
        assert_eq!(
            probe_dir(None, gone()).unwrap_err().to_string(),
            "cwd is gone"
        );
    }

    async fn ack_of(rig: &TestRig, kind: &str, payload: Value) -> Value {
        let router = rig.router();
        router
            .handle("main", envelope(kind, Some("r1"), payload))
            .await;
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "ACK")
            .expect("an ACK")
            .payload
            .unwrap()
    }

    #[tokio::test]
    async fn the_detected_path_is_the_file_the_configured_command_resolves_to() {
        let rig = TestRig::new();
        let project = rig.project_dir("p");
        let program = std::path::Path::new(&project).join(if cfg!(windows) {
            "my-claude.exe"
        } else {
            "my-claude"
        });
        std::fs::write(&program, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        rig.set_cli_path(&program.to_string_lossy());
        let ack = ack_of(
            &rig,
            "GET_DETECTED_CLI_PATH",
            json!({ "workingDir": project }),
        )
        .await;
        assert_eq!(ack["requestId"], "r1");
        assert_eq!(ack["path"], program.to_string_lossy().as_ref());
        assert_eq!(
            ack.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["requestId", "path"]
        );
    }

    #[tokio::test]
    async fn the_detected_path_is_null_when_nothing_is_found() {
        let rig = TestRig::new();
        let project = rig.project_dir("p");
        rig.set_cli_path(
            &std::path::Path::new(&project)
                .join("missing-claude.exe")
                .to_string_lossy(),
        );
        let ack = ack_of(
            &rig,
            "GET_DETECTED_CLI_PATH",
            json!({ "workingDir": project }),
        )
        .await;
        assert!(ack["path"].is_null());
    }

    #[tokio::test]
    async fn an_unavailable_cli_is_a_null_control_response_not_an_error() {
        let rig = TestRig::new();
        let project = rig.project_dir("p");
        rig.set_cli_path(
            &std::path::Path::new(&project)
                .join("missing-claude.exe")
                .to_string_lossy(),
        );
        let ack = ack_of(&rig, "GET_CLI_CONFIG", json!({ "workingDir": project })).await;
        assert_eq!(ack["status"], "ok");
        assert!(ack["controlResponse"].is_null());
        assert_eq!(
            ack.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["requestId", "status", "controlResponse"]
        );
    }
}
