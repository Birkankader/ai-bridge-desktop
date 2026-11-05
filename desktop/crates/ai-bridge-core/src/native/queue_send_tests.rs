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
