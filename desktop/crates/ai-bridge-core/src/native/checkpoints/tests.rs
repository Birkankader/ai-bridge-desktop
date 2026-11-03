use super::*;
use crate::{
    native::tools::{PreparedTool, ToolContext, ToolExecutor},
    testing::TestRig,
};

struct Fixture {
    rig: TestRig,
    project: tempfile::TempDir,
    cwd: String,
    roots: Vec<PathBuf>,
}
impl Fixture {
    fn new() -> Self {
        let rig = TestRig::new();
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path().to_string_lossy().into_owned();
        let roots = paths::canonical_roots(&[project.path().into()]).unwrap();
        let mut journal = rig.services.native.store.open(&cwd, "session").unwrap();
        journal
            .append(
                "run",
                json!({"type":"turn_started","messageId":"user","content":"edit dirty work"}),
                None,
            )
            .unwrap();
        drop(journal);
        Self {
            rig,
            project,
            cwd,
            roots,
        }
    }
    fn native(&self) -> &NativeRuntime {
        &self.rig.services.native
    }
    fn dir(&self) -> PathBuf {
        self.native().store.directory(&self.cwd, "session").unwrap()
    }
    async fn write(&self, run: &str, name: &str, text: &str) {
        self.try_write(run, name, text).await.unwrap();
    }
    async fn try_write(&self, run: &str, name: &str, text: &str) -> Result<Value, String> {
        self.write_formatted(run, name, text, None).await
    }
    async fn write_formatted(
        &self,
        run: &str,
        name: &str,
        text: &str,
        formatter: Option<crate::native::formatter::Rule>,
    ) -> Result<Value, String> {
        let mut journal = self.native().store.open(&self.cwd, "session").unwrap();
        let turn_seq = if run == "run" {
            1
        } else {
            journal
                .append(
                    run,
                    json!({"type":"turn_started","messageId":run,"content":"later"}),
                    None,
                )
                .unwrap()["seq"]
                .as_u64()
                .unwrap()
        };
        let intent_seq = journal
            .append(
                run,
                json!({"type":"tool_intent","toolCallId":uuid::Uuid::new_v4().to_string()}),
                None,
            )
            .unwrap()["seq"]
            .as_u64()
            .unwrap();
        drop(journal);
        let context = ToolContext {
            roots: self.roots.clone(),
            isolated_worktree: false,
            session_id: "session".into(),
            run_id: run.into(),
            tool_call_id: format!("call-{intent_seq}"),
            plan_mode: false,
            cancelled: Arc::new(AtomicBool::new(false)),
            output_dir: self.dir().join("output"),
            credential_env: None,
            command_env: Vec::new(),
            toolchain_home: None,
            skills_dir: self.dir().join("skills"),
            touched_dirs: Default::default(),
            checkpoint: Some(MutationContext {
                dir: self.dir(),
                session_id: "session".into(),
                run_id: run.into(),
                tool_call_id: format!("call-{intent_seq}"),
                turn_seq,
                intent_seq,
            }),
            processes: None,
            journal_emitter: None,
            on_process_change: None,
            web_search: None,
            force_card: false,
            formatter,
            command_sandbox: true,
        };
        let PreparedTool::Action(action) = ToolExecutor::new()
            .prepare(&context, "write_file", &json!({"path":name,"content":text}))
            .await
            .unwrap()
        else {
            panic!()
        };
        ToolExecutor::new().execute(&context, *action).await
    }
    fn preview(&self, run: &str) -> Value {
        self.native()
            .checkpoints
            .preview(self.native(), &self.cwd, "session", run, &self.roots)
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
}

fn inject(dir: &Path, name: &str) {
    std::fs::create_dir_all(dir.join("checkpoints")).unwrap();
    std::fs::write(dir.join("checkpoints").join(format!(".fail-{name}")), "").unwrap();
}

#[tokio::test]
async fn native_checkpoint_sync_failures_leave_workspace_unchanged_and_post_install_is_fatal() {
    for point in ["blob-sync", "manifest-sync"] {
        let f = Fixture::new();
        std::fs::write(f.project.path().join("file"), "dirty").unwrap();
        inject(&f.dir(), point);
        assert!(f.try_write("run", "file", "native").await.is_err());
        assert_eq!(
            std::fs::read_to_string(f.project.path().join("file")).unwrap(),
            "dirty"
        );
    }
    for point in ["after-install", "applied-receipt"] {
        let f = Fixture::new();
        std::fs::write(f.project.path().join("file"), "dirty").unwrap();
        inject(&f.dir(), point);
        assert!(f
            .try_write("run", "file", "native")
            .await
            .unwrap_err()
            .starts_with("CHECKPOINT_FATAL:"));
        assert_eq!(
            std::fs::read_to_string(f.project.path().join("file")).unwrap(),
            "native"
        );
        let reloaded = Checkpoints::new(&f.rig.paths);
        reloaded
            .reconcile(f.native(), &f.cwd, "session", &f.roots)
            .unwrap();
        let preview = reloaded
            .preview(f.native(), &f.cwd, "session", "run", &f.roots)
            .unwrap();
        assert_eq!(preview["canRestore"], true, "{preview}");
        assert_eq!(
            reloaded
                .restore(
                    f.native(),
                    &f.cwd,
                    "session",
                    preview["previewId"].as_str().unwrap(),
                    &f.roots
                )
                .await
                .unwrap()["status"],
            "completed"
        );
    }
}
#[tokio::test]
async fn a_recorded_edit_is_revertible_and_refused_after_a_later_change() {
    let f = Fixture::new();
    std::fs::write(f.project.path().join("file"), "base").unwrap();
    f.write("run", "file", "one").await;
    f.write("run2", "file", "two").await;
    let preview = f
        .native()
        .preview_revert(&f.cwd, "session", &f.roots, "file")
        .unwrap();
    assert_eq!(preview["canRevert"], true, "{preview}");
    assert_eq!(preview["hunks"].as_array().unwrap().len(), 1);
    // A later change outside the agent makes the recorded result no longer current.
    std::fs::write(f.project.path().join("file"), "outside").unwrap();
    let changed = f
        .native()
        .preview_revert(&f.cwd, "session", &f.roots, "file")
        .unwrap();
    assert_eq!(changed["canRevert"], false, "{changed}");
    let id = preview["previewId"].as_str().unwrap().to_owned();
    assert!(f
        .native()
        .apply_revert(&f.cwd, "session", &f.roots, &id, Vec::new())
        .await
        .is_err());
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("file")).unwrap(),
        "outside"
    );
    // Restored to the state before the first edit once the file matches again.
    std::fs::write(f.project.path().join("file"), "two").unwrap();
    let fresh = f
        .native()
        .preview_revert(&f.cwd, "session", &f.roots, "file")
        .unwrap();
    let id = fresh["previewId"].as_str().unwrap().to_owned();
    let result = f
        .native()
        .apply_revert(&f.cwd, "session", &f.roots, &id, Vec::new())
        .await
        .unwrap();
    assert_eq!(result["status"], "reverted");
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("file")).unwrap(),
        "base"
    );
    // The revert is a checkpointed mutation, so it is restorable like any native edit.
    let records = f.native().store.read(&f.cwd, "session").unwrap();
    assert!(records.iter().any(|record| {
        record["event"]["type"] == "native_apply" && record["event"]["kind"] == "file_revert"
    }));
}

#[tokio::test]
async fn native_checkpoint_restore_failure_rolls_back_prefix_and_allows_future_rewind() {
    let f = Fixture::new();
    std::fs::write(f.project.path().join("a"), "dirty a").unwrap();
    std::fs::write(f.project.path().join("b"), "dirty b").unwrap();
    f.write("run", "a", "native a").await;
    f.write("run", "b", "native b").await;
    let preview = f.preview("run");
    inject(&f.dir(), "restore-after-install");
    let result = f.restore(&preview).await;
    assert_eq!(result["status"], "failed", "{result}");
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("a")).unwrap(),
        "native a"
    );
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("b")).unwrap(),
        "native b"
    );
    let again = f.preview("run");
    assert_eq!(again["canRestore"], true, "{again}");
    assert_eq!(f.restore(&again).await["status"], "completed");
}
#[tokio::test]
async fn native_checkpoint_commit_before_notice_is_reconciled_once_without_replay() {
    let f = Fixture::new();
    std::fs::write(f.project.path().join("file"), "dirty").unwrap();
    f.write("run", "file", "native").await;
    let preview = f.preview("run");
    inject(&f.dir(), "restore-committed");
    assert!(f
        .native()
        .checkpoints
        .restore(
            f.native(),
            &f.cwd,
            "session",
            preview["previewId"].as_str().unwrap(),
            &f.roots
        )
        .await
        .is_err());
    let reloaded = Checkpoints::new(&f.rig.paths);
    for _ in 0..2 {
        reloaded
            .reconcile(f.native(), &f.cwd, "session", &f.roots)
            .unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("file")).unwrap(),
        "dirty"
    );
    let records = f.native().store.read(&f.cwd, "session").unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "checkpoint_restore_finished")
            .count(),
        1
    );
}

fn interrupted_restore(f: &Fixture) -> String {
    let mutation = read_manifests::<Mutation>(&f.dir(), "mutations")
        .unwrap()
        .pop()
        .unwrap();
    let path = mutation.path().unwrap();
    let target = mutation.before;
    let stage = files::stage(
        &path,
        &target.bytes(&f.dir()).unwrap().unwrap(),
        target.permissions(),
    )
    .unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let r = Restore {
        schema_version: 1,
        restore_id: id.clone(),
        session_id: "session".into(),
        checkpoint_id: "run".into(),
        journal_seq: journal_seq(&f.native().store.read(&f.cwd, "session").unwrap()),
        roots: f.roots.clone(),
        state: "prepared".into(),
        files: vec![RestoreFile {
            path: path.clone(),
            attempted: true,
            original: FileState::capture(&f.dir(), &path).unwrap(),
            target,
            staged_identity: Some(stage.stamp.clone()),
            applied_state: None,
            rollback_staged_identity: None,
            rollback_state: None,
            status: "installing".into(),
            snapshot: false,
        }],
        notice_recorded: false,
        error: None,
    };
    r.save(&f.dir()).unwrap();
    files::install(&stage, &path, false).unwrap();
    id
}

#[tokio::test]
async fn native_checkpoint_restart_classifies_staged_identity_and_verified_undo_retains_snapshots()
{
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let id = interrupted_restore(&f);
    let reloaded = Checkpoints::new(&f.rig.paths);
    let recovery = reloaded
        .get(f.native(), &f.cwd, "session", &f.roots)
        .unwrap();
    assert_eq!(recovery["recovery"]["files"][0]["status"], "restored");
    assert!(reloaded.reserve_run("another", &f.roots).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "dirty");
    let undo = reloaded
        .resolve(f.native(), &f.cwd, "session", &id, "rollback", &f.roots)
        .await
        .unwrap();
    assert_eq!(undo["status"], "cancelled", "{undo}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "native");
    assert_eq!(
        reloaded
            .preview(f.native(), &f.cwd, "session", "run", &f.roots)
            .unwrap()["canRestore"],
        true
    );
    assert!(f.dir().join("checkpoints/blobs").is_dir());
}

#[tokio::test]
async fn native_checkpoint_recovery_never_overwrites_a_new_external_edit_and_keep_current_notifies()
{
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let id = interrupted_restore(&f);
    std::fs::write(&path, "user work after crash").unwrap();
    let reloaded = Checkpoints::new(&f.rig.paths);
    let undo = reloaded
        .resolve(f.native(), &f.cwd, "session", &id, "rollback", &f.roots)
        .await
        .unwrap();
    assert_eq!(undo["status"], "recovery_required");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "user work after crash"
    );
    let kept = reloaded
        .resolve(f.native(), &f.cwd, "session", &id, "keep_current", &f.roots)
        .await
        .unwrap();
    assert_eq!(kept["status"], "completed");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "user work after crash"
    );
    assert!(reloaded.reserve_run("another", &f.roots).is_ok());
    let records = f.native().store.read(&f.cwd, "session").unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "checkpoint_restore_finished")
            .count(),
        2
    );
    assert!(records.last().unwrap()["event"]["message"]
        .as_str()
        .unwrap()
        .contains("resolved"));
}

#[tokio::test]
async fn native_checkpoint_cancel_before_first_write_is_durable_and_does_not_change_identity() {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let preview = f.preview("run");
    let id = preview["previewId"].as_str().unwrap();
    let before = crate::search::fs::stamp(&path).unwrap();
    let (restore, cancelled) = tokio::join!(
        f.native()
            .checkpoints
            .restore(f.native(), &f.cwd, "session", id, &f.roots),
        async {
            loop {
                if lock(&f.native().checkpoints.cancels).contains_key(&format!("session/{id}")) {
                    break;
                }
                tokio::task::yield_now().await;
            }
            f.native().checkpoints.cancel("session", id).unwrap()
        }
    );
    assert_eq!(cancelled["status"], "cancelling");
    let result = restore.unwrap();
    assert_eq!(result["status"], "cancelled", "{result}");
    assert_eq!(crate::search::fs::stamp(&path).unwrap(), before);
    assert_eq!(f.preview("run")["canRestore"], true);
}

#[tokio::test]
async fn native_checkpoint_utf16_endianness_and_existing_empty_file_survive_roundtrip() {
    for bytes in [
        vec![0xff, 0xfe, b'x', 0, 13, 0, 10, 0],
        vec![0xfe, 0xff, 0, b'x', 0, 13, 0, 10],
        vec![],
    ] {
        let f = Fixture::new();
        let path = f.project.path().join("file");
        std::fs::write(&path, &bytes).unwrap();
        f.write("run", "file", "updated").await;
        let preview = f.preview("run");
        assert_eq!(preview["files"][0]["action"], "modify");
        assert_eq!(f.restore(&preview).await["status"], "completed");
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}

#[tokio::test]
async fn native_checkpoint_rollback_receipt_rejects_external_write_and_never_folds_it_as_owned() {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let preview = f.preview("run");
    inject(&f.dir(), "restore-after-install");
    std::fs::write(
        f.dir().join("checkpoints/.tamper-rollback-receipt"),
        "external race",
    )
    .unwrap();
    let result = f.restore(&preview).await;
    assert_eq!(result["status"], "recovery_required", "{result}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "external race");
    let again = f.preview("run");
    assert_eq!(again["canRestore"], false);
    let persisted = read_manifests::<Restore>(&f.dir(), "restores")
        .unwrap()
        .pop()
        .unwrap();
    assert!(persisted.files[0].rollback_state.is_none());
}

#[tokio::test]
async fn native_checkpoint_two_uncertain_sessions_can_each_keep_current_without_deadlock() {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    inject(&f.dir(), "after-install");
    assert!(f.try_write("run", "file", "native").await.is_err());
    std::fs::write(&path, "external").unwrap();
    let mutation = read_manifests::<Mutation>(&f.dir(), "mutations")
        .unwrap()
        .pop()
        .unwrap();
    let mut other = mutation.clone();
    other.mutation_id = uuid::Uuid::new_v4().to_string();
    other.session_id = "other".into();
    let mut journal = f.native().store.open(&f.cwd, "other").unwrap();
    journal
        .append(
            "run",
            json!({"type":"turn_started","messageId":"other","content":"other"}),
            None,
        )
        .unwrap();
    drop(journal);
    let other_dir = f.native().store.directory(&f.cwd, "other").unwrap();
    for state in [&mutation.before, &mutation.after] {
        let bytes = state.bytes(&f.dir()).unwrap().unwrap();
        FileState::from_bytes(&other_dir, &path, Some(&bytes), state.stamp.clone()).unwrap();
    }
    write_json(
        &other_dir
            .join("checkpoints/mutations")
            .join(format!("{}.json", other.mutation_id)),
        &other,
    )
    .unwrap();
    assert_eq!(
        f.native()
            .checkpoints
            .resolve(
                f.native(),
                &f.cwd,
                "session",
                &mutation.mutation_id,
                "keep_current",
                &f.roots
            )
            .await
            .unwrap()["status"],
        "completed"
    );
    assert!(f
        .native()
        .checkpoints
        .reserve_run("next", &f.roots)
        .is_err());
    assert_eq!(
        f.native()
            .checkpoints
            .resolve(
                f.native(),
                &f.cwd,
                "other",
                &other.mutation_id,
                "keep_current",
                &f.roots
            )
            .await
            .unwrap()["status"],
        "completed"
    );
    assert!(f.native().checkpoints.reserve_run("next", &f.roots).is_ok());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "external");
}

#[tokio::test]
async fn native_checkpoint_keep_current_crash_intent_and_acknowledgment_reconcile_one_notice() {
    for point in ["resolution-intent", "resolution-acknowledged"] {
        let f = Fixture::new();
        let path = f.project.path().join("file");
        std::fs::write(&path, "dirty").unwrap();
        inject(&f.dir(), "after-install");
        assert!(f.try_write("run", "file", "native").await.is_err());
        std::fs::write(&path, "external").unwrap();
        let mutation = read_manifests::<Mutation>(&f.dir(), "mutations")
            .unwrap()
            .pop()
            .unwrap();
        inject(&f.dir(), point);
        assert!(f
            .native()
            .checkpoints
            .resolve(
                f.native(),
                &f.cwd,
                "session",
                &mutation.mutation_id,
                "keep_current",
                &f.roots
            )
            .await
            .is_err());
        let reloaded = Checkpoints::new(&f.rig.paths);
        let _operation = reloaded.reserve_run("session", &f.roots).unwrap();
        reloaded
            .reconcile(f.native(), &f.cwd, "session", &f.roots)
            .unwrap();
        drop(_operation);
        let retry = reloaded
            .resolve(
                f.native(),
                &f.cwd,
                "session",
                &mutation.mutation_id,
                "keep_current",
                &f.roots,
            )
            .await
            .unwrap();
        assert_eq!(retry["status"], "completed");
        let records = f.native().store.read(&f.cwd, "session").unwrap();
        let notices = records
            .iter()
            .filter(|r| r["event"]["type"] == "checkpoint_restore_finished")
            .collect::<Vec<_>>();
        assert_eq!(notices.len(), 1);
        assert!(notices[0]["event"]["message"]
            .as_str()
            .unwrap()
            .contains("file"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "external");
    }
}

#[tokio::test]
async fn native_checkpoint_cancel_midway_rolls_back_only_installed_prefix() {
    let f = Fixture::new();
    for name in ["a", "b"] {
        std::fs::write(f.project.path().join(name), format!("dirty {name}")).unwrap();
        f.write("run", name, &format!("native {name}")).await;
    }
    let preview = f.preview("run");
    let id = preview["previewId"].as_str().unwrap();
    let (result, _) = tokio::join!(
        f.native()
            .checkpoints
            .restore(f.native(), &f.cwd, "session", id, &f.roots),
        async {
            loop {
                let restores = read_manifests::<Restore>(&f.dir(), "restores").unwrap();
                if restores
                    .first()
                    .is_some_and(|r| r.files[0].applied_state.is_some())
                {
                    f.native().checkpoints.cancel("session", id).unwrap();
                    break;
                }
                tokio::task::yield_now().await;
            }
        }
    );
    assert_eq!(result.unwrap()["status"], "cancelled");
    for name in ["a", "b"] {
        assert_eq!(
            std::fs::read_to_string(f.project.path().join(name)).unwrap(),
            format!("native {name}")
        );
    }
    assert_eq!(f.preview("run")["canRestore"], true);
}
#[tokio::test]
async fn native_checkpoint_restores_dirty_exact_bytes_create_empty_and_repeated_rewind() {
    let f = Fixture::new();
    let path = f.project.path().join("dirty");
    let dirty = b"\xef\xbb\xbfdirty\r\nline\n";
    std::fs::write(&path, dirty).unwrap();
    f.write("run", "dirty", "first\nline").await;
    f.write("run", "dirty", "second").await;
    f.write("run", "created", "").await;
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], true, "{preview}");
    assert_eq!(preview["files"].as_array().unwrap().len(), 2);
    let result = f.restore(&preview).await;
    assert_eq!(result["status"], "completed");
    assert_eq!(std::fs::read(&path).unwrap(), dirty);
    assert!(!f.project.path().join("created").exists());
    assert_eq!(f.restore(&preview).await["status"], "completed");
    f.write("later", "dirty", "third").await;
    let again = f.preview("run");
    assert_eq!(again["canRestore"], true, "{again}");
    assert_eq!(f.restore(&again).await["status"], "completed");
    assert_eq!(std::fs::read(path).unwrap(), dirty);
    let records = f.native().store.read(&f.cwd, "session").unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| r["event"]["type"] == "checkpoint_restore_finished")
            .count(),
        2
    );
    assert!(store::messages(&records)
        .unwrap()
        .iter()
        .any(|m| m["role"] == "system"
            && m["content"]
                .as_str()
                .is_some_and(|s| s.contains("Workspace file restore"))));
}
#[tokio::test]
async fn native_checkpoint_rejects_external_gap_even_after_later_native_edit() {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native one").await;
    std::fs::write(&path, "user work").unwrap();
    f.write("later", "file", "native two").await;
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], false);
    assert!(preview["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["reason"].as_str().unwrap().contains("continuity")));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "native two");
}

#[tokio::test]
async fn native_checkpoint_same_bytes_external_rewrite_between_edits_breaks_signature_continuity() {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let old = crate::search::fs::stamp(&path).unwrap();
    std::fs::write(&path, "native").unwrap();
    let changed = crate::search::fs::stamp(&path).unwrap();
    assert_eq!(old.identity, changed.identity);
    assert_ne!(old.signature, changed.signature);
    f.write("later", "file", "next native").await;
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], false);
    assert!(preview["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["reason"].as_str().unwrap().contains("continuity")));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "next native");
}

#[tokio::test]
async fn native_checkpoint_prepared_reconciliation_receipt_cannot_adopt_intervening_external_bytes()
{
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    inject(&f.dir(), "after-install");
    assert!(f.try_write("run", "file", "native").await.is_err());
    let blob_count = std::fs::read_dir(f.dir().join("checkpoints/blobs"))
        .unwrap()
        .count();
    std::fs::write(
        f.dir().join("checkpoints/.tamper-mutation-receipt"),
        "external receipt race",
    )
    .unwrap();
    let rows = f
        .native()
        .checkpoints
        .get(f.native(), &f.cwd, "session", &f.roots)
        .unwrap();
    assert_eq!(rows["recovery"]["status"], "recovery_required");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "external receipt race"
    );
    assert_eq!(
        std::fs::read_dir(f.dir().join("checkpoints/blobs"))
            .unwrap()
            .count(),
        blob_count
    );
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], false);
}
#[tokio::test]
async fn native_checkpoint_preview_is_bound_to_journal_identity_roots_and_session() {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let preview = f.preview("run");
    let temp = f.project.path().join("replace");
    std::fs::write(&temp, "native").unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::rename(temp, &path).unwrap();
    assert_eq!(f.preview("run")["canRestore"], false);
    assert!(f
        .native()
        .checkpoints
        .restore(
            f.native(),
            &f.cwd,
            "session",
            preview["previewId"].as_str().unwrap(),
            &f.roots
        )
        .await
        .is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "native");
}
#[tokio::test]
async fn native_checkpoint_gate_preserves_parallel_turns_but_excludes_overlap_restores() {
    let f = Fixture::new();
    let gate = &f.native().checkpoints.gate;
    let first = gate.reserve("one", &f.roots, false, false).unwrap();
    let second = gate.reserve("two", &f.roots, false, false).unwrap();
    assert!(gate.reserve("one", &f.roots, false, false).is_err());
    assert!(gate.reserve("restore", &f.roots, true, false).is_err());
    drop(first);
    drop(second);
    let restore = gate.reserve("restore", &f.roots, true, false).unwrap();
    assert!(gate.reserve("other", &f.roots, false, false).is_err());
    drop(restore);
    assert!(gate.reserve("other", &f.roots, false, false).is_ok());
}
#[tokio::test]
async fn native_checkpoint_corrupt_snapshot_fails_before_writing() {
    let f = Fixture::new();
    f.write("run", "file", "native").await;
    let manifests = read_manifests::<Mutation>(&f.dir(), "mutations").unwrap();
    let blob = f.dir().join("checkpoints/blobs").join(format!(
        "{}.bin",
        manifests[0].after.sha256.as_ref().unwrap()
    ));
    std::fs::write(blob, b"corrupt").unwrap();
    assert!(f
        .native()
        .checkpoints
        .preview(f.native(), &f.cwd, "session", "run", &f.roots)
        .is_err());
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("file")).unwrap(),
        "native"
    );
}

#[tokio::test]
async fn native_checkpoint_existing_rollback_receipt_never_refreshes_its_signature_after_external_rewrite(
) {
    let f = Fixture::new();
    let path = f.project.path().join("file");
    std::fs::write(&path, "dirty").unwrap();
    f.write("run", "file", "native").await;
    let id = interrupted_restore(&f);
    let undone = f
        .native()
        .checkpoints
        .resolve(f.native(), &f.cwd, "session", &id, "rollback", &f.roots)
        .await
        .unwrap();
    assert_eq!(undone["status"], "cancelled");
    let mut restore = read_manifests::<Restore>(&f.dir(), "restores")
        .unwrap()
        .pop()
        .unwrap();
    let receipt = restore.files[0].rollback_state.clone().unwrap();
    restore.state = "recovery_required".into();
    restore.save(&f.dir()).unwrap();
    std::fs::write(&path, "native").unwrap();
    assert_ne!(
        crate::search::fs::stamp(&path).unwrap().signature,
        receipt.stamp.as_ref().unwrap().signature
    );
    let recovery = f
        .native()
        .checkpoints
        .get(f.native(), &f.cwd, "session", &f.roots)
        .unwrap();
    assert_eq!(recovery["recovery"]["files"][0]["status"], "conflicted");
    let retry = f
        .native()
        .checkpoints
        .resolve(f.native(), &f.cwd, "session", &id, "rollback", &f.roots)
        .await
        .unwrap();
    assert_eq!(retry["status"], "recovery_required");
    let saved = read_manifests::<Restore>(&f.dir(), "restores")
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(saved.files[0].rollback_state.as_ref().unwrap(), &receipt);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "native");
}

#[tokio::test]
async fn checkpoint_rows_and_previews_report_approved_commands_outside_coverage() {
    let f = Fixture::new();
    std::fs::write(f.project.path().join("file"), "dirty").unwrap();
    f.write("run", "file", "native").await;
    let mut journal = f.native().store.open(&f.cwd, "session").unwrap();
    journal.append("run", json!({"type":"tool_intent","toolCallId":"cmd-1","name":"run_command","arguments":{"command":"touch x"}}), None).unwrap();
    journal.append("run", json!({"type":"tool_result","toolCallId":"cmd-1","name":"run_command","content":{"exitCode":0},"isError":false}), None).unwrap();
    journal.append("run", json!({"type":"tool_intent","toolCallId":"cmd-2","name":"run_command","arguments":{"command":"touch y"}}), None).unwrap();
    journal.append("run", json!({"type":"tool_result","toolCallId":"cmd-2","name":"run_command","content":{"termination":"timeout"},"isError":true,"outcome":"unknown"}), None).unwrap();
    drop(journal);
    let page = f
        .native()
        .checkpoints
        .get(f.native(), &f.cwd, "session", &f.roots)
        .unwrap();
    assert_eq!(page["checkpoints"][0]["commandCount"], 2, "{page}");
    let preview = f.preview("run");
    assert_eq!(
        preview["commands"].as_array().unwrap().len(),
        2,
        "{preview}"
    );
    assert_eq!(preview["commands"][0]["outcome"], "success");
    assert_eq!(preview["commands"][1]["outcome"], "unknown");
    assert_eq!(preview["commandInspectionRequired"], true);
    assert_eq!(preview["commandChangesExcluded"], true);
}

fn formatter(command: &str, time_limit_ms: u64) -> crate::native::formatter::Rule {
    crate::native::formatter::Rule {
        extensions: vec![".txt".into()],
        command: command.into(),
        time_limit_ms,
    }
}

const REWRITE: &str = if cfg!(windows) {
    "Set-Content -NoNewline -LiteralPath $FILE -Value formatted"
} else {
    "printf formatted > $FILE"
};

#[tokio::test]
async fn a_formatted_file_is_what_the_ledger_records_and_restore_still_brings_back_the_old_one() {
    let f = Fixture::new();
    let path = f.project.path().join("file.txt");
    std::fs::write(&path, "original").unwrap();
    let result = f
        .write_formatted(
            "run",
            "file.txt",
            "edited",
            Some(formatter(REWRITE, 60_000)),
        )
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "formatted");
    assert_eq!(result["formatter"]["status"], "changed", "{result}");
    assert_eq!(result["writtenBytes"], "formatted".len());
    assert_eq!(result["sha256"], files::hash(b"formatted"));
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], true, "{preview}");
    f.restore(&preview).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
}

#[tokio::test]
async fn a_formatter_that_changes_nothing_or_does_not_apply_leaves_the_edit_alone() {
    let f = Fixture::new();
    let same = f
        .write_formatted(
            "run",
            "same.txt",
            "edited",
            Some(formatter("exit 0 # $FILE", 60_000)),
        )
        .await
        .unwrap();
    assert_eq!(same["formatter"]["status"], "unchanged", "{same}");
    let other = f
        .write_formatted(
            "run",
            "other.rs",
            "edited",
            Some(formatter(REWRITE, 60_000)),
        )
        .await
        .unwrap();
    assert!(other.get("formatter").is_none(), "{other}");
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("other.rs")).unwrap(),
        "edited"
    );
}

#[tokio::test]
async fn a_formatter_that_fails_or_runs_too_long_is_a_note_and_the_edit_stands() {
    let f = Fixture::new();
    let failed = f
        .write_formatted(
            "run",
            "failed.txt",
            "edited",
            Some(formatter("exit 3 # $FILE", 60_000)),
        )
        .await
        .unwrap();
    assert_eq!(failed["formatter"]["status"], "failed", "{failed}");
    assert!(failed["formatter"]["note"]
        .as_str()
        .unwrap()
        .contains("exit code 3"));
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("failed.txt")).unwrap(),
        "edited"
    );
    assert!(failed["checkpointMutationId"].is_string());

    let sleep = if cfg!(windows) {
        "Start-Sleep -Seconds 20 # $FILE"
    } else {
        "sleep 20 # $FILE"
    };
    let slow = f
        .write_formatted("run", "slow.txt", "edited", Some(formatter(sleep, 1)))
        .await
        .unwrap();
    assert_eq!(slow["formatter"]["status"], "timed_out", "{slow}");
    assert_eq!(
        std::fs::read_to_string(f.project.path().join("slow.txt")).unwrap(),
        "edited"
    );
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], true, "{preview}");
}

/// A checkpoint that cannot record the formatted file must not pretend: the edit stands, the model
/// hears it, and Restore refuses rather than overwrite bytes it cannot vouch for.
#[tokio::test]
async fn a_formatted_file_the_ledger_could_not_record_is_refused_by_restore() {
    let f = Fixture::new();
    let path = f.project.path().join("file.txt");
    std::fs::write(&path, "original").unwrap();
    inject(&f.dir(), "formatter-receipt");
    let result = f
        .write_formatted(
            "run",
            "file.txt",
            "edited",
            Some(formatter(REWRITE, 60_000)),
        )
        .await
        .unwrap();
    assert!(result["formatter"]["note"]
        .as_str()
        .unwrap()
        .contains("Restore will refuse"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "formatted");
    let preview = f.preview("run");
    assert_eq!(preview["canRestore"], false, "{preview}");
}

/// The model picks the file name, so a name that reads as a command must stay a name.
#[tokio::test]
async fn a_file_name_cannot_add_to_the_formatter_command() {
    let f = Fixture::new();
    let name = "it's $(touch hacked); touch hacked.txt";
    let result = f
        .write_formatted("run", name, "edited", Some(formatter(REWRITE, 60_000)))
        .await
        .unwrap();
    assert_eq!(result["formatter"]["status"], "changed", "{result}");
    assert_eq!(
        std::fs::read_to_string(f.project.path().join(name)).unwrap(),
        "formatted"
    );
    assert!(!f.project.path().join("hacked").exists());
    assert!(!f.project.path().join("hacked.txt").exists());
}
