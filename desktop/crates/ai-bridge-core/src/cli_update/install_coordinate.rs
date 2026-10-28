//! Where a global npm package lives, as a COORDINATE rather than a single name.
//!
//! Ports `backend/src/core/install-coordinate.ts` and `backend/src/core/__tests__/install-coordinate.test.ts`.
//!
//! "Which package manager does this machine use" sounds like one question and is three. Answering it
//! with one enum is what let a delete miss a copy: the kit was removed with `volta uninstall`,
//! which cleared volta's own package store, while a second copy installed by `npm i -g` under
//! volta's Node stayed exactly where it was and kept being reported as installed.
//!
//! * runtime - who installed NODE (volta, nvm, fnm, asdf, mise, brew, ...);
//! * library - who installs npm PACKAGES (npm, pnpm, yarn, bun, volta);
//! * channel - who ships the `claude` APP when it is not an npm package (the native installer, the
//!   Homebrew cask, WinGet, the distro).
//!
//! They are independent: `brew install node` (runtime = homebrew) with `npm i -g` (library = npm)
//! is an ordinary setup, and so is volta (runtime = volta) with `pnpm add -g` (library = pnpm).
//! volta appears in two axes on purpose: it really does both jobs.
//!
//! Every function is pure and parameterised over the paths and the home directory, so the whole
//! matrix is testable without touching the machine. The wire names (`as_str`) are the values of the
//! `RuntimeManager` / `LibraryManager` / `AppChannel` / `PackageManager` enums of
//! `webview/src/shared/cli-update.ts`.

use crate::cli::Platform;

/// Who installed the Node these paths belong to (`RuntimeManager`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeManager {
    /// `~/.volta`: manages Node versions AND has its own package store.
    Volta,
    /// `~/.nvm/versions/node/<v>`: a shell function, never a binary on PATH.
    Nvm,
    /// `~/.fnm` or `~/Library/Application Support/fnm`.
    Fnm,
    /// `~/.asdf/installs/nodejs/<v>`.
    Asdf,
    /// `~/.local/share/mise/installs/node/<v>` (formerly rtx).
    Mise,
    /// `~/.nodenv/versions/<v>`.
    Nodenv,
    /// `n`: installs into a prefix (default `/usr/local`) and leaves no per-version directory.
    N,
    /// `~/.proto/tools/node/<v>`.
    Proto,
    /// `~/.nvs/node/<v>`.
    Nvs,
    /// Homebrew's node formula (`/opt/homebrew`, `/usr/local/Cellar`).
    Homebrew,
    /// nodejs.org installer, distro package, or anything else unmanaged.
    System,
    /// Could not tell from the path.
    Unknown,
}

impl RuntimeManager {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Volta => "volta",
            Self::Nvm => "nvm",
            Self::Fnm => "fnm",
            Self::Asdf => "asdf",
            Self::Mise => "mise",
            Self::Nodenv => "nodenv",
            Self::N => "n",
            Self::Proto => "proto",
            Self::Nvs => "nvs",
            Self::Homebrew => "homebrew",
            Self::System => "system",
            Self::Unknown => "unknown",
        }
    }
}

/// Which tool installs npm packages globally (`LibraryManager`). Separate from [`RuntimeManager`]
/// because "volta's npm" and "volta's pnpm" are different stores under the same runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryManager {
    /// `<node prefix>/lib/node_modules` (unix) or `%APPDATA%\npm\node_modules` (win32).
    Npm,
    /// `~/Library/pnpm/global/<n>/node_modules`, or `pnpm root -g`.
    Pnpm,
    /// `~/.config/yarn/global/node_modules` (classic), or `yarn global dir`.
    Yarn,
    /// `~/.bun/install/global/node_modules`.
    Bun,
    /// volta's own per-package store, independent of any Node's global folder.
    Volta,
    /// Could not tell. Callers fall back to npm, the safest guess.
    Unknown,
}

impl LibraryManager {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
            Self::Volta => "volta",
            Self::Unknown => "unknown",
        }
    }
}

/// Where the `claude` APP itself came from, when it was not an npm package (`AppChannel`). None of
/// these channels can install an npm package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppChannel {
    /// Claude's own installer (`~/.local/bin`, `~/.claude/local`).
    Native,
    /// Homebrew cask `claude-code` / `claude-code@latest`.
    HomebrewCask,
    /// Windows WinGet package `Anthropic.ClaudeCode`.
    Winget,
    /// apt/dnf/apk/snap: needs sudo, no non-interactive path.
    System,
    /// Not an app-channel install (it came from an npm-style manager).
    None,
}

impl AppChannel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::HomebrewCask => "homebrew-cask",
            Self::Winget => "winget",
            Self::System => "system",
            Self::None => "none",
        }
    }
}

/// The single-value view of an install the wire format and the update UI speak
/// (`PackageManager`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Volta,
    /// Claude's own native installer. Updates via `claude update`.
    Native,
    /// Homebrew cask. Updates via `brew upgrade`.
    Homebrew,
    /// Windows WinGet package. Updates via `winget upgrade`.
    Winget,
    /// Undetectable / system-managed / needs sudo: no non-interactive update path.
    Unknown,
}

impl PackageManager {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Volta => "volta",
            Self::Native => "native",
            Self::Homebrew => "homebrew",
            Self::Winget => "winget",
            Self::Unknown => "unknown",
        }
    }
}

impl std::fmt::Display for PackageManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The full coordinate of an install: runtime + library manager + app channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallCoordinate {
    pub runtime: RuntimeManager,
    pub library: LibraryManager,
    pub channel: AppChannel,
}

/// The paths every detector is given: `Some("")` and `None` are both "no path".
pub type MaybePaths<'a> = [Option<&'a str>];

/// Normalised, lowercased path list for substring matching.
fn normalise(paths: &MaybePaths) -> Vec<String> {
    paths
        .iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .map(|p| p.replace('\\', "/").to_lowercase())
        .collect()
}

fn has(paths: &[String], needle: &str) -> bool {
    paths.iter().any(|p| p.contains(needle))
}

/// `home.replace(/\\/g, '/').toLowerCase().replace(/\/$/, '')`
fn normalise_home(home: &str) -> String {
    let home = home.replace('\\', "/").to_lowercase();
    match home.strip_suffix('/') {
        Some(stripped) => stripped.to_owned(),
        None => home,
    }
}

/// Which tool installed the Node these paths belong to.
///
/// Order matters: several managers keep their versions under `~/.local` or `~/Library`, so the
/// specific markers are tested before the generic ones, and `System` is only concluded once
/// nothing else matched.
pub fn detect_runtime_manager(paths: &MaybePaths, home: &str) -> RuntimeManager {
    let c = normalise(paths);
    if c.is_empty() {
        return RuntimeManager::Unknown;
    }

    // volta: ~/.volta/tools/image/{node,npm,yarn,packages}/... and the shared shim.
    if has(&c, "/.volta/") || has(&c, "/volta/") || has(&c, "volta-shim") {
        return RuntimeManager::Volta;
    }
    // nvm is a SHELL FUNCTION - never a binary on PATH - so only the version directory it creates
    // can identify it.
    if has(&c, "/.nvm/") {
        return RuntimeManager::Nvm;
    }
    // fnm's macOS default lives under a path WITH SPACES; matched by name only.
    if has(&c, "/.fnm/") || has(&c, "/fnm/node-versions/") || has(&c, "/fnm_multishells/") {
        return RuntimeManager::Fnm;
    }
    if has(&c, "/.asdf/installs/nodejs/") || has(&c, "/.asdf/") {
        return RuntimeManager::Asdf;
    }
    if has(&c, "/mise/installs/node/") || has(&c, "/.mise/") || has(&c, "/rtx/installs/node/") {
        return RuntimeManager::Mise;
    }
    if has(&c, "/.nodenv/") {
        return RuntimeManager::Nodenv;
    }
    if has(&c, "/.proto/tools/node/") {
        return RuntimeManager::Proto;
    }
    if has(&c, "/.nvs/") {
        return RuntimeManager::Nvs;
    }
    // Homebrew's node FORMULA (not the claude cask - that is an AppChannel).
    if has(&c, "/opt/homebrew/") || has(&c, "/cellar/") || has(&c, "/homebrew/") {
        return RuntimeManager::Homebrew;
    }

    // `n` installs into a prefix and leaves no marker of its own, so a plain /usr/local or /usr
    // Node is reported as system: both are "someone else's Node", which is all the caller needs.
    let h = normalise_home(home);
    if has(&c, "/usr/local/")
        || has(&c, "/usr/bin/")
        || has(&c, "/opt/nodejs/")
        || has(&c, "program files")
    {
        return RuntimeManager::System;
    }
    if !h.is_empty() && c.iter().any(|p| p.starts_with(&format!("{h}/.local/"))) {
        return RuntimeManager::System;
    }

    RuntimeManager::Unknown
}

/// Which tool installs global npm packages here, judged from the path a package (or its binary)
/// actually resolves to.
///
/// This asks about a PACKAGE's location, not about Node's. `~/Library/pnpm/...` means pnpm owns it
/// no matter which Node is active; `.../volta/tools/image/packages/...` means volta's own store;
/// anything under a Node's `lib/node_modules` (including a volta-managed Node's) means plain npm.
pub fn detect_library_manager(paths: &MaybePaths, _home: &str) -> LibraryManager {
    let c = normalise(paths);
    if c.is_empty() {
        return LibraryManager::Unknown;
    }

    // volta's OWN store - tested before the generic /.volta/ runtime marker, because a
    // volta-managed Node's npm globals live under /.volta/ too and are NOT volta packages. That
    // exact overlap is the bug this module exists for: `volta uninstall` clears the first and
    // never touches the second.
    //
    // The directory is `~/.volta/tools/image/packages/`, so the marker cannot start with
    // `/volta/`: the segment carries a leading dot. Matching on `tools/image/packages/` keeps it
    // independent of where volta's home lives (VOLTA_HOME can move it).
    if has(&c, "volta/tools/image/packages/") {
        return LibraryManager::Volta;
    }

    if has(&c, "/pnpm/") || has(&c, "/.pnpm/") || has(&c, "pnpm/global/") {
        return LibraryManager::Pnpm;
    }
    if has(&c, "/.yarn/") || has(&c, "/yarn/global/") || has(&c, "/.config/yarn/") {
        return LibraryManager::Yarn;
    }
    if has(&c, "/.bun/install/global/") {
        return LibraryManager::Bun;
    }

    // Any Node's global folder, on either platform layout, is npm's.
    if has(&c, "/lib/node_modules/") || has(&c, "/npm/node_modules/") || has(&c, "/node_modules/") {
        return LibraryManager::Npm;
    }
    if has(&c, "/.npm-global/") || has(&c, "/appdata/roaming/npm") {
        return LibraryManager::Npm;
    }

    LibraryManager::Unknown
}

/// Which app channel shipped `claude`, when it did not come from an npm-style manager. `None`
/// means it did: the library axis is the one that describes it.
pub fn detect_app_channel(paths: &MaybePaths, home: &str) -> AppChannel {
    let c = normalise(paths);
    if c.is_empty() {
        return AppChannel::None;
    }

    // An npm-style install wins: a path inside any package store is not an app channel, even when
    // it also sits under /opt/homebrew (brew's node + npm i -g).
    if detect_library_manager(paths, home) != LibraryManager::Unknown {
        return AppChannel::None;
    }

    if has(&c, "/winget/") || has(&c, "winget\\") || has(&c, "/microsoft/winget") {
        return AppChannel::Winget;
    }
    // Homebrew CASK (the app), as opposed to the node formula.
    if has(&c, "/caskroom/") || has(&c, "claude-code@latest") || has(&c, "/cellar/claude") {
        return AppChannel::HomebrewCask;
    }

    let h = normalise_home(home);
    if has(&c, "/.local/share/claude")
        || has(&c, "/.local/bin/claude")
        || has(&c, "/.claude/local/")
        || (!h.is_empty()
            && c.iter()
                .any(|p| p.starts_with(&format!("{h}/.claude/local/"))))
    {
        return AppChannel::Native;
    }
    if has(&c, "/usr/bin/") || has(&c, "/snap/") {
        return AppChannel::System;
    }

    AppChannel::None
}

/// The full coordinate for a set of paths.
pub fn detect_install_coordinate(paths: &MaybePaths, home: &str) -> InstallCoordinate {
    InstallCoordinate {
        runtime: detect_runtime_manager(paths, home),
        library: detect_library_manager(paths, home),
        channel: detect_app_channel(paths, home),
    }
}

/// Collapse a coordinate to the single-value [`PackageManager`].
///
/// The wire format and the CLI-update UI still speak that enum, and changing it would be a
/// separate, user-visible change. This keeps the old answer exactly as it was while the code above
/// reasons in coordinates.
pub fn to_package_manager(coord: &InstallCoordinate) -> PackageManager {
    match coord.channel {
        AppChannel::Winget => return PackageManager::Winget,
        AppChannel::HomebrewCask => return PackageManager::Homebrew,
        AppChannel::Native => return PackageManager::Native,
        _ => {}
    }

    match coord.library {
        LibraryManager::Volta => return PackageManager::Volta,
        LibraryManager::Pnpm => return PackageManager::Pnpm,
        LibraryManager::Yarn => return PackageManager::Yarn,
        LibraryManager::Npm => return PackageManager::Npm,
        _ => {}
    }

    // No package path to go on: fall back to what the runtime implies, which is what the old
    // single-axis detector did with a Node path.
    match coord.runtime {
        RuntimeManager::Volta => PackageManager::Volta,
        RuntimeManager::Homebrew => PackageManager::Homebrew,
        // These manage Node only; global packages under them belong to npm.
        RuntimeManager::Nvm
        | RuntimeManager::Fnm
        | RuntimeManager::Nodenv
        | RuntimeManager::Asdf
        | RuntimeManager::Mise
        | RuntimeManager::Proto
        | RuntimeManager::Nvs => PackageManager::Npm,
        _ => PackageManager::Unknown,
    }
}

/// Managers that can install an npm package. An app channel cannot.
pub fn can_install_npm_packages(library: LibraryManager) -> bool {
    library != LibraryManager::Unknown
}

/// EVERY library manager that could hold a copy on this machine.
///
/// Deleting has to consider all of them, not just the one that would install today: a package can
/// predate the current setup, or have been installed by hand with a different tool.
pub const ALL_LIBRARY_MANAGERS: [LibraryManager; 5] = [
    LibraryManager::Volta,
    LibraryManager::Npm,
    LibraryManager::Pnpm,
    LibraryManager::Yarn,
    LibraryManager::Bun,
];

/// The directory part of `path` under the separator rules of `platform` (`path.win32.dirname` /
/// `path.posix.dirname`).
fn dirname(path: &str, platform: Platform) -> String {
    let is_separator = |c: char| match platform {
        Platform::Windows => c == '\\' || c == '/',
        Platform::Unix => c == '/',
    };
    match path.rfind(is_separator) {
        None => ".".to_owned(),
        // The root keeps its separator: `/node` -> `/`, `C:\node.exe` -> `C:\`.
        Some(0) => path[..1].to_owned(),
        Some(i) if platform == Platform::Windows && path[..i].ends_with(':') => {
            path[..=i].to_owned()
        }
        Some(i) => path[..i].to_owned(),
    }
}

/// `path.<platform>.join(dir, name)` for a directory and a plain file name.
fn join(dir: &str, name: &str, platform: Platform) -> String {
    match platform {
        Platform::Windows => {
            let dir = dir.replace('/', "\\");
            if dir.ends_with('\\') {
                format!("{dir}{name}")
            } else {
                format!("{dir}\\{name}")
            }
        }
        Platform::Unix => {
            if dir.ends_with('/') {
                format!("{dir}{name}")
            } else {
                format!("{dir}/{name}")
            }
        }
    }
}

/// The launcher binary for a library manager, pinned to an absolute path when that is the only way
/// to be sure which one runs.
///
/// npm is the case that needs pinning: a GUI app's PATH is not the user's, so a bare `npm` can
/// belong to a different Node than the one whose global folder is meant. The npm next to a given
/// Node is by construction the one whose global folder that Node resolves from. The other managers
/// keep their own stores, unrelated to any Node prefix, so a PATH lookup is correct for them.
///
/// `platform` is the TARGET platform, not the one this code runs on.
pub fn launcher_for(
    library: LibraryManager,
    node_exec_path: &str,
    platform: Platform,
    exists: &dyn Fn(&str) -> bool,
) -> String {
    if library != LibraryManager::Npm {
        return if library == LibraryManager::Unknown {
            "npm".to_owned()
        } else {
            library.as_str().to_owned()
        };
    }

    let bin_dir = dirname(node_exec_path, platform);
    // Both platforms keep npm beside node; only the filename differs. Windows ships npm.cmd, which
    // runs in Command Prompt, PowerShell and Git Bash alike (npm.ps1 is blocked by the default
    // execution policy).
    let candidates: Vec<String> = match platform {
        Platform::Windows => vec![
            join(&bin_dir, "npm.cmd", platform),
            join(&bin_dir, "npm.exe", platform),
        ],
        Platform::Unix => vec![join(&bin_dir, "npm", platform)],
    };
    candidates
        .into_iter()
        .find(|c| exists(c))
        .unwrap_or_else(|| match platform {
            Platform::Windows => "npm.cmd".to_owned(),
            Platform::Unix => "npm".to_owned(),
        })
}

/// The npm `--prefix` that pins a global command to a given Node's global folder.
///
/// Choosing the right npm binary is not enough: npm resolves its global root from configuration,
/// and `npm_config_prefix` in the environment overrides everything, including which npm you ran. A
/// command that inherits that variable runs against a completely different prefix, prints "up to
/// date", exits 0 and removes nothing.
///
/// * unix: `<prefix>/bin/node` - the prefix is the directory ABOVE `bin`;
/// * win32: `<prefix>\node.exe` - the prefix is that directory itself.
///
/// `None` for non-npm managers, which keep their own stores and have no equivalent flag.
pub fn npm_prefix_for(
    library: LibraryManager,
    node_exec_path: &str,
    platform: Platform,
) -> Option<String> {
    if library != LibraryManager::Npm {
        return None;
    }
    let bin_dir = dirname(node_exec_path, platform);
    Some(match platform {
        Platform::Windows => bin_dir,
        Platform::Unix => dirname(&bin_dir, platform),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/Users/jake";

    fn runtime(path: &str) -> RuntimeManager {
        detect_runtime_manager(&[Some(path)], HOME)
    }

    #[test]
    fn recognises_the_version_managers_by_the_directories_they_create() {
        let cases = [
            (
                "/Users/jake/.volta/tools/image/node/24.7.0/bin/node",
                RuntimeManager::Volta,
            ),
            (
                "/Users/jake/.nvm/versions/node/v22.14.0/bin/node",
                RuntimeManager::Nvm,
            ),
            (
                "/Users/jake/.asdf/installs/nodejs/22.0.0/bin/node",
                RuntimeManager::Asdf,
            ),
            (
                "/Users/jake/.local/share/mise/installs/node/22.0.0/bin/node",
                RuntimeManager::Mise,
            ),
            (
                "/Users/jake/.nodenv/versions/22.0.0/bin/node",
                RuntimeManager::Nodenv,
            ),
            (
                "/Users/jake/.proto/tools/node/22.0.0/bin/node",
                RuntimeManager::Proto,
            ),
            (
                "/Users/jake/.nvs/node/22.0.0/x64/bin/node",
                RuntimeManager::Nvs,
            ),
            ("/opt/homebrew/bin/node", RuntimeManager::Homebrew),
            ("/usr/local/bin/node", RuntimeManager::System),
            ("/usr/bin/node", RuntimeManager::System),
        ];
        for (path, expected) in cases {
            assert_eq!(runtime(path), expected, "{path}");
        }
    }

    // fnm's macOS default sits under a directory WITH SPACES, which is also the path that broke a
    // login-shell command line elsewhere in this codebase.
    #[test]
    fn recognises_fnm_including_its_space_bearing_macos_location() {
        assert_eq!(
            runtime("/Users/jake/Library/Application Support/fnm/node-versions/v22.0.0/installation/bin/node"),
            RuntimeManager::Fnm
        );
        assert_eq!(
            runtime("/Users/jake/.fnm/aliases/default/bin/node"),
            RuntimeManager::Fnm
        );
    }

    // nvm is a shell function, never a binary on PATH, so `command -v nvm` finds nothing even on a
    // machine that uses it. Only its version directory can say.
    #[test]
    fn identifies_nvm_from_its_version_directory_which_is_the_only_evidence_there_is() {
        assert_eq!(
            runtime("/Users/jake/.nvm/versions/node/v20.0.0/bin/node"),
            RuntimeManager::Nvm
        );
    }

    #[test]
    fn the_runtime_is_unknown_when_nothing_matches() {
        assert_eq!(detect_runtime_manager(&[], HOME), RuntimeManager::Unknown);
        assert_eq!(runtime("/weird/place/node"), RuntimeManager::Unknown);
    }

    #[test]
    fn a_node_under_the_home_local_directory_is_the_systems() {
        assert_eq!(
            runtime("/Users/jake/.local/bin/node"),
            RuntimeManager::System
        );
        // Not when there is no home to compare against.
        assert_eq!(
            detect_runtime_manager(&[Some("/Users/jake/.local/bin/node")], ""),
            RuntimeManager::Unknown
        );
    }

    // THE bug this split exists for. Both paths are under ~/.volta, and a flat detector called
    // both "volta" - so removing with `volta uninstall` cleared the package store and left the
    // Node's npm globals untouched, still installed, still reported.
    #[test]
    fn separates_voltas_own_store_from_npm_globals_under_voltas_node() {
        let volta_store = "/Users/jake/.volta/tools/image/packages/@swttch/extend-kit/bin/ccb";
        let npm_under_volta =
            "/Users/jake/.volta/tools/image/node/24.7.0/lib/node_modules/@swttch/extend-kit";
        assert_eq!(
            detect_library_manager(&[Some(volta_store)], HOME),
            LibraryManager::Volta
        );
        assert_eq!(
            detect_library_manager(&[Some(npm_under_volta)], HOME),
            LibraryManager::Npm
        );
    }

    #[test]
    fn recognises_each_store_by_the_directory_it_owns() {
        let cases = [
            (
                "/Users/jake/Library/pnpm/global/5/node_modules/@swttch/extend-kit",
                LibraryManager::Pnpm,
            ),
            (
                "/Users/jake/.config/yarn/global/node_modules/@swttch/extend-kit",
                LibraryManager::Yarn,
            ),
            (
                "/Users/jake/.bun/install/global/node_modules/@swttch/extend-kit",
                LibraryManager::Bun,
            ),
            (
                "/opt/homebrew/lib/node_modules/@swttch/extend-kit",
                LibraryManager::Npm,
            ),
            (
                "/Users/jake/.npm-global/lib/node_modules/@swttch/extend-kit",
                LibraryManager::Npm,
            ),
            (
                "C:\\Users\\jake\\AppData\\Roaming\\npm\\node_modules\\@swttch\\extend-kit",
                LibraryManager::Npm,
            ),
        ];
        for (path, expected) in cases {
            assert_eq!(
                detect_library_manager(&[Some(path)], HOME),
                expected,
                "{path}"
            );
        }
    }

    #[test]
    fn the_library_is_unknown_for_a_path_that_is_in_no_package_store() {
        assert_eq!(
            detect_library_manager(&[Some("/Users/jake/.local/bin/claude")], HOME),
            LibraryManager::Unknown
        );
        assert_eq!(detect_library_manager(&[], HOME), LibraryManager::Unknown);
    }

    #[test]
    fn recognises_the_app_channels() {
        let channel = |path: &str| detect_app_channel(&[Some(path)], HOME);
        assert_eq!(
            channel("/Users/jake/.local/share/claude/claude"),
            AppChannel::Native
        );
        assert_eq!(
            channel("/Users/jake/.claude/local/claude"),
            AppChannel::Native
        );
        assert_eq!(
            channel("/opt/homebrew/Caskroom/claude-code/1.0/claude"),
            AppChannel::HomebrewCask
        );
        assert_eq!(
            channel("C:\\Users\\jake\\AppData\\Local\\Microsoft\\WinGet\\claude.exe"),
            AppChannel::Winget
        );
        assert_eq!(channel("/snap/bin/claude"), AppChannel::System);
        assert_eq!(detect_app_channel(&[], HOME), AppChannel::None);
    }

    // The home is compared lowercased, with its separators folded and one trailing separator
    // dropped, so the way Windows spells it does not matter.
    #[test]
    fn the_home_is_compared_in_the_form_the_paths_are_normalised_to() {
        assert_eq!(
            detect_runtime_manager(
                &[Some("C:\\Users\\Jake\\.local\\bin\\node.exe")],
                "C:\\Users\\Jake\\"
            ),
            RuntimeManager::System
        );
    }

    // brew installs BOTH a node formula and a claude cask, and only the second is an app channel.
    // An npm package that merely lives under /opt/homebrew came from npm, not from a cask.
    #[test]
    fn does_not_mistake_npm_under_homebrew_for_a_homebrew_cask() {
        assert_eq!(
            detect_app_channel(
                &[Some(
                    "/opt/homebrew/lib/node_modules/@anthropic-ai/claude-code/cli.js"
                )],
                HOME
            ),
            AppChannel::None
        );
    }

    // The combination a single enum could not express: brew provides the runtime, npm owns the
    // packages, and no app channel is involved.
    #[test]
    fn reports_brew_node_plus_npm_globals_as_exactly_that() {
        let coord = detect_install_coordinate(
            &[Some(
                "/opt/homebrew/lib/node_modules/@anthropic-ai/claude-code/cli.js",
            )],
            HOME,
        );
        assert_eq!(
            coord,
            InstallCoordinate {
                runtime: RuntimeManager::Homebrew,
                library: LibraryManager::Npm,
                channel: AppChannel::None,
            }
        );
    }

    #[test]
    fn reports_volta_runtime_plus_volta_store_separately_from_volta_runtime_plus_npm() {
        let in_volta_store = detect_install_coordinate(
            &[Some(
                "/Users/jake/.volta/tools/image/packages/@anthropic-ai/claude-code/bin/claude",
            )],
            HOME,
        );
        assert_eq!(in_volta_store.runtime, RuntimeManager::Volta);
        assert_eq!(in_volta_store.library, LibraryManager::Volta);

        let in_npm_globals = detect_install_coordinate(
            &[Some("/Users/jake/.volta/tools/image/node/24.7.0/lib/node_modules/@anthropic-ai/claude-code/cli.js")],
            HOME,
        );
        assert_eq!(in_npm_globals.runtime, RuntimeManager::Volta);
        assert_eq!(in_npm_globals.library, LibraryManager::Npm);
    }

    // The wire format and the CLI-update UI still speak one enum; collapsing must preserve the
    // answers those already relied on.
    #[test]
    fn to_package_manager_keeps_the_answers_the_flat_detector_gave() {
        let cases: [(&[&str], PackageManager); 8] = [
            (
                &[
                    "/Users/jake/.volta/bin/claude",
                    "/Users/jake/.volta/tools/image/packages/x/bin/claude",
                ],
                PackageManager::Volta,
            ),
            (
                &["/Users/jake/.nvm/versions/node/v22.14.0/lib/node_modules/x/cli.js"],
                PackageManager::Npm,
            ),
            (
                &["/Users/jake/Library/pnpm/global/5/node_modules/x"],
                PackageManager::Pnpm,
            ),
            (
                &["/Users/jake/.config/yarn/global/node_modules/x"],
                PackageManager::Yarn,
            ),
            (
                &["/Users/jake/.local/share/claude/claude"],
                PackageManager::Native,
            ),
            (
                &["/opt/homebrew/Caskroom/claude-code/1.0/claude"],
                PackageManager::Homebrew,
            ),
            (
                &["C:\\Users\\jake\\AppData\\Local\\Microsoft\\WinGet\\claude.exe"],
                PackageManager::Winget,
            ),
            (&["/usr/bin/claude"], PackageManager::Unknown),
        ];
        for (paths, expected) in cases {
            let paths: Vec<Option<&str>> = paths.iter().map(|p| Some(*p)).collect();
            assert_eq!(
                to_package_manager(&detect_install_coordinate(&paths, HOME)),
                expected,
                "{paths:?}"
            );
        }
    }

    #[test]
    fn the_wire_names_are_the_values_of_the_shared_enums() {
        assert_eq!(AppChannel::HomebrewCask.as_str(), "homebrew-cask");
        assert_eq!(PackageManager::Homebrew.to_string(), "homebrew");
        assert_eq!(RuntimeManager::N.as_str(), "n");
        assert_eq!(LibraryManager::Bun.as_str(), "bun");
        assert!(can_install_npm_packages(LibraryManager::Pnpm));
        assert!(!can_install_npm_packages(LibraryManager::Unknown));
        assert_eq!(ALL_LIBRARY_MANAGERS.len(), 5);
    }

    fn npm_sibling(path: &str) -> bool {
        path.ends_with("/npm") || path.ends_with("\\npm.cmd")
    }

    #[test]
    fn launcher_for_pins_npm_to_the_sibling_of_the_running_node() {
        assert_eq!(
            launcher_for(
                LibraryManager::Npm,
                "/Users/jake/.nvm/versions/node/v22.14.0/bin/node",
                Platform::Unix,
                &npm_sibling
            ),
            "/Users/jake/.nvm/versions/node/v22.14.0/bin/npm"
        );
    }

    #[test]
    fn launcher_for_builds_the_win32_sibling_with_backslashes_whatever_os_runs_this() {
        let win_exists = |p: &str| p == "C:\\Program Files\\nodejs\\npm.cmd";
        assert_eq!(
            launcher_for(
                LibraryManager::Npm,
                "C:\\Program Files\\nodejs\\node.exe",
                Platform::Windows,
                &win_exists
            ),
            "C:\\Program Files\\nodejs\\npm.cmd"
        );
    }

    #[test]
    fn launcher_for_falls_back_to_the_bare_name_when_there_is_no_sibling() {
        assert_eq!(
            launcher_for(
                LibraryManager::Npm,
                "/nowhere/bin/node",
                Platform::Unix,
                &|_| false
            ),
            "npm"
        );
        assert_eq!(
            launcher_for(
                LibraryManager::Npm,
                "C:\\nowhere\\node.exe",
                Platform::Windows,
                &|_| false
            ),
            "npm.cmd"
        );
    }

    #[test]
    fn launcher_for_leaves_the_other_stores_to_a_path_lookup() {
        for library in [
            LibraryManager::Volta,
            LibraryManager::Pnpm,
            LibraryManager::Yarn,
            LibraryManager::Bun,
        ] {
            assert_eq!(
                launcher_for(
                    library,
                    "/Users/jake/.nvm/versions/node/v22.14.0/bin/node",
                    Platform::Unix,
                    &npm_sibling
                ),
                library.as_str()
            );
        }
        assert_eq!(
            launcher_for(
                LibraryManager::Unknown,
                "/x/bin/node",
                Platform::Unix,
                &|_| false
            ),
            "npm"
        );
    }

    // Choosing the right npm binary is NOT enough: `npm_config_prefix` in the environment
    // overrides which global folder that npm acts on. Measured on a machine that had it set -
    // `npm uninstall -g` printed "up to date", exited 0 and removed nothing; the same command with
    // --prefix removed the package.
    #[test]
    fn npm_prefix_points_at_the_global_folder_of_the_given_node() {
        assert_eq!(
            npm_prefix_for(
                LibraryManager::Npm,
                "/Users/jake/.nvm/versions/node/v22.14.0/bin/node",
                Platform::Unix
            )
            .as_deref(),
            Some("/Users/jake/.nvm/versions/node/v22.14.0")
        );
    }

    // win32 keeps node.exe directly in the prefix, with no bin/ level to strip.
    #[test]
    fn npm_prefix_uses_the_directory_itself_on_win32() {
        assert_eq!(
            npm_prefix_for(
                LibraryManager::Npm,
                "C:\\Program Files\\nodejs\\node.exe",
                Platform::Windows
            )
            .as_deref(),
            Some("C:\\Program Files\\nodejs")
        );
    }

    #[test]
    fn npm_prefix_is_none_for_stores_that_have_no_such_flag() {
        for library in [
            LibraryManager::Volta,
            LibraryManager::Pnpm,
            LibraryManager::Yarn,
            LibraryManager::Bun,
        ] {
            assert_eq!(
                npm_prefix_for(
                    library,
                    "/Users/jake/.nvm/versions/node/v22.14.0/bin/node",
                    Platform::Unix
                ),
                None
            );
        }
    }

    #[test]
    fn dirname_follows_the_separator_rules_of_the_target_platform() {
        assert_eq!(dirname("/a/b/node", Platform::Unix), "/a/b");
        assert_eq!(dirname("/node", Platform::Unix), "/");
        assert_eq!(dirname("node", Platform::Unix), ".");
        assert_eq!(dirname("C:\\a\\node.exe", Platform::Windows), "C:\\a");
        assert_eq!(dirname("C:\\node.exe", Platform::Windows), "C:\\");
        assert_eq!(dirname("C:/a/node.exe", Platform::Windows), "C:/a");
        // A backslash is an ordinary file name character on unix.
        assert_eq!(dirname("a\\b", Platform::Unix), ".");
    }
}
