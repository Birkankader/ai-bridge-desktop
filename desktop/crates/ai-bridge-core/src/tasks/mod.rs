//! The task queue, the runtime resource panel and the tracking of background tasks.
//!
//! This is R1c of ADR section 6.1. It is what decides *when* a turn may talk to the `claude` CLI,
//! and what the UI shows about the turns and the processes behind them.
//!
//! | Module | Ports (`backend/src/core/...`) |
//! |---|---|
//! | [`limiter`] | `features/task-limiter.ts`: [`TaskLimiter`], the FIFO queue with at most one active turn per session and `limit` overall; steering, reorder, merge, cancel |
//! | [`runtime_tasks`] | `features/runtime-tasks.ts`: [`RuntimeTasks`], the app's one limiter, its persisted limit, the `TASK_QUEUE_CHANGED` push |
//! | [`resources`], [`process_samples`] | `features/runtime-resources.ts`, `windows-resource-samples.ts` + `native/win-job/src/resources.rs`: [`RuntimeResourceSampler`] |
//! | [`workflow`] | `features/workflow-tracker.ts`, `shared/workflow.ts`: [`WorkflowProgressTracker`], [`reconstruct_workflow_tasks`] |
//! | [`types`] | `shared/runtime-resources.ts`: the payloads |
//!
//! The message handlers (`GET_RUNTIME_RESOURCES`, `GET_RUNTIME_TASKS`, `SET_TASK_CONCURRENCY`,
//! `STEER_QUEUED_TASK`, `CANCEL_QUEUED_TASK`, `STOP_RUNTIME_TASK`, `REORDER_QUEUED_TASKS`,
//! `MERGE_QUEUED_TASKS`) are in `handlers/tasks.rs`. All of this lives in
//! [`crate::Services`] (`tasks`, `workflows`, `resources`), wired as Node wired it: a session
//! cleanup cancels the session's waiting turns, and the app's shutdown closes the queue.
//!
//! # For the session driver (R1a2)
//!
//! The driver ports `claude-process.ts` and `handlers/sendMessage.ts`. The calls below are the ones
//! those files make, in the order they make them.
//!
//! ## A user turn: enqueue, admit, release
//!
//! ```text
//! let tasks = &services.tasks;
//! tasks.ready().await;                                    // await manager.ready
//! let pending = PendingMessage::new(QueuedPrompt { content, attachments, input_mode, model },
//!                                   move || broadcast_queued(true));        // a merge rewrote it
//! let steering = Steering::new(
//!     move || validate_steering_message(..),              // Err("Steering is unavailable ...")
//!     move |cli_message_id| async move { send_message_to_process(.., cli_message_id).await },
//!     move || { /* USER_MESSAGE_BROADCAST {steering:true}, STREAM_START */ });
//! let task = services.tasks.limiter().enqueue_user(
//!     TurnRequest::new(session_id, working_dir,
//!         Work::new(move |is_cancelled| async move {
//!             ensure_claude_process(..).await.map_err(..)?;     // Err(StartDeclined) -> on_error ignores it
//!             if is_cancelled() { return Ok(false); }           // ALSO claims the turn when it says false
//!             /* echo USER_MESSAGE_BROADCAST, then write the prompt (read it from `pending.prompt`
//!                NOW: a merge may have rewritten it) */
//!             Ok(true)                                          // only once the prompt was written
//!         }),
//!         move |error| { /* SERVICE_ERROR + STREAM_END unless error.is::<StartDeclined>() */ }),
//!     UserTurn { user_message_id, steering: Some(steering), message: Some(pending) })?;
//! if task.state == RuntimeTaskState::Queued { /* broadcast USER_MESSAGE_BROADCAST 'queued' */ }
//! ack(.., { queued: task.state == Queued, taskId: task.id });
//! ```
//!
//! Internal work (a message held for the end of the turn, an API-recovery retry) is
//! `limiter.enqueue(TurnRequest::new(..))`: same queue, same FIFO, never editable by the user.
//! Both return `Err(TaskError)` when the queue is full (128) or closed; the text is the message to
//! show.
//!
//! A turn keeps its slot until the CLI says it is over - **never** because the write returned:
//!
//! ```text
//! limiter.release(session_id, Outcome::Completed | Failed | Cancelled, Some(&task_id));
//! ```
//!
//! * on the CLI's top-level `result` event: first `limiter.hold_for_steering(session_id)`; when that
//!   says `true` a late steered message is still in flight and the slot is kept. Otherwise take
//!   `limiter.task_for_process(session_id, Some(pid))` and release it with `Completed`
//!   (`Failed` when `is_error`) *after* the `result` has been forwarded to the UI;
//! * on the process closing: `task_for_process(..)` then `release(.., Failed, ..)` (or `Cancelled`
//!   when the user stopped it), skipped while the driver restarts or recovers the CLI;
//! * a Stop during API-recovery backoff: `release(.., Cancelled, Some(&task_id))`.
//!
//! `limiter.set_process(session_id, Some(pid))` binds the running turn to the CLI it is on; call it
//! right after the process is registered, before the prompt is written
//! (`task_for_process` is how a late event of an earlier process is told apart from the current
//! turn). `limiter.cancel_session(session_id)` is `STOP_SESSION`; `limiter.has_task(session_id)`
//! answers "is anything of this session queued or running" (what keeps a CLI from being retired
//! while idle), and `limiter.snapshot().tasks` is the whole queue.
//!
//! ## Steering
//!
//! A message typed while a turn runs is queued like any other. `STEER_QUEUED_TASK` calls its
//! [`Steering`]: `validate`, then `write(task_id)` - the driver writes the prompt to the running CLI
//! with the task id as the message `uuid`, so the CLI replays it back. For every replayed `user`
//! event with a `uuid` call
//!
//! ```text
//! limiter.accept_steering(session_id, Some(pid), &uuid);   // true -> `accepted` ran, the message is done
//! ```
//!
//! and on an explicit Stop `limiter.has_pending_steering(session_id)` tells whether the interrupt
//! must be a process-tree kill instead (see [`LiveProcess::interrupt`]).
//!
//! ## Background tasks
//!
//! ```text
//! services.workflows.handle_event(session_id, &event);     // every stdout event, before it is forwarded
//! services.workflows.stop_session(session_id);             // the CLI process closed
//! services.workflows.has_running(session_id);             // an idle CLI is not retired while one runs
//! services.workflows.is_running(session_id, tool_use_id);  // LOAD_SESSION's workflow reconstruction asks it
//! ```
//!
//! `handle_event` only reads the event; forward it to the UI unchanged afterwards. `stop_running`
//! exists for parity but has no caller (an interrupt must not settle background tasks, #330).
//!
//! ## What the driver implements
//!
//! [`LiveProcess::interrupt`], which `STOP_RUNTIME_TASK` calls (it is `sendInterruptToProcess`,
//! including cancelling the session's API recovery). (`LiveProcess::is_workflow_running` is no longer
//! asked: `LOAD_SESSION` reads the tracker itself, as Node did.)
//!
//! [`LiveProcess::interrupt`]: crate::sessions::LiveProcess::interrupt

pub mod keep_awake;
pub mod limiter;
pub mod process_samples;
pub mod resources;
pub mod runtime_tasks;
pub mod types;
pub mod workflow;

pub use limiter::{
    limit_from_json, BoxFuture, IsCancelled, OnChanged, OnError, Outcome, PendingMessage,
    SharedPrompt, Steering, TaskError, TaskLimiter, TurnRequest, UserTurn, Work, WorkError,
    DEFAULT_LIMIT, MAX_LIMIT, MIN_LIMIT,
};
pub use resources::RuntimeResourceSampler;
pub use runtime_tasks::RuntimeTasks;
pub use types::{
    QueuedMessage, QueuedPrompt, RuntimeProcessUsage, RuntimeResources, RuntimeTask,
    RuntimeTaskSnapshot, RuntimeTaskState,
};
pub use workflow::{reconstruct_workflow_tasks, WorkflowProgressTracker};
