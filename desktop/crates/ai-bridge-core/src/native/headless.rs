//! One built-in agent turn with no window, for `ai-bridge-agent-tools run`. Same data folder, same
//! journal and the same loop as a chat in the app; the only differences are that nobody can answer a card
//! (see `NativeRuntime::set_unattended`) and that the chat's writer lock is held for the whole run, so
//! the app and this process never write one journal at the same time.
use super::{goal, Turn};
use crate::Services;
use std::path::Path;

/// What the model reads when a card it raised is declined.
const NOBODY_THERE: &str = "This is a headless run with no window, so nobody can approve this and it was declined. Do not ask again. Finish what you can without it, and say at the end what was left undone and why.";

pub struct HeadlessTurn {
    pub cwd: String,
    pub session: String,
    /// The chat already exists; a new one that fails before its first record leaves nothing behind.
    pub resume: bool,
    pub mode: Option<String>,
    pub prompt: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HeadlessError {
    /// The command line asked for something that cannot be: a chat that is not there.
    Usage(String),
    /// The turn could not run, or it stopped with an error.
    Failed(String),
}

impl Services {
    /// Runs one turn in the chat of `task` and answers how its last turn ended. The events reach the
    /// window `connection` through the sink, like those of any other chat.
    pub async fn run_headless(
        &self,
        connection: &str,
        task: HeadlessTurn,
    ) -> Result<String, HeadlessError> {
        use HeadlessError::{Failed, Usage};
        let HeadlessTurn {
            cwd,
            session,
            resume,
            mode,
            prompt,
        } = task;
        let store = &self.native.store;
        if resume && !store.exists(&cwd, &session) {
            return Err(Usage(format!("No built-in chat {session} in this folder.")));
        }
        store.directory(&cwd, &session).map_err(Usage)?;
        self.native.set_unattended(NOBODY_THERE);
        let writer = store.hold(&cwd, &session).map_err(Failed)?;
        let result = async {
            if resume {
                store.ensure_root(&cwd, &session)?;
                let records = store.read(&cwd, &session)?;
                if goal::current(&records).is_some_and(|goal| goal.working()) {
                    return Err("This chat is working on a goal, and the app goes on with it by itself. Pause or clear the goal first.".to_owned());
                }
            }
            let roots = self.roots_of(&cwd, &session).await?;
            self.connections.add(connection);
            self.sessions.subscribe(connection, &session, Some(&cwd));
            let turn = Turn {
                session_id: session.clone(),
                working_dir: cwd.clone(),
                content: prompt,
                attachments: vec![],
                message_id: uuid::Uuid::new_v4().to_string(),
                mode,
                roots,
                operation: None,
                goal: None,
                origin: None,
            };
            self.native.execute(turn, "headless").await?;
            let records = store.read(&cwd, &session)?;
            let status = records
                .iter()
                .rev()
                .find(|record| record["event"]["type"] == "turn_ended")
                .and_then(|record| record["event"]["status"].as_str())
                .unwrap_or("unknown")
                .to_owned();
            Ok(status)
        }
        .await;
        drop(writer);
        if result.is_err() && !resume {
            remove_if_never_started(store.directory(&cwd, &session).ok().as_deref());
        }
        result.map_err(Failed)
    }
}

/// A first turn refused before its first record (no provider, say) must not leave an empty chat.
fn remove_if_never_started(directory: Option<&Path>) {
    let Some(directory) = directory else {
        return;
    };
    let empty =
        std::fs::metadata(directory.join("journal.jsonl")).map_or(true, |file| file.len() == 0);
    if empty {
        let _ = std::fs::remove_dir_all(directory);
    }
}
