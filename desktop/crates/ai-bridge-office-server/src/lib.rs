//! The AI Bridge office server (docs/desktop/OFFICE.md): who is at their desk, and a daily token
//! leaderboard that shows a client only its own name.
//!
//! The binary in `main.rs` only reads the command line and starts `run`; everything else is here so
//! tests can start a real server in-process.

pub mod admin;
pub mod auth;
pub mod board;
pub mod campaigns;
pub mod catalog;
pub mod chat;
pub mod config;
pub mod foosball;
pub mod moderation;
pub mod music;
pub mod organization;
pub mod pets;
pub mod protocol;
pub mod roam;
pub mod scene;
pub mod server;
pub mod snow;
pub mod songs;
pub mod state;
pub mod store;

use std::sync::Arc;

use tokio::net::TcpListener;
use tracing::{info, warn};

pub use server::{serve, Office};

/// Opens the office, listens and serves until Ctrl-C (or SIGTERM on Unix), then saves. The error is
/// a reason the server could not start or could not save at the end.
pub async fn run(config: config::Config) -> Result<(), String> {
    let secret = config.admin.resolve()?;
    // Said before anything else: a file that still holds the password itself is the one thing here
    // someone has to act on.
    let replaced = secret.as_ref().and_then(|secret| {
        let file = secret.file.as_ref()?;
        Some((file.clone(), secret.replaced.clone()?))
    });
    let catalog = catalog::Catalog::built_in(config.price_percent);
    let office = Arc::new(Office::open(&config.data, secret)?.with_catalog(catalog));
    match replaced {
        Some((file, Ok(()))) => info!(
            file = %file.display(),
            "the admin password file held the password itself; it now holds only its salted hash"
        ),
        Some((file, Err(e))) => warn!(
            file = %file.display(),
            "the admin password file still holds the password itself: its salted hash could not be written ({e})"
        ),
        None => {}
    }
    {
        let state = office.state();
        info!(
            file = %office.file().display(),
            people = state.people_count(),
            items = state.catalog().items().len(),
            price_percent = config.price_percent,
            "opened the office"
        );
    }
    if office.has_admin_password() {
        info!(
            "admin page: opens after a login with the admin password (/admin/login), from anywhere"
        );
    } else {
        info!("admin page: no admin password set, so it opens only from this machine (a loopback peer)");
        info!("admin page: behind a reverse proxy on this machine every peer looks local; set a password there");
    }
    let listener = TcpListener::bind(&config.listen)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", config.listen))?;
    match listener.local_addr() {
        Ok(address) => info!(%address, version = env!("CARGO_PKG_VERSION"), "listening"),
        Err(e) => warn!("listening, address unknown: {e}"),
    }
    let saved = serve(office, listener, shutdown_signal()).await;
    match &saved {
        Ok(()) => info!("stopped; the office is saved"),
        Err(e) => warn!("stopped; {e}"),
    }
    saved
}

/// Completes on Ctrl-C, or on SIGTERM on Unix (what a service manager sends). A signal that cannot
/// be listened for never completes, rather than stopping the server at once.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
