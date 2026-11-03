//! The review of a proposed edit, end to end: the CLI asks permission to edit a file, the app stores
//! the proposal, the window fetches and answers it (`GET_DIFF_PREVIEW`, `OPEN_DIFF`, `RESOLVE_DIFF`,
//! `REFRESH_DIFF_PREVIEW`, `TOOL_RESPONSE`), and the `control_response` that reaches the CLI's stdin
//! is checked byte for byte. The fake CLI replays the requests (`src/bin/fake-claude.rs`); the file
//! under review is a real file in a temporary folder, and the app watches it with the real `notify`
//! watcher the desktop host uses.
//!
//! Ports the round trips of `resolveDiff.test.ts`, `reviewBaseGate.test.ts`, `toolResponse.test.ts`
//! and `preparePermissionReview.test.ts`.

mod chat_support;

use ai_bridge_core::chat::ChatConfig;
use ai_bridge_core::files::watch::watch_file_content;
use ai_bridge_core::host::{FileChanged, Host, HostResult, PickMode, WatchHandle};
use ai_bridge_core::{AppInfo, Envelope, MessageType, Paths, Router, Services};
use async_trait::async_trait;
use chat_support::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SESSION: &str = "sess-review";

/// The data directory the rig gives the CLI (`CLAUDE_CONFIG_DIR`), inside its temporary folder.
const CLAUDE_CONFIG: &str = "claude-config";

/// Whether an environment variable configures or authenticates the Claude CLI.
fn is_claude_credential(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("CLAUDE_") || name.starts_with("ANTHROPIC_") || name.contains("OAUTH")
}

/// Remove the parent's Claude configuration and credentials from this test process, once, before
/// any rig exists: the environment of the process is the environment of every CLI it starts.
fn isolate_process_environment() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let names: Vec<String> = std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| is_claude_credential(name))
            .collect();
        for name in names {
            std::env::remove_var(name);
        }
    });
}

// --- the app ---------------------------------------------------------------------------------------

/// What the desktop host does for a review: it watches the file with `notify`, closes the review
/// window, and would reload editor buffers (it has none).
#[derive(Default)]
struct ReviewHost {
    closed: Mutex<Vec<String>>,
    refreshed: Mutex<Vec<Vec<String>>>,
    watches_started: AtomicUsize,
}

impl ReviewHost {
    fn closed(&self) -> Vec<String> {
        self.closed.lock().unwrap().clone()
    }

    fn refreshed(&self) -> Vec<Vec<String>> {
        self.refreshed.lock().unwrap().clone()
    }
}

#[async_trait]
impl Host for ReviewHost {
    async fn open_file(
        &self,
        _: &str,
        _: Option<u32>,
        _: Option<u32>,
        _: Option<&str>,
    ) -> HostResult<()> {
        Ok(())
    }
    async fn open_diff_window(&self, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn close_diff_window(&self, tool_use_id: &str) -> HostResult<()> {
        self.closed.lock().unwrap().push(tool_use_id.to_owned());
        Ok(())
    }
    async fn watch_file(&self, path: PathBuf, on_changed: FileChanged) -> HostResult<WatchHandle> {
        let handle = watch_file_content(path, on_changed);
        self.watches_started.fetch_add(1, Ordering::SeqCst);
        Ok(handle)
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
    async fn pick_files(&self, _: PickMode, _: bool) -> HostResult<Vec<String>> {
        Ok(vec![])
    }
    async fn pick_save_path(&self, _: &str) -> HostResult<Option<String>> {
        Ok(None)
    }
    async fn show_notification(&self, _: &str, _: &str, _: Option<&str>) -> HostResult<()> {
        Ok(())
    }
    async fn refresh_files(&self, paths: &[String]) -> HostResult<()> {
        self.refreshed.lock().unwrap().push(paths.to_vec());
        Ok(())
    }
}

struct ReviewRig {
    dir: tempfile::TempDir,
    router: Arc<Router>,
    recorder: Arc<Recorder>,
    host: Arc<ReviewHost>,
    services: Arc<Services>,
    next_request: Mutex<u32>,
}

impl ReviewRig {
    /// Must be called inside a Tokio runtime.
    fn new() -> Self {
        isolate_process_environment();
        let dir = tempfile::tempdir().expect("temp dir");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = Paths::new(&home);
        // The program the app runs for a chat is the GLOBAL `cliPath` (a project cannot name one):
        // the fake. Nothing here may ever start a real `claude`, so, besides the guard in
        // `assert_fake_cli`, the CLI's own data directory is a folder of this rig: a CLI that did
        // start would find no login of the user's to wipe.
        std::fs::create_dir_all(paths.data_dir()).unwrap();
        std::fs::create_dir_all(dir.path().join(CLAUDE_CONFIG)).unwrap();
        // Computer use is on by default and needs the helper program these tests do not build.
        std::fs::write(
            paths.settings_file(),
            format!(
                "export default {{ cliPath: {}, env: {{ CLAUDE_CONFIG_DIR: {} }}, harness: \"claude\", computerUse: false }};\n",
                serde_json::to_string(FAKE_CLAUDE).unwrap(),
                serde_json::to_string(&dir.path().join(CLAUDE_CONFIG).to_string_lossy()).unwrap()
            ),
        )
        .unwrap();
        let recorder = Arc::new(Recorder::default());
        let host = Arc::new(ReviewHost::default());
        let services = Services::with_chat_config(
            paths,
            host.clone(),
            recorder.clone(),
            AppInfo {
                version: "0.0.0-test".into(),
                client_info: "AI Bridge Desktop (test)".into(),
            },
            ChatConfig::default(),
        );
        let mut router = Router::new(services.clone());
        ai_bridge_core::handlers::register_all(&mut router);
        Self {
            dir,
            router: Arc::new(router),
            recorder,
            host,
            services,
            next_request: Mutex::new(0),
        }
    }

    /// A project folder whose CLI plays `scenario`.
    fn project(&self, name: &str, scenario: &[Value]) -> Project {
        let dir = self.dir.path().join(name);
        std::fs::create_dir_all(dir.join(".ai-bridge")).unwrap();
        std::fs::create_dir_all(dir.join(".fake-claude")).unwrap();
        let project = Project { dir };
        project.set_scenario(scenario);
        project
    }

    /// The guard of every test here: resolve the CLI the way a chat in `working_dir` will, and
    /// refuse to go on unless that is the fake, with this rig's folder as its data directory and
    /// none of the parent's Claude credentials in its environment. A chat that would start the real
    /// `claude` is a test that must not run: a real CLI started from here can reach the user's
    /// login.
    async fn assert_fake_cli(&self, working_dir: &str) {
        let context = self.services.cli.context(Some(working_dir)).await;
        assert_eq!(
            context.command, FAKE_CLAUDE,
            "REFUSING TO RUN: a chat in {working_dir} would start {:?}, not the fake CLI",
            context.command
        );
        let config = self.dir.path().join(CLAUDE_CONFIG);
        assert_eq!(
            context.env.get("CLAUDE_CONFIG_DIR"),
            Some(&*config.to_string_lossy()),
            "REFUSING TO RUN: the CLI of a chat in {working_dir} would not be confined to the rig's data directory"
        );
        let inherited: Vec<&str> = context
            .env
            .iter()
            .map(|(name, _)| name)
            .filter(|name| is_claude_credential(name))
            .collect();
        assert_eq!(
            inherited,
            ["CLAUDE_CONFIG_DIR"],
            "REFUSING TO RUN: the CLI's environment would carry Claude settings of the parent"
        );
    }

    /// Send a request the way a window does; the `ACK` or `ERROR` that answered it.
    async fn request(&self, window: &str, kind: MessageType, payload: Value) -> Entry {
        // Any request about a project can start that project's CLI.
        if let Some(working_dir) = payload.get("workingDir").and_then(Value::as_str) {
            self.assert_fake_cli(working_dir).await;
        }
        let id = {
            let mut next = self.next_request.lock().unwrap();
            *next += 1;
            format!("req-{next}")
        };
        let message = json!({ "type": kind.as_str(), "requestId": id, "payload": payload });
        self.router
            .handle(window, Envelope::from_value(message).expect("an envelope"))
            .await;
        self.recorder
            .entries()
            .into_iter()
            .rev()
            .find(|e| {
                e.window.as_deref() == Some(window)
                    && e.envelope.request_id.as_deref() == Some(id.as_str())
            })
            .unwrap_or_else(|| panic!("{kind} was not answered"))
    }

    /// `SEND_MESSAGE`, and wait for the permission request to reach `w1`.
    async fn ask(&self, project: &Project) {
        self.request(
            "w1",
            MessageType::SEND_MESSAGE,
            json!({ "sessionId": SESSION, "workingDir": project.path(), "content": "edit it" }),
        )
        .await;
        // Either the prompt reaches the window, or the CLI fails and says why.
        let entry = self
            .recorder
            .wait_for("the permission request", |e| {
                e.kind() == "SERVICE_ERROR"
                    || (e.kind() == MessageType::CLI_EVENT.as_str()
                        && e.payload()["type"] == "control_request")
            })
            .await;
        assert_ne!(entry.kind(), "SERVICE_ERROR", "{}", entry.payload());
        assert_eq!(entry.payload()["request_id"], "perm-1");
    }

    /// Wait until the proposal is stored, and fetch it the way the sheet does.
    async fn preview(&self, tool_use_id: &str) -> Value {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let answer = self
                .request(
                    "w1",
                    MessageType::GET_DIFF_PREVIEW,
                    json!({ "toolUseId": tool_use_id }),
                )
                .await;
            let preview = answer.payload()["preview"].clone();
            if !preview.is_null() {
                return preview;
            }
            assert!(Instant::now() < deadline, "the proposal was never stored");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Wait until the app has the file under watch (so a change after this is noticed).
    async fn watching(&self) {
        let deadline = Instant::now() + PATIENCE;
        while self.host.watches_started.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < deadline, "the file was never watched");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn base_changed(&self) -> Vec<Value> {
        self.recorder
            .payloads("w1", MessageType::REVIEW_BASE_CHANGED)
    }
}

// --- scenarios -------------------------------------------------------------------------------------

const BEFORE: &str =
    "debug: false\npad-0\npad-1\npad-2\npad-3\npad-4\npad-5\npad-6\npad-7\ntimeout: 30\n";
const AFTER: &str =
    "debug: true\npad-0\npad-1\npad-2\npad-3\npad-4\npad-5\npad-6\npad-7\ntimeout: 60\n";

/// The two changed lines, as the sheet reports the ranges it kept (0-based, end-exclusive).
fn r_debug() -> Value {
    json!({ "oldStart": 0, "oldEnd": 1, "newStart": 0, "newEnd": 1 })
}

fn r_timeout() -> Value {
    json!({ "oldStart": 9, "oldEnd": 10, "newStart": 9, "newEnd": 10 })
}

fn multi_edit(path: &str) -> Value {
    json!({ "file_path": path, "edits": [
        { "old_string": "debug: false", "new_string": "debug: true" },
        { "old_string": "timeout: 30", "new_string": "timeout: 60" }
    ] })
}

/// A turn in which Claude announces `tool`, asks permission for it (request `perm-1`, tool use
/// `toolu_1`), waits for the answer, sees the tool succeed, and finishes; then `then`.
fn asking(tool: &str, input: Value, then: Vec<Value>) -> Vec<Value> {
    let mut steps = vec![
        init(),
        expect_user(),
        json!({ "emit": { "type": "assistant", "session_id": "$session", "message": {
            "role": "assistant", "model": "fake-model",
            "content": [{ "type": "tool_use", "id": "toolu_1", "name": tool, "input": input }] } } }),
        json!({ "emit": { "type": "control_request", "request_id": "perm-1",
            "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input,
                "tool_use_id": "toolu_1" } } }),
        json!({ "expect": { "type": "control_response" } }),
        // The real CLI runs the tool and asks the model for its next message before it reports a
        // result, which takes far longer than the app needs to hold a notice for that turn's end.
        // The fake would answer at once, so it is made to take its time.
        json!({ "sleep_ms": 300 }),
        json!({ "emit": { "type": "user", "session_id": "$session", "message": { "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": "toolu_1",
                "content": "The file has been updated." }] } } }),
        assistant("done"),
        result("done"),
    ];
    steps.extend(then);
    steps
}

/// What a notice held for the end of the turn needs to arrive: the CLI reads one more user line.
fn then_a_notice() -> Vec<Value> {
    vec![
        expect_user(),
        assistant("noted"),
        result("noted"),
        sleeping(),
    ]
}

fn resolve_payload(path_independent: Value) -> Value {
    let mut payload = json!({
        "toolUseId": "toolu_1", "controlRequestId": "perm-1", "sessionId": SESSION
    });
    payload
        .as_object_mut()
        .unwrap()
        .extend(path_independent.as_object().cloned().unwrap());
    payload
}

/// `JSON.stringify(path)`, as a path lands in the `control_response`.
fn json_text(text: &str) -> String {
    serde_json::to_string(text).unwrap()
}

// --- the guard -------------------------------------------------------------------------------------

// Only the guard is called here, never a request: if the guard did not work, these would be the
// tests that started a real CLI.
#[tokio::test]
#[should_panic(expected = "REFUSING TO RUN: a chat in")]
async fn the_guard_refuses_a_rig_whose_chat_would_start_the_real_cli() {
    let rig = ReviewRig::new();
    // The global settings no longer name the fake: a chat would start `claude` from the PATH.
    std::fs::write(
        rig.dir.path().join("home/.ai-bridge/settings.js"),
        "export default {};
",
    )
    .unwrap();
    let project = rig.project("guarded", &[]);
    rig.assert_fake_cli(&project.path()).await;
}

#[tokio::test]
#[should_panic(expected = "would not be confined to the rig's data directory")]
async fn the_guard_refuses_a_cli_that_could_reach_the_users_own_data_directory() {
    let rig = ReviewRig::new();
    std::fs::write(
        rig.dir.path().join("home/.ai-bridge/settings.js"),
        format!(
            "export default {{ cliPath: {} }};
",
            serde_json::to_string(FAKE_CLAUDE).unwrap()
        ),
    )
    .unwrap();
    let project = rig.project("guarded-config", &[]);
    rig.assert_fake_cli(&project.path()).await;
}

#[tokio::test]
async fn the_guard_passes_the_rig_as_it_is_built() {
    let rig = ReviewRig::new();
    let project = rig.project("guard-ok", &[]);
    rig.assert_fake_cli(&project.path()).await;
}

// --- the proposal ----------------------------------------------------------------------------------

#[tokio::test]
async fn an_edit_permission_request_carries_the_preview_the_review_sheet_reads() {
    let rig = ReviewRig::new();
    let project = rig.project("preview", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, "debug: false\n").unwrap();
    let path = file.to_string_lossy().into_owned();
    let input =
        json!({ "file_path": path, "old_string": "debug: false", "new_string": "debug: true" });
    project.set_scenario(&asking("Edit", input.clone(), vec![sleeping()]));

    rig.ask(&project).await;
    let preview = rig.preview("toolu_1").await;

    // Sent whole, in the shape the sheet's `DiffPreview` reads.
    assert_eq!(
        preview,
        json!({
            "filePath": path,
            "oldContent": "debug: false\n",
            "newContent": "debug: true\n",
            "hunks": [{ "index": 0, "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                "lines": ["-debug: false", "+debug: true"] }],
            "input": input,
            "toolName": "Edit",
            "sessionId": SESSION,
            "controlRequestId": "perm-1"
        })
    );
    assert_eq!(
        preview.to_string(),
        format!(
            r#"{{"filePath":{p},"oldContent":"debug: false\n","newContent":"debug: true\n","hunks":[{{"index":0,"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-debug: false","+debug: true"]}}],"input":{{"file_path":{p},"old_string":"debug: false","new_string":"debug: true"}},"toolName":"Edit","sessionId":"{SESSION}","controlRequestId":"perm-1"}}"#,
            p = json_text(&path)
        )
    );

    // The window is told to draw the review in the sheet; nothing is opened by the app.
    let opened = rig
        .request(
            "w1",
            MessageType::OPEN_DIFF,
            json!({ "toolUseId": "toolu_1" }),
        )
        .await;
    assert_eq!(opened.kind(), "ACK");
    assert_eq!(opened.payload()["status"], "ok");
    assert_eq!(opened.payload()["target"], "built-in-overlay");
    assert!(rig.host.closed().is_empty());
}

#[tokio::test]
async fn a_request_for_a_tool_that_edits_no_file_leaves_no_preview() {
    let rig = ReviewRig::new();
    let project = rig.project("bash", &[]);
    project.set_scenario(&asking(
        "Bash",
        json!({ "command": "echo hi" }),
        vec![sleeping()],
    ));
    rig.ask(&project).await;
    // Stored (or not) a moment after the prompt reaches the window.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let fetched = rig
        .request(
            "w1",
            MessageType::GET_DIFF_PREVIEW,
            json!({ "toolUseId": "toolu_1" }),
        )
        .await;
    assert_eq!(fetched.payload()["preview"], Value::Null);
    // And nothing is named to open: the sender mounts nothing.
    let opened = rig
        .request(
            "w1",
            MessageType::OPEN_DIFF,
            json!({ "toolUseId": "toolu_1" }),
        )
        .await;
    assert!(opened.payload().get("target").is_none());
    assert_eq!(opened.payload()["status"], "ok");
}

// --- partial approval ------------------------------------------------------------------------------

#[tokio::test]
async fn a_partial_approval_writes_the_exact_control_response_and_tells_claude_what_was_declined() {
    let rig = ReviewRig::new();
    let project = rig.project("partial", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), then_a_notice()));

    rig.ask(&project).await;
    let preview = rig.preview("toolu_1").await;
    assert_eq!(preview["newContent"], AFTER);
    assert_eq!(preview["hunks"].as_array().unwrap().len(), 2);

    // Keep the first change, decline the second.
    let answered = rig
        .request(
            "w1",
            MessageType::RESOLVE_DIFF,
            resolve_payload(json!({ "acceptedRanges": [r_debug()] })),
        )
        .await;
    assert_eq!(answered.kind(), "ACK");
    assert_eq!(
        answered.payload(),
        json!({ "requestId": answered.envelope.request_id, "status": "ok", "outcome": "answered" })
    );

    // The CLI's tool call is rewritten to exactly the kept subset, in Edit shape.
    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"perm-1","response":{{"behavior":"allow","updatedInput":{{"file_path":{},"old_string":"debug: false\n","new_string":"debug: true\n","replace_all":false}}}}}}}}"#,
            json_text(&path)
        )
    );

    // The chat hears its prompt is settled, twice over: by the answer, and by the review.
    assert_eq!(
        rig.recorder
            .payloads("w1", MessageType::PERMISSION_RESOLVED),
        [
            json!({ "controlRequestId": "perm-1" }),
            json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1" })
        ]
    );
    // The entry is consumed, so a second answer cannot re-apply it, and the review window closes.
    assert_eq!(
        rig.request(
            "w1",
            MessageType::GET_DIFF_PREVIEW,
            json!({ "toolUseId": "toolu_1" })
        )
        .await
        .payload()["preview"],
        Value::Null
    );
    let deadline = Instant::now() + PATIENCE;
    while rig.host.closed().is_empty() {
        assert!(
            Instant::now() < deadline,
            "the review window was never closed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(rig.host.closed(), ["toolu_1"]);

    // What landed is not what was proposed, so Claude is told - once its turn is over, as a user
    // message of a turn of its own - and told the rest was declined on purpose.
    let log = project.wait_for_stdin(3).await;
    let notice: Value = serde_json::from_str(&log[2]).unwrap();
    assert_eq!(notice["type"], "user");
    let text = notice["message"]["content"].as_str().unwrap();
    assert!(text.starts_with("<system-reminder>\n"));
    assert!(text.contains(
        "The user chose which parts of your proposed change to apply, and declined the rest."
    ));
    assert!(text.contains("-debug: false\n+debug: true"));
    assert!(text.contains("DECLINED on purpose"));
    // It is shown in the chat as the user message it is.
    rig.recorder
        .wait_for_count("w1", MessageType::USER_MESSAGE_BROADCAST, 1)
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
}

#[tokio::test]
async fn keeping_every_region_lets_the_original_call_through_and_says_nothing_to_claude() {
    let rig = ReviewRig::new();
    let project = rig.project("all", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));

    rig.ask(&project).await;
    rig.preview("toolu_1").await;
    rig.request(
        "w1",
        MessageType::RESOLVE_DIFF,
        resolve_payload(json!({ "acceptedRanges": [r_debug(), r_timeout()] })),
    )
    .await;

    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{}}}}"#
    );
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_until_idle().await;
    assert_eq!(
        project.stdin_log().len(),
        2,
        "no notice was held for Claude"
    );
}

#[tokio::test]
async fn keeping_nothing_denies_the_request_with_the_declined_marker() {
    let rig = ReviewRig::new();
    let project = rig.project("deny", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));

    rig.ask(&project).await;
    rig.preview("toolu_1").await;
    rig.request(
        "w1",
        MessageType::RESOLVE_DIFF,
        resolve_payload(json!({ "acceptedRanges": [] })),
    )
    .await;

    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"perm-1\",\"response\":{\"behavior\":\"deny\",\"message\":\"\\u200bUser declined to run this tool.\"}}}"
            .replace("\\u200b", "\u{200B}")
    );
}

#[tokio::test]
async fn text_the_reviewer_typed_is_what_the_cli_writes_and_claude_is_told_so() {
    let rig = ReviewRig::new();
    let project = rig.project("typed", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), then_a_notice()));

    rig.ask(&project).await;
    rig.preview("toolu_1").await;
    let typed = AFTER.replacen("debug: true", "debug: MAYBE", 1);
    rig.request(
        "w1",
        MessageType::RESOLVE_DIFF,
        resolve_payload(json!({
            "acceptedRanges": [r_debug(), r_timeout()], "editedContent": typed })),
    )
    .await;

    let log = project.wait_for_stdin(2).await;
    let response: Value = serde_json::from_str(&log[1]).unwrap();
    let input = &response["response"]["response"]["updatedInput"];
    assert_eq!(response["response"]["response"]["behavior"], "allow");
    // Applying the amended edit to the file gives the reviewer's text.
    let applied = BEFORE.replacen(
        input["old_string"].as_str().unwrap(),
        input["new_string"].as_str().unwrap(),
        1,
    );
    assert_eq!(applied, typed);
    assert_eq!(input["replace_all"], false);

    let log = project.wait_for_stdin(3).await;
    assert!(log[2].contains("The user edited your proposed change before applying it."));
    assert!(log[2].contains("+debug: MAYBE"));
}

#[tokio::test]
async fn allow_all_edits_installs_the_session_rule_with_the_answer() {
    let rig = ReviewRig::new();
    let project = rig.project("rule", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));

    rig.ask(&project).await;
    rig.preview("toolu_1").await;
    rig.request(
        "w1",
        MessageType::RESOLVE_DIFF,
        resolve_payload(json!({
            "acceptedRanges": [r_debug(), r_timeout()], "allowAllEditsThisSession": true })),
    )
    .await;

    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{},"updatedPermissions":[{"type":"addRules","rules":[{"toolName":"Edit"},{"toolName":"Write"},{"toolName":"MultiEdit"},{"toolName":"NotebookEdit"}],"behavior":"allow","destination":"session"}]}}}"#
    );
}

#[tokio::test]
async fn an_answer_for_a_session_whose_cli_is_gone_is_an_error_and_keeps_the_review() {
    let rig = ReviewRig::new();
    let project = rig.project("gone", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));
    rig.ask(&project).await;
    rig.preview("toolu_1").await;

    // Another session: no CLI of that name is running.
    let answered = rig
        .request(
            "w1",
            MessageType::RESOLVE_DIFF,
            json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1",
                "sessionId": "sess-nobody", "acceptedRanges": [r_debug()] }),
        )
        .await;

    assert_eq!(answered.payload()["status"], "error");
    assert_eq!(
        answered.payload()["error"],
        "The Claude session is no longer running; the review was kept open."
    );
    assert_eq!(project.stdin_log().len(), 1, "nothing reached the CLI");
    assert!(!rig.host.closed().contains(&"toolu_1".to_owned()));
    // Still there to answer, to the right session this time.
    assert!(!rig.preview("toolu_1").await.is_null());
    let malformed = rig
        .request(
            "w1",
            MessageType::RESOLVE_DIFF,
            json!({ "toolUseId": "toolu_1" }),
        )
        .await;
    assert_eq!(
        malformed.payload()["error"],
        "malformed RESOLVE_DIFF payload"
    );
}

// --- the base moves --------------------------------------------------------------------------------

#[tokio::test]
async fn a_review_whose_file_moved_is_warned_early_then_held_at_approval_and_answerable_after_a_refresh(
) {
    let rig = ReviewRig::new();
    let project = rig.project("moved", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));

    rig.ask(&project).await;
    rig.preview("toolu_1").await;
    rig.watching().await;

    // The user saves the file while the review waits: the early warning reaches the window.
    let moved = BEFORE.replacen("pad-3", "pad-3 USER WIP", 1);
    std::fs::write(&file, &moved).unwrap();
    let deadline = Instant::now() + PATIENCE;
    while rig.base_changed().is_empty() {
        assert!(Instant::now() < deadline, "the move was never announced");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let warning = rig.base_changed()[0].clone();
    assert_eq!(
        warning,
        json!({ "toolUseId": "toolu_1", "filePath": path, "reason": "changed",
            "overlapsAccepted": true, "blockedApproval": false })
    );
    // Sent to every window, not to the session's: the window drawing a review may never have
    // subscribed to the session.
    assert!(rig
        .recorder
        .entries()
        .iter()
        .filter(|e| e.kind() == "REVIEW_BASE_CHANGED")
        .all(|e| e.window.is_none()));
    let early_warnings = rig.base_changed().len();

    // The review's Confirm is held: nothing is sent to the CLI, and the gate says so.
    let held = rig
        .request(
            "w1",
            MessageType::RESOLVE_DIFF,
            resolve_payload(json!({ "acceptedRanges": [r_debug(), r_timeout()] })),
        )
        .await;
    assert_eq!(held.payload()["status"], "ok");
    assert_eq!(held.payload()["outcome"], "held");
    assert_eq!(project.stdin_log().len(), 1);
    let pushes = rig.base_changed();
    let gate = pushes.last().unwrap();
    assert!(pushes.len() > early_warnings);
    assert_eq!(gate["blockedApproval"], true);
    assert_eq!(gate["toolUseId"], "toolu_1");

    // So is the chat prompt's Yes - the button the reporter of #359 actually pressed.
    let yes = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1", "approved": true }),
        )
        .await;
    assert_eq!(
        yes.payload(),
        json!({ "requestId": yes.envelope.request_id, "status": "held" })
    );
    assert_eq!(project.stdin_log().len(), 1);
    // And a denial is never held: refusing must always be possible. (Not sent here - the request
    // is needed below.)

    // The reviewer refreshes: the proposal is restated against the file as it is now.
    let refreshed = rig
        .request(
            "w1",
            MessageType::REFRESH_DIFF_PREVIEW,
            json!({ "toolUseId": "toolu_1" }),
        )
        .await;
    assert_eq!(refreshed.payload()["status"], "ok");
    assert_eq!(refreshed.payload()["outcome"], "refreshed");
    assert!(refreshed.payload().get("reason").is_none());
    let preview = &refreshed.payload()["preview"];
    assert_eq!(preview["oldContent"], moved.as_str());
    assert_eq!(
        preview["newContent"],
        moved
            .replacen("debug: false", "debug: true", 1)
            .replacen("timeout: 30", "timeout: 60", 1)
    );
    assert_eq!(preview["controlRequestId"], "perm-1");
    // Asking again gives the same restated review.
    assert_eq!(rig.preview("toolu_1").await["oldContent"], moved.as_str());

    // Answered against what is really there, the approval goes through.
    let answered = rig
        .request(
            "w1",
            MessageType::RESOLVE_DIFF,
            resolve_payload(json!({ "acceptedRanges": [r_debug(), r_timeout()] })),
        )
        .await;
    assert_eq!(answered.payload()["outcome"], "answered");
    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{}}}}"#
    );
    rig.recorder.wait_for_cli_event("w1", "result").await;
}

#[tokio::test]
async fn a_file_deleted_under_the_review_is_held_as_unreadable_and_cannot_be_rebuilt() {
    let rig = ReviewRig::new();
    let project = rig.project("deleted", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));
    rig.ask(&project).await;
    rig.preview("toolu_1").await;

    std::fs::remove_file(&file).unwrap();
    let held = rig
        .request(
            "w1",
            MessageType::RESOLVE_DIFF,
            resolve_payload(json!({ "acceptedRanges": [r_debug(), r_timeout()] })),
        )
        .await;
    assert_eq!(held.payload()["outcome"], "held");
    let gate = rig.base_changed().last().unwrap().clone();
    assert_eq!(gate["reason"], "unreadable");
    assert_eq!(gate["blockedApproval"], true);

    let refreshed = rig
        .request(
            "w1",
            MessageType::REFRESH_DIFF_PREVIEW,
            json!({ "toolUseId": "toolu_1" }),
        )
        .await;
    assert_eq!(
        refreshed.payload(),
        json!({ "requestId": refreshed.envelope.request_id, "status": "ok",
            "outcome": "unrebuildable", "reason": "unreadable", "preview": null })
    );
    // A denial still goes through: refusing must always be possible.
    let denied = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1", "approved": false }),
        )
        .await;
    assert_eq!(denied.payload()["status"], "resolved");
    let log = project.wait_for_stdin(2).await;
    assert!(log[1].contains(r#""behavior":"deny""#));
}

// --- the chat prompt and the tracker -----------------------------------------------------------------

#[tokio::test]
async fn approving_from_the_chat_prompt_consumes_the_review_and_the_edit_is_reported_to_the_host() {
    let rig = ReviewRig::new();
    let project = rig.project("chat-yes", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    project.set_scenario(&asking("MultiEdit", multi_edit(&path), vec![sleeping()]));
    rig.ask(&project).await;
    rig.preview("toolu_1").await;
    rig.watching().await;

    let yes = rig
        .request(
            "w1",
            MessageType::TOOL_RESPONSE,
            json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1", "approved": true }),
        )
        .await;
    assert_eq!(yes.payload()["status"], "resolved");

    // The plain approval means the whole change: the call goes through as the CLI made it.
    let log = project.wait_for_stdin(2).await;
    assert_eq!(
        log[1],
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"perm-1","response":{"behavior":"allow","updatedInput":{}}}}"#
    );
    // The question is settled: the entry is gone and the review window closes.
    assert_eq!(
        rig.request(
            "w1",
            MessageType::GET_DIFF_PREVIEW,
            json!({ "toolUseId": "toolu_1" })
        )
        .await
        .payload()["preview"],
        Value::Null
    );
    let deadline = Instant::now() + PATIENCE;
    while rig.host.closed().is_empty() {
        assert!(
            Instant::now() < deadline,
            "the review window was never closed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // The tracker saw the edit announced, then succeed: the host is asked to reload that file once.
    let deadline = Instant::now() + PATIENCE;
    while rig.host.refreshed().is_empty() {
        assert!(
            Instant::now() < deadline,
            "the host was never told the file changed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(rig.host.refreshed(), [vec![path]]);
}

#[tokio::test]
async fn a_tool_that_was_denied_is_not_reported_as_an_edited_file() {
    let rig = ReviewRig::new();
    let project = rig.project("chat-no", &[]);
    let file = project.path_in("config.txt");
    std::fs::write(&file, BEFORE).unwrap();
    let path = file.to_string_lossy().into_owned();
    // The CLI reports the tool as failed, as it does for a refused edit.
    let mut scenario = asking("MultiEdit", multi_edit(&path), vec![sleeping()]);
    scenario[6] = json!({ "emit": { "type": "user", "session_id": "$session", "message": {
        "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "toolu_1",
            "content": "The user doesn't want to proceed", "is_error": true }] } } });
    project.set_scenario(&scenario);
    rig.ask(&project).await;
    rig.preview("toolu_1").await;

    rig.request(
        "w1",
        MessageType::TOOL_RESPONSE,
        json!({ "toolUseId": "toolu_1", "controlRequestId": "perm-1", "approved": false }),
    )
    .await;

    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_until_idle().await;
    assert!(rig.host.refreshed().is_empty());
}

impl ReviewRig {
    async fn wait_until_idle(&self) {
        let deadline = Instant::now() + PATIENCE;
        while !self.services.tasks.limiter().snapshot().tasks.is_empty() {
            assert!(Instant::now() < deadline, "the queue never emptied");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Drop for ReviewRig {
    fn drop(&mut self) {
        // Whatever a failing test left running goes with it.
        self.services.shutdown();
        // And the folder: the fake CLIs run inside it, and the ones just ended may still hold it.
        remove_dir_retrying(self.dir.path());
    }
}
