//! `aib`: AI Bridge's built-in agent from a console, with the command line of `claude -p`.
//!
//! A small launcher. The Windows installer puts it in a folder of its own (`bin` in the install
//! folder), so that folder alone can go on the user's PATH (Settings › Computer & remote access) without the
//! app's other programs, its uninstaller among them. It runs `ai-bridge-agent-tools run` with the same
//! arguments, standard streams and exit code; everything else is that program's.

use std::path::{Path, PathBuf};
use std::process::Command;

const HELPER: &str = if cfg!(windows) {
    "ai-bridge-agent-tools.exe"
} else {
    "ai-bridge-agent-tools"
};

/// The same variable the app reads to find the helper (`ai_bridge_core::harness::launch`), for a
/// development build that keeps it elsewhere.
const HELPER_ENV: &str = "AI_BRIDGE_AGENT_TOOLS";

/// Where the helper is: the variable when it is set, else beside this program, else one folder up
/// (the install folder, when this program is in its `bin`).
fn helper(this: &Path, variable: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(program) = variable.filter(|program| !program.as_os_str().is_empty()) {
        return Some(program);
    }
    let folder = this.parent()?;
    [folder.join(HELPER), folder.parent()?.join(HELPER)]
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// Ctrl+C reaches every program of the console. The helper stops its turn on it and ends; this one
/// waits for that instead of ending first and handing the console back while the turn still runs.
#[cfg(windows)]
fn leave_interrupts_to_the_helper() {
    // SAFETY: a null handler with TRUE only sets this process to ignore Ctrl+C.
    unsafe {
        let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(None, true);
    }
}

fn main() {
    let this = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_default();
    let variable = std::env::var_os(HELPER_ENV).map(PathBuf::from);
    let Some(helper) = helper(&this, variable) else {
        eprintln!(
            "aib: {HELPER} is not next to this command. Reinstall AI Bridge, or install the aib command again from Settings."
        );
        std::process::exit(1);
    };
    let mut command = Command::new(&helper);
    command.arg("run").args(std::env::args_os().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec();
        eprintln!("aib: {} could not start: {error}", helper.display());
        std::process::exit(1);
    }
    #[cfg(windows)]
    leave_interrupts_to_the_helper();
    #[cfg(not(unix))]
    match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("aib: {} could not start: {error}", helper.display());
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_is_beside_this_program_or_one_folder_up() {
        let install = tempfile::tempdir().unwrap();
        let bin = install.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let this = bin.join("aib");
        assert_eq!(helper(&this, None), None);
        std::fs::write(install.path().join(HELPER), b"").unwrap();
        assert_eq!(helper(&this, None), Some(install.path().join(HELPER)));
        std::fs::write(bin.join(HELPER), b"").unwrap();
        assert_eq!(helper(&this, None), Some(bin.join(HELPER)));
        let chosen = PathBuf::from("/elsewhere/helper");
        assert_eq!(helper(&this, Some(chosen.clone())), Some(chosen));
        assert_eq!(helper(&this, Some(PathBuf::new())), Some(bin.join(HELPER)));
    }
}
