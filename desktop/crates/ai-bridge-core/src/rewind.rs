//! The rewinds that are running: `claude --resume <id> --rewind-files <uuid>`, one process per
//! `REWIND_CODE` (see `handlers/rewind.rs`).
//!
//! A rewind writes the project's files back to an earlier state. The installer of an app update ends
//! the process, and with it the CLI that is half way through that, which leaves the files half
//! rewound. So a running rewind is work that makes an install wait ([`crate::app_update::busy_reason`]
//! names it `rewind`, and no "Install anyway" gives it up), and no rewind starts while an install is
//! going ahead ([`crate::app_update::InstallGate`]).
//!
//! The registration is a [`GatedRuns`]: [`GatedRuns::begin`] looks at the gate **and** registers the
//! rewind under the lock that [`GatedRuns::in_flight`] reads, so a rewind either is registered before
//! the gate goes up (the busy check, which comes after the gate, sees it and the install stops) or
//! sees the gate up and is refused. There is no moment in between. The writes to the CLI's MCP
//! configuration use the same type ([`crate::mcp::McpServices::config_writes`]).

use crate::app_update::{GatedRun, GatedRuns};

/// The rewinds in flight, and the installing gate they must not start under.
pub type RewindRuns = GatedRuns;

/// One rewind that is running. Dropping it ends the registration.
pub type RewindRun<'a> = GatedRun<'a>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_update::InstallGate;

    /// The rewind's registration is the generic one, wired to the gate the way `Services` does.
    #[test]
    fn a_rewind_is_counted_and_refused_while_the_gate_is_up() {
        let runs = RewindRuns::new();
        let gate = InstallGate::default();
        runs.set_install_gate(&gate);
        let run: RewindRun<'_> = runs.begin().expect("no install is going ahead");
        assert_eq!(runs.in_flight(), 1);
        gate.raise();
        assert_eq!(runs.begin().err(), Some("An update is being installed."));
        assert_eq!(runs.in_flight(), 1, "a refused rewind is not counted");
        drop(run);
        assert_eq!(runs.in_flight(), 0);
    }
}
