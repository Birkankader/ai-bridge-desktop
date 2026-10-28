//! A PATH that includes the well-known bin directories where the CLIs we spawn (`claude`,
//! `docker`, ...) are likely installed.
//!
//! Ports `backend/src/core/augmented-path.ts` and its tests. An app started from the desktop hands
//! its children a minimal PATH that often omits nvm / volta / homebrew; without this a tool the
//! user has clearly installed (`brew install claude-code`) is invisible to our `which` lookups
//! (issues #59 / #76).
//!
//! The nvm probe asks `bash` for the current node and so is POSIX only. nvm.sh is a POSIX script,
//! and on Windows a bare `bash` resolves through PATH to `System32\bash.exe` (the WSL launcher),
//! which would start WSL for nothing. nvm-windows ships no nvm.sh and its active node is already
//! on PATH through `NVM_SYMLINK`.

use super::bin_paths::candidate_bin_dirs;
use super::env::{Env, Platform};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const NVM_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// The two side effects of building the PATH, so a test can stand in for them.
pub struct PathProbes<'a> {
    /// `existsSync`
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// The path `nvm which current` prints after sourcing the given `nvm.sh`, if it ran.
    pub nvm_current_node: &'a dyn Fn(&Path) -> Option<String>,
}

/// `PATH` for `env` with the existing well-known directories first. Returns `PATH` unchanged when
/// there is no home directory or none of the directories exist.
pub fn build_augmented_path_with(env: &Env, platform: Platform, probes: &PathProbes) -> String {
    let base_path = env.get("PATH").unwrap_or("").to_owned();
    let mut extra_dirs = candidate_bin_dirs(env, platform);
    if extra_dirs.is_empty() {
        return base_path; // no home directory
    }

    if platform == Platform::Unix {
        let home = home_of(env, platform);
        let nvm_dir = env
            .get("NVM_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".nvm"));
        let nvm_script = nvm_dir.join("nvm.sh");
        if (probes.exists)(&nvm_script) {
            if let Some(current) = (probes.nvm_current_node)(&nvm_script) {
                let current = current.trim();
                if let Some(slash) = current.rfind('/') {
                    if slash > 0 {
                        extra_dirs.push(PathBuf::from(&current[..slash]));
                    }
                }
            }
        }
    }

    let priority: Vec<String> = extra_dirs
        .into_iter()
        .filter(|dir| (probes.exists)(dir))
        .map(|dir| dir.to_string_lossy().into_owned())
        .collect();
    if priority.is_empty() {
        return base_path;
    }
    let delimiter = platform.path_delimiter();
    let priority_set: HashSet<&str> = priority.iter().map(String::as_str).collect();
    let remaining: Vec<&str> = base_path
        .split(delimiter)
        .filter(|dir| !priority_set.contains(dir))
        .collect();
    format!(
        "{}{delimiter}{}",
        priority.join(&delimiter.to_string()),
        remaining.join(&delimiter.to_string())
    )
}

fn home_of(env: &Env, platform: Platform) -> PathBuf {
    let (first, second) = match platform {
        Platform::Windows => ("USERPROFILE", "HOME"),
        Platform::Unix => ("HOME", "USERPROFILE"),
    };
    PathBuf::from(env.get(first).or_else(|| env.get(second)).unwrap_or(""))
}

/// [`build_augmented_path_with`] against the real file system and a real `bash`.
pub fn build_augmented_path(env: &Env, platform: Platform) -> String {
    build_augmented_path_with(
        env,
        platform,
        &PathProbes {
            exists: &|path| path.exists(),
            nvm_current_node: &probe_nvm,
        },
    )
}

/// Ask bash for the node nvm would use. Any failure means "nvm not available".
fn probe_nvm(nvm_script: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::process::{Command, Stdio};

        // Validate the path is real (prevent injection through NVM_DIR), and escape single quotes
        // for safe embedding in the bash command: ' -> '\''
        let resolved = nvm_script.canonicalize().ok()?;
        let escaped = resolved.to_string_lossy().replace('\'', "'\\''");
        let mut child = Command::new("bash")
            .arg("-c")
            .arg(format!(
                "source '{escaped}' --no-use 2>/dev/null && nvm which current 2>/dev/null"
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdout = child.stdout.take()?;
        let reader = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stdout.read_to_string(&mut text);
            text
        });
        let deadline = Instant::now() + NVM_PROBE_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
        let text = reader.join().ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
    #[cfg(not(unix))]
    {
        let _ = (nvm_script, NVM_PROBE_TIMEOUT, Instant::now());
        None
    }
}

// Computed once: the set of well-known dirs does not change during a run, and the nvm probe
// spawns bash (worth caching).
static CACHED_PATH: OnceLock<String> = OnceLock::new();

/// The augmented PATH of this process, computed lazily and cached for its lifetime.
pub fn augmented_path() -> &'static str {
    CACHED_PATH.get_or_init(|| build_augmented_path(&Env::from_process(), Platform::current()))
}

/// The process environment with `PATH` replaced by the augmented PATH. `extra` is applied after
/// PATH, so it can override or add variables (including `PATH` itself).
pub fn augmented_env(extra: Option<&Env>) -> Env {
    let mut env = Env::from_process();
    env.set("PATH", augmented_path());
    if let Some(extra) = extra {
        env.extend(extra);
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn existing<'a>(dirs: &'a [&'a str]) -> impl Fn(&Path) -> bool + 'a {
        move |path| dirs.iter().any(|d| Path::new(d) == path)
    }

    #[test]
    fn puts_existing_well_known_dirs_ahead_of_the_rest_of_path() {
        let volta = Path::new("/Users/me").join(".volta").join("bin");
        let volta_text = volta.to_string_lossy().into_owned();
        let env = Env::new()
            .with("HOME", "/Users/me")
            .with("PATH", format!("/usr/bin:{volta_text}:/bin"));
        let exists = move |p: &Path| p == volta;
        let path = build_augmented_path_with(
            &env,
            Platform::Unix,
            &PathProbes {
                exists: &exists,
                nvm_current_node: &|_| None,
            },
        );
        // Moved to the front, not repeated further down.
        assert_eq!(path, format!("{volta_text}:/usr/bin:/bin"));
    }

    #[test]
    fn returns_the_path_unchanged_when_nothing_exists_or_there_is_no_home() {
        let env = Env::new()
            .with("HOME", "/Users/me")
            .with("PATH", "/usr/bin");
        let none = |_: &Path| false;
        let probes = PathProbes {
            exists: &none,
            nvm_current_node: &|_| None,
        };
        assert_eq!(
            build_augmented_path_with(&env, Platform::Unix, &probes),
            "/usr/bin"
        );
        let no_home = Env::new().with("PATH", "/usr/bin");
        assert_eq!(
            build_augmented_path_with(&no_home, Platform::Unix, &probes),
            "/usr/bin"
        );
    }

    #[test]
    fn uses_the_platform_delimiter() {
        let env = Env::new()
            .with("USERPROFILE", "C:\\Users\\me")
            .with("PATH", "C:\\Windows");
        let scoop = Path::new("C:\\Users\\me").join("scoop").join("shims");
        let scoop_text = scoop.to_string_lossy().into_owned();
        let exists = move |p: &Path| p == scoop;
        let path = build_augmented_path_with(
            &env,
            Platform::Windows,
            &PathProbes {
                exists: &exists,
                nvm_current_node: &|_| None,
            },
        );
        assert_eq!(path, format!("{scoop_text};C:\\Windows"));
    }

    // The nvm probe: runs bash to ask nvm for the current node when nvm.sh exists (POSIX).
    #[test]
    fn asks_nvm_for_the_current_node_when_nvm_sh_exists() {
        let env = Env::new()
            .with("HOME", "/Users/me")
            .with("NVM_DIR", "/nvm")
            .with("PATH", "/usr/bin");
        let probed = Cell::new(0);
        let exists = existing(&["/nvm/nvm.sh", "/nvm/versions/node/v22/bin"]);
        let nvm = |script: &Path| {
            probed.set(probed.get() + 1);
            assert_eq!(script, Path::new("/nvm").join("nvm.sh"));
            Some("/nvm/versions/node/v22/bin/node\n".to_owned())
        };
        let path = build_augmented_path_with(
            &env,
            Platform::Unix,
            &PathProbes {
                exists: &exists,
                nvm_current_node: &nvm,
            },
        );
        assert_eq!(probed.get(), 1);
        assert_eq!(path, "/nvm/versions/node/v22/bin:/usr/bin");
    }

    #[test]
    fn does_not_run_the_probe_when_nvm_sh_is_missing() {
        let env = Env::new().with("HOME", "/Users/me").with("NVM_DIR", "/nvm");
        let probed = Cell::new(0);
        let exists = existing(&[]);
        let nvm = |_: &Path| {
            probed.set(probed.get() + 1);
            None
        };
        build_augmented_path_with(
            &env,
            Platform::Unix,
            &PathProbes {
                exists: &exists,
                nvm_current_node: &nvm,
            },
        );
        assert_eq!(probed.get(), 0);
    }

    // Never runs bash on Windows, even when nvm.sh exists.
    #[test]
    fn never_runs_bash_on_windows_even_when_nvm_sh_exists() {
        let env = Env::new()
            .with("USERPROFILE", "C:\\Users\\me")
            .with("NVM_DIR", "C:\\nvm");
        let probed = Cell::new(0);
        let everything = |_: &Path| true;
        let nvm = |_: &Path| {
            probed.set(probed.get() + 1);
            Some("/nvm/bin/node".to_owned())
        };
        build_augmented_path_with(
            &env,
            Platform::Windows,
            &PathProbes {
                exists: &everything,
                nvm_current_node: &nvm,
            },
        );
        assert_eq!(probed.get(), 0);
    }

    #[test]
    fn augmented_path_is_cached_and_stable_across_calls() {
        assert_eq!(augmented_path(), augmented_path());
        assert!(std::ptr::eq(augmented_path(), augmented_path()));
    }

    #[test]
    fn augmented_env_sets_path_to_the_augmented_path() {
        assert_eq!(augmented_env(None).get("PATH"), Some(augmented_path()));
    }

    #[test]
    fn augmented_env_preserves_other_process_variables() {
        // The process environment of the test harness always has something besides PATH.
        let process = Env::from_process();
        let env = augmented_env(None);
        let (name, value) = process
            .iter()
            .find(|(name, _)| !name.eq_ignore_ascii_case("PATH"))
            .expect("a variable besides PATH");
        assert_eq!(env.get(name), Some(value));
    }

    #[test]
    fn augmented_env_applies_extra_variables_alongside_path() {
        let env = augmented_env(Some(&Env::new().with("AI_BRIDGE_AUG_TEST", "bar")));
        assert_eq!(env.get("AI_BRIDGE_AUG_TEST"), Some("bar"));
        assert_eq!(env.get("PATH"), Some(augmented_path()));
    }

    #[test]
    fn augmented_env_lets_extra_override_path_when_explicitly_provided() {
        let env = augmented_env(Some(&Env::new().with("PATH", "/custom/bin")));
        assert_eq!(env.get("PATH"), Some("/custom/bin"));
    }
}
