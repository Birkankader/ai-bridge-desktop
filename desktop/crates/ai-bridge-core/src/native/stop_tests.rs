//! Stop on the built-in agent: whenever it comes, the turn it was meant for ends.
use super::{configure, events, wait_event, Gateway, Reply};
use crate::testing::TestRig;
use serde_json::json;
use std::path::Path;
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
}

/// The queue starts a send some time before the turn's run exists: the folders are checked, the
/// journal is opened. A Stop in between found no run to interrupt, so the turn then asked the model
/// and worked to its end while the window waited for it to stop.
#[tokio::test]
async fn a_stop_before_the_run_exists_ends_the_turn_before_it_asks_the_model() {
    let gateway = Gateway::new(vec![Reply::final_text("This reply is never asked for")]).await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-early-stop");
    // A Git folder, so the turn has a snapshot to take at its start.
    git(Path::new(&cwd), &["init", "-q"]);
    std::fs::write(Path::new(&cwd).join("tracked.txt"), "one\n").unwrap();
    git(Path::new(&cwd), &["add", "."]);
    git(Path::new(&cwd), &["commit", "-q", "-m", "first"]);
    let session = "early-stop";
    configure(&rig, &gateway, session, &cwd);
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("native"))
        .await;
    let (entered, reached) = tokio::sync::oneshot::channel();
    let (release, held) = tokio::sync::oneshot::channel();
    super::super::lock(&rig.services.native.before_run_registered)
        .insert(session.into(), (entered, held));

    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope(
                "SEND_MESSAGE",
                Some("send"),
                json!({"workingDir":cwd,"sessionId":session,"content":"Work on this","userMessageId":"user-1"}),
            ),
        )
        .await;
    tokio::time::timeout(Duration::from_secs(10), reached)
        .await
        .unwrap_or_else(|_| panic!("{:?}", rig.sink.sent_to("native-window")))
        .unwrap();
    // Exactly what the composer's Stop and Escape send.
    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope("STOP_SESSION", Some("stop"), json!({"sessionId":session})),
        )
        .await;
    let _ = release.send(());

    let ended = wait_event(&rig, "turn_ended").await;
    assert_eq!(ended["event"]["status"], "cancelled", "{:?}", events(&rig));
    assert!(
        gateway.requests.lock().unwrap().is_empty(),
        "a stopped turn asks the model nothing"
    );
    // The core lets go of the chat, and the window is told the turn is over.
    tokio::time::timeout(Duration::from_secs(10), async {
        while rig.services.native.active(session) || rig.services.tasks.limiter().has_task(session)
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("nothing of the chat is left running");
    assert!(rig
        .sink
        .sent_to("native-window")
        .iter()
        .any(|sent| sent.kind == "STREAM_END"));
    // It did not wait for a snapshot of the folder either: nothing ran, so nothing is to restore.
    let snapshots = rig
        .services
        .native
        .store
        .directory(&cwd, session)
        .unwrap()
        .join("checkpoints/snapshots");
    assert!(std::fs::read_dir(&snapshots).map_or(true, |mut entries| entries.next().is_none()));

    // Nothing was answered, so the window that pressed Stop takes the message back for its composer.
    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope(
                "WITHDRAW_STOPPED_MESSAGE",
                Some("withdraw"),
                json!({"workingDir":cwd,"sessionId":session,"messageId":"user-1"}),
            ),
        )
        .await;
    let answer = rig
        .sink
        .sent_to("native-window")
        .into_iter()
        .find(|sent| {
            sent.payload
                .as_ref()
                .is_some_and(|p| p["requestId"] == "withdraw")
        })
        .and_then(|sent| sent.payload)
        .expect("an answer");
    assert_eq!(answer["content"], "Work on this", "{answer}");
    assert_eq!(answer["attachments"], json!([]));
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let withdrawn = records
        .iter()
        .find(|r| r["event"]["type"] == "turn_withdrawn")
        .expect("the turn is taken back");
    assert_eq!(withdrawn["event"]["reason"], "stopped");
    assert_eq!(withdrawn["event"]["messageId"], "user-1");
    // Once is all: a second ask finds it taken back and writes nothing.
    rig.router()
        .handle(
            "native-window",
            crate::testing::envelope(
                "WITHDRAW_STOPPED_MESSAGE",
                Some("again"),
                json!({"workingDir":cwd,"sessionId":session,"messageId":"user-1"}),
            ),
        )
        .await;
    let again = rig
        .sink
        .sent_to("native-window")
        .into_iter()
        .find(|sent| {
            sent.payload
                .as_ref()
                .is_some_and(|p| p["requestId"] == "again")
        })
        .expect("an answer");
    assert_eq!(again.kind, "ERROR", "{again:?}");
    assert_eq!(
        rig.services
            .native
            .store
            .read(&cwd, session)
            .unwrap()
            .iter()
            .filter(|r| r["event"]["type"] == "turn_withdrawn")
            .count(),
        1
    );
}
