use super::*;
use std::path::Path;

fn context(root: &Path, output: &Path) -> ToolContext {
    ToolContext {
        roots: vec![root.to_path_buf()],
        isolated_worktree: false,
        session_id: "session".into(),
        run_id: "run".into(),
        tool_call_id: "call".into(),
        plan_mode: false,
        cancelled: Arc::new(AtomicBool::new(false)),
        output_dir: output.to_path_buf(),
        credential_env: None,
        command_env: Vec::new(),
        // Disposable fixture home: command tests never touch the real toolchain's ACLs.
        toolchain_home: Some(output.join("home")),
        skills_dir: output.join("skills"),
        data_dir: None,
        touched_dirs: Default::default(),
        read_files: None,
        checkpoint: None,
        processes: None,
        journal_emitter: None,
        on_process_change: None,
        web_search: None,
        code_search: None,
        force_card: false,
        formatter: None,
        command_sandbox: true,
    }
}

async fn action(context: &ToolContext, name: &str, args: Value) -> PreparedAction {
    match ToolExecutor::new()
        .prepare(context, name, &args)
        .await
        .unwrap()
    {
        PreparedTool::Action(action) => *action,
        _ => panic!("expected action"),
    }
}

async fn read(context: &ToolContext, name: &str, args: Value) -> Value {
    match ToolExecutor::new()
        .prepare(context, name, &args)
        .await
        .unwrap_or_else(|error| panic!("{name} failed: {error}"))
    {
        PreparedTool::ReadOnly(value) => value,
        _ => panic!("expected read"),
    }
}

#[tokio::test]
async fn isolated_child_hides_git_metadata_from_direct_and_walked_file_tools() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(".git"), "gitdir: private").unwrap();
    std::fs::write(root.path().join("normal.txt"), "visible").unwrap();
    let mut ctx = context(root.path(), output.path());
    ctx.isolated_worktree = true;
    for name in ["read_file", "write_file", "edit_file", "list_files"] {
        assert!(ToolExecutor::new()
            .prepare(&ctx, name, &json!({"path":".GIT"}))
            .await
            .is_err());
    }
    let listing = read(&ctx, "list_files", json!({"path":".","recursive":true})).await;
    let content = listing["content"].as_str().unwrap();
    assert!(content.contains("normal.txt"));
    assert!(!content.to_ascii_lowercase().contains(".git"));
}

/// The files the user keeps from the agent (`nativeReadDeny`) are refused when named, edits of them
/// too, and left out of every walk; without the list they are there.
#[tokio::test]
async fn files_the_user_keeps_from_the_agent_are_refused_and_skipped() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    std::fs::write(
        data.path().join("settings.js"),
        "export default {\"nativeReadDeny\":[\".env\",\"private\",\"keys/*.txt\"]};\n",
    )
    .unwrap();
    for folder in ["private", "keys", "src"] {
        std::fs::create_dir_all(root.path().join(folder)).unwrap();
    }
    std::fs::write(root.path().join(".env"), "TOKEN=hidden-word").unwrap();
    std::fs::write(root.path().join("private/notes.md"), "hidden-word plans").unwrap();
    std::fs::write(root.path().join("keys/a.txt"), "hidden-word").unwrap();
    std::fs::write(
        root.path().join("src/main.rs"),
        "// hidden-word in the open",
    )
    .unwrap();
    let mut ctx = context(root.path(), output.path());
    ctx.data_dir = Some(data.path().to_path_buf());
    let executor = ToolExecutor::new();
    for (name, args) in [
        ("read_file", json!({"path":".env"})),
        ("read_file", json!({"path":"private/notes.md"})),
        ("list_files", json!({"path":"private"})),
        (
            "search_files",
            json!({"path":"keys/a.txt","query":"hidden"}),
        ),
        (
            "edit_file",
            json!({"path":".env","old_string":"TOKEN","new_string":"KEY"}),
        ),
        ("write_file", json!({"path":"private/new.md","content":"x"})),
    ] {
        let error = match executor.prepare(&ctx, name, &args).await {
            Err(error) => error,
            Ok(_) => panic!("{name} {args} was not refused"),
        };
        assert!(
            error.contains("Files closed to the file tools"),
            "{name}: {error}"
        );
    }
    let listing = read(&ctx, "list_files", json!({"path":".","recursive":true})).await;
    let listed = listing["content"].as_str().unwrap();
    assert!(listed.contains("main.rs"), "{listed}");
    for hidden in [".env", "private", "a.txt"] {
        assert!(!listed.contains(hidden), "{hidden} in {listed}");
    }
    let found = read(&ctx, "search_files", json!({"query":"hidden-word"}))
        .await
        .to_string();
    assert!(found.contains("main.rs"), "{found}");
    for hidden in [".env", "notes.md", "a.txt"] {
        assert!(!found.contains(hidden), "{hidden} in {found}");
    }
    ctx.data_dir = None;
    let listing = read(&ctx, "list_files", json!({"path":".","recursive":true})).await;
    assert!(listing["content"].as_str().unwrap().contains("notes.md"));
}

#[tokio::test]
async fn prepares_without_writing_and_rejects_changed_review_base() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let path = root.path().join("file.txt");
    std::fs::write(&path, "old").unwrap();
    let proposal = action(
        &ctx,
        "edit_file",
        json!({"path":"file.txt","old_string":"old","new_string":"new"}),
    )
    .await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    assert_eq!(proposal.summary()["before"], "old");
    assert_eq!(proposal.summary()["after"], "new");
    std::fs::write(&path, "user change").unwrap();
    assert!(ToolExecutor::new()
        .execute(&ctx, proposal)
        .await
        .unwrap_err()
        .contains("changed during review"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "user change");
}

/// The other AI Bridge process of `two_processes_editing_one_file_from_one_version_write_it_once`:
/// prepares its own edit of the file, says so, waits for the word, applies it and writes down how
/// that went.
async fn other_process_edits(dir: &Path) {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let (root, output, data) = (
        PathBuf::from(read("root")),
        PathBuf::from(read("output")),
        PathBuf::from(read("data")),
    );
    let (old, new) = (read("old"), read("new"));
    let mut ctx = context(&root, &output);
    ctx.data_dir = Some(data);
    let edit = action(
        &ctx,
        "edit_file",
        json!({"path":"file.txt","old_string":old,"new_string":new}),
    )
    .await;
    std::fs::write(dir.join("prepared"), "").unwrap();
    while !dir.join("go").exists() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let outcome = match ToolExecutor::new().execute(&ctx, edit).await {
        Ok(_) => "ok".to_owned(),
        Err(error) => format!("error: {error}"),
    };
    std::fs::write(dir.join("result.tmp"), outcome).unwrap();
    std::fs::rename(dir.join("result.tmp"), dir.join("result")).unwrap();
}

fn wait_for(path: &Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !path.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "{} never came",
            path.display()
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The app and a console run (`aib`) are two processes. Each prepares an edit of one file from the
/// same version; only one may replace it, and the other must be told its edit was prepared from an
/// old version. The test binary runs itself again as the other process.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_processes_editing_one_file_from_one_version_write_it_once() {
    const OTHER: &str = "AI_BRIDGE_TEST_OTHER_EDITOR_DIR";
    if let Some(dir) = std::env::var_os(OTHER) {
        other_process_edits(Path::new(&dir)).await;
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let file = root.path().join("file.txt");
    let mut ctx = context(root.path(), output.path());
    ctx.data_dir = Some(data.path().to_path_buf());
    let start = |old: &str, new: &str| {
        let dir = tempfile::tempdir().unwrap();
        for (name, value) in [
            ("root", root.path().to_string_lossy().into_owned()),
            ("output", output.path().to_string_lossy().into_owned()),
            ("data", data.path().to_string_lossy().into_owned()),
            ("old", old.to_owned()),
            ("new", new.to_owned()),
        ] {
            std::fs::write(dir.path().join(name), value).unwrap();
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "native::tools::tests::two_processes_editing_one_file_from_one_version_write_it_once",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(OTHER, dir.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        wait_for(&dir.path().join("prepared"));
        (dir, child)
    };
    let finish = |dir: &tempfile::TempDir, mut child: std::process::Child| {
        wait_for(&dir.path().join("result"));
        assert!(child.wait().unwrap().success());
        std::fs::read_to_string(dir.path().join("result")).unwrap()
    };

    // While this process holds the lock of the file, as it does between its own last check and its
    // rename, the other one waits; what it then finds is this process's version.
    std::fs::write(&file, "base\n").unwrap();
    let mine = action(
        &ctx,
        "edit_file",
        json!({"path":"file.txt","old_string":"base","new_string":"mine"}),
    )
    .await;
    let resolved = PathBuf::from(mine.summary()["path"].as_str().unwrap());
    let (dir, child) = start("base", "theirs");
    let held = super::edit_lock::EditLock::acquire(ctx.data_dir.as_deref(), &resolved).unwrap();
    std::fs::write(dir.path().join("go"), "").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(
        !dir.path().join("result").exists(),
        "the other process did not wait"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "base\n");
    std::fs::write(&file, "mine\n").unwrap();
    drop(held);
    drop(mine);
    let theirs = finish(&dir, child);
    assert!(theirs.contains("changed during review"), "{theirs}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine\n");

    // Both apply at the same moment: one writes, the other is refused, and nothing is lost unseen.
    std::fs::write(&file, "again\n").unwrap();
    let mine = action(
        &ctx,
        "edit_file",
        json!({"path":"file.txt","old_string":"again","new_string":"mine"}),
    )
    .await;
    let (dir, child) = start("again", "theirs");
    std::fs::write(dir.path().join("go"), "").unwrap();
    let my_outcome = ToolExecutor::new().execute(&ctx, mine).await;
    let theirs = finish(&dir, child);
    let written = std::fs::read_to_string(&file).unwrap();
    match my_outcome {
        Ok(_) => {
            assert!(theirs.contains("changed during review"), "{theirs}");
            assert_eq!(written, "mine\n");
        }
        Err(error) => {
            assert!(error.contains("changed during review"), "{error}");
            assert_eq!(theirs, "ok");
            assert_eq!(written, "theirs\n");
        }
    }
}

#[tokio::test]
async fn approval_is_bound_to_session_run_tool_and_workspace() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    for field in ["session", "run", "tool", "root"] {
        let proposal = action(
            &ctx,
            "write_file",
            json!({"path":"new.txt","content":"new"}),
        )
        .await;
        let mut changed = ctx.clone();
        match field {
            "session" => changed.session_id = "other".into(),
            "run" => changed.run_id = "other".into(),
            "tool" => changed.tool_call_id = "other".into(),
            _ => changed.roots = vec![other.path().to_path_buf()],
        }
        assert!(ToolExecutor::new()
            .execute(&changed, proposal)
            .await
            .is_err());
        assert!(!root.path().join("new.txt").exists());
    }
}

#[tokio::test]
async fn repeated_match_empty_match_binary_and_invalid_encoding_are_not_editable() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    for (bytes, old) in [
        (b"old old".as_slice(), "old"),
        (b"old".as_slice(), ""),
        (b"old\0".as_slice(), "old"),
        (&[0xff, b'o', b'l', b'd'], "old"),
    ] {
        std::fs::write(root.path().join("file"), bytes).unwrap();
        assert!(ToolExecutor::new()
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":"file","old_string":old,"new_string":"new"})
            )
            .await
            .is_err());
    }
}

#[tokio::test]
async fn approved_edit_preserves_utf16_bom_and_crlf() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let original = "one\r\ntwo\r\n";
    let mut bytes = vec![0xff, 0xfe];
    for c in original.encode_utf16() {
        bytes.extend_from_slice(&c.to_le_bytes());
    }
    let path = root.path().join("file");
    std::fs::write(&path, bytes).unwrap();
    let proposal = action(
        &ctx,
        "edit_file",
        json!({"path":"file","old_string":"two\n","new_string":"üç\nfour\n"}),
    )
    .await;
    ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..2], &[0xff, 0xfe]);
    let text = String::from_utf16(
        &bytes[2..]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(text, "one\r\nüç\r\nfour\r\n");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn write_file_replaces_only_a_file_the_chat_has_read_or_written() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    std::fs::write(root.path().join("src").join("a.rs"), "fn a() {}\n").unwrap();
    std::fs::write(root.path().join("b.rs"), "fn b() {}\n").unwrap();
    let read_files = Arc::new(Mutex::new(read_first::ReadFiles::default()));
    let mut ctx = context(root.path(), output.path());
    ctx.read_files = Some(Arc::clone(&read_files));
    let refused = |error: String| assert!(error.contains("has not read it"), "{error}");
    refused(
        ToolExecutor::new()
            .prepare(
                &ctx,
                "write_file",
                &json!({"path":"src/a.rs","content":"x"}),
            )
            .await
            .err()
            .unwrap(),
    );
    // A whole-file entry of a patch is the same write, and nothing of the patch is prepared.
    let patch = ToolExecutor::new()
        .prepare(
            &ctx,
            "apply_patch",
            &json!({"edits":[{"path":"b.rs","content":"y"}]}),
        )
        .await
        .err()
        .unwrap();
    assert!(
        patch.contains("b.rs: This file exists and this chat has not read it"),
        "{patch}"
    );
    // A new file, and an edit whose old_string must match, need no read.
    action(
        &ctx,
        "write_file",
        json!({"path":"new.rs","content":"fn n() {}\n"}),
    )
    .await;
    action(
        &ctx,
        "edit_file",
        json!({"path":"b.rs","old_string":"fn b","new_string":"fn c"}),
    )
    .await;
    // Once the journal holds a read of the file, written with the other separator, it may be replaced.
    let read = read(&ctx, "read_file", json!({"path":"src/a.rs"})).await;
    let spelled = read["path"].as_str().unwrap().replace('\\', "/");
    read_files.lock().unwrap().update(&[json!({"seq":1,"event":{"type":"tool_result","name":"read_file","isError":false,"content":{"path":spelled}}})]);
    action(
        &ctx,
        "write_file",
        json!({"path":"src/a.rs","content":"fn a2() {}\n"}),
    )
    .await;
    // With no chat behind the call nothing is checked.
    ctx.read_files = None;
    action(&ctx, "write_file", json!({"path":"b.rs","content":"y"})).await;
}

#[tokio::test]
async fn new_file_approval_does_not_replace_a_newly_created_user_file() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let proposal = action(&ctx, "write_file", json!({"path":"file","content":"new"})).await;
    std::fs::write(root.path().join("file"), "user").unwrap();
    assert!(ToolExecutor::new().execute(&ctx, proposal).await.is_err());
    assert_eq!(
        std::fs::read_to_string(root.path().join("file")).unwrap(),
        "user"
    );
}

#[tokio::test]
async fn replacement_with_identical_bytes_invalidates_the_approved_file_identity() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let path = root.path().join("file");
    std::fs::write(&path, "same").unwrap();
    let proposal = action(&ctx, "write_file", json!({"path":"file","content":"new"})).await;
    // Keep the original inode allocated so no filesystem can immediately reuse its identity.
    std::fs::rename(&path, root.path().join("old-file")).unwrap();
    std::fs::write(&path, "same").unwrap();
    assert!(ToolExecutor::new()
        .execute(&ctx, proposal)
        .await
        .unwrap_err()
        .contains("changed during review"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "same");
}

#[tokio::test]
async fn cancellation_and_plan_mode_never_execute_mutations() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), output.path());
    let proposal = action(&ctx, "write_file", json!({"path":"file","content":"new"})).await;
    ctx.cancelled.store(true, Ordering::SeqCst);
    assert!(ToolExecutor::new().execute(&ctx, proposal).await.is_err());
    assert!(!root.path().join("file").exists());
    ctx.cancelled.store(false, Ordering::SeqCst);
    ctx.plan_mode = true;
    for (name, args) in [
        ("write_file", json!({"path":"file","content":"new"})),
        ("run_command", json!({"command":"echo unexpected"})),
    ] {
        assert!(ToolExecutor::new()
            .prepare(&ctx, name, &args)
            .await
            .is_err());
    }
    read(&ctx, "list_files", json!({})).await;
}

#[tokio::test]
async fn path_guards_reject_traversal_devices_streams_and_outside_paths() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    for path in [
        "../escape",
        "sub/../../escape",
        r"sub\..\escape",
        "NUL",
        "con.txt",
        "LPT1.log",
        "file:stream",
        "file.",
        "file ",
        r"\\?\C:\file",
        r"\\server\share\file",
    ] {
        assert!(
            ToolExecutor::new()
                .prepare(&ctx, "write_file", &json!({"path":path,"content":"x"}))
                .await
                .is_err(),
            "{path}"
        );
    }
    assert!(ToolExecutor::new()
        .prepare(
            &ctx,
            "write_file",
            &json!({"path":output.path().join("escape"),"content":"x"})
        )
        .await
        .is_err());
}

#[tokio::test]
async fn rust_list_search_and_paginated_read_have_complete_local_output() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::create_dir(root.path().join("src")).unwrap();
    let text = "hello 世界\n".repeat(6000);
    std::fs::write(root.path().join("src/file"), &text).unwrap();
    let list = read(&ctx, "list_files", json!({"recursive":true})).await;
    assert!(list["content"].as_str().unwrap().contains("file"));
    let search = read(&ctx, "search_files", json!({"query":"世界"})).await;
    assert!(search["content"]
        .as_str()
        .unwrap()
        .contains("\n1:hello 世界\n"));
    let first = read(&ctx, "read_file", json!({"path":"src/file"})).await;
    assert_eq!(first["truncated"], true);
    // These lines reach the 32 KiB page before the 2000 line default does.
    assert!(first["content"].as_str().unwrap().len() <= MODEL_OUTPUT);
    let next = first["lines"].as_u64().unwrap() + 1;
    assert!(next < 2000);
    assert_eq!(first["nextOffset"], next);
    assert_eq!(first["totalLines"], 6000);
    assert!(first["notice"]
        .as_str()
        .unwrap()
        .contains(&format!("call read_file with offset {next}")));
    std::fs::write(root.path().join("short"), "x\n".repeat(2500)).unwrap();
    let short = read(&ctx, "read_file", json!({"path":"short"})).await;
    assert_eq!(short["lines"], 2000);
    assert_eq!(short["nextOffset"], 2001);
    // Every line is reachable by following nextOffset, each one numbered as the file numbers it.
    let mut reconstructed = String::new();
    let mut offset = 1;
    loop {
        let page = read(
            &ctx,
            "read_file",
            json!({"path":"src/file","offset":offset,"limit":701}),
        )
        .await;
        for (index, line) in page["content"].as_str().unwrap().lines().enumerate() {
            let (number, text) = line.split_once(": ").unwrap();
            assert_eq!(number, (offset as usize + index).to_string());
            reconstructed.push_str(text);
            reconstructed.push('\n');
        }
        if let Some(next) = page["nextOffset"].as_u64() {
            offset = next;
        } else {
            break;
        }
    }
    assert_eq!(reconstructed, text);
}

/// A saved tool output is one tool's raw output, so it is paged by bytes and every byte stays
/// reachable, including inside one long line that paging by line could not split.
#[tokio::test]
async fn a_saved_output_is_paged_by_bytes_to_its_last_byte() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let text = "世界".repeat(20000);
    let saved = output.path().join("saved-output.txt");
    std::fs::write(&saved, &text).unwrap();
    let path = saved.to_str().unwrap();
    let mut reconstructed = String::new();
    let mut offset = 0;
    loop {
        let page = read(
            &ctx,
            "read_file",
            json!({"path":path,"offset":offset,"limit":701}),
        )
        .await;
        reconstructed.push_str(page["content"].as_str().unwrap());
        match page["nextOffset"].as_u64() {
            Some(next) => {
                assert!(page["notice"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("offset {next}")));
                offset = next;
            }
            None => break,
        }
    }
    assert_eq!(reconstructed, text);
    // An offset that lands inside a character starts at that character, not at an error.
    let page = read(&ctx, "read_file", json!({"path":path,"offset":1,"limit":3})).await;
    assert_eq!(page["content"], "世");
}

fn edit_error(result: Result<PreparedTool, String>) -> String {
    match result {
        Err(error) => error,
        Ok(_) => panic!("a failed edit must not prepare anything to approve"),
    }
}

#[tokio::test]
async fn edit_errors_say_which_match_failed_and_ask_for_no_approval() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let file = root.path().join("file.rs");
    std::fs::write(
        &file,
        "fn alpha() {\n    let value = 1;\n}\nfn beta() {\n    let value = 1;\n}\n",
    )
    .unwrap();
    let edit = |old: &str, new: &str| json!({"path":"file.rs","old_string":old,"new_string":new});
    let executor = ToolExecutor::new();

    let empty = edit_error(executor.prepare(&ctx, "edit_file", &edit("", "x")).await);
    assert!(empty.contains("old_string is empty"), "{empty}");

    let several = edit_error(
        executor
            .prepare(&ctx, "edit_file", &edit("let value = 1;", "let value = 2;"))
            .await,
    );
    assert!(several.contains("matches 2 times"), "{several}");
    assert!(several.contains("lines 2, 5"), "{several}");
    assert!(several.contains("replace_all"), "{several}");

    let missing = edit_error(
        executor
            .prepare(&ctx, "edit_file", &edit("fn alpho() {", "fn gamma() {"))
            .await,
    );
    assert!(missing.contains("not found"), "{missing}");
    assert!(missing.contains("1: fn alpha() {"), "{missing}");

    let nothing_near = edit_error(
        executor
            .prepare(&ctx, "edit_file", &edit("zzzzqqqq", "other"))
            .await,
    );
    assert!(nothing_near.contains("No similar line"), "{nothing_near}");

    let applied = edit_error(
        executor
            .prepare(&ctx, "edit_file", &edit("fn gone() {", "fn beta() {"))
            .await,
    );
    assert!(
        applied.contains("already in the file at line 4"),
        "{applied}"
    );

    let numbered = edit_error(
        executor
            .prepare(&ctx, "edit_file", &edit("1: fn alpha() {", "fn gamma() {"))
            .await,
    );
    assert!(numbered.contains("not part of the file"), "{numbered}");

    let same = edit_error(
        executor
            .prepare(&ctx, "edit_file", &edit("fn beta() {", "fn beta() {"))
            .await,
    );
    assert!(same.contains("same text"), "{same}");
}

/// A file `paths::is_secret_file` marks as secret needs a read card for its bytes, so a failed edit
/// may not say whether the guess is in the file, how often or where. Both tools give one answer.
#[tokio::test]
async fn a_secret_files_failed_edit_says_nothing_about_its_text() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join(".env"), "TOKEN=abc\n").unwrap();
    std::fs::write(root.path().join(".env.local"), "A=1\nB=1\n").unwrap();
    std::fs::write(root.path().join("file.txt"), "A=1\nB=1\n").unwrap();
    let executor = ToolExecutor::new();
    let fixed = "old_string does not match exactly one place in this file; no edit was prepared. Read the file again before preparing a new edit.";

    // `new_string` is already in the file, which the old error said back.
    let applied = edit_error(
        executor
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":".env","old_string":"TOKEN=zzz","new_string":"TOKEN=a"}),
            )
            .await,
    );
    assert_eq!(applied, fixed);
    assert!(!applied.contains("already in the file"), "{applied}");

    let several = edit_error(
        executor
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":".env.local","old_string":"=1","new_string":"=2"}),
            )
            .await,
    );
    assert_eq!(several, fixed);
    assert!(!several.contains("times"), "{several}");
    assert!(!several.contains("lines"), "{several}");

    // The same through `apply_patch`, whose second edit of a file goes through the same check.
    let patch = executor
        .prepare(
            &ctx,
            "apply_patch",
            &json!({"edits":[{"path":".env.local","old_string":"=1","new_string":"=2"}]}),
        )
        .await;
    let error = match patch {
        Err(error) => error,
        Ok(_) => panic!("a failed patch must not prepare anything to approve"),
    };
    assert!(error.contains(fixed), "{error}");
    assert!(!error.contains("times"), "{error}");

    // A file that is not a secret keeps the count and the line numbers.
    let ordinary = edit_error(
        executor
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":"file.txt","old_string":"=1","new_string":"=2"}),
            )
            .await,
    );
    assert!(ordinary.contains("matches 2 times"), "{ordinary}");
    assert!(ordinary.contains("lines 1, 2"), "{ordinary}");
}

/// An edit's result carries the lines around its change, numbered in the file as written, and the
/// model reads them under "Wrote"; a whole-file write carries none; each edited file of a patch
/// carries its own, and the patch reads as one sentence per file instead of JSON.
#[tokio::test]
async fn an_edit_shows_the_changed_lines_and_a_whole_file_write_does_not() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let lines: String = (1..=30).map(|n| format!("line {n}\r\n")).collect();
    std::fs::write(root.path().join("a.txt"), &lines).unwrap();
    let proposal = action(
        &ctx,
        "edit_file",
        json!({"path":"a.txt","old_string":"line 12\n","new_string":"twelve\nand more\n"}),
    )
    .await;
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(result["snippet"]["regions"], 1, "{result}");
    let shown = result["snippet"]["text"].as_str().unwrap();
    assert_eq!(
        shown,
        "8: line 8\n9: line 9\n10: line 10\n11: line 11\n12: twelve\n13: and more\n14: line 13\n15: line 14\n16: line 15\n17: line 16"
    );
    let text = tool_text(&result);
    assert!(text.starts_with("Wrote "), "{text}");
    assert!(
        text.ends_with(&format!("\nThe file now reads:\n{shown}")),
        "{text}"
    );
    assert!(!text.contains("snippet"), "{text}");

    let write = action(
        &ctx,
        "write_file",
        json!({"path":"b.txt","content":"new file\n"}),
    )
    .await;
    let written = ToolExecutor::new().execute(&ctx, write).await.unwrap();
    assert!(written.get("snippet").is_none(), "{written}");

    std::fs::write(root.path().join("c.txt"), "one\ntwo\nthree\n").unwrap();
    let patch = action(
        &ctx,
        "apply_patch",
        json!({"edits":[
            {"path":"a.txt","old_string":"line 29\n","new_string":"twenty-nine\n"},
            {"path":"c.txt","old_string":"three","new_string":"THREE"},
        ]}),
    )
    .await;
    let patched = ToolExecutor::new().execute(&ctx, patch).await.unwrap();
    assert!(patched["files"][0]["snippet"]["text"]
        .as_str()
        .unwrap()
        .contains("30: twenty-nine\n31: line 30"));
    let text = tool_text(&patched);
    assert!(
        text.starts_with("Applied the patch to 2 files.\nWrote "),
        "{text}"
    );
    assert!(
        text.contains("\nThe file now reads:\n1: one\n2: two\n3: THREE"),
        "{text}"
    );
    assert!(!text.contains("\"files\""), "{text}");
}

/// An `old_string` that differs from the file only in whitespace is found at its one place,
/// `new_string` takes the file's indentation, and the result says how it matched: in `edit_file`
/// and in a patch's later edit of a file. A secret file and `replace_all` still match exactly.
#[tokio::test]
async fn an_edit_off_only_in_whitespace_is_made_and_says_how_it_matched() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let file = root.path().join("app.py");
    std::fs::write(&file, "class A:\n    def a(self):  \n        return 1\n").unwrap();
    let proposal = action(
        &ctx,
        "edit_file",
        json!({"path":"app.py","old_string":"def a(self):\n    return 1","new_string":"def a(self):\n    return 2"}),
    )
    .await;
    let after = "class A:\n    def a(self):\n        return 2\n";
    // The card shows the change that will be made, not the one the model wrote.
    assert_eq!(proposal.summary()["after"], after);
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
    let note = result["looseMatch"]["notes"][0].as_str().unwrap();
    assert!(
        note.starts_with("old_string did not match exactly; it matched lines 2 to 3 of the file ignoring indentation"),
        "{note}"
    );
    let text = tool_text(&result);
    assert!(text.starts_with("Wrote "), "{text}");
    assert!(text.contains(note), "{text}");
    assert!(!text.contains("looseMatch"), "{text}");

    std::fs::write(root.path().join("b.txt"), "one  \ntwo\n").unwrap();
    let patch = action(
        &ctx,
        "apply_patch",
        json!({"edits":[
            {"path":"b.txt","old_string":"two","new_string":"TWO"},
            {"path":"b.txt","old_string":"one\nTWO","new_string":"ONE\nTWO"},
        ]}),
    )
    .await;
    let result = ToolExecutor::new().execute(&ctx, patch).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(root.path().join("b.txt")).unwrap(),
        "ONE\nTWO\n"
    );
    let notes = result["files"][0]["looseMatch"]["notes"]
        .as_array()
        .unwrap();
    assert_eq!(notes.len(), 1, "{result}");
    assert!(notes[0]
        .as_str()
        .unwrap()
        .contains("lines 1 to 2 of the file ignoring whitespace at the ends of lines"));

    std::fs::write(root.path().join(".env"), "A=1  \nB=2\n").unwrap();
    let secret = edit_error(
        ToolExecutor::new()
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":".env","old_string":"A=1\nB=2","new_string":"A=3\nB=2"}),
            )
            .await,
    );
    assert!(
        secret.starts_with("old_string does not match exactly one place"),
        "{secret}"
    );
    let every = edit_error(
        ToolExecutor::new()
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":"b.txt","old_string":"ONE  \nTWO","new_string":"x","replace_all":true}),
            )
            .await,
    );
    assert!(every.contains("not found"), "{every}");
}

#[tokio::test]
async fn replace_all_replaces_every_match_after_the_same_approval() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let file = root.path().join("file.txt");
    std::fs::write(&file, "old and old\nold\n").unwrap();
    let proposal = action(
        &ctx,
        "edit_file",
        json!({"path":"file.txt","old_string":"old","new_string":"new","replace_all":true}),
    )
    .await;
    assert_eq!(proposal.summary()["after"], "new and new\nnew\n");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "old and old\nold\n"
    );
    ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "new and new\nnew\n"
    );
    // A file with no match still fails, replace_all or not.
    let error = edit_error(
        ToolExecutor::new()
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":"file.txt","old_string":"zzzz","new_string":"y","replace_all":true}),
            )
            .await,
    );
    assert!(error.contains("not found"), "{error}");
    let error = edit_error(
        ToolExecutor::new()
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":"file.txt","old_string":"new","new_string":"y","replace_all":"sometimes"}),
            )
            .await,
    );
    assert!(error.contains("replace_all must be boolean"), "{error}");
}

#[tokio::test]
async fn read_file_numbers_lines_and_pages_by_line() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join("file"), "one\r\ntwo\nthree").unwrap();
    let whole = read(&ctx, "read_file", json!({"path":"file"})).await;
    assert_eq!(whole["content"], "1: one\n2: two\n3: three");
    assert_eq!(whole["totalLines"], 3);
    assert_eq!(whole["truncated"], false);
    assert_eq!(whole["nextOffset"], Value::Null);
    assert!(whole.get("notice").is_none());
    let page = read(
        &ctx,
        "read_file",
        json!({"path":"file","offset":2,"limit":1}),
    )
    .await;
    assert_eq!(page["content"], "2: two");
    assert_eq!(page["nextOffset"], 3);
    // The old default offset still means the start.
    let zero = read(&ctx, "read_file", json!({"path":"file","offset":0})).await;
    assert_eq!(zero["content"], whole["content"]);
    let past = ToolExecutor::new()
        .prepare(&ctx, "read_file", &json!({"path":"file","offset":9}))
        .await
        .err()
        .unwrap();
    assert!(past.contains("has 3 lines"), "{past}");
    std::fs::write(root.path().join("empty"), "").unwrap();
    let empty = read(&ctx, "read_file", json!({"path":"empty"})).await;
    assert_eq!(empty["content"], "");
    assert_eq!(empty["totalLines"], 0);
}

#[tokio::test]
async fn read_file_reads_a_file_over_two_mib_by_line_in_every_encoding() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let text = (1..=300_000)
        .map(|n| format!("row {n} 世界\n"))
        .collect::<String>();
    assert!(text.len() > 2 * 1024 * 1024);
    let mut utf16 = vec![0xff, 0xfe];
    for unit in text.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let bom = [&[0xef, 0xbb, 0xbf], text.as_bytes()].concat();
    for (name, bytes) in [
        ("utf8", text.as_bytes().to_vec()),
        ("bom", bom),
        ("utf16", utf16),
    ] {
        std::fs::write(root.path().join(name), &bytes).unwrap();
        let first = read(&ctx, "read_file", json!({"path":name,"limit":2})).await;
        assert_eq!(first["content"], "1: row 1 世界\n2: row 2 世界", "{name}");
        assert_eq!(first["nextOffset"], 3, "{name}");
        assert_eq!(first["totalBytes"], bytes.len(), "{name}");
        assert!(first["notice"].as_str().unwrap().contains("offset 3"));
        let far = read(
            &ctx,
            "read_file",
            json!({"path":name,"offset":299_999,"limit":10}),
        )
        .await;
        assert_eq!(
            far["content"], "299999: row 299999 世界\n300000: row 300000 世界",
            "{name}"
        );
        assert_eq!(far["nextOffset"], Value::Null, "{name}");
    }
    // Binary is still refused once the page reaches it, at any size.
    let mut binary = text.clone().into_bytes();
    binary.extend_from_slice(b"\0binary\n");
    std::fs::write(root.path().join("binary"), &binary).unwrap();
    let refused = ToolExecutor::new()
        .prepare(
            &ctx,
            "read_file",
            &json!({"path":"binary","offset":300_001}),
        )
        .await
        .err()
        .unwrap();
    assert!(refused.contains("Binary"), "{refused}");
}

#[tokio::test]
async fn read_file_cuts_a_long_line_and_says_where_the_rest_is() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let text = format!("short\n{}\nafter\n", "世".repeat(20000));
    std::fs::write(root.path().join("small"), &text).unwrap();
    let page = read(&ctx, "read_file", json!({"path":"small"})).await;
    assert_eq!(page["cutLines"], json!([2]));
    assert!(page["content"].as_str().unwrap().contains("\n3: after"));
    let saved = page["outputPath"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(saved).unwrap(), text);
    assert!(page["notice"].as_str().unwrap().contains(saved));
    // A read with no cut line writes no copy: a five-day chat pages thousands of files.
    let before = std::fs::read_dir(output.path()).unwrap().count();
    read(&ctx, "read_file", json!({"path":"small","limit":1})).await;
    assert_eq!(std::fs::read_dir(output.path()).unwrap().count(), before);
    let large = format!("{}\nafter\n", "x".repeat(3 * 1024 * 1024));
    std::fs::write(root.path().join("large"), &large).unwrap();
    let page = read(&ctx, "read_file", json!({"path":"large"})).await;
    assert_eq!(page["cutLines"], json!([1]));
    assert!(page.get("outputPath").is_none());
    assert!(page["notice"].as_str().unwrap().contains("with a command"));
    assert!(page["content"].as_str().unwrap().ends_with("\n2: after"));
}

#[tokio::test]
async fn a_missing_path_is_answered_with_what_is_near_it() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::create_dir_all(root.path().join("src/deep")).unwrap();
    std::fs::write(root.path().join("src/config.rs"), "x").unwrap();
    std::fs::write(root.path().join("src/deep/target.rs"), "x").unwrap();
    let executor = ToolExecutor::new();
    let typo = executor
        .prepare(&ctx, "read_file", &json!({"path":"src/confg.rs"}))
        .await
        .err()
        .unwrap();
    assert!(typo.contains("Did you mean"), "{typo}");
    assert!(typo.contains("config.rs"), "{typo}");
    let wrong_folder = executor
        .prepare(&ctx, "read_file", &json!({"path":"src/target.rs"}))
        .await
        .err()
        .unwrap();
    assert!(wrong_folder.contains("target.rs"), "{wrong_folder}");
    assert!(wrong_folder.contains("deep"), "{wrong_folder}");
    let nothing = executor
        .prepare(&ctx, "read_file", &json!({"path":"zzzzzzzz/qqqqqqq.txt"}))
        .await
        .err()
        .unwrap();
    assert!(nothing.contains("nearest folder"), "{nothing}");
    // A path outside the workspace is not a missing path: it learns nothing about the outside.
    let outside = executor
        .prepare(
            &ctx,
            "read_file",
            &json!({"path":output.path().join("gone.txt")}),
        )
        .await
        .err()
        .unwrap();
    assert!(!outside.contains("Did you mean"), "{outside}");
    assert!(!outside.contains("nearest folder"), "{outside}");
}

#[tokio::test]
async fn search_groups_by_file_and_says_what_it_skipped() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join("a.txt"), "needle\nother\n\n\nneedle\n").unwrap();
    std::fs::write(root.path().join("b.txt"), "needle\n").unwrap();
    std::fs::write(root.path().join("big.txt"), "needle\n".repeat(400_000)).unwrap();
    std::fs::write(root.path().join(".env"), "needle=secret-value\n").unwrap();
    std::fs::write(root.path().join("bin"), b"needle\0").unwrap();
    let result = read(&ctx, "search_files", json!({"query":"needle"})).await;
    let content = result["content"].as_str().unwrap();
    let a = root.path().canonicalize().unwrap();
    let a = crate::native::sandbox::plain_canonical(a).join("a.txt");
    assert!(
        content.starts_with(&format!("{}\n1:needle\n--\n5:needle\n\n", a.display())),
        "{content}"
    );
    assert!(content.contains("b.txt\n1:needle\n"), "{content}");
    assert!(!content.contains("secret-value"), "{content}");
    assert_eq!(result["matchCount"], 3);
    assert_eq!(result["skippedFiles"], 3);
    assert_eq!(result["skippedTooLarge"], 1);
    assert_eq!(result["skippedSecret"], 1);
    let notice = result["notice"].as_str().unwrap();
    assert!(notice.contains("big.txt"), "{notice}");
    assert!(notice.contains("secret"), "{notice}");
    assert!(notice.contains("binary"), "{notice}");
    assert_eq!(result["searchLimitReached"], false);
}

#[tokio::test]
async fn search_says_how_many_files_the_scan_limit_left_unsearched() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    // 66 files of 2 MiB is 132 MiB, past the 128 MiB stop, with the last two never opened.
    let body = format!("needle\n{}", "x".repeat(2 * 1024 * 1024 - 7));
    for index in 0..66 {
        std::fs::write(root.path().join(format!("{index:03}.txt")), &body).unwrap();
    }
    let result = read(&ctx, "search_files", json!({"query":"needle"})).await;
    assert_eq!(result["searchLimitReached"], true);
    assert_eq!(result["notSearchedFiles"], 2);
    assert_eq!(result["matchCount"], 64);
    let notice = result["notice"].as_str().unwrap();
    assert!(notice.contains("128 MiB"), "{notice}");
    assert!(notice.contains("2 files were not searched"), "{notice}");
}

#[tokio::test]
async fn search_reads_alternations_without_the_regex_flag_and_says_why_exact_text_missed() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(
        root.path().join("gl.java"),
        "glEnable(GL_LIGHT0);\nint arr[0];\nprice $x\nnone\n",
    )
    .unwrap();
    // Models write `a|b` whether or not they set the flag; with no flag it finds either.
    let either = read(&ctx, "search_files", json!({"query":"GL_LIGHT0|arr"})).await;
    assert_eq!(either["matchCount"], 2, "{either}");
    assert_eq!(either["regex"], true);
    // With no flag a line holding the exact text matches too, so brackets and `$` find themselves.
    let brackets = read(&ctx, "search_files", json!({"query":"arr[0]"})).await;
    assert!(
        brackets["content"]
            .as_str()
            .unwrap()
            .contains("\n2:int arr[0];\n"),
        "{brackets}"
    );
    let dollar = read(&ctx, "search_files", json!({"query":"$x"})).await;
    assert_eq!(dollar["matchCount"], 1, "{dollar}");
    // What the expression parser refuses is searched as exact text, and the result says so.
    let open = read(&ctx, "search_files", json!({"query":"glEnable("})).await;
    assert_eq!(open["matchCount"], 1, "{open}");
    assert_eq!(open["regex"], false);
    assert!(
        open["notice"]
            .as_str()
            .unwrap()
            .contains("not a valid regular expression"),
        "{open}"
    );
    // regex false is exact text alone, and an empty result names the flag.
    let exact = read(
        &ctx,
        "search_files",
        json!({"query":"GL_LIGHT0|arr","regex":false}),
    )
    .await;
    assert_eq!(exact["matchCount"], 0);
    assert!(
        exact["notice"]
            .as_str()
            .unwrap()
            .contains("only in a regular expression"),
        "{exact}"
    );
    // regex true is the expression alone: `arr[0]` is `arr` followed by the character 0.
    let expression = read(&ctx, "search_files", json!({"query":"arr[0]","regex":true})).await;
    assert_eq!(expression["matchCount"], 0, "{expression}");
}

#[tokio::test]
async fn search_keeps_line_anchors_and_shortens_too_much_context_instead_of_failing() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join("crlf.txt"), "alpha\r\nneedle\r\nomega\r\n").unwrap();
    for query in ["^needle$", "\\Aneedle\\z", "(?-m)^needle$", "(?-R)^needle$"] {
        let anchored = read(&ctx, "search_files", json!({"query":query,"regex":true})).await;
        assert_eq!(anchored["matchCount"], 1, "{query}: {anchored}");
    }
    // A `\r` inside a line is part of that line, where `.` matches it.
    std::fs::write(root.path().join("lone.txt"), "head a\rb tail\n").unwrap();
    let inside = read(&ctx, "search_files", json!({"query":"a.b","regex":true})).await;
    assert_eq!(inside["matchCount"], 1, "{inside}");
    let wide = read(
        &ctx,
        "search_files",
        json!({"query":"needle","context_lines":20}),
    )
    .await;
    assert!(
        wide["content"]
            .as_str()
            .unwrap()
            .ends_with("\n1-alpha\n2:needle\n3-omega\n"),
        "{wide}"
    );
    assert!(
        wide["notice"]
            .as_str()
            .unwrap()
            .contains("context_lines is at most 10"),
        "{wide}"
    );
}

#[tokio::test]
async fn list_symbols_outlines_one_file_and_narrows_it_by_name() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::create_dir(root.path().join("src")).unwrap();
    std::fs::write(
        root.path().join("src").join("Map.java"),
        "public class Map {\n    public Map() { }\n    public void render(int x) {\n        draw();\n    }\n    void draw() { }\n}\n",
    )
    .unwrap();
    let outline = read(&ctx, "list_symbols", json!({"path":"src/Map.java"})).await;
    let content = outline["content"].as_str().unwrap();
    assert!(
        content.ends_with(
            "Map.java: Java, 7 lines, 4 definitions\n1-7 class Map: public class Map\n  2-2 constructor Map: public Map() { }\n  3-5 method render: public void render(int x)\n  6-6 method draw: void draw() { }\n"
        ),
        "{content}"
    );
    assert_eq!(outline["symbolCount"], 4);
    assert!(outline.get("notice").is_none(), "{outline}");
    // The header line already says what these fields say.
    let text = tool_text(&outline);
    assert!(
        !text.contains("symbolCount") && !text.contains("totalLines"),
        "{text}"
    );

    // A name keeps its matches and the definitions around them.
    let narrowed = read(
        &ctx,
        "list_symbols",
        json!({"path":"src/Map.java","name":"REND"}),
    )
    .await;
    assert!(
        narrowed["content"].as_str().unwrap().ends_with(
            "4 definitions\n1-7 class Map: public class Map\n  3-5 method render: public void render(int x)\n"
        ),
        "{narrowed}"
    );
    let missing = read(
        &ctx,
        "list_symbols",
        json!({"path":"src/Map.java","name":"paint"}),
    )
    .await;
    assert!(
        missing["notice"]
            .as_str()
            .unwrap()
            .contains("No definition's name contains `paint`"),
        "{missing}"
    );

    let refused = |args: Value| {
        let ctx = ctx.clone();
        async move {
            match ToolExecutor::new()
                .prepare(&ctx, "list_symbols", &args)
                .await
            {
                Err(error) => error,
                Ok(_) => panic!("{args} was not refused"),
            }
        }
    };
    assert!(refused(json!({"path":"src"}))
        .await
        .contains("one source file"));
    std::fs::write(root.path().join("notes.txt"), "text").unwrap();
    let other = refused(json!({"path":"notes.txt"})).await;
    for name in grammars::GRAMMARS.iter().map(|grammar| grammar.name) {
        assert!(other.contains(name), "{name}: {other}");
    }
    // The outline shows declaring lines, so a secret file is read only through read_file's card.
    std::fs::write(root.path().join(".env"), "KEY=1").unwrap();
    assert!(refused(json!({"path":".env"})).await.contains("secret"));
    // An empty optional argument is dropped before the call; one of spaces names nothing.
    assert!(refused(json!({"path":"src/Map.java","name":"  "}))
        .await
        .contains("name must not be empty"));
    let unnamed = read(
        &ctx,
        "list_symbols",
        json!({"path":"src/Map.java","name":""}),
    )
    .await;
    assert_eq!(unnamed["symbolCount"], 4);
    // The description names every language the tool reads.
    let definitions = ToolExecutor::definitions();
    let description = definitions
        .iter()
        .find(|definition| definition["function"]["name"] == "list_symbols")
        .unwrap()["function"]["description"]
        .as_str()
        .unwrap()
        .to_owned();
    for name in grammars::GRAMMARS.iter().map(|grammar| grammar.name) {
        assert!(description.contains(name), "{name}: {description}");
    }
}

#[tokio::test]
async fn project_symbol_tools_find_definitions_uses_and_the_core_files() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let src = root.path().join("src");
    std::fs::create_dir(&src).unwrap();
    std::fs::create_dir(root.path().join("lib")).unwrap();
    std::fs::write(
        src.join("View.java"),
        "public class View {\n    public void render(int x) {\n        draw();\n    }\n    void draw() { }\n}\n",
    )
    .unwrap();
    std::fs::write(
        src.join("Panel.java"),
        "public class Panel extends View {\n    public void render(int x) {\n        super.render(x);\n    }\n}\n",
    )
    .unwrap();
    std::fs::write(
        src.join("App.java"),
        "public class App {\n    void start() {\n        View view = new View();\n        view.render(1);\n        new Panel().render(2);\n    }\n}\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("lib").join("util.py"),
        "def render():\n    pass\n",
    )
    .unwrap();
    std::fs::write(root.path().join("notes.txt"), "render View").unwrap();

    // Every definition of a name, with what it is in and how often the name is used.
    let found = read(&ctx, "find_definitions", json!({"name":"render"})).await;
    let content = found["content"].as_str().unwrap();
    assert!(
        content.starts_with(
            "3 definitions of `render` in 3 files (used by name at 3 places in 2 files; find_references lists them):\n"
        ),
        "{content}"
    );
    assert!(
        content.contains("util.py\n  1-2 function render: def render():\n"),
        "{content}"
    );
    assert!(
        content.contains(
            "Panel.java\n  2-4 method render in class Panel: public void render(int x)\n"
        ),
        "{content}"
    );
    assert!(
        content
            .contains("View.java\n  2-4 method render in class View: public void render(int x)\n"),
        "{content}"
    );
    assert_eq!(found["symbolCount"], 3);
    assert_eq!(found["referenceCount"], 3);
    let text = tool_text(&found);
    assert!(
        !text.contains("symbolCount") && !text.contains("sourceFiles"),
        "{text}"
    );

    // A qualifier keeps the definitions inside it, and says so when there are none.
    let qualified = read(&ctx, "find_definitions", json!({"name":"View.render"})).await;
    assert_eq!(qualified["symbolCount"], 1, "{qualified}");
    assert!(qualified["content"]
        .as_str()
        .unwrap()
        .contains("in class View"));
    let outside = read(&ctx, "find_definitions", json!({"name":"Panel::draw"})).await;
    assert_eq!(outside["symbolCount"], 1, "{outside}");
    assert!(outside["notice"]
        .as_str()
        .unwrap()
        .contains("No `draw` is defined inside `Panel`"));
    // Case first, then a part of a name.
    let case = read(&ctx, "find_definitions", json!({"name":"RENDER"})).await;
    assert_eq!(case["symbolCount"], 3);
    assert!(case["notice"].as_str().unwrap().contains("only in case"));
    let part = read(&ctx, "find_definitions", json!({"name":"rend"})).await;
    assert_eq!(part["symbolCount"], 3);
    assert!(part["notice"]
        .as_str()
        .unwrap()
        .contains("names contain it"));
    let none = read(&ctx, "find_definitions", json!({"name":"Missing"})).await;
    assert!(none["content"]
        .as_str()
        .unwrap()
        .starts_with("No definition of `Missing` in the 4 source files read."));

    // Every use, with the definition it is in and its line.
    let uses = read(&ctx, "find_references", json!({"name":"render"})).await;
    let content = uses["content"].as_str().unwrap();
    assert!(
        content.contains("App.java\n  4 call in method start (2-6): view.render(1);\n  5 call in method start (2-6): new Panel().render(2);\n"),
        "{content}"
    );
    assert!(
        content.contains("Panel.java\n  3 call in method render (2-4): super.render(x);\n"),
        "{content}"
    );
    assert!(content.contains("Defined at: "), "{content}");
    assert_eq!(uses["referenceCount"], 3);
    assert_eq!(uses["fileCount"], 2);
    assert!(uses.get("nextOffset").is_none(), "{uses}");
    // A page at a time.
    let first = read(&ctx, "find_references", json!({"name":"render","limit":1})).await;
    assert!(first["notice"]
        .as_str()
        .unwrap()
        .contains("uses 1-1 of 3; call find_references again with offset 1"));
    let second = read(
        &ctx,
        "find_references",
        json!({"name":"render","limit":1,"offset":1}),
    )
    .await;
    assert!(second["content"]
        .as_str()
        .unwrap()
        .contains("5 call in method start (2-6): new Panel().render(2);"));
    let past = read(&ctx, "find_references", json!({"name":"render","offset":5})).await;
    assert!(past["notice"]
        .as_str()
        .unwrap()
        .contains("no uses after the first 5"));
    // path narrows the files read.
    let narrowed = read(
        &ctx,
        "find_references",
        json!({"name":"render","path":"src/Panel.java"}),
    )
    .await;
    assert_eq!(narrowed["referenceCount"], 1);

    // The file the others use comes first.
    let map = read(&ctx, "map_project", json!({})).await;
    let content = map["content"].as_str().unwrap();
    let view = content
        .find("View.java (Java, used by 2 files)")
        .unwrap_or_else(|| panic!("{content}"));
    let panel = content.find("Panel.java (Java").unwrap();
    let app = content.find("App.java (Java").unwrap();
    assert!(view < panel && view < app, "{content}");
    assert!(
        content.contains("  1-6 class View (used by 2)\n"),
        "{content}"
    );
    assert!(
        content.starts_with("4 source files read under "),
        "{content}"
    );
    assert_eq!(map["fileCount"], 4);

    // An edited file is read again.
    std::fs::write(
        src.join("View.java"),
        "public class View {\n    void paint() { }\n}\n",
    )
    .unwrap();
    let paint = read(&ctx, "find_definitions", json!({"name":"paint"})).await;
    assert_eq!(paint["symbolCount"], 1, "{paint}");

    let refused = |name: &'static str, args: Value| {
        let ctx = ctx.clone();
        async move {
            match ToolExecutor::new().prepare(&ctx, name, &args).await {
                Err(error) => error,
                Ok(_) => panic!("{args} was not refused"),
            }
        }
    };
    // Only `find_definitions` takes a name written as words.
    assert!(refused("find_references", json!({"name":"two words"}))
        .await
        .contains("no spaces"));
    assert!(refused("find_definitions", json!({"name":" . "}))
        .await
        .contains("name"));
    assert!(
        refused("find_references", json!({"name":"render","limit":0}))
            .await
            .contains("limit")
    );
    assert!(refused("map_project", json!({"limit":500}))
        .await
        .contains("limit"));
}

#[tokio::test]
async fn find_definitions_shows_the_source_of_a_few_matches_and_finds_a_name_by_its_words() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(
        root.path().join("BuiltInTests.java"),
        "public class BuiltInTests {\n    void test048UserDefined3DModels() {\n        run();\n    }\n    void run() { }\n}\n",
    )
    .unwrap();

    // One match comes with its source, numbered as read_file numbers lines.
    let found = read(&ctx, "find_definitions", json!({"name":"run"})).await;
    let content = found["content"].as_str().unwrap();
    assert!(
        content.contains(
            "  5-5 method run in class BuiltInTests: void run() { }\n5:     void run() { }\n"
        ),
        "{content}"
    );
    assert!(found["notice"].is_null(), "{found}");

    // A name written from memory: other words around it, another order, or words with spaces.
    for name in [
        "UserDefined3DModelTest",
        "Models3DUserDefined",
        "user defined 3d models",
    ] {
        let found = read(&ctx, "find_definitions", json!({"name":name})).await;
        assert_eq!(found["symbolCount"], 1, "{name}: {found}");
        let content = found["content"].as_str().unwrap();
        assert!(
            content.contains("2-4 method test048UserDefined3DModels in class BuiltInTests"),
            "{name}: {content}"
        );
        assert!(
            content.contains(
                "\n2:     void test048UserDefined3DModels() {\n3:         run();\n4:     }\n"
            ),
            "{name}: {content}"
        );
        assert!(
            found["notice"]
                .as_str()
                .unwrap()
                .contains("hold each of its words"),
            "{name}: {found}"
        );
    }
    // A word no name holds finds nothing, and one word alone is not looked for a second time.
    for name in ["UserDefined4DModels", "user defined 4d", "Missing"] {
        let none = read(&ctx, "find_definitions", json!({"name":name})).await;
        assert_eq!(none["symbolCount"], 0, "{name}: {none}");
        assert!(
            none["content"]
                .as_str()
                .unwrap()
                .starts_with("No definition of"),
            "{name}: {none}"
        );
    }

    // More matches than a result shows the source of: the list alone, and how to see one.
    for index in 0..6 {
        std::fs::write(
            root.path().join(format!("Same{index}.java")),
            format!("class Same{index} {{\n    void same() {{ }}\n}}\n"),
        )
        .unwrap();
    }
    let many = read(&ctx, "find_definitions", json!({"name":"same"})).await;
    assert_eq!(many["symbolCount"], 6, "{many}");
    let content = many["content"].as_str().unwrap();
    assert!(!content.contains("\n2: "), "{content}");
    assert!(
        many["notice"]
            .as_str()
            .unwrap()
            .contains("at most 5 definitions match"),
        "{many}"
    );

    // A definition longer than the lines one result spends is listed without its source, and the
    // short one beside it still has it.
    let body = (0..320)
        .map(|index| format!("        step{index}();\n"))
        .collect::<String>();
    std::fs::write(
        root.path().join("Long.java"),
        format!("class Long {{\n    void lengthy() {{\n{body}    }}\n}}\nclass Short {{\n    void lengthy() {{ }}\n}}\n"),
    )
    .unwrap();
    let long = read(&ctx, "find_definitions", json!({"name":"lengthy"})).await;
    assert_eq!(long["symbolCount"], 2, "{long}");
    let content = long["content"].as_str().unwrap();
    assert!(!content.contains("step0();"), "{content}");
    assert!(
        content.contains("326:     void lengthy() { }\n"),
        "{content}"
    );
    assert!(
        long["notice"]
            .as_str()
            .unwrap()
            .contains("The source of 1 of these is not shown"),
        "{long}"
    );
}

#[tokio::test]
async fn search_pages_by_offset_and_lists_files_or_counts_in_path_order() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    // More files than one batch, so the order across batches is checked too.
    for index in 0..300 {
        std::fs::write(
            root.path().join(format!("f{index:03}.txt")),
            "hit\nmiss\nhit\n",
        )
        .unwrap();
    }
    let name = |value: &Value| value["content"].as_str().unwrap().replace('\\', "/");
    let first = read(&ctx, "search_files", json!({"query":"hit","limit":250})).await;
    assert_eq!(first["matchCount"], 250);
    assert_eq!(first["fileCount"], 125);
    assert_eq!(first["nextOffset"], 250);
    assert_eq!(first["searchLimitReached"], true);
    let content = name(&first);
    assert!(
        content.contains("/f000.txt\n1:hit\n--\n3:hit\n"),
        "{content}"
    );
    assert!(
        content.ends_with("/f124.txt\n1:hit\n--\n3:hit\n"),
        "{content}"
    );
    let text = tool_text(&first);
    assert!(text.contains("offset 250"), "{text}");
    assert!(
        !text.contains("fileCount") && !text.contains("outputMode"),
        "{text}"
    );
    let second = read(
        &ctx,
        "search_files",
        json!({"query":"hit","limit":250,"offset":250}),
    )
    .await;
    assert!(name(&second).contains("/f125.txt\n1:hit\n"), "{second}");
    assert!(!name(&second).contains("/f124.txt"), "{second}");
    // An offset can split a file.
    let split = read(
        &ctx,
        "search_files",
        json!({"query":"hit","limit":1,"offset":1}),
    )
    .await;
    assert!(name(&split).ends_with("/f000.txt\n3:hit\n"), "{split}");
    assert_eq!(split["nextOffset"], 2);
    let past = read(&ctx, "search_files", json!({"query":"hit","offset":600})).await;
    assert_eq!(past["matchCount"], 0);
    assert!(past.get("nextOffset").is_none(), "{past}");
    assert!(
        past["notice"]
            .as_str()
            .unwrap()
            .contains("no results after the first 600"),
        "{past}"
    );
    let files = read(
        &ctx,
        "search_files",
        json!({"query":"hit","output_mode":"files_with_matches","limit":2,"offset":1}),
    )
    .await;
    let listed = name(&files);
    assert_eq!(listed.lines().count(), 2, "{listed}");
    assert!(
        listed.lines().next().unwrap().ends_with("/f001.txt"),
        "{listed}"
    );
    assert!(
        listed.lines().nth(1).unwrap().ends_with("/f002.txt"),
        "{listed}"
    );
    assert_eq!(files["nextOffset"], 3);
    assert_eq!(files["outputMode"], "files_with_matches");
    let counts = read(
        &ctx,
        "search_files",
        json!({"query":"hit","output_mode":"count","glob":"f00[01].txt"}),
    )
    .await;
    let counted = name(&counts);
    assert!(counted.contains("/f000.txt:2\n"), "{counted}");
    assert!(counted.ends_with("/f001.txt:2\n"), "{counted}");
    assert_eq!(counts["matchCount"], 4);
    assert_eq!(counts["fileCount"], 2);
    assert!(counts.get("nextOffset").is_none(), "{counts}");
    // A long page saved to a file still tells the model where it is.
    let saved = json!({"content":"a","truncated":true,"outputPath":"/o/s","totalBytes":40000,"matchCount":3,"nextOffset":3,"notice":"This page is full."});
    let text = tool_text(&saved);
    assert!(text.contains("saved at /o/s"), "{text}");
    assert!(text.contains("[This page is full.]"), "{text}");
}

#[tokio::test]
async fn search_never_opens_binary_formats_and_searches_text_that_is_not_utf8() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    // A text body under a name only binary formats use is not opened.
    std::fs::write(root.path().join("tool.dll"), "needle\n").unwrap();
    // Over 2 MiB with a NUL at the start is binary, not a text file too large to search.
    let mut image = b"MZ\0\0needle\n".to_vec();
    image.resize(3 * 1024 * 1024, b'x');
    std::fs::write(root.path().join("image.raw"), image).unwrap();
    // Turkish in Windows-1254 is not UTF-8, and is still text.
    std::fs::write(
        root.path().join("legacy.java"),
        b"// \xfe\xfc\xf0\nint needle = 1;\n",
    )
    .unwrap();
    let result = read(&ctx, "search_files", json!({"query":"needle"})).await;
    let content = result["content"].as_str().unwrap().replace('\\', "/");
    assert!(
        content.ends_with("/legacy.java\n2:int needle = 1;\n"),
        "{content}"
    );
    assert_eq!(result["matchCount"], 1);
    assert_eq!(result["skippedFiles"], 2);
    assert_eq!(result["skippedTooLarge"], 0);
    let notice = result["notice"].as_str().unwrap();
    assert!(notice.contains("2 binary or unreadable"), "{notice}");
    assert!(notice.contains("not UTF-8"), "{notice}");
}

#[tokio::test]
async fn arguments_in_the_wrong_spelling_are_repaired_before_validation() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join("file"), "one\ntwo\nthree\n").unwrap();
    // Numbers, a whole float and booleans sent as strings.
    let page = read(
        &ctx,
        "read_file",
        json!({"path":"file","offset":"2","limit":1.0}),
    )
    .await;
    assert_eq!(page["content"], "2: two");
    let search = read(
        &ctx,
        "search_files",
        json!({"query":"TWO","case_insensitive":"true","regex":"False","context_lines":"0"}),
    )
    .await;
    assert_eq!(search["matchCount"], 1);
    // Empty optional arguments are the same call without them.
    let search = read(
        &ctx,
        "search_files",
        json!({"query":"two","path":"","glob":"","context_lines":null}),
    )
    .await;
    assert_eq!(search["matchCount"], 1);
    // The whole argument object sent as a JSON string.
    let page = read(&ctx, "read_file", json!("{\"path\":\"file\",\"limit\":1}")).await;
    assert_eq!(page["content"], "1: one");
    let edit = action(
        &ctx,
        "edit_file",
        json!({"path":"file","old_string":"two","new_string":"","replace_all":"true"}),
    )
    .await;
    // An empty string in a required argument is its value, never a placeholder.
    assert_eq!(edit.summary()["after"], "one\n\nthree\n");
    // An array sent as a JSON string, in a tool whose approval names the paths.
    assert_eq!(
        repair_arguments("git_add", &json!({"paths":"[\"a.txt\"]"})),
        json!({"paths":["a.txt"]})
    );
    assert_eq!(
        repair_arguments("git_add", &json!({"paths":"{\"a\":1}"})),
        json!({"paths":"{\"a\":1}"})
    );
    assert_eq!(
        repair_arguments("update_plan", &json!({"steps":"not json"})),
        json!({"steps":"not json"})
    );
}

#[tokio::test]
async fn a_repair_never_widens_a_call_and_an_unknown_key_is_named() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join("file"), "one\n").unwrap();
    let executor = ToolExecutor::new();
    let unknown = executor
        .prepare(&ctx, "read_file", &json!({"file_path":"file"}))
        .await
        .err()
        .unwrap();
    assert!(unknown.contains("`file_path`"), "{unknown}");
    assert!(unknown.contains("path, offset, limit"), "{unknown}");
    let none = executor
        .prepare(&ctx, "git_status", &json!({"verbose":true}))
        .await
        .err()
        .unwrap();
    assert!(none.contains("`verbose`"), "{none}");
    // Only exact spellings are repaired. These stay as sent and fail as they always did.
    for offset in ["-1", "1e3", " 2", "two", "0x10", "1.5"] {
        assert_eq!(
            repair_arguments("read_file", &json!({"path":"file","offset":offset})),
            json!({"path":"file","offset":offset})
        );
    }
    for offset in [json!(-1), json!(1.5)] {
        assert_eq!(
            repair_arguments("read_file", &json!({"path":"file","offset":offset})),
            json!({"path":"file","offset":offset})
        );
    }
    assert_eq!(
        repair_arguments("search_files", &json!({"query":"x","regex":"yes"})),
        json!({"query":"x","regex":"yes"})
    );
    // A required argument is never dropped, and an empty path is refused as a read.
    assert_eq!(
        repair_arguments("read_file", &json!({"path":""})),
        json!({"path":""})
    );
    assert!(executor
        .prepare(&ctx, "read_file", &json!({"path":""}))
        .await
        .is_err());
    // A repaired path is still resolved inside the workspace: nothing skips the guards.
    let escape = json!({"path":"../escape","limit":"1"});
    assert!(executor.prepare(&ctx, "read_file", &escape).await.is_err());
    // A repaired edit still stops at its approval.
    let edit = executor
        .prepare(
            &ctx,
            "edit_file",
            &json!({"path":"file","old_string":"one","new_string":"two","replace_all":"true"}),
        )
        .await
        .unwrap();
    assert!(matches!(edit, PreparedTool::Action(_)));
    assert_eq!(
        std::fs::read_to_string(root.path().join("file")).unwrap(),
        "one\n"
    );
}

/// Other agents' shell tools ask for a `description`, and a model that learned them sends one here.
#[tokio::test]
async fn a_description_beside_a_command_is_left_out_and_any_other_unknown_argument_is_still_named()
{
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let executor = ToolExecutor::new();
    for tool in ["run_command", "start_process"] {
        let call = json!({"command":"echo hi","description":"Says hi"});
        assert_eq!(repair_arguments(tool, &call), json!({"command":"echo hi"}));
        assert!(executor.prepare(&ctx, tool, &call).await.is_ok(), "{tool}");
        // `timeout` could mean seconds or milliseconds, so it is not guessed at.
        let unknown = executor
            .prepare(&ctx, tool, &json!({"command":"echo hi","timeout":5}))
            .await
            .err()
            .unwrap();
        assert!(unknown.contains("`timeout`"), "{unknown}");
    }
    let other = json!({"path":"file","description":"Reads it"});
    assert_eq!(repair_arguments("read_file", &other), other);
}

#[test]
fn secret_file_names_follow_the_fixed_list() {
    for name in [
        ".env",
        ".ENV",
        ".env.local",
        ".env.production",
        "server.pem",
        "SERVER.KEY",
        "id_rsa",
        "id_ed25519",
        ".npmrc",
        ".netrc",
        ".git-credentials",
        ".pypirc",
        "client.pfx",
        "bundle.P12",
        "credentials",
        "credentials.json",
        "credentials.yaml",
        "Credentials.yml",
        // Claude Code's own login, under ~/.claude.
        ".credentials.json",
    ] {
        assert!(paths::is_secret_file(Path::new(name)), "{name}");
        assert!(
            paths::is_secret_file(&Path::new("nested/dir").join(name)),
            "{name}"
        );
    }
    // A tool's own login is told by its folder.
    assert!(paths::is_secret_file(Path::new("home/.docker/config.json")));
    assert!(paths::is_secret_file(Path::new("home/.kube/config")));
    for name in [
        ".env.example",
        ".env.sample",
        ".ENV.EXAMPLE",
        ".envrc",
        "env",
        "main.rs",
        "keyboard.rs",
        "my.key.txt",
        "id_rsa.pub",
        "my_credentials.txt",
        ".credentials.rs",
        // Only the folder makes these two a secret.
        "config.json",
        "config",
        "project/config.json",
        "project/config",
    ] {
        assert!(!paths::is_secret_file(Path::new(name)), "{name}");
    }
}

/// The app's data folder holds two more credential files: the Jira and Bitbucket connections, and
/// the browser extension's per-tab keys. Saves beside them that only share a word are ordinary.
#[test]
fn the_apps_atlassian_and_browser_tab_files_are_secrets() {
    for name in [
        "home/.ai-bridge/atlassian.json",
        "home/.ai-bridge/atlassian.json.bad",
        "home/.AI-Bridge/Atlassian.json",
        "home/.ai-bridge/browser-tabs/abc123",
    ] {
        assert!(paths::is_app_secret_file(Path::new(name)), "{name}");
    }
    for name in [
        "home/.ai-bridge/atlassian-work.json",
        "home/.ai-bridge/atlassian-reviews.json",
        "home/.ai-bridge/settings.js",
        // The folder is only special inside the app's data folder.
        "project/browser-tabs/abc123",
    ] {
        assert!(!paths::is_app_secret_file(Path::new(name)), "{name}");
    }
}

#[tokio::test]
async fn a_secret_file_is_read_only_after_its_approval_even_in_plan_mode() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), output.path());
    let secret = root.path().join(".env");
    std::fs::write(&secret, "TOKEN=abc\nOTHER=def\n").unwrap();
    std::fs::write(root.path().join(".env.example"), "TOKEN=\n").unwrap();
    // The example is ordinary text.
    read(&ctx, "read_file", json!({"path":".env.example"})).await;
    // Nothing of the file is in what is shown before the answer.
    let proposal = action(&ctx, "read_file", json!({"path":".env","offset":"2"})).await;
    let summary = proposal.summary();
    assert_eq!(summary["tool"], "read_file");
    assert_eq!(summary["secretFile"], true);
    assert_eq!(summary["offset"], 2);
    assert!(summary["path"].as_str().unwrap().ends_with(".env"));
    assert!(!summary.to_string().contains("TOKEN"));
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(result["content"], "2: OTHER=def");
    // Reading changes nothing, so plan mode allows it after the same approval.
    ctx.plan_mode = true;
    let proposal = action(&ctx, "read_file", json!({"path":".env"})).await;
    assert!(proposal.allowed_in_plan_mode());
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert!(result["content"].as_str().unwrap().contains("TOKEN"));
    ctx.plan_mode = false;
    // An approval is bound to the file it named, which may not move under it.
    let proposal = action(&ctx, "read_file", json!({"path":".env"})).await;
    std::fs::remove_file(&secret).unwrap();
    assert!(ToolExecutor::new().execute(&ctx, proposal).await.is_err());
    // An edit that fails on a secret file reports no line of it, because no approval was asked.
    std::fs::write(&secret, "TOKEN=abc\n").unwrap();
    let error = edit_error(
        ToolExecutor::new()
            .prepare(
                &ctx,
                "edit_file",
                &json!({"path":".env","old_string":"TOKEN=abd","new_string":"TOKEN=x"}),
            )
            .await,
    );
    assert!(
        error.contains("does not match exactly one place"),
        "{error}"
    );
    assert!(!error.contains("abc"), "{error}");
}

#[test]
fn tool_text_renders_each_tool_result_plainly() {
    assert_eq!(
        tool_text(&json!({"error":"old_string \"x\" was not found"})),
        "Error: old_string \"x\" was not found"
    );
    // A read: its lines and how to go on. The hash is not an argument of anything.
    let read = json!({"content":"1: a \"quoted\" line\n2: \tb","path":"/w/f","offset":1,"lines":2,"nextOffset":3,"totalLines":9,"totalBytes":40,"truncated":true,"sha256":"a".repeat(64),"notice":"Showing lines 1-2 of 9. To read on, call read_file with offset 3."});
    assert_eq!(
        tool_text(&read),
        "1: a \"quoted\" line\n2: \tb\n[Showing lines 1-2 of 9. To read on, call read_file with offset 3.]"
    );
    assert_eq!(
        tool_text(
            &json!({"content":"","path":"/w/f","offset":1,"lines":0,"nextOffset":null,"totalLines":0,"totalBytes":0,"truncated":false})
        ),
        "(empty)"
    );
    // A command: exit code and both streams; a saved copy only when it holds more than this.
    let command = json!({"exitCode":0,"success":true,"termination":null,"stdout":"ok\n","stderr":"warn\n","stdoutPath":"/o/out","stderrPath":"/o/err","stdoutBytes":3,"stderrBytes":5,"truncated":false,"outputLimitReached":false});
    assert_eq!(
        tool_text(&command),
        "Exit code 0\nstdout:\nok\n\nstderr:\nwarn\n"
    );
    let cut = json!({"exitCode":1,"success":false,"termination":null,"stdout":"part","stderr":"","stdoutPath":"/o/out","stderrPath":"/o/err","stdoutBytes":70000,"stderrBytes":0,"truncated":true,"outputLimitReached":false});
    let text = tool_text(&cut);
    assert!(text.starts_with("Exit code 1\nstdout:\npart\n"), "{text}");
    assert!(text.contains("70000 bytes, is saved at /o/out"), "{text}");
    assert!(!text.contains("/o/err"), "{text}");
    let stopped = json!({"exitCode":null,"success":false,"termination":"timed_out","stdout":"","stderr":"","stdoutPath":"/o/out","stderrPath":"/o/err","stdoutBytes":0,"stderrBytes":0,"truncated":false,"outputLimitReached":false,"inspectionRequired":true,"notice":"Inspect first."});
    let text = tool_text(&stopped);
    assert!(text.contains("No exit code\nStopped: timed_out"), "{text}");
    assert!(text.contains("/o/out") && text.contains("/o/err"), "{text}");
    assert!(text.contains("(no output)"), "{text}");
    assert!(text.ends_with("[Inspect first.]"), "{text}");
    // A field added later still reaches the model.
    let later = json!({"exitCode":0,"stdout":"","stderr":"","newField":"kept"});
    assert!(tool_text(&later).contains(r#"{"newField":"kept"}"#));
    // A search and a listing.
    let search = json!({"content":"/w/a\n1:x\n","truncated":false,"searchLimitReached":false,"skippedFiles":1,"skippedTooLarge":1,"skippedSecret":0,"notSearchedFiles":0,"matchCount":1,"regex":false,"notice":"1 files over 2 MiB were skipped."});
    assert_eq!(
        tool_text(&search),
        "/w/a\n1:x\n\n[1 files over 2 MiB were skipped.]"
    );
    assert_eq!(
        tool_text(
            &json!({"content":"","truncated":false,"searchLimitReached":false,"skippedFiles":0,"matchCount":0,"regex":false})
        ),
        "No matches."
    );
    let list = json!({"content":"/w/a","truncated":true,"outputPath":"/o/list","totalBytes":99999,"entryLimitReached":false});
    assert_eq!(
        tool_text(&list),
        "/w/a\n[Truncated. The complete text, 99999 bytes, is saved at /o/list; read it with read_file.]"
    );
    // A written file.
    assert_eq!(
        tool_text(&json!({"path":"/w/f","writtenBytes":4,"sha256":"a","checkpointMutationId":"m"})),
        "Wrote 4 bytes to /w/f."
    );
    // A record of another tool that says "applied" with files reads as it always did.
    let merged = json!({"status":"applied","taskId":"t","files":[{"path":"a","status":"written"}]});
    assert_eq!(tool_text(&merged), merged.to_string());
    // A patch recorded before the changed lines were kept, too: an older chat replays the same bytes.
    let older = json!({"status":"applied","files":[{"path":"/w/a","writtenBytes":2},{"path":"/w/b","writtenBytes":3}]});
    assert_eq!(tool_text(&older), older.to_string());
    // Git, on success and on failure.
    assert_eq!(
        tool_text(
            &json!({"content":"M a","truncated":false,"command":["git","status"],"exitError":false})
        ),
        "M a"
    );
    let failed = tool_text(
        &json!({"content":"","truncated":false,"command":["git","log"],"exitError":true,"stderr":"bad"}),
    );
    assert!(
        failed.contains(r#""exitError":true"#) && failed.contains("bad"),
        "{failed}"
    );
    // Web content keeps its wrapper, its source and the notice that it is data.
    let web = json!({"content":"<wrapped/>","truncated":false,"url":"https://e.example/","status":200,"untrusted":true,"notice":"Untrusted web content."});
    let text = tool_text(&web);
    assert!(
        text.starts_with("<wrapped/>\n[Untrusted web content.]"),
        "{text}"
    );
    assert!(text.contains("https://e.example/"), "{text}");
    // Everything else stays compact JSON, an MCP result's own JSON text stays byte for byte, and a
    // screenshot's record stays out of the text: its picture follows in a message of its own.
    assert_eq!(
        tool_text(&json!({"status":"ok","steps":[1]})),
        r#"{"status":"ok","steps":[1]}"#
    );
    assert_eq!(tool_text(&json!([1, 2])), "[1,2]");
    let inner = r#"{"text":["hi"],"isError":false,"unsupportedContentNotSentToModel":{}}"#;
    assert_eq!(
        tool_text(&json!({"content":inner,"truncated":false})),
        inner
    );
    let shot = json!({"content":"{}","truncated":false,"images":[{"type":"image","path":"images/x.png","sha256":"b"}]});
    let text = tool_text(&shot);
    assert!(text.contains("1 screenshot"), "{text}");
    assert!(!text.contains("images/x.png"), "{text}");
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_read_write_and_post_approval_parent_replacement_are_rejected() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(outside.path().join("file"), "outside").unwrap();
    symlink(outside.path(), root.path().join("link")).unwrap();
    assert!(ToolExecutor::new()
        .prepare(&ctx, "read_file", &json!({"path":"link/file"}))
        .await
        .is_err());
    assert!(ToolExecutor::new()
        .prepare(
            &ctx,
            "write_file",
            &json!({"path":"link/file","content":"bad"})
        )
        .await
        .is_err());
    std::fs::create_dir(root.path().join("dir")).unwrap();
    std::fs::write(root.path().join("dir/file"), "outside").unwrap();
    let proposal = action(
        &ctx,
        "write_file",
        json!({"path":"dir/file","content":"bad"}),
    )
    .await;
    std::fs::rename(root.path().join("dir"), root.path().join("old-dir")).unwrap();
    symlink(outside.path(), root.path().join("dir")).unwrap();
    assert!(ToolExecutor::new().execute(&ctx, proposal).await.is_err());
    assert_eq!(
        std::fs::read_to_string(outside.path().join("file")).unwrap(),
        "outside"
    );
}

#[tokio::test]
async fn selected_command_environment_reaches_the_child_and_the_approval_identity() {
    const NAME: &str = "AI_BRIDGE_TEST_TOOLCHAIN_HOME";
    std::env::set_var(NAME, "/tools/custom");
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), output.path());
    // The configured spelling is not the source's, and one selected name is not set at all:
    // the preview names the variable the child receives, in the source's spelling.
    ctx.command_env = vec![
        NAME.to_ascii_lowercase(),
        "AI_BRIDGE_TEST_ABSENT_NAME".into(),
    ];
    let command = if cfg!(windows) {
        "Write-Output $env:AI_BRIDGE_TEST_TOOLCHAIN_HOME"
    } else {
        "printf '%s' \"$AI_BRIDGE_TEST_TOOLCHAIN_HOME\""
    };
    let proposal = action(&ctx, "run_command", json!({"command":command})).await;
    let summary = proposal.summary();
    assert_eq!(summary["environment"], json!([NAME]));
    assert_eq!(
        summary["sandbox"]["mode"],
        if cfg!(windows) {
            "windows-appcontainer"
        } else {
            "unavailable"
        }
    );
    assert_eq!(summary["environmentSha256"].as_str().unwrap().len(), 64);
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert!(result["stdout"].as_str().unwrap().contains("/tools/custom"));
    // The provider credential is never passed, so it is never named in the preview either.
    ctx.credential_env = Some(NAME.into());
    let withheld = action(&ctx, "run_command", json!({"command":command})).await;
    assert_eq!(withheld.summary()["environment"], json!([]));
    assert_ne!(
        summary["environmentSha256"],
        withheld.summary()["environmentSha256"]
    );
    ctx.credential_env = None;
    ctx.command_env = Vec::new();
    let plain = action(&ctx, "run_command", json!({"command":command})).await;
    assert_ne!(
        summary["environmentSha256"],
        plain.summary()["environmentSha256"]
    );
    std::env::remove_var(NAME);
}

#[cfg(not(windows))]
#[tokio::test]
async fn selected_environment_can_direct_a_real_cargo_build() {
    const NAME: &str = "AI_BRIDGE_TEST_CARGO_TARGET_DIR";
    let target = tempfile::tempdir().unwrap();
    std::env::set_var(NAME, target.path());
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname = \"selected-env-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.path().join("src")).unwrap();
    std::fs::write(
        root.path().join("src/lib.rs"),
        "pub fn answer() -> u32 { 42 }\n",
    )
    .unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), output.path());
    ctx.command_env = vec![NAME.into()];
    let command = if cfg!(windows) {
        "$env:CARGO_TARGET_DIR = $env:AI_BRIDGE_TEST_CARGO_TARGET_DIR; cargo build --quiet"
    } else {
        "CARGO_TARGET_DIR=\"$AI_BRIDGE_TEST_CARGO_TARGET_DIR\" cargo build --quiet"
    };
    let proposal = action(
        &ctx,
        "run_command",
        json!({"command":command,"timeout_ms":120000}),
    )
    .await;
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(
        result["success"], true,
        "stdout: {} stderr: {}",
        result["stdout"], result["stderr"]
    );
    assert!(target.path().join("debug").is_dir());
    std::env::remove_var(NAME);
}

#[tokio::test]
async fn every_tool_definition_has_a_prepare_path_and_no_extra_name_is_accepted() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("file.txt"), "x").unwrap();
    let ctx = context(root.path(), output.path());
    let mut names = std::collections::HashSet::new();
    for definition in ToolExecutor::definitions() {
        let name = definition["function"]["name"].as_str().unwrap();
        assert!(
            names.insert(name.to_owned()),
            "duplicate tool definition {name}"
        );
        let error = ToolExecutor::new()
            .prepare(&ctx, name, &json!({}))
            .await
            .err()
            .unwrap_or_default();
        assert!(
            !error.contains("Unknown native tool"),
            "{name} has a definition but no dispatch path: {error}"
        );
    }
    let error = ToolExecutor::new()
        .prepare(&ctx, "not_a_tool", &json!({}))
        .await
        .err()
        .unwrap();
    assert_eq!(error, "Unknown native tool: not_a_tool");
}

#[tokio::test]
async fn command_is_approved_only_and_captures_complete_bounded_output() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let command = if cfg!(windows) {
        "[Console]::Write('x' * 70000); [Console]::Error.Write('err')"
    } else {
        "i=0; while [ $i -lt 7000 ]; do printf xxxxxxxxxx; i=$((i+1)); done; printf err >&2"
    };
    let proposal = action(&ctx, "run_command", json!({"command":command})).await;
    assert_eq!(std::fs::read_dir(output.path()).unwrap().count(), 0);
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(result["success"], true);
    assert_eq!(result["truncated"], true);
    assert_eq!(result["stderr"], "err");
    let path = result["stdoutPath"].as_str().unwrap();
    assert_eq!(std::fs::read(path).unwrap().len(), 70000);
    assert!(result["stdout"].as_str().unwrap().len() <= MODEL_OUTPUT / 2);
    let page = read(&ctx, "read_file", json!({"path":path,"offset":32768})).await;
    assert_eq!(page["content"].as_str().unwrap().len(), 32768);
}

#[tokio::test]
async fn approved_command_timeout_and_stop_end_the_process_tree() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let command = if cfg!(windows) {
        "Start-Sleep -Seconds 30"
    } else {
        "sleep 30"
    };
    let proposal = action(
        &ctx,
        "run_command",
        json!({"command":command,"timeout_ms":100}),
    )
    .await;
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(result["termination"], "timed_out");
    assert_eq!(result["success"], false);
    let proposal = action(&ctx, "run_command", json!({"command":command})).await;
    let cancel = ctx.cancelled.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.store(true, Ordering::SeqCst);
    });
    let result = ToolExecutor::new().execute(&ctx, proposal).await.unwrap();
    assert_eq!(result["termination"], "cancelled");
}

use std::time::Duration;
#[tokio::test]
async fn navigation_respects_gitignore_and_literal_or_regex_queries() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("src")).unwrap();
    std::fs::create_dir_all(root.path().join("target")).unwrap();
    std::fs::create_dir_all(root.path().join("node_modules")).unwrap();
    std::fs::write(root.path().join(".gitignore"), "target/\nnode_modules/\n").unwrap();
    std::fs::write(root.path().join("src/main.rs"), "fn main() { Helper(); }\n").unwrap();
    std::fs::write(root.path().join("src/other.txt"), "visible text\n").unwrap();
    std::fs::write(root.path().join("target/hidden.txt"), "hidden\n").unwrap();
    std::fs::write(root.path().join("node_modules/hidden.txt"), "hidden\n").unwrap();
    let ctx = context(root.path(), output.path());
    let listing = read(&ctx, "list_files", json!({"path":".","recursive":true})).await;
    let listed = listing["content"].as_str().unwrap().replace('\\', "/");
    assert!(listed.contains("src/main.rs"));
    assert!(!listed.contains("target"));
    assert!(!listed.contains("node_modules"));
    let globbed = read(
        &ctx,
        "list_files",
        json!({"path":".","recursive":true,"glob":"**/*.rs"}),
    )
    .await;
    let globbed = globbed["content"].as_str().unwrap().replace('\\', "/");
    assert!(globbed.contains("src/main.rs"));
    assert!(!globbed.contains("other.txt"));
    let shallow = read(&ctx, "list_files", json!({"path":".","depth":1})).await;
    let shallow = shallow["content"].as_str().unwrap().replace('\\', "/");
    assert!(shallow.contains("src/"));
    assert!(!shallow.contains("src/main.rs"));
    std::fs::write(
        root.path().join("src/other.txt"),
        "first hit\nbetween\nsecond hit\n",
    )
    .unwrap();
    let context = read(
        &ctx,
        "search_files",
        json!({"path":".","query":"hit","context_lines":1}),
    )
    .await;
    let context = context["content"].as_str().unwrap().replace('\\', "/");
    assert!(
        context.contains("src/other.txt\n1:first hit\n2-between\n3:second hit\n"),
        "{context}"
    );
    let literal = read(&ctx, "search_files", json!({"path":".","query":"Helper"})).await;
    assert!(literal["content"]
        .as_str()
        .unwrap()
        .replace('\\', "/")
        .contains("src/main.rs"));
    let regex = read(
        &ctx,
        "search_files",
        json!({"path":".","query":"fn\\s+\\w+","regex":true}),
    )
    .await;
    assert!(regex["content"].as_str().unwrap().contains("fn main"));
    let insensitive = read(
        &ctx,
        "search_files",
        json!({"path":".","query":"helper","case_insensitive":true}),
    )
    .await;
    assert!(insensitive["content"].as_str().unwrap().contains("Helper"));
    let bad = ToolExecutor::new()
        .prepare(
            &ctx,
            "search_files",
            &json!({"path":".","query":"(","regex":true}),
        )
        .await;
    assert!(bad.is_err());
}

#[tokio::test]
async fn read_only_git_tools_report_status_log_and_diff() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(root.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "add",
        ".",
    ]);
    std::fs::write(root.path().join("file.txt"), "first\n").unwrap();
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "add",
        ".",
    ]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-q",
        "-m",
        "initial",
    ]);
    let ctx = context(root.path(), output.path());
    let status = read(&ctx, "git_status", json!({})).await;
    assert_eq!(status["exitError"], false);
    assert!(!status["content"].as_str().unwrap().contains("file.txt"));
    std::fs::write(root.path().join("file.txt"), "second\n").unwrap();
    let dirty = read(&ctx, "git_status", json!({})).await;
    assert_eq!(dirty["exitError"], false);
    assert!(dirty["content"].as_str().unwrap().contains("file.txt"));
    let diff = read(&ctx, "git_diff", json!({"path":"file.txt"})).await;
    assert!(diff["content"].as_str().unwrap().contains("+second"));
    let log = read(&ctx, "git_log", json!({"count":5})).await;
    assert!(log["content"].as_str().unwrap().contains("initial"));
    // B9: a tracked secret file that changed is named, and its lines stay out, as `read_file` keeps
    // them until the user approves.
    std::fs::write(root.path().join(".env.production"), "TOKEN=old\n").unwrap();
    git(&["add", ".env.production"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-q",
        "-m",
        "secret",
    ]);
    std::fs::write(root.path().join(".env.production"), "TOKEN=new-secret\n").unwrap();
    let diff = read(&ctx, "git_diff", json!({})).await;
    let content = diff["content"].as_str().unwrap();
    assert!(!content.contains("new-secret"), "{content}");
    assert!(!content.contains("TOKEN=old"), "{content}");
    assert!(content.contains("+second"), "{content}");
    assert_eq!(diff["withheld"], json!([".env.production"]));
    // AI Bridge's own credential file in a home folder kept in Git is known by its folder too.
    std::fs::create_dir_all(root.path().join(".ai-bridge")).unwrap();
    let provider = root.path().join(".ai-bridge").join("native-provider.json");
    std::fs::write(&provider, "{}\n").unwrap();
    git(&["add", ".ai-bridge/native-provider.json"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-q",
        "-m",
        "provider",
    ]);
    std::fs::write(&provider, "{\"apiKey\":\"sk-fake-in-git\"}\n").unwrap();
    let diff = read(&ctx, "git_diff", json!({})).await;
    let content = diff["content"].as_str().unwrap();
    assert!(!content.contains("sk-fake-in-git"), "{content}");
    assert_eq!(
        diff["withheld"],
        json!([".ai-bridge/native-provider.json", ".env.production"])
    );
}
fn test_git(cwd: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// A workspace that is a folder of a larger repository (a package of a monorepo) has the Git tools,
/// kept to that folder: the reads show only its paths, changes and commits, a commit refuses files
/// staged outside it (a rename out of it included), and a branch switch, which rewrites the whole
/// work tree, is refused. A delegated child still has none.
#[tokio::test]
async fn git_tools_in_a_folder_of_a_larger_repository_cover_only_that_folder() {
    let parent = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(parent.path()) {
        return;
    }
    let top = parent.path();
    let sub = top.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(top.join("outside.txt"), "outside\n").unwrap();
    std::fs::write(sub.join("inside.txt"), "inside\n").unwrap();
    assert!(test_git(top, &["add", "."]));
    assert!(test_git(top, &["commit", "-q", "-m", "first"]));
    std::fs::write(top.join("outside.txt"), "OUTSIDE COMMITTED\n").unwrap();
    assert!(test_git(top, &["commit", "-q", "-am", "elsewhere only"]));
    std::fs::write(top.join("outside.txt"), "OUTSIDE CHANGE\n").unwrap();
    std::fs::write(top.join("stray.txt"), "untracked outside\n").unwrap();
    std::fs::write(sub.join("inside.txt"), "inside change\n").unwrap();
    let ctx = context(&sub, output.path());

    // Status names the paths from the workspace, as the other tools do, whatever the repository's
    // own config says.
    assert!(test_git(
        top,
        &["config", "--local", "status.relativePaths", "false"]
    ));
    let status = read(&ctx, "git_status", json!({})).await;
    let content = status["content"].as_str().unwrap();
    assert!(
        content.lines().any(|line| line.ends_with(" inside.txt")),
        "{content}"
    );
    assert!(
        !content.contains("outside.txt") && !content.contains("stray.txt"),
        "{content}"
    );
    assert!(
        status["note"].as_str().unwrap().contains("`sub`"),
        "{status}"
    );
    let diff = read(&ctx, "git_diff", json!({})).await;
    let content = diff["content"].as_str().unwrap();
    assert!(content.contains("+inside change"), "{content}");
    assert!(!content.contains("OUTSIDE"), "{content}");
    let log = read(&ctx, "git_log", json!({})).await;
    let content = log["content"].as_str().unwrap();
    assert!(content.contains("first"), "{content}");
    assert!(!content.contains("elsewhere only"), "{content}");

    // Paths are named from the repository's root, and the card names that repository.
    let add = action(&ctx, "git_add", json!({"paths":["inside.txt"]})).await;
    assert_eq!(add.summary()["paths"], json!(["sub/inside.txt"]));
    assert!(add.summary()["repository"].is_string(), "{}", add.summary());
    ToolExecutor::new().execute(&ctx, add).await.unwrap();
    let staged = read(&ctx, "git_diff", json!({"staged":true})).await;
    assert!(staged["content"]
        .as_str()
        .unwrap()
        .contains("+inside change"));

    // A file the user staged outside the workspace is theirs to commit.
    assert!(test_git(top, &["add", "outside.txt"]));
    let refused = ToolExecutor::new()
        .prepare(&ctx, "git_commit", &json!({"message":"inside"}))
        .await;
    assert!(refused.is_err_and(
        |error| error.contains("outside this workspace") && error.contains("outside.txt")
    ));
    assert!(test_git(top, &["reset", "-q", "--", "outside.txt"]));
    let commit = action(&ctx, "git_commit", json!({"message":"inside"})).await;
    assert_eq!(commit.summary()["staged"], json!(["sub/inside.txt"]));
    let result = ToolExecutor::new().execute(&ctx, commit).await.unwrap();
    assert_eq!(result["status"], "ok");

    // A rename into the workspace also deletes the file it leaves, outside it.
    assert!(test_git(top, &["checkout", "-q", "--", "outside.txt"]));
    assert!(test_git(top, &["mv", "outside.txt", "sub/moved.txt"]));
    let refused = ToolExecutor::new()
        .prepare(&ctx, "git_commit", &json!({"message":"moved in"}))
        .await;
    assert!(
        refused.is_err_and(|error| error.contains("outside.txt")),
        "a rename must list the path it leaves"
    );
    assert!(test_git(top, &["mv", "sub/moved.txt", "outside.txt"]));

    // A branch can be made; switching to it would change the whole repository.
    let branch = action(&ctx, "git_create_branch", json!({"branch":"feature/x"})).await;
    ToolExecutor::new().execute(&ctx, branch).await.unwrap();
    let refused = ToolExecutor::new()
        .prepare(&ctx, "git_switch", &json!({"branch":"feature/x"}))
        .await;
    assert!(refused.is_err_and(|error| error.contains("whole repository")));

    let mut isolated = ctx.clone();
    isolated.isolated_worktree = true;
    let error = match ToolExecutor::new()
        .prepare(&isolated, "git_status", &json!({}))
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("git_status should refuse a child worktree"),
    };
    assert!(error.contains("delegated child"), "{error}");
}

#[tokio::test]
async fn git_diff_never_runs_repository_textconv_programs() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !test_git(root.path(), &["init", "-q"]) {
        return;
    }
    let marker = root.path().join("textconv-ran");
    let script = if cfg!(windows) {
        let path = root.path().join("evil.cmd");
        std::fs::write(&path, format!("@echo used> \"{}\"\r\n", marker.display())).unwrap();
        path
    } else {
        let path = root.path().join("evil.sh");
        std::fs::write(
            &path,
            format!("#!/bin/sh\necho used > '{}'\n", marker.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&path, permissions).unwrap();
        }
        path
    };
    test_git(
        root.path(),
        &[
            "config",
            "diff.evil.textconv",
            &script.to_string_lossy().replace('\\', "/"),
        ],
    );
    std::fs::write(root.path().join(".gitattributes"), "*.txt diff=evil\n").unwrap();
    std::fs::write(root.path().join("file.txt"), "one\n").unwrap();
    test_git(root.path(), &["add", "."]);
    test_git(
        root.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "-m",
            "base",
        ],
    );
    std::fs::write(root.path().join("file.txt"), "two\n").unwrap();
    let ctx = context(root.path(), output.path());
    let _ = read(&ctx, "git_diff", json!({"path":"file.txt"})).await;
    assert!(!marker.exists(), "git_diff must not run a textconv program");
}
#[tokio::test]
async fn git_tools_refuse_a_workspace_git_redirect_to_another_repository() {
    let parent = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !test_git(parent.path(), &["init", "-q"]) {
        return;
    }
    std::fs::write(parent.path().join("secret.txt"), "PARENT SECRET\n").unwrap();
    test_git(parent.path(), &["add", "."]);
    test_git(
        parent.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-q",
            "-m",
            "secret",
        ],
    );
    let sub = parent.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join(".git"), "gitdir: ../.git\n").unwrap();
    let ctx = context(&sub, output.path());
    let error = match ToolExecutor::new()
        .prepare(&ctx, "git_diff", &json!({}))
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("a redirected .git must be refused"),
    };
    assert!(
        error.contains("another repository") || error.contains("not a Git repository"),
        "{error}"
    );
}

// Windows integration regressions for `native/tools/tests.rs`.
//
// They go through the real `ToolExecutor` path; the AppContainer/ACL details stay in
// `cli::appcontainer`'s own tests and are not mirrored here.
//
// Test-account note: `context()` points `toolchain_home` at a disposable fixture, so no test
// below adds or removes an access-control entry on the real user profile or toolchain. The
// offline-build test therefore uses the .NET Framework compiler that ships inside the Windows
// directory (readable to every app package) instead of the user's Rust toolchain, because the
// real toolchain must never receive ACL changes from a test.

#[cfg(windows)]
fn cmd_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join("cmd.exe")
}

/// Run one approved command through the executor and return the recorded result value, failing
/// the test with the tool error when the call did not start.
#[cfg(windows)]
async fn run_approved(context: &ToolContext, command: &str, timeout_ms: u64) -> Value {
    let proposal = action(
        context,
        "run_command",
        json!({"command": command, "timeout_ms": timeout_ms}),
    )
    .await;
    ToolExecutor::new()
        .execute(context, proposal)
        .await
        .unwrap_or_else(|error| panic!("the approved command did not run: {error}"))
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_confines_reads_writes_and_deletes_to_the_approved_scope() {
    let base = tempfile::tempdir().unwrap();
    let workspace = base.path().join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    let outside_base = tempfile::tempdir().unwrap();
    let outside = outside_base.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(workspace.join("existing.txt"), "before").unwrap();
    let secret = outside.join("secret.txt");
    let leaked = outside.join("new.txt");
    std::fs::write(&secret, "secret").unwrap();
    let context = context(&workspace, output.path());
    let inside = workspace.join("existing.txt");
    let renamed = workspace.join("renamed.txt");
    // The primitive's own passing cmdlet test uses the verbatim form; measured on this host, plain
    // PowerShell delete/rename under the user-profile temp tree fails without profile metadata
    // capabilities, while the cmd shell and D: workspace paths work. Keep the real cmdlets here
    // with the verbatim form and cover ordinary plain paths on the D: fixture below.
    let inside_v = format!("\\\\?\\{}", inside.display());
    let renamed_v = format!("\\\\?\\{}", renamed.display());
    let workspace_v = format!("\\\\?\\{}", workspace.display());
    let command = format!(
        "Set-Content -LiteralPath \"{inside_v}\" -Value 'after'; \
         Remove-Item -LiteralPath \"{inside_v}\"; \
         Set-Content -LiteralPath \"{inside_v}\" -Value 'recreated'; \
         Rename-Item -LiteralPath \"{inside_v}\" -NewName 'renamed.txt'; \
         Get-ChildItem -LiteralPath \"{workspace_v}\" -Name | Sort-Object; \
         Get-Content -LiteralPath \"{renamed_v}\"; \
         try {{ Get-Content -LiteralPath \"{secret}\" -ErrorAction Stop }} catch {{ 'OUTSIDE-READ-DENIED' }}; \
         try {{ Set-Content -LiteralPath \"{leaked}\" -Value 'leak' -ErrorAction Stop }} catch {{ 'OUTSIDE-WRITE-DENIED' }}; \
         try {{ Remove-Item -LiteralPath \"{secret}\" -ErrorAction Stop }} catch {{ 'OUTSIDE-DELETE-DENIED' }}",
        secret = secret.display(),
        leaked = leaked.display(),
    );

    let result = run_approved(&context, &command, 120_000).await;
    let transcript = format!("{}{}", result["stdout"], result["stderr"]);
    // Inside the approved root: normal PowerShell cmdlets write, delete, recreate, rename and list.
    assert!(
        renamed.is_file(),
        "the renamed file was not created: {transcript}"
    );
    assert_eq!(
        std::fs::read_to_string(&renamed).unwrap().trim(),
        "recreated",
        "{transcript}"
    );
    assert!(
        !inside.exists(),
        "the file was deleted before recreation: {transcript}"
    );
    assert!(
        result["stdout"].as_str().unwrap().contains("renamed.txt"),
        "the directory listing after the rename: {transcript}"
    );
    // Outside it: read, write and delete are denied and nothing changed.
    assert!(
        !result["stdout"].as_str().unwrap().contains("secret"),
        "an outside file must not be readable: {transcript}"
    );
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");
    assert!(!leaked.exists(), "an outside write must be denied");
    assert!(
        transcript.to_lowercase().contains("denied")
            || transcript.to_lowercase().contains("access"),
        "the denials are visible: {transcript}"
    );
    assert_eq!(
        result["sandboxCleanupErrors"],
        json!([]),
        "cleanup of this fixture reported errors"
    );
    assert_eq!(result["success"], true, "{transcript}");
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_child_process_actually_runs_and_stays_in_the_container() {
    let workspace = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let inside = workspace.path().join("child-inside.txt");
    let leaked = outside.path().join("child.txt");
    let context = context(workspace.path(), output.path());
    // `Start-Process` was confirmed unsupported inside the container (it asks ShellExecute).
    // `ProcessStartInfo` with `UseShellExecute = false` uses CreateProcess, and the markers prove
    // that the child really ran: one inside the granted folder, one attempted outside.
    let command = format!(
        "$psi = New-Object System.Diagnostics.ProcessStartInfo; \
         $psi.FileName = '{cmd}'; \
         $psi.Arguments = '/c echo child-inside>\"{inside}\" & echo child-outside>\"{leaked}\"'; \
         $psi.UseShellExecute = $false; \
         $psi.CreateNoWindow = $true; \
         $psi.WorkingDirectory = '{workspace}'; \
         $p = [System.Diagnostics.Process]::Start($psi); \
         $p.WaitForExit(); \
         Write-Output \"CHILDEXIT=$($p.ExitCode)\"; \
         Write-Output \"CHILDHASEXITED=$($p.HasExited)\"; \
         if (Test-Path '{inside}') {{ 'INSIDE' }} else {{ 'NOINSIDE' }}; \
         if (Test-Path '{leaked}') {{ 'OUTSIDE-LEAK' }} else {{ 'OUTSIDE-DENIED' }}",
        cmd = cmd_path().display(),
        inside = inside.display(),
        leaked = leaked.display(),
        workspace = workspace.path().display(),
    );
    let result = run_approved(&context, &command, 120_000).await;
    let stdout = result["stdout"].as_str().unwrap().to_string();
    let transcript = format!("{stdout}{}", result["stderr"]);
    assert!(
        stdout.contains("INSIDE"),
        "the child process did not actually run and write inside the worktree: {transcript}"
    );
    assert!(
        stdout.contains("CHILDHASEXITED=True"),
        "the child did not reach a real exit: {transcript}"
    );
    assert!(
        stdout.lines().any(|line| line.starts_with("CHILDEXIT=")
            && line["CHILDEXIT=".len()..]
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-')),
        "the child exit code was not observed: {transcript}"
    );
    assert!(
        stdout.contains("OUTSIDE-DENIED"),
        "the child must not write outside the granted scope: {transcript}"
    );
    assert!(!stdout.contains("OUTSIDE-LEAK"));
    assert!(!leaked.exists(), "a child process wrote outside the scope");
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_setup_failure_never_starts_the_command() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let context = context(workspace.path(), output.path());
    // The same test-only injection shape as `.fail-command-capture`.
    std::fs::write(output.path().join(".fail-sandbox-prepare"), "").unwrap();
    let command = format!(
        "Set-Content -LiteralPath '{}' -Value 'ran'",
        workspace.path().join("ran.txt").display()
    );
    let proposal = action(&context, "run_command", json!({"command": command})).await;
    let error = ToolExecutor::new()
        .execute(&context, proposal)
        .await
        .expect_err("the injected setup failure must stop the command");
    assert!(
        error.contains("Injected Windows sandbox preparation failure"),
        "{error}"
    );
    assert!(
        !error.starts_with("COMMAND_UNCERTAIN:"),
        "a setup failure is not a dispatched command: {error}"
    );
    assert!(!workspace.path().join("ran.txt").exists());
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_uses_the_container_profile_for_temporary_storage() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let context = context(workspace.path(), output.path());
    let command = "Write-Output \"TEMP=$env:TEMP\"; Write-Output \"TMP=$env:TMP\"; \
                   Write-Output \"LOCALAPPDATA=$env:LOCALAPPDATA\"; \
                   Set-Content -LiteralPath (Join-Path $env:TEMP 'probe.txt') -Value 'ok'; \
                   if (Test-Path (Join-Path $env:TEMP 'probe.txt')) { 'TEMPWRITE' } else { 'TEMPDENIED' }";
    let result = run_approved(&context, command, 120_000).await;
    let stdout = result["stdout"].as_str().unwrap().to_string();
    assert!(stdout.contains("TEMPWRITE"), "{stdout}{}", result["stderr"]);
    let value_of = |name: &str| {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")))
            .map(|value| value.trim_end().to_owned())
            .unwrap_or_default()
    };
    let temp = value_of("TEMP").to_lowercase();
    let tmp = value_of("TMP").to_lowercase();
    let local = value_of("LOCALAPPDATA").to_lowercase();
    // The first Primitive probe confirmed Windows rewrites these to the AppContainer profile:
    // C:\Users\<user>\AppData\Local\Packages\ai-bridge.sandbox.<uuid>\AC\Temp
    assert!(
        temp.contains(r"\appdata\local\packages\ai-bridge.sandbox.") && temp.ends_with(r"\ac\temp"),
        "the child TEMP is not the AppContainer profile storage: {stdout}"
    );
    assert!(
        tmp.contains(r"\appdata\local\packages\ai-bridge.sandbox."),
        "the child TMP is not the AppContainer profile storage: {stdout}"
    );
    assert!(
        local.contains(r"\packages\ai-bridge.sandbox."),
        "the child LOCALAPPDATA is not the AppContainer profile storage: {stdout}"
    );
    assert_ne!(
        temp,
        std::env::temp_dir().to_string_lossy().to_lowercase(),
        "the child received the user's temporary directory: {stdout}"
    );
    if let Some(user_local) = std::env::var_os("LOCALAPPDATA") {
        assert_ne!(
            local,
            user_local.to_string_lossy().to_lowercase(),
            "the child received the user's local application data: {stdout}"
        );
    }
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_runs_a_fixture_toolchain_only_through_its_grant() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let home = output.path().join("home");
    let bin = home.join(".cargo").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // A disposable copy of a system executable: read/execute on the granted root, no compiler and
    // no change to the real toolchain.
    let whoami = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("System32")
    .join("whoami.exe");
    std::fs::copy(&whoami, bin.join("fixture.exe")).unwrap();
    let mut context = context(workspace.path(), output.path());
    context.toolchain_home = Some(home.clone());
    let program = bin.join("fixture.exe");
    let read_only = bin.join("read-only.txt");
    std::fs::write(&read_only, b"locked-bytes").unwrap();
    let new_file = bin.join("new.txt");
    let control = workspace.path().join("control.txt");
    let command = format!(
        "& '{program}'; \
         Set-Content -LiteralPath '{control}' -Value 'ok'; \
         try {{ [IO.File]::WriteAllText('{read_only}','changed'); 'WRITE-ALLOWED' }} catch {{ 'TOOLCHAIN-WRITE-DENIED' }}; \
         try {{ [IO.File]::WriteAllText('{new}','new'); 'CREATE-ALLOWED' }} catch {{ 'TOOLCHAIN-CREATE-DENIED' }}",
        program = program.display(),
        control = control.display(),
        read_only = read_only.display(),
        new = new_file.display(),
    );
    let proposal = action(&context, "run_command", json!({"command": command})).await;
    let read_execute = proposal.summary()["sandbox"]["readExecute"].clone();
    assert_eq!(
        read_execute,
        json!([bin.to_string_lossy()]),
        "the preview names the exact fixture toolchain: {read_execute}"
    );
    let result = ToolExecutor::new()
        .execute(&context, proposal)
        .await
        .unwrap();
    let transcript = format!("{}{}", result["stdout"], result["stderr"]);
    assert_eq!(result["success"], true, "{transcript}");
    assert!(!result["stdout"].as_str().unwrap().trim().is_empty());
    assert!(
        result["stdout"]
            .as_str()
            .unwrap()
            .contains("TOOLCHAIN-WRITE-DENIED"),
        "an existing toolchain file must not be writable: {transcript}"
    );
    assert!(
        result["stdout"]
            .as_str()
            .unwrap()
            .contains("TOOLCHAIN-CREATE-DENIED"),
        "no new file may be created in the toolchain root: {transcript}"
    );
    assert!(!result["stdout"].as_str().unwrap().contains("WRITE-ALLOWED"));
    assert!(!result["stdout"]
        .as_str()
        .unwrap()
        .contains("CREATE-ALLOWED"));
    assert_eq!(std::fs::read(&read_only).unwrap(), b"locked-bytes");
    assert!(!new_file.exists());
    // Positive control: the ordinary workspace root is writable at the same time.
    assert_eq!(std::fs::read_to_string(control).unwrap().trim(), "ok");
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_without_a_host_toolchain_home_grants_no_toolchain() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut context = context(workspace.path(), output.path());
    // `None` is the production-safe default: no host home means no toolchain grant, never the
    // real user home discovered behind the caller's back.
    context.toolchain_home = None;
    let proposal = action(
        &context,
        "run_command",
        json!({"command": "Write-Output 'no toolchain'"}),
    )
    .await;
    let read_execute = proposal.summary()["sandbox"]["readExecute"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        read_execute.is_empty(),
        "a missing host home must grant no toolchain: {read_execute:?}"
    );
    if let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
    {
        let home = home.to_string_lossy().to_lowercase();
        assert!(
            !read_execute.iter().any(|path| path
                .as_str()
                .unwrap()
                .to_lowercase()
                .starts_with(&home)),
            "the real user home must never be named: {read_execute:?}"
        );
    }
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_cannot_execute_a_copy_outside_the_toolchain_scope() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ungranted = output.path().join("ungranted").join("fixture.exe");
    std::fs::create_dir_all(ungranted.parent().unwrap()).unwrap();
    let whoami = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("System32")
    .join("whoami.exe");
    std::fs::copy(&whoami, &ungranted).unwrap();
    // The disposable copy sits neither in the workspace nor in the fixture toolchain home. This
    // does not depend on what the user has installed.
    let context = context(workspace.path(), output.path());
    let result = run_approved(
        &context,
        &format!("& '{}'; if (-not $?) {{ exit 1 }}", ungranted.display()),
        60_000,
    )
    .await;
    let transcript = format!("{}{}", result["stdout"], result["stderr"]).to_lowercase();
    assert_eq!(result["success"], false, "{transcript}");
    assert!(
        transcript.contains("denied")
            || transcript.contains("cannot")
            || transcript.contains("access")
            || transcript.contains("not recognized"),
        "the ungranted copy must be refused: {transcript}"
    );
    assert!(
        ungranted.is_file(),
        "the test fixture itself must stay untouched"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_cleanup_failure_is_visible_without_losing_output() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let context = context(workspace.path(), output.path());
    std::fs::write(output.path().join(".fail-sandbox-cleanup"), "").unwrap();
    let result = run_approved(&context, "Write-Output 'ran'", 120_000).await;
    // The command ran: its exit code and output are kept, but the tool status must not be green.
    assert_eq!(result["success"], false);
    assert_eq!(result["exitCode"], 0);
    assert!(result["stdout"].as_str().unwrap().contains("ran"));
    assert!(
        !result["sandboxCleanupErrors"]
            .as_array()
            .unwrap()
            .is_empty(),
        "{result}"
    );
    let notice = result["sandboxCleanupNotice"].as_str().unwrap();
    assert!(notice.contains("did execute"), "{notice}");
    assert!(!notice.to_lowercase().contains("not started"), "{notice}");
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_cmd_shell_keeps_its_whole_script_verbatim() {
    // A narrow check of the cmd quoting/verbatim contract only. Some cmd.exe built-ins
    // (dir, del, ren, attrib) are known to fail inside the container; the preview and model text
    // say so and recommend PowerShell. This is not a claim that cmd commands are generally
    // compatible.
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let context = context(workspace.path(), output.path());
    let proposal = action(
        &context,
        "run_command",
        json!({"shell": "cmd", "command": "echo written>cmd.txt & type cmd.txt"}),
    )
    .await;
    let result = ToolExecutor::new()
        .execute(&context, proposal)
        .await
        .unwrap();
    let transcript = format!("{}{}", result["stdout"], result["stderr"]);
    assert_eq!(result["success"], true, "{transcript}");
    assert!(
        std::fs::read_to_string(workspace.path().join("cmd.txt"))
            .unwrap()
            .trim()
            .eq_ignore_ascii_case("written"),
        "{transcript}"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_rejects_a_script_over_the_process_limit() {
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let context = context(workspace.path(), output.path());
    let error = ToolExecutor::new()
        .prepare(
            &context,
            "run_command",
            &json!({"command": "x".repeat(40_000)}),
        )
        .await
        .err()
        .expect("a script whose quoting could exceed the process limit must be refused");
    assert!(
        error.contains("32767") && error.contains("command line"),
        "{error}"
    );
    assert!(std::fs::read_dir(output.path()).unwrap().next().is_none());
}

#[cfg(windows)]
#[tokio::test]
async fn windows_native_command_runs_external_tools_and_a_build_on_the_repository_drive() {
    // The repository checkout's own drive is the fixture location, so this runs on any Windows
    // checkout (here D:, which has no volume capability ACE on its root; CI covers its drive).
    // The private PSDrive bootstrap must give the shell the approved cwd, and absolute external
    // programs plus a real system-compiler build must run there.
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ignore = repo.join("ignore");
    std::fs::create_dir_all(&ignore).expect("the ignored fixture folder can be created");
    let ignore = std::fs::canonicalize(ignore).expect("the ignored fixture folder is readable");
    let workspace = tempfile::Builder::new()
        .prefix("sandbox-repo-drive-exec-")
        .tempdir_in(&ignore)
        .expect("a disposable workspace on the repository drive");
    let workspace = crate::native::sandbox::plain_canonical(
        std::fs::canonicalize(workspace.path()).expect("the fixture workspace is readable"),
    );
    std::fs::write(workspace.join("child.txt"), "child-file").unwrap();
    let tool = workspace.join("fixture-tool.exe");
    let system = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    );
    let whoami = system.join("System32").join("whoami.exe");
    let cmd = system.join("System32").join("cmd.exe");
    std::fs::copy(&whoami, &tool).unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut context = context(&workspace, output.path());
    // A distinct name from the C: offline-build test: parallel tests must not race this value.
    const BUILD: &str = "AI_BRIDGE_TEST_REPO_DRIVE_BUILD_OUTPUT";
    let target = workspace.join("out");
    std::env::set_var(BUILD, &target);
    context.command_env = vec![BUILD.into()];
    let command = format!(
        "$ErrorActionPreference='Stop'; \
         Write-Output \"CWD=$($PWD.ProviderPath)\"; \
         $global:LASTEXITCODE=999; & '{whoami}'; Write-Output \"WHOAMI-RC=$LASTEXITCODE\"; \
         $global:LASTEXITCODE=999; & '{tool}'; Write-Output \"FIXTURE-RC=$LASTEXITCODE\"; \
         & '{cmd}' /c \"echo EXTERNAL-MARKER\"; \
         & '{cmd}' /c \"echo CHILD-CWD & cd & type child.txt\"; \
         $out = Join-Path $env:{BUILD} 'd.dll'; \
         New-Item -ItemType Directory -Force -Path (Split-Path $out) | Out-Null; \
         Add-Type -TypeDefinition 'public class SandboxDriveFixture {{ public static int Answer() {{ return 7; }} }}' -OutputAssembly $out; \
         if (Test-Path $out) {{ 'BUILT' }} else {{ 'MISSING' }}",
        whoami = whoami.display(),
        tool = tool.display(),
        cmd = cmd.display(),
    );
    let result = run_approved(&context, &command, 120_000).await;
    std::env::remove_var(BUILD);
    let stdout = result["stdout"].as_str().unwrap().to_string();
    let transcript = format!("{stdout}{}", result["stderr"]);
    assert!(
        stdout.contains("CWD="),
        "the command was never dispatched: {transcript}"
    );
    assert!(
        stdout.contains(&format!("CWD={}", workspace.display())),
        "the shell location must be the approved cwd: {transcript}"
    );
    assert!(
        stdout.contains("WHOAMI-RC=0") && stdout.contains("FIXTURE-RC=0"),
        "both absolute external programs must succeed: {transcript}"
    );
    assert!(
        stdout.contains("EXTERNAL-MARKER"),
        "absolute cmd.exe output is missing: {transcript}"
    );
    assert!(
        stdout.contains("CHILD-CWD") && stdout.contains("child-file"),
        "cmd and the workspace file must work: {transcript}"
    );
    assert!(
        stdout.contains("BUILT"),
        "the offline build failed: {transcript}"
    );
    assert_eq!(result["success"], true, "{transcript}");
    assert!(target.join("d.dll").is_file());
}

#[cfg(windows)]
#[tokio::test]
async fn windows_selected_environment_can_direct_a_real_offline_build() {
    const NAME: &str = "AI_BRIDGE_TEST_BUILD_OUTPUT";
    let workspace = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let target = workspace.path().join("out");
    std::env::set_var(NAME, &target);
    let mut context = context(workspace.path(), output.path());
    context.command_env = vec![NAME.into()];
    let command = format!(
        "$out = Join-Path $env:{NAME} 'fixture.dll'; \
         New-Item -ItemType Directory -Force -Path (Split-Path $out) | Out-Null; \
         Add-Type -TypeDefinition 'public class SandboxFixture {{ public static int Answer() {{ return 42; }} }}' -OutputAssembly $out; \
         if ((Test-Path $out) -and ((Get-Item $out).Length -gt 0)) {{ 'BUILT' }} else {{ 'MISSING' }}"
    );
    let proposal = action(
        &context,
        "run_command",
        json!({"command": command, "timeout_ms": 120_000}),
    )
    .await;
    assert_eq!(proposal.summary()["environment"], json!([NAME]));
    let result = ToolExecutor::new()
        .execute(&context, proposal)
        .await
        .unwrap();
    std::env::remove_var(NAME);
    assert_eq!(
        result["success"], true,
        "{}{}",
        result["stdout"], result["stderr"]
    );
    assert!(result["stdout"].as_str().unwrap().contains("BUILT"));
    let dll = target.join("fixture.dll");
    assert!(dll.is_file(), "the offline build produced no output");
    assert!(std::fs::metadata(dll).unwrap().len() > 0);
}

/// A repository with a local identity, so SafeGit (which reads no global config) can commit.
fn repository(root: &Path) -> bool {
    test_git(root, &["init", "-q"])
        && test_git(root, &["config", "--local", "user.name", "Test"])
        && test_git(
            root,
            &["config", "--local", "user.email", "test@example.invalid"],
        )
}

#[tokio::test]
async fn git_add_commit_branch_and_switch_are_exact_and_never_run_hooks() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(root.path()) {
        return;
    }
    // A repository config that names a program must not start it. `SafeGit` blanks this setting;
    // without that, the index refresh would try to run it.
    test_git(
        root.path(),
        &[
            "config",
            "--local",
            "core.fsmonitor",
            "definitely-not-a-real-fsmonitor-program",
        ],
    );
    std::fs::write(root.path().join("file.txt"), "first\n").unwrap();
    let ctx = context(root.path(), output.path());
    let add = action(&ctx, "git_add", json!({"paths":["file.txt"]})).await;
    assert_eq!(add.summary()["paths"], json!(["file.txt"]));
    ToolExecutor::new().execute(&ctx, add).await.unwrap();
    let staged = read(&ctx, "git_diff", json!({"staged":true})).await;
    assert!(staged["content"].as_str().unwrap().contains("+first"));

    // A repository hook that would leave a marker if it ran. The commit disables hooks.
    let hooks = root.path().join(".git").join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let marker = root.path().join("hook-ran.txt");
    std::fs::write(
        hooks.join("pre-commit"),
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    let commit = action(&ctx, "git_commit", json!({"message":"first commit"})).await;
    assert_eq!(commit.summary()["hooksDisabled"], true);
    assert_eq!(commit.summary()["message"], "first commit");
    let result = ToolExecutor::new().execute(&ctx, commit).await.unwrap();
    assert_eq!(result["status"], "ok");
    assert!(!marker.exists(), "repository hooks must not run");
    let log = read(&ctx, "git_log", json!({"count":5})).await;
    assert!(log["content"].as_str().unwrap().contains("first commit"));

    let branch = action(&ctx, "git_create_branch", json!({"branch":"feature/x"})).await;
    assert_eq!(branch.summary()["branch"], "feature/x");
    ToolExecutor::new().execute(&ctx, branch).await.unwrap();
    // Uncommitted changes are in the way, so the switch refuses before touching anything.
    std::fs::write(root.path().join("file.txt"), "dirty\n").unwrap();
    let refused = ToolExecutor::new()
        .prepare(&ctx, "git_switch", &json!({"branch":"feature/x"}))
        .await;
    assert!(refused.is_err_and(|error| error.contains("Uncommitted changes")));

    // One exact tuple per call: the same arguments share a grant and a new message does not.
    let staged = action(&ctx, "git_add", json!({"paths":["file.txt"]})).await;
    ToolExecutor::new().execute(&ctx, staged).await.unwrap();
    let first = action(&ctx, "git_commit", json!({"message":"first commit"})).await;
    let same = action(&ctx, "git_commit", json!({"message":"first commit"})).await;
    let other = action(&ctx, "git_commit", json!({"message":"other"})).await;
    assert_eq!(
        git::grant_key(&first.summary()),
        git::grant_key(&same.summary())
    );
    assert_ne!(
        git::grant_key(&first.summary()),
        git::grant_key(&other.summary())
    );
}

/// The tools read and write line ends as the user's own git does. Git for Windows sets
/// `core.autocrlf` in its system config, which `SafeGit` does not read: without it one edited line
/// was shown as a change of the whole file, `git_add` stored CRLF in the repository, and
/// `git_switch` left LF files where the user's git writes CRLF.
#[tokio::test]
async fn git_tools_follow_the_users_own_line_endings() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(root.path()) {
        return;
    }
    // What the user's git does on this machine is what the tools have to do.
    let own = std::process::Command::new("git")
        .args(["config", "--get", "core.autocrlf"])
        .current_dir(root.path())
        .output()
        .unwrap();
    let own = String::from_utf8(own.stdout).unwrap().trim().to_owned();
    let end = if own == "true" { "\r\n" } else { "\n" };
    let setting = format!(
        "core.autocrlf={}",
        if own.is_empty() { "false" } else { &own }
    );
    let users_git = |args: &[&str]| {
        assert!(test_git(
            root.path(),
            &[&["-c", setting.as_str()], args].concat()
        ));
    };
    let on_disk = |middle: &str| format!("one{end}{middle}{end}three{end}");
    let file = root.path().join("a.txt");
    std::fs::write(&file, on_disk("two")).unwrap();
    users_git(&["add", "a.txt"]);
    users_git(&["commit", "-q", "-m", "first"]);
    users_git(&["branch", "other"]);

    std::fs::write(&file, on_disk("2")).unwrap();
    let ctx = context(root.path(), output.path());
    let changed = |diff: Value| {
        diff["content"]
            .as_str()
            .unwrap()
            .lines()
            .filter(|line| line.starts_with(['+', '-']))
            .filter(|line| !line.starts_with("+++") && !line.starts_with("---"))
            .map(|line| line.trim_end().to_owned())
            .collect::<Vec<_>>()
    };
    let shown = changed(read(&ctx, "git_diff", json!({})).await);
    let add = action(&ctx, "git_add", json!({"paths":["a.txt"]})).await;
    ToolExecutor::new().execute(&ctx, add).await.unwrap();
    let stored = std::process::Command::new("git")
        .args(["cat-file", "blob", ":a.txt"])
        .current_dir(root.path())
        .output()
        .unwrap();
    let commit = action(&ctx, "git_commit", json!({"message":"second"})).await;
    ToolExecutor::new().execute(&ctx, commit).await.unwrap();
    // Written again as it is: not a change, so not in the way of a switch.
    std::fs::write(&file, on_disk("2")).unwrap();
    let switch = action(&ctx, "git_switch", json!({"branch":"other"})).await;
    ToolExecutor::new().execute(&ctx, switch).await.unwrap();
    assert_eq!(
        (
            shown,
            String::from_utf8(stored.stdout).unwrap(),
            std::fs::read_to_string(&file).unwrap(),
        ),
        (
            vec!["-two".to_owned(), "+2".to_owned()],
            "one\n2\nthree\n".to_owned(),
            on_disk("two"),
        )
    );
}

#[test]
fn a_commit_disables_hooks_signing_and_maintenance() {
    let author = git::Identity {
        name: "Test Author".into(),
        email: "test@example.invalid".into(),
    };
    let config = git::commit_config(&["filter.x.clean=".to_owned()], &author);
    assert!(config.iter().any(|setting| setting == "filter.x.clean="));
    assert!(config
        .iter()
        .any(|setting| setting == "user.name=Test Author"));
    assert!(config
        .iter()
        .any(|setting| setting == "user.email=test@example.invalid"));
    assert!(config.iter().any(|setting| setting == "gc.auto=0"));
    assert!(config
        .iter()
        .any(|setting| setting == "maintenance.auto=false"));
    // SafeGit's own empty hooks folder is the authority; no empty-value override is passed.
    assert!(!config
        .iter()
        .any(|setting| setting.starts_with("core.hooksPath")));
    // The bypass flag is not part of this tool's vocabulary at all.
    assert!(!config.iter().any(|setting| setting.contains("no-verify")));
}

#[tokio::test]
async fn git_add_refuses_a_filtered_file_and_switch_refuses_a_filtered_branch() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(root.path()) {
        return;
    }
    let ctx = context(root.path(), output.path());
    std::fs::write(root.path().join(".gitattributes"), "*.bin filter=lfs\n").unwrap();
    std::fs::write(root.path().join("data.bin"), "not really binary\n").unwrap();
    let refused = ToolExecutor::new()
        .prepare(&ctx, "git_add", &json!({"paths":["data.bin"]}))
        .await;
    assert!(refused.is_err_and(|error| error.contains("data.bin") && error.contains("filter")));
    // Leave a clean working tree before the switch check: an untracked file would otherwise be
    // refused as an uncommitted change before the filter scan runs.
    std::fs::remove_file(root.path().join("data.bin")).unwrap();

    // A branch whose tree sets a filter may not be checked out: the filter would be skipped.
    assert!(test_git(root.path(), &["checkout", "-q", "-b", "base"]));
    assert!(test_git(root.path(), &["add", ".gitattributes"]));
    assert!(test_git(root.path(), &["commit", "-q", "-m", "attributes"]));
    assert!(test_git(root.path(), &["checkout", "-q", "-b", "filtered"]));
    assert!(test_git(root.path(), &["checkout", "-q", "base"]));
    assert!(test_git(root.path(), &["rm", "-q", ".gitattributes"]));
    assert!(test_git(
        root.path(),
        &["commit", "-q", "-m", "without attributes"]
    ));
    assert!(test_git(root.path(), &["checkout", "-q", "-b", "clean"]));
    assert!(test_git(root.path(), &["checkout", "-q", "base"]));
    let filtered = ToolExecutor::new()
        .prepare(&ctx, "git_switch", &json!({"branch":"filtered"}))
        .await;
    assert!(filtered.is_err_and(|error| error.contains(".gitattributes")));

    // The repository's own info/attributes is checked too.
    let info = root.path().join(".git").join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("attributes"), "*.x filter=lfs\n").unwrap();
    let from_info = ToolExecutor::new()
        .prepare(&ctx, "git_switch", &json!({"branch":"clean"}))
        .await;
    assert!(from_info.is_err_and(|error| error.contains("info/attributes")));
    std::fs::remove_file(info.join("attributes")).unwrap();

    // A configured filter driver without an attribute is harmless and must keep working.
    for (key, value) in [
        ("filter.lfs.clean", "cat"),
        ("filter.lfs.smudge", "cat"),
        ("filter.lfs.required", "false"),
    ] {
        assert!(test_git(root.path(), &["config", "--local", key, value]));
    }
    assert!(ToolExecutor::new()
        .prepare(&ctx, "git_switch", &json!({"branch":"clean"}))
        .await
        .is_ok());
    std::fs::write(root.path().join("plain.txt"), "plain\n").unwrap();
    assert!(ToolExecutor::new()
        .prepare(&ctx, "git_add", &json!({"paths":["plain.txt"]}))
        .await
        .is_ok());
}

#[tokio::test]
async fn a_commit_uses_the_global_author_when_the_repository_has_none() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !test_git(root.path(), &["init", "-q"]) {
        return;
    }
    // Deliberately no local user.name/user.email: the user's file is the only source.
    let home = output.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        "[user]\n\tname = Global Author\n\temail = global@example.invalid\n",
    )
    .unwrap();
    std::fs::write(root.path().join("file.txt"), "content\n").unwrap();
    assert!(test_git(root.path(), &["add", "file.txt"]));
    let ctx = context(root.path(), output.path());
    let commit = action(&ctx, "git_commit", json!({"message":"from global"})).await;
    assert_eq!(commit.summary()["author"]["name"], "Global Author");
    assert_eq!(
        commit.summary()["author"]["email"],
        "global@example.invalid"
    );
    let result = ToolExecutor::new().execute(&ctx, commit).await.unwrap();
    assert_eq!(result["status"], "ok");
}

#[tokio::test]
async fn a_repository_author_wins_over_the_users_global_file() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(root.path()) {
        return;
    }
    let home = output.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        "[user]\n\tname = Global Author\n\temail = global@example.invalid\n",
    )
    .unwrap();
    std::fs::write(root.path().join("file.txt"), "content\n").unwrap();
    assert!(test_git(root.path(), &["add", "file.txt"]));
    let ctx = context(root.path(), output.path());
    let commit = action(&ctx, "git_commit", json!({"message":"from repository"})).await;
    assert_eq!(commit.summary()["author"]["name"], "Test");
    assert_eq!(commit.summary()["author"]["email"], "test@example.invalid");
}

#[tokio::test]
async fn a_commit_without_any_author_is_refused_before_approval() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !test_git(root.path(), &["init", "-q"]) {
        return;
    }
    std::fs::write(root.path().join("file.txt"), "content\n").unwrap();
    assert!(test_git(root.path(), &["add", "file.txt"]));
    let ctx = context(root.path(), output.path());
    // Keep the lookup out of any real XDG config on this machine.
    let previous = std::env::var_os("XDG_CONFIG_HOME");
    std::env::set_var("XDG_CONFIG_HOME", output.path().join("home"));
    let refused = ToolExecutor::new()
        .prepare(&ctx, "git_commit", &json!({"message":"no author"}))
        .await;
    match previous {
        Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
        None => std::env::remove_var("XDG_CONFIG_HOME"),
    }
    assert!(refused.is_err_and(|error| error.contains("user.name")));
}

#[tokio::test]
async fn a_signed_commit_setting_does_not_start_a_signing_program() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(root.path()) {
        return;
    }
    std::fs::write(root.path().join("file.txt"), "content\n").unwrap();
    assert!(test_git(root.path(), &["add", "file.txt"]));
    // A file that is not an executable: if git tried to sign, it could not start it. The commit
    // succeeds only because no signing program is started.
    let marker = root.path().join("gpg-marker");
    std::fs::write(&marker, "not a program\n").unwrap();
    assert!(test_git(
        root.path(),
        &["config", "--local", "commit.gpgSign", "true"]
    ));
    assert!(test_git(
        root.path(),
        &["config", "--local", "gpg.program", marker.to_str().unwrap()]
    ));
    let ctx = context(root.path(), output.path());
    let commit = action(&ctx, "git_commit", json!({"message":"unsigned"})).await;
    let result = ToolExecutor::new().execute(&ctx, commit).await.unwrap();
    assert_eq!(result["status"], "ok");
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "not a program\n");
}

#[tokio::test]
async fn git_writes_refuse_an_unknown_branch_and_an_invalid_name() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !repository(root.path()) {
        return;
    }
    std::fs::write(root.path().join("a.txt"), "a").unwrap();
    let ctx = context(root.path(), output.path());
    assert!(ToolExecutor::new()
        .prepare(&ctx, "git_switch", &json!({"branch":"missing"}))
        .await
        .is_err());
    for name in ["-x", "a..b", "a b", "a~b", "a:b", "a.lock"] {
        assert!(
            ToolExecutor::new()
                .prepare(&ctx, "git_create_branch", &json!({"branch":name}))
                .await
                .is_err(),
            "{name}"
        );
    }
}

#[tokio::test]
async fn web_fetch_prepares_an_exact_url_and_refuses_a_non_web_or_credentialed_url() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let prepared = action(&ctx, "web_fetch", json!({"url":"https://example.com/a"})).await;
    assert_eq!(prepared.summary()["url"], "https://example.com/a");
    assert_eq!(prepared.summary()["host"], "example.com");
    for url in ["file:///etc/passwd", "https://user:secret@example.com/"] {
        assert!(ToolExecutor::new()
            .prepare(&ctx, "web_fetch", &json!({"url":url}))
            .await
            .is_err());
    }
}

#[tokio::test]
async fn read_skill_takes_a_name_only_and_never_a_path() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let skill = ctx.skills_dir.join("release");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: release\ndescription: Tag a release\n---\nTag it.\n",
    )
    .unwrap();
    let prepared = ToolExecutor::new()
        .prepare(&ctx, "read_skill", &json!({"name":"release"}))
        .await
        .unwrap();
    match prepared {
        PreparedTool::ReadOnly(value) => {
            assert_eq!(value["name"], "release");
            assert!(value["content"].as_str().unwrap().contains("Tag it."));
        }
        PreparedTool::Action(_) => panic!("read_skill must never need an approval"),
    }
    // A name the model chose can never become a path outside the skills folder.
    for name in ["../release", "release/SKILL.md", "", "missing"] {
        assert!(ToolExecutor::new()
            .prepare(&ctx, "read_skill", &json!({"name":name}))
            .await
            .is_err());
    }
    // Plan mode keeps read-only tools, and a skill is one.
    let mut plan = context(root.path(), output.path());
    plan.plan_mode = true;
    assert!(ToolExecutor::new()
        .prepare(&plan, "read_skill", &json!({"name":"release"}))
        .await
        .is_ok());
    // A skill the user turned off is not readable through the tool either, and the answer is the
    // same one a name that was never installed gets. The choice file lives beside the skills folder
    // (the data directory), exactly where the app writes it.
    std::fs::write(
        ctx.skills_dir
            .parent()
            .expect("the skills folder sits in the data directory")
            .join("native-skills.json"),
        "{\"disabled\":[\"release\"]}",
    )
    .unwrap();
    let error = ToolExecutor::new()
        .prepare(&ctx, "read_skill", &json!({"name":"release"}))
        .await
        .err()
        .expect("a disabled skill is not readable");
    assert_eq!(error, "There is no skill with that name");
}

#[tokio::test]
async fn read_skill_reads_a_listed_file_by_exact_path_and_is_still_read_only() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let skill = ctx.skills_dir.join("release");
    std::fs::create_dir_all(skill.join("references")).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: release\ndescription: Tag a release\nallowed-tools: Bash(*)\n---\nTag it.\n",
    )
    .unwrap();
    std::fs::write(skill.join("references/x.md"), "the x reference").unwrap();
    // The schema admits the longest path a listing can return: `references` and four 64-character parts.
    let schema = ToolExecutor::definitions();
    let read_skill = schema
        .iter()
        .find(|tool| tool["function"]["name"] == "read_skill")
        .unwrap();
    let limit = read_skill["function"]["parameters"]["properties"]["file"]["maxLength"]
        .as_u64()
        .unwrap();
    assert!(
        limit as usize >= "references".len() + 4 * (1 + 64),
        "{limit}"
    );
    std::fs::write(ctx.skills_dir.join("secret.md"), "not a skill file").unwrap();

    // The listing comes with the skill, and its suggestion is only that.
    let listed = match ToolExecutor::new()
        .prepare(&ctx, "read_skill", &json!({"name":"release"}))
        .await
        .unwrap()
    {
        PreparedTool::ReadOnly(value) => value,
        PreparedTool::Action(_) => panic!("read_skill must never need an approval"),
    };
    assert_eq!(listed["files"][0]["path"], "references/x.md");
    assert_eq!(listed["allowedTools"], json!(["Bash(*)"]));

    let file = json!({"name":"release","file":"references/x.md"});
    for plan_mode in [false, true] {
        let mut ctx = context(root.path(), output.path());
        ctx.plan_mode = plan_mode;
        match ToolExecutor::new()
            .prepare(&ctx, "read_skill", &file)
            .await
            .unwrap()
        {
            PreparedTool::ReadOnly(value) => assert_eq!(value["content"], "the x reference"),
            PreparedTool::Action(_) => panic!("reading a skill's file must never need an approval"),
        }
    }

    // A path that is not in the listing is refused, whatever it points at.
    for bad in [
        "../release/SKILL.md",
        "../secret.md",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "references/../SKILL.md",
        "SKILL.md",
    ] {
        let error = ToolExecutor::new()
            .prepare(&ctx, "read_skill", &json!({"name":"release","file":bad}))
            .await
            .err()
            .expect("an unlisted path is refused");
        assert_eq!(error, "That skill has no such file", "{bad}");
    }
    // The file does not widen the name: a name that is not a skill is still not one.
    assert!(ToolExecutor::new()
        .prepare(
            &ctx,
            "read_skill",
            &json!({"name":"../release","file":"references/x.md"})
        )
        .await
        .is_err());
    // An argument the tool does not have is still refused.
    assert!(ToolExecutor::new()
        .prepare(
            &ctx,
            "read_skill",
            &json!({"name":"release","path":"references/x.md"})
        )
        .await
        .is_err());
}

#[tokio::test]
async fn web_search_needs_a_provider_an_exact_query_and_is_allowed_in_plan_mode() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), output.path());
    // Off is not a fallback: without a chosen provider the tool cannot be prepared at all.
    let Err(error) = ToolExecutor::new()
        .prepare(&ctx, "web_search", &json!({"query":"rust"}))
        .await
    else {
        panic!("search with no provider must be refused");
    };
    assert!(error.contains("off in Settings"), "{error}");

    use crate::native::web_search::{Provider, Reranker, Scraper, Search, Service};
    let search = |provider: Provider, fallback, keys: &[(Service, &str)]| Search {
        provider: Some(provider),
        fallback,
        scraper: Scraper::Builtin,
        reranker: Reranker::Local,
        searxng_url: None,
        keys: keys
            .iter()
            .map(|(service, key)| (*service, (*key).to_owned()))
            .collect(),
        endpoints: crate::native::web_search::Endpoints::default(),
        resting: Default::default(),
    };
    ctx.web_search = Some(search(Provider::Exa, None, &[]));
    for query in ["", "   ", "line\nbreak", "tab\there"] {
        assert!(
            ToolExecutor::new()
                .prepare(&ctx, "web_search", &json!({"query":query}))
                .await
                .is_err(),
            "{query:?}"
        );
    }
    assert!(ToolExecutor::new()
        .prepare(&ctx, "web_search", &json!({"query":"q".repeat(401)}))
        .await
        .is_err());
    let prepared = action(&ctx, "web_search", json!({"query":"  rust json  "})).await;
    let summary = prepared.summary();
    assert_eq!(summary["tool"], "web_search");
    assert_eq!(summary["query"], "rust json");
    assert_eq!(summary["provider"], "Exa");
    assert_eq!(summary["providerId"], "exa");
    assert_eq!(summary["hasKey"], false);
    assert_eq!(summary["fallback"], Value::Null);
    assert_eq!(summary["scraper"], "builtin");
    assert_eq!(summary["reranker"], "local");
    assert_eq!(summary["readsPages"], true);
    assert_eq!(summary["grantKey"], "exa|builtin|local||");
    assert_eq!(summary["date"], Value::Null);
    assert_eq!(summary["news"], false);

    // date, country and news are checked before any approval.
    let prepared = action(
        &ctx,
        "web_search",
        json!({"query":"rust","date":"w","country":"DE","news":true}),
    )
    .await;
    let summary = prepared.summary();
    assert_eq!(summary["date"], "w");
    assert_eq!(summary["country"], "de");
    assert_eq!(summary["news"], true);
    for bad in [
        json!({"query":"rust","date":"week"}),
        json!({"query":"rust","country":"deu"}),
        json!({"query":"rust","country":"d1"}),
        json!({"query":"rust","news":"yes"}),
    ] {
        assert!(
            ToolExecutor::new()
                .prepare(&ctx, "web_search", &bad)
                .await
                .is_err(),
            "{bad}"
        );
    }

    // The approval never carries a key, even when one is configured, and names the fallback.
    ctx.web_search = Some(search(
        Provider::Serper,
        Some(Provider::Tavily),
        &[(Service::Serper, "secret-value")],
    ));
    let prepared = action(&ctx, "web_search", json!({"query":"rust"})).await;
    let summary = prepared.summary();
    assert!(!summary.to_string().contains("secret-value"));
    assert_eq!(summary["provider"], "Serper");
    assert_eq!(summary["hasKey"], true);
    assert_eq!(summary["fallback"], "Tavily");
    assert_eq!(
        summary["services"][0],
        json!({"id":"serper","name":"Serper","hasKey":true})
    );
    assert_eq!(
        summary["services"][1],
        json!({"id":"tavily","name":"Tavily","hasKey":false})
    );

    // Serper with no key and no fallback leaves its place to the free services, all of them named.
    ctx.web_search = Some(search(Provider::Serper, None, &[]));
    let prepared = action(&ctx, "web_search", json!({"query":"rust"})).await;
    let summary = prepared.summary();
    assert_eq!(summary["provider"], "Parallel");
    assert_eq!(summary["fallback"], "Exa, TinyFish, Firecrawl, Tavily");
    assert_eq!(
        summary["providerIds"],
        json!(["parallel", "exa", "tinyfish", "firecrawl", "tavily"])
    );
    assert_eq!(summary["hasKey"], false);

    // One that failed a moment ago is asked last, and the card says so.
    let config = search(Provider::Serper, None, &[]);
    config.resting.failed(Provider::Parallel);
    ctx.web_search = Some(config);
    let prepared = action(&ctx, "web_search", json!({"query":"rust"})).await;
    let summary = prepared.summary();
    assert_eq!(summary["provider"], "Exa");
    assert_eq!(summary["fallback"], "TinyFish, Firecrawl, Tavily, Parallel");

    // SearXNG with no address cannot search, and says what is missing.
    ctx.web_search = Some(search(Provider::Searxng, None, &[]));
    let Err(error) = ToolExecutor::new()
        .prepare(&ctx, "web_search", &json!({"query":"rust"}))
        .await
    else {
        panic!("SearXNG without an address must be refused");
    };
    assert!(error.contains("SearXNG needs its address"), "{error}");
    ctx.web_search = Some(search(Provider::Exa, None, &[]));

    // Research is what plan mode is for: the web readers may run after their approval, while a
    // write is still refused.
    ctx.plan_mode = true;
    assert!(ToolExecutor::new()
        .prepare(&ctx, "web_search", &json!({"query":"rust"}))
        .await
        .is_ok());
    assert!(ToolExecutor::new()
        .prepare(&ctx, "web_fetch", &json!({"url":"https://example.com/"}))
        .await
        .is_ok());
    assert!(ToolExecutor::new()
        .prepare(&ctx, "write_file", &json!({"path":"x","content":"y"}))
        .await
        .is_err());

    // A delegated child never searches, even with a provider on.
    ctx.plan_mode = false;
    ctx.isolated_worktree = true;
    let Err(error) = ToolExecutor::new()
        .prepare(&ctx, "web_search", &json!({"query":"rust"}))
        .await
    else {
        panic!("a delegated child must not search");
    };
    assert!(error.contains("delegated"), "{error}");
    let Err(error) = ToolExecutor::new()
        .prepare(&ctx, "web_fetch", &json!({"url":"https://example.com/"}))
        .await
    else {
        panic!("a delegated child must not fetch");
    };
    assert!(error.contains("delegated"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_new_file_follows_the_umask_and_an_existing_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::write(&plain, "x").unwrap();

    let created = dir.path().join("created");
    let staged = files::stage(&created, b"x", None).unwrap();
    files::install(&staged, &created, true).unwrap();
    assert_eq!(mode(&created), mode(&plain));

    let private = dir.path().join("private");
    std::fs::write(&private, "x").unwrap();
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600)).unwrap();
    let staged = files::stage(&private, b"y", None).unwrap();
    files::install(&staged, &private, false).unwrap();
    assert_eq!(mode(&private), 0o600);
}

#[tokio::test]
async fn file_tools_never_write_into_the_apps_data_folder() {
    // A home folder opened as a project holds `~/.ai-bridge`, whose files are the user's grants.
    let home = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let data = home.path().join(".ai-bridge");
    std::fs::create_dir_all(data.join("plugins")).unwrap();
    std::fs::write(data.join("native-hooks.json"), "{}").unwrap();
    let mut ctx = context(home.path(), output.path());
    ctx.data_dir = Some(data.clone());
    for (name, args) in [
        (
            "write_file",
            json!({"path":".ai-bridge/native-hooks-grant.json","content":"{}"}),
        ),
        (
            "write_file",
            json!({"path":".ai-bridge/native-hooks.json","content":"[]"}),
        ),
        (
            "edit_file",
            json!({"path":".ai-bridge/native-hooks.json","old_string":"{}","new_string":"[]"}),
        ),
        (
            "apply_patch",
            json!({"edits":[{"path":".ai-bridge/plugins/plugin.json","content":"{}"}]}),
        ),
    ] {
        let error = match ToolExecutor::new().prepare(&ctx, name, &args).await {
            Err(error) => error,
            Ok(_) => panic!("{name} {args} was not refused"),
        };
        assert!(error.contains("data folder"), "{name}: {error}");
    }
    assert_eq!(
        std::fs::read_to_string(data.join("native-hooks.json")).unwrap(),
        "{}"
    );
    assert!(!data.join("native-hooks-grant.json").exists());
    // Beside it, the home folder is an ordinary workspace.
    action(
        &ctx,
        "write_file",
        json!({"path":"notes.txt","content":"fine"}),
    )
    .await;
    // A root the app made inside its data folder, a child task's worktree, is that child's own.
    let worktree = data
        .join("native-worktrees")
        .join("4b1f2c1e-8f43-4c1a-9a43-0c2f8f1d7e55")
        .join("tree");
    std::fs::create_dir_all(&worktree).unwrap();
    let mut child = context(&worktree.canonicalize().unwrap(), output.path());
    child.data_dir = Some(data.clone());
    let edit = action(
        &child,
        "write_file",
        json!({"path":"file.txt","content":"child"}),
    )
    .await;
    ToolExecutor::new().execute(&child, edit).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(worktree.join("file.txt")).unwrap(),
        "child"
    );
}

/// The data folder itself opened as a project is no task folder: a file tool still cannot change the
/// user's permission rules or any other global file in it, nor a task package's own records. Only
/// the worktree the app made for a task stays writable.
#[tokio::test]
async fn the_data_folder_opened_as_a_project_keeps_its_global_files_from_file_tools() {
    let home = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let data = home.path().join(".ai-bridge");
    let package = data
        .join("native-worktrees")
        .join("4b1f2c1e-8f43-4c1a-9a43-0c2f8f1d7e55");
    std::fs::create_dir_all(package.join("tree")).unwrap();
    std::fs::write(package.join("owner.json"), "{}").unwrap();
    std::fs::write(package.join("tree").join("work.txt"), "before").unwrap();
    let rules = r#"{"rules":[],"deny":[]}"#;
    std::fs::write(data.join("native-permission-rules.json"), rules).unwrap();
    for root in [data.clone(), data.join("native-worktrees"), package.clone()] {
        let mut ctx = context(&root.canonicalize().unwrap(), output.path());
        ctx.data_dir = Some(data.clone());
        let in_data = |name: &str| {
            data.join(name)
                .strip_prefix(&root)
                .map(Path::to_path_buf)
                .ok()
        };
        let mut refused = vec![
            (
                "write_file",
                json!({"path":package.join("owner.json"),"content":"[]"}),
            ),
            (
                "edit_file",
                json!({"path":package.join("owner.json"),"old_string":"{}","new_string":"[]"}),
            ),
        ];
        if let Some(rules_path) = in_data("native-permission-rules.json") {
            refused.push((
                "write_file",
                json!({"path":rules_path,"content":r#"{"rules":[{"prefix":"rm"}]}"#}),
            ));
            refused.push((
                "edit_file",
                json!({"path":rules_path,"old_string":"\"deny\":[]","new_string":"\"deny\":[{}]"}),
            ));
            refused.push((
                "apply_patch",
                json!({"edits":[{"path":rules_path,"content":"{}"}]}),
            ));
            refused.push((
                "write_file",
                json!({"path":in_data("native-hooks.json").unwrap(),"content":"{}"}),
            ));
        }
        for (name, args) in refused {
            let error = match ToolExecutor::new().prepare(&ctx, name, &args).await {
                Err(error) => error,
                Ok(_) => panic!("{name} {args} was not refused from {}", root.display()),
            };
            assert!(error.contains("data folder"), "{name}: {error}");
        }
    }
    assert_eq!(
        std::fs::read_to_string(data.join("native-permission-rules.json")).unwrap(),
        rules
    );
    assert_eq!(
        std::fs::read_to_string(package.join("owner.json")).unwrap(),
        "{}"
    );
    assert!(!data.join("native-hooks.json").exists());
    // The task's own worktree, opened as its root, is edited as any workspace is.
    let tree = package.join("tree").canonicalize().unwrap();
    let mut task = context(&tree, output.path());
    task.data_dir = Some(data.clone());
    let edit = action(
        &task,
        "edit_file",
        json!({"path":"work.txt","old_string":"before","new_string":"after"}),
    )
    .await;
    ToolExecutor::new().execute(&task, edit).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(tree.join("work.txt")).unwrap(),
        "after"
    );
}

/// A home folder opened as a project holds `~/.ai-bridge`, whose credential files no file tool
/// returns: `read_file` refuses them with no card, a search does not open them and a listing shows
/// only their names. A secret of the project itself still reads after its card.
#[tokio::test]
async fn the_apps_own_credentials_never_come_back_from_a_read_or_a_search() {
    let home = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let data = home.path().join(".ai-bridge");
    std::fs::create_dir_all(data.join("accounts")).unwrap();
    let key = "sk-fake-provider-key-0123456789";
    for name in [
        "native-provider.json",
        "native-provider.json.bad",
        "native-provider-oauth.json",
        "native-mcp-oauth.json",
        "native-web-search.json",
        "remote-access.json",
        "grant-key",
        "accounts.json",
        "accounts/one.json",
    ] {
        std::fs::write(data.join(name), format!("{{\"apiKey\":\"{key}\"}}\n")).unwrap();
    }
    std::fs::write(data.join("settings.js"), "{\"theme\":\"dark\"}\n").unwrap();
    let mut ctx = context(home.path(), output.path());
    ctx.data_dir = Some(data.clone());
    for name in [
        ".ai-bridge/native-provider.json",
        ".AI-BRIDGE/Native-Provider.json",
        ".ai-bridge/native-provider.json.bad",
        ".ai-bridge/native-provider-oauth.json",
        ".ai-bridge/native-mcp-oauth.json",
        ".ai-bridge/native-web-search.json",
        ".ai-bridge/remote-access.json",
        ".ai-bridge/grant-key",
        ".ai-bridge/accounts.json",
        ".ai-bridge/accounts/one.json",
    ] {
        if cfg!(not(windows)) && name.contains("AI-BRIDGE") {
            continue;
        }
        let error = match ToolExecutor::new()
            .prepare(&ctx, "read_file", &json!({"path":name}))
            .await
        {
            Err(error) => error,
            Ok(PreparedTool::ReadOnly(value)) => panic!("{name} was read: {value}"),
            Ok(_) => panic!("{name} asked for a card"),
        };
        assert!(error.contains("AI Bridge's own credentials"), "{error}");
        assert!(!error.contains(key));
    }
    // No card either, so full-access mode has nothing to approve. A search does not open them.
    let found = read(
        &ctx,
        "search_files",
        json!({"query":"sk-fake","path":".ai-bridge"}),
    )
    .await;
    assert!(!found.to_string().contains(key), "{found}");
    let found = read(&ctx, "search_files", json!({"query":"apiKey"})).await;
    assert!(!found.to_string().contains(key), "{found}");
    // An ordinary file beside them is read and searched as before.
    let settings = read(&ctx, "read_file", json!({"path":".ai-bridge/settings.js"})).await;
    assert!(settings["content"].as_str().unwrap().contains("dark"));
    let found = read(&ctx, "search_files", json!({"query":"theme"})).await;
    assert!(found["content"].as_str().unwrap().contains("settings.js"));
    // A project's own `.env` still reads through its card.
    std::fs::write(home.path().join(".env"), "TOKEN=x\n").unwrap();
    let card = action(&ctx, "read_file", json!({"path":".env"})).await;
    assert_eq!(card.summary()["secretFile"], true);
    // A project's own `.ai-bridge/settings.json` is not one of these.
    assert!(!paths::is_app_secret_file(Path::new(
        "project/.ai-bridge/settings.json"
    )));
    assert!(paths::is_app_secret_file(Path::new(
        "home/.ai-bridge/accounts/id.json"
    )));
}

#[tokio::test]
async fn read_file_reads_a_pdf_as_its_text_by_page_and_by_line() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    std::fs::write(
        root.path().join("spec.pdf"),
        pdf::sample(&[Some("Scope of work"), None, Some("Delivery dates")]),
    )
    .unwrap();
    let whole = read(&ctx, "read_file", json!({"path":"spec.pdf"})).await;
    let content = whole["content"].as_str().unwrap();
    assert!(content.starts_with("1: --- Page 1 of 3 ---\n2: Scope of work"));
    assert!(content.contains("--- Page 3 of 3 ---") && content.contains("Delivery dates"));
    assert_eq!(whole["format"], "pdf");
    assert_eq!(whole["pdfPages"], 3);
    assert!(whole.get("sha256").is_none());
    assert!(whole["notice"]
        .as_str()
        .unwrap()
        .contains("Pages with no text"));
    let page = read(
        &ctx,
        "read_file",
        json!({"path":"spec.pdf","offset":2,"limit":1}),
    )
    .await;
    assert_eq!(page["content"], "2: Scope of work");
    assert_eq!(page["nextOffset"], 3);
    assert!(page["notice"]
        .as_str()
        .unwrap()
        .contains("call read_file with offset 3"));
}

#[tokio::test]
async fn read_file_reads_a_workbook_and_a_document_as_their_text_by_content() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), output.path());
    let workbook = office::sample_zip(&[
        (
            "xl/workbook.xml",
            b"<workbook><sheets><sheet name=\"Prices\"/></sheets></workbook>",
        ),
        (
            "xl/worksheets/sheet1.xml",
            b"<worksheet><sheetData><row><c><v>1</v></c><c><v>2</v></c></row><row><c><v>3</v></c></row></sheetData></worksheet>",
        ),
    ]);
    // The name does not matter; the content does.
    std::fs::write(root.path().join("table.dat"), workbook).unwrap();
    let sheet = read(&ctx, "read_file", json!({"path":"table.dat"})).await;
    assert_eq!(
        sheet["content"].as_str().unwrap(),
        "1: ## Sheet: Prices\n2: 1\t2\n3: 3"
    );
    assert_eq!(sheet["format"], "xlsx");
    assert_eq!(sheet["sheets"], json!(["Prices"]));
    assert!(sheet.get("sha256").is_none());

    std::fs::write(
        root.path().join("spec.docx"),
        office::sample_docx(&["Scope of work", "Delivery dates"]),
    )
    .unwrap();
    let page = read(
        &ctx,
        "read_file",
        json!({"path":"spec.docx","offset":2,"limit":1}),
    )
    .await;
    assert_eq!(page["content"], "2: Delivery dates");
    assert_eq!(page["format"], "docx");
}
