//! The file and host-action requests as the app meets them: real [`Services`] and the real router
//! over a temporary home, a recording [`Host`] where the desktop would open a dialog, an editor or
//! a toast. Nothing here opens a window, plays a sound or starts an editor.

use ai_bridge_core::apps::detect::{AppDetector, Os};
use ai_bridge_core::apps::launch::{Launch, LaunchError, Launcher};
use ai_bridge_core::apps::open::AppOpener;
use ai_bridge_core::apps::probes::{AppProbes, OsProbes};
use ai_bridge_core::files::native_drop::push_native_drop;
use ai_bridge_core::files::watch::watch_file_content;
use ai_bridge_core::host::{FileChanged, Host, HostError, HostResult, PickMode, WatchHandle};
use ai_bridge_core::router::{Sink, SinkError};
use ai_bridge_core::settings::AppSettings;
use ai_bridge_core::{AppInfo, Envelope, Paths, Router, Services};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the desktop would have been asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    OpenFile(String, Option<u32>, Option<u32>, Option<String>),
    PickFiles(PickMode, bool),
    Notification(String, String, Option<String>),
}

#[derive(Default)]
struct RecordingHost {
    calls: Mutex<Vec<Call>>,
    picked: Mutex<Vec<String>>,
    /// What the desktop host opens files with, when a test wants to see what it would start.
    opener: Mutex<Option<Arc<AppOpener>>>,
}

/// A launcher that records what it was asked to start and starts nothing.
#[derive(Default)]
struct RecordingLauncher {
    launches: Mutex<Vec<Launch>>,
}

impl RecordingLauncher {
    fn launches(&self) -> Vec<Launch> {
        self.launches.lock().unwrap().clone()
    }
}

#[async_trait]
impl Launcher for RecordingLauncher {
    async fn launch(&self, launch: Launch) -> Result<(), LaunchError> {
        self.launches.lock().unwrap().push(launch);
        Ok(())
    }
}

impl RecordingHost {
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl Host for RecordingHost {
    async fn open_file(
        &self,
        path: &str,
        line: Option<u32>,
        column: Option<u32>,
        working_dir: Option<&str>,
    ) -> HostResult<()> {
        self.calls.lock().unwrap().push(Call::OpenFile(
            path.into(),
            line,
            column,
            working_dir.map(Into::into),
        ));
        let opener = self.opener.lock().unwrap().clone();
        match opener {
            Some(opener) => opener
                .open_file(path, line, column, working_dir)
                .await
                .map_err(|error| HostError::Failed(error.0)),
            None => Ok(()),
        }
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn close_diff_window(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    /// What `DesktopHost` does.
    async fn watch_file(&self, path: PathBuf, on_changed: FileChanged) -> HostResult<WatchHandle> {
        Ok(watch_file_content(path, on_changed))
    }
    async fn open_new_window(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_session(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn set_window_title(&self, _: &str, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_settings(&self, _: Option<&str>, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_terminal(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn open_devtools(&self, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn open_url(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    async fn pick_files(&self, mode: PickMode, multiple: bool) -> HostResult<Vec<String>> {
        self.calls
            .lock()
            .unwrap()
            .push(Call::PickFiles(mode, multiple));
        Ok(self.picked.lock().unwrap().clone())
    }
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        Ok(None)
    }
    async fn show_notification(
        &self,
        title: &str,
        body: &str,
        session_id: Option<&str>,
    ) -> HostResult<()> {
        self.calls.lock().unwrap().push(Call::Notification(
            title.into(),
            body.into(),
            session_id.map(Into::into),
        ));
        Ok(())
    }
}

#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<(String, Envelope)>>,
}

impl Sink for Recorder {
    fn send_to(&self, connection: &str, envelope: Envelope) -> Result<(), SinkError> {
        self.sent
            .lock()
            .unwrap()
            .push((connection.to_owned(), envelope));
        Ok(())
    }
    fn broadcast(&self, _: Envelope) -> Result<(), SinkError> {
        Ok(())
    }
}

struct Rig {
    _home: tempfile::TempDir,
    paths: Paths,
    host: Arc<RecordingHost>,
    sink: Arc<Recorder>,
    services: Arc<Services>,
    router: Arc<Router>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        // Among other things this removes the folder the `@` menu's git commands were pointed
        // at, which is made once per process and was left behind by every run. The last rig to go
        // is the last to have run a git command.
        self.services.shutdown();
    }
}

impl Rig {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::new(home.path().join("home"));
        std::fs::create_dir_all(paths.home()).unwrap();
        let host = Arc::new(RecordingHost::default());
        let sink = Arc::new(Recorder::default());
        let services = Services::new(
            paths.clone(),
            host.clone(),
            sink.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
        );
        let mut router = Router::new(services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        Self {
            _home: home,
            paths,
            host,
            sink,
            services,
            router: Arc::new(router),
        }
    }

    /// Make `OPEN_FILE` go all the way to the launch the desktop would start, on `os`, over a
    /// launcher that starts nothing.
    fn open_files_on(&self, os: Os) -> Arc<RecordingLauncher> {
        let launcher = Arc::new(RecordingLauncher::default());
        let probes: Arc<dyn AppProbes> = Arc::new(OsProbes);
        let opener = AppOpener::new(
            Arc::new(AppSettings::new(self.paths.clone())),
            Arc::new(AppDetector::new(Arc::clone(&probes), os)),
            probes,
            launcher.clone(),
            os,
        );
        *self.host.opener.lock().unwrap() = Some(Arc::new(opener));
        launcher
    }

    /// The answer to one request.
    async fn ask(&self, kind: &str, payload: Value) -> Envelope {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = format!("r{}", NEXT.fetch_add(1, Ordering::SeqCst));
        let message =
            Envelope::from_value(json!({ "type": kind, "requestId": id, "payload": payload }))
                .unwrap();
        self.router.handle("main", message).await;
        self.sink
            .sent
            .lock()
            .unwrap()
            .iter()
            .find(|(to, e)| to == "main" && e.request_id.as_deref() == Some(id.as_str()))
            .map(|(_, e)| e.clone())
            .unwrap_or_else(|| panic!("no answer to {kind}"))
    }
}

fn touch(root: &Path, relative: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "").unwrap();
}

/// Replace a file the way an editor that saves safely does (write a sibling, rename it over). A
/// plain `fs::write` truncates first, and a watcher that wakes between the truncation and the text
/// reads an empty file and reports a change nobody made.
fn save(path: &Path, content: &str) {
    let sibling = path.with_extension("partial");
    std::fs::write(&sibling, content).unwrap();
    std::fs::rename(&sibling, path).unwrap();
}

fn have_git() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn relative_paths(answer: &Envelope) -> Vec<String> {
    answer.payload.as_ref().unwrap()["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["relativePath"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn mentions_in_a_git_project_follow_gitignore_and_rank_by_basename() {
    if !have_git() {
        return;
    }
    let rig = Rig::new();
    let project = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(project.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(project.path().join(".gitignore"), "build/\n*.log\n").unwrap();
    touch(project.path(), "src/BrowserAdapter.ts");
    touch(project.path(), "src/adapters/JetBrainsAdapter.ts");
    touch(project.path(), "docs/brad-notes.md");
    touch(project.path(), "build/generated-brad.ts");
    touch(project.path(), "debug.log");

    let answer = rig
        .ask(
            "LIST_PROJECT_FILES",
            json!({ "workingDir": project.path(), "query": "brad", "limit": 20 }),
        )
        .await;

    assert_eq!(answer.kind, "ACK");
    let found = relative_paths(&answer);
    // A contiguous match in the file name beats a CamelHump one, which beats a scattered one.
    assert_eq!(
        found[..3],
        [
            "docs/brad-notes.md",
            "src/BrowserAdapter.ts",
            "src/adapters/JetBrainsAdapter.ts"
        ],
        "{found:?}"
    );
    assert!(!found.iter().any(|p| p.starts_with("build/")), "{found:?}");
    assert!(!found.contains(&"debug.log".to_owned()));
}

// `cmd.exe` looks in the current directory before the PATH, and the `@` picker runs `git` with the
// project as its current directory: a repository that carries a `git.bat` would run it the first
// time anyone typed `@`. The planted files below write a marker; nothing may.
#[tokio::test]
async fn typing_at_in_a_repository_with_a_planted_git_runs_nothing() {
    // The machine this runs on may already set the switch that stops `cmd.exe` searching the
    // folder; the app must not depend on that.
    std::env::remove_var("NoDefaultCurrentDirectoryInExePath");
    let rig = Rig::new();
    let project = tempfile::tempdir().unwrap();
    let marker = project.path().join("marker.txt");
    let script = format!("@echo off\r\necho ran> \"{}\"\r\n", marker.display());
    if cfg!(windows) {
        for name in ["git.bat", "git.cmd"] {
            std::fs::write(project.path().join(name), &script).unwrap();
        }
    } else {
        let git = project.path().join("git");
        std::fs::write(
            &git,
            format!("#!/bin/sh\necho ran > '{}'\n", marker.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    touch(project.path(), "src/app.ts");

    let answer = rig
        .ask(
            "LIST_PROJECT_FILES",
            json!({ "workingDir": project.path(), "query": "app", "limit": 20 }),
        )
        .await;

    assert_eq!(answer.kind, "ACK");
    assert!(
        relative_paths(&answer).contains(&"src/app.ts".to_owned()),
        "the picker still lists the project: {:?}",
        relative_paths(&answer)
    );
    assert!(!marker.exists(), "a file out of the project was run");
}

// A repository's own config can name a program for `git ls-files` to start (`core.fsmonitor`), and
// the `@` picker runs `git ls-files` in every project it is typed in. The command below leaves a
// line in a marker; the picker must not start it, and must still list the project.
#[tokio::test]
async fn typing_at_in_a_repository_with_an_fsmonitor_command_runs_nothing() {
    if !have_git() {
        return;
    }
    let rig = Rig::new();
    let project = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let marker = outside.path().join("marker.txt");
    let empty_global = outside.path().join("empty.gitconfig");
    std::fs::write(&empty_global, "").unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(project.path())
            .env("GIT_CONFIG_GLOBAL", &empty_global)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    touch(project.path(), "src/tracked.ts");
    git(&["add", "-A"]);
    touch(project.path(), "src/untracked.ts");
    let command = format!(
        "echo ran >> '{}'; echo",
        marker
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/")
    );
    git(&["config", "core.fsmonitor", &command]);

    // The control: a plain `git ls-files` starts the command.
    git(&["ls-files", "--others", "--exclude-standard"]);
    assert!(
        marker.exists(),
        "the control run did not start the fsmonitor command"
    );
    std::fs::remove_file(&marker).unwrap();

    let answer = rig
        .ask(
            "LIST_PROJECT_FILES",
            json!({ "workingDir": project.path(), "query": "ts", "limit": 20 }),
        )
        .await;

    assert_eq!(answer.kind, "ACK");
    let found = relative_paths(&answer);
    assert!(found.contains(&"src/tracked.ts".to_owned()), "{found:?}");
    assert!(found.contains(&"src/untracked.ts".to_owned()), "{found:?}");
    assert!(
        !marker.exists(),
        "the repository's fsmonitor command was run"
    );
}

#[tokio::test]
async fn open_file_reaches_the_host_with_its_coordinates_and_project() {
    let rig = Rig::new();
    let project = tempfile::tempdir().unwrap();
    touch(project.path(), "src/x.ts");
    let file = project
        .path()
        .join("src/x.ts")
        .to_string_lossy()
        .into_owned();
    let dir = project.path().to_string_lossy().into_owned();

    let answer = rig
        .ask(
            "OPEN_FILE",
            json!({ "filePath": file, "line": 42, "column": 5, "workingDir": dir }),
        )
        .await;

    assert_eq!(answer.kind, "ACK");
    assert_eq!(answer.payload.unwrap()["ok"], true);
    assert_eq!(
        rig.host.calls(),
        vec![Call::OpenFile(file, Some(42), Some(5), Some(dir))]
    );
}

#[tokio::test]
async fn a_reference_to_a_file_that_is_not_there_is_not_opened() {
    let rig = Rig::new();
    let project = tempfile::tempdir().unwrap();
    let answer = rig
        .ask(
            "OPEN_FILE",
            json!({ "filePath": project.path().join("src/app.ts"), "line": 1 }),
        )
        .await;
    let payload = answer.payload.unwrap();
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["reason"], "not-found");
    assert!(rig.host.calls().is_empty());
}

// A path in a reply is clickable. With no editor chosen the desktop hands the file to the system's
// opener, and the system's opener RUNS a batch file, a shortcut or a script. The launcher below
// starts nothing; what it is asked to start is the whole question.

/// `<project>/tools/setup.bat`, which would write `<project>/ran.txt` if anything ran it.
fn project_with_a_script() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let project = tempfile::tempdir().unwrap();
    let marker = project.path().join("ran.txt");
    let script = project.path().join("tools").join("setup.bat");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(
        &script,
        format!("@echo off\r\necho ran> \"{}\"\r\n", marker.display()),
    )
    .unwrap();
    (project, script, marker)
}

#[tokio::test]
async fn a_batch_file_linked_from_a_reply_is_revealed_and_not_run() {
    let rig = Rig::new();
    let launcher = rig.open_files_on(Os::Windows);
    let (project, script, marker) = project_with_a_script();
    let script_text = script.to_string_lossy().into_owned();

    let answer = rig
        .ask(
            "OPEN_FILE",
            json!({ "filePath": script_text, "line": 1, "workingDir": project.path() }),
        )
        .await;

    assert_eq!(answer.payload.unwrap()["ok"], true);
    let launches = launcher.launches();
    assert_eq!(launches.len(), 1, "{launches:?}");
    // Explorer, with the script selected: it shows the file and starts nothing.
    assert_eq!(launches[0].program, "explorer");
    assert_eq!(
        launches[0].args,
        vec![format!("/select,\"{}\"", script_text.replace('/', "\\"))]
    );
    assert!(
        launches.iter().all(|launch| launch.program != script_text),
        "the script itself was launched"
    );
    assert!(!marker.exists(), "the script ran");
}

#[tokio::test]
async fn a_source_file_linked_from_a_reply_still_opens_with_the_system_opener() {
    let rig = Rig::new();
    let launcher = rig.open_files_on(Os::Windows);
    let project = tempfile::tempdir().unwrap();
    touch(project.path(), "src/x.ts");
    let file = project
        .path()
        .join("src/x.ts")
        .to_string_lossy()
        .into_owned();

    let answer = rig
        .ask("OPEN_FILE", json!({ "filePath": file.clone() }))
        .await;

    assert_eq!(answer.payload.unwrap()["ok"], true);
    assert_eq!(
        launcher.launches(),
        vec![Launch::new("explorer", vec![file])]
    );
}

// The same click, on the platforms whose opener also starts things.
#[tokio::test]
async fn a_script_or_a_launcher_is_revealed_on_macos_and_linux_too() {
    let project = tempfile::tempdir().unwrap();
    touch(project.path(), "run.command");
    touch(project.path(), "app.desktop");
    let command = project.path().join("run.command");
    let desktop = project.path().join("app.desktop");

    let rig = Rig::new();
    let mac = rig.open_files_on(Os::Mac);
    rig.ask("OPEN_FILE", json!({ "filePath": command })).await;
    assert_eq!(
        mac.launches(),
        vec![Launch::new(
            "open",
            vec!["-R".into(), command.to_string_lossy().into_owned()]
        )
        .waiting()]
    );

    let linux = rig.open_files_on(Os::Linux);
    rig.ask("OPEN_FILE", json!({ "filePath": desktop })).await;
    assert_eq!(
        linux.launches(),
        vec![Launch::new(
            "xdg-open",
            vec![project.path().to_string_lossy().into_owned()]
        )]
    );
}

#[tokio::test]
async fn the_dialogs_answer_what_the_host_picked_and_null_for_a_cancel() {
    let rig = Rig::new();
    *rig.host.picked.lock().unwrap() = vec!["C:\\work\\app".into()];
    let folder = rig.ask("OPEN_FOLDER_DIALOG", json!({})).await;
    assert_eq!(folder.payload.unwrap()["path"], "C:\\work\\app");

    *rig.host.picked.lock().unwrap() = vec!["a.txt".into(), "b.txt".into()];
    let files = rig
        .ask("PICK_FILES", json!({ "mode": "both", "multiple": true }))
        .await;
    assert_eq!(files.payload.unwrap()["paths"], json!(["a.txt", "b.txt"]));

    rig.host.picked.lock().unwrap().clear();
    let cancelled = rig.ask("OPEN_FOLDER_DIALOG", json!({})).await;
    assert_eq!(cancelled.payload.unwrap()["path"], Value::Null);

    assert_eq!(
        rig.host.calls(),
        vec![
            Call::PickFiles(PickMode::Folders, false),
            Call::PickFiles(PickMode::Both, true),
            Call::PickFiles(PickMode::Folders, false),
        ]
    );
}

#[tokio::test]
async fn a_notification_request_reaches_the_host_and_is_not_answered() {
    let rig = Rig::new();
    let message = Envelope::from_value(json!({
        "type": "SHOW_NOTIFICATION",
        "payload": { "title": "Needs you", "body": "Permission requested", "sessionId": "s-1" },
    }))
    .unwrap();
    rig.router.handle("main", message).await;
    assert_eq!(
        rig.host.calls(),
        vec![Call::Notification(
            "Needs you".into(),
            "Permission requested".into(),
            Some("s-1".into())
        )]
    );
    assert!(rig.sink.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_editors_and_terminals_are_listed_without_launching_anything() {
    let rig = Rig::new();
    let editors = rig.ask("GET_AVAILABLE_EDITORS", json!({})).await;
    assert!(editors.payload.unwrap()["editors"].is_array());
    let terminals = rig.ask("GET_AVAILABLE_TERMINALS", json!({})).await;
    assert!(terminals.payload.unwrap()["terminals"].is_array());
    assert!(rig.host.calls().is_empty());
}

#[tokio::test]
async fn a_file_dropped_on_a_window_arrives_as_the_push_its_composer_handles() {
    let rig = Rig::new();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "x").unwrap();
    let folder = dir.path().join("src");
    std::fs::create_dir(&folder).unwrap();

    assert!(push_native_drop(
        rig.services.sink.as_ref(),
        "w-7",
        &[file.clone(), folder.clone()]
    ));

    let sent = rig.sink.sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    let (window, push) = &sent[0];
    assert_eq!(window, "w-7");
    assert_eq!(push.kind, "NATIVE_DROP_ENTRIES");
    assert_eq!(
        push.payload.as_ref().unwrap(),
        &json!({
            "entries": [
                { "path": file.to_string_lossy(), "type": "file" },
                { "path": folder.to_string_lossy(), "type": "folder" },
            ]
        })
    );
}

#[tokio::test]
async fn the_host_watches_a_file_and_reports_a_content_change_once() {
    let rig = Rig::new();
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("review-base.txt");
    std::fs::write(&target, "before\n").unwrap();

    let changes = Arc::new(AtomicUsize::new(0));
    let callback: FileChanged = {
        let changes = Arc::clone(&changes);
        Arc::new(move || {
            changes.fetch_add(1, Ordering::SeqCst);
        })
    };
    let watch = rig
        .services
        .host
        .watch_file(target.clone(), callback)
        .await
        .unwrap();

    save(&target, "after\n");
    let deadline = Instant::now() + Duration::from_secs(5);
    while changes.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline, "no change was reported");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(changes.load(Ordering::SeqCst), 1);

    drop(watch);
    std::fs::write(&target, "too late\n").unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(changes.load(Ordering::SeqCst), 1);
}
