//! Whether the machine is kept from sleeping on its own (`keepAwake` in `settings.js`).
//!
//! One owner decides and tells the host only when the answer changes (`Host::set_keep_awake`). It is
//! told three things: the queue of every agent's turns (the built-in agent's, Claude Code's, the ACP
//! harnesses'), the built-in agent's own running turns, and the user's choice:
//!
//! * `whileWorking` (the default): while a turn of any agent is in the queue and not finished.
//! * `whileOpen`: for as long as the app runs, which a scheduled message and a paired phone need.
//! * `off`: never.

use super::types::{RuntimeTaskSnapshot, RuntimeTaskState};
use crate::host::Host;
use serde_json::Value;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// The settings key.
pub const KEY: &str = "keepAwake";
/// Its values, as `settings.js` holds them.
pub const VALUES: [&str; 3] = ["whileWorking", "whileOpen", "off"];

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

#[derive(Default)]
struct State {
    mode: Mode,
    /// A task of the queue that has not finished.
    queue_busy: bool,
    /// Turns of the built-in agent that run, counted by their holds.
    turns: usize,
    /// What the host was last told.
    held: bool,
}

#[derive(Default)]
pub struct KeepAwake {
    host: OnceLock<Arc<dyn Host>>,
    state: Mutex<State>,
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
        let want = match state.mode {
            Mode::Off => false,
            Mode::WhileOpen => true,
            Mode::WhileWorking => state.queue_busy || state.turns > 0,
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

    pub fn mode(&self) -> Mode {
        self.lock().mode
    }

    /// Whether the host was last told to keep the machine awake.
    pub fn held(&self) -> bool {
        self.lock().held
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

    fn calls(host: &RecordingHost) -> Vec<bool> {
        host.calls()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::SetKeepAwake(on) => Some(on),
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
        assert_eq!(calls(&host), vec![true], "told once, when it began");
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Completed]));
        awake.tasks_changed(&snapshot(&[]));
        assert_eq!(calls(&host), vec![true, false]);
    }

    #[test]
    fn the_queue_and_the_built_in_turns_count_together() {
        let (awake, host) = rig();
        let hold = awake.hold();
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Running]));
        awake.tasks_changed(&snapshot(&[]));
        assert!(awake.held(), "the built-in turn still runs");
        drop(hold);
        assert_eq!(calls(&host), vec![true, false]);
    }

    #[test]
    fn while_open_holds_with_nothing_running_and_off_never_holds() {
        let (awake, host) = rig();
        awake.set_mode(Mode::WhileOpen);
        assert_eq!(calls(&host), vec![true]);
        awake.set_mode(Mode::Off);
        let hold = awake.hold();
        awake.tasks_changed(&snapshot(&[RuntimeTaskState::Running]));
        assert_eq!(calls(&host), vec![true, false]);
        awake.set_mode(Mode::WhileWorking);
        assert_eq!(
            calls(&host),
            vec![true, false, true],
            "the running turn counts at once"
        );
        drop(hold);
        awake.tasks_changed(&snapshot(&[]));
        assert_eq!(calls(&host), vec![true, false, true, false]);
    }

    #[test]
    fn work_that_began_before_the_host_was_known_is_told_when_it_arrives() {
        let awake = Arc::new(KeepAwake::default());
        let hold = awake.hold();
        let host = Arc::new(RecordingHost::default());
        awake.set_host(host.clone());
        assert_eq!(calls(&host), vec![true]);
        drop(hold);
        assert_eq!(calls(&host), vec![true, false]);
    }
}
