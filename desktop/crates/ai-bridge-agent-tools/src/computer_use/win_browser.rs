//! Windows: a browser with an empty profile of its own, for `open … in a separate browser`. It knows
//! none of the user's sign-ins, history or cookies. It stays open when voice control closes, and its
//! profile is deleted the next time voice control works after it was closed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::driver::{DriverResult, Placement, WindowQuery};
use crate::web::browser::find_browser;

const FOLDER: &str = "ai-bridge-browser-";
/// A profile this young may belong to a browser that is still starting.
const YOUNG: Duration = Duration::from_secs(120);

pub(super) fn open(address: Option<&str>) -> DriverResult<String> {
    if let Some(address) = address {
        let web = url::Url::parse(address)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
        if !web {
            return Err(format!("{address:?} is not a web address (https://...)."));
        }
    }
    let program = find_browser().ok_or("Neither Chrome nor Edge is on this computer.")?;
    clean(&std::env::temp_dir());
    let profile = std::env::temp_dir().join(format!("{FOLDER}{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&profile).map_err(|e| format!("The browser has no folder: {e}"))?;
    let child = Command::new(program)
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--new-window",
        ])
        .args(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The browser could not be started: {e}"))?;
    let window = WindowQuery {
        title: None,
        pid: Some(u64::from(child.id())),
        max_elements: 0,
        budget_ms: 0,
    };
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        std::thread::sleep(Duration::from_millis(250));
        match super::win_apps::switch_window(&window, Placement::default()) {
            Ok(title) => return Ok(format!("A separate browser is in front: {title:?}.")),
            Err(reason) if Instant::now() > until => return Err(reason),
            Err(_) => {}
        }
    }
}

/// Deletes the profiles in `folder` whose browser is closed. A running one holds `lockfile`.
pub(super) fn clean(folder: &Path) {
    let old = |path: &PathBuf| {
        let mine = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(FOLDER));
        let young = || {
            path.metadata()
                .and_then(|data| data.created())
                .is_ok_and(|at| at.elapsed().unwrap_or_default() < YOUNG)
        };
        mine && path.is_dir() && !path.join("lockfile").exists() && !young()
    };
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for path in entries.map(|entry| entry.path()).filter(old) {
        let _ = std::fs::remove_dir_all(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_address_is_opened() {
        for address in ["file:///C:/x", "--load-extension=C:/x", "calc.exe"] {
            assert!(open(Some(address)).is_err(), "{address}");
        }
    }

    #[test]
    fn a_young_profile_and_other_folders_stay() {
        let dir = tempfile::tempdir().unwrap();
        for name in [format!("{FOLDER}a"), "other".to_owned()] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        clean(dir.path());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
