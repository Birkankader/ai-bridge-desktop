//! The task-queue and resource-panel handlers: `GET_RUNTIME_RESOURCES`, `GET_RUNTIME_TASKS`,
//! `SET_TASK_CONCURRENCY`, `STEER_QUEUED_TASK`, `REORDER_QUEUED_TASKS`, `MERGE_QUEUED_TASKS`,
//! `CANCEL_QUEUED_TASK` and `STOP_RUNTIME_TASK`, and the three that edit and end around the queue:
//! `UPDATE_QUEUED_TASK` (the text of a waiting message), `INTERRUPT_WITH_QUEUED_TASK` (a waiting
//! message goes first and only the running turn of its chat is interrupted) and
//! `DELETE_NATIVE_HELD_MESSAGE` (a message held from before a restart is removed unsent).
//!
//! Ports `backend/src/core/handlers/runtimeResources.ts` (one handler for all eight in Node, one
//! function each here) and `runtimeResources.test.ts`.
//!
//! The contract is Node's, exactly. Every handler first waits for the persisted limit to be read,
//! and then answers a request with `ACK { requestId, ...snapshot }` (`limit`, `tasks`) or - the
//! only failure shape these handlers have - `ERROR { requestId, error }` with the refusal's text.
//! `GET_RUNTIME_RESOURCES` answers with the measurements in place of the snapshot, and
//! `GET_RUNTIME_TASKS` adds `queuedMessages` for the session it was asked about, and `heldMessages`
//! when a built-in chat holds messages from before a restart.

use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::tasks::{limit_from_json, RuntimeTask, RuntimeTaskState, TaskError};
use serde::Serialize;
use serde_json::{Map, Value};

/// The fields of a payload type, in the order it declares them.
fn fields_of(payload: &impl Serialize) -> Map<String, Value> {
    match serde_json::to_value(payload) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    }
}

/// `ACK { requestId, ...snapshot }`
fn ack_snapshot(ctx: &Ctx, request: &Envelope) {
    ctx.ack(request, fields_of(&ctx.services.tasks.limiter().snapshot()));
}

/// Answers `ERROR { requestId, error }` for a refusal and ACKs the snapshot otherwise - the
/// `try`/`catch` around the whole of the Node handler.
fn finish(ctx: &Ctx, request: &Envelope, outcome: Result<(), TaskError>) -> HandlerResult {
    match outcome {
        Ok(()) => ack_snapshot(ctx, request),
        Err(error) => ctx.error(request, error),
    }
    Ok(())
}

/// `GET_RUNTIME_RESOURCES`: the queue and the CPU and memory of the app and of every `claude`.
pub(super) async fn get_runtime_resources(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let resources = ctx.services.resources.sample().await;
    ctx.ack(&request, fields_of(&resources));
    Ok(())
}

/// `GET_RUNTIME_TASKS`: the queue; with a string `sessionId`, also that session's waiting messages
/// (`queuedMessages`), which the global snapshot never carries.
pub(super) async fn get_runtime_tasks(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let limiter = ctx.services.tasks.limiter();
    let mut answer = fields_of(&limiter.snapshot());
    if let Some(session_id) = request.payload_str("sessionId") {
        answer.insert(
            "queuedMessages".into(),
            serde_json::to_value(limiter.queued_messages(session_id)).unwrap_or(Value::Null),
        );
        ctx.services.native_queue.ready().await;
        let held = ctx.services.native_queue.held_messages(session_id);
        if !held.is_empty() {
            answer.insert("heldMessages".into(), Value::Array(held));
        }
    }
    ctx.ack(&request, answer);
    Ok(())
}

/// `SET_TASK_CONCURRENCY { limit }`: save and apply how many turns may run at once (1 to 16).
pub(super) async fn set_task_concurrency(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = match limit_from_json(request.payload_value("limit")) {
        Ok(limit) => ctx.services.tasks.set_concurrency(limit).await,
        Err(error) => Err(error),
    };
    finish(&ctx, &request, outcome)
}

/// The `{ sessionId, taskIds }` of `REORDER_QUEUED_TASKS` and `MERGE_QUEUED_TASKS`.
fn session_and_task_ids(request: &Envelope) -> Result<(&str, Vec<String>), TaskError> {
    let required = || TaskError("sessionId and taskIds are required".into());
    let session_id = request.payload_str("sessionId").ok_or_else(required)?;
    let task_ids = request
        .payload_value("taskIds")
        .and_then(Value::as_array)
        .ok_or_else(required)?
        .iter()
        .map(|id| id.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(required)?;
    Ok((session_id, task_ids))
}

/// `REORDER_QUEUED_TASKS { sessionId, taskIds }`: the new delivery order of the session's waiting
/// messages.
pub(super) async fn reorder_queued_tasks(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = session_and_task_ids(&request).and_then(|(session_id, task_ids)| {
        ctx.services
            .tasks
            .limiter()
            .reorder_queued(session_id, &task_ids)
    });
    finish(&ctx, &request, outcome)
}

/// `MERGE_QUEUED_TASKS { sessionId, taskIds }`: fold waiting messages into the first of them.
pub(super) async fn merge_queued_tasks(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = session_and_task_ids(&request).and_then(|(session_id, task_ids)| {
        ctx.services
            .tasks
            .limiter()
            .merge_queued(session_id, &task_ids)
    });
    finish(&ctx, &request, outcome)
}

/// The `taskId` of the single-task requests.
fn task_id(request: &Envelope) -> Result<&str, TaskError> {
    request
        .payload_str("taskId")
        .ok_or_else(|| TaskError("taskId is required".into()))
}

/// `STEER_QUEUED_TASK { taskId }`: deliver a waiting message into the turn that is running.
pub(super) async fn steer_queued_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = match task_id(&request) {
        Ok(task_id) => ctx.services.tasks.limiter().steer_queued(task_id).await,
        Err(error) => Err(error),
    };
    finish(&ctx, &request, outcome)
}

/// `UPDATE_QUEUED_TASK { taskId, content }`: replace the text of a waiting message. Its attachments
/// stay; a message that started meanwhile is refused.
pub(super) async fn update_queued_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = match (task_id(&request), request.payload_str("content")) {
        (Ok(task_id), Some(content)) => ctx
            .services
            .tasks
            .limiter()
            .update_queued(task_id, content.to_owned()),
        (Err(error), _) => Err(error),
        (_, None) => Err(TaskError("content is required".into())),
    };
    finish(&ctx, &request, outcome)
}

/// `INTERRUPT_WITH_QUEUED_TASK { taskId }`: the waiting message goes to the front of its chat and
/// only the turn that runs there is interrupted, as Stop does to that turn. The chat's other waiting
/// messages keep waiting behind it, and a built-in chat's background processes keep running (Stop of
/// the chat ends both). A summary that is being made is not interrupted: the message just waits at
/// the front.
pub(super) async fn interrupt_with_queued_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = match task_id(&request) {
        Ok(task_id) => interrupt_with_queued(&ctx, task_id),
        Err(error) => Err(error),
    };
    finish(&ctx, &request, outcome)
}

fn interrupt_with_queued(ctx: &Ctx, task_id: &str) -> Result<(), TaskError> {
    let limiter = ctx.services.tasks.limiter();
    let Some(running) = limiter.move_queued_to_front(task_id)? else {
        return Ok(());
    };
    if running.state == RuntimeTaskState::Stopping {
        return Ok(());
    }
    match &running.native {
        // The turn of a built-in chat: the run is interrupted, its background processes are not.
        Some(native) if native.native_task_id.is_none() => {
            // Marked only when a run was there to interrupt: between the turn becoming
            // `Running` and its run being registered there is none, and a task left `Stopping`
            // with its reply going on would stop nothing.
            if ctx.services.native.interrupt_turn(&native.root_session_id) {
                limiter.mark_stopping(&running.id);
            }
        }
        // A delegated child is not the chat's turn.
        Some(_) => {}
        // Internal work with nothing to interrupt (a summary being made).
        None if running.user_message_id.is_none()
            && ctx
                .services
                .sessions
                .get_process(&running.session_id)
                .is_none() => {}
        None => interrupt_started(ctx, &running),
    }
    Ok(())
}

/// `DELETE_NATIVE_HELD_MESSAGE { sessionId, userMessageId }`: remove a message held from before a
/// restart without sending it.
pub(super) async fn delete_native_held_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.native_queue.ready().await;
    match (
        request.payload_str("sessionId"),
        request.payload_str("userMessageId"),
    ) {
        (Some(session_id), Some(message_id)) => {
            ctx.services
                .native_queue
                .release_held(session_id, message_id);
            ctx.ack(&request, Map::new());
        }
        _ => ctx.error(
            &request,
            TaskError("sessionId and userMessageId are required".into()),
        ),
    }
    Ok(())
}

/// `CANCEL_QUEUED_TASK { taskId }`: drop a message that has not started.
pub(super) async fn cancel_queued_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = match task_id(&request) {
        Ok(task_id) => cancel_or_stop(&ctx, &request, task_id).await,
        Err(error) => Err(error),
    };
    finish(&ctx, &request, outcome)
}

/// `STOP_RUNTIME_TASK { taskId }`: the Stop of a task row. A waiting message is cancelled; a
/// running turn is interrupted - and only that turn: the session's other waiting messages stay.
pub(super) async fn stop_runtime_task(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.services.tasks.ready().await;
    let outcome = match task_id(&request) {
        Ok(task_id) => cancel_or_stop(&ctx, &request, task_id).await,
        Err(error) => Err(error),
    };
    finish(&ctx, &request, outcome)
}

/// What `CANCEL_QUEUED_TASK` and `STOP_RUNTIME_TASK` share: a task that is not (or no longer) in the
/// queue is nothing to do, a waiting one is cancelled by either, and a started one only by Stop.
async fn cancel_or_stop(ctx: &Ctx, request: &Envelope, task_id: &str) -> Result<(), TaskError> {
    let limiter = ctx.services.tasks.limiter();
    let Some(task) = limiter.get(task_id) else {
        return Ok(());
    };
    if let Some(native) = &task.native {
        if let Some(child) = &native.native_task_id {
            ctx.services
                .native
                .cancel_native_task(
                    &task.working_dir,
                    &native.root_session_id,
                    &native.root_run_id,
                    child,
                )
                .map_err(TaskError)?;
            return Ok(());
        }
        if request.kind == MessageType::STOP_RUNTIME_TASK.as_str() {
            limiter.mark_stopping(task_id);
            ctx.services.native.stop(&native.root_session_id);
            return Ok(());
        }
    }
    if task.state == RuntimeTaskState::Queued {
        if !limiter.cancel_queued(task_id) {
            return Err(TaskError("This message is already being delivered.".into()));
        }
    } else if request.kind == MessageType::STOP_RUNTIME_TASK.as_str() {
        interrupt_started(ctx, &task);
    } else {
        return Err(TaskError(
            "The task has already started. Use Stop to interrupt it.".into(),
        ));
    }
    Ok(())
}

/// Stop of a turn that started: it is marked stopping, an API recovery waiting to retry it is
/// cancelled, and its CLI is asked to end the turn.
fn interrupt_started(ctx: &Ctx, task: &RuntimeTask) {
    ctx.services.tasks.limiter().mark_stopping(&task.id);
    let sessions = &ctx.services.sessions;
    if let Some(record) = sessions.get_session(&task.session_id) {
        if let Some(cancel_recovery) = record.cancel_recovery() {
            cancel_recovery();
        }
    }
    if let Some(process) = sessions.get_process(&task.session_id) {
        // An interrupt that could not be written leaves a CLI that will never end its turn.
        // The kill runs on its own: `Claude.killTree(proc)` did not wait for the tree to be
        // gone either, and the Stop button must not sit for the seconds a stubborn process
        // takes to die. The task is already `stopping`, and the CLI's exit ends its turn.
        if !process.interrupt() {
            tokio::spawn(async move { process.terminate().await });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::protocol::Envelope;
    use crate::sessions::LiveProcess;
    use crate::tasks::{
        Outcome, PendingMessage, QueuedPrompt, RuntimeTaskState, Steering, TurnRequest, UserTurn,
        Work,
    };
    use crate::testing::{envelope, TestRig};
    use async_trait::async_trait;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    async fn request(rig: &TestRig, kind: &str, payload: Value) -> Vec<Envelope> {
        let sent = |rig: &TestRig| -> Vec<Envelope> {
            rig.sink
                .sent_to("main")
                .into_iter()
                .filter(|e| e.kind != "BRIDGE_READY")
                .collect()
        };
        let before = sent(rig).len();
        rig.router()
            .handle("main", envelope(kind, Some("r1"), payload))
            .await;
        sent(rig).split_off(before)
    }

    /// The one answer a request got.
    async fn answer(rig: &TestRig, kind: &str, payload: Value) -> Envelope {
        let mut sent = request(rig, kind, payload).await;
        assert_eq!(sent.len(), 1, "{kind}: {sent:?}");
        sent.remove(0)
    }

    fn payload(answer: &Envelope) -> Value {
        answer.payload.clone().expect("a payload")
    }

    async fn flush() {
        for _ in 0..24 {
            tokio::task::yield_now().await;
        }
    }

    fn counting(counter: &Arc<AtomicUsize>) -> Work {
        let counter = Arc::clone(counter);
        Work::new(move |_| async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        })
    }

    /// A CLI that counts what it was asked to do.
    #[derive(Default)]
    struct Cli {
        interrupts: AtomicUsize,
        terminations: AtomicUsize,
        interrupt_fails: std::sync::atomic::AtomicBool,
        /// `terminate` does not return until `release_terminate` is notified.
        hold_terminate: std::sync::atomic::AtomicBool,
        release_terminate: tokio::sync::Notify,
        terminated: AtomicUsize,
    }

    #[async_trait]
    impl LiveProcess for Cli {
        fn pid(&self) -> Option<u32> {
            Some(77)
        }
        fn is_writable(&self) -> bool {
            true
        }
        async fn terminate(&self) {
            self.terminations.fetch_add(1, Ordering::SeqCst);
            if self.hold_terminate.load(Ordering::SeqCst) {
                self.release_terminate.notified().await;
            }
            self.terminated.fetch_add(1, Ordering::SeqCst);
        }
        fn is_workflow_running(&self, _tool_use_id: &str) -> bool {
            false
        }
        fn interrupt(&self) -> bool {
            self.interrupts.fetch_add(1, Ordering::SeqCst);
            !self.interrupt_fails.load(Ordering::SeqCst)
        }
    }

    fn with_cli(rig: &TestRig, session: &str) -> Arc<Cli> {
        let cli = Arc::new(Cli::default());
        rig.services
            .sessions
            .get_or_create_session(session, Some("/project"));
        rig.services
            .sessions
            .set_process(session, Some(cli.clone()));
        cli
    }

    static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

    fn user_turn(
        rig: &TestRig,
        session: &str,
        content: &str,
        work: Work,
    ) -> crate::tasks::RuntimeTask {
        let message = PendingMessage::new(
            QueuedPrompt {
                content: content.into(),
                ..Default::default()
            },
            || {},
        );
        rig.services
            .tasks
            .limiter()
            .enqueue_user(
                TurnRequest::new(session, "/project", work, |_| {}),
                UserTurn {
                    user_message_id: format!("u{}", NEXT_ID.fetch_add(1, Ordering::SeqCst)),
                    steering: Some(Steering::new(|| Ok(()), |_| async { Ok(true) }, || {})),
                    message: Some(message),
                },
            )
            .unwrap()
    }

    // --- runtimeResources.test.ts --------------------------------------------------------------

    #[tokio::test]
    async fn stop_interrupts_only_the_selected_running_task_and_preserves_queued_same_session_siblings(
    ) {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let cli = with_cli(&rig, "session");
        let work = Arc::new(AtomicUsize::new(0));
        let limiter = rig.services.tasks.limiter().clone();
        let turn = |work| TurnRequest::new("session", "/project", work, |_| {});
        let first = limiter.enqueue(turn(counting(&work))).unwrap();
        let second = limiter.enqueue(turn(counting(&work))).unwrap();
        let third = limiter.enqueue(turn(counting(&work))).unwrap();
        flush().await;

        let answer = answer(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": first.id })).await;
        assert_eq!(answer.kind, "ACK");
        assert_eq!(cli.interrupts.load(Ordering::SeqCst), 1);
        assert_eq!(cli.terminations.load(Ordering::SeqCst), 0);
        assert_eq!(
            limiter.get(&first.id).unwrap().state,
            RuntimeTaskState::Stopping
        );
        assert_eq!(
            limiter.get(&second.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(
            limiter.get(&third.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(work.load(Ordering::SeqCst), 1);
        limiter.release("session", Outcome::Completed, None);
        flush().await;
        assert_eq!(
            limiter.get(&second.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert_eq!(
            limiter.get(&third.id).unwrap().state,
            RuntimeTaskState::Queued
        );
        assert_eq!(work.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn stop_kills_the_tree_when_the_interrupt_could_not_be_written() {
        let rig = TestRig::new();
        let cli = with_cli(&rig, "s");
        cli.interrupt_fails.store(true, Ordering::SeqCst);
        let running = rig
            .services
            .tasks
            .limiter()
            .enqueue(TurnRequest::new(
                "s",
                "/project",
                counting(&Arc::default()),
                |_| {},
            ))
            .unwrap();
        flush().await;
        answer(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": running.id })).await;
        flush().await;
        assert_eq!(cli.interrupts.load(Ordering::SeqCst), 1);
        assert_eq!(cli.terminations.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stop_answers_at_once_while_the_kill_of_a_stubborn_cli_is_still_running() {
        // `Claude.killTree` did not wait for the tree to die, so neither does the ACK: a process that
        // takes seconds to go must not hold the Stop button.
        let rig = TestRig::new();
        let cli = with_cli(&rig, "s");
        cli.interrupt_fails.store(true, Ordering::SeqCst);
        cli.hold_terminate.store(true, Ordering::SeqCst);
        let limiter = rig.services.tasks.limiter().clone();
        let running = limiter
            .enqueue(TurnRequest::new(
                "s",
                "/project",
                counting(&Arc::default()),
                |_| {},
            ))
            .unwrap();
        flush().await;

        let answered = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            request(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": running.id })),
        )
        .await
        .expect("the ACK waited for the kill");
        assert_eq!(answered.len(), 1);
        assert_eq!(answered[0].kind, "ACK");
        let snapshot = payload(&answered[0]);
        assert_eq!(snapshot["requestId"], "r1");
        assert_eq!(snapshot["limit"], 2);
        assert_eq!(snapshot["tasks"][0]["state"], "stopping");

        // The kill was started, and is still going.
        flush().await;
        assert_eq!(cli.terminations.load(Ordering::SeqCst), 1);
        assert_eq!(cli.terminated.load(Ordering::SeqCst), 0);
        cli.release_terminate.notify_one();
        flush().await;
        assert_eq!(cli.terminated.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stop_cancels_the_sessions_api_recovery_even_when_its_cli_is_gone() {
        let rig = TestRig::new();
        let cancelled = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&cancelled);
        rig.services
            .sessions
            .get_or_create_session("s", Some("/project"));
        rig.services.sessions.set_cancel_recovery(
            "s",
            Some(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })),
        );
        let running = rig
            .services
            .tasks
            .limiter()
            .enqueue(TurnRequest::new(
                "s",
                "/project",
                counting(&Arc::default()),
                |_| {},
            ))
            .unwrap();
        flush().await;
        let ack = answer(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": running.id })).await;
        assert_eq!(ack.kind, "ACK");
        assert_eq!(cancelled.load(Ordering::SeqCst), 1);
    }

    // --- the contract of the other seven ---------------------------------------------------------

    #[tokio::test]
    async fn get_runtime_tasks_answers_the_snapshot_and_the_sessions_waiting_messages() {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        user_turn(&rig, "s", "first", counting(&work));
        user_turn(&rig, "s", "second", counting(&work));
        user_turn(&rig, "other", "private", counting(&work));

        let plain = answer(&rig, "GET_RUNTIME_TASKS", json!({})).await;
        assert_eq!(plain.request_id.as_deref(), Some("r1"));
        let body = payload(&plain);
        let keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["requestId", "limit", "tasks"]);
        assert_eq!(body["limit"], 1);
        assert_eq!(body["tasks"].as_array().unwrap().len(), 3);
        assert!(!body.to_string().contains("private"));

        let scoped = payload(&answer(&rig, "GET_RUNTIME_TASKS", json!({ "sessionId": "s" })).await);
        let queued: Vec<&str> = scoped["queuedMessages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["content"].as_str().unwrap())
            .collect();
        // "first" is already running, and a running message is no longer queued.
        assert_eq!(queued, ["second"]);
        assert!(scoped["queuedMessages"][0]["userMessageId"]
            .as_str()
            .unwrap()
            .starts_with('u'));
        assert_eq!(scoped["queuedMessages"][0]["sessionId"], "s");

        // A session id that is not a string is no session id.
        let numeric = payload(&answer(&rig, "GET_RUNTIME_TASKS", json!({ "sessionId": 5 })).await);
        assert!(numeric.get("queuedMessages").is_none());
        let unknown =
            payload(&answer(&rig, "GET_RUNTIME_TASKS", json!({ "sessionId": "nope" })).await);
        assert_eq!(unknown["queuedMessages"], json!([]));
    }

    #[tokio::test]
    async fn set_task_concurrency_saves_applies_and_announces_the_limit() {
        let rig = TestRig::new();
        let ack = answer(&rig, "SET_TASK_CONCURRENCY", json!({ "limit": 4 })).await;
        assert_eq!(ack.kind, "ACK");
        let body = payload(&ack);
        assert_eq!(body["limit"], 4);
        assert_eq!(body["requestId"], "r1");
        assert_eq!(rig.services.tasks.limiter().snapshot().limit, 4);
        let saved = std::fs::read_to_string(rig.services.tasks.settings_file()).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&saved).unwrap(),
            json!({ "limit": 4 })
        );
        let pushed = rig.sink.broadcasts();
        let last = pushed
            .iter()
            .rev()
            .find(|e| e.kind == "TASK_QUEUE_CHANGED")
            .unwrap();
        assert_eq!(last.payload.as_ref().unwrap()["limit"], 4);
        // A whole number written as a float is the same number.
        assert_eq!(
            payload(&answer(&rig, "SET_TASK_CONCURRENCY", json!({ "limit": 3.0 })).await)["limit"],
            3
        );
    }

    #[tokio::test]
    async fn set_task_concurrency_refuses_what_is_not_a_limit_with_an_error() {
        let rig = TestRig::new();
        for bad in [
            json!({}),
            json!({ "limit": 0 }),
            json!({ "limit": 17 }),
            json!({ "limit": 1.5 }),
            json!({ "limit": "3" }),
            json!({ "limit": null }),
        ] {
            let answer = answer(&rig, "SET_TASK_CONCURRENCY", bad.clone()).await;
            assert_eq!(answer.kind, "ERROR", "{bad}");
            assert_eq!(
                payload(&answer),
                json!({ "requestId": "r1", "error": "Concurrent tasks must be between 1 and 16." })
            );
        }
        assert_eq!(rig.services.tasks.limiter().snapshot().limit, 2);
        assert!(!rig.services.tasks.settings_file().exists());
    }

    #[tokio::test]
    async fn reorder_and_merge_need_a_session_and_string_task_ids() {
        let rig = TestRig::new();
        for kind in ["REORDER_QUEUED_TASKS", "MERGE_QUEUED_TASKS"] {
            for bad in [
                json!({}),
                json!({ "sessionId": "s" }),
                json!({ "taskIds": [] }),
                json!({ "sessionId": 1, "taskIds": [] }),
                json!({ "sessionId": "s", "taskIds": "a" }),
                json!({ "sessionId": "s", "taskIds": ["a", 2] }),
            ] {
                let answer = answer(&rig, kind, bad.clone()).await;
                assert_eq!(answer.kind, "ERROR", "{kind} {bad}");
                assert_eq!(
                    payload(&answer),
                    json!({ "requestId": "r1", "error": "sessionId and taskIds are required" })
                );
            }
        }
    }

    #[tokio::test]
    async fn reorder_and_merge_change_the_queue_and_answer_with_it() {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        user_turn(&rig, "s", "active", counting(&work));
        let b = user_turn(&rig, "s", "B", counting(&work));
        let c = user_turn(&rig, "s", "C", counting(&work));
        let d = user_turn(&rig, "s", "D", counting(&work));

        let ids = |body: &Value| -> Vec<String> {
            body["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["id"].as_str().unwrap().to_owned())
                .collect()
        };
        let reordered = answer(
            &rig,
            "REORDER_QUEUED_TASKS",
            json!({ "sessionId": "s", "taskIds": [d.id, b.id, c.id] }),
        )
        .await;
        assert_eq!(reordered.kind, "ACK");
        assert_eq!(
            ids(&payload(&reordered))[1..],
            [d.id.clone(), b.id.clone(), c.id.clone()]
        );

        let stale = answer(
            &rig,
            "REORDER_QUEUED_TASKS",
            json!({ "sessionId": "s", "taskIds": [b.id] }),
        )
        .await;
        assert_eq!(stale.kind, "ERROR");
        assert_eq!(
            payload(&stale)["error"],
            "The queue changed. Try reordering again."
        );

        let merged = answer(
            &rig,
            "MERGE_QUEUED_TASKS",
            json!({ "sessionId": "s", "taskIds": [d.id, b.id] }),
        )
        .await;
        assert_eq!(merged.kind, "ACK");
        assert_eq!(ids(&payload(&merged))[1..], [d.id.clone(), c.id.clone()]);

        let single = answer(
            &rig,
            "MERGE_QUEUED_TASKS",
            json!({ "sessionId": "s", "taskIds": [c.id] }),
        )
        .await;
        assert_eq!(
            payload(&single)["error"],
            "Select at least two messages that are still queued."
        );
        // The merge was announced to every window, merged slot first.
        let pushed: Vec<_> = rig
            .sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "TASK_QUEUE_CHANGED")
            .collect();
        let gone = pushed
            .iter()
            .find(|e| e.payload.as_ref().unwrap()["changedTask"]["replacedBy"] == json!(d.id))
            .unwrap();
        assert_eq!(
            gone.payload.as_ref().unwrap()["changedTask"]["state"],
            "cancelled"
        );
    }

    #[tokio::test]
    async fn steer_needs_a_task_id_and_says_why_it_cannot_steer() {
        let rig = TestRig::new();
        let missing = answer(&rig, "STEER_QUEUED_TASK", json!({})).await;
        assert_eq!(missing.kind, "ERROR");
        assert_eq!(payload(&missing)["error"], "taskId is required");
        let gone = answer(&rig, "STEER_QUEUED_TASK", json!({ "taskId": "nope" })).await;
        assert_eq!(
            payload(&gone)["error"],
            "The message has already left the queue."
        );

        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        user_turn(&rig, "s", "active", counting(&work));
        let queued = user_turn(&rig, "s", "next", counting(&work));
        flush().await;
        let ack = answer(&rig, "STEER_QUEUED_TASK", json!({ "taskId": queued.id })).await;
        assert_eq!(ack.kind, "ACK");
        let task = payload(&ack)["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == json!(queued.id))
            .cloned()
            .unwrap();
        assert_eq!(task["steering"], true);
        let again = answer(&rig, "STEER_QUEUED_TASK", json!({ "taskId": queued.id })).await;
        assert_eq!(
            payload(&again)["error"],
            "This message is already being delivered."
        );
    }

    #[tokio::test]
    async fn cancel_drops_a_waiting_message_and_refuses_one_that_started() {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        let running = user_turn(&rig, "s", "active", counting(&work));
        let waiting = user_turn(&rig, "s", "next", counting(&work));
        flush().await;

        let missing = answer(&rig, "CANCEL_QUEUED_TASK", json!({})).await;
        assert_eq!(payload(&missing)["error"], "taskId is required");

        let started = answer(&rig, "CANCEL_QUEUED_TASK", json!({ "taskId": running.id })).await;
        assert_eq!(started.kind, "ERROR");
        assert_eq!(
            payload(&started)["error"],
            "The task has already started. Use Stop to interrupt it."
        );

        let ack = answer(&rig, "CANCEL_QUEUED_TASK", json!({ "taskId": waiting.id })).await;
        assert_eq!(ack.kind, "ACK");
        let body = payload(&ack);
        assert_eq!(body["tasks"].as_array().unwrap().len(), 1);
        assert!(rig.services.tasks.limiter().get(&waiting.id).is_none());

        // A task that is not in the queue (any more) is simply acknowledged.
        let unknown = answer(&rig, "CANCEL_QUEUED_TASK", json!({ "taskId": waiting.id })).await;
        assert_eq!(unknown.kind, "ACK");
        let stop_unknown = answer(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": "nope" })).await;
        assert_eq!(stop_unknown.kind, "ACK");
    }

    #[tokio::test]
    async fn stop_of_a_waiting_message_cancels_it_and_refuses_one_being_steered() {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        user_turn(&rig, "s", "active", counting(&work));
        let waiting = user_turn(&rig, "s", "next", counting(&work));
        let steered = user_turn(&rig, "s", "late", counting(&work));
        flush().await;
        answer(&rig, "STEER_QUEUED_TASK", json!({ "taskId": steered.id })).await;

        let refused = answer(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": steered.id })).await;
        assert_eq!(refused.kind, "ERROR");
        assert_eq!(
            payload(&refused)["error"],
            "This message is already being delivered."
        );
        let ack = answer(&rig, "STOP_RUNTIME_TASK", json!({ "taskId": waiting.id })).await;
        assert_eq!(ack.kind, "ACK");
        assert!(rig.services.tasks.limiter().get(&waiting.id).is_none());
    }

    #[tokio::test]
    async fn get_runtime_resources_answers_the_queue_and_the_measurements() {
        let rig = TestRig::new();
        rig.services.connections.add("main");
        let ack = answer(&rig, "GET_RUNTIME_RESOURCES", json!({})).await;
        assert_eq!(ack.kind, "ACK");
        assert_eq!(ack.request_id.as_deref(), Some("r1"));
        let body = payload(&ack);
        let keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "requestId",
                "limit",
                "tasks",
                "sampledAt",
                "connectedViews",
                "backend",
                "cli"
            ]
        );
        assert_eq!(body["limit"], 2);
        assert_eq!(body["connectedViews"], 1);
        assert_eq!(body["cli"], json!([]));
        assert_eq!(body["backend"]["pid"], std::process::id());
        assert_eq!(body["backend"]["processCount"], 1);
        assert!(body["backend"]["rssBytes"].as_u64().unwrap() > 0);
        assert!(body["sampledAt"].as_i64().unwrap() > 0);
    }

    // --- editing a waiting message and interrupting for one ---------------------------------------

    #[tokio::test]
    async fn update_replaces_the_text_of_a_waiting_message_and_says_why_it_cannot() {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        let running = user_turn(&rig, "s", "first", counting(&work));
        let waiting = user_turn(&rig, "s", "second", counting(&work));
        let ack = answer(
            &rig,
            "UPDATE_QUEUED_TASK",
            json!({ "taskId": waiting.id, "content": "second, edited" }),
        )
        .await;
        assert_eq!(ack.kind, "ACK");
        assert_eq!(payload(&ack)["tasks"].as_array().unwrap().len(), 2);
        let queued = rig.services.tasks.limiter().queued_messages("s");
        assert_eq!(queued[0].prompt.content, "second, edited");

        let error = |ack: &Envelope| payload(ack)["error"].as_str().unwrap().to_owned();
        let missing = answer(&rig, "UPDATE_QUEUED_TASK", json!({ "content": "x" })).await;
        assert_eq!(
            (missing.kind.as_str(), error(&missing).as_str()),
            ("ERROR", "taskId is required")
        );
        let no_text = answer(&rig, "UPDATE_QUEUED_TASK", json!({ "taskId": waiting.id })).await;
        assert_eq!(error(&no_text), "content is required");
        let empty = answer(
            &rig,
            "UPDATE_QUEUED_TASK",
            json!({ "taskId": waiting.id, "content": "  " }),
        )
        .await;
        assert_eq!(error(&empty), "A message needs text or an attachment.");
        let started = answer(
            &rig,
            "UPDATE_QUEUED_TASK",
            json!({ "taskId": running.id, "content": "x" }),
        )
        .await;
        assert_eq!(error(&started), "The message has already left the queue.");
        assert_eq!(
            rig.services.tasks.limiter().queued_messages("s")[0]
                .prompt
                .content,
            "second, edited"
        );
    }

    #[tokio::test]
    async fn interrupt_with_a_queued_message_moves_it_first_and_interrupts_only_the_running_turn() {
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let cli = with_cli(&rig, "s");
        let work = Arc::new(AtomicUsize::new(0));
        let limiter = rig.services.tasks.limiter().clone();
        let first = user_turn(&rig, "s", "first", counting(&work));
        let second = user_turn(&rig, "s", "second", counting(&work));
        let third = user_turn(&rig, "s", "third", counting(&work));
        flush().await;

        let ack = answer(
            &rig,
            "INTERRUPT_WITH_QUEUED_TASK",
            json!({ "taskId": third.id }),
        )
        .await;
        assert_eq!(ack.kind, "ACK");
        assert_eq!(cli.interrupts.load(Ordering::SeqCst), 1);
        assert_eq!(cli.terminations.load(Ordering::SeqCst), 0);
        assert_eq!(
            limiter.get(&first.id).unwrap().state,
            RuntimeTaskState::Stopping
        );
        // The other waiting message keeps waiting, behind the one that interrupted.
        let waiting: Vec<String> = limiter
            .queued_messages("s")
            .into_iter()
            .map(|m| m.prompt.content)
            .collect();
        assert_eq!(waiting, ["third", "second"]);
        limiter.release("s", Outcome::Completed, None);
        flush().await;
        assert_eq!(
            limiter.get(&third.id).unwrap().state,
            RuntimeTaskState::Running
        );
        assert_eq!(
            limiter.get(&second.id).unwrap().state,
            RuntimeTaskState::Queued
        );

        // A message that is gone is an error, and nothing else is interrupted.
        let gone = answer(
            &rig,
            "INTERRUPT_WITH_QUEUED_TASK",
            json!({ "taskId": "nope" }),
        )
        .await;
        assert_eq!(
            payload(&gone)["error"],
            "The message has already left the queue."
        );
        let missing = answer(&rig, "INTERRUPT_WITH_QUEUED_TASK", json!({})).await;
        assert_eq!(payload(&missing)["error"], "taskId is required");
        assert_eq!(cli.interrupts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn interrupt_with_a_queued_message_does_not_mark_a_native_turn_that_has_no_run_yet() {
        // The turn is `Running` but its run is not registered: there is nothing to interrupt, so
        // the task must not be left `Stopping` with its reply going on.
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        let limiter = rig.services.tasks.limiter().clone();
        let first = user_turn(&rig, "s", "first", counting(&work));
        let second = user_turn(&rig, "s", "second", counting(&work));
        flush().await;
        limiter
            .set_native(
                "s",
                &first.id,
                crate::tasks::types::NativeTaskRelationship {
                    runtime_id: "native".into(),
                    root_session_id: "s".into(),
                    root_run_id: "run".into(),
                    native_task_id: None,
                    pending_permission_count: Some(0),
                },
                None,
            )
            .unwrap();
        let ack = answer(
            &rig,
            "INTERRUPT_WITH_QUEUED_TASK",
            json!({ "taskId": second.id }),
        )
        .await;
        assert_eq!(ack.kind, "ACK");
        assert_eq!(
            limiter.get(&first.id).unwrap().state,
            RuntimeTaskState::Running
        );
    }

    #[tokio::test]
    async fn interrupt_with_a_queued_message_leaves_internal_work_with_nothing_to_stop_running() {
        // A summary being made is internal work with no CLI behind it: the message just waits first.
        let rig = TestRig::new();
        let work = Arc::new(AtomicUsize::new(0));
        let limiter = rig.services.tasks.limiter().clone();
        let summary = limiter
            .enqueue(TurnRequest::new("s", "/project", counting(&work), |_| {}))
            .unwrap();
        let first = user_turn(&rig, "s", "first", counting(&work));
        let second = user_turn(&rig, "s", "second", counting(&work));
        flush().await;
        let ack = answer(
            &rig,
            "INTERRUPT_WITH_QUEUED_TASK",
            json!({ "taskId": second.id }),
        )
        .await;
        assert_eq!(ack.kind, "ACK");
        assert_eq!(
            limiter.get(&summary.id).unwrap().state,
            RuntimeTaskState::Running
        );
        let waiting: Vec<String> = limiter
            .queued_messages("s")
            .into_iter()
            .map(|m| m.prompt.content)
            .collect();
        assert_eq!(waiting, ["second", "first"]);
        assert_eq!(
            limiter.get(&first.id).unwrap().state,
            RuntimeTaskState::Queued
        );
    }

    #[tokio::test]
    async fn deleting_a_held_message_needs_both_ids_and_forgets_an_unknown_one() {
        let rig = TestRig::new();
        let missing = answer(
            &rig,
            "DELETE_NATIVE_HELD_MESSAGE",
            json!({ "sessionId": "s" }),
        )
        .await;
        assert_eq!(missing.kind, "ERROR");
        let unknown = answer(
            &rig,
            "DELETE_NATIVE_HELD_MESSAGE",
            json!({ "sessionId": "s", "userMessageId": "m" }),
        )
        .await;
        assert_eq!(unknown.kind, "ACK");
    }

    #[tokio::test]
    async fn every_task_type_is_registered() {
        let rig = TestRig::new();
        let router = rig.router();
        for kind in [
            crate::MessageType::GET_RUNTIME_RESOURCES,
            crate::MessageType::GET_RUNTIME_TASKS,
            crate::MessageType::SET_TASK_CONCURRENCY,
            crate::MessageType::STEER_QUEUED_TASK,
            crate::MessageType::REORDER_QUEUED_TASKS,
            crate::MessageType::MERGE_QUEUED_TASKS,
            crate::MessageType::CANCEL_QUEUED_TASK,
            crate::MessageType::STOP_RUNTIME_TASK,
            crate::MessageType::UPDATE_QUEUED_TASK,
            crate::MessageType::INTERRUPT_WITH_QUEUED_TASK,
            crate::MessageType::DELETE_NATIVE_HELD_MESSAGE,
        ] {
            assert!(router.is_registered(kind), "{kind}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_cleanup_cancels_its_waiting_turns() {
        // The wiring of `cleanupSession` -> `limiter.cancelSession`, through the real services.
        let rig = TestRig::new();
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let work = Arc::new(AtomicUsize::new(0));
        rig.services.connections.add("main");
        rig.services
            .sessions
            .subscribe("main", "s", Some("/project"));
        user_turn(&rig, "s", "active", counting(&work));
        let waiting = user_turn(&rig, "s", "next", counting(&work));
        flush().await;
        rig.services.sessions.unsubscribe("main");
        flush().await; // the countdown registers its sleep before the clock moves
        tokio::time::advance(crate::sessions::live::SESSION_CLEANUP_GRACE).await;
        flush().await;
        let limiter = rig.services.tasks.limiter();
        assert!(
            limiter.get(&waiting.id).is_none(),
            "the waiting turn was cancelled"
        );
        assert_eq!(
            limiter.snapshot().tasks[0].state,
            RuntimeTaskState::Stopping,
            "the running one is stopping"
        );
    }
}
