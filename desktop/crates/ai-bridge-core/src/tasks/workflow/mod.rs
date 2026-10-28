//! Background tasks the CLI runs for a session - dynamic workflows, background Bash commands,
//! backgrounded Agents - and how the UI learns about them.
//!
//! Ports `backend/src/core/features/workflow-tracker.ts` and `backend/src/shared/workflow.ts`:
//!
//! * [`WorkflowProgressTracker`] - live: fed with the CLI's stdout events, pushes `WORKFLOW_PROGRESS`.
//! * [`reconstruct_workflow_tasks`] - on reload: rebuilds the tasks from the persisted transcript and
//!   the runtime's files, sent by `LOAD_SESSION`.
//! * [`types`] - the payload.

mod parse;
mod reconstruct;
pub mod tracker;
pub mod types;

pub use reconstruct::reconstruct_workflow_tasks;
pub use tracker::{Broadcast, WorkflowProgressTracker};
pub use types::{
    AgentStatus, BackgroundTaskType, WorkflowAgent, WorkflowPhase, WorkflowStatus, WorkflowTask,
    WorkflowUsage,
};
