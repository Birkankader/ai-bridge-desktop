//! The start-up check (on, off, no feed, a check that fails) and the progress throttle. The
//! message shapes and the install order are covered with the handlers (`handlers/app_update.rs`).

use super::*;
use crate::host::{HostError, UpdateCheck, UpdateInfo};
use crate::testing::{HostCall, TestRig, UpdaterScript};
use serde_json::json;

fn newer() -> UpdateInfo {
    UpdateInfo {
        version: "0.14.0".into(),
        current_version: "0.0.0-test".into(),
        notes: None,
        date: None,
    }
}

fn feed(check: Result<UpdateCheck, HostError>) -> UpdaterScript {
    UpdaterScript {
        check,
        ..UpdaterScript::default()
    }
}

fn announcements(rig: &TestRig) -> usize {
    rig.sink
        .broadcasts()
        .iter()
        .filter(|e| e.kind == MessageType::UPDATE_AVAILABLE.as_str())
        .count()
}

/// What the windows were pushed, by kind, in order.
fn pushed(rig: &TestRig) -> Vec<String> {
    rig.sink.broadcasts().into_iter().map(|e| e.kind).collect()
}

/// Run the one start-up check now (no 15 s wait) and wait for it.
async fn startup_check(rig: &TestRig) {
    rig.services
        .app_updates
        .spawn_startup_check(Duration::ZERO)
        .await
        .expect("the check task did not panic");
}

#[test]
fn the_start_up_check_waits_about_fifteen_seconds() {
    assert_eq!(STARTUP_CHECK_DELAY, Duration::from_secs(15));
}

#[tokio::test]
async fn with_the_setting_on_and_a_feed_the_start_up_check_announces_an_update() {
    let rig = TestRig::new();
    rig.host
        .set_updater(feed(Ok(UpdateCheck::Available(newer()))));
    // The default is on: the settings file does not even exist yet.
    startup_check(&rig).await;

    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
    assert_eq!(rig.services.app_updates.announced(), Some(newer()));
    // The offer goes first, so that no window calls the app up to date in between.
    assert_eq!(pushed(&rig), ["UPDATE_AVAILABLE", "UPDATE_CHECKED"]);
}

#[tokio::test]
async fn the_channel_is_stable_unless_the_setting_says_beta() {
    let rig = TestRig::new();
    rig.host.set_updater(feed(Ok(UpdateCheck::UpToDate)));
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);

    // Anything but `beta`, hand-written in the file, is the public feed.
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    std::fs::write(
        rig.paths.settings_file(),
        "export default { updateChannel: \"nightly\" };\n",
    )
    .unwrap();
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(
        rig.host.calls(),
        vec![HostCall::CheckUpdate, HostCall::CheckUpdate]
    );

    std::fs::write(
        rig.paths.settings_file(),
        "export default { updateChannel: \"beta\" };\n",
    )
    .unwrap();
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(rig.host.calls().last(), Some(&HostCall::CheckBetaUpdate));
}

#[tokio::test]
async fn a_saved_channel_withdraws_what_the_old_one_offered_and_asks_the_new_one() {
    let rig = TestRig::new();
    rig.host
        .set_updater(feed(Ok(UpdateCheck::Available(newer()))));
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(announcements(&rig), 1);

    // The new channel has nothing newer: nothing stays on offer that could still be installed.
    rig.host.set_updater(feed(Ok(UpdateCheck::UpToDate)));
    rig.services.app_updates.channel_changed().await.unwrap();

    let withdrawn = rig
        .sink
        .broadcasts()
        .iter()
        .filter(|e| e.kind == MessageType::UPDATE_WITHDRAWN.as_str())
        .count();
    assert_eq!(withdrawn, 1);
    assert_eq!(rig.services.app_updates.announced(), None);
    assert_eq!(
        crate::app_update::start_install(&rig.services, false),
        InstallStart::NothingToInstall
    );
}

#[tokio::test]
async fn a_failed_check_after_a_change_of_channel_costs_nothing() {
    let rig = TestRig::new();
    rig.host
        .set_updater(feed(Err(HostError::Failed("the feed answered 404".into()))));
    rig.services.app_updates.channel_changed().await.unwrap();

    assert_eq!(rig.services.app_updates.announced(), None);
    assert_eq!(announcements(&rig), 0);
    // Nothing was on offer, so nothing is withdrawn either.
    assert!(rig
        .sink
        .broadcasts()
        .iter()
        .all(|e| e.kind != MessageType::UPDATE_WITHDRAWN.as_str()));
}

#[test]
fn the_beta_channel_offers_the_newer_feed_and_survives_a_broken_one() {
    let pick = |beta: Result<Option<&'static str>, &'static str>,
                stable: Result<Option<&'static str>, &'static str>| {
        newest_of_channels(beta, stable, |version| version)
    };
    // The newer of the two, whichever feed it is on.
    assert_eq!(
        pick(Ok(Some("0.21.0")), Ok(Some("0.20.1"))),
        Ok(Some("0.21.0"))
    );
    assert_eq!(
        pick(Ok(Some("0.21.0")), Ok(Some("0.22.0"))),
        Ok(Some("0.22.0"))
    );
    assert_eq!(pick(Ok(Some("0.21.0")), Ok(None)), Ok(Some("0.21.0")));
    assert_eq!(pick(Ok(None), Ok(Some("0.20.1"))), Ok(Some("0.20.1")));
    assert_eq!(pick(Ok(None), Ok(None)), Ok(None));
    // No beta feed at all (a 404, a timeout, bad JSON): the stable answer stands.
    assert_eq!(pick(Err("404"), Ok(Some("0.20.1"))), Ok(Some("0.20.1")));
    assert_eq!(pick(Err("404"), Ok(None)), Ok(None));
    assert_eq!(pick(Ok(Some("0.21.0")), Err("timeout")), Ok(Some("0.21.0")));
    // Only both failing is a failed check, and it is the stable feed's reason.
    assert_eq!(pick(Err("404"), Err("timeout")), Err("timeout"));
}

#[tokio::test]
async fn an_up_to_date_start_up_check_offers_nothing_and_says_that_it_was_made() {
    let rig = TestRig::new();
    rig.host.set_updater(feed(Ok(UpdateCheck::UpToDate)));
    assert_eq!(rig.services.app_updates.last_check(), None);
    let before = crate::time::now_millis();
    startup_check(&rig).await;

    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
    assert_eq!(pushed(&rig), ["UPDATE_CHECKED"]);
    let last = rig.services.app_updates.last_check().expect("a check");
    assert!((before..=crate::time::now_millis()).contains(&last.at));
    assert_eq!(last.error, None);
}

#[tokio::test]
async fn with_the_setting_off_the_start_up_check_does_not_even_ask_the_feed() {
    let rig = TestRig::new();
    rig.host
        .set_updater(feed(Ok(UpdateCheck::Available(newer()))));
    assert!(rig
        .services
        .settings
        .save_setting_to_file(CHECK_ON_START_KEY, &json!(false))
        .await
        .is_ok());
    startup_check(&rig).await;

    assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
    assert!(pushed(&rig).is_empty());
    assert_eq!(rig.services.app_updates.last_check(), None);
}

#[tokio::test]
async fn a_non_boolean_in_the_file_does_not_switch_the_check_off() {
    let rig = TestRig::new();
    rig.host.set_updater(feed(Ok(UpdateCheck::UpToDate)));
    std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
    std::fs::write(
        rig.paths.settings_file(),
        "export default { checkForUpdatesOnStart: \"no\" };\n",
    )
    .unwrap();
    startup_check(&rig).await;

    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
}

#[tokio::test]
async fn without_a_feed_the_start_up_check_does_nothing() {
    let rig = TestRig::new();
    startup_check(&rig).await;

    assert!(rig.host.calls().is_empty(), "{:?}", rig.host.calls());
    assert!(pushed(&rig).is_empty());
}

#[tokio::test]
async fn a_failing_start_up_check_interrupts_nobody_and_keeps_why_for_settings() {
    let rig = TestRig::new();
    rig.host.set_updater(feed(Err(HostError::Failed(
        "the update server did not answer".into(),
    ))));
    startup_check(&rig).await;

    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
    // Not an announcement and not an error message: only the line Settings shows.
    let sent = rig.sink.broadcasts();
    assert_eq!(pushed(&rig), ["UPDATE_CHECKED"]);
    let payload = sent[0].payload.as_ref().expect("a payload");
    assert_eq!(payload["checkError"], "the update server did not answer");
    assert!(payload["checkedAt"].is_i64());
    assert_eq!(rig.services.app_updates.announced(), None);
}

#[tokio::test]
async fn services_start_arms_the_start_up_check_with_the_real_delay() {
    // `start` must not check at once: the 15 s wait is what keeps it off the first window.
    let rig = TestRig::new();
    rig.host
        .set_updater(feed(Ok(UpdateCheck::Available(newer()))));
    rig.services.start().await;
    tokio::task::yield_now().await;

    assert!(rig.host.calls().is_empty());
}

#[tokio::test]
async fn a_check_during_an_install_is_refused() {
    let rig = TestRig::new();
    rig.host
        .set_updater(feed(Ok(UpdateCheck::Available(newer()))));
    rig.services.app_updates.check().await.unwrap();
    // An installer that never comes back leaves the install running.
    assert_eq!(
        start_install(&rig.services, false),
        InstallStart::Started,
        "the install begins"
    );
    assert_eq!(
        rig.services.app_updates.check().await,
        Err("An update is being installed.".to_owned())
    );
}

// --- the progress throttle -------------------------------------------------------------------

fn at(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

fn figure(downloaded: u64, total: Option<u64>) -> DownloadProgress {
    DownloadProgress { downloaded, total }
}

#[test]
fn the_throttle_lets_one_figure_through_per_interval() {
    let base = Instant::now();
    let mut throttle = Throttle::default();
    assert!(throttle.admit(at(base, 0), figure(1, Some(1000))));
    assert!(!throttle.admit(at(base, 30), figure(2, Some(1000))));
    assert!(!throttle.admit(at(base, 99), figure(3, Some(1000))));
    assert!(throttle.admit(at(base, 100), figure(4, Some(1000))));
    assert!(!throttle.admit(at(base, 150), figure(5, Some(1000))));
}

#[test]
fn the_throttle_always_lets_the_last_figure_through() {
    let base = Instant::now();
    let mut throttle = Throttle::default();
    assert!(throttle.admit(at(base, 0), figure(1, Some(1000))));
    assert!(throttle.admit(at(base, 1), figure(1000, Some(1000))));
}

#[test]
fn a_download_of_unknown_size_is_still_throttled() {
    let base = Instant::now();
    let mut throttle = Throttle::default();
    assert!(throttle.admit(at(base, 0), figure(1, None)));
    assert!(!throttle.admit(at(base, 10), figure(2, None)));
    assert!(throttle.admit(at(base, 120), figure(3, None)));
}

#[test]
fn progress_fields_leave_the_total_out_when_it_is_not_known() {
    assert_eq!(
        serde_json::Value::Object(progress_fields(figure(5, None))),
        json!({ "downloaded": 5 })
    );
    assert_eq!(
        serde_json::Value::Object(progress_fields(figure(5, Some(9)))),
        json!({ "downloaded": 5, "total": 9 })
    );
}

// --- the installing gate, the busy reasons and the background tasks -------------------------------

use crate::tasks::limiter::{TurnRequest, Work, WorkError};
use crate::testing::envelope;

/// The ACK of one request to the window "main".
async fn ack_of(rig: &TestRig, kind: &str, payload: Value) -> Value {
    rig.router()
        .handle("main", envelope(kind, Some("r1"), payload))
        .await;
    rig.sink
        .sent_to("main")
        .into_iter()
        .rev()
        .find(|e| e.kind == "ACK")
        .expect("an ACK")
        .payload
        .expect("a payload")
}

/// The pushes of one type, in order.
fn pushes(rig: &TestRig, kind: MessageType) -> Vec<Value> {
    rig.sink
        .broadcasts()
        .into_iter()
        .filter(|e| e.kind == kind.as_str())
        .map(|e| e.payload.unwrap_or_default())
        .collect()
}

/// Wait until the background install has stopped (a `busy` or `failed` push).
async fn until_stopped(rig: &TestRig) {
    for _ in 0..300 {
        let stopped = pushes(rig, MessageType::UPDATE_PROGRESS)
            .iter()
            .any(|p| p["phase"] == "busy" || p["phase"] == "failed");
        if stopped {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the install did not stop");
}

/// Wait until the background install has called the installer.
async fn until_installer_called(rig: &TestRig) {
    for _ in 0..300 {
        if rig.host.calls().contains(&HostCall::InstallUpdate) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the installer was not called");
}

/// A background command the CLI of `session` started and has not finished.
fn start_background_task(rig: &TestRig, session: &str, tool_use_id: &str) {
    rig.services.workflows.handle_event(
        session,
        &json!({
            "type": "system", "subtype": "task_started", "tool_use_id": tool_use_id,
            "task_id": tool_use_id, "task_type": "local_bash", "description": "npm run dev"
        }),
    );
}

fn finish_background_task(rig: &TestRig, session: &str, tool_use_id: &str, status: &str) {
    rig.services.workflows.handle_event(
        session,
        &json!({
            "type": "system", "subtype": "task_notification", "tool_use_id": tool_use_id,
            "task_id": tool_use_id, "status": status
        }),
    );
}

fn available() -> UpdaterScript {
    feed(Ok(UpdateCheck::Available(newer())))
}

/// A rig with an update on offer.
async fn rig_with_update(script: UpdaterScript) -> TestRig {
    let rig = TestRig::new();
    rig.host.set_updater(script);
    rig.services.app_updates.check().await.unwrap();
    rig
}

fn stream_a_reply(rig: &TestRig, session: &str) {
    rig.services.sessions.get_or_create_session(session, None);
    rig.services.sessions.set_streaming(session, true);
}

#[tokio::test]
async fn running_background_tasks_make_it_busy_until_the_user_gives_them_up() {
    let rig = TestRig::new();
    assert_eq!(busy_reason(&rig.services, false), None);

    start_background_task(&rig, "s1", "toolu_1");
    start_background_task(&rig, "s2", "toolu_2");
    assert_eq!(
        busy_reason(&rig.services, false),
        Some(BusyReason::BackgroundTasks(2)),
        "the tasks of every session count"
    );
    // "Install anyway".
    assert_eq!(busy_reason(&rig.services, true), None);
    // They never made `is_busy` true: a dev server can run for ever.
    assert!(!is_busy(&rig.services));

    // A task that ended, however it ended, is not running.
    finish_background_task(&rig, "s1", "toolu_1", "completed");
    finish_background_task(&rig, "s2", "toolu_2", "stopped");
    assert_eq!(busy_reason(&rig.services, false), None);
}

#[tokio::test]
async fn the_closing_of_a_cli_takes_its_background_tasks_out_of_the_count() {
    let rig = TestRig::new();
    start_background_task(&rig, "s1", "toolu_1");
    assert_eq!(
        busy_reason(&rig.services, false),
        Some(BusyReason::BackgroundTasks(1))
    );
    rig.services.workflows.stop_session("s1");
    assert_eq!(busy_reason(&rig.services, false), None);
}

#[tokio::test]
async fn no_allowance_covers_a_reply_or_the_other_reasons_and_a_reply_is_named_first() {
    let rig = TestRig::new();
    start_background_task(&rig, "s1", "toolu_1");
    stream_a_reply(&rig, "s1");
    for allow in [false, true] {
        assert_eq!(
            busy_reason(&rig.services, allow),
            Some(BusyReason::Reply),
            "allow = {allow}"
        );
    }
    assert!(is_busy(&rig.services));
}

#[test]
fn the_reasons_have_their_wire_names_and_only_background_tasks_have_a_count() {
    let wire = |reason: BusyReason| {
        let mut fields = Map::new();
        reason.put_into(&mut fields);
        Value::Object(fields)
    };
    assert_eq!(wire(BusyReason::Reply), json!({ "reason": "reply" }));
    assert_eq!(
        wire(BusyReason::CliUpdate),
        json!({ "reason": "cliUpdate" })
    );
    assert_eq!(
        wire(BusyReason::HarnessInstall),
        json!({ "reason": "harnessInstall" })
    );
    assert_eq!(
        wire(BusyReason::McpSignIn),
        json!({ "reason": "mcpSignIn" })
    );
    assert_eq!(wire(BusyReason::Rewind), json!({ "reason": "rewind" }));
    assert_eq!(
        wire(BusyReason::McpConfig),
        json!({ "reason": "mcpConfig" })
    );
    assert_eq!(
        wire(BusyReason::BackgroundTasks(3)),
        json!({ "reason": "backgroundTasks", "count": 3 })
    );
}

#[tokio::test]
async fn install_update_answers_busy_with_a_reason_and_a_count_and_downloads_nothing() {
    let rig = rig_with_update(available()).await;
    start_background_task(&rig, "s1", "toolu_1");

    let ack = ack_of(&rig, "INSTALL_UPDATE", json!({})).await;
    assert_eq!(
        ack,
        json!({
            "requestId": "r1", "status": "busy", "reason": "backgroundTasks", "count": 1
        })
    );
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
    assert!(!rig.services.install_gate.is_up());
    // The same answer for every other value of the flag that is not `true`.
    for flag in [json!(false), json!("true"), json!(1), Value::Null] {
        let ack = ack_of(
            &rig,
            "INSTALL_UPDATE",
            json!({ "allowBackgroundTasks": flag }),
        )
        .await;
        assert_eq!(ack["status"], "busy");
    }

    stream_a_reply(&rig, "s1");
    let ack = ack_of(&rig, "INSTALL_UPDATE", json!({})).await;
    assert_eq!(
        ack,
        json!({ "requestId": "r1", "status": "busy", "reason": "reply" })
    );
}

#[tokio::test]
async fn install_anyway_goes_ahead_over_background_tasks_and_ends_the_clis() {
    let rig = rig_with_update(available()).await;
    start_background_task(&rig, "s1", "toolu_1");

    let ack = ack_of(
        &rig,
        "INSTALL_UPDATE",
        json!({ "allowBackgroundTasks": true }),
    )
    .await;
    assert_eq!(ack, json!({ "requestId": "r1", "status": "ok" }));
    until_installer_called(&rig).await;
    assert_eq!(
        rig.host.calls(),
        vec![
            HostCall::CheckUpdate,
            HostCall::DownloadUpdate,
            HostCall::SaveWindowState,
            HostCall::InstallUpdate
        ]
    );
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "installing" })]
    );
}

#[tokio::test]
async fn install_anyway_never_goes_over_a_reply() {
    let rig = rig_with_update(available()).await;
    start_background_task(&rig, "s1", "toolu_1");
    stream_a_reply(&rig, "s2");

    let ack = ack_of(
        &rig,
        "INSTALL_UPDATE",
        json!({ "allowBackgroundTasks": true }),
    )
    .await;
    assert_eq!(
        ack,
        json!({ "requestId": "r1", "status": "busy", "reason": "reply" })
    );
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
}

/// The gate goes up before the last look for running work, so that nothing can start between the
/// look and the installer. And it is up when the windows are written down and the installer starts.
#[tokio::test]
async fn the_gate_goes_up_before_the_last_look_and_is_up_for_the_save_and_the_installer() {
    let rig = TestRig::new();
    let seen = Arc::new(Mutex::new(Vec::<(HostCall, bool)>::new()));
    let (gate, log) = (rig.services.install_gate.clone(), Arc::clone(&seen));
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        on_call: Some(Arc::new(move |call| {
            log.lock().unwrap().push((call.clone(), gate.is_up()));
        })),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    for _ in 0..300 {
        if seen.lock().unwrap().len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // Down while it downloads (the app is untouched), up for the save and the installer.
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (HostCall::DownloadUpdate, false),
            (HostCall::SaveWindowState, true),
            (HostCall::InstallUpdate, true)
        ]
    );
    // The look for work was made with the gate already up.
    assert_eq!(
        *rig.services.app_updates.gate_at_final_check.lock().unwrap(),
        vec![true]
    );
    // A host whose installer returns (the real one ends the process) leaves the gate up.
    assert!(rig.services.install_gate.is_up());
}

#[tokio::test]
async fn work_that_starts_during_the_download_stops_the_install_and_lowers_the_gate() {
    let rig = TestRig::new();
    let services = Arc::clone(&rig.services);
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        on_call: Some(Arc::new(move |call| {
            if *call == HostCall::DownloadUpdate {
                services.sessions.get_or_create_session("s1", None);
                services.sessions.set_streaming("s1", true);
            }
        })),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "busy", "reason": "reply" })]
    );
    // The install does not go ahead: work may start again, and nothing was ended or saved.
    assert!(!rig.services.install_gate.is_up());
    let calls = rig.host.calls();
    assert!(!calls.contains(&HostCall::SaveWindowState), "{calls:?}");
    assert!(!calls.contains(&HostCall::InstallUpdate), "{calls:?}");
    assert_eq!(
        *rig.services.app_updates.gate_at_final_check.lock().unwrap(),
        vec![true]
    );
}

#[tokio::test]
async fn background_tasks_that_start_during_the_download_are_named_with_their_count_and_can_be_given_up(
) {
    let rig = TestRig::new();
    let services = Arc::clone(&rig.services);
    let downloads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&downloads);
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        on_call: Some(Arc::new(move |call| {
            // Only the first download sees the tasks start.
            if *call == HostCall::DownloadUpdate
                && counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0
            {
                services.workflows.handle_event(
                    "s1",
                    &json!({ "type": "system", "subtype": "task_started",
                        "tool_use_id": "toolu_1", "task_id": "t1", "task_type": "local_bash" }),
                );
            }
        })),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "busy", "reason": "backgroundTasks", "count": 1 })]
    );
    assert!(!rig.services.install_gate.is_up());

    // "Install anyway" from the banner.
    let ack = ack_of(
        &rig,
        "INSTALL_UPDATE",
        json!({ "allowBackgroundTasks": true }),
    )
    .await;
    assert_eq!(ack["status"], "ok");
    until_installer_called(&rig).await;
}

#[tokio::test]
async fn an_installer_that_cannot_start_lowers_the_gate_again() {
    let rig = TestRig::new();
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        install: Err(HostError::Failed("the installer was blocked".into())),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS)
            .last()
            .map(|p| p["phase"].clone()),
        Some(json!("failed"))
    );
    assert!(!rig.services.install_gate.is_up());
}

// --- what the gate refuses ------------------------------------------------------------------------

fn refusal() -> Value {
    json!({
        "requestId": "r1", "status": "error",
        "error": "An update is being installed.", "reason": "updateInstalling"
    })
}

#[tokio::test]
async fn send_message_is_refused_while_the_gate_is_up_and_changes_nothing() {
    let rig = TestRig::new();
    let project = rig.project_dir("proj");
    rig.services.connections.add("main");
    rig.services.install_gate.raise();

    let ack = ack_of(
        &rig,
        "SEND_MESSAGE",
        json!({ "content": "hello", "workingDir": project, "sessionId": "s-new" }),
    )
    .await;
    assert_eq!(ack, refusal());
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());
    assert_eq!(rig.services.sessions.subscribed_session("main"), None);
    assert!(rig.services.sessions.get_process("s-new").is_none());
    assert!(
        pushes(&rig, MessageType::USER_MESSAGE_BROADCAST).is_empty(),
        "the message was not echoed"
    );
    assert!(rig.sink.broadcasts().is_empty());
}

/// The check that cannot be raced: the queue refuses under its own lock, which the busy check reads.
#[tokio::test]
async fn the_task_queue_refuses_a_turn_while_the_gate_is_up_and_admits_it_after() {
    let rig = TestRig::new();
    let turn = || {
        TurnRequest::new(
            "s1",
            "/work",
            Work::new(|_cancelled| std::future::pending::<Result<bool, WorkError>>()),
            |_| {},
        )
    };
    rig.services.install_gate.raise();
    let refused = rig.services.tasks.limiter().enqueue(turn());
    assert_eq!(
        refused.err().map(|e| e.0),
        Some("An update is being installed.".to_owned())
    );
    assert!(rig.services.tasks.limiter().snapshot().tasks.is_empty());

    rig.services.install_gate.lower();
    assert!(rig.services.tasks.limiter().enqueue(turn()).is_ok());
}

#[tokio::test]
async fn prewarm_and_create_session_are_refused_while_the_gate_is_up() {
    let rig = TestRig::new();
    let project = rig.project_dir("proj");
    rig.services.connections.add("main");
    rig.services.sessions.subscribe("main", "s-open", None);
    rig.services.install_gate.raise();

    let ack = ack_of(
        &rig,
        "PREWARM_SESSION",
        json!({ "sessionId": "s-warm", "workingDir": project }),
    )
    .await;
    assert_eq!(ack, refusal());
    assert!(rig.services.sessions.get_process("s-warm").is_none());

    let ack = ack_of(&rig, "CREATE_SESSION", json!({})).await;
    assert_eq!(ack, refusal());
    assert_eq!(
        rig.services.sessions.subscribed_session("main").as_deref(),
        Some("s-open"),
        "the window was not unsubscribed"
    );

    // And once the install is given up, a new chat works again.
    rig.services.install_gate.lower();
    let ack = ack_of(&rig, "CREATE_SESSION", json!({})).await;
    assert_eq!(ack, json!({ "requestId": "r1" }));
    assert_eq!(rig.services.sessions.subscribed_session("main"), None);
}

#[tokio::test]
async fn an_mcp_sign_in_is_refused_while_the_gate_is_up() {
    let rig = TestRig::new();
    rig.services.install_gate.raise();
    let ack = ack_of(&rig, "AUTHENTICATE_MCP_SERVER", json!({ "name": "linear" })).await;
    assert_eq!(ack, refusal());
    assert_eq!(rig.services.mcp.login.in_flight(), 0);
}

#[tokio::test]
async fn the_sign_in_run_itself_is_refused_under_the_registry_lock() {
    use crate::mcp::login::{AuthenticateResponse, StartOptions};
    let rig = TestRig::new();
    rig.services.install_gate.raise();
    // `start` refuses before it asks its host for anything, so the host is never touched.
    struct NoHost;
    #[async_trait::async_trait]
    impl crate::mcp::login::LoginHost for NoHost {
        async fn load_pty(&self) -> Result<Arc<dyn crate::mcp::pty::PtyModule>, String> {
            panic!("a refused sign-in must not start a terminal")
        }
        async fn resolve_launcher(&self) -> String {
            panic!("a refused sign-in must not look for the CLI")
        }
        fn base_env(&self) -> crate::cli::Env {
            panic!("a refused sign-in must not read the environment")
        }
        fn platform(&self) -> crate::cli::Platform {
            crate::cli::Platform::current()
        }
    }
    let answer = rig
        .services
        .mcp
        .login
        .start(StartOptions {
            connection_id: "main".into(),
            name: "linear".into(),
            working_dir: None,
            on_update: Arc::new(|_| {}),
            host: Arc::new(NoHost),
        })
        .await;
    assert_eq!(
        answer,
        AuthenticateResponse::Error("An update is being installed.".into())
    );
    assert_eq!(rig.services.mcp.login.in_flight(), 0);
}

#[tokio::test]
async fn install_harness_is_refused_while_the_gate_is_up_and_installs_nothing() {
    let rig = TestRig::new();
    rig.services.install_gate.raise();
    let ack = ack_of(&rig, "INSTALL_HARNESS", json!({ "harness": "opencode" })).await;
    assert_eq!(ack, refusal());
    assert!(!rig.services.harness_installer.any_installing());
    assert!(rig.sink.broadcasts().is_empty());

    // The run itself is refused where it is added to the registry the busy check reads.
    let env = crate::cli::Env::new();
    let outcome = rig
        .services
        .harness_installer
        .install(&rig.paths, "opencode", &env)
        .await;
    assert_eq!(outcome, Err("An update is being installed.".to_owned()));
    assert!(!rig.services.harness_installer.any_installing());
}

#[tokio::test]
async fn update_cli_is_refused_while_the_gate_is_up_and_runs_nothing() {
    use crate::cli_update::plan::{DistTags, UpdateCommand};
    use crate::cli_update::{RunnerError, UpdateOutput, UpdateRunner};

    #[derive(Default)]
    struct CountingRunner(std::sync::atomic::AtomicUsize);

    #[async_trait::async_trait]
    impl UpdateRunner for CountingRunner {
        async fn dist_tags(&self) -> DistTags {
            DistTags::default()
        }

        async fn run(
            &self,
            _context: &crate::cli::CliContext,
            _command: &UpdateCommand,
        ) -> Result<UpdateOutput, RunnerError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(UpdateOutput {
                ok: true,
                output: String::new(),
            })
        }
    }

    let rig = TestRig::new();
    let runner = Arc::new(CountingRunner::default());
    rig.services.cli_update.set_runner(runner.clone());
    rig.services.install_gate.raise();

    let ack = ack_of(&rig, "UPDATE_CLI", json!({})).await;
    assert_eq!(ack, refusal());

    // The updater itself looks again once it holds its lock (an update that waited behind another
    // one gets there after the gate went up).
    let context = rig.services.cli.context(None).await;
    let outcome = rig
        .services
        .cli_update
        .update(
            &rig.services.cli,
            &context,
            rig.services.paths.home(),
            Some("2.1.185"),
            std::future::pending(),
        )
        .await;
    assert_eq!(outcome, Err("An update is being installed.".to_owned()));
    assert_eq!(runner.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(!rig.services.cli_update.is_updating());
}

// --- a rewind is work the install waits for ------------------------------------------------------

#[tokio::test]
async fn a_running_rewind_makes_an_install_wait_and_install_anyway_does_not_cover_it() {
    let rig = rig_with_update(available()).await;
    assert_eq!(busy_reason(&rig.services, false), None);

    // What `REWIND_CODE` holds from before it starts the CLI until the CLI has ended.
    let rewinding = rig
        .services
        .rewinds
        .begin()
        .expect("no install is going ahead");
    for allow in [false, true] {
        assert_eq!(
            busy_reason(&rig.services, allow),
            Some(BusyReason::Rewind),
            "allow = {allow}"
        );
    }
    assert!(
        is_busy(&rig.services),
        "it is not one of the reasons that can be given up"
    );

    for payload in [json!({}), json!({ "allowBackgroundTasks": true })] {
        let ack = ack_of(&rig, "INSTALL_UPDATE", payload).await;
        assert_eq!(
            ack,
            json!({ "requestId": "r1", "status": "busy", "reason": "rewind" })
        );
    }
    assert_eq!(
        rig.host.calls(),
        vec![HostCall::CheckUpdate],
        "nothing was downloaded"
    );
    assert!(!rig.services.install_gate.is_up());

    // Background tasks that can be given up are named after it, and a reply before it.
    start_background_task(&rig, "s1", "toolu_1");
    assert_eq!(busy_reason(&rig.services, false), Some(BusyReason::Rewind));
    stream_a_reply(&rig, "s2");
    assert_eq!(busy_reason(&rig.services, true), Some(BusyReason::Reply));

    drop(rewinding);
    rig.services.sessions.set_streaming("s2", false);
    assert_eq!(busy_reason(&rig.services, true), None);
}

/// The look for work after the gate went up includes the rewinds: one that began during the
/// download stops the install, with its own reason, and the gate comes down again.
#[tokio::test]
async fn a_rewind_that_begins_during_the_download_stops_the_install() {
    let rig = TestRig::new();
    let services = Arc::clone(&rig.services);
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        on_call: Some(Arc::new(move |call| {
            if *call == HostCall::DownloadUpdate {
                // The run is never dropped: the rewind is still going when the install looks.
                std::mem::forget(services.rewinds.begin().expect("the gate is still down"));
            }
        })),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "busy", "reason": "rewind" })]
    );
    assert!(!rig.services.install_gate.is_up());
    let calls = rig.host.calls();
    assert!(!calls.contains(&HostCall::SaveWindowState), "{calls:?}");
    assert!(!calls.contains(&HostCall::InstallUpdate), "{calls:?}");
}

// --- a write to the CLI's MCP configuration is work the install waits for ------------------------

#[tokio::test]
async fn a_running_mcp_config_write_makes_an_install_wait_and_install_anyway_does_not_cover_it() {
    let rig = rig_with_update(available()).await;
    assert_eq!(busy_reason(&rig.services, false), None);

    // What `ADD_MCP_SERVER`, `REMOVE_MCP_SERVER` and `CLEAR_MCP_SERVER_AUTH` hold from before they
    // start the CLI until it has ended.
    let writing = rig
        .services
        .mcp
        .config_writes
        .begin()
        .expect("no install is going ahead");
    for allow in [false, true] {
        assert_eq!(
            busy_reason(&rig.services, allow),
            Some(BusyReason::McpConfig),
            "allow = {allow}"
        );
    }
    assert!(
        is_busy(&rig.services),
        "it is not one of the reasons that can be given up"
    );

    for payload in [json!({}), json!({ "allowBackgroundTasks": true })] {
        let ack = ack_of(&rig, "INSTALL_UPDATE", payload).await;
        assert_eq!(
            ack,
            json!({ "requestId": "r1", "status": "busy", "reason": "mcpConfig" })
        );
    }
    assert_eq!(
        rig.host.calls(),
        vec![HostCall::CheckUpdate],
        "nothing was downloaded"
    );
    assert!(!rig.services.install_gate.is_up());

    // Background tasks that can be given up are named after it, a reply and a rewind before it.
    start_background_task(&rig, "s1", "toolu_1");
    assert_eq!(
        busy_reason(&rig.services, false),
        Some(BusyReason::McpConfig)
    );
    let rewinding = rig.services.rewinds.begin().unwrap();
    assert_eq!(busy_reason(&rig.services, true), Some(BusyReason::Rewind));
    drop(rewinding);
    stream_a_reply(&rig, "s2");
    assert_eq!(busy_reason(&rig.services, true), Some(BusyReason::Reply));

    drop(writing);
    rig.services.sessions.set_streaming("s2", false);
    assert_eq!(busy_reason(&rig.services, true), None);
}

/// The look for work after the gate went up includes the writes: one that began during the download
/// stops the install, with its own reason, and the gate comes down again.
#[tokio::test]
async fn an_mcp_config_write_that_begins_during_the_download_stops_the_install() {
    let rig = TestRig::new();
    let services = Arc::clone(&rig.services);
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        on_call: Some(Arc::new(move |call| {
            if *call == HostCall::DownloadUpdate {
                // The run is never dropped: the write is still going when the install looks.
                std::mem::forget(
                    services
                        .mcp
                        .config_writes
                        .begin()
                        .expect("the gate is still down"),
                );
            }
        })),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "busy", "reason": "mcpConfig" })]
    );
    assert!(!rig.services.install_gate.is_up());
    let calls = rig.host.calls();
    assert!(!calls.contains(&HostCall::SaveWindowState), "{calls:?}");
    assert!(!calls.contains(&HostCall::InstallUpdate), "{calls:?}");
}

/// The handlers refuse while the gate is up, before they have run anything: here with the real
/// handlers and no CLI behind them (a start would be an error answer of a different kind).
#[tokio::test]
async fn the_mcp_commands_that_write_the_cli_configuration_are_refused_while_the_gate_is_up() {
    let rig = TestRig::new();
    let project = rig.project_dir("proj");
    rig.services.connections.add("main");
    rig.services.install_gate.raise();

    for (kind, payload) in [
        (
            "ADD_MCP_SERVER",
            json!({ "name": "srv", "config": { "command": "x" }, "workingDir": project }),
        ),
        (
            "REMOVE_MCP_SERVER",
            json!({ "name": "srv", "workingDir": project }),
        ),
        (
            "CLEAR_MCP_SERVER_AUTH",
            json!({ "name": "srv", "workingDir": project }),
        ),
    ] {
        let ack = ack_of(&rig, kind, payload).await;
        assert_eq!(ack, refusal(), "{kind}");
    }
    assert_eq!(rig.services.mcp.config_writes.in_flight(), 0);
}

// --- a panic in the middle of an install ------------------------------------------------------

/// A host whose update call `panic_in` panics (the `on_call` of its script runs inside the call).
/// `gate_seen` is set to whether the gate was up when it did.
fn updater_that_panics_in(
    panic_in: HostCall,
    gate: &InstallGate,
    gate_seen: &Arc<Mutex<Option<bool>>>,
) -> UpdaterScript {
    let (gate, gate_seen) = (gate.clone(), Arc::clone(gate_seen));
    UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        on_call: Some(Arc::new(move |call| {
            if *call == panic_in {
                *gate_seen.lock().unwrap() = Some(gate.is_up());
                panic!("the host blew up in {call:?}");
            }
        })),
        ..UpdaterScript::default()
    }
}

/// What a window can do again once the install is over: a turn is admitted by the queue (that is
/// `SEND_MESSAGE`'s door, see the queue test above), and the check is not refused.
async fn assert_the_app_works_again(rig: &TestRig) {
    assert!(!rig.services.install_gate.is_up(), "the gate is down");
    assert!(
        !rig.services.app_updates.state().installing,
        "the install is over"
    );
    let turn = TurnRequest::new(
        "s-after",
        "/work",
        Work::new(|_cancelled| std::future::pending::<Result<bool, WorkError>>()),
        |_| {},
    );
    assert!(
        rig.services.tasks.limiter().enqueue(turn).is_ok(),
        "a send is accepted again"
    );
    assert!(
        rig.services.app_updates.check().await.is_ok(),
        "a check is no longer answered with 'being installed'"
    );
}

/// The case of the finding: the gate is up, and something between the raise and the installer
/// panics. Tokio catches the panic in the install's task; without the guard nothing lowered the gate.
#[tokio::test]
async fn a_panic_after_the_gate_went_up_lowers_it_and_the_install_fails() {
    let rig = TestRig::new();
    let gate_seen = Arc::new(Mutex::new(None));
    rig.host.set_updater(updater_that_panics_in(
        HostCall::SaveWindowState,
        &rig.services.install_gate,
        &gate_seen,
    ));
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        *gate_seen.lock().unwrap(),
        Some(true),
        "the panic was inside the section where the gate is up"
    );
    // The windows hear it once: the installing phase, then the failure.
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![
            json!({ "phase": "installing" }),
            json!({ "phase": "failed", "error": INSTALL_PANICKED })
        ]
    );
    assert!(!rig.host.calls().contains(&HostCall::InstallUpdate));
    assert_the_app_works_again(&rig).await;
}

#[tokio::test]
async fn a_panic_in_the_download_does_not_leave_the_install_running() {
    let rig = TestRig::new();
    let gate_seen = Arc::new(Mutex::new(None));
    rig.host.set_updater(updater_that_panics_in(
        HostCall::DownloadUpdate,
        &rig.services.install_gate,
        &gate_seen,
    ));
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        *gate_seen.lock().unwrap(),
        Some(false),
        "the gate had not gone up yet"
    );
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "failed", "error": INSTALL_PANICKED })]
    );
    assert_the_app_works_again(&rig).await;
}

/// The step the finding named: `restart_core` panics, with the gate up. Nothing tested it before; the
/// guard covered it only by being around the whole task.
#[tokio::test]
async fn a_panic_in_restart_core_lowers_the_gate_and_the_install_fails() {
    let rig = rig_with_update(available()).await;
    let gate_seen = Arc::new(Mutex::new(None));
    {
        let (gate, seen) = (rig.services.install_gate.clone(), Arc::clone(&gate_seen));
        *rig.services.restart_core_hook.lock().unwrap() = Some(Arc::new(move || {
            *seen.lock().unwrap() = Some(gate.is_up());
            panic!("restart_core blew up");
        }));
    }
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;

    assert_eq!(
        *gate_seen.lock().unwrap(),
        Some(true),
        "the panic was inside the section where the gate is up"
    );
    // The windows hear it once: the installing phase, then the failure.
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![
            json!({ "phase": "installing" }),
            json!({ "phase": "failed", "error": INSTALL_PANICKED })
        ]
    );
    let calls = rig.host.calls();
    assert!(!calls.contains(&HostCall::SaveWindowState), "{calls:?}");
    assert!(!calls.contains(&HostCall::InstallUpdate), "{calls:?}");
    assert_the_app_works_again(&rig).await;
}

/// A task that is dropped before it was ever polled (the runtime shuts down with the install still
/// queued) never built a guard when the guard was made inside it, and left `installing` set. It is
/// built in `start_install` and moved into the task now, so it goes with the future.
#[test]
fn a_task_dropped_before_its_first_poll_does_not_leave_the_install_running() {
    // A runtime that nobody drives: the task start_install spawns is queued and never polled.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let rig = runtime.block_on(rig_with_update(available()));
    {
        let _inside = runtime.enter();
        assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    }
    assert!(
        rig.services.app_updates.state().installing,
        "the install has begun"
    );
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate], "no step ran");

    // The runtime goes away with the task still in its queue.
    drop(runtime);

    assert!(
        !rig.services.app_updates.state().installing,
        "the dropped task cleared the install"
    );
    assert!(!rig.services.install_gate.is_up());
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "failed", "error": INSTALL_PANICKED })],
        "and told the windows"
    );
    // A fresh runtime: the app takes work again.
    let again = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    again.block_on(assert_the_app_works_again(&rig));
}

/// The guard must not say the same thing a second time on the paths that already have their own
/// answer, and must not take the gate down on the one that keeps it up.
#[tokio::test]
async fn the_guard_adds_nothing_to_the_failed_and_the_hand_over_paths() {
    // A failed download: one `failed`, with the error of the host.
    let rig = TestRig::new();
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        download: Err(HostError::Failed("the update server cut the line".into())),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "failed", "error": "the update server cut the line" })]
    );

    // An installer that cannot start: `installing`, then one `failed` with its error, gate down.
    let rig = TestRig::new();
    rig.host.set_updater(UpdaterScript {
        check: Ok(UpdateCheck::Available(newer())),
        install: Err(HostError::Failed("the installer was blocked".into())),
        ..UpdaterScript::default()
    });
    rig.services.app_updates.check().await.unwrap();
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_stopped(&rig).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![
            json!({ "phase": "installing" }),
            json!({ "phase": "failed", "error": "the installer was blocked" })
        ]
    );
    assert!(!rig.services.install_gate.is_up());

    // A hand-over: the host's installer comes back `Ok` (the real one ends the process), and the
    // gate stays up with nothing announced but `installing`.
    let rig = rig_with_update(available()).await;
    assert_eq!(start_install(&rig.services, false), InstallStart::Started);
    until_installer_called(&rig).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "installing" })]
    );
    assert!(rig.services.install_gate.is_up());
    assert!(rig.services.app_updates.state().installing);
}

// --- a control request and the gate ---------------------------------------------------------------

/// The built-in runtime, the default of a clean install, has no CLI to start: its control request is
/// answered `sent: false` before the gate is looked at, and nothing changes. The window then falls
/// back to the text path, which the gate refuses (`send_message_is_refused_...`).
#[tokio::test]
async fn a_control_request_on_the_built_in_runtime_starts_nothing_while_the_gate_is_up() {
    let rig = TestRig::new();
    let project = rig.project_dir("proj");
    rig.services.connections.add("main");
    rig.services.install_gate.raise();

    for subtype in ["mcp_status", "reload_plugins", "side_question"] {
        let ack = ack_of(
            &rig,
            "SEND_CONTROL_REQUEST",
            json!({
                "requestId": format!("ai-bridge-cmd-{subtype}-1"),
                "request": { "subtype": subtype },
                "sessionId": "s-new", "workingDir": project
            }),
        )
        .await;
        assert_eq!(
            ack,
            json!({ "requestId": "r1", "sent": false }),
            "{subtype}"
        );
        assert_eq!(rig.services.sessions.subscribed_session("main"), None);
        assert!(rig.services.sessions.get_process("s-new").is_none());
        assert!(rig.sink.broadcasts().is_empty());
    }
}

/// A chat with no session yet is where a control request starts a CLI, on a runtime that has one:
/// the Claude adapter, named here because it is no longer the default. (The rest of the class, with
/// a CLI to start and a live session, is `tests/update_gate_control_requests.rs`.)
#[tokio::test]
async fn a_control_request_that_would_start_a_cli_is_refused_while_the_gate_is_up() {
    let rig = TestRig::new();
    let project = rig.project_dir("proj");
    rig.services
        .settings
        .save_setting_to_file("harness", &json!("claude"))
        .await;
    rig.services.connections.add("main");
    rig.services.install_gate.raise();

    // A subtype that is on the allowlist, as the first act of a chat: refused because it would start
    // a CLI (on a live session it would go through).
    let ack = ack_of(
        &rig,
        "SEND_CONTROL_REQUEST",
        json!({
            "requestId": "ai-bridge-cmd-mcp_status-1",
            "request": { "subtype": "mcp_status" },
            "sessionId": "s-new", "workingDir": project
        }),
    )
    .await;
    assert_eq!(ack, refusal());
    assert_eq!(rig.services.sessions.subscribed_session("main"), None);
    assert!(rig.services.sessions.get_process("s-new").is_none());
    assert!(rig.sink.broadcasts().is_empty());

    // `/reload-plugins` as the first act of a chat: refused for either reason.
    let ack = ack_of(
        &rig,
        "SEND_CONTROL_REQUEST",
        json!({
            "requestId": "ai-bridge-cmd-reload_plugins-1",
            "request": { "subtype": "reload_plugins" },
            "sessionId": "s-new", "workingDir": project
        }),
    )
    .await;
    assert_eq!(ack, refusal());
    assert_eq!(rig.services.sessions.subscribed_session("main"), None);
    assert!(rig.services.sessions.get_process("s-new").is_none());
    assert!(rig.sink.broadcasts().is_empty());

    // The side question is refused for either reason, with the one answer.
    let ack = ack_of(
        &rig,
        "SEND_CONTROL_REQUEST",
        json!({
            "requestId": "ai-bridge-cmd-side_question-1",
            "request": { "subtype": "side_question", "question": "why?" },
            "sessionId": "s-new", "workingDir": project
        }),
    )
    .await;
    assert_eq!(ack, refusal());
    assert!(rig.services.sessions.get_process("s-new").is_none());

    // A request that is not valid is still answered the old way, gate or no gate.
    let ack = ack_of(&rig, "SEND_CONTROL_REQUEST", json!({ "requestId": "x" })).await;
    assert_eq!(ack, json!({ "requestId": "r1", "sent": false }));
}

// --- the automatic install ----------------------------------------------------------------------

use super::auto::{auto_tick, IDLE_AFTER, RECHECK_EVERY, RETRY_AFTER};

/// `now` plus `by`: the ticks are given a time ahead of the clock instead of waiting for it.
fn later(by: Duration) -> Instant {
    Instant::now() + by
}

/// Just past a quarter of an hour from now: idle, if nothing happens meanwhile.
fn idle_from_now() -> Instant {
    later(IDLE_AFTER + Duration::from_secs(1))
}

/// Wait until an `UPDATE_PROGRESS` of `phase` has gone out.
async fn until_phase(rig: &TestRig, phase: &str) {
    for _ in 0..300 {
        if pushes(rig, MessageType::UPDATE_PROGRESS)
            .iter()
            .any(|p| p["phase"] == phase)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no {phase} push");
}

#[tokio::test]
async fn an_app_nobody_used_for_a_quarter_of_an_hour_installs_the_update_by_itself() {
    let rig = rig_with_update(available()).await;
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::Started
    );
    until_installer_called(&rig).await;
    // The install a click starts: download, windows written down, installer.
    assert_eq!(
        rig.host.calls(),
        vec![
            HostCall::CheckUpdate,
            HostCall::DownloadUpdate,
            HostCall::SaveWindowState,
            HostCall::InstallUpdate
        ]
    );
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "installing" })]
    );
}

#[tokio::test]
async fn a_window_used_within_the_quarter_of_an_hour_keeps_it_waiting() {
    let rig = rig_with_update(available()).await;
    // Too early: the run itself started a moment ago.
    assert_eq!(
        auto_tick(&rig.services, later(IDLE_AFTER - Duration::from_secs(5))).await,
        AutoStep::NotIdleYet
    );
    // `REPORT_USER_ACTIVITY` is a use: the window gets no answer, the clock moves.
    let before = rig.services.app_updates.clocks().used;
    rig.router()
        .handle("main", envelope("REPORT_USER_ACTIVITY", None, json!({})))
        .await;
    assert!(rig.services.app_updates.clocks().used > before);
    assert!(!rig.sink.sent_to("main").iter().any(|e| e.kind == "ACK"));

    let used = later(Duration::from_secs(600));
    rig.services.app_updates.note_use_at(used);
    assert_eq!(
        auto_tick(&rig.services, used + IDLE_AFTER - Duration::from_secs(1)).await,
        AutoStep::NotIdleYet
    );
    assert_eq!(
        auto_tick(&rig.services, used + IDLE_AFTER).await,
        AutoStep::Started
    );
}

#[tokio::test]
async fn work_keeps_it_from_installing_and_the_quarter_of_an_hour_counts_from_its_end() {
    let rig = rig_with_update(available()).await;
    let first = idle_from_now();
    stream_a_reply(&rig, "s1");
    assert_eq!(
        auto_tick(&rig.services, first).await,
        AutoStep::Working(auto::Work::Busy("reply"))
    );
    rig.services.sessions.set_streaming("s1", false);
    // Background tasks are never given up by an automatic install.
    start_background_task(&rig, "s1", "toolu_1");
    assert_eq!(
        auto_tick(&rig.services, first).await,
        AutoStep::Working(auto::Work::Busy("backgroundTasks"))
    );
    finish_background_task(&rig, "s1", "toolu_1", "completed");
    assert_eq!(
        auto_tick(&rig.services, first + Duration::from_secs(60)).await,
        AutoStep::NotIdleYet
    );
    assert_eq!(
        auto_tick(&rig.services, first + IDLE_AFTER).await,
        AutoStep::Started
    );
    assert!(!rig.host.calls().is_empty());
}

#[tokio::test]
async fn a_pull_request_review_of_the_board_keeps_it_from_installing() {
    let rig = rig_with_update(available()).await;
    rig.services
        .atlassian_reviews
        .start("PRJ/app/7", "model", None, "2026-12-10T10:00:00Z")
        .unwrap();
    assert_eq!(rig.services.atlassian_reviews.reviewing(), 1);
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::Working(auto::Work::PullRequestReview)
    );
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
}

#[tokio::test]
async fn the_built_in_agents_background_commands_count_as_background_tasks() {
    let rig = TestRig::new();
    let process = Arc::new(crate::native::processes::Process::new(
        "p1".into(),
        "s1".into(),
        "npm run dev".into(),
        "/work".into(),
        "bash".into(),
        std::path::PathBuf::from("p1.log"),
    ));
    rig.services
        .native
        .processes
        .register(Arc::clone(&process))
        .unwrap();
    assert_eq!(
        busy_reason(&rig.services, false),
        Some(BusyReason::BackgroundTasks(1))
    );
    // "Install anyway" gives them up like the CLIs' own.
    assert_eq!(busy_reason(&rig.services, true), None);
    process
        .running
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(busy_reason(&rig.services, false), None);
}

#[tokio::test]
async fn with_the_setting_off_nothing_is_asked_or_installed() {
    let rig = rig_with_update(available()).await;
    assert!(rig
        .services
        .settings
        .save_setting_to_file(AUTO_INSTALL_KEY, &json!(false))
        .await
        .is_ok());
    assert_eq!(
        auto_tick(&rig.services, later(RECHECK_EVERY + IDLE_AFTER)).await,
        AutoStep::Off
    );
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);

    // A build without a feed is off too.
    let rig = TestRig::new();
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::Off
    );
    assert!(rig.host.calls().is_empty());
}

#[tokio::test]
async fn the_feed_is_asked_again_every_four_hours_and_what_it_finds_is_installed() {
    let rig = TestRig::new();
    rig.host.set_updater(feed(Ok(UpdateCheck::UpToDate)));
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::NothingToInstall
    );
    assert!(rig.host.calls().is_empty(), "not due yet");

    let due = later(RECHECK_EVERY + Duration::from_secs(1));
    assert_eq!(
        auto_tick(&rig.services, due).await,
        AutoStep::NothingToInstall
    );
    assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
    // Not again a minute later.
    assert_eq!(
        auto_tick(&rig.services, due + Duration::from_secs(60)).await,
        AutoStep::NothingToInstall
    );
    assert_eq!(rig.host.calls().len(), 1);

    rig.host.set_updater(available());
    assert_eq!(
        auto_tick(&rig.services, due + RECHECK_EVERY).await,
        AutoStep::Started
    );
    assert_eq!(announcements(&rig), 1, "the windows were told of it too");
}

#[tokio::test]
async fn a_person_who_comes_back_during_the_download_postpones_it_quietly() {
    let since = idle_from_now();
    let mut script = available();
    let updates = Arc::new(Mutex::new(None::<Arc<AppUpdates>>));
    let seen = Arc::clone(&updates);
    script.on_call = Some(Arc::new(move |call| {
        if *call == HostCall::DownloadUpdate {
            if let Some(updates) = seen.lock().unwrap().as_ref() {
                updates.note_use_at(since + Duration::from_secs(5));
            }
        }
    }));
    let rig = rig_with_update(script).await;
    *updates.lock().unwrap() = Some(Arc::clone(&rig.services.app_updates));

    assert_eq!(auto_tick(&rig.services, since).await, AutoStep::Started);
    until_phase(&rig, "postponed").await;
    assert_eq!(
        rig.host.calls(),
        vec![HostCall::CheckUpdate, HostCall::DownloadUpdate]
    );
    assert_eq!(
        pushes(&rig, MessageType::UPDATE_PROGRESS),
        vec![json!({ "phase": "postponed" })]
    );
    assert!(!rig.services.install_gate.is_up());
    assert!(!rig.services.app_updates.is_installing());
    // Still on offer, and the next quiet quarter of an hour installs it.
    assert!(rig.services.app_updates.announced().is_some());
    assert_eq!(
        auto_tick(&rig.services, since + Duration::from_secs(60)).await,
        AutoStep::NotIdleYet
    );
}

#[tokio::test]
async fn work_that_starts_during_an_automatic_download_postpones_it_where_a_click_would_wait() {
    let since = idle_from_now();
    let mut script = available();
    let services = Arc::new(Mutex::new(None::<Arc<Services>>));
    let seen = Arc::clone(&services);
    script.on_call = Some(Arc::new(move |call| {
        if *call == HostCall::DownloadUpdate {
            if let Some(services) = seen.lock().unwrap().as_ref() {
                services.workflows.handle_event(
                    "s1",
                    &json!({
                        "type": "system", "subtype": "task_started", "tool_use_id": "toolu_9",
                        "task_id": "toolu_9", "task_type": "local_bash", "description": "watch"
                    }),
                );
            }
        }
    }));
    let rig = rig_with_update(script).await;
    *services.lock().unwrap() = Some(Arc::clone(&rig.services));

    assert_eq!(auto_tick(&rig.services, since).await, AutoStep::Started);
    until_phase(&rig, "postponed").await;
    assert!(!pushes(&rig, MessageType::UPDATE_PROGRESS)
        .iter()
        .any(|p| p["phase"] == "busy"));
    assert!(!rig.services.install_gate.is_up());
    assert!(!rig.host.calls().contains(&HostCall::InstallUpdate));
}

#[tokio::test]
async fn a_failed_automatic_install_is_told_and_waits_an_hour() {
    let mut script = available();
    script.install = Err(HostError::Failed("the installer could not start".into()));
    let rig = rig_with_update(script).await;
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::Started
    );
    until_phase(&rig, "failed").await;
    assert!(!rig.services.install_gate.is_up());
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::FailedRecently
    );
    assert_eq!(
        auto_tick(&rig.services, later(RETRY_AFTER + IDLE_AFTER)).await,
        AutoStep::Started
    );
}

#[tokio::test]
async fn a_click_while_the_automatic_install_runs_is_the_same_install() {
    let mut script = available();
    // An installer that never comes back leaves the install running.
    script.install = Ok(());
    let rig = rig_with_update(script).await;
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::Started
    );
    assert_eq!(
        start_install(&rig.services, false),
        InstallStart::AlreadyRunning
    );
    assert_eq!(
        auto_tick(&rig.services, idle_from_now()).await,
        AutoStep::Installing
    );
}
