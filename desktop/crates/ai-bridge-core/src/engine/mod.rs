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
        turn: Turn,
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
                self.native.execute(turn, task_id).await.map(|()| true)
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
    pub fn answer_permission(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        approved: bool,
        session: bool,
    ) -> Option<Result<(), String>> {
        self.native.active(id).then(|| {
            self.native
                .answer_scoped(id, run, request, call, approved, session)
        })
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
                "Native models are configured in the global provider profile between turns.".into(),
            );
        }
        Ok(self.chat.send_set_model_to_process(id, model).await)
    }
    pub async fn shutdown_session(&self, id: &str) {
        self.native.compaction.shutdown(&self.native, id).await;
        if let Some(process) = self.sessions.take_process(id) {
            process.terminate().await;
        }
    }
    pub fn shutdown(&self) {
        self.native.stop_all();
    }
}
pub fn capabilities(runtime: &str) -> Value {
    let native = runtime == "native";
    json!({"streaming":true,"read":true,"search":true,"edit":true,"command":true,"history":true,"stop":true,"modelSwitch":!native,"rewind":true,"fork":true,"compaction":true,"mcp":true,"delegation":true,"attachments":!native})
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
