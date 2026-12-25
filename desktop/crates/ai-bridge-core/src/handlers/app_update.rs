//! `CHECK_FOR_UPDATE` and `INSTALL_UPDATE`: updating AI Bridge itself. The logic is in
//! [`crate::app_update`]; these are the message shapes. (`cli_update.rs` is the other update: the
//! Claude Code CLI's.)
//!
//! * `CHECK_FOR_UPDATE` answers `ACK { status: 'ok', available: true, version, currentVersion,
//!   notes?, date? }` when a newer version exists, `{ status: 'ok', available: false,
//!   currentVersion }` when not, `{ status: 'disabled', reason: 'not-configured' }` for a build
//!   without an update feed, and `{ status: 'error', error }` when the feed cannot be read. Never
//!   `ERROR`: a failed check is an answer Settings shows in a line.
//!   With `{ cached: true }` it asks nothing of the feed and says what the last check found
//!   (`available: false` when none did): a window that opens after the start-up check, or is
//!   reloaded, learns of the update that way, because the push went to the windows that were there.
//!   `checkedAt` (milliseconds since 1970) and, when it failed, `checkError` say how that check
//!   ended; neither is there before the first check of a run.
//! * `INSTALL_UPDATE { allowBackgroundTasks? }` answers `ACK { status: 'ok' }` once the install has
//!   begun (its progress follows as `UPDATE_PROGRESS`), `{ status: 'busy', reason, count? }` while work
//!   is running that the installer would cut off (nothing was done), or `{ status: 'error', error }`.
//!   `reason` is always there: `'reply'` (streaming or queued), `'cliUpdate'`, `'harnessInstall'`,
//!   `'mcpSignIn'`, `'rewind'` (files are being restored), `'mcpConfig'` (an MCP server setting is being
//!   saved), or `'backgroundTasks'` with `count` (CLIs have that many background tasks running). Only the
//!   last can be given up: a window that shows it offers "Install anyway", which sends the request
//!   again with `allowBackgroundTasks: true`. The flag changes nothing for the other six.
//! * `REPORT_USER_ACTIVITY` (fire-and-forget, no answer): the person used a window. The automatic
//!   install ([`crate::app_update::auto`]) waits until nobody has for a quarter of an hour.

use super::fields;
use crate::app_update::{info_fields, last_check_fields, start_install, InstallStart};
use crate::host::{UpdateCheck, UPDATES_NOT_CONFIGURED};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};

/// What `INSTALL_UPDATE` says when no check has found anything.
const NOTHING_TO_INSTALL: &str = "There is no update to install. Check for updates first.";

pub(super) async fn check_for_update(ctx: Ctx, request: Envelope) -> HandlerResult {
    let services = &ctx.services;
    let cached = request.payload_bool("cached") == Some(true);
    let found = if cached {
        Ok(services.app_updates.remembered())
    } else {
        services.app_updates.check().await
    };
    let mut ack = match found {
        Ok(UpdateCheck::Available(info)) => {
            let mut ack = fields([("status", "ok".into()), ("available", true.into())]);
            ack.extend(info_fields(&info));
            ack
        }
        Ok(UpdateCheck::UpToDate) => fields([
            ("status", "ok".into()),
            ("available", false.into()),
            ("currentVersion", services.app.version.clone().into()),
        ]),
        Ok(UpdateCheck::NotConfigured) => fields([
            ("status", "disabled".into()),
            ("reason", "not-configured".into()),
        ]),
        Err(error) => fields([("status", "error".into()), ("error", error.into())]),
    };
    if let Some(last) = services.app_updates.last_check().filter(|_| cached) {
        ack.extend(last_check_fields(&last));
    }
    ctx.ack(&request, ack);
    Ok(())
}

pub(super) async fn install_update(ctx: Ctx, request: Envelope) -> HandlerResult {
    let allow_background_tasks = request.payload_bool("allowBackgroundTasks") == Some(true);
    let ack = match start_install(&ctx.services, allow_background_tasks) {
        // A second click while the first install runs is the same answer: it is under way.
        InstallStart::Started | InstallStart::AlreadyRunning => fields([("status", "ok".into())]),
        InstallStart::Busy(reason) => {
            let mut ack = fields([("status", "busy".into())]);
            reason.put_into(&mut ack);
            ack
        }
        InstallStart::NothingToInstall => fields([
            ("status", "error".into()),
            ("error", NOTHING_TO_INSTALL.into()),
        ]),
        InstallStart::NotConfigured => fields([
            ("status", "error".into()),
            ("error", UPDATES_NOT_CONFIGURED.into()),
        ]),
    };
    ctx.ack(&request, ack);
    Ok(())
}

pub(super) async fn report_user_activity(ctx: Ctx, _request: Envelope) -> HandlerResult {
    ctx.services.app_updates.note_use();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::host::{DownloadProgress, HostError, UpdateCheck, UpdateInfo};
    use crate::protocol::MessageType;
    use crate::tasks::limiter::{TurnRequest, Work, WorkError};
    use crate::testing::{envelope, HostCall, TestRig, UpdaterScript};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn info() -> UpdateInfo {
        UpdateInfo {
            version: "0.14.0".into(),
            current_version: "0.0.0-test".into(),
            notes: Some("Faster start.".into()),
            date: Some("2026-11-02T10:00:00Z".into()),
        }
    }

    fn script(check: Result<UpdateCheck, HostError>) -> UpdaterScript {
        UpdaterScript {
            check,
            ..UpdaterScript::default()
        }
    }

    /// The ACK of one request to the window "main".
    async fn ack_of(rig: &TestRig, kind: &str) -> Value {
        rig.router()
            .handle("main", envelope(kind, Some("r1"), json!({})))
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

    fn pushes(rig: &TestRig, kind: MessageType) -> Vec<Value> {
        rig.sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == kind.as_str())
            .map(|e| e.payload.unwrap_or_default())
            .collect()
    }

    /// Wait until the background install has stopped (it ends in a `busy` or `failed` push).
    async fn until_stopped(rig: &TestRig) {
        for _ in 0..200 {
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

    // --- CHECK_FOR_UPDATE ----------------------------------------------------------------------

    #[tokio::test]
    async fn a_build_without_a_feed_answers_disabled_and_not_configured() {
        let rig = TestRig::new();
        let ack = ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(
            ack,
            json!({ "requestId": "r1", "status": "disabled", "reason": "not-configured" })
        );
        assert!(pushes(&rig, MessageType::UPDATE_AVAILABLE).is_empty());
    }

    #[tokio::test]
    async fn an_update_is_answered_in_full_and_pushed_to_every_window() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        let ack = ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(
            ack,
            json!({
                "requestId": "r1", "status": "ok", "available": true,
                "version": "0.14.0", "currentVersion": "0.0.0-test",
                "notes": "Faster start.", "date": "2026-11-02T10:00:00Z"
            })
        );
        assert_eq!(
            pushes(&rig, MessageType::UPDATE_AVAILABLE),
            vec![json!({
                "version": "0.14.0", "currentVersion": "0.0.0-test",
                "notes": "Faster start.", "date": "2026-11-02T10:00:00Z"
            })]
        );
        assert_eq!(rig.services.app_updates.announced(), Some(info()));
    }

    #[tokio::test]
    async fn notes_and_date_are_left_out_when_the_feed_has_none() {
        let rig = TestRig::new();
        let bare = UpdateInfo {
            notes: None,
            date: None,
            ..info()
        };
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(bare))));
        let ack = ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(
            ack,
            json!({
                "requestId": "r1", "status": "ok", "available": true,
                "version": "0.14.0", "currentVersion": "0.0.0-test"
            })
        );
    }

    #[tokio::test]
    async fn being_up_to_date_is_ok_without_an_update() {
        let rig = TestRig::new();
        rig.host.set_updater(script(Ok(UpdateCheck::UpToDate)));
        let ack = ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(
            ack,
            json!({
                "requestId": "r1", "status": "ok", "available": false,
                "currentVersion": "0.0.0-test"
            })
        );
        assert!(pushes(&rig, MessageType::UPDATE_AVAILABLE).is_empty());
        assert_eq!(rig.services.app_updates.announced(), None);
    }

    #[tokio::test]
    async fn a_feed_that_cannot_be_read_is_an_error_ack_not_an_error_message() {
        let rig = TestRig::new();
        rig.host.set_updater(script(Err(HostError::Failed(
            "could not reach the update server".into(),
        ))));
        let ack = ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(
            ack,
            json!({
                "requestId": "r1", "status": "error",
                "error": "could not reach the update server"
            })
        );
        assert!(pushes(&rig, MessageType::UPDATE_AVAILABLE).is_empty());
    }

    #[tokio::test]
    async fn a_cached_check_reports_the_last_find_without_asking_the_feed() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
        let announced_before = pushes(&rig, MessageType::UPDATE_AVAILABLE).len();

        // A window that opened later asks for what is known.
        rig.router()
            .handle(
                "late",
                envelope("CHECK_FOR_UPDATE", Some("r2"), json!({ "cached": true })),
            )
            .await;
        let ack = rig
            .sink
            .sent_to("late")
            .into_iter()
            .find(|e| e.kind == "ACK")
            .and_then(|e| e.payload)
            .unwrap();
        let checked = pushes(&rig, MessageType::UPDATE_CHECKED);
        assert_eq!(checked.len(), 1);
        assert_eq!(
            ack,
            json!({
                "requestId": "r2", "status": "ok", "available": true,
                "version": "0.14.0", "currentVersion": "0.0.0-test",
                "notes": "Faster start.", "date": "2026-11-02T10:00:00Z",
                "checkedAt": checked[0]["checkedAt"]
            })
        );
        // The feed was not asked again, and nothing was pushed to the other windows.
        assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
        assert_eq!(
            pushes(&rig, MessageType::UPDATE_AVAILABLE).len(),
            announced_before
        );
    }

    #[tokio::test]
    async fn a_cached_check_with_nothing_found_says_so_and_a_build_without_a_feed_says_disabled() {
        let rig = TestRig::new();
        let ask = |rig: &TestRig| {
            let router = rig.router();
            let sink = rig.sink.clone();
            async move {
                router
                    .handle(
                        "late",
                        envelope("CHECK_FOR_UPDATE", Some("r"), json!({ "cached": true })),
                    )
                    .await;
                sink.sent_to("late")
                    .into_iter()
                    .rev()
                    .find(|e| e.kind == "ACK")
                    .and_then(|e| e.payload)
                    .unwrap()
            }
        };
        assert_eq!(
            ask(&rig).await,
            json!({ "requestId": "r", "status": "disabled", "reason": "not-configured" })
        );
        rig.host.set_updater(script(Ok(UpdateCheck::UpToDate)));
        assert_eq!(
            ask(&rig).await,
            json!({
                "requestId": "r", "status": "ok", "available": false,
                "currentVersion": "0.0.0-test"
            })
        );
        assert!(rig.host.calls().is_empty(), "no feed was asked");
    }

    #[tokio::test]
    async fn a_cached_check_says_why_the_last_one_failed_and_keeps_what_was_on_offer() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        rig.host.set_updater(script(Err(HostError::Failed(
            "could not reach the update server".into(),
        ))));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;

        rig.router()
            .handle(
                "late",
                envelope("CHECK_FOR_UPDATE", Some("r3"), json!({ "cached": true })),
            )
            .await;
        let known = rig
            .sink
            .sent_to("late")
            .into_iter()
            .find(|e| e.kind == "ACK")
            .and_then(|e| e.payload)
            .unwrap();
        assert_eq!(known["status"], "ok");
        assert_eq!(known["version"], "0.14.0");
        assert_eq!(known["checkError"], "could not reach the update server");
        let checked = pushes(&rig, MessageType::UPDATE_CHECKED);
        assert_eq!(checked.len(), 2);
        assert_eq!(checked[0].get("checkError"), None);
        assert_eq!(
            checked[1],
            json!({ "checkedAt": known["checkedAt"], "checkError": "could not reach the update server" })
        );
    }

    #[tokio::test]
    async fn a_later_check_that_finds_nothing_forgets_the_announced_update() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert!(rig.services.app_updates.announced().is_some());
        rig.host.set_updater(script(Ok(UpdateCheck::UpToDate)));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        assert_eq!(rig.services.app_updates.announced(), None);
    }

    // --- INSTALL_UPDATE ------------------------------------------------------------------------

    #[tokio::test]
    async fn without_a_feed_there_is_nothing_to_install() {
        let rig = TestRig::new();
        let ack = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(
            ack,
            json!({
                "requestId": "r1", "status": "error",
                "error": "This build of AI Bridge has no update feed."
            })
        );
        assert!(!rig.host.calls().contains(&HostCall::DownloadUpdate));
    }

    #[tokio::test]
    async fn before_any_check_found_an_update_it_is_an_error_and_downloads_nothing() {
        let rig = TestRig::new();
        rig.host.set_updater(UpdaterScript::default());
        let ack = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(ack["status"], "error");
        assert_eq!(
            ack["error"],
            "There is no update to install. Check for updates first."
        );
        assert!(!rig.host.calls().contains(&HostCall::DownloadUpdate));
    }

    #[tokio::test]
    async fn a_streaming_reply_makes_it_busy_and_nothing_is_downloaded() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        rig.services.sessions.get_or_create_session("s1", None);
        rig.services.sessions.set_streaming("s1", true);

        let ack = ack_of(&rig, "INSTALL_UPDATE").await;
        // The `busy` answer always says why.
        assert_eq!(
            ack,
            json!({ "requestId": "r1", "status": "busy", "reason": "reply" })
        );
        assert_eq!(rig.host.calls(), vec![HostCall::CheckUpdate]);
    }

    #[tokio::test]
    async fn a_queued_turn_makes_it_busy_too() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        // A turn whose work never finishes holds its place in the queue.
        let waiting = rig
            .services
            .tasks
            .limiter()
            .enqueue(TurnRequest::new(
                "s2",
                "/work",
                Work::new(|_cancelled| std::future::pending::<Result<bool, WorkError>>()),
                |_| {},
            ))
            .expect("the turn is admitted");
        assert!(!waiting.session_id.is_empty());

        let ack = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(ack["status"], "busy");
        assert_eq!(ack["reason"], "reply");
        // The queued turn keeps the computer awake; nothing is installed.
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::CheckUpdate,
                HostCall::SetKeepAwake(crate::host::Awake::Computer)
            ]
        );
    }

    #[tokio::test]
    async fn a_started_install_downloads_then_ends_the_clis_saves_the_windows_then_installs() {
        let rig = TestRig::new();
        rig.host.set_updater(UpdaterScript {
            check: Ok(UpdateCheck::Available(info())),
            chunks: vec![DownloadProgress {
                downloaded: 10,
                total: Some(10),
            }],
            ..UpdaterScript::default()
        });
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        let ack = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(ack, json!({ "requestId": "r1", "status": "ok" }));

        for _ in 0..200 {
            if rig.host.calls().contains(&HostCall::InstallUpdate) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            rig.host.calls(),
            vec![
                HostCall::CheckUpdate,
                HostCall::DownloadUpdate,
                HostCall::SaveWindowState,
                HostCall::InstallUpdate
            ]
        );
        let progress = pushes(&rig, MessageType::UPDATE_PROGRESS);
        assert_eq!(
            progress,
            vec![
                json!({ "downloaded": 10, "total": 10 }),
                json!({ "phase": "installing" })
            ]
        );
        // The process is going away: a second click is answered "under way", not started again.
        let again = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(again["status"], "ok");
        assert_eq!(
            rig.host
                .calls()
                .iter()
                .filter(|c| **c == HostCall::DownloadUpdate)
                .count(),
            1
        );
    }

    /// The installer ends the process without the exit path, so the windows are written down
    /// first, after the CLIs are ended and just before the installer. An install that stops earlier
    /// (here a download that fails) writes nothing: the app goes on running.
    #[tokio::test]
    async fn a_download_that_fails_saves_no_windows() {
        let rig = TestRig::new();
        rig.host.set_updater(UpdaterScript {
            check: Ok(UpdateCheck::Available(info())),
            download: Err(HostError::Failed("signature does not match".into())),
            ..UpdaterScript::default()
        });
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        ack_of(&rig, "INSTALL_UPDATE").await;
        until_stopped(&rig).await;
        assert!(!rig.host.calls().contains(&HostCall::SaveWindowState));
    }

    #[tokio::test]
    async fn a_host_that_cannot_save_the_windows_does_not_stop_the_install() {
        let rig = TestRig::new();
        rig.host
            .set_updater(script(Ok(UpdateCheck::Available(info()))));
        // Every recorded call of the fake fails; the update calls are not among them.
        rig.host
            .fail_with(HostError::Failed("the disk is full".into()));
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        ack_of(&rig, "INSTALL_UPDATE").await;
        for _ in 0..200 {
            if rig.host.calls().contains(&HostCall::InstallUpdate) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let calls = rig.host.calls();
        let save = calls.iter().position(|c| *c == HostCall::SaveWindowState);
        let install = calls.iter().position(|c| *c == HostCall::InstallUpdate);
        assert!(save.is_some() && install.is_some(), "{calls:?}");
        assert!(save < install, "{calls:?}");
        assert!(pushes(&rig, MessageType::UPDATE_PROGRESS)
            .iter()
            .all(|p| p["phase"] != "failed"));
    }

    #[tokio::test]
    async fn a_failed_download_is_pushed_and_leaves_the_app_as_it_was() {
        let rig = TestRig::new();
        rig.host.set_updater(UpdaterScript {
            check: Ok(UpdateCheck::Available(info())),
            download: Err(HostError::Failed("signature does not match".into())),
            ..UpdaterScript::default()
        });
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        let ack = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(ack["status"], "ok");
        until_stopped(&rig).await;

        assert_eq!(
            pushes(&rig, MessageType::UPDATE_PROGRESS),
            vec![json!({ "phase": "failed", "error": "signature does not match" })]
        );
        assert!(!rig.host.calls().contains(&HostCall::InstallUpdate));
        // It can be tried again: the flag is down and the announced update is still there.
        assert!(rig.services.app_updates.announced().is_some());
        let retry = ack_of(&rig, "INSTALL_UPDATE").await;
        assert_eq!(retry["status"], "ok");
    }

    #[tokio::test]
    async fn an_installer_that_cannot_start_is_pushed_as_failed() {
        let rig = TestRig::new();
        rig.host.set_updater(UpdaterScript {
            check: Ok(UpdateCheck::Available(info())),
            install: Err(HostError::Failed("the installer was blocked".into())),
            ..UpdaterScript::default()
        });
        ack_of(&rig, "CHECK_FOR_UPDATE").await;
        ack_of(&rig, "INSTALL_UPDATE").await;
        until_stopped(&rig).await;

        assert_eq!(
            pushes(&rig, MessageType::UPDATE_PROGRESS),
            vec![
                json!({ "phase": "installing" }),
                json!({ "phase": "failed", "error": "the installer was blocked" })
            ]
        );
    }
}
