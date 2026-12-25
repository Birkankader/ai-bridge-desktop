//! What this app run knows of the servers of the app's own plugins that offer every chat the same:
//! the online ones (Context7), which answer over the internet, about half a second a question, and a
//! turn asked them five before its first model request; and the programs of the plugin pack that do
//! not depend on the project (Context Mode), which every new chat started before its first request.
//!
//! So what such a server offered is kept, and a turn that finds it here sends the server nothing and
//! starts none: its connection waits, and the first call starts it and checks that the server still
//! offers the same (`NativeMcp::reconnect`). The app asks once when it starts and when the user begins
//! to type ([`NativeMcp::warm`]), so even the first message seldom waits. An online server is asked
//! again after [`FRESH`], beside a turn and never in front of it. One that did not answer is left out
//! and asked again after [`QUIET`], likewise, so a network that never lets it through holds no message.
//!
//! Only these servers: what a server the user added offers is read again at every turn.
use super::config::{Resolved, Server};
use super::{lock, unauthorized, Connection, Discovered, NativeMcp, Route, DISCOVERY};
use crate::native::pack;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, Arc, Mutex},
    time::{Duration, Instant},
};

/// How long after an online server was asked what it offers it is asked again.
const FRESH: Duration = Duration::from_secs(30 * 60);
/// How long after a server did not answer it is asked again.
const QUIET: Duration = Duration::from_secs(10 * 60);

/// What one server offered the last time it was asked.
#[derive(Clone)]
struct Offer {
    routes: Vec<(String, Route, Value)>,
    resources: Vec<Value>,
    catalogue: String,
    resource_catalogue: String,
    protocol: Option<String>,
}

#[derive(Clone)]
enum Known {
    Offers(Box<Offer>),
    Silent(String),
}

/// How a turn gets a server's tools.
pub(super) enum Recalled {
    /// From what is known, with not one request.
    Offers(Discovered),
    /// Not at all: it did not answer a moment ago, for this reason.
    Silent(String),
    /// By asking it, on the connection the chat kept if there is one.
    Ask(Option<Connection>),
}

struct Entry {
    /// When it is asked again. Never for a program of the plugin pack: what it offers changes only
    /// with its version, which is in its revision.
    due: Option<Instant>,
    revision: String,
    /// The address and the key it was asked with: another key is another question. `None` for a
    /// program, which is started with each chat's own id and folder and offers the same.
    asked: Option<Resolved>,
    known: Known,
}
impl Entry {
    fn answers(&self, s: &Server, resolved: &Resolved) -> bool {
        self.revision == s.revision && self.asked == question(resolved)
    }
}

fn question(resolved: &Resolved) -> Option<Resolved> {
    matches!(resolved, Resolved::Http { .. }).then(|| resolved.clone())
}

#[derive(Default)]
pub(super) struct Online {
    entries: Mutex<HashMap<String, Entry>>,
    /// One question at a time to a server: whoever comes while it is asked waits for that answer.
    asking: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Online {
    /// What is known, however long ago it was asked.
    fn get(&self, s: &Server, resolved: &Resolved) -> Option<Known> {
        let entries = lock(&self.entries);
        let entry = entries.get(&s.id)?;
        entry.answers(s, resolved).then(|| entry.known.clone())
    }
    /// Whether the server is to be asked now: nothing is known, or it was asked a while ago.
    fn due(&self, s: &Server, resolved: &Resolved) -> bool {
        lock(&self.entries)
            .get(&s.id)
            .filter(|entry| entry.answers(s, resolved))
            .is_none_or(|entry| entry.due.is_some_and(|due| due <= Instant::now()))
    }
    /// Whether something known was asked a while ago.
    fn any_due(&self) -> bool {
        let now = Instant::now();
        lock(&self.entries)
            .values()
            .any(|entry| entry.due.is_some_and(|due| due <= now))
    }
    fn put(&self, s: &Server, resolved: &Resolved, known: Known) {
        let asked = question(resolved);
        let lasts = match known {
            Known::Offers(_) => asked.is_some().then_some(FRESH),
            Known::Silent(_) => Some(QUIET),
        };
        lock(&self.entries).insert(
            s.id.clone(),
            Entry {
                due: lasts.map(|lasts| Instant::now() + lasts),
                revision: s.revision.clone(),
                asked,
                known,
            },
        );
    }
    pub(super) fn asking(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(lock(&self.asking).entry(id.to_owned()).or_default())
    }
    /// As if `by` had passed. A clock that started less than that ago makes everything due.
    #[cfg(test)]
    pub(super) fn age(&self, by: Duration) {
        for entry in lock(&self.entries).values_mut() {
            entry.due = entry
                .due
                .map(|due| due.checked_sub(by).unwrap_or_else(Instant::now));
        }
    }
}

impl NativeMcp {
    /// Whether this is a server of one of the app's own plugins that offers every chat the same.
    pub(super) fn shared(&self, s: &Server, resolved: &Resolved) -> bool {
        pack::is_app_server(&s.id)
            && match resolved {
                Resolved::Http { .. } => true,
                Resolved::Stdio { .. } => {
                    lock(&self.app).get(&s.id).is_some_and(|app| !app.project)
                }
            }
    }
    /// Asks the app plugins' servers what they offer, each that nobody asked yet or not for a while,
    /// so a turn finds it and does not wait. Nothing is told to a chat; a failure shows in Settings.
    pub(in crate::native) async fn warm(&self) {
        let Ok(_gate) = self.operations.begin() else {
            return;
        };
        let servers = self.app_servers(None, &[]);
        futures_util::future::join_all(servers.iter().map(|s| self.learn(s))).await;
    }
    /// Whether [`Self::warm`] has something to ask again. What nobody asked yet the turn asks itself.
    pub(in crate::native) fn warm_due(&self) -> bool {
        self.online.any_due()
    }
    /// Asks one server, on a connection that serves nobody and ends here.
    pub(super) async fn learn(&self, s: &Server) {
        let Ok((resolved, authorization)) = self.authorize(s, &[]).await else {
            return;
        };
        if !self.shared(s, &resolved) {
            return;
        }
        let asking = self.online.asking(&s.id);
        let _asking = asking.lock().await;
        if !self.online.due(s, &resolved) {
            return;
        }
        let connection = self.open(s, resolved.clone(), authorization.as_deref());
        let deadline = tokio::time::Instant::now() + DISCOVERY;
        let cancel = AtomicBool::new(false);
        match self
            .discover_on(connection, true, s, &[], &cancel, deadline, &mut |_| Ok(()))
            .await
        {
            Ok(mut discovered) => discovered.connection.client.close().await,
            Err(error) => {
                self.remember_silence(s, &resolved, &error);
                self.mark_failed(&s.id, &s.revision, &error);
                pack::record_failure(&s.id, &error);
            }
        }
    }
    /// Keeps what a server that was just asked offers. Nothing for a server that is not one of these.
    pub(super) fn remember_offer(&self, discovered: &Discovered) {
        let c = &discovered.connection;
        if self.shared(&c.server, &c.resolved) {
            let offer = Offer {
                routes: discovered.routes.clone(),
                resources: discovered.resources.clone(),
                catalogue: c.catalogue.clone(),
                resource_catalogue: c.resource_catalogue.clone(),
                protocol: c.client.protocol_version.clone(),
            };
            self.online
                .put(&c.server, &c.resolved, Known::Offers(Box::new(offer)));
        }
    }
    /// Keeps that an online server that was just asked did not answer. Not when it refused the key,
    /// which it says at once and the user may put right at once. A program that did not start is
    /// tried again at the next turn: what stops it is on this computer.
    pub(super) fn remember_silence(&self, s: &Server, resolved: &Resolved, error: &str) {
        if self.shared(s, resolved)
            && matches!(resolved, Resolved::Http { .. })
            && !unauthorized(error)
        {
            self.online
                .put(s, resolved, Known::Silent(error.to_owned()));
        }
    }
    /// What is known of this server, as a turn uses it: its tools on the connection the chat `kept`
    /// when that is one to the same offer, else on one that waits for its first call; or why it sits
    /// this turn out.
    pub(super) fn recall(
        &self,
        s: &Server,
        resolved: &Resolved,
        kept: Option<Connection>,
    ) -> Recalled {
        let changed = kept.as_ref().is_some_and(|c| c.client.catalogue_changed());
        let known = (self.shared(s, resolved) && !changed)
            .then(|| self.online.get(s, resolved))
            .flatten();
        let offer = match known {
            None => return Recalled::Ask(kept),
            Some(Known::Silent(error)) => {
                if let Some(connection) = kept {
                    super::pool::retire(connection);
                }
                return Recalled::Silent(error);
            }
            Some(Known::Offers(offer)) => *offer,
        };
        let same = |c: &Connection| {
            c.server.revision == s.revision
                && c.resolved == *resolved
                && c.catalogue == offer.catalogue
                && c.resource_catalogue == offer.resource_catalogue
        };
        let connection = match kept {
            Some(connection) if same(&connection) => connection,
            other => {
                if let Some(connection) = other {
                    super::pool::retire(connection);
                }
                let mut connection = self.open(s, resolved.clone(), None);
                connection.catalogue = offer.catalogue;
                connection.resource_catalogue = offer.resource_catalogue.clone();
                connection.client.protocol_version = offer.protocol;
                connection.dead = true;
                connection.waiting = true;
                connection
            }
        };
        let routes = offer
            .routes
            .into_iter()
            .map(|(name, mut route, definition)| {
                route.server = s.clone();
                route.client_id = connection.generation.clone();
                (name, route, definition)
            })
            .collect();
        Recalled::Offers(Discovered {
            connection,
            routes,
            resources: offer.resources,
            resource_catalogue: offer.resource_catalogue,
        })
    }
}
