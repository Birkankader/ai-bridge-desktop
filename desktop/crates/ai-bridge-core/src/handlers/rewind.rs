//! `REWIND_CODE` and `FORK_SESSION`: `rewindCode.ts` and `forkSession.ts`.
//!
//! Both are the exception recorded in `docs/principle-exceptions/356-rewind-and-fork-hidden-cli-flags.md`.
//! Rewind uses a flag the CLI hides from `--help` and has no fallback: if the flag goes away, the
//! CLI's own message is what the user is shown, and the menu is hidden rather than the feature
//! revived by restoring backups ourselves. Fork does not use the flag: it copies the transcript.
//!
//! The ACK/ERROR split is Node's: every failure of these two is an `ACK { requestId, status:
//! "error", error }`, never an `ERROR`.
//!
//! A rewind writes the project's files, and the installer of an app update would cut it off half way.
//! So `REWIND_CODE` is turned away while an update is being installed (`ACK { status: 'error', error:
//! 'An update is being installed.', reason: 'updateInstalling' }`, nothing run), and a rewind that
//! runs is registered where the install's busy check sees it (`reason: 'rewind'`, see
//! [`crate::rewind`]).

use super::fields;
use crate::app_update::refusal_fields;
use crate::chat::argv::build_checkpointing_env;
use crate::cli::{Env, ExecOptions};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::sessions::js::js_trim;
use crate::sessions::updated::upsert_payload;
use crate::sessions::SessionLocations;
use crate::settings::claude::read_merged_claude_settings;
use serde_json::{Map, Value};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// A rewind reads and rewrites files; give it room without hanging the caller.
const REWIND_TIMEOUT: Duration = Duration::from_secs(60);

/// `ACK { requestId, status: "error", error }`
fn fail(ctx: &Ctx, request: &Envelope, error: impl std::fmt::Display) {
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("error", error.to_string().into()),
        ]),
    );
}

/// An id that goes on a command line or into a file name must be a plain file name: no
/// separators, no `..`, and on Windows no drive or stream colon (`path.basename(id) === id`).
fn is_plain_file_name(id: &str) -> bool {
    let drive_or_stream = cfg!(windows) && id.contains(':');
    !(id.contains("..") || id.contains(['/', '\\']) || drive_or_stream)
}

// --- REWIND_CODE ------------------------------------------------------------------------------

/// Restore the files a send edited back to their state at that send (issue #356).
///
/// The CLI does the whole job behind one flag:
///
/// ```text
/// claude --resume <session> --rewind-files <user message uuid>
/// ```
///
/// `--rewind-files` is a standalone operation - the CLI refuses to take a prompt alongside it - so
/// this runs the binary once and reports what it said. Which files are restored, from which
/// backups, and whether the originals are overwritten are all the CLI's decisions, not ours.
///
/// The env has to carry file checkpointing for the same reason the chat spawn does: without it the
/// CLI answers "File rewinding is not enabled." and exits 1. Reusing [`build_checkpointing_env`]
/// keeps that answer identical to the one the session was recorded under, so a user who turned
/// checkpointing off is told the feature is off rather than being silently handed a rewind that
/// restores nothing.
pub(super) async fn rewind_code(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        fail(&ctx, &request, "Missing sessionId");
        return Ok(());
    };
    let Some(send_uuid) = request.payload_non_empty_str("sendUuid") else {
        fail(&ctx, &request, "Missing sendUuid");
        return Ok(());
    };
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        fail(&ctx, &request, "workingDir is required");
        return Ok(());
    };

    // Both ids go on a command line. They are uuids everywhere they come from, so anything
    // carrying a path separator or `..` is not one and is refused rather than passed on (same
    // guard shape as deleteSession).
    for (name, value) in [("sessionId", session_id), ("sendUuid", send_uuid)] {
        if !is_plain_file_name(value) {
            fail(&ctx, &request, format!("Invalid {name}"));
            return Ok(());
        }
    }

    let services = &ctx.services;
    // Before anything is read. The registration just before the CLI starts looks again, under the
    // lock the busy check reads: that one is the guarantee, this one only answers early.
    if services.install_gate.is_up() {
        ctx.ack(&request, refusal_fields());
        return Ok(());
    }
    let locations = SessionLocations::for_request(services, Some(working_dir)).await;
    // Another agent made a harness conversation's edits; Claude holds no checkpoints for them.
    // Refuse rather than ask the CLI about a session it never ran.
    if locations
        .resolve_session_file(working_dir, session_id)
        .await
        .harness
        != "claude"
    {
        fail(
            &ctx,
            &request,
            "Rewinding files is only available for Claude Code conversations",
        );
        return Ok(());
    }
    let (claude_settings, _) =
        read_merged_claude_settings(locations.claude_config_dir(), Some(working_dir)).await;
    let mut env = Env::new();
    for (name, value) in build_checkpointing_env(&claude_settings) {
        env.set(name, value);
    }
    // A workspace chat is resumed with the flags it runs with, so the rewind sees the same
    // directories as the chat did: `--add-dir` per linked project, and the CLAUDE.md switch, from
    // the same plan the chat is started with (R5).
    let workspace = services
        .workspaces
        .launch_for(session_id, working_dir, None)
        .await;
    if let Some(workspace) = &workspace {
        for (name, value) in workspace.env() {
            env.set(name, value);
        }
    }

    // `Claude.execAuthed`: the environment of an authenticated start, so the login the rewind
    // reads is the one the chat spawn uses.
    let mut context = services.cli.context(Some(working_dir)).await;
    context.env = context.authed_env();
    let mut args = vec![
        "--resume".to_owned(),
        session_id.to_owned(),
        "--rewind-files".to_owned(),
        send_uuid.to_owned(),
    ];
    if let Some(workspace) = &workspace {
        args.extend(workspace.args());
    }
    let options = ExecOptions {
        cwd: Some(working_dir.into()),
        timeout: Some(REWIND_TIMEOUT),
        env: Some(env),
        // The ids come from the request: an unresolved `claude` fails closed on Windows rather
        // than reaching `cmd /c <name>`.
        strict_launcher: true,
    };
    // A rewind that is running makes an install wait (it would be cut off with the files half
    // written back); one that would start now is refused. Held until the CLI has ended.
    let Ok(_running) = services.rewinds.begin() else {
        ctx.ack(&request, refusal_fields());
        return Ok(());
    };
    match services.cli.exec(&context, &args, options).await {
        Ok(output) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                // The CLI's own line ("Files rewound to state at message ..."). Relayed rather
                // than replaced: the user can compare it against the same command in a terminal,
                // and writing our own sentence would make one event read as two different ones.
                ("message", js_trim(&output.stdout).into()),
            ]),
        ),
        // The CLI explains its own refusals ("--rewind-files requires a user message UUID, but
        // ...", "File rewinding is not enabled."), and those sentences are more useful than
        // anything we could substitute.
        Err(error) => match js_trim(&error.stderr) {
            "" => fail(&ctx, &request, error),
            stderr => fail(&ctx, &request, stderr),
        },
    }
    Ok(())
}

// --- FORK_SESSION -----------------------------------------------------------------------------

/// The transcript a branch of `send_uuid` starts from, copied from the original.
///
/// The range is the CLI's own: `--resume-session-at` takes everything up to AND INCLUDING the
/// entry it is given, and that entry is the one before the send being forked from - so the branch
/// stops where the user was about to type. The cut lands on the last `assistant` or `user` entry,
/// since attachments trail their message and the CLI refuses one as a resume point ("No message
/// found with message.uuid of: ...").
///
/// Lines are copied verbatim, and nothing here reads inside an entry beyond the `uuid` and `type`
/// needed to find the cut. That is what keeps this from being a second implementation of the CLI's
/// format: an entry we do not understand is copied as faithfully as one we do.
///
/// `None` when the send opens the conversation - a branch from before it would be an empty session
/// rather than a fork.
pub fn copy_transcript_for_fork(transcript: &str, send_uuid: &str) -> Option<Vec<String>> {
    let mut kept: Vec<&str> = Vec::new();
    let mut last_message_index: Option<usize> = None;

    for line in transcript.split('\n') {
        if js_trim(line).is_empty() {
            continue;
        }
        let entry: Option<Value> = serde_json::from_str(line).ok();
        let Some(entry) = entry.filter(Value::is_object) else {
            // A line we cannot parse is still part of the transcript, so it is kept in place
            // rather than dropped; it falls outside the cut if it sits past the fork point.
            kept.push(line);
            continue;
        };
        let uuid = entry.get("uuid").and_then(Value::as_str);
        if uuid == Some(send_uuid) {
            break;
        }
        kept.push(line);
        if uuid.is_some()
            && matches!(
                entry.get("type").and_then(Value::as_str),
                Some("assistant" | "user")
            )
        {
            last_message_index = Some(kept.len() - 1);
        }
    }

    let end = last_message_index?;
    Some(kept[..=end].iter().map(|line| (*line).to_owned()).collect())
}

/// Write a new transcript next to its siblings, through a hidden temp file and a rename, so
/// nothing can read a half-written transcript - the discipline atomic-json applies to the settings
/// files, for the same reason. The sibling matters: rename is only atomic within a filesystem.
async fn write_new_transcript(
    directory: &Path,
    session_id: &str,
    lines: &[String],
) -> std::io::Result<()> {
    let target = directory.join(format!("{session_id}.jsonl"));
    let temp = directory.join(format!(".{session_id}.jsonl.tmp"));
    let written = async {
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&temp).await?;
        let mut text = lines.join("\n");
        text.push('\n');
        file.write_all(text.as_bytes()).await?;
        file.flush().await?;
        drop(file);
        tokio::fs::rename(&temp, &target).await
    }
    .await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    written
}

/// Branch a session at a given send and answer with the new session's id.
///
/// ## Why this writes a transcript instead of asking the CLI to
///
/// The CLI can produce exactly this file - `--resume-session-at X --fork-session --session-id Y`
/// does it - but only together with a first message, because it creates a session and its opening
/// message as one act. Measured three ways: an empty prompt is refused outright, a closed stdin
/// runs the SessionStart hook and writes nothing, and an interactive resume answers "Provide a
/// prompt to continue".
///
/// Going through the CLI therefore meant injecting a message the user never wrote. That was built
/// and tried: it needed a `<system-reminder>` seed, cost an API round trip and about ten seconds
/// per fork, and still left a reply in the branch, because a model asked to say nothing says
/// something anyway.
///
/// Copying the lines has none of that. The branch opens immediately and reads exactly like the
/// conversation it came from, which is what a fork is. The trade is recorded in
/// `docs/principle-exceptions/356-rewind-and-fork-hidden-cli-flags.md`.
///
/// Everything after this point is the CLI's again: the branch is resumed, sent to and rewound like
/// any other session.
pub(super) async fn fork_session(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(session_id) = request.payload_non_empty_str("sessionId") else {
        fail(&ctx, &request, "Missing sessionId");
        return Ok(());
    };
    let Some(send_uuid) = request.payload_non_empty_str("sendUuid") else {
        fail(&ctx, &request, "Missing sendUuid");
        return Ok(());
    };
    let Some(working_dir) = request.payload_non_empty_str("workingDir") else {
        fail(&ctx, &request, "workingDir is required");
        return Ok(());
    };
    // `sessionId` becomes a path component, so anything that is not a plain file name is refused
    // (same guard shape as deleteSession). `sendUuid` gets no such check because it never reaches
    // the filesystem - it is only ever compared against the `uuid` of an entry already in the
    // transcript.
    if !is_plain_file_name(session_id) {
        fail(&ctx, &request, "Invalid sessionId");
        return Ok(());
    }

    let forked_session_id = uuid::Uuid::new_v4().to_string();
    let locations = SessionLocations::for_request(&ctx.services, Some(working_dir)).await;
    // A harness conversation lives on in the harness's own session, which a copied transcript
    // would share rather than branch. Refuse instead.
    if locations
        .resolve_session_file(working_dir, session_id)
        .await
        .harness
        != "claude"
    {
        fail(
            &ctx,
            &request,
            "Branching is only available for Claude Code conversations",
        );
        return Ok(());
    }
    let sessions_dir = locations.claude_sessions_path(working_dir);
    let source = sessions_dir.join(format!("{session_id}.jsonl"));
    let transcript = match crate::settings::atomic_json::read_text_lossy(&source).await {
        Ok(text) => text,
        Err(error) => {
            fail(&ctx, &request, error);
            return Ok(());
        }
    };
    let Some(kept) = copy_transcript_for_fork(&transcript, send_uuid) else {
        fail(
            &ctx,
            &request,
            "This message opens the conversation, so there is nothing to branch from",
        );
        return Ok(());
    };
    if let Err(error) = write_new_transcript(&sessions_dir, &forked_session_id, &kept).await {
        fail(&ctx, &request, error);
        return Ok(());
    }

    // A branch of a workspace chat is a workspace chat: same linked projects, same list (R5).
    if let Err(error) = ctx
        .services
        .workspaces
        .copy_mapping(session_id, &forked_session_id)
        .await
    {
        tracing::warn!(session_id, %error, "could not put the branch in the workspace of its chat");
    }

    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("sessionId", forked_session_id.clone().into()),
        ]),
    );
    // The session list is what the user checks to see the branch exists.
    let announcement: Map<String, Value> = upsert_payload(&forked_session_id, working_dir);
    ctx.broadcast(MessageType::SESSIONS_UPDATED, announcement);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user(uuid: &str, text: &str) -> String {
        json!({ "type": "user", "uuid": uuid, "message": { "role": "user", "content": text } })
            .to_string()
    }

    fn assistant(uuid: &str, text: &str) -> String {
        json!({ "type": "assistant", "uuid": uuid, "message": { "role": "assistant",
            "content": [{ "type": "text", "text": text }] } })
        .to_string()
    }

    fn transcript(lines: &[String]) -> String {
        lines.join("\n") + "\n"
    }

    fn uuids(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                serde_json::from_str::<Value>(line).unwrap()["uuid"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn copies_the_conversation_up_to_the_entry_before_the_forked_send() {
        let text = transcript(&[
            user("u1", "first question"),
            assistant("a1", "first answer"),
            user("u2", "second question"),
            assistant("a2", "second answer"),
        ]);
        let kept = copy_transcript_for_fork(&text, "u2").unwrap();
        assert_eq!(uuids(&kept), ["u1", "a1"]);
    }

    // The uuids are what `--rewind-files` and `--resume-session-at` name, and the CLI resumes
    // this file afterwards - rewriting them would break both.
    #[test]
    fn copies_each_line_byte_for_byte() {
        let original =
            r#"{ "type" : "user",  "uuid":"u1", "message":{"content":"keep me exactly"} }"#;
        let text = transcript(&[original.to_owned(), user("u2", "fork here")]);
        assert_eq!(copy_transcript_for_fork(&text, "u2").unwrap(), [original]);
    }

    // Attachments trail the message they belong to, and the CLI refuses one as a resume point
    // ("No message found with message.uuid of: ..."). So the cut lands on the last assistant or
    // user entry rather than simply on the line before the send, and the trailing entries are
    // dropped with it.
    #[test]
    fn cuts_at_the_last_message_rather_than_at_whatever_precedes_the_send() {
        let text = transcript(&[
            user("u1", "question"),
            assistant("a1", "answer"),
            json!({ "type": "file-history-snapshot", "messageId": "u1",
                "snapshot": { "messageId": "u1" } })
            .to_string(),
            json!({ "type": "mode", "uuid": "m1", "mode": "default" }).to_string(),
            user("u2", "fork here"),
        ]);
        let kept = copy_transcript_for_fork(&text, "u2").unwrap();
        assert_eq!(uuids(&kept), ["u1", "a1"]);
    }

    #[test]
    fn refuses_the_send_that_opens_the_conversation_which_has_nothing_before_it() {
        let text = transcript(&[user("u1", "the very first thing"), assistant("a1", "hi")]);
        assert_eq!(copy_transcript_for_fork(&text, "u1"), None);
    }

    #[test]
    fn a_line_that_is_not_json_is_kept_in_place_and_left_out_past_the_cut() {
        let text = transcript(&[
            user("u1", "a"),
            "this line is not json".to_owned(),
            assistant("a1", "b"),
            user("u2", "fork here"),
            "and neither is this".to_owned(),
        ]);
        let kept = copy_transcript_for_fork(&text, "u2").unwrap();
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[1], "this line is not json");
    }

    #[test]
    fn an_unknown_send_keeps_everything_up_to_the_last_message() {
        let text = transcript(&[user("u1", "a"), assistant("a1", "b")]);
        assert_eq!(
            uuids(&copy_transcript_for_fork(&text, "nope").unwrap()),
            ["u1", "a1"]
        );
    }

    #[test]
    fn blank_lines_are_not_copied() {
        let text = format!(
            "{}\n\n   \n{}\n{}\n",
            user("u1", "a"),
            assistant("a1", "b"),
            user("u2", "c")
        );
        assert_eq!(
            uuids(&copy_transcript_for_fork(&text, "u2").unwrap()),
            ["u1", "a1"]
        );
    }

    #[test]
    fn an_id_is_a_plain_file_name_or_it_is_refused() {
        assert!(is_plain_file_name("7441ab88-2357-4f3c-ac75-79311f5de175"));
        for bad in ["../../etc/passwd", "a/b", "a\\b", "..", "sub/dir/origin"] {
            assert!(!is_plain_file_name(bad), "{bad}");
        }
    }
}
