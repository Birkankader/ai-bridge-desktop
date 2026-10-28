//! The background-task handlers: `GET_AGENT_TRANSCRIPT`, `WATCH_BACKGROUND_TASK_OUTPUT`,
//! `UNWATCH_BACKGROUND_TASK_OUTPUT` and `FIND_BG_TASK_OUTPUT_PATH`.
//!
//! Ports `getAgentTranscript.ts`, `watchBackgroundTaskOutput.ts`, `findBackgroundTaskOutputPath.ts`
//! (the handler half) and `findBackgroundTaskOutputPathHandler.ts`, with their tests.
//!
//! The answers are Node's, exactly:
//!
//! * `GET_AGENT_TRANSCRIPT` answers `ACK { status: "ok", entries, truncated }`, and its failure is
//!   `ACK { status: "error", error }` (the detail view reads `status`), not `ERROR`. Nothing in
//!   the loader fails - every problem is an empty transcript - so that branch is kept for the
//!   contract only;
//! * `WATCH_BACKGROUND_TASK_OUTPUT` and `UNWATCH_BACKGROUND_TASK_OUTPUT` are fire-and-forget: no
//!   answer, and a request without an `outputFile` does nothing. The first content and every
//!   change arrive as `BACKGROUND_TASK_OUTPUT_CHANGED` pushes;
//! * `FIND_BG_TASK_OUTPUT_PATH` answers `ACK { path }`, `path` being `null` when there is no such
//!   file.
//!
//! The paths a window sends are checked against the Claude config directory of the project the
//! request names (`workingDir`, when the payload has one), else the global one.

use super::fields;
use crate::background::find::find_background_task_output_path;
use crate::background::transcript::load_workflow_agent_transcript;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use serde_json::Value;
use std::path::PathBuf;

/// The Claude config directory a request about background tasks reads under.
async fn claude_config_dir(ctx: &Ctx, request: &Envelope) -> PathBuf {
    ctx.services
        .settings
        .claude_config_dir(request.payload_non_empty_str("workingDir"))
        .await
}

/// `GET_AGENT_TRANSCRIPT { transcriptDir, agentId }`: one workflow agent's transcript, as the CLI
/// wrote it (the newest 2,000 entries at most).
pub(super) async fn get_agent_transcript(ctx: Ctx, request: Envelope) -> HandlerResult {
    let config_dir = claude_config_dir(&ctx, &request).await;
    let result = load_workflow_agent_transcript(
        &config_dir,
        request.payload_str("transcriptDir").unwrap_or(""),
        request.payload_str("agentId").unwrap_or(""),
    )
    .await;
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("entries", Value::Array(result.entries)),
            ("truncated", result.truncated.into()),
        ]),
    );
    Ok(())
}

/// `WATCH_BACKGROUND_TASK_OUTPUT { outputFile }`: this window gets the file's content and then its
/// changes.
pub(super) async fn watch_background_task_output(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(output_file) = request.payload_non_empty_str("outputFile") else {
        return Ok(());
    };
    let background = &ctx.services.background;
    // Recorded before anything is awaited: an UNWATCH that follows closely (the viewer unmounted)
    // must find a watch to withdraw, not race one still being prepared.
    let intent = background.watchers.intend(&ctx.connection, output_file);
    let roots = background.roots(claude_config_dir(&ctx, &request).await);
    background
        .watchers
        .watch_intended(intent, &roots, |window| {
            ctx.services.connections.contains(window)
        });
    Ok(())
}

/// `UNWATCH_BACKGROUND_TASK_OUTPUT { outputFile }`: stop pushing that file to this window.
pub(super) async fn unwatch_background_task_output(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(output_file) = request.payload_non_empty_str("outputFile") else {
        return Ok(());
    };
    ctx.services
        .background
        .watchers
        .unwatch(&ctx.connection, output_file);
    Ok(())
}

/// `FIND_BG_TASK_OUTPUT_PATH { taskId, workingDir }`: where the CLI wrote that task's output.
pub(super) async fn find_background_task_output_path_handler(
    ctx: Ctx,
    request: Envelope,
) -> HandlerResult {
    let path = find_background_task_output_path(
        &ctx.services.background.tmp_base(),
        request.payload_str("taskId").unwrap_or(""),
        request.payload_str("workingDir").unwrap_or(""),
    )
    .await;
    ctx.ack(
        &request,
        fields([(
            "path",
            path.map_or(Value::Null, |path| {
                path.to_string_lossy().into_owned().into()
            }),
        )]),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::protocol::Envelope;
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    async fn ask(rig: &TestRig, kind: &str, id: &str, payload: Value) -> Envelope {
        let before = rig.sink.sent_to("main").len();
        rig.router()
            .handle("main", envelope(kind, Some(id), payload))
            .await;
        let mut sent = rig.sink.sent_to("main").split_off(before);
        assert_eq!(sent.len(), 1, "{kind}: {sent:?}");
        sent.remove(0)
    }

    fn payload(answer: &Envelope) -> Value {
        answer.payload.clone().expect("a payload")
    }

    /// A tmp root of the rig's own, so nothing here reads the machine's.
    fn tmp_root(rig: &TestRig) -> PathBuf {
        let tmp = rig.paths.home().join("tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp = crate::search::fs::real_path(&tmp).unwrap();
        rig.services.background.set_tmp_base(Some(&tmp));
        tmp
    }

    async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn pushes(rig: &TestRig) -> Vec<Value> {
        rig.sink
            .sent_to("main")
            .into_iter()
            .filter(|e| e.kind == "BACKGROUND_TASK_OUTPUT_CHANGED")
            .filter_map(|e| e.payload)
            .collect()
    }

    // --- getAgentTranscript.test.ts ------------------------------------------------------------

    #[tokio::test]
    async fn acks_with_entries_and_truncated_on_success() {
        let rig = TestRig::new();
        let dir = rig
            .paths
            .home()
            .join(".claude/projects/proj-slug/sess-1/subagents/workflows/wf_abc");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("agent-a1.jsonl"),
            format!(
                "{}\n",
                json!({ "type": "user", "uuid": "u1", "extra": { "kept": [1, 2] } })
            ),
        )
        .unwrap();

        let answer = ask(
            &rig,
            "GET_AGENT_TRANSCRIPT",
            "req-1",
            json!({ "transcriptDir": dir.to_string_lossy(), "agentId": "a1" }),
        )
        .await;
        assert_eq!(answer.kind, "ACK");
        assert_eq!(
            payload(&answer),
            json!({
                "requestId": "req-1",
                "status": "ok",
                "entries": [{ "type": "user", "uuid": "u1", "extra": { "kept": [1, 2] } }],
                "truncated": false
            })
        );
    }

    /// A project with a `CLAUDE_CONFIG_DIR` of its own keeps the CLI's transcripts there, and the
    /// window names the project (`workingDir`, which the webview sends with the request): the
    /// directory is allowed for that request and for no other.
    #[tokio::test]
    async fn the_transcripts_of_a_project_with_its_own_config_dir_are_read_for_that_project() {
        let rig = TestRig::new();
        let config = rig.paths.home().join("project-claude");
        let dir = config.join("projects/proj-slug/sess-1/subagents/workflows/wf_abc");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("agent-a1.jsonl"),
            "{\"type\":\"user\",\"uuid\":\"u1\"}\n",
        )
        .unwrap();
        let project = rig.paths.home().join("proj");
        std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
        std::fs::write(
            project.join(".ai-bridge/settings.json"),
            json!({ "env": { "CLAUDE_CONFIG_DIR": config.to_string_lossy() } }).to_string(),
        )
        .unwrap();
        let transcript_dir = dir.to_string_lossy();

        let with_project = ask(
            &rig,
            "GET_AGENT_TRANSCRIPT",
            "req-p",
            json!({ "transcriptDir": transcript_dir, "agentId": "a1", "workingDir": project.to_string_lossy() }),
        )
        .await;
        assert_eq!(
            payload(&with_project)["entries"],
            json!([{ "type": "user", "uuid": "u1" }])
        );

        // Without the project the request falls back to the global directory, under which this
        // path is not allowed: an empty transcript, not an error.
        let without = ask(
            &rig,
            "GET_AGENT_TRANSCRIPT",
            "req-g",
            json!({ "transcriptDir": transcript_dir, "agentId": "a1" }),
        )
        .await;
        assert_eq!(payload(&without)["entries"], json!([]));
        assert_eq!(payload(&without)["status"], "ok");
    }

    #[tokio::test]
    async fn defaults_missing_transcript_dir_and_agent_id_to_an_empty_transcript() {
        let rig = TestRig::new();
        let answer = ask(&rig, "GET_AGENT_TRANSCRIPT", "req-3", json!({})).await;
        assert_eq!(answer.kind, "ACK");
        assert_eq!(
            payload(&answer),
            json!({ "requestId": "req-3", "status": "ok", "entries": [], "truncated": false })
        );
    }

    #[tokio::test]
    async fn a_transcript_dir_outside_the_projects_root_is_empty_not_an_error() {
        let rig = TestRig::new();
        std::fs::create_dir_all(rig.paths.home().join(".claude/projects")).unwrap();
        let outside = rig.paths.home().join("elsewhere");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("agent-a1.jsonl"), "{\"type\":\"user\"}\n").unwrap();
        let answer = ask(
            &rig,
            "GET_AGENT_TRANSCRIPT",
            "req-4",
            json!({ "transcriptDir": outside.to_string_lossy(), "agentId": "a1" }),
        )
        .await;
        assert_eq!(payload(&answer)["entries"], json!([]));
        assert_eq!(payload(&answer)["status"], "ok");
    }

    // --- watchBackgroundTaskOutput.test.ts -----------------------------------------------------

    #[tokio::test]
    async fn watch_delegates_to_the_watchers_with_the_connection_and_the_file() {
        let rig = TestRig::new();
        let tmp = tmp_root(&rig);
        let file = tmp.join("task.output");
        std::fs::write(&file, "count: 1\n").unwrap();

        // Fire and forget: the handler answers nothing, even to a request that carries an id.
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "WATCH_BACKGROUND_TASK_OUTPUT",
                    Some("w1"),
                    json!({ "outputFile": file.to_string_lossy() }),
                ),
            )
            .await;
        assert_eq!(rig.services.background.watchers.watched_files(), 1);
        eventually("the first push", || !pushes(&rig).is_empty()).await;
        let first = pushes(&rig).remove(0);
        assert_eq!(first["outputFile"], file.to_string_lossy().as_ref());
        assert_eq!(first["text"], "count: 1\n");
        assert_eq!(first["kind"], "snapshot");
        // Nothing but the push: no ACK.
        assert!(rig
            .sink
            .sent_to("main")
            .iter()
            .all(|e| e.kind == "BACKGROUND_TASK_OUTPUT_CHANGED"));

        router
            .handle(
                "main",
                envelope(
                    "UNWATCH_BACKGROUND_TASK_OUTPUT",
                    None,
                    json!({ "outputFile": file.to_string_lossy() }),
                ),
            )
            .await;
        assert_eq!(rig.services.background.watchers.watched_files(), 0);
    }

    #[tokio::test]
    async fn watch_and_unwatch_do_nothing_when_the_output_file_is_missing_from_the_payload() {
        let rig = TestRig::new();
        let router = rig.router();
        for kind in [
            "WATCH_BACKGROUND_TASK_OUTPUT",
            "UNWATCH_BACKGROUND_TASK_OUTPUT",
        ] {
            for body in [
                json!({}),
                json!({ "outputFile": "" }),
                json!({ "outputFile": 3 }),
            ] {
                router.handle("main", envelope(kind, Some("x"), body)).await;
            }
        }
        assert_eq!(rig.services.background.watchers.watched_files(), 0);
        assert!(rig.sink.sent_to("main").is_empty());
    }

    #[tokio::test]
    async fn a_window_that_closes_stops_its_output_watches() {
        let rig = TestRig::new();
        let tmp = tmp_root(&rig);
        let file = tmp.join("task.output");
        std::fs::write(&file, "a\n").unwrap();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "WATCH_BACKGROUND_TASK_OUTPUT",
                    None,
                    json!({ "outputFile": file.to_string_lossy() }),
                ),
            )
            .await;
        assert_eq!(rig.services.background.watchers.watched_files(), 1);
        router.disconnect("main");
        assert_eq!(rig.services.background.watchers.watched_files(), 0);
    }

    #[tokio::test]
    async fn a_file_outside_the_roots_is_watched_as_empty_and_never_read() {
        let rig = TestRig::new();
        let _tmp = tmp_root(&rig);
        let outside = rig.paths.home().join("secret.output");
        std::fs::write(&outside, "top secret").unwrap();
        rig.router()
            .handle(
                "main",
                envelope(
                    "WATCH_BACKGROUND_TASK_OUTPUT",
                    None,
                    json!({ "outputFile": outside.to_string_lossy() }),
                ),
            )
            .await;
        eventually("the first push", || !pushes(&rig).is_empty()).await;
        assert_eq!(pushes(&rig)[0]["text"], "");
        assert!(pushes(&rig).iter().all(|p| p["text"] != "top secret"));
    }

    /// The output of a task of a project with a `CLAUDE_CONFIG_DIR` of its own lies under that
    /// directory; the window's `workingDir` is what lets the file be read.
    #[tokio::test]
    async fn the_output_under_a_projects_own_config_dir_is_watched_for_that_project() {
        let rig = TestRig::new();
        let _tmp = tmp_root(&rig);
        let config = rig.paths.home().join("project-claude");
        let tasks = config.join("projects/proj-slug/sess-1/tasks");
        std::fs::create_dir_all(&tasks).unwrap();
        let file = tasks.join("task.output");
        std::fs::write(&file, "from the project config dir\n").unwrap();
        let project = rig.paths.home().join("proj");
        std::fs::create_dir_all(project.join(".ai-bridge")).unwrap();
        std::fs::write(
            project.join(".ai-bridge/settings.json"),
            json!({ "env": { "CLAUDE_CONFIG_DIR": config.to_string_lossy() } }).to_string(),
        )
        .unwrap();

        rig.router()
            .handle(
                "main",
                envelope(
                    "WATCH_BACKGROUND_TASK_OUTPUT",
                    None,
                    json!({ "outputFile": file.to_string_lossy(), "workingDir": project.to_string_lossy() }),
                ),
            )
            .await;

        eventually("the first push", || !pushes(&rig).is_empty()).await;
        assert_eq!(pushes(&rig)[0]["text"], "from the project config dir\n");
    }

    // --- findBackgroundTaskOutputPath ----------------------------------------------------------

    #[tokio::test]
    async fn find_answers_a_null_path_when_there_is_no_such_file() {
        let rig = TestRig::new();
        let _tmp = tmp_root(&rig);
        for body in [
            json!({ "taskId": "task-1", "workingDir": "/Users/me/project" }),
            json!({ "taskId": "../etc/passwd", "workingDir": "/Users/me/project" }),
            json!({}),
        ] {
            let answer = ask(&rig, "FIND_BG_TASK_OUTPUT_PATH", "f", body).await;
            assert_eq!(answer.kind, "ACK");
            assert_eq!(payload(&answer), json!({ "requestId": "f", "path": null }));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn find_answers_the_newest_output_file_of_the_task() {
        let rig = TestRig::new();
        let tmp = tmp_root(&rig);
        // SAFETY: `getuid` takes no arguments and cannot fail.
        let uid = unsafe { libc::getuid() };
        let tasks = tmp
            .join(format!("claude-{uid}"))
            .join("-Users-me-project")
            .join("runtime-1")
            .join("tasks");
        std::fs::create_dir_all(&tasks).unwrap();
        let file = tasks.join("task-1.output");
        std::fs::write(&file, "out").unwrap();
        let answer = ask(
            &rig,
            "FIND_BG_TASK_OUTPUT_PATH",
            "f",
            json!({ "taskId": "task-1", "workingDir": "/Users/me/project" }),
        )
        .await;
        assert_eq!(
            payload(&answer),
            json!({ "requestId": "f", "path": file.to_string_lossy() })
        );
    }

    #[tokio::test]
    async fn the_tmp_root_can_be_pinned_and_released() {
        let rig = TestRig::new();
        let background = &rig.services.background;
        let pinned = rig.paths.home().join("pinned");
        background.set_tmp_base(Some(&pinned));
        assert_eq!(background.roots("/claude").tmp_base, pinned);
        background.set_tmp_base(None);
        assert_eq!(
            background.roots("/claude").tmp_base,
            crate::background::tmp_base()
        );
    }
}
