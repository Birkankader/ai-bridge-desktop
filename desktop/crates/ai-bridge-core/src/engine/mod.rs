//! Runtime selection seam: recorded conversations always keep the engine that owns their data.
use crate::{
    chat::ChatDriver,
    native::{NativeRuntime, Turn},
    sessions::LiveSessions,
};
use crate::{harness::sessions::resolve_session_harness, sessions::SessionLocations, Services};
use serde_json::{json, Value};
use std::sync::Arc;

/// The common session operations. The CLI still owns its streaming lifecycle; native owns its
/// in-process loop. Neither implementation is translated into the other's process protocol.
pub struct Engine {
    chat: Arc<ChatDriver>,
    native: Arc<NativeRuntime>,
    sessions: Arc<LiveSessions>,
}
pub enum TurnStart<'a> {
    Native {
        turn: Box<Turn>,
        task_id: &'a str,
    },
    External {
        session_id: &'a str,
        text: &'a str,
        attachments: Option<&'a [Value]>,
    },
}
impl Engine {
    pub fn new(
        chat: Arc<ChatDriver>,
        native: Arc<NativeRuntime>,
        sessions: Arc<LiveSessions>,
    ) -> Arc<Self> {
        Arc::new(Self {
            chat,
            native,
            sessions,
        })
    }
    pub async fn start_turn(&self, start: TurnStart<'_>) -> Result<bool, String> {
        match start {
            TurnStart::Native { turn, task_id } => {
                self.native.execute(*turn, task_id).await.map(|()| true)
            }
            TurnStart::External {
                session_id,
                text,
                attachments,
            } => self
                .chat
                .send_message_to_process(session_id, text, attachments, false, None)
                .await
                .map_err(|e| e.0),
        }
    }
    pub async fn stop_session(&self, id: &str) {
        if self.native.stop(id) {
            return;
        }
        self.chat.cancel_api_recovery(id);
        if self.sessions.get_process(id).is_some() && !self.chat.send_interrupt_to_process(id).await
        {
            self.chat.kill_session_tree(id);
        }
    }
    pub(crate) fn answer_permission(
        &self,
        id: &str,
        answer: crate::native::PermissionAnswer<'_>,
    ) -> Option<Result<(), String>> {
        self.native
            .active(id)
            .then(|| self.native.answer_with_fields(id, answer))
    }
    /// The answers to a built-in chat's `ask_user` question. `None` for a chat with no native turn.
    pub(crate) fn answer_question(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        answers: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<Result<(), String>> {
        self.native
            .active(id)
            .then(|| self.native.answer_question(id, run, request, call, answers))
    }
    /// The plan the user approved on a built-in chat's `propose_task_plan` card, as the card left it.
    /// `None` for a chat with no native turn or a request that is not a plan.
    pub(crate) fn answer_task_plan(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        plan: &serde_json::Value,
    ) -> Option<Result<(), String>> {
        if !self.native.active(id) {
            return None;
        }
        self.native.answer_task_plan(id, run, request, call, plan)
    }
    /// The choice on a built-in chat's `offer_new_chat` card: with `move_it`, what the window sends
    /// as the new chat's first message. `None` for a chat with no native turn or a request that is
    /// not an offer.
    pub(crate) fn answer_offer(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        move_it: bool,
    ) -> Option<Result<Option<serde_json::Value>, String>> {
        if !self.native.active(id) {
            return None;
        }
        self.native.answer_offer(id, run, request, call, move_it)
    }
    pub async fn set_permission_mode(&self, id: &str, mode: &str) -> bool {
        if self.native.active(id) {
            self.native.set_mode(id, mode)
        } else {
            self.chat
                .send_set_permission_mode_to_process(id, mode)
                .await
        }
    }
    pub async fn set_model(
        &self,
        id: &str,
        model: Option<&str>,
        runtime: &str,
    ) -> Result<bool, String> {
        if runtime == "native" || self.native.active(id) {
            return Err(
                "A native chat's model is chosen from the composer's model picker (SET_NATIVE_MODEL).".into(),
            );
        }
        Ok(self.chat.send_set_model_to_process(id, model).await)
    }
    pub async fn shutdown_session(&self, id: &str) {
        // The chat's supervised background processes end with it (delete or shutdown).
        if !self.native.processes.stop_session(id).is_empty() {
            self.native.push_processes(id);
        }
        self.native.compaction.shutdown(&self.native, id).await;
        if let Some(process) = self.sessions.take_process(id) {
            process.terminate().await;
        }
    }
    pub fn shutdown(&self) {
        self.native.stop_all();
    }
}
/// What a runtime's chats can do. `rewind` and `fork` say whether the menu's Rewind and Branch would
/// run: `REWIND_CODE` and `FORK_SESSION` refuse an OpenCode, DeepSeek or Codex conversation, whose
/// history and edits live in the agent's own session, so those runtimes answer false.
pub fn capabilities(runtime: &str) -> Value {
    let branches = !crate::harness::is_acp_harness(runtime);
    json!({"streaming":true,"read":true,"search":true,"edit":true,"command":true,"history":true,"stop":true,"modelSwitch":true,"rewind":branches,"fork":branches,"compaction":true,"mcp":true,"delegation":true,"attachments":runtime!="native"})
}
/// The one native capability table: the chat catalogue and `GET_ENGINE_CAPABILITIES` share it.
pub fn native_capabilities(image_input: bool) -> Value {
    let mut capabilities = capabilities("native");
    // Text files are always attachable; images follow the profile's own flag (the composer reads
    // that separately). The welcome text and tooltip use `attachments`, so it must be true.
    capabilities["attachments"] = json!(true);
    capabilities["images"] = json!(image_input);
    capabilities
}
pub async fn resolve_session(services: &Services, cwd: &str, id: &str) -> String {
    if services.native.store.exists(cwd, id) {
        return "native".into();
    }
    let settings = services.settings.read_merged(Some(cwd)).await;
    let locations = SessionLocations::for_request(services, Some(cwd)).await;
    resolve_session_harness(
        &locations,
        cwd,
        id,
        settings
            .settings
            .get("harness")
            .unwrap_or(&serde_json::Value::Null),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answers match what the handlers run: `REWIND_CODE` and `FORK_SESSION` refuse a harness
    /// conversation; the built-in agent and Claude Code do both.
    #[test]
    fn rewind_and_fork_are_offered_only_where_they_run() {
        for runtime in ["native", "claude"] {
            assert_eq!(capabilities(runtime)["rewind"], true, "{runtime}");
            assert_eq!(capabilities(runtime)["fork"], true, "{runtime}");
        }
        for runtime in ["opencode", "deepseek", "codex"] {
            assert_eq!(capabilities(runtime)["rewind"], false, "{runtime}");
            assert_eq!(capabilities(runtime)["fork"], false, "{runtime}");
        }
        assert_eq!(native_capabilities(false)["rewind"], true);
        assert_eq!(native_capabilities(false)["fork"], true);
    }
}
