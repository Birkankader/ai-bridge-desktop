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
        checkpoint: None,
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
        .contains(":1:hello 世界"));
    let first = read(&ctx, "read_file", json!({"path":"src/file"})).await;
    assert_eq!(first["truncated"], true);
    let output_path = first["outputPath"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(output_path).unwrap(), text);
    let mut reconstructed = String::new();
    let mut offset = 0;
    loop {
        let page = read(
            &ctx,
            "read_file",
            json!({"path":output_path,"offset":offset,"limit":701}),
        )
        .await;
        reconstructed.push_str(page["content"].as_str().unwrap());
        if let Some(next) = page["nextOffset"].as_u64() {
            offset = next;
        } else {
            break;
        }
    }
    assert_eq!(reconstructed, text);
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
    assert!(context.contains("src/other.txt:1:first hit"), "{context}");
    assert!(context.contains("src/other.txt:3:second hit"), "{context}");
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

#[tokio::test]
async fn git_tools_refuse_a_repository_above_the_workspace_and_child_worktrees() {
    let parent = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    if !test_git(parent.path(), &["init", "-q"]) {
        return;
    }
    let sub = parent.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let ctx = context(&sub, output.path());
    let error = match ToolExecutor::new()
        .prepare(&ctx, "git_status", &json!({}))
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("git_status should refuse a parent repository"),
    };
    assert!(error.contains("exact workspace root"), "{error}");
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
