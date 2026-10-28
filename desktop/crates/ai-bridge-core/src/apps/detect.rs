//! Finding the editors and terminals installed on this machine.
//!
//! Ports `backend/src/core/features/{detectEditors,detectTerminals}.ts` and
//! `appDetection/{resolveApp,resolveWindows}.ts` with their tests. For each catalog entry the
//! resolver of the current platform returns the launch path of the installed application, or
//! nothing:
//!
//! * **macOS**: a bundle-id to `.app` inventory built once by reading each bundle's `Info.plist`
//!   (`defaults read`; Spotlight is not used, it returns nothing on machines with indexing turned
//!   off), then the conventional install folders by app name;
//! * **Linux**: the first of the entry's binaries found on `PATH`;
//! * **Windows editors**: the uninstall registry (the registry itself, not `reg query`), with the
//!   JetBrains version-combination keys of the last two years, newest first, and the Toolbox
//!   entries; **Windows terminals**: known executable paths, then `where`.
//!
//! The platform is a parameter so every branch runs on every host in the tests.
//!
//! Differences from Node, none visible in the result on a machine the Node version handled:
//! the registry is read directly, Linux looks `PATH` up in process, executable paths with `..`
//! are normalized the way `path.join` did, and a JetBrains Toolbox entry is matched to its product
//! by `DisplayName` and `Publisher` (Node returned the first Toolbox entry for every JetBrains
//! product).

use super::catalog::{
    terminal_catalog, EditorCatalogEntry, Hive, LinuxDetection, MacDetection, RegistryKey,
    TerminalCatalogEntry, WindowsDetection, WindowsPathDetection, EDITOR_CATALOG,
};
use super::probes::{AppProbes, OsProbes};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::OnceCell;

/// The operating system the platform-dependent code is written for. Passed explicitly so every
/// branch is testable on one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

impl Os {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// An installed editor. `name` is both the label and the value stored in `openFilesWith`;
/// `path` is the launch target (an executable, or a macOS `.app` bundle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorInfo {
    pub id: String,
    pub name: String,
    pub path: String,
}

impl EditorInfo {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "path": self.path })
    }
}

/// An installed terminal. `name` is both the label and the value stored in `terminalApp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalInfo {
    pub id: String,
    pub name: String,
    pub path: String,
    pub is_default: bool,
}

impl TerminalInfo {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "path": self.path, "isDefault": self.is_default })
    }
}

/// Detects installed applications through [`AppProbes`].
pub struct AppDetector {
    probes: Arc<dyn AppProbes>,
    os: Os,
    year: fn() -> i32,
    /// Built once: bundle id (lowercase) to `.app` path.
    mac_inventory: OnceCell<HashMap<String, String>>,
}

impl AppDetector {
    /// The real machine.
    pub fn native() -> Self {
        Self::new(Arc::new(OsProbes), Os::current())
    }

    pub fn new(probes: Arc<dyn AppProbes>, os: Os) -> Self {
        Self {
            probes,
            os,
            year: current_year,
            mac_inventory: OnceCell::new(),
        }
    }

    /// Pin "this year" (the JetBrains version-combination keys start from it).
    pub fn with_year(mut self, year: fn() -> i32) -> Self {
        self.year = year;
        self
    }

    // -----------------------------------------------------------------------------------
    // Editors and terminals
    // -----------------------------------------------------------------------------------

    /// `detectInstalledEditors`: the catalog entries that resolve, in catalog order.
    pub async fn detect_installed_editors(&self) -> Vec<EditorInfo> {
        let mut found = Vec::new();
        for entry in EDITOR_CATALOG {
            if let Some(path) = self.resolve_editor(entry).await {
                found.push(EditorInfo {
                    id: entry.id.to_owned(),
                    name: entry.name.to_owned(),
                    path,
                });
            }
        }
        found
    }

    async fn resolve_editor(&self, entry: &EditorCatalogEntry) -> Option<String> {
        match self.os {
            Os::Mac => self.resolve_mac_app(entry.mac.as_ref()?).await,
            Os::Windows => self.resolve_windows_app(entry.win.as_ref()?),
            Os::Linux => self.resolve_linux_app(entry.linux.as_ref()?),
        }
    }

    /// `detectInstalledTerminals`: the catalog entries that resolve, with a sensible default
    /// guaranteed to lead the list on each platform.
    pub async fn detect_installed_terminals(&self) -> Vec<TerminalInfo> {
        let env = self.probes.env();
        let mut resolved = Vec::new();
        for entry in terminal_catalog(&env) {
            if let Some(path) = self.resolve_terminal(&entry).await {
                resolved.push(TerminalInfo {
                    id: entry.id.to_owned(),
                    name: entry.name.to_owned(),
                    path,
                    is_default: false,
                });
            }
        }

        match self.os {
            Os::Mac => {
                // Terminal.app always ships with macOS: guarantee it is present and first.
                if !promote_default(&mut resolved, "terminal") {
                    resolved.insert(
                        0,
                        TerminalInfo {
                            id: "terminal".into(),
                            name: "Terminal".into(),
                            path: "/System/Applications/Utilities/Terminal.app".into(),
                            is_default: true,
                        },
                    );
                }
            }
            Os::Windows => {
                // Prefer Windows Terminal, else Command Prompt.
                if !promote_default(&mut resolved, "windows-terminal")
                    && !promote_default(&mut resolved, "cmd")
                {
                    let root = env.get_non_empty("SYSTEMROOT").unwrap_or("C:\\Windows");
                    resolved.insert(
                        0,
                        TerminalInfo {
                            id: "cmd".into(),
                            name: "Command Prompt".into(),
                            path: format!("{root}\\System32\\cmd.exe"),
                            is_default: true,
                        },
                    );
                }
            }
            Os::Linux => {
                if let Some(first) = resolved.first_mut() {
                    first.is_default = true;
                }
            }
        }
        resolved
    }

    async fn resolve_terminal(&self, entry: &TerminalCatalogEntry) -> Option<String> {
        match self.os {
            Os::Mac => self.resolve_mac_app(entry.mac.as_ref()?).await,
            Os::Windows => self.resolve_windows_path(entry.win.as_ref()?).await,
            Os::Linux => self.resolve_linux_app(entry.linux.as_ref()?),
        }
    }

    // -----------------------------------------------------------------------------------
    // macOS
    // -----------------------------------------------------------------------------------

    /// `getMacInventory`: every installed bundle id (lowercase) to its `.app` path. The first
    /// bundle seen for an id wins. Scanned once.
    async fn mac_inventory(&self) -> &HashMap<String, String> {
        self.mac_inventory
            .get_or_init(|| async {
                // Includes the system app folders so first-party tools like Terminal.app (in
                // /System/Applications/Utilities) are found for the terminal catalog.
                let mut folders = vec![PathBuf::from("/Applications")];
                if let Some(home) = self.probes.home_dir() {
                    folders.push(home.join("Applications"));
                }
                folders.push(PathBuf::from("/System/Applications"));
                folders.push(PathBuf::from("/System/Applications/Utilities"));

                let mut map = HashMap::new();
                for folder in folders {
                    let Some(entries) = self.probes.read_dir_names(&folder) else {
                        continue;
                    };
                    let mut reads = tokio::task::JoinSet::new();
                    for (index, name) in entries
                        .into_iter()
                        .filter(|e| e.ends_with(".app"))
                        .enumerate()
                    {
                        let app = folder.join(name);
                        let probes = Arc::clone(&self.probes);
                        reads.spawn(
                            async move { (index, app.clone(), probes.bundle_id(&app).await) },
                        );
                    }
                    let mut results = Vec::new();
                    while let Some(joined) = reads.join_next().await {
                        if let Ok(result) = joined {
                            results.push(result);
                        }
                    }
                    // Directory order, so "the first bundle seen wins" is deterministic.
                    results.sort_by_key(|(index, _, _)| *index);
                    for (_, app, bundle_id) in results {
                        // Bundle ids are effectively case-insensitive and vary by release
                        // (`com.jetbrains.RubyMine` and `.rubymine`).
                        if let Some(key) = bundle_id.map(|id| id.to_lowercase()) {
                            map.entry(key)
                                .or_insert_with(|| app.to_string_lossy().into_owned());
                        }
                    }
                }
                map
            })
            .await
    }

    /// `resolveMacApp`
    pub async fn resolve_mac_app(&self, mac: &MacDetection) -> Option<String> {
        let inventory = self.mac_inventory().await;
        for id in mac.bundle_ids {
            if let Some(path) = inventory.get(&id.to_lowercase()) {
                return Some(path.clone());
            }
        }
        // Fallback: the conventional install locations, by app name.
        for name in mac.app_names {
            let mut bases = vec![PathBuf::from("/Applications")];
            if let Some(home) = self.probes.home_dir() {
                bases.push(home.join("Applications"));
            }
            for base in bases {
                let path = base.join(format!("{name}.app"));
                if self.probes.exists(&path) {
                    return Some(path.to_string_lossy().into_owned());
                }
            }
        }
        None
    }

    // -----------------------------------------------------------------------------------
    // Linux
    // -----------------------------------------------------------------------------------

    /// `resolveLinuxApp`: the first binary that is on `PATH`.
    pub fn resolve_linux_app(&self, linux: &LinuxDetection) -> Option<String> {
        linux
            .binaries
            .iter()
            .filter_map(|binary| self.probes.which(binary))
            .map(|path| path.trim().to_owned())
            .find(|path| !path.is_empty())
    }

    // -----------------------------------------------------------------------------------
    // Windows
    // -----------------------------------------------------------------------------------

    /// `resolveWindowsPath` (terminals): known paths, then `where`.
    pub async fn resolve_windows_path(&self, win: &WindowsPathDetection) -> Option<String> {
        for path in &win.paths {
            if !path.is_empty() && self.probes.exists(Path::new(path)) {
                return Some(path.clone());
            }
        }
        match win.where_cmd {
            Some(command) => self.probes.where_first(command).await,
            None => None,
        }
    }

    /// `resolveWindowsApp` (editors): the uninstall registry.
    pub fn resolve_windows_app(&self, win: &WindowsDetection) -> Option<String> {
        if !win.registry_keys.is_empty() {
            let keys: Vec<String> = win.registry_keys.iter().map(full_key_path).collect();
            if let Some(path) = self.try_registry_keys(&keys, win) {
                return Some(path);
            }
        }

        if let Some(product) = win.jetbrains_product {
            let keys = registry_keys_for_jetbrains_ide(product, (self.year)());
            let shims: Vec<Vec<String>> = win
                .jetbrains_exe_base
                .map(|base| {
                    vec![
                        vec!["bin".to_owned(), format!("{base}64.exe")],
                        vec!["bin".to_owned(), format!("{base}.exe")],
                    ]
                })
                .unwrap_or_default();
            if let Some(path) = self.try_registry_keys_with(&keys, win, &shims, false) {
                return Some(path);
            }
            if let Some(path) = self.resolve_jetbrains_toolbox(win) {
                return Some(path);
            }
        }
        None
    }

    fn try_registry_keys(&self, keys: &[String], win: &WindowsDetection) -> Option<String> {
        let shims: Vec<Vec<String>> = win
            .executable_shims
            .iter()
            .map(|s| s.iter().map(|p| (*p).to_owned()).collect())
            .collect();
        self.try_registry_keys_with(keys, win, &shims, win.use_display_icon)
    }

    /// `tryRegistryKeys`: the first key whose `DisplayName` and `Publisher` validate and whose
    /// executable exists.
    fn try_registry_keys_with(
        &self,
        keys: &[String],
        win: &WindowsDetection,
        shims: &[Vec<String>],
        use_display_icon: bool,
    ) -> Option<String> {
        for key in keys {
            let Some(values) = self.probes.registry_values(key) else {
                continue;
            };
            let display_name = values.get("DisplayName").map_or("", String::as_str);
            if display_name.is_empty() {
                continue;
            }
            let publisher = values.get("Publisher").map_or("", String::as_str);
            if !starts_with_any(display_name, win.display_name_prefixes)
                || !win.publishers.contains(&publisher)
            {
                continue;
            }

            let mut candidates = Vec::new();
            if use_display_icon {
                let icon = values.get("DisplayIcon").map_or("", String::as_str);
                if !icon.is_empty() {
                    candidates.push(clean_display_icon(icon));
                }
            } else {
                let install_location = values.get("InstallLocation").map_or("", String::as_str);
                for shim in shims {
                    let parts: Vec<&str> = shim.iter().map(String::as_str).collect();
                    candidates.push(join_windows(install_location, &parts));
                }
            }
            for candidate in candidates {
                if !candidate.is_empty() && self.probes.exists(Path::new(&candidate)) {
                    return Some(candidate);
                }
            }
        }
        None
    }

    /// `resolveJetBrainsToolbox`: the `JetBrains Toolbox (...)` uninstall entries under HKCU
    /// (both uninstall roots), whose subkey names embed an id that cannot be predicted. The
    /// executable is the entry's `DisplayIcon`.
    fn resolve_jetbrains_toolbox(&self, win: &WindowsDetection) -> Option<String> {
        for parent in [UNINSTALL_SUBKEY, WOW64_UNINSTALL_SUBKEY] {
            let full_parent = format!("HKCU\\{parent}");
            for key in self.probes.registry_subkeys(&full_parent) {
                let name = key.get(full_parent.len() + 1..).unwrap_or("");
                if !(name.starts_with("JetBrains Toolbox (") && name.ends_with(')')) {
                    continue;
                }
                let Some(values) = self.probes.registry_values(&key) else {
                    continue;
                };
                let display_name = values.get("DisplayName").map_or("", String::as_str);
                let publisher = values.get("Publisher").map_or("", String::as_str);
                let icon = values.get("DisplayIcon").map_or("", String::as_str);
                if display_name.is_empty() || icon.is_empty() {
                    continue;
                }
                if !starts_with_any(display_name, win.display_name_prefixes)
                    || !win.publishers.contains(&publisher)
                {
                    continue;
                }
                let candidate = clean_display_icon(icon);
                if self.probes.exists(Path::new(&candidate)) {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

/// `promoteDefault`: move the entry `id` to the front and mark it the default.
fn promote_default(list: &mut Vec<TerminalInfo>, id: &str) -> bool {
    let Some(index) = list.iter().position(|t| t.id == id) else {
        return false;
    };
    let mut item = list.remove(index);
    item.is_default = true;
    list.insert(0, item);
    true
}

fn current_year() -> i32 {
    crate::time::iso_now()
        .get(..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or(2026)
}

// ---------------------------------------------------------------------------
// Registry key paths and values
// ---------------------------------------------------------------------------

const UNINSTALL_SUBKEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const WOW64_UNINSTALL_SUBKEY: &str =
    "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

fn current_user_uninstall_key(sub_key: &str) -> String {
    format!("HKCU\\{UNINSTALL_SUBKEY}\\{sub_key}")
}

fn local_machine_uninstall_key(sub_key: &str) -> String {
    format!("HKLM\\{UNINSTALL_SUBKEY}\\{sub_key}")
}

fn wow64_local_machine_uninstall_key(sub_key: &str) -> String {
    format!("HKLM\\{WOW64_UNINSTALL_SUBKEY}\\{sub_key}")
}

/// `fullKeyPathFor`
pub fn full_key_path(key: &RegistryKey) -> String {
    match (key.hive, key.wow64) {
        (Hive::CurrentUser, _) => current_user_uninstall_key(key.sub_key),
        (Hive::LocalMachine, true) => wow64_local_machine_uninstall_key(key.sub_key),
        (Hive::LocalMachine, false) => local_machine_uninstall_key(key.sub_key),
    }
}

/// `registryKeysForJetBrainsIDE`: the registry key paths of a JetBrains product for the last two
/// years, assuming at most 5 major and 5 minor releases a year. Newest version first, so the
/// freshest install wins when several are registered.
pub fn registry_keys_for_jetbrains_ide(product: &str, this_year: i32) -> Vec<String> {
    const MAX_MAJOR_RELEASES_PER_YEAR: u32 = 5;
    const MAX_MINOR_RELEASES_PER_YEAR: u32 = 5;

    let mut keys = Vec::new();
    for year in (this_year - 2)..=this_year {
        for major in 1..=MAX_MAJOR_RELEASES_PER_YEAR {
            for minor in 0..=MAX_MINOR_RELEASES_PER_YEAR {
                let mut sub_key = format!("{product} {year}.{major}");
                if minor > 0 {
                    sub_key = format!("{sub_key}.{minor}");
                }
                keys.push(wow64_local_machine_uninstall_key(&sub_key));
                keys.push(current_user_uninstall_key(&sub_key));
            }
        }
    }
    keys.reverse();
    keys
}

fn starts_with_any(value: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| value.starts_with(prefix))
}

/// `getCleanInstallLocationFromDisplayIcon`: a `DisplayIcon` may carry an icon index after a
/// comma and surrounding quotes (`"C:\App\app.exe",0`).
pub fn clean_display_icon(value: &str) -> String {
    value.split(',').next().unwrap_or("").replace('"', "")
}

/// `path.join` on Windows: `base` and `parts` joined with `\`, `..` and `.` resolved. An empty
/// base contributes nothing.
pub fn join_windows(base: &str, parts: &[&str]) -> String {
    let mut segments: Vec<&str> = base.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    // A base that was only separators keeps its root, like `path.join('\\', 'a')` does.
    let rooted = base.starts_with(['\\', '/']);
    for part in parts {
        match *part {
            "." | "" => {}
            ".." => {
                // Never above the drive (`C:`) or the share.
                if segments.len() > 1 {
                    segments.pop();
                }
            }
            other => segments.push(other),
        }
    }
    let joined = segments.join("\\");
    if rooted && !joined.is_empty() {
        format!("\\{joined}")
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::super::probes::FakeProbes;
    use super::*;
    use crate::cli::Env;

    fn detector(probes: FakeProbes, os: Os) -> AppDetector {
        AppDetector::new(Arc::new(probes), os).with_year(|| 2026)
    }

    fn p(text: &str) -> PathBuf {
        PathBuf::from(text)
    }

    // -- macOS (resolveApp.test.ts) -----------------------------------------------------

    /// `/Applications/<name>` spelled with this host's separator, as the code under test builds it.
    fn app(name: &str) -> PathBuf {
        p("/Applications").join(name)
    }

    fn app_str(name: &str) -> String {
        app(name).to_string_lossy().into_owned()
    }

    fn user_applications() -> PathBuf {
        p("/Users/me").join("Applications")
    }

    /// A Mac with the named apps in /Applications (`(file name, bundle id)`).
    fn mac_probes(apps: &[(&str, &str)]) -> FakeProbes {
        let mut probes = FakeProbes {
            home: Some(p("/Users/me")),
            ..FakeProbes::default()
        };
        let mut names: Vec<String> = Vec::new();
        for (name, id) in apps {
            names.push((*name).to_owned());
            probes.bundle_ids.insert(app(name), (*id).to_owned());
        }
        probes.dirs.insert(p("/Applications"), names);
        probes.dirs.insert(user_applications(), vec![]);
        probes
    }

    #[tokio::test]
    async fn matches_an_installed_bundle_id_case_insensitively() {
        let probes = mac_probes(&[
            ("RubyMine.app", "com.jetbrains.rubymine"),
            ("Other.app", "com.example.other"),
        ]);
        let d = detector(probes, Os::Mac);
        let result = d
            .resolve_mac_app(&MacDetection {
                bundle_ids: &["com.jetbrains.RubyMine"],
                app_names: &[],
            })
            .await;
        assert_eq!(result.as_deref(), Some(app_str("RubyMine.app").as_str()));
    }

    #[tokio::test]
    async fn checks_bundle_id_candidates_in_order_and_returns_the_first_installed() {
        let probes = mac_probes(&[("IntelliJIDEA.app", "com.jetbrains.intellij.ce")]);
        let d = detector(probes, Os::Mac);
        let result = d
            .resolve_mac_app(&MacDetection {
                bundle_ids: &["com.jetbrains.intellij", "com.jetbrains.intellij.ce"],
                app_names: &[],
            })
            .await;
        assert_eq!(
            result.as_deref(),
            Some(app_str("IntelliJIDEA.app").as_str())
        );
    }

    #[tokio::test]
    async fn falls_back_to_a_conventional_app_name_path_when_no_bundle_id_matches() {
        let probes = mac_probes(&[]).with_existing(&[app_str("Fleet.app").as_str()]);
        let d = detector(probes, Os::Mac);
        let result = d
            .resolve_mac_app(&MacDetection {
                bundle_ids: &["Fleet.app"],
                app_names: &["Fleet"],
            })
            .await;
        assert_eq!(result.as_deref(), Some(app_str("Fleet.app").as_str()));
    }

    #[tokio::test]
    async fn returns_none_when_neither_the_inventory_nor_the_name_fallback_match() {
        let d = detector(mac_probes(&[]), Os::Mac);
        let result = d
            .resolve_mac_app(&MacDetection {
                bundle_ids: &["com.nonexistent.app"],
                app_names: &["Nonexistent"],
            })
            .await;
        assert_eq!(result, None);
    }

    #[tokio::test]
    async fn tolerates_a_missing_user_applications_directory() {
        let mut probes = mac_probes(&[("WebStorm.app", "com.jetbrains.WebStorm")]);
        probes.dirs.remove(&user_applications());
        let d = detector(probes, Os::Mac);
        let result = d
            .resolve_mac_app(&MacDetection {
                bundle_ids: &["com.jetbrains.WebStorm"],
                app_names: &[],
            })
            .await;
        assert_eq!(result.as_deref(), Some(app_str("WebStorm.app").as_str()));
    }

    #[tokio::test]
    async fn the_inventory_scan_is_memoized() {
        let probes = Arc::new(mac_probes(&[(
            "Cursor.app",
            "com.todesktop.230313mzl4w4u92",
        )]));
        let d = AppDetector::new(probes.clone(), Os::Mac);
        let cursor = MacDetection {
            bundle_ids: &["com.todesktop.230313mzl4w4u92"],
            app_names: &[],
        };
        d.resolve_mac_app(&cursor).await;
        d.resolve_mac_app(&cursor).await;
        // One read per scanned folder (/Applications, ~/Applications, /System/Applications,
        // /System/Applications/Utilities), not one per call.
        assert_eq!(probes.reads(), 4);
    }

    // -- Linux ---------------------------------------------------------------------------

    fn linux_probes(binaries: &[(&str, &str)]) -> FakeProbes {
        FakeProbes {
            binaries: binaries
                .iter()
                .map(|(b, p)| ((*b).to_owned(), (*p).to_owned()))
                .collect(),
            ..FakeProbes::default()
        }
    }

    #[test]
    fn resolves_via_the_first_binary_found_on_path() {
        let d = detector(
            linux_probes(&[("rubymine", "/usr/local/bin/rubymine")]),
            Os::Linux,
        );
        let result = d.resolve_linux_app(&LinuxDetection {
            binaries: &["rubymine"],
        });
        assert_eq!(result.as_deref(), Some("/usr/local/bin/rubymine"));
    }

    #[test]
    fn tries_the_next_binary_when_the_first_is_not_on_path() {
        let d = detector(
            linux_probes(&[("charm", "/usr/local/bin/charm")]),
            Os::Linux,
        );
        let result = d.resolve_linux_app(&LinuxDetection {
            binaries: &["pycharm", "charm"],
        });
        assert_eq!(result.as_deref(), Some("/usr/local/bin/charm"));
    }

    #[test]
    fn returns_none_when_no_binary_is_on_path() {
        let d = detector(linux_probes(&[]), Os::Linux);
        assert_eq!(
            d.resolve_linux_app(&LinuxDetection {
                binaries: &["nope1", "nope2"]
            }),
            None
        );
    }

    // -- Windows editors (resolveWindows.test.ts) -----------------------------------------

    #[test]
    fn returns_the_executable_when_a_jetbrains_version_combo_key_validates() {
        let install = "C:\\Program Files\\JetBrains\\TestIDE 2026.1";
        let expected = "C:\\Program Files\\JetBrains\\TestIDE 2026.1\\bin\\testide64.exe";
        let probes = FakeProbes::default()
            .with_registry(
                "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TestIDE 2026.1",
                &[
                    ("DisplayName", "TestIDE 2026.1"),
                    ("Publisher", "JetBrains s.r.o."),
                    ("InstallLocation", install),
                ],
            )
            .with_existing(&[expected]);
        let d = detector(probes, Os::Windows);
        let win = WindowsDetection {
            jetbrains_product: Some("TestIDE"),
            jetbrains_exe_base: Some("testide"),
            display_name_prefixes: &["TestIDE"],
            publishers: &["JetBrains s.r.o."],
            ..test_windows_detection()
        };
        assert_eq!(d.resolve_windows_app(&win).as_deref(), Some(expected));
    }

    fn test_windows_detection() -> WindowsDetection {
        WindowsDetection {
            jetbrains_product: None,
            jetbrains_exe_base: None,
            registry_keys: &[],
            display_name_prefixes: &[],
            publishers: &[],
            executable_shims: &[],
            use_display_icon: false,
        }
    }

    #[test]
    fn the_newest_jetbrains_version_wins_over_an_older_one() {
        let key = |version: &str| format!("HKCU\\{UNINSTALL_SUBKEY}\\TestIDE {version}");
        let probes = FakeProbes::default()
            .with_registry(
                &key("2024.2"),
                &[
                    ("DisplayName", "TestIDE 2024.2"),
                    ("Publisher", "JetBrains s.r.o."),
                    ("InstallLocation", "C:\\Old"),
                ],
            )
            .with_registry(
                &key("2026.1"),
                &[
                    ("DisplayName", "TestIDE 2026.1"),
                    ("Publisher", "JetBrains s.r.o."),
                    ("InstallLocation", "C:\\New"),
                ],
            )
            .with_existing(&["C:\\Old\\bin\\testide64.exe", "C:\\New\\bin\\testide64.exe"]);
        let d = detector(probes, Os::Windows);
        let win = WindowsDetection {
            jetbrains_product: Some("TestIDE"),
            jetbrains_exe_base: Some("testide"),
            display_name_prefixes: &["TestIDE"],
            publishers: &["JetBrains s.r.o."],
            ..test_windows_detection()
        };
        assert_eq!(
            d.resolve_windows_app(&win).as_deref(),
            Some("C:\\New\\bin\\testide64.exe")
        );
    }

    #[test]
    fn falls_back_to_the_32_bit_jetbrains_executable() {
        let probes = FakeProbes::default()
            .with_registry(
                &format!("HKCU\\{UNINSTALL_SUBKEY}\\TestIDE 2025.2"),
                &[
                    ("DisplayName", "TestIDE 2025.2"),
                    ("Publisher", "JetBrains s.r.o."),
                    ("InstallLocation", "C:\\IDE"),
                ],
            )
            .with_existing(&["C:\\IDE\\bin\\testide.exe"]);
        let d = detector(probes, Os::Windows);
        let win = WindowsDetection {
            jetbrains_product: Some("TestIDE"),
            jetbrains_exe_base: Some("testide"),
            display_name_prefixes: &["TestIDE"],
            publishers: &["JetBrains s.r.o."],
            ..test_windows_detection()
        };
        assert_eq!(
            d.resolve_windows_app(&win).as_deref(),
            Some("C:\\IDE\\bin\\testide.exe")
        );
    }

    #[test]
    fn strips_quotes_and_the_icon_index_from_a_display_icon() {
        let exe = "C:\\Users\\test\\AppData\\Local\\Programs\\cursor\\Cursor.exe";
        let probes = FakeProbes::default()
            .with_registry(
                &format!("HKCU\\{UNINSTALL_SUBKEY}\\test-cursor-key"),
                &[
                    ("DisplayName", "Cursor"),
                    ("Publisher", "Cursor AI, Inc."),
                    ("DisplayIcon", &format!("\"{exe}\",0")),
                ],
            )
            .with_existing(&[exe]);
        let d = detector(probes, Os::Windows);
        const KEYS: &[RegistryKey] = &[RegistryKey {
            hive: Hive::CurrentUser,
            wow64: false,
            sub_key: "test-cursor-key",
        }];
        let win = WindowsDetection {
            registry_keys: KEYS,
            use_display_icon: true,
            display_name_prefixes: &["Cursor"],
            publishers: &["Cursor AI, Inc."],
            ..test_windows_detection()
        };
        assert_eq!(d.resolve_windows_app(&win).as_deref(), Some(exe));
    }

    #[test]
    fn returns_none_when_nothing_matching_is_installed() {
        const KEYS: &[RegistryKey] = &[
            RegistryKey {
                hive: Hive::CurrentUser,
                wow64: false,
                sub_key: "missing-app-key",
            },
            RegistryKey {
                hive: Hive::LocalMachine,
                wow64: true,
                sub_key: "missing-app-key",
            },
        ];
        let d = detector(FakeProbes::default(), Os::Windows);
        let win = WindowsDetection {
            registry_keys: KEYS,
            jetbrains_product: Some("NothingHereIDE"),
            jetbrains_exe_base: Some("nothinghere"),
            display_name_prefixes: &["Nothing Here"],
            publishers: &["Nobody"],
            ..test_windows_detection()
        };
        assert_eq!(d.resolve_windows_app(&win), None);
    }

    #[test]
    fn a_key_with_the_wrong_publisher_or_name_prefix_is_ignored() {
        let probes = FakeProbes::default()
            .with_registry(
                &format!("HKCU\\{UNINSTALL_SUBKEY}\\k"),
                &[
                    ("DisplayName", "Cursor"),
                    ("Publisher", "Somebody Else"),
                    ("DisplayIcon", "C:\\x.exe"),
                ],
            )
            .with_existing(&["C:\\x.exe"]);
        const KEYS: &[RegistryKey] = &[RegistryKey {
            hive: Hive::CurrentUser,
            wow64: false,
            sub_key: "k",
        }];
        let d = detector(probes, Os::Windows);
        let win = WindowsDetection {
            registry_keys: KEYS,
            use_display_icon: true,
            display_name_prefixes: &["Cursor"],
            publishers: &["Cursor AI, Inc."],
            ..test_windows_detection()
        };
        assert_eq!(d.resolve_windows_app(&win), None);
    }

    #[test]
    fn a_toolbox_entry_resolves_only_the_product_it_belongs_to() {
        let toolbox = format!("HKCU\\{UNINSTALL_SUBKEY}\\JetBrains Toolbox (abc123)");
        let exe =
            "C:\\Users\\me\\AppData\\Local\\JetBrains\\Toolbox\\apps\\PyCharm\\bin\\pycharm64.exe";
        let probes = FakeProbes::default()
            .with_registry(
                &toolbox,
                &[
                    ("DisplayName", "PyCharm Professional 2026.1"),
                    ("Publisher", "JetBrains s.r.o."),
                    ("DisplayIcon", &format!("{exe},0")),
                ],
            )
            .with_existing(&[exe]);
        let d = detector(probes, Os::Windows);
        let pycharm = WindowsDetection {
            jetbrains_product: Some("PyCharm"),
            jetbrains_exe_base: Some("pycharm"),
            display_name_prefixes: &["PyCharm "],
            publishers: &["JetBrains s.r.o."],
            ..test_windows_detection()
        };
        let webstorm = WindowsDetection {
            jetbrains_product: Some("WebStorm"),
            jetbrains_exe_base: Some("webstorm"),
            display_name_prefixes: &["WebStorm"],
            publishers: &["JetBrains s.r.o."],
            ..test_windows_detection()
        };
        assert_eq!(d.resolve_windows_app(&pycharm).as_deref(), Some(exe));
        assert_eq!(d.resolve_windows_app(&webstorm), None);
    }

    #[test]
    fn jetbrains_keys_cover_three_years_newest_first() {
        let keys = registry_keys_for_jetbrains_ide("Foo", 2026);
        // 3 years x 5 majors x 6 minors x (HKLM wow64 + HKCU)
        assert_eq!(keys.len(), 3 * 5 * 6 * 2);
        assert_eq!(keys[0], format!("HKCU\\{UNINSTALL_SUBKEY}\\Foo 2026.5.5"));
        assert_eq!(
            keys[1],
            format!("HKLM\\{WOW64_UNINSTALL_SUBKEY}\\Foo 2026.5.5")
        );
        assert_eq!(
            keys.last().unwrap(),
            &format!("HKLM\\{WOW64_UNINSTALL_SUBKEY}\\Foo 2024.1")
        );
        assert!(keys.contains(&format!("HKCU\\{UNINSTALL_SUBKEY}\\Foo 2025.3.2")));
    }

    #[test]
    fn registry_key_paths_follow_the_hive_and_wow64() {
        let key = |hive, wow64| RegistryKey {
            hive,
            wow64,
            sub_key: "X_is1",
        };
        assert_eq!(
            full_key_path(&key(Hive::CurrentUser, false)),
            format!("HKCU\\{UNINSTALL_SUBKEY}\\X_is1")
        );
        assert_eq!(
            full_key_path(&key(Hive::LocalMachine, false)),
            format!("HKLM\\{UNINSTALL_SUBKEY}\\X_is1")
        );
        assert_eq!(
            full_key_path(&key(Hive::LocalMachine, true)),
            format!("HKLM\\{WOW64_UNINSTALL_SUBKEY}\\X_is1")
        );
    }

    #[test]
    fn join_windows_resolves_dot_dot_like_path_join() {
        assert_eq!(
            join_windows(
                "C:\\Program Files\\Android\\Android Studio",
                &["..", "bin", "studio64.exe"]
            ),
            "C:\\Program Files\\Android\\bin\\studio64.exe"
        );
        assert_eq!(
            join_windows("C:\\Apps\\Code\\", &["bin", "code.cmd"]),
            "C:\\Apps\\Code\\bin\\code.cmd"
        );
        assert_eq!(
            join_windows("C:/Apps/Code", &["Code.exe"]),
            "C:\\Apps\\Code\\Code.exe"
        );
        assert_eq!(join_windows("", &["bin", "x.exe"]), "bin\\x.exe");
        assert_eq!(join_windows("C:\\", &["..", "x.exe"]), "C:\\x.exe");
    }

    #[test]
    fn display_icon_values_are_cleaned() {
        assert_eq!(clean_display_icon("\"C:\\A\\a.exe\",0"), "C:\\A\\a.exe");
        assert_eq!(clean_display_icon("C:\\A\\a.exe"), "C:\\A\\a.exe");
        assert_eq!(clean_display_icon("\"C:\\A, B\\a.exe\""), "C:\\A");
    }

    // -- detectEditors.test.ts -------------------------------------------------------------

    #[tokio::test]
    async fn macos_maps_catalog_entries_that_resolve_to_id_name_path() {
        let probes = mac_probes(&[("WebStorm.app", "com.jetbrains.WebStorm")]);
        let d = detector(probes, Os::Mac);
        let editors = d.detect_installed_editors().await;
        assert_eq!(
            editors,
            vec![EditorInfo {
                id: "webstorm".into(),
                name: "WebStorm".into(),
                path: app_str("WebStorm.app"),
            }]
        );
    }

    #[tokio::test]
    async fn no_editors_resolve_to_an_empty_list() {
        let d = detector(mac_probes(&[]), Os::Mac);
        assert!(d.detect_installed_editors().await.is_empty());
        let d = detector(FakeProbes::default(), Os::Windows);
        assert!(d.detect_installed_editors().await.is_empty());
    }

    #[tokio::test]
    async fn every_returned_editor_has_the_expected_string_shape() {
        let probes = mac_probes(&[("Visual Studio Code.app", "com.microsoft.VSCode")]);
        let d = detector(probes, Os::Mac);
        let editors = d.detect_installed_editors().await;
        assert!(!editors.is_empty());
        for editor in editors {
            let json = editor.to_json();
            assert!(json["id"].is_string() && json["name"].is_string());
            assert!(!json["path"].as_str().unwrap().is_empty());
            assert_eq!(json.as_object().unwrap().len(), 3);
        }
    }

    #[tokio::test]
    async fn linux_skips_entries_with_no_descriptor_and_keeps_catalog_order() {
        let probes = linux_probes(&[
            ("code", "/usr/bin/code"),
            ("nvim", "/usr/bin/nvim"),
            ("webstorm", "/opt/webstorm/bin/webstorm"),
        ]);
        let d = detector(probes, Os::Linux);
        let names: Vec<_> = d
            .detect_installed_editors()
            .await
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, vec!["WebStorm", "Visual Studio Code", "Neovim"]);
    }

    #[tokio::test]
    async fn windows_editors_come_from_the_registry_in_catalog_order() {
        let sublime_exe = "C:\\Program Files\\Sublime Text\\subl.exe";
        let code_exe = "C:\\Users\\me\\AppData\\Local\\Programs\\Microsoft VS Code\\bin\\code.cmd";
        let probes = FakeProbes::default()
            .with_registry(
                &format!("HKLM\\{UNINSTALL_SUBKEY}\\Sublime Text_is1"),
                &[
                    ("DisplayName", "Sublime Text"),
                    ("Publisher", "Sublime HQ Pty Ltd"),
                    ("InstallLocation", "C:\\Program Files\\Sublime Text"),
                ],
            )
            .with_registry(
                &format!("HKCU\\{UNINSTALL_SUBKEY}\\{{771FD6B0-FA20-440A-A002-3B3BAC16DC50}}_is1"),
                &[
                    ("DisplayName", "Microsoft Visual Studio Code (User)"),
                    ("Publisher", "Microsoft Corporation"),
                    (
                        "InstallLocation",
                        "C:\\Users\\me\\AppData\\Local\\Programs\\Microsoft VS Code\\",
                    ),
                ],
            )
            .with_existing(&[sublime_exe, code_exe]);
        let d = detector(probes, Os::Windows);
        let found: Vec<_> = d
            .detect_installed_editors()
            .await
            .into_iter()
            .map(|e| (e.name, e.path))
            .collect();
        assert_eq!(
            found,
            vec![
                ("Visual Studio Code".to_owned(), code_exe.to_owned()),
                ("Sublime Text".to_owned(), sublime_exe.to_owned()),
            ]
        );
    }

    // -- detectTerminals.test.ts ------------------------------------------------------------

    #[tokio::test]
    async fn macos_detects_terminals_with_terminal_first_as_the_default() {
        let probes = mac_probes(&[
            ("iTerm.app", "com.googlecode.iterm2"),
            ("Terminal.app", "com.apple.Terminal"),
        ]);
        let d = detector(probes, Os::Mac);
        let terminals = d.detect_installed_terminals().await;
        assert_eq!(terminals[0].name, "Terminal");
        assert!(terminals[0].is_default);
        assert!(terminals.iter().any(|t| t.name == "iTerm2"));
        assert!(!terminals[1].is_default);
    }

    #[tokio::test]
    async fn macos_guarantees_terminal_is_present_and_first_even_when_nothing_is_detected() {
        let d = detector(mac_probes(&[]), Os::Mac);
        let terminals = d.detect_installed_terminals().await;
        assert_eq!(terminals.len(), 1);
        assert_eq!(terminals[0].id, "terminal");
        assert_eq!(terminals[0].name, "Terminal");
        assert!(terminals[0].is_default);
        assert_eq!(
            terminals[0].path,
            "/System/Applications/Utilities/Terminal.app"
        );
    }

    #[tokio::test]
    async fn linux_marks_the_first_detected_terminal_as_the_default() {
        let d = detector(linux_probes(&[("konsole", "/usr/bin/konsole")]), Os::Linux);
        let terminals = d.detect_installed_terminals().await;
        assert_eq!(terminals.len(), 1);
        assert_eq!(terminals[0].name, "Konsole");
        assert!(terminals[0].is_default);
    }

    #[tokio::test]
    async fn linux_without_terminals_has_none() {
        let d = detector(linux_probes(&[]), Os::Linux);
        assert!(d.detect_installed_terminals().await.is_empty());
    }

    fn windows_env() -> Env {
        Env::new()
            .with("LOCALAPPDATA", "C:\\Users\\me\\AppData\\Local")
            .with("PROGRAMFILES", "C:\\Program Files")
            .with("SYSTEMROOT", "C:\\Windows")
    }

    #[tokio::test]
    async fn windows_prefers_windows_terminal_then_command_prompt() {
        let cmd = "C:\\Windows\\System32\\cmd.exe";
        let wt = "C:\\Users\\me\\AppData\\Local\\Microsoft\\WindowsApps\\wt.exe";
        let mut probes = FakeProbes {
            env: windows_env(),
            ..FakeProbes::default()
        }
        .with_existing(&[cmd, wt]);
        probes.wheres.insert(
            "powershell".into(),
            "C:\\Windows\\ps\\powershell.exe".into(),
        );
        let terminals = detector(probes, Os::Windows)
            .detect_installed_terminals()
            .await;
        assert_eq!(terminals[0].id, "windows-terminal");
        assert!(terminals[0].is_default);
        assert_eq!(terminals[0].path, wt);
        let ids: Vec<_> = terminals.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["windows-terminal", "powershell", "cmd"]);
        assert!(terminals.iter().skip(1).all(|t| !t.is_default));

        let only_cmd = FakeProbes {
            env: windows_env(),
            ..FakeProbes::default()
        }
        .with_existing(&[cmd]);
        let terminals = detector(only_cmd, Os::Windows)
            .detect_installed_terminals()
            .await;
        assert_eq!(terminals[0].id, "cmd");
        assert!(terminals[0].is_default);
    }

    #[tokio::test]
    async fn windows_guarantees_command_prompt_when_nothing_is_found() {
        let probes = FakeProbes {
            env: windows_env(),
            ..FakeProbes::default()
        };
        let terminals = detector(probes, Os::Windows)
            .detect_installed_terminals()
            .await;
        assert_eq!(terminals.len(), 1);
        assert_eq!(terminals[0].id, "cmd");
        assert_eq!(terminals[0].name, "Command Prompt");
        assert_eq!(terminals[0].path, "C:\\Windows\\System32\\cmd.exe");
        assert!(terminals[0].is_default);
    }

    #[tokio::test]
    async fn windows_terminals_fall_back_to_where() {
        let mut probes = FakeProbes {
            env: windows_env(),
            ..FakeProbes::default()
        };
        probes
            .wheres
            .insert("alacritty".into(), "D:\\tools\\alacritty.exe".into());
        let terminals = detector(probes, Os::Windows)
            .detect_installed_terminals()
            .await;
        let alacritty = terminals.iter().find(|t| t.id == "alacritty").unwrap();
        assert_eq!(alacritty.path, "D:\\tools\\alacritty.exe");
    }

    #[test]
    fn terminal_json_has_the_four_protocol_fields() {
        let json = TerminalInfo {
            id: "cmd".into(),
            name: "Command Prompt".into(),
            path: "C:\\Windows\\System32\\cmd.exe".into(),
            is_default: true,
        }
        .to_json();
        assert_eq!(
            json,
            serde_json::json!({
                "id": "cmd",
                "name": "Command Prompt",
                "path": "C:\\Windows\\System32\\cmd.exe",
                "isDefault": true,
            })
        );
    }

    #[test]
    fn this_year_is_a_plausible_year() {
        assert!(current_year() >= 2025);
    }

    /// Manual aid, not part of the suite: what the detection finds on THIS machine.
    /// `bash ./scripts/build.sh desktop-test lists_this_machines -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "prints what is installed on the machine it runs on"]
    async fn lists_this_machines_editors_and_terminals() {
        let detector = AppDetector::native();
        for editor in detector.detect_installed_editors().await {
            println!("editor   {:<34} {}", editor.name, editor.path);
        }
        for terminal in detector.detect_installed_terminals().await {
            println!(
                "terminal {:<34} {}{}",
                terminal.name,
                terminal.path,
                if terminal.is_default {
                    "  (default)"
                } else {
                    ""
                }
            );
        }
    }
}
