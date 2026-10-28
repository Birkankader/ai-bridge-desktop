//! Recovery and timing: what keeps a conversation going when the API fails or a limit has to be
//! waited out. This is R3d of ADR section 9.3.
//!
//! | Module | Ports (`backend/src/...`) |
//! |---|---|
//! | [`api_failure`] | `shared/api-failure.ts` (`classifyApiFailure`), `core/features/api-recovery.ts` (`readApiFailure`, the retry constants) |
//! | [`api_recovery`] | `core/features/api-recovery.ts` (`ApiRecovery`) |
//! | [`auto_resume`] | `core/features/auto-resume.ts`, `shared/scheduled-message.ts` (`AutoResumeStatusPhase`) |
//! | [`driver`] | the `sessionRecovery` half of `core/claude-process.ts`: `getSessionRecovery`, `cancelApiRecovery`, and the closures `ensureClaudeProcess` handed `ApiRecovery` |
//!
//! The scheduled messages the auto-resume belongs to are [`crate::scheduled`]. The handlers that
//! sit on top of both are `handlers/scheduled.rs` (`scheduleMessage.ts`), `handlers/rewind.rs`
//! (`rewindCode.ts`, `forkSession.ts`) and `handlers/restart.rs` (`restartBackend.ts`).
//!
//! # How a failed turn is recovered
//!
//! ```text
//! the CLI's events -> ApiRecovery::observe          a failure envelope is remembered
//! the turn's result -> ApiRecovery::result          true: the turn is held, its queue slot stays
//!                        |
//!                        +- Effect::Status(waiting) -> API_RECOVERY_STATUS to the session
//!                        +- Effect::Arm             -> the driver sleeps, then ApiRecovery::fire
//!                                                      -> Dispatch: ensure the CLI, write the prompt
//! the CLI's exit -> ApiRecovery::exit_before_read   true: the prompt was dispatched and nothing since
//!                                                    shows the CLI read it; it is armed again (0 ms)
//! ```

pub mod api_failure;
pub mod api_recovery;
pub mod auto_resume;
pub mod driver;

pub use api_failure::{
    classify_api_failure, read_api_failure, transient_retry_delay, ApiFailure, ApiFailureKind,
};
pub use api_recovery::{
    ApiRecovery, Dispatch, Effect, Lost, RecoveryPhase, RecoveryPrompt, RecoveryStatus,
    MAX_OUTPUT_ATTEMPTS, MAX_UNREAD_RESENDS,
};
pub use auto_resume::{register_auto_resume_hook, AutoResumePhase, AutoResumeStatus};
