//! What a native command is allowed to reach, and how that is stated to the user and the model.
//!
//! On Windows the answer is enforced by an AppContainer (`crate::cli::appcontainer`): network
//! denied, read/write only in the approved workspace roots, read/execute only in the installed
//! toolchain directories named in the approval, and temporary storage in the container's own
//! profile storage (Windows rewrites TEMP/TMP/LOCALAPPDATA). Elsewhere no sandbox is shipped and
//! the preview says so; a missing sandbox never widens authority.
//!
//! The user can turn the Windows sandbox off with the global `commandSandbox` setting. Commands
//! then run as they do on Linux and macOS, with the user's own file and network access, and the
//! preview, the tool texts and the prompt say so (mode `off`); every command still needs its
//! approval. A project never decides it.
//!
//! The preview describes the policy the launch path enforces, not a sandbox that is already
//! running: the command has not started when the approval is shown. A launch failure is reported
//! as a failure and never as an isolated run.
//!
//! An AppContainer is not a virtual machine and this is not absolute isolation. Windows keeps its
//! own default readable resources (those granted to all application packages) and gives the
//! container private profile storage; the preview states both. Only authority-bearing fields are
//! part of the grant identity: descriptive text and the per-command profile path and SID are
//! app-owned and never extend what the user approved. The toolchain grant is the exact installed
//! directory, never a link or an ancestor that resolves to something broader.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The sandbox modes a command preview can name.
pub const MODE_APP_CONTAINER: &str = "windows-appcontainer";
pub const MODE_UNAVAILABLE: &str = "unavailable";
/// Windows, with the sandbox turned off in Settings.
pub const MODE_OFF: &str = "off";

/// The global setting that turns the Windows command sandbox off.
pub const SETTING: &str = "commandSandbox";

/// Whether commands run in the sandbox, from the text of the user's global settings file. Off by
/// default, so a missing key turns it off and `true` turns it on; a missing file, one that cannot be
/// parsed or a value that is not a boolean keeps it on, so a broken file never widens a command's
/// reach. The app writes the file with every default at its first start.
pub fn enabled_in(settings_source: Option<&str>) -> bool {
    let Some(source) = settings_source else {
        return true;
    };
    match crate::settings::app::parse_settings_source(source) {
        Ok(settings) => match settings.get(SETTING) {
            None => false,
            Some(Value::Bool(on)) => *on,
            Some(_) => true,
        },
        Err(_) => true,
    }
}

/// The same, read from the app's own data directory. Never from a project.
pub fn enabled(data_dir: &Path) -> bool {
    let source = std::fs::read(data_dir.join("settings.js"))
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    enabled_in(source.as_deref())
}

/// The global setting that keeps the network from the commands full access runs without a card.
pub const FULL_ACCESS_NETWORK: &str = "fullAccessNetwork";

/// Whether full access gives the network to the sandboxed commands it runs without a card, from the
/// text of the user's global settings file. On by default, so a missing key keeps it on; a missing
/// file, one that cannot be parsed or a value that is not a boolean turns it off, so a broken file
/// never widens a command's reach.
pub fn full_access_network_in(settings_source: Option<&str>) -> bool {
    let Some(source) = settings_source else {
        return false;
    };
    match crate::settings::app::parse_settings_source(source) {
        Ok(settings) => match settings.get(FULL_ACCESS_NETWORK) {
            None => true,
            Some(Value::Bool(on)) => *on,
            Some(_) => false,
        },
        Err(_) => false,
    }
}

/// [`full_access_network_in`] of the settings file in the app's data directory.
pub fn full_access_network(data_dir: &Path) -> bool {
    let source = std::fs::read(data_dir.join("settings.js"))
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    full_access_network_in(source.as_deref())
}

/// Whether a command runs in an AppContainer: on Windows, unless the setting turned it off.
fn contained(sandboxed: bool) -> bool {
    cfg!(windows) && sandboxed
}

/// Why a command has the user's own access, in the words of the model texts.
fn unsandboxed_reason() -> &'static str {
    if cfg!(windows) {
        "The user turned the Windows command sandbox off in Settings"
    } else {
        "This platform has no operating-system sandbox"
    }
}

/// The stable temporary-storage policy. The per-command profile path and SID are generated at
/// execution and are not part of the approval identity.
pub const TEMPORARY_POLICY: &str = "Windows rewrites TEMP, TMP and LOCALAPPDATA for the AppContainer to its own profile storage (normally under the user's AppData\\Local\\Packages\\ai-bridge.sandbox.<id>\\AC\\Temp). The user's temporary and profile folders are not granted; the app deletes the container profile, and with it that storage, after the command.";

/// The only toolchain directories considered, relative to the canonical home.
///
/// `.cargo/bin` holds the installed launchers. For every installed Rust toolchain version only its
/// executable and library roots (`bin`, `lib`) are candidates: the documentation, `share`, `man`,
/// caches, configuration and credential locations are not granted. A user-selected workspace can
/// still contain such files, so the scope is not a claim that no cache or credential is reachable
/// anywhere.
fn toolchain_candidates(home: &Path) -> Vec<PathBuf> {
    let mut candidates = vec![home.join(".cargo").join("bin")];
    let mut versions = std::fs::read_dir(home.join(".rustup").join("toolchains"))
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.is_dir())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    versions.sort();
    for version in versions {
        candidates.push(version.join("bin"));
        candidates.push(version.join("lib"));
    }
    candidates
}

/// Whether the filesystem object redirects elsewhere (a Windows reparse point or a Unix symlink).
fn is_redirect(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// The shell-compatible form of a canonical path: Windows `\\?\` is removed where it has a normal
/// equivalent, matching the paths the rest of the workspace uses, and a verbatim UNC path
/// (`\\?\UNC\server\share`) becomes the ordinary `\\server\share` its shell can print. Preview
/// capture and launch revalidation both go through this one function, so they compare the same
/// canonical spelling.
pub fn plain_canonical(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        if let Some(local) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(local);
        }
    }
    path
}

/// The exact installed-toolchain directory, or nothing.
///
/// A candidate, or an ancestor between it and the home directory, that is a reparse point/symlink
/// is refused instead of canonicalized: a junction from `.cargo/bin` must never turn into a grant
/// for whatever it points at (in particular the whole home). The canonical result must still spell
/// exactly that candidate directory, so no path outside the intended toolchain is ever approved.
fn approved_toolchain_root(home: &Path, candidate: &Path) -> Option<PathBuf> {
    let mut ancestors = Vec::new();
    let mut current = candidate;
    loop {
        ancestors.push(current);
        if current == home {
            break;
        }
        current = current.parent()?;
    }
    for path in ancestors.iter().rev() {
        let metadata = std::fs::symlink_metadata(path).ok()?;
        if is_redirect(&metadata) || !metadata.is_dir() {
            return None;
        }
    }
    let canonical = plain_canonical(std::fs::canonicalize(candidate).ok()?);
    // Exact spelling, not a case-folded comparison: a directory can be configured case-sensitive
    // on NTFS, so a differently-cased sibling is a different object and must not inherit a grant.
    if canonical != candidate {
        return None;
    }
    Some(canonical)
}

/// The toolchain directories that exist on this machine, in a stable order, as canonical paths.
pub fn toolchain_roots(home: Option<&Path>) -> Vec<PathBuf> {
    let Some(home) = home else {
        return Vec::new();
    };
    // Build the layout from the canonical home so a system-level alias above the profile (for
    // example `/var` on macOS) cannot defeat the exact-directory comparison. Redirects at or below
    // the home are still refused by `approved_toolchain_root`.
    let Some(home) = std::fs::canonicalize(home).ok().map(plain_canonical) else {
        return Vec::new();
    };
    toolchain_candidates(&home)
        .into_iter()
        .filter_map(|candidate| approved_toolchain_root(&home, &candidate))
        .collect()
}

/// The workspace paths a command may reach, as the preview and the grant both see them.
fn read_write_roots(roots: &[PathBuf]) -> Vec<String> {
    roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect()
}

/// The stable identity of the enforced scope. A changed root, toolchain set, mode or network policy
/// is a new approval. The descriptive text (`limits`), the per-command profile path and the
/// per-command AppContainer SID are app-owned and are not part of it.
pub fn scope(preview: &Value) -> Value {
    json!({
        "mode": preview["mode"],
        "network": preview["network"],
        "readWrite": preview["readWrite"],
        "readExecute": preview["readExecute"],
        "systemRead": preview["systemRead"],
        "temporary": preview["temporary"],
    })
}

/// The one authority a command approval can add: `internetClient` on this exact run. It is part of
/// the grant identity through [`scope`]; rules never carry it, and an exact grant for the command
/// without network is a different approval. A command outside the container already has the
/// network, so its preview is left as it is.
pub(crate) fn allow_network(preview: &mut Value) {
    if preview["mode"] == MODE_APP_CONTAINER {
        preview["network"] = json!("allowed");
    }
}

/// The sandbox part of a `run_command` preview. `sandboxed` is the global setting; it matters only
/// on Windows.
pub fn preview(roots: &[PathBuf], home: Option<&Path>, sandboxed: bool) -> Value {
    if cfg!(windows) && !sandboxed {
        return json!({
            "mode": MODE_OFF,
            "network": "not isolated",
            "readWrite": "the whole file system",
            "readExecute": [],
            "temporary": "the user's temporary directory",
            "systemRead": "not isolated",
            "limits": "The Windows command sandbox is turned off in Settings › Permissions. The command runs with the user's own file and network access; the approval is the only check.",
            "gitWorktree": Value::Null
        });
    }
    let toolchain = toolchain_roots(home)
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if cfg!(windows) {
        json!({
            "mode": MODE_APP_CONTAINER,
            "network": "denied",
            "readWrite": read_write_roots(roots),
            "readExecute": toolchain,
            "systemRead": "Windows' default AppContainer-readable resources (system and installed program files readable to all application packages). The command holds no capability beyond internetClient when its network is allowed, and AI Bridge adds no path access beyond the folders listed",
            "temporary": TEMPORARY_POLICY,
            "limits": "Reparse points are skipped, files with more than one hardlink are not granted, and objects whose access control list cannot be extended stay unreadable. Access control entries are removed when the command ends and cleanup failures are reported with the result; a crash of this app can leave the entries and the AppContainer profile of that one command behind. PowerShell starts in a private drive rooted at the approved folder ($PWD.ProviderPath is the real path), so ordinary relative work and external tools run there. Some plain-path PowerShell cmdlets (for example Rename-Item and Remove-Item) can be denied in AppContainer locations; verbatim \\\\?\\ paths or .NET file APIs work, and some cmd.exe built-ins remain unsupported. Use commands for tools, tests and builds, not file editing.",
            "gitWorktree": git_worktree_note(roots)
        })
    } else {
        json!({
            "mode": MODE_UNAVAILABLE,
            "network": "not isolated",
            "readWrite": "the whole file system",
            "readExecute": [],
            "temporary": "the system temporary directory",
            "systemRead": "not isolated",
            "limits": "No operating-system sandbox is available on this platform. The command runs with the user's own file and network access.",
            "gitWorktree": Value::Null
        })
    }
}

/// Linked worktrees keep their Git metadata in the source repository; that directory is not part of
/// the granted worktree, and the preview must say so instead of granting the source.
fn git_worktree_note(roots: &[PathBuf]) -> Value {
    let Some(root) = roots.first() else {
        return Value::Null;
    };
    let dot_git = root.join(".git");
    match std::fs::symlink_metadata(&dot_git) {
        Ok(metadata) if metadata.is_file() => json!(
            "This worktree keeps its Git metadata outside the granted folder. Git commands that need that metadata (commit, status against the shared repository) will be denied."
        ),
        _ => Value::Null,
    }
}

/// The model-facing description of what a command can reach on this platform.
pub fn model_description(sandboxed: bool) -> String {
    if contained(sandboxed) {
        "Runs in a Windows AppContainer with no network capabilities: outbound network access is denied (no installs, downloads or servers), and read/write is limited to the approved workspace folders. The user can allow network for one exact command from its approval card; nothing else does. TEMP, TMP and LOCALAPPDATA are rewritten by Windows to the container's own profile storage. Only the executable and library roots (`bin`, `lib`) of installed toolchains named in the approval are readable and executable; documentation, caches, configuration and credential locations beside them are not granted, though a user-selected workspace can still contain such files. Windows' own AppContainer-readable resources (system and program files readable to all application packages) stay readable; the container holds no other capability. This is not absolute isolation. Reparse points and hardlinked files are not granted. Commands outside those paths fail with access denied. PowerShell starts in a private drive rooted at the approved folder ($PWD.ProviderPath is the real path). Some plain-path PowerShell cmdlets (for example Rename-Item and Remove-Item) can be denied; verbatim \\\\?\\ paths or .NET file APIs work, and some cmd.exe built-ins remain unsupported; do not assume arbitrary commands are fully compatible. On some machines git cannot resolve the workspace path from inside the container and stops with \"Unable to read current working directory\"; to inspect the repository use git_status, git_diff and git_log (path limits git_log to one file), which run outside the container. Checkpoints can undo its file effects only inside a Git work tree, and not in a delegated task. Requires explicit approval; use it for tools, tests and builds, never for editing files. timeout_ms is 1-1800000 (up to 30 minutes); this is one supervised foreground process, not a background service. shell is powershell or cmd on Windows (Git Bash cannot start inside this sandbox); cwd must be in the workspace.".to_owned()
    } else {
        format!("Propose a shell command for explicit approval. Use it for tools, tests and builds, never for editing files. {}: the command runs with the user's own file and network access, and checkpoints can undo its file effects only inside a Git work tree, and not in a delegated task. timeout_ms is 1-1800000 (up to 30 minutes); this is one supervised foreground process, not a background service. shell is powershell or cmd on Windows, or bash where Git for Windows is installed (Git Bash), sh or bash on Unix; cwd must be in the workspace.", unsandboxed_reason())
    }
}

/// The `start_process` tool text: the same boundary as `run_command`, plus the
/// Windows AppContainer loopback caveat, stated honestly.
pub fn background_description(sandboxed: bool) -> String {
    if contained(sandboxed) {
        "Starts one supervised background process with the same explicit approval and the same Windows AppContainer as run_command: network denied (the card may allow it for this one process), read/write only in the approved workspace folders, temporary files in the container's own profile storage. It has no timeout and keeps running after the turn ends, until you stop it, the chat is stopped or deleted, or the app quits; survival over a restart is not promised and the journal records that it ended. At most four may run in one chat. Its output is saved in the chat's own folder (up to 8 MiB) and read by cursor with read_process_output. Limitation: a server started here cannot be reached from a normal browser, because AppContainer loopback needs an administrator exemption that this app does not add; watchers, builds and test runners are the intended use. Checkpoints can undo its file effects only inside a Git work tree, and not in a delegated task.".to_owned()
    } else {
        format!("Starts one supervised background process after explicit approval. {}: it has the user's own file and network access. It has no timeout and keeps running after the turn ends, until you stop it, the chat is stopped or deleted, or the app quits; survival over a restart is not promised and the journal records that it ended. At most four may run in one chat. Its output is saved in the chat's own folder (up to 8 MiB) and read by cursor with read_process_output. shell is powershell or cmd on Windows, or bash where Git for Windows is installed (Git Bash), sh or bash on Unix; cwd must be in the workspace.", unsandboxed_reason())
    }
}

/// The worktree caveat shown with a delegated child's command approval.
pub fn worktree_note(sandboxed: bool) -> &'static str {
    if contained(sandboxed) {
        "Commands are sandboxed to this worktree, with the network denied and temporary files kept in the container's own profile storage. Git metadata of the source repository is outside the granted folder."
    } else {
        "Commands can address paths outside this worktree and are not sandboxed."
    }
}

/// The base prompt line about commands, kept next to the preview so the two cannot drift.
pub fn prompt_line(sandboxed: bool) -> &'static str {
    if contained(sandboxed) {
        "- Commands run in a Windows AppContainer: network denied unless the user allows it for that one command, read/write only in the workspace, TEMP/TMP/LOCALAPPDATA in the container's private profile storage, installed toolchain read-only. PowerShell starts in a private drive rooted at the approved folder ($PWD.ProviderPath is the real path). Requires explicit approval; never use a command to edit files. State external effects clearly."
    } else if cfg!(windows) {
        "- Commands are not sandboxed: the user turned the Windows command sandbox off in Settings, so they run with the user's own file and network access. Stay inside the workspace and state clearly when a command has external effects. Requires explicit approval; never use a command to edit files."
    } else {
        "- Commands are not filesystem-sandboxed. Stay inside the workspace and state clearly when a command has external effects. Requires explicit approval; never use a command to edit files."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Vec<PathBuf> {
        vec![PathBuf::from("C:/w")]
    }

    /// The shell-compatible spelling of a canonical path. A verbatim drive path loses its
    /// prefix; a verbatim UNC path becomes the ordinary `\\server\share` form, which a shell can
    /// print and use, and which is still the same share.
    #[test]
    fn the_plain_canonical_form_has_no_verbatim_prefix_even_for_unc() {
        if cfg!(windows) {
            assert_eq!(
                plain_canonical(PathBuf::from(r"\\?\C:\Users\Birkan\project")),
                PathBuf::from(r"C:\Users\Birkan\project")
            );
            assert_eq!(
                plain_canonical(PathBuf::from(r"\\?\UNC\server\share\dir")),
                PathBuf::from(r"\\server\share\dir")
            );
            // A path that was already plain is returned unchanged.
            assert_eq!(
                plain_canonical(PathBuf::from(r"C:\Users\Birkan")),
                PathBuf::from(r"C:\Users\Birkan")
            );
            assert_eq!(
                plain_canonical(PathBuf::from(r"\\server\share")),
                PathBuf::from(r"\\server\share")
            );
        } else {
            let path = PathBuf::from("/home/user/project");
            assert_eq!(plain_canonical(path.clone()), path);
        }
    }

    #[test]
    fn the_preview_names_the_enforced_scope_and_never_claims_an_active_sandbox() {
        let preview = preview(&roots(), None, true);
        if cfg!(windows) {
            assert_eq!(preview["mode"], MODE_APP_CONTAINER);
            assert_eq!(preview["network"], "denied");
            assert_eq!(preview["readWrite"], json!(["C:/w"]));
            let temporary = preview["temporary"].as_str().unwrap();
            assert!(temporary.contains("rewrites TEMP"));
            assert!(temporary.contains("Packages"));
            assert!(preview["limits"].as_str().unwrap().contains("hardlink"));
            assert!(!preview.to_string().contains("running"));
        } else {
            assert_eq!(preview["mode"], MODE_UNAVAILABLE);
            assert_eq!(preview["network"], "not isolated");
        }
    }

    #[test]
    fn only_installed_toolchains_are_candidates_and_caches_are_not() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".cargo").join("bin")).unwrap();
        std::fs::create_dir_all(home.path().join(".cargo").join("registry")).unwrap();
        std::fs::create_dir_all(home.path().join(".cargo").join("git")).unwrap();
        std::fs::write(
            home.path().join(".cargo").join("credentials.toml"),
            "secret",
        )
        .unwrap();
        let version = home
            .path()
            .join(".rustup")
            .join("toolchains")
            .join("1.88.0");
        std::fs::create_dir_all(version.join("bin")).unwrap();
        std::fs::create_dir_all(version.join("lib")).unwrap();
        std::fs::create_dir_all(version.join("share").join("doc")).unwrap();
        std::fs::create_dir_all(version.join("share").join("man")).unwrap();
        std::fs::write(home.path().join(".rustup").join("settings.toml"), "config").unwrap();
        let canonical_home = plain_canonical(std::fs::canonicalize(home.path()).unwrap());
        let canonical_version = plain_canonical(std::fs::canonicalize(&version).unwrap());
        let found = toolchain_roots(Some(home.path()));
        assert_eq!(
            found,
            vec![
                canonical_home.join(".cargo").join("bin"),
                canonical_version.join("bin"),
                canonical_version.join("lib"),
            ],
            "only executable and library roots are granted"
        );
        for path in &found {
            let text = path.to_string_lossy();
            assert!(!text.contains("registry") && !text.contains("credentials"));
            assert!(!text.contains("settings") && !text.contains("git"));
            assert!(!text.contains("share") && !text.contains("doc") && !text.contains("man"));
            assert_ne!(
                path, &canonical_home,
                "the home folder itself is never granted"
            );
            assert_ne!(
                path, &canonical_version,
                "the whole toolchain version is never granted"
            );
        }
        assert!(toolchain_roots(None).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_redirected_toolchain_directory_is_refused_instead_of_granted() {
        let fixture = tempfile::tempdir().unwrap();
        let home = fixture.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let outside = fixture.path().join("outside");
        std::fs::create_dir_all(outside.join("bin")).unwrap();
        let cmd =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
                .join("System32")
                .join("cmd.exe");
        let junction = |link: &Path, target: &Path| {
            let status = std::process::Command::new(&cmd)
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "{}", link.display());
        };
        junction(&home.join(".cargo"), &outside);
        assert!(
            toolchain_roots(Some(&home)).is_empty(),
            "a junction must not become a grant"
        );
        std::fs::create_dir_all(home.join(".rustup")).unwrap();
        let toolchains = fixture.path().join("toolchains");
        std::fs::create_dir_all(&toolchains).unwrap();
        junction(&home.join(".rustup").join("toolchains"), &toolchains);
        assert!(toolchain_roots(Some(&home)).is_empty());
        assert!(!toolchain_roots(Some(&home))
            .iter()
            .any(|root| root.starts_with(&outside) || root.starts_with(&toolchains)));
    }

    #[cfg(windows)]
    #[test]
    fn a_redirected_toolchain_version_is_refused_while_a_real_one_is_used() {
        let fixture = tempfile::tempdir().unwrap();
        let home = fixture.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let real = home.join(".rustup").join("toolchains").join("1.88.0");
        std::fs::create_dir_all(real.join("bin")).unwrap();
        std::fs::create_dir_all(real.join("lib")).unwrap();
        let outside = fixture.path().join("outside-version");
        std::fs::create_dir_all(outside.join("bin")).unwrap();
        std::fs::create_dir_all(outside.join("lib")).unwrap();
        let cmd =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
                .join("System32")
                .join("cmd.exe");
        let status = std::process::Command::new(&cmd)
            .args(["/d", "/c", "mklink", "/J"])
            .arg(home.join(".rustup").join("toolchains").join("2.0.0"))
            .arg(&outside)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let canonical_real = plain_canonical(std::fs::canonicalize(&real).unwrap());
        let found = toolchain_roots(Some(&home));
        assert_eq!(
            found,
            vec![canonical_real.join("bin"), canonical_real.join("lib")],
            "the real version's bin and lib are the only roots; the redirected version is refused"
        );
        assert!(!found.iter().any(|root| root.starts_with(&outside)));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_toolchain_directory_is_refused_instead_of_granted() {
        use std::os::unix::fs::symlink;
        let fixture = tempfile::tempdir().unwrap();
        let home = fixture.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let outside = fixture.path().join("outside");
        std::fs::create_dir_all(outside.join("bin")).unwrap();
        symlink(&outside, home.join(".cargo")).unwrap();
        assert!(toolchain_roots(Some(&home)).is_empty());
        std::fs::create_dir_all(home.join(".rustup")).unwrap();
        let toolchains = fixture.path().join("toolchains");
        std::fs::create_dir_all(&toolchains).unwrap();
        symlink(&toolchains, home.join(".rustup").join("toolchains")).unwrap();
        assert!(toolchain_roots(Some(&home)).is_empty());
    }

    #[test]
    fn allowing_network_for_one_command_changes_only_the_network_authority() {
        let base = preview(&roots(), None, true);
        let mut allowed = base.clone();
        allow_network(&mut allowed);
        if base["mode"] != MODE_APP_CONTAINER {
            // No sandbox here, so there is no network to allow: the preview stays as it was.
            assert_eq!(allowed, base);
            return;
        }
        assert_eq!(allowed["network"], "allowed");
        for field in [
            "mode",
            "readWrite",
            "readExecute",
            "systemRead",
            "temporary",
        ] {
            assert_eq!(base[field], allowed[field], "{field}");
        }
        assert_ne!(
            scope(&base),
            scope(&allowed),
            "network is part of the grant"
        );
        // `limits` is descriptive text, never authority.
        assert_eq!(base["limits"], allowed["limits"]);
    }

    #[test]
    fn the_scope_identity_covers_the_authority_fields_and_not_per_command_paths() {
        let base = preview(&roots(), None, true);
        let mut changed = base.clone();
        changed["readWrite"] = json!(["C:/other"]);
        assert_ne!(scope(&base), scope(&changed));
        let mut changed = base.clone();
        changed["network"] = json!("allowed");
        assert_ne!(scope(&base), scope(&changed));
        let mut changed = base.clone();
        changed["readExecute"] = json!(["C:/tool"]);
        assert_ne!(scope(&base), scope(&changed));
        // The temporary *policy* is stable scope text: a different policy is a new approval. The
        // generated profile path and SID are per command and never reach the identity.
        let mut changed = base.clone();
        changed["temporary"] = json!("a different private temporary policy");
        assert_ne!(scope(&base), scope(&changed));
        let mut per_command = base.clone();
        per_command["temporaryPath"] = json!("C:/data/native-sandbox/0123456789abcdef");
        per_command["profileSid"] = json!("S-1-15-2-1");
        assert_eq!(scope(&base), scope(&per_command));
        let mut text = base.clone();
        text["limits"] = json!("different descriptive wording");
        assert_eq!(scope(&base), scope(&text));
    }

    #[test]
    fn the_model_text_matches_the_platform_contract() {
        let description = model_description(true);
        assert!(description.contains("explicit approval"));
        assert!(description.contains("never for editing files"));
        if cfg!(windows) {
            assert!(description.contains("AppContainer"));
            assert!(description.contains("denied"));
            assert!(description.contains("profile storage"));
            assert!(description.contains("application packages"));
            assert!(description.contains("documentation, caches"));
            assert!(!description.contains("every installed program"));
        } else {
            assert!(description.contains("no operating-system sandbox"));
            assert!(!description.contains("AppContainer"));
        }
        assert_eq!(
            prompt_line(true).contains("AppContainer"),
            cfg!(windows),
            "the prompt line and the description must agree"
        );
        assert!(prompt_line(true).contains("explicit approval"));
        assert!(prompt_line(true)
            .to_lowercase()
            .contains("never use a command to edit files"));
        assert_eq!(
            worktree_note(true).contains("network denied"),
            cfg!(windows)
        );
    }

    /// The sandbox is off by default and `true` in the user's global file turns it on. Anything the
    /// app cannot read keeps it on, so a broken file never widens a command's reach.
    #[test]
    fn the_sandbox_is_off_by_default_and_on_when_unreadable() {
        assert!(enabled_in(None));
        assert!(!enabled_in(Some("export default {};")));
        assert!(enabled_in(Some("export default { commandSandbox: true };")));
        assert!(enabled_in(Some(
            "export default { commandSandbox: \"false\" };"
        )));
        assert!(enabled_in(Some("this is not a settings file")));
        assert!(!enabled_in(Some(
            "export default { commandSandbox: false };"
        )));
        let home = tempfile::tempdir().unwrap();
        assert!(enabled(home.path()), "no file means on");
        std::fs::write(
            home.path().join("settings.js"),
            "export default { commandSandbox: false };",
        )
        .unwrap();
        assert!(!enabled(home.path()));
    }

    /// Full access gives the network unless the user turned that off; anything the app cannot read
    /// keeps the network away.
    #[test]
    fn full_access_has_the_network_by_default_and_not_when_unreadable() {
        assert!(full_access_network_in(Some("export default {};")));
        assert!(full_access_network_in(Some(
            "export default { fullAccessNetwork: true };"
        )));
        assert!(!full_access_network_in(Some(
            "export default { fullAccessNetwork: false };"
        )));
        assert!(!full_access_network_in(Some(
            "export default { fullAccessNetwork: \"true\" };"
        )));
        assert!(!full_access_network_in(Some("this is not a settings file")));
        assert!(!full_access_network_in(None));
        let home = tempfile::tempdir().unwrap();
        assert!(!full_access_network(home.path()), "no file means off");
        std::fs::write(home.path().join("settings.js"), "export default {};").unwrap();
        assert!(full_access_network(home.path()));
    }

    /// With the sandbox off, the card, the tool texts and the prompt all say the command has the
    /// user's own access, and the network checkbox has nothing left to add. Elsewhere the switch
    /// changes nothing: there was no sandbox to turn off.
    #[test]
    fn the_sandbox_turned_off_is_stated_everywhere() {
        let off = preview(&roots(), None, false);
        let mut allowed = off.clone();
        allow_network(&mut allowed);
        assert_eq!(allowed, off, "nothing to allow outside the container");
        for text in [
            model_description(false),
            background_description(false),
            prompt_line(false).to_owned(),
            worktree_note(false).to_owned(),
        ] {
            assert!(!text.contains("AppContainer"), "{text}");
            assert!(!text.contains("network denied"), "{text}");
        }
        assert!(model_description(false).contains("explicit approval"));
        assert!(prompt_line(false).contains("explicit approval"));
        if cfg!(windows) {
            assert_eq!(off["mode"], MODE_OFF);
            assert_eq!(off["network"], "not isolated");
            assert!(off["limits"]
                .as_str()
                .unwrap()
                .contains("turned off in Settings"));
            assert_ne!(
                scope(&off),
                scope(&preview(&roots(), None, true)),
                "a grant given in the sandbox does not cover a run outside it"
            );
            assert!(model_description(false).contains("turned the Windows command sandbox off"));
            assert!(prompt_line(false).contains("turned the Windows command sandbox off"));
        } else {
            assert_eq!(off, preview(&roots(), None, true));
            assert_eq!(model_description(false), model_description(true));
            assert_eq!(prompt_line(false), prompt_line(true));
        }
    }
}
