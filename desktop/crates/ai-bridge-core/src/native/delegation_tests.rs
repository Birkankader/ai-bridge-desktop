//! Barrier-controlled gateway tests exercise actual concurrent HTTP requests and synthesis.
use super::*;
use crate::tasks::{TurnRequest, Work};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;
const WORKTREE_READY_TIMEOUT: Duration = Duration::from_secs(60);
static DELEGATION_FIXTURE_SLOTS: OnceLock<Arc<tokio::sync::Semaphore>> = OnceLock::new();
fn fixture_git() -> std::process::Command {
    let mut command = std::process::Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            command.env_remove(key);
        }
    }
    command.env("GIT_CONFIG_NOSYSTEM", "1").env(
        "GIT_CONFIG_GLOBAL",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
    );
    command
}
struct ConcurrentGateway {
    gateway: Gateway,
    max_children: Arc<AtomicUsize>,
    release: Arc<tokio::sync::Semaphore>,
    arrived: Arc<AtomicUsize>,
}
impl ConcurrentGateway {
    async fn new(barrier: bool) -> Self {
        Self::scenario(barrier, false).await
    }
    async fn scenario(barrier: bool, command: bool) -> Self {
        Self::scenario_with_hold(barrier, command, false).await
    }
    async fn scenario_with_hold(barrier: bool, command: bool, hold_beta: bool) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let endpoint = format!(
            "http://{}/exact/chat/completions",
            listener.local_addr().unwrap()
        );
        let requests = Arc::new(Mutex::new(vec![]));
        let seen = requests.clone();
        let active = Arc::new(AtomicUsize::new(0));
        let max = Arc::new(AtomicUsize::new(0));
        let maximum = max.clone();
        let arrived = Arc::new(AtomicUsize::new(0));
        let arrivals = arrived.clone();
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        let gate = release.clone();
        let task = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let (seen, active, max, gate, arrivals) = (
                    seen.clone(),
                    active.clone(),
                    maximum.clone(),
                    gate.clone(),
                    arrivals.clone(),
                );
                tokio::spawn(async move {
                    let (_, body) = request(&mut socket).await;
                    seen.lock().unwrap().push(body.clone());
                    let messages = body["messages"].as_array().unwrap();
                    let seed = messages.iter().find(|m| m["role"] == "user").unwrap()["content"]
                        .as_str()
                        .unwrap();
                    let child = seed.contains("independent child coding task");
                    let synthesis = messages.iter().any(|m| {
                        m["content"]
                            .as_str()
                            .is_some_and(|s| s.starts_with("Delegated results;"))
                    });
                    let has_tool = messages.iter().any(|m| m["role"] == "tool");
                    let reply = if child {
                        assert!(!body["tools"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|d| d["function"]["name"] == "delegate_task"));
                        if !has_tool {
                            let n = active.fetch_add(1, Ordering::SeqCst) + 1;
                            max.fetch_max(n, Ordering::SeqCst);
                            arrivals.fetch_add(1, Ordering::SeqCst);
                            if barrier || ((command || hold_beta) && !seed.contains("CHILD_ALPHA"))
                            {
                                let mut byte = [0];
                                tokio::select! {permit=gate.acquire()=>permit.unwrap().forget(),_=socket.read(&mut byte)=>{active.fetch_sub(1,Ordering::SeqCst);return;}}
                            }
                            active.fetch_sub(1, Ordering::SeqCst);
                            if seed.contains("CHILD_ALPHA") && command {
                                let (shell, command) = if cfg!(windows) {
                                    ("powershell","Set-Content -LiteralPath marker.txt started; [Console]::Write('signal'); Start-Sleep -Seconds 30")
                                } else {
                                    ("sh", "printf started > marker.txt; printf signal; sleep 30")
                                };
                                Reply::tools(vec![(
                                    "child-command",
                                    "run_command",
                                    json!({"shell":shell,"command":command}),
                                )])
                            } else if seed.contains("CHILD_ALPHA") {
                                Reply::tools(vec![(
                                    "child-write",
                                    "write_file",
                                    json!({"path":"alpha.txt","content":"child alpha bytes"}),
                                )])
                            } else {
                                Reply::tools(vec![("child-read", "list_files", json!({}))])
                            }
                        } else {
                            Reply::final_text(if seed.contains("CHILD_ALPHA") {
                                "ALPHA_RESULT"
                            } else {
                                "BETA_RESULT"
                            })
                        }
                    } else if synthesis {
                        assert!(messages
                            .iter()
                            .filter(|m| m["content"]
                                .as_str()
                                .is_some_and(|s| s.starts_with("Delegated results;")))
                            .all(|m| m["role"] == "assistant"));
                        let full = json!(messages).to_string();
                        assert!(
                            full.contains("ALPHA_RESULT")
                                && (full.contains("BETA_RESULT") || full.contains("cancelled"))
                        );
                        Reply::final_text("PARENT_SYNTHESIS")
                    } else if has_tool {
                        Reply::final_text("Intermediate parent answer")
                    } else {
                        Reply::tools(vec![
                            (
                                "launch-alpha",
                                "delegate_task",
                                json!({"title":"Alpha","prompt":"CHILD_ALPHA"}),
                            ),
                            (
                                "launch-beta",
                                "delegate_task",
                                json!({"title":"Beta","prompt":"CHILD_BETA","read_only":true}),
                            ),
                        ])
                    };
                    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.body.len(),reply.body).as_bytes()).await.unwrap();
                });
            }
        });
        Self {
            gateway: Gateway {
                endpoint,
                requests,
                task,
            },
            max_children: max,
            release,
            arrived,
        }
    }
}
pub(super) async fn start(
    rig: &TestRig,
    session: &str,
    cwd: &str,
) -> tokio::sync::oneshot::Receiver<Result<(), String>> {
    start_in_roots(rig, session, cwd, vec![cwd.into()]).await
}
/// The same turn in a chat over these workspace folders, each one a repository.
pub(super) async fn start_in_roots(
    rig: &TestRig,
    session: &str,
    cwd: &str,
    roots: Vec<std::path::PathBuf>,
) -> tokio::sync::oneshot::Receiver<Result<(), String>> {
    // Serializes only unrelated process-heavy test fixtures; each fixture still exercises
    // its own simultaneous children and their real limiter/effect behavior.
    let fixture_slot = DELEGATION_FIXTURE_SLOTS
        .get_or_init(|| Arc::new(tokio::sync::Semaphore::new(1)))
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    for root in &roots {
        if root.join(".git").exists() {
            continue;
        }
        let init = fixture_git()
            .args(["init", "--template="])
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            init.status.success(),
            "{}",
            String::from_utf8_lossy(&init.stderr)
        );
        let committed = fixture_git()
            .args([
                "-c",
                "user.name=Native Test",
                "-c",
                "user.email=native@test.invalid",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--allow-empty",
                "-m",
                "baseline",
            ])
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            committed.status.success(),
            "{}",
            String::from_utf8_lossy(&committed.stderr)
        );
    }
    run_in_roots(rig, session, cwd, roots, fixture_slot).await
}
/// The same turn in a folder that stays as it is, which is to say outside Git if it was.
async fn start_outside_git(
    rig: &TestRig,
    session: &str,
    cwd: &str,
) -> tokio::sync::oneshot::Receiver<Result<(), String>> {
    let fixture_slot = DELEGATION_FIXTURE_SLOTS
        .get_or_init(|| Arc::new(tokio::sync::Semaphore::new(1)))
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    run_in_roots(rig, session, cwd, vec![cwd.into()], fixture_slot).await
}
async fn run_in_roots(
    rig: &TestRig,
    session: &str,
    cwd: &str,
    roots: Vec<std::path::PathBuf>,
    fixture_slot: tokio::sync::OwnedSemaphorePermit,
) -> tokio::sync::oneshot::Receiver<Result<(), String>> {
    let native = rig.services.native.clone();
    let mut turn = turn(
        session,
        cwd,
        "Delegate two coding tasks and synthesize them",
    );
    turn.roots = roots;
    let (finished, result) = tokio::sync::oneshot::channel();
    let (identity, received) = tokio::sync::oneshot::channel::<String>();
    let task = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            session,
            cwd,
            Work::new(move |cancelled| async move {
                let _fixture_slot = fixture_slot;
                if cancelled() {
                    return Ok(false);
                }
                let id = received.await.unwrap();
                let output = native.execute(turn, &id).await;
                let _ = finished.send(output);
                Ok(true)
            }),
            |e| panic!("{e}"),
        ))
        .unwrap();
    let _ = identity.send(task.id);
    result
}
#[tokio::test]
async fn native_delegation_real_children_permission_results_and_synthesis_limit_one_and_three() {
    for limit in [1, 3] {
        let rig = TestRig::new();
        let cwd = rig.project_dir(&format!("delegation-real-{limit}"));
        let gateway = ConcurrentGateway::new(limit == 3).await;
        configure(&rig, &gateway.gateway, "root", &cwd);
        rig.services.tasks.limiter().set_limit(limit).unwrap();
        child_concurrency(&rig, limit);
        let finished = start(&rig, "root", &cwd).await;
        if limit == 3 {
            tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
                while gateway.arrived.load(Ordering::SeqCst) < 2 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(gateway.max_children.load(Ordering::SeqCst), 2);
            gateway.release.add_permits(2);
        }
        let permission = tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
            loop {
                if let Some(r) = events(&rig).into_iter().find(|r| {
                    r["event"]["type"] == "delegation_task_updated"
                        && r["event"]["task"]["pendingPermission"].is_object()
                }) {
                    break r;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let task = &permission["event"]["task"];
        let pending = &task["pendingPermission"];
        assert!(!std::path::Path::new(&cwd).join("alpha.txt").exists());
        let native = &rig.services.native;
        let answer = |child: &str| {
            native.answer_native_task(
                &cwd,
                "root",
                task["rootRunId"].as_str().unwrap(),
                task["taskId"].as_str().unwrap(),
                child,
                task["childRunId"].as_str().unwrap(),
                pending["requestId"].as_str().unwrap(),
                pending["toolCallId"].as_str().unwrap(),
                true,
                false,
                false,
                None,
            )
        };
        assert!(answer("foreign-child").is_err());
        answer(task["childSessionId"].as_str().unwrap()).unwrap();
        assert!(answer(task["childSessionId"].as_str().unwrap()).is_err());
        // The limit-one iteration still has to prepare, run and capture the second child here.
        tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(!std::path::Path::new(&cwd).join("alpha.txt").exists());
        let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
        assert_eq!(group["tasks"].as_array().unwrap().len(), 2);
        assert_eq!(group["status"], "completed");
        assert!(
            group["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .all(|t| t["status"] == "completed"),
            "{group}"
        );
        let records = native.store.read(&cwd, "root").unwrap();
        assert_eq!(
            records
                .iter()
                .filter(|r| r["event"]["type"] == "delegation_results")
                .count(),
            1
        );
        assert_eq!(
            records
                .iter()
                .filter(|r| r["event"]["type"] == "turn_ended")
                .count(),
            1
        );
        assert!(records
            .iter()
            .any(|r| r["event"]["text"] == "PARENT_SYNTHESIS"));
        let parent_has_change_notice = {
            let parent_requests = gateway.gateway.requests.lock().unwrap();
            parent_requests.last().unwrap()["messages"]
                .to_string()
                .contains("appliedToSource")
        };
        assert!(parent_has_change_notice);
        assert_eq!(native.store.list(&cwd).unwrap().len(), 1);
        let child = &group["tasks"][0];
        let alpha = group["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "Alpha")
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(
                std::path::Path::new(alpha["workspace"]["path"].as_str().unwrap())
                    .join("alpha.txt")
            )
            .unwrap(),
            "child alpha bytes"
        );
        assert_eq!(alpha["result"]["changes"]["state"], "ready");
        assert_eq!(alpha["result"]["changes"]["changedFiles"], 1);
        let detail = native
            .native_task(
                &cwd,
                "root",
                child["rootRunId"].as_str().unwrap(),
                child["taskId"].as_str().unwrap(),
                Some(0),
            )
            .unwrap();
        assert!(detail["engineEvents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["provider"]["raw"]["gateway_unknown"].is_object()));
        assert!(native
            .store
            .ensure_root(&cwd, child["childSessionId"].as_str().unwrap())
            .is_err());
        assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
        assert!(super::super::lock(&native.groups).is_empty());
        let reloaded = super::reload(&rig);
        assert_eq!(
            reloaded.native_tasks(&cwd, "root", None).unwrap()["group"]["tasks"],
            group["tasks"]
        );
        if limit == 3 {
            let alpha = group["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["title"] == "Alpha")
                .unwrap();
            let alpha_id = alpha["childSessionId"].as_str().unwrap();
            let roots = native
                .native_task_execution_roots(
                    &cwd,
                    "root",
                    alpha["rootRunId"].as_str().unwrap(),
                    alpha["taskId"].as_str().unwrap(),
                    alpha_id,
                )
                .unwrap();
            let before = native.store.read(&cwd, "root").unwrap();
            let cut = before.last().unwrap()["seq"].as_u64().unwrap();
            let source_before =
                super::super::compaction::context::source(&before, &Default::default(), cut);
            let preview = native
                .checkpoints
                .preview(
                    native,
                    &cwd,
                    alpha_id,
                    alpha["childRunId"].as_str().unwrap(),
                    &roots,
                )
                .unwrap();
            assert_eq!(preview["canRestore"], true);
            // A2: the root is busy with a turn of its own while the child is restored. The notice the
            // restore mirrors into the root goes through the root's one handle, the turn's next record
            // takes the next seq, and the root journal still opens.
            let running_root = native.store.shared(&cwd, "root").unwrap();
            native
                .checkpoints
                .restore(
                    native,
                    &cwd,
                    alpha_id,
                    preview["previewId"].as_str().unwrap(),
                    &roots,
                )
                .await
                .unwrap();
            native
                .emit(
                    &running_root,
                    "root-live-run",
                    json!({"type":"text_delta","text":"still working"}),
                    None,
                )
                .unwrap();
            drop(running_root);
            let after = native.store.read(&cwd, "root").unwrap();
            assert_eq!(
                super::super::compaction::context::source(&after, &Default::default(), cut),
                source_before
            );
            let notice = after
                .iter()
                .find(|r| r["event"]["type"] == "delegation_child_notice")
                .unwrap();
            let summary = super::super::compaction::context::Summary {
                id: Some("summary".into()),
                cut: notice["seq"].as_u64().unwrap(),
                text: "Lossy old summary".into(),
            };
            let projected =
                super::super::compaction::context::project(&after, &summary, summary.cut, None);
            assert!(projected
                .iter()
                .any(|m| m["content"] == notice["event"]["message"]));
            let beta = group["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["title"] == "Beta")
                .unwrap();
            let alpha_tree = std::path::PathBuf::from(alpha["workspace"]["path"].as_str().unwrap());
            let held_tree = alpha_tree.with_file_name("tree-held-for-history-test");
            std::fs::rename(&alpha_tree, &held_tree).unwrap();
            let missing_detail = native
                .native_task(
                    &cwd,
                    "root",
                    alpha["rootRunId"].as_str().unwrap(),
                    alpha["taskId"].as_str().unwrap(),
                    None,
                )
                .unwrap();
            assert_eq!(
                missing_detail["workspaceAvailability"]["worktreeAvailable"],
                false
            );
            assert_eq!(
                missing_detail["workspaceAvailability"]["savedChangesAvailable"],
                true
            );
            assert!(!missing_detail["engineEvents"]
                .as_array()
                .unwrap()
                .is_empty());
            assert!(native
                .checkpoints
                .get(native, &cwd, alpha_id, &[alpha_tree.clone()])
                .is_ok());
            assert!(native
                .native_task_execution_roots(
                    &cwd,
                    "root",
                    alpha["rootRunId"].as_str().unwrap(),
                    alpha["taskId"].as_str().unwrap(),
                    alpha_id
                )
                .is_err());
            std::fs::rename(&held_tree, &alpha_tree).unwrap();
            let beta_id = beta["childSessionId"].as_str().unwrap();
            let retained_tree =
                std::path::PathBuf::from(alpha["workspace"]["path"].as_str().unwrap());
            let retained_intent = native
                .native_task_worktree_intent(
                    &cwd,
                    "root",
                    alpha["rootRunId"].as_str().unwrap(),
                    alpha["taskId"].as_str().unwrap(),
                    alpha_id,
                )
                .unwrap()
                .unwrap();
            let beta_dir = native.store.directory(&cwd, beta_id).unwrap();
            let meta = beta_dir.join("metadata.json");
            let original = std::fs::read(&meta).unwrap();
            native.begin_native_delete(&cwd, "root").unwrap();
            assert!(native.store.ensure_root(&cwd, "root").is_err());
            let mut changed: Value = serde_json::from_slice(&original).unwrap();
            changed["delegation"]["rootRunId"] = json!("foreign-run");
            std::fs::write(&meta, changed.to_string()).unwrap();
            let roots = super::super::tools::paths::canonical_roots(&[cwd.clone().into()]).unwrap();
            let _guard = native.checkpoints.reserve_delete("root", &roots).unwrap();
            assert!(native.finish_native_delete(&cwd, "root").is_err());
            assert!(native
                .store
                .directory(&cwd, "root")
                .unwrap()
                .join("deletion.json")
                .exists());
            std::fs::write(&meta, original).unwrap();
            native.finish_native_delete(&cwd, "root").unwrap();
            assert!(!native.store.exists(&cwd, "root"));
            assert!(retained_tree.is_dir());
            assert_eq!(
                native.worktrees.changes_page(&retained_intent, 0).unwrap()["changes"]["state"],
                "ready"
            );
            assert!(group["tasks"].as_array().unwrap().iter().all(|t| !native
                .store
                .directory(&cwd, t["childSessionId"].as_str().unwrap())
                .unwrap()
                .exists()));
        }
    }
}
#[tokio::test]
async fn native_delegation_root_stop_joins_permission_and_queued_children_before_next_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-stop");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    child_concurrency(&rig, 1);
    let finished = start(&rig, "root", &cwd).await;
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if rig
                .services
                .native
                .native_tasks(&cwd, "root", None)
                .ok()
                .is_some_and(|s| {
                    s["group"]["tasks"].as_array().is_some_and(|tasks| {
                        tasks.iter().any(|t| t["status"] == "waiting_permission")
                    })
                })
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let snapshot = rig.services.tasks.limiter().snapshot();
    assert_eq!(
        snapshot
            .tasks
            .iter()
            .find(|t| t.session_id == "root")
            .unwrap()
            .slot_held,
        Some(false)
    );
    assert_eq!(snapshot.tasks.len(), 3);
    let (sent, next) = tokio::sync::oneshot::channel();
    let native = rig.services.native.clone();
    let next_cwd = cwd.clone();
    rig.services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "root",
            &cwd,
            Work::new(move |_| async move {
                let group = native.native_tasks(&next_cwd, "root", None).unwrap()["group"].clone();
                assert!(group["tasks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|t| super::super::delegation::terminal(t["status"].as_str().unwrap())));
                assert!(!native.active("root"));
                let _ = sent.send(());
                Ok(false)
            }),
            |e| panic!("{e}"),
        ))
        .unwrap();
    rig.services.native.stop("root");
    assert!(tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    tokio::time::timeout(Duration::from_secs(10), next)
        .await
        .unwrap()
        .unwrap();
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["status"], "cancelled");
    assert!(group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t.get("pendingPermission").is_none()));
    assert!(!std::path::Path::new(&cwd).join("alpha.txt").exists());
    assert_eq!(
        rig.services
            .native
            .store
            .read(&cwd, "root")
            .unwrap()
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended")
            .count(),
        1
    );
}
#[tokio::test]
async fn native_delegation_the_tree_outlives_every_view_and_stops_only_on_stop() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-views");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    rig.services.connections.add("second-view");
    rig.services
        .sessions
        .subscribe("second-view", "root", Some(&cwd));
    let finished = start(&rig, "root", &cwd).await;
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if events(&rig).iter().any(|r| {
                r["event"]["type"] == "delegation_task_updated"
                    && r["event"]["task"]["status"] == "waiting_permission"
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::pause();
    rig.services.sessions.unsubscribe("native-window");
    tokio::time::advance(Duration::from_secs(31)).await;
    assert!(rig.services.native.active("root"));
    // H2: the last view leaving used to cancel the tree after the grace period. A view only
    // watches, so the tree goes on for as long as nobody stops it.
    rig.services.sessions.unsubscribe("second-view");
    for _ in 0..4 {
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(31)).await;
    }
    tokio::time::resume();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(rig.services.native.active("root"));
    assert!(rig.services.sessions.get_session("root").is_some());
    rig.services.native.stop("root");
    assert!(tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(!rig.services.native.active("root"));
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
}
#[tokio::test]
async fn native_delegation_mcp_child_uses_exact_root_visible_approval_and_preserves_original() {
    use super::super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-mcp");
    let mcp = Mock::new("normal").await;
    let server = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch-mcp",
            "delegate_task",
            json!({"title":"MCP child","prompt":"Use the MCP tool"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![("child-mcp", &name, json!({"value":3}))]),
        Reply::final_text("MCP_CHILD_RESULT"),
        Reply::final_text("MCP_PARENT_SYNTHESIS"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let task = tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if let Some(r) = events(&rig).into_iter().find(|r| {
                r["event"]["type"] == "delegation_task_updated"
                    && r["event"]["task"]["pendingPermission"].is_object()
            }) {
                break r["event"]["task"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(mcp.calls(), 0);
    let p = &task["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            &cwd,
            "root",
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
            task["childSessionId"].as_str().unwrap(),
            task["childRunId"].as_str().unwrap(),
            p["requestId"].as_str().unwrap(),
            p["toolCallId"].as_str().unwrap(),
            true,
            false,
            false,
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(mcp.calls(), 1);
    assert!(gateway.requests.lock().unwrap().last().unwrap()["messages"]
        .to_string()
        .contains("MCP_CHILD_RESULT"));
    let child = rig
        .services
        .native
        .store
        .read(&cwd, task["childSessionId"].as_str().unwrap())
        .unwrap();
    assert!(child.iter().any(|r| r["event"]["type"] == "mcp_response"));
}
#[tokio::test]
async fn a_delegated_child_still_asks_and_neither_uses_nor_offers_a_grant_kept_for_every_chat() {
    use super::super::mcp::{
        model_name,
        tests::{create, enable, Mock},
    };
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-saved-grant");
    let mcp = Mock::new("normal").await;
    let server = create(&rig.services.native.mcp, &mcp.url);
    enable(&rig.services.native.mcp, &server);
    let name = model_name(server["id"].as_str().unwrap(), "external/mutate");
    let gateway = Gateway::new(vec![
        // A chat of its own keeps this exact tool for every chat.
        Reply::tools(vec![("saved-mcp", &name, json!({"value":3}))]),
        Reply::final_text("Kept"),
        // Then a root delegates a child that calls the same tool.
        Reply::tools(vec![(
            "launch-mcp",
            "delegate_task",
            json!({"title":"MCP child","prompt":"Use the MCP tool"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![("child-mcp", &name, json!({"value":3}))]),
        Reply::final_text("MCP_CHILD_RESULT"),
        Reply::final_text("MCP_PARENT_SYNTHESIS"),
    ])
    .await;
    configure(&rig, &gateway, "saver", &cwd);
    configure(&rig, &gateway, "root", &cwd);
    let native = rig.services.native.clone();
    focus(&rig, "saver", &cwd);
    let first = turn("saver", &cwd, "keep it");
    let running = tokio::spawn(async move { native.execute(first, "saver-run").await });
    let card = wait_card(&rig, "saved-mcp").await;
    answer_always(&rig.services.native, &card, true).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(rules_json(&rig)["grants"].as_array().unwrap().len(), 1);
    assert_eq!(mcp.calls(), 1);
    // The group's mode that saves on approval does not change what a child may do.
    rig.services
        .native
        .set_tool_approval_mode("mcp", "always")
        .await
        .unwrap();

    rig.services.tasks.limiter().set_limit(1).unwrap();
    focus(&rig, "root", &cwd);
    let finished = start(&rig, "root", &cwd).await;
    let task = pending_child(&rig).await;
    let card = &task["pendingPermission"]["preview"];
    // The saved grant did not cover the child, and the card offers nothing to keep.
    assert_eq!(mcp.calls(), 1);
    assert!(card.get("mayAllowEveryChat").is_none());
    assert_eq!(card["approvalMode"], json!("chat"));
    approve_child(&rig, &cwd, &task);
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(mcp.calls(), 2);
    assert_eq!(granted_scope(&rig, "child-mcp"), None);
    // Approving it saved nothing.
    assert_eq!(rules_json(&rig)["grants"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn native_delegation_panic_joins_queued_child_before_next_message() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-panic");
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "panic-launch",
        "delegate_task",
        json!({"title":"Queued child","prompt":"Inspect only"}),
    )])])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    rig.services
        .native
        .panic_after_delegation
        .store(true, Ordering::SeqCst);
    let finished = start(&rig, "root", &cwd).await;
    let native = rig.services.native.clone();
    let next_cwd = cwd.clone();
    let (done, next) = tokio::sync::oneshot::channel();
    rig.services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "root",
            &cwd,
            Work::new(move |_| async move {
                let group = native.native_tasks(&next_cwd, "root", None).unwrap()["group"].clone();
                assert!(group["tasks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|t| super::super::delegation::terminal(t["status"].as_str().unwrap())));
                assert!(!native.active("root"));
                let _ = done.send(());
                Ok(false)
            }),
            |e| panic!("{e}"),
        ))
        .unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    tokio::time::timeout(Duration::from_secs(10), next)
        .await
        .unwrap()
        .unwrap();
    let records = rig.services.native.store.read(&cwd, "root").unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_ended")
            .count(),
        1
    );
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
}
#[tokio::test]
async fn native_delegation_budget_is_reserved_before_actual_child_network_dispatch() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-budget");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "budget-launch",
            "delegate_task",
            json!({"title":"One request","prompt":"Read then continue","max_requests":1}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![("one-read", "list_files", json!({}))]),
        Reply::final_text("BUDGET_PARENT_SYNTHESIS"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, start(&rig, "root", &cwd).await)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["tasks"][0]["status"], "budget_exhausted");
    assert_eq!(group["consumed"]["childRequests"], 1);
    assert_eq!(group["tasks"][0]["consumed"]["toolCalls"], 1);
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
    assert!(gateway.requests.lock().unwrap().last().unwrap()["messages"]
        .to_string()
        .contains("budget_exhausted"));
}
#[tokio::test]
async fn native_delegation_child_deadline_includes_human_permission_wait() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-deadline");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "deadline-launch",
            "delegate_task",
            json!({"title":"Deadline child","prompt":"Propose a write","timeout_seconds":30}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![(
            "deadline-write",
            "write_file",
            json!({"path":"deadline.txt","content":"never approved"}),
        )]),
        Reply::final_text("Deadline parent synthesis"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        while !events(&rig).iter().any(|r| {
            r["event"]["type"] == "delegation_task_updated"
                && r["event"]["task"]["status"] == "waiting_permission"
        }) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["tasks"][0]["status"], "budget_exhausted");
    assert!(!std::path::Path::new(&cwd).join("deadline.txt").exists());
    assert_eq!(gateway.requests.lock().unwrap().len(), 4);
}
async fn pending_child(rig: &TestRig) -> Value {
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if let Some(r) = events(rig).into_iter().find(|r| {
                r["event"]["type"] == "delegation_task_updated"
                    && r["event"]["task"]["status"] == "waiting_permission"
            }) {
                return r["event"]["task"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}
fn approve_child(rig: &TestRig, cwd: &str, task: &Value) {
    let p = &task["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            cwd,
            "root",
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
            task["childSessionId"].as_str().unwrap(),
            task["childRunId"].as_str().unwrap(),
            p["requestId"].as_str().unwrap(),
            p["toolCallId"].as_str().unwrap(),
            true,
            false,
            false,
            None,
        )
        .unwrap();
}
#[tokio::test]
async fn native_delegation_selected_cancel_keeps_known_safe_sibling_and_parent_usable() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-selected-cancel");
    let gateway = ConcurrentGateway::new(true).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(3).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        while gateway.arrived.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    let beta = group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Beta")
        .unwrap();
    rig.services
        .native
        .cancel_native_task(
            &cwd,
            "root",
            beta["rootRunId"].as_str().unwrap(),
            beta["taskId"].as_str().unwrap(),
        )
        .unwrap();
    gateway.release.add_permits(2);
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["status"], "completed");
    assert!(group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["title"] == "Beta" && t["status"] == "cancelled"));
    assert_eq!(
        std::fs::read_to_string(
            std::path::Path::new(
                group["tasks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|t| t["title"] == "Alpha")
                    .unwrap()["workspace"]["path"]
                    .as_str()
                    .unwrap()
            )
            .join("alpha.txt")
        )
        .unwrap(),
        "child alpha bytes"
    );
    assert!(!std::path::Path::new(&cwd).join("alpha.txt").exists());
}
#[tokio::test]
async fn native_delegation_unknown_command_pins_both_histories_stops_sibling_and_synthesis() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-unknown-command");
    let gateway = ConcurrentGateway::scenario(false, true).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(3).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        while !std::path::Path::new(permission["workspace"]["path"].as_str().unwrap())
            .join("marker.txt")
            .exists()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    rig.services
        .native
        .cancel_native_task(
            &cwd,
            "root",
            permission["rootRunId"].as_str().unwrap(),
            permission["taskId"].as_str().unwrap(),
        )
        .unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    let records = rig.services.native.store.read(&cwd, "root").unwrap();
    assert!(records
        .iter()
        .any(|r| r["event"]["type"] == "delegation_uncertain"));
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    let child = group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Alpha")
        .unwrap();
    assert_eq!(child["status"], "uncertain");
    assert_eq!(child["result"]["inspectionRequired"], true);
    let events = rig
        .services
        .native
        .store
        .read(&cwd, child["childSessionId"].as_str().unwrap())
        .unwrap();
    assert!(events
        .iter()
        .any(|r| r["event"]["type"] == "delegation_effect_uncertain"));
    assert!(events.iter().any(|r| r["event"]["type"] == "tool_result"
        && r["event"]["content"]["termination"] == "cancelled"
        && r["event"]["outcome"] == "unknown"));
    assert!(!gateway
        .gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .any(|r| r["messages"].to_string().contains("Delegated results;")));
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
}
#[tokio::test]
async fn native_delegation_restart_copies_terminal_evidence_once_without_replaying_network() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-reconcile");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    finished.await.unwrap().unwrap();
    let root_dir = rig.services.native.store.directory(&cwd, "root").unwrap();
    let old = rig.services.native.store.read(&cwd, "root").unwrap();
    let mut kept = vec![];
    for record in old {
        let event = &record["event"];
        if matches!(
            event["type"].as_str(),
            Some("delegation_finished" | "delegation_results")
        ) || event["type"] == "delegation_task_updated"
            && super::super::delegation::terminal(event["task"]["status"].as_str().unwrap_or(""))
        {
            continue;
        }
        kept.push(record);
    }
    let bytes = kept.iter().map(|r| format!("{r}\n")).collect::<String>();
    std::fs::write(root_dir.join("journal.jsonl"), bytes).unwrap();
    let before = gateway.gateway.requests.lock().unwrap().len();
    let reloaded = reload(&rig);
    let snapshot = reloaded.native_tasks(&cwd, "root", None).unwrap();
    assert_eq!(snapshot["group"]["status"], "interrupted");
    assert!(snapshot["group"]["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["status"] == "completed" && t["result"]["receiptId"].is_string()));
    let head = reloaded.store.read(&cwd, "root").unwrap().len();
    reloaded.native_tasks(&cwd, "root", None).unwrap();
    assert_eq!(reloaded.store.read(&cwd, "root").unwrap().len(), head);
    assert_eq!(gateway.gateway.requests.lock().unwrap().len(), before);
    reloaded
        .execute(
            turn("root", &cwd, "Use the verified saved reports"),
            "recovery-explicit-one",
        )
        .await
        .unwrap();
    {
        let requests = gateway.gateway.requests.lock().unwrap();
        let messages = requests.last().unwrap()["messages"].as_array().unwrap();
        let recovered = messages
            .iter()
            .filter(|m| {
                m["content"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Recovered delegated results"))
            })
            .collect::<Vec<_>>();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0]["role"], "assistant");
        let text = recovered[0]["content"].as_str().unwrap();
        assert!(text.contains("ALPHA_RESULT") && text.contains("BETA_RESULT"));
    }
    reloaded
        .execute(
            turn("root", &cwd, "Continue explicitly again"),
            "recovery-explicit-two",
        )
        .await
        .unwrap();
    assert_eq!(
        reloaded
            .store
            .read(&cwd, "root")
            .unwrap()
            .iter()
            .filter(|r| r["event"]["type"] == "delegation_recovered_results")
            .count(),
        1
    );
}

/// D9: one result whose source could not be vouched for stopped every other result from coming back,
/// and the same notice was added at every turn.
#[tokio::test]
async fn one_result_that_cannot_be_vouched_for_leaves_the_others_and_is_said_once() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-recover-one-bad");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    finished.await.unwrap().unwrap();
    let root_dir = rig.services.native.store.directory(&cwd, "root").unwrap();
    let kept = rig
        .services
        .native
        .store
        .read(&cwd, "root")
        .unwrap()
        .into_iter()
        .filter(|record| {
            let event = &record["event"];
            !(matches!(
                event["type"].as_str(),
                Some("delegation_finished" | "delegation_results")
            ) || event["type"] == "delegation_task_updated"
                && super::super::delegation::terminal(
                    event["task"]["status"].as_str().unwrap_or(""),
                ))
        })
        .collect::<Vec<_>>();
    std::fs::write(
        root_dir.join("journal.jsonl"),
        kept.iter().map(|r| format!("{r}\n")).collect::<String>(),
    )
    .unwrap();
    let reloaded = reload(&rig);
    let snapshot = reloaded.native_tasks(&cwd, "root", None).unwrap();
    let tasks = snapshot["group"]["tasks"].as_array().unwrap().clone();
    let beta = tasks
        .iter()
        .find(|task| task.to_string().contains("BETA_RESULT"))
        .unwrap();
    // The beta child's saved history is no longer what its receipt names.
    let beta_journal = reloaded
        .store
        .directory(&cwd, beta["childSessionId"].as_str().unwrap())
        .unwrap()
        .join("journal.jsonl");
    let text = std::fs::read_to_string(&beta_journal).unwrap();
    let (first, rest) = text.split_once('\n').unwrap();
    let mut first: Value = serde_json::from_str(first).unwrap();
    first["edited"] = json!(true);
    std::fs::write(&beta_journal, format!("{first}\n{rest}")).unwrap();
    for (index, message) in ["Use the saved reports", "Again"].into_iter().enumerate() {
        reloaded
            .execute(
                turn("root", &cwd, message),
                &format!("recover-one-bad-{index}"),
            )
            .await
            .unwrap();
    }
    let records = reloaded.store.read(&cwd, "root").unwrap();
    let recovered = records
        .iter()
        .filter(|r| r["event"]["type"] == "delegation_recovered_results")
        .flat_map(|r| r["event"]["results"].as_array().unwrap().iter())
        .collect::<Vec<_>>();
    assert_eq!(recovered.len(), 1, "{recovered:?}");
    assert!(recovered[0].to_string().contains("ALPHA_RESULT"));
    let notices = records
        .iter()
        .filter(|r| {
            r["event"]["type"] == "hook_notice"
                && r["event"]["message"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("Results of an earlier delegated task"))
        })
        .count();
    assert_eq!(notices, 1);
}

// E4: what the user typed when declining a child's card never reached the child's model.
#[tokio::test]
async fn a_childs_declined_card_carries_what_the_user_said() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-decline-reason");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let task = pending_child(&rig).await;
    let p = &task["pendingPermission"];
    rig.services
        .native
        .answer_native_task(
            &cwd,
            "root",
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
            task["childSessionId"].as_str().unwrap(),
            task["childRunId"].as_str().unwrap(),
            p["requestId"].as_str().unwrap(),
            p["toolCallId"].as_str().unwrap(),
            false,
            false,
            false,
            Some("Use the staging folder".into()),
        )
        .unwrap();
    finished.await.unwrap().unwrap();
    let child = rig
        .services
        .native
        .store
        .read(&cwd, task["childSessionId"].as_str().unwrap())
        .unwrap();
    assert!(child.iter().any(|r| r["event"]["type"] == "tool_result"
        && r["event"]["content"]
            .to_string()
            .contains("declined this tool action and said: Use the staging folder")));
}

// A5: a crash while a result file was written left part of it, and at the next start the difference
// from the child's journal was an error that failed every later turn of the parent.
#[tokio::test]
async fn a_half_written_task_result_is_written_again_from_the_childs_journal() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-half-result");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    finished.await.unwrap().unwrap();
    let root_dir = rig.services.native.store.directory(&cwd, "root").unwrap();
    let kept = rig
        .services
        .native
        .store
        .read(&cwd, "root")
        .unwrap()
        .into_iter()
        .filter(|record| {
            let event = &record["event"];
            !(matches!(
                event["type"].as_str(),
                Some("delegation_finished" | "delegation_results")
            ) || event["type"] == "delegation_task_updated"
                && super::super::delegation::terminal(
                    event["task"]["status"].as_str().unwrap_or(""),
                ))
        })
        .map(|r| format!("{r}\n"))
        .collect::<String>();
    std::fs::write(root_dir.join("journal.jsonl"), kept).unwrap();
    let outputs = std::fs::read_dir(root_dir.join("output"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert!(!outputs.is_empty());
    for output in &outputs {
        std::fs::write(output, b"ALP").unwrap();
    }
    let reloaded = reload(&rig);
    let snapshot = reloaded.native_tasks(&cwd, "root", None).unwrap();
    let tasks = snapshot["group"]["tasks"].as_array().unwrap();
    assert!(tasks
        .iter()
        .all(|t| t["status"] == "completed" && t["result"]["inspectionRequired"] == true));
    let saved = outputs
        .iter()
        .map(|output| std::fs::read_to_string(output).unwrap())
        .collect::<String>();
    assert!(saved.contains("ALPHA_RESULT") && saved.contains("BETA_RESULT"));
    reloaded
        .execute(
            turn("root", &cwd, "Go on with the saved reports"),
            "after-half-result",
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn native_delegation_restart_before_capture_keeps_incomplete_results_out_of_synthesis() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-restart-before-capture");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    finished.await.unwrap().unwrap();
    let native = &rig.services.native;
    let tasks = native.native_tasks(&cwd, "root", None).unwrap()["group"]["tasks"]
        .as_array()
        .unwrap()
        .clone();
    // The read-only sibling has no worktree, so it has no capture to lose.
    let isolated = tasks
        .iter()
        .filter(|task| task["workspace"].is_object())
        .collect::<Vec<_>>();
    assert_eq!(isolated.len(), 1);
    for task in &isolated {
        let tree = std::path::PathBuf::from(task["workspace"]["path"].as_str().unwrap());
        std::fs::remove_file(tree.parent().unwrap().join("result.json")).unwrap();
    }
    let lost = isolated[0]["taskId"].clone();
    let root_dir = native.store.directory(&cwd, "root").unwrap();
    let records = native.store.read(&cwd, "root").unwrap();
    let kept = records
        .into_iter()
        .filter(|r| {
            let event = &r["event"];
            !(matches!(
                event["type"].as_str(),
                Some("delegation_finished" | "delegation_results" | "delegation_worktree_result")
            ) || event["type"] == "delegation_task_updated"
                && super::super::delegation::terminal(
                    event["task"]["status"].as_str().unwrap_or(""),
                ))
        })
        .collect::<Vec<_>>();
    std::fs::write(
        root_dir.join("journal.jsonl"),
        kept.iter().map(|r| format!("{r}\n")).collect::<String>(),
    )
    .unwrap();
    let request_count = gateway.gateway.requests.lock().unwrap().len();
    let reloaded = reload(&rig);
    let snapshot = reloaded.native_tasks(&cwd, "root", None).unwrap();
    for task in snapshot["group"]["tasks"].as_array().unwrap() {
        if task["taskId"] == lost {
            assert_eq!(task["status"], "interrupted", "{task}");
            assert_eq!(task["result"]["inspectionRequired"], true);
            assert_eq!(task["result"]["changes"]["state"], "incomplete");
        } else {
            assert_eq!(task["status"], "completed", "{task}");
            assert_eq!(task["result"]["inspectionRequired"], false);
        }
    }
    let journal = Mutex::new(reloaded.store.open(&cwd, "root").unwrap());
    reloaded
        .recover_native_results(&cwd, "root", "new-run", &journal)
        .unwrap();
    assert!(!reloaded
        .store
        .read(&cwd, "root")
        .unwrap()
        .iter()
        .filter(|r| r["event"]["type"] == "delegation_recovered_results")
        .flat_map(|r| r["event"]["results"].as_array().unwrap().iter())
        .any(|task| task["taskId"] == lost));
    assert_eq!(
        gateway.gateway.requests.lock().unwrap().len(),
        request_count
    );
}

#[tokio::test]
async fn native_delegation_capture_failure_stops_parent_synthesis_and_siblings() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-capture-fail-closed");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let native = rig.services.native.clone();
    let ownership_checked = Arc::new(AtomicBool::new(false));
    let hook_checked = ownership_checked.clone();
    *super::super::lock(&rig.services.native.before_child_capture) = Some(Box::new(
        move |intent| {
            assert!(native.tasks.limiter().snapshot().tasks.iter().any(|task| {
                task.native
                    .as_ref()
                    .and_then(|relationship| relationship.native_task_id.as_deref())
                    == Some(intent.worktree_id.as_str())
                    && task.slot_held == Some(true)
            }));
            assert_eq!(
            native
                .checkpoints
                .reserve_delete("capture-restore-probe", &[intent.tree()])
                .err()
                .as_deref(),
            Some("A native turn or file restore is running in this conversation or overlapping workspace.")
        );
            hook_checked.store(true, Ordering::SeqCst);
            let baseline = intent.tree().parent().unwrap().join("baseline.json");
            use std::io::Write;
            std::fs::OpenOptions::new()
                .append(true)
                .open(baseline)
                .unwrap()
                .write_all(b" ")
                .unwrap();
        },
    ));
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    assert!(tokio::time::timeout(Duration::from_secs(30), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(ownership_checked.load(Ordering::SeqCst));
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert!(group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["result"]["changes"]["state"] == "incomplete"
            && t["result"]["inspectionRequired"] == true));
    assert!(!rig
        .services
        .native
        .store
        .read(&cwd, "root")
        .unwrap()
        .iter()
        .any(|r| r["event"]["text"] == "PARENT_SYNTHESIS"));
    assert!(!gateway
        .gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .any(|request| request["messages"]
            .to_string()
            .contains("Delegated results;")));
}

#[tokio::test]
async fn native_delegation_capture_panic_still_joins_and_releases_child_capacity() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-capture-panic");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    *super::super::lock(&rig.services.native.before_child_capture) =
        Some(Box::new(|_| panic!("injected child capture panic")));
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    assert!(tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert!(group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|task| super::super::delegation::terminal(task["status"].as_str().unwrap())));
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
}
#[tokio::test]
async fn native_delegation_stop_between_acceptance_and_enqueue_does_not_wait_for_capacity() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-admission-stop");
    let gateway = Gateway::new(vec![Reply::tools(vec![(
        "cancel-window",
        "delegate_task",
        json!({"title":"Never dispatched","prompt":"Inspect"}),
    )])])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(2).unwrap();
    let unrelated = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "unrelated",
            &cwd,
            Work::new(|_| async { Ok(true) }),
            |e| panic!("{e}"),
        ))
        .unwrap();
    let native = rig.services.native.clone();
    *super::super::lock(&rig.services.native.before_child_enqueue) = Some(Box::new(move || {
        assert!(native.stop("root"));
    }));
    let finished = start(&rig, "root", &cwd).await;
    assert!(tokio::time::timeout(Duration::from_secs(5), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["tasks"][0]["status"], "cancelled");
    assert_eq!(group["tasks"][0]["consumed"]["requests"], 0);
    assert_eq!(gateway.requests.lock().unwrap().len(), 1);
    assert!(rig.services.tasks.limiter().get(&unrelated.id).is_some());
    rig.services.tasks.limiter().release(
        "unrelated",
        crate::tasks::Outcome::Completed,
        Some(&unrelated.id),
    );
}
#[tokio::test]
async fn native_delegation_postspawn_capture_failure_keeps_the_child_and_the_root_turn() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-capture-failure");
    let gateway = ConcurrentGateway::scenario(false, true).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(3).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    let output = rig
        .services
        .native
        .store
        .directory(&cwd, permission["childSessionId"].as_str().unwrap())
        .unwrap()
        .join("output");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join(".fail-command-capture"), "").unwrap();
    approve_child(&rig, &cwd, &permission);
    // The other child waits at the gateway; the failure no longer stops it.
    gateway.release.add_permits(1);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        std::path::Path::new(permission["workspace"]["path"].as_str().unwrap())
            .join("marker.txt")
            .exists()
    );
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    let task = group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Alpha")
        .unwrap();
    assert_ne!(task["status"], "uncertain");
    let child = rig
        .services
        .native
        .store
        .read(&cwd, permission["childSessionId"].as_str().unwrap())
        .unwrap();
    let result = child
        .iter()
        .find(|r| {
            r["event"]["type"] == "tool_result" && r["event"]["toolCallId"] == "child-command"
        })
        .unwrap();
    assert_eq!(result["event"]["content"]["outputIncomplete"], true);
    assert_eq!(result["event"]["content"]["inspectionRequired"], true);
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
}
#[tokio::test]
async fn native_delegation_predispatch_command_error_stays_known_and_can_synthesize() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-known-command-error");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "known-launch",
            "delegate_task",
            json!({"title":"Known error","prompt":"Try command"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![(
            "invalid-shell",
            "run_command",
            json!({"command":"echo never","shell":"not-a-supported-shell"}),
        )]),
        Reply::final_text("Observed known validation error"),
        Reply::final_text("Known parent synthesis"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    start(&rig, "root", &cwd).await.await.unwrap().unwrap();
    assert!(!rig
        .services
        .native
        .store
        .read(&cwd, "root")
        .unwrap()
        .iter()
        .any(|r| r["event"]["type"] == "delegation_uncertain"));
    assert_eq!(gateway.requests.lock().unwrap().len(), 5);
}
#[tokio::test]
async fn native_delegation_outcome_write_failure_latches_before_slow_cleanup() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-outcome-write-failure");
    let gateway = ConcurrentGateway::scenario_with_hold(false, false, true).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(3).unwrap();
    let mut finished = start(&rig, "root", &cwd).await;
    let permission = pending_child(&rig).await;
    let child = permission["childSessionId"].as_str().unwrap();
    let dir = rig.services.native.store.directory(&cwd, child).unwrap();
    std::fs::write(dir.join(".fail-event-checkpoint_recorded"), "").unwrap();
    let (entered, blocked) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    super::super::lock(&rig.services.native.before_native_cleanup)
        .insert(child.into(), (entered, wait));
    approve_child(&rig, &cwd, &permission);
    tokio::time::timeout(Duration::from_secs(10), blocked)
        .await
        .unwrap()
        .unwrap();
    assert!(rig.services.native.active("root"));
    assert!(finished.try_recv().is_err());
    assert!(rig
        .services
        .native
        .store
        .read(&cwd, "root")
        .unwrap()
        .iter()
        .any(|r| r["event"]["type"] == "delegation_uncertain"));
    let synthesis_started = || {
        gateway
            .gateway
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r["messages"].to_string().contains("Delegated results;"))
    };
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!synthesis_started());
    let _ = release.send(());
    assert!(tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert!(group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["title"] == "Alpha" && t["status"] == "uncertain"));
}
#[tokio::test]
async fn native_delegation_resuming_parent_terminates_before_unrelated_capacity_releases() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-cancel-resume");
    let gateway = ConcurrentGateway::new(true).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    child_concurrency(&rig, 1);
    let finished = start(&rig, "root", &cwd).await;
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        while gateway.arrived.load(Ordering::SeqCst) < 1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    gateway.release.add_permits(1);
    let permission = pending_child(&rig).await;
    approve_child(&rig, &cwd, &permission);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        while gateway.arrived.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let unrelated = rig
        .services
        .tasks
        .limiter()
        .enqueue(TurnRequest::new(
            "unrelated",
            &cwd,
            Work::new(|_| async { Ok(true) }),
            |e| panic!("{e}"),
        ))
        .unwrap();
    gateway.release.add_permits(1);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        while !rig
            .services
            .tasks
            .limiter()
            .snapshot()
            .tasks
            .iter()
            .any(|t| t.session_id == "root" && t.state == crate::tasks::RuntimeTaskState::Resuming)
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let handle = rig.services.sessions.get_process("root").unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle.terminate())
        .await
        .unwrap();
    assert!(finished.await.unwrap().is_err());
    assert!(rig.services.tasks.limiter().get(&unrelated.id).is_some());
    rig.services.tasks.limiter().release(
        "unrelated",
        crate::tasks::Outcome::Completed,
        Some(&unrelated.id),
    );
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_delegation_stale_get_cannot_reconcile_a_new_live_root_journal_owner() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-get-activation-race");
    let first = Gateway::new(vec![
        Reply::tools(vec![(
            "first-launch",
            "delegate_task",
            json!({"title":"First","prompt":"Read only","read_only":true}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::final_text("First child report"),
        Reply::final_text("First synthesis"),
    ])
    .await;
    configure(&rig, &first, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    start(&rig, "root", &cwd).await.await.unwrap().unwrap();
    let second = Gateway::new(vec![
        Reply::tools(vec![(
            "second-launch",
            "delegate_task",
            json!({"title":"Live second child","prompt":"Propose write"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![(
            "second-write",
            "write_file",
            json!({"path":"never.txt","content":"not approved"}),
        )]),
    ])
    .await;
    rig.services
        .native
        .config
        .update(
            &json!({"endpoint":second.endpoint,"model":"fixture","apiKey":"mock-native-secret","embeddingModel":null}),
        )
        .unwrap();
    let (checked, observed) = tokio::sync::oneshot::channel();
    let (resume, blocked) = std::sync::mpsc::channel();
    *super::super::lock(&rig.services.native.before_reconcile_lock) = Some(Box::new(move || {
        let _ = checked.send(());
        blocked.recv().unwrap();
    }));
    let native = rig.services.native.clone();
    let getter_cwd = cwd.clone();
    let getter =
        tokio::task::spawn_blocking(move || native.native_tasks(&getter_cwd, "root", None));
    observed.await.unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let task = pending_child(&rig).await;
    assert_eq!(task["title"], "Live second child");
    tokio::time::sleep(Duration::from_millis(20)).await;
    let before = rig.services.native.store.read(&cwd, "root").unwrap();
    resume.send(()).unwrap();
    let snapshot = getter.await.unwrap().unwrap();
    assert_eq!(
        snapshot["group"]["tasks"][0]["status"],
        "waiting_permission"
    );
    assert_eq!(
        rig.services.native.store.read(&cwd, "root").unwrap(),
        before
    );
    rig.services.native.stop("root");
    assert!(finished.await.unwrap().is_err());
}
#[tokio::test]
async fn native_delegation_large_usage_stays_incomplete_without_panicking_cleanup() {
    let large = super::super::delegation::MAX_SAFE_USAGE;
    let tool = Reply::tools(vec![("large-read", "list_files", json!({}))]);
    let mut first = tool
        .body
        .strip_suffix("data: [DONE]\r\n\r\n")
        .unwrap()
        .to_owned();
    first += &format!(
        "data: {}\r\n\r\ndata: [DONE]\r\n\r\n",
        json!({"choices":[],"usage":{"prompt_tokens":large,"completion_tokens":large}})
    );
    let child_final = Reply::frames(vec![
        json!({"choices":[{"index":0,"delta":{"content":"Large child report"},"finish_reason":"stop"}]}),
        json!({"choices":[],"usage":{"prompt_tokens":large,"completion_tokens":large}}),
    ]);
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-large-usage");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "large-launch",
            "delegate_task",
            json!({"title":"Large usage","prompt":"Read"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply {
            body: first,
            hold: false,
            status: 200,
            content_type: "text/event-stream",
        },
        child_final,
        Reply::final_text("Large usage synthesis"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, start(&rig, "root", &cwd).await)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["childUsage"]["knownPromptTokens"], large);
    assert_eq!(group["childUsage"]["unknownPromptRequests"], 1);
    assert_eq!(group["totalUsage"]["unknownPromptRequests"], 3);
    assert_eq!(group["status"], "completed");
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
}
#[tokio::test]
async fn native_delegation_invalid_controls_do_not_start_a_lifecycle_or_consume_first_deadline() {
    for valid_launch in [false, true] {
        let rig = TestRig::new();
        let cwd = rig.project_dir(&format!("delegation-invalid-first-{valid_launch}"));
        let bad = Reply::tools(vec![
            (
                "no-wait-group",
                "wait_for_tasks",
                json!({"task_ids":["foreign"]}),
            ),
            (
                "no-cancel-group",
                "cancel_task",
                json!({"task_id":"foreign"}),
            ),
            (
                "bad-first-launch",
                "delegate_task",
                json!({"title":"","prompt":"invalid"}),
            ),
        ]);
        let replies = if valid_launch {
            vec![
                bad,
                Reply::tools(vec![(
                    "valid-first-launch",
                    "delegate_task",
                    json!({"title":"Fresh task","prompt":"Read only","read_only":true}),
                )]),
                Reply::final_text("Intermediate"),
                Reply::final_text("Fresh report"),
                Reply::final_text("Fresh synthesis"),
            ]
        } else {
            vec![bad, Reply::final_text("No tasks accepted")]
        };
        let gateway =
            Gateway::new_with_delay(replies, valid_launch.then_some((1, Duration::from_secs(2))))
                .await;
        configure(&rig, &gateway, "root", &cwd);
        rig.services.tasks.limiter().set_limit(1).unwrap();
        tokio::time::timeout(WORKTREE_READY_TIMEOUT, start(&rig, "root", &cwd).await)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let records = rig.services.native.store.read(&cwd, "root").unwrap();
        assert_eq!(
            records
                .iter()
                .filter(|r| r["event"]["type"] == "tool_result" && r["event"]["isError"] == true)
                .count(),
            3
        );
        if valid_launch {
            let started = records
                .iter()
                .find(|r| r["event"]["type"] == "delegation_started")
                .unwrap();
            let accepted = records
                .iter()
                .find(|r| r["event"]["type"] == "delegation_task_accepted")
                .unwrap();
            // Neither has a time limit unless the parent asked for one.
            assert!(started["event"]["group"]["deadlineAt"].is_null());
            assert!(accepted["event"]["task"]["deadlineAt"].is_null());
            assert_eq!(
                records
                    .iter()
                    .filter(|r| r["event"]["type"] == "delegation_started")
                    .count(),
                1
            );
        } else {
            assert!(!records.iter().any(|r| r["event"]["type"]
                .as_str()
                .is_some_and(|name| name.starts_with("delegation_"))));
            assert_eq!(
                rig.services
                    .native
                    .native_tasks(&cwd, "root", None)
                    .unwrap()["group"],
                Value::Null
            );
        }
    }
}

/// How many children of a run work at once, merged into the settings file `configure` wrote.
pub(super) fn child_concurrency(rig: &TestRig, value: u32) {
    let file = rig.paths.data_dir().join("settings.js");
    let mut settings = std::fs::read_to_string(&file)
        .ok()
        .and_then(|source| crate::settings::app::parse_settings_source(&source).ok())
        .unwrap_or_default();
    settings.insert(
        crate::native::delegation::concurrency::SETTING.into(),
        json!(value),
    );
    std::fs::write(
        &file,
        format!("export default {};", Value::Object(settings)),
    )
    .unwrap();
}

/// Write the global hooks file and grant it, as the user's Enable click does.
fn install_hooks(rig: &TestRig, document: Value) {
    let dir = rig.paths.data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("native-hooks.json"), document.to_string()).unwrap();
    rig.services.native.hooks.enable_as_shown().unwrap();
}

/// A command that exits 2 with `reason` on stderr, in the platform's default shell.
fn blocking(reason: &str) -> String {
    if cfg!(windows) {
        format!("[Console]::Error.WriteLine('{reason}'); exit 2")
    } else {
        format!("printf '%s\\n' '{reason}' >&2; exit 2")
    }
}

fn quiet() -> &'static str {
    "exit 0"
}

/// One delegated child with one scripted tool call, then the parent's synthesis.
async fn child_turn(rig: &TestRig, cwd: &str, name: &str, label: &str) -> Value {
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch-alpha",
            "delegate_task",
            json!({"title":"Alpha","prompt":"CHILD_ALPHA"}),
        )]),
        Reply::final_text("Intermediate parent answer"),
        Reply::tools(vec![("child-call", name, json!({"path":"."}))]),
        Reply::final_text("CHILD_RESULT"),
        Reply::final_text("PARENT_SYNTHESIS"),
    ])
    .await;
    configure(rig, &gateway, "root", cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(rig, "root", cwd).await;
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap_or_else(|_| panic!("{label}: the delegated turn did not finish"))
        .unwrap()
        .unwrap();
    rig.services.native.native_tasks(cwd, "root", None).unwrap()["group"].clone()
}

#[tokio::test]
async fn a_childs_tool_call_fires_pre_and_post_hooks() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-hooks-post");
    install_hooks(
        &rig,
        json!({"hooks":{
            "PreToolUse":[{"matcher":"list_files","hooks":[{"type":"command","command":quiet()}]}],
            "PostToolUse":[{"matcher":"list_files","hooks":[{"type":"command","command":quiet()}]}]
        }}),
    );
    let group = child_turn(&rig, &cwd, "list_files", "post").await;
    let child = &group["tasks"][0];
    assert_eq!(child["status"], "completed", "{group}");
    let child_id = child["childSessionId"].as_str().unwrap();
    let records = rig.services.native.store.read(&cwd, child_id).unwrap();
    // The child's own journal carries the guard rows: delegating cannot skip them.
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "hook_run" && r["event"]["hookEvent"] == "PreToolUse")
            .count(),
        1,
        "{records:?}"
    );
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "hook_run" && r["event"]["hookEvent"] == "PostToolUse")
            .count(),
        1,
        "{records:?}"
    );
    // The root's start and prompt hooks are not the child's.
    assert!(!records.iter().any(|r| {
        r["event"]["type"] == "hook_run"
            && matches!(
                r["event"]["hookEvent"].as_str(),
                Some("SessionStart" | "UserPromptSubmit" | "Stop")
            )
    }));
}

/// A delegated task's turn ends with `SubagentStop` in the child's own journal, never `Stop`; the
/// root's turn ends with `Stop` and never `SubagentStop`.
#[tokio::test]
async fn a_childs_turn_ends_with_subagent_stop_and_the_roots_with_stop() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-hooks-subagent-stop");
    install_hooks(
        &rig,
        json!({"hooks":{
            "Stop":[{"hooks":[{"type":"command","command":quiet()}]}],
            "SubagentStop":[{"hooks":[{"type":"command","command":quiet()}]}]
        }}),
    );
    let group = child_turn(&rig, &cwd, "list_files", "subagent-stop").await;
    let child = &group["tasks"][0];
    assert_eq!(child["status"], "completed", "{group}");
    let child_id = child["childSessionId"].as_str().unwrap();
    let count = |records: &[Value], event: &str| {
        records
            .iter()
            .filter(|r| r["event"]["type"] == "hook_run" && r["event"]["hookEvent"] == event)
            .count()
    };
    let child_records = rig.services.native.store.read(&cwd, child_id).unwrap();
    assert_eq!(
        count(&child_records, "SubagentStop"),
        1,
        "{child_records:?}"
    );
    assert_eq!(count(&child_records, "Stop"), 0, "{child_records:?}");
    let root_records = rig.services.native.store.read(&cwd, "root").unwrap();
    assert_eq!(count(&root_records, "Stop"), 1, "{root_records:?}");
    assert_eq!(count(&root_records, "SubagentStop"), 0, "{root_records:?}");
}

#[tokio::test]
async fn a_childs_pre_deny_stops_the_childs_tool() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-hooks-deny");
    install_hooks(
        &rig,
        json!({"hooks":{"PreToolUse":[{"matcher":"list_files","hooks":[{"type":"command","command":blocking("children may not list")}]}]}}),
    );
    let group = child_turn(&rig, &cwd, "list_files", "deny").await;
    let child = &group["tasks"][0];
    let child_id = child["childSessionId"].as_str().unwrap();
    let records = rig.services.native.store.read(&cwd, child_id).unwrap();
    let result = records
        .iter()
        .find(|r| r["event"]["type"] == "tool_result")
        .expect("the refused call still answers the child model");
    assert_eq!(result["event"]["outcome"], "not_started");
    assert_eq!(result["event"]["isError"], true);
    assert!(result["event"]["content"]["error"]
        .as_str()
        .unwrap()
        .contains("children may not list"));
    // The tool never ran, so no `PostToolUse` hook saw it.
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "hook_run" && r["event"]["hookEvent"] == "PostToolUse"));
}

fn child_seed(request: &Value) -> bool {
    json!(request["messages"])
        .to_string()
        .contains("independent child coding task")
}
fn tool_names(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect()
}
fn results_by_call(records: &[Value]) -> HashMap<String, Value> {
    records
        .iter()
        .filter(|r| r["event"]["type"] == "tool_result")
        .map(|r| {
            (
                r["event"]["toolCallId"].as_str().unwrap().to_owned(),
                r["event"].clone(),
            )
        })
        .collect()
}
async fn finished_turn(rig: &TestRig, cwd: &str, outside_git: bool) {
    let finished = if outside_git {
        start_outside_git(rig, "root", cwd).await
    } else {
        start(rig, "root", cwd).await
    };
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}
fn use_gateway(rig: &TestRig, gateway: &Gateway) {
    rig.services
        .native
        .config
        .update(
            &json!({"endpoint":gateway.endpoint,"model":"fixture","apiKey":"mock-native-secret","embeddingModel":null}),
        )
        .unwrap();
}

/// The promise behind running without a copy of the project: nothing a read-only child can reach
/// writes, starts a process or calls out. Each is both left out of its catalogue and refused when
/// the model calls it anyway.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_only_child_reads_the_parents_folder_outside_git_and_cannot_change_it() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-read-only-outside-git");
    assert!(!Path::new(&cwd).join(".git").exists());
    let notes = Path::new(&cwd).join("notes.txt");
    std::fs::write(&notes, "KEPT_BYTES").unwrap();
    let marker = Path::new(&cwd).join("marker.txt");
    let (shell, command) = if cfg!(windows) {
        ("powershell", "Set-Content -LiteralPath marker.txt started")
    } else {
        ("sh", "printf started > marker.txt")
    };
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Reader","prompt":"Read the notes","read_only":true}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![
            (
                "write",
                "write_file",
                json!({"path":"notes.txt","content":"CHANGED"}),
            ),
            (
                "edit",
                "edit_file",
                json!({"path":"notes.txt","old_string":"KEPT","new_string":"LOST"}),
            ),
            (
                "command",
                "run_command",
                json!({"shell":shell,"command":command}),
            ),
            (
                "process",
                "start_process",
                json!({"shell":shell,"command":command}),
            ),
            (
                "nested",
                "delegate_task",
                json!({"title":"Nested","prompt":"No"}),
            ),
            ("read", "read_file", json!({"path":"notes.txt"})),
        ]),
        Reply::final_text("READ_REPORT"),
        Reply::final_text("Synthesis"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    finished_turn(&rig, &cwd, true).await;

    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    let task = &group["tasks"][0];
    assert_eq!(task["status"], "completed", "{group}");
    assert_eq!(task["readOnly"], true);
    assert!(task["workspace"].is_null(), "{task}");
    assert_eq!(task["result"]["text"], "READ_REPORT");
    assert_eq!(task["result"]["changes"]["state"], "unavailable");
    assert_eq!(task["result"]["inspectionRequired"], false);

    let requests = gateway.requests.lock().unwrap().clone();
    let child_request = requests.iter().find(|r| child_seed(r)).unwrap();
    let names = tool_names(child_request);
    assert!(names.iter().any(|name| name == "read_file"), "{names:?}");
    for absent in [
        "write_file",
        "edit_file",
        "apply_patch",
        "run_command",
        "start_process",
        "stop_process",
        "delegate_task",
        "follow_up_task",
    ] {
        assert!(
            !names.iter().any(|name| name == absent),
            "{absent}: {names:?}"
        );
    }
    assert!(
        !names.iter().any(|name| name.starts_with("mcp_")),
        "{names:?}"
    );

    let child = task["childSessionId"].as_str().unwrap();
    let records = rig.services.native.store.read(&cwd, child).unwrap();
    let results = results_by_call(&records);
    for refused in ["write", "edit", "command", "process", "nested"] {
        assert_eq!(
            results[refused]["isError"], true,
            "{refused}: {:?}",
            results[refused]
        );
    }
    assert_ne!(results["read"]["isError"], true, "{:?}", results["read"]);
    assert!(results["read"]["content"]
        .to_string()
        .contains("KEPT_BYTES"));
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "KEPT_BYTES");
    assert!(!marker.exists());

    // Nothing was prepared, and the task's records hold up without a worktree.
    let root_records = rig.services.native.store.read(&cwd, "root").unwrap();
    crate::native::delegation::validate(&root_records).unwrap();
    assert!(!root_records
        .iter()
        .chain(records.iter())
        .any(|r| r["event"]["type"] == "delegation_worktree_prepared"));
    let (run, id) = (
        task["rootRunId"].as_str().unwrap(),
        task["taskId"].as_str().unwrap(),
    );
    let native = &rig.services.native;
    assert!(native
        .native_task_worktree_intent(&cwd, "root", run, id, child)
        .unwrap()
        .is_none());
    assert_eq!(
        native
            .native_task_execution_roots(&cwd, "root", run, id, child)
            .unwrap(),
        vec![std::path::PathBuf::from(&cwd)]
    );
    let refused = native
        .prepare_task_apply(&cwd, "root", id, &[std::path::PathBuf::from(&cwd)])
        .err()
        .unwrap();
    assert!(refused.contains("follow_up_task"), "{refused}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_follow_up_goes_on_with_a_finished_childs_conversation() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-follow-up-read-only");
    let first = Gateway::new(vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Reader","prompt":"FIRST_MESSAGE","read_only":true}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::final_text("FIRST_REPORT"),
        Reply::final_text("Synthesis"),
    ])
    .await;
    configure(&rig, &first, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    finished_turn(&rig, &cwd, true).await;
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    let earlier = group["tasks"][0].clone();
    let earlier_id = earlier["taskId"].as_str().unwrap().to_owned();
    let child = earlier["childSessionId"].as_str().unwrap().to_owned();

    let second = Gateway::new(vec![
        Reply::tools(vec![(
            "stranger",
            "follow_up_task",
            json!({"task_id":"no-such-task","prompt":"Anyone there?"}),
        )]),
        Reply::tools(vec![(
            "follow",
            "follow_up_task",
            json!({"task_id":earlier_id,"prompt":"SECOND_MESSAGE"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::final_text("SECOND_REPORT"),
        Reply::final_text("Synthesis"),
    ])
    .await;
    use_gateway(&rig, &second);
    finished_turn(&rig, &cwd, true).await;

    let requests = second.requests.lock().unwrap().clone();
    let asked = requests.iter().find(|r| child_seed(r)).unwrap();
    let conversation = json!(asked["messages"]).to_string();
    for said in ["FIRST_MESSAGE", "FIRST_REPORT", "SECOND_MESSAGE"] {
        assert!(conversation.contains(said), "{said}: {conversation}");
    }

    let native = &rig.services.native;
    let root_records = native.store.read(&cwd, "root").unwrap();
    crate::native::delegation::validate(&root_records).unwrap();
    let results = results_by_call(&root_records);
    assert_eq!(results["stranger"]["isError"], true);
    let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    let task = &group["tasks"][0];
    assert_eq!(task["childSessionId"], child.as_str(), "{group}");
    assert_ne!(task["taskId"], earlier_id.as_str());
    assert_eq!(task["continuedFrom"], earlier_id.as_str());
    assert_eq!(task["title"], "Reader");
    assert_eq!(task["readOnly"], true);
    assert!(task["workspace"].is_null());
    assert_eq!(task["status"], "completed");
    // The result is this message's answer, not the conversation's first.
    assert_eq!(task["result"]["text"], "SECOND_REPORT");

    // One journal, two turns; each task still proves its own ownership.
    let records = native.store.read(&cwd, &child).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "turn_started")
            .count(),
        2
    );
    let id = task["taskId"].as_str().unwrap();
    native
        .verify_native_task(
            &cwd,
            "root",
            earlier["rootRunId"].as_str().unwrap(),
            &earlier_id,
            &child,
        )
        .unwrap();
    native
        .verify_native_task(
            &cwd,
            "root",
            task["rootRunId"].as_str().unwrap(),
            id,
            &child,
        )
        .unwrap();

    // Still one child in the rail, which started when it first started.
    let rows = native.child_sessions(&cwd, "root").unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["taskId"], id);
    assert_eq!(rows[0]["createdAt"], earlier["createdAt"]);
    let parent = native.session_parent(&cwd, &child).unwrap().unwrap();
    assert_eq!(parent["taskId"], id);

    // A later message may name any task of the child; a chat's delete takes the child once.
    let (_, latest) = native.latest_child_task(&cwd, "root", &earlier_id).unwrap();
    assert_eq!(latest["taskId"], id);
    native.begin_native_delete(&cwd, "root").unwrap();
    native.finish_native_delete(&cwd, "root").unwrap();
    assert!(!native.store.exists(&cwd, &child));
}

async fn wait_for_approval(rig: &TestRig, task_id: Option<&str>) -> Value {
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if let Some(r) = events(rig).into_iter().rev().find(|r| {
                r["event"]["type"] == "delegation_task_updated"
                    && r["event"]["task"]["status"] == "waiting_permission"
                    && task_id.is_none_or(|id| r["event"]["task"]["taskId"] != id)
            }) {
                return r["event"]["task"].clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_follow_up_to_a_child_that_edited_keeps_its_changes_in_a_new_worktree() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-follow-up-edits");
    let first = Gateway::new(vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Writer","prompt":"FIRST_MESSAGE"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![(
            "alpha",
            "write_file",
            json!({"path":"alpha.txt","content":"alpha bytes"}),
        )]),
        Reply::final_text("FIRST_REPORT"),
        Reply::final_text("Synthesis"),
    ])
    .await;
    configure(&rig, &first, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let earlier = wait_for_approval(&rig, None).await;
    approve_child(&rig, &cwd, &earlier);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let earlier_id = earlier["taskId"].as_str().unwrap().to_owned();
    let child = earlier["childSessionId"].as_str().unwrap().to_owned();

    let second = Gateway::new(vec![
        Reply::tools(vec![(
            "follow",
            "follow_up_task",
            json!({"task_id":earlier_id,"prompt":"SECOND_MESSAGE"}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![(
            "beta",
            "write_file",
            json!({"path":"beta.txt","content":"beta bytes"}),
        )]),
        Reply::final_text("SECOND_REPORT"),
        Reply::final_text("Synthesis"),
    ])
    .await;
    use_gateway(&rig, &second);
    let finished = start(&rig, "root", &cwd).await;
    let next = wait_for_approval(&rig, Some(&earlier_id)).await;
    assert_eq!(next["childSessionId"], child.as_str());
    approve_child(&rig, &cwd, &next);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let requests = second.requests.lock().unwrap().clone();
    let asked = requests.iter().find(|r| child_seed(r)).unwrap();
    let conversation = json!(asked["messages"]).to_string();
    for said in [
        "FIRST_REPORT",
        "SECOND_MESSAGE",
        "Your execution folder is now",
    ] {
        assert!(conversation.contains(said), "{said}: {conversation}");
    }

    let native = &rig.services.native;
    crate::native::delegation::validate(&native.store.read(&cwd, "root").unwrap()).unwrap();
    let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    let task = &group["tasks"][0];
    assert_eq!(task["status"], "completed", "{group}");
    let id = task["taskId"].as_str().unwrap();
    assert_eq!(task["workspace"]["worktreeId"], id);
    assert_ne!(task["workspace"]["path"], earlier["workspace"]["path"]);
    assert_eq!(task["result"]["changes"]["state"], "ready", "{task}");
    assert_eq!(task["result"]["text"], "SECOND_REPORT");
    let folder = Path::new(task["workspace"]["path"].as_str().unwrap());
    assert_eq!(
        std::fs::read_to_string(folder.join("alpha.txt")).unwrap(),
        "alpha bytes"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("beta.txt")).unwrap(),
        "beta bytes"
    );
    assert!(!Path::new(&cwd).join("alpha.txt").exists());

    // The last task's result brings in both messages' work, and only that task can show it.
    let prepared = native
        .prepare_task_apply(&cwd, "root", id, &[std::path::PathBuf::from(&cwd)])
        .unwrap()
        .unwrap();
    let summary = prepared.summary();
    assert_eq!(summary["files"].as_array().unwrap().len(), 2, "{summary}");
    let rows = native.child_sessions(&cwd, "root").unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
}

/// D6: an agent file's allow-list could not name an MCP tool, whose model name is a hash, so every MCP
/// tool fell out of the child. It names them as Claude Code does.
#[test]
fn an_agent_file_names_mcp_tools_as_claude_code_does() {
    use super::super::mcp::{config::Server, Route, ToolsetSnapshot};
    let route = |server: &str, tool: &str| {
        let server: Server = serde_json::from_value(json!({
            "id": format!("id-{server}"),
            "name": server,
            "revision": "r",
            "config": {"type":"http","url":"http://127.0.0.1:9/mcp","headers":{}}
        }))
        .unwrap();
        Route {
            server,
            original: tool.into(),
            schema: json!({}),
            schema_hash: String::new(),
            catalogue: String::new(),
            client_id: String::new(),
            validator: Arc::new(jsonschema::validator_for(&json!({})).unwrap()),
        }
    };
    let snapshot = || {
        let mut routes = std::collections::BTreeMap::new();
        let mut definitions = vec![json!({"type":"function","function":{"name":"read_file"}})];
        for (model, server, tool) in [
            ("mcp_aaa", "github", "create_issue"),
            ("mcp_bbb", "github", "delete_repo"),
            ("mcp_ccc", "memory", "store"),
        ] {
            routes.insert(model.to_owned(), route(server, tool));
            definitions.push(json!({"type":"function","function":{"name":model}}));
        }
        ToolsetSnapshot {
            id: String::new(),
            definitions,
            routes,
            resources: vec![],
            generation: String::new(),
            code_mode: None,
            hidden: vec![],
            deferral: None,
        }
    };
    let agent = |tools: &[&str]| super::super::agents::AgentFile {
        name: "a".into(),
        description: "d".into(),
        tools: Some(tools.iter().map(|tool| tool.to_string()).collect()),
        read_only: false,
        instructions: String::new(),
        color: None,
        icon: None,
        model: None,
    };
    let names = |snapshot: &ToolsetSnapshot| {
        snapshot
            .definitions
            .iter()
            .map(|d| d["function"]["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let mut one = snapshot();
    super::super::delegation::narrow_to_agent(
        &mut one,
        &agent(&["read_file", "mcp__github__create_issue"]),
    );
    assert_eq!(names(&one), ["read_file", "mcp_aaa"]);
    assert_eq!(one.routes.keys().collect::<Vec<_>>(), ["mcp_aaa"]);
    let mut server = snapshot();
    super::super::delegation::narrow_to_agent(&mut server, &agent(&["mcp__memory"]));
    assert_eq!(names(&server), ["mcp_ccc"]);
    let mut none = snapshot();
    super::super::delegation::narrow_to_agent(&mut none, &agent(&["read_file"]));
    assert!(none.routes.is_empty());
}

// 3c: a child that ends without its report's sections is asked for the missing ones, and the
// complete report is its result. Its progress note lands on its card; the root has no such tool.
#[tokio::test]
async fn a_childs_report_without_its_sections_is_sent_back_and_its_note_is_on_its_card() {
    let rig = TestRig::new();
    rig.services
        .native
        .report_reminders
        .store(true, Ordering::SeqCst);
    let cwd = rig.project_dir("delegation-report-reminder");
    let full = "## What changed\nNothing\n## Why this approach\nReading only\n## How it was verified\nRead the schema\n## Risks and open questions\nNone";
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Reader","prompt":"Look","read_only":true}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::tools(vec![(
            "note",
            "report_progress",
            json!({"doing":"Reading the schema","why":"The names come from it"}),
        )]),
        Reply::final_text("## What changed\nNothing"),
        Reply::final_text(full),
        Reply::final_text("Synthesis"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    finished_turn(&rig, &cwd, true).await;

    let requests = gateway.requests.lock().unwrap().clone();
    assert!(!tool_names(&requests[0]).contains(&"report_progress".to_owned()));
    let child: Vec<&Value> = requests.iter().filter(|r| child_seed(r)).collect();
    assert_eq!(child.len(), 3, "{requests:?}");
    assert!(tool_names(child[0]).contains(&"report_progress".to_owned()));
    assert!(json!(child[0]["messages"])
        .to_string()
        .contains("## Risks and open questions"));
    assert!(json!(child[2]["messages"]).to_string().contains(
        "Your report is missing these sections: Why this approach, How it was verified, Risks and open questions."
    ));

    let native = &rig.services.native;
    crate::native::delegation::validate(&native.store.read(&cwd, "root").unwrap()).unwrap();
    let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    let task = &group["tasks"][0];
    assert_eq!(task["status"], "completed", "{group}");
    assert_eq!(task["result"]["text"], full);
    assert_eq!(task["progress"]["doing"], "Reading the schema");
    assert_eq!(task["progress"]["why"], "The names come from it");
    assert!(task["progress"]["at"].is_string());
    let records = native
        .store
        .read(&cwd, task["childSessionId"].as_str().unwrap())
        .unwrap();
    let asked: Vec<&Value> = records
        .iter()
        .filter(|r| r["event"]["type"] == "auto_continue")
        .collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["event"]["reason"], "report");
}
// 3c: a child that cannot follow the shape is asked twice and then still ends with what it said.
#[tokio::test]
async fn a_report_is_sent_back_at_most_twice_and_then_taken_as_it_is() {
    let rig = TestRig::new();
    rig.services
        .native
        .report_reminders
        .store(true, Ordering::SeqCst);
    let cwd = rig.project_dir("delegation-report-twice");
    let gateway = Gateway::new(vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Reader","prompt":"Look","read_only":true}),
        )]),
        Reply::final_text("Intermediate"),
        Reply::final_text("Done."),
        Reply::final_text("Still done."),
        Reply::final_text("Really done."),
        Reply::final_text("Synthesis"),
    ])
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    finished_turn(&rig, &cwd, true).await;

    let requests = gateway.requests.lock().unwrap().clone();
    assert_eq!(requests.iter().filter(|r| child_seed(r)).count(), 3);
    let native = &rig.services.native;
    let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    let task = &group["tasks"][0];
    assert_eq!(task["status"], "completed", "{group}");
    assert_eq!(task["result"]["text"], "Really done.");
    assert!(task["progress"].is_null());
    let records = native
        .store
        .read(&cwd, task["childSessionId"].as_str().unwrap())
        .unwrap();
    let attempts: Vec<&Value> = records
        .iter()
        .filter(|r| r["event"]["type"] == "auto_continue")
        .map(|r| &r["event"]["attempt"])
        .collect();
    assert_eq!(attempts, [&json!(1), &json!(2)]);
}

// C40: messages the user writes to a running child.
fn steer_pushes(rig: &TestRig) -> Vec<Value> {
    rig.sink
        .sent_to("native-window")
        .into_iter()
        .filter(|sent| sent.kind == MessageType::NATIVE_TASK_STEERS.as_str())
        .filter_map(|sent| sent.payload)
        .collect()
}
/// The first task of the root's group once its child has sent a request to the gateway.
async fn child_in_flight(rig: &TestRig, cwd: &str, gateway: &Gateway) -> Value {
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if gateway.requests.lock().unwrap().iter().any(child_seed) {
                let group =
                    rig.services.native.native_tasks(cwd, "root", None).unwrap()["group"].clone();
                if let Some(task) = group["tasks"].get(0) {
                    return task.clone();
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}
fn steer(rig: &TestRig, cwd: &str, task: &Value, text: &str) -> Result<Value, String> {
    rig.services.native.steer_native_task(
        cwd,
        "root",
        task["rootRunId"].as_str().unwrap(),
        task["taskId"].as_str().unwrap(),
        task["childSessionId"].as_str().unwrap(),
        text,
    )
}
/// The request carries the user's message right after a message of `before`; only notes of the
/// app (system messages) may come after it.
fn steer_follows(request: &Value, text: &str, before: &str) -> bool {
    let messages = request["messages"].as_array().unwrap();
    let Some(at) = messages
        .iter()
        .rposition(|m| m["role"] == "user" && m["content"] == text)
    else {
        return false;
    };
    at > 0
        && messages[at - 1]["role"] == before
        && messages[at + 1..].iter().all(|m| m["role"] == "system")
}
fn reader_replies(rest: Vec<Reply>) -> Vec<Reply> {
    let mut replies = vec![
        Reply::tools(vec![(
            "launch",
            "delegate_task",
            json!({"title":"Reader","prompt":"Look","read_only":true}),
        )]),
        Reply::final_text("Intermediate"),
    ];
    replies.extend(rest);
    replies
}
#[tokio::test]
async fn a_message_to_a_running_child_reaches_its_next_request() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-steer-approval");
    let gateway = ConcurrentGateway::new(false).await;
    configure(&rig, &gateway.gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start(&rig, "root", &cwd).await;
    let task = pending_child(&rig).await;
    // The child waits on an approval card; the message waits for the step to finish.
    let sent = steer(&rig, &cwd, &task, "use the other file").unwrap();
    assert_eq!(sent["waiting"].as_array().unwrap().len(), 1);
    assert_eq!(sent["message"]["content"], "use the other file");
    approve_child(&rig, &cwd, &task);
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let requests = gateway.gateway.requests.lock().unwrap().clone();
    let carrying = requests
        .iter()
        .filter(|r| child_seed(r))
        .filter(|r| steer_follows(r, "use the other file", "tool"))
        .count();
    assert_eq!(carrying, 1, "{requests:?}");
    let native = &rig.services.native;
    let child = task["childSessionId"].as_str().unwrap();
    let records = native.store.read(&cwd, child).unwrap();
    let steers: Vec<&Value> = records
        .iter()
        .filter(|r| r["event"]["type"] == "steer_message")
        .collect();
    assert_eq!(steers.len(), 1);
    assert_eq!(steers[0]["event"]["content"], "use the other file");
    assert_eq!(
        steers[0]["event"]["messageId"],
        sent["message"]["messageId"]
    );
    crate::native::delegation::validate(&native.store.read(&cwd, "root").unwrap()).unwrap();
    let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    let alpha = group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["taskId"] == task["taskId"])
        .unwrap();
    assert_eq!(alpha["userMessages"], 1, "{alpha}");
    assert_eq!(alpha["status"], "completed");
    // The task is over: the list is closed.
    assert!(steer(&rig, &cwd, &task, "too late").is_err());
}
#[tokio::test]
async fn a_message_waiting_when_the_child_answers_gets_one_more_step() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-steer-answer");
    let gateway = Gateway::new_with_delay(
        reader_replies(vec![
            Reply::final_text("Done."),
            Reply::final_text("Done after your message."),
            Reply::final_text("Synthesis"),
        ]),
        Some((2, Duration::from_millis(1500))),
    )
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start_outside_git(&rig, "root", &cwd).await;
    let task = child_in_flight(&rig, &cwd, &gateway).await;
    steer(&rig, &cwd, &task, "change course").unwrap();
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let requests = gateway.requests.lock().unwrap().clone();
    let child: Vec<&Value> = requests.iter().filter(|r| child_seed(r)).collect();
    assert_eq!(child.len(), 2, "{requests:?}");
    assert!(
        steer_follows(child[1], "change course", "assistant"),
        "{child:?}"
    );
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(
        group["tasks"][0]["result"]["text"],
        "Done after your message."
    );
    assert_eq!(group["tasks"][0]["userMessages"], 1);
}
#[tokio::test]
async fn a_message_the_child_never_read_comes_back() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-steer-returned");
    let gateway = Gateway::new_with_delay(
        reader_replies(vec![
            Reply::final_text("Done."),
            Reply::final_text("Synthesis"),
        ]),
        Some((2, Duration::from_millis(1500))),
    )
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start_outside_git(&rig, "root", &cwd).await;
    let task = child_in_flight(&rig, &cwd, &gateway).await;
    // This window shows the child chat, which is where the pushes go.
    focus(&rig, task["childSessionId"].as_str().unwrap(), &cwd);
    steer(&rig, &cwd, &task, "never read").unwrap();
    rig.services
        .native
        .cancel_native_task(
            &cwd,
            "root",
            task["rootRunId"].as_str().unwrap(),
            task["taskId"].as_str().unwrap(),
        )
        .unwrap();
    let returned = tokio::time::timeout(WORKTREE_READY_TIMEOUT, async {
        loop {
            if let Some(push) = steer_pushes(&rig)
                .into_iter()
                .find(|push| !push["returned"].as_array().unwrap().is_empty())
            {
                return push;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(returned["sessionId"], task["childSessionId"]);
    assert_eq!(returned["taskId"], task["taskId"]);
    assert_eq!(returned["returned"][0]["content"], "never read");
    assert_eq!(returned["waiting"], json!([]));
    assert_eq!(
        steer(&rig, &cwd, &task, "later").unwrap_err(),
        "This task is no longer running."
    );
    let _ = tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished).await;
    let records = rig
        .services
        .native
        .store
        .read(&cwd, task["childSessionId"].as_str().unwrap())
        .unwrap();
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "steer_message"));
}
/// A child with one request: the message waits while it is in flight and the child cannot send another.
async fn a_message_with_no_request_left_comes_back(name: &str, child_reply: Reply, status: &str) {
    let rig = TestRig::new();
    let cwd = rig.project_dir(name);
    let gateway = Gateway::new_with_delay(
        vec![
            Reply::tools(vec![(
                "launch",
                "delegate_task",
                json!({"title":"Reader","prompt":"Look","read_only":true,"max_requests":1}),
            )]),
            Reply::final_text("Intermediate"),
            child_reply,
            Reply::final_text("Synthesis"),
        ],
        Some((2, Duration::from_millis(1500))),
    )
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start_outside_git(&rig, "root", &cwd).await;
    let task = child_in_flight(&rig, &cwd, &gateway).await;
    focus(&rig, task["childSessionId"].as_str().unwrap(), &cwd);
    steer(&rig, &cwd, &task, "too late for this budget").unwrap();
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // The model never read it, so nothing says it did: no record, no count, and the text is back.
    let child_session = task["childSessionId"].as_str().unwrap();
    let records = rig.services.native.store.read(&cwd, child_session).unwrap();
    assert!(!records
        .iter()
        .any(|r| r["event"]["type"] == "steer_message"));
    let requests = gateway.requests.lock().unwrap().clone();
    assert!(!requests
        .iter()
        .any(|r| r.to_string().contains("too late for this budget")));
    let group = rig
        .services
        .native
        .native_tasks(&cwd, "root", None)
        .unwrap()["group"]
        .clone();
    assert_eq!(group["tasks"][0]["status"], status, "{group}");
    assert!(group["tasks"][0].get("userMessages").is_none());
    let returned = steer_pushes(&rig)
        .into_iter()
        .find(|push| !push["returned"].as_array().unwrap().is_empty())
        .expect("the message was returned");
    assert_eq!(
        returned["returned"][0]["content"],
        "too late for this budget"
    );
    assert_eq!(returned["waiting"], json!([]));
}
#[tokio::test]
async fn a_message_waiting_when_the_last_request_is_answered_comes_back() {
    a_message_with_no_request_left_comes_back(
        "delegation-steer-answer-no-budget",
        Reply::final_text("Done."),
        "completed",
    )
    .await;
}
#[tokio::test]
async fn a_message_waiting_after_the_last_request_used_in_a_tool_batch_comes_back() {
    a_message_with_no_request_left_comes_back(
        "delegation-steer-tools-no-budget",
        Reply::tools(vec![("last-read", "list_files", json!({}))]),
        "budget_exhausted",
    )
    .await;
}

/// A root turn that delegates two read-only tasks (no worktree, so no Git); one after the other,
/// each reads a file in `steps` requests before its report, and the root then writes its synthesis.
async fn team_turn(rig: &TestRig, name: &str, steps: usize) -> String {
    let cwd = rig.project_dir(name);
    std::fs::write(Path::new(&cwd).join("notes.txt"), "NOTES").unwrap();
    let mut replies = vec![
        Reply::tools(vec![
            (
                "alpha",
                "delegate_task",
                json!({"title":"Alpha","prompt":"Read the notes","read_only":true}),
            ),
            (
                "beta",
                "delegate_task",
                json!({"title":"Beta","prompt":"Read the notes again","read_only":true}),
            ),
        ]),
        Reply::final_text("Intermediate"),
    ];
    for report in ["ALPHA_REPORT", "BETA_REPORT"] {
        for step in 0..steps {
            let id = format!("{report}-{step}");
            replies.push(Reply::tools(vec![(
                id.as_str(),
                "read_file",
                json!({"path":"notes.txt"}),
            )]));
        }
        replies.push(Reply::final_text(report));
    }
    replies.push(Reply::final_text("Synthesis"));
    let gateway = Gateway::new(replies).await;
    configure(rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    // One child at a time, so the replies go to each in order.
    child_concurrency(rig, 1);
    finished_turn(rig, &cwd, true).await;
    cwd
}
fn group_copies(records: &[Value]) -> usize {
    records
        .iter()
        .filter(|r| r["event"].get("group").is_some())
        .count()
}
fn delegation_bytes(records: &[Value]) -> usize {
    records
        .iter()
        .filter(|r| {
            r["event"]["type"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("delegation_"))
        })
        .map(|r| r.to_string().len())
        .sum()
}

/// An overnight team ended because each child request wrote the whole group, every task in it, into
/// the parent's journal twice: the journal grew with tasks times requests. A child's request now
/// writes its own task's record, and the whole group only when a task joins or ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_childs_requests_write_its_task_and_no_copy_of_the_group() {
    let (few, many) = (1, 11);
    let mut journals = vec![];
    for (name, steps) in [
        ("delegation-linear-few", few),
        ("delegation-linear-many", many),
    ] {
        let rig = TestRig::new();
        let cwd = team_turn(&rig, name, steps).await;
        let native = &rig.services.native;
        let records = native.store.read(&cwd, "root").unwrap();
        crate::native::delegation::validate(&records).unwrap();

        // The task board shows each task's requests and the group's sums.
        let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
        let tasks = group["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 2, "{group}");
        let requests = steps as u64 + 1;
        for task in tasks {
            assert_eq!(task["status"], "completed", "{task}");
            assert_eq!(task["consumed"]["requests"], requests, "{task}");
            assert_eq!(task["usage"]["requests"], requests, "{task}");
            // Every request reached the board as it was made: a record of the task counts it.
            let counted = records
                .iter()
                .filter(|r| {
                    r["event"]["type"] == "delegation_task_updated"
                        && r["event"]["task"]["taskId"] == task["taskId"]
                })
                .filter_map(|r| r["event"]["task"]["usage"]["requests"].as_u64())
                .collect::<HashSet<u64>>();
            assert!((1..=requests).all(|n| counted.contains(&n)), "{counted:?}");
        }
        assert_eq!(group["consumed"]["childRequests"], 2 * requests, "{group}");
        assert_eq!(group["childUsage"]["requests"], 2 * requests, "{group}");
        journals.push(records);
    }
    let (few_records, many_records) = (&journals[0], &journals[1]);
    // The group is written as often for eleven requests a task as for one.
    assert_eq!(group_copies(few_records), group_copies(many_records));
    // Each further request adds a few records of its own task (its reserved request, the
    // request, its tool call), never one that holds the other task.
    let task_record = many_records
        .iter()
        .filter(|r| r["event"]["type"] == "delegation_task_updated")
        .map(|r| r.to_string().len())
        .max()
        .unwrap();
    let added = delegation_bytes(many_records) - delegation_bytes(few_records);
    let more_requests = 2 * (many - few);
    assert!(
        added <= more_requests * 4 * task_record,
        "{added} bytes for {more_requests} more requests, a task's record is at most {task_record}"
    );
}

/// The root's own requests write no copy of the group either; the board still counts them, from
/// the live group.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_board_counts_the_roots_requests_without_a_copy_of_the_group() {
    let rig = TestRig::new();
    let cwd = rig.project_dir("delegation-root-usage");
    std::fs::write(Path::new(&cwd).join("notes.txt"), "NOTES").unwrap();
    let gateway = Gateway::new_with_delay(
        vec![
            Reply::tools(vec![(
                "alpha",
                "delegate_task",
                json!({"title":"Alpha","prompt":"Read the notes","read_only":true}),
            )]),
            Reply::final_text("Intermediate"),
            Reply::final_text("ALPHA_REPORT"),
            Reply::tools(vec![("look", "read_file", json!({"path":"notes.txt"}))]),
            // The root's fourth request is answered late, so the board is read while it waits.
            Reply::final_text("Synthesis"),
        ],
        Some((4, Duration::from_secs(3))),
    )
    .await;
    configure(&rig, &gateway, "root", &cwd);
    rig.services.tasks.limiter().set_limit(1).unwrap();
    let finished = start_outside_git(&rig, "root", &cwd).await;
    tokio::time::timeout(Duration::from_secs(60), async {
        while gateway.requests.lock().unwrap().len() < 5 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let native = &rig.services.native;
    let group = native.native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    assert_eq!(group["parentUsage"]["requests"], 4, "{group}");
    assert_eq!(group["childUsage"]["requests"], 1, "{group}");
    assert_eq!(group["totalUsage"]["requests"], 5, "{group}");
    let records = native.store.read(&cwd, "root").unwrap();
    let last = records
        .iter()
        .rev()
        .find(|r| r["event"].get("group").is_some())
        .unwrap();
    assert!(
        last["event"]["group"]["parentUsage"]["requests"]
            .as_u64()
            .unwrap()
            < 4,
        "{last}"
    );
    tokio::time::timeout(WORKTREE_READY_TIMEOUT, finished)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let records = native.store.read(&cwd, "root").unwrap();
    crate::native::delegation::validate(&records).unwrap();
    let finished = records
        .iter()
        .find(|r| r["event"]["type"] == "delegation_finished")
        .unwrap();
    assert_eq!(
        finished["event"]["group"]["parentUsage"]["requests"], 4,
        "{finished}"
    );
}

/// The parent's journal as releases before this one wrote it: after each record of a task, a copy
/// of the whole group with that task in it and the budget the group's tasks took.
fn with_group_copies(records: &[Value]) -> Vec<Value> {
    let mut group = Value::Null;
    let mut old = vec![];
    for (at, record) in records.iter().enumerate() {
        let event = &record["event"];
        if event.get("group").is_some() {
            group = event["group"].clone();
        }
        old.push(record.clone());
        if event["type"] != "delegation_task_updated" {
            continue;
        }
        let tasks = group["tasks"].as_array_mut().unwrap();
        match tasks
            .iter()
            .position(|t| t["taskId"] == event["task"]["taskId"])
        {
            Some(i) => tasks[i] = event["task"].clone(),
            None => tasks.push(event["task"].clone()),
        }
        let sum = |key: &str| {
            tasks
                .iter()
                .map(|t| t["consumed"][key].as_u64().unwrap())
                .sum::<u64>()
        };
        let consumed = json!({"children":tasks.len(),"childRequests":sum("requests"),"childToolCalls":sum("toolCalls"),"childContextJsonBytes":sum("contextJsonBytes")});
        group["consumed"] = consumed;
        if records
            .get(at + 1)
            .is_none_or(|next| next["event"]["type"] != "delegation_group_updated")
        {
            let mut copy = record.clone();
            copy["event"] = json!({"type":"delegation_group_updated","group":group});
            old.push(copy);
        }
    }
    for (at, record) in old.iter_mut().enumerate() {
        record["seq"] = json!(at + 1);
        if record["event"].get("group").is_some() {
            record["event"]["group"]["revision"] = json!(at + 1);
        }
    }
    old
}
fn write_journal(rig: &TestRig, cwd: &str, records: &[Value]) {
    let dir = rig.services.native.store.directory(cwd, "root").unwrap();
    let bytes = records.iter().map(|r| format!("{r}\n")).collect::<String>();
    std::fs::write(dir.join("journal.jsonl"), bytes).unwrap();
}
/// What the board shows of a group, without the revision, which is a record's place in its journal.
fn board(group: &Value) -> Value {
    let tasks = group["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            json!([
                t["taskId"],
                t["status"],
                t["consumed"],
                t["usage"],
                t["result"]["text"]
            ])
        })
        .collect::<Vec<_>>();
    json!([
        group["status"],
        group["consumed"],
        group["parentUsage"],
        group["childUsage"],
        group["totalUsage"],
        tasks
    ])
}

/// After a restart the group is rebuilt from its last copy and the tasks' later records. A journal
/// of a release that wrote the group at every request reads as it did, and gives the same board.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restart_rebuilds_the_group_from_its_tasks_records() {
    let rig = TestRig::new();
    let steps = 3;
    let cwd = team_turn(&rig, "delegation-linear-restart", steps).await;
    let full = rig.services.native.store.read(&cwd, "root").unwrap();
    let ended = reload(&rig).native_tasks(&cwd, "root", None).unwrap()["group"].clone();

    // An old journal of the whole run validates, reads the same and is not written to.
    let old = with_group_copies(&full);
    assert!(group_copies(&old) > group_copies(&full));
    crate::native::delegation::validate(&old).unwrap();
    write_journal(&rig, &cwd, &old);
    let journal = rig
        .services
        .native
        .store
        .directory(&cwd, "root")
        .unwrap()
        .join("journal.jsonl");
    let bytes = std::fs::read(&journal).unwrap();
    let read = reload(&rig).native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    assert_eq!(board(&read), board(&ended));
    assert_eq!(std::fs::read(&journal).unwrap(), bytes);

    // The app stopped while the second task worked: its last records hold requests the group's
    // last copy never saw.
    let last_end = full
        .iter()
        .rposition(|r| {
            r["event"]["type"] == "delegation_task_updated"
                && r["event"]["task"]["status"] == "completed"
        })
        .unwrap();
    let cut = full[..last_end].to_vec();
    let copy = cut
        .iter()
        .rev()
        .find(|r| r["event"].get("group").is_some())
        .unwrap();
    let requests = steps as u64 + 1;
    assert_eq!(
        copy["event"]["group"]["consumed"]["childRequests"],
        requests
    );
    crate::native::delegation::validate(&cut).unwrap();
    write_journal(&rig, &cwd, &cut);
    let rebuilt = reload(&rig).native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    assert_eq!(rebuilt["status"], "interrupted", "{rebuilt}");
    for task in rebuilt["tasks"].as_array().unwrap() {
        // The child's own journal says it finished, so the repair takes its report.
        assert_eq!(task["status"], "completed", "{task}");
        assert_eq!(task["consumed"]["requests"], requests, "{task}");
        assert_eq!(task["usage"]["requests"], requests, "{task}");
    }
    assert_eq!(
        rebuilt["consumed"]["childRequests"],
        2 * requests,
        "{rebuilt}"
    );
    assert_eq!(rebuilt["consumed"]["children"], 2, "{rebuilt}");
    assert_eq!(rebuilt["childUsage"]["requests"], 2 * requests, "{rebuilt}");
    crate::native::delegation::validate(&rig.services.native.store.read(&cwd, "root").unwrap())
        .unwrap();

    // The same stop in an old journal gives the same board.
    let old_cut = with_group_copies(&cut);
    crate::native::delegation::validate(&old_cut).unwrap();
    write_journal(&rig, &cwd, &old_cut);
    let old_rebuilt = reload(&rig).native_tasks(&cwd, "root", None).unwrap()["group"].clone();
    assert_eq!(board(&old_rebuilt), board(&rebuilt));
}
