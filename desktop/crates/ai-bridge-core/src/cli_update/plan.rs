//! Which command updates the CLI, and whether there is anything to update to.
//!
//! Ports `backend/src/core/cli-update.ts` and `backend/src/core/__tests__/cli-update.test.ts`.
//! Every function is pure: the install method is inferred from paths the caller resolved, so the
//! whole matrix is testable without touching the machine.
//!
//! CLI equivalence: the update runs the command a CLI user would run to update the way they
//! installed (`npm install -g`, `pnpm add -g`, `yarn global add`, `volta install`, `claude update`,
//! `brew upgrade`, `winget upgrade`). Nothing here talks to a private update protocol.

use super::install_coordinate::{
    detect_install_coordinate, to_package_manager, MaybePaths, PackageManager,
};
use serde_json::Value;

pub const CLAUDE_NPM_PACKAGE: &str = "@anthropic-ai/claude-code";

/// The update affordance a package manager supports (`UpdateMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateMode {
    /// The manager can install a specific version: the UI offers stable / latest.
    Versioned,
    /// One upgrade command, no version targeting: a plain Update button.
    Simple,
    /// No non-interactive update path: no affordance.
    None,
}

impl UpdateMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Versioned => "versioned",
            Self::Simple => "simple",
            Self::None => "none",
        }
    }
}

/// Infer how the running `claude` binary was installed from its resolved path(s).
///
/// Pass every path you know for the binary - the lookup result AND its real path - because the
/// *shim* location (e.g. `~/.volta/bin`) and the *target* (e.g. `.../lib/node_modules/...`) each
/// reveal a different install method. A `/usr/local/bin/claude` symlink says nothing; its real
/// path into `node_modules` says "npm".
pub fn detect_package_manager(paths: &MaybePaths, home: &str) -> PackageManager {
    to_package_manager(&detect_install_coordinate(paths, home))
}

/// Which Homebrew cask the binary belongs to: the stable `claude-code` or the `claude-code@latest`
/// channel. Derived from the Caskroom path segment so `brew upgrade` targets the cask the user
/// actually installed.
pub fn detect_homebrew_cask(paths: &MaybePaths) -> String {
    let joined = paths
        .iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("/")
        .to_lowercase();
    if joined.contains("claude-code@latest") {
        "claude-code@latest".to_owned()
    } else {
        "claude-code".to_owned()
    }
}

/// The update affordance a package manager supports.
pub fn update_mode_for(pm: PackageManager) -> UpdateMode {
    match pm {
        PackageManager::Npm
        | PackageManager::Pnpm
        | PackageManager::Yarn
        | PackageManager::Volta => UpdateMode::Versioned,
        PackageManager::Native | PackageManager::Homebrew | PackageManager::Winget => {
            UpdateMode::Simple
        }
        PackageManager::Unknown => UpdateMode::None,
    }
}

/// `parseInt(text, 10)`: the leading integer of `text`, `None` for NaN.
fn parse_int(text: &str) -> Option<i128> {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let magnitude = digits[..end].chars().fold(0i128, |n, c| {
        n.saturating_mul(10)
            .saturating_add(i128::from(c.to_digit(10).unwrap_or(0)))
    });
    Some(if negative { -magnitude } else { magnitude })
}

/// True when `latest` is a strictly higher semver than `current`.
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let l: Vec<Option<i128>> = latest.split('.').map(parse_int).collect();
    let c: Vec<Option<i128>> = current.split('.').map(parse_int).collect();
    for i in 0..l.len().max(c.len()) {
        // A part that is missing counts as 0; a part that is not a number settles it as "no".
        let lv = l.get(i).copied().unwrap_or(Some(0));
        let cv = c.get(i).copied().unwrap_or(Some(0));
        let (Some(lv), Some(cv)) = (lv, cv) else {
            return false;
        };
        if lv > cv {
            return true;
        }
        if lv < cv {
            return false;
        }
    }
    false
}

/// Whether an update should be offered: a known mode AND a newer version exists.
pub fn is_cli_updatable(mode: UpdateMode, current: Option<&str>, latest: Option<&str>) -> bool {
    if mode == UpdateMode::None {
        return false;
    }
    match (current, latest) {
        (Some(current), Some(latest)) if !current.is_empty() && !latest.is_empty() => {
            is_newer_version(latest, current)
        }
        _ => false,
    }
}

/// The dist-tags `npm view <pkg> dist-tags --json` printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DistTags {
    pub stable: Option<String>,
    pub latest: Option<String>,
}

/// Parse the JSON emitted by `npm view <pkg> dist-tags --json`. Anything that is not an object, and
/// a tag that is not a string, is `None`.
pub fn parse_dist_tags(json: &str) -> DistTags {
    let Ok(Value::Object(tags)) = serde_json::from_str::<Value>(json) else {
        return DistTags::default();
    };
    let pick = |key: &str| tags.get(key).and_then(Value::as_str).map(str::to_owned);
    DistTags {
        stable: pick("stable"),
        latest: pick("latest"),
    }
}

/// A command and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCommand {
    pub command: String,
    pub args: Vec<String>,
}

fn command(command: &str, args: &[&str]) -> UpdateCommand {
    UpdateCommand {
        command: command.to_owned(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

/// The install-method-specific command that updates the CLI in place.
///
/// VERSIONED managers take a concrete `version` (the UI resolves a dist-tag to a number first -
/// some managers do not honour `@stable`). SIMPLE managers ignore it and update to the latest of
/// their channel. `None` for an unknown install (no path).
///
/// NATIVE returns `claude update`; the caller substitutes the resolved `claude` binary for the
/// bare `claude` command. HOMEBREW targets the given cask (the stable `claude-code` by default).
pub fn build_update_command(
    pm: PackageManager,
    version: Option<&str>,
    homebrew_cask: &str,
) -> Option<UpdateCommand> {
    let spec = match version.filter(|v| !v.is_empty()) {
        Some(version) => format!("{CLAUDE_NPM_PACKAGE}@{version}"),
        None => format!("{CLAUDE_NPM_PACKAGE}@latest"),
    };
    Some(match pm {
        PackageManager::Npm => command("npm", &["install", "-g", &spec]),
        PackageManager::Pnpm => command("pnpm", &["add", "-g", &spec]),
        PackageManager::Yarn => command("yarn", &["global", "add", &spec]),
        PackageManager::Volta => command("volta", &["install", &spec]),
        PackageManager::Native => command("claude", &["update"]),
        PackageManager::Homebrew => command("brew", &["upgrade", homebrew_cask]),
        PackageManager::Winget => {
            command("winget", &["upgrade", "--id", "Anthropic.ClaudeCode", "-e"])
        }
        PackageManager::Unknown => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/Users/dev";

    fn detect(paths: &[&str]) -> PackageManager {
        let paths: Vec<Option<&str>> = paths.iter().map(|p| Some(*p)).collect();
        detect_package_manager(&paths, HOME)
    }

    #[test]
    fn detects_volta_from_the_shim_path() {
        assert_eq!(
            detect(&[
                "/Users/dev/.volta/bin/claude",
                "/Users/dev/.volta/bin/volta-shim"
            ]),
            PackageManager::Volta
        );
    }

    #[test]
    fn detects_npm_from_a_usr_local_symlink_that_realpaths_into_node_modules() {
        assert_eq!(
            detect(&[
                "/usr/local/bin/claude",
                "/usr/local/lib/node_modules/@anthropic-ai/claude-code/cli.js"
            ]),
            PackageManager::Npm
        );
    }

    #[test]
    fn detects_npm_via_an_nvm_bin_path() {
        assert_eq!(
            detect(&["/Users/dev/.nvm/versions/node/v20.11.0/bin/claude"]),
            PackageManager::Npm
        );
    }

    #[test]
    fn detects_pnpm_even_when_its_store_lives_under_home_local() {
        assert_eq!(
            detect(&["/Users/dev/.local/share/pnpm/claude"]),
            PackageManager::Pnpm
        );
    }

    #[test]
    fn detects_the_native_installer_under_home_local_bin() {
        assert_eq!(
            detect(&["/Users/dev/.local/bin/claude"]),
            PackageManager::Native
        );
    }

    #[test]
    fn detects_homebrew_from_a_cellar_or_caskroom_path() {
        assert_eq!(
            detect(&[
                "/opt/homebrew/bin/claude",
                "/opt/homebrew/Caskroom/claude-code/2.1.0/claude"
            ]),
            PackageManager::Homebrew
        );
    }

    #[test]
    fn detects_winget_on_windows() {
        let paths = [Some(
            "C:\\Users\\dev\\AppData\\Local\\Microsoft\\WinGet\\Packages\\Anthropic.ClaudeCode_x\\claude.exe",
        )];
        assert_eq!(
            detect_package_manager(&paths, "C:\\Users\\dev"),
            PackageManager::Winget
        );
    }

    #[test]
    fn detects_npm_from_the_windows_appdata_roaming_npm_path() {
        let paths = [Some("C:\\Users\\dev\\AppData\\Roaming\\npm\\claude.cmd")];
        assert_eq!(
            detect_package_manager(&paths, "C:\\Users\\dev"),
            PackageManager::Npm
        );
    }

    #[test]
    fn a_usr_bin_system_path_is_unknown() {
        assert_eq!(detect(&["/usr/bin/claude"]), PackageManager::Unknown);
    }

    #[test]
    fn no_path_at_all_is_unknown() {
        assert_eq!(
            detect_package_manager(&[None, None, Some("")], HOME),
            PackageManager::Unknown
        );
    }

    #[test]
    fn the_homebrew_cask_defaults_to_the_stable_claude_code() {
        assert_eq!(
            detect_homebrew_cask(&[Some("/opt/homebrew/Caskroom/claude-code/2.1.0/claude")]),
            "claude-code"
        );
    }

    #[test]
    fn the_latest_cask_is_detected_from_the_caskroom_path() {
        assert_eq!(
            detect_homebrew_cask(&[
                Some("/opt/homebrew/bin/claude"),
                Some("/opt/homebrew/Caskroom/claude-code@latest/2.1.5/claude")
            ]),
            "claude-code@latest"
        );
    }

    #[test]
    fn node_package_managers_update_by_version() {
        for pm in [
            PackageManager::Npm,
            PackageManager::Pnpm,
            PackageManager::Yarn,
            PackageManager::Volta,
        ] {
            assert_eq!(update_mode_for(pm), UpdateMode::Versioned);
        }
    }

    #[test]
    fn native_homebrew_and_winget_update_with_a_single_button() {
        for pm in [
            PackageManager::Native,
            PackageManager::Homebrew,
            PackageManager::Winget,
        ] {
            assert_eq!(update_mode_for(pm), UpdateMode::Simple);
        }
    }

    #[test]
    fn an_unknown_install_has_no_update_mode() {
        assert_eq!(update_mode_for(PackageManager::Unknown), UpdateMode::None);
        assert_eq!(UpdateMode::Versioned.as_str(), "versioned");
        assert_eq!(UpdateMode::Simple.as_str(), "simple");
        assert_eq!(UpdateMode::None.as_str(), "none");
    }

    #[test]
    fn compares_semver_components_numerically() {
        assert!(is_newer_version("2.1.197", "2.1.179"));
        assert!(!is_newer_version("2.1.179", "2.1.197"));
        assert!(!is_newer_version("2.1.179", "2.1.179"));
        assert!(is_newer_version("2.2.0", "2.1.999"));
    }

    #[test]
    fn nine_is_not_newer_than_ten() {
        assert!(!is_newer_version("2.1.9", "2.1.10"));
        assert!(is_newer_version("2.1.10", "2.1.9"));
    }

    // `parseInt` reads the leading integer and gives up on text that does not start with one;
    // a missing part counts as zero.
    #[test]
    fn follows_parse_int_for_odd_version_text() {
        assert!(is_newer_version("2.1.10-beta", "2.1.9"));
        assert!(!is_newer_version("2.1.x", "2.1.0"));
        assert!(!is_newer_version("2.1.0", "2.1.x"));
        assert!(is_newer_version("2.1.1", "2.1"));
        assert!(!is_newer_version("2.1", "2.1.1"));
        assert!(!is_newer_version("", "2.1.1"));
    }

    #[test]
    fn nothing_is_updatable_without_a_mode() {
        assert!(!is_cli_updatable(
            UpdateMode::None,
            Some("2.1.0"),
            Some("2.1.5")
        ));
    }

    #[test]
    fn nothing_is_updatable_when_a_version_is_missing() {
        assert!(!is_cli_updatable(UpdateMode::Simple, None, Some("2.1.5")));
        assert!(!is_cli_updatable(UpdateMode::Simple, Some("2.1.0"), None));
        assert!(!is_cli_updatable(
            UpdateMode::Simple,
            Some(""),
            Some("2.1.5")
        ));
    }

    #[test]
    fn a_newer_version_with_an_update_mode_is_updatable() {
        assert!(is_cli_updatable(
            UpdateMode::Versioned,
            Some("2.1.0"),
            Some("2.1.5")
        ));
        assert!(!is_cli_updatable(
            UpdateMode::Simple,
            Some("2.1.5"),
            Some("2.1.5")
        ));
    }

    #[test]
    fn extracts_stable_and_latest_from_the_dist_tags() {
        assert_eq!(
            parse_dist_tags(r#"{"stable":"2.1.185","latest":"2.1.197","next":"2.1.197"}"#),
            DistTags {
                stable: Some("2.1.185".into()),
                latest: Some("2.1.197".into())
            }
        );
    }

    #[test]
    fn malformed_dist_tags_are_nulls() {
        assert_eq!(parse_dist_tags("not json"), DistTags::default());
        assert_eq!(parse_dist_tags(""), DistTags::default());
        assert_eq!(parse_dist_tags("null"), DistTags::default());
        assert_eq!(parse_dist_tags("[1]"), DistTags::default());
        assert_eq!(
            parse_dist_tags(r#"{"stable":7,"latest":null}"#),
            DistTags::default()
        );
    }

    #[test]
    fn a_missing_dist_tag_is_null() {
        assert_eq!(
            parse_dist_tags(r#"{"latest":"2.1.197"}"#),
            DistTags {
                stable: None,
                latest: Some("2.1.197".into())
            }
        );
    }

    fn built(pm: PackageManager, version: Option<&str>) -> Option<UpdateCommand> {
        build_update_command(pm, version, "claude-code")
    }

    fn pkg(version: &str) -> String {
        format!("{CLAUDE_NPM_PACKAGE}@{version}")
    }

    #[test]
    fn builds_a_versioned_npm_command() {
        assert_eq!(
            built(PackageManager::Npm, Some("2.1.185")),
            Some(UpdateCommand {
                command: "npm".into(),
                args: vec!["install".into(), "-g".into(), pkg("2.1.185")]
            })
        );
    }

    #[test]
    fn builds_a_versioned_volta_command() {
        assert_eq!(
            built(PackageManager::Volta, Some("2.1.185")),
            Some(UpdateCommand {
                command: "volta".into(),
                args: vec!["install".into(), pkg("2.1.185")]
            })
        );
    }

    #[test]
    fn builds_pnpm_and_yarn_commands() {
        assert_eq!(
            built(PackageManager::Pnpm, Some("2.1.185")).unwrap().args,
            ["add", "-g", pkg("2.1.185").as_str()]
        );
        assert_eq!(
            built(PackageManager::Yarn, Some("2.1.185")).unwrap().args,
            ["global", "add", pkg("2.1.185").as_str()]
        );
    }

    #[test]
    fn a_versioned_command_without_a_version_asks_for_latest() {
        assert_eq!(
            built(PackageManager::Npm, None).unwrap().args,
            ["install", "-g", pkg("latest").as_str()]
        );
        // An empty version is no version (`version ? ... : ...`).
        assert_eq!(
            built(PackageManager::Npm, Some("")).unwrap().args,
            ["install", "-g", pkg("latest").as_str()]
        );
    }

    #[test]
    fn native_ignores_the_version_and_runs_claude_update() {
        assert_eq!(
            built(PackageManager::Native, Some("2.1.185")),
            Some(UpdateCommand {
                command: "claude".into(),
                args: vec!["update".into()]
            })
        );
    }

    #[test]
    fn homebrew_targets_the_given_cask() {
        assert_eq!(
            build_update_command(PackageManager::Homebrew, None, "claude-code@latest"),
            Some(UpdateCommand {
                command: "brew".into(),
                args: vec!["upgrade".into(), "claude-code@latest".into()]
            })
        );
    }

    #[test]
    fn winget_upgrades_the_pinned_package_id() {
        assert_eq!(
            built(PackageManager::Winget, None),
            Some(UpdateCommand {
                command: "winget".into(),
                args: ["upgrade", "--id", "Anthropic.ClaudeCode", "-e"]
                    .map(String::from)
                    .to_vec()
            })
        );
    }

    #[test]
    fn an_unknown_install_has_no_command() {
        assert_eq!(built(PackageManager::Unknown, Some("2.1.0")), None);
    }
}
