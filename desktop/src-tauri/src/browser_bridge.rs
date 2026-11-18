//! Windows setup for the tab bridge. Opening Settings only inspects local files.
//! The installed app registers its native host on launch and can repair it from Settings.
use ai_bridge_core::host::{BridgeBrowser, BrowserBridgeSetup, HostError, HostResult};
use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WRITE},
    RegKey,
};

const BROWSERS: [BridgeBrowser; 2] = [BridgeBrowser::Chrome, BridgeBrowser::Edge];
const HOST: &str = "com.birkankader.ai_bridge_tab";

fn assets(install: &Path) -> Option<PathBuf> {
    let folder = install.join("browser-bridge");
    (install.join("ai-bridge-agent-tools.exe").is_file()
        && folder.join("native-host.json").is_file()
        && folder.join("manifest.json").is_file())
    .then_some(folder)
}

fn vendor(browser: BridgeBrowser) -> &'static str {
    match browser {
        BridgeBrowser::Chrome => r"Google\Chrome",
        BridgeBrowser::Edge => r"Microsoft\Edge",
    }
}

fn executable(browser: BridgeBrowser) -> Option<PathBuf> {
    let name = match browser {
        BridgeBrowser::Chrome => "chrome.exe",
        BridgeBrowser::Edge => "msedge.exe",
    };
    let app_path = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}");
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Ok(key) = RegKey::predef(hive).open_subkey(&app_path) {
            if let Ok(path) = key.get_value::<String, _>("") {
                let path = PathBuf::from(path.trim_matches('"'));
                if path.is_absolute() && path.is_file() {
                    return Some(path);
                }
            }
        }
    }
    [
        "LOCALAPPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
    ]
    .iter()
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .map(|folder| folder.join(vendor(browser)).join("Application").join(name))
    .find(|path| path.is_absolute() && path.is_file())
}

fn register(root: &RegKey, browser: BridgeBrowser, manifest: &Path) -> io::Result<()> {
    let key = format!(r"Software\{}\NativeMessagingHosts\{HOST}", vendor(browser));
    // Chromium checks the 32-bit view first, including in a 64-bit browser.
    if root
        .open_subkey_with_flags(&key, KEY_READ | KEY_WOW64_32KEY)
        .and_then(|key| key.get_value::<std::ffi::OsString, _>(""))
        .is_ok_and(|current| Path::new(&current) == manifest)
    {
        return Ok(());
    }
    root.create_subkey_with_flags(key, KEY_WRITE | KEY_WOW64_32KEY)?
        .0
        .set_value("", &manifest.as_os_str())
}

pub fn register_installed(install: &Path) -> io::Result<()> {
    if let Some(folder) = assets(install) {
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let manifest = folder.join("native-host.json");
        // Attempt both registrations even when one browser's key is locked by policy.
        let [chrome, edge] = BROWSERS.map(|browser| register(&root, browser, &manifest));
        chrome.and(edge)?;
    }
    Ok(())
}

pub fn setup(install: &Path) -> BrowserBridgeSetup {
    let Some(folder) = assets(install) else {
        return BrowserBridgeSetup::default();
    };
    BrowserBridgeSetup {
        folder: Some(folder),
        browsers: BROWSERS
            .into_iter()
            .filter(|browser| executable(*browser).is_some())
            .collect(),
    }
}

pub fn open_setup(install: &Path, browser: BridgeBrowser) -> HostResult<()> {
    let folder = assets(install).ok_or_else(|| {
        HostError::Rejected("The browser bridge is missing from this installation.".into())
    })?;
    let program = executable(browser)
        .ok_or_else(|| HostError::Rejected("Could not find the selected browser.".into()))?;
    register(
        &RegKey::predef(HKEY_CURRENT_USER),
        browser,
        &folder.join("native-host.json"),
    )
    .map_err(|e| HostError::Failed(format!("Could not register the browser bridge: {e}")))?;
    let url = match browser {
        BridgeBrowser::Chrome => "chrome://extensions/",
        BridgeBrowser::Edge => "edge://extensions/",
    };
    let mut child = Command::new(program)
        .arg(url)
        .spawn()
        .map_err(|e| HostError::Failed(e.to_string()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_bridge_registers_and_repairs_only_its_own_manifest() {
        use winreg::enums::RegDisposition;
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let scratch = format!(r"Software\ai-bridge-bridge-test-{}", uuid::Uuid::new_v4());
        let (root, disposition) = user.create_subkey(&scratch).unwrap();
        assert_eq!(disposition, RegDisposition::REG_CREATED_NEW_KEY);
        let old = Path::new(r"C:\Old\browser-bridge\native-host.json");
        let moved = Path::new(r"C:\Apps\AI Bridge\browser-bridge\native-host.json");
        for browser in BROWSERS {
            register(&root, browser, old).unwrap();
            register(&root, browser, moved).unwrap();
            register(&root, browser, moved).unwrap();
            let path = format!(r"Software\{}\NativeMessagingHosts\{HOST}", vendor(browser));
            let key = root
                .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_32KEY)
                .unwrap();
            assert_eq!(
                key.get_value::<std::ffi::OsString, _>("").unwrap(),
                moved.as_os_str()
            );
        }
        drop(root);
        user.delete_subkey_all(scratch).unwrap();
        let missing = tempfile::tempdir().unwrap();
        assert!(setup(missing.path()).folder.is_none());
        register_installed(missing.path()).unwrap();
    }
}
