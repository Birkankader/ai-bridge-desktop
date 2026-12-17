use super::*;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            command.env_remove(name);
        }
    }
    let out = command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn fixture() -> (
    tempfile::TempDir,
    tempfile::TempDir,
    PathBuf,
    Worktrees,
    WorktreeIntent,
) {
    let home = tempfile::tempdir().unwrap();
    let repo_home = tempfile::tempdir().unwrap();
    let source = repo_home.path().join("repo");
    fs::create_dir(&source).unwrap();
    git(&source, &["init"]);
    git(
        &source,
        &["config", "user.email", "fixture@example.invalid"],
    );
    git(&source, &["config", "user.name", "Fixture"]);
    fs::write(source.join("clean.txt"), b"clean\r\n").unwrap();
    fs::write(
        source.join("link.txt"),
        b"ordinary filename containing link",
    )
    .unwrap();
    fs::write(source.join("staged.txt"), b"head").unwrap();
    fs::write(source.join("removed.txt"), b"head removed").unwrap();
    fs::write(source.join("tracked.txt"), b"tracked now ignored").unwrap();
    fs::write(source.join("bom.txt"), b"\xef\xbb\xbfhello\r\n").unwrap();
    fs::write(source.join("utf16.txt"), [0xff, 0xfe, 0x41, 0, 0x42, 0]).unwrap();
    fs::write(source.join("binary.bin"), [0, 0xff, 10, 0]).unwrap();
    git(&source, &["add", "."]);
    git(&source, &["commit", "-m", "fixture"]);
    fs::write(source.join("staged.txt"), b"A staged").unwrap();
    git(&source, &["add", "staged.txt"]);
    fs::write(source.join("staged.txt"), b"B current").unwrap();
    fs::write(source.join("added.txt"), b"A added").unwrap();
    git(&source, &["add", "added.txt"]);
    fs::write(source.join("added.txt"), b"B added current").unwrap();
    git(&source, &["rm", "removed.txt"]);
    fs::write(
        source.join("removed.txt"),
        b"reappeared after staged deletion",
    )
    .unwrap();
    fs::write(source.join(".gitignore"), b"tracked.txt\nignored.secret\n").unwrap();
    fs::write(source.join("ignored.secret"), b"not copied").unwrap();
    fs::write(source.join("untracked.txt"), b"untracked").unwrap();
    let service = Worktrees::new(&Paths::new(home.path()));
    let id = uuid::Uuid::new_v4().to_string();
    let source_str = source.to_str().unwrap();
    let intent = service
        .create_intent(
            &id,
            source_str,
            &[source.clone()],
            "root",
            "run",
            "child",
            "child-run",
            "call",
        )
        .unwrap();
    (home, repo_home, source, service, intent)
}

#[tokio::test]
async fn exact_dirty_snapshot_and_retained_baseline_relative_result() {
    let (_home, _repo_home, source, service, intent) = fixture();
    let head = git(&source, &["rev-parse", "HEAD"]);
    let index = fs::read(source.join(".git/index")).unwrap();
    let status = git(
        &source,
        &["status", "--porcelain=v1", "--untracked-files=all"],
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_secs(60);
    let prepared = service
        .prepare(&intent, cancel.clone(), deadline)
        .await
        .unwrap();
    assert_eq!(prepared.workspace["inheritedDirtyPathCount"], json!(5));
    for name in [
        "clean.txt",
        "link.txt",
        "staged.txt",
        "removed.txt",
        "tracked.txt",
        "added.txt",
        "bom.txt",
        "utf16.txt",
        "binary.bin",
        "untracked.txt",
    ] {
        assert_eq!(
            fs::read(source.join(name)).unwrap(),
            fs::read(intent.tree().join(name)).unwrap(),
            "{name}"
        );
    }
    assert!(!intent.tree().join("ignored.secret").exists());
    assert_eq!(head, git(&source, &["rev-parse", "HEAD"]));
    assert_eq!(index, fs::read(source.join(".git/index")).unwrap());
    assert_eq!(
        status,
        git(
            &source,
            &["status", "--porcelain=v1", "--untracked-files=all"]
        )
    );
    fs::write(intent.tree().join("staged.txt"), b"child content").unwrap();
    fs::write(intent.tree().join("new.bin"), [0, 1, 0xff, 2]).unwrap();
    fs::remove_file(intent.tree().join("untracked.txt")).unwrap();
    let captured = service
        .capture(
            &intent,
            cancel,
            Instant::now() + Duration::from_secs(60),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(captured.changes["changedFiles"], 3);
    let page = service.changes_page(&intent, 0).unwrap();
    let rows = page["files"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows
        .iter()
        .any(|r| r["path"] == "staged.txt" && r["change"] == "modified"));
    assert!(!rows.iter().any(|r| r["path"] == "added.txt"));
    // The task board shows lines added and removed; a binary file has none to show.
    let lines = |path: &str| rows.iter().find(|r| r["path"] == path).unwrap()["lines"].clone();
    assert_eq!(lines("staged.txt"), json!({"added": 1, "removed": 1}));
    assert_eq!(lines("new.bin"), Value::Null);
    assert_eq!(lines("untracked.txt")["added"], 0);
    let staged = rows.iter().find(|r| r["path"] == "staged.txt").unwrap();
    let bytes = service
        .file_page(&intent, staged["fileId"].as_str().unwrap(), "before", 0)
        .unwrap();
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(bytes["dataBase64"].as_str().unwrap())
            .unwrap(),
        b"B current"
    );
    fs::write(intent.tree().join("staged.txt"), b"later mutable contents").unwrap();
    assert_eq!(
        service
            .file_page(&intent, staged["fileId"].as_str().unwrap(), "after", 0)
            .unwrap()["sha256"],
        staged["after"]["sha256"]
    );
    fs::remove_dir_all(intent.tree()).unwrap();
    assert_eq!(service.availability(&intent)["worktreeAvailable"], false);
    assert_eq!(service.availability(&intent)["savedChangesAvailable"], true);
    assert!(service.changes_page(&intent, 0).is_ok());
}

#[tokio::test]
async fn non_git_and_nested_repository_fail_without_source_mutation() {
    let (_home, _repo_home, source, service, intent) = fixture();
    let nested = source.join("ignored-dir");
    fs::create_dir(&nested).unwrap();
    git(&nested, &["init"]);
    fs::write(source.join(".gitignore"), b"ignored-dir/\n").unwrap();
    let index = fs::read(source.join(".git/index")).unwrap();
    let error = service
        .prepare(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .err()
        .unwrap();
    assert!(error.contains("Nested Git"), "{error}");
    assert_eq!(index, fs::read(source.join(".git/index")).unwrap());
    assert!(!intent.tree().exists());
}

#[tokio::test]
async fn a_folder_outside_git_and_a_repository_without_a_commit_say_so() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    fs::create_dir(&plain).unwrap();
    let error = Repo::inspect(&SafeGit::new(), &plain, GIT_LIMIT)
        .await
        .unwrap_err();
    assert_eq!(error, snapshot::NOT_A_REPOSITORY);
    let empty = dir.path().join("empty");
    fs::create_dir(&empty).unwrap();
    git(&empty, &["init"]);
    let error = Repo::inspect(&SafeGit::new(), &empty, GIT_LIMIT)
        .await
        .unwrap_err();
    assert!(
        error.starts_with("The Git repository has no commit"),
        "{error}"
    );
}

#[tokio::test]
async fn clean_source_and_tampered_live_identity_are_detected() {
    let (_home, _repo_home, source, service, intent) = fixture();
    git(&source, &["add", "-A"]);
    git(&source, &["commit", "-m", "clean up fixture"]);
    let prepared = service
        .prepare(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    assert_eq!(prepared.workspace["inheritedDirtyPathCount"], 0);
    assert_eq!(
        fs::read(intent.tree().join("link.txt")).unwrap(),
        b"ordinary filename containing link"
    );
    let pointer = intent.tree().join(".git");
    let original = fs::read(&pointer).unwrap();
    fs::write(&pointer, [original.as_slice(), b"\n"].concat()).unwrap();
    assert!(service
        .verify_live_prepared(&intent, &prepared.baseline_sha256)
        .is_err());
    fs::write(&pointer, &original).unwrap();
    assert!(service
        .verify_live_prepared(&intent, &prepared.baseline_sha256)
        .is_ok());
    let tree = intent.tree();
    let moved = tree.with_file_name("tree-moved");
    fs::rename(&tree, &moved).unwrap();
    fs::create_dir(&tree).unwrap();
    fs::write(tree.join(".git"), &original).unwrap();
    assert!(service
        .verify_live_prepared(&intent, &prepared.baseline_sha256)
        .is_err());
}

#[tokio::test]
async fn saved_blob_paging_and_owner_tamper_fail_closed() {
    let (_home, _repo_home, _source, service, intent) = fixture();
    service
        .prepare(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    let data: Vec<u8> = (0..70_001).map(|i| (i % 251) as u8).collect();
    fs::write(intent.tree().join("big.bin"), &data).unwrap();
    service
        .capture(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
            &[],
        )
        .await
        .unwrap();
    let page = service.changes_page(&intent, 0).unwrap();
    let file = page["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "big.bin")
        .unwrap();
    let id = file["fileId"].as_str().unwrap();
    let mut rebuilt = Vec::new();
    let mut offset = 0u64;
    loop {
        let part = service.file_page(&intent, id, "after", offset).unwrap();
        rebuilt.extend(
            base64::engine::general_purpose::STANDARD
                .decode(part["dataBase64"].as_str().unwrap())
                .unwrap(),
        );
        match part["nextOffset"].as_u64() {
            Some(next) => offset = next,
            None => break,
        };
    }
    assert_eq!(rebuilt, data);
    assert!(service.file_page(&intent, "../forged", "after", 0).is_err());
    assert!(service.file_page(&intent, id, "before", 0).is_err());
    assert!(service.file_page(&intent, id, "after", 70_002).is_err());
    let hash = file["after"]["sha256"].as_str().unwrap();
    let blob = service
        .package(&intent)
        .unwrap()
        .join("blobs")
        .join(format!("{hash}.bin"));
    fs::write(&blob, b"corrupted").unwrap();
    assert_eq!(
        service.availability(&intent)["savedChangesAvailable"],
        false
    );
    assert!(service.file_page(&intent, id, "after", 0).is_err());
    let owner_path = service.package(&intent).unwrap().join("owner.json");
    let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    owner["rootRunId"] = json!("forged");
    fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    assert!(service
        .verify_owner_bindings(&intent, "root", "run", "child", "child-run", "call")
        .is_err());
    assert!(service.changes_page(&intent, 0).is_err());
}

#[tokio::test]
async fn safe_git_raw_output_preserves_binary_while_console_api_stays_text() {
    let (_home, _repo_home, source, _service, _intent) = fixture();
    let raw = SafeGit::new()
        .exec_raw(
            source.to_str().unwrap(),
            &[],
            &["show", "HEAD:binary.bin"],
            GIT_LIMIT,
        )
        .await
        .unwrap();
    assert_eq!(raw.stdout, [0, 0xff, 10, 0]);
    let text = SafeGit::new()
        .exec(source.to_str().unwrap(), &[], &["--version"], GIT_LIMIT)
        .await
        .unwrap();
    assert!(text.stdout.starts_with("git version "));
}

#[tokio::test]
async fn preparation_does_not_run_repository_hooks_filters_or_fsmonitor() {
    let (_home, _repo_home, source, service, intent) = fixture();
    let marker = source.join(".git").join("trap-marker");
    let hook = source.join(".git").join("hooks").join("post-checkout");
    fs::write(&hook, b"#!/bin/sh\necho hook > .git/trap-marker\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(
        &source,
        &[
            "config",
            "core.fsmonitor",
            "sh -c 'echo fsmonitor > .git/trap-marker; exit 1'",
        ],
    );
    git(
        &source,
        &[
            "config",
            "filter.trap.clean",
            "sh -c 'echo clean > .git/trap-marker; exit 1'",
        ],
    );
    git(
        &source,
        &[
            "config",
            "filter.trap.smudge",
            "sh -c 'echo smudge > .git/trap-marker; exit 1'",
        ],
    );
    git(
        &source,
        &[
            "config",
            "filter.trap.process",
            "sh -c 'echo process > .git/trap-marker; exit 1'",
        ],
    );
    git(&source, &["config", "filter.trap.required", "true"]);
    fs::write(source.join(".gitattributes"), b"staged.txt filter=trap\n").unwrap();
    service
        .prepare(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    assert!(
        !marker.exists(),
        "repository-specified program ran during preparation"
    );
    assert_eq!(
        fs::read(intent.tree().join("staged.txt")).unwrap(),
        b"B current"
    );
}

#[test]
fn source_containing_app_data_is_refused_before_owner_creation() {
    let base = tempfile::tempdir().unwrap();
    let source = base.path().join("source");
    let home = source.join("home");
    fs::create_dir_all(&home).unwrap();
    let service = Worktrees::new(&Paths::new(&home));
    let id = uuid::Uuid::new_v4().to_string();
    let error = service
        .create_intent(
            &id,
            source.to_str().unwrap(),
            &[source.clone()],
            "root",
            "run",
            "child",
            "child-run",
            "call",
        )
        .err()
        .unwrap();
    assert!(error.contains("overlap the source"), "{error}");
    assert!(!home.join(".ai-bridge").exists());
}

#[test]
fn source_equal_to_app_data_directory_is_refused_before_package_creation() {
    let home = tempfile::tempdir().unwrap();
    let source = home.path().join(".ai-bridge");
    fs::create_dir(&source).unwrap();
    let service = Worktrees::new(&Paths::new(home.path()));
    let id = uuid::Uuid::new_v4().to_string();
    let error = service
        .create_intent(
            &id,
            source.to_str().unwrap(),
            &[source.clone()],
            "root",
            "run",
            "child",
            "child-run",
            "call",
        )
        .err()
        .unwrap();
    assert!(error.contains("overlap the source"), "{error}");
    assert!(!source.join("native-worktrees").exists());
}

#[tokio::test]
async fn linked_source_worktree_with_reciprocal_git_metadata_is_supported() {
    let (_home, repo_home, source, service, main_intent) = fixture();
    let linked = repo_home.path().join("linked");
    git(
        &source,
        &[
            "worktree",
            "add",
            "--detach",
            linked.to_str().unwrap(),
            "HEAD",
        ],
    );
    let id = uuid::Uuid::new_v4().to_string();
    let intent = service
        .create_intent(
            &id,
            linked.to_str().unwrap(),
            &[linked.clone()],
            "root",
            "run",
            "child",
            "child-run",
            "call",
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let main_scope = service
        .preflight_effect_roots(&main_intent, Arc::new(AtomicBool::new(false)), deadline)
        .await
        .unwrap();
    let linked_scope = service
        .preflight_effect_roots(&intent, Arc::new(AtomicBool::new(false)), deadline)
        .await
        .unwrap();
    assert_eq!(main_scope.common_dir, linked_scope.common_dir);
    assert_eq!(
        main_scope.effect_roots.last(),
        linked_scope.effect_roots.last()
    );
    let ordinary_roots = super::super::tools::paths::canonical_roots(&[source.clone()]).unwrap();
    let effects = Arc::new(super::super::workspace::Effects::default());
    let held = effects
        .acquire(&ordinary_roots, &[], &AtomicBool::new(false))
        .await
        .unwrap();
    let waiting_effects = effects.clone();
    let waiting_roots = linked_scope.effect_roots.clone();
    let waiter = tokio::spawn(async move {
        let waiting_cancel = AtomicBool::new(false);
        waiting_effects
            .acquire(&waiting_roots, &[], &waiting_cancel)
            .await
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !waiter.is_finished(),
        "linked source bypassed the common-dir effect lease"
    );
    drop(held);
    assert!(waiter.await.unwrap().is_ok());
    let bad_id = uuid::Uuid::new_v4().to_string();
    let bad_intent = service
        .create_intent(
            &bad_id,
            linked.to_str().unwrap(),
            &[linked.clone()],
            "root",
            "run",
            "bad-child",
            "bad-run",
            "bad-call",
        )
        .unwrap();
    let mut forged = linked_scope.clone();
    forged.common_identity = "forged".into();
    let error = service
        .prepare_with_preflight(
            &bad_intent,
            Arc::new(AtomicBool::new(false)),
            deadline,
            &forged,
        )
        .await
        .err()
        .unwrap();
    assert!(error.contains("common directory changed"), "{error}");
    assert!(!bad_intent.tree().exists());
    let prepared = service
        .prepare(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    assert_eq!(prepared.workspace["inheritedDirtyPathCount"], 0);
    assert!(service
        .verify_live_prepared(&intent, &prepared.baseline_sha256)
        .is_ok());
    assert_eq!(
        fs::read(linked.join("clean.txt")).unwrap(),
        fs::read(intent.tree().join("clean.txt")).unwrap()
    );
}

#[tokio::test]
async fn retention_lists_sizes_and_deletes_only_the_selected_package() {
    let (_home, _repo_home, source, service, intent) = fixture();
    let cancel = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_secs(60);
    service
        .prepare(&intent, cancel.clone(), deadline)
        .await
        .unwrap();
    let page = service.retention().unwrap();
    let packages = page["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 1, "{page}");
    let entry = &packages[0];
    assert_eq!(entry["worktreeId"], json!(intent.worktree_id));
    assert_eq!(entry["state"], "incomplete");
    assert_eq!(entry["savedChanges"], false);
    assert!(entry["bytes"].as_u64().unwrap() > 0);
    assert!(entry["preparedAt"].is_string(), "{entry}");
    assert_eq!(
        std::fs::canonicalize(entry["sourceCwd"].as_str().unwrap()).unwrap(),
        std::fs::canonicalize(&source).unwrap()
    );

    fs::write(intent.tree().join("staged.txt"), b"child content").unwrap();
    service
        .capture(
            &intent,
            cancel,
            Instant::now() + Duration::from_secs(60),
            &[],
        )
        .await
        .unwrap();
    let page = service.retention().unwrap();
    assert_eq!(page["packages"][0]["state"], "ready");
    assert_eq!(page["packages"][0]["savedChanges"], true);

    service.delete_package(&intent.worktree_id).unwrap();
    assert!(!intent.tree().exists());
    assert!(source.join("clean.txt").exists());
    assert!(service.retention().unwrap()["packages"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(service.delete_package(&intent.worktree_id).is_err());
    assert!(service.delete_package("../../escape").is_err());
}

#[test]
fn retention_keeps_an_unreadable_owner_visible_and_never_follows_links() {
    let home = tempfile::tempdir().unwrap();
    let service = Worktrees::new(&Paths::new(home.path()));
    let root = home.path().join(".ai-bridge").join("native-worktrees");
    fs::create_dir_all(&root).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let package = root.join(&id);
    fs::create_dir(&package).unwrap();
    fs::write(package.join("owner.json"), b"{}").unwrap();
    fs::write(package.join("scratch.bin"), b"kept").unwrap();
    let page = service.retention().unwrap();
    assert_eq!(page["packages"][0]["worktreeId"], json!(id));
    assert_eq!(page["packages"][0]["state"], "invalid");
    assert!(page["packages"][0]["error"].is_string());
    service.delete_package(&id).unwrap();
    assert!(!package.exists());

    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.txt"), b"secret").unwrap();
    let link_id = uuid::Uuid::new_v4().to_string();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(outside.path(), root.join(&link_id));
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(outside.path(), root.join(&link_id));
    if linked.is_err() {
        return;
    }
    assert!(service.retention().unwrap()["packages"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(service.delete_package(&link_id).is_err());
    assert!(outside.path().join("secret.txt").exists());
}

/// A chat opened on a folder of a larger repository: `proj` beside `other`, with a project of its
/// own (`sibling`, its own `.git`) next to them.
fn folder_fixture() -> (tempfile::TempDir, tempfile::TempDir, PathBuf, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let repo_home = tempfile::tempdir().unwrap();
    let top = repo_home.path().join("repo");
    let source = top.join("proj");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::create_dir_all(top.join("other")).unwrap();
    git(&top, &["init"]);
    git(&top, &["config", "user.email", "fixture@example.invalid"]);
    git(&top, &["config", "user.name", "Fixture"]);
    fs::write(source.join("src").join("a.txt"), b"head a").unwrap();
    fs::write(source.join("deleted.txt"), b"head deleted").unwrap();
    fs::write(top.join("other").join("b.txt"), b"head b").unwrap();
    fs::write(top.join("root.txt"), b"root").unwrap();
    git(&top, &["add", "."]);
    git(&top, &["commit", "-m", "fixture"]);
    fs::write(source.join("src").join("a.txt"), b"dirty a").unwrap();
    fs::remove_file(source.join("deleted.txt")).unwrap();
    fs::write(source.join("new.txt"), b"untracked").unwrap();
    fs::write(top.join("other").join("b.txt"), b"dirty b").unwrap();
    let sibling = top.join("sibling");
    fs::create_dir(&sibling).unwrap();
    git(&sibling, &["init"]);
    (home, repo_home, top, source)
}

#[tokio::test]
async fn a_folder_inside_a_repository_is_delegated_as_that_folder() {
    let (home, _repo_home, top, source) = folder_fixture();
    let service = Worktrees::new(&Paths::new(home.path()));
    let id = uuid::Uuid::new_v4().to_string();
    let intent = service
        .create_intent(
            &id,
            source.to_str().unwrap(),
            &[source.clone()],
            "root",
            "run",
            "child",
            "child-run",
            "call",
        )
        .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_secs(60);
    let prepared = service
        .prepare(&intent, cancel.clone(), deadline)
        .await
        .unwrap();
    let folder = intent.tree().join("proj");
    assert_eq!(prepared.scope, "proj");
    assert_eq!(prepared.tree, folder);
    assert_eq!(
        prepared.receipt["executionCwd"],
        json!(folder.to_str().unwrap())
    );
    // The folder holds the source's disk; only its own changes are inherited.
    assert_eq!(prepared.workspace["inheritedDirtyPathCount"], json!(3));
    assert_eq!(
        fs::read(folder.join("src").join("a.txt")).unwrap(),
        b"dirty a"
    );
    assert_eq!(fs::read(folder.join("new.txt")).unwrap(), b"untracked");
    assert!(!folder.join("deleted.txt").exists());
    // The rest of the repository is as HEAD has it, and the other project is not copied.
    assert_eq!(
        fs::read(intent.tree().join("other").join("b.txt")).unwrap(),
        b"head b"
    );
    assert_eq!(fs::read(intent.tree().join("root.txt")).unwrap(), b"root");
    assert!(!intent.tree().join("sibling").exists());
    // So Git in the child sees the folder's inherited changes and nothing else.
    let status = git(
        &intent.tree(),
        &["status", "--porcelain=v1", "--untracked-files=all"],
    );
    let mut lines: Vec<_> = status.lines().collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            " D proj/deleted.txt",
            " M proj/src/a.txt",
            "?? proj/new.txt"
        ]
    );
    assert_eq!(
        service
            .verify_live_prepared(&intent, &prepared.baseline_sha256)
            .unwrap(),
        folder
    );
    assert_eq!(service.execution_root(&intent).unwrap(), folder);
    // The task's changes are its folder's, relative to it; a change beside it is not kept.
    fs::write(folder.join("src").join("a.txt"), b"child a").unwrap();
    fs::write(intent.tree().join("other").join("b.txt"), b"child b").unwrap();
    let captured = service
        .capture(
            &intent,
            cancel,
            Instant::now() + Duration::from_secs(60),
            &[folder.join("src").join("a.txt")],
        )
        .await
        .unwrap();
    assert_eq!(captured.changes["changedFiles"], 1);
    let page = service.changes_page(&intent, 0).unwrap();
    let rows = page["files"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["path"], "src/a.txt");
    assert_eq!(rows[0]["change"], "modified");
    // The source is as it was.
    assert_eq!(
        fs::read(source.join("src").join("a.txt")).unwrap(),
        b"dirty a"
    );
    assert_eq!(
        fs::read(top.join("other").join("b.txt")).unwrap(),
        b"dirty b"
    );
}

#[tokio::test]
async fn a_repository_holding_the_app_data_is_refused_for_a_folder_of_it() {
    let (_home, _repo_home, top, source) = folder_fixture();
    let data = top.join("data");
    fs::create_dir(&data).unwrap();
    fs::write(top.join(".gitignore"), b"data/\n").unwrap();
    let service = Worktrees::new(&Paths::new(&data));
    let id = uuid::Uuid::new_v4().to_string();
    let intent = service
        .create_intent(
            &id,
            source.to_str().unwrap(),
            &[source.clone()],
            "root",
            "run",
            "child",
            "child-run",
            "call",
        )
        .unwrap();
    let error = service
        .prepare(
            &intent,
            Arc::new(AtomicBool::new(false)),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .err()
        .unwrap();
    assert!(error.contains("overlap"), "{error}");
    assert!(!intent.tree().exists());
}
