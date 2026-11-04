//! The connections a chat keeps between its turns, so a server keeps what it knows and a turn does
//! not pay for its start. A connection here serves nobody: it is taken out by the chat's next turn,
//! which checks it against the launch grant, the config revision and the sign-in before it uses it,
//! and it ends when the chat is deleted, after [`IDLE_LIMIT`] without a turn, or with the app.
use super::{lock, Connection};
use crate::mcp::client::ServerRequestHandler;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::time::Instant;

/// How long a chat with no turn keeps its servers running.
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How many chats keep servers at once. Beyond it the one left alone longest gives them up.
const MAX_CHATS: usize = 8;

/// Answers no server request. What a kept connection has while it belongs to no turn.
pub(super) struct NoServerRequests;
#[async_trait::async_trait]
impl ServerRequestHandler for NoServerRequests {
    async fn handle(&self, _request: Value) -> Option<Value> {
        None
    }
}

struct Parked {
    connections: BTreeMap<String, Connection>,
    since: Instant,
    timer: Option<tokio::task::AbortHandle>,
}
impl Parked {
    fn stop_timer(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

pub(super) struct Pool {
    chats: Mutex<HashMap<String, Parked>>,
    idle_limit: Mutex<Duration>,
}
impl Default for Pool {
    fn default() -> Self {
        Self {
            chats: Mutex::default(),
            idle_limit: Mutex::new(IDLE_LIMIT),
        }
    }
}

impl Pool {
    #[cfg(test)]
    pub(super) fn set_idle_limit(&self, limit: Duration) {
        *lock(&self.idle_limit) = limit;
    }
    pub(super) fn servers(&self, chat: &str) -> Vec<String> {
        lock(&self.chats)
            .get(chat)
            .map(|parked| parked.connections.keys().cloned().collect())
            .unwrap_or_default()
    }
    pub(super) fn take(&self, chat: &str, server: &str) -> Option<Connection> {
        let mut chats = lock(&self.chats);
        let parked = chats.get_mut(chat)?;
        let connection = parked.connections.remove(server);
        if parked.connections.is_empty() {
            parked.stop_timer();
            chats.remove(chat);
        }
        connection
    }
    pub(super) fn take_chat(&self, chat: &str) -> Vec<Connection> {
        let Some(mut parked) = lock(&self.chats).remove(chat) else {
            return vec![];
        };
        parked.stop_timer();
        parked.connections.into_values().collect()
    }
    /// Every server some chat keeps a connection to.
    pub(super) fn kept_servers(&self) -> Vec<String> {
        let mut servers = lock(&self.chats)
            .values()
            .flat_map(|parked| parked.connections.keys().cloned())
            .collect::<Vec<_>>();
        servers.sort();
        servers.dedup();
        servers
    }
    pub(super) fn take_server(&self, server: &str) -> Vec<Connection> {
        let mut chats = lock(&self.chats);
        let mut taken = vec![];
        for parked in chats.values_mut() {
            taken.extend(parked.connections.remove(server));
            if parked.connections.is_empty() {
                parked.stop_timer();
            }
        }
        chats.retain(|_, parked| !parked.connections.is_empty());
        taken
    }
    pub(super) fn drain(&self) -> Vec<Connection> {
        let mut chats = lock(&self.chats);
        let mut taken = vec![];
        for (_, mut parked) in chats.drain() {
            parked.stop_timer();
            taken.extend(parked.connections.into_values());
        }
        taken
    }
    /// A chat's turn is over and these wait for the next one. Whatever else of the chat is still
    /// here, its idle time starts again now. Two turns of one chat cannot share a connection, so a
    /// second one for the same server has no use.
    pub(super) fn park(self: &Arc<Self>, chat: &str, connections: Vec<Connection>) {
        let mut surplus = vec![];
        {
            let mut chats = lock(&self.chats);
            if connections.is_empty() && !chats.contains_key(chat) {
                return;
            }
            let parked = chats.entry(chat.to_owned()).or_insert_with(|| Parked {
                connections: BTreeMap::new(),
                since: Instant::now(),
                timer: None,
            });
            for connection in connections {
                let id = connection.server.id.clone();
                surplus.extend(parked.connections.insert(id, connection));
            }
            parked.since = Instant::now();
            parked.stop_timer();
            let since = parked.since;
            parked.timer = Some(self.idle_timer(chat.to_owned(), since));
            while chats.len() > MAX_CHATS {
                let Some(oldest) = chats
                    .iter()
                    .min_by_key(|(_, parked)| parked.since)
                    .map(|(chat, _)| chat.clone())
                else {
                    break;
                };
                if let Some(mut parked) = chats.remove(&oldest) {
                    parked.stop_timer();
                    surplus.extend(parked.connections.into_values());
                }
            }
        }
        for connection in surplus {
            retire(connection);
        }
    }
    fn idle_timer(self: &Arc<Self>, chat: String, since: Instant) -> tokio::task::AbortHandle {
        let pool: Weak<Self> = Arc::downgrade(self);
        let limit = *lock(&self.idle_limit);
        tokio::spawn(async move {
            tokio::time::sleep(limit).await;
            let Some(pool) = pool.upgrade() else {
                return;
            };
            let expired = {
                let mut chats = lock(&pool.chats);
                // A later turn of the chat started the clock again.
                if chats.get(&chat).is_some_and(|parked| parked.since == since) {
                    chats.remove(&chat)
                } else {
                    None
                }
            };
            if let Some(parked) = expired {
                for connection in parked.connections.into_values() {
                    retire(connection);
                }
            }
        })
        .abort_handle()
    }
}

/// Ends a connection without making anyone wait for it. Without a runtime to do it on, dropping it
/// ends the process.
pub(super) fn retire(mut connection: Connection) {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(async move {
            connection.client.close().await;
        });
    }
}
