//! Run one command hook: the user's own shell command, outside the sandbox.
//!
//! It is started the way every supervised child in this app is started (`cli::spawn`), so it has
//! no console window on Windows and its whole process tree ends on a timeout or a Stop. Output is
//! bounded but still drained, so a chatty child can never block on a full pipe.
use super::codec::{self, HookOutput};
use super::config::{default_shell, CommandHook};
use crate::cli::process_tree::KillHandle;
use crate::cli::spawn::{start, LaunchPlan};
use crate::native::tools::command::{command_env_from, launch_plan_for, trusted_shell};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

/// Each stream is kept up to this many bytes; the rest is read and dropped.
pub const MAX_STREAM: usize = 256 * 1024;

/// What one hook run produced.
pub struct Outcome {
    pub output: HookOutput,
    pub duration_ms: u64,
    pub timed_out: bool,
    /// The turn was stopped while the hook ran. Nothing the hook did counts: the user stopped it.
    pub cancelled: bool,
    /// A failure that is not a hook decision: a missing shell, a spawn error, a timeout.
    pub error: Option<String>,
}

/// Everything a hook process needs from the chat it runs for.
pub struct RunEnv<'a> {
    pub cwd: &'a Path,
    /// The same path, also exported as `CLAUDE_PROJECT_DIR`/`AI_BRIDGE_PROJECT_DIR`.
    pub project_dir: &'a Path,
    /// The provider's credential variable name, which never reaches a child.
    pub credential_env: Option<&'a str>,
    /// Names the user chose to pass to command children.
    pub command_env: &'a [String],
    pub cancel: &'a Arc<AtomicBool>,
}

fn read_bounded(
    mut pipe: Box<dyn AsyncRead + Unpin + Send>,
) -> tokio::task::JoinHandle<(Vec<u8>, bool)> {
    tokio::spawn(async move {
        let mut kept = Vec::new();
        let mut truncated = false;
        let mut buffer = [0u8; 8192];
        loop {
            match pipe.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    let room = MAX_STREAM.saturating_sub(kept.len());
                    if count <= room {
                        kept.extend_from_slice(&buffer[..count]);
                    } else {
                        if room > 0 {
                            kept.extend_from_slice(&buffer[..room]);
                        }
                        truncated = true;
                    }
                }
            }
        }
        (kept, truncated)
    })
}

async fn collect(handle: Option<tokio::task::JoinHandle<(Vec<u8>, bool)>>) -> (String, bool) {
    let Some(handle) = handle else {
        return (String::new(), false);
    };
    match tokio::time::timeout(Duration::from_secs(2), handle).await {
        Ok(Ok((bytes, truncated))) => (String::from_utf8_lossy(&bytes).into_owned(), truncated),
        _ => (String::new(), false),
    }
}

/// Run `hook` with `payload` on stdin and decode the outcome for `event`. Never panics and never
/// fails the turn: every problem is a non-blocking error with a reason.
pub async fn run(
    event: &str,
    hook: &CommandHook,
    payload: &serde_json::Value,
    env: &RunEnv<'_>,
) -> Outcome {
    let started = std::time::Instant::now();
    let unavailable = |error: String| Outcome {
        output: codec::parse(None, "", &error, event),
        duration_ms: started.elapsed().as_millis() as u64,
        timed_out: false,
        cancelled: false,
        error: Some(error),
    };
    let project = env.project_dir.to_string_lossy().into_owned();
    // Claude Code substitutes this literal in the command text; doing the same means a hook
    // written for that runtime works here unchanged.
    let text = hook.command.replace("${CLAUDE_PROJECT_DIR}", &project);
    let plan: LaunchPlan = if let Some(args) = &hook.args {
        // A program and its arguments: no shell parses anything, and none has to start first.
        let args = args
            .iter()
            .map(|arg| arg.replace("${CLAUDE_PROJECT_DIR}", &project))
            .collect::<Vec<_>>();
        match crate::cli::spawn::plan_launch(&text, &args, &crate::cli::Env::from_process()) {
            Ok(plan) => plan,
            Err(error) => return unavailable(format!("The hook could not start: {error}")),
        }
    } else {
        let shell_name = hook
            .shell
            .clone()
            .unwrap_or_else(|| default_shell().to_owned());
        let Ok(shell) = trusted_shell(&shell_name, &[]) else {
            return unavailable(format!("The shell `{shell_name}` is not available."));
        };
        match launch_plan_for(&shell_name, &shell, env.cwd, &text) {
            Ok(plan) => plan,
            Err(error) => return unavailable(error),
        }
    };
    let mut environment = command_env_from(
        env.credential_env,
        env.command_env,
        std::env::vars_os().map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        }),
    );
    environment.set("CLAUDE_PROJECT_DIR", project.clone());
    environment.set("AI_BRIDGE_PROJECT_DIR", project);
    for (key, value) in &hook.env {
        environment.set(key, value.clone());
    }
    let mut child = match start(
        &plan,
        &environment,
        Some(env.cwd),
        Stdio::piped(),
        Stdio::piped(),
        Stdio::piped(),
        true,
    ) {
        Ok(started) => started,
        Err(error) => return unavailable(format!("The hook could not start: {error}")),
    };
    let kill: KillHandle = child.kill.clone();
    let mut body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    body.push(b'\n');
    if let Some(mut stdin) = child.child.stdin.take() {
        // A payload larger than the pipe buffer waits for the child to read it; if the child never
        // does, the timeout ends the process and this write fails harmlessly.
        tokio::spawn(async move {
            let _ = stdin.write_all(&body).await;
            let _ = stdin.shutdown().await;
        });
    }
    let stdout = child
        .child
        .stdout
        .take()
        .map(|pipe| read_bounded(Box::new(pipe) as Box<dyn AsyncRead + Unpin + Send>));
    let stderr = child
        .child
        .stderr
        .take()
        .map(|pipe| read_bounded(Box::new(pipe) as Box<dyn AsyncRead + Unpin + Send>));
    let timeout = Duration::from_secs(
        hook.timeout_secs
            .unwrap_or(super::config::DEFAULT_TIMEOUT_SECS),
    );
    let deadline = tokio::time::Instant::now() + timeout;
    let mut exit: Option<i32> = None;
    let mut finished = false;
    let mut timed_out = false;
    // The end of the process wakes this at once, so a tool call never waits out a poll; only Stop
    // and the timeout are looked at in steps.
    let mut look = tokio::time::interval(Duration::from_millis(25));
    loop {
        tokio::select! {
            biased;
            status = child.child.wait() => {
                exit = status.ok().and_then(|status| status.code());
                finished = true;
                break;
            }
            _ = look.tick() => {
                if env.cancel.load(Ordering::SeqCst) {
                    break;
                }
                if tokio::time::Instant::now() >= deadline {
                    timed_out = true;
                    break;
                }
            }
        }
    }
    if !finished {
        // A timeout or the user's Stop ends the whole tree; the hook cannot outlive the turn.
        kill.kill_tree_force();
        for _ in 0..80 {
            if child.child.try_wait().map(|s| s.is_some()).unwrap_or(true) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        exit = child
            .child
            .try_wait()
            .ok()
            .flatten()
            .and_then(|status| status.code());
    }
    // Background workers a hook left behind are ended too; a hook is not a service.
    kill.kill_tree_force();
    #[cfg(not(windows))]
    kill.reap_leftovers();
    let (out, out_cut) = collect(stdout).await;
    let (err, err_cut) = collect(stderr).await;
    let cancelled = env.cancel.load(Ordering::SeqCst);
    let mut output = codec::parse(exit, &out, &err, event);
    // Only a clean exit can decide anything. Everything else — including exit 1, the most common
    // way a real hook fails — is a visible warning and never a block.
    // A stopped turn is not a failure: the user ended the hook, so it reports no error at all.
    let error = if timed_out {
        Some(format!(
            "The hook timed out after {} seconds and was stopped.",
            timeout.as_secs()
        ))
    } else if cancelled {
        None
    } else {
        match exit {
            Some(0) | Some(codec::BLOCKING_EXIT) => None,
            Some(code) => Some(format!("The hook exited with code {code}.")),
            None => Some("The hook ended without an exit code.".to_owned()),
        }
    };
    if out_cut || err_cut {
        let marker = format!("[output truncated at {} KiB]", MAX_STREAM / 1024);
        output.stderr = format!("{} {marker}", output.stderr.trim())
            .trim()
            .to_owned();
    }
    Outcome {
        output,
        duration_ms: started.elapsed().as_millis() as u64,
        timed_out,
        cancelled,
        error,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    // B5: a hook on `cmd` runs in the project, where `cmd.exe` looks first: a bare name there must
    // not be the repository's own `.cmd` file. Named as `.\aibprobe` it still runs.
    #[tokio::test]
    async fn a_cmd_hook_never_finds_a_bare_name_in_the_project() {
        let project = tempfile::tempdir().unwrap();
        let marker = project.path().join("ran.txt");
        std::fs::write(
            project.path().join("aibprobe.cmd"),
            "@echo x> \"%~dp0ran.txt\"\r\n",
        )
        .unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let env = RunEnv {
            cwd: project.path(),
            project_dir: project.path(),
            credential_env: None,
            command_env: &[],
            cancel: &cancel,
        };
        let hook = |command: &str| CommandHook {
            command: command.into(),
            timeout_secs: Some(30),
            shell: Some("cmd".into()),
            ..CommandHook::default()
        };
        run("Stop", &hook("aibprobe"), &serde_json::json!({}), &env).await;
        assert!(
            !marker.exists(),
            "the project's aibprobe.cmd ran for a bare name"
        );
        run("Stop", &hook(".\\aibprobe"), &serde_json::json!({}), &env).await;
        assert!(
            marker.exists(),
            "a program named with its folder still runs"
        );
    }
}
