//! `CliChild` against the fake CLI: spawn contract, stdin and stdout, stderr, exit, killing the
//! tree, dropping, tracking. No real `claude` (ADR section 5.5).

mod cli_support;

use ai_bridge_core::cli::{
    CliChild, Env, LiveChildren, SpawnError, SpawnSpec, StdinError, StdoutLimits,
};
use cli_support::*;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

fn spawn(scratch: &Scratch, scenario: Option<&Path>, args: &[&str]) -> CliChild {
    CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, strings(args))
            .env(scratch.fake_env(scenario))
            .cwd(scratch.path()),
    )
    .expect("the fake CLI starts")
}

async fn collect(child: &mut CliChild) -> Vec<Value> {
    let mut stdout = child.take_stdout().expect("stdout");
    let mut events = Vec::new();
    while let Some(event) = stdout.next().await {
        events.push(event);
    }
    events
}

#[tokio::test]
async fn the_cli_gets_exactly_the_argv_environment_cwd_and_config_dir_it_was_given() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &[json!({ "exit": 0 })]);
    let config = scratch.join("claude-config");
    // Only what the fake needs (plus SystemRoot, which Windows programs expect): nothing else of
    // this process's environment may reach the CLI.
    let mut env = Env::new()
        .with(
            "FAKE_CLAUDE_RECORD",
            scratch.record_path().to_string_lossy().into_owned(),
        )
        .with(
            "FAKE_CLAUDE_SCENARIO",
            scenario.to_string_lossy().into_owned(),
        )
        .with("MY_VARIABLE", "value 1");
    if let Some(root) = std::env::var_os("SystemRoot") {
        env.set("SystemRoot", root.to_string_lossy().into_owned());
    }
    let child = CliChild::spawn(
        SpawnSpec::new(
            FAKE_CLAUDE,
            strings(&["-p", "--model", "opus", "a b", "ü\"x"]),
        )
        .env(env)
        .cwd(scratch.path())
        .claude_config_dir(Some(&config)),
    )
    .unwrap();
    child.wait().await;

    let records = scratch.records();
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(record["pid"], child.pid());
    assert_eq!(
        record["argv"],
        json!(["-p", "--model", "opus", "a b", "ü\"x"])
    );
    let cwd = std::fs::canonicalize(record["cwd"].as_str().unwrap()).unwrap();
    assert_eq!(cwd, std::fs::canonicalize(scratch.path()).unwrap());
    assert_eq!(record["env"]["MY_VARIABLE"], "value 1");
    assert_eq!(
        Path::new(record["env"]["CLAUDE_CONFIG_DIR"].as_str().unwrap()),
        config
    );
    // The environment is exactly the one given: nothing is inherited from this process.
    assert!(record["env"].get("CARGO_MANIFEST_DIR").is_none());
}

#[tokio::test]
async fn an_unset_config_dir_stays_unset() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &[json!({ "exit": 0 })]);
    let child = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, vec![])
            .env(
                scratch
                    .fake_env(Some(&scenario))
                    .with("CLAUDE_CONFIG_DIR", "/inherited"),
            )
            .claude_config_dir(None),
    )
    .unwrap();
    child.wait().await;
    assert!(scratch.records()[0]["env"]
        .get("CLAUDE_CONFIG_DIR")
        .is_none());
}

#[tokio::test]
async fn stdout_events_arrive_unedited_in_order_and_stdin_lines_reach_the_cli() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit": { "z": 1, "a": [1, 2, { "k": null }], "text": "Üç 🧭" } }),
            json!({ "expect": { "type": "user" } }),
            json!({ "emit": "$stdin.message" }),
            json!({ "emit": { "type": "result", "n": 3 } }),
        ],
    );
    let mut child = spawn(&scratch, Some(&scenario), &[]);
    let stdin = child.stdin().expect("stdin");
    let message = json!({ "type": "user", "message": { "role": "user", "content": "Merhaba 🧭", "b": 1, "a": 2 } });
    stdin.write_json(&message).await.unwrap();

    let events = collect(&mut child).await;
    assert_eq!(events.len(), 3);
    // Key order and content are the CLI's own: nothing is renamed, filtered or re-modelled.
    assert_eq!(
        events[0].to_string(),
        r#"{"z":1,"a":[1,2,{"k":null}],"text":"Üç 🧭"}"#
    );
    assert_eq!(events[1].to_string(), message["message"].to_string());
    assert_eq!(events[2], json!({ "type": "result", "n": 3 }));
    // And what was written was one compact JSON line.
    assert_eq!(scratch.stdin_log(), vec![message.to_string()]);
}

#[tokio::test]
async fn blank_and_non_json_stdout_lines_are_skipped() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_raw": "Warning: something that is not JSON" }),
            json!({ "emit_raw": "" }),
            json!({ "emit_raw": "   " }),
            json!({ "emit": { "ok": true } }),
            json!({ "emit": { "tail": 1 }, "newline": false }),
        ],
    );
    let mut child = spawn(&scratch, Some(&scenario), &[]);
    // The unterminated last event is delivered at the end of the stream.
    assert_eq!(
        collect(&mut child).await,
        vec![json!({ "ok": true }), json!({ "tail": 1 })]
    );
}

#[tokio::test]
async fn a_large_event_arrives_whole() {
    let scratch = Scratch::new();
    let big = "ç🧭".repeat(300_000);
    let scenario = scratch.scenario(
        "s.jsonl",
        &[json!({ "emit": { "type": "assistant", "text": big } })],
    );
    let mut child = spawn(&scratch, Some(&scenario), &[]);
    let events = collect(&mut child).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["text"].as_str().unwrap(), big);
}

#[tokio::test]
async fn stderr_is_captured_and_a_session_conflict_is_noticed() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "stderr": "Error: Session ID 123 is already in use." }),
            json!({ "exit": 1 }),
        ],
    );
    let mut child = spawn(&scratch, Some(&scenario), &[]);
    let _ = collect(&mut child).await;
    let exit = child.wait().await;
    assert_eq!(exit.code, Some(1));
    assert!(!exit.success);
    assert!(child.stderr().contains("is already in use"));
    assert!(child.session_already_in_use());
}

#[tokio::test]
async fn the_exit_code_is_reported_to_every_waiter_and_again_later() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &[json!({ "exit": 7 })]);
    let child = spawn(&scratch, Some(&scenario), &[]);
    let (a, b) = tokio::join!(child.wait(), child.wait());
    assert_eq!(a.code, Some(7));
    assert_eq!(a, b);
    assert_eq!(child.wait().await, a);
    assert_eq!(child.exit_info(), Some(a));
    assert!(child.has_exited());
}

#[tokio::test]
async fn closing_stdin_ends_a_cli_that_waits_for_it() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "wait_stdin_eof": true }),
            json!({ "emit": { "bye": true } }),
        ],
    );
    let mut child = spawn(&scratch, Some(&scenario), &[]);
    let stdin = child.stdin().unwrap();
    stdin.write_line(r#"{"type":"user"}"#).await.unwrap();
    assert!(child.wait_for(Duration::from_millis(300)).await.is_none());
    stdin.close().await;
    assert!(stdin.is_closed().await);
    assert!(matches!(
        stdin.write_line("x").await,
        Err(StdinError::Closed)
    ));
    assert_eq!(collect(&mut child).await, vec![json!({ "bye": true })]);
    assert_eq!(child.wait().await.code, Some(0));
}

#[tokio::test]
async fn writing_to_a_cli_that_is_gone_fails_and_then_says_closed() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &[json!({ "exit": 0 })]);
    let child = spawn(&scratch, Some(&scenario), &[]);
    let stdin = child.stdin().unwrap();
    child.wait().await;
    let mut failure = None;
    for _ in 0..50 {
        if let Err(error) = stdin.write_line(&"x".repeat(4096)).await {
            failure = Some(error);
            break;
        }
    }
    assert!(failure.is_some(), "a write to a dead pipe must fail");
    assert!(matches!(
        stdin.write_line("x").await,
        Err(StdinError::Closed)
    ));
}

#[tokio::test]
async fn kill_tree_ends_the_cli_and_everything_it_started() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "spawn_child": {
                "sleep_ms": 600_000,
                "pid_file": scratch.join("child.pid"),
                "grandchild_pid_file": scratch.join("grandchild.pid")
            }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let child = spawn(&scratch, Some(&scenario), &[]);
    let child_pid = scratch.wait_for_pid_file("child.pid");
    let grandchild_pid = scratch.wait_for_pid_file("grandchild.pid");
    for pid in [child.pid(), child_pid, grandchild_pid] {
        assert!(is_alive(pid));
    }

    child.kill_tree();
    // Windows has no gentler signal; on POSIX the sleepers ignore nothing, so SIGTERM is enough.
    let exit = child.wait_for(Duration::from_secs(15)).await;
    assert!(exit.is_some(), "the CLI must exit");
    wait_until_gone(child_pid);
    wait_until_gone(grandchild_pid);
    wait_until_gone(child.pid());
}

#[tokio::test]
async fn kill_tree_force_also_ends_the_whole_tree() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "spawn_child": { "sleep_ms": 600_000, "pid_file": scratch.join("child.pid") }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let child = spawn(&scratch, Some(&scenario), &[]);
    let child_pid = scratch.wait_for_pid_file("child.pid");
    child.kill_tree_force();
    assert!(child.wait_for(Duration::from_secs(15)).await.is_some());
    wait_until_gone(child_pid);
    // Killing again after the exit is harmless.
    child.kill_tree();
    child.kill_tree_force();
}

#[tokio::test]
async fn dropping_the_child_does_not_leak_the_process_tree() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "spawn_child": { "sleep_ms": 600_000, "pid_file": scratch.join("child.pid") }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let child = spawn(&scratch, Some(&scenario), &[]);
    let pid = child.pid();
    let child_pid = scratch.wait_for_pid_file("child.pid");
    assert!(is_alive(pid));
    drop(child);
    wait_until_gone(pid);
    wait_until_gone(child_pid);
}

// The MSYS case: a background worker that outlives the CLI's own exit. The job takes it with the
// CLI, as closing the job handle did for the Node helper; a POSIX process group simply outlives
// its leader, as it did under Node.
#[cfg(windows)]
#[tokio::test]
async fn what_the_cli_leaves_behind_when_it_exits_goes_with_it() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "spawn_child": { "sleep_ms": 600_000, "pid_file": scratch.join("child.pid") }}),
            json!({ "sleep_ms": 400 }),
            json!({ "exit": 4 }),
        ],
    );
    let child = spawn(&scratch, Some(&scenario), &[]);
    let child_pid = scratch.wait_for_pid_file("child.pid");
    assert_eq!(child.wait().await.code, Some(4));
    wait_until_gone(child_pid);
}

#[tokio::test]
async fn the_cli_is_in_its_job_before_its_first_child_can_run() {
    // The very first step starts a child: had the job been assigned after the CLI started
    // running, this child could escape it. Killing the CLI's tree must still reach it.
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "spawn_child": { "sleep_ms": 600_000, "pid_file": scratch.join("child.pid") }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    for round in 0..5 {
        let _ = std::fs::remove_file(scratch.join("child.pid"));
        let child = spawn(&scratch, Some(&scenario), &[]);
        let child_pid = scratch.wait_for_pid_file("child.pid");
        child.kill_tree_force();
        child
            .wait_for(Duration::from_secs(15))
            .await
            .expect("exits");
        wait_until_gone(child_pid);
        assert!(!is_alive(child_pid), "round {round}");
    }
}

#[tokio::test]
async fn a_tracked_child_is_known_until_it_exits_and_shutdown_ends_the_live_ones() {
    let scratch = Scratch::new();
    let live = LiveChildren::new();
    let quick = scratch.scenario("quick.jsonl", &[json!({ "exit": 0 })]);
    let sleepy = scratch.scenario("sleepy.jsonl", &sleeping());

    let first = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, vec![])
            .env(scratch.fake_env(Some(&quick)))
            .tracked_by(&live),
    )
    .unwrap();
    first.wait().await;
    assert!(live.is_empty(), "an exited CLI is forgotten");

    let second = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, vec![])
            .env(scratch.fake_env(Some(&sleepy)))
            .tracked_by(&live),
    )
    .unwrap();
    assert_eq!(live.pids(), vec![second.pid()]);
    assert_eq!(live.kill_all(), 1);
    assert!(second.wait_for(Duration::from_secs(15)).await.is_some());
    assert!(live.is_empty());
}

#[tokio::test]
async fn a_binary_that_does_not_exist_is_a_not_found_spawn_error() {
    let scratch = Scratch::new();
    let missing = scratch.join("no-such-claude.exe");
    let error = CliChild::spawn(SpawnSpec::new(
        missing.to_string_lossy().into_owned(),
        vec![],
    ))
    .unwrap_err();
    assert!(matches!(error, SpawnError::Io(_)));
    assert!(error.is_not_found(), "{error}");
}

#[tokio::test]
async fn a_working_directory_that_does_not_exist_fails_the_start() {
    let scratch = Scratch::new();
    let error = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, vec![])
            .env(scratch.fake_env(None))
            .cwd(scratch.join("no-such-dir")),
    )
    .unwrap_err();
    assert!(matches!(error, SpawnError::Io(_)), "{error}");
}

#[tokio::test]
async fn the_settings_file_a_start_holds_lives_until_the_process_has_exited() {
    use ai_bridge_core::cli::LaunchSettingsFile;
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &[json!({ "wait_stdin_eof": true })]);
    let settings = LaunchSettingsFile::create_in(
        scratch.path(),
        json!({ "env": { "A": "1" } }).as_object().unwrap(),
    )
    .unwrap();
    let file = settings.path().to_owned();
    let mut args = settings.args();
    args.push("-p".into());
    let child = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, args)
            .env(scratch.fake_env(Some(&scenario)))
            .hold(settings),
    )
    .unwrap();
    // Running: the file the CLI was pointed at is still there.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(file.exists());
    child.stdin().unwrap().close().await;
    child.wait().await;
    wait_until(
        "the settings file to be removed",
        Duration::from_secs(5),
        || !file.exists(),
    );
}

#[tokio::test]
async fn a_stdout_beyond_its_limits_is_cut_off_and_flagged() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit": { "first": true } }),
            json!({ "emit_bytes": 3_000_000 }),
            json!({ "emit": { "never": true } }),
        ],
    );
    let mut child = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, vec![])
            .env(scratch.fake_env(Some(&scenario)))
            .stdout_limits(StdoutLimits {
                max_line_bytes: 1024 * 1024,
                max_total_bytes: 16 * 1024 * 1024,
            }),
    )
    .unwrap();
    let events = collect(&mut child).await;
    assert_eq!(events, vec![json!({ "first": true })]);
    assert!(child.stdout_overflowed());
    child.kill_tree_force();
}

#[tokio::test]
async fn a_registered_child_is_in_the_registry_while_it_runs_and_gone_after_it_exits() {
    use ai_bridge_core::cli::CliRegistry;
    use std::sync::Arc;
    let scratch = Scratch::new();
    let registry = Arc::new(CliRegistry::new(scratch.join("cli-registry")));
    let scenario = scratch.scenario("s.jsonl", &[json!({ "wait_stdin_eof": true })]);
    let child = CliChild::spawn(
        SpawnSpec::new(FAKE_CLAUDE, strings(&["--session-id", "sess-reg"]))
            .env(scratch.fake_env(Some(&scenario)))
            .registered(&registry, "sess-reg", "/work"),
    )
    .unwrap();

    let entries = registry.read_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].pid, child.pid());
    assert_eq!(entries[0].session_id, "sess-reg");
    assert_eq!(entries[0].working_dir, "/work");

    child.stdin().unwrap().close().await;
    child.wait().await;
    assert!(
        registry.read_entries().is_empty(),
        "forgotten once it exited"
    );
}

// The app dying is the case no code runs for: the job handle closes with the process and the
// kernel ends the CLI and everything it started. The test re-runs itself as the "app", kills it,
// and looks for the survivors.
#[cfg(windows)]
#[test]
fn when_the_app_is_killed_its_cli_tree_goes_with_it() {
    const HOLDER_DIR: &str = "AI_BRIDGE_TEST_HOLDER_DIR";
    if let Some(dir) = std::env::var_os(HOLDER_DIR) {
        // The "app": start a CLI that starts a child, report the pids, and wait to be killed.
        let dir = std::path::PathBuf::from(dir);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let env = process_env().with(
                "FAKE_CLAUDE_SCENARIO",
                dir.join("holder.jsonl").to_string_lossy().into_owned(),
            );
            let child = CliChild::spawn(SpawnSpec::new(FAKE_CLAUDE, vec![]).env(env)).unwrap();
            std::fs::write(dir.join("cli.pid"), child.pid().to_string()).unwrap();
            std::future::pending::<()>().await;
        });
        return;
    }

    let scratch = Scratch::new();
    scratch.scenario(
        "holder.jsonl",
        &[
            json!({ "spawn_child": {
                "sleep_ms": 600_000,
                "pid_file": scratch.join("child.pid"),
                "grandchild_pid_file": scratch.join("grandchild.pid")
            }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let mut app = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "when_the_app_is_killed_its_cli_tree_goes_with_it",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HOLDER_DIR, scratch.path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let cli = scratch.wait_for_pid_file("cli.pid");
    let child = scratch.wait_for_pid_file("child.pid");
    let grandchild = scratch.wait_for_pid_file("grandchild.pid");
    for pid in [cli, child, grandchild] {
        assert!(is_alive(pid));
    }

    app.kill().unwrap();
    app.wait().unwrap();

    wait_until_gone(cli);
    wait_until_gone(child);
    wait_until_gone(grandchild);
}

// The ACP bridge's agent runs in a process group of its own, which the signal that stops the bridge
// does not reach: on Linux the kernel ends it with its parent. The kernel counts the thread that
// started the child as the parent, which makes the death of the parent easy to stage here.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_child_that_dies_with_its_parent_is_ended_by_the_kernel_when_the_parent_goes() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("sleep.jsonl", &sleeping());
    let env = scratch.fake_env(Some(&scenario));
    let runtime = tokio::runtime::Handle::current();
    let cwd = scratch.path().to_path_buf();
    let (staying, leaving) = (env.clone(), env);

    // One child started by a thread that ends, one by a thread that ends too but did not ask.
    let (leaving_pid, staying_pid) = std::thread::spawn(move || {
        let _entered = runtime.enter();
        let asked = CliChild::spawn(
            SpawnSpec::new(FAKE_CLAUDE, vec![])
                .env(leaving)
                .cwd(&cwd)
                .die_with_parent(),
        )
        .expect("the fake CLI starts");
        let not_asked = CliChild::spawn(SpawnSpec::new(FAKE_CLAUDE, vec![]).env(staying).cwd(&cwd))
            .expect("the fake CLI starts");
        let pids = (asked.pid(), not_asked.pid());
        // Dropping a child would end it: they are left running.
        std::mem::forget(asked);
        std::mem::forget(not_asked);
        pids
    })
    .join()
    .unwrap();

    wait_until_gone(leaving_pid);
    assert!(
        is_alive(staying_pid),
        "only the child that asked for it is ended"
    );
    // The one that stayed is ended by hand.
    ai_bridge_core::cli::posix::kill_group(staying_pid);
}
