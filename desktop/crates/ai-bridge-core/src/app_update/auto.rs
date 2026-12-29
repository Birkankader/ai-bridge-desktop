//! The automatic install: AI Bridge installs the update a check found by itself, at a moment
//! nobody is using it, and the windows come back where they were (`Host::save_window_state`).
//!
//! The banner offers an update and the person often never clicks it. With the global setting
//! `autoInstallUpdates` on (the default) the app does it for them:
//!
//! * **Idle** means two things at once, for [`IDLE_AFTER`]: nobody has used a window (each page
//!   reports a key, a click, a wheel turn or a pointer move with `REPORT_USER_ACTIVITY`, at most once
//!   a minute, and a paired device's page does the same), and no work has run that the installer
//!   would cut off. Work is everything that makes a click on Install wait ([`busy_reason`]), the
//!   background tasks included, which an automatic install never gives up, and two kinds of work a
//!   click does not wait for: a review of a pull request that the Board runs, and a program running
//!   in a shell of the terminal panel (anything below the shell that is not a shell itself, such as a
//!   dev server; [`crate::terminal::programs`]).
//! * **A tick** every [`TICK`] looks ([`auto_tick`]): it samples the work (the person's use arrives as
//!   it happens), asks the feed again when the last question is [`RECHECK_EVERY`] old, so an app that
//!   runs for days still learns of a release, and starts the install once everything has been quiet
//!   for long enough.
//! * **The install** is the one a click starts (`start_install`, its six steps in `mod.rs`), with one
//!   difference at its last look (step 3): an automatic install also stops when the person came back
//!   while it downloaded, or one of the two extra kinds of work started. It then stops quietly with
//!   `UPDATE_PROGRESS { phase: 'postponed' }`: the banner offers the update again, the download is
//!   kept, and the next idle moment installs at once.
//! * **A failure** is told as any failed install is (`phase: 'failed'`), and the next automatic try
//!   waits [`RETRY_AFTER`].
//!
//! Everything here is in memory: a restart starts the clocks again.

use super::{busy_reason, start, InstallStart, Mode};
use crate::services::Services;
use serde_json::Value;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

/// The global setting that switches the automatic install off. On unless the user turned it off.
pub const AUTO_INSTALL_KEY: &str = "autoInstallUpdates";

/// How long nobody may have used a window, and no work may have run, before an update is installed.
pub const IDLE_AFTER: Duration = Duration::from_secs(15 * 60);

/// How often the automatic install looks.
pub const TICK: Duration = Duration::from_secs(60);

/// How often the feed is asked again while the automatic install is on.
pub const RECHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);

/// How long the automatic install waits after one of its tries failed.
pub const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// The clocks of the automatic install.
#[derive(Debug, Clone, Copy)]
pub(super) struct Clocks {
    /// The last time a window reported the person's use (the start of the run before any).
    pub used: Instant,
    /// The last tick that found work running (the start of the run before any).
    pub worked: Instant,
    /// The last time the feed was asked (the start of the run before any: the start-up check is
    /// the first question of a run).
    pub checked: Instant,
    /// When an automatic try last failed.
    pub failed: Option<Instant>,
}

impl Clocks {
    pub fn new(now: Instant) -> Self {
        Self {
            used: now,
            worked: now,
            checked: now,
            failed: None,
        }
    }

    /// How long nothing has happened, at `now`.
    fn quiet(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.used.max(self.worked))
    }
}

/// What one tick of the automatic install found (tests read it; the loop only logs it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoStep {
    /// The setting is off, or this build has no update feed.
    Off,
    /// An install is running already.
    Installing,
    /// Work is running that the installer would cut off.
    Working(Work),
    /// No check has found an update.
    NothingToInstall,
    /// The last automatic try failed less than [`RETRY_AFTER`] ago.
    FailedRecently,
    /// Something happened less than [`IDLE_AFTER`] ago.
    NotIdleYet,
    /// The install began.
    Started,
}

/// The work that keeps an automatic install from starting, or makes it stop at its last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// What makes a click on Install wait, as [`super::BusyReason`] names it.
    Busy(&'static str),
    /// The Board is reviewing a pull request.
    PullRequestReview,
    /// A program runs in a shell of the terminal panel.
    Terminal,
}

/// Start the ticks. The loop holds the services weakly and ends with them; the handle is for tests.
pub fn spawn(services: &Arc<Services>, tick: Duration) -> JoinHandle<()> {
    let services: Weak<Services> = Arc::downgrade(services);
    tokio::spawn(async move {
        let mut last = None;
        loop {
            tokio::time::sleep(tick).await;
            let Some(services) = services.upgrade() else {
                return;
            };
            if !services.app_updates.configured() {
                tracing::debug!("no update feed in this build, so no automatic install");
                return;
            }
            let step = auto_tick(&services, Instant::now()).await;
            // One line per change, not one a minute.
            if last != Some(step) {
                tracing::debug!(?step, "automatic update install");
                last = Some(step);
            }
        }
    })
}

/// One look of the automatic install, at `now` (see the module docs).
pub async fn auto_tick(services: &Arc<Services>, now: Instant) -> AutoStep {
    let updates = &services.app_updates;
    if !updates.configured() || !auto_install_enabled(services).await {
        return AutoStep::Off;
    }
    if updates.is_installing() {
        return AutoStep::Installing;
    }
    let due = now.saturating_duration_since(updates.clocks().checked) >= RECHECK_EVERY;
    if due {
        updates.clocks().checked = now;
        // A failure costs nothing: the next question is another RECHECK_EVERY away, and Settings
        // shows the reason.
        if let Err(error) = updates.check().await {
            tracing::warn!(%error, "the periodic update check failed");
        }
    }
    if let Some(work) = work_in_the_way(services).await {
        updates.clocks().worked = now;
        return AutoStep::Working(work);
    }
    if updates.announced().is_none() {
        return AutoStep::NothingToInstall;
    }
    let clocks = *updates.clocks();
    if clocks
        .failed
        .is_some_and(|failed| now.saturating_duration_since(failed) < RETRY_AFTER)
    {
        return AutoStep::FailedRecently;
    }
    if clocks.quiet(now) < IDLE_AFTER {
        return AutoStep::NotIdleYet;
    }
    match start(services, Mode::Automatic { since: now }) {
        InstallStart::Started => {
            tracing::info!("AI Bridge has been idle; installing the update");
            AutoStep::Started
        }
        InstallStart::AlreadyRunning => AutoStep::Installing,
        InstallStart::Busy(reason) => {
            updates.clocks().worked = now;
            AutoStep::Working(Work::Busy(reason.as_str()))
        }
        InstallStart::NothingToInstall => AutoStep::NothingToInstall,
        InstallStart::NotConfigured => AutoStep::Off,
    }
}

/// `autoInstallUpdates` from the global settings; anything but `false` means on.
async fn auto_install_enabled(services: &Services) -> bool {
    let settings = services.settings.read_file().await;
    settings.get(AUTO_INSTALL_KEY) != Some(&Value::Bool(false))
}

/// The work an automatic install must not cut off, if any is running: what makes a click wait
/// (background tasks never given up), a pull request the Board reviews or explains, a program in a
/// shell of the terminal panel or a command of the user's there. The shells are looked at last: it is the one look that asks the system.
pub(super) async fn work_in_the_way(services: &Services) -> Option<Work> {
    if let Some(reason) = busy_reason(services, false) {
        return Some(Work::Busy(reason.as_str()));
    }
    if services.atlassian_reviews.reviewing() > 0
        || services.atlassian_explanations.explaining() > 0
        || services.change_explanations.explaining() > 0
    {
        return Some(Work::PullRequestReview);
    }
    if services.terminals.runs_command() {
        return Some(Work::Terminal);
    }
    let shells = services.terminals.shell_pids();
    if !shells.is_empty() && crate::terminal::programs::running_in(&shells).await > 0 {
        return Some(Work::Terminal);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quiet_time_runs_from_whichever_happened_last() {
        let start = Instant::now();
        let mut clocks = Clocks::new(start);
        let later = start + Duration::from_secs(600);
        assert_eq!(clocks.quiet(later), Duration::from_secs(600));
        clocks.used = start + Duration::from_secs(100);
        clocks.worked = start + Duration::from_secs(300);
        assert_eq!(clocks.quiet(later), Duration::from_secs(300));
        // A clock ahead of `now` (a report that raced the tick) is no quiet at all.
        assert_eq!(clocks.quiet(start), Duration::ZERO);
    }

    #[test]
    fn the_timings_are_a_quarter_of_an_hour_a_minute_four_hours_and_an_hour() {
        assert_eq!(IDLE_AFTER, Duration::from_secs(900));
        assert_eq!(TICK, Duration::from_secs(60));
        assert_eq!(RECHECK_EVERY, Duration::from_secs(14_400));
        assert_eq!(RETRY_AFTER, Duration::from_secs(3_600));
    }
}
