use super::{bounded, output_file, paths, string, ToolContext, MODEL_OUTPUT};
use crate::cli::env::Env;
use crate::cli::spawn::{start, LaunchPlan};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

const MAX_DISK_OUTPUT: u64 = 64 * 1024 * 1024;

pub(super) struct PreparedCommand {
    shell: PathBuf,
    shell_name: String,
    command: String,
    cwd: PathBuf,
    timeout_ms: u64,
}

impl PreparedCommand {
    pub(super) fn summary(&self) -> Value {
        json!({"tool":"run_command","shell":self.shell,"command":self.command,"cwd":self.cwd,"timeoutMs":self.timeout_ms})
    }
}

fn trusted_shell(name: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let candidate = {
        // Fixed system locations, never cwd, PATH, ComSpec or a repository-provided binary.
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("SystemRoot is not configured")?;
        match name {
            "powershell" => system.join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            "cmd" => system.join("System32/cmd.exe"),
            _ => return Err("shell must be powershell or cmd on Windows".into()),
        }
    };
    #[cfg(not(windows))]
    let candidate = match name {
        "sh" => PathBuf::from("/bin/sh"),
        "bash" => PathBuf::from("/bin/bash"),
        _ => return Err("shell must be sh or bash on Unix".into()),
    };
    let canonical = std::fs::canonicalize(&candidate)
        .map_err(|e| format!("Trusted shell is unavailable: {e}"))?;
    if !canonical.is_file()
        || roots
            .iter()
            .any(|root| canonical.starts_with(root) || candidate.starts_with(root))
    {
        return Err("Shell must be a globally installed executable outside workspace roots".into());
    }
    Ok(canonical)
}

pub(super) fn prepare(roots: &[PathBuf], args: &Value) -> Result<PreparedCommand, String> {
    let command = string(args, "command")?;
    if command.is_empty() || command.len() > 64 * 1024 || command.contains('\0') {
        return Err("command must contain 1Ã¢â‚¬â€œ65536 bytes and no NUL".into());
    }
    let shell_name = match args.get("shell") {
        None => {
            if cfg!(windows) {
                "powershell"
            } else {
                "sh"
            }
        }
        Some(v) => v.as_str().ok_or("shell must be a string")?,
    };
    let shell = trusted_shell(shell_name, roots)?;
    let cwd = paths::resolve(
        roots,
        match args.get("cwd") {
            None => ".",
            Some(v) => v.as_str().ok_or("cwd must be a string")?,
        },
        false,
    )?;
    if !cwd.is_dir() {
        return Err("cwd must be an existing workspace directory".into());
    }
    let timeout_ms = match args.get("timeout_ms") {
        None => 120000,
        Some(v) => v
            .as_u64()
            .filter(|v| (1..=300000).contains(v))
            .ok_or("timeout_ms must be between 1 and 300000")?,
    };
    Ok(PreparedCommand {
        shell,
        shell_name: shell_name.into(),
        command: command.into(),
        cwd,
        timeout_ms,
    })
}

fn command_env(credential_env: Option<&str>) -> Env {
    // An allowlist prevents provider credentials (including arbitrary gateway variable names)
    // from reaching shell children. Provider secrets are never placed in this environment.
    const ALLOWED: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "TEMP",
        "TMP",
        "TMPDIR",
        "USERPROFILE",
        "HOME",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TERM",
        "TZ",
        "OS",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "USERNAME",
        "USER",
        "XDG_RUNTIME_DIR",
    ];
    std::env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.to_string_lossy().into_owned();
            (ALLOWED.contains(&key.to_ascii_uppercase().as_str())
                && !credential_env.is_some_and(|secret| secret.eq_ignore_ascii_case(&key)))
            .then(|| (key, value.to_string_lossy().into_owned()))
        })
        .collect()
}

struct KillOnDrop(crate::cli::KillHandle);
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        self.0.kill_tree_force();
    }
}

struct Captured {
    preview: Vec<u8>,
    bytes: u64,
}

async fn capture(
    mut pipe: impl AsyncRead + Unpin,
    file: std::fs::File,
    total: Arc<AtomicU64>,
    overflow: Arc<AtomicBool>,
    inject_failure: bool,
) -> Result<Captured, String> {
    let mut file = tokio::fs::File::from_std(file);
    let mut preview = Vec::new();
    let mut bytes = 0;
    let mut buffer = [0_u8; 8192];
    loop {
        let count = pipe.read(&mut buffer).await.map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        if inject_failure {
            return Err("Injected post-dispatch command capture failure".into());
        }
        let previous = total.fetch_add(count as u64, Ordering::SeqCst);
        let count_to_write = (MAX_DISK_OUTPUT.saturating_sub(previous) as usize).min(count);
        file.write_all(&buffer[..count_to_write])
            .await
            .map_err(|e| e.to_string())?;
        bytes += count_to_write as u64;
        let preview_count = (MODEL_OUTPUT / 2)
            .saturating_sub(preview.len())
            .min(count_to_write);
        preview.extend_from_slice(&buffer[..preview_count]);
        if count_to_write != count {
            overflow.store(true, Ordering::SeqCst);
            break;
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(Captured { preview, bytes })
}

async fn finish_captures(
    mut stdout: tokio::task::JoinHandle<Result<Captured, String>>,
    mut stderr: tokio::task::JoinHandle<Result<Captured, String>>,
    timeout: Duration,
    stdout_path: &std::path::Path,
    stderr_path: &std::path::Path,
) -> Result<(Captured, Captured), String> {
    let (mut out, mut err) = (None, None);
    let completed=tokio::time::timeout(timeout,async{
        while out.is_none()||err.is_none(){tokio::select!{value=&mut stdout,if out.is_none()=>out=Some(value.map_err(|e|e.to_string()).and_then(|v|v)),value=&mut stderr,if err.is_none()=>err=Some(value.map_err(|e|e.to_string()).and_then(|v|v))}}
    }).await;
    if completed.is_err() {
        if out.is_none() {
            stdout.abort();
            let _ = stdout.await;
        }
        if err.is_none() {
            stderr.abort();
            let _ = stderr.await;
        }
        return Err(format!(
            "COMMAND_UNCERTAIN: Output pipes did not close; partial local output: {}, {}",
            stdout_path.display(),
            stderr_path.display()
        ));
    }
    Ok((
        out.unwrap()
            .map_err(|e| format!("COMMAND_UNCERTAIN: command capture failed after spawn: {e}"))?,
        err.unwrap()
            .map_err(|e| format!("COMMAND_UNCERTAIN: command capture failed after spawn: {e}"))?,
    ))
}

struct CaptureWatch {
    failed: Arc<AtomicBool>,
    finished: bool,
}
impl Drop for CaptureWatch {
    fn drop(&mut self) {
        if !self.finished {
            self.failed.store(true, Ordering::SeqCst);
        }
    }
}
async fn watched_capture(
    pipe: impl AsyncRead + Unpin,
    file: std::fs::File,
    total: Arc<AtomicU64>,
    overflow: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    inject: bool,
) -> Result<Captured, String> {
    let mut watch = CaptureWatch {
        failed: failed.clone(),
        finished: false,
    };
    let result = capture(pipe, file, total, overflow, inject).await;
    if result.is_err() {
        failed.store(true, Ordering::SeqCst);
    }
    watch.finished = true;
    result
}

pub(super) async fn execute(
    context: &ToolContext,
    roots: &[PathBuf],
    command: PreparedCommand,
) -> Result<Value, String> {
    context.check_cancelled()?;
    if paths::revalidate(roots, &command.cwd, false)? != command.cwd || !command.cwd.is_dir() {
        return Err("Command directory changed during approval".into());
    }
    if trusted_shell(&command.shell_name, roots)? != command.shell {
        return Err("Trusted shell changed during approval".into());
    }
    let (stdout_file, stdout_path) = output_file(context, "stdout.txt")?;
    let (stderr_file, stderr_path) = output_file(context, "stderr.txt")?;
    let args = match command.shell_name.as_str() {
        "powershell" => vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-Command".into(),
            command.command,
        ],
        "cmd" => vec![
            "/d".into(),
            "/v:off".into(),
            "/s".into(),
            "/c".into(),
            command.command,
        ],
        _ => vec!["-c".into(), command.command],
    };
    let plan = LaunchPlan {
        program: command.shell.to_string_lossy().into_owned(),
        args,
        verbatim_last_arg: command.shell_name == "cmd",
    };
    context.check_cancelled()?;
    let mut started = start(
        &plan,
        &command_env(context.credential_env.as_deref()),
        Some(&command.cwd),
        Stdio::null(),
        Stdio::piped(),
        Stdio::piped(),
        true,
    )
    .map_err(|e| e.to_string())?;
    let kill = KillOnDrop(started.kill.clone());
    let total = Arc::new(AtomicU64::new(0));
    let overflow = Arc::new(AtomicBool::new(false));
    let stdout = started.child.stdout.take();
    let stderr = started.child.stderr.take();
    let (Some(out), Some(err)) = (stdout, stderr) else {
        kill.0.kill_tree_force();
        let reaped = tokio::time::timeout(Duration::from_secs(2), started.child.wait())
            .await
            .is_ok_and(|result| result.is_ok());
        kill.0.reap_leftovers();
        if reaped {
            kill.0.mark_exited();
        }
        return Err("COMMAND_UNCERTAIN: command output pipes unavailable after spawn".into());
    };
    let capture_failed = Arc::new(AtomicBool::new(false));
    let inject_failure = cfg!(test) && context.output_dir.join(".fail-command-capture").is_file();
    let stdout = tokio::spawn(watched_capture(
        out,
        stdout_file,
        total.clone(),
        overflow.clone(),
        capture_failed.clone(),
        inject_failure,
    ));
    let stderr = tokio::spawn(watched_capture(
        err,
        stderr_file,
        total,
        overflow.clone(),
        capture_failed.clone(),
        false,
    ));
    let deadline = tokio::time::Instant::now() + Duration::from_millis(command.timeout_ms);
    let mut reason = None;
    let status = loop {
        tokio::select! {
            status = started.child.wait() => break status.map_err(|e|e.to_string()),
            _ = tokio::time::sleep(Duration::from_millis(25)) => {
                reason = if context.cancelled.load(Ordering::SeqCst) {Some("cancelled")} else if tokio::time::Instant::now() >= deadline {Some("timed_out")} else if overflow.load(Ordering::SeqCst) {Some("output_limit")} else if capture_failed.load(Ordering::SeqCst) {Some("capture_failed")} else {None};
                if reason.is_some() {
                    kill.0.kill_tree_force();
                    break started.child.wait().await.map_err(|e|e.to_string());
                }
            }
        }
    };
    let mut reaped = status.is_ok();
    if status.is_err() {
        kill.0.kill_tree_force();
        reaped = tokio::time::timeout(Duration::from_secs(2), started.child.wait())
            .await
            .is_ok_and(|result| result.is_ok());
    }
    // Kill background workers even after the shell exits; a tool command cannot leave an
    // untracked daemon or an inherited output pipe running beyond the tool's lifetime.
    #[cfg(unix)]
    {
        // The leader was reaped, so its pid could already name another process. Address only
        // its process group here; the general CLI helper can fall back to signalling the pid.
        let pid = kill.0.pid();
        if pid > 1 && pid <= i32::MAX as u32 {
            // SAFETY: a validated negative process-group id, never pid 0 or -1.
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
    }
    kill.0.reap_leftovers();
    if reaped {
        kill.0.mark_exited();
    }
    let (stdout, stderr) = finish_captures(
        stdout,
        stderr,
        Duration::from_secs(2),
        &stdout_path,
        &stderr_path,
    )
    .await?;
    let status =
        status.map_err(|e| format!("COMMAND_UNCERTAIN: command wait failed after spawn: {e}"))?;
    let out = String::from_utf8_lossy(&stdout.preview);
    let err = String::from_utf8_lossy(&stderr.preview);
    Ok(
        json!({"exitCode":status.code(),"success":status.success() && reason.is_none() && !overflow.load(Ordering::SeqCst),"termination":reason,"stdout":bounded(&out,MODEL_OUTPUT/2),"stderr":bounded(&err,MODEL_OUTPUT/2),"stdoutPath":stdout_path,"stderrPath":stderr_path,"stdoutBytes":stdout.bytes,"stderrBytes":stderr.bytes,"truncated":stdout.bytes>stdout.preview.len() as u64 || stderr.bytes>stderr.preview.len() as u64,"outputLimitReached":overflow.load(Ordering::SeqCst)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subprocess_environment_has_no_credential_variables() {
        let env = command_env(None);
        for (key, _) in env.iter() {
            let key = key.to_ascii_uppercase();
            assert!(
                !key.contains("TOKEN")
                    && !key.contains("SECRET")
                    && !key.contains("API_KEY")
                    && !key.contains("PASSWORD")
            );
        }
        assert!(!command_env(Some("HOME")).contains("HOME"));
    }
    #[tokio::test]
    async fn native_command_completed_capture_is_not_polled_again_when_other_pipe_times_out() {
        let stdout = tokio::spawn(async {
            Ok(Captured {
                preview: vec![],
                bytes: 0,
            })
        });
        let stderr =
            tokio::spawn(async { std::future::pending::<Result<Captured, String>>().await });
        let result = finish_captures(
            stdout,
            stderr,
            Duration::from_millis(10),
            std::path::Path::new("stdout"),
            std::path::Path::new("stderr"),
        )
        .await;
        assert!(result.err().unwrap().starts_with("COMMAND_UNCERTAIN:"));
    }
}
