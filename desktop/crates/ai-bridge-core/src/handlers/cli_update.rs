//! `GET_CLI_UPDATE_INFO` (`getCliUpdateInfo.ts`), `UPDATE_CLI` (`updateCli.ts`) and
//! `PROBE_FABLE_AVAILABILITY` (`probeFableAvailability.ts`). The logic lives in
//! [`crate::cli_update`]; these are the message shapes.
//!
//! * `GET_CLI_UPDATE_INFO` answers `ACK { requestId, status: 'ok', cliVersion, packageManager,
//!   updateMode, stable, latest, updatable }`. Node's error branch
//!   (`{ status: 'error', packageManager: 'unknown', updateMode: 'none', updatable: false, error }`)
//!   guarded a throw that nothing in it can produce any more: every lookup degrades to a null.
//! * `UPDATE_CLI { version? }` answers `ACK { status: 'ok', newVersion }` or
//!   `ACK { status: 'error', error }`, never `ERROR`.
//! * `PROBE_FABLE_AVAILABILITY { workingDir?, force? }` answers `ACK { status: 'ok', available,
//!   checkedAt, fromCache }`; the probe fails closed, so it has no error branch.
//!
//! All three read the CLI the request's project configures (`workingDir`, else the global
//! settings), as the Node handlers did through `Claude.applyConfigDir`.

use super::fields;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;
use std::sync::Arc;

pub(super) async fn get_cli_update_info(ctx: Ctx, request: Envelope) -> HandlerResult {
    let services = &ctx.services;
    let context = services
        .cli
        .context(request.payload_non_empty_str("workingDir"))
        .await;
    let info = services
        .cli_update
        .info(&services.cli, &context, services.paths.home())
        .await;

    let mut ack = fields([("status", "ok".into())]);
    ack.extend(info.to_fields());
    ctx.ack(&request, ack);
    Ok(())
}

/// `(message.payload as { version?: string })?.version ?? null`, as the text a template literal
/// would make of it.
fn requested_version(request: &Envelope) -> Option<String> {
    match request.payload_value("version")? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

pub(super) async fn update_cli(ctx: Ctx, request: Envelope) -> HandlerResult {
    let services = &ctx.services;
    // An update of the app is being installed: the package manager would be cut off midway. The
    // updater checks again once it holds its lock (an update that waited behind another).
    if services.install_gate.is_up() {
        ctx.ack(&request, crate::app_update::refusal_fields());
        return Ok(());
    }
    let version = requested_version(&request);
    let context = services
        .cli
        .context(request.payload_non_empty_str("workingDir"))
        .await;
    // The window that asked may close while its update waits behind another one.
    let asked_by = ctx.connection.clone();
    let connected = Arc::clone(&services.connections);
    let gone = async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if !connected.contains(&asked_by) {
                return;
            }
        }
    };
    let result = services
        .cli_update
        .update(
            &services.cli,
            &context,
            services.paths.home(),
            version.as_deref(),
            gone,
        )
        .await;

    match result {
        Ok(new_version) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("newVersion", new_version.map_or(Value::Null, Value::String)),
            ]),
        ),
        Err(message) => ctx.ack(
            &request,
            fields([("status", "error".into()), ("error", message.into())]),
        ),
    }
    Ok(())
}

/// JavaScript truthiness of a payload value (`!opts?.force`).
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

pub(super) async fn probe_fable_availability(ctx: Ctx, request: Envelope) -> HandlerResult {
    let services = &ctx.services;
    let working_dir = request.payload_non_empty_str("workingDir");
    let force = truthy(request.payload_value("force"));
    let context = services.cli.context(working_dir).await;
    let result = services
        .cli_update
        .fable_availability(&services.cli, &context, working_dir, force)
        .await;

    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("available", result.available.into()),
            ("checkedAt", result.checked_at.into()),
            ("fromCache", result.from_cache.into()),
        ]),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Platform;
    use crate::cli_update::plan::{DistTags, UpdateCommand};
    use crate::cli_update::{RunnerError, UpdateOutput, UpdateRunner};
    use crate::testing::{envelope, TestRig};
    use async_trait::async_trait;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    /// An updater that never leaves the process: fixed dist-tags, a scripted outcome, and a record
    /// of what it was asked to run.
    struct ScriptedRunner {
        tags: DistTags,
        outcome: Mutex<Result<UpdateOutput, RunnerError>>,
        ran: Mutex<Vec<UpdateCommand>>,
        tag_lookups: Mutex<usize>,
    }

    impl ScriptedRunner {
        fn new(outcome: Result<UpdateOutput, RunnerError>) -> Arc<Self> {
            Arc::new(Self {
                tags: DistTags {
                    stable: Some("2.1.185".into()),
                    latest: Some("2.1.197".into()),
                },
                outcome: Mutex::new(outcome),
                ran: Mutex::default(),
                tag_lookups: Mutex::new(0),
            })
        }
    }

    #[async_trait]
    impl UpdateRunner for ScriptedRunner {
        async fn dist_tags(&self) -> DistTags {
            *self.tag_lookups.lock().unwrap() += 1;
            self.tags.clone()
        }

        async fn run(
            &self,
            _context: &crate::cli::CliContext,
            command: &UpdateCommand,
        ) -> Result<UpdateOutput, RunnerError> {
            self.ran.lock().unwrap().push(command.clone());
            self.outcome.lock().unwrap().clone()
        }
    }

    fn ok_output() -> Result<UpdateOutput, RunnerError> {
        Ok(UpdateOutput {
            ok: true,
            output: "added 1 package".into(),
        })
    }

    fn rig_with(runner: Arc<ScriptedRunner>) -> TestRig {
        let rig = TestRig::new();
        rig.services.cli_update.set_runner(runner);
        rig
    }

    /// A project whose `cliPath` is a file at `relative` under the rig's home, so the install
    /// method is read from where the CLI "lives".
    fn project_with_cli(rig: &TestRig, relative: &str) -> String {
        let cli = rig.paths.home().join(relative);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let project = rig.project_dir("proj");
        rig.set_cli_path(&cli.to_string_lossy());
        project
    }

    async fn ask(rig: &TestRig, kind: &str, payload: Value) -> Value {
        let router = rig.router();
        router
            .handle("main", envelope(kind, Some("r1"), payload))
            .await;
        // The newest answer: a test may ask more than once.
        rig.sink
            .sent_to("main")
            .into_iter()
            .rev()
            .find(|e| e.kind == "ACK" || e.kind == "ERROR")
            .expect("an answer")
            .payload
            .unwrap()
    }

    fn keys(ack: &Value) -> Vec<&str> {
        ack.as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    }

    #[tokio::test]
    async fn an_install_with_no_update_path_skips_the_registry_and_offers_nothing() {
        let runner = ScriptedRunner::new(ok_output());
        let rig = rig_with(runner.clone());
        // /usr/bin is "somebody else's" install: no method can be told.
        let project = project_with_cli(&rig, "usr/bin/claude.exe");
        let ack = ask(
            &rig,
            "GET_CLI_UPDATE_INFO",
            json!({ "workingDir": project }),
        )
        .await;

        assert_eq!(
            keys(&ack),
            [
                "requestId",
                "status",
                "cliVersion",
                "packageManager",
                "updateMode",
                "stable",
                "latest",
                "updatable"
            ]
        );
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["packageManager"], "unknown");
        assert_eq!(ack["updateMode"], "none");
        assert!(ack["stable"].is_null() && ack["latest"].is_null());
        assert_eq!(ack["updatable"], false);
        assert_eq!(*runner.tag_lookups.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn an_npm_install_looks_the_versions_up() {
        let runner = ScriptedRunner::new(ok_output());
        let rig = rig_with(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let ack = ask(
            &rig,
            "GET_CLI_UPDATE_INFO",
            json!({ "workingDir": project }),
        )
        .await;
        assert_eq!(ack["packageManager"], "npm");
        assert_eq!(ack["updateMode"], "versioned");
        assert_eq!(ack["stable"], "2.1.185");
        assert_eq!(ack["latest"], "2.1.197");
        // The scripted CLI file prints no version, so there is nothing to compare with.
        assert!(ack["cliVersion"].is_null());
        assert_eq!(ack["updatable"], false);
        assert_eq!(*runner.tag_lookups.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn an_update_runs_the_command_of_the_install_method_with_the_requested_version() {
        let runner = ScriptedRunner::new(ok_output());
        let rig = rig_with(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let ack = ask(
            &rig,
            "UPDATE_CLI",
            json!({ "workingDir": project, "version": "2.1.185" }),
        )
        .await;
        assert_eq!(keys(&ack), ["requestId", "status", "newVersion"]);
        assert_eq!(ack["status"], "ok");
        assert!(ack["newVersion"].is_null());
        let ran = runner.ran.lock().unwrap();
        assert_eq!(ran.len(), 1);
        assert_eq!(ran[0].command, "npm");
        assert_eq!(
            ran[0].args,
            ["install", "-g", "@anthropic-ai/claude-code@2.1.185"]
        );
    }

    #[tokio::test]
    async fn a_simple_install_ignores_the_version() {
        let runner = ScriptedRunner::new(ok_output());
        let rig = rig_with(runner.clone());
        let project = project_with_cli(&rig, ".local/bin/claude.exe");
        let ack = ask(
            &rig,
            "UPDATE_CLI",
            json!({ "workingDir": project, "version": "2.1.185" }),
        )
        .await;
        assert_eq!(ack["status"], "ok");
        let ran = runner.ran.lock().unwrap();
        assert_eq!(ran[0].command, "claude");
        assert_eq!(ran[0].args, ["update"]);
    }

    /// An updater that stays inside `run` until it is let go, so a second update has to queue.
    #[derive(Default)]
    struct GatedRunner {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
        ran: Mutex<usize>,
    }

    #[async_trait]
    impl UpdateRunner for GatedRunner {
        async fn dist_tags(&self) -> DistTags {
            DistTags::default()
        }

        async fn run(
            &self,
            _context: &crate::cli::CliContext,
            _command: &UpdateCommand,
        ) -> Result<UpdateOutput, RunnerError> {
            *self.ran.lock().unwrap() += 1;
            self.entered.notify_one();
            self.release.notified().await;
            ok_output()
        }
    }

    type Outcome = Result<Option<String>, String>;

    /// An update through the service with the given `abandoned`, on a task.
    fn start_update(
        rig: &TestRig,
        context: &crate::cli::CliContext,
        abandoned: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> tokio::task::JoinHandle<Outcome> {
        let (services, context) = (rig.services.clone(), context.clone());
        tokio::spawn(async move {
            services
                .cli_update
                .update(
                    &services.cli,
                    &context,
                    services.paths.home(),
                    Some("2.1.185"),
                    abandoned,
                )
                .await
        })
    }

    // The page stops waiting for an install after five minutes, and the window may be closed
    // sooner. An update that is still queued then must not run later, unseen.
    #[tokio::test(start_paused = true)]
    async fn an_update_queued_behind_another_is_dropped_when_its_window_is_gone() {
        let runner = Arc::new(GatedRunner::default());
        let rig = TestRig::new();
        rig.services.cli_update.set_runner(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let context = rig.services.cli.context(Some(&project)).await;

        let first = start_update(&rig, &context, std::future::pending());
        runner.entered.notified().await;
        let (gone, window_closed) = tokio::sync::oneshot::channel::<()>();
        let second = start_update(&rig, &context, async move {
            let _ = window_closed.await;
        });
        tokio::task::yield_now().await;
        gone.send(()).unwrap();

        let outcome = second.await.unwrap();
        assert!(outcome.unwrap_err().contains("nobody was waiting"));
        // Let the first one finish: only it ever ran.
        runner.release.notify_one();
        assert!(first.await.unwrap().is_ok());
        assert_eq!(*runner.ran.lock().unwrap(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_queued_longer_than_the_page_waits_is_dropped() {
        let runner = Arc::new(GatedRunner::default());
        let rig = TestRig::new();
        rig.services.cli_update.set_runner(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let context = rig.services.cli.context(Some(&project)).await;

        let first = start_update(&rig, &context, std::future::pending());
        runner.entered.notified().await;
        let second = start_update(&rig, &context, std::future::pending());

        // The clock is paused and moves when every task is waiting: the first sits in its update
        // for ever, the second gives up when the five minutes are over.
        let outcome = second.await.unwrap();
        assert!(outcome.unwrap_err().contains("still running"));
        runner.release.notify_one();
        assert!(first.await.unwrap().is_ok());
        assert_eq!(*runner.ran.lock().unwrap(), 1);
    }

    // The update that has started is never cut short by its window closing.
    #[tokio::test(start_paused = true)]
    async fn an_update_that_has_started_runs_to_its_end_whatever_happens_to_its_window() {
        let runner = Arc::new(GatedRunner::default());
        let rig = TestRig::new();
        rig.services.cli_update.set_runner(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let context = rig.services.cli.context(Some(&project)).await;

        let (gone, window_closed) = tokio::sync::oneshot::channel::<()>();
        let only = start_update(&rig, &context, async move {
            let _ = window_closed.await;
        });
        runner.entered.notified().await;
        // Nobody listens for the window any more once the update has started: the send finds no one.
        let _ = gone.send(());
        tokio::task::yield_now().await;
        runner.release.notify_one();

        assert!(only.await.unwrap().is_ok());
    }

    // The installer of an app update ends the process, and the package manager with it: a
    // half-written global `claude` is what that leaves behind.
    #[tokio::test(start_paused = true)]
    async fn an_app_update_is_busy_while_a_cli_update_runs_and_only_then() {
        let runner = Arc::new(GatedRunner::default());
        let rig = TestRig::new();
        rig.services.cli_update.set_runner(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let context = rig.services.cli.context(Some(&project)).await;
        assert!(!crate::app_update::is_busy(&rig.services));

        let first = start_update(&rig, &context, std::future::pending());
        runner.entered.notified().await;
        assert!(crate::app_update::is_busy(&rig.services));
        // It is named, and "Install anyway" does not cover it.
        for allow in [false, true] {
            assert_eq!(
                crate::app_update::busy_reason(&rig.services, allow),
                Some(crate::app_update::BusyReason::CliUpdate)
            );
        }

        runner.release.notify_one();
        assert!(first.await.unwrap().is_ok());
        assert!(!crate::app_update::is_busy(&rig.services));
    }

    #[tokio::test]
    async fn an_unknown_install_is_refused_without_running_anything() {
        let runner = ScriptedRunner::new(ok_output());
        let rig = rig_with(runner.clone());
        let project = project_with_cli(&rig, "usr/bin/claude.exe");
        let ack = ask(&rig, "UPDATE_CLI", json!({ "workingDir": project })).await;
        assert_eq!(keys(&ack), ["requestId", "status", "error"]);
        assert_eq!(ack["status"], "error");
        assert_eq!(
            ack["error"],
            "This install method (unknown) has no automatic update path. Update it the way you installed it."
        );
        assert!(runner.ran.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_permission_failure_hands_the_user_the_exact_command() {
        let runner = ScriptedRunner::new(Ok(UpdateOutput {
            ok: false,
            output: "npm ERR! code EACCES".into(),
        }));
        let rig = rig_with(runner);
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let ack = ask(
            &rig,
            "UPDATE_CLI",
            json!({ "workingDir": project, "version": "2.1.185" }),
        )
        .await;
        assert_eq!(ack["status"], "error");
        let error = ack["error"].as_str().unwrap();
        let hint = "npm install -g @anthropic-ai/claude-code@2.1.185";
        let command = if Platform::current() == Platform::Windows {
            hint.to_owned()
        } else {
            format!("sudo {hint}")
        };
        assert!(error.contains(&command), "{error}");
        assert!(error.contains("(original error: npm ERR! code EACCES)"));
    }

    #[tokio::test]
    async fn any_other_failure_reports_what_the_command_printed_or_a_fixed_text() {
        let runner = ScriptedRunner::new(Ok(UpdateOutput {
            ok: false,
            output: "npm ERR! network".into(),
        }));
        let rig = rig_with(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");
        let ack = ask(&rig, "UPDATE_CLI", json!({ "workingDir": project })).await;
        assert_eq!(ack["error"], "npm ERR! network");

        *runner.outcome.lock().unwrap() = Ok(UpdateOutput {
            ok: false,
            output: String::new(),
        });
        let ack = ask(&rig, "UPDATE_CLI", json!({ "workingDir": project })).await;
        assert_eq!(ack["error"], "Update command failed");

        *runner.outcome.lock().unwrap() = Err(RunnerError("cannot pass that argument".into()));
        let ack = ask(&rig, "UPDATE_CLI", json!({ "workingDir": project })).await;
        assert_eq!(ack["status"], "error");
        assert_eq!(ack["error"], "cannot pass that argument");
    }

    #[test]
    fn the_requested_version_is_a_string_or_a_number_and_nothing_else() {
        let version = |payload: Value| requested_version(&envelope("UPDATE_CLI", None, payload));
        assert_eq!(
            version(json!({ "version": "2.1.0" })).as_deref(),
            Some("2.1.0")
        );
        assert_eq!(version(json!({ "version": 5 })).as_deref(), Some("5"));
        assert_eq!(version(json!({ "version": null })), None);
        assert_eq!(version(json!({ "version": true })), None);
        assert_eq!(version(json!({})), None);
    }

    #[test]
    fn force_follows_javascript_truthiness() {
        assert!(truthy(Some(&json!(true))));
        assert!(truthy(Some(&json!(1))));
        assert!(truthy(Some(&json!("yes"))));
        assert!(truthy(Some(&json!({}))));
        assert!(!truthy(Some(&json!(false))));
        assert!(!truthy(Some(&json!(0))));
        assert!(!truthy(Some(&json!(""))));
        assert!(!truthy(Some(&Value::Null)));
        assert!(!truthy(None));
    }
    /// An updater that takes a while and notes how many runs overlapped.
    struct SlowRunner {
        active: std::sync::atomic::AtomicUsize,
        overlapped: std::sync::atomic::AtomicUsize,
        runs: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl UpdateRunner for SlowRunner {
        async fn dist_tags(&self) -> DistTags {
            DistTags::default()
        }

        async fn run(
            &self,
            _context: &crate::cli::CliContext,
            _command: &UpdateCommand,
        ) -> Result<UpdateOutput, RunnerError> {
            use std::sync::atomic::Ordering::SeqCst;
            if self.active.fetch_add(1, SeqCst) > 0 {
                self.overlapped.fetch_add(1, SeqCst);
            }
            self.runs.fetch_add(1, SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            self.active.fetch_sub(1, SeqCst);
            ok_output()
        }
    }

    // Two package-manager runs over the same global folder corrupt each other: the second request
    // waits for the first and then runs (the module docs of `cli_update`).
    #[tokio::test]
    async fn updates_run_one_at_a_time_and_a_second_request_runs_after_the_first() {
        use std::sync::atomic::Ordering::SeqCst;
        let rig = TestRig::new();
        let runner = Arc::new(SlowRunner {
            active: Default::default(),
            overlapped: Default::default(),
            runs: Default::default(),
        });
        rig.services.cli_update.set_runner(runner.clone());
        let project = project_with_cli(&rig, "AppData/Roaming/npm/claude.exe");

        let router = rig.router();
        let (first, second) = tokio::join!(
            router.handle(
                "main",
                envelope("UPDATE_CLI", Some("r1"), json!({ "workingDir": project })),
            ),
            router.handle(
                "main",
                envelope("UPDATE_CLI", Some("r2"), json!({ "workingDir": project })),
            ),
        );
        let _ = (first, second);

        assert_eq!(
            runner.runs.load(SeqCst),
            2,
            "both requests were answered by a run"
        );
        assert_eq!(runner.overlapped.load(SeqCst), 0, "the runs overlapped");
        let acks = rig.sink.sent_to("main");
        assert_eq!(acks.len(), 2);
        assert!(acks
            .iter()
            .all(|ack| ack.payload.as_ref().unwrap()["status"] == "ok"));
    }

    #[tokio::test]
    async fn every_message_of_this_part_has_a_handler() {
        let rig = TestRig::new();
        let router = rig.router();
        for kind in [
            crate::MessageType::GET_CLI_UPDATE_INFO,
            crate::MessageType::UPDATE_CLI,
            crate::MessageType::PROBE_FABLE_AVAILABILITY,
            crate::MessageType::GET_WINDOWS_USER_ENV,
            crate::MessageType::SAVE_WINDOWS_USER_ENV,
            crate::MessageType::TEST_CONNECTION,
        ] {
            assert!(router.is_registered(kind), "{kind}");
        }
    }
}
