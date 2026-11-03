//! `SAVE_PASTED_TEXT`: a very large paste kept as a file the composer attaches, in
//! `~/.ai-bridge/pastes/`. Every agent reads an attachment from a path, the built-in one and the
//! CLIs alike, and a chat's history keeps naming that path, so a file stays for a while after its
//! send. It is the app's own scratch space: old files go when a new one is written.

use super::fields;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// The composer's attachment limit (`ATTACHMENT_LIMITS.MAX_FILE_SIZE`).
const MAX_PASTE_BYTES: usize = 10 * 1024 * 1024;
const KEEP_PASTES_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// A new file only, readable by the user alone: a paste can hold anything.
fn write_paste(folder: &Path, file_name: &str, text: &str) -> std::io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(file_name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(text.as_bytes())?;
    file.flush()?;
    Ok(path)
}

/// Best effort: a file that cannot be removed now is tried again with the next paste.
fn remove_old_pastes(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > KEEP_PASTES_FOR);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub(super) async fn save_pasted_text(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(text) = request.payload_non_empty_str("text").map(str::to_owned) else {
        ctx.error(&request, "text is required");
        return Ok(());
    };
    if text.len() > MAX_PASTE_BYTES {
        ctx.ack(
            &request,
            fields([
                ("status", "error".into()),
                (
                    "error",
                    "The pasted text is over the attachment limit.".into(),
                ),
            ]),
        );
        return Ok(());
    }
    let folder = ctx.services.paths.data_dir().join("pastes");
    let file_name = format!("pasted-text-{}.txt", uuid::Uuid::new_v4().simple());
    let name = file_name.clone();
    let written = tokio::task::spawn_blocking(move || {
        let path = write_paste(&folder, &name, &text)?;
        remove_old_pastes(&folder, SystemTime::now());
        Ok::<_, std::io::Error>(path)
    })
    .await;
    let answer = match written {
        Ok(Ok(path)) => fields([
            ("status", "ok".into()),
            ("path", path.to_string_lossy().into_owned().into()),
            ("fileName", file_name.into()),
        ]),
        Ok(Err(error)) => fields([
            ("status", "error".into()),
            ("error", error.to_string().into()),
        ]),
        Err(error) => fields([
            ("status", "error".into()),
            ("error", error.to_string().into()),
        ]),
    };
    ctx.ack(&request, answer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};

    fn answer(rig: &TestRig, request_id: &str) -> crate::Envelope {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.request_id.as_deref() == Some(request_id))
            .unwrap_or_else(|| panic!("no answer for {request_id}"))
    }

    fn ack(rig: &TestRig, request_id: &str) -> Value {
        answer(rig, request_id).payload.unwrap()
    }

    #[tokio::test]
    async fn a_paste_becomes_a_file_of_its_own_in_the_data_directory() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_PASTED_TEXT",
                    Some("1"),
                    json!({ "text": "çok uzun metin\n" }),
                ),
            )
            .await;
        let first = ack(&rig, "1");
        assert_eq!(first["status"], "ok");
        let path = first["path"].as_str().unwrap();
        assert!(Path::new(path).starts_with(rig.paths.data_dir().join("pastes")));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "çok uzun metin\n");
        assert!(first["fileName"].as_str().unwrap().ends_with(".txt"));

        router
            .handle(
                "main",
                envelope("SAVE_PASTED_TEXT", Some("2"), json!({ "text": "another" })),
            )
            .await;
        assert_ne!(ack(&rig, "2")["path"], first["path"]);
    }

    #[tokio::test]
    async fn no_text_and_too_much_text_are_refused() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("SAVE_PASTED_TEXT", Some("1"), json!({})))
            .await;
        assert_eq!(answer(&rig, "1").kind, "ERROR");

        let text = "x".repeat(MAX_PASTE_BYTES + 1);
        router
            .handle(
                "main",
                envelope("SAVE_PASTED_TEXT", Some("2"), json!({ "text": text })),
            )
            .await;
        assert_eq!(ack(&rig, "2")["status"], "error");
        assert!(!rig.paths.data_dir().join("pastes").exists());
    }

    #[test]
    fn only_files_past_their_time_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_paste(dir.path(), "kept.txt", "text").unwrap();
        remove_old_pastes(dir.path(), SystemTime::now());
        assert!(path.exists());
        remove_old_pastes(
            dir.path(),
            SystemTime::now() + KEEP_PASTES_FOR + Duration::from_secs(60),
        );
        assert!(!path.exists());
    }
}
