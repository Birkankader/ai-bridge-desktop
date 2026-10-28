//! `fake-browser`: a stand-in for Chrome or Edge that starts and never says where it listens, for
//! tests of what happens to a browser that is still starting. It writes its process id to
//! `<--user-data-dir>/fake-browser.pid` (the folder the app gave it as its throwaway profile) and
//! then waits for up to two minutes, so a test that forgets to end it does not leave it for ever.

use std::time::Duration;

fn main() {
    let profile =
        std::env::args().find_map(|arg| arg.strip_prefix("--user-data-dir=").map(str::to_owned));
    if let Some(profile) = profile {
        let _ = std::fs::write(
            std::path::Path::new(&profile).join("fake-browser.pid"),
            std::process::id().to_string(),
        );
    }
    std::thread::sleep(Duration::from_secs(120));
}
