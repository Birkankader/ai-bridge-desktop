//! The connection registry.
//!
//! A connection is one window: the window label plays the role of the former WebSocket connection
//! id and of its `panelId` (ADR section 3). A window is connected from its first `ipc_message`
//! until it is destroyed.
//!
//! Ported from the connection bookkeeping in `backend/src/ws/connection-manager.ts`
//! (`addConnection`, `removeConnection`, the focus stack behind `PANEL_FOCUSED`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// The window label.
pub type ConnectionId = String;

type DisconnectHook = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientRecord {
    /// `navigator.userAgent` as reported by `CLIENT_INFO`.
    pub user_agent: Option<String>,
}

#[derive(Default)]
struct State {
    clients: HashMap<ConnectionId, ClientRecord>,
    /// Panels in focus order, most recent last; only live panels are kept.
    focus_stack: Vec<String>,
}

#[derive(Default)]
pub struct Connections {
    state: Mutex<State>,
    hooks: Mutex<Vec<DisconnectHook>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Connections {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a connection. Returns true when it was not connected before.
    pub fn add(&self, id: &str) -> bool {
        match lock(&self.state).clients.entry(id.to_owned()) {
            std::collections::hash_map::Entry::Occupied(_) => false,
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(ClientRecord::default());
                true
            }
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        lock(&self.state).clients.contains_key(id)
    }

    pub fn count(&self) -> usize {
        lock(&self.state).clients.len()
    }

    pub fn ids(&self) -> Vec<ConnectionId> {
        let mut ids: Vec<_> = lock(&self.state).clients.keys().cloned().collect();
        ids.sort();
        ids
    }

    pub fn client(&self, id: &str) -> Option<ClientRecord> {
        lock(&self.state).clients.get(id).cloned()
    }

    /// Remember the user agent a window reported (`CLIENT_INFO`).
    pub fn set_user_agent(&self, id: &str, user_agent: &str) {
        if let Some(record) = lock(&self.state).clients.get_mut(id) {
            record.user_agent = Some(user_agent.to_owned());
        }
    }

    /// The user agent of the most recently focused live window, else of any window.
    pub fn user_agent(&self) -> Option<String> {
        let state = lock(&self.state);
        state
            .focus_stack
            .iter()
            .rev()
            .find_map(|id| state.clients.get(id).and_then(|c| c.user_agent.clone()))
            .or_else(|| state.clients.values().find_map(|c| c.user_agent.clone()))
    }

    /// `PANEL_FOCUSED`: this panel is now the one in front.
    pub fn set_last_focused(&self, panel_id: &str) {
        let mut state = lock(&self.state);
        let live: Vec<String> = state
            .focus_stack
            .iter()
            .filter(|id| id.as_str() != panel_id && state.clients.contains_key(*id))
            .cloned()
            .collect();
        state.focus_stack = live;
        state.focus_stack.push(panel_id.to_owned());
    }

    /// The most recently focused panel that is still connected.
    pub fn last_focused(&self) -> Option<String> {
        let state = lock(&self.state);
        state
            .focus_stack
            .iter()
            .rev()
            .find(|id| state.clients.contains_key(*id))
            .cloned()
    }

    /// Run `hook(connection_id)` whenever a connection goes away (cancel logins, drop watchers).
    pub fn on_disconnect(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        lock(&self.hooks).push(Arc::new(hook));
    }

    /// Forget a connection and run the disconnect hooks. Returns false when it was not connected.
    pub fn remove(&self, id: &str) -> bool {
        let removed = {
            let mut state = lock(&self.state);
            let removed = state.clients.remove(id).is_some();
            let live: Vec<String> = state
                .focus_stack
                .iter()
                .filter(|panel| state.clients.contains_key(*panel))
                .cloned()
                .collect();
            state.focus_stack = live;
            removed
        };
        if removed {
            let hooks: Vec<DisconnectHook> = lock(&self.hooks).clone();
            for hook in hooks {
                hook(id);
            }
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_window_is_connected_once_until_it_is_removed() {
        let connections = Connections::new();
        assert!(connections.add("main"));
        assert!(!connections.add("main"));
        assert!(connections.contains("main"));
        assert_eq!(connections.count(), 1);
        assert!(connections.remove("main"));
        assert!(!connections.remove("main"));
        assert!(!connections.contains("main"));
    }

    #[test]
    fn disconnect_hooks_run_once_per_removed_connection() {
        let connections = Connections::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        connections.on_disconnect(move |id| {
            assert_eq!(id, "w1");
            seen.fetch_add(1, Ordering::SeqCst);
        });
        connections.add("w1");
        connections.remove("w1");
        connections.remove("w1");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn focus_follows_the_most_recent_live_panel() {
        let connections = Connections::new();
        connections.add("a");
        connections.add("b");
        connections.set_last_focused("a");
        connections.set_last_focused("b");
        assert_eq!(connections.last_focused().as_deref(), Some("b"));
        // The panel focused before the one that just died becomes the top again.
        connections.remove("b");
        assert_eq!(connections.last_focused().as_deref(), Some("a"));
        connections.remove("a");
        assert_eq!(connections.last_focused(), None);
    }

    #[test]
    fn focusing_the_same_panel_twice_keeps_one_entry() {
        let connections = Connections::new();
        connections.add("a");
        connections.add("b");
        connections.set_last_focused("a");
        connections.set_last_focused("b");
        connections.set_last_focused("a");
        connections.remove("a");
        assert_eq!(connections.last_focused().as_deref(), Some("b"));
    }

    #[test]
    fn the_user_agent_comes_from_the_focused_window_first() {
        let connections = Connections::new();
        connections.add("a");
        connections.add("b");
        connections.set_user_agent("a", "UA-a");
        connections.set_user_agent("b", "UA-b");
        connections.set_last_focused("b");
        assert_eq!(connections.user_agent().as_deref(), Some("UA-b"));
        connections.remove("b");
        assert_eq!(connections.user_agent().as_deref(), Some("UA-a"));
    }
}
