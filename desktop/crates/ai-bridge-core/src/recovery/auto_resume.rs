//! The timed retry after a usage limit: "auto resume".
//!
//! Ports `backend/src/core/features/auto-resume.ts` with its test (`auto-resume.test.ts`), and
//! `AutoResumeStatusPhase` of `shared/scheduled-message.ts`.
//!
//! The scheduler waits until `sendAt` (the provider-reported reset plus the UI's safety margin),
//! then delivers one normal "continue" through the existing send path of the window. No usage
//! service is consulted and no quota availability is claimed. If the limit remains, Claude
//! returns its normal limit response. The hook only checks that the date is one and tells the
//! session the delivery is under way.

use crate::protocol::MessageType;
use crate::scheduled::{kind, HookResult, ScheduleHook, ScheduledMessage, Scheduler};
use crate::sessions::LiveSessions;
use serde_json::{Map, Value};
use std::sync::Arc;

/// Progress of the reported-reset timed retry; no phase guarantees quota availability
/// (`AutoResumeStatusPhase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoResumePhase {
    /// Legacy waiting phase retained for protocol compatibility.
    Retrying,
    /// The scheduled time arrived; a normal continue is being delivered.
    Proceeding,
    /// The local hook or send admission failed; an admission failure retains the reservation.
    Failed,
}

impl AutoResumePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Retrying => "RETRYING",
            Self::Proceeding => "PROCEEDING",
            Self::Failed => "FAILED",
        }
    }
}

/// `AUTO_RESUME_STATUS` (`AutoResumeStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoResumeStatus {
    pub session_id: String,
    pub schedule_id: String,
    pub phase: AutoResumePhase,
    pub attempt: u32,
    pub error: Option<String>,
}

impl AutoResumeStatus {
    /// A failure with its reason (`errorKind` is always `'unknown'`).
    pub fn failed(session_id: &str, schedule_id: &str, error: impl Into<String>) -> Self {
        Self {
            session_id: session_id.to_owned(),
            schedule_id: schedule_id.to_owned(),
            phase: AutoResumePhase::Failed,
            attempt: 1,
            error: Some(error.into()),
        }
    }

    /// The `AUTO_RESUME_STATUS` payload.
    pub fn to_payload(&self) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert("sessionId".into(), self.session_id.clone().into());
        payload.insert("scheduleId".into(), self.schedule_id.clone().into());
        payload.insert("phase".into(), self.phase.as_str().into());
        payload.insert("attempt".into(), self.attempt.into());
        if let Some(error) = &self.error {
            payload.insert("error".into(), error.clone().into());
            payload.insert("errorKind".into(), "unknown".into());
        }
        payload
    }
}

/// What the hook reaches: the push of a status. It may fail (the hook then gives the reservation
/// up and says so).
pub type Broadcast = Arc<dyn Fn(AutoResumeStatus) -> Result<(), String> + Send + Sync>;

/// The pre-send hook of `AUTO_RESUME` reservations (`createAutoResumeHook`).
pub fn create_auto_resume_hook(broadcast: Broadcast) -> ScheduleHook {
    Arc::new(move |message: ScheduledMessage| {
        let broadcast = Arc::clone(&broadcast);
        Box::pin(async move {
            let outcome = if crate::time::millis_from_iso(&message.send_at).is_none() {
                Err("Invalid automatic resume time".to_owned())
            } else {
                broadcast(AutoResumeStatus {
                    session_id: message.session_id.clone(),
                    schedule_id: message.id.clone(),
                    phase: AutoResumePhase::Proceeding,
                    attempt: 1,
                    error: None,
                })
            };
            match outcome {
                Ok(()) => HookResult::proceed(),
                Err(error) => {
                    // The failure is told even when telling the first time is what failed.
                    let _ = broadcast(AutoResumeStatus::failed(
                        &message.session_id,
                        &message.id,
                        error.clone(),
                    ));
                    HookResult::give_up(Some(error))
                }
            }
        })
    })
}

/// Install the local timed retry on the scheduler at startup; this never starts a polling loop
/// (`registerAutoResumeHook`).
pub fn register_auto_resume_hook(scheduler: &Scheduler, sessions: &Arc<LiveSessions>) {
    let sessions = Arc::clone(sessions);
    scheduler.register_hook(
        kind::AUTO_RESUME,
        create_auto_resume_hook(Arc::new(move |status| {
            let session_id = status.session_id.clone();
            sessions.broadcast_to_session(
                &session_id,
                MessageType::AUTO_RESUME_STATUS,
                status.to_payload(),
                None,
            );
            Ok(())
        })),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    fn message() -> ScheduledMessage {
        ScheduledMessage {
            id: "r1".into(),
            session_id: "sess-a".into(),
            send_at: "2026-03-30T10:00:00.000Z".into(),
            message: "continue".into(),
            kind: kind::AUTO_RESUME.into(),
            created_at: "2026-03-30T09:00:00.000Z".into(),
            panel_id: None,
            ..Default::default()
        }
    }

    /// A broadcast that records what it was given; the first `failures` calls fail.
    fn recorder(failures: usize) -> (Broadcast, Arc<Mutex<Vec<Value>>>) {
        let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
        let log = Arc::clone(&seen);
        let broadcast: Broadcast = Arc::new(move |status| {
            let mut log = log.lock().unwrap();
            let failing = log.len() < failures;
            log.push(Value::Object(status.to_payload()));
            if failing {
                Err("local failure".into())
            } else {
                Ok(())
            }
        });
        (broadcast, seen)
    }

    #[tokio::test]
    async fn reports_normal_delivery_without_fabricating_any_quota_result() {
        let (broadcast, seen) = recorder(0);
        let result = create_auto_resume_hook(broadcast)(message()).await;
        assert_eq!(result, HookResult::proceed());
        assert_eq!(
            *seen.lock().unwrap(),
            [
                json!({ "sessionId": "sess-a", "scheduleId": "r1", "phase": "PROCEEDING", "attempt": 1 })
            ]
        );
    }

    #[tokio::test]
    async fn fails_a_malformed_reset_time_instead_of_sending() {
        let (broadcast, seen) = recorder(0);
        let malformed = ScheduledMessage {
            send_at: "invalid".into(),
            ..message()
        };
        let result = create_auto_resume_hook(broadcast)(malformed).await;
        assert_eq!(
            result,
            HookResult::give_up(Some("Invalid automatic resume time".into()))
        );
        assert_eq!(
            *seen.lock().unwrap(),
            [
                json!({ "sessionId": "sess-a", "scheduleId": "r1", "phase": "FAILED", "attempt": 1,
                "error": "Invalid automatic resume time", "errorKind": "unknown" })
            ]
        );
    }

    #[tokio::test]
    async fn treats_an_unexpected_local_error_as_failure_not_as_available_quota() {
        let (broadcast, seen) = recorder(1);
        let result = create_auto_resume_hook(broadcast)(message()).await;
        assert_eq!(result, HookResult::give_up(Some("local failure".into())));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1]["phase"], "FAILED");
        assert_eq!(seen[1]["error"], "local failure");
        assert_eq!(seen[1]["errorKind"], "unknown");
    }
}
