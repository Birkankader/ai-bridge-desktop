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

/// The one long chat of [`one_long_chat_survives_kills_and_opens_cold`].
const LONG_CHAT: &str = "native-long-chat";

/// Every turn runs a tool and then answers with about 1.4 KB, so a turn writes what a working turn
/// writes: its message, two requests with their frames, a tool call and result, an answer and its end.
fn long_chat_script() -> Arc<Simulation> {
    let reply =
        "A reply of the length a working answer has, with a little detail in it. ".repeat(20);
    Simulation::parse(
        &json!({
            "repeat": true,
            "steps": [
                {"toolCall": {"name": "list_files", "arguments": {"path": "."}}},
                {"reply": reply}
            ]
        })
        .to_string(),
    )
    .unwrap()
}

fn long_chat_lines(path: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// One id per line, on disk before the call returns, so that a kill right after leaves it there.
fn long_chat_note(path: &std::path::Path, id: &str) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    file.write_all(format!("{id}\n").as_bytes()).unwrap();
    file.sync_data().unwrap();
}

/// The most memory this process has had in use so far, in bytes (its peak working set on Windows, its
/// high-water resident size on Linux); 0 where neither can be asked.
fn peak_memory() -> u64 {
    memory().0
}
/// The memory this process has in use now, in bytes, as [`peak_memory`] counts it.
fn memory_now() -> u64 {
    memory().1
}
/// (peak, now).
#[cfg(windows)]
fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the counters are a plain struct the call fills, sized as the call is told.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        counters.cb = size;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) != 0 {
            (
                counters.PeakWorkingSetSize as u64,
                counters.WorkingSetSize as u64,
            )
        } else {
            (0, 0)
        }
    }
}
#[cfg(not(windows))]
fn memory() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|kb| kb.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
            .map_or(0, |kb| kb * 1024)
    };
    (field("VmHWM:"), field("VmRSS:"))
}

/// One process of [`one_long_chat_survives_kills_and_opens_cold`]: `write` runs turns until the chat has
/// as many as asked, `open` is a cold start that takes one more turn and says what it cost. It does
/// nothing unless that test started it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a process of one_long_chat_survives_kills_and_opens_cold"]
async fn long_chat_worker() {
    let Ok(root) = std::env::var("AIB_LONG_CHAT_ROOT") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let phase = std::env::var("AIB_LONG_CHAT_PHASE").unwrap();
    let started = std::time::Instant::now();
    let rig = TestRig::at(root.clone());
    let cwd = rig.project_dir("long-chat");
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    let native = rig.services.native.clone();
    let simulation = long_chat_script();
    // Not `simulate`, which stops syncing the journal: this run syncs it as the app does.
    native.config.set_simulation(simulation.clone());
    let (sent, completed) = (root.join("sent.txt"), root.join("completed.txt"));
    match phase.as_str() {
        "write" => {
            let target: usize = std::env::var("AIB_LONG_CHAT_TURNS")
                .unwrap()
                .parse()
                .unwrap();
            loop {
                let done = long_chat_lines(&completed).len();
                if done >= target {
                    break;
                }
                let request = turn(LONG_CHAT, &cwd, &format!("turn {done}"));
                let id = request.message_id.clone();
                long_chat_note(&sent, &id);
                native
                    .execute(request, "long")
                    .await
                    .unwrap_or_else(|error| panic!("turn {done}: {error}"));
                long_chat_note(&completed, &id);
            }
        }
        "open" => {
            let ready = started.elapsed();
            let peak_ready = peak_memory();
            let request = turn(LONG_CHAT, &cwd, "the turn after a cold open");
            let id = request.message_id.clone();
            long_chat_note(&sent, &id);
            let clock = std::time::Instant::now();
            let running = {
                let native = native.clone();
                tokio::spawn(async move { native.execute(request, "long").await })
            };
            // Asked without a timer, whose resolution on Windows is coarser than what is measured.
            let first = {
                let simulation = simulation.clone();
                tokio::task::spawn_blocking(move || {
                    while simulation.report()["requests"]["chat"]
                        .as_u64()
                        .unwrap_or(0)
                        == 0
                    {
                        assert!(clock.elapsed() < std::time::Duration::from_secs(600));
                        std::thread::yield_now();
                    }
                    clock.elapsed()
                })
                .await
                .unwrap()
            };
            let peak_first = peak_memory();
            running.await.unwrap().unwrap();
            let whole_turn = clock.elapsed();
            long_chat_note(&completed, &id);
            let peak_turn = peak_memory();
            // What the chat keeps while it is open, rather than what opening it took.
            let now_turn = memory_now();
            // What a history view or `Store::read` costs: every line read and parsed, in a warm process.
            let read_clock = std::time::Instant::now();
            let records = native.store.read(&cwd, LONG_CHAT).unwrap();
            let read = read_clock.elapsed();
            let journal = native
                .store
                .directory(&cwd, LONG_CHAT)
                .unwrap()
                .join("journal.jsonl");
            println!(
                "LONG_CHAT {}",
                json!({
                    "journalBytes": std::fs::metadata(journal).unwrap().len(),
                    "records": records.len(),
                    "servicesReadyMs": ready.as_secs_f64() * 1000.0,
                    "firstRequestMs": first.as_secs_f64() * 1000.0,
                    "wholeTurnMs": whole_turn.as_secs_f64() * 1000.0,
                    "fullReadMs": read.as_secs_f64() * 1000.0,
                    "peakBytesWhenReady": peak_ready,
                    "peakBytesAtFirstRequest": peak_first,
                    "peakBytesAfterTurn": peak_turn,
                    "bytesInUseAfterTurn": now_turn,
                })
            );
        }
        "store" => {
            // The journal's own share: one cold `Store::open`, read, parsed and validated, nothing else.
            let peak_ready = peak_memory();
            let clock = std::time::Instant::now();
            let journal = native.store.open(&cwd, LONG_CHAT).unwrap();
            let opened = clock.elapsed();
            let (peak_open, now_open) = (peak_memory(), memory_now());
            let kept = journal.records.len();
            drop(journal);
            println!(
                "LONG_CHAT {}",
                json!({
                    "storeOpenMs": opened.as_secs_f64() * 1000.0,
                    "recordsInMemory": kept,
                    "peakBytesWhenReady": peak_ready,
                    "peakBytesAfterOpen": peak_open,
                    "bytesInUseWhileOpen": now_open,
                })
            );
        }
        other => panic!("unknown phase {other}"),
    }
}

/// Item 11: one chat of 2,000 turns rather than many short ones, its journal synced as the app syncs
/// it, the writing process killed three times part way through a turn, then opened cold by a process
/// of its own. Every message whose turn was answered is in the journal once, nothing is there that was
/// not sent, and the cold open's cost is printed. Minutes long, so not in the default suite:
/// `bash ./scripts/build.sh desktop-test one_long_chat -- --ignored --nocapture`.
/// `AIB_LONG_CHAT_TURNS` sets another length and `AIB_LONG_CHAT_KEEP` a folder that is kept.
#[test]
#[ignore = "a measurement that takes minutes; run it on purpose"]
fn one_long_chat_survives_kills_and_opens_cold() {
    use std::process::{Command, Stdio};
    let turns: usize = std::env::var("AIB_LONG_CHAT_TURNS")
        .ok()
        .and_then(|turns| turns.parse().ok())
        .unwrap_or(2000);
    let temp = tempfile::tempdir().unwrap();
    let root = std::env::var("AIB_LONG_CHAT_KEEP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| temp.path().to_path_buf());
    std::fs::create_dir_all(&root).unwrap();
    let name = concat!(module_path!(), "::long_chat_worker");
    let name = name.split_once("::").unwrap().1;
    let worker = |phase: &str| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                name,
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("AIB_LONG_CHAT_ROOT", &root)
            .env("AIB_LONG_CHAT_PHASE", phase)
            .env("AIB_LONG_CHAT_TURNS", turns.to_string())
            .stdin(Stdio::null());
        command
    };
    let completed = root.join("completed.txt");
    let clock = std::time::Instant::now();
    for (index, kill_at) in [turns / 4, turns / 2, turns * 3 / 4]
        .into_iter()
        .enumerate()
    {
        let mut child = worker("write")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        while long_chat_lines(&completed).len() < kill_at {
            assert!(child.try_wait().unwrap().is_none(), "the writer stopped");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Into the next turn, at another point each time.
        std::thread::sleep(std::time::Duration::from_millis(5 + 40 * index as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        eprintln!(
            "killed after {} answered turns, {:?} in",
            long_chat_lines(&completed).len(),
            clock.elapsed()
        );
    }
    let status = worker("write").stdout(Stdio::null()).status().unwrap();
    assert!(status.success());
    eprintln!("{turns} turns written in {:?}", clock.elapsed());

    let cwd = root.join("long-chat").display().to_string();
    let store = crate::native::store::Store::new(&crate::Paths::new(root.join("home")));
    let check = || {
        let records = store.read(&cwd, LONG_CHAT).unwrap();
        assert!(ascending(&records));
        let ids = records
            .iter()
            .filter(|record| record["event"]["type"] == "turn_started")
            .map(|record| record["event"]["messageId"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        let unique = ids.iter().collect::<std::collections::HashSet<_>>();
        assert_eq!(unique.len(), ids.len(), "a message went in twice");
        let sent = long_chat_lines(&root.join("sent.txt"));
        let sent = sent.iter().collect::<std::collections::HashSet<_>>();
        assert!(
            ids.iter().all(|id| sent.contains(id)),
            "a message nobody sent"
        );
        let answered = long_chat_lines(&completed);
        let missing = answered
            .iter()
            .filter(|id| !unique.contains(id))
            .collect::<Vec<_>>();
        assert!(
            missing.is_empty(),
            "answered but not in the journal: {missing:?}"
        );
        eprintln!(
            "{} sent, {} answered, {} in the journal, turn ends {:?}",
            sent.len(),
            answered.len(),
            ids.len(),
            ended(&records).into_iter().fold(
                std::collections::BTreeMap::<&str, usize>::new(),
                |mut all, status| {
                    *all.entry(status).or_default() += 1;
                    all
                }
            )
        );
    };
    check();
    for phase in ["store", "open", "open"] {
        let output = worker(phase).output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let report = stdout
            .lines()
            .find_map(|line| line.split_once("LONG_CHAT ").map(|(_, report)| report))
            .filter(|_| output.status.success())
            .unwrap_or_else(|| {
                panic!(
                    "the open did not report:\n{stdout}\n{}",
                    String::from_utf8_lossy(&output.stderr)
                )
            });
        eprintln!("cold {phase}: {report}");
    }
    check();
}

/// A chat that the context window makes the agent summarize every fifty turns: each turn lists files
/// and answers, and every fiftieth answer reports a nearly full window.
fn summarized_chat_script() -> Arc<Simulation> {
    let reply =
        "A reply of the length a working answer has, with a little detail in it. ".repeat(20);
    let mut steps = Vec::new();
    for turn in 0..50 {
        steps.push(json!({"toolCall": {"name": "list_files", "arguments": {"path": "."}}}));
        let prompt = if turn == 49 { 95_000 } else { 2_000 };
        steps.push(json!({
            "reply": reply,
            "usage": {"prompt_tokens": prompt, "completion_tokens": 50}
        }));
    }
    Simulation::parse(
        &json!({"repeat": true, "contextWindow": 100_000, "steps": steps}).to_string(),
    )
    .unwrap()
}

/// What a turn costs late in a long chat that is summarized as it goes: about what it cost early on. The
/// work that read every record of the chat at every request (validation, the lookups of a turn, the
/// provider view, the recovery of delegated results) made the 1,200th turn of this chat take 74 ms
/// against 28 ms at the 100th. Opt-in: `AIB_TURN_COST_TURNS` (default 1200) turns; prints the mean of
/// every hundred turns. Run it in release, alone: it measures time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement; run in release with --ignored --nocapture"]
async fn a_turn_late_in_a_long_summarized_chat_costs_what_an_early_one_did() {
    let turns: usize = std::env::var("AIB_TURN_COST_TURNS")
        .ok()
        .and_then(|turns| turns.parse().ok())
        .unwrap_or(1200)
        .max(300);
    let rig = TestRig::new();
    let cwd = rig.project_dir("turn-cost");
    rig.set_cli_path("definitely-absent-native-test-agent.exe");
    let native = rig.services.native.clone();
    native.config.set_simulation(summarized_chat_script());
    let mut means = Vec::new();
    let mut block = std::time::Duration::ZERO;
    for index in 0..turns {
        let clock = std::time::Instant::now();
        native
            .execute(turn(LONG_CHAT, &cwd, &format!("turn {index}")), "cost")
            .await
            .unwrap();
        block += clock.elapsed();
        if (index + 1) % 100 == 0 {
            let (records, summaries) = native
                .store
                .shared(&cwd, LONG_CHAT)
                .map(|journal| {
                    let journal = journal.lock().unwrap();
                    (
                        journal.records.len(),
                        journal.of_kind("compaction_committed").count(),
                    )
                })
                .unwrap_or((0, 0));
            let mean = block.as_secs_f64() * 1000.0 / 100.0;
            eprintln!(
                "turns {}: {mean:.1} ms a turn, {records} records, {summaries} summaries",
                index + 1
            );
            means.push(mean);
            block = std::time::Duration::ZERO;
        }
    }
    // The second hundred, once the chat had its first summaries, against the last hundred.
    let (early, late) = (means[1], *means.last().unwrap());
    assert!(
        late < early * 2.0,
        "a turn took {late:.1} ms at the end and {early:.1} ms early on"
    );
}
