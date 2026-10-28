//! `claude --version`.
//!
//! Ports `getCliVersion` / `probeCliVersion` of `backend/src/core/handlers/getVersion.ts`.
//! Simultaneous tab and update probes share one run ("share concurrent probes"), but a completed
//! version is never cached: the user updates the CLI while About is open, and the next question
//! must see it.
//!
//! The CLI is found through the context's launcher, on the augmented PATH
//! ([`super::context::CliContext`]), and run through the same launch plan as any other start
//! (the Windows quoting rules apply), with the 5 second limit of the Node probe.

use super::context::{CliContext, ExecOptions};
use crate::sysinfo::parse_cli_version;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::OnceCell;

/// `{ timeout: 5000 }`
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

/// Run `claude --version` once. `None` when the CLI cannot be run, exits non-zero, or times out.
pub async fn probe_cli_version(context: &CliContext) -> Option<String> {
    if let Some(path) = context.which() {
        tracing::info!(path = %path.display(), "which claude");
    } else {
        tracing::info!("which claude: (not found)");
    }
    let output = context
        .exec(
            &["--version".to_owned()],
            ExecOptions {
                timeout: Some(VERSION_TIMEOUT),
                ..ExecOptions::default()
            },
        )
        .await
        .ok()?;
    let raw = output.stdout.trim();
    tracing::info!(version = raw, "claude --version");
    parse_cli_version(raw)
}

/// The in-flight version probes, keyed by what makes two probes the same question: the command,
/// its PATH and the config dir.
#[derive(Default)]
pub struct VersionProbes {
    pending: Mutex<HashMap<String, Arc<OnceCell<Option<String>>>>>,
}

impl VersionProbes {
    pub async fn get(&self, context: &CliContext) -> Option<String> {
        let key = context.identity_key();
        let cell = {
            let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            Arc::clone(pending.entry(key.clone()).or_default())
        };
        let version = cell
            .get_or_init(|| async { probe_cli_version(context).await })
            .await
            .clone();
        // Completed: forget it, so the next question runs the CLI again.
        let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        if pending
            .get(&key)
            .is_some_and(|current| Arc::ptr_eq(current, &cell))
        {
            pending.remove(&key);
        }
        version
    }

    /// How many probes are running or waiting to be forgotten.
    pub fn len(&self) -> usize {
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
