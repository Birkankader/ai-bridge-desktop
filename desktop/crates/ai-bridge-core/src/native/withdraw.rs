//! Taking the last turn of a built-in chat back, so its message can be sent again (as it was or
//! edited) in the same chat, or, when the user stopped it before the model answered anything, put
//! back in the composer (`reason` `stopped`).
//!
//! This is not a version tree. Nothing in the journal is edited or reused: one append-only
//! `turn_withdrawn` record names the turn, the provider view (`compaction::context::view`) leaves every
//! record of that run out, and the message goes out as an ordinary new turn with its own run id and
//! message id. The files the withdrawn turn changed are put back by the checkpoint restore the webview
//! runs first; nothing here touches the workspace.
//!
//! The record is always written after the withdrawn turn's `turn_ended` and before the next
//! `turn_started`. `Store::read_page` cuts a journal only at a `turn_started`, so a page that holds the
//! withdrawn turn always holds its withdrawal too (`pages_keep_a_withdrawal_with_its_turn` pins it).
use super::{goal, NativeRuntime};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A send that was checked and is ready to be taken back. It holds what the new turn needs.
pub struct Withdrawal {
    pub session_id: String,
    pub message_id: String,
    pub run_id: String,
    /// The original `turn_started.content`.
    pub content: String,
    /// The original attachments, rebuilt in the form a send carries them.
    pub attachments: Vec<Value>,
    /// The `seq` of the journal's last record when this was prepared.
    pub head_seq: u64,
}

fn seq(record: &Value) -> u64 {
    record["seq"].as_u64().unwrap_or(0)
}

/// The turn `message_id` started, when it may be taken back: the index of its `turn_started` and its
/// run id. The refusals are shown to the user as they are.
pub(crate) fn target(records: &[Value], message_id: &str) -> Result<(usize, String), String> {
    let last = records
        .iter()
        .rposition(|r| r["event"]["type"] == "turn_started")
        .ok_or("That message is not in this chat.")?;
    if records[last]["event"]["messageId"] != message_id {
        return Err(if records
            .iter()
            .any(|r| r["event"]["type"] == "turn_started" && r["event"]["messageId"] == message_id)
        {
            "Only the last reply can be regenerated."
        } else {
            "That message is not in this chat."
        }
        .into());
    }
    let start = &records[last];
    let run = start["runId"]
        .as_str()
        .filter(|run| !run.is_empty())
        .ok_or("That message is not in this chat.")?;
    let of_run = || records.iter().filter(|r| r["runId"] == run);
    if !of_run().any(|r| r["event"]["type"] == "turn_ended") {
        return Err("The reply is still running.".into());
    }
    if records
        .iter()
        .any(|r| r["event"]["type"] == "turn_withdrawn" && r["event"]["withdrawnRunId"] == run)
    {
        return Err("That reply was already replaced.".into());
    }
    if !start["event"]["origin"].is_null() {
        return Err("Only a message you sent can be sent again.".into());
    }
    if of_run().any(|r| {
        r["event"]["type"].as_str().is_some_and(|kind| {
            kind.starts_with("delegation_")
                || kind.starts_with("task_plan_")
                || kind.starts_with("goal_")
        })
    }) {
        return Err(
            "This turn started tasks, a plan or a goal; use Fork conversation from here instead."
                .into(),
        );
    }
    // The view leaves a withdrawn run out whole, and with it the notice that an outside tool may or
    // may not have done its work; the model could not be told, so the turn stays.
    if of_run().any(|r| r["event"]["type"] == "mcp_uncertain") {
        return Err(
            "A tool of this turn may have changed something outside the chat; use Fork conversation from here instead."
                .into(),
        );
    }
    if records[last + 1..].iter().any(|r| {
        r["event"]["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("compaction_"))
    }) {
        return Err(
            "The chat was summarized after this reply; use Fork conversation from here instead."
                .into(),
        );
    }
    if start["event"]["attachments"]
        .as_array()
        .is_some_and(|all| all.iter().any(|a| a["type"] == "team"))
    {
        return Err(
            "A message with a team template cannot be sent again; use Fork conversation from here."
                .into(),
        );
    }
    if goal::current(records).is_some_and(|g| g.working()) {
        return Err("Pause the goal first.".into());
    }
    Ok((last, run.to_owned()))
}

/// What a run may hold and still be one the model has not answered: the turn's own frame, what was
/// put into its prompt, the request and the waiting for a reply, never a word, a thought or a tool
/// call of the model.
const UNANSWERED: &[&str] = &[
    "session_started",
    "turn_started",
    "turn_ended",
    "prompt_prefix",
    "prompt_context",
    "project_rules_notice",
    "memory_recall",
    "toolset_snapshot",
    "mcp_server_skipped",
    "mcp_reconnected",
    "model_switched",
    "context_trimmed",
    "hook_run",
    "hook_notice",
    "provider_request",
    "provider_frame",
    "provider_retry",
    "provider_anomaly",
    "provider_recovery",
    "provider_sign_in_needed",
    "provider_sign_in_finished",
    "computer_use_timing",
    "usage",
    "error",
    "workspace_snapshot_pruned",
    "journal_repaired",
    "held_records_kept",
];

/// The turn `message_id` started, when the user stopped it before the model answered anything: the
/// index of its `turn_started` and its run id. Such a turn is taken back whole and its message goes
/// back to the composer, as Escape before a reply does in the CLI.
pub(crate) fn stopped_target(
    records: &[Value],
    message_id: &str,
) -> Result<(usize, String), String> {
    let last = records
        .iter()
        .rposition(|r| r["event"]["type"] == "turn_started")
        .ok_or("That message is not in this chat.")?;
    if records[last]["event"]["messageId"] != message_id {
        return Err("That message is not the last of this chat.".into());
    }
    let start = &records[last];
    let run = start["runId"]
        .as_str()
        .filter(|run| !run.is_empty())
        .ok_or("That message is not in this chat.")?;
    let of_run = || records.iter().filter(|r| r["runId"] == run);
    match of_run().find(|r| r["event"]["type"] == "turn_ended") {
        None => return Err("The reply is still running.".into()),
        Some(ended) if ended["event"]["status"] != "cancelled" => {
            return Err("The reply was not stopped.".into())
        }
        Some(_) => {}
    }
    if records
        .iter()
        .any(|r| r["event"]["type"] == "turn_withdrawn" && r["event"]["withdrawnRunId"] == run)
    {
        return Err("That reply was already taken back.".into());
    }
    if !start["event"]["origin"].is_null() {
        return Err("Only a message you sent goes back to the composer.".into());
    }
    if let Some(kind) = of_run()
        .filter_map(|r| r["event"]["type"].as_str())
        .find(|kind| !UNANSWERED.contains(kind))
    {
        return Err(format!("The model had already answered ({kind})."));
    }
    if records[last + 1..].iter().any(|r| {
        r["event"]["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("compaction_"))
    }) {
        return Err("The chat was summarized after this message.".into());
    }
    Ok((last, run.to_owned()))
}

fn changed() -> String {
    "A stored attachment of this message is missing or changed.".into()
}

/// The inverse of `save_attachments` for what it stored: the attachments of a send, rebuilt from the
/// exact bytes the chat kept. An image carries its bytes, a text file the path of its stored copy
/// to read and the `sourcePath` it was first attached from, which the new turn records again.
pub(crate) fn resend_attachments(dir: &Path, stored: &[Value]) -> Result<Vec<Value>, String> {
    let mut out = Vec::with_capacity(stored.len());
    for attachment in stored {
        match attachment["type"].as_str() {
            Some("image") => {
                use base64::Engine as _;
                // Checks the name, the size and the SHA-256 against what the journal recorded.
                let bytes =
                    super::compaction::context::image_bytes(dir, attachment).ok_or_else(changed)?;
                out.push(json!({
                    "type":"image",
                    "fileName":attachment["fileName"].as_str().unwrap_or("image"),
                    "mimeType":attachment["mimeType"],
                    "base64":base64::engine::general_purpose::STANDARD.encode(bytes),
                }));
            }
            Some("file") => {
                let hash = attachment["sha256"].as_str().ok_or_else(changed)?;
                let name = format!("{hash}.txt");
                if hash.len() != 64
                    || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                    || attachment["path"].as_str() != Some(&format!("files/{name}"))
                {
                    return Err(changed());
                }
                let path = dir.join("files").join(&name);
                let regular = std::fs::symlink_metadata(&path)
                    .is_ok_and(|metadata| metadata.file_type().is_file());
                let intact = regular
                    && std::fs::read(&path)
                        .is_ok_and(|bytes| super::tools::files::hash(&bytes) == hash);
                if !intact {
                    return Err(changed());
                }
                out.push(json!({
                    "type":"file",
                    "fileName":attachment["fileName"].as_str().unwrap_or("file.txt"),
                    "absolutePath":path.to_str().ok_or_else(changed)?,
                    // Where the file came from the first time; the stored copy is only where the
                    // bytes are read.
                    "sourcePath":attachment["sourcePath"],
                }));
            }
            _ => return Err(changed()),
        }
    }
    Ok(out)
}

impl NativeRuntime {
    /// Check that the last turn of `session` may be taken back and gather what sending it again
    /// needs. Read-only: nothing is written until [`Self::withdraw_turn`].
    pub fn prepare_withdrawal(
        &self,
        cwd: &str,
        session: &str,
        message_id: &str,
    ) -> Result<Withdrawal, String> {
        self.store.ensure_root(cwd, session)?;
        let records = self.store.read(cwd, session)?;
        let (index, run_id) = target(&records, message_id)?;
        let start = &records[index]["event"];
        let stored = start["attachments"].as_array().cloned().unwrap_or_default();
        let attachments = resend_attachments(&self.store.directory(cwd, session)?, &stored)?;
        Ok(Withdrawal {
            session_id: session.to_owned(),
            message_id: message_id.to_owned(),
            run_id,
            content: start["content"].as_str().unwrap_or("").to_owned(),
            attachments,
            head_seq: records.last().map_or(0, seq),
        })
    }

    /// Check that the last turn of `session` was stopped before the model answered anything, and
    /// gather its message and attachments for the composer. Read-only, like
    /// [`Self::prepare_withdrawal`]; a team the message picked comes back as the team it named.
    pub fn prepare_stopped_withdrawal(
        &self,
        cwd: &str,
        session: &str,
        message_id: &str,
    ) -> Result<Withdrawal, String> {
        self.store.ensure_root(cwd, session)?;
        let records = self.store.read(cwd, session)?;
        let (index, run_id) = stopped_target(&records, message_id)?;
        let start = &records[index]["event"];
        let dir = self.store.directory(cwd, session)?;
        let mut attachments = Vec::new();
        for stored in start["attachments"].as_array().into_iter().flatten() {
            if stored["type"] == "team" {
                attachments.push(json!({"type":"team","id":stored["id"],"name":stored["name"]}));
            } else {
                attachments.extend(resend_attachments(&dir, std::slice::from_ref(stored))?);
            }
        }
        Ok(Withdrawal {
            session_id: session.to_owned(),
            message_id: message_id.to_owned(),
            run_id,
            content: start["content"].as_str().unwrap_or("").to_owned(),
            attachments,
            head_seq: records.last().map_or(0, seq),
        })
    }

    /// Write the `turn_withdrawn` record. Refused while the chat has a running turn, a compaction or a
    /// restore, as a fork is. If the new turn then fails to start, the chat has a withdrawn last turn
    /// and no new one: nothing is lost, and sending the message again is an ordinary send.
    pub fn withdraw_turn(
        &self,
        cwd: &str,
        withdrawal: &Withdrawal,
        reason: &str,
        roots: &[PathBuf],
    ) -> Result<(), String> {
        let _operation = self
            .checkpoints
            .reserve_run(&withdrawal.session_id, roots)?;
        let journal = self.store.shared(cwd, &withdrawal.session_id)?;
        if super::lock(&journal).records.last().map_or(0, seq) != withdrawal.head_seq {
            return Err("The chat changed; try again.".into());
        }
        self.emit(
            &journal,
            &uuid::Uuid::new_v4().to_string(),
            json!({
                "type":"turn_withdrawn",
                "messageId":withdrawal.message_id,
                "withdrawnRunId":withdrawal.run_id,
                "reason":reason,
            }),
            None,
        )
    }
}

#[cfg(test)]
mod tests;
