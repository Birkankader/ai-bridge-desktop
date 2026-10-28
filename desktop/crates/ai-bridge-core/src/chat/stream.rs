//! What the CLI says on stdout, and what happens when it exits.
//!
//! Ports `handleStreamEvent`, `maybeOpenPermissionDiff`, `preparePermissionReview`,
//! `markProcessIdle` and the CLI's `close` handler of `backend/src/core/claude-process.ts`.
//!
//! Every stdout line reaches the window as `CLI_EVENT`, exactly as the CLI wrote it (CLAUDE.md
//! "Original Data Preservation"): the handler reads the event to keep its own bookkeeping and
//! forwards the same object, never a re-modelled copy. Events are handled one at a time, in order.

use super::argv::read_reported_mode;
use super::auth_diagnosis::diagnose_auth_error;
use super::last_recorded_send::read_last_recorded_send;
use super::process::SessionProcess;
use super::{lock, object, ChatDriver, StartSlot};
use crate::cli::{CliStdout, ExitInfo};
use crate::protocol::MessageType;
use crate::review::PermissionReview;
use crate::sessions::js::{is_truthy, js_trim};
use crate::sessions::updated::{sessions_updated_payload, ACTION_UPSERT};
use crate::sessions::SessionLocations;
use crate::tasks::{Outcome, TurnRequest, Work, WorkError};
use serde_json::{json, Map, Value};
use std::sync::Arc;
use tokio::sync::oneshot;

fn has_parent(event: &Value) -> bool {
    is_truthy(event.get("parent_tool_use_id")) || is_truthy(event.get("parentToolUseID"))
}

impl ChatDriver {
    /// Read the process's stdout to its end, then handle its exit. The pipe closes only after
    /// everything the CLI wrote has been taken off the channel, so the output is always handled
    /// before the exit is.
    pub(crate) fn spawn_stream(self: &Arc<Self>, process: Arc<SessionProcess>, stdout: CliStdout) {
        let driver = Arc::clone(self);
        let running = Arc::clone(&process);
        let handle = self
            .runtime
            .spawn(async move { driver.run_stream(running, stdout).await });
        // A handler that panics must not strand the process: end it, and let a restart go on.
        self.runtime.spawn(async move {
            if let Err(error) = handle.await {
                tracing::error!(
                    session_id = process.session_id(),
                    %error,
                    "the stream handler of a CLI failed"
                );
                process.kill_tree_force();
                process.mark_drained();
            }
        });
    }

    async fn run_stream(self: Arc<Self>, process: Arc<SessionProcess>, mut stdout: CliStdout) {
        while let Some(event) = stdout.next().await {
            self.handle_stream_event(&process, event);
        }
        let exit = process.wait_exit().await;
        self.finish_close(&process, exit);
    }

    /// One event of the CLI's stream.
    pub(crate) fn handle_stream_event(
        self: &Arc<Self>,
        process: &Arc<SessionProcess>,
        event: Value,
    ) {
        let session_id = process.session_id();
        let working_dir = process.working_dir();
        let pid = process.child_pid();
        let event_type = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let limiter = self.deps.tasks.limiter();

        // The budget follows the events, and so does API recovery: it classifies an API failure in
        // this event (`readApiFailure`) and teaches the budget the limit it states.
        self.recovery_observe(session_id, &event);
        self.tool_uses.track(session_id, &event);
        if event_type == "user" && event.get("isReplay") == Some(&Value::Bool(true)) {
            if let Some(uuid) = event.get("uuid").and_then(Value::as_str) {
                limiter.accept_steering(session_id, Some(pid), uuid);
            }
        }

        // Hand a control_response to whichever caller of ours is awaiting it (the MCP status, for
        // one). Read-only: the event is still forwarded below unchanged, so a webview-issued
        // request still matches its own reply exactly as before.
        self.deps.cli.control().settle(&event);

        // Detect files Claude edited and, once each edit completes on disk, ask the host to reload
        // them (issue #72 - CLI writes bypass an editor, and a native file watcher misses changes
        // on Windows). Record intents from assistant events; emit refreshes when the matching
        // tool_result succeeds. A genuine no-op on the desktop, which has no editor buffers; the
        // call is made all the same, so a host that has them needs nothing more from the core.
        self.edited_files.record_edits(&event);
        let paths_to_refresh = self.edited_files.collect_refresh_paths(&event);
        if !paths_to_refresh.is_empty() {
            let host = Arc::clone(&self.deps.host);
            self.runtime.spawn(async move {
                if let Err(error) = host.refresh_files(&paths_to_refresh).await {
                    tracing::warn!(%error, "failed to refresh files in the host");
                }
            });
        }

        // Detect background dynamic workflows and stream their live progress. A pure side effect
        // - the raw CLI event is still forwarded unchanged below.
        self.deps.workflows.handle_event(session_id, &event);

        // Make a file edit reviewable while the permission prompt is up, so the user sees what
        // they are approving rather than only the file name (#41, #109). Fire-and-forget: the
        // prompt itself is forwarded below either way.
        self.maybe_open_permission_diff(session_id, &event);

        // Keep the recorded permission mode in step with what the CLI says it is running under.
        // The CLI reports this on `system/init` (spawn) and again on `system/status` when it
        // changes mode by itself - approving an ExitPlanMode plan leaves plan mode with no
        // respawn. Without adopting that, the record would still read `plan`, the user re-picking
        // Plan Mode would compare equal, and the CLI would be reused while actually out of plan -
        // the "Plan Mode turns itself off" report (#172).
        //
        // Only from the process that is the session's now. The CLI that was just replaced (a mode
        // change restarts it) is still draining its stdout, and its late `system/init` would put
        // the OLD mode back over the one the replacement was started under. (The Node driver had
        // the same gap; this is not ported.)
        if let Some(reported) = read_reported_mode(&event).filter(|_| self.is_current(process)) {
            let recorded = self.deps.sessions.get_input_mode(session_id);
            if recorded.as_deref() != Some(reported) {
                tracing::info!(
                    session_id,
                    reported,
                    recorded = ?recorded,
                    "CLI reports a permission mode"
                );
                self.deps
                    .sessions
                    .set_input_mode(session_id, Some(reported));
            }
        }

        let is_result = event_type == "result" && !has_parent(&event);
        let mut release_finished_task: Option<(String, Outcome)> = None;

        // Backend-only side effects (server-internal logic unrelated to forwarding to the
        // webview).
        if is_result {
            lock(&self.state)
                .sessions_with_result
                .insert(session_id.to_owned());
            // Turn ended (success, error and interrupt alike emit a result event).
            let awaiting_steering = limiter.hold_for_steering(session_id);
            self.deps
                .sessions
                .set_streaming(session_id, awaiting_steering);
            let finished_task_id = limiter.task_for_process(session_id, Some(pid));
            // A failed turn the recovery holds for a retry keeps its slot.
            let recovering = awaiting_steering || self.recovery_result(session_id, &event);
            if let (Some(task_id), false) = (finished_task_id, recovering) {
                // Releasing admits the next queued turn immediately. Its events must follow this
                // turn's result and context, so the release waits until both were forwarded.
                let outcome = if event.get("is_error") == Some(&Value::Bool(true)) {
                    Outcome::Failed
                } else {
                    Outcome::Completed
                };
                release_finished_task = Some((task_id, outcome));
            }

            // Every window hears this at the end of every turn. `sessionDir` lets a window
            // listing another project skip it instead of reloading its whole list.
            let reported_id = match event.get("session_id") {
                None | Some(Value::Null) => Value::String(session_id.to_owned()),
                Some(id) => id.clone(),
            };
            self.broadcast_all(
                MessageType::SESSIONS_UPDATED,
                sessions_updated_payload(
                    ACTION_UPSERT,
                    json!({ "sessionId": reported_id, "sessionDir": working_dir }),
                ),
            );

            self.announce_recorded_send(session_id, working_dir);

            // Diagnose authentication errors (async; failures are ignored).
            if let Some(message) = event
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .filter(|message| !message.is_empty())
            {
                self.spawn_auth_diagnosis(session_id, working_dir, message);
            }

            // Anything that had to wait for this turn to end. Internal notifications deliberately
            // wait for completion; user-requested steering takes a separate path with CLI
            // consumption acknowledgements.
            for content in self.held.take_messages_for_finished_turn(session_id) {
                self.enqueue_held_message(session_id, working_dir, content);
            }
        }

        // Forward every CLI event as it is: no per-type branching or reshaping.
        let moves_budget = self.has_state(session_id)
            && !has_parent(&event)
            && (matches!(event_type.as_str(), "result" | "assistant")
                || (event_type == "system"
                    && matches!(
                        event.get("subtype").and_then(Value::as_str),
                        Some("init" | "compact_boundary")
                    )));
        match event {
            Value::Object(payload) => {
                self.broadcast(session_id, MessageType::CLI_EVENT, payload);
            }
            other => tracing::debug!(%other, "a CLI line that is not an object was not forwarded"),
        }
        if moves_budget {
            if let Some(view) = self.with_state(session_id, |state| state.budget.view()) {
                self.broadcast(session_id, MessageType::CONTEXT_BUDGET, view.to_payload());
            }
        }

        if let Some((task_id, outcome)) = release_finished_task {
            limiter.release(session_id, outcome, Some(&task_id));
        }
        if is_result {
            self.mark_process_idle(session_id);
        }
    }

    /// Hand the webview the uuid the CLI just recorded for this send (#356).
    ///
    /// The CLI does not echo user messages back on stdout, so up to this moment the webview only
    /// has the id it minted itself - and no CLI command accepts that id. Without this, rewinding
    /// the edit you just watched go wrong would mean reopening the session first. Read after
    /// `result` because that is when the entries are on disk. Failure is silent by design: the
    /// actions stay hidden, which is where they were before, and no turn should fail over a menu.
    fn announce_recorded_send(&self, session_id: &str, working_dir: &str) {
        let driver = self.this();
        let (session_id, working_dir) = (session_id.to_owned(), working_dir.to_owned());
        self.runtime.spawn(async move {
            let config_dir = driver
                .deps
                .settings
                .claude_config_dir(Some(&working_dir))
                .await;
            let locations = SessionLocations::new(config_dir, &driver.deps.paths);
            let Some(recorded) =
                read_last_recorded_send(&locations, &session_id, &working_dir).await
            else {
                return;
            };
            driver.broadcast(
                &session_id,
                MessageType::SEND_RECORDED,
                object([
                    ("sessionId", session_id.clone().into()),
                    ("uuid", recorded.uuid.into()),
                    ("canRewind", recorded.can_rewind.into()),
                    ("text", recorded.text.into()),
                ]),
            );
        });
    }

    fn spawn_auth_diagnosis(&self, session_id: &str, working_dir: &str, message: &str) {
        let driver = self.this();
        let (session_id, working_dir, message) = (
            session_id.to_owned(),
            working_dir.to_owned(),
            message.to_owned(),
        );
        self.runtime.spawn(async move {
            let config_dir = driver
                .deps
                .settings
                .claude_config_dir(Some(&working_dir))
                .await;
            diagnose_auth_error(&driver.deps.sessions, &config_dir, &session_id, &message).await;
        });
    }

    /// A message held for the end of the turn is a turn of its own, in the same queue as every
    /// other.
    fn enqueue_held_message(&self, session_id: &str, working_dir: &str, content: String) {
        let driver = self.this();
        let (task_id_tx, task_id_rx) = oneshot::channel::<String>();
        let work = {
            let (driver, session_id, content) = (driver.clone(), session_id.to_owned(), content);
            Work::new(move |_is_cancelled| async move {
                // Told to the chat as well as to the CLI, the way an ordinary user message is
                // (see SEND_MESSAGE: it writes to stdin AND broadcasts).
                //
                // Writing to stdin alone puts the message in the transcript and in front of the
                // model, but NOT in the chat's own list: the CLI does not echo user messages back
                // on stdout - measured, only `tool_result` entries come back that way - so the
                // webview never learns about anything it did not send itself. Echo before writing
                // so even an immediate CLI response follows its prompt in the chat. A failed write
                // remains visible via SERVICE_ERROR.
                driver.broadcast(
                    &session_id,
                    MessageType::USER_MESSAGE_BROADCAST,
                    object([
                        ("content", content.clone().into()),
                        ("sessionId", session_id.clone().into()),
                    ]),
                );
                let sent = driver
                    .send_message_to_process(&session_id, &content, None, false, None)
                    .await
                    .map_err(|error| -> WorkError { Box::new(error) })?;
                tracing::info!(
                    "Held message for {session_id} after turn: {}",
                    if sent { "sent" } else { "FAILED to send" }
                );
                if !sent {
                    return Err("Claude could not accept a message held for the next turn.".into());
                }
                if let Ok(task_id) = task_id_rx.await {
                    if driver.deps.tasks.limiter().get(&task_id).is_some() {
                        driver.broadcast(&session_id, MessageType::STREAM_START, Map::new());
                    }
                }
                Ok(true)
            })
        };
        let failing = driver.clone();
        let failing_session = session_id.to_owned();
        let turn = TurnRequest::new(session_id, working_dir, work, move |error| {
            failing.broadcast(
                &failing_session,
                MessageType::SERVICE_ERROR,
                object([("error", error.to_string().into())]),
            );
        });
        match self.deps.tasks.limiter().enqueue(turn) {
            Ok(task) => {
                let _ = task_id_tx.send(task.id);
            }
            Err(error) => tracing::warn!(%error, "could not queue the message held for the turn"),
        }
    }

    // --- the permission prompt ------------------------------------------------------------------

    /// When the CLI asks permission for a file edit, make that edit reviewable while the user
    /// decides. Deliberately not awaited by the stream handler: reading the setting and the file
    /// both touch disk, and the permission prompt must reach the webview immediately.
    fn maybe_open_permission_diff(&self, session_id: &str, event: &Value) {
        if event.get("type").and_then(Value::as_str) != Some("control_request") {
            return;
        }
        let Some(request) = event.get("request").filter(|r| r.is_object()) else {
            return;
        };
        if request.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
            return;
        }
        let (Some(tool_name), Some(Value::Object(tool_input))) = (
            request.get("tool_name").and_then(Value::as_str),
            request.get("input"),
        ) else {
            return;
        };
        let working_dir = self
            .deps
            .sessions
            .get_session(session_id)
            .map(|session| session.working_dir)
            .filter(|dir| !dir.is_empty());
        let review = PermissionReview {
            session_id: session_id.to_owned(),
            working_dir,
            tool_name: tool_name.to_owned(),
            tool_input: tool_input.clone(),
            tool_use_id: request
                .get("tool_use_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            control_request_id: match event.get("request_id") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(id)) => id.clone(),
                Some(other) => other.to_string(),
            },
        };
        let driver = self.this();
        self.runtime.spawn(async move {
            driver.prepare_permission_review(review).await;
        });
    }

    /// Store the proposed change for review, so the answer can name hunks rather than ship file
    /// contents back: what gets written is then the text that was diffed, not something
    /// reassembled from what a viewer rendered.
    ///
    /// Stored whatever the `diffSurface` setting says. It decides WHERE the change is reviewed
    /// (the webview asks for every review it wants on screen, unprompted ones included), not
    /// whether it is: skipping the entry would leave that reviewer with nothing to look at. This
    /// function only stores; it opens no surface.
    ///
    /// The permission prompt does not wait for it, and works without it: an edit that has no
    /// stored preview is answered like any other request.
    pub async fn prepare_permission_review(&self, review: PermissionReview) {
        tracing::debug!(
            session_id = %review.session_id,
            tool = %review.tool_name,
            "a permission request is awaiting an answer"
        );
        // The proposal is resolved against the file, stored under the tool use id and watched from
        // the moment it exists, so a change that lands while the user is still reading is reported
        // (#359). Nothing is stored for a tool that edits no file.
        self.reviews().prepare_permission_review(review).await;
    }

    // --- the exit ---------------------------------------------------------------------------------

    /// The CLI's `close` handler: its final output has been handled, now the process is gone.
    pub(crate) fn finish_close(&self, process: &Arc<SessionProcess>, exit: ExitInfo) {
        let session_id = process.session_id();
        let pid = process.child_pid();
        let limiter = self.deps.tasks.limiter();
        self.idle.active(&process.serial());
        // A prewarmed CLI that never received a message has no turn to fail or end; the next
        // send starts a new one and reports what goes wrong.
        let was_prewarmed_idle = process.clear_prewarm();
        // Capture process-bound work even if last-subscriber cleanup already removed the session.
        // Its slot must not linger forever in "stopping".
        let closing_task_id = limiter.task_for_process(session_id, Some(pid));

        if !self.is_current(process) {
            // The registry entry went with the pipes (`SpawnSpec::registered`).
            if let Some(task_id) = &closing_task_id {
                limiter.release(session_id, Outcome::Failed, Some(task_id));
            }
            if self.deps.sessions.get_session(session_id).is_none() {
                self.held.clear_messages_for_session(session_id);
                lock(&self.state).sessions_with_result.remove(session_id);
                self.tool_uses.clear(session_id);
                self.deps.workflows.stop_session(session_id);
            }
            self.forget_process(process);
            process.mark_drained();
            return;
        }

        let code = exit.code;
        let code_text = code.map_or_else(|| "null".to_owned(), |code| code.to_string());
        tracing::info!(
            session_id,
            "Claude CLI process exited with code: {code_text}"
        );

        // Nothing held for this session will ever be delivered now - there is no turn left to
        // end. Dropped rather than kept, so it cannot surface in whatever session reuses the id.
        self.held.clear_messages_for_session(session_id);

        // We killed this process ourselves so the next message can respawn it with new spawn-time
        // settings or credentials. Skip failure reporting and STREAM_END, which would otherwise
        // flash an error between the old and replacement CLIs.
        let restarting =
            lock(&self.state).sessions_restarting.contains(session_id) || was_prewarmed_idle;

        // The "already in use" error: the next attempt resumes. This happens when a cold-started
        // app reaches an existing session.
        if code != Some(0) && process.session_already_in_use() {
            self.deps.sessions.mark_session_as_spawned(session_id);
        }

        // A retry's prompt that went to this CLI, with nothing from it since to show that it began
        // on a turn, was lost with it: the retry fired before this exit was handled (a wait of
        // 0 ms, after an output-limit failure, is the usual way). The recovery schedules the same
        // prompt again, at once, for a CLI started with `--resume`, so the turn is still being
        // recovered; the exit is not an error of the turn. (Not when we ended the CLI ourselves to
        // start it again: whoever does that is starting the next one, and sends what it has.)
        let mut recovering = self.recovery_waiting(session_id)
            || (!restarting && self.recovery_resend_unread(session_id));
        self.run_exit_gap_hook();

        // Abnormal exit without a result -> propagate the error.
        let had_result = lock(&self.state).sessions_with_result.contains(session_id);
        if code != Some(0) && !had_result && !restarting {
            let stderr = process.stderr();
            let error_message = match js_trim(&stderr) {
                "" => format!("Claude CLI exited with code {code_text}"),
                text => text.to_owned(),
            };
            // While a retry is scheduled the recovery status tells the user what happened and what
            // comes next; an error banner would claim the turn failed. If the retries run out,
            // recovery reports that failure itself. A retry that is already pending has dealt
            // with this exit: asking the recovery again would end its cycle if the retry's timer
            // fired in the meantime (a prompt scheduled again for this very exit is due at once).
            if !recovering {
                recovering = self.recovery_observe_exit(session_id, &error_message);
            }
            if !recovering {
                self.broadcast(
                    session_id,
                    MessageType::SERVICE_ERROR,
                    object([
                        ("type", MessageType::CLI_EXIT_ERROR.as_str().into()),
                        ("reason", error_message.clone().into()),
                        ("error", error_message.clone().into()),
                        ("exitCode", code.map_or(Value::Null, Value::from)),
                    ]),
                );
            }
            // Diagnose authentication errors.
            self.spawn_auth_diagnosis(session_id, process.working_dir(), &error_message);
        }

        // Clean up tracking.
        lock(&self.state).sessions_with_result.remove(session_id);
        self.tool_uses.clear(session_id);

        // On a deliberate restart the session continues in the replacement process, so neither of
        // these applies: tearing down the workflow tracker would drop progress the new CLI still
        // reports on, and STREAM_END would end a stream the user never stopped. The respawn emits
        // its own STREAM_START.
        if !restarting {
            self.deps.workflows.stop_session(session_id);
            self.broadcast(session_id, MessageType::STREAM_END, Map::new());
        }

        // Release only the process reference (keep the session record: subscribers may remain).
        self.deps.sessions.set_process(session_id, None);
        self.forget_process(process);
        if !restarting && !recovering {
            if let Some(task_id) = &closing_task_id {
                limiter.release(session_id, Outcome::Failed, Some(task_id));
            }
        }
        process.mark_drained();
    }

    // --- idle processes ---------------------------------------------------------------------------

    /// The turn is over and the CLI is waiting: let the idle budget retire it if too many stay
    /// warm. Only a process that can be resumed is ever retired - one with a result, no pending
    /// permission, no recovery, no running background task and nothing queued for the session.
    pub(crate) fn mark_process_idle(self: &Arc<Self>, session_id: &str) {
        let Some(process) = self.session_process(session_id) else {
            return;
        };
        let session = session_id.to_owned();
        let (driver_weak, process_weak) = (Arc::downgrade(self), Arc::downgrade(&process));
        let can_retire = {
            let (driver, process, session) =
                (driver_weak.clone(), process_weak.clone(), session.clone());
            move || {
                let (Some(driver), Some(process)) = (driver.upgrade(), process.upgrade()) else {
                    return false;
                };
                let Some(record) = driver.deps.sessions.get_session(&session) else {
                    return false;
                };
                let (has_result, restarting) = {
                    let state = lock(&driver.state);
                    (
                        state.sessions_with_result.contains(&session),
                        state.sessions_restarting.contains(&session),
                    )
                };
                driver.is_current(&process)
                    && !driver.deps.sessions.is_shutting_down()
                    && !record.streaming
                    && record.pending_control_requests.is_empty()
                    && has_result
                    && !restarting
                    && !driver.is_start_pending(&session)
                    && !driver.recovery_waiting(&session)
                    && !driver.deps.workflows.has_running(&session)
                    && !driver.deps.tasks.limiter().has_task(&session)
            }
        };
        let retire = move || async move {
            let (Some(driver), Some(process)) = (driver_weak.upgrade(), process_weak.upgrade())
            else {
                return Ok(());
            };
            // Serialize retirement with process creation, so a new prompt waits for the old
            // writer to close before --resume can claim its JSONL.
            match driver.begin_start(&session) {
                StartSlot::Wait(_) => Ok(()),
                StartSlot::Mine(token) => {
                    let outcome = driver
                        .restart_claude_session_process(&session, &process)
                        .await
                        .map(|()| false);
                    token.finish(outcome.clone());
                    outcome.map(|_| ()).map_err(|error| error.0)
                }
            }
        };
        self.idle.idle(process.serial(), can_retire, retire);
    }
}
