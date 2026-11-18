//! Each app test has a desktop that is never switched to and a job containing only its launches.
//! The MCP helper owns both. The agent launches the executable through its normal command tool.
mod profile;

use std::{os::windows::io::BorrowedHandle, path::Path, sync::Arc, time::Duration};

use ai_bridge_core::cli::{appcontainer::Sandbox, win_job::Job, Env};
use serde_json::{json, Value};
use windows::{
    core::{Owned, HSTRING, PCWSTR},
    Win32::System::{
        JobObjects::{AssignProcessToJobObject, OpenJobObjectW},
        StationsAndDesktops::*,
        SystemServices::JOB_OBJECT_ASSIGN_PROCESS,
        Threading::*,
    },
};

pub(crate) struct AppTest {
    id: uuid::Uuid,
    job: Job,
    desktop: Owned<HDESK>,
    profiles: tempfile::TempDir,
}

// The handle is immutable and stays open until the last worker leaves its desktop.
unsafe impl Send for AppTest {}
unsafe impl Sync for AppTest {}

fn desktop_name(id: uuid::Uuid) -> String {
    format!("AI-Bridge-Test-{id}")
}

fn job_name(id: uuid::Uuid) -> String {
    format!("Local\\AI-Bridge-Test-{id}")
}

pub(super) fn allows(tool: &str) -> bool {
    matches!(tool, "list_controls" | "run_control_sequence" | "wait")
}

impl AppTest {
    pub fn create() -> Result<Arc<Self>, String> {
        let id = uuid::Uuid::new_v4();
        let job = Job::create_named_kill_on_close(&job_name(id)).map_err(|e| e.to_string())?;
        // CreateDesktop can assign the calling thread. Do not use a reusable runtime worker.
        std::thread::Builder::new()
            .name("create-app-test".into())
            .spawn(move || {
                let rights = DESKTOP_CREATEWINDOW.0
                    | DESKTOP_READOBJECTS.0
                    | DESKTOP_WRITEOBJECTS.0
                    | DESKTOP_ENUMERATE.0
                    | DESKTOP_CREATEMENU.0;
                let desktop = unsafe {
                    Owned::new(
                        CreateDesktopW(
                            &HSTRING::from(desktop_name(id)),
                            PCWSTR::null(),
                            None,
                            DESKTOP_CONTROL_FLAGS(0),
                            rights,
                            None,
                        )
                        .map_err(|e| format!("Could not create the Windows test desktop: {e}"))?,
                    )
                };
                let profiles = tempfile::Builder::new()
                    .prefix("ai-bridge-test-")
                    .tempdir()
                    .map_err(|e| format!("Could not create the test profile directory: {e}"))?;
                Ok(Arc::new(Self {
                    id,
                    job,
                    desktop,
                    profiles,
                }))
            })
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "Could not prepare the test desktop")?
    }

    pub fn instructions(&self) -> Result<Value, String> {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(
            json!({"program": program, "arguments": ["launch-test-app", self.id.to_string(), self.profiles.path()],
            "instructions": "Use your normal background command tool with this exact prefix, then the absolute test EXE. Standard Chrome, Edge, Chromium and VS Code installs get a fresh profile automatically. For an app built in your current project, inspect its startup code first. Only if a directory option isolates BOTH stored data and single-instance routing, insert --project-profile and that option before the EXE (include a trailing = for --option=DIR syntax). For a self-contained multi-instance test fixture verified to access only test data, insert --stateless-fixture before the EXE and append its fixture arguments. Never use the fixture mode for a single-instance app. Stop if isolation cannot be established. Use list_controls and run_control_sequence, then finish_app_test even after failure."}),
        )
    }

    pub fn owns(&self, pid: u32) -> bool {
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let process = Owned::new(process);
            self.job
                .contains(BorrowedHandle::borrow_raw(process.0.cast()))
        }
    }

    pub fn stop(&self) -> Result<(), String> {
        if !self
            .job
            .terminate_and_wait(Duration::from_secs(5))
            .map_err(|e| e.to_string())?
        {
            return Err(
                "Test processes are still exiting; retry finish_app_test to clean up the profile"
                    .into(),
            );
        }
        // Windows can briefly retain file or section handles after the last process exits.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match std::fs::remove_dir_all(self.profiles.path()) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e)
                    if matches!(e.raw_os_error(), Some(5 | 32 | 33))
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(format!("Could not remove the test profile: {e}")),
            }
        }
    }

    pub fn handle(&self) -> HDESK {
        *self.desktop
    }

    /// A fresh OS thread has no windows, hooks or COM apartment from the interactive desktop.
    pub async fn on_desktop<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Arc<Self>) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let test = self.clone();
        tokio::task::spawn_blocking(move || {
            std::thread::scope(|scope| {
                // Keep the owner outside the UIA thread. CloseDesktop can only succeed after it exits.
                std::thread::Builder::new()
                    .name("app-test-uia".into())
                    .spawn_scoped(scope, || {
                        unsafe { SetThreadDesktop(test.handle()) }.map_err(|e| e.to_string())?;
                        work(&test)
                    })
                    .map_err(|e| e.to_string())?
                    .join()
                    .map_err(|_| "Windows app test worker stopped")?
            })
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

impl Drop for AppTest {
    fn drop(&mut self) {
        // On MCP disconnect the children can still hold files open when TempDir is dropped.
        if self.profiles.path().exists() {
            let _ = self.stop();
        }
    }
}

/// Run under the command tool's account, environment, working directory and process supervision.
pub fn launch(args: &[String]) -> Result<i32, String> {
    let [id, root, rest @ ..] = args else {
        return Err("Use the command prefix from prepare_app_test".into());
    };
    let id = uuid::Uuid::parse_str(id).map_err(|_| "Invalid Windows app test ID")?;
    let (mode, executable, arguments) = profile::parse(rest)?;
    let path = Path::new(executable);
    if !path.is_absolute() {
        return Err("Provide the absolute path of the test executable (.exe)".into());
    }
    let path = path
        .canonicalize()
        .map_err(|e| format!("Could not resolve the test executable: {e}"))?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("Provide the absolute path of the test executable (.exe)".into());
    }
    // Join before starting anything. Closing this temporary handle leaves the MCP server as owner.
    unsafe {
        let job = Owned::new(
            OpenJobObjectW(
                JOB_OBJECT_ASSIGN_PROCESS,
                false,
                &HSTRING::from(job_name(id)),
            )
            .map_err(|e| format!("The Windows app test is unavailable: {e}"))?,
        );
        AssignProcessToJobObject(*job, GetCurrentProcess())
            .map_err(|e| format!("Could not join the test job: {e}"))?;
    }
    // The launcher already runs with the approved command's token, including its AppContainer.
    let mut env = Env::from_process();
    let arguments = profile::arguments(mode, &path, arguments, Path::new(root), &mut env)?;
    let program = ai_bridge_core::cli::plain_canonical(path.clone());
    if program.canonicalize().as_ref().ok() != Some(&path) {
        return Err("The test executable has no unambiguous Windows launch path".into());
    }
    let mut child = Sandbox::unconfined()
        .launch_on_desktop(
            program.as_os_str(),
            &arguments,
            false,
            &env,
            None,
            Some(desktop_name(id).as_ref()),
        )
        .map_err(|e| format!("Could not start {executable}: {e}"))?;
    let mut stdout = child.take_stdout().ok_or("Missing test stdout")?;
    let mut stderr = child.take_stderr().ok_or("Missing test stderr")?;
    std::thread::scope(|scope| {
        scope.spawn(move || std::io::copy(&mut stdout, &mut std::io::stdout().lock()));
        scope.spawn(move || std::io::copy(&mut stderr, &mut std::io::stderr().lock()));
        let code = child
            .wait_exit_code(INFINITE)
            .map_err(|e| e.to_string())?
            .ok_or("Test process did not exit")?;
        let job = child.kill.clone();
        drop(child);
        // A launcher can exit after creating the real GUI in a child process.
        while !job.is_empty().map_err(|e| e.to_string())? {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Ok(code as i32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_tests_allow_only_test_controls_and_wait() {
        for tool in super::super::server::tools()
            .into_iter()
            .chain(crate::browser_tab::tools())
        {
            let name = tool["name"].as_str().unwrap();
            assert_eq!(allows(name), name == "wait", "{name}");
        }
        assert!(allows("list_controls") && allows("run_control_sequence"));
        assert!(!allows("unknown"));
    }
}
