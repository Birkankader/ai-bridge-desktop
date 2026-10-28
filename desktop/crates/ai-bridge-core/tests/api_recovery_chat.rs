//! API recovery through the queue and a real (fake) CLI process: the cases of
//! `api-recovery.integration.test.ts`.
//!
//! The wait before a retry is capped by `ChatConfig::recovery_delay_cap` so a test does not sit out
//! two seconds per attempt; the state machine that decides how long to wait, and how often, is
//! tested on its own (`recovery::api_recovery`). The CLI is `src/bin/fake-claude.rs`: a start with
//! `--session-id` plays the first section of a scenario and a start with `--resume` the second.

mod chat_support;

use ai_bridge_core::chat::ChatConfig;
use ai_bridge_core::recovery::MAX_UNREAD_RESENDS;
use ai_bridge_core::sessions::continue_prompts::{AUTO_CONTINUE_PROMPT, OUTPUT_CONTINUE_PROMPT};
use ai_bridge_core::MessageType;
use chat_support::*;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SOCKET_ERROR: &str = "API Error: The socket connection was closed unexpectedly. For more information, pass `verbose: true` in the second argument to fetch()";
// No numeric limit to learn, so the CLI is not restarted between attempts.
const CONTEXT_ERROR: &str = "API Error:400 prompt is too long";
// A reply that outgrew the output limit. Its retry waits for nothing (0 ms).
const OUTPUT_ERROR: &str = "API Error: Claude's response exceeded the 8192 output token maximum. To configure this behavior, set the CLAUDE_CODE_MAX_OUTPUT_TOKENS environment variable.";

fn rig() -> Rig {
    Rig::with_config(ChatConfig {
        recovery_delay_cap: Duration::from_millis(40),
        ..ChatConfig::default()
    })
}

/// What the CLI prints when the API refused the request.
fn api_failure(text: &str) -> Value {
    json!({ "emit": { "type": "assistant", "session_id": "$session", "is_api_error_message": true,
        "message": { "role": "assistant", "content": [{ "type": "text", "text": text }] } } })
}

/// What the CLI prints when a reply was cut off by the output limit.
fn output_limit_failure() -> Value {
    let mut step = api_failure(OUTPUT_ERROR);
    step["emit"]["error"] = "max_output_tokens".into();
    step
}

/// The end of a turn that failed.
fn failed_result() -> Value {
    json!({ "emit": { "type": "result", "subtype": "error_during_execution", "is_error": true,
        "session_id": "$session" } })
}

/// A start with `--session-id` (the first of a session) plays what follows up to the next section.
fn first_start() -> Value {
    json!({ "section": { "argv_contains": ["--session-id"] } })
}

/// A start with `--resume` (the CLI started again) plays what follows.
fn restart() -> Value {
    json!({ "section": { "argv_contains": ["--resume"] } })
}

/// The text of each user line the CLI read.
fn prompts(project: &Project) -> Vec<String> {
    project
        .stdin_log()
        .iter()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["type"] == "user")
        .map(|line| line["message"]["content"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// How many times the window was told that `content` was sent in the user's name.
fn echoes(rig: &Rig, content: &str) -> usize {
    rig.recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST)
        .iter()
        .filter(|echo| echo["content"] == content)
        .count()
}

fn states(rig: &Rig) -> Vec<String> {
    rig.services
        .tasks
        .limiter()
        .snapshot()
        .tasks
        .iter()
        .map(|task| {
            serde_json::to_value(task.state)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// The `API_RECOVERY_STATUS` pushes of a window.
fn statuses(rig: &Rig, window: &str) -> Vec<Value> {
    rig.recorder
        .payloads(window, MessageType::API_RECOVERY_STATUS)
}

async fn wait_for_status(rig: &Rig, what: &str, matches: impl Fn(&Value) -> bool) -> Value {
    rig.recorder
        .wait_for(what, |entry| {
            entry.kind() == MessageType::API_RECOVERY_STATUS.as_str() && matches(&entry.payload())
        })
        .await
        .payload()
}

#[tokio::test]
async fn continues_after_a_dropped_socket_in_the_same_cli_and_keeps_queued_messages_behind_the_retries(
) {
    let rig = rig();
    let steps = vec![
        init(),
        expect_user(),
        api_failure(SOCKET_ERROR),
        failed_result(),
        expect_user(),
        api_failure(SOCKET_ERROR),
        failed_result(),
        expect_user(),
        assistant("done"),
        result("done"),
        expect_user(),
        assistant("queued reply"),
        result("queued reply"),
        sleeping(),
    ];
    let project = rig.project("socket", &steps);
    let session = "sess-socket";

    rig.send_message("w1", &project, session, "original task", json!({}))
        .await;
    let queued = rig
        .send_message("w1", &project, session, "queued task", json!({}))
        .await;
    assert_eq!(queued.payload()["queued"], true);

    let waiting = wait_for_status(&rig, "the first wait", |s| s["phase"] == "waiting").await;
    assert_eq!(waiting["kind"], "network");
    assert_eq!(waiting["attempt"], 1);
    assert_eq!(waiting["maxAttempts"], 8);
    assert!(waiting["retryAt"].as_i64().unwrap() > 0);
    // The retried turn keeps its place: the message behind it waits for the whole cycle.
    assert_eq!(states(&rig), ["running", "queued"]);

    let log = project.wait_for_stdin(4).await;
    assert_eq!(log.len(), 4);
    assert_eq!(
        prompts(&project),
        [
            "original task",
            AUTO_CONTINUE_PROMPT,
            AUTO_CONTINUE_PROMPT,
            "queued task"
        ]
    );
    rig.wait_for_idle_queue().await;
    assert_eq!(project.records().len(), 1, "one CLI served all of it");

    // The windows are told what is sent in the user's name, and nothing is reported as an error.
    let echoes: Vec<Value> = rig
        .recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST)
        .into_iter()
        .filter(|echo| echo["content"] == AUTO_CONTINUE_PROMPT)
        .collect();
    assert_eq!(echoes.len(), 2);
    assert_eq!(echoes[0]["sessionId"], session);
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);

    // The phases of the first retry, then the cycle's end.
    let phases: Vec<String> = statuses(&rig, "w1")
        .iter()
        .map(|s| s["phase"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        phases
            .windows(2)
            .any(|pair| pair == ["waiting", "continuing"]),
        "{phases:?}"
    );
    assert_eq!(phases.last().unwrap(), "idle");

    // The failure itself reached the window exactly as the CLI wrote it.
    let raw = steps[2]["emit"].to_string().replace("$session", session);
    assert!(rig.recorder.cli_events("w1").contains(&raw));
}

#[tokio::test]
async fn a_cli_that_dies_on_a_connection_reset_is_respawned_without_an_error_banner_while_the_retry_is_pending(
) {
    let rig = rig();
    let project = rig.project(
        "reset",
        &[
            init(),
            first_start(),
            expect_user(),
            json!({ "stderr": "Error: read ECONNRESET" }),
            json!({ "exit": 1 }),
            restart(),
            expect_user(),
            assistant("back again"),
            result("back again"),
            sleeping(),
        ],
    );
    let session = "sess-reset";

    rig.send_message("w1", &project, session, "work", json!({}))
        .await;

    wait_for_status(&rig, "the wait", |s| {
        s["phase"] == "waiting" && s["kind"] == "network"
    })
    .await;
    // The death is not reported as a failed turn: the status says what happens next.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.services.tasks.limiter().snapshot().tasks.len(), 1);

    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    assert_eq!(project.records().len(), 2);
    let argv = project.argv(1);
    let resumed = argv.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(argv[resumed + 1], session);
    assert_eq!(prompts(&project), ["work", AUTO_CONTINUE_PROMPT]);
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
}

/// How long the retry of `a_scheduled_retry_survives_the_cli_exiting_after_its_error_result` waits.
///
/// That test is about the exit of the CLI *during* the wait, so the wait has to be longer than the
/// app takes to handle an exit, whatever else the machine is doing. With the 40 ms of [`rig`] it was
/// not: on a busy machine (a parallel build, `wv-test`) the timer fired first, the continue prompt was
/// written to the CLI that was dying, and the exit, handled after it, ended the turn
/// (`API_RECOVERY_STATUS` `continuing`, then `STREAM_END` and a released slot, one start, the prompt
/// never read: 10 of 60 runs failed with `left: 1, right: 2`). The other order is not an artefact of
/// the test: an output-limit failure waits 0 ms, so there the timer can fire before the exit is
/// handled in the real app too, and the app handles that (the two tests on `output_limit_then_exit`
/// further down). The waits of the other kinds are seconds, so this order is the one that happens
/// for them; here it is made certain, and the test checks that it happened.
const RETRY_WAIT: Duration = Duration::from_millis(3000);

#[tokio::test]
async fn a_scheduled_retry_survives_the_cli_exiting_after_its_error_result() {
    let rig = Rig::with_config(ChatConfig {
        recovery_delay_cap: RETRY_WAIT,
        ..ChatConfig::default()
    });
    let project = rig.project(
        "exit-after-result",
        &[
            init(),
            first_start(),
            expect_user(),
            api_failure("API Error:500 internal server error"),
            failed_result(),
            json!({ "exit": 1 }),
            restart(),
            expect_user(),
            assistant("recovered"),
            result("recovered"),
            sleeping(),
        ],
    );
    let session = "sess-exit";

    rig.send_message("w1", &project, session, "work", json!({}))
        .await;

    // The turn failed and the retry is scheduled ...
    wait_for_status(&rig, "the wait", |s| s["phase"] == "waiting").await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    // ... the CLI exits right after its result, and the app has handled that (it no longer has the
    // process) ...
    until_the_cli_is_gone(&rig, session).await;
    // ... all of it inside the wait: the retry has not fired, the turn is still held for it, and
    // nothing was said about the exit.
    let last = statuses(&rig, "w1").pop().expect("a status was pushed");
    assert_eq!(
        last["phase"], "waiting",
        "the exit was handled after the retry fired, so the wait is too short for this machine: {last}"
    );
    assert_eq!(
        project.records().len(),
        1,
        "the CLI was not started again yet"
    );
    assert_eq!(rig.services.tasks.limiter().snapshot().tasks.len(), 1);
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);

    // The retry then fires: the CLI is started again with `--resume`, gets the continue prompt and
    // finishes the turn.
    rig.wait_for_idle_queue().await;
    assert_eq!(project.records().len(), 2);
    let argv = project.argv(1);
    let resumed = argv.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(argv[resumed + 1], session);
    assert_eq!(prompts(&project), ["work", AUTO_CONTINUE_PROMPT]);
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    let results = rig
        .recorder
        .cli_events("w1")
        .iter()
        .filter(|event| event.contains(r#""type":"result""#))
        .count();
    assert_eq!(
        results, 2,
        "the failed turn's result, then the retried turn's"
    );
}

/// An output-limit failure, a CLI that then exits, and the CLI started again that finishes the turn.
///
/// The wait after an output-limit failure is 0 ms, so the retry (the compaction of the first
/// attempt) is written the moment the failed result is handled, whether or not the app has handled
/// the exit of the CLI by then. `reads_the_retry`:
///
/// * true: the first CLI reads the retry and exits without a word, as one that was already leaving
///   would. The prompt was written to it, so the order is certain: the exit is handled after the
///   write, and the prompt is lost with the CLI;
/// * false: it exits right after its result and never reads stdin. The retry is then written to it
///   before the exit is handled, fails to be written, or finds it gone: which of those happens is up
///   to the timing of the machine.
fn output_limit_then_exit(reads_the_retry: bool) -> Vec<Value> {
    if reads_the_retry {
        // The retry, read ...
        output_limit_then(vec![expect_user()])
    } else {
        output_limit_then(Vec::new())
    }
}

/// [`output_limit_then_exit`] with whatever the first CLI does between its failed result and its
/// exit: `between` (nothing, or a read of the retry, or a sleep and a word from a sub-agent). The
/// CLI is gone after that, with no event of the turn after it.
fn output_limit_then(between: Vec<Value>) -> Vec<Value> {
    let compact_boundary = json!({ "emit": { "type": "system", "subtype": "compact_boundary",
        "session_id": "$session" } });
    let mut steps = vec![
        init(),
        first_start(),
        expect_user(), // the user's message
        output_limit_failure(),
        failed_result(),
    ];
    steps.extend(between);
    steps.extend([
        json!({ "exit": 1 }), // ... and the CLI is gone, with no event after it
        restart(),
        expect_user(), // the retry, to the CLI that was started again
        compact_boundary,
        result("compacted"),
        expect_user(), // the reply, resumed in smaller steps
        assistant("finished in smaller steps"),
        result("finished in smaller steps"),
        sleeping(),
    ]);
    steps
}

/// What a turn that went through `output_limit_then_exit` must look like, however the timing fell:
/// the CLI was started twice (the second time with `--resume`), the turn went on once and finished,
/// and nothing was reported as an error.
async fn assert_the_turn_continued_once(rig: &Rig, project: &Project, session: &str) {
    // Started twice, the second time with the session resumed.
    assert_eq!(project.records().len(), 2);
    let argv = project.argv(1);
    let resumed = argv.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(argv[resumed + 1], session);
    // The exit was not reported, and the cycle did not give up.
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    let phases: Vec<String> = statuses(rig, "w1")
        .iter()
        .map(|s| s["phase"].as_str().unwrap().to_owned())
        .collect();
    assert!(!phases.iter().any(|phase| phase == "failed"), "{phases:?}");
    assert_eq!(phases.last().unwrap(), "idle", "{phases:?}");
    // The turn's results are the three the CLIs printed: the failed one, the compaction's and the
    // reply's.
    let results = rig
        .recorder
        .cli_events("w1")
        .iter()
        .filter(|event| event.contains(r#""type":"result""#))
        .count();
    assert_eq!(results, 3);
    assert!(states(rig).is_empty(), "the slot was released at the end");
}

#[tokio::test]
async fn an_output_limit_retry_that_went_to_a_cli_that_then_exited_is_sent_again_to_a_resumed_one()
{
    // The CLI reads the retry and exits. The prompt is lost with it: the app must start the CLI
    // again with `--resume` and send the same prompt once more, and the turn goes on from there.
    // (It used to end: `STREAM_END`, a released slot, one start, and an error banner for the exit.)
    let rig = rig();
    let project = rig.project("output-exit", &output_limit_then_exit(true));
    let session = "sess-output-exit";

    rig.send_message("w1", &project, session, "write the long file", json!({}))
        .await;
    rig.wait_for_idle_queue().await;

    assert_the_turn_continued_once(&rig, &project, session).await;
    // The retry was written to each CLI once, and then the reply was resumed: the compaction twice
    // in all, the second time being the one that had to be sent again.
    assert_eq!(
        prompts(&project),
        [
            "write the long file",
            "/compact",
            "/compact",
            OUTPUT_CONTINUE_PROMPT
        ]
    );
    // The window was told about the retry once, not once for each CLI it was sent to (the chat showed
    // `/compact` twice), and the continuation that followed once.
    assert_eq!(echoes(&rig, "/compact"), 1);
    assert_eq!(echoes(&rig, OUTPUT_CONTINUE_PROMPT), 1);
    // The window was told the retry was waiting again after the exit (and then that it went on).
    let phases: Vec<String> = statuses(&rig, "w1")
        .iter()
        .map(|s| s["phase"].as_str().unwrap().to_owned())
        .collect();
    let again = ["waiting", "compacting", "waiting", "compacting"];
    assert!(
        phases.windows(again.len()).any(|window| window == again),
        "{phases:?}"
    );
}

#[tokio::test]
async fn a_cli_that_exits_right_after_its_output_limit_result_never_ends_the_turn() {
    // The same exit with nothing in between: the CLI never reads stdin. The retry fires at once
    // (0 ms), and the exit is handled before it, after it, or while it is being written; the app
    // used to lose the turn in some of those orders (about one run in three on a machine at rest).
    // Each run takes whichever order the timing gives it, and every one must continue the turn
    // once, with `--resume`.
    for run in 0..12 {
        let rig = rig();
        let project = rig.project("output-exit-now", &output_limit_then_exit(false));
        let session = format!("sess-output-exit-now-{run}");

        rig.send_message("w1", &project, &session, "write the long file", json!({}))
            .await;
        rig.wait_for_idle_queue().await;

        assert_the_turn_continued_once(&rig, &project, &session).await;
        assert_eq!(
            prompts(&project),
            ["write the long file", "/compact", OUTPUT_CONTINUE_PROMPT],
            "run {run}"
        );
        assert_eq!(echoes(&rig, "/compact"), 1, "run {run}");
    }
}

#[tokio::test]
async fn a_sub_agent_that_speaks_after_the_retry_was_sent_does_not_stop_the_resend() {
    // A background sub-agent's output reaches the app between the dispatch of the retry and the
    // CLI's exit, and the CLI never read the retry. The sub-agent's word is no sign that the CLI
    // began on the retry, so the exit still sends it again to a resumed CLI. (It used to clear the
    // prompt in flight: the exit was then an ordinary one and ended the turn with an error banner.)
    let rig = rig();
    let sub_agent = json!({ "emit": { "type": "assistant", "session_id": "$session",
        "parent_tool_use_id": "toolu_background",
        "message": { "role": "assistant", "model": "fake-model",
            "content": [{ "type": "text", "text": "a background agent" }] } } });
    // The sleep keeps the CLI alive while the 0 ms retry is written to it; it never reads it.
    let project = rig.project(
        "sub-agent",
        &output_limit_then(vec![json!({ "sleep_ms": 500 }), sub_agent]),
    );
    let session = "sess-sub-agent";

    rig.send_message("w1", &project, session, "write the long file", json!({}))
        .await;
    rig.wait_for_idle_queue().await;

    assert_the_turn_continued_once(&rig, &project, session).await;
    assert_eq!(
        prompts(&project),
        ["write the long file", "/compact", OUTPUT_CONTINUE_PROMPT]
    );
    assert_eq!(echoes(&rig, "/compact"), 1);
}

/// Every CLI of the cycle reads the retry it is given and exits with `code`, with no event of a turn
/// after it. `MAX_UNREAD_RESENDS` + 1 of them go through it, and the cycle then has no resend left.
fn reads_the_retry_and_exits(code: i64) -> Vec<Value> {
    vec![
        init(),
        first_start(),
        expect_user(), // the user's message
        output_limit_failure(),
        failed_result(),
        expect_user(), // the retry
        json!({ "exit": code }),
        restart(),
        expect_user(), // the retry, sent again to each CLI started with `--resume`
        json!({ "exit": code }),
    ]
}

#[tokio::test]
async fn a_cli_that_exits_after_reading_every_retry_ends_the_cycle_with_a_failure_whatever_its_exit_code(
) {
    // A CLI that takes the retry and goes, again and again: the cycle sends it again
    // `MAX_UNREAD_RESENDS` times and then gives up. With a non-zero code the exit is reported; with
    // a clean exit (0) nothing was reported and nothing ended the cycle, which left the last
    // status ("compacting") standing for ever. Both end with the cycle's failure now.
    for code in [0, 1] {
        let rig = rig();
        let project = rig.project("reads-and-exits", &reads_the_retry_and_exits(code));
        let session = format!("sess-reads-and-exits-{code}");

        rig.send_message("w1", &project, &session, "write the long file", json!({}))
            .await;
        let failure = rig
            .recorder
            .wait_for("the end of the cycle", |entry| {
                entry.kind() == "SERVICE_ERROR"
                    && entry.payload()["error"]
                        .as_str()
                        .is_some_and(|error| error.starts_with("Automatic recovery stopped"))
            })
            .await
            .payload();
        rig.wait_for_idle_queue().await;

        // The first CLI, and one for each of the resends; the retry went to each of them.
        assert_eq!(
            project.records().len(),
            1 + MAX_UNREAD_RESENDS as usize,
            "exit code {code}"
        );
        let mut expected = vec!["write the long file".to_owned()];
        expected.extend(vec!["/compact".to_owned(); 1 + MAX_UNREAD_RESENDS as usize]);
        assert_eq!(prompts(&project), expected, "exit code {code}");
        // The window was told once that the recovery gave up; the status says so; the stream is over
        // and the slot is free.
        let stopped = rig
            .recorder
            .payloads("w1", MessageType::SERVICE_ERROR)
            .iter()
            .filter(|error| error["error"] == failure["error"])
            .count();
        assert_eq!(stopped, 1, "exit code {code}");
        let phases: Vec<String> = statuses(&rig, "w1")
            .iter()
            .map(|s| s["phase"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            phases.last().map(String::as_str),
            Some("failed"),
            "exit code {code}: {phases:?}"
        );
        assert!(
            !rig.services
                .sessions
                .get_session(&session)
                .unwrap()
                .streaming,
            "exit code {code}"
        );
        assert!(states(&rig).is_empty(), "exit code {code}");
        // The exit of a CLI that failed is still reported as it always was; a clean one is not.
        assert_eq!(
            rig.recorder.count("w1", MessageType::SERVICE_ERROR),
            if code == 0 { 1 } else { 2 },
            "exit code {code}"
        );
        // And nothing more is sent.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(project.records().len(), 1 + MAX_UNREAD_RESENDS as usize);
    }
}

// The close handler of a CLI looks at the recovery once: if a retry is waiting, or the retry's
// prompt was lost with this CLI and is scheduled again, the turn is still recovering. The retry's
// 0 ms timer can fire right after that look, before the handler is done, and a second look at the
// exit would then find a prompt in flight and no retry waiting and end the cycle that had just been
// sent again (an error banner, the slot released, the prompt never read). The window is a few
// microseconds wide, so no timing makes a test hit it; the hook of the close handler waits there
// until the timer has fired (`block_in_place` hands the rest of the runtime to other threads while
// it waits).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_exit_is_not_looked_at_a_second_time_when_the_resend_fires_between_the_two_looks() {
    let rig = rig();
    let project = rig.project("two-looks", &output_limit_then_exit(true));
    let session = "sess-two-looks";

    let recorder = Arc::clone(&rig.recorder);
    let first_exit = Arc::new(AtomicBool::new(true));
    let timer_fired_in_the_gap = Arc::new(AtomicBool::new(false));
    let (is_first, fired) = (first_exit, Arc::clone(&timer_fired_in_the_gap));
    rig.services.chat.set_exit_gap_hook(move || {
        // The exit of the first CLI only; the others are not the case.
        if !is_first.swap(false, Ordering::SeqCst) {
            return;
        }
        let compactions = || {
            recorder
                .payloads("w1", MessageType::API_RECOVERY_STATUS)
                .iter()
                .filter(|status| status["phase"] == "compacting")
                .count()
        };
        let before = compactions();
        tokio::task::block_in_place(|| {
            let deadline = Instant::now() + PATIENCE;
            while compactions() == before && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        fired.store(compactions() > before, Ordering::SeqCst);
    });

    rig.send_message("w1", &project, session, "write the long file", json!({}))
        .await;
    rig.wait_for_idle_queue().await;

    assert!(
        timer_fired_in_the_gap.load(Ordering::SeqCst),
        "the hook never saw the timer fire between the two looks: the test did not reach its case"
    );
    assert_eq!(
        rig.recorder.count("w1", MessageType::SERVICE_ERROR),
        0,
        "the second look at the exit reported it and ended the cycle: {:?}",
        rig.recorder.payloads("w1", MessageType::SERVICE_ERROR)
    );
    assert_the_turn_continued_once(&rig, &project, session).await;
    assert_eq!(
        prompts(&project),
        [
            "write the long file",
            "/compact",
            "/compact",
            OUTPUT_CONTINUE_PROMPT
        ]
    );
    assert_eq!(echoes(&rig, "/compact"), 1);
}

#[tokio::test]
async fn a_restart_the_app_makes_for_new_limits_neither_spends_a_resend_nor_sends_the_prompt_twice()
{
    // The `continue` of the retry is dispatched, and the CLI is ended by the app itself to be started
    // again with the limits the failure taught (`ensure` restarts it before it writes). That exit is
    // the app's own: the close handler must leave the prompt to the one who restarts. Were it to
    // schedule the prompt in flight again, the retry would show as waiting a second time (and use
    // one of the cycle's resends; three, and the turn would end with an error).
    let rig = rig();
    let claude_dir = rig.home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join("settings.json"),
        r#"{ "env": { "ANTHROPIC_BASE_URL": "https://gateway.example" } }"#,
    )
    .unwrap();
    let text = "API Error:400 This model's maximum context length is 126000 tokens. Your prompt contains at least 101011 input tokens.";
    let gateway_init = json!({ "emit": { "type": "system", "subtype": "init",
        "session_id": "$session", "permissionMode": "$argv.--permission-mode",
        "model": "gateway-model" } });
    let project = rig.project(
        "restart-in-retry",
        &[
            gateway_init,
            first_start(),
            expect_user(),
            api_failure(text),
            failed_result(),
            sleeping(),
            restart(),
            expect_user(),
            assistant("fits now"),
            result("fits now"),
            sleeping(),
        ],
    );
    let session = "sess-restart-in-retry";

    rig.send_message(
        "w1",
        &project,
        session,
        "work",
        json!({ "model": "gateway-model" }),
    )
    .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;

    // Restarted once, for the new limits, with the session resumed.
    assert_eq!(project.records().len(), 2);
    let argv = project.argv(1);
    let resumed = argv.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(argv[resumed + 1], session);
    // The prompt was sent once, and shown once.
    assert_eq!(prompts(&project), ["work", "continue"]);
    assert_eq!(echoes(&rig, "continue"), 1);
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    // And the retry was waiting once: no second wait after the prompt went out.
    let phases: Vec<String> = statuses(&rig, "w1")
        .iter()
        .map(|s| s["phase"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(phases, ["idle", "waiting", "continuing", "idle"]);
}

/// Wait until the app has handled the exit of the session's CLI (it keeps no process for it).
async fn until_the_cli_is_gone(rig: &Rig, session: &str) {
    for _ in 0..(PATIENCE.as_millis() / 5) {
        if rig.services.sessions.get_process(session).is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the CLI of {session} never went");
}

#[tokio::test]
async fn stop_during_retry_backoff_clears_the_timer_and_releases_the_task_without_sending_continue()
{
    // The default wait of a server error is five seconds: the Stop comes well before it.
    let rig = Rig::new();
    let project = rig.project(
        "stop",
        &[
            init(),
            expect_user(),
            api_failure("API Error:500 internal server error"),
            failed_result(),
            expect_user(),
            assistant("never asked"),
            result("never asked"),
            sleeping(),
        ],
    );
    let session = "sess-stop";
    rig.send_message("w1", &project, session, "work", json!({}))
        .await;
    wait_for_status(&rig, "the wait", |s| s["phase"] == "waiting").await;
    assert_eq!(states(&rig), ["running"]);

    rig.request(
        "w1",
        MessageType::STOP_SESSION,
        json!({ "sessionId": session }),
    )
    .await;

    // The slot is free at once, the window knows the stream is over, and the status is back to idle.
    assert!(states(&rig).is_empty());
    assert!(rig.recorder.count("w1", MessageType::STREAM_END) >= 1);
    assert_eq!(statuses(&rig, "w1").last().unwrap()["phase"], "idle");
    assert!(
        !rig.services
            .sessions
            .get_session(session)
            .unwrap()
            .streaming
    );

    // Nothing is sent when the wait would have ended.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(60)).await;
    for _ in 0..32 {
        tokio::task::yield_now().await;
    }
    tokio::time::resume();
    assert_eq!(prompts(&project), ["work"]);
    assert_eq!(project.records().len(), 1);
}

#[tokio::test]
async fn learns_a_gateway_context_limit_restarts_with_resume_and_a_fitting_output_budget_and_forwards_the_original_error_unchanged(
) {
    let rig = rig();
    // A gateway: the limits it states are the ones that count.
    let claude_dir = rig.home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join("settings.json"),
        r#"{ "env": { "ANTHROPIC_BASE_URL": "https://gateway.example" } }"#,
    )
    .unwrap();
    let text = "API Error:400 This model's maximum context length is 126000 tokens. Your prompt contains at least 101011 input tokens.";
    let failure = api_failure(text);
    // The CLI names the model it runs; the budget follows it.
    let gateway_init = json!({ "emit": { "type": "system", "subtype": "init",
        "session_id": "$session", "permissionMode": "$argv.--permission-mode",
        "model": "gateway-model" } });
    let project = rig.project(
        "learn",
        &[
            gateway_init,
            first_start(),
            expect_user(),
            failure.clone(),
            failed_result(),
            sleeping(),
            restart(),
            expect_user(),
            assistant("fits now"),
            result("fits now"),
            sleeping(),
        ],
    );
    let session = "sess-learn";

    rig.send_message(
        "w1",
        &project,
        session,
        "work",
        json!({ "model": "gateway-model" }),
    )
    .await;

    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;
    // The second CLI was started again for the new limits, with the session resumed ...
    assert_eq!(project.records().len(), 2);
    let argv = project.argv(1);
    let resumed = argv.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(argv[resumed + 1], session);
    let model = argv.iter().position(|a| a == "--model").unwrap();
    assert_eq!(argv[model + 1], "gateway-model");
    // ... and an output budget that fits the window with the prompt that is already in it
    // (101011 + 12600 < 126000).
    assert_eq!(
        project.env(1, "CLAUDE_CODE_MAX_OUTPUT_TOKENS").as_deref(),
        Some("12600")
    );
    assert_eq!(
        project.env(1, "CLAUDE_CODE_AUTO_COMPACT_WINDOW").as_deref(),
        Some("126000")
    );
    assert_eq!(prompts(&project), ["work", "continue"]);
    // The error the CLI printed reached the window as it was.
    let raw = failure["emit"].to_string().replace("$session", session);
    assert!(rig.recorder.cli_events("w1").contains(&raw));
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
    assert_eq!(rig.services.tasks.limiter().snapshot().tasks.len(), 0);
}

#[tokio::test]
async fn reports_exhausted_retries_with_a_structured_code_releases_the_task_and_keeps_the_conversation(
) {
    let rig = rig();
    let mut steps = vec![init(), expect_user()];
    for _ in 0..8 {
        steps.extend([api_failure(SOCKET_ERROR), failed_result(), expect_user()]);
    }
    steps.extend([api_failure(SOCKET_ERROR), failed_result(), sleeping()]);
    let project = rig.project("exhausted", &steps);

    rig.send_message("w1", &project, "sess-exhausted", "work", json!({}))
        .await;

    let error = rig
        .recorder
        .wait_for("the report of the end of the retries", |e| {
            e.kind() == "SERVICE_ERROR"
        })
        .await
        .payload();
    assert_eq!(error["errorCode"], "API_RECOVERY_STOPPED");
    assert_eq!(error["kind"], "network");
    assert!(error["error"]
        .as_str()
        .unwrap()
        .starts_with("Automatic retry stopped after 8 attempts"));
    rig.wait_for_idle_queue().await;
    assert_eq!(prompts(&project).len(), 9);
    let last = statuses(&rig, "w1").pop().unwrap();
    assert_eq!(
        (last["phase"].as_str(), last["kind"].as_str()),
        (Some("failed"), Some("network"))
    );
    assert!(
        !rig.services
            .sessions
            .get_session("sess-exhausted")
            .unwrap()
            .streaming
    );
    // Nothing more is sent.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(prompts(&project).len(), 9);
    assert_eq!(project.records().len(), 1);
}

#[tokio::test]
async fn a_context_failure_is_resumed_once_then_compacted_and_continued_only_after_the_compact_boundary(
) {
    let rig = rig();
    let compact_boundary = json!({ "emit": { "type": "system", "subtype": "compact_boundary",
        "session_id": "$session" } });
    let project = rig.project(
        "context",
        &[
            init(),
            expect_user(),
            api_failure(CONTEXT_ERROR),
            failed_result(),
            expect_user(), // continue
            api_failure(CONTEXT_ERROR),
            failed_result(),
            expect_user(), // /compact
            compact_boundary,
            result("compacted"),
            expect_user(), // continue, after the boundary
            assistant("finished"),
            result("finished"),
            expect_user(), // the message that waited its turn
            assistant("queued reply"),
            result("queued reply"),
            sleeping(),
        ],
    );
    let session = "sess-context";

    rig.send_message("w1", &project, session, "original task", json!({}))
        .await;
    rig.send_message("w1", &project, session, "queued next task", json!({}))
        .await;

    project.wait_for_stdin(5).await;
    rig.wait_for_idle_queue().await;
    assert_eq!(
        prompts(&project),
        [
            "original task",
            "continue",
            "/compact",
            "continue",
            "queued next task"
        ]
    );
    assert_eq!(project.records().len(), 1);
    let compacting = statuses(&rig, "w1")
        .into_iter()
        .any(|status| status["phase"] == "compacting");
    assert!(compacting, "the window is told the compaction started");
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
}

#[tokio::test]
async fn a_message_that_would_fill_the_window_is_sent_after_a_compaction_the_window_is_told_about()
{
    let rig = rig();
    let claude_dir = rig.home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join("settings.json"),
        r#"{ "env": { "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "126000" } }"#,
    )
    .unwrap();
    // The first turn leaves the conversation at 85000 tokens, close to where compaction starts
    // (94500 of 126000); the next message does not fit on top of that.
    let heavy = json!({ "emit": { "type": "assistant", "session_id": "$session",
        "message": { "role": "assistant", "model": "fake-model",
            "content": [{ "type": "text", "text": "warm" }],
            "usage": { "input_tokens": 85000, "output_tokens": 3 } } } });
    let compact_boundary = json!({ "emit": { "type": "system", "subtype": "compact_boundary",
        "session_id": "$session" } });
    let project = rig.project(
        "preflight",
        &[
            init(),
            expect_user(),
            heavy,
            result("warm"),
            expect_user(), // /compact, in place of the message
            compact_boundary,
            result("compacted"),
            expect_user(), // the message, after the compaction
            assistant("done"),
            result("done"),
            sleeping(),
        ],
    );
    let session = "sess-preflight";
    rig.send_message("w1", &project, session, "warm up", json!({}))
        .await;
    rig.recorder.wait_for_cli_event("w1", "result").await;
    rig.wait_for_idle_queue().await;

    let big = "b".repeat(10_000);
    rig.send_message("w1", &project, session, &big, json!({}))
        .await;

    project.wait_for_stdin(3).await;
    rig.wait_for_idle_queue().await;
    assert_eq!(prompts(&project), ["warm up", "/compact", big.as_str()]);
    // The window sees the message it sent, and the compaction that was sent in its place.
    let echoes: Vec<String> = rig
        .recorder
        .payloads("w1", MessageType::USER_MESSAGE_BROADCAST)
        .iter()
        .map(|echo| echo["content"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(echoes, ["warm up", big.as_str(), "/compact"]);
    let phases: Vec<String> = statuses(&rig, "w1")
        .iter()
        .map(|s| s["phase"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        phases.iter().any(|phase| phase == "compacting"),
        "{phases:?}"
    );
    assert_eq!(rig.recorder.count("w1", MessageType::SERVICE_ERROR), 0);
}

#[tokio::test]
async fn a_message_larger_than_the_whole_window_is_refused_before_it_is_written() {
    let rig = rig();
    let claude_dir = rig.home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(
        claude_dir.join("settings.json"),
        r#"{ "env": { "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "10000", "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "1000" } }"#,
    )
    .unwrap();
    let project = rig.project(
        "too-big",
        &[init(), expect_user(), assistant("no"), sleeping()],
    );

    rig.send_message("w1", &project, "sess-big", &"x".repeat(20_000), json!({}))
        .await;

    let error = rig
        .recorder
        .wait_for("the refusal", |e| e.kind() == "SERVICE_ERROR")
        .await
        .payload();
    assert_eq!(
        error["error"],
        "This message may exceed the model context budget on its own. Shorten it or attach files by path."
    );
    rig.wait_for_idle_queue().await;
    assert!(rig.recorder.count("w1", MessageType::STREAM_END) >= 1);
    assert!(prompts(&project).is_empty(), "nothing reached the CLI");
}

#[tokio::test]
async fn steering_is_refused_while_a_retry_is_pending_and_the_message_stays_queued() {
    // A server error waits five seconds, long enough to look while the retry is pending.
    let rig = Rig::new();
    let project = rig.project(
        "steering",
        &[
            init(),
            expect_user(),
            api_failure("API Error:500 internal server error"),
            failed_result(),
            sleeping(),
        ],
    );
    let session = "sess-steer";
    rig.send_message("w1", &project, session, "work", json!({}))
        .await;
    wait_for_status(&rig, "the wait", |s| s["phase"] == "waiting").await;

    assert_eq!(
        rig.services
            .chat
            .validate_steering_message(session, "and then this"),
        Err(
            "Steering is unavailable during commands or API recovery. The message remains queued."
                .to_owned()
        )
    );
    rig.request(
        "w1",
        MessageType::STOP_SESSION,
        json!({ "sessionId": session }),
    )
    .await;
}
