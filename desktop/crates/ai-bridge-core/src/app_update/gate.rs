//! The installing gate: while it is up, nothing new may start that the installer would cut off.
//!
//! [`crate::app_update::start_install`] raises it just before it looks for running work for the
//! last time, and lowers it only when the install does not go ahead (work turned up after all, the
//! installer could not start). On a successful hand-over it stays up: the process is going away.
//!
//! The gate is one flag that every service shares. Each service that starts work looks at it **in
//! the same critical section that registers the work**, under the lock that the busy check
//! ([`crate::app_update::busy_reason`]) reads the same registration through:
//!
//! * the task queue refuses a turn (`SEND_MESSAGE`, a held message) under the queue's lock, and the
//!   busy check reads the queue under that lock;
//! * the CLI updater checks after it has the update lock, which the busy check tries;
//! * the harness installer and the MCP sign-in check where they add their run to the registry the
//!   busy check reads;
//! * a file rewind (`REWIND_CODE`) and a write to the CLI's MCP configuration (`claude mcp add-json`,
//!   `remove`, `logout`) register in a [`GatedRuns`] ([`crate::rewind::RewindRuns`],
//!   [`crate::mcp::McpServices::config_writes`]), which looks at the gate under the lock the busy
//!   check reads its count through.
//!
//! So a start either registers before the gate goes up (the busy check then sees it and the install
//! stops) or sees the gate up and is refused. There is no moment in between. Handlers look first
//! as well, only to answer before they have changed anything (a window subscribed, a workspace
//! mapped); that look is a courtesy, the one in the critical section is the guarantee.
//!
//! **What the gate does not close.** Two starts look at the gate only at the door of their handler
//! and register nothing the busy check reads:
//!
//! * `PREWARM_SESSION` starts an *idle* CLI. One that passed the gate just before it went up can
//!   still start it afterwards. Nothing is lost by that: it has no turn and has written nothing.
//!   `restart_core` ends the CLIs that exist and cancels the starts that are under way, and a warm
//!   CLI that comes up after it is stopped by the installer when it replaces the app.
//! * `SEND_CONTROL_REQUEST`, when it starts a CLI the same way, or writes a side question to a live
//!   one that passed the door just before the gate went up. The side question is a model call that
//!   no file depends on; cutting it off costs one answer. (The gate lets through, on a live session,
//!   only the subtypes that change or read state; see `handlers::chat`.)
//!
//! Both are the cost of not holding the registry's lock across a spawn; neither can leave anything
//! half done on disk.
//!
//! **What the gate does not hold back, on purpose.** The probes that only read: `claude --version`
//! (`cli_version`) and the `initialize` request of `GET_CLI_CONFIG`. They are short, write nothing,
//! and are not counted: cutting one off costs the answer, nothing on disk.
//!
//! A refusal is an ordinary error answer of the message that was refused, with the text
//! [`INSTALLING`] and `reason: 'updateInstalling'` ([`refusal_fields`]).

use serde_json::{Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// What a refused start says, and what a check made during an install answers.
pub const INSTALLING: &str = "An update is being installed.";

/// The `reason` of the answer to a message that the gate refused.
pub const UPDATE_INSTALLING_REASON: &str = "updateInstalling";

/// The flag. Cheap to clone; every clone is the same gate.
#[derive(Clone, Default, Debug)]
pub struct InstallGate(Arc<AtomicBool>);

impl InstallGate {
    /// Nothing new may start from now on.
    pub fn raise(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// The install does not go ahead: work may start again.
    pub fn lower(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    pub fn is_up(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// The gate as a service holds it: unset (never up) until [`crate::Services`] hands it over, so a
/// service built on its own, as the tests do, behaves as it did before the gate.
#[derive(Default, Debug)]
pub struct GateSlot(OnceLock<InstallGate>);

impl GateSlot {
    /// Share `gate` with the service. Only the first call counts.
    pub fn set(&self, gate: &InstallGate) {
        let _ = self.0.set(gate.clone());
    }

    pub fn is_up(&self) -> bool {
        self.0.get().is_some_and(InstallGate::is_up)
    }
}

/// The runs of one kind of work that the installer would cut off, and the installing gate they must
/// not start under.
///
/// The two meet here, in one critical section, the way they do for the other work the installer would
/// cut off (the queue, the CLI update, the harness install, the MCP sign-in): [`GatedRuns::begin`]
/// looks at the gate **and** registers the run under the lock that [`GatedRuns::in_flight`] reads.
/// A run therefore either is registered before the gate goes up (the busy check, which comes after
/// the gate, sees it and the install stops) or sees the gate up and is refused. There is no moment in
/// between.
///
/// A rewind (a CLI writing the project's files back) and a write to the CLI's configuration (a CLI
/// that edits `~/.claude.json` or a project's `.mcp.json`) each have one: the installer would end
/// the process, and with it the CLI half way through the write.
#[derive(Default)]
pub struct GatedRuns {
    running: Arc<Mutex<usize>>,
    gate: GateSlot,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl GatedRuns {
    pub fn new() -> Self {
        Self::default()
    }

    /// Share the installing gate (see [`InstallGate`]).
    pub fn set_install_gate(&self, gate: &InstallGate) {
        self.gate.set(gate);
    }

    /// Register a run that is about to start its CLI, or refuse it because an update is being
    /// installed (`Err` carries the text of the refusal). The registration lasts as long as the
    /// returned [`GatedRun`] lives: a run that panics, or whose request is dropped, ends it.
    ///
    /// The gate is looked at under the lock that [`GatedRuns::in_flight`] reads (see the type's
    /// docs).
    pub fn begin(&self) -> Result<GatedRun<'_>, &'static str> {
        let mut running = lock(&self.running);
        if self.gate.is_up() {
            return Err(INSTALLING);
        }
        *running += 1;
        Ok(GatedRun { runs: self })
    }

    /// Owned registration for asynchronous work that outlives its admitting handler.
    pub fn begin_owned(&self) -> Result<OwnedGatedRun, &'static str> {
        let mut running = lock(&self.running);
        if self.gate.is_up() {
            return Err(INSTALLING);
        }
        *running += 1;
        Ok(OwnedGatedRun(Arc::clone(&self.running)))
    }
    /// How many runs are going.
    pub fn in_flight(&self) -> usize {
        *lock(&self.running)
    }
}

/// One run that is going. Dropping it ends the registration.
#[must_use = "a run is registered only while its GatedRun is held"]
pub struct GatedRun<'a> {
    runs: &'a GatedRuns,
}

impl Drop for GatedRun<'_> {
    fn drop(&mut self) {
        let mut running = lock(&self.runs.running);
        *running = running.saturating_sub(1);
    }
}

pub struct OwnedGatedRun(Arc<Mutex<usize>>);
impl Drop for OwnedGatedRun {
    fn drop(&mut self) {
        let mut running = lock(&self.0);
        *running = running.saturating_sub(1);
    }
}

/// The payload of the `ACK` that refuses a message because an update is being installed.
pub fn refusal_fields() -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("status".into(), "error".into());
    fields.insert("error".into(), INSTALLING.into());
    fields.insert("reason".into(), UPDATE_INSTALLING_REASON.into());
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gate_is_down_until_raised_and_every_clone_is_the_same_gate() {
        let gate = InstallGate::default();
        let clone = gate.clone();
        assert!(!gate.is_up());
        gate.raise();
        assert!(clone.is_up());
        clone.lower();
        assert!(!gate.is_up());
    }

    #[test]
    fn a_slot_nobody_filled_is_never_up_and_a_filled_one_follows_the_gate() {
        let slot = GateSlot::default();
        assert!(!slot.is_up());
        let gate = InstallGate::default();
        slot.set(&gate);
        assert!(!slot.is_up());
        gate.raise();
        assert!(slot.is_up());
        // Only the first gate counts.
        slot.set(&InstallGate::default());
        assert!(slot.is_up());
    }

    fn runs_with_gate() -> (GatedRuns, InstallGate) {
        let runs = GatedRuns::new();
        let gate = InstallGate::default();
        runs.set_install_gate(&gate);
        (runs, gate)
    }

    #[test]
    fn a_run_is_counted_from_its_begin_to_the_drop_of_its_registration() {
        let (runs, _gate) = runs_with_gate();
        assert_eq!(runs.in_flight(), 0);
        let first = runs.begin().expect("no install is going ahead");
        let second = runs.begin().expect("two runs can go at once");
        assert_eq!(runs.in_flight(), 2);
        drop(first);
        assert_eq!(runs.in_flight(), 1);
        drop(second);
        assert_eq!(runs.in_flight(), 0);
    }

    #[test]
    fn a_run_is_refused_while_the_gate_is_up_and_leaves_no_trace() {
        let (runs, gate) = runs_with_gate();
        gate.raise();
        assert_eq!(runs.begin().err(), Some("An update is being installed."));
        assert_eq!(runs.in_flight(), 0, "a refused run is not counted");
        gate.lower();
        assert!(
            runs.begin().is_ok(),
            "once the install is given up, runs start again"
        );
    }

    /// The gate going up does not end a run that began before it: the busy check, which comes after
    /// the gate, must still see it.
    #[test]
    fn a_run_that_began_before_the_gate_stays_counted_while_the_gate_is_up() {
        let (runs, gate) = runs_with_gate();
        let run = runs.begin().unwrap();
        gate.raise();
        assert_eq!(runs.in_flight(), 1);
        assert!(runs.begin().is_err());
        drop(run);
        assert_eq!(runs.in_flight(), 0);
    }

    #[test]
    fn a_run_that_panics_is_not_left_counted() {
        let (runs, _gate) = runs_with_gate();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _run = runs.begin().unwrap();
            panic!("the run blew up");
        }));
        assert!(result.is_err());
        assert_eq!(runs.in_flight(), 0);
    }

    #[test]
    fn without_a_gate_a_run_always_begins() {
        // A service built on its own, as a test does, behaves as it did before the gate.
        let runs = GatedRuns::new();
        assert!(runs.begin().is_ok());
    }

    #[test]
    fn two_kinds_of_run_share_the_gate_but_not_the_count() {
        let gate = InstallGate::default();
        let (rewinds, writes) = (GatedRuns::new(), GatedRuns::new());
        rewinds.set_install_gate(&gate);
        writes.set_install_gate(&gate);
        let _write = writes.begin().unwrap();
        assert_eq!((rewinds.in_flight(), writes.in_flight()), (0, 1));
        gate.raise();
        assert!(rewinds.begin().is_err() && writes.begin().is_err());
    }

    #[test]
    fn the_refusal_names_the_update_and_carries_a_reason() {
        assert_eq!(
            Value::Object(refusal_fields()),
            serde_json::json!({
                "status": "error",
                "error": "An update is being installed.",
                "reason": "updateInstalling"
            })
        );
    }
}
