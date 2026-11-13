use super::workspace::*;
use super::*;
use crate::testing::TestRig;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    String::from_utf8_lossy(&done.stdout).into_owned()
}

/// A chat in a real Git work tree, with turns that "run commands" by writing files between the two
/// snapshots, the way a real turn's `run_command` would.
struct Fixture {
    rig: TestRig,
    project: tempfile::TempDir,
    cwd: String,
    roots: Vec<PathBuf>,
    turns: u32,
}
impl Fixture {
    fn repository() -> Self {
        let project = tempfile::tempdir().unwrap();
        git(project.path(), &["init", "-q"]);
        std::fs::write(project.path().join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(project.path().join("tracked.txt"), "one\r\ntwo\r\n").unwrap();
        std::fs::write(project.path().join("gone.txt"), "still here\n").unwrap();
        git(project.path(), &["add", "."]);
        git(project.path(), &["commit", "-q", "-m", "first"]);
        Self::in_folder(project)
    }
    fn in_folder(project: tempfile::TempDir) -> Self {
        let rig = TestRig::new();
        let cwd = project.path().to_string_lossy().into_owned();
        let roots = paths::canonical_roots(&[project.path().into()]).unwrap();
        Self {
            rig,
            project,
            cwd,
            roots,
            turns: 0,
        }
    }
    fn native(&self) -> &NativeRuntime {
        &self.rig.services.native
    }
    fn dir(&self) -> PathBuf {
        self.native().store.directory(&self.cwd, "session").unwrap()
    }
    fn path(&self, name: &str) -> PathBuf {
        self.roots[0].join(name)
    }
    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.path(name)).unwrap()
    }
    async fn turn(&mut self, tool: &str, work: impl FnOnce(&Path)) -> String {
        self.turns += 1;
        let run = format!("run-{}", self.turns);
        let mut journal = self.native().store.open(&self.cwd, "session").unwrap();
        let seq = journal
            .append(
                &run,
                json!({"type":"turn_started","messageId":run,"content":"work"}),
                None,
            )
            .unwrap()["seq"]
            .as_u64()
            .unwrap();
        take(
            &self.dir(),
            "session",
            &run,
            seq,
            Phase::Before,
            &self.roots,
        )
        .await;
        journal
            .append(
                &run,
                json!({"type":"tool_intent","toolCallId":format!("call-{run}"),"name":tool}),
                None,
            )
            .unwrap();
        work(&self.roots[0]);
        let seq = journal
            .append(
                &run,
                json!({"type":"turn_ended","status":"completed"}),
                None,
            )
            .unwrap()["seq"]
            .as_u64()
            .unwrap();
        take(&self.dir(), "session", &run, seq, Phase::After, &self.roots).await;
        run
    }
    async fn preview(&self, run: &str) -> Value {
        self.native()
            .checkpoints
            .preview_workspace(self.native(), &self.cwd, "session", run, &self.roots)
            .await
            .unwrap()
    }
    async fn restore(&self, preview: &Value) -> Value {
        self.native()
            .checkpoints
            .restore(
                self.native(),
                &self.cwd,
                "session",
                preview["previewId"].as_str().unwrap(),
                &self.roots,
            )
            .await
            .unwrap()
    }
    fn git_state(&self) -> Vec<Vec<u8>> {
        let top = self.project.path().join(".git");
        [
            "index",
            "HEAD",
            "refs/heads/master",
            "refs/heads/main",
            "refs/stash",
        ]
        .iter()
        .map(|name| std::fs::read(top.join(name)).unwrap_or_default())
        .collect()
    }
}
fn listed(preview: &Value) -> Vec<String> {
    let mut names: Vec<String> = preview["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            Path::new(file["path"].as_str().unwrap())
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_restore_undoes_what_a_command_changed_byte_for_byte_and_leaves_git_alone() {
    let mut chat = Fixture::repository();
    std::fs::write(chat.path("ignored.txt"), "mine").unwrap();
    let untouched = chat.git_state();
    let run = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("tracked.txt"), "rewritten by sed\n").unwrap();
            std::fs::remove_file(root.join("gone.txt")).unwrap();
            std::fs::create_dir_all(root.join("generated/deep")).unwrap();
            std::fs::write(root.join("generated/deep/out.bin"), [0u8, 1, 2, 3]).unwrap();
            std::fs::write(root.join("ignored.txt"), "changed but ignored").unwrap();
        })
        .await;

    let rows = chat
        .native()
        .checkpoints
        .get(chat.native(), &chat.cwd, "session", &chat.roots)
        .unwrap();
    assert_eq!(rows["checkpoints"][0]["commandFileCount"], 3);
    assert_eq!(rows["checkpoints"][0]["fileCount"], 0);

    let preview = chat.preview(&run).await;
    assert_eq!(preview["canRestore"], true, "{preview}");
    assert_eq!(preview["commandChangesExcluded"], false);
    assert_eq!(listed(&preview), ["gone.txt", "out.bin", "tracked.txt"]);
    let files = preview["files"].as_array().unwrap();
    let row = |name: &str| {
        files
            .iter()
            .find(|file| file["path"].as_str().unwrap().ends_with(name))
            .unwrap()
    };
    assert_eq!(row("out.bin")["action"], "delete");
    assert_eq!(row("out.bin")["binary"], true);
    assert_eq!(row("tracked.txt")["source"], "command");
    assert_eq!(row("tracked.txt")["afterText"], "one\r\ntwo\r\n");
    assert_eq!(
        preview["workspaceSnapshot"]["roots"][0]["status"],
        "captured"
    );
    // A preview writes nothing.
    assert_eq!(chat.read("tracked.txt"), b"rewritten by sed\n");

    let done = chat.restore(&preview).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(
        chat.read("tracked.txt"),
        b"one\r\ntwo\r\n",
        "the exact bytes"
    );
    assert_eq!(chat.read("gone.txt"), b"still here\n");
    assert!(!chat.path("generated/deep/out.bin").exists());
    assert_eq!(chat.read("ignored.txt"), b"changed but ignored");
    assert_eq!(chat.git_state(), untouched, "index, HEAD and refs");
    assert_eq!(git(&chat.roots[0], &["status", "--porcelain"]), "");

    // Nothing is left to do, and the restore is not taken for a change between turns.
    let again = chat.preview(&run).await;
    assert_eq!(again["files"], json!([]), "{again}");
    assert_eq!(again["conflicts"], json!([]));
}

#[tokio::test]
async fn a_file_changed_after_the_turn_ended_is_a_conflict_and_nothing_is_written() {
    let mut chat = Fixture::repository();
    let run = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("tracked.txt"), "by the command").unwrap();
        })
        .await;
    std::fs::write(chat.path("tracked.txt"), "by the user afterwards").unwrap();
    let preview = chat.preview(&run).await;
    assert_eq!(preview["canRestore"], false);
    assert!(
        preview["conflicts"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("after the last turn ended"),
        "{preview}"
    );
    assert!(preview["previewId"].is_string());
    assert!(chat
        .native()
        .checkpoints
        .restore(
            chat.native(),
            &chat.cwd,
            "session",
            preview["previewId"].as_str().unwrap(),
            &chat.roots
        )
        .await
        .is_err());
    assert_eq!(chat.read("tracked.txt"), b"by the user afterwards");
}

#[tokio::test]
async fn a_file_the_user_made_between_turns_is_never_deleted() {
    let mut chat = Fixture::repository();
    let first = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("a.txt"), "by the first turn").unwrap();
        })
        .await;
    std::fs::write(chat.path("mine.txt"), "made by the user").unwrap();
    let second = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("b.txt"), "by the second turn").unwrap();
        })
        .await;
    for run in [&first, &second] {
        let preview = chat.preview(run).await;
        assert!(
            !listed(&preview).contains(&"mine.txt".to_owned()),
            "{preview}"
        );
    }
    let preview = chat.preview(&first).await;
    assert_eq!(listed(&preview), ["a.txt", "b.txt"]);
    assert_eq!(chat.restore(&preview).await["status"], "completed");
    assert!(!chat.path("a.txt").exists());
    assert!(!chat.path("b.txt").exists());
    assert_eq!(chat.read("mine.txt"), b"made by the user");
}

#[tokio::test]
async fn a_file_changed_in_the_gap_and_again_by_a_later_turn_is_a_conflict() {
    let mut chat = Fixture::repository();
    let first = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("tracked.txt"), "first").unwrap();
        })
        .await;
    std::fs::write(chat.path("tracked.txt"), "the user's").unwrap();
    chat.turn("run_command", |root| {
        std::fs::write(root.join("other.txt"), "second").unwrap();
    })
    .await;
    let preview = chat.preview(&first).await;
    assert_eq!(preview["canRestore"], false, "{preview}");
    assert!(preview["conflicts"][0]["reason"]
        .as_str()
        .unwrap()
        .contains("between turns"));
    assert_eq!(chat.read("tracked.txt"), b"the user's");
}

#[tokio::test]
async fn a_turn_without_commands_does_not_take_the_users_edit_for_its_own() {
    let mut chat = Fixture::repository();
    let run = chat
        .turn("read_file", |root| {
            std::fs::write(root.join("tracked.txt"), "typed in the editor").unwrap();
        })
        .await;
    let preview = chat.preview(&run).await;
    assert_eq!(preview["files"], json!([]), "{preview}");
    assert_eq!(chat.read("tracked.txt"), b"typed in the editor");
}

#[tokio::test]
async fn an_untracked_file_over_the_limit_is_named_and_kept() {
    let mut chat = Fixture::repository();
    let big = vec![b'x'; 2 * 1024 * 1024 + 1];
    std::fs::write(chat.path("big.dat"), &big).unwrap();
    let run = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("big.dat"), b"small now").unwrap();
            std::fs::write(root.join("tracked.txt"), b"changed").unwrap();
        })
        .await;
    let preview = chat.preview(&run).await;
    assert_eq!(listed(&preview), ["tracked.txt"], "{preview}");
    let coverage = &preview["workspaceSnapshot"]["roots"][0];
    assert_eq!(coverage["skipped"][0]["path"], "big.dat");
    assert_eq!(coverage["skipped"][0]["reason"], "too_large");
    assert_eq!(chat.restore(&preview).await["status"], "completed");
    assert_eq!(chat.read("big.dat"), b"small now", "a skipped file is left");
}

#[tokio::test]
async fn a_folder_outside_git_is_reported_and_restore_works_as_before() {
    let mut chat = Fixture::in_folder(tempfile::tempdir().unwrap());
    let run = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("x.txt"), "by a command").unwrap();
        })
        .await;
    let preview = chat.preview(&run).await;
    assert_eq!(preview["files"], json!([]));
    assert_eq!(preview["commandChangesExcluded"], true);
    assert_eq!(
        preview["workspaceSnapshot"]["roots"][0]["status"],
        "not_git"
    );
    assert!(chat.dir().join("checkpoints/snapshots").is_dir());
    assert!(!chat.dir().join("checkpoints/workspace").exists());
}

#[tokio::test]
async fn a_subfolder_of_a_repository_is_its_own_root() {
    let project = tempfile::tempdir().unwrap();
    git(project.path(), &["init", "-q"]);
    std::fs::create_dir(project.path().join("sub")).unwrap();
    std::fs::write(project.path().join("outer.txt"), "outside the root").unwrap();
    std::fs::write(project.path().join("sub/inner.txt"), "inner").unwrap();
    git(project.path(), &["add", "."]);
    git(project.path(), &["commit", "-q", "-m", "first"]);
    let mut chat = Fixture::in_folder(project);
    chat.roots = paths::canonical_roots(&[chat.project.path().join("sub")]).unwrap();
    let run = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("inner.txt"), "changed").unwrap();
            std::fs::write(root.parent().unwrap().join("outer.txt"), "changed too").unwrap();
        })
        .await;
    let preview = chat.preview(&run).await;
    assert_eq!(listed(&preview), ["inner.txt"], "{preview}");
    assert_eq!(chat.restore(&preview).await["status"], "completed");
    assert_eq!(chat.read("inner.txt"), b"inner");
    assert_eq!(
        std::fs::read(chat.project.path().join("outer.txt")).unwrap(),
        b"changed too",
        "outside the root stays outside"
    );
}

#[tokio::test]
async fn a_snapshot_out_of_time_gives_up_with_a_note_and_stops_trying() {
    let chat = Fixture::repository();
    chat.native().store.open(&chat.cwd, "session").unwrap();
    let dir = chat.dir();
    for seq in 0..3 {
        take_for_test(
            &dir,
            "session",
            "slow",
            seq,
            Phase::Before,
            &chat.roots,
            Duration::ZERO,
        )
        .await;
    }
    let snapshots = read_snapshots(&dir);
    let statuses: Vec<Value> = snapshots
        .iter()
        .map(|s| serde_json::to_value(s).unwrap()["roots"][0]["status"].clone())
        .collect();
    assert_eq!(statuses, vec![json!("timed_out"); 3]);
    // The next try does not even start, however long it could take.
    take(&dir, "session", "slow", 4, Phase::Before, &chat.roots).await;
    let last = serde_json::to_value(read_snapshots(&dir).last().unwrap()).unwrap();
    assert_eq!(last["roots"][0]["status"], "too_slow");
}

#[tokio::test]
async fn pruning_keeps_the_newest_turns_restores_them_and_says_so() {
    let mut chat = Fixture::repository();
    let mut runs = vec![];
    for turn in 0..4 {
        runs.push(
            chat.turn("run_command", move |root| {
                std::fs::write(root.join("counter.txt"), format!("turn {turn}")).unwrap();
            })
            .await,
        );
    }
    let event = prune_for_test(&chat.dir(), &chat.roots, 3, 2)
        .await
        .unwrap();
    assert_eq!(event["type"], "workspace_snapshot_pruned");
    assert_eq!(event["runs"], json!([runs[0], runs[1]]));
    assert_eq!(event["reason"], "turns");

    let gone = chat.preview(&runs[0]).await;
    assert_eq!(gone["workspaceSnapshot"]["roots"][0]["status"], "none");

    let kept = chat.preview(&runs[2]).await;
    assert_eq!(listed(&kept), ["counter.txt"], "{kept}");
    assert_eq!(chat.restore(&kept).await["status"], "completed");
    assert_eq!(chat.read("counter.txt"), b"turn 1");

    // The store still works after its objects were pruned.
    let later = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("counter.txt"), "again").unwrap();
        })
        .await;
    let preview = chat.preview(&later).await;
    assert_eq!(
        chat.restore(&preview).await["status"],
        "completed",
        "{preview}"
    );
    assert_eq!(chat.read("counter.txt"), b"turn 1");
}

/// Pruning read the records it could and took a tree only an unread record named for unused, so a
/// kept turn lost the objects of a file only its snapshot held. A pass with an unread record now
/// removes nothing, and once the record reads again that file is restored.
#[tokio::test]
async fn pruning_removes_nothing_while_a_kept_snapshots_record_cannot_be_read() {
    let mut chat = Fixture::repository();
    for turn in 0..2 {
        chat.turn("run_command", move |root| {
            std::fs::write(root.join("counter.txt"), format!("turn {turn}")).unwrap();
        })
        .await;
    }
    chat.turn("run_command", |root| {
        std::fs::write(root.join("only.txt"), "bytes only the snapshots hold").unwrap();
    })
    .await;
    let removing = chat
        .turn("run_command", |root| {
            std::fs::remove_file(root.join("only.txt")).unwrap();
        })
        .await;
    let dir = chat.dir();
    // The opening snapshot of the newest turn, the one its restore reads `only.txt` from.
    let opening = read_snapshots(&dir)
        .iter()
        .map(|snapshot| serde_json::to_value(snapshot).unwrap())
        .find(|snapshot| snapshot["runId"] == removing && snapshot["phase"] == "before")
        .unwrap();
    let record = dir
        .join("checkpoints/snapshots")
        .join(format!("{}.json", opening["snapshotId"].as_str().unwrap()));
    let away = dir.join("checkpoints/opening.away");
    std::fs::rename(&record, &away).unwrap();
    // Something that is there and cannot be read as a file, for one pass.
    std::fs::create_dir(&record).unwrap();
    let unread_pass = prune_for_test(&dir, &chat.roots, 3, 1).await;
    std::fs::remove_dir(&record).unwrap();
    std::fs::rename(&away, &record).unwrap();

    // Read again, the next pass prunes as usual and keeps what the newest turn needs.
    let read_pass = prune_for_test(&dir, &chat.roots, 3, 1).await;
    let preview = chat.preview(&removing).await;
    assert_eq!(preview["canRestore"], true, "{preview}");
    assert_eq!(listed(&preview), ["only.txt"]);
    assert_eq!(chat.restore(&preview).await["status"], "completed");
    assert_eq!(chat.read("only.txt"), b"bytes only the snapshots hold");
    assert!(
        unread_pass.is_none(),
        "nothing is pruned while a record cannot be read: {unread_pass:?}"
    );
    let event = read_pass.unwrap();
    assert_eq!(event["runs"].as_array().unwrap().len(), 3, "{event}");

    // Bytes that are no record never read again: they are set aside, kept, and the pass after
    // that prunes without them.
    let mut chat = Fixture::repository();
    let first = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("counter.txt"), "first").unwrap();
        })
        .await;
    chat.turn("run_command", |root| {
        std::fs::write(root.join("counter.txt"), "second").unwrap();
    })
    .await;
    let dir = chat.dir();
    let closing = read_snapshots(&dir)
        .iter()
        .map(|snapshot| serde_json::to_value(snapshot).unwrap())
        .find(|snapshot| snapshot["runId"] == first && snapshot["phase"] == "after")
        .unwrap();
    let record = dir
        .join("checkpoints/snapshots")
        .join(format!("{}.json", closing["snapshotId"].as_str().unwrap()));
    std::fs::write(&record, b"{\"schemaVersion\":1,").unwrap();
    assert!(prune_for_test(&dir, &chat.roots, 1, 1).await.is_none());
    let mut aside = record.clone().into_os_string();
    aside.push(".bad");
    assert_eq!(std::fs::read(&aside).unwrap(), b"{\"schemaVersion\":1,");
    assert!(!record.exists());
    let event = prune_for_test(&dir, &chat.roots, 1, 1).await.unwrap();
    assert_eq!(event["runs"], json!([first]));
}

#[tokio::test]
async fn deleting_the_chat_folder_removes_the_read_only_objects_too() {
    let mut chat = Fixture::repository();
    chat.turn("run_command", |root| {
        std::fs::write(root.join("made.txt"), "bytes only the store holds").unwrap();
    })
    .await;
    let dir = chat.dir();
    assert!(dir.join("checkpoints/workspace").is_dir());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!dir.exists());
}

#[tokio::test]
async fn the_snapshot_answers_for_a_file_a_command_changed_after_the_agent_edited_it() {
    let mut chat = Fixture::repository();
    let run = chat
        .turn("run_command", |root| {
            std::fs::write(root.join("tracked.txt"), "formatted").unwrap();
        })
        .await;
    // The ledger's own record of an edit in the same turn, which the command then changed again.
    let dir = chat.dir();
    let before = FileState::from_bytes(
        &dir,
        &chat.path("tracked.txt"),
        Some(b"one\r\ntwo\r\n"),
        Some(crate::search::fs::stamp(&chat.path("tracked.txt")).unwrap()),
    )
    .unwrap();
    let after = FileState::from_bytes(
        &dir,
        &chat.path("tracked.txt"),
        Some(b"edited by the tool"),
        Some(crate::search::fs::stamp(&chat.path("tracked.txt")).unwrap()),
    )
    .unwrap();
    let mutation = Mutation {
        schema_version: 1,
        mutation_id: uuid::Uuid::new_v4().to_string(),
        session_id: "session".into(),
        run_id: run.clone(),
        tool_call_id: "call".into(),
        turn_seq: 1,
        intent_seq: 2,
        canonical_root: chat.roots[0].clone(),
        relative_path: "tracked.txt".into(),
        before,
        after,
        state: "applied".into(),
        changed: false,
    };
    write_json(
        &dir.join("checkpoints/mutations")
            .join(format!("{}.json", mutation.mutation_id)),
        &mutation,
    )
    .unwrap();
    let preview = chat.preview(&run).await;
    assert_eq!(preview["canRestore"], true, "{preview}");
    assert_eq!(listed(&preview), ["tracked.txt"]);
    assert_eq!(preview["files"][0]["source"], "command");
    assert_eq!(chat.restore(&preview).await["status"], "completed");
    assert_eq!(chat.read("tracked.txt"), b"one\r\ntwo\r\n");
}

/// The snapshot records of a chat, as they are on disk.
fn snapshot_records(dir: &Path) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(dir.join("checkpoints/snapshots")) else {
        return vec![];
    };
    entries
        .flatten()
        .filter_map(|entry| serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok())
        .collect()
}

#[test]
fn only_a_tool_that_leaves_the_files_alone_runs_before_the_opening_snapshot() {
    for reads in [
        "list_files",
        "read_file",
        "search_files",
        "search_code",
        "list_symbols",
        "find_definitions",
        "find_references",
        "map_project",
        "git_status",
        "git_diff",
        "git_log",
        "web_search",
        "web_fetch",
        "ask_user",
    ] {
        assert!(!changes_files(reads), "{reads}");
    }
    // Everything else waits, and so does a tool this list has never heard of.
    for changes in [
        "edit_file",
        "write_file",
        "apply_patch",
        "run_command",
        "start_process",
        "git_add",
        "git_commit",
        "git_switch",
        "delegate_task",
        "apply_task_result",
        "merge_task_results",
        "mcp_0123",
        "a_tool_added_later",
    ] {
        assert!(changes_files(changes), "{changes}");
    }
}

#[tokio::test]
async fn an_opening_snapshot_taken_beside_the_turn_is_there_once_it_is_waited_for() {
    let chat = Fixture::repository();
    let opening = Opening::default();
    // Nothing was started: there is nothing to wait for.
    let running = std::sync::atomic::AtomicBool::new(false);
    opening.taken(&running).await.unwrap();
    assert!(snapshot_records(&chat.dir()).is_empty());

    opening.start(
        chat.dir(),
        "session".into(),
        "run-1".into(),
        1,
        chat.roots.clone(),
    );
    opening.taken(&running).await.unwrap();
    let records = snapshot_records(&chat.dir());
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["runId"], "run-1");
    assert_eq!(records[0]["phase"], "before");
    assert_eq!(records[0]["roots"][0]["status"], "captured");
    // A second wait and the end of the turn find it done.
    opening.taken(&running).await.unwrap();
    opening.close(false).await;
    assert_eq!(snapshot_records(&chat.dir()).len(), 1);
}

#[tokio::test]
async fn a_turn_that_only_read_has_its_opening_snapshot_at_its_end() {
    let chat = Fixture::repository();
    let opening = Opening::default();
    opening.start(
        chat.dir(),
        "session".into(),
        "run-1".into(),
        1,
        chat.roots.clone(),
    );
    opening.close(false).await;
    let records = snapshot_records(&chat.dir());
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["phase"], "before");
    // So the closing snapshot has an opening one to close.
    take(
        &chat.dir(),
        "session",
        "run-1",
        2,
        Phase::After,
        &chat.roots,
    )
    .await;
    assert_eq!(snapshot_records(&chat.dir()).len(), 2);
}

#[tokio::test]
async fn a_stopped_turn_drops_an_opening_snapshot_nothing_waited_for() {
    let chat = Fixture::repository();
    let stopped = std::sync::atomic::AtomicBool::new(true);

    // Stopped while a tool that changes files waited for it.
    let opening = Opening::default();
    opening.start(
        chat.dir(),
        "session".into(),
        "run-1".into(),
        1,
        chat.roots.clone(),
    );
    assert_eq!(opening.taken(&stopped).await.unwrap_err(), "Cancelled");
    assert!(snapshot_records(&chat.dir()).is_empty());

    // Stopped before any tool waited for it.
    opening.start(
        chat.dir(),
        "session".into(),
        "run-2".into(),
        2,
        chat.roots.clone(),
    );
    opening.close(true).await;
    assert!(snapshot_records(&chat.dir()).is_empty());
    // A turn with no opening snapshot has none to close.
    take(
        &chat.dir(),
        "session",
        "run-2",
        3,
        Phase::After,
        &chat.roots,
    )
    .await;
    assert!(snapshot_records(&chat.dir()).is_empty());
}
