//! Being asked to stop.

/// Resolves when the process is asked to stop: Ctrl+C everywhere, and on POSIX `SIGINT`,
/// `SIGTERM` (what the app sends the helper's process group when it closes a chat) and `SIGHUP`
/// (the terminal or the session that started it went away).
pub async fn stop_requested() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let term = signal(SignalKind::terminate());
        let hangup = signal(SignalKind::hangup());
        match (term, hangup) {
            (Ok(mut term), Ok(mut hangup)) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                    _ = hangup.recv() => {}
                }
            }
            _ => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    // The signals a helper is stopped with must be caught: without a handler they end the
    // process on the spot, and an agent in a group of its own is left running.
    #[tokio::test]
    async fn sigterm_and_sighup_resolve_it_instead_of_ending_the_process() {
        for signal in [libc::SIGTERM, libc::SIGHUP] {
            let stopped = tokio::spawn(stop_requested());
            // The handlers are installed when the future first runs.
            tokio::time::sleep(Duration::from_millis(100)).await;
            // SAFETY: a signal to this very process, whose handler is installed above.
            assert_eq!(unsafe { libc::kill(libc::getpid(), signal) }, 0);
            tokio::time::timeout(Duration::from_secs(5), stopped)
                .await
                .expect("the stop was not noticed")
                .unwrap();
        }
    }
}
