//! The sign-in against a REAL pseudo-terminal: `AUTHENTICATE_MCP_SERVER` runs the fake CLI under
//! `portable-pty` (ConPTY on Windows), and the fake prints what `claude mcp login --no-browser` prints
//! (an OSC 8 link followed by the visible URL, the cancel hint, the paste prompt), then reads typed
//! lines until one holds `code=`.
//!
//! Ports `mcp-login.pty.test.ts`, which was opt-in because it needed the native addon; the terminal
//! is part of the build here, so it runs with every test. The unit tests of `src/mcp/login` cover the
//! parsing against a fake terminal; this shows the terminal itself works: the output arrives, the
//! typed address arrives, cancel and a closed window end the process.

mod mcp_support;

use ai_bridge_core::MessageType;
use mcp_support::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const WINDOW: &str = "main";
const NAME: &str = "claude.ai Q&A & echo INJECTED";
const AUTH_URL: &str = "http://127.0.0.1:19900/authorize?state=abc";

/// The fake's side of `claude mcp login --no-browser <name>`.
fn login_section() -> Vec<Value> {
    let link = format!(
        "Starting authentication…\r\nVisit this URL to authorize:\r\n  \u{1b}[94m\u{1b}]8;id=1-1;{AUTH_URL}\u{1b}\\{AUTH_URL}\u{1b}[m\u{1b}]8;;\u{1b}\\\r\n"
    );
    section(
        &["mcp", "login"],
        vec![
            json!({ "emit_raw": link, "newline": false }),
            json!({ "emit_raw": "Waiting for authorization… (^C to cancel)\r\nOr paste the redirect URL here: ", "newline": false }),
            json!({ "expect_line": { "contains": "code=", "else_emit_raw":
                "\r\nThat doesn't look like a redirect URL for this sign-in — paste the full address from the browser page this sign-in opened.\r\nOr paste the redirect URL here: " } }),
            json!({ "emit_raw": "\r\nAuthenticated. Its tools are now available in Claude Code.\r\n", "newline": false }),
        ],
    )
}

/// Wait for a push of the sign-in run that satisfies `wanted`.
async fn wait_for_status(rig: &Rig, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let seen = rig
            .recorder
            .payloads(WINDOW, MessageType::MCP_SERVER_AUTHENTICATION_STATUS);
        if let Some(found) = seen.iter().find(|payload| wanted(payload)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; saw {:?}",
            seen.iter()
                .map(|p| (p["state"].clone(), p["error"].clone()))
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn state_is(state: &'static str) -> impl Fn(&Value) -> bool {
    move |payload| payload["state"] == state
}

async fn start_login(rig: &Rig, project: &Project) -> Value {
    let entry = rig
        .request(
            WINDOW,
            MessageType::AUTHENTICATE_MCP_SERVER,
            json!({ "name": NAME, "workingDir": project.path() }),
        )
        .await;
    assert_eq!(entry.kind(), "ACK");
    entry.payload()
}

async fn submit(rig: &Rig, callback_url: &str) -> Value {
    rig.request(
        WINDOW,
        MessageType::SUBMIT_MCP_OAUTH_CALLBACK_URL,
        json!({ "name": NAME, "callbackUrl": callback_url }),
    )
    .await
    .payload()
}

#[tokio::test]
async fn a_sign_in_through_a_refused_paste_and_a_good_one_reaches_succeeded() {
    let rig = rig().await;
    let project = rig.project("login", &login_section());

    let started = start_login(&rig, &project).await;
    assert_eq!(started["status"], "started");

    // The first push is the run starting; then the URL arrives through the real terminal.
    let first = wait_for_status(&rig, "the run to start", state_is("starting")).await;
    assert_eq!(first["name"], NAME);
    assert_eq!(first["workingDir"], json!(project.path()));
    let awaiting =
        wait_for_status(&rig, "the authorization URL", state_is("awaiting-callback")).await;
    assert_eq!(awaiting["url"], AUTH_URL);

    // The CLI was started with the name as ONE argument.
    assert_eq!(project.argv(0), ["mcp", "login", "--no-browser", NAME]);

    // A paste the CLI refuses: its sentence comes back, and the run waits again.
    assert_eq!(
        submit(&rig, "http://localhost:1/callback?nothing=here").await["status"],
        "ok"
    );
    let refused = wait_for_status(&rig, "the refusal", |p| {
        p["state"] == "awaiting-callback" && p["error"].is_string()
    })
    .await;
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("doesn't look like a redirect URL"));
    assert_eq!(refused["url"], AUTH_URL);

    // The good one completes the sign-in.
    assert_eq!(
        submit(&rig, "http://localhost:1/callback?code=ok&state=abc").await["status"],
        "ok"
    );
    let done = wait_for_status(&rig, "SUCCEEDED", state_is("succeeded")).await;
    assert_eq!(done["exitCode"], 0);
    assert!(done.get("error").is_none());
    // Nothing is left to paste into.
    assert_eq!(
        submit(&rig, "http://localhost:1/callback?code=ok").await["status"],
        "error"
    );
}

#[tokio::test]
async fn cancel_ends_the_process() {
    let rig = rig().await;
    let project = rig.project("login-cancel", &login_section());
    start_login(&rig, &project).await;
    wait_for_status(&rig, "the authorization URL", state_is("awaiting-callback")).await;
    let pid = project.pid(0);
    assert!(is_alive(pid));

    let cancelled = rig
        .request(
            WINDOW,
            MessageType::CANCEL_MCP_SERVER_AUTHENTICATION,
            json!({ "name": NAME }),
        )
        .await
        .payload();
    assert_eq!(cancelled["cancelled"], true);

    wait_for_status(&rig, "CANCELLED", state_is("cancelled")).await;
    wait_until_gone_async(pid).await;
    // Cancelling again says there was nothing to cancel.
    let again = rig
        .request(
            WINDOW,
            MessageType::CANCEL_MCP_SERVER_AUTHENTICATION,
            json!({ "name": NAME }),
        )
        .await
        .payload();
    assert_eq!(again["cancelled"], false);
}

#[tokio::test]
async fn closing_the_window_ends_its_sign_in_without_a_word() {
    let rig = rig().await;
    let project = rig.project("login-close", &login_section());
    start_login(&rig, &project).await;
    wait_for_status(&rig, "the authorization URL", state_is("awaiting-callback")).await;
    let pid = project.pid(0);
    let pushed = rig
        .recorder
        .payloads(WINDOW, MessageType::MCP_SERVER_AUTHENTICATION_STATUS)
        .len();

    rig.close_window(WINDOW);

    wait_until_gone_async(pid).await;
    assert_eq!(
        rig.recorder
            .payloads(WINDOW, MessageType::MCP_SERVER_AUTHENTICATION_STATUS)
            .len(),
        pushed,
        "nobody is told: the window is gone"
    );
}

#[tokio::test]
async fn a_second_start_while_it_runs_reports_where_it_is_and_starts_nothing() {
    let rig = rig().await;
    let project = rig.project("login-twice", &login_section());
    start_login(&rig, &project).await;
    wait_for_status(&rig, "the authorization URL", state_is("awaiting-callback")).await;
    let before = rig
        .recorder
        .payloads(WINDOW, MessageType::MCP_SERVER_AUTHENTICATION_STATUS)
        .len();

    assert_eq!(start_login(&rig, &project).await["status"], "started");

    assert_eq!(project.records().len(), 1, "one process");
    let after = rig
        .recorder
        .payloads(WINDOW, MessageType::MCP_SERVER_AUTHENTICATION_STATUS);
    assert_eq!(after.len(), before + 1);
    assert_eq!(after.last().unwrap()["state"], "awaiting-callback");
    assert_eq!(after.last().unwrap()["url"], AUTH_URL);
    // Leave nothing running.
    rig.close_window(WINDOW);
    wait_until_gone_async(project.pid(0)).await;
}

#[tokio::test]
async fn a_cli_that_cannot_be_started_is_an_error_answer_and_not_a_hang() {
    let rig = rig().await;
    let project = rig.project("login-missing", &[]);
    use_cli(
        &rig,
        &rig.dir
            .path()
            .join("none")
            .join("claude.exe")
            .to_string_lossy(),
    )
    .await;
    let answer = start_login(&rig, &project).await;
    // Whether the terminal refuses the program (fall back to the typed command) or the launcher
    // lookup does, it is an answer the UI can show.
    assert!(
        matches!(
            answer["status"].as_str(),
            Some("terminal-required") | Some("error")
        ),
        "{answer}"
    );
}

#[tokio::test]
async fn a_working_directory_that_does_not_exist_is_an_error_answer() {
    let rig = rig().await;
    let missing = rig.dir.path().join("no-such-project");
    let entry = rig
        .request(
            WINDOW,
            MessageType::AUTHENTICATE_MCP_SERVER,
            json!({ "name": "x", "workingDir": missing.to_string_lossy() }),
        )
        .await;
    assert_eq!(entry.payload()["status"], "error");
}

/// A `.cmd` launcher in a folder with a space, and a name full of cmd metacharacters: the pre-quoted
/// command line has to reach `cmd.exe` as built, and the CLI has to receive the name exactly.
#[cfg(windows)]
#[tokio::test]
async fn a_cmd_launcher_receives_the_name_exactly_through_the_pre_quoted_command_line() {
    let rig = rig().await;
    let project = rig.project("login-cmd", &login_section());
    let launcher_dir = rig.dir.path().join("npm dir");
    std::fs::create_dir_all(&launcher_dir).unwrap();
    let launcher = launcher_dir.join("claude.cmd");
    std::fs::write(&launcher, format!("@\"{FAKE_CLAUDE}\" %*\r\n")).unwrap();
    use_cli(&rig, &launcher.to_string_lossy()).await;

    let started = start_login(&rig, &project).await;
    assert_eq!(started["status"], "started", "{started}");
    let awaiting =
        wait_for_status(&rig, "the authorization URL", state_is("awaiting-callback")).await;
    assert_eq!(awaiting["url"], AUTH_URL);
    assert_eq!(project.argv(0), ["mcp", "login", "--no-browser", NAME]);

    rig.close_window(WINDOW);
}
