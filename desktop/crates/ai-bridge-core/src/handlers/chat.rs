//! The chat handlers: `sendMessage.ts`, `stopSession.ts`, `prewarmSession.ts`, `setModel.ts`,
//! `setPermissionMode.ts`, `sendControlRequest.ts`, `toolResponse.ts`, `createSession.ts` and
//! `reclaimSession.ts`.
//!
//! The ACK/ERROR split is Node's, exactly: `ERROR { requestId, error }` where Node sent it (a
//! `SEND_MESSAGE` without a `workingDir`, a `RECLAIM_SESSION` without one), `ACK { requestId,
//! status: "error", error }` where Node did (the rest), and a failure inside `SEND_MESSAGE`
//! acknowledges with `status: "error"` and then fails the handler, which the router answers with
//! an `ERROR` as well.
//!
//! `TOOL_RESPONSE` and `STOP_SESSION` skip the router's queue (they answer a handler that may
//! still be running); the router already has that list.
//!
//! While an update of the app is being installed ([`crate::app_update::InstallGate`]) `SEND_MESSAGE`,
//! `PREWARM_SESSION` and `CREATE_SESSION` are refused with `ACK { status: 'error', error: 'An update
//! is being installed.', reason: 'updateInstalling' }` and change nothing. The window keeps what the
//! person typed: a refused send is reported like any rejected one. So is a `SEND_CONTROL_REQUEST` that
//! would start a CLI, and one on a live session whose subtype is not known to only change state (see
//! [`send_control_request`]).

use super::fields;
use super::sessions::{load_and_send_session, LoadOptions};
use crate::app_update::{refusal_fields, INSTALLING};
use crate::chat::tool_decision::build_user_declined_content;
use crate::chat::{object, ChatDriver, EnsureParams, StartDeclined};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerError, HandlerResult};
use crate::sessions::generate_id::generate_session_id;
use crate::sessions::js::{is_truthy, js_trim};
use crate::tasks::{
    PendingMessage, QueuedPrompt, RuntimeTaskState, SharedPrompt, Steering, TurnRequest, UserTurn,
    Work, WorkError,
};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// `ACK { requestId, status: "error", error }`
fn error_ack(ctx: &Ctx, request: &Envelope, message: impl std::fmt::Display) {
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("error", message.to_string().into()),
        ]),
    );
}

/// The session the window is subscribed to (`connections.getClient(id).subscribedSessionId`).
fn subscribed_session(ctx: &Ctx) -> Option<String> {
    ctx.services.sessions.subscribed_session(&ctx.connection)
}

/// `String(value)`, as far as an error message needs it.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".into(),
        Value::Array(items) => items.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        other => other.to_string(),
    }
}

// --- SEND_MESSAGE ------------------------------------------------------------------------------

/// What the window sees of a prompt: the prompt as it stands (a merge may have rewritten it), its
/// content trimmed, and where it belongs.
fn echo_payload(
    prompt: &QueuedPrompt,
    session_id: &str,
    user_message_id: &str,
    extra: Vec<(&'static str, Value)>,
) -> Map<String, Value> {
    let mut payload = match serde_json::to_value(prompt) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    payload.insert("content".into(), js_trim(&prompt.content).into());
    payload.insert("sessionId".into(), session_id.into());
    payload.insert("userMessageId".into(), user_message_id.into());
    for (key, value) in extra {
        payload.insert(key.into(), value);
    }
    payload
}

/// `SEND_MESSAGE`: queue the prompt as a turn of its session. The turn starts (or reuses) the
/// session's CLI and writes the prompt when the queue admits it; the ACK says whether it had to
/// wait.
pub(super) async fn send_message(ctx: Ctx, request: Envelope) -> HandlerResult {
    let content = request.payload_str("content").unwrap_or("").to_owned();
    let Some(working_dir) = request
        .payload_non_empty_str("workingDir")
        .map(str::to_owned)
    else {
        ctx.error(&request, "workingDir is required");
        return Ok(());
    };
    // Absent means nothing has established a mode for this session yet - the CLI then reads its
    // own `permissions.defaultMode` rather than being handed one.
    let input_mode = request.payload_str("inputMode").map(str::to_owned);
    let model = request.payload_str("model").map(str::to_owned);
    let user_message_id = request
        .payload_non_empty_str("userMessageId")
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    let session_id = request
        .payload_non_empty_str("sessionId")
        .map_or_else(generate_session_id, str::to_owned);
    let attachments: Option<Vec<Value>> = request
        .payload_value("attachments")
        .and_then(Value::as_array)
        .cloned();
    // The workspace the chat is in, when it is in one. It maps a session at its first send; from
    // then on the stored mapping decides (R5).
    let workspace_id = request
        .payload_non_empty_str("workspaceId")
        .map(str::to_owned);

    // A regenerated send carries no attachments of its own: the core rebuilds the original ones, so
    // an images-only message arrives here empty and is still a send.
    let regenerates = request.payload_non_empty_str("withdrawMessageId").is_some();
    if content.is_empty() && attachments.as_ref().is_none_or(Vec::is_empty) && !regenerates {
        // ACK on the success path with nothing to send.
        ctx.ack(&request, Map::new());
        return Ok(());
    }
    // Before anything is changed (the window subscribed, a workspace mapped). The queue checks the
    // gate again when it admits the turn, which is the check that cannot be raced.
    if ctx.services.install_gate.is_up() {
        ctx.ack(&request, refusal_fields());
        return Ok(());
    }

    match admit(
        &ctx,
        &request,
        ChatTarget {
            working_dir: &working_dir,
            session_id: &session_id,
            workspace_id: workspace_id.as_deref(),
        },
        &user_message_id,
        QueuedPrompt {
            content,
            attachments,
            input_mode,
            model,
        },
    )
    .await
    {
        Ok(()) => Ok(()),
        // The gate went up between the look above and the queue.
        Err(message) if message == INSTALLING => {
            ctx.ack(&request, refusal_fields());
            Ok(())
        }
        Err(message) => {
            // `ensure_claude_process` already broadcasts the SERVICE_ERROR to the session, so the
            // user-facing error response is preserved. The request is acknowledged regardless of
            // outcome; the failure then reaches the router's boundary, which reports it once.
            tracing::error!(%message, "sendMessage failed");
            error_ack(&ctx, &request, &message);
            Err(HandlerError(message))
        }
    }
}

/// Where a prompt is sent: the project, the session, and the workspace the window says it is in.
struct ChatTarget<'a> {
    working_dir: &'a str,
    session_id: &'a str,
    workspace_id: Option<&'a str>,
}

/// Subscribe the window, queue the turn and acknowledge. `Err` is the message of what failed
/// before the request could be acknowledged.
async fn admit(
    ctx: &Ctx,
    request: &Envelope,
    target: ChatTarget<'_>,
    user_message_id: &str,
    prompt: QueuedPrompt,
) -> Result<(), String> {
    let ChatTarget {
        working_dir,
        session_id,
        workspace_id,
    } = target;
    let services = &ctx.services;
    let chat: Arc<ChatDriver> = Arc::clone(&services.chat);
    // Subscribe first, before anything here waits. The directory goes with it: the session is what
    // later answers "which project is this?", and per-project settings depend on it. A window has
    // one subscription, and each request that moves it does so before its first wait, so the
    // subscription ends at the chat of the newest request: were this done after the workspace is
    // mapped, a user who sent and then opened another chat at once would be left subscribed to
    // the chat of the send, and the chat on screen would get no records while it ran.
    services
        .sessions
        .subscribe(&ctx.connection, session_id, Some(working_dir));
    // A chat in a workspace is mapped to it at its first send, before its CLI is started, so the
    // CLI is launched with the linked projects (and so is every later start, from the mapping). A
    // session that is already mapped keeps its workspace. A file that cannot be read is an error
    // the user sees: the chat would otherwise run without the projects it shows as linked.
    if let Some(workspace_id) = workspace_id {
        match services
            .workspaces
            .map_session(session_id, workspace_id, working_dir)
            .await
        {
            Ok(true) => {}
            Ok(false) => tracing::warn!(
                session_id,
                workspace_id,
                "the workspace of this chat does not exist or is not rooted at {working_dir}; sending without it"
            ),
            Err(error) => return Err(error.0),
        }
    }
    // Ensure the process is running (waits for the spawn).
    services.tasks.ready().await;

    if crate::engine::resolve_session(services, working_dir, session_id).await == "native" {
        return admit_native(
            ctx,
            request,
            working_dir,
            session_id,
            user_message_id,
            prompt,
        )
        .await;
    }

    // Taking a turn back is the built-in agent's own journal record; a CLI chat's equivalents are
    // Fork and Rewind.
    if request.payload_non_empty_str("withdrawMessageId").is_some() {
        return Err("Regenerating a reply is available on the built-in agent only.".into());
    }
    let (input_mode, model) = (prompt.input_mode.clone(), prompt.model.clone());
    let shared: SharedPrompt = Arc::new(Mutex::new(prompt));
    let (task_id_tx, task_id_rx) = oneshot::channel::<String>();

    // The prompt as it is now: a merge rewrites it while it waits.
    let echo = {
        let (shared, session_id, user_message_id) = (
            Arc::clone(&shared),
            session_id.to_owned(),
            user_message_id.to_owned(),
        );
        move |extra: Vec<(&'static str, Value)>| {
            let prompt = lock(&shared).clone();
            echo_payload(&prompt, &session_id, &user_message_id, extra)
        }
    };
    let broadcast_queued = {
        let (chat, echo, session_id) = (Arc::clone(&chat), echo.clone(), session_id.to_owned());
        move |queue_updated: bool| {
            let mut extra = vec![("deliveryState", Value::from("queued"))];
            if queue_updated {
                extra.push(("queueUpdated", Value::Bool(true)));
            }
            chat.broadcast(
                &session_id,
                MessageType::USER_MESSAGE_BROADCAST,
                echo(extra),
            );
        }
    };

    let work = {
        let engine = Arc::clone(&services.engine);
        let (chat, shared, echo) = (Arc::clone(&chat), Arc::clone(&shared), echo.clone());
        let (connection, working_dir, session_id) = (
            ctx.connection.clone(),
            working_dir.to_owned(),
            session_id.to_owned(),
        );
        Work::new(move |is_cancelled| async move {
            let started = chat
                .ensure_claude_process(
                    EnsureParams::new(&working_dir, &session_id)
                        .connection(&connection)
                        .input_mode(input_mode.as_deref())
                        .model(model.as_deref())
                        .apply_reasoning_change(true),
                )
                .await
                .map_err(|error| -> WorkError { Box::new(error) })?;
            if !started {
                return Err(Box::new(StartDeclined) as WorkError);
            }
            if is_cancelled() {
                // No prompt was written. Retain the ready, idle CLI just like an idle session
                // after a normal turn; killing it here would race a resend.
                return Ok(false);
            }
            // Admission, not submission, starts a new transcript turn. Echo before the write so
            // even a synchronous CLI result follows the correct send. The prompt is read now: a
            // merge may have rewritten it.
            let (text, attachments) = {
                let prompt = lock(&shared);
                (prompt.content.clone(), prompt.attachments.clone())
            };
            chat.broadcast(
                &session_id,
                MessageType::USER_MESSAGE_BROADCAST,
                echo(vec![("deliveryState", "sent".into())]),
            );
            let written = engine
                .start_turn(crate::engine::TurnStart::External {
                    session_id: &session_id,
                    text: &text,
                    attachments: attachments.as_deref(),
                })
                .await
                .map_err(|error| -> WorkError { error.into() })?;
            if !written {
                return Err("Claude could not accept the queued message.".into());
            }
            // A Stop that came while the prompt was being prepared (a text-only model has its
            // images described first) interrupted the CLI before the prompt reached it, which
            // changes nothing. Interrupt the turn now. If the Stop came after the write, this
            // second interrupt changes nothing.
            if is_cancelled() {
                chat.send_interrupt_to_process(&session_id).await;
            }
            if let Ok(task_id) = task_id_rx.await {
                if chat.deps().tasks.limiter().get(&task_id).is_some() {
                    chat.broadcast(&session_id, MessageType::STREAM_START, Map::new());
                }
            }
            Ok(true)
        })
    };

    let on_error = {
        let (chat, session_id) = (Arc::clone(&chat), session_id.to_owned());
        move |error: WorkError| {
            if error.is::<StartDeclined>() {
                return;
            }
            chat.broadcast(
                &session_id,
                MessageType::SERVICE_ERROR,
                object([("error", error.to_string().into())]),
            );
            chat.broadcast(&session_id, MessageType::STREAM_END, Map::new());
            tracing::error!(session_id = %session_id, %error, "task admission failed");
        }
    };

    let steering = {
        let (validate, write, accepted) = (
            (
                Arc::clone(&chat),
                Arc::clone(&shared),
                session_id.to_owned(),
            ),
            (
                Arc::clone(&chat),
                Arc::clone(&shared),
                session_id.to_owned(),
            ),
            (Arc::clone(&chat), echo.clone(), session_id.to_owned()),
        );
        Steering::new(
            move || {
                let content = lock(&validate.1).content.clone();
                validate.0.validate_steering_message(&validate.2, &content)
            },
            move |cli_message_id: String| {
                let (chat, shared, session_id) = write.clone();
                async move {
                    let (text, attachments) = {
                        let prompt = lock(&shared);
                        (prompt.content.clone(), prompt.attachments.clone())
                    };
                    chat.send_message_to_process(
                        &session_id,
                        &text,
                        attachments.as_deref(),
                        false,
                        Some(&cli_message_id),
                    )
                    .await
                    .map_err(|error| error.0)
                }
            },
            move || {
                let (chat, echo, session_id) = &accepted;
                chat.broadcast(
                    session_id,
                    MessageType::USER_MESSAGE_BROADCAST,
                    echo(vec![
                        ("deliveryState", "sent".into()),
                        ("steering", Value::Bool(true)),
                    ]),
                );
                chat.broadcast(session_id, MessageType::STREAM_START, Map::new());
            },
        )
    };

    let pending = PendingMessage {
        prompt: Arc::clone(&shared),
        updated: Arc::new({
            let broadcast_queued = broadcast_queued.clone();
            move || broadcast_queued(true)
        }),
    };
    let task = services
        .tasks
        .limiter()
        .enqueue_user(
            TurnRequest::new(session_id, working_dir, work, on_error),
            UserTurn {
                user_message_id: user_message_id.to_owned(),
                steering: Some(steering),
                message: Some(pending),
            },
        )
        .map_err(|error| error.0)?;
    let _ = task_id_tx.send(task.id.clone());

    if task.state == RuntimeTaskState::Queued {
        broadcast_queued(false);
    }

    ctx.ack(
        request,
        fields([
            (
                "queued",
                Value::Bool(task.state == RuntimeTaskState::Queued),
            ),
            ("taskId", task.id.into()),
        ]),
    );
    Ok(())
}

// --- STOP_SESSION --------------------------------------------------------------------------------

async fn admit_native(
    ctx: &Ctx,
    request: &Envelope,
    cwd: &str,
    id: &str,
    message_id: &str,
    mut prompt: QueuedPrompt,
) -> Result<(), String> {
    let services = &ctx.services;
    // Regenerate or edit the last message: the chat's last turn is taken back below, once the send
    // is admitted. Prepared first (read-only), so a refusal writes nothing and the original
    // attachments are checked like any typed send.
    let withdrawal = request
        .payload_non_empty_str("withdrawMessageId")
        .map(|message| services.native.prepare_withdrawal(cwd, id, message))
        .transpose()?;
    if let Some(withdrawal) = &withdrawal {
        if prompt
            .attachments
            .as_ref()
            .is_some_and(|all| !all.is_empty())
        {
            return Err("A regenerated message reuses its original attachments.".into());
        }
        if request.payload_non_empty_str("goal").is_some() {
            return Err("A regenerated message cannot set a goal.".into());
        }
        if !withdrawal.attachments.is_empty() {
            prompt.attachments = Some(withdrawal.attachments.clone());
        }
    }
    // The store decides what an attachment may be, and this runs the same function it runs — before
    // the acknowledgement, so a refused file (binary, oversized, empty, folder, too many, an image
    // with image input off) is an error on that send instead of a turn that fails after it was
    // acknowledged. The store runs it again when the turn starts; it stays the authority on what is
    // written and journaled.
    if let Some(attachments) = prompt.attachments.as_deref().filter(|all| !all.is_empty()) {
        crate::native::validate_attachments_within(attachments, crate::native::ADMISSION_BUDGET)
            .await?;
        // A team template that is gone refuses the send now, not the turn after it.
        services.native.resolve_team_attachments(cwd, attachments)?;
    }
    // Validate the storage/workspace identity before acknowledging a queued send.
    services.native.store.directory(cwd, id)?;
    services.native.store.ensure_root(cwd, id)?;
    // A chat that has not sent anything yet carries the model picked in the composer, so its
    // first request already uses that choice instead of the active profile.
    if let Some(choice) = request
        .payload
        .as_ref()
        .and_then(|payload| payload.get("nativeModel"))
        .filter(|choice| choice.is_object())
    {
        services.native.config.resolve(Some(choice))?;
        services.native.store.set_model_choice(cwd, id, choice)?;
    }
    // `/goal <condition>` is a send: the goal starts with the turn that works on it, and a refused
    // condition is an error on the send like the other refusals here.
    let goal = request
        .payload_str("goal")
        .map(crate::native::goal::validate_objective)
        .transpose()?;
    // The files of the last run are read before this chat's queue is written to.
    services.native_queue.ready().await;
    let profile = services.native.profile_for(cwd, id)?;
    // The chat's exact model may take images or not; like the other refusals, this is answered on
    // the send itself. `start_turn` keeps the same guard for every other entry point.
    let has_image = prompt
        .attachments
        .as_ref()
        .is_some_and(|attachments| attachments.iter().any(|a| a["type"] == "image"));
    if has_image && profile.public["imageInput"] != true {
        return Err(
            "Enable image input in the AI Bridge provider settings before attaching images.".into(),
        );
    }
    if let Some(attachments) = prompt.attachments.as_deref() {
        crate::native::check_image_sizes(attachments)?;
    }
    let admission_roots = super::native::workspace_roots(ctx, cwd, id).await?;
    services
        .native
        .checkpoints
        .check_admission(&admission_roots)?;
    // The last thing that can refuse: it writes one `turn_withdrawn` record. If something after it
    // fails, the chat has a withdrawn last turn and no new one; nothing is lost, and sending the
    // message again is an ordinary send.
    if let Some(withdrawal) = &withdrawal {
        // A message already waiting in the queue would run after the withdrawal and before this one.
        if services.tasks.limiter().has_task(id) {
            return Err("This chat is busy; wait for its current turn to finish.".into());
        }
        let reason = if prompt.content == withdrawal.content {
            "regenerate"
        } else {
            "edit"
        };
        services
            .native
            .withdraw_turn(cwd, withdrawal, reason, &admission_roots)?;
    }
    let shared = Arc::new(Mutex::new(prompt));
    let echo = {
        let shared = Arc::clone(&shared);
        let id = id.to_owned();
        let message_id = message_id.to_owned();
        move |state: &str| {
            echo_payload(
                &lock(&shared),
                &id,
                &message_id,
                vec![("deliveryState", state.into())],
            )
        }
    };
    let tracked_goal = goal.clone();
    let (tx, rx) = oneshot::channel::<String>();
    let work = {
        let services = Arc::clone(services);
        let id = id.to_owned();
        let cwd = cwd.to_owned();
        let message_id = message_id.to_owned();
        let shared = Arc::clone(&shared);
        let echo = echo.clone();
        Work::new(move |cancelled| async move {
            if cancelled() {
                return Ok(false);
            }
            let task_id = rx
                .await
                .map_err(|_| -> WorkError { "Native admission closed.".into() })?;
            let prompt = lock(&shared).clone();
            let mut roots = vec![std::path::PathBuf::from(&cwd)];
            if let Some(workspace) = services
                .workspaces
                .snapshot()
                .await
                .workspace_of_session(&id)
            {
                roots.extend(
                    workspace
                        .linked_projects
                        .into_iter()
                        .map(std::path::PathBuf::from)
                        // A linked folder that is gone for now stays stored and sits this turn out.
                        .filter(|path| path.is_dir()),
                );
            }
            let preparation = (|| {
                let roots = crate::native::tools::paths::canonical_roots(&roots)?;
                let operation = services.native.checkpoints.reserve_run(&id, &roots)?;
                Ok::<_, String>((roots, operation))
            })();
            let result = match preparation {
                Err(error) => Err(error),
                Ok((roots, operation)) => {
                    if cancelled() {
                        return Ok(false);
                    }
                    services.sessions.broadcast_to_session(
                        &id,
                        MessageType::USER_MESSAGE_BROADCAST,
                        echo("sent"),
                        None,
                    );
                    services
                        .engine
                        .start_turn(crate::engine::TurnStart::Native {
                            turn: Box::new(crate::native::Turn {
                                session_id: id.clone(),
                                working_dir: cwd,
                                content: prompt.content,
                                attachments: prompt.attachments.unwrap_or_default(),
                                message_id,
                                mode: prompt.input_mode,
                                roots,
                                operation: Some(operation),
                                goal,
                                origin: None,
                            }),
                            task_id: &task_id,
                        })
                        .await
                }
            };
            if let Err(error) = result {
                // NativeRuntime reports and releases accepted runs itself. Startup failures have
                // no run yet: report them before releasing, so a late legacy STREAM_END cannot
                // end a newly admitted turn of this same session.
                if services.tasks.limiter().get(&task_id).is_none() {
                    return Ok(true);
                }
                services.sessions.broadcast_to_session(
                    &id,
                    MessageType::SERVICE_ERROR,
                    object([("error", error.into())]),
                    None,
                );
                services.sessions.broadcast_to_session(
                    &id,
                    MessageType::STREAM_END,
                    Map::new(),
                    None,
                );
                services.tasks.limiter().release(
                    &id,
                    crate::tasks::Outcome::Failed,
                    Some(&task_id),
                );
                return Ok(true);
            }
            Ok(true)
        })
    };
    // A panic is supervised by the limiter; the native lifecycle guard ends its stream before
    // unwinding. This callback runs after the queue pumps, so it must never emit a session end.
    let on_error = |error: WorkError| {
        tracing::error!(%error,"native task failed");
    };
    let steering = {
        let chat = Arc::clone(&services.chat);
        let native = Arc::clone(&services.native);
        let (prompt, session, session_for_write) =
            (Arc::clone(&shared), id.to_owned(), id.to_owned());
        Steering::for_next_turn(
            move || {
                let content = lock(&prompt).content.clone();
                chat.validate_steering_message(&session, &content)
            },
            move |_| {
                native.steer(&session_for_write);
                async { Ok(true) }
            },
        )
    };
    // An edit or a merge of this message shows in every view of the chat, like a CLI chat's.
    let updated = {
        let (sessions, echo, id) = (Arc::clone(&services.sessions), echo.clone(), id.to_owned());
        move || {
            let mut payload = echo("queued");
            payload.insert("queueUpdated".into(), Value::Bool(true));
            sessions.broadcast_to_session(&id, MessageType::USER_MESSAGE_BROADCAST, payload, None);
        }
    };
    let _native_admission = lock(&services.native.admission);
    let task = services
        .native
        .checkpoints
        .enqueue_native(id, &admission_roots, || {
            services.native.store.ensure_root(cwd, id)?;
            services
                .tasks
                .limiter()
                .enqueue_user(
                    TurnRequest::new(id, cwd, work, on_error),
                    UserTurn {
                        user_message_id: message_id.into(),
                        steering: Some(steering),
                        message: Some(PendingMessage {
                            prompt: shared,
                            updated: Arc::new(updated),
                        }),
                    },
                )
                .map_err(|e| e.0)
        })?;
    // The queue file follows this chat's waiting list from here on. This comes after the enqueue,
    // not before it: a writer pass that ran in between would find nothing waiting and let go of
    // the chat, and this message would then not be written until the next send.
    services
        .native_queue
        .track(cwd, id, message_id, tracked_goal.as_deref());
    // The send is acknowledged only once a copy of the message is on disk: here in the queue file,
    // while the turn still waits for its task id below, so it cannot have written `turn_started`
    // yet. The copy stays until that record is on disk. A disk that refuses it refuses the send;
    // the turn never starts.
    if let Err(error) = services.native_queue.save_admitted(id) {
        // A waiting message is cancelled; a starting one ends when its work hears no task id.
        services.tasks.limiter().cancel_queued(&task.id);
        return Err(error);
    }
    let _ = tx.send(task.id.clone());
    // A message held from before a restart that this send brings back leaves the held list only
    // now that the queue took it; a refused send keeps it held.
    if let Some(held) = request.payload_non_empty_str("heldMessageId") {
        services.native_queue.release_held(id, held);
    }
    if task.state == RuntimeTaskState::Queued {
        services.sessions.broadcast_to_session(
            id,
            MessageType::USER_MESSAGE_BROADCAST,
            echo("queued"),
            None,
        );
    }
    // The answer names the model this chat's next request uses, read back from what the send
    // stored: the composer chip shows the chat's own choice at once instead of the active
    // profile's default model, which a reload would then correct.
    let chat_model = services
        .native
        .chat_model(Some(cwd), Some(id))
        .unwrap_or(Value::Null);
    ctx.ack(
        request,
        fields([
            ("queued", json!(task.state == RuntimeTaskState::Queued)),
            ("taskId", json!(task.id)),
            ("nativeModel", chat_model),
        ]),
    );
    Ok(())
}

/// `STOP_SESSION`: interrupt the current turn, leaving background tasks alone.
///
/// Escape stops the foreground turn only, matching the CLI: there, Escape ends the turn while
/// background tasks keep running, and cancelling one is a separate action (issue #330). Nothing is
/// left hanging on "running" by not settling the workflows here: when the CLI actually dies its
/// close handler settles and drops the entries.
pub(super) async fn stop_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    // The chat names its session, and a Stop that names none stops nothing. The session this
    // connection is subscribed to is not always the chat its window shows: an empty new chat is
    // still subscribed to the chat open before it, and a Stop pressed right after a chat's first
    // send can arrive before that send has subscribed the connection. Taking the subscription for
    // the chat stopped a turn in a chat the user was not looking at.
    if let Some(session_id) = request.payload_non_empty_str("sessionId") {
        let services = &ctx.services;
        services.tasks.limiter().cancel_session(session_id);
        services.engine.stop_session(session_id).await;
    }
    ctx.ack(&request, Map::new());
    Ok(())
}

// --- PREWARM_SESSION ---------------------------------------------------------------------------

/// `PREWARM_SESSION`: the composer has a draft, so start the session's CLI now and let the coming
/// send skip the startup. Acknowledged before any work so typing never waits on it; failures are
/// only logged (the send reports them).
pub(super) async fn prewarm_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    if ctx.services.install_gate.is_up() {
        // A warm CLI would only be ended by the installer.
        ctx.ack(&request, refusal_fields());
        return Ok(());
    }
    ctx.ack(&request, Map::new());
    let session_id = request.payload_str("sessionId").unwrap_or("");
    let working_dir = request.payload_str("workingDir").unwrap_or("");
    if session_id.is_empty() || working_dir.is_empty() {
        return Ok(());
    }
    if crate::engine::resolve_session(&ctx.services, working_dir, session_id).await == "native" {
        // The built-in agent has no process to start; its `search_code` index is brought up to
        // date while the user types, so the first search finds it there, and its plugins' servers
        // say what they offer, so the message does not wait for them.
        ctx.services.native.warm_code_index(working_dir);
        ctx.services.native.warm_app_servers();
        return Ok(());
    }
    let input_mode = request.payload_str("inputMode");
    let model = request.payload_str("model");
    // Not mapped here: only a send maps a session. The warm CLI is started with the workspace's
    // linked projects, so the send that follows reuses it.
    let workspace_id = request.payload_non_empty_str("workspaceId");
    match ctx
        .services
        .chat
        .prewarm_claude_process_in(
            &ctx.connection,
            working_dir,
            session_id,
            input_mode,
            model,
            workspace_id,
        )
        .await
    {
        Ok(true) => tracing::info!(session_id, "Prewarmed CLI for session"),
        Ok(false) => {}
        Err(error) => tracing::info!(session_id, %error, "Prewarm for session failed"),
    }
    Ok(())
}

// --- SET_MODEL -----------------------------------------------------------------------------------

/// `SET_MODEL`: switch the model of the CLI that is running now.
pub(super) async fn set_model(ctx: Ctx, request: Envelope) -> HandlerResult {
    let model = request.payload_str("model");
    let Some(session_id) = subscribed_session(&ctx) else {
        error_ack(&ctx, &request, "No active session");
        return Ok(());
    };
    tracing::info!(session_id = %session_id, model = ?model, "Setting model");
    let sent = match ctx
        .services
        .engine
        .set_model(
            &session_id,
            model,
            request.payload_str("harness").unwrap_or("claude"),
        )
        .await
    {
        Ok(sent) => sent,
        Err(error) => {
            error_ack(&ctx, &request, error);
            return Ok(());
        }
    };
    let mut ack = fields([("status", if sent { "ok" } else { "error" }.into())]);
    if !sent {
        ack.insert("error".into(), "No writable process for session".into());
    }
    ctx.ack(&request, ack);
    Ok(())
}

// --- SET_PERMISSION_MODE -----------------------------------------------------------------------

/// `SET_PERMISSION_MODE`: carry a permission mode the user picked to the CLI that is running right
/// now.
///
/// Answered with `ok` whether or not the CLI took it. A session with no live CLI is the ordinary
/// case (the user changes the mode between turns), and the mode still reaches the next spawn as
/// `--permission-mode` - so reporting an error here would call the normal path a failure.
/// `applied` says which of the two happened, for callers that care.
///
/// A mode this app does not know (`yolo`, a prototype key such as `toString`) is an `error`, not
/// an `ok` with `applied: false`: nothing would ever apply it, neither now nor at the next spawn,
/// and the caller should hear that.
pub(super) async fn set_permission_mode(ctx: Ctx, request: Envelope) -> HandlerResult {
    let input_mode = request.payload_value("inputMode");
    if !is_truthy(input_mode) {
        error_ack(&ctx, &request, "No inputMode given");
        return Ok(());
    }
    // Judged before the session: a bad value is wrong whichever window sent it.
    let known = input_mode
        .and_then(Value::as_str)
        .filter(|mode| crate::chat::argv::is_known_input_mode(mode));
    let Some(input_mode) = known else {
        let shown = input_mode.map(js_string).unwrap_or_default();
        error_ack(&ctx, &request, format!("Unknown inputMode \"{shown}\""));
        return Ok(());
    };
    // The chat the user picked the mode in, when the window names it: the session this connection
    // is subscribed to can be another chat for a moment (see `stop_session`), and that chat's
    // approvals are not what the user changed.
    let named = request
        .payload_non_empty_str("sessionId")
        .map(str::to_owned);
    let Some(session_id) = named.or_else(|| subscribed_session(&ctx)) else {
        error_ack(&ctx, &request, "No active session");
        return Ok(());
    };
    let applied = ctx
        .services
        .engine
        .set_permission_mode(&session_id, input_mode)
        .await;
    ctx.ack(
        &request,
        fields([("status", "ok".into()), ("applied", applied.into())]),
    );
    Ok(())
}

// --- SEND_CONTROL_REQUEST -----------------------------------------------------------------------

/// The `control_request` subtypes that only change, or only read, the state of a live session: the
/// ones a request may have while an update of the app is being installed.
///
/// An allowlist, because the CLI has subtypes that start work the busy check of an app update does
/// not see: `side_question` (`/btw`) makes the CLI call a model, and it is written to the CLI's stdin
/// directly, outside the task queue, without setting the session's `streaming` flag, so it is not
/// counted as a `reply`; `rewind_files` writes files; `mcp_message` hands a message to an MCP server
/// that may run a tool. A subtype this list does not name, including one that does not exist yet or
/// is not text, is refused.
///
/// What is on it: the app sends `stop_task` here, and `interrupt`, `set_model` and
/// `set_permission_mode` through their own messages (`STOP_SESSION`, `SET_MODEL`,
/// `SET_PERMISSION_MODE`); `set_max_thinking_tokens` changes a setting of the session in the same
/// way. `mcp_status` only reads: it answers from the CLI's list of connections. `get_context_usage`
/// makes one read-only call to the token-count API (it defaults to `detail: 'full'`), which writes
/// nothing, starts no tool and generates nothing, so the installer cutting it off loses only a
/// figure. None of them calls a model to generate, writes a file or runs a tool, and the installer
/// ends the session anyway.
///
/// What is not on it, although the webview sends it (`/reload-plugins`): `reload_plugins`. It can
/// install the plugins forwarded to the session and applies the difference in MCP servers, which
/// starts and stops their processes, so an installer that cut it off could leave a plugin half
/// installed. The window falls back to the text path, which the gate refuses in its turn.
const STATE_ONLY_SUBTYPES: &[&str] = &[
    "interrupt",
    "stop_task",
    "set_model",
    "set_permission_mode",
    "set_max_thinking_tokens",
    "mcp_status",
    "get_context_usage",
];

/// Whether `control` is a request that only changes or reads the state of a session (see
/// [`STATE_ONLY_SUBTYPES`]). No subtype, or one that is not text, is not.
fn changes_only_state(control: &Value) -> bool {
    control
        .get("subtype")
        .and_then(Value::as_str)
        .is_some_and(|subtype| STATE_ONLY_SUBTYPES.contains(&subtype))
}

/// `SEND_CONTROL_REQUEST`: run a slash command the CLI refuses over stream-json by issuing the
/// equivalent `control_request` on the session's stdin (#270). The subtypes are undocumented: a
/// recorded principle exception (`docs/principle-exceptions/270-reload-plugins-side-question-control-requests.md`).
///
/// The CLI's answer arrives as an ordinary CLI event and is broadcast unchanged, so there is no
/// response bookkeeping here - the webview matches on `request_id`. The ACK reports only whether
/// the request reached a writable stdin; `sent: false` is the webview's cue to fall back to
/// sending the command as text.
///
/// While an update of the app is being installed ([`crate::app_update::InstallGate`]) two kinds of
/// request are refused with the `updateInstalling` ACK, before anything is changed, and the window
/// falls back to the text path, which the gate refuses in its turn and the banner explains:
///
/// * one that would **start a CLI**, which is what a request does in a chat with no session yet;
/// * one on a live session whose subtype is **not on the allowlist** of state-only subtypes (see
///   [`STATE_ONLY_SUBTYPES`]): the side question (`/btw`), which the busy check does not count as a
///   reply, `reload_plugins` (`/reload-plugins`), which can install plugins and start MCP servers,
///   `rewind_files`, `mcp_message`, and any subtype that is not known.
///
/// A request on the allowlist (`stop_task`, `interrupt`, `mcp_status`, ...) goes through: it
/// only changes or reads the state of a live session, the installer is about to end that session
/// anyway, and stopping a task is a reason to let it. As for `PREWARM_SESSION`, the look at the gate here is made at the door; a CLI started by
/// a request that passed just before the gate went up is idle and is stopped by the installer.
pub(super) async fn send_control_request(ctx: Ctx, request: Envelope) -> HandlerResult {
    let not_sent = |ctx: &Ctx| ctx.ack(&request, fields([("sent", false.into())]));
    // The chat the command was typed in, when the window names it. The session this connection is
    // subscribed to counts only when it is that chat (or none is named): an empty new chat is
    // still subscribed to the chat open before it, and its command is not for that chat's CLI.
    let named = request
        .payload_non_empty_str("sessionId")
        .map(str::to_owned);
    let subscribed =
        subscribed_session(&ctx).filter(|id| named.as_deref().is_none_or(|named| named == id));
    if let Some(cwd) = request.payload_non_empty_str("workingDir") {
        let id = named
            .clone()
            .or_else(|| subscribed.clone())
            .unwrap_or_default();
        if crate::engine::resolve_session(&ctx.services, cwd, &id).await == "native" {
            not_sent(&ctx);
            return Ok(());
        }
    }
    if subscribed
        .as_deref()
        .is_some_and(|id| ctx.services.native.active(id))
    {
        not_sent(&ctx);
        return Ok(());
    }

    let request_id = request
        .payload_value("requestId")
        .filter(|id| is_truthy(Some(id)))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let control = request
        .payload_value("request")
        .filter(|body| is_truthy(Some(body)))
        .cloned();
    let (Some(request_id), Some(control)) = (request_id, control) else {
        tracing::warn!("SEND_CONTROL_REQUEST received without requestId/request");
        not_sent(&ctx);
        return Ok(());
    };

    let services = &ctx.services;
    // Nothing but a change of state is started during an install (the installer would cut off a
    // model call, a file rewind or a tool run).
    if services.install_gate.is_up() && !changes_only_state(&control) {
        ctx.ack(&request, refusal_fields());
        return Ok(());
    }

    // Run against the subscribed session when there is one. In a chat that has not sent anything
    // yet there is no CLI process, so spawn one the same way SEND_MESSAGE does - otherwise running
    // a command as the very first action would find no stdin and fall back to text, which is
    // exactly what the CLI refuses (#270).
    let session_id = match subscribed {
        Some(session_id) => session_id,
        None => {
            let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
                tracing::warn!("SEND_CONTROL_REQUEST has no session and no workingDir");
                not_sent(&ctx);
                return Ok(());
            };
            // Before the window is subscribed to a session that will not start.
            if services.install_gate.is_up() {
                ctx.ack(&request, refusal_fields());
                return Ok(());
            }
            let session_id = request
                .payload_non_empty_str("sessionId")
                .map_or_else(generate_session_id, str::to_owned);
            services
                .sessions
                .subscribe(&ctx.connection, &session_id, None);
            let started = services
                .chat
                .ensure_claude_process(
                    EnsureParams::new(working_dir, &session_id)
                        .connection(&ctx.connection)
                        .input_mode(request.payload_str("inputMode"))
                        .model(request.payload_str("model")),
                )
                .await;
            if let Err(error) = started {
                // `ensure_claude_process` already reports the failure to the session.
                tracing::warn!(%error, "SEND_CONTROL_REQUEST could not start a session");
                not_sent(&ctx);
                return Ok(());
            }
            session_id
        }
    };

    let sent = services
        .chat
        .send_control_request_to_process(&session_id, &request_id, &control)
        .await;
    ctx.ack(&request, fields([("sent", sent.into())]));
    Ok(())
}

// --- TOOL_RESPONSE ---------------------------------------------------------------------------------

/// `TOOL_RESPONSE`: the user's answer to a permission request (or a tool result).
///
/// A permission request is answered with a `control_response` (the CLI's `can_use_tool`,
/// ExitPlanMode, AskUserQuestion). A denial is the user's DECISION, not a tool failure: the CLI
/// turns our `deny` message into the resulting tool result content, so it is stamped with the
/// declined marker the webview renders as a neutral "Declined" note - and, since the marker lives
/// in the persisted content, the distinction survives a reload.
pub(super) async fn tool_response(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload_object().cloned().unwrap_or_default();
    let services = &ctx.services;
    let subscribed = subscribed_session(&ctx);
    let session_id = match payload.get("sessionId") {
        None | Some(Value::Null) => subscribed.clone(),
        Some(other) => Some(js_string(other)),
    };
    let tool_use_id = payload
        .get("toolUseId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let approved = match payload.get("approved") {
        None | Some(Value::Null) => true,
        other => is_truthy(other),
    };
    let control_request_id = payload
        .get("controlRequestId")
        .filter(|id| is_truthy(Some(id)))
        .map(js_string);

    let Some(session_id) = session_id
        .filter(|id| !id.is_empty())
        .filter(|id| subscribed.as_deref() == Some(id.as_str()))
    else {
        error_ack(
            &ctx,
            &request,
            "The conversation changed. Return to the conversation that requested permission.",
        );
        return Ok(());
    };
    // The answers to a built-in chat's question card: what the user chose, by question text.
    if let Some(answers) = payload.get("answers").and_then(Value::as_object) {
        let answered = services.engine.answer_question(
            &session_id,
            payload.get("runId").and_then(Value::as_str).unwrap_or(""),
            control_request_id.as_deref().unwrap_or(""),
            &tool_use_id,
            answers,
        );
        if let Some(result) = answered {
            match result {
                Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
                Err(error) => error_ack(&ctx, &request, error),
            }
            return Ok(());
        }
    }
    // A built-in chat's plan of tasks, approved with the plan as the user left it on the card. A
    // rejected plan is a plain decline below.
    if let Some(plan) = payload.get("plan").filter(|_| approved) {
        let answered = services.engine.answer_task_plan(
            &session_id,
            payload.get("runId").and_then(Value::as_str).unwrap_or(""),
            control_request_id.as_deref().unwrap_or(""),
            &tool_use_id,
            plan,
        );
        if let Some(result) = answered {
            match result {
                Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
                Err(error) => error_ack(&ctx, &request, error),
            }
            return Ok(());
        }
    }
    // A built-in chat's offer to start the message in a new chat. Approved moves it, and the answer
    // carries the message as it was sent, for the window to send in the new chat; declined keeps
    // it here.
    let offered = services.engine.answer_offer(
        &session_id,
        payload.get("runId").and_then(Value::as_str).unwrap_or(""),
        control_request_id.as_deref().unwrap_or(""),
        &tool_use_id,
        approved,
    );
    if let Some(result) = offered {
        match result {
            Ok(moved) => {
                let mut answer = fields([("status", "ok".into())]);
                if let Some(moved) = moved {
                    answer.insert("newChat".into(), moved);
                }
                ctx.ack(&request, answer);
            }
            Err(error) => error_ack(&ctx, &request, error),
        }
        return Ok(());
    }
    let answer = crate::native::PermissionAnswer {
        run: payload.get("runId").and_then(Value::as_str).unwrap_or(""),
        request: control_request_id.as_deref().unwrap_or(""),
        call: &tool_use_id,
        approved: payload.get("approved") == Some(&Value::Bool(true)),
        session: payload.get("scope").and_then(Value::as_str) == Some("session"),
        // "Allow in every chat" / "Allow from now on": kept only for the identity the card showed.
        always: payload.get("scope").and_then(Value::as_str) == Some("always"),
        network: payload.get("network") == Some(&Value::Bool(true)),
        rule: payload
            .get("rulePrefix")
            .and_then(Value::as_str)
            .map(|prefix| {
                (
                    prefix.to_owned(),
                    payload.get("ruleScope") == Some(&json!("all")),
                )
            }),
        reason: payload
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_owned),
        secret: payload
            .get("secretValue")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };
    if let Some(result) = services.engine.answer_permission(&session_id, answer) {
        match result {
            Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
            Err(error) => error_ack(&ctx, &request, error),
        }
        return Ok(());
    }
    if let Some(control_request_id) = &control_request_id {
        let pending = services
            .sessions
            .get_session(&session_id)
            .and_then(|session| {
                session
                    .pending_control_requests
                    .get(control_request_id)
                    .cloned()
            });
        let pending_tool_use = pending
            .as_ref()
            .and_then(|event| event.get("request"))
            .filter(|request| request.is_object());
        let matches = pending_tool_use.is_some_and(|request| {
            tool_use_id.is_empty()
                || request.get("tool_use_id").and_then(Value::as_str) == Some(tool_use_id.as_str())
        });
        if !matches {
            error_ack(
                &ctx,
                &request,
                "This permission request is no longer pending in this conversation.",
            );
            return Ok(());
        }
    }

    // The gate, on this path too (#359).
    //
    // This is the button the reporter actually pressed - the chat prompt's Yes, not the review's
    // Confirm - so a check that lived only in the other handler left the reported case wide open.
    // Approving here writes the tool call as proposed, and the proposal was built from the file as
    // it was when the request arrived: when the file moved since, the approval is held (`ACK {
    // requestId, status: 'held' }`), nothing is sent to the CLI, and the request stays open.
    //
    // Peeked, not taken, so a held approval stays answerable: the preview is consumed below only
    // once an answer is really going out.
    let reviews = services.chat.reviews();
    if approved && !tool_use_id.is_empty() {
        if let Some(preview) = reviews.peek_preview(&tool_use_id) {
            // No selection travels on this path - the chat's Yes means the whole change - so every
            // disk change is treated as touching it.
            if reviews
                .hold_approval_if_base_moved(&tool_use_id, &preview, None)
                .await
            {
                // Nothing sent to the CLI: the request stays open, and the surface has been told
                // to offer a refresh. ACK so the webview stops waiting on us.
                ctx.ack(&request, fields([("status", "held".into())]));
                return Ok(());
            }
        }
    }

    if let Some(control_request_id) = &control_request_id {
        let answer = if approved {
            let mut allow = Map::new();
            allow.insert("behavior".into(), "allow".into());
            allow.insert(
                "updatedInput".into(),
                payload
                    .get("updatedInput")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            );
            // Only when there is something to install: an empty array is a different statement
            // from saying nothing, and the CLI has no reason to read one.
            if let Some(rules) = payload
                .get("updatedPermissions")
                .filter(|rules| rules.as_array().is_some_and(|list| !list.is_empty()))
            {
                allow.insert("updatedPermissions".into(), rules.clone());
            }
            Value::Object(allow)
        } else {
            json!({
                "behavior": "deny",
                "message": build_user_declined_content(
                    payload.get("reason").and_then(Value::as_str)
                )
            })
        };
        let response = json!({
            "subtype": "success",
            "request_id": control_request_id,
            "response": answer
        });
        if !services
            .chat
            .send_control_response_to_process(&session_id, response)
            .await
        {
            error_ack(
                &ctx,
                &request,
                "Could not deliver the permission response. Please retry.",
            );
            return Ok(());
        }
        tracing::info!(
            "CONTROL_RESPONSE sent for request {control_request_id} (approved: {approved})"
        );
    } else {
        // Legacy tool_result path (kept for completeness; permission prompts use the
        // control_response branch above). Same marker rule so a denial reads as a neutral
        // decision rather than a red error, and survives reload.
        let content = if approved {
            payload
                .get("result")
                .filter(|result| is_truthy(Some(result)))
                .map_or_else(|| "Tool execution approved".to_owned(), js_string)
        } else {
            build_user_declined_content(payload.get("reason").and_then(Value::as_str))
        };
        let tool_result = json!({
            "type": "tool_result",
            "tool_use_id": tool_use_id,
            "content": content,
            "is_error": !approved
        });
        if !services
            .chat
            .send_tool_result_to_process(&session_id, tool_result)
            .await
        {
            error_ack(
                &ctx,
                &request,
                "Could not deliver the permission response. Please retry.",
            );
            return Ok(());
        }
        tracing::info!("TOOL_RESPONSE sent for tool {tool_use_id} (approved: {approved})");
    }

    // The review's own diff owns hunk selection, so a plain approval from the chat means the whole
    // change. Still consume any stored preview: the request is answered either way, and a leftover
    // entry would outlive its question (and the watch on its file).
    if !tool_use_id.is_empty() {
        reviews.take_preview(&tool_use_id);
    }

    // The user has answered, so whatever previewed this edit has served its purpose - close it
    // either way. Fire-and-forget: the CLI is waiting on the response above, not on a closing
    // window.
    if !tool_use_id.is_empty() {
        let host = Arc::clone(&services.host);
        let tool_use_id = tool_use_id.clone();
        tokio::spawn(async move {
            if let Err(error) = host.close_diff_window(&tool_use_id).await {
                tracing::warn!(%error, "Failed to close the diff window after the decision");
            }
        });
    }

    ctx.ack(&request, fields([("status", "resolved".into())]));
    Ok(())
}

// --- CREATE_SESSION ----------------------------------------------------------------------------

/// `CREATE_SESSION`: forget the session this window was on; a new one is created by the next
/// message. (The host has nothing to reset: `bridge.createSession` only mattered in the IDE.)
///
/// The payload may name a `workspaceId` (a new chat in a workspace). There is no session yet to
/// map to it, so nothing is done with it here: the chat's first `SEND_MESSAGE` (and the
/// `PREWARM_SESSION` before it) carry the workspace and map the session (R5).
pub(super) async fn create_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    if ctx.services.install_gate.is_up() {
        ctx.ack(&request, refusal_fields());
        return Ok(());
    }
    ctx.services.sessions.unsubscribe(&ctx.connection);
    tracing::info!("Client unsubscribed, will create a new session on the next message");
    ctx.ack(&request, Map::new());
    Ok(())
}

// --- RECLAIM_SESSION ---------------------------------------------------------------------------

/// `RECLAIM_SESSION`: take a session back from the CLI that was running it - end that CLI, mark
/// the session so the next spawn resumes it, and send the window the session's messages.
pub(super) async fn reclaim_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        ctx.ack(&request, Map::new());
        return Ok(());
    };
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        ctx.error(&request, "workingDir is required");
        return Ok(());
    };
    let limit = request
        .payload_value("limit")
        .and_then(Value::as_f64)
        .map(|limit| limit.max(0.0) as usize);
    tracing::info!(session_id, "Reclaiming session");
    let services = &ctx.services;

    // 1. End the internal process.
    if services.sessions.get_process(session_id).is_some() {
        tracing::info!(session_id, "Killing internal process for session");
        services.chat.kill_session_process(session_id);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    // 2. Mark the session so the next spawn uses --resume.
    services.sessions.mark_session_as_spawned(session_id);

    // 3. Load and send the session messages. The pagination limit is forwarded so a reclaim
    // honors the user's "Paginate chat history" setting exactly like the initial load.
    services
        .sessions
        .subscribe(&ctx.connection, session_id, None);
    let options = LoadOptions {
        limit,
        ..LoadOptions::default()
    };
    if let Err(error) = load_and_send_session(&ctx, working_dir, session_id, options).await {
        // The transcript could not be read: tell the caller instead of acknowledging an empty
        // history it would take for a real one.
        tracing::error!(session_id, %error, "Failed to reclaim session");
        ctx.error(&request, error);
        return Ok(());
    }
    tracing::info!(session_id, "Session reclaimed successfully");
    ctx.ack(&request, Map::new());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{changes_only_state, STATE_ONLY_SUBTYPES};
    use crate::protocol::Envelope;
    use crate::protocol::MessageType;
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};

    /// Send a request as the window `main` and return the one answer it got.
    async fn ask(rig: &TestRig, kind: &str, payload: Value) -> Envelope {
        let before = rig.sink.sent_to("main").len();
        rig.router()
            .handle("main", envelope(kind, Some("req-1"), payload))
            .await;
        let mut sent = rig.sink.sent_to("main");
        assert_eq!(sent.len(), before + 1, "exactly one answer");
        sent.pop().unwrap()
    }

    fn body(answer: &Envelope) -> Value {
        answer.payload.clone().unwrap_or(Value::Null)
    }

    /// A window subscribed to a session that has no CLI.
    fn watching(rig: &TestRig, session: &str) {
        rig.services.connections.add("main");
        rig.services.sessions.subscribe("main", session, Some("/p"));
    }

    #[tokio::test]
    async fn native_admission_queues_without_a_cli_and_stop_releases_each_slot() {
        let rig = TestRig::new();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        rig.services
            .settings
            .save_setting_to_file("harness", &json!("native"))
            .await;
        rig.services.tasks.ready().await;
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        rig.services
            .native
            .config
            .update(&json!({"endpoint":endpoint,"model":"fixture","apiKey":"mock-only","embeddingModel":null}))
            .unwrap();
        // Hold both HTTP requests before headers. Stop must abort each independently.
        let server = tokio::spawn(async move {
            let mut sockets = Vec::new();
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                sockets.push(socket);
            }
        });
        rig.services.connections.add("main");
        for id in ["native-one", "native-two"] {
            rig.router().handle("main",envelope("SEND_MESSAGE",Some(id),json!({"sessionId":id,"workingDir":cwd,"content":"hello","userMessageId":id}))).await;
        }
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !rig.services.native.active("native-one") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            rig.services
                .sessions
                .get_process("native-one")
                .unwrap()
                .pid(),
            None
        );
        assert!(!rig.services.native.active("native-two"));
        rig.router()
            .handle(
                "main",
                envelope(
                    "STOP_SESSION",
                    Some("stop-1"),
                    json!({"sessionId":"native-one"}),
                ),
            )
            .await;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !rig.services.native.active("native-two") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        rig.router()
            .handle(
                "main",
                envelope(
                    "STOP_SESSION",
                    Some("stop-2"),
                    json!({"sessionId":"native-two"}),
                ),
            )
            .await;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while rig.services.native.active("native-two") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(rig
            .sink
            .sent_to("main")
            .iter()
            .all(|e| e.kind != "CLI_EVENT"));
        server.abort();
        rig.services.shutdown_all().await;
    }

    /// Two built-in chats run at once from one window, which watches only the second. A Stop that
    /// names one chat ends that chat alone, and a Stop that names none ends nothing: the chat the
    /// window is subscribed to is not always the chat it shows.
    #[tokio::test]
    async fn stop_ends_only_the_native_chat_it_names() {
        let rig = TestRig::new();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        rig.services
            .settings
            .save_setting_to_file("harness", &json!("native"))
            .await;
        rig.services.tasks.ready().await;
        rig.services.tasks.limiter().set_limit(2).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        rig.services
            .native
            .config
            .update(&json!({"endpoint":endpoint,"model":"fixture","apiKey":"mock-only","embeddingModel":null}))
            .unwrap();
        // Both requests are held before their headers, so both turns stay running.
        let server = tokio::spawn(async move {
            let mut sockets = Vec::new();
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                sockets.push(socket);
            }
        });
        rig.services.connections.add("main");
        for id in ["native-one", "native-two"] {
            rig.router().handle("main",envelope("SEND_MESSAGE",Some(id),json!({"sessionId":id,"workingDir":cwd,"content":"hello","userMessageId":id}))).await;
        }
        let both = async {
            while !(rig.services.native.active("native-one")
                && rig.services.native.active("native-two"))
            {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(5), both)
            .await
            .unwrap();
        assert_eq!(
            rig.services.sessions.subscribed_session("main").as_deref(),
            Some("native-two")
        );

        // No chat named: the window's subscription is not taken for one.
        rig.router()
            .handle("main", envelope("STOP_SESSION", Some("stop-0"), json!({})))
            .await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(rig.services.native.active("native-one"));
        assert!(rig.services.native.active("native-two"));

        // The chat the window does not watch is stopped by name; the watched one runs on.
        rig.router()
            .handle(
                "main",
                envelope(
                    "STOP_SESSION",
                    Some("stop-1"),
                    json!({"sessionId":"native-one"}),
                ),
            )
            .await;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while rig.services.native.active("native-one") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(rig.services.native.active("native-two"));
        let running: Vec<String> = rig
            .services
            .tasks
            .limiter()
            .snapshot()
            .tasks
            .iter()
            .map(|task| task.session_id.clone())
            .collect();
        assert_eq!(running, ["native-two"]);

        rig.services.native.stop("native-two");
        server.abort();
        rig.services.shutdown_all().await;
    }

    #[tokio::test]
    async fn native_admission_answers_with_the_chats_stored_model_choice() {
        let rig = TestRig::new();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        rig.services
            .settings
            .save_setting_to_file("harness", &json!("native"))
            .await;
        rig.services.tasks.ready().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        rig.services
            .native
            .config
            .update(&json!({"endpoint":endpoint,"model":"mock-model","apiKey":"mock-only","embeddingModel":null}))
            .unwrap();
        // Hold the request header-less so the turn stays running until the test stops it.
        let server = tokio::spawn(async move {
            let mut sockets = Vec::new();
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                sockets.push(socket);
            }
        });
        rig.services.connections.add("main");
        rig.router()
            .handle(
                "main",
                envelope(
                    "SEND_MESSAGE",
                    Some("choice"),
                    json!({"sessionId":"native-choice","workingDir":cwd,"content":"hello","userMessageId":"u","nativeModel":{"profileId":"default","model":"mock-large"}}),
                ),
            )
            .await;
        let answer = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|sent| {
                sent.kind == MessageType::ACK.as_str()
                    && sent
                        .payload
                        .as_ref()
                        .is_some_and(|p| p["requestId"] == "choice")
            })
            .expect("the send is answered");
        // The answer names the choice the send stored, so the composer chip can keep showing it
        // instead of the active profile's default model.
        let body = body(&answer);
        assert_eq!(body["nativeModel"]["profileId"], "default");
        assert_eq!(body["nativeModel"]["model"], "mock-large");
        assert_eq!(body["nativeModel"]["choiceMissing"], false);
        // A reload reads the same stored choice back.
        assert_eq!(
            rig.services
                .native
                .chat_model(Some(&cwd), Some("native-choice"))
                .unwrap()["model"],
            "mock-large"
        );
        rig.services.native.stop("native-choice");
        server.abort();
        rig.services.shutdown_all().await;
    }

    /// The whole way from the scheduler's message id to the turn: the built-in turn a schedule's
    /// send starts is one the office does not count, and a person's is.
    #[tokio::test]
    async fn a_schedules_send_starts_a_turn_the_office_does_not_count() {
        use crate::office::usage;
        let rig = TestRig::new();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        rig.services
            .settings
            .save_setting_to_file("harness", &json!("native"))
            .await;
        rig.services.tasks.ready().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        rig.services
            .native
            .config
            .update(&json!({"endpoint":endpoint,"model":"mock-model","apiKey":"mock-only","embeddingModel":null}))
            .unwrap();
        // Hold the request header-less so each turn stays running until the test stops it.
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let server = tokio::spawn({
            let asked = std::sync::Arc::clone(&asked);
            async move {
                let mut sockets = Vec::new();
                loop {
                    let (socket, _) = listener.accept().await.unwrap();
                    asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    sockets.push(socket);
                }
            }
        });
        rig.services.connections.add("main");
        let router = rig.router();
        let send = |session: &'static str, message: &'static str| {
            router.handle(
                "main",
                envelope(
                    "SEND_MESSAGE",
                    Some(message),
                    json!({"sessionId":session,"workingDir":cwd,"content":"hello","userMessageId":message}),
                ),
            )
        };
        let model_asked = |times: usize| {
            let asked = std::sync::Arc::clone(&asked);
            async move {
                for _ in 0..500 {
                    if asked.load(std::sync::atomic::Ordering::SeqCst) >= times {
                        return true;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                false
            }
        };

        // A person's message: its turn reaches the model, and the chat is nobody's but theirs.
        send("office-chat-person", "office-send-person").await;
        assert!(model_asked(1).await, "the person's turn asked the model");
        assert!(!usage::is_scheduled_chat("office-chat-person"));
        rig.services.native.stop("office-chat-person");

        // The scheduler names its send before it goes out, as `CoreSender::send` does.
        usage::mark_scheduled("office-send-scheduled");
        send("office-chat-scheduled", "office-send-scheduled").await;
        assert!(model_asked(2).await, "the schedule's turn asked the model");
        assert!(
            usage::is_scheduled_chat("office-chat-scheduled"),
            "the turn was started by the message the scheduler marked"
        );
        rig.services.native.stop("office-chat-scheduled");
        server.abort();
        rig.services.shutdown_all().await;
    }

    #[tokio::test]
    async fn native_queued_dispatch_restore_guard_reports_failure_before_sent_echo_and_releases_slot(
    ) {
        let rig = TestRig::new();
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let cwd1 = first.path().to_string_lossy().into_owned();
        let cwd2 = second.path().to_string_lossy().into_owned();
        rig.services
            .settings
            .save_setting_to_file("harness", &json!("native"))
            .await;
        rig.services.tasks.ready().await;
        rig.services.tasks.limiter().set_limit(1).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        rig.services.native.config.update(&json!({"endpoint":format!("http://{}/v1/chat/completions",listener.local_addr().unwrap()),"model":"fixture","apiKey":"mock-only","embeddingModel":null})).unwrap();
        let server = tokio::spawn(async move {
            let mut sockets = vec![];
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                sockets.push(socket);
            }
        });
        rig.services.connections.add("main");
        rig.services
            .sessions
            .subscribe("main", "queued", Some(&cwd2));
        rig.router().handle("main",envelope("SEND_MESSAGE",Some("first"),json!({"sessionId":"first","workingDir":cwd1,"content":"hold","userMessageId":"first"}))).await;
        rig.router().handle("main",envelope("SEND_MESSAGE",Some("queued"),json!({"sessionId":"queued","workingDir":cwd2,"content":"must wait","userMessageId":"queued"}))).await;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !rig.services.native.active("first") {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let roots = crate::native::tools::paths::canonical_roots(&[second.path().into()]).unwrap();
        let restore = rig
            .services
            .native
            .checkpoints
            .reserve_delete("restore", &roots)
            .unwrap();
        rig.services.native.stop("first");
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !rig.services.tasks.limiter().snapshot().tasks.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let sent = rig.sink.sent_to("main");
        assert!(sent
            .iter()
            .any(|m| m.kind == MessageType::SERVICE_ERROR.as_str()
                && m.payload
                    .as_ref()
                    .is_some_and(|p| p["error"].as_str().is_some_and(|s| s.contains("restore")))));
        assert!(!sent
            .iter()
            .any(|m| m.kind == MessageType::USER_MESSAGE_BROADCAST.as_str()
                && m.payload.as_ref().is_some_and(
                    |p| p["userMessageId"] == "queued" && p["deliveryState"] == "sent"
                )));
        assert!(rig.sink.broadcasts().iter().any(|m| m.kind
            == MessageType::TASK_QUEUE_CHANGED.as_str()
            && m.payload
                .as_ref()
                .is_some_and(|p| p["changedTask"]["userMessageId"] == "queued"
                    && p["changedTask"]["state"] == "failed")));
        assert!(!rig.services.native.store.exists(&cwd2, "queued"));
        drop(restore);
        server.abort();
        rig.services.shutdown_all().await;
    }

    #[tokio::test]
    async fn set_permission_mode_rejects_what_no_spawn_could_apply() {
        let rig = TestRig::new();
        watching(&rig, "s1");
        let missing = ask(&rig, "SET_PERMISSION_MODE", json!({})).await;
        assert_eq!(
            body(&missing),
            json!({ "requestId": "req-1", "status": "error", "error": "No inputMode given" })
        );
        for bad in [
            "yolo",
            "toString",
            "__proto__",
            "constructor",
            "hasOwnProperty",
            "valueOf",
        ] {
            let answer = ask(&rig, "SET_PERMISSION_MODE", json!({ "inputMode": bad })).await;
            assert_eq!(
                body(&answer),
                json!({ "requestId": "req-1", "status": "error",
                    "error": format!("Unknown inputMode \"{bad}\"") }),
                "{bad}"
            );
        }
        let number = ask(&rig, "SET_PERMISSION_MODE", json!({ "inputMode": 5 })).await;
        assert_eq!(body(&number)["error"], "Unknown inputMode \"5\"");
    }

    #[tokio::test]
    async fn set_permission_mode_judges_the_mode_before_the_session() {
        let rig = TestRig::new();
        rig.services.connections.add("main");
        let bad = ask(&rig, "SET_PERMISSION_MODE", json!({ "inputMode": "yolo" })).await;
        assert_eq!(body(&bad)["error"], "Unknown inputMode \"yolo\"");
        let no_session = ask(&rig, "SET_PERMISSION_MODE", json!({ "inputMode": "plan" })).await;
        assert_eq!(
            body(&no_session),
            json!({ "requestId": "req-1", "status": "error", "error": "No active session" })
        );
    }

    #[tokio::test]
    async fn every_known_mode_is_ok_and_not_applied_without_a_live_cli() {
        let rig = TestRig::new();
        watching(&rig, "s1");
        for mode in ["plan", "bypass", "ask_before_edit", "auto_edit", "auto"] {
            let answer = ask(&rig, "SET_PERMISSION_MODE", json!({ "inputMode": mode })).await;
            assert_eq!(
                body(&answer),
                json!({ "requestId": "req-1", "status": "ok", "applied": false }),
                "{mode}"
            );
        }
    }

    #[tokio::test]
    async fn set_model_needs_a_session_and_a_writable_cli() {
        let rig = TestRig::new();
        rig.services.connections.add("main");
        let none = ask(&rig, "SET_MODEL", json!({ "model": "opus" })).await;
        assert_eq!(
            body(&none),
            json!({ "requestId": "req-1", "status": "error", "error": "No active session" })
        );
        watching(&rig, "s1");
        let no_cli = ask(&rig, "SET_MODEL", json!({ "model": "opus" })).await;
        assert_eq!(
            body(&no_cli),
            json!({ "requestId": "req-1", "status": "error", "error": "No writable process for session" })
        );
    }

    #[tokio::test]
    async fn an_answer_with_no_conversation_to_belong_to_is_refused() {
        let rig = TestRig::new();
        rig.services.connections.add("main");
        let answer = ask(
            &rig,
            "TOOL_RESPONSE",
            json!({ "toolUseId": "t1", "controlRequestId": "c1", "approved": true }),
        )
        .await;
        assert_eq!(
            body(&answer),
            json!({ "requestId": "req-1", "status": "error",
                "error": "The conversation changed. Return to the conversation that requested permission." })
        );
    }

    #[tokio::test]
    async fn send_message_needs_a_working_directory_and_stop_and_create_only_acknowledge() {
        let rig = TestRig::new();
        let no_dir = ask(&rig, "SEND_MESSAGE", json!({ "content": "hi" })).await;
        assert_eq!(no_dir.kind, "ERROR");
        assert_eq!(
            body(&no_dir),
            json!({ "requestId": "req-1", "error": "workingDir is required" })
        );
        let stop = ask(&rig, "STOP_SESSION", json!({})).await;
        assert_eq!(body(&stop), json!({ "requestId": "req-1" }));
        let create = ask(&rig, "CREATE_SESSION", json!({ "workingDir": "/p" })).await;
        assert_eq!(body(&create), json!({ "requestId": "req-1" }));
        let prewarm = ask(&rig, "PREWARM_SESSION", json!({})).await;
        assert_eq!(body(&prewarm), json!({ "requestId": "req-1" }));
    }

    // The gate lets a control request through on a live session only if its subtype only changes or
    // reads state. The side question is not counted as a reply by anything (it is written to stdin
    // outside the task queue and never sets `streaming`), `reload_plugins` can install plugins and
    // start MCP servers, `rewind_files` writes files and `mcp_message` may run a tool.
    #[test]
    fn only_the_subtypes_that_change_state_are_let_through_among_the_control_requests() {
        for subtype in [
            "interrupt",
            "stop_task",
            "set_model",
            "set_permission_mode",
            "set_max_thinking_tokens",
            "mcp_status",
            "get_context_usage",
        ] {
            assert!(
                changes_only_state(&json!({ "subtype": subtype })),
                "{subtype}"
            );
        }
        for subtype in [
            "side_question",
            "reload_plugins",
            "rewind_files",
            "mcp_message",
            "initialize",
            "mcp_set_servers",
            "mcp_reconnect",
            "hook_callback",
            "a_subtype_the_cli_learns_next_year",
            "",
            // The match is exact: no case folding, no trimming, no prefix.
            "Interrupt",
            " interrupt",
            "interrupt ",
            "reload_plugins2",
            "stop_task\n",
        ] {
            assert!(
                !changes_only_state(&json!({ "subtype": subtype })),
                "{subtype:?}"
            );
        }
        // No subtype, or one that is not text: nothing is known about it, so it is not let through.
        assert!(!changes_only_state(&json!({})));
        assert!(!changes_only_state(&json!({ "subtype": 4 })));
        assert!(!changes_only_state(&json!({ "subtype": null })));
        assert!(!changes_only_state(&json!({ "subtype": ["interrupt"] })));
        assert!(!changes_only_state(&json!("interrupt")));
        // The list holds no duplicate.
        let mut sorted = STATE_ONLY_SUBTYPES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), STATE_ONLY_SUBTYPES.len());
    }
}
