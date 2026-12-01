//! Running a command once: output capture and decoding, exit codes, the timeout that ends the
//! whole tree, the output cap, and the launcher runner. The fake CLI is the program.

mod cli_support;

use ai_bridge_core::cli::command::{run_plan, Command, CommandErrorKind, CommandOptions};
use ai_bridge_core::cli::run_launcher::{run_launcher, LauncherOptions};
use ai_bridge_core::cli::spawn::LaunchPlan;
use ai_bridge_core::cli::{CliContext, Env, ExecOptions};
use cli_support::*;
use serde_json::json;
use std::time::Duration;

fn plan(args: &[&str]) -> LaunchPlan {
    LaunchPlan {
        program: FAKE_CLAUDE.to_owned(),
        args: strings(args),
        verbatim_last_arg: false,
    }
}

async fn run(
    scratch: &Scratch,
    scenario: Option<&std::path::Path>,
    args: &[&str],
    timeout: Duration,
    max_buffer: usize,
) -> Result<ai_bridge_core::cli::command::CommandResult, ai_bridge_core::cli::command::CommandError>
{
    run_plan(
        &plan(args),
        &scratch.fake_env(scenario),
        Some(scratch.path()),
        timeout,
        max_buffer,
    )
    .await
}

#[tokio::test]
async fn captures_stdout_and_stderr_of_a_command_that_succeeds() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_raw": "Kullanıcı 🧭 out" }),
            json!({ "stderr": "warn: err" }),
        ],
    );
    let result = run(
        &scratch,
        Some(&scenario),
        &[],
        Duration::from_secs(20),
        1 << 20,
    )
    .await
    .unwrap();
    assert_eq!(result.stdout.trim(), "Kullanıcı 🧭 out");
    assert_eq!(result.stderr.trim(), "warn: err");
}

#[tokio::test]
async fn a_failing_command_carries_its_output_and_exit_code() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_raw": "partial output" }),
            json!({ "stderr": "boom" }),
            json!({ "exit": 3 }),
        ],
    );
    let error = run(
        &scratch,
        Some(&scenario),
        &[],
        Duration::from_secs(20),
        1 << 20,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error.kind, CommandErrorKind::Exited(Some(3))),
        "{error}"
    );
    // So callers can classify a failure by what the command said.
    assert_eq!(error.stdout.trim(), "partial output");
    assert_eq!(error.stderr.trim(), "boom");
}

#[tokio::test]
async fn a_timeout_ends_the_whole_tree_and_keeps_what_was_printed() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_raw": "before the hang" }),
            json!({ "spawn_child": { "sleep_ms": 600_000, "pid_file": scratch.join("child.pid") }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let error = run(
        &scratch,
        Some(&scenario),
        &[],
        Duration::from_secs(3),
        1 << 20,
    )
    .await
    .unwrap_err();
    assert!(error.timed_out(), "{error}");
    assert_eq!(error.stdout.trim(), "before the hang");
    let started_pid = scratch.records()[0]["pid"].as_u64().unwrap() as u32;
    let child_pid = scratch.wait_for_pid_file("child.pid");
    wait_until_gone(started_pid);
    wait_until_gone(child_pid);
}

// A run with no time limit (the reviewing agent's turns) is given `Duration::MAX`: it waits for the
// command and ends when the command does, without overflowing the deadline.
#[tokio::test]
async fn a_command_with_no_time_limit_runs_to_its_end() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "sleep_ms": 200 }),
            json!({ "emit_raw": "after the wait" }),
        ],
    );
    let result = run(&scratch, Some(&scenario), &[], Duration::MAX, 1 << 20)
        .await
        .unwrap();
    assert_eq!(result.stdout.trim(), "after the wait");
}

// A run whose request is cancelled is dropped while its pipes are still open. `kill_on_drop` ends the
// root process only, and the Windows job (whose close kills what is in it) would be held by the two
// reader tasks until both pipes reach end of file, which a grandchild that inherited them never
// lets happen (N3 of the R3 re-validation): it must not outlive the run.
// (A runtime of its own threads: the test waits for files without yielding, and the run is a task.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_run_ends_the_tree_even_when_a_grandchild_keeps_the_pipes() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_raw": "started" }),
            json!({ "spawn_child": {
                "sleep_ms": 600_000,
                "pid_file": scratch.join("child.pid"),
                "inherit_stdio": true,
            }}),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let env = scratch.fake_env(Some(&scenario));
    let dir = scratch.path().to_owned();
    let run = tokio::spawn(async move {
        run_plan(
            &plan(&[]),
            &env,
            Some(&dir),
            Duration::from_secs(600),
            1 << 20,
        )
        .await
    });

    let child_pid = scratch.wait_for_pid_file("child.pid");
    let started_pid = scratch.records()[0]["pid"].as_u64().unwrap() as u32;
    wait_until_alive(child_pid);

    // The request goes away: the future is dropped where it waits.
    run.abort();
    assert!(run.await.unwrap_err().is_cancelled());

    wait_until_gone(started_pid);
    wait_until_gone(child_pid);
}

#[tokio::test]
async fn too_much_output_ends_the_command_and_is_reported() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_bytes": 2_000_000 }),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let error = run(
        &scratch,
        Some(&scenario),
        &[],
        Duration::from_secs(30),
        4096,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error.kind, CommandErrorKind::OutputTooLarge),
        "{error}"
    );
    assert_eq!(error.stdout.len(), 4096);
    let pid = scratch.records()[0]["pid"].as_u64().unwrap() as u32;
    wait_until_gone(pid);
}

#[tokio::test]
async fn a_program_that_does_not_exist_is_a_spawn_error_with_no_output() {
    let scratch = Scratch::new();
    let error = run_plan(
        &LaunchPlan {
            program: scratch.join("missing.exe").to_string_lossy().into_owned(),
            args: vec![],
            verbatim_last_arg: false,
        },
        &process_env(),
        None,
        Duration::from_secs(5),
        1024,
    )
    .await
    .unwrap_err();
    assert!(matches!(error.kind, CommandErrorKind::Spawn(_)));
    assert!(error.stdout.is_empty() && error.stderr.is_empty());
}

#[tokio::test]
async fn the_command_runner_runs_a_program_and_layers_the_callers_environment_on_top() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &[json!({ "emit": "$env.AI_BRIDGE_TEST_VALUE" })]);
    let command = Command::new(FAKE_CLAUDE, vec![]).with_options(CommandOptions {
        env: Some(
            scratch
                .fake_env(Some(&scenario))
                .with("AI_BRIDGE_TEST_VALUE", "layered"),
        ),
        timeout: Some(Duration::from_secs(20)),
        cwd: Some(scratch.path().to_owned()),
        ..CommandOptions::default()
    });
    let result = command.exec().await.unwrap();
    assert_eq!(result.stdout.trim(), "\"layered\"");
}

#[tokio::test]
async fn the_command_finds_its_binary_on_the_given_path() {
    let scratch = Scratch::new();
    let name = if cfg!(windows) {
        "fake-tool.exe"
    } else {
        "fake-tool"
    };
    std::fs::copy(FAKE_CLAUDE, scratch.join(name)).unwrap();
    let command = Command::new("fake-tool", vec![]).with_options(CommandOptions {
        env: Some(Env::new().with("PATH", scratch.path().to_string_lossy().into_owned())),
        ..CommandOptions::default()
    });
    assert_eq!(command.which(), Some(scratch.join(name)));
}

#[tokio::test]
async fn the_launcher_runner_reports_ok_with_combined_trimmed_output() {
    let result = run_launcher(
        FAKE_CLAUDE,
        &strings(&["--fake-echo-argv", "install", "-g", "pkg"]),
        LauncherOptions {
            timeout: Duration::from_secs(20),
            max_buffer: 1 << 20,
        },
    )
    .await
    .unwrap();
    assert!(result.ok);
    assert_eq!(result.output, r#"["install","-g","pkg"]"#);
}

#[tokio::test]
async fn a_failing_command_surfaces_its_stderr_for_classification() {
    // `runLauncher` reports `ok: false` with the text callers classify an install failure by.
    let scratch = Scratch::new();
    let scenario = scratch.scenario(
        "s.jsonl",
        &[
            json!({ "stderr": "npm error network ETIMEDOUT" }),
            json!({ "exit": 1 }),
        ],
    );
    let error = run(
        &scratch,
        Some(&scenario),
        &[],
        Duration::from_secs(20),
        1 << 20,
    )
    .await
    .unwrap_err();
    assert!(error.stderr.contains("network ETIMEDOUT"));
}

#[tokio::test]
async fn a_context_runs_claude_with_its_own_environment_and_a_timeout() {
    let scratch = Scratch::new();
    let scenario = scratch.scenario("s.jsonl", &sleeping());
    let mut env = scratch.fake_env(Some(&scenario));
    env.set("FAKE_CLAUDE_VERSION", "9.9.9 (Test)");
    let context = CliContext::from_parts(FAKE_CLAUDE, env);

    let version = context
        .exec(&strings(&["--version"]), ExecOptions::default())
        .await
        .unwrap();
    assert_eq!(version.stdout.trim(), "9.9.9 (Test)");

    // Anything else runs the scenario, which never ends: the limit stops it.
    let started = std::time::Instant::now();
    let error = context
        .exec(
            &strings(&["-p"]),
            ExecOptions {
                timeout: Some(Duration::from_millis(500)),
                ..ExecOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(error.timed_out());
    assert!(started.elapsed() < Duration::from_secs(15));
}

fn runtime(scratch: &Scratch) -> ai_bridge_core::cli::CliRuntime {
    let paths = ai_bridge_core::Paths::new(scratch.join("home"));
    let settings = std::sync::Arc::new(ai_bridge_core::settings::AppSettings::new(paths.clone()));
    ai_bridge_core::cli::CliRuntime::new(paths, settings)
}

fn version_runs(scratch: &Scratch) -> usize {
    scratch
        .records()
        .iter()
        .filter(|r| r["argv"] == json!(["--version"]))
        .count()
}

#[tokio::test]
async fn simultaneous_version_probes_share_one_run_and_nothing_is_cached() {
    let scratch = Scratch::new();
    let env = scratch
        .fake_env(None)
        .with("FAKE_CLAUDE_VERSION", "3.4.5 (Claude Code)")
        .with("FAKE_CLAUDE_VERSION_DELAY_MS", "600");
    let context = std::sync::Arc::new(CliContext::from_parts(FAKE_CLAUDE, env));
    let runtime = std::sync::Arc::new(runtime(&scratch));

    let probes: Vec<_> = (0..6)
        .map(|_| {
            let (runtime, context) = (runtime.clone(), context.clone());
            tokio::spawn(async move { runtime.cli_version(&context).await })
        })
        .collect();
    for probe in probes {
        assert_eq!(probe.await.unwrap().as_deref(), Some("3.4.5"));
    }
    assert_eq!(version_runs(&scratch), 1, "one CLI start for six questions");

    // A completed version is never cached: the user may update the CLI while About is open.
    assert_eq!(
        runtime.cli_version(&context).await.as_deref(),
        Some("3.4.5")
    );
    assert_eq!(version_runs(&scratch), 2);
}

#[tokio::test]
async fn a_version_probe_that_fails_or_cannot_start_is_none() {
    let scratch = Scratch::new();
    let runtime = runtime(&scratch);
    let failing = CliContext::from_parts(
        FAKE_CLAUDE,
        scratch.fake_env(None).with("FAKE_CLAUDE_VERSION_EXIT", "1"),
    );
    assert_eq!(runtime.cli_version(&failing).await, None);
    let missing = CliContext::from_parts(
        scratch
            .join("no-such-claude.exe")
            .to_string_lossy()
            .into_owned(),
        scratch.fake_env(None),
    );
    assert_eq!(runtime.cli_version(&missing).await, None);
}

#[tokio::test]
async fn the_version_is_the_leading_number_of_the_output() {
    let scratch = Scratch::new();
    let runtime = runtime(&scratch);
    for (printed, expected) in [
        ("2.1.300 (Claude Code)", "2.1.300"),
        ("claude 2.1", "claude 2.1"),
        // A CLI that ran and printed nothing has an empty version (`''` in Node), which is not the
        // `None` of a CLI that could not be run.
        ("", ""),
    ] {
        let context = CliContext::from_parts(
            FAKE_CLAUDE,
            scratch.fake_env(None).with("FAKE_CLAUDE_VERSION", printed),
        );
        assert_eq!(
            runtime.cli_version(&context).await.as_deref(),
            Some(expected)
        );
    }
}

// --- a project is never searched for the program a command names ------------------------------
//
// `cmd /c git` runs `git.bat` from the current directory before it looks at the PATH, and the
// current directory of these commands is the user's project: opening the `@` picker in a repository
// that carries a `git.bat` would run it. The markers below are the only thing the planted files do.

#[cfg(windows)]
mod planted_in_the_project {
    use super::*;
    use ai_bridge_core::cli::spawn::plan_launch;
    use ai_bridge_core::cli::win_exec::NO_CWD_SEARCH_VAR;

    /// A project holding `name`.bat and `name`.cmd, each of which writes the marker when it runs.
    fn project_with(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("marker.txt");
        let script = format!("@echo off\r\necho ran> \"{}\"\r\n", marker.display());
        for extension in ["bat", "cmd"] {
            std::fs::write(dir.path().join(format!("{name}.{extension}")), &script).unwrap();
        }
        (dir, marker)
    }

    /// The environment of this machine without the switch that already protects it: the harness
    /// these tests run under may well set it, which would hide a missing guard.
    fn unprotected_env() -> Env {
        let mut env = Env::from_process();
        env.remove(NO_CWD_SEARCH_VAR);
        env
    }

    #[tokio::test]
    async fn a_bare_name_through_cmd_does_not_run_a_batch_file_from_the_working_directory() {
        let (project, marker) = project_with("aib-planted-tool");
        let env = unprotected_env();
        // Not a path and not an .exe: the legacy `cmd /d /s /c aib-planted-tool` shape.
        let plan = plan_launch("aib-planted-tool", &[], &env).unwrap();
        assert!(plan.program.to_lowercase().ends_with("cmd.exe"), "{plan:?}");

        let outcome = run_plan(
            &plan,
            &env,
            Some(project.path()),
            Duration::from_secs(20),
            1 << 20,
        )
        .await;

        assert!(
            !marker.exists(),
            "cmd.exe ran a file out of the working directory"
        );
        // And the name simply was not found, as it is when nothing is planted.
        assert!(matches!(
            outcome.unwrap_err().kind,
            CommandErrorKind::Exited(Some(1))
        ));
    }

    #[tokio::test]
    async fn the_command_runner_does_not_run_a_planted_git_when_git_is_not_installed() {
        // `Command` starts from this process's environment, which may carry the switch already.
        std::env::remove_var(NO_CWD_SEARCH_VAR);
        let (project, marker) = project_with("git");
        // A PATH with nothing on it, and a home with no tool directories for the augmented PATH to
        // add: whatever answers to `git` here would have to be the planted one.
        let nowhere = tempfile::tempdir().unwrap();
        let empty = nowhere.path().to_string_lossy().into_owned();
        let command = Command::new("git", vec!["--version".into()]).with_options(CommandOptions {
            cwd: Some(project.path().to_owned()),
            env: Some(
                unprotected_env()
                    .with("PATH", empty.clone())
                    .with("USERPROFILE", empty.clone())
                    .with("HOME", empty),
            ),
            ..CommandOptions::default()
        });

        let outcome = command.exec().await;

        assert!(!marker.exists(), "the project's git.bat was run");
        assert!(outcome.is_err());
    }

    #[tokio::test]
    async fn a_cmd_launcher_is_started_with_the_switch_that_keeps_it_out_of_the_project() {
        // `cmd /c` of a .cmd by full path: the launcher is a file we named, but whatever it runs
        // (node, for the npm shim of claude) is resolved by this same cmd.exe.
        let dir = tempfile::tempdir().unwrap();
        let launcher = dir.path().join("show-switch.cmd");
        std::fs::write(
            &launcher,
            format!("@echo off\r\necho switch=%{NO_CWD_SEARCH_VAR}%\r\n"),
        )
        .unwrap();
        let env = unprotected_env();
        let plan = plan_launch(&launcher.to_string_lossy(), &[], &env).unwrap();

        let result = run_plan(
            &plan,
            &env,
            Some(dir.path()),
            Duration::from_secs(20),
            1 << 20,
        )
        .await
        .unwrap();

        assert_eq!(result.stdout.trim(), "switch=1");
    }
}
