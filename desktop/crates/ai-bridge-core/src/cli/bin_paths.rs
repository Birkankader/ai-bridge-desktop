//! Well-known directories where the `claude` CLI (and other tools the app spawns) may live.
//!
//! Ports `backend/src/core/claude-bin-paths.ts` and its tests. An app started from the desktop
//! (Start menu, Finder, a launcher) inherits a minimal PATH that often omits these, so
//! [`super::augmented_path`] prepends the ones that exist.
//!
//! Pure and parameterised over the environment and the platform, so the set is testable without
//! touching the real environment. The `exists` filtering and the nvm probe stay in
//! `augmented_path` (those have side effects).
//!
//! `~/.claude/local` is where `claude migrate-installer` puts the CLI. The official installer
//! points the user's shell alias there, but a GUI-launched process cannot see shell aliases;
//! without this entry spawning `claude` fails for the (very common) migrated install (issue #76).

use super::env::{Env, Platform};
use std::path::PathBuf;

/// The user's home directory as the Node code found it: `HOME`, else `USERPROFILE`. On Windows the
/// order is reversed: a `HOME` exported by Git Bash is an MSYS path (`/c/Users/me`) that the
/// directories below would be built from, while `USERPROFILE` is always the real one (`Paths`
/// makes the same choice).
fn home_dir(env: &Env, platform: Platform) -> Option<String> {
    let (first, second) = match platform {
        Platform::Windows => ("USERPROFILE", "HOME"),
        Platform::Unix => ("HOME", "USERPROFILE"),
    };
    env.get(first)
        .or_else(|| env.get(second))
        .filter(|home| !home.is_empty())
        .map(str::to_owned)
}

/// The candidate directories, most specific first. Empty when no home directory can be found.
pub fn candidate_bin_dirs(env: &Env, platform: Platform) -> Vec<PathBuf> {
    let Some(home) = home_dir(env, platform) else {
        return Vec::new();
    };
    let home = PathBuf::from(home);

    let mut dirs: Vec<PathBuf> = vec![
        home.join(".claude").join("local"),   // claude migrate-installer
        home.join(".local").join("bin"),      // pipx / manual / claude install.sh
        home.join(".npm-global").join("bin"), // npm global (custom prefix)
        home.join(".volta").join("bin"),      // volta
        home.join(".fnm")
            .join("aliases")
            .join("default")
            .join("bin"), // fnm
    ];

    match platform {
        Platform::Windows => {
            let app_data = env
                .get("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("AppData").join("Roaming"));
            let local_app_data = env
                .get("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("AppData").join("Local"));
            dirs.push(app_data.join("npm")); // npm global install default on Windows
            dirs.push(local_app_data.join("Volta").join("bin")); // volta (Windows)
            dirs.push(home.join("scoop").join("shims")); // scoop
        }
        Platform::Unix => {
            dirs.push(PathBuf::from("/usr/local/bin")); // macOS default / homebrew (Intel)
            dirs.push(PathBuf::from("/opt/homebrew/bin")); // homebrew (Apple Silicon)
        }
    }

    // Docker Desktop keeps its CLI here and does not always add it to the PATH a GUI-launched
    // process inherits. Needed since the backend started removing the containers an MCP server
    // leaves behind (#363); last of the candidates so it cannot shadow a tool an earlier directory
    // provides.
    dirs.push(home.join(".docker").join("bin"));
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn home() -> PathBuf {
        PathBuf::from("/Users/me")
    }

    fn env_with_home() -> Env {
        Env::new().with("HOME", "/Users/me")
    }

    fn position(dirs: &[PathBuf], wanted: &Path) -> usize {
        dirs.iter().position(|d| d == wanted).expect("present")
    }

    #[test]
    fn returns_nothing_when_no_home_directory_can_be_determined() {
        assert!(candidate_bin_dirs(&Env::new(), Platform::Unix).is_empty());
    }

    #[test]
    fn includes_the_claude_migrate_installer_location() {
        let dirs = candidate_bin_dirs(&env_with_home(), Platform::Unix);
        assert!(dirs.contains(&home().join(".claude").join("local")));
    }

    #[test]
    fn ranks_claude_local_ahead_of_local_bin() {
        let dirs = candidate_bin_dirs(&env_with_home(), Platform::Unix);
        assert!(
            position(&dirs, &home().join(".claude").join("local"))
                < position(&dirs, &home().join(".local").join("bin"))
        );
    }

    #[test]
    fn includes_the_common_manager_bin_dirs_on_macos() {
        let dirs = candidate_bin_dirs(&env_with_home(), Platform::Unix);
        for wanted in [
            home().join(".local").join("bin"),
            home().join(".npm-global").join("bin"),
            home().join(".volta").join("bin"),
            home()
                .join(".fnm")
                .join("aliases")
                .join("default")
                .join("bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
        ] {
            assert!(dirs.contains(&wanted), "{wanted:?}");
        }
    }

    #[test]
    fn does_not_include_unix_only_dirs_on_windows() {
        let dirs = candidate_bin_dirs(&env_with_home(), Platform::Windows);
        assert!(!dirs.contains(&PathBuf::from("/usr/local/bin")));
        assert!(!dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
    }

    #[test]
    fn includes_windows_bin_dirs_and_still_includes_claude_local() {
        let env = env_with_home()
            .with("APPDATA", "C:\\Users\\me\\AppData\\Roaming")
            .with("LOCALAPPDATA", "C:\\Users\\me\\AppData\\Local");
        let dirs = candidate_bin_dirs(&env, Platform::Windows);
        assert!(dirs.contains(&home().join(".claude").join("local")));
        assert!(dirs.contains(&Path::new("C:\\Users\\me\\AppData\\Roaming").join("npm")));
        assert!(dirs.contains(
            &Path::new("C:\\Users\\me\\AppData\\Local")
                .join("Volta")
                .join("bin")
        ));
        assert!(dirs.contains(&home().join("scoop").join("shims")));
    }

    #[test]
    fn falls_back_to_userprofile_when_home_is_absent() {
        let env = Env::new().with("USERPROFILE", "/Users/me");
        let dirs = candidate_bin_dirs(&env, Platform::Unix);
        assert!(dirs.contains(&home().join(".claude").join("local")));
    }

    #[test]
    fn prefers_userprofile_over_an_msys_home_on_windows() {
        let env = Env::new()
            .with("HOME", "/c/Users/me")
            .with("USERPROFILE", "C:\\Users\\me");
        let dirs = candidate_bin_dirs(&env, Platform::Windows);
        assert!(dirs.contains(&Path::new("C:\\Users\\me").join(".claude").join("local")));
    }

    #[test]
    fn docker_comes_last_so_it_cannot_shadow_an_earlier_tool() {
        let dirs = candidate_bin_dirs(&env_with_home(), Platform::Unix);
        assert_eq!(dirs.last(), Some(&home().join(".docker").join("bin")));
    }
}
