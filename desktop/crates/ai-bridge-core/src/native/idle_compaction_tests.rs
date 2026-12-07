//! Over the loopback gateway: a long chat left alone is summarized with the trigger `idle`, and one
//! that went on, or is short, is not.
use super::*;

/// Earlier turns for the summary to cover, written straight into the journal.
fn seed(rig: &TestRig, cwd: &str, session: &str, count: usize) {
    let mut journal = rig.services.native.store.open(cwd, session).unwrap();
    for n in 0..count {
        let run = format!("historical-{n}");
        journal
            .append(
                &run,
                json!({"type":"turn_started","content":format!("user-{n}: {}", "details ".repeat(250))}),
                None,
            )
            .unwrap();
        journal
            .append(
                &run,
                json!({"type":"provider_message","message":{"role":"assistant","content":format!("answer-{n}")}}),
                None,
            )
            .unwrap();
        journal
            .append(
                &run,
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap();
    }
}

/// A reply whose request the provider counted as `prompt_tokens`.
fn reply_of(text: &str, prompt_tokens: u64) -> Reply {
    Reply::frames(vec![
        json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":"stop"}]}),
        json!({"choices":[],"usage":{"prompt_tokens":prompt_tokens,"completion_tokens":5}}),
    ])
}

/// After `configure`: a working budget of 16,000 tokens, idle compaction on, a short wait.
fn idle_setup(rig: &TestRig) {
    rig.services
        .native
        .config
        .update(&json!({"compactAt":16_000}))
        .unwrap();
    std::fs::write(
        rig.paths.data_dir().join("settings.js"),
        "export default { idleCompaction: true };",
    )
    .unwrap();
    rig.services
        .native
        .set_idle_delay(Duration::from_millis(50));
}

fn compactions(rig: &TestRig, cwd: &str, session: &str) -> Vec<Value> {
    rig.services
        .native
        .store
        .read(cwd, session)
        .unwrap()
        .into_iter()
        .filter(|record| record["event"]["type"] == "compaction_committed")
        .collect()
}

#[tokio::test]
async fn a_long_chat_left_alone_is_summarized_with_the_idle_trigger() {
    let gateway = Gateway::new(vec![
        reply_of("Done with the form.", 12_000),
        Reply::final_text(
            "Goal: fix the form.\nDone: the earlier turns.\nNext steps: run the tests.",
        ),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("idle-compaction");
    let session = "idle-compaction";
    configure(&rig, &gateway, session, &cwd);
    idle_setup(&rig);
    seed(&rig, &cwd, session, 5);
    rig.services
        .native
        .execute(turn(session, &cwd, "Fix the login form"), "t1")
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while compactions(&rig, &cwd, session).is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the idle chat was summarized");
    let committed = compactions(&rig, &cwd, session);
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0]["event"]["trigger"], "idle");
    let records = rig.services.native.store.read(&cwd, session).unwrap();
    let started = records
        .iter()
        .find(|record| record["event"]["type"] == "compaction_started")
        .unwrap();
    assert_eq!(started["event"]["trigger"], "idle");
    // The window was told, as for the user's own summary.
    assert!(events(&rig)
        .iter()
        .any(|event| event["event"]["type"] == "compaction_committed"
            && event["event"]["trigger"] == "idle"));
    assert_eq!(gateway.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_short_chat_or_one_that_went_on_is_not_summarized() {
    let gateway = Gateway::new(vec![
        reply_of("A short answer.", 1_000),
        reply_of("A long answer.", 12_000),
        reply_of("The user came back.", 12_000),
    ])
    .await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("idle-compaction-not");
    let session = "idle-compaction-not";
    configure(&rig, &gateway, session, &cwd);
    idle_setup(&rig);
    seed(&rig, &cwd, session, 5);
    // Short: the turn arms nothing.
    rig.services
        .native
        .execute(turn(session, &cwd, "A question"), "t1")
        .await
        .unwrap();
    // Long, but the next turn comes before the wait is over.
    rig.services
        .native
        .set_idle_delay(Duration::from_millis(400));
    rig.services
        .native
        .execute(turn(session, &cwd, "Another question"), "t2")
        .await
        .unwrap();
    rig.services
        .native
        .set_idle_delay(Duration::from_secs(3600));
    rig.services
        .native
        .execute(turn(session, &cwd, "Back again"), "t3")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(compactions(&rig, &cwd, session).is_empty());
    assert_eq!(gateway.requests.lock().unwrap().len(), 3);
}
