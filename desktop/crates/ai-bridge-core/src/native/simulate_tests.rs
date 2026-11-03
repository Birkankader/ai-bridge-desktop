//! A long chat run through many faults, in the runtime's real path above the socket.
use super::*;
use crate::native::simulate::{journal_summary, Simulation};

/// A few clean turns first, because a chat of one message has nothing to compact, and then one of each.
/// A turn that takes several requests only moves the others along.
fn script() -> String {
    let long = "An answer long enough to be worth compacting. ".repeat(20);
    let clean = json!({"reply": long, "times": 6});
    json!({
        "repeat": true,
        "steps": [
            clean,
            {"cut": "half of an answer"},
            {"reply": "the answer after a dropped stream"},
            {"status": 429, "retryAfter": 3, "body": "{\"error\":{\"message\":\"slow down\"}}"},
            {"reply": "the answer after a rate limit"},
            {"status": 503, "times": 7},
            {"reply": "the answer after an outage that outlasted the retries"},
            {"connectionFailure": true, "times": 2},
            {"reply": "the answer after a lost connection"},
            {"toolCall": {"name": "list_files", "arguments": {"path": "."}}},
            {"reply": "the answer after a tool"},
            {"slow": ["slow ", "chunks"], "delayMs": 86_400_000},
            {"length": "an answer that was cut"},
            {"reply": " and its end"},
            {"sensitive": "the part of an answer the provider stopped"},
            {"reply": "an answer after a sensitive stop"},
            {"malformed": true},
            {"ended": "a stream with no end"},
            {"reply": "the answer after a stream with no end"},
            {"overflow": true},
            {"reply": "the answer after a compaction"},
            clean,
            {"overflowStop": true},
            {"reply": "the answer after a second compaction"}
        ]
    })
    .to_string()
}

fn ended(records: &[Value]) -> Vec<&str> {
    records
        .iter()
        .filter(|record| record["event"]["type"] == "turn_ended")
        .map(|record| record["event"]["status"].as_str().unwrap_or(""))
        .collect()
}

fn ascending(records: &[Value]) -> bool {
    records
        .windows(2)
        .all(|pair| pair[0]["seq"].as_u64() < pair[1]["seq"].as_u64())
}

/// Many chats at once rather than one very long one, because what a turn costs grows with its journal
/// and a test has to end. `ai-bridge-agent-tools run --simulate <script> --turns <n>` runs the long one.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn thousands_of_turns_and_faults_leave_every_journal_valid_and_every_chat_usable() {
    const CHATS: usize = 100;
    const TURNS: usize = 20;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-soak");
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    let script = script();
    let runs: Vec<_> = (0..CHATS)
        .map(|_| {
            // Each with a script of its own, so that a chat sees the whole order.
            let simulation = Simulation::parse(&script).unwrap();
            let native = reload(&rig);
            native.simulate(simulation.clone());
            (native, simulation)
        })
        .collect();
    let chats = runs.iter().enumerate().map(|(chat, (native, _))| {
        let (native, cwd) = (native.clone(), cwd.clone());
        tokio::spawn(async move {
            let session = format!("native-soak-{chat}");
            for index in 0..TURNS {
                let started = tokio::time::timeout(
                    std::time::Duration::from_secs(300),
                    native.execute(turn(&session, &cwd, &format!("turn {index}")), &session),
                )
                .await;
                started
                    .unwrap_or_else(|_| panic!("{session}: turn {index} did not end"))
                    .unwrap_or_else(|error| panic!("{session}: turn {index}: {error}"));
            }
        })
    });
    let started = std::time::Instant::now();
    for chat in futures_util::future::join_all(chats).await {
        chat.unwrap();
    }
    eprintln!("the soak took {:?}", started.elapsed());

    let (mut turns, mut compactions, mut faults, mut waited) = (0, 0, 0, 0);
    let mut kinds = std::collections::BTreeSet::new();
    for (chat, (native, simulation)) in runs.iter().enumerate() {
        let session = format!("native-soak-{chat}");
        // `read` validates the journal against everything a chat needs of it.
        let records = native.store.read(&cwd, &session).unwrap();
        assert!(ascending(&records), "{session}");
        let statuses = ended(&records);
        assert_eq!(statuses.len(), TURNS, "{session}");
        assert!(
            statuses.iter().all(|status| *status == "completed"),
            "{session}: {statuses:?}"
        );
        let summary = journal_summary(&records);
        turns += summary["turnsCompleted"].as_u64().unwrap();
        compactions += summary["compactions"].as_u64().unwrap();
        let report = simulation.report();
        for (kind, count) in report["faults"].as_object().unwrap() {
            faults += count.as_u64().unwrap();
            kinds.insert(kind.clone());
        }
        waited += report["simulatedMillis"].as_u64().unwrap();
    }
    eprintln!("{turns} turns, {faults} faults, {compactions} compactions, {waited} ms waited");
    assert_eq!(turns as usize, CHATS * TURNS);
    assert!(faults >= 1000, "{faults}");
    assert!(compactions > 0);
    for kind in [
        "connectionFailure",
        "cut",
        "ended",
        "length",
        "malformed",
        "overflow",
        "sensitive",
        "slow",
        "status",
    ] {
        assert!(kinds.contains(kind), "{kind}: {kinds:?}");
    }
    // Weeks of waiting took no time.
    assert!(waited > 5 * 24 * 3600 * 1000, "{waited}");

    // The next process opens a chat and it answers.
    let restarted = reload(&rig);
    restarted.simulate(Simulation::parse(r#"{"steps":[{"reply":"still here"}]}"#).unwrap());
    restarted
        .execute(turn("native-soak-0", &cwd, "are you there"), "soak")
        .await
        .unwrap();
    let records = restarted.store.read(&cwd, "native-soak-0").unwrap();
    assert!(ascending(&records));
    assert_eq!(ended(&records).last(), Some(&"completed"));
    assert!(records
        .iter()
        .rev()
        .take(20)
        .any(|record| record.to_string().contains("still here")));
}

#[tokio::test]
async fn a_script_that_runs_out_refuses_the_request_instead_of_waiting_for_ever() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-simulation-out");
    let session = "native-simulation-out";
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    let native = rig.services.native.clone();
    native
        .config
        .set_simulation(Simulation::parse(r#"{"steps":[]}"#).unwrap());
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        native.execute(turn(session, &cwd, "hello"), "out"),
    )
    .await
    .expect("the turn ends");
    let _ = result;
    let records = native.store.read(&cwd, session).unwrap();
    assert_eq!(ended(&records), vec!["failed"]);
    assert!(records
        .iter()
        .any(|record| record.to_string().contains("no step left")));
}

#[tokio::test]
async fn a_simulation_stays_in_memory_and_a_real_profile_cannot_point_at_it() {
    let rig = TestRig::new();
    let native = rig.services.native.clone();
    let before = native.config.get().unwrap();
    native
        .config
        .set_simulation(Simulation::parse(r#"{"steps":[]}"#).unwrap());
    assert_eq!(native.config.load().unwrap().id, "simulation");
    assert!(!rig.paths.data_dir().join("native-provider.json").exists());
    // What Settings would save is refused, on every path a profile takes.
    assert!(native
        .config
        .update(&json!({"endpoint":crate::native::simulate::ENDPOINT}))
        .is_err());
    assert_eq!(native.config.get().unwrap(), before);
    // And a runtime nobody set a script on knows nothing of one.
    let fresh = reload(&rig);
    assert!(fresh.config.simulation().is_none());
    assert_ne!(
        fresh
            .config
            .load()
            .map(|profile| profile.id)
            .unwrap_or_default(),
        "simulation"
    );
}
