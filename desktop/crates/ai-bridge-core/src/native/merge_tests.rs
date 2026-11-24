//! Three children's results brought together in a merge worktree: what does not overlap goes in by
//! itself, an overlap is resolved there by the lead, and the whole result reaches the project on one
//! approval card, in the turn after the merge.
use super::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const START: &str = "one\ntwo\nthree\nfour\nfive\n";
const ALPHA: &str = "ONE\ntwo\nthree\nfour\nfive\n";
const BETA: &str = "one\ntwo\nthree\nfour\nFIVE\n";
const GAMMA: &str = "uno\ntwo\nthree\nfour\nfive\n";
const RESOLVED: &str = "uno\ntwo\nthree\nfour\nFIVE\n";

fn tool_contents(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .filter(|message| message["role"] == "tool")
        .map(|message| {
            serde_json::from_str(message["content"].as_str().unwrap_or("null"))
                .unwrap_or(Value::Null)
        })
        .collect()
}

/// Children answer by the task their seed names. The lead, by how many tool results it has seen in
/// this turn: the second turn starts after its first answer, `MERGED`.
async fn merge_gateway() -> Gateway {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = format!(
        "http://{}/exact/chat/completions",
        listener.local_addr().unwrap()
    );
    let requests = Arc::new(Mutex::new(vec![]));
    let seen = requests.clone();
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let (_, body) = request(&mut socket).await;
                seen.lock().unwrap().push(body.clone());
                let messages = body["messages"].as_array().unwrap();
                let seed = messages
                    .iter()
                    .find(|message| message["role"] == "user")
                    .and_then(|message| message["content"].as_str())
                    .unwrap_or_default();
                let results = tool_contents(messages);
                let write = |id: &str, path: &str, content: &str| {
                    Reply::tools(vec![(
                        id,
                        "write_file",
                        json!({"path":path,"content":content}),
                    )])
                };
                // A file that exists is read before it is replaced: two results for one reply.
                let read_id = |id: &str| format!("{id}-read");
                let rewrite = |id: &str, path: &str, content: &str| {
                    Reply::tools(vec![
                        (read_id(id).as_str(), "read_file", json!({ "path": path })),
                        (id, "write_file", json!({"path":path,"content":content})),
                    ])
                };
                let reply = if seed.contains("independent child coding task") {
                    match (results.len(), ["TASK_ALPHA", "TASK_BETA", "TASK_GAMMA"].iter().position(|name| seed.contains(name))) {
                        (0, Some(0)) => rewrite("alpha", "shared.txt", ALPHA),
                        (0, Some(1)) => rewrite("beta", "shared.txt", BETA),
                        (2, Some(1)) => write("beta-new", "beta.txt", "beta"),
                        (0, Some(2)) => rewrite("gamma", "shared.txt", GAMMA),
                        _ => Reply::final_text("What changed\nshared.txt\nWhy this approach\nAsked\nHow it was verified\nRead back\nRisks and open questions\nNone"),
                    }
                } else {
                    let merged = messages.iter().rposition(|message| {
                        message["role"] == "assistant" && message["content"] == "MERGED"
                    });
                    let merge = results
                        .iter()
                        .find(|content| content["mergeId"].is_string())
                        .cloned();
                    let tree = |file: &str| {
                        Path::new(merge.as_ref().unwrap()["worktree"].as_str().unwrap())
                            .join(file)
                            .to_string_lossy()
                            .into_owned()
                    };
                    let merge_id = || merge.as_ref().unwrap()["mergeId"].clone();
                    match merged {
                        None => {
                            let ids = results
                                .iter()
                                .take(3)
                                .map(|content| content["taskId"].clone())
                                .collect::<Vec<_>>();
                            match results.len() {
                                0 => Reply::tools(vec![
                                    (
                                        "launch-alpha",
                                        "delegate_task",
                                        json!({"title":"Alpha","prompt":"TASK_ALPHA"}),
                                    ),
                                    (
                                        "launch-beta",
                                        "delegate_task",
                                        json!({"title":"Beta","prompt":"TASK_BETA"}),
                                    ),
                                    (
                                        "launch-gamma",
                                        "delegate_task",
                                        json!({"title":"Gamma","prompt":"TASK_GAMMA"}),
                                    ),
                                ]),
                                3 => Reply::tools(vec![(
                                    "wait",
                                    "wait_for_tasks",
                                    json!({ "task_ids": ids }),
                                )]),
                                4 => {
                                    let mut named = ids;
                                    named.push(json!("no-such-task"));
                                    Reply::tools(vec![(
                                        "merge",
                                        "merge_task_results",
                                        json!({ "task_ids": named }),
                                    )])
                                }
                                5 => Reply::tools(vec![(
                                    "too-soon",
                                    "apply_task_result",
                                    json!({"merge_id":merge_id()}),
                                )]),
                                6 => rewrite("resolve", &tree("shared.txt"), RESOLVED),
                                _ => Reply::final_text("MERGED"),
                            }
                        }
                        Some(at) => match tool_contents(&messages[at..]).len() {
                            0 => write("lead", &tree("lead.txt"), "lead"),
                            1 => Reply::tools(vec![(
                                "apply",
                                "apply_task_result",
                                json!({"merge_id":merge_id()}),
                            )]),
                            _ => Reply::final_text("APPLIED"),
                        },
                    }
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            reply.body.len(),
                            reply.body
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            });
        }
    });
    Gateway {
        endpoint,
        requests,
        task,
    }
}

/// Allow each child's first write for its task, as the board's card would.
async fn approve_children(rig: &TestRig, cwd: &str, count: usize) {
    let mut answered = HashSet::new();
    tokio::time::timeout(Duration::from_secs(120), async {
        while answered.len() < count {
            for record in events(rig) {
                let task = &record["event"]["task"];
                if record["event"]["type"] != "delegation_task_updated"
                    || task["status"] != "waiting_permission"
                {
                    continue;
                }
                let pending = &task["pendingPermission"];
                if !answered.insert(pending["requestId"].as_str().unwrap().to_owned()) {
                    continue;
                }
                rig.services
                    .native
                    .answer_native_task(
                        cwd,
                        task["rootSessionId"].as_str().unwrap(),
                        task["rootRunId"].as_str().unwrap(),
                        task["taskId"].as_str().unwrap(),
                        task["childSessionId"].as_str().unwrap(),
                        task["childRunId"].as_str().unwrap(),
                        pending["requestId"].as_str().unwrap(),
                        pending["toolCallId"].as_str().unwrap(),
                        true,
                        false,
                        true,
                        None,
                    )
                    .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Children did not ask: {:?}", events(rig)));
}

async fn card(rig: &TestRig, call: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(found) = events(rig).into_iter().find(|record| {
                record["event"]["type"] == "permission_requested"
                    && record["event"]["toolCallId"] == call
            }) {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("No card for {call}: {:?}", events(rig)))
}

fn result_of(rig: &TestRig, call: &str) -> Value {
    events(rig)
        .into_iter()
        .find(|record| {
            record["event"]["type"] == "tool_result" && record["event"]["toolCallId"] == call
        })
        .unwrap_or_else(|| panic!("No result for {call}"))["event"]
        .clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_results_merge_in_a_worktree_the_lead_resolves_and_one_card_brings_in() {
    let gateway = merge_gateway().await;
    let rig = TestRig::new();
    let cwd = rig.project_dir("native-merge");
    let session = "root";
    std::fs::write(Path::new(&cwd).join("shared.txt"), START).unwrap();
    configure(&rig, &gateway, session, &cwd);

    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    approve_children(&rig, &cwd, 3).await;
    let resolve = card(&rig, "resolve").await;
    answer(&rig.services.native, &resolve, true).unwrap();
    tokio::time::timeout(Duration::from_secs(120), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // Alpha and Beta went in by themselves; Gamma's first line overlaps Alpha's and was marked.
    let merged = result_of(&rig, "merge");
    let content = &merged["content"];
    assert_eq!(content["status"], "conflicts", "{merged}");
    let conflicts = content["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 1, "{content}");
    assert_eq!(conflicts[0]["path"], "shared.txt");
    assert_eq!(conflicts[0]["title"], "Gamma");
    assert_eq!(conflicts[0]["markers"], true);
    assert_eq!(content["skipped"][0]["taskId"], "no-such-task");
    assert_eq!(
        content["skipped"][0]["reason"],
        "This task does not belong to this conversation"
    );
    // Bringing it in with markers left is refused, before any card.
    let early = result_of(&rig, "too-soon");
    assert_eq!(early["isError"], true, "{early}");
    assert!(
        early["content"]["error"]
            .as_str()
            .unwrap()
            .contains("still carry conflict markers"),
        "{early}"
    );
    // The lead wrote its resolution into the merge worktree, which became one of its folders.
    let tree = PathBuf::from(content["worktree"].as_str().unwrap());
    assert_eq!(
        std::fs::read_to_string(tree.join("shared.txt")).unwrap(),
        RESOLVED
    );
    assert_eq!(
        std::fs::read_to_string(tree.join("beta.txt")).unwrap(),
        "beta"
    );
    assert_eq!(
        std::fs::read_to_string(Path::new(&cwd).join("shared.txt")).unwrap(),
        START
    );
    assert!(!Path::new(&cwd).join("beta.txt").exists());
    let native = &rig.services.native;
    let open = crate::native::merge::open_tree(native, &cwd, session).unwrap();
    assert_eq!(open, paths_canonical(&tree));
    let board = native.native_tasks(&cwd, session, None).unwrap()["merge"].clone();
    assert_eq!(board["state"], "open", "{board}");
    assert!(
        board.get("intent").is_none() && board.get("written").is_none(),
        "{board}"
    );

    // The next turn still has the merge worktree among its folders, and one card brings it in.
    let running = super::delegation_tests::start(&rig, session, &cwd).await;
    let lead = card(&rig, "lead").await;
    answer(native, &lead, true).unwrap();
    let apply = card(&rig, "apply").await;
    let preview = &apply["event"]["preview"];
    assert_eq!(preview["tool"], "apply_task_result");
    assert_eq!(preview["mergeId"], content["mergeId"]);
    assert_eq!(preview["tasks"].as_array().unwrap().len(), 3, "{preview}");
    let mut files = preview["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    files.sort();
    assert_eq!(files, ["beta.txt", "lead.txt", "shared.txt"], "{preview}");
    assert_eq!(
        std::fs::read_to_string(Path::new(&cwd).join("shared.txt")).unwrap(),
        START
    );
    answer(native, &apply, true).unwrap();
    tokio::time::timeout(Duration::from_secs(120), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let applied = result_of(&rig, "apply");
    assert_eq!(applied["content"]["status"], "applied", "{applied}");
    assert_eq!(applied["content"]["recordError"], Value::Null);
    for (file, text) in [
        ("shared.txt", RESOLVED),
        ("beta.txt", "beta"),
        ("lead.txt", "lead"),
    ] {
        assert_eq!(
            std::fs::read_to_string(Path::new(&cwd).join(file)).unwrap(),
            text,
            "{file}"
        );
    }
    assert!(crate::native::merge::open_tree(native, &cwd, session).is_none());
    let board = native.native_tasks(&cwd, session, None).unwrap()["merge"].clone();
    assert_eq!(board["state"], "applied", "{board}");
}

fn paths_canonical(path: &Path) -> PathBuf {
    crate::native::tools::paths::canonical_roots(&[path.to_path_buf()])
        .unwrap()
        .pop()
        .unwrap()
}
