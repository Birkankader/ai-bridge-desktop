//! Finding the `claude` binary: the `cliPath` setting, else `claude` on the augmented PATH.
//!
//! Ports `Claude.command`, `Claude.which` and `Claude.resolveLauncher`
//! (`backend/src/core/claude.ts`) and `Command.which` (`backend/src/core/command.ts`).
//!
//! The Node backend ran `where claude` / `which claude` for this and decoded the OEM-codepage
//! output. The lookup here is done in-process against the augmented PATH instead: the same
//! directory order, no process to start, no console codepage to decode, and nothing to cache (a
//! fresh `claude install` is found at once). On Windows it lists what `where` lists, for every
//! PATH directory the exact file name first and then the name with each PATHEXT extension, and
//! hands that list to [`pick_win32_launcher`], so the extension-less MSYS script that sits next to
//! `claude.cmd` is still skipped.
//!
//! Two differences from `where`, both on purpose:
//!
//! * the current directory is not searched first. `cmd.exe` does, but the directory an app was
//!   started in is arbitrary, and running whatever `claude.cmd` happens to be there is not a
//!   behaviour to keep;
//! * a `cliPath` that is a path (not a bare name) is answered as itself when it exists. `where`
//!   cannot look up a full path, so the Node backend reported no detected path for it and fell
//!   back to the configured text; the answer is the same file either way.

use super::env::{Env, Platform};
use super::which_launcher::{pick_win32_launcher, DEFAULT_PATHEXT};
use std::path::{Path, PathBuf};

/// The command that starts the CLI: the `cliPath` setting when it is set, else `claude`.
pub fn cli_command(cli_path: Option<&str>) -> String {
    cli_path
        .filter(|p| !p.trim().is_empty())
        .unwrap_or("claude")
        .to_owned()
}

/// Whether `command` names a place (`C:\tools\git.exe`, `./run`) rather than a bare program name.
pub fn is_path_like(command: &str) -> bool {
    command.contains(['/', '\\']) || Path::new(command).is_absolute()
}

fn is_executable_file(path: &Path, platform: Platform) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    match platform {
        Platform::Windows => true,
        Platform::Unix => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
    }
}

/// The directories of a PATH value, in order. A relative entry (`.`, `node_modules/.bin`, an empty
/// entry's usual meaning of "here") is left out: it names a place relative to the directory the
/// process happens to run in, and the programs we look for are started from a project folder - a
/// repository that carries a `claude` of its own in a directory its PATH names must not be the one
/// that runs. Only an absolute entry is a place on the machine.
pub fn path_dirs(path_var: &str, platform: Platform) -> Vec<PathBuf> {
    path_var
        .split(platform.path_delimiter())
        .map(|dir| dir.trim().trim_matches('"'))
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .collect()
}

/// Every file `where <name>` would list, in order (Windows): per PATH directory the exact name,
/// then the name plus each PATHEXT extension.
pub fn where_candidates(name: &str, path_var: &str, pathext: &str) -> Vec<PathBuf> {
    let extensions: Vec<&str> = pathext
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .collect();
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in path_dirs(path_var, Platform::Windows) {
        let mut names = vec![name.to_owned()];
        names.extend(
            extensions
                .iter()
                .map(|extension| format!("{name}{extension}")),
        );
        for wanted in names {
            // The file system is case-insensitive: `claude.CMD` and `claude.cmd` are one file and
            // must be listed once, spelled the way the directory spells it (as `where` prints it).
            if dir.join(&wanted).is_file() {
                let candidate = dir.join(actual_file_name(&dir, &wanted));
                if !found.iter().any(|f| same_file_name(f, &candidate)) {
                    found.push(candidate);
                }
            }
        }
    }
    found
}

/// The spelling `dir` stores `wanted` under (`claude.exe` for a PATHEXT-built `claude.EXE`).
fn actual_file_name(dir: &Path, wanted: &str) -> std::ffi::OsString {
    std::fs::read_dir(dir)
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name())
                .find(|name| name.to_string_lossy().eq_ignore_ascii_case(wanted))
        })
        .unwrap_or_else(|| wanted.into())
}

fn same_file_name(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// The first executable named `name` on `path_var` (POSIX `which`).
fn which_unix(name: &str, path_var: &str) -> Option<PathBuf> {
    path_dirs(path_var, Platform::Unix)
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate, Platform::Unix))
}

/// `Claude.which()` for `command` against `env`'s PATH: the absolute path that would run, or
/// `None` when it is not found.
pub fn which(command: &str, env: &Env, platform: Platform) -> Option<PathBuf> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    if is_path_like(command) {
        return which_path(command, env, platform);
    }
    let path_var = env.get("PATH").unwrap_or("");
    match platform {
        Platform::Unix => which_unix(command, path_var),
        Platform::Windows => {
            let pathext = env.get_non_empty("PATHEXT").unwrap_or(DEFAULT_PATHEXT);
            let listing = where_candidates(command, path_var, pathext)
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n");
            pick_win32_launcher(&listing, pathext).map(PathBuf::from)
        }
    }
}

/// A configured path: itself when it names a file, on Windows also with a PATHEXT extension
/// (`cmd.exe` would add it).
fn which_path(command: &str, env: &Env, platform: Platform) -> Option<PathBuf> {
    let direct = PathBuf::from(command);
    if is_executable_file(&direct, platform) {
        return Some(direct);
    }
    if platform == Platform::Windows {
        let pathext = env.get_non_empty("PATHEXT").unwrap_or(DEFAULT_PATHEXT);
        let given = Path::new(command);
        for extension in pathext.split(';').map(str::trim).filter(|e| !e.is_empty()) {
            let candidate = PathBuf::from(format!("{command}{extension}"));
            if candidate.is_file() {
                // Spelled the way the directory spells it, like the PATH lookup does.
                let name = candidate
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                return Some(match (given.parent(), name) {
                    (Some(dir), Some(name)) => dir.join(actual_file_name(dir, &name)),
                    _ => candidate,
                });
            }
        }
    }
    None
}

/// `Claude.resolveLauncher()`: the absolute path the lookup found, else the configured command
/// as it is. On Windows the answer is not safe to start with arbitrary arguments until it passes
/// [`super::win_exec::assert_resolved_windows_launcher`]: every caller that hands the CLI values
/// from user or project config (MCP names, JSON payloads) must let that fail closed.
pub fn resolve_launcher(command: &str, env: &Env, platform: Platform) -> String {
    which(command, env, platform)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| command.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[cfg(windows)]
    fn windows_path(dirs: &[&Path]) -> String {
        dirs.iter()
            .map(|d| d.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(";")
    }

    // A relative entry would be searched in whatever directory the lookup is made from: a project.
    #[test]
    fn a_relative_path_entry_is_never_searched() {
        let platform = Platform::current();
        let absolute = std::env::temp_dir();
        let delimiter = platform.path_delimiter();
        let path_var = [
            ".",
            "bin",
            "..\\tools",
            "../tools",
            "node_modules/.bin",
            "",
            absolute.to_str().unwrap(),
        ]
        .join(&delimiter.to_string());
        assert_eq!(path_dirs(&path_var, platform), [absolute]);
    }

    #[test]
    fn a_program_in_a_relative_path_entry_is_not_found() {
        // The lookup is relative to the directory of the test process; the file is made there
        // under a name nothing else uses, and removed.
        let name = format!("ai-bridge-relative-path-probe-{}", std::process::id());
        let here = std::env::current_dir().unwrap();
        let file = here.join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.clone()
        });
        touch(&file);
        let env = Env::new().with("PATH", ".");
        let found = which(&name, &env, Platform::current());
        let _ = fs::remove_file(&file);
        assert_eq!(found, None);
    }

    #[test]
    fn the_command_is_the_cli_path_setting_else_claude() {
        assert_eq!(cli_command(None), "claude");
        assert_eq!(cli_command(Some("")), "claude");
        assert_eq!(cli_command(Some("   ")), "claude");
        assert_eq!(
            cli_command(Some("C:\\tools\\claude.exe")),
            "C:\\tools\\claude.exe"
        );
    }

    // Needs the case-insensitive file system of Windows (PATHEXT is upper case).
    #[cfg(windows)]
    #[test]
    fn windows_skips_the_extension_less_script_and_picks_the_pathext_match_in_the_same_dir() {
        let dir = tempfile::tempdir().unwrap();
        let npm = dir.path().join("npm");
        touch(&npm.join("claude"));
        touch(&npm.join("claude.cmd"));
        let env = Env::new().with("PATH", windows_path(&[&npm]));
        let listing = where_candidates("claude", env.get("PATH").unwrap(), DEFAULT_PATHEXT);
        // The listing has both, like `where`...
        assert_eq!(listing.len(), 2);
        // ...and the pick is the one cmd.exe runs.
        assert_eq!(
            which("claude", &env, Platform::Windows),
            Some(npm.join("claude.cmd"))
        );
    }

    // Needs the case-insensitive file system of Windows (PATHEXT is upper case).
    #[cfg(windows)]
    #[test]
    fn windows_respects_path_order_across_directories() {
        let dir = tempfile::tempdir().unwrap();
        let npm = dir.path().join("npm");
        let pnpm = dir.path().join("pnpm");
        touch(&npm.join("claude.cmd"));
        touch(&pnpm.join("claude.exe"));
        let env = Env::new().with("PATH", windows_path(&[&npm, &pnpm]));
        assert_eq!(
            which("claude", &env, Platform::Windows),
            Some(npm.join("claude.cmd"))
        );
        let env = Env::new().with("PATH", windows_path(&[&pnpm, &npm]));
        assert_eq!(
            which("claude", &env, Platform::Windows),
            Some(pnpm.join("claude.exe"))
        );
    }

    // Needs the case-insensitive file system of Windows (PATHEXT is upper case).
    #[cfg(windows)]
    #[test]
    fn windows_uses_the_machines_pathext_order_within_one_directory() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        touch(&bin.join("claude.cmd"));
        touch(&bin.join("claude.exe"));
        let env = Env::new()
            .with("PATH", windows_path(&[&bin]))
            .with("PATHEXT", ".EXE;.CMD");
        assert_eq!(
            which("claude", &env, Platform::Windows),
            Some(bin.join("claude.exe"))
        );
        let env = env.with("PATHEXT", ".CMD;.EXE");
        assert_eq!(
            which("claude", &env, Platform::Windows),
            Some(bin.join("claude.cmd"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_name_that_is_not_on_the_path_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::new().with("PATH", windows_path(&[dir.path()]));
        assert_eq!(which("claude", &env, Platform::Windows), None);
        assert_eq!(which("claude", &Env::new(), Platform::Windows), None);
        assert_eq!(which("", &env, Platform::Windows), None);
    }

    // Needs the case-insensitive file system of Windows (PATHEXT is upper case).
    #[cfg(windows)]
    #[test]
    fn a_configured_path_is_answered_as_itself_when_it_exists() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("my claude").join("claude.exe");
        touch(&exe);
        let text = exe.to_string_lossy().into_owned();
        assert_eq!(
            which(&text, &Env::new(), Platform::Windows),
            Some(exe.clone())
        );
        // PATHEXT is applied to a path without an extension, as cmd.exe does.
        let bare = dir.path().join("my claude").join("claude");
        assert_eq!(
            which(&bare.to_string_lossy(), &Env::new(), Platform::Windows),
            Some(exe)
        );
        let missing = dir.path().join("nope").join("claude.exe");
        assert_eq!(
            which(&missing.to_string_lossy(), &Env::new(), Platform::Windows),
            None
        );
    }

    // Needs the case-insensitive file system of Windows (PATHEXT is upper case).
    #[cfg(windows)]
    #[test]
    fn resolve_launcher_falls_back_to_the_configured_command() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        touch(&bin.join("claude.exe"));
        let env = Env::new().with("PATH", windows_path(&[&bin]));
        assert_eq!(
            resolve_launcher("claude", &env, Platform::Windows),
            bin.join("claude.exe").to_string_lossy()
        );
        assert_eq!(
            resolve_launcher("claude", &Env::new(), Platform::Windows),
            "claude"
        );
    }

    // Needs the case-insensitive file system of Windows (PATHEXT is upper case).
    #[cfg(windows)]
    #[test]
    fn a_quoted_path_directory_is_unquoted() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("with space");
        touch(&bin.join("claude.exe"));
        let env = Env::new().with("PATH", format!("\"{}\"", bin.display()));
        assert_eq!(
            which("claude", &env, Platform::Windows),
            Some(bin.join("claude.exe"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_takes_the_first_executable_on_the_path() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("a");
        let second = dir.path().join("b");
        touch(&first.join("claude"));
        fs::set_permissions(first.join("claude"), fs::Permissions::from_mode(0o644)).unwrap();
        touch(&second.join("claude"));
        let env = Env::new().with("PATH", format!("{}:{}", first.display(), second.display()));
        // The first one is not executable, so the second is the answer.
        assert_eq!(
            which("claude", &env, Platform::Unix),
            Some(second.join("claude"))
        );
    }
}
