//! Conversation search: find text across the transcripts of one project, or of all of them.
//!
//! Ports `backend/src/core/features/conversation-search.ts` and the search half of
//! `backend/src/core/handlers/conversationTools.ts`.
//!
//! | Module | Ports |
//! |---|---|
//! | [`index`] | `ConversationSearchIndex`: cursors, the page budget, discovery, the small-file cache |
//! | [`entry`] | `contentText`, `indexEntry`, `resultFor`, `entryBytes` |
//! | `fold` | how two texts are compared: no case, and one letter for the Turkish i's |
//! | `lines` | the resumable line reader (`lines`) |
//! | [`fs`] | the `realpath`/`resolve`/`stat` helpers this and `background` share |
//!
//! [`ConversationSearch`] is what [`crate::Services`] holds: the index plus the one search each
//! window has in flight, which is what `CANCEL_CONVERSATION_SEARCH` stops (`active` in the Node
//! handler).

pub mod entry;
pub(crate) mod fold;
pub(crate) mod fs;
pub mod index;
mod lines;

pub use entry::SearchResult;
pub use index::{ConversationSearchIndex, SearchPage, SearchRequest};

use crate::connections::Connections;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Stops a search page from outside (`AbortController`).
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Why a search page failed. The text is what the window shows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SearchError(pub String);

impl SearchError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub(crate) fn cancelled() -> Self {
        Self::new("Search cancelled")
    }
}

impl From<SearchError> for crate::router::HandlerError {
    fn from(error: SearchError) -> Self {
        Self(error.0)
    }
}

struct ActiveSearch {
    id: String,
    token: CancelToken,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// The search service: one index, and each window's search that is running right now.
pub struct ConversationSearch {
    index: Arc<ConversationSearchIndex>,
    active: Mutex<HashMap<String, ActiveSearch>>,
}

/// A window's running search; leaving it removes the entry unless a newer search replaced it.
pub struct ActiveGuard<'a> {
    search: &'a ConversationSearch,
    connection: String,
    id: String,
    token: CancelToken,
}

impl ActiveGuard<'_> {
    /// The token the page runs under; `CANCEL_CONVERSATION_SEARCH` sets it.
    pub fn token(&self) -> CancelToken {
        self.token.clone()
    }
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        let mut active = lock(&self.search.active);
        if active.get(&self.connection).is_some_and(|current| {
            current.id == self.id && Arc::ptr_eq(&current.token.0, &self.token.0)
        }) {
            active.remove(&self.connection);
        }
    }
}

impl ConversationSearch {
    /// A service whose windows' searches are closed when the window goes away (the Node backend
    /// let them idle out; a cursor holds directory listings, so closing them at once is kinder).
    pub fn new(connections: &Connections) -> Arc<Self> {
        let search = Arc::new(Self {
            index: Arc::new(ConversationSearchIndex::new()),
            active: Mutex::new(HashMap::new()),
        });
        let weak = Arc::downgrade(&search);
        connections.on_disconnect(move |connection| {
            if let Some(search) = weak.upgrade() {
                search.release(connection);
            }
        });
        search
    }

    /// A service over an index of the caller's making (tests).
    pub fn with_index(index: Arc<ConversationSearchIndex>) -> Arc<Self> {
        Arc::new(Self {
            index,
            active: Mutex::new(HashMap::new()),
        })
    }

    pub fn index(&self) -> &Arc<ConversationSearchIndex> {
        &self.index
    }

    /// `SEARCH_CONVERSATIONS` starts: a search the window still has running is aborted, and this
    /// one becomes the window's active search.
    pub fn begin(&self, connection: &str, search_id: &str) -> ActiveGuard<'_> {
        let token = CancelToken::new();
        let previous = lock(&self.active).insert(
            connection.to_owned(),
            ActiveSearch {
                id: search_id.to_owned(),
                token: token.clone(),
            },
        );
        if let Some(previous) = previous {
            previous.token.cancel();
        }
        ActiveGuard {
            search: self,
            connection: connection.to_owned(),
            id: search_id.to_owned(),
            token,
        }
    }

    /// `CANCEL_CONVERSATION_SEARCH { searchId }`: abort the window's page in flight when it is
    /// this search's, and close every cursor its pages left open.
    pub fn cancel(&self, connection: &str, search_id: Option<&str>) {
        if let Some(search_id) = search_id {
            if let Some(current) = lock(&self.active).get(connection) {
                if current.id == search_id {
                    current.token.cancel();
                }
            }
            self.index.cancel(connection, Some(search_id));
        }
    }

    /// The window is gone: stop whatever it was searching and close its cursors.
    fn release(&self, connection: &str) {
        if let Some(current) = lock(&self.active).remove(connection) {
            current.token.cancel();
        }
        self.index.cancel(connection, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_search_aborts_the_one_the_window_still_has_running() {
        let service = ConversationSearch::with_index(Arc::new(ConversationSearchIndex::new()));
        let first = service.begin("w", "a");
        let second = service.begin("w", "b");
        assert!(first.token().is_cancelled());
        assert!(!second.token().is_cancelled());
        // Another window is unaffected.
        let other = service.begin("x", "a");
        assert!(!second.token().is_cancelled() && !other.token().is_cancelled());
    }

    #[test]
    fn cancel_names_the_search_it_stops() {
        let service = ConversationSearch::with_index(Arc::new(ConversationSearchIndex::new()));
        let running = service.begin("w", "a");
        service.cancel("w", Some("other"));
        assert!(!running.token().is_cancelled());
        service.cancel("w", None);
        assert!(!running.token().is_cancelled());
        service.cancel("w", Some("a"));
        assert!(running.token().is_cancelled());
    }

    #[test]
    fn a_finished_search_leaves_no_entry_and_never_removes_a_newer_one() {
        let service = ConversationSearch::with_index(Arc::new(ConversationSearchIndex::new()));
        let first = service.begin("w", "a");
        let second = service.begin("w", "b");
        drop(first);
        assert!(lock(&service.active).contains_key("w"));
        drop(second);
        assert!(lock(&service.active).is_empty());
    }

    #[test]
    fn a_closed_window_stops_its_search() {
        let connections = Connections::new();
        let service = ConversationSearch::new(&connections);
        connections.add("w");
        let running = service.begin("w", "a");
        connections.remove("w");
        assert!(running.token().is_cancelled());
    }
}
