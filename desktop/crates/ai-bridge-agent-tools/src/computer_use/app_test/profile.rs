//! Select the application's own profile mechanism before its first process can forward a request.
use std::path::{Path, PathBuf};

use ai_bridge_core::cli::Env;
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    },
};

pub(super) enum Mode<'a> {
    Auto,
    ProjectProfile(&'a str),
    StatelessFixture,
}

pub(super) fn parse(args: &[String]) -> Result<(Mode<'_>, &str, &[String]), String> {
    match args {
        [mode, option, exe, rest @ ..] if mode == "--project-profile" => {
            let name = option.trim_end_matches('=').trim_start_matches('-');
            if !option.starts_with('-')
                || name.is_empty()
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || option.ends_with("==")
            {
                return Err("Provide the project's documented profile directory option".into());
            }
            Ok((Mode::ProjectProfile(option), exe, rest))
        }
        [mode, exe, rest @ ..] if mode == "--stateless-fixture" => {
            Ok((Mode::StatelessFixture, exe, rest))
        }
        [exe, rest @ ..] => Ok((Mode::Auto, exe, rest)),
        [] => Err("Provide the absolute path of the test executable".into()),
    }
}

fn installed_at(exe: &Path, candidate: &Path) -> bool {
    candidate.canonicalize().is_ok_and(|p| p == exe)
}

/// Windows browser policy can override even an explicit --user-data-dir.
fn check_browser_policy(product: &str) -> Result<(), String> {
    let key = HSTRING::from(format!(r"SOFTWARE\Policies\{product}"));
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY] {
            for name in [
                "UserDataDir",
                "DiskCacheDir",
                "RoamingProfileLocation",
                "RoamingProfileSupportEnabled",
                "DownloadDirectory",
                "AutoImportAtFirstRun",
                "ForceSync",
            ] {
                let result = unsafe {
                    RegGetValueW(
                        hive,
                        &key,
                        &HSTRING::from(name),
                        RRF_RT_ANY | RRF_NOEXPAND | view,
                        None,
                        None,
                        None,
                    )
                };
                match result {
                    ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => (),
                    ERROR_SUCCESS => {
                        return Err(format!(
                            "Cannot isolate this browser while its {name} policy is configured"
                        ))
                    }
                    _ => {
                        return Err(format!(
                            "Could not verify the browser's {name} policy: {result:?}"
                        ))
                    }
                }
            }
        }
    }
    Ok(())
}

fn fresh_profile(root: &Path) -> Result<PathBuf, String> {
    let path = root.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&path)
        .map_err(|e| format!("Could not create an empty test profile: {e}"))?;
    Ok(path)
}

fn browser_arguments(profile: &Path, urls: &[String]) -> Result<Vec<String>, String> {
    let downloads = profile.join("Downloads");
    let default = profile.join("Default");
    std::fs::create_dir(&downloads)
        .and_then(|()| std::fs::create_dir(&default))
        .map_err(|e| format!("Could not prepare the browser profile: {e}"))?;
    let prefs = serde_json::json!({
        "download": {"default_directory": downloads},
        "savefile": {"default_directory": downloads},
        "signin": {"allowed": false}
    });
    std::fs::write(default.join("Preferences"), prefs.to_string()).map_err(|e| e.to_string())?;
    let mut options = vec![
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        "--disable-sync".into(),
    ];
    options.extend_from_slice(urls);
    Ok(options)
}

pub(super) fn arguments(
    mode: Mode<'_>,
    exe: &Path,
    args: &[String],
    root: &Path,
    env: &mut Env,
) -> Result<Vec<String>, String> {
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(name.as_str(), "chrome.exe" | "msedge.exe") {
        let candidates = crate::web::browser::browser_candidates("win32", &|key| {
            if key == "AI_BRIDGE_BROWSER" {
                None
            } else {
                env.get(key).map(str::to_owned)
            }
        });
        let path = candidates
            .iter()
            .map(Path::new)
            .find(|p| installed_at(exe, p))
            .ok_or("Could not confirm a standard installation of this browser")?;
        if !matches!(mode, Mode::Auto)
            || args.iter().any(|s| {
                !(s == "about:blank" || s.starts_with("https://") || s.starts_with("http://"))
            })
        {
            return Err(
                "The browser test launcher accepts only web URLs and manages its own profile"
                    .into(),
            );
        }
        let product = if name == "msedge.exe" {
            r"Microsoft\Edge"
        } else if path.ends_with("Chromium/Application/chrome.exe") {
            "Chromium"
        } else {
            r"Google\Chrome"
        };
        check_browser_policy(product)?;
        env.remove("CHROME_LOG_FILE");
        return browser_arguments(&fresh_profile(root)?, args);
    }
    if name == "code.exe" {
        let installed = [
            ("ProgramFiles", "Microsoft VS Code/Code.exe"),
            ("ProgramFiles(x86)", "Microsoft VS Code/Code.exe"),
            ("LOCALAPPDATA", "Programs/Microsoft VS Code/Code.exe"),
        ]
        .iter()
        .any(|(key, relative)| {
            env.get(key)
                .is_some_and(|base| installed_at(exe, &Path::new(base).join(relative)))
        });
        if !installed || !matches!(mode, Mode::Auto) || !args.is_empty() {
            return Err(
                "VS Code tests require a standard installation and start with an empty window"
                    .into(),
            );
        }
        if exe
            .with_file_name("data")
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            return Err("Portable VS Code can override the test profile; launch refused".into());
        }
        let profile = fresh_profile(root)?;
        let inherited: Vec<_> = env
            .iter()
            .map(|(k, _)| k)
            .filter(|k| {
                k.to_ascii_uppercase().starts_with("VSCODE_")
                    || k.to_ascii_uppercase().starts_with("ELECTRON_")
            })
            .map(str::to_owned)
            .collect();
        for key in inherited {
            env.remove(&key);
        }
        env.remove("NODE_OPTIONS");
        // VS Code also keeps machine arguments under the home directory on Windows.
        let home = profile
            .to_str()
            .ok_or("The test profile path is not Unicode")?;
        env.set("USERPROFILE", home);
        env.set("HOME", home);
        let settings = profile.join("data/User");
        std::fs::create_dir_all(&settings)
            .and_then(|()| {
                std::fs::write(settings.join("settings.json"), r#"{"update.mode":"none"}"#)
            })
            .map_err(|e| format!("Could not prepare the VS Code profile: {e}"))?;
        return Ok(vec![
            format!("--user-data-dir={}", profile.join("data").display()),
            format!("--extensions-dir={}", profile.join("extensions").display()),
            "--disable-extensions".into(),
            "--new-window".into(),
        ]);
    }
    // AI Bridge's single-instance lock and settings currently belong to the Windows user.
    if matches!(name.as_str(), "ai-bridge-desktop.exe" | "ai bridge.exe") {
        return Err("This AI Bridge build has no isolated test profile".into());
    }
    let in_project = exe.starts_with(
        std::env::current_dir()
            .and_then(|p| p.canonicalize())
            .map_err(|e| e.to_string())?,
    );
    if let Mode::ProjectProfile(option) = mode {
        if in_project && args.is_empty() {
            let profile = fresh_profile(root)?
                .into_os_string()
                .into_string()
                .map_err(|_| "The test profile path is not Unicode")?;
            if option.ends_with('=') {
                return Ok(vec![format!("{option}{profile}")]);
            }
            return Ok(vec![option.into(), profile]);
        }
    }
    if matches!(mode, Mode::StatelessFixture) {
        let powershell = env.get("SystemRoot").is_some_and(|p| {
            installed_at(
                exe,
                &Path::new(p).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            )
        }) && args
            .first()
            .is_some_and(|v| v.eq_ignore_ascii_case("-NoProfile"));
        if powershell {
            return Ok(args.to_vec());
        }
        if in_project {
            let running = super::super::win_tree::process_names()
                .map_err(|e| format!("Could not verify the fixture is a separate process: {e}"))?;
            if running
                .values()
                .any(|process| process.eq_ignore_ascii_case(name.trim_end_matches(".exe")))
            {
                return Err("A process with this fixture's name is already running. Use a verified isolated profile instead.".into());
            }
            return Ok(args.to_vec());
        }
    }
    Err("No verified isolated profile for this executable. Stop without launching the app. For a project app, inspect its source for an option that isolates both its data and instance lock.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_app_requires_a_verified_option_and_gets_a_fresh_directory_each_time() {
        let project = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let exe = project.path().join("project.exe");
        std::fs::write(&exe, []).unwrap();
        let exe = exe.canonicalize().unwrap();
        let root = tempfile::tempdir().unwrap();
        let launch =
            |mode, args: &[String]| arguments(mode, &exe, args, root.path(), &mut Env::new());
        assert!(launch(Mode::Auto, &[]).is_err());
        assert!(launch(Mode::ProjectProfile("--data="), &["--data=personal".into()]).is_err());
        assert_eq!(root.path().read_dir().unwrap().count(), 0);
        let busy = project
            .path()
            .join(std::env::current_exe().unwrap().file_name().unwrap());
        std::fs::write(&busy, []).unwrap();
        assert!(arguments(
            Mode::StatelessFixture,
            &busy.canonicalize().unwrap(),
            &[],
            root.path(),
            &mut Env::new()
        )
        .unwrap_err()
        .contains("already running"));
        let separate = launch(Mode::ProjectProfile("--data"), &[]).unwrap();
        assert_eq!(separate[0], "--data");
        let attached = launch(Mode::ProjectProfile("--data="), &[]).unwrap();
        let (a, b) = (
            Path::new(&separate[1]),
            Path::new(attached[0].strip_prefix("--data=").unwrap()),
        );
        assert_ne!(a, b);
        for dir in [a, b] {
            assert_eq!(dir.parent(), Some(root.path()));
            assert_eq!(dir.read_dir().unwrap().count(), 0);
        }
        let external = root.path().join("project.exe");
        std::fs::write(&external, []).unwrap();
        assert!(arguments(
            Mode::ProjectProfile("--data"),
            &external.canonicalize().unwrap(),
            &[],
            root.path(),
            &mut Env::new()
        )
        .is_err());
    }

    #[test]
    fn vs_code_isolates_user_data_extensions_and_ipc_and_refuses_portable_or_overrides() {
        let install = tempfile::tempdir().unwrap();
        let exe = install.path().join("Microsoft VS Code/Code.exe");
        std::fs::create_dir(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, []).unwrap();
        let exe = exe.canonicalize().unwrap();
        let root = tempfile::tempdir().unwrap();
        let mut env = Env::new()
            .with("ProgramFiles", install.path().to_str().unwrap())
            .with("VSCODE_IPC_HOOK_CLI", "existing-pipe")
            .with("ELECTRON_RUN_AS_NODE", "1");
        let launch =
            |args: &[String], env: &mut Env| arguments(Mode::Auto, &exe, args, root.path(), env);
        assert!(launch(&["--user-data-dir=personal".into()], &mut env).is_err());
        env.set("VSCODE_PORTABLE", "personal");
        let args = launch(&[], &mut env).unwrap();
        let data = Path::new(args[0].strip_prefix("--user-data-dir=").unwrap());
        let extensions = Path::new(args[1].strip_prefix("--extensions-dir=").unwrap());
        assert_eq!(data.parent(), extensions.parent());
        assert!(data.starts_with(root.path()) && data.join("User/settings.json").is_file());
        assert!(!env.contains("VSCODE_IPC_HOOK_CLI") && !env.contains("ELECTRON_RUN_AS_NODE"));
        assert!(!env.contains("VSCODE_PORTABLE"));
        std::fs::create_dir(exe.with_file_name("data")).unwrap();
        assert!(launch(&[], &mut env).is_err());
    }

    #[test]
    fn installed_browser_rejects_profile_overrides_and_fixture_mode_before_launch() {
        let install = tempfile::tempdir().unwrap();
        let exe = install.path().join("Google/Chrome/Application/chrome.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, []).unwrap();
        let exe = exe.canonicalize().unwrap();
        let mut env = Env::new().with("ProgramFiles", install.path().to_str().unwrap());
        let root = tempfile::tempdir().unwrap();
        for arg in [
            "--user-data-dir=personal",
            "/profile-directory=Default",
            "--",
            "file:///C:/private",
        ] {
            assert!(arguments(Mode::Auto, &exe, &[arg.into()], root.path(), &mut env).is_err());
        }
        assert!(arguments(Mode::StatelessFixture, &exe, &[], root.path(), &mut env).is_err());
        assert_eq!(root.path().read_dir().unwrap().count(), 0);
    }
}
