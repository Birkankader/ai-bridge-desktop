//! The editors and terminals the app can detect.
//!
//! Ports `backend/src/core/features/appDetection/editorCatalog.ts` and `terminalCatalog.ts`: one
//! entry per application with a detection descriptor per operating system, following GitHub
//! Desktop's `editors` and `shells` catalogs. The entry's `name` is both the label the user sees
//! and the value stored in the `openFilesWith` / `terminalApp` setting, so renaming one is a
//! breaking change for saved settings. Catalog order is the order shown.
//!
//! The terminal catalog's Windows paths come from the environment (`LOCALAPPDATA`,
//! `PROGRAMFILES`, `SYSTEMROOT`), which the TypeScript read once at module load. Here the
//! environment is an argument, read when the catalog is built.

use crate::cli::Env;

// ---------------------------------------------------------------------------
// Detection descriptors
// ---------------------------------------------------------------------------

/// macOS: bundle identifiers, most preferred first, and `.app` names to probe under
/// `/Applications` and `~/Applications` when no bundle id matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacDetection {
    pub bundle_ids: &'static [&'static str],
    pub app_names: &'static [&'static str],
}

/// Linux: executable names to find on `PATH`, most preferred first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinuxDetection {
    pub binaries: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

impl Hive {
    /// `HKCU` / `HKLM`, the way `reg query` spells them.
    pub fn prefix(self) -> &'static str {
        match self {
            Hive::CurrentUser => "HKCU",
            Hive::LocalMachine => "HKLM",
        }
    }
}

/// One uninstall-registry location to probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryKey {
    pub hive: Hive,
    /// The `WOW6432Node` (32-bit on 64-bit) uninstall path.
    pub wow64: bool,
    /// The subkey under `Uninstall` (for example `Sublime Text_is1`).
    pub sub_key: &'static str,
}

/// Windows editors: found through the uninstall registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsDetection {
    /// A JetBrains IDE product name: expands to the version-combination uninstall keys of the
    /// last two years (`WebStorm` gives `WebStorm 2025.1`, ...). Not combined with
    /// `registry_keys` in the catalog, but both are honoured when both are given.
    pub jetbrains_product: Option<&'static str>,
    /// The JetBrains exe base under `bin/` (`webstorm` gives `webstorm64.exe` or `webstorm.exe`).
    pub jetbrains_exe_base: Option<&'static str>,
    pub registry_keys: &'static [RegistryKey],
    /// `DisplayName` must start with one of these.
    pub display_name_prefixes: &'static [&'static str],
    /// `Publisher` must be one of these.
    pub publishers: &'static [&'static str],
    /// Executable path components relative to `InstallLocation`; ignored with `use_display_icon`.
    pub executable_shims: &'static [&'static [&'static str]],
    /// Derive the executable from `DisplayIcon` instead of `InstallLocation`.
    pub use_display_icon: bool,
}

impl WindowsDetection {
    const fn base() -> Self {
        Self {
            jetbrains_product: None,
            jetbrains_exe_base: None,
            registry_keys: &[],
            display_name_prefixes: &[],
            publishers: &[],
            executable_shims: &[],
            use_display_icon: false,
        }
    }
}

/// Windows terminals: known executable paths, then a `where` lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsPathDetection {
    /// Absolute executable paths, most preferred first.
    pub paths: Vec<String>,
    /// The command name to resolve with `where`.
    pub where_cmd: Option<&'static str>,
}

// ---------------------------------------------------------------------------
// Editors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub mac: Option<MacDetection>,
    pub win: Option<WindowsDetection>,
    pub linux: Option<LinuxDetection>,
}

const JB: &[&str] = &["JetBrains s.r.o."];

const fn mac(bundle_ids: &'static [&'static str]) -> Option<MacDetection> {
    Some(MacDetection {
        bundle_ids,
        app_names: &[],
    })
}

const fn linux(binaries: &'static [&'static str]) -> Option<LinuxDetection> {
    Some(LinuxDetection { binaries })
}

const fn key(hive: Hive, sub_key: &'static str) -> RegistryKey {
    RegistryKey {
        hive,
        wow64: false,
        sub_key,
    }
}

/// A JetBrains IDE: the registry derives the version-combination keys from `product`.
const fn jetbrains(
    product: &'static str,
    exe_base: &'static str,
    prefixes: &'static [&'static str],
) -> Option<WindowsDetection> {
    Some(WindowsDetection {
        jetbrains_product: Some(product),
        jetbrains_exe_base: Some(exe_base),
        display_name_prefixes: prefixes,
        publishers: JB,
        ..WindowsDetection::base()
    })
}

const HKCU: Hive = Hive::CurrentUser;
const HKLM: Hive = Hive::LocalMachine;

/// `EDITOR_CATALOG`
pub static EDITOR_CATALOG: &[EditorCatalogEntry] = &[
    // --- JetBrains family -----------------------------------------------------
    EditorCatalogEntry {
        id: "webstorm",
        name: "WebStorm",
        mac: Some(MacDetection {
            bundle_ids: &["com.jetbrains.WebStorm"],
            app_names: &["WebStorm"],
        }),
        win: jetbrains("WebStorm", "webstorm", &["WebStorm"]),
        linux: linux(&["webstorm"]),
    },
    EditorCatalogEntry {
        id: "intellij",
        name: "IntelliJ IDEA",
        mac: mac(&["com.jetbrains.intellij"]),
        win: jetbrains("IntelliJ IDEA", "idea", &["IntelliJ IDEA "]),
        linux: linux(&["idea", "idea.sh"]),
    },
    EditorCatalogEntry {
        id: "intellij-ce",
        name: "IntelliJ IDEA Community Edition",
        mac: mac(&["com.jetbrains.intellij.ce"]),
        win: jetbrains(
            "IntelliJ IDEA Community Edition",
            "idea",
            &["IntelliJ IDEA Community Edition "],
        ),
        linux: linux(&["idea-community"]),
    },
    EditorCatalogEntry {
        id: "pycharm",
        name: "PyCharm",
        mac: mac(&["com.jetbrains.PyCharm"]),
        win: jetbrains("PyCharm", "pycharm", &["PyCharm "]),
        linux: linux(&["pycharm", "charm"]),
    },
    EditorCatalogEntry {
        id: "pycharm-ce",
        name: "PyCharm Community Edition",
        mac: mac(&["com.jetbrains.pycharm.ce"]),
        win: jetbrains(
            "PyCharm Community Edition",
            "pycharm",
            &["PyCharm Community Edition"],
        ),
        linux: linux(&["pycharm-community"]),
    },
    EditorCatalogEntry {
        id: "goland",
        name: "GoLand",
        mac: mac(&["com.jetbrains.goland"]),
        win: jetbrains("GoLand", "goland", &["GoLand "]),
        linux: linux(&["goland"]),
    },
    EditorCatalogEntry {
        id: "phpstorm",
        name: "PhpStorm",
        mac: mac(&["com.jetbrains.PhpStorm"]),
        win: jetbrains("PhpStorm", "phpstorm", &["PhpStorm"]),
        linux: linux(&["phpstorm"]),
    },
    EditorCatalogEntry {
        id: "rubymine",
        name: "RubyMine",
        mac: mac(&["com.jetbrains.RubyMine"]),
        win: jetbrains("RubyMine", "rubymine", &["RubyMine "]),
        linux: linux(&["rubymine"]),
    },
    EditorCatalogEntry {
        id: "clion",
        name: "CLion",
        mac: mac(&["com.jetbrains.CLion"]),
        win: jetbrains("CLion", "clion", &["CLion "]),
        linux: linux(&["clion"]),
    },
    EditorCatalogEntry {
        id: "rider",
        name: "Rider",
        mac: mac(&["com.jetbrains.rider"]),
        win: jetbrains("JetBrains Rider", "rider", &["JetBrains Rider"]),
        linux: linux(&["rider"]),
    },
    EditorCatalogEntry {
        id: "rustrover",
        name: "RustRover",
        mac: mac(&["com.jetbrains.RustRover"]),
        win: jetbrains("RustRover", "rustrover", &["RustRover "]),
        linux: linux(&["rustrover"]),
    },
    EditorCatalogEntry {
        id: "dataspell",
        name: "DataSpell",
        mac: mac(&["com.jetbrains.DataSpell"]),
        win: jetbrains("DataSpell", "dataspell", &["DataSpell "]),
        linux: linux(&["dataspell"]),
    },
    EditorCatalogEntry {
        id: "datagrip",
        name: "DataGrip",
        mac: mac(&["com.jetbrains.datagrip"]),
        win: jetbrains("DataGrip", "datagrip", &["DataGrip "]),
        linux: linux(&["datagrip"]),
    },
    EditorCatalogEntry {
        id: "aqua",
        name: "Aqua",
        mac: mac(&["com.jetbrains.aqua"]),
        win: jetbrains("Aqua", "aqua", &["Aqua "]),
        linux: linux(&["aqua"]),
    },
    EditorCatalogEntry {
        id: "fleet",
        name: "Fleet",
        mac: Some(MacDetection {
            bundle_ids: &["Fleet.app"],
            app_names: &["Fleet"],
        }),
        win: Some(WindowsDetection {
            registry_keys: &[key(HKLM, "Fleet")],
            use_display_icon: true,
            display_name_prefixes: &["Fleet "],
            publishers: JB,
            ..WindowsDetection::base()
        }),
        linux: linux(&["fleet"]),
    },
    EditorCatalogEntry {
        id: "android-studio",
        name: "Android Studio",
        mac: mac(&["com.google.android.studio"]),
        win: Some(WindowsDetection {
            registry_keys: &[key(HKLM, "Android Studio")],
            executable_shims: &[&["..", "bin", "studio64.exe"], &["..", "bin", "studio.exe"]],
            display_name_prefixes: &["Android Studio"],
            publishers: &["Google LLC"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["studio", "studio.sh", "android-studio"]),
    },
    // --- VS Code family & others ---------------------------------------------
    EditorCatalogEntry {
        id: "vscode",
        name: "Visual Studio Code",
        mac: mac(&["com.microsoft.VSCode"]),
        win: Some(WindowsDetection {
            registry_keys: &[
                key(HKCU, "{771FD6B0-FA20-440A-A002-3B3BAC16DC50}_is1"),
                key(HKCU, "{D628A17A-9713-46BF-8D57-E671B46A741E}_is1"),
                key(HKCU, "{D9E514E7-1A56-452D-9337-2990C0DC4310}_is1"),
                key(HKLM, "{EA457B21-F73E-494C-ACAB-524FDE069978}_is1"),
                RegistryKey {
                    hive: HKLM,
                    wow64: true,
                    sub_key: "{F8A2A208-72B3-4D61-95FC-8A65D340689B}_is1",
                },
                key(HKLM, "{A5270FC5-65AD-483E-AC30-2C276B63D0AC}_is1"),
            ],
            executable_shims: &[&["bin", "code.cmd"], &["Code.exe"]],
            display_name_prefixes: &["Microsoft Visual Studio Code"],
            publishers: &["Microsoft Corporation"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["code"]),
    },
    EditorCatalogEntry {
        id: "vscode-insiders",
        name: "Visual Studio Code (Insiders)",
        mac: mac(&["com.microsoft.VSCodeInsiders"]),
        win: Some(WindowsDetection {
            registry_keys: &[
                key(HKCU, "{217B4C08-948D-4276-BFBB-BEE930AE5A2C}_is1"),
                key(HKLM, "{1287CAD5-7C8D-410D-88B9-0D1EE4A83FF2}_is1"),
            ],
            executable_shims: &[&["bin", "code-insiders.cmd"], &["Code - Insiders.exe"]],
            display_name_prefixes: &["Microsoft Visual Studio Code Insiders"],
            publishers: &["Microsoft Corporation"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["code-insiders"]),
    },
    EditorCatalogEntry {
        id: "vscodium",
        name: "VSCodium",
        mac: mac(&["com.visualstudio.code.oss", "com.vscodium"]),
        win: Some(WindowsDetection {
            registry_keys: &[
                key(HKCU, "{2E1F05D1-C245-4562-81EE-28188DB6FD17}_is1"),
                key(HKLM, "{88DA3577-054F-4CA1-8122-7D820494CFFB}_is1"),
            ],
            executable_shims: &[&["bin", "codium.cmd"], &["VSCodium.exe"]],
            display_name_prefixes: &["VSCodium"],
            publishers: &["VSCodium", "Microsoft Corporation"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["codium"]),
    },
    EditorCatalogEntry {
        id: "cursor",
        name: "Cursor",
        mac: mac(&["com.todesktop.230313mzl4w4u92"]),
        win: Some(WindowsDetection {
            registry_keys: &[
                key(HKCU, "62625861-8486-5be9-9e46-1da50df5f8ff"),
                // The doubled brace is in the upstream catalog this was taken from; kept so the
                // probed keys stay the same.
                key(HKCU, "{DADADADA-ADAD-ADAD-ADAD-ADADADADADAD}}_is1"),
                key(HKCU, "{DBDBDBDB-BDBD-BDBD-BDBD-BDBDBDBDBDBD}}_is1"),
            ],
            use_display_icon: true,
            display_name_prefixes: &["Cursor", "Cursor (User)"],
            publishers: &["Cursor AI, Inc.", "Anysphere"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["cursor"]),
    },
    EditorCatalogEntry {
        id: "windsurf",
        name: "Windsurf",
        mac: mac(&["com.exafunction.windsurf"]),
        win: Some(WindowsDetection {
            registry_keys: &[key(HKCU, "{5A8B7D94-9B5F-4D1F-93FC-5609F7159349}_is1")],
            use_display_icon: true,
            display_name_prefixes: &["Windsurf", "Windsurf (User)"],
            publishers: &["Codeium"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["windsurf"]),
    },
    EditorCatalogEntry {
        id: "zed",
        name: "Zed",
        mac: mac(&["dev.zed.Zed"]),
        win: Some(WindowsDetection {
            registry_keys: &[key(HKCU, "{2DB0DA96-CA55-49BB-AF4F-64AF36A86712}_is1")],
            use_display_icon: true,
            display_name_prefixes: &["Zed"],
            publishers: &["Zed Industries"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["zed", "zeditor"]),
    },
    EditorCatalogEntry {
        id: "sublime",
        name: "Sublime Text",
        mac: mac(&[
            "com.sublimetext.4",
            "com.sublimetext.3",
            "com.sublimetext.2",
        ]),
        win: Some(WindowsDetection {
            registry_keys: &[
                key(HKLM, "Sublime Text_is1"),
                key(HKLM, "Sublime Text 3_is1"),
            ],
            executable_shims: &[&["subl.exe"]],
            display_name_prefixes: &["Sublime Text"],
            publishers: &["Sublime HQ Pty Ltd"],
            ..WindowsDetection::base()
        }),
        linux: linux(&["subl", "sublime_text"]),
    },
    EditorCatalogEntry {
        id: "nova",
        name: "Nova",
        mac: mac(&["com.panic.Nova"]),
        win: None,
        linux: None,
    },
    EditorCatalogEntry {
        id: "xcode",
        name: "Xcode",
        mac: Some(MacDetection {
            bundle_ids: &["com.apple.dt.Xcode"],
            app_names: &["Xcode"],
        }),
        win: None,
        linux: None,
    },
    EditorCatalogEntry {
        id: "emacs",
        name: "Emacs",
        mac: mac(&["org.gnu.Emacs"]),
        win: None,
        linux: linux(&["emacs"]),
    },
    EditorCatalogEntry {
        id: "neovim",
        name: "Neovim",
        mac: None,
        win: None,
        linux: linux(&["nvim"]),
    },
];

/// The editors that take `--goto <file>:<line>:<column>`: the VS Code family.
pub const GOTO_EDITOR_IDS: &[&str] = &[
    "vscode",
    "vscode-insiders",
    "vscodium",
    "cursor",
    "windsurf",
];

/// Whether the catalog editor `id` takes `--goto file:line:column`.
pub fn takes_goto(id: &str) -> bool {
    GOTO_EDITOR_IDS.contains(&id)
}

// ---------------------------------------------------------------------------
// Terminals
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub mac: Option<MacDetection>,
    pub win: Option<WindowsPathDetection>,
    pub linux: Option<LinuxDetection>,
}

fn mac_app(
    bundle_ids: &'static [&'static str],
    app_names: &'static [&'static str],
) -> Option<MacDetection> {
    Some(MacDetection {
        bundle_ids,
        app_names,
    })
}

fn win_paths(paths: Vec<String>, where_cmd: &'static str) -> Option<WindowsPathDetection> {
    Some(WindowsPathDetection {
        paths,
        where_cmd: Some(where_cmd),
    })
}

/// `TERMINAL_CATALOG`, with the Windows install paths taken from `env`.
pub fn terminal_catalog(env: &Env) -> Vec<TerminalCatalogEntry> {
    let local_app_data = env.get("LOCALAPPDATA").unwrap_or("");
    let program_files = env.get("PROGRAMFILES").unwrap_or("");
    let system_root = env.get_non_empty("SYSTEMROOT").unwrap_or("C:\\Windows");

    let entry = |id, name, mac, win, linux| TerminalCatalogEntry {
        id,
        name,
        mac,
        win,
        linux,
    };

    vec![
        // --- macOS ------------------------------------------------------------
        entry(
            "terminal",
            "Terminal",
            mac_app(&["com.apple.Terminal"], &["Terminal"]),
            None,
            None,
        ),
        entry(
            "iterm2",
            "iTerm2",
            mac_app(&["com.googlecode.iterm2"], &["iTerm"]),
            None,
            None,
        ),
        entry(
            "warp",
            "Warp",
            mac_app(&["dev.warp.Warp-Stable"], &["Warp"]),
            None,
            None,
        ),
        entry(
            "ghostty",
            "Ghostty",
            mac_app(&["com.mitchellh.ghostty"], &["Ghostty"]),
            None,
            linux(&["ghostty"]),
        ),
        entry(
            "kitty",
            "Kitty",
            mac_app(&["net.kovidgoyal.kitty"], &["kitty"]),
            None,
            linux(&["kitty"]),
        ),
        entry(
            "tabby",
            "Tabby",
            mac_app(&["org.tabby"], &["Tabby"]),
            None,
            None,
        ),
        // --- cross-platform ---------------------------------------------------
        entry(
            "alacritty",
            "Alacritty",
            mac_app(&["org.alacritty", "io.alacritty"], &["Alacritty"]),
            win_paths(
                vec![
                    format!("{local_app_data}\\Programs\\Alacritty\\alacritty.exe"),
                    format!("{program_files}\\Alacritty\\alacritty.exe"),
                ],
                "alacritty",
            ),
            linux(&["alacritty"]),
        ),
        entry(
            "wezterm",
            "WezTerm",
            mac_app(&["com.github.wez.wezterm"], &["WezTerm"]),
            win_paths(
                vec![
                    format!("{local_app_data}\\Programs\\WezTerm\\wezterm.exe"),
                    format!("{program_files}\\WezTerm\\wezterm.exe"),
                ],
                "wezterm",
            ),
            linux(&["wezterm"]),
        ),
        entry(
            "hyper",
            "Hyper",
            mac_app(&["co.zeit.hyper"], &["Hyper"]),
            win_paths(
                vec![
                    format!("{local_app_data}\\hyper\\Hyper.exe"),
                    format!("{program_files}\\Hyper\\Hyper.exe"),
                ],
                "hyper",
            ),
            linux(&["hyper"]),
        ),
        // --- Windows ----------------------------------------------------------
        entry(
            "windows-terminal",
            "Windows Terminal",
            None,
            win_paths(
                vec![format!("{local_app_data}\\Microsoft\\WindowsApps\\wt.exe")],
                "wt",
            ),
            None,
        ),
        entry(
            "powershell",
            "PowerShell",
            None,
            win_paths(
                vec![
                    format!("{system_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
                    format!("{program_files}\\PowerShell\\7\\pwsh.exe"),
                ],
                "powershell",
            ),
            None,
        ),
        entry(
            "cmd",
            "Command Prompt",
            None,
            win_paths(vec![format!("{system_root}\\System32\\cmd.exe")], "cmd"),
            None,
        ),
        entry(
            "git-bash",
            "Git Bash",
            None,
            win_paths(vec![format!("{program_files}\\Git\\bin\\bash.exe")], "bash"),
            None,
        ),
        // --- Linux ------------------------------------------------------------
        entry(
            "gnome-terminal",
            "GNOME Terminal",
            None,
            None,
            linux(&["gnome-terminal"]),
        ),
        entry("konsole", "Konsole", None, None, linux(&["konsole"])),
        entry(
            "xfce4-terminal",
            "XFCE Terminal",
            None,
            None,
            linux(&["xfce4-terminal"]),
        ),
        entry("tilix", "Tilix", None, None, linux(&["tilix"])),
        entry("xterm", "XTerm", None, None, linux(&["xterm"])),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn editor_ids_and_names_are_unique() {
        let ids: HashSet<_> = EDITOR_CATALOG.iter().map(|e| e.id).collect();
        let names: HashSet<_> = EDITOR_CATALOG.iter().map(|e| e.name).collect();
        assert_eq!(ids.len(), EDITOR_CATALOG.len());
        assert_eq!(names.len(), EDITOR_CATALOG.len());
    }

    #[test]
    fn the_editor_labels_saved_in_settings_are_unchanged() {
        // `name` is the value stored in `openFilesWith`: these must not drift.
        let names: Vec<_> = EDITOR_CATALOG.iter().map(|e| e.name).collect();
        assert_eq!(
            &names[..4],
            &[
                "WebStorm",
                "IntelliJ IDEA",
                "IntelliJ IDEA Community Edition",
                "PyCharm"
            ]
        );
        for wanted in [
            "Visual Studio Code",
            "Visual Studio Code (Insiders)",
            "VSCodium",
            "Cursor",
            "Windsurf",
            "Zed",
            "Sublime Text",
            "Android Studio",
        ] {
            assert!(names.contains(&wanted), "{wanted}");
        }
        assert_eq!(EDITOR_CATALOG.len(), 27);
    }

    #[test]
    fn every_editor_is_detectable_somewhere() {
        for entry in EDITOR_CATALOG {
            assert!(
                entry.mac.is_some() || entry.win.is_some() || entry.linux.is_some(),
                "{}",
                entry.id
            );
        }
    }

    #[test]
    fn jetbrains_windows_entries_carry_the_product_exe_base_and_publisher() {
        let webstorm = EDITOR_CATALOG.iter().find(|e| e.id == "webstorm").unwrap();
        let win = webstorm.win.unwrap();
        assert_eq!(win.jetbrains_product, Some("WebStorm"));
        assert_eq!(win.jetbrains_exe_base, Some("webstorm"));
        assert_eq!(win.publishers, JB);
        assert!(win.registry_keys.is_empty());
    }

    #[test]
    fn the_vs_code_family_takes_goto() {
        for id in GOTO_EDITOR_IDS {
            assert!(EDITOR_CATALOG.iter().any(|e| e.id == *id), "{id}");
            assert!(takes_goto(id));
        }
        assert!(!takes_goto("sublime"));
        assert!(!takes_goto("webstorm"));
    }

    #[test]
    fn terminal_ids_and_names_are_unique() {
        let catalog = terminal_catalog(&Env::new());
        let ids: HashSet<_> = catalog.iter().map(|e| e.id).collect();
        let names: HashSet<_> = catalog.iter().map(|e| e.name).collect();
        assert_eq!(ids.len(), catalog.len());
        assert_eq!(names.len(), catalog.len());
    }

    #[test]
    fn terminal_windows_paths_come_from_the_environment() {
        let env = Env::new()
            .with("LOCALAPPDATA", "C:\\Users\\me\\AppData\\Local")
            .with("PROGRAMFILES", "C:\\Program Files")
            .with("SYSTEMROOT", "D:\\Win");
        let catalog = terminal_catalog(&env);
        let find = |id: &str| {
            catalog
                .iter()
                .find(|e| e.id == id)
                .unwrap()
                .win
                .clone()
                .unwrap()
        };
        assert_eq!(
            find("windows-terminal").paths,
            vec!["C:\\Users\\me\\AppData\\Local\\Microsoft\\WindowsApps\\wt.exe"]
        );
        assert_eq!(find("cmd").paths, vec!["D:\\Win\\System32\\cmd.exe"]);
        assert_eq!(
            find("git-bash").paths,
            vec!["C:\\Program Files\\Git\\bin\\bash.exe"]
        );
        assert_eq!(find("git-bash").where_cmd, Some("bash"));
        assert_eq!(find("powershell").paths.len(), 2);
    }

    #[test]
    fn the_system_root_defaults_to_c_windows() {
        let catalog = terminal_catalog(&Env::new());
        let cmd = catalog.iter().find(|e| e.id == "cmd").unwrap();
        assert_eq!(
            cmd.win.as_ref().unwrap().paths,
            vec!["C:\\Windows\\System32\\cmd.exe"]
        );
    }

    #[test]
    fn terminal_names_saved_in_settings_are_unchanged() {
        let catalog = terminal_catalog(&Env::new());
        let names: Vec<_> = catalog.iter().map(|e| e.name).collect();
        for wanted in [
            "Terminal",
            "iTerm2",
            "Windows Terminal",
            "PowerShell",
            "Command Prompt",
            "Git Bash",
            "GNOME Terminal",
            "Konsole",
            "XFCE Terminal",
            "XTerm",
        ] {
            assert!(names.contains(&wanted), "{wanted}");
        }
    }
}
