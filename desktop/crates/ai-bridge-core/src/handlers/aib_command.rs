//! The `aib` command from Settings: `GET_AIB_COMMAND`, `INSTALL_AIB_COMMAND` and
//! `UNINSTALL_AIB_COMMAND`. The command is the built-in agent from a console (`aib -p "..."`, the
//! helper's `run`); putting it where a terminal finds it is the Host's work
//! ([`crate::host::Host::install_aib_command`]), because it changes the user's own environment. Each
//! answers `ACK { available, installed, location, folderMissingFromPath }`, or `ERROR` with the reason.
//! A paired device never reaches these: the transport refuses them ([`crate::remote::refusal`]).

use crate::host::{AibCommand, HostResult};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::{Map, Value};

fn answer(ctx: &Ctx, request: &Envelope, outcome: HostResult<AibCommand>) {
    match outcome.map(serde_json::to_value) {
        Ok(Ok(Value::Object(state))) => ctx.ack(request, state),
        Ok(Ok(_)) => ctx.ack(request, Map::new()),
        Ok(Err(error)) => ctx.error(request, error),
        Err(error) => ctx.error(request, error),
    }
}

pub(super) async fn get_aib_command(ctx: Ctx, request: Envelope) -> HandlerResult {
    let outcome = ctx.services.host.aib_command().await;
    answer(&ctx, &request, outcome);
    Ok(())
}

pub(super) async fn install_aib_command(ctx: Ctx, request: Envelope) -> HandlerResult {
    let outcome = ctx.services.host.install_aib_command().await;
    if let Err(error) = &outcome {
        tracing::warn!("installing the aib command failed: {error}");
    }
    answer(&ctx, &request, outcome);
    Ok(())
}

pub(super) async fn uninstall_aib_command(ctx: Ctx, request: Envelope) -> HandlerResult {
    let outcome = ctx.services.host.uninstall_aib_command().await;
    if let Err(error) = &outcome {
        tracing::warn!("removing the aib command failed: {error}");
    }
    answer(&ctx, &request, outcome);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::host::AibCommand;
    use crate::testing::{envelope, HostCall, TestRig};
    use serde_json::json;

    fn answer(rig: &TestRig, id: &str) -> (String, serde_json::Value) {
        let sent = rig.sink.sent_to("main");
        let found = sent
            .iter()
            .find(|e| e.request_id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("no answer to {id}"));
        (
            found.kind.clone(),
            found.payload.clone().unwrap_or_default(),
        )
    }

    #[tokio::test]
    async fn a_host_without_the_command_says_so() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("GET_AIB_COMMAND", Some("r0"), json!({})))
            .await;
        router
            .handle(
                "main",
                envelope("INSTALL_AIB_COMMAND", Some("r1"), json!({})),
            )
            .await;
        let (kind, state) = answer(&rig, "r0");
        assert_eq!(kind, "ACK");
        assert_eq!(state["available"], false);
        assert_eq!(state["installed"], false);
        assert_eq!(state["location"], json!(null));
        assert_eq!(state["folderMissingFromPath"], false);
        let (kind, error) = answer(&rig, "r1");
        assert_eq!(kind, "ERROR");
        assert!(error.to_string().contains("has no aib command"), "{error}");
    }

    #[tokio::test]
    async fn install_and_uninstall_answer_the_new_state() {
        let rig = TestRig::new();
        rig.host.set_aib_command(AibCommand {
            available: true,
            installed: false,
            location: Some("C:\\AI Bridge\\bin".into()),
            folder_missing_from_path: false,
        });
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("INSTALL_AIB_COMMAND", Some("r1"), json!({})),
            )
            .await;
        router
            .handle(
                "main",
                envelope("UNINSTALL_AIB_COMMAND", Some("r2"), json!({})),
            )
            .await;
        let (kind, state) = answer(&rig, "r1");
        assert_eq!(kind, "ACK");
        assert_eq!(state["installed"], true);
        assert_eq!(state["location"], "C:\\AI Bridge\\bin");
        let (kind, state) = answer(&rig, "r2");
        assert_eq!(kind, "ACK");
        assert_eq!(state["installed"], false);
        assert_eq!(
            rig.host.calls(),
            vec![HostCall::InstallAibCommand, HostCall::UninstallAibCommand]
        );
    }
}
