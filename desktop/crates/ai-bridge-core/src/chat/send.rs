//! Writing to a session's CLI: prompts, interrupts, control requests and responses.
//!
//! Ports `validateSteeringMessage`, `sendMessageToProcess`, `sendInterruptToProcess`,
//! `sendToolResultToProcess`, `sendSetModelToProcess`, `sendSetPermissionModeToProcess`,
//! `sendControlRequestToProcess` and `sendControlResponseToProcess` of
//! `backend/src/core/claude-process.ts`.
//!
//! Every line is the JSON the CLI's `--input-format stream-json` reads, one object per line. The
//! `control_request` / `control_response` pairs are our own use of the stdin/stdout protocol
//! (CLAUDE.md core principle 4): `set_model` and `set_permission_mode` are undocumented subtypes
//! and only ever an optimisation - the official fallback (a respawn with `--model` /
//! `--permission-mode` on the next message) needs no extra code and cannot be forgotten.

use super::argv::is_known_input_mode;
use super::text_only::is_text_only_model;
use super::{lock, object, ChatDriver, ChatError};
use crate::images::ImageAttachment;
use crate::protocol::MessageType;
use crate::recovery::api_recovery::RecoveryPrompt;
use crate::sessions::input_mode::cli_flag_for_input_mode;
use crate::sessions::js::js_trim_start;
use crate::time::now_millis;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// A lowercase base-36 token for a request id (`Math.random().toString(36).substring(2, 15)`).
pub(crate) fn random_request_id() -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut bits = uuid::Uuid::new_v4().as_u128();
    let mut id = String::new();
    while id.len() < 11 {
        id.push(DIGITS[(bits % 36) as usize] as char);
        bits /= 36;
    }
    id
}

/// The `interrupt` control request, as one line.
pub(crate) fn interrupt_line(request_id: &str) -> String {
    json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "interrupt" }
    })
    .to_string()
}

/// The first 200 characters of a line, for the log: base64 images must not flood it.
fn log_preview(text: &str) -> String {
    let length = text.chars().count();
    if length > 200 {
        format!(
            "{}... ({} bytes total)",
            text.chars().take(200).collect::<String>(),
            text.len()
        )
    } else {
        text.to_owned()
    }
}

/// The content blocks of a message's images. A text-only model gets a description instead (the
/// local description of an image: size, regions, text; [`crate::images`]), and a description that
/// fails still never lets the image through to a model that would fail on it (`imageBlocks`).
async fn image_blocks(images: &[&Value], as_text: bool) -> Vec<Value> {
    if !as_text {
        return images
            .iter()
            .map(|image| {
                json!({ "type": "image", "source": {
                    "type": "base64",
                    "media_type": image.get("mimeType").cloned().unwrap_or(Value::Null),
                    "data": image.get("base64").cloned().unwrap_or(Value::Null)
                } })
            })
            .collect();
    }
    let text = |image: &Value, key: &str| {
        image
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let attachments: Vec<ImageAttachment> = images
        .iter()
        .map(|image| ImageAttachment {
            file_name: text(image, "fileName"),
            mime_type: text(image, "mimeType"),
            base64: text(image, "base64"),
        })
        .collect();
    crate::images::image_blocks(&attachments, true).await
}

impl ChatDriver {
    /// The session's CLI when its stdin can be written to.
    fn writable_process(&self, session_id: &str) -> Option<Arc<super::SessionProcess>> {
        let process = self.session_process(session_id).filter(|p| p.writable());
        if process.is_none() {
            tracing::warn!(session_id, "No writable stdin for session");
        }
        process
    }

    /// Write a line to the session's CLI. `false` when there is no writable CLI or the write
    /// failed.
    async fn write_to_session(&self, session_id: &str, line: &str, what: &str) -> bool {
        let Some(process) = self.writable_process(session_id) else {
            return false;
        };
        tracing::info!("Sending {what} to stdin: {}", log_preview(line));
        match process.write_line(line).await {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(session_id, %error, "writing to the CLI failed");
                false
            }
        }
    }

    /// Whether a message typed during a turn may be steered into it: not a slash command (the CLI
    /// would refuse it) and not during API recovery. The message stays queued otherwise.
    pub fn validate_steering_message(&self, session_id: &str, content: &str) -> Result<(), String> {
        if js_trim_start(content).starts_with('/') || self.recovery_forbids_steering(session_id) {
            return Err(
                "Steering is unavailable during commands or API recovery. The message remains queued."
                    .into(),
            );
        }
        Ok(())
    }

    /// Write a prompt to the session's CLI. `Ok(false)`: there is no writable CLI. `Err`: the CLI
    /// did not take the write (it failed, closed, or took longer than the send timeout) - the
    /// turn fails with the message.
    ///
    /// `attachments` are as the window sent them: images become image blocks, files and folders
    /// put their paths in front of the prompt. With a `steering_message_id` the message is
    /// written for a turn that is already running, tagged with that id so the CLI replays it
    /// back; unless a tool is running, an `interrupt` goes in the same write first.
    pub async fn send_message_to_process(
        &self,
        session_id: &str,
        content: &str,
        attachments: Option<&[Value]>,
        internal_recovery: bool,
        steering_message_id: Option<&str>,
    ) -> Result<bool, ChatError> {
        let Some(process) = self.writable_process(session_id) else {
            return Ok(false);
        };
        let limiter = self.deps.tasks.limiter();
        let pid = process.child_pid();

        // API recovery sees the message first: it may swap the prompt for `/compact` (the held
        // message is sent after it) and refuses one larger than the whole window.
        let begun: Option<RecoveryPrompt>;
        if self.has_state(session_id) && !internal_recovery && steering_message_id.is_none() {
            limiter.set_process(session_id, Some(pid));
            let task_id = limiter.task_for_process(session_id, Some(pid));
            self.with_state(session_id, |state| state.task_id = task_id);
            let prompt = self.recovery_begin(
                session_id,
                RecoveryPrompt {
                    content: content.to_owned(),
                    echo: None,
                    attachments: attachments.map(<[Value]>::to_vec),
                },
            )?;
            if prompt.content != content {
                // The replaced prompt is not the user's: tell the chat what is being sent.
                self.broadcast(
                    session_id,
                    MessageType::USER_MESSAGE_BROADCAST,
                    object([
                        ("sessionId", session_id.into()),
                        ("content", prompt.content.clone().into()),
                    ]),
                );
            }
            begun = Some(prompt);
        } else {
            begun = None;
        }
        let (content, attachments): (&str, Option<&[Value]>) = match &begun {
            Some(prompt) => (prompt.content.as_str(), prompt.attachments.as_deref()),
            None => (content, attachments),
        };
        lock(&self.state).sessions_with_result.remove(session_id);

        let attachments = attachments.unwrap_or(&[]);
        // File and folder paths go in front of the prompt.
        let file_paths: Vec<&str> = attachments
            .iter()
            .filter(|a| a.get("type").and_then(Value::as_str) != Some("image"))
            .map(|a| a.get("absolutePath").and_then(Value::as_str).unwrap_or(""))
            .collect();
        let final_content = if file_paths.is_empty() {
            content.to_owned()
        } else {
            format!("{}\n\n{}", file_paths.join("\n"), content)
        };

        // Only images become image blocks.
        let images: Vec<&Value> = attachments
            .iter()
            .filter(|a| a.get("type").and_then(Value::as_str) == Some("image"))
            .collect();
        let message_content = if images.is_empty() {
            Value::String(final_content)
        } else {
            let mut blocks = Vec::new();
            if !final_content.is_empty() {
                blocks.push(json!({ "type": "text", "text": final_content }));
            }
            // An image block would fail a text-only model's request, and every later one with
            // it, since the image stays in the conversation. It gets a description.
            let (names, listed) = self
                .with_state(session_id, |state| {
                    (state.budget.model_names(), state.text_only_models.clone())
                })
                .unwrap_or_default();
            let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let as_text = is_text_only_model(&listed, &name_refs);
            if as_text {
                tracing::info!(
                    "Describing {} image(s) as text for {}",
                    images.len(),
                    names.join(" / ")
                );
            }
            blocks.extend(image_blocks(&images, as_text).await);
            Value::Array(blocks)
        };

        // Send now, while the model is thinking or writing: interrupt that response first, in the
        // same write. The CLI then goes on to the message waiting in stdin; an interrupt that
        // finds the turn already over changes nothing. The other order could interrupt the turn
        // this very message just started.
        let interrupt_first = steering_message_id
            .filter(|_| !self.tool_uses.has_open(session_id))
            .map(|id| interrupt_line(&format!("steer-{id}")));
        let mut user = Map::new();
        user.insert("type".into(), "user".into());
        if let Some(id) = steering_message_id {
            user.insert("uuid".into(), id.into());
        }
        user.insert(
            "message".into(),
            json!({ "role": "user", "content": message_content }),
        );
        let user_line = Value::Object(user).to_string();
        let text = match interrupt_first {
            Some(interrupt) => format!("{interrupt}\n{user_line}"),
            None => user_line,
        };

        tracing::info!("Sending to stdin: {}", log_preview(&text));
        limiter.set_process(session_id, Some(pid));
        let sending_task_id = limiter.task_for_process(session_id, Some(pid));

        // The write ends one of three ways: the pipe takes it, the CLI closes first, or the pipe
        // stalls. A stalled prompt must not be written late, after its task failed.
        let written: Result<(), String> = tokio::select! {
            outcome = tokio::time::timeout(self.config.send_timeout, process.write_line(&text)) => {
                match outcome {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(_) => {
                        process.abandon_stdin().await;
                        Err(format!(
                            "Claude did not accept the message within {} seconds.",
                            super::SEND_TIMEOUT.as_secs()
                        ))
                    }
                }
            }
            _ = process.wait_exit() => Err("Claude closed before accepting the message.".to_owned()),
        };
        written.map_err(ChatError)?;

        // The CLI now has a message to record, so a later respawn resumes this session.
        self.deps.sessions.mark_session_as_spawned(session_id);
        process.clear_prewarm();
        // Turn in flight - cleared on the CLI `result` event (turn end) or on STREAM_END (the
        // process-death safety net inside the registry's session broadcast).
        if sending_task_id.is_none()
            || limiter.task_for_process(session_id, Some(pid)) == sending_task_id
        {
            self.deps.sessions.set_streaming(session_id, true);
        }
        Ok(true)
    }

    /// Ask the CLI to stop the current turn. Stops the current generation gracefully over stdin
    /// instead of killing it: the CLI stops the turn and goes on to the next message waiting in
    /// stdin. `false` when nothing could be written; the caller then ends the CLI itself.
    pub async fn send_interrupt_to_process(&self, session_id: &str) -> bool {
        self.cancel_api_recovery(session_id);
        let Some(process) = self.session_process(session_id) else {
            tracing::warn!(session_id, "No writable stdin for session");
            return false;
        };
        match process.plan_interrupt(self) {
            super::process::InterruptPlan::Unwritable => {
                tracing::warn!(session_id, "No writable stdin for session");
                false
            }
            super::process::InterruptPlan::Kill => {
                // An interrupt cannot withdraw input already buffered by the CLI. An explicit Stop
                // must also prevent that input starting another turn.
                process.kill_tree();
                true
            }
            super::process::InterruptPlan::Write(line) => {
                tracing::info!("Sending interrupt to stdin: {line}");
                process.write_line(&line).await.is_ok()
            }
        }
    }

    /// Write a `tool_result` to the CLI. Unlike a plain user message the content is an array of
    /// `tool_result` blocks.
    pub async fn send_tool_result_to_process(&self, session_id: &str, tool_result: Value) -> bool {
        let line = json!({
            "type": "user",
            "message": { "role": "user", "content": [tool_result] }
        })
        .to_string();
        self.write_to_session(session_id, &line, "tool_result")
            .await
    }

    /// Switch a live CLI's model (`set_model`; valid for the process's lifetime). The budget
    /// follows the choice even when no CLI is running, so the next preflight judges the right
    /// model.
    pub async fn send_set_model_to_process(&self, session_id: &str, model: Option<&str>) -> bool {
        if let Some(model) = model {
            self.with_state(session_id, |state| state.budget.set_model(model));
        }
        let mut request = Map::new();
        request.insert("subtype".into(), "set_model".into());
        if let Some(model) = model {
            request.insert("model".into(), model.into());
        }
        let line = json!({
            "type": "control_request",
            "request_id": format!("set_model_{}", now_millis()),
            "request": Value::Object(request)
        })
        .to_string();
        self.write_to_session(session_id, &line, "set_model").await
    }

    /// Ask a LIVE CLI to switch its permission mode right now.
    ///
    /// `--permission-mode` is a spawn-time flag, so a mode the user picks WHILE Claude is working
    /// reached the CLI only on the next message, via the respawn in `ensure_claude_process`. The
    /// reported case is exactly that gap - a plan approved with "auto-accept" kept asking for
    /// every edit of the very turn it was approved for (#393). Measured against CLI 2.1.170: the
    /// CLI took `set_permission_mode` mid-turn with `{"subtype":"success"}`, announced the new
    /// mode on `system/status`, and made the remaining edits without asking again.
    ///
    /// Undocumented subtype, so BEST-EFFORT and never the only path (CLAUDE.md principle 4):
    /// accepted, the CLI announces the mode on `system/status`, the stream handler adopts it and
    /// the next message finds the live mode already equal, so no respawn happens; refused or no
    /// live process, the recorded mode stays as it was and the next message respawns under the
    /// new flag exactly as before.
    ///
    /// Takes our InputMode vocabulary, so callers never translate on their own.
    pub async fn send_set_permission_mode_to_process(
        &self,
        session_id: &str,
        input_mode: &str,
    ) -> bool {
        if !is_known_input_mode(input_mode) {
            tracing::warn!(input_mode, "Unknown input mode; not sending to CLI");
            return false;
        }
        let Some(flag) = cli_flag_for_input_mode(input_mode) else {
            return false;
        };
        if self.writable_process(session_id).is_none() {
            // Not an error: with no live CLI there is nothing to switch, and the mode the
            // webview holds will be passed as `--permission-mode` on the next spawn.
            tracing::info!(
                session_id,
                input_mode,
                "No live CLI; the mode applies at next spawn"
            );
            return false;
        }
        let line = json!({
            "type": "control_request",
            "request_id": format!("set_permission_mode_{}", now_millis()),
            "request": { "subtype": "set_permission_mode", "mode": flag }
        })
        .to_string();
        self.write_to_session(
            session_id,
            &line,
            &format!("set_permission_mode \"{flag}\""),
        )
        .await
    }

    /// Write an arbitrary `control_request` to the CLI.
    ///
    /// The way to run slash commands the CLI refuses in a non-interactive (stream-json) session
    /// (`/reload-plugins`, `/btw`): sent as command text the CLI refuses with `isn't available in
    /// this environment`, but it accepts the control_request that does the same work (#270). The
    /// caller picks the request id: the `control_response` is broadcast as a CLI event as it is,
    /// so the webview picks out the answer to its own request by this id.
    pub async fn send_control_request_to_process(
        &self,
        session_id: &str,
        request_id: &str,
        request: &Value,
    ) -> bool {
        let line = json!({
            "type": "control_request",
            "request_id": request_id,
            "request": request
        })
        .to_string();
        let subtype = request
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or("undefined");
        self.write_to_session(
            session_id,
            &line,
            &format!("control_request \"{subtype}\" (request_id: {request_id})"),
        )
        .await
    }

    /// Write a `control_response` to the CLI: the answer to a `control_request` of the CLI's such
    /// as `can_use_tool` (a permission prompt), ExitPlanMode or AskUserQuestion. When it names the
    /// request it answers, every window of the session is told the request is resolved.
    pub async fn send_control_response_to_process(
        &self,
        session_id: &str,
        response: Value,
    ) -> bool {
        let request_id = response
            .get("request_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let line = json!({ "type": "control_response", "response": response }).to_string();
        if !self
            .write_to_session(session_id, &line, "control_response")
            .await
        {
            return false;
        }
        if let Some(request_id) = request_id {
            self.broadcast(
                session_id,
                MessageType::PERMISSION_RESOLVED,
                object([("controlRequestId", Value::String(request_id))]),
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_id_is_a_short_base_36_token() {
        let id = random_request_id();
        assert_eq!(id.len(), 11);
        assert!(id
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()));
        assert_ne!(id, random_request_id());
    }

    #[test]
    fn the_interrupt_line_is_the_control_request_the_cli_reads() {
        assert_eq!(
            interrupt_line("r1"),
            r#"{"type":"control_request","request_id":"r1","request":{"subtype":"interrupt"}}"#
        );
    }

    #[tokio::test]
    async fn images_become_base64_source_blocks() {
        let image = json!({ "type": "image", "fileName": "example.png", "mimeType": "image/png", "base64": "ZmFrZQ==" });
        assert_eq!(
            image_blocks(&[&image], false).await,
            vec![json!({ "type": "image", "source": {
                "type": "base64", "media_type": "image/png", "data": "ZmFrZQ==" } })]
        );
    }

    #[tokio::test]
    async fn images_for_a_text_only_model_never_reach_it_as_image_blocks() {
        // Not an image at all: the description says so, as text.
        let image =
            json!({ "type": "image", "fileName": "a.png", "mimeType": "image/png", "base64": "x" });
        let blocks = image_blocks(&[&image, &image], true).await;
        assert_eq!(blocks.len(), 2);
        for block in &blocks {
            assert_eq!(block["type"], "text");
            assert!(block["text"].as_str().unwrap().contains("a.png"));
        }
    }

    #[tokio::test]
    async fn a_text_only_model_gets_the_local_description_of_the_picture() {
        // A 2x2 PNG, so the description has a size to report.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let base64 =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png.into_inner());
        let image = json!({ "type": "image", "fileName": "red.png", "mimeType": "image/png", "base64": base64 });
        let blocks = image_blocks(&[&image], true).await;
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["type"], "text");
        let text = blocks[0]["text"].as_str().unwrap();
        assert!(
            text.contains(r#"file="red.png""#) && text.contains("PNG"),
            "{text}"
        );
        assert!(!text.contains(&base64));
    }

    #[test]
    fn a_long_line_is_cut_for_the_log() {
        assert_eq!(log_preview("short"), "short");
        let long = "x".repeat(300);
        let preview = log_preview(&long);
        assert!(preview.starts_with(&"x".repeat(200)));
        assert!(preview.ends_with("... (300 bytes total)"));
    }
}
