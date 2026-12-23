//! What this app run knows of the online servers of the app's own plugins (Context7). Such a server is
//! the same for every chat and answers over the internet, about half a second a question, and a turn
//! asked it five before its first model request. So what it offered is kept for [`FRESH`], and a turn
//! that finds it here sends the server nothing: its connection waits, and the first call starts it and
//! checks that the server still offers the same (`NativeMcp::reconnect`). One that did not answer is
//! left alone for [`QUIET`], so a network that never lets it through costs one message, not each.
//!
//! Only these servers: what a server the user added offers is read again at every turn.
use super::config::{Resolved, Server};
use super::{lock, unauthorized, Connection, Discovered, NativeMcp, Route};
use crate::native::pack;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// How long what a server offered is used without asking it again.
const FRESH: Duration = Duration::from_secs(30 * 60);
/// How long a server that did not answer is not asked again.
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
    until: Instant,
    revision: String,
    /// Its address and the key it was asked with: another key is another question.
    resolved: Resolved,
    known: Known,
}

#[derive(Default)]
pub(super) struct Online(Mutex<HashMap<String, Entry>>);

impl Online {
    fn get(&self, s: &Server, resolved: &Resolved) -> Option<Known> {
        let entries = lock(&self.0);
        let entry = entries.get(&s.id)?;
        (entry.revision == s.revision
            && entry.resolved == *resolved
            && Instant::now() < entry.until)
            .then(|| entry.known.clone())
    }
    fn put(&self, s: &Server, resolved: &Resolved, known: Known) {
        let lasts = match known {
            Known::Offers(_) => FRESH,
            Known::Silent(_) => QUIET,
        };
        lock(&self.0).insert(
            s.id.clone(),
            Entry {
                until: Instant::now() + lasts,
                revision: s.revision.clone(),
                resolved: resolved.clone(),
                known,
            },
        );
    }
    /// As if `by` had passed. A clock that started less than that ago ends everything known.
    #[cfg(test)]
    pub(super) fn age(&self, by: Duration) {
        for entry in lock(&self.0).values_mut() {
            entry.until = entry.until.checked_sub(by).unwrap_or_else(Instant::now);
        }
    }
}

/// Whether this is an online server of one of the app's own plugins.
pub(super) fn is_online(s: &Server, resolved: &Resolved) -> bool {
    matches!(resolved, Resolved::Http { .. }) && pack::is_app_server(&s.id)
}

impl NativeMcp {
    /// Keeps what a server that was just asked offers. Nothing for a server that is not one of these.
    pub(super) fn remember_offer(&self, discovered: &Discovered) {
        let c = &discovered.connection;
        if is_online(&c.server, &c.resolved) {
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
    /// Keeps that a server did not answer. Not when it refused the key, which it says at once and the
    /// user may put right at once, and not again while it is known: the time counts from the last try.
    pub(super) fn remember_silence(&self, s: &Server, error: &str) {
        if !pack::is_app_server(&s.id) || unauthorized(error) {
            return;
        }
        let Ok(resolved) = self.app_resolved(s) else {
            return;
        };
        if is_online(s, &resolved) && self.online.get(s, &resolved).is_none() {
            self.online
                .put(s, &resolved, Known::Silent(error.to_owned()));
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
        let known = (is_online(s, resolved) && !changed)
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
