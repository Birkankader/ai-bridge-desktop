//! AI Bridge Desktop: the Tauri app around `ai-bridge-core`.
//!
//! * [`ipc`]: the `ipc_message` command and the `ipc-push` event (the transport of ADR section 3);
//! * [`host`]: `DesktopHost`, the core's `Host` on Tauri;
//! * [`windows`]: window labels, page URLs, the navigation guard;
//! * [`window_state`]: which windows were open (`~/.ai-bridge/desktop-state.json`) and their restore;
//! * [`opener`]: URLs to the OS browser;
//! * [`native_drop`]: files dropped on a window, as the `NATIVE_DROP_ENTRIES` push;
//! * [`remote`]: the transport for a paired device, off until the user turns it on;
//! * [`logging`]: `~/.ai-bridge/logs/desktop.log` and `webview.log`.

mod aib_command;
#[cfg(windows)]
mod badge;
mod browser_bridge;
mod hang_watch;
mod host;
mod ipc;
mod keep_awake;
mod key_reentry;
mod logging;
mod microphone;
mod native_drop;
mod opener;
mod preview;
mod remote;
mod start_with_system;
mod system_dictation;
mod voice_card;
mod voice_control;
mod window_state;
mod windows;

use ai_bridge_core::desktop_state::{self, WindowTracker};
use ai_bridge_core::{AppInfo, Paths, Router, Services};
use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};

/// Whether this build carries an update feed, read from the merged Tauri configuration.
///
/// `tauri.updater.conf.json` (merged by `desktop-build` when it exists) puts the public key and the
/// feed under `plugins.updater`. Without it the build has no updater: the plugin is not registered,
/// `CHECK_FOR_UPDATE` answers "not configured" and Settings says so. A section the plugin cannot
/// read is treated the same way and reported in the log (the plugin would otherwise fail the whole
/// start-up on it).
#[derive(Debug, PartialEq, Eq)]
enum UpdaterConfig {
    Absent,
    Invalid(String),
    Ready,
}

fn updater_config(config: &tauri::Config) -> UpdaterConfig {
    let Some(section) = config.plugins.0.get("updater") else {
        return UpdaterConfig::Absent;
    };
    match serde_json::from_value::<tauri_plugin_updater::Config>(section.clone()) {
        Ok(_) => UpdaterConfig::Ready,
        Err(error) => UpdaterConfig::Invalid(error.to_string()),
    }
}

/// What only the primary instance does at startup, in this order:
///
/// 1. open the log files and the panic hook, which write the first "starting" line;
/// 2. make the home folder the working directory. A window without a project falls back to the
///    process's own directory (and a CLI started without a folder, such as `claude mcp list` for
///    the MCP settings page, inherits it): `desktop/src-tauri` in development, the install folder
///    once installed. `claude` started in a fresh terminal works in the home folder, so the app
///    does too. This comes after the logger so that a failure is written down.
fn start_primary_instance(paths: &Paths) {
    logging::init(&paths.logs_dir());
    logging::install_panic_hook();
    if let Err(error) = std::env::set_current_dir(paths.home()) {
        tracing::warn!(
            %error,
            home = %paths.home().display(),
            "could not make the home folder the working directory; windows without a project keep the folder the app started in"
        );
    }
}

pub fn run() {
    let Some(paths) = Paths::from_env() else {
        eprintln!("AI Bridge cannot find your home directory.");
        std::process::exit(1);
    };
    // Nothing that writes to disk happens before the single-instance check below: a second launch
    // must leave no trace (not even a "starting" line in desktop.log). See `start_primary_instance`.
    let setup_paths = paths.clone();
    let context = tauri::generate_context!();
    let updater = updater_config(context.config());
    let updates_configured = updater == UpdaterConfig::Ready;
    let mut builder = tauri::Builder::default()
        // A second launch focuses the window we already have. Registered first, as the plugin asks.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::focus_any(app);
        }))
        // Used from Rust by `DesktopHost` (PICK_FILES, OPEN_FOLDER_DIALOG, SHOW_NOTIFICATION).
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
    if updates_configured {
        // Used from Rust by `DesktopHost` (CHECK_FOR_UPDATE, INSTALL_UPDATE). The capability file
        // grants the webview none of the plugin's own commands.
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    let app = builder
        .invoke_handler(tauri::generate_handler![ipc::ipc_message])
        .setup(move |app| {
            // The single-instance plugin's own setup has already run (Tauri initializes plugins
            // before this closure) and has either exited the process - this was a second launch - or
            // made this the primary instance. Only now does the app touch ~/.ai-bridge.
            start_primary_instance(&setup_paths);
            match &updater {
                UpdaterConfig::Ready => tracing::info!("this build has an update feed"),
                UpdaterConfig::Absent => tracing::info!("this build has no update feed"),
                UpdaterConfig::Invalid(reason) => tracing::warn!(
                    %reason,
                    "the updater section of the build configuration cannot be read, so updates are off"
                ),
            }

            let handle = app.handle().clone();
            #[cfg(windows)]
            if let Ok(install) = aib_command::app_folder(&handle) {
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(error) = browser_bridge::register_installed(&install) {
                        tracing::warn!("Browser bridge registration failed: {error}");
                    }
                    if let Err(error) = aib_command::repair(&install) {
                        tracing::warn!("The aib PATH entry could not be repaired: {error}");
                    }
                });
            }
            let version = app.package_info().version.to_string();
            // The list of open windows that `desktop-state.json` holds. Its debounce timer runs on
            // the async runtime; the window events and the host both report to it.
            let window_state = tauri::async_runtime::block_on(async {
                WindowTracker::new(
                    setup_paths.desktop_state_file(),
                    tokio::runtime::Handle::current(),
                )
            });
            // The timer of the tracker reads the windows when it fires.
            let refresh_handle = handle.clone();
            window_state.set_refresh(Arc::new(move || window_state::all_facts(&refresh_handle)));
            app.manage(window_state.clone());
            app.manage(windows::LastMaximized::default());
            let remote_hub = Arc::new(remote::RemoteHub::default());
            let host = Arc::new(host::DesktopHost::new(
                handle.clone(),
                setup_paths.clone(),
                updates_configured,
                window_state.clone(),
                remote::RemoteListener::new(
                    Arc::clone(&remote_hub),
                    Arc::new(remote::TauriPageFiles::new(handle.clone())),
                ),
            ));
            let sink = Arc::new(remote::RemoteSink::new(
                ipc::TauriSink::new(handle.clone()),
                remote_hub,
            ));
            let info = AppInfo {
                client_info: format!("AI Bridge Desktop {version}"),
                version,
            };
            // The services spawn their watcher onto Tokio, so they are built inside the runtime. The
            // router is built there too, so that it keeps a handle to it: `ipc_message` is a plain
            // command on the main thread and `Router::receive` has to spawn from there.
            let (services, mut router) = tauri::async_runtime::block_on(async {
                let services = Services::new(setup_paths.clone(), host, sink, info);
                let router = Router::new(Arc::clone(&services));
                (services, router)
            });
            ai_bridge_core::handlers::register_all(&mut router);
            app.manage(ipc::AppState {
                router: Arc::new(router),
            });
            app.manage(services.clone());

            // Re-read the Windows user environment (the ANTHROPIC_* connection values) beside the
            // rest of startup; every CLI launch waits for it. Nothing on other platforms.
            services.user_env.refresh_at_startup();
            // `start` also spawns the once-per-run tidy of the workspaces file (the core's tests
            // cover it there).
            tauri::async_runtime::spawn(async move {
                services.start().await;
                if let Err(error) = services.apply_voice_shortcut().await {
                    tracing::warn!(%error, "voice control has no shortcut");
                }
            });
            // The windows that were open when the app last quit; a start with nothing to restore
            // (no file, an empty or unreadable one, nothing that could be opened) is the usual
            // single main window. Nothing here can fail the start.
            let saved = tauri::async_runtime::block_on(desktop_state::load(
                &setup_paths.desktop_state_file(),
            ));
            if window_state::restore(&handle, &window_state, saved) == 0 {
                if start_with_system::is_quiet() {
                    windows::minimize_when_shown(windows::MAIN_LABEL);
                }
                windows::open_main(&handle)?;
            }
            // What the log needs to tell a freeze apart afterwards (see `hang_watch`).
            hang_watch::log_sleep_and_wake();
            hang_watch::watch_main_thread(handle.clone());
            // Ctrl+Alt+Space: dictation into whatever program has the focus.
            system_dictation::register_shortcut(handle.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Files dropped from the OS arrive as a Tauri event (see `tauri.conf.json`
            // `dragDropEnabled`) and go to the window as `NATIVE_DROP_ENTRIES`.
            if let WindowEvent::DragDrop(drop) = event {
                native_drop::on_drag_drop(window, drop);
            }
            // Where the windows are and which page they show, for the next start.
            window_state::on_window_event(window, event);
            // The maximize icon follows the real window state: a snap, the keyboard
            // shortcut or the app's own button all end here.
            if matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(true)) {
                if let Some(last) = window.app_handle().try_state::<windows::LastMaximized>() {
                    windows::push_maximize_change(window, &last);
                }
            }
            // Coming forward is the user's answer: the taskbar stops calling for them.
            if let WindowEvent::Focused(true) = event {
                let _ = window.request_user_attention(None);
            }
            // A destroyed window is a disconnected one: drop its flow state and run the disconnect hooks.
            if matches!(event, WindowEvent::Destroyed) {
                let label = window.label().to_owned();
                tracing::info!(window = %label, "window closed");
                if voice_control::is_bar_label(&label) {
                    voice_control::closed(window.app_handle());
                }
                if voice_card::is_card_label(&label) {
                    voice_card::closed(window.app_handle());
                }
                if let Some(last) = window.app_handle().try_state::<windows::LastMaximized>() {
                    windows::forget_maximize(&label, &last);
                }
                if let Some(state) = window.app_handle().try_state::<ipc::AppState>() {
                    state.router.disconnect(&label);
                }
            }
        })
        .build(context)
        .expect("error while building AI Bridge");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // A change that was still waiting for its timer is written now.
            if let Some(tracker) = handle.try_state::<WindowTracker>() {
                tauri::async_runtime::block_on(tracker.flush());
            }
            if let Some(services) = handle.try_state::<Arc<Services>>() {
                // Closes the queue, ends every `claude` tree, then waits for the session
                // registry to have ended its sessions (it is async, the exit hook is not).
                tauri::async_runtime::block_on(services.shutdown_all());
            }
            tracing::info!("AI Bridge Desktop exiting");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The updater plugin is registered only for a build whose configuration has a section it can
    /// read; the plugin would otherwise fail the whole start-up on a section it cannot.
    #[test]
    fn a_build_has_an_update_feed_only_with_a_readable_updater_section() {
        let mut config = tauri::Config::default();
        assert_eq!(updater_config(&config), UpdaterConfig::Absent);

        // A feed but no public key: nothing could verify what it serves.
        config.plugins.0.insert(
            "updater".into(),
            json!({ "endpoints": ["https://example.com/latest.json"] }),
        );
        assert!(matches!(updater_config(&config), UpdaterConfig::Invalid(_)));

        config.plugins.0.insert(
            "updater".into(),
            json!({
                "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Q=",
                "endpoints": ["https://example.com/latest.json"],
                "windows": { "installMode": "passive" }
            }),
        );
        assert_eq!(updater_config(&config), UpdaterConfig::Ready);
    }

    /// The updater plugin is used from Rust only (`DesktopHost`). Its own commands (`plugin:updater|check`,
    /// `download_and_install`, ...) would let a page start an install by itself, so no capability may
    /// grant them: the webview reaches updates through CHECK_FOR_UPDATE and INSTALL_UPDATE, which
    /// the core guards (a reply running, a click on the banner).
    #[test]
    fn the_webview_is_granted_none_of_the_updater_plugins_commands() {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let granted = capability["permissions"].as_array().unwrap();
        assert!(
            granted
                .iter()
                .all(|permission| !permission.to_string().contains("updater")),
            "{granted:?}"
        );
        // And no other capability file exists to grant it.
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        let files: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, vec![std::ffi::OsString::from("default.json")]);
    }

    /// The NSIS setup installs for the current user (no administrator prompt), shows the license,
    /// and is Tauri's own script: no hook or template that could delete anything else. Its
    /// uninstaller may offer to delete `%APPDATA%\<identifier>` and `%LOCALAPPDATA%\<identifier>` (the
    /// app's own WebView data) and nothing else, so the identifier must stay a plain reverse-DNS
    /// name that no one can read as a path to the user's `~/.ai-bridge`.
    #[test]
    fn the_installer_is_per_user_and_its_uninstaller_cannot_reach_the_users_data() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let nsis = &config["bundle"]["windows"]["nsis"];
        assert_eq!(nsis["installMode"], "currentUser");
        assert_eq!(nsis["displayLanguageSelector"], false);
        for custom in ["installerHooks", "template", "customLanguageFiles"] {
            assert!(
                nsis.get(custom).is_none(),
                "{custom} would change Tauri's own installer"
            );
        }
        // The license page shows the AGPL text that is in the repository.
        assert_eq!(config["bundle"]["licenseFile"], "../../LICENSE");
        let license = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../LICENSE");
        assert!(std::fs::read_to_string(license)
            .unwrap()
            .contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
        assert_eq!(nsis["installerIcon"], "icons/icon.ico");

        let identifier = config["identifier"].as_str().unwrap();
        assert_eq!(identifier, "com.birkankader.ai-bridge.desktop");
        assert!(
            identifier
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
                && !identifier.starts_with('.')
                && identifier.matches('.').count() >= 2,
            "the identifier names folders under %APPDATA% and %LOCALAPPDATA%"
        );
        assert_ne!(identifier, ".ai-bridge");
    }

    /// The installer carries the helper beside the app and the `aib` launcher alone in `bin`, the
    /// folder Settings puts on the user's PATH: nothing else may land there (the uninstaller above all),
    /// and only the release build lists either (`tauri_build` fails on a file that is not there yet).
    #[test]
    fn the_aib_command_is_alone_in_the_bin_folder_of_the_install() {
        let bundle: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.bundle.conf.json")).unwrap();
        assert_eq!(
            bundle["bundle"]["externalBin"],
            json!(["binaries/ai-bridge-agent-tools"])
        );
        assert_eq!(
            bundle["bundle"]["resources"],
            // The plugin pack keeps its own programs in `plugin-pack/bin`, never in `bin`.
            json!({
                "binaries/aib.exe": "bin/aib.exe",
                "browser-bridge/": "browser-bridge/",
                "plugin-pack/": "plugin-pack/"
            })
        );
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(config["bundle"].get("resources").is_none());
        assert!(config["bundle"].get("externalBin").is_none());
    }

    /// The template the user copies to `tauri.updater.conf.json`: it names the feed of the release
    /// script, installs in passive mode (a progress bar and no questions, and the app starts
    /// again by itself), and reads as a valid updater section once the key is pasted in.
    #[test]
    fn the_example_updater_file_is_a_complete_updater_section() {
        let example: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.updater.conf.json.example")).unwrap();
        let section = example["plugins"]["updater"].clone();
        let config: tauri_plugin_updater::Config = serde_json::from_value(section).unwrap();
        assert_eq!(
            config
                .endpoints
                .iter()
                .map(|url| url.as_str())
                .collect::<Vec<_>>(),
            vec!["https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json"]
        );
        assert_eq!(config.windows.unwrap().install_mode.to_string(), "passive");
        // The feed is not signed, so the updater compares the version it announces with the one the
        // signature carries (the Tauri CLI writes it into every signature). A name the plugin does
        // not know would be ignored and leave this false.
        assert!(config.require_signed_version);
        // The placeholder says how to make the key, so nobody pastes it into a build by mistake.
        assert!(config.pubkey.starts_with("REPLACE THIS TEXT"));
        assert!(config.pubkey.contains("tauri signer generate"));
        // Only the public key and the feed live in this file; what only a signing build needs is
        // added by `desktop-build`.
        assert!(example.get("bundle").is_none());
    }

    /// The single-instance plugin decides inside Tauri's plugin setup, which runs before the app's
    /// `setup` closure. A second launch exits there. So the logger may be
    /// started from the closure (through `start_primary_instance`) and from nowhere that runs
    /// earlier - this keeps `run()` from growing them back above the builder.
    #[test]
    fn the_logger_starts_only_after_the_single_instance_decision() {
        let source = include_str!("lib.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        let body = |name: &str| -> usize {
            production
                .find(name)
                .unwrap_or_else(|| panic!("`{name}` not found in lib.rs"))
        };
        let builder = body("tauri::Builder::default()");
        let single_instance = body("tauri_plugin_single_instance::init");
        let setup = body(".setup(move |app|");
        let start = body("start_primary_instance(&setup_paths);");
        assert!(builder < single_instance && single_instance < setup && setup < start);

        // The only calls to the two side effects are inside `start_primary_instance` itself.
        let function = body("fn start_primary_instance");
        let run = body("pub fn run()");
        assert!(function < run, "the helper is defined above run()");
        let before_builder = &production[run..builder];
        for call in ["logging::init(", "install_panic_hook("] {
            assert!(
                !before_builder.contains(call),
                "{call} must not run before the single-instance plugin has decided"
            );
        }
    }
}
