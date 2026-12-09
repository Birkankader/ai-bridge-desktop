//! Whether the machine is kept from sleeping on its own (`keepAwake` in `settings.js`), and with it
//! the screen from turning off and locking (`keepScreenAwake`).
//!
//! One owner decides and tells the host only when the answer changes (`Host::set_keep_awake`). It is
//! told three things: the queue of every agent's turns (the built-in agent's, Claude Code's, the ACP
//! harnesses'), the built-in agent's own running turns, and the user's choices:
//!
//! * `whileWorking` (the default): while a turn of any agent is in the queue and not finished.
//! * `whileOpen`: for as long as the app runs, which a scheduled message and a paired phone need.
//! * `off`: never.
//!
//! `keepScreenAwake` (off by default) widens the hold to the screen: while the computer is kept
//! awake the display stays on and the screen does not lock on its own, which computer use, a visible
//! browser and a turn left running while the user is away need. It holds nothing by itself.

use super::types::{RuntimeTaskSnapshot, RuntimeTaskState};
use crate::host::{Awake, Host};
use serde_json::Value;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tokio::sync::watch;

/// The settings key of when the computer is kept awake.
pub const KEY: &str = "keepAwake";
/// Its values, as `settings.js` holds them.
pub const VALUES: [&str; 3] = ["whileWorking", "whileOpen", "off"];
/// The settings key of whether a hold also keeps the screen on and unlocked.
pub const SCREEN_KEY: &str = "keepScreenAwake";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    WhileWorking,
    WhileOpen,
    Off,
}

impl Mode {
    /// The value of `keepAwake` in a settings object; a missing or unknown value is the default.
    pub fn from_settings(settings: Option<&Value>) -> Self {
        match settings.and_then(|s| s.get(KEY)).and_then(Value::as_str) {
            Some("whileOpen") => Self::WhileOpen,
            Some("off") => Self::Off,
            _ => Self::WhileWorking,
        }
    }
}

/// The value of `keepScreenAwake` in a settings object: only `true` keeps the screen awake.
pub fn screen_from_settings(settings: Option<&Value>) -> bool {
    settings
        .and_then(|s| s.get(SCREEN_KEY))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

#[derive(Default)]
struct State {
    mode: Mode,
    /// A hold keeps the screen on and unlocked too.
    screen: bool,
    /// A task of the queue that has not finished.
    queue_busy: bool,
    /// Turns of the built-in agent that run, counted by their holds.
    turns: usize,
    /// What the host was last told.
    held: Awake,
}

pub struct KeepAwake {
    host: OnceLock<Arc<dyn Host>>,
    state: Mutex<State>,
    /// Whether an agent works, whatever the user chose about sleep: the office shows it.
    working: watch::Sender<bool>,
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self {
            host: OnceLock::new(),
            state: Mutex::default(),
            working: watch::Sender::new(false),
        }
    }
}

/// Wants the machine awake for as long as it lives.
pub struct AwakeHold(Arc<KeepAwake>);

impl Drop for AwakeHold {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.turns = state.turns.saturating_sub(1);
        self.0.apply(&mut state);
    }
}

impl KeepAwake {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Called under the state's lock, so the host hears every change in the order it happened.
    fn apply(&self, state: &mut State) {
        let working = state.queue_busy || state.turns > 0;
        self.working
            .send_if_modified(|was| std::mem::replace(was, working) != working);
        let on = match state.mode {
            Mode::Off => false,
            Mode::WhileOpen => true,
            Mode::WhileWorking => state.queue_busy || state.turns > 0,
        };
        let want = match (on, state.screen) {
            (false, _) => Awake::Off,
            (true, false) => Awake::Computer,
            (true, true) => Awake::Screen,
        };
        if want == state.held {
            return;
        }
        if let Some(host) = self.host.get() {
            state.held = want;
            host.set_keep_awake(want);
        }
    }

    /// The machine this app runs on. Only the first host counts.
    pub fn set_host(&self, host: Arc<dyn Host>) {
        let _ = self.host.set(host);
        let mut state = self.lock();
        self.apply(&mut state);
    }

    pub fn set_mode(&self, mode: Mode) {
        let mut state = self.lock();
        if state.mode != mode {
            tracing::info!(?mode, "keep awake");
        }
        state.mode = mode;
        self.apply(&mut state);
    }

    /// Whether a hold also keeps the screen on and unlocked.
    pub fn set_screen(&self, screen: bool) {
        let mut state = self.lock();
        if state.screen != screen {
            tracing::info!(screen, "keep the screen awake");
        }
        state.screen = screen;
        self.apply(&mut state);
    }

    /// Both of the user's choices, from the global settings: what a missing or unknown value means is
    /// the default's.
    pub fn set_from_settings(&self, settings: Option<&Value>) {
        let (mode, screen) = (
            Mode::from_settings(settings),
            screen_from_settings(settings),
        );
        let mut state = self.lock();
        if (state.mode, state.screen) != (mode, screen) {
            tracing::info!(?mode, screen, "keep awake");
        }
        state.mode = mode;
        state.screen = screen;
        self.apply(&mut state);
    }

    pub fn mode(&self) -> Mode {
        self.lock().mode
    }

    /// What the host was last told to keep awake.
    pub fn held(&self) -> Awake {
        self.lock().held
    }

    /// Whether a turn of any agent runs now (`true`) or none does, as it changes. The same signal
    /// as `whileWorking`, also while the user chose another mode.
    pub fn watch_working(&self) -> watch::Receiver<bool> {
        self.working.subscribe()
    }

    /// A built-in agent's turn runs until the hold is dropped.
    pub fn hold(self: &Arc<Self>) -> AwakeHold {
        let mut state = self.lock();
        state.turns += 1;
        self.apply(&mut state);
        AwakeHold(Arc::clone(self))
    }

    /// The queue changed. Called under the limiter's lock: it only reads the snapshot.
    pub fn tasks_changed(&self, snapshot: &RuntimeTaskSnapshot) {
        let busy = snapshot.tasks.iter().any(|task| {
            !matches!(
                task.state,
                RuntimeTaskState::Completed
                    | RuntimeTaskState::Cancelled
                    | RuntimeTaskState::Failed
            )
        });
        let mut state = self.lock();
        state.queue_busy = busy;
        self.apply(&mut state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::types::RuntimeTask;
    use crate::testing::{HostCall, RecordingHost};
    use serde_json::json;

    fn snapshot(states: &[RuntimeTaskState]) -> RuntimeTaskSnapshot {
        RuntimeTaskSnapshot {
            limit: 2,
            tasks: states
                .iter()
                .enumerate()
                .map(|(i, state)| RuntimeTask {
                    id: format!("t{i}"),
                    session_id: format!("s{i}"),
                    working_dir: String::new(),
                    state: *state,
                    created_at: 0,
                    user_message_id: None,
                    started_at: None,
                    steering: false,
                    replaced_by: None,
                    error: None,
                    slot_held: None,
                    native: None,
                })
                .collect(),
            changed_task: None,
        }
    }

    const OFF: Awake = Awake::Off;
    const COMPUTER: Awake = Awake::Computer;
    const SCREEN: Awake = Awake::Screen;

    fn calls(host: &RecordingHost) -> Vec<Awake> {
        host.calls()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::SetKeepAwake(awake) => Some(awake),
                _ => None,
            })
            .collect()
    }

    fn rig() -> (Arc<KeepAwake>, Arc<RecordingHost>) {
        let host = Arc::new(RecordingHost::default());
        let awake = Arc::new(KeepAwake::default());
        awake.set_host(host.clone());
        (awake, host)
    }

    #[test]
    fn working_follows_the_queue_and_the_turns_in_every_mode() {
        let (awake, _host) = rig();
        awake.set_mode(Mode::Off);
        let working = awake.watch_working();
        assert!(!*working.borrow());
        let hold = awake.hold();
        assert!(*working.borrow());
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Starting]));
        drop(hold);
        assert!(*working.borrow(), "the queue still has a task");
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Completed]));
        assert!(!*working.borrow());
    }

    #[test]
    fn the_mode_is_read_from_settings_and_defaults_to_while_working() {
        assert_eq!(Mode::from_settings(None), Mode::WhileWorking);
        assert_eq!(Mode::from_settings(Some(&json!({}))), Mode::WhileWorking);
        assert_eq!(
            Mode::from_settings(Some(&json!({ "keepAwake": "nonsense" }))),
            Mode::WhileWorking
        );
        assert_eq!(
            Mode::from_settings(Some(&json!({ "keepAwake": "whileOpen" }))),
            Mode::WhileOpen
        );
        assert_eq!(
            Mode::from_settings(Some(&json!({ "keepAwake": "off" }))),
            Mode::Off
        );
    }

    #[test]
    fn a_turn_of_any_agent_in_the_queue_keeps_the_machine_awake_until_it_finishes() {
        let (awake, host) = rig();
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Starting]));
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Running]));
        awake.tasks_changed(&snapshot(&[
            RuntimeTaskState::Running,
            RuntimeTaskState::Queued,
        ]));
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Waiting]));
        assert_eq!(calls(&host), vec![COMPUTER], "told once, when it began");
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Completed]));
        awake.tasks_changed(&snapshot(&[]));
        assert_eq!(calls(&host), vec![COMPUTER, OFF]);
    }

    #[test]
    fn the_queue_and_the_built_in_turns_count_together() {
        let (awake, host) = rig();
        let hold = awake.hold();
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Running]));
        awake.tasks_changed(&snapshot(&[]));
        assert_eq!(awake.held(), COMPUTER, "the built-in turn still runs");
        drop(hold);
        assert_eq!(calls(&host), vec![COMPUTER, OFF]);
    }

    #[test]
    fn while_open_holds_with_nothing_running_and_off_never_holds() {
        let (awake, host) = rig();
        awake.set_mode(Mode::WhileOpen);
        assert_eq!(calls(&host), vec![COMPUTER]);
        awake.set_mode(Mode::Off);
        let hold = awake.hold();
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Running]));
        assert_eq!(calls(&host), vec![COMPUTER, OFF]);
        awake.set_mode(Mode::WhileWorking);
        assert_eq!(
            calls(&host),
            vec![COMPUTER, OFF, COMPUTER],
            "the running turn counts at once"
        );
        drop(hold);
        awake.tasks_changed(&snapshot(&[]));
        assert_eq!(calls(&host), vec![COMPUTER, OFF, COMPUTER, OFF]);
    }

    #[test]
    fn work_that_began_before_the_host_was_known_is_told_when_it_arrives() {
        let awake = Arc::new(KeepAwake::default());
        let hold = awake.hold();
        let host = Arc::new(RecordingHost::default());
        awake.set_host(host.clone());
        assert_eq!(calls(&host), vec![COMPUTER]);
        drop(hold);
        assert_eq!(calls(&host), vec![COMPUTER, OFF]);
    }

    #[test]
    fn the_screen_is_kept_awake_only_when_the_setting_is_true() {
        assert!(!screen_from_settings(None));
        assert!(!screen_from_settings(Some(&json!({}))));
        assert!(!screen_from_settings(Some(
            &json!({ "keepScreenAwake": "yes" })
        )));
        assert!(!screen_from_settings(Some(
            &json!({ "keepScreenAwake": false })
        )));
        assert!(screen_from_settings(Some(
            &json!({ "keepScreenAwake": true })
        )));
    }

    #[test]
    fn the_screen_widens_a_hold_and_holds_nothing_by_itself() {
        let (awake, host) = rig();
        awake.set_screen(true);
        assert_eq!(calls(&host), Vec::<Awake>::new(), "nothing runs");
        let hold = awake.hold();
        assert_eq!(calls(&host), vec![SCREEN]);
        awake.set_screen(false);
        assert_eq!(
            calls(&host),
            vec![SCREEN, COMPUTER],
            "the computer stays awake"
        );
        awake.set_screen(true);
        drop(hold);
        assert_eq!(calls(&host), vec![SCREEN, COMPUTER, SCREEN, OFF]);
        awake.set_mode(Mode::Off);
        awake.set_mode(Mode::WhileOpen);
        assert_eq!(calls(&host), vec![SCREEN, COMPUTER, SCREEN, OFF, SCREEN]);
    }

    #[test]
    fn both_choices_are_read_from_settings_and_told_once() {
        let (awake, host) = rig();
        awake.set_from_settings(Some(
            &json!({ "keepAwake": "whileOpen", "keepScreenAwake": true }),
        ));
        assert_eq!(calls(&host), vec![SCREEN], "not the computer first");
        assert_eq!(awake.mode(), Mode::WhileOpen);
        awake.set_from_settings(Some(&json!({ "keepAwake": "whileOpen" })));
        awake.set_from_settings(None);
        assert_eq!(calls(&host), vec![SCREEN, COMPUTER, OFF]);
    }
}
