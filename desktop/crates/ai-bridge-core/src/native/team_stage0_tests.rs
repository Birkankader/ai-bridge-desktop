//! What children of one chat do to each other today, and what happens to them when the window
//! leaves: the measurements stage 0 of the teams plan rests on. Real worktrees and real commands
//! against a loopback gateway. They pin behaviour that stage 2a of the plan changes, and change
//! with it.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

const SLOW: Duration = Duration::from_secs(60);

struct Probe {
    /// How long Alpha's command sleeps.
    sleep: u64,
    /// Beta writes a file; otherwise it only answers.
    beta_writes: bool,
    /// The parent launches Beta on its next request, once `flag` is set; otherwise both at once.
    beta_later: bool,
}

/// Alpha runs one long command. Beta's first answer waits for `flag`.
async fn gateway(probe: Probe, flag: Arc<AtomicBool>) -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(vec![]));
    let seen = requests.clone();
    let probe = Arc::new(probe);
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (seen, probe, flag) = (seen.clone(), probe.clone(), flag.clone());
            tokio::spawn(async move {
                let (_, body) = request(&mut socket).await;
                seen.lock().unwrap().push(body.clone());
                let messages = body["messages"].as_array().unwrap();
                let seed = messages.iter().find(|m| m["role"] == "user").unwrap()["content"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let tools = messages.iter().filter(|m| m["role"] == "tool").count();
                let opened = async {
                    while !flag.load(Ordering::SeqCst) {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                };
                let alpha = (
                    "launch-alpha",
                    "delegate_task",
                    json!({"title":"Alpha","prompt":"CHILD_ALPHA"}),
                );
                let beta = (
                    "launch-beta",
                    "delegate_task",
                    json!({"title":"Beta","prompt":"CHILD_BETA"}),
                );
                let reply = if seed.contains("CHILD_ALPHA") {
                    if tools == 0 {
                        let (shell, command) = if cfg!(windows) {
                            ("powershell", format!("Set-Content -LiteralPath marker.txt started; Start-Sleep -Seconds {}", probe.sleep))
                        } else {
                            (
                                "sh",
                                format!("printf started > marker.txt; sleep {}", probe.sleep),
                            )
                        };
                        Reply::tools(vec![(
                            "alpha-command",
                            "run_command",
                            json!({"shell":shell,"command":command}),
                        )])
                    } else {
                        Reply::final_text("ALPHA_DONE")
                    }
                } else if seed.contains("CHILD_BETA") {
                    opened.await;
                    if tools == 0 && probe.beta_writes {
                        Reply::tools(vec![(
                            "beta-write",
                            "write_file",
                            json!({"path":"beta.txt","content":"beta"}),
                        )])
                    } else {
                        Reply::final_text("BETA_DONE")
                    }
                } else if tools == 0 && probe.beta_later {
                    Reply::tools(vec![alpha])
                } else if tools == 0 {
                    Reply::tools(vec![alpha, beta])
                } else if tools == 1 && probe.beta_later {
                    opened.await;
                    Reply::tools(vec![beta])
                } else {
                    Reply::final_text("PARENT_DONE")
                };
                let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.body.len(), reply.body).as_bytes()).await;
            });
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

fn task(rig: &TestRig, title: &str) -> Option<Value> {
    events(rig)
        .into_iter()
        .rev()
        .find(|r| {
            r["event"]["type"] == "delegation_task_updated" && r["event"]["task"]["title"] == title
        })
        .map(|r| r["event"]["task"].clone())
}

async fn until<T>(what: &str, within: Duration, mut check: impl FnMut() -> Option<T>) -> T {
    tokio::time::timeout(within, async {
        loop {
            if let Some(found) = check() {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Never saw: {what}"))
}

async fn ready(rig: &TestRig, title: &str) -> PathBuf {
    until(&format!("{title}'s worktree"), SLOW, || {
        task(rig, title)
            .filter(|t| t["workspace"]["state"] == "ready")
            .map(|t| PathBuf::from(t["workspace"]["path"].as_str().unwrap()))
    })
    .await
}

async fn approve(rig: &TestRig, cwd: &str, title: &str) {
    let found = until(&format!("{title}'s card"), SLOW, || {
        task(rig, title).filter(|t| t["pendingPermission"].is_object())
    })
    .await;
    let pending = &found["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            cwd,
            "root",
            found["rootRunId"].as_str().unwrap(),
            found["taskId"].as_str().unwrap(),
            found["childSessionId"].as_str().unwrap(),
            found["childRunId"].as_str().unwrap(),
            pending["requestId"].as_str().unwrap(),
            pending["toolCallId"].as_str().unwrap(),
            true,
            false,
            false,
            None,
        )
        .unwrap();
}

async fn exists(path: &Path, within: Duration) {
    let shown = path.display().to_string();
    until(&shown, within, || path.exists().then_some(())).await;
}

async fn setup(
    name: &str,
    probe: Probe,
) -> (
    TestRig,
    String,
    Gateway,
    Arc<AtomicBool>,
    tokio::sync::oneshot::Receiver<Result<(), String>>,
) {
    let rig = TestRig::new();
    let cwd = rig.project_dir(name);
    let flag = Arc::new(AtomicBool::new(false));
    let gateway = gateway(probe, flag.clone()).await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(3).unwrap();
    let finished = super::delegation_tests::start(&rig, "root", &cwd).await;
    (rig, cwd, gateway, flag, finished)
}

/// The time a sibling's approved edit takes while Alpha's command runs. Stage 0 measured 19.9 s;
/// since the lock split (3a) an edit in its own worktree does not wait for a sibling's command.
#[tokio::test(flavor = "multi_thread")]
async fn stage0_a_long_command_no_longer_holds_a_siblings_approved_edit() {
    let probe = Probe {
        sleep: 20,
        beta_writes: true,
        beta_later: false,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-edit", probe).await;
    let alpha = ready(&rig, "Alpha").await;
    let beta = ready(&rig, "Beta").await;
    approve(&rig, &cwd, "Alpha").await;
    exists(&alpha.join("marker.txt"), SLOW).await;
    flag.store(true, Ordering::SeqCst);
    approve(&rig, &cwd, "Beta").await;
    let approved = Instant::now();
    exists(&beta.join("beta.txt"), SLOW).await;
    let waited = approved.elapsed();
    println!("stage0 edit beside a running 20 s command: {waited:?}");
    tokio::time::timeout(SLOW, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        waited < Duration::from_secs(5),
        "the edit waited for a sibling's command: {waited:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stage0_control_an_edit_with_nothing_running_is_immediate() {
    let probe = Probe {
        sleep: 1,
        beta_writes: true,
        beta_later: false,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-control", probe).await;
    flag.store(true, Ordering::SeqCst);
    // Both folders first: a child being prepared holds the same lease.
    ready(&rig, "Alpha").await;
    let beta = ready(&rig, "Beta").await;
    approve(&rig, &cwd, "Beta").await;
    let approved = Instant::now();
    exists(&beta.join("beta.txt"), SLOW).await;
    let waited = approved.elapsed();
    println!("stage0 edit with nothing running: {waited:?}");
    approve(&rig, &cwd, "Alpha").await;
    tokio::time::timeout(SLOW, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        waited < Duration::from_secs(5),
        "the control waited: {waited:?}"
    );
}

/// A child launched while a sibling's command runs does not even get its folder.
#[tokio::test(flavor = "multi_thread")]
async fn stage0_a_long_command_holds_a_new_childs_worktree() {
    let probe = Probe {
        sleep: 25,
        beta_writes: false,
        beta_later: true,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-prepare", probe).await;
    let alpha = ready(&rig, "Alpha").await;
    approve(&rig, &cwd, "Alpha").await;
    exists(&alpha.join("marker.txt"), SLOW).await;
    flag.store(true, Ordering::SeqCst);
    let opened = Instant::now();
    ready(&rig, "Beta").await;
    let waited = opened.elapsed();
    println!("stage0 worktree beside a running 25 s command: {waited:?}");
    tokio::time::timeout(SLOW, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        waited > Duration::from_secs(10),
        "the worktree did not wait: {waited:?}"
    );
}

/// A sibling that finishes while a command runs for longer than the capture budget.
#[tokio::test(flavor = "multi_thread")]
async fn stage0_a_command_past_the_capture_budget_and_a_finished_sibling() {
    let probe = Probe {
        sleep: 80,
        beta_writes: false,
        beta_later: false,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-capture", probe).await;
    let alpha = ready(&rig, "Alpha").await;
    ready(&rig, "Beta").await;
    approve(&rig, &cwd, "Alpha").await;
    exists(&alpha.join("marker.txt"), SLOW).await;
    flag.store(true, Ordering::SeqCst);
    let started = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(180), finished).await;
    println!(
        "stage0 capture: turn ended after {:?}: {result:?}",
        started.elapsed()
    );
    for title in ["Alpha", "Beta"] {
        let found = task(&rig, title).unwrap();
        println!(
            "stage0 capture: {title}: status {} error {} changes {}",
            found["status"], found["error"], found["result"]["changes"]["state"]
        );
    }
    // H1: Beta's capture waited for Alpha's command without spending its budget on the wait, so a
    // sound command and a sibling that only answered both finish, and the group stays up.
    assert!(result.unwrap().unwrap().is_ok());
    for title in ["Alpha", "Beta"] {
        let found = task(&rig, title).unwrap();
        assert_eq!(found["status"], "completed", "{found}");
        assert_eq!(found["result"]["changes"]["state"], "ready", "{found}");
    }
}

async fn left_alone(rig: &TestRig, leaving_to: &str, cwd: &str) -> bool {
    tokio::time::pause();
    rig.services
        .sessions
        .subscribe("native-window", leaving_to, Some(cwd));
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    // Time for a cancellation to reach the run.
    for _ in 0..500 {
        if !rig.services.native.active("root") {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    true
}

#[tokio::test]
async fn stage0_the_window_moves_to_another_chat_during_a_child() {
    let probe = Probe {
        sleep: 1,
        beta_writes: false,
        beta_later: false,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-other", probe).await;
    flag.store(true, Ordering::SeqCst);
    until("Alpha's card", SLOW, || {
        task(&rig, "Alpha").filter(|t| t["pendingPermission"].is_object())
    })
    .await;
    let alive = left_alone(&rig, "other", &cwd).await;
    println!("stage0 window moved to another chat, 31 s later the tree is alive: {alive}");
    // H2: the window was only watching; Alpha's card still waits for an answer.
    let waiting = task(&rig, "Alpha").is_some_and(|t| t["pendingPermission"].is_object());
    rig.services.native.stop("root");
    let _ = tokio::time::timeout(SLOW, finished).await;
    assert!(alive);
    assert!(waiting);
}

/// The control: nothing is wrong with the clock or the run while another window stays on it.
#[tokio::test]
async fn stage0_control_a_second_window_keeps_the_tree_alive() {
    let probe = Probe {
        sleep: 1,
        beta_writes: false,
        beta_later: false,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-second-view", probe).await;
    flag.store(true, Ordering::SeqCst);
    rig.services.connections.add("second-window");
    rig.services
        .sessions
        .subscribe("second-window", "root", Some(&cwd));
    until("Alpha's card", SLOW, || {
        task(&rig, "Alpha").filter(|t| t["pendingPermission"].is_object())
    })
    .await;
    let alive = left_alone(&rig, "other", &cwd).await;
    println!("stage0 a second window stayed, 31 s later the tree is alive: {alive}");
    rig.services.native.stop("root");
    let _ = tokio::time::timeout(SLOW, finished).await;
    assert!(alive);
}

#[tokio::test]
async fn stage0_the_window_opens_a_child_chat() {
    let probe = Probe {
        sleep: 1,
        beta_writes: false,
        beta_later: false,
    };
    let (rig, cwd, _gateway, flag, finished) = setup("stage0-child", probe).await;
    flag.store(true, Ordering::SeqCst);
    let alpha = until("Alpha's card", SLOW, || {
        task(&rig, "Alpha").filter(|t| t["pendingPermission"].is_object())
    })
    .await;
    let child = alpha["childSessionId"].as_str().unwrap();
    let alive = left_alone(&rig, child, &cwd).await;
    println!("stage0 window opened the child chat, 31 s later the tree is alive: {alive}");
    rig.services.native.stop("root");
    let _ = tokio::time::timeout(SLOW, finished).await;
    assert!(alive);
}

/// The same with no children at all: a plain turn the window left.
#[tokio::test]
async fn stage0_the_window_moves_to_another_chat_during_a_plain_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("stage0-plain");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "write",
            "write_file",
            json!({"path":"a.txt","content":"x"}),
        )]),
        Reply::final_text("done"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    let finished = super::delegation_tests::start(&rig, "root", &cwd).await;
    wait_event(&rig, "permission_requested").await;
    let alive = left_alone(&rig, "other", &cwd).await;
    println!("stage0 window left a plain turn, 31 s later the turn is alive: {alive}");
    // What the rail reads to show "Waiting for you" on a chat no window is on.
    let pending = |rig: &TestRig| {
        rig.services
            .tasks
            .limiter()
            .snapshot()
            .tasks
            .iter()
            .find(|t| t.session_id == "root")
            .and_then(|t| t.native.as_ref()?.pending_permission_count)
    };
    let waiting = pending(&rig);
    rig.services.native.stop("root");
    let _ = tokio::time::timeout(SLOW, finished).await;
    assert!(alive);
    assert_eq!(waiting, Some(1));
}
