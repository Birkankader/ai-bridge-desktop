//! A built-in chat's queue through the real send path: edits reach the model, waiting messages are
//! kept across a restart and sent only when the user chooses, and the interrupt of a queued message
//! ends the turn and nothing else.
use super::{configure, turn, wait_event, Gateway, Reply};
use crate::protocol::Envelope;
use crate::router::Router;
use crate::services::{AppInfo, Services};
use crate::testing::{envelope, TestRig};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

async fn native_rig(name: &str, gateway: &Gateway) -> (TestRig, String) {
    let rig = TestRig::new();
    let cwd = rig.project_dir(name);
    configure(&rig, gateway, name, &cwd);
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("native"))
        .await;
    // A save writes every default into the file, and a suggested next message after each turn
    // would take a reply of the gateway's script.
    rig.services
        .settings
        .save_setting_to_file("promptSuggestionEnabled", &json!(false))
        .await;
    (rig, cwd)
}

/// What the answer to one request of a window said.
fn answer_of(rig: &TestRig, window: &str, request_id: &str) -> Value {
    rig.sink
        .sent_to(window)
        .into_iter()
        .rev()
        .find(|sent| {
            sent.payload
                .as_ref()
                .is_some_and(|payload| payload["requestId"] == json!(request_id))
        })
        .unwrap_or_else(|| panic!("no answer to {request_id}"))
        .payload
        .unwrap()
}

async fn ask(
    router: &Arc<Router>,
    rig: &TestRig,
    window: &str,
    kind: &str,
    payload: Value,
) -> Value {
    let request_id = format!("{kind}-{}", uuid::Uuid::new_v4());
    router
        .handle(window, envelope(kind, Some(&request_id), payload))
        .await;
    answer_of(rig, window, &request_id)
}

fn send_payload(cwd: &str, session: &str, id: &str, content: &str) -> Value {
    json!({ "workingDir": cwd, "sessionId": session, "content": content, "userMessageId": id })
}

/// Holds the first turn of `session` before its run exists, so what is sent next has to wait.
fn hold_first_turn(
    rig: &TestRig,
    session: &str,
) -> (
    tokio::sync::oneshot::Receiver<()>,
    tokio::sync::oneshot::Sender<()>,
) {
    let (entered, reached) = tokio::sync::oneshot::channel();
    let (release, held) = tokio::sync::oneshot::channel();
    super::super::lock(&rig.services.native.before_run_registered)
        .insert(session.into(), (entered, held));
    (reached, release)
}

fn queue_file(rig: &TestRig, cwd: &str, session: &str) -> std::path::PathBuf {
    rig.services
        .native
        .store
        .directory(cwd, session)
        .unwrap()
        .join("queue.json")
}

fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["userMessageId"].as_str().unwrap().to_owned())
        .collect()
}

async fn wait_requests(gateway: &Gateway, count: usize) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while gateway.requests.lock().unwrap().len() < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the gateway did not get {count} requests"));
}

fn request_texts(gateway: &Gateway) -> Vec<String> {
    gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect()
}

#[tokio::test]
async fn an_edited_waiting_message_starts_with_the_edited_text_and_every_view_is_told() {
    let gateway = Gateway::new(vec![
        Reply::final_text("first done"),
        Reply::final_text("second done"),
        // The chat's title is asked for as well.
        Reply::final_text("A title"),
        Reply::final_text("A title"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-edit", &gateway).await;
    let session = "queue-edit";
    let router = rig.router();
    let (reached, release) = hold_first_turn(&rig, session);
    let first = ask(
        &router,
        &rig,
        "native-window",
        "SEND_MESSAGE",
        send_payload(&cwd, session, "u1", "first message"),
    )
    .await;
    assert_eq!(first["queued"], json!(false));
    tokio::time::timeout(Duration::from_secs(10), reached)
        .await
        .unwrap()
        .unwrap();
    let second = ask(
        &router,
        &rig,
        "native-window",
        "SEND_MESSAGE",
        send_payload(&cwd, session, "u2", "original second"),
    )
    .await;
    assert_eq!(second["queued"], json!(true), "{second}");
    let task_id = second["taskId"].as_str().unwrap().to_owned();

    let edited = ask(
        &router,
        &rig,
        "native-window",
        "UPDATE_QUEUED_TASK",
        json!({ "taskId": task_id, "content": "edited second" }),
    )
    .await;
    assert!(edited.get("error").is_none(), "{edited}");
    // The queued echo is announced again with the new text.
    let echoes: Vec<Envelope> = rig
        .sink
        .sent_to("native-window")
        .into_iter()
        .filter(|sent| sent.kind == "USER_MESSAGE_BROADCAST")
        .filter(|sent| {
            sent.payload
                .as_ref()
                .is_some_and(|p| p["deliveryState"] == "queued")
        })
        .collect();
    let last = echoes.last().and_then(|sent| sent.payload.clone()).unwrap();
    assert_eq!(last["content"], "edited second");
    assert_eq!(last["queueUpdated"], json!(true));
    assert_eq!(last["userMessageId"], "u2");
    // The file kept the edit too.
    rig.services.native_queue.flush();
    let document: Value =
        serde_json::from_slice(&std::fs::read(queue_file(&rig, &cwd, session)).unwrap()).unwrap();
    // The first message is still starting (held before its run is registered), so it is listed
    // ahead of the edited one: a quit in that window must not lose it.
    assert_eq!(document["waiting"][1]["prompt"]["content"], "edited second");

    let _ = release.send(());
    wait_event(&rig, "turn_ended").await;
    tokio::time::timeout(Duration::from_secs(30), async {
        while !request_texts(&gateway)
            .iter()
            .any(|body| body.contains("edited second"))
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the second message reached the model");
    // Only the edited text was ever asked of the model.
    assert!(!request_texts(&gateway)
        .iter()
        .any(|body| body.contains("original second")));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert!(records
        .iter()
        .any(|record| record["event"]["type"] == "turn_started"
            && record["event"]["content"]
                .to_string()
                .contains("edited second")));
}

#[tokio::test]
async fn waiting_messages_come_back_held_after_a_restart_and_are_sent_only_when_chosen() {
    let gateway = Gateway::new(vec![
        Reply::final_text("never asked"),
        Reply::final_text("sent after the restart"),
        Reply::final_text("never asked either"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-restart", &gateway).await;
    let session = "queue-restart";
    let router = rig.router();
    let (reached, release) = hold_first_turn(&rig, session);
    ask(
        &router,
        &rig,
        "native-window",
        "SEND_MESSAGE",
        send_payload(&cwd, session, "u1", "first message"),
    )
    .await;
    tokio::time::timeout(Duration::from_secs(10), reached)
        .await
        .unwrap()
        .unwrap();
    let mut with_goal = send_payload(&cwd, session, "u2", "second text");
    with_goal["goal"] = json!("the second works");
    let second = ask(&router, &rig, "native-window", "SEND_MESSAGE", with_goal).await;
    let third = ask(
        &router,
        &rig,
        "native-window",
        "SEND_MESSAGE",
        send_payload(&cwd, session, "u3", "third text"),
    )
    .await;
    assert_eq!(
        (second["queued"].clone(), third["queued"].clone()),
        (json!(true), json!(true))
    );

    // The app quits: what waited is on disk, and the quitting cancels nothing of it.
    rig.services.shutdown();
    let file = queue_file(&rig, &cwd, session);
    let document: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    // `u1` is still starting, with no `turn_started` record yet: it stays on disk too.
    assert_eq!(ids(&document["waiting"]), ["u1", "u2", "u3"]);
    assert_eq!(document["waiting"][1]["goal"], "the second works");

    // The next run.
    let next = Services::with_user_env(
        rig.paths.clone(),
        rig.host.clone(),
        rig.sink.clone(),
        AppInfo {
            version: "0.0.0-test".into(),
            client_info: "AI Bridge Desktop (test)".into(),
        },
        crate::chat::ChatConfig::default(),
        Arc::new(crate::user_env::UserEnv::unsupported()),
    );
    let mut next_router = Router::new(next.clone());
    crate::handlers::register_all(&mut next_router);
    let next_router = Arc::new(next_router);
    let window = "window-2";
    next.connections.add(window);
    next.sessions.subscribe(window, session, Some(&cwd));
    let listed = ask(
        &next_router,
        &rig,
        window,
        "GET_RUNTIME_TASKS",
        json!({ "sessionId": session }),
    )
    .await;
    assert_eq!(listed["queuedMessages"], json!([]));
    assert_eq!(ids(&listed["heldMessages"]), ["u1", "u2", "u3"]);
    assert_eq!(listed["heldMessages"][1]["content"], "second text");
    assert_eq!(listed["heldMessages"][1]["goal"], "the second works");
    // Nothing started by itself.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig
        .services
        .native
        .store
        .read(&cwd, session)
        .map_or(true, |records| records
            .iter()
            .all(|record| record["event"]["type"] != "turn_started")));
    assert!(!gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .any(|body| body.to_string().contains("second text")));

    // One is sent with the mode of now.
    let mut payload = send_payload(&cwd, session, "u2-again", "second text");
    payload["heldMessageId"] = json!("u2");
    payload["inputMode"] = json!("plan");
    let sent = ask(&next_router, &rig, window, "SEND_MESSAGE", payload).await;
    assert!(
        sent.get("error").is_none() && sent["status"] != json!("error"),
        "{sent}"
    );
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let started = rig
                .services
                .native
                .store
                .read(&cwd, session)
                .map(|records| {
                    records
                        .iter()
                        .filter(|r| r["event"]["type"] == "turn_started")
                        .count()
                })
                .unwrap_or(0);
            if started == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the held message started a turn");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let started = records
        .iter()
        .find(|r| r["event"]["type"] == "turn_started")
        .unwrap();
    assert!(started["event"].to_string().contains("second text"));
    let listed = ask(
        &next_router,
        &rig,
        window,
        "GET_RUNTIME_TASKS",
        json!({ "sessionId": session }),
    )
    .await;
    assert_eq!(ids(&listed["heldMessages"]), ["u1", "u3"]);

    // The others are removed without being sent.
    for id in ["u1", "u3"] {
        let removed = ask(
            &next_router,
            &rig,
            window,
            "DELETE_NATIVE_HELD_MESSAGE",
            json!({ "sessionId": session, "userMessageId": id }),
        )
        .await;
        assert!(removed.get("error").is_none(), "{removed}");
    }
    let listed = ask(
        &next_router,
        &rig,
        window,
        "GET_RUNTIME_TASKS",
        json!({ "sessionId": session }),
    )
    .await;
    assert!(listed.get("heldMessages").is_none(), "{listed}");
    let document: Value = serde_json::from_slice(
        &std::fs::read(&file).unwrap_or_else(|_| b"{\"waiting\":[],\"held\":[]}".to_vec()),
    )
    .unwrap();
    assert!(document["held"].as_array().unwrap().is_empty());
    assert!(!request_texts(&gateway)
        .iter()
        .any(|body| body.contains("third text")));
    drop(release);
}

#[tokio::test]
async fn interrupting_for_a_queued_message_ends_the_turn_but_not_the_background_processes() {
    let command = if cfg!(windows) {
        "while ($true) { Start-Sleep -Seconds 1 }"
    } else {
        "sleep 120"
    };
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "start",
            "start_process",
            json!({ "command": command }),
        )]),
        Reply::final_text("the watcher runs"),
        Reply {
            body: format!("data: {partial}\n\n"),
            hold: true,
            status: 200,
            content_type: "text/event-stream",
        },
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("queue-interrupt");
    let session = "queue-interrupt";
    configure(&rig, &gateway, session, &cwd);
    let native = rig.services.native.clone();
    let mut first = turn(session, &cwd, "start a watcher");
    first.mode = Some("bypass".into());
    native.execute(first, "process-turn").await.unwrap();
    let running_processes = |native: &crate::native::NativeRuntime| {
        native
            .processes
            .list(session)
            .iter()
            .filter(|process| process["running"] == json!(true))
            .count()
    };
    assert_eq!(running_processes(&native), 1);

    // A turn that is waiting on the model.
    let worker = native.clone();
    let second = turn(session, &cwd, "work");
    let running = tokio::spawn(async move { worker.execute(second, "work-turn").await });
    tokio::time::timeout(Duration::from_secs(20), async {
        while gateway.requests.lock().unwrap().len() < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    wait_event(&rig, "text_delta").await;
    assert!(native.interrupt_turn(session));
    assert!(tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(!native.active(session));
    assert!(
        !native.interrupt_turn(session),
        "no turn is running any more"
    );
    // The watcher outlived the turn that was interrupted, which Stop of the chat does not allow.
    assert_eq!(running_processes(&native), 1);
    assert!(native.stop(session));
    tokio::time::timeout(Duration::from_secs(10), async {
        while running_processes(&native) > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Stop of the chat ends its background processes");
}

#[tokio::test]
async fn the_interrupt_message_ends_the_running_turn_starts_first_and_spares_the_processes() {
    let command = if cfg!(windows) {
        "while ($true) { Start-Sleep -Seconds 1 }"
    } else {
        "sleep 120"
    };
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "start",
            "start_process",
            json!({ "command": command }),
        )]),
        // The first turn's second request and the chat's title request, in whichever order they
        // arrive.
        Reply::final_text("the watcher runs"),
        Reply::final_text("the watcher runs"),
        // The turn that is running when the interrupt comes.
        Reply {
            body: format!("data: {partial}\n\n"),
            hold: true,
            status: 200,
            content_type: "text/event-stream",
        },
        Reply::final_text("third done"),
        Reply::final_text("second done"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-router-interrupt", &gateway).await;
    let session = "queue-router-interrupt";
    let router = rig.router();
    let native = rig.services.native.clone();
    let mut first = turn(session, &cwd, "start a watcher");
    first.mode = Some("bypass".into());
    native.execute(first, "process-turn").await.unwrap();
    let running_processes = |native: &crate::native::NativeRuntime| {
        native
            .processes
            .list(session)
            .iter()
            .filter(|process| process["running"] == json!(true))
            .count()
    };
    assert_eq!(running_processes(&native), 1);
    // The title request has been answered, so it cannot take a reply meant for a later turn.
    wait_requests(&gateway, 3).await;

    // A turn that is waiting on the model, and two messages behind it.
    let running = ask(
        &router,
        &rig,
        "native-window",
        "SEND_MESSAGE",
        send_payload(&cwd, session, "u1", "running text"),
    )
    .await;
    assert_eq!(running["queued"], json!(false), "{running}");
    tokio::time::timeout(Duration::from_secs(20), async {
        while gateway.requests.lock().unwrap().len() < 4
            || !super::events(&rig)
                .iter()
                .any(|event| event.to_string().contains("partial"))
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let mut task_ids = Vec::new();
    for (id, text) in [("u2", "second text"), ("u3", "third text")] {
        let queued = ask(
            &router,
            &rig,
            "native-window",
            "SEND_MESSAGE",
            send_payload(&cwd, session, id, text),
        )
        .await;
        assert_eq!(queued["queued"], json!(true), "{queued}");
        task_ids.push(queued["taskId"].as_str().unwrap().to_owned());
    }

    // The last message asks to go first and stops the reply that runs.
    let interrupted = ask(
        &router,
        &rig,
        "native-window",
        "INTERRUPT_WITH_QUEUED_TASK",
        json!({ "taskId": task_ids[1] }),
    )
    .await;
    assert_ne!(interrupted["error"].as_bool(), Some(true), "{interrupted}");
    wait_requests(&gateway, 6).await;
    let bodies = request_texts(&gateway);
    assert!(
        bodies[4].contains("third text") && !bodies[4].contains("second text"),
        "the message that asked went first, the other still waited"
    );
    assert!(
        bodies[5].contains("second text"),
        "the other message ran after it"
    );
    // The watcher outlived the interrupted turn, which Stop of the chat does not allow.
    assert_eq!(running_processes(&native), 1);
    assert!(native.stop(session));
}

/// The next run over the same home, the way a start after the process was killed builds it.
fn after_a_kill(rig: &TestRig) -> Arc<Services> {
    Services::with_user_env(
        rig.paths.clone(),
        rig.host.clone(),
        rig.sink.clone(),
        AppInfo {
            version: "0.0.0-test".into(),
            client_info: "AI Bridge Desktop (test)".into(),
        },
        crate::chat::ChatConfig::default(),
        Arc::new(crate::user_env::UserEnv::unsupported()),
    )
}

fn started_with(records: &[Value], id: &str) -> usize {
    records
        .iter()
        .filter(|r| r["event"]["type"] == "turn_started" && r["event"]["messageId"] == id)
        .count()
}

#[tokio::test]
async fn an_accepted_message_is_on_disk_from_the_answer_until_its_turn_started_record_is() {
    let gateway = Gateway::new(vec![
        Reply::final_text("done"),
        Reply::final_text("A title"),
        Reply::final_text("A title"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-handover", &gateway).await;
    let session = "queue-handover";
    let router = rig.router();
    let attached = std::path::Path::new(&cwd).join("notes.txt");
    std::fs::write(&attached, "attached text").unwrap();
    // The disk refuses the journal from the start.
    rig.services
        .native
        .store
        .ensure_root(&cwd, session)
        .unwrap();
    let dir = rig.services.native.store.directory(&cwd, session).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join(".fail-journal-write");
    std::fs::write(&marker, "").unwrap();
    let mut payload = send_payload(&cwd, session, "u1", "keep me");
    payload["attachments"] = json!([{
        "type": "file",
        "fileName": "notes.txt",
        "absolutePath": attached.to_string_lossy(),
    }]);
    let sent = ask(&router, &rig, "native-window", "SEND_MESSAGE", payload).await;
    assert!(sent.get("error").is_none(), "{sent}");
    // Killed right after the answer: the queue file already holds the message, nobody flushed it.
    let file = queue_file(&rig, &cwd, session);
    let document: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(ids(&document["waiting"]), ["u1"]);

    // The turn runs and its `turn_started` waits in memory: the queue keeps its copy.
    wait_event(&rig, "turn_started").await;
    let task_id = sent["taskId"].as_str().unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while rig
            .services
            .tasks
            .limiter()
            .get(task_id)
            .is_some_and(|task| task.state == crate::tasks::RuntimeTaskState::Starting)
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    rig.services.native_queue.flush();
    let document: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(ids(&document["waiting"]), ["u1"]);
    assert_eq!(
        document["waiting"][0]["prompt"]["attachments"][0]["fileName"],
        "notes.txt"
    );
    // Killed now: the next start holds it once, with its attachment, and the history has none.
    let next = after_a_kill(&rig);
    next.native_queue.ready().await;
    let held = next.native_queue.held_messages(session);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0]["userMessageId"], "u1");
    assert_eq!(held[0]["attachments"][0]["fileName"], "notes.txt");
    assert_eq!(
        started_with(
            &rig.services
                .native
                .store
                .read(&cwd, session)
                .unwrap_or_default(),
            "u1"
        ),
        0
    );
    drop(next);

    // The disk works again: the record is saved, and only then the queue lets go.
    std::fs::remove_file(&marker).unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while file.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the queue let go of the message once the journal held it");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(started_with(&records, "u1"), 1);
    let started = records
        .iter()
        .find(|r| r["event"]["type"] == "turn_started")
        .unwrap();
    assert_eq!(started["event"]["attachments"][0]["fileName"], "notes.txt");
}

/// A reply that streams one delta and keeps the request open until the turn is stopped.
fn open_stream() -> Reply {
    let partial =
        json!({"choices":[{"index":0,"delta":{"content":"partial"},"finish_reason":null}]});
    Reply {
        body: format!("data: {partial}\n\n"),
        hold: true,
        status: 200,
        content_type: "text/event-stream",
    }
}

/// From now on the chat's journal refuses every write; the marker file that does it.
fn refuse_journal_writes(rig: &TestRig, cwd: &str, session: &str) -> std::path::PathBuf {
    let store = &rig.services.native.store;
    store.ensure_root(cwd, session).unwrap();
    let dir = store.directory(cwd, session).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join(".fail-journal-write");
    std::fs::write(&marker, "").unwrap();
    marker
}

/// The messages of one list of the queue file, none when the list is absent.
fn listed(file: &std::path::Path, list: &str) -> Vec<String> {
    let document: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    if document[list].is_array() {
        ids(&document[list])
    } else {
        Vec::new()
    }
}

/// Sends `u1` to a chat whose journal refuses writes and waits until its turn streams: the
/// `turn_started` record waits in memory. Returns the handle the run writes through, kept here so that
/// the end of the turn does not close it.
async fn start_unsaved_turn(
    router: &Arc<Router>,
    rig: &TestRig,
    cwd: &str,
    session: &str,
) -> Arc<std::sync::Mutex<crate::native::store::Journal>> {
    let sent = ask(
        router,
        rig,
        "native-window",
        "SEND_MESSAGE",
        send_payload(cwd, session, "u1", "keep me"),
    )
    .await;
    assert!(sent.get("error").is_none(), "{sent}");
    wait_event(rig, "text_delta").await;
    let journal = rig.services.native.store.shared(cwd, session).unwrap();
    assert!(journal.lock().unwrap().holding());
    journal
}

async fn stop_and_wait(router: &Arc<Router>, rig: &TestRig, session: &str) {
    let stopped = ask(
        router,
        rig,
        "native-window",
        "STOP_SESSION",
        json!({ "sessionId": session }),
    )
    .await;
    assert!(stopped.get("error").is_none(), "{stopped}");
    tokio::time::timeout(Duration::from_secs(20), async {
        while rig.services.native.active(session) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the stopped turn ended");
}

async fn wait_gone(file: &std::path::Path) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while file.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the queue let go of the message");
}

/// Stop while the disk refuses the journal: the turn ends with its `turn_started` record in memory, and
/// the queue file keeps the message until that record is on disk. A crash meanwhile leaves it held once
/// for the next start. The file a closing journal sets refused records aside in counts as on disk.
#[tokio::test]
async fn stop_while_the_disk_refuses_keeps_the_message_in_the_queue_file_until_its_turn_is_saved() {
    let gateway = Gateway::new(vec![
        open_stream(),
        Reply::final_text("A title"),
        Reply::final_text("A title"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-stop-refused", &gateway).await;
    let session = "queue-stop-refused";
    let router = rig.router();
    let marker = refuse_journal_writes(&rig, &cwd, session);
    let journal = start_unsaved_turn(&router, &rig, &cwd, session).await;

    // Stop, as the button sends it: the limiter lets go of the task and the turn ends.
    stop_and_wait(&router, &rig, session).await;
    rig.services.native_queue.flush();
    let file = queue_file(&rig, &cwd, session);
    assert_eq!(listed(&file, "waiting"), ["u1"]);
    assert!(listed(&file, "held").is_empty());
    assert!(rig.services.native_queue.held_messages(session).is_empty());

    // Killed now: the next start holds it once, and the history has none.
    let next = after_a_kill(&rig);
    next.native_queue.ready().await;
    let held = next.native_queue.held_messages(session);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0]["userMessageId"], "u1");
    assert_eq!(
        started_with(
            &rig.services
                .native
                .store
                .read(&cwd, session)
                .unwrap_or_default(),
            "u1"
        ),
        0
    );
    drop(next);

    // The journal closes while the disk still refuses: its records go to the file set aside for the
    // next open, and the queue lets go.
    drop(journal);
    wait_gone(&file).await;
    std::fs::remove_file(&marker).unwrap();
    let reopened = rig.services.native.store.shared(&cwd, session).unwrap();
    assert_eq!(started_with(&reopened.lock().unwrap().records, "u1"), 1);
}

/// A restart of the core while the disk refuses the journal: the message whose turn already started is
/// in the conversation, so it is not held to be sent again (it went twice), and the queue file keeps it
/// until the record is on disk.
#[tokio::test]
async fn a_restart_while_the_disk_refuses_does_not_hold_a_message_whose_turn_started() {
    let gateway = Gateway::new(vec![
        open_stream(),
        Reply::final_text("A title"),
        Reply::final_text("A title"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-restart-refused", &gateway).await;
    let session = "queue-restart-refused";
    let router = rig.router();
    let marker = refuse_journal_writes(&rig, &cwd, session);
    let journal = start_unsaved_turn(&router, &rig, &cwd, session).await;

    rig.services.restart_core().await;
    assert!(rig.services.native_queue.held_messages(session).is_empty());
    rig.services.native_queue.flush();
    let file = queue_file(&rig, &cwd, session);
    assert_eq!(listed(&file, "waiting"), ["u1"]);
    assert!(listed(&file, "held").is_empty());

    // The disk works again and the journal closes: the record is saved, and the queue lets go with
    // nothing held.
    std::fs::remove_file(&marker).unwrap();
    drop(journal);
    wait_gone(&file).await;
    assert!(rig.services.native_queue.held_messages(session).is_empty());
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    assert_eq!(started_with(&records, "u1"), 1);
}

/// When neither the journal nor the file set aside takes the record, the conversation does not have
/// the message: it is held, to be sent again only when the user chooses, and the chat's windows are
/// told.
#[tokio::test]
async fn a_message_whose_turn_record_is_lost_is_held_to_be_sent_again() {
    let gateway = Gateway::new(vec![
        open_stream(),
        Reply::final_text("A title"),
        Reply::final_text("A title"),
    ])
    .await;
    let (rig, cwd) = native_rig("queue-record-lost", &gateway).await;
    let session = "queue-record-lost";
    let router = rig.router();
    let marker = refuse_journal_writes(&rig, &cwd, session);
    std::fs::write(marker.with_file_name(".fail-held-save"), "").unwrap();
    let journal = start_unsaved_turn(&router, &rig, &cwd, session).await;
    stop_and_wait(&router, &rig, session).await;

    drop(journal);
    let held = rig.services.native_queue.held_messages(session);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0]["userMessageId"], "u1");
    assert_eq!(held[0]["content"], "keep me");
    rig.services.native_queue.flush();
    let file = queue_file(&rig, &cwd, session);
    assert!(listed(&file, "waiting").is_empty());
    assert_eq!(listed(&file, "held"), ["u1"]);
    let pushed: Vec<_> = rig
        .sink
        .sent_to("native-window")
        .into_iter()
        .filter(|sent| sent.kind == "NATIVE_HELD_MESSAGES")
        .filter_map(|sent| sent.payload)
        .collect();
    assert!(
        pushed
            .iter()
            .any(|payload| payload["sessionId"] == session
                && ids(&payload["heldMessages"]) == ["u1"]),
        "{pushed:?}"
    );
}
