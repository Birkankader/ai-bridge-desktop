//! The Canvas and Notes tabs: `GET_CANVAS`, `SAVE_CANVAS`, `RESTORE_CANVAS_VERSION`,
//! `DELETE_CANVAS`, `OPEN_CANVAS_IN_BROWSER`, `GET_NOTES`, `SAVE_NOTE` and `DELETE_NOTE`.
//!
//! A canvas belongs to one built-in chat and lives in its folder (`native::canvas`); notes belong
//! to a folder (`crate::notes`). Every change a window makes is said to every window
//! (`CANVAS_CHANGED`, `NOTES_CHANGED`), so a second window on the same chat or folder follows it.
//! Failures are `ERROR { requestId, error }`.
use crate::native::canvas;
use crate::notes::{Notes, Source};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn answer(ctx: &Ctx, request: &Envelope, result: Result<Value, String>) {
    match result {
        Ok(value) => ctx.ack(request, fields(value)),
        Err(error) => ctx.error(request, error),
    }
}

/// The folder of the chat the request names. Only a built-in chat that has started has a canvas.
fn chat_dir(ctx: &Ctx, request: &Envelope) -> Result<Option<PathBuf>, String> {
    let cwd = request
        .payload_non_empty_str("workingDir")
        .ok_or("workingDir is required")?;
    let session = request
        .payload_non_empty_str("sessionId")
        .ok_or("sessionId is required")?;
    let store = &ctx.services.native.store;
    if !store.exists(cwd, session) {
        return Ok(None);
    }
    store.directory(cwd, session).map(Some)
}

fn started_chat_dir(ctx: &Ctx, request: &Envelope) -> Result<PathBuf, String> {
    chat_dir(ctx, request)?.ok_or_else(|| {
        "The canvas is for chats with the built-in agent, once their first message is sent."
            .to_owned()
    })
}

fn canvas_changed(ctx: &Ctx, request: &Envelope, canvas_id: Option<&str>) {
    let mut payload = Map::new();
    payload.insert(
        "sessionId".into(),
        json!(request.payload_str("sessionId").unwrap_or("")),
    );
    if let Some(id) = canvas_id {
        payload.insert("canvasId".into(), json!(id));
    }
    ctx.broadcast(MessageType::CANVAS_CHANGED, payload);
}

/// `GET_CANVAS { workingDir, sessionId }` → `ACK { documents }`.
pub(super) async fn get_canvas(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = chat_dir(&ctx, &request).and_then(|dir| match dir {
        Some(dir) => canvas::list(&dir).map(|documents| json!({ "documents": documents })),
        None => Ok(json!({ "documents": [] })),
    });
    answer(&ctx, &request, result);
    Ok(())
}

/// `SAVE_CANVAS { workingDir, sessionId, id?, title?, content, kind?, language?, baseVersion? }`
/// → `ACK { document }`.
pub(super) async fn save_canvas(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = started_chat_dir(&ctx, &request).and_then(|dir| {
        let content = request
            .payload_str("content")
            .ok_or("content is required")?;
        let save = canvas::UserSave {
            id: request.payload_non_empty_str("id"),
            title: request.payload_str("title"),
            content,
            kind: request.payload_non_empty_str("kind"),
            language: request.payload_str("language"),
            base_version: request.payload_value("baseVersion").and_then(Value::as_u64),
        };
        canvas::save(&dir, &save)
    });
    if let Ok(document) = &result {
        canvas_changed(&ctx, &request, document["id"].as_str());
    }
    answer(
        &ctx,
        &request,
        result.map(|document| json!({ "document": document })),
    );
    Ok(())
}

/// `RESTORE_CANVAS_VERSION { workingDir, sessionId, id, version }` → `ACK { document }`.
pub(super) async fn restore_canvas_version(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = started_chat_dir(&ctx, &request).and_then(|dir| {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        let version = request
            .payload_value("version")
            .and_then(Value::as_u64)
            .ok_or("version is required")?;
        canvas::restore(&dir, id, version)
    });
    if result.is_ok() {
        canvas_changed(&ctx, &request, request.payload_str("id"));
    }
    answer(
        &ctx,
        &request,
        result.map(|document| json!({ "document": document })),
    );
    Ok(())
}

/// `DELETE_CANVAS { workingDir, sessionId, id }` → `ACK {}`.
pub(super) async fn delete_canvas(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = started_chat_dir(&ctx, &request).and_then(|dir| {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        canvas::delete(&dir, id)
    });
    if result.is_ok() {
        canvas_changed(&ctx, &request, request.payload_str("id"));
    }
    answer(&ctx, &request, result.map(|()| json!({})));
    Ok(())
}

/// Where a page opened in the browser is written: the app's own folder in the system's temp
/// folder, one file per chat and document, written over at every open.
fn page_dir(session: &str) -> PathBuf {
    let session: String = session
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    std::env::temp_dir().join("ai-bridge-canvas").join(session)
}

/// `OPEN_CANVAS_IN_BROWSER { workingDir, sessionId, id }` → `ACK { path }`: an HTML canvas
/// document written as it is now to a file of its own and shown in the user's browser, where its
/// scripts run (the Canvas tab shows it without them).
pub(super) async fn open_canvas_in_browser(ctx: Ctx, request: Envelope) -> HandlerResult {
    let written = started_chat_dir(&ctx, &request).and_then(|dir| {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        let (title, _version, content) = canvas::html_page(&dir, id)?;
        let folder = page_dir(request.payload_str("sessionId").unwrap_or(""));
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let path = folder.join(canvas::page_file_name(&title, id));
        crate::settings::atomic_json::atomic_write_bytes(&path, content.as_bytes(), true)
            .map_err(|error| error.to_string())?;
        Ok(path)
    });
    let result = match written {
        Ok(path) => {
            let shown = path.to_string_lossy().into_owned();
            match ctx.services.host.open_page(&shown).await {
                Ok(()) => Ok(json!({ "path": shown })),
                Err(error) => Err(error.to_string()),
            }
        }
        Err(error) => Err(error),
    };
    answer(&ctx, &request, result);
    Ok(())
}

fn notes(ctx: &Ctx) -> Notes {
    Notes::at(&ctx.services.paths.data_dir())
}

fn folder(request: &Envelope) -> Result<&str, String> {
    request
        .payload_non_empty_str("workingDir")
        .ok_or_else(|| "workingDir is required".to_owned())
}

fn notes_changed(ctx: &Ctx, request: &Envelope) {
    let mut payload = Map::new();
    payload.insert(
        "workingDir".into(),
        json!(request.payload_str("workingDir").unwrap_or("")),
    );
    ctx.broadcast(MessageType::NOTES_CHANGED, payload);
}

/// `GET_NOTES { workingDir }` → `ACK { notes }`.
pub(super) async fn get_notes(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = folder(&request).and_then(|folder| notes(&ctx).list(folder));
    answer(
        &ctx,
        &request,
        result.map(|notes| json!({ "notes": notes })),
    );
    Ok(())
}

/// `SAVE_NOTE { workingDir, id?, text, source? }` → `ACK { note }`.
pub(super) async fn save_note(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = folder(&request).and_then(|folder| {
        let text = request.payload_str("text").ok_or("text is required")?;
        match request.payload_non_empty_str("id") {
            Some(id) => notes(&ctx).update(folder, id, text),
            None => {
                let mut source = Source::from_value(request.payload_value("source"));
                // The agent's own notes come only from the agent's tool.
                if source.kind == "agent" {
                    source.kind = "user".into();
                }
                notes(&ctx).add(folder, text, &source)
            }
        }
    });
    if result.is_ok() {
        notes_changed(&ctx, &request);
    }
    answer(&ctx, &request, result.map(|note| json!({ "note": note })));
    Ok(())
}

/// `DELETE_NOTE { workingDir, id }` → `ACK {}`.
pub(super) async fn delete_note(ctx: Ctx, request: Envelope) -> HandlerResult {
    let result = folder(&request).and_then(|folder| {
        let id = request
            .payload_non_empty_str("id")
            .ok_or("id is required")?;
        notes(&ctx).delete(folder, id)
    });
    if result.is_ok() {
        notes_changed(&ctx, &request);
    }
    answer(&ctx, &request, result.map(|()| json!({})));
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::protocol::Envelope;
    use crate::testing::{envelope, HostCall, TestRig};
    use serde_json::{json, Value};

    async fn ask(rig: &TestRig, kind: &str, payload: Value) -> Envelope {
        let window = "window-a";
        let before = rig.sink.sent_to(window).len();
        rig.router()
            .handle(window, envelope(kind, Some("r1"), payload))
            .await;
        let sent = rig.sink.sent_to(window).split_off(before);
        sent.into_iter()
            .find(|answer| answer.kind == "ACK" || answer.kind == "ERROR")
            .expect("an answer")
    }

    #[tokio::test]
    async fn notes_are_saved_listed_changed_and_deleted_by_folder() {
        let rig = TestRig::new();
        let folder = rig.paths.home().join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        let saved = ask(
            &rig,
            "SAVE_NOTE",
            json!({"workingDir": cwd, "text": "remember", "source": {"kind": "agent"}}),
        )
        .await;
        assert_eq!(saved.kind, "ACK", "{saved:?}");
        let note = saved.payload.unwrap()["note"].clone();
        // A window cannot speak for the agent.
        assert_eq!(note["source"]["kind"], "user");
        let id = note["id"].as_str().unwrap().to_owned();
        let changed = ask(
            &rig,
            "SAVE_NOTE",
            json!({"workingDir": cwd, "id": id, "text": "changed"}),
        )
        .await;
        assert_eq!(changed.payload.unwrap()["note"]["text"], "changed");
        let listed = ask(&rig, "GET_NOTES", json!({"workingDir": cwd})).await;
        assert_eq!(
            listed.payload.unwrap()["notes"].as_array().unwrap().len(),
            1
        );
        let deleted = ask(&rig, "DELETE_NOTE", json!({"workingDir": cwd, "id": id})).await;
        assert_eq!(deleted.kind, "ACK");
        let listed = ask(&rig, "GET_NOTES", json!({"workingDir": cwd})).await;
        assert!(listed.payload.unwrap()["notes"]
            .as_array()
            .unwrap()
            .is_empty());
        let refused = ask(&rig, "SAVE_NOTE", json!({"workingDir": cwd, "text": " "})).await;
        assert_eq!(refused.kind, "ERROR");
    }

    #[tokio::test]
    async fn a_chat_that_has_not_started_has_no_canvas_and_cannot_save_one() {
        let rig = TestRig::new();
        let folder = rig.paths.home().join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        let session = "11111111-1111-4111-8111-111111111111";
        let empty = ask(
            &rig,
            "GET_CANVAS",
            json!({"workingDir": cwd, "sessionId": session}),
        )
        .await;
        assert_eq!(empty.payload.unwrap()["documents"], json!([]));
        let refused = ask(
            &rig,
            "SAVE_CANVAS",
            json!({"workingDir": cwd, "sessionId": session, "title": "t", "content": "x"}),
        )
        .await;
        assert_eq!(refused.kind, "ERROR");
        // Once the chat has a journal its canvas is kept in its folder.
        let dir = rig.services.native.store.directory(&cwd, session).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("journal.jsonl"), b"").unwrap();
        let saved = ask(
            &rig,
            "SAVE_CANVAS",
            json!({"workingDir": cwd, "sessionId": session, "title": "Draft", "content": "one"}),
        )
        .await;
        assert_eq!(saved.kind, "ACK", "{saved:?}");
        let document = saved.payload.unwrap()["document"].clone();
        assert_eq!(document["id"], "c1");
        let again = ask(&rig, "SAVE_CANVAS", json!({"workingDir": cwd, "sessionId": session, "id": "c1", "content": "two", "baseVersion": 1})).await;
        assert_eq!(again.payload.unwrap()["document"]["version"], 2);
        let restored = ask(
            &rig,
            "RESTORE_CANVAS_VERSION",
            json!({"workingDir": cwd, "sessionId": session, "id": "c1", "version": 1}),
        )
        .await;
        assert_eq!(restored.payload.unwrap()["document"]["content"], "one");
        let listed = ask(
            &rig,
            "GET_CANVAS",
            json!({"workingDir": cwd, "sessionId": session}),
        )
        .await;
        assert_eq!(listed.payload.unwrap()["documents"][0]["version"], 3);
        let deleted = ask(
            &rig,
            "DELETE_CANVAS",
            json!({"workingDir": cwd, "sessionId": session, "id": "c1"}),
        )
        .await;
        assert_eq!(deleted.kind, "ACK");
        assert!(
            rig.sink
                .sent_to("window-a")
                .iter()
                .any(|sent| sent.kind == "CANVAS_CHANGED")
                || rig
                    .sink
                    .broadcasts()
                    .iter()
                    .any(|sent| sent.kind == "CANVAS_CHANGED")
        );
    }

    #[tokio::test]
    async fn an_html_document_opens_in_the_browser_and_another_kind_does_not() {
        let rig = TestRig::new();
        let folder = rig.paths.home().join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        let session = "22222222-2222-4222-8222-222222222222";
        let dir = rig.services.native.store.directory(&cwd, session).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("journal.jsonl"), b"").unwrap();
        let page = "<!doctype html><script>document.title='x'</script><h1>Hi</h1>";
        for (title, kind, content) in [("Landing page", "html", page), ("Notes", "markdown", "# n")]
        {
            let saved = ask(
                &rig,
                "SAVE_CANVAS",
                json!({"workingDir": cwd, "sessionId": session, "title": title, "kind": kind, "content": content}),
            )
            .await;
            assert_eq!(saved.kind, "ACK", "{saved:?}");
        }
        let opened = ask(
            &rig,
            "OPEN_CANVAS_IN_BROWSER",
            json!({"workingDir": cwd, "sessionId": session, "id": "c1"}),
        )
        .await;
        assert_eq!(opened.kind, "ACK", "{opened:?}");
        let path = opened.payload.unwrap()["path"].as_str().unwrap().to_owned();
        assert!(path.ends_with("landing-page-c1.html"), "{path}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), page);
        assert_eq!(rig.host.calls(), vec![HostCall::OpenPage(path.clone())]);
        let refused = ask(
            &rig,
            "OPEN_CANVAS_IN_BROWSER",
            json!({"workingDir": cwd, "sessionId": session, "id": "c2"}),
        )
        .await;
        assert_eq!(refused.kind, "ERROR");
        assert_eq!(rig.host.calls().len(), 1);
        let _ = std::fs::remove_file(path);
    }
}
